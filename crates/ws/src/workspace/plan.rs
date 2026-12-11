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
use super::sessions::{self, Live, Mux, Shell};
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
    /// What is live in what holds workspaces (asked only when a session is wanted).
    pub live: Live,
    /// The herdr-core terminal this is run from (`HC_TERMINAL_ID`), when it is one.
    pub inside_hc: Option<String>,
    /// Which shell language herdr-core's new terminals speak, as far as is established.
    pub hc_shell: Shell,
    /// The zellij session this is run from: its name, or `?` inside one whose name is
    /// not known.
    pub inside_zellij: Option<String>,
    /// The zellij layout a new session would use, and its file when it has one.
    pub layout: Layout,
    /// The state directory (a generated layout is written under it).
    pub state_dir: PathBuf,
    /// What the registry records for this session name, when that is other text than
    /// `path` and was found to resolve to this same directory. (The name is made from
    /// the resolved path, so one name with two texts is nearly always one directory
    /// reached two ways: through a link, or as zoxide spelled it.)
    pub also: Vec<String>,
}

/// The zellij layout an open would create a session with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// As named: `--layout`, else the preference, else `dev`.
    pub name: String,
    /// The file it is, when it is one (a `.kdl` path, or `<name>.kdl` among zellij's
    /// layouts), and its text or why that could not be read. Looked for only by an
    /// open that would use zellij; needed only when there are commands to put into it.
    pub file: Option<(PathBuf, Result<String, String>)>,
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
    /// Nothing to do: this terminal is the workspace's.
    Already,
    /// Make a herdr-core shell for the workspace, then attach to it.
    HcCreate,
    /// Attach to the workspace's herdr-core shell, which is running.
    HcAttach,
    /// Make a zellij session for the workspace.
    ZellijCreate,
    /// Attach (or, from inside zellij, switch) to the workspace's running session.
    ZellijAttach,
    /// Attach (or switch) to the workspace's exited session: zellij rebuilds it.
    ZellijResurrect,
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
    /// Other text for this same directory, established when the facts were gathered
    /// (the registry's entry for this name, where it resolves to this directory though
    /// it is spelled another way: recorded through a link, say). Such an entry is this
    /// directory's own.
    also: Vec<String>,
    /// The open rests on the registry already holding this name for this directory (an
    /// attach, a resurrection, "already in it"): the entry must still be there, and
    /// still this directory's, each time the registry is read to be written. A missing
    /// entry is not written back as if it had been there: that would be making the
    /// evidence the attach is allowed by.
    owned: bool,
}

impl Entry {
    /// This entry, for an open that rests on its being in the registry already.
    fn owned(mut self) -> Entry {
        self.owned = true;
        self
    }

