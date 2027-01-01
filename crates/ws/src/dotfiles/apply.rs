//! `ws apply`, which every shell's `wsa` runs: apply the repo's dotfiles to this home, asking
//! first when that would overwrite a local edit.
//!
//! mise applies the dotfiles, and mise renders the templates. This program does neither. It
//! looks first, protects what would be lost, and then runs
//! `mise -C <home> bootstrap --only dotfiles --yes` with the caller's other arguments.
//!
//! mise asks nothing before it overwrites a differing copy. So, with the model the hook uses
//! (`model::at_risk`): a file edited here since the last deploy (the repo may have changed
//! too), or one that differs with no baseline to say which side moved, would be lost. Each
//! such file's diff is shown and ws asks, or refuses when it cannot ask. A repo change the
//! live copy was not edited past, a mode difference, a missing file, or an entry whose source
//! is missing (mise then refuses the whole apply) loses no content: it applies without asking.
//!
//! After a yes the whole check runs again, before mise does. If a file at risk changed while
//! the prompt waited, another became at risk, one stopped being at risk, or what would
//! replace one changed (for a template mise renders it again, so a change to its `.tera` file
//! or to any variable it uses shows), nothing is applied. The files are then backed up here,
//! the bytes that second check read, and only when every one of them is saved is mise told
//! (`WS_BACKED_UP=1`) that its pre-dotfiles hook need not take a second copy. Before that
//! the whole check runs a third time, after the copies are written: every managed file, so
//! one that was safe and became at risk meanwhile stops the apply too.
//!
//! What remains: right before mise is started every managed file is read once more, and from
//! then until mise writes each one, nothing looks again. That is the time mise takes to
//! start, run its pre-dotfiles hook (which looks again, unless it was told that a backup
//! exists) and reach the file. A file saved in that window is overwritten, with its earlier
//! bytes in the backup if it was already at risk and no copy at all if it was not.
//! Closing it would take a lock every editor honoured; nothing here pretends to.
//!
//! Where mise can show no diff for a template (a live file that is not valid UTF-8, a patch
//! that does not apply), the replacement cannot be seen. The question says so: a yes then
//! covers whatever mise writes there. What can be seen, mise's words and the template file,
//! is still compared across the checks.
//!
//! Arguments go to mise as given, except those that would make it apply something other
//! than what was checked (`refused_argument`).
//!
//! Fail closed (design 5.4). If the check cannot run (mise's status fails or is not the
//! document ws reads, a file cannot be read, the store cannot be opened, this binary is older
//! than the checkout's pin), nothing is applied: without the check a local edit would be
//! overwritten with no backup. `WS_NO_BACKUP=1` is the way past, for recovery, as long as mise
//! says what it would deploy (see below): the apply goes ahead with a warning, as it does past
//! a backup that fails. It never stands in for the answer to the question: an apply that would
//! overwrite a local edit still asks.
//!
//! No variable is the way past what `last_look` finds right before mise is started: an index
//! whose replacement was interrupted, a home that is not known or whose path is not UTF-8 (mise
//! would work with another directory), or copies of private files that an older ws kept where mise
//! would deploy them. Where the check could not run, those are looked for in the sources that mise
//! names, and where that cannot be done either, nothing is applied: what nobody could look at is no
//! backup that somebody does without (`reconcile::may_disclose`).
//!
//! What lies between the marks of a block that mise edits into a file is not compared: an edit
//! there is lost. Where such a block differs, "no local edit would be overwritten" is not said
//! without that. (The question and the backup are of whole files, and do not name such blocks.)
//!
//! Exit status: 1 for every stop or refusal; otherwise mise's own. (3, "stop the apply", is
//! the hook's code, for mise. This command never produces it itself.)

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::Value;

use super::backup::{BackupSet, LOCAL_EDIT};
use super::diffs::{self, Paint};
use super::model::{self, Item};
use super::reconcile;
use super::store::{self, Store};
use crate::core::{fs, paths, process, term};

const RAW: &str = "mise -C ~ bootstrap --only dotfiles --yes";

const HELP: &str = "\
usage: ws apply [-h]

