//! A directory this invocation made for itself, and its removal once the tool that used it
//! has ended (`backup verify`'s restore drill, `debug check`'s trace): the owner's decision
//! O.3 (stage 2.6a), and the owner's corrections on #244 (item 3).
//!
//! **What is owned.** The directory is made exclusively (never one that was there),
//! private (0700 on Unix), under the system's temporary directory made absolute (a
//! relative `TMPDIR` is taken from the current directory: a tool started elsewhere must be
//! given the same place; an empty one is `/tmp`, as Python's `tempfile` has it), with a
//! name no other user can foresee (the pid and a random number). At once it is opened as
//! itself and held: a descriptor on Unix (`O_DIRECTORY | O_NOFOLLOW`, close-on-exec), a
//! handle on Windows (not inheritable, and refusing anyone a rename or a deletion of it),
//! kept until its removal and never given to a program this process starts. Its identity
//! is taken through it (device and inode on Unix; on Windows the volume and the 128-bit
//! file id, or the 64-bit index where the file system has no 128-bit one). Nothing else is
//! ever removed: never an older directory because of its name.
//!
//! **Removal**, only after the tool has definitely ended:
//! - Unix: the directory made is emptied through its held descriptor, wherever it now is.
//!   A directory moved away, or removed and made again, or a link, at its path is never
//!   touched (refused, and said); while the descriptor is held its inode cannot be given to
//!   another directory, so a new one is never taken for it. The tree is walked through
//!   directory descriptors: every directory below is opened with `O_NOFOLLOW |
//!   O_DIRECTORY` from its parent's descriptor and its identity compared with what its
//!   parent listed, so nothing is reached through a link. A directory on another file
//!   system is not entered. A directory of the tree is given read, write and search for its
//!   owner (through its own descriptor) only where it lacks them; one its owner cannot even
//!   read is opened as a path (Linux, `O_PATH`) and changed through that descriptor, or
//!   kept where that is not available. Every other entry (a file, a link, a hard link to a
//!   file outside the tree) is unlinked by name from its parent's descriptor, its
//!   permissions never changed: a file outside the tree that shares it keeps its contents
//!   and its mode. The directory itself, then empty, is removed by name only while that
//!   name is still it.
//! - Windows: held since it was made, the root is where it was made. Once its handle shows
//!   it is still a directory and not a reparse point, what is in it is removed by the
//!   standard library's `remove_dir_all` (std 1.100.1), which opens the root as itself and
//!   everything under it relative to its parent's handle without following any reparse
//!   point (`OBJ_DONT_REPARSE`): a link or junction is removed as itself, never followed or
//!   entered. It deletes with POSIX semantics, ignoring a read-only attribute rather than
//!   changing it, so no attribute is changed anywhere: a read-only file that is a hard
//!   link to one outside the tree is unlinked, and the file outside keeps its contents and
//!   attributes. The standard library stops at its first error (a file another program
//!   holds open for a moment, or on a file system with no such deletion, FAT, a read-only
//!   file): the removal is tried a few times, a moment apart, and then what is left in the
//!   root is said by name (the system's error does not name the entry it stopped at; a
//!   listing that fails is never taken for an empty directory). Then the hold is let go,
//!   a handle that may delete is opened on the root, its identity checked again, and the
//!   root deleted through that same handle: what is deleted is the directory checked.
//! - Whatever cannot be removed is kept, with every directory above it, and said.
//!
//! **Limits.** This is not a sandbox. On Unix the root's name is looked up once more, to
//! remove it when empty, after a look that finds it still the directory made: an empty
//! directory or a link put there in that moment by another process of the same user would
//! be removed instead (`rmdir` removes only an empty directory). On Windows the moment
//! between letting the hold go and opening the deleting handle could let another process
//! rename the root away: the identity check then refuses the deletion. On Unix a mount of
//! the same file system inside the tree (a bind mount, which needs privileges) has the
//! tree's device and is entered. On Windows what was left in a tree that could not be
//! removed whole is named by its root and the names left in it, not one by one. A `ws` that
//! is killed, or a host that stops, removes nothing.

use std::io;
use std::path::{Path, PathBuf};

/// What a file or directory is, whatever its name: it does not change when it is renamed,
/// and a new one at the same path has another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub device: u64,
    pub file: u128,
}

/// The identity of what is at `path` itself (a link is its own, never followed).
pub fn identity(path: &Path) -> io::Result<Identity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = path.symlink_metadata()?;
        Ok(Identity {
            device: meta.dev(),
            file: u128::from(meta.ino()),
        })
    }
    #[cfg(windows)]
    {
        let file = windows::open(path)?;
        let info = windows::information(&file)?;
        Ok(windows::identity_of(&file, &info))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::other("no file identity on this system"))
    }
}

/// The identity of what `path` leads to, a link or junction followed (Unix: `stat`; Windows:
/// through a handle on it, `followed_directory`): what a state directory reached through a link
/// is, whatever it is called (the workspace registry's lock, `workspace::lock`).
pub(crate) fn followed_identity(path: &Path) -> io::Result<Identity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path)?;
        Ok(Identity {
            device: meta.dev(),
            file: u128::from(meta.ino()),
        })
    }
    #[cfg(windows)]
    {
        followed_directory(path).map(|(_, identity, _)| identity)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::other("no file identity on this system"))
    }
}

/// The identity of a file this process has open, through its descriptor or handle (Unix:
/// `fstat`), whatever its path now names.
pub(crate) fn identity_of_open(file: &std::fs::File) -> io::Result<Identity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        Ok(Identity {
            device: meta.dev(),
            file: u128::from(meta.ino()),
        })
    }
    #[cfg(windows)]
    {
        let info = windows::information(file)?;
        Ok(windows::identity_of(file, &info))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = file;
        Err(io::Error::other("no file identity on this system"))
    }
}

/// Windows: what `path` leads to (a link or junction followed), opened to read its
/// attributes and held: the handle, its identity, and whether it is a directory. Every
/// sharing mode is allowed, so the holder disturbs no one's use of it (`ws resume` holds a
/// picker's directories this way).
#[cfg(windows)]
pub(crate) fn followed_directory(path: &Path) -> io::Result<(std::fs::File, Identity, bool)> {
    let file = windows::open_followed(path)?;
    let info = windows::information(&file)?;
    let directory = info.attributes & windows::DIRECTORY != 0;
    let identity = windows::identity_of(&file, &info);
    Ok((file, identity, directory))
}

