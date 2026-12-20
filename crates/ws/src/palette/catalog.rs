//! The action catalogue: `scripts/ws/actions.toml`'s curated entries, plus the mise tasks
//! found at run time, filtered to what this OS, this shell and the tools on `PATH` can run.
//! `ws help` (the cheatsheet) and `ws actions` (the list, as text or JSON) are printed from
//! it. Nothing here runs an action: that is `dispatch`'s, which holds an action to more than
//! this model does before it runs one.
//!
//! The Python (`wslib/catalog.py`) reads the same file while both exist, so the model, the
//! order of everything, the filters and the text are its own, kept as they are: actions in
//! the file's order, groups in `[groups] order`, synonyms in the file's order (the parser
//! is built to keep it), notes in the file's order.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::core::{paths, process};
use crate::workspace::discover;

pub const KINDS: [&str; 4] = ["read", "change", "open", "info"];
pub const RUNNERS: [&str; 8] = ["run", "task", "ws", "insert", "cd", "edit", "doc", "text"];
pub const SHELLS: [&str; 4] = ["zsh", "bash", "nu", "pwsh"];

/// mise is given this long to list its tasks; then it is stopped.
const TASKS_LIMIT: Duration = Duration::from_secs(20);

pub(crate) fn tasks_limit() -> Duration {
    // Debug builds only (the tests' builds): a shorter limit, so that a stand-in that does
    // not answer can be outwaited in a test. A released binary always waits the 20 seconds.
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("WS_DEBUG_TASKS_LIMIT_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
    {
        return Duration::from_millis(ms);
    }
    TASKS_LIMIT
}

/// One thing the palette can do. Exactly one of the eight runners is set on a valid one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub id: String,
    pub title: String,
    pub desc: String,
    pub group: String,
    pub kind: String,
    pub keywords: Vec<String>,
    pub os: Vec<String>,
    pub shells: Vec<String>,
    pub requires: Vec<String>,
    pub alias: String,
    pub wsh: bool,
    pub fixes: Vec<String>,
    pub run: Vec<String>,
    pub pick: String,
    pub task: String,
    pub task_args: Vec<String>,
    pub ws: Vec<String>,
    pub insert: String,
    pub cd: String,
    pub edit: String,
    pub doc: String,
    pub text: Vec<String>,
    /// A project's task runs in its project.
    pub cwd: String,
    pub source: String,
    /// Where the action came from. Not a field of `actions.toml`: set by what made it.
    pub origin: Origin,
}

/// Where an action came from, kept so that what runs actions can tell a task mise really
/// named from one whose name was made into text for the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// An entry of `actions.toml`.
    #[default]
    Curated,
    /// One of mise's tasks, the checkout's or a project's. `named`: mise gave its name as
    /// text. When it did not, the name shown is a conversion for display and is not a task
    /// mise can be asked to run.
    Task { named: bool },
    /// A line about tasks that could not be listed (`project:untrusted`).
    Notice,
}

/// The fields an entry in `actions.toml` may have, and what each holds.
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Text,
    List,
    Flag,
}

const FIELDS: [(&str, Field); 24] = [
    ("id", Field::Text),
    ("title", Field::Text),
    ("desc", Field::Text),
    ("group", Field::Text),
    ("kind", Field::Text),
    ("keywords", Field::List),
    ("os", Field::List),
    ("shells", Field::List),
    ("requires", Field::List),
    ("alias", Field::Text),
    ("wsh", Field::Flag),
    ("fixes", Field::List),
    ("run", Field::List),
    ("pick", Field::Text),
    ("task", Field::Text),
    ("task_args", Field::List),
    ("ws", Field::List),
    ("insert", Field::Text),
    ("cd", Field::Text),
    ("edit", Field::Text),
    ("doc", Field::Text),
    ("text", Field::List),
    ("cwd", Field::Text),
    ("source", Field::Text),
];

impl Action {
    fn new() -> Action {
        Action {
            group: "tasks".to_string(),
            kind: "change".to_string(),
            wsh: true,
            source: "scripts/ws/actions.toml".to_string(),
            ..Action::default()
        }
    }

    fn text_mut(&mut self, field: &str) -> &mut String {
        match field {
            "id" => &mut self.id,
            "title" => &mut self.title,
            "desc" => &mut self.desc,
            "group" => &mut self.group,
            "kind" => &mut self.kind,
            "alias" => &mut self.alias,
            "pick" => &mut self.pick,
            "task" => &mut self.task,
            "insert" => &mut self.insert,
            "cd" => &mut self.cd,
            "edit" => &mut self.edit,
            "doc" => &mut self.doc,
            "cwd" => &mut self.cwd,
            _ => &mut self.source,
        }
    }

    fn list_mut(&mut self, field: &str) -> &mut Vec<String> {
        match field {
            "keywords" => &mut self.keywords,
            "os" => &mut self.os,
            "shells" => &mut self.shells,
            "requires" => &mut self.requires,
            "fixes" => &mut self.fixes,
            "run" => &mut self.run,
            "task_args" => &mut self.task_args,
            "ws" => &mut self.ws,
            _ => &mut self.text,
        }
    }

