//! What `ws resume` lists: a row for every project discovery finds (as `ws open` finds
//! them) and for the worktree (or directory) around each usable run record's `cwd`, with
//! what is known of it. Read-only: herdr-core or zellij, git and zoxide are asked, the
//! registry, the notes and the run records are read, and nothing is written.
//!
//! What a row holds, and where each value comes from (plan section D, with the owner's
//! decisions L9, L10 and Q):
//!
//! - **The session** (`hc ls --json`, `zellij list-sessions`): `running`, `current`,
//!   `exited`, or nothing; `unknown` when the tool failed, did not answer or printed
//!   something else, which is said once: an unknown state is never taken for "no session".
//! - **When** (Q.3): the latest valid time among the registry's `opened` for the project
//!   (only an entry that identifies this directory counts, Q.4) and the `started` of each
//!   related run, compared by instant (RFC 3339, offsets and fractions included) and shown
//!   as the text it was written with. A time that is missing or malformed outranks none;
//!   a malformed one that is not empty is said once. Rows with a time come first, newest
//!   first; rows without one follow; equal instants keep discovery's order.
//! - **Changes** (Q.5): `git -C <path> status --porcelain`, one project at a time, at
//!   most 3 s each. Success with nothing on stdout is clean, with something on it dirty;
//!   anything else (a failure, no answer, no git) is unknown (`dirty` null in JSON, `?`
//!   in the lines), said once.
//! - **The note** (`notes`): read as the module says, never through a link.
//! - **Runs**: the run records (`records::store`, each one passed over said), related to a
//!   project when their `cwd` lies inside it by path components. `failed_run`: the newest
//!   by id whose `exit_code` is a JSON integer other than 0 within what a process status
//!   can be (L10). `running` (and `jobs=N`): the records whose supervisor is verified to be
//!   running (`records::runs::State::Running`); `unverified`: those a process has the
//!   number of and nothing identifies (`Unverified`). A record whose state is unknown or
//!   interrupted is in neither (Q.1E).
//! - **The registry** is read whole (`registry::look`) or not used: one this program would
//!   not rewrite is said once, and the rows are listed without the times it records.
//!   Discovery takes what it can from the same look (of one that is not used it reads the
//!   directories once more; one that cannot be read at all adds none).

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use chrono::{DateTime, FixedOffset};

use super::notes;
use crate::core::json::{self, Json};
use crate::core::{paths, process};
use crate::palette::catalog::run_within;
use crate::records::runs::State;
use crate::records::store::{self, Entry, Kind, Record};
use crate::workspace::discover::{self, Project};
use crate::workspace::{identity, registry, sessions};

/// How long `git status` is waited for, for each project.
const GIT_LIMIT: Duration = Duration::from_secs(3);

/// One line on stderr, `ws resume: <text>`: something the listing goes on without (its line
/// ending as the Python's text streams wrote it, `super::eprint`).
pub fn say(text: &str) {
    super::eprint(&format!("ws resume: {text}\n"));
}

/// A project as `ws resume` shows it.
#[derive(Clone, Debug)]
pub struct Row {
    pub project: Project,
    /// Its directory resolved (links and junctions followed) when it was listed: what the
    /// Windows workspace boundary is checked on before a pick opens anything (`pick`).
    pub resolved: PathBuf,
    /// What holds its workspace says of it: `running`, `current`, `exited`, empty for no
    /// session, or `unknown`.
    pub session: String,
    /// Whether git says it has changes; `None` when that is not known.
    pub dirty: Option<bool>,
    /// The latest valid time, as it was written; empty when there is none.
    pub opened: String,
    /// That time's instant.
    pub when: Option<DateTime<FixedOffset>>,
    pub note: String,
    /// The newest failed run's id, or empty.
    pub failed_run: String,
    /// The related runs verified to be running.
    pub running: Vec<String>,
    /// The related runs a process has the number of, unidentified.
    pub unverified: Vec<String>,
}

/// A time read from a record or the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Time {
    /// Not there, null or empty: says nothing.
    Missing,
    /// There and not a time: what it is, as it is shown.
    Malformed(String),
    /// A time: its instant, and the text it was written with.
    Valid(DateTime<FixedOffset>, String),
}

