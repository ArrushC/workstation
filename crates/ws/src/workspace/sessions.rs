//! What holds workspaces on this host, and which of them are live. Read-only: herdr-core
//! and zellij are asked what they have (`hc ls --json`, `zellij list-sessions`), and
//! nothing is created, attached or changed.

use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use super::json::{self, Json};
use super::{discover, identity};
use crate::core::process;
use crate::palette::catalog::{python_text, run_within, truthy};

/// How long `hc` and `zellij` are waited for.
const LIMIT: Duration = Duration::from_secs(5);

fn limit() -> Duration {
    // Debug builds only (the tests' builds): a shorter limit, so that a stand-in that does
    // not answer can be outwaited in a test. A released binary always waits the 5 seconds.
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("WS_DEBUG_MUX_LIMIT_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
    {
        return Duration::from_millis(ms);
    }
    LIMIT
}

/// What holds a workspace here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mux {
    /// herdr-core: a kept shell.
    Hc,
    /// zellij: a session with a layout.
    Zellij,
    /// Nothing: `ws open` changes directory.
    None,
}

/// What holds workspaces here. `WS_MUX`, then the preferences' `mux`, name one, and one
/// that is named and not installed is none. Otherwise herdr-core where it is installed,
/// else zellij. Never anything on Windows. With no preferences given they are read here
/// (and a file that cannot be read is said again: the Python reads it at each of these
/// places too, and its lines on standard error are kept as they were).
pub fn mux(prefs: Option<&toml::Table>) -> Mux {
    if cfg!(windows) {
        return Mux::None;
    }
    let have_hc = process::which("hc").is_some();
    let have_zellij = process::which("zellij").is_some();
    let named = match std::env::var("WS_MUX") {
        Ok(named) if !named.is_empty() => named,
        // (A value that is not Unicode names neither.)
        Err(std::env::VarError::NotUnicode(_)) => "?".to_string(),
        _ => {
            let read;
            let prefs = match prefs {
                Some(prefs) => prefs,
                None => {
                    read = discover::load_prefs();
                    &read
                }
            };
            match prefs.get("mux") {
                Some(toml::Value::String(text)) => text.clone(),
                // Anything else that Python counts as something is not one of the two
                // names, whatever text it makes; what it counts as nothing is no name.
                Some(toml::Value::Boolean(false)) | None => String::new(),
                Some(toml::Value::Integer(0)) => String::new(),
                Some(toml::Value::Float(f)) if *f == 0.0 => String::new(),
                Some(toml::Value::Array(a)) if a.is_empty() => String::new(),
                Some(toml::Value::Table(t)) if t.is_empty() => String::new(),
                Some(_) => "?".to_string(),
            }
        }
    };
    match named.as_str() {
        "hc" if have_hc => Mux::Hc,
        "zellij" if have_zellij => Mux::Zellij,
        "hc" | "zellij" => Mux::None,
        _ if have_hc => Mux::Hc,
        _ if have_zellij => Mux::Zellij,
        _ => Mux::None,
    }
}

