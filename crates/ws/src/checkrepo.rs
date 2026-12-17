//! `ws check-repo <dir>`: can this binary operate that tree?
//!
//! Not "does it parse". Each contract is something this program relies on when it is the
//! one provisioning from the tree: that the tree pins it correctly, that every `ws` command
//! the tree runs is one this binary has, that what it still hands to the Python is there to
//! be handed to, that the two dotfile hooks really reach the baseline commands (and the
//! pre-apply one can really stop an apply), that the update entry exists, that the dotfile
//! entries are of the kinds its model answers for, and that it writes the state format the
//! tree expects.
//!
//! A tree is read as it is on disk; nothing is run and nothing is written. Command text is
//! read by `crate::shell`, which finds commands and never guesses: where a tree does
//! something in a way that cannot be read (a path kept in a variable, a call built at run
//! time), the command is not found, and the contract that needed it fails. So the rule for
//! a tree is to say what it runs in a form that can be read:
//!
//! - the binary as the command itself, by a literal path or name (`"$HOME/.local/bin/ws"
//!   baseline record`, `ws.cmd …`), after any of `exec`, `command`, `env`, `NAME=value`;
//! - or the Python script as the first argument of an interpreter (`"$py" ".../ws.py"
//!   baseline snapshot`).
//!
//! The same checks hold for a tree whose hooks and wrappers still call the Python and for
//! one that calls this binary.
//!
//! The list of contracts lives here, beside the code each one protects. A later phase that
//! ports something adds its contract in the same change.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;

use crate::cli;
use crate::dotfiles::{apply, store};
use crate::shell::{self, Simple};
use crate::version;

/// The lowest version a tree may pin (`scripts/ws-pin.sh`'s floor).
const FLOOR: (u64, u64, u64) = (0, 1, 0);
const ASSETS: [(&str, &str); 2] = [
    (
        "linux-x64",
        "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz",
    ),
    ("windows-x64", "ws-{{version}}-x86_64-pc-windows-msvc.zip"),
];
const CONFIGS: [&str; 3] = ["config.toml", "config.linux.toml", "config.windows.toml"];
/// The shell files that define the `ws*` wrappers.
const WRAPPERS: [&str; 5] = [
    "dotfiles/zshrc.tera",
    "dotfiles/bashrc.tera",
    "dotfiles/windows/AppData/Roaming/nushell/config.nu.tera",
    "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera",
    "dotfiles/windows/Documents/WindowsPowerShell/Microsoft.PowerShell_profile.ps1",
];
const RECONCILE_FLAGS: [&str; 9] = [
    "-h",
    "--help",
    "--list",
    "--json",
    "--record",
    "--apply",
    "--merge",
    "--yes",
    "--backups",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub contract: &'static str,
    /// The file in the tree, from its root, and a line when there is one.
    pub path: String,
    pub message: String,
}

fn finding(contract: &'static str, path: impl Into<String>, message: impl Into<String>) -> Finding {
    Finding {
        contract,
        path: path.into(),
        message: message.into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Os {
    Linux,
    Windows,
}

/// A `ws` command found in command text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    /// The subcommand and what follows, placeholders (`"$@"`, `{arg}`) left out.
    args: Vec<String>,
    /// Through the Python (`ws.py`) rather than this binary.
    python: bool,
    /// Run with `exec`: its exit status is the script's.
    exec: bool,
    /// Some of its arguments are only known at run time.
    open_ended: bool,
    /// Named by a path (`…/bin/ws`, `ws.exe`), not by the bare word `ws`: in a shell file the
    /// bare word is that file's own `ws` function.
    by_path: bool,
}

/// One place the tree runs `ws`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Invocation {
    path: String,
    call: Call,
}

/// A word that stands for arguments given at run time, not one written in the tree.
fn is_placeholder(word: &str) -> bool {
    word.starts_with(['$', '@', '%', '{']) || word.starts_with("...") || word.contains("{{")
}

/// What kind of `ws` a word names: the Python script (`true`), or the binary by its name,
/// with or without a path or `.exe`/`.cmd` (`false`).
fn names_ws(word: &str) -> Option<bool> {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    match base {
        "ws.py" => Some(true),
        "ws" | "ws.exe" | "ws.cmd" => Some(false),
        _ => None,
    }
}

/// A command that runs a script given as its first argument: a Python by any of its names,
/// or a variable or template that holds one (`"$py"`, `{{ python }}`).
fn is_interpreter(word: &str) -> bool {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let base = base.strip_suffix(".exe").unwrap_or(base);
    base.starts_with("python") || base == "py" || is_placeholder(word)
}

/// The words of a command that are not redirections: `>&2`, `2>/dev/null`, `</dev/null`,
/// and an operator standing alone with the file after it (`> log`).
fn without_redirections(words: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for word in words {
        if std::mem::take(&mut skip) {
            continue;
        }
        let operator = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
        if operator.starts_with(['<', '>']) {
            // Alone (`>`, `2>>`, `<`): the next word is its file.
            skip = operator.chars().all(|c| matches!(c, '<' | '>' | '&'));
            continue;
        }
        out.push(word.clone());
    }
    out
}

/// The `ws` call a simple command makes, if it makes one.
fn ws_call(simple: &Simple) -> Option<Call> {
    let (at, exec) = shell::command_at(&simple.words);
    let command = simple.words.get(at)?;
    let rest = &simple.words[at + 1..];
    let (python, args) = match names_ws(command) {
        Some(false) => (false, rest),
        Some(true) => (true, rest), // the script run directly
        None if is_interpreter(command) => {
            let script = rest.iter().position(|word| !word.starts_with('-'))?;
            if names_ws(&rest[script]) != Some(true) {
                return None;
            }
            (true, &rest[script + 1..])
        }
        None => return None,
    };
    let args = without_redirections(args);
    Some(Call {
        args: args
            .iter()
            .filter(|word| !is_placeholder(word))
            .cloned()
            .collect(),
        python,
        exec,
        open_ended: args.iter().any(|word| is_placeholder(word)),
        by_path: command != "ws",
    })
}

/// The commands given to another shell as text (`sh -c '…'`, `cmd /c "…"`), read in turn.
fn nested(simple: &Simple) -> Vec<Simple> {
    let (at, _) = shell::command_at(&simple.words);
    let Some(command) = simple.words.get(at) else {
        return Vec::new();
    };
    let base = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let base = base.strip_suffix(".exe").unwrap_or(base);
    if !matches!(
        base,
        "sh" | "bash" | "zsh" | "dash" | "cmd" | "pwsh" | "powershell" | "nu"
    ) {
        return Vec::new();
    }
    let rest = &simple.words[at + 1..];
    rest.iter()
        .position(|word| {
            matches!(
                word.as_str(),
                "-c" | "/c" | "/C" | "-lc" | "-Command" | "-command"
            )
        })
        .and_then(|flag| rest.get(flag + 1))
        .map(|text| shell::simples(text))
        .unwrap_or_default()
}

/// Every `ws` call in command text, with the line it is on.
fn calls_in(text: &str) -> Vec<(usize, Call)> {
    let mut out = Vec::new();
    for simple in shell::simples(text) {
        if let Some(call) = ws_call(&simple) {
            out.push((simple.line, call));
        }
        for inner in nested(&simple) {
            if let Some(call) = ws_call(&inner) {
                out.push((simple.line, call));
            }
        }
    }
    out
}

/// What was read of the tree, for the contracts to share.
struct Tree<'a> {
    dir: &'a Path,
    configs: Vec<(&'static str, toml::Table)>,
    findings: Vec<Finding>,
}

/// A task's command text for one OS, and where it came from.
struct Task {
    text: String,
    path: String,
    /// A script under `tasks/`, which mise runs only when it is executable.
    file: bool,
    depends: Vec<String>,
}