/// What `value` says of when: RFC 3339 text with an offset (the form both programs have
/// always written, `2026-12-04T17:05:00+00:00`, fractions of a second included); anything
/// else is malformed, and missing when it is not there, null or empty. Nothing is guessed.
pub fn time_of(value: Option<&Json>) -> Time {
    match value {
        None | Some(Json::Null) => Time::Missing,
        Some(Json::String(text)) => time_of_text(text),
        Some(other) => Time::Malformed(json::write_compact(other).unwrap_or_default()),
    }
}

/// `time_of` for text.
pub fn time_of_text(text: &str) -> Time {
    if text.is_empty() {
        return Time::Missing;
    }
    match DateTime::parse_from_rfc3339(text) {
        Ok(when) => Time::Valid(when, text.to_string()),
        Err(_) => Time::Malformed(text.to_string()),
    }
}

/// The latest valid time among `times`, in their order: a later one replaces an earlier
/// one only when its instant is later, so of equal instants the first is kept.
pub fn latest(times: impl IntoIterator<Item = Time>) -> Option<(DateTime<FixedOffset>, String)> {
    let mut best: Option<(DateTime<FixedOffset>, String)> = None;
    for time in times {
        if let Time::Valid(when, text) = time
            && best.as_ref().is_none_or(|(known, _)| when > *known)
        {
            best = Some((when, text));
        }
    }
    best
}

/// Whether `cwd` lies inside `dir`, by their path components (`alpha-wt` is not inside
/// `alpha`): the Python's `PurePath.is_relative_to`, which on Windows ignores case.
pub fn inside(cwd: &Path, dir: &Path) -> bool {
    let same = |a: Component, b: Component| {
        if cfg!(windows) {
            a.as_os_str().to_string_lossy().to_lowercase()
                == b.as_os_str().to_string_lossy().to_lowercase()
        } else {
            a == b
        }
    };
    let mut parts = cwd.components();
    dir.components()
        .all(|part| parts.next().is_some_and(|other| same(other, part)))
}

