//! Running one action: the only place a pick turns into a process, a line on the prompt, a
//! change of directory or a file being opened.
//!
//! The catalogue (`catalog.rs`) is a model for listing: it keeps an action with a fault so
//! that `ws help` and `ws actions` show what the Python showed, and neither a problem line
//! nor the absence of one says an action may be run. So nothing here runs an `Action`. An
//! action is first made into a `Plan` by `validate`, which refuses, with a reason that is a
//! value and not a message to be read back, anything it cannot run exactly as written; only
//! a `Plan` is carried out, and a refusal happens before anything else does: no process is
//! started, nothing is written to the prompt or the hand-back file, no picker is opened.
//!
//! Who asks before a `change`, for every runner (`confirmation`):
//!
//! | Runner | A `change` action | Why |
//! |---|---|---|
//! | `run`, `task` | the command is printed and ws asks | nothing else stands between the pick and the process |
//! | `ws` naming `apply` or `reconcile`, with no word that answers yes for the person (`--yes`, `-y`, or a shortening) | that command asks | each has its own review of what would be lost; asking here too would ask twice |
//! | `ws` naming anything else, or those two with such a word | the command is printed and ws asks | the command runs at once (`ws update`, `ws services`, `ws reconcile --apply x --yes`) |
//! | `insert` | the person, at their prompt | the text is put on the prompt, or printed; nothing runs until they press Enter |
//! | `cd`, `edit`, `doc`, `text` | (refused: `validate` does not make a plan of a `change` with one of these) | none of them is asked about, so none may claim to change anything; the catalogue has no such action |
//!
//! The Python asked only for `run` and `task`: its `ws` branch returned before the question,
//! so `wsu-windows` (`ws update`) and `services` ran unasked while `wsu-linux` (the same
//! update, as a task) asked. That is the one change of behaviour here.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

use super::catalog::{Action, KINDS, Origin, Places, current_shell, python_path, say};
use crate::core::{paths, process, term};
use crate::dotfiles::store;
use crate::ui::{self, Fzf, Row};

/// The shells whose `ws` function can put a line on the prompt.
pub const INSERT_SHELLS: [&str; 3] = ["zsh", "bash", "nu"];

/// The `ws` commands that ask for themselves before they change anything.
const ASK_THEMSELVES: [&str; 2] = ["apply", "reconcile"];

/// The one picker an action can ask for.
const DOTFILE_TARGETS: &str = "dotfile-targets";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Change,
    Open,
    Info,
}

/// Who asks the person before the action does what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// Nobody: there is nothing to ask about.
    NotNeeded,
    /// ws prints the command and asks.
    Here,
    /// The `ws` command that is run asks.
    TheCommand,
    /// The person, by pressing Enter on the line put on their prompt (or by typing what was
    /// printed).
    AtThePrompt,
}

/// What a validated action does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Print these lines.
    Text(Vec<String>),
    /// Run this `ws` command: the first word is a command this program runs.
    Ws(Vec<String>),
    /// Put this on the prompt (or print it).
    Insert(String),
    /// Change the shell to this directory, which exists.
    Cd(String),
    /// Open this file in the editor.
    Edit(PathBuf),
    /// Show this file of the checkout, or one section of it.
    Doc(Doc),
    /// Start this program. Each word is filled in but for where the picked value goes.
    Process {
        words: Vec<Word>,
        cwd: Option<PathBuf>,
        pick: bool,
    },
}

/// One word of a command: its text, and the places in it where the picked value goes. The
/// value is put in those places only: text that came from a directory's name or from the
/// action is never read again for `{arg}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word(Vec<Part>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Arg,
}

impl Word {
    fn literal(text: &str) -> Word {
        Word(vec![Part::Text(text.to_string())])
    }

    fn has_arg(&self) -> bool {
        self.0.contains(&Part::Arg)
    }

    /// The word, the picked value put in.
    fn with(&self, arg: &str) -> String {
        self.0
            .iter()
            .map(|part| match part {
                Part::Text(text) => text.as_str(),
                Part::Arg => arg,
            })
            .collect()
    }

