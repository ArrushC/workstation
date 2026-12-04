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

/// The `ws <subcommand>` calls a shell file makes through its `ws` function, where the
/// arguments are written in the file: an alias (`alias wse='ws edit'`), or a wrapper defined
/// on one line (`wsa() { ws apply "$@"; }`, `function wsa { ws apply @args }`, `def … { ws
/// edit ...$args }`). A bare `ws` elsewhere in such a file is the palette with search words,
/// which is the Python's to read.
fn in_wrappers(text: &str, path: &str, out: &mut Vec<Invocation>) {
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        let body: String = if let Some(rest) = trimmed.strip_prefix("alias ") {
            // `alias name='value'` (sh) and `alias name = value` (Nushell).
            match rest.split_once('=') {
                Some((_, value)) => value.trim().trim_matches(['\'', '"']).to_string(),
                None => continue,
            }
        } else if trimmed.starts_with("function ")
            || trimmed.starts_with("def ")
            || trimmed.contains("() {")
            || trimmed.contains("(){")
        {
            line.to_string()
        } else {
            continue;
        };
        for simple in shell::simples(&body) {
            let (at, _) = shell::command_at(&simple.words);
            if simple.words.get(at).map(String::as_str) != Some("ws") {
                continue;
            }
            let rest = &simple.words[at + 1..];
            let args: Vec<String> = rest
                .iter()
                .filter(|word| !is_placeholder(word))
                .cloned()
                .collect();
            if args.is_empty() {
                continue; // `ws "$@"`: nothing written here to check
            }
            out.push(Invocation {
                path: format!("{path}:{}", n + 1),
                call: Call {
                    args,
                    python: true, // through the shell's `ws` function, whatever that runs
                    exec: false,
                    open_ended: rest.iter().any(|word| is_placeholder(word)),
                    by_path: false,
                },
            });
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

/// A plain `exit` (or `return`) that always happens when it is reached.
fn leaves(simple: &Simple) -> bool {
    matches!(
        simple.words.first().map(String::as_str),
        Some("exit" | "return")
    ) && !matches!(simple.before, Some("&&" | "||"))
        && !simple.condition
}

/// The index of the command in `simples` that runs `ws baseline <action>` and is certain to
/// be reached: at the top level of the text (not in a block, a function or a substitution),
/// with no unconditional `exit` before it.
fn live_call(simples: &[Simple], action: &str) -> Option<usize> {
    for (at, simple) in simples.iter().enumerate() {
        if simple.depth > 0 || simple.substituted {
            continue;
        }
        if leaves(simple) {
            return None;
        }
        if ws_call(simple).is_some_and(|call| is_baseline(&call, action)) {
            return Some(at);
        }
    }
    None
}

fn has_run(words: &[String], run: &[&str]) -> bool {
    words
        .windows(run.len())
        .any(|window| window.iter().zip(run).all(|(a, b)| a == b))
}

/// Why this command text cannot be seen to pass a failed `ws baseline snapshot` on as a
/// failure of its own, or `None` when it can. The shapes that count are few and plain on
/// purpose; anything else is refused, since a hook that swallows the status lets an apply
/// overwrite what could not be backed up.
///
/// sh: `exec CALL`; CALL as the last command; `CALL || exit 3`; `if ! CALL; then … exit 3`;
/// or CALL, then `rc=$?` at once, then `exit 3` (or `exit "$rc"`) before any other exit.
/// cmd: CALL as the last command; or `CALL || ( … exit /b 3 … )`.
fn cannot_stop(text: &str, os: Os) -> Option<String> {
    let simples = shell::simples(text);
    let Some(at) = live_call(&simples, "snapshot") else {
        return Some(
            "does not run `ws baseline snapshot` where it is certain to be reached (at the top \
             level, before any exit)"
                .to_string(),
        );
    };
    let call = &simples[at];
    let later = &simples[at + 1..];
    let passes = match os {
        Os::Windows => match call.after {
            None => later.is_empty(),
            Some("||") => later
                .iter()
                .any(|simple| has_run(&simple.words, &["exit", "/b", "3"])),
            _ => false,
        },
        Os::Linux => {
            let exit_3 = |simple: &Simple| simple.words == ["exit", "3"];
            let exec = ws_call(call).is_some_and(|call| call.exec);
            if exec {
                true
            } else if call.condition {
                // `if ! CALL; then`: an `exit 3` inside the block that follows.
                later
                    .iter()
                    .take_while(|simple| simple.depth > 0)
                    .any(exit_3)
            } else {
                match call.after {
                    Some("||") => later.first().is_some_and(exit_3),
                    Some(_) => false,
                    None => match later.first() {
                        None => true, // the last command: its status is the script's
                        Some(next) => {
                            // `rc=$?` straight away, then `exit 3` or `exit "$rc"` before
                            // any exit that always happens.
                            let saved = next
                                .words
                                .first()
                                .filter(|_| next.words.len() == 1)
                                .and_then(|word| word.strip_suffix("=$?"));
                            saved.is_some_and(|name| {
                                let by_name = format!("${name}");
                                for simple in &later[1..] {
                                    if exit_3(simple) || simple.words == ["exit", by_name.as_str()]
                                    {
                                        return true;
                                    }
                                    if simple.depth == 0 && leaves(simple) {
                                        return false; // some other exit comes first
                                    }
                                }
                                false
                            })
                        }
                    },
                }
            }
        }
    };
    (!passes).then(|| {
        "runs `ws baseline snapshot` but not in a form that passes its failure on (see \
         check-repo's hook shapes: `CALL || exit 3`, `exec CALL`, `rc=$?` then `exit 3`, or on \
         Windows `CALL || ( … exit /b 3 )`)"
            .to_string()
    })
}

/// Whether command text reaches `ws baseline record`: a call certain to be reached, or a
/// task it runs with `mise run` (or depends on) that does, followed as far as it leads.
fn reaches_record(tree: &Tree, text: &str, os: Os, depth: usize) -> bool {
    let simples = shell::simples(text);
    if live_call(&simples, "record").is_some() {
        return true;
    }
    if depth == 0 {
        return false;
    }
    for simple in simples
        .iter()
        .filter(|simple| simple.depth == 0 && !simple.substituted)
    {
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

/// Why the pre-apply hook line cannot be seen to stop an apply when the backup fails.
fn pre_hook_problem(tree: &Tree, line: &str, os: Os) -> Option<String> {
    let simples = shell::simples(line);
    // Its status is the last command's: that is the one that must run the snapshot, with
    // nothing after it and nothing that makes it run only when another failed.
    let Some(last) = simples.last() else {
        return Some("is empty".to_string());
    };
    if last.after.is_some()
        || matches!(last.before, Some("||" | "|"))
        || last.depth > 0
        || last.substituted
    {
        return Some(NOT_LAST.to_string());
    }
    if ws_call(last).is_some_and(|call| is_baseline(&call, "snapshot")) {
        return None; // run directly, as the hook's last command: its status is the hook's
    }
    const NOT_LAST: &str = "does not end with the command that runs the snapshot, so its failure would not be the \
                            hook's (nothing may follow it: no `|| true`, no `; …`)";
    let Some(tasks) = mise_run(last) else {
        // Something else is last. If an earlier command was the one, say that.
        let earlier = simples[..simples.len() - 1]
            .iter()
            .any(|simple| mise_run(simple).is_some() || ws_call(simple).is_some());
        return Some(if earlier {
            NOT_LAST.to_string()
        } else {
            "does not lead to `ws baseline snapshot`".to_string()
        });
    };
    let mut problems = Vec::new();
    for (name, extra) in &tasks {
        let Some(task) = tree.task(name, os) else {
            continue;
        };
        if live_call(&shell::simples(&task.text), "snapshot").is_none()
            && !calls_in(&task.text)
                .iter()
                .any(|(_, call)| is_baseline(call, "snapshot"))
        {
            continue; // another task in the same `mise run`
        }
        if !extra.is_empty() {
            return Some(format!(
                "gives the task `{name}` arguments ({}), which it does not take",
                extra.join(" ")
            ));
        }
        if !task_runs(tree, &task) {
            return Some(format!(
                "runs {}, which is not executable: mise skips it without a word",
                task.path
            ));
        }
        // A task that passes the failure on settles it: the `?` leaves with "no problem".
        let problem = cannot_stop(&task.text, os)?;
        problems.push(format!("{}: {problem}", task.path));
    }
    Some(
        problems
            .into_iter()
            .next()
            .unwrap_or_else(|| "does not lead to `ws baseline snapshot`".to_string()),
    )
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
    fn a_wrapper_is_an_alias_or_a_one_line_definition() {
        assert_eq!(
            wrappers("alias wse='ws edit'\nalias wsu=\"ws update\""),
            [list(&["edit"]), list(&["update"])]
        );
        assert_eq!(wrappers("alias wse = ws edit"), [list(&["edit"])]);
        assert_eq!(wrappers("wsa() { ws apply \"$@\"; }"), [list(&["apply"])]);
        assert_eq!(
            wrappers("def --wrapped wse [...args: string@ws-targets] { ws edit ...$args }"),
            [list(&["edit"])]
        );
        assert_eq!(
            wrappers("function wsa { ws apply @args }"),
            [list(&["apply"])]
        );
        assert_eq!(wrappers("def wsh [] { ws help }"), [list(&["help"])]);
        // The palette with search words, prose, comments and run-time arguments are not.
        assert_eq!(
            wrappers(
                "# ws then something\necho \"run ws reconcile in a terminal\"\nwsx() { ws \"$@\"; }\n    ws tmux\necho hi; ws palette search words\nprint ws templates"
            ),
            Vec::<Vec<String>>::new()
        );
    }

    #[test]
    fn only_a_plain_shape_is_taken_to_pass_the_snapshots_failure_on() {
        let call = "\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot";
        let native = "\"$HOME/.local/bin/ws\" baseline snapshot";
        for ok in [
            format!(
                "py=$(command -v python3) || {{\n  echo none >&2\n  exit 0\n}}\n{call}\nrc=$?\n[ \"$rc\" -eq 3 ] && exit 3\nexit 0\n"
            ),
            format!("{native} || exit 3\n"),
            format!("exec {native}\n"),
            format!("{native}\n"),
            format!("if ! {native}; then\n  echo stopping >&2\n  exit 3\nfi\nexit 0\n"),
            format!(
                "WS_REPO=\"$root\" {native}\nstatus=$?\nif [ \"$status\" -ne 0 ]; then exit 3; fi\n"
            ),
            format!("{native}\nrc=$?\nexit \"$rc\"\n"),
        ] {
            assert_eq!(cannot_stop(&ok, Os::Linux), None, "{ok}");
        }
        for swallowed in [
            format!("{call} || true\n[ \"$rc\" -eq 3 ] && exit 3\n"),
            format!("{call}\nexit 0\n"),
            format!("exit 0\n{call}\n"),
            format!("if false; then\n  {call}\nfi\n"),
            format!("echo {call}\n"),
            format!("cat <<EOF\n{call}\nEOF\n"),
            format!("exit 0 # {call}\n"),
            format!("{call} || :\n"),
            format!("{call}; true\n"),
            format!("{call} &\n"),
            format!("{call}\necho done\nrc=$?\n[ \"$rc\" -eq 3 ] && exit 3\n"),
            format!("{call}\nrc=$?\nexit 0\n[ \"$rc\" -eq 3 ] && exit 3\n"),
            format!("snap() {{ {call}; }}\n"),
            format!("x=$({call})\n"),
            "\"$ws\" baseline snapshot || exit 3\n".to_string(),
            format!("{} baseline status || exit 3\n", "\"$HOME/.local/bin/ws\""),
        ] {
            assert!(cannot_stop(&swallowed, Os::Linux).is_some(), "{swallowed}");
        }
        let win = "python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot";
        assert_eq!(
            cannot_stop(
                &format!("{win} || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0"),
                Os::Windows
            ),
            None
        );
        assert_eq!(cannot_stop(win, Os::Windows), None);
        assert_eq!(
            cannot_stop("ws.cmd baseline snapshot || exit /b 3", Os::Windows),
            None
        );
        for swallowed in [
            format!("{win} & exit /b 0"),
            format!("{win} || exit /b 0"),
            "exit /b 0".to_string(),
            format!("echo {win}"),
        ] {
            assert!(
                cannot_stop(&swallowed, Os::Windows).is_some(),
                "{swallowed}"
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