    /// The runners this action has set, in `RUNNERS`' order.
    pub(crate) fn runners(&self) -> Vec<&'static str> {
        RUNNERS
            .into_iter()
            .filter(|runner| match *runner {
                "run" => !self.run.is_empty(),
                "task" => !self.task.is_empty(),
                "ws" => !self.ws.is_empty(),
                "insert" => !self.insert.is_empty(),
                "cd" => !self.cd.is_empty(),
                "edit" => !self.edit.is_empty(),
                "doc" => !self.doc.is_empty(),
                _ => !self.text.is_empty(),
            })
            .collect()
    }

    /// The first runner set, or none.
    pub fn runner(&self) -> &'static str {
        self.runners().first().copied().unwrap_or("")
    }

    /// Whether this OS, this shell and the tools on `PATH` can run it. An action that names
    /// shells is offered to any shell when the shell is not known.
    pub fn available(&self, os: &str, shell: &str) -> bool {
        if !self.os.is_empty() && !self.os.iter().any(|name| name == os) {
            return false;
        }
        if !self.shells.is_empty() && !shell.is_empty() && !self.shells.iter().any(|s| s == shell) {
            return false;
        }
        self.requires.iter().all(|tool| on_path(tool))
    }

    /// The exact argv a `run` or `task` action runs, placeholders filled in.
    pub fn argv(&self, places: &Places, arg: &str) -> Vec<String> {
        let base: Vec<String> = if !self.task.is_empty() {
            if self.cwd.is_empty() {
                let mut argv = vec!["mise".to_string(), "-C".to_string(), places.home.clone()];
                argv.push("run".to_string());
                argv.push(self.task.clone());
                argv.extend(self.task_args.iter().cloned());
                argv
            } else {
                vec!["mise".to_string(), "run".to_string(), self.task.clone()]
            }
        } else if !self.run.is_empty() {
            self.run.clone()
        } else {
            return Vec::new();
        };
        base.iter().map(|word| places.fill(word, arg)).collect()
    }

    /// What the action executes, spelt out: the `runs` of `ws actions`.
    pub fn command_text(&self, places: &Places) -> String {
        match self.runner() {
            "run" | "task" => {
                let arg = if self.pick.is_empty() {
                    String::new()
                } else {
                    format!("<{}>", self.pick)
                };
                let command = process::shell_join(&self.argv(places, &arg));
                if self.cwd.is_empty() {
                    command
                } else {
                    format!("cd {} && {command}", process::shell_join(&[&self.cwd]))
                }
            }
            "ws" => {
                let mut argv = vec!["ws".to_string()];
                argv.extend(self.ws.iter().cloned());
                process::shell_join(&argv)
            }
            "insert" => self.insert.clone(),
            "cd" => process::shell_join(&["cd".to_string(), places.fill(&self.cd, "")]),
            "edit" => {
                let file = PathBuf::from(python_path(&places.fill(&self.edit, "")));
                process::shell_join(&crate::ui::editor_argv(&[file], None))
            }
            "doc" => format!("show {}", self.doc),
            _ => String::new(),
        }
    }
}

/// The three directories a catalogue entry can name: `{home}`, `{repo}`, `{state}`.
pub struct Places {
    pub home: String,
    pub repo: String,
    pub state: String,
}

impl Places {
    /// As the Python names them: the home and the state directory as the environment gives
    /// them, tidied; the checkout as `WS_REPO` gives it, or else where it really is (the
    /// Python finds it from its own file, links followed).
    pub fn here() -> Places {
        let text = |path: anyhow::Result<PathBuf>| {
            path.map(|path| python_path(&path.to_string_lossy()))
                .unwrap_or_default()
        };
        Places {
            home: text(paths::home()),
            repo: checkout()
                .map(|repo| python_path(&repo.to_string_lossy()))
                .unwrap_or_default(),
            state: text(paths::state_dir()),
        }
    }

    pub fn fill(&self, text: &str, arg: &str) -> String {
        text.replace("{home}", &self.home)
            .replace("{repo}", &self.repo)
            .replace("{state}", &self.state)
            .replace("{arg}", arg)
    }
}

/// A path as Python's `str(Path(text))` writes it: repeated separators, `.` parts and a
/// trailing separator gone; `.` for the empty path.
pub fn python_path(text: &str) -> String {
    let tidy: PathBuf = Path::new(text)
        .components()
        .filter(|part| !matches!(part, std::path::Component::CurDir))
        .collect();
    if tidy.as_os_str().is_empty() {
        return ".".to_string();
    }
    let tidy = tidy.to_string_lossy().into_owned();
    // POSIX keeps exactly two leading slashes as they are; so does Python.
    if cfg!(unix) && text.starts_with("//") && !text.starts_with("///") {
        return format!("/{tidy}");
    }
    tidy
}

/// This checkout, as the Python names it: `WS_REPO` as given, else the directory two above
/// `scripts/ws` (`script`), where it really is: the checkout itself unless a test or a
/// developer names another.
fn checkout() -> Option<PathBuf> {
    if let Some(repo) = std::env::var_os("WS_REPO").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(python_path(&repo.to_string_lossy())));
    }
    let script = script().ok()?;
    let above = script.parent()?.parent()?.parent()?;
    Some(discover::resolve(above).unwrap_or_else(|| above.to_path_buf()))
}

/// `scripts/ws/ws.py` in the checkout, unless `WS_FORWARD_SCRIPT` names another file: the
/// catalogue (`actions.toml`) is the file beside it, and the checkout the directory two above
/// it. The binary starts nothing there. (The variable is named for when the binary handed
/// commands to that script, which it does not from 0.2.0; it stays the override tests and
/// development runs use for where the catalogue is, until stage 2.8 renames it.)
pub(crate) fn script() -> anyhow::Result<PathBuf> {
    script_from(std::env::var_os("WS_FORWARD_SCRIPT"), paths::repo)
}

/// `script`, given what `WS_FORWARD_SCRIPT` holds and how the checkout is found: a home or
/// checkout that cannot be found is an error, never a search elsewhere.
fn script_from(
    named: Option<std::ffi::OsString>,
    repo: impl FnOnce() -> anyhow::Result<PathBuf>,
) -> anyhow::Result<PathBuf> {
    if let Some(script) = named.filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(script));
    }
    Ok(repo()?.join("scripts").join("ws").join("ws.py"))
}

/// Python's `str.splitlines()` on what a program wrote to stderr, read as Python reads
/// text (`\r\n` and `\r` are line ends too), then `strip()`ped as a whole first.
fn python_lines(text: &str) -> Vec<&str> {
    splitlines(text.trim_matches(super::wrap::is_python_space))
}

/// Python's `str.splitlines()`: no line for the end of the last one.
pub(crate) fn splitlines(text: &str) -> Vec<&str> {
    let ends = |c: char| {
        matches!(
            c,
            '\n' | '\r'
                | '\x0b'
                | '\x0c'
                | '\x1c'
                | '\x1d'
                | '\x1e'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        )
    };
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(ends) {
        lines.push(&rest[..at]);
        let after = &rest[at..];
        let skip = if after.starts_with("\r\n") {
            2
        } else {
            after.chars().next().map_or(1, char::len_utf8)
        };
        rest = &after[skip..];
    }
    if !rest.is_empty() {
        lines.push(rest);
    }
    lines
}

/// A path for display, `~/…` under the home, as the Python's `core.tilde` gives it.
pub(crate) fn tilde(text: &str) -> String {
    let tidy = python_path(text);
    if tidy == "." {
        return tidy;
    }
    let home = paths::home()
        .map(|home| python_path(&home.to_string_lossy()))
        .unwrap_or_default();
    match Path::new(&tidy).strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", discover::as_posix(&rest.to_string_lossy())),
        Err(_) => tidy,
    }
}