Apply the repo's dotfiles to this home (wsa). A file the apply would overwrite
that was edited here, or that differs with no baseline to tell, is shown with
its diff first, and ws asks (it refuses when it can't ask). Other options go
to mise bootstrap.

options:
  -h, --help  show this help message and exit
";

fn env_is_1(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| value == "1")
}

/// A line on standard output. One that cannot be written is dropped: it must not change
/// what happens next. (Without a terminal to write to, nothing is ever asked.)
fn out(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

fn err(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

fn warn(line: &str) {
    err(&term::paint(line, "33", term::color_on_stderr()));
}

/// What to do once the looking is done.
enum Decision {
    /// Nothing is applied: exit 1.
    Stop,
    /// Run mise. `backed_up`: every file this apply would overwrite and the baseline does
    /// not hold has been saved here, so the pre-dotfiles hook need not.
    Apply { backed_up: bool },
}

/// `args` go to `mise bootstrap` as given, except `-h` and what `refused_argument` keeps back. `refusal`: why this binary must not
/// judge this checkout (it is older than the checkout's pin), when that is so.
pub fn main(args: &[OsString], refusal: Option<String>) -> ExitCode {
    match help(args) {
        Some(Ok(())) => {
            let _ = write!(std::io::stdout(), "{HELP}");
            return ExitCode::SUCCESS;
        }
        Some(Err(explicit)) => {
            err("usage: ws apply [-h]");
            err(&format!(
                "ws apply: error: argument -h/--help: ignored explicit argument '{explicit}'"
            ));
            return ExitCode::from(2);
        }
        None => {}
    }
    if let Some(why) = refused_argument(args) {
        err(&format!("wsa: refusing: {why} Nothing applied."));
        return ExitCode::FAILURE;
    }
    // Not while the baseline index is interrupted, whatever is set: asked before anything else is,
    // and again right before mise is started (`last_look`).
    if store::refuses("nothing applied") {
        return ExitCode::FAILURE;
    }
    // Whatever goes wrong while deciding, a panic included, nothing is applied.
    match std::panic::catch_unwind(|| decide(refusal)) {
        Ok(Decision::Apply { backed_up }) => bootstrap(args, backed_up),
        Ok(Decision::Stop) => ExitCode::FAILURE,
        Err(_) => {
            err("wsa: nothing applied: the check failed in a way ws did not expect.");
            ExitCode::FAILURE
        }
    }
}

/// Whether the arguments ask for help, the way the Python's argparse read them: `-h` (also
/// with letters after it), `--help` or an unambiguous start of it, anywhere before a `--`.
/// `Some(Err(value))` is `--help=value`, which is an error there too.
fn help(args: &[OsString]) -> Option<Result<(), String>> {
    for arg in args {
        let Some(arg) = arg.to_str() else { continue };
        if arg == "--" {
            return None;
        }
        if let Some((name, value)) = arg.split_once('=')
            && name.len() >= 3
            && "--help".starts_with(name)
        {
            return Some(Err(value.to_string()));
        }
        if (arg.len() >= 3 && "--help".starts_with(arg))
            || (arg.starts_with("-h") && !arg.starts_with("--"))
        {
            return Some(Ok(()));
        }
    }
    None
}

/// Long options of `mise bootstrap` that change what is applied after the check has looked:
/// another directory or environment (mise takes its global `--cd` and `--env` after a
/// subcommand too), another repository or config directory, a checkout fast-forwarded first
/// (`--update`), template variables asked for at apply time (`--prompt-vars`), or another
/// mise altogether (`--self-update`: what was checked was checked with the pinned one, and
/// upgrading mise is provisioning's job).
const NOT_PASSED_ON: &[&str] = &[
    "--cd",
    "--env",
    "--from",
    "--from-dir",
    "--config-dir",
    "--adopt",
    "--replace-history",
    "--take-remote-all",
    "--update",
    "--prompt-vars",
    "--self-update",
];
/// Long options whose value is the next argument.
const TAKES_A_VALUE: &[&str] = &["--only", "--skip", "--jobs"];

/// Why an argument is not passed to mise, when one is not. Everything else is passed as
/// given. Checked against mise 2026.12.0's `bootstrap --help` and its parsing: it has no
/// abbreviated long options, takes `--name=value` and `-Cvalue`, lets short options share
/// a dash (`-nC dir`), and reads a bare word as a subcommand (`status`, `unapply`, …),
/// which is another command altogether. After `--` mise itself accepts nothing.
pub(crate) fn refused_argument(args: &[OsString]) -> Option<String> {
    const WHY: &str = "changes what mise applies, so what ws looks at (and backs up) would not be what the apply writes.";
    let mut value_next = false;
    for arg in args {
        if std::mem::take(&mut value_next) {
            continue;
        }
        let arg = arg.to_string_lossy();
        if arg == "--" {
            return None;
        }
        if arg.starts_with("--") {
            let name = arg.split('=').next().unwrap_or_default();
            // (The old name of `--env`, which no help shows, and another source, which only `dot edit` takes.)
            if NOT_PASSED_ON.contains(&name) || matches!(name, "--profile" | "--source") {
                return Some(format!("{name} {WHY}"));
            }
            value_next = TAKES_A_VALUE.contains(&name) && !arg.contains('=');
        } else if arg.len() > 1 && arg.starts_with('-') {
            // Short options sharing a dash. After `j` (and `edit`'s `m`) the rest is its value.
            for (at, letter) in arg.char_indices().skip(1) {
                match letter {
                    'C' | 'E' | 'P' | 's' => return Some(format!("-{letter} {WHY}")),
                    'j' | 'm' => {
                        // (`bootstrap` has no `m`: what follows it there is looked at.)
                        value_next = letter == 'j' && at + 1 == arg.len();
                        break;
                    }
                    _ => {}
                }
            }
        } else {
            return Some(format!(
                "'{arg}' is not an option, and mise would read it as a bootstrap subcommand: wsa only applies this home's dotfiles."
            ));
        }
    }
    None
}

fn bootstrap(extra: &[OsString], backed_up: bool) -> ExitCode {
    let argv = match process::mise_argv(["bootstrap", "--only", "dotfiles", "--yes"]) {
        Ok(argv) => argv,
        Err(error) => {
            err(&format!("wsa: nothing applied: {error:#}"));
            return ExitCode::FAILURE;
        }
    };
    let mut run = Command::new(&argv[0]);
    run.args(&argv[1..]).args(extra);
    // mise and what it starts inherit nothing of the old hand-off (legacy sanitisation).
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        run.env_remove(name);
    }
    // Set here and only here, and only when every backup this apply needs was written. An
    // inherited value is the caller's own promise and is passed on as it came.
    if backed_up {
        run.env("WS_BACKED_UP", "1");
    }
    let _ = std::io::stdout().flush();
    process::hand_over(run, Path::new("mise"))
}

/// Why a check gave no answer.
enum Problem {
    /// mise resolved another config root: the `-C` pin failed and the wrong checkout would
    /// be applied. Always a refusal; no override.
    WrongRoot(String),
    /// The check could not run.
    CouldntRun(String),
}

/// What a check found.
struct Found {
    /// The live files the apply would lose, each with why.
    risky: Vec<(Item, &'static str)>,
    /// How many managed files were looked at, and that none of them is at risk, in words.
    checked: String,
    /// Every one of them, here and in the repo, as it was read.
    seen: Vec<(PathBuf, fs::Fingerprint)>,
    /// mise named no config root though it listed files: that one check could not run.
    no_root: bool,
    store_root: PathBuf,
    /// Why no copy may be kept there, when that is so.
    exposed: Option<String>,
    /// For each file at risk whose replacement mise could not show (by live path): a digest
    /// of what could be seen of it, which is what mise said and the template file's bytes.
    unseen: BTreeMap<String, String>,
}

fn decide(refusal: Option<String>) -> Decision {
    let no_backup = env_is_1("WS_NO_BACKUP");
    let home = match paths::home() {
        Ok(home) => home,
        Err(error) => return couldnt_run(&format!("{error:#}"), no_backup),
    };
    let first = match refusal {
        Some(refusal) => Err(Problem::CouldntRun(refusal)),
        None => check(&home),
    };
    let found = match first {
        Ok(found) => found,
        Err(Problem::WrongRoot(root)) => {
            err(&format!(
                "wsa: refusing: mise resolved the dotfiles config root as {root}, not this home ({}), so it \
                 would apply the wrong checkout. Nothing applied; check the -C pin before retrying.",
                home.display()
            ));
            return Decision::Stop;
        }
        Err(Problem::CouldntRun(why)) => return couldnt_run(&why, no_backup),
    };
    if found.no_root {
        warn(
            "wsa: mise dot status named no config root, so the wrong-checkout check couldn't run; continuing",
        );
    }
    if found.risky.is_empty() {
        out(&format!("wsa: checked {}", found.checked));
        // The pre-dotfiles hook looks again as mise applies, and backs up what it finds.
        return last_look(false, &found.seen);
    }
    // (What would be disclosed is not shown, asked about or copied first.)
    if reconcile::discloses(&found.seen, "nothing applied") || !confirm(&found.risky, &home) {
        return Decision::Stop;
    }
    // The answer covers what was shown. Check again, and back the files up here, so a
    // change while the prompt waited, or a backup that fails, stops the apply.
    let fresh = match still_as_shown(
        &found,
        &home,
        "while you were deciding",
        "after your answer",
    ) {
        Ok(fresh) => fresh,
        Err(problem) => {
            err(&format!("wsa: nothing applied: {problem}"));
            return Decision::Stop;
        }
    };
    let is_kept = match &fresh.exposed {
        Some(why) => Err(format!("couldn't back up anything: {why}.")),
        None => back_up(&fresh.risky, &fresh.store_root, &home),
    };
    match is_kept {
        Ok((count, dir)) => {
            // Writing the copies took time. A file saved again meanwhile is not the file that
            // was copied: look once more before mise is told a backup exists.
            #[cfg(debug_assertions)]
            if let Some(path) = std::env::var_os("WS_DEBUG_EDIT_AFTER_BACKUP") {
                let _ = std::fs::write(path, b"saved while the backup was written\n");
            }
            // The whole check, a third time: not only the files just copied. A managed file
            // that was safe and is now at risk has no copy, and the hook is about to be told
            // not to take one.
            let last = match still_as_shown(
                &fresh,
                &home,
                "while the backup was being written",
                "after the backup",
            ) {
                Ok(last) => last,
                Err(problem) => {
                    err(&format!(
                        "wsa: nothing applied: {problem} (What was backed up before that is in {dir}.)"
                    ));
                    return Decision::Stop;
                }
            };
            out(&format!(
                "wsa: backed up {count} file(s) first: {dir}  (ws reconcile --backups)"
            ));
            last_look(true, &last.seen)
        }
        Err(problem) if no_backup => {
            warn(&format!(
                "wsa: {problem} WS_NO_BACKUP=1 is set, so the apply goes ahead without that backup: what it \
                 overwrites may not be recoverable."
            ));
            last_look(false, &fresh.seen)
        }
        Err(problem) => {
            err(&format!(
                "wsa: nothing applied: {problem} Fix that and run wsa again; to overwrite without a backup, \
                 set WS_NO_BACKUP=1 for that run."
            ));
            Decision::Stop
        }
    }
}

/// Right before mise is started: nothing is applied while the baseline index is interrupted, where a copy
/// of a private file is among what was `seen`, or if a file is not as it was then (none is given where the
/// check could not run). Since the check read them it had templates rendered, and what a person saved then may
/// be in no copy.
fn last_look(backed_up: bool, seen: &[(PathBuf, fs::Fingerprint)]) -> Decision {
    if store::refuses("nothing applied") || reconcile::discloses(seen, "nothing applied") {
        return Decision::Stop;
    }
    if let Some((path, _)) = seen.iter().find(|it| !fs::is_as_seen(it)) {
        let (at, why) = (path.display(), fs::SAVED);
        err(&format!("wsa: nothing applied: {at}: {why}. Run it again."));
        return Decision::Stop;
    }
    Decision::Apply { backed_up }
}

/// Where the check could not run, `no_backup` is the way past it, and it is named only where it is one: what mise would
/// deploy is looked at first.
fn couldnt_run(why: &str, no_backup: bool) -> Decision {
    let why = format!("the local-edit check couldn't run ({why})");
    if reconcile::may_disclose(&[], "nothing applied") {
        err(&format!("wsa: nothing applied: {why}"));
    } else if no_backup {
        warn(&format!(
            "wsa: {why}. WS_NO_BACKUP=1 is set, so it may go on without: a local edit it overwrites may not be recoverable."
        ));
        return last_look(false, &[]);
    } else {
        err(&format!(
            "wsa: nothing applied: {why}. Without it, a local edit the apply overwrites would have no backup. Fix what stopped \
             the check and run wsa again; to apply without the check and without a backup, set WS_NO_BACKUP=1 for that run."
        ));
    }
    Decision::Stop
}

/// The whole check: ask mise what it manages, refuse another checkout, and find the live
/// files the apply would lose. A template's render comes from mise's diff, only for the
/// files that look at risk, and one that renders to the live file is not at risk after all
/// (its difference was the mode).
fn check(home: &Path) -> Result<Found, Problem> {
    // Debug builds only (the tests' builds): a failure nothing anticipated.
    #[cfg(debug_assertions)]
    if env_is_1("WS_DEBUG_PANIC_IN_CHECK") {
        panic!("WS_DEBUG_PANIC_IN_CHECK");
    }
    // (First, as it can wait for another `ws`: what is saved after mise called a template applied counts as
    // deployed.)
    let store = Store::open_default();
    let store = store.map_err(|error| Problem::CouldntRun(format!("{error:#}")))?;
    let mut model = model::look(&store, home);
    if let Some(root) = &model.root
        && !same_path(Path::new(root), home)
    {
        return Err(Problem::WrongRoot(root.clone()));
    }
    let no_root = model.root.is_none() && !(model.entries.is_empty() && model.others.is_empty());
    if let Some(error) = model.errors.first() {
        return Err(Problem::CouldntRun(error.clone()));
    }
    let checked = model.checked(": no local edit would be overwritten");
    let seen = model.items.iter().flat_map(|it| it.seen.clone()).collect();
    let mut risky = Vec::new();
    let mut unseen = BTreeMap::new();
    for mut item in std::mem::take(&mut model.items) {
        let Some(why) = model::at_risk(&item) else {
            continue;
        };
        if !item.intended_known {
            match model::render(&item.entry, item.live_data.as_deref()) {
                Ok(rendered) => {
                    item.intended = Some(rendered);
                    item.intended_known = true;
                    item.note.clear();
                    if item.intended == item.live_data {
                        continue;
                    }
                }
                // Not known: it stays at risk, and is shown without a diff. What can be
                // seen of the replacement is kept, so a change in that is still a change.
                Err(unknown) => {
                    let template = fs::read_bytes(&item.source)
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    unseen.insert(
                        item.live.to_string_lossy().into_owned(),
                        store::sha(&[&unknown.said[..], b"\0", &template[..]].concat()),
                    );
                    item.note = unknown.why;
                }
            }
        }
        risky.push((item, why));
    }
    Ok(Found {
        risky,
        checked,
        seen,
        no_root,
        store_root: store.root().to_path_buf(),
        // (Asked last: to render takes a while, and the copies come next.)
        exposed: reconcile::exposed(&store, &model),
        unseen,
    })
}

/// The config root mise resolved, from the first file's origin.
pub(crate) fn config_root(doc: &Value) -> Option<&str> {
    doc.get("files")?
        .as_array()?
        .first()?
        .get("origin")?
        .get("config_root")?
        .as_str()
        .filter(|root| !root.is_empty())
}

/// Two spellings of one path: `.` and doubled separators dropped, `..` taken with the name
/// before it, and on Windows without case or the kind of slash (mise may print
/// `c:\users\…`). Nothing is read from disk.
fn same_path(a: &Path, b: &Path) -> bool {
    fn parts(path: &Path) -> Vec<String> {
        let text = path.to_string_lossy();
        let text = if cfg!(windows) {
            text.to_lowercase()
        } else {
            text.into_owned()
        };
        let mut out: Vec<String> = Vec::new();
        for part in Path::new(&text).components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir if out.len() > 1 => {
                    out.pop();
                }
                other => out.push(other.as_os_str().to_string_lossy().into_owned()),
            }
        }
        out
    }
    parts(a) == parts(b)
}

