//! A directory held open, and files in it that are replaced only while they are exactly what
//! was seen (the design's 6.3 and 6.4).
//!
//! **The directory** is opened once, as itself (never through a link at its own name), and held:
//! on Unix everything is done relative to that descriptor, on Windows the handle lets nobody
//! rename or delete it, or a directory above it. **A file** is opened as itself too: a link, or
//! on Windows any reparse point, is seen as one and never followed.
//!
//! **A replacement** is written beside the file, in one made exclusively under a name nobody can
//! foresee, which has its access before it has content, and put in place in one step after one
//! more look at the file: over the file that was seen, or only where there is still nothing.
//! What another program writes to the file between that look and that step is lost (the design's
//! 6.4 accepts it). `Put` tells what failed before that step from what failed after it.
//!
//! **The new file stays open** until it is in place, and nothing else is put in place or removed
//! for it. That its bytes and its access are still what they were is seen right before the last
//! look at the file, not after it: reading them there would make the moment longer in which the
//! other file is lost. Windows moves and deletes it through its handle, whatever has its name.
//! A temporary file that could not be removed, or not be looked at, is named in `left`, and so is
//! one that is not removed because it may be the only whole file left (after a step that failed
//! when it had taken the old name away); one that another program gave another name cannot be.
//!
//! **What Unix leaves open.** It moves and removes by name, right after a look that finds the
//! name to be still that file; the look and the step are two calls. A program that has seen the
//! name, and may write to the directory, can put a file of its own there between them. Before the
//! step: that file takes the place of the one that was seen, which is lost but for the bytes in
//! `was`, and the answer is `Unsure`. Before a removal: that file is removed, and nothing says so.
//! It can do no more: it reads nothing of what was to be written that the mode asked for does not
//! let it read. Who may write to the directory is its user, root, and whoever its mode lets in:
//! `open` takes one that others may write to as it is. Each of them can also replace the file
//! itself.
//!
//! (A program file cannot be started on Linux while it is open to be written, and `Known` keeps
//! the new file so: for stage 3.2a, the first to put one in place.)
//!
//! **A private directory** (`open_private`) is `ws`'s own: it is made private, and what cannot
//! be is an error. A file in it is made private by name (`narrow`), so that the caller says
//! what follows when one cannot be; nothing else in it is touched.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::core::owned::{self, Held, Identity};
#[cfg(unix)]
use unix as system;

#[cfg(windows)]
use windows as system;

const LINKED: &str = "it has another name (a hard link), which would change with it";
/// What `Found::Other` and an error say of what is another account's, and of nothing else.
pub const SOMEONE_ELSES: &str = "belongs to another user";
const NOT_ORDINARY: &str = "is not an ordinary file";

/// How long a file that another program holds (a scanner, on Windows) is waited for.
const PATIENCE: Duration = Duration::from_secs(1);

/// Where a replacement is: its temporary file made, empty, with its access; written, before the
/// last look at the file; that look done, right before the step that puts it in place; put in
/// place, before that is flushed to the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Made,
    Written,
    Looked,
    Placed,
}

/// Which file one is that was seen or installed. On Unix it is kept open: the number of a file
/// that has gone is given to a new one. (Windows counts that in the number.)
#[derive(Debug)]
pub struct Known {
    identity: Identity,
    #[cfg(unix)]
    open: File,
}

impl Known {
    fn of(open: &File) -> io::Result<Known> {
        Ok(Known {
            identity: owned::identity_of_open(open)?,
            #[cfg(unix)]
            open: open.try_clone()?,
        })
    }
}

impl PartialEq for Known {
    fn eq(&self, other: &Known) -> bool {
        self.identity == other.identity
    }
}

/// An ordinary file as it was seen. It has no `Debug`: what is in it may be a person's.
#[derive(PartialEq)]
pub struct Seen {
    pub bytes: Vec<u8>,
    /// (0 on Windows.)
    pub mode: u32,
    pub read_only: bool,
    /// It has another name, a hard link, which changes with it where it is not replaced. (Not
    /// asked on Windows, where nothing is changed on the file that is there.)
    pub linked: bool,
    /// What a new file in its place would not have. (`replace` does not ask: the caller does.)
    pub extra: Option<Extra>,
    pub known: Known,
    access: system::Access,
}

/// What another program or a person has put on a file beside its content, and a new one does not
/// get from its directory. Only its kind is told, never its name or what is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    /// Windows: a named data stream, such as the mark of a download (`Zone.Identifier`).
    Streams,
    /// Windows: an integrity label of the file's own.
    Label,
    /// Unix: an extended attribute of the user's (`user.*`).
    Attributes,
    /// Unix: an entry for a user or a group by name in its access list.
    AccessList,
}

