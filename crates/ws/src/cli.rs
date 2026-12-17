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
    "health",
    "open",
    "runs",
    "bench",
    "backup",
    "debug",
    "services",
    "resume",
];

/// What this program serves that is not a command name: the palette (no words, or words
/// that begin with no command), fzf's preview callback, and the usage text. The Python is
/// told these too (`forward::NATIVE_ENV`), under these names.
pub const ROUTES: &[&str] = &["palette", "_preview", "usage"];

/// Commands that exist only here; the Python never had them.
pub const OWN: &[&str] = &["--version", "check-repo", "activate"];

/// The Python's commands this program still hands to it. `check-repo` holds a tree to this
/// list: each must be in the tree's Python, and anything else a tree runs must be native.
/// Nothing else is forwarded: a first word that is no command at all is the palette's
/// search, which is this program's own.
///
/// Empty from 0.1.19 (stage 2.6b, `resume` native): nothing is handed to the Python. The
/// forwarding itself (`forward`) stays until stage 2.7 removes it, and is held by its tests
/// through `forwarded_for_a_test`.
pub const FORWARDED: &[&str] = &[];

/// Debug builds only (the tests' builds): `WS_DEBUG_FORWARD` names one command that is
/// handed to the Python as a release that still forwarded it handed it (left out of the
/// commands the Python is told this binary runs, `forward::to_python_as_forwarded`), so that
/// the forwarding kept until stage 2.7 stays tested with nothing left to forward. A released
/// binary forwards exactly `FORWARDED`.
fn forwarded_for_a_test(first: &str) -> bool {
    #[cfg(debug_assertions)]
    if std::env::var("WS_DEBUG_FORWARD").is_ok_and(|named| !named.is_empty() && named == first) {
        return true;
    }
    let _ = first;
    false
}

/// `ws -h`, `ws --help`: the Python's text, word for word.
const USAGE: &str = "\
usage: ws [words...]          the palette (search starts with the words)
       ws reconcile [...]     review dotfiles that differ from the repo (ws reconcile -h)
       ws open [project]      open a project workspace (ws open -h)
       ws apply [...]         apply the repo's dotfiles, asking before a local edit is lost (wsa)
       ws health              run the health report and fix a finding
       ws help                the cheatsheet (wsh)
       ws actions [--json]    list every action and what it runs
       ws edit|diff|status|record [...]   delegate to mise dot (flags pass through)
       ws update [...]       update this host through its mise task
       ws runs [...]         record commands, browse output and rerun a previous run
       ws services [...]     project services through process-compose
       ws debug [...]        record/replay debugging through rr (Linux)
       ws bench [...]        benchmarks with Git and host metadata
       ws resume [...]       recent projects, notes, jobs and failed runs
       ws backup [...]       configured restic backups and restore checks

Use ws <command> --help for details. Legacy wse/wsd/wss/wsr/wsu/wsa/wsh still work.
";

pub fn main(args: Vec<OsString>) -> ExitCode {
    let first = args.first().and_then(|a| a.to_str()).unwrap_or("");
    if forwarded_for_a_test(first) {
        return forward::to_python_as_forwarded(&args);
    }
    match first {
        // `ws backup`'s own step between mise and restic: internal, run by mise, and
        // refused without what `ws backup` hands it (no usage, completion or catalogue).
        crate::workflows::backup::GUARD => crate::workflows::backup::guard(&args[1..]),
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
        "health" => guarded(None, || crate::palette::health::main(&args[1..])),
        // fzf's callback for the row under the cursor: it reads one file a picker wrote.
        "_preview" => guarded(None, || crate::palette::preview::main(&args[1..])),
        // The usage text says nothing about the checkout: it is never refused.
        "-h" | "--help" => crate::palette::catalog::write_out(USAGE),
        // `ws open`, whole (stage 2.4b). The command line is read first: its help and a
        // usage error say nothing about this host and are answered whatever the checkout
        // pins, before any workspace operation. Everything else reads this host's
        // workspace data, and some of it writes: held to the pin.
        "open" => match crate::workspace::open::asked(&args[1..]) {
            crate::workspace::open::Asked::Answered(code) => code,
            crate::workspace::open::Asked::Open(open) => {
                guarded(None, || crate::workspace::open::run(&open))
            }
        },
        // `ws runs`, `ws bench` (stage 2.5): the record store, natively. Their help and
        // usage errors are answered whatever the checkout pins (they say nothing about the
        // host); everything else reads or writes this host's records: held to the pin.
        "runs" => records_command(
            &args[1..],
            crate::records::args::runs,
            crate::records::runs::main,
        ),
        "bench" => records_command(
            &args[1..],
            crate::records::args::bench,
            crate::records::bench::main,
        ),
        // `ws backup`, `ws debug`, `ws services` (stage 2.6a): restic, rr and process-compose,
        // natively. Their help and usage errors are answered whatever the checkout pins,
        // before anything is read or started; everything else is held to the pin.
        "backup" => tool_command(
            &args[1..],
            |words| {
                matches!(
                    crate::workflows::args::backup(words),
                    crate::workflows::args::Parsed::Exit { .. }
                )
            },
            crate::workflows::backup::main,
        ),
        "debug" => tool_command(
            &args[1..],
            |words| {
                matches!(
                    crate::workflows::args::debug(words),
                    crate::workflows::args::Parsed::Exit { .. }
                )
            },
            crate::workflows::debug::main,
        ),
        "services" => tool_command(
            &args[1..],
            crate::workflows::services::is_help,
            crate::workflows::services::main,
        ),
        // `ws resume` (stage 2.6b), natively. Its help and usage errors are answered
        // whatever the checkout pins; everything else reads this host's workspace data, and
        // a note or an open writes: held to the pin.
        "resume" => match crate::workspace::resume::asked(&args[1..]) {
            crate::workspace::resume::Asked::Answered(code) => code,
            crate::workspace::resume::Asked::Resume(resume) => {
                guarded(None, || crate::workspace::resume::run(&resume))
            }
        },
        // The Python's, until it is ported (none since stage 2.6b; kept until 2.7).
        _ if FORWARDED.contains(&first) => forward::to_python(&args),
        // No words, or words that begin with no command: the palette, searching for them.
        _ => guarded(None, || crate::palette::picker::main(&args)),
    }
}

/// `ws runs` or `ws bench`: the help or a usage error at once, anything else held to the pin.
fn records_command(
    words: &[OsString],
    parse: fn(&[OsString]) -> crate::records::args::Parsed,
    run: fn(&[OsString]) -> ExitCode,
) -> ExitCode {
    match parse(words) {
        crate::records::args::Parsed::Exit { .. } => run(words),
        crate::records::args::Parsed::Namespace(_) => guarded(None, || run(words)),
    }
}

/// `ws backup`, `ws debug` or `ws services`: what only answers the command line (its help,
/// a usage error) at once; anything else held to the pin.
fn tool_command(
    words: &[OsString],
    answers_only: fn(&[OsString]) -> bool,
    run: fn(&[OsString]) -> ExitCode,
) -> ExitCode {
    if answers_only(words) {
        run(words)
    } else {
        guarded(None, || run(words))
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
