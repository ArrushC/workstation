//! `ws baseline`: the pre-apply and post-apply hooks as mise runs them, against a scratch
//! home and a stand-in mise. And the same hooks through the Python implementation, on the
//! same inputs, compared (temporary: it goes with the Python, plan task 9.2).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const WS: &str = env!("CARGO_BIN_EXE_ws");
const FAKE: &str = env!("CARGO_BIN_EXE_wsfake");

/// Put the stand-in program in `dir` under `name`. A link on Unix, never a copy: a test
/// binary runs its tests on several threads, and an executable one thread has just written
/// can be "text file busy" when it is started while another thread is starting a process.
fn stand_in(dir: &Path, name: &str) -> PathBuf {
    #[cfg(unix)]
    {
        let path = dir.join(name);
        std::os::unix::fs::symlink(FAKE, &path).unwrap();
        path
    }
    #[cfg(not(unix))]
    {
        let path = dir.join(format!("{name}.exe"));
        std::fs::copy(FAKE, &path).unwrap();
        path
    }
}

struct Host {
    dir: PathBuf,
}

impl Host {
    fn new(name: &str) -> Host {
        let dir = std::env::temp_dir().join(format!("ws-baseline-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home/.config/mise/dotfiles")).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        stand_in(&dir.join("bin"), "mise");
        let host = Host { dir };
        host.mise_says("{\"files\": [], \"edits\": []}", 0);
        host
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn repo(&self) -> PathBuf {
        self.home().join(".config/mise")
    }

    fn state(&self) -> PathBuf {
        self.dir.join("state")
    }

    fn write(&self, path: &Path, data: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    /// What `mise dot status --json` prints, and its exit status.
    fn mise_says(&self, status: &str, exit: u8) {
        std::fs::write(self.dir.join("status.json"), status).unwrap();
        std::fs::write(
            self.dir.join("mise.rules"),
            format!("dot status --json\tstatus.json\t{exit}\n"),
        )
        .unwrap();
    }

    /// Entries as (target, source under the repo, mode, state), with their config.toml.
    fn entries(&self, entries: &[(&str, &str, &str, &str)], exclude: &str) {
        let config = self.repo().join("config.toml");
        let mut toml = String::from("[dotfiles]\n");
        let mut files = Vec::new();
        for (target, source, mode, state) in entries {
            toml.push_str(&format!(
                "\"{target}\" = {{ source = \"{source}\", mode = \"{mode}\"{exclude} }}\n"
            ));
            let source = self.repo().join(source);
            files.push(serde_json::json!({
                "target": target, "source": source, "mode": mode, "state": state,
                "origin": {"config": config, "config_root": self.home(), "source": source},
            }));
        }
        std::fs::write(&config, toml).unwrap();
        self.mise_says(
            &serde_json::json!({"files": files, "edits": [], "history": {}}).to_string(),
            0,
        );
    }

    fn env(&self, command: &mut Command) {
        let mut path = vec![self.dir.join("bin")];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        command
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            .env("WS_REPO", self.repo())
            .env("WS_STATE_DIR", self.state())
            .env("WSFAKE_DIR", &self.dir)
            .env("NO_COLOR", "1")
            .env("WS_NONINTERACTIVE", "1")
            .env_remove("XDG_STATE_HOME")
            .env_remove("WS_BACKED_UP")
            .env_remove("WS_NO_BACKUP")
            .env_remove("WS_SELF")
            .env_remove("LD_LIBRARY_PATH")
            .stdin(Stdio::null());
    }

    fn ws(&self, args: &[&str]) -> Command {
        let mut command = Command::new(WS);
        command.args(args);
        self.env(&mut command);
        command
    }

    fn baseline(&self, action: &str) -> Seen {
        Seen::of(self.ws(&["baseline", action]).output().unwrap())
    }

    fn backup_sets(&self) -> Vec<(PathBuf, Vec<ws::dotfiles::backup::Entry>)> {
        ws::dotfiles::backup::backup_sets(&self.state().join("dotfiles"))
    }

    /// One managed file, recorded as in sync, then edited: the usual "local edit".
    fn with_a_local_edit(name: &str) -> Host {
        let host = Host::new(name);
        host.write(&host.repo().join("dotfiles/rc"), b"one\n");
        host.write(&host.home().join(".rc"), b"one\n");
        host.entries(&[("~/.rc", "dotfiles/rc", "copy", "applied")], "");
        assert_eq!(host.baseline("record").code, 0);
        host.write(&host.home().join(".rc"), b"one\nlocal\n");
        host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
        host
    }

    /// A file where the backups directory goes: every backup fails, on any OS, even as root.
    fn break_backups(&self) {
        let _ = std::fs::remove_dir_all(self.state().join("dotfiles/backups"));
        self.write(&self.state().join("dotfiles/backups"), b"not a directory");
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug)]
struct Seen {
    code: i32,
    out: String,
    err: String,
}

impl Seen {
    fn of(output: Output) -> Seen {
        Seen {
            code: output.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

// --- the pre-apply hook: 0, or 3 to stop the apply ---------------------------------------

#[test]
fn nothing_to_back_up_goes_ahead() {
    let host = Host::new("nothing");
    host.write(&host.repo().join("dotfiles/rc"), b"one\n");
    host.write(&host.home().join(".rc"), b"one\n");
    host.entries(&[("~/.rc", "dotfiles/rc", "copy", "applied")], "");
    host.break_backups(); // irrelevant: nothing needs a backup
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.out
            .contains("pre-apply backup: nothing to back up (1 managed file(s) checked"),
        "{seen:?}"
    );
    assert!(!seen.err.contains("FAILED"));
}

#[test]
fn a_local_edit_is_backed_up() {
    let host = Host::with_a_local_edit("edit");
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.out
            .contains("backed up 1 local edit(s) the apply may overwrite"),
        "{seen:?}"
    );
    assert!(!seen.out.contains("nothing to back up"));
    let sets = host.backup_sets();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].1[0].why, "local edit");
    assert_eq!(
        std::fs::read(&sets[0].1[0].backup).unwrap(),
        b"one\nlocal\n"
    ); // the bytes that were checked
    assert!(
        sets[0]
            .0
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("-pre-apply")
    );
}

#[test]
fn a_file_with_no_baseline_is_backed_up_and_not_called_an_edit() {
    let host = Host::new("nobase");
    host.write(&host.repo().join("dotfiles/rc"), b"repo\n");
    host.write(
        &host.home().join(".rc"),
        &[b'l', b'i', b'v', b'e', b'\r', b'\n', 0xff],
    );
    host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.out.contains("backed up 1 file(s) that differed from the repo with no baseline to tell whether they were edits"),
        "{seen:?}"
    );
    let sets = host.backup_sets();
    assert_eq!(sets[0].1[0].why, "no baseline");
    assert_eq!(
        std::fs::read(&sets[0].1[0].backup).unwrap(),
        [b'l', b'i', b'v', b'e', b'\r', b'\n', 0xff]
    );
}

