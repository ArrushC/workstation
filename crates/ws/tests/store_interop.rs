//! The baseline store and backup sets, shared by this implementation and the Python one.
//!
//! Between the stages that switch the hooks and the shell wrappers to the binary, both
//! implementations run on one host and write one state directory. These tests put the real
//! Python `Store` (scripts/ws/wslib/baseline.py) and the real Rust one on the same directory:
//! each must read what the other wrote, write the index byte for byte as the other would,
//! and be kept out by the other's lock.
//!
//! Temporary: they go with the Python implementation (plan, task 9.2). They need a Python
//! 3.11+ (`WS_TEST_PYTHON`, else `python3`, else `python`); without one they are skipped
//! with a message, except in CI, where a skip would look like a pass and is a failure.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const WSSTORE: &str = env!("CARGO_BIN_EXE_wsstore");

fn python() -> Option<PathBuf> {
    let named = std::env::var_os("WS_TEST_PYTHON").map(PathBuf::from);
    let candidates = match named {
        Some(named) => vec![named],
        None => vec![PathBuf::from("python3"), PathBuf::from("python")],
    };
    let found = candidates.into_iter().find(|candidate| {
        Command::new(candidate)
            .args([
                "-c",
                "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)",
            ])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    if found.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python 3.11+ to run the old implementation: these tests cannot be skipped in CI"
        );
        eprintln!("skipped: no Python 3.11+ to run the old implementation (set WS_TEST_PYTHON)");
    }
    found
}

/// One scratch home and state directory, used by both implementations.
struct Shared {
    dir: PathBuf,
    python: PathBuf,
}

