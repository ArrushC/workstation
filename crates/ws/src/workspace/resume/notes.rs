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
//! (Writing a note is the next step's.)

use std::io::Read as _;
use std::path::{Path, PathBuf};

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
}