/// The live workspaces for a listing that must not take a failed question for "none"
/// (`ws resume`, the owner's decision L9): name to `running`, `exited` or `current`, read
/// as leniently as `sessions` reads them (an entry that is not a named terminal, or a line
/// that is not a session, is passed over), or why the tool's answer says nothing: it is
/// not there to ask while it is what holds workspaces here, it failed (zellij's own "no
/// sessions" is an answer: none), did not answer in five seconds, or printed something that
/// is not its listing. Read-only.
pub fn listing(mux: Mux) -> Result<BTreeMap<String, &'static str>, String> {
    let mut live = BTreeMap::new();
    let failed = |tool: &str, code: i32, out: &str, err: &str| {
        if code == 124 {
            return format!("`{tool}` did not answer in {} s", limit().as_secs_f64());
        }
        let said = err
            .lines()
            .chain(out.lines())
            .find(|line| !line.trim().is_empty());
        match said {
            Some(said) => format!("`{tool}` failed (exit {code}: {})", said.trim()),
            None => format!("`{tool}` failed (exit {code})"),
        }
    };
    match mux {
        Mux::None => {}
        Mux::Hc => {
            let mut command = Command::new("hc");
            command.args(["ls", "--json"]);
            let ran = run_within(command, "hc", limit());
            if ran.code != 0 {
                return Err(failed("hc ls --json", ran.code, &ran.out, &ran.err));
            }
            let terminals = match serde_json::from_str::<Value>(&ran.out) {
                Ok(Value::Object(mut doc)) => match doc.remove("terminals") {
                    Some(Value::Array(terminals)) => terminals,
                    _ => {
                        return Err(
                            "`hc ls --json` answered without its list of terminals".to_string()
                        );
                    }
                },
                _ => {
                    return Err(
                        "`hc ls --json` answered with something that is not its JSON".to_string(),
                    );
                }
            };
            let here = std::env::var("HC_TERMINAL_ID").unwrap_or_default();
            for terminal in &terminals {
                let Value::Object(terminal) = terminal else {
                    continue;
                };
                if !truthy(terminal.get("name")) {
                    continue;
                }
                let name = terminal.get("name").map(python_text).unwrap_or_default();
                let current = !here.is_empty()
                    && terminal.get("address").and_then(Value::as_str) == Some(here.as_str());
                live.insert(name, if current { "current" } else { "running" });
            }
        }
        Mux::Zellij => {
            let mut command = Command::new("zellij");
            command.args(["list-sessions", "--no-formatting"]);
            let ran = run_within(command, "zellij", limit());
            if ran.code == 1 && ran.err.contains("No active zellij sessions found") {
                return Ok(live);
            }
            if ran.code != 0 {
                return Err(failed("zellij list-sessions", ran.code, &ran.out, &ran.err));
            }
            for line in crate::palette::catalog::splitlines(&ran.out) {
                let Some(name) = line
                    .split(crate::palette::wrap::is_python_space)
                    .find(|word| !word.is_empty())
                else {
                    continue;
                };
                let state = if line.contains("EXITED") {
                    "exited"
                } else if line.contains("(current)") {
                    "current"
                } else {
                    "running"
                };
                live.insert(name.to_string(), state);
            }
        }
    }
    Ok(live)
}

/// The live workspaces, name to `running`, `exited` or `current`: zellij's sessions, or
/// herdr-core's named terminals (never `exited`: a finished one is gone). A tool that is
/// not there, fails, takes longer than five seconds or prints something else gives none.
pub fn sessions() -> BTreeMap<String, &'static str> {
    let mut live = BTreeMap::new();
    match mux(None) {
        Mux::Hc => {
            let mut command = Command::new("hc");
            command.args(["ls", "--json"]);
            let ran = run_within(command, "hc", limit());
            if ran.code != 0 {
                return live;
            }
            let Ok(Value::Object(doc)) = serde_json::from_str::<Value>(&ran.out) else {
                return live;
            };
            let Some(Value::Array(terminals)) = doc.get("terminals") else {
                return live;
            };
            let here = std::env::var("HC_TERMINAL_ID").unwrap_or_default();
            for terminal in terminals {
                let Value::Object(terminal) = terminal else {
                    continue;
                };
                if !truthy(terminal.get("name")) {
                    continue;
                }
                let name = terminal.get("name").map(python_text).unwrap_or_default();
                let current = !here.is_empty()
                    && terminal.get("address").and_then(Value::as_str) == Some(here.as_str());
                live.insert(name, if current { "current" } else { "running" });
            }
        }
        Mux::Zellij => {
            let mut command = Command::new("zellij");
            command.args(["list-sessions", "--no-formatting"]);
            // Whatever it exits with: what it printed is what is read.
            let ran = run_within(command, "zellij", limit());
            for line in crate::palette::catalog::splitlines(&ran.out) {
                let Some(name) = line
                    .split(crate::palette::wrap::is_python_space)
                    .find(|word| !word.is_empty())
                else {
                    continue;
                };
                let state = if line.contains("EXITED") {
                    "exited"
                } else if line.contains("(current)") {
                    "current"
                } else {
                    "running"
                };
                live.insert(name.to_string(), state);
            }
        }
        Mux::None => {}
    }
    live
}

