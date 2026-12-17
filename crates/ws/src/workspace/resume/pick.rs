//! The directory a picked row names, held from the list to its use (the owner's decisions
//! L8, M3 and Q.8).
//!
//! When the picker is offered its rows, each row's directory is opened and its identity
//! read through that handle (Unix: device and inode; Windows: volume and file id), and the
//! handle is kept for the picker's life: while it is open the directory's identity cannot
//! be given to another, so "the same identity" means the same directory. The handle is
//! never inherited by a program this process starts (close-on-exec; not inheritable on
//! Windows), it reads nothing in the directory, and on Windows it lets others read, write,
//! rename and delete as they would.
//!
//! Before a row's directory is held, after the pick and again immediately before the open's
//! first effect, on Windows the workspace boundary is checked first, on the path's text and
//! on the text it resolved to when it was listed (a local junction or link to a share is
//! refused there, and no network path is touched that the boundary refuses); then the path
//! is opened again and must be a
//! directory with the identity it had when listed; then it must be one that can be listed
//! and entered. Anything else is a refusal, with nothing opened: a directory that has gone
//! or is no longer one, one replaced by another (a directory, or a link to one), one whose
//! identity cannot be read now or could not be when it was listed, one that cannot be
//! entered or listed. Unknown is never permission.
//!
//! What this does not do: a directory replaced after the last look and before the
//! session's own program starts in it is not seen; the check narrows that window, and the
//! open's executor looks at the directory once more itself. It is not a sandbox.

use std::path::Path;

use crate::core::owned::Identity;

/// A row's directory as it was when listed.
pub struct Held {
    /// Its identity then, or why it could not be read.
    identity: Result<Identity, String>,
    /// Kept open for the picker's life.
    _handle: Option<std::fs::File>,
}

/// Open `path` as a directory, following a link to one (a row is the directory its path
/// leads to), and read its identity through the handle.
fn opened(path: &Path) -> std::io::Result<(std::fs::File, Identity)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        // O_PATH (Linux): the directory is not read, so a directory that cannot be read is
        // still held and identified; only the way to it must be searchable.
        #[cfg(target_os = "linux")]
        options.custom_flags(libc::O_DIRECTORY | libc::O_PATH);
        #[cfg(not(target_os = "linux"))]
        options.custom_flags(libc::O_DIRECTORY);
        let file = options.open(path)?;
        let meta = file.metadata()?;
        if !meta.is_dir() {
            return Err(std::io::Error::from(std::io::ErrorKind::NotADirectory));
        }
        let identity = Identity {
            device: meta.dev(),
            file: u128::from(meta.ino()),
        };
        Ok((file, identity))
    }
    #[cfg(windows)]
    {
        let (file, identity, directory) = crate::core::owned::followed_directory(path)?;
        if !directory {
            return Err(std::io::Error::from(std::io::ErrorKind::NotADirectory));
        }
        Ok((file, identity))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(std::io::Error::other("no file identity on this system"))
    }
}

/// `path`, held as it is now. On Windows a path outside the workspace boundary, as written
/// or as `resolved` when it was listed (a local junction to a share, say), is not opened at
/// all (it would not be opened as a workspace either).
pub fn hold(path: &Path, resolved: &Path) -> Held {
    if let Err(why) = boundary(path, resolved) {
        return Held {
            identity: Err(why),
            _handle: None,
        };
    }
    match opened(path) {
        Ok((file, identity)) => Held {
            identity: Ok(identity),
            _handle: Some(file),
        },
        Err(error) => Held {
            identity: Err(error.to_string()),
            _handle: None,
        },
    }
}

/// Windows: the workspace boundary, on the path as written and as it resolved when it was
/// listed, from their text and the system's record of their drives only: nothing at the
/// path is opened. Elsewhere nothing.
fn boundary(path: &Path, resolved: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::workspace::identity::established_for_open(None, path, resolved)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, resolved);
        Ok(())
    }
}

/// Whether `path` can be entered and listed by this process.
fn enterable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(text) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return Err("its path holds a NUL".to_string());
        };
        // SAFETY: a NUL-terminated path that outlives the call.
        if unsafe { libc::access(text.as_ptr(), libc::R_OK | libc::X_OK) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::read_dir(path)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// Look at the picked row's directory again: `Ok` when it is still the one listed and can
/// be entered; otherwise why it is refused, as it is said (`ws: <why>`).
pub fn again(path: &Path, resolved: &Path, held: &Held) -> Result<(), String> {
    let shown = path.display();
    boundary(path, resolved).map_err(|why| format!("{why}; nothing was opened"))?;
    let listed = match &held.identity {
        Ok(identity) => *identity,
        Err(why) => {
            return Err(format!(
                "{shown} could not be identified when it was listed ({why}); nothing was \
                 opened"
            ));
        }
    };
    let now = match opened(path) {
        Ok((_, identity)) => identity,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            // (The Python's words, kept.)
            return Err(format!(
                "{shown} is no longer a directory; nothing was opened"
            ));
        }
        Err(error) => {
            return Err(format!(
                "{shown} cannot be looked at now ({error}), so it is not known to be the \
                 directory that was listed; nothing was opened"
            ));
        }
    };
    if now != listed {
        return Err(format!(
            "{shown} is not the directory that was listed: another directory (or a link to \
             one) has taken its place since; nothing was opened"
        ));
    }
    enterable(path)
        .map_err(|why| format!("{shown} cannot be entered and listed ({why}); nothing was opened"))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// M3: a path on a local drive that resolved, when it was listed, to a share (through a
    /// junction or a link) is refused on its text, and nothing at it is opened to be held.
    #[test]
    fn a_path_that_resolved_to_a_share_is_refused_before_anything_is_opened() {
        let (path, resolved) = (Path::new(r"C:\projects\p"), Path::new(r"\\server\share\p"));
        let refused = boundary(path, resolved).unwrap_err();
        assert!(refused.contains("as resolved"), "{refused}");
        let held = hold(path, resolved);
        assert!(held._handle.is_none(), "it was opened");
        assert_eq!(held.identity, Err(refused.clone()));
        let again = again(path, resolved, &held).unwrap_err();
        assert!(again.starts_with(&refused), "{again}");
    }
}
