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
fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn fingerprint(path: &Path, data: Option<&[u8]>) -> Fingerprint {
    let sha = digest;
    // Whether the path itself is a symbolic link is part of what was seen: a file swapped
    // for a link to the same content (or the reverse) is not the same thing on disk.
    let link = i64::from(path.symlink_metadata().is_ok_and(|meta| meta.is_symlink())) << 40;
    match std::fs::metadata(path) {
        Err(_) if link != 0 => Some((data.map(sha).unwrap_or_default(), -2)),
        Err(_) => data.map(|data| (sha(data), -1)),
        Ok(meta) => {
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::MetadataExt;
                i64::from(meta.mode())
            };
            #[cfg(not(unix))]
            let mode = i64::from(meta.is_dir()) * 2 + i64::from(meta.permissions().readonly());
            Some((data.map(sha).unwrap_or_default(), mode | link))
        }
    }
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

/// How many names are tried for one before giving up.
const NAMES: u32 = 16;
/// The most that is read of a file to know it again.
const COMPARED: u64 = 16 << 20;

/// The sibling a write goes to first: made by this very call, under a name that nothing had.
struct Temp {
    path: PathBuf,
    made: Identity,
    /// Held open on Unix, so that its number is not given to another file meanwhile. (A file's
    /// number on Windows says which use of it this is, and the rename is as it was.)
    _held: Option<std::fs::File>,
}

impl Temp {
    fn is_there(&self) -> bool {
        owned::identity(&self.path).is_ok_and(|now| now == self.made)
    }

    /// Remove it, if it is still what has its name. On Windows the look and the removal are of one
    /// handle; on Unix another file could take the name between the two.
    fn remove(self) -> io::Result<()> {
        #[cfg(windows)]
        {
            use owned::windows::{DELETE, FILE_READ_ATTRIBUTES, delete, open_for};
            let file = open_for(&self.path, DELETE | FILE_READ_ATTRIBUTES)?;
            if owned::identity_of_open(&file)? == self.made {
                delete(&file)?;
            }
        }
        #[cfg(not(windows))]
        if self.is_there() {
            std::fs::remove_file(&self.path)?;
        }
        Ok(())
    }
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
    let mut bytes = Vec::new();
    (&file).take(most + 1).read_to_end(&mut bytes)?;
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

/// `atomic_write` for a file in a directory that something else copies whole. (The tests' name for it so
/// far: `by` and `aside` are not used yet.)
pub fn atomic_write_by(
    by: &Path,
    aside: &Path,
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
) -> io::Result<()> {
    let _ = (by, aside);
    atomic_write(path, data, mode)
}

/// `atomic_write` into a directory that must already be there: a file whose directory has
/// gone is an error, and the directory is not made again (a run's record is never written
/// into a directory it did not make).
pub fn atomic_write_existing(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    replace(path, data, mode, &mut || true).map(|_| ())
}

/// `atomic_write`, with one question asked at the last moment: the temporary file is
/// written and flushed first, then `still` is asked, and only on `true` is it renamed
/// into place. On `false` the temporary file is removed and nothing has changed
/// (`Ok(false)`). This is for a writer that read the file, prepared its replacement, and
/// must not replace a file that has changed since: the question is asked as close to the
/// replacement as it can be. It is not a lock: another writer can still replace the file
/// between the answer and the rename.
///
/// The temporary file is one that this very call made, under a name that nothing had: no other
/// writer's is touched, nor one that was left.
pub fn atomic_write_if(
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
    still: &mut dyn FnMut() -> bool,
) -> io::Result<bool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    replace(path, data, mode, still)
}

/// What the three have in common. The new file is removed after a failure only where the previous
/// one is known to have survived it: the same file, with the same bytes. Otherwise it may be the
/// last whole copy, so it is kept, and the error says where and why.
fn replace(
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
    still: &mut dyn FnMut() -> bool,
) -> io::Result<bool> {
    let temp = write_temp(path, data, mode)?;
    let before = seen(path);
    if !still() {
        let _ = temp.remove();
        return Ok(false);
    }
    let Err(error) = rename_over(&temp.path, path) else {
        return Ok(true);
    };
    let why = match (&before, seen(path)) {
        (Ok(Some(before)), Ok(Some(now))) if *before == now => {
            let _ = temp.remove();
            return Err(error);
        }
        (_, Ok(None)) => "it is not there now",
        (Ok(_), Ok(Some(_))) => "what is there now is not what was there before",
        _ => "whether it is as it was before cannot be told",
    };
    let new = if temp.is_there() { "kept" } else { "gone too" };
    let words = error.to_string();
    let words = words.split(" (os error").next().unwrap_or(&words);
    let temp = temp.path.display();
    let said = format!("{words}: {why}, and what was to replace it is {new}: {temp}");
    Err(io::Error::new(error.kind(), said))
}

