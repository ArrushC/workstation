//! What a picker shows beside the row under the cursor, and `ws _preview`, which fzf calls
//! for it on every move.
//!
//! A picker writes every preview before it opens, as files in a directory of its own, and
//! gives fzf `ws _preview <dir>`; fzf adds the row's first field. So a callback reads one
//! small file: it never loads the catalogue, asks mise anything or runs an action.
//!
//! Which file is not worked out from an action's id. This program's pickers number their
//! rows and name each file by its number, so two ids can never share a preview and no id
//! is ever part of a path. The Python's palette named files after ids with every character
//! outside `[A-Za-z0-9._-]` made `_` (so `a b` and `a_b` shared one); that form, `--safe`,
//! is still answered, for a Python picker that was open when the binary changed under it,
//! and reads the file that picker wrote. Without `--safe` the name must be a plain file
//! name: nothing with a separator, `.` or `..` is looked for, so a callback cannot be made
//! to read outside the directory it was given.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use super::catalog::{Action, Catalogue, Places, current_shell};
use super::dispatch::{self, INSERT_SHELLS};
use crate::core::term;

/// What the picker shows for one action: what it is, what it runs and where it comes from.
/// `judged` is the plan `dispatch` would carry out, or why it would refuse.
pub fn text(
    action: &Action,
    catalogue: &Catalogue,
    places: &Places,
    judged: &Result<dispatch::Plan, String>,
) -> String {
    let tag = match action.kind.as_str() {
        "read" => "read: changes nothing".to_string(),
        "change" => "change: writes files or host state; asks before running".to_string(),
        "open" => "open: an interactive program (editor, picker, session)".to_string(),
        "info" => "info: text only".to_string(),
        other => format!("{other:?} (not a kind)"),
    };
    let mut lines = vec![
        term::paint(&action.title, "1", true),
        action.desc.clone(),
        String::new(),
        format!("kind:    {tag}"),
    ];
    if let Err(why) = judged {
        lines.push(format!("not run: {why}"));
    }
    match action.runner() {
        "insert" => {
            let how = if INSERT_SHELLS.contains(&current_shell().as_str()) {
                "put on your prompt; press Enter to run it"
            } else {
                "printed for you to run"
            };
            lines.push(format!(
                "runs:    {}  ({how}; it's a shell function or script)",
                action.insert
            ));
        }
        "text" => {
            lines.push("shows:".to_string());
            lines.extend(action.text.iter().map(|line| format!("  {line}")));
        }
        "" => {}
        // What would be run, from the plan that would run it; for an action that would be
        // refused, what its fields say.
        _ => lines.push(format!(
            "runs:    {}",
            match judged {
                Ok(plan) => plan.shown(None),
                Err(_) => action.command_text(places),
            }
        )),
    }
    if !action.pick.is_empty() {
        lines.push(format!(
            "asks:    {} first (a picker; Esc cancels)",
            action.pick
        ));
    }
    if !action.alias.is_empty() {
        lines.push(format!("alias:   {}", action.alias));
    }
    if !action.fixes.is_empty() {
        lines.push(format!("repairs: health rows {}", action.fixes.join(", ")));
    }
    let from = if action.source.starts_with("scripts/") {
        format!("from:    {} ({})", action.source, action.id)
    } else {
        format!("from:    {}", action.source)
    };
    lines.push(from);
    let words = catalogue.search_words(action);
    if !words.is_empty() {
        lines.push(term::paint(
            &format!("search:  {}", words.join(" ")),
            "2",
            true,
        ));
    }
    lines.join("\n") + "\n"
}

/// The preview of an action as the picker is about to offer it, with why it would not be
/// run when it would not.
pub fn of(action: &Action, all: &[Action], catalogue: &Catalogue, places: &Places) -> String {
    let judged = dispatch::validate(action, all, places).map_err(|why| why.to_string());
    text(action, catalogue, places, &judged)
}

/// The Python palette's file name for an id.
fn python_safe(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A name that is one file in a directory and cannot be anything else.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\0') || c.is_control())
}

/// A name Windows opens a device for, not a file, whatever follows its first dot (and
/// with spaces before the dot): `CON`, `PRN`, `AUX`, `NUL`, `COM1`…, `LPT1`….
fn is_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut rest = rest.chars();
            matches!(
                (rest.next(), rest.next()),
                (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)
            )
        })
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// The file a callback may read, or none.
fn file_for(directory: &str, id: &str, safe: bool) -> Option<std::path::PathBuf> {
    let name = if safe {
        python_safe(id)
    } else if plain_name(id) {
        id.to_string()
    } else {
        return None;
    };
    if is_device(&name) {
        return None;
    }
    let file = Path::new(directory).join(format!("{name}.txt"));
    // A file, itself: not a link to one somewhere else.
    file.symlink_metadata()
        .is_ok_and(|meta| meta.is_file())
        .then_some(file)
}