/// A workspace's state among the live ones: under its own name, or under the name
/// herdr-core lists it by; nothing when it is not live.
pub fn state_of(live: &BTreeMap<String, &'static str>, session: &str) -> &'static str {
    live.get(session)
        .or_else(|| live.get(&identity::hc_name(session)))
        .copied()
        .unwrap_or("")
}

/// A state as a person reads it.
pub fn state_words(state: &str) -> &'static str {
    match state {
        "running" => "running: attach",
        "current" => "this session",
        "exited" => "exited: resurrect its layout",
        _ => "none yet: create",
    }
}

// --- for an open that acts (stage 2.4b) ---------------------------------------------------

/// What is live, for a decision. Listing and previews show a tool that did not answer as
/// "nothing live"; an open that would create or attach must not take it so: a question
/// that failed, was not answered in time or was answered with something else is
/// `Unknown`, and unknown is never permission to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    /// Every live session: its name to its state (`running`, `exited`, `current`) and,
    /// for herdr-core, its address.
    Known(BTreeMap<String, Session>),
    /// It could not be found out: why.
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub state: &'static str,
    /// herdr-core's address of the terminal (`t7`); empty for zellij.
    pub address: String,
}

/// Ask what holds workspaces what is live. Read-only; five seconds.
pub fn query(mux: Mux) -> Live {
    match mux {
        Mux::None => Live::Known(BTreeMap::new()),
        Mux::Hc => {
            let mut command = Command::new("hc");
            command.args(["ls", "--json"]);
            let ran = run_within(command, "hc", limit());
            let here = std::env::var("HC_TERMINAL_ID").unwrap_or_default();
            herdr_core_answer(ran.code, &ran.out, &ran.err, &here)
        }
        Mux::Zellij => {
            let mut command = Command::new("zellij");
            command.args(["list-sessions", "--no-formatting"]);
            let ran = run_within(command, "zellij", limit());
            zellij_answer(ran.code, &ran.out, &ran.err)
        }
    }
}

/// What `zellij list-sessions --no-formatting` said, read strictly. From zellij's own
/// source (0.43.1, `zellij-utils/src/sessions.rs`): with sessions it prints a line each,
/// `<name> [Created <time> ago]` and then `(current)` or `(EXITED - attach to
/// resurrect)` where they apply, and exits 0; with none it says `No active zellij
/// sessions found.` on standard error and exits 1; an error is `Error occurred: …` and
/// exit 1. So an exit of 1 is "no sessions" only with that sentence, and anything else
/// that is not the first form is not known. (zellij is installed on no host: this is
/// held by stand-ins and by its source, not by having run it.)
pub fn zellij_answer(code: i32, out: &str, err: &str) -> Live {
    let unknown = |why: String| {
        Live::Unknown(format!(
            "`zellij list-sessions` {why}, so which zellij sessions there are is not known"
        ))
    };
    if code == 124 {
        return unknown("did not answer in time".to_string());
    }
    if code != 0 {
        if code == 1 && err.contains("No active zellij sessions found") {
            return Live::Known(BTreeMap::new());
        }
        let said = err
            .lines()
            .chain(out.lines())
            .find(|line| !line.trim().is_empty());
        return unknown(match said {
            Some(said) => format!("failed (exit {code}: {})", said.trim()),
            None => format!("failed (exit {code})"),
        });
    }
    let mut live = BTreeMap::new();
    for line in crate::palette::catalog::splitlines(out) {
        let mut words = line
            .split(crate::palette::wrap::is_python_space)
            .filter(|word| !word.is_empty());
        let Some(name) = words.next() else {
            continue;
        };
        if !line.contains("[Created ") {
            return unknown(format!("printed a line that is not a session's ({line:?})"));
        }
        // (As zellij decides it: the current one is said to be current even when dead.)
        let state = if line.contains("(current)") {
            "current"
        } else if line.contains("EXITED") {
            "exited"
        } else {
            "running"
        };
        let session = Session {
            state,
            address: String::new(),
        };
        if live.insert(name.to_string(), session).is_some() {
            return unknown(format!("listed two sessions named {name}"));
        }
    }
    Live::Known(live)
}

