//! A directory this invocation made for itself, and its removal once the tool that used it
//! has ended (`backup verify`'s restore drill, `debug check`'s trace): the owner's decision
//! O.3 (stage 2.6a).
//!
//! **What is owned.** The directory is made exclusively (never one that was there),
//! private (0700 on Unix), under the system's temporary directory made absolute (a
//! relative `TMPDIR` is taken from the current directory, as Python's `tempfile` takes it:
//! a tool started elsewhere must be given the same place), with a name no other user can
//! foresee (the pid and a random number), and its identity is taken when it is made
//! (device and inode on Unix; on Windows the volume and the 128-bit file id, or the 64-bit
//! file index where the file system has no 128-bit one). Nothing else is ever removed:
//! never an older directory because of its name.
//!
//! **Removal**, only after the tool has definitely ended:
//! - The root is opened again and its identity compared with the one taken when it was
//!   made. If it was replaced by another directory (or is now a link), nothing is removed
//!   and that is said.
//! - Unix: the tree is walked through directory descriptors: every directory is opened
//!   with `O_NOFOLLOW | O_DIRECTORY` from its parent's descriptor and its identity compared
//!   with what its parent listed, so nothing is reached through a link, whatever is
//!   swapped in by name. A directory on another file system is not entered. A directory
//!   of the tree is given read, write and search for its owner (through its own
//!   descriptor) only where it lacks them, which removing what is in it needs; a directory
//!   its owner cannot even read is opened as a path (Linux, `O_PATH`) and changed through
//!   that descriptor, or kept where that is not available. Every other entry (a file, a
//!   link, a hard link to a file outside the tree) is unlinked by name from its parent's
//!   descriptor, its permissions never changed: a file outside the tree that shares it
//!   keeps its contents and its mode.
//! - Windows: every directory is held open while it is walked, with a handle that lets no
//!   one rename or delete it (no delete sharing), after that handle has shown it to be a
//!   directory and not a reparse point; so the path walked is the directory checked, and
//!   no junction can be put in its place meanwhile. Links, junctions and other reparse
//!   points are removed as themselves, never followed or entered. A read-only attribute is
//!   cleared only where removing needs it, through a handle opened on the entry itself
//!   (never through a reparse point) whose link count has just been read as one; a file
//!   with more links keeps its attribute and is kept (that attribute is the file's outside
//!   the tree too).
//! - Whatever cannot be removed is kept, with every directory above it, and said.
//!
//! **Limits.** This is not a sandbox. The root's path is looked up by name: to open it,
//! and (Unix) to look at it again and remove it once it is empty, so an empty directory put
//! there in that moment by another process of the same user would be removed instead.
//! "Replaced" is judged by identity: a root deleted and made again can be given its old
//! inode (XFS and ext4 reuse freed ones), and is then taken for itself. A mount of the same
//! file system inside the tree (a bind mount, which needs privileges) has the tree's device
//! and is entered. On Windows a directory is removed by name once its handle is let go
//! (a directory removes only when empty, and a junction put there is removed as itself),
//! and so is each file. A `ws` that is killed, or a host that stops, removes nothing.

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
        let file = windows::open(path, false)?;
        let info = windows::information(&file)?;
        Ok(windows::identity_of(&file, &info))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::other("no file identity on this system"))
    }
}

