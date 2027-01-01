//! Files, written so that a crash never leaves half of one and a private one is never
//! readable on the way.
//!
//! Two guarantees, and where each stops:
//!
//! - **A process that dies.** A write goes to a sibling temporary file and is renamed over
//!   the real one, and a rename is all or nothing. Whenever ws is killed, the real file is
//!   either the old content or the new, whole. This is what the tests hold. (Not so where a
//!   system or a program between ws and the disk takes the old file away and then fails to put
//!   the new one there: a replacement that fails keeps the new file unless the old one is
//!   known to have survived, `replace`.)
//! - **Power loss.** The file's content is flushed to disk before the rename, so the new
//!   file is never renamed into place short or empty. The rename itself is not flushed
//!   (that needs the directory synced, which Windows does not offer and the Python never
//!   did): after a power cut the real file may still be the old one, as if the write had
//!   not happened. It is never a mixture. Nothing here promises that the newest write
//!   survives a power cut.
//!
//! - **Private.** On Unix, files are created 0600 and directories 0700, whatever the umask.
//!   On Windows there are no such bits and none are set: a file gets the access rules of
//!   the directory it is created in, which for the state directory (`%LOCALAPPDATA%`) is
//!   the user's own profile. Nothing here tightens or checks Windows access rules.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::owned::{self, Identity};
use super::term;

/// Owner read and write only: what every file in the store is.
pub const PRIVATE: u32 = 0o600;

/// The file's bytes, or `None` when there is no file there (nothing, or a directory, or a
/// path through something that is not a directory). Any other failure is an error.
pub fn read_bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) => match error.kind() {
            io::ErrorKind::NotFound
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::IsADirectory => Ok(None),
            // Windows reports opening a directory as a file as "access denied".
            io::ErrorKind::PermissionDenied if path.is_dir() => Ok(None),
            _ => Err(error),
        },
    }
}

/// What was seen of a path: the sha256 of its content as read (empty when it is not a file)
/// and its mode, or `None` when nothing was there. Two of these differ when the file was
/// rewritten, created, deleted, had its mode changed, or became another kind of thing (a
/// directory, a symbolic link) in between.
pub type Fingerprint = Option<(String, i64)>;

/// The hex SHA-256 of `data`.
pub fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn fingerprint(path: &Path, data: Option<&[u8]>) -> Fingerprint {
    // Whether the path itself is a symbolic link is part of what was seen: a file swapped
    // for a link to the same content (or the reverse) is not the same thing on disk.
    let link = i64::from(path.symlink_metadata().is_ok_and(|meta| meta.is_symlink())) << 40;
    match std::fs::metadata(path) {
        Err(_) if link != 0 => Some((data.map(digest).unwrap_or_default(), -2)),
        Err(_) => data.map(|data| (digest(data), -1)),
        Ok(meta) => {
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::MetadataExt;
                i64::from(meta.mode())
            };
            #[cfg(not(unix))]
            let mode = i64::from(meta.is_dir()) * 2 + i64::from(meta.permissions().readonly());
            Some((data.map(digest).unwrap_or_default(), mode | link))
        }
    }
}

/// Whether what is at a path still has the fingerprint that was taken of it. What cannot be read is no yes.
pub fn is_as_seen((path, was): &(std::path::PathBuf, Fingerprint)) -> bool {
    at_last(|| read_bytes(path)).is_ok_and(|now| fingerprint(path, now.as_deref()) == *was)
}

/// The file's permission bits, or `default` when it cannot be asked (or on Windows).
pub fn mode_bits(path: Option<&Path>, default: u32) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.and_then(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.permissions().mode() & 0o777)
            .unwrap_or(default)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        default
    }
}

/// Whether any execute bit is set. Always false on Windows, which has none.
pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// How the name of every file begins that is to replace `path`: with a dot, which blob cleanup
/// skips. (Then the process's id, and from 0.3.1 a random part.)
fn temp_start(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!(".{name}.ws-tmp-")
}

/// The most that is read of a file to know it again, where nobody has read it whole before.
const COMPARED: u64 = 16 << 20;

/// The sibling a write goes to first: made by this very call, under a name that nothing had, and held
/// until it has its place, or until `replace` does not find it there. So its number is not given to another file
/// meanwhile; and on Windows it is renamed itself, whatever its name is by then, and nobody else can write to it.
struct Temp {
    path: PathBuf,
    made: Identity,
    file: Option<std::fs::File>,
}

impl Temp {
    /// Whether it is still what has its name.
    fn is_there(&self) -> io::Result<bool> {
        Ok(owned::identity(&self.path)? == self.made)
    }

    /// Whether it is what was seen where it was to go, with what was written to it.
    fn is_in_place(&self, now: &io::Result<Seen>, data: &[u8]) -> bool {
        matches!(now, Ok(Some((is, holds))) if *is == self.made && holds == data)
    }

