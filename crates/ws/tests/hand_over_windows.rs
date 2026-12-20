//! Handing a command to another program on Windows, where there is no exec: this program
//! starts it and waits (`core::process::hand_over`, and its `waiting`). Three things must
//! hold while it waits, and none of them is visible in a test that only looks at the exit
//! status of a command that ends by itself:
//!
//! - **Ctrl-C and Ctrl-Break are the child's to answer.** The console sends them to every
//!   process attached to it. If this program died of one, the shell would be back at its
//!   prompt while the child was still handling it, still printing, still reading the
//!   keyboard. So this program lets them pass, waits, and leaves with the child's status.
//! - **The child does not outlive this program.** If `ws.exe` is killed, the program it
//!   started goes with it instead of being left running with nobody waiting for it.
//! - **What the child left running on purpose stays.** A command that opens a terminal tab or
//!   starts a service ends, and what it started must not be taken down when `ws.exe` exits.
//!
//! The child is mise, which `ws status` hands itself to (`commands::delegated`): the world's
//! `wsfake` stand-in, told what to do by its files (`.on-break`, `.hold`, `.spawn`). Until
//! 0.2.0 these tests' child was a Python that `ws` forwarded a command to; the supervision
//! was written for that, but the need is not Python's (phase 2 plan, stage 2.8's note), and
//! the guarantees are held here with a native command's child.
//!
//! What is sent here is Ctrl-Break, to a process group of the test's making: Ctrl-C cannot be
//! sent to one group (the console delivers it to every process attached, the test and cargo
//! included, and a new group has it switched off). This program answers both the same way,
//! in one line; Ctrl-C itself is for a person at a real console to press.
//!
//! No process is ended here by its id: `ws.exe` is the test's own child, killed through its
//! handle, and a stand-in left running is released through its `work/stop` file (and ends
//! by itself at its own limit in any case).
//!
//! Windows only.

#![cfg(windows)]

#[path = "support/worlds.rs"]
mod worlds;

use std::os::windows::process::CommandExt;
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

/// A world closed off from the machine (`support/worlds.rs`) whose mise is set up by `setup`.
struct Scratch {
    world: World,
}

impl Scratch {
    fn new(name: &str, setup: &dyn Fn(&World)) -> Scratch {
        let world = World::build(name, "rust", &|world| {
            world.write("only-world-path", "");
            setup(world);
        });
        Scratch { world }
    }

    /// `ws status`, which hands itself to mise, in a process group of its own.
    fn status(&self) -> Child {
        let mut command = self.world.command("zsh", &["status"]);
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        self.world.refuse_unless_isolated(&command);
        command.spawn().unwrap()
    }

    /// Wait for a stand-in to write `work/<name>`, and give what it wrote.
    fn wait_for(&self, name: &str) -> String {
        let started = Instant::now();
        loop {
            if let Ok(text) = std::fs::read_to_string(self.world.root.join("work").join(name))
                && !text.is_empty()
            {
                return text;
            }
            assert!(
                started.elapsed() < Duration::from_secs(120),
                "the stand-in never wrote {name}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Release every stand-in that holds (`.hold`): they end by themselves.
    fn release(&self) {
        std::fs::write(self.world.root.join("work").join("stop"), "").unwrap();
    }

    /// What a holding stand-in said when it ended, once it has (`None` after `limit`).
    fn ended(&self, name: &str, limit: Duration) -> Option<String> {
        let started = Instant::now();
        let file = self.world.root.join("fake").join(format!("{name}.ended"));
        loop {
            if let Ok(text) = std::fs::read_to_string(&file)
                && !text.is_empty()
            {
                return Some(text);
            }
            if started.elapsed() >= limit {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// No Python was started for any of it (`WS_PYTHON` names a stand-in that records it).
    fn no_python_started(&self) {
        assert!(
            !self
                .world
                .root
                .join("fake")
                .join("python-trap.calls")
                .exists(),
            "a Python was started"
        );
    }
}

/// Whether a process with this id is running: asked of the system, never signalled.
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
    // A test run may have no console at all; the event needs one. (Fails harmlessly when
    // there is one already.)
    unsafe { AllocConsole() };
    let scratch = Scratch::new("interrupt", &|world| {
        world.write("fake/mise.on-break", "7\n");
        world.write("fake/mise.hold", "60\n");
        // Never interrupted, it would end 9.
        world.write("fake/mise.exit", "9\n");
    });
    let mut ws = scratch.status();
    let child = scratch.wait_for("mise.ready");
    assert_ne!(
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, ws.id()) },
        0,
        "the event could not be sent: {}",
        std::io::Error::last_os_error()
    );
    let status = ws.wait().unwrap();
    // At the moment ws.exe is gone, the child has already finished what it was doing.
    let cleaned = scratch.world.root.join("work").join("cleaned").is_file();
    if !cleaned {
        scratch.release();
    }
    assert!(
        cleaned,
        "ws.exe left (status {status:?}) before the child had answered the interrupt"
    );
    assert_eq!(status.code(), Some(7), "not the child's own status");
    assert!(gone_within(child.trim(), Duration::from_secs(10)));
    // It ended by its own answer, not by being released.
    assert_eq!(scratch.ended("mise", Duration::ZERO), None);
    scratch.no_python_started();
}

/// `ws.exe` killed outright: the program it started does not stay behind.
#[test]
fn a_child_does_not_outlive_a_killed_ws() {
    let scratch = Scratch::new("killed", &|world| world.write("fake/mise.hold", "120\n"));
    let mut ws = scratch.status();
    let child = scratch.wait_for("mise.ready");
    assert!(alive(child.trim()), "the stand-in is not running");
    ws.kill().unwrap();
    ws.wait().unwrap();
    let gone = gone_within(child.trim(), Duration::from_secs(10));
    // Released all the same: if it is still there (the failure), it ends itself.
    scratch.release();
    assert!(gone, "the child was left running after ws.exe was killed");
    // Ended with ws.exe: never released, never at its own limit.
    assert_eq!(scratch.ended("mise", Duration::from_secs(2)), None);
    scratch.no_python_started();
}

/// A command that starts something meant to stay (a terminal tab, a service) and ends: what
/// it started is still there after `ws.exe` has exited normally, and goes on until it is
/// released.
#[test]
fn what_a_finished_command_left_running_stays() {
    let scratch = Scratch::new("left-running", &|world| {
        let keeper = world.stand_in("keeper");
        world.write("fake/keeper.hold", "60\n");
        world.write("fake/mise.spawn", &format!("{}\n", keeper.display()));
    });
    let mut ws = scratch.status();
    let status = ws.wait().unwrap();
    assert_eq!(status.code(), Some(0));
    let kept = scratch.wait_for("keeper.ready");
    std::thread::sleep(Duration::from_secs(1));
    let still = alive(kept.trim());
    // Still holding a second after ws.exe ended: it has not ended at all.
    let ended_early = scratch.ended("keeper", Duration::ZERO);
    scratch.release();
    let ended = scratch.ended("keeper", Duration::from_secs(30));
    assert!(still, "what the command started was taken down with ws.exe");
    assert_eq!(ended_early, None, "it ended before it was released");
    assert_eq!(
        ended.as_deref(),
        Some("released"),
        "what the command started did not run until it was released"
    );
    assert!(
        scratch
            .world
            .root
            .join("fake")
            .join("keeper.calls")
            .is_file(),
        "the stand-in for what was left running never started"
    );
    scratch.no_python_started();
}