    /// Whether `registry` (as read at this moment) lets this entry be written: its name
    /// is not another directory's, and no other workspace's name is held under the same
    /// name by the session holder. Asked when the plan is made, and again by the
    /// registry's writer on every read it makes before it replaces the file.
    fn free_in(&self, registry: Option<&Registry>) -> Result<(), String> {
        if self.owned {
            let recorded = registry.and_then(|registry| registry.path_of(&self.session));
            let still = matches!(
                recorded,
                Some(Some(recorded))
                    if recorded == self.path || self.also.iter().any(|known| known == recorded)
            );
            if !still {
                let now = match recorded {
                    None => "it is no longer there".to_string(),
                    Some(None) => "it now has no directory".to_string(),
                    Some(Some(other)) => format!("it is now {other}'s"),
                };
                return Err(format!(
                    "the registry's entry that says {} is this directory's ({}) changed \
                     while this was being opened: {now}. Nothing was changed or attached \
                     to; run ws open again",
                    self.session, self.path
                ));
            }
        }
        let Some(registry) = registry else {
            return Ok(());
        };
        match registry.path_of(&self.session) {
            None => {}
            Some(Some(recorded)) if recorded == self.path => {}
            Some(Some(recorded)) if self.also.iter().any(|known| known == recorded) => {}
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
    /// A task `--run` named: nothing here starts it, and that is said.
    unrun: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Tab {
    entry: Entry,
    path: PathBuf,
    argv: Vec<String>,
    /// A task `--run` named: nothing here starts it, and that is said.
    unrun: Option<String>,
}

/// This terminal is the workspace's own: it is recorded as opened, and said.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Already {
    entry: Entry,
    line: String,
    /// A task `--run` named: nothing here starts it, and that is said.
    unrun: Option<String>,
}

/// A herdr-core shell to make. Only this kind can hold lines to type, and each is typed
/// into the terminal `hc run` says it made, by that terminal's address.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HcCreate {
    entry: Entry,
    name: String,
    path: PathBuf,
    /// What is said first (a note that startup panes are zellij's).
    notes: Vec<String>,
    /// The lines typed into the new shell, in order: POSIX syntax, for a POSIX shell.
    typed: Vec<String>,
    /// The shell herdr-core's configuration says a new terminal runs, when there are
    /// lines to type: what `hc run` says it started must be that.
    shell: Option<String>,
}

/// A herdr-core shell to attach to. It has no field for a line or a command: nothing is
/// typed into, or started in, a shell that was already there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HcAttach {
    entry: Entry,
    name: String,
    /// The address the terminal had when the plan was made: looked for again before the
    /// attach.
    address: String,
    path: PathBuf,
    notes: Vec<String>,
}

/// A zellij session to make. Only this kind (and `HcCreate`) holds anything that is
/// started: the layout it is created with, which carries the startup commands.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ZellijCreate {
    entry: Entry,
    path: PathBuf,
    /// The layout as named, for what is said.
    layout: String,
    /// The layout zellij is given: its name, or the file generated for this session.
    layout_arg: String,
    /// The generated layout to write first: where, and its text.
    generated: Option<(PathBuf, String)>,
    /// What each pane starts, to be said.
    starts: Vec<(String, Vec<String>)>,
    /// `EDITOR`/`VISUAL` for the session.
    editor: Option<String>,
    /// Created from inside zellij: in the background, then switched to.
    inside: bool,
}

/// A zellij session to attach to: running. Nothing is started in it: there is no field
/// here for a command, a layout or a task.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ZellijAttach {
    entry: Entry,
    path: PathBuf,
    notes: Vec<String>,
    editor: Option<String>,
    inside: bool,
}