impl Tree<'_> {
    fn text(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(rel)).ok()
    }

    fn config(&self, name: &str) -> Option<&toml::Table> {
        self.configs
            .iter()
            .find(|(file, _)| *file == name)
            .map(|(_, table)| table)
    }

    /// Where `name` is defined: how many scripts under `tasks/` (0 or 1), and how many
    /// configs have a `[tasks.<name>]` table for it, whatever the table holds. The per-host
    /// config counts: mise loads it.
    fn definitions(&self, name: &str) -> (usize, usize) {
        let script = usize::from(self.dir.join("tasks").join(name).is_file());
        let has = |table: &toml::Table| {
            table
                .get("tasks")
                .and_then(toml::Value::as_table)
                .is_some_and(|tasks| tasks.contains_key(name))
        };
        let local = self
            .text("config.local.toml")
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|table| has(&table));
        let tables =
            self.configs.iter().filter(|(_, table)| has(table)).count() + usize::from(local);
        (script, tables)
    }

    /// The table that declares `name` in a config, if one does.
    fn declared(&self, name: &str) -> Option<&toml::Table> {
        self.configs
            .iter()
            .find_map(|(_, table)| table.get("tasks")?.as_table()?.get(name)?.as_table())
    }

    /// The task `name` as `os` would run it: on Linux a script under `tasks/`, else the
    /// declared `run`; on Windows the declared `run_windows`, else `run`, else the script.
    fn task(&self, name: &str, os: Os) -> Option<Task> {
        let script = || {
            self.text(&format!("tasks/{name}")).map(|text| Task {
                text,
                path: format!("tasks/{name}"),
                file: true,
                depends: Vec::new(),
            })
        };
        let declared = || {
            self.configs.iter().find_map(|(file, table)| {
                let task = table.get("tasks")?.as_table()?.get(name)?.as_table()?;
                let keys: &[&str] = match os {
                    Os::Linux => &["run"],
                    Os::Windows => &["run_windows", "run"],
                };
                let (key, text) = keys.iter().find_map(|key| {
                    let text = match task.get(*key)? {
                        toml::Value::String(text) => text.clone(),
                        toml::Value::Array(lines) => lines
                            .iter()
                            .filter_map(toml::Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"),
                        _ => return None,
                    };
                    Some((*key, text))
                })?;
                let depends = task
                    .get("depends")
                    .and_then(toml::Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(toml::Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Task {
                    text,
                    path: format!("{file} [tasks.{name}] {key}"),
                    file: false,
                    depends,
                })
            })
        };
        match os {
            Os::Linux => script().or_else(declared),
            Os::Windows => declared().or_else(script),
        }
    }
}

pub fn run(dir: &Path) -> Vec<Finding> {
    let mut tree = Tree {
        dir,
        configs: Vec::new(),
        findings: Vec::new(),
    };
    for name in CONFIGS {
        match std::fs::read_to_string(dir.join(name)) {
            Ok(text) => match text.trim_start_matches('\u{feff}').parse::<toml::Table>() {
                Ok(table) => tree.configs.push((name, table)),
                Err(error) => tree.findings.push(finding(
                    "config",
                    name,
                    format!(
                        "not TOML this binary can read: {}",
                        error.to_string().lines().next().unwrap_or_default()
                    ),
                )),
            },
            Err(error) => {
                tree.findings
                    .push(finding("config", name, format!("cannot be read ({error})")))
            }
        }
    }
    let invocations = invocations(&tree);
    tool_entry(&mut tree, &invocations);
    subcommands_in_use(&mut tree, &invocations);
    forwarding_target(&mut tree);
    hook_wiring(&mut tree);
    update_entry(&mut tree);
    dotfile_entries(&mut tree);
    state_format(&mut tree);
    tree.findings
}

/// `1.2.3`, exactly: no sign, no leading zeros, no suffix.
fn version_numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut fields = version.split('.').map(|field| {
        let plain = !field.is_empty()
            && field.chars().all(|c| c.is_ascii_digit())
            && (field == "0" || !field.starts_with('0'));
        plain.then(|| field.parse::<u64>().ok()).flatten()
    });
    let triple = (fields.next()??, fields.next()??, fields.next()??);
    fields.next().is_none().then_some(triple)
}

// --- the tool entry ----------------------------------------------------------------------

/// The tree pins this program, with the version prefix and the two asset names mise needs to
/// find a release, on the one line `scripts/ws-pin.sh` writes (the install checks read that
/// line as text). A tree that pins nothing is accepted only while nothing in it runs the
/// binary: the transitional tree, whose hooks and wrappers all still call the Python.
fn tool_entry(tree: &mut Tree, invocations: &[Invocation]) {
    const CONTRACT: &str = "tool entry";
    let tool = version::TOOL;
    let Some(config) = tree.config("config.toml") else {
        return; // already a finding
    };
    let entry = config
        .get("tools")
        .and_then(toml::Value::as_table)
        .and_then(|tools| tools.get(tool));
    let Some(entry) = entry else {
        if let Some(native) = invocations
            .iter()
            .find(|invocation| !invocation.call.python)
        {
            tree.findings.push(finding(
                CONTRACT,
                "config.toml",
                format!(
                    "the tree runs the ws binary ({}: ws {}) but pins no \"{tool}\" under [tools]",
                    native.path,
                    native.call.args.join(" ")
                ),
            ));
        }
        return;
    };
    let mut wrong = Vec::new();
    let Some(entry) = entry.as_table() else {
        tree.findings.push(finding(
            CONTRACT,
            "config.toml",
            format!("\"{tool}\" is not a table with a version, a prefix and two asset patterns"),
        ));
        return;
    };
    let version = entry.get("version").and_then(toml::Value::as_str);
    match version {
        None => wrong.push("it has no version".to_string()),
        Some(version) => match version_numbers(version) {
            None => wrong.push(format!("its version `{version}` is not MAJOR.MINOR.PATCH")),
            Some(numbers) if numbers < FLOOR => wrong.push(format!(
                "its version {version} is below the floor {}.{}.{}",
                FLOOR.0, FLOOR.1, FLOOR.2
            )),
            Some(_) => {}
        },
    }
    if entry.get("version_prefix").and_then(toml::Value::as_str) != Some("ws-v") {
        wrong.push("its version_prefix is not \"ws-v\"".to_string());
    }
    for (platform, asset) in ASSETS {
        let pattern = entry
            .get("platforms")
            .and_then(|platforms| platforms.get(platform))
            .and_then(|platform| platform.get("asset_pattern"))
            .and_then(toml::Value::as_str);
        if pattern != Some(asset) {
            wrong.push(format!(
                "platforms.{platform}.asset_pattern is {}, not \"{asset}\"",
                pattern.map_or("missing".to_string(), |p| format!("\"{p}\""))
            ));
        }
    }
    // Anything else mise would act on (`os`, `bin`, `lazy`, a `min_version`) changes what is
    // installed or when, and nothing here has thought about it.
    for key in entry.keys() {
        if !matches!(key.as_str(), "version" | "version_prefix" | "platforms") {
            wrong.push(format!("it has a key ws does not expect, `{key}`"));
        }
    }
    // The install checks and the pin job read this entry as one line of text.
    if let Some(version) = version {
        let line = format!("\"{tool}\" = {{ version = \"{version}\"");
        let written = tree
            .text("config.toml")
            .unwrap_or_default()
            .lines()
            .any(|have| have.starts_with(&line));
        if !written {
            wrong.push(format!(
                "it is not written as scripts/ws-pin.sh writes it (a line starting `{line}`), so the \
                 install checks would not see it"
            ));
        }
    }
    for message in wrong {
        tree.findings.push(finding(
            CONTRACT,
            "config.toml",
            format!("\"{tool}\": {message}"),
        ));
    }
}

// --- finding where the tree runs ws ------------------------------------------------------

fn hooks_of(table: &toml::Table) -> Option<&toml::Table> {
    table.get("bootstrap")?.as_table()?.get("hooks")?.as_table()
}

/// The `ws <subcommand>` calls a shell file makes through its own `ws` function, where the
/// subcommand is written in the file: an alias (`alias wse='ws edit'`), and every command in
/// the file whose command word is the bare `ws` and whose first argument is a plain word
/// (`ws apply "$@"`, `ws help`, `ws status --json`). `ws "$@"` and the like give nothing to
/// check. A plain word that is not a command would be a palette search written into the
/// file, which no wrapper has a reason to do, so it is held to the command list too.
fn in_wrappers(text: &str, path: &str, out: &mut Vec<Invocation>) {
    let push = |line: usize, rest: &[String], out: &mut Vec<Invocation>| {
        let rest = without_redirections(rest);
        let plain = rest.first().is_some_and(|first| {
            first.starts_with(|c: char| c.is_ascii_lowercase())
                && first
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        });
        if plain {
            out.push(Invocation {
                path: format!("{path}:{line}"),
                call: Call {
                    args: rest
                        .iter()
                        .filter(|word| !is_placeholder(word))
                        .cloned()
                        .collect(),
                    python: true, // through the shell's `ws` function, whatever that runs
                    exec: false,
                    open_ended: rest.iter().any(|word| is_placeholder(word)),
                    by_path: false,
                },
            });
        }
    };
    let bare_ws = |simple: &Simple| -> Option<Vec<String>> {
        let (at, _) = shell::command_at(&simple.words);
        // `noglob ws …` (zsh) runs `ws` too.
        let at = at + usize::from(simple.words.get(at).is_some_and(|word| word == "noglob"));
        (simple.words.get(at).map(String::as_str) == Some("ws"))
            .then(|| simple.words[at + 1..].to_vec())
    };
    // Aliases: the value is a command line of its own.
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed
            .strip_prefix("export ")
            .unwrap_or(trimmed)
            .strip_prefix("alias")
            .filter(|rest| rest.starts_with([' ', '\t']))
        else {
            continue;
        };
        let Some((_, value)) = rest.split_once('=') else {
            continue;
        };
        for simple in shell::simples(value.trim().trim_matches(['\'', '"'])) {
            if let Some(rest) = bare_ws(&simple) {
                push(n + 1, &rest, out);
            }
        }
    }
    // Everything else: wrapper bodies, on one line or many.
    for simple in shell::simples(text) {
        if let Some(rest) = bare_ws(&simple) {
            push(simple.line, &rest, out);
        }
    }
}