/// For deciding what to LIST, not whether something may be run: the execute-bit check is
/// approximate (any execute bit counts) and is no authorisation of anything.
///
/// Python's `shutil.which(name)`: the first file of that name on `PATH` that can be
/// executed. On Windows the current directory is looked in first and the name is tried
/// with each extension of `PATHEXT` (and as written, when it already ends in one).
pub fn on_path(name: &str) -> bool {
    let runnable = |file: &Path| -> bool {
        file.exists() && !file.is_dir() && (cfg!(windows) || crate::core::fs::is_executable(file))
    };
    let direct = Path::new(name);
    if direct
        .parent()
        .is_some_and(|dir| !dir.as_os_str().is_empty())
    {
        return candidates(name)
            .iter()
            .any(|file| runnable(Path::new(file)));
    }
    let path = match std::env::var_os("PATH") {
        Some(path) if path.is_empty() => return false,
        Some(path) => path,
        None if cfg!(windows) => return false,
        None => "/bin:/usr/bin".into(),
    };
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) && std::env::var_os("NoDefaultCurrentDirectoryInExePath").is_none() {
        dirs.insert(0, PathBuf::from("."));
    }
    let names = candidates(name);
    dirs.iter()
        .any(|dir| names.iter().any(|file| runnable(&dir.join(file))))
}

/// The file names `name` may be found under: itself, and on Windows with each `PATHEXT`
/// extension (itself only when it already ends in one of them).
fn candidates(name: &str) -> Vec<String> {
    if !cfg!(windows) {
        return vec![name.to_string()];
    }
    let pathext = std::env::var("PATHEXT")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC".to_string());
    let extensions: Vec<&str> = pathext
        .split(';')
        .filter(|ext| !ext.is_empty())
        .map(|ext| ext.trim_end_matches('.'))
        .collect();
    let mut names: Vec<String> = extensions
        .iter()
        .map(|ext| format!("{name}{ext}"))
        .collect();
    let upper = name.to_uppercase();
    if extensions
        .iter()
        .any(|ext| upper.ends_with(&ext.to_uppercase()))
    {
        names.insert(0, name.to_string());
    }
    names
}

/// A note under the cheatsheet: a title and lines, for some OSes and shells or for all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub title: String,
    pub os: Vec<String>,
    pub shells: Vec<String>,
    pub text: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalogue {
    pub actions: Vec<Action>,
    /// Group id and its heading, in the file's order.
    pub groups: Vec<(String, String)>,
    /// The groups in the order the cheatsheet prints them.
    pub order: Vec<String>,
    /// A word and the words that mean the same, in the file's order.
    pub synonyms: Vec<(String, Vec<String>)>,
    pub notes: Vec<Note>,
    /// What is wrong with entries, one line each; the entries concerned are still listed
    /// unless they could not be read at all.
    ///
    /// THIS IS A LISTING MODEL, NOT AN EXECUTION ONE. An action with a fault that is only
    /// reported (a duplicate id, no runner or several, a kind or group that is not one,
    /// `pick` without `run`) stays in `actions`, because `ws help` and `ws actions` list
    /// it as the Python lists it. Being in `actions`, and having no problem line, does not
    /// make an action safe to run: what runs actions (`dispatch::validate`) must
    /// itself refuse, before any side effect, an id that is not unique among curated and
    /// discovered actions, anything but exactly one runner, a kind that is not one of
    /// `KINDS`, and any execution-relevant field it cannot use as given.
    pub problems: Vec<String>,
}

/// Python's `repr()` of a string, as it appears in a problem line.
fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `('a', 'b')`: a tuple of names as Python prints it.
fn tuple_of(names: &[&str]) -> String {
    let inner: Vec<String> = names.iter().map(|name| repr(name)).collect();
    format!("({})", inner.join(", "))
}

/// `['a', 'b']`: a list of names as Python prints it.
fn list_of(names: &[&str]) -> String {
    let inner: Vec<String> = names.iter().map(|name| repr(name)).collect();
    format!("[{}]", inner.join(", "))
}

/// A TOML value that must be a list of strings.
fn strings(value: &toml::Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect()
}

/// A scalar as Python's `str()` writes it, for the places the Python formats whatever it
/// is given (a note's title and lines).
fn python_str(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Boolean(true) => "True".to_string(),
        toml::Value::Boolean(false) => "False".to_string(),
        other => other.to_string(),
    }
}

