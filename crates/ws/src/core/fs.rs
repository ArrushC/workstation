//! Files, written so that a crash never leaves half of one and a private one is never
//! readable on the way.
//!
//! Two guarantees, and where each stops:
//!
//! - **A process that dies.** A write goes to a sibling temporary file and is renamed over
//!   the real one, and a rename is all or nothing. Whenever ws is killed, the real file is
//!   either the old content or the new, whole. This is what the tests hold.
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

use std::io::{self, Write};
use std::path::{Path, PathBuf};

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

pub fn fingerprint(path: &Path, data: Option<&[u8]>) -> Fingerprint {
    use sha2::{Digest, Sha256};
    let sha = |data: &[u8]| {
        Sha256::digest(data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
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

/// The sibling a write goes to first. Named with a leading dot, which blob cleanup skips, and
/// with this process's id, so two writers never share one.
fn temp_for(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.ws-tmp-{}", std::process::id()))
}

/// Write `data` to `path` through a sibling temporary file and a rename. The temporary file
/// is created with `mode` (Unix), so a private file is private from its first byte.
pub fn atomic_write(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = temp_for(path);
    let result = write_then_rename(&tmp, path, data, mode);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `atomic_write` into a directory that must already be there: a file whose directory has
/// gone is an error, and the directory is not made again (a run's record is never written
/// into a directory it did not make).
pub fn atomic_write_existing(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    let tmp = temp_for(path);
    let result = write_then_rename(&tmp, path, data, mode);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `atomic_write`, with one question asked at the last moment: the temporary file is
/// written and flushed first, then `still` is asked, and only on `true` is it renamed
/// into place. On `false` the temporary file is removed and nothing has changed
/// (`Ok(false)`). This is for a writer that read the file, prepared its replacement, and
/// must not replace a file that has changed since: the question is asked as close to the
/// replacement as it can be. It is not a lock: another writer can still replace the file
/// between the answer and the rename.
///
/// The temporary file is this process's own (its id is in the name): no other writer's
/// temporary file is touched.
pub fn atomic_write_if(
    path: &Path,
    data: &[u8],
    mode: Option<u32>,
    still: &mut dyn FnMut() -> bool,
) -> io::Result<bool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = temp_for(path);
    let result = write_temp(&tmp, data, mode).and_then(|()| {
        if still() {
            rename_over(&tmp, path).map(|()| true)
        } else {
            Ok(false)
        }
    });
    if !matches!(result, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_then_rename(tmp: &Path, path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    write_temp(tmp, data, mode)?;
    rename_over(tmp, path)
}

fn write_temp(tmp: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode.unwrap_or(0o666));
    }
    let mut file = options.open(tmp)?;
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
    file.sync_all()?;
    drop(file);
    Ok(())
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
    if let Some(error) = refused_for_a_test(to) {
        return Err(error);
    }
    std::fs::rename(from, to)
}

/// Debug builds only (the tests' builds): `WS_DEBUG_REPLACE=<how>:<file name>` makes the
/// replacement of a file of that name fail. `refused`: the old one stays. `gone`: its name is gone.
/// `killed`: so is this process, right after it. `late`: it is gone for a while, and then replaced.
#[cfg(debug_assertions)]
fn refused_for_a_test(to: &Path) -> Option<io::Error> {
    let asked = std::env::var("WS_DEBUG_REPLACE").ok()?;
    let (how, name) = asked.split_once(':')?;
    if to.file_name()? != name {
        return None;
    }
    if how != "refused" {
        let _ = std::fs::remove_file(to);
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

    #[cfg(unix)]
    #[test]
    fn private_files_and_directories_are_private_whatever_the_umask() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        let dir = scratch("modes");
        atomic_write(&dir.join("secret"), b"x", Some(PRIVATE)).unwrap();
        assert_eq!(mode(&dir.join("secret")), 0o600);
        // A leftover temporary file with a loose mode does not make the result loose.
        std::fs::write(temp_for(&dir.join("secret")), b"old").unwrap();
        std::fs::set_permissions(
            temp_for(&dir.join("secret")),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        atomic_write(&dir.join("secret"), b"y", Some(PRIVATE)).unwrap();
        assert_eq!(mode(&dir.join("secret")), 0o600);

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
