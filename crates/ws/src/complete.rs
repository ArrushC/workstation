//! `ws complete <words…>`: the candidates for the word being completed, one per line, for
//! the zsh, bash, Nushell and PowerShell completers. The words are what follows `ws` on the
//! command line, up to and including the one the cursor is in.
//!
//! It answers from what it has: a completion's stderr would land in the prompt, so a helper
//! that fails (mise, zoxide) or a registry it cannot use means fewer candidates and nothing
//! said. The one thing it does say, on stderr and once, is that `projects.toml` could not be
//! read and was ignored, as `ws open` says it: the file is the person's own. It is not refused when
//! this binary is older than the checkout's pin, for the same reason, and because it reads
//! nothing of the checkout and changes nothing.

use std::ffi::OsString;
use std::io::Write;
use std::process::{Command, ExitCode};
use std::time::Duration;

use crate::core::process;
use crate::workspace::discover;

/// The subcommands offered. `baseline` and `complete` are commands, but not ones a person
/// types.
const COMPLETED: &[&str] = &[
    "reconcile",
    "open",
    "apply",
    "help",
    "health",
    "actions",
    "edit",
    "diff",
    "status",
    "record",
    "update",
    "runs",
    "services",
    "debug",
    "bench",
    "resume",
    "backup",
];

const OPEN_FLAGS: &[&str] = &[
    "--layout", "--editor", "--run", "--cd", "--tab", "--list", "--prefs",
];
const RECONCILE_FLAGS: &[&str] = &[
    "--list",
    "--json",
    "--record",
    "--apply",
    "--merge",
    "--yes",
    "--backups",
];

/// What follows each of the commands that take a word of their own.
fn words_after(command: &str) -> &'static [&'static str] {
    match command {
        "runs" => &["start", "list", "search", "show", "rerun", "--help"],
        "bench" => &["run", "list", "compare", "--help"],
        "backup" => &[
            "config",
            "init",
            "run",
            "snapshots",
            "ls",
            "restore",
            "check",
            "verify",
            "--help",
        ],
        "debug" => &["check", "record", "replay", "--help"],
        "services" => &["up", "down", "list", "attach", "process", "graph", "--help"],
        "resume" => &["--list", "--json", "--note", "--cd", "--tab", "--help"],
        "health" => &["--report", "--help"],
        _ => &["--help"],
    }
}

/// How long mise is waited for when it is asked for the dotfile targets.
const MISE_TIMEOUT: Duration = Duration::from_secs(20);

pub fn main(args: &[OsString]) -> ExitCode {
    let words: Vec<String> = args
        .iter()
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    if let Some(candidates) = candidates(&words) {
        // One per line and a final newline, also when there are none (an empty line): what
        // the completers were written against. Written as bytes: a project's name is the
        // directory's, whatever bytes that is.
        let mut text: Vec<u8> = Vec::new();
        for (index, candidate) in candidates.iter().enumerate() {
            if index > 0 {
                text.push(b'\n');
            }
            text.extend_from_slice(candidate.as_encoded_bytes());
        }
        text.push(b'\n');
        let _ = std::io::stdout().write_all(&text);
    }
    ExitCode::SUCCESS
}

/// The candidates for the last of `words`, or `None` when nothing is to be printed at all
/// (the dotfile targets could not be had).
pub fn candidates(words: &[String]) -> Option<Vec<OsString>> {
    let starting = |options: &[&str], current: &str| -> Vec<OsString> {
        options
            .iter()
            .filter(|option| option.starts_with(current))
            .map(OsString::from)
            .collect()
    };
    if words.len() <= 1 {
        let current = words.first().map(String::as_str).unwrap_or("");
        return Some(starting(COMPLETED, current));
    }
    let (command, current) = (words[0].as_str(), words[words.len() - 1].as_str());
    let is_flag = current.starts_with('-');
    Some(match command {
        "open" | "resume" if !is_flag => {
            let prefs = discover::load_prefs();
            discover::labels(&prefs)
                .into_iter()
                .filter(|label| label.as_encoded_bytes().starts_with(current.as_bytes()))
                .collect()
        }
        "open" => starting(OPEN_FLAGS, current),
        "reconcile" => starting(RECONCILE_FLAGS, current),
        "edit" | "diff" if !is_flag => dotfile_targets()?
            .into_iter()
            .filter(|target| target.starts_with(current))
            .map(OsString::from)
            .collect(),
        _ => starting(words_after(command), current),
    })
}

/// The targets mise manages, as `mise dot status --json` lists them, in its order. `None`
/// when mise cannot be asked or does not answer with that document. mise's exit status is
/// not what decides: what it printed is.
fn dotfile_targets() -> Option<Vec<String>> {
    let argv = process::mise_argv(["dot", "status", "--json"]).ok()?;
    let (program, rest) = argv.split_first()?;
    let mut command = Command::new(program);
    // As every other capture of mise: no colour in what is read.
    command.args(rest).env("NO_COLOR", "1");
    let out = discover::output_within(command, MISE_TIMEOUT)?;
    let doc: serde_json::Value = serde_json::from_str(&out).ok()?;
    match doc.as_object()?.get("files")? {
        serde_json::Value::Array(files) => files
            .iter()
            .map(|file| Some(file.as_object()?.get("target")?.as_str()?.to_string()))
            .collect(),
        // Nothing to go through is no targets, whatever kind of nothing it is.
        serde_json::Value::Object(files) if files.is_empty() => Some(Vec::new()),
        serde_json::Value::String(files) if files.is_empty() => Some(Vec::new()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(words: &[&str]) -> Vec<String> {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        candidates(&words)
            .unwrap()
            .iter()
            .map(|c| c.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn subcommands_are_offered_in_their_order_and_the_internal_ones_are_not() {
        assert_eq!(of(&[]), COMPLETED);
        assert_eq!(of(&[""]), COMPLETED);
        assert_eq!(of(&["re"]), ["reconcile", "record", "resume"]);
        assert_eq!(of(&["ba"]), ["backup"]); // not baseline
        assert_eq!(of(&["co"]), Vec::<String>::new()); // not complete
        assert_eq!(of(&["zz"]), Vec::<String>::new());
    }

    #[test]
    fn flags_and_words_after_a_command() {
        assert_eq!(of(&["open", "--l"]), ["--layout", "--list"]);
        assert_eq!(of(&["reconcile", "--re"]), ["--record"]);
        assert_eq!(of(&["reconcile", ""]), RECONCILE_FLAGS);
        assert_eq!(of(&["runs", "s"]), ["start", "search", "show"]);
        assert_eq!(of(&["resume", "--"]).len(), 6);
        assert_eq!(of(&["health", ""]), ["--report", "--help"]);
        // A command with nothing of its own, and one that does not exist.
        assert_eq!(of(&["status", ""]), ["--help"]);
        assert_eq!(of(&["nosuch", ""]), ["--help"]);
        assert_eq!(of(&["edit", "--"]), ["--help"]);
        // Only the last word and the first decide.
        assert_eq!(of(&["runs", "show", ""]).len(), 6);
    }
}