/// A directory made by this invocation, with its identity when made.
#[derive(Debug)]
pub struct OwnedDir {
    path: PathBuf,
    identity: Identity,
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
        let base = absolute(std::env::temp_dir())?;
        for _ in 0..1000u32 {
            let path = base.join(format!("{prefix}{}-{}", std::process::id(), random()));
            match super::fs::make_private(&path) {
                Ok(()) => {
                    let identity = identity(&path)?;
                    return Ok(OwnedDir { path, identity });
                }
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
    /// removed is in the answer.
    pub fn remove(&self) -> Cleanup {
        let mut cleanup = Cleanup::default();
        #[cfg(unix)]
        unix_walk::remove(&self.path, self.identity, &mut cleanup);
        #[cfg(windows)]
        windows_walk::remove(&self.path, self.identity, &mut cleanup);
        #[cfg(not(any(unix, windows)))]
        cleanup.keep(&self.path, "no removal on this system");
        cleanup
    }
}

/// `dir` absolute: a relative one is taken from the current directory (nothing is looked
/// up or followed).
fn absolute(dir: PathBuf) -> io::Result<PathBuf> {
    std::path::absolute(dir)
}

/// A number another user cannot foresee: from the keys the standard library draws from the
/// system's random source for each thread's hash maps.
fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

const REPLACED: &str =
    "was replaced since it was made (or is now a link): nothing in it was removed";

#[cfg(unix)]
mod unix_walk {
    use std::ffi::{CStr, CString, OsStr, OsString};
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    use super::{Cleanup, Identity, REPLACED};

    pub fn remove(root: &Path, made: Identity, cleanup: &mut Cleanup) {
        let fd = match open_checked(None, root.as_os_str(), made) {
            Ok(fd) => fd,
            Err(why) => {
                cleanup.keep(root, why);
                return;
            }
        };
        let before = cleanup.kept.len();
        empty(&fd, root, made.device, cleanup);
        drop(fd);
        if cleanup.kept.len() != before {
            return;
        }
        // Looked at once more by name, then removed (an empty directory only).
        match super::identity(root) {
            Ok(now) if now == made => {
                if let Err(error) = std::fs::remove_dir(root) {
                    cleanup.keep(root, format!("could not be removed: {error}"));
                }
            }
            Ok(_) => cleanup.keep(root, REPLACED),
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
    fn identity_of(st: &libc::stat) -> Identity {
        Identity {
            device: st.st_dev as u64,
            file: u128::from(st.st_ino as u64),
        }
    }

    fn c(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a name with a NUL byte"))
    }

    fn open_dir(at: Option<&OwnedFd>, name: &OsStr) -> io::Result<OwnedFd> {
        let name = c(name)?;
        // SAFETY: `openat` with a valid descriptor (or AT_FDCWD) and a NUL-terminated name.
        let raw = unsafe {
            libc::openat(
                at.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a descriptor `openat` just returned, owned from here.
        Ok(unsafe { OwnedFd::from_raw_fd(raw) })
    }

    fn stat(fd: &OwnedFd) -> io::Result<libc::stat> {
        // SAFETY: `fstat` on a valid descriptor into a zeroed struct it fills.
        unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            if libc::fstat(fd.as_raw_fd(), &mut st) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(st)
        }
    }

    fn stat_at(at: &OwnedFd, name: &OsStr) -> io::Result<libc::stat> {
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

    fn chmod(fd: &OwnedFd, mode: libc::mode_t) -> io::Result<()> {
        // SAFETY: `fchmod` on a valid descriptor.
        if unsafe { libc::fchmod(fd.as_raw_fd(), mode) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn unlink_at(at: &OwnedFd, name: &OsStr, dir: bool) -> io::Result<()> {
        let name = c(name)?;
        let flags = if dir { libc::AT_REMOVEDIR } else { 0 };
        // SAFETY: `unlinkat` on a valid descriptor and a NUL-terminated name.
        if unsafe { libc::unlinkat(at.as_raw_fd(), name.as_ptr(), flags) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The names in the directory open as `dir` (not `.` or `..`).
    fn names(dir: &OwnedFd) -> io::Result<Vec<OsString>> {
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

    pub fn remove(root: &Path, made: Identity, cleanup: &mut Cleanup) {
        let held = match held(root, Some(made)) {
            Ok(held) => held,
            Err(why) => {
                cleanup.keep(root, why);
                return;
            }
        };
        let before = cleanup.kept.len();
        empty(root, cleanup);
        drop(held);
        if cleanup.kept.len() == before {
            remove_dir(root, cleanup);
        }
    }

    /// `dir` held open so that no one can rename or delete it while it is walked, once
    /// that handle has shown it to be a directory, not a reparse point, and (when given)
    /// the one identified.
    fn held(dir: &Path, want: Option<Identity>) -> Result<std::fs::File, String> {
        let file = windows::hold(dir).map_err(|error| format!("could not be held: {error}"))?;
        let info = windows::information(&file)
            .map_err(|error| format!("could not be looked at: {error}"))?;
        if info.attributes & REPARSE_POINT != 0 || info.attributes & DIRECTORY == 0 {
            return Err(REPLACED.into());
        }
        if want.is_some_and(|want| windows::identity_of(&file, &info) != want) {
            return Err(REPLACED.into());
        }
        Ok(file)
    }

    /// Remove what is in `dir`, which the caller holds.
    fn empty(dir: &Path, cleanup: &mut Cleanup) {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) => {
                cleanup.keep(dir, format!("could not be listed: {error}"));
                return;
            }
        };
        for entry in entries {
            let path = match entry {
                Ok(entry) => entry.path(),
                Err(error) => {
                    cleanup.keep(dir, format!("could not be listed whole: {error}"));
                    continue;
                }
            };
            let looked = windows::open(&path, false).and_then(|file| {
                let info = windows::information(&file)?;
                Ok((windows::identity_of(&file, &info), info))
            });
            let (identity, info) = match looked {
                Ok(looked) => looked,
                Err(error) => {
                    cleanup.keep(&path, format!("could not be looked at: {error}"));
                    continue;
                }
            };
            let is_dir = info.attributes & DIRECTORY != 0;
            if info.attributes & REPARSE_POINT != 0 {
                // A link, junction or other reparse point: itself goes, never what it leads
                // to, and it is never entered.
                let removed = if is_dir {
                    std::fs::remove_dir(&path)
                } else {
                    std::fs::remove_file(&path)
                };
                if let Err(error) = removed {
                    cleanup.keep(&path, format!("a link that could not be removed: {error}"));
                }
            } else if is_dir {
                // Entered only through a handle that holds it, and shows it is still the
                // directory looked at.
                let held = match held(&path, Some(identity)) {
                    Ok(held) => held,
                    Err(why) => {
                        cleanup.keep(&path, why);
                        continue;
                    }
                };
                let before = cleanup.kept.len();
                empty(&path, cleanup);
                drop(held);
                if cleanup.kept.len() == before {
                    remove_dir(&path, cleanup);
                }
            } else {
                if info.attributes & windows::READONLY != 0 && !writable(&path, cleanup) {
                    continue;
                }
                if let Err(error) = std::fs::remove_file(&path) {
                    cleanup.keep(&path, format!("could not be removed: {error}"));
                }
            }
        }
    }

    fn remove_dir(path: &Path, cleanup: &mut Cleanup) {
        // A read-only directory cannot be removed; a directory has one name, so clearing
        // its attribute changes nothing elsewhere.
        if let Ok(info) = windows::open(path, false).and_then(|f| windows::information(&f))
            && info.attributes & windows::READONLY != 0
            && !writable(path, cleanup)
        {
            return;
        }
        if let Err(error) = std::fs::remove_dir(path) {
            cleanup.keep(path, format!("could not be removed: {error}"));
        }
    }

    /// Clear the read-only attribute of `path` itself, through a handle on it, only when
    /// that handle shows one link and no reparse point.
    fn writable(path: &Path, cleanup: &mut Cleanup) -> bool {
        let file = match windows::open(path, true) {
            Ok(file) => file,
            Err(error) => {
                cleanup.keep(
                    path,
                    format!("read-only, and could not be opened to change that: {error}"),
                );
                return false;
            }
        };
        let info = match windows::information(&file) {
            Ok(info) => info,
            Err(error) => {
                cleanup.keep(
                    path,
                    format!("read-only, and could not be looked at: {error}"),
                );
                return false;
            }
        };
        if info.attributes & REPARSE_POINT != 0 {
            cleanup.keep(path, "changed while being removed: kept");
            return false;
        }
        if info.links != 1 {
            cleanup.keep(
                path,
                format!(
                    "read-only, with {} links: that attribute is the file's outside this \
                     directory too, and is not changed",
                    info.links
                ),
            );
            return false;
        }
        let mut permissions = match file.metadata() {
            Ok(meta) => meta.permissions(),
            Err(error) => {
                cleanup.keep(
                    path,
                    format!("read-only, and could not be looked at: {error}"),
                );
                return false;
            }
        };
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        if let Err(error) = file.set_permissions(permissions) {
            cleanup.keep(
                path,
                format!("read-only, and that could not be undone: {error}"),
            );
            return false;
        }
        true
    }
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use super::Identity;

    pub const READONLY: u32 = 0x1;
    pub const DIRECTORY: u32 = 0x10;
    pub const REPARSE_POINT: u32 = 0x400;
    const FILE_LIST_DIRECTORY: u32 = 0x1;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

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

    /// `path` itself opened to read (and with `write`, to change) its attributes: a reparse
    /// point is opened as itself, not followed; a directory can be opened. Every sharing
    /// mode is allowed, so others' use of it is not disturbed.
    pub fn open(path: &Path, write: bool) -> io::Result<std::fs::File> {
        let access = if write {
            FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES
        } else {
            FILE_READ_ATTRIBUTES
        };
        std::fs::OpenOptions::new()
            .access_mode(access)
            .share_mode(0x7)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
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
        #[test]
        fn the_information_structs_are_the_sizes_the_system_expects() {
            assert_eq!(std::mem::size_of::<super::ByHandle>(), 52);
            assert_eq!(std::mem::size_of::<super::FileIdInfo>(), 24);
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
        assert!(root.starts_with(std::env::temp_dir()));
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/f"), "x").unwrap();
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!root.exists());
    }

    #[test]
    fn a_replaced_root_is_left_whole() {
        let owned = OwnedDir::make("ws-owned-test-replaced-").unwrap();
        let root = owned.path().to_path_buf();
        // The original is moved aside, not removed, so the replacement cannot be given its
        // identity again (a file system reuses a freed inode).
        let aside = root.with_extension("aside");
        std::fs::rename(&root, &aside).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("kept"), "x").unwrap();
        let cleanup = owned.remove();
        assert_eq!(cleanup.kept.len(), 1, "{cleanup:?}");
        assert_eq!(cleanup.kept[0].1, REPLACED);
        assert!(root.join("kept").exists(), "a replaced root was emptied");
        std::fs::remove_file(root.join("kept")).unwrap();
        std::fs::remove_dir(&root).unwrap();
        std::fs::remove_dir(&aside).unwrap();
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
        let inner = owned.path().join("ro");
        std::fs::create_dir(&inner).unwrap();
        std::fs::hard_link(&outside, inner.join("link")).unwrap();
        std::fs::write(inner.join("file"), "x").unwrap();
        std::fs::set_permissions(inner.join("file"), std::fs::Permissions::from_mode(0o444))
            .unwrap();
        std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o555)).unwrap();
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!owned.path().exists());
        let meta = std::fs::metadata(&outside).unwrap();
        assert_eq!(meta.permissions().mode() & 0o7777, 0o444);
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside\n");
        assert_eq!(meta.nlink(), 1);
        std::fs::remove_file(&outside).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Directories without read, write or search for their owner are opened up (each its
    /// own mode) and removed.
    #[cfg(target_os = "linux")]
    #[test]
    fn directories_closed_to_their_owner_are_opened_up_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let owned = OwnedDir::make("ws-owned-test-closed-").unwrap();
        for (name, mode) in [("none", 0o000), ("x", 0o100), ("r", 0o400), ("wx", 0o300)] {
            let dir = owned.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("f"), "x").unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!owned.path().exists());
    }

    /// A link in the tree is removed as a link: what it leads to stays.
    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        use std::os::unix::fs::PermissionsExt;
        let outside_dir = OwnedDir::make("ws-owned-test-link-outside-").unwrap();
        std::fs::write(outside_dir.path().join("kept"), "x").unwrap();
        std::fs::set_permissions(outside_dir.path(), std::fs::Permissions::from_mode(0o500))
            .unwrap();
        let owned = OwnedDir::make("ws-owned-test-link-").unwrap();
        std::os::unix::fs::symlink(outside_dir.path(), owned.path().join("away")).unwrap();
        assert!(owned.remove().complete());
        assert!(outside_dir.path().join("kept").exists());
        let mode = std::fs::metadata(outside_dir.path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o7777,
            0o500,
            "the directory a link led to was changed"
        );
        std::fs::set_permissions(outside_dir.path(), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        std::fs::remove_file(outside_dir.path().join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// A root that became a link (to a directory elsewhere) is not entered.
    #[cfg(unix)]
    #[test]
    fn a_root_that_became_a_link_is_not_followed() {
        let outside_dir = OwnedDir::make("ws-owned-test-link-root-outside-").unwrap();
        std::fs::write(outside_dir.path().join("kept"), "x").unwrap();
        let owned = OwnedDir::make("ws-owned-test-link-root-").unwrap();
        std::fs::remove_dir(owned.path()).unwrap();
        std::os::unix::fs::symlink(outside_dir.path(), owned.path()).unwrap();
        let cleanup = owned.remove();
        assert_eq!(cleanup.kept.len(), 1, "{cleanup:?}");
        assert!(outside_dir.path().join("kept").exists());
        std::fs::remove_file(owned.path()).unwrap();
        std::fs::remove_file(outside_dir.path().join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Windows: a read-only file with one link is removed; one whose attribute is shared
    /// with a file outside (a hard link) is kept, said, and the file outside is unchanged.
    #[cfg(windows)]
    #[test]
    fn a_read_only_hard_link_is_kept_and_the_file_outside_is_unchanged() {
        let outside_dir = OwnedDir::make("ws-owned-test-windows-hard-link-outside-").unwrap();
        let outside = outside_dir.path().join("outside");
        std::fs::write(&outside, "outside\n").unwrap();
        let mut ro = std::fs::metadata(&outside).unwrap().permissions();
        ro.set_readonly(true);
        std::fs::set_permissions(&outside, ro.clone()).unwrap();
        let owned = OwnedDir::make("ws-owned-test-windows-hard-link-").unwrap();
        std::fs::hard_link(&outside, owned.path().join("link")).unwrap();
        std::fs::write(owned.path().join("file"), "x").unwrap();
        std::fs::set_permissions(owned.path().join("file"), ro).unwrap();
        let cleanup = owned.remove();
        assert_eq!(cleanup.kept.len(), 1, "{cleanup:?}");
        assert!(cleanup.kept[0].0.ends_with("link"));
        assert!(!owned.path().join("file").exists());
        assert!(
            std::fs::metadata(&outside)
                .unwrap()
                .permissions()
                .readonly()
        );
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside\n");
        // The test's own: undo what it made.
        for path in [owned.path().join("link"), outside.clone()] {
            let mut rw = std::fs::metadata(&path).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            rw.set_readonly(false);
            let _ = std::fs::set_permissions(&path, rw);
        }
        let _ = std::fs::remove_file(owned.path().join("link"));
        let _ = std::fs::remove_dir(owned.path());
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir(outside_dir.path());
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

    /// A link further down the tree is removed as a link too.
    #[cfg(unix)]
    #[test]
    fn a_link_deeper_in_the_tree_is_never_followed() {
        let outside_dir = OwnedDir::make("ws-owned-test-deep-outside-").unwrap();
        std::fs::write(outside_dir.path().join("kept"), "x").unwrap();
        let owned = OwnedDir::make("ws-owned-test-deep-").unwrap();
        std::fs::create_dir_all(owned.path().join("a/b")).unwrap();
        std::os::unix::fs::symlink(outside_dir.path(), owned.path().join("a/b/away")).unwrap();
        std::os::unix::fs::symlink(
            outside_dir.path().join("kept"),
            owned.path().join("a/file-away"),
        )
        .unwrap();
        assert!(owned.remove().complete());
        assert!(!owned.path().exists());
        assert_eq!(
            std::fs::read_to_string(outside_dir.path().join("kept")).unwrap(),
            "x"
        );
        std::fs::remove_file(outside_dir.path().join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Windows: a junction in the tree, at the top and deeper, is removed as itself; what it
    /// leads to is untouched.
    #[cfg(windows)]
    #[test]
    fn a_junction_in_the_tree_is_removed_as_itself() {
        let outside_dir = OwnedDir::make("ws-owned-test-junction-outside-").unwrap();
        std::fs::write(outside_dir.path().join("kept"), "x").unwrap();
        let owned = OwnedDir::make("ws-owned-test-junction-").unwrap();
        std::fs::create_dir_all(owned.path().join("a")).unwrap();
        for link in [
            owned.path().join("away"),
            owned.path().join("a").join("away"),
        ] {
            let made = std::process::Command::new("cmd")
                .arg("/c")
                .arg("mklink")
                .arg("/J")
                .arg(&link)
                .arg(outside_dir.path())
                .output()
                .expect("cmd starts");
            assert!(made.status.success(), "the junction: {made:?}");
        }
        let cleanup = owned.remove();
        assert!(cleanup.complete(), "{cleanup:?}");
        assert!(!owned.path().exists());
        assert_eq!(
            std::fs::read_to_string(outside_dir.path().join("kept")).unwrap(),
            "x"
        );
        std::fs::remove_file(outside_dir.path().join("kept")).unwrap();
        assert!(outside_dir.remove().complete());
    }

    /// Windows: a directory held for the walk cannot be renamed (so nothing can be put in
    /// its place) until it is let go.
    #[cfg(windows)]
    #[test]
    fn a_held_directory_cannot_be_renamed() {
        let owned = OwnedDir::make("ws-owned-test-held-").unwrap();
        let dir = owned.path().join("held");
        std::fs::create_dir(&dir).unwrap();
        let held = windows::hold(&dir).unwrap();
        let moved = owned.path().join("moved");
        assert!(
            std::fs::rename(&dir, &moved).is_err(),
            "a held directory was renamed"
        );
        drop(held);
        std::fs::rename(&dir, &moved).unwrap();
        assert!(owned.remove().complete());
    }
}