fn invocations(tree: &Tree) -> Vec<Invocation> {
    let mut out = Vec::new();
    let gather = |text: &str, path: &str, numbered: bool, out: &mut Vec<Invocation>| {
        for (line, call) in calls_in(text) {
            out.push(Invocation {
                path: if numbered {
                    format!("{path}:{line}")
                } else {
                    path.to_string()
                },
                call,
            });
        }
    };
    // Tasks that are scripts.
    if let Ok(entries) = std::fs::read_dir(tree.dir.join("tasks")) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.path().is_file())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in names {
            if let Some(text) = tree.text(&format!("tasks/{name}")) {
                gather(&text, &format!("tasks/{name}"), true, &mut out);
            }
        }
    }
    // Tasks and hooks declared in the configs.
    for (file, table) in &tree.configs {
        if let Some(tasks) = table.get("tasks").and_then(toml::Value::as_table) {
            for (name, task) in tasks {
                for key in ["run", "run_windows"] {
                    let text = match task.get(key) {
                        Some(toml::Value::String(text)) => text.clone(),
                        Some(toml::Value::Array(lines)) => lines
                            .iter()
                            .filter_map(toml::Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"),
                        _ => continue,
                    };
                    gather(
                        &text,
                        &format!("{file} [tasks.{name}] {key}"),
                        false,
                        &mut out,
                    );
                }
            }
        }
        if let Some(hooks) = hooks_of(table) {
            for (name, hook) in hooks {
                if let Some(text) = hook.as_str() {
                    gather(
                        text,
                        &format!("{file} [bootstrap.hooks] {name}"),
                        false,
                        &mut out,
                    );
                }
            }
        }
    }
    // The action catalogue: an action's `ws = [...]` is a ws subcommand's argv.
    if let Some(text) = tree.text("scripts/ws/actions.toml")
        && let Ok(catalogue) = text.parse::<toml::Table>()
    {
        for (id, action) in catalogue
            .get("action")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|action| Some((action.get("id")?.as_str()?, action)))
        {
            if let Some(argv) = action.get("ws").and_then(toml::Value::as_array) {
                let words: Vec<&str> = argv.iter().filter_map(toml::Value::as_str).collect();
                out.push(Invocation {
                    path: format!("scripts/ws/actions.toml [{id}]"),
                    call: Call {
                        args: words
                            .iter()
                            .filter(|word| !is_placeholder(word))
                            .map(|word| word.to_string())
                            .collect(),
                        python: true,
                        exec: false,
                        open_ended: words.iter().any(|word| is_placeholder(word)),
                        by_path: false,
                    },
                });
            }
        }
    }
    // The shell files: the wrappers they define, and any place they run the binary itself.
    for file in WRAPPERS {
        if let Some(text) = tree.text(file) {
            in_wrappers(&text, file, &mut out);
            for (line, call) in calls_in(&text) {
                if !call.python && call.by_path {
                    out.push(Invocation {
                        path: format!("{file}:{line}"),
                        call,
                    });
                }
            }
        }
    }
    out
}

// --- subcommands in use ------------------------------------------------------------------

/// Every `ws` command the tree runs is one this binary runs itself or hands to the Python,
/// with arguments it accepts. A word that is neither would open the palette, or be refused,
/// inside a hook.
fn subcommands_in_use(tree: &mut Tree, invocations: &[Invocation]) {
    const CONTRACT: &str = "subcommands in use";
    for invocation in invocations {
        let call = &invocation.call;
        let path = invocation.path.as_str();
        let Some(command) = call.args.first() else {
            // A bare `ws` in a task or hook opens the palette, which needs a person.
            if !call.python && !call.open_ended {
                tree.findings.push(finding(
                    CONTRACT,
                    path,
                    "runs ws with no subcommand, which opens the palette",
                ));
            }
            continue;
        };
        if command.starts_with('-') {
            continue; // `ws --version`, `ws.py --help`: no subcommand to hold to a list
        }
        let rest = &call.args[1..];
        // `_preview` is the one route a tree can name as a word (fzf's callback).
        let native = cli::NATIVE.contains(&command.as_str())
            || cli::OWN.contains(&command.as_str())
            || command == "_preview";
        if !native && !cli::FORWARDED.contains(&command.as_str()) {
            tree.findings.push(finding(
                CONTRACT,
                path,
                format!("runs `ws {command}`, which this binary neither runs nor forwards"),
            ));
            continue;
        }
        let problem = match command.as_str() {
            "reconcile" => rest
                .iter()
                .find(|word| {
                    word.starts_with('-')
                        && (word.contains('=')
                            && !word.starts_with("--record=")
                            && !word.starts_with("--apply=")
                            && !word.starts_with("--merge=")
                            || !RECONCILE_FLAGS.contains(&word.split('=').next().unwrap_or(word)))
                })
                .map(|flag| format!("`ws reconcile` has no option {flag}"))
                .or_else(|| {
                    // A word that is not an option's value is refused as "unrecognized".
                    let mut takes_values = false;
                    for word in rest {
                        if word.starts_with('-') {
                            takes_values =
                                matches!(word.as_str(), "--record" | "--apply" | "--merge");
                        } else if !takes_values {
                            return Some(format!("`ws reconcile` takes no argument `{word}`"));
                        }
                    }
                    None
                }),
            "baseline" => match rest {
                [] => None,
                [action] if matches!(action.as_str(), "snapshot" | "record" | "status") => None,
                [action, extra, ..]
                    if matches!(action.as_str(), "snapshot" | "record" | "status") =>
                {
                    Some(format!(
                        "`ws baseline {action}` takes no argument `{extra}`"
                    ))
                }
                [other, ..] => Some(format!("`ws baseline` has no action `{other}`")),
            },
            "apply" => {
                let args: Vec<std::ffi::OsString> = rest.iter().map(Into::into).collect();
                apply::refused_argument(&args)
                    .map(|why| format!("`ws apply` would refuse it: {why}"))
            }
            "activate" => rest
                .first()
                .map(|extra| format!("`ws activate` takes no argument (`{extra}`)")),
            // edit, diff, status, record, update pass their arguments to mise; what is
            // forwarded is the Python's to read.
            _ => None,
        };
        if let Some(problem) = problem {
            tree.findings.push(finding(CONTRACT, path, problem));
        }
    }
}

// --- the forwarding target ---------------------------------------------------------------

/// The names in a Python tuple assigned at module level, `NAME = ("a", "b", *OTHER)`.
pub fn python_tuple(source: &str, name: &str) -> Option<Vec<String>> {
    let start = if source.starts_with(&format!("{name} = (")) {
        0
    } else {
        source.find(&format!("\n{name} = ("))? + 1
    };
    let body = &source[start..];
    let body = &body[body.find('(')? + 1..body.find(')')?];
    let mut names = Vec::new();
    for part in body.split(',') {
        let part = part.trim();
        if let Some(other) = part.strip_prefix('*') {
            names.extend(python_tuple(source, other)?);
        } else if part.len() >= 2 && part.starts_with('"') && part.ends_with('"') {
            names.push(part[1..part.len() - 1].to_string());
        }
    }
    Some(names)
}

/// Python source with its comment lines left out.
fn code_of(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The names in `core.py`'s `PORTED = frozenset({"a", "b"})`, which is one line: what the
/// tree's Python no longer has and hands to the ws program. `None` when there is no such
/// line to read.
pub fn python_ported(source: &str) -> Option<Vec<String>> {
    let line = source.lines().find_map(|line| {
        line.strip_prefix("PORTED = frozenset({")?
            .strip_suffix("})")
    })?;
    line.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let name = part.strip_prefix('"')?.strip_suffix('"')?;
            (!name.is_empty() && !name.contains(['"', '\\'])).then(|| name.to_string())
        })
        .collect()
}

/// What this binary hands to the Python must be there: the script, the modules every
/// command goes through, each forwarded command in the Python's own list **and still the
/// Python's** (not in `core.PORTED`), and the dispatch that hands this binary's commands
/// back. And what the tree's Python hands to the ws program (`PORTED`: commands, and the
/// routes that are not commands) must be something this binary has.
///
/// A name in `SUBCOMMANDS` says only that the Python knows the word is a command: it stays
/// there after the command's Python is deleted, so that the word is never taken for the
/// palette's search. `PORTED` is what says the Python no longer has it. Releases before
/// 0.1.14 read only `SUBCOMMANDS`, and so accept a tree whose Python has given up a
/// command they still forward; this one does not.
///
/// (Whether a forwarded command's own module is whole is still the Python suite's to say,
/// not something read from here.)
///
/// From 0.1.19 this binary forwards nothing (`FORWARDED` is empty): it hands nothing to the
/// Python and is handed nothing back, so none of the above has anything to hold, and the
/// check returns at once (plan 2.6 C). A tree whose Python still lists commands as `PORTED`
/// is no concern of this binary's then.
fn forwarding_target(tree: &mut Tree) {
    const CONTRACT: &str = "forwarding target";
    if cli::FORWARDED.is_empty() {
        return;
    }
    let mut missing = false;
    for file in [
        "scripts/ws/ws.py",
        "scripts/ws/wslib/cli.py",
        "scripts/ws/wslib/core.py",
    ] {
        let there = tree
            .text(file)
            .is_some_and(|text| !code_of(&text).trim().is_empty());
        if !there {
            missing = true;
            tree.findings.push(finding(
                CONTRACT,
                file,
                format!(
                    "missing or empty, and this binary still forwards {} command(s) to it",
                    cli::FORWARDED.len()
                ),
            ));
        }
    }
    if missing {
        return;
    }
    let source = code_of(&tree.text("scripts/ws/wslib/cli.py").unwrap_or_default());
    let Some(known) = python_tuple(&source, "SUBCOMMANDS") else {
        tree.findings.push(finding(
            CONTRACT,
            "scripts/ws/wslib/cli.py",
            "has no SUBCOMMANDS tuple to check the forwarded commands against",
        ));
        return;
    };
    let known: BTreeSet<&str> = known.iter().map(String::as_str).collect();
    for command in cli::FORWARDED {
        if !known.contains(command) {
            tree.findings.push(finding(
                CONTRACT,
                "scripts/ws/wslib/cli.py",
                format!(
                    "this binary forwards `ws {command}`, which the tree's Python does not have"
                ),
            ));
        }
    }
    let core = code_of(&tree.text("scripts/ws/wslib/core.py").unwrap_or_default());
    match python_ported(&core) {
        None => tree.findings.push(finding(
            CONTRACT,
            "scripts/ws/wslib/core.py",
            "has no `PORTED = frozenset({...})` on one line to say which commands the Python \
             no longer has",
        )),
        Some(ported) => {
            for name in &ported {
                let name = name.as_str();
                if cli::FORWARDED.contains(&name) {
                    tree.findings.push(finding(
                        CONTRACT,
                        "scripts/ws/wslib/core.py",
                        format!(
                            "this binary forwards `ws {name}` to the tree's Python, which no \
                             longer has it (core.PORTED): this tree needs a newer ws"
                        ),
                    ));
                } else if !cli::NATIVE.contains(&name) && !cli::ROUTES.contains(&name) {
                    tree.findings.push(finding(
                        CONTRACT,
                        "scripts/ws/wslib/core.py",
                        format!(
                            "the tree's Python hands `{name}` to the ws program (core.PORTED), \
                             and this binary has no such command or route: this tree needs a \
                             newer ws"
                        ),
                    ));
                }
            }
        }
    }
    // The Python must hand this binary's own commands back, or a command run from the
    // palette would be the Python's old copy of it.
    if !source.contains("BINARY_NATIVE") {
        tree.findings.push(finding(
            CONTRACT,
            "scripts/ws/wslib/cli.py",
            "does not hand native commands back to the binary (no BINARY_NATIVE dispatch)",
        ));
    }
}