/// The preview of a workspace picker's row. That picker (`workspace::select`) does not
/// write its previews beforehand: a workspace's preview asks mise about the project, and
/// asking for every row would hold the picker up. It writes, for each row, the
/// project's directory in a file named by the row's number (`<n>.workspace`), and the
/// preview is worked out here when the row is looked at. Only that file says which
/// directory: nothing the row shows is read. Read-only, as `ws open --preview` is.
fn workspace_for(directory: &str, id: &str, safe: bool) -> Option<Vec<u8>> {
    if safe || crate::ui::row_number(id, usize::MAX).is_none() {
        return None;
    }
    let file = Path::new(directory).join(format!("{id}.workspace"));
    if !file.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    let path = String::from_utf8(std::fs::read(file).ok()?).ok()?;
    crate::workspace::open::preview(&path).ok()
}

/// The record a `ws runs` picker's row is of: that picker writes, for each row, the
/// record's directory in a file named by the row's number (`<n>.run`), and the preview is
/// that record as `ws runs show` shows it, read when the row is looked at (a running
/// command's log grows). Only that file says which record: nothing the row shows is read,
/// and no id is looked up.
fn run_for(directory: &str, id: &str, safe: bool) -> Option<std::path::PathBuf> {
    if safe || crate::ui::row_number(id, usize::MAX).is_none() {
        return None;
    }
    let file = Path::new(directory).join(format!("{id}.run"));
    if !file.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    String::from_utf8(std::fs::read(file).ok()?)
        .ok()
        .map(std::path::PathBuf::from)
}

/// `ws _preview <dir> [--safe] <id>`: print that row's preview. Always exit 0 with
/// something to show: fzf puts whatever this prints in its preview pane.
pub fn main(args: &[OsString]) -> ExitCode {
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let directory = args.first().map(String::as_str).unwrap_or_default();
    let rest: Vec<&String> = args.iter().skip(1).filter(|arg| *arg != "--safe").collect();
    let safe = args.iter().skip(1).any(|arg| arg == "--safe");
    let id = rest.first().map(|id| id.as_str()).unwrap_or_default();
    if let Some(record) = run_for(directory, id, safe) {
        return crate::records::runs::preview(&record);
    }
    let found = file_for(directory, id, safe)
        .and_then(|file| std::fs::read(file).ok())
        .or_else(|| workspace_for(directory, id, safe));
    let mut out = std::io::stdout().lock();
    let _ = match found {
        Some(bytes) => out.write_all(&bytes),
        None => {
            let shown: String = id.chars().filter(|c| !c.is_control()).collect();
            writeln!(out, "(no preview for {shown})")
        }
    };
    let _ = out.flush();
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_python_name_of_an_id_is_one_file_name() {
        assert_eq!(python_safe("task:build all"), "task_build_all");
        assert_eq!(python_safe("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(python_safe("é x"), "__x");
        assert_eq!(python_safe(""), "");
    }

    #[test]
    fn only_a_plain_name_is_looked_for() {
        for name in ["0", "17", "a b", "é", "task_x", "...", "a..b"] {
            assert!(plain_name(name), "{name:?}");
        }
        for name in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "/etc/passwd",
            "C:x",
            "a\0b",
            "a\nb",
        ] {
            assert!(!plain_name(name), "{name:?}");
        }
    }

    #[test]
    fn a_device_name_is_never_a_preview_file() {
        for name in [
            "nul",
            "CON",
            "con.txt",
            "com1",
            "LPT9",
            "aux",
            "NUL .txt",
            "com\u{b9}",
            "prn.a.b",
        ] {
            assert!(is_device(name), "{name:?}");
        }
        for name in [
            "0",
            "console",
            "com",
            "com10",
            "null",
            "a.nul",
            "lpt",
            "auxiliary",
        ] {
            assert!(!is_device(name), "{name:?}");
        }
        // In either form of the callback: the Python's name for an id can be one too.
        let dir = crate::core::fs::Scratch::new("ws-preview-device-").unwrap();
        std::fs::write(dir.0.join("con.txt"), "a file, on this system").unwrap();
        let at = dir.0.to_string_lossy().into_owned();
        assert!(file_for(&at, "con", false).is_none());
        assert!(file_for(&at, "con", true).is_none());
    }

    #[test]
    fn a_callback_reads_one_file_of_its_directory_and_nothing_else() {
        let dir = crate::core::fs::Scratch::new("ws-preview-test-").unwrap();
        let inside = dir.0.join("in");
        std::fs::create_dir(&inside).unwrap();
        std::fs::write(inside.join("0.txt"), "zero").unwrap();
        std::fs::write(inside.join("a_b.txt"), "python's").unwrap();
        std::fs::write(dir.0.join("secret.txt"), "outside").unwrap();
        let at = inside.to_string_lossy().into_owned();
        assert!(file_for(&at, "0", false).is_some());
        assert!(file_for(&at, "1", false).is_none());
        assert!(file_for(&at, "../secret", false).is_none());
        assert!(file_for(&at, "..", false).is_none());
        assert!(file_for(&at, &dir.0.join("secret").to_string_lossy(), false).is_none());
        // The Python's form reads the file the Python wrote, whatever the id held.
        assert!(file_for(&at, "a b", true).is_some());
        assert!(file_for(&at, "a/b", true).is_some());
        assert!(file_for(&at, "../secret", true).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.0.join("secret.txt"), inside.join("9.txt")).unwrap();
            assert!(file_for(&at, "9", false).is_none());
        }
    }
}