/// What has a name in a directory. `Other` says what it is, as the end of a sentence.
#[derive(PartialEq)]
pub enum Found {
    Nothing,
    File(Seen),
    /// A symbolic link; on Windows any reparse point.
    Link,
    Other(&'static str),
}

/// What became of a replacement, or of a mode's change. An error beside it means that nothing was
/// replaced (a file system may have made another mode of the one asked for).
#[derive(Debug)]
pub enum Put {
    /// This file is there now.
    Done(Known),
    /// The file is not what was seen: nothing was replaced.
    Changed,
    /// The caller stopped it, for this reason: nothing was replaced.
    Stopped(String),
    /// It was replaced, or may have been, and then this failed. This is the file that was to be
    /// there: it may not last a power cut, or something else may be there, or nothing
    /// (`still_leads_to` tells): then it is under its temporary name, if it has one still, which
    /// `left` says. What was there before is in `was` alone, unless the caller has kept it.
    Unsure(Known, io::Error),
}

impl Found {
    /// A file that is encrypted for its user on the disk (Windows).
    pub fn is_encrypted(&self) -> bool {
        matches!(self, Found::File(seen) if seen.is_encrypted())
    }
}

pub struct Folder {
    held: Held,
    path: PathBuf,
    /// Windows: `path` with every link on the way to it resolved.
    #[cfg(windows)]
    real: PathBuf,
    me: system::Me,
    private: bool,
    /// Windows: what is made here has to be encrypted for its user on the disk, which is seen of
    /// each new file before it has content. (What replaces a file that is encrypted has to be
    /// anyway.)
    pub encrypted: Cell<bool>,
    left: RefCell<Vec<String>>,
}

/// The temporary file of a replacement, removed when that ends, but for one that is `placed`: in
/// place, or not to be removed by its temporary name for another reason.
struct Temporary<'a> {
    folder: &'a Folder,
    name: &'a str,
    file: File,
    placed: bool,
}

impl Drop for Temporary<'_> {
    fn drop(&mut self) {
        if self.placed || system::discard(self.folder, &self.file, self.name).is_ok() {
            return;
        }
        // (Another program's file that has taken the name is not one of ours.)
        let ours = owned::identity_of_open(&self.file);
        if !matches!(
            ours.and_then(|ours| self.folder.is_there(self.name, ours)),
            Ok(false)
        ) {
            self.folder.left.borrow_mut().push(self.name.to_owned());
        }
    }
}

/// What the two names of a step lead to after it failed. (On Unix a new file can have both.)
struct After {
    /// `None`: that cannot be seen. `Some(None)`: to nothing.
    name: Option<Option<Identity>>,
    /// Whether the temporary one still leads to the new file; `None`: that cannot be seen.
    temporary: Option<bool>,
}

impl Temporary<'_> {
    /// The look after a step to `name` that failed. The new file is removed at the end only if it
    /// still has its temporary name; if that cannot be seen, it is named.
    fn after_a_failed_step(&mut self, name: &str, ours: Identity) -> After {
        let now = |name: &str| match system::identity(self.folder, name.as_ref()) {
            Err(error) if is_absent(&error) => Some(None),
            found => found.ok().map(Some),
        };
        let after = After {
            name: now(name),
            temporary: now(self.name).map(|now| now == Some(ours)),
        };
        // (Windows: one that another program has renamed is removed all the same, by its handle,
        // but not where nothing has the name: it can be the only whole file then.)
        let is_astray = cfg!(windows) && after.name.flatten().is_some_and(|now| now != ours);
        self.placed = after.temporary == Some(false) && !is_astray;
        if after.temporary.is_none() {
            self.stays();
        }
        after
    }

    /// It is not removed, and is named.
    fn stays(&mut self) {
        self.placed = true;
        self.folder.left.borrow_mut().push(self.name.to_owned());
    }
}

/// An error unless `is_ours`.
fn undisturbed(is_ours: bool) -> io::Result<()> {
    let why = "another program changed its temporary file, or took it away";
    is_ours.then_some(()).ok_or_else(|| io::Error::other(why))
}

/// No file has the name: not that the path, or a network, is not found, which std calls the
/// same. (`ENOENT` and `ERROR_FILE_NOT_FOUND` are both 2.)
pub fn is_absent(error: &io::Error) -> bool {
    error.raw_os_error() == Some(2)
}

/// The directory that `path` is in.
fn above(path: &Path) -> &Path {
    let above = path.parent().filter(|above| *above != Path::new(""));
    above.unwrap_or(Path::new("."))
}