#[test]
fn a_local_edit_that_cant_be_backed_up_stops_the_apply() {
    let host = Host::with_a_local_edit("cant");
    host.break_backups();
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(
        seen.err
            .contains("PRE-APPLY BACKUP FAILED: couldn't copy ~/.rc ("),
        "{seen:?}"
    );
    assert!(seen.err.contains("The apply is stopped"));
    assert!(seen.err.contains("WS_BACKED_UP=1")); // how to overwrite anyway
    assert!(!seen.out.contains("nothing to back up"));
    assert_eq!(
        std::fs::read(host.home().join(".rc")).unwrap(),
        b"one\nlocal\n"
    ); // untouched
}

/// The change from the Python hook (design 5.4): a check that cannot run stops the apply.
#[test]
fn a_check_that_cant_run_stops_the_apply() {
    for (what, status, exit) in [("not json", "not json", 0), ("mise fails", "", 1)] {
        let host = Host::with_a_local_edit("check");
        host.mise_says(status, exit);
        let seen = host.baseline("snapshot");
        assert_eq!(seen.code, 3, "{what}: {seen:?}");
        assert!(
            seen.err
                .contains("PRE-APPLY CHECK FAILED: the check couldn't run"),
            "{what}: {seen:?}"
        );
        assert!(
            seen.err.contains("The apply is stopped"),
            "{what}: {seen:?}"
        );
        assert!(seen.err.contains("WS_NO_BACKUP=1"), "{what}: {seen:?}"); // the way past, for recovery
        assert!(!seen.out.contains("nothing to back up"), "{what}: {seen:?}");
        assert!(host.backup_sets().is_empty());
    }
}

#[test]
fn a_check_that_cant_run_for_want_of_mise_stops_the_apply() {
    let host = Host::with_a_local_edit("nomise");
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("PATH", host.dir.join("empty"))
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(seen.err.contains("PRE-APPLY CHECK FAILED"), "{seen:?}");
}

#[test]
fn the_override_goes_ahead_and_says_so_every_time() {
    // The check cannot run.
    let host = Host::with_a_local_edit("override-check");
    host.mise_says("not json", 0);
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_NO_BACKUP", "1")
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.err
            .contains("WS_NO_BACKUP=1 is set, so the apply goes ahead without a backup"),
        "{seen:?}"
    );
    // A backup that fails.
    let host = Host::with_a_local_edit("override-backup");
    host.break_backups();
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_NO_BACKUP", "1")
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.err
            .contains("PRE-APPLY BACKUP FAILED: couldn't copy ~/.rc"),
        "{seen:?}"
    );
    assert!(seen.err.contains("WS_NO_BACKUP=1 is set"), "{seen:?}");
    // When nothing is wrong it changes nothing and says nothing.
    let host = Host::with_a_local_edit("override-quiet");
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_NO_BACKUP", "1")
            .output()
            .unwrap(),
    );
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{seen:?}");
    assert_eq!(host.backup_sets().len(), 1); // and the backup is still taken
}

#[test]
fn a_caller_that_backed_up_skips_it() {
    let host = Host::with_a_local_edit("caller");
    host.break_backups();
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_BACKED_UP", "1")
            .output()
            .unwrap(),
    );
    assert_eq!(
        (seen.code, seen.out.as_str(), seen.err.as_str()),
        (0, "", "")
    );
}

