//! What `folder` asks of Windows. Everything goes by a path that has no link in it, in a
//! directory that nobody can rename or delete while it is held. Who may read a file is its
//! access list, read and written as text (SDDL) and always read back.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use super::{Folder, Found};
use crate::core::owned::{self, Held, Identity, windows as file};

const NOT_ORDINARY: u32 = file::REPARSE_POINT | file::DIRECTORY;
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

/// `SE_FILE_OBJECT`, `SDDL_REVISION_1`, and what is asked of a descriptor or set in one.
const FILE_OBJECT: u32 = 1;
const REVISION: u32 = 1;
const OWNER: u32 = 0x1;
const DACL: u32 = 0x4;
const PROTECTED: u32 = 0x8000_0000;
const UNPROTECTED: u32 = 0x2000_0000;

/// `SECURITY_ATTRIBUTES`.
#[repr(C)]
struct Attributes {
    length: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetTokenInformation(
        token: *mut c_void,
        class: i32,
        info: *mut c_void,
        size: u32,
        length: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut c_void) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
        descriptor: *mut c_void,
        revision: u32,
        what: u32,
        text: *mut *mut c_void,
        length: *mut u32,
    ) -> i32;
    fn GetSecurityDescriptorDacl(
        descriptor: *mut c_void,
        present: *mut i32,
        list: *mut *mut c_void,
        defaulted: *mut i32,
    ) -> i32;
    fn GetSecurityInfo(
        handle: *mut c_void,
        kind: u32,
        what: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        list: *mut *mut c_void,
        audit: *mut *mut c_void,
        descriptor: *mut *mut c_void,
    ) -> u32;
    fn SetSecurityInfo(
        handle: *mut c_void,
        kind: u32,
        what: u32,
        owner: *mut c_void,
        group: *mut c_void,
        list: *mut c_void,
        audit: *mut c_void,
    ) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn CreateDirectoryW(path: *const u16, attributes: *const Attributes) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
}

/// Memory the system allocated for an answer.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: allocated by a call that says to free it so, and freed once.
        unsafe { LocalFree(self.0) };
    }
}

impl Local {
    /// The answer of a call that returns whether it worked and writes a pointer.
    fn from(call: impl FnOnce(*mut *mut c_void) -> i32) -> io::Result<Local> {
        let mut memory = null_mut();
        worked(call(&mut memory)).map(|()| Local(memory))
    }

    /// The text it is.
    fn text(&self) -> String {
        let units = self.0.cast::<u16>();
        // SAFETY: a NUL-terminated string of the system's, read up to its NUL.
        let units = unsafe {
            let length = (0..).take_while(|&at| *units.add(at) != 0).count();
            std::slice::from_raw_parts(units, length)
        };
        String::from_utf16_lossy(units)
    }
}

fn worked(answer: i32) -> io::Result<()> {
    if answer == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

/// A security descriptor made of its text.
fn descriptor(text: &str) -> io::Result<Local> {
    let text = wide(text.as_ref());
    // SAFETY: a NUL-terminated text, and a pointer the call fills.
    Local::from(|made| unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            REVISION,
            made,
            null_mut(),
        )
    })
}

/// Who may do what with a file: whether its list is cut off from its directory's, and the
/// entries, as Windows writes them.
#[derive(PartialEq)]
pub struct Access {
    protected: bool,
    entries: String,
}

impl Access {
    /// The entries, without their parentheses. (One with parentheses inside, a condition, is
    /// taken apart wrongly: then nothing that is made of the parts equals the list.)
    fn each(&self) -> impl Iterator<Item = &str> {
        let entries = self.entries.trim_start_matches('(').trim_end_matches(')');
        entries.split(")(").filter(|entry| !entry.is_empty())
    }
}

/// The owner and the list of a descriptor. One that has no list lets everybody do everything,
/// and is an error here.
fn parts(descriptor: &Local) -> io::Result<(String, Access)> {
    // SAFETY: a valid descriptor, and a pointer the call fills.
    let text = Local::from(|text| unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            REVISION,
            OWNER | DACL,
            text,
            null_mut(),
        )
    })?;
    parse(&text.text()).ok_or_else(|| io::Error::other("it has no access list"))
}

