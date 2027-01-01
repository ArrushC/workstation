//! `ws reconcile`: review each managed file that differs from the repo and decide what to do.
//!
//! Every change is a `Plan` first: the files it writes or deletes, the diff of each, what is
//! backed up, and the baseline it leaves. Nothing is written until the plan is confirmed, and
//! then only if everything it was made from is still as it was. Before any file is written or
//! deleted, live or in the repo, its current bytes go into a backup set; if one cannot be
//! saved, nothing is written. Nothing is committed or pushed: a record or merge leaves the
//! checkout dirty to review with git.
//!
//! Held here, by name:
//!
//! - A rendered file is never copied over its `.tera` template (`plan` refuses the record,
//!   and `execute` refuses any plan that would write a template's source, whatever made it).
//! - ws never `mise dot add`s a directory and never imports a file only the live directory
//!   has: a directory entry is acted on one file at a time, by ws itself.
//! - Conflict markers are never written unattended: a merge with conflicts is not executable
//!   until a person has resolved it in an editor.
//! - Without a baseline nothing is guessed: no action is recommended, and a merge is refused.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde_json::{Value, json};

use super::backup::{self, BackupSet};
use super::diffs::{self, Paint};
use super::hook::snapshot_words;
use super::model::{self, Class, Item, Load, Model};
use super::store::{self, Store, is_sha};
use crate::core::{fs, paths, process, term};
use crate::ui;

const USAGE: &str = "\
usage: ws reconcile [-h] [--list] [--json] [--record PATH [PATH ...]]
                    [--apply PATH [PATH ...]] [--merge PATH [PATH ...]]
                    [--yes] [--backups]
";

const HELP: &str = "
Review each managed dotfile that differs from the repo, and record, apply,
merge, edit or skip it. Without options: an fzf picker with a diff preview.

options:
  -h, --help            show this help message and exit
  --list                print what differs and why, then exit
  --json                the same as JSON
  --record PATH [PATH ...]
                        copy these live files into the repo (copy entries
                        only)
  --apply PATH [PATH ...]
                        replace these live files with the repo's version
  --merge PATH [PATH ...]
                        three-way merge these (needs a baseline)
  --yes                 don't ask before each change (diffs still print)
  --backups             list the backups and how to restore each file
";

pub(crate) fn paint(text: &str, style: &str) -> String {
    term::paint(text, style, term::color_on_stdout())
}

fn red_err(text: &str) {
    eprintln!("{}", term::paint(text, "31", term::color_on_stderr()));
}

/// One file a plan writes, or deletes when `data` is `None`.
#[derive(Debug)]
pub struct Write {
    pub path: PathBuf,
    pub data: Option<Vec<u8>>,
    /// In the checkout (a source), not under the home.
    pub repo_side: bool,
    pub mode: Option<u32>,
}

pub struct Plan<'a> {
    pub action: &'static str,
    pub item: &'a Item,
    pub summary: Vec<String>,
    pub warnings: Vec<String>,
    pub diff: Vec<u8>,
    pub writes: Vec<Write>,
    /// A single-file entry: let mise render or copy it (`mise dot apply -- <target>`).
    pub mise_apply: Option<String>,
    /// What the baseline becomes (`None`: forget it. What mise writes is recorded at the next look).
    pub baseline: Option<Vec<u8>>,
    /// `false`: the plan cannot run (the reason is in the summary).
    pub ok: bool,
    /// A merge whose conflicts nobody has resolved yet: never executable as it is.
    pub conflicts: u32,
    /// Where what a person made of the conflicts lies until it is written, and of a template's after that too. (Only
    /// `settle` removes it: a failure of any other kind does not.)
    pub(crate) resolved: Option<std::mem::ManuallyDrop<Scratch>>,
}

impl Plan<'_> {
    pub fn render(&self, color: bool) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        for line in &self.summary {
            out.extend_from_slice(line.as_bytes());
            out.push(b'\n');
        }
        for warning in &self.warnings {
            out.extend_from_slice(term::paint(&format!("! {warning}"), "33", color).as_bytes());
            out.push(b'\n');
        }
        if !self.diff.is_empty() {
            out.push(b'\n');
            let mut diff = &self.diff[..];
            while let Some(rest) = diff.strip_suffix(b"\n") {
                diff = rest;
            }
            out.extend_from_slice(diff);
            out.push(b'\n');
        }
        out
    }
}

fn labels(item: &Item, home: &Path) -> (String, String) {
    (
        format!("live {}", model::tilde(&item.live, home)),
        format!(
            "repo {}{}",
            model::tilde(&item.source, home),
            if item.entry.template() {
                " (rendered)"
            } else {
                ""
            }
        ),
    )
}

fn unified(a: Option<&[u8]>, b: Option<&[u8]>, a_label: &str, b_label: &str) -> Vec<u8> {
    diffs::unified(a, b, a_label, b_label, Paint::Plain)
}

/// (action, label) pairs for an item, the recommended one first, `skip` last.
pub fn actions_for(item: &Item) -> Vec<(&'static str, &'static str)> {
    let class = item.class();
    let template = item.entry.template();
    let can_merge = class == Class::Both
        && item.base.is_some()
        && matches!((&item.live_data, &item.intended), (Some(live), Some(want))
            if !diffs::is_binary(Some(live)) && !diffs::is_binary(Some(want)));
    let record_label = match class {
        Class::Removed => "record: restore it into the repo",
        Class::Deleted => "record: delete it from the repo too",
        _ => "record: copy the live file into the repo",
    };
    let apply_label = match class {
        Class::Missing => "apply: deploy the repo's version",
        Class::Deleted => "apply: restore it from the repo",
        Class::Removed => "apply: remove the live copy (backed up)",
        Class::Mode => "apply: set the repo's executable bit",
        _ => "apply: overwrite live with the repo's version (backed up)",
    };
    let edit_label = if template {
        "edit: open the template beside your live changes"
    } else {
        "edit: open the live file and its source"
    };
    let record_ok =
        !template && (item.live_data.is_some() || (class == Class::Deleted && item.in_dir()));
    let order: &[&str] = match class {
        Class::Local if template => &["edit", "apply"],
        Class::Local => &["record", "apply", "edit"],
        Class::Repo => &["apply", "edit"],
        Class::Both => match (can_merge, template) {
            (true, true) => &["merge", "edit", "apply"],
            (true, false) => &["merge", "edit", "apply", "record"],
            (false, true) => &["edit", "apply"],
            (false, false) => &["edit", "apply", "record"],
        },
        Class::NoBase if template => &["edit", "apply"],
        Class::NoBase => &["edit", "apply", "record"],
        Class::Missing => &["apply"],
        Class::Deleted if item.in_dir() && !template => &["apply", "record"],
        Class::Deleted => &["apply"],
        Class::Removed => &["apply", "record"],
        Class::Mode => &["apply"],
        Class::Unknown => &["edit", "apply"],
        Class::SourceMissing => &["edit"],
        Class::Sync => &[],
    };
    let mut out = Vec::new();
    for &action in order {
        let label = match action {
            "record" if !record_ok => continue,
            "record" => record_label,
            "apply" => apply_label,
            "edit" => edit_label,
            _ => "merge: three-way merge of live, repo and the last deploy",
        };
        out.push((action, label));
    }
    out.push(("skip", "skip: change nothing"));
    out
}