/// An error if what `path` leads to, or would be made in, is on a file system that `ws` does not
/// know (`unix::UNDERSTOOD`), or cannot be asked. For what is made without a `Folder`. Only what
/// the system says is not there is taken to be absent, and then what it would be in is asked.
#[cfg(unix)]
pub fn is_understood(path: &Path) -> Result<(), String> {
    let mut there = path;
    let open = loop {
        match system::open_any(there) {
            Err(error) if is_absent(&error) && there != above(there) => there = above(there),
            open => break open,
        }
    };
    let is_understood = open.and_then(|open| system::is_understood(&open));
    is_understood.map_err(|error| format!("{}: {error}", there.display()))
}

/// An error if the directory that `path` leads to, links followed, is another account's, or
/// cannot be asked.
#[cfg(unix)]
pub fn is_the_users(path: &Path) -> Result<(), String> {
    let said = |error: io::Error| format!("{}: {error}", path.display());
    let real = path.canonicalize().map_err(said)?;
    let owner = system::open_any(&real).and_then(|open| system::owner(&open.into()));
    match owner.map_err(said)? == system::me().map_err(said)? {
        true => Ok(()),
        false => Err(format!("{} {SOMEONE_ELSES}", real.display())),
    }
}

/// What is in the open file, or its first `most` bytes and one more.
fn contents(mut open: &File, most: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open.rewind()?;
    open.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    Ok(bytes)
}

impl Folder {
    /// A directory that is there. On Unix it must belong to the user who runs this.
    pub fn open(path: &Path) -> Result<Folder, String> {
        let me = system::me().map_err(|error| error.to_string())?;
        Folder::open_as(path, me, false)
    }