#[test]
fn an_unusable_store_never_lets_an_edit_through_unsaved() {
    // Whatever is wrong with the index, a live file that differs from the repo is backed up:
    // with no baseline to trust, it is treated as possibly an edit.
    let digest = "1".repeat(64);
    let indexes = [
        (
            "damaged",
            "{\"version\": 1, \"files\": {\"old\": ".to_string(),
        ),
        (
            "another version",
            format!(
                "{{\"version\": 2, \"files\": {{\".rc\": {{\"sha256\": \"{digest}\", \"entry\": \"~/.rc\"}}}}}}"
            ),
        ),
        (
            "another home",
            "{\"version\": 1, \"home\": \"/somewhere/else\", \"files\": {}}".to_string(),
        ),
        (
            "unsupported",
            "{\"version\": 1, \"files\": {}, \"n\": NaN}".to_string(),
        ),
    ];
    for (what, index) in indexes {
        let host = Host::with_a_local_edit("unusable");
        std::fs::write(host.state().join("dotfiles/baseline.json"), &index).unwrap();
        let seen = host.baseline("snapshot");
        assert_eq!(seen.code, 0, "{what}: {seen:?}");
        assert!(
            seen.out
                .contains("backed up 1 file(s) that differed from the repo with no baseline"),
            "{what}: {seen:?}"
        );
        let sets = host.backup_sets();
        assert_eq!(
            std::fs::read(&sets[0].1[0].backup).unwrap(),
            b"one\nlocal\n",
            "{what}"
        );
        // The index itself is as it was: a snapshot never rewrites it.
        assert_eq!(
            std::fs::read_to_string(host.state().join("dotfiles/baseline.json")).unwrap(),
            index,
            "{what}"
        );
    }
}

#[test]
fn snapshot_backs_up_only_what_an_apply_would_lose() {
    let host = Host::new("only");
    let app = host.repo().join("dotfiles/app");
    let live = host.home().join(".config/app");
    for name in ["same", "edited", "repo-moved", "dropped"] {
        host.write(&app.join(name), name.as_bytes());
        host.write(&live.join(name), name.as_bytes());
    }
    host.write(&host.repo().join("dotfiles/tpl.tera"), b"{{ x }}");
    host.write(&host.home().join(".tpl"), b"rendered");
    let applied = [
        ("~/.config/app", "dotfiles/app", "copy", "applied"),
        ("~/.tpl", "dotfiles/tpl.tera", "template", "applied"),
    ];
    host.entries(&applied, "");
    assert_eq!(host.baseline("record").code, 0);

    host.write(&live.join("edited"), b"edited here");
    host.write(&app.join("repo-moved"), b"the repo changed");
    std::fs::remove_file(app.join("dropped")).unwrap();
    host.write(&live.join("unmanaged"), b"mine"); // not the repo's: never touched, never copied
    host.write(&host.home().join(".tpl"), b"template edited here");
    host.entries(
        &[
            ("~/.config/app", "dotfiles/app", "copy", "differs"),
            ("~/.tpl", "dotfiles/tpl.tera", "template", "differs"),
        ],
        "",
    );

    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains("backed up 2 local edit(s)"), "{seen:?}");
    let sets = host.backup_sets();
    let mut saved: Vec<String> = sets[0]
        .1
        .iter()
        .map(|e| {
            e.original
                .replace('\\', "/")
                .rsplit('/')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    saved.sort();
    assert_eq!(saved, [".tpl", "edited"]);
}

#[test]
fn snapshot_without_a_baseline_says_so_once() {
    let host = Host::new("first");
    for name in ["a", "b", "c"] {
        host.write(&host.repo().join("dotfiles/app").join(name), b"repo");
        host.write(
            &host.home().join(".config/app").join(name),
            b"live, never recorded",
        );
    }
    host.entries(&[("~/.config/app", "dotfiles/app", "copy", "differs")], "");
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 0);
    assert_eq!(seen.out.matches("with no baseline").count(), 1, "{seen:?}");
    assert!(
        seen.out
            .contains("backed up 3 file(s) that differed from the repo with no baseline"),
        "{seen:?}"
    );
}

/// A status that is not the document mise prints is a check that could not run. It was the
/// one way left to read "I don't know" as "nothing to back up".
#[test]
fn a_status_of_the_wrong_shape_stops_the_apply() {
    for status in [
        "[]",
        "null",
        "\"x\"",
        "{}",
        "{\"files\": {}}",
        "{\"error\": \"boom\"}",
        "{\"files\": [1, \"x\"]}",
    ] {
        let host = Host::with_a_local_edit("shape");
        host.mise_says(status, 0);
        let seen = host.baseline("snapshot");
        assert_eq!(seen.code, 3, "{status}: {seen:?}");
        assert!(
            seen.err.contains("PRE-APPLY CHECK FAILED"),
            "{status}: {seen:?}"
        );
        assert!(
            !seen.out.contains("nothing to back up"),
            "{status}: {seen:?}"
        );
        assert_eq!(host.baseline("record").code, 0, "{status}");
    }
}