impl Catalogue {
    /// Read the catalogue from TOML text. `Err` when the file as a whole cannot be used
    /// (not TOML, or a top-level table of the wrong shape); what is wrong with a single
    /// action, synonym or group heading is collected in `problems` and that one is left
    /// out (an action with a fault the Python also only reports is kept, as it keeps it).
    pub fn parse(text: &str) -> Result<Catalogue, String> {
        let doc: toml::Table = text.parse().map_err(|error: toml::de::Error| {
            let message = error.message();
            match error.span() {
                Some(span) => format!("{message} (at byte {})", span.start),
                None => message.to_string(),
            }
        })?;
        let mut catalogue = Catalogue::default();

        match doc.get("groups") {
            None => {}
            Some(toml::Value::Table(groups)) => {
                for (id, heading) in groups {
                    if id == "order" {
                        // The groups named, in their order. What is not a name there is
                        // said and left out (the Python reads text letter by letter).
                        let named = heading.as_array().map(Vec::as_slice).unwrap_or_default();
                        catalogue.order = named
                            .iter()
                            .filter_map(|name| name.as_str().map(str::to_string))
                            .collect();
                        if !heading.is_array() || catalogue.order.len() != named.len() {
                            catalogue
                                .problems
                                .push("groups: `order` must be a list of group names".to_string());
                        }
                    } else {
                        match heading.as_str() {
                            Some(heading) => {
                                catalogue.groups.push((id.clone(), heading.to_string()))
                            }
                            None => catalogue
                                .problems
                                .push(format!("groups: `{id}` must be a heading (text)")),
                        }
                    }
                }
            }
            Some(_) => return Err("[groups] must be a table".to_string()),
        }

        match doc.get("synonyms") {
            None => {}
            Some(toml::Value::Table(synonyms)) => {
                for (word, same) in synonyms {
                    match strings(same) {
                        Some(same) => catalogue.synonyms.push((word.clone(), same)),
                        None => catalogue
                            .problems
                            .push(format!("synonyms: `{word}` must be a list of words")),
                    }
                }
            }
            Some(_) => return Err("[synonyms] must be a table".to_string()),
        }

        match doc.get("note") {
            None => {}
            Some(toml::Value::Array(notes)) => {
                for note in notes {
                    let note = note.as_table().ok_or("each [[note]] must be a table")?;
                    let list =
                        |key: &str| note.get(key).and_then(strings_loosely).unwrap_or_default();
                    catalogue.notes.push(Note {
                        title: note.get("title").map_or("None".to_string(), python_str),
                        os: list("os"),
                        shells: list("shells"),
                        text: list("text"),
                    });
                }
            }
            Some(_) => return Err("[[note]] must be a list of tables".to_string()),
        }

        let entries = match doc.get("action") {
            None => &Vec::new(),
            Some(toml::Value::Array(entries)) => entries,
            Some(_) => return Err("[[action]] must be a list of tables".to_string()),
        };
        let mut seen: HashSet<String> = HashSet::new();
        for entry in entries {
            let entry = entry.as_table().ok_or("each [[action]] must be a table")?;
            let Some(action) = read_action(entry, &mut catalogue.problems) else {
                continue;
            };
            let id = &action.id;
            if !seen.insert(id.clone()) {
                catalogue.problems.push(format!("{id}: duplicate id"));
            }
            if !KINDS.contains(&action.kind.as_str()) {
                catalogue.problems.push(format!(
                    "{id}: kind {} is not one of {}",
                    repr(&action.kind),
                    tuple_of(&KINDS)
                ));
            }
            let runners = action.runners();
            if runners.len() != 1 {
                catalogue.problems.push(format!(
                    "{id}: needs exactly one of {}, has {}",
                    tuple_of(&RUNNERS),
                    list_of(&runners)
                ));
            }
            if !catalogue
                .groups
                .iter()
                .any(|(group, _)| *group == action.group)
            {
                catalogue.problems.push(format!(
                    "{id}: group {} isn't in [groups]",
                    repr(&action.group)
                ));
            }
            if !action.pick.is_empty() && action.run.is_empty() {
                catalogue.problems.push(format!("{id}: pick needs run"));
            }
            for shell in &action.shells {
                if !SHELLS.contains(&shell.as_str()) {
                    catalogue.problems.push(format!(
                        "{id}: shell {} is not one of {}",
                        repr(shell),
                        tuple_of(&SHELLS)
                    ));
                }
            }
            catalogue.actions.push(action);
        }
        Ok(catalogue)
    }

    /// This checkout's catalogue: `scripts/ws/actions.toml`, the file beside `script`
    /// (`ws.py`), wherever a test or a developer points that.
    pub fn load() -> Result<Catalogue, String> {
        let file = script()
            .map_err(|error| error.to_string())?
            .with_file_name("actions.toml");
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("{}: {error}", discover::tilde(&file)))?;
        Catalogue::parse(&text).map_err(|why| format!("{}: {why}", discover::tilde(&file)))
    }

    fn heading(&self, group: &str) -> String {
        self.groups
            .iter()
            .find(|(id, _)| id == group)
            .map_or(group.to_string(), |(_, heading)| heading.clone())
    }

    /// The action's own keywords, then the synonyms of every word in its id, title and
    /// keywords (both directions), each once.
    pub fn search_words(&self, action: &Action) -> Vec<String> {
        let text = format!(
            "{} {} {}",
            action.id,
            action.title,
            action.keywords.join(" ")
        );
        let mut words: HashSet<String> = HashSet::new();
        let mut word = String::new();
        for c in text.chars().chain(std::iter::once(' ')) {
            if c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-') {
                word.push(c);
            } else if !word.is_empty() {
                words.insert(std::mem::take(&mut word).to_lowercase());
            }
        }
        let mut extra: Vec<&String> = Vec::new();
        for (canon, same) in &self.synonyms {
            if words.contains(canon) || same.iter().any(|w| words.contains(w)) {
                extra.push(canon);
                extra.extend(same);
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        action
            .keywords
            .iter()
            .chain(extra)
            .filter(|word| seen.insert(word.to_lowercase()))
            .cloned()
            .collect()
    }

    /// The actions whose id, title, description or search words contain every word.
    pub fn search<'a>(&self, actions: &'a [Action], words: &[String]) -> Vec<&'a Action> {
        let low: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        actions
            .iter()
            .filter(|action| {
                let mut hay = vec![action.id.clone(), action.title.clone(), action.desc.clone()];
                hay.extend(self.search_words(action));
                let hay = hay.join(" ").to_lowercase();
                low.iter().all(|word| hay.contains(word))
            })
            .collect()
    }

    /// The cheatsheet for one OS and shell: each group's actions that have an alias (or say
    /// `wsh = true`), a name column of 22 and the description folded to 52, then the notes.
    pub fn help_text(&self, os: &str, shell: &str) -> String {
        let mut out = vec![
            "workstation commands. Each acts on this host's own checkout (~/.config/mise),"
                .to_string(),
            "whatever the current directory. `ws` searches all of them, and runs the one you pick."
                .to_string(),
            String::new(),
        ];
        for group in &self.order {
            let rows: Vec<&Action> = self
                .actions
                .iter()
                .filter(|a| a.group == *group && a.wsh && a.available(os, shell))
                .collect();
            if rows.is_empty() {
                continue;
            }
            out.push(format!("{}:", self.heading(group)));
            for action in rows {
                let alias = if action.alias.is_empty() {
                    &action.title
                } else {
                    &action.alias
                };
                let desc = match action.desc.strip_prefix(&format!("{alias}:")) {
                    Some(rest) => rest.trim_start_matches(super::wrap::is_python_space),
                    None => &action.desc,
                };
                let mut body = super::wrap::wrap(desc, 52);
                if body.is_empty() {
                    body.push(String::new());
                }
                if alias.chars().count() > 22 {
                    out.push(format!("  {alias}"));
                    out.extend(body.iter().map(|line| format!("  {:22}  {line}", "")));
                } else {
                    out.push(format!("  {alias:<22}  {}", body[0]));
                    out.extend(body[1..].iter().map(|line| format!("  {:22}  {line}", "")));
                }
            }
            out.push(String::new());
        }
        for note in &self.notes {
            let not_for = |named: &Vec<String>, this: &str| {
                !named.is_empty() && !named.iter().any(|name| name == this)
            };
            if not_for(&note.os, os) || (!shell.is_empty() && not_for(&note.shells, shell)) {
                continue;
            }
            out.push(format!("{}:", note.title));
            out.extend(note.text.iter().map(|line| format!("  {line}")));
            out.push(String::new());
        }
        format!("{}\n", out.join("\n").trim_end_matches('\n'))
    }
}

