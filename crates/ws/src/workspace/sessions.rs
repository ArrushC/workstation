//! What holds workspaces on this host, and which of them are live. Read-only: herdr-core
//! and zellij are asked what they have (`hc ls --json`, `zellij list-sessions`), and
//! nothing is created, attached or changed.

use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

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