/// With a local edit present, a status that does not say everything the check relies on must
/// stop the apply: an entry that cannot be read is not a file that is safe.
#[test]
fn an_incomplete_or_malformed_status_entry_stops_the_apply() {
    let entry = |change: &dyn Fn(&mut serde_json::Map<String, serde_json::Value>)| -> String {
        let host = Host::new("entry-shape-template");
        let source = host.repo().join("dotfiles/rc");
        let mut entry = serde_json::json!({
            "target": "~/.rc", "source": source, "mode": "copy", "state": "differs",
            "origin": {"config": host.repo().join("config.toml"), "config_root": host.home(), "source": source},
        });
        change(entry.as_object_mut().unwrap());
        serde_json::json!({"files": [entry], "edits": []}).to_string()
    };
    let no_source: &dyn Fn(&mut serde_json::Map<String, serde_json::Value>) = &|e| {
        e.remove("source");
        e.remove("origin");
    };
    let cases: Vec<(&str, String)> = vec![
        (
            "no state",
            entry(&|e| {
                e.remove("state");
            }),
        ),
        (
            "an empty state",
            entry(&|e| {
                e.insert("state".into(), "".into());
            }),
        ),
        (
            "a state ws cannot judge",
            entry(&|e| {
                e.insert("state".into(), "would_remove".into());
            }),
        ),
        (
            "a state that is not text",
            entry(&|e| {
                e.insert("state".into(), serde_json::json!(1));
            }),
        ),
        (
            "no mode",
            entry(&|e| {
                e.remove("mode");
            }),
        ),
        (
            "a mode ws does not know",
            entry(&|e| {
                e.insert("mode".into(), "merge".into());
            }),
        ),
        (
            "no target",
            entry(&|e| {
                e.remove("target");
            }),
        ),
        (
            "an empty target",
            entry(&|e| {
                e.insert("target".into(), "".into());
            }),
        ),
        ("no source at all", entry(no_source)),
        (
            "empty sources",
            entry(&|e| {
                e.insert("source".into(), "".into());
                e.insert("origin".into(), serde_json::json!({"source": ""}));
            }),
        ),
        (
            "a source that is not text",
            entry(&|e| {
                e.insert("source".into(), serde_json::json!([1]));
            }),
        ),
        (
            "an origin that is not an object",
            entry(&|e| {
                e.insert("origin".into(), "x".into());
            }),
        ),
        (
            "an entry that is not an object",
            "{\"files\": [\"~/.rc\"], \"edits\": []}".to_string(),
        ),
        (
            "edits that are not a list",
            "{\"files\": [], \"edits\": 3}".to_string(),
        ),
        (
            "cut short",
            "{\"files\": [{\"target\": \"~/.rc\", \"mode\": \"co".to_string(),
        ),
    ];
    for (what, status) in cases {
        let host = Host::with_a_local_edit("entry-shape");
        // The same paths as the host under test, whatever scratch directory built the entry.
        let status = status.replace("entry-shape-template", "entry-shape");
        host.mise_says(&status, 0);
        let seen = host.baseline("snapshot");
        assert_eq!(seen.code, 3, "{what}: {seen:?}");
        assert!(
            seen.err.contains("PRE-APPLY CHECK FAILED"),
            "{what}: {seen:?}"
        );
        assert!(!seen.out.contains("nothing to back up"), "{what}: {seen:?}");
        assert!(host.backup_sets().is_empty(), "{what}");
        assert_eq!(
            std::fs::read(host.home().join(".rc")).unwrap(),
            b"one\nlocal\n",
            "{what}"
        );
        // The approved override, and only that, lets the apply go ahead; and it says so.
        let seen = Seen::of(
            host.ws(&["baseline", "snapshot"])
                .env("WS_NO_BACKUP", "1")
                .output()
                .unwrap(),
        );
        assert_eq!(seen.code, 0, "{what}: {seen:?}");
        assert!(
            seen.err.contains("WS_NO_BACKUP=1 is set"),
            "{what}: {seen:?}"
        );
        // record never fails, and records nothing from a status it could not read.
        let before = std::fs::read(host.state().join("dotfiles/baseline.json")).unwrap();
        assert_eq!(host.baseline("record").code, 0, "{what}");
        assert_eq!(
            std::fs::read(host.state().join("dotfiles/baseline.json")).unwrap(),
            before,
            "{what}"
        );
    }
}

/// mise's output is read strictly: bytes that are not UTF-8 are output that could not be
/// read, never read with characters replaced (that would change the paths being checked).
#[test]
fn a_status_that_is_not_valid_utf8_stops_the_apply() {
    let host = Host::with_a_local_edit("encoding");
    let good = std::fs::read(host.dir.join("status.json")).unwrap();
    // The same status with one byte of the target's name made invalid.
    let at = good.windows(4).position(|w| w == b"/.rc").unwrap() + 2;
    let mut bad = good.clone();
    bad[at] = 0xff;
    std::fs::write(host.dir.join("status.json"), &bad).unwrap();
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(seen.err.contains("not valid UTF-8"), "{seen:?}");
    assert!(host.backup_sets().is_empty());
    assert_eq!(host.baseline("record").code, 0);
    // The untouched status is still read, and the edit backed up.
    std::fs::write(host.dir.join("status.json"), &good).unwrap();
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains("backed up 1 local edit(s)"), "{seen:?}");
}