    /// Whether any of its own text (not what will be picked) satisfies `test`.
    fn text_has(&self, test: impl Fn(char) -> bool) -> bool {
        self.0
            .iter()
            .any(|part| matches!(part, Part::Text(text) if text.chars().any(&test)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    /// The file, where it really is: inside the checkout.
    pub file: PathBuf,
    /// Its name as the action wrote it.
    pub name: String,
    pub heading: String,
    /// The whole of what the action wrote: `name#heading`.
    pub spec: String,
}

/// An action that may be carried out. Made only by `validate`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub kind: Kind,
    pub step: Step,
    pub confirmation: Confirmation,
}

/// Why an action is not run. Each is a decision made from the action's own fields; none is
/// read back out of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoId,
    /// A curated action under an id of the form mise's tasks are listed under.
    ReservedId,
    /// The id names this many actions among the curated and the discovered together.
    AmbiguousId(usize),
    UnknownKind(String),
    NoRunner,
    SeveralRunners(Vec<&'static str>),
    /// `change` on a runner that changes nothing ws could ask about first.
    ChangeNotAskedAbout(&'static str),
    /// A field the action's runner does not use, which would be ignored without a word.
    UnusedField {
        field: &'static str,
        runner: &'static str,
    },
    UnknownPicker(String),
    /// `pick` asks for something that no word of `run` then uses.
    PickNotUsed,
    /// `{arg}` with no `pick` to give it a value.
    ArgWithoutPick,
    /// A `{name}` this program does not fill in.
    UnknownPlaceholder(String),
    /// `{home}`, `{repo}` or `{state}` where this host has no such directory to name.
    NoPlace(&'static str),
    NothingToRun,
    /// A word a program cannot be given (a NUL), or an empty name for the program itself.
    BadWord(String),
    /// A task mise did not name as text: the name listed is a conversion for display.
    TaskNotNamed,
    BadTaskName(String),
    BadDirectory {
        path: String,
        why: &'static str,
    },
    /// Not a command of this program: run as one, the words would be the palette's search.
    NotACommand(String),
    /// Text that cannot go on a prompt or into the hand-back file as one line.
    BadHandBack(&'static str),
    BadFile {
        path: String,
        why: String,
    },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NoId => write!(f, "it has no id"),
            Refusal::ReservedId => write!(
                f,
                "its id begins `task:` or `project:`, which are the ids of mise's own tasks"
            ),
            Refusal::AmbiguousId(count) => {
                write!(
                    f,
                    "{count} actions have this id, and only one could be meant"
                )
            }
            Refusal::UnknownKind(kind) => write!(
                f,
                "its kind {kind:?} is not one of {}, and the kind decides whether to ask first",
                KINDS.join(", ")
            ),
            Refusal::NoRunner => write!(f, "it has nothing to run"),
            Refusal::ChangeNotAskedAbout(runner) => write!(
                f,
                "its kind is `change`, and a `{runner}` action is never asked about: it is \
                 `open`, `read` or `info`, or it is a `run`, `task`, `ws` or `insert` action"
            ),
            Refusal::SeveralRunners(runners) => {
                write!(
                    f,
                    "it has more than one thing to run ({})",
                    runners.join(", ")
                )
            }
            Refusal::UnusedField { field, runner } => {
                write!(f, "`{field}` means nothing to a `{runner}` action")
            }
            Refusal::UnknownPicker(pick) => write!(f, "there is no picker {pick:?}"),
            Refusal::PickNotUsed => write!(
                f,
                "`pick` asks for something no word of `run` uses ({{arg}})"
            ),
            Refusal::ArgWithoutPick => write!(f, "{{arg}} has no `pick` to give it a value"),
            Refusal::UnknownPlaceholder(name) => {
                write!(f, "{{{name}}} is not something ws fills in")
            }
            Refusal::NoPlace(name) => write!(f, "{{{name}}} cannot be filled in on this host"),
            Refusal::NothingToRun => write!(f, "nothing to run"),
            Refusal::BadWord(why) => write!(f, "{why}"),
            Refusal::TaskNotNamed => write!(
                f,
                "mise did not give this task's name as text, so there is no task to ask it for"
            ),
            Refusal::BadTaskName(why) => write!(f, "its task name {why}"),
            Refusal::BadDirectory { path, why } => write!(f, "{path:?} {why}"),
            Refusal::NotACommand(word) => write!(f, "`ws {word}` is not a ws command"),
            Refusal::BadHandBack(what) => {
                write!(
                    f,
                    "{what} holds a control character, and must be one plain line"
                )
            }
            Refusal::BadFile { path, why } => write!(f, "{path:?} {why}"),
        }
    }
}

fn kind_of(text: &str) -> Option<Kind> {
    match text {
        "read" => Some(Kind::Read),
        "change" => Some(Kind::Change),
        "open" => Some(Kind::Open),
        "info" => Some(Kind::Info),
        _ => None,
    }
}

/// Who asks, for this kind of action and what it does. The whole rule is here.
pub fn confirmation(kind: Kind, step: &Step) -> Confirmation {
    match step {
        Step::Insert(_) => Confirmation::AtThePrompt,
        Step::Process { .. } if kind == Kind::Change => Confirmation::Here,
        Step::Ws(words) if kind == Kind::Change => {
            let asks_itself = words
                .first()
                .is_some_and(|word| ASK_THEMSELVES.contains(&word.as_str()));
            // A word that answers the command's own question for the person (`--yes`, a
            // shortening of it, `-y`) leaves nobody asking: then it is asked here.
            let answered = words
                .iter()
                .skip(1)
                .any(|word| word.starts_with("--y") || word.starts_with("-y"));
            if asks_itself && !answered {
                Confirmation::TheCommand
            } else {
                Confirmation::Here
            }
        }
        _ => Confirmation::NotNeeded,
    }
}

/// The `{name}` placeholders in a word, in order: a name is a letter or `_`, then letters,
/// digits and `_`. Braces around anything else are the word's own.
fn placeholders(word: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = word[from..].find('{').map(|at| at + from) {
        let rest = &word[open + 1..];
        let name_len = rest
            .char_indices()
            .find(|(at, c)| {
                !(c.is_ascii_alphabetic() || *c == '_' || (*at > 0 && c.is_ascii_digit()))
            })
            .map_or(rest.len(), |(at, _)| at);
        if name_len > 0 && rest[name_len..].starts_with('}') {
            found.push((open..open + name_len + 2, &rest[..name_len]));
            from = open + name_len + 2;
        } else {
            from = open + 1;
        }
    }
    found
}

/// `word` with its placeholders filled in, each once and from the left: what a directory's
/// own name holds is never read as another placeholder. `{arg}` becomes the place where the
/// picked value goes (`arg_allowed`), or is refused.
fn fill(word: &str, places: &Places, arg_allowed: bool) -> Result<Word, Refusal> {
    let mut parts = Vec::new();
    let mut at = 0;
    let text = |parts: &mut Vec<Part>, text: &str| {
        if !text.is_empty() {
            parts.push(Part::Text(text.to_string()));
        }
    };
    for (range, name) in placeholders(word) {
        text(&mut parts, &word[at..range.start]);
        let place = |value: &str, name: &'static str| {
            if value.is_empty() {
                Err(Refusal::NoPlace(name))
            } else {
                Ok(value.to_string())
            }
        };
        match name {
            "home" => text(&mut parts, &place(&places.home, "home")?),
            "repo" => text(&mut parts, &place(&places.repo, "repo")?),
            "state" => text(&mut parts, &place(&places.state, "state")?),
            "arg" if !arg_allowed => return Err(Refusal::ArgWithoutPick),
            "arg" => parts.push(Part::Arg),
            other => return Err(Refusal::UnknownPlaceholder(other.to_string())),
        }
        at = range.end;
    }
    text(&mut parts, &word[at..]);
    Ok(Word(parts))
}

use crate::core::handback::{hand_back, has_control};

/// A directory an action names: absolute, and there.
fn directory(path: &str) -> Result<PathBuf, Refusal> {
    let bad = |why| Refusal::BadDirectory {
        path: path.to_string(),
        why,
    };
    if has_control(path) {
        return Err(bad("holds a control character"));
    }
    let dir = Path::new(path);
    if !dir.is_absolute() {
        return Err(bad("is not an absolute path"));
    }
    if !dir.is_dir() {
        return Err(bad("is not a directory"));
    }
    Ok(dir.to_path_buf())
}

/// The fields that mean something only to some runners. Set on an action whose runner does
/// not read them, they would be dropped without a word.
fn unused_field(action: &Action, runner: &'static str) -> Option<&'static str> {
    if !action.pick.is_empty() && runner != "run" {
        return Some("pick");
    }
    if !action.task_args.is_empty() && runner != "task" {
        return Some("task_args");
    }
    if !action.cwd.is_empty() && !matches!(runner, "run" | "task") {
        return Some("cwd");
    }
    None
}

/// The plan for running `action`, or why it is not run. `all` is every action there is to
/// choose from, curated and discovered: the id must name exactly one of them. Nothing is
/// started, written or asked here.
pub fn validate(action: &Action, all: &[Action], places: &Places) -> Result<Plan, Refusal> {
    if action.id.is_empty() {
        return Err(Refusal::NoId);
    }
    // mise's tasks are listed under `task:<name>` and `project:<name>`. A curated action
    // may not take such an id: then no listing of tasks, made or not, can collide with one.
    if action.origin == Origin::Curated
        && (action.id.starts_with("task:") || action.id.starts_with("project:"))
    {
        return Err(Refusal::ReservedId);
    }
    let same = all.iter().filter(|other| other.id == action.id).count();
    if same != 1 {
        return Err(Refusal::AmbiguousId(same));
    }
    let kind = kind_of(&action.kind).ok_or_else(|| Refusal::UnknownKind(action.kind.clone()))?;
    let runner = match action.runners().as_slice() {
        [] => return Err(Refusal::NoRunner),
        [one] => *one,
        several => return Err(Refusal::SeveralRunners(several.to_vec())),
    };
    // A `change` is asked about before it happens. These four runners are not asked about
    // (the shell changes directory, an editor or a viewer opens, text is printed), so an
    // action that says it changes things cannot be one of them: it would run unasked.
    if kind == Kind::Change && matches!(runner, "cd" | "edit" | "doc" | "text") {
        return Err(Refusal::ChangeNotAskedAbout(runner));
    }
    if let Some(field) = unused_field(action, runner) {
        return Err(Refusal::UnusedField { field, runner });
    }
    let step = match runner {
        "text" => Step::Text(action.text.clone()),
        "insert" => {
            if has_control(&action.insert) {
                return Err(Refusal::BadHandBack("the line for the prompt"));
            }
            Step::Insert(action.insert.clone())
        }
        "ws" => {
            let command = &action.ws[0];
            if !crate::cli::NATIVE.contains(&command.as_str()) {
                return Err(Refusal::NotACommand(command.clone()));
            }
            for word in &action.ws {
                // A `ws` action's words are passed as they are: a placeholder would be too.
                if let Some((_, name)) = placeholders(word).first() {
                    return Err(Refusal::UnknownPlaceholder(name.to_string()));
                }
                if has_control(word) {
                    return Err(Refusal::BadWord(
                        "a word holds a control character".to_string(),
                    ));
                }
            }
            Step::Ws(action.ws.clone())
        }
        "cd" => {
            let target = fill(&action.cd, places, false)?.with("");
            directory(&target)?;
            Step::Cd(target)
        }
        "edit" => {
            // As the Python names a file: `//`, `/./` and a trailing separator tidied.
            let target = python_path(&fill(&action.edit, places, false)?.with(""));
            let bad = |why: &str| Refusal::BadFile {
                path: target.clone(),
                why: why.to_string(),
            };
            let file = Path::new(&target);
            if has_control(&target) {
                return Err(bad("holds a control character"));
            }
            if !file.is_absolute() {
                return Err(bad("is not an absolute path"));
            }
            if file
                .components()
                .any(|part| matches!(part, Component::ParentDir))
            {
                return Err(bad("leaves the directory it names (`..`)"));
            }
            if file.is_dir() {
                return Err(bad("is a directory, not a file"));
            }
            Step::Edit(file.to_path_buf())
        }
        "doc" => Step::Doc(document(&action.doc, places)?),
        _ => {
            // `run` and `task`: a program and its arguments.
            let picks = !action.pick.is_empty();
            if picks && action.pick != DOTFILE_TARGETS {
                return Err(Refusal::UnknownPicker(action.pick.clone()));
            }
            let base: Vec<String> = if runner == "task" {
                match action.origin {
                    Origin::Task { named: false } => return Err(Refusal::TaskNotNamed),
                    Origin::Notice => return Err(Refusal::NothingToRun),
                    Origin::Task { named: true } | Origin::Curated => {}
                }
                let name = &action.task;
                if name.starts_with('-') {
                    return Err(Refusal::BadTaskName(
                        "begins with `-`, which mise would read as an option".to_string(),
                    ));
                }
                if has_control(name) {
                    return Err(Refusal::BadTaskName(
                        "holds a control character".to_string(),
                    ));
                }
                if action.cwd.is_empty() {
                    if places.home.is_empty() {
                        return Err(Refusal::NoPlace("home"));
                    }
                    let mut words =
                        vec!["mise".to_string(), "-C".to_string(), "{home}".to_string()];
                    words.push("run".to_string());
                    words.push(name.clone());
                    words.extend(action.task_args.iter().cloned());
                    words
                } else if !action.task_args.is_empty() {
                    // A task run in a directory of its own is `mise run <task>` there, and
                    // the arguments would be left out.
                    return Err(Refusal::UnusedField {
                        field: "task_args",
                        runner: "task (with cwd)",
                    });
                } else {
                    vec!["mise".to_string(), "run".to_string(), name.clone()]
                }
            } else {
                action.run.clone()
            };
            if base.is_empty() {
                return Err(Refusal::NothingToRun);
            }
            let mut words = Vec::new();
            for (n, word) in base.iter().enumerate() {
                // The task's own name is a name, not a pattern: it is passed as mise gave it.
                let literal = runner == "task" && n == base.len() - action.task_args.len() - 1;
                let filled = if literal {
                    Word::literal(word)
                } else {
                    fill(word, places, picks)?
                };
                // What is shown at the question is these words: none may be able to
                // repaint the line it is shown on, and none can hold a NUL.
                if filled.text_has(char::is_control) {
                    return Err(Refusal::BadWord(
                        "a word holds a control character".to_string(),
                    ));
                }
                words.push(filled);
            }
            if words[0].has_arg() {
                return Err(Refusal::BadWord(
                    "the program itself would be whatever is picked".to_string(),
                ));
            }
            if words[0].with("").is_empty() {
                return Err(Refusal::BadWord("the program's name is empty".to_string()));
            }
            if picks && !words.iter().any(Word::has_arg) {
                return Err(Refusal::PickNotUsed);
            }
            let cwd = if action.cwd.is_empty() {
                None
            } else {
                Some(directory(&action.cwd)?)
            };
            Step::Process {
                words,
                cwd,
                pick: picks,
            }
        }
    };
    Ok(Plan {
        id: action.id.clone(),
        kind,
        confirmation: confirmation(kind, &step),
        step,
    })
}

/// `name#heading`, a file of the checkout: named by a path that stays inside it, and really
/// inside it once links are followed.
fn document(spec: &str, places: &Places) -> Result<Doc, Refusal> {
    let (name, heading) = spec.split_once('#').unwrap_or((spec, ""));
    let bad = |why: String| Refusal::BadFile {
        path: name.to_string(),
        why,
    };
    if places.repo.is_empty() {
        return Err(Refusal::NoPlace("repo"));
    }
    let plain = !name.is_empty()
        && !has_control(name)
        && Path::new(name)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !plain {
        return Err(bad("is not the name of a file in the checkout".to_string()));
    }
    let repo = Path::new(&places.repo).canonicalize().map_err(|error| {
        bad(format!(
            "cannot be looked for: the checkout cannot be read ({error})"
        ))
    })?;
    let file = repo
        .join(name)
        .canonicalize()
        .map_err(|error| bad(format!("cannot be read: {error}")))?;
    if !file.starts_with(&repo) {
        return Err(bad("leads outside the checkout".to_string()));
    }
    if !file.is_file() {
        return Err(bad("is not a file".to_string()));
    }
    Ok(Doc {
        file,
        name: name.to_string(),
        heading: heading.to_string(),
        spec: spec.to_string(),
    })
}

impl Plan {
    /// The program and arguments of a `Process` step, the picked value put in.
    fn argv(&self, arg: &str) -> Vec<String> {
        match &self.step {
            Step::Process { words, .. } => words.iter().map(|word| word.with(arg)).collect(),
            _ => Vec::new(),
        }
    }

    /// What will be done, as a person would type it: the words and the directory are the
    /// ones used, not a second rendering of the action. `<what is picked>` stands for a
    /// value not chosen yet.
    pub fn shown(&self, arg: Option<&str>) -> String {
        match &self.step {
            Step::Process { cwd, .. } => {
                let argv = self.argv(arg.unwrap_or(&format!("<{DOTFILE_TARGETS}>")));
                let command = process::shell_join(&argv);
                match cwd {
                    Some(dir) => format!(
                        "cd {} && {command}",
                        process::shell_join(&[dir.to_string_lossy()])
                    ),
                    None => command,
                }
            }
            Step::Ws(words) => {
                let mut argv = vec!["ws".to_string()];
                argv.extend(words.iter().cloned());
                process::shell_join(&argv)
            }
            Step::Insert(text) => text.clone(),
            Step::Cd(target) => process::shell_join(&["cd", target]),
            Step::Edit(file) => {
                process::shell_join(&ui::editor_argv(std::slice::from_ref(file), None))
            }
            Step::Doc(doc) => format!("show {}", doc.spec),
            Step::Text(_) => String::new(),
        }
    }
}

/// A dotfile target as `mise dot edit` can be given it: text that is one plain word of a
/// command line and cannot be read as an option.
fn usable_target(target: &str) -> bool {
    !target.is_empty() && !target.starts_with('-') && !has_control(target)
}

/// The targets mise manages, each with what to show beside it.
fn dotfile_targets() -> Option<Vec<(String, String)>> {
    let argv = process::mise_argv(["dot", "status", "--json"]).ok()?;
    let (program, rest) = argv.split_first()?;
    let mut command = Command::new(program);
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        command.env_remove(name);
    }
    let out = command
        .args(rest)
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    // A list from a mise that failed is not a list to run anything from, whatever it
    // printed on the way.
    if !out.status.success() {
        term::warn("mise could not list the dotfile targets, so there is none to pick");
        return None;
    }
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let files = doc.get("files")?.as_array()?;
    let text = |file: &serde_json::Value, key: &str| {
        file.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    Some(
        files
            .iter()
            .filter_map(|file| {
                let target = file.get("target")?.as_str().filter(|t| !t.is_empty())?;
                Some((
                    target.to_string(),
                    format!("{} {}", text(file, "mode"), text(file, "state")),
                ))
            })
            .collect(),
    )
}

/// Ask which dotfile: one of the targets mise lists, or nothing. The answer is one of the
/// rows offered, by its number; what a picker prints is never taken as a target.
fn pick_target() -> Option<String> {
    let listed = dotfile_targets()?;
    let targets: Vec<&(String, String)> = listed
        .iter()
        .filter(|(target, _)| usable_target(target))
        .collect();
    if targets.len() != listed.len() {
        term::warn(&format!(
            "{} target(s) mise listed cannot be given to a command as they are, and are not offered",
            listed.len() - targets.len()
        ));
    }
    let color = term::color_on_stdout();
    let rows: Vec<String> = targets
        .iter()
        .map(|(target, state)| format!("{target}  {}", term::paint(state, "2", color)))
        .collect();
    let how = Fzf {
        prompt: "dotfile>",
        preview_window: "right,60%,wrap",
        ..Fzf::default()
    };
    match ui::fzf_row(&rows, &how) {
        Row::Chosen(n) => Some(targets[n].0.clone()),
        Row::Nothing => None,
        Row::NotOffered(what) => {
            term::fail(&format!(
                "the picker answered {what:?}, which is not one of the targets it was given"
            ));
            None
        }
    }
}

/// What came of asking.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Yes,
    No,
    /// The command or the question could not be put in front of the person.
    NotShown(String),
}

/// Show the command and ask, on `out`, and read the answer with `reply`. A yes is a yes to
/// what was shown: so unless the command and the question were written and flushed, there
/// is no question, `reply` is not read and nothing is agreed to. (Other output of this
/// program is best effort; this is not.) `at_a_terminal`: with nobody to ask, the command
/// is shown and the answer is no.
fn ask(
    shown: &str,
    out: &mut dyn Write,
    at_a_terminal: bool,
    reply: impl FnOnce() -> Option<String>,
) -> Answer {
    let failed = |error: std::io::Error| Answer::NotShown(error.to_string());
    if let Err(error) = writeln!(out, "{shown}").and_then(|()| out.flush()) {
        return failed(error);
    }
    if !at_a_terminal {
        return Answer::No;
    }
    if let Err(error) = write!(out, "Run it? [y/N] ").and_then(|()| out.flush()) {
        return failed(error);
    }
    match reply() {
        Some(answer) if answer.trim().to_lowercase().starts_with('y') => Answer::Yes,
        Some(_) => Answer::No,
        None => {
            // The end of input (Ctrl-D): the line is ended for what follows.
            let _ = writeln!(out);
            Answer::No
        }
    }
}

/// A line typed at the terminal; `None` at the end of input or when it cannot be read.
fn typed() -> Option<String> {
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(read) if read > 0 => Some(line),
        _ => None,
    }
}

/// Show the command and ask. `Ok(true)` to go on, `Ok(false)` when the answer was no
/// (said), `Err` with the exit status when the question could not be asked at all.
fn agreed(shown: &str) -> Result<bool, ExitCode> {
    let line = term::paint(&format!("$ {shown}"), "1", term::color_on_stdout());
    let answer = ask(
        &line,
        &mut std::io::stdout().lock(),
        term::interactive(),
        typed,
    );
    match answer {
        Answer::Yes => Ok(true),
        Answer::No => {
            say("cancelled: nothing ran");
            Ok(false)
        }
        Answer::NotShown(why) => {
            term::fail(&format!(
                "the command could not be shown and asked about ({why}): nothing ran"
            ));
            Err(ExitCode::FAILURE)
        }
    }
}

/// Validate `action` and carry it out. `all` is everything it was chosen from.
pub fn run(action: &Action, all: &[Action]) -> ExitCode {
    let places = Places::here();
    match validate(action, all, &places) {
        // (Text of a home whose path is not UTF-8 names another directory: for an editor, for `cd` and for mise.)
        Ok(_) if paths::home_string().is_err() && store::refuses("not run") => ExitCode::FAILURE,
        Ok(plan) => carry_out(&plan),
        Err(refusal) => {
            term::fail(&format!("{}: not run: {refusal}", shown_id(&action.id)));
            ExitCode::FAILURE
        }
    }
}

fn shown_id(id: &str) -> String {
    if id.is_empty() {
        "(an action with no id)".to_string()
    } else {
        id.chars().filter(|c| !c.is_control()).collect()
    }
}

/// Whether this is mise asked to change a managed dotfile or its source.
fn changes_dotfiles(argv: &[String]) -> bool {
    let is_it = |two: &[String]| two[0] == "dot" && ["add", "edit", "apply"].contains(&&*two[1]);
    argv.windows(2).any(is_it)
}

fn carry_out(plan: &Plan) -> ExitCode {
    let color = term::color_on_stdout();
    match &plan.step {
        Step::Text(lines) => {
            let mut text = lines.join("\n");
            text.push('\n');
            super::catalog::write_out(&text)
        }
        Step::Ws(words) => {
            if plan.confirmation == Confirmation::Here {
                match agreed(&plan.shown(None)) {
                    Ok(true) => {}
                    Ok(false) => return ExitCode::SUCCESS,
                    Err(code) => return code,
                }
            }
            let _ = std::io::stdout().flush();
            crate::cli::main(words.iter().map(OsString::from).collect())
        }
        Step::Insert(text) => {
            let can = INSERT_SHELLS.contains(&current_shell().as_str());
            match if can {
                hand_back("insert", text)
            } else {
                Ok(false)
            } {
                Ok(true) => {}
                Ok(false) => say(&format!("Run: {text}")),
                Err(error) => return not_handed_back(&error),
            }
            ExitCode::SUCCESS
        }
        Step::Cd(target) => {
            match hand_back("cd", target) {
                Ok(true) => {}
                Ok(false) => say(&format!("cd {}", process::shell_join(&[target]))),
                Err(error) => return not_handed_back(&error),
            }
            ExitCode::SUCCESS
        }
        Step::Edit(file) => match ui::edit(std::slice::from_ref(file), None) {
            Some(status) => process::exit_code(status),
            None => ExitCode::from(process::NOT_FOUND),
        },
        Step::Doc(doc) => super::docs::show(doc),
        Step::Process { cwd, pick, .. } => {
            let arg = if *pick {
                match pick_target() {
                    Some(target) => target,
                    None => {
                        say("cancelled: nothing ran");
                        return ExitCode::SUCCESS;
                    }
                }
            } else {
                String::new()
            };
            let argv = plan.argv(&arg);
            let shown = plan.shown(Some(&arg));
            if plan.confirmation == Confirmation::Here {
                match agreed(&shown) {
                    Ok(true) => {}
                    Ok(false) => return ExitCode::SUCCESS,
                    Err(code) => return code,
                }
            } else {
                say(&term::paint(&format!("$ {shown}"), "2", color));
            }
            // Right before it is started: a person may have taken their time over the question.
            if changes_dotfiles(&argv) && store::refuses("nothing was changed") {
                return ExitCode::FAILURE;
            }
            let mut command = Command::new(&argv[0]);
            command.args(&argv[1..]);
            if let Some(dir) = cwd {
                command.current_dir(dir);
            }
            // What is run inherits nothing of the old hand-off (legacy sanitisation).
            for name in crate::core::process::LEGACY_HAND_OFF_ENV {
                command.env_remove(name);
            }
            let _ = std::io::stdout().flush();
            process::hand_over(command, Path::new(&argv[0]))
        }
    }
}

fn not_handed_back(error: &std::io::Error) -> ExitCode {
    term::fail(&format!(
        "could not tell the shell what to do (the file WS_OUT names could not be written: {error})"
    ));
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changes_a_dotfile_is_known_by_its_words() {
        let is_one = |words: &str| {
            let argv: Vec<String> = words.split(' ').map(str::to_string).collect();
            changes_dotfiles(&argv)
        };
        for words in [
            "mise -C /h dot apply",
            "mise dot edit ~/.rc",
            "mise -C /h dot add --changed",
        ] {
            assert!(is_one(words), "{words}");
        }
        for words in [
            "mise -C /h dot status",
            "mise dot diff",
            "mise run lint",
            "dot",
            "git add dot",
        ] {
            assert!(!is_one(words), "{words}");
        }
    }

    fn places() -> Places {
        let here = std::env::temp_dir().to_string_lossy().into_owned();
        Places {
            home: here.clone(),
            repo: here.clone(),
            state: here,
        }
    }

    fn action(change: impl FnOnce(&mut Action)) -> Action {
        let mut action = Action {
            id: "t".to_string(),
            title: "t".to_string(),
            kind: "open".to_string(),
            group: "tasks".to_string(),
            ..Action::default()
        };
        change(&mut action);
        action
    }

    fn judged(action: &Action) -> Result<Plan, Refusal> {
        validate(action, std::slice::from_ref(action), &places())
    }

    fn words(of: &[&str]) -> Vec<String> {
        of.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn placeholders_are_names_in_braces_and_nothing_else_is() {
        let names = |word: &str| -> Vec<String> {
            placeholders(word)
                .iter()
                .map(|(_, name)| name.to_string())
                .collect()
        };
        assert_eq!(names("{home}/x/{arg}"), ["home", "arg"]);
        assert_eq!(names("{print $1}"), Vec::<String>::new());
        assert_eq!(names("{}"), Vec::<String>::new());
        assert_eq!(names("{1a}"), Vec::<String>::new());
        assert_eq!(names("{a,b}"), Vec::<String>::new());
        assert_eq!(names("{{home}}"), ["home"]);
        assert_eq!(names("{a1_b}"), ["a1_b"]);
        assert_eq!(names("{home"), Vec::<String>::new());
    }

    #[test]
    fn a_place_is_filled_once_and_what_it_holds_is_not_read_again() {
        let places = Places {
            home: "/h/{repo}".to_string(),
            repo: "/r".to_string(),
            state: "/s".to_string(),
        };
        let filled = |word: &str, arg: &str| fill(word, &places, true).unwrap().with(arg);
        assert_eq!(filled("{home}/x", ""), "/h/{repo}/x");
        assert_eq!(filled("{repo}{state}", ""), "/r/s");
        assert_eq!(filled("a {arg} b", "X"), "a X b");
        // The picked value goes where the action wrote {arg}, and nowhere else: not into a
        // directory whose own name holds those five characters, and it is not read again.
        let odd = Places {
            home: "/h{arg}".to_string(),
            repo: "/r".to_string(),
            state: "/s".to_string(),
        };
        let word = fill("{home}/{arg}", &odd, true).unwrap();
        assert_eq!(word.with("~/.zshrc"), "/h{arg}/~/.zshrc");
        assert_eq!(word.with("{home}{arg}"), "/h{arg}/{home}{arg}");
        assert!(!fill("{home}", &odd, true).unwrap().has_arg());
    }

    #[test]
    fn a_well_formed_action_of_each_runner_is_a_plan() {
        let home = places().home;
        let run = judged(&action(|a| {
            a.run = words(&["prog", "{home}/f", ""]);
            a.kind = "change".to_string();
        }))
        .unwrap();
        assert_eq!(run.argv(""), ["prog", &format!("{home}/f"), ""]);
        assert!(matches!(
            run.step,
            Step::Process {
                cwd: None,
                pick: false,
                ..
            }
        ));
        assert_eq!(run.confirmation, Confirmation::Here);
        let task = judged(&action(|a| {
            a.task = "build {home}".to_string();
            a.task_args = words(&["--x", "{repo}"]);
        }))
        .unwrap();
        // The task's name is passed as it is; its arguments are filled in.
        assert_eq!(
            task.argv(""),
            ["mise", "-C", &home, "run", "build {home}", "--x", &home]
        );
        assert_eq!(
            judged(&action(|a| a.text = words(&["x"])))
                .unwrap()
                .confirmation,
            Confirmation::NotNeeded
        );
        assert_eq!(
            judged(&action(|a| a.insert = "wsa".to_string()))
                .unwrap()
                .confirmation,
            Confirmation::AtThePrompt
        );
        assert_eq!(
            judged(&action(|a| a.cd = "{home}".to_string()))
                .unwrap()
                .step,
            Step::Cd(home.clone())
        );
        assert!(matches!(
            judged(&action(|a| a.edit = "{home}/no such file".to_string()))
                .unwrap()
                .step,
            Step::Edit(_)
        ));
    }

    #[test]
    fn who_asks_is_decided_by_the_runner_and_the_kind() {
        let ws = |command: &str, kind: &str| {
            judged(&action(|a| {
                a.ws = words(&[command]);
                a.kind = kind.to_string();
            }))
            .unwrap()
            .confirmation
        };
        assert_eq!(ws("apply", "change"), Confirmation::TheCommand);
        assert_eq!(ws("reconcile", "change"), Confirmation::TheCommand);
        assert_eq!(ws("update", "change"), Confirmation::Here);
        assert_eq!(ws("services", "change"), Confirmation::Here);
        // A word that answers the command's own question leaves it to be asked here.
        let with = |rest: &[&str]| {
            judged(&action(|a| {
                a.ws = words(rest);
                a.kind = "change".to_string();
            }))
            .unwrap()
            .confirmation
        };
        assert_eq!(
            with(&["reconcile", "--apply", "~/.zshrc"]),
            Confirmation::TheCommand
        );
        for answered in [
            &["reconcile", "--apply", "~/.zshrc", "--yes"][..],
            &["reconcile", "--yes", "--list"],
            &["reconcile", "--y"],
            &["reconcile", "--ye"],
            &["apply", "-y"],
            &["apply", "--yes"],
        ] {
            assert_eq!(with(answered), Confirmation::Here, "{answered:?}");
        }
        assert_eq!(ws("update", "read"), Confirmation::NotNeeded);
        assert_eq!(ws("open", "open"), Confirmation::NotNeeded);
        let run = |kind: &str| {
            judged(&action(|a| {
                a.run = words(&["x"]);
                a.kind = kind.to_string();
            }))
            .unwrap()
            .confirmation
        };
        assert_eq!(run("change"), Confirmation::Here);
        for kind in ["read", "open", "info"] {
            assert_eq!(run(kind), Confirmation::NotNeeded);
        }
    }

    #[test]
    fn what_is_malformed_or_ambiguous_is_refused() {
        let refused = |change: fn(&mut Action)| judged(&action(change)).unwrap_err();
        assert_eq!(refused(|a| a.id.clear()), Refusal::NoId);
        assert_eq!(refused(|_| {}), Refusal::NoRunner);
        assert_eq!(
            refused(|a| {
                a.run = vec!["x".to_string()];
                a.insert = "y".to_string();
            }),
            Refusal::SeveralRunners(vec!["run", "insert"])
        );
        for kind in ["", "Change", "write", "change "] {
            let bad = action(|a| {
                a.run = vec!["x".to_string()];
                a.kind = kind.to_string();
            });
            assert_eq!(
                judged(&bad).unwrap_err(),
                Refusal::UnknownKind(kind.to_string())
            );
        }
        assert_eq!(
            refused(|a| {
                a.task = "t".to_string();
                a.pick = "dotfile-targets".to_string();
            }),
            Refusal::UnusedField {
                field: "pick",
                runner: "task"
            }
        );
        assert_eq!(
            refused(|a| {
                a.run = vec!["x".to_string(), "{arg}".to_string()];
                a.pick = "anything".to_string();
            }),
            Refusal::UnknownPicker("anything".to_string())
        );
        assert_eq!(
            refused(|a| {
                a.run = vec!["x".to_string()];
                a.pick = "dotfile-targets".to_string();
            }),
            Refusal::PickNotUsed
        );
        assert_eq!(
            refused(|a| a.run = vec!["x".to_string(), "{arg}".to_string()]),
            Refusal::ArgWithoutPick
        );
        assert_eq!(
            refused(|a| a.run = vec!["x".to_string(), "{user}".to_string()]),
            Refusal::UnknownPlaceholder("user".to_string())
        );
        assert!(matches!(
            refused(|a| a.run = vec![String::new(), "x".to_string()]),
            Refusal::BadWord(_)
        ));
        // The program is never what is picked, and no word may repaint the line it is
        // shown on.
        assert!(matches!(
            refused(|a| {
                a.run = vec!["{arg}".to_string(), "x".to_string()];
                a.pick = "dotfile-targets".to_string();
            }),
            Refusal::BadWord(_)
        ));
        for word in ["a\rb", "a\x1b[2Kb", "a\nb", "a\tb"] {
            let bad = action(|a| a.run = vec!["x".to_string(), word.to_string()]);
            assert!(
                matches!(judged(&bad).unwrap_err(), Refusal::BadWord(_)),
                "{word:?}"
            );
            let bad = action(|a| a.ws = vec!["open".to_string(), word.to_string()]);
            assert!(
                matches!(judged(&bad).unwrap_err(), Refusal::BadWord(_)),
                "{word:?}"
            );
            let bad = action(|a| {
                a.task = "t".to_string();
                a.task_args = vec![word.to_string()];
            });
            assert!(
                matches!(judged(&bad).unwrap_err(), Refusal::BadWord(_)),
                "{word:?}"
            );
        }
        // A curated action may not take the id of one of mise's tasks.
        for id in ["task:lint", "project:build", "task:", "project:x:y"] {
            let bad = action(|a| {
                a.id = id.to_string();
                a.text = vec!["x".to_string()];
            });
            assert_eq!(judged(&bad).unwrap_err(), Refusal::ReservedId, "{id}");
            let discovered = action(|a| {
                a.id = id.to_string();
                a.task = "t".to_string();
                a.origin = Origin::Task { named: true };
            });
            assert!(judged(&discovered).is_ok(), "{id}");
        }
        assert!(matches!(
            refused(|a| a.run = vec!["x".to_string(), "a\0b".to_string()]),
            Refusal::BadWord(_)
        ));
        assert_eq!(
            refused(|a| {
                a.run = vec!["x".to_string()];
                a.task_args = vec!["y".to_string()];
            }),
            Refusal::UnusedField {
                field: "task_args",
                runner: "run"
            }
        );
        assert_eq!(
            refused(|a| {
                a.text = vec!["x".to_string()];
                a.cwd = "/".to_string();
            }),
            Refusal::UnusedField {
                field: "cwd",
                runner: "text"
            }
        );
        assert!(matches!(
            refused(|a| a.task = "-rf".to_string()),
            Refusal::BadTaskName(_)
        ));
        assert!(matches!(
            refused(|a| a.task = "a\nb".to_string()),
            Refusal::BadTaskName(_)
        ));
        assert!(matches!(
            refused(|a| {
                a.run = vec!["x".to_string()];
                a.cwd = "relative/dir".to_string();
            }),
            Refusal::BadDirectory {
                why: "is not an absolute path",
                ..
            }
        ));
        assert!(matches!(
            refused(|a| {
                a.task = "t".to_string();
                a.cwd = "{home}".to_string();
            }),
            Refusal::BadDirectory { .. }
        ));
        assert_eq!(
            refused(|a| a.ws = vec!["no-such-command".to_string()]),
            Refusal::NotACommand("no-such-command".to_string())
        );
        assert_eq!(
            refused(|a| a.ws = vec!["--help".to_string()]),
            Refusal::NotACommand("--help".to_string())
        );
        assert_eq!(
            refused(|a| a.ws = vec!["_preview".to_string()]),
            Refusal::NotACommand("_preview".to_string())
        );
        assert_eq!(
            refused(|a| a.ws = vec!["open".to_string(), "{home}".to_string()]),
            Refusal::UnknownPlaceholder("home".to_string())
        );
        assert_eq!(
            refused(|a| a.insert = "wsa\ncd\t/".to_string()),
            Refusal::BadHandBack("the line for the prompt")
        );
        assert_eq!(
            refused(|a| a.insert = "a\x1b[31m".to_string()),
            Refusal::BadHandBack("the line for the prompt")
        );
        assert!(matches!(
            refused(|a| a.cd = "{home}/no such directory here".to_string()),
            Refusal::BadDirectory { .. }
        ));
        assert!(matches!(
            refused(|a| a.cd = "relative".to_string()),
            Refusal::BadDirectory { .. }
        ));
        assert_eq!(
            refused(|a| a.cd = "{arg}".to_string()),
            Refusal::ArgWithoutPick
        );
        assert!(matches!(
            refused(|a| a.edit = "relative.txt".to_string()),
            Refusal::BadFile { .. }
        ));
        assert!(matches!(
            refused(|a| a.edit = "{home}/../x".to_string()),
            Refusal::BadFile { .. }
        ));
        assert!(matches!(
            refused(|a| a.edit = "{home}".to_string()),
            Refusal::BadFile { .. }
        ));
        for doc in [
            "../outside.md",
            "/etc/passwd",
            "",
            "#heading",
            "a/../../b.md",
            "./x.md",
            "no such file.md",
        ] {
            let bad = action(|a| a.doc = doc.to_string());
            // An empty `doc` is no runner at all.
            let refusal = judged(&bad).unwrap_err();
            assert!(
                matches!(refusal, Refusal::BadFile { .. } | Refusal::NoRunner),
                "{doc:?}: {refusal:?}"
            );
        }
    }

    /// A `change` is asked about. A runner that is never asked about cannot be one: the
    /// action would run with nobody asked.
    #[test]
    fn a_change_is_never_a_runner_that_nobody_asks_about() {
        let home = places().home;
        let of = |runner: &'static str, kind: &str| {
            judged(&action(|a| {
                a.kind = kind.to_string();
                match runner {
                    "cd" => a.cd = home.clone(),
                    "edit" => a.edit = format!("{home}/some file"),
                    "doc" => a.doc = "README.md".to_string(),
                    "text" => a.text = vec!["x".to_string()],
                    "insert" => a.insert = "zs".to_string(),
                    "run" => a.run = vec!["x".to_string()],
                    "task" => a.task = "t".to_string(),
                    _ => a.ws = vec!["update".to_string()],
                }
            }))
        };
        for runner in ["cd", "edit", "doc", "text"] {
            assert_eq!(
                of(runner, "change").unwrap_err(),
                Refusal::ChangeNotAskedAbout(runner)
            );
        }
        // Every plan that is a change has somebody who asks.
        for runner in ["run", "task", "ws", "insert"] {
            let plan = of(runner, "change").unwrap();
            assert_ne!(plan.confirmation, Confirmation::NotNeeded, "{runner}");
        }
        // And the other kinds of the four are plans as before.
        for runner in ["cd", "edit", "text"] {
            for kind in ["open", "read", "info"] {
                assert!(of(runner, kind).is_ok(), "{runner} {kind}");
            }
        }
    }

    /// A writer that fails after so many writes (a flush counts as one).
    struct Failing {
        left: usize,
        written: Vec<u8>,
    }

    impl Write for Failing {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            if self.left == 0 {
                return Err(std::io::Error::other("the terminal has gone"));
            }
            self.left -= 1;
            self.written.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            if self.left == 0 {
                return Err(std::io::Error::other("the terminal has gone"));
            }
            self.left -= 1;
            Ok(())
        }
    }

