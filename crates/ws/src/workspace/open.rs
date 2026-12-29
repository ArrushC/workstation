//! `ws open`: all of it (stage 2.4b). The command line is read (`args`), a project is
//! chosen (`select`), everything about opening it is gathered, read-only (`gather`), the
//! whole open is decided (`plan::validate`) and only then carried out
//! (`plan::execute`). The forms that only read (`--list`, `--names`, `--preview
//! <project>`) are answered here.
//!
//! What the read-only forms print, in what order and with what exit status is the
//! Python's (`workspace.main`, `preview`), and so is what an open says and starts,
//! wherever the owner did not decide otherwise (the evidence lists every difference).
//!
//! The read-only forms write and start nothing a person did not ask to see: zoxide,
//! herdr-core or zellij, and mise are asked what they have (`zoxide query --list
//! --score`, `hc ls --json` or `zellij list-sessions`, `mise tasks ls --local --json` in
//! the project), and the registry and `projects.toml` are read. A startup command and a
//! task are shown, never run.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::Value;

use super::args::Form;
use super::discover::{self, Project};
use super::sessions::{self, Mux};
use super::{identity, shlex};
use crate::core::{process, term};
use crate::palette::catalog::{python_path, python_text, run_within, tasks_limit, truthy};

/// The zellij layout a workspace gets when none is named.
const DEFAULT_LAYOUT: &str = "dev";

