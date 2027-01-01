//! Commands that mise already implements. ws only names them; it never duplicates their logic.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitCode};

use crate::core::{process, term};
use crate::dotfiles::{apply, reconcile, store};

/// `ws edit|diff|status|record` are `mise dot …`; `ws update` is this host's update task.
/// Arguments pass through untouched, or nothing is started; mise's output is the output, and its
/// exit status is the exit status.
///
/// `edit` and `record` write in the checkout (and `edit --apply` in the home), so neither is started while the
/// baseline index is interrupted, but for their help and a preview. Nor is `edit --apply` where it would deploy copies
/// of private files (`reconcile::discloses`): mise runs no hook then. They are looked for before the editor is opened,
/// and not again. Nor with an option by which mise would deploy from elsewhere than is looked at, or as another
/// configuration has it (`apply::refused_argument`, as for `ws apply`).
/// (`update` pulls first, and its apply is stopped by the hook before it.)
pub fn delegated(command: &str, args: &[OsString]) -> ExitCode {
    let looks = |arg: &OsString| matches!(arg.to_str(), Some("-h" | "--help" | "-n" | "--dry-run"));
    let only_looks = args.iter().take_while(|arg| *arg != "--").any(looks);
    let changes = matches!(command, "edit" | "record") && !only_looks;
    let words = args.iter().map(|arg| arg.to_string_lossy().into_owned());
    let (flags, asked): (Vec<_>, Vec<_>) = words.partition(|arg| arg.starts_with('-'));
    // (mise takes `--apply=true` too.)
    let applies = |arg: &String| arg.starts_with("--apply");
    let so = "nothing was changed";
    // (Each by itself: their values are not among them any more.)
    let why_not = |arg: &String| apply::refused_argument(&[arg.into()]);
    let fails = |why| term::fail(&format!("{so}: {why} Leave it out, or --apply."));
    let refused = || flags.iter().find_map(why_not).map(fails).is_some();
    let discloses = || reconcile::discloses(&reconcile::sources(&asked), so);
    if changes && (store::refuses(so) || flags.iter().any(applies) && (refused() || discloses())) {
        return ExitCode::FAILURE;
    }
    let mise: &[&str] = match command {
        "edit" => &["dot", "edit"],
        "diff" => &["dot", "diff"],
        "status" => &["dot", "status"],
        "record" => &["dot", "add", "--changed"],
        "update" if cfg!(windows) => &["run", "update-windows"],
        "update" => &["run", "update"],
        other => unreachable!("not a delegated command: {other}"),
    };
    let argv = match process::mise_argv(mise) {
        Ok(argv) => argv,
        Err(error) => {
            eprintln!("ws: {error:#}");
            return ExitCode::from(2);
        }
    };
    let mut run = Command::new(&argv[0]);
    run.args(&argv[1..]).args(args);
    // mise and what it starts inherit nothing of the old hand-off (legacy sanitisation).
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        run.env_remove(name);
    }
    process::hand_over(run, Path::new("mise"))
}