/// What `hc ls --json` said, read strictly: `{"terminals": [{"name": …, "address": …}]}`.
/// `here` is the terminal this is run from (`HC_TERMINAL_ID`), empty outside one.
pub fn herdr_core_answer(code: i32, out: &str, err: &str, here: &str) -> Live {
    let unknown = |why: String| {
        Live::Unknown(format!(
            "`hc ls --json` {why}, so which herdr-core terminals are live is not known"
        ))
    };
    if code == 124 {
        return unknown("did not answer in time".to_string());
    }
    if code != 0 {
        let said = err
            .lines()
            .chain(out.lines())
            .find(|line| !line.trim().is_empty());
        return unknown(match said {
            Some(said) => format!("failed (exit {code}: {})", said.trim()),
            None => format!("failed (exit {code})"),
        });
    }
    // Read with the registry's strict reader: a member written twice (two addresses for
    // one terminal, two lists of terminals) is not something to pick one of.
    let doc = match json::read(out.trim()) {
        Ok(doc @ Json::Object(_)) => doc,
        _ => return unknown("answered with something that is not its JSON".to_string()),
    };
    let Some(Json::Array(terminals)) = doc.get("terminals") else {
        return unknown("answered without its list of terminals".to_string());
    };
    let mut live = BTreeMap::new();
    let mut addresses = std::collections::BTreeSet::new();
    for terminal in terminals {
        if !matches!(terminal, Json::Object(_)) {
            return unknown("listed something that is not a terminal".to_string());
        }
        let Some(address) = terminal.get("address").and_then(Json::as_str) else {
            return unknown("listed a terminal with no address".to_string());
        };
        // An address is one terminal's: two terminals at one is not a listing to act on.
        if !addresses.insert(address.to_string()) {
            return unknown(format!("listed two terminals at the address {address}"));
        }
        let name = match terminal.get("name") {
            // A terminal with no name is kept, under a key no name can be (a name is
            // "1-32 of a-z 0-9 - _"): its address is taken, and that matters to what a
            // newly made terminal's address may be.
            None | Some(Json::Null) => unnamed(address),
            Some(Json::String(name)) if name.is_empty() => unnamed(address),
            Some(Json::String(name)) => name.clone(),
            Some(_) => return unknown("listed a terminal whose name is not text".to_string()),
        };
        let state = if !here.is_empty() && address == here {
            "current"
        } else {
            "running"
        };
        let session = Session {
            state,
            address: address.to_string(),
        };
        if live.insert(name.clone(), session).is_some() {
            return unknown(format!("listed two live terminals named {name}"));
        }
    }
    Live::Known(live)
}

/// The key a live terminal with no name is kept under: never a name's spelling.
pub fn unnamed(address: &str) -> String {
    format!("(unnamed, at {address})")
}

/// Which shell language herdr-core's new terminals speak, as far as it can be
/// established without asking the core.
///
/// From herdr-core's own documentation (0.1.22, "Default shell"): a new terminal runs
/// the `shell` list of its `config.toml` when that is set, and otherwise the core's own
/// `$SHELL` (or `/bin/sh`). The core's environment is its own, kept from when it was
/// started; it is not this program's `$SHELL`, the login shell or anything else that can
/// be read from here. So only the setting establishes it. A line is typed into a new
/// terminal only for `Posix`; POSIX quoting is not right for Nushell, PowerShell, fish
/// or anything else, and is not applied to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shell {
    /// sh, bash, zsh, dash or ksh: `export A=b` and POSIX quoting are its own.
    Posix(String),
    /// Set, to a shell this program does not write lines for.
    Other(String),
    /// Not established: why.
    Unknown(String),
}

/// The shells whose syntax for the two lines this program types (`export NAME=value …`
/// and a command with quoted words) is the POSIX one.
pub const POSIX_SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];

/// What may follow the shell's program and leave it an ordinary shell at a prompt: a
/// login or interactive shell. Anything else (`-c …`, a script, `-s`, `-r`, an option
/// this does not know) may make it something a typed line does not reach as a command,
/// and is not guessed at.
const SHELL_ARGUMENTS: &[&str] = &["-l", "--login", "-i", "-li", "-il"];

