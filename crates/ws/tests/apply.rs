//! `ws apply` (every shell's wsa) as a program, against a scratch home and a stand-in mise:
//! when it asks and when it applies without asking, its refusals, what happens when a file
//! changes while the prompt waits, what a failed backup does, and what reaches
//! `mise bootstrap`. The first twenty tests carry the names of the Python's
//! (`scripts/ws/tests/test_apply.py`); two of them changed with design 5.4 and say so.
//! Then the same scenarios through the Python implementation, compared (temporary: it goes
//! with the Python, plan task 9.2).
//!
//! In every test the exit status is asserted: 1 for a stop or a refusal, otherwise mise's.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[path = "support/host.rs"]
mod host;
use host::{Host, Seen};

const RAN: &str = "no local edit would be overwritten";
const COULDNT: &str = "the local-edit check couldn't run";
const REFUSED: &str = "refusing to overwrite them non-interactively";
const RC: (&str, &str, &str, &str) = ("~/.rc file", "dotfiles/rc file", "copy", "applied");
const RC_DIFFERS: (&str, &str, &str, &str) = ("~/.rc file", "dotfiles/rc file", "copy", "differs");

/// One managed file, live and repo in agreement, recorded: the Python tests' `setUp`.
fn deployed(name: &str) -> Host {
    let host = Host::new(&format!("apply-{name}"));
    host.write(&src(&host), b"one\n");
    host.write(&live(&host), b"one\n");
    host.entries(&[RC], "");
    assert_eq!(host.baseline("record").code, 0);
    host.entries(&[RC_DIFFERS], "");
    host
}

fn src(host: &Host) -> PathBuf {
    host.repo().join("dotfiles/rc file")
}

fn live(host: &Host) -> PathBuf {
    host.home().join(".rc file")
}

fn wsa(host: &Host, args: &[&str]) -> Command {
    let mut command = host.ws(&[&["apply"], args].concat());
    command.env("WSFAKE_RECORD_ENV", "WS_BACKED_UP");
    command
}

fn run(host: &Host, args: &[&str]) -> Seen {
    Seen::of(wsa(host, args).output().unwrap())
}

/// Every `mise bootstrap` the stand-in was asked for: its arguments after `-C <home>`, and
/// the `WS_BACKED_UP` it was started with.
fn bootstraps(host: &Host) -> Vec<String> {
    std::fs::read_to_string(host.dir.join("mise.calls"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            line.find("\tbootstrap\t")
                .map(|at| line[at + 1..].replace('\t', " "))
        })
        .collect()
}

fn calls(host: &Host, what: &str) -> usize {
    std::fs::read_to_string(host.dir.join("mise.calls"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.replace('\t', " ").contains(what))
        .count()
}

fn refused(host: &Host, seen: &Seen) {
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains(REFUSED), "{seen:?}");
    assert_eq!(bootstraps(host), Vec::<String>::new());
}

fn stopped(host: &Host, seen: &Seen, why: &str) {
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.err.contains(&format!("wsa: nothing applied: {why}")),
        "{seen:?}"
    );
    assert_eq!(bootstraps(host), Vec::<String>::new());
}

/// wsa at a prompt: `meanwhile` runs while the question waits, then `answer` is typed
/// (`None`: the input ends). The debug build's `WS_DEBUG_TTY` stands in for the terminal;
/// `through_a_real_terminal` below uses a real one.
fn answered(host: &Host, args: &[&str], answer: Option<&str>, meanwhile: impl FnOnce()) -> Seen {
    answered_with(host, args, &[], answer, meanwhile)
}

fn answered_with(
    host: &Host,
    args: &[&str],
    env: &[(&str, &str)],
    answer: Option<&str>,
    meanwhile: impl FnOnce(),
) -> Seen {
    let mut command = wsa(host, args);
    for (name, value) in env {
        command.env(name, value);
    }
    command
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    while !out.ends_with(b"[y/N] ") {
        match stdout.read(&mut byte) {
            Ok(1) => out.push(byte[0]),
            _ => break,
        }
    }
    assert!(
        out.ends_with(b"[y/N] "),
        "never asked: {}",
        String::from_utf8_lossy(&out)
    );
    meanwhile();
    let mut stdin = child.stdin.take().unwrap();
    if let Some(answer) = answer {
        stdin.write_all(answer.as_bytes()).unwrap();
    }
    drop(stdin);
    stdout.read_to_end(&mut out).unwrap();
    let mut err = Vec::new();
    child.stderr.take().unwrap().read_to_end(&mut err).unwrap();
    Seen {
        code: child.wait().unwrap().code().unwrap_or(-1),
        out: String::from_utf8_lossy(&out).into_owned(),
        err: String::from_utf8_lossy(&err).into_owned(),
    }
}

fn yes(host: &Host, meanwhile: impl FnOnce()) -> Seen {
    answered(host, &[], Some("y\n"), meanwhile)
}

fn a_template(name: &str, live: &[u8], diff: &str) -> Host {
    let host = Host::new(&format!("apply-{name}"));
    host.write(
        &host.repo().join("dotfiles/zshrc.tera"),
        b"# {{ vars.name }}\n",
    );
    host.write(&host.home().join(".zshrc"), live);
    host.write(&host.dir.join("diff.txt"), diff.as_bytes());
    host.entries(
        &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs")],
        "",
    );
    host
}

// --- what it asks about -------------------------------------------------------------------

#[test]
fn a_repo_only_change_applies_without_asking() {
    let host = deployed("repo-only");
    host.write(&src(&host), b"one\nrepo\n");
    let seen = run(&host, &["--force-dotfiles"]);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{seen:?}");
    assert!(
        seen.out
            .contains(&format!("checked 1 managed file(s): {RAN}")),
        "{seen:?}"
    );
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes --force-dotfiles WS_BACKED_UP="]
    );
}

#[test]
fn a_local_only_edit_is_shown_and_refused_without_a_terminal() {
    let host = deployed("local-only");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(seen.out.contains("+++ ~/.rc file (repo)"), "{seen:?}");
    assert!(seen.out.contains("-local"), "{seen:?}"); // the line the apply would drop
    assert!(
        seen.out
            .contains("~/.rc file  (edited here since the last deploy)")
    );
    assert!(seen.err.contains("ws reconcile"));
    assert!(!seen.out.contains(RAN));
    assert_eq!(std::fs::read(live(&host)).unwrap(), b"one\nlocal\n");
    assert!(host.backup_sets().is_empty()); // nothing is saved for an apply that is refused
}

#[test]
fn both_sides_changed_asks() {
    let host = deployed("both");
    host.write(&src(&host), b"one\nrepo\n");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(
        seen.out.contains("-local") && seen.out.contains("+repo"),
        "{seen:?}"
    );
    assert!(seen.out.contains("(edited here since the last deploy)"));
}

#[test]
fn a_missing_baseline_asks() {
    let host = deployed("no-baseline");
    std::fs::remove_file(host.state().join("dotfiles/baseline.json")).unwrap();
    host.write(&live(&host), b"one\nlocal\n");
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(
        seen.out.contains("no baseline says which side changed"),
        "{seen:?}"
    );
}

