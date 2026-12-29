//! `ws resume`'s notes: `<state>/notes/<session>.txt`, one a workspace, its bytes the
//! person's own (the Python's paths and bytes, kept).
//!
//! **Read** (the owner's decisions L9, Q.6): a note that is not there is no note; one that
//! is there is shown with universal newlines (`\r\n` and `\r` as `\n`; the file is never
//! changed by reading). A note that is a link, a junction or another reparse point is not
//! followed, and neither is a notes directory that is one; a note that is not a file, cannot
//! be read or is not UTF-8 is not shown. Each of those is said on stderr and the project is
//! listed without its note.
//!
//! **Written** (`--note`, Q.6, M3), in this order, and nothing is written until every check
//! has passed. Before the registry's lock: the project (found and named; its session name, a
//! directory, a path the registry can hold, on Windows inside the workspace boundary); the
//! state directory, established (`lock::establish`; the owner's decision on #248: it may be a
//! link or a junction, or be reached through one, and where it resolves is the boundary; one
//! that leads nowhere or is not a directory is refused). Then the registry's lock is taken
//! (`workspace::lock`, stage 2.6d) and held through all that follows, one critical section:
//! the registry (one this program would not rewrite, damaged or of another version, is
//! refused, and so is a name another directory holds); the note's destination (a notes
//! directory or a note that is a link, a junction or another reparse point, or that is not a
//! directory or a file, is refused). Then (`persist`) the notes directory is made private
//! (0700), the destination is checked again, the note is written whole and private (0600)
//! through a temporary file and a rename, and the registry's entry for the project is written.
//! All three are done in the established directory itself (its resolved path), so the note
//! and the registry are in one directory whatever a link does meanwhile. Before the notes
//! directory and before the note, the whole of the lock is asked again (`Guard::still`: the
//! lock file's path still names the file held, and the configured state directory still
//! leads to the directory established, by its identity), and once more as the last thing
//! before the note's rename, its temporary file already written and flushed
//! (`fs::atomic_write_if`): a change at any of those stops it, and nothing is written (the
//! temporary file is removed, unless the note has just gone; a notes directory already made is
//! left). After the note, the
//! state directory is asked again before the registry (a change then is the partial outcome
//! below), and the registry's own writer asks the whole of the lock again as the last thing
//! before its rename (`registry::write`): a lock file removed or replaced after the note is
//! that partial outcome too. The lock is let go before anything is said. Messages name the
//! paths as configured.
//!
//! **Two writes, not one** (the owner's amendment, 2.6d L). The note and the registry's entry
//! are each written whole (a temporary file and a rename), one after the other, and never as
//! one transaction. The lock makes a pair that is written agree with each other and with every
//! other writer that locks: a claim on the name by another directory is seen before the note
//! is written, so a note is not left under another directory's name. It does not join the two
//! writes: when the note is saved and the registry then is not written (a writer that does not
//! lock changing it three times, a full disk, the state directory moved, the lock file removed
//! or replaced), that partial outcome is said (with where the note is, when the state
//! directory has moved) and the status is 1;
//! the note is kept, and nothing is rolled back. After a power loss each of the two files may
//! be the old or the new one, independently of the other (`fs.rs`).
//!
//! What is checked is checked on paths, a moment before they are used: a link put in place
//! between the last check and the write (in the notes directory, or among the established
//! directory's own ancestors), the configured directory pointed elsewhere between the last
//! question and a write, or (Unix) the lock file removed or replaced between the last question
//! and a rename, is not seen. That window is narrow (the directories are the person's own)
//! and is not closed: this is no sandbox against the person's own filesystem.

use std::cell::Cell;
use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::core::fs;
use crate::workspace::discover::{self, Project};
use crate::workspace::lock::{self, Guard};
use crate::workspace::open::{self, Resolved};
use crate::workspace::{identity, registry};

/// The directory notes are kept in.
pub fn directory(state: &Path) -> PathBuf {
    state.join("notes")
}

/// A workspace's note file.
pub fn file(state: &Path, session: &str) -> PathBuf {
    directory(state).join(format!("{session}.txt"))
}