/// What an answer was given about: each file at risk, its content as read, why, and what
/// would replace it. For a template that is mise's render, so a change to any of its inputs
/// shows. Where mise could not show the render, it is what could be seen instead: mise's
/// own words and the template file. That catches a changed template and a changed reason;
/// it cannot catch a variable changing under a render nobody can see, which is why the
/// question says a yes covers whatever mise writes there.
type Shown = BTreeMap<String, (String, &'static str, String)>;

fn shown(found: &Found) -> Shown {
    let digest = |data: &Option<Vec<u8>>| data.as_deref().map(store::sha);
    found
        .risky
        .iter()
        .map(|(item, why)| {
            let path = item.live.to_string_lossy().into_owned();
            let replaced_by = if item.intended_known {
                format!("is:{}", digest(&item.intended).unwrap_or_default())
            } else {
                format!(
                    "unseen:{}",
                    found.unseen.get(&path).cloned().unwrap_or_default()
                )
            };
            (
                path,
                (
                    digest(&item.live_data).unwrap_or_default(),
                    *why,
                    replaced_by,
                ),
            )
        })
        .collect()
}

/// A fresh check's findings, when that is exactly what was shown;
/// otherwise why not. A check that cannot run now refuses, whatever the environment says:
/// the answer cannot be shown to still hold.
fn still_as_shown(
    before: &Found,
    home: &Path,
    during: &str,
    after_what: &str,
) -> Result<Found, String> {
    let fresh = match check(home) {
        Ok(found) => found,
        Err(Problem::WrongRoot(root)) => {
            return Err(format!(
                "mise now resolves the config root as {root}, not this home."
            ));
        }
        Err(Problem::CouldntRun(why)) => {
            return Err(format!(
                "couldn't check again {after_what} ({why}). Run wsa again to review it."
            ));
        }
    };
    if let (None, Some(why)) = (&before.exposed, &fresh.exposed) {
        return Err(format!("{why}."));
    }
    let (before, after) = (shown(before), shown(&fresh));
    if before == after {
        return Ok(fresh); // back up the bytes just checked
    }
    let moved: Vec<String> = before
        .keys()
        .chain(after.keys())
        .filter(|path| before.get(*path) != after.get(*path))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|path| model::tilde(Path::new(path), home))
        .collect();
    Err(format!(
        "{} changed {during}, so your answer no longer covers what the apply would \
         overwrite. Run wsa again to review it.",
        moved.join(", ")
    ))
}