/// The exit status does not depend on being able to say why. A full disk is a likely reason
/// for a backup to fail, and then the message cannot be written either.
#[cfg(target_os = "linux")]
#[test]
fn a_message_that_cannot_be_written_does_not_change_the_exit_status() {
    let full = || {
        std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap()
    };
    // The backup fails and so does saying so: still "stop".
    let host = Host::with_a_local_edit("full-stop");
    host.break_backups();
    let status = host
        .ws(&["baseline", "snapshot"])
        .stderr(full())
        .stdout(full())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(3));
    // The check cannot run and that cannot be said: still "stop".
    host.mise_says("not json", 0);
    assert_eq!(
        host.ws(&["baseline", "snapshot"])
            .stderr(full())
            .status()
            .unwrap()
            .code(),
        Some(3)
    );
    // The backup is taken; reporting it fails: go ahead, the copy exists.
    let host = Host::with_a_local_edit("full-go");
    assert_eq!(
        host.ws(&["baseline", "snapshot"])
            .stdout(full())
            .status()
            .unwrap()
            .code(),
        Some(0)
    );
    assert_eq!(host.backup_sets().len(), 1);
    // record and status never fail, whatever they cannot print.
    host.mise_says("not json", 0);
    assert_eq!(
        host.ws(&["baseline", "record"])
            .stderr(full())
            .stdout(full())
            .status()
            .unwrap()
            .code(),
        Some(0)
    );
    assert_eq!(
        host.ws(&["baseline", "status"])
            .stdout(full())
            .status()
            .unwrap()
            .code(),
        Some(0)
    );
}

/// Something nobody anticipated, inside the check: still "stop".
#[test]
fn an_unexpected_failure_inside_the_check_stops_the_apply() {
    let host = Host::with_a_local_edit("panic");
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_DEBUG_PANIC_IN_CHECK", "1")
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 3, "{seen:?}");
    assert_eq!(
        std::fs::read(host.home().join(".rc")).unwrap(),
        b"one\nlocal\n"
    );
}

#[cfg(unix)]
#[test]
fn some_copied_and_one_not_says_both_and_stops() {
    let host = Host::new("partial");
    host.write(&host.repo().join("dotfiles/app/ok"), b"repo");
    host.write(&host.repo().join("dotfiles/app/tab\there"), b"repo");
    host.write(&host.home().join(".config/app/ok"), b"mine");
    host.write(&host.home().join(".config/app/tab\there"), b"mine too"); // a manifest cannot name it
    host.entries(&[("~/.config/app", "dotfiles/app", "copy", "differs")], "");
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(
        seen.out.contains("backed up 1 file(s) that differed"),
        "{seen:?}"
    ); // where the copies are
    assert!(
        seen.err
            .contains("PRE-APPLY BACKUP FAILED: couldn't copy ~/.config/app/tab\there ("),
        "{seen:?}"
    );
    assert_eq!(host.backup_sets()[0].1.len(), 1);
}

/// A binary older than the checkout's pin cannot judge the apply. That is a check that could
/// not run: it stops the apply, and the caller's own promises still come first.
#[test]
fn an_older_binary_stops_the_apply_unless_the_caller_has_spoken() {
    let host = Host::with_a_local_edit("older");
    std::fs::write(
        host.repo().join("config.toml"),
        "[tools]\n\"github:ArrushC/workstation\" = { version = \"99.0.0\", version_prefix = \"ws-v\" }\n",
    )
    .unwrap();
    let old = |args: &[&str], env: &[(&str, &str)]| {
        let mut command = host.ws(args);
        command.env("WS_ASSUME_RELEASE", "1");
        for (key, value) in env {
            command.env(key, value);
        }
        Seen::of(command.output().unwrap())
    };
    let seen = old(&["baseline", "snapshot"], &[]);
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(
        seen.err
            .contains("is older than this checkout's pin 99.0.0"),
        "{seen:?}"
    );
    // The caller backed up itself: go ahead, silently.
    let seen = old(&["baseline", "snapshot"], &[("WS_BACKED_UP", "1")]);
    assert_eq!(
        (seen.code, seen.out.as_str(), seen.err.as_str()),
        (0, "", ""),
        "{seen:?}"
    );
    // The recovery override: go ahead, and say so.
    let seen = old(&["baseline", "snapshot"], &[("WS_NO_BACKUP", "1")]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.err.contains("WS_NO_BACKUP=1 is set"), "{seen:?}");
    // record and status say why and carry on; a usage error is still a usage error.
    assert_eq!(old(&["baseline", "record"], &[]).code, 0);
    assert_eq!(old(&["baseline", "status"], &[]).code, 0);
    assert_eq!(old(&["baseline", "frobnicate"], &[]).code, 2);
}

// --- record and status -------------------------------------------------------------------

#[test]
fn record_never_fails_a_bootstrap() {
    let host = Host::with_a_local_edit("record");
    for (status, exit) in [("not json", 0), ("", 1)] {
        host.mise_says(status, exit);
        let seen = host.baseline("record");
        assert_eq!(seen.code, 0, "{seen:?}");
        assert!(seen.err.contains("ws baseline: not recorded ("), "{seen:?}");
    }
    let seen = Seen::of(
        host.ws(&["baseline", "record"])
            .env("PATH", host.dir.join("empty"))
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 0, "{seen:?}");
}