impl Shared {
    fn new(name: &str) -> Option<Shared> {
        let python = python()?;
        let dir = std::env::temp_dir().join(format!("ws-interop-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        Some(Shared { dir, python })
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

    /// The Rust store, in its own process.
    fn rust(&self, args: &[&str]) -> Command {
        let mut command = Command::new(WSSTORE);
        command
            .arg(self.root())
            .arg(self.home())
            .args(args)
            .env("NO_COLOR", "1");
        command
    }

    /// The Python store, in its own process: `code` runs with `baseline` and `core` imported
    /// and the same home and state directory.
    fn py(&self, code: &str, args: &[&str]) -> Command {
        let wslib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws");
        let prelude = format!(
            "import sys\nsys.path.insert(0, {:?})\nfrom pathlib import Path\nfrom wslib import baseline, core\n",
            wslib.display().to_string()
        );
        let mut command = Command::new(&self.python);
        command
            .arg("-c")
            .arg(prelude + code)
            .args(args)
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            .env("WS_STATE_DIR", self.dir.join("state"))
            .env("WS_REPO", self.home().join(".config").join("mise"))
            .env("NO_COLOR", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env_remove("XDG_STATE_HOME")
            .env_remove("WS_SELF")
            // cargo sets this for the test binary; it is nothing to do with the Python.
            .env_remove("LD_LIBRARY_PATH");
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

const PY_SAVE: &str = r#"
baseline.LOCK_TIMEOUT = float(sys.argv[1])
s = baseline.Store()
s.record(sys.argv[2], sys.argv[3].encode(), sys.argv[4], "t")
saved = s.save()
print("saved" if saved else "not saved")
sys.exit(3 if (not saved and not s.dirty) else 0)
"#;

const PY_HOLD: &str = r#"
s = baseline.Store()
with s._locked():
    print("held", flush=True)
    sys.stdin.readline()
"#;

const PY_DUMP: &str = r#"
s = baseline.Store()
assert not s.problem, s.problem
for k in sorted(s.files):
    data = s.content(k)
    print(f"{k}={data.decode('utf-8', 'replace')}" if data is not None else f"{k}!no content")
"#;

/// The index on disk is exactly what Python's own serializer writes for that document.
const PY_CANONICAL: &str = r#"
import json
raw = (core.state_dir() / "dotfiles" / "baseline.json").read_bytes()
want = (json.dumps(json.loads(raw.decode("utf-8")), indent=1) + "\n").encode()
if raw != want:
    sys.stdout.write("DIFFERS\n--- on disk\n" + raw.decode() + "--- python would write\n" + want.decode())
    sys.exit(1)
print("canonical")
"#;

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

/// `saver` must still be waiting after 400 ms while `holder` has the lock, and must save
/// once the lock is let go.
fn waits_then_saves(holder: Command, mut saver: Command) {
    let holder = Holder::start(holder);
    let started = Instant::now();
    let mut saver = saver.stdout(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        saver.try_wait().unwrap().is_none(),
        "the save went through while the other implementation held the lock"
    );
    holder.release();
    let out = saver.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(stdout(&out).trim(), "saved");
    assert!(started.elapsed() >= Duration::from_millis(400));
}

/// With a short timeout, `saver` must give up, say so, and keep its change pending (the
/// helpers exit 3 if "not saved" dropped it).
fn gives_up_keeping_changes(shared: &Shared, holder: Command, saver: Command) {
    let before = std::fs::read(shared.index()).ok();
    let holder = Holder::start(holder);
    let out = ok(saver);
    assert_eq!(stdout(&out).trim(), "not saved");
    assert!(String::from_utf8_lossy(&out.stderr).contains("baselines not saved: another ws held"));
    assert_eq!(
        std::fs::read(shared.index()).ok(),
        before,
        "the index changed under the other's lock"
    );
    holder.release();
}

// --- the lock: each implementation is kept out by the other's ---------------------------

#[test]
fn python_holds_rust_waits_then_saves() {
    let Some(s) = Shared::new("py-holds") else {
        return;
    };
    ok(s.py(PY_SAVE, &["5", "seed", "from python", "~/seed"]));
    waits_then_saves(
        s.py(PY_HOLD, &[]),
        s.rust(&["save", "20000", "rs", "from rust", "~/rs"]),
    );
    assert_eq!(
        stdout(&ok(s.rust(&["dump"]))),
        "rs=from rust\nseed=from python\n"
    );
    assert_eq!(
        stdout(&ok(s.py(PY_DUMP, &[]))),
        "rs=from rust\nseed=from python\n"
    );
}

#[test]
fn rust_holds_python_waits_then_saves() {
    let Some(s) = Shared::new("rs-holds") else {
        return;
    };
    ok(s.rust(&["save", "5000", "seed", "from rust", "~/seed"]));
    waits_then_saves(
        s.rust(&["hold"]),
        s.py(PY_SAVE, &["20", "py", "from python", "~/py"]),
    );
    assert_eq!(
        stdout(&ok(s.py(PY_DUMP, &[]))),
        "py=from python\nseed=from rust\n"
    );
    assert_eq!(
        stdout(&ok(s.rust(&["dump"]))),
        "py=from python\nseed=from rust\n"
    );
}

#[test]
fn python_holds_rust_gives_up_keeping_changes() {
    let Some(s) = Shared::new("py-holds-timeout") else {
        return;
    };
    ok(s.py(PY_SAVE, &["5", "seed", "from python", "~/seed"]));
    gives_up_keeping_changes(
        &s,
        s.py(PY_HOLD, &[]),
        s.rust(&["save", "300", "rs", "x", "~/rs"]),
    );
    assert_eq!(stdout(&ok(s.rust(&["dump"]))), "seed=from python\n");
}

#[test]
fn rust_holds_python_gives_up_keeping_changes() {
    let Some(s) = Shared::new("rs-holds-timeout") else {
        return;
    };
    ok(s.rust(&["save", "5000", "seed", "from rust", "~/seed"]));
    gives_up_keeping_changes(
        &s,
        s.rust(&["hold"]),
        s.py(PY_SAVE, &["0.3", "py", "x", "~/py"]),
    );
    assert_eq!(stdout(&ok(s.py(PY_DUMP, &[]))), "seed=from rust\n");
}

/// Two Python and two Rust processes, forty saves each of their own keys, at once.
#[test]
fn mixed_writers_lose_nothing() {
    let Some(s) = Shared::new("mixed") else {
        return;
    };
    let py_writer = r#"
who = sys.argv[1]
for i in range(40):
    s = baseline.Store()
    s.record(f"{who}-{i}", f"{who} {i}".encode(), "~/x", "t")
    assert s.save()
"#;
    let mut writers: Vec<Child> = vec![
        s.py(py_writer, &["p"]).spawn().unwrap(),
        s.rust(&["writer", "r", "40"]).spawn().unwrap(),
        s.py(py_writer, &["q"]).spawn().unwrap(),
        s.rust(&["writer", "s", "40"]).spawn().unwrap(),
    ];
    for writer in &mut writers {
        assert!(writer.wait().unwrap().success(), "a writer failed");
    }
    let mut want: Vec<String> = Vec::new();
    for who in ["p", "q", "r", "s"] {
        for i in 0..40 {
            want.push(format!("{who}-{i}={who} {i}"));
        }
    }
    want.sort();
    for dump in [
        stdout(&ok(s.rust(&["dump"]))),
        stdout(&ok(s.py(PY_DUMP, &[]))),
    ] {
        let mut got: Vec<&str> = dump.lines().collect();
        got.sort();
        assert_eq!(got.len(), 160, "updates were lost");
        assert_eq!(got, want);
    }
    assert_eq!(stdout(&ok(s.py(PY_CANONICAL, &[]))).trim(), "canonical");
}

// --- the format: each writes what the other would --------------------------------------

#[test]
fn rust_writes_the_index_as_python_would() {
    let Some(s) = Shared::new("canonical") else {
        return;
    };
    for (key, content) in [
        ("plain", "a"),
        ("caf\u{e9} \u{2713}", "b"),
        ("tab\there \"q\" \\", "c"),
        ("\u{1f600}", "d"),
        ("del\u{7f}", "e"),
    ] {
        ok(s.rust(&["save", "5000", key, content, "~/entry \u{e9}"]));
    }
    assert_eq!(stdout(&ok(s.py(PY_CANONICAL, &[]))).trim(), "canonical");
    // And Python reads every record and its content back.
    let dump = stdout(&ok(s.py(PY_DUMP, &[])));
    assert_eq!(dump.lines().count(), 5, "{dump}");
    assert!(dump.contains("caf\u{e9} \u{2713}=b\n"), "{dump}");
}

#[test]
fn rust_keeps_pythons_records_byte_for_byte() {
    let Some(s) = Shared::new("keeps") else {
        return;
    };
    // Python writes records, one with fields this implementation does not know.
    ok(s.py(
        r#"
s = baseline.Store()
s.record("zeta é", b"z", "~/z", "apply")
s.record("alpha", b"\xff\xfe\x00not utf-8\r\n", "~/a", "apply")
assert s.save()
import json
p = core.state_dir() / "dotfiles" / "baseline.json"
doc = json.loads(p.read_text())
doc["files"]["alpha"]["future"] = {"nested": [1, 2]}
p.write_text(json.dumps(doc, indent=1) + "\n")
"#,
        &[],
    ));
    let before = std::fs::read_to_string(s.index()).unwrap();
    ok(s.rust(&["save", "5000", "middle", "m", "~/m"]));
    let after = std::fs::read_to_string(s.index()).unwrap();
    assert_eq!(stdout(&ok(s.py(PY_CANONICAL, &[]))).trim(), "canonical");
    // Python's records are in the new index exactly as Python wrote them.
    for key in ["alpha", "zeta \\u00e9"] {
        let record = |text: &str| {
            let start = text.find(&format!("  \"{key}\": {{")).unwrap();
            text[start..start + text[start..].find("\n  }").unwrap()].to_string()
        };
        assert_eq!(record(&after), record(&before));
    }
    assert!(
        after.contains("\"future\": {\n    \"nested\": [\n     1,\n     2\n    ]\n   }"),
        "{after}"
    );
    // Content that is not UTF-8, with CRLF, is still what Python stored.
    ok(s.py(
        r#"
s = baseline.Store()
assert s.content("alpha") == b"\xff\xfe\x00not utf-8\r\n", s.content("alpha")
assert s.content("middle") == b"m"
"#,
        &[],
    ));
}

// --- backup sets -------------------------------------------------------------------------

#[test]
fn backup_sets_from_both_never_collide_and_both_read_them() {
    let Some(s) = Shared::new("backups") else {
        return;
    };
    let py_backup = r#"
b = baseline.Backup(sys.argv[1])
b.save(Path(sys.argv[2]), sys.argv[3].encode(), "t")
print(b.dir)
"#;
    let file = |i: usize| s.home().join(format!("f{i}")).display().to_string();
    let files: Vec<String> = (0..8).map(file).collect();
    let children: Vec<Child> = (0..8)
        .map(|i| {
            let mut command = if i % 2 == 0 {
                s.py(py_backup, &["pre-apply", &files[i], "x"])
            } else {
                s.rust(&["backup", "pre-apply", &files[i], "x"])
            };
            command.stdout(Stdio::piped()).spawn().unwrap()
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

    // Python reads all eight, whoever made them: one entry each, naming its file.
    let listed = stdout(&ok(s.py(
        r#"
for d, entries in baseline.backup_sets():
    assert len(entries) == 1, (d, entries)
    original, backup, why, mode = entries[0]
    assert Path(backup).read_bytes() == b"x" and why == "t", entries
    print(original)
"#,
        &[],
    )));
    let mut listed: Vec<&str> = listed.lines().collect();
    listed.sort();
    let mut want: Vec<&str> = files.iter().map(String::as_str).collect();
    want.sort();
    assert_eq!(listed, want);

    // And so does this implementation.
    let sets = ws::dotfiles::backup::backup_sets(&s.root());
    assert_eq!(sets.len(), 8);
    let mut originals: Vec<&str> = sets
        .iter()
        .map(|(_, entries)| entries[0].original.as_str())
        .collect();
    originals.sort();
    assert_eq!(originals, want);
    assert!(
        sets.iter()
            .all(|(_, entries)| entries.len() == 1 && entries[0].why == "t")
    );
}
