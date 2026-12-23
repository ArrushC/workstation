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
//! **The new file stays open** until it is in place, nothing else is put in place or removed
//! for it, and it is put in place only as it was written. Windows moves and deletes it through
//! its handle, whatever has its name. Unix does both by name, right after a look that finds the
//! name to be still that file: what another program of the same user puts there between that
//! look and the step is moved into place (then the look after the step sees it, and the answer
//! is `Unsure`), or removed. A temporary file that could not be removed is named in `left`; one
//! that another program gave another name cannot be.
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

use std::cell::RefCell;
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
const SOMEONE_ELSES: &str = "belongs to another user";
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
    pub known: Known,
    access: system::Access,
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
    /// It was replaced, or may have been, by this file, and then this failed: it may not last a
    /// power cut, or not be there any more.
    Unsure(Known, io::Error),
}

pub struct Folder {
    held: Held,
    path: PathBuf,
    /// Windows: `path` with every link on the way to it resolved.
    #[cfg(windows)]
    real: PathBuf,
    me: system::Me,
    /// (On Unix the mode asked for says it.)
    #[cfg_attr(unix, allow(dead_code))]
    private: bool,
    left: RefCell<Vec<String>>,
}

/// The temporary file of a replacement, removed when that ends, but for one that is, or may be,
/// in place and nowhere else.
struct Temporary<'a> {
    folder: &'a Folder,
    name: &'a str,
    file: File,
    placed: bool,
}

impl Drop for Temporary<'_> {
    fn drop(&mut self) {
        if !self.placed && system::discard(self.folder, &self.file, self.name.as_ref()).is_err() {
            self.folder.left.borrow_mut().push(self.name.to_owned());
        }
    }
}

