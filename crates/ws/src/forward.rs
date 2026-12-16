//! Handing a command to the Python CLI (`scripts/ws/ws.py`) while it still owns it.
//!
//! Temporary: it goes when the last Python command is ported (phase 2). Python hands a
//! command back only if this binary named it as its own (`NATIVE_ENV`), so a command changes
//! hands at most once per process.

use std::ffi::OsString;
#[cfg(test)]
use std::path::Path;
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
    hand_to_python(args, None)
}

/// `to_python` for a command this binary runs itself, handed to the Python as a release
/// that forwarded it did (the debug build's `WS_DEBUG_FORWARD`, `cli::forwarded_for_a_test`):
/// left out of the commands the Python is told this binary runs (`NATIVE_ENV`), as it was
/// left out of that release's, so the Python runs it rather than handing it straight back.
pub fn to_python_as_forwarded(args: &[OsString]) -> ExitCode {
    let command = args.first().and_then(|first| first.to_str()).unwrap_or("");
    hand_to_python(args, Some(command))
}

/// The commands and routes this binary tells the Python it runs (`NATIVE_ENV`), less
/// `except`.
pub fn native_listed(except: Option<&str>) -> String {
    [crate::cli::NATIVE, crate::cli::ROUTES]
        .concat()
        .into_iter()
        .filter(|name| Some(*name) != except)
        .collect::<Vec<_>>()
        .join(",")
}

fn hand_to_python(args: &[OsString], except: Option<&str>) -> ExitCode {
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
        .env(NATIVE_ENV, native_listed(except));
    if let Ok(me) = std::env::current_exe() {
        command.env(SELF_ENV, me);
    }
    process::hand_over(command, &python)
}

/// `ws.py`: in the checkout, unless a test or a development run names another.
pub(crate) fn script() -> anyhow::Result<PathBuf> {
    script_from(std::env::var_os("WS_FORWARD_SCRIPT"), paths::repo)
}

/// `script`, given what `WS_FORWARD_SCRIPT` holds and how the checkout is found: a home or
/// checkout that cannot be found is an error, never a search elsewhere.
fn script_from(
    named: Option<OsString>,
    repo: impl FnOnce() -> anyhow::Result<PathBuf>,
) -> anyhow::Result<PathBuf> {
    if let Some(script) = named.filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(script));
    }
    Ok(repo()?.join("scripts").join("ws").join("ws.py"))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// No home is an error with its own words, not a lookup elsewhere. (Formerly a test of
    /// the binary with `HOME` unset; the one command still handed over, `resume`, is
    /// started by a test only from a closed world, which has a home.)
    /// What the Python is told this binary runs: every command and route, and for a command
    /// handed over as a forwarding release handed it, every one but that.
    #[test]
    fn a_command_handed_over_is_not_listed_as_this_binarys() {
        let all = [crate::cli::NATIVE, crate::cli::ROUTES].concat().join(",");
        assert_eq!(native_listed(None), all);
        let without = native_listed(Some("resume"));
        assert!(all.contains(",resume,") && !without.split(',').any(|n| n == "resume"));
        assert_eq!(without.split(',').count() + 1, all.split(',').count());
    }

    #[test]
    fn a_checkout_that_cannot_be_found_is_an_error_not_a_lookup() {
        let unset = || anyhow::bail!("HOME is not set");
        let refused = script_from(None, unset).unwrap_err();
        assert_eq!(refused.to_string(), "HOME is not set");
        assert!(
            script_from(Some(OsString::new()), unset).is_err(),
            "an empty WS_FORWARD_SCRIPT names nothing"
        );
        let named = script_from(Some(OsString::from("/x/ws.py")), || unreachable!()).unwrap();
        assert_eq!(named, PathBuf::from("/x/ws.py"));
        let found = script_from(None, || Ok(PathBuf::from("/c"))).unwrap();
        assert_eq!(
            found,
            Path::new("/c").join("scripts").join("ws").join("ws.py")
        );
    }
}