/// The POSIX shell a program and its arguments are, if they are one of the five started
/// as an ordinary login or interactive shell; otherwise what is in the way. `login`: a
/// leading `-` on the program is a login shell's (`-zsh`), as a system shows a running
/// one; a configuration does not write it so.
pub fn posix_shell(words: &[&str], login: bool) -> Result<String, Shell> {
    let Some(program) = words.first().filter(|program| !program.is_empty()) else {
        return Err(Shell::Unknown("it names no program".to_string()));
    };
    // The file's whole name: `bash.exe`, `zsh-5.9` or `fish` are not one of the five.
    // A bare name (found on the core's PATH) or an absolute path, and nothing else: a
    // relative path, or a path of another system's, is not a program this can name. A
    // login shell's dash is on a bare word only (`-zsh`), as a system shows one.
    let name = match program.strip_prefix('/') {
        Some(_) => program.rsplit('/').next().unwrap_or_default(),
        None if program.contains(['/', '\\']) => return Err(Shell::Other(program.to_string())),
        None if login => program.strip_prefix('-').unwrap_or(program),
        None => program,
    };
    if !POSIX_SHELLS.contains(&name) {
        return Err(Shell::Other(name.to_string()));
    }
    if let Some(other) = words[1..]
        .iter()
        .find(|word| !SHELL_ARGUMENTS.contains(word))
    {
        return Err(Shell::Unknown(format!(
            "{name} is started with {other:?}, and whether a typed line then reaches it \
             as a command is not established (only {} are known to leave it an ordinary \
             shell)",
            SHELL_ARGUMENTS.join(", ")
        )));
    }
    Ok(name.to_string())
}

/// Whether `text` is a terminal's address on this core, as herdr-core's documentation
/// gives the form (0.1.22: "an address like t7 or t1b"; a terminal on another machine is
/// `machine/t7`, which this is not): `t`, a digit, then digits and lower-case letters.
/// A name can be spelled so too (names are "1-32 of a-z 0-9 - _"), which is why the form
/// alone is never taken as proof: see where it is used.
pub fn local_address(text: &str) -> bool {
    let mut rest = text.chars();
    rest.next() == Some('t')
        && rest.next().is_some_and(|c| c.is_ascii_digit())
        && rest.all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
        && text.len() <= 16
}

/// The shell herdr-core's `config.toml` sets, from its text (`None`: there is no file).
pub fn herdr_core_shell(config: Option<&str>) -> Shell {
    let Some(text) = config else {
        return Shell::Unknown(
            "herdr-core has no config.toml, so it starts its own environment's $SHELL".to_string(),
        );
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return Shell::Unknown("herdr-core's config.toml could not be read as TOML".to_string());
    };
    match table.get("shell") {
        None => Shell::Unknown(
            "herdr-core's config.toml sets no `shell`, so it starts its own environment's $SHELL"
                .to_string(),
        ),
        Some(toml::Value::Array(words)) => {
            let mut list = Vec::with_capacity(words.len());
            for word in words {
                match word {
                    toml::Value::String(word) => list.push(word.as_str()),
                    _ => {
                        return Shell::Unknown(
                            "herdr-core's `shell` holds something that is not text".to_string(),
                        );
                    }
                }
            }
            match posix_shell(&list, false) {
                Ok(name) => Shell::Posix(name),
                Err(Shell::Unknown(why)) => Shell::Unknown(format!("herdr-core's `shell`: {why}")),
                Err(other) => other,
            }
        }
        Some(_) => Shell::Unknown("herdr-core's `shell` is not a list".to_string()),
    }
}

/// herdr-core's config file on this host (Unix: `$XDG_CONFIG_HOME/herdr-core/config.toml`
/// when that is set, else `~/.config/herdr-core/config.toml`), read; nothing is asked of
/// the core.
pub fn herdr_core_shell_here() -> Shell {
    let dir = match std::env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => std::path::PathBuf::from(dir),
        None => match crate::core::paths::home() {
            Ok(home) => home.join(".config"),
            Err(error) => return Shell::Unknown(error.to_string()),
        },
    };
    let file = dir.join("herdr-core").join("config.toml");
    match std::fs::read_to_string(&file) {
        Ok(text) => herdr_core_shell(Some(&text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => herdr_core_shell(None),
        Err(error) => Shell::Unknown(format!("{} could not be read: {error}", file.display())),
    }
}
