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
