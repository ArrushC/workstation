//! What `folder` asks of Windows. Everything goes by a path that has no link in it, in a
//! directory that nobody can rename or delete while it is held. Who may read a file is its
//! access list, read and written as text (SDDL) and always read back.
//!
//! A file that replaces another has its access list, and an error is all there is where it
//! cannot have it, or where it would not be encrypted as that one is. Every new file's owner is
//! the user. (A file that another program made in an elevated prompt can be the administrators':
//! then an entry that the directory passes on to each file's owner names another in it, and it
//! cannot be replaced.) Its creation time and its attributes (hidden, say) are those of a new
//! file. What it would have lost is told before (`extra`).
//!
//! **What is not looked for.** Audit entries: to read them takes a privilege, and none is asked
//! for. Resource attributes and central policies, which a domain gives. And NTFS's extended
//! attributes, which WSL and Windows' own code integrity use. A new file has none of them.
//!
//! **What lasts.** A new file's content is flushed (`FlushFileBuffers`) before the step that puts
//! it in place, and that step is made through a handle opened to write through, for which it is
//! documented that NTFS flushes the rename too (`CreateFileW`, "Caching Behavior"). Nothing is
//! documented so for another file system, and nothing is claimed here of the disk's own cache, of
//! any other file, or of the order in which files on two volumes reach their disks.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{File, Metadata};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, GENERIC_READ, GENERIC_WRITE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
    LABEL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    SECURITY_ATTRIBUTES, TokenUser, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_ENCRYPTED, FILE_FLAG_WRITE_THROUGH,
    FileStreamInfo, GetFileInformationByHandleEx, READ_CONTROL, WRITE_DAC,
};
use windows_sys::Win32::System::SystemServices::MAXIMUM_ALLOWED;

use super::{Extra, Folder, Found, LINKED, NOT_ORDINARY, SOMEONE_ELSES, Seen, above, is_absent};
use crate::core::owned::{self, Held, Identity, windows as file};

/// What an ordinary file has none of.
const KIND: u32 = file::REPARSE_POINT | file::DIRECTORY;
const OWNER_AND_LIST: u32 = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;

/// For what is to have this descriptor. (Where that has no list, it is the one that the
/// directory passes on.)
fn attributes(descriptor: &Local) -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    }
}

/// Memory the system allocated for an answer (or null, which is freed as nothing).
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
            SDDL_REVISION_1,
            made,
            null_mut(),
        )
    })
}

/// Who may do what with a file: whether its list is cut off from its directory's, and the
/// entries, as Windows writes them; the same of its integrity label. And whether it is encrypted
/// for its user on the disk.
#[derive(PartialEq)]
pub struct Access {
    protected: bool,
    entries: String,
    label: String,
    encrypted: bool,
}

impl Access {
    fn each(&self) -> impl Iterator<Item = &str> {
        each(&self.entries)
    }
}

impl Seen {
    pub fn is_encrypted(&self) -> bool {
        self.access.encrypted
    }
}

/// The entries, without their parentheses. (One with parentheses inside, a condition, is taken
/// apart wrongly: then nothing that is made of the parts equals the list.)
fn each(entries: &str) -> impl Iterator<Item = &str> {
    let entries = entries.trim_start_matches('(').trim_end_matches(')');
    entries.split(")(").filter(|entry| !entry.is_empty())
}

/// Whether an entry comes from the directory.
fn is_inherited(entry: &str) -> bool {
    let flags = entry.split(';').nth(1);
    flags.is_some_and(|flags| flags.contains("ID"))
}

/// `what` of a descriptor, as text.
fn text(descriptor: &Local, what: u32) -> io::Result<String> {
    // SAFETY: a valid descriptor, and a pointer the call fills.
    let text = Local::from(|text| unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            what,
            text.cast(),
            null_mut(),
        )
    });
    text.map(|text| text.text())
}

/// The owner and the list of a descriptor. One that has no list lets everybody do everything,
/// and is an error here.
fn parts(descriptor: &Local) -> io::Result<(String, Access)> {
    let text = text(descriptor, OWNER_AND_LIST)?;
    parse(&text).ok_or_else(|| io::Error::other("it has no access list"))
}

/// `O:<owner>D:<flags><entries>`.
fn parse(text: &str) -> Option<(String, Access)> {
    let (owner, list) = text.strip_prefix("O:")?.split_once("D:")?;
    let (flags, entries) = list.split_at(list.find('(').unwrap_or(list.len()));
    let access = Access {
        protected: flags.contains('P'),
        entries: entries.to_owned(),
        label: String::new(),
        encrypted: false,
    };
    (!flags.contains("NO_ACCESS_CONTROL")).then(|| (owner.to_owned(), access))
}