    /// Remove it, if it is. (On Unix another file could take the name between the two calls.)
    fn remove(&self) -> io::Result<()> {
        if self.is_there()? {
            #[cfg(windows)]
            owned::windows::delete(self.file.as_ref().ok_or(io::ErrorKind::NotFound)?)?;
            #[cfg(not(windows))]
            std::fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

/// Remove what is no longer needed, and say it if it stays: it lies beside the file from then on.
fn discard(temp: &Temp) {
    if let Err(error) = temp.remove()
        && !is_gone(&temp.path)
    {
        let path = temp.path.display();
        term::warn(&format!(
            "a temporary file could not be removed ({error}). It is not needed, and would be taken \
             for one that is. Remove it: {path}"
        ));
    }
    #[cfg(test)]
    cut_short::removed();
}

/// The bytes of the ordinary file at `path` and which file it is. No link or other reparse point
/// is followed, nothing is waited for, and no more than `most` bytes are read.
pub(crate) fn read_ordinary(path: &Path, most: u64) -> io::Result<(Identity, Vec<u8>)> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(owned::windows::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let is_ordinary = file.metadata()?.is_file();
    #[cfg(windows)]
    let is_ordinary = is_ordinary
        && owned::windows::information(&file)?.attributes & owned::windows::REPARSE_POINT == 0;
    if !is_ordinary {
        return Err(io::Error::other("it is not an ordinary file"));
    }
    #[cfg(test)]
    cut_short::READ.set(cut_short::READ.get() + 1);
    let mut bytes = Vec::new();
    let more = most.saturating_add(1);
    (&file).take(more).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(io::Error::other(format!("it has more than {most} bytes")));
    }
    Ok((owned::identity_of_open(&file)?, bytes))
}

/// Write `data` to `path` through a sibling temporary file and a rename. The temporary file
/// is created with `mode` (Unix), so a private file is private from its first byte.
pub fn atomic_write(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    atomic_write_if(path, data, mode, &mut || true).map(|_| ())
}

/// The directory of `path`, where its temporary file is made unless another one is named.
fn beside(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

/// `atomic_write` for a file in a directory that something else copies whole, which would take what
/// is left there for one of its own: by way of `by`, a directory of the same file system (no rename leads
/// from another one: that is an error, and never a reason to write beside the file), and what
/// has to be kept after a failure is kept in `aside`, a private directory. A file that is not as it was
/// `before`, or of which that cannot be told, stays, and that is an error: a person may have saved
/// something in it.
pub fn atomic_write_by(
    [by, aside]: [&Path; 2],
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
    before: &Seen,
) -> io::Result<()> {
    std::fs::create_dir_all(beside(path))?;
    let mut still = || is_still(path, before);
    let is_done = replace([by, aside], path, data, mode, true, &mut still)?;
    is_done.then_some(()).ok_or_else(|| io::Error::other(SAVED))
}

/// Remove the file at `path`, if it is still what was seen there `before`: otherwise it stays, and that is an
/// error. One that has gone is none. (It can still be saved between the look and the removal.)
pub fn remove_seen(path: &Path, before: &Seen) -> io::Result<()> {
    if is_gone(path) {
        return Ok(());
    }
    if !is_still(path, before) {
        return Err(io::Error::other(SAVED));
    }
    std::fs::remove_file(path)
}

/// Why a file stays that was to be replaced or removed.
pub const SAVED: &str = "it was changed meanwhile, or whether it was cannot be told";

/// What is said of a copy that stays: its file was replaced, or the copy cannot be read to tell whether it is whole.
const KEPT: &str = "what was written may not be there, so this copy is kept until you remove it";

/// Whether at `path` is still just what was seen there `before`. What cannot be read or compared is no yes.
pub fn is_still(path: &Path, before: &Seen) -> bool {
    let most = before.as_ref().map_or(0, |(_, bytes)| bytes.len() as u64);
    seen_at_last(path, most).is_ok_and(|now| now == *before)
}

/// `atomic_write` into a directory that must already be there: a file whose directory has
/// gone is an error, and the directory is not made again (a run's record is never written
/// into a directory it did not make).
pub fn atomic_write_existing(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    replace([beside(path); 2], path, data, mode, false, &mut || true).map(|_| ())
}

/// `atomic_write`, with one question asked at the last moment: the temporary file is
/// written and flushed first, then `still` is asked, and only on `true` is it renamed
/// into place. On `false` the temporary file is removed and nothing has changed
/// (`Ok(false)`); but where the file has gone since this was called, that is an error, and the new one is
/// kept, as after any other failure. This is for a writer that read the file, prepared its replacement, and
/// must not replace a file that has changed since: the question is asked as close to the
/// replacement as it can be, and again before each further try where something is there. It is
/// not a lock: another writer can still replace the file between the answer and the rename.
///
/// The temporary file is one that this very call made, under a name that nothing had: no other
/// writer's is touched, nor one that was left.
pub fn atomic_write_if(
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
    still: &mut dyn FnMut() -> bool,
) -> io::Result<bool> {
    std::fs::create_dir_all(beside(path))?;
    replace([beside(path); 2], path, data, mode, false, still)
}

/// What they have in common. The new file is removed after a failure only where the previous one is
/// known to have survived it: the same file, with the same bytes. Otherwise it may be the last whole
/// copy, so it is kept, and the error says where and why. `was_there`: the caller has read the previous
/// one, which can have gone before this looks for it.
///
/// `Ok(true)` says one of two things, and no more: the very file that was made was read at its place, with
/// just these bytes; or the system said that the rename was done, and by now another file has the name (a
/// later writer's, also one that came while this one was waited for), or it cannot be told what has it, if
/// anything (no permission, a failing disk, a directory above it that is none any more). It does not say that it is
/// there still. Where the system says that nothing has the name, or that file has other bytes, it is an error.
/// `put_back` asks for more: only the chosen bytes, read again at their place, are a success there.
pub(crate) fn replace(
    [by, aside]: [&Path; 2],
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
    was_there: bool,
    still: &mut dyn FnMut() -> bool,
) -> io::Result<bool> {
    let is_long = path.symlink_metadata().map_or(0, |is| is.len());
    let most = COMPARED.max(is_long).max(data.len() as u64);
    let (was, before) = (owned::identity(path).ok(), seen(path, most));
    // (Before the last look: a disk of Windows takes a while to say it.)
    let to = in_full(path)?;
    let mut temp = write_temp(by, path, data, mode)?;
    let ended = if still() {
        rename_over(&temp, &to, was, still)
    } else if (was_there || was.is_some()) && is_gone(path) {
        Err(io::Error::other("it was not replaced"))
    } else {
        discard(&temp);
        return Ok(false);
    };
    #[cfg(test)]
    cut_short::reached("has its name");
    // (Once renamed it has no other name. What is found by its first one all the same is the very file that is hidden:
    // that is neither removed, nor is it said to be kept there.)
    ended.iter().for_each(|()| temp.path.clear());
    // (On a disk of Windows WSL 2 does not find what was renamed as long as anything holds it. Only then it is let
    // go: held, its number is not given to another file, which would be taken for it.)
    temp.file.take_if(|_| cfg!(unix) && is_gone(path));
    #[cfg(test)]
    cut_short::reached("to be looked at");
    // (Something else may hold it a little longer: another process, or the system itself. Only what was renamed is
    // waited for, only as long as nothing has the name, and for a second at most. Should this process be ended
    // meanwhile, nothing else would say what was there: so that is written once more first, and where it cannot be,
    // nothing is waited for.)
    let is_hidden = || cfg!(unix) && ended.is_ok() && is_gone(path);
    let again = || {
        let there = if by == aside { Ok(()) } else { own_dir(aside) };
        there.and_then(|()| write_temp(aside, path, data, mode))
    };
    let spare = is_hidden().then(again).and_then(Result::ok);
    // (Somebody can have removed or changed it. That it cannot be read just now ends no wait, as long as it may be there;
    // but in the end it is not taken for a whole one: another one is written, where there is room.)
    let whole = |t: &Temp| t.is_in_place(&seen(&t.path, most), data);
    let stays = |t: &Temp| match seen(&t.path, most) {
        Err(_) => t.is_there().unwrap_or(!is_gone(&t.path)),
        now => t.is_in_place(&now, data),
    };
    let started = std::time::Instant::now();
    while spare.as_ref().is_some_and(stays) && is_hidden() && started.elapsed().as_secs() < 1 {
        #[cfg(test)]
        cut_short::waited();
        std::thread::sleep(A_MOMENT);
    }
    let now = seen(path, most);
    let sign = aside.join(temp_start(path) + "0");
    let say = |spare: &Temp| term::warn(&format!("{}: {KEPT}", spare.path.display()));
    let error = match &ended {
        // (Also where a failure was reported: a network can lose the answer.)
        _ if temp.is_in_place(&now, data) => {
            spare.iter().for_each(discard);
            // (What an earlier one said with an empty file, as below, is over.)
            let _ = seen(&sign, 0).map(|it| it.map(|_| std::fs::remove_file(&sign)));
            return Ok(true);
        }
        // (What cannot be read is not called changed. And this one had the place: another file that
        // has it now came later, from a writer that asks for no lock. Whether that one knows of what
        // was written here nobody can tell, so what was waited with stays.)
        Ok(()) if now.is_err() || matches!(&now, Ok(Some((is, _))) if *is != temp.made) => {
            spare.iter().filter(|it| stays(it)).for_each(say);
            return Ok(true);
        }
        _ => ended.err().unwrap_or_else(|| io::Error::other(CHANGED)),
    };
    let why = match (&before, now) {
        (Ok(Some(before)), Ok(Some(now))) if *before == now => {
            discard(spare.as_ref().unwrap_or(&temp));
            return Err(error);
        }
        (_, Ok(None)) => "it is not there now (look again first: it may only be hidden)",
        (Ok(_), Ok(Some(_))) => "what is there now is not what was there before",
        _ => "whether it is as it was before cannot be told",
    };
    let words = error.to_string();
    let words = words.split(" (os error").next().unwrap_or(&words);
    // (Its name can be another file's by now, or nobody's, and there it may not be allowed to stay:
    // what it held is written once more, and only then it is removed.)
    // (Where that fails too, and neither name has anything, an empty file says that something was there: the next ws
    // would begin a new registry or index, over what may only be hidden. It has a name that no file had: what is hidden
    // may be found by the name that it had before. What is kept elsewhere, of a dotfile, is begun by nobody.)
    let is_lost = || by == aside && is_gone(path) && is_gone(&temp.path);
    let mark = |_: &io::Error| drop(is_lost().then(|| std::fs::File::create_new(&sign)));
    // (A copy that cannot be read now may be a whole one. It stays, whether there is another one or not, and is named.)
    spare.iter().filter(|t| !whole(t) && stays(t)).for_each(say);
    let new = match spare.filter(whole).map_or_else(again, Ok).inspect_err(mark) {
        Ok(again) => {
            discard(&temp);
            format!("kept: {}", again.path.display())
        }
        Err(_) if temp.is_there().unwrap_or(false) => format!("kept: {}", temp.path.display()),
        Err(error) => format!("not seen under its name now, nor to be written again: {error}"),
    };
    let said = format!("{words}: {why}, and what was to replace it is {new}");
    Err(io::Error::new(error.kind(), said))
}

/// Whether nothing at all has the name `path` (a link to nowhere has it).
pub(crate) fn is_gone(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// Everything in the directory `dir`, or why that cannot be told: never a part of it. (`NotFound` is
/// said of `dir` alone, and not of an entry that went while they were read.)
pub(crate) fn entries(dir: &Path) -> io::Result<Vec<std::fs::DirEntry>> {
    let listed = std::fs::read_dir(dir)?;
    #[cfg(test)]
    let listed = cut_short::listed(dir, listed);
    let all: io::Result<Vec<_>> = listed.collect();
    all.map_err(|error| io::Error::other(format!("not all of {} is seen: {error}", dir.display())))
}

/// Whether `path`, which cannot be found, is a link to nowhere or lies behind one: what that leads to
/// may only be away.
pub(crate) fn leads_nowhere(path: &Path) -> bool {
    let there = path.ancestors().find(|path| !is_gone(path));
    there.is_some_and(|path| path.is_symlink() && !path.exists())
}

/// The files beside `path` that have the name of one that was to replace it, those of an older `ws`
/// included. Of a directory that cannot be listed whole that is what is said (`Err`), and never
/// "there are none".
pub(crate) fn left_beside(path: &Path) -> Result<Vec<PathBuf>, String> {
    let dir = beside(path);
    let entries = entries(dir).or_else(|error| match error.kind() {
        io::ErrorKind::NotFound => Ok(Vec::new()),
        // (Windows says it also of a link to a directory that was made as one to a file. A file that
        // lies there is found by its name.)
        io::ErrorKind::NotADirectory if !leads_nowhere(dir) => Ok(Vec::new()),
        _ => Err(format!(
            "whether a file that was to replace it lies beside it cannot be told: {error}"
        )),
    })?;
    let start = temp_start(path);
    let is_one = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.strip_prefix(&start).is_some_and(is_temp_end)
    };
    let paths = entries.iter().map(std::fs::DirEntry::path);
    let mut left: Vec<PathBuf> = paths.filter(is_one).collect();
    // (The newest first: not all may be looked at.)
    left.sort_by_cached_key(|path| {
        std::cmp::Reverse(path.symlink_metadata().and_then(|m| m.modified()).ok())
    });
    Ok(left)
}

/// A process's id, and from 0.3.1 the random part.
fn is_temp_end(end: &str) -> bool {
    let (id, random) = end.split_once('-').unwrap_or((end, "0123456789abcdef"));
    let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    id.parse::<u32>().is_ok() && random.len() == 16 && random.bytes().all(is_hex)
}

/// How many of the files that were to replace one are looked at, to name them and to put one back.
const LOOKED_AT: usize = 32;

/// What a person has to know of a file that is not there, if one that was to replace it may lie
/// beside it, or if it is there again. `None`: there is none. `whole` says how many entries the bytes
/// of one have, or why they are none; `most` is what is read of each. Nothing is chosen, changed or
/// put back here.
pub(crate) fn interrupted(
    path: &Path,
    most: u64,
    whole: &dyn Fn(&[u8]) -> Result<usize, String>,
) -> Option<String> {
    let left = match left_beside(path) {
        _ if path.exists() => {
            return Some("it was not there just now, and is again: run this once more".to_string());
        }
        Ok(left) if left.is_empty() => return None,
        Ok(left) => left,
        Err(why) => return Some(format!("it is not there, and {why}")),
    };
    let mut said =
        "it is not there (look again first: it may only be hidden), but what was to replace it is, or an empty file that stands for it: \
                    most likely a replacement or a first write was interrupted. ws does not choose or restore one:"
            .to_string();
    for file in left.iter().take(LOOKED_AT) {
        said.push_str(&format!("\n  {}", file.display()));
        if let Ok((bytes, Ok(when))) = file.symlink_metadata().map(|m| (m.len(), m.modified())) {
            let when = chrono::DateTime::<chrono::Local>::from(when).format("%Y-%m-%d %H:%M:%S");
            said.push_str(&format!(" ({bytes} bytes, {when})"));
        }
        let read = read_ordinary(file, most).map_err(|error| error.to_string());
        match read.and_then(|(_, bytes)| Ok((whole(&bytes)?, digest(&bytes)))) {
            Err(why) => said.push_str(&format!(": not usable: {why}")),
            Ok((entries, digest)) => said.push_str(&format!(
                ": whole, {entries} entries. To put it back (ws 0.3.1 or later; an older one begins anew):\n    ws baseline put-back {digest}"
            )),
        }
    }
    if left.len() > LOOKED_AT {
        let more = left.len() - LOOKED_AT;
        said.push_str(&format!("\n  and {more} more, which were not looked at"));
    }
    said.push_str(
        "\n  One that is put back is copied: delete these files when all is well again. To begin anew \
         instead, move all of them to another directory",
    );
    Some(said)
}

/// Put one of the files that `interrupted` says are whole where `path` is not, as a person asked for it by
/// its `digest`: a copy of just those bytes, never over something, and not tried twice. What it is copied
/// from stays. `false`: none is so. It is put back only where those bytes were read again at that place:
/// everything else is said, and what is there then is not touched.
pub(crate) fn put_back(
    path: &Path,
    most: u64,
    whole: &dyn Fn(&[u8]) -> Result<usize, String>,
    digest: &str,
) -> Result<bool, String> {
    let bytes = |file: &PathBuf| Some(read_ordinary(file, most).ok()?.1);
    let is_it = |bytes: &Vec<u8>| self::digest(bytes) == digest && whole(bytes).is_ok();
    let left = left_beside(path)?;
    let mut newest = left.iter().take(LOOKED_AT).filter_map(bytes);
    let Some(data) = newest.find(is_it) else {
        return Ok(false);
    };
    let why = |error: io::Error| format!("{}: {error}", path.display());
    let temp = write_temp(beside(path), path, &data, Some(PRIVATE)).map_err(why)?;
    let ended = in_full(path).and_then(|to| rename_once(&temp, &to, false));
    #[cfg(test)]
    cut_short::reached("installed");
    let now = seen_at_last(path, COMPARED);
    // (On Linux it has two names now. No `ws` writes to one like its first, should that stay.)
    discard(&temp);
    let what = match (ended, now) {
        (_, now) if temp.is_in_place(&now, &data) => return Ok(true),
        // (Some file systems have another number for it under its second name.)
        (Ok(()), Ok(Some((_, now)))) if now == data => return Ok(true),
        (Err(error), Ok(_)) => return Err(why(error)),
        (Err(error), Err(_)) => format!("whether it has its place cannot be told ({error})"),
        (Ok(()), Ok(_)) => "another program changed it right after it had its place".to_string(),
        (Ok(()), Err(error)) => format!("it has its place, but it cannot be read again ({error})"),
    };
    Err(format!(
        "{}: {what}. Look at it before ws is used: what it was copied from is still there",
        path.display()
    ))
}

/// What is at a path, to know it again: nothing, or an ordinary file (of no more than `most` bytes).
pub type Seen = Option<(Identity, Vec<u8>)>;

/// Another process of this account put something else there, or wrote to it, in that moment.
const CHANGED: &str = "another program changed it while it was replaced, or it is not found yet";

pub fn seen(path: &Path, most: u64) -> io::Result<Seen> {
    match read_ordinary(path, most) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        found => {
            #[cfg(test)]
            if found.is_err() {
                cut_short::reached("unread");
            }
            found.map(Some)
        }
    }
}

/// What `ask` says of a file, and asked again where that is only held for now (`is_held`).
pub fn at_last<T>(ask: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let started = std::time::Instant::now();
    loop {
        match ask() {
            Err(error) if is_held(&error, started) => std::thread::sleep(A_MOMENT),
            now => return now,
        }
    }
}

/// `seen`, asked so.
pub fn seen_at_last(path: &Path, most: u64) -> io::Result<Seen> {
    at_last(|| seen(path, most))
}

fn write_temp(by: &Path, to: &Path, data: &[u8], mode: Option<u32>) -> io::Result<Temp> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode.unwrap_or(0o666));
    }
    #[cfg(windows)]
    {
        use owned::windows::{DELETE, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES};
        use std::os::windows::fs::OpenOptionsExt;
        let (to_read, to_remove) = (0x1, 0x4);
        options.access_mode(FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES | DELETE);
        options.share_mode(to_read | to_remove); // (and not to write)
    }
    // (A name that is taken all the same is an error, as every other one.)
    let end = format!("{}-{:016x}", std::process::id(), owned::random());
    let path = by.join(temp_start(to) + &end);
    let file = options.open(&path)?;
    let made = owned::identity_of_open(&file)?;
    let filled = fill(&file, data, mode);
    #[cfg(test)]
    let filled = cut_short::filled(by, &file, filled);
    let file = Some(file);
    let temp = Temp { path, made, file };
    if let Err(error) = filled {
        discard(&temp);
        return Err(error);
    }
    Ok(temp)
}

fn fill(mut file: &std::fs::File, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    file.write_all(data)?;
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        // Past the umask.
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    // A failed write can surface only now (a full disk or a quota on a network home reports
    // at flush or close). Find out before the rename puts a short file in the real one's place.
    file.sync_all()
}

/// On Windows another program can hold a file for a moment (endpoint protection opens what was written),
/// which fails what is done to it with "access denied" or "sharing violation": those two, and only those,
/// are tried again, each thing that is done for at most a second from its first try. (A replacement of a dotfile
/// looks, renames and looks once more: about three seconds at worst.)
fn is_held(error: &io::Error, since: std::time::Instant) -> bool {
    let is_one = cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32));
    is_one && since.elapsed() < std::time::Duration::from_secs(1)
}

/// How long is waited before it is tried again, at first.
const A_MOMENT: std::time::Duration = std::time::Duration::from_millis(10);

/// Rename, replacing what is there; where one of the two files is held (`is_held`), again. It is tried again
/// only where nothing is there now, or the file that was there before (`was`) and `still` says yes: another
/// one that came meanwhile stays, and so does what `still` looks at.
fn rename_over(
    temp: &Temp,
    to: &Path,
    was: Option<Identity>,
    still: &mut dyn FnMut() -> bool,
) -> io::Result<()> {
    let started = std::time::Instant::now();
    let mut wait = A_MOMENT;
    let mut ended = rename_once(temp, to, true);
    while let Err(error) = &ended {
        if !is_held(error, started) {
            break;
        }
        #[cfg(test)]
        cut_short::reached("refused");
        std::thread::sleep(wait);
        wait = (wait * 2).min(std::time::Duration::from_millis(100));
        let over = match owned::identity(to) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            // (It cannot be told now: it is asked again.)
            Err(_) => continue,
            Ok(now) if Some(now) == was && still() => true,
            Ok(_) => break,
        };
        ended = rename_once(temp, to, over);
    }
    ended
}