/// A list as the Python's notes take it: the items of a list, each as text; nothing for
/// anything that is not a list.
fn strings_loosely(value: &toml::Value) -> Option<Vec<String>> {
    Some(value.as_array()?.iter().map(python_str).collect())
}

/// One `[[action]]` table as an `Action`, or `None` (with the reasons added to `problems`)
/// when it cannot be one: a field the model does not have, a required one missing, or a
/// value of the wrong type.
fn read_action(entry: &toml::Table, problems: &mut Vec<String>) -> Option<Action> {
    let label = match entry.get("id") {
        Some(toml::Value::String(id)) => id.clone(),
        Some(other) => python_str(other),
        None => "?".to_string(),
    };
    let mut action = Action::new();
    let mut ok = true;
    for (key, value) in entry {
        let Some((_, kind)) = FIELDS.iter().find(|(name, _)| name == key) else {
            problems.push(format!("{label}: unknown field `{key}`"));
            ok = false;
            continue;
        };
        match kind {
            Field::Text => match value.as_str() {
                Some(text) => *action.text_mut(key) = text.to_string(),
                None => {
                    problems.push(format!("{label}: `{key}` must be text"));
                    ok = false;
                }
            },
            Field::List => match strings(value) {
                Some(list) => *action.list_mut(key) = list,
                None => {
                    problems.push(format!("{label}: `{key}` must be a list of text"));
                    ok = false;
                }
            },
            Field::Flag => match value.as_bool() {
                Some(flag) => action.wsh = flag,
                None => {
                    problems.push(format!("{label}: `{key}` must be true or false"));
                    ok = false;
                }
            },
        }
    }
    for required in ["id", "title"] {
        if !entry.contains_key(required) {
            problems.push(format!("{label}: missing `{required}`"));
            ok = false;
        }
    }
    if !entry.contains_key("wsh") {
        action.wsh = !action.alias.is_empty();
    }
    ok.then_some(action)
}

/// `run_within`'s first pause before asking again whether the child has ended, and the
/// longest it grows to.
const FIRST_PAUSE: Duration = Duration::from_micros(100);
const LONGEST_PAUSE: Duration = Duration::from_millis(5);

/// The pause after `pause`: twice as long, up to `LONGEST_PAUSE`.
fn next_pause(pause: Duration) -> Duration {
    (pause * 2).min(LONGEST_PAUSE)
}

/// What a program printed and how it ended, when it was given a limit.
pub(crate) struct Ran {
    pub(crate) code: i32,
    pub(crate) out: String,
    pub(crate) err: String,
}

/// Run `command` for at most `limit`, its stdin closed. A program that is not there is
/// exit 127 with the reason, one that outlasts the limit is stopped and is exit 124: the
/// Python's `core.run`, whose words these are.
pub(crate) fn run_within(mut command: Command, program: &str, limit: Duration) -> Ran {
    let spawned = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            let err = if error.kind() == std::io::ErrorKind::NotFound && cfg!(unix) {
                format!("[Errno 2] No such file or directory: {}", repr(program))
            } else if error.kind() == std::io::ErrorKind::NotFound {
                "[WinError 2] The system cannot find the file specified".to_string()
            } else {
                error.to_string()
            };
            return Ran {
                code: 127,
                out: String::new(),
                err,
            };
        }
    };
    let reader = |stream: Option<Box<dyn std::io::Read + Send>>| {
        let (done, output) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut stream) = stream {
                let _ = stream.read_to_end(&mut bytes);
            }
            let _ = done.send(bytes);
        });
        output
    };
    let out = reader(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    );
    let err = reader(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    );
    let deadline = Instant::now() + limit;
    let timed_out = || Ran {
        code: 124,
        out: String::new(),
        err: format!("timed out after {}s", TASKS_LIMIT.as_secs()),
    };
    // Whether the child has ended, asked again after a pause that starts short and doubles
    // up to 5 ms: a program that ends in a millisecond (git asked about a project) is seen
    // ending within a fraction of one, not after a whole 5 ms pause. By 6.3 ms it has been
    // asked seven times where it was asked twice; after that every 5 ms, as before. Never past
    // the deadline; never a busy wait. Only the child's own end counts: its output reaching
    // its end says nothing about that.
    let mut pause = FIRST_PAUSE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(pause.min(deadline.saturating_duration_since(Instant::now())));
                pause = next_pause(pause);
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return timed_out();
            }
        }
    };
    let left = || deadline.saturating_duration_since(Instant::now());
    let (Ok(out), Ok(err)) = (out.recv_timeout(left()), err.recv_timeout(left())) else {
        return timed_out();
    };
    Ran {
        code: status.code().unwrap_or(1),
        out: String::from_utf8_lossy(&out).into_owned(),
        err: String::from_utf8_lossy(&err).into_owned(),
    }
}

/// `mise tasks ls --json`: the tasks (each a JSON object), or why there are none. For a
/// failure the reason is the line of mise's stderr that mentions trust, else its first.
fn mise_tasks(local_in: Option<&Path>) -> (Vec<Map<String, Value>>, String) {
    let mut command = Command::new("mise");
    match local_in {
        Some(dir) => {
            command
                .args(["tasks", "ls", "--json", "--local"])
                .current_dir(dir);
        }
        None => {
            let Ok(home) = paths::home() else {
                return (Vec::new(), "mise tasks failed".to_string());
            };
            command
                .arg("-C")
                .arg(python_path(&home.to_string_lossy()))
                .args(["tasks", "ls", "--json"]);
        }
    }
    command.env("NO_COLOR", "1");
    let ran = run_within(command, "mise", tasks_limit());
    if ran.code != 0 {
        let lines = python_lines(&ran.err);
        let reason = lines
            .iter()
            .find(|line| line.to_lowercase().contains("trust"))
            .or(lines.first())
            .map_or("mise tasks failed".to_string(), |line| line.to_string());
        return (Vec::new(), reason);
    }
    match serde_json::from_str::<Value>(&ran.out) {
        Ok(Value::Array(items)) => (
            items
                .into_iter()
                .filter_map(|item| match item {
                    Value::Object(task) => Some(task),
                    _ => None,
                })
                .collect(),
            String::new(),
        ),
        Ok(_) => (Vec::new(), String::new()),
        Err(_) => (Vec::new(), "mise tasks ls: unreadable output".to_string()),
    }
}

