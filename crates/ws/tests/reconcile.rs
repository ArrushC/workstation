//! `ws reconcile` as a program, against a scratch home and a stand-in mise: what each action
//! writes, what it backs up first, what it refuses, and what makes a plan stale. The tests
//! that carry a Python test's name (`scripts/ws/tests/test_dotfiles.py`) hold the same
//! thing; then the same scenarios through the Python implementation, compared (temporary:
//! it goes with the Python, plan task 9.2).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/host.rs"]
mod host;
use host::{Host, Seen, calls, prompted, tree};

const STALE: &str = "changed after this plan was made";
const DIR_EXCLUDE: &str = ", exclude = [\".vendor\", \".gitkeep\", \"nested\"]";
const APP: (&str, &str, &str, &str) = ("~/.config/app", "dotfiles/conf", "copy", "applied");
const APP_DIFFERS: (&str, &str, &str, &str) = ("~/.config/app", "dotfiles/conf", "copy", "differs");

fn rec(host: &Host, args: &[&str]) -> Command {
    host.ws(&[&["reconcile"], args].concat())
}

fn run(host: &Host, args: &[&str]) -> Seen {
    Seen::of(rec(host, args).output().unwrap())
}

fn text(path: &Path) -> String {
    String::from_utf8(std::fs::read(path).unwrap()).unwrap()
}

/// One copy file, deployed and recorded.
fn a_file(name: &str, target: &str, source: &str, content: &[u8]) -> (Host, PathBuf, PathBuf) {
    let host = Host::new(&format!("rec-{name}"));
    let (src, live) = (
        host.repo().join(source),
        host.home().join(target.trim_start_matches("~/")),
    );
    host.write(&src, content);
    host.write(&live, content);
    host.entries(&[(target, source, "copy", "applied")], "");
    assert_eq!(host.baseline("record").code, 0);
    host.entries(&[(target, source, "copy", "differs")], "");
    (host, src, live)
}

/// A directory entry with two managed files, an excluded file and an excluded directory;
/// deployed and recorded.
fn a_directory(name: &str) -> (Host, PathBuf, PathBuf) {
    let host = Host::new(&format!("rec-{name}"));
    let (conf, app) = (
        host.repo().join("dotfiles/conf"),
        host.home().join(".config/app"),
    );
    host.write(&conf.join("a.toml"), b"a\n");
    host.write(&conf.join("sub dir/b file.kdl"), b"b\n");
    host.write(&conf.join(".vendor"), b"provenance\n");
    host.write(
        &conf.join("nested/inner.txt"),
        b"owned by the nested entry\n",
    );
    host.write(&app.join("a.toml"), b"a\n");
    host.write(&app.join("sub dir/b file.kdl"), b"b\n");
    host.entries(&[APP], DIR_EXCLUDE);
    assert_eq!(host.baseline("record").code, 0);
    host.entries(&[APP_DIFFERS], DIR_EXCLUDE);
    (host, conf, app)
}

fn a_template(name: &str, live: &[u8], diff: &str) -> Host {
    let host = Host::new(&format!("rec-{name}"));
    host.write(
        &host.repo().join("dotfiles/zshrc.tera"),
        b"# {{ vars.name }}\nalias a=b\n",
    );
    host.write(&host.home().join(".zshrc"), live);
    host.write(&host.dir.join("diff.txt"), diff.as_bytes());
    host.entries(
        &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs")],
        "",
    );
    host
}

fn listed(host: &Host) -> serde_json::Value {
    let seen = run(host, &["--json"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    serde_json::from_str(&seen.out).unwrap()
}

fn class_of(host: &Host, target: &str) -> String {
    listed(host)["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target"] == target)
        .map(|item| item["class"].as_str().unwrap().to_string())
        .unwrap_or_else(|| "in sync".to_string())
}

fn refused_as_stale(host: &Host, seen: &Seen) {
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains(STALE), "{seen:?}");
    assert!(
        host.backup_sets().is_empty(),
        "refused before anything, backups too"
    );
}

// --- the Python's tests, by name ----------------------------------------------------------

#[test]
fn file_entry_classes_and_the_listing() {
    let host = Host::new("rec-classes");
    let (src, live) = (
        host.repo().join("dotfiles/rc file"),
        host.home().join(".rc file"),
    );
    host.write(&src, b"one\n");
    host.entries(&[("~/.rc file", "dotfiles/rc file", "copy", "missing")], "");
    assert_eq!(class_of(&host, "~/.rc file"), "not deployed");
    host.write(&live, b"one\nlocal\n");
    let doc = listed(&host);
    let item = &doc["items"][0];
    assert_eq!(item["class"], "no baseline"); // no baseline: never guess the side
    assert!(item["why"].as_str().unwrap().contains("no baseline"));
    assert_eq!(item["baseline"], false);
    assert_eq!(
        item["actions"],
        serde_json::json!(["edit", "apply", "record", "skip"])
    );
    host.write(&live, b"one\n");
    assert_eq!(class_of(&host, "~/.rc file"), "in sync"); // and looking recorded the baseline
    host.write(&live, b"one\nlocal\n");
    assert_eq!(class_of(&host, "~/.rc file"), "local edit");
    host.write(&live, b"one\n");
    host.write(&src, b"one\nrepo\n");
    assert_eq!(class_of(&host, "~/.rc file"), "repo change");
    host.write(&live, b"one\nlocal\n");
    assert_eq!(class_of(&host, "~/.rc file"), "both changed");
    std::fs::remove_file(&live).unwrap();
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "both changed");
    assert!(
        doc["items"][0]["why"]
            .as_str()
            .unwrap()
            .contains("deleted here")
    );
    host.write(&src, b"one\n");
    assert_eq!(class_of(&host, "~/.rc file"), "deleted locally");
    let seen = run(&host, &["--list"]);
    assert_eq!(
        seen.out,
        "deleted   ~/.rc file  (deleted here since the last deploy; the repo still has it)\n"
    );
}

#[test]
fn directory_entry_is_per_file() {
    let (host, conf, app) = a_directory("per-file");
    host.write(&app.join("unmanaged.txt"), b"mine\n"); // never deployed: not ours
    host.write(&app.join("nested/inner.txt"), b"edited\n"); // excluded: another entry's
    host.write(&app.join("sub dir/b file.kdl"), b"b edited\n");
    let doc = listed(&host);
    assert_eq!(doc["items"].as_array().unwrap().len(), 1, "{doc}");
    assert_eq!(
        doc["items"][0]["target"],
        "~/.config/app/sub dir/b file.kdl"
    );
    assert_eq!(doc["items"][0]["class"], "local edit");
    assert_eq!(doc["in_sync"], 1);
    let seen = run(
        &host,
        &["--record", "~/.config/app/sub dir/b file.kdl", "--yes"],
    );
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(text(&conf.join("sub dir/b file.kdl")), "b edited\n");
    // The rest of the source directory is untouched, and nothing unmanaged came in.
    assert!(!conf.join("unmanaged.txt").exists());
    assert_eq!(text(&conf.join(".vendor")), "provenance\n");
    assert_eq!(
        text(&conf.join("nested/inner.txt")),
        "owned by the nested entry\n"
    );
    assert_eq!(
        class_of(&host, "~/.config/app/sub dir/b file.kdl"),
        "in sync"
    );
    // The repo's file was backed up before it was overwritten.
    let sets = host.backup_sets();
    assert_eq!(sets.len(), 1);
    assert!(
        sets[0].1[0]
            .backup
            .replace('\\', "/")
            .contains("/repo/dotfiles/conf/sub dir/b file.kdl")
    );
    assert_eq!(std::fs::read(&sets[0].1[0].backup).unwrap(), b"b\n");
}

#[test]
fn apply_one_file_in_a_directory() {
    let (host, conf, app) = a_directory("apply-one");
    host.write(&app.join("a.toml"), b"a local\n");
    host.write(&conf.join("sub dir/b file.kdl"), b"b repo\n");
    let doc = listed(&host);
    let item = doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target"] == "~/.config/app/sub dir/b file.kdl")
        .unwrap();
    assert_eq!(item["class"], "repo change");
    assert_eq!(item["actions"][0], "apply");
    let seen = run(
        &host,
        &["--apply", "~/.config/app/sub dir/b file.kdl", "--yes"],
    );
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(calls(&host, "dot apply"), 0); // never the whole directory
    assert_eq!(text(&app.join("sub dir/b file.kdl")), "b repo\n");
    assert_eq!(text(&app.join("a.toml")), "a local\n"); // the sibling's edit survives
    let sets = host.backup_sets();
    assert_eq!(sets.len(), 1);
    let entry = &sets[0].1[0];
    assert_eq!(entry.why, ""); // reconcile's own backup: the person chose to overwrite
    assert_eq!(Path::new(&entry.original), app.join("sub dir/b file.kdl"));
    assert_eq!(std::fs::read(&entry.backup).unwrap(), b"b\n");
}