#[test]
fn a_corrupt_baseline_asks() {
    // An unreadable index holds no baselines: every difference is unknown, so it asks.
    let host = deployed("corrupt");
    host.write(&host.state().join("dotfiles/baseline.json"), b"{ not json");
    host.write(&src(&host), b"one\nrepo\n"); // a repo-only change, had the baseline been readable
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(
        seen.out.contains("no baseline says which side changed"),
        "{seen:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_mode_only_difference_applies_without_asking() {
    use std::os::unix::fs::PermissionsExt;
    let host = deployed("mode-only");
    std::fs::set_permissions(live(&host), std::fs::Permissions::from_mode(0o755)).unwrap();
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains(RAN), "{seen:?}");
    assert_eq!(bootstraps(&host).len(), 1);
}

#[test]
fn a_missing_source_doesnt_ask() {
    // mise refuses the whole apply then (it writes nothing): ws doesn't claim an overwrite.
    let host = deployed("no-source");
    host.write(&live(&host), b"one\nlocal\n");
    std::fs::remove_file(src(&host)).unwrap();
    host.entries(
        &[("~/.rc file", "dotfiles/rc file", "copy", "source_missing")],
        "",
    );
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains(RAN), "{seen:?}");
}

#[test]
fn a_template_differing_only_in_mode_applies() {
    // No content hunk in mise's diff: the difference is the mode.
    let host = a_template(
        "template-mode",
        b"# me\n",
        "dotfile differs: ~/.zshrc\n  permissions differ: 0755 (current) -> 0644 (desired)\n",
    );
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains(RAN), "{seen:?}");
    // And with a content hunk it is a local edit like any other, shown as mise rendered it.
    let host = a_template(
        "template-content",
        b"# me\nalias local=1\n",
        "dotfile differs: ~/.zshrc\n--- ~/.zshrc (current)\n+++ src (desired)\n@@ -1,2 +1 @@\n # me\n-alias local=1\n",
    );
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.out.contains("-alias local=1"), "{seen:?}");
    assert_eq!(bootstraps(&host), Vec::<String>::new());
}

#[test]
fn a_template_that_cant_be_rendered_still_asks() {
    let host = a_template(
        "template-unknown",
        b"# me\nalias local=1\n",
        "--- a\n+++ b\n@@ -1 +1 @@\n-not what is there\n+x\n",
    );
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(
        seen.out
            .contains("~/.zshrc: no diff to show (mise's diff didn't apply"),
        "{seen:?}"
    );
}

/// What mise 2026.12.0 prints for a template whose live file is not valid UTF-8: no hunk,
/// and the content differs. (Found in review: "no hunk" was read as "the mode alone".)
const BINARY: &str = "dotfile differs: ~/.zshrc\n  content differs: ~/.config/mise/dotfiles/zshrc.tera -> ~/.zshrc\n  binary content differs\n";

#[test]
fn a_template_mise_shows_no_text_diff_for_still_asks() {
    for (n, said) in [
        BINARY,
        // with the mode differing as well
        "dotfile differs: ~/.zshrc\n  content differs: a -> b\n  binary content differs\n  permissions differ: 0755 (current) -> 0644 (desired)\n",
        // something a later mise might say
        "dotfile differs: ~/.zshrc\n  file type differs\n",
        // nothing at all, though the status says it differs
        "",
        "dotfile differs: ~/.zshrc\n",
    ]
    .into_iter()
    .enumerate()
    {
        let host = a_template(&format!("template-binary-{n}"), b"# me\ncaf\xe9 edited here\n", said);
        let seen = run(&host, &["--force-dotfiles"]);
        refused(&host, &seen);
        assert!(seen.out.contains("~/.zshrc: no diff to show (mise showed no"), "{said:?}: {seen:?}");
        assert!(!seen.out.contains(RAN), "{said:?}");
    }
}

#[test]
fn every_file_at_risk_is_backed_up_before_mise_is_told_so() {
    // A copy with a local edit beside a template mise shows no text diff for: both are asked
    // about, and both are saved, before WS_BACKED_UP=1 silences the hook.
    let host = deployed("two-kinds");
    host.write(&live(&host), b"one\nlocal\n");
    host.write(
        &host.repo().join("dotfiles/zshrc.tera"),
        b"# {{ vars.name }}\n",
    );
    host.write(&host.home().join(".zshrc"), b"# me\ncaf\xe9 edited here\n");
    host.write(&host.dir.join("binary.txt"), BINARY.as_bytes());
    std::fs::write(
        host.dir.join("extra.rules"),
        "dot diff -- ~/.zshrc\tbinary.txt\t0\n",
    )
    .unwrap();
    host.entries(
        &[
            RC_DIFFERS,
            ("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs"),
        ],
        "",
    );
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.out
            .contains("~/.zshrc  (differs, and no baseline says"),
        "{seen:?}"
    );
    assert!(seen.out.contains("backed up 2 file(s) first"), "{seen:?}");
    let mut saved: Vec<Vec<u8>> = host.backup_sets()[0]
        .1
        .iter()
        .map(|entry| std::fs::read(&entry.backup).unwrap())
        .collect();
    saved.sort();
    assert_eq!(
        saved,
        [
            b"# me\ncaf\xe9 edited here\n".to_vec(),
            b"one\nlocal\n".to_vec()
        ]
    );
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP=1"]
    );
}

#[test]
fn a_real_diff_with_a_mode_line_after_the_hunk_is_rendered() {
    // mise 2026.12.0, content and permissions both differing.
    let host = a_template(
        "template-both",
        b"hello Scratch Host\nmore\n",
        "dotfile differs: ~/.zshrc\n  content differs: ~/.config/mise/dotfiles/zshrc.tera -> ~/.zshrc\n--- ~/.zshrc (current)\n+++ ~/.config/mise/dotfiles/zshrc.tera (desired)\n@@ -1,2 +1 @@\n hello Scratch Host\n-more\n  permissions differ: 0755 (current) -> 0644 (desired)\n",
    );
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(
        seen.out
            .contains("@@ -1,2 +1 @@\n hello Scratch Host\n-more\n"),
        "{seen:?}"
    );
}

#[test]
fn something_of_the_wrong_kind_in_the_way_stops_it() {
    // mise, forced, replaces a directory with a file and a file with a directory, whole.
    // ws cannot say what would be lost there, so nothing is applied; the hook stops it too.
    type Arrange = fn(&Host);
    let cases: [(&str, Arrange); 3] = [
        ("dir-for-file", |host| {
            std::fs::remove_file(live(host)).unwrap();
            host.write(&live(host).join("notes.txt"), b"precious\n");
        }),
        ("file-for-dir", |host| {
            host.write(&host.repo().join("dotfiles/tool/main"), b"main\n");
            host.write(&host.home().join(".config/tool"), b"precious\n");
            host.entries(
                &[RC, ("~/.config/tool", "dotfiles/tool", "copy", "differs")],
                "",
            );
        }),
        ("file-for-parent", |host| {
            host.write(&host.repo().join("dotfiles/tool/sub/deep"), b"deep\n");
            host.write(&host.home().join(".config/tool/sub"), b"precious\n");
            host.entries(
                &[RC, ("~/.config/tool", "dotfiles/tool", "copy", "differs")],
                "",
            );
        }),
    ];
    for (name, arrange) in cases {
        let host = deployed(name);
        arrange(&host);
        let seen = run(&host, &["--force-dotfiles"]);
        stopped(&host, &seen, COULDNT);
        assert!(
            seen.err.contains("is not what the repo has there"),
            "{name}: {seen:?}"
        );
        assert!(!seen.out.contains(RAN), "{name}");
        let hook = host.baseline("snapshot");
        assert_eq!(hook.code, 3, "{name}: {hook:?}");
    }
}