/// A zellij session to resurrect: exited. zellij rebuilds it from its own last save;
/// this program starts nothing in it and has no field here to start anything with.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ZellijResurrect {
    entry: Entry,
    path: PathBuf,
    notes: Vec<String>,
    editor: Option<String>,
    inside: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inner {
    Directory(Directory),
    Tab(Tab),
    Already(Already),
    HcCreate(HcCreate),
    HcAttach(HcAttach),
    ZellijCreate(ZellijCreate),
    ZellijAttach(ZellijAttach),
    ZellijResurrect(ZellijResurrect),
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
            Inner::Already(_) => Kind::Already,
            Inner::HcCreate(_) => Kind::HcCreate,
            Inner::HcAttach(_) => Kind::HcAttach,
            Inner::ZellijCreate(_) => Kind::ZellijCreate,
            Inner::ZellijAttach(_) => Kind::ZellijAttach,
            Inner::ZellijResurrect(_) => Kind::ZellijResurrect,
        }
    }

    /// What a new session would start, pane by pane (none for every kind that does not
    /// create one: there is nowhere in those to hold any).
    pub fn starts(&self) -> &[(String, Vec<String>)] {
        match &self.0 {
            Inner::ZellijCreate(plan) => &plan.starts,
            _ => &[],
        }
    }

    /// The lines a new shell would be typed, in order (none for every kind that does
    /// not create one: there is nowhere in those to hold any).
    pub fn typed(&self) -> &[String] {
        match &self.0 {
            Inner::HcCreate(plan) => &plan.typed,
            _ => &[],
        }
    }

    /// The session name it records.
    pub fn session(&self) -> &str {
        match &self.0 {
            Inner::Directory(plan) => &plan.entry.session,
            Inner::Tab(plan) => &plan.entry.session,
            Inner::Already(plan) => &plan.entry.session,
            Inner::HcCreate(plan) => &plan.entry.session,
            Inner::HcAttach(plan) => &plan.entry.session,
            Inner::ZellijCreate(plan) => &plan.entry.session,
            Inner::ZellijAttach(plan) => &plan.entry.session,
            Inner::ZellijResurrect(plan) => &plan.entry.session,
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
        also: facts.also.clone(),
        owned: false,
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
                    unrun: open.run.clone(),
                })));
            }
            if open.tab && facts.windows_terminal {
                return Ok(Plan(Inner::Tab(Tab {
                    entry,
                    path: facts.path.clone(),
                    argv: ["wt", "-w", "0", "new-tab", "-d", &path]
                        .map(str::to_string)
                        .to_vec(),
                    unrun: open.run.clone(),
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
                unrun: open.run.clone(),
            })))
        }
        Mux::Hc => herdr_core(open, facts),
        Mux::Zellij => zellij(open, facts),
    }
}

fn zellij(open: &Open, facts: &Facts) -> Result<Plan, Refusal> {
    let (entry, path, mut preferences) = common(facts, None)?;
    if let Some(editor) = &open.editor
        && !editor.is_empty()
    {
        preferences.editor = Some(editor.clone());
    }
    let name = entry.session.clone();
    let live = match &facts.live {
        Live::Known(live) => live,
        Live::Unknown(why) => {
            return refuse(format!("{why}. Nothing was created or attached to"));
        }
    };
    let inside = facts.inside_zellij.as_deref();
    let state = live.get(&name).map(|session| session.state);
    if state == Some("current") || inside == Some(name.as_str()) {
        if !recorded_as_ours(facts, &entry) {
            return Err(not_ours("this zellij session,", &name, &path, None));
        }
        return Ok(Plan(Inner::Already(Already {
            entry: entry.owned(),
            line: format!("already in {name} ({path})"),
            unrun: open.run.clone(),
        })));
    }
    let inside = inside.is_some();
    if let Some(state) = state {
        if !recorded_as_ours(facts, &entry) {
            return Err(not_ours(
                "a zellij session",
                &name,
                &path,
                Some(&format!("zellij attach {name}")),
            ));
        }
        let mut notes = vec![if state == "exited" {
            format!(
                "resurrecting {name}: zellij rebuilds its tabs and panes from its last save in \
                 {path}; commands in panes wait for Enter, other processes don't come back"
            )
        } else {
            format!(
                "attaching to {name}: the running session, panes and processes as you left them"
            )
        }];
        if open.run.is_some() || preferences.has_startup {
            notes.push("  (startup commands run only when a session is created)".to_string());
        }
        let editor = preferences.editor;
        let path = facts.path.clone();
        let entry = entry.owned();
        return Ok(Plan(if state == "exited" {
            Inner::ZellijResurrect(ZellijResurrect {
                entry,
                path,
                notes,
                editor,
                inside,
            })
        } else {
            Inner::ZellijAttach(ZellijAttach {
                entry,
                path,
                notes,
                editor,
                inside,
            })
        }));
    }
    // A session to make. What it starts: the person's own startup table, and `--run`
    // as the `run` pane's command (in place of a startup command for that pane).
    let mut starts = preferences.startup.clone();
    if let Some(task) = &open.run {
        let command = ["mise", "run", task].map(str::to_string).to_vec();
        match starts.iter_mut().find(|(pane, _)| pane == "run") {
            Some((_, argv)) => *argv = command,
            None => starts.push(("run".to_string(), command)),
        }
    }
    let layout = facts.layout.name.clone();
    let (layout_arg, generated) = if starts.is_empty() {
        (layout.clone(), None)
    } else {
        let Some((file, text)) = &facts.layout.file else {
            return refuse(format!(
                "startup commands need the layout as a file; no {layout}.kdl in \
                 ~/.config/zellij/layouts"
            ));
        };
        let text = match text {
            Ok(text) => text,
            Err(why) => return refuse(format!("{}: {why}", file.display())),
        };
        let made = match super::layout::inject(text, &path, &starts, preferences.suspended) {
            Ok(made) => made,
            Err(why) => return refuse(format!("{}: {why}", file.display())),
        };
        let target = facts
            .state_dir
            .join("workspaces")
            .join(format!("{name}.kdl"));
        let Some(target_text) = target.to_str() else {
            return refuse("the state directory is not a Unicode path");
        };
        (target_text.to_string(), Some((target, made)))
    };
    Ok(Plan(Inner::ZellijCreate(ZellijCreate {
        entry,
        path: facts.path.clone(),
        layout,
        layout_arg,
        generated,
        starts,
        editor: preferences.editor,
        inside,
    })))
}

