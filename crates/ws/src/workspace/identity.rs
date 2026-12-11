//! A workspace's session name: `<label>-<six hex digits>`.
//!
//! This is a contract with everything that already holds one: the registry's keys
//! (`workspaces.json`), herdr-core's terminal names, zellij's sessions and `ws resume`'s
//! note files (`notes/<session>.txt`). It is the Python's `session_name`, byte for byte:
//!
//! - the digits are the first six of the SHA-256 of the project's resolved path, as the
//!   bytes the operating system holds for it on Unix, and as UTF-8 on Windows;
//! - the label has every run of characters outside `A-Za-z0-9._-` made one `-`, loses
//!   leading and trailing `-` and `.`, is `project` when nothing is left, and is cut to 24
//!   characters.
//!
//! A path Windows holds that is not Unicode (an unpaired surrogate) has no UTF-8, and the
//! Python cannot name it either (it stops with an encoding error). It is refused here by
//! name: it is never given a name made from some other bytes.

use std::ffi::OsStr;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::discover::{self, Project};

/// The bytes of a path that the name's digits are made from, or why there are none.
fn hashed_bytes(real: &Path) -> Result<Vec<u8>, String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(real.as_os_str().as_bytes().to_vec())
    }
    #[cfg(not(unix))]
    {
        real.to_str()
            .map(|text| text.as_bytes().to_vec())
            .ok_or_else(|| {
                format!(
                    "{} is not a Unicode path: it has no session name",
                    real.display()
                )
            })
    }
}

/// A label as a session name holds it. (A character outside ASCII is outside the kept set
/// whatever it is, so a name that is not UTF-8 gives what its lossy reading gives.)
fn clean(label: &OsStr) -> String {
    let label = label.to_string_lossy();
    let mut out = String::new();
    let mut in_run = false;
    for c in label.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    let out = out.trim_matches(['-', '.']);
    if out.is_empty() {
        "project".to_string()
    } else {
        out.to_string()
    }
}

/// The session name of the project at `path` (resolved here, as far as it exists) under
/// `label`.
pub fn session_name(path: &Path, label: &OsStr) -> Result<String, String> {
    let real = if path.is_absolute() {
        discover::resolve_loosely(path)
    } else {
        let here = std::env::current_dir().map_err(|error| error.to_string())?;
        discover::resolve_loosely(&here.join(path))
    };
    let digest = Sha256::digest(hashed_bytes(&real)?);
    let hex: String = digest.iter().take(3).map(|b| format!("{b:02x}")).collect();
    let label: String = clean(label).chars().take(24).collect();
    Ok(format!("{label}-{hex}"))
}

/// What kind of drive a Windows path's letter is, as far as it matters here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    /// A disk of this machine's (fixed, removable, optical, a RAM disk).
    Local,
    /// A network drive, or one redirected to another machine.
    Remote,
    /// The system could not say.
    Unknown,
}