#[test]
fn record_says_how_many_changed_and_is_quiet_when_none_did() {
    let host = Host::new("record-count");
    host.write(&host.repo().join("dotfiles/rc"), b"one\n");
    host.write(&host.home().join(".rc"), b"one\n");
    host.entries(&[("~/.rc", "dotfiles/rc", "copy", "applied")], "");
    let seen = host.baseline("record");
    assert_eq!(
        (seen.code, seen.out.as_str()),
        (0, "ws: dotfile baselines updated (1)\n")
    );
    let seen = host.baseline("record");
    assert_eq!(
        (seen.code, seen.out.as_str(), seen.err.as_str()),
        (0, "", "")
    );
}

#[test]
fn status_says_what_the_store_holds() {
    let host = Host::with_a_local_edit("status");
    let index = host.state().join("dotfiles").join("baseline.json");
    let seen = host.baseline("status");
    assert_eq!(
        (seen.code, seen.out.trim()),
        (
            0,
            format!("{}: 1 file(s) recorded", index.display()).as_str()
        )
    );
    // No action at all is `status`.
    assert_eq!(
        Seen::of(host.ws(&["baseline"]).output().unwrap()).out,
        seen.out
    );
    std::fs::write(&index, "{\"version\": 2, \"files\": {}}").unwrap();
    let seen = host.baseline("status");
    assert!(
        seen.out.contains(
            "0 file(s) recorded (is format version 2, and this ws reads version 1: read-only here)"
        ),
        "{seen:?}"
    );
    std::fs::write(&index, "[]").unwrap();
    let seen = host.baseline("status");
    assert!(
        seen.out
            .contains("0 file(s) recorded (damaged: not a JSON object)"),
        "{seen:?}"
    );
}

#[test]
fn an_unknown_action_is_exit_2() {
    let host = Host::new("unknown");
    let seen = host.baseline("frobnicate");
    assert_eq!(seen.code, 2);
    assert!(
        seen.err
            .contains("unknown action 'frobnicate' (record, snapshot, status)"),
        "{seen:?}"
    );
}

/// The hook's whole contract with mise: 0 to go ahead, 3 to stop, 2 for a usage error.
#[test]
fn the_hook_never_exits_with_any_other_code() {
    let host = Host::with_a_local_edit("codes");
    let mut codes = vec![host.baseline("snapshot").code];
    host.break_backups();
    codes.push(host.baseline("snapshot").code);
    host.mise_says("{", 0);
    codes.push(host.baseline("snapshot").code);
    // The home cannot be told: nothing can be checked.
    let no_home = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env_remove("HOME")
            .env_remove("USERPROFILE")
            .output()
            .unwrap(),
    );
    codes.push(no_home.code);
    assert_eq!(codes, [0, 3, 3, 3]);
}

// --- the same hooks through the Python, compared -----------------------------------------

#[cfg(unix)]
mod against_python {
    use super::*;

