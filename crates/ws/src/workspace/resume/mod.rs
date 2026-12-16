//! `ws resume` (stage 2.6b): recent projects, unfinished work, notes and failed runs, and
//! a way back into one of them.
//!
//! What is asked, in the Python's order of precedence (`resume.main`, plan section D):
//!
//! - `--note TEXT`: a note (the next step's).
//! - a project: opened as `ws open [--cd] [--tab] -- <project>` opens it, in this process
//!   (`open::run_with`): one resolution, by `ws open`'s rules.
//! - otherwise the rows (`rows`): `--json`, or the lines and then pueue's queue (the
//!   picker is a later step's).
//!
//! Not yet routed: a released binary forwards `resume` to the Python; a debug build runs
//! this with `WS_DEBUG_RESUME=native` (`cli::native_resume_for_a_test`).
//!
//! - `args`: the command line, as the Python's parser reads it.
//! - `rows`: what is listed, as lines and as JSON.
//! - `notes`: reading notes.

pub mod args;
pub mod notes;
pub mod rows;

use std::ffi::OsString;
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use crate::core::{process, term};
use crate::palette::catalog::write_out;
use crate::workspace::{discover, open};

/// How long `pueue status` is waited for.
const PUEUE_LIMIT: Duration = Duration::from_secs(5);

/// What the command line asks, before anything about this host is looked at: the help and
/// a usage error are answered whatever the checkout pins.
pub enum Asked {
    Answered(ExitCode),
    Resume(args::Resume),
}

pub fn asked(words: &[OsString]) -> Asked {
    match args::parse(words) {
        args::Parsed::Exit {
            code,
            stdout,
            stderr,
        } => {
            if !stdout.is_empty() {
                let _ = write_out(&stdout);
            }
            if !stderr.is_empty() {
                let _ = std::io::stderr().write_all(stderr.as_bytes());
            }
            Asked::Answered(ExitCode::from(code))
        }
        args::Parsed::Namespace(namespace) => Asked::Resume(args::Resume::of(&namespace)),
    }
}

/// `ws resume`, whole, once its command line is read.
pub fn run(resume: &args::Resume) -> ExitCode {
    // Read once an invocation, and said once when it cannot be (Q.7).
    let prefs = discover::load_prefs();
    if resume.note.is_some() {
        // (Not reached by a released binary, which forwards `resume` until it is routed
        // natively; writing a note is the next step's.)
        term::fail("ws resume --note: not native yet");
        return ExitCode::from(70);
    }
    if let Some(project) = resume.project.as_deref().filter(|word| !word.is_empty()) {
        // As `ws open [--cd] [--tab] -- <project>` opens it: the word whole, a word that
        // begins with `-` included.
        let opening = crate::workspace::args::Open {
            project: Some(project.to_string()),
            cd: resume.cd,
            tab: resume.tab,
            ..Default::default()
        };
        return open::run_with(&opening, Some(prefs));
    }
    let rows = rows::rows(&prefs);
    if resume.json {
        return write_out(&rows::as_json(&rows));
    }
    let lines: Vec<String> = rows.iter().map(rows::line).collect();
    let text = if lines.is_empty() {
        "No recent projects. Open one with ws open <path>.\n".to_string()
    } else {
        lines.join("\n") + "\n"
    };
    let code = write_out(&text);
    if process::which("pueue").is_some() {
        let _ = write_out("\nQueued jobs (pueue):\n");
        queue();
    }
    code
}

/// `pueue status`, on this program's own output, for at most five seconds (Q.7): only that
/// query is ever stopped, never a queued job, and a failure or a time-out is said. The
/// listing above it stands whatever pueue does.
fn queue() {
    let mut command = Command::new("pueue");
    command.arg("status").stdin(Stdio::null());
    for name in crate::forward::HAND_OFF_ENV {
        command.env_remove(name);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            rows::say(&format!("pueue status could not be started: {error}"));
            return;
        }
    };
    let deadline = Instant::now() + PUEUE_LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let code = crate::workspace::plan::execute::status_code(status);
                    rows::say(&format!(
                        "pueue status failed (exit {code}); what it said is above"
                    ));
                }
                return;
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                // The query this program started, through the handle it was started with:
                // nothing the queue runs is touched.
                let _ = child.kill();
                let _ = child.wait();
                rows::say(&format!(
                    "pueue status did not answer in {} s and was stopped (only that query: \
                     no queued job was touched)",
                    PUEUE_LIMIT.as_secs()
                ));
                return;
            }
            Err(error) => {
                rows::say(&format!("pueue status could not be waited for: {error}"));
                return;
            }
        }
    }
}
