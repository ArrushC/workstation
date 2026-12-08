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
    "complete",
    "help",
    "actions",
];

/// Commands that exist only here; the Python never had them.
pub const OWN: &[&str] = &["--version", "check-repo", "activate"];

/// The Python's commands this program still hands to it. `check-repo` holds a tree to this
/// list: each must be in the tree's Python, and anything else a tree runs must be native.
/// (An unknown first word is the palette's search, which is the Python's too, but nothing a
/// hook or a task should ever run.)
pub const FORWARDED: &[&str] = &[
    "backup", "bench", "debug", "health", "open", "resume", "runs", "services", "_preview",
];

pub fn main(args: Vec<OsString>) -> ExitCode {
    let first = args.first().and_then(|a| a.to_str()).unwrap_or("");
    match first {
        "--version" if args.len() == 1 => {
            println!("{}", version::line());
            ExitCode::SUCCESS
        }
        "check-repo" => check_repo(&args[1..]),
        "activate" => crate::pointer::main(&args[1..]),
        "edit" | "diff" | "status" | "record" | "update" => commands::delegated(first, &args[1..]),
        "baseline" => baseline(&args[1..]),
        "apply" => crate::dotfiles::apply::main(&args[1..], pin_refusal()),
        "reconcile" => guarded(None, || crate::dotfiles::reconcile::main(&args[1..])),
        // Not held to the checkout's pin: it answers from what it has and never complains.
        "complete" => crate::complete::main(&args[1..]),
        // The catalogue is this checkout's own data: an older binary than the checkout pins
        // must not interpret it.
        "help" => guarded(None, crate::palette::catalog::help_main),
        "actions" => guarded(None, || crate::palette::catalog::actions_main(&args[1..])),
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

/// Can this binary operate that tree? Exit 0 with no findings, 1 with any, 2 for misuse.
/// An older binary than the tree pins refuses outright: it cannot judge a newer tree.
fn check_repo(args: &[OsString]) -> ExitCode {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!(
            "usage: ws check-repo [--json] <dir>\n\nCan this ws operate that tree? Exit 0 when it can, 1 with each \
             contract it breaks named, 2 for misuse."
        );
        return ExitCode::SUCCESS;
    }
    let as_json = args.iter().any(|arg| arg == "--json");
    let dirs: Vec<&OsString> = args.iter().filter(|arg| *arg != "--json").collect();
    let [dir] = dirs.as_slice() else {
        eprintln!("usage: ws check-repo [--json] <dir>");
        return ExitCode::from(2);
    };
    let dir = Path::new(dir);
    // The pin that matters is the one in the tree being asked about.
    guarded(Some(dir), || {
        let findings = crate::checkrepo::run(dir);
        if as_json {
            println!("{}", crate::checkrepo::as_json(&findings));
        } else if findings.is_empty() {
            println!(
                "ws check-repo: ws {} can operate {}",
                version::current(),
                dir.display()
            );
        } else {
            for finding in &findings {
                println!(
                    "{}: {}: {}",
                    finding.contract, finding.path, finding.message
                );
            }
            eprintln!(
                "ws check-repo: ws {} cannot operate {}: {} finding(s)",
                version::current(),
                dir.display(),
                findings.len()
            );
        }
        if findings.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    })
}