/// Whose an open file or directory is, and its access. The label is asked for by itself: in one
/// call with the list Windows does not work out which entries were inherited, and leaves those
/// that do not say so as if they were the file's own.
pub fn read(open: &File) -> io::Result<(String, Access)> {
    let (owner, mut access) = parts(&security(open, OWNER_AND_LIST)?)?;
    let label = security(open, LABEL_SECURITY_INFORMATION)?;
    let label = text(&label, LABEL_SECURITY_INFORMATION)?;
    access.label = label.find('(').map_or("", |at| &label[at..]).to_owned();
    access.encrypted = file::information(open)?.attributes & FILE_ATTRIBUTE_ENCRYPTED != 0;
    Ok((owner, access))
}

fn security(open: &File, what: u32) -> io::Result<Local> {
    let mut found = null_mut();
    // SAFETY: a handle held open, and a pointer the call fills; what is not wanted is null.
    let failed = unsafe {
        GetSecurityInfo(
            open.as_raw_handle().cast(),
            SE_FILE_OBJECT,
            what,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut found,
        )
    };
    if failed != 0 {
        return Err(io::Error::from_raw_os_error(failed as i32));
    }
    Ok(Local(found))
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
    // (No list at all would let everybody do everything.)
    if present == 0 || list.is_null() {
        return Err(io::Error::other("there is no list to give it"));
    }
    let what = match protected {
        true => DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
        false => DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    // SAFETY: a handle held open, and a list that lives as long as its descriptor.
    let failed = unsafe {
        SetSecurityInfo(
            open.as_raw_handle().cast(),
            SE_FILE_OBJECT,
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
    // SAFETY: -4 is the process's own token (`GetCurrentProcessToken`), and the buffer is as
    // long as said.
    worked(unsafe {
        GetTokenInformation(
            -4isize as *mut c_void,
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut 0,
        )
    })?;
    // SAFETY: the call wrote the pointer first, and to a SID in the same buffer.
    let sid = Local::from(|text| unsafe {
        ConvertSidToStringSidW(*user.as_ptr().cast::<*mut c_void>(), text.cast())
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
    fn is_known(&self, account: &str) -> bool {
        self.spelled.iter().any(|spelled| spelled == account)
    }

    /// Whether nobody but the three owns it or is let in.
    fn alone(&self, (owner, access): &(String, Access)) -> bool {
        self.is_known(owner)
            && access.each().all(|entry| {
                let fields: Vec<&str> = entry.split(';').collect();
                fields.len() == 6 && fields[0] == "A" && self.is_known(fields[5])
            })
    }

    /// Whether a directory is private, and so will be what the user makes in it.
    fn alone_in(&self, found: &(String, Access)) -> bool {
        let mine = |entry: &str| entry.strip_prefix("A;OICI;FA;;;") == Some(&self.spelled[2]);
        found.1.protected && self.alone(found) && found.1.each().any(mine)
    }
}

/// A directory at `path`, private in the call that makes it, or put right when it is there.
/// (One that does not let its user in at all cannot be opened for that, and is an error.)
///
/// That a new one has its name is not flushed: Windows documents no call for it. If a power cut
/// takes the name, what was put into the directory is gone with it, and to the next run it is one
/// that was never made.
pub fn make_private(path: &Path, me: &Me) -> io::Result<()> {
    // (A path that is resolved may be longer than 260 characters.)
    let path = &match path.file_name() {
        Some(name) => above(path).canonicalize()?.join(name),
        None => path.to_path_buf(),
    };
    let descriptor = descriptor(&private_list(&me.sid, "OICI"))?;
    let wide = wide(path.as_os_str());
    // SAFETY: a NUL-terminated path, and attributes whose descriptor outlives the call.
    match worked(unsafe { CreateDirectoryW(wide.as_ptr(), &attributes(&descriptor)) }) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            // (Looked at first: to change it asks for a handle that may delete it too, which
            // whoever is in it, or holds it, refuses. For that reason also before it is held.)
            if me.alone_in(&read(&file::open_for(path, READ_CONTROL)?)?) {
                return Ok(());
            }
            narrow_at(path, me, true)
        }
        made => made,
    }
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
/// by `keep_private`. An ordinary profile belongs to the system as often as to its user: the home
/// of another account is not told by that, and is not refused.)
pub fn is_mine(_: &Folder) -> io::Result<bool> {
    Ok(true)
}

/// Whether the directory that is held is the three's alone (`make_private` has seen to it).
pub fn keep_private(folder: &Folder) -> io::Result<()> {
    let open = file::open_for(&folder.real, READ_CONTROL)?;
    if folder.me.alone_in(&read(&open)?) {
        return Ok(());
    }
    Err(io::Error::other(NOT_PRIVATE))
}

const NOT_PRIVATE: &str = "it cannot be made private";

/// The path of `name` in the directory that is held. (That one can be made a junction where it
/// is as long as it is empty, held or not: with a file of ours in it, no more.)
fn at(folder: &Folder, name: &OsStr) -> io::Result<PathBuf> {
    if file::information(&folder.held.dir)?.attributes & file::REPARSE_POINT != 0 {
        return Err(io::Error::other("its directory has become a link"));
    }
    Ok(folder.real.join(name))
}

/// The ordinary file `name` given to the three alone, if it is not.
pub fn narrow(folder: &Folder, name: &OsStr) -> io::Result<()> {
    match narrow_at(&at(folder, name)?, &folder.me, false) {
        Err(error) if is_absent(&error) => Ok(()),
        done => done,
    }
}

/// A file, or a directory, whose new list is not passed on to what is in it: other names of
/// that would change too. (`SetSecurityInfo` does not for a handle opened for the maximum
/// allowed.)
fn narrow_at(path: &Path, me: &Me, directory: bool) -> io::Result<()> {
    let (access, kind, flags) = if directory {
        (MAXIMUM_ALLOWED, file::DIRECTORY, "OICI")
    } else {
        (READ_CONTROL | WRITE_DAC, 0, "")
    };
    let open = file::open_for(path, access | file::FILE_READ_ATTRIBUTES)?;
    let info = file::information(&open)?;
    if info.attributes & KIND != kind {
        return Ok(());
    }
    let is_private = |found: &_| match directory {
        true => me.alone_in(found),
        false => me.alone(found),
    };
    let found = read(&open)?;
    if is_private(&found) {
        return Ok(());
    }
    if !me.is_known(&found.0) {
        return Err(io::Error::other(SOMEONE_ELSES));
    }
    if !directory && info.links > 1 {
        return Err(io::Error::other(LINKED));
    }
    let list = private_list(&me.sid, flags);
    write(&open, true, list.trim_start_matches("D:P"))?;
    if !is_private(&read(&open)?) {
        return Err(io::Error::other(NOT_PRIVATE));
    }
    Ok(())
}

/// The ordinary file `name`, opened to be read, or what is there instead. (Whose it is can only be
/// told of what can be read: with an ordinary list, who may not read a file may not ask that.)
pub fn open(folder: &Folder, name: &OsStr) -> io::Result<Result<File, Found>> {
    let open = match file::open_for(&at(folder, name)?, GENERIC_READ) {
        Err(error) if is_absent(&error) => return Ok(Err(Found::Nothing)),
        open => open?,
    };
    let attributes = file::information(&open)?.attributes;
    Ok(if attributes & file::REPARSE_POINT != 0 {
        Err(Found::Link)
    } else if attributes & file::DIRECTORY != 0 {
        Err(Found::Other(NOT_ORDINARY))
    } else if !folder.me.is_known(&read(&open)?.0) {
        Err(Found::Other(SOMEONE_ELSES))
    } else {
        Ok(open)
    })
}

pub fn mode(_: &Metadata) -> u32 {
    0
}

pub fn has_other_names(_: &File) -> io::Result<bool> {
    Ok(false)
}

pub fn access(open: &File) -> io::Result<Access> {
    read(open).map(|(_, access)| access)
}

/// What a new file in the place of this one would not have.
pub fn extra(_: &Folder, open: &File, access: &Access) -> io::Result<Option<Extra>> {
    if !each(&access.label).all(is_inherited) {
        return Ok(Some(Extra::Label));
    }
    // `FILE_STREAM_INFO`: how far behind it the next one is, its name's length, its size twice,
    // and its name. The first is the content itself, which there is room for, and no more.
    let mut first = [0u64; 8];
    // SAFETY: a handle held open, and a buffer of the length said.
    let asked = worked(unsafe {
        GetFileInformationByHandleEx(
            open.as_raw_handle().cast(),
            FileStreamInfo,
            first.as_mut_ptr().cast(),
            size_of_val(&first) as u32,
        )
    });
    let has_another = match asked {
        Err(error) if error.raw_os_error() == Some(ERROR_MORE_DATA as i32) => true,
        asked => asked.map(|()| first[0] as u32 != 0)?,
    };
    Ok(has_another.then_some(Extra::Streams))
}

/// A new file, to be written and read again, which has what its directory passes on. One that is
/// to take the place of another is private until it has that one's list: what a program may do
/// with a file is settled when it opens it, so nobody else may before.
///
/// It is the user's also in an elevated prompt, where the system would make it the
/// administrators': an entry for whoever makes a file would then name them, and the one that is
/// to replace this file, which is the user's, could not have its list.
///
/// What is done through it is written through, the step that puts it in place too (see above).
/// Everybody may open it as well, who shares it with a program that writes and deletes.
pub fn create(folder: &Folder, name: &OsStr, was: &Found) -> io::Result<File> {
    let sid = &folder.me.sid;
    let list = match was {
        Found::File(_) => private_list(sid, ""),
        _ => String::new(),
    };
    let descriptor = descriptor(&format!("O:{sid}{list}"))?;
    let path = wide(at(folder, name)?.as_os_str());
    // SAFETY: a NUL-terminated path, and attributes whose descriptor outlives the call.
    let made = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE | WRITE_DAC | file::DELETE,
            0x7,
            &attributes(&descriptor),
            CREATE_NEW,
            FILE_FLAG_WRITE_THROUGH | file::FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if made.addr() == usize::MAX {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a handle that was just opened, and is nobody else's.
    Ok(unsafe { File::from_raw_handle(made.cast()) })
}

/// The new file given the list it is to have: that of the file whose place it takes, its own
/// entries and what the directory passes on; but in a private directory it stays private.
pub fn dress(folder: &Folder, open: &File, was: &Found, _: u32) -> io::Result<()> {
    // (Looked at again: now the new file is in it, or in what it leads to.)
    at(folder, OsStr::new(""))?;
    let Found::File(seen) = was else {
        return Ok(());
    };
    if folder.private {
        return Ok(());
    }
    let own = seen.access.each().filter(|entry| !is_inherited(entry));
    let own: String = own.map(|entry| format!("({entry})")).collect();
    write(open, seen.access.protected, &own)
}

/// What the new file has otherwise than it has to, as the end of a sentence: than the one whose
/// place it takes, or in a private directory than the user's alone. Why it has is not known here
/// (a file that was moved, another owner, a fault of ours), so nobody is told to change anything.
pub fn lacks(folder: &Folder, new: &(String, Access), was: &Found, _: u32) -> Option<&'static str> {
    let now = &new.1;
    let seen = match was {
        Found::File(seen) => Some(&seen.access),
        _ => None,
    };
    // (In a directory that is encrypted, the new one is.)
    let is_asked = folder.encrypted.get() || seen.is_some_and(|seen| seen.encrypted);
    if is_asked && !now.encrypted {
        return Some(IN_THE_CLEAR);
    }
    if folder.private {
        return (!folder.me.alone(new)).then_some("is not yours alone");
    }
    let seen = seen?;
    let own = |access: &Access| {
        let own = access.each().filter(|entry| !is_inherited(entry));
        own.map(str::to_owned).collect::<Vec<_>>()
    };
    if seen.protected && !now.protected {
        Some("inherits its directory's permissions, and the one there does not")
    } else if seen.protected != now.protected {
        Some("does not inherit its directory's permissions, and the one there does")
    } else if own(seen) != own(now) {
        Some("does not get the permissions that were given to the one there itself")
    } else if seen.entries != now.entries {
        Some("does not inherit the same permissions as the one there has inherited")
    } else if seen.label != now.label {
        Some("does not get the integrity label that the one there has")
    } else {
        None
    }
}

/// Of what is to be encrypted.
const IN_THE_CLEAR: &str = "is not encrypted on the disk, and what is to be in it was";

/// How to see what a file has, which changes nothing.
pub fn shown_by(what: &str) -> &'static str {
    match what {
        IN_THE_CLEAR => {
            "`cipher /c` shows that of a file and of its directory, which a new file goes by; \
             what is to change is yours to decide"
        }
        _ => {
            "`icacls` shows the permissions of a file and those that its directory passes on, and \
             in PowerShell `(Get-Acl <file>).Owner` whose it is; if they are as they should be, \
             the fault is in ws"
        }
    }
}

/// The new file put in place in one step, through its handle.
pub fn place(folder: &Folder, open: &File, _: &str, name: &str, over: bool) -> io::Result<()> {
    file::rename(open, &at(folder, name.as_ref())?, over)
}

/// The new file removed, through its handle: it needs no access that its list may refuse.
pub fn discard(_: &Folder, open: &File, _: &str) -> io::Result<()> {
    file::delete(open)
}

/// (The step was written through: `create`.)
pub fn flush(_: &Folder) -> io::Result<()> {
    Ok(())
}

/// "Access denied", a "sharing" or "lock violation", and "a user-mapped section open": what a
/// scanner's hold on a file looks like.
pub fn is_held(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 33 | 1224))
}

pub fn identity(folder: &Folder, name: &OsStr) -> io::Result<Identity> {
    owned::identity(&at(folder, name)?)
}

pub fn names(folder: &Folder) -> io::Result<Vec<OsString>> {
    // (Not those in what an empty one has been made to lead to; one that is made so between the
    // two steps is not seen. Names are all that would come from there: whatever is done with one
    // looks again.)
    at(folder, OsStr::new(""))?;
    std::fs::read_dir(&folder.real)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

/// (By the right to delete what is in the directory. No link is followed.)
pub fn remove(folder: &Folder, name: &OsStr) -> io::Result<bool> {
    let path = at(folder, name)?;
    let attributes = match path.symlink_metadata() {
        Err(error) if is_absent(&error) => return Ok(false),
        meta => meta?.file_attributes(),
    };
    let ordinary = attributes & KIND == 0;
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
        // A directory: cut off from the one above it, and passed on to what the user makes.
        let in_it = |list: &str| me.alone_in(&parse(&format!("O:BA{list}")).unwrap());
        assert!(in_it(&list));
        assert!(!in_it(&private_list(&me.sid, "")));
        assert!(!in_it("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"));
        assert!(!in_it("D:P(A;OICI;FR;;;S-1-5-21-1)"));
        assert!(!in_it(&list.replacen("D:P", "D:AI", 1)));
        assert!(!in_it(&format!("{list}(A;OICI;FR;;;WD)")));
        for unknown in ["O:SYD:NO_ACCESS_CONTROL", "O:SY", "D:(A;;FA;;;SY)", ""] {
            assert_eq!(alone(unknown), None, "{unknown}");
        }
        let protected = |text: &str| parse(text).unwrap().1.protected;
        assert!(protected("O:SYD:PAI(A;;FA;;;SY)") && protected("O:SYD:P"));
        assert!(!protected("O:SYD:AI(A;;FA;;;SY)") && !protected("O:SYD:(A;;FA;;;SY)"));
    }

    /// A label that a directory passes on is an ordinary one; one of the file's own is not.
    #[test]
    fn an_entry_says_whether_it_was_inherited() {
        for (label, own) in [
            ("", false),
            ("(ML;ID;NW;;;LW)", false),
            ("(ML;OICIID;NW;;;LW)", false),
            ("(ML;;NW;;;LW)", true),
            ("(ML;OICI;NW;;;ME)", true),
        ] {
            assert_eq!(!each(label).all(is_inherited), own, "{label}");
        }
    }

    /// What the system says of an open file when it is asked for `what`, and for no more.
    fn asked(open: &File, what: u32) -> String {
        let mut found = null_mut();
        // SAFETY: a handle held open, and a pointer the call fills; what is not wanted is null.
        let failed = unsafe {
            GetSecurityInfo(
                open.as_raw_handle().cast(),
                SE_FILE_OBJECT,
                what,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut found,
            )
        };
        assert_eq!(failed, 0, "{what:#x}");
        let found = Local(found);
        // SAFETY: a valid descriptor, and a pointer the call fills.
        let text = Local::from(|text| unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                found.0,
                SDDL_REVISION_1,
                what,
                text.cast(),
                null_mut(),
            )
        });
        text.unwrap().text()
    }

    /// `O:<owner>D:<flags><entries>S:<flags><label>`, by what a comparison can find different.
    fn properties(text: &str) -> [(&'static str, String); 6] {
        let (text, label) = text.split_once("S:").unwrap_or((text, ""));
        let (owner, list) = text.split_once("D:").unwrap();
        let (flags, entries) = list.split_at(list.find('(').unwrap_or(list.len()));
        let those = |inherited: bool| {
            let those = each(entries).filter(|entry| is_inherited(entry) == inherited);
            those.collect::<Vec<_>>().join(" ")
        };
        [
            ("owner", owner.to_owned()),
            ("cut off", flags.contains('P').to_string()),
            ("other flags", flags.replace('P', "")),
            ("own entries", those(false)),
            ("inherited entries", those(true)),
            ("label", label.to_owned()),
        ]
    }

    /// Which entries a file inherited is worked out by the system's reader, where the file does
    /// not say it itself (CI's temporary directory passes such on). That must not depend on what
    /// else is asked for: each file is asked for its label with the rest and by itself.
    #[test]
    fn a_list_is_read_as_if_nothing_else_were_asked_for() {
        let scratch = owned::OwnedDir::make("ws-folder-read-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        let cases: [(&str, &[&str]); 5] = [
            ("written", &[]),
            ("reset", &["/reset"]),
            ("own entry", &["/grant", "*S-1-5-32-545:(R)"]),
            ("cut off", &["/inheritance:d"]),
            ("label", &["/setintegritylevel", "L"]),
        ];
        for (name, change) in cases {
            let file = scratch.path().join(name);
            std::fs::write(&file, "old").unwrap();
            if !change.is_empty() {
                let mut tool = std::process::Command::new("icacls");
                let run = tool.arg(&file).args(change).output().unwrap();
                assert!(run.status.success(), "{name}: {run:?}");
            }
        }
        // What is made to take the place of the first.
        let was = folder.look("written", 100).unwrap();
        let made = create(&folder, "made".as_ref(), &was).unwrap();
        dress(&folder, &made, &was, 0).unwrap();
        let mut said = String::new();
        let mut wrong = Vec::new();
        for name in cases.map(|(name, _)| name).into_iter().chain(["made"]) {
            let open = file::open_for(&scratch.path().join(name), READ_CONTROL).unwrap();
            let together = asked(&open, OWNER_AND_LIST | LABEL_SECURITY_INFORMATION);
            let apart = asked(&open, OWNER_AND_LIST) + &asked(&open, LABEL_SECURITY_INFORMATION);
            for ((what, together), (_, apart)) in
                properties(&together).into_iter().zip(properties(&apart))
            {
                let differs = if together == apart { "" } else { " DIFFERS" };
                said += &format!("{name}, {what}:{differs}\n  {together:?}\n  {apart:?}\n");
            }
            let (owner, access) = read(&open).unwrap();
            let label = asked(&open, LABEL_SECURITY_INFORMATION);
            let label = label.find('(').map_or("", |at| &label[at..]).to_owned();
            let (owner_apart, mut list_apart) = parse(&asked(&open, OWNER_AND_LIST)).unwrap();
            (list_apart.label, list_apart.encrypted) = (label, access.encrypted);
            if owner != owner_apart || access != list_apart {
                wrong.push(name);
            }
        }
        discard(&folder, &made, "made").unwrap();
        assert!(
            wrong.is_empty(),
            "{wrong:?}, with the label and without:\n{said}"
        );
        drop((folder, made));
        assert!(scratch.remove().complete());
    }

    /// Each thing that can differ, by itself: it stops the replacement and is named, in words
    /// that tell nobody to change anything.
    #[test]
    fn what_a_new_file_lacks_is_named() {
        let scratch = owned::OwnedDir::make("ws-folder-lacks-").unwrap();
        let mut folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("file"), "old").unwrap();
        let list = |text: &str, label: &str, encrypted| Access {
            label: label.to_owned(),
            encrypted,
            ..parse(text).unwrap().1
        };
        let plain = "O:SYD:AI(A;;FR;;;WD)(A;ID;FA;;;SY)";
        let same = || list(plain, "(ML;ID;NW;;;LW)", false);
        let cases = [
            (list(plain, "(ML;ID;NW;;;LW)", true), "encrypted"),
            (
                list(&plain.replace("AI", "PAI"), "(ML;ID;NW;;;LW)", false),
                "and the one there does not",
            ),
            (
                list(&plain.replace("FR", "FA"), "(ML;ID;NW;;;LW)", false),
                "given to the one there itself",
            ),
            (
                list(&plain.replace("SY)", "BA)"), "(ML;ID;NW;;;LW)", false),
                "has inherited",
            ),
            // (The same entries in another order let others in, where one of them refuses.)
            (
                list(
                    "O:SYD:AI(A;ID;FA;;;SY)(A;;FR;;;WD)",
                    "(ML;ID;NW;;;LW)",
                    false,
                ),
                "has inherited",
            ),
            (list(plain, "", false), "integrity label"),
        ];
        let mut lacks = |private, was: Access, now: Access| {
            folder.private = private;
            let Found::File(mut seen) = folder.look("file", 100).unwrap() else {
                panic!("no file");
            };
            seen.access = was;
            lacks(&folder, &("SY".to_owned(), now), &Found::File(seen), 0)
        };
        assert_eq!(lacks(false, same(), same()), None);
        for (was, named) in cases {
            let is_encrypted = was.encrypted;
            let said = lacks(false, was, same()).expect(named);
            assert!(said.contains(named), "{named}: {said}");
            // (In a private directory only these two count: it is not to be as it was.)
            let alone = || list("O:SYD:P(A;;FA;;;SY)", "", false);
            let was = list(plain, "", is_encrypted);
            assert_eq!(lacks(true, was, alone()).is_some(), is_encrypted, "{named}");
        }
        let cut_off = list(&plain.replace("AI", "PAI"), "(ML;ID;NW;;;LW)", false);
        assert!(
            lacks(false, same(), cut_off)
                .unwrap()
                .contains("does not inherit its")
        );
        assert!(lacks(true, same(), same()).unwrap().contains("yours alone"));
        for change in ["/reset", "/setowner", "/grant", "takeown", "/e", "/d"] {
            assert!(!shown_by(IN_THE_CLEAR).contains(change) && !shown_by("").contains(change));
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// Where what is made has to be encrypted, that is asked of each new file, also where there was
    /// none before and where the directory is private. What is said names the file, and what
    /// shows it.
    #[test]
    fn a_new_file_in_the_clear_is_not_written() {
        let scratch = owned::OwnedDir::make("ws-folder-clear-").unwrap();
        let mut folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("there"), "old").unwrap();
        for (name, private) in [("new", false), ("new", true), ("there", false)] {
            folder.private = private;
            folder.encrypted.set(true);
            let was = folder.look(name, 100).unwrap();
            let answer = folder.replace(name, &was, b"new", 0o600, &mut |stage, _| {
                assert!(stage == super::super::Stage::Made, "it was written");
                Ok(())
            });
            let why = answer.expect_err(name).to_string();
            let shown = scratch.path().join(name).display().to_string();
            for part in [&shown[..], "is not encrypted", "cipher"] {
                assert!(why.contains(part), "{part}: {why}");
            }
            for part in ["icacls", "Get-Acl", "fault is in ws", "cipher /e"] {
                assert!(!why.contains(part), "{part}: {why}");
            }
            assert_eq!(folder.names().unwrap(), ["there"], "{name}");
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// The file that is there has a list that cannot be given to the new one.
    #[test]
    fn a_list_that_cannot_be_kept_stops_the_replacement() {
        let scratch = owned::OwnedDir::make("ws-folder-list-").unwrap();
        let mut folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("file"), "old").unwrap();
        // One that Windows does not take, one that it takes and then shows as another (which lets
        // nobody in: the temporary file must go all the same), one with a condition; and the one
        // it has, of a file that is encrypted.
        let condition = "(XA;;FR;;;WD;(@User.a==1))";
        for (entries, private) in [
            ("(A;;FA;;;nobody)", false),
            ("(A;ID;FA;;;WD)", false),
            (condition, false),
            ("its own", false),
            ("its own", true),
        ] {
            folder.private = private;
            let Found::File(mut was) = folder.look("file", 100).unwrap() else {
                panic!("no file");
            };
            if entries == "its own" {
                was.access.encrypted = true;
            } else {
                was.access.protected = true;
                was.access.entries = entries.into();
            }
            let answer =
                folder.replace("file", &Found::File(was), b"new", 0o600, &mut |stage, _| {
                    assert!(stage == super::super::Stage::Made, "it was written");
                    Ok(())
                });
            let why = answer.unwrap_err().to_string();
            // What is different is named. Nothing is to be done to the file before a person has
            // looked at why.
            let named = match (entries, private) {
                ("its own", _) => "encrypted",
                ("(A;ID;FA;;;WD)", _) => "inherited",
                _ => "",
            };
            assert!(why.contains(named), "{entries}: {why}");
            for change in ["/reset", "/setowner", "/grant", "takeown"] {
                assert!(!why.contains(change), "{entries}: {why}");
            }
            assert_eq!(folder.names().unwrap(), ["file"], "{entries}");
            assert_eq!(std::fs::read(scratch.path().join("file")).unwrap(), b"old");
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// Whoever opens the new file before it has the list of the one whose place it takes.
    #[test]
    fn a_new_file_lets_nobody_in_before_it_has_its_list() {
        let scratch = owned::OwnedDir::make("ws-folder-first-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        let dir = file::open_for(&folder.real, READ_CONTROL | WRITE_DAC).unwrap();
        write(&dir, false, "(A;OICI;FR;;;WD)").unwrap();
        std::fs::write(scratch.path().join("file"), "old").unwrap();
        let was = folder.look("file", 100).unwrap();
        // The control: where nothing was, a new file has what the directory passes on.
        for (name, was, alone) in [("a", &Found::Nothing, false), ("b", &was, true)] {
            let made = create(&folder, name.as_ref(), was).unwrap();
            let found = read(&made).unwrap();
            assert_eq!(folder.me.alone(&found), alone, "{name}");
            // (An entry for a file's owner, or for whoever made it, means the user then.)
            assert_eq!(found.0, folder.me.spelled[2], "{name}");
            discard(&folder, &made, name).unwrap();
        }
        assert_eq!(folder.names().unwrap(), ["file"]);
        drop((folder, dir));
        assert!(scratch.remove().complete());
    }

    /// (A test cannot make a file that is another user's, so it says who the user is.)
    #[test]
    fn what_is_someone_elses_is_not_narrowed() {
        let someone = || Me {
            sid: "S-1-5-21-1-2-3-4".into(),
            spelled: vec!["S-1-5-21-1-2-3-4".into(); 3],
        };
        let scratch = owned::OwnedDir::make("ws-folder-owner-").unwrap();
        // (Not the scratch directory itself: that is held, and cannot be opened to be narrowed.)
        let dir = scratch.path().join("dir");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("file");
        std::fs::write(&file, "theirs").unwrap();
        let list = |path: &Path| read(&file::open_for(path, READ_CONTROL).unwrap()).unwrap();
        let before = [&dir, &file].map(|path| list(path));
        let why = make_private(&dir, &someone()).unwrap_err();
        assert!(why.to_string().contains("another user"), "{why}");
        let mut folder = Folder::open(&dir).unwrap_or_else(|why| panic!("{why}"));
        folder.me = someone();
        folder.private = true;
        assert!(matches!(
            folder.look("file", 100).unwrap(),
            Found::Other(SOMEONE_ELSES)
        ));
        let why = folder.narrow("file").unwrap_err().to_string();
        assert!(why.contains(SOMEONE_ELSES), "{why}");
        assert!(keep_private(&folder).is_err());
        assert!([&dir, &file].map(|path| list(path)) == before);
        // A new file that cannot be the user's is not made (`ERROR_INVALID_OWNER`), and one that
        // turns out not to be the user's alone is not written into.
        let mine = me().unwrap().sid;
        for (sid, said) in [(someone().sid, "1307"), (mine, "was not written")] {
            folder.me.sid = sid;
            let error = folder
                .replace("new", &Found::Nothing, b"x", 0o600, &mut |stage, _| {
                    assert!(stage == super::super::Stage::Made, "it was written");
                    Ok(())
                })
                .unwrap_err();
            assert!(error.to_string().contains(said), "{error}");
            assert_eq!(folder.names().unwrap(), ["file"]);
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }

    #[test]
    fn a_hold_is_told_from_other_errors() {
        for code in 0..2000 {
            let is_one = [5, 32, 33, 1224].contains(&code);
            assert_eq!(
                is_held(&io::Error::from_raw_os_error(code)),
                is_one,
                "{code}"
            );
        }
        assert!(!is_held(&io::Error::other("no")));
    }

    /// The directory made a link just before the new file was made in it: the file is where that
    /// leads, and nothing is written into it.
    #[test]
    fn a_new_file_that_is_somewhere_else_is_not_written() {
        let scratch = owned::OwnedDir::make("ws-folder-away-").unwrap();
        let away = scratch.path().join("away");
        std::fs::create_dir(&away).unwrap();
        for private in [false, true] {
            let dir = scratch.path().join(if private { "private" } else { "dir" });
            std::fs::create_dir(&dir).unwrap();
            let mut folder = Folder::open(&dir).unwrap_or_else(|why| panic!("{why}"));
            folder.private = private;
            let made = File::create(away.join("new")).unwrap();
            dress(&folder, &made, &Found::Nothing, 0).unwrap();
            lead_away(&dir, &away);
            let why = dress(&folder, &made, &Found::Nothing, 0).unwrap_err();
            assert!(why.to_string().contains("become a link"), "{why}");
            drop((folder, made));
            std::fs::remove_dir(&dir).unwrap();
        }
        assert!(scratch.remove().complete());
    }

    /// The empty directory `dir`, held or not, made a junction to `to`.
    fn lead_away(dir: &Path, to: &Path) {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn DeviceIoControl(
                device: *mut c_void,
                code: u32,
                input: *const c_void,
                input_size: u32,
                output: *mut c_void,
                output_size: u32,
                returned: *mut u32,
                overlapped: *mut c_void,
            ) -> i32;
        }
        let to = to.to_str().unwrap().trim_start_matches(r"\\?\");
        let to: Vec<u16> = OsString::from(format!(r"\??\{to}")).encode_wide().collect();
        let length = to.len() as u16 * 2;
        // `REPARSE_DATA_BUFFER`: the tag of a mount point, the length of what follows, a reserved
        // field; where the target and the (empty) name to show are; both, each with its NUL.
        let mut buffer = 0xa000_0003u32.to_le_bytes().to_vec();
        for field in [length + 12, 0, 0, length, length + 2, 0] {
            buffer.extend(field.to_le_bytes());
        }
        for unit in to.into_iter().chain([0, 0]) {
            buffer.extend(unit.to_le_bytes());
        }
        let open = file::open_for(dir, GENERIC_WRITE).unwrap();
        // SAFETY: a handle held open, a buffer of the length said, and nothing asked back.
        worked(unsafe {
            DeviceIoControl(
                open.as_raw_handle().cast(),
                0x0009_00a4, // FSCTL_SET_REPARSE_POINT
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                null_mut(),
                0,
                &mut 0,
                null_mut(),
            )
        })
        .unwrap();
    }

    #[test]
    fn the_user_is_one_of_three() {
        let me = me().unwrap();
        assert!(me.sid.starts_with("S-1-"));
        assert_eq!(me.spelled.len(), 3);
        assert_eq!(me.spelled[..2], ["SY", "BA"]);
        assert!(!me.spelled[2].is_empty());
    }
}
