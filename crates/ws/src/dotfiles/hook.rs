//! `ws baseline`: the two bootstrap hooks, and what the store holds.
//!
//! - `snapshot` runs before every dotfiles apply (pre-dotfiles): it backs up each live file
//!   the apply would overwrite and the baseline does not already hold. It exits 0, or 3 to
//!   stop the apply. Nothing else: mise stops the bootstrap on any failure of this hook, and
//!   3 is the status the hook tasks pass through.
//! - `record` runs after it (post-dotfiles) and never fails a bootstrap.
//! - `status` says what the store holds.
//!
//! `snapshot` fails closed. If a file cannot be backed up, or the check cannot run at all,
//! the apply is stopped: a local edit must not be overwritten without a copy. (The Python
//! hook let the apply go ahead when the check could not run. That was because it could find
//! itself without a Python before the tools phase; this program is installed before then.)
//! `WS_NO_BACKUP=1` is the way past, for recovery: the apply goes ahead, with a warning.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::process::ExitCode;

use super::backup::{LOCAL_EDIT, NO_BASELINE};
use super::model::{self, Load};
use super::store::Store;
use crate::core::{paths, term};

/// `snapshot`'s exit status when the apply must not go ahead.
pub const STOP_APPLY: u8 = 3;

fn env_is_1(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| value == "1")
}

pub fn main(args: &[OsString]) -> ExitCode {
    let what = args.first().and_then(|a| a.to_str()).unwrap_or("status");
    match what {
        "status" => status(),
        "record" => record(),
        "snapshot" => snapshot(),
        other => {
            eprintln!("ws baseline: unknown action '{other}' (record, snapshot, status)");
            ExitCode::from(2)
        }
    }
}

fn status() -> ExitCode {
    let store = match Store::open_default() {
        Ok(store) => store,
        Err(error) => {
            eprintln!("ws baseline: {error:#}");
            return ExitCode::SUCCESS;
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
    println!("{line}");
    ExitCode::SUCCESS
}

/// After an apply: remember what the live files and the repo now agree on. Whatever goes
/// wrong here is said and then let go: the apply has happened, and a baseline that was not
/// updated only means more is backed up next time.
fn record() -> ExitCode {
    let outcome = std::panic::catch_unwind(|| -> anyhow::Result<()> {
        let mut store = Store::open_default()?;
        let home = paths::home()?;
        let model = model::load(
            &store,
            Load {
                status: None,
                home: &home,
            },
        );
        if let Some(error) = model.errors.first() {
            eprintln!("ws baseline: not recorded ({error})");
            return Ok(());
        }
        let changed = model::record_agreed(&model, &mut store, "apply");
        if changed > 0 {
            println!("ws: dotfile baselines updated ({changed})");
        }
        Ok(())
    });
    match outcome {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("ws baseline: failed (the bootstrap carries on): {error:#}"),
        Err(_) => eprintln!("ws baseline: failed (the bootstrap carries on)"),
    }
    ExitCode::SUCCESS
}

/// What the pre-apply check found.
enum Checked {
    /// The caller backed up what this apply overwrites, and stops if it can't.
    CallerBackedUp,
    /// Some files were backed up, or none needed to be.
    Done {
        saved: usize,
        words: String,
        dir: String,
        checked: usize,
    },
    /// Files the apply would overwrite could not be copied.
    BackupFailed(String),
}

fn snapshot() -> ExitCode {
    // Anything unexpected, a panic included, is "the check could not run": never a way
    // through to an apply with no backup.
    let outcome = std::panic::catch_unwind(check)
        .unwrap_or_else(|_| Err("ws stopped unexpectedly".to_string()));
    let no_backup = env_is_1("WS_NO_BACKUP");
    let go_ahead_anyway = |what: &str| {
        term::warn(&format!(
            "{what} WS_NO_BACKUP=1 is set, so the apply goes ahead without a backup: a local edit it \
             overwrites may not be recoverable."
        ));
        ExitCode::SUCCESS
    };
    match outcome {
        Ok(Checked::CallerBackedUp) => ExitCode::SUCCESS,
        Ok(Checked::Done {
            saved: 0, checked, ..
        }) => {
            println!(
                "ws: pre-apply backup: nothing to back up ({checked} managed file(s) checked, \
                 no local edit the apply could overwrite)"
            );
            ExitCode::SUCCESS
        }
        Ok(Checked::Done { words, dir, .. }) => {
            println!("ws: backed up {words} the apply may overwrite: {dir}");
            println!("    (ws reconcile --backups lists them with restore commands)");
            ExitCode::SUCCESS
        }
        Ok(Checked::BackupFailed(files)) if no_backup => {
            go_ahead_anyway(&format!("PRE-APPLY BACKUP FAILED: couldn't copy {files}."))
        }
        Ok(Checked::BackupFailed(files)) => {
            term::fail(&format!(
                "PRE-APPLY BACKUP FAILED: couldn't copy {files}. The apply is stopped, so they aren't \
                 overwritten without a backup. Keep them with ws reconcile (record or merge), or fix what \
                 stopped the backup, then run it again; to overwrite them without one, set WS_BACKED_UP=1 \
                 for that run."
            ));
            ExitCode::from(STOP_APPLY)
        }
        Err(why) if no_backup => go_ahead_anyway(&format!(
            "no pre-apply backup: the check couldn't run: {why}."
        )),
        Err(why) => {
            term::fail(&format!(
                "PRE-APPLY CHECK FAILED: the check couldn't run: {why}. The apply is stopped: without the \
                 check, a local edit it overwrites would have no backup. Fix what stopped the check and run \
                 it again; to apply without a backup, set WS_NO_BACKUP=1 for that run."
            ));
            ExitCode::from(STOP_APPLY)
        }
    }
}

fn check() -> Result<Checked, String> {
    if env_is_1("WS_BACKED_UP") {
        return Ok(Checked::CallerBackedUp);
    }
    let say = |error: anyhow::Error| format!("{error:#}");
    let store = Store::open_default().map_err(say)?;
    let home = paths::home().map_err(say)?;
    // Templates are not rendered here: that is a call to mise for each, inside mise's own
    // bootstrap. A template that differs is treated as at risk unless the baseline holds it.
    let model = model::load(
        &store,
        Load {
            status: None,
            home: &home,
        },
    );
    if let Some(error) = model.errors.first() {
        return Err(error.clone());
    }
    let (set, failed) = model::snapshot(&model, store.root()).map_err(say)?;
    if !failed.is_empty() {
        let files: Vec<String> = failed
            .iter()
            .map(|(path, why)| format!("{} ({why})", model::tilde(path, &home)))
            .collect();
        return Ok(Checked::BackupFailed(files.join("; ")));
    }
    Ok(Checked::Done {
        saved: set.saved.len(),
        words: snapshot_words(&set.counts()),
        dir: set
            .dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default(),
        checked: model.items.len(),
    })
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