/// What `action` would do to `item`. Nothing is read from disk here but the modes of the
/// files involved, and for an apply mise cannot be shown a render for, mise's own diff.
pub fn plan<'a>(item: &'a Item, action: &'static str, home: &Path) -> Plan<'a> {
    let tilde = |path: &Path| model::tilde(path, home);
    let (live_l, repo_l) = labels(item, home);
    let class = item.class();
    let mut p = Plan {
        action,
        item,
        summary: vec![format!(
            "{}: {} ({})",
            tilde(&item.live),
            class.label(),
            item.why(home)
        )],
        warnings: Vec::new(),
        diff: Vec::new(),
        writes: Vec::new(),
        mise_apply: None,
        baseline: None,
        ok: true,
        conflicts: 0,
        resolved: None,
    };
    match action {
        "record" => {
            if item.entry.template() {
                p.ok = false;
                p.summary.push(format!(
                    "refused: {} is rendered from {}; a rendered file is never copied over its template. \
                     Use edit to port the change.",
                    tilde(&item.live),
                    tilde(&item.entry.source)
                ));
                return p;
            }
            match &item.live_data {
                None if !item.in_dir() => {
                    p.ok = false;
                    p.summary.push(format!(
                        "refused: to stop managing a whole entry, remove it from {} and delete its source",
                        item.entry
                            .config
                            .as_deref()
                            .map(tilde)
                            .unwrap_or_else(|| "its config".to_string())
                    ));
                    return p;
                }
                None if class != Class::Deleted => {
                    // Not there, and not because it was deleted here: never deployed, or
                    // changed in the repo since. Recording that would delete a source on
                    // no evidence that anyone meant to.
                    p.ok = false;
                    p.summary.push(format!(
                        "refused: {} isn't here to record, and it wasn't deleted here since the last deploy \
                         (apply deploys the repo's version)",
                        tilde(&item.live)
                    ));
                    return p;
                }
                None => {
                    p.writes.push(Write {
                        path: item.source.clone(),
                        data: None,
                        repo_side: true,
                        mode: None,
                    });
                    p.summary.push(format!(
                        "deletes {} from the repo (not committed)",
                        tilde(&item.source)
                    ));
                    p.diff = unified(item.intended.as_deref(), None, &repo_l, "/dev/null");
                }
                Some(live) => {
                    let existing = item.source.exists().then_some(item.source.as_path());
                    p.writes.push(Write {
                        path: item.source.clone(),
                        data: Some(live.clone()),
                        repo_side: true,
                        mode: Some(fs::mode_bits(existing, 0o644)),
                    });
                    p.summary.push(format!(
                        "writes the live content to {} (not committed)",
                        tilde(&item.source)
                    ));
                    p.diff = unified(item.intended.as_deref(), Some(live), &repo_l, &live_l);
                    p.baseline = Some(live.clone());
                }
            }
            if class == Class::Both {
                p.warnings.push(
                    "the repo changed too since the last deploy: recording drops that change (merge keeps both)"
                        .to_string(),
                );
            }
        }
        "apply" => {
            if !item.intended_known && !item.entry.template() {
                p.ok = false;
                return p;
            }
            if item.live_data.is_some() {
                p.summary
                    .push(format!("backs up {} first", tilde(&item.live)));
            }
            if item.intended_known && item.intended.is_none() {
                p.writes.push(Write {
                    path: item.live.clone(),
                    data: None,
                    repo_side: false,
                    mode: None,
                });
                p.summary.push(format!(
                    "deletes {} (the repo no longer has it)",
                    tilde(&item.live)
                ));
                p.diff = unified(item.live_data.as_deref(), None, &live_l, "/dev/null");
                return p;
            }
            if item.in_dir() {
                p.writes.push(Write {
                    path: item.live.clone(),
                    data: item.intended.clone(),
                    repo_side: false,
                    mode: Some(fs::mode_bits(Some(&item.source), 0o644)),
                });
                p.summary.push(format!(
                    "copies {} to {}",
                    tilde(&item.source),
                    tilde(&item.live)
                ));
            } else {
                p.mise_apply = Some(item.entry.target.clone());
                p.summary.push(format!(
                    "runs: {}",
                    process::shell_join(&mise_apply_argv(&item.entry.target, home))
                ));
            }
            if item.intended_known {
                p.diff = unified(
                    item.live_data.as_deref(),
                    item.intended.as_deref(),
                    &live_l,
                    &repo_l,
                );
                p.baseline = item.intended.clone();
            } else {
                p.diff = mise_diff(&item.entry.target);
            }
            if class == Class::Mode {
                p.summary.push(format!(
                    "sets the executable bit to the repo's (0o{:o})",
                    fs::mode_bits(Some(&item.source), 0o644)
                ));
            }
            if matches!(
                class,
                Class::Local | Class::Both | Class::NoBase | Class::Unknown
            ) && item.live_data.is_some()
            {
                p.warnings
                    .push("this replaces the live edit; the backup keeps it".to_string());
            }
        }
        "merge" => {
            let merged = match (&item.live_data, &item.base, &item.intended) {
                (Some(live), Some(base), Some(want)) => {
                    diffs::merge3(live, base, want, [&live_l, "last deploy", &repo_l])
                }
                _ => None,
            };
            let Some((merged, conflicts)) = merged else {
                p.ok = false;
                p.summary.push(
                    "can't merge: it needs the live file, the repo's version, the baseline and git"
                        .to_string(),
                );
                return p;
            };
            merge_plan(&mut p, merged, conflicts, home);
        }
        _ => p.ok = matches!(action, "edit" | "skip"),
    }
    p
}

fn merge_plan(p: &mut Plan, merged: Vec<u8>, conflicts: u32, home: &Path) {
    let item = p.item;
    let tilde = |path: &Path| model::tilde(path, home);
    let (live_l, repo_l) = labels(item, home);
    p.conflicts = conflicts;
    if conflicts > 0 {
        p.warnings.push(format!(
            "{conflicts} conflict(s): you resolve them in the editor before anything is written"
        ));
    }
    p.diff = b"live -> merged\n".to_vec();
    p.diff.extend(unified(
        item.live_data.as_deref(),
        Some(&merged),
        &live_l,
        "merged",
    ));
    if !item.entry.template() {
        p.diff.extend_from_slice(b"\nrepo -> merged\n");
        p.diff.extend(unified(
            item.intended.as_deref(),
            Some(&merged),
            &repo_l,
            "merged",
        ));
    }
    if item.entry.template() {
        // The repo's render is now deployed underneath the local edit: the baseline becomes
        // that render, so the next look reports the remaining difference as a local edit.
        p.baseline = item.intended.clone();
        p.summary.push(format!(
            "writes the merge to {}; the template is unchanged, so port the local part into {} (edit) \
             to keep it on every host",
            tilde(&item.live),
            tilde(&item.entry.source)
        ));
    } else {
        p.writes.push(Write {
            path: item.source.clone(),
            data: Some(merged.clone()),
            repo_side: true,
            mode: Some(fs::mode_bits(Some(&item.source), 0o644)),
        });
        p.baseline = Some(merged.clone());
        p.summary.push(format!(
            "writes the merge to {} (not committed) and {}",
            tilde(&item.source),
            tilde(&item.live)
        ));
    }
    p.writes.push(Write {
        path: item.live.clone(),
        data: Some(merged),
        repo_side: false,
        mode: Some(fs::mode_bits(Some(&item.live), 0o644)),
    });
}

fn mise_apply_argv(target: &str, home: &Path) -> Vec<String> {
    vec![
        "mise".to_string(),
        "-C".to_string(),
        home.to_string_lossy().into_owned(),
        "dot".to_string(),
        "apply".to_string(),
        "--force".to_string(),
        "--yes".to_string(),
        "--".to_string(),
        target.to_string(),
    ]
}

fn mise(args: &[&str]) -> Option<Command> {
    let argv = process::mise_argv(args).ok()?;
    let mut run = Command::new(&argv[0]);
    run.args(&argv[1..]);
    // mise and what it starts inherit nothing of the old hand-off (legacy sanitisation).
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        run.env_remove(name);
    }
    Some(run)
}

/// What `mise dot diff -- <target>` prints, for showing; empty when it cannot be had.
pub(crate) fn mise_diff(target: &str) -> Vec<u8> {
    mise(&["dot", "diff", "--", target])
        .and_then(|mut run| {
            run.env("NO_COLOR", "1")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
        })
        .map(|out| out.stdout)
        .unwrap_or_default()
}

/// Each file a plan was made from, with its content as just read (`None`: not there).
type Checked = Vec<(PathBuf, Option<Vec<u8>>)>;