    /// `ws`'s own directory at `path`, made private when it is not there (what it is in must
    /// be), and made so again when it is wider. What is in it is not touched: `narrow`.
    pub fn open_private(path: &Path) -> Result<Folder, String> {
        let said = |error: io::Error| format!("{}: {error}", path.display());
        let me = system::me().map_err(said)?;
        match system::make_private(path, &me) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => made.map_err(said)?,
        }
        let folder = Folder::open_as(path, me, true)?;
        system::keep_private(&folder).map_err(said)?;
        Ok(folder)
    }

    fn open_as(path: &Path, me: system::Me, private: bool) -> Result<Folder, String> {
        // (A separator at its end would lead through a link.)
        let path = path.components().as_path();
        let shown = path.display();
        let held = Held::open(path).map_err(|error| match path.symlink_metadata() {
            Ok(meta) if meta.is_symlink() => format!("{shown} is a link, which is not followed"),
            Ok(meta) if !meta.is_dir() => format!("{shown} is not a directory"),
            _ => format!("{shown}: {error}"),
        })?;
        let folder = Folder {
            #[cfg(windows)]
            real: system::real(path, &held).map_err(|error| format!("{shown}: {error}"))?,
            path: path.to_path_buf(),
            held,
            me,
            private,
            encrypted: Cell::new(false),
            left: RefCell::default(),
        };
        #[cfg(unix)]
        system::is_understood(&folder.held.dir).map_err(|error| format!("{shown}: {error}"))?;
        match system::is_mine(&folder) {
            Ok(true) => Ok(folder),
            Ok(false) => Err(format!("{shown} {SOMEONE_ELSES}")),
            Err(error) => Err(format!("{shown}: {error}")),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What has the name `name`. A file longer than `most` bytes is not read.
    pub fn look(&self, name: &str, most: u64) -> io::Result<Found> {
        let file = match system::open(self, name.as_ref())? {
            Ok(file) => file,
            Err(found) => return Ok(found),
        };
        let bytes = contents(&file, most)?;
        if bytes.len() as u64 > most {
            return Ok(Found::Other("is too large"));
        }
        let meta = file.metadata()?;
        let access = system::access(&file)?;
        Ok(Found::File(Seen {
            bytes,
            mode: system::mode(&meta),
            read_only: meta.permissions().readonly(),
            linked: system::has_other_names(&file)?,
            extra: system::extra(self, &file, &access)?,
            known: Known::of(&file)?,
            access,
        }))
    }

    /// `look`, again for a while where another program holds the file.
    pub fn look_patiently(&self, name: &str, most: u64) -> io::Result<Found> {
        let started = Instant::now();
        loop {
            match self.look(name, most) {
                Err(error) if system::is_held(&error) && started.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                found => return found,
            }
        }
    }

    /// `bytes` put in the place of `was` (an ordinary file, or nothing), if that is still what
    /// is there. On Unix the new file has `mode`; on Windows it has the access list of `was`,
    /// but in a private directory the directory's. (There a `mode` that lets anybody else in is
    /// an error, on both.)
    ///
    /// `at` is called at each `Stage` with the temporary file's name, for every look again where
    /// a held file is waited for. It stops the replacement with an error; at `Placed` that is
    /// the same as a failed flush.
    pub fn replace(
        &self,
        name: &str,
        was: &Found,
        bytes: &[u8],
        mode: u32,
        at: &mut dyn FnMut(Stage, &str) -> Result<(), String>,
    ) -> io::Result<Put> {
        self.replace_as(&temporary(name), name, was, bytes, mode, at)
    }

    fn replace_as(
        &self,
        temporary: &str,
        name: &str,
        was: &Found,
        bytes: &[u8],
        mode: u32,
        at: &mut dyn FnMut(Stage, &str) -> Result<(), String>,
    ) -> io::Result<Put> {
        self.takes(mode)?;
        let shown = self.path.join(name);
        let (over, length) = match was {
            Found::Nothing => (false, 0),
            Found::File(seen) => (true, seen.bytes.len() as u64),
            _ => return Err(self.not_ordinary(name, was)),
        };
        let mut new = Temporary {
            folder: self,
            name: temporary,
            file: system::create(self, temporary.as_ref(), was)?,
            placed: false,
        };
        system::dress(self, &new.file, was, mode)?;
        if let Err(why) = at(Stage::Made, temporary) {
            return Ok(Put::Stopped(why));
        }
        let dressed = system::read(&new.file)?;
        if let Some(what) = system::lacks(self, &dressed, was, mode) {
            return Err(io::Error::other(format!(
                "{} was not written: the new file for it {what} ({})",
                shown.display(),
                system::shown_by(what)
            )));
        }
        new.file.write_all(bytes)?;
        new.file.sync_all()?;
        let ours = Known::of(&new.file)?;
        let started = Instant::now();
        loop {
            if let Err(why) = at(Stage::Written, temporary) {
                return Ok(Put::Stopped(why));
            }
            let is_ours = || {
                self.is_there(temporary, ours.identity)
                    .and_then(undisturbed)
            };
            let last_look = || {
                let as_written = contents(&new.file, bytes.len() as u64)? == bytes;
                undisturbed(as_written && system::read(&new.file)? == dressed)?;
                is_ours()?;
                self.look(name, length)
            };
            let error = match last_look() {
                Ok(now) if now != *was => return Ok(Put::Changed),
                Ok(_) => {
                    if let Err(why) = at(Stage::Looked, temporary) {
                        return Ok(Put::Stopped(why));
                    }
                    match is_ours() {
                        Ok(()) => {
                            let step = system::place(self, &new.file, temporary, name, over);
                            let Err(error) = step else { break };
                            let after = new.after_a_failed_step(name, ours.identity);
                            match failed(&error, was, &after, ours.identity) {
                                Failed::Untouched if after.temporary == Some(true) => error,
                                Failed::Untouched => return Err(error),
                                Failed::Changed => return Ok(Put::Changed),
                                Failed::Unsure => {
                                    // (The old one may be gone, and this be the only whole one.)
                                    let there = after.name == Some(Some(ours.identity));
                                    if after.temporary == Some(true) && !there {
                                        new.stays();
                                    }
                                    return Ok(Put::Unsure(ours, error));
                                }
                            }
                        }
                        Err(error) => error,
                    }
                }
                Err(error) => error,
            };
            if !system::is_held(&error) || started.elapsed() >= PATIENCE {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        new.placed = true;
        // (Closed at once: Windows refuses the file to a program that will not share it.)
        drop(new);
        let flushed = at(Stage::Placed, temporary)
            .map_err(io::Error::other)
            .and_then(|()| system::flush(self));
        Ok(self.settled(name, ours, flushed))
    }

    /// The answer for `ours`, which was put at `name` or changed there, and then `flushed`.
    fn settled(&self, name: &str, ours: Known, flushed: io::Result<()>) -> Put {
        match flushed.and_then(|()| self.is_there(name, ours.identity)) {
            Ok(true) => Put::Done(ours),
            Ok(false) => {
                let why = "another program has replaced or removed it since";
                Put::Unsure(ours, io::Error::other(why))
            }
            Err(error) => Put::Unsure(ours, error),
        }
    }

    /// The file that was seen given another mode, through the open file and if it is still what
    /// is there; nothing is written, and it stays the same file. What is done to a file is done
    /// to all its names: one that was seen with others gives way to a new file with the same
    /// bytes, and one that got another since is `Changed`.
    ///
    /// `at` is called as in `replace`, but without a name and not at `Made`; for a file with
    /// other names then again by that. What another program does to the file between the last look
    /// and the change is not seen, as there; nor is another name it gives it then.
    #[cfg(unix)]
    pub fn set_mode(
        &self,
        name: &str,
        was: &Found,
        mode: u32,
        at: &mut dyn FnMut(Stage, &str) -> Result<(), String>,
    ) -> io::Result<Put> {
        self.takes(mode)?;
        let Found::File(seen) = was else {
            return Err(self.not_ordinary(name, was));
        };
        if let Err(why) = at(Stage::Written, "") {
            return Ok(Put::Stopped(why));
        }
        let known = match self.look(name, seen.bytes.len() as u64)? {
            Found::File(now) if now == *seen => now.known,
            _ => return Ok(Put::Changed),
        };
        if let Err(why) = at(Stage::Looked, "") {
            return Ok(Put::Stopped(why));
        }
        if !self.is_there(name, known.identity)? {
            return Ok(Put::Changed);
        }
        if seen.mode != mode && system::has_other_names(&known.open)? {
            // (Also if it is gone again by the time `replace` looks: a caller that saw one name
            // has not been told that the file would be replaced, and may not have kept it.)
            if !seen.linked {
                return Ok(Put::Changed);
            }
            return self.replace(name, was, &seen.bytes, mode, at);
        }
        system::give(self, &known.open, mode)?;
        let flushed = at(Stage::Placed, "")
            .map_err(io::Error::other)
            .and_then(|()| known.open.sync_all());
        Ok(self.settled(name, known, flushed))
    }

    /// In a private directory: the file `name` made private, through the open file, if it is
    /// wider. What is no ordinary file is let be. So is, with an error, one of another user, and
    /// one that has another name, which would change with it (a name that it gets between that
    /// look and the change does). An error can also come after the change: the file may have been
    /// made private, but may not last so, or was not found so.
    pub fn narrow(&self, name: &str) -> io::Result<()> {
        system::narrow(self, name.as_ref())
    }

    /// The names in the directory.
    pub fn names(&self) -> io::Result<Vec<OsString>> {
        system::names(self)
    }

    /// The temporary files of this folder's replacements that stayed: that could not be removed,
    /// or not be looked at, or that may be the only whole file after an `Unsure`.
    pub fn left(&self) -> Vec<String> {
        self.left.borrow().clone()
    }

    /// Removes `name` if it is an ordinary file; anything else (`false`) is let be. (By name: a
    /// file, or a link itself, that takes it between the look and the removal goes instead.)
    pub fn remove(&self, name: &str) -> io::Result<bool> {
        let removed = system::remove(self, name.as_ref())?;
        self.left.borrow_mut().retain(|left| left != name);
        Ok(removed)
    }

    /// The names in the directory written to the disk (Unix; on Windows each step does that).
    pub fn flush(&self) -> io::Result<()> {
        system::flush(self)
    }

    /// Whether the path still leads to the directory held.
    pub fn is_in_place(&self) -> bool {
        owned::identity(&self.path).ok() == Some(self.held.identity)
    }

    /// Whether it does, and `name` in it to that file.
    pub fn still_leads_to(&self, name: &str, file: &Known) -> bool {
        self.is_in_place() && self.is_there(name, file.identity).unwrap_or(false)
    }

    fn is_there(&self, name: &str, file: Identity) -> io::Result<bool> {
        match system::identity(self, name.as_ref()) {
            Err(error) if is_absent(&error) => Ok(false),
            found => Ok(found? == file),
        }
    }

    fn takes(&self, mode: u32) -> io::Result<()> {
        if self.private && mode & 0o077 != 0 {
            let why = "a file in a private directory is its user's alone";
            return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
        }
        Ok(())
    }

    pub fn not_ordinary(&self, name: &str, was: &Found) -> io::Error {
        let what = match was {
            Found::Link => "is a link",
            Found::Other(what) => what,
            _ => "is not there",
        };
        let why = format!("{} {what}", self.path.join(name).display());
        io::Error::new(io::ErrorKind::InvalidInput, why)
    }
}

/// What a step that failed has done to the file that was seen.
#[derive(Debug, PartialEq)]
enum Failed {
    /// Nothing: the name leads to it, or to nothing where nothing was.
    Untouched,
    /// Nothing: another program has put something else there.
    Changed,
    Unsure,
}

/// By what the names of the step lead to now. That the new file has its temporary one proves
/// nothing of the file that was seen, whose name a file system may take away first (a network
/// one does with a file that is open).
fn failed(error: &io::Error, was: &Found, now: &After, ours: Identity) -> Failed {
    let old = match was {
        Found::File(seen) => Some(seen.known.identity),
        _ => None,
    };
    let appeared = old.is_none() && error.kind() == io::ErrorKind::AlreadyExists;
    match now.name {
        Some(there) if there == Some(ours) => Failed::Unsure,
        // (What was in the way can have gone again.)
        Some(_) if appeared => Failed::Changed,
        Some(there) if there == old => Failed::Untouched,
        Some(Some(_)) if now.temporary == Some(true) => Failed::Changed,
        _ => Failed::Unsure,
    }
}

/// A name for the temporary file of a replacement of `name`.
fn temporary(name: &str) -> String {
    format!(".{name}.ws-{:016x}", owned::random())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::owned::OwnedDir;

    #[test]
    fn two_names_never_repeat() {
        let names: std::collections::HashSet<_> = (0..10_000).map(|_| temporary("x")).collect();
        assert_eq!(names.len(), 10_000);
        assert!(names.iter().all(|name| name.len() == ".x.ws-".len() + 16));
    }

    #[test]
    fn a_path_is_in_a_directory() {
        for (path, dir) in [("x", "."), ("x/y", "x"), ("/x", "/"), ("../x", "..")] {
            assert_eq!(above(Path::new(path)), Path::new(dir));
        }
    }

    /// A new file that is not as it has to be, where there was none: it takes no place. (The
    /// folder is told that the user is somebody else, so that no new file is theirs.)
    #[cfg(unix)]
    #[test]
    fn a_first_file_is_in_nobodys_place() {
        let scratch = OwnedDir::make("ws-folder-first-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        let folder = folder.of_another_user();
        let put = folder.replace("x", &Found::Nothing, b"x", 0o600, &mut |_, _| Ok(()));
        let said = put.expect_err("it was written").to_string();
        assert!(said.contains("was not written"), "{said}");
        assert!(!said.contains("in its place"), "{said}");
        assert!(!scratch.path().join("x").exists());
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// What stands at the temporary file's name, a link to a victim too, is never opened.
    #[test]
    fn the_temporary_file_is_made_exclusively() {
        let scratch = OwnedDir::make("ws-folder-exclusive-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("victim"), "theirs").unwrap();
        std::fs::write(scratch.path().join("file"), "theirs").unwrap();
        #[cfg(unix)]
        for (link, to) in [("link", "victim"), ("dangling", "missing")] {
            std::os::unix::fs::symlink(to, scratch.path().join(link)).unwrap();
        }
        let taken = folder.names().unwrap();
        for temporary in &taken {
            let error = folder
                .replace_as(
                    temporary.to_str().unwrap(),
                    "new",
                    &Found::Nothing,
                    b"new",
                    0o600,
                    &mut |_, _| panic!("it was made"),
                )
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        }
        assert_eq!(folder.names().unwrap().len(), taken.len());
        for file in ["victim", "file"] {
            assert_eq!(std::fs::read(scratch.path().join(file)).unwrap(), b"theirs");
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// The step itself, with nothing looked at before it: where nothing was, it replaces
    /// nothing that has appeared.
    #[test]
    fn what_appeared_is_not_replaced_by_the_last_step_either() {
        let scratch = OwnedDir::make("ws-folder-step-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("there"), "there").unwrap();
        let mut file = system::create(&folder, "new".as_ref(), &Found::Nothing).unwrap();
        file.write_all(b"new").unwrap();
        let error = system::place(&folder, &file, "new", "there", false).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(scratch.path().join("there")).unwrap(),
            b"there"
        );
        system::place(&folder, &file, "new", "free", false).unwrap();
        assert_eq!(folder.names().unwrap().len(), 2);
        system::place(&folder, &file, "free", "there", true).unwrap();
        assert_eq!(std::fs::read(scratch.path().join("there")).unwrap(), b"new");
        assert_eq!(folder.names().unwrap(), ["there"]);
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// What a failed step is said to have done, by what the two names lead to now.
    #[test]
    fn a_step_that_failed_is_told_by_what_is_there_now() {
        use io::ErrorKind::{AlreadyExists, PermissionDenied};
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Now {
            Ours,
            Old,
            Another,
            Nothing,
            Unknown,
        }
        use Now::{Another, Nothing, Old, Ours, Unknown};
        let scratch = OwnedDir::make("ws-folder-failed-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        let make = |name: &str| File::create(scratch.path().join(name)).unwrap();
        let (file, another) = (make("file"), make("another"));
        drop(make("old"));
        let was = folder.look("old", 100).unwrap();
        let ours = Known::of(&file).unwrap().identity;
        let identity = |now| match now {
            Ours => Some(Some(ours)),
            Old => Some(Some(system::identity(&folder, "old".as_ref()).unwrap())),
            Another => Some(Some(Known::of(&another).unwrap().identity)),
            Nothing => Some(None),
            Unknown => None,
        };
        let answer = |kind: io::ErrorKind, over: bool, now, temporary| {
            let was = if over { &was } else { &Found::Nothing };
            let name = identity(now);
            match failed(&kind.into(), was, &After { name, temporary }, ours) {
                Failed::Unsure => "unsure",
                Failed::Changed => "changed",
                Failed::Untouched => "nothing",
            }
        };
        // For each: "it exists already", and any other error; in both the temporary name leads to
        // the new file, does not, or cannot be looked at.
        let (n, c, u) = ("nothing", "changed", "unsure");
        let mut wrong = Vec::new();
        for (over, now, exists, other) in [
            (true, Ours, [u, u, u], [u, u, u]),
            (true, Old, [n, n, n], [n, n, n]),
            (true, Another, [c, u, u], [c, u, u]),
            (true, Nothing, [u, u, u], [u, u, u]),
            (true, Unknown, [u, u, u], [u, u, u]),
            (false, Ours, [u, u, u], [u, u, u]),
            // (What was in the way can have gone again.)
            (false, Another, [c, c, c], [c, u, u]),
            (false, Nothing, [c, c, c], [n, n, n]),
            (false, Unknown, [u, u, u], [u, u, u]),
        ] {
            for (kind, row) in [(AlreadyExists, exists), (PermissionDenied, other)] {
                for (kept, expected) in [Some(true), Some(false), None].into_iter().zip(row) {
                    let said = answer(kind, over, now, kept);
                    if said != expected {
                        wrong.push(format!("{kind:?}, over: {over}, {now:?}, {kept:?}: {said}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        drop((folder, file, another, was));
        assert!(scratch.remove().complete());
    }

    /// After a step that failed, neither name can be looked at: nobody knows what is there, the
    /// new file is named, once, and nothing is removed.
    #[cfg(unix)]
    #[test]
    fn what_cannot_be_looked_at_after_a_failed_step_is_named() {
        // SAFETY: `geteuid` cannot fail.
        if unsafe { libc::geteuid() } == 0 {
            return; // (Nothing is shut to root.)
        }
        let scratch = OwnedDir::make("ws-folder-blind-").unwrap();
        let dir = scratch.path().join("dir");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("file"), "old").unwrap();
        let folder = Folder::open(&dir).unwrap_or_else(|why| panic!("{why}"));
        let mode = |mode| {
            let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
            std::fs::set_permissions(&dir, mode).unwrap();
        };
        let was = folder.look("file", 100).unwrap();
        let mut new = Temporary {
            folder: &folder,
            name: "new",
            file: system::create(&folder, "new".as_ref(), &was).unwrap(),
            placed: false,
        };
        let ours = Known::of(&new.file).unwrap().identity;
        mode(0);
        let after = new.after_a_failed_step("file", ours);
        drop(new);
        mode(0o700);
        assert!(after.name.is_none() && after.temporary.is_none());
        let error = io::ErrorKind::PermissionDenied.into();
        assert_eq!(failed(&error, &was, &after, ours), Failed::Unsure);
        assert_eq!(folder.left(), ["new"]);
        assert_eq!(folder.names().unwrap().len(), 2);
        drop((folder, was));
        assert!(scratch.remove().complete());
    }

    /// The step failed, and another program has given the new file another name by then. What is
    /// in it can be a person's: it is removed all the same, by its handle.
    #[cfg(windows)]
    #[test]
    fn a_renamed_new_file_is_removed_after_a_failed_step() {
        let scratch = OwnedDir::make("ws-folder-renamed-").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        let at = |name| scratch.path().join(name);
        std::fs::write(at("file"), "old").unwrap();
        let was = folder.look("file", 100).unwrap();
        let mut new = Temporary {
            folder: &folder,
            name: "new",
            file: system::create(&folder, "new".as_ref(), &was).unwrap(),
            placed: false,
        };
        let ours = Known::of(&new.file).unwrap().identity;
        std::fs::rename(at("new"), at("another")).unwrap();
        let after = new.after_a_failed_step("file", ours);
        assert_eq!(after.temporary, Some(false));
        drop(new);
        assert_eq!(folder.names().unwrap(), ["file"]);
        assert_eq!(std::fs::read(at("file")).unwrap(), b"old");
        drop((folder, was));
        assert!(scratch.remove().complete());
    }

    /// The step failed, and the file that was seen is gone, or nobody can say where it is: the
    /// new one may be the only whole file there is. It stays, and is named. (Here the directory
    /// that the old one is in is taken away, or shut; a file system can take the name away in the
    /// step itself.)
    #[test]
    fn what_may_be_the_only_whole_file_is_kept() {
        type Act = fn(&Path);
        let gone: Act = |sub| std::fs::rename(sub, sub.with_extension("away")).unwrap();
        #[cfg_attr(windows, allow(unused_mut))]
        let mut acts = vec![gone];
        // SAFETY: `geteuid` cannot fail. (Nothing is shut to root.)
        #[cfg(unix)]
        if unsafe { libc::geteuid() } != 0 {
            acts.push(|sub| {
                let shut = std::os::unix::fs::PermissionsExt::from_mode(0o0);
                std::fs::set_permissions(sub, shut).unwrap();
            });
        }
        for act in acts {
            let scratch = OwnedDir::make("ws-folder-only-").unwrap();
            let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
            let sub = scratch.path().join("sub");
            std::fs::create_dir(&sub).unwrap();
            std::fs::write(sub.join("file"), "old").unwrap();
            let name = Path::new("sub").join("file");
            let name = name.to_str().unwrap();
            let was = folder.look(name, 100).unwrap();
            let answer = folder.replace_as("new", name, &was, b"new", 0o600, &mut |stage, _| {
                if stage == Stage::Looked {
                    act(&sub);
                }
                Ok(())
            });
            #[cfg(unix)]
            if sub.exists() {
                let open = std::os::unix::fs::PermissionsExt::from_mode(0o700);
                std::fs::set_permissions(&sub, open).unwrap();
            }
            let Ok(Put::Unsure(known, _)) = &answer else {
                panic!("{answer:?}");
            };
            assert_eq!(folder.left(), ["new"]);
            assert_eq!(std::fs::read(scratch.path().join("new")).unwrap(), b"new");
            assert!(folder.still_leads_to("new", known));
            drop((folder, was, answer));
            assert!(scratch.remove().complete());
        }
    }

    /// Whose a file is comes before what its mode says: nobody is told to change the mode of what
    /// is not theirs.
    #[cfg(unix)]
    #[test]
    fn what_cannot_be_read_can_be_someone_elses() {
        // SAFETY: `geteuid` cannot fail.
        if unsafe { libc::geteuid() } == 0 {
            return; // (Root reads it.)
        }
        let scratch = OwnedDir::make("ws-folder-unread-").unwrap();
        let mut folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        let file = scratch.path().join("file");
        std::fs::write(&file, "x").unwrap();
        let shut = std::os::unix::fs::PermissionsExt::from_mode(0o0);
        std::fs::set_permissions(&file, shut).unwrap();
        let error = folder.look("file", 100).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        folder.me += 1;
        let found = folder.look("file", 100).unwrap();
        assert!(matches!(found, Found::Other(SOMEONE_ELSES)));
        drop(folder);
        assert!(scratch.remove().complete());
    }

    /// (A test cannot make a file that is another user's, so it says who the user is.)
    #[cfg(unix)]
    #[test]
    fn what_is_someone_elses_is_refused() {
        let scratch = OwnedDir::make("ws-folder-owner-").unwrap();
        let me = system::me().unwrap();
        for private in [false, true] {
            let why = Folder::open_as(scratch.path(), me + 1, private)
                .err()
                .unwrap();
            assert!(why.ends_with("belongs to another user"), "{why}");
        }
        let mut folder =
            Folder::open_as(scratch.path(), me, true).unwrap_or_else(|why| panic!("{why}"));
        std::fs::write(scratch.path().join("file"), "theirs").unwrap();
        // (Wide, so that there would be something to narrow.)
        let wide = std::os::unix::fs::PermissionsExt::from_mode(0o644);
        let file = scratch.path().join("file");
        std::fs::set_permissions(&file, wide).unwrap();
        folder.me = me + 1;
        assert!(matches!(
            folder.look("file", 100).unwrap(),
            Found::Other(SOMEONE_ELSES)
        ));
        let why = folder.narrow("file").unwrap_err().to_string();
        assert!(why.contains(SOMEONE_ELSES), "{why}");
        assert_eq!(system::mode(&file.metadata().unwrap()), 0o644);
        // A new file that turns out not to be the user's is not written into.
        let error = folder
            .replace("new", &Found::Nothing, b"x", 0o600, &mut |stage, _| {
                assert!(stage == Stage::Made);
                Ok(())
            })
            .unwrap_err();
        assert!(error.to_string().contains("was not written"), "{error}");
        assert_eq!(folder.names().unwrap(), ["file"]);
        assert!(system::keep_private(&folder).is_err());
        drop(folder);
        assert!(scratch.remove().complete());
    }
}