/// A directory opened as itself, never through a link at its own name, and held: a descriptor
/// (Unix), or a handle that lets nobody rename or delete it (Windows), and its identity, taken
/// through that. Never inherited by a program this process starts (opened close-on-exec, and
/// not inheritable).
#[derive(Debug)]
pub(crate) struct Held {
    #[cfg(unix)]
    pub(crate) dir: std::os::fd::OwnedFd,
    #[cfg(windows)]
    pub(crate) dir: std::fs::File,
    pub(crate) identity: Identity,
}

impl Held {
    /// (Windows: what is not a directory, or a reparse point, is `NotADirectory`, without a
    /// code of the system's; on Unix the system refuses both.)
    pub(crate) fn open(path: &Path) -> io::Result<Held> {
        #[cfg(unix)]
        {
            let dir = unix_walk::open_dir(None, path.as_os_str())?;
            let identity = unix_walk::identity_of(&unix_walk::stat(&dir)?);
            Ok(Held { dir, identity })
        }
        #[cfg(windows)]
        {
            let dir = windows::hold(path)?;
            let info = windows::information(&dir)?;
            if info.attributes & windows::REPARSE_POINT != 0
                || info.attributes & windows::DIRECTORY == 0
            {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            let identity = windows::identity_of(&dir, &info);
            Ok(Held { dir, identity })
        }
        #[cfg(not(any(unix, windows)))]
        {
            identity(path).map(|identity| Held { identity })
        }
    }
}

/// A directory made by this invocation, opened then and held until it is removed.
#[derive(Debug)]
pub struct OwnedDir {
    path: PathBuf,
    held: Held,
}

/// What a removal left: each path kept, and why.
#[derive(Debug, Default)]
pub struct Cleanup {
    pub kept: Vec<(PathBuf, String)>,
}

impl Cleanup {
    pub fn complete(&self) -> bool {
        self.kept.is_empty()
    }

    fn keep(&mut self, path: &Path, why: impl Into<String>) {
        self.kept.push((path.to_path_buf(), why.into()));
    }
}

impl OwnedDir {
    /// A new directory `<prefix><pid>-<a random number>` under the system's temporary
    /// directory (made absolute), made exclusively and private.
    pub fn make(prefix: &str) -> io::Result<OwnedDir> {
        let base = absolute(temp_dir())?;
        for _ in 0..1000u32 {
            let path = base.join(format!("{prefix}{}-{}", std::process::id(), random()));
            match super::fs::make_private(&path) {
                Ok(()) => return held_from_the_start(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other(format!(
            "no free name for a directory {prefix}… in {}",
            base.display()
        )))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Remove the directory and what is in it, as the module describes; what could not be
    /// removed is in the answer. (Dropping an `OwnedDir` instead removes nothing: it lets go
    /// of its descriptor or handle.)
    pub fn remove(self) -> Cleanup {
        let mut cleanup = Cleanup::default();
        #[cfg(unix)]
        unix_walk::remove(&self.path, &self.held.dir, self.held.identity, &mut cleanup);
        #[cfg(windows)]
        windows_walk::remove(&self.path, self.held.dir, self.held.identity, &mut cleanup);
        #[cfg(not(any(unix, windows)))]
        cleanup.keep(&self.path, "no removal on this system");
        cleanup
    }
}

/// The directory just made at `path`, opened as itself and held, its identity taken through
/// that descriptor or handle (what is at the path now, never through a link).
fn held_from_the_start(path: PathBuf) -> io::Result<OwnedDir> {
    match Held::open(&path) {
        Ok(held) => Ok(OwnedDir { path, held }),
        #[cfg(windows)]
        Err(error) if error.raw_os_error().is_none() => Err(io::Error::other(format!(
            "{} is not the directory just made",
            path.display()
        ))),
        Err(error) => Err(error),
    }
}

/// The system's temporary directory; on Unix `/tmp` where `TMPDIR` is set but empty (as
/// Python's `tempfile` passes an empty one over).
fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir();
    if cfg!(unix) && dir.as_os_str().is_empty() {
        PathBuf::from("/tmp")
    } else {
        dir
    }
}

/// `dir` absolute: a relative one is taken from the current directory (nothing is looked
/// up or followed; `..` is kept, where Python's `abspath` would fold it).
fn absolute(dir: PathBuf) -> io::Result<PathBuf> {
    std::path::absolute(dir)
}

/// A number another user cannot foresee: from the keys the standard library draws from the
/// system's random source for each thread's hash maps.
pub(crate) fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

const REPLACED: &str =
    "was replaced since it was made (or is now a link): nothing in it was removed";

#[cfg_attr(not(unix), allow(dead_code))]
/// The directory made is not at its path now (moved, or removed and something else put
/// there): what was in it was removed through the descriptor held since it was made, and
/// nothing at the path was touched.
const NOT_AT_ITS_PATH: &str = "is no longer the directory made for this run (moved, removed \
     or replaced by another process): what was in the directory made was removed through \
     the descriptor held since it was made, and what is at this path now is left as it is";

/// The entries kept since `before`, named under `root`, which no longer leads to the
/// directory made: those inside it are said instead as one entry of `root`, with how many
/// there were (their paths under `root` may now lead elsewhere, or nowhere); what was said
/// of the directory made itself (it could not be listed, say) is kept, with where it is.
#[cfg_attr(not(unix), allow(dead_code))]
fn moved_with_some_kept(root: &Path, before: usize, cleanup: &mut Cleanup) {
    let gone = "is no longer the directory made for this run (moved, removed or replaced by \
                another process)";
    let (itself, inside): (Vec<_>, Vec<_>) = cleanup
        .kept
        .drain(before..)
        .partition(|(path, _)| path == root);
    for (_, why) in itself {
        cleanup.keep(
            root,
            format!(
                "{gone}; the directory made {why}, wherever it now is; what is at this path \
                 now is left as it is"
            ),
        );
    }
    if !inside.is_empty() {
        let kept = inside.len();
        let entries = if kept == 1 { "entry" } else { "entries" };
        cleanup.keep(
            root,
            format!(
                "{gone}, and {kept} {entries} in the directory made could not be removed: \
                 they are wherever that directory now is, and what is at this path now is left \
                 as it is"
            ),
        );
    }
}

#[cfg(unix)]
pub(crate) mod unix_walk {
    use std::ffi::{CStr, CString, OsStr, OsString};
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    use super::{Cleanup, Identity, NOT_AT_ITS_PATH, REPLACED};

    pub fn remove(root: &Path, held: &OwnedFd, made: Identity, cleanup: &mut Cleanup) {
        match stat(held) {
            Ok(st) if identity_of(&st) == made && st.st_mode & libc::S_IFMT == libc::S_IFDIR => {}
            Ok(_) => {
                cleanup.keep(root, REPLACED);
                return;
            }
            Err(error) => {
                cleanup.keep(root, format!("could not be looked at: {error}"));
                return;
            }
        }
        // Emptied through the descriptor held since it was made: the directory made,
        // wherever it now is, never one put at its path since.
        let before = cleanup.kept.len();
        empty(held, root, made.device, cleanup);
        if cleanup.kept.len() != before {
            // What was kept is named under the path the directory was made at, which is
            // true only while it is still there. (Whether it is, when that cannot be
            // looked at, is not known: the names are left as they are.)
            match super::identity(root) {
                Ok(now) if now != made => super::moved_with_some_kept(root, before, cleanup),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    super::moved_with_some_kept(root, before, cleanup);
                }
                _ => {}
            }
            return;
        }
        // The directory itself goes by name, and only while the name is still it (the held
        // descriptor keeps its inode from being given to another).
        match super::identity(root) {
            Ok(now) if now == made => {
                if let Err(error) = std::fs::remove_dir(root) {
                    cleanup.keep(root, format!("could not be removed: {error}"));
                }
            }
            Ok(_) => cleanup.keep(root, NOT_AT_ITS_PATH),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                cleanup.keep(root, NOT_AT_ITS_PATH);
            }
            Err(error) => cleanup.keep(root, format!("could not be looked at: {error}")),
        }
    }

