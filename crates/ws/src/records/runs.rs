//! `ws runs`: commands run and their output kept, in a record each (`records::store`).
//!
//! What each action prints is the Python's (`scripts/ws/wslib/runs.py`), held to its
//! records (`tests/records_reference.rs`), except where the owner decided otherwise (plan,
//! "2.5: the plan", L and N): an unreadable record is passed over with a word on stderr,
//! a record that cannot be used is refused saying so, a `null` exit code is `unknown`, a
//! filter that matches nothing says so, and a malformed member is shown as what it is
//! rather than ending the listing.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use super::args::{self, Namespace, Parsed};
use super::casefold;
use super::live;
use super::show::{self, NL, die, python_str};
use super::store::{self, Kind, Record};
use super::{context, signals, supervise};
use crate::core::json::{self, Json};
use crate::core::process::shell_join;

/// `ws runs <args>`.
pub fn main(words: &[std::ffi::OsString]) -> ExitCode {
    let namespace = match args::runs(words) {
        Parsed::Namespace(namespace) => namespace,
        Parsed::Exit {
            code,
            stdout,
            stderr,
        } => {
            let _ = io::stdout().write_all(show::lines(&stdout).as_bytes());
            let _ = io::stderr().write_all(show::lines(&stderr).as_bytes());
            return ExitCode::from(code);
        }
    };
    let root = match store::root(Kind::Runs) {
        Ok(root) => root,
        Err(error) => return die(&error.to_string(), 1),
    };
    let ran = match namespace.text("action") {
        Some("show") => show_record(&root, namespace.text("id").unwrap_or_default()),
        Some("search") => search(&root, &namespace),
        Some("list") => list(&root, &namespace),
        Some("start") => {
            let argv = match namespace.get("command") {
                args::Value::List(words) => words.clone(),
                _ => Vec::new(),
            };
            let label = namespace.text("label").unwrap_or_default().to_string();
            return match std::env::current_dir() {
                Ok(cwd) => start(argv, &cwd, label, true, &root),
                Err(error) => die(&error.to_string(), 1),
            };
        }
        Some("rerun") => return rerun(&root, namespace.text("id").unwrap_or_default()),
        Some(other) => Err(Failure::Said(format!("{other}: no such action"))),
        None => list(&root, &namespace),
    };
    match ran {
        Ok(code) => code,
        Err(Failure::Said(message)) => die(&message, 1),
        // A reader of stdout that has gone is not a failure of the command.
        Err(Failure::Gone) => ExitCode::SUCCESS,
    }
}

pub(crate) enum Failure {
    /// `ws: <message>`, exit 1.
    Said(String),
    /// Whoever read stdout has gone.
    Gone,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::BrokenPipe {
            Failure::Gone
        } else {
            Failure::Said(error.to_string())
        }
    }
}

/// The records, newest first, each unreadable one said on stderr; a store that cannot be
/// listed is a failure, never no records.
fn records(root: &Path) -> Result<Vec<Record>, Failure> {
    Ok(store::readable(Kind::Runs, entries(root)?))
}

fn entries(root: &Path) -> Result<Vec<store::Entry>, Failure> {
    store::entries(Kind::Runs, root).map_err(|unlisted| Failure::Said(unlisted.said()))
}

/// What a record's status is shown as. While it says it is running (`state`): `running`
/// when its supervisor is there and identified as itself, `unverified` when a process has
/// its number and nothing identifies it (a record from before identities), `interrupted`
/// when its supervisor has gone without finishing it, `unknown` when that cannot be said.
/// Otherwise its exit code (`unknown` when it is `null`), else its status, else `unknown`.
pub fn status(record: &Record) -> String {
    if let Some(state) = state(record) {
        return match state {
            State::Running => "running",
            State::Unverified => "unverified",
            State::Unknown(_) => "unknown",
            State::Interrupted => "interrupted",
        }
        .to_string();
    }
    match record.get("exit_code") {
        Some(Json::Null) => "unknown".to_string(),
        Some(code) => python_str(code),
        None => record
            .get("status")
            .map_or_else(|| "unknown".to_string(), python_str),
    }
}

/// What is known of a record that says it is running (stage 2.6b: the one question every
/// reader asks, `runs list`, `show`, `search` and `resume` alike).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Its supervisor is there and was identified as itself: still running.
    Running,
    /// A process has its number, and nothing contradicts that it is the supervisor, but
    /// nothing identifies it either (a record from before identities were recorded).
    Unverified,
    /// Nothing can be said: an observation failed, was refused, or the record's members
    /// say too little or are malformed. Why, for a person.
    Unknown(String),
    /// Its supervisor has ended without finishing the record.
    Interrupted,
}

