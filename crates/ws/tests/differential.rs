//! The same command, on the same inputs, through the Python CLI and through this binary:
//! same output, same exit status, same calls to mise.
//!
//! Temporary: a case lives here from the stage that ports its command until the Python
//! implementation is deleted (plan, task 9.2). Unix only, and skipped (saying so) without a
//! Python 3.11+ to run the old implementation: `WS_TEST_PYTHON`, else `python3` on PATH.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

const WS: &str = env!("CARGO_BIN_EXE_ws");
const FAKE: &str = env!("CARGO_BIN_EXE_wsfake");

fn python() -> Option<PathBuf> {
    let candidate = std::env::var_os("WS_TEST_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("python3"));
    let ok = Command::new(&candidate)
        .args([
            "-c",
            "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)",
        ])
        .status()
        .is_ok_and(|s| s.success());
    ok.then_some(candidate)
}

fn ws_py() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py")
}

#[derive(Debug, PartialEq)]
struct Observed {
    code: Option<i32>,
    stdout: String,
    mise_calls: String,
}

/// One side of a comparison: its own scratch home and its own stand-in mise.
fn observe(
    side: &str,
    case: usize,
    mise_stdout: &str,
    mise_exit: u8,
    mut command: Command,
    args: &[&str],
) -> Observed {
    let dir = std::env::temp_dir().join(format!("ws-diff-{}-{case}-{side}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // The same home path on both sides, so the recorded `mise -C <home>` lines compare equal.
    let home = std::env::temp_dir().join(format!("ws-diff-{}-{case}-home", std::process::id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::os::unix::fs::symlink(FAKE, dir.join("bin/mise")).unwrap(); // a link: see tests/cli.rs
    std::fs::write(dir.join("mise.stdout"), mise_stdout).unwrap();
    std::fs::write(dir.join("mise.exit"), mise_exit.to_string()).unwrap();
    let path = format!("{}:/usr/bin:/bin", dir.join("bin").display());
    let out = command
        .args(args)
        .env_clear()
        .env("PATH", path)
        .env("HOME", &home)
        .env("WSFAKE_DIR", &dir)
        .env("WS_REPO", dir.join("repo"))
        .env("WS_STATE_DIR", dir.join("state"))
        .env("WS_NONINTERACTIVE", "1")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let observed = Observed {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        mise_calls: std::fs::read_to_string(dir.join("mise.calls")).unwrap_or_default(),
    };
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&home);
    observed
}

#[test]
fn commands_mise_implements_behave_as_the_python_did() {
    let Some(python) = python() else {
        // In CI a skip would look exactly like a pass, so there it is a failure.
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python 3.11+ to run the old implementation: the comparison cannot be skipped in CI"
        );
        eprintln!("skipped: no Python 3.11+ to run the old implementation (set WS_TEST_PYTHON)");
        return;
    };
    let cases: &[(&[&str], &str, u8)] = &[
        (&["status"], "~/.zshrc  copy  synced\n", 0),
        (&["status", "--json"], "{\"files\": [], \"edits\": []}\n", 0),
        (&["status", "--json"], "", 3),
        (&["diff"], "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n", 1),
        (&["diff", "--", "~/a file"], "", 0),
        (&["edit", "~/.zshrc"], "", 0),
        (&["record"], "recorded 2\n", 0),
        (&["record", "--dry-run", "x y"], "", 5),
        (&["update"], "updating\n", 0),
        (&["update", "--only", "dotfiles", "--yes"], "", 7),
    ];
    for (case, (args, mise_stdout, mise_exit)) in cases.iter().enumerate() {
        let mut py = Command::new(&python);
        py.arg(ws_py());
        // The Python's own copy is what is being compared (see tests/support/host.rs).
        py.env("WS_PYTHON_COPY", "1");
        let old = observe("py", case, mise_stdout, *mise_exit, py, args);
        let new = observe("rs", case, mise_stdout, *mise_exit, Command::new(WS), args);
        assert_eq!(new, old, "ws {args:?} differs from the Python");
        assert_eq!(new.code, Some(i32::from(*mise_exit)), "ws {args:?}");
        assert!(!new.mise_calls.is_empty(), "ws {args:?} never reached mise");
    }
}