/// A JSON value as Python's `str()` writes it, for a task's name, description and source.
/// For display. A task whose name was not text is listed under what this makes of it; that
/// is not a name mise was given, and whatever runs tasks must not run it on this say-so.
pub(crate) fn python_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        other => other.to_string(),
    }
}

/// Python's truth of a JSON value: false for null, false, zero, and anything empty.
pub(crate) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

/// `str(task.get(key) or "")`.
fn text_or_empty(task: &Map<String, Value>, key: &str) -> String {
    match task.get(key) {
        value if truthy(value) => value.map(python_text).unwrap_or_default(),
        _ => String::new(),
    }
}

/// The project the directory is in: its git worktree, else the nearest directory, below
/// the home, with a mise config. Never the home and never this checkout.
///
/// The home and the checkout are recognised by where they really are. (The Python compares
/// the resolved worktree with the home and the checkout as they are spelt in the
/// environment, so a home reached through a link, or on Windows by a short name, is not
/// recognised and the checkout is listed as a project of its own. That is its defect, not a
/// rule: see the stage 2.2 evidence.)
pub fn project_dir(cwd: &Path) -> Option<PathBuf> {
    let real = |path: anyhow::Result<PathBuf>| {
        let path = path.ok()?;
        Some(discover::resolve(&path).unwrap_or(path))
    };
    let home = real(paths::home());
    let repo = checkout().map(|repo| discover::resolve(&repo).unwrap_or(repo));
    let is = |dir: &Path, place: &Option<PathBuf>| place.as_deref() == Some(dir);
    let mut top = discover::toplevel(cwd);
    if top.is_none() {
        let start = discover::resolve(cwd).unwrap_or_else(|| cwd.to_path_buf());
        for dir in start.ancestors() {
            if is(dir, &home) {
                break;
            }
            if ["mise.toml", ".mise.toml", "mise", ".mise"]
                .iter()
                .any(|name| dir.join(name).exists())
            {
                top = Some(dir.to_path_buf());
                break;
            }
        }
    }
    top.filter(|top| !is(top, &home) && !is(top, &repo))
}

impl Catalogue {
    /// The checkout's mise tasks (unless an action already runs one) and the tasks of the
    /// project the current directory is in. mise is asked for both at once. Nothing is run.
    pub fn discover(&self, cwd: Option<&Path>) -> Vec<Action> {
        let curated: HashSet<&str> = self
            .actions
            .iter()
            .filter(|action| !action.task.is_empty())
            .map(|action| action.task.as_str())
            .collect();
        // With no current directory (it was removed) there is no project; the checkout's
        // own tasks are listed all the same.
        let project = cwd.and_then(project_dir);
        let (global, local) = std::thread::scope(|scope| {
            let global = scope.spawn(|| mise_tasks(None));
            let local = project.as_ref().map(|_| scope.spawn(|| mise_tasks(cwd)));
            let global = global.join().unwrap_or_default();
            let local = local.map(|local| local.join().unwrap_or_default());
            (global, local)
        });
        let mut out = Vec::new();
        for task in &global.0 {
            let name = task.get("name").map(python_text).unwrap_or_default();
            let named = task.get("name").is_some_and(Value::is_string);
            if name.is_empty() || curated.contains(name.as_str()) || truthy(task.get("hide")) {
                continue;
            }
            // tasks/ files are bash scripts: mise lists them on Windows too, where they
            // cannot run.
            if cfg!(windows) && truthy(task.get("file")) {
                continue;
            }
            let mut keywords = vec!["task".to_string(), "mise".to_string()];
            keywords.extend(name.split('-').map(str::to_string));
            out.push(Action {
                id: format!("task:{name}"),
                title: format!("mise run {name}"),
                desc: text_or_empty(task, "description"),
                group: "health".to_string(),
                kind: "change".to_string(),
                keywords,
                task: name,
                wsh: false,
                source: format!("mise task ({})", tilde(&text_or_empty(task, "source"))),
                origin: Origin::Task { named },
                ..Action::new()
            });
        }
        if let (Some(project), Some((tasks, error))) = (&project, &local) {
            let project_name = project
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            for task in tasks {
                let name = task.get("name").map(python_text).unwrap_or_default();
                let named = task.get("name").is_some_and(Value::is_string);
                if name.is_empty() || truthy(task.get("global")) || truthy(task.get("hide")) {
                    continue;
                }
                let mut keywords: Vec<String> = ["project", "task", "tasks"]
                    .iter()
                    .map(|word| word.to_string())
                    .collect();
                keywords.push(name.clone());
                keywords.extend(name.split(':').map(str::to_string));
                let desc = match text_or_empty(task, "description") {
                    desc if desc.is_empty() => "a task of this project".to_string(),
                    desc => desc,
                };
                out.push(Action {
                    id: format!("project:{name}"),
                    title: format!("{project_name}: mise run {name}"),
                    desc,
                    group: "projects".to_string(),
                    kind: "change".to_string(),
                    keywords,
                    task: name,
                    cwd: python_path(&project.to_string_lossy()),
                    wsh: false,
                    source: format!("project task ({})", tilde(&text_or_empty(task, "source"))),
                    origin: Origin::Task { named },
                    ..Action::new()
                });
            }
            if !error.is_empty() {
                out.push(Action {
                    id: "project:untrusted".to_string(),
                    title: format!("{project_name}: tasks unavailable"),
                    desc: error.clone(),
                    group: "projects".to_string(),
                    kind: "info".to_string(),
                    keywords: ["project", "tasks", "trust"]
                        .iter()
                        .map(|w| w.to_string())
                        .collect(),
                    wsh: false,
                    text: vec![
                        error.clone(),
                        format!(
                            "Review {}'s mise config, then `mise trust` there to list its tasks.",
                            tilde(&project.to_string_lossy())
                        ),
                    ],
                    origin: Origin::Notice,
                    ..Action::new()
                });
            }
        }
        out
    }
}