/// Whether a record's `exit_code` says its command failed (L10): a JSON integer (digits,
/// no fraction or exponent; never a Boolean, text or anything else, and nothing is
/// converted) other than 0, within what a process status can be as a signed or unsigned
/// 32-bit number (Unix: a code to 255, or minus the signal that ended it; Windows: a
/// 32-bit code).
pub fn failed(record: &Record) -> bool {
    let Some(Json::Number(raw)) = record.get("exit_code") else {
        return false;
    };
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match raw.parse::<i64>() {
        Ok(code) => code != 0 && (i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(&code),
        Err(_) => false,
    }
}

/// The ids of `related` whose supervisor is verified to be running, and of those that are
/// unverified (Q.1E): a record whose state is unknown or interrupted, or that does not say
/// it is running, is in neither.
pub fn by_state(
    related: &[&Record],
    state_of: &dyn Fn(&Record) -> Option<State>,
) -> (Vec<String>, Vec<String>) {
    let mut running = Vec::new();
    let mut unverified = Vec::new();
    for record in related {
        match state_of(record) {
            Some(State::Running) => running.push(record.id.clone()),
            Some(State::Unverified) => unverified.push(record.id.clone()),
            Some(State::Unknown(_) | State::Interrupted) | None => {}
        }
    }
    (running, unverified)
}

/// The run records `resume` can use, newest first: every record the store holds whose
/// `cwd` is text naming a directory by its whole path. Each passed over is said: one that
/// cannot be read (L9), one whose directory is not one (the Python's line, kept).
fn runs() -> Vec<Record> {
    let root = match store::root(Kind::Runs) {
        Ok(root) => root,
        Err(error) => {
            say(&format!(
                "the run records cannot be found ({error:#}); none is listed"
            ));
            return Vec::new();
        }
    };
    let entries = match store::entries(Kind::Runs, &root) {
        Ok(entries) => entries,
        Err(unlisted) => {
            say(&format!("{}; none is listed", unlisted.said()));
            return Vec::new();
        }
    };
    let mut usable = Vec::new();
    for entry in entries {
        match entry {
            Entry::Record(record) => {
                let fine = record.text("cwd").is_some_and(|cwd| {
                    !cwd.is_empty() && !cwd.contains('\0') && Path::new(cwd).is_absolute()
                });
                if fine {
                    usable.push(record);
                } else {
                    say(&format!(
                        "passed over the runs record {}: its directory (cwd) is not text naming one by its whole path",
                        record.id
                    ));
                }
            }
            // A directory named as a record and never saved is not a record (`runs list`
            // passes it over too).
            Entry::Incomplete(_) => {}
            Entry::Unreadable(entry) => say(&format!(
                "passed over the runs record {}: {}",
                entry.name, entry.why
            )),
        }
    }
    usable
}

/// `path` as the Python's `Path` holds it: its components, with no `.`, doubled or
/// trailing separator.
fn plain(path: &Path) -> PathBuf {
    path.components().collect()
}

/// What git says of `dir`: `Ok(dirty)`, or why that is not known.
fn changes(git: &Path, dir: &Path) -> Result<bool, String> {
    let mut command = Command::new(git);
    command.arg("-C").arg(dir).args(["status", "--porcelain"]);
    let ran = run_within(command, "git", GIT_LIMIT);
    match ran.code {
        0 => Ok(!ran
            .out
            .trim_matches(crate::palette::wrap::is_python_space)
            .is_empty()),
        124 => Err(format!(
            "`git status` did not answer in {} s",
            GIT_LIMIT.as_secs()
        )),
        code => {
            let said = ran
                .err
                .lines()
                .chain(ran.out.lines())
                .find(|line| !line.trim().is_empty())
                .map(str::trim);
            Err(match said {
                Some(said) => format!("`git status` failed (exit {code}: {said})"),
                None => format!("`git status` failed (exit {code})"),
            })
        }
    }
}

/// Whether the registry's entry for `session` identifies `project`: its path is the
/// project's, or another spelling of the same directory (`ws open`'s rule). A name alone
/// establishes nothing (Q.4).
fn identifies(registry: &registry::Registry, session: &str, project: &Path) -> bool {
    let Some(Some(recorded)) = registry.path_of(session) else {
        return false;
    };
    if Some(recorded) == project.to_str() {
        return true;
    }
    let other = Path::new(recorded);
    other.is_dir() && discover::resolve_loosely(other) == discover::resolve_loosely(project)
}

/// Every row, in the order they are shown, with what each run's supervisor is
/// (`records::runs::state`).
pub fn rows(prefs: &toml::Table) -> (Vec<Row>, bool) {
    rows_with(prefs, &crate::records::runs::state)
}

/// `rows`, with the question "what is this running record's supervisor?" given.
pub fn rows_with(
    prefs: &toml::Table,
    state_of: &dyn Fn(&Record) -> Option<State>,
) -> (Vec<Row>, bool) {
    let mut is_incomplete = false;
    let mut opened = Vec::new();
    // The registry, whole or not at all.
    let recorded = match registry::file() {
        Ok(file) => match registry::look(&file)
            .inspect(|found| opened = registry::directories(found).unwrap_or_default())
        {
            Ok(registry::Found::Absent) => None,
            Ok(registry::Found::Whole(registry)) => Some(registry),
            Ok(registry::Found::Refused(why)) => {
                say(&format!(
                    "the workspace registry ({}) is not used: {why}; the list may be incomplete, \
                     and is without the times it records",
                    file.display()
                ));
                None
            }
            Err(why) => {
                is_incomplete = true;
                say(&format!("{} {why}", registry::INCOMPLETE));
                None
            }
        },
        Err(why) => {
            say(&format!("the workspace registry cannot be found: {why}"));
            None
        }
    };
    // What holds workspaces, and what is live in it.
    let live = match sessions::listing(sessions::mux(Some(prefs))) {
        Ok(live) => Some(live),
        Err(why) => {
            say(&format!(
                "{why}, so which workspaces are live is not known: each is shown as unknown"
            ));
            None
        }
    };
    let runs = runs();
    let mut projects = discover::discover(prefs, opened);
    for record in &runs {
        let cwd = PathBuf::from(record.text("cwd").unwrap_or_default());
        if cwd.is_dir() {
            let top = discover::toplevel(&cwd).unwrap_or_else(|| plain(&cwd));
            if !projects.iter().any(|project| project.path == top) {
                projects.push(discover::describe(top));
            }
        }
    }
    let state = paths::state_dir().ok();
    let notes_here = match &state {
        Some(state) => match notes::readable_directory(state) {
            Ok(there) => there,
            Err(why) => {
                say(&format!(
                    "the notes directory ({}) is not read: {why}; the projects are listed \
                     without their notes",
                    notes::directory(state).display()
                ));
                false
            }
        },
        None => false,
    };
    let git = process::which("git");
    if git.is_none() {
        say("git is not on PATH, so whether each project has changes is not known (unknown)");
    }
    let mut malformed_said = BTreeSet::new();
    let mut said_malformed = |whose: String, what: &str, shown: &str| {
        if malformed_said.insert(whose.clone()) {
            say(&format!(
                "{whose} has {what} that is not a time ({shown}); it is not used"
            ));
        }
    };
    let mut rows = Vec::with_capacity(projects.len());
    for project in projects {
        let session = identity::of(&project).ok();
        let related: Vec<&Record> = runs
            .iter()
            .filter(|record| {
                inside(
                    Path::new(record.text("cwd").unwrap_or_default()),
                    &project.path,
                )
            })
            .collect();
        // When: the registry's entry for this directory, then each related run's start.
        let mut times = Vec::new();
        if let (Some(registry), Some(session)) = (&recorded, &session)
            && identifies(registry, session, &project.path)
        {
            let time = registry
                .opened_of(session)
                .map_or(Time::Missing, time_of_text);
            if let Time::Malformed(shown) = &time {
                said_malformed(
                    format!("the workspace registry's entry {session}"),
                    "an opening time",
                    shown,
                );
            }
            times.push(time);
        }
        for record in &related {
            let time = time_of(record.get("started"));
            if let Time::Malformed(shown) = &time {
                said_malformed(
                    format!("the runs record {}", record.id),
                    "a start time",
                    shown,
                );
            }
            times.push(time);
        }
        let (when, opened) = match latest(times) {
            Some((when, text)) => (Some(when), text),
            None => (None, String::new()),
        };
        let label = project.label().to_string_lossy().into_owned();
        let note = match (&state, &session) {
            (Some(state), Some(session)) if notes_here => {
                let file = notes::file(state, session);
                match notes::read(&file) {
                    notes::Read::Absent => String::new(),
                    notes::Read::Text(text) => text,
                    notes::Read::Refused(why) => {
                        say(&format!(
                            "the note for {label} ({}) is not shown: {why}",
                            file.display()
                        ));
                        String::new()
                    }
                }
            }
            _ => String::new(),
        };
        let dirty = match &git {
            Some(git) => match changes(git, &project.path) {
                Ok(dirty) => Some(dirty),
                Err(why) => {
                    say(&format!(
                        "{}: {why}, so whether it has changes is not known (unknown)",
                        project.path.display()
                    ));
                    None
                }
            },
            None => None,
        };
        let failed_run = related
            .iter()
            .find(|record| failed(record))
            .map(|record| record.id.clone())
            .unwrap_or_default();
        let (running, unverified) = by_state(&related, state_of);
        let shown_session = match (&live, &session) {
            (Some(live), Some(session)) => sessions::state_of(live, session).to_string(),
            (Some(_), None) => String::new(),
            (None, _) => "unknown".to_string(),
        };
        let resolved = discover::resolve_loosely(&project.path);
        rows.push(Row {
            project,
            resolved,
            session: shown_session,
            dirty,
            opened,
            when,
            note,
            failed_run,
            running,
            unverified,
        });
    }
    // Dated rows first, newest first; then the rest; a stable sort keeps discovery's
    // order among equals.
    rows.sort_by(|a, b| match (a.when, b.when) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    (rows, is_incomplete)
}

/// A row as the JSON of `--json` holds it: the Python's members in its order, then
/// `unverified` (L4). `dirty` is null when it is not known (Q.5).
fn row_json(row: &Row) -> Json {
    let texts = |ids: &[String]| Json::Array(ids.iter().map(|id| Json::text(id.clone())).collect());
    Json::Object(vec![
        (
            "path".to_string(),
            Json::text(row.project.path.to_string_lossy()),
        ),
        (
            "label".to_string(),
            Json::text(row.project.label().to_string_lossy()),
        ),
        ("session".to_string(), Json::text(row.session.clone())),
        ("branch".to_string(), Json::text(row.project.branch.clone())),
        (
            "dirty".to_string(),
            row.dirty.map_or(Json::Null, Json::Bool),
        ),
        ("opened".to_string(), Json::text(row.opened.clone())),
        ("note".to_string(), Json::text(row.note.clone())),
        ("failed_run".to_string(), Json::text(row.failed_run.clone())),
        ("running".to_string(), texts(&row.running)),
        ("unverified".to_string(), texts(&row.unverified)),
    ])
}

/// `--json`: the rows as Python's `json.dumps(rows, indent=2)` writes them (ASCII, a
/// character beyond the BMP as a surrogate pair), and a line break.
pub fn as_json(rows: &[Row]) -> String {
    json::write_indented(&Json::Array(rows.iter().map(row_json).collect()), 2)
        .unwrap_or_else(|_| "[]\n".to_string())
}

/// A row as it is shown, without its path: label, branch with `*` when it has changes
/// (`?` when that is not known), session, when, the running jobs, the newest failed run,
/// the note on one line.
pub fn shown(row: &Row) -> String {
    let mark = match row.dirty {
        Some(true) => "*",
        Some(false) => "",
        None => "?",
    };
    format!(
        "{}  {}{mark}  {}  {}  jobs={}  failed={}  {}",
        row.project.label().to_string_lossy(),
        row.project.branch,
        row.session,
        row.opened,
        row.running.len(),
        if row.failed_run.is_empty() {
            "-"
        } else {
            &row.failed_run
        },
        row.note.replace('\n', " ")
    )
}

/// A row's line for `--list`: its path, a tab, what is shown.
pub fn line(row: &Row) -> String {
    format!("{}\t{}", row.project.path.to_string_lossy(), shown(row))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, members: &str) -> Record {
        Record {
            id: id.to_string(),
            dir: PathBuf::from(id),
            value: json::read(members).unwrap(),
        }
    }

    /// Q.3: equal instants in different offsets are equal; fractions count; a later
    /// instant wins whatever its text sorts as; of equal ones the first is kept.
    #[test]
    fn times_are_compared_by_their_instant() {
        let at = |text: &str| time_of_text(text);
        assert_eq!(
            latest([
                at("2025-03-10T08:00:00-05:00"),
                at("2025-03-10T13:00:00+00:00")
            ])
            .unwrap()
            .1,
            "2025-03-10T08:00:00-05:00",
            "the same instant: the first is kept"
        );
        assert_eq!(
            latest([
                at("2025-03-10T13:00:00+00:00"),
                at("2025-03-10T08:00:00.5-05:00")
            ])
            .unwrap()
            .1,
            "2025-03-10T08:00:00.5-05:00",
            "half a second later"
        );
        assert_eq!(
            latest([
                at("2025-03-10T09:00:00+00:00"),
                at("2025-03-10T10:00:00+05:00")
            ])
            .unwrap()
            .1,
            "2025-03-10T09:00:00+00:00",
            "10:00 at +05:00 is 05:00 UTC, earlier, though its text sorts later"
        );
        assert_eq!(latest([at("yesterday"), at(""), Time::Missing]), None);
        assert_eq!(
            latest([at("yesterday"), at("2024-01-01T00:00:00+00:00")])
                .unwrap()
                .1,
            "2024-01-01T00:00:00+00:00",
            "a malformed time outranks no valid one"
        );
        assert!(matches!(at("yesterday"), Time::Malformed(text) if text == "yesterday"));
        assert_eq!(at(""), Time::Missing);
        assert!(
            matches!(at("2025-03-10T08:00:00"), Time::Malformed(_)),
            "no offset: not an instant"
        );
        assert_eq!(time_of(None), Time::Missing);
        assert_eq!(time_of(Some(&Json::Null)), Time::Missing);
        assert_eq!(
            time_of(Some(&Json::Number("5".into()))),
            Time::Malformed("5".into())
        );
    }

    /// L10: only a JSON integer other than 0, within a status.
    #[test]
    fn a_failed_run_has_an_integer_exit_code_other_than_zero() {
        for (code, want) in [
            ("3", true),
            ("-15", true),
            ("255", true),
            ("4294967295", true),
            ("-2147483648", true),
            ("0", false),
            ("-0", false),
            ("0.0", false),
            ("1.5", false),
            ("1e3", false),
            ("4294967296", false),
            ("-2147483649", false),
            ("1180591620717411303424", false),
            ("true", false),
            ("false", false),
            ("\"0\"", false),
            ("\"abc\"", false),
            ("null", false),
            ("[]", false),
            ("{}", false),
        ] {
            let r = record("r", &format!("{{\"exit_code\": {code}}}"));
            assert_eq!(failed(&r), want, "{code}");
        }
        assert!(!failed(&record("r", "{}")), "absent");
    }

    /// Q.1E: `running` (and `jobs=N`) holds only verified supervisors, `unverified` only
    /// unverified ones; unknown and interrupted ones are in neither, and so is a record
    /// that does not say it is running.
    #[test]
    fn each_record_is_listed_by_what_its_supervisor_is() {
        let records: Vec<Record> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|id| record(id, "{}"))
            .collect();
        let related: Vec<&Record> = records.iter().collect();
        let state_of = |record: &Record| match record.id.as_str() {
            "a" => Some(State::Running),
            "b" => Some(State::Unverified),
            "c" => Some(State::Unknown("not identified".to_string())),
            "d" => Some(State::Interrupted),
            _ => None,
        };
        assert_eq!(
            by_state(&related, &state_of),
            (vec!["a".to_string()], vec!["b".to_string()])
        );
    }

    #[test]
    fn a_run_is_related_by_its_path_components() {
        assert!(inside(Path::new("/p/alpha"), Path::new("/p/alpha")));
        assert!(inside(Path::new("/p/alpha/src/"), Path::new("/p/alpha")));
        assert!(inside(Path::new("/p//alpha/./src"), Path::new("/p/alpha")));
        assert!(!inside(Path::new("/p/alpha-wt"), Path::new("/p/alpha")));
        assert!(!inside(Path::new("/p"), Path::new("/p/alpha")));
        assert_eq!(
            inside(Path::new("/P/Alpha/x"), Path::new("/p/alpha")),
            cfg!(windows)
        );
    }

    fn a_row(when: Option<&str>, label: &str) -> Row {
        let time = when.map(|text| DateTime::parse_from_rfc3339(text).unwrap());
        Row {
            project: discover::describe(PathBuf::from(format!("/nowhere/{label}"))),
            resolved: PathBuf::from(format!("/nowhere/{label}")),
            session: String::new(),
            dirty: Some(false),
            opened: when.unwrap_or_default().to_string(),
            when: time,
            note: String::new(),
            failed_run: String::new(),
            running: Vec::new(),
            unverified: Vec::new(),
        }
    }

    /// The JSON is the Python's, member for member, with `unverified` last and `dirty`
    /// null where it is not known.
    #[test]
    fn the_json_is_the_pythons_with_the_decided_changes() {
        let mut row = a_row(Some("2025-03-10T08:00:00+00:00"), "a");
        row.note = "two\nlines \u{1f600}".to_string();
        row.dirty = None;
        row.unverified = vec!["x".to_string()];
        assert_eq!(
            as_json(&[row]),
            "[\n  {\n    \"path\": \"/nowhere/a\",\n    \"label\": \"a\",\n    \"session\": \"\",\n    \"branch\": \"\",\n    \"dirty\": null,\n    \"opened\": \"2025-03-10T08:00:00+00:00\",\n    \"note\": \"two\\nlines \\ud83d\\ude00\",\n    \"failed_run\": \"\",\n    \"running\": [],\n    \"unverified\": [\n      \"x\"\n    ]\n  }\n]\n"
        );
        assert_eq!(as_json(&[]), "[]\n");
    }

    #[test]
    fn a_row_says_what_is_not_known() {
        let mut row = a_row(None, "a");
        row.dirty = None;
        row.session = "unknown".to_string();
        row.note = "one\ntwo".to_string();
        assert_eq!(shown(&row), "a  ?  unknown    jobs=0  failed=-  one two");
        row.dirty = Some(true);
        row.running = vec!["r".to_string()];
        row.failed_run = "f".to_string();
        assert_eq!(shown(&row), "a  *  unknown    jobs=1  failed=f  one two");
    }
}