/// The state of a record whose `status` is `running`; `None` for any other record (its
/// own status and exit code are what is shown). Asked once a record, of the system only
/// what the record calls for, and no process is signalled (`live::classify`: the owner's
/// decisions, plan "2.6: the plan", Q.1).
pub fn state(record: &Record) -> Option<State> {
    if record.text("status") != Some("running") {
        return None;
    }
    Some(live::classify(
        &record.value,
        &live::here(),
        &mut live::System,
    ))
}

/// The command a record names, as it would be typed; a record that holds no list of text
/// there says so.
pub fn command_shown(record: &Record) -> String {
    match show::texts(record.get("argv")) {
        Some(argv) => shell_join(&argv),
        None => "(no command recorded)".to_string(),
    }
}

/// `duration` as `{:7.1f}`: a number of seconds, else `?`.
fn duration_shown(record: &Record) -> String {
    let seconds = match record.get("duration") {
        None => Some(0.0),
        Some(Json::Number(raw)) => raw.parse::<f64>().ok().filter(|n| n.is_finite()),
        Some(Json::Bool(b)) => Some(f64::from(u8::from(*b))),
        Some(_) => None,
    };
    match seconds {
        Some(seconds) => format!("{seconds:7.1}"),
        None => format!("{:>7}", "?"),
    }
}

/// One line of the list: `<id>\t<status> <duration>s  <label> <command>  <cwd>`.
pub fn line(record: &Record) -> String {
    let label = record.get("label").map_or_else(String::new, python_str);
    let cwd = match record.get("cwd") {
        Some(cwd) => python_str(cwd),
        None => "(no directory recorded)".to_string(),
    };
    format!(
        "{}\t{:>11} {}s  {label} {}  {cwd}",
        record.id,
        status(record),
        duration_shown(record),
        command_shown(record)
    )
}

/// `--failed`: an exit code that is there and is not zero (the Python's
/// `exit_code not in (None, 0)`, where `0.0` and `False` are zero).
fn failed(record: &Record) -> bool {
    match record.get("exit_code") {
        None | Some(Json::Null) | Some(Json::Bool(false)) => false,
        Some(Json::Number(raw)) => raw.parse::<f64>() != Ok(0.0),
        Some(_) => true,
    }
}

/// Whether `query` is in the record as the Python looks for it: lower-cased, in the
/// record's JSON text on one line (`json.dumps`), which is ASCII; its supervisor's identity
/// is left out of what is matched (L7, M2: `--json` still shows the record whole).
fn matches(record: &Record, query: &str) -> bool {
    let Some(query) = casefold::lower_ascii(query) else {
        return false;
    };
    let matched = match &record.value {
        Json::Object(members) => Json::Object(
            members
                .iter()
                .filter(|(name, _)| name != "supervisor")
                .cloned()
                .collect(),
        ),
        other => other.clone(),
    };
    json::write_compact(&matched).is_ok_and(|text| text.to_ascii_lowercase().contains(&query))
}

const NONE: &str = "No recorded runs. Start one with: ws runs start -- mise run <task>";