/// The shell `ws` was started from: `WS_SHELL` (the wrapper sets it), else Nushell on
/// Windows, else the name of `$SHELL` when it is one of the four.
pub fn current_shell() -> String {
    if let Ok(shell) = std::env::var("WS_SHELL")
        && !shell.is_empty()
    {
        return shell;
    }
    if cfg!(windows) {
        return "nu".to_string();
    }
    let shell = std::env::var("SHELL").unwrap_or_default();
    let name = Path::new(&shell)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if SHELLS.contains(&name.as_str()) {
        name
    } else {
        String::new()
    }
}

pub(crate) const OS: &str = if cfg!(windows) { "windows" } else { "linux" };

/// One line on standard output, at once. A reader that has gone is not this program's
/// failure and must not end it: what was to be done is still done, and the exit status is
/// still the one that says how it went.
pub(crate) fn say(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

pub(crate) fn write_out(text: &str) -> ExitCode {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        // A reader that has gone (`ws actions | head`) is not this command's failure.
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        // Anything else is: a full disk must not look like an answer.
        Err(error) => {
            eprintln!("ws: the output could not be written: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `ws help`: the cheatsheet for this OS and shell. Words after `help` are not read.
pub fn help_main() -> ExitCode {
    match Catalogue::load() {
        Ok(catalogue) => write_out(&catalogue.help_text(OS, &current_shell())),
        Err(why) => {
            eprintln!("ws: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `ws actions [--json] [words]`: every action this host can run and what it runs, as
/// lines or as JSON. Words filter the lines (not the JSON, as before); a word that begins
/// `--` is a flag, and only `--json` means anything.
pub fn actions_main(args: &[std::ffi::OsString]) -> ExitCode {
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let as_json = args.iter().any(|arg| arg == "--json");
    let words: Vec<String> = args
        .into_iter()
        .filter(|arg| !arg.starts_with("--"))
        .collect();
    let catalogue = match Catalogue::load() {
        Ok(catalogue) => catalogue,
        Err(why) => {
            eprintln!("ws: {why}");
            return ExitCode::FAILURE;
        }
    };
    for problem in &catalogue.problems {
        eprintln!("ws: actions.toml: {problem}");
    }
    // What an action runs names the home (`mise -C <home> …`): without one there is no
    // true answer to print.
    if let Err(error) = paths::home() {
        eprintln!("ws: {error}");
        return ExitCode::FAILURE;
    }
    let actions = catalogue.offered(true);
    let places = Places::here();
    if as_json {
        let document: Vec<Value> = actions
            .iter()
            .map(|action| {
                json!({
                    "id": action.id,
                    "title": action.title,
                    "kind": action.kind,
                    "runs": action.command_text(&places),
                    "source": action.source,
                })
            })
            .collect();
        let text = crate::dotfiles::store::python_json(&Value::Array(document));
        return write_out(&format!("{text}\n"));
    }
    write_out(&catalogue.listing(&actions, &words, &places))
}

impl Catalogue {
    /// What this host can be offered: the curated actions, with mise's tasks when asked
    /// for, that this OS, this shell and the tools on `PATH` allow. A list for showing; what
    /// is run from it is `dispatch`'s to judge.
    pub fn offered(&self, with_discovered: bool) -> Vec<Action> {
        let shell = current_shell();
        let mut found = self.actions.clone();
        if with_discovered {
            found.extend(self.discover(std::env::current_dir().ok().as_deref()));
        }
        found
            .into_iter()
            .filter(|action| action.available(OS, &shell))
            .collect()
    }

    /// The actions that match the words, one line each: kind, title, what it runs. What
    /// `ws actions` prints, and the palette where there is no terminal to pick at.
    pub fn listing(&self, actions: &[Action], words: &[String], places: &Places) -> String {
        let mut text = String::new();
        for action in self.search(actions, words) {
            text.push_str(&format!(
                "{:<6}  {:<40}  {}\n",
                action.kind,
                action.title,
                action.command_text(places)
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No home is an error with its own words, not a lookup elsewhere; an empty
    /// `WS_FORWARD_SCRIPT` names nothing. (Moved here from `forward.rs` at stage 2.7.)
    #[test]
    fn a_checkout_that_cannot_be_found_is_an_error_not_a_lookup() {
        use std::ffi::OsString;
        let unset = || anyhow::bail!("HOME is not set");
        let refused = script_from(None, unset).unwrap_err();
        assert_eq!(refused.to_string(), "HOME is not set");
        assert!(
            script_from(Some(OsString::new()), unset).is_err(),
            "an empty WS_FORWARD_SCRIPT names nothing"
        );
        let named = script_from(Some(OsString::from("/x/ws.py")), || unreachable!()).unwrap();
        assert_eq!(named, PathBuf::from("/x/ws.py"));
        let found = script_from(None, || Ok(PathBuf::from("/c"))).unwrap();
        assert_eq!(
            found,
            Path::new("/c").join("scripts").join("ws").join("ws.py")
        );
    }

    /// The variable that makes this test binary a workload for `run_within`'s tests
    /// (`run_within_workload`).
    const WORKLOAD: &str = "WS_TEST_RUN_WITHIN_WORKLOAD";

    /// This test binary again, as the workload `kind`, for `run_within_workload` alone.
    fn workload(kind: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "palette::catalog::tests::run_within_workload",
                "--nocapture",
                "--test-threads=1",
                "--quiet",
            ])
            .env(WORKLOAD, kind);
        command
    }

    /// Not a test of its own: the workload `run_within`'s tests start (this test binary,
    /// run again for this test alone with `WORKLOAD` set), each kind of which ends by itself
    /// within six seconds. Without `WORKLOAD`, nothing.
    #[test]
    fn run_within_workload() {
        use std::io::Write as _;
        let Ok(kind) = std::env::var(WORKLOAD) else {
            return;
        };
        let pause = || std::thread::sleep(Duration::from_secs(6));
        match kind.as_str() {
            "says" => {
                let _ = std::io::stdout().write_all(b"<out>");
                let _ = std::io::stderr().write_all(b"<err>");
            }
            "fails" => std::process::exit(3),
            "silent" => pause(),
            "floods" => {
                // More than a pipe holds, on each: read one after the other, this would stop.
                let _ = std::io::stderr().write_all(&vec![b'#'; 300_000]);
                let _ = std::io::stdout().write_all(&vec![b'#'; 300_000]);
            }
            "leaves-a-descendant" => {
                // The descendant (silent: six seconds) holds this one's output open.
                let _ = workload("silent")
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .spawn();
            }
            _ => std::process::exit(2),
        }
        let _ = std::io::stdout().flush();
        std::process::exit(0);
    }

    /// The pauses between `run_within`'s questions: short at first, never longer than 5 ms.
    /// (What that saves is measured, not tested: evidence, "The timed run's wait". This holds
    /// the schedule that saves it.)
    #[test]
    fn the_pauses_start_short_and_grow_to_five_milliseconds() {
        let mut pause = FIRST_PAUSE;
        let mut seen = vec![pause.as_micros()];
        for _ in 0..8 {
            pause = next_pause(pause);
            seen.push(pause.as_micros());
        }
        assert_eq!(seen, [100, 200, 400, 800, 1600, 3200, 5000, 5000, 5000]);
    }

    fn timed(kind: &str, limit: Duration) -> (Ran, Duration) {
        let started = Instant::now();
        let ran = run_within(workload(kind), "the workload", limit);
        (ran, started.elapsed())
    }

    /// `run_within` (the owner's decision 2 on #248 made its waiting prompt and changed
    /// nothing else): what a program said and how it ended, once it has ended, without
    /// waiting out the limit.
    #[test]
    fn a_program_that_ends_is_seen_ending_with_what_it_said() {
        let (ran, took) = timed("says", Duration::from_secs(20));
        assert_eq!(ran.code, 0, "{}", ran.err);
        // (The test harness's own first line comes before it.)
        assert!(ran.out.ends_with("<out>"), "{:?}", ran.out);
        assert!(ran.err.contains("<err>"), "{:?}", ran.err);
        assert!(took < Duration::from_secs(10), "{took:?}");
        let (ran, _) = timed("fails", Duration::from_secs(20));
        assert_eq!(ran.code, 3, "{}", ran.err);
    }

    #[test]
    fn a_silent_program_past_its_limit_is_stopped() {
        let (ran, took) = timed("silent", Duration::from_secs(1));
        assert_eq!(ran.code, 124);
        assert_eq!(ran.out, "");
        assert_eq!(ran.err, "timed out after 20s");
        assert!(
            took >= Duration::from_secs(1) && took < Duration::from_secs(4),
            "{took:?}"
        );
    }

    #[test]
    fn both_outputs_are_read_as_they_come() {
        let (ran, _) = timed("floods", Duration::from_secs(20));
        assert_eq!(ran.code, 0, "{}", ran.err.len());
        assert_eq!(ran.out.bytes().filter(|b| *b == b'#').count(), 300_000);
        assert_eq!(ran.err.bytes().filter(|b| *b == b'#').count(), 300_000);
    }

    /// A descendant that keeps the program's output open does not hold `run_within` past the
    /// limit: the program has ended, its output has not, and that is a timeout.
    #[test]
    fn a_descendant_holding_the_output_does_not_outlast_the_limit() {
        let (ran, took) = timed("leaves-a-descendant", Duration::from_secs(1));
        assert_eq!(ran.code, 124);
        assert!(
            took >= Duration::from_secs(1) && took < Duration::from_secs(4),
            "{took:?}"
        );
    }

    /// The end of a program's output is not its end: one that closes its output and goes on
    /// running is still running, and is stopped at the limit.
    #[cfg(unix)]
    #[test]
    fn a_program_that_closes_its_output_is_still_running() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exec >&- 2>&-; sleep 6"]);
        let started = Instant::now();
        let ran = run_within(command, "/bin/sh", Duration::from_secs(1));
        let took = started.elapsed();
        assert_eq!(ran.code, 124);
        assert!(
            took >= Duration::from_secs(1) && took < Duration::from_secs(4),
            "{took:?}"
        );
    }

    #[test]
    fn a_program_that_is_not_there_is_127() {
        let missing =
            std::env::temp_dir().join(format!("ws-test-no-such-program-{}", std::process::id()));
        assert!(!missing.exists());
        let program = missing.to_string_lossy().into_owned();
        let ran = run_within(Command::new(&missing), &program, Duration::from_secs(5));
        assert_eq!(ran.code, 127);
        assert_eq!(ran.out, "");
        if cfg!(unix) {
            assert_eq!(
                ran.err,
                format!("[Errno 2] No such file or directory: '{program}'")
            );
        } else {
            assert_eq!(
                ran.err,
                "[WinError 2] The system cannot find the file specified"
            );
        }
    }

    // Each expectation is what Python 3.14 gives: `str(Path(text))`.
    #[cfg(unix)]
    #[test]
    fn paths_are_tidied_as_python_tidies_them() {
        for (text, want) in [
            ("./foo/../bar//baz/", "foo/../bar/baz"),
            ("//x/y", "//x/y"),
            ("///x/y", "/x/y"),
            ("", "."),
            (".", "."),
            ("./", "."),
            ("a/./b", "a/b"),
            ("/a//b/", "/a/b"),
            ("./tasks/x", "tasks/x"),
            ("..", ".."),
            ("../a", "../a"),
        ] {
            assert_eq!(python_path(text), want, "{text:?}");
        }
    }

    // The reason taken from what mise wrote to stderr: the line that mentions trust, else
    // the first, read as Python reads it (`strip().splitlines()` after universal newlines).
    #[test]
    fn the_reason_is_the_trust_line_or_the_first_as_python_splits_lines() {
        let reason = |err: &str| {
            let lines = python_lines(err);
            lines
                .iter()
                .find(|line| line.to_lowercase().contains("trust"))
                .or(lines.first())
                .map_or("mise tasks failed".to_string(), |line| line.to_string())
        };
        for (err, want) in [
            (
                "progress\rmise ERROR not trusted\n",
                "mise ERROR not trusted",
            ),
            ("\x1f\nreal first", "real first"),
            ("a\r\nb trust\n", "b trust"),
            (" \n\n", "mise tasks failed"),
            ("one\x0btwo trust", "two trust"),
            ("x\u{2028}y", "x"),
            ("", "mise tasks failed"),
            ("only", "only"),
        ] {
            assert_eq!(reason(err), want, "{err:?}");
        }
    }
}