// --- hook wiring -------------------------------------------------------------------------

/// The tasks a `mise run` command names, each with any arguments given to it:
/// `mise [-C dir] run [--flags] a ::: b arg`.
fn mise_run(simple: &Simple) -> Option<Vec<(String, Vec<String>)>> {
    let (at, _) = shell::command_at(&simple.words);
    let command = simple.words.get(at)?;
    let base = command.rsplit(['/', '\\']).next().unwrap_or(command);
    if base != "mise" && base != "mise.exe" {
        return None;
    }
    let mut words = simple.words[at + 1..].iter().peekable();
    // mise's own options before the subcommand.
    while let Some(word) = words.peek() {
        if matches!(
            word.as_str(),
            "-C" | "--cd" | "-E" | "--env" | "-j" | "--jobs"
        ) {
            words.next();
            words.next();
        } else if word.starts_with('-') {
            words.next();
        } else {
            break;
        }
    }
    match words.next()?.as_str() {
        "run" | "r" => {}
        "tasks" | "task" | "t" if words.next().map(String::as_str) == Some("run") => {}
        _ => return None,
    }
    let rest: Vec<&String> = words.skip_while(|word| word.starts_with('-')).collect();
    let mut tasks = Vec::new();
    for segment in rest.split(|word| *word == ":::") {
        if let Some((task, extra)) = segment.split_first() {
            tasks.push((
                task.to_string(),
                extra.iter().map(|w| w.to_string()).collect(),
            ));
        }
    }
    (!tasks.is_empty()).then_some(tasks)
}

fn is_baseline(call: &Call, action: &str) -> bool {
    call.args.len() == 2 && call.args[0] == "baseline" && call.args[1] == action
}

/// The index of the command in `simples` that runs `ws baseline <action>` where the text
/// reaches it: at the top level (not in a block, a function or a substitution), not behind
/// `||` or `&&`, and with nothing before it that always leaves (a top-level `exit`, `return`
/// or `exec` that is not itself behind `||`/`&&`) or that changes what leaving means (a
/// `trap`). An early `exit` inside a guard's block, or behind a test, is ordinary and
/// allowed. This is reading, not proof: it is used for the post-apply hook, where a miss
/// costs a baseline recorded late, never a file.
fn live_call(simples: &[Simple], action: &str) -> Option<usize> {
    for (at, simple) in simples.iter().enumerate() {
        let (command, exec) = shell::command_at(&simple.words);
        let word = simple.words.get(command).map(String::as_str);
        let certain = simple.depth == 0
            && !simple.substituted
            && !simple.condition
            && !matches!(simple.before, Some("||" | "&&" | "|"));
        if certain && ws_call(simple).is_some_and(|call| is_baseline(&call, action)) {
            return Some(at);
        }
        if word == Some("trap")
            || (certain && (exec || matches!(word, Some("exit" | "return" | "goto"))))
        {
            return None;
        }
    }
    None
}