/// Whether the registry says the workspace `entry` is this directory's already: the only
/// record this program has that a live session of that name is this project's.
fn recorded_as_ours(facts: &Facts, entry: &Entry) -> bool {
    matches!(
        &facts.registry,
        Ok(Some(registry)) if registry
            .path_of(&entry.session)
            .flatten()
            .is_some_and(|recorded| recorded == entry.path || entry.also.iter().any(|known| known == recorded))
    )
}

/// A live session of this workspace's name that nothing records as this project's is
/// not adopted and not attached to (decision H10). `attach` is how the person attaches to
/// it themselves, or `None` when this terminal is that session.
///
/// What "records" means: the registry has this name for this directory. Every form of
/// `open` writes that, `--cd` and `--tab` included (the registry has no field for "a
/// session was made", and no new schema is introduced), so an entry says "this directory
/// was opened under this name here", which is necessary for an attach and is not proof
/// of who made the session. That is why this refusal does not offer `--cd` as a way on.
fn not_ours(holder: &str, name: &str, path: &str, attach: Option<&str>) -> Refusal {
    let way = match attach {
        Some(attach) => format!(
            "It is not attached to on a guess. If it is yours, attach to it yourself \
             ({attach}); if it is not, end it and run ws open again"
        ),
        None => "You are in it; nothing was recorded or changed".to_string(),
    };
    Refusal(format!(
        "{holder} named {name} is live, and nothing records that it is this project's \
         ({path}): this program did not make it, or the registry no longer says so. {way}"
    ))
}

