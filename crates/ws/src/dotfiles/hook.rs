//! `ws baseline`: the two bootstrap hooks, and what the store holds.
//!
//! - `snapshot` runs before every dotfiles apply (pre-dotfiles): it backs up each live file
//!   the apply would overwrite and the baseline does not already hold. It exits 0, or 3 to
//!   stop the apply. Nothing else: 3 is the status the hook tasks pass through to mise.
//! - `record` runs after it (post-dotfiles) and never fails a bootstrap.
//! - `status` says what the store holds.
//! - `put-back <digest>` is for a person: what `ws` says of an interrupted replacement ends with it.
//!
//! `snapshot` fails closed. If a file cannot be backed up, or the check cannot run at all,
//! the apply is stopped: a local edit must not be overwritten without a copy. (The Python
//! hook let the apply go ahead when the check could not run. That was because it could find
//! itself without a Python before the tools phase; this program is installed before then.)
//! `WS_NO_BACKUP=1` is the way past, for recovery: the apply goes ahead, with a warning.
//! `WS_BACKED_UP=1` is the word of a caller that took the copies itself: none is taken here.
//! Each is about backups and about nothing else.
//!
//! Neither variable is the way past these, and `snapshot` stops the apply then:
//! - an interrupted replacement of the index, or a home that is not known or whose path is not UTF-8
//!   (`store::refuses`; `record` records nothing then);
//! - copies of private files that mise would deploy (`reconcile::discloses`): then nothing is backed
//!   up either. For that the check is made also where a caller took the copies. Where it cannot be
//!   made, they are looked for all the same in the sources that mise names (`reconcile::may_disclose`);
//! - and where that cannot be done either: mise gives no answer or leaves a source out, or one is not
//!   there or cannot be looked through to its end. No way past is named then, as there is none.
//!
//! The exit status is decided before anything is printed, and printing never changes it: a
//! message that cannot be written (a full disk, which is also a likely reason for a backup to
//! fail) must not turn "stop" into anything else. Whatever goes wrong inside, `snapshot`
//! leaves with 3 and `record` with 0.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use super::backup::{LOCAL_EDIT, NO_BASELINE};
use super::model;
use super::reconcile;
use super::store::{self, Store};
use crate::core::{paths, term};
use crate::workspace::registry;

/// `snapshot`'s exit status when the apply must not go ahead,
pub const STOP_APPLY: u8 = 3;
/// and what is said then, where no variable changes that.
const STOPPED: &str = "PRE-APPLY CHECK FAILED, and the apply is stopped";
/// What is said where the check couldn't run, whether or not a variable helps then.
const UNKNOWN: &str = "PRE-APPLY CHECK FAILED: the check couldn't run. The apply is stopped";

fn env_is_1(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| value == "1")
}

