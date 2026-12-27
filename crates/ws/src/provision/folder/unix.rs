//! What `folder` asks of a Unix system: everything relative to the held descriptor, no link
//! followed. Who may read a file is its owner and its mode, the entries for others in its access
//! list, which count only as far as the mode lets them, and with SELinux its label.
//!
//! That is so on the file systems of `UNDERSTOOD`. **On another,** no file's content is read and
//! nothing is written, made or removed: every directory and file is asked through its own open
//! descriptor, before that. (Not so the repository's two layers, which are read wherever the
//! checkout is.) This is no promise to leave such a file system alone. To ask it, the path is
//! resolved, looked at and opened, and the kind and the attributes are read: each of these can
//! mount what is mounted on demand, and reach a server. What is made by its path (the state
//! directory, the lock file and `ws`'s two directories in it, `~/.claude`) is made after a look
//! at where it would be, and a file system that is mounted between the two is seen only
//! afterwards.
//!
//! **What is not looked for.** `trusted.*`, which only root is shown, and what else the system
//! keeps in `security.*`, such as a hash of its own: a file that replaces another has what the
//! system gives it.

use std::ffi::{CStr, OsStr, OsString, c_void};
use std::fs::{File, Metadata};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use super::{Extra, Folder, Found, LINKED, NOT_ORDINARY, SOMEONE_ELSES, Seen, above, is_absent};
use crate::core::fs;
use crate::core::owned::{self, Identity, unix_walk as walk};

/// The user everything here must belong to.
pub type Me = libc::uid_t;
/// The SELinux label, as far as it says who may use the file. `None`: it has none, and nothing
/// goes by one (`goes_by_labels`).
pub type Access = Option<String>;

impl Seen {
    /// (Encryption is a file system's own affair here, and it is not asked. A new file is as its
    /// directory is: a copy of an encrypted file in another directory may not be encrypted.)
    pub fn is_encrypted(&self) -> bool {
        false
    }
}

pub fn me() -> io::Result<Me> {
    // SAFETY: `geteuid` cannot fail.
    Ok(unsafe { libc::geteuid() })
}

/// The local file systems on which a file's mode, its POSIX access list and its label are all
/// that says who may use it, by their numbers (`statfs`): ext2 to ext4, XFS, Btrfs, F2FS, tmpfs,
/// and overlayfs, which has what the ones below it have, and does not say which they are: of NFS
/// version 4 the list is seen through it, of a server without one (or SMB, or FUSE) nothing is.
/// ZFS, bcachefs, eCryptfs and others are local too, and are left out until somebody has looked
/// at one.
const UNDERSTOOD: [u32; 6] = [
    0xEF53,
    0x5846_5342,
    0x9123_683E,
    0xF2F5_2010,
    0x0102_1994,
    0x794C_7630,
];

/// An error unless everything that can say who may use the open file or directory is looked at
/// here. On NFS it is not: its lists of version 4 are of another kind, and a server can have
/// rules that it does not show. Nor is it on SMB, or behind a program (FUSE).
pub fn is_understood(open: &impl AsRawFd) -> io::Result<()> {
    let (kind, names) = (kind(open)?, names_of_attributes(open)?);
    #[cfg(test)]
    let (kind, names) = tests::pretended(open).unwrap_or((kind, names));
    if UNDERSTOOD.contains(&kind) && !has_another_list(&names) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "it is on a file system (of the kind {kind:#x}) that can have access rules which ws does \
         not know, so that ws reads no settings there and writes nothing"
    )))
}

