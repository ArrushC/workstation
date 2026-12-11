//! What opening a workspace will do, decided in full before any of it is done.
//!
//! `validate` is the only way to a `Plan`, and only a `Plan` is carried out
//! (`execute::carry_out` takes one by value and has no other way in). A `Plan`'s contents
//! are private to this module: nothing outside it can build one, add a step to one or
//! hand the executor a command line. (The executor is this module's child, `execute`,
//! which is how it alone reads them.)
//!
//! `validate` is a function of `Facts` and nothing else: it reads no file, asks no
//! program and looks at no environment variable. Everything it judges was gathered
//! beforehand, read-only (`open::gather`), so every decision here is a test with no
//! process started; and a fact that could not be gathered is carried as "unknown" and is
//! never read as permission (an unknown session state is not "no session").
//!
//! The kinds of plan are different types, on purpose. Creating a session, attaching to
//! one and resurrecting one are not one thing with a flag: the attaching kinds have no
//! field that could hold a startup command, a line to type or a layout, so there is no
//! way to make them carry one.
//!
//! Every refusal is made here, before the first effect: nothing is recorded, started,
//! typed or handed back for an open that is refused (decision H7).

use std::ffi::OsString;
use std::path::PathBuf;

use super::args::Open;
use super::identity;
use super::prefs::Preferences;
use super::registry::{self, Registry};
use super::sessions::Mux;
use crate::core::handback::has_control;

/// Carrying a plan out. A child of this module, so that it and nothing else can read what
/// a `Plan` holds.
pub mod execute;

/// Everything known about one open, gathered read-only before anything is decided.
#[derive(Clone, Debug)]
pub struct Facts {
    /// The project's label, as text.
    pub label: String,
    /// The project's directory, resolved.
    pub path: PathBuf,
    /// The word the person gave, when it named a path (the form asked for matters on
    /// Windows).
    pub asked: Option<OsString>,
    /// Its session name, or why it has none.
    pub session: Result<String, String>,
    /// Whether that name is established to be the one earlier versions gave it.
    pub established: Result<(), String>,
    /// The directory is there.
    pub is_directory: bool,
    /// The project's preferences, typed, or what in them cannot be acted on.
    pub preferences: Result<Preferences, String>,
    /// What holds workspaces here.
    pub mux: Mux,
    /// The registry as it is: `Ok(None)` when there is none yet, `Err` when it is one
    /// this program does not rewrite.
    pub registry: Result<Option<Registry>, String>,
    /// A WezTerm pane is being used and `wezterm` is on `PATH`.
    pub wezterm: bool,
    /// Windows Terminal is being used and `wt` is on `PATH`.
    pub windows_terminal: bool,
    /// The shell gave a file to hand a `cd` back in.
    pub hand_back: bool,
    /// This is Windows, where nothing holds a session.
    pub windows: bool,
}

/// Why an open is not done. Printed as `ws: <text>`; exit 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn refuse<T>(why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(why.into()))
}

/// Which kind of plan one is (for a caller to say, and a test to hold).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Change the calling shell to the project.
    Directory,
    /// Open the project in a new terminal tab.
    Tab,
}

/// What is recorded for every open that is carried out: the name, and the directory as
/// the registry holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    session: String,
    path: String,
    /// The name the session holder is given, when it is not the session name itself
    /// (herdr-core folds a name): no other recorded workspace may fold to the same one.
    held_as: Option<String>,
}

