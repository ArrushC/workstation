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
//! has passed: the project (its session name, a directory, a path the registry can hold,
//! on Windows inside the workspace boundary); the state directory (the owner's decision on
//! #248: it may be a link or a junction, or be reached through one, and where it resolves
//! is the boundary; one that leads nowhere or is not a directory is refused); the registry
//! (one this program would not rewrite, damaged or of another version, is refused, and so
//! is a name another directory holds); the note's destination (a notes directory or a note
//! that is a link, a junction or another reparse point, or that is not a directory or a
//! file, is refused). Then the notes directory is made private (0700), the destination and
//! the state directory's resolution are checked again, and the note is written whole and
//! private (0600), through a temporary file and a rename; then, if the state directory
//! still resolves where it did, the registry's entry for the project is written. When the
//! note is saved and the registry then is not written, that partial outcome is said and the
//! status is 1: the note is not taken back, and the two files are not one transaction.
//! Nothing here locks the registry (stage 2.6d).
//!
//! What is checked is checked on paths, a moment before they are used: a link put in place
//! (or the state directory's link pointed elsewhere) between the last check and the write is
//! not seen. That window is narrow (the state and notes directories are the person's own)
//! and is not closed: this is no sandbox against the person's own filesystem.

use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::core::fs;
use crate::workspace::discover::{self, Project};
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
    let projects = open::named(discover::discover(prefs))?;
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

/// Where the note goes, checked: the notes directory and the note itself, each not a link,
/// a junction or another reparse point, and each what it should be when it is there.
fn destination_checked(state: &Path, session: &str) -> Result<PathBuf, String> {
    let dir = directory(state);
    match std::fs::symlink_metadata(&dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "the notes directory ({}) cannot be looked at: {error}",
                dir.display()
            ));
        }
        Ok(meta) if is_linked(&meta) => {
            return Err(format!(
                "the notes directory ({}) is a link, a junction or another reparse point: a \
                 note is not written through one",
                dir.display()
            ));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(format!(
                "the notes directory ({}) is not a directory",
                dir.display()
            ));
        }
        Ok(_) => {}
    }
    let note = file(state, session);
    match std::fs::symlink_metadata(&note) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "the note ({}) cannot be looked at: {error}",
                note.display()
            ));
        }
        Ok(meta) if is_linked(&meta) => {
            return Err(format!(
                "the note ({}) is a link, a junction or another reparse point: it is not \
                 written through, replaced or removed",
                note.display()
            ));
        }
        Ok(meta) if !meta.is_file() => {
            return Err(format!("the note ({}) is not a file", note.display()));
        }
        Ok(_) => {}
    }
    Ok(note)
}

/// The state directory as it is established for writing (the owner's decision on #248): where
/// the configured one resolves, links and junctions on the way (it or an ancestor) followed, as
/// a person may keep `~/.local/state` or the state directory itself elsewhere. Absent, it is
/// made (as before: the note's and the registry's writes made it); a link that leads nowhere,
/// a path that cannot be looked at, or anything but a directory is refused. The note and the
/// registry are written only while the configured directory still resolves to what this
/// returned (`still_established`).
fn established_state(configured: &Path) -> Result<PathBuf, String> {
    match std::fs::symlink_metadata(configured) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(configured).map_err(|error| {
                format!(
                    "the state directory ({}) could not be made: {error}",
                    configured.display()
                )
            })?;
        }
        Err(error) => {
            return Err(format!(
                "the state directory ({}) cannot be looked at: {error}",
                configured.display()
            ));
        }
        Ok(_) => {}
    }
    match std::fs::metadata(configured) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            return Err(format!(
                "the state directory ({}) is not a directory",
                configured.display()
            ));
        }
        Err(error) => {
            return Err(format!(
                "the state directory ({}) leads nowhere that can be used: {error}",
                configured.display()
            ));
        }
    }
    discover::resolve(configured).ok_or_else(|| {
        format!(
            "the state directory ({}) cannot be resolved",
            configured.display()
        )
    })
}

