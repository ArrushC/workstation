//! Command dispatch. During the migration a command is either this program's own or the
//! Python's, never both: see `NATIVE`.

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use crate::core::paths;
use crate::{commands, forward, version};

/// The Python CLI's subcommands that this program now runs itself. When it hands another
/// command to the Python it passes this list along (`forward::NATIVE_ENV`), and the Python
/// hands back exactly these: so no command can be passed back and forth, whichever versions
/// of the two meet.
pub const NATIVE: &[&str] = &[
    "edit",
    "diff",
    "status",
    "record",
    "update",
    "baseline",
    "apply",
    "reconcile",
];

/// Commands that exist only here; the Python never had them.
pub const OWN: &[&str] = &["--version", "check-repo"];

pub fn main(args: Vec<OsString>) -> ExitCode {
    let first = args.first().and_then(|a| a.to_str()).unwrap_or("");
    match first {
        "--version" if args.len() == 1 => {
            println!("{}", version::line());
            ExitCode::SUCCESS
        }
        "check-repo" => check_repo(&args[1..]),
        "edit" | "diff" | "status" | "record" | "update" => commands::delegated(first, &args[1..]),
        "baseline" => baseline(&args[1..]),
        "apply" => crate::dotfiles::apply::main(&args[1..], pin_refusal()),
        "reconcile" => guarded(None, || crate::dotfiles::reconcile::main(&args[1..])),
        // Everything else is the Python's until it is ported, including search words for the
        // palette and `--help`.
        _ => forward::to_python(&args),
    }
}

/// Run a command that reads this checkout's own data, unless this binary is older than the
/// one the checkout pins: an old binary must not interpret a newer checkout. The pass-through
/// commands and `update` are never guarded: `update` is how a host gets the newer binary.
fn guarded(repo: Option<&Path>, run: impl FnOnce() -> ExitCode) -> ExitCode {
    let pinned = match repo {
        Some(repo) => version::pinned(repo),
        None => paths::repo().ok().and_then(|repo| version::pinned(&repo)),
    };
    if let Some(refusal) =
        version::refusal(&version::current(), version::is_dev(), pinned.as_deref())
    {
        eprintln!("ws: {refusal}");
        return ExitCode::FAILURE;
    }
    run()
}

/// The bootstrap hooks. A binary older than the checkout's pin must not judge what an apply
/// would overwrite; what that means for each hook (stop the apply, or say so and carry on) is
/// the hook's to decide, after the caller's own promises (`WS_BACKED_UP`, `WS_NO_BACKUP`).
fn baseline(args: &[OsString]) -> ExitCode {
    crate::dotfiles::hook::main(args, pin_refusal())
}

/// Why this binary must not judge this checkout (it is older than the checkout's pin), when
/// that is so. `ws apply` treats it as the hook does: a check that could not run.
fn pin_refusal() -> Option<String> {
    let pinned = paths::repo().ok().and_then(|repo| version::pinned(&repo));
    version::refusal(&version::current(), version::is_dev(), pinned.as_deref())
}

/// Phase 1 replaces this with real checks (plan, task 7.1). Until then it accepts every tree
/// and says so on each run, so nothing can mistake it for a guarantee.
fn check_repo(args: &[OsString]) -> ExitCode {
    if args.len() != 1 {
        eprintln!("usage: ws check-repo <dir>");
        return ExitCode::from(2);
    }
    // The pin that matters is the one in the tree being asked about.
    guarded(Some(Path::new(&args[0])), || {
        eprintln!(
            "ws check-repo: placeholder, no compatibility guarantee yet (asked about {})",
            args[0].to_string_lossy()
        );
        ExitCode::SUCCESS
    })
}