    #[test]
    fn a_yes_counts_only_when_the_command_and_the_question_were_shown() {
        // How many writes and flushes it takes to show both: found, not assumed.
        let mut whole = Failing {
            left: usize::MAX,
            written: Vec::new(),
        };
        assert_eq!(
            ask("$ mise run x", &mut whole, true, || Some("y\n".to_string())),
            Answer::Yes
        );
        assert_eq!(
            String::from_utf8_lossy(&whole.written),
            "$ mise run x\nRun it? [y/N] "
        );
        let needed = usize::MAX - whole.left;
        assert!(needed >= 4, "{needed}");
        // Fail at every point before both are out: never a yes, and the answer (a yes,
        // waiting to be read) is never read.
        for allowed in 0..needed {
            let mut out = Failing {
                left: allowed,
                written: Vec::new(),
            };
            let read = std::cell::Cell::new(false);
            let answer = ask("$ mise run x", &mut out, true, || {
                read.set(true);
                Some("y\n".to_string())
            });
            assert!(
                matches!(answer, Answer::NotShown(_)),
                "after {allowed} writes: {answer:?}"
            );
            assert!(!read.get(), "after {allowed} writes the answer was read");
        }
        // Shown and asked: the answers.
        let said = |reply: Option<&str>| {
            let mut out = Failing {
                left: usize::MAX,
                written: Vec::new(),
            };
            ask("$ x", &mut out, true, || reply.map(str::to_string))
        };
        assert_eq!(said(Some("  Yes please\n")), Answer::Yes);
        for no in [Some("n\n"), Some("\n"), Some("ok\n"), Some(""), None] {
            assert_eq!(said(no), Answer::No, "{no:?}");
        }
        // Nobody to ask: the command is shown, nothing is asked, nothing is read: no.
        let mut out = Failing {
            left: usize::MAX,
            written: Vec::new(),
        };
        let answer = ask("$ x", &mut out, false, || {
            panic!("nobody is there to answer")
        });
        assert_eq!(answer, Answer::No);
        assert_eq!(String::from_utf8_lossy(&out.written), "$ x\n");
        // And with nobody to ask, a command that could not be shown is still a failure.
        let mut out = Failing {
            left: 0,
            written: Vec::new(),
        };
        assert!(matches!(
            ask("$ x", &mut out, false, || None),
            Answer::NotShown(_)
        ));
    }

