//! Handing a command to the Python on Windows, where there is no exec: this program starts
//! it and waits. Three things must hold while it waits, and none of them is visible in a
//! test that only looks at the exit status of a command that ends by itself:
//!
//! - **Ctrl-C and Ctrl-Break are the child's to answer.** The console sends them to every
//!   process attached to it. If this program died of one, the shell would be back at its
//!   prompt while the Python was still handling it, still printing, still reading the
//!   keyboard. So this program lets them pass, waits, and leaves with the child's status.
//! - **The child does not outlive this program.** If `ws.exe` is killed, the Python it
//!   started goes with it instead of being left running with nobody waiting for it.
//! - **What the child left running on purpose stays.** A command that opens a terminal tab or
//!   starts a service ends, and what it started must not be taken down when `ws.exe` exits.
//!
//! What is sent here is Ctrl-Break, to a process group of the test's making: Ctrl-C cannot be
//! sent to one group (the console delivers it to every process attached, the test and cargo
//! included, and a new group has it switched off). This program answers both the same way,
//! in one line; Ctrl-C itself is for a person at a real console to press.
//!
//! Windows only. They need a Python (`WS_TEST_PYTHON`, or `python` on `PATH`); without one
//! they are skipped, except in CI, where that is a failure.

#![cfg(windows)]

#[path = "support/worlds.rs"]
mod worlds;

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use worlds::World;
/// A process group of its own: a console event can then be sent to it and to nothing else
/// (not to the test, not to cargo).
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CTRL_BREAK_EVENT: u32 = 1;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    fn AllocConsole() -> i32;
}

fn python() -> Option<PathBuf> {
    let named = std::env::var_os("WS_TEST_PYTHON").map(PathBuf::from);
    let found = named.or_else(|| {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join("python.exe"))
                // Not the Store's placeholder, which is a file that only opens the Store.
                .find(|candidate| {
                    candidate.is_file() && !candidate.to_string_lossy().contains("WindowsApps")
                })
        })
    });
    if found.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python: the Windows forwarder cannot go untested in CI"
        );
        eprintln!("skipped: no Python (set WS_TEST_PYTHON)");
    }
    found
}

/// A world closed off from the machine (`support/worlds.rs`): nothing is handed to the
/// Python from 0.1.19, and the forwarding kept until stage 2.7 is reached through the debug
/// build's `WS_DEBUG_FORWARD`, which hands `resume` over as 0.1.18 did; `resume` is a
/// workspace command, which a test starts only from such a world
/// (`World::refuse_unless_isolated`). `dir` is where the stand-in writes.
struct Scratch {
    world: World,
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let world = World::build(name, "rust", &|world| world.write("only-world-path", ""));
        let dir = world.root.join("box");
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { world, dir }
    }

    /// `ws resume <this directory>`, with `script` standing for `ws.py`.
    fn forward(&self, python: &Path, script: &str) -> Child {
        let path = self.dir.join("stand-in.py");
        std::fs::write(&path, script).unwrap();
        let mut command = self
            .world
            .command("zsh", &["resume", self.dir.to_str().unwrap()]);
        command
            .env("WS_PYTHON", python)
            .env("WS_FORWARD_SCRIPT", &path)
            .env("WS_DEBUG_FORWARD", "resume")
            .creation_flags(CREATE_NEW_PROCESS_GROUP);
        self.world.refuse_unless_isolated(&command);
        command.spawn().unwrap()
    }

    /// Wait for the stand-in to write `name`, and give what it wrote.
    fn wait_for(&self, name: &str) -> String {
        let started = Instant::now();
        loop {
            if let Ok(text) = std::fs::read_to_string(self.dir.join(name))
                && !text.is_empty()
            {
                return text;
            }
            // (In a closed world on a Windows runner the Python's first start was seen to
            // take half a minute, 2026-12-15: hence two minutes, not thirty seconds.)
            assert!(
                started.elapsed() < Duration::from_secs(120),
                "the stand-in never wrote {name}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn alive(pid: &str) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

fn gone_within(pid: &str, limit: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// The stand-in answers Ctrl-Break itself: it takes half a second to tidy up, says it has,
/// and exits 7. `ws.exe` must still be there when it finishes, and leave with its 7.
#[test]
fn a_console_interrupt_is_the_childs_to_answer() {
    let Some(python) = python() else { return };
    // A test run may have no console at all; the event needs one. (Fails harmlessly when
    // there is one already.)
    unsafe { AllocConsole() };
    let scratch = Scratch::new("interrupt");
    let mut ws = scratch.forward(
        &python,
        r#"
import os, pathlib, signal, sys, time
box = pathlib.Path(sys.argv[2])
def stop(*_):
    time.sleep(0.5)
    (box / "cleaned").write_text("tidied up")
    sys.exit(7)
signal.signal(signal.SIGBREAK, stop)
(box / "ready").write_text(str(os.getpid()))
# Short sleeps: Python runs a signal handler between them, not in the middle of one.
for _ in range(600):
    time.sleep(0.1)
sys.exit(9)
"#,
    );
    let child = scratch.wait_for("ready");
    assert_ne!(
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, ws.id()) },
        0,
        "the event could not be sent: {}",
        std::io::Error::last_os_error()
    );
    let status = ws.wait().unwrap();
    // At the moment ws.exe is gone, the child has already finished what it was doing.
    assert!(
        scratch.dir.join("cleaned").is_file(),
        "ws.exe left (status {status:?}) before the child had answered the interrupt"
    );
    assert_eq!(status.code(), Some(7), "not the child's own status");
    assert!(gone_within(child.trim(), Duration::from_secs(10)));
}

/// `ws.exe` killed outright: the Python it started does not stay behind.
#[test]
fn a_child_does_not_outlive_a_killed_ws() {
    let Some(python) = python() else { return };
    let scratch = Scratch::new("killed");
    let mut ws = scratch.forward(
        &python,
        r#"
import os, pathlib, sys, time
(pathlib.Path(sys.argv[2]) / "ready").write_text(str(os.getpid()))
time.sleep(120)
"#,
    );
    let child = scratch.wait_for("ready");
    assert!(alive(child.trim()), "the stand-in is not running");
    ws.kill().unwrap();
    ws.wait().unwrap();
    let gone = gone_within(child.trim(), Duration::from_secs(10));
    if !gone {
        let _ = Command::new("taskkill")
            .args(["/F", "/PID", child.trim()])
            .output();
    }
    assert!(gone, "the Python was left running after ws.exe was killed");
}

/// A command that starts something meant to stay (a terminal tab, a service) and ends: what
/// it started is still there after `ws.exe` has exited normally.
#[test]
fn what_a_finished_command_left_running_stays() {
    let Some(python) = python() else { return };
    let scratch = Scratch::new("left-running");
    let mut ws = scratch.forward(
        &python,
        r#"
import pathlib, subprocess, sys
DETACHED_PROCESS = 0x00000008
CREATE_NEW_PROCESS_GROUP = 0x00000200
kept = subprocess.Popen(
    [sys.executable, "-c", "import time; time.sleep(60)"],
    creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
)
(pathlib.Path(sys.argv[2]) / "kept").write_text(str(kept.pid))
sys.exit(0)
"#,
    );
    let status = ws.wait().unwrap();
    assert_eq!(status.code(), Some(0));
    let kept = scratch.wait_for("kept");
    std::thread::sleep(Duration::from_secs(1));
    let still = alive(kept.trim());
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", kept.trim()])
        .output();
    assert!(still, "what the command started was taken down with ws.exe");
}
