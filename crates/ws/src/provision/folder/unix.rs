//! What `folder` asks of a Unix system: everything relative to the held descriptor, no link
//! followed. Who may read a file is its owner and its mode.

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use super::{Folder, Found};
use crate::core::fs;
use crate::core::owned::{Identity, unix_walk as walk};

/// The user everything here must belong to.
pub type Me = libc::uid_t;
/// (The mode says it.)
pub type Access = ();

pub fn me() -> io::Result<Me> {
    // SAFETY: `geteuid` cannot fail.
    Ok(unsafe { libc::geteuid() })
}

pub fn make_private(path: &Path, _: &Me) -> io::Result<()> {
    fs::make_private(path)
}

pub fn is_mine(folder: &Folder) -> io::Result<bool> {
    Ok(walk::stat(&folder.held.dir)?.st_uid == folder.me)
}

/// The directory and every ordinary file in it given to the user alone.
pub fn narrow(folder: &Folder) -> io::Result<()> {
    let only_mine = |open: &OwnedFd, mode: libc::mode_t| {
        walk::chmod(open, mode)?;
        let now = walk::stat(open)?;
        if now.st_uid == folder.me && now.st_mode & 0o7777 == mode {
            return Ok(());
        }
        Err(io::Error::other("it cannot be made private"))
    };
    let dir = &folder.held.dir;
    only_mine(dir, 0o700)?;
    for name in walk::names(dir)? {
        let mode = walk::stat_at(dir, &name)?.st_mode;
        if mode & libc::S_IFMT == libc::S_IFREG && mode & 0o077 != 0 {
            only_mine(&walk::open_at(Some(dir), &name, READ)?, 0o600)?;
        }
    }
    Ok(())
}

/// To read, without waiting for a pipe's other end or taking a terminal.
const READ: libc::c_int = libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOCTTY;

/// The ordinary file `name`, opened to be read, or what is there instead.
pub fn open(folder: &Folder, name: &OsStr) -> io::Result<Result<File, Found>> {
    const NOT_ORDINARY: Found = Found::Other("is not an ordinary file");
    let file = match walk::open_at(Some(&folder.held.dir), name, READ) {
        Ok(file) => File::from(file),
        Err(error) => {
            return match error.raw_os_error() {
                Some(libc::ENOENT) => Ok(Err(Found::Nothing)),
                Some(libc::ELOOP) => Ok(Err(Found::Link)),
                // (A socket, or a device that is not there.)
                Some(libc::ENXIO) => Ok(Err(NOT_ORDINARY)),
                _ => Err(error),
            };
        }
    };
    let meta = file.metadata()?;
    Ok(if !meta.is_file() {
        Err(NOT_ORDINARY)
    } else if meta.uid() != folder.me {
        Err(Found::Other("belongs to another user"))
    } else {
        Ok(file)
    })
}

pub fn mode(meta: &Metadata) -> u32 {
    meta.mode() & 0o7777
}

pub fn access(_: &File) -> io::Result<Access> {
    Ok(())
}

pub fn create(folder: &Folder, name: &OsStr) -> io::Result<File> {
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL;
    walk::open_at(Some(&folder.held.dir), name, flags).map(File::from)
}

pub fn dress(_: &Folder, file: &File, _: &Found, mode: u32) -> io::Result<()> {
    file.set_permissions(PermissionsExt::from_mode(mode))
}

/// Whether the new file is the user's and has the mode asked for: a file system may keep
/// neither, and say nothing.
pub fn is_dressed(folder: &Folder, file: &File, _: &Found, asked: u32) -> io::Result<bool> {
    let meta = file.metadata()?;
    Ok(meta.uid() == folder.me && mode(&meta) == asked)
}

/// The new file put in place in one step: a rename over what is there, or a link, which nothing
/// that is there gives way to.
pub fn place(folder: &Folder, new: &OsStr, name: &OsStr, over: bool) -> io::Result<()> {
    let dir = &folder.held.dir;
    let (at, from, to) = (dir.as_raw_fd(), walk::c(new)?, walk::c(name)?);
    // SAFETY: a descriptor held open, and two NUL-terminated names.
    let failed = unsafe {
        if over {
            libc::renameat(at, from.as_ptr(), at, to.as_ptr())
        } else {
            libc::linkat(at, from.as_ptr(), at, to.as_ptr(), 0)
        }
    };
    if failed != 0 {
        return Err(io::Error::last_os_error());
    }
    if over {
        Ok(())
    } else {
        walk::unlink_at(dir, new, false)
    }
}

pub fn flush(folder: &Folder) -> io::Result<()> {
    File::from(folder.held.dir.try_clone()?).sync_all()
}

/// Whether another program's hold on a file is all that is wrong.
pub fn is_held(_: &io::Error) -> bool {
    false
}

pub fn identity(folder: &Folder, name: &OsStr) -> io::Result<Identity> {
    walk::stat_at(&folder.held.dir, name).map(|at| walk::identity_of(&at))
}

pub fn names(folder: &Folder) -> io::Result<Vec<OsString>> {
    walk::names(&folder.held.dir)
}

pub fn remove(folder: &Folder, name: &OsStr) -> io::Result<bool> {
    let dir = &folder.held.dir;
    let at = match walk::stat_at(dir, name) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        at => at?,
    };
    let ordinary = at.st_mode & libc::S_IFMT == libc::S_IFREG;
    if ordinary {
        walk::unlink_at(dir, name, false)?;
    }
    Ok(ordinary)
}