/// Why a plan is no longer what would happen, when it is not: something it was made from
/// has changed. Every file the item was read from (content and mode: rewritten, created,
/// deleted, re-moded); for a template, mise's render, asked again, so a change to the
/// template or to a variable it uses shows; for a merge, the baseline it merged from; and where copies
/// are kept (`placed`). And, last, whether anything may be changed at all (`store::refuses`).
fn stale(p: &Plan, store: &Store, home: &Path) -> Result<Checked, String> {
    let item = p.item;
    let mut moved = Vec::new();
    // The slow checks first (each is a process or a read of the index), so that the files
    // themselves are read last, immediately before they are backed up and written: a save
    // made while mise renders is then seen by the file check that follows it.
    if item.entry.template()
        && item.intended_known
        && (item.entry.state != "applied" || item.intended != item.live_data)
        && matches!(p.action, "apply" | "merge")
    {
        let again = model::render(&item.entry, item.live_data.as_deref()).ok();
        if again != item.intended {
            moved.push(format!(
                "what mise renders for {}",
                model::tilde(&item.live, home)
            ));
        }
    }
    match placed(store, home) {
        // mise applies whatever its config says this target is now: the same target must still
        // be one entry, of the same kind, from the same source.
        Ok(now) if p.mise_apply.is_some() => {
            let was = &item.entry;
            let of_it = now.entries.iter().filter(|it| it.target == was.target);
            let same = of_it.map(|it| it.source == was.source && it.mode == was.mode);
            if same.collect::<Vec<_>>() != [true] {
                moved.push(format!("what mise's config says {} is", was.target));
            }
        }
        Ok(_) => {}
        Err(why) => moved.push(format!("where copies are kept, or what mise says ({why}),")),
    }
    if p.action == "merge" {
        let on_disk = Store::open_default()
            .ok()
            .and_then(|store| store.content(&item.key));
        if on_disk != item.base {
            moved.push(format!(
                "the baseline of {}",
                model::tilde(&item.live, home)
            ));
        }
    }
    let mut now = Vec::new();
    for (path, seen) in &item.seen {
        match fs::at_last(|| fs::read_bytes(path)) {
            Ok(data) => {
                if fs::fingerprint(path, data.as_deref()) != *seen {
                    moved.push(model::tilde(path, home));
                }
                now.push((path.clone(), data));
            }
            Err(_) => moved.push(model::tilde(path, home)),
        }
    }
    if store::refuses("nothing was changed") {
        moved.push("the baseline index (as said above)".to_string());
    }
    if moved.is_empty() {
        Ok(now)
    } else {
        Err(moved.join(", "))
    }
}

/// Check nothing the plan was made from has changed, back up, write, record the baseline.
/// `true` on success. `false` with nothing written when the plan is stale, is not one that
/// may run, or a backup could not be taken. What a person made of conflicts stays then, and of a template's always.
pub fn execute(p: &mut Plan, store: &mut Store, home: &Path, quiet: bool) -> bool {
    let is_done = carry_out(p, store, home, quiet);
    // (Of a template it is in the live file alone, and an apply that runs beside this can write over that.)
    settle(p.resolved.take(), is_done && !p.item.entry.template());
    is_done
}

/// A person said no to the plan.
pub fn declined(p: &mut Plan) {
    settle(p.resolved.take(), false);
    println!("nothing changed");
}

/// What a person made of conflicts, if there were any: removed where nobody needs it any more, else kept, and it is
/// said where.
fn settle(work: Option<std::mem::ManuallyDrop<Scratch>>, is_over: bool) {
    let Some(work) = work else { return };
    if is_over {
        drop(std::mem::ManuallyDrop::into_inner(work));
    } else {
        let dir = work.0.display();
        red_err(&format!("what you made of the conflicts is kept: {dir}"));
    }
}

fn carry_out(p: &mut Plan, store: &mut Store, home: &Path, quiet: bool) -> bool {
    let item = p.item;
    let tilde = |path: &Path| model::tilde(path, home);
    if !p.ok || p.conflicts > 0 {
        red_err("nothing written: this plan is not one that can run as it is.");
        return false;
    }
    // Whatever made the plan: nothing in the repo is written for a template entry.
    if item.entry.template() && p.writes.iter().any(|w| w.repo_side) {
        red_err(&format!(
            "nothing written: {} is a template; a rendered file is never copied over it.",
            tilde(&item.entry.source)
        ));
        return false;
    }
    let deploys = p.mise_apply.is_some() || p.writes.iter().any(|w| !w.repo_side);
    if deploys && discloses(&item.seen, "nothing written") {
        return false;
    }
    let link = |path: &Path| path.symlink_metadata().is_ok_and(|meta| meta.is_symlink());
    // What mise is asked to apply gets the protection ws's own writes get: mise, forced,
    // replaces a link with a file just as a rename would.
    if p.mise_apply.is_some() && link(&item.live) {
        red_err(&format!(
            "nothing written: {} is a symbolic link, and ws does not have a link replaced with a file. \
             Change what it points at, or remove the link, then look again.",
            tilde(&item.live)
        ));
        return false;
    }
    for w in &p.writes {
        // Only inside the entry: its live path or its source, and no `..` on the way.
        let root = if w.repo_side {
            &item.entry.source
        } else {
            &item.entry.path
        };
        let inside = w.path.starts_with(root)
            && !w
                .path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir));
        if !inside {
            red_err(&format!(
                "nothing written: {} is outside {}.",
                tilde(&w.path),
                item.entry.target
            ));
            return false;
        }
        // A link is not replaced by a file: what it points at is someone's own arrangement,
        // and a backup of the content would not bring the link back.
        if link(&w.path) {
            red_err(&format!(
                "nothing written: {} is a symbolic link, and ws does not replace a link with a file. \
                 Change what it points at, or remove the link, then look again.",
                tilde(&w.path)
            ));
            return false;
        }
    }
    // (What another `ws reconcile` writes meanwhile may be in no copy of either, and this one could replace it.)
    let fails = |why| red_err(&format!("nothing written: {why}"));
    let Ok(_alone) = store.lock_changes().map_err(fails) else {
        return false;
    };
    let now = match stale(p, store, home) {
        Ok(now) => now,
        Err(moved) => {
            red_err(&format!(
                "nothing written: {moved} changed after this plan was made, so it no longer shows what \
                 would be written. Look at it again and choose afresh."
            ));
            return false;
        }
    };
    let repo = match paths::repo() {
        Ok(repo) => repo,
        Err(error) => {
            red_err(&format!("nothing written: {error:#}"));
            return false;
        }
    };
    // Every file about to be written or deleted, live or in the repo: the content just
    // checked goes into the backup set first. One that cannot be saved stops everything.
    let mut set = BackupSet::new(
        store.root(),
        &format!("reconcile-{}", p.action),
        &repo,
        home,
    );
    let mut to_keep: Vec<&Path> = p.writes.iter().map(|w| w.path.as_path()).collect();
    if p.mise_apply.is_some() {
        to_keep.push(&item.live);
    }
    for &path in &to_keep {
        let checked = now.iter().find(|(seen, _)| seen == path);
        let data = match checked {
            Some((_, data)) => data.clone(),
            None => match fs::read_bytes(path) {
                Ok(data) => data,
                Err(error) => {
                    red_err(&format!(
                        "nothing written: couldn't read {} to back it up ({}).",
                        tilde(path),
                        model::describe(&error)
                    ));
                    return false;
                }
            },
        };
        let Some(data) = data else { continue };
        if let Err(error) = set.save(path, Some(&data), "") {
            red_err(&format!(
                "nothing written: couldn't back up {} ({}).",
                tilde(path),
                model::describe(&error)
            ));
            report_backup(&set);
            return false;
        }
    }
    // Writing the copies took time. Everything is checked once more, now that the copies
    // exist and before anything is changed: a file saved meanwhile, live or in the repo, is
    // not the file that was copied.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("WS_DEBUG_EDIT_AFTER_BACKUP") {
        let _ = std::fs::write(path, b"saved while the backup was written\n");
    }
    #[cfg(debug_assertions)]
    if let Some(program) = std::env::var_os("WS_DEBUG_RUN_AFTER_BACKUP") {
        let _ = Command::new(program).status();
    }
    // (Read whole, however large it is: so was the copy. What mise writes is looked at below.)
    let seen = |w: &Write| {
        let path = tilde(&w.path);
        let why = |it| format!("{path} cannot be compared with what is in the backup ({it}).");
        fs::seen_at_last(&w.path, u64::MAX).map_err(why)
    };
    let before: Result<Vec<_>, _> = p.writes.iter().map(seen).collect();
    let still = stale(p, store, home).map_err(|moved| {
        format!(
            "{moved} changed while the backup was being written, so the plan no longer shows what would \
             be written. Look at it again and choose afresh."
        )
    });
    let before = match (still, before) {
        (Ok(_), Ok(before)) => before,
        (still, before) => {
            // (Of one that cannot be read the first says only that it changed.)
            let why = [still.err(), before.err()].map(Option::unwrap_or_default);
            red_err(&format!("nothing written: {}", why.join(" ").trim()));
            report_backup(&set);
            return false;
        }
    };
    #[cfg(test)]
    fs::cut_short::reached("to be changed");
    let kept = store.root().join("kept");
    let mut written: Vec<String> = Vec::new();
    for (w, before) in p.writes.iter().zip(&before) {
        let done = match &w.data {
            None => fs::remove_seen(&w.path, before),
            Some(data) => {
                // (mise deploys every file of a directory that it deploys from, and none from the root. A live
                // file's own directory it only writes to, unless a person has it record that directory whole.)
                let by = w.path.parent().filter(|_| !w.repo_side).unwrap_or(&repo);
                fs::atomic_write_by([by, &kept], &w.path, data, w.mode, before)
            }
        };
        if let Err(error) = done {
            red_err(&format!(
                "stopped: couldn't write {} ({}). {} What was there before is in the backup.",
                tilde(&w.path),
                model::describe(&error),
                if written.is_empty() {
                    "Nothing else was written.".to_string()
                } else {
                    format!("Already written: {}.", written.join(", "))
                }
            ));
            report_backup(&set);
            return false;
        }
        written.push(tilde(&w.path));
    }
    if let Some(target) = &p.mise_apply {
        // (The last look that ws has, at the file here and the one in the repo: from here on it is mise that writes.)
        if let Some((path, _)) = item.seen.iter().find(|it| !fs::is_as_seen(it)) {
            red_err(&format!("stopped: {}: {}.", tilde(path), fs::SAVED));
            report_backup(&set);
            return false;
        }
        // ws backed the file up above; the pre-dotfiles hook needn't take a second copy.
        let ran = mise(&["dot", "apply", "--force", "--yes", "--", target]).and_then(|mut run| {
            run.env("WS_BACKED_UP", "1");
            let _ = std::io::stdout().flush();
            if quiet {
                run.stdin(Stdio::null()).output().ok()
            } else {
                run.status().ok().map(|status| std::process::Output {
                    status,
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                })
            }
        });
        match ran {
            Some(out) if out.status.success() => {}
            other => {
                let code = other
                    .as_ref()
                    .and_then(|out| out.status.code())
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "it could not be started".to_string());
                red_err(&format!("mise dot apply failed (exit {code})"));
                if let Some(out) = other.filter(|out| !out.stderr.is_empty()) {
                    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
                }
                report_backup(&set); // even when quiet: the way back is needed
                return false;
            }
        }
    }
    match &p.baseline {
        Some(data) => {
            store.record(&item.key, data, &item.entry.target, p.action);
        }
        None if p.action == "apply" || (p.action == "record" && item.live_data.is_none()) => {
            store.forget(&item.key);
        }
        None => {}
    }
    // (The baseline is a copy as well, and mise can have taken a while.)
    let is_placed = placed(store, home).map_err(|why| term::warn(&why));
    let is_unsaved = (is_placed.is_err() || !store.save()) && !store.read_only();
    if is_unsaved {
        term::warn(&format!(
            "the baseline of {} could not be saved, as said above; the files were written. The next \
             look will show it against the old baseline.",
            tilde(&item.live)
        ));
    }
    if !quiet {
        let (done, style) = if is_unsaved {
            ("written, but not recorded", "33")
        } else {
            ("done", "32")
        };
        println!(
            "{}",
            paint(
                &format!("{done}: {} {}", p.action, tilde(&item.live)),
                style
            )
        );
        if p.writes.iter().any(|w| w.repo_side) {
            println!("  review and commit: git -C {} diff", tilde(&repo));
        }
        report_backup(&set);
    }
    true
}