/// Arguments that are not passed on, as mise 2026.12.0 reads them (measured: it takes its
/// global `-C`/`-E` after a subcommand, in every spelling here; lets short options share a
/// dash; and runs a bare word as a subcommand, `unapply` among them).
const REFUSED_ARGS: &[&[&str]] = &[
    &["-C", "/x"],
    &["-C/x"],
    &["-C=/x"],
    &["-nC", "/x"],
    &["--cd", "/x"],
    &["--cd=/x"],
    &["-E", "x"],
    &["-Ex"],
    &["-yE", "x"],
    &["--env=x"],
    &["--from", "u"],
    &["--adopt=o/r"],
    &["--update"],
    &["--prompt-vars"],
    &["--self-update"],
    &["--config-dir", "d"],
    &["--from-dir=d"],
    &["--replace-history"],
    &["--take-remote-all"],
    &["status"],
    &["--force-dotfiles", "unapply"],
    &["--only", "tools", "plan"],
    &["-j", "4", "remote"],
    &[""],
    &["-"],
];

#[test]
fn an_argument_that_changes_what_mise_applies_is_refused() {
    let host = deployed("other-config");
    host.entries(&[RC], "");
    for args in REFUSED_ARGS {
        let seen = run(&host, args);
        assert_eq!(seen.code, 1, "{args:?}: {seen:?}");
        assert!(
            seen.err.starts_with("wsa: refusing: "),
            "{args:?}: {seen:?}"
        );
        assert!(seen.err.contains("Nothing applied."), "{args:?}: {seen:?}");
        assert_eq!(bootstraps(&host), Vec::<String>::new(), "{args:?}");
    }
    assert_eq!(calls(&host, "bootstrap"), 0);
}

#[test]
fn a_file_put_at_risk_while_the_backup_is_written_stops_it() {
    // ~/.rc file is asked about and backed up. ~/.other was in sync and is saved, edited,
    // while that copy is written: it has no copy, and the hook is about to be told to take
    // none. The last check looks at every managed file, not only the ones just copied.
    let host = deployed("risk-after-backup");
    let (other_src, other) = (
        host.repo().join("dotfiles/other"),
        host.home().join(".other"),
    );
    host.write(&other_src, b"x\n");
    host.write(&other, b"x\n");
    host.entries(&[RC, ("~/.other", "dotfiles/other", "copy", "applied")], "");
    assert_eq!(host.baseline("record").code, 0);
    host.write(&live(&host), b"one\nlocal\n");
    let seen = answered_with(
        &host,
        &[],
        &[("WS_DEBUG_EDIT_AFTER_BACKUP", other.to_str().unwrap())],
        Some("y\n"),
        || {},
    );
    stopped(
        &host,
        &seen,
        "~/.other changed while the backup was being written",
    );
    assert!(!seen.out.contains("backed up 1 file(s) first"), "{seen:?}");
    assert_eq!(
        std::fs::read(&other).unwrap(),
        b"saved while the backup was written\n"
    );
}

#[test]
fn a_yes_about_a_render_nobody_can_see_says_so_and_still_notices_what_it_can() {
    let unseen = "for 1 of these mise gave no diff that ws can show or check, so a yes covers whatever mise writes there";
    // Unchanged: the question says what a yes covers, and the apply goes ahead backed up.
    let host = a_template("unseen-same", b"# me\ncaf\xe9\n", BINARY);
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains(unseen), "{seen:?}");
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP=1"]
    );
    // The template file changed while the prompt waited: mise says the same words, and
    // would now write something else.
    let host = a_template("unseen-template", b"# me\ncaf\xe9\n", BINARY);
    let seen = yes(&host, || {
        host.write(
            &host.repo().join("dotfiles/zshrc.tera"),
            b"# another template\n",
        )
    });
    stopped(&host, &seen, "~/.zshrc changed while you were deciding");
    assert!(host.backup_sets().is_empty());
    // mise's reason changed: one unknown is not another.
    let host = a_template("unseen-reason", b"# me\ncaf\xe9\n", BINARY);
    let seen = yes(&host, || {
        host.write(
            &host.dir.join("diff.txt"),
            b"--- a\n+++ b\n@@ -1 +1 @@\n-not what is there\n+x\n",
        )
    });
    stopped(&host, &seen, "~/.zshrc changed while you were deciding");
    // A diff ws can show never carries the line.
    let host = deployed("unseen-none");
    host.write(&live(&host), b"one\nlocal\n");
    assert!(!run(&host, &[]).out.contains("mise gave no diff"));
}

#[test]
fn a_save_while_the_backup_is_written_stops_it() {
    let host = deployed("edit-after-backup");
    host.write(&live(&host), b"one\nlocal\n");
    let path = live(&host);
    let seen = answered_with(
        &host,
        &[],
        &[("WS_DEBUG_EDIT_AFTER_BACKUP", path.to_str().unwrap())],
        Some("y\n"),
        || {},
    );
    stopped(
        &host,
        &seen,
        "~/.rc file changed while the backup was being written",
    );
    assert!(!seen.out.contains("backed up 1 file(s) first"), "{seen:?}");
}

#[test]
fn it_asks_and_does_what_it_is_told() {
    let host = deployed("asks");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = answered(&host, &[], Some("n\n"), || {});
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.out
            .contains("backs each up first, and stops if it can't"),
        "{seen:?}"
    );
    assert!(seen.err.contains("nothing applied"), "{seen:?}");
    assert_eq!(bootstraps(&host), Vec::<String>::new());
    assert!(host.backup_sets().is_empty());

    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    // wsa backed the edit up itself, before mise ran, and told the hook so.
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP=1"]
    );
    let sets = host.backup_sets();
    assert_eq!(sets.len(), 1);
    let entry = &sets[0].1[0];
    assert_eq!(Path::new(&entry.original), live(&host));
    assert_eq!(std::fs::read(&entry.backup).unwrap(), b"one\nlocal\n");
    assert_eq!(entry.why, "local edit");
    assert!(seen.out.contains("backed up 1 file(s) first"), "{seen:?}");
}

#[test]
fn without_a_prompt_the_hook_backs_up() {
    let host = deployed("no-prompt");
    host.write(&src(&host), b"one\nrepo\n");
    assert_eq!(run(&host, &[]).code, 0);
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP="]
    );
}

// --- the answer covers only what was shown ------------------------------------------------