/// Whether a Windows path is one whose session name is established to be the name every
/// earlier version gave it (the owner's decision H3, and the boundary measured at stage
/// 2.4b's step 0). Text only, so it is the same on every system and is tested on all:
/// `asked` is the path as the person gave it (`None` for one that was found, not typed),
/// `resolved` the project's path as resolved, `here` the current directory, `drive` what
/// the system says of the resolved path's drive.
///
/// Established: a path on a local drive, `X:\…`, under 260 UTF-16 units, asked for
/// plainly (in any case, with either slash, through a junction or by a short name: all
/// measured to give one name in both programs).
///
/// Not established, and so refused before anything is written, started or handed back:
/// a path asked for in the extended form (`\\?\…`: measured to be given ANOTHER name
/// than the same directory asked for plainly) or as a device (`\\.\…`); a relative path
/// when the current directory is itself in the extended form; anything that does not
/// resolve to a drive path (a share, a volume by its GUID, a device); 260 units or more
/// (measured: the two programs differ there); a drive that is not this machine's own.
pub fn windows_boundary(
    asked: Option<&str>,
    resolved: &str,
    here: &str,
    drive: Drive,
) -> Result<(), String> {
    let slashed = |text: &str| text.replace('/', "\\");
    if let Some(asked) = asked {
        let asked = slashed(asked);
        if asked.starts_with(r"\\?\") || asked.starts_with(r"\\.\") {
            return Err(format!(
                "it was asked for in the extended form ({asked}), which is given another \
                 workspace name than the same directory asked for plainly: ask for it as \
                 an ordinary path"
            ));
        }
        let absolute = asked.starts_with('\\') || asked.chars().nth(1) == Some(':');
        if !absolute && slashed(here).starts_with(r"\\?\") {
            return Err(
                "it is a relative path and the current directory is in the extended form \
                 (\\\\?\\…): give the whole path"
                    .to_string(),
            );
        }
    }
    let mut chars = resolved.chars();
    let drive_path = matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(letter), Some(':'), Some('\\')) if letter.is_ascii_alphabetic()
    );
    if !drive_path {
        return Err(format!(
            "it resolves to {resolved}, which is not a path on a drive of this machine (a \
             network share, a volume or a device): its workspace name is not established \
             to be the one earlier versions gave it"
        ));
    }
    let units = resolved.encode_utf16().count();
    if units >= 260 {
        return Err(format!(
            "its path is {units} UTF-16 units long, and from 260 on its workspace name is \
             not the one earlier versions gave it"
        ));
    }
    match drive {
        Drive::Local => Ok(()),
        Drive::Remote => Err(format!(
            "drive {} is a network or redirected drive: its workspace name is not \
             established to be the one earlier versions gave it",
            &resolved[..2]
        )),
        Drive::Unknown => Err(format!(
            "what kind of drive {} is could not be read, so it is not known to be this \
             machine's own",
            &resolved[..2]
        )),
    }
}

/// What kind of drive `root` (`X:\`) is, from the system's own record of it: nothing on
/// the drive is opened and no share is asked anything.
#[cfg(windows)]
pub fn drive_of(root: &str) -> Drive {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let wide: Vec<u16> = OsStr::new(root).encode_wide().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
    match unsafe { GetDriveTypeW(wide.as_ptr()) } {
        // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK.
        2 | 3 | 5 | 6 => Drive::Local,
        // DRIVE_REMOTE.
        4 => Drive::Remote,
        // DRIVE_UNKNOWN, DRIVE_NO_ROOT_DIR, anything else.
        _ => Drive::Unknown,
    }
}

/// Whether the workspace at `project` (a path already resolved) may be recorded and
/// opened under its session name: `asked` is the path as the person gave it, when they
/// gave one. `Err` says why not; the caller refuses before anything is written, started
/// or handed back to the shell. (The read-only forms show such a project all the same.)
///
/// Unix: every path has the name earlier versions gave it (it is made from the path's
/// own bytes). What cannot be done with a path that is not UTF-8 is record it: the
/// registry is JSON, and such a path has no faithful text (decision H5).
pub fn established(asked: Option<&OsStr>, project: &Path) -> Result<(), String> {
    let Some(text) = project.to_str() else {
        return Err(format!(
            "{} is not a Unicode path: it cannot be recorded faithfully in the registry, \
             so it is not opened as a workspace",
            project.display()
        ));
    };
    #[cfg(windows)]
    {
        let here = std::env::current_dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default();
        let asked = match asked {
            Some(asked) => Some(
                asked
                    .to_str()
                    .ok_or_else(|| "the path asked for is not Unicode".to_string())?,
            ),
            None => None,
        };
        let drive = match text.get(..3) {
            Some(root) if root.ends_with(":\\") => drive_of(root),
            _ => Drive::Unknown,
        };
        windows_boundary(asked, text, &here, drive)
            .map_err(|why| format!("{text} is not opened as a workspace: {why}"))
    }
    #[cfg(not(windows))]
    {
        let _ = (asked, text);
        Ok(())
    }
}