/// Save every file at risk: how many and where, or which could not be saved and why. One
/// failure does not stop the others, and is never passed over: any failure is `Err`.
fn back_up(
    risky: &[(Item, &'static str)],
    store_root: &Path,
    home: &Path,
) -> Result<(usize, String), String> {
    let repo = match paths::repo() {
        Ok(repo) => repo,
        Err(error) => return Err(format!("couldn't back up anything ({error:#}).")),
    };
    let mut set = BackupSet::new(store_root, "pre-apply", &repo, home);
    let mut failed = Vec::new();
    for (item, why) in risky {
        match set.save(&item.live, item.live_data.as_deref(), why) {
            Ok(Some(_)) => {}
            // Nothing written is a failure here: every file at risk has content to keep.
            Ok(None) => failed.push(format!(
                "{} (nothing was saved)",
                model::tilde(&item.live, home)
            )),
            Err(error) => failed.push(format!(
                "{} ({})",
                model::tilde(&item.live, home),
                model::describe(&error)
            )),
        }
    }
    let dir = set
        .dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default();
    if failed.is_empty() && set.saved.len() == risky.len() {
        return Ok((set.saved.len(), dir));
    }
    if failed.is_empty() {
        failed.push(format!(
            "{} of {} file(s)",
            risky.len() - set.saved.len(),
            risky.len()
        ));
    }
    let mut problem = format!("couldn't back up {}", failed.join("; "));
    if !set.saved.is_empty() {
        problem.push_str(&format!(" (what was saved is in {dir})"));
    }
    problem.push('.');
    Err(problem)
}

/// Show what would be lost and ask. `false`: do not apply (said on standard error).
fn confirm(risky: &[(Item, &'static str)], home: &Path) -> bool {
    let color = term::color_on_stdout();
    let paint = if color { Paint::Color } else { Paint::Plain };
    for (item, _) in risky {
        let live = model::tilde(&item.live, home);
        if item.intended_known {
            let diff = diffs::unified(
                item.live_data.as_deref(),
                item.intended.as_deref(),
                &format!("{live} (live)"),
                &format!("{live} (repo)"),
                paint,
            );
            let _ = std::io::stdout().write_all(&diff);
        } else {
            out(&format!("{live}: no diff to show ({})", item.note));
        }
    }
    out(&term::paint(
        "wsa: the apply would overwrite these, and the baseline doesn't hold them:",
        "33",
        color,
    ));
    for (item, why) in risky {
        let what = if *why == LOCAL_EDIT {
            "edited here since the last deploy"
        } else {
            "differs, and no baseline says which side changed"
        };
        out(&format!("  {}  ({what})", model::tilde(&item.live, home)));
    }
    let unseen = risky
        .iter()
        .filter(|(item, _)| !item.intended_known)
        .count();
    if unseen > 0 {
        out(&format!(
            "wsa: for {unseen} of these mise gave no diff that ws can show or check, so a yes covers \
             whatever mise writes there."
        ));
    }
    if !term::interactive() {
        err(&format!(
            "wsa: refusing to overwrite them non-interactively. Nothing applied. Keep an edit with ws \
             reconcile (record or merge), or overwrite them anyway with {RAW} (its pre-dotfiles hook backs \
             them up first, and stops the apply if it can't)"
        ));
        return false;
    }
    if crate::ui::confirm(
        "Apply anyway and overwrite them? wsa backs each up first, and stops if it can't.",
        false,
    ) {
        return true;
    }
    err(
        "wsa: nothing applied. Keep an edit with ws reconcile (record or merge), then run wsa again.",
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source whose listing fails, before its first entry or after some of them, or that of a directory in it, was not
    /// looked through: what was seen until then says nothing of the rest. So no variable lets an apply go on, whether or
    /// not a copy of a private file is behind it. (In a process of its own: the state directory and the checkout are
    /// named in its environment.)
    #[test]
    fn a_listing_that_ends_early_is_no_listing() {
        use fs::cut_short::listing;
        let name = "a_listing_that_ends_early_is_no_listing";
        let Some(dir) = reconcile::tests::in_a_process_of_its_own("apply", name) else {
            return;
        };
        let source = dir.join("outside/d");
        let inside = source.join("in/side");
        std::fs::create_dir_all(&inside).unwrap();
        for at in [&source, &source.join("in"), &inside] {
            std::fs::write(at.join("one"), "one\n").unwrap();
            std::fs::write(at.join("two"), "two\n").unwrap();
        }
        model::SAID.set(Some(serde_json::json!({"files": [
            {"target": "~/d", "source": source, "mode": "copy", "state": "differs"},
        ]})));
        let goes_on = || matches!(couldnt_run("a reason", true), Decision::Apply { .. });
        let mut wrong = Vec::new();
        for is_private in [false, true] {
            if is_private {
                let data = b"synthetic private content\n";
                std::fs::write(inside.join(store::sha(data)), data).unwrap();
            }
            assert_eq!(goes_on(), !is_private, "it is listed to its end");
            for cut in [&source, &source.join("in"), &inside] {
                let all = std::fs::read_dir(cut).unwrap().count();
                for seen in 0..=all {
                    for kind in [
                        std::io::ErrorKind::PermissionDenied,
                        std::io::ErrorKind::NotFound,
                        std::io::ErrorKind::Other,
                    ] {
                        if listing(cut, seen, kind, goes_on) {
                            wrong.push((is_private, cut.clone(), seen, kind));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
    }

    fn asks(args: &[&str]) -> Option<Result<(), String>> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        help(&args)
    }

    #[test]
    fn help_is_read_as_argparse_read_it() {
        for yes in [
            &["-h"][..],
            &["--help"],
            &["--h"],
            &["--hel"],
            &["-hx"],
            &["-x", "-h"],
            &["--skip=a", "--help"],
        ] {
            assert_eq!(asks(yes), Some(Ok(())), "{yes:?}");
        }
        for no in [
            &[][..],
            &["--force-dotfiles"],
            &["--", "-h"],
            &["x", "--", "--help"],
            &["--hx"],
            &["-xh"],
            &["--"],
            &["-"],
            &["--helpful"],
        ] {
            assert_eq!(asks(no), None, "{no:?}");
        }
        assert_eq!(asks(&["--help=1"]), Some(Err("1".to_string())));
    }

    #[test]
    fn only_arguments_that_change_what_is_applied_are_kept_back() {
        let refused = |args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            refused_argument(&args)
        };
        for passes in [
            &[][..],
            &[
                "--force-dotfiles",
                "--dry-run",
                "-n",
                "-y",
                "-vq",
                "--prune-dotfiles",
            ],
            &[
                "--only", "tools", "--skip", "task", "--jobs", "4", "-j", "4", "-j4", "-nj", "4",
            ],
            &["--only=tools,task", "--jobs=2"],
            &["--", "status", "-C", "/x"], // mise itself takes nothing after `--`
            &["--environment", "--cdx", "--updates"], // not those options: mise's to reject
            &["-jC"],                      // `C` is -j's value here, and mise rejects it
        ] {
            assert_eq!(refused(passes), None, "{passes:?}");
        }
        for (args, names) in [
            (&["-C", "/x"][..], "-C "),
            (&["-nyC/x"], "-C "),
            (&["-qE", "x"], "-E "),
            (&["--only", "tools", "--env=x"], "--env "),
            (&["--update"], "--update "),
            (&["unapply"], "'unapply' is not an option"),
            (&["--only", "tools", "status"], "'status' is not an option"),
            (&["-j", "4", "plan"], "'plan' is not an option"),
            (&["--only=tools", "tools"], "'tools' is not an option"),
        ] {
            let why = refused(args).unwrap_or_default();
            assert!(why.starts_with(names), "{args:?}: {why}");
        }
    }

    #[test]
    fn the_config_root_is_compared_as_a_path_not_as_text() {
        let same = |a: &str, b: &str| same_path(Path::new(a), Path::new(b));
        assert!(same("/home/me", "/home/me/"));
        assert!(same("/home/me", "/home//me/."));
        assert!(same("/home/me", "/home/other/../me"));
        assert!(!same("/home/me", "/home/me2"));
        assert!(!same("/home/me", "/home"));
        assert_eq!(same("/home/Me", "/home/me"), cfg!(windows));
        if cfg!(windows) {
            assert!(same("c:\\users\\me", "C:/Users/Me"));
        }
    }

    #[test]
    fn the_config_root_is_the_first_files() {
        let doc = serde_json::json!({"files": [{"origin": {"config_root": "/h"}}, {"origin": {"config_root": "/x"}}]});
        assert_eq!(config_root(&doc), Some("/h"));
        for none in [
            serde_json::json!({"files": []}),
            serde_json::json!({"files": [{"origin": {}}]}),
            serde_json::json!({"files": [{"origin": {"config_root": ""}}]}),
            serde_json::json!({"files": [{"origin": {"config_root": 3}}]}),
            serde_json::json!({"files": "x"}),
            serde_json::json!([]),
        ] {
            assert_eq!(config_root(&none), None, "{none}");
        }
    }
}