/// `O:<owner>D:<flags><entries>`.
fn parse(text: &str) -> Option<(String, Access)> {
    let (owner, list) = text.strip_prefix("O:")?.split_once("D:")?;
    let (flags, entries) = list.split_at(list.find('(').unwrap_or(list.len()));
    let access = Access {
        protected: flags.contains('P'),
        entries: entries.to_owned(),
    };
    (!flags.contains("NO_ACCESS_CONTROL")).then(|| (owner.to_owned(), access))
}

fn read(open: &File) -> io::Result<(String, Access)> {
    let mut found = null_mut();
    let none = null_mut::<*mut c_void>;
    // SAFETY: a handle held open, and a pointer the call fills; what is not wanted is null.
    let failed = unsafe {
        GetSecurityInfo(
            open.as_raw_handle().cast(),
            FILE_OBJECT,
            OWNER | DACL,
            none(),
            none(),
            none(),
            none(),
            &mut found,
        )
    };
    if failed != 0 {
        return Err(io::Error::from_raw_os_error(failed as i32));
    }
    parts(&Local(found))
}

/// Gives the open file or directory these entries of its own; one that is not `protected` has
/// those it inherits as well.
fn write(open: &File, protected: bool, entries: &str) -> io::Result<()> {
    let descriptor = descriptor(&format!("D:{entries}"))?;
    let (mut present, mut list, mut defaulted) = (0, null_mut(), 0);
    // SAFETY: a valid descriptor, and pointers the call fills; the list is in the descriptor.
    worked(unsafe {
        GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut list, &mut defaulted)
    })?;
    let what = DACL | if protected { PROTECTED } else { UNPROTECTED };
    // SAFETY: a handle held open, and a list that lives as long as its descriptor.
    let failed = unsafe {
        SetSecurityInfo(
            open.as_raw_handle().cast(),
            FILE_OBJECT,
            what,
            null_mut(),
            null_mut(),
            list,
            null_mut(),
        )
    };
    if failed != 0 {
        return Err(io::Error::from_raw_os_error(failed as i32));
    }
    Ok(())
}

/// The user, and how a list spells the three who may have what is private: SYSTEM, the
/// administrators and the user.
pub struct Me {
    sid: String,
    spelled: Vec<String>,
}

pub fn me() -> io::Result<Me> {
    // `TOKEN_USER`: a pointer to the user's SID, which is behind it.
    let mut user = [0u64; 32];
    // SAFETY: -4 is the process's own token (`GetCurrentProcessToken`), 1 `TokenUser`, and
    // the buffer is as long as said.
    worked(unsafe {
        GetTokenInformation(
            -4isize as *mut c_void,
            1,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut 0,
        )
    })?;
    // SAFETY: the call wrote the pointer first, and to a SID in the same buffer.
    let sid = Local::from(|text| unsafe {
        ConvertSidToStringSidW(*user.as_ptr().cast::<*mut c_void>(), text)
    })?
    .text();
    let list = format!("O:{sid}{}", private_list(&sid, ""));
    let (_, access) = parts(&descriptor(&list)?)?;
    let spelled = access
        .each()
        .filter_map(|entry| Some(entry.rsplit(';').next()?.to_owned()))
        .collect();
    Ok(Me { sid, spelled })
}

/// The list of what is private; `flags` are `OICI` for a directory, which passes it on.
fn private_list(sid: &str, flags: &str) -> String {
    format!("D:P(A;{flags};FA;;;SY)(A;{flags};FA;;;BA)(A;{flags};FA;;;{sid})")
}

impl Me {
    /// Whether nobody but the three owns it or is let in.
    fn alone(&self, (owner, access): &(String, Access)) -> bool {
        let known = |account: &str| self.spelled.iter().any(|spelled| spelled == account);
        known(owner)
            && access.each().all(|entry| {
                let fields: Vec<&str> = entry.split(';').collect();
                fields.len() == 6 && fields[0] == "A" && known(fields[5])
            })
    }
}

/// A directory at `path`, private in the call that makes it.
pub fn make_private(path: &Path, me: &Me) -> io::Result<()> {
    let descriptor = descriptor(&private_list(&me.sid, "OICI"))?;
    let attributes = Attributes {
        length: size_of::<Attributes>() as u32,
        descriptor: descriptor.0,
        inherit: 0,
    };
    let path = wide(path.as_os_str());
    // SAFETY: a NUL-terminated path, and attributes that live as long as the call.
    worked(unsafe { CreateDirectoryW(path.as_ptr(), &attributes) })
}