/// What a pre-apply task must be.
#[derive(Clone, Copy)]
enum Form {
    /// A script under `tasks/`: this file, whole. Every byte of it, the interpreter line,
    /// mise's directive comments and ordinary comments included, because mise reads more of
    /// a script than its commands (`#MISE sources=…`, `# MISE env=…`), in spellings that
    /// are not worth guessing at. Line ends aside on a Windows checkout, where it is not run.
    Script(&'static str),
    /// A task declared in a config (Windows): this `run_windows`, exactly, `run = "true"`,
    /// and no key beside `description` and `hide`. When the command runs a script of the
    /// tree's, that script too, whole: its path in the tree and its text.
    Declared {
        run: &'static str,
        script: Option<(&'static str, &'static str)>,
    },
}

/// How a pre-apply hook may be written: the hook line, the task it runs, and what that
/// task must be.
struct PreForm {
    os: Os,
    line: &'static str,
    task: &'static str,
    form: Form,
}

/// The keys a pre-apply task declared in a config may have. Anything else (`shell`,
/// `sources`, `env`, `dir`, `depends`…) changes when or how it runs.
const DECLARED_KEYS: [&str; 4] = ["description", "hide", "run", "run_windows"];

/// Every form of the pre-apply hook this binary knows to stop an apply when the backup
/// fails. The hook is the one place where a mistake costs a person their file, and neither
/// shell text nor what mise makes of a task file can be judged in general: three attempts
/// at judging (shapes of command, then commands with comments set aside, then commands plus
/// a list of directives) were each shown to accept a task that lets the apply through. So
/// nothing is judged. The hook line and its task are compared with these, whole, and
/// anything else fails.
///
/// A change to the pre-apply hook, a comment in its script included, therefore takes two
/// steps, as any change that needs new program behaviour does (design 7): a release of this
/// program that knows the new form, then the tree.
const PRE_FORMS: &[PreForm] = &[
    // Today: through the Python. Exit 3 from `ws.py` is passed on; anything else is 0.
    PreForm {
        os: Os::Linux,
        line: "mise run --skip-tools dotfiles-snapshot",
        task: "dotfiles-snapshot",
        form: Form::Script(include_str!("hooks/dotfiles-snapshot.today")),
    },
    PreForm {
        os: Os::Windows,
        line: "mise run --skip-tools dotfiles-snapshot-win",
        task: "dotfiles-snapshot-win",
        form: Form::Declared {
            run: "python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0",
            script: None,
        },
    },
    // Stage 8, Linux: the same hook line, and a task that runs the binary this checkout
    // pins. The binary is found through mise each time, never through the pointer (which
    // may not exist yet, or may still name an older release), and installed if it is not
    // there. Anything but success, the binary missing, not installable, not startable or
    // killed included, is exit 3. Tried under the real mise in tests/native_hook.rs.
    PreForm {
        os: Os::Linux,
        line: "mise run --skip-tools dotfiles-snapshot",
        task: "dotfiles-snapshot",
        form: Form::Script(NATIVE_SNAPSHOT),
    },
    // Stage 8, Windows: the same hook line, and a task that runs a PowerShell script of the
    // tree's, which does what the Linux wrapper does. Anything but success is exit 3, and
    // the task's own `|| exit /b 3` covers PowerShell not starting at all. Tried under the
    // real mise on Windows in tests/native_hook_windows.rs.
    PreForm {
        os: Os::Windows,
        line: "mise run --skip-tools dotfiles-snapshot-win",
        task: "dotfiles-snapshot-win",
        form: Form::Declared {
            run: WINDOWS_SNAPSHOT_RUN,
            script: Some((WINDOWS_SNAPSHOT_SCRIPT, WINDOWS_SNAPSHOT)),
        },
    },
];

/// The stage 8 pre-apply task on Windows: its `run_windows`, where its script is in the
/// tree, and the script, whole.
pub const WINDOWS_SNAPSHOT_RUN: &str = "pwsh -NoProfile -ExecutionPolicy Bypass -File \"{{ xdg_config_home }}/mise/scripts/ws-dotfiles-snapshot.ps1\" || exit /b 3";
pub const WINDOWS_SNAPSHOT_SCRIPT: &str = "scripts/ws-dotfiles-snapshot.ps1";
const WINDOWS_SNAPSHOT: &str = include_str!("hooks/ws-dotfiles-snapshot.ps1");

/// The stage 8 post-apply task on Windows, the same three things. Like the Linux one it
/// reaches `ws baseline record` by a path mise gives it, so it is known by its text.
pub const WINDOWS_RECORD_RUN: &str = "pwsh -NoProfile -ExecutionPolicy Bypass -File \"{{ xdg_config_home }}/mise/scripts/ws-dotfiles-baseline.ps1\" || exit /b 0";
pub const WINDOWS_RECORD_SCRIPT: &str = "scripts/ws-dotfiles-baseline.ps1";
const WINDOWS_RECORD: &str = include_str!("hooks/ws-dotfiles-baseline.ps1");

/// Whether a PowerShell script in the tree is `known`. Line ends are set aside on both
/// sides and on every platform: a Windows checkout has CRLF, PowerShell reads either, and
/// nothing else about the file may differ.
fn same_powershell(text: &str, known: &str) -> bool {
    text.replace("\r\n", "\n") == known.replace("\r\n", "\n")
}

/// The stage 8 pre-apply task on Linux, whole (see `PRE_FORMS`).
const NATIVE_SNAPSHOT: &str = include_str!("hooks/dotfiles-snapshot");

/// The stage 8 post-apply task on Linux, whole. It reaches `ws baseline record` through a
/// path mise gives it, which the reader cannot follow, so it is known by its text.
const NATIVE_RECORD: &str = include_str!("hooks/dotfiles-baseline");

/// Whether a script in the tree is `known`, byte for byte. The text built into this binary
/// may have been checked out with CRLF line ends where it was built, so those are set aside
/// in it; in the tree they are set aside only on Windows, where the script is not run.
fn same_script(text: &str, known: &str) -> bool {
    let known = known.replace("\r\n", "\n");
    if cfg!(windows) {
        text.replace("\r\n", "\n") == known
    } else {
        text == known
    }
}

/// Why a task declared in a config is not the form: its command for this OS, exactly, and
/// no key beside it that changes when or how mise runs it.
fn declared_problem(table: &toml::Table, body: &str) -> Option<String> {
    if let Some(key) = table
        .keys()
        .find(|key| !DECLARED_KEYS.contains(&key.as_str()))
    {
        return Some(format!(
            "has the key `{key}`, which changes when or how mise runs it"
        ));
    }
    if table.get("run_windows").and_then(toml::Value::as_str) != Some(body) {
        return Some("has a `run_windows` that is not the form's, exactly".to_string());
    }
    // What other platforms run in its place: nothing.
    if table.get("run").and_then(toml::Value::as_str) != Some("true") {
        return Some("has a `run` that is not `true`".to_string());
    }
    None
}

/// Whether command text reaches `ws baseline record`: a call certain to be reached, or a
/// task it runs with `mise run` (or depends on) that does, followed as far as it leads.
fn reaches_record(tree: &Tree, text: &str, os: Os, depth: usize) -> bool {
    let simples = shell::simples(text);
    if live_call(&simples, "record").is_some()
        || (os == Os::Linux && same_script(text, NATIVE_RECORD))
        || (os == Os::Windows
            && text == WINDOWS_RECORD_RUN
            && tree
                .text(WINDOWS_RECORD_SCRIPT)
                .is_some_and(|script| same_powershell(&script, WINDOWS_RECORD)))
    {
        return true;
    }
    if depth == 0 {
        return false;
    }
    for simple in simples.iter().filter(|simple| {
        simple.depth == 0
            && !simple.substituted
            && !simple.condition
            && !matches!(simple.before, Some("||" | "&&" | "|"))
    }) {
        for (name, _) in mise_run(simple).unwrap_or_default() {
            if let Some(task) = tree.task(&name, os)
                && task_runs(tree, &task)
                && (reaches_record(tree, &task.text, os, depth - 1)
                    || task.depends.iter().any(|dependency| {
                        tree.task(dependency, os)
                            .is_some_and(|task| reaches_record(tree, &task.text, os, depth - 1))
                    }))
            {
                return true;
            }
        }
    }
    false
}

/// mise silently skips a task script that is not executable. Checked where the tree's modes
/// are real (not on Windows, whose checkouts carry none).
fn task_runs(tree: &Tree, task: &Task) -> bool {
    !task.file || cfg!(windows) || crate::core::fs::is_executable(&tree.dir.join(&task.path))
}

/// Each OS's config declares both dotfile hooks, each leads to the baseline command it is
/// for as that OS would run it, and the pre-apply hook can stop an apply.
fn hook_wiring(tree: &mut Tree) {
    const CONTRACT: &str = "hook wiring";
    let mut found = Vec::new();
    for (file, os) in [
        ("config.linux.toml", Os::Linux),
        ("config.windows.toml", Os::Windows),
    ] {
        if tree.config(file).is_none() {
            continue;
        }
        for hook in ["pre-dotfiles", "post-dotfiles"] {
            // The OS's own file must declare it; `config.toml` loads on both and a hook there
            // runs as well, so it is held to the same rule.
            let mut declared = false;
            for source in [file, "config.toml"] {
                let Some(text) = tree
                    .config(source)
                    .and_then(hooks_of)
                    .and_then(|hooks| hooks.get(hook))
                    .and_then(toml::Value::as_str)
                else {
                    continue;
                };
                declared |= source == file;
                let path = format!("{source} [bootstrap.hooks] {hook}");
                if hook == "post-dotfiles" {
                    if !reaches_record(tree, text, os, 5) {
                        found.push(finding(
                            CONTRACT,
                            path,
                            "does not lead to `ws baseline record`",
                        ));
                    }
                    continue;
                }
                if let Some(problem) = pre_hook_problem(tree, text, os) {
                    found.push(finding(CONTRACT, path, problem));
                }
            }
            if !declared {
                found.push(finding(
                    CONTRACT,
                    format!("{file} [bootstrap.hooks] {hook}"),
                    "is not declared",
                ));
            }
        }
    }
    found.extend(hook_surroundings(tree));
    tree.findings.extend(found);
}

/// Why this pre-apply hook is not one this binary knows to stop an apply when the backup
/// fails, or `None` when it is one of `PRE_FORMS`.
fn pre_hook_problem(tree: &Tree, line: &str, os: Os) -> Option<String> {
    const TWO_STEPS: &str = "A new form needs a ws release that knows it before the tree uses it.";
    let forms: Vec<&PreForm> = PRE_FORMS
        .iter()
        .filter(|form| form.os == os && form.line == line.trim())
        .collect();
    if forms.is_empty() {
        return Some(format!(
            "is not a form this ws knows to stop an apply when the backup fails (it is compared \
             exactly; nothing may be added to it). {TWO_STEPS}"
        ));
    }
    let mut problem = None;
    for form in forms {
        let name = form.task;
        // A script form allows no table for the task in any config at all: mise lays a
        // table's keys (`env`, `sources`, `shell`…) over the script, with or without a `run`.
        // A declared form allows exactly the one table.
        let (scripts, tables) = tree.definitions(name);
        let expected = match form.form {
            Form::Script(_) => (1, 0),
            Form::Declared { .. } => (0, 1),
        };
        let Some(task) = tree.task(name, os) else {
            problem = Some(format!("runs the task `{name}`, which is not defined"));
            continue;
        };
        let wrong: Option<String> = if (scripts, tables) != expected {
            Some(match form.form {
                Form::Script(_) if scripts == 0 => {
                    "is declared in a config, where the form is a script".to_string()
                }
                Form::Script(_) => format!(
                    "also has a `[tasks.{name}]` table in a config, whose keys mise would lay over the script"
                ),
                Form::Declared { .. } if scripts > 0 => {
                    "is also a script under tasks/, where the form is declared in a config"
                        .to_string()
                }
                Form::Declared { .. } => "is declared in more than one config".to_string(),
            })
        } else {
            match form.form {
                Form::Script(_) if !task_runs(tree, &task) => {
                    Some("is not executable: mise skips it without a word".to_string())
                }
                Form::Script(known) => (!same_script(&task.text, known))
                    .then(|| "is not, byte for byte, the script the form is".to_string()),
                Form::Declared { run, script } => tree
                    .declared(name)
                    .and_then(|table| declared_problem(table, run))
                    .or_else(|| {
                        let (path, known) = script?;
                        match tree.text(path) {
                            None => Some(format!("runs {path}, which is not in the tree")),
                            Some(text) if !same_powershell(&text, known) => Some(format!(
                                "runs {path}, which is not, byte for byte, the script the form is"
                            )),
                            Some(_) => None,
                        }
                    }),
            }
        };
        // No problem with this form settles it: `?` leaves with "no problem".
        let wrong = wrong?;
        problem = Some(format!(
            "runs {}, which {wrong}: not a form this ws knows to pass a failed backup on. {TWO_STEPS}",
            task.path
        ));
    }
    problem
}

/// The top-level tables a config may have. A table this program does not know (`[hooks]`,
/// `[task_config]`, `[alias]`, `[plugins]`, one a later mise adds) could change what a
/// hook's task is or whether it runs, and nothing here has thought about it.
const CONFIG_TABLES: [&str; 8] = [
    "min_version",
    "settings",
    "vars",
    "tools",
    "env",
    "dotfiles",
    "tasks",
    "bootstrap",
];
/// Of those, the two the per-host config (`config.local.toml`, git-ignored) may not have.
const LOCAL_ONLY_THE_CHECKOUTS: [&str; 2] = ["tasks", "bootstrap"];
/// What `miserc.toml` (git-ignored, written per host) may hold.
const MISERC: [&str; 2] = ["env", "auto_env"];
/// The settings a config may set. mise has many, some of which skip tasks or change how
/// they run, and gains more; a list of the bad ones would always be one short.
const SETTINGS: [&str; 1] = ["locked"];
/// The environment a config may give every tool and task. Each of these is a switch for
/// one program. A variable that reaches the hook's shell is another matter (`BASH_ENV`
/// runs a file before the script; `PATH` puts another `mise` first; `WS_BACKED_UP` tells
/// the hook the backup was already taken), and that is not a list that can be completed
/// either, so the ones known to be harmless are listed instead.
const ENV: [&str; 4] = [
    "JCODE_NO_AUTO_UPDATE",
    "JCODE_NO_TELEMETRY",
    "GRAFT_NO_STATUSLINE",
    "DO_NOT_TRACK",
];

/// What else in the tree decides whether the hooks run at all, or what they run in: the
/// findings for it. mise reads more than the three configs this program reads, and what a
/// config can say about tasks and their environment is open-ended, so each of these is a
/// list of what is allowed, not of what is forbidden. Adding to one is a change to this
/// program first (the two-step rule), like a new form of the hook.
fn hook_surroundings(tree: &Tree) -> Vec<Finding> {
    const CONTRACT: &str = "hook wiring";
    const TWO_STEPS: &str = "A new one needs a ws release that allows it before the tree uses it.";
    let mut found = Vec::new();
    // Config files mise would load and this program does not read.
    let mut strays: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(tree.dir.join("conf.d")) {
        strays.extend(
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".toml"))
                .map(|name| format!("conf.d/{name}")),
        );
    }
    if let Ok(entries) = std::fs::read_dir(tree.dir) {
        for name in entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
        {
            let config = name.ends_with(".toml")
                && ["config.", "mise.", ".mise.", "miserc", ".miserc"]
                    .iter()
                    .any(|start| name.starts_with(start));
            // The three this program reads, and the two per-host files every host has
            // (both read below).
            if config
                && !CONFIGS.contains(&name.as_str())
                && name != "config.local.toml"
                && name != "miserc.toml"
            {
                strays.push(name);
            }
        }
    }
    strays.sort();
    for name in strays {
        found.push(finding(
            CONTRACT,
            name,
            "is a config mise would load and ws does not read: a hook, a task or a setting in it would go unchecked",
        ));
    }
    let mut read: Vec<(String, toml::Table)> = tree
        .configs
        .iter()
        .map(|(name, table)| (name.to_string(), table.clone()))
        .collect();
    // The per-host file is this host's `[vars]` and its overrides of tools and dotfiles. It
    // is held to the same lists, and it declares no task and no bootstrap step: those are
    // the checkout's.
    match tree
        .text("config.local.toml")
        .map(|text| text.parse::<toml::Table>())
    {
        Some(Ok(local)) => read.push(("config.local.toml".to_string(), local)),
        Some(Err(_)) => found.push(finding(
            CONTRACT,
            "config.local.toml",
            "is not TOML this binary can read",
        )),
        None => {}
    }
    // `miserc.toml` says which of the configs load on this host (`scripts/lib/mise-env.sh`
    // and `bootstrap.ps1` write it), and nothing else.
    match tree
        .text("miserc.toml")
        .map(|text| text.parse::<toml::Table>())
    {
        Some(Ok(rc)) => {
            for key in rc.keys().filter(|key| !MISERC.contains(&key.as_str())) {
                found.push(finding(
                    CONTRACT,
                    format!("miserc.toml {key}"),
                    format!("is not a key this ws knows miserc.toml to have. {TWO_STEPS}"),
                ));
            }
        }
        Some(Err(_)) => found.push(finding(
            CONTRACT,
            "miserc.toml",
            "is not TOML this binary can read",
        )),
        None => {}
    }
    for (file, table) in &read {
        let local = file == "config.local.toml";
        for key in table.keys() {
            if local && LOCAL_ONLY_THE_CHECKOUTS.contains(&key.as_str()) {
                found.push(finding(
                    CONTRACT,
                    format!("{file} [{key}]"),
                    "is the checkout's to declare, not the per-host config's",
                ));
            } else if !CONFIG_TABLES.contains(&key.as_str()) {
                found.push(finding(
                    CONTRACT,
                    format!("{file} [{key}]"),
                    format!("is not a table this ws knows a config to have. {TWO_STEPS}"),
                ));
            }
        }
        match table.get("settings") {
            None => {}
            Some(toml::Value::Table(settings)) => {
                for key in settings
                    .keys()
                    .filter(|key| !SETTINGS.contains(&key.as_str()))
                {
                    found.push(finding(
                        CONTRACT,
                        format!("{file} [settings] {key}"),
                        format!(
                            "is not a setting this ws knows to leave the hooks alone. {TWO_STEPS}"
                        ),
                    ));
                }
            }
            Some(_) => found.push(finding(
                CONTRACT,
                format!("{file} [settings]"),
                "is not a table",
            )),
        }
        match table.get("env") {
            None => {}
            Some(toml::Value::Table(env)) => {
                for (key, value) in env {
                    if !ENV.contains(&key.as_str()) {
                        found.push(finding(
                            CONTRACT,
                            format!("{file} [env] {key}"),
                            format!(
                                "is not a variable this ws knows to be harmless to the hooks, which run with it set. {TWO_STEPS}"
                            ),
                        ));
                    } else if value.is_table() || value.is_array() {
                        found.push(finding(
                            CONTRACT,
                            format!("{file} [env] {key}"),
                            "is not a plain value",
                        ));
                    }
                }
            }
            // `[[env]]`, an array of tables, is another way mise takes it.
            Some(_) => found.push(finding(
                CONTRACT,
                format!("{file} [env]"),
                "is not one plain table: written any other way ws does not read what it sets",
            )),
        }
    }
    found
}