pub(crate) fn report_backup(set: &BackupSet) {
    let Some(dir) = set.dir().filter(|_| !set.saved.is_empty()) else {
        return;
    };
    println!("  backup: {}", dir.display());
    for (original, copy) in &set.saved {
        println!(
            "{}",
            paint(
                &format!(
                    "    restore: {}",
                    backup::restore_hint(
                        &copy.to_string_lossy(),
                        &original.to_string_lossy(),
                        set.mode(original)
                    )
                ),
                "2"
            )
        );
    }
}

pub(crate) use crate::core::fs::Scratch;

/// Open the merge result in the editor until no conflict markers are left, and return the
/// plan for what the person saved. `None`: aborted, nothing to write.
pub fn resolve_conflicts<'a>(
    p: &Plan<'a>,
    store: &Store,
    editor: Option<&str>,
    home: &Path,
) -> Option<Plan<'a>> {
    if store::refuses("nothing was opened") {
        return None;
    }
    let fails = |why| red_err(&format!("nothing was opened: {why}"));
    placed(store, home).map_err(fails).ok()?;
    let item = p.item;
    let merged = p.writes.iter().find(|w| !w.repo_side)?.data.clone()?;
    // (Not where others clean up: a person's work is in it.)
    let kept = paths::state_dir().ok()?.join("dotfiles").join("kept");
    let fails = |why| red_err(&format!("nothing was opened: {}: {why}", kept.display()));
    let scratch = fs::own_dir(&kept).and_then(|()| Scratch::within(&kept, "resolve-"));
    let scratch = scratch.map_err(fails).ok()?;
    let name = item.live.file_name()?.to_string_lossy().into_owned();
    let path = scratch.0.join(format!("{name}.merged"));
    let begun = fs::atomic_write(&path, &merged, Some(fs::PRIVATE));
    begun.map_err(fails).ok()?;
    let scratch = std::mem::ManuallyDrop::new(scratch);
    let data = loop {
        let ended = ui::edit(std::slice::from_ref(&path), editor);
        let is_fine = ended.is_some_and(|status| status.success());
        let question = "Conflict markers are still in the file. Edit again? (no aborts the merge)";
        // An editor that ended in failure may have left the file half written: that is not a resolution.
        // (One that cannot be started leaves what was saved in it before.)
        let why = match std::fs::read(&path) {
            Ok(data) if is_fine && !diffs::has_conflict_markers(&data) => break data,
            Ok(_) if is_fine && ui::confirm(question, true) => continue,
            Ok(_) if is_fine => "it still has conflicts".to_string(),
            Ok(_) => "the editor ended in failure".to_string(),
            Err(error) => format!("what was saved cannot be read ({error})"),
        };
        eprintln!("ws: {why}, so the merge is aborted: nothing written");
        // (Also what the editor had not saved, where it has left that in a file of its own.)
        let has_more = fs::entries(&scratch.0).map_or(true, |all| all.len() > 1);
        let is_same = fs::read_bytes(&path).ok().flatten().as_ref() == Some(&merged);
        settle(Some(scratch), is_same && !has_more);
        return None;
    };
    let mut fresh = Plan {
        action: "merge",
        item,
        summary: p.summary[..1].to_vec(),
        warnings: Vec::new(),
        diff: Vec::new(),
        writes: Vec::new(),
        mise_apply: None,
        baseline: None,
        ok: true,
        conflicts: 0,
        resolved: Some(scratch),
    };
    merge_plan(&mut fresh, data, 0, home);
    Some(fresh)
}

/// Open what there is to edit for an item. ws writes nothing here, but the person will.
pub fn edit_item(item: &Item, editor: Option<&str>, home: &Path) {
    if store::refuses("nothing was opened") {
        return;
    }
    if item.entry.template() {
        let mut files = vec![item.entry.source.clone()];
        let scratch = Scratch::new("ws-template-").ok();
        if let (Some(scratch), Some(want), Some(live)) = (&scratch, &item.intended, &item.live_data)
        {
            let mut note = format!(
                "# Live changes to {} that its template doesn't have yet.\n\
                 # Port what you want to keep into {} (the file beside\n\
                 # this one), save, and quit: ws reconcile renders the template again and compares.\n\
                 # Never paste the rendered file over the template: it would bake in this host's values.\n\n",
                model::tilde(&item.live, home),
                model::tilde(&item.entry.source, home)
            )
            .into_bytes();
            note.extend(unified(Some(want), Some(live), "rendered", "live"));
            let path = scratch.0.join("local-changes.diff");
            if fs::atomic_write(&path, &note, Some(fs::PRIVATE)).is_ok() {
                files.push(path);
            }
        }
        println!(
            "template: {}  (renders to {})",
            model::tilde(&item.entry.source, home),
            model::tilde(&item.live, home)
        );
        ui::edit(&files, editor);
        return;
    }
    let mut files: Vec<PathBuf> = [&item.live, &item.source]
        .into_iter()
        .filter(|path| path.exists())
        .cloned()
        .collect();
    if files.is_empty()
        && let Some(config) = &item.entry.config
    {
        files.push(config.clone());
    }
    ui::edit(&files, editor);
}