/// `path` with every link above it resolved, which leads to the directory held.
pub fn real(path: &Path, held: &Held) -> io::Result<PathBuf> {
    let real = path.canonicalize()?;
    if owned::identity(&real)? != held.identity {
        return Err(io::Error::other("it changed while it was being opened"));
    }
    Ok(real)
}

/// (Whose a directory is says nothing here of who may write into it; a private one is checked
/// by `narrow`.)
pub fn is_mine(_: &Folder) -> io::Result<bool> {
    Ok(true)
}

/// The directory, and every ordinary file in it, given to the three alone.
pub fn narrow(folder: &Folder) -> io::Result<()> {
    narrow_one(&folder.real, &folder.me, true)?;
    for name in names(folder)? {
        narrow_one(&folder.real.join(name), &folder.me, false)?;
    }
    Ok(())
}

fn narrow_one(path: &Path, me: &Me, directory: bool) -> io::Result<()> {
    let open = file::open_for(path, READ_CONTROL | WRITE_DAC | file::FILE_READ_ATTRIBUTES)?;
    if !directory && file::information(&open)?.attributes & NOT_ORDINARY != 0 {
        return Ok(());
    }
    let private = || read(&open).map(|found| me.alone(&found) && (found.1.protected || !directory));
    if !private()? {
        let list = private_list(&me.sid, if directory { "OICI" } else { "" });
        write(&open, true, list.trim_start_matches("D:P"))?;
        if !private()? {
            return Err(io::Error::other("it cannot be made private"));
        }
    }
    Ok(())
}

/// The ordinary file `name`, opened to be read, or what is there instead.
pub fn open(folder: &Folder, name: &OsStr) -> io::Result<Result<File, Found>> {
    let open = match file::open_for(&folder.real.join(name), GENERIC_READ) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Err(Found::Nothing));
        }
        open => open?,
    };
    let attributes = file::information(&open)?.attributes;
    Ok(if attributes & file::REPARSE_POINT != 0 {
        Err(Found::Link)
    } else if attributes & file::DIRECTORY != 0 {
        Err(Found::Other("is not an ordinary file"))
    } else {
        Ok(open)
    })
}

pub fn mode(_: &Metadata) -> u32 {
    0
}

pub fn access(open: &File) -> io::Result<Access> {
    read(open).map(|(_, access)| access)
}

/// (`create_new` does not follow a link that is there: std 1.100.1.)
pub fn create(folder: &Folder, name: &OsStr) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .access_mode(GENERIC_WRITE | READ_CONTROL | WRITE_DAC)
        .open(folder.real.join(name))
}

/// A new file has what its directory passes on. One that takes the place of another gets that
/// one's own entries too, but in a private directory.
pub fn dress(folder: &Folder, open: &File, was: &Found, _: u32) -> io::Result<()> {
    let Found::File(seen) = was else {
        return Ok(());
    };
    if folder.private || access(open)? == seen.access {
        return Ok(());
    }
    let own: String = seen
        .access
        .each()
        .filter(|entry| {
            !entry
                .split(';')
                .nth(1)
                .is_some_and(|flags| flags.contains("ID"))
        })
        .map(|entry| format!("({entry})"))
        .collect();
    write(open, seen.access.protected, &own)
}

pub fn is_dressed(folder: &Folder, open: &File, was: &Found, _: u32) -> io::Result<bool> {
    let now = read(open)?;
    Ok(match was {
        _ if folder.private => folder.me.alone(&now),
        Found::File(seen) => now.1 == seen.access,
        _ => true,
    })
}

/// The new file put in place in one step, by a move that says whether it may replace. It does
/// not return before the move is on the disk (`MOVEFILE_WRITE_THROUGH`).
pub fn place(folder: &Folder, new: &OsStr, name: &OsStr, over: bool) -> io::Result<()> {
    const REPLACE_EXISTING: u32 = 0x1;
    const WRITE_THROUGH: u32 = 0x8;
    let path = |name| wide(folder.real.join(name).as_os_str());
    let (from, to) = (path(new), path(name));
    let flags = WRITE_THROUGH | if over { REPLACE_EXISTING } else { 0 };
    // SAFETY: two NUL-terminated paths.
    worked(unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) })
}