#[test]
fn an_edit_while_the_prompt_waits_stops_the_apply() {
    let host = deployed("edit-meanwhile");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || {
        host.write(&live(&host), b"one\nlocal\nsaved while you read the diff\n")
    });
    stopped(&host, &seen, "~/.rc file changed while you were deciding");
    assert!(seen.err.contains("Run wsa again to review it"), "{seen:?}");
    assert!(host.backup_sets().is_empty());
}

#[test]
fn a_file_put_at_risk_while_the_prompt_waits_stops_it() {
    let host = deployed("other-meanwhile");
    let (other_src, other) = (
        host.repo().join("dotfiles/other"),
        host.home().join(".other"),
    );
    host.write(&other_src, b"x\n");
    host.write(&other, b"x\n");
    let both = [RC, ("~/.other", "dotfiles/other", "copy", "applied")];
    host.entries(&both, "");
    assert_eq!(host.baseline("record").code, 0);
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || host.write(&other, b"x\nedited meanwhile\n"));
    stopped(&host, &seen, "~/.other changed while you were deciding");
}

#[test]
fn a_template_render_changed_while_the_prompt_waits_stops_it() {
    // The template file, or a variable it uses: either way mise's render moves.
    let host = a_template(
        "render-meanwhile",
        b"# me\nalias local=1\n",
        "--- a\n+++ b\n@@ -1,2 +1 @@\n # me\n-alias local=1\n",
    );
    let seen = yes(&host, || {
        host.write(
            &host.dir.join("diff.txt"),
            b"--- a\n+++ b\n@@ -1,2 +1 @@\n-# me\n-alias local=1\n+# a new name\n",
        )
    });
    stopped(&host, &seen, "~/.zshrc changed while you were deciding");
}

#[test]
fn a_recheck_that_cant_run_stops_it() {
    let host = deployed("recheck-broken");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || host.mise_says("mise broke", 1));
    stopped(
        &host,
        &seen,
        "couldn't check again after your answer (mise broke)",
    );
    // Not even with the override: the answer cannot be shown to still hold.
    host.entries(&[RC_DIFFERS], "");
    let seen = answered_with(&host, &[], &[("WS_NO_BACKUP", "1")], Some("y\n"), || {
        host.mise_says("mise broke", 1)
    });
    stopped(
        &host,
        &seen,
        "couldn't check again after your answer (mise broke)",
    );
}

#[test]
fn a_backup_that_fails_stops_it() {
    let host = deployed("backup-fails");
    host.write(&live(&host), b"one\nlocal\n");
    host.break_backups();
    let seen = yes(&host, || {});
    stopped(&host, &seen, "couldn't back up ~/.rc file (");
    assert!(seen.err.contains("WS_NO_BACKUP=1"), "{seen:?}"); // the way past, named
    assert_eq!(std::fs::read(live(&host)).unwrap(), b"one\nlocal\n");
}

// --- refusals, and checks that can't run --------------------------------------------------

fn status_with_root(host: &Host, root: Option<&str>) {
    let mut origin = serde_json::json!({
        "config": host.repo().join("config.toml"), "source": src(host),
    });
    if let Some(root) = root {
        origin["config_root"] = root.into();
    }
    let doc = serde_json::json!({"files": [{
        "target": "~/.rc file", "source": src(host), "mode": "copy", "state": "differs", "origin": origin,
    }], "edits": []});
    host.mise_says(&doc.to_string(), 0);
}

#[test]
fn a_wrong_config_root_always_refuses() {
    let host = deployed("wrong-root");
    status_with_root(&host, Some("/somewhere/else"));
    for env in [None, Some("WS_NO_BACKUP")] {
        let mut command = wsa(&host, &[]);
        if let Some(name) = env {
            command.env(name, "1"); // no override for the wrong checkout
        }
        let seen = Seen::of(command.output().unwrap());
        assert_eq!(seen.code, 1, "{seen:?}");
        assert!(
            seen.err.contains("would apply the wrong checkout"),
            "{seen:?}"
        );
        assert_eq!(bootstraps(&host), Vec::<String>::new());
    }
}

#[test]
fn wrong_config_root_message_names_both_roots() {
    let host = deployed("wrong-root-names");
    status_with_root(&host, Some("/somewhere/else"));
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 1);
    assert_eq!(
        seen.err.trim_end(),
        format!(
            "wsa: refusing: mise resolved the dotfiles config root as /somewhere/else, not this home ({}), \
             so it would apply the wrong checkout. Nothing applied; check the -C pin before retrying.",
            host.home().display()
        )
    );
    // The same home spelled another way is the same home.
    status_with_root(&host, Some(&format!("{}/./", host.home().display())));
    let seen = run(&host, &[]);
    assert_eq!(seen.code, 0, "{seen:?}");
}

#[test]
fn no_config_root_skips_only_that_check() {
    let host = deployed("no-root");
    status_with_root(&host, None);
    host.write(&live(&host), b"one\nlocal\n");
    let seen = run(&host, &[]);
    assert!(
        seen.err.contains("the wrong-checkout check couldn't run"),
        "{seen:?}"
    );
    refused(&host, &seen); // the local-edit check still ran
}

/// Changed with design 5.4 (the Python's `a_status_that_fails_applies_with_a_warning_and_
/// mises_exit_code`): a first check that cannot run stops the apply, exit 1. With the
/// override it warns and applies, and the exit status is mise's own.
#[test]
fn a_status_that_fails_stops_unless_overridden() {
    let host = deployed("status-fails");
    std::fs::write(host.dir.join("bootstrap.code"), "3").unwrap();
    host.mise_says("template error", 1);
    let seen = run(&host, &[]);
    stopped(&host, &seen, &format!("{COULDNT} (template error)"));
    assert!(seen.err.contains("WS_NO_BACKUP=1"), "{seen:?}");
    assert!(!seen.out.contains(RAN));

    let mut command = wsa(&host, &[]);
    command.env("WS_NO_BACKUP", "1");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 3, "{seen:?}"); // mise's own status
    assert!(
        seen.err.contains(&format!(
            "{COULDNT} (template error). WS_NO_BACKUP=1 is set"
        )),
        "{seen:?}"
    );
    assert!(!seen.out.contains(RAN));
    // Nothing was backed up, so mise is not told anything was.
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP="]
    );
}