fn list(root: &Path, namespace: &Namespace) -> Result<ExitCode, Failure> {
    let all = records(root)?;
    let listing = namespace.text("action") == Some("list");
    let query = namespace.text("query").unwrap_or_default();
    let only_failed = namespace.flag("failed");
    let items: Vec<&Record> = all
        .iter()
        .filter(|record| !listing || (matches(record, query) && (!only_failed || failed(record))))
        .collect();
    let mut out = io::stdout().lock();
    if listing && namespace.flag("json") {
        let values = Json::Array(items.iter().map(|record| record.value.clone()).collect());
        let text = json::write_indented(&values, 2).map_err(Failure::Said)?;
        out.write_all(show::lines(&text).as_bytes())?;
        out.flush()?;
        return Ok(ExitCode::SUCCESS);
    }
    let lines: Vec<String> = items.iter().map(|record| line(record)).collect();
    if !listing
        && !items.is_empty()
        && crate::core::term::interactive()
        && crate::core::process::which("fzf").is_some()
    {
        drop(out);
        return pick(root, &items, &lines);
    }
    let text = if !lines.is_empty() {
        lines.join("\n")
    } else if all.is_empty() {
        NONE.to_string()
    } else {
        "No recorded runs match.".to_string()
    };
    out.write_all(show::lines(&format!("{text}\n")).as_bytes())?;
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

/// `ws runs` at a terminal: a picker over the list (the owner's decision H8). Its rows
/// are numbered and only a row's number is read back (`ui::fzf_row_keyed`); Enter shows
/// the record of that row and Ctrl-R runs its command again. The record is the one that
/// row was made from, read again from its own directory: never looked for again by a
/// prefix or as `latest`. The preview is `ws _preview`, reading a file this picker wrote
/// that names the record's directory (`palette::preview`).
fn pick(root: &Path, items: &[&Record], lines: &[String]) -> Result<ExitCode, Failure> {
    let shown: Vec<String> = lines
        .iter()
        .map(|line| {
            line.split_once('\t')
                .map_or(line.as_str(), |(_, rest)| rest)
                .to_string()
        })
        .collect();
    let scratch = crate::core::fs::Scratch::new("ws-runs").map_err(Failure::from)?;
    for (n, record) in items.iter().enumerate() {
        std::fs::write(
            scratch.0.join(format!("{n}.run")),
            record.dir.as_os_str().as_encoded_bytes(),
        )
        .map_err(Failure::from)?;
    }
    let preview = crate::palette::picker::preview_command(&scratch.0).unwrap_or_default();
    let chosen = crate::ui::fzf_row_keyed(
        &shown,
        &crate::ui::Fzf {
            prompt: "runs>",
            header: "Enter: output; Ctrl-R: rerun the selected command",
            preview: &preview,
            preview_window: "right,60%,wrap",
            expect: &["ctrl-r"],
            ..Default::default()
        },
    );
    drop(scratch);
    match chosen {
        crate::ui::KeyedRow::Nothing => Ok(ExitCode::SUCCESS),
        crate::ui::KeyedRow::Chosen(key, n) => {
            let record = store::read_at(&items[n].dir).map_err(|why| {
                Failure::Said(format!(
                    "the record {} cannot be read now ({why}); nothing was done",
                    items[n].id
                ))
            })?;
            if key == "ctrl-r" {
                Ok(rerun_record(&record, root))
            } else {
                show_one(&record)
            }
        }
        crate::ui::KeyedRow::NotOffered(what) => {
            let what: String = what.chars().filter(|c| !c.is_control()).take(80).collect();
            Err(Failure::Said(format!(
                "the picker answered with something that is not one of the rows it was given, \
                 with Enter or Ctrl-R ({what:?}): nothing was done"
            )))
        }
    }
}

/// `ws runs show <id>`: the record's head, then its log's bytes as they are, then its
/// error, if any.
pub(crate) fn show_record(root: &Path, ident: &str) -> Result<ExitCode, Failure> {
    let entries = entries(root)?;
    let record =
        store::find(Kind::Runs, &entries, ident, store::Purpose::Read).map_err(Failure::Said)?;
    show_one(&record)
}

/// What a picker's preview shows for the record in `dir` (`ws _preview`): that record as
/// `show` shows it, or why it cannot be. Always exit 0: fzf shows whatever is printed.
pub fn preview(dir: &Path) -> ExitCode {
    match store::read_at(dir) {
        Ok(record) => {
            if let Err(Failure::Said(message)) = show_one(&record) {
                let _ = write!(io::stdout(), "ws: {message}{NL}");
            }
        }
        Err(why) => {
            let _ = write!(io::stdout(), "(this record cannot be read: {why}){NL}");
        }
    }
    ExitCode::SUCCESS
}

fn show_one(record: &Record) -> Result<ExitCode, Failure> {
    let cwd = record
        .get("cwd")
        .map_or_else(|| "None".to_string(), python_str);
    let mut out = io::stdout().lock();
    out.write_all(
        format!(
            "{}  exit={}  {cwd}{NL}$ {}{NL}{NL}",
            record.id,
            status(record),
            command_shown(record)
        )
        .as_bytes(),
    )?;
    out.flush()?;
    let log = record.dir.join("output.log");
    if log.exists() {
        let mut file = show::open(&log).map_err(Failure::Said)?;
        let mut chunk = vec![0u8; 65536];
        loop {
            let read = match file.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Failure::Said(show::os_error(&error, &log))),
            };
            out.write_all(&chunk[..read])?;
        }
        out.flush()?;
    }
    if let Some(error) = record.get("error")
        && show::truthy(error)
    {
        out.write_all(format!("{}{NL}", python_str(error)).as_bytes())?;
        out.flush()?;
    }
    Ok(ExitCode::SUCCESS)
}

