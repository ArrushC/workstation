//! investigate/registry-gap, never merged: the recorded runs, the first two controls and the
//! injected cases of `design.md` (beside this file in the kit). It is copied to
//! `crates/ws/tests/` of two versions of `ws` whose `core/fs.rs` has the kit's recorder, and
//! is the same file in both.
//!
//! - `recorded_run`: T7 of `registry_lock.rs`, with the recorder added.
//! - `control_gap`, `control_quiet`: the reader sees a gap that is there, and none that is not.
//! - `e0` to `e6`: what `ws` does after a rename that failed because this kit made it fail.
//!
//! **Evidence.** Each test writes what it saw before it asserts anything: on its output, and
//! in the file that `GAP_EVIDENCE` names (new, absolute, outside its world). A line is
//! `gap-evidence: <what> <JSON>`; the last one of what was seen is `gap-evidence: complete {}`.
//! In a run with an injection in it every line begins with `INJECTED`.
//!
//! **Isolation.** As every workspace test: each `ws` is started from a world closed off from
//! the machine (`World::released_command`, `refuse_unless_isolated`), and every path that it
//! is given is held to be inside that world before it is started (`outside`).

#[path = "support/worlds.rs"]
mod worlds;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use worlds::World;
use ws::core::fs;
use ws::core::fs::recording::{self, now};
use ws::workspace::json::{self as registry_json, Json};
use ws::workspace::registry::{self, Found, Registry};
use ws::workspace::{identity, lock};

// --- from registry_lock.rs, as they are there -------------------------------------------------
//
// Taken over from `crates/ws/tests/registry_lock.rs` (the same file in both versions): the
// constants, `closed_world`, `project_dir`, `elsewhere`, `text`, `state_dir`, `registry_file`,
// `session_of`, `open_cd`, `document`, `command`, `start`, `start_program`, `Running`,
// `Ended`, `drain`, `listing`, `temporaries`, `no_python` and `tally`. What was added is marked
// with "Added". What T7 does not need was left out.

/// How long one process may take before it is ended through its handle and the test fails.
const LIMIT: Duration = Duration::from_secs(60);

const SEED_NAME: &str = "seed-000000";
/// A registry with one entry, as `ws` writes one.
const SEED: &str = "{\n \"version\": 1,\n \"workspaces\": {\n  \"seed-000000\": {\n   \"path\": \"/seed\",\n   \"opened\": \"2026-01-01T00:00:00+00:00\"\n  }\n }\n}\n";
/// When the crate's writer says it opened something, from this test's own process.
const WHEN: &str = "2026-12-18T00:00:00+00:00";

/// The projects every world has, under `home/projects`.
const PROJECTS: [&str; 10] = [
    "alpha", "beta", "p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7",
];
const REGISTRY: &str = "workspaces.json";

/// A world closed off from the machine, with ten projects, three plain directories elsewhere,
/// no hand-back file (each `ws open --cd` prints its `cd`), a Python trap, and `holds/` for
/// the seams' directories and the holders' error output.
fn closed_world(case: &str) -> World {
    World::build("lock", case, &|world: &World| {
        world.write("only-world-path", "");
        world.write("no-ws-out", "");
        world.stand_in("python-trap");
        world.write("fake/python-trap.exit", "97\n");
        for name in PROJECTS {
            world.project(&format!("home/projects/{name}"));
        }
        for name in ["other", "wa", "wb"] {
            std::fs::create_dir_all(elsewhere(world, name)).unwrap();
        }
        std::fs::create_dir_all(world.root.join("holds")).unwrap();
        // Added: where each `ws` appends its record, in the world and beside its state.
        std::fs::create_dir_all(record_dir(world)).unwrap();
    })
}

fn project_dir(world: &World, name: &str) -> PathBuf {
    world.root.join("home").join("projects").join(name)
}

fn elsewhere(world: &World, name: &str) -> PathBuf {
    world.root.join("home").join("elsewhere").join(name)
}

fn text(path: &Path) -> String {
    path.to_str()
        .expect("a world's paths are Unicode")
        .to_string()
}

fn state_dir(world: &World) -> PathBuf {
    world.root.join("state")
}

fn registry_file(world: &World) -> PathBuf {
    state_dir(world).join(REGISTRY)
}

/// The session name `ws` gives the project `name`.
fn session_of(world: &World, name: &str) -> String {
    identity::session_name(&project_dir(world, name), OsStr::new(name)).unwrap()
}

fn open_cd(word: &str) -> [&str; 4] {
    ["open", "--cd", "--", word]
}

/// `{"version": 1, "workspaces": {...}}` as the registry's writer lays it out, written
/// directly (no lock, no lock file).
fn document(entries: &[(&str, &str)]) -> String {
    let workspaces = entries
        .iter()
        .map(|(name, path)| {
            (
                name.to_string(),
                Json::Object(vec![
                    ("path".to_string(), Json::String(path.to_string())),
                    ("opened".to_string(), Json::String(WHEN.to_string())),
                ]),
            )
        })
        .collect();
    registry_json::write(&Json::Object(vec![
        ("version".to_string(), Json::Number("1".to_string())),
        ("workspaces".to_string(), Json::Object(workspaces)),
    ]))
    .unwrap()
}

/// `program` in `world` with `args`, the Python it could start a trap, and `more` set on top of
/// the world's environment (and the isolation asked again of what it then gets).
fn command(world: &World, program: &Path, args: &[&str], more: &[(&str, &OsStr)]) -> Command {
    let trap = world.stand_in("python-trap");
    let words: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut command = world.released_command(program, &trap, "zsh", &words);
    // Added: the kit's own variables are this test's, not the program's; and its record.
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GAP_")
        {
            command.env_remove(&name);
        }
    }
    command.env(recording::RECORD, record_dir(world));
    for (name, value) in more {
        command.env(name, value);
    }
    // (Asked again of the environment as it now is: `World::command`'s rule.)
    world.refuse_unless_isolated(&command);
    // Added: control 3, of every program before it is started.
    let outside = outside(world, &command);
    assert!(
        outside.is_empty(),
        "refused: outside the world: {outside:?}"
    );
    GIVEN.with(|given| given.borrow_mut().of(world, &command));
    command
}

/// This tree's `ws` started in `world`.
fn start(world: &World, args: &[&str], more: &[(&str, &OsStr)]) -> Running {
    start_program(world, Path::new(worlds::WS), args, more)
}

/// `program` started in `world`; what a person types is the world's `stdin`, when it has one.
fn start_program(world: &World, program: &Path, args: &[&str], more: &[(&str, &OsStr)]) -> Running {
    let typed = std::fs::read(world.root.join("stdin")).ok();
    Running::spawn(
        command(world, program, args, more),
        &format!("ws {}", args.join(" ")),
        typed,
    )
}

/// A process of this test's own, with its deadline.
struct Running {
    child: Child,
    what: String,
    started: Instant,
    deadline: Instant,
}

/// What a process came to (its output with `\r\n` made `\n`).
#[derive(Debug)]
struct Ended {
    // Added: which process it was, for its record.
    pid: u32,
    what: String,
    code: Option<i32>,
    out: String,
    err: String,
    took: Duration,
}

impl Ended {
    fn ok(&self) -> bool {
        self.code == Some(0)
    }