/// Whether nothing at all has the name `path` (a link to nowhere has it).
pub(crate) fn is_gone(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// The files beside `path` that have the name of one that was to replace it, those of an older `ws`
/// included. Of a directory that cannot be listed whole that is what is said (`Err`), and never
/// "there are none".
pub(crate) fn left_beside(path: &Path) -> Result<Vec<PathBuf>, String> {
    let listed = std::fs::read_dir(path.parent().unwrap_or(Path::new("."))).and_then(|entries| {
        #[cfg(test)]
        let entries = cut_short::listed(path.parent().unwrap(), entries);
        entries.collect::<io::Result<Vec<_>>>()
    });
    let entries = match listed {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            return Err(format!(
                "whether a file that was to replace it lies beside it cannot be told: {error}"
            ));
        }
    };
    let start = temp_start(path);
    let is_one = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.strip_prefix(&start).is_some_and(is_temp_end)
    };
    let mut left: Vec<PathBuf> = entries.iter().map(std::fs::DirEntry::path).collect();
    left.retain(is_one);
    left.sort();
    Ok(left)
}

/// A process's id, and from 0.3.1 the random part.
fn is_temp_end(end: &str) -> bool {
    let (id, random) = end.split_once('-').unwrap_or((end, "0123456789abcdef"));
    let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    id.parse::<u32>().is_ok() && random.len() == 16 && random.bytes().all(is_hex)
}

/// How many of the files that were to replace one are looked at.
const LOOKED_AT: usize = 32;

/// What a person has to know of a file that is not there, if one that was to replace it may lie
/// beside it. `None`: it is there, or there is none. `whole` says how many entries the bytes of one
/// have, or why they are none; `most` is what is read of each. Nothing is chosen, changed or put
/// back here.
pub(crate) fn interrupted(
    path: &Path,
    most: u64,
    whole: &dyn Fn(&[u8]) -> Result<usize, String>,
) -> Option<String> {
    if !is_gone(path) {
        return None;
    }
    let left = match left_beside(path) {
        Ok(left) if left.is_empty() => return None,
        Ok(left) => left,
        Err(why) => return Some(format!("it is not there, and {why}")),
    };
    let mut said = "it is not there, and what was to replace it is: a replacement or a first \
                    write was interrupted. ws does not choose or restore one:"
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
                ": whole, {entries} entries. To put it back{}",
                to_put_back(file, path, &digest)
            )),
        }
    }
    if left.len() > LOOKED_AT {
        let more = left.len() - LOOKED_AT;
        said.push_str(&format!("\n  and {more} more, which were not looked at"));
    }
    said.push_str("\n  To begin anew instead, move all of them to another directory");
    Some(said)
}

/// Said of a file that is there (`what`), if one that was to replace it is the very same file: on
/// Linux a recovery that stopped halfway leaves that. An older `ws` that is given the process id in
/// that name would write into it, and so into the file that was put back.
pub(crate) fn warn_of_a_second_name(path: &Path, what: &str) {
    let Ok(there) = owned::identity(path) else {
        return;
    };
    let is_it = |file: &PathBuf| owned::identity(file).is_ok_and(|one| one == there);
    let why = match left_beside(path).map(|left| left.into_iter().find(is_it)) {
        Ok(None) => return,
        Ok(Some(name)) => format!(
            "its recovery is not finished: {} is still a second name of it, by which an older ws \
             could write into it. Remove that name, or run the command that put it back again",
            name.display()
        ),
        Err(why) => why,
    };
    let path = path.display();
    term::warn(&format!(
        "look at this first: of the {what} ({path}), {why}"
    ));
}