/// Whether what is at `path` itself (never followed) is a link, a junction or another
/// reparse point.
fn is_linked(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT: a junction, a mount point, a cloud placeholder.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}

/// What reading a note came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// No note.
    Absent,
    /// The note, with universal newlines.
    Text(String),
    /// Not shown: why, for a person.
    Refused(String),
}

/// What the notes directory is, for reading: `Ok(false)` when it is not there (no notes),
/// `Err` when it is not a plain directory (a link, a junction, a file).
pub fn readable_directory(state: &Path) -> Result<bool, String> {
    let dir = directory(state);
    match std::fs::symlink_metadata(&dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("it cannot be looked at ({error})")),
        Ok(meta) if is_linked(&meta) => {
            Err("it is a link, a junction or another reparse point, which is not followed".into())
        }
        Ok(meta) if !meta.is_dir() => Err("it is not a directory".to_string()),
        Ok(_) => Ok(true),
    }
}

/// The note at `path` (in a notes directory found to be a plain one).
pub fn read(path: &Path) -> Read {
    let mut file = match open_unfollowed(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Read::Absent,
        Err(error) => return Read::Refused(opened_error(path, &error)),
    };
    let meta = match file.metadata() {
        Ok(meta) => meta,
        Err(error) => return Read::Refused(format!("it cannot be looked at ({error})")),
    };
    if is_linked(&meta) {
        return Read::Refused(
            "it is a link, a junction or another reparse point, which is not followed".into(),
        );
    }
    if !meta.is_file() {
        return Read::Refused(if meta.is_dir() {
            "it is a directory".to_string()
        } else {
            "it is not a file".to_string()
        });
    }
    let mut bytes = Vec::new();
    if let Err(error) = file.read_to_end(&mut bytes) {
        return Read::Refused(format!("it cannot be read ({error})"));
    }
    match String::from_utf8(bytes) {
        Ok(text) => Read::Text(universal_newlines(&text)),
        Err(_) => Read::Refused("it is not UTF-8 text".to_string()),
    }
}

/// Why opening a note failed, for a person: a link met where none is followed is said so.
fn opened_error(path: &Path, error: &std::io::Error) -> String {
    #[cfg(unix)]
    if error.raw_os_error() == Some(libc::ELOOP) {
        return "it is a link, which is not followed".to_string();
    }
    if path.is_dir() {
        return "it is a directory".to_string();
    }
    format!("it cannot be read ({error})")
}

/// `path` opened to read, the last component never followed: on Unix `O_NOFOLLOW` (a link
/// fails to open), and `O_NONBLOCK` so that a named pipe put there cannot hold the listing;
/// on Windows the reparse point itself is opened, and is then refused by its attributes.
fn open_unfollowed(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS (a directory opens too,
        // and is then refused as one).
        options.custom_flags(0x0020_0000 | 0x0200_0000);
    }
    options.open(path)
}

/// Python's universal newlines: `\r\n` and a lone `\r` are each `\n`.
pub fn universal_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The project `--note` is for: the one `word` names (as `ws open` resolves a word), or with
/// no word the worktree around the current directory, else the directory itself. `asked`:
/// the word, when it named a directory (the form asked for matters on Windows).
fn project_for(
    word: Option<&str>,
    prefs: &toml::Table,
) -> Result<Option<(Project, Option<OsString>)>, String> {
    let word = match word.filter(|word| !word.is_empty()) {
        Some(word) => word.to_string(),
        None => {
            let here = std::env::current_dir()
                .map_err(|error| format!("the current directory cannot be read: {error}"))?;
            let at = discover::toplevel(&here).unwrap_or(here);
            match at.to_str() {
                Some(text) => text.to_string(),
                None => {
                    return Err(format!(
                        "{} is not a Unicode path: a note cannot be recorded for it",
                        at.display()
                    ));
                }
            }
        }
    };
    // (Without the registry's entries it cannot be told which project a word names.)
    let projects = open::named(discover::discover(prefs, registry::opened()?))?;
    match open::resolve(&word, &projects) {
        Resolved::One(project) => {
            let as_path = if word.starts_with('~') {
                discover::expand(&word)
            } else {
                PathBuf::from(&word)
            };
            let asked = as_path.is_dir().then(|| OsString::from(&word));
            Ok(Some((project, asked)))
        }
        Resolved::Among(_) => Ok(None),
    }
}