fn kind(open: &impl AsRawFd) -> io::Result<u32> {
    let mut about = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: a descriptor held open, and a buffer for the answer.
    if unsafe { libc::fstatfs(open.as_raw_fd(), about.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call has filled it.
    Ok(unsafe { about.assume_init() }.f_type as u32)
}

/// Whether there is a list of the system's beside the two of POSIX (`system.nfs4_acl`, say, which
/// overlayfs shows of a file that is on NFS below it).
fn has_another_list(names: &[u8]) -> bool {
    let posix = [&b"system.posix_acl_access"[..], b"system.posix_acl_default"];
    let mut names = names.split(|byte| *byte == 0);
    names.any(|name| name.starts_with(b"system.") && !posix.contains(&name))
}

pub fn make_private(path: &Path, _: &Me) -> io::Result<()> {
    // (Its name is in the directory above it.)
    let above = open_any(above(path))?;
    is_understood(&above)?;
    fs::make_private(path)?;
    above.sync_all()
}

pub fn is_mine(folder: &Folder) -> io::Result<bool> {
    Ok(owner(&folder.held.dir)? == folder.me)
}

/// Whose the open directory is.
pub fn owner(open: &OwnedFd) -> io::Result<Me> {
    #[cfg(test)]
    if let Some(owner) = tests::pretended_owner(open) {
        return Ok(owner);
    }
    Ok(walk::stat(open)?.st_uid)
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

/// Whatever the path leads to.
pub fn open_any(path: &Path) -> io::Result<File> {
    let mut open = File::options();
    open.read(true).custom_flags(READ).open(path)
}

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
        // (A file can be mounted from another file system than its directory's.)
        is_understood(&file)?;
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

/// With a policy loaded the kernel itself answers for every file, on every file system: that
/// there is no label then, or one that is none, is not the end of the matter but an error.
pub fn access(open: &File) -> io::Result<Access> {
    // (Without the error's number: it is not the file that cannot be read.)
    let failed = |error| io::Error::other(format!("its SELinux label cannot be read: {error}"));
    match kept_of_label(&attribute(open, LABEL).map_err(failed)?) {
        None if goes_by_labels() => Err(io::Error::other(
            "its SELinux label cannot be read, and SELinux is on, or it cannot be told whether",
        )),
        label => Ok(label),
    }
}

/// Whether SELinux has a policy here. Whether that is enforced makes no difference: where it is
/// not today, it can be tomorrow, with the labels that the files have by then.
fn goes_by_labels() -> bool {
    #[cfg(test)]
    if let Some(is_on) = tests::IS_ON.get() {
        return is_on;
    }
    let proc = Path::new("/proc");
    #[cfg(test)]
    let proc = &tests::PROC.with_borrow(|given| given.clone().unwrap_or(proc.into()));
    let systems = std::fs::read_to_string(proc.join("filesystems"));
    let own = std::fs::read(proc.join("self/attr/current"));
    has_policy(systems.ok().as_deref(), own.ok().as_deref())
}

/// By the kernel's file systems and this process's own label. There is no policy where the
/// kernel does not have SELinux's own file system (it was built without it, or that was switched
/// off), or where that label is `kernel`, which it is only as long as none was loaded. Everything
/// else counts as one, and so does what cannot be read.
fn has_policy(systems: Option<&str>, own: Option<&[u8]>) -> bool {
    let is_listed = |name| {
        let mut lines = systems.unwrap_or_default().lines();
        lines.any(|line| line.split_whitespace().last() == Some(name))
    };
    // (A list without the very one that it was read from is none.)
    let is_off = is_listed("proc") && !is_listed("selinuxfs");
    !is_off && !matches!(own, Some(b"kernel" | b"kernel\0" | b"kernel\n"))
}

/// Of `user:role:type:level` the type and the level. The first two say who made the file, and
/// differ between a shell and a service of the same person's. A policy without levels has none,
/// and a level can have colons of its own. `None`: it is no label, because a part is empty or
/// missing that each has, or it is not text.
fn kept_of_label(label: &[u8]) -> Access {
    let label = std::str::from_utf8(label).ok()?.trim_end_matches('\0');
    let mut parts = label.splitn(4, ':');
    let first = [parts.next()?, parts.next()?, parts.next()?];
    let is_empty = first.into_iter().chain(parts).any(str::is_empty);
    let kept = label.splitn(3, ':').nth(2)?;
    (!is_empty).then(|| kept.to_owned())
}

/// What a new file in the place of this one would not have. The access list comes first: with it
/// neither a new file nor another mode will do, with an attribute alone a mode will.
///
/// An entry for somebody by name is an ordinary one only if the directory passes it on and it
/// gives nothing: a new file has it again, but 0600 cuts all of them to no rights.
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
    let names = names_of_attributes(open)?;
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

/// The names of all attributes that are shown, each with a NUL behind it.
fn names_of_attributes(open: &impl AsRawFd) -> io::Result<Vec<u8>> {
    // SAFETY: a descriptor held open, and a buffer of the length said.
    answer(|to, length| unsafe { libc::flistxattr(open.as_raw_fd(), to.cast(), length) })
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
pub fn shown_by(_: &str) -> &'static str {
    "`ls -lZ` shows the owner, the mode and the label of a file"
}

/// Whose an open file is, its mode, and its label.
pub fn read(open: &File) -> io::Result<(Me, u32, Access)> {
    let meta = open.metadata()?;
    Ok((meta.uid(), mode(&meta), access(open)?))
}

/// What the new file has otherwise than it has to, as the end of a sentence. It is to be the
/// user's and to have the mode asked for: a file system may keep neither, and say nothing. And it
/// is to have the label of the one whose place it takes, but for `ws`'s own files in a private
/// directory, which may have that directory's. (That a new file has none is known to mean that
/// nothing goes by labels: `access`. One that the old file has from before says nothing then.)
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
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;

    use super::super::{Put, Stage};
    use super::*;
    use crate::core::owned::OwnedDir;
    use crate::provision::rules::Decision;
    use crate::provision::transaction::{self, Answer, Places};

    thread_local! {
        /// Whether SELinux is on for this test. What stands for the label here is an attribute
        /// that only a test gives a file, so what this host has does not count, unless a test
        /// asks for that (`None`).
        pub static IS_ON: Cell<Option<bool>> = const { Cell::new(Some(false)) };
        /// Where a test has put the kernel's answers, if not in `/proc`.
        pub static PROC: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    /// `does` with SELinux on or off, or as it is on this host.
    fn with_selinux<T>(is_on: Option<bool>, does: impl FnOnce() -> T) -> T {
        let before = IS_ON.replace(is_on);
        let answer = does();
        IS_ON.set(before);
        answer
    }

    /// What the program goes by outside of these tests: the system's own answer. Where a policy
    /// is loaded, the kernel says of every file which label it has, also of a new one.
    #[test]
    fn whether_selinux_is_on_is_asked_of_the_system() {
        let scratch = OwnedDir::make("ws-folder-policy-").unwrap();
        let file = File::create(scratch.path().join("file")).unwrap();
        let label = attribute(&file, c"security.selinux").unwrap();
        assert_eq!(
            with_selinux(None, goes_by_labels),
            kept_of_label(&label).is_some(),
            "{}",
            label.escape_ascii()
        );
        assert!(!goes_by_labels());
        drop(file);
        assert!(scratch.remove().complete());
    }

    /// The same question, to its end, where the kernel answers otherwise: its two files are the
    /// test's own. A file without a label is an error exactly where labels count.
    #[test]
    fn what_the_kernel_says_of_selinux_is_gone_by() {
        let with = "nodev\tproc\nnodev\tselinuxfs\n\text4\n";
        let cases = [
            (Some(with), Some("system_u:system_r:init_t:s0\0"), true),
            (Some(with), Some("kernel\0"), false),
            (Some("nodev\tproc\n\text4\n"), None, false),
            (Some(with), None, true),
            (None, Some("system_u:system_r:init_t:s0\0"), true),
            (None, None, true),
        ];
        for (systems, own, is_on) in cases {
            let scratch = OwnedDir::make("ws-folder-proc-").unwrap();
            let at = |name| scratch.path().join(name);
            std::fs::create_dir_all(at("self/attr")).unwrap();
            for (name, text) in [("filesystems", systems), ("self/attr/current", own)] {
                if let Some(text) = text {
                    std::fs::write(at(name), text).unwrap();
                }
            }
            let file = File::create(at("file")).unwrap();
            PROC.set(Some(scratch.path().to_owned()));
            let answer = with_selinux(None, || access(&file));
            PROC.set(None);
            match answer {
                Ok(label) => assert!(!is_on && label.is_none(), "{systems:?} {own:?}"),
                Err(why) => assert!(is_on && why.to_string().contains("SELinux label"), "{why}"),
            }
            drop(file);
            assert!(scratch.remove().complete());
        }
    }

    /// An error at the label's question is told as one: not as if the file could not be read, for
    /// which a person would look at its owner and its mode. (A descriptor that is for a path
    /// alone answers no question about attributes.)
    #[test]
    fn a_label_that_cannot_be_asked_for_is_named() {
        let scratch = OwnedDir::make("ws-folder-path-").unwrap();
        let path = scratch.path().join("file");
        std::fs::write(&path, "").unwrap();
        let mut open = std::fs::OpenOptions::new();
        let file = open.read(true).custom_flags(libc::O_PATH).open(&path);
        let why = access(&file.unwrap()).unwrap_err();
        assert!(why.to_string().contains("SELinux label"), "{why}");
        // (With a number the message of a merge would guess at the reason: `settings`.)
        assert_eq!(why.raw_os_error(), None);
        assert!(scratch.remove().complete());
    }

    /// Has the kind of a file system, and the names of attributes, that a test pretends that a
    /// file or directory has.
    const PRETENDED: &CStr = c"user.ws-pretended";

    pub fn pretended(open: &impl AsRawFd) -> Option<(u32, Vec<u8>)> {
        let value = attribute(open, PRETENDED).unwrap();
        let (kind, names) = value.split_first_chunk()?;
        Some((u32::from_le_bytes(*kind), names.to_vec()))
    }

    fn pretend(path: &Path, (kind, names): (u32, &str)) {
        let value = [&kind.to_le_bytes(), names.as_bytes()].concat();
        give(path, PRETENDED, &value);
    }

    /// Has the user that a test pretends a directory belongs to. (No test can give one away.)
    const OWNER: &CStr = c"user.ws-owner";

    pub fn pretended_owner(open: &impl AsRawFd) -> Option<Me> {
        let value = attribute(open, OWNER).unwrap();
        value.try_into().ok().map(Me::from_ne_bytes)
    }

    fn give_away(path: &Path) {
        give(path, OWNER, &(me().unwrap() + 1).to_ne_bytes());
    }

    /// Gives a file or directory an attribute.
    fn give(path: &Path, name: &CStr, value: &[u8]) {
        let file = File::open(path).unwrap();
        let (at, length) = (value.as_ptr().cast(), value.len());
        // SAFETY: a descriptor held open, a NUL-terminated name, a value of the length said.
        let failed = unsafe { libc::fsetxattr(file.as_raw_fd(), name.as_ptr(), at, length, 0) };
        assert_eq!(failed, 0, "{}", io::Error::last_os_error());
    }

    const NFS: (u32, &str) = (0x6969, "system.nfs4_acl\0");
    /// What there is to be told by: the kind alone, as where the lists are not shown; or a list
    /// alone, as overlayfs has it of a file on NFS. (0x187 is an automount point that nothing is
    /// mounted on.)
    const UNKNOWN: [(u32, &str); 8] = [
        NFS,
        (0x6969, ""),
        (0x794C_7630, "security.selinux\0system.nfs4_acl\0"),
        (0xEF53, "system.richacl\0"),
        (0xFE53_4D42, ""),
        (0xFF53_4D42, ""),
        (0x6573_5546, ""),
        (0x187, ""),
    ];
    const KNOWN: [(u32, &str); 6] = [
        (
            0xEF53,
            "system.posix_acl_access\0system.posix_acl_default\0",
        ),
        (0x5846_5342, "security.selinux\0trusted.system.other\0"),
        (0x9123_683E, "system.posix_acl_access\0"),
        (0xF2F5_2010, ""),
        (0x0102_1994, ""),
        (0x794C_7630, "security.selinux\0"),
    ];

    /// Neither a directory nor a file is gone by, and no private directory is made, where not
    /// everything is known that can say who may use it. (To find that out, both are opened.)
    #[test]
    fn on_a_file_system_with_other_rules_no_content_is_read_and_nothing_is_made() {
        for (pretended, is_known) in UNKNOWN
            .map(|one| (one, false))
            .into_iter()
            .chain(KNOWN.map(|one| (one, true)))
        {
            let scratch = OwnedDir::make("ws-folder-kind-").unwrap();
            let path = scratch.path().join("directory");
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("file"), "privatenote").unwrap();
            let folder = Folder::open(&path).unwrap_or_else(|why| panic!("{why}"));
            pretend(&path.join("file"), pretended);
            let refused = folder.look("file", 100).err().map(|why| why.to_string());
            pretend(&path, pretended);
            let refused = [
                refused,
                Folder::open(&path).err(),
                Folder::open_private(&path.join("own")).err(),
                super::super::is_understood(&path.join("not/there")).err(),
            ];
            for why in refused {
                assert_eq!(why.is_none(), is_known, "{pretended:x?}: {why:?}");
                assert!(why.is_none_or(|why| why.contains("file system")));
            }
            assert_eq!(path.join("own").exists(), is_known, "{pretended:x?}");
            drop(folder);
            assert!(scratch.remove().complete());
        }
    }

    /// A home, a state directory and a checkout below `root`, for a merge that has to add `a`.
    fn places(root: &Path, has_settings: bool) -> Places {
        let places = Places {
            repo: root.join("repo"),
            home: root.join("home"),
            state: root.join("state"),
        };
        let layers = places.repo.join("dotfiles/claude");
        for made in [&layers, &places.state, &places.home] {
            std::fs::create_dir_all(made).unwrap();
        }
        std::fs::write(layers.join("settings.seed.json"), "{}").unwrap();
        std::fs::write(layers.join("settings.enforced.json"), "{\"a\": 1}").unwrap();
        if has_settings {
            std::fs::create_dir(places.home.join(".claude")).unwrap();
            std::fs::write(places.home.join(".claude/settings.json"), "{}").unwrap();
        }
        places
    }

    /// What a failed merge says.
    fn refused(places: &Places) -> String {
        let answer = transaction::run(places, None);
        answer.err().expect("it was merged").to_string()
    }

    /// The names in a directory, in their order.
    fn names_in(path: &Path) -> Vec<String> {
        let names = std::fs::read_dir(path).unwrap();
        let mut names: Vec<_> = names
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// What `ws` keeps can be on such a file system when the settings are not: they stay as they
    /// were, and nothing more is kept there. (Nothing depends on the question file.)
    #[test]
    fn a_merge_keeps_nothing_on_a_file_system_with_other_rules() {
        for unknown in ["", "copies", "permissions.json", "question.json"] {
            let scratch = OwnedDir::make("ws-merge-kept-").unwrap();
            let places = places(scratch.path(), true);
            transaction::run(&places, None).unwrap_or_else(|why| panic!("{why}"));
            let own = places.state.join("claude-settings");
            let settings = places.home.join(".claude/settings.json");
            std::fs::write(&settings, "{\"a\": 2}").unwrap();
            pretend(&own.join(unknown), NFS);
            let kept = || ["", "copies"].map(|at| names_in(&own.join(at)));
            let record = || std::fs::read(own.join("permissions.json")).unwrap();
            let before = (kept(), record());
            if unknown == "question.json" {
                let merged = transaction::run(&places, None);
                let merged = merged.unwrap_or_else(|why| panic!("{why}"));
                let why = merged.question.expect_err("it was written");
                assert!(merged.written && why.contains("file system"), "{why}");
            } else {
                let said = refused(&places);
                assert!(said.contains("file system"), "{unknown:?}: {said}");
                assert_eq!(std::fs::read(&settings).unwrap(), b"{\"a\": 2}");
                assert!((kept(), record()) == before, "{unknown:?}");
            }
            assert!(scratch.remove().complete());
        }
    }

    /// Something of a merge that waits for the lock.
    struct Waits<'a>(&'a dyn Fn(&str));

    impl transaction::Steps for Waits<'_> {
        fn pause(&self) {}
        fn at(&self, name: &str, _: Option<Stage>) {
            (self.0)(name);
        }
        fn comes_to_the_lock(&self) {
            (self.0)("(the lock)");
        }
    }

    /// A home that is another account's is gone by neither for a merge, an adoption nor a
    /// comparison, also where the user's own settings are in it: nothing is made or changed, in
    /// the state directory neither. A link is asked by where it leads, and to a home of the
    /// user's it is followed.
    #[test]
    fn a_home_of_another_account_is_refused_with_the_users_settings_in_it() {
        let adoption = Answer {
            decision: Decision::Adopt,
            state: "00000000".to_owned(),
        };
        let cases = [true, false].map(|a| [true, false].map(|b| [true, false].map(|c| (a, b, c))));
        for (is_theirs, is_link, has_settings) in cases.into_iter().flatten().flatten() {
            let case = format!("theirs: {is_theirs}, link: {is_link}, settings: {has_settings}");
            let scratch = OwnedDir::make("ws-merge-home-").unwrap();
            let mut places = places(scratch.path(), has_settings);
            let home = places.home.clone();
            if is_link {
                places.home = scratch.path().join("link");
                std::os::unix::fs::symlink(&home, &places.home).unwrap();
            }
            std::fs::remove_dir(&places.state).unwrap();
            if is_theirs {
                give_away(&home);
            }
            let there = |path: &Path| {
                let text = std::fs::read_to_string(home.join(".claude/settings.json"));
                (names_in(path), names_in(&home), text.ok())
            };
            let before = there(scratch.path());
            for asked in ["--compare", "an adoption", "a merge"] {
                let answer = match asked {
                    "--compare" => transaction::compare(&places).map(drop),
                    "an adoption" => transaction::run(&places, Some(&adoption)).map(drop),
                    _ => transaction::run(&places, None).map(drop),
                };
                let said = answer.err().map(|failure| failure.to_string());
                assert_eq!(said.is_some(), is_theirs, "{case}, {asked}: {said:?}");
                if let Some(said) = said {
                    let why = format!("{} belongs to another user", home.display());
                    assert!(said.contains(&why), "{case}, {asked}: {said}");
                    assert!(there(scratch.path()) == before, "{case}, {asked}");
                }
            }
            // (Of the user's own home all three came to their end, the merge with what it adds.)
            assert_eq!(there(scratch.path()) == before, is_theirs, "{case}");
            assert!(scratch.remove().complete());
        }
    }

    /// What was looked at before the lock is looked at again under it, before anything is made:
    /// `~/.claude` can go meanwhile, another file system can be where the home or the state
    /// directory was, and the home can be another account's by then, with the settings still in
    /// it. The same where that happens right before the directory would be made.
    ///
    /// (Not by the clock: the run says that it has come to the lock, after its first looks. That
    /// is held here until all is changed, so what is changed is so between those looks and the
    /// second ones, however slow the machine is.)
    #[test]
    fn what_changed_while_it_waited_is_looked_at_again() {
        type Changes = fn(&Places);
        let cases: [(&str, bool, bool, Changes); 5] = [
            ("file system", true, true, |at| pretend(&at.home, NFS)),
            ("file system", false, false, |at| pretend(&at.state, NFS)),
            ("", true, true, |_| {}),
            ("another user", true, true, |at| give_away(&at.home)),
            ("another user", true, false, |at| give_away(&at.home)),
        ];
        for (n, (reason, has_settings, goes, changes)) in cases.into_iter().enumerate() {
            let scratch = OwnedDir::make("ws-merge-waits-").unwrap();
            let places = places(scratch.path(), has_settings);
            let claude = places.home.join(".claude");
            let lock = crate::provision::lock::take(&places.state).unwrap();
            let (comes, has_come) = std::sync::mpsc::channel();
            let answer = std::thread::scope(|scope| {
                let run = scope.spawn(|| {
                    let tells = move |name: &str| {
                        if name == "(the lock)" {
                            comes.send(()).unwrap();
                        }
                    };
                    let answer = transaction::run_with(&places, None, &Waits(&tells));
                    answer.map(drop).map_err(|why| why.to_string())
                });
                let came = has_come.recv_timeout(std::time::Duration::from_secs(20));
                came.unwrap_or_else(|_| panic!("{n}: it did not come to the lock"));
                if goes {
                    std::fs::rename(&claude, places.home.join("away")).unwrap();
                }
                changes(&places);
                assert!(!run.is_finished(), "{n}: it did not wait");
                drop(lock);
                run.join().unwrap()
            });
            assert!(has_come.try_recv().is_err(), "{n}: it came twice");
            // (Without a reason the directory is made again.)
            assert_eq!(answer.is_ok(), reason.is_empty(), "{n}: {answer:?}");
            let is_there = reason.is_empty() || has_settings && !goes;
            assert_eq!(claude.exists(), is_there, "{n}: {answer:?}");
            if let Err(why) = answer {
                assert!(why.contains(reason), "{n}: {why}");
                assert_eq!(names_in(&places.state), ["claude-settings.lock"]);
            }
            assert!(scratch.remove().complete());
        }
        let scratch = OwnedDir::make("ws-merge-waits-").unwrap();
        let places = places(scratch.path(), false);
        let steps = |name: &str| {
            if name == ".claude" {
                pretend(&places.home, NFS);
            }
        };
        let answer = transaction::run_with(&places, None, &Waits(&steps));
        let why = answer.err().expect("it was merged").to_string();
        assert!(why.contains("file system"), "{why}");
        assert_eq!(names_in(&places.home), [""; 0]);
        assert!(scratch.remove().complete());
    }

    /// `does` in a thread of its own, which has to come to its end.
    fn in_time<T: Send + 'static>(does: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, is_done) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(does()));
        let waited = is_done.recv_timeout(std::time::Duration::from_secs(20));
        waited.expect("it did not come to its end")
    }

    /// What is in the way of the state directory, or cannot be looked at, is not taken for
    /// nothing: neither for a place where the directory can be made, nor for a file to wait for.
    #[test]
    fn what_cannot_be_told_is_not_taken_for_nothing() {
        let is_understood = |path: &Path| {
            let path = path.to_owned();
            in_time(move || super::super::is_understood(&path))
        };
        let scratch = OwnedDir::make("ws-merge-way-").unwrap();
        let root = scratch.path().to_owned();
        let pipe = root.join("pipe");
        let name = walk::c(pipe.as_os_str()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
        std::fs::create_dir(root.join("shut")).unwrap();
        std::fs::write(root.join("file"), "").unwrap();
        let shut = |mode| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(root.join("shut"), mode).unwrap();
        };
        // (It can be read, and nothing in it be looked at.)
        shut(0o400);
        for (state, said) in [
            ("pipe", "not a directory"),
            ("pipe/state", "Not a directory"),
            ("file/state", "Not a directory"),
            ("loop", "symbolic link"),
            ("loop/state", "symbolic link"),
            ("shut/state", "denied"),
            ("shut/a/state", "denied"),
        ] {
            // SAFETY: `geteuid` cannot fail.
            if said == "denied" && unsafe { libc::geteuid() } == 0 {
                continue;
            }
            let mut places = places(&root, true);
            places.state = root.join(state);
            // (The pipe itself is on a file system that is known. It is the lock that wants a
            // directory.)
            if state != "pipe" {
                let why = is_understood(&places.state).expect_err(state);
                assert!(why.contains(said), "{state}: {why}");
            }
            let why = in_time(move || refused(&places));
            assert!(why.contains(said), "{state}: {why}");
            let settings = root.join("home/.claude/settings.json");
            assert_eq!(std::fs::read(settings).unwrap(), b"{}", "{state}");
            std::fs::remove_dir_all(root.join("home")).unwrap();
        }
        shut(0o700);
        assert!(names_in(&root.join("shut")).is_empty());
        // What is not there is made in what is, by a relative path in the working directory.
        assert!(is_understood(&root.join("not/there")).is_ok());
        let here = is_understood(&std::env::current_dir().unwrap());
        for path in ["ws-not-there", "ws-not/there", "./ws-not-there", "."] {
            let answer = is_understood(Path::new(path));
            assert_eq!(answer.is_ok(), here.is_ok(), "{path}: {answer:?}");
        }
        assert!(scratch.remove().complete());
    }

    /// Only of what the system itself refuses is it said that the owner or the access rules can
    /// be the reason.
    #[test]
    fn why_it_cannot_be_read_is_not_guessed_at() {
        const GUESS: &str = "Its owner, its access rules";
        for (case, has_guess) in [("kind", false), ("label", false), ("mode", true)] {
            let scratch = OwnedDir::make("ws-merge-why-").unwrap();
            let places = places(scratch.path(), true);
            let settings = places.home.join(".claude/settings.json");
            if case == "kind" {
                pretend(&settings, NFS);
            } else if case == "mode" {
                let none = std::fs::Permissions::from_mode(0o000);
                std::fs::set_permissions(&settings, none).unwrap();
            }
            // SAFETY: `geteuid` cannot fail.
            if case != "mode" || unsafe { libc::geteuid() } != 0 {
                let said = with_selinux(Some(case == "label"), || refused(&places));
                assert_eq!(said.contains(GUESS), has_guess, "{case}: {said}");
                let named = ["file system", "SELinux", "denied"];
                assert!(named.iter().any(|name| said.contains(name)), "{said}");
            }
            assert!(scratch.remove().complete());
        }
    }

    /// The whole merge: wherever such a file system is, nothing is made, not even the lock file,
    /// and the settings are as they were. Without it the same merge is carried out.
    #[test]
    fn a_merge_makes_nothing_on_a_file_system_with_other_rules() {
        let there = [".claude/settings.json", ".claude", "home", "state", ""];
        for unknown in there {
            for has_settings in [true, false] {
                let scratch = OwnedDir::make("ws-merge-kind-").unwrap();
                let places = places(scratch.path(), has_settings);
                let settings = places.home.join(".claude/settings.json");
                let at = match unknown {
                    "home" => places.home.clone(),
                    "state" => places.state.clone(),
                    other => places.home.join(other),
                };
                let is_there = !unknown.is_empty() && at.exists();
                if is_there {
                    pretend(&at, NFS);
                }
                let answer = transaction::run(&places, None);
                let said = answer.as_ref().err().map(ToString::to_string);
                let case = format!("{unknown:?} {has_settings}: {said:?}");
                // (A home with a `.claude` in it that is known is not asked: nothing is made there.)
                let is_refused = is_there && !(unknown == "home" && has_settings);
                assert_eq!(answer.is_err(), is_refused, "{case}");
                if is_refused {
                    assert!(
                        said.is_some_and(|said| said.contains("file system")),
                        "{case}"
                    );
                    let made = std::fs::read_dir(&places.state).unwrap().count();
                    // (Only what is in the directory is seen after the lock is taken.)
                    let is_file = unknown == ".claude/settings.json";
                    assert_eq!(made, usize::from(is_file), "{case}");
                    assert_eq!(settings.exists(), has_settings, "{case}");
                }
                if is_refused && has_settings {
                    assert_eq!(std::fs::read(&settings).unwrap(), b"{}", "{case}");
                }
                drop(answer);
                assert!(scratch.remove().complete());
            }
        }
    }

    /// What says that SELinux has no policy, and that everything else counts as one.
    #[test]
    fn what_cannot_be_told_of_selinux_counts_as_on() {
        const WITH: Option<&str> = Some("nodev\tsysfs\nnodev\tproc\nnodev\tselinuxfs\n\text4\n");
        const WITHOUT: Option<&str> = Some("nodev\tsysfs\nnodev\tproc\n\text4\n");
        const LABEL: Option<&[u8]> = Some(b"unconfined_u:unconfined_r:unconfined_t:s0\0");
        for (systems, own, is_on) in [
            // Enforcing or permissive.
            (WITH, LABEL, true),
            // In the kernel, but no policy was loaded.
            (WITH, Some(b"kernel\0"), false),
            (WITH, Some(b"kernel"), false),
            (WITH, Some(b"kernel\n"), false),
            // Not in the kernel, or switched off; with AppArmor, or with nothing.
            (WITHOUT, Some(b"unconfined\n"), false),
            (WITHOUT, None, false),
            // It cannot be told.
            (WITH, None, true),
            (WITH, Some(b""), true),
            (WITH, Some(b"kernel_t"), true),
            (WITH, Some(b"system_u:system_r:kernel_t:s0\0"), true),
            (None, None, true),
            (None, LABEL, true),
            (Some(""), None, true),
            (Some("nodev\tsysfs\n"), LABEL, true),
            (Some("nodev\tnoproc\n"), LABEL, true),
        ] {
            assert_eq!(has_policy(systems, own), is_on, "{systems:?} {own:?}");
        }
    }

    /// What is no label: one of the three parts that every label has is not there, or it is not
    /// text. (An empty level is none either: a label without one has no colon behind its type.)
    const MALFORMED: [&[u8]; 14] = [
        b"",
        b"\0",
        b"unlabeled",
        b"user:role",
        b"user:role:",
        b"user:role:\0",
        b"user::type",
        b":role:type",
        b"::",
        b"user:role::s0",
        b"::type:s0",
        b"user:role:type:",
        b"user:role:\xfftype:s0",
        b"\xffuser:role:type:s0",
    ];

    /// With SELinux on every file has a label. One that has none, or something else in its place,
    /// is not read as one that needs none, neither the file that is there nor the new one.
    #[test]
    fn with_selinux_on_a_file_without_a_label_is_an_error() {
        const HOME: &[u8] = b"unconfined_u:object_r:user_home_t:s0";
        const NO_LEVEL: &[u8] = b"unconfined_u:object_r:user_home_t";
        let mut cases = vec![
            (HOME, HOME, true, false),
            // (A policy without levels.)
            (NO_LEVEL, NO_LEVEL, true, false),
            (HOME, NO_LEVEL, true, true),
        ];
        for no_label in MALFORMED {
            cases.push((HOME, no_label, true, true));
            cases.push((no_label, HOME, true, true));
            // (The same on both is not the same label.)
            cases.push((no_label, no_label, true, true));
            cases.push((HOME, no_label, false, false));
            cases.push((no_label, b"", false, false));
        }
        for (has, gets, is_on, is_refused) in cases {
            let shown = |label: &[u8]| label.escape_ascii().to_string();
            let case = format!("{:?} {:?} {is_on}", shown(has), shown(gets));
            let scratch = OwnedDir::make("ws-folder-label-").unwrap();
            let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
            let path = scratch.path().join("file");
            std::fs::write(&path, "old").unwrap();
            give(&path, LABEL, has);
            let replace = |was: Found| {
                folder.replace("file", &was, b"new", 0o600, &mut |stage, temporary| {
                    if stage == Stage::Made && !gets.is_empty() {
                        give(&scratch.path().join(temporary), LABEL, gets);
                    }
                    Ok(())
                })
            };
            let answer = || folder.look("file", 100).and_then(replace);
            let answer = with_selinux(Some(is_on), answer);
            match answer {
                Err(error) => assert!(
                    is_refused && error.to_string().contains("SELinux"),
                    "{case}: {error}"
                ),
                Ok(put) => assert!(
                    !is_refused && matches!(put, Put::Done(_)),
                    "{case}: {put:?}"
                ),
            }
            let text = if is_refused { "old" } else { "new" };
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "{case}");
            assert_eq!(folder.names().unwrap(), ["file"], "{case}");
            drop(folder);
            assert!(scratch.remove().complete());
        }
    }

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
        // Every form that a policy has: without levels, with one, with a range and categories.
        for (label, both) in [
            ("u:r:t", "t"),
            ("u:r:t\0", "t"),
            ("u:r:t:s0", "t:s0"),
            ("u:r:t:s0-s15:c0.c1023", "t:s0-s15:c0.c1023"),
            ("u:r:t:s0:c1,c2-s1:c1,c2\0", "t:s0:c1,c2-s1:c1,c2"),
        ] {
            assert_eq!(kept(label).as_deref(), Some(both), "{label}");
        }
        for label in MALFORMED {
            assert_eq!(kept_of_label(label), None, "{}", label.escape_ascii());
        }
    }

    /// Gives a file a label, in the attribute that stands for it here (`LABEL`).
    fn give_label(file: &Path, label: &str) {
        give(file, LABEL, label.as_bytes());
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
