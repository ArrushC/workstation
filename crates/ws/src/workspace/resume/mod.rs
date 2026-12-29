//! `ws resume` (stage 2.6b): recent projects, unfinished work, notes and failed runs, and
//! a way back into one of them.
//!
//! What is asked, in the Python's order of precedence (`resume.main`, plan section D):
//!
//! - `--note TEXT`: a note for the named project, else the worktree around the current
//!   directory, else the directory (`notes::save`).
//! - a project: opened as `ws open [--cd] [--tab] -- <project>` opens it, in this process
//!   (`open::run_with`): one resolution, by `ws open`'s rules.
//! - otherwise the rows (`rows`): `--json`, or the picker at a terminal with fzf (unless
//!   `--list`), or the lines and then pueue's queue.
//!
//! A picked row is opened as it was listed (`open::open_project`): the `Project` the row
//! was made from, never a word, a path, a session name or an enclosing worktree looked up
//! again, and only once the row's directory is found to be the one listed (`pick`).
//!
//! - `args`: the command line, as the Python's parser reads it.
//! - `rows`: what is listed, as lines and as JSON.
//! - `notes`: reading and writing notes.
//! - `pick`: the picked directory, held and looked at again.

pub mod args;
pub mod notes;
pub mod pick;
pub mod rows;

use std::ffi::OsString;
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use crate::core::{process, term};
use crate::palette::catalog::write_out;
use crate::records::show;
use crate::ui;
use crate::workspace::{discover, open};

/// How long `pueue status` is waited for.
const PUEUE_LIMIT: Duration = Duration::from_secs(5);

/// The picker's prompt and header (the Python's).
const PROMPT: &str = "resume>";
const HEADER: &str = "Enter: reopen workspace; notes: ws resume <project> --note TEXT";

/// `text` on stdout, each line ending as the Python's text streams wrote it (`\r\n` on
/// Windows, `show::lines`): what `resume` itself prints. (What `ws open` prints for it, an
/// open's own lines, is `ws open`'s, as it was when the Python handed it the open.)
pub(crate) fn print(text: &str) -> ExitCode {
    write_out(&show::lines(text))
}

/// `text` on stderr, each line ending as `print`'s.
pub(crate) fn eprint(text: &str) {
    let _ = std::io::stderr().write_all(show::lines(text).as_bytes());
}

/// `ws: <message>` on stderr, ending as `print`'s lines: a refusal of `resume`'s own (the
/// Python's `core.die`).
pub(crate) fn fail(message: &str) {
    show::warn(message);
}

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
                let _ = print(&stdout);
            }
            if !stderr.is_empty() {
                eprint(&stderr);
            }
            Asked::Answered(ExitCode::from(code))
        }
        args::Parsed::Namespace(namespace) => Asked::Resume(args::Resume::of(&namespace)),
    }
}

/// `ws resume`, whole, once its command line is read.
pub fn run(resume: &args::Resume) -> ExitCode {
    let note = resume.note.as_deref();
    if let Some(project) = resume
        .project
        .as_deref()
        .filter(|word| !word.is_empty() && note.is_none())
    {
        // As `ws open [--cd] [--tab] -- <project>` opens it: the word whole, a word that
        // begins with `-` included, `projects.toml` read (and its trouble said) by `ws open`
        // as it is for `ws open` itself.
        let opening = crate::workspace::args::Open {
            project: Some(project.to_string()),
            cd: resume.cd,
            tab: resume.tab,
            ..Default::default()
        };
        return open::run_with(&opening, None);
    }
    // Read once an invocation, and said once when it cannot be (Q.7).
    let (prefs, said) = discover::read_prefs();
    if let Some(said) = said {
        eprint(&format!("{said}\n"));
    }
    if let Some(text) = note {
        return notes::save(resume.project.as_deref(), text, &prefs);
    }
    let (rows, is_incomplete) = rows::rows(&prefs);
    if resume.json {
        let printed = print(&rows::as_json(&rows));
        return if is_incomplete {
            ExitCode::FAILURE
        } else {
            printed
        };
    }
    if !resume.list && term::interactive() && process::which("fzf").is_some() {
        if is_incomplete {
            fail("nothing was opened: what there is to pick from is incomplete");
            return ExitCode::FAILURE;
        }
        return picked(rows, resume, &prefs);
    }
    let lines: Vec<String> = rows.iter().map(rows::line).collect();
    let text = if lines.is_empty() {
        "No recent projects. Open one with ws open <path>.\n".to_string()
    } else {
        lines.join("\n") + "\n"
    };
    let code = print(&text);
    if process::which("pueue").is_some() {
        let _ = print("\nQueued jobs (pueue):\n");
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
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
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

/// The picker: a person picks a row, and exactly that row's project is opened, once its
/// directory is found to be the one listed.
fn picked(rows: Vec<rows::Row>, resume: &args::Resume, prefs: &toml::Table) -> ExitCode {
    let shown: Vec<String> = rows.iter().map(rows::shown).collect();
    // Held from before the picker starts until the open has made its last check.
    let held: Vec<pick::Held> = rows
        .iter()
        .map(|row| pick::hold(&row.project.path, &row.resolved))
        .collect();
    let chosen = ui::fzf_row(
        &shown,
        &ui::Fzf {
            prompt: PROMPT,
            header: HEADER,
            ..Default::default()
        },
    );
    let n = match chosen {
        ui::Row::Chosen(n) => n,
        ui::Row::Nothing => return ExitCode::SUCCESS,
        // (The Python's words.)
        ui::Row::NotOffered(_) => {
            fail(
                "the picker answered with something that is not one of the rows it was given; \
                 nothing was opened",
            );
            return ExitCode::FAILURE;
        }
    };
    let (row, held) = (&rows[n], &held[n]);
    let (path, resolved) = (&row.project.path, &row.resolved);
    if let Err(why) = pick::again(path, resolved, held) {
        fail(&why);
        return ExitCode::FAILURE;
    }
    let opening = crate::workspace::args::Open {
        cd: resume.cd,
        tab: resume.tab,
        ..Default::default()
    };
    open::open_project(&row.project, None, prefs, &opening, &mut || {
        pick::again(path, resolved, held)
    })
}