/// Changed with design 5.4: the Python applied (exit 0) when a file could not be read.
#[cfg(unix)]
#[test]
fn an_unreadable_file_is_a_check_that_couldnt_run() {
    use std::os::unix::fs::PermissionsExt;
    let host = deployed("unreadable");
    std::fs::set_permissions(live(&host), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(live(&host)).is_ok() {
        return; // root reads everything: nothing to see here
    }
    let seen = run(&host, &[]);
    stopped(&host, &seen, COULDNT);
    assert!(seen.err.contains("can't read"), "{seen:?}");
    assert!(!seen.out.contains(RAN));
}

// --- added with the port ------------------------------------------------------------------

#[test]
fn apply_stops_are_1_and_the_hook_stop_is_3() {
    let host = deployed("codes");
    host.write(&live(&host), b"one\nlocal\n");
    host.break_backups();
    // The same situation, a local edit that cannot be backed up, through each command.
    assert_eq!(yes(&host, || {}).code, 1);
    assert_eq!(host.baseline("snapshot").code, 3);
    // And a check that cannot run.
    host.mise_says("not json", 0);
    assert_eq!(run(&host, &[]).code, 1);
    assert_eq!(host.baseline("snapshot").code, 3);
    // mise's own 3 comes through as 3: it is mise's status, not a stop of this command's.
    let host = deployed("codes-mise");
    std::fs::write(host.dir.join("bootstrap.code"), "3").unwrap();
    host.entries(&[RC], "");
    assert_eq!(run(&host, &[]).code, 3);
    for code in ["0", "1", "2", "7", "130"] {
        std::fs::write(host.dir.join("bootstrap.code"), code).unwrap();
        host.entries(&[RC], "");
        assert_eq!(run(&host, &[]).code.to_string(), code);
    }
}

#[test]
fn the_recheck_goes_through_mises_render() {
    let host = a_template(
        "recheck-render",
        b"# me\nalias local=1\n",
        "--- a\n+++ b\n@@ -1,2 +1 @@\n # me\n-alias local=1\n",
    );
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    // Asked for the status and for the render before the question, and both again after it.
    // and once more after the backup was written.
    assert_eq!(calls(&host, "dot status --json"), 3);
    assert_eq!(calls(&host, "dot diff -- ~/.zshrc"), 3);
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP=1"]
    );
    // What was backed up is the live file: ws wrote nothing over it, and rendered nothing.
    let sets = host.backup_sets();
    assert_eq!(
        std::fs::read(&sets[0].1[0].backup).unwrap(),
        b"# me\nalias local=1\n"
    );
    assert_eq!(
        std::fs::read(host.home().join(".zshrc")).unwrap(),
        b"# me\nalias local=1\n"
    );
}

#[test]
fn arguments_reach_mise_as_given() {
    let host = deployed("args");
    host.entries(&[RC], "");
    let odd = [
        "--force-dotfiles",
        "--only",
        "two words",
        "--skip=a,b",
        "-j",
        "4",
        "-j8",
        "-vq",
        "--jobs",
        "2",
        "--prune-dotfiles",
        "-n",
        "--",
        "-h",
        "*",
        "",
        "-C",
    ];
    let seen = run(&host, &odd);
    assert_eq!(seen.code, 0, "{seen:?}");
    let line = std::fs::read_to_string(host.dir.join("mise.calls"))
        .unwrap()
        .lines()
        .find(|line| line.contains("\tbootstrap\t"))
        .unwrap()
        .to_string();
    let home = host.home().display().to_string();
    let mut want = vec![
        "-C",
        home.as_str(),
        "bootstrap",
        "--only",
        "dotfiles",
        "--yes",
    ];
    want.extend(odd);
    want.push("WS_BACKED_UP=");
    assert_eq!(line.split('\t').collect::<Vec<_>>(), want);
}

#[test]
fn help_is_printed_and_nothing_runs() {
    let host = deployed("help");
    let before = calls(&host, "");
    for args in [&["-h"][..], &["--help"], &["--force-dotfiles", "-h"]] {
        let seen = run(&host, args);
        assert_eq!(seen.code, 0, "{seen:?}");
        assert!(seen.out.starts_with("usage: ws apply [-h]\n"), "{seen:?}");
        assert!(
            seen.out.contains("Other options go\nto mise bootstrap."),
            "{seen:?}"
        );
    }
    let seen = run(&host, &["--help=1"]);
    assert_eq!(seen.code, 2, "{seen:?}");
    assert_eq!(calls(&host, ""), before); // mise was never started
}

#[test]
fn only_a_yes_is_a_yes() {
    for (n, (answer, applies)) in [
        (Some("y\n"), true),
        (Some("Y\n"), true),
        (Some("  yes \n"), true),
        (Some("yep"), true), // no newline before the input ends
        (Some("\n"), false),
        (Some("n\n"), false),
        (Some("no, yes\n"), false),
        (Some("1\n"), false),
        (Some("\u{444}\n"), false),
        (None, false), // the input ends
    ]
    .into_iter()
    .enumerate()
    {
        let host = deployed(&format!("answer-{n}"));
        host.write(&live(&host), b"one\nlocal\n");
        let seen = answered(&host, &[], answer, || {});
        assert_eq!(
            seen.code,
            if applies { 0 } else { 1 },
            "{answer:?}: {seen:?}"
        );
        assert_eq!(bootstraps(&host).len(), usize::from(applies), "{answer:?}");
        assert_eq!(host.backup_sets().len(), usize::from(applies), "{answer:?}");
        if !applies {
            assert!(
                seen.err.contains("wsa: nothing applied."),
                "{answer:?}: {seen:?}"
            );
        }
    }
}

#[test]
fn an_answer_that_is_not_text_is_a_no() {
    let host = deployed("answer-bytes");
    host.write(&live(&host), b"one\nlocal\n");
    let mut command = wsa(&host, &[]);
    command
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"y\xff\n").unwrap();
    let seen = Seen::of(child.wait_with_output().unwrap());
    assert_eq!(seen.code, 1, "{seen:?}");
    assert_eq!(bootstraps(&host), Vec::<String>::new());
}

#[test]
fn a_file_deleted_or_put_right_while_the_prompt_waits_stops_it() {
    let host = deployed("deleted-meanwhile");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || std::fs::remove_file(live(&host)).unwrap());
    stopped(&host, &seen, "~/.rc file changed while you were deciding");
    // Put back as the repo has it: nothing is at risk any more, and the answer was about
    // something else. Run again.
    let host = deployed("restored-meanwhile");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || host.write(&live(&host), b"one\n"));
    stopped(&host, &seen, "~/.rc file changed while you were deciding");
    assert!(host.backup_sets().is_empty());
}

#[test]
fn the_repo_side_changing_while_the_prompt_waits_stops_it() {
    // The live file is as it was shown, but what would replace it is not.
    let host = deployed("source-meanwhile");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || {
        host.write(&src(&host), b"something else entirely\n")
    });
    stopped(&host, &seen, "~/.rc file changed while you were deciding");
    assert!(host.backup_sets().is_empty());
}

#[test]
fn the_baseline_changing_while_the_prompt_waits_stops_it() {
    // Shown as "edited here"; with the index gone it is "no baseline says": another question.
    let host = deployed("baseline-meanwhile");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || {
        std::fs::remove_file(host.state().join("dotfiles/baseline.json")).unwrap()
    });
    stopped(&host, &seen, "~/.rc file changed while you were deciding");
}

#[test]
fn another_checkout_while_the_prompt_waits_stops_it() {
    let host = deployed("root-meanwhile");
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || status_with_root(&host, Some("/somewhere/else")));
    stopped(
        &host,
        &seen,
        "mise now resolves the config root as /somewhere/else, not this home.",
    );
}