fn herdr_core(open: &Open, facts: &Facts) -> Result<Plan, Refusal> {
    use crate::core::process::posix_join;
    let name = match &facts.session {
        Ok(session) => identity::hc_name(session),
        Err(why) => return refuse(why.clone()),
    };
    let (entry, path, mut preferences) = common(facts, Some(name.clone()))?;
    if let Some(editor) = &open.editor
        && !editor.is_empty()
    {
        preferences.editor = Some(editor.clone());
    }
    let live = match &facts.live {
        Live::Known(live) => live,
        Live::Unknown(why) => {
            return refuse(format!("{why}. Nothing was created or attached to"));
        }
    };
    let mut notes = Vec::new();
    if preferences.has_startup {
        notes.push("  (startup panes are zellij's: not started in a herdr-core shell)".to_string());
    }
    match live.get(&name) {
        Some(session) if session.state == "current" => {
            if !recorded_as_ours(facts, &entry) {
                return Err(not_ours("this herdr-core terminal,", &name, &path, None));
            }
            Ok(Plan(Inner::Already(Already {
                entry: entry.owned(),
                line: format!("already in {name} ({path})"),
                unrun: open.run.clone(),
            })))
        }
        // A live terminal of the name that nothing records as this project's: said as
        // that, first, so that the advice below (`--cd`, which records an entry) is
        // never given where it would make that terminal this project's.
        Some(_) if facts.inside_hc.is_some() && !recorded_as_ours(facts, &entry) => Err(not_ours(
            "a herdr-core terminal",
            &name,
            &path,
            Some(&format!("hc attach {name}")),
        )),
        _ if facts.inside_hc.is_some() => {
            let inside = facts.inside_hc.as_deref().unwrap_or_default();
            refuse(format!(
                "this is herdr-core terminal {inside}: detach (ctrl+\\), then run ws open \
                 again (or ws open --cd to change directory here)"
            ))
        }
        Some(session) => {
            if !recorded_as_ours(facts, &entry) {
                return Err(not_ours(
                    "a herdr-core terminal",
                    &name,
                    &path,
                    Some(&format!("hc attach {name}")),
                ));
            }
            // Attached to by its address, so the address must be one: this core's own
            // form, and not also the name of another live terminal (`hc attach t7`
            // would then have two readings, and which herdr-core takes is not
            // documented).
            if !sessions::local_address(&session.address) {
                return refuse(format!(
                    "the herdr-core terminal {name} is at {}, which is not a terminal's \
                     address on this core as herdr-core gives the form (t7): it is not \
                     attached to. If it is yours, attach to it yourself (hc attach {name})",
                    session.address
                ));
            }
            if name != session.address && live.contains_key(&session.address) {
                return refuse(format!(
                    "the herdr-core terminal {name} is at {0}, and another live terminal is \
                     named {0}: `hc attach {0}` could mean either, so nothing was attached \
                     to. Attach to it yourself (hc attach {name})",
                    session.address
                ));
            }
            notes.push(format!(
                "attaching to {name}: the running shell, as you left it"
            ));
            if open.run.is_some() {
                notes.push("  (--run types its task only when a workspace is created)".to_string());
            }
            Ok(Plan(Inner::HcAttach(HcAttach {
                entry: entry.owned(),
                name,
                address: session.address.clone(),
                path: facts.path.clone(),
                notes,
            })))
        }
        None => {
            let mut typed = Vec::new();
            let mut shell = None;
            if let Some(editor) = &preferences.editor {
                typed.push(posix_join(&[
                    "export".to_string(),
                    format!("EDITOR={editor}"),
                    format!("VISUAL={editor}"),
                ]));
            }
            if let Some(task) = &open.run {
                typed.push(posix_join(&["mise", "run", task]));
            }
            if !typed.is_empty() {
                let what = match (&preferences.editor, &open.run) {
                    (Some(_), Some(_)) => "the editor and the task would have to be typed",
                    (Some(_), None) => "the editor would have to be typed",
                    _ => "the task would have to be typed",
                };
                let how = "Say which shell new terminals run with `shell = [\"zsh\"]` (or \
                           bash, sh, dash, ksh) in herdr-core's config.toml, or open without \
                           --run and with no editor preference. Nothing was recorded or created";
                match &facts.hc_shell {
                    Shell::Posix(name) => shell = Some(name.clone()),
                    Shell::Other(shell) => {
                        return refuse(format!(
                            "{what} into the new herdr-core shell, and herdr-core starts \
                             {shell}, whose syntax this program does not write. {how}"
                        ));
                    }
                    Shell::Unknown(why) => {
                        return refuse(format!(
                            "{what} into the new herdr-core shell, and which shell that is \
                             is not established ({why}). {how}"
                        ));
                    }
                }
            }
            Ok(Plan(Inner::HcCreate(HcCreate {
                entry,
                name,
                path: facts.path.clone(),
                notes,
                typed,
                shell,
            })))
        }
    }
}