// --- the update entry --------------------------------------------------------------------

fn update_entry(tree: &mut Tree) {
    const CONTRACT: &str = "update entry";
    match tree.task("update", Os::Linux) {
        None => tree.findings.push(finding(
            CONTRACT,
            "tasks/update",
            "the `update` task is missing: `ws update` has nothing to run on Linux",
        )),
        Some(task) if shell::simples(&task.text).is_empty() => tree.findings.push(finding(
            CONTRACT,
            task.path,
            "the `update` task runs nothing",
        )),
        Some(task) if !task_runs(tree, &task) => tree.findings.push(finding(
            CONTRACT,
            task.path,
            "is not executable: mise skips it without a word",
        )),
        Some(_) => {}
    }
    let windows = tree
        .config("config.windows.toml")
        .and_then(|table| {
            table
                .get("tasks")?
                .as_table()?
                .get("update-windows")?
                .get("run_windows")
        })
        .and_then(toml::Value::as_str)
        .is_some_and(|run| !run.trim().is_empty());
    if tree.config("config.windows.toml").is_some() && !windows {
        tree.findings.push(finding(
            CONTRACT,
            "config.windows.toml [tasks.update-windows]",
            "has no `run_windows`: `ws update` has nothing to run on Windows",
        ));
    }
}

// --- dotfile entries ---------------------------------------------------------------------

/// Whole-file entries are `copy` or `template` with a source, the two kinds the model
/// answers for; an `exclude` is a list of patterns. Line and block edits are mise's own.
/// What mise reads on a host, relative to the home directory: its config (this checkout
/// among it), the configs it finds beside and above that, its data, state and cache, and
/// itself. An apply that writes any of these changes what the next apply's hooks are or
/// whether they run: a copied `conf.d` file with `task.skip`, a task script copied over
/// the pre-apply one, a `~/mise.toml` that declares the task again (each shown against the
/// real mise by the reviewer: the first apply runs the hook, every later one does not).
const MISE_READS: [&str; 15] = [
    ".config/mise",
    ".config/mise.toml",
    ".config/mise.local.toml",
    "mise.toml",
    "mise.local.toml",
    ".mise.toml",
    ".mise.local.toml",
    ".mise",
    ".tool-versions",
    ".local/share/mise",
    ".local/state/mise",
    ".cache/mise",
    ".local/bin/mise",
    "appdata/local/mise",
    "appdata/local/mise.toml",
];

/// Why a dotfile entry must not write to `target`, if it must not. Entries are written
/// `~/...`; anything else is not a place this program can reason about. A directory entry
/// above one of mise's own paths is refused only when its source would put something
/// there (`~/.local/bin` is such an entry, and must not carry a `mise`).
fn target_problem(dir: &Path, target: &str, source: Option<&str>) -> Option<String> {
    let Some(rest) = target.strip_prefix("~/") else {
        return Some("is not written `~/...`: where it lands on a host cannot be read".to_string());
    };
    let parts: Vec<String> = rest
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_lowercase)
        .collect();
    if parts.iter().any(|part| part == "..") {
        return Some("has a `..` in its target".to_string());
    }
    for known in MISE_READS {
        let known_parts: Vec<&str> = known.split('/').collect();
        let shared = parts
            .iter()
            .zip(&known_parts)
            .take_while(|(a, b)| a.as_str() == **b)
            .count();
        if shared == known_parts.len() {
            return Some(format!(
                "writes to ~/{known}, which mise reads: an apply would change what the next apply's hooks are"
            ));
        }
        if shared == parts.len() {
            // The entry is a directory above it: what would its source put there?
            let below = known_parts[shared..].join("/");
            let lands = source.is_some_and(|source| {
                let from = dir.join(source);
                // Names are compared without case, as the filesystems this lands on may.
                let mut at = vec![from];
                for want in below.split('/') {
                    at = at
                        .iter()
                        .filter_map(|dir| std::fs::read_dir(dir).ok())
                        .flat_map(|entries| entries.flatten())
                        .filter(|entry| entry.file_name().to_string_lossy().to_lowercase() == want)
                        .map(|entry| entry.path())
                        .collect();
                }
                !at.is_empty()
            });
            if lands || source.is_none() {
                return Some(format!(
                    "would write ~/{known}, which mise reads: an apply would change what the next apply's hooks are"
                ));
            }
        }
    }
    None
}

