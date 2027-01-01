//! `ws baseline`: the pre-apply and post-apply hooks as mise runs them, against a scratch
//! home and a stand-in mise.

#[path = "support/host.rs"]
mod host;
use host::{Host, Seen};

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

/// Changed with the owner's decision of 2027-01-01: the override is about backups alone. Where mise does not say what it
/// would deploy, nobody can tell whether private files are among it, and the apply is stopped all the same.
#[test]
fn the_override_goes_ahead_without_a_backup_and_never_without_an_inventory() {
    // The check cannot run, as mise does not say what it manages.
    let host = Host::with_a_local_edit("override-no-inventory");
    host.mise_says("not json", 0);
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_NO_BACKUP", "1")
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(seen.err.contains("PRE-APPLY CHECK FAILED"), "{seen:?}");
    assert!(!seen.err.contains("goes ahead"), "{seen:?}");
    // The check cannot run, and mise says what it manages.
    let host = Host::with_a_local_edit("override-check");
    let live = host.home().join(".rc");
    std::fs::remove_file(&live).unwrap();
    host.write(&live.join("notes.txt"), b"precious\n");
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
fn something_of_the_wrong_kind_in_the_way_stops_the_apply() {
    // A directory where the repo has a file: mise, forced, replaces it whole, and nothing
    // here can say what would be lost.
    let host = Host::with_a_local_edit("wrong-kind");
    let live = host.home().join(".rc");
    std::fs::remove_file(&live).unwrap();
    host.write(&live.join("notes.txt"), b"precious\n");
    let seen = host.baseline("snapshot");
    assert_eq!(seen.code, 3, "{seen:?}");
    assert!(seen.err.contains("PRE-APPLY CHECK FAILED"), "{seen:?}");
    assert!(
        seen.err.contains(
            "~/.rc is not what the repo has there (a directory where the repo has a file)"
        ),
        "{seen:?}"
    );
    assert!(!seen.out.contains("nothing to back up"), "{seen:?}");
    assert_eq!(
        std::fs::read(live.join("notes.txt")).unwrap(),
        b"precious\n"
    );
    // The caller's own promise is still the way past.
    let seen = Seen::of(
        host.ws(&["baseline", "snapshot"])
            .env("WS_BACKED_UP", "1")
            .output()
            .unwrap(),
    );
    assert_eq!(seen.code, 0, "{seen:?}");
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
///
/// Changed with the owner's decision of 2027-01-01: the override goes past that only where each source is named all the
/// same (`NAMED`). Where one is not, nobody can tell whether private files would be deployed, and no variable helps.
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
    const NAMED: bool = true;
    const UNKNOWN: bool = false;
    let cases: Vec<(&str, bool, String)> = vec![
        (
            "no state",
            NAMED,
            entry(&|e| {
                e.remove("state");
            }),
        ),
        (
            "an empty state",
            NAMED,
            entry(&|e| {
                e.insert("state".into(), "".into());
            }),
        ),
        (
            "a state ws cannot judge",
            NAMED,
            entry(&|e| {
                e.insert("state".into(), "would_remove".into());
            }),
        ),
        (
            "a state that is not text",
            NAMED,
            entry(&|e| {
                e.insert("state".into(), serde_json::json!(1));
            }),
        ),
        (
            "no mode",
            NAMED,
            entry(&|e| {
                e.remove("mode");
            }),
        ),
        (
            "a mode ws does not know",
            NAMED,
            entry(&|e| {
                e.insert("mode".into(), "merge".into());
            }),
        ),
        (
            "no target",
            NAMED,
            entry(&|e| {
                e.remove("target");
            }),
        ),
        (
            "an empty target",
            NAMED,
            entry(&|e| {
                e.insert("target".into(), "".into());
            }),
        ),
        ("no source at all", UNKNOWN, entry(no_source)),
        (
            "empty sources",
            UNKNOWN,
            entry(&|e| {
                e.insert("source".into(), "".into());
                e.insert("origin".into(), serde_json::json!({"source": ""}));
            }),
        ),
        (
            "a source that is not text",
            UNKNOWN,
            entry(&|e| {
                e.insert("source".into(), serde_json::json!([1]));
            }),
        ),
        (
            "an origin that is not an object",
            NAMED,
            entry(&|e| {
                e.insert("origin".into(), "x".into());
            }),
        ),
        (
            "an entry that is not an object",
            UNKNOWN,
            "{\"files\": [\"~/.rc\"], \"edits\": []}".to_string(),
        ),
        (
            "edits that are not a list",
            NAMED,
            "{\"files\": [], \"edits\": 3}".to_string(),
        ),
        (
            "cut short",
            UNKNOWN,
            "{\"files\": [{\"target\": \"~/.rc\", \"mode\": \"co".to_string(),
        ),
    ];
    for (what, is_named, status) in cases {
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
        // The approved override, and only that, lets the apply go ahead; and it says so. But not past sources that
        // nobody knows.
        let seen = Seen::of(
            host.ws(&["baseline", "snapshot"])
                .env("WS_NO_BACKUP", "1")
                .output()
                .unwrap(),
        );
        assert_eq!(seen.code, if is_named { 0 } else { 3 }, "{what}: {seen:?}");
        assert_eq!(
            seen.err.contains("WS_NO_BACKUP=1 is set"),
            is_named,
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