/// Other text the registry holds for `session` that is established to be this same
/// directory (recorded through a link to it, say): such an entry is this directory's own.
fn also(registry: Option<&registry::Registry>, session: &str, path: &str) -> Vec<String> {
    let Some(recorded) = registry.and_then(|registry| registry.path_of(session).flatten()) else {
        return Vec::new();
    };
    let other = Path::new(recorded);
    let same = recorded != path
        && other.is_dir()
        && discover::resolve_loosely(other) == discover::resolve_loosely(Path::new(path));
    if same {
        vec![recorded.to_string()]
    } else {
        Vec::new()
    }
}

/// Where the note goes in the state directory `state`, checked: the notes directory and the
/// note itself, each not a link, a junction or another reparse point, and each what it should
/// be when it is there. Said with the paths under `shown` (the state directory as configured).
fn destination_checked(state: &Path, shown: &Path, session: &str) -> Result<PathBuf, String> {
    let dir = directory(state);
    let dir_shown = directory(shown);
    match std::fs::symlink_metadata(&dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "the notes directory ({}) cannot be looked at: {error}",
                dir_shown.display()
            ));
        }
        Ok(meta) if is_linked(&meta) => {
            return Err(format!(
                "the notes directory ({}) is a link, a junction or another reparse point: a \
                 note is not written through one",
                dir_shown.display()
            ));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(format!(
                "the notes directory ({}) is not a directory",
                dir_shown.display()
            ));
        }
        Ok(_) => {}
    }
    let note = file(state, session);
    let note_shown = file(shown, session);
    match std::fs::symlink_metadata(&note) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "the note ({}) cannot be looked at: {error}",
                note_shown.display()
            ));
        }
        Ok(meta) if is_linked(&meta) => {
            return Err(format!(
                "the note ({}) is a link, a junction or another reparse point: it is not \
                 written through, replaced or removed",
                note_shown.display()
            ));
        }
        Ok(meta) if !meta.is_file() => {
            return Err(format!("the note ({}) is not a file", note_shown.display()));
        }
        Ok(_) => {}
    }
    Ok(note)
}

/// How writing a note came out, short of both files written.
#[derive(Debug, PartialEq, Eq)]
enum NotWritten {
    /// Nothing was written: why.
    Refused(String),
    /// The note could not be put in its place: why, and what was kept of it.
    Failed(String),
    /// The note is saved, at `note`, and the state directory no longer leads to the directory
    /// established, so the registry is not written: why.
    Moved { note: PathBuf, why: String },
    /// The note is saved, and the registry could not be written: why.
    Unrecorded { why: String },
}

