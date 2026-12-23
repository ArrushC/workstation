//! What `folder` asks of a Unix system: everything relative to the held descriptor, no link
//! followed. Who may read a file is its owner and its mode.

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use super::{Folder, Found, LINKED, NOT_ORDINARY, SOMEONE_ELSES, above, is_absent};
use crate::core::fs;
use crate::core::owned::{self, Identity, unix_walk as walk};

/// The user everything here must belong to.
pub type Me = libc::uid_t;
/// (The mode says it.)
pub type Access = ();

pub fn me() -> io::Result<Me> {
    // SAFETY: `geteuid` cannot fail.
    Ok(unsafe { libc::geteuid() })
}

pub fn make_private(path: &Path, _: &Me) -> io::Result<()> {
    fs::make_private(path)?;
    // (Its name is in the directory above it.)
    File::open(above(path))?.sync_all()
}

pub fn is_mine(folder: &Folder) -> io::Result<bool> {
    Ok(walk::stat(&folder.held.dir)?.st_uid == folder.me)
}

/// The directory given to the user alone.
pub fn keep_private(folder: &Folder) -> io::Result<()> {
    give(folder, &File::from(folder.held.dir.try_clone()?), 0o700)
}

/// The ordinary file `name` given to the user alone, if it is not.
pub fn narrow(folder: &Folder, name: &OsStr) -> io::Result<()> {
    let file = match open(folder, name)? {
        Ok(file) => file,
        Err(Found::Other(SOMEONE_ELSES)) => return Err(io::Error::other(SOMEONE_ELSES)),
        Err(_) => return Ok(()),
    };
    if mode(&file.metadata()?) & 0o077 == 0 {
        return Ok(());
    }
    if has_other_names(&file)? {
        return Err(io::Error::other(LINKED));
    }
    give(folder, &file, 0o600)?;
    file.sync_all()
}

pub fn has_other_names(open: &File) -> io::Result<bool> {
    Ok(open.metadata()?.nlink() > 1)
}

/// The open file given `mode`, if it has another.
pub fn give(folder: &Folder, open: &File, mode: u32) -> io::Result<()> {
    let has_it = || Ok::<_, io::Error>(is_dressed(folder, &read(open)?, &Found::Nothing, mode));
    if !has_it()? {
        dress(folder, open, &Found::Nothing, mode)?;
        if !has_it()? {
            return Err(io::Error::other("it cannot be given its mode"));
        }
    }
    Ok(())
}

/// To read, without waiting for a pipe's other end or taking a terminal.
const READ: libc::c_int = libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOCTTY;

/// The ordinary file `name`, opened to be read, or what is there instead.
pub fn open(folder: &Folder, name: &OsStr) -> io::Result<Result<File, Found>> {
    let dir = &folder.held.dir;
    let is_someone_elses = || walk::stat_at(dir, name).is_ok_and(|at| at.st_uid != folder.me);
    let file = match walk::open_at(Some(dir), name, READ) {
        Ok(file) => File::from(file),
        Err(error) => {
            return match error.raw_os_error() {
                Some(libc::ENOENT) => Ok(Err(Found::Nothing)),
                Some(libc::ELOOP) => Ok(Err(Found::Link)),
                // (A socket, or a device that is not there.)
                Some(libc::ENXIO) => Ok(Err(Found::Other(NOT_ORDINARY))),
                // (Whose it is can be asked of what cannot be read.)
                Some(libc::EACCES) if is_someone_elses() => Ok(Err(Found::Other(SOMEONE_ELSES))),
                _ => Err(error),
            };
        }
    };
    let meta = file.metadata()?;
    Ok(if !meta.is_file() {
        Err(Found::Other(NOT_ORDINARY))
    } else if meta.uid() != folder.me {
        Err(Found::Other(SOMEONE_ELSES))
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

/// A new file, to be written and read again: the user's alone, whatever takes its place.
pub fn create(folder: &Folder, name: &OsStr, _: &Found) -> io::Result<File> {
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL;
    walk::open_at(Some(&folder.held.dir), name, flags).map(File::from)
}

pub fn dress(_: &Folder, file: &File, _: &Found, mode: u32) -> io::Result<()> {
    file.set_permissions(PermissionsExt::from_mode(mode))
}

pub const NOT_DRESSED: &str = "a new file here does not keep the owner and the mode it has to have";

/// Whose an open file is, and its mode.
pub fn read(open: &File) -> io::Result<(Me, u32)> {
    open.metadata().map(|meta| (meta.uid(), mode(&meta)))
}

/// Whether the new file is the user's and has the mode asked for: a file system may keep
/// neither, and say nothing.
pub fn is_dressed(folder: &Folder, now: &(Me, u32), _: &Found, asked: u32) -> bool {
    *now == (folder.me, asked)
}

/// The new file put in place in one step: a rename over what is there, or a link, which nothing
/// that is there gives way to. It is to have that name alone: a link leaves it the temporary one,
/// and so does a rename over another name of the same file, which does nothing and succeeds.
pub fn place(folder: &Folder, file: &File, new: &str, name: &str, over: bool) -> io::Result<()> {
    let at = folder.held.dir.as_raw_fd();
    let (from, to) = (walk::c(new.as_ref())?, walk::c(name.as_ref())?);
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
    discard(folder, file, new)
}

/// `file` removed, if `name` is still its name.
pub fn discard(folder: &Folder, file: &File, name: &str) -> io::Result<()> {
    if folder.is_there(name, owned::identity_of_open(file)?)? {
        walk::unlink_at(&folder.held.dir, name.as_ref(), false)?;
    }
    Ok(())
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
        Err(error) if is_absent(&error) => return Ok(false),
        at => at?,
    };
    let ordinary = at.st_mode & libc::S_IFMT == libc::S_IFREG;
    if ordinary {
        walk::unlink_at(dir, name, false)?;
    }
    Ok(ordinary)
}
