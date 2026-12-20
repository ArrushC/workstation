//! Stage 2.6d, 0.1.20: the workspace registry's lock (`workspace/lock.rs`), held to the matrix
//! of plan 2.6d I (T1 to T15) with `ws` itself, `wsstore` (the crate's own writer, in a
//! process of its own) and the crate's functions as the writers.
//!
//! **Deterministic interleavings.** A writer is held inside its critical section by the
//! debug-only seam `WS_DEBUG_REGISTRY_HOLD=<dir>`: right after the registry is read under the
//! lock it makes `<dir>/held-<pid>` and waits for `<dir>/go`. Or the lock is held by a process
//! of this test's own (`wsstore registry-hold`, which says `held` and keeps it until its input
//! closes). Another writer is then started and seen waiting: on Linux it has the lock file open
//! (`/proc/<pid>/fd`), has not reached the critical section and is still running; elsewhere it
//! neither ends nor reaches it for half a second. Only then is the first let go. No sleep stands
//! for an ordering: every wait is for something seen, within a bound.
//!
//! **Isolation.** Every `ws` is started from a world closed off from the machine
//! (`only-world-path`, `World::released_command`, so `refuse_unless_isolated` is asked of the
//! environment it really gets), its Python a trap that exits 97 and is never started, its
//! standard input closed (or, for a person at a terminal, a file of the world's). Every process
//! is waited for under a deadline and, past it or on a failing test's way out, ended through
//! its own `Child` handle and nothing else. No recorded pid is signalled: a process is only
//! looked at (`/proc/<pid>/fd` of a child of this test's that has not been waited for).
//!
//! **Output.** Each count or measurement is one line on stdout beginning `t-matrix: <T#>: `
//! (run with `--nocapture` to see them). What a local file system cannot produce, and T15
//! without a released 0.1.19, is said in such a line, never claimed.
//!
//! Already held elsewhere and not repeated here: a writer that does not lock (the race
//! reference's seam, `registry_race_reference.rs`) still loses an update (its seamed cases run
//! with this tree's `ws`); the unit tests of `lock.rs` (the bound, the permanent errors told
//! apart, a lock file taken again after a replacement at the take, a nested take caught); the
//! frozen references' one exclusion (`open_reference.rs`, `resume_reference.rs`:
//! `the_lock_file_is_the_one_thing_the_records_are_not_compared_with`); `open_plan.rs`'s order
//! of effects with the directory and the caller's question asked again inside `record`.

#[path = "support/worlds.rs"]
mod worlds;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::fs::TryLockError;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use worlds::{Content, World};
use ws::core::owned;
use ws::workspace::args::{self as open_args, Open, Parsed};
use ws::workspace::json::{self, Json};
use ws::workspace::lock;
use ws::workspace::plan::execute::{self, Captured, Effects};
use ws::workspace::plan::{self, Facts, Kind, Layout};
use ws::workspace::prefs::Preferences;
use ws::workspace::registry::{self, Found, Registry};
use ws::workspace::sessions::{Live, Mux, Session, Shell};
use ws::workspace::{discover, identity};

const STORE: &str = env!("CARGO_BIN_EXE_wsstore");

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
/// The ones opened together, at most eight at once.
const OPENED: [&str; 8] = ["p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7"];
/// Rounds of writers started together (plan I, T1).
const ROUNDS: usize = 25;

const TAKEN: &str = "already recorded for another directory";
const LEFT: &str = "is left as it is";
const LOCK: &str = "workspaces.lock";
const REGISTRY: &str = "workspaces.json";

/// A bound a test outwaits (`WS_DEBUG_REGISTRY_LOCK_MS`), and what it is said as.
const SHORT: &str = "300";
const SHORT_SAID: &str = "300 ms";
/// A waiter's bound where the bound is not what is held: long enough that a slow machine
/// does not turn a deterministic interleaving into a refusal.
const PATIENT: &str = "30000";

/// The released 0.1.19's SHA-256, on each system it is released for (T15).
const RELEASED_LINUX: &str = "3156a18be29a6555cea59d76819e7a477987c6f78dad245ee21475a10ee4922b";
const RELEASED_WINDOWS: &str = "3cdf4d0fa6a49b26136d00982117d4cd8d3584b7a4861692594fce995c2bc1ff";

// --- worlds -------------------------------------------------------------------------------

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

fn lock_file(world: &World) -> PathBuf {
    state_dir(world).join(LOCK)
}

/// The session name `ws` gives the project `name`.
fn session_of(world: &World, name: &str) -> String {
    identity::session_name(&project_dir(world, name), OsStr::new(name)).unwrap()
}

fn open_cd(word: &str) -> [&str; 4] {
    ["open", "--cd", "--", word]
}

/// A git worktree as discovery sees one, at `dir`.
fn make_project(dir: &Path) {
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
}

/// Two directories of one label (`proj`), outside the projects' root, whose session names are
/// the same: a name is the label and 24 bits of a hash of the resolved path, so two are found
/// by trying (a few thousand, as a birthday bound says). Made git worktrees, and held to the
/// name the binary's own derivation gives them. Gives the two and the name.
fn colliding_pair(world: &World) -> (PathBuf, PathBuf, String) {
    let base = world.root.join("home").join("elsewhere").join("collide");
    std::fs::create_dir_all(&base).unwrap();
    let mut seen: HashMap<String, PathBuf> = HashMap::new();
    for n in 0..400_000u32 {
        let dir = base.join(format!("c{n}")).join("proj");
        let name = identity::session_name(&dir, OsStr::new("proj")).unwrap();
        if let Some(first) = seen.insert(name.clone(), dir.clone()) {
            for dir in [&first, &dir] {
                make_project(dir);
                assert_eq!(
                    identity::of(&discover::describe(dir.clone())),
                    Ok(name.clone()),
                    "{}",
                    dir.display()
                );
            }
            return (first, dir, name);
        }
    }
    panic!("no two directories of one session name among 400000");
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
    json::write(&Json::Object(vec![
        ("version".to_string(), Json::Number("1".to_string())),
        ("workspaces".to_string(), Json::Object(workspaces)),
    ]))
    .unwrap()
}

// --- the processes ------------------------------------------------------------------------

