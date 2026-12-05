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

    /// In how many places `name` is defined for `os`: a script under `tasks/`, and each
    /// config that declares it with a command for that OS.
    fn definitions(&self, name: &str, os: Os) -> usize {
        let script = usize::from(self.dir.join("tasks").join(name).is_file());
        let declared = self
            .configs
            .iter()
            .filter(|(_, table)| {
                table
                    .get("tasks")
                    .and_then(toml::Value::as_table)
                    .and_then(|tasks| tasks.get(name))
                    .is_some_and(|task| match os {
                        Os::Linux => task.get("run").is_some(),
                        Os::Windows => {
                            task.get("run_windows").is_some() || task.get("run").is_some()
                        }
                    })
            })
            .count();
        script + declared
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
        let native =
            cli::NATIVE.contains(&command.as_str()) || cli::OWN.contains(&command.as_str());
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

/// What this binary hands to the Python must be there: the script, the modules every
/// command goes through, each forwarded command in the Python's own list, and the dispatch
/// that hands this binary's commands back. (Whether each forwarded command's own module is
/// whole is the Python suite's to say, not something read from here.)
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
        // `_preview` is not a subcommand there: it is read before them.
        let there = if *command == "_preview" {
            source.contains("\"_preview\"")
        } else {
            known.contains(command)
        };
        if !there {
            tree.findings.push(finding(
                CONTRACT,
                "scripts/ws/wslib/cli.py",
                format!(
                    "this binary forwards `ws {command}`, which the tree's Python does not have"
                ),
            ));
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

/// How a pre-apply hook may be written: the hook line, and (when it runs a task) the task's
/// name and its body.
struct PreForm {
    os: Os,
    line: &'static str,
    /// The task the line runs and its whole body, comments and blank lines aside.
    task: Option<(&'static str, &'static str)>,
}

/// Every form of the pre-apply hook this binary knows to stop an apply when the backup
/// fails. The hook is the one place where a mistake costs a person their file, and shell
/// text cannot be judged in general: two attempts at recognising "shapes that pass a
/// failure on" were each shown to accept scripts that swallow it. So nothing is judged.
/// The hook line and its task are compared with these, exactly, and anything else fails.
///
/// A change to the pre-apply hook therefore takes two steps, as any change that needs new
/// program behaviour does (design 7): a release of this program that knows the new form,
/// then the tree.
const PRE_FORMS: &[PreForm] = &[
    // Today: through the Python. Exit 3 from `ws.py` is passed on; anything else is 0.
    PreForm {
        os: Os::Linux,
        line: "mise run --skip-tools dotfiles-snapshot",
        task: Some((
            "dotfiles-snapshot",
            "root=\"$(cd \"$(dirname \"$(readlink -f \"$0\")\")/..\" && pwd)\"\n\
             py=$(command -v python3) || {\n\
             echo \"ws: no pre-apply backup (no python3 yet): the apply goes ahead without one\" >&2\n\
             exit 0\n\
             }\n\
             \"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot\n\
             rc=$?\n\
             [ \"$rc\" -eq 3 ] && exit 3\n\
             exit 0",
        )),
    },
    PreForm {
        os: Os::Windows,
        line: "mise run --skip-tools dotfiles-snapshot-win",
        task: Some((
            "dotfiles-snapshot-win",
            "python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0",
        )),
    },
    // Stage 8, Linux: the same hook line, and a task that runs the binary this checkout
    // pins. The binary is found through mise each time, never through the pointer (which
    // may not exist yet, or may still name an older release), and installed if it is not
    // there. Anything but success, the binary missing, not installable, not startable or
    // killed included, is exit 3. The text is crates/ws/tests/fixtures/hooks/dotfiles-snapshot,
    // and a test holds the two equal.
    PreForm {
        os: Os::Linux,
        line: "mise run --skip-tools dotfiles-snapshot",
        task: Some(("dotfiles-snapshot", NATIVE_SNAPSHOT)),
    },
];

/// The body of the stage 8 pre-apply task on Linux (see `PRE_FORMS`).
const NATIVE_SNAPSHOT: &str = "tool=\"github:ArrushC/workstation\"\n\
     dir=$(mise -C \"$HOME\" where \"$tool\" 2>/dev/null) || {\n\
     mise -C \"$HOME\" install \"$tool\" >&2 || {\n\
     echo \"ws: PRE-APPLY CHECK FAILED: the ws this checkout pins is not installed and could not be installed, so nothing can check what the apply would overwrite. The apply is stopped.\" >&2\n\
     exit 3\n\
     }\n\
     dir=$(mise -C \"$HOME\" where \"$tool\") || exit 3\n\
     }\n\
     \"$dir/ws\" baseline snapshot || exit 3";

/// The body of the stage 8 post-apply task on Linux. It reaches `ws baseline record`
/// through a path mise gives it, which the reader cannot follow, so it is known by its text
/// (crates/ws/tests/fixtures/hooks/dotfiles-baseline).
const NATIVE_RECORD: &str = "tool=\"github:ArrushC/workstation\"\n\
     dir=$(mise -C \"$HOME\" where \"$tool\" 2>/dev/null) || {\n\
     echo \"ws baseline: the ws this checkout pins is not installed yet: skipped\" >&2\n\
     exit 0\n\
     }\n\
     \"$dir/ws\" baseline record || true";

/// A script's text with what cannot matter left out: comment lines, blank lines, and the
/// space at either end of a line.
fn body_of(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether command text reaches `ws baseline record`: a call certain to be reached, or a
/// task it runs with `mise run` (or depends on) that does, followed as far as it leads.
fn reaches_record(tree: &Tree, text: &str, os: Os, depth: usize) -> bool {
    let simples = shell::simples(text);
    if live_call(&simples, "record").is_some()
        || (os == Os::Linux && body_of(text) == NATIVE_RECORD)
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
        // A form with no task is the hook line alone, which matched: `?` leaves with
        // "no problem".
        let (name, body) = form.task?;
        let defined = tree.definitions(name, os);
        match (tree.task(name, os), defined) {
            (Some(task), 1) if !task_runs(tree, &task) => {
                problem = Some(format!(
                    "runs {}, which is not executable: mise skips it without a word",
                    task.path
                ));
            }
            (Some(task), 1) if body_of(&task.text) == body => return None,
            (Some(task), 1) => {
                problem = Some(format!(
                    "runs {}, whose body is not a form this ws knows to pass a failed backup on (it \
                     is compared exactly, comments and blank lines aside). {TWO_STEPS}",
                    task.path
                ));
            }
            (None, _) => problem = Some(format!("runs the task `{name}`, which is not defined")),
            (Some(_), _) => {
                problem = Some(format!(
                    "runs the task `{name}`, which is defined more than once (a script and a \
                     declared task): which one mise runs is not something to leave to chance"
                ));
            }
        }
    }
    problem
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
fn dotfile_entries(tree: &mut Tree) {
    const CONTRACT: &str = "dotfile entries";
    let mut found = Vec::new();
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

    /// The wrappers stage 8 will install are kept as files, tried against real mise
    /// (tests/native_hook.rs), and are the forms this binary knows, to the byte.
    #[test]
    fn the_native_hook_forms_are_the_wrapper_files() {
        assert_eq!(
            body_of(include_str!("../tests/fixtures/hooks/dotfiles-snapshot")),
            NATIVE_SNAPSHOT
        );
        assert_eq!(
            body_of(include_str!("../tests/fixtures/hooks/dotfiles-baseline")),
            NATIVE_RECORD
        );
        // Neither depends on the pointer.
        for body in [NATIVE_SNAPSHOT, NATIVE_RECORD] {
            assert!(
                !body.contains(".local/bin") && !body.contains("ws.cmd"),
                "{body}"
            );
        }
        // No form runs the snapshot without a way to fail, and none is the pointer.
        for form in PRE_FORMS {
            assert!(!form.line.contains(".local/bin") && !form.line.contains("ws.cmd"));
            let (_, body) = form.task.expect("every pre-apply form goes through a task");
            assert!(
                body.contains("exit 3") || body.contains("exit /b 3"),
                "{body}"
            );
        }
    }

    #[test]
    fn a_script_is_compared_without_its_comments_and_blank_lines() {
        assert_eq!(
            body_of("#!/usr/bin/env bash\n#MISE hide=true\n\n  a b\r\n# note\n\tc\n"),
            "a b\nc"
        );
        // A trailing comment is part of a line, and so of the comparison.
        assert_ne!(body_of("a b # note"), body_of("a b"));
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