    fn said(&self) -> String {
        format!(
            "`{}` exited {:?} in {} ms",
            self.what,
            self.code,
            self.took.as_millis()
        )
    }
}

fn drain(pipe: Option<impl Read>) -> String {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
}

impl Running {
    fn spawn(mut command: Command, what: &str, typed: Option<Vec<u8>>) -> Running {
        if typed.is_some() {
            command.stdin(Stdio::piped());
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("`{what}` could not be started: {error}"));
        if let Some(typed) = typed
            && let Some(mut input) = child.stdin.take()
        {
            // It may not read all of it, or any: that is not the test's failure.
            let _ = input.write_all(&typed);
        }
        let started = Instant::now();
        Running {
            child,
            what: what.to_string(),
            started,
            deadline: started + LIMIT,
        }
    }

    /// What it came to, or `None` while it runs. Past its deadline it is ended through its own
    /// handle, and the test fails.
    fn poll(&mut self) -> Option<Ended> {
        match self
            .child
            .try_wait()
            .expect("a child of this test's can be asked")
        {
            Some(status) => Some(Ended {
                pid: self.child.id(),
                what: self.what.clone(),
                code: status.code(),
                took: self.started.elapsed(),
                out: drain(self.child.stdout.take()),
                err: drain(self.child.stderr.take()),
            }),
            None if Instant::now() > self.deadline => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!(
                    "`{}` did not end within {} s: ended through its own handle",
                    self.what,
                    LIMIT.as_secs()
                );
            }
            None => None,
        }
    }

    fn finish(mut self) -> Ended {
        loop {
            if let Some(ended) = self.poll() {
                return ended;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Running {
    /// Only on a failing test's way out: a process of this test's still running is ended
    /// through its own handle.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn temporaries(dir: &Path) -> Vec<String> {
    listing(dir)
        .into_iter()
        .filter(|name| name.contains(".ws-tmp-"))
        .collect()
}

/// The trap was never started: every `ws` here did its work itself.
fn no_python(world: &World) {
    assert!(
        !world.root.join("fake").join("python-trap.calls").exists(),
        "a Python was started"
    );
}

fn tally(ended: Ended, opened: &mut usize, failed: &mut Vec<String>) {
    if ended.ok() {
        *opened += 1;
    } else {
        failed.push(format!("{}: {}", ended.said(), ended.err.trim()));
    }
}

// --- the evidence -----------------------------------------------------------------------------

/// What a test saw, a line at a time: on its output, and in the file `GAP_EVIDENCE` names.
struct Evidence {
    begins: &'static str,
    file: Option<std::fs::File>,
}

impl Evidence {
    /// The first line says which test this is, of which tree, in which world. `injected`:
    /// something is made to fail in this run.
    fn of(test: &str, world: &World, injected: bool) -> Evidence {
        for name in [recording::INJECT, recording::RECORD] {
            assert!(
                std::env::var_os(name).is_none(),
                "{name} is set for this test's own process: it is only ever a `ws`'s"
            );
        }
        let file = std::env::var_os("GAP_EVIDENCE").map(|path| {
            let path = PathBuf::from(path);
            assert!(path.is_absolute(), "GAP_EVIDENCE is no absolute path");
            assert!(!path.starts_with(&world.root));
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        });
        let mut evidence = Evidence {
            begins: if injected { "INJECTED " } else { "" },
            file,
        };
        // (libtest has begun a line with this test's name.)
        println!();
        evidence.line(
            "run",
            json!({
                "test": test,
                "tree": env!("CARGO_MANIFEST_DIR"),
                "ws": worlds::WS,
                "system": std::env::consts::OS,
                "pid": std::process::id(),
                "recorder": recording::MARKER,
                "world": text(&world.root),
                "state": text(&state_dir(world)),
                "began": now(),
            }),
        );
        evidence
    }

    fn line(&mut self, what: &str, value: Value) {
        self.raw(&format!("{what} {value}"));
    }

    fn raw(&mut self, said: &str) {
        let line = format!("{}gap-evidence: {said}\n", self.begins);
        print!("{line}");
        if let Some(file) = &mut self.file {
            file.write_all(line.as_bytes())
                .expect("the evidence is written");
        }
    }

    /// Everything that was seen is written: what comes after this only judges it.
    fn complete(&mut self) {
        self.line("complete", json!({}));
        if let Some(file) = &self.file {
            file.sync_all().expect("the evidence is written");
        }
    }
}

// --- control 3: what a started program is given ------------------------------------------------

thread_local! {
    /// What the programs of this test were given (one test a process, one thread that starts).
    static GIVEN: RefCell<Given> = RefCell::default();
}

/// The programs started, and what the first of each kind of words was given.
#[derive(Default)]
struct Given {
    started: usize,
    first: Option<Value>,
}

impl Given {
    fn of(&mut self, world: &World, command: &Command) {
        self.started += 1;
        if self.first.is_none() {
            let given: BTreeMap<String, String> = command
                .get_envs()
                .filter_map(|(name, value)| Some((name, value?)))
                .map(|(name, value)| {
                    (
                        name.to_string_lossy().into_owned(),
                        world.normalise(&value.to_string_lossy()),
                    )
                })
                .collect();
            self.first = Some(json!(given));
        }
    }
}

/// Every path that `command` is given and that is not inside the world: its working directory,
/// each word that is a path, and each path in a variable set for it (`PATH`'s directories, the
/// injection's two). Not here: what it inherits (`inherited_paths` names those variables), and
/// the program itself, which the manifest holds.
fn outside(world: &World, command: &Command) -> Vec<String> {
    let inside = |path: &Path| {
        path.starts_with(&world.root) && !path.components().any(|part| part == Component::ParentDir)
    };
    let mut wrong = Vec::new();
    let mut held = |what: &str, value: &OsStr| {
        let path = Path::new(value);
        if path.is_absolute() && !inside(path) {
            wrong.push(format!("{what}: {}", path.display()));
        }
    };
    match command.get_current_dir() {
        Some(dir) => held("the working directory", dir.as_os_str()),
        None => held("the working directory", OsStr::new("/")),
    }
    for word in command.get_args() {
        held("a word", word);
    }
    for (name, value) in command.get_envs() {
        let (name, Some(value)) = (name.to_string_lossy(), value) else {
            continue;
        };
        if name == "PATH" {
            for dir in std::env::split_paths(value) {
                held("PATH", dir.as_os_str());
            }
        } else if name == recording::INJECT {
            for part in value.to_string_lossy().split('|') {
                held(&name, OsStr::new(part));
            }
        } else {
            held(&name, value);
        }
    }
    wrong
}

/// The names of the variables a started program inherits (neither set nor taken away for it)
/// and that hold an absolute path: the machine's own (`SystemRoot`, say). Said, not judged.
fn inherited_paths(world: &World) -> Vec<String> {
    let trap = world.stand_in("python-trap");
    let command = world.released_command(Path::new(worlds::WS), &trap, "zsh", &[]);
    let set: Vec<String> = command
        .get_envs()
        .map(|(name, _)| name.to_string_lossy().to_ascii_uppercase())
        .collect();
    let mut names: Vec<String> = std::env::vars_os()
        .filter(|(name, value)| {
            let name = name.to_string_lossy().to_ascii_uppercase();
            Path::new(value).is_absolute() && !set.contains(&name) && !name.starts_with("GAP_")
        })
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Control 3's line: every path given was inside (else nothing would have been started), and
/// the state directory is the world's.
fn control_3(evidence: &mut Evidence, world: &World) {
    let (started, first) = GIVEN.with(|given| {
        let given = given.borrow();
        (given.started, given.first.clone())
    });
    let state = state_dir(world);
    evidence.line(
        "control-3",
        json!({
            "holds": state.starts_with(&world.root) && state.is_dir(),
            "started": started,
            "state": text(&state),
            "given_to_the_first": first,
            "inherited_paths": inherited_paths(world),
        }),
    );
}

// --- the records of the writers ----------------------------------------------------------------

fn record_dir(world: &World) -> PathBuf {
    world.root.join("record")
}

/// One writer's record: its first line (who it is, and whether something was to fail), and
/// what it did.
#[derive(Default)]
struct Record {
    who: Vec<Value>,
    did: Vec<Value>,
    /// Lines that are no record of this kit's.
    unread: Vec<String>,
}

impl Record {
    /// The lines of a record. Whether a line begins with `INJECTED` is kept in it.
    fn read(lines: impl Iterator<Item = String>) -> Record {
        let mut record = Record::default();
        for line in lines {
            let (injected, plain) = match line.strip_prefix("INJECTED ") {
                Some(plain) => (true, plain),
                None => (false, line.as_str()),
            };
            match serde_json::from_str::<Value>(plain) {
                Ok(mut value) => {
                    value["line_begins_with_injected"] = json!(injected);
                    if value["what"] == "writer" {
                        record.who.push(value);
                    } else {
                        record.did.push(value);
                    }
                }
                Err(_) => record.unread.push(line),
            }
        }
        record
    }

    /// The record of the `ws` with this process id.
    fn of(world: &World, pid: u32) -> Record {
        let file = record_dir(world).join(format!("ws-{pid}.txt"));
        let text = std::fs::read_to_string(file).unwrap_or_default();
        Record::read(text.lines().map(str::to_string))
    }

    fn attempts(&self) -> impl Iterator<Item = &Value> {
        self.did.iter().filter(|line| line["what"] == "attempt")
    }

    fn write(&self, evidence: &mut Evidence, of: &str) {
        for line in self.who.iter().chain(&self.did) {
            evidence.line("writer", json!({"of": of, "line": line}));
        }
        for line in &self.unread {
            evidence.line("writer-unread", json!({"of": of, "line": line}));
        }
    }
}

// --- the reader --------------------------------------------------------------------------------

/// How often the names in the state directory are looked at in one gap: at its start, and
/// then every 100 ms, ten times in all.
const LISTINGS: usize = 10;
const BETWEEN_LISTINGS: u64 = 100_000_000;
/// Rows of refused reads that are kept (all are counted).
const REFUSALS: usize = 1000;

/// What one read came to.
enum Step {
    Whole,
    /// No file, as `registry::read` says `Absent`: by which step, and its raw error.
    Absent(&'static str, Option<i32>),
    /// `registry::read`'s `Refused`: by which step, the raw error if it was one, and why.
    Refused(&'static str, Option<i32>, String),
}

/// `registry::read`, step by step: the same calls on the file in the same order, and the same
/// answer. That function does not say which of its two steps found no file, nor with which
/// error; this copy of it does. (`src/workspace/registry.rs` is the same in both versions.)
fn read_in_steps(file: &Path) -> Step {
    match std::fs::symlink_metadata(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Step::Absent("look", error.raw_os_error());
        }
        Err(error) => {
            return Step::Refused(
                "look",
                error.raw_os_error(),
                format!("it cannot be looked at: {error}"),
            );
        }
        Ok(_) => {}
    }
    let second = std::fs::metadata(file);
    if !second.as_ref().is_ok_and(|meta| meta.is_file()) {
        let _ = fs::fingerprint(file, None);
        // (A file that went between the two looks is "not a file" to `registry::read`, and is
        // counted so here too. The raw error tells it apart.)
        return Step::Refused(
            "second look",
            second.err().and_then(|error| error.raw_os_error()),
            "it is not a file".to_string(),
        );
    }
    match std::fs::read(file) {
        Ok(bytes) => {
            let _ = fs::fingerprint(file, Some(&bytes));
            match interpreted(&bytes) {
                Ok(()) => Step::Whole,
                Err(why) => Step::Refused("content", None, why),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Step::Absent("read", error.raw_os_error())
        }
        Err(error) => Step::Refused(
            "read",
            error.raw_os_error(),
            format!("it cannot be read: {error}"),
        ),
    }
}

/// `registry.rs`'s `interpret` (which is private to it), as far as whether it is a whole
/// registry: the same two readers of JSON, and the same shape.
fn interpreted(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("it is empty".to_string());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not UTF-8".to_string())?;
    let doc = registry_json::read(text)?;
    if serde_json::from_str::<Value>(text).is_err() {
        return Err("it is not JSON".to_string());
    }
    let Json::Object(top) = &doc else {
        return Err("its root is not a table".to_string());
    };
    if !matches!(doc.get("version"), Some(Json::Number(version)) if version == "1") {
        return Err("it is not version 1".to_string());
    }
    if let Some((name, _)) = top
        .iter()
        .find(|(name, _)| name != "version" && name != "workspaces")
    {
        return Err(format!("it has a member `{name}`"));
    }
    let Some(Json::Object(workspaces)) = doc.get("workspaces") else {
        return Err("it has no table `workspaces`".to_string());
    };
    for (name, entry) in workspaces {
        let Json::Object(members) = entry else {
            return Err(format!("its entry `{name}` is not a table"));
        };
        for known in ["path", "opened"] {
            if let Some((_, value)) = members.iter().find(|(member, _)| member == known)
                && value.as_str().is_none()
            {
                return Err(format!(
                    "its entry `{name}` has a `{known}` that is not text"
                ));
            }
        }
    }
    Ok(())
}

/// Reads that follow each other and came to the same: no file (a *gap*), or a refusal.
///
/// Of a read only its start and its end are known, and the name was missing at some moment
/// between them. So of a gap four times are kept: the first read's start and end, and the last
/// one's. The name was missing at the latest at `first_end`, and still at `last_start`.
struct Row {
    first_start: u64,
    first_end: u64,
    last_start: u64,
    last_end: u64,
    reads: usize,
    /// How many reads each step stopped, and each raw error.
    steps: BTreeMap<&'static str, usize>,
    errors: BTreeMap<String, usize>,
    /// Of a refusal: the first reason.
    why: Option<String>,
    /// The start of the read before and what it came to, and the start of the one after.
    before: Option<(u64, &'static str)>,
    after: Option<u64>,
    /// The names in the state directory: when the look began, when it ended, what it saw.
    names: Vec<(u64, u64, Value)>,
}

impl Row {
    fn new(start: u64, end: u64, before: Option<(u64, &'static str)>, why: Option<String>) -> Row {
        Row {
            first_start: start,
            first_end: end,
            last_start: start,
            last_end: end,
            reads: 0,
            steps: BTreeMap::new(),
            errors: BTreeMap::new(),
            why,
            before,
            after: None,
            names: Vec::new(),
        }
    }

    fn add(&mut self, start: u64, end: u64, step: &'static str, raw: Option<i32>) {
        self.last_start = start;
        self.last_end = end;
        self.reads += 1;
        *self.steps.entry(step).or_default() += 1;
        let raw = raw.map_or("none".to_string(), |raw| raw.to_string());
        *self.errors.entry(raw).or_default() += 1;
    }

    fn look_at_the_names(&mut self, state: &Path) {
        let begin = now();
        if self.names.len() >= LISTINGS
            || self
                .names
                .last()
                .is_some_and(|(last, _, _)| begin.saturating_sub(*last) < BETWEEN_LISTINGS)
        {
            return;
        }
        let names = match std::fs::read_dir(state) {
            Ok(entries) => {
                let mut names: Vec<String> = entries
                    .map(|entry| match entry {
                        Ok(entry) => entry.file_name().to_string_lossy().into_owned(),
                        Err(error) => format!("(an error: {:?})", error.raw_os_error()),
                    })
                    .collect();
                names.sort();
                json!(names)
            }
            Err(error) => json!({"error": error.raw_os_error()}),
        };
        self.names.push((begin, now(), names));
    }

    fn shown(&self) -> Value {
        let names: Vec<Value> = self
            .names
            .iter()
            .map(|(begin, end, names)| json!({"begin": begin, "end": end, "names": names}))
            .collect();
        json!({
            "first_start": self.first_start,
            "first_end": self.first_end,
            "last_start": self.last_start,
            "last_end": self.last_end,
            "reads": self.reads,
            "steps": self.steps,
            "errors": self.errors,
            "why": self.why,
            "before": self.before.map(|(at, _)| at),
            "before_was": self.before.map(|(_, what)| what),
            "after": self.after,
            "names": names,
        })
    }
}

/// T7's reader (one, without the lock, as fast as it can), with the recorder: one look at the
/// clock before each read, and a second one after a read that did not find a whole file.
struct Reader {
    file: PathBuf,
    state: PathBuf,
    reads: usize,
    whole: usize,
    absent: usize,
    refused: usize,
    gaps: Vec<Row>,
    refusals: Vec<Row>,
    /// Which row the last read belongs to: a gap, a refusal, or neither.
    in_gap: bool,
    in_refusal: bool,
    last: Option<(u64, &'static str)>,
    /// A file that says, once, that a read found nothing.
    answer: Option<PathBuf>,
}

impl Reader {
    fn new(world: &World) -> Reader {
        Reader {
            file: registry_file(world),
            state: state_dir(world),
            reads: 0,
            whole: 0,
            absent: 0,
            refused: 0,
            gaps: Vec::new(),
            refusals: Vec::new(),
            in_gap: false,
            in_refusal: false,
            last: None,
            answer: None,
        }
    }

    fn close_gap(&mut self, at: u64) {
        if std::mem::take(&mut self.in_gap)
            && let Some(row) = self.gaps.last_mut()
        {
            row.after = Some(at);
        }
    }

    fn close_refusal(&mut self, at: u64) {
        if std::mem::take(&mut self.in_refusal)
            && let Some(row) = self.refusals.last_mut()
        {
            row.after = Some(at);
        }
    }

    fn once(&mut self) {
        let start = now();
        let step = read_in_steps(&self.file);
        self.reads += 1;
        let came_to = match &step {
            Step::Whole => "whole",
            Step::Absent(..) => "absent",
            Step::Refused(..) => "refused",
        };
        match step {
            Step::Whole => {
                self.whole += 1;
                self.close_gap(start);
                self.close_refusal(start);
            }
            Step::Absent(step, raw) => {
                let end = now();
                self.absent += 1;
                self.close_refusal(start);
                if !std::mem::replace(&mut self.in_gap, true) {
                    self.gaps.push(Row::new(start, end, self.last, None));
                }
                if let Some(gap) = self.gaps.last_mut() {
                    gap.add(start, end, step, raw);
                    gap.look_at_the_names(&self.state);
                }
                if let Some(answer) = self.answer.take() {
                    std::fs::write(&answer, b"a read found nothing\n").expect("the answer");
                }
            }
            Step::Refused(step, raw, why) => {
                let end = now();
                self.refused += 1;
                self.close_gap(start);
                if self.refusals.len() < REFUSALS || self.in_refusal {
                    if !std::mem::replace(&mut self.in_refusal, true) {
                        self.refusals
                            .push(Row::new(start, end, self.last, Some(why)));
                    }
                    if let Some(row) = self.refusals.last_mut() {
                        row.add(start, end, step, raw);
                    }
                }
            }
        }
        self.last = Some((start, came_to));
    }

    fn write(&self, evidence: &mut Evidence, began: Instant) {
        evidence.line(
            "reads",
            json!({
                "reads": self.reads,
                "whole": self.whole,
                "absent": self.absent,
                "refused": self.refused,
                "gaps": self.gaps.len(),
                "seconds": began.elapsed().as_secs_f64(),
            }),
        );
        for (number, gap) in self.gaps.iter().enumerate() {
            let mut shown = gap.shown();
            shown["gap"] = json!(number + 1);
            evidence.line("gap", shown);
        }
        for refusal in &self.refusals {
            evidence.line("refusal", refusal.shown());
        }
    }
}

// --- the mapping ------------------------------------------------------------------------------

type Mapping = BTreeMap<String, String>;

fn mapping_of(registry: &Registry) -> Mapping {
    registry
        .names()
        .map(|name| {
            let path = registry.path_of(name).flatten().unwrap_or("(no path)");
            (name.to_string(), path.to_string())
        })
        .collect()
}

/// What is in the registry at `file`: every entry with its path, or that there is none, or why
/// it is not a whole one.
fn there(file: &Path) -> (Option<Mapping>, Value) {
    match registry::read(file).0 {
        Found::Whole(registry) => {
            let mapping = mapping_of(&registry);
            let shown = json!({"state": "whole", "entries": mapping});
            (Some(mapping), shown)
        }
        Found::Absent => (None, json!({"state": "absent", "entries": {}})),
        Found::Refused(why) => (None, json!({"state": "refused", "why": why, "entries": {}})),
    }
}

/// `there`, asked again every 100 ms for five seconds at most until it is a whole registry. For
/// the end of a run, when nothing writes any more: a file that is only out of sight for a while
/// comes back, and a lost one does not. How long it took, and what is there then.
fn there_later(file: &Path) -> (Option<Mapping>, Value) {
    let began = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let (mapping, mut shown) = there(file);
        if mapping.is_some() || began.elapsed() > Duration::from_secs(5) {
            shown["after_ms"] = json!(began.elapsed().as_millis() as u64);
            return (mapping, shown);
        }
    }
}

/// Every entry of `expected` that is not in `there` with its path.
fn missing(expected: &Mapping, there: Option<&Mapping>) -> Vec<String> {
    expected
        .iter()
        .filter(|(name, path)| there.and_then(|there| there.get(*name)) != Some(*path))
        .map(|(name, _)| name.clone())
        .collect()
}

// --- A and B: a recorded run ------------------------------------------------------------------

/// T7 (`t7_a_busy_writer_that_locks_starves_no_one_and_no_reader_sees_a_torn_file`) with the
/// recorder: the same writer (300 replacements under the lock, 5 ms apart), the same two
/// `ws open --cd` at a time, the same loop and one read a turn of it. What is asserted is what
/// T7 asserts, after everything was written down.
#[test]
fn recorded_run() {
    const REPLACEMENTS: usize = 300;
    let world = closed_world("recorded");
    let mut evidence = Evidence::of("recorded_run", &world, false);
    let (state, file) = (state_dir(&world), registry_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let wa = text(&elsewhere(&world, "wa"));
    let wb = text(&elsewhere(&world, "wb"));
    let mut reader = Reader::new(&world);
    let (mut started, mut opened) = (0usize, 0usize);
    let mut failed: Vec<String> = Vec::new();
    let mut opens: BTreeMap<String, usize> = BTreeMap::new();
    let mut pids: Vec<u32> = Vec::new();
    let began = Instant::now();
    let (written, writer_failed) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let (mut written, mut failed) = ([0usize; 2], Vec::new());
            for k in 0..REPLACEMENTS {
                // Two entries in turn, each `opened` in turn: every write changes the file.
                let (session, path) = if k % 2 == 0 {
                    ("wa-000000", &wa)
                } else {
                    ("wb-000000", &wb)
                };
                let when = if (k / 2) % 2 == 0 {
                    "2026-01-01T00:00:00+00:00"
                } else {
                    WHEN
                };
                match registry::record_at(&file, session, path, when, &|_| Ok(()), &mut |_| {}) {
                    Ok(()) => written[k % 2] += 1,
                    Err(why) => failed.push(why),
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (written, failed)
        });
        let mut count = |ended: Ended| {
            if ended.ok() {
                *opens.entry(ended.what.clone()).or_default() += 1;
            }
            pids.push(ended.pid);
            tally(ended, &mut opened, &mut failed);
        };
        let mut running: Vec<Running> = Vec::new();
        let mut turn = 0usize;
        loop {
            let done = writer.is_finished();
            let mut still = Vec::new();
            for mut one in running.drain(..) {
                match one.poll() {
                    Some(ended) => count(ended),
                    None => still.push(one),
                }
            }
            running = still;
            if done {
                break;
            }
            while running.len() < 2 {
                let name = ["alpha", "beta"][turn % 2];
                turn += 1;
                running.push(start(&world, &open_cd(name), &[]));
                started += 1;
            }
            reader.once();
        }
        for one in running {
            count(one.finish());
        }
        writer.join().expect("the writer thread")
    });

    // What is there, looked at first; then everything that was recorded.
    let (mapping, shown) = there(&file);
    let names = listing(&state);
    // (Not whole at the first look: looked at again, to tell a gap from a loss. What is asserted
    // below is of the first look all the same.)
    let later = mapping.is_none().then(|| there_later(&file).1);
    reader.write(&mut evidence, began);
    let total: usize = written.iter().sum();
    evidence.line(
        "replacements",
        json!({
            "asked": REPLACEMENTS,
            "written": total,
            "wa-000000": written[0],
            "wb-000000": written[1],
            "failed": writer_failed,
        }),
    );
    evidence.line(
        "opens",
        json!({"started": started, "recorded": opened, "by_word": opens, "failed": failed}),
    );
    let own = Record::read(recording::taken().into_iter());
    own.write(&mut evidence, "the writer in the test");
    let mut recorded_by_opens = own.who.len();
    pids.sort_unstable();
    pids.dedup();
    let mut records = 0usize;
    for pid in pids {
        let record = Record::of(&world, pid);
        records += record.who.len();
        record.write(&mut evidence, "an opened ws");
    }
    recorded_by_opens += records;
    // Each open that says it recorded has one record of its own, and the writer has one.
    evidence.line(
        "records",
        json!({
            "writers": recorded_by_opens,
            "of_opens": records,
            "opens_that_recorded": opened,
            "whole": records >= opened && own.who.len() == 1,
        }),
    );
    let expected: Mapping = [
        (SEED_NAME.to_string(), "/seed".to_string()),
        (
            session_of(&world, "alpha"),
            text(&project_dir(&world, "alpha")),
        ),
        (
            session_of(&world, "beta"),
            text(&project_dir(&world, "beta")),
        ),
        ("wa-000000".to_string(), wa.clone()),
        ("wb-000000".to_string(), wb.clone()),
    ]
    .into();
    let missing = missing(&expected, mapping.as_ref());
    evidence.line("mapping-expected", json!({"entries": expected}));
    evidence.line("mapping-there", shown);
    if let Some(later) = later {
        evidence.line("mapping-there-later", later);
    }
    evidence.line("missing", json!({"entries": missing}));
    evidence.line("names", json!({"names": names}));
    control_3(&mut evidence, &world);
    evidence.complete();

    assert!(failed.is_empty(), "an open did not record: {failed:?}");
    assert_eq!(opened, started);
    assert_eq!(total, REPLACEMENTS, "{writer_failed:?}");
    assert!(missing.is_empty(), "missing at the end: {missing:?}");
    assert_eq!(
        (reader.absent, reader.refused),
        (0, 0),
        "a read found no file or a file it refuses"
    );
    assert!(temporaries(&state).is_empty());
    no_python(&world);
}

// --- controls 1 and 2 ---------------------------------------------------------------------------

/// A control's line, then its assertion.
fn control(evidence: &mut Evidence, number: u32, wrong: &[String]) {
    evidence.line(
        &format!("control-{number}"),
        json!({"holds": wrong.is_empty(), "why": wrong}),
    );
    evidence.complete();
    assert!(
        wrong.is_empty(),
        "control {number} does not hold: {wrong:?}"
    );
}

/// `from` renamed to `to` by this test itself. Something can hold the file for a moment: it is
/// tried again, for ten seconds at most. The start of the first try and the end of the last.
fn moved(from: &Path, to: &Path) -> Result<(u64, u64), String> {
    let (start, began) = (now(), Instant::now());
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok((start, now())),
            Err(error)
                if matches!(error.raw_os_error(), Some(5) | Some(32))
                    && began.elapsed() < Duration::from_secs(10) =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(format!("the registry could not be moved: {error}")),
        }
    }
}

/// Waits until `count` is at least `least`, for a minute at most.
fn waited_for(count: &AtomicUsize, least: usize, what: &str) -> Result<(), String> {
    let began = Instant::now();
    while count.load(Ordering::SeqCst) < least {
        if began.elapsed() > Duration::from_secs(60) {
            return Err(format!("{what} did not come about in 60 s"));
        }
        std::thread::yield_now();
    }
    Ok(())
}

/// Control 1: the reader sees a gap that is there. This test itself moves the registry aside
/// (another name in the same directory), waits until the reader has said that a read found
/// nothing, and moves it back. No writer runs.
#[test]
fn control_gap() {
    const AROUND: usize = 1000;
    let world = closed_world("control-gap");
    let mut evidence = Evidence::of("control_gap", &world, false);
    let file = registry_file(&world);
    let aside = state_dir(&world).join("moved-aside");
    std::fs::write(&file, SEED).unwrap();
    let (whole, absent) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let mut reader = Reader::new(&world);
    let began = Instant::now();
    let moves = std::thread::scope(|scope| {
        let mover = scope.spawn(|| {
            waited_for(&whole, AROUND, "reads before the move")?;
            let away = moved(&file, &aside)?;
            // Whatever comes of the wait: it is moved back.
            let said = waited_for(&absent, 1, "a read that found nothing");
            let back = moved(&aside, &file)?;
            said.map(|()| (away, back))
        });
        let turn = |reader: &mut Reader| {
            reader.once();
            whole.store(reader.whole, Ordering::SeqCst);
            absent.store(reader.absent, Ordering::SeqCst);
        };
        while !mover.is_finished() {
            turn(&mut reader);
        }
        for _ in 0..AROUND {
            turn(&mut reader);
        }
        mover.join().expect("the thread that moves the registry")
    });
    reader.write(&mut evidence, began);
    let own = Record::read(recording::taken().into_iter());
    own.write(&mut evidence, "the test");
    let mut wrong = Vec::new();
    match &moves {
        Err(why) => wrong.push(why.clone()),
        Ok(((away_start, away_end), (back_start, back_end))) => {
            evidence.line(
                "moves",
                json!({
                    "aside_start": away_start,
                    "aside_end": away_end,
                    "back_start": back_start,
                    "back_end": back_end,
                }),
            );
            if reader.gaps.len() != 1 {
                wrong.push(format!("{} gaps, not one", reader.gaps.len()));
            }
            for gap in &reader.gaps {
                // (The name was missing at the latest at the end of the first read, and still
                // at the start of the last one: `Row`.)
                if gap.first_end < *away_start {
                    wrong.push("the gap begins before the move aside began".to_string());
                }
                if gap.last_start > *back_end {
                    wrong.push("the gap ends after the move back had ended".to_string());
                }
                if gap.errors.keys().any(|raw| raw != "2") {
                    wrong.push(format!("not error 2 alone: {:?}", gap.errors));
                }
                // The names as they were seen before the move back began.
                let seen: Vec<&Value> = gap
                    .names
                    .iter()
                    .filter(|(_, end, _)| end < back_start)
                    .map(|(_, _, names)| names)
                    .collect();
                if seen.is_empty() {
                    wrong.push("the names were not looked at in the gap".to_string());
                }
                for names in seen {
                    let has = |name: &str| {
                        names
                            .as_array()
                            .is_some_and(|names| names.iter().any(|one| one == name))
                    };
                    if has(REGISTRY) {
                        wrong.push("the registry's name is among the names seen".to_string());
                    }
                    if !has("moved-aside") {
                        wrong.push(format!("the names seen are not those there: {names}"));
                    }
                }
            }
        }
    }
    if own.attempts().any(|attempt| attempt["ok"] != true) {
        wrong.push("a failed attempt was recorded".to_string());
    }
    control_3(&mut evidence, &world);
    control(&mut evidence, 1, &wrong);
}

/// Control 2: the reader alone, for as many reads as T7 has at least, sees no gap.
#[test]
fn control_quiet() {
    const READS: usize = 20_000;
    let world = closed_world("control-quiet");
    let mut evidence = Evidence::of("control_quiet", &world, false);
    std::fs::write(registry_file(&world), SEED).unwrap();
    let mut reader = Reader::new(&world);
    let began = Instant::now();
    for _ in 0..READS {
        reader.once();
    }
    reader.write(&mut evidence, began);
    let own = Record::read(recording::taken().into_iter());
    own.write(&mut evidence, "the test");
    let mut wrong = Vec::new();
    if !reader.gaps.is_empty() || reader.absent != 0 {
        wrong.push(format!(
            "{} gaps, {} reads without a file",
            reader.gaps.len(),
            reader.absent
        ));
    }
    if own.attempts().next().is_some() {
        wrong.push("there was a writer".to_string());
    }
    control_3(&mut evidence, &world);
    control(&mut evidence, 2, &wrong);
}

// --- E: after a rename that was made to fail -------------------------------------------------------

/// What is made to fail in one `ws`: `WS_GAP_INJECT`'s four parts (`recording::INJECT`).
struct Asked<'a> {
    fails: &'a str,
    takes: bool,
    answer: Option<&'a Path>,
}

/// One injected case: its world, its evidence, and the registry it begins with.
struct Case {
    name: &'static str,
    world: World,
    evidence: Evidence,
    /// The registry's path as `rename_over` gets it: in the state directory as established.
    target: PathBuf,
    before: Mapping,
    /// What control 6 found wrong.
    misplaced: Vec<String>,
}

impl Case {
    /// The registry holds the seed, `wa` and `wb`, and what `more` names (projects).
    fn new(name: &'static str, injected: bool, more: &[&str]) -> Case {
        let world = closed_world(name);
        let evidence = Evidence::of(name, &world, injected);
        let mut before: Mapping = [
            (SEED_NAME.to_string(), "/seed".to_string()),
            ("wa-000000".to_string(), text(&elsewhere(&world, "wa"))),
            ("wb-000000".to_string(), text(&elsewhere(&world, "wb"))),
        ]
        .into();
        for name in more {
            before.insert(session_of(&world, name), text(&project_dir(&world, name)));
        }
        let entries: Vec<(&str, &str)> = before
            .iter()
            .map(|(name, path)| (name.as_str(), path.as_str()))
            .collect();
        std::fs::write(registry_file(&world), document(&entries)).unwrap();
        let established = lock::establish(&state_dir(&world)).unwrap();
        let mut case = Case {
            name,
            target: established.path().join(REGISTRY),
            world,
            evidence,
            before,
            misplaced: Vec::new(),
        };
        case.look("before anything");
        case
    }

    /// The names in the state directory and the registry's whole mapping, written down.
    fn look(&mut self, when: &str) -> Option<Mapping> {
        let names = listing(&state_dir(&self.world));
        let (mapping, shown) = there(&registry_file(&self.world));
        self.evidence
            .line("names", json!({"when": when, "names": names}));
        let mut shown = shown;
        shown["when"] = json!(when);
        self.evidence.line("mapping-there", shown);
        mapping
    }

    fn expect(&mut self, expected: &Mapping) {
        self.evidence
            .line("mapping-expected", json!({"entries": expected}));
    }

    /// `before`, and these projects.
    fn and(&self, projects: &[&str]) -> Mapping {
        let mut mapping = self.before.clone();
        for name in projects {
            mapping.insert(
                session_of(&self.world, name),
                text(&project_dir(&self.world, name)),
            );
        }
        mapping
    }

    /// The variable for `asked`. It is refused for a target or an answer outside this world.
    fn injection(&self, asked: &Asked) -> OsString {
        let inside = |path: &Path| {
            path.is_absolute()
                && path.starts_with(&self.world.root)
                && !path.components().any(|part| part == Component::ParentDir)
                && !text(path).contains('|')
        };
        assert!(
            inside(&self.target) && asked.answer.is_none_or(inside),
            "refused: an injection is only ever for a file of this test's own world"
        );
        format!(
            "{}|{}|{}|{}",
            asked.fails,
            if asked.takes { "yes" } else { "no" },
            asked.answer.map(text).unwrap_or_default(),
            text(&self.target)
        )
        .into()
    }

    /// One `ws`, started with what is asked to fail in it (`None`: the variable is not set).
    fn start(&self, words: &[&str], asked: Option<&Asked>) -> Running {
        match asked.map(|asked| self.injection(asked)) {
            None => start(&self.world, words, &[]),
            Some(value) => start(
                &self.world,
                words,
                &[(recording::INJECT, value.as_os_str())],
            ),
        }
    }

    /// What it came to and what it recorded, written down; and control 6 asked of its record.
    /// `writes`: it is to reach the registry's rename, so that it has a record.
    fn ended(&mut self, which: &str, ended: &Ended, asked: Option<&Asked>, writes: bool) {
        self.evidence.line(
            "process",
            json!({
                "which": which,
                "what": ended.what,
                "pid": ended.pid,
                "status": ended.code,
                "ms": ended.took.as_millis() as u64,
                "out": ended.out,
                "message": ended.err,
            }),
        );
        let record = Record::of(&self.world, ended.pid);
        record.write(&mut self.evidence, which);
        self.placed(which, &record, asked, writes);
    }

    /// Control 6 of one `ws`: by its record, what was made to fail is what was asked for, at
    /// the registry of this case and nowhere else; and nothing where nothing was asked for.
    fn placed(&mut self, which: &str, record: &Record, asked: Option<&Asked>, writes: bool) {
        let mut wrong = Vec::new();
        if writes && record.who.len() != 1 || record.who.len() > 1 {
            wrong.push(format!("{} records", record.who.len()));
        }
        if !record.unread.is_empty() {
            wrong.push("its record cannot be read".to_string());
        }
        let injected: Vec<&Value> = record
            .attempts()
            .filter(|attempt| !attempt["injected"].is_null())
            .collect();
        let marked = |line: &Value| line["line_begins_with_injected"] == true;
        match asked {
            None => {
                if record.who.iter().any(|who| !who["injection"].is_null()) || !injected.is_empty()
                {
                    wrong.push("something was injected".to_string());
                }
                if record.who.iter().chain(&record.did).any(marked) {
                    wrong.push("a line begins with INJECTED".to_string());
                }
            }
            Some(asked) => {
                let target = text(&self.target);
                if !record
                    .who
                    .iter()
                    .all(|who| who["injection"]["target"] == target.as_str())
                {
                    wrong.push("the injection is for another file".to_string());
                }
                if injected.iter().any(|one| one["to"] != target.as_str()) {
                    wrong.push("another file's rename was made to fail".to_string());
                }
                if injected.iter().any(|one| one["error"] != recording::ERROR) {
                    wrong.push("a failure has another error".to_string());
                }
                let all = record.attempts().count();
                let due = match asked.fails {
                    "every" => all,
                    number => number.parse().expect("a number"),
                };
                if injected.is_empty() || injected.len() != due {
                    wrong.push(format!(
                        "{} of {all} attempts were made to fail, not {}",
                        injected.len(),
                        asked.fails
                    ));
                }
                let taken: Vec<&&Value> = injected
                    .iter()
                    .filter(|one| !one["taken_away"].is_null())
                    .collect();
                let first = injected.first().is_some_and(|one| {
                    one["taken_away"]["removed"] == true
                        && one["to_there"] == false
                        && one["from_there"] == true
                });
                if asked.takes && !(taken.len() == 1 && first) {
                    wrong.push("the first failure did not take the name away".to_string());
                }
                if !asked.takes
                    && (!taken.is_empty() || injected.iter().any(|one| one["to_there"] != true))
                {
                    wrong.push("the target did not stay".to_string());
                }
                let answered = record
                    .attempts()
                    .filter(|one| one["waited_for_the_reader"]["answered"] == true)
                    .count();
                if answered != usize::from(asked.answer.is_some()) {
                    wrong.push(format!(
                        "the reader's answer was waited for {answered} times"
                    ));
                }
                if !record.who.iter().chain(&record.did).all(marked) {
                    wrong.push("a line does not begin with INJECTED".to_string());
                }
            }
        }
        self.misplaced
            .extend(wrong.iter().map(|why| format!("{which}: {why}")));
    }

    /// The last lines: controls 3 and 6, that everything was written, and then the judgement.
    /// `wrong` is what is not as it has to be; `none` why there is no result. A control (E0 to
    /// E3) that does not hold fails the test; that a finding does not hold does not.
    fn judged(mut self, control: bool, wrong: &[String], none: &[String]) {
        let mut none = none.to_vec();
        control_3(&mut self.evidence, &self.world);
        self.evidence.line(
            "control-6",
            json!({"holds": self.misplaced.is_empty(), "why": self.misplaced}),
        );
        none.extend(self.misplaced.iter().cloned());
        self.evidence.complete();
        let name = self.name.to_ascii_uppercase();
        let said = match (&none[..], wrong) {
            ([], []) => format!("judgement {name}: HOLDS"),
            ([], wrong) => format!("judgement {name}: DOES NOT HOLD: {}", wrong.join("; ")),
            (none, _) => format!("judgement {name}: NO RESULT: {}", none.join("; ")),
        };
        self.evidence.raw(&said);
        no_python(&self.world);
        assert!(none.is_empty(), "{said}");
        assert!(!control || wrong.is_empty(), "{said}");
    }
}

/// Every attempt fails, and the first of them takes the name away.
const TAKEN_AND_FAILED: Asked = Asked {
    fails: "every",
    takes: true,
    answer: None,
};

fn success(ended: &Ended, which: &str, wrong: &mut Vec<String>) {
    if !(ended.ok() && ended.out.contains("cd ")) {
        wrong.push(format!("the {which} did not succeed: {}", ended.said()));
    }
}

fn all_there(expected: &Mapping, there: Option<&Mapping>, wrong: &mut Vec<String>) {
    let lost = missing(expected, there);
    let left = there.map_or(0, BTreeMap::len);
    if !lost.is_empty() || left != expected.len() {
        wrong.push(format!(
            "{left} entries are there of {} expected; missing: {}",
            expected.len(),
            lost.join(", ")
        ));
    }
}

/// Whether a text says that the registry is missing (and not only that something failed).
fn says_it_is_missing(said: &str) -> bool {
    let said = said.to_lowercase();
    (said.contains("registry") || said.contains(REGISTRY))
        && [
            "missing",
            "not there",
            "no longer there",
            "is gone",
            "was lost",
        ]
        .iter()
        .any(|word| said.contains(word))
}

/// The first writer of a case whose every attempt fails: it has to be refused, or the case has
/// no result.
fn refused_for_good(ended: &Ended, none: &mut Vec<String>) {
    if ended.ok() {
        none.push(format!("the first writer succeeded: {}", ended.said()));
    }
}

/// E0 (control): nothing fails. A second writer records.
#[test]
fn e0() {
    let mut case = Case::new("e0", false, &[]);
    let expected = case.and(&["alpha", "beta"]);
    case.expect(&expected);
    let first = case.start(&open_cd("alpha"), None).finish();
    case.ended("the first writer", &first, None, true);
    case.look("after the first writer");
    let second = case.start(&open_cd("beta"), None).finish();
    case.ended("the second writer", &second, None, true);
    let after = case.look("at the end");
    let mut wrong = Vec::new();
    success(&first, "first writer", &mut wrong);
    success(&second, "second writer", &mut wrong);
    all_there(&expected, after.as_ref(), &mut wrong);
    case.judged(true, &wrong, &[]);
}

/// E1 (control): three attempts fail, the target stays.
#[test]
fn e1() {
    let mut case = Case::new("e1", true, &[]);
    let expected = case.and(&["alpha"]);
    case.expect(&expected);
    let asked = Asked {
        fails: "3",
        takes: false,
        answer: None,
    };
    let first = case.start(&open_cd("alpha"), Some(&asked)).finish();
    case.ended("the first writer", &first, Some(&asked), true);
    let after = case.look("at the end");
    let mut wrong = Vec::new();
    success(&first, "writer", &mut wrong);
    all_there(&expected, after.as_ref(), &mut wrong);
    case.judged(true, &wrong, &[]);
}

/// E2 (control): every attempt fails, the target stays. A second writer records.
#[test]
fn e2() {
    let mut case = Case::new("e2", true, &[]);
    let expected = case.and(&["beta"]);
    case.expect(&expected);
    let asked = Asked {
        fails: "every",
        takes: false,
        answer: None,
    };
    let first = case.start(&open_cd("alpha"), Some(&asked)).finish();
    case.ended("the first writer", &first, Some(&asked), true);
    let between = case.look("after the first writer");
    let second = case.start(&open_cd("beta"), None).finish();
    case.ended("the second writer", &second, None, true);
    let after = case.look("at the end");
    let mut wrong = Vec::new();
    if first.ok() || !first.err.contains("could not be written") {
        wrong.push("the first writer does not say that it could not be written".to_string());
    }
    if between.as_ref() != Some(&case.before) {
        wrong.push("the old registry is not whole after the first writer".to_string());
    }
    success(&second, "second writer", &mut wrong);
    all_there(&expected, after.as_ref(), &mut wrong);
    case.judged(true, &wrong, &[]);
}

/// E3 (control): the first attempt takes the name away and fails; the next one waits until the
/// reader beside it has said that it found nothing, and succeeds.
#[test]
fn e3() {
    const AROUND: usize = 1000;
    let mut case = Case::new("e3", true, &[]);
    let expected = case.and(&["alpha"]);
    case.expect(&expected);
    let answer = case.world.root.join("holds").join("the-reader-says");
    let asked = Asked {
        fails: "1",
        takes: true,
        answer: Some(&answer),
    };
    let mut reader = Reader::new(&case.world);
    reader.answer = Some(answer.clone());
    let began = Instant::now();
    for _ in 0..AROUND {
        reader.once();
    }
    let mut first = case.start(&open_cd("alpha"), Some(&asked));
    let first = loop {
        reader.once();
        if let Some(ended) = first.poll() {
            break ended;
        }
    };
    for _ in 0..AROUND {
        reader.once();
    }
    case.ended("the first writer", &first, Some(&asked), true);
    reader.write(&mut case.evidence, began);
    let after = case.look("at the end");
    let mut wrong = Vec::new();
    success(&first, "writer", &mut wrong);
    if reader.gaps.len() != 1 {
        wrong.push(format!("{} gaps, not one", reader.gaps.len()));
    }
    all_there(&expected, after.as_ref(), &mut wrong);
    case.judged(true, &wrong, &[]);
}

/// Every ordinary file of the world that is a whole registry with exactly this mapping.
fn registries(dir: &Path, wanted: &[&Mapping], found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            registries(&path, wanted, found);
        } else if meta.is_file()
            && meta.len() < 1_000_000
            && let Found::Whole(registry) = registry::read(&path).0
            && wanted.contains(&&mapping_of(&registry))
        {
            found.push(path);
        }
    }
}

/// E4: every attempt fails, and the first takes the name away. The directory is looked at: a
/// whole registry, the old or the new one, has to be somewhere, and the message has to name it.
#[test]
fn e4() {
    let mut case = Case::new("e4", true, &[]);
    let (old, new) = (case.before.clone(), case.and(&["alpha"]));
    case.expect(&old);
    let first = case
        .start(&open_cd("alpha"), Some(&TAKEN_AND_FAILED))
        .finish();
    case.ended("the first writer", &first, Some(&TAKEN_AND_FAILED), true);
    case.look("at the end");
    let mut found = Vec::new();
    registries(&case.world.root, &[&old, &new], &mut found);
    let shown: Vec<String> = found.iter().map(|path| text(path)).collect();
    let named = shown.iter().any(|path| first.err.contains(path));
    case.evidence.line(
        "whole-registries",
        json!({"in_the_whole_world": shown, "the_message_names_one": named}),
    );
    let (mut wrong, mut none) = (Vec::new(), Vec::new());
    refused_for_good(&first, &mut none);
    if found.is_empty() {
        wrong.push("no whole registry is left, neither the old one nor the new one".to_string());
    } else if !named {
        wrong.push("the message does not name the whole registry that is left".to_string());
    }
    case.judged(false, &wrong, &none);
}

/// E5: as E4; then a second `ws open --cd beta` in which nothing fails. All entries have to be
/// there, or it has to refuse and say what is missing.
#[test]
fn e5() {
    let mut case = Case::new("e5", true, &[]);
    let expected = case.and(&["beta"]);
    case.expect(&expected);
    let first = case
        .start(&open_cd("alpha"), Some(&TAKEN_AND_FAILED))
        .finish();
    case.ended("the first writer", &first, Some(&TAKEN_AND_FAILED), true);
    case.look("after the first writer");
    let second = case.start(&open_cd("beta"), None).finish();
    // (It may refuse before it writes anything: that would be one of the two right answers.)
    case.ended("the second writer", &second, None, second.ok());
    let after = case.look("at the end");
    let (mut wrong, mut none) = (Vec::new(), Vec::new());
    refused_for_good(&first, &mut none);
    if second.ok() {
        all_there(&expected, after.as_ref(), &mut wrong);
        if !wrong.is_empty() {
            wrong.insert(0, "the second writer succeeded".to_string());
        }
    } else if !says_it_is_missing(&second.err) {
        wrong.push("the second writer refused and does not say what is missing".to_string());
    }
    case.judged(false, &wrong, &none);
}

/// E6: as E4; then `ws resume --json` and `ws open --list`. Each has to say that the registry
/// is missing, or to show what it showed before. (The registry has a project here, `p7`, that
/// both list by it. Before the failure each is asked twice: only an answer that stays the same
/// by itself can be compared.)
#[test]
fn e6() {
    const ASKED: [&[&str]; 2] = [&["resume", "--json"], &["open", "--list"]];
    let mut case = Case::new("e6", true, &["p7"]);
    let before = case.before.clone();
    case.expect(&before);
    let ask = |case: &mut Case, when: &str| -> Vec<Ended> {
        ASKED
            .iter()
            .map(|words| {
                let ended = case.start(words, None).finish();
                case.ended(when, &ended, None, false);
                ended
            })
            .collect()
    };
    let earlier = ask(&mut case, "before");
    let again = ask(&mut case, "before, once more");
    let first = case
        .start(&open_cd("alpha"), Some(&TAKEN_AND_FAILED))
        .finish();
    case.ended("the first writer", &first, Some(&TAKEN_AND_FAILED), true);
    let later = ask(&mut case, "after");
    case.look("at the end");
    let (mut wrong, mut none) = (Vec::new(), Vec::new());
    refused_for_good(&first, &mut none);
    for ((earlier, again), later) in earlier.iter().zip(&again).zip(&later) {
        let shown = |ended: &Ended| (ended.code, ended.out.clone(), ended.err.clone());
        if !earlier.ok() || shown(earlier) != shown(again) {
            none.push(format!(
                "`{}` does not show the same twice before anything failed",
                earlier.what
            ));
        }
        if shown(earlier) != shown(later)
            && !says_it_is_missing(&later.err)
            && !says_it_is_missing(&later.out)
        {
            wrong.push(format!(
                "`{}` shows something else than before and does not say that the registry is \
                 missing (exit {:?})",
                later.what, later.code
            ));
        }
    }
    case.judged(false, &wrong, &none);
}