/// The newest pre-apply backup of the last week that has not been mentioned yet: said once
/// (a `.seen` file marks the set), and never calling a file a local edit without a baseline.
pub(crate) fn recent_snapshot_note(store_root: &Path) -> String {
    for (dir, entries) in backup::backup_sets(store_root).into_iter().take(5) {
        let name = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.contains("-pre-apply") || entries.is_empty() || dir.join(".seen").exists() {
            continue;
        }
        let Some(when) = name
            .get(..15)
            .and_then(|stamp| chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").ok())
        else {
            continue;
        };
        if chrono::Local::now().naive_local() - when > chrono::Duration::days(7) {
            continue;
        }
        let mut counts = std::collections::BTreeMap::new();
        for entry in &entries {
            *counts.entry(entry.why.clone()).or_insert(0) += 1;
        }
        let _ = std::fs::write(dir.join(".seen"), b"");
        return format!(
            "the apply at {} overwrote {}; backed up in {} (ws reconcile --backups)",
            when.format("%Y-%m-%d %H:%M"),
            snapshot_words(&counts),
            dir.display()
        );
    }
    String::new()
}

/// The items a command-line path names: one live file, or every file of an entry. A path may
/// be spelt `~/x`, absolute, relative to the working directory, as a baseline key or as
/// mise's target.
fn matching<'a>(model: &'a Model, spec: &str, home: &Path) -> Vec<&'a Item> {
    let trimmed = spec.trim_end_matches(['/', '\\']);
    let want = if trimmed.is_empty() { spec } else { trimmed };
    let path = if want.starts_with('~') {
        model::expand(want, home)
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(want))
            .unwrap_or_else(|_| PathBuf::from(want))
    };
    // One meaning at a time, the path first: a name that is a file here and also another
    // file's baseline key must not act on both.
    let by_path: Vec<&Item> = model
        .items
        .iter()
        .filter(|item| item.live == path || item.entry.path == path)
        .collect();
    if !by_path.is_empty() {
        return by_path;
    }
    model
        .items
        .iter()
        .filter(|item| item.key == want || item.entry.target == want)
        .collect()
}

fn edit_field(edit: &Value, name: &str) -> String {
    match edit.get(name) {
        Some(Value::String(text)) => text.clone(),
        // As Python prints a missing or non-text field.
        None | Some(Value::Null) => "None".to_string(),
        Some(other) => other.to_string(),
    }
}

pub(crate) fn edit_words(edit: &Value) -> (String, String, String) {
    (
        edit_field(edit, "path"),
        edit_field(edit, "edit"),
        edit_field(edit, "state"),
    )
}

fn listing(model: &Model, as_json: bool, store_root: &Path, home: &Path) {
    let pending = model.pending();
    if as_json {
        let items: Vec<Value> = pending
            .iter()
            .map(|item| {
                json!({
                    "target": model::tilde(&item.live, home),
                    "entry": item.entry.target,
                    "mode": item.entry.mode,
                    "class": item.class().label(),
                    "why": item.why(home),
                    "baseline": item.has_base,
                    "actions": actions_for(item).iter().map(|(action, _)| *action).collect::<Vec<_>>(),
                })
            })
            .collect();
        let edits: Vec<Value> = model
            .edits
            .iter()
            .map(|edit| {
                json!({
                    "path": edit.get("path").cloned().unwrap_or(Value::Null),
                    "edit": edit.get("edit").cloned().unwrap_or(Value::Null),
                    "state": edit.get("state").cloned().unwrap_or(Value::Null),
                })
            })
            .collect();
        let doc = json!({
            "items": items,
            "edits": edits,
            "in_sync": model.items.len() - pending.len(),
        });
        println!("{}", store::python_json(&doc));
        return;
    }
    if pending.is_empty() && model.edits.is_empty() {
        println!(
            "Nothing to reconcile: all {} managed files match the repo.",
            model.items.len()
        );
    }
    for item in pending {
        println!(
            "{:<9} {}  ({})",
            item.class().tag().0,
            model::tilde(&item.live, home),
            item.why(home)
        );
    }
    for edit in &model.edits {
        let (path, kind, state) = edit_words(edit);
        println!("{:<9} {path}  ({kind} {state})", "edit");
    }
    let note = recent_snapshot_note(store_root);
    if !note.is_empty() {
        println!("{note}");
    }
}

/// The command line, as the Python's argparse read it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    list: bool,
    json: bool,
    yes: bool,
    backups: bool,
    help: bool,
    record: Option<Vec<String>>,
    apply: Option<Vec<String>>,
    merge: Option<Vec<String>>,
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    const LONG: [&str; 8] = [
        "--help",
        "--list",
        "--json",
        "--record",
        "--apply",
        "--merge",
        "--yes",
        "--backups",
    ];
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let mut parsed = Args::default();
    let mut unrecognized: Vec<String> = Vec::new();
    let mut at = 0;
    while at < args.len() {
        let arg = &args[at];
        at += 1;
        if arg == "--" {
            unrecognized.push(arg.clone());
            unrecognized.extend(args[at..].iter().cloned());
            break;
        }
        if arg == "-h" {
            parsed.help = true;
            return Ok(parsed);
        }
        if !arg.starts_with("--") {
            unrecognized.push(arg.clone());
            continue;
        }
        let (name, explicit) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let found: Vec<&str> = if LONG.contains(&name) {
            vec![name]
        } else {
            LONG.into_iter()
                .filter(|long| long.starts_with(name))
                .collect()
        };
        let option = match found.as_slice() {
            [] => {
                unrecognized.push(arg.clone());
                continue;
            }
            [one] => *one,
            many => {
                return Err(format!(
                    "ambiguous option: {name} could match {}",
                    many.join(", ")
                ));
            }
        };
        match option {
            "--record" | "--apply" | "--merge" => {
                let mut values = Vec::new();
                match explicit {
                    Some(value) => values.push(value),
                    None => {
                        while at < args.len() && !(args[at].starts_with('-') && args[at].len() > 1)
                        {
                            values.push(args[at].clone());
                            at += 1;
                        }
                    }
                }
                if values.is_empty() {
                    return Err(format!("argument {option}: expected at least one argument"));
                }
                match option {
                    "--record" => parsed.record = Some(values),
                    "--apply" => parsed.apply = Some(values),
                    _ => parsed.merge = Some(values),
                }
            }
            flag => {
                if let Some(value) = explicit {
                    let shown = if flag == "--help" { "-h/--help" } else { flag };
                    return Err(format!(
                        "argument {shown}: ignored explicit argument '{value}'"
                    ));
                }
                match flag {
                    "--help" => {
                        parsed.help = true;
                        return Ok(parsed);
                    }
                    "--list" => parsed.list = true,
                    "--json" => parsed.json = true,
                    "--yes" => parsed.yes = true,
                    _ => parsed.backups = true,
                }
            }
        }
    }
    if !unrecognized.is_empty() {
        return Err(format!(
            "unrecognized arguments: {}",
            unrecognized.join(" ")
        ));
    }
    Ok(parsed)
}

fn die(message: &str) -> ExitCode {
    eprintln!("ws: {message}");
    ExitCode::FAILURE
}

/// Why nothing may be put in the store: it lies in a directory that is an entry of mise's, on either side, or in
/// the checkout, links followed, or would once it is made; or that cannot be told. It has copies of private files,
/// which would be deployed, recorded as dotfiles or committed.
pub(crate) fn exposed(store: &Store, model: &Model) -> Option<String> {
    // (Some disks take no notice of case, also on Linux those of Windows: so none is taken of it here.)
    let real = |dir: &Path| match fs::resolved(dir) {
        Ok(real) => Ok(PathBuf::from(real.to_string_lossy().to_uppercase())),
        Err(error) => Err(format!("what {} is cannot be told: {error}", dir.display())),
    };
    let is_safe = || {
        // (A person can have made a link of what is in the store, too. `kept` takes none.)
        let own = ["", "backups", "blobs"].map(|name| real(&store.root().join(name)));
        let own = own.into_iter().collect::<Result<Vec<_>, _>>()?;
        let repo = paths::repo().ok();
        let managed = model.entries.iter().flat_map(|it| [&it.path, &it.source]);
        let around = managed.chain(&model.others).chain(&repo);
        // (What has no name has nothing in it: mise names no source for a file that it tracks.)
        for dir in around.filter(|dir| !dir.as_os_str().is_empty()) {
            let managed = real(dir)?;
            if own.iter().any(|own| own.starts_with(&managed)) {
                return Err(format!("its state directory leads into {}", dir.display()));
            }
        }
        Ok(())
    };
    let why = is_safe().err()?;
    Some(format!(
        "ws would keep copies of private files in what mise manages or git has, or may: {why}. Have its state \
         directory elsewhere (WS_STATE_DIR), and look at what is in this one by now"
    ))
}

