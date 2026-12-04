//! `ws check-repo <dir>`: can this binary operate that tree?
//!
//! Not "does it parse". Each contract is something this program relies on when it is the
//! one provisioning from the tree: that the tree pins it correctly, that every `ws` command
//! the tree runs is one this binary has, that what it still hands to the Python is there to
//! be handed to, that the two dotfile hooks really reach the baseline commands, that the
//! update entry exists, that the dotfile entries are of the kinds its model answers for, and
//! that it writes the state format the tree expects.
//!
//! A tree is read as it is on disk; nothing is run and nothing is written. The same checks
//! hold for a tree whose hooks and wrappers still call the Python (`ws.py`) and for one that
//! calls this binary: an invocation is recognised in either form.
//!
//! The list of contracts lives here, beside the code each one protects. A later phase that
//! ports something adds its contract in the same change.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;

use crate::cli;
use crate::dotfiles::{apply, store};

/// The lowest version a tree may pin (`scripts/ws-pin.sh`'s floor).
const FLOOR: (u64, u64, u64) = (0, 1, 0);
const TOOL: &str = "github:ArrushC/workstation";
const ASSETS: [(&str, &str); 2] = [
    (
        "linux-x64",
        "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz",
    ),
    ("windows-x64", "ws-{{version}}-x86_64-pc-windows-msvc.zip"),
];
const CONFIGS: [&str; 3] = ["config.toml", "config.linux.toml", "config.windows.toml"];
/// The shell files that define the `ws*` wrappers.
const WRAPPERS: [&str; 6] = [
    "dotfiles/zshrc.tera",
    "dotfiles/bashrc.tera",
    "dotfiles/windows/AppData/Roaming/nushell/config.nu.tera",
    "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera",
    "dotfiles/windows/Documents/WindowsPowerShell/Microsoft.PowerShell_profile.ps1",
    "dotfiles/local/bin/hcs",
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

/// One place the tree runs `ws`: the words after the command, and how it was reached.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Invocation {
    path: String,
    /// The subcommand and what follows it, placeholders (`"$@"`, `{arg}`) left out.
    words: Vec<String>,
    /// Through the Python (`ws.py`) rather than this binary.
    python: bool,
}