    /// Remove what is in the directory open as `dir` (`path` names it in what is said).
    fn empty(dir: &OwnedFd, path: &Path, device: u64, cleanup: &mut Cleanup) {
        match stat(dir) {
            Ok(st) if st.st_mode & 0o700 != 0o700 => {
                if let Err(error) = chmod(dir, (st.st_mode & 0o7777) | 0o700) {
                    cleanup.keep(path, format!("could not be opened up for removal: {error}"));
                    return;
                }
            }
            Ok(_) => {}
            Err(error) => {
                cleanup.keep(path, format!("could not be looked at: {error}"));
                return;
            }
        }
        let names = match names(dir) {
            Ok(names) => names,
            Err(error) => {
                cleanup.keep(path, format!("could not be listed: {error}"));
                return;
            }
        };
        for name in names {
            let child = path.join(&name);
            let st = match stat_at(dir, &name) {
                Ok(st) => st,
                Err(error) => {
                    cleanup.keep(&child, format!("could not be looked at: {error}"));
                    continue;
                }
            };
            if st.st_mode & libc::S_IFMT != libc::S_IFDIR {
                // A file, a link, anything else: its name goes, nothing about it changes.
                if let Err(error) = unlink_at(dir, &name, false) {
                    cleanup.keep(&child, format!("could not be removed: {error}"));
                }
                continue;
            }
            let listed = identity_of(&st);
            if listed.device != device {
                cleanup.keep(&child, "is on another file system: not entered");
                continue;
            }
            let fd = match open_checked(Some(dir), &name, listed) {
                Ok(fd) => fd,
                Err(why) => {
                    cleanup.keep(&child, why);
                    continue;
                }
            };
            let before = cleanup.kept.len();
            empty(&fd, &child, device, cleanup);
            drop(fd);
            if cleanup.kept.len() == before
                && let Err(error) = unlink_at(dir, &name, true)
            {
                cleanup.keep(&child, format!("could not be removed: {error}"));
            }
        }
    }

    /// `name` (in `at`, or a path) opened as a directory, never through a link, and only if
    /// it is the one `want` identifies. One its owner cannot read is opened as a path
    /// (Linux) and given read, write and search through that descriptor first.
    fn open_checked(at: Option<&OwnedFd>, name: &OsStr, want: Identity) -> Result<OwnedFd, String> {
        let fd = match open_dir(at, name) {
            Ok(fd) => fd,
            Err(error) if error.raw_os_error() == Some(libc::EACCES) => {
                opened_up(at, name, want)?;
                open_dir(at, name).map_err(|error| format!("could not be opened: {error}"))?
            }
            Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Err(REPLACED.into()),
            Err(error) if error.raw_os_error() == Some(libc::ENOTDIR) => {
                return Err(REPLACED.into());
            }
            Err(error) => return Err(format!("could not be opened: {error}")),
        };
        match stat(&fd) {
            Ok(st) if identity_of(&st) == want => Ok(fd),
            Ok(_) => Err(REPLACED.into()),
            Err(error) => Err(format!("could not be looked at: {error}")),
        }
    }

    #[cfg(target_os = "linux")]
    fn opened_up(at: Option<&OwnedFd>, name: &OsStr, want: Identity) -> Result<(), String> {
        let name_c = c(name).map_err(|error| error.to_string())?;
        // SAFETY: `openat` with a valid descriptor (or AT_FDCWD) and a NUL-terminated name.
        let raw = unsafe {
            libc::openat(
                at.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd),
                name_c.as_ptr(),
                libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(format!(
                "could not be opened: {}",
                io::Error::last_os_error()
            ));
        }
        // SAFETY: a descriptor `openat` just returned, owned from here.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let st = stat(&fd).map_err(|error| format!("could not be looked at: {error}"))?;
        if identity_of(&st) != want {
            return Err(REPLACED.into());
        }
        // The descriptor's own entry in /proc names this directory itself (chmod of an
        // `O_PATH` descriptor's entry changes the object it was opened on).
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            format!("/proc/self/fd/{raw}"),
            std::fs::Permissions::from_mode((st.st_mode & 0o7777) | 0o700),
        )
        .map_err(|error| {
            format!("cannot be read by its owner, and could not be opened up: {error}")
        })
    }

