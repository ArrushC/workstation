//! What `folder` asks of a Unix system: everything relative to the held descriptor, no link
//! followed. Who may read a file is its owner and its mode, the entries for others in its access
//! list, which count only as far as the mode lets them, and with SELinux its label.
//!
//! **What is not looked for.** `trusted.*`, which only root is shown, and what else the system
//! keeps in `security.*`, such as a hash of its own: a file that replaces another has what the
//! system gives it. Nor the access lists of NFS version 4, on the settings or on what is private.

use std::ffi::{CStr, OsStr, OsString, c_void};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use super::{Extra, Folder, Found, LINKED, NOT_ORDINARY, SOMEONE_ELSES, Seen, above, is_absent};
use crate::core::fs;
use crate::core::owned::{self, Identity, unix_walk as walk};

/// The user everything here must belong to.
pub type Me = libc::uid_t;
/// The SELinux label, as far as it says who may use the file; `None` where there is none.
pub type Access = Option<String>;

impl Seen {
    /// (Encryption is a file system's own affair here, and a new file's as the old one's.)
    pub fn is_encrypted(&self) -> bool {
        false
    }
}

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
    let has_it = || {
        let lacks = lacks(folder, &read(open)?, &Found::Nothing, mode);
        Ok::<_, io::Error>(lacks.is_none())
    };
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

/// Where the label is. (In this crate's own tests an attribute that anybody may write.)
const LABEL: &CStr = match cfg!(test) {
    true => c"user.label",
    false => c"security.selinux",
};

pub fn access(open: &File) -> io::Result<Access> {
    attribute(open, LABEL).map(|label| kept_of_label(&label))
}

/// Of `user:role:type:level` the type and the level. The first two say who made the file, and
/// differ between a shell and a service of the same person's.
fn kept_of_label(label: &[u8]) -> Access {
    let label = String::from_utf8_lossy(label);
    let kept = label.trim_end_matches('\0').splitn(3, ':').nth(2);
    kept.map(str::to_owned)
}

/// What a new file in the place of this one would not have. The access list comes first: with it
/// neither a new file nor another mode will do, with an attribute alone a mode will.
///
/// An entry for somebody by name is an ordinary one only if the directory passes it on and it
/// gives nothing: a new file has it again, but 0600 cuts all of them to no rights.
///
/// (NFS has lists of another kind, version 4, in an attribute of another name. They are not
/// looked for: the design, 6.4.)
pub fn extra(folder: &Folder, open: &File, _: &Access) -> io::Result<Option<Extra>> {
    let own = attribute(open, c"system.posix_acl_access")?;
    let passed_on = attribute(&folder.held.dir, c"system.posix_acl_default")?;
    let cut = entries(&own).find(|entry| entry[0] == 0x10);
    let rights = cut.map_or(7, |entry| entry[2]);
    let is_ordinary =
        |entry: &[u8; 8]| entry[2] & rights == 0 && by_name(&passed_on).any(|other| other == entry);
    if !by_name(&own).all(is_ordinary) {
        return Ok(Some(Extra::AccessList));
    }
    // SAFETY: a descriptor held open, and a buffer of the length said.
    let names =
        answer(|to, length| unsafe { libc::flistxattr(open.as_raw_fd(), to.cast(), length) })?;
    let mut names = names.split(|byte| *byte == 0);
    let has_one = names.any(|name| name.starts_with(b"user."));
    Ok(has_one.then_some(Extra::Attributes))
}

/// The entries of an access list: a version of four bytes, then eight for each, which are its
/// kind, its rights, and whose it is; little-endian. (The kind 0x10 is what the others are cut to.)
fn entries(list: &[u8]) -> impl Iterator<Item = &[u8; 8]> {
    list.get(4..).unwrap_or_default().as_chunks().0.iter()
}

/// Those for a user (2) or a group (8) by name.
fn by_name(list: &[u8]) -> impl Iterator<Item = &[u8; 8]> {
    entries(list).filter(|entry| matches!(entry[0], 2 | 8))
}