/// A line on standard output. If it cannot be written, that is that: see the module's note.
fn out(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

fn err(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// `refusal`: why this binary must not judge this checkout (it is older than the checkout's
/// pin), when that is so.
pub fn main(args: &[OsString], refusal: Option<String>) -> ExitCode {
    let what = args
        .first()
        .and_then(|a| a.to_str())
        .unwrap_or("status")
        .to_string();
    // The last line of defence for the contract: nothing that happens in here, a panic
    // included, lets `snapshot` leave with anything but 0 or 3, or `record` with anything but 0.
    let run = {
        let what = what.clone();
        // Before everything else, whatever is set: a person has an index to put back first. And
        // again when it is done: what it looks at takes a while.
        let stops = || store::refuses(STOPPED);
        move || match what.as_str() {
            "snapshot" if stops() || snapshot(refusal.clone()) != 0 || stops() => STOP_APPLY,
            "snapshot" => 0,
            "record" => record(refusal),
            "status" => status(refusal),
            // (Whichever release the checkout pins: an update to it is stopped until this is done.)
            "put-back" => put_back(&args.get(1).map(|a| a.to_string_lossy()).unwrap_or_default()),
            other => {
                err(&format!(
                    "ws baseline: unknown action '{other}' (record, snapshot, status)"
                ));
                2
            }
        }
    };
    let code = std::panic::catch_unwind(run).unwrap_or(match what.as_str() {
        "snapshot" => STOP_APPLY,
        other => u8::from(other == "put-back"),
    });
    ExitCode::from(code)
}

/// Put back the workspace registry or the baseline index, whichever of the files that were to replace
/// one of them has the `digest` that a person gives.
fn put_back(digest: &str) -> u8 {
    let index = || Store::put_back(digest).map_err(|error| format!("{error:#}"));
    // (The index has a lock of its own: that the registry's cannot be had is nothing to it.)
    let ended = match registry::put_back(digest) {
        Ok(true) => Ok(true),
        Ok(false) => index(),
        Err(why) => index()
            .map_err(|other| format!("{why}; {other}"))
            .and_then(|is_done| is_done.then_some(true).ok_or(why)),
    };
    match &ended {
        Ok(true) => out("ws: it is put back. Delete what was to replace it when all is well again"),
        Ok(false) => err(
            "ws: nothing was put back: no file that was to replace one, and can be read whole, has that \
             digest (only the newest are looked at: those that are named)",
        ),
        Err(why) => err(&format!("ws: it was not put back as asked: {why}")),
    }
    u8::from(ended != Ok(true))
}

fn status(refusal: Option<String>) -> u8 {
    if let Some(refusal) = refusal {
        err(&format!("ws: {refusal}"));
        return 0;
    }
    let store = match Store::open_default() {
        Ok(store) => store,
        Err(error) => {
            err(&format!("ws baseline: {error:#}"));
            return 0;
        }
    };
    let mut line = format!(
        "{}: {} file(s) recorded",
        store.index_path().display(),
        store.keys().count()
    );
    if store.read_only() {
        line.push_str(&format!(" ({}: read-only here)", store.problem()));
    } else if !store.problem().is_empty() {
        line.push_str(&format!(" (damaged: {})", store.problem()));
    }
    out(&line);
    0
}

/// After an apply: remember what the live files and the repo now agree on. Whatever goes
/// wrong here is said and then let go: the apply has happened, and a baseline that was not
/// updated only means more is backed up next time.
fn record(refusal: Option<String>) -> u8 {
    if let Some(refusal) = refusal {
        err(&format!("ws baseline: not recorded ({refusal})"));
        return 0;
    }
    if store::refuses("nothing was recorded") {
        return 0;
    }
    let outcome = (|| -> anyhow::Result<()> {
        let mut store = Store::open_default()?;
        let home = paths::home()?;
        let model = model::look(&store, &home);
        let error = model.errors.first().cloned();
        if let Some(error) = error.or_else(|| reconcile::exposed(&store, &model)) {
            err(&format!("ws baseline: not recorded ({error})"));
            return Ok(());
        }
        let changed = model::record_agreed(&model, &mut store, "apply");
        if changed > 0 && !store.dirty() {
            out(&format!("ws: dotfile baselines updated ({changed})"));
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        err(&format!(
            "ws baseline: failed (the bootstrap carries on): {error:#}"
        ));
    }
    0
}

/// What the pre-apply check found.
struct Checked {
    /// How many managed files were looked at, and that none of them is at risk, in words.
    checked: String,
    /// The apply would deploy copies of private files (which is said by now), so nothing is backed up either.
    discloses: bool,
    /// What was backed up, in words, and where: when anything was.
    saved: Option<(String, String)>,
    /// The files the apply would overwrite that could not be copied, each with why.
    failed: Option<String>,
}

fn snapshot(refusal: Option<String>) -> u8 {
    // The caller backed up what this apply overwrites, and stops if it can't. It is the caller's
    // promise, whatever this binary can or cannot check: nothing is judged or backed up here. (What
    // the apply would disclose is no part of that promise.)
    let is_backed_up = env_is_1("WS_BACKED_UP");
    // (Which of the variables is set that let the apply go ahead without a check.)
    let mut overrides = ["WS_NO_BACKUP", "WS_BACKED_UP"].into_iter();
    let set = overrides.find(|name| env_is_1(name));
    // A binary older than the checkout's pin cannot judge what the apply overwrites: that is
    // a check that could not run, like any other.
    let checked = match refusal {
        Some(refusal) if !is_backed_up => Err(refusal),
        _ => check(is_backed_up),
    };
    match (checked, set) {
        (Ok(found), _) if found.discloses => STOP_APPLY,
        (Ok(_), _) if is_backed_up => 0,
        (Err(why), _) if reconcile::may_disclose(&[], &format!("{UNKNOWN} ({why})")) => STOP_APPLY,
        (Err(why), Some(set)) => {
            term::warn(&format!(
                "the pre-apply check couldn't run: {why}. {set}=1 is set, so the apply goes ahead without a backup made \
                 here: a local edit that nothing else has may be lost."
            ));
            0
        }
        (Err(why), None) => {
            term::fail(&format!(
                "{UNKNOWN}: {why}. Without the check, a local edit it overwrites would have no backup. Fix what stopped \
                 the check and run it again; to apply without a backup, set WS_NO_BACKUP=1 for that run."
            ));
            STOP_APPLY
        }
        (Ok(found), set) => {
            // What was saved is said even when something else could not be: the copies exist.
            if let Some((words, dir)) = &found.saved {
                out(&format!(
                    "ws: backed up {words} the apply may overwrite: {dir}"
                ));
                out("    (ws reconcile --backups lists them with restore commands)");
            }
            match (found.failed, set) {
                (Some(files), Some(set)) => {
                    term::warn(&format!(
                        "PRE-APPLY BACKUP FAILED: couldn't copy {files}. {set}=1 is set, so the apply goes ahead \
                         without a backup: a local edit it overwrites may not be recoverable."
                    ));
                    0
                }
                (Some(files), None) => {
                    term::fail(&format!(
                        "PRE-APPLY BACKUP FAILED: couldn't copy {files}. The apply is stopped, so they aren't \
                         overwritten without a backup. Fix what stopped the backup, or keep them with ws \
                         reconcile (record or merge), then run it again; to overwrite them without one, set \
                         WS_BACKED_UP=1 for that run."
                    ));
                    STOP_APPLY
                }
                (None, _) => {
                    if found.saved.is_none() {
                        let checked = found.checked;
                        out(&format!(
                            "ws: pre-apply backup: nothing to back up ({checked})"
                        ));
                    }
                    0
                }
            }
        }
    }
}

/// The check, and the backup of what is at risk unless that `is_backed_up`.
fn check(is_backed_up: bool) -> Result<Checked, String> {
    // Debug builds only (the tests' builds): a failure nothing anticipated, to show that
    // even that stops the apply.
    #[cfg(debug_assertions)]
    if env_is_1("WS_DEBUG_PANIC_IN_CHECK") {
        panic!("WS_DEBUG_PANIC_IN_CHECK");
    }
    let say = |error: anyhow::Error| format!("{error:#}");
    let store = Store::open_default().map_err(say)?;
    let home = paths::home().map_err(say)?;
    // Templates are not rendered here: that is a call to mise for each, inside mise's own
    // bootstrap. A template that differs is treated as at risk unless the baseline holds it.
    let model = model::look(&store, &home);
    if let Some(error) = model.errors.first() {
        return Err(error.clone());
    }
    let at_risk = model.items.iter().filter(|it| model::at_risk(it).is_some());
    let at_risk: Vec<String> = at_risk.map(|it| model::tilde(&it.live, &home)).collect();
    let seen: Vec<_> = model.items.iter().flat_map(|it| it.seen.clone()).collect();
    let mut found = Checked {
        checked: model.checked(" checked, no local edit the apply could overwrite"),
        discloses: reconcile::discloses(&seen, STOPPED),
        saved: None,
        failed: None,
    };
    if is_backed_up || found.discloses {
        return Ok(found);
    }
    if let Some(why) = reconcile::exposed(&store, &model).filter(|_| !at_risk.is_empty()) {
        found.failed = Some(format!("{} ({why})", at_risk.join(", ")));
        return Ok(found);
    }
    let (set, failed) = model::snapshot(&model, store.root()).map_err(say)?;
    found.saved = set
        .dir()
        .filter(|_| !set.saved.is_empty())
        .map(|dir| (snapshot_words(&set.counts()), dir.display().to_string()));
    found.failed = (!failed.is_empty()).then(|| {
        let files: Vec<String> = failed
            .iter()
            .map(|(path, why)| format!("{} ({why})", model::tilde(path, &home)))
            .collect();
        files.join("; ")
    });
    Ok(found)
}

/// What a pre-apply snapshot kept, without calling a file a local edit when there was no
/// baseline to say so: "2 local edit(s)", "4 file(s) that differed … with no baseline", or both.
pub fn snapshot_words(counts: &BTreeMap<String, usize>) -> String {
    let local = counts.get(LOCAL_EDIT).copied().unwrap_or(0);
    let unknown =
        counts.get(NO_BASELINE).copied().unwrap_or(0) + counts.get("").copied().unwrap_or(0);
    let mut parts = Vec::new();
    if local > 0 {
        parts.push(format!("{local} local edit(s)"));
    }
    if unknown > 0 {
        parts.push(format!(
            "{unknown} file(s) that differed from the repo with no baseline to tell whether they were edits"
        ));
    }
    if parts.is_empty() {
        "0 files".to_string()
    } else {
        parts.join(" and ")
    }
}