impl Entry {
    /// Whether `registry` (as read at this moment) lets this entry be written: its name
    /// is not another directory's, and no other workspace's name is held under the same
    /// name by the session holder. Asked when the plan is made, and again by the
    /// registry's writer on every read it makes before it replaces the file.
    fn free_in(&self, registry: Option<&Registry>) -> Result<(), String> {
        let Some(registry) = registry else {
            return Ok(());
        };
        match registry.path_of(&self.session) {
            None => {}
            Some(Some(recorded)) if recorded == self.path => {}
            Some(recorded) => return Err(registry::taken(&self.session, recorded, &self.path)),
        }
        if let Some(held_as) = &self.held_as {
            for other in registry.names().filter(|name| *name != self.session) {
                if identity::hc_name(other) == *held_as {
                    return Err(format!(
                        "the workspace {other} is already recorded, and herdr-core would \
                         hold it and {} under one name ({held_as}): one terminal cannot be \
                         two workspaces. Nothing was changed",
                        self.session
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Directory {
    entry: Entry,
    label: String,
    path: PathBuf,
    /// A tab was asked for and there is no terminal to open one in.
    no_tab: bool,
    /// Why the directory is changed and no session opened, as it is said.
    why: &'static str,
    editor: Option<String>,
    /// The shell can be handed the `cd`; otherwise it is printed.
    hand_back: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Tab {
    entry: Entry,
    path: PathBuf,
    argv: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inner {
    Directory(Directory),
    Tab(Tab),
}

/// An open that has been validated. Made only by `validate`; carried out only by
/// `execute::carry_out`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan(Inner);

impl Plan {
    pub fn kind(&self) -> Kind {
        match &self.0 {
            Inner::Directory(_) => Kind::Directory,
            Inner::Tab(_) => Kind::Tab,
        }
    }

    /// The session name it records.
    pub fn session(&self) -> &str {
        match &self.0 {
            Inner::Directory(plan) => &plan.entry.session,
            Inner::Tab(plan) => &plan.entry.session,
        }
    }
}

/// What every kind of open needs first: a name that is established, a directory that is
/// there and can be written down, preferences that can be acted on, a registry that can
/// be rewritten and does not give the name to anyone else.
fn common(facts: &Facts, held_as: Option<String>) -> Result<(Entry, String, Preferences), Refusal> {
    let session = match &facts.session {
        Ok(session) => session.clone(),
        Err(why) => return refuse(why.clone()),
    };
    if let Err(why) = &facts.established {
        return refuse(why.clone());
    }
    let Some(path) = facts.path.to_str() else {
        return refuse(format!(
            "{} is not a Unicode path: it cannot be recorded faithfully",
            facts.path.display()
        ));
    };
    if has_control(path) {
        return refuse(format!(
            "the directory's own name holds a control character ({path:?}): it is not \
             handed to a shell, typed or put on a command line"
        ));
    }
    if !facts.is_directory {
        return refuse(format!("{path} is not a directory"));
    }
    let preferences = match &facts.preferences {
        Ok(preferences) => preferences.clone(),
        Err(why) => return refuse(format!("{why}. Nothing was opened")),
    };
    let entry = Entry {
        session,
        path: path.to_string(),
        held_as,
    };
    let registry = match &facts.registry {
        Ok(registry) => registry.as_ref(),
        Err(why) => return refuse(why.clone()),
    };
    if let Err(why) = entry.free_in(registry) {
        return refuse(why);
    }
    Ok((entry, path.to_string(), preferences))
}

/// The plan for `open` on these facts, or why there is none.
pub fn validate(open: &Open, facts: &Facts) -> Result<Plan, Refusal> {
    if let Some(editor) = &open.editor
        && has_control(editor)
    {
        return refuse("--editor holds a control character");
    }
    if let Some(layout) = &open.layout
        && has_control(layout)
    {
        return refuse("--layout holds a control character");
    }
    if let Some(task) = &open.run {
        if task.is_empty() {
            return refuse("--run names no task");
        }
        if task.starts_with('-') {
            return refuse(format!(
                "--run {task:?}: a task's name does not begin with `-` (mise would read it \
                 as an option)"
            ));
        }
        if has_control(task) {
            return refuse("--run holds a control character");
        }
    }
    // Which holds the workspace: none when the directory or a tab was asked for.
    let mux = if open.cd || open.tab {
        Mux::None
    } else {
        facts.mux
    };
    match mux {
        Mux::None => {
            let (entry, path, mut preferences) = common(facts, None)?;
            if let Some(editor) = &open.editor
                && !editor.is_empty()
            {
                preferences.editor = Some(editor.clone());
            }
            if open.tab && facts.wezterm {
                return Ok(Plan(Inner::Tab(Tab {
                    entry,
                    path: facts.path.clone(),
                    argv: ["wezterm", "cli", "spawn", "--cwd", &path]
                        .map(str::to_string)
                        .to_vec(),
                })));
            }
            if open.tab && facts.windows_terminal {
                return Ok(Plan(Inner::Tab(Tab {
                    entry,
                    path: facts.path.clone(),
                    argv: ["wt", "-w", "0", "new-tab", "-d", &path]
                        .map(str::to_string)
                        .to_vec(),
                })));
            }
            let why = if facts.windows {
                "no kept sessions on Windows"
            } else if open.cd || open.tab {
                "--cd"
            } else {
                "no hc or zellij here"
            };
            Ok(Plan(Inner::Directory(Directory {
                entry,
                label: facts.label.clone(),
                path: facts.path.clone(),
                no_tab: open.tab,
                why,
                editor: preferences.editor,
                hand_back: facts.hand_back,
            })))
        }
        Mux::Hc | Mux::Zellij => {
            refuse("sessions are not opened by this build step (stage 2.4b, steps 4 and 5)")
        }
    }
}