    #[cfg(not(target_os = "linux"))]
    fn opened_up(_: Option<&OwnedFd>, _: &OsStr, _: Identity) -> Result<(), String> {
        Err("cannot be read by its owner: kept".into())
    }

    #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
    pub(crate) fn identity_of(st: &libc::stat) -> Identity {
        Identity {
            device: st.st_dev as u64,
            file: u128::from(st.st_ino as u64),
        }
    }

    pub(crate) fn c(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a name with a NUL byte"))
    }

    pub(super) fn open_dir(at: Option<&OwnedFd>, name: &OsStr) -> io::Result<OwnedFd> {
        open_at(at, name, libc::O_RDONLY | libc::O_DIRECTORY)
    }

    /// `name` (in `at`, or a path) opened as itself, never through a link; one that `flags`
    /// makes is its owner's alone.
    pub(crate) fn open_at(
        at: Option<&OwnedFd>,
        name: &OsStr,
        flags: libc::c_int,
    ) -> io::Result<OwnedFd> {
        let name = c(name)?;
        // SAFETY: `openat` with a valid descriptor (or AT_FDCWD) and a NUL-terminated name.
        let raw = unsafe {
            libc::openat(
                at.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a descriptor `openat` just returned, owned from here.
        Ok(unsafe { OwnedFd::from_raw_fd(raw) })
    }

    pub(crate) fn stat(fd: &OwnedFd) -> io::Result<libc::stat> {
        // SAFETY: `fstat` on a valid descriptor into a zeroed struct it fills.
        unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            if libc::fstat(fd.as_raw_fd(), &mut st) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(st)
        }
    }

    pub(crate) fn stat_at(at: &OwnedFd, name: &OsStr) -> io::Result<libc::stat> {
        let name = c(name)?;
        // SAFETY: `fstatat` on a valid descriptor, a NUL-terminated name, a zeroed struct.
        unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            if libc::fstatat(
                at.as_raw_fd(),
                name.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            ) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(st)
        }
    }