#[test]
fn removed_from_repo_and_deleted_locally() {
    let (host, conf, app) = a_directory("removed-deleted");
    std::fs::remove_file(conf.join("a.toml")).unwrap();
    assert_eq!(class_of(&host, "~/.config/app/a.toml"), "removed from repo");
    let seen = run(&host, &["--apply", "~/.config/app/a.toml", "--yes"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(!app.join("a.toml").exists());
    assert_eq!(host.backup_sets()[0].1.len(), 1); // the deleted copy is kept
    assert_eq!(
        std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
        b"a\n"
    );
    assert!(!run(&host, &["--list"]).out.contains("a.toml")); // forgotten
    std::fs::remove_file(app.join("sub dir/b file.kdl")).unwrap();
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "deleted locally");
    assert_eq!(
        doc["items"][0]["actions"],
        serde_json::json!(["apply", "record", "skip"])
    );
    let seen = run(
        &host,
        &["--record", "~/.config/app/sub dir/b file.kdl", "--yes"],
    );
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(!conf.join("sub dir/b file.kdl").exists());
    // The repo's copy that was deleted is in a backup set.
    let newest = &host.backup_sets()[0];
    assert_eq!(std::fs::read(&newest.1[0].backup).unwrap(), b"b\n");
}

fn ten_lines() -> String {
    (0..10).map(|n| format!("line {n}\n")).collect()
}

#[test]
fn merge_both_sides() {
    let body = ten_lines();
    let (host, src, live) = a_file(
        "merge",
        "~/.gitconfig",
        "dotfiles/gitconfig",
        body.as_bytes(),
    );
    host.write(&live, body.replace("line 1\n", "line 1 local\n").as_bytes());
    host.write(&src, body.replace("line 8\n", "line 8 repo\n").as_bytes());
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "both changed");
    assert_eq!(doc["items"][0]["actions"][0], "merge");
    let seen = run(&host, &["--merge", "~/.gitconfig", "--yes"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(!seen.out.contains("conflict"), "{seen:?}");
    let want = body
        .replace("line 1\n", "line 1 local\n")
        .replace("line 8\n", "line 8 repo\n");
    assert_eq!((text(&live), text(&src)), (want.clone(), want));
    assert_eq!(class_of(&host, "~/.gitconfig"), "in sync");
    // Both sides were backed up as they were before the merge.
    let mut kept: Vec<Vec<u8>> = host.backup_sets()[0]
        .1
        .iter()
        .map(|entry| std::fs::read(&entry.backup).unwrap())
        .collect();
    kept.sort();
    let mut before = vec![
        body.replace("line 1\n", "line 1 local\n").into_bytes(),
        body.replace("line 8\n", "line 8 repo\n").into_bytes(),
    ];
    before.sort();
    assert_eq!(kept, before);
}

#[test]
fn merge_conflict_never_writes_markers_unattended() {
    let (host, src, live) = a_file(
        "conflict",
        "~/.gitconfig",
        "dotfiles/gitconfig",
        b"a\nb\nc\n",
    );
    host.write(&live, b"a\nLIVE\nc\n");
    host.write(&src, b"a\nREPO\nc\n");
    // The command line refuses to resolve conflicts without a terminal, even with --yes.
    let seen = run(&host, &["--merge", live.to_str().unwrap(), "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.out.contains("1 conflict(s)"), "{seen:?}");
    assert!(
        seen.err
            .contains("the merge has conflicts; run ws reconcile in a terminal"),
        "{seen:?}"
    );
    assert_eq!(text(&live), "a\nLIVE\nc\n");
    assert_eq!(text(&src), "a\nREPO\nc\n");
    assert!(host.backup_sets().is_empty());
}

#[test]
fn a_file_changed_between_planning_and_execution() {
    // An editor's auto-save while the prompt waits: the plan would record the old edit.
    let (host, src, live) = a_file("stale-record", "~/.rc", "dotfiles/rc", b"one\n");
    host.write(&live, b"one\nlocal\n");
    let seen = prompted(rec(&host, &["--record", "~/.rc"]), Some("y\n"), || {
        host.write(&live, b"one\nlocal\nsaved while the prompt waited\n")
    });
    refused_as_stale(&host, &seen);
    assert!(seen.err.contains("~/.rc"), "{seen:?}");
    assert_eq!(text(&src), "one\n");
    assert_eq!(text(&live), "one\nlocal\nsaved while the prompt waited\n");
    // The baseline is untouched too: it is still a local edit against "one".
    assert_eq!(class_of(&host, "~/.rc"), "local edit");
}

#[cfg(unix)]
#[test]
fn every_file_a_plan_reads_is_checked() {
    use std::os::unix::fs::PermissionsExt;
    type Change = fn(&Path, &Path);
    let changes: [(&str, Change); 5] = [
        ("the live file rewritten", |live, _| {
            std::fs::write(live, "b\nnew\n").unwrap()
        }),
        ("the live file deleted", |live, _| {
            std::fs::remove_file(live).unwrap()
        }),
        ("the live file's mode", |live, _| {
            std::fs::set_permissions(live, std::fs::Permissions::from_mode(0o755)).unwrap()
        }),
        ("the source rewritten", |_, src| {
            std::fs::write(src, "b repo, again\n").unwrap()
        }),
        ("the source deleted", |_, src| {
            std::fs::remove_file(src).unwrap()
        }),
    ];
    for (n, (what, change)) in changes.into_iter().enumerate() {
        let (host, conf, app) = a_directory(&format!("every-dep-{n}"));
        let (live, src) = (
            app.join("sub dir/b file.kdl"),
            conf.join("sub dir/b file.kdl"),
        );
        host.write(&src, b"b repo\n");
        let mut before = None;
        let seen = prompted(
            rec(&host, &["--apply", "~/.config/app/sub dir/b file.kdl"]),
            Some("y\n"),
            || {
                change(&live, &src);
                before = Some(std::fs::read(&live).ok());
            },
        );
        refused_as_stale(&host, &seen);
        assert_eq!(std::fs::read(&live).ok(), before.unwrap(), "{what}");
    }
}

#[test]
fn a_file_created_while_the_prompt_waits() {
    let host = Host::new("rec-created");
    host.write(&host.repo().join("dotfiles/conf/a.toml"), b"a\n");
    host.entries(&[("~/.config/app", "dotfiles/conf", "copy", "missing")], "");
    assert_eq!(class_of(&host, "~/.config/app/a.toml"), "not deployed");
    let live = host.home().join(".config/app/a.toml");
    let seen = prompted(
        rec(&host, &["--apply", "~/.config/app/a.toml"]),
        Some("y\n"),
        || host.write(&live, b"made meanwhile\n"),
    );
    refused_as_stale(&host, &seen);
    assert_eq!(text(&live), "made meanwhile\n");
}

const TEMPLATE_DIFF: &str = "dotfile differs: ~/.zshrc\n--- ~/.zshrc (current)\n+++ src (desired)\n@@ -1,3 +1,2 @@\n # me\n alias a=b\n-alias local=1\n";

#[test]
fn a_template_changed_before_mise_applies_it() {
    let host = a_template(
        "template-stale",
        b"# me\nalias a=b\nalias local=1\n",
        TEMPLATE_DIFF,
    );
    let seen = prompted(rec(&host, &["--apply", "~/.zshrc"]), Some("y\n"), || {
        host.write(
            &host.repo().join("dotfiles/zshrc.tera"),
            b"# {{ vars.name }}\nalias a=c\n",
        )
    });
    assert!(seen.out.contains("runs: mise -C"), "{seen:?}"); // mise renders it, not ws
    refused_as_stale(&host, &seen);
    assert_eq!(calls(&host, "dot apply"), 0);
}

#[test]
fn a_template_whose_render_changed_before_mise_applies_it() {
    // The template file is as it was; a variable it uses is not, so mise's render moved.
    let host = a_template(
        "render-stale",
        b"# me\nalias a=b\nalias local=1\n",
        TEMPLATE_DIFF,
    );
    let seen = prompted(rec(&host, &["--apply", "~/.zshrc"]), Some("y\n"), || {
        host.write(
            &host.dir.join("diff.txt"),
            b"--- a\n+++ b\n@@ -1,3 +1,2 @@\n-# me\n+# someone else\n alias a=b\n-alias local=1\n",
        )
    });
    refused_as_stale(&host, &seen);
    assert!(
        seen.err.contains("what mise renders for ~/.zshrc"),
        "{seen:?}"
    );
    assert_eq!(calls(&host, "dot apply"), 0);
}

#[test]
fn an_edit_during_the_confirmation_is_caught() {
    let (host, _conf, app) = a_directory("during-confirm");
    host.write(&app.join("a.toml"), b"a local\n");
    let seen = prompted(
        rec(&host, &["--apply", "~/.config/app/a.toml"]),
        Some("y\n"),
        || host.write(&app.join("a.toml"), b"a local, saved again\n"),
    );
    refused_as_stale(&host, &seen);
    assert_eq!(text(&app.join("a.toml")), "a local, saved again\n");
}

#[test]
fn the_backup_is_what_was_checked() {
    let (host, _conf, app) = a_directory("backup-checked");
    host.write(&app.join("a.toml"), b"a local\r\n\xff");
    let seen = run(&host, &["--apply", "~/.config/app/a.toml", "--yes"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    let sets = host.backup_sets();
    assert_eq!(
        std::fs::read(&sets[0].1[0].backup).unwrap(),
        b"a local\r\n\xff"
    );
    assert_eq!(text(&app.join("a.toml")), "a\n");
    assert!(seen.out.contains("  backup: "), "{seen:?}");
    assert!(seen.out.contains("    restore: "), "{seen:?}");
}

#[test]
fn template_rendered_from_mises_diff() {
    let diff = "dotfile differs: ~/.zshrc\n  content differs: src -> ~/.zshrc\n--- ~/.zshrc (current)\n+++ src (desired)\n@@ -1,3 +1,2 @@\n # me\n alias a=b\n-alias local=1\n";
    let host = a_template("template-render", b"# me\nalias a=b\nalias local=1\n", diff);
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "no baseline");
    assert_eq!(doc["items"][0]["mode"], "template");
    // A rendered file never goes over its template: record is not offered, and refused.
    assert_eq!(
        doc["items"][0]["actions"],
        serde_json::json!(["edit", "apply", "skip"])
    );
    let seen = run(&host, &["--record", "~/.zshrc", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.out.contains("never copied over its template"),
        "{seen:?}"
    );
    assert_eq!(
        text(&host.repo().join("dotfiles/zshrc.tera")),
        "# {{ vars.name }}\nalias a=b\n"
    );
    assert_eq!(
        text(&host.home().join(".zshrc")),
        "# me\nalias a=b\nalias local=1\n"
    );
    assert!(host.backup_sets().is_empty());
    // Apply hands the entry to mise, with the live file backed up first and the hook told.
    let mut command = rec(&host, &["--apply", "~/.zshrc", "--yes"]);
    command.env("WSFAKE_RECORD_ENV", "WS_BACKED_UP");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains("-alias local=1"), "{seen:?}");
    let home = host.home().display().to_string();
    let call = std::fs::read_to_string(host.dir.join("mise.calls"))
        .unwrap()
        .lines()
        .find(|line| line.contains("\tapply\t"))
        .unwrap()
        .to_string();
    assert_eq!(
        call.split('\t').collect::<Vec<_>>(),
        [
            "-C",
            &home,
            "dot",
            "apply",
            "--force",
            "--yes",
            "--",
            "~/.zshrc",
            "WS_BACKED_UP=1"
        ]
    );
    assert_eq!(
        std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
        b"# me\nalias a=b\nalias local=1\n"
    );
}

#[test]
fn template_merge_keeps_the_template() {
    let host = Host::new("rec-template-merge");
    let (tera, live) = (
        host.repo().join("dotfiles/zshrc.tera"),
        host.home().join(".zshrc"),
    );
    host.write(&tera, b"# {{ vars.name }}\nalias a=b\n");
    // Deployed and recorded as rendered.
    host.write(&live, b"# me\nalias a=b\nx\ny\nz\n");
    host.entries(
        &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "applied")],
        "",
    );
    assert_eq!(host.baseline("record").code, 0);
    host.write(&live, b"# me\nalias a=b\nx\ny\nz\nlocal\n");
    host.write(
        &host.dir.join("diff.txt"),
        b"--- ~/.zshrc (current)\n+++ src (desired)\n@@ -1,6 +1,5 @@\n # me\n-alias a=b\n+alias a=c\n x\n y\n z\n-local\n",
    );
    host.entries(
        &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs")],
        "",
    );
    assert_eq!(class_of(&host, "~/.zshrc"), "both changed");
    let seen = run(&host, &["--merge", "~/.zshrc", "--yes"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(text(&live), "# me\nalias a=c\nx\ny\nz\nlocal\n");
    assert_eq!(text(&tera), "# {{ vars.name }}\nalias a=b\n"); // never written
    let kept: Vec<String> = host.backup_sets()[0]
        .1
        .iter()
        .map(|e| e.original.clone())
        .collect();
    assert_eq!(kept, [live.to_str().unwrap()]);
}

#[test]
fn unrenderable_template_is_said_not_guessed() {
    let host = a_template(
        "template-unknown",
        b"something\n",
        "--- a\n+++ b\n@@ -1,1 +1,1 @@\n-not what is live\n+x\n",
    );
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "can't render");
    assert_eq!(
        doc["items"][0]["actions"],
        serde_json::json!(["edit", "apply", "skip"])
    );
    assert!(
        doc["items"][0]["why"]
            .as_str()
            .unwrap()
            .contains("didn't apply to the live file")
    );
    // And a merge is refused: nothing is merged against a render nobody can see.
    let seen = run(&host, &["--merge", "~/.zshrc", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.out.contains("can't merge"), "{seen:?}");
}

#[cfg(unix)]
#[test]
fn store_and_backups_are_private() {
    use std::os::unix::fs::PermissionsExt;
    // Backups copy files such as ~/.ssh/config: nothing in the store is readable by others,
    // and the restore command puts the original's mode back.
    let (host, _src, live) = a_file(
        "private",
        "~/.local/bin/tool",
        "dotfiles/tool",
        b"#!/bin/sh\n",
    );
    std::fs::set_permissions(&live, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(
        host.repo().join("dotfiles/tool"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    host.write(&live, b"#!/bin/sh\necho local\n");
    std::fs::set_permissions(&live, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        run(&host, &["--apply", "~/.local/bin/tool", "--yes"]).code,
        0
    );
    fn readable(dir: &Path, out: &mut Vec<PathBuf>) {
        if std::fs::metadata(dir).unwrap().permissions().mode() & 0o077 != 0 {
            out.push(dir.to_path_buf());
        }
        if dir.is_dir() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                readable(&entry.path(), out);
            }
        }
    }
    let mut open = Vec::new();
    readable(&host.state().join("dotfiles"), &mut open);
    assert_eq!(open, Vec::<PathBuf>::new());
    let seen = run(&host, &["--backups"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    let hint = seen
        .out
        .lines()
        .find(|line| line.trim_start().starts_with("cp -- "))
        .unwrap();
    assert!(hint.contains("&& chmod 0755 -- "), "{hint}");
    std::fs::remove_file(&live).unwrap();
    assert!(
        Command::new("sh")
            .args(["-c", hint])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(text(&live), "#!/bin/sh\necho local\n");
    assert_eq!(
        std::fs::metadata(&live).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[cfg(unix)]
#[test]
fn a_readable_store_is_tightened() {
    use std::os::unix::fs::PermissionsExt;
    // What an older ws wrote: 0755 directories, 0644 copies, a MANIFEST without modes.
    let host = Host::new("rec-tighten");
    let root = host.state().join("dotfiles");
    let set = root.join("backups/20260101-000000-pre-apply");
    host.write(
        &root.join("baseline.json"),
        b"{\"version\": 1, \"files\": {}}",
    );
    host.write(&root.join("blobs/abc"), b"Host x\n");
    host.write(&set.join("home/.ssh/config"), b"Host x\n");
    host.write(
        &set.join("MANIFEST.tsv"),
        format!(
            "{}/.ssh/config\t{}/home/.ssh/config\tlocal edit\n",
            host.home().display(),
            set.display()
        )
        .as_bytes(),
    );
    let seen = run(&host, &["--backups"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.out.contains(".ssh/config  (local edit)\n    cp -- "),
        "{seen:?}"
    );
    assert!(!seen.out.contains("chmod"), "{seen:?}"); // no mode was recorded
    for path in [
        root.clone(),
        root.join("blobs/abc"),
        set.join("home/.ssh/config"),
        set.clone(),
    ] {
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
            0,
            "{}",
            path.display()
        );
    }
}

#[test]
fn cancelled_picker_changes_nothing() {
    let host = Host::new("rec-cancelled");
    host.write(&host.repo().join("dotfiles/rc"), b"repo\n");
    host.write(&host.home().join(".rc"), b"live\n");
    host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
    // An fzf that is cancelled at once (exit 130).
    #[cfg(unix)]
    std::os::unix::fs::symlink(host::FAKE, host.dir.join("bin/fzf")).unwrap();
    #[cfg(not(unix))]
    std::fs::copy(host::FAKE, host.dir.join("bin/fzf.exe")).unwrap();
    std::fs::write(host.dir.join("fzf.exit"), "130").unwrap();
    let mut command = rec(&host, &[]);
    command
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(calls(&host, "dot apply") + calls(&host, "dot add"), 0);
    // The picker was given ids and display text, and a preview command that names no file.
    let asked = std::fs::read_to_string(host.dir.join("fzf.calls")).unwrap();
    assert!(asked.contains("--with-nth\t2.."), "{asked}");
    assert!(asked.contains("_preview"), "{asked}");
    assert_eq!(text(&host.home().join(".rc")), "live\n");
    assert_eq!(text(&host.repo().join("dotfiles/rc")), "repo\n");
    assert!(host.backup_sets().is_empty());
}

// --- rules pinned by name -----------------------------------------------------------------

#[test]
fn never_copies_a_render_over_a_tera() {
    // Every action, on a template in every state the model gives it: the .tera is untouched.
    for (n, (live, diff)) in [
        (&b"# me\nalias a=b\nalias local=1\n"[..], TEMPLATE_DIFF),
        (
            b"something\n",
            "--- a\n+++ b\n@@ -1,1 +1,1 @@\n-not what is live\n+x\n",
        ),
        (
            b"# me\ncaf\xe9\n",
            "dotfile differs: ~/.zshrc\n  content differs: a -> b\n  binary content differs\n",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let host = a_template(&format!("never-tera-{n}"), live, diff);
        let tera = host.repo().join("dotfiles/zshrc.tera");
        for action in ["--record", "--apply", "--merge"] {
            let _ = run(&host, &[action, "~/.zshrc", "--yes"]);
            assert_eq!(
                text(&tera),
                "# {{ vars.name }}\nalias a=b\n",
                "{action} #{n}"
            );
        }
        assert!(
            tree(&host.repo())
                .keys()
                .all(|path| !path.contains(".ws-tmp"))
        );
    }
}

#[test]
fn never_dot_adds_a_directory_or_anything_else() {
    let (host, _conf, app) = a_directory("never-add");
    host.write(&app.join("a.toml"), b"a local\n");
    host.write(&app.join("sub dir/b file.kdl"), b"b local\n");
    // Naming the entry acts on each of its files, one at a time, by ws itself.
    let seen = run(&host, &["--record", "~/.config/app", "--yes"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(seen.out.matches("done: record").count(), 2, "{seen:?}");
    assert_eq!(calls(&host, "dot add"), 0);
    assert_eq!(calls(&host, "dot apply"), 0);
}

#[test]
fn never_imports_a_file_only_the_live_directory_has() {
    let (host, conf, app) = a_directory("never-import");
    host.write(&app.join("mine.kdl"), b"unmanaged\n");
    host.write(&app.join("sub dir/also mine"), b"unmanaged\n");
    host.write(&app.join("a.toml"), b"a local\n");
    assert_eq!(listed(&host)["items"].as_array().unwrap().len(), 1);
    for action in ["--record", "--apply", "--merge"] {
        let seen = run(&host, &[action, "~/.config/app/mine.kdl", "--yes"]);
        assert_eq!(seen.code, 1, "{seen:?}");
        assert!(
            seen.err
                .contains(&format!("nothing to {} for", &action[2..])),
            "{seen:?}"
        );
    }
    assert_eq!(run(&host, &["--record", "~/.config/app", "--yes"]).code, 0);
    assert!(!conf.join("mine.kdl").exists());
    assert!(!conf.join("sub dir/also mine").exists());
    assert_eq!(text(&app.join("mine.kdl")), "unmanaged\n");
}

// --- protection and failure ---------------------------------------------------------------

#[test]
fn a_backup_that_fails_writes_nothing() {
    for (n, action) in ["--record", "--apply"].into_iter().enumerate() {
        let (host, conf, app) = a_directory(&format!("backup-fails-{n}"));
        host.write(&app.join("a.toml"), b"a local\n");
        host.break_backups();
        let (repo_before, home_before) = (tree(&host.repo()), tree(&host.home()));
        let seen = run(&host, &[action, "~/.config/app/a.toml", "--yes"]);
        assert_eq!(seen.code, 1, "{seen:?}");
        assert!(
            seen.err.contains("nothing written: couldn't back up"),
            "{seen:?}"
        );
        assert_eq!(tree(&host.repo()), repo_before);
        assert_eq!(tree(&host.home()), home_before);
        assert_eq!(text(&conf.join("a.toml")), "a\n");
        assert_eq!(class_of(&host, "~/.config/app/a.toml"), "local edit"); // baseline as it was
    }
}

#[test]
fn a_mise_apply_that_fails_says_so_and_points_at_the_backup() {
    let (host, _src, live) = a_file("mise-fails", "~/.rc", "dotfiles/rc", b"one\n");
    host.write(&live, b"one\nlocal\n");
    std::fs::write(host.dir.join("extra.rules"), "dot apply\t\t4\n").unwrap();
    host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
    let seen = run(&host, &["--apply", "~/.rc", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.err.contains("mise dot apply failed (exit 4)"),
        "{seen:?}"
    );
    assert!(seen.out.contains("    restore: "), "{seen:?}");
    assert_eq!(
        std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
        b"one\nlocal\n"
    );
    assert_eq!(class_of(&host, "~/.rc"), "local edit"); // the baseline did not move
}

#[test]
fn the_baseline_changing_before_a_merge_stops_it() {
    let body = ten_lines();
    let (host, src, live) = a_file(
        "merge-base",
        "~/.gitconfig",
        "dotfiles/gitconfig",
        body.as_bytes(),
    );
    host.write(&live, body.replace("line 1\n", "line 1 local\n").as_bytes());
    host.write(&src, body.replace("line 8\n", "line 8 repo\n").as_bytes());
    let seen = prompted(
        rec(&host, &["--merge", "~/.gitconfig"]),
        Some("y\n"),
        || std::fs::remove_file(host.state().join("dotfiles/baseline.json")).unwrap(),
    );
    refused_as_stale(&host, &seen);
    assert!(
        seen.err.contains("the baseline of ~/.gitconfig"),
        "{seen:?}"
    );
    assert_eq!(text(&src), body.replace("line 8\n", "line 8 repo\n"));
}

#[test]
fn without_a_baseline_a_merge_is_refused_and_binary_content_is_never_merged() {
    let host = Host::new("rec-no-base");
    host.write(&host.repo().join("dotfiles/rc"), b"repo\n");
    host.write(&host.home().join(".rc"), b"live\n");
    host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
    let seen = run(&host, &["--merge", "~/.rc", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.out
            .contains("can't merge: it needs the live file, the repo's version, the baseline")
    );
    assert_eq!(text(&host.home().join(".rc")), "live\n");
    // Binary on one side: merge is not offered.
    let (host, src, live) = a_file("binary", "~/.bin", "dotfiles/bin", b"a\nb\n");
    host.write(&live, b"a\n\x00live\n");
    host.write(&src, b"a\nrepo\n");
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "both changed");
    assert_eq!(
        doc["items"][0]["actions"],
        serde_json::json!(["edit", "apply", "record", "skip"])
    );
}

#[test]
fn no_and_no_terminal_change_nothing() {
    let (host, src, live) = a_file("declined", "~/.rc", "dotfiles/rc", b"one\n");
    host.write(&live, b"one\nlocal\n");
    for answer in [Some("n\n"), Some("\n"), None] {
        let seen = prompted(rec(&host, &["--record", "~/.rc"]), answer, || {});
        assert_eq!(seen.code, 0, "{seen:?}");
        assert!(seen.out.contains("nothing changed"), "{seen:?}");
    }
    // Without a terminal and without --yes, nobody can be asked: nothing changes.
    let seen = run(&host, &["--record", "~/.rc"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains("nothing changed"), "{seen:?}");
    assert_eq!(text(&src), "one\n");
    assert!(host.backup_sets().is_empty());
    // And with neither flags nor a terminal it only lists.
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.err.contains("(not a terminal: listing only"),
        "{seen:?}"
    );
    assert!(seen.out.starts_with("local     ~/.rc  ("), "{seen:?}");
}

#[test]
fn a_path_can_be_spelt_five_ways() {
    let (host, _src, live) = a_file("spellings", "~/.rc", "dotfiles/rc", b"one\n");
    host.write(&live, b"one\nlocal\n");
    for spec in ["~/.rc", ".rc", live.to_str().unwrap(), "~/.rc/"] {
        let seen = run(&host, &["--record", spec]);
        assert!(
            seen.out.contains("writes the live content to"),
            "{spec}: {seen:?}"
        );
    }
    // Relative to the working directory.
    let mut command = rec(&host, &["--record", "./.rc"]);
    command.current_dir(host.home());
    let seen = Seen::of(command.output().unwrap());
    assert!(seen.out.contains("writes the live content to"), "{seen:?}");
    let seen = run(&host, &["--record", "~/.other"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert_eq!(seen.err, "ws: nothing to record for ~/.other\n");
}

#[test]
fn the_command_line_errors_are_argparses() {
    let host = Host::new("rec-args");
    let seen = run(&host, &["-h"]);
    assert_eq!(seen.code, 0);
    assert!(
        seen.out
            .starts_with("usage: ws reconcile [-h] [--list] [--json]"),
        "{seen:?}"
    );
    assert!(
        seen.out
            .contains("  --backups             list the backups and how to restore each file\n")
    );
    for (args, problem) in [
        (
            &["--record"][..],
            "argument --record: expected at least one argument",
        ),
        (&["nonsense"], "unrecognized arguments: nonsense"),
    ] {
        let seen = run(&host, args);
        assert_eq!(seen.code, 2, "{seen:?}");
        assert!(seen.err.starts_with("usage: ws reconcile"), "{seen:?}");
        assert!(
            seen.err
                .ends_with(&format!("ws reconcile: error: {problem}\n")),
            "{seen:?}"
        );
    }
    assert_eq!(calls(&host, ""), 0);
}

#[test]
fn a_model_that_cannot_be_built_changes_nothing() {
    let (host, _src, live) = a_file("no-model", "~/.rc", "dotfiles/rc", b"one\n");
    host.write(&live, b"one\nlocal\n");
    host.mise_says("template error", 1);
    for args in [
        &["--list"][..],
        &["--json"],
        &["--record", "~/.rc", "--yes"],
        &["--apply", "~/.rc", "--yes"],
    ] {
        let seen = run(&host, args);
        assert_eq!(seen.code, 1, "{seen:?}");
        assert_eq!(seen.err, "ws: template error\n");
        assert_eq!(seen.out, "");
    }
    assert_eq!(text(&live), "one\nlocal\n");
}

#[test]
fn an_older_binary_refuses() {
    let (host, _src, live) = a_file("older", "~/.rc", "dotfiles/rc", b"one\n");
    host.write(&live, b"one\nlocal\n");
    std::fs::write(
        host.repo().join("config.toml"),
        "[tools]\n\"github:ArrushC/workstation\" = { version = \"99.0.0\", version_prefix = \"ws-v\" }\n",
    )
    .unwrap();
    let mut command = rec(&host, &["--record", "~/.rc", "--yes"]);
    command.env("WS_ASSUME_RELEASE", "1");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.err
            .contains("is older than this checkout's pin 99.0.0"),
        "{seen:?}"
    );
    assert_eq!(text(&host.repo().join("dotfiles/rc")), "one\n");
}

/// A stand-in editor: a shell script that does `body` with the file as `$1`.
#[cfg(unix)]
fn editor(host: &Host, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = host.dir.join("editor.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

#[cfg(unix)]
#[test]
fn a_conflict_is_written_only_as_a_person_resolved_it() {
    let (host, src, live) = a_file(
        "resolve",
        "~/.gitconfig",
        "dotfiles/gitconfig",
        b"a\nb\nc\n",
    );
    host.write(&live, b"a\nLIVE\nc\n");
    host.write(&src, b"a\nREPO\nc\n");
    // The editor leaves the markers in: asked whether to edit again; "n" aborts the merge.
    let mut command = rec(&host, &["--merge", "~/.gitconfig"]);
    command.env("WS_EDITOR", editor(&host, "grep -q '^<<<<<<<' \"$1\""));
    let seen = prompted(command, Some("n\n"), || {});
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.out.contains("Conflict markers are still in the file."),
        "{seen:?}"
    );
    assert_eq!(
        (text(&live), text(&src)),
        ("a\nLIVE\nc\n".to_string(), "a\nREPO\nc\n".to_string())
    );
    assert!(host.backup_sets().is_empty());
    // The editor resolves it: what was saved is what is written, to both sides, after a yes.
    let mut command = rec(&host, &["--merge", "~/.gitconfig"]);
    command.env(
        "WS_EDITOR",
        editor(&host, "printf 'a\\nBOTH\\nc\\n' > \"$1\""),
    );
    let seen = prompted(command, Some("y\n"), || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(
        (text(&live), text(&src)),
        ("a\nBOTH\nc\n".to_string(), "a\nBOTH\nc\n".to_string())
    );
    for (_, data) in tree(&host.home()).into_iter().chain(tree(&host.repo())) {
        assert!(!data.starts_with(b"<<<<<<<") && !data.windows(9).any(|w| w == b"\n<<<<<<< "));
    }
    assert_eq!(host.backup_sets()[0].1.len(), 2);
}

// --- found in review ----------------------------------------------------------------------

#[test]
fn record_never_deletes_a_source_that_was_never_deployed() {
    // In the repo, not here, no baseline: a new file pulled in, or a new host. "Record" has
    // nothing of this home's to record, and deleting the source would be a guess.
    let (host, conf, _app) = a_directory("record-undeployed");
    host.write(&conf.join("new-file"), b"pulled in\n");
    let doc = listed(&host);
    assert_eq!(doc["items"][0]["class"], "not deployed");
    assert_eq!(
        doc["items"][0]["actions"],
        serde_json::json!(["apply", "skip"])
    );
    for spec in ["~/.config/app", "~/.config/app/new-file"] {
        let seen = run(&host, &["--record", spec, "--yes"]);
        assert_eq!(seen.code, 1, "{seen:?}");
        assert!(seen.out.contains("isn't here to record"), "{seen:?}");
        assert_eq!(text(&conf.join("new-file")), "pulled in\n");
    }
    assert!(host.backup_sets().is_empty());
}

#[cfg(unix)]
#[test]
fn a_save_while_mise_renders_is_caught() {
    use std::os::unix::fs::PermissionsExt;
    // The files are read last, after mise has been asked for its render again: a save made
    // while mise ran must stop the plan, not be overwritten with only older bytes kept.
    let host = Host::new("rec-save-during-render");
    let (tera, live) = (
        host.repo().join("dotfiles/zshrc.tera"),
        host.home().join(".zshrc"),
    );
    host.write(&tera, b"# {{ vars.name }}\nalias a=b\n");
    host.write(&live, b"# me\nalias a=b\nx\ny\nz\n");
    host.entries(
        &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "applied")],
        "",
    );
    assert_eq!(host.baseline("record").code, 0);
    host.write(&live, b"# me\nalias a=b\nx\ny\nz\nlocal\n");
    host.write(
        &host.dir.join("diff.txt"),
        b"--- a\n+++ b\n@@ -1,6 +1,5 @@\n # me\n-alias a=b\n+alias a=c\n x\n y\n z\n-local\n",
    );
    host.entries(
        &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs")],
        "",
    );
    // A mise that, the second time it is asked for the diff, saves over the live file as an
    // editor would while it works.
    let mise = host.dir.join("bin/mise");
    std::fs::remove_file(&mise).unwrap();
    std::fs::write(
        &mise,
        "#!/bin/sh\ncase \"$*\" in\n  *'dot status --json'*) cat \"$WSFAKE_DIR/status.json\" ;;\n  *'dot diff'*)\n    n=$(cat \"$WSFAKE_DIR/asked\" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > \"$WSFAKE_DIR/asked\"\n    cat \"$WSFAKE_DIR/diff.txt\"\n    [ $n -ge 2 ] && printf 'saved while mise was rendering\\n' >> \"$HOME/.zshrc\" ;;\n  *'dot apply'*) echo applied >> \"$WSFAKE_DIR/applied\" ;;\nesac\nexit 0\n",
    )
    .unwrap();
    std::fs::set_permissions(&mise, std::fs::Permissions::from_mode(0o755)).unwrap();
    let seen = run(&host, &["--merge", "~/.zshrc", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains(STALE), "{seen:?}");
    assert_eq!(
        text(&live),
        "# me\nalias a=b\nx\ny\nz\nlocal\nsaved while mise was rendering\n"
    );
    assert!(host.backup_sets().is_empty());
    assert_eq!(text(&tera), "# {{ vars.name }}\nalias a=b\n");
}

#[cfg(unix)]
#[test]
fn an_editor_that_fails_aborts_the_merge() {
    let (host, src, live) = a_file(
        "editor-fails",
        "~/.gitconfig",
        "dotfiles/gitconfig",
        b"a\nb\nc\n",
    );
    host.write(&live, b"a\nLIVE\nc\n");
    host.write(&src, b"a\nREPO\nc\n");
    // It writes half a file and dies. With --yes nothing else would stand in the way.
    let mut command = rec(&host, &["--merge", "~/.gitconfig", "--yes"]);
    command
        .env("WS_EDITOR", editor(&host, "printf 'a\\n' > \"$1\"; exit 1"))
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains("the editor ended in failure"), "{seen:?}");
    assert_eq!(
        (text(&live), text(&src)),
        ("a\nLIVE\nc\n".to_string(), "a\nREPO\nc\n".to_string())
    );
    assert!(host.backup_sets().is_empty());
}

#[cfg(unix)]
#[test]
fn a_half_resolved_conflict_in_a_crlf_file_is_not_written() {
    let (host, src, live) = a_file(
        "crlf-markers",
        "~/.rc",
        "dotfiles/rc",
        b"one\r\ntwo\r\nthree\r\n",
    );
    host.write(&live, b"one\r\nLIVE\r\nthree\r\n");
    host.write(&src, b"one\r\nREPO\r\nthree\r\n");
    // The editor removes the labelled marker lines and leaves the separator.
    let mut command = rec(&host, &["--merge", "~/.rc", "--yes"]);
    command.env("WS_EDITOR", editor(&host, "grep -v -e '^<<<<<<<' -e '^>>>>>>>' -e '^|||||||' \"$1\" > \"$1.t\"; mv \"$1.t\" \"$1\""));
    let seen = prompted(command, Some("n\n"), || {});
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.out.contains("Conflict markers are still in the file."),
        "{seen:?}"
    );
    assert_eq!(std::fs::read(&live).unwrap(), b"one\r\nLIVE\r\nthree\r\n");
    assert_eq!(std::fs::read(&src).unwrap(), b"one\r\nREPO\r\nthree\r\n");
}

#[test]
fn a_baseline_key_never_leads_outside_its_entry() {
    // A damaged or planted index: a key under the entry's name that climbs out of it.
    let (host, _conf, app) = a_directory("key-escape");
    host.write(
        &host.home().join(".ssh/authorized_keys"),
        b"ssh-ed25519 mine\n",
    );
    let index = host.state().join("dotfiles/baseline.json");
    let mut doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    let record = doc["files"][".config/app/a.toml"].clone();
    for key in [
        ".config/app/../../.ssh/authorized_keys",
        ".config/app/./a.toml",
        ".config/app//a.toml",
    ] {
        doc["files"][key] = record.clone();
    }
    std::fs::write(&index, doc.to_string()).unwrap();
    host.write(&app.join("a.toml"), b"a local\n");
    let listed = listed(&host);
    let targets: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["target"].as_str().unwrap())
        .collect();
    assert_eq!(targets, ["~/.config/app/a.toml"]);
    for action in ["--record", "--apply"] {
        let _ = run(&host, &[action, "~/.config/app", "--yes"]);
    }
    assert!(!host.repo().join(".ssh").exists());
    assert!(!host.repo().join("dotfiles/.ssh").exists());
    assert_eq!(
        text(&host.home().join(".ssh/authorized_keys")),
        "ssh-ed25519 mine\n"
    );
}

#[test]
fn one_path_names_one_file() {
    // `a.toml` is a file in the working directory and also another file's baseline key.
    let (host, conf, app) = a_directory("one-meaning");
    host.write(&host.repo().join("dotfiles/top"), b"top\n");
    host.write(&host.home().join("a.toml"), b"top\n");
    let both = [APP, ("~/a.toml", "dotfiles/top", "copy", "applied")];
    host.entries(&both, DIR_EXCLUDE);
    assert_eq!(host.baseline("record").code, 0);
    host.write(&app.join("a.toml"), b"a local\n");
    host.write(&host.home().join("a.toml"), b"top local\n");
    let mut command = rec(&host, &["--record", "a.toml", "--yes"]);
    command.current_dir(&app);
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(seen.out.matches("done: record").count(), 1, "{seen:?}");
    assert_eq!(text(&conf.join("a.toml")), "a local\n");
    assert_eq!(text(&host.repo().join("dotfiles/top")), "top\n");
    // From elsewhere the same word is the key.
    let seen = run(&host, &["--record", "a.toml", "--yes"]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(text(&host.repo().join("dotfiles/top")), "top local\n");
}

#[cfg(unix)]
#[test]
fn a_live_symlink_is_never_replaced_by_a_file() {
    let (host, _conf, app) = a_directory("symlink");
    let real = host.home().join("elsewhere/real.toml");
    host.write(&real, b"a local\n");
    std::fs::remove_file(app.join("a.toml")).unwrap();
    std::os::unix::fs::symlink(&real, app.join("a.toml")).unwrap();
    assert_eq!(class_of(&host, "~/.config/app/a.toml"), "local edit");
    let seen = run(&host, &["--apply", "~/.config/app/a.toml", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains("is a symbolic link"), "{seen:?}");
    assert!(app.join("a.toml").symlink_metadata().unwrap().is_symlink());
    assert_eq!(text(&real), "a local\n");
    assert!(host.backup_sets().is_empty());
}

#[cfg(unix)]
#[test]
fn a_second_write_that_fails_says_what_was_already_written() {
    use std::os::unix::fs::PermissionsExt;
    let body = ten_lines();
    let (host, src, live) = a_file("second-write", "~/ro/rc", "dotfiles/rc", body.as_bytes());
    host.write(&live, body.replace("line 1\n", "line 1 local\n").as_bytes());
    host.write(&src, body.replace("line 8\n", "line 8 repo\n").as_bytes());
    let dir = live.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let writable = std::fs::write(dir.join("probe"), b"").is_ok(); // root writes anywhere
    let seen = run(&host, &["--merge", "~/ro/rc", "--yes"]);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        return;
    }
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.err.contains("stopped: couldn't write ~/ro/rc ("),
        "{seen:?}"
    );
    assert!(
        seen.err
            .contains("Already written: ~/.config/mise/dotfiles/rc."),
        "{seen:?}"
    );
    assert!(seen.out.contains("    restore: "), "{seen:?}");
    assert_eq!(host.backup_sets()[0].1.len(), 2); // both sides, as they were
}

// --- checked again after the backups, and what mise is asked to apply ----------------------

#[test]
fn a_live_file_saved_while_the_backup_is_written_stops_it() {
    let (host, _conf, app) = a_directory("live-after-backup");
    let live = app.join("a.toml");
    host.write(&live, b"a local\n");
    let mut command = rec(&host, &["--apply", "~/.config/app/a.toml", "--yes"]);
    command.env("WS_DEBUG_EDIT_AFTER_BACKUP", &live);
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.err
            .contains("~/.config/app/a.toml changed while the backup was being written"),
        "{seen:?}"
    );
    assert_eq!(text(&live), "saved while the backup was written\n"); // not overwritten
    // The copy that was taken is of what was checked, and the way back is printed.
    assert_eq!(
        std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
        b"a local\n"
    );
    assert!(seen.out.contains("    restore: "), "{seen:?}");
    assert_eq!(class_of(&host, "~/.config/app/a.toml"), "local edit"); // the baseline did not move
}

#[test]
fn a_repo_source_saved_while_the_backup_is_written_stops_it() {
    let (host, conf, app) = a_directory("source-after-backup");
    let (live, src) = (app.join("a.toml"), conf.join("a.toml"));
    host.write(&live, b"a local\n");
    for action in ["--record", "--apply"] {
        let mut command = rec(&host, &[action, "~/.config/app/a.toml", "--yes"]);
        command.env("WS_DEBUG_EDIT_AFTER_BACKUP", &src);
        let seen = Seen::of(command.output().unwrap());
        assert_eq!(seen.code, 1, "{action}: {seen:?}");
        assert!(
            seen.err
                .contains("changed while the backup was being written"),
            "{action}: {seen:?}"
        );
        assert_eq!(
            text(&src),
            "saved while the backup was written\n",
            "{action}"
        );
        assert_eq!(text(&live), "a local\n", "{action}");
        host.write(&src, b"a\n");
    }
}

fn status_for(host: &Host, source: &str, mode: &str) {
    let source = host.repo().join(source);
    let doc = serde_json::json!({"files": [{
        "target": "~/.rc", "source": source, "mode": mode, "state": "differs",
        "origin": {"config": host.repo().join("config.toml"), "config_root": host.home(), "source": source},
    }], "edits": []});
    host.mise_says(&doc.to_string(), 0);
}

#[test]
fn an_entry_mise_would_now_apply_differently_is_not_applied() {
    // `mise dot apply -- ~/.rc` applies whatever the config says ~/.rc is at that moment.
    type Change = fn(&Host);
    let changes: [(&str, Change); 4] = [
        ("another source", |host| {
            host.write(&host.repo().join("dotfiles/other"), b"something else\n");
            status_for(host, "dotfiles/other", "copy");
        }),
        ("another kind", |host| {
            status_for(host, "dotfiles/rc", "template")
        }),
        ("no longer declared", |host| {
            host.mise_says("{\"files\": [], \"edits\": []}", 0)
        }),
        ("a status that fails", |host| host.mise_says("broken", 1)),
    ];
    for (n, (what, change)) in changes.into_iter().enumerate() {
        let (host, _src, live) =
            a_file(&format!("redirected-{n}"), "~/.rc", "dotfiles/rc", b"one\n");
        host.write(&live, b"one\nlocal\n");
        let seen = prompted(rec(&host, &["--apply", "~/.rc"]), Some("y\n"), || {
            change(&host)
        });
        assert_eq!(seen.code, 1, "{what}: {seen:?}");
        assert!(seen.err.contains(STALE), "{what}: {seen:?}");
        assert_eq!(calls(&host, "dot apply"), 0, "{what}");
        assert_eq!(text(&live), "one\nlocal\n", "{what}");
        assert!(host.backup_sets().is_empty(), "{what}");
    }
}

#[cfg(unix)]
#[test]
fn mise_is_never_asked_to_replace_a_link() {
    let (host, _src, live) = a_file("link-entry", "~/.rc", "dotfiles/rc", b"one\n");
    let real = host.home().join("elsewhere/rc");
    host.write(&real, b"one\nlocal\n");
    std::fs::remove_file(&live).unwrap();
    std::os::unix::fs::symlink(&real, &live).unwrap();
    let seen = run(&host, &["--apply", "~/.rc", "--yes"]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains("~/.rc is a symbolic link"), "{seen:?}");
    assert_eq!(calls(&host, "dot apply"), 0);
    assert!(live.symlink_metadata().unwrap().is_symlink());
    assert!(host.backup_sets().is_empty());
}

/// A picker that chooses the line with `id` once, then is cancelled.
#[cfg(unix)]
fn fzf_choosing(host: &Host, id: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = host.dir.join("bin/fzf");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\ncat >/dev/null\n[ -e \"$WSFAKE_DIR/picked\" ] && exit 130\n: > \"$WSFAKE_DIR/picked\"\nprintf '\\n{id}\\tshown text, never read back\\n'\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
fn a_pending_line_edit(name: &str) -> (Host, PathBuf) {
    let host = Host::new(&format!("rec-{name}"));
    let bashrc = host.home().join(".bashrc");
    host.write(&bashrc, b"# mine, as it is\n");
    let doc = serde_json::json!({"files": [], "edits": [
        {"path": "~/.bashrc", "edit": "line", "state": "missing",
         "origin": {"config": host.repo().join("config.toml")}},
    ]});
    host.mise_says(&doc.to_string(), 0);
    fzf_choosing(&host, "e0");
    (host, bashrc)
}

#[cfg(unix)]
fn pick_and_answer(host: &Host, answer: &str) -> Seen {
    use std::io::Write;
    use std::process::Stdio;
    let mut command = rec(host, &[]);
    command
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(answer.as_bytes())
        .unwrap();
    Seen::of(child.wait_with_output().unwrap())
}

#[cfg(unix)]
#[test]
fn a_line_edit_from_the_picker_is_backed_up_before_mise_changes_the_file() {
    let (host, bashrc) = a_pending_line_edit("edit-backed-up");
    let seen = pick_and_answer(&host, "a\n");
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(calls(&host, "dot apply --yes -- ~/.bashrc"), 1, "{seen:?}");
    let sets = host.backup_sets();
    assert_eq!(sets.len(), 1, "{seen:?}");
    assert!(sets[0].0.to_string_lossy().ends_with("-reconcile-edit"));
    assert_eq!(Path::new(&sets[0].1[0].original), bashrc);
    assert_eq!(
        std::fs::read(&sets[0].1[0].backup).unwrap(),
        b"# mine, as it is\n"
    );
    assert!(seen.out.contains("    restore: cp -- "), "{seen:?}");
    // Skipping, or leaving the menu, runs nothing and saves nothing.
    for answer in ["s\n", "\n", ""] {
        let (host, _) = a_pending_line_edit("edit-skipped");
        let seen = pick_and_answer(&host, answer);
        assert_eq!(seen.code, 0, "{seen:?}");
        assert_eq!(calls(&host, "dot apply"), 0);
        assert!(host.backup_sets().is_empty());
    }
}

#[cfg(unix)]
#[test]
fn a_line_edit_whose_backup_fails_is_not_applied() {
    let (host, bashrc) = a_pending_line_edit("edit-no-backup");
    host.break_backups();
    let seen = pick_and_answer(&host, "a\n");
    assert!(
        seen.err.contains("couldn't back up ~/.bashrc first"),
        "{seen:?}"
    );
    assert!(seen.err.contains("mise was not run"), "{seen:?}");
    assert_eq!(calls(&host, "dot apply"), 0);
    assert_eq!(text(&bashrc), "# mine, as it is\n");
}

#[cfg(unix)]
#[test]
fn a_line_edit_that_is_no_longer_what_was_shown_is_not_applied() {
    use std::os::unix::fs::PermissionsExt;
    let (host, _bashrc) = a_pending_line_edit("edit-moved");
    // The declaration changes after the list was built: the second status says another edit.
    let other = serde_json::json!({"files": [], "edits": [
        {"path": "~/.bashrc", "edit": "block", "state": "missing",
         "origin": {"config": host.repo().join("config.toml")}},
    ]});
    std::fs::write(host.dir.join("status2.json"), other.to_string()).unwrap();
    let mise = host.dir.join("bin/mise");
    std::fs::remove_file(&mise).unwrap();
    std::fs::write(
        &mise,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$WSFAKE_DIR/mise.calls\"\ncase \"$*\" in\n  *'dot status --json'*)\n    if [ -e \"$WSFAKE_DIR/asked\" ]; then cat \"$WSFAKE_DIR/status2.json\"; else : > \"$WSFAKE_DIR/asked\"; cat \"$WSFAKE_DIR/status.json\"; fi ;;\nesac\nexit 0\n",
    )
    .unwrap();
    std::fs::set_permissions(&mise, std::fs::Permissions::from_mode(0o755)).unwrap();
    let seen = pick_and_answer(&host, "a\n");
    assert!(
        seen.err
            .contains("mise no longer lists that edit for ~/.bashrc"),
        "{seen:?}"
    );
    assert_eq!(calls(&host, "dot apply"), 0);
    assert!(host.backup_sets().is_empty());
}

// --- what a path is, not only what it holds ------------------------------------------------

/// A program to run once the backups are written: the test's stand-in for something else
/// changing the filesystem at that moment.
#[cfg(unix)]
fn meanwhile(host: &Host, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = host.dir.join("meanwhile.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn a_path_that_becomes_another_kind_of_thing_while_the_backup_is_written_stops_it() {
    // The content a check would read is the same, or there is none to read: what changed
    // is what the path is.
    let cases = [
        (
            "live becomes a link to the same content",
            "cp \"$LIVE\" \"$LIVE.real\"; rm \"$LIVE\"; ln -s \"$LIVE.real\" \"$LIVE\"",
        ),
        ("live becomes a directory", "rm \"$LIVE\"; mkdir \"$LIVE\""),
        (
            "the source becomes a directory",
            "rm \"$SRC\"; mkdir \"$SRC\"",
        ),
        (
            "the source becomes a link to the same content",
            "cp \"$SRC\" \"$SRC.real\"; rm \"$SRC\"; ln -s \"$SRC.real\" \"$SRC\"",
        ),
    ];
    for (n, (what, change)) in cases.into_iter().enumerate() {
        let (host, conf, app) = a_directory(&format!("kind-{n}"));
        let (live, src) = (app.join("a.toml"), conf.join("a.toml"));
        host.write(&live, b"a local\n");
        let mut command = rec(&host, &["--apply", "~/.config/app/a.toml", "--yes"]);
        command
            .env("WS_DEBUG_RUN_AFTER_BACKUP", meanwhile(&host, change))
            .env("LIVE", &live)
            .env("SRC", &src);
        let seen = Seen::of(command.output().unwrap());
        assert_eq!(seen.code, 1, "{what}: {seen:?}");
        assert!(
            seen.err
                .contains("changed while the backup was being written"),
            "{what}: {seen:?}"
        );
        // Nothing was written over whatever is there now.
        if live.is_file() {
            assert_eq!(text(&live), "a local\n", "{what}");
        }
        assert_eq!(
            std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
            b"a local\n",
            "{what}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_line_edit_is_checked_again_after_its_backup() {
    let (host, bashrc) = a_pending_line_edit("edit-after-backup");
    let change = meanwhile(&host, "printf 'saved meanwhile\\n' >> \"$HOME/.bashrc\"");
    let mut command = rec(&host, &[]);
    {
        use std::io::Write;
        use std::process::Stdio;
        command
            .env_remove("WS_NONINTERACTIVE")
            .env("WS_DEBUG_TTY", "1")
            .env("WS_DEBUG_RUN_AFTER_BACKUP", change)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"a\n").unwrap();
        let seen = Seen::of(child.wait_with_output().unwrap());
        assert!(
            seen.err
                .contains("changed while the backup was being written"),
            "{seen:?}"
        );
        assert!(seen.err.contains("mise was not run"), "{seen:?}");
        assert!(seen.out.contains("    restore: cp -- "), "{seen:?}");
    }
    assert_eq!(calls(&host, "dot apply"), 0);
    assert_eq!(text(&bashrc), "# mine, as it is\nsaved meanwhile\n");
    assert_eq!(
        std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
        b"# mine, as it is\n"
    );
}

// --- the same through the Python, compared ------------------------------------------------

#[cfg(unix)]
mod against_python {
    use super::host::{python, settled, state_of};
    use super::*;

    type Setup = fn(&Host);

    fn file_tree(host: &Host) -> Vec<(String, Vec<u8>)> {
        let mut all = Vec::new();
        for (name, dir) in [("home", host.home()), ("repo", host.repo())] {
            all.extend(
                tree(&dir)
                    .into_iter()
                    .map(|(path, data)| (format!("{name}/{path}"), data)),
            );
        }
        all
    }

    /// A backup set made in the same second as another gets `-2`, `-3`… after its name. Which
    /// sets share a second depends on the clock, not on the program: the number is left out.
    fn unnumbered(text: &str) -> String {
        let mut out = text.to_string();
        for action in ["record", "apply", "merge"] {
            for n in (2..=12).rev() {
                out = out.replace(
                    &format!("reconcile-{action}-{n}"),
                    &format!("reconcile-{action}"),
                );
            }
        }
        out
    }

    /// Each scenario is built twice, identically, and `reconcile <args>` run through each
    /// implementation: exit status, both streams, the store, every file, and what mise was
    /// asked.
    fn compare(name: &str, setup: Setup, args: &[&str]) {
        let Some(python) = python() else { return };
        let tag = format!("{name}-{}", args.join("").replace(['/', '~', ' ', '.'], ""));
        let py_host = Host::new(&format!("rec-py-{tag}"));
        let rs_host = Host::new(&format!("rec-rs-{tag}"));
        setup(&py_host);
        setup(&rs_host);
        let mut old = Command::new(&python);
        old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
            .arg("reconcile")
            .args(args);
        py_host.env(&mut old);
        old.env("PYTHONIOENCODING", "utf-8");
        let (old, new) = (Seen::of(old.output().unwrap()), run(&rs_host, args));
        let what = format!("{name} {args:?}");
        assert_eq!(
            new.code, old.code,
            "{what}: exit status\npython: {old:?}\nrust: {new:?}"
        );
        assert_eq!(
            unnumbered(&settled(&rs_host, &new.out)),
            unnumbered(&settled(&py_host, &old.out)),
            "{what}: stdout"
        );
        assert_eq!(
            unnumbered(&settled(&rs_host, &new.err)),
            unnumbered(&settled(&py_host, &old.err)),
            "{what}: stderr"
        );
        assert_eq!(
            unnumbered(&state_of(&rs_host)),
            unnumbered(&state_of(&py_host)),
            "{what}: the store afterwards"
        );
        assert_eq!(
            file_tree(&rs_host),
            file_tree(&py_host),
            "{what}: files afterwards"
        );
        // What mise was asked to do. Its being asked to look (`dot status`, `dot diff`) is
        // left out: this implementation looks again before it acts, more than once, where
        // the Python looked once. Everything that changes anything must be the same.
        let asked = |host: &Host| {
            std::fs::read_to_string(host.dir.join("mise.calls"))
                .unwrap_or_default()
                .replace(&host.dir.display().to_string(), "<scratch>")
                .lines()
                .filter(|line| !line.contains("\tdot\tstatus\t") && !line.contains("\tdot\tdiff\t"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(
            asked(&rs_host),
            asked(&py_host),
            "{what}: what mise was asked"
        );
    }

    fn file(host: &Host, live: &[u8], repo: &[u8]) {
        host.write(&host.repo().join("dotfiles/rc file"), b"one\ntwo\nthree\n");
        host.write(&host.home().join(".rc file"), b"one\ntwo\nthree\n");
        host.entries(&[("~/.rc file", "dotfiles/rc file", "copy", "applied")], "");
        assert_eq!(host.baseline("record").code, 0);
        host.write(&host.home().join(".rc file"), live);
        host.write(&host.repo().join("dotfiles/rc file"), repo);
        host.entries(&[("~/.rc file", "dotfiles/rc file", "copy", "differs")], "");
    }

    fn in_sync(host: &Host) {
        file(host, b"one\ntwo\nthree\n", b"one\ntwo\nthree\n");
    }

    fn local(host: &Host) {
        file(host, b"one\ntwo\nthree\nlocal\n", b"one\ntwo\nthree\n");
    }

    fn repo_change(host: &Host) {
        file(host, b"one\ntwo\nthree\n", b"zero\none\ntwo\nthree\n");
    }

    fn both_clean(host: &Host) {
        file(
            host,
            b"one\ntwo\nthree\nlocal\n",
            b"zero\none\ntwo\nthree\n",
        );
    }

    fn both_conflict(host: &Host) {
        file(host, b"one\nLIVE\nthree\n", b"one\nREPO\nthree\n");
    }

    fn no_baseline(host: &Host) {
        host.write(&host.repo().join("dotfiles/rc file"), b"repo\n");
        host.write(&host.home().join(".rc file"), b"live\n");
        host.write(&host.repo().join("dotfiles/new"), b"not deployed yet\n");
        host.entries(
            &[
                ("~/.rc file", "dotfiles/rc file", "copy", "differs"),
                ("~/.new", "dotfiles/new", "copy", "missing"),
            ],
            "",
        );
    }

    fn directory(host: &Host) {
        let (conf, app) = (
            host.repo().join("dotfiles/conf"),
            host.home().join(".config/app"),
        );
        for name in [
            "same",
            "edited",
            "repo-moved",
            "dropped",
            "deleted",
            "sub dir/deep",
            "skip.bak",
        ] {
            host.write(&conf.join(name), format!("{name}\n").as_bytes());
            host.write(&app.join(name), format!("{name}\n").as_bytes());
        }
        let exclude = ", exclude = [\".vendor\", \"*.bak\"]";
        host.entries(&[APP], exclude);
        assert_eq!(host.baseline("record").code, 0);
        host.write(&app.join("edited"), b"edited here\n");
        host.write(&app.join("sub dir/deep"), b"edited deep\n");
        host.write(&app.join("skip.bak"), b"excluded\n");
        host.write(&conf.join("repo-moved"), b"the repo changed\n");
        std::fs::remove_file(conf.join("dropped")).unwrap();
        std::fs::remove_file(app.join("deleted")).unwrap();
        host.write(&app.join("unmanaged"), b"mine\n");
        host.entries(&[APP_DIFFERS], exclude);
    }

    fn template(host: &Host) {
        host.write(
            &host.repo().join("dotfiles/zshrc.tera"),
            b"# {{ vars.name }}\nalias a=b\n",
        );
        host.write(
            &host.home().join(".zshrc"),
            b"# me\nalias a=b\nalias local=1\n",
        );
        host.write(&host.dir.join("diff.txt"), TEMPLATE_DIFF.as_bytes());
        host.entries(
            &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs")],
            "",
        );
    }

    fn template_unknown(host: &Host) {
        template(host);
        host.write(
            &host.dir.join("diff.txt"),
            b"--- a\n+++ b\n@@ -1,1 +1,1 @@\n-not what is live\n+x\n",
        );
    }

    fn odd(host: &Host) {
        use std::os::unix::fs::PermissionsExt;
        host.write(&host.home().join(".gone"), b"its source is missing");
        host.write(&host.repo().join("dotfiles/exec"), b"same\n");
        host.write(&host.home().join(".exec"), b"same\n");
        std::fs::set_permissions(
            host.home().join(".exec"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let config = host.repo().join("config.toml");
        host.entries(
            &[
                ("~/.gone", "dotfiles/absent", "copy", "source_missing"),
                ("~/.exec", "dotfiles/exec", "copy", "differs"),
            ],
            "",
        );
        // And a line edit mise has not applied.
        let mut doc: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(host.dir.join("status.json")).unwrap())
                .unwrap();
        doc["edits"] = serde_json::json!([
            {"path": "~/.bashrc", "edit": "line", "state": "missing", "origin": {"config": config}},
            {"path": "~/.done", "edit": "block", "state": "applied"},
        ]);
        host.mise_says(&doc.to_string(), 0);
    }

    const SCENARIOS: [(&str, Setup); 10] = [
        ("in-sync", in_sync),
        ("local", local),
        ("repo-change", repo_change),
        ("both-clean", both_clean),
        ("both-conflict", both_conflict),
        ("no-baseline", no_baseline),
        ("directory", directory),
        ("template", template),
        ("template-unknown", template_unknown),
        ("odd", odd),
    ];

    #[test]
    fn listing_and_json_match_the_python() {
        for (name, setup) in SCENARIOS {
            compare(name, setup, &["--list"]);
            compare(name, setup, &["--json"]);
            compare(name, setup, &[]); // not a terminal: listing only, and it says so
            compare(name, setup, &["--backups"]);
        }
    }

    #[test]
    fn each_action_matches_the_python() {
        for (name, setup) in SCENARIOS {
            let target = match name {
                "directory" => "~/.config/app",
                "template" | "template-unknown" => "~/.zshrc",
                "odd" => "~/.exec",
                _ => "~/.rc file",
            };
            for action in ["--record", "--apply", "--merge"] {
                compare(name, setup, &[action, target, "--yes"]);
                compare(name, setup, &[action, target]); // nobody to ask: nothing changes
            }
        }
        compare(
            "directory",
            directory,
            &[
                "--apply",
                "~/.config/app/edited",
                "~/.config/app/dropped",
                "--yes",
            ],
        );
        compare(
            "directory",
            directory,
            &["--record", ".config/app/deleted", "--yes"],
        );
        compare(
            "no-baseline",
            no_baseline,
            &["--apply", "~/.new", "--record", "~/.rc file", "--yes"],
        );
        compare("odd", odd, &["--apply", "~/.gone", "--yes"]);
        compare("local", local, &["--record", "~/.nothing", "--yes"]);
    }

    #[test]
    fn backups_are_listed_alike_after_an_action() {
        let Some(python) = python() else { return };
        let host = Host::new("rec-backups-listing");
        directory(&host);
        assert_eq!(
            run(&host, &["--apply", "~/.config/app/edited", "--yes"]).code,
            0
        );
        let mut old = Command::new(&python);
        old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
            .args(["reconcile", "--backups"]);
        host.env(&mut old);
        let (old, new) = (Seen::of(old.output().unwrap()), run(&host, &["--backups"]));
        assert_eq!(new.out, old.out);
        assert!(new.out.contains("cp -- "), "{new:?}");
    }

    #[test]
    fn command_line_errors_match_the_python() {
        for args in [
            &["-h"][..],
            &["--record"],
            &["x"],
            &["--li"],
            &["--list=1"],
            &["--rec", "~/.rc file", "--rec", "~/.nothing", "--yes"],
            &["--record=~/.rc file", "b"],
            &["--", "x"],
            &["--l"],
        ] {
            compare("local", local, args);
        }
    }
}