/// The writes, after every check of `save`, under the registry's lock (`guard`): the notes
/// directory made private, then the note, then the registry (`record`, given the lock). Each
/// is done in the established directory itself (`guard.established()`), so the two files are
/// in the one directory whatever happens to a link meanwhile.
///
/// Before the notes directory, and before the note (with the destination), the whole of the
/// lock is asked again (`guard.still()`: the lock file's path still names the file held, and
/// the configured state directory, `guard.configured()`, which names the paths in messages,
/// still leads to the established one by its identity); and once more as the last thing
/// before the note's rename, its temporary file written and flushed (`fs::atomic_write_if`,
/// which removes the temporary file when the answer is no, unless the note has just gone). A
/// change at any of those is a refusal with nothing written (a notes directory already made is left). After the note, the
/// state directory alone is asked before the registry (`Moved` when it no longer leads there),
/// and `record` (`registry::write`) asks the whole of the lock again as its last look, so a
/// lock file removed or replaced after the note is `Unrecorded`. The note and the registry
/// stay two writes: what changes between a last question and a rename is not seen.
///
/// `between` is told which is next before it is asked (for tests: `"notes"`, `"note"`,
/// `"rename"`, the last-moment question of the note's rename, its temporary file written,
/// and `"registry"`).
fn persist(
    guard: &Guard,
    session: &str,
    text: &str,
    record: &dyn Fn(&Guard) -> Result<(), String>,
    between: &mut dyn FnMut(&str),
) -> Result<(), NotWritten> {
    let (shown, established) = (guard.configured(), guard.established());
    between("notes");
    guard.still().map_err(NotWritten::Refused)?;
    let dir = directory(established);
    fs::private_dir(&dir).map_err(|error| {
        NotWritten::Refused(format!(
            "the notes directory ({}) could not be made: {error}",
            directory(shown).display()
        ))
    })?;
    between("note");
    let note = destination_checked(established, shown, session)
        .and_then(|note| guard.still().map(|()| note))
        .map_err(NotWritten::Refused)?;
    // The last look before the note's rename: why it was refused, when it was.
    let lost = Cell::new(None);
    let mut still = || {
        between("rename");
        match guard.still() {
            Ok(()) => true,
            Err(why) => {
                lost.set(Some(why));
                false
            }
        }
    };
    let written = fs::atomic_write_if(&note, text.as_bytes(), Some(fs::PRIVATE), &mut still);
    match written {
        Ok(true) => {}
        Ok(false) => {
            // (`still` says why whenever it answers no.)
            return Err(NotWritten::Refused(lost.take().unwrap_or_else(|| {
                format!(
                    "the registry's lock was found changed as the note ({}) was about to be \
                     replaced",
                    file(shown, session).display()
                )
            })));
        }
        Err(error) => {
            return Err(NotWritten::Failed(format!(
                "the note ({}) could not be written: {error}. Nothing was recorded",
                file(shown, session).display()
            )));
        }
    }
    between("registry");
    if let Err(why) = guard.still_established() {
        return Err(NotWritten::Moved { note, why });
    }
    record(guard).map_err(|why| NotWritten::Unrecorded { why })
}

/// The note's critical section, under the registry's lock (`guard`): the project looked at
/// again (still a directory), the registry read whole and the name held to it, the note's
/// destination checked, then `persist`, which asks the whole of the lock again (the lock
/// file still the one held, the state directory still the one established) before each of
/// its writes and at the last moment before the note's rename. `taken` is set
/// when the registry's own writer finds the name given to another directory (which, with
/// every writer locking, only one that does not lock can have done since the first read).
fn locked(
    guard: &Guard,
    session: &str,
    path: &str,
    text: &str,
    taken: &Cell<bool>,
) -> Result<(), NotWritten> {
    let state = guard.configured();
    // With the lock held, the project looked at again (plan 2.6d, E): still a directory.
    if !Path::new(path).is_dir() {
        return Err(NotWritten::Refused(format!("{path} is not a directory")));
    }
    // The registry: one this program would not rewrite is refused before anything is
    // written, and so is a name another directory holds.
    let found = registry::under(guard, "nothing was written").map_err(NotWritten::Refused)?;
    let recorded = match found.0 {
        registry::Found::Absent => None,
        registry::Found::Whole(registry) => Some(registry),
        registry::Found::Refused(why) => {
            return Err(NotWritten::Refused(format!(
                "the workspace registry ({}) is not one this program rewrites ({why}), and a \
                 note is recorded there as the project's opening: put it right or move it \
                 away yourself",
                guard.shown_registry().display()
            )));
        }
    };
    lock::held_for_a_test();
    let also = also(recorded.as_ref(), session, path);
    if let Some(registry) = &recorded {
        match registry.path_of(session) {
            None => {}
            Some(Some(known)) if known == path || also.iter().any(|same| same == known) => {}
            Some(known) => return Err(NotWritten::Refused(registry::taken(session, known, path))),
        }
    }
    // The destination.
    destination_checked(guard.established(), state, session).map_err(NotWritten::Refused)?;
    // Asked again of the registry as it is when it is written: a name given to another
    // directory after the checks above is not taken over (`registry::write` refuses it too).
    let free = |registry: Option<&registry::Registry>| match registry
        .and_then(|registry| registry.path_of(session))
    {
        None => Ok(()),
        Some(Some(known)) if known == path || also.iter().any(|same| same == known) => Ok(()),
        Some(known) => {
            taken.set(true);
            Err(registry::taken(session, known, path))
        }
    };
    let record = |guard: &Guard| {
        registry::write(
            guard,
            session,
            path,
            &also,
            &crate::core::time::now_iso(),
            &free,
            &mut |_| {},
        )
    };
    persist(guard, session, text, &record, &mut |_| {})
}