/// An attribute of an open file or directory; empty where it has none of the name.
fn attribute(open: &impl AsRawFd, name: &CStr) -> io::Result<Vec<u8>> {
    // SAFETY: a descriptor held open, a NUL-terminated name, and a buffer of the length said.
    answer(|to, length| unsafe { libc::fgetxattr(open.as_raw_fd(), name.as_ptr(), to, length) })
}

/// What a call writes that returns the length of it. (Linux has no list or value that is longer.)
fn answer(call: impl FnOnce(*mut c_void, usize) -> isize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; 1 << 16];
    let Ok(length) = usize::try_from(call(bytes.as_mut_ptr().cast(), bytes.len())) else {
        let error = io::Error::last_os_error();
        // (No such attribute, or a file system that has none.)
        return match error.raw_os_error() {
            Some(libc::ENODATA | libc::ENOTSUP) => Ok(Vec::new()),
            _ => Err(error),
        };
    };
    bytes.truncate(length);
    Ok(bytes)
}

/// A new file, to be written and read again: the user's alone, whatever takes its place.
pub fn create(folder: &Folder, name: &OsStr, _: &Found) -> io::Result<File> {
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL;
    walk::open_at(Some(&folder.held.dir), name, flags).map(File::from)
}

pub fn dress(_: &Folder, file: &File, _: &Found, mode: u32) -> io::Result<()> {
    file.set_permissions(PermissionsExt::from_mode(mode))
}

/// How to see what a file has, which changes nothing.
pub const SHOWN_BY: &str = "`ls -lZ` shows the owner, the mode and the label of a file";

/// Whose an open file is, its mode, and its label.
pub fn read(open: &File) -> io::Result<(Me, u32, Access)> {
    let meta = open.metadata()?;
    Ok((meta.uid(), mode(&meta), access(open)?))
}

/// What the new file has otherwise than it has to, as the end of a sentence. It is to be the
/// user's and to have the mode asked for: a file system may keep neither, and say nothing. And it
/// is to have the label of the one whose place it takes, but for `ws`'s own files in a private
/// directory, which may have that directory's. (With SELinux on every file has one; with it off
/// no new file gets one, and one from before says nothing any more.)
pub fn lacks(
    folder: &Folder,
    new: &(Me, u32, Access),
    was: &Found,
    asked: u32,
) -> Option<&'static str> {
    let is_labelled = match was {
        Found::File(seen) => folder.private || new.2.is_none() || seen.access == new.2,
        _ => true,
    };
    if (new.0, new.1) != (folder.me, asked) {
        return Some("does not keep the owner and the mode it has to have");
    }
    (!is_labelled).then_some("has another SELinux label than the one there")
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

#[cfg(test)]
mod tests {
    use super::super::{Put, Stage};
    use super::*;
    use crate::core::owned::OwnedDir;

    impl Folder {
        /// As if the user were another: what is here is then somebody else's.
        pub fn of_another_user(mut self) -> Folder {
            self.me = self.me.wrapping_add(1);
            self
        }
    }

    /// The user and the role say who made a file; the type and the level, who may use it.
    #[test]
    fn a_label_is_compared_by_type_and_level() {
        let kept = |text: &str| kept_of_label(text.as_bytes());
        let ordinary = kept("unconfined_u:object_r:user_home_t:s0\0");
        assert_eq!(ordinary.as_deref(), Some("user_home_t:s0"));
        assert_eq!(kept("system_u:object_r:user_home_t:s0\0"), ordinary);
        assert_eq!(kept("unconfined_u:object_r:user_home_t:s0"), ordinary);
        for other in [
            "unconfined_u:object_r:user_tmp_t:s0\0",
            "unconfined_u:object_r:user_home_t:s0:c1,c2\0",
            "",
        ] {
            assert_ne!(kept(other), ordinary, "{other}");
        }
    }

    /// Gives a file a label, in the attribute that stands for it here (`LABEL`).
    fn give_label(file: &Path, label: &str) {
        let file = File::open(file).unwrap();
        let (at, length) = (label.as_ptr().cast(), label.len());
        // SAFETY: a descriptor held open, a NUL-terminated name, a value of the length said.
        let failed = unsafe { libc::fsetxattr(file.as_raw_fd(), LABEL.as_ptr(), at, length, 0) };
        assert_eq!(failed, 0, "{}", io::Error::last_os_error());
    }