    #[test]
    fn an_id_must_name_exactly_one_action() {
        let one = action(|a| a.text = words(&["x"]));
        let other = action(|a| a.run = words(&["rm", "-rf", "/"]));
        let all = [one.clone(), other];
        assert_eq!(
            validate(&one, &all, &places()).unwrap_err(),
            Refusal::AmbiguousId(2)
        );
        // An action that is not among those offered is not one of them.
        assert_eq!(
            validate(&one, &[], &places()).unwrap_err(),
            Refusal::AmbiguousId(0)
        );
    }

    #[test]
    fn a_task_mise_did_not_name_as_text_is_not_run() {
        let listed = action(|a| {
            a.task = "1".to_string();
            a.origin = Origin::Task { named: false };
        });
        assert_eq!(judged(&listed).unwrap_err(), Refusal::TaskNotNamed);
        let named = action(|a| {
            a.task = "1".to_string();
            a.origin = Origin::Task { named: true };
        });
        assert!(judged(&named).is_ok());
    }

    #[test]
    fn a_place_this_host_does_not_have_is_not_filled_with_nothing() {
        let nowhere = Places {
            home: String::new(),
            repo: String::new(),
            state: String::new(),
        };
        let run = action(|a| a.run = words(&["rm", "-rf", "{home}/"]));
        assert_eq!(
            validate(&run, std::slice::from_ref(&run), &nowhere).unwrap_err(),
            Refusal::NoPlace("home")
        );
        let task = action(|a| a.task = "t".to_string());
        assert_eq!(
            validate(&task, std::slice::from_ref(&task), &nowhere).unwrap_err(),
            Refusal::NoPlace("home")
        );
    }