pub fn flush(_: &Folder) -> io::Result<()> {
    Ok(())
}

/// "Access denied" and "sharing violation": what a scanner's hold on a file looks like.
pub fn is_held(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32))
}

pub fn identity(folder: &Folder, name: &OsStr) -> io::Result<Identity> {
    owned::identity(&folder.real.join(name))
}

pub fn names(folder: &Folder) -> io::Result<Vec<OsString>> {
    std::fs::read_dir(&folder.real)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

/// (Not through a handle of ours: a file whose list lets nobody in cannot be opened, and is still
/// removed so, by the right to delete what is in the directory. No link is followed.)
pub fn remove(folder: &Folder, name: &OsStr) -> io::Result<bool> {
    let path = folder.real.join(name);
    let attributes = match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        meta => meta?.file_attributes(),
    };
    let ordinary = attributes & NOT_ORDINARY == 0;
    if ordinary {
        std::fs::remove_file(path)?;
    }
    Ok(ordinary)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How lists are read, whatever this machine's own look like.
    #[test]
    fn a_list_is_read_as_it_is_written() {
        let me = Me {
            sid: "S-1-5-21-1".into(),
            spelled: ["SY", "BA", "S-1-5-21-1"].map(String::from).into(),
        };
        let alone = |text: &str| parse(text).map(|found| me.alone(&found));
        let list = private_list(&me.sid, "OICI");
        assert_eq!(alone(&format!("O:BA{list}")), Some(true));
        assert_eq!(alone(&format!("O:S-1-5-21-1{list}")), Some(true));
        assert_eq!(alone("O:SYD:AI(A;ID;FA;;;SY)"), Some(true));
        assert_eq!(alone("O:SYD:P"), Some(true));
        for wider in [
            "O:S-1-5-21-2D:(A;;FA;;;SY)",
            "O:SYD:(A;;FA;;;SY)(A;ID;FR;;;WD)",
            "O:SYD:(D;;FA;;;SY)",
            "O:SYD:(XA;;FA;;;SY;(@User.a==1))",
            "O:SYD:(OA;;FA;;;SY)",
        ] {
            assert_eq!(alone(wider), Some(false), "{wider}");
        }
        for unknown in ["O:SYD:NO_ACCESS_CONTROL", "O:SY", "D:(A;;FA;;;SY)", ""] {
            assert_eq!(alone(unknown), None, "{unknown}");
        }
        let protected = |text: &str| parse(text).unwrap().1.protected;
        assert!(protected("O:SYD:PAI(A;;FA;;;SY)") && protected("O:SYD:P"));
        assert!(!protected("O:SYD:AI(A;;FA;;;SY)") && !protected("O:SYD:(A;;FA;;;SY)"));
    }

    /// The file that is there has a list that cannot be given to the new one.
    #[test]
    fn a_list_that_cannot_be_kept_stops_the_replacement() {
        let scratch = owned::OwnedDir::make("ws-folder-list-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("file"), "old").unwrap();
        // One that Windows does not take, and one that it takes and then shows as another (which
        // lets nobody in: the temporary file must go all the same).
        for entries in ["(A;;FA;;;nobody)", "(A;ID;FA;;;WD)"] {
            let Found::File(mut was) = folder.look("file", 100).unwrap() else {
                panic!("no file");
            };
            was.access = Access {
                protected: true,
                entries: entries.into(),
            };
            let answer =
                folder.replace("file", &Found::File(was), b"new", 0o600, &mut |stage, _| {
                    assert!(stage == super::super::Stage::Made, "it was written");
                    Ok(())
                });
            assert!(answer.is_err(), "{entries}");
            assert_eq!(folder.names().unwrap(), ["file"], "{entries}");
            assert_eq!(std::fs::read(scratch.path().join("file")).unwrap(), b"old");
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }

    #[test]
    fn the_user_is_one_of_three() {
        let me = me().unwrap();
        assert!(me.sid.starts_with("S-1-"));
        assert_eq!(me.spelled.len(), 3);
        assert_eq!(me.spelled[..2], ["SY", "BA"]);
    }
}
