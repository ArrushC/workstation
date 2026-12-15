//! `ws debug check|record|replay`: rr's record and replay, on Linux (stage 2.6a). rr owns
//! its trace store and its own interrupts.
//!
//! - `record` and `replay`: this process becomes rr (exec), with the arguments after one
//!   leading `--`; a signal to this pid is rr's.
//! - `check`: rr records `/usr/bin/true` into a trace store of the check's own (a private
//!   directory made for it, given as `_RR_TRACE_DIR`), then replays it. `ws` stays rr's
//!   parent for this: an interrupt is rr's, `ws` waits for rr to end, and once one was
//!   seen the replay is never started, whatever the record returned (130 when it returned
//!   0), and one seen before the record would start means no record either (130). The
//!   directory is removed once rr has ended; what could not be removed is said,
//!   and a check that otherwise passed then fails.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode};

use super::args::{self, Parsed, Value};
use crate::core::delegate::{self, Finished, Step, Watch};
use crate::core::owned::OwnedDir;
use crate::records::show::{self, NL};

pub const BANNER: &str =
    "Recording and replaying true (VMs must expose hardware performance counters):";

pub fn main(words: &[OsString]) -> ExitCode {
    let namespace = match args::debug(words) {
        Parsed::Namespace(namespace) => namespace,
        Parsed::Exit {
            code,
            stdout,
            stderr,
        } => return super::answered(code, &stdout, &stderr),
    };
    if cfg!(windows) {
        return show::die("rr requires Linux; run ws debug on a Linux host", 2);
    }
    if super::on_path("rr").is_none() {
        return show::die(
            "rr is not installed. It is provisioned by mise's Linux system packages; run ws \
             update on a host with sudo.",
            127,
        );
    }
    let action = namespace.text("action").unwrap_or_default();
    if action == "check" {
        return check();
    }
    let mut rest = match namespace.get("args") {
        Value::List(words) => words.clone(),
        _ => Vec::new(),
    };
    if rest.first().is_some_and(|word| word == "--") {
        rest.remove(0);
    }
    if action == "record" && rest.is_empty() {
        return show::die("usage: ws debug record -- <program> [arguments...]", 2);
    }
    let mut command = Command::new("rr");
    command.arg(action).args(&rest);
    delegate::hand_over(command, Path::new("rr"))
}

fn check() -> ExitCode {
    {
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "{BANNER}{NL}");
        let _ = out.flush();
    }
    // In place before anything is made or started, and held until the trace store is
    // removed: a second Ctrl-C then does not stop the removal.
    let watch = match Watch::start() {
        Ok(watch) => watch,
        Err(Step::NotWatched(error)) => {
            return show::die(&delegate::not_watched(&error, Path::new("rr")), 1);
        }
        Err(other) => return show::die(&format!("{other:?}"), 1),
    };
    let dir = match OwnedDir::make("ws-rr-check-") {
        Ok(dir) => dir,
        Err(error) => {
            return show::die(
                &format!("could not make a directory for the check's trace store: {error}"),
                1,
            );
        }
    };
    let trace = dir.path().join("trace");
    let step = |action: &str, more: &[&OsStr]| {
        let mut command = Command::new("rr");
        command
            .arg(action)
            .args(more)
            .env("_RR_TRACE_DIR", dir.path());
        watch.run(command)
    };
    let recorded = step(
        "record",
        &[
            OsStr::new("-o"),
            trace.as_os_str(),
            OsStr::new("/usr/bin/true"),
        ],
    );
    // An interrupt seen at any time before the replay would start (during the record, or
    // after it) means no replay.
    let ran = match recorded {
        Ok(Finished {
            code: 0,
            interrupted: false,
        }) if !watch.seen() => step("replay", &[OsStr::new("-a"), trace.as_os_str()]),
        Ok(finished) => Ok(Finished {
            interrupted: finished.interrupted || watch.seen(),
            ..finished
        }),
        other => other,
    };
    let status = match ran {
        Ok(finished) => finished.status(),
        Err(Step::NotStarted(error)) => {
            show::warn(&format!("could not start rr: {error}"));
            i32::from(crate::core::process::NOT_FOUND)
        }
        Err(Step::NotWatched(_)) => unreachable!("the watch is in place"),
        // An interrupt seen before rr would have started (the record, or the replay):
        // that step was not started.
        Err(Step::Cancelled) => 130,
        Err(Step::NotWaited(error)) => {
            // rr may still be using the trace store: it is left as it is.
            show::warn(&format!(
                "could not wait for rr ({error}); it may still be running, and its trace store \
                 {} is kept",
                dir.path().display()
            ));
            return ExitCode::FAILURE;
        }
    };
    let cleanup = dir.remove();
    super::report(&cleanup);
    let status = if status == 0 && watch.seen() {
        130
    } else {
        status
    };
    drop(watch);
    delegate::leave(super::after_cleanup(status, &cleanup))
}