/// The Windows boundary for one open, whole: the path as it is held (with the form it
/// was asked for in) and the path it resolves to must each be inside it. A path that is
/// local, short and plain as held is still refused when what it resolves to is not (a
/// link to a network drive, to a share, to something 260 units long): the session name
/// is made from the resolved path. `drive` says what kind of drive a root (`X:\`) is;
/// the program hands in the system's own answer, a test hands in its own.
///
/// Text only, like `windows_boundary`, so it is the same on every system.
pub fn windows_boundary_of_open(
    asked: Option<&str>,
    held: &str,
    resolved: &str,
    here: &str,
    drive: &dyn Fn(&str) -> Drive,
) -> Result<(), String> {
    let kind = |path: &str| match path.get(..3) {
        Some(root) if root.ends_with(":\\") => drive(root),
        _ => Drive::Unknown,
    };
    windows_boundary(asked, held, here, kind(held))
        .map_err(|why| format!("{held} is not opened as a workspace: {why}"))?;
    if resolved != held {
        windows_boundary(None, resolved, here, kind(resolved)).map_err(|why| {
            format!("{held} is not opened as a workspace: as resolved ({resolved}), {why}")
        })?;
    }
    Ok(())
}

/// `established` for an open: the path as held, and what it resolves to (the facts an
/// open is decided on; `open::gather` calls this and nothing else for the boundary). On
/// Windows this is `windows_boundary_of_open` with the system's own answer for a drive.
pub fn established_for_open(
    asked: Option<&OsStr>,
    held: &Path,
    resolved: &Path,
) -> Result<(), String> {
    let text = |path: &Path| {
        path.to_str().map(str::to_string).ok_or_else(|| {
            format!(
                "{} is not a Unicode path: it cannot be recorded faithfully in the registry, \
                 so it is not opened as a workspace",
                path.display()
            )
        })
    };
    let (held, resolved) = (text(held)?, text(resolved)?);
    #[cfg(windows)]
    {
        let here = std::env::current_dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default();
        let asked = match asked {
            Some(asked) => Some(
                asked
                    .to_str()
                    .ok_or_else(|| "the path asked for is not Unicode".to_string())?,
            ),
            None => None,
        };
        windows_boundary_of_open(asked, &held, &resolved, &here, &drive_of)
    }
    #[cfg(not(windows))]
    {
        let _ = (asked, held, resolved);
        Ok(())
    }
}

/// A project's session name.
pub fn of(project: &Project) -> Result<String, String> {
    session_name(&project.path, &project.label())
}

/// A session name as herdr-core takes one: lower case, every run outside `a-z0-9_-` one
/// `-`, no leading or trailing `-`, at most 32 characters, `project` when nothing is left.
pub fn hc_name(session: &str) -> String {
    let mut out = String::new();
    let mut in_run = false;
    // Python's `str.lower()`, which for a session name (ASCII by construction) is this.
    for c in session.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-') {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    let out: String = out.trim_matches('-').chars().take(32).collect();
    if out.is_empty() {
        "project".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_cleaned_as_the_python_cleans_it() {
        for (label, want) in [
            ("ws", "ws"),
            ("my project", "my-project"),
            ("a  b\t\tc", "a-b-c"),
            ("..hidden..", "hidden"),
            ("--x--", "x"),
            ("é", "project"),
            ("naïve café", "na-ve-caf"),
            ("a.b_c-d", "a.b_c-d"),
            ("", "project"),
            ("...", "project"),
            ("a/b", "a-b"),
        ] {
            assert_eq!(clean(OsStr::new(label)), want, "{label:?}");
        }
    }

    #[test]
    fn a_herdr_core_name_is_made_as_the_python_makes_it() {
        for (session, want) in [
            ("ws-1a2b3c", "ws-1a2b3c"),
            ("My.Project-1a2b3c", "my-project-1a2b3c"),
            ("a.b.c-000000", "a-b-c-000000"),
            ("...", "project"),
            (
                "abcdefghijklmnopqrstuvwx-1a2b3c-and-more",
                "abcdefghijklmnopqrstuvwx-1a2b3c-",
            ),
        ] {
            assert_eq!(hc_name(session), want, "{session:?}");
        }
    }

    #[test]
    fn the_digits_are_of_the_resolved_paths_own_bytes() {
        // sha256("/") begins 8a5edab2…: a root has no name, so its label is given.
        assert_eq!(
            session_name(Path::new("/"), OsStr::new("root")).unwrap(),
            if cfg!(unix) { "root-8a5eda" } else { return }
        );
    }
}
