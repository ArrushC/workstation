//! Carrying out a validated plan, in order, through one narrow door to the world.
//!
//! `carry_out` takes a `Plan` by value: the only thing that makes one is
//! `plan::validate`. It has no entry that takes a command line.
//!
//! Everything that changes anything goes through `Effects`: the registry's transaction,
//! the hand-back to the shell, a program started, a file written, a line said. The real
//! one (`Host`) does them; a test's records them in the order they were asked for and
//! answers as it is told to, which is how the order of effects is held directly: the
//! registry before any session, nothing after a registry that could not be written,
//! nothing typed before a creation succeeded.
//!
//! Between `validate` and here things can change: a directory removed, a session ended or
//! started by someone else. Before each consequential step what it rests on is looked at
//! again where that can be done (`still_a_directory`, and for sessions a fresh query).
//! That narrows the gap between deciding and doing; it does not close it, and nothing
//! here says it does.

use std::path::Path;
use std::process::Command;

use super::{Directory, Entry, Inner, Plan, Tab};
use crate::core::{handback, process, term};
use crate::workspace::registry::{self, Registry};

/// The one door to the world. Each method is one effect or one read-only look.
pub trait Effects {
    /// A line on standard output.
    fn say(&mut self, line: &str);
    /// `ws: <line>` on standard error: something was stopped.
    fn fail(&mut self, line: &str);
    /// Record the workspace in the registry: the whole transaction (`registry::record`).
    /// `free` is asked about the registry on every read the writer makes.
    fn record(
        &mut self,
        session: &str,
        path: &str,
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String>;
    /// Hand a `cd` back to the calling shell.
    fn hand_back_cd(&mut self, directory: &str) -> Result<(), String>;
    /// Whether the directory is (still) there. Read-only.
    fn still_a_directory(&mut self, path: &Path) -> bool;
    /// Start a program with this argv, its input and output the person's own, and wait:
    /// its exit status (127 when it could not be started).
    fn run(&mut self, argv: &[String], cwd: Option<&Path>) -> i32;
    /// The project's own mise tasks, to list. Read-only (`mise tasks ls --local --json`).
    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String);
}

/// What `carry_out` came to: the exit status.
pub type Outcome = i32;

/// Carry out a plan. Returns the exit status.
pub fn carry_out(plan: Plan, effects: &mut dyn Effects) -> Outcome {
    match plan.0 {
        Inner::Directory(plan) => directory(plan, effects),
        Inner::Tab(plan) => tab(plan, effects),
    }
}

/// The registry first, for every kind: an open that cannot be recorded does nothing
/// else. `false`: it was said, and nothing more is to be done.
fn record(entry: &Entry, effects: &mut dyn Effects) -> bool {
    let free = |registry: Option<&Registry>| entry.free_in(registry);
    match effects.record(&entry.session, &entry.path, &free) {
        Ok(()) => true,
        Err(why) => {
            effects.fail(&why);
            false
        }
    }
}

fn gone(path: &Path, effects: &mut dyn Effects) -> Outcome {
    effects.fail(&format!(
        "{} was a directory a moment ago and is not one now. The workspace was recorded; \
         nothing else was done",
        path.display()
    ));
    1
}

fn directory(plan: Directory, effects: &mut dyn Effects) -> Outcome {
    if !record(&plan.entry, effects) {
        return 1;
    }
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    let path = &plan.entry.path;
    if plan.no_tab {
        effects.say(
            "ws: no WezTerm or Windows Terminal session to open a tab in; changing directory instead",
        );
    }
    if plan.hand_back {
        if let Err(why) = effects.hand_back_cd(path) {
            effects.fail(&format!(
                "could not tell the shell to change directory ({why}). The workspace was \
                 recorded; this shell is where it was"
            ));
            return 1;
        }
    } else {
        effects.say(&format!("cd {}", process::shell_join(&[path.as_str()])));
    }
    effects.say(&format!(
        "{}: {path}  ({}; this shell is now in the project)",
        plan.label, plan.why
    ));
    if let Some(editor) = &plan.editor {
        effects.say(&format!("  editor for this project: {editor}"));
    }
    let (tasks, trust) = effects.tasks(&plan.path);
    if !tasks.is_empty() {
        let names: Vec<&str> = tasks
            .iter()
            .take(12)
            .map(|(name, _)| name.as_str())
            .collect();
        effects.say(&format!("  tasks: {}  (mise run <task>)", names.join(", ")));
    } else if !trust.is_empty() {
        effects.say(&format!("  tasks: {trust}"));
    }
    0
}

fn tab(plan: Tab, effects: &mut dyn Effects) -> Outcome {
    if !record(&plan.entry, effects) {
        return 1;
    }
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    effects.run(&plan.argv, None)
}

/// The real world.
pub struct Host;

impl Effects for Host {
    fn say(&mut self, line: &str) {
        use std::io::Write;
        // A reader that has gone away is not this program's failure.
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    fn fail(&mut self, line: &str) {
        term::fail(line);
    }

    fn record(
        &mut self,
        session: &str,
        path: &str,
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String> {
        registry::record(session, path, free)
    }

    fn hand_back_cd(&mut self, directory: &str) -> Result<(), String> {
        match handback::hand_back("cd", directory) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the shell gave no file to answer in".to_string()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn still_a_directory(&mut self, path: &Path) -> bool {
        path.is_dir()
    }

    fn run(&mut self, argv: &[String], cwd: Option<&Path>) -> i32 {
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        for name in crate::forward::HAND_OFF_ENV {
            command.env_remove(name);
        }
        match command.status() {
            Ok(status) => status_code(status),
            Err(error) => {
                term::fail(&format!("could not start {}: {error}", argv[0]));
                i32::from(process::NOT_FOUND)
            }
        }
    }

    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String) {
        crate::workspace::open::project_tasks(path)
    }
}

/// A program's exit status as a shell reports it: its code, or 128 and its signal.
pub(crate) fn status_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}