    fn python() -> Option<PathBuf> {
        let named = std::env::var_os("WS_TEST_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python3"));
        let ok = Command::new(&named)
            .args([
                "-c",
                "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)",
            ])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            assert!(
                std::env::var_os("CI").is_none(),
                "no Python 3.11+: the comparison cannot be skipped in CI"
            );
            eprintln!(
                "skipped: no Python 3.11+ to run the old implementation (set WS_TEST_PYTHON)"
            );
        }
        ok.then_some(named)
    }

    /// The state directory as a list of facts, with times and set names left out: the index's
    /// records, the blobs, and each backup set's entries with the content of each copy.
    fn state_of(host: &Host) -> String {
        let root = host.state().join("dotfiles");
        let home = host.home().display().to_string();
        let mut facts = Vec::new();
        if let Ok(raw) = std::fs::read(root.join("baseline.json")) {
            let doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            for (key, record) in doc["files"].as_object().unwrap() {
                facts.push(format!(
                    "record {key} {} {} {}",
                    record["sha256"], record["entry"], record["how"]
                ));
            }
        }
        let mut blobs: Vec<String> = std::fs::read_dir(root.join("blobs"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        blobs.sort();
        facts.push(format!("blobs {}", blobs.join(" ")));
        for (dir, entries) in host.backup_sets() {
            let reason = dir.file_name().unwrap().to_string_lossy()[15..].to_string();
            let mut lines: Vec<String> = entries
                .iter()
                .map(|e| {
                    let copy = std::fs::read(&e.backup).unwrap();
                    let within = e.backup.replace(&dir.display().to_string(), "<set>");
                    format!(
                        "  {} -> {within} [{}] mode {} {:?}",
                        e.original.replace(&home, "~"),
                        e.why,
                        e.mode,
                        copy
                    )
                })
                .collect();
            lines.sort();
            facts.push(format!("set{reason}\n{}", lines.join("\n")));
        }
        facts.join("\n")
    }

    /// stdout with what differs from run to run made the same: the scratch directory and the
    /// time in a backup set's name.
    fn settled(host: &Host, text: &str) -> String {
        let text = text.replace(&host.dir.display().to_string(), "<scratch>");
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("/backups/") {
            let (before, after) = rest.split_at(at + "/backups/".len());
            out.push_str(before);
            out.push_str("<time>");
            rest = &after[15.min(after.len())..];
        }
        out + rest
    }

    type Setup = fn(&Host);

    /// Each scenario is built twice, identically, and one hook run through each implementation.
    fn compare(name: &str, setup: Setup, action: &str, env: &[(&str, &str)]) {
        let Some(python) = python() else { return };
        let py_host = Host::new(&format!("{action}-{name}-py"));
        let rs_host = Host::new(&format!("{action}-{name}-rs"));
        setup(&py_host);
        setup(&rs_host);
        let mut old = Command::new(&python);
        old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
            .args(["baseline", action]);
        py_host.env(&mut old);
        let mut new = rs_host.ws(&["baseline", action]);
        for (key, value) in env {
            old.env(key, value);
            new.env(key, value);
        }
        let (old, new) = (
            Seen::of(old.output().unwrap()),
            Seen::of(new.output().unwrap()),
        );
        assert_eq!(
            new.code, old.code,
            "{name}: exit status\npython: {old:?}\nrust: {new:?}"
        );
        assert_eq!(
            settled(&rs_host, &new.out),
            settled(&py_host, &old.out),
            "{name}: stdout"
        );
        assert_eq!(
            settled(&rs_host, &new.err),
            settled(&py_host, &old.err),
            "{name}: stderr"
        );
        assert_eq!(
            state_of(&rs_host),
            state_of(&py_host),
            "{name}: what is on disk afterwards"
        );
    }

    fn recorded(host: &Host, entries: &[(&str, &str, &str, &str)]) {
        // Recorded by this implementation on both sides: the stores start byte-identical in
        // every way that matters (stage 3's tests hold that the two write alike).
        host.entries(entries, "");
        assert_eq!(host.baseline("record").code, 0);
    }

    fn in_sync(host: &Host) {
        host.write(&host.repo().join("dotfiles/rc"), b"one\n");
        host.write(&host.home().join(".rc"), b"one\n");
        host.entries(&[("~/.rc", "dotfiles/rc", "copy", "applied")], "");
    }

    fn local_edit(host: &Host) {
        in_sync(host);
        recorded(host, &[("~/.rc", "dotfiles/rc", "copy", "applied")]);
        host.write(&host.home().join(".rc"), b"one\r\nlocal \xff\n");
        host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
    }

    fn never_recorded(host: &Host) {
        host.write(&host.repo().join("dotfiles/rc"), b"repo\n");
        host.write(&host.home().join(".rc"), b"live\n");
        host.write(&host.repo().join("dotfiles/new"), b"not deployed yet\n");
        host.entries(
            &[
                ("~/.rc", "dotfiles/rc", "copy", "differs"),
                ("~/.new", "dotfiles/new", "copy", "missing"),
            ],
            "",
        );
    }

    fn a_directory(host: &Host) {
        let (app, live) = (
            host.repo().join("dotfiles/app"),
            host.home().join(".config/app"),
        );
        for name in [
            "same",
            "edited",
            "repo-moved",
            "dropped",
            "deleted",
            "sub/deep",
            "skip.bak",
            ".vendor/big",
        ] {
            host.write(&app.join(name), name.as_bytes());
            host.write(&live.join(name), name.as_bytes());
        }
        let exclude = ", exclude = [\".vendor\", \"*.bak\"]";
        host.entries(
            &[("~/.config/app", "dotfiles/app", "copy", "applied")],
            exclude,
        );
        assert_eq!(host.baseline("record").code, 0);
        host.write(&live.join("edited"), b"edited here");
        host.write(&live.join("sub/deep"), b"edited deep");
        host.write(&live.join("skip.bak"), b"excluded: not ws's business");
        host.write(&app.join("repo-moved"), b"the repo changed");
        std::fs::remove_file(app.join("dropped")).unwrap();
        std::fs::remove_file(live.join("deleted")).unwrap();
        host.write(&live.join("unmanaged"), b"mine");
        host.entries(
            &[("~/.config/app", "dotfiles/app", "copy", "differs")],
            exclude,
        );
    }

    fn templates(host: &Host) {
        host.write(&host.repo().join("dotfiles/a.tera"), b"{{ a }}");
        host.write(&host.repo().join("dotfiles/b.tera"), b"{{ b }}");
        host.write(&host.home().join(".a"), b"render a");
        host.write(&host.home().join(".b"), b"render b");
        recorded(
            host,
            &[
                ("~/.a", "dotfiles/a.tera", "template", "applied"),
                ("~/.b", "dotfiles/b.tera", "template", "applied"),
            ],
        );
        host.write(&host.home().join(".a"), b"edited here");
        // ~/.b: the template changed in the repo, the live file did not.
        host.entries(
            &[
                ("~/.a", "dotfiles/a.tera", "template", "differs"),
                ("~/.b", "dotfiles/b.tera", "template", "differs"),
            ],
            "",
        );
    }

    fn odd_entries(host: &Host) {
        host.write(&host.home().join(".gone"), b"its source is missing");
        host.write(&host.repo().join("dotfiles/link"), b"x");
        host.write(&host.repo().join("dotfiles/exec"), b"same\n");
        host.write(&host.home().join(".exec"), b"same\n");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                host.home().join(".exec"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        host.entries(
            &[
                ("~/.gone", "dotfiles/absent", "copy", "source_missing"),
                ("~/.link", "dotfiles/link", "symlink", "applied"),
                ("~/.exec", "dotfiles/exec", "copy", "differs"),
            ],
            "",
        );
    }

    fn backups_broken(host: &Host) {
        local_edit(host);
        host.break_backups();
    }

    #[test]
    fn snapshot_matches_the_python() {
        for (name, setup) in [
            ("in-sync", in_sync as Setup),
            ("local-edit", local_edit),
            ("never-recorded", never_recorded),
            ("a-directory", a_directory),
            ("templates", templates),
            ("odd-entries", odd_entries),
            ("backups-broken", backups_broken),
        ] {
            compare(name, setup, "snapshot", &[]);
        }
        compare(
            "caller-backed-up",
            local_edit,
            "snapshot",
            &[("WS_BACKED_UP", "1")],
        );
    }

    #[test]
    fn record_matches_the_python() {
        for (name, setup) in [
            ("in-sync", in_sync as Setup),
            ("local-edit", local_edit),
            ("never-recorded", never_recorded),
            ("a-directory", a_directory),
            ("templates", templates),
            ("odd-entries", odd_entries),
        ] {
            compare(name, setup, "record", &[]);
        }
    }

    #[test]
    fn status_matches_the_python() {
        compare("status", local_edit, "status", &[]);
        compare("status-empty", |_| {}, "status", &[]);
    }

    /// The one deliberate difference (design 5.4): a check that cannot run. The Python let
    /// the apply go ahead; this stops it.
    #[test]
    fn a_check_that_cant_run_is_where_the_two_differ() {
        let Some(python) = python() else { return };
        let host = Host::with_a_local_edit("differ");
        host.mise_says("not json", 0);
        let mut old = Command::new(&python);
        old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
            .args(["baseline", "snapshot"]);
        host.env(&mut old);
        let old = Seen::of(old.output().unwrap());
        assert_eq!(old.code, 0);
        assert!(
            old.err.contains("The apply goes ahead without one"),
            "{old:?}"
        );
        assert_eq!(host.baseline("snapshot").code, 3);
    }

    /// Patch application, on patches Python's own difflib makes and on every way of cutting
    /// them short: the same bytes, or the same refusal.
    #[test]
    fn apply_unified_agrees_with_python_on_a_corpus() {
        let Some(python) = python() else { return };
        let script = r#"
import random, sys
sys.path.insert(0, sys.argv[1])
from wslib import diffs
TRICKY = ["-- x\n", "++ y\n", "--- z\n", "+++ w\n", "@@ -1 +1 @@\n", "dotfile differs: q\n", "\n", " \n", "cr\r\n", "café\n"]
rnd = random.Random(11)
def show(b):
    return "-" if b is None else b.hex() or "."
for n in range(300):
    old = [rnd.choice([f"line {rnd.randint(0, 9)}\n"] * 3 + TRICKY) for _ in range(rnd.randint(0, 12))]
    new = list(old)
    for _ in range(rnd.randint(1, 4)):
        op, pos = rnd.choice("aid"), rnd.randint(0, len(new))
        if op == "a" or not new:
            new.insert(pos, rnd.choice([f"added {rnd.randint(0, 99)}\n", *TRICKY]))
        elif op == "d":
            del new[min(pos, len(new) - 1)]
        else:
            new[min(pos, len(new) - 1)] = rnd.choice(["changed\n", *TRICKY])
    a, b = "".join(old).encode(), "".join(new).encode()
    if rnd.random() < 0.3 and b: b = b.rstrip(b"\n")
    if rnd.random() < 0.3 and a: a = a.rstrip(b"\n")
    if a == b: continue
    patch = diffs.unified(a, b, "current", "desired")
    assert diffs.apply_unified(a, patch) == b
    cuts = [patch]
    if n % 6 == 0:
        whole = patch.splitlines(keepends=True)
        cuts += ["".join(whole[:c]) for c in range(len(whole))]
        cuts += [patch.replace("@@ -", "@@ -9", 1), patch + "junk\n", "noise\n" + patch]
    for p in cuts:
        print(show(a), show(p.encode()), show(diffs.apply_unified(a, p)))
"#;
        let out = Command::new(&python)
            .args(["-c", script])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws"))
            .env_remove("LD_LIBRARY_PATH")
            .env("PYTHONIOENCODING", "utf-8")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let unhex = |text: &str| -> Option<Vec<u8>> {
            match text {
                "-" => None,
                "." => Some(Vec::new()),
                hex => Some(
                    (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                        .collect(),
                ),
            }
        };
        let mut cases = 0;
        for line in String::from_utf8(out.stdout).unwrap().lines() {
            let fields: Vec<&str> = line.split(' ').collect();
            let (old, patch, want) = (
                unhex(fields[0]).unwrap(),
                unhex(fields[1]).unwrap(),
                unhex(fields[2]),
            );
            let got = ws::dotfiles::diffs::apply_unified(&old, &patch);
            assert_eq!(
                got,
                want,
                "old {:?}\npatch:\n{}",
                String::from_utf8_lossy(&old),
                String::from_utf8_lossy(&patch)
            );
            cases += 1;
        }
        assert!(cases > 500, "only {cases} cases");
    }
}
