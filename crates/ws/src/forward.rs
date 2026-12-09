//! Handing a command to the Python CLI (`scripts/ws/ws.py`) while it still owns it.
//!
//! Temporary: it goes when the last Python command is ported (phase 2). Python hands a
//! command back only if this binary named it as its own (`NATIVE_ENV`), so a command changes
//! hands at most once per process.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use crate::core::{paths, process};

/// Counts hand-offs between the two programs along one chain of processes.
pub const DEPTH_ENV: &str = "WS_DISPATCH_DEPTH";
/// A chain this deep is a bug, not a workflow (the deepest real one is three: the palette,
/// a native command it runs, and fzf's preview calling back in).
pub const MAX_DEPTH: u32 = 8;
/// Tells the Python where this program is, for the commands it hands back and for fzf's
/// preview callbacks.
pub const SELF_ENV: &str = "WS_SELF";
/// Tells the Python which commands this binary runs itself (`cli::NATIVE`, comma-separated),
/// and which routes that are not commands (`cli::ROUTES`: the palette, `_preview`, usage).
/// The Python hands back exactly those and nothing else, so what it hands back is always
/// something this binary really has, whatever versions the binary and the checkout are: an
/// older binary beside a newer checkout cannot be sent a command it would only forward again.
pub const NATIVE_ENV: &str = "WS_NATIVE";
/// What the two programs say to each other. None of it is for anything else they start.
pub const HAND_OFF_ENV: &[&str] = &[SELF_ENV, NATIVE_ENV, DEPTH_ENV];

pub fn to_python(args: &[OsString]) -> ExitCode {
    let depth = std::env::var(DEPTH_ENV)
        .ok()
        .and_then(|d| d.parse::<u32>().ok())
        .unwrap_or(0);
    if depth >= MAX_DEPTH {
        eprintln!(
            "ws: refusing to hand a command over again ({depth} hand-offs already): this is a bug in ws"
        );
        return ExitCode::from(70);
    }
    let script = match script() {
        Ok(script) => script,
        Err(error) => {
            eprintln!("ws: {error:#}");
            return ExitCode::from(2);
        }
    };
    if !script.is_file() {
        eprintln!(
            "ws: {} is missing, so this command cannot run yet: run mise -C ~ run update",
            script.display()
        );
        return ExitCode::from(process::NOT_FOUND);
    }
    let Some(python) = python() else {
        eprintln!(
            "ws: this command still needs mise's Python, which isn't installed: run mise -C ~ run update"
        );
        return ExitCode::from(process::NOT_FOUND);
    };

    let mut command = Command::new(&python);
    command
        .arg(&script)
        .args(args)
        .env(DEPTH_ENV, (depth + 1).to_string())
        .env(
            NATIVE_ENV,
            [crate::cli::NATIVE, crate::cli::ROUTES].concat().join(","),
        );
    if let Ok(me) = std::env::current_exe() {
        command.env(SELF_ENV, me);
    }
    process::hand_over(command, &python)
}

/// `ws.py`: in the checkout, unless a test or a development run names another.
pub(crate) fn script() -> anyhow::Result<PathBuf> {
    if let Some(script) = std::env::var_os("WS_FORWARD_SCRIPT").filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(script));
    }
    Ok(paths::repo()?.join("scripts").join("ws").join("ws.py"))
}

/// The interpreter the shell wrappers use today: mise's Python for the home directory,
/// else whatever `python3` (`python` on Windows) is on PATH. `WS_PYTHON` names one outright.
fn python() -> Option<PathBuf> {
    if let Some(python) = std::env::var_os("WS_PYTHON").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(python));
    }
    let name = if cfg!(windows) { "python" } else { "python3" };
    if let Ok(argv) = process::mise_argv(["which", name])
        && let Some(path) = process::output_line(&argv)
    {
        return Some(PathBuf::from(path));
    }
    process::which(name)
}