    pub(crate) fn chmod(fd: &OwnedFd, mode: libc::mode_t) -> io::Result<()> {
        // SAFETY: `fchmod` on a valid descriptor.
        if unsafe { libc::fchmod(fd.as_raw_fd(), mode) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(crate) fn unlink_at(at: &OwnedFd, name: &OsStr, dir: bool) -> io::Result<()> {
        let name = c(name)?;
        let flags = if dir { libc::AT_REMOVEDIR } else { 0 };
        // SAFETY: `unlinkat` on a valid descriptor and a NUL-terminated name.
        if unsafe { libc::unlinkat(at.as_raw_fd(), name.as_ptr(), flags) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The names in the directory open as `dir` (not `.` or `..`).
    pub(crate) fn names(dir: &OwnedFd) -> io::Result<Vec<OsString>> {
        // SAFETY: a duplicate of a valid descriptor is handed to `fdopendir`, which owns it
        // from then on (`closedir` closes it); entries are read while the stream is open.
        unsafe {
            let dup = libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0);
            if dup < 0 {
                return Err(io::Error::last_os_error());
            }
            let stream = libc::fdopendir(dup);
            if stream.is_null() {
                let error = io::Error::last_os_error();
                libc::close(dup);
                return Err(error);
            }
            libc::rewinddir(stream);
            let mut names = Vec::new();
            let result = loop {
                #[cfg(target_os = "linux")]
                {
                    *libc::__errno_location() = 0;
                }
                let entry = libc::readdir(stream);
                if entry.is_null() {
                    #[cfg(target_os = "linux")]
                    if *libc::__errno_location() != 0 {
                        break Err(io::Error::last_os_error());
                    }
                    break Ok(());
                }
                let name = CStr::from_ptr((*entry).d_name.as_ptr()).to_bytes();
                if name != b"." && name != b".." {
                    names.push(OsString::from_vec(name.to_vec()));
                }
            };
            libc::closedir(stream);
            result.map(|()| names)
        }
    }
}

#[cfg(windows)]
mod windows_walk {
    use std::path::Path;

    use super::windows::{self, DIRECTORY, REPARSE_POINT};
    use super::{Cleanup, Identity, REPLACED};

    /// The root has been held since it was made (no one could rename or delete it); its
    /// handle shows it is still a directory and not a reparse point. What is in it is removed
    /// by the standard library's `remove_dir_all`, which opens the root as itself
    /// (`FILE_FLAG_OPEN_REPARSE_POINT`) and everything under it relative to its parent's
    /// handle with `OBJ_DONT_REPARSE`, removes a link or junction as itself, and deletes
    /// with POSIX semantics, ignoring a read-only attribute rather than changing it (std
    /// 1.100.1, `sys/fs/windows.rs`). The hold refuses that function's last step, the
    /// root's own deletion. Then the hold is let go, a handle that may delete is opened on
    /// the root, its identity checked, and the root deleted through that same handle: what
    /// is deleted is the directory checked.
    pub fn remove(root: &Path, held: std::fs::File, made: Identity, cleanup: &mut Cleanup) {
        match windows::information(&held) {
            Ok(info)
                if info.attributes & REPARSE_POINT == 0 && info.attributes & DIRECTORY != 0 => {}
            Ok(_) => {
                cleanup.keep(root, REPLACED);
                return;
            }
            Err(error) => {
                cleanup.keep(root, format!("could not be looked at: {error}"));
                return;
            }
        }
        // std stops at its first error (a file another program holds open for a moment,
        // say): a few tries, a moment apart. Only a listing that worked and found nothing
        // says the root is empty.
        let mut stopped = None;
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            stopped = std::fs::remove_dir_all(root).err();
            if stopped.is_none() || matches!(left_in(root), Ok(left) if left.is_empty()) {
                stopped = None;
                break;
            }
        }
        drop(held);
        if let Err(why) = windows::delete_if(root, made) {
            let said = match (stopped, left_in(root)) {
                (_, Ok(left)) if left.is_empty() => format!("could not be removed: {why}"),
                (Some(first), Ok(left)) => format!(
                    "could not be removed whole: the removal stopped at its first error \
                     ({first}; the system does not say which entry), and left in it: {}",
                    left.join(", ")
                ),
                (None, Ok(left)) => format!(
                    "could not be removed whole ({why}); left in it: {}",
                    left.join(", ")
                ),
                (_, Err(error)) => format!(
                    "could not be removed ({why}), and what is left in it could not be \
                     listed: {error}"
                ),
            };
            cleanup.keep(root, said);
        }
    }

    /// The names in `dir`, or why they could not be listed (which says nothing of whether
    /// it is empty). Only a listing: nothing is opened in it.
    fn left_in(dir: &Path) -> std::io::Result<Vec<String>> {
        std::fs::read_dir(dir)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect()
    }
}

#[cfg(windows)]
pub(crate) mod windows {
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use super::Identity;

    pub const DIRECTORY: u32 = 0x10;
    pub const REPARSE_POINT: u32 = 0x400;
    const FILE_LIST_DIRECTORY: u32 = 0x1;
    pub const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    pub const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    /// `BY_HANDLE_FILE_INFORMATION`.
    #[repr(C)]
    #[derive(Default)]
    struct ByHandle {
        attributes: u32,
        creation: [u32; 2],
        access: [u32; 2],
        write: [u32; 2],
        volume: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }

    /// `FILE_ID_INFO`.
    #[repr(C)]
    #[derive(Default)]
    struct FileIdInfo {
        volume: u64,
        id: [u8; 16],
    }
    /// `FileIdInfo` of `FILE_INFO_BY_HANDLE_CLASS`.
    const FILE_ID_INFO: i32 = 18;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut ByHandle) -> i32;
        fn GetFileInformationByHandleEx(
            file: *mut std::ffi::c_void,
            class: i32,
            info: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
    }

    /// What a file is, through the handle on it: the volume and the 128-bit file id
    /// (unique on ReFS too), or where the file system gives none, the 32-bit volume serial
    /// and 64-bit index of `information`.
    pub fn identity_of(file: &std::fs::File, info: &Information) -> Identity {
        let mut id = FileIdInfo::default();
        // SAFETY: a handle the caller holds open, and a struct of the size passed, which
        // the call fills.
        let got = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle().cast(),
                FILE_ID_INFO,
                (&raw mut id).cast(),
                std::mem::size_of::<FileIdInfo>() as u32,
            )
        };
        if got != 0 && id.id != [0; 16] {
            return Identity {
                device: id.volume,
                file: u128::from_le_bytes(id.id),
            };
        }
        info.identity()
    }

    /// `FILE_DISPOSITION_INFO_EX`, and `FILE_DISPOSITION_INFO`.
    #[repr(C)]
    struct DispositionEx {
        flags: u32,
    }
    #[repr(C)]
    struct Disposition {
        delete_file: u8,
    }
    const FILE_DISPOSITION_INFO_CLASS: i32 = 4;
    const FILE_DISPOSITION_INFO_EX_CLASS: i32 = 21;
    const FILE_DISPOSITION_FLAG_DELETE: u32 = 0x1;
    const FILE_DISPOSITION_FLAG_POSIX_SEMANTICS: u32 = 0x2;
    pub const DELETE: u32 = 0x0001_0000;

    /// `FILE_RENAME_INFO`, with room for the longest path. (For the older class the first byte
    /// of the flags is its `ReplaceIfExists`.)
    #[repr(C)]
    struct Rename {
        flags: u32,
        root: *mut std::ffi::c_void,
        length: u32,
        name: [u16; 1 << 15],
    }
    const FILE_RENAME_INFO_CLASS: i32 = 3;
    const FILE_RENAME_INFO_EX_CLASS: i32 = 22;
    const FILE_RENAME_FLAG_REPLACE_IF_EXISTS: u32 = 0x1;
    const FILE_RENAME_FLAG_POSIX_SEMANTICS: u32 = 0x2;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileInformationByHandle(
            file: *mut std::ffi::c_void,
            class: i32,
            info: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }

    fn set<T>(file: &std::fs::File, class: i32, info: &T) -> io::Result<()> {
        // SAFETY: a handle held open here, and a struct of the size passed.
        let done = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle().cast(),
                class,
                (&raw const *info).cast(),
                std::mem::size_of::<T>() as u32,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_INVALID_FUNCTION: no POSIX
    /// semantics on this file system; the ordinary form is asked for, through the same handle.
    fn is_unknown(error: &io::Error) -> bool {
        matches!(error.raw_os_error(), Some(87 | 50 | 1))
    }

    /// Deletes the open file or empty directory, whatever its name now is (POSIX semantics
    /// where the file system has them, else the ordinary disposition).
    pub fn delete(file: &std::fs::File) -> io::Result<()> {
        let ex = DispositionEx {
            flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
        };
        match set(file, FILE_DISPOSITION_INFO_EX_CLASS, &ex) {
            Err(error) if is_unknown(&error) => {
                let plain = Disposition { delete_file: 1 };
                set(file, FILE_DISPOSITION_INFO_CLASS, &plain)
            }
            done => done,
        }
    }

    /// Gives the open file the path `to` in one step, whatever its name now is. What is there is
    /// replaced if `over` says so, and otherwise in the way (`AlreadyExists`).
    pub fn rename(file: &std::fs::File, to: &Path, over: bool) -> io::Result<()> {
        let replace = u32::from(over) * FILE_RENAME_FLAG_REPLACE_IF_EXISTS;
        let posix = replace | FILE_RENAME_FLAG_POSIX_SEMANTICS;
        match rename_as(file, FILE_RENAME_INFO_EX_CLASS, posix, to) {
            Err(error) if is_unknown(&error) => {
                rename_as(file, FILE_RENAME_INFO_CLASS, replace, to)
            }
            done => done,
        }
    }

    fn rename_as(file: &std::fs::File, class: i32, flags: u32, to: &Path) -> io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        let path: Vec<u16> = to.as_os_str().encode_wide().collect();
        let mut info = Box::new(Rename {
            flags,
            root: std::ptr::null_mut(),
            length: std::mem::size_of_val(&path[..]) as u32,
            name: [0; 1 << 15],
        });
        let name = info.name.get_mut(..path.len());
        name.ok_or(io::ErrorKind::InvalidInput)?
            .copy_from_slice(&path);
        set(file, class, &*info)
    }

    /// Delete the directory at `path` if, through the handle that deletes it, it is still
    /// the one `want` identifies and not a reparse point: opened as itself with delete
    /// access, checked, and its deletion set on that handle (POSIX semantics where the file
    /// system has them, else the ordinary disposition). It must be empty.
    pub fn delete_if(path: &Path, want: Identity) -> Result<(), String> {
        let file = std::fs::OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(0x7)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|error| error.to_string())?;
        let info = information(&file).map_err(|error| error.to_string())?;
        if info.attributes & REPARSE_POINT != 0
            || info.attributes & DIRECTORY == 0
            || identity_of(&file, &info) != want
        {
            return Err(super::REPLACED.into());
        }
        delete(&file).map_err(|error| error.to_string())
    }

    /// A directory held so that no one can rename or delete it while the handle is open:
    /// list access (an attribute-only handle takes no part in sharing) and no delete
    /// sharing; a reparse point is opened as itself.
    pub fn hold(path: &Path) -> io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(0x1 | 0x2)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    pub struct Information {
        pub attributes: u32,
        pub volume: u32,
        pub index: u128,
        pub links: u32,
    }

    impl Information {
        pub fn identity(&self) -> Identity {
            Identity {
                device: u64::from(self.volume),
                file: self.index,
            }
        }
    }

    /// `path` itself opened to read its attributes: a reparse point is opened as itself,
    /// not followed; a directory can be opened. Every sharing mode is allowed, so others'
    /// use of it is not disturbed.
    pub fn open(path: &Path) -> io::Result<std::fs::File> {
        open_for(path, FILE_READ_ATTRIBUTES)
    }

    /// `open`, for the access asked for.
    pub fn open_for(path: &Path, access: u32) -> io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .access_mode(access)
            .share_mode(0x7)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }

    /// What `path` leads to, opened to read its attributes (a link or junction followed),
    /// with every sharing mode allowed.
    pub fn open_followed(path: &Path) -> io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(0x7)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }

    pub fn information(file: &std::fs::File) -> io::Result<Information> {
        let mut info = ByHandle::default();
        // SAFETY: a handle the caller holds open, and a struct of the layout the call fills.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Information {
            attributes: info.attributes,
            volume: info.volume,
            index: (u128::from(info.index_high) << 32) | u128::from(info.index_low),
            links: info.links,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The forms asked for where a file system has no POSIX semantics (this one has them,
        /// so they are asked for here).
        #[test]
        fn the_older_forms_rename_and_delete_too() {
            let scratch = super::super::OwnedDir::make("ws-owned-older-").unwrap();
            let at = |name: &str| scratch.path().join(name);
            std::fs::write(at("there"), "there").unwrap();
            let file = std::fs::OpenOptions::new()
                .access_mode(DELETE)
                .create_new(true)
                .write(true)
                .open(at("new"))
                .unwrap();
            let rename = |flags, to: &Path| rename_as(&file, FILE_RENAME_INFO_CLASS, flags, to);
            let error = rename(0, &at("there")).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(at("there")).unwrap(), b"there");
            let error = rename(0, &at(&"x".repeat(1 << 15))).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            rename(0, &at("free")).unwrap();
            rename(FILE_RENAME_FLAG_REPLACE_IF_EXISTS, &at("there")).unwrap();
            assert_eq!(std::fs::read(at("there")).unwrap(), b"");
            assert!(!at("new").exists() && !at("free").exists());
            let plain = Disposition { delete_file: 1 };
            set(&file, FILE_DISPOSITION_INFO_CLASS, &plain).unwrap();
            drop(file);
            assert!(!at("there").exists());
            assert!(scratch.remove().complete());
        }

        #[test]
        fn the_information_structs_are_the_sizes_the_system_expects() {
            assert_eq!(std::mem::size_of::<super::ByHandle>(), 52);
            assert_eq!(std::mem::size_of::<super::FileIdInfo>(), 24);
            // (64-bit Windows: the directory's handle is aligned to 8.)
            assert_eq!(std::mem::offset_of!(super::Rename, length), 16);
            assert_eq!(std::mem::offset_of!(super::Rename, name), 20);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_is_removed_and_only_the_tree() {
        let owned = OwnedDir::make("ws-owned-test-tree-").unwrap();
        let root = owned.path().to_path_buf();
        assert!(
            root.starts_with(std::env::temp_dir().canonicalize().unwrap_or_default())
                || root.is_absolute()
        );
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/f"), "x").unwrap();
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!root.exists());
    }

    /// The root moved away and another directory put at its path: the directory made is
    /// emptied through its held descriptor, wherever it is; the one at the path is not
    /// touched, and that is said.
    #[cfg(unix)]
    #[test]
    fn a_root_moved_and_replaced_is_emptied_where_it_is_and_the_replacement_left() {
        let owned = OwnedDir::make("ws-owned-test-replaced-").unwrap();
        let root = owned.path().to_path_buf();
        std::fs::write(root.join("restored"), "x").unwrap();
        let aside = root.with_extension("aside");
        std::fs::rename(&root, &aside).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("somebody else's"), "x").unwrap();
        let cleanup = owned.remove();
        assert_eq!(cleanup.kept.len(), 1, "{cleanup:?}");
        assert_eq!(cleanup.kept[0].1, NOT_AT_ITS_PATH);
        assert!(
            root.join("somebody else's").exists(),
            "a replacement was emptied"
        );
        assert!(
            !aside.join("restored").exists(),
            "the directory made was not emptied"
        );
        std::fs::remove_file(root.join("somebody else's")).unwrap();
        std::fs::remove_dir(&root).unwrap();
        std::fs::remove_dir(&aside).unwrap();
    }

    /// What could not be removed from a root that has moved is not named under the path it
    /// was made at (which may now lead elsewhere): it is said once, of that path, with how
    /// many entries there were. Entries kept before are left as they were. (A regular user
    /// cannot make an entry its owner cannot remove, so this is the step itself.)
    #[test]
    fn what_a_moved_root_kept_is_said_of_its_path_once() {
        let root = Path::new("/scratch/ws-owned-test-moved");
        let mut cleanup = Cleanup::default();
        cleanup.keep(Path::new("/scratch/earlier"), "an earlier one");
        cleanup.keep(&root.join("a"), "could not be removed: x");
        cleanup.keep(&root.join("b/c"), "is on another file system: not entered");
        moved_with_some_kept(root, 1, &mut cleanup);
        assert_eq!(cleanup.kept.len(), 2, "{cleanup:?}");
        assert_eq!(cleanup.kept[0].0, Path::new("/scratch/earlier"));
        assert_eq!(cleanup.kept[1].0, root);
        assert!(
            cleanup.kept[1]
                .1
                .starts_with("is no longer the directory made for this run")
                && cleanup.kept[1]
                    .1
                    .contains("2 entries in the directory made could not be removed"),
            "{cleanup:?}"
        );
        let mut one = Cleanup::default();
        one.keep(&root.join("a"), "could not be removed: x");
        moved_with_some_kept(root, 0, &mut one);
        assert!(one.kept[0].1.contains("1 entry in"), "{one:?}");
        // What was said of the directory made itself keeps its reason.
        let mut itself = Cleanup::default();
        itself.keep(root, "could not be listed: denied");
        moved_with_some_kept(root, 0, &mut itself);
        assert_eq!(itself.kept.len(), 1, "{itself:?}");
        assert!(
            itself.kept[0]
                .1
                .starts_with("is no longer the directory made")
                && itself.kept[0]
                    .1
                    .contains("the directory made could not be listed: denied"),
            "{itself:?}"
        );
    }

    /// The root removed and made again at its path: the new one is another directory (the
    /// held descriptor keeps the old inode from being given to it), and is left whole.
    #[cfg(unix)]
    #[test]
    fn a_root_removed_and_made_again_is_never_taken_for_itself() {
        let owned = OwnedDir::make("ws-owned-test-remade-").unwrap();
        let root = owned.path().to_path_buf();
        std::fs::remove_dir(&root).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("kept"), "x").unwrap();
        assert_ne!(
            identity(&root).unwrap(),
            owned.held.identity,
            "the inode was given again"
        );
        let cleanup = owned.remove();
        assert_eq!(cleanup.kept.len(), 1, "{cleanup:?}");
        assert_eq!(cleanup.kept[0].1, NOT_AT_ITS_PATH);
        assert!(
            root.join("kept").exists(),
            "a directory made again was emptied"
        );
        std::fs::remove_file(root.join("kept")).unwrap();
        std::fs::remove_dir(&root).unwrap();
    }

    /// The root replaced by a link to a directory elsewhere: nothing there is touched.
    #[cfg(unix)]
    #[test]
    fn a_root_that_became_a_link_is_not_followed() {
        let outside_dir = OwnedDir::make("ws-owned-test-link-root-outside-").unwrap();
        let outside = outside_dir.path().to_path_buf();
        std::fs::write(outside.join("kept"), "x").unwrap();
        let owned = OwnedDir::make("ws-owned-test-link-root-").unwrap();
        let root = owned.path().to_path_buf();
        let aside = root.with_extension("aside");
        std::fs::rename(&root, &aside).unwrap();
        std::os::unix::fs::symlink(&outside, &root).unwrap();
        let cleanup = owned.remove();
        assert_eq!(cleanup.kept.len(), 1, "{cleanup:?}");
        assert!(outside.join("kept").exists());
        std::fs::remove_file(&root).unwrap();
        std::fs::remove_dir(&aside).unwrap();
        std::fs::remove_file(outside.join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// The held descriptor is not given to a program this process starts.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_held_descriptor_is_not_inherited() {
        let owned = OwnedDir::make("ws-owned-test-inherit-").unwrap();
        let root = owned.path().to_path_buf();
        let listed = std::process::Command::new("/bin/ls")
            .args(["-l", "/proc/self/fd"])
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout);
        assert!(!listed.contains(root.to_str().unwrap()), "{listed}");
        assert!(owned.remove().complete());
    }

    /// A read-only tree with a hard link to a read-only file outside it: the tree goes,
    /// the file outside keeps its contents and its mode.
    #[cfg(unix)]
    #[test]
    fn a_hard_link_out_of_the_tree_changes_nothing_outside() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let outside_dir = OwnedDir::make("ws-owned-test-hard-link-outside-").unwrap();
        let outside = outside_dir.path().join("outside");
        std::fs::write(&outside, "outside\n").unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o444)).unwrap();
        let owned = OwnedDir::make("ws-owned-test-hard-link-").unwrap();
        let root = owned.path().to_path_buf();
        let inner = root.join("ro");
        std::fs::create_dir(&inner).unwrap();
        std::fs::hard_link(&outside, inner.join("link")).unwrap();
        std::fs::write(inner.join("file"), "x").unwrap();
        std::fs::set_permissions(inner.join("file"), std::fs::Permissions::from_mode(0o444))
            .unwrap();
        std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o555)).unwrap();
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!root.exists());
        let meta = std::fs::metadata(&outside).unwrap();
        assert_eq!(meta.permissions().mode() & 0o7777, 0o444);
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside\n");
        assert_eq!(meta.nlink(), 1);
        std::fs::remove_file(&outside).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Directories without read, write or search for their owner are opened up (each its
    /// own mode) and removed; the root too, through its held descriptor.
    #[cfg(target_os = "linux")]
    #[test]
    fn directories_closed_to_their_owner_are_opened_up_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let owned = OwnedDir::make("ws-owned-test-closed-").unwrap();
        let root = owned.path().to_path_buf();
        for (name, mode) in [("none", 0o000), ("x", 0o100), ("r", 0o400), ("wx", 0o300)] {
            let dir = root.join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("f"), "x").unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o000)).unwrap();
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!root.exists());
    }

    /// A link in the tree is removed as a link: what it leads to stays.
    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        use std::os::unix::fs::PermissionsExt;
        let outside_dir = OwnedDir::make("ws-owned-test-link-outside-").unwrap();
        let outside = outside_dir.path().to_path_buf();
        std::fs::write(outside.join("kept"), "x").unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o500)).unwrap();
        let owned = OwnedDir::make("ws-owned-test-link-").unwrap();
        std::os::unix::fs::symlink(&outside, owned.path().join("away")).unwrap();
        assert!(owned.remove().complete());
        assert!(outside.join("kept").exists());
        let mode = std::fs::metadata(&outside).unwrap().permissions().mode();
        assert_eq!(
            mode & 0o7777,
            0o500,
            "the directory a link led to was changed"
        );
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_file(outside.join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// A link further down the tree is removed as a link too.
    #[cfg(unix)]
    #[test]
    fn a_link_deeper_in_the_tree_is_never_followed() {
        let outside_dir = OwnedDir::make("ws-owned-test-deep-outside-").unwrap();
        let outside = outside_dir.path().to_path_buf();
        std::fs::write(outside.join("kept"), "x").unwrap();
        let owned = OwnedDir::make("ws-owned-test-deep-").unwrap();
        let root = owned.path().to_path_buf();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("a/b/away")).unwrap();
        std::os::unix::fs::symlink(outside.join("kept"), root.join("a/file-away")).unwrap();
        assert!(owned.remove().complete());
        assert!(!root.exists());
        assert_eq!(std::fs::read_to_string(outside.join("kept")).unwrap(), "x");
        std::fs::remove_file(outside.join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// A relative temporary directory is made absolute (a tool started from elsewhere must
    /// be given the same place); and two names are never the same guess.
    #[test]
    fn the_base_is_absolute_and_names_are_not_foreseeable() {
        let base = absolute(PathBuf::from("relative-tmp")).unwrap();
        assert!(base.is_absolute(), "{}", base.display());
        assert!(base.ends_with("relative-tmp"));
        assert_ne!(random(), random());
        let owned = OwnedDir::make("ws-owned-test-name-").unwrap();
        let name = owned
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let tail = name.strip_prefix("ws-owned-test-name-").unwrap();
        let (pid, number) = tail.split_once('-').unwrap();
        assert_eq!(pid, std::process::id().to_string());
        assert!(number.bytes().all(|b| b.is_ascii_digit()), "{name}");
        assert!(owned.remove().complete());
    }

    /// Windows: read-only files are removed without their attribute being changed, a hard
    /// link to a read-only file outside the tree among them: the tree goes, the file outside
    /// keeps its contents and stays read-only, with one link again.
    #[cfg(windows)]
    #[test]
    fn a_read_only_hard_link_is_unlinked_and_the_file_outside_is_unchanged() {
        let outside_dir = OwnedDir::make("ws-owned-test-windows-hard-link-outside-").unwrap();
        let outside = outside_dir.path().join("outside");
        std::fs::write(&outside, "outside\n").unwrap();
        let mut ro = std::fs::metadata(&outside).unwrap().permissions();
        ro.set_readonly(true);
        std::fs::set_permissions(&outside, ro.clone()).unwrap();
        let owned = OwnedDir::make("ws-owned-test-windows-hard-link-").unwrap();
        let root = owned.path().to_path_buf();
        std::fs::create_dir(root.join("deeper")).unwrap();
        std::fs::hard_link(&outside, root.join("link")).unwrap();
        std::fs::hard_link(&outside, root.join("deeper").join("link")).unwrap();
        std::fs::write(root.join("file"), "x").unwrap();
        std::fs::set_permissions(root.join("file"), ro).unwrap();
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!root.exists());
        assert!(
            std::fs::metadata(&outside)
                .unwrap()
                .permissions()
                .readonly()
        );
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside\n");
        let file = windows::open(&outside).unwrap();
        assert_eq!(windows::information(&file).unwrap().links, 1);
        drop(file);
        // The test's own: undo what it made.
        let mut rw = std::fs::metadata(&outside).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        rw.set_readonly(false);
        std::fs::set_permissions(&outside, rw).unwrap();
        std::fs::remove_file(&outside).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Windows: a junction in the tree, at the top and deeper, is removed as itself; what it
    /// leads to is untouched.
    #[cfg(windows)]
    #[test]
    fn a_junction_in_the_tree_is_removed_as_itself() {
        let outside_dir = OwnedDir::make("ws-owned-test-junction-outside-").unwrap();
        let outside = outside_dir.path().to_path_buf();
        std::fs::write(outside.join("kept"), "x").unwrap();
        let owned = OwnedDir::make("ws-owned-test-junction-").unwrap();
        let root = owned.path().to_path_buf();
        std::fs::create_dir_all(root.join("a")).unwrap();
        for link in [root.join("away"), root.join("a").join("away")] {
            let made = std::process::Command::new("cmd")
                .arg("/c")
                .arg("mklink")
                .arg("/J")
                .arg(&link)
                .arg(&outside)
                .output()
                .expect("cmd starts");
            assert!(made.status.success(), "the junction: {made:?}");
        }
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!root.exists());
        assert_eq!(std::fs::read_to_string(outside.join("kept")).unwrap(), "x");
        std::fs::remove_file(outside.join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Windows: from its making until its removal, the root cannot be renamed or deleted
    /// (so nothing can be put in its place), and once removed it is gone.
    #[cfg(windows)]
    #[test]
    fn the_root_is_held_from_its_making_to_its_removal() {
        let owned = OwnedDir::make("ws-owned-test-held-").unwrap();
        let root = owned.path().to_path_buf();
        let moved = root.with_extension("moved");
        assert!(
            std::fs::rename(&root, &moved).is_err(),
            "a held root was renamed"
        );
        assert!(
            std::fs::remove_dir(&root).is_err(),
            "a held root was removed"
        );
        assert!(owned.remove().complete());
        assert!(!root.exists() && !moved.exists());
    }

    /// Windows: the final deletion goes through a handle whose identity was checked: another
    /// directory at the path is refused, not deleted.
    #[cfg(windows)]
    #[test]
    fn the_final_deletion_refuses_another_directory() {
        let scratch = OwnedDir::make("ws-owned-test-delete-").unwrap();
        let one = scratch.path().join("one");
        let other = scratch.path().join("other");
        std::fs::create_dir(&one).unwrap();
        std::fs::create_dir(&other).unwrap();
        let want = identity(&one).unwrap();
        assert_eq!(windows::delete_if(&other, want), Err(REPLACED.to_string()));
        assert!(other.exists());
        windows::delete_if(&one, want).unwrap();
        assert!(!one.exists());
        std::fs::remove_dir(&other).unwrap();
        assert!(scratch.remove().complete());
    }
}