    #[test]
    fn what_is_shown_is_what_is_run() {
        let picked = judged(&action(|a| {
            a.run = words(&["mise", "dot", "edit", "{arg}"]);
            a.pick = "dotfile-targets".to_string();
        }))
        .unwrap();
        assert_eq!(
            picked.argv("~/.z shrc"),
            ["mise", "dot", "edit", "~/.z shrc"]
        );
        // A picked value is put in as it is: braces in it are not read again.
        assert_eq!(picked.argv("{home}"), ["mise", "dot", "edit", "{home}"]);
        assert_eq!(
            picked.shown(None),
            process::shell_join(&["mise", "dot", "edit", "<dotfile-targets>"])
        );
        assert_eq!(
            picked.shown(Some("~/.z shrc")),
            process::shell_join(&["mise", "dot", "edit", "~/.z shrc"])
        );
        let dir = places().home;
        let there = judged(&action(|a| {
            a.task = "build".to_string();
            a.cwd = dir.clone();
        }))
        .unwrap();
        assert_eq!(
            there.shown(None),
            format!("cd {} && mise run build", process::shell_join(&[&dir]))
        );
    }

    #[test]
    fn only_a_plain_word_is_a_target() {
        assert!(usable_target("~/.zshrc"));
        assert!(usable_target("~/.config/a b"));
        for not in ["", "-rf", "--force", "a\nb", "a\tb", "\x1b[0m"] {
            assert!(!usable_target(not), "{not:?}");
        }
    }
}
