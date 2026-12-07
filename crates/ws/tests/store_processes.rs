//! The baseline store and backup sets, used by several processes at once.
//!
//! A hook, `ws apply` and `ws reconcile` can all be running on one host: each is its own
//! process, and they share one state directory. These tests start the real store in separate
//! processes (`wsstore`, tests/support) on one directory: a save waits for the lock another
//! process holds, gives up keeping its changes when the wait is too long, nothing is lost
//! when many save at once, and no two processes ever share a backup set.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const WSSTORE: &str = env!("CARGO_BIN_EXE_wsstore");

/// One scratch home and state directory, used by every process of a test.
struct Shared {
    dir: PathBuf,
}

impl Shared {
    fn new(name: &str) -> Shared {
        let dir = std::env::temp_dir().join(format!("ws-procs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        Shared { dir }
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn root(&self) -> PathBuf {
        self.dir.join("state").join("dotfiles")
    }

    fn index(&self) -> PathBuf {
        self.root().join("baseline.json")
    }

    /// The store, in a process of its own.
    fn store(&self, args: &[&str]) -> Command {
        let mut command = Command::new(WSSTORE);
        command
            .arg(self.root())
            .arg(self.home())
            .args(args)
            .env("NO_COLOR", "1");
        command
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ok(mut command: Command) -> Output {
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{:?} failed: {}\n{}",
        command,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

const WAITS: Duration = Duration::from_millis(1500);

/// A process holding the store's lock until told to let go.
struct Holder {
    child: Child,
}

impl Holder {
    fn start(mut command: Command) -> Holder {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), "held", "the holder never took the lock");
        Holder { child }
    }

    fn release(mut self) {
        self.child.stdin.take().unwrap().write_all(b"\n").unwrap();
        assert!(self.child.wait().unwrap().success());
    }
}

/// A save must still be waiting after a second and a half while another process has the
/// lock (far longer than a save takes), and must go through once the lock is let go.
#[test]
fn a_lock_held_by_another_process_makes_a_save_wait() {
    let s = Shared::new("waits");
    ok(s.store(&["save", "5000", "seed", "first", "~/seed"]));
    let holder = Holder::start(s.store(&["hold"]));
    let started = Instant::now();
    let saver = s
        .store(&["save", "20000", "late", "second", "~/late"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut saver = saver;
    std::thread::sleep(WAITS);
    assert!(
        saver.try_wait().unwrap().is_none(),
        "the save went through while another process held the lock"
    );
    holder.release();
    let out = saver.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out).trim(), "saved");
    assert!(started.elapsed() >= WAITS);
    assert_eq!(stdout(&ok(s.store(&["dump"]))), "late=second\nseed=first\n");
}

/// With a short wait the save gives up, says so, leaves the index as it was and keeps its
/// change pending (`wsstore` exits 3 if "not saved" dropped it).
#[test]
fn a_lock_held_too_long_makes_a_save_give_up_keeping_its_changes() {
    let s = Shared::new("gives-up");
    ok(s.store(&["save", "5000", "seed", "first", "~/seed"]));
    let before = std::fs::read(s.index()).unwrap();
    let holder = Holder::start(s.store(&["hold"]));
    let out = ok(s.store(&["save", "300", "late", "x", "~/late"]));
    assert_eq!(stdout(&out).trim(), "not saved");
    assert!(String::from_utf8_lossy(&out.stderr).contains("baselines not saved: another ws held"));
    assert_eq!(
        std::fs::read(s.index()).unwrap(),
        before,
        "the index changed under another process's lock"
    );
    holder.release();
    assert_eq!(stdout(&ok(s.store(&["dump"]))), "seed=first\n");
}

/// Four processes, forty saves each of their own keys, at once. (Without the lock held
/// across re-read, merge and write, most of them are lost.)
#[test]
fn processes_saving_at_once_lose_nothing() {
    let s = Shared::new("writers");
    let names = ["p", "q", "r", "s"];
    let mut writers: Vec<Child> = names
        .iter()
        .map(|who| s.store(&["writer", who, "40"]).spawn().unwrap())
        .collect();
    for writer in &mut writers {
        assert!(writer.wait().unwrap().success(), "a writer failed");
    }
    let mut want: Vec<String> = Vec::new();
    for who in names {
        for i in 0..40 {
            want.push(format!("{who}-{i}={who} {i}"));
        }
    }
    want.sort();
    let dump = stdout(&ok(s.store(&["dump"])));
    let mut got: Vec<&str> = dump.lines().collect();
    got.sort();
    assert_eq!(got.len(), 160, "updates were lost");
    assert_eq!(got, want);
    // What all of that left is one whole index: valid JSON, ending in a newline.
    let index = std::fs::read_to_string(s.index()).unwrap();
    assert!(index.ends_with("}\n"), "{index}");
    let doc: serde_json::Value = serde_json::from_str(&index).unwrap();
    assert_eq!(doc["files"].as_object().unwrap().len(), 160);
}

/// Eight processes each make a backup set at the same moment: each gets a set of its own,
/// holding just its file.
#[test]
fn sets_made_at_once_never_collide() {
    let s = Shared::new("backups");
    let files: Vec<String> = (0..8)
        .map(|i| s.home().join(format!("f{i}")).display().to_string())
        .collect();
    let children: Vec<Child> = files
        .iter()
        .map(|file| {
            s.store(&["backup", "pre-apply", file, "x"])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut dirs: Vec<String> = children
        .into_iter()
        .map(|child| {
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            stdout(&out).trim().to_string()
        })
        .collect();
    dirs.sort();
    dirs.dedup();
    assert_eq!(dirs.len(), 8, "two processes shared a backup set");

    let sets = ws::dotfiles::backup::backup_sets(&s.root());
    assert_eq!(sets.len(), 8);
    assert!(
        sets.iter()
            .all(|(_, entries)| entries.len() == 1 && entries[0].why == "t")
    );
    let mut originals: Vec<&str> = sets
        .iter()
        .map(|(_, entries)| entries[0].original.as_str())
        .collect();
    originals.sort();
    let mut want: Vec<&str> = files.iter().map(String::as_str).collect();
    want.sort();
    assert_eq!(originals, want);
    for (_, entries) in &sets {
        assert_eq!(std::fs::read(&entries[0].backup).unwrap(), b"x");
    }
}