fn dotfile_entries(tree: &mut Tree) {
    const CONTRACT: &str = "dotfile entries";
    let mut found = Vec::new();
    // The per-host config's entries are applied like any other, so where they write counts.
    if let Some(local) = tree
        .text("config.local.toml")
        .and_then(|text| text.parse::<toml::Table>().ok())
        && let Some(entries) = local.get("dotfiles").and_then(toml::Value::as_table)
    {
        for (target, entry) in entries {
            let source = entry.get("source").and_then(toml::Value::as_str);
            if let Some(problem) = target_problem(tree.dir, target, source) {
                found.push(finding(
                    CONTRACT,
                    format!("config.local.toml [dotfiles] \"{target}\""),
                    problem,
                ));
            }
        }
    }
    for (file, table) in &tree.configs {
        let Some(entries) = table.get("dotfiles").and_then(toml::Value::as_table) else {
            continue;
        };
        for (target, entry) in entries {
            let path = format!("{file} [dotfiles] \"{target}\"");
            let Some(entry) = entry.as_table() else {
                found.push(finding(CONTRACT, path, "is not a table"));
                continue;
            };
            // Whatever kind of entry it is (a whole file, a line, a block), where it writes.
            let source = entry.get("source").and_then(toml::Value::as_str);
            if let Some(problem) = target_problem(tree.dir, target, source) {
                found.push(finding(CONTRACT, path.as_str(), problem));
            }
            let edits = entry.contains_key("line") || entry.contains_key("block");
            if edits && entry.contains_key("mode") {
                found.push(finding(
                    CONTRACT,
                    path.as_str(),
                    "is both a whole-file entry (it has a mode) and an edit (a line or block)",
                ));
                continue;
            }
            if edits || (entry.contains_key("template") && !entry.contains_key("mode")) {
                continue;
            }
            match entry.get("mode").and_then(toml::Value::as_str) {
                Some("copy" | "template") => {}
                Some(other) => found.push(finding(
                    CONTRACT,
                    path.as_str(),
                    format!("has mode `{other}`: only copy and template entries are modelled"),
                )),
                None => found.push(finding(
                    CONTRACT,
                    path.as_str(),
                    "has no mode (copy or template), and is not a line or block edit",
                )),
            }
            if !entry
                .get("source")
                .and_then(toml::Value::as_str)
                .is_some_and(|source| !source.is_empty())
            {
                found.push(finding(CONTRACT, path.as_str(), "has no source"));
            }
            if let Some(exclude) = entry.get("exclude") {
                let strings = exclude
                    .as_array()
                    .is_some_and(|list| list.iter().all(toml::Value::is_str));
                if !strings {
                    found.push(finding(
                        CONTRACT,
                        path.as_str(),
                        "has an `exclude` that is not a list of strings",
                    ));
                }
            }
        }
    }
    tree.findings.extend(found);
}

// --- the state format --------------------------------------------------------------------

/// The baseline index version the tree's own code writes is the one this binary writes.
/// Read from the Python while it is there, and from this program's source in the tree; a
/// tree with neither says nothing about its format, and that is a finding too.
fn state_format(tree: &mut Tree) {
    const CONTRACT: &str = "state format";
    let pins = [
        ("scripts/ws/wslib/baseline.py", "VERSION = ", ""),
        (
            "crates/ws/src/dotfiles/store.rs",
            "pub const VERSION: i64 = ",
            ";",
        ),
    ];
    let mut read = 0;
    for (file, before, after) in pins {
        let Some(text) = tree.text(file) else {
            continue;
        };
        read += 1;
        // Every line that is exactly the declaration, so a look-alike above it decides nothing.
        let stated: Vec<i64> = text
            .lines()
            .filter_map(|line| {
                line.trim_end()
                    .strip_prefix(before)?
                    .strip_suffix(after)?
                    .parse()
                    .ok()
            })
            .collect();
        match stated.as_slice() {
            [version] if *version == store::VERSION => {}
            [version] => tree.findings.push(finding(
                CONTRACT,
                file,
                format!(
                    "the tree's baseline index is version {version}; this binary reads and writes version {}",
                    store::VERSION
                ),
            )),
            [] => tree.findings.push(finding(
                CONTRACT,
                file,
                "does not say which baseline index version it writes",
            )),
            _ => tree.findings.push(finding(
                CONTRACT,
                file,
                "states the baseline index version more than once",
            )),
        }
    }
    if read == 0 {
        tree.findings.push(finding(
            CONTRACT,
            "scripts/ws/wslib/baseline.py",
            "neither it nor crates/ws/src/dotfiles/store.rs is in the tree, so nothing says which \
             baseline index version the tree expects",
        ));
    }
}