/// Whether mise would deploy a copy of a private file, going by what was `seen` (of each item the live file, then the
/// source), which is said with what does not happen then (`so`). A `ws` before 0.3.1 kept its state wherever it was told
/// to, also in the source of an entry. The copies are known by their names, as the state directory may be another one by
/// now: a file in a directory with the name of a backup set, or a stored content, whose name is the digest of what it holds
/// (or `.<digest>.ws-tmp-…`, where its writing was ended).
pub(crate) fn discloses(seen: &[(PathBuf, fs::Fingerprint)], so: &str) -> bool {
    let repo = paths::repo().unwrap_or_default();
    let is_copy = |(path, was): &&(PathBuf, fs::Fingerprint)| {
        // (None: it is not in the repo.)
        let Some((digest, _)) = was else { return false };
        // (What the checkout itself lies in says nothing.)
        let path = path.strip_prefix(&repo).unwrap_or(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let (begun, _) = name.split_once(".ws-tmp-").unwrap_or_default();
        let mut dirs = path.ancestors().skip(1).filter_map(Path::file_name);
        // (A stored content that cannot be read now is known by its name alone, and so it is in the directory where a
        // store has them: git can have changed its line ends.)
        let is_kept = path.with_file_name("").ends_with("dotfiles/blobs") || digest.is_empty();
        let is_stored = name == digest.as_str() || is_kept && is_sha(&name);
        is_stored || begun.get(1..).is_some_and(is_sha) || dirs.any(backup::is_set)
    };
    let Some((copy, _)) = seen.iter().skip(1).step_by(2).find(is_copy) else {
        return false;
    };
    let copy = copy.display();
    term::fail(&format!(
        "{so}: mise may deploy what looks like private files that an older ws kept a copy of: {copy}. Nothing was \
         moved or deleted. Move the directories with such copies (`backups`, `blobs`, `kept`, or all of that state \
         directory) to a private place that is neither managed nor in the checkout, have WS_STATE_DIR name another one \
         if ws still uses it, see what git has of them and what was deployed, and run this again. (No variable changes that.)"
    ));
    true
}

/// Whether mise would deploy a copy of a private file, where the check could not run or is not made. Where nobody can
/// tell, it may. Either is said, with what does not happen then (`so`).
pub(crate) fn may_disclose(asked: &[String], so: &str) -> bool {
    let seen = sources(asked).inspect_err(|why| {
        term::fail(&format!(
            "{so}: whether mise would deploy copies of private files cannot be told: {why}. Repair that and run this again: \
             `mise dot status --json` has to name each source, and ws to look through it. (WS_NO_BACKUP=1 does not change that.)"
        ));
    });
    seen.map_or(true, |seen| discloses(&seen, so))
}

/// What `discloses` goes by then: all that lies in the sources of the entries that are `asked` for (none: of every one),
/// whatever ws makes of the rest. Where one of the words is the target of none (another spelling, a file that is not
/// managed yet, the value of an option), it may be any of those that mise names, and every file in the checkout.
///
/// All of it, or why not: what mise does not say, what is not there and what cannot be listed to its end is never taken
/// for nothing. A file that cannot be read is known by its name (mise cannot read it either). An entry that makes links
/// deploys no copies, here as in the check itself, and mise names no source for what it only tracks or removes.
fn sources(asked: &[String]) -> Result<Vec<(PathBuf, fs::Fingerprint)>, String> {
    let home = paths::home().unwrap_or_default();
    let repo = paths::repo().unwrap_or_default();
    // (What is relative mise takes from where it is started for: the home.)
    let full = |text: &str| home.join(model::expand(text, &home));
    let named = |file: &Value, at: &str| file[at].as_str().filter(|it| !it.is_empty()).map(full);
    let asked: Vec<_> = asked.iter().map(|arg| Some(full(arg))).collect();
    let is_asked = |file: &&Value| asked.is_empty() || asked.contains(&named(file, "target"));
    let doc = model::status()?;
    let files = doc["files"].as_array().ok_or("mise lists no files")?;
    let others = ["symlink", "symlink-each", "track", "absent"];
    let copied = |it: &&Value| !others.contains(&it["mode"].as_str().unwrap_or_default());
    let (mut files, rest): (Vec<_>, Vec<_>) = files.iter().filter(copied).partition(is_asked);
    let is_any = files.len() < asked.len();
    files.extend(rest.into_iter().filter(|_| is_any));
    // (The one that the check itself goes by.)
    let first = |it: &Value| named(&it["origin"], "source").or_else(|| named(it, "source"));
    let source = |it| first(it).ok_or_else(|| format!("mise names no source for {}", it["target"]));
    let mut left: Vec<_> = files.into_iter().map(source).collect::<Result<_, _>>()?;
    left.extend(is_any.then(|| repo.clone()));
    let mut seen = Vec::new();
    while let Some(path) = left.pop() {
        let says = |error| format!("{}: {error}", path.display());
        let is = path.metadata().map_err(says)?;
        if is.is_dir() {
            // (No link in there but to a file: mise copies no other. Nor what git's LFS has of the checkout or a
            // submodule: those files have the digest of what they hold for a name, too. And a file of another kind is
            // passed over below.)
            let all = fs::entries(&path).map_err(says)?;
            let (all, git) = (all.iter().map(|it| it.path()), repo.join(".git"));
            let is_lfs = |it: &PathBuf| it.starts_with(&git) && it.ends_with("lfs");
            left.extend(all.filter(|it| !(is_lfs(it) || it.is_symlink() && !it.is_file())));
        } else if is.is_file() {
            let is = fs::fingerprint(&path, fs::read_bytes(&path).unwrap_or_default().as_deref());
            seen.extend([(PathBuf::new(), None), (path, is)]);
        }
    }
    Ok(seen)
}

/// What mise manages now, where copies may be kept in the store; or why that is not so, or cannot be told. It is asked
/// right before they are written: since the last look a person may have taken their time over a question.
pub(crate) fn placed(store: &Store, home: &Path) -> Result<Model, String> {
    let model = model::load(store, Load { status: None, home });
    let error = model.errors.first().cloned();
    let why = error.or_else(|| exposed(store, &model));
    why.map_or(Ok(model), Err)
}

/// What there is to reconcile, and what agrees by now recorded. Where the store is `exposed` nothing is
/// recorded, and that is an error where something is `to_change`.
pub(crate) fn looked_at(store: &mut Store, home: &Path, to_change: bool) -> Model {
    let mut model = model::look(store, home);
    if !model.errors.is_empty() {
        return model;
    }
    model.render_templates();
    match exposed(store, &model) {
        Some(why) if to_change => model.errors.push(format!("nothing was changed: {why}")),
        Some(why) => term::warn(&format!("nothing is recorded: {why}")),
        None => {
            model::record_agreed(&model, store, "observe");
        }
    }
    model
}

pub fn main(args: &[OsString]) -> ExitCode {
    let args = match parse(args) {
        Ok(args) => args,
        Err(problem) => {
            eprint!("{USAGE}");
            eprintln!("ws reconcile: error: {problem}");
            return ExitCode::from(2);
        }
    };
    if args.help {
        print!("{USAGE}{HELP}");
        return ExitCode::SUCCESS;
    }
    let direct: Vec<(&'static str, &Vec<String>)> = [
        ("record", &args.record),
        ("apply", &args.apply),
        ("merge", &args.merge),
    ]
    .into_iter()
    .filter_map(|(action, specs)| specs.as_ref().map(|specs| (action, specs)))
    .collect();
    let interactive = term::interactive();
    let has_fzf = process::which("fzf").is_some();
    let editor = std::env::var("WS_EDITOR").ok();
    let only_lists = direct.is_empty() && (args.list || args.json || !interactive || !has_fzf);
    if !(only_lists || args.backups) && store::refuses("nothing was changed") {
        return ExitCode::FAILURE;
    }
    let (mut store, home) = match (Store::open_default(), paths::home()) {
        (Ok(store), Ok(home)) => (store, home),
        (Err(error), _) | (_, Err(error)) => return die(&format!("{error:#}")),
    };
    if store.foreign() {
        eprintln!(
            "ws: {} belongs to another home; baselines are read-only here",
            store.index_path().display()
        );
    }
    if args.backups {
        let sets = backup::backup_sets(store.root());
        if sets.is_empty() {
            println!("no backups yet");
        }
        for (dir, entries) in sets {
            println!("{}", dir.display());
            for entry in entries {
                let why = if entry.why.is_empty() {
                    String::new()
                } else {
                    format!("  ({})", entry.why)
                };
                println!(
                    "  {}{why}\n    {}",
                    entry.original,
                    backup::restore_hint(&entry.backup, &entry.original, &entry.mode)
                );
            }
        }
        return ExitCode::SUCCESS;
    }
    if direct.is_empty() && !only_lists {
        return super::session::run(store, editor, &home);
    }
    let model = looked_at(&mut store, &home, !only_lists);
    if !model.errors.is_empty() {
        return die(&model.errors.join("; "));
    }
    if direct.is_empty() {
        if !(args.list || args.json) {
            if !interactive {
                eprintln!("(not a terminal: listing only; run ws reconcile in a terminal to act)");
            } else {
                eprintln!(
                    "(fzf not found: listing only; act with ws reconcile --record/--apply/--merge <path>)"
                );
            }
        }
        listing(&model, args.json, store.root(), &home);
        return ExitCode::SUCCESS;
    }
    let mut failed = false;
    for (action, specs) in direct {
        for spec in specs {
            let items: Vec<&Item> = matching(&model, spec, &home)
                .into_iter()
                .filter(|item| item.class() != Class::Sync)
                .collect();
            if items.is_empty() {
                eprintln!("ws: nothing to {action} for {spec}");
                failed = true;
            }
            for item in items {
                let mut p = plan(item, action, &home);
                if p.ok && p.conflicts > 0 {
                    if !interactive {
                        let _ = std::io::stdout().write_all(&p.render(false));
                        println!();
                        eprintln!(
                            "ws: {}: the merge has conflicts; run ws reconcile in a terminal to resolve them",
                            model::tilde(&item.live, &home)
                        );
                        failed = true;
                        continue;
                    }
                    match resolve_conflicts(&p, &store, editor.as_deref(), &home) {
                        Some(resolved) => p = resolved,
                        None => {
                            failed = true;
                            continue;
                        }
                    }
                }
                let _ = std::io::stdout().write_all(&p.render(term::color_on_stdout()));
                println!();
                if !p.ok {
                    failed = true;
                    continue;
                }
                let question = format!("{action} {}?", model::tilde(&item.live, &home));
                if args.yes || ui::confirm(&question, false) {
                    failed |= !execute(&mut p, &mut store, &home, false);
                } else {
                    declined(&mut p);
                }
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Args, String> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        parse(&args)
    }

    /// The guard of last resort, which no plan `plan` makes can reach: whatever a plan
    /// says, nothing in the repo is written for a template entry, and nothing outside the entry.
    #[test]
    fn execute_refuses_to_write_a_templates_source_or_outside_the_entry() {
        use std::rc::Rc;
        let dir = std::env::temp_dir().join(format!("ws-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let (tera, live) = (dir.join("repo/x.tera"), dir.join("home/.x"));
        std::fs::write(&tera, "{{ a }}\n").unwrap();
        std::fs::write(&live, "rendered\n").unwrap();
        let item_for = |mode: &str| Item {
            entry: Rc::new(model::Entry {
                target: "~/.x".into(),
                path: live.clone(),
                source: tera.clone(),
                mode: mode.into(),
                state: "differs".into(),
                config: None,
                exclude: vec![],
            }),
            live: live.clone(),
            source: tera.clone(),
            key: ".x".into(),
            live_data: Some(b"rendered\n".to_vec()),
            intended: Some(b"rendered\n".to_vec()),
            intended_known: true,
            base: None,
            has_base: false,
            exec_diff: false,
            note: String::new(),
            seen: Vec::new(),
        };
        let mut store = Store::open(&dir.join("state"), &dir.join("home").to_string_lossy());
        let home = dir.join("home");
        for (mode, path, repo_side) in [
            ("template", tera.clone(), true),
            ("copy", dir.join("repo/other"), true),
            ("copy", dir.join("home/.x/../.y"), false),
        ] {
            let item = item_for(mode);
            let mut p = plan(&item, "skip", &home);
            p.action = "record";
            p.writes.push(Write {
                path: path.clone(),
                data: Some(b"rendered\n".to_vec()),
                repo_side,
                mode: None,
            });
            assert!(
                !execute(&mut p, &mut store, &home, true),
                "{mode} {}",
                path.display()
            );
        }
        assert_eq!(std::fs::read(&tera).unwrap(), b"{{ a }}\n");
        assert!(!dir.join("repo/other").exists() && !dir.join("home/.y").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A person saves the file after its backup was made and everything was looked at once more, right before
    /// it is removed or replaced: the only copy of what they saved is not removed or replaced. So also where
    /// what is there cannot be read or compared. (In a process of its own: the state directory and the
    /// checkout are named in its environment.)
    #[test]
    fn what_is_saved_right_before_the_change_is_neither_removed_nor_replaced() {
        let name = "what_is_saved_right_before_the_change_is_neither_removed_nor_replaced";
        let Some(dir) = in_a_world_of_its_own(name) else {
            return;
        };
        let mut wrong = Vec::new();
        for new in [None, Some(&b"after\n"[..])] {
            for what in [
                "as it was",
                "saved",
                "another file",
                "closed",
                "a link",
                "larger",
                "gone",
            ] {
                let ended = changed_right_before(&dir, what, new);
                println!(
                    "{what}, to be {}: {ended:?}",
                    if new.is_some() { "replaced" } else { "removed" }
                );
                let (is_done, there, is_link) = ended;
                let is_right = match what {
                    "as it was" => is_done && there.as_deref() == new,
                    // (One that is to be removed and has gone is no failure; of one that is to be replaced
                    // nobody knows why it went.)
                    "gone" => is_done == new.is_none() && there.is_none(),
                    "larger" => !is_done && there.is_some_and(|there| there.len() == 5000),
                    _ => {
                        !is_done
                            && there.as_deref() == Some(b"saved\n")
                            && is_link == (what == "a link")
                    }
                };
                if !is_right {
                    wrong.push(format!("{what} {new:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Two reconciles at once, in each of which a person has resolved the same file by hand. The second one is
    /// all done between the last look of the first and its rename, where nothing can look any more: then what
    /// was made in one of them is lost, in no backup, and both say that it is done. So one waits for the other.
    #[test]
    fn of_two_at_once_neither_loses_what_the_other_wrote() {
        let Some(dir) = in_a_world_of_its_own("of_two_at_once_neither_loses_what_the_other_wrote")
        else {
            return;
        };
        let live = dir.join("home").join("both");
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::write(&live, "before\n").unwrap();
        let ended = std::rc::Rc::new(std::cell::Cell::new(None));
        let (says, world) = (ended.clone(), dir.clone());
        fs::cut_short::at("to be changed", move || {
            // (From here on the next rename is the one of the file itself.)
            fs::cut_short::at("to be renamed", move || {
                says.set(Some(written_by_hand(&world, "the second\n")));
            });
        });
        let first = written_by_hand(&dir, "the first\n");
        let there = std::fs::read_to_string(&live).unwrap();
        println!(
            "the first: {first}, the second: {:?}, there: {there:?}",
            ended.get()
        );
        let second = ended.get().expect("nothing came in between");
        assert!(
            first && !second && there == "the first\n",
            "one of the two is lost"
        );
        // And one after the other: the next one sees that the file has changed.
        assert!(written_by_hand(&dir, "the third\n"));
    }

    /// What a person made of a conflict stays also where `ws` ends in a way that nobody foresaw, before it was
    /// written.
    #[test]
    fn what_was_made_by_hand_outlives_a_panic() {
        let Some(dir) = in_a_world_of_its_own("what_was_made_by_hand_outlives_a_panic") else {
            return;
        };
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::write(dir.join("home").join("both"), "before\n").unwrap();
        for is_cut in [true, false] {
            let work = Scratch::within(&dir, "resolve-").unwrap();
            let file = work.0.join("both.merged");
            std::fs::write(&file, "by hand\n").unwrap();
            if is_cut {
                fs::cut_short::at("to be changed", || panic!("as a terminal that is gone"));
            }
            let run = || written_with(&dir, "by hand\n", Some(work));
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
            // (Of a template it stays when it was written, too.)
            assert_eq!(
                (ended.ok(), file.exists()),
                ((!is_cut).then_some(true), true)
            );
        }
    }

    fn written_by_hand(dir: &Path, text: &str) -> bool {
        written_with(dir, text, None)
    }

    /// Whether `execute` says that it wrote `text`, which nobody else has, into the live file `both` of a
    /// template (there it goes into no other file). `resolved`: where a person made it.
    fn written_with(dir: &Path, text: &str, resolved: Option<Scratch>) -> bool {
        let (home, repo) = (dir.join("home"), dir.join("repo"));
        let (live, source) = (home.join("both"), repo.join("both.tera"));
        let data = std::fs::read(&live).unwrap();
        let item = Item {
            entry: std::rc::Rc::new(model::Entry {
                target: "~/both".into(),
                path: live.clone(),
                source: source.clone(),
                mode: "template".into(),
                state: "differs".into(),
                config: None,
                exclude: vec![],
            }),
            live: live.clone(),
            source,
            key: "both".into(),
            seen: vec![(live.clone(), fs::fingerprint(&live, Some(&data)))],
            live_data: Some(data),
            intended: None,
            intended_known: false,
            base: None,
            has_base: false,
            exec_diff: false,
            note: String::new(),
        };
        let root = dir.join("state").join("dotfiles");
        let wait = std::time::Duration::from_millis(200);
        let mut store = Store::open_waiting(&root, &home.to_string_lossy(), wait);
        let mut p = plan(&item, "skip", &home);
        p.action = "merge";
        p.resolved = resolved.map(std::mem::ManuallyDrop::new);
        p.writes.push(Write {
            path: live,
            data: Some(text.as_bytes().to_vec()),
            repo_side: false,
            mode: None,
        });
        execute(&mut p, &mut store, &home, true)
    }

    /// The directory of the test `name` where it runs in a process of its own; otherwise it is run in one, and
    /// that is all. mise says there that it manages nothing.
    fn in_a_world_of_its_own(name: &str) -> Option<PathBuf> {
        in_a_process_of_its_own("reconcile", name)
    }

    /// The same for a test of another of these modules.
    pub(in crate::dotfiles) fn in_a_process_of_its_own(
        module: &str,
        name: &str,
    ) -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os("WS_TEST_WORLD").map(PathBuf::from) {
            model::SAID.set(Some(serde_json::json!({"files": []})));
            return Some(dir);
        }
        let dir = std::env::temp_dir().join(format!("ws-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let ended = Command::new(std::env::current_exe().unwrap())
            .arg(format!("dotfiles::{module}::tests::{name}"))
            .args(["--exact", "--nocapture", "--test-threads=1"])
            .env("WS_TEST_WORLD", &dir)
            .env("WS_STATE_DIR", dir.join("state"))
            .env("WS_REPO", dir.join("repo"))
            .env("HOME", dir.join("home"))
            .env("USERPROFILE", dir.join("home"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        println!("{}", String::from_utf8_lossy(&ended.stdout));
        eprintln!("{}", String::from_utf8_lossy(&ended.stderr));
        std::fs::remove_dir_all(&dir).unwrap();
        let is_one = String::from_utf8_lossy(&ended.stdout).contains("1 passed");
        assert!(ended.status.success() && is_one, "{}", ended.status);
        None
    }

    /// Whether `execute` says that it did it, what is in the live file then, and whether that is a link.
    fn changed_right_before(
        dir: &Path,
        what: &'static str,
        new: Option<&[u8]>,
    ) -> (bool, Option<Vec<u8>>, bool) {
        let home = dir.join("home");
        let live = home.join(format!(
            "{}-{}",
            what.replace([' ', ','], "-"),
            new.is_some()
        ));
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        std::fs::write(&live, "before\n").unwrap();
        let held = std::rc::Rc::new(std::cell::RefCell::new(None::<std::fs::File>));
        let item = Item {
            entry: std::rc::Rc::new(model::Entry {
                target: "~".into(),
                path: home.clone(),
                source: dir.join("repo"),
                mode: "copy".into(),
                state: "differs".into(),
                config: None,
                exclude: vec![],
            }),
            live: live.clone(),
            source: dir.join("repo").join("x"),
            key: "x".into(),
            live_data: Some(b"before\n".to_vec()),
            intended: new.map(<[u8]>::to_vec),
            intended_known: true,
            base: None,
            has_base: false,
            exec_diff: false,
            note: String::new(),
            seen: vec![(live.clone(), fs::fingerprint(&live, Some(b"before\n")))],
        };
        let mut store = Store::open(&dir.join("state").join("dotfiles"), &home.to_string_lossy());
        let mut p = plan(&item, "skip", &home);
        p.action = "apply";
        p.writes.push(Write {
            path: live.clone(),
            data: new.map(<[u8]>::to_vec),
            repo_side: false,
            mode: None,
        });
        let (at, holds) = (live.clone(), held.clone());
        fs::cut_short::at("to be changed", move || {
            let other = at.with_file_name("theirs");
            match what {
                "saved" => std::fs::write(&at, "saved\n").unwrap(),
                "another file" => {
                    std::fs::write(&other, "saved\n").unwrap();
                    std::fs::rename(&other, &at).unwrap();
                }
                "closed" => {
                    std::fs::write(&at, "saved\n").unwrap();
                    *holds.borrow_mut() = closed_to_readers(&at);
                }
                "a link" => {
                    std::fs::remove_file(&at).unwrap();
                    std::fs::write(&other, "saved\n").unwrap();
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(&other, &at).unwrap();
                    #[cfg(windows)]
                    std::os::windows::fs::symlink_file(&other, &at).unwrap();
                }
                "larger" => std::fs::write(&at, [b's'; 5000]).unwrap(),
                "gone" => std::fs::remove_file(&at).unwrap(),
                _ => {}
            }
        });
        let is_done = execute(&mut p, &mut store, &home, true);
        held.borrow_mut().take();
        #[cfg(unix)]
        if what == "closed" && live.exists() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&live, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        (is_done, std::fs::read(&live).ok(), live.is_symlink())
    }

    /// Have nobody read the file from now on (Windows: while what is given back is kept; it may be
    /// removed and renamed all the same).
    fn closed_to_readers(path: &Path) -> Option<std::fs::File> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
            None
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            Some(options.read(true).share_mode(0x2 | 0x4).open(path).unwrap())
        }
    }

    #[test]
    fn the_command_line_is_read_as_argparse_read_it() {
        assert_eq!(parsed(&[]), Ok(Args::default()));
        let got = parsed(&["--li", "--json", "--yes", "--yes", "--b"]).unwrap();
        assert!(got.list && got.json && got.yes && got.backups);
        let got = parsed(&["--record", "a", "b c", "--apply=x", "--merge", "-", "~/y"]).unwrap();
        assert_eq!(got.record, Some(vec!["a".to_string(), "b c".to_string()]));
        assert_eq!(got.apply, Some(vec!["x".to_string()]));
        assert_eq!(got.merge, Some(vec!["-".to_string(), "~/y".to_string()]));
        // The last one given wins, as `store` does.
        assert_eq!(
            parsed(&["--rec", "a", "--rec", "b"]).unwrap().record,
            Some(vec!["b".to_string()])
        );
        assert!(parsed(&["--list", "-h", "nonsense"]).unwrap().help);
        assert!(parsed(&["--he"]).unwrap().help);
        for (args, problem) in [
            (
                &["--record"][..],
                "argument --record: expected at least one argument",
            ),
            (
                &["--record", "--yes"],
                "argument --record: expected at least one argument",
            ),
            (&["x"], "unrecognized arguments: x"),
            (
                &["--list", "x", "--nope", "-q"],
                "unrecognized arguments: x --nope -q",
            ),
            (
                &["--list=1"],
                "argument --list: ignored explicit argument '1'",
            ),
            (&["--record=a", "b"], "unrecognized arguments: b"),
            (&["--", "x"], "unrecognized arguments: -- x"),
            (&["--"], "unrecognized arguments: --"),
        ] {
            assert_eq!(parsed(args), Err(problem.to_string()), "{args:?}");
        }
    }
}