#[test]
fn the_backup_holds_the_bytes_the_second_check_read() {
    // Not text, no final newline, a carriage return: saved as they are, shown as they are.
    let bytes: &[u8] = b"one\r\nlocal \xff\x00 tail";
    let host = deployed("bytes");
    host.write(&live(&host), bytes);
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.out
            .contains("Binary files ~/.rc file (live) and ~/.rc file (repo) differ")
    );
    let sets = host.backup_sets();
    assert_eq!(std::fs::read(&sets[0].1[0].backup).unwrap(), bytes);
    assert_eq!(std::fs::read(live(&host)).unwrap(), bytes); // ws itself never writes it
}

#[cfg(unix)]
#[test]
fn one_backup_failing_among_several_stops_it_and_is_not_called_backed_up() {
    // A name the backup manifest cannot hold (a newline) cannot be backed up; the other can.
    let host = deployed("partial");
    let odd = host.home().join(".odd\nname");
    host.write(&host.repo().join("dotfiles/odd"), b"repo\n");
    host.write(&odd, b"mine\n");
    host.entries(
        &[
            RC_DIFFERS,
            ("~/.odd\nname", "dotfiles/odd", "copy", "differs"),
        ],
        "",
    );
    host.write(&live(&host), b"one\nlocal\n");
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(
        seen.err
            .contains("wsa: nothing applied: couldn't back up ~/.odd\nname ("),
        "{seen:?}"
    );
    assert!(seen.err.contains("(what was saved is in "), "{seen:?}");
    assert!(!seen.out.contains("backed up"), "{seen:?}");
    assert_eq!(bootstraps(&host), Vec::<String>::new());
    assert_eq!(std::fs::read(&odd).unwrap(), b"mine\n");

    // With the override the apply goes ahead, and mise is still not told "backed up".
    let mut command = wsa(&host, &[]);
    command
        .env("WS_NO_BACKUP", "1")
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"y\n").unwrap();
    let seen = Seen::of(child.wait_with_output().unwrap());
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(
        seen.err
            .contains("WS_NO_BACKUP=1 is set, so the apply goes ahead"),
        "{seen:?}"
    );
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP="]
    );
}

#[test]
fn the_override_never_answers_the_question() {
    // WS_NO_BACKUP=1 is about backups. A local edit is still shown, and still refused
    // where nobody can be asked.
    let host = deployed("override-asks");
    host.write(&live(&host), b"one\nlocal\n");
    let mut command = wsa(&host, &[]);
    command.env("WS_NO_BACKUP", "1");
    let seen = Seen::of(command.output().unwrap());
    refused(&host, &seen);
    // Nor does a promise from the caller that it backed up: wsa looks for itself.
    let mut command = wsa(&host, &[]);
    command.env("WS_BACKED_UP", "1");
    let seen = Seen::of(command.output().unwrap());
    refused(&host, &seen);
}

#[test]
fn a_callers_own_promise_is_passed_on_untouched() {
    let host = deployed("inherited");
    host.entries(&[RC], "");
    let mut command = wsa(&host, &[]);
    command.env("WS_BACKED_UP", "1");
    assert_eq!(Seen::of(command.output().unwrap()).code, 0);
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP=1"]
    );
}

#[test]
fn a_status_ws_cannot_read_stops_it() {
    for (n, status) in [
        "not json",
        "[]",
        "{}",
        r#"{"files": [{"target": "~/.rc file", "mode": "copy"}]}"#,
        r#"{"files": [{"target": "~/.rc file", "mode": "copy", "state": "differs"}]}"#,
        r#"{"files": [{"target": "~/.rc file", "mode": "merge", "state": "differs", "source": "x"}]}"#,
    ]
    .into_iter()
    .enumerate()
    {
        let host = deployed(&format!("unreadable-status-{n}"));
        host.write(&live(&host), b"one\nlocal\n");
        host.mise_says(status, 0);
        let seen = run(&host, &[]);
        stopped(&host, &seen, COULDNT);
        assert!(!seen.out.contains(RAN), "{status}: {seen:?}");
    }
}

#[test]
fn an_unexpected_failure_inside_the_check_stops_it() {
    let host = deployed("panic");
    let mut command = wsa(&host, &[]);
    command
        .env("WS_DEBUG_PANIC_IN_CHECK", "1")
        .env("WS_NO_BACKUP", "1");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains("wsa: nothing applied"), "{seen:?}");
    assert_eq!(bootstraps(&host), Vec::<String>::new());
}

#[test]
fn an_older_binary_stops_unless_overridden() {
    let host = deployed("older");
    std::fs::write(
        host.repo().join("config.toml"),
        "[tools]\n\"github:ArrushC/workstation\" = { version = \"99.0.0\", version_prefix = \"ws-v\" }\n",
    )
    .unwrap();
    let mut command = wsa(&host, &[]);
    command.env("WS_ASSUME_RELEASE", "1");
    let seen = Seen::of(command.output().unwrap());
    stopped(&host, &seen, COULDNT);
    assert!(
        seen.err
            .contains("is older than this checkout's pin 99.0.0"),
        "{seen:?}"
    );
    let mut command = wsa(&host, &[]);
    command
        .env("WS_ASSUME_RELEASE", "1")
        .env("WS_NO_BACKUP", "1");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.err.contains("WS_NO_BACKUP=1 is set"), "{seen:?}");
}

#[test]
fn mise_missing_is_a_check_that_couldnt_run() {
    let host = deployed("no-mise");
    let mut command = wsa(&host, &[]);
    command.env("PATH", host.dir.join("nowhere"));
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 1, "{seen:?}");
    assert!(seen.err.contains(COULDNT), "{seen:?}");
}

#[test]
fn a_render_mise_cannot_give_is_shown_as_unknown_and_still_asks() {
    // `mise dot diff` fails outright: the template stays at risk, without a diff.
    let host = a_template("render-fails", b"# me\nalias local=1\n", "");
    let rules = std::fs::read_to_string(host.dir.join("mise.rules")).unwrap();
    std::fs::write(
        host.dir.join("mise.rules"),
        rules.replace("dot diff\tdiff.txt\t0", "dot diff\t\t1"),
    )
    .unwrap();
    let seen = run(&host, &[]);
    refused(&host, &seen);
    assert!(
        seen.out
            .contains("~/.zshrc: no diff to show (mise dot diff failed)"),
        "{seen:?}"
    );
    // Answered yes: the live file is backed up before mise writes whatever it renders.
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    assert_eq!(
        std::fs::read(&host.backup_sets()[0].1[0].backup).unwrap(),
        b"# me\nalias local=1\n"
    );
}

#[test]
fn files_in_a_directory_entry_are_each_judged() {
    let host = Host::new("apply-directory");
    let (app, there) = (
        host.repo().join("dotfiles/app"),
        host.home().join(".config/app"),
    );
    for name in ["same", "edited", "repo-moved", "sub/deep"] {
        host.write(&app.join(name), name.as_bytes());
        host.write(&there.join(name), name.as_bytes());
    }
    host.entries(&[("~/.config/app", "dotfiles/app", "copy", "applied")], "");
    assert_eq!(host.baseline("record").code, 0);
    host.write(&there.join("edited"), b"edited here");
    host.write(&there.join("sub/deep"), b"edited deep");
    host.write(&app.join("repo-moved"), b"the repo changed");
    host.write(&there.join("unmanaged"), b"mine");
    host.entries(&[("~/.config/app", "dotfiles/app", "copy", "differs")], "");
    let seen = yes(&host, || {});
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains("backed up 2 file(s) first"), "{seen:?}");
    let mut saved: Vec<String> = host.backup_sets()[0]
        .1
        .iter()
        .map(|entry| entry.original.replace('\\', "/"))
        .collect();
    saved.sort();
    assert!(saved[0].ends_with(".config/app/edited") && saved[1].ends_with(".config/app/sub/deep"));
}