/// `ws runs search <text> [--id <id>]`.
fn search(root: &Path, namespace: &Namespace) -> Result<ExitCode, Failure> {
    let wanted = casefold::casefold(namespace.text("text").unwrap_or_default());
    let chosen: Vec<Record> = match namespace.text("id").filter(|id| !id.is_empty()) {
        Some(ident) => {
            vec![
                store::find(Kind::Runs, &entries(root)?, ident, store::Purpose::Read)
                    .map_err(Failure::Said)?,
            ]
        }
        None => records(root)?,
    };
    let mut out = io::stdout().lock();
    for record in &chosen {
        let log = record.dir.join("output.log");
        if !log.exists() {
            continue;
        }
        let file = show::open(&log).map_err(Failure::Said)?;
        for (number, line) in show::Lines::new(io::BufReader::new(file)).enumerate() {
            let line = line.map_err(|error| Failure::Said(show::os_error(&error, &log)))?;
            let text = String::from_utf8_lossy(&line);
            if casefold::casefold(&text).contains(&wanted) {
                out.write_all(
                    format!("{}:{}: {}{NL}", record.id, number + 1, show::rstrip(&text)).as_bytes(),
                )?;
            }
        }
    }
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

/// A whole exit status as this process's own: one byte where it fits, the whole 32 bits
/// on Windows (where a status beyond a byte is a status of its own, `0xC000013A`).
fn leave(code: i64) -> ExitCode {
    match u8::try_from(code) {
        Ok(byte) => ExitCode::from(byte),
        Err(_) => {
            let _ = io::stdout().flush();
            std::process::exit(code as i32)
        }
    }
}

/// `ws runs rerun <id>`: the recorded command, as it was recorded, in its recorded
/// directory with its recorded label. What a record holds is checked before anything is
/// made or started: a command that is not a list of text, a label that is not text, a
/// directory that is not text, are refused, and nothing else is run in their place (the
/// owner's decisions L and N.4). A leading `--` in the recorded command is the command's
/// (only `start`'s own command line drops one).
fn rerun(root: &Path, ident: &str) -> ExitCode {
    let entries = match store::entries(Kind::Runs, root) {
        Ok(entries) => entries,
        Err(unlisted) => return die(&format!("{}; nothing was started", unlisted.said()), 1),
    };
    match store::find(Kind::Runs, &entries, ident, store::Purpose::Run) {
        Ok(record) => rerun_record(&record, root),
        Err(message) => die(&message, 1),
    }
}

fn rerun_record(record: &Record, root: &Path) -> ExitCode {
    let refuse = |what: &str| {
        die(
            &format!("{}: the record's {what}; nothing was started", record.id),
            1,
        )
    };
    let Some(argv) = show::texts(record.get("argv")) else {
        return refuse("command (argv) is not a list of text");
    };
    let label = match record.get("label") {
        None => String::new(),
        Some(Json::String(label)) => label.clone(),
        Some(_) => return refuse("label is not text"),
    };
    let Some(cwd) = record.text("cwd") else {
        return refuse("working directory (cwd) is not text");
    };
    if !python_path(cwd).is_absolute() {
        return refuse("working directory (cwd) is not an absolute path");
    }
    start(argv, &python_path(cwd), label, false, root)
}

/// `ws runs start [--label L] [--] <command>`, and a rerun's start.
fn start(
    mut argv: Vec<String>,
    cwd: &Path,
    label: String,
    from_line: bool,
    root: &Path,
) -> ExitCode {
    if from_line && argv.first().map(String::as_str) == Some("--") {
        argv.remove(0);
    }
    if argv.is_empty() {
        return die(
            "supply a command after --, for example: ws runs start -- mise run test",
            2,
        );
    }
    if argv.iter().any(|word| word.contains('\0')) {
        return die(
            "an argument of the command holds a NUL character, which no program can be \
             given; nothing was started",
            1,
        );
    }
    if !cwd.is_dir() {
        return die(
            &format!("working directory no longer exists: {}", cwd.display()),
            1,
        );
    }
    if let Err(why) = signals::catch() {
        show::warn(&format!(
            "interrupts could not be caught ({why}): an interrupt may leave this run's record \
             unfinished"
        ));
    }
    let place = match context::place(cwd) {
        Ok(place) => place,
        Err(message) => return die(&format!("{message}; nothing was started"), 1),
    };
    if let Some(signal) = signals::noted() {
        return die("interrupted; nothing was started", signal.status() as u8);
    }
    // This process's own identity: the supervisor the record names (`records::live`). One
    // that cannot be collected is not made up: the run is recorded with `null`, and said so.
    let supervisor = match live::own() {
        Ok(identity) => identity.to_json(),
        Err(why) => {
            show::warn(&format!(
                "this run's supervisor could not be identified ({why}); it is recorded without \
                 an identity, and reads as unknown while it is running"
            ));
            Json::Null
        }
    };
    let made = match store::create(root) {
        Ok(made) => made,
        Err(not_made) => return die(&not_made.said(), 1),
    };
    let mut record = Json::Object(context::with_git(place, cwd));
    record.set("id", Json::text(&made.id));
    record.set(
        "argv",
        Json::Array(argv.iter().map(|word| Json::text(word.as_str())).collect()),
    );
    record.set("label", Json::text(label));
    record.set("pid", Json::Number(std::process::id().to_string()));
    // Right after `pid`: the member every record made from 0.1.19 has.
    record.set("supervisor", supervisor);
    record.set("status", Json::text("running"));
    if let Err(error) = store::save(&made.dir, &record) {
        return die(&not_saved(&error, &made.dir, ""), 1);
    }
    {
        let mut out = io::stdout().lock();
        let _ = write!(out, "ws runs: {}{NL}", made.id);
        let _ = out.flush();
    }
    let started = std::time::Instant::now();
    let log_path = made.dir.join("output.log");
    let supervised = match open_log(&log_path) {
        Ok(mut log) => supervise::run_captured(&argv, cwd, &mut log, &log_path),
        Err(error) => supervise::Supervised {
            recorded: Some(127),
            returned: 127,
            error: Some(show::os_error(&error, &log_path)),
            said: Vec::new(),
            showing: None,
        },
    };
    let mut supervised = supervised;
    if let Some(error) = &supervised.error {
        let _ = die(error, 1);
    }
    for said in &supervised.said {
        show::warn(said);
    }
    record.set("status", Json::text("finished"));
    if let Some(error) = &supervised.error {
        record.set("error", Json::text(error.as_str()));
    }
    record.set(
        "exit_code",
        supervised
            .recorded
            .map_or(Json::Null, |code| Json::Number(code.to_string())),
    );
    let seconds = started.elapsed().as_secs_f64();
    record.set("duration", Json::float(seconds).unwrap_or(Json::int(0)));
    record.set("ended", Json::text(crate::core::time::now_iso()));
    if let Err(error) = store::save(&made.dir, &record) {
        let why = not_saved(&error, &made.dir, "; it still says the run is running");
        let _ = die(&format!("the run's record could not be finished: {why}"), 1);
        supervised.finish_showing();
        // The command's own failure is kept; a success that could not be recorded is not
        // reported as one.
        return leave(if supervised.returned != 0 {
            supervised.returned
        } else {
            1
        });
    }
    supervised.finish_showing();
    leave(supervised.returned)
}

/// Why a record could not be saved. With the system's own error nothing was replaced: what was there
/// before this write is what it was, which as a rule is this run's own (`so`). One of `fs`'s own is said
/// as it is: it names the new one where that was kept.
pub(super) fn not_saved(error: &io::Error, dir: &Path, so: &str) -> String {
    match error.raw_os_error() {
        Some(_) => show::os_error(error, &dir.join("record.json")) + so,
        None => error.to_string(),
    }
}

/// The run's log, made new (never one that is there), private from its first byte.
fn open_log(path: &Path) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// A recorded directory as the Python's `Path(text)` makes it: on Windows its separators
/// are `\\` (`/` is one too), repeated ones and `.` parts are dropped, and a trailing one
/// goes (but a drive's root keeps its own). Elsewhere the text as it is.
pub fn python_path(text: &str) -> std::path::PathBuf {
    if cfg!(not(windows)) {
        return std::path::PathBuf::from(text);
    }
    let unified = text.replace('/', "\\");
    let (prefix, rest) = if let Some(rest) = unified.strip_prefix("\\\\") {
        ("\\\\", rest)
    } else {
        ("", unified.as_str())
    };
    let rooted = rest.starts_with('\\') || rest.get(1..3) == Some(":\\");
    let parts: Vec<&str> = rest
        .split('\\')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let mut out = String::from(prefix);
    if rest.starts_with('\\') {
        out.push('\\');
    }
    out.push_str(&parts.join("\\"));
    if rooted && parts.len() == 1 && parts[0].ends_with(':') {
        out.push('\\');
    }
    std::path::PathBuf::from(out)
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn a_recorded_directory_is_put_as_the_pythons_path_puts_it() {
        use super::python_path;
        for (text, want) in [
            ("C:/Users/a/work", "C:\\Users\\a\\work"),
            ("C:\\Users\\a\\work\\", "C:\\Users\\a\\work"),
            ("C:/Users//a/./work", "C:\\Users\\a\\work"),
            ("C:/", "C:\\"),
            ("//server/share/x", "\\\\server\\share\\x"),
        ] {
            assert_eq!(python_path(text), std::path::PathBuf::from(want), "{text}");
        }
    }
}