/// Whether the configured state directory still resolves to `established`.
fn still_established(configured: &Path, established: &Path) -> Result<(), String> {
    match discover::resolve(configured) {
        Some(now) if now == established => Ok(()),
        Some(now) => Err(format!(
            "the state directory ({}) now resolves to {}, not {}",
            configured.display(),
            now.display(),
            established.display()
        )),
        None => Err(format!(
            "the state directory ({}) can no longer be resolved",
            configured.display()
        )),
    }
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
    // The registry: one this program would not rewrite is refused before anything is
    // written, and so is a name another directory holds.
    let state = match crate::core::paths::state_dir() {
        Ok(state) => state,
        Err(error) => return refuse(&error.to_string()),
    };
    let established = match established_state(&state) {
        Ok(established) => established,
        Err(why) => return refuse(&why),
    };
    let registry_file = state.join("workspaces.json");
    let recorded = match registry::read(&registry_file).0 {
        registry::Found::Absent => None,
        registry::Found::Whole(registry) => Some(registry),
        registry::Found::Refused(why) => {
            return refuse(&format!(
                "the workspace registry ({}) is not one this program rewrites ({why}), and a \
                 note is recorded there as the project's opening: put it right or move it \
                 away yourself",
                registry_file.display()
            ));
        }
    };
    let also = also(recorded.as_ref(), &session, &path);
    if let Some(registry) = &recorded {
        match registry.path_of(&session) {
            None => {}
            Some(Some(known)) if known == path || also.iter().any(|same| same == known) => {}
            Some(known) => return refuse(&registry::taken(&session, known, &path)),
        }
    }
    // The destination.
    let note = match destination_checked(&state, &session) {
        Ok(note) => note,
        Err(why) => return refuse(&why),
    };
    // Written: the directory private, then the note whole and private.
    let dir = directory(&state);
    if let Err(error) = fs::private_dir(&dir) {
        return refuse(&format!(
            "the notes directory ({}) could not be made: {error}",
            dir.display()
        ));
    }
    if let Err(why) =
        destination_checked(&state, &session).and_then(|_| still_established(&state, &established))
    {
        return refuse(&why);
    }
    if let Err(error) = fs::atomic_write(&note, text.as_bytes(), Some(fs::PRIVATE)) {
        return refuse(&format!(
            "the note ({}) could not be written: {error}",
            note.display()
        ));
    }
    let label = project.label().to_string_lossy().into_owned();
    // Asked again of the registry as it is when it is written: a name another directory
    // took after the checks above is not taken over (`registry::record_also_at` refuses it too).
    let taken = std::cell::Cell::new(false);
    let free = |registry: Option<&registry::Registry>| match registry
        .and_then(|registry| registry.path_of(&session))
    {
        None => Ok(()),
        Some(Some(known)) if known == path || also.iter().any(|same| same == known) => Ok(()),
        Some(known) => {
            taken.set(true);
            Err(registry::taken(&session, known, &path))
        }
    };
    // The registry beside the note: only while the state directory still resolves to the one
    // established above (never a note in one and the registry's entry in another).
    let recorded = still_established(&state, &established).and_then(|()| {
        registry::record_also_at(
            &registry_file,
            &session,
            &path,
            &also,
            &crate::core::time::now_iso(),
            &free,
            &mut |_| {},
        )
    });
    if let Err(why) = recorded {
        let after = if taken.get() {
            "The note is kept. The name was given to another directory in the registry after \
             the note's checks, so this project's opening is not recorded"
        } else {
            "The note is kept; once the registry can be written, the same command records it"
        };
        super::fail(&format!(
            "the note for {label} was saved ({}), and the workspace registry was not \
             updated: {why}. {after}",
            note.display()
        ));
        return ExitCode::FAILURE;
    }
    // (A reader that has gone away is not a failure: both files are written.)
    super::print(&format!("Note saved for {label}\n"))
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

    /// The note and the registry are written only while the state directory resolves where
    /// it was established: a link pointed elsewhere, or taken away, in between is seen; an
    /// absent state directory is made.
    #[cfg(unix)]
    #[test]
    fn the_state_directory_is_held_to_where_it_was_established() {
        let root = std::env::temp_dir().join(format!(
            "ws-notes-state-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        // This test's own, made new: one already there is neither used nor removed.
        std::fs::create_dir(&root).unwrap();
        let (one, two, link) = (root.join("one"), root.join("two"), root.join("state"));
        std::fs::create_dir(&one).unwrap();
        std::fs::create_dir(&two).unwrap();
        std::os::unix::fs::symlink(&one, &link).unwrap();
        let established = established_state(&link).unwrap();
        assert_eq!(established, one.canonicalize().unwrap());
        assert_eq!(still_established(&link, &established), Ok(()));
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&two, &link).unwrap();
        let why = still_established(&link, &established).unwrap_err();
        assert!(why.contains(") now resolves to "), "{why}");
        std::fs::remove_file(&link).unwrap();
        let why = still_established(&link, &established).unwrap_err();
        assert!(why.ends_with(") can no longer be resolved"), "{why}");
        let absent = root.join("absent").join("state");
        assert_eq!(
            established_state(&absent).unwrap(),
            absent.canonicalize().unwrap()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