/// The prompt at a real terminal, in a build's ordinary way of deciding it has one.
#[cfg(unix)]
#[test]
fn through_a_real_terminal() {
    let Some(python) = host::python() else { return };
    let host = deployed("pty");
    host.write(&live(&host), b"one\nlocal\n");
    let script = r#"
import os, pty, sys
pid, fd = pty.fork()
if pid == 0:
    os.execv(sys.argv[1], sys.argv[1:])
seen, answered = b"", False
while True:
    try:
        data = os.read(fd, 4096)
    except OSError:
        break
    if not data:
        break
    seen += data
    if not answered and b"[y/N] " in seen:
        os.write(fd, b"y\n")
        answered = True
_, status = os.waitpid(pid, 0)
sys.stdout.buffer.write(seen)
sys.exit(os.waitstatus_to_exitcode(status))
"#;
    let mut command = Command::new(python);
    command.args(["-c", script, host::WS, "apply"]);
    host.env(&mut command);
    command
        .env_remove("WS_NONINTERACTIVE")
        .env_remove("NO_COLOR")
        .env("WSFAKE_RECORD_ENV", "WS_BACKED_UP");
    let seen = Seen::of(command.output().unwrap());
    assert_eq!(seen.code, 0, "{seen:?}");
    assert!(seen.out.contains("\x1b[31m-local\x1b[0m"), "{seen:?}"); // colour, at a terminal
    assert!(seen.out.contains("backed up 1 file(s) first"), "{seen:?}");
    assert_eq!(
        bootstraps(&host),
        ["bootstrap --only dotfiles --yes WS_BACKED_UP=1"]
    );
}

// --- the same through the Python, compared ------------------------------------------------

#[cfg(unix)]
mod against_python {
    use super::host::{python, settled, state_of};
    use super::*;

    type Setup = fn(&Host);

    /// Each scenario is built twice, identically, and `apply` run through each
    /// implementation where nobody can be asked: the ask-or-refuse matrix.
    fn compare(name: &str, setup: Setup) {
        let Some(python) = python() else { return };
        let py_host = Host::new(&format!("apply-py-{name}"));
        let rs_host = Host::new(&format!("apply-rs-{name}"));
        setup(&py_host);
        setup(&rs_host);
        let mut old = Command::new(&python);
        old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
            .args(["apply", "--force-dotfiles"]);
        py_host.env(&mut old);
        old.env("WSFAKE_RECORD_ENV", "WS_BACKED_UP")
            .env("PYTHONIOENCODING", "utf-8");
        let new = Seen::of(wsa(&rs_host, &["--force-dotfiles"]).output().unwrap());
        let old = Seen::of(old.output().unwrap());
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
        assert_eq!(
            bootstraps(&rs_host),
            bootstraps(&py_host),
            "{name}: what mise was asked"
        );
    }

    fn in_sync(host: &Host) {
        host.write(&src(host), b"one\n");
        host.write(&live(host), b"one\n");
        host.entries(&[RC], "");
        assert_eq!(host.baseline("record").code, 0);
    }

    fn repo_change(host: &Host) {
        in_sync(host);
        host.write(&src(host), b"one\nrepo\n");
        host.entries(&[RC_DIFFERS], "");
    }

    fn local_edit(host: &Host) {
        in_sync(host);
        host.write(&live(host), b"zero\none\nlocal\n\nlast without a newline");
        host.entries(&[RC_DIFFERS], "");
    }

    fn both_changed(host: &Host) {
        in_sync(host);
        let long: String = (1..=40).map(|n| format!("line {n}\n")).collect();
        host.write(
            &src(host),
            long.replace("line 3\n", "three\n")
                .replace("line 30\n", "")
                .as_bytes(),
        );
        host.write(
            &live(host),
            long.replace("line 17\n", "seventeen\nand more\n")
                .as_bytes(),
        );
        host.entries(&[RC_DIFFERS], "");
    }

    fn never_recorded(host: &Host) {
        host.write(&src(host), b"repo\n");
        host.write(&live(host), b"live\n");
        host.write(&host.repo().join("dotfiles/new"), b"not deployed yet\n");
        host.entries(
            &[RC_DIFFERS, ("~/.new", "dotfiles/new", "copy", "missing")],
            "",
        );
    }

    fn binary(host: &Host) {
        in_sync(host);
        host.write(&live(host), b"one\n\x00\xff\n");
        host.entries(&[RC_DIFFERS], "");
    }

    fn a_directory(host: &Host) {
        let (app, there) = (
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
        ] {
            host.write(&app.join(name), format!("{name}\n").as_bytes());
            host.write(&there.join(name), format!("{name}\n").as_bytes());
        }
        let exclude = ", exclude = [\".vendor\", \"*.bak\"]";
        host.entries(
            &[("~/.config/app", "dotfiles/app", "copy", "applied")],
            exclude,
        );
        assert_eq!(host.baseline("record").code, 0);
        host.write(&there.join("edited"), b"edited here\n");
        host.write(&there.join("sub/deep"), b"edited deep\n");
        host.write(&there.join("skip.bak"), b"excluded\n");
        host.write(&app.join("repo-moved"), b"the repo changed\n");
        std::fs::remove_file(app.join("dropped")).unwrap();
        std::fs::remove_file(there.join("deleted")).unwrap();
        host.write(&there.join("unmanaged"), b"mine\n");
        host.entries(
            &[("~/.config/app", "dotfiles/app", "copy", "differs")],
            exclude,
        );
    }

    fn template_edited(host: &Host) {
        host.write(
            &host.repo().join("dotfiles/zshrc.tera"),
            b"# {{ vars.name }}\n",
        );
        host.write(&host.home().join(".zshrc"), b"# me\nalias local=1\n");
        host.write(
            &host.dir.join("diff.txt"),
            b"dotfile differs: ~/.zshrc\n--- ~/.zshrc (current)\n+++ src (desired)\n@@ -1,2 +1 @@\n # me\n-alias local=1\n",
        );
        host.entries(
            &[("~/.zshrc", "dotfiles/zshrc.tera", "template", "differs")],
            "",
        );
    }

    fn template_mode_only(host: &Host) {
        template_edited(host);
        host.write(
            &host.dir.join("diff.txt"),
            b"dotfile differs: ~/.zshrc\n  permissions differ: 0755 (current) -> 0644 (desired)\n",
        );
    }

    fn template_binary(host: &Host) {
        template_edited(host);
        host.write(&host.home().join(".zshrc"), b"# me\ncaf\xe9\n");
        host.write(&host.dir.join("diff.txt"), BINARY.as_bytes());
    }