/// What was read of the tree, for the contracts to share.
struct Tree<'a> {
    dir: &'a Path,
    configs: Vec<(&'static str, toml::Table)>,
    findings: Vec<Finding>,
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

    /// A task's command text: `tasks/<name>` (a script), or `[tasks.<name>]`'s `run` and
    /// `run_windows` in any config.
    fn task(&self, name: &str) -> Option<String> {
        if let Some(script) = self.text(&format!("tasks/{name}")) {
            return Some(script);
        }
        self.configs.iter().find_map(|(_, table)| {
            let task = table.get("tasks")?.as_table()?.get(name)?.as_table()?;
            let parts: Vec<&str> = ["run", "run_windows"]
                .iter()
                .filter_map(|key| task.get(*key)?.as_str())
                .collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        })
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
            Ok(text) => match text.parse::<toml::Table>() {
                Ok(table) => tree.configs.push((name, table)),
                Err(error) => tree.findings.push(finding(
                    "config",
                    name,
                    format!(
                        "not TOML this binary can read: {}",
                        first_line(&error.to_string())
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

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

fn version_numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut fields = version.split('.').map(|field| field.parse::<u64>().ok());
    let triple = (fields.next()??, fields.next()??, fields.next()??);
    fields.next().is_none().then_some(triple)
}

// --- the tool entry ----------------------------------------------------------------------

/// The tree pins this program, with the version prefix and the two asset names mise needs to
/// find a release. A tree that pins nothing is accepted only while nothing in it runs the
/// binary: the transitional tree, whose hooks and wrappers all still call the Python.
fn tool_entry(tree: &mut Tree, invocations: &[Invocation]) {
    const CONTRACT: &str = "tool entry";
    let Some(config) = tree.config("config.toml") else {
        return; // already a finding
    };
    let entry = config
        .get("tools")
        .and_then(toml::Value::as_table)
        .and_then(|tools| tools.get(TOOL));
    let Some(entry) = entry else {
        if let Some(native) = invocations.iter().find(|invocation| !invocation.python) {
            tree.findings.push(finding(
                CONTRACT,
                "config.toml",
                format!(
                    "the tree runs the ws binary ({}: ws {}) but pins no \"{TOOL}\" under [tools]",
                    native.path,
                    native.words.join(" ")
                ),
            ));
        }
        return;
    };
    let mut wrong = Vec::new();
    match entry.get("version").and_then(toml::Value::as_str) {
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
    for message in wrong {
        tree.findings.push(finding(
            CONTRACT,
            "config.toml",
            format!("\"{TOOL}\": {message}"),
        ));
    }
}

// --- finding where the tree runs ws ------------------------------------------------------

/// A line of shell (sh, cmd, Nushell or PowerShell) cut into words: quotes group, and the
/// separators `;`, `|`, `&`, `(`, `)`, `{`, `}` are words of their own. Enough to find a
/// command and the words after it; nothing here is run.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let push = |word: &mut String, started: &mut bool, out: &mut Vec<String>| {
        if *started {
            out.push(std::mem::take(word));
            *started = false;
        }
    };
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => {
                word.push(c);
                started = true;
            }
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => push(&mut word, &mut started, &mut out),
            (None, ';' | '|' | '&' | '(' | ')' | '{' | '}') => {
                push(&mut word, &mut started, &mut out);
                out.push(c.to_string());
            }
            (None, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    push(&mut word, &mut started, &mut out);
    out
}

fn is_separator(word: &str) -> bool {
    matches!(word, ";" | "|" | "&" | "(" | ")" | "{" | "}")
}

/// A word that stands for arguments given at run time, not one written in the tree.
fn is_placeholder(word: &str) -> bool {
    word.starts_with(['$', '@', '%', '{']) || word.starts_with("...") || word.contains("{{")
}

fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('#') || line.starts_with("REM ") || line.starts_with("::")
}

/// What kind of `ws` a word names: the Python script, or the binary (by its name, with or
/// without a path or `.exe`/`.cmd`). An assignment (`ws="$HOME/.local/bin/ws"`) names nothing.
fn names_ws(word: &str) -> Option<bool> {
    if word.contains('=') {
        return None;
    }
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    match base {
        "ws.py" => Some(true),
        "ws" | "ws.exe" | "ws.cmd" => Some(false),
        _ => None,
    }
}

/// Every `ws` invocation in a piece of command text (a task, a hook line). Two forms are
/// recognised, and a tree must use one of them for its `ws` commands to be seen:
///
/// - the Python script named as an argument, with the subcommand after it
///   (`"$py" "$root/scripts/ws/ws.py" baseline snapshot`);
/// - the binary as the command itself, by any path (`"$HOME/.local/bin/ws" baseline record`,
///   `ws.cmd …`), at the start of a command.
///
/// A path held in a variable (`"$ws" baseline record`) is not seen, so a hook written that
/// way fails the hook-wiring contract rather than passing unread.
fn in_commands(text: &str, path: &str, out: &mut Vec<Invocation>) {
    for (n, line) in text.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        let words = words(line);
        for (at, word) in words.iter().enumerate() {
            let Some(python) = names_ws(word) else {
                continue;
            };
            // The binary only where it is the command: `mise which ws` names it, runs it not.
            if !python && at > 0 && !is_separator(&words[at - 1]) {
                continue;
            }
            let rest: Vec<String> = words[at + 1..]
                .iter()
                .take_while(|word| !is_separator(word))
                .filter(|word| !is_placeholder(word))
                .cloned()
                .collect();
            // `ws.py` named as a file (an argument to something else) with nothing after it
            // is not a command.
            if rest.is_empty() && python {
                continue;
            }
            out.push(Invocation {
                path: format!("{path}:{}", n + 1),
                words: rest,
                python,
            });
        }
    }
}

/// The `ws <subcommand>` calls a shell file makes through its `ws` function: an alias whose
/// value starts with `ws`, or a bare `ws` at the start of a command (a line, or after `{`,
/// `(`, `;`, `|`). A rc file is mostly not commands, so only these positions count, and only
/// a following word that looks like a subcommand.
fn in_wrappers(text: &str, path: &str, out: &mut Vec<Invocation>) {
    for (n, line) in text.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        let trimmed = line.trim_start();
        // `alias wse='ws edit'` (sh) and `alias wse = ws edit` (Nushell).
        let alias = trimmed
            .strip_prefix("alias ")
            .and_then(|rest| rest.split_once('='))
            .map(|(_, value)| value.trim().trim_matches(['\'', '"']).to_string());
        let scan = alias.as_deref().unwrap_or(line);
        let words = words(scan);
        for (at, word) in words.iter().enumerate() {
            let at_start = at == 0 || is_separator(&words[at - 1]);
            if word != "ws" || !at_start {
                continue;
            }
            let rest: Vec<String> = words[at + 1..]
                .iter()
                .take_while(|word| !is_separator(word))
                .filter(|word| !is_placeholder(word))
                .cloned()
                .collect();
            let looks_like_one = rest.first().is_some_and(|first| {
                first.starts_with(|c: char| c.is_ascii_lowercase())
                    && first
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            });
            if looks_like_one {
                out.push(Invocation {
                    path: format!("{path}:{}", n + 1),
                    words: rest,
                    python: true, // through the shell's `ws` function, whatever that runs
                });
            }
        }
    }
}

fn invocations(tree: &Tree) -> Vec<Invocation> {
    let mut out = Vec::new();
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
                in_commands(&text, &format!("tasks/{name}"), &mut out);
            }
        }
    }
    // Tasks and hooks declared in the configs.
    for (file, table) in &tree.configs {
        if let Some(tasks) = table.get("tasks").and_then(toml::Value::as_table) {
            for (name, task) in tasks {
                for key in ["run", "run_windows"] {
                    if let Some(text) = task.get(key).and_then(toml::Value::as_str) {
                        in_commands(text, &format!("{file} [tasks.{name}] {key}"), &mut out);
                    }
                }
            }
        }
        if let Some(hooks) = hooks_of(table) {
            for (name, hook) in hooks {
                if let Some(text) = hook.as_str() {
                    in_commands(text, &format!("{file} [bootstrap.hooks] {name}"), &mut out);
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
                out.push(Invocation {
                    path: format!("scripts/ws/actions.toml [{id}]"),
                    words: argv
                        .iter()
                        .filter_map(toml::Value::as_str)
                        .filter(|word| !is_placeholder(word))
                        .map(str::to_string)
                        .collect(),
                    python: true,
                });
            }
        }
    }
    // The shell wrappers.
    for file in WRAPPERS {
        if let Some(text) = tree.text(file) {
            in_wrappers(&text, file, &mut out);
        }
    }
    out
}