/// `program` in `world` with `args`, the Python it could start a trap, and `more` set on top of
/// the world's environment (and the isolation asked again of what it then gets).
fn command(world: &World, program: &Path, args: &[&str], more: &[(&str, &OsStr)]) -> Command {
    let trap = world.stand_in("python-trap");
    let words: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut command = world.released_command(program, &trap, "zsh", &words);
    for (name, value) in more {
        command.env(name, value);
    }
    // (Asked again of the environment as it now is: `World::command`'s rule.)
    world.refuse_unless_isolated(&command);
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

/// This tree's `ws`, run to its end.
fn ran(world: &World, args: &[&str], more: &[(&str, &OsStr)]) -> Ended {
    start(world, args, more).finish()
}

fn patient() -> (&'static str, &'static OsStr) {
    ("WS_DEBUG_REGISTRY_LOCK_MS", OsStr::new(PATIENT))
}

fn short() -> (&'static str, &'static OsStr) {
    ("WS_DEBUG_REGISTRY_LOCK_MS", OsStr::new(SHORT))
}

/// `wsstore <file> - registry <session> <path>`: the crate's writer (`registry::record_at`, which
/// takes the lock in the file's own directory) in a process of its own, started in `cwd`.
fn store_writer(
    file: &OsStr,
    session: &str,
    path: &str,
    cwd: &Path,
    more: &[(&str, &OsStr)],
) -> Running {
    let mut command = Command::new(STORE);
    command
        .arg(file)
        .args(["-", "registry", session, path])
        .current_dir(cwd)
        .env_remove("WS_DEBUG_REGISTRY_HOLD")
        .env_remove("WS_DEBUG_REGISTRY_LOCK_MS")
        .stdin(Stdio::null());
    for (name, value) in more {
        command.env(name, value);
    }
    Running::spawn(command, &format!("wsstore registry {session}"), None)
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

    fn pid(&self) -> u32 {
        self.child.id()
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

/// `wsstore registry-hold`: the production lock held by a process of this test's own, until
/// its input closes or it is ended through its handle. Its error output goes to a file of the
/// world's (a child it starts inherits it, and must not keep a pipe of this test's open).
struct Holder {
    child: Child,
    what: String,
    err: PathBuf,
}

/// The lock of the state directory spelt `spelling` (from `cwd`) taken by a holder of this
/// test's, with a child of its started while it holds when `child` names a directory; returns
/// once it has said `held`.
fn hold(world: &World, spelling: &OsStr, cwd: &Path, child: Option<&Path>) -> Holder {
    static HOLDERS: AtomicUsize = AtomicUsize::new(0);
    let n = HOLDERS.fetch_add(1, Ordering::Relaxed);
    let err = world.root.join("holds").join(format!("holder-{n}.err"));
    let mut command = Command::new(STORE);
    command.arg("registry-hold").arg(spelling);
    if let Some(dir) = child {
        command.arg(dir);
    }
    command
        .current_dir(cwd)
        .env_remove("WS_DEBUG_REGISTRY_HOLD")
        .env_remove("WS_DEBUG_REGISTRY_LOCK_MS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&err).unwrap());
    let what = format!("wsstore registry-hold {}", spelling.to_string_lossy());
    let mut child = command
        .spawn()
        .unwrap_or_else(|error| panic!("`{what}` could not be started: {error}"));
    let stdout = child.stdout.take().expect("its output");
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = std::io::BufReader::new(stdout).read_line(&mut line);
        let _ = said.send(line);
    });
    let holder = Holder { child, what, err };
    match heard.recv_timeout(Duration::from_secs(30)) {
        Ok(line) if line.trim() == "held" => holder,
        other => panic!(
            "`{}` did not say it held the lock ({other:?}): {}",
            holder.what,
            std::fs::read_to_string(&holder.err).unwrap_or_default()
        ),
    }
}

impl Holder {
    /// Its input closed: it lets go and ends, with 0.
    fn release(mut self) {
        drop(self.child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match self.child.try_wait().expect("a child of this test's") {
                Some(status) => {
                    assert!(
                        status.success(),
                        "`{}` ended {status}: {}",
                        self.what,
                        std::fs::read_to_string(&self.err).unwrap_or_default()
                    );
                    return;
                }
                // (Ended through its handle on the way out: `Drop`.)
                None if Instant::now() > deadline => {
                    panic!("`{}` did not end in 30 s after its input closed", self.what)
                }
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    }

    /// Ended through its own handle, while it holds.
    fn end_through_its_handle(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The hold seam: a directory of this world's that a writer started with `var()` makes
/// `held-<pid>` in, inside its critical section, and then waits for `go` in.
struct Seam {
    dir: PathBuf,
}

impl Seam {
    fn new(world: &World, name: &str) -> Seam {
        let dir = world.root.join("holds").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Seam { dir }
    }

    fn var(&self) -> (&'static str, &OsStr) {
        ("WS_DEBUG_REGISTRY_HOLD", self.dir.as_os_str())
    }

    fn held(&self, pid: u32) -> PathBuf {
        self.dir.join(format!("held-{pid}"))
    }

    /// Waits until `running` is inside its critical section (its `held-<pid>`).
    fn reached(&self, running: &mut Running) {
        let held = self.held(running.pid());
        let deadline = Instant::now() + Duration::from_secs(30);
        while !held.exists() {
            if let Some(ended) = running.poll() {
                panic!(
                    "`{}` ended before it reached the seam: {ended:?}",
                    running.what
                );
            }
            assert!(
                Instant::now() < deadline,
                "`{}` did not reach the seam in 30 s",
                running.what
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn go(&self) {
        std::fs::write(self.dir.join("go"), b"").unwrap();
    }
}

/// `waiting` seen waiting for the lock that another holds (Linux): it has the lock file open,
/// has not reached the critical section (`held`, its seam's file, when it has one) and is
/// still running. Says how it was seen.
#[cfg(target_os = "linux")]
fn seen_waiting(waiting: &mut Running, lock: &Path, held: Option<&Path>) -> &'static str {
    let outside = || held.is_none_or(|held| !held.exists());
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(ended) = waiting.poll() {
            panic!(
                "`{}` ended while another held the lock: {ended:?}",
                waiting.what
            );
        }
        assert!(
            outside(),
            "`{}` reached its critical section while another held the lock",
            waiting.what
        );
        if has_open(waiting.pid(), lock) {
            // Looked at once more: still running, still outside.
            if let Some(ended) = waiting.poll() {
                panic!(
                    "`{}` ended while another held the lock: {ended:?}",
                    waiting.what
                );
            }
            assert!(outside());
            return "it has the lock file open, has not reached its critical section, and runs";
        }
        assert!(
            Instant::now() < deadline,
            "`{}` was not seen waiting in 30 s",
            waiting.what
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// `waiting` seen waiting for the lock that another holds (not Linux, where another process's
/// descriptors are not looked at here): for half a second it neither ends nor reaches the
/// critical section.
#[cfg(not(target_os = "linux"))]
fn seen_waiting(waiting: &mut Running, lock: &Path, held: Option<&Path>) -> &'static str {
    let _ = lock;
    let until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < until {
        if let Some(ended) = waiting.poll() {
            panic!(
                "`{}` ended while another held the lock: {ended:?}",
                waiting.what
            );
        }
        assert!(
            held.is_none_or(|held| !held.exists()),
            "`{}` reached its critical section while another held the lock",
            waiting.what
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    "for 500 ms it neither ended nor reached its critical section"
}

/// Whether the process `pid` (a child of this test's, not yet waited for) has `file` open.
#[cfg(target_os = "linux")]
fn has_open(pid: u32, file: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(target) = std::fs::symlink_metadata(file) else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        // (Followed: what the descriptor is open on.)
        std::fs::metadata(entry.path())
            .is_ok_and(|meta| meta.dev() == target.dev() && meta.ino() == target.ino())
    })
}

/// Waits until the stand-in's record `calls` has `nth` lines, and gives the `nth`; `running`
/// must not end first.
#[cfg(unix)]
fn nth_call(running: &mut Running, calls: &Path, nth: usize) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(text) = std::fs::read_to_string(calls)
            && let Some(line) = text.lines().nth(nth - 1)
        {
            return line.to_string();
        }
        if let Some(ended) = running.poll() {
            panic!("`{}` ended before call {nth}: {ended:?}", running.what);
        }
        assert!(Instant::now() < deadline, "no call {nth} in 30 s");
        std::thread::sleep(Duration::from_millis(1));
    }
}

// --- what is there ------------------------------------------------------------------------

/// The registry, which must be whole and strict JSON whatever reads it.
fn whole(file: &Path) -> Registry {
    let registry = registry::load(file)
        .unwrap_or_else(|why| panic!("the registry is not whole: {why}"))
        .expect("the registry is there");
    let text = std::fs::read_to_string(file).unwrap();
    serde_json::from_str::<serde_json::Value>(&text).expect("the registry is strict JSON");
    registry
}

fn names(registry: &Registry) -> Vec<String> {
    let mut names: Vec<String> = registry.names().map(str::to_string).collect();
    names.sort();
    names
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.sort();
    names
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Everything under the world's state directory as `World::seen_of` lists it, unfiltered: each
/// file's bytes, each directory, each link's target, with its Unix mode.
#[cfg(unix)]
fn state_entries(world: &World) -> BTreeMap<String, (Content, u32)> {
    let nothing = std::process::Output {
        status: Default::default(),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    world
        .seen_of(&nothing)
        .state
        .into_iter()
        .filter(|(path, _)| path.starts_with("state/"))
        .collect()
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

fn say(t: &str, line: impl Display) {
    println!("t-matrix: {t}: {line}");
}

/// What the lock file is to another opener now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lock {
    /// No lock file.
    Absent,
    /// There, and taken by nobody.
    Free,
    /// There, and held.
    Held,
}

/// Whether the lock at `lock` is held now: tried through a handle of this test's own (another
/// handle than any holder's, in this process or another), and let go at once.
fn lock_state(lock: &Path) -> Lock {
    match std::fs::symlink_metadata(lock) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Lock::Absent,
        Err(error) => panic!("{}: {error}", lock.display()),
        Ok(meta) => assert!(meta.is_file(), "{} is not a file", lock.display()),
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap_or_else(|error| panic!("{}: {error}", lock.display()));
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            Lock::Free
        }
        Err(TryLockError::WouldBlock) => Lock::Held,
        Err(TryLockError::Error(error)) => panic!("{}: {error}", lock.display()),
    }
}

/// The next take of the lock of `state`, from this test's own process: how long it took.
fn next_take(state: &Path) -> Duration {
    let started = Instant::now();
    let guard = lock::take(state).unwrap_or_else(|why| panic!("the next take was refused: {why}"));
    let took = started.elapsed();
    drop(guard);
    took
}

/// Within what the next take after a holder ended must succeed: at once on Unix (the system
/// lets go when the last descriptor closes); on Windows within the bound, which absorbs the
/// system's delay in letting go of a dead process's lock.
fn at_once() -> Duration {
    if cfg!(unix) {
        Duration::from_secs(2)
    } else {
        Duration::from_secs(10)
    }
}

/// D's first row, as said: another `ws` holds it past the bound `span`, the lock file as
/// configured.
fn contention(span: &str, lock: &Path) -> String {
    format!(
        "another ws has been updating the workspace registry for {span}: it holds the lock file \
         {}. Nothing was changed; try again. A ws that was stopped (Ctrl-Z) holds it until it is \
         resumed or ended",
        lock.display()
    )
}

/// D's row of something at the lock's path that is not a plain file, as said.
fn not_used(lock: &Path, what: &str) -> String {
    format!(
        "the workspace registry's lock file ({}) is {what}, which is never used as the lock: it \
         is left as it is. Nothing was changed; move it away and try again",
        lock.display()
    )
}

/// A directory's permissions for as long as this lives, then 0755 again (so the world can be
/// removed, whatever happened).
#[cfg(unix)]
struct Mode(PathBuf);

#[cfg(unix)]
impl Mode {
    fn set(path: &Path, mode: u32) -> Mode {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        Mode(path.to_path_buf())
    }
}

#[cfg(unix)]
impl Drop for Mode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// Whether this process can write in `dir` whatever its mode says (root): such a case cannot
/// be made here.
#[cfg(unix)]
fn writable_anyway(dir: &Path) -> bool {
    let probe = dir.join("probe");
    let written = std::fs::write(&probe, b"").is_ok();
    if written {
        let _ = std::fs::remove_file(&probe);
    }
    written
}

/// `link` made to lead to the directory `to` (whatever link was there before is taken away):
/// a symbolic link on Unix, a junction on Windows.
fn point(link: &Path, to: &Path) {
    #[cfg(unix)]
    {
        if link.symlink_metadata().is_ok() {
            std::fs::remove_file(link).unwrap();
        }
        std::os::unix::fs::symlink(to, link).unwrap();
    }
    #[cfg(windows)]
    {
        if link.symlink_metadata().is_ok() {
            // (A junction is removed as a directory, and what it leads to is left.)
            std::fs::remove_dir(link).unwrap();
        }
        assert!(junction(link, to), "{} could not be made", link.display());
    }
}

/// A junction at `link` to the directory `target`, made by `cmd /c mklink /J` (in a world;
/// nothing else is started): whether it was made.
#[cfg(windows)]
fn junction(link: &Path, target: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("cmd");
    command
        .raw_arg(format!(
            "/S /C \"mklink /J \"{}\" \"{}\"\"",
            link.display(),
            target.display()
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success() && link.symlink_metadata().is_ok(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Windows: the short (8.3) name of `path`'s last component, when the volume gives it one.
#[cfg(windows)]
fn short_name(path: &Path) -> Option<OsString> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetShortPathNameW(long: *const u16, short: *mut u16, length: u32) -> u32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buffer = vec![0u16; 2048];
    // SAFETY: a NUL-terminated path, and a buffer as long as said.
    let length =
        unsafe { GetShortPathNameW(wide.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if length == 0 || length as usize >= buffer.len() {
        return None;
    }
    let short = PathBuf::from(OsString::from_wide(&buffer[..length as usize]));
    let last = short.file_name()?.to_os_string();
    (Some(last.as_os_str()) != path.file_name()).then_some(last)
}

// --- T1, T3: no lost update -----------------------------------------------------------------

/// `at_once` `ws open --cd` of projects of their own, started together, `rounds` times, into a
/// registry of one entry. Held (T1): each exits 0 and says it recorded (none gives up), and
/// every one of them is in the file. Held (T3): after every round the file reads whole by the
/// registry's reader and by serde_json and holds exactly the seed and the entries said
/// recorded, each with its own path; nothing else is in the state directory but the lock file.
fn opens_at_once(at_once: usize, rounds: usize) {
    let world = closed_world(&format!("t1-opens-{at_once}"));
    let file = registry_file(&world);
    let projects = &OPENED[..at_once];
    let entries: Vec<(String, String)> = projects
        .iter()
        .map(|name| (session_of(&world, name), text(&project_dir(&world, name))))
        .collect();
    let mut expected: Vec<String> = entries.iter().map(|(name, _)| name.clone()).collect();
    expected.push(SEED_NAME.to_string());
    expected.sort();
    let began = Instant::now();
    let (mut started, mut recorded) = (0, 0);
    let mut slowest = Duration::ZERO;
    for round in 0..rounds {
        std::fs::write(&file, SEED).unwrap();
        let running: Vec<Running> = projects
            .iter()
            .map(|name| start(&world, &open_cd(name), &[]))
            .collect();
        started += running.len();
        for ended in running.into_iter().map(Running::finish) {
            assert!(
                ended.ok() && ended.out.contains("cd "),
                "round {round}: {ended:?}"
            );
            slowest = slowest.max(ended.took);
            recorded += 1;
        }
        let after = whole(&file);
        assert_eq!(names(&after), expected, "round {round}: an update was lost");
        assert_eq!(after.path_of(SEED_NAME), Some(Some("/seed")));
        for (name, path) in &entries {
            assert_eq!(
                after.path_of(name),
                Some(Some(path.as_str())),
                "round {round}"
            );
        }
        assert_eq!(
            listing(&state_dir(&world)),
            sorted(&[REGISTRY, LOCK]),
            "round {round}"
        );
    }
    no_python(&world);
    say(
        "T1",
        format!(
            "{at_once} `ws open --cd` of projects of their own started together, {rounds} rounds: \
             {started} started, {recorded} exited 0 saying they recorded, 0 gave up, 0 of the \
             {recorded} lost (the slowest took {} ms; {:.1} s in all)",
            slowest.as_millis(),
            began.elapsed().as_secs_f64()
        ),
    );
    say(
        "T3",
        format!(
            "after each of the {rounds} rounds of {at_once} opens: the registry whole by the \
             registry's reader and by serde_json, exactly the seed and the {at_once} entries said \
             recorded, each with its path; the state directory holds the registry and the lock \
             file, and no temporary file"
        ),
    );
}

#[test]
fn t1_two_opens_at_once_lose_nothing() {
    opens_at_once(2, ROUNDS);
}

#[test]
fn t1_four_opens_at_once_lose_nothing() {
    opens_at_once(4, ROUNDS);
}

#[test]
fn t1_eight_opens_at_once_lose_nothing() {
    opens_at_once(8, ROUNDS);
}

/// T1, T3 with the crate's own writer (`registry::record_at`, through `wsstore registry`), 2, 4
/// and 8 processes started together, 25 rounds each: every one records, nothing is lost, the
/// file whole with exactly what was said recorded and the seed. (`registry.rs`'s
/// `rust_writers_at_the_same_moment` holds the same, for 2 and 4 writers.)
#[test]
fn t1_the_crates_writer_in_processes_at_once_loses_nothing() {
    for at_once in [2, 4, 8] {
        let world = closed_world(&format!("t1-store-{at_once}"));
        let file = registry_file(&world);
        let entries: Vec<(String, String)> = (0..at_once)
            .map(|n| (format!("rust{n}-00000{n}"), format!("/rust/{n}")))
            .collect();
        let mut expected: Vec<String> = entries.iter().map(|(name, _)| name.clone()).collect();
        expected.push(SEED_NAME.to_string());
        expected.sort();
        let began = Instant::now();
        let mut recorded = 0;
        for round in 0..ROUNDS {
            std::fs::write(&file, SEED).unwrap();
            let running: Vec<Running> = entries
                .iter()
                .map(|(name, path)| store_writer(file.as_os_str(), name, path, &world.root, &[]))
                .collect();
            for ended in running.into_iter().map(Running::finish) {
                assert!(
                    ended.ok() && ended.out == "recorded\n",
                    "round {round}: {ended:?}"
                );
                recorded += 1;
            }
            let after = whole(&file);
            assert_eq!(names(&after), expected, "round {round}: an update was lost");
            for (name, path) in &entries {
                assert_eq!(after.path_of(name), Some(Some(path.as_str())));
            }
            assert_eq!(listing(&state_dir(&world)), sorted(&[REGISTRY, LOCK]));
        }
        say(
            "T1",
            format!(
                "{at_once} processes of the crate's writer (wsstore registry) started together, \
                 {ROUNDS} rounds: {recorded} said recorded, 0 gave up, 0 lost ({:.1} s)",
                began.elapsed().as_secs_f64()
            ),
        );
        say(
            "T3",
            format!(
                "after each of those {ROUNDS} rounds of {at_once}: whole by both readers, exactly \
                 the seed and the {at_once} entries"
            ),
        );
    }
}

// --- T2, T3: a competing claim is decided, never lost -----------------------------------------

/// One claim of a name held inside its critical section by the seam (`first`); once it is
/// there, another claim of the same name for another directory started (`second`) and seen
/// waiting; then the first let go: the first is recorded, the second refused (`already
/// recorded for another directory`). Gives a line saying so, and what the second came to.
fn first_claim_wins(
    world: &World,
    first: Running,
    seam: &Seam,
    second: &dyn Fn() -> Running,
) -> (String, Ended) {
    let lock = lock_file(world);
    let mut first = first;
    seam.reached(&mut first);
    assert_eq!(
        lock_state(&lock),
        Lock::Held,
        "the first does not hold the lock"
    );
    let mut second = second();
    let how = seen_waiting(&mut second, &lock, None);
    seam.go();
    let first = first.finish();
    let second = second.finish();
    assert!(first.ok(), "{first:?}");
    assert_eq!(second.code, Some(1), "{second:?}");
    assert!(second.err.contains(TAKEN), "{second:?}");
    assert!(!second.out.contains("cd "), "{second:?}");
    let line = format!(
        "{} first (held inside its critical section); {} seen waiting ({how}); then {} and {}",
        first.what,
        second.what,
        first.said(),
        second.said()
    );
    (line, second)
}

/// Two claims for one name. (a) `wsstore` claims beta's session name for another directory and
/// is held by the seam; `ws open --cd -- beta` waits, and is then refused: the file has the
/// claim. (b) The other order: `ws open --cd -- beta` held; the claim waits and is refused: the
/// file has beta's. (c) Two `ws open --cd` of two directories that share a session name, in
/// both orders: whichever took the lock first is recorded, the other refused.
#[test]
fn t2_a_competing_claim_is_decided_by_the_lock_and_never_lost() {
    // (a)
    let world = closed_world("t2-claim-first");
    let file = registry_file(&world);
    std::fs::write(&file, SEED).unwrap();
    let name = session_of(&world, "beta");
    let beta = text(&project_dir(&world, "beta"));
    let other = text(&elsewhere(&world, "other"));
    let seam = Seam::new(&world, "claim");
    let claim = store_writer(file.as_os_str(), &name, &other, &world.root, &[seam.var()]);
    let open = || start(&world, &open_cd("beta"), &[patient()]);
    let (line, refused) = first_claim_wins(&world, claim, &seam, &open);
    assert_eq!(
        refused.err,
        format!("ws: {}\n", registry::taken(&name, Some(&other), &beta))
    );
    let after = whole(&file);
    assert_eq!(names(&after), sorted(&[SEED_NAME, name.as_str()]));
    assert_eq!(after.path_of(&name), Some(Some(other.as_str())));
    assert!(temporaries(&state_dir(&world)).is_empty());
    no_python(&world);
    say("T2", format!("(a) {line}"));
    say(
        "T3",
        format!(
            "(a) afterwards the registry whole, holding the seed and {name} for {}",
            world.normalise(&other)
        ),
    );
    // And the refusal is the registry's own sentence, naming both directories.
    let world_b = closed_world("t2-open-first");
    let file_b = registry_file(&world_b);
    std::fs::write(&file_b, SEED).unwrap();
    let name_b = session_of(&world_b, "beta");
    let beta_b = text(&project_dir(&world_b, "beta"));
    let other_b = text(&elsewhere(&world_b, "other"));
    let seam_b = Seam::new(&world_b, "open");
    let mut open = start(&world_b, &open_cd("beta"), &[seam_b.var()]);
    seam_b.reached(&mut open);
    let mut claim = store_writer(
        file_b.as_os_str(),
        &name_b,
        &other_b,
        &world_b.root,
        &[patient()],
    );
    let how = seen_waiting(&mut claim, &lock_file(&world_b), None);
    seam_b.go();
    let opened = open.finish();
    let claim = claim.finish();
    assert!(opened.ok() && opened.out.contains("cd "), "{opened:?}");
    assert_eq!(claim.code, Some(1), "{claim:?}");
    assert_eq!(
        claim.err,
        format!("{}\n", registry::taken(&name_b, Some(&beta_b), &other_b))
    );
    let after = whole(&file_b);
    assert_eq!(names(&after), sorted(&[SEED_NAME, name_b.as_str()]));
    assert_eq!(after.path_of(&name_b), Some(Some(beta_b.as_str())));
    assert!(temporaries(&state_dir(&world_b)).is_empty());
    no_python(&world_b);
    say(
        "T2",
        format!(
            "(b) {} first (held); the claim of {name_b} for another directory seen waiting \
             ({how}); then {} and {} with the registry's own refusal",
            opened.what,
            opened.said(),
            claim.said()
        ),
    );
    say(
        "T3",
        format!("(b) afterwards the registry whole, holding the seed and {name_b} for beta"),
    );

    // (c)
    for order in ["first", "second"] {
        let world = closed_world(&format!("t2-two-opens-{order}"));
        let file = registry_file(&world);
        std::fs::write(&file, SEED).unwrap();
        let (one, two, name) = colliding_pair(&world);
        let (winner, loser) = if order == "first" {
            (one, two)
        } else {
            (two, one)
        };
        let seam = Seam::new(&world, "winner");
        let first = start(&world, &open_cd(&text(&winner)), &[seam.var()]);
        let second = || start(&world, &open_cd(&text(&loser)), &[patient()]);
        let (line, refused) = first_claim_wins(&world, first, &seam, &second);
        assert_eq!(
            refused.err,
            format!(
                "ws: {}\n",
                registry::taken(&name, Some(&text(&winner)), &text(&loser))
            )
        );
        let after = whole(&file);
        assert_eq!(names(&after), sorted(&[SEED_NAME, name.as_str()]));
        assert_eq!(after.path_of(&name), Some(Some(text(&winner).as_str())));
        assert!(temporaries(&state_dir(&world)).is_empty());
        no_python(&world);
        say(
            "T2",
            format!(
                "(c) two directories named {name} ({} and {}), the {order} first: {line}",
                world.normalise(&text(&winner)),
                world.normalise(&text(&loser))
            ),
        );
        say(
            "T3",
            format!(
                "(c) afterwards the registry whole, holding the seed and {name} for the one that \
                 took the lock first"
            ),
        );
    }
}

// --- T4: a registry this program does not rewrite is never changed ----------------------------

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

/// The 12 cases of 2.4b's reference that the writer refuses
/// (`fixtures/phase2/registry_reference.json`).
fn reference_refusals() -> Vec<serde_json::Value> {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/registry_reference.json");
    let mut cases: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    cases.remove(0);
    cases
        .into_iter()
        .filter(|case| case["kind"] == "refused")
        .collect()
}

/// A case's path, when it is text (one case's is not: a lone surrogate).
fn case_path(case: &serde_json::Value) -> Option<String> {
    case["path_code_points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|point| char::from_u32(point.as_u64().unwrap() as u32))
        .collect()
}

/// A registry the writer does not rewrite (`bytes`), met by writers at once. First four `ws
/// open --cd` alone: each refused at `validate`, the file byte for byte as it was, and nothing
/// made in the state directory (no lock file, no temporary file). Then the writers that take
/// the lock before they read (two `--note`, two of the crate's writer) with two more opens: each
/// refused, the file as it was, and the lock file (empty) all that was made: no note, no
/// temporary file.
fn not_rewritten_meets_writers(n: usize, what: &str, bytes: &[u8]) -> String {
    let world = closed_world(&format!("t4-{n}"));
    let (state, file) = (state_dir(&world), registry_file(&world));
    std::fs::write(&file, bytes).unwrap();
    let listed = listing(&state);
    let opens: Vec<Ended> = ["p0", "p1", "p2", "p3"]
        .iter()
        .map(|name| start(&world, &open_cd(name), &[]))
        .collect::<Vec<_>>()
        .into_iter()
        .map(Running::finish)
        .collect();
    for ended in &opens {
        assert_eq!(ended.code, Some(1), "{what}: {ended:?}");
        assert!(ended.err.contains(LEFT), "{what}: {ended:?}");
        assert!(!ended.out.contains("cd "), "{what}: {ended:?}");
    }
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "{what}: changed");
    assert_eq!(
        listing(&state),
        listed,
        "{what}: `ws open` refused at validate made something in the state directory"
    );
    let running = vec![
        start(&world, &["resume", "--note", "n", "p4"], &[]),
        start(&world, &["resume", "--note", "n", "p5"], &[]),
        store_writer(file.as_os_str(), "w0-000000", "/w/0", &world.root, &[]),
        store_writer(file.as_os_str(), "w1-000001", "/w/1", &world.root, &[]),
        start(&world, &open_cd("p6"), &[]),
        start(&world, &open_cd("p7"), &[]),
    ];
    let ended: Vec<Ended> = running.into_iter().map(Running::finish).collect();
    for ended in &ended {
        assert_eq!(ended.code, Some(1), "{what}: {ended:?}");
        if ended.what.contains("--note") {
            assert!(
                ended.err.contains("is not one this program rewrites")
                    && ended.err.ends_with(". Nothing was written\n"),
                "{what}: {ended:?}"
            );
        } else {
            assert!(ended.err.contains(LEFT), "{what}: {ended:?}");
        }
    }
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "{what}: changed");
    let mut with_lock = listed.clone();
    with_lock.push(LOCK.to_string());
    with_lock.sort();
    assert_eq!(listing(&state), with_lock, "{what}");
    assert_eq!(std::fs::metadata(lock_file(&world)).unwrap().len(), 0);
    no_python(&world);
    format!(
        "{what}: 4 `ws open --cd` at once refused at validate, the state directory as it was (no \
         lock file); then 2 `--note`, 2 of the crate's writer and 2 opens at once, each refused \
         (exits {:?}); the file byte for byte as it was; the lock file all that was made",
        ended.iter().map(|ended| ended.code).collect::<Vec<_>>()
    )
}

/// Each of 2.4b's 12 refused forms, met by writers at once. Ten are registries that are not read
/// whole; one is a registry the Python left holding a path that is not Unicode (its `after`);
/// one is a whole registry whose name is another directory's, met by four claims of that name.
#[test]
fn t4_a_registry_this_program_does_not_rewrite_is_never_changed() {
    let probe = closed_world("t4-forms");
    let probe_file = registry_file(&probe);
    let (mut forms, mut taken) = (Vec::new(), Vec::new());
    for case in reference_refusals() {
        let what = case["case"].as_str().unwrap().to_string();
        let before = hex(case["before"].as_str().unwrap());
        std::fs::write(&probe_file, &before).unwrap();
        match registry::read(&probe_file).0 {
            Found::Refused(_) => forms.push((what, before)),
            Found::Whole(_) => match case_path(&case) {
                None => {
                    let after = hex(case["after"].as_str().unwrap());
                    std::fs::write(&probe_file, &after).unwrap();
                    assert!(matches!(registry::read(&probe_file).0, Found::Refused(_)));
                    forms.push((format!("{what} (as the Python left it)"), after));
                }
                Some(path) => taken.push((
                    what,
                    before,
                    case["session"].as_str().unwrap().to_string(),
                    path,
                )),
            },
            Found::Absent => panic!("{what}: absent"),
        }
    }
    assert_eq!((forms.len(), taken.len()), (11, 1));
    for (n, (what, bytes)) in forms.iter().enumerate() {
        say("T4", not_rewritten_meets_writers(n, what, bytes));
    }
    for (what, before, session, path) in taken {
        let world = closed_world("t4-taken");
        let file = registry_file(&world);
        std::fs::write(&file, &before).unwrap();
        let ended: Vec<Ended> = (0..4)
            .map(|_| store_writer(file.as_os_str(), &session, &path, &world.root, &[]))
            .collect::<Vec<_>>()
            .into_iter()
            .map(Running::finish)
            .collect();
        for ended in &ended {
            assert_eq!(ended.code, Some(1), "{what}: {ended:?}");
            assert!(ended.err.contains(TAKEN), "{what}: {ended:?}");
        }
        assert_eq!(std::fs::read(&file).unwrap(), before, "{what}: changed");
        assert_eq!(listing(&state_dir(&world)), sorted(&[REGISTRY, LOCK]));
        say(
            "T4",
            format!(
                "{what}: 4 claims of {session} for {path} at once, each refused ({TAKEN}); the \
                 file byte for byte as it was, no temporary file"
            ),
        );
    }
}

// --- T5: the bound ---------------------------------------------------------------------------

/// A holder that does not let go: `ws open --cd`, `ws resume --note` and the crate's writer,
/// each with a bound of 300 ms (`WS_DEBUG_REGISTRY_LOCK_MS`), refuse within the bound and some
/// slack, in D's words, and change nothing.
#[test]
fn t5_a_lock_that_is_not_let_go_is_waited_for_to_its_bound_and_no_longer() {
    let world = closed_world("t5-short");
    let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let holder = hold(&world, state.as_os_str(), &world.root, None);
    let listed = listing(&state);
    let bound = Duration::from_millis(300);
    let slack = Duration::from_secs(5);
    let ended = [
        start(&world, &open_cd("p0"), &[short()]),
        start(&world, &["resume", "--note", "n", "p1"], &[short()]),
        store_writer(
            file.as_os_str(),
            "w0-000000",
            "/w/0",
            &world.root,
            &[short()],
        ),
    ]
    .into_iter()
    .map(Running::finish)
    .collect::<Vec<_>>();
    let words = contention(SHORT_SAID, &lock);
    for ended in &ended {
        assert_eq!(ended.code, Some(1), "{ended:?}");
        assert!(ended.took >= bound, "{ended:?}");
        assert!(ended.took < bound + slack, "{ended:?}");
        let prefix = if ended.what.starts_with("wsstore") {
            ""
        } else {
            "ws: "
        };
        assert_eq!(ended.err, format!("{prefix}{words}\n"), "{ended:?}");
        assert_eq!(ended.out, "", "{ended:?}");
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
    assert_eq!(listing(&state), listed, "something was made");
    holder.release();
    no_python(&world);
    say(
        "T5",
        format!(
            "a holder that does not let go; with a bound of {SHORT_SAID}: {}; each said \"{}\"; the \
             registry and the state directory as they were",
            ended.iter().map(Ended::said).collect::<Vec<_>>().join(", "),
            world.normalise(&words)
        ),
    );
}

/// The real bound once: `ws open --cd` with no debug bound waits the 10 s and refuses, and
/// changes nothing.
#[test]
fn t5_the_bound_is_ten_seconds() {
    let world = closed_world("t5-ten");
    let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let holder = hold(&world, state.as_os_str(), &world.root, None);
    let ended = ran(&world, &open_cd("p0"), &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.took >= Duration::from_secs(10), "{ended:?}");
    assert!(ended.took < Duration::from_secs(20), "{ended:?}");
    assert_eq!(ended.err, format!("ws: {}\n", contention("10 s", &lock)));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
    assert_eq!(listing(&state), sorted(&[REGISTRY, LOCK]));
    holder.release();
    say(
        "T5",
        format!(
            "the real bound: {} against a holder that does not let go, saying \"... for 10 s ...\"; \
             nothing changed",
            ended.said()
        ),
    );
}

// --- T6: let go after success, failure and an ended holder ------------------------------------

/// The lock is let go each time, and the next take (from this test's own process) succeeds at
/// once: after an open that recorded; after a holder that let go; after a failure inside the
/// critical section (the registry made malformed while an open is held there by the seam, so
/// the look sees the change and the re-read refuses); after `--note` refused by a registry it
/// does not rewrite; on Unix after a state directory the temporary file cannot be written in
/// (its lock file made beforehand); and after a holder ended through its own handle while it
/// held.
#[test]
fn t6_the_lock_is_let_go_after_success_failure_and_an_ended_holder() {
    let world = closed_world("t6");
    let (state, file) = (state_dir(&world), registry_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let mut seen = Vec::new();

    let ended = ran(&world, &open_cd("p0"), &[]);
    assert!(ended.ok(), "{ended:?}");
    let took = next_take(&state);
    assert!(took < at_once(), "{took:?}");
    seen.push(format!(
        "after an open that recorded: {} ms",
        took.as_millis()
    ));

    let holder = hold(&world, state.as_os_str(), &world.root, None);
    assert_eq!(lock_state(&lock_file(&world)), Lock::Held);
    holder.release();
    let took = next_take(&state);
    assert!(took < at_once(), "{took:?}");
    seen.push(format!(
        "after a holder that let go: {} ms",
        took.as_millis()
    ));

    // A failure inside the critical section.
    let seam = Seam::new(&world, "malformed");
    let mut open = start(&world, &open_cd("p1"), &[seam.var()]);
    seam.reached(&mut open);
    let malformed = b"this is not JSON\n";
    std::fs::write(&file, malformed).unwrap();
    seam.go();
    let ended = open.finish();
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(
        ended.err.contains(LEFT) && ended.err.contains("it is not JSON"),
        "{ended:?}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), malformed);
    assert!(temporaries(&state).is_empty());
    let took = next_take(&state);
    assert!(took < at_once(), "{took:?}");
    seen.push(format!(
        "after an open held inside the lock while the registry was made malformed ({}: the look \
         saw the change and the re-read refused): {} ms",
        ended.said(),
        took.as_millis()
    ));

    // `--note` against the registry it does not rewrite: refused under the lock.
    let ended = ran(&world, &["resume", "--note", "n", "p2"], &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(
        ended.err.contains("is not one this program rewrites"),
        "{ended:?}"
    );
    assert!(!state.join("notes").exists());
    let took = next_take(&state);
    assert!(took < at_once(), "{took:?}");
    seen.push(format!(
        "after `--note` refused by that registry: {} ms",
        took.as_millis()
    ));
    std::fs::write(&file, SEED).unwrap();

    // Unix: the temporary file cannot be written (the lock file is there already, and opening
    // it needs no write permission on the directory).
    #[cfg(unix)]
    {
        let closed = Mode::set(&state, 0o555);
        if writable_anyway(&state) {
            seen.push("not made: this process writes in a directory of mode 0555".to_string());
        } else {
            let ended = ran(&world, &open_cd("p3"), &[]);
            assert_eq!(ended.code, Some(1), "{ended:?}");
            assert!(
                ended.err.contains("could not be written")
                    && ended.err.contains("Nothing was opened"),
                "{ended:?}"
            );
            let took = next_take(&state);
            assert!(took < at_once(), "{took:?}");
            seen.push(format!(
                "after an open that could not write its temporary file in a state directory of \
                 mode 0555: {} ms",
                took.as_millis()
            ));
        }
        drop(closed);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
    }

    let holder = hold(&world, state.as_os_str(), &world.root, None);
    assert_eq!(lock_state(&lock_file(&world)), Lock::Held);
    holder.end_through_its_handle();
    let took = next_take(&state);
    assert!(took < at_once(), "{took:?}");
    seen.push(format!(
        "after a holder ended through its own handle while it held: {} ms",
        took.as_millis()
    ));
    let ended = ran(&world, &open_cd("p4"), &[]);
    assert!(ended.ok(), "{ended:?}");
    no_python(&world);
    for line in seen {
        say("T6", format!("the next take succeeded {line}"));
    }
}

// --- T7: atomic replacement, and no one starved by a writer that locks ------------------------

fn tally(ended: Ended, opened: &mut usize, failed: &mut Vec<String>) {
    if ended.ok() {
        *opened += 1;
    } else {
        failed.push(format!("{}: {}", ended.said(), ended.err.trim()));
    }
}

/// A busy writer that locks (`registry::record_at`, 300 times, in a thread of this test's,
/// pausing 5 ms outside the lock between takes: D, fairness), two `ws open --cd` at a time
/// started one after another meanwhile, and a reader in a loop. Held: every open records (none
/// gives up: 0.1.19's mostly did); every replacement is written; no read finds no file or a
/// file it refuses (asserted on Unix and on Windows; the counts are printed first). A writer
/// that does not lock still loses an update: `registry_race_reference.rs`, with this tree's
/// `ws`, holds that limit.
#[test]
fn t7_a_busy_writer_that_locks_starves_no_one_and_no_reader_sees_a_torn_file() {
    const REPLACEMENTS: usize = 300;
    let world = closed_world("t7");
    let (state, file) = (state_dir(&world), registry_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let wa = text(&elsewhere(&world, "wa"));
    let wb = text(&elsewhere(&world, "wb"));
    let (mut reads, mut whole_reads, mut absent, mut refused) = (0usize, 0usize, 0usize, 0usize);
    let mut refusals: Vec<String> = Vec::new();
    let (mut started, mut opened) = (0usize, 0usize);
    let mut failed: Vec<String> = Vec::new();
    let began = Instant::now();
    let (written, writer_failed) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let (mut written, mut failed) = (0usize, Vec::new());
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
                    Ok(()) => written += 1,
                    Err(why) => failed.push(why),
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (written, failed)
        });
        let mut running: Vec<Running> = Vec::new();
        let mut turn = 0usize;
        loop {
            let done = writer.is_finished();
            let mut still = Vec::new();
            for mut one in running.drain(..) {
                match one.poll() {
                    Some(ended) => tally(ended, &mut opened, &mut failed),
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
            reads += 1;
            match registry::read(&file).0 {
                Found::Whole(_) => whole_reads += 1,
                Found::Absent => absent += 1,
                Found::Refused(why) => {
                    refused += 1;
                    if refusals.len() < 3 {
                        refusals.push(why);
                    }
                }
            }
        }
        for one in running {
            tally(one.finish(), &mut opened, &mut failed);
        }
        writer.join().expect("the writer thread")
    });
    let after = whole(&file);
    say(
        "T7",
        format!(
            "{REPLACEMENTS} replacements by the crate's writer (locking, 5 ms outside the lock \
             between takes): {written} written, {} failed {writer_failed:?}",
            writer_failed.len()
        ),
    );
    say(
        "T7",
        format!(
            "{started} `ws open --cd` (two at a time) started meanwhile: {opened} exited 0 and \
             recorded, {} did not {failed:?} (0.1.19: most gave up, \"kept being changed\")",
            failed.len()
        ),
    );
    say(
        "T7",
        format!(
            "{reads} reads meanwhile: {whole_reads} whole, {absent} found no file, {refused} \
             refused {refusals:?} ({:.1} s)",
            began.elapsed().as_secs_f64()
        ),
    );
    assert!(failed.is_empty(), "an open did not record: {failed:?}");
    assert_eq!(opened, started);
    assert_eq!(written, REPLACEMENTS, "{writer_failed:?}");
    assert_eq!(
        (absent, refused),
        (0, 0),
        "a read found no file or a file it refuses: {refusals:?}"
    );
    assert_eq!(after.path_of(SEED_NAME), Some(Some("/seed")));
    for name in ["alpha", "beta"] {
        assert_eq!(
            after.path_of(&session_of(&world, name)),
            Some(Some(text(&project_dir(&world, name)).as_str()))
        );
    }
    assert_eq!(after.path_of("wa-000000"), Some(Some(wa.as_str())));
    assert_eq!(after.path_of("wb-000000"), Some(Some(wb.as_str())));
    assert!(temporaries(&state).is_empty());
    no_python(&world);
}

// --- T8: one lock across the spellings of one state directory ---------------------------------

/// A writer of one spelling, waiting for a holder of another: `ws open --cd` with
/// `WS_STATE_DIR`, or the crate's writer given a registry's path from a working directory.
enum Writer {
    Open(PathBuf),
    Store(PathBuf, PathBuf),
}

/// The holder holds through `held_as` (from `held_from`); the writer through another spelling,
/// with a bound of 300 ms, waits for it and is refused at the bound, naming the lock file as it
/// spells it (so it waited for that same lock), changing nothing; once the holder lets go the
/// same writer records, in the one registry (`file`, in the directory itself). `n` names the
/// writer's entry.
fn one_lock(
    world: &World,
    what: &str,
    (held_as, held_from): (&Path, &Path),
    writer: &Writer,
    file: &Path,
    n: usize,
) -> String {
    let before = std::fs::read(file).unwrap();
    let holder = hold(world, held_as.as_os_str(), held_from, None);
    let project = OPENED[n % OPENED.len()];
    let session = session_of(world, project);
    let entry = format!("w{n}-00000{n}");
    let attempt = |more: &[(&str, &OsStr)]| match writer {
        Writer::Open(spelling) => {
            let mut more = more.to_vec();
            more.push(("WS_STATE_DIR", spelling.as_os_str()));
            start(world, &open_cd(project), &more)
        }
        Writer::Store(spelling, cwd) => store_writer(spelling.as_os_str(), &entry, "/w", cwd, more),
    };
    let shown = match writer {
        Writer::Open(spelling) => spelling.join(LOCK),
        Writer::Store(spelling, _) => spelling.parent().unwrap().join(LOCK),
    };
    let refused = attempt(&[short()]).finish();
    assert_eq!(refused.code, Some(1), "{what}: {refused:?}");
    assert!(
        refused.err.contains(&contention(SHORT_SAID, &shown)),
        "{what}: {refused:?}"
    );
    assert_eq!(std::fs::read(file).unwrap(), before, "{what}: changed");
    holder.release();
    let recorded = attempt(&[]).finish();
    assert!(recorded.ok(), "{what}: {recorded:?}");
    let name = match writer {
        Writer::Open(_) => &session,
        Writer::Store(..) => &entry,
    };
    assert!(
        whole(file).path_of(name).is_some(),
        "{what}: not recorded in the one registry"
    );
    format!(
        "{what}: the holder through {}, the writer through {}: {} waiting for that lock (\"{}\"); \
         once it was let go, {} recorded in {}",
        world.normalise(&held_as.display().to_string()),
        world.normalise(&shown.parent().unwrap().display().to_string()),
        refused.said(),
        world.normalise(&contention(SHORT_SAID, &shown)),
        recorded.said(),
        world.normalise(&text(file))
    )
}

/// The spellings of the world's state directory every system has, each both ways round: a
/// relative path (from its parent, as the working directory) and an unnormalised one (`.` and
/// `..`). `refuse_unless_isolated` admits no relative `WS_STATE_DIR` and no `..` in it, so those
/// spellings are the crate's writer's and the holder's, and `ws open` is the other side.
fn spelt_without_links(world: &World) -> Vec<(&'static str, PathBuf, Writer, PathBuf)> {
    let (root, state, file) = (world.root.clone(), state_dir(world), registry_file(world));
    let dotted = root.join(".").join("state").join(".");
    let climbed = root.join("state").join("..").join("state");
    vec![
        (
            "a relative path from its parent",
            PathBuf::from("state"),
            Writer::Open(state.clone()),
            file.clone(),
        ),
        (
            "a relative path, the other way",
            state.clone(),
            Writer::Store(PathBuf::from("state").join(REGISTRY), root.clone()),
            file.clone(),
        ),
        (
            "an unnormalised path (`..`, `.`)",
            climbed.join("."),
            Writer::Open(dotted.clone()),
            file.clone(),
        ),
        (
            "an unnormalised path, the other way",
            dotted,
            Writer::Store(climbed.join(REGISTRY), root),
            file,
        ),
    ]
}

/// Unix: a linked state directory and a linked ancestor, each both ways round, and the
/// spellings every system has (`spelt_without_links`).
#[cfg(unix)]
#[test]
fn t8_every_spelling_of_the_state_directory_reaches_one_lock() {
    let world = closed_world("t8");
    let (root, state) = (world.root.clone(), state_dir(&world));
    std::fs::write(registry_file(&world), SEED).unwrap();
    std::os::unix::fs::symlink("state", root.join("state-link")).unwrap();
    std::os::unix::fs::symlink(&root, root.join("up")).unwrap();
    let linked = root.join("state-link");
    let ancestor = root.join("up").join("state");
    let file = registry_file(&world);
    let mut cases = vec![
        (
            "a linked state directory",
            state.clone(),
            Writer::Open(linked.clone()),
            file.clone(),
        ),
        (
            "a linked state directory, the other way",
            linked.clone(),
            Writer::Open(state.clone()),
            file.clone(),
        ),
        (
            "a linked ancestor",
            state.clone(),
            Writer::Open(ancestor.clone()),
            file.clone(),
        ),
        (
            "a linked ancestor, the other way",
            ancestor.clone(),
            Writer::Open(state.clone()),
            file.clone(),
        ),
    ];
    cases.extend(spelt_without_links(&world));
    for (n, (what, held_as, writer, file)) in cases.iter().enumerate() {
        say(
            "T8",
            one_lock(&world, what, (held_as, &root), writer, file, n),
        );
    }
    // One lock file, in the one directory; the links are links still.
    assert_eq!(listing(&state), sorted(&[REGISTRY, LOCK]));
    assert!(!root.join(LOCK).exists());
    for link in [&linked, &root.join("up")] {
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    }
    no_python(&world);
}

/// Windows: a junction (made by `mklink /J`), another case of the path, and a short (8.3) name
/// where the volume gives one (said, and that case alone not run, where it does not), each both
/// ways round, and the spellings every system has (`spelt_without_links`).
#[cfg(windows)]
#[test]
fn t8_every_spelling_of_the_state_directory_reaches_one_lock() {
    let world = closed_world("t8");
    let (root, state) = (world.root.clone(), state_dir(&world));
    std::fs::write(registry_file(&world), SEED).unwrap();
    let joined = root.join("state-junction");
    assert!(
        junction(&joined, &state),
        "mklink /J did not make a junction"
    );
    let upper = root.join("STATE");
    let file = registry_file(&world);
    let mut cases = vec![
        (
            "a junction",
            state.clone(),
            Writer::Open(joined.clone()),
            file.clone(),
        ),
        (
            "a junction, the other way",
            joined.clone(),
            Writer::Open(state.clone()),
            file.clone(),
        ),
        (
            "another case",
            state.clone(),
            Writer::Open(upper.clone()),
            file.clone(),
        ),
        (
            "another case, the other way",
            upper.clone(),
            Writer::Open(state.clone()),
            file.clone(),
        ),
    ];
    // The world's `state` is its own short name: a long-named state directory is made for the
    // short name's two cases, its registry there.
    let long = root.join("a-state-directory-with-a-long-name");
    std::fs::create_dir(&long).unwrap();
    std::fs::write(long.join(REGISTRY), SEED).unwrap();
    match short_name(&long) {
        Some(short) => {
            let short = root.join(short);
            cases.push((
                "a short name",
                long.clone(),
                Writer::Open(short.clone()),
                long.join(REGISTRY),
            ));
            cases.push((
                "a short name, the other way",
                short.clone(),
                Writer::Open(long.clone()),
                long.join(REGISTRY),
            ));
        }
        None => say(
            "T8",
            "a short (8.3) name: not run: this volume gives the directory no short name",
        ),
    }
    cases.extend(spelt_without_links(&world));
    for (n, (what, held_as, writer, file)) in cases.iter().enumerate() {
        say(
            "T8",
            one_lock(&world, what, (held_as, &root), writer, file, n),
        );
    }
    assert_eq!(listing(&state), sorted(&[REGISTRY, LOCK]));
    no_python(&world);
}

// --- T9: no deadlock, no nested take ----------------------------------------------------------

const MADE: &str = "{\"address\":\"t9\",\"name\":\"alpha-0a1b2c\",\"argv\":[\"/usr/bin/zsh\"],\"cwd\":\"/home/u/projects/alpha\",\"state\":\"live\"}\n";
const DEV: &str = include_str!("fixtures/phase2/dev-layout.kdl");

fn parsed(words: &[&str]) -> Open {
    let words: Vec<OsString> = words.iter().map(OsString::from).collect();
    match open_args::parse(&words) {
        Parsed::Open(open) => open,
        other => panic!("{words:?}: {other:?}"),
    }
}

fn live_of(sessions: &[(&str, &'static str, &str)]) -> Live {
    Live::Known(
        sessions
            .iter()
            .map(|(name, state, address)| {
                (
                    name.to_string(),
                    Session {
                        state,
                        address: address.to_string(),
                    },
                )
            })
            .collect(),
    )
}

/// The facts of `open_plan.rs`: alpha at `/home/u/projects/alpha`, its registry (`registry`)
/// holding alpha's own entry.
fn plan_facts(registry: &Registry) -> Facts {
    Facts {
        label: "alpha".to_string(),
        path: PathBuf::from("/home/u/projects/alpha"),
        asked: None,
        session: Ok("alpha-0a1b2c".to_string()),
        established: Ok(()),
        is_directory: true,
        preferences: Ok(Preferences::default()),
        mux: Mux::None,
        registry: Ok(Some(registry.clone())),
        wezterm: false,
        windows_terminal: false,
        hand_back: true,
        windows: false,
        live: Live::Known(Default::default()),
        inside_hc: None,
        hc_shell: Shell::Unknown("herdr-core's config.toml sets no `shell`".to_string()),
        inside_zellij: None,
        layout: Layout {
            name: "dev".to_string(),
            file: None,
        },
        state_dir: PathBuf::from("/state"),
        also: Vec::new(),
    }
}

/// Every kind of plan, validated: the directory, a tab, "already in it", herdr-core's create
/// (with a task typed), attach, and zellij's create, attach and resurrection.
fn every_kind(registry: &Registry) -> Vec<(Live, plan::Plan)> {
    let base = || plan_facts(registry);
    let hc = || {
        let mut f = base();
        f.mux = Mux::Hc;
        f
    };
    let zellij = || {
        let mut f = base();
        f.mux = Mux::Zellij;
        f.layout = Layout {
            name: "dev".to_string(),
            file: Some((
                PathBuf::from("/home/u/.config/zellij/layouts/dev.kdl"),
                Ok(DEV.to_string()),
            )),
        };
        f
    };
    let mut plans = Vec::new();
    let mut add = |f: Facts, words: &[&str]| {
        let live = f.live.clone();
        plans.push((live, plan::validate(&parsed(words), &f).unwrap()));
    };
    add(base(), &["alpha"]);
    let mut f = base();
    f.wezterm = true;
    add(f, &["alpha", "--tab"]);
    let mut f = hc();
    f.live = live_of(&[("alpha-0a1b2c", "current", "t3")]);
    f.inside_hc = Some("t3".to_string());
    add(f, &["alpha"]);
    let mut f = hc();
    f.hc_shell = Shell::Posix("zsh".to_string());
    add(f, &["alpha", "--run", "dev"]);
    let mut f = hc();
    f.live = live_of(&[("alpha-0a1b2c", "running", "t3")]);
    add(f, &["alpha"]);
    add(zellij(), &["alpha"]);
    for state in ["running", "exited"] {
        let mut f = zellij();
        f.live = live_of(&[("alpha-0a1b2c", state, "")]);
        add(f, &["alpha"]);
    }
    plans
}

/// The world, written down, with the real lock: `record` takes the registry's lock in a scratch
/// state directory and makes the registry's real transaction (`registry::write`) there; every
/// effect and look is written down with what another handle found of the lock at that moment.
struct Recorder {
    log: Rc<RefCell<Vec<String>>>,
    state: PathBuf,
    lock: PathBuf,
    live: Live,
}

impl Recorder {
    fn note(&self, line: String) {
        let found = lock_state(&self.lock);
        self.log.borrow_mut().push(format!("{line} [{found:?}]"));
    }
}

impl Effects for Recorder {
    fn say(&mut self, line: &str) {
        self.note(format!("say: {line}"));
    }
    fn fail(&mut self, line: &str) {
        self.note(format!("fail: {line}"));
    }
    fn record(
        &mut self,
        session: &str,
        path: &str,
        also: &[String],
        directory: &Path,
        still: execute::Still<'_>,
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String> {
        self.note(format!("record: {session}"));
        let guard = lock::take(&self.state)?;
        self.note("lock: taken".to_string());
        if !self.still_a_directory(directory) {
            return Err(execute::no_longer_a_directory(directory));
        }
        still()?;
        let written = registry::write(&guard, session, path, also, WHEN, free, &mut |_| {});
        drop(guard);
        self.note("lock: let go".to_string());
        written
    }
    fn hand_back_cd(&mut self, directory: &str) -> Result<(), String> {
        self.note(format!("hand back: cd {directory}"));
        Ok(())
    }
    fn still_a_directory(&mut self, path: &Path) -> bool {
        self.note(format!("look: is {} a directory", path.display()));
        true
    }
    fn run(&mut self, argv: &[String], _cwd: Option<&Path>, _env: &[(String, String)]) -> i32 {
        self.note(format!("run: {}", argv.join(" ")));
        0
    }
    fn write(&mut self, file: &Path, _text: &str) -> Result<(), String> {
        self.note(format!("write: {}", file.display()));
        Ok(())
    }
    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String) {
        self.note(format!("ask: tasks of {}", path.display()));
        (Vec::new(), String::new())
    }
    fn live(&mut self, mux: Mux) -> Live {
        self.note(format!("look: what is live in {mux:?}"));
        self.live.clone()
    }
    fn capture(&mut self, argv: &[String], _seconds: u64) -> Captured {
        self.note(format!("start: {}", argv.join(" ")));
        if argv.iter().any(|word| word == "run") {
            Captured {
                code: 0,
                out: MADE.to_string(),
                err: String::new(),
            }
        } else {
            Captured::default()
        }
    }
    fn hand_over(&mut self, argv: &[String], _cwd: &Path, _env: &[(String, String)]) -> i32 {
        self.note(format!("hand over: {}", argv.join(" ")));
        0
    }
}

/// The executor's effects with the real lock, for every kind of plan (`open_plan.rs` holds
/// the order of effects; this adds where the lock is held): it is taken inside `record` and
/// let go before `record` returns; between, only the looks again (the directory, the caller's
/// question) and the registry's transaction; it is never held around what is live, a program
/// started or captured, the hand-back, a write or the hand-over, each of which found the lock
/// free (another handle could take it).
#[test]
fn t9_the_lock_is_held_inside_record_and_around_nothing_else() {
    let world = closed_world("t9-recorder");
    let state = state_dir(&world);
    std::fs::write(
        registry_file(&world),
        document(&[("alpha-0a1b2c", "/home/u/projects/alpha")]),
    )
    .unwrap();
    let registry = whole(&registry_file(&world));
    let mut kinds = Vec::new();
    for (live, plan) in every_kind(&registry) {
        let kind: Kind = plan.kind();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut recorder = Recorder {
            log: log.clone(),
            state: state.clone(),
            lock: lock_file(&world),
            live,
        };
        let asked = log.clone();
        let lock = lock_file(&world);
        let mut still = move || {
            let found = lock_state(&lock);
            asked
                .borrow_mut()
                .push(format!("ask: the caller's question [{found:?}]"));
            Ok(())
        };
        let outcome = execute::carry_out_with(plan, &mut still, &mut recorder);
        let log = log.borrow().clone();
        assert_eq!(outcome, 0, "{kind:?}: {log:#?}");
        let at = |what: &str| {
            let found: Vec<usize> = log
                .iter()
                .enumerate()
                .filter(|(_, line)| line.starts_with(what))
                .map(|(at, _)| at)
                .collect();
            assert_eq!(found.len(), 1, "{kind:?}: {what}: {log:#?}");
            found[0]
        };
        let (record, taken, let_go) = (at("record: "), at("lock: taken"), at("lock: let go"));
        assert!(record + 1 == taken && taken < let_go, "{kind:?}: {log:#?}");
        // Inside: the take (another handle finds it held), the looks again, then let go (and
        // another handle finds it free at once).
        for line in &log[taken..let_go] {
            assert!(
                (line.starts_with("lock: taken")
                    || line.starts_with("look: is ")
                    || line.starts_with("ask: the caller's question"))
                    && line.ends_with("[Held]"),
                "{kind:?}: inside the lock: {line}"
            );
        }
        assert!(log[let_go].ends_with("[Free]"), "{kind:?}: {}", log[let_go]);
        let outside: Vec<&String> = log[..taken].iter().chain(&log[let_go + 1..]).collect();
        for line in &outside {
            assert!(
                !line.ends_with("[Held]"),
                "{kind:?}: the lock held at {line}"
            );
        }
        let effects: Vec<String> = outside
            .iter()
            .filter(|line| !line.starts_with("say: ") && !line.starts_with("record: "))
            .map(|line| {
                let (said, found) = line.rsplit_once(" [").unwrap_or((line, ""));
                let said = said.replace("/home/u/projects/alpha", "alpha");
                let short: Vec<&str> = said.split_whitespace().take(5).collect();
                format!("{} [{found}", short.join(" "))
            })
            .collect();
        kinds.push(format!("{kind:?}: outside the lock {}", effects.join(", ")));
    }
    assert_eq!(kinds.len(), 8);
    // (The registry's transactions were real: alpha's entry is the one written last.)
    assert_eq!(
        whole(&registry_file(&world)).opened_of("alpha-0a1b2c"),
        Some(WHEN)
    );
    for line in kinds {
        say(
            "T9",
            format!(
                "{line}; inside it only the looks again and the registry's transaction, the lock \
                 held"
            ),
        );
    }
}

/// A take in a thread that holds the lock already would wait for itself to its bound: debug
/// builds stop it at once, through the crate's public writer too (`record_at` while a guard is
/// held), and nothing is written by it. The guard's own writer (`registry::write`) is the way.
#[cfg(debug_assertions)]
#[test]
fn t9_a_nested_take_in_one_thread_is_caught_not_waited_for() {
    let world = closed_world("t9-nested");
    let (state, file) = (state_dir(&world), registry_file(&world));
    let held = lock::take(&state).unwrap();
    let started = Instant::now();
    let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        registry::record_at(
            &file,
            "nested-000000",
            "/nested",
            WHEN,
            &|_| Ok(()),
            &mut |_| {},
        )
    }));
    let took = started.elapsed();
    let said = match nested {
        Err(panic) => panic
            .downcast_ref::<&str>()
            .map(|said| said.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default(),
        Ok(taken) => panic!("a nested take was not caught: {taken:?}"),
    };
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert!(
        said.contains("taken again in a thread that holds it"),
        "{said}"
    );
    assert!(!file.exists(), "the nested take wrote the registry");
    registry::write(
        &held,
        "own-000000",
        "/own",
        &[],
        WHEN,
        &|_| Ok(()),
        &mut |_| {},
    )
    .unwrap();
    drop(held);
    assert_eq!(names(&whole(&file)), ["own-000000"]);
    // Let go, the same thread takes it again.
    let took_again = next_take(&state);
    say(
        "T9",
        format!(
            "a nested take (record_at while a guard is held, one thread) caught in {} ms: \"{said}\"; \
             nothing written by it; the guard's own writer wrote; taken again after it was let go \
             in {} ms",
            took.as_millis(),
            took_again.as_millis()
        ),
    );
}

/// The real host (`execute::Host`), Unix: `ws open -- alpha` with herdr-core's stand-in, each of
/// its answers slowed (2.5 s), and the lock looked at while each is being waited for: what is
/// live (asked twice, before the transaction), the terminal made (after it) and the attach (the
/// hand-over, after it). The lock is never held then; the registry has the entry only after the
/// transaction.
#[cfg(unix)]
#[test]
fn t9_the_real_host_holds_the_lock_around_no_program_it_starts() {
    // (Long enough that a test thread descheduled for a moment still looks while the answer
    // is being waited for.)
    const SLOW: u64 = 2500;
    let world = closed_world("t9-host");
    world.stand_in("hc");
    world.write("fake/hc-ls.json", "{\"terminals\": []}\n");
    world.write(
        "fake/hc-run.json",
        "{\"address\":\"t9\",\"argv\":[\"/usr/bin/zsh\"]}\n",
    );
    world.write(
        "fake/hc.rules",
        &format!(
            "ls --json\thc-ls.json\t0\t\t{SLOW}\nrun --bg\thc-run.json\t0\t\t{SLOW}\nattach\t\t0\t\t{SLOW}\n"
        ),
    );
    let alpha = session_of(&world, "alpha");
    let (file, lock) = (registry_file(&world), lock_file(&world));
    let calls = world.root.join("fake").join("hc.calls");
    let mut open = start(&world, &["open", "alpha"], &[]);
    let mut seen = Vec::new();
    for (nth, asked, recorded) in [
        (1, "ls\t--json", false),
        (2, "ls\t--json", false),
        (3, "run\t--bg", true),
        (4, "attach\t", true),
    ] {
        let line = nth_call(&mut open, &calls, nth);
        assert!(line.starts_with(asked), "call {nth}: {line}");
        let found = lock_state(&lock);
        let in_registry = registry::load(&file)
            .ok()
            .flatten()
            .is_some_and(|registry| registry.path_of(&alpha).is_some());
        assert_ne!(found, Lock::Held, "call {nth} ({line}): the lock is held");
        assert_eq!(in_registry, recorded, "call {nth} ({line})");
        seen.push(format!(
            "hc {} [{found:?}{}]",
            asked.replace('\t', " ").trim(),
            if recorded { ", recorded" } else { "" }
        ));
    }
    let ended = open.finish();
    assert!(ended.ok(), "{ended:?}");
    assert_eq!(lock_state(&lock), Lock::Free);
    no_python(&world);
    say(
        "T9",
        format!(
            "the real host, `ws open -- alpha` creating a herdr-core terminal: while each slowed \
             answer was waited for, the lock was {} ({})",
            seen.join(", then "),
            ended.said()
        ),
    );
}

// --- T10: not inherited -----------------------------------------------------------------------

/// A holder that starts a child while it holds (`wsstore registry-hold <state> <dir>`): the child
/// has no descriptor for the lock file (Linux; elsewhere said as unknown), the holder ends while
/// the child lives, and the next take (and an open) succeeds while the child still lives; then
/// the child is let go through its `go` file.
#[test]
fn t10_the_lock_is_not_inherited_by_a_child_of_its_holder() {
    let world = closed_world("t10");
    let state = state_dir(&world);
    let child = world.root.join("holds").join("child");
    std::fs::create_dir_all(&child).unwrap();
    let holder = hold(&world, state.as_os_str(), &world.root, Some(&child));
    let ready = std::fs::read_to_string(child.join("child-ready")).unwrap();
    if cfg!(target_os = "linux") {
        assert_eq!(ready, "descriptors: 0\n");
    }
    assert_eq!(lock_state(&lock_file(&world)), Lock::Held);
    holder.release();
    assert!(
        !child.join("child-done").exists(),
        "the child ended with its holder"
    );
    let took = next_take(&state);
    assert!(took < at_once(), "{took:?}");
    let opened = ran(&world, &open_cd("p0"), &[]);
    assert!(opened.ok(), "{opened:?}");
    assert!(
        !child.join("child-done").exists(),
        "the child had ended: the take did not happen while it lived"
    );
    std::fs::write(child.join("go"), b"").unwrap();
    let deadline = Instant::now() + Duration::from_secs(35);
    while !child.join("child-done").exists() {
        assert!(Instant::now() < deadline, "the child did not end on go");
        std::thread::sleep(Duration::from_millis(5));
    }
    no_python(&world);
    say(
        "T10",
        format!(
            "a child started by the holder while it held reported \"{}\"; the holder ended while \
             the child lived; the next take succeeded in {} ms and {} while the child still lived; \
             the child then ended on its go file",
            ready.trim(),
            took.as_millis(),
            opened.said()
        ),
    );
}

// --- T11: notes and workspaces ----------------------------------------------------------------

/// `--note` and `ws open` for one name from two directories at once, in both orders, the first
/// held inside its critical section by the seam and the second seen waiting: exactly one is
/// recorded; a refused note writes no note; an accepted note's name is its own directory's.
/// And the two partial outcomes a note can have, each in 0.1.19's words: the note saved and
/// the registry then refused (made malformed while the note was held), and the note saved and
/// the name then given to another directory (by a writer that does not lock, while it was held).
#[test]
fn t11_a_note_and_an_open_for_one_name_from_two_directories() {
    // The note first.
    let world = closed_world("t11-note-first");
    let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let (one, two, name) = colliding_pair(&world);
    let seam = Seam::new(&world, "note");
    let mut note = start(
        &world,
        &["resume", "--note", "first", &text(&one)],
        &[seam.var()],
    );
    seam.reached(&mut note);
    let mut open = start(&world, &open_cd(&text(&two)), &[patient()]);
    let how = seen_waiting(&mut open, &lock, None);
    seam.go();
    let noted = note.finish();
    let opened = open.finish();
    assert!(
        noted.ok() && noted.out == "Note saved for proj\n",
        "{noted:?}"
    );
    assert_eq!(opened.code, Some(1), "{opened:?}");
    assert_eq!(
        opened.err,
        format!(
            "ws: {}\n",
            registry::taken(&name, Some(&text(&one)), &text(&two))
        )
    );
    let after = whole(&file);
    assert_eq!(names(&after), sorted(&[SEED_NAME, &name]));
    assert_eq!(after.path_of(&name), Some(Some(text(&one).as_str())));
    assert_eq!(
        std::fs::read_to_string(state.join("notes").join(format!("{name}.txt"))).unwrap(),
        "first"
    );
    assert!(temporaries(&state).is_empty());
    no_python(&world);
    say(
        "T11",
        format!(
            "the note first: {} held, the open of the other directory of {name} seen waiting \
             ({how}); then {} and {}: {name} is the note's own directory's, its note \"first\"",
            noted.what,
            noted.said(),
            opened.said()
        ),
    );

    // The open first.
    let world = closed_world("t11-open-first");
    let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
    std::fs::write(&file, SEED).unwrap();
    let (one, two, name) = colliding_pair(&world);
    let seam = Seam::new(&world, "open");
    let mut open = start(&world, &open_cd(&text(&one)), &[seam.var()]);
    seam.reached(&mut open);
    let mut note = start(
        &world,
        &["resume", "--note", "second", &text(&two)],
        &[patient()],
    );
    let how = seen_waiting(&mut note, &lock, None);
    seam.go();
    let opened = open.finish();
    let noted = note.finish();
    assert!(opened.ok(), "{opened:?}");
    assert_eq!(noted.code, Some(1), "{noted:?}");
    assert_eq!(
        noted.err,
        format!(
            "ws: {}. Nothing was written\n",
            registry::taken(&name, Some(&text(&one)), &text(&two))
        )
    );
    assert!(!state.join("notes").exists(), "a refused note wrote");
    let after = whole(&file);
    assert_eq!(names(&after), sorted(&[SEED_NAME, &name]));
    assert_eq!(after.path_of(&name), Some(Some(text(&one).as_str())));
    no_python(&world);
    say(
        "T11",
        format!(
            "the open first: {} held, the note for the other directory of {name} seen waiting \
             ({how}); then {} and {}: no note written, {name} the open's",
            opened.what,
            opened.said(),
            noted.said()
        ),
    );

    // The partial outcomes, words unchanged from 0.1.19.
    for (case, change, after) in [
        (
            "the registry refused after the note",
            "malformed",
            "The note is kept; once the registry can be written, the same command records it\n",
        ),
        (
            "the name given away after the note's checks",
            "claimed",
            "The note is kept. The name was given to another directory in the registry after the \
             note's checks, so this project's opening is not recorded\n",
        ),
    ] {
        let world = closed_world(&format!("t11-{change}"));
        let (state, file) = (state_dir(&world), registry_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let name = session_of(&world, "p0");
        let seam = Seam::new(&world, change);
        let mut note = start(&world, &["resume", "--note", "kept", "p0"], &[seam.var()]);
        seam.reached(&mut note);
        // A writer that does not lock (this test) changes the registry meanwhile.
        let now = if change == "malformed" {
            "this is not JSON\n".to_string()
        } else {
            document(&[
                (SEED_NAME, "/seed"),
                (&name, &text(&elsewhere(&world, "other"))),
            ])
        };
        std::fs::write(&file, &now).unwrap();
        seam.go();
        let noted = note.finish();
        let note_file = state.join("notes").join(format!("{name}.txt"));
        assert_eq!(noted.code, Some(1), "{noted:?}");
        assert!(
            noted.err.starts_with(&format!(
                "ws: the note for p0 was saved ({}), and the workspace registry was not updated: ",
                note_file.display()
            )) && noted.err.ends_with(after),
            "{case}: {noted:?}"
        );
        assert_eq!(std::fs::read_to_string(&note_file).unwrap(), "kept");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), now);
        no_python(&world);
        say(
            "T11",
            format!(
                "partial outcome, {case}: {}, the note kept, the registry as the other writer left \
                 it, said in 0.1.19's words (\"{}\")",
                noted.said(),
                after.trim()
            ),
        );
    }
}

// --- T12: the lock file is never followed or removed ------------------------------------------

/// What may be at the lock file's path that is not the lock: the kinds made on this system.
fn squatters() -> Vec<&'static str> {
    #[cfg(unix)]
    let list = vec![
        "a directory",
        "a link to a file",
        "a link that leads nowhere",
        "a named pipe",
    ];
    #[cfg(windows)]
    let list = vec!["a directory", "a junction", "a link to a file"];
    #[cfg(not(any(unix, windows)))]
    let list = vec!["a directory"];
    list
}

/// One squatter made at `lock` (things of its own made under `root`): what `ws` must call it,
/// or why it cannot be made here.
fn squat(root: &Path, lock: &Path, kind: &str) -> Result<Vec<&'static str>, String> {
    match kind {
        "a directory" => {
            std::fs::create_dir_all(lock.join("inside")).unwrap();
            Ok(vec!["a directory"])
        }
        #[cfg(unix)]
        "a link to a file" => {
            std::fs::write(root.join("someone-elses"), "someone else's").unwrap();
            std::os::unix::fs::symlink(root.join("someone-elses"), lock).unwrap();
            Ok(vec!["a link"])
        }
        #[cfg(unix)]
        "a link that leads nowhere" => {
            std::os::unix::fs::symlink(root.join("nothing-there"), lock).unwrap();
            Ok(vec!["a link"])
        }
        #[cfg(unix)]
        "a named pipe" => {
            let path = std::ffi::CString::new(lock.as_os_str().as_encoded_bytes()).unwrap();
            // SAFETY: a NUL-terminated path of this test's own.
            assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            Ok(vec!["a named pipe"])
        }
        #[cfg(windows)]
        "a junction" => {
            std::fs::create_dir_all(root.join("a-directory")).unwrap();
            if junction(lock, &root.join("a-directory")) {
                // (std calls a junction a link; the attributes would say reparse point.)
                Ok(vec!["a link", "a junction or another reparse point"])
            } else {
                Err("mklink /J did not make a junction".to_string())
            }
        }
        #[cfg(windows)]
        "a link to a file" => {
            std::fs::write(root.join("someone-elses"), "someone else's").unwrap();
            std::os::windows::fs::symlink_file(root.join("someone-elses"), lock)
                .map(|()| vec!["a link", "a junction or another reparse point"])
                .map_err(|error| {
                    format!(
                        "a symbolic link cannot be made here ({error}): it needs Developer Mode \
                         or the privilege"
                    )
                })
        }
        other => panic!("{other}"),
    }
}

/// What is at a path, as far as these tests need to tell it is unchanged.
fn kind_of(path: &Path) -> String {
    match std::fs::symlink_metadata(path) {
        Err(error) => format!("nothing ({error})"),
        Ok(meta) if meta.file_type().is_symlink() => format!(
            "a link to {}",
            std::fs::read_link(path).unwrap_or_default().display()
        ),
        Ok(meta) if meta.is_dir() => format!("a directory holding {:?}", listing(path)),
        Ok(meta) => format!("{:?}, {} bytes", meta.file_type(), meta.len()),
    }
}

/// Each squatter at the lock file's path: `ws open --cd`, `ws resume --note` and the crate's
/// writer each refuse at once in D's words, it is left as it is (a link's target too, and a
/// link that leads nowhere still does), and nothing is written. Then, on Unix, the lock file
/// unlinked, or replaced, while an open holds it (seam): the holder's last look refuses, the
/// registry unchanged, and what is at the path left as it is; and the same while a note holds
/// it (seam, right after its registry is read): the whole of the lock is asked before the
/// notes directory, so it refuses, saying so and that nothing was written, with no note and
/// no notes directory, the registry's bytes as they were, and nothing in the state directory
/// changed but what the test did at the lock's path. On Windows the held lock file can be
/// neither deleted nor renamed.
#[test]
fn t12_the_lock_file_is_never_followed_or_removed() {
    for kind in squatters() {
        let world = closed_world(&format!("t12-{}", kind.replace(' ', "-")));
        let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let called = match squat(&world.root, &lock, kind) {
            Ok(called) => called,
            Err(why) => {
                say("T12", format!("{kind}: not run: {why}"));
                continue;
            }
        };
        let (listed, there) = (listing(&state), kind_of(&lock));
        let ended: Vec<Ended> = [
            start(&world, &open_cd("p0"), &[]),
            start(&world, &["resume", "--note", "n", "p1"], &[]),
            store_writer(file.as_os_str(), "w0-000000", "/w/0", &world.root, &[]),
        ]
        .into_iter()
        .map(Running::finish)
        .collect();
        for ended in &ended {
            assert_eq!(ended.code, Some(1), "{kind}: {ended:?}");
            assert!(ended.took < Duration::from_secs(5), "{kind}: {ended:?}");
            let prefix = if ended.what.starts_with("wsstore") {
                ""
            } else {
                "ws: "
            };
            assert!(
                called
                    .iter()
                    .any(|what| ended.err == format!("{prefix}{}\n", not_used(&lock, what))),
                "{kind}: {ended:?}"
            );
        }
        assert_eq!(kind_of(&lock), there, "{kind}: not left as it was");
        assert_eq!(listing(&state), listed, "{kind}: something was written");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
        if world.root.join("someone-elses").exists() {
            assert_eq!(
                std::fs::read_to_string(world.root.join("someone-elses")).unwrap(),
                "someone else's"
            );
        }
        assert!(!world.root.join("nothing-there").exists());
        no_python(&world);
        say(
            "T12",
            format!(
                "{kind} at the lock file's path: {}; each refused at once (\"{}\"); left as it is \
                 ({}), nothing written",
                ended.iter().map(Ended::said).collect::<Vec<_>>().join(", "),
                world.normalise(&not_used(&lock, called[0])),
                world.normalise(&there)
            ),
        );
    }

    #[cfg(unix)]
    for how in ["unlinked", "replaced"] {
        let world = closed_world(&format!("t12-{how}"));
        let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let seam = Seam::new(&world, how);
        let mut open = start(&world, &open_cd("p0"), &[seam.var()]);
        seam.reached(&mut open);
        let moved = world.root.join("holds").join("moved-lock");
        if how == "unlinked" {
            std::fs::remove_file(&lock).unwrap();
        } else {
            std::fs::rename(&lock, &moved).unwrap();
            std::fs::write(&lock, b"").unwrap();
        }
        let now = owned::identity(&lock).ok();
        seam.go();
        let ended = open.finish();
        assert_eq!(ended.code, Some(1), "{how}: {ended:?}");
        assert_eq!(
            ended.err,
            format!(
                "ws: the workspace registry's lock file ({}) was removed or replaced while it was \
                 held, so the workspace registry ({}) was not replaced. Nothing was opened\n",
                lock.display(),
                file.display()
            ),
            "{how}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
        assert!(temporaries(&state).is_empty());
        assert_eq!(
            owned::identity(&lock).ok(),
            now,
            "{how}: what is at the lock's path was changed"
        );
        let again = ran(&world, &open_cd("p1"), &[]);
        assert!(again.ok(), "{again:?}");
        no_python(&world);
        say(
            "T12",
            format!(
                "the lock file {how} while an open held it: {} at its last look; the registry \
                 unchanged, the path left as it was ({}); then {}",
                ended.said(),
                if how == "unlinked" {
                    "nothing there"
                } else {
                    "the new file"
                },
                again.said()
            ),
        );
    }

    // A note, held inside its critical section (right after it read the registry) while the
    // lock file is removed, or replaced by another file renamed over it.
    #[cfg(unix)]
    for how in ["removed", "replaced"] {
        let world = closed_world(&format!("t12-note-{how}"));
        let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let before = state_entries(&world);
        assert!(!before.contains_key(worlds::LOCK_FILE), "{before:?}");
        let seam = Seam::new(&world, &format!("note-{how}"));
        let mut note = start(
            &world,
            &["resume", "--note", "never written", "p0"],
            &[seam.var()],
        );
        seam.reached(&mut note);
        // Inside the lock: the lock file made (empty, 0600), and nothing else.
        let mut held = before.clone();
        held.insert(
            worlds::LOCK_FILE.to_string(),
            (Content::File(Vec::new()), 0o600),
        );
        assert_eq!(state_entries(&world), held, "{how}: at the seam");
        if how == "removed" {
            std::fs::remove_file(&lock).unwrap();
        } else {
            let other = world.root.join("holds").join("another-file");
            std::fs::write(&other, b"").unwrap();
            std::fs::rename(&other, &lock).unwrap();
        }
        // What the test itself did at the lock's path, and all else as it was.
        let acted = state_entries(&world);
        let now = owned::identity(&lock).ok();
        seam.go();
        let ended = note.finish();
        assert_eq!(ended.code, Some(1), "{how}: {ended:?}");
        assert_eq!(
            ended.err,
            format!(
                "ws: the workspace registry's lock file ({}) was removed or replaced while it was \
                 held. Nothing was written\n",
                lock.display()
            ),
            "{how}"
        );
        assert_eq!(ended.out, "", "{how}");
        let notes = state.join("notes");
        assert!(
            notes.symlink_metadata().is_err(),
            "{how}: a notes directory was made"
        );
        assert!(
            notes
                .join(format!("{}.txt", session_of(&world, "p0")))
                .symlink_metadata()
                .is_err(),
            "{how}: a note was written"
        );
        assert_eq!(std::fs::read(&file).unwrap(), SEED.as_bytes(), "{how}");
        assert_eq!(
            state_entries(&world),
            acted,
            "{how}: the state directory changed"
        );
        assert_eq!(
            owned::identity(&lock).ok(),
            now,
            "{how}: what is at the lock's path was changed"
        );
        no_python(&world);
        say(
            "T12",
            format!(
                "the lock file {how} while a note held it: {}, \"{}\"; no note and no notes \
                 directory, the registry's bytes unchanged, the state directory as the test left \
                 it ({} entries)",
                ended.said(),
                world.normalise(ended.err.trim()),
                acted.len()
            ),
        );
    }

    #[cfg(windows)]
    {
        let world = closed_world("t12-held");
        let (file, lock) = (registry_file(&world), lock_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let seam = Seam::new(&world, "held");
        let mut open = start(&world, &open_cd("p0"), &[seam.var()]);
        seam.reached(&mut open);
        let was = owned::identity(&lock).unwrap();
        let removed = std::fs::remove_file(&lock);
        let renamed = std::fs::rename(&lock, world.root.join("holds").join("moved-lock"));
        seam.go();
        let ended = open.finish();
        assert!(removed.is_err(), "a held lock file was deleted");
        assert!(renamed.is_err(), "a held lock file was renamed");
        assert_eq!(owned::identity(&lock).unwrap(), was);
        assert!(ended.ok(), "{ended:?}");
        say(
            "T12",
            format!(
                "the lock file held by an open: deleting it failed ({}), renaming it failed ({}); \
                 then {}",
                removed.unwrap_err(),
                renamed.unwrap_err(),
                ended.said()
            ),
        );
    }
}

// --- T13: each row of D's table, in its words --------------------------------------------------

/// Each row of D's table that can be produced here, by its words: another holder past the bound;
/// something not a plain file at the lock's path; a lock file that cannot be opened (Unix: a
/// state directory that cannot be written, with no lock file yet); the lock file replaced while
/// held (Unix); the state directory re-pointed while held (a link on Unix, a junction on
/// Windows), for an open and for a note. The rest are said, with why they are not produced.
#[test]
fn t13_each_row_of_ds_table_is_said_in_its_words() {
    // Contention.
    let world = closed_world("t13-contention");
    let holder = hold(&world, state_dir(&world).as_os_str(), &world.root, None);
    let ended = ran(&world, &open_cd("p0"), &[short()]);
    holder.release();
    let words = contention(SHORT_SAID, &lock_file(&world));
    assert_eq!(ended.err, format!("ws: {words}\n"), "{ended:?}");
    say(
        "T13",
        format!(
            "another ws holds it past the bound: \"{}\"",
            world.normalise(&words)
        ),
    );

    say(
        "T13",
        "the file system cannot lock (EOPNOTSUPP, ENOSYS, EINVAL; Windows 50, 1): not produced: \
         no local file system here refuses flock; how such an error is told apart is lock.rs's \
         errors_that_waiting_cannot_help_are_told_apart",
    );
    say(
        "T13",
        "a transient error taking it (ENOLCK, EINTR): not produced: it cannot be caused from \
         outside on a local file system; its message is the bound's with the error",
    );

    // Not a plain file.
    let world = closed_world("t13-directory");
    std::fs::create_dir_all(lock_file(&world)).unwrap();
    let ended = ran(&world, &open_cd("p0"), &[]);
    let words = not_used(&lock_file(&world), "a directory");
    assert_eq!(ended.err, format!("ws: {words}\n"), "{ended:?}");
    say(
        "T13",
        format!(
            "anything but a plain file at its path (here a directory; T12 has the rest): \"{}\"",
            world.normalise(&words)
        ),
    );

    // Cannot be opened.
    #[cfg(unix)]
    {
        let world = closed_world("t13-unopenable");
        let state = state_dir(&world);
        let closed = Mode::set(&state, 0o555);
        if writable_anyway(&state) {
            say(
                "T13",
                "the lock file cannot be made or opened: not run: this process writes in a \
                 directory of mode 0555",
            );
        } else {
            let words = format!(
                "the workspace registry's lock file ({}) cannot be opened: Permission denied (os \
                 error 13). The registry is not updated without its lock. Nothing was changed",
                lock_file(&world).display()
            );
            let opened = ran(&world, &open_cd("p0"), &[]);
            let noted = ran(&world, &["resume", "--note", "n", "p1"], &[]);
            for ended in [&opened, &noted] {
                assert_eq!(ended.code, Some(1), "{ended:?}");
                assert!(ended.took < Duration::from_secs(5), "{ended:?}");
                assert_eq!(ended.err, format!("ws: {words}\n"), "{ended:?}");
            }
            assert_eq!(listing(&state), Vec::<String>::new());
            say(
                "T13",
                format!(
                    "the lock file cannot be made or opened (a state directory of mode 0555 with \
                     no lock file yet), an open and a note refused at once: \"{}\"",
                    world.normalise(&words)
                ),
            );
        }
        drop(closed);
    }
    #[cfg(not(unix))]
    say(
        "T13",
        "the lock file cannot be made or opened: not produced on Windows here (a directory's \
         access rules are not changed by these tests)",
    );

    // Replaced while held.
    #[cfg(unix)]
    {
        let world = closed_world("t13-replaced");
        let (file, lock) = (registry_file(&world), lock_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let seam = Seam::new(&world, "replaced");
        let mut open = start(&world, &open_cd("p0"), &[seam.var()]);
        seam.reached(&mut open);
        std::fs::rename(&lock, world.root.join("holds").join("moved-lock")).unwrap();
        std::fs::write(&lock, b"").unwrap();
        seam.go();
        let ended = open.finish();
        let words = format!(
            "the workspace registry's lock file ({}) was removed or replaced while it was held, \
             so the workspace registry ({}) was not replaced. Nothing was opened",
            lock.display(),
            file.display()
        );
        assert_eq!(ended.err, format!("ws: {words}\n"), "{ended:?}");
        say(
            "T13",
            format!(
                "the lock file removed or replaced under it (its last look): \"{}\"",
                world.normalise(&words)
            ),
        );
    }
    #[cfg(not(unix))]
    say(
        "T13",
        "the lock file removed or replaced under it: not produced on Windows: a held lock file \
         can be neither deleted nor renamed (T12)",
    );
    say(
        "T13",
        "the lock file removed or replaced each time it was taken, to the bound: not produced: \
         it needs a replacement between every take and its look; lock.rs's \
         a_lock_file_replaced_as_it_is_taken_is_taken_again holds the take again",
    );

    // The state directory re-pointed while held: an open, then a note.
    for route in ["open", "note"] {
        let world = closed_world(&format!("t13-repointed-{route}"));
        let (state, file) = (state_dir(&world), registry_file(&world));
        std::fs::write(&file, SEED).unwrap();
        let (link, two) = (world.root.join("state-link"), world.root.join("state-two"));
        std::fs::create_dir(&two).unwrap();
        point(&link, &state);
        let seam = Seam::new(&world, "repointed");
        let more = [seam.var(), ("WS_STATE_DIR", link.as_os_str())];
        let mut running = if route == "open" {
            start(&world, &open_cd("p0"), &more)
        } else {
            start(&world, &["resume", "--note", "n", "p0"], &more)
        };
        seam.reached(&mut running);
        point(&link, &two);
        seam.go();
        let ended = running.finish();
        assert_eq!(ended.code, Some(1), "{route}: {ended:?}");
        let gone = format!(
            "the state directory ({}) no longer leads to {}, the directory established for this",
            link.display(),
            if cfg!(unix) {
                state.display().to_string()
            } else {
                String::new()
            }
        );
        if cfg!(unix) {
            let rest = if route == "open" {
                format!(
                    ", so the workspace registry ({}) was not replaced. Nothing was opened",
                    link.join(REGISTRY).display()
                )
            } else {
                ". Nothing was written".to_string()
            };
            let words = format!("{gone}: it now leads to {}{rest}", two.display());
            assert_eq!(ended.err, format!("ws: {words}\n"), "{route}: {ended:?}");
        } else {
            assert!(
                ended
                    .err
                    .contains(&format!("the state directory ({})", link.display()))
                    && ended.err.contains("no longer leads to")
                    && ended.err.contains("it now leads to"),
                "{route}: {ended:?}"
            );
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
        assert_eq!(
            listing(&two),
            Vec::<String>::new(),
            "{route}: written there"
        );
        assert!(!state.join("notes").exists(), "{route}: a note was written");
        assert!(temporaries(&state).is_empty());
        no_python(&world);
        say(
            "T13",
            format!(
                "the state directory re-pointed while {} held the lock (another identity at its \
                 last look): \"{}\"; nothing written in either directory",
                if route == "open" { "an open" } else { "a note" },
                world.normalise(ended.err.trim().trim_start_matches("ws: "))
            ),
        );
    }
}

// --- T14: the lock file itself ----------------------------------------------------------------

/// What the lock file is: an empty ordinary file (0600 on Unix), as the frozen references'
/// comparison leaves it out; its identity.
fn lock_file_as_made(world: &World) -> owned::Identity {
    let lock = lock_file(world);
    let meta = std::fs::symlink_metadata(&lock).expect("the lock file is there");
    assert!(meta.file_type().is_file(), "{meta:?}");
    assert_eq!(meta.len(), 0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }
    let content = Content::File(std::fs::read(&lock).unwrap());
    assert!(worlds::left_out_of_frozen_records(
        &format!("state/{LOCK}"),
        &content
    ));
    owned::identity(&lock).unwrap()
}

/// Made by a writing transaction only: by an open that records and by a note, each the first
/// writer of its world, as an empty ordinary file (0600 on Unix), the form the frozen
/// references' comparison leaves out; never written, truncated or replaced (the same identity
/// and size after many transactions of every writer). Not made by read-only commands, with a
/// registry and without one (`ws open --list`, `--names`, `--names --list`, `--preview`,
/// `--prefs` with nothing to change; `ws resume`, `--list`, `--json`; `ws runs list`;
/// `ws health --report`), by a cancelled picker (`ws open`, `ws resume`), or by an early
/// refusal (usage errors, the help, a project not found, a registry refused at validate, a
/// name another directory holds, `--note` refused before the lock).
#[test]
fn t14_the_lock_file_is_made_by_a_writing_transaction_and_by_nothing_else() {
    // Made by an open that records, and kept.
    let world = closed_world("t14-made");
    assert_eq!(lock_state(&lock_file(&world)), Lock::Absent);
    let first = ran(&world, &open_cd("p0"), &[]);
    assert!(first.ok(), "{first:?}");
    let made = lock_file_as_made(&world);
    let file = registry_file(&world);
    let mut transactions = 1;
    for (n, project) in OPENED.iter().enumerate() {
        let opened = ran(&world, &open_cd(project), &[]);
        assert!(opened.ok(), "{opened:?}");
        let note = format!("note {n}");
        let noted = ran(&world, &["resume", "--note", &note, project], &[]);
        assert!(noted.ok(), "{noted:?}");
        let stored = store_writer(
            file.as_os_str(),
            &format!("w{n}-00000{n}"),
            "/w",
            &world.root,
            &[],
        )
        .finish();
        assert!(stored.ok(), "{stored:?}");
        transactions += 3;
    }
    assert_eq!(
        lock_file_as_made(&world),
        made,
        "the lock file was replaced"
    );
    say(
        "T14",
        format!(
            "made by the first open that recorded ({}) as an empty ordinary file{}; after \
             {transactions} transactions (opens, notes, the crate's writer) the same file, empty",
            first.said(),
            if cfg!(unix) { " of mode 0600" } else { "" }
        ),
    );

    let world = closed_world("t14-note-made");
    let noted = ran(&world, &["resume", "--note", "n", "p0"], &[]);
    assert!(noted.ok(), "{noted:?}");
    lock_file_as_made(&world);
    say(
        "T14",
        format!(
            "made by a note, the first writer of its world ({})",
            noted.said()
        ),
    );

    // Read-only commands, without a registry and with one.
    let readers: [&[&str]; 10] = [
        &["open", "--list"],
        &["open", "--names"],
        &["open", "--names", "--list"],
        &["open", "--preview", "p0"],
        &["open", "--prefs"],
        &["resume"],
        &["resume", "--list"],
        &["resume", "--json"],
        &["runs", "list"],
        &["health", "--report"],
    ];
    for with in ["no registry", "a registry"] {
        let world = closed_world(&format!("t14-readers-{}", with.replace(' ', "-")));
        world.stand_in("ws-test-editor");
        world.write("cfg/projects.toml", "# nothing to change\n");
        let state = state_dir(&world);
        if with == "a registry" {
            let (p0, p1) = (
                text(&project_dir(&world, "p0")),
                text(&project_dir(&world, "p1")),
            );
            let (s0, s1) = (session_of(&world, "p0"), session_of(&world, "p1"));
            std::fs::write(registry_file(&world), document(&[(&s0, &p0), (&s1, &p1)])).unwrap();
        }
        let listed = listing(&state);
        let registry = std::fs::read(registry_file(&world)).ok();
        let mut codes = Vec::new();
        for words in readers {
            let ended = ran(&world, words, &[]);
            codes.push(format!("{}: {:?}", words.join(" "), ended.code));
            assert_eq!(
                lock_state(&lock_file(&world)),
                Lock::Absent,
                "{with}: {ended:?}"
            );
            assert_eq!(listing(&state), listed, "{with}: {ended:?}");
            assert_eq!(std::fs::read(registry_file(&world)).ok(), registry);
        }
        assert_eq!(
            std::fs::read_to_string(world.root.join("cfg").join("projects.toml")).unwrap(),
            "# nothing to change\n"
        );
        no_python(&world);
        say(
            "T14",
            format!(
                "with {with}, read-only commands made no lock file and changed nothing in the \
                 state directory ({})",
                codes.join(", ")
            ),
        );
    }

    // A cancelled picker.
    let world = closed_world("t14-cancelled");
    std::fs::write(registry_file(&world), SEED).unwrap();
    world.person(&["!cancel", "!cancel"], "");
    let mut codes = Vec::new();
    for words in [&["open"][..], &["resume"][..]] {
        let ended = ran(&world, words, &[]);
        codes.push(ended.said());
        assert_eq!(lock_state(&lock_file(&world)), Lock::Absent, "{ended:?}");
        assert_eq!(
            std::fs::read_to_string(registry_file(&world)).unwrap(),
            SEED
        );
    }
    let offered = std::fs::read_to_string(world.root.join("fake").join("fzf.calls")).unwrap();
    assert_eq!(offered.lines().count(), 2, "the picker was not asked twice");
    no_python(&world);
    say(
        "T14",
        format!(
            "a picker cancelled (a stand-in fzf answering as Esc does): {}; no lock file",
            codes.join(", ")
        ),
    );

    // Early refusals.
    let mut refused = Vec::new();
    let refusal = |case: &str, setup: &dyn Fn(&World), words: &[&str], more: &[(&str, &OsStr)]| {
        let named: String = case
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let world = closed_world(&format!("t14-early-{named}"));
        setup(&world);
        let before = (
            listing(&state_dir(&world)),
            std::fs::read(registry_file(&world)).ok(),
        );
        let ended = ran(&world, words, more);
        assert!(
            !ended.ok() || words.contains(&"--help"),
            "{case}: {ended:?}"
        );
        assert_eq!(
            lock_state(&lock_file(&world)),
            Lock::Absent,
            "{case}: {ended:?}"
        );
        assert_eq!(
            (
                listing(&state_dir(&world)),
                std::fs::read(registry_file(&world)).ok()
            ),
            before,
            "{case}: {ended:?}"
        );
        no_python(&world);
        format!("{case} ({})", ended.said())
    };
    let nothing = |_: &World| {};
    refused.push(refusal(
        "a usage error",
        &nothing,
        &["open", "--no-such-option"],
        &[],
    ));
    refused.push(refusal("the help", &nothing, &["open", "--help"], &[]));
    refused.push(refusal(
        "a usage error of resume",
        &nothing,
        &["resume", "--no-such-option"],
        &[],
    ));
    refused.push(refusal(
        "a project not found",
        &nothing,
        &["open", "--cd", "--", "no-such-project"],
        &[],
    ));
    refused.push(refusal(
        "a registry refused at validate",
        &|world: &World| std::fs::write(registry_file(world), "this is not JSON\n").unwrap(),
        &open_cd("p0"),
        &[],
    ));
    refused.push(refusal(
        "a name another directory holds",
        &|world: &World| {
            let name = session_of(world, "beta");
            let other = text(&elsewhere(world, "other"));
            std::fs::write(
                registry_file(world),
                document(&[(SEED_NAME, "/seed"), (&name, &other)]),
            )
            .unwrap();
        },
        &open_cd("beta"),
        &[],
    ));
    refused.push(refusal(
        "--note for a project not found",
        &nothing,
        &["resume", "--note", "n", "no-such-project"],
        &[],
    ));
    let world = closed_world("t14-early-state-file");
    world.write("a-file", "not a directory\n");
    let a_file = world.root.join("a-file");
    let ended = ran(
        &world,
        &["resume", "--note", "n", "p0"],
        &[("WS_STATE_DIR", a_file.as_os_str())],
    );
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.err.contains("is not a directory"), "{ended:?}");
    assert_eq!(lock_state(&lock_file(&world)), Lock::Absent);
    assert_eq!(
        std::fs::read_to_string(&a_file).unwrap(),
        "not a directory\n"
    );
    refused.push(format!(
        "--note with a state directory that is a file ({})",
        ended.said()
    ));
    #[cfg(unix)]
    {
        let world = closed_world("t14-early-state-nowhere");
        let dangling = world.root.join("dangling");
        std::os::unix::fs::symlink(world.root.join("nowhere"), &dangling).unwrap();
        let ended = ran(
            &world,
            &["resume", "--note", "n", "p0"],
            &[("WS_STATE_DIR", dangling.as_os_str())],
        );
        assert_eq!(ended.code, Some(1), "{ended:?}");
        assert!(ended.err.contains("leads nowhere"), "{ended:?}");
        assert!(!world.root.join("nowhere").exists());
        assert_eq!(lock_state(&lock_file(&world)), Lock::Absent);
        refused.push(format!(
            "--note with a state directory that is a link leading nowhere ({})",
            ended.said()
        ));
    }
    for line in refused {
        say("T14", format!("an early refusal made no lock file: {line}"));
    }
}

// --- T15: one after the other with the released 0.1.19 -----------------------------------------

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One version's step of T15: which (0 or 1), the project, and the note when it is a note.
type Step = (usize, &'static str, Option<&'static str>);

/// `programs[0]` and `programs[1]` one after the other on one state directory: opens and notes
/// of each, each extending what the other wrote. Held after every step: it exited 0; the
/// registry whole by both readers, holding exactly what both recorded, each entry with its own
/// path, and every other entry's `opened` as it was (read whole, extended, not replaced); every
/// note there; the lock file absent until 0.1.20 first writes, then the same empty file
/// whatever runs (0.1.19 is not disturbed by it, and leaves it as it is). And at the end both
/// versions' `ws resume --json` say the same.
fn interop(case: &str, programs: [(&str, &Path); 2]) -> String {
    let world = closed_world(case);
    let (state, file, lock) = (state_dir(&world), registry_file(&world), lock_file(&world));
    let steps: [Step; 8] = [
        (0, "p0", None),
        (1, "p1", None),
        (0, "p2", Some("from the first")),
        (1, "p3", Some("from the second")),
        (0, "p1", None),
        (1, "p0", None),
        (0, "p3", Some("again, from the first")),
        (1, "p2", None),
    ];
    let mut recorded: BTreeMap<String, String> = BTreeMap::new();
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let mut lock_made: Option<owned::Identity> = None;
    let mut said = Vec::new();
    for (n, &(by, project, note)) in steps.iter().enumerate() {
        let (version, program) = programs[by];
        let before: BTreeMap<String, Option<String>> = match registry::load(&file).unwrap() {
            Some(registry) => registry
                .names()
                .map(|name| {
                    (
                        name.to_string(),
                        registry.opened_of(name).map(str::to_string),
                    )
                })
                .collect(),
            None => BTreeMap::new(),
        };
        let args: Vec<&str> = match note {
            Some(note) => vec!["resume", "--note", note, project],
            None => open_cd(project).to_vec(),
        };
        let ended = start_program(&world, program, &args, &[]).finish();
        assert!(ended.ok(), "step {n}, {version}: {ended:?}");
        let session = session_of(&world, project);
        recorded.insert(session.clone(), text(&project_dir(&world, project)));
        if let Some(note) = note {
            notes.insert(session.clone(), note.to_string());
        }
        let after = whole(&file);
        assert_eq!(
            names(&after),
            recorded.keys().cloned().collect::<Vec<_>>(),
            "step {n}, {version}"
        );
        for (name, path) in &recorded {
            assert_eq!(after.path_of(name), Some(Some(path.as_str())), "step {n}");
        }
        for (name, opened) in &before {
            if *name != session {
                assert_eq!(
                    after.opened_of(name).map(str::to_string),
                    *opened,
                    "step {n}, {version}: another's entry was changed"
                );
            }
        }
        for (name, note) in &notes {
            assert_eq!(
                std::fs::read_to_string(state.join("notes").join(format!("{name}.txt"))).unwrap(),
                *note,
                "step {n}, {version}"
            );
        }
        let lock_now = owned::identity(&lock).ok();
        if version == "0.1.20" && lock_made.is_none() {
            lock_made = lock_now;
            assert!(lock_made.is_some(), "step {n}: 0.1.20 made no lock file");
        }
        assert_eq!(lock_now, lock_made, "step {n}, {version}: the lock file");
        if lock_made.is_some() {
            assert_eq!(std::fs::metadata(&lock).unwrap().len(), 0);
        }
        assert!(temporaries(&state).is_empty());
        said.push(format!(
            "{version} {}",
            if note.is_some() { "note" } else { "open" }
        ));
    }
    let listed: Vec<Ended> = programs
        .iter()
        .map(|(_, program)| start_program(&world, program, &["resume", "--json"], &[]).finish())
        .collect();
    for ended in &listed {
        assert!(ended.ok(), "{ended:?}");
    }
    assert_eq!(
        listed[0].out, listed[1].out,
        "the two versions read the state differently"
    );
    no_python(&world);
    format!(
        "{} first, then {}: {}; each exited 0, each read whole and extended what the other wrote \
         ({} entries, {} notes at the end), the lock file made by 0.1.20's first write and left \
         as it is by 0.1.19; both versions' `ws resume --json` the same",
        programs[0].0,
        programs[1].0,
        said.join(", "),
        recorded.len(),
        notes.len()
    )
}

/// Sequential interoperability with the released 0.1.19 (plan C, L): only when
/// `WS_RELEASED_0119` names a file whose SHA-256 is the release's (anything else is refused);
/// both orders. Not a test of mixed versions at once, which the lock does not cover. Without
/// it, one line says it was not run.
#[test]
fn t15_one_after_the_other_with_the_released_0_1_19() {
    let Some(named) = std::env::var_os("WS_RELEASED_0119") else {
        say(
            "T15",
            "not run: WS_RELEASED_0119 does not name the released 0.1.19 (CI has no released \
             binary), so nothing was compared with it",
        );
        return;
    };
    let released = PathBuf::from(named);
    let bytes = std::fs::read(&released).unwrap_or_else(|error| {
        panic!(
            "WS_RELEASED_0119: {} cannot be read ({error})",
            released.display()
        )
    });
    let pinned = if cfg!(windows) {
        RELEASED_WINDOWS
    } else {
        RELEASED_LINUX
    };
    let digest = sha256(&bytes);
    assert_eq!(
        digest,
        pinned,
        "WS_RELEASED_0119: {} is not the released 0.1.19 (its SHA-256 is not the release's): \
         refused",
        released.display()
    );
    let world = closed_world("t15-versions");
    let theirs = start_program(&world, &released, &["--version"], &[]).finish();
    let ours = start(&world, &["--version"], &[]).finish();
    assert!(theirs.out.starts_with("ws 0.1.19 "), "{theirs:?}");
    assert!(
        ours.out
            .starts_with(concat!("ws ", env!("CARGO_PKG_VERSION"))),
        "{ours:?}"
    );
    say(
        "T15",
        format!(
            "{} (sha256 {digest}) says \"{}\"; this build says \"{}\"",
            released.display(),
            theirs.out.trim(),
            ours.out.trim()
        ),
    );
    let this = Path::new(worlds::WS);
    say(
        "T15",
        interop(
            "t15-released-first",
            [("0.1.19", released.as_path()), ("0.1.20", this)],
        ),
    );
    say(
        "T15",
        interop(
            "t15-this-first",
            [("0.1.20", this), ("0.1.19", released.as_path())],
        ),
    );
}