/// One of the read-only forms, answered. Exit 0, as the Python's; a reader that has gone
/// away is not a failure.
pub fn read_only(form: &Form) -> ExitCode {
    let out = match form {
        Form::Preview(project) => preview(project),
        Form::Names => listing(true),
        Form::List => listing(false),
        // Not read-only: never reached (`run` sends only the three above here).
        Form::Prefs | Form::Open => return ExitCode::from(70),
    };
    let out = match out {
        Ok(out) => out,
        Err(why) => {
            term::fail(&why);
            return ExitCode::FAILURE;
        }
    };
    let mut stdout = std::io::stdout().lock();
    match stdout.write_all(&out).and_then(|()| stdout.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            term::fail(&format!("could not write: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// A project with its session name.
pub struct Named {
    pub project: Project,
    pub session: String,
}

pub fn named(projects: Vec<Project>) -> Result<Vec<Named>, String> {
    projects
        .into_iter()
        .map(|project| {
            let session = identity::of(&project)?;
            Ok(Named { project, session })
        })
        .collect()
}

/// When each session was last opened, as the registry has it: the text of `opened`, empty
/// when an entry has none or it is not text.
pub fn opened() -> BTreeMap<String, String> {
    discover::registry()
        .into_iter()
        .map(|(session, entry)| {
            let when = entry
                .get("opened")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            (session, when)
        })
        .collect()
}

/// A time with every digit turned round (0 for 9, 1 for 8…), so that sorting text upwards
/// puts the newest first.
fn newest_first(when: &str) -> String {
    when.chars()
        .map(|c| match c.to_digit(10) {
            Some(digit) if c.is_ascii_digit() => char::from(b'9' - digit as u8),
            _ => c,
        })
        .collect()
}

/// The projects as `ws open` orders them: the live ones first (running or current, then
/// exited), then by when each was last opened (newest first, the never-opened last), then
/// by zoxide's score (highest first), then by label. What all of that leaves equal stays
/// in the order it was found.
pub fn ordered(
    mut projects: Vec<Named>,
    live: &BTreeMap<String, &'static str>,
    opened: &BTreeMap<String, String>,
) -> Vec<Named> {
    let rank = |named: &Named| {
        let state = match sessions::state_of(live, &named.session) {
            "running" | "current" => 0,
            "exited" => 1,
            _ => 2,
        };
        let when = match opened.get(&named.session) {
            Some(when) => newest_first(when),
            None => "~".to_string(),
        };
        (state, when)
    };
    // A stable sort, as the Python's is.
    projects.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            // Python orders `-score`: the greater score first; scores that do not order
            // (a NaN) leave the two as they were.
            .then(
                b.project
                    .score
                    .partial_cmp(&a.project.score)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then_with(|| {
                a.project
                    .label()
                    .to_string_lossy()
                    .cmp(&b.project.label().to_string_lossy())
            })
    });
    projects
}

/// `--list` (a line a workspace: what would happen, its session, where it is) or
/// `--names` (its label).
fn listing(names: bool) -> Result<Vec<u8>, String> {
    if let Some(why) = super::registry::incomplete() {
        term::warn(&why);
    }
    let prefs = discover::load_prefs();
    let projects = named(discover::discover(&prefs))?;
    let live = sessions::sessions();
    let mut out = Vec::new();
    for named in ordered(projects, &live, &opened()) {
        if names {
            // A label as the filesystem has it, bytes that are not UTF-8 included.
            out.extend_from_slice(named.project.label().as_encoded_bytes());
            out.push(b'\n');
        } else {
            let state = sessions::state_words(sessions::state_of(&live, &named.session));
            // (The path as the filesystem has it, as the label is in `--names`.)
            out.extend_from_slice(format!("{state:<30} {:<32} ", named.session).as_bytes());
            out.extend_from_slice(&discover::tilde_bytes(&named.project.path));
            out.push(b'\n');
        }
    }
    Ok(out)
}

/// A TOML value as Python's `str()` writes what it reads it as, for display.
fn python_str(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Boolean(true) => "True".to_string(),
        toml::Value::Boolean(false) => "False".to_string(),
        toml::Value::Integer(number) => number.to_string(),
        other => other.to_string(),
    }
}

/// Python's truth of a TOML value: false for false, zero and anything empty.
fn toml_truthy(value: Option<&toml::Value>) -> bool {
    match value {
        None => false,
        Some(toml::Value::String(text)) => !text.is_empty(),
        Some(toml::Value::Boolean(flag)) => *flag,
        Some(toml::Value::Integer(number)) => *number != 0,
        Some(toml::Value::Float(number)) => *number != 0.0,
        Some(toml::Value::Array(items)) => !items.is_empty(),
        Some(toml::Value::Table(table)) => !table.is_empty(),
        Some(toml::Value::Datetime(_)) => true,
    }
}

/// `path` resolved as far as it exists, from the current directory when it is relative.
fn real(path: &Path) -> PathBuf {
    if path.is_absolute() {
        discover::resolve_loosely(path)
    } else {
        match std::env::current_dir() {
            Ok(here) => discover::resolve_loosely(&here.join(path)),
            Err(_) => path.to_path_buf(),
        }
    }
}

/// A project's preferences: the defaults (`editor`, `layout`) with every
/// `[project."<path>"]` table that names this path laid over them, in the file's order.
pub fn project_prefs(prefs: &toml::Table, path: &Path) -> toml::Table {
    let mut out = toml::Table::new();
    for key in ["editor", "layout"] {
        if let Some(value) = prefs.get(key) {
            out.insert(key.to_string(), value.clone());
        }
    }
    if let Some(toml::Value::Table(projects)) = prefs.get("project") {
        let here = real(path);
        for (key, value) in projects {
            if let toml::Value::Table(table) = value
                && real(&discover::expand(key)) == here
            {
                for (name, value) in table {
                    out.insert(name.clone(), value.clone());
                }
            }
        }
    }
    out
}

/// The startup commands a project's preferences name, pane by pane in the file's order,
/// each as the words it would be started with; or the Python's word for a command line
/// that cannot be split. Shown only: this never starts one.
pub fn startup_commands(prefs: &toml::Table) -> Vec<(String, Result<Vec<String>, &'static str>)> {
    let Some(toml::Value::Table(startup)) = prefs.get("startup") else {
        return Vec::new();
    };
    let mut commands = Vec::new();
    for (pane, command) in startup {
        match command {
            toml::Value::String(text)
                if !text
                    .trim_matches(crate::palette::wrap::is_python_space)
                    .is_empty() =>
            {
                commands.push((pane.clone(), shlex::split(text)));
            }
            toml::Value::Array(words) if !words.is_empty() => {
                commands.push((pane.clone(), Ok(words.iter().map(python_str).collect())));
            }
            _ => {}
        }
    }
    commands
}

/// A project's own mise tasks (`mise tasks ls --local --json`, run in the project): name
/// and description of each that is not global and not hidden; or, when mise fails, the
/// line of what it said that mentions trust. mise decides what it trusts; nothing is run.
pub fn project_tasks(path: &Path) -> (Vec<(String, String)>, String) {
    let mut command = Command::new("mise");
    command
        .args(["tasks", "ls", "--local", "--json"])
        .current_dir(path)
        .env("NO_COLOR", "1");
    let ran = run_within(command, "mise", tasks_limit());
    if ran.code != 0 {
        let trust = crate::palette::catalog::splitlines(&ran.err)
            .into_iter()
            .find(|line| line.to_lowercase().contains("trust"))
            .unwrap_or_default()
            .to_string();
        return (Vec::new(), trust);
    }
    let Ok(Value::Array(tasks)) = serde_json::from_str::<Value>(&ran.out) else {
        return (Vec::new(), String::new());
    };
    let tasks = tasks
        .iter()
        .filter_map(Value::as_object)
        .filter(|task| !truthy(task.get("global")) && !truthy(task.get("hide")))
        .map(|task| {
            let name = task.get("name").map_or("None".to_string(), python_text);
            let description = match task.get("description") {
                value if truthy(value) => value.map(python_text).unwrap_or_default(),
                _ => String::new(),
            };
            (name, description)
        })
        .collect();
    (tasks, String::new())
}

/// `--preview <project>`: what a picker shows beside a project. The project is the
/// worktree the path is in, or the path itself, as given, when it is in none.
pub fn preview(given: &str) -> Result<Vec<u8>, String> {
    // A path as Python's `Path` holds it: `.` for nothing, no `./` and no doubled `/`.
    let given = PathBuf::from(python_path(given));
    let project = match discover::toplevel_of_any(&given) {
        Some(top) => discover::describe(top),
        None => discover::describe(given),
    };
    let session = identity::of(&project)?;
    let prefs = project_prefs(&discover::load_prefs(), &project.path);
    let mux = sessions::mux(None);
    let state = sessions::state_of(&sessions::sessions(), &session);
    let shown = if mux == Mux::Hc {
        identity::hc_name(&session)
    } else {
        session.clone()
    };
    let mut lines = vec![
        term::paint(
            &project.path.to_string_lossy(),
            "1",
            term::color_on_stdout(),
        ),
        format!("session: {shown} ({})", sessions::state_words(state)),
    ];
    if !project.branch.is_empty() {
        let mut line = format!("branch:  {}", project.branch);
        if project.linked()
            && let Some(main) = &project.main
        {
            line.push_str(&format!("  (worktree of {})", discover::tilde(main)));
        }
        lines.push(line);
    }
    let held = match mux {
        Mux::Hc => "a herdr-core shell".to_string(),
        Mux::Zellij => format!(
            "layout {}",
            prefs
                .get("layout")
                .map_or(DEFAULT_LAYOUT.to_string(), python_str)
        ),
        Mux::None => "none (cd only)".to_string(),
    };
    let editor = match prefs.get("editor") {
        value if toml_truthy(value) => value.map(python_str).unwrap_or_default(),
        _ => std::env::var_os("EDITOR")
            .filter(|editor| !editor.is_empty())
            .map_or("default".to_string(), |editor| {
                editor.to_string_lossy().into_owned()
            }),
    };
    lines.push(format!("held by: {held}   editor: {editor}"));
    if mux == Mux::Zellij {
        let commands = startup_commands(&prefs);
        if !commands.is_empty() {
            lines.push("startup (from your projects.toml, on create only):".to_string());
            for (pane, words) in commands {
                lines.push(match words {
                    Ok(words) => format!("  {pane}: {}", process::shell_join(&words)),
                    Err(why) => format!("  {pane}: (not a command line: {why})"),
                });
            }
        }
    }
    let (tasks, trust) = project_tasks(&project.path);
    if !tasks.is_empty() {
        lines.push(String::new());
        lines.push(
            "mise tasks (run one with ws open --run <task>, or from the palette):".to_string(),
        );
        for (name, description) in tasks.iter().take(20) {
            lines.push(format!("  {name:<16} {description}"));
        }
    } else if !trust.is_empty() {
        lines.push(format!("mise tasks: {trust}"));
    }
    Ok((lines.join("\n") + "\n").into_bytes())
}

/// The project a word names, or the ones it could mean (none: it names nothing).
pub enum Resolved {
    One(Project),
    Among(Vec<Project>),
}

/// One project for `word`, as `ws open <word>` takes it: a path that is a directory (with
/// a separator in it, `.`, `..` or `~`); else the one project whose label, directory name
/// or session it is, whatever the case; else the one whose label or path contains it; else
/// a directory of that name; else what zoxide makes of it. More than one at a step is the
/// candidates to pick from. Read-only: zoxide is only asked.
pub fn resolve(word: &str, projects: &[Named]) -> Resolved {
    resolve_with(word, projects, &discover::expand, &|word| {
        let zoxide = process::which("zoxide")?;
        let mut command = Command::new(zoxide);
        command.args(["query", "--"]).arg(word);
        let ran = run_within(command, "zoxide", std::time::Duration::from_secs(5));
        (ran.code == 0).then_some(ran.out)
    })
}

/// `resolve`, with what it asks of this host given to it: how `~` is expanded, and what
/// `zoxide query -- <word>` prints when it succeeds.
pub fn resolve_with(
    word: &str,
    projects: &[Named],
    expand: &dyn Fn(&str) -> PathBuf,
    zoxide: &dyn Fn(&str) -> Option<String>,
) -> Resolved {
    let as_path = if word.starts_with('~') {
        expand(word)
    } else {
        PathBuf::from(word)
    };
    let rooted = |dir: &Path| {
        let real = real(dir);
        Resolved::One(discover::describe(
            discover::project_root(&real).unwrap_or(real),
        ))
    };
    let looks_like_a_path =
        word.contains(['/', '\\']) || word == "." || word == ".." || word.starts_with('~');
    if looks_like_a_path && as_path.is_dir() {
        return rooted(&as_path);
    }
    let low = word.to_lowercase();
    let lower = |text: &std::ffi::OsStr| text.to_string_lossy().to_lowercase();
    let pick = |matching: Vec<&Named>| -> Option<Resolved> {
        match matching.as_slice() {
            [] => None,
            [one] => Some(Resolved::One(one.project.clone())),
            many => Some(Resolved::Among(
                many.iter().map(|named| named.project.clone()).collect(),
            )),
        }
    };
    let exact = projects
        .iter()
        .filter(|named| {
            low == lower(&named.project.label())
                || low == lower(named.project.path.file_name().unwrap_or_default())
                || low == named.session.to_lowercase()
        })
        .collect();
    if let Some(found) = pick(exact) {
        return found;
    }
    let partial = projects
        .iter()
        .filter(|named| {
            lower(&named.project.label()).contains(&low)
                || lower(named.project.path.as_os_str()).contains(&low)
        })
        .collect();
    if let Some(found) = pick(partial) {
        return found;
    }
    if as_path.is_dir() {
        return rooted(&as_path);
    }
    if let Some(out) = zoxide(word) {
        let hit = out.trim_matches(crate::palette::wrap::is_python_space);
        if !hit.is_empty() && Path::new(hit).is_dir() {
            let hit = PathBuf::from(hit);
            return Resolved::One(discover::describe(
                discover::project_root(&hit).unwrap_or(hit),
            ));
        }
    }
    Resolved::Among(Vec::new())
}

/// Every project found here, each with its session name, for `resolve` and the listing.
pub fn projects() -> Result<Vec<Named>, String> {
    named(discover::discover(&discover::load_prefs()))
}

// --- the whole command (stage 2.4b) -------------------------------------------------------

/// The zellij layout a new session would be created with: `--layout`, else the
/// preference, else `dev`; and, when it is wanted as a file, the file and its text. As
/// the Python finds it: a name ending `.kdl` is a path (`~` expanded); any other is
/// `<name>.kdl` among zellij's layouts (`$ZELLIJ_CONFIG_DIR`, else `~/.config/zellij`).
fn zellij_layout(
    open: &super::args::Open,
    preferences: &Result<super::prefs::Preferences, String>,
    read: bool,
) -> super::plan::Layout {
    let name = open
        .layout
        .clone()
        .filter(|layout| !layout.is_empty())
        .or_else(|| preferences.as_ref().ok().and_then(|p| p.layout.clone()))
        .unwrap_or_else(|| DEFAULT_LAYOUT.to_string());
    let file = if !read {
        None
    } else if name.ends_with(".kdl") {
        Some(if name.starts_with('~') {
            discover::expand(&name)
        } else {
            PathBuf::from(&name)
        })
    } else {
        let base = match std::env::var_os("ZELLIJ_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
            Some(dir) => Some(PathBuf::from(dir)),
            None => crate::core::paths::home()
                .ok()
                .map(|home| home.join(".config").join("zellij")),
        };
        base.map(|base| base.join("layouts").join(format!("{name}.kdl")))
    };
    let file = file.filter(|file| file.is_file()).map(|file| {
        let text = std::fs::read(&file)
            .map_err(|error| format!("it could not be read: {error}"))
            .and_then(|bytes| String::from_utf8(bytes).map_err(|_| "it is not UTF-8".to_string()));
        (file, text)
    });
    super::plan::Layout { name, file }
}

/// Everything about one open that deciding needs, gathered here and nowhere else: every
/// line is a read. Nothing is written, started (but for the questions a tool is asked)
/// or handed back.
pub fn gather(
    project: &Project,
    asked: Option<OsString>,
    prefs: &toml::Table,
    open: &super::args::Open,
) -> super::plan::Facts {
    let with_sessions = !(open.cd || open.tab);
    use super::{prefs as preferences, registry};
    let session = identity::of(project);
    let resolved = real(&project.path);
    let recorded = registry::file().and_then(|file| registry::load(&file));
    // The registry's own text for this name, where it is not this path's and is found to
    // be this same directory (read-only: two paths are resolved and compared).
    let also: Vec<String> = match (&recorded, &session) {
        (Ok(Some(registry)), Ok(session)) => registry
            .path_of(session)
            .flatten()
            .filter(|text| Some(*text) != project.path.to_str())
            .filter(|text| {
                let other = Path::new(text);
                other.is_dir() && real(other) == resolved
            })
            .map(|text| vec![text.to_string()])
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let mux = sessions::mux(Some(prefs));
    let typed = preferences::typed(&project_prefs(prefs, &project.path));
    let on_path = |tool: &str| process::which(tool).is_some();
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    super::plan::Facts {
        label: project.label().to_string_lossy().into_owned(),
        path: project.path.clone(),
        // The boundary is drawn on the path as it is held and on what it resolves to
        // (a path zoxide gave may be a link to somewhere the boundary leaves out).
        established: identity::established_for_open(asked.as_deref(), &project.path, &resolved),
        asked,
        session,
        is_directory: project.path.is_dir(),
        mux,
        also,
        registry: recorded,
        wezterm: set("WEZTERM_PANE") && on_path("wezterm"),
        windows_terminal: set("WT_SESSION") && on_path("wt"),
        hand_back: crate::core::handback::there(),
        windows: cfg!(windows),
        // Asked only for an open that would use what holds sessions: `--cd` and `--tab`
        // ask nothing of it.
        live: if with_sessions {
            sessions::query(mux)
        } else {
            sessions::Live::Known(BTreeMap::new())
        },
        inside_hc: std::env::var("HC_TERMINAL_ID")
            .ok()
            .filter(|terminal| !terminal.is_empty()),
        hc_shell: if with_sessions && mux == Mux::Hc {
            sessions::herdr_core_shell_here()
        } else {
            sessions::Shell::Unknown("not asked".to_string())
        },
        inside_zellij: match std::env::var("ZELLIJ_SESSION_NAME") {
            Ok(name) if !name.is_empty() => Some(name),
            _ => set("ZELLIJ").then(|| "?".to_string()),
        },
        layout: zellij_layout(open, &typed, with_sessions && mux == Mux::Zellij),
        state_dir: crate::core::paths::state_dir().unwrap_or_default(),
        preferences: typed,
    }
}

/// `ws open --prefs`: make `projects.toml` from the template when there is none (never
/// over one that is there), then open it in the editor.
fn edit_preferences() -> ExitCode {
    let file = match super::prefs::file() {
        Ok(file) => file,
        Err(why) => {
            term::fail(&why);
            return ExitCode::FAILURE;
        }
    };
    if let Some(parent) = file.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        term::fail(&format!("could not make {}: {error}", parent.display()));
        return ExitCode::FAILURE;
    }
    // Made only when it is not there: the create fails on a file that exists, so a file
    // another program made in the meantime is never written over.
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
    {
        Ok(mut new) => {
            if let Err(error) = new.write_all(super::prefs::TEMPLATE.as_bytes()) {
                term::fail(&format!("could not write {}: {error}", file.display()));
                return ExitCode::FAILURE;
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => {
            term::fail(&format!("could not make {}: {error}", file.display()));
            return ExitCode::FAILURE;
        }
    }
    match crate::ui::edit(&[file], None) {
        Some(status) => process::exit_code(status),
        None => ExitCode::from(process::NOT_FOUND),
    }
}

/// An exit status of any width, left with as it is.
fn leave(code: i32) -> ExitCode {
    match u8::try_from(code) {
        Ok(code) => ExitCode::from(code),
        Err(_) => std::process::exit(code),
    }
}

/// What the command line asks, before anything about this host is looked at: the help
/// and a usage error are answered whatever the checkout pins, and before any workspace
/// operation.
pub enum Asked {
    /// Answered already (the help, a usage error): this exit status.
    Answered(ExitCode),
    /// To be done, under the pin.
    Open(super::args::Open),
}

pub fn asked(words: &[OsString]) -> Asked {
    use super::args::{self, Parsed};
    match args::parse(words) {
        Parsed::Help => Asked::Answered(crate::palette::catalog::write_out(args::HELP)),
        Parsed::Error(message) => {
            eprint!("{}", args::usage_error(&message));
            Asked::Answered(ExitCode::from(2))
        }
        Parsed::Open(open) => Asked::Open(open),
    }
}

/// `ws open`, whole: what was asked, in the Python's order of precedence (the
/// preferences, a preview, the names, the list, opening).
pub fn run(open: &super::args::Open) -> ExitCode {
    run_with(open, None)
}

/// `run`, with `projects.toml` already read when it was (`ws resume` reads it once an
/// invocation); otherwise it is read here, once the read-only forms are answered (they
/// read it themselves).
pub fn run_with(open: &super::args::Open, prefs: Option<toml::Table>) -> ExitCode {
    use super::select::{self, Selected};
    match open.form() {
        Some(Form::Prefs) => return edit_preferences(),
        Some(form @ (Form::Preview(_) | Form::Names | Form::List)) => return read_only(&form),
        Some(Form::Open) => {}
        // (A preview of no project: `args::parse_all` answers it as a usage error.)
        None => return ExitCode::from(2),
    }
    let prefs = prefs.unwrap_or_else(discover::load_prefs);
    let (project, word) = match select::choose(open, &prefs) {
        Ok(Selected::Project(project, word)) => (project, word),
        Ok(Selected::Done(code)) => return ExitCode::from(code),
        Err(why) => {
            term::fail(&why);
            return ExitCode::FAILURE;
        }
    };
    open_project(&project, word, &prefs, open, &mut || Ok(()))
}

/// Open `project`: the one way a chosen project is opened, by `ws open` (the project a
/// word or its picker chose) and by `ws resume` (the row a person picked, passed here as
/// it was listed: never turned back into a word, a path, a session name or an enclosing
/// worktree to be looked up again). Everything about the open is gathered read-only
/// (`gather`), decided whole (`plan::validate`), and only then carried out
/// (`execute::carry_out`), with every guarantee those give: a refusal before anything is
/// recorded, started or handed back; the registry's rules; herdr-core by address; the
/// Windows boundary.
///
/// `asked` is the word that named the project, when it named a path (the form asked for
/// matters on Windows); `None` for a project that was found, not typed. `still` is asked
/// once the plan is made and immediately before its first effect, about what the caller
/// rests on that is not one of the plan's facts (for `resume`: that the picked directory
/// is still the one listed), and again from inside the registry's transaction, with its
/// lock held and before the registry is read (stage 2.6d). `Err` refuses the open there,
/// said, with nothing done.
pub fn open_project(
    project: &Project,
    asked: Option<OsString>,
    prefs: &toml::Table,
    open: &super::args::Open,
    still: &mut dyn FnMut() -> Result<(), String>,
) -> ExitCode {
    use super::plan::{self, execute};
    let facts = gather(project, asked, prefs, open);
    let plan = match plan::validate(open, &facts) {
        Ok(plan) => plan,
        Err(refusal) => {
            term::fail(&refusal.to_string());
            return ExitCode::FAILURE;
        }
    };
    if let Err(why) = still() {
        term::fail(&why);
        return ExitCode::FAILURE;
    }
    leave(execute::carry_out_with(plan, still, &mut execute::Host))
}