fn hooks_of(table: &toml::Table) -> Option<&toml::Table> {
    table.get("bootstrap")?.as_table()?.get("hooks")?.as_table()
}

// --- subcommands in use ------------------------------------------------------------------

/// Every `ws` command the tree runs is one this binary runs itself or hands to the Python,
/// with arguments it accepts. A word that is neither would open the palette, or be refused,
/// inside a hook.
fn subcommands_in_use(tree: &mut Tree, invocations: &[Invocation]) {
    const CONTRACT: &str = "subcommands in use";
    for invocation in invocations {
        let Some(command) = invocation.words.first() else {
            // A bare `ws` in a task or hook opens the palette, which needs a person.
            if !invocation.python {
                tree.findings.push(finding(
                    CONTRACT,
                    invocation.path.as_str(),
                    "runs ws with no subcommand, which opens the palette",
                ));
            }
            continue;
        };
        let rest = &invocation.words[1..];
        let native =
            cli::NATIVE.contains(&command.as_str()) || cli::OWN.contains(&command.as_str());
        if !native && !cli::FORWARDED.contains(&command.as_str()) {
            tree.findings.push(finding(
                CONTRACT,
                invocation.path.as_str(),
                format!("runs `ws {command}`, which this binary neither runs nor forwards"),
            ));
            continue;
        }
        let problem = match command.as_str() {
            "reconcile" => rest
                .iter()
                .find(|word| {
                    word.starts_with('-')
                        && !RECONCILE_FLAGS.contains(&word.split('=').next().unwrap_or(word))
                })
                .map(|flag| format!("`ws reconcile` has no option {flag}")),
            "baseline" => match rest.first().map(String::as_str) {
                Some("snapshot" | "record" | "status") | None => None,
                Some(other) => Some(format!("`ws baseline` has no action `{other}`")),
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
            tree.findings
                .push(finding(CONTRACT, invocation.path.as_str(), problem));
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

/// What this binary hands to the Python must be there: the script, the modules every
/// command needs, and each forwarded command in the Python's own list.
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
        if !tree.dir.join(file).is_file() {
            missing = true;
            tree.findings.push(finding(
                CONTRACT,
                file,
                format!(
                    "missing, and this binary still forwards {} command(s) to it",
                    cli::FORWARDED.len()
                ),
            ));
        }
    }
    if missing {
        return;
    }
    let source = tree.text("scripts/ws/wslib/cli.py").unwrap_or_default();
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

/// Whether command text reaches `ws baseline <action>`: directly (in either form), or
/// through a task it runs with `mise run`, followed as far as it leads.
fn reaches(tree: &Tree, text: &str, action: &str, depth: usize) -> bool {
    let mut found = Vec::new();
    in_commands(text, "", &mut found);
    if found.iter().any(|invocation| {
        invocation.words.first().map(String::as_str) == Some("baseline")
            && invocation.words.get(1).map(String::as_str) == Some(action)
    }) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    for line in text.lines().filter(|line| !is_comment(line)) {
        let words = words(line);
        for (at, word) in words.iter().enumerate() {
            if word != "run" || at == 0 || !words[at - 1].ends_with("mise") {
                continue;
            }
            // `mise run [--flags] a ::: b ::: c`
            for task in words[at + 1..]
                .iter()
                .take_while(|word| !is_separator(word))
                .filter(|word| !word.starts_with('-') && *word != ":::")
            {
                if tree
                    .task(task)
                    .is_some_and(|text| reaches(tree, &text, action, depth - 1))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Each OS's config declares both dotfile hooks, and each really leads to the baseline
/// command it is for. The pre-apply hook must also be able to stop an apply.
fn hook_wiring(tree: &mut Tree) {
    const CONTRACT: &str = "hook wiring";
    let mut found = Vec::new();
    for file in ["config.linux.toml", "config.windows.toml"] {
        let Some(table) = tree.config(file) else {
            continue;
        };
        let hooks = hooks_of(table);
        for (hook, action) in [("pre-dotfiles", "snapshot"), ("post-dotfiles", "record")] {
            let path = format!("{file} [bootstrap.hooks] {hook}");
            let Some(text) = hooks
                .and_then(|hooks| hooks.get(hook))
                .and_then(toml::Value::as_str)
            else {
                found.push(finding(CONTRACT, path, "is not declared"));
                continue;
            };
            if !reaches(tree, text, action, 3) {
                found.push(finding(
                    CONTRACT,
                    path,
                    format!("does not lead to `ws baseline {action}`"),
                ));
            } else if hook == "pre-dotfiles" && text.contains("|| true") {
                found.push(finding(
                    CONTRACT,
                    path,
                    "ends in `|| true`, so it could never stop an apply that cannot be backed up",
                ));
            }
        }
    }
    tree.findings.extend(found);
}

// --- the update entry --------------------------------------------------------------------

fn update_entry(tree: &mut Tree) {
    const CONTRACT: &str = "update entry";
    if tree.task("update").is_none() {
        tree.findings.push(finding(
            CONTRACT,
            "tasks/update",
            "the `update` task is missing: `ws update` has nothing to run on Linux",
        ));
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
            let is_edit = entry.contains_key("line")
                || entry.contains_key("block")
                || (entry.contains_key("template") && !entry.contains_key("mode"));
            if is_edit {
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
/// Read from the Python while it is there, and from this program's source in the tree.
fn state_format(tree: &mut Tree) {
    const CONTRACT: &str = "state format";
    let pins = [
        ("scripts/ws/wslib/baseline.py", "\nVERSION = "),
        (
            "crates/ws/src/dotfiles/store.rs",
            "pub const VERSION: i64 = ",
        ),
    ];
    for (file, marker) in pins {
        let Some(text) = tree.text(file) else {
            continue;
        };
        let pinned = text.find(marker).and_then(|at| {
            text[at + marker.len()..]
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<i64>()
                .ok()
        });
        match pinned {
            Some(version) if version == store::VERSION => {}
            Some(version) => tree.findings.push(finding(
                CONTRACT,
                file,
                format!(
                    "the tree's baseline index is version {version}; this binary reads and writes version {}",
                    store::VERSION
                ),
            )),
            None => tree.findings.push(finding(
                CONTRACT,
                file,
                "does not say which baseline index version it writes",
            )),
        }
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

    #[test]
    fn a_line_is_cut_into_words_and_separators() {
        assert_eq!(
            words(r#""$py" "$root/scripts/ws/ws.py" baseline snapshot || true"#),
            [
                "$py",
                "$root/scripts/ws/ws.py",
                "baseline",
                "snapshot",
                "|",
                "|",
                "true"
            ]
        );
        assert_eq!(
            words("wsa() { ws apply \"$@\"; }"),
            ["wsa", "(", ")", "{", "ws", "apply", "$@", ";", "}"]
        );
        assert_eq!(words("a 'b c' \"\" d"), ["a", "b c", "", "d"]);
    }

    fn commands(text: &str) -> Vec<(Vec<String>, bool)> {
        let mut out = Vec::new();
        in_commands(text, "t", &mut out);
        out.into_iter().map(|i| (i.words, i.python)).collect()
    }

    fn wrappers(text: &str) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        in_wrappers(text, "t", &mut out);
        out.into_iter().map(|i| i.words).collect()
    }

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn an_invocation_is_found_in_either_form() {
        assert_eq!(
            commands("\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot\nrc=$?"),
            [(list(&["baseline", "snapshot"]), true)]
        );
        assert_eq!(
            commands(
                "python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline record || exit /b 0"
            ),
            [(list(&["baseline", "record"]), true)]
        );
        assert_eq!(
            commands("\"$HOME/.local/bin/ws\" baseline snapshot; ~/.local/bin/ws activate"),
            [
                (list(&["baseline", "snapshot"]), false),
                (list(&["activate"]), false)
            ]
        );
        assert_eq!(
            commands("ws.cmd reconcile --list \"$@\""),
            [(list(&["reconcile", "--list"]), false)]
        );
        // Comments are not commands, and the script named as a file is not a call.
        assert_eq!(
            commands("# ws.py exits 3\n  # ws frobnicate\ntest -f scripts/ws/ws.py"),
            []
        );
        // Nor an assignment, nor the binary named as somebody else's argument.
        assert_eq!(
            commands("ws=\"$HOME/.local/bin/ws\"\nmise which ws\ncommand -v ws >/dev/null"),
            []
        );
    }

    #[test]
    fn a_wrapper_is_found_only_where_ws_is_the_command() {
        assert_eq!(
            wrappers("alias wse='ws edit'\nalias wsu=\"ws update\""),
            [list(&["edit"]), list(&["update"])]
        );
        assert_eq!(wrappers("wsa() { ws apply \"$@\"; }"), [list(&["apply"])]);
        assert_eq!(
            wrappers("def --wrapped wse [...args] { ws edit ...$args }"),
            [list(&["edit"])]
        );
        assert_eq!(
            wrappers("function wsa { ws apply @args }"),
            [list(&["apply"])]
        );
        assert_eq!(
            wrappers("    try { ws status --json | from json } catch { [] }"),
            [list(&["status", "--json"])]
        );
        assert_eq!(wrappers("  ws help"), [list(&["help"])]);
        // Prose, comments, and `ws` given its arguments at run time are not calls to check.
        assert_eq!(
            wrappers(
                "# ws then something\necho \"run ws reconcile in a terminal\"\nws \"$@\"\nprint ws templates"
            ),
            Vec::<Vec<String>>::new()
        );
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