impl Temporary<'_> {
    /// An error unless it is still what has its name, with these bytes and its access.
    fn check(&self, ours: &Known, bytes: &[u8], was: &Found, mode: u32) -> io::Result<()> {
        if self.folder.is_there(self.name, ours)?
            && contents(&self.file, bytes.len() as u64)? == bytes
            && system::is_dressed(self.folder, &self.file, was, mode)?
        {
            return Ok(());
        }
        let why = "another program changed its temporary file, or took it away";
        Err(io::Error::other(why))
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
            left: RefCell::default(),
        };
        match system::is_mine(&folder) {
            Ok(true) => Ok(folder),
            Ok(false) => Err(format!("{shown} {SOMEONE_ELSES}")),
            Err(error) => Err(format!("{shown}: {error}")),
        }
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
        Ok(Found::File(Seen {
            bytes,
            mode: system::mode(&meta),
            read_only: meta.permissions().readonly(),
            known: Known::of(&file)?,
            access: system::access(&file)?,
        }))
    }

    /// `bytes` put in the place of `was` (an ordinary file, or nothing), if that is still what
    /// is there. On Unix the new file has `mode`; on Windows it has the access list of `was`,
    /// but in a private directory the directory's.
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
        if !system::is_dressed(self, &new.file, was, mode)? {
            return Err(io::Error::other(format!(
                "{} was not written: {}",
                shown.display(),
                system::NOT_DRESSED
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
            let error = match self.look(name, length) {
                Ok(now) if now != *was => return Ok(Put::Changed),
                Ok(_) => {
                    if let Err(why) = at(Stage::Looked, temporary) {
                        return Ok(Put::Stopped(why));
                    }
                    match new.check(&ours, bytes, was, mode) {
                        Ok(()) => {
                            let step = system::place(self, &new.file, temporary, name, over);
                            let Err(error) = step else { break };
                            let kept = self.is_there(temporary, &ours).unwrap_or(false);
                            let placed = self.is_there(name, &ours).unwrap_or(!kept);
                            // (On Unix a new file has both names for a moment.)
                            new.placed = !kept;
                            if placed || !kept || !system::is_held(&error) {
                                return failed(error, over, placed, kept, ours);
                            }
                            error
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
        let lasting = at(Stage::Placed, temporary)
            .map_err(io::Error::other)
            .and_then(|()| system::flush(self))
            .and_then(|()| self.is_there(name, &ours));
        Ok(match lasting {
            Ok(true) => Put::Done(ours),
            Ok(false) => {
                let why = "another program has replaced or removed it since";
                Put::Unsure(ours, io::Error::other(why))
            }
            Err(error) => Put::Unsure(ours, error),
        })
    }

    /// The file that was seen given another mode, through the open file and if it is still what
    /// is there; nothing is written, and it stays the same file. What is done to a file is done
    /// to all its names: one that has others gives way to a new file with the same bytes.
    ///
    /// `at` is called before the last look and after it, as in `replace` (without a name), and
    /// then again by that. What another program does to the file after that is not seen, as
    /// there; nor is another name it gives it then.
    #[cfg(unix)]
    pub fn set_mode(
        &self,
        name: &str,
        was: &Found,
        mode: u32,
        at: &mut dyn FnMut(Stage, &str) -> Result<(), String>,
    ) -> io::Result<Put> {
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
        if !self.is_there(name, &known)? {
            return Ok(Put::Changed);
        }
        if seen.mode != mode && system::has_other_names(&known.open)? {
            return self.replace(name, was, &seen.bytes, mode, at);
        }
        system::give(self, &known.open, mode)?;
        Ok(match known.open.sync_all() {
            Ok(()) => Put::Done(known),
            Err(error) => Put::Unsure(known, error),
        })
    }

    /// In a private directory: the file `name` made private, through the open file, if it is
    /// wider. What is no ordinary file is let be. So is, with an error, one of another user, and
    /// one that has another name, which would change with it (a name that it gets between that
    /// look and the change does).
    pub fn narrow(&self, name: &str) -> io::Result<()> {
        system::narrow(self, name.as_ref())
    }

    /// The names in the directory.
    pub fn names(&self) -> io::Result<Vec<OsString>> {
        system::names(self)
    }

    /// The temporary files of this folder's replacements that could not be removed.
    pub fn left(&self) -> Vec<String> {
        self.left.borrow().clone()
    }

    /// Removes `name` if it is an ordinary file; anything else (`false`) is let be. (By name: a
    /// file, or a link itself, that takes it between the look and the removal goes instead.)
    pub fn remove(&self, name: &str) -> io::Result<bool> {
        system::remove(self, name.as_ref())
    }

    /// Whether the path still leads to the directory held, and `name` in it to that file.
    pub fn still_leads_to(&self, name: &str, file: &Known) -> bool {
        owned::identity(&self.path).ok() == Some(self.held.identity)
            && self.is_there(name, file).unwrap_or(false)
    }

    fn is_there(&self, name: &str, file: &Known) -> io::Result<bool> {
        match system::identity(self, name.as_ref()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            found => Ok(found? == file.identity),
        }
    }

    fn not_ordinary(&self, name: &str, was: &Found) -> io::Error {
        let what = match was {
            Found::Link => "is a link",
            Found::Other(what) => what,
            _ => "is not there",
        };
        let why = format!("{} {what}", self.path.join(name).display());
        io::Error::new(io::ErrorKind::InvalidInput, why)
    }
}

/// What a step that failed has done, by where the new file is: `placed`, at its name; `kept`,
/// at its temporary one.
fn failed(error: io::Error, over: bool, placed: bool, kept: bool, ours: Known) -> io::Result<Put> {
    if placed {
        Ok(Put::Unsure(ours, error))
    } else if !over && error.kind() == io::ErrorKind::AlreadyExists {
        Ok(Put::Changed)
    } else if kept {
        Err(error)
    } else {
        Ok(Put::Unsure(ours, error))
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

    #[test]
    fn a_step_that_failed_is_told_by_where_the_new_file_is() {
        use io::ErrorKind::{AlreadyExists, PermissionDenied};
        let scratch = OwnedDir::make("ws-folder-failed-").unwrap();
        let file = File::create(scratch.path().join("file")).unwrap();
        let ours = || Known::of(&file).unwrap();
        let answer = |kind: io::ErrorKind, over, placed, kept| match failed(
            kind.into(),
            over,
            placed,
            kept,
            ours(),
        ) {
            Ok(Put::Unsure(known, error)) if known == ours() && error.kind() == kind => "unsure",
            Ok(Put::Changed) => "changed",
            Err(error) if error.kind() == kind => "not replaced",
            _ => "something else",
        };
        for over in [false, true] {
            // It is at its name, whatever the error says, or it is nowhere.
            for kind in [AlreadyExists, PermissionDenied] {
                assert_eq!(answer(kind, over, true, true), "unsure");
                assert_eq!(answer(kind, over, true, false), "unsure");
            }
            assert_eq!(answer(PermissionDenied, over, false, false), "unsure");
            assert_eq!(answer(PermissionDenied, over, false, true), "not replaced");
        }
        assert_eq!(answer(AlreadyExists, false, false, true), "changed");
        assert_eq!(answer(AlreadyExists, true, false, true), "not replaced");
        drop(file);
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