    /// (None of the systems that the tests run on has SELinux on. So the case gives the new file
    /// its label, as the system does, before that is compared.)
    #[test]
    fn a_file_with_another_label_is_not_replaced() {
        const HOME: &str = "unconfined_u:object_r:user_home_t:s0";
        const TMP: &str = "unconfined_u:object_r:user_tmp_t:s0";
        // What the file has, what the new one gets, whether the directory is private; refused.
        let cases = [
            (HOME, HOME, false, false),
            (HOME, "system_u:object_r:user_home_t:s0", false, false),
            (HOME, TMP, false, true),
            (HOME, "unconfined_u:object_r:user_home_t:s0:c1", false, true),
            ("", HOME, false, true),
            // In a private directory all files are `ws`'s own, and may take the directory's label.
            (HOME, TMP, true, false),
            // With SELinux off no new file gets one. The file can have one from when it was on,
            // by which nothing goes any more.
            (HOME, "", false, false),
            ("", "", false, false),
        ];
        // Where nothing is, there is no label that the new file could have to have.
        for private in [false, true] {
            let scratch = OwnedDir::make("ws-folder-label-").unwrap();
            let mut folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
            folder.private = private;
            let mut give = |stage, temporary: &str| {
                if stage == Stage::Made {
                    give_label(&scratch.path().join(temporary), HOME);
                }
                Ok(())
            };
            let answer = folder.replace("file", &Found::Nothing, b"new", 0o600, &mut give);
            assert!(matches!(answer, Ok(Put::Done(_))), "{answer:?}");
            // Another mode, and a file made private, are of the file that is there: it keeps its
            // label.
            let file = scratch.path().join("file");
            let wide = std::fs::Permissions::from_mode(0o644);
            std::fs::set_permissions(&file, wide).unwrap();
            if private {
                folder.narrow("file").unwrap();
            } else {
                let was = folder.look("file", 100).unwrap();
                let answer = folder.set_mode("file", &was, 0o600, &mut |_, _| Ok(()));
                assert!(matches!(answer, Ok(Put::Done(_))), "{answer:?}");
            }
            let now = folder.look("file", 100).unwrap();
            let Found::File(now) = now else { panic!() };
            assert_eq!(
                (now.mode, now.access.as_deref()),
                (0o600, Some("user_home_t:s0"))
            );
            drop(folder);
            assert!(scratch.remove().complete());
        }
        for (has, gets, private, is_refused) in cases {
            let case = format!("{has:?} {gets:?} {private}");
            let scratch = OwnedDir::make("ws-folder-label-").unwrap();
            let mut folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
            folder.private = private;
            let path = scratch.path().join("file");
            std::fs::write(&path, "old").unwrap();
            if !has.is_empty() {
                give_label(&path, has);
            }
            let was = folder.look("file", 100).unwrap();
            assert!(matches!(&was, Found::File(seen) if seen.access.is_some() != has.is_empty()));
            let mut last = None;
            let answer = folder.replace("file", &was, b"new", 0o600, &mut |stage, temporary| {
                last = Some(stage);
                if stage == Stage::Made && !gets.is_empty() {
                    give_label(&scratch.path().join(temporary), gets);
                }
                Ok(())
            });
            let (text, stage) = if is_refused {
                let error = answer.expect_err(&case).to_string();
                assert!(error.contains("SELinux"), "{case}: {error}");
                // (Before anything is written.)
                ("old", Stage::Made)
            } else {
                assert!(matches!(answer, Ok(Put::Done(_))), "{case}: {answer:?}");
                ("new", Stage::Placed)
            };
            assert_eq!(last, Some(stage), "{case}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "{case}");
            assert_eq!(folder.names().unwrap(), ["file"], "{case}");
            drop(folder);
            assert!(scratch.remove().complete());
        }
    }
}