/// The command that puts `from` where `to` is not: at exactly that name, never over or into
/// something, only while it is the ordinary file with the content that was looked at, and with a
/// look at what is there afterwards. On Linux that is a second name and then the first one's
/// removal, so that nothing is ever replaced: stopped between the two, the same command finishes it.
/// What it cannot see is a change between its last look and that removal.
fn to_put_back(from: &Path, to: &Path, digest: &str) -> String {
    // (Whole paths: .NET does not begin from the directory that PowerShell is in.)
    let text = |path: &Path| Some(std::path::absolute(path).ok()?.to_str()?.to_string());
    let (Some(from), Some(to)) = (text(from), text(to)) else {
        return ", no command can be given: its name cannot be written as text".to_string();
    };
    if cfg!(windows) {
        // PowerShell ends a quoted text at each of these, and takes one twice for itself.
        let is_quote = |c| matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}');
        let twice = |c| std::iter::repeat_n(c, 1 + usize::from(is_quote(c)));
        let quote = |text: &str| format!("'{}'", text.chars().flat_map(twice).collect::<String>());
        // (1040: a directory, or a reparse point.)
        return format!(
            ", in PowerShell:\n    \
             & {{ $ErrorActionPreference = 'Stop'; $from = {}; $to = {}; $sha = '{digest}'; \
             $of = {{ [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().\
             ComputeHash([IO.File]::ReadAllBytes($args[0]))) -replace '-' }}; \
             if (([IO.File]::GetAttributes($from) -band 1040) -ne 0 -or (& $of $from) -ne $sha) \
             {{ throw 'it is not what was looked at: nothing was moved' }}; \
             [IO.File]::Move($from, $to); if ((& $of $to) -ne $sha) \
             {{ throw 'what was moved is not what was looked at: look at it before ws is used' }} }}",
            quote(&from),
            quote(&to)
        );
    }
    format!(
        ", in sh, bash or zsh:\n    \
         ( from={} to={} sha='{digest}  -'; refuse() {{ echo \"$1\" >&2; exit 1; }}; \
         [ -f \"$from\" ] && [ ! -L \"$from\" ] && [ \"$(sha256sum <\"$from\")\" = \"$sha\" ] \
         || refuse 'it is not what was looked at: nothing was moved'; \
         [ ! -L \"$to\" ] && [ \"$from\" -ef \"$to\" ] || command ln -T -- \"$from\" \"$to\" \
         || refuse 'nothing was moved'; \
         [ \"$from\" -ef \"$to\" ] && [ \"$(sha256sum <\"$to\")\" = \"$sha\" ] \
         || refuse 'what is there is not what was looked at: look at it before ws is used'; \
         command rm -f -- \"$from\" \
         || refuse 'not finished: the first name is still a second name of what was put back' )",
        super::process::posix_join(&[from]),
        super::process::posix_join(&[to])
    )
}

/// What is at `path`, to know it again: nothing, or an ordinary file.
fn seen(path: &Path) -> io::Result<Option<(Identity, Vec<u8>)>> {
    match read_ordinary(path, COMPARED) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

fn write_temp(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<Temp> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode.unwrap_or(0o666));
    }
    let start = temp_start(path);
    let mut tried = 1;
    let (tmp, file) = loop {
        let end = format!("{}-{:016x}", std::process::id(), owned::random());
        let tmp = path.with_file_name(format!("{start}{end}"));
        match options.open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && tried < NAMES => {
                tried += 1;
            }
            Err(error) => return Err(error),
        }
    };
    let made = owned::identity_of_open(&file)?;
    let filled = fill(&file, data, mode);
    let temp = Temp {
        path: tmp,
        made,
        _held: cfg!(unix).then_some(file),
    };
    if let Err(error) = filled {
        let _ = temp.remove();
        return Err(error);
    }
    Ok(temp)
}

fn fill(mut file: &std::fs::File, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    file.write_all(data)?;
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        // Past the umask, and past a temporary file a crashed run left with another mode.
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    // A failed write can surface only now (a full disk or a quota on a network home reports
    // at flush or close). Find out before the rename puts a short file in the real one's place.
    file.sync_all()
}

/// Rename, replacing what is there. On Windows a scanner can hold the just-closed file for a
/// moment (endpoint protection opens each file as it closes), which fails the rename with
/// "access denied" or "sharing violation": those two, and only those, are retried for at
/// most a second.
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let started = std::time::Instant::now();
        let mut wait = std::time::Duration::from_millis(10);
        loop {
            match rename_once(from, to) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let held = matches!(error.raw_os_error(), Some(5) | Some(32));
                    if !held || started.elapsed() >= std::time::Duration::from_secs(1) {
                        return Err(error);
                    }
                    std::thread::sleep(wait);
                    wait = (wait * 2).min(std::time::Duration::from_millis(100));
                }
            }
        }
    }
    #[cfg(not(windows))]
    rename_once(from, to)
}

fn rename_once(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(debug_assertions)]
    if let Some(error) = refused_for_a_test(from, to) {
        return Err(error);
    }
    std::fs::rename(from, to)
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
        let base = std::env::temp_dir();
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
/// fails after some of its entries, as a network or a failing disk makes it.
#[cfg(test)]
pub(crate) mod cut_short {
    use std::cell::RefCell;
    use std::fs::{DirEntry, ReadDir};
    use std::io;
    use std::path::{Path, PathBuf};

    thread_local! {
        static CUT: RefCell<Option<(PathBuf, usize, io::ErrorKind)>> = const { RefCell::new(None) };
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
        match CUT.with_borrow(Clone::clone) {
            Some((cut, entries, kind)) if cut == dir => Box::new(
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
                (registry::look(&file, "nothing was opened").is_err(), record)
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