/// The findings as `--json` prints them.
pub fn as_json(findings: &[Finding]) -> String {
    let list: Vec<serde_json::Value> = findings
        .iter()
        .map(|f| json!({"contract": f.contract, "path": f.path, "message": f.message}))
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls(text: &str) -> Vec<(Vec<String>, bool)> {
        calls_in(text)
            .into_iter()
            .map(|(_, call)| (call.args, call.python))
            .collect()
    }

    fn wrappers(text: &str) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        in_wrappers(text, "t", &mut out);
        out.into_iter().map(|i| i.call.args).collect()
    }

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn a_call_is_found_in_either_form_wherever_it_is_the_command() {
        assert_eq!(
            calls("\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot\nrc=$?"),
            [(list(&["baseline", "snapshot"]), true)]
        );
        assert_eq!(
            calls(
                "python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline record || exit /b 0"
            ),
            [(list(&["baseline", "record"]), true)]
        );
        assert_eq!(
            calls("python-cli \"$HOME/.config/mise/scripts/ws/ws.py\" \"$@\""),
            [(vec![], true)]
        );
        for native in [
            "\"$HOME/.local/bin/ws\" frobnicate",
            "command ws frobnicate",
            "exec ws frobnicate",
            "env X=1 ws frobnicate",
            "X=1 Y=2 ws frobnicate",
            "sudo -n ws frobnicate",
            "timeout 5 ws frobnicate",
            "if ! ws frobnicate; then exit 3; fi",
            "true && ws frobnicate",
            "mise exec -- ws frobnicate",
            "x=\"$(ws frobnicate)\"",
            "y=`ws frobnicate`",
            "sh -c \"ws frobnicate\"",
            "^ws frobnicate",
            "ws.cmd frobnicate %*",
            "ws \\\n  frobnicate",
        ] {
            assert_eq!(calls(native), [(list(&["frobnicate"]), false)], "{native}");
        }
    }

    #[test]
    fn what_only_mentions_ws_is_not_a_call() {
        for quiet in [
            "# ws.py exits 3\n  # ws frobnicate",
            "test -f scripts/ws/ws.py",
            "grep -q ws.py tasks/update",
            "python3 -m py_compile scripts/ws/ws.py scripts/ws/wslib/cli.py",
            "cp scripts/ws/ws.py /tmp/x",
            "ws=\"$HOME/.local/bin/ws\"",
            "mise which ws",
            "command -v ws >/dev/null",
            "echo \"then run ws reconcile, or ws nonsense\"",
            "case \"$1\" in\n  ws) echo hi ;;\nesac",
            "cat <<EOF\nws frobnicate\nEOF",
            "exit 0 # \"$py\" scripts/ws/ws.py baseline snapshot",
            "row_bad \"herdr-core\" \"hc is missing: mise run herdr-core; ws apply\"",
        ] {
            assert_eq!(calls(quiet), [], "{quiet}");
        }
        // The script run for its own help is a call, with no subcommand to hold to a list.
        assert_eq!(
            calls("python3 scripts/ws/ws.py --help"),
            [(list(&["--help"]), true)]
        );
    }

    #[test]
    fn a_shell_files_own_ws_calls_are_found_wherever_they_are_written() {
        assert_eq!(
            wrappers("alias wse='ws edit'\nalias wsu=\"ws update\""),
            [list(&["edit"]), list(&["update"])]
        );
        assert_eq!(
            wrappers("alias wse = ws edit\nexport alias wsb = ws bench list"),
            [list(&["edit"]), list(&["bench", "list"])]
        );
        assert_eq!(wrappers("wsa() { ws apply \"$@\"; }"), [list(&["apply"])]);
        assert_eq!(
            wrappers("def --wrapped wse [...args: string@ws-targets] { ws edit ...$args }"),
            [list(&["edit"])]
        );
        assert_eq!(
            wrappers("function wsa { ws apply @args }"),
            [list(&["apply"])]
        );
        // A body on several lines, in each shell's way of writing one.
        assert_eq!(wrappers("wsh() {\n  ws help\n}"), [list(&["help"])]);
        assert_eq!(
            wrappers(
                "function ws-targets {\n        (ws status --json | ConvertFrom-Json).files\n}"
            ),
            [list(&["status", "--json"])]
        );
        assert_eq!(
            wrappers(
                "def ws-targets [] {\n    try { ws status --json | from json } catch { [] }\n}"
            ),
            [list(&["status", "--json"])]
        );
        assert_eq!(
            wrappers("wsq() { noglob ws reconcile --list >/dev/null 2>&1; }"),
            [list(&["reconcile", "--list"])]
        );
        // Arguments given at run time, prose and comments give nothing to check.
        assert_eq!(
            wrappers(
                "# ws then something\necho \"run ws reconcile in a terminal\"\nwsx() { ws \"$@\"; }\nws $args\nprint ws templates"
            ),
            Vec::<Vec<String>>::new()
        );
    }

    #[test]
    fn redirections_are_not_arguments() {
        assert_eq!(
            calls(
                "\"$HOME/.local/bin/ws\" baseline snapshot >&2 2>/dev/null </dev/null > log 2>> errors"
            ),
            [(list(&["baseline", "snapshot"]), false)]
        );
    }

    /// The forms are whole files, and the pointer is in none of them.
    #[test]
    fn the_hook_forms_are_files_compared_whole() {
        let good = NATIVE_SNAPSHOT.replace("\r\n", "\n");
        assert!(same_script(&good, NATIVE_SNAPSHOT));
        for form in PRE_FORMS {
            assert!(!form.line.contains(".local/bin") && !form.line.contains("ws.cmd"));
            let text = match form.form {
                Form::Script(text) => {
                    // Stage 8's is bash by its path: a tool that ships a `bash` is on
                    // the PATH mise gives a task.
                    let text = text.replace("\r\n", "\n");
                    assert!(
                        text.starts_with("#!/bin/bash\n")
                            || (form.line.contains("dotfiles-snapshot")
                                && text.contains("ws.py")
                                && text.starts_with("#!/usr/bin/env bash\n"))
                    );
                    text
                }
                Form::Declared { run, script } => {
                    assert!(run.ends_with(" || exit /b 3") || script.is_none(), "{run}");
                    format!("{run}\n{}", script.map_or("", |(_, text)| text))
                }
            };
            // The pointer is named only where a comment says it is not used.
            let commands: String = text
                .lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .collect();
            assert!(
                !commands.contains(".local/bin") && !commands.contains("ws.cmd"),
                "{text}"
            );
            assert!(
                text.contains("exit 3") || text.contains("exit /b 3"),
                "{text}"
            );
        }
        // Not one byte may differ: mise reads more of a script than its commands.
        for (what, bad) in [
            (
                "an interpreter that runs nothing",
                good.replacen("#!/bin/bash", "#!/bin/true", 1),
            ),
            (
                "an interpreter that only parses",
                good.replacen("#!/bin/bash", "#!/bin/bash -n", 1),
            ),
            ("no interpreter line", good.replacen("#!/bin/bash\n", "", 1)),
            (
                "sources: skipped when up to date",
                good.replace("#MISE hide=true", "#MISE hide=true\n#MISE sources=[\"x\"]"),
            ),
            (
                "the same directive with a space",
                good.replace("#MISE hide=true", "#MISE hide=true\n# MISE sources=[\"x\"]"),
            ),
            (
                "the bracket spelling",
                good.replace(
                    "#MISE hide=true",
                    "#MISE hide=true\n# [MISE] sources=[\"x\"]",
                ),
            ),
            (
                "env: another PATH",
                good.replace("#MISE hide=true", "#MISE env={PATH=\"/tmp/x\"}"),
            ),
            (
                "another description",
                good.replace("pre-dotfiles hook:", "pre hook:"),
            ),
            (
                "an ordinary comment added",
                good.replace("tool=", "# a note\ntool="),
            ),
            ("a blank line added", good.replace("tool=", "\ntool=")),
            (
                "a no-break space before a command",
                good.replace("\"$dir/ws\" baseline", "\u{a0}\"$dir/ws\" baseline"),
            ),
            (
                "a trailing space",
                good.replace("|| exit 3\n", "|| exit 3 \n"),
            ),
            (
                "a command changed",
                good.replace(
                    "\"$dir/ws\" baseline snapshot || exit 3",
                    "\"$dir/ws\" baseline snapshot || true",
                ),
            ),
            ("a command added", format!("{good}exit 0\n")),
            (
                "bash found through PATH",
                good.replacen("#!/bin/bash", "#!/usr/bin/env bash", 1),
            ),
            ("the last newline gone", good.trim_end().to_string()),
        ] {
            assert_ne!(bad, good, "{what}: the change did not apply");
            assert!(!same_script(&bad, NATIVE_SNAPSHOT), "{what}");
        }
        // CRLF line ends are another file where the script is run, the same file where it is not.
        assert_eq!(
            same_script(&good.replace('\n', "\r\n"), NATIVE_SNAPSHOT),
            cfg!(windows)
        );
    }

    /// Today's form is the tree's own script, so the tree passes; and the post-apply
    /// wrapper is known by its text.
    #[test]
    fn todays_script_form_is_the_trees_script() {
        let tree = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let script = std::fs::read_to_string(tree.join("tasks/dotfiles-snapshot")).unwrap();
        let known = PRE_FORMS.iter().any(|form| match form.form {
            Form::Script(text) => same_script(&script, text),
            Form::Declared { .. } => false,
        });
        assert!(
            known,
            "tasks/dotfiles-snapshot is not a form this binary knows"
        );
        assert!(same_script(
            &NATIVE_RECORD.replace("\r\n", "\n"),
            NATIVE_RECORD
        ));
    }

    #[test]
    fn a_declared_task_is_the_form_only_with_no_key_that_changes_how_it_runs() {
        let body = "python x baseline snapshot || exit /b 3";
        let table = |text: &str| text.parse::<toml::Table>().unwrap();
        let good =
            format!("description = \"d\"\nhide = true\nrun_windows = '{body}'\nrun = \"true\"\n");
        assert_eq!(declared_problem(&table(&good), body), None);
        for bad in [
            format!("{good}shell = \"true -c\"\n"),
            format!("{good}sources = [\"config.toml\"]\n"),
            format!("{good}env = {{ PATH = \"x\" }}\n"),
            format!("{good}dir = \"/tmp\"\n"),
            format!("{good}depends = [\"x\"]\n"),
            good.replace("exit /b 3", "exit /b 0"),
            good.replace("run = \"true\"", "run = \"false\""),
            good.replace("run = \"true\"\n", ""),
            format!("run_windows = ['{body}']\nrun = \"true\"\n"),
        ] {
            assert!(declared_problem(&table(&bad), body).is_some(), "{bad}");
        }
    }

    #[test]
    fn a_record_call_counts_only_where_the_text_reaches_it() {
        let call = "\"$py\" \"$root/scripts/ws/ws.py\" baseline record";
        // (`true && exit 0` before it is not told from an honest `[ -x … ] || exit 0`.)
        for reached in [
            format!("py=$(command -v python3) || {{\n  exit 0\n}}\n{call} || true\n"),
            format!("chmod 700 ~/.ssh 2>/dev/null || true; {call}\n"),
            "\"$HOME/.local/bin/ws\" baseline record\n".to_string(),
        ] {
            assert!(
                live_call(&shell::simples(&reached), "record").is_some(),
                "{reached}"
            );
        }
        for missed in [
            format!("true || {call}\n"),
            format!("false && {call}\n"),
            format!("exit 0\n{call}\n"),
            format!("trap 'exit 0' EXIT\n{call}\n"),
            format!("exec true\n{call}\n"),
            format!("if false; then\n  {call}\nfi\n"),
            format!("never() {{ {call}; }}\n"),
            format!("echo {call}\n"),
            format!("x=$({call})\n"),
            format!("cat <<EOF\n{call}\nEOF\n"),
            format!("x='\n{call}\n'\n"),
        ] {
            assert_eq!(
                live_call(&shell::simples(&missed), "record"),
                None,
                "{missed}"
            );
        }
    }

    #[test]
    fn mise_run_is_read_with_its_options_and_chains() {
        let tasks = |line: &str| {
            mise_run(&shell::simples(line)[0]).map(|tasks| {
                tasks
                    .into_iter()
                    .map(|(name, extra)| {
                        format!(
                            "{name}{}",
                            if extra.is_empty() {
                                String::new()
                            } else {
                                format!("+{}", extra.join("+"))
                            }
                        )
                    })
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            tasks("mise run --skip-tools dotfiles-snapshot"),
            Some(list(&["dotfiles-snapshot"]))
        );
        assert_eq!(
            tasks("mise -C \"$HOME\" run a ::: b ::: c"),
            Some(list(&["a", "b", "c"]))
        );
        assert_eq!(tasks("mise r a"), Some(list(&["a"])));
        assert_eq!(tasks("mise tasks run a"), Some(list(&["a"])));
        assert_eq!(
            tasks("mise run a --help ::: b x y"),
            Some(list(&["a+--help", "b+x+y"]))
        );
        assert_eq!(tasks("echo mise run a"), None);
        assert_eq!(tasks("mise which ws"), None);
    }

    #[test]
    fn a_version_is_three_plain_numbers() {
        assert_eq!(version_numbers("0.1.6"), Some((0, 1, 6)));
        assert_eq!(version_numbers("10.20.30"), Some((10, 20, 30)));
        for bad in [
            "+0.1.6",
            "00.1.6",
            "0.01.6",
            "0.1",
            "0.1.6.1",
            "0.1.6-rc1",
            "latest",
            "",
            "0.1.x",
            " 0.1.6",
        ] {
            assert_eq!(version_numbers(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_python_tuple_is_read_with_what_it_includes() {
        let source = "X = 1\nCOMPLETED = (\"a\", \"b\")\nSUBCOMMANDS = (*COMPLETED, \"c\",\n               \"d\")\n";
        assert_eq!(
            python_tuple(source, "SUBCOMMANDS"),
            Some(list(&["a", "b", "c", "d"]))
        );
        assert_eq!(python_tuple(source, "MISSING"), None);
    }
}