/// `ws resume [project] --note TEXT`.
pub fn save(word: Option<&str>, text: &str, prefs: &toml::Table) -> ExitCode {
    let refuse = |why: &str| {
        super::fail(&format!("{why}. Nothing was written"));
        ExitCode::FAILURE
    };
    let (project, asked) = match project_for(word, prefs) {
        Ok(Some(found)) => found,
        Ok(None) => {
            super::fail("project not found or ambiguous; give its path");
            return ExitCode::from(2);
        }
        Err(why) => return refuse(&why),
    };
    // The project: its name, its directory, a path the registry can hold, the boundary.
    let session = match identity::of(&project) {
        Ok(session) => session,
        Err(why) => return refuse(&why),
    };
    let Some(path) = project.path.to_str().map(str::to_string) else {
        return refuse(&format!(
            "{} is not a Unicode path: it cannot be recorded faithfully",
            project.path.display()
        ));
    };
    let resolved = discover::resolve_loosely(&project.path);
    if let Err(why) = identity::established_for_open(asked.as_deref(), &project.path, &resolved) {
        return refuse(&why);
    }
    if !project.path.is_dir() {
        return refuse(&format!("{path} is not a directory"));
    }
    // The state directory, established (made when absent) before the lock is taken in it.
    let state = match crate::core::paths::state_dir() {
        Ok(state) => state,
        Err(error) => return refuse(&error.to_string()),
    };
    let established = match lock::establish(&state) {
        Ok(established) => established,
        Err(why) => return refuse(&why),
    };
    let label = project.label().to_string_lossy().into_owned();
    let taken = Cell::new(false);
    // The critical section, its lock let go before anything is said.
    let outcome = match established.lock() {
        Ok(guard) => {
            let outcome = locked(&guard, &session, &path, text, &taken);
            drop(guard);
            outcome
        }
        Err(why) => {
            // (It says itself that nothing was changed.)
            super::fail(&why);
            return ExitCode::FAILURE;
        }
    };
    match outcome {
        // (A reader that has gone away is not a failure: both files are written.)
        Ok(()) => super::print(&format!("Note saved for {label}\n")),
        Err(NotWritten::Refused(why)) => refuse(&why),
        Err(NotWritten::Failed(why)) => {
            super::fail(&why);
            ExitCode::FAILURE
        }
        Err(NotWritten::Moved { note, why }) => {
            super::fail(&format!(
                "the note for {label} was saved ({}), and the workspace registry was not \
                 updated: {why}. The note is kept where it was written, where the state \
                 directory no longer leads, and this project's opening is not recorded",
                note.display()
            ));
            ExitCode::FAILURE
        }
        Err(NotWritten::Unrecorded { why }) => {
            let after = if taken.get() {
                "The note is kept. The name was given to another directory in the registry \
                 after the note's checks, so this project's opening is not recorded"
            } else {
                "The note is kept; once the registry can be written, the same command records it"
            };
            super::fail(&format!(
                "the note for {label} was saved ({}), and the workspace registry was not \
                 updated: {why}. {after}",
                file(&state, &session).display()
            ));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_are_read_as_the_python_reads_them() {
        assert_eq!(
            universal_newlines("one\r\ntwo\rthree\n"),
            "one\ntwo\nthree\n"
        );
        assert_eq!(universal_newlines("\r\r\n\n"), "\n\n\n");
        assert_eq!(universal_newlines("\u{1f600}\r"), "\u{1f600}\n");
    }

    // (How the state directory is established, and held to that directory by its identity,
    // is `lock.rs`'s, and tested there.)

    /// `persist` in a scratch directory of this test's own (made new: one already there is
    /// neither used nor removed) holding two state directories, `one` and `two`, and `state`,
    /// a link to `one`, under the registry's lock taken through `state`; the link is pointed
    /// at `two` just before the step `when` (or never). Gives the directory, `one` and `two`
    /// (resolved), what came of it, and whether the registry was written.
    #[cfg(unix)]
    fn persisted_moving(
        name: &str,
        when: Option<&str>,
    ) -> (PathBuf, PathBuf, PathBuf, Result<(), NotWritten>, bool) {
        let root = std::env::temp_dir().join(format!(
            "ws-notes-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        std::fs::create_dir(&root).unwrap();
        let link = root.join("state");
        for dir in ["one", "two"] {
            std::fs::create_dir(root.join(dir)).unwrap();
        }
        let (one, two) = (
            root.join("one").canonicalize().unwrap(),
            root.join("two").canonicalize().unwrap(),
        );
        std::os::unix::fs::symlink(&one, &link).unwrap();
        let guard = lock::take(&link).unwrap();
        assert_eq!(guard.established(), one);
        assert_eq!(guard.configured(), link);
        let recorded = Cell::new(false);
        let record = |guard: &Guard| {
            assert_eq!(guard.registry(), one.join("workspaces.json"));
            recorded.set(true);
            Ok(())
        };
        let outcome = persist(&guard, "s-1", "the note", &record, &mut |step| {
            if Some(step) == when {
                std::fs::remove_file(&link).unwrap();
                std::os::unix::fs::symlink(&two, &link).unwrap();
            }
        });
        drop(guard);
        let recorded = recorded.get();
        (root, one, two, outcome, recorded)
    }

    /// The owner's decision on #248: the note and the registry are written in the established
    /// directory and nowhere else; the state directory pointed elsewhere before the notes
    /// directory or the note stops everything, and after the note stops the registry, the
    /// note kept and said to be where it is.
    #[cfg(unix)]
    #[test]
    fn the_note_and_the_registry_are_written_in_the_established_directory_alone() {
        let note_in = |dir: &Path| dir.join("notes").join("s-1.txt");

        let (root, one, two, outcome, recorded) = persisted_moving("unmoved", None);
        assert_eq!(outcome, Ok(()));
        assert!(recorded);
        assert_eq!(std::fs::read_to_string(note_in(&one)).unwrap(), "the note");
        assert!(!two.join("notes").exists());
        std::fs::remove_dir_all(&root).unwrap();

        for (name, when) in [
            ("before-notes", "notes"),
            ("before-note", "note"),
            ("before-rename", "rename"),
        ] {
            let (root, one, two, outcome, recorded) = persisted_moving(name, Some(when));
            assert!(
                matches!(&outcome, Err(NotWritten::Refused(why)) if why.contains(") no longer leads to ")),
                "{name}: {outcome:?}"
            );
            assert!(!recorded, "{name}");
            assert!(!note_in(&one).exists(), "{name}");
            // The notes directory is made (in `one`) before the note's questions, and only
            // there; the note's temporary file is not left in it.
            assert_eq!(one.join("notes").exists(), when != "notes", "{name}");
            if when != "notes" {
                assert_eq!(left_in(&one.join("notes")), Vec::<String>::new(), "{name}");
            }
            assert!(!two.join("notes").exists(), "{name}");
            std::fs::remove_dir_all(&root).unwrap();
        }

        let (root, one, two, outcome, recorded) =
            persisted_moving("before-registry", Some("registry"));
        match &outcome {
            Err(NotWritten::Moved { note, why }) => {
                assert_eq!(note, &note_in(&one));
                assert!(why.contains(") no longer leads to "), "{why}");
            }
            other => panic!("{other:?}"),
        }
        assert!(!recorded);
        assert_eq!(std::fs::read_to_string(note_in(&one)).unwrap(), "the note");
        assert!(!two.join("notes").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The names in `dir`, sorted.
    #[cfg(unix)]
    fn left_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// `persist` in a scratch directory of this test's own (made new: one already there is
    /// neither used nor removed), its state directory `state` (a plain one), under the
    /// registry's lock, with the registry's own writer as `record`; the lock file is removed
    /// (`how`: `"removed"`) or another file is renamed over it (`"replaced"`) just before the
    /// step `when` (or never). Gives the scratch directory, the state directory and what came
    /// of it.
    #[cfg(unix)]
    fn persisted_with_the_lock_file(
        how: &str,
        when: Option<&str>,
    ) -> (PathBuf, PathBuf, Result<(), NotWritten>) {
        let root = std::env::temp_dir().join(format!(
            "ws-notes-lock-{how}-{}-{}-{}",
            when.unwrap_or("never"),
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        std::fs::create_dir(&root).unwrap();
        let state = root.join("state");
        let guard = lock::take(&state).unwrap();
        let lock_file = guard.lock_file();
        let record = |guard: &Guard| {
            registry::write(
                guard,
                "s-1",
                "/p",
                &[],
                "2026-12-18T00:00:00+00:00",
                &|_| Ok(()),
                &mut |_| {},
            )
        };
        let outcome = persist(&guard, "s-1", "the note", &record, &mut |step| {
            if Some(step) == when {
                if how == "removed" {
                    std::fs::remove_file(&lock_file).unwrap();
                } else {
                    let other = root.join("another-file");
                    std::fs::write(&other, b"").unwrap();
                    std::fs::rename(&other, &lock_file).unwrap();
                }
            }
        });
        drop(guard);
        (root, state, outcome)
    }

    /// The whole of the lock (the lock file still the one held, as well as the state directory
    /// still the one established) is asked before each of the note's writes: the lock file
    /// removed, or replaced, before the notes directory, before the note, or at the last moment
    /// before the note's rename (its temporary file written) is a refusal, with no note and no
    /// temporary file left, and nothing but the notes directory (when it was already made) and
    /// what the test left at the lock's path in the state directory. After the note, the
    /// registry's own last look refuses it, and that is the partial outcome: the note kept,
    /// the registry not written.
    #[cfg(unix)]
    #[test]
    fn the_whole_of_the_lock_is_asked_before_each_write_of_a_note() {
        let (root, state, outcome) = persisted_with_the_lock_file("unchanged", None);
        assert_eq!(outcome, Ok(()));
        assert_eq!(
            std::fs::read_to_string(state.join("notes").join("s-1.txt")).unwrap(),
            "the note"
        );
        assert!(state.join("workspaces.json").is_file());
        std::fs::remove_dir_all(&root).unwrap();

        let gone = ") was removed or replaced while it was held";
        for how in ["removed", "replaced"] {
            for when in ["notes", "note", "rename"] {
                let (root, state, outcome) = persisted_with_the_lock_file(how, Some(when));
                let case = format!("the lock file {how} before {when}");
                assert!(
                    matches!(&outcome, Err(NotWritten::Refused(why)) if why.starts_with("the workspace registry's lock file (") && why.ends_with(gone)),
                    "{case}: {outcome:?}"
                );
                let mut expected = Vec::new();
                if how == "replaced" {
                    expected.push(lock::NAME.to_string());
                }
                if when != "notes" {
                    expected.push("notes".to_string());
                    assert_eq!(
                        left_in(&state.join("notes")),
                        Vec::<String>::new(),
                        "{case}"
                    );
                }
                expected.sort();
                assert_eq!(left_in(&state), expected, "{case}");
                std::fs::remove_dir_all(&root).unwrap();
            }

            let (root, state, outcome) = persisted_with_the_lock_file(how, Some("registry"));
            match &outcome {
                Err(NotWritten::Unrecorded { why }) => assert!(
                    why.contains(gone) && why.contains(", so the workspace registry ("),
                    "{how}: {why}"
                ),
                other => panic!("the lock file {how} after the note: {other:?}"),
            }
            assert_eq!(
                std::fs::read_to_string(state.join("notes").join("s-1.txt")).unwrap(),
                "the note"
            );
            assert_eq!(left_in(&state.join("notes")), ["s-1.txt"]);
            let mut expected = vec!["notes".to_string()];
            if how == "replaced" {
                expected.push(lock::NAME.to_string());
            }
            expected.sort();
            assert_eq!(left_in(&state), expected, "{how}: the registry was written");
            std::fs::remove_dir_all(&root).unwrap();
        }
    }
}