/// Only the file that was made for it gets the name: `over` what has it, or only where nothing has. On
/// Windows it is renamed itself, and on Linux it is given a second name itself, whatever its first name
/// leads to by then. Only to replace something on Linux a file has to be named: one that takes the name
/// between the look and the rename, two calls after one another, is put in place. That is an error then:
/// the system knows the name that the file which was made has, or had last. `to` is given `in_full`.
fn rename_once(temp: &Temp, to: &Path, over: bool) -> io::Result<()> {
    #[cfg(test)]
    cut_short::reached("to be renamed");
    #[cfg(debug_assertions)]
    if let Some(error) = refused_for_a_test(&temp.path, to) {
        return Err(error);
    }
    let file = temp.file.as_ref().ok_or(io::ErrorKind::NotFound)?;
    #[cfg(windows)]
    return owned::windows::rename(file, to, over);
    #[cfg(not(windows))]
    let fd = std::os::fd::AsRawFd::as_raw_fd(file);
    #[cfg(not(windows))]
    let itself = format!("/proc/self/fd/{fd}");
    #[cfg(not(windows))]
    if over {
        if !temp.is_there()? {
            let why = "another file has the name of the one that was to replace it";
            return Err(io::Error::other(why));
        }
        let last = std::fs::rename(&temp.path, to).and_then(|()| std::fs::read_link(itself))?;
        if last != to && last != Path::new(&format!("{} (deleted)", to.display())) {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    } else {
        use std::os::unix::ffi::OsStrExt;
        let from = std::ffi::CString::new(itself)?;
        let to = std::ffi::CString::new(to.as_os_str().as_bytes())?;
        let (here, follow) = (libc::AT_FDCWD, libc::AT_SYMLINK_FOLLOW);
        // SAFETY: two NUL-terminated paths that outlive the call.
        match unsafe { libc::linkat(here, from.as_ptr(), here, to.as_ptr(), follow) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

/// `path` as the system calls it, which Windows takes whatever its length is.
fn in_full(path: &Path) -> io::Result<PathBuf> {
    #[cfg(test)]
    cut_short::reached("its place");
    let path = std::path::absolute(path)?;
    // (Some drivers of virtual disks cannot say it: then as it is.)
    let dir = resolved(beside(&path)).unwrap_or(beside(&path).to_path_buf());
    Ok(dir.join(path.file_name().unwrap_or_default()))
}

/// `path` with every link followed, also where it, or a part of it, is not there yet (a link to nowhere counts as
/// such a part). Where something that is there does not say where it leads, that is an error.
pub fn resolved(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if let Ok(real) = path.canonicalize() {
        return Ok(real);
    }
    let root = path.ancestors().last().unwrap_or(&path);
    let rest = path.strip_prefix(root).unwrap_or(&path).components();
    rest.fold(root.canonicalize(), |at, part| match (at?, part) {
        // (After what is not there `..` leads back, to what may be there.)
        (at, std::path::Component::ParentDir) => Ok(at.parent().unwrap_or(&at).to_path_buf()),
        (at, part) => match at.join(part).canonicalize() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(at.join(part)),
            real => real,
        },
    })
}

/// Debug builds only (the tests' builds): `WS_DEBUG_REPLACE=<how>:<file name>` makes the
/// replacement of a file of that name fail (or of one whose path ends so: whole components).
/// `refused`: the old one stays. `gone`: its name is gone. `killed`: so is this process, right after
/// it. `late`: it is gone for a while, and then replaced. `made`: it is replaced, and the failure is
/// only said.
#[cfg(debug_assertions)]
fn refused_for_a_test(from: &Path, to: &Path) -> Option<io::Error> {
    let asked = std::env::var("WS_DEBUG_REPLACE").ok()?;
    let (how, name) = asked.split_once(':')?;
    if !to.ends_with(name) {
        return None;
    }
    // (Asked again, as on Windows, after it was `made`: that stays.)
    if how != "refused" && from.exists() {
        let _ = std::fs::remove_file(to);
    }
    if how == "made" {
        let _ = std::fs::rename(from, to);
    }
    match how {
        "killed" => std::process::abort(),
        "late" => {
            std::thread::sleep(std::time::Duration::from_millis(400));
            None
        }
        _ => Some(io::Error::from_raw_os_error(5)),
    }
}

/// `path` as a directory only its owner can enter (0700): created so, or tightened. Missing
/// parents are created with the default mode; only `path` itself is made private.
pub fn private_dir(path: &Path) -> io::Result<()> {
    if !path.is_dir() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match make_private(path) {
            // Another process made it first: fine, if it is a directory.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => {}
            Err(error) => return Err(error),
            Ok(()) => {}
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// `private_dir`, and no link to one: what is put there stays there.
pub fn own_dir(path: &Path) -> io::Result<()> {
    if path.is_symlink() {
        return Err(io::Error::other("it is a link"));
    }
    private_dir(path)
}

/// Create one directory, 0700 from the start. Fails if it exists: that is how a backup set
/// is claimed.
pub fn make_private(path: &Path) -> io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// A private scratch directory (0700, made new: a name that is taken, by anything, is not
/// used), removed with what is in it when dropped. Nothing that must outlive this process
/// goes in one, and a process that is about to become another (`process::hand_over`) drops
/// its own first.
pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub(crate) fn new(prefix: &str) -> io::Result<Scratch> {
        Scratch::within(&std::env::temp_dir(), prefix)
    }

    pub(crate) fn within(base: &Path, prefix: &str) -> io::Result<Scratch> {
        for n in 0..1000u32 {
            let dir = base.join(format!("{prefix}{}-{n}", std::process::id()));
            match make_private(&dir) {
                Ok(()) => return Ok(Scratch(dir)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("no free scratch directory name"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The tests' own (it is in no other build, a debug one included): the listing of a directory that
/// fails after some of its entries, as a network or a failing disk makes it, and a directory whose disk
/// is full.
#[cfg(test)]
pub(crate) mod cut_short {
    use std::cell::RefCell;
    use std::fs::{DirEntry, File, ReadDir};
    use std::io;
    use std::path::{Path, PathBuf};

    type Then = (&'static str, Box<dyn FnOnce()>);

    thread_local! {
        static CUT: RefCell<Option<(PathBuf, usize, io::ErrorKind)>> = const { RefCell::new(None) };
        static FULL: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
        static MEANWHILE: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static AFTERWARDS: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static AT: RefCell<Vec<Then>> = const { RefCell::new(Vec::new()) };
        /// How many files have been read (`read_ordinary`).
        pub(crate) static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        /// How many times it was waited for a file to be found under its new name (`replace`).
        pub(crate) static WAITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// Do `what` once, when `point` is reached next: "installed" (one was put back, and is not
    /// looked at yet), "unread" (a file could not be read to compare it), "refused" (Windows
    /// refused a rename, which is tried again), "its place" (where a new file goes is worked out),
    /// "to be renamed", "has its name" (or was not renamed),
    /// "to be looked at" (right after that), "waited for" (it is not found, and waited for) and "missed" (the same, for
    /// what has hidden it), "to be changed" (a reconcile has looked at everything, and writes next).
    pub(crate) fn at(point: &'static str, what: impl FnOnce() + 'static) {
        AT.with_borrow_mut(|all| all.push((point, Box::new(what))));
    }

    pub(crate) fn reached(point: &'static str) {
        let what = AT.with_borrow_mut(|all| {
            let n = all.iter().position(|(at, _)| *at == point)?;
            Some(all.remove(n).1)
        });
        if let Some(what) = what {
            what();
        }
    }

    pub(crate) fn waited() {
        WAITED.set(WAITED.get() + 1);
        reached("waited for");
        reached("missed");
    }

    /// Do `what` once, right after the next temporary file is whole.
    pub(crate) fn meanwhile(what: impl FnOnce() + 'static) {
        MEANWHILE.set(Some(Box::new(what)));
    }

    /// Do `what` once, right after the next temporary file is removed: before a writer reads anew.
    pub(crate) fn afterwards(what: impl FnOnce() + 'static) {
        AFTERWARDS.set(Some(Box::new(what)));
    }

    pub(crate) fn removed() {
        if let Some(what) = AFTERWARDS.take() {
            what();
        }
    }

    /// Run `act`, for which only the first bytes of each new file in `dir` find room.
    pub(crate) fn full<T>(dir: &Path, act: impl FnOnce() -> T) -> T {
        fill_up(Some(dir));
        let done = act();
        fill_up(None);
        done
    }

    /// From now on only the first bytes of each new file in `dir` find room. (`None`: all do again.)
    pub(crate) fn fill_up(dir: Option<&Path>) {
        FULL.set(dir.map(Path::to_path_buf));
    }

    pub(crate) fn filled(dir: &Path, file: &File, done: io::Result<()>) -> io::Result<()> {
        if let Some(what) = MEANWHILE.take() {
            what();
        }
        if FULL.with_borrow(|full| full.as_deref() != Some(dir)) {
            return done;
        }
        file.set_len(3)?;
        Err(io::Error::from(io::ErrorKind::StorageFull))
    }

    /// Run `act`, for which each listing of `dir` fails with `kind` after `entries` of them.
    pub(crate) fn listing<T>(
        dir: &Path,
        entries: usize,
        kind: io::ErrorKind,
        act: impl FnOnce() -> T,
    ) -> T {
        CUT.set(Some((dir.to_path_buf(), entries, kind)));
        let done = act();
        CUT.set(None);
        done
    }

    pub(crate) fn listed(
        dir: &Path,
        all: ReadDir,
    ) -> Box<dyn Iterator<Item = io::Result<DirEntry>>> {
        // (Whichever way it is named: on Windows a name can have a short form.)
        let is_it = |cut: &Path| cut.canonicalize().ok() == dir.canonicalize().ok();
        match CUT.with_borrow(Clone::clone) {
            Some((cut, entries, kind)) if is_it(&cut) => Box::new(
                all.take(entries)
                    .chain(std::iter::once(Err(io::Error::from(kind)))),
            ),
            _ => Box::new(all),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ws-fs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temporary_file() {
        let dir = scratch("atomic");
        let file = dir.join("sub").join("index");
        atomic_write(&file, b"one", Some(PRIVATE)).unwrap();
        atomic_write(&file, b"two", Some(PRIVATE)).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        let names: Vec<_> = std::fs::read_dir(dir.join("sub"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["index"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Where a directory should be there is a file: nothing lies in it, which is no "cannot be told".
    #[test]
    fn nothing_lies_beside_a_name_below_a_file() {
        let dir = scratch("below-a-file");
        let file = dir.join("file");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(left_beside(&file.join("index")), Ok(Vec::new()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A link to a directory that was made as one to a file (`mklink` without `/D`): files are found
    /// through it. Whether it can be listed or not, one that lies there is not missed without a word.
    #[cfg(windows)]
    #[test]
    fn nothing_is_hidden_by_a_link_of_the_other_kind() {
        let dir = scratch("other-kind");
        let real = dir.join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join(".index.ws-tmp-77"), b"x").unwrap();
        let link = dir.join("link");
        if let Err(error) = std::os::windows::fs::symlink_file(&real, &link) {
            println!("not shown here: a symbolic link cannot be made ({error})");
            return;
        }
        let left = left_beside(&link.join("index"));
        let is_missed = left.as_ref().is_ok_and(Vec::is_empty);
        let listed = std::fs::read_dir(&link).map(|_| ());
        let found = std::fs::read(link.join(".index.ws-tmp-77"));
        println!(
            "{left:?}; listed: {listed:?}; a directory: {}; the file: {found:?}",
            link.is_dir()
        );
        assert!(!is_missed);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Asked of a file that was not there a moment ago and is again (it was put back, or replaced
    /// just now): that is no "there never was one".
    #[test]
    fn one_that_is_back_is_no_none() {
        let dir = scratch("back");
        let file = dir.join("index");
        let whole = |_: &[u8]| Ok(1);
        assert_eq!(interrupted(&file, 10, &whole), None);
        std::fs::write(&file, b"x").unwrap();
        let said = interrupted(&file, 10, &whole).expect("it is there");
        assert!(said.contains("is again"), "{said}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// How a listing ends early: after how many entries, and with what. `NotFound` too: an entry or
    /// the whole directory can go while it is read, on a network above all.
    const CUTS: [(usize, io::ErrorKind); 6] = [
        (0, io::ErrorKind::NotFound),
        (1, io::ErrorKind::NotFound),
        (2, io::ErrorKind::NotFound),
        (0, io::ErrorKind::Other),
        (1, io::ErrorKind::PermissionDenied),
        (2, io::ErrorKind::Interrupted),
    ];

    /// A listing that ends early is no list, and above all no empty one. A directory that was never
    /// there has nothing in it.
    #[test]
    fn a_listing_that_ends_early_is_none() {
        let dir = scratch("cut");
        let file = dir.join("index");
        assert_eq!(left_beside(&dir.join("never/there/index")), Ok(Vec::new()));
        assert_eq!(left_beside(&file), Ok(Vec::new()));
        for name in ["a", "b", ".index.ws-tmp-77"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(left_beside(&file).unwrap().len(), 1);
        for (entries, kind) in CUTS {
            let left = cut_short::listing(&dir, entries, kind, || left_beside(&file));
            let said = left.expect_err("it was not listed whole");
            assert!(said.contains("cannot be told"), "{entries}, {kind}: {said}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// So the registry is not begun anew: not where the state directory cannot be listed whole.
    #[test]
    fn a_listing_that_ends_early_begins_no_registry() {
        use crate::workspace::registry;
        let dir = scratch("cut-registry");
        let file = dir.join("workspaces.json");
        for name in ["a", "b", ".workspaces.json.ws-tmp-77"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        for (entries, kind) in CUTS {
            let (looked, recorded) = cut_short::listing(&dir, entries, kind, || {
                let record = registry::record_at(&file, "s", "/p", "now", &|_| Ok(()), &mut |_| {});
                (registry::look(&file).is_err(), record)
            });
            assert!(looked, "{entries}, {kind}: it was taken for absent");
            let said = recorded.expect_err("a new one was begun");
            assert!(said.contains("cannot be told"), "{entries}, {kind}: {said}");
            assert!(!file.exists());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Nor the baseline index; and no stored content is removed where the store's directory, or that
    /// of the contents, cannot be listed whole.
    #[test]
    fn a_listing_that_ends_early_begins_no_index_and_removes_no_content() {
        use crate::dotfiles::store::{IndexState, Store};
        let dir = scratch("cut-index");
        let (root, blobs) = (dir.join("dotfiles"), dir.join("dotfiles/blobs"));
        let stored = || std::fs::read_dir(&blobs).unwrap().count();
        let mut store = Store::open(&root, "/h");
        for n in 0..4 {
            store.record(&format!("k{n}"), format!("v{n}").as_bytes(), "~/.k", "test");
        }
        assert!(store.save());
        let (index, left) = (
            root.join("baseline.json"),
            root.join(".baseline.json.ws-tmp-77"),
        );
        // Interrupted: only what was to replace it is there.
        std::fs::rename(&index, &left).unwrap();
        for (entries, kind) in CUTS {
            cut_short::listing(&root, entries, kind, || {
                let mut store = Store::open(&root, "/h");
                assert!(
                    matches!(store.state(), IndexState::Interrupted(_)),
                    "{entries}, {kind}: {:?}",
                    store.state()
                );
                store.record("other", b"another", "~/.other", "test");
                store.save();
            });
            assert!(
                !index.exists(),
                "{entries}, {kind}: another index was begun"
            );
            assert_eq!(stored(), 4, "{entries}, {kind}");
        }
        std::fs::rename(&left, &index).unwrap();
        // Whole, and one record goes: its content is not needed any more, and stays all the same
        // where another index may lie there, or where not every content was seen.
        for (cut, kept) in [(&root, true), (&blobs, true), (&dir, false)] {
            for (entries, kind) in CUTS {
                let mut store = Store::open(&root, "/h");
                assert!(store.record(
                    "extra",
                    format!("{entries}{kind}").as_bytes(),
                    "~/.e",
                    "test"
                ));
                assert!(store.save());
                store.forget("extra");
                let before = stored();
                cut_short::listing(cut, entries, kind, || assert!(store.save()));
                let removed = before - stored();
                assert_eq!(removed == 0, kept, "{}: {entries}, {kind}", cut.display());
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What can happen to a temporary file's name before its rename: `true` where the file itself is
    /// still there, under another name.
    type Taken = (&'static str, fn(&Path) -> bool);
    const TAKEN: [Taken; 5] = [
        ("another file has it", |at| {
            std::fs::write(at.with_file_name("theirs"), b"theirs").unwrap();
            std::fs::rename(at.with_file_name("theirs"), at).unwrap();
            false
        }),
        ("a directory has it", |at| {
            std::fs::remove_file(at).unwrap();
            std::fs::create_dir(at).unwrap();
            false
        }),
        ("nothing has it", |at| {
            std::fs::remove_file(at).unwrap();
            false
        }),
        ("it was moved", |at| {
            std::fs::rename(at, at.with_file_name("moved")).unwrap();
            true
        }),
        ("it was moved, and another has its name", |at| {
            std::fs::rename(at, at.with_file_name("moved")).unwrap();
            std::fs::write(at, b"theirs").unwrap();
            true
        }),
    ];

    /// What gets the name is the file that was made for it or nothing at all, whatever has its first
    /// name by then: Windows renames through the handle, and Linux names the open file. (Over another
    /// file Linux has to go by the first name, and refuses where that is not its own any more.)
    #[test]
    fn only_the_file_that_was_made_gets_the_name() {
        for over in [false, true] {
            for (n, (what, take)) in TAKEN.into_iter().enumerate() {
                let dir = scratch(&format!("taken-{over}-{n}"));
                let to = dir.join("index");
                if over {
                    std::fs::write(&to, b"before").unwrap();
                }
                let temp = write_temp(&dir, &to, b"ours", None).unwrap();
                let is_still_there = take(&temp.path);
                let ended = rename_once(&temp, &to, over);
                let goes = is_still_there && (cfg!(windows) || !over);
                assert_eq!(ended.is_ok(), goes, "{what}, over: {over}: {ended:?}");
                let now = std::fs::read(&to).ok();
                let holds = match (goes, over) {
                    (true, _) => Some(&b"ours"[..]),
                    (false, true) => Some(&b"before"[..]),
                    (false, false) => None,
                };
                assert_eq!(now.as_deref(), holds, "{what}, over: {over}");
                // (And nothing of anybody else's is removed.)
                let first = temp.path.clone();
                let theirs = what_is(&first);
                discard(&temp);
                assert_eq!(what_is(&first), theirs, "{what}, over: {over}");
                drop(temp);
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }
    }

    /// Another program replaces the file all the time, without the lock that `ws` has for it (0.1.19
    /// does): each of ours is done all the same, and leaves nothing.
    #[cfg(unix)]
    #[test]
    fn replacements_by_another_program_are_no_failure_of_ours() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = scratch("beside-another");
        for name in ["index", "index (deleted)"] {
            let (to, theirs) = (dir.join(name), dir.join("theirs"));
            std::fs::write(&to, b"before").unwrap();
            let is_done = AtomicBool::new(false);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    while !is_done.load(Ordering::Relaxed) {
                        std::fs::write(&theirs, b"theirs").unwrap();
                        std::fs::rename(&theirs, &to).unwrap();
                    }
                });
                let ended: Vec<_> = (0..200).map(|_| atomic_write(&to, b"ours", None)).collect();
                is_done.store(true, Ordering::Relaxed);
                for ended in ended {
                    ended.unwrap();
                }
            });
            assert_eq!(left_beside(&to).unwrap(), Vec::<PathBuf>::new());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Another program puts its file under the temporary name all the time, so that it is that one now
    /// and then that is put in place, between the look and the rename (Linux; on Windows no name is gone
    /// by): it is never called ours, and what was to be written is whole somewhere.
    #[cfg(unix)]
    #[test]
    fn what_is_put_in_place_for_ours_is_never_called_ours() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = scratch("in-the-gap");
        let to = dir.join("index");
        // (As the program does: the directory for temporary files can lie behind a link.)
        let place = in_full(&to).unwrap();
        let (mut before, mut between) = (0, 0);
        for _ in 0..4000 {
            if between == 20 {
                break;
            }
            std::fs::write(&to, b"before").unwrap();
            std::fs::write(dir.join("theirs"), b"theirs").unwrap();
            let temp = write_temp(&dir, &to, b"ours", None).unwrap();
            let is_ready = AtomicBool::new(false);
            let ended = std::thread::scope(|scope| {
                scope.spawn(|| {
                    is_ready.store(true, Ordering::Release);
                    let _ = std::fs::rename(dir.join("theirs"), &temp.path);
                });
                while !is_ready.load(Ordering::Acquire) {
                    std::hint::spin_loop();
                }
                rename_once(&temp, &place, true)
            });
            match std::fs::read(&to).unwrap().as_slice() {
                b"ours" => ended.unwrap(),
                b"before" => {
                    before += 1;
                    ended.unwrap_err();
                }
                _ => {
                    between += 1;
                    assert_eq!(ended.unwrap_err().to_string(), CHANGED);
                }
            }
            let _ = std::fs::remove_file(&temp.path);
        }
        assert!(
            between > 0,
            "never between the look and the rename: {before} before it"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// On a disk of Windows WSL 2 does not find a file that was renamed as long as anything holds it, and once it is let
    /// go it is there: a hosted run showed that, and here it is played, by a file that is out of the way until nothing of
    /// this process leads to it. It is in place then. Everywhere else it is held until it was looked at, so that
    /// its number is not given to another file meanwhile, which would be taken for it.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_is_found_only_once_it_is_let_go_is_in_place() {
        use std::{cell::Cell, rc::Rc};
        let dir = scratch("let-go");
        let (to, away) = (dir.join("index"), dir.join("away"));
        for is_out_of_the_way in [false, true] {
            for was_there in [false, true] {
                let case =
                    format!("out of the way: {is_out_of_the_way}, there before: {was_there}");
                let _ = std::fs::remove_file(&to);
                if was_there {
                    std::fs::write(&to, b"before").unwrap();
                }
                if is_out_of_the_way {
                    let (to, away) = (to.clone(), away.clone());
                    let hide = move || std::fs::rename(to, away).unwrap();
                    cut_short::at("has its name", hide);
                }
                let held = Rc::new(Cell::new(None));
                let (count, dir) = (Rc::clone(&held), dir.clone());
                let (from, back) = (away.clone(), to.clone());
                cut_short::at("to be looked at", move || {
                    let all = std::fs::read_dir("/proc/self/fd").unwrap();
                    let all = all.filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok());
                    let here = all.filter(|to| to.starts_with(&dir)).count();
                    count.set(Some(here));
                    if is_out_of_the_way && here == 0 {
                        std::fs::rename(from, back).unwrap();
                    }
                });
                atomic_write(&to, b"ours", None).unwrap_or_else(|error| panic!("{case}: {error}"));
                assert_eq!(std::fs::read(&to).unwrap(), b"ours", "{case}");
                assert_eq!(held.get(), Some(usize::from(!is_out_of_the_way)), "{case}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The next file that gets the name `to` is not found there, though its rename was done: it is out of the way
    /// (at "away"). `then` is given both paths `after` so many milliseconds, by something that is not this thread. They
    /// are counted from when the file is missed for the first time: a disk can take longer than that to write down the
    /// rename, and the file would be back before anybody looks.
    #[cfg(unix)]
    fn hide(to: &Path, after: u64, then: impl FnOnce(&Path, &Path) + Send + 'static) {
        let (to, away) = (to.to_path_buf(), to.with_file_name("away"));
        cut_short::WAITED.set(0);
        cut_short::at("has its name", move || {
            std::fs::rename(&to, &away).unwrap();
            cut_short::at("missed", move || {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(after));
                    then(&away, &to);
                });
            });
        });
    }

    /// Something else can hold the file, another process or the system itself: it is found a little later then (a
    /// hosted run in WSL 2 showed it, on a disk of Windows). It is in place, and it is that very file: nothing is
    /// put there twice, and nothing is left beside it.
    #[cfg(unix)]
    #[test]
    fn what_is_found_a_little_later_is_in_place() {
        let dir = scratch("later");
        let to = dir.join("index");
        for was_there in [false, true] {
            let _ = std::fs::remove_file(&to);
            if was_there {
                std::fs::write(&to, b"before").unwrap();
            }
            let (say, said) = std::sync::mpsc::channel();
            hide(&to, 300, move |away, to| {
                say.send(owned::identity(away).unwrap()).unwrap();
                std::fs::rename(away, to).unwrap();
            });
            let ended = atomic_write_if(&to, b"ours", None, &mut || true);
            assert!(ended.unwrap(), "there before: {was_there}");
            assert_eq!(std::fs::read(&to).unwrap(), b"ours");
            assert_eq!(owned::identity(&to).unwrap(), said.recv().unwrap());
            assert_eq!(left_beside(&to).unwrap(), Vec::<PathBuf>::new());
            // (Never without a pause: one of 10 ms is no more than a hundred times in a second.)
            assert!((1..=100).contains(&cut_short::WAITED.get()));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// It is not found again: that is no success, it is said after a second, and what was to be there is whole beside
    /// it. (Were it waited for without an end, it would come back after five, and be called a success.)
    #[cfg(unix)]
    #[test]
    fn what_is_not_found_again_is_a_failure_and_is_kept() {
        let dir = scratch("never");
        let to = dir.join("index");
        for was_there in [false, true] {
            let _ = std::fs::remove_file(&to);
            if was_there {
                std::fs::write(&to, b"before").unwrap();
            }
            hide(&to, 5000, |away, to| {
                let _ = std::fs::rename(away, to);
            });
            let started = std::time::Instant::now();
            let ended = atomic_write(&to, b"ours", None);
            let took = started.elapsed().as_millis();
            let said = ended.unwrap_err().to_string();
            assert!(is_gone(&to), "{said}");
            let left = left_beside(&to).unwrap();
            assert_eq!(left.len(), 1, "{said}");
            assert_eq!(std::fs::read(&left[0]).unwrap(), b"ours");
            let kept = format!("kept: {}", left[0].display());
            for words in [CHANGED, "it is not there now", &kept] {
                assert!(said.contains(words), "{said}");
            }
            assert!((1000..4000).contains(&took), "{took} ms: {said}");
            assert!((1..=100).contains(&cut_short::WAITED.get()));
            std::fs::remove_file(&left[0]).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Something else gets the name while it is waited for. What that is counts as ever: another file, or what cannot
    /// be read, came later, and stays as it is; but that very file with other bytes in it is no success. In each case
    /// what was written is nowhere else any more, as far as anybody can tell: the copy of it stays.
    #[cfg(unix)]
    #[test]
    fn what_comes_while_it_is_waited_for_counts_as_ever() {
        let dir = scratch("meanwhile");
        let to = dir.join("index");
        for case in ["another file", "the one before", "no file", "other bytes"] {
            std::fs::write(&to, b"before").unwrap();
            std::fs::hard_link(&to, dir.join("linked")).unwrap();
            hide(&to, 300, move |away, to| match case {
                // (Something had kept it. It is another file's turn all the same: a person or a program put it there.)
                "the one before" => std::fs::rename(to.with_file_name("linked"), to).unwrap(),
                "another file" => {
                    std::fs::write(to.with_file_name("theirs"), b"theirs").unwrap();
                    std::fs::rename(to.with_file_name("theirs"), to).unwrap();
                }
                "no file" => std::fs::create_dir(to).unwrap(),
                _ => {
                    std::fs::write(away, b"theirs").unwrap();
                    std::fs::rename(away, to).unwrap();
                }
            });
            let ended = atomic_write_if(&to, b"ours", None, &mut || true);
            let left = left_beside(&to).unwrap();
            let all = left.iter().map(|path| std::fs::read(path).unwrap());
            let all: Vec<_> = all.collect();
            if case == "other bytes" {
                let said = ended.unwrap_err().to_string();
                let words = "what is there now is not what was there before";
                assert!(said.contains(CHANGED) && said.contains(words), "{said}");
            } else {
                assert!(ended.unwrap(), "{case}");
            }
            assert_eq!(all, [b"ours"], "{case}");
            if case == "no file" {
                assert!(to.is_dir());
                std::fs::remove_dir(&to).unwrap();
            } else {
                let is = [&b"theirs"[..], b"before"][usize::from(case == "the one before")];
                assert_eq!(std::fs::read(&to).unwrap(), is, "{case}");
            }
            assert!((1..=100).contains(&cut_short::WAITED.get()), "{case}");
            let _ = std::fs::remove_file(dir.join("linked"));
            for path in left {
                std::fs::remove_file(path).unwrap();
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Before anything is waited for, what was written is there once more, whole and with the mode it was given: should
    /// this process be ended meanwhile, that is all that is left of it. Once the file itself was read at its place, and
    /// no sooner, the copy goes. So it is also where the copy has a directory of its own.
    #[cfg(unix)]
    #[test]
    fn a_copy_is_there_before_anything_is_waited_for() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("copy-first");
        for is_beside in [true, false] {
            let (to, kept) = (dir.join("index"), dir.join("kept"));
            let aside = if is_beside { &dir } else { &kept };
            std::fs::write(&to, b"before").unwrap();
            hide(&to, 200, |away, to| std::fs::rename(away, to).unwrap());
            let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let (at, all) = (aside.join("index"), seen.clone());
            cut_short::at("waited for", move || {
                let left = left_beside(&at).unwrap();
                let what = |path: &PathBuf| {
                    let mode = path.metadata().unwrap().permissions().mode() & 0o777;
                    (std::fs::read(path).unwrap(), mode)
                };
                *all.borrow_mut() = left.iter().map(what).collect();
            });
            let by = [&*dir, aside];
            let ended = replace(by, &to, b"ours", Some(0o600), true, &mut || true);
            assert!(ended.unwrap(), "beside it: {is_beside}");
            let copies = seen.take();
            assert_eq!(
                copies,
                [(b"ours".to_vec(), 0o600)],
                "beside it: {is_beside}"
            );
            assert_eq!(std::fs::read(&to).unwrap(), b"ours");
            let left = [&to, &aside.join("index")].map(|at| left_beside(at).unwrap());
            assert_eq!(left, [Vec::<PathBuf>::new(), Vec::new()]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The copy cannot be made: no room for it or only for its first bytes, nothing may be made there, or its directory
    /// is a link. Then only this process has what was written, as far as it can tell, and nothing is waited for. That is
    /// an error, although the file may be found a little later, and it says so; no part of a copy is left. It is tried
    /// once more, and what is kept then is named.
    #[cfg(unix)]
    #[test]
    fn without_a_copy_nothing_is_waited_for() {
        use std::os::unix::fs::PermissionsExt;
        let allow = |dir: &Path, mode| {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        for how in ["no room", "no room at first", "not allowed", "a link"] {
            let dir = scratch(&format!("no-copy-{}", how.replace(' ', "-")));
            let (to, kept) = (dir.join("index"), dir.join("kept"));
            std::fs::write(&to, b"before").unwrap();
            make_private(&kept).unwrap();
            if how == "a link" {
                std::fs::rename(&kept, dir.join("elsewhere")).unwrap();
                std::os::unix::fs::symlink(dir.join("elsewhere"), &kept).unwrap();
            }
            cut_short::WAITED.set(0);
            let (at, away, aside) = (to.clone(), dir.join("away"), kept.clone());
            cut_short::at("has its name", move || {
                std::fs::rename(at, away).unwrap();
                match how {
                    "not allowed" => allow(&aside, 0o500),
                    "a link" => {}
                    _ => cut_short::fill_up(Some(&aside)),
                }
                if how == "no room at first" {
                    cut_short::afterwards(|| cut_short::fill_up(None));
                }
            });
            let started = std::time::Instant::now();
            let ended = replace([&dir, &kept], &to, b"ours", None, true, &mut || true);
            let took = started.elapsed();
            cut_short::fill_up(None);
            allow(&kept, 0o700);
            let left = left_beside(&kept.join("index")).unwrap();
            if how == "not allowed" && !left.is_empty() {
                continue; // (this account may write everywhere)
            }
            let said = ended.unwrap_err().to_string();
            assert_eq!(cut_short::WAITED.get(), 0, "{how}: {said}");
            assert!(took.as_millis() < 900, "{how}: {took:?}");
            assert!(said.contains("it may only be hidden"), "{how}: {said}");
            if how == "no room at first" {
                assert_eq!(left.len(), 1, "{said}");
                assert_eq!(std::fs::read(&left[0]).unwrap(), b"ours");
                let kept = format!("kept: {}", left[0].display());
                assert!(said.contains(&kept), "{said}");
            } else {
                assert!(said.contains("nor to be written again"), "{how}: {said}");
                assert_eq!(left, Vec::<PathBuf>::new(), "{how}");
                // (Nor is anything put where the link leads.)
                let elsewhere = std::fs::read_dir(dir.join("elsewhere"));
                assert_eq!(elsewhere.map_or(0, Iterator::count), 0, "{how}");
            }
            // (It comes up after all: nothing has touched it.)
            assert!(is_gone(&to) && left_beside(&to).unwrap().is_empty());
            assert_eq!(std::fs::read(dir.join("away")).unwrap(), b"ours");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// Where another file has the name by then, the copy of what was written stays, and that is said, with its name; and
    /// of one that somebody has removed meanwhile nothing is said. Run in a process of its own: what it says is read.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_stays_is_named() {
        use std::os::unix::fs::PermissionsExt;
        const NAME: &str = "core::fs::tests::a_copy_that_stays_is_named";
        let allow = |dir: &Path, mode| {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        if let Some(to) = std::env::var_os("WS_TEST_STAYS").map(PathBuf::from) {
            hide(&to, 200, |_, to| std::fs::write(to, b"theirs").unwrap());
            return atomic_write(&to, b"ours", None).unwrap();
        }
        if let Some(to) = std::env::var_os("WS_TEST_CLOSED").map(PathBuf::from) {
            hide(&to, 0, |_, _| ());
            let dir = to.parent().unwrap().to_path_buf();
            cut_short::at("waited for", move || allow(&dir, 0o000));
            return atomic_write(&to, b"ours", None).unwrap();
        }
        for (variable, is_changed) in [("WS_TEST_REMOVED", false), ("WS_TEST_CHANGED", true)] {
            let Some(to) = std::env::var_os(variable).map(PathBuf::from) else {
                continue;
            };
            hide(&to, 0, |_, _| ());
            let at = to.clone();
            cut_short::at("waited for", move || {
                for copy in left_beside(&at).unwrap() {
                    if is_changed {
                        std::fs::write(copy, b"o").unwrap();
                    } else {
                        std::fs::remove_file(copy).unwrap();
                    }
                }
                std::fs::write(at, b"theirs").unwrap();
            });
            return atomic_write(&to, b"ours", None).unwrap();
        }
        // (Nobody can tell what has the name where its directory is closed meanwhile: then the copy is named as well.
        // One that somebody has changed is no copy of what was written any more.)
        for (variable, how_many) in [
            ("WS_TEST_STAYS", 1),
            ("WS_TEST_REMOVED", 0),
            ("WS_TEST_CHANGED", 0),
            ("WS_TEST_CLOSED", 1),
        ] {
            let dir = scratch("named");
            let is_closed = variable == "WS_TEST_CLOSED";
            if is_closed && reads_anything(&dir) {
                continue;
            }
            let to = dir.join("index");
            std::fs::write(&to, b"before").unwrap();
            let ended = std::process::Command::new(std::env::current_exe().unwrap())
                .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
                .env(variable, &to)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ended.stderr);
            allow(&dir, 0o700);
            assert!(ended.status.success(), "{said}");
            if is_closed {
                assert_eq!(std::fs::read(dir.join("away")).unwrap(), b"ours");
            } else {
                assert_eq!(std::fs::read(&to).unwrap(), b"theirs");
            }
            let left = left_beside(&to).unwrap();
            let is_ours = |path: &&PathBuf| std::fs::read(path).unwrap() == b"ours";
            let ours: Vec<_> = left.iter().filter(is_ours).collect();
            assert_eq!(ours.len(), how_many, "{said}");
            for copy in ours {
                assert!(said.contains(&copy.display().to_string()), "{said}");
            }
            assert_eq!(said.contains("is kept"), how_many == 1, "{said}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// Somebody removes the copy while the file is waited for, or changes it, or it cannot be read and is gone right after.
    /// From then on nothing else has what was written, as far as this process can tell: it stops waiting, makes another
    /// one, and names that.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_goes_while_it_is_waited_for_is_made_again() {
        for how in ["removed", "changed", "closed"] {
            let dir = scratch(&format!("copy-{how}"));
            if how == "closed" && reads_anything(&dir) {
                continue;
            }
            let to = dir.join("index");
            std::fs::write(&to, b"before").unwrap();
            hide(&to, 0, |_, _| ());
            let at = to.clone();
            cut_short::at("waited for", move || {
                let copy = left_beside(&at).unwrap().remove(0);
                match how {
                    "removed" => std::fs::remove_file(copy).unwrap(),
                    "changed" => std::fs::write(copy, b"o").unwrap(),
                    _ => {
                        close_to_readers(&copy, &Held::default());
                        cut_short::at("unread", move || std::fs::remove_file(copy).unwrap());
                    }
                }
            });
            let said = atomic_write(&to, b"ours", None).unwrap_err().to_string();
            assert_eq!(cut_short::WAITED.get(), 1, "{how}: {said}");
            let left = left_beside(&to).unwrap();
            let is_ours = |path: &&PathBuf| std::fs::read(path).unwrap() == b"ours";
            let ours: Vec<_> = left.iter().filter(is_ours).collect();
            assert_eq!(ours.len(), 1, "{how}: {left:?}: {said}");
            let kept = format!("kept: {}", ours[0].display());
            assert!(said.contains(&kept), "{how}: {said}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// What has the name of the copy is a link or a directory by then: that ends the wait, as its removal does. Or it
    /// cannot be read from then on: it is waited for to the end, but what nobody can read is no copy that can be put back.
    /// Each time another one is made, and that is the one which is named.
    #[cfg(unix)]
    #[test]
    fn what_is_no_copy_any_more_is_not_called_one() {
        for how in ["a link", "a directory", "closed for good"] {
            let dir = scratch(&format!("no-copy-any-more-{}", how.replace(' ', "-")));
            if how == "closed for good" && reads_anything(&dir) {
                continue;
            }
            let to = dir.join("index");
            std::fs::write(&to, b"before").unwrap();
            hide(&to, 0, |_, _| ());
            let (at, aside) = (to.clone(), dir.join("the-first-copy"));
            let first = std::rc::Rc::new(std::cell::RefCell::new(PathBuf::new()));
            let seen = first.clone();
            cut_short::at("waited for", move || {
                let copy = left_beside(&at).unwrap().remove(0);
                if how == "closed for good" {
                    close_to_readers(&copy, &Held::default());
                } else {
                    std::fs::rename(&copy, &aside).unwrap();
                }
                match how {
                    "a link" => std::os::unix::fs::symlink(&aside, &copy).unwrap(),
                    "a directory" => std::fs::create_dir(&copy).unwrap(),
                    _ => {}
                }
                seen.replace(copy);
            });
            let said = atomic_write(&to, b"ours", None).unwrap_err().to_string();
            let waited = cut_short::WAITED.get();
            assert_eq!(waited > 1, how == "closed for good", "{how}: {waited}");
            let others = left_beside(&to).unwrap().into_iter();
            let others: Vec<_> = others.filter(|path| *path != *first.borrow()).collect();
            assert_eq!(others.len(), 1, "{how}: {said}");
            assert_eq!(std::fs::read(&others[0]).unwrap(), b"ours", "{how}");
            let kept = format!("kept: {}", others[0].display());
            assert!(said.contains(&kept), "{how}: {said}");
            assert!(!is_gone(&first.borrow()), "{how}: it was removed");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// A copy that nobody can read by the end can be a whole one all the same. Whether another one is made or there is no
    /// room for it: the first one stays, and it is named. Of one that somebody has removed nothing is said, and one that is
    /// whole is named once, by the error. Run in a process of its own: what it says is read.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_cannot_be_read_is_named_all_the_same() {
        const NAME: &str = "core::fs::tests::a_copy_that_cannot_be_read_is_named_all_the_same";
        if let Some(to) = std::env::var_os("WS_TEST_UNREADABLE").map(PathBuf::from) {
            let case = std::env::var("WS_TEST_CASE").unwrap();
            hide(&to, 0, |_, _| ());
            let at = to.clone();
            cut_short::at("waited for", move || {
                let copy = left_beside(&at).unwrap().remove(0);
                match case.as_str() {
                    "whole" => {}
                    "removed" => std::fs::remove_file(copy).unwrap(),
                    _ => close_to_readers(&copy, &Held::default()),
                }
                if case == "no room" {
                    cut_short::fill_up(at.parent());
                }
            });
            let error = atomic_write(&to, b"ours", None).unwrap_err();
            return eprintln!("{error}");
        }
        for (case, how_many, whole_ones) in [
            ("room", 1, 1),
            ("no room", 1, 0),
            ("removed", 0, 1),
            ("whole", 0, 1),
        ] {
            let dir = scratch(&format!("unreadable-{}", case.replace(' ', "-")));
            if reads_anything(&dir) {
                continue;
            }
            let to = dir.join("index");
            std::fs::write(&to, b"before").unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args([NAME, "--exact", "--nocapture", "--test-threads=1"]);
            child.env("WS_TEST_UNREADABLE", &to);
            child.env("WS_TEST_CASE", case);
            let ended = child.stdin(std::process::Stdio::null()).output().unwrap();
            let said = String::from_utf8_lossy(&ended.stderr);
            assert!(ended.status.success(), "{case}: {said}");
            let (closed, others): (Vec<_>, Vec<_>) = left_beside(&to)
                .unwrap()
                .into_iter()
                .partition(|path| std::fs::read(path).is_err());
            assert_eq!(closed.len(), how_many, "{case}: {said}");
            assert_eq!(said.matches(KEPT).count(), how_many, "{case}: {said}");
            let others = others.iter();
            let whole: Vec<_> = others
                .filter(|path| std::fs::read(path).unwrap() == b"ours")
                .collect();
            assert_eq!(whole.len(), whole_ones, "{case}: {said}");
            for path in closed.iter().chain(whole) {
                let path = path.display().to_string();
                assert!(said.contains(&path), "{case}: {path} in {said}");
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// What is hidden can be found by the name that it had before it was renamed. It is the new file itself, which comes
    /// up under its own name once nothing holds it: it is not removed as one that is left over, nor is it said to be
    /// kept under that name; and where no copy of it can be made, something says all the same that it was there.
    #[cfg(unix)]
    #[test]
    fn what_is_hidden_is_not_removed_by_its_first_name() {
        for has_room in [true, false] {
            let dir = scratch(&format!("first-name-{has_room}"));
            let to = dir.join("index");
            std::fs::write(&to, b"before").unwrap();
            let first = std::rc::Rc::new(std::cell::RefCell::new(PathBuf::new()));
            let (at, seen) = (to.clone(), first.clone());
            cut_short::at("to be renamed", move || {
                seen.replace(left_beside(&at).unwrap().remove(0));
            });
            let (at, by, seen) = (to.clone(), dir.clone(), first.clone());
            cut_short::at("has its name", move || {
                std::fs::rename(&at, &*seen.borrow()).unwrap();
                if !has_room {
                    cut_short::fill_up(Some(&by));
                }
            });
            let said = atomic_write(&to, b"ours", None).unwrap_err().to_string();
            cut_short::fill_up(None);
            let first = first.take();
            assert!(is_gone(&to), "{said}");
            assert!(!is_gone(&first), "it was removed: {said}");
            assert_eq!(std::fs::read(&first).unwrap(), b"ours", "{said}");
            let kept = format!("kept: {}", first.display());
            assert!(!said.contains(&kept), "{said}");
            let others = left_beside(&to).unwrap().into_iter();
            let others: Vec<_> = others.filter(|path| *path != first).collect();
            assert_eq!(others.len(), 1, "{said}");
            let holds = std::fs::read(&others[0]).unwrap();
            if has_room {
                assert_eq!(holds, b"ours");
                let kept = format!("kept: {}", others[0].display());
                assert!(said.contains(&kept), "{said}");
            } else {
                assert_eq!(holds, b"", "{said}");
                assert!(said.contains("nor to be written again"), "{said}");
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// The empty file that says that something was there goes with the next replacement that is read at its place: by then
    /// it is there again. Nothing else that has that name is touched.
    #[test]
    fn what_stood_for_a_file_goes_once_it_is_there() {
        let dir = scratch("stood-for");
        let (to, sign) = (dir.join("index"), dir.join(".index.ws-tmp-0"));
        std::fs::write(&to, b"before").unwrap();
        std::fs::write(&sign, b"").unwrap();
        assert!(!atomic_write_if(&to, b"ours", None, &mut || false).unwrap());
        assert!(!is_gone(&sign), "nothing was replaced");
        atomic_write(&to, b"ours", None).unwrap();
        assert!(is_gone(&sign));
        assert_eq!(std::fs::read(&to).unwrap(), b"ours");
        std::fs::write(&sign, b"a person's").unwrap();
        atomic_write(&to, b"ours again", None).unwrap();
        assert_eq!(std::fs::read(&sign).unwrap(), b"a person's");
        std::fs::remove_file(&sign).unwrap();
        std::fs::create_dir(&sign).unwrap();
        atomic_write(&to, b"and again", None).unwrap();
        assert!(sign.is_dir());
        assert_eq!(std::fs::read(&to).unwrap(), b"and again");
        // (Beside a file whose copies have a directory of their own none is ever put, so one that is there is no sign.)
        std::fs::remove_dir(&sign).unwrap();
        std::fs::write(&sign, b"").unwrap();
        let by = [&*dir, &dir.join("kept")];
        assert!(replace(by, &to, b"ours", None, true, &mut || true).unwrap());
        assert!(!is_gone(&sign));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// That the copy cannot be read for a moment, as another program has it or its disk says an error, is no sign that it
    /// is gone: the file is waited for all the same, and it comes up. So it is where that moment is over right after the
    /// copy was looked at.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_cannot_be_read_for_a_moment_ends_no_wait() {
        let dir = scratch("unread-copy");
        if reads_anything(&dir) {
            return;
        }
        let to = dir.join("index");
        for is_short in [false, true] {
            std::fs::write(&to, b"before").unwrap();
            hide(&to, 200, |away, to| std::fs::rename(away, to).unwrap());
            let at = to.clone();
            cut_short::at("waited for", move || {
                let copy = left_beside(&at).unwrap().remove(0);
                close_to_readers(&copy, &Held::default());
                if is_short {
                    let open = move || drop(read_after_all(&copy, &Held::default()));
                    cut_short::at("unread", open);
                }
            });
            let ended = atomic_write_if(&to, b"ours", None, &mut || true);
            assert!(ended.unwrap(), "short: {is_short}");
            assert!((2..=100).contains(&cut_short::WAITED.get()));
            assert_eq!(std::fs::read(&to).unwrap(), b"ours");
            assert_eq!(left_beside(&to).unwrap(), Vec::<PathBuf>::new());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An empty file says that something was there only where nothing else does: not where the file has its name, though
    /// with other bytes, nor where the new one still has its own. That one is named then, and it is whole.
    #[cfg(unix)]
    #[test]
    fn nothing_says_that_something_was_lost_where_it_is_there() {
        for is_there in [true, false] {
            let dir = scratch(&format!("not-lost-{is_there}"));
            let to = dir.join("index");
            std::fs::write(&to, b"before").unwrap();
            let (at, by) = (to.clone(), dir.clone());
            if is_there {
                cut_short::at("has its name", move || {
                    std::fs::write(&at, b"theirs").unwrap();
                    cut_short::fill_up(Some(&by));
                });
            } else {
                // (No file gets the name of a directory, and the directory is gone when it is looked at.)
                cut_short::at("to be renamed", move || {
                    std::fs::remove_file(&at).unwrap();
                    std::fs::create_dir(&at).unwrap();
                    cut_short::fill_up(Some(&by));
                });
                let at = to.clone();
                cut_short::at("to be looked at", move || {
                    std::fs::remove_dir(&at).unwrap();
                });
            }
            let said = atomic_write(&to, b"ours", None).unwrap_err().to_string();
            cut_short::fill_up(None);
            assert_eq!(!is_gone(&to), is_there, "{said}");
            let left = left_beside(&to).unwrap();
            let all: Vec<_> = left.iter().map(|it| std::fs::read(it).unwrap()).collect();
            if is_there {
                assert_eq!(all, Vec::<Vec<u8>>::new(), "{said}");
                assert!(said.contains("nor to be written again"), "{said}");
            } else {
                assert_eq!(all, [b"ours"], "{said}");
                let kept = format!("kept: {}", left[0].display());
                assert!(said.contains(&kept), "{said}");
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// Entry `n` is added to the workspace registry or the baseline index in `root`.
    #[cfg(unix)]
    fn add_entry(what: &str, root: &Path, n: usize) -> Result<(), String> {
        use crate::workspace::registry;
        if what == "registry" {
            let check = |_: Option<&registry::Registry>| Ok(());
            let (file, key) = (root.join("workspaces.json"), format!("s{n}"));
            let path = format!("/p/{n}");
            registry::record_at(&file, &key, &path, "now", &check, &mut |_| {})
        } else {
            let mut store = crate::dotfiles::store::Store::open(root, "/h");
            let content = format!("content {n}");
            let is_taken = store.record(&format!("k{n}"), content.as_bytes(), "~/.k", "test");
            let is_done = is_taken && store.save();
            is_done.then_some(()).ok_or("not recorded".to_string())
        }
    }

    /// The new registry, or the new index, is not found after its rename, and there is no room for a copy of it. Nothing
    /// is waited for then, so the lock is free while the file is only hidden, and another `ws` may be waiting for it:
    /// that one finds neither the file nor a whole copy. It begins no new one over what may come up again: something says
    /// that there was one. Once it is there all is as it was to be, the contents that an index names included.
    #[cfg(unix)]
    #[test]
    fn where_no_copy_can_be_made_nothing_is_begun_anew() {
        for what in ["registry", "index"] {
            let dir = scratch(&format!("no-copy-of-the-{what}"));
            let (root, name) = what_is_written(what, &dir);
            let to = root.join(name);
            (0..4).for_each(|n| add_entry(what, &root, n).unwrap());
            // (The content that the index names is written before it, and is not hidden.)
            if what == "index" {
                cut_short::at("has its name", || ());
            }
            let (at, by) = (to.clone(), root.clone());
            cut_short::at("has its name", move || {
                std::fs::rename(&at, by.join("away")).unwrap();
                cut_short::fill_up(Some(&by));
            });
            cut_short::WAITED.set(0);
            let ended = add_entry(what, &root, 4);
            cut_short::fill_up(None);
            assert!(ended.is_err() && is_gone(&to), "{what}: {ended:?}");
            assert_eq!(cut_short::WAITED.get(), 0, "{what}");
            let new = std::fs::read(root.join("away")).unwrap();
            let ended = add_entry(what, &root, 5);
            assert!(is_gone(&to), "{what}: another one was begun");
            let said = ended.unwrap_err();
            if what == "index" {
                let store = crate::dotfiles::store::Store::open(&root, "/h");
                let state = store.state();
                let is_told = matches!(state, crate::dotfiles::store::IndexState::Interrupted(_));
                assert!(is_told, "{}", store.problem());
            } else {
                let is_told = said.contains("look again first: it may only be hidden");
                assert!(is_told && said.contains("an empty file"), "{said}");
            }
            let left = left_beside(&to).unwrap();
            let sizes: Vec<_> = left.iter().map(|it| it.metadata().unwrap().len()).collect();
            assert_eq!(sizes, [0], "{what}: {left:?}");
            // (A name that no file had: what was renamed can be found by its old one as long as it is hidden.)
            let name = left[0].file_name().unwrap().to_str().unwrap();
            assert!(name.ends_with(".ws-tmp-0"), "{name}");
            // (It comes up after all.)
            std::fs::rename(root.join("away"), &to).unwrap();
            assert_eq!(std::fs::read(&to).unwrap(), new);
            add_entry(what, &root, 5).unwrap();
            assert_eq!(left_beside(&to).unwrap(), Vec::<PathBuf>::new(), "{what}");
            let all = std::fs::read_to_string(&to).unwrap();
            for n in 0..6 {
                let key = format!("\"{}{n}\"", if what == "registry" { "s" } else { "k" });
                assert!(all.contains(&key), "{what}: {key} is not in {all}");
                if what == "index" {
                    let store = crate::dotfiles::store::Store::open(&root, "/h");
                    let content = format!("content {n}").into_bytes();
                    assert_eq!(store.content(&format!("k{n}")), Some(content));
                }
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// The workspace registry or the baseline index, with four entries of before, where a fifth is written: the new file
    /// is not found after its rename, and never comes up again. This process is ended `when` it is waited for, or as its
    /// copy is written, of which three bytes are there.
    #[cfg(unix)]
    fn ended_while_it_is_hidden(what: &str, when: &str, dir: &Path) {
        use crate::workspace::registry;
        let (root, name) = what_is_written(what, dir);
        let (to, file) = (root.join(name), root.join(name));
        let record = |n| {
            if what == "registry" {
                let check = |_: Option<&registry::Registry>| Ok(());
                let (key, path) = (format!("s{n}"), format!("/p/{n}"));
                registry::record_at(&file, &key, &path, "now", &check, &mut |_| {}).unwrap();
            } else {
                let mut store = crate::dotfiles::store::Store::open(&root, "/h");
                let content = format!("content {n}");
                store.record(&format!("k{n}"), content.as_bytes(), "~/.k", "test");
                assert!(store.save());
            }
        };
        (0..4).for_each(&record);
        // (The content that the index names is written before it, and is not hidden.)
        if what == "index" {
            cut_short::at("has its name", || ());
        }
        let (when, by) = (when.to_string(), root.clone());
        cut_short::at("has its name", move || {
            let new = std::fs::read_to_string(&to).unwrap();
            assert!(new.contains("s4") || new.contains("k4"), "{new}");
            std::fs::rename(&to, by.join("away")).unwrap();
            if when == "it is waited for" {
                cut_short::at("waited for", || std::process::abort());
                return;
            }
            cut_short::meanwhile(move || {
                let left = left_beside(&by.join(name)).unwrap();
                let file = std::fs::OpenOptions::new().write(true).open(&left[0]);
                file.unwrap().set_len(3).unwrap();
                std::process::abort()
            });
        });
        record(4);
    }

    /// The directory and the name of that file below `dir`.
    #[cfg(unix)]
    fn what_is_written(what: &str, dir: &Path) -> (PathBuf, &'static str) {
        match what {
            "registry" => (dir.to_path_buf(), "workspaces.json"),
            _ => (dir.join("dotfiles"), "baseline.json"),
        }
    }

    /// This process is ended while the new registry, or the new index, is waited for. Everything that was in the one
    /// before, and what was added, is in the copy beside it: nothing is begun anew over that, it is said, and put back it
    /// is whole, the contents that an index names included. Ended while the copy is written, it is no whole one: that is
    /// said, and nothing is begun anew either. (The file itself can still come up then. Where it does not, that is lost.)
    #[cfg(unix)]
    #[test]
    fn what_was_waited_for_outlives_this_process() {
        use crate::dotfiles::store::{IndexState, Store};
        use crate::workspace::registry;
        const NAME: &str = "core::fs::tests::what_was_waited_for_outlives_this_process";
        if let Some(asked) = std::env::var_os("WS_TEST_ENDED") {
            let asked = asked.into_string().unwrap();
            let mut words = asked.splitn(3, '|');
            let mut next = || words.next().unwrap();
            let (what, when, dir) = (next(), next(), next());
            return ended_while_it_is_hidden(what, when, Path::new(dir));
        }
        for what in ["registry", "index"] {
            for when in ["it is waited for", "its copy is written"] {
                let case = format!("{what}, ended as {when}");
                let dir = scratch(&format!("ended-{}", case.replace([' ', ','], "-")));
                let ended = std::process::Command::new(std::env::current_exe().unwrap())
                    .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
                    .env("WS_TEST_ENDED", format!("{what}|{when}|{}", dir.display()))
                    .stdin(std::process::Stdio::null())
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&ended.stderr);
                use std::os::unix::process::ExitStatusExt;
                assert_eq!(ended.status.signal(), Some(libc::SIGABRT), "{case}: {said}");
                let (root, name) = what_is_written(what, &dir);
                let to = root.join(name);
                let new = std::fs::read(root.join("away")).unwrap();
                let left = left_beside(&to).unwrap();
                assert!(is_gone(&to) && left.len() == 1, "{case}: {left:?}");
                let copy = std::fs::read(&left[0]).unwrap();
                let is_whole = when == "it is waited for";
                assert_eq!(copy == new, is_whole, "{case}");
                // Nothing is begun anew beside it.
                if what == "registry" {
                    assert!(registry::look(&to).is_err(), "{case}");
                    let check = |_: Option<&registry::Registry>| Ok(());
                    let record = registry::record_at(&to, "s", "/p", "now", &check, &mut |_| {});
                    assert!(record.unwrap_err().contains(&left[0].display().to_string()));
                } else {
                    let mut store = Store::open(&root, "/h");
                    assert!(
                        matches!(store.state(), IndexState::Interrupted(_)),
                        "{case}"
                    );
                    let is_taken = store.record("other", b"another", "~/.other", "test");
                    assert!(!is_taken && store.save(), "{case}");
                }
                assert!(is_gone(&to), "{case}: another one was begun");
                let whole = |bytes: &[u8]| {
                    let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
                    let doc: serde_json::Value =
                        serde_json::from_str(text).map_err(|error| error.to_string())?;
                    let all = doc.get("workspaces").or(doc.get("files"));
                    Ok(all
                        .and_then(serde_json::Value::as_object)
                        .map_or(0, |all| all.len()))
                };
                let said = interrupted(&to, 1 << 20, &whole).unwrap();
                if !is_whole {
                    assert!(said.contains("not usable"), "{case}: {said}");
                    // (What is hidden comes up after all: all is as it was to be.)
                    std::fs::rename(root.join("away"), &to).unwrap();
                } else {
                    assert!(said.contains("whole, 5 entries"), "{case}: {said}");
                    assert_eq!(put_back(&to, 1 << 20, &whole, &digest(&new)), Ok(true));
                }
                assert_eq!(std::fs::read(&to).unwrap(), new, "{case}");
                if what == "registry" {
                    let Ok(registry::Found::Whole(found)) = registry::look(&to) else {
                        panic!("{case}: it is not whole");
                    };
                    for n in 0..5 {
                        assert_eq!(found.opened_of(&format!("s{n}")), Some("now"), "{case}");
                    }
                } else {
                    let store = Store::open(&root, "/h");
                    for n in 0..5 {
                        let content = format!("content {n}").into_bytes();
                        assert_eq!(store.content(&format!("k{n}")), Some(content), "{case}");
                    }
                }
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }
    }

    /// Nothing is waited for where something has the name, or where it was not renamed: neither for a first one nor for
    /// the next, nor where what is there cannot be read, nor where the rename fails or is not begun, and nothing is there.
    #[test]
    fn nothing_is_waited_for_that_is_there_or_was_not_renamed() {
        let dir = scratch("no-wait");
        let to = dir.join("index");
        cut_short::WAITED.set(0);
        for data in [b"one", b"two"] {
            // (Nor is a second file made: that is for what is waited for alone.)
            let is_second = std::rc::Rc::new(std::cell::Cell::new(false));
            let second = is_second.clone();
            cut_short::meanwhile(move || cut_short::meanwhile(move || second.set(true)));
            atomic_write(&to, data, None).unwrap();
            cut_short::meanwhile(|| ());
            assert!(!is_second.get());
            assert_eq!(std::fs::read(&to).unwrap(), data);
        }
        assert_eq!(cut_short::WAITED.get(), 0);
        // (What has the name leads nowhere, or cannot be looked at: that is not nothing. It came later, as ever.)
        #[cfg(unix)]
        for case in ["a link to nowhere", "no directory above it"] {
            let (at, there) = (dir.clone(), to.clone());
            cut_short::at("has its name", move || {
                if case == "a link to nowhere" {
                    std::fs::rename(&there, at.join("ours")).unwrap();
                    std::os::unix::fs::symlink(at.join("nowhere"), there).unwrap();
                } else {
                    std::fs::rename(&at, at.with_extension("away")).unwrap();
                    std::fs::write(at, b"theirs").unwrap();
                }
            });
            assert!(atomic_write_if(&to, b"three", None, &mut || true).unwrap());
            assert_eq!(cut_short::WAITED.get(), 0, "{case}");
            if case == "a link to nowhere" {
                assert!(to.is_symlink());
                std::fs::remove_file(&to).unwrap();
                std::fs::rename(dir.join("ours"), &to).unwrap();
            } else {
                std::fs::remove_file(&dir).unwrap();
                std::fs::rename(dir.with_extension("away"), &dir).unwrap();
            }
            assert_eq!(std::fs::read(&to).unwrap(), b"three", "{case}");
        }
        // (Both files go right before the rename: it fails, and neither is there.)
        #[cfg(unix)]
        {
            let (at, there) = (dir.clone(), to.clone());
            cut_short::at("to be renamed", move || {
                for left in left_beside(&there).unwrap() {
                    std::fs::remove_file(left).unwrap();
                }
                std::fs::rename(&there, at.join("aside")).unwrap();
            });
            let said = atomic_write(&to, b"three", None).unwrap_err().to_string();
            assert!(said.contains("it is not there now"), "{said}");
            assert_eq!(cut_short::WAITED.get(), 0);
        }
        // (It has gone when it is looked at for the last time: it is not renamed at all.)
        std::fs::write(&to, b"two").unwrap();
        let ended = atomic_write_if(&to, b"three", None, &mut || {
            std::fs::remove_file(&to).unwrap();
            false
        });
        assert!(is_gone(&to));
        let said = ended.unwrap_err().to_string();
        assert!(said.contains("it was not replaced"), "{said}");
        assert_eq!(cut_short::WAITED.get(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn what_is(path: &Path) -> Option<(bool, Option<Vec<u8>>)> {
        let meta = path.symlink_metadata().ok()?;
        Some((meta.is_dir(), std::fs::read(path).ok()))
    }

    /// Without `over` nothing that has the name is replaced, whatever it is.
    #[test]
    fn what_has_the_name_already_is_not_replaced() {
        let dir = scratch("has-it");
        let to = dir.join("index");
        let temp = write_temp(&dir, &to, b"ours", None).unwrap();
        std::fs::write(&to, b"theirs").unwrap();
        let error = rename_once(&temp, &to, false).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&to).unwrap(), b"theirs");
        std::fs::remove_file(&to).unwrap();
        std::fs::create_dir(&to).unwrap();
        assert!(rename_once(&temp, &to, false).is_err());
        assert!(to.is_dir());
        drop(temp);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The directory for what is kept has no room: what was to be written stays where it was first, whole,
    /// and that is what is said; the part that found room is no copy, and goes. Where the first has no
    /// room either, nothing is replaced.
    #[test]
    fn where_there_is_no_room_the_first_copy_stays() {
        let dir = scratch("full");
        let (by, aside, to) = (dir.join("by"), dir.join("aside"), dir.join("by/index"));
        std::fs::create_dir(&by).unwrap();
        let named = |dir: &Path| -> Vec<PathBuf> {
            let all = std::fs::read_dir(dir).into_iter().flatten();
            let all = all.map(|entry| entry.unwrap().path());
            all.filter(|path| path.to_string_lossy().contains(".ws-tmp-"))
                .collect()
        };
        std::fs::write(&to, b"before").unwrap();
        let ended = cut_short::full(&aside, || {
            replace(
                [&by, &aside],
                &to,
                b"what was made",
                None,
                false,
                &mut || {
                    std::fs::remove_file(&to).unwrap();
                    false
                },
            )
        });
        let said = ended.unwrap_err().to_string();
        let left = named(&by);
        assert_eq!(left.len(), 1, "the only copy was removed: {said}");
        assert_eq!(std::fs::read(&left[0]).unwrap(), b"what was made");
        assert!(
            said.contains(&format!("is kept: {}", left[0].display())),
            "{said}"
        );
        assert_eq!(
            named(&aside),
            Vec::<PathBuf>::new(),
            "a part was left: {said}"
        );

        std::fs::write(&to, b"before").unwrap();
        let ended = cut_short::full(&by, || {
            replace(
                [&by, &aside],
                &to,
                b"what was made",
                None,
                false,
                &mut || true,
            )
        });
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert_eq!(std::fs::read(&to).unwrap(), b"before");
        assert_eq!(named(&by), left);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A dotfile that is saved while what is to replace it is written: what is in it now is in no backup.
    /// It stays, whether it is the same file or another one, and the write says that it failed. One that is
    /// as it was is replaced, also where there was none.
    #[test]
    fn a_dotfile_that_is_saved_meanwhile_stays() {
        let dir = scratch("saved");
        let (kept, to) = (dir.join("kept"), dir.join("dotfile"));
        let write = |new: &[u8]| {
            atomic_write_by([&dir, &kept], &to, new, None, &seen(&to, u64::MAX).unwrap())
        };
        write(b"first").unwrap();
        write(b"before").unwrap();
        for is_another in [false, true] {
            let (to_change, other) = (to.clone(), dir.join("other"));
            cut_short::meanwhile(move || {
                if is_another {
                    std::fs::write(&other, b"saved").unwrap();
                    std::fs::rename(&other, &to_change).unwrap();
                } else {
                    std::fs::write(&to_change, b"saved").unwrap();
                }
            });
            let ended = write(b"after");
            assert_eq!(std::fs::read(&to).unwrap(), b"saved", "{ended:?}");
            assert!(ended.is_err(), "{is_another}");
            write(b"before").unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Where a new file goes is worked out before the last look at what is there, as that can take a while: what is
    /// saved meanwhile stays.
    #[test]
    fn what_is_saved_while_its_place_is_worked_out_stays() {
        let dir = scratch("worked-out");
        let (kept, to) = (dir.join("kept"), dir.join("dotfile"));
        std::fs::write(&to, b"before").unwrap();
        let before = seen(&to, u64::MAX).unwrap();
        let at = to.clone();
        cut_short::at("its place", move || std::fs::write(&at, b"saved").unwrap());
        let ended = atomic_write_by([&dir, &kept], &to, b"after", None, &before);
        assert_eq!(std::fs::read(&to).unwrap(), b"saved", "{ended:?}");
        assert!(ended.is_err());
        // (And it is not worked out once more after that look.)
        let is_again = std::rc::Rc::new(std::cell::Cell::new(false));
        let again = is_again.clone();
        cut_short::at("its place", || ());
        cut_short::at("its place", move || again.set(true));
        let before = seen(&to, u64::MAX).unwrap();
        atomic_write_by([&dir, &kept], &to, b"after", None, &before).unwrap();
        assert!(!is_again.get());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    type Held = std::rc::Rc<std::cell::RefCell<Option<std::fs::File>>>;

    /// Have nobody read the file at `path` from now on, as long as what is in `held` is kept. (Windows:
    /// who opens it here lets others write and rename, and not read.)
    fn close_to_readers(path: &Path, held: &Held) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = held;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            let file = options.read(true).share_mode(0x2 | 0x4).open(path).unwrap();
            *held.borrow_mut() = Some(file);
        }
    }

    /// What `close_to_readers` did, undone, and what is in the file.
    fn read_after_all(path: &Path, held: &Held) -> Option<Vec<u8>> {
        held.borrow_mut().take();
        #[cfg(unix)]
        if path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        std::fs::read(path).ok()
    }

    /// Whether permissions do not hold this account (root's do not).
    fn reads_anything(dir: &Path) -> bool {
        let (file, held) = (dir.join("closed"), Held::default());
        std::fs::write(&file, b"x").unwrap();
        close_to_readers(&file, &held);
        let is_read = std::fs::read(&file).is_ok();
        drop(held);
        std::fs::remove_file(&file).unwrap();
        is_read
    }

    /// Also of what is not there yet, and where `..` leads back from it.
    #[test]
    fn a_path_is_resolved_as_far_as_it_is_there() {
        let dir = scratch("resolved").canonicalize().unwrap();
        std::fs::create_dir_all(dir.join("real").join("in")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        // (One of the other kind does not say on Windows where it leads.)
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(dir.join("real"), dir.join("link")).unwrap();
        let is = |path: &str| resolved(&dir.join(path)).unwrap();
        assert_eq!(is("link/in"), dir.join("real/in"));
        assert_eq!(is("link/new/one"), dir.join("real/new/one"));
        assert_eq!(is("new/one/../two"), dir.join("new/two"));
        assert_eq!(is("new/../link/in"), dir.join("real/in"));
        assert_eq!(is("new/../link/later"), dir.join("real/later"));
        #[cfg(unix)]
        for path in ["/ws-is-not-there/../../one", "/../one"] {
            let real = resolved(Path::new(path)).unwrap();
            assert_eq!(real, Path::new("/one"), "{path}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Something is there and does not say where it leads: that is not guessed, neither for it nor for what may be
    /// below it.
    #[test]
    fn where_nobody_can_say_what_a_path_is_that_is_an_error() {
        let dir = scratch("unclear").canonicalize().unwrap();
        std::fs::create_dir_all(dir.join("closed").join("in")).unwrap();
        #[cfg(unix)]
        let _open = {
            use std::os::unix::fs::PermissionsExt;
            struct Open(PathBuf);
            impl Drop for Open {
                fn drop(&mut self) {
                    let mode = std::fs::Permissions::from_mode(0o700);
                    std::fs::set_permissions(&self.0, mode).unwrap();
                }
            }
            let mode = std::fs::Permissions::from_mode(0o000);
            std::fs::set_permissions(dir.join("closed"), mode).unwrap();
            Open(dir.join("closed"))
        };
        #[cfg(unix)]
        let unclear = ["closed/in", "closed/new", "closed/new/one"];
        // (A link for a file that leads to a directory.)
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(dir.join("closed"), dir.join("link")).unwrap();
        #[cfg(windows)]
        let unclear = ["link", "link/new", "link/new/one"];
        for path in unclear {
            let is = resolved(&dir.join(path));
            println!("{path}: {is:?}");
            assert!(is.is_err(), "{path}: {is:?}");
        }
        assert_eq!(resolved(&dir.join("new/one")).unwrap(), dir.join("new/one"));
    }

    /// One is put back, and only where just those bytes were read again at its place that is a success.
    /// What else can be by then is told apart, nothing at the place is touched, and what it was copied
    /// from stays.
    #[test]
    fn what_is_put_back_is_called_so_only_once_it_was_read_again() {
        let dir = scratch("read-again");
        let reads_anything = reads_anything(&dir);
        let whole = |_: &[u8]| Ok(1);
        let (file, from) = (dir.join("index"), dir.join(".index.ws-tmp-77"));
        let mut wrong = Vec::new();
        for what in [
            "as it was",
            "closed",
            #[cfg(windows)]
            "closed for a moment",
            "changed",
            "the same under another number",
            "a directory",
            "gone",
            "there before",
            "there before, closed",
        ] {
            if reads_anything && what.contains("closed") {
                println!("{what}: not shown: this account is not held to permissions");
                continue;
            }
            std::fs::write(&from, b"chosen").unwrap();
            let held = Held::default();
            let (at, holds) = (file.clone(), held.clone());
            match what {
                "closed" => cut_short::at("installed", move || close_to_readers(&at, &holds)),
                "closed for a moment" => {
                    let (to_hold, to_drop) = (holds.clone(), holds);
                    cut_short::at("installed", move || close_to_readers(&at, &to_hold));
                    cut_short::at("unread", move || drop(to_drop.borrow_mut().take()));
                }
                "changed" => cut_short::at("installed", move || {
                    std::fs::write(at.with_file_name("other"), b"theirs").unwrap();
                    std::fs::rename(at.with_file_name("other"), &at).unwrap();
                }),
                // (As where a file system has another number for a second name.)
                "the same under another number" => cut_short::at("installed", move || {
                    std::fs::write(at.with_file_name("other"), b"chosen").unwrap();
                    std::fs::rename(at.with_file_name("other"), &at).unwrap();
                }),
                "a directory" => cut_short::at("installed", move || {
                    std::fs::remove_file(&at).unwrap();
                    std::fs::create_dir(&at).unwrap();
                }),
                "gone" => cut_short::at("installed", move || std::fs::remove_file(&at).unwrap()),
                "there before" => std::fs::write(&file, b"there").unwrap(),
                "there before, closed" => {
                    std::fs::write(&file, b"there").unwrap();
                    close_to_readers(&at, &holds);
                }
                _ => {}
            }
            let ended = put_back(&file, 100, &whole, &digest(b"chosen"));
            let there = read_after_all(&file, &held);
            println!("{what}: {ended:?}; there now: {there:?}");
            let is_right = match what {
                "as it was" | "closed for a moment" | "the same under another number" => {
                    ended == Ok(true) && there.as_deref() == Some(b"chosen")
                }
                "closed" => {
                    there.as_deref() == Some(b"chosen")
                        && ended.is_err_and(|why| why.contains("cannot be read again"))
                }
                "changed" => there.as_deref() == Some(b"theirs") && ended.is_err(),
                "a directory" => file.is_dir() && ended.is_err(),
                "gone" => is_gone(&file) && ended.is_err(),
                "there before, closed" => {
                    there.as_deref() == Some(b"there")
                        && ended.is_err_and(|why| why.contains("cannot be told"))
                }
                _ => there.as_deref() == Some(b"there") && ended.is_err(),
            };
            assert_eq!(std::fs::read(&from).unwrap(), b"chosen", "{what}");
            if !is_right {
                wrong.push(what);
            }
            assert_eq!(
                left_beside(&file).unwrap(),
                std::slice::from_ref(&from),
                "{what}"
            );
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_dir(&file);
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// No more files are read to put one back than are looked at to name them: the newest.
    #[test]
    fn no_more_are_read_to_put_one_back_than_are_named() {
        let dir = scratch("how-many");
        let file = dir.join("index");
        for n in 0..=LOOKED_AT {
            let path = dir.join(format!(".index.ws-tmp-{n}"));
            std::fs::write(&path, format!("{n}")).unwrap();
            let age = std::time::Duration::from_secs(n as u64 * 60);
            let made = std::fs::File::options().write(true).open(&path).unwrap();
            made.set_modified(std::time::SystemTime::now() - age)
                .unwrap();
        }
        let read = std::cell::RefCell::new(Vec::new());
        let whole = |bytes: &[u8]| {
            read.borrow_mut()
                .push(String::from_utf8_lossy(bytes).into_owned());
            Ok(1)
        };
        let said = interrupted(&file, 100, &whole).unwrap();
        assert!(
            said.contains("and 1 more, which were not looked at"),
            "{said}"
        );
        assert_eq!(read.borrow().len(), LOOKED_AT);
        let last = LOOKED_AT.to_string();
        cut_short::READ.set(0);
        let ended = put_back(&file, 100, &whole, &digest(last.as_bytes()));
        println!("the oldest of {}: {ended:?}", LOOKED_AT + 1);
        assert_eq!(ended, Ok(false), "one that was not looked at was put back");
        assert_eq!(cut_short::READ.get(), LOOKED_AT, "so many were read");
        let newest = put_back(&file, 100, &whole, &digest(b"0"));
        assert_eq!(newest, Ok(true));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A dotfile that is saved after its backup, and cannot be compared then: nobody knows what is in
    /// it, and it is in no backup. It stays as it is, whatever keeps it from being read.
    #[test]
    fn a_dotfile_that_cannot_be_compared_stays() {
        let dir = scratch("not-compared");
        let reads_anything = reads_anything(&dir);
        let large = || vec![b'x'; COMPARED as usize + 1];
        let mut wrong = Vec::new();
        for what in [
            "closed",
            "a link",
            "large now",
            "large before",
            "large, and as it was",
        ] {
            if reads_anything && what == "closed" {
                println!("{what}: not shown: this account is not held to permissions");
                continue;
            }
            let (to, kept, held) = (dir.join("dotfile"), dir.join("kept"), Held::default());
            let backed_up = if what.starts_with("large ") && what != "large now"
                || what.starts_with("large,")
            {
                large()
            } else {
                b"before".to_vec()
            };
            std::fs::write(&to, &backed_up).unwrap();
            let before = seen(&to, u64::MAX).unwrap();
            let (at, holds) = (to.clone(), held.clone());
            cut_short::meanwhile(move || match what {
                "closed" => {
                    std::fs::write(&at, b"saved").unwrap();
                    close_to_readers(&at, &holds);
                }
                "a link" => {
                    std::fs::remove_file(&at).unwrap();
                    std::fs::write(at.with_file_name("theirs"), b"saved").unwrap();
                    link(&at.with_file_name("theirs"), &at);
                }
                "large now" => std::fs::write(&at, [&large()[..], b"saved"].concat()).unwrap(),
                "large before" => std::fs::write(&at, [&large()[..], b"saved"].concat()).unwrap(),
                _ => {}
            });
            let ended = atomic_write_by([&dir, &kept], &to, b"after", None, &before);
            let is_link = to.is_symlink();
            let there = read_after_all(&to, &held).unwrap();
            let is_saved = there.ends_with(b"saved");
            println!(
                "{what}: {ended:?}; there now: {}{}",
                if is_link { "the link, " } else { "" },
                if there.len() < 20 {
                    String::from_utf8_lossy(&there).into_owned()
                } else {
                    format!("{} bytes, saved: {is_saved}", there.len())
                }
            );
            let is_right = match what {
                "large, and as it was" => ended.is_ok() && there == b"after",
                "a link" => ended.is_err() && is_link,
                _ => ended.is_err() && is_saved,
            };
            if !is_right {
                wrong.push(what);
            }
            std::fs::remove_file(&to).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    fn link(to: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(to, at).unwrap();
    }

    /// Windows tries a rename again while somebody has the file open. What they save meanwhile is in no
    /// backup: also where it cannot be read just then, and they let go of it right after the look.
    #[cfg(windows)]
    #[test]
    fn a_dotfile_that_cannot_be_compared_when_windows_tries_again_stays() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("not-compared-again");
        let (to, kept, held) = (dir.join("dotfile"), dir.join("kept"), Held::default());
        for is_saved in [true, false] {
            std::fs::write(&to, b"before").unwrap();
            let before = seen(&to, u64::MAX).unwrap();
            let open = |to: &Path, share: u32| {
                let mut options = std::fs::OpenOptions::new();
                options.read(true).share_mode(share).open(to).unwrap()
            };
            // (Whoever has it lets others read and write it, and not replace it.)
            *held.borrow_mut() = Some(open(&to, 0x1 | 0x2));
            let (at, holds) = (to.clone(), held.clone());
            cut_short::at("refused", move || {
                if is_saved {
                    std::fs::write(&at, b"saved").unwrap();
                }
                holds.borrow_mut().take();
                *holds.borrow_mut() = Some(open(&at, 0));
            });
            let holds = held.clone();
            cut_short::at("unread", move || drop(holds.borrow_mut().take()));
            let ended = atomic_write_by([&dir, &kept], &to, b"after", None, &before);
            held.borrow_mut().take();
            let there = std::fs::read(&to).unwrap();
            println!(
                "saved: {is_saved}: {ended:?}; there now: {}",
                String::from_utf8_lossy(&there)
            );
            // (One that was only held for a moment, and is as it was, is replaced as before.)
            let wanted: &[u8] = if is_saved { b"saved" } else { b"after" };
            assert_eq!(there, wanted, "{ended:?}");
            assert_eq!(ended.is_err(), is_saved);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The newest first: not all of them are looked at, and that one is what a person wants most.
    #[test]
    fn the_newest_is_named_first() {
        let dir = scratch("newest");
        let file = dir.join("index");
        for n in 0..5u32 {
            let path = dir.join(format!(".index.ws-tmp-{n}"));
            std::fs::write(&path, b"x").unwrap();
            let age = std::time::Duration::from_secs(u64::from((n * 7) % 5) * 60);
            let made = std::fs::File::options().write(true).open(&path).unwrap();
            made.set_modified(std::time::SystemTime::now() - age)
                .unwrap();
        }
        let left = left_beside(&file).unwrap();
        let order: Vec<_> = left.iter().map(|path| path.extension().unwrap()).collect();
        assert_eq!(
            order,
            ["ws-tmp-0", "ws-tmp-3", "ws-tmp-1", "ws-tmp-4", "ws-tmp-2"]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn non_utf8_content_round_trips() {
        let dir = scratch("bytes");
        let data = [0xff, 0xfe, 0x00, b'\r', b'\n', 0x80, b'a'];
        atomic_write(&dir.join("blob"), &data, Some(PRIVATE)).unwrap();
        assert_eq!(read_bytes(&dir.join("blob")).unwrap().unwrap(), data);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_there_reads_as_none() {
        let dir = scratch("none");
        std::fs::write(dir.join("file"), b"x").unwrap();
        assert_eq!(read_bytes(&dir.join("absent")).unwrap(), None);
        assert_eq!(read_bytes(&dir).unwrap(), None); // a directory
        assert_eq!(
            read_bytes(&dir.join("file").join("under-a-file")).unwrap(),
            None
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file whose size says nothing (`/proc` calls each empty): the limit is held while it is
    /// read, and not only asked of the size beforehand.
    #[cfg(target_os = "linux")]
    #[test]
    fn no_more_is_read_than_was_said_whatever_the_size_is_called() {
        let endless = Path::new("/proc/self/status");
        assert_eq!(std::fs::metadata(endless).unwrap().len(), 0);
        let whole = read_ordinary(endless, 1 << 20).unwrap().1.len();
        assert!(whole > 64, "{whole}");
        let error = read_ordinary(endless, 64).unwrap_err().to_string();
        assert_eq!(error, "it has more than 64 bytes");
    }

    #[cfg(unix)]
    #[test]
    fn private_files_and_directories_are_private_whatever_the_umask() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        let dir = scratch("modes");
        atomic_write(&dir.join("secret"), b"x", Some(PRIVATE)).unwrap();
        assert_eq!(mode(&dir.join("secret")), 0o600);
        // A leftover temporary file with a loose mode does not make the result loose, and is
        // not touched: under the name 0.3.0 gave one, with this process's own id.
        let leftover = dir.join(format!(".secret.ws-tmp-{}", std::process::id()));
        std::fs::write(&leftover, b"old").unwrap();
        std::fs::set_permissions(&leftover, std::fs::Permissions::from_mode(0o644)).unwrap();
        atomic_write(&dir.join("secret"), b"y", Some(PRIVATE)).unwrap();
        assert_eq!(mode(&dir.join("secret")), 0o600);
        assert_eq!(std::fs::read(&leftover).unwrap(), b"old");
        assert_eq!(mode(&leftover), 0o644);

        let store = dir.join("a").join("store");
        private_dir(&store).unwrap();
        assert_eq!(mode(&store), 0o700);
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&store).unwrap(); // tightened
        assert_eq!(mode(&store), 0o700);
        assert!(make_private(&store).is_err()); // exists: the claim fails
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