    fn template_unknown(host: &Host) {
        template_edited(host);
        host.write(
            &host.dir.join("diff.txt"),
            b"--- a\n+++ b\n@@ -1 +1 @@\n-not what is there\n+x\n",
        );
    }

    fn odd_entries(host: &Host) {
        use std::os::unix::fs::PermissionsExt;
        host.write(&host.home().join(".gone"), b"its source is missing");
        host.write(&host.repo().join("dotfiles/link"), b"x");
        host.write(&host.repo().join("dotfiles/exec"), b"same\n");
        host.write(&host.home().join(".exec"), b"same\n");
        std::fs::set_permissions(
            host.home().join(".exec"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        host.entries(
            &[
                ("~/.gone", "dotfiles/absent", "copy", "source_missing"),
                ("~/.link", "dotfiles/link", "symlink", "applied"),
                ("~/.exec", "dotfiles/exec", "copy", "differs"),
            ],
            "",
        );
    }

    fn wrong_root(host: &Host) {
        in_sync(host);
        status_with_root(host, Some("/somewhere/else"));
    }

    fn no_root(host: &Host) {
        in_sync(host);
        host.write(&live(host), b"one\nlocal\n");
        status_with_root(host, None);
    }

    fn mise_exits_3(host: &Host) {
        std::fs::write(host.dir.join("bootstrap.code"), "3").unwrap();
        repo_change(host);
    }

    #[test]
    fn apply_matches_the_python_where_nobody_can_be_asked() {
        for (name, setup) in [
            ("in-sync", in_sync as Setup),
            ("repo-change", repo_change),
            ("local-edit", local_edit),
            ("both-changed", both_changed),
            ("never-recorded", never_recorded),
            ("binary", binary),
            ("a-directory", a_directory),
            ("template-edited", template_edited),
            ("template-mode-only", template_mode_only),
            ("template-unknown", template_unknown),
            ("template-binary", template_binary),
            ("odd-entries", odd_entries),
            ("wrong-root", wrong_root),
            ("no-root", no_root),
            ("mise-exits-3", mise_exits_3),
            ("nothing-managed", |_| {}),
        ] {
            compare(name, setup);
        }
    }

    /// The argument rules, which the Python was given too: the same refusals, word for word,
    /// and the same arguments passed on.
    #[test]
    fn arguments_are_refused_and_passed_on_alike() {
        let Some(python) = python() else { return };
        let passed: &[&[&str]] = &[
            &[
                "--force-dotfiles",
                "--only",
                "tools",
                "--skip=task",
                "-j",
                "4",
                "-j8",
                "-vq",
            ],
            &[
                "--jobs",
                "2",
                "--prune-dotfiles",
                "-n",
                "--",
                "anything",
                "-C",
            ],
        ];
        for (n, args) in REFUSED_ARGS.iter().chain(passed).enumerate() {
            let py_host = Host::new(&format!("apply-py-args-{n}"));
            let rs_host = Host::new(&format!("apply-rs-args-{n}"));
            in_sync(&py_host);
            in_sync(&rs_host);
            let mut old = Command::new(&python);
            old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
                .arg("apply")
                .args(*args);
            py_host.env(&mut old);
            old.env("WSFAKE_RECORD_ENV", "WS_BACKED_UP");
            let (old, new) = (Seen::of(old.output().unwrap()), run(&rs_host, args));
            assert_eq!(
                new.code, old.code,
                "{args:?}\npython: {old:?}\nrust: {new:?}"
            );
            assert_eq!(
                new.code,
                if n < REFUSED_ARGS.len() { 1 } else { 0 },
                "{args:?}: {new:?}"
            );
            assert_eq!(new.err, old.err, "{args:?}");
            assert_eq!(bootstraps(&rs_host), bootstraps(&py_host), "{args:?}");
        }
    }

    /// The deliberate difference (design 5.4): a first check that cannot run. The Python
    /// warned and applied; this stops.
    #[test]
    fn a_check_that_cant_run_is_where_the_two_differ() {
        let Some(python) = python() else { return };
        let host = deployed("differ");
        host.mise_says("template error", 1);
        let mut old = Command::new(&python);
        old.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/ws.py"))
            .arg("apply");
        host.env(&mut old);
        let old = Seen::of(old.output().unwrap());
        assert_eq!(old.code, 0, "{old:?}");
        assert!(old.err.contains("Applying without it"), "{old:?}");
        assert_eq!(bootstraps(&host).len(), 1);
        let new = run(&host, &[]);
        assert_eq!(new.code, 1, "{new:?}");
        assert_eq!(bootstraps(&host).len(), 1); // not asked again
    }

    /// The display diff against Python's difflib on a corpus: same text where there is one
    /// shortest script, and always a patch that turns the old content into the new.
    #[test]
    fn the_diff_shown_agrees_with_difflib_on_a_corpus() {
        let Some(python) = python() else { return };
        let script = r#"
import random, sys
sys.path.insert(0, sys.argv[1])
from wslib import diffs
rnd = random.Random(5)
for n in range(200):
    old = [f"line {i}\n" for i in range(rnd.randint(0, 30))]
    new = list(old)
    for _ in range(rnd.randint(1, 3)):
        pos = rnd.randint(0, len(new))
        if rnd.random() < 0.5 or not new:
            new.insert(pos, f"added {n}.{pos}\n")
        else:
            del new[min(pos, len(new) - 1)]
    a, b = "".join(old).encode(), "".join(new).encode()
    if rnd.random() < 0.2 and a:
        a = a[:-1]
    if rnd.random() < 0.2 and b:
        b = b[:-1]
    if a == b:
        continue
    print(a.hex() or ".", b.hex() or ".", diffs.unified(a, b, "x (live)", "x (repo)").encode().hex())
"#;
        let out = Command::new(&python)
            .args(["-c", script])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws"))
            .env_remove("LD_LIBRARY_PATH")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let unhex = |text: &str| -> Vec<u8> {
            if text == "." {
                return Vec::new();
            }
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                .collect()
        };
        let (mut cases, mut same) = (0, 0);
        for line in String::from_utf8(out.stdout).unwrap().lines() {
            let fields: Vec<Vec<u8>> = line.split(' ').map(unhex).collect();
            let (a, b, theirs) = (&fields[0], &fields[1], &fields[2]);
            let ours = ws::dotfiles::diffs::unified(
                Some(a),
                Some(b),
                "x (live)",
                "x (repo)",
                ws::dotfiles::diffs::Paint::Plain,
            );
            assert_eq!(
                ws::dotfiles::diffs::apply_unified(a, &ours).as_deref(),
                Some(b.as_slice()),
                "{}",
                String::from_utf8_lossy(&ours)
            );
            cases += 1;
            same += usize::from(&ours == theirs);
        }
        assert!(cases > 150, "{cases}");
        // difflib is not a shortest-script differ, so a few may be laid out differently.
        assert!(
            same * 10 >= cases * 9,
            "only {same} of {cases} are the same text"
        );
    }
}
