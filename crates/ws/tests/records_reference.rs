//! What the Python's record store, `ws runs` and `ws bench` do, on record (stage 2.5,
//! step 0: references only; nothing here is held against the Rust yet, because the Rust
//! has none of it).
//!
//! Each case is the Python started by itself in a closed world (`support/worlds.rs`) whose
//! PATH holds only that world's stand-ins: `git`, `mise` (which is how hyperfine is
//! reached), `fzf`, `tasklist` and the commands that are "run" are `wsfake`, which records
//! how it was started and does nothing, or the test's own workload
//! (`support/records_workload.py`). What was observed is a transcript
//! (`fixtures/phase2/records_reference/<case>.snap`, and `.windows.snap` on Windows): the
//! exit status, stdout and stderr **as bytes**, every stand-in's argv and the directory it
//! was started in, every file written, changed or removed with its Unix mode, and for the
//! cases that hold processes, which of them were left when `ws` returned.
//!
//! The records are written only by `WS_BLESS_RECORDS_REFERENCE=1`, from the Python's own
//! run, for the OS it runs on; without it every case is compared with its record. That
//! variable is this file's alone: no other suite reads it, and this file writes nowhere
//! but its own directory.
//!
//! A case marked `not a requirement` records something the Python does that the Rust is
//! not to reproduce (the owner's decisions of 2026-12-13, phase 2 plan, "2.5: the plan",
//! section L): the record says what the Python did, the note says what was decided.
//!
//! Processes. A case that holds a process starts `ws` in a process group of its own and
//! signals only that group, which the test made and whose leader it holds unreaped. The
//! workloads are the test's own script: each ends when the test says so and ends by
//! itself after 30 seconds whatever happens; the test asks after them by pid **and** start
//! time and never ends anything by name. Every start of `ws` and of a workload has a
//! deadline of its own (the small questions asked of the interpreter itself, what it
//! calls this machine, a signal sent, a record checked, are plain waits).

#[path = "support/worlds.rs"]
mod worlds;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use worlds::{Content, World};

const WORKLOAD: &str = include_str!("support/records_workload.py");
const HYPERFINE_2: &str = include_str!("fixtures/phase2/records/hyperfine-2.0.0.json");
/// Constructed, not recorded: see `fixtures/phase2/records/PROVENANCE.md`.
const HYPERFINE_LEGACY: &str =
    include_str!("fixtures/phase2/records/hyperfine-legacy-constructed.json");

/// How long any one start may take before the test ends it and fails.
const DEADLINE: Duration = Duration::from_secs(60);
/// How long, once a program has ended, its output may take to end too.
const COLLECTING: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq)]
enum On {
    Both,
    /// Unix permissions, or a Unix error's wording.
    Unix,
    /// Held processes and signals, asked after through `/proc`.
    Linux,
    Windows,
}

#[derive(Clone, Copy, PartialEq)]
enum Until {
    /// The workload made its `ready` file.
    Ready,
    /// And `ws` has written this many bytes of the workload's output to the run's
    /// `output.log` and to its own stdout (after the line that names the run).
    Logged(u64),
    /// This stand-in has recorded a call.
    Called(&'static str),
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    /// Run to the end.
    Run,
    /// Run to the end with a limit on the size of any file `ws` writes (RLIMIT_FSIZE).
    FileLimit(u64),
    /// SIGINT to the process group of `ws`, as a terminal's Ctrl-C.
    Interrupt(Until),
    /// SIGTERM to `ws` alone.
    Terminate(Until),
    /// `ws` killed outright.
    Kill(Until),
    /// While `ws` is held running: the `during` commands, then the workload is released.
    Hold(Until),
    /// Whoever reads the stdout of `ws` goes away after its first lines.
    ReaderLeaves,
}

struct Case {
    name: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    on: On,
    act: Act,
    /// Commands run while `ws` is held (`Act::Hold`).
    during: &'static [&'static [&'static str]],
    /// Commands run afterwards in the same world.
    then: &'static [&'static [&'static str]],
    /// Empty, or what in this record the Rust is not to reproduce, and what was decided.
    not_required: &'static str,
}

const fn case(name: &'static str, args: &'static [&'static str], setup: fn(&World)) -> Case {
    Case {
        name,
        args,
        setup,
        on: On::Both,
        act: Act::Run,
        during: &[],
        then: &[],
        not_required: "",
    }
}

impl Case {
    const fn on(mut self, on: On) -> Case {
        self.on = on;
        self
    }
    const fn act(mut self, act: Act) -> Case {
        self.act = act;
        self
    }
    const fn during(mut self, during: &'static [&'static [&'static str]]) -> Case {
        self.during = during;
        self
    }
    const fn then(mut self, then: &'static [&'static [&'static str]]) -> Case {
        self.then = then;
        self
    }
    const fn not_required(mut self, why: &'static str) -> Case {
        self.not_required = why;
        self
    }
}

// --- what the machine is, asked once ----------------------------------------------------

struct Facts {
    python: PathBuf,
    /// `platform.node()` and `platform.platform()`: what the Python writes in a record.
    host: String,
    platform: String,
    /// The pid of a process of this test's that has ended and been waited for.
    dead: u32,
    /// This program's own description of the platform (the Rust writes this).
    native_platform: String,
    /// That process, kept: on Windows its number is not given to another process while
    /// this handle is open (seen in CI: without it, a `ws` started later had the number).
    _gone: std::sync::Mutex<Child>,
}

fn facts() -> Option<&'static Facts> {
    static FACTS: OnceLock<Option<Facts>> = OnceLock::new();
    FACTS
        .get_or_init(|| {
            let python = worlds::python()?;
            let asked = Command::new(&python)
                .args([
                    "-I",
                    "-c",
                    "import platform; print(platform.node()); print(platform.platform())",
                ])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&asked.stdout).replace("\r\n", "\n");
            let mut lines = text.lines();
            let host = lines.next()?.to_string();
            let platform = lines.next()?.to_string();
            let mut gone = Command::new(&python)
                .args(["-I", "-c", "pass"])
                .spawn()
                .ok()?;
            let dead = gone.id();
            gone.wait().ok()?;
            Some(Facts {
                python,
                host,
                platform,
                dead,
                native_platform: ws::records::context::platform().ok()?,
                _gone: std::sync::Mutex::new(gone),
            })
        })
        .as_ref()
}

/// Text of a fixture or a command line with what only a run knows put in.
fn filled(text: &str, world: &World) -> String {
    let facts = facts().expect("a Python");
    let root = world.root.display().to_string();
    let json = |text: &str| text.replace('\\', "\\\\");
    text.replace("<ROOTJSON>", &json(&root))
        .replace("<ROOT>", &root)
        .replace("<PYJSON>", &json(&facts.python.display().to_string()))
        .replace("<PY>", &facts.python.display().to_string())
        .replace(
            "<W>",
            &world.root.join("work").join("w.py").display().to_string(),
        )
        .replace("<HOST>", &json(&facts.host))
        .replace("<PLATFORM>", &json(&facts.platform))
        .replace("<LIVE>", &std::process::id().to_string())
        .replace("<DEAD>", &facts.dead.to_string())
}

// --- fixtures ---------------------------------------------------------------------------

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

/// The world every case starts from: nothing of the machine's on PATH, commands run from
/// a plain directory, each stand-in records where it was started, and `git` answers as a
/// clean checkout on `main` would.
fn base(world: &World) {
    world.write("only-world-path", "");
    world.write("env", "WSFAKE_RECORD_CWD=1\n");
    std::fs::create_dir_all(world.root.join("home/work")).unwrap();
    world.write("cwd", "home/work\n");
    git(world, "");
}

fn git(world: &World, status: &str) {
    world.stand_in("git");
    world.write("fake/git.head", &format!("{REVISION}\n"));
    world.write("fake/git.branch", "main\n");
    world.write("fake/git.status", status);
    world.write(
        "fake/git.rules",
        "rev-parse HEAD\tgit.head\t0\nbranch --show-current\tgit.branch\t0\nstatus --porcelain\tgit.status\t0\n",
    );
}

/// A command to run: a stand-in that prints `out` and ends with `exit`.
fn job(world: &World, out: &[u8], exit: i32) {
    world.stand_in("job");
    std::fs::write(world.root.join("fake/job.stdout"), out).unwrap();
    world.write("fake/job.exit", &format!("{exit}\n"));
}

fn workload(world: &World) {
    world.write("work/w.py", WORKLOAD);
    std::fs::create_dir_all(world.root.join("work/pids")).unwrap();
}

fn id(n: u32) -> String {
    format!("2026010{n}-030405-000000-aaaaaaaaaaa{n}")
}

/// A record as the Python writes one (two spaces, the members in its order), with some
/// members given another JSON value, or left out (`<absent>`), or added at the end.
fn record(kind: &str, n: u32, over: &[(&str, &str)]) -> String {
    let id = id(n);
    let quoted = format!("\"{id}\"");
    let started = format!("\"2026-01-0{n}T03:04:05+00:00\"");
    let ended = format!("\"2026-01-0{n}T03:04:07+00:00\"");
    let mut members: Vec<(&str, String)> = vec![
        ("cwd", "\"<ROOTJSON>/home/work\"".to_string()),
        ("host", "\"<HOST>\"".to_string()),
        ("platform", "\"<PLATFORM>\"".to_string()),
        ("revision", format!("\"{REVISION}\"")),
        ("branch", "\"main\"".to_string()),
        ("dirty", "false".to_string()),
        ("started", started),
        ("id", quoted),
    ];
    if kind == "runs" {
        members.extend([
            ("argv", "[\n    \"job\"\n  ]".to_string()),
            ("label", "\"\"".to_string()),
            ("pid", "4242".to_string()),
            ("status", "\"finished\"".to_string()),
            ("exit_code", "0".to_string()),
            ("duration", "125.5".to_string()),
            ("ended", ended),
        ]);
    } else {
        members.extend([
            ("label", "\"\"".to_string()),
            ("command", "\"sleep 0.01\"".to_string()),
            ("runs", "10".to_string()),
            ("warmup", "1".to_string()),
            ("status", "\"finished\"".to_string()),
            ("exit_code", "0".to_string()),
            ("ended", ended),
            ("result", LEGACY_RESULT.to_string()),
        ]);
    }
    for (name, value) in over {
        match members.iter_mut().find(|(member, _)| *member == *name) {
            Some(member) => member.1 = value.to_string(),
            None => members.push((*name, value.to_string())),
        }
    }
    let lines: Vec<String> = members
        .iter()
        .filter(|(_, value)| value != "<absent>")
        .map(|(name, value)| format!("  \"{name}\": {value}"))
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

/// hyperfine 1.x's `results[0]` (constructed: see the fixture), and 2.0's (recorded).
const LEGACY_RESULT: &str = "{\n    \"command\": \"sleep 0.01\",\n    \"mean\": 0.014328029333333334,\n    \"stddev\": 0.0005596637703267317,\n    \"median\": 0.014037734000000001,\n    \"min\": 0.013973157000000002,\n    \"max\": 0.014973197\n  }";
const NEW_RESULT: &str = "{\n    \"command\": \"sleep 0.01\",\n    \"measurements\": [],\n    \"summary\": {\n      \"time_wall_clock\": {\n        \"unit\": \"second\",\n        \"count\": 3,\n        \"mean\": 0.014328029333333334,\n        \"stddev\": 0.0005596637703267317,\n        \"median\": 0.014037734000000001,\n        \"min\": 0.013973157000000002,\n        \"max\": 0.014973197\n      }\n    }\n  }";

fn seed(world: &World, kind: &str, n: u32, over: &[(&str, &str)]) {
    seed_text(world, kind, &id(n), &record(kind, n, over));
}

fn seed_text(world: &World, kind: &str, id: &str, text: &str) {
    let dir = world.root.join("state").join(kind).join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("record.json"), filled(text, world)).unwrap();
    private(&world.root.join("state").join(kind));
}

fn log(world: &World, n: u32, bytes: &[u8]) {
    let dir = world.root.join("state/runs").join(id(n));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("output.log"), bytes).unwrap();
    private(&world.root.join("state/runs"));
}

/// The modes the Python gives what it makes, on what a fixture made: a difference the
/// Python makes afterwards is then its own.
fn private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let mode = if path.is_dir() { 0o700 } else { 0o600 };
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
            if path.is_dir() {
                private(&path);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

// start ---------------------------------------------------------------------------------

fn start_hello(world: &World) {
    base(world);
    job(world, b"hello\n", 0);
}

fn start_fails(world: &World) {
    base(world);
    world.stand_in("job");
    world.write("fake/job.out", "to stdout\n");
    world.write("fake/job.err", "to stderr\n");
    world.write("fake/job.rules", "\tjob.out\t3\tjob.err\n");
}

fn start_binary(world: &World) {
    base(world);
    job(
        world,
        &[0x00, 0xff, 0xfe, b'\n', 0x80, b'a', 0x1b, b'[', b'm'],
        0,
    );
}

fn start_no_newline(world: &World) {
    base(world);
    job(world, b"abc", 0);
}

fn start_crlf(world: &World) {
    base(world);
    job(world, b"one\r\ntwo\r\nthree\rfour\n", 0);
}

fn start_nothing(world: &World) {
    base(world);
    job(world, b"", 0);
}

fn start_255(world: &World) {
    base(world);
    job(world, b"", 255);
}

fn start_windows_status(world: &World) {
    base(world);
    job(world, b"", -1073741510);
}

fn start_plain_file(world: &World) {
    base(world);
    world.write("home/work/plain.txt", "not a program\n");
}

fn start_dirty(world: &World) {
    base(world);
    git(world, " M changed.txt\n");
    job(world, b"hello\n", 0);
}

fn start_no_git(world: &World) {
    start_hello(world);
    let git = world.stand_in("git");
    std::fs::remove_file(git).unwrap();
}

fn start_not_a_repository(world: &World) {
    start_hello(world);
    world.write("fake/git.says", "fatal: not a git repository\n");
    world.write("fake/git.rules", "\t\t128\tgit.says\n");
}

fn start_git_slow(world: &World) {
    start_hello(world);
    world.write("fake/git.status", " M changed.txt\n");
    world.write(
        "fake/git.rules",
        "rev-parse HEAD\tgit.head\t0\nbranch --show-current\tgit.branch\t0\nstatus --porcelain\tgit.status\t0\t\t5600\n",
    );
}

fn start_odd_directory(world: &World) {
    start_hello(world);
    std::fs::create_dir_all(world.root.join("home/w\u{f6}rk dir")).unwrap();
    world.write("cwd", "home/w\u{f6}rk dir\n");
}

fn start_workload(world: &World) {
    base(world);
    workload(world);
}

fn start_typed(world: &World) {
    start_workload(world);
    world.write("stdin", "typed by a person\n");
}

fn start_state_closed(world: &World) {
    start_hello(world);
    std::fs::create_dir_all(world.root.join("state/runs")).unwrap();
    mode(&world.root.join("state/runs"), 0o500);
}

fn mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
}

fn in_a_project(world: &World) {
    start_workload(world);
    world.project("home/projects/alpha");
    world.write("cwd", "home/projects/alpha\n");
}

// rerun ---------------------------------------------------------------------------------

fn rerun_elsewhere(world: &World) {
    start_hello(world);
    std::fs::create_dir_all(world.root.join("home/elsewhere")).unwrap();
    seed(
        world,
        "runs",
        1,
        &[
            ("cwd", "\"<ROOTJSON>/home/elsewhere\""),
            (
                "argv",
                "[\n    \"job\",\n    \"a b\",\n    \"-x\",\n    \"\"\n  ]",
            ),
            ("label", "\"nightly\""),
            ("exit_code", "3"),
        ],
    );
}

fn rerun_directory_gone(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("cwd", "\"<ROOTJSON>/home/gone\"")]);
}

fn rerun_directory_a_file(world: &World) {
    start_hello(world);
    world.write("home/afile", "x\n");
    seed(world, "runs", 1, &[("cwd", "\"<ROOTJSON>/home/afile\"")]);
}

fn rerun_leading_dashes(world: &World) {
    start_hello(world);
    seed(
        world,
        "runs",
        1,
        &[(
            "argv",
            "[\n    \"--\",\n    \"job\",\n    \"--\",\n    \"x\"\n  ]",
        )],
    );
}

fn rerun_argv_text(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("argv", "\"job\"")]);
}

fn rerun_argv_empty(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("argv", "[]")]);
}

fn rerun_argv_numbers(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("argv", "[\n    \"job\",\n    7\n  ]")]);
}

fn rerun_argv_nested(world: &World) {
    start_hello(world);
    seed(
        world,
        "runs",
        1,
        &[("argv", "[\n    [\n      \"job\"\n    ]\n  ]")],
    );
}

fn rerun_no_argv(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("argv", "<absent>")]);
}

fn rerun_no_cwd(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("cwd", "<absent>")]);
}

fn rerun_cwd_number(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("cwd", "7")]);
}

fn rerun_label_number(world: &World) {
    start_hello(world);
    seed(world, "runs", 1, &[("label", "7")]);
}

fn rerun_argv_nul(world: &World) {
    start_hello(world);
    seed(
        world,
        "runs",
        1,
        &[("argv", "[\n    \"job\",\n    \"a\\u0000b\"\n  ]")],
    );
}

fn rerun_argv_surrogate(world: &World) {
    start_workload(world);
    seed(
        world,
        "runs",
        1,
        &[(
            "argv",
            "[\n    \"<PYJSON>\",\n    \"<ROOTJSON>/work/w.py\",\n    \"args\",\n    \"\\udcff\",\n    \"caf\\u00e9 \\ud83d\\ude00\"\n  ]",
        )],
    );
}

fn rerun_running(world: &World) {
    start_hello(world);
    seed(
        world,
        "runs",
        1,
        &[
            ("pid", "<LIVE>"),
            ("status", "\"running\""),
            ("exit_code", "<absent>"),
            ("duration", "<absent>"),
            ("ended", "<absent>"),
        ],
    );
    tasklist(world);
}

// list, show, search ----------------------------------------------------------------------

/// On Windows the Python asks `tasklist` whether a pid is alive: a stand-in that answers
/// that this test's own pid is, and no other.
fn tasklist(world: &World) {
    world.stand_in("tasklist");
    world.write(
        "fake/tasklist.live",
        &format!(
            "\"python.exe\",\"{}\",\"Console\",\"1\",\"12,345 K\"\n",
            std::process::id()
        ),
    );
    world.write(
        "fake/tasklist.none",
        "INFO: No tasks are running which match the specified criteria.\n",
    );
    world.write(
        "fake/tasklist.rules",
        &format!(
            "PID eq {} /FO\ttasklist.live\t0\n\ttasklist.none\t0\n",
            std::process::id()
        ),
    );
}

const RUNNING: &[(&str, &str)] = &[
    ("status", "\"running\""),
    ("exit_code", "<absent>"),
    ("duration", "<absent>"),
    ("ended", "<absent>"),
];

fn running(world: &World, n: u32, more: &[(&str, &str)]) {
    let mut over = RUNNING.to_vec();
    over.extend_from_slice(more);
    seed(world, "runs", n, &over);
}

fn several(world: &World) {
    base(world);
    tasklist(world);
    seed(world, "runs", 1, &[]);
    log(world, 1, b"built in 2s\nall good\n");
    seed(
        world,
        "runs",
        2,
        &[
            (
                "argv",
                "[\n    \"mise\",\n    \"run\",\n    \"test suite\",\n    \"it's\"\n  ]",
            ),
            ("label", "\"Nightly\""),
            ("exit_code", "3"),
            ("duration", "300.456"),
            ("dirty", "true"),
        ],
    );
    log(
        world,
        2,
        b"FAILED: Stra\xc3\x9fe\nerror: \xff\xfe not text\nlast line, no line break",
    );
    seed(
        world,
        "runs",
        3,
        &[("exit_code", "-15"), ("duration", "240.04")],
    );
    log(world, 3, b"");
    running(world, 4, &[("host", "\"another-host\""), ("pid", "<LIVE>")]);
    running(world, 5, &[("pid", "<DEAD>")]);
    running(world, 6, &[("pid", "<LIVE>"), ("label", "\"caf\\u00e9\"")]);
    log(world, 6, b"so far\r\nSTRASSE\r\n");
    seed(
        world,
        "runs",
        7,
        &[
            ("exit_code", "127"),
            ("error", "\"[Errno 2] No such file or directory: 'job'\""),
        ],
    );
}

fn none(world: &World) {
    base(world);
}

fn damaged(world: &World) {
    several(world);
    seed_text(
        world,
        "runs",
        "20260108-030405-000000-notjson00000",
        "{ not json\n",
    );
    seed_text(
        world,
        "runs",
        "20260108-030405-000000-alist0000000",
        "[1, 2]\n",
    );
    seed_text(world, "runs", "20260108-030405-000000-empty0000000", "");
    seed_text(world, "runs", "20260108-030405-000000-notutf800000", "");
    std::fs::write(
        world
            .root
            .join("state/runs/20260108-030405-000000-notutf800000/record.json"),
        b"{\"id\": \"\xff\"}\n",
    )
    .unwrap();
    // Its `id` names another directory.
    seed_text(
        world,
        "runs",
        "20260108-030405-000000-otherid00000",
        &record("runs", 1, &[]),
    );
    // A directory with no record, a record that is a directory, and a file among them.
    std::fs::create_dir_all(
        world
            .root
            .join("state/runs/20260108-030405-000000-norecord0000"),
    )
    .unwrap();
    std::fs::create_dir_all(
        world
            .root
            .join("state/runs/20260108-030405-000000-recorddir000/record.json"),
    )
    .unwrap();
    world.write("state/runs/afile", "x\n");
    private(&world.root.join("state/runs"));
}

fn rerun_latest_unreadable(world: &World) {
    damaged(world);
    job(world, b"hello\n", 0);
}

fn one(world: &World, over: &[(&str, &str)]) {
    base(world);
    tasklist(world);
    seed(world, "runs", 1, over);
    log(world, 1, b"its output\n");
}

fn one_no_argv(world: &World) {
    one(world, &[("argv", "<absent>")]);
}

fn one_no_cwd(world: &World) {
    one(world, &[("cwd", "<absent>")]);
}

fn one_argv_text(world: &World) {
    one(world, &[("argv", "\"rm -rf\"")]);
}

fn one_argv_numbers(world: &World) {
    one(world, &[("argv", "[\n    1,\n    2\n  ]")]);
}

fn one_duration_text(world: &World) {
    one(world, &[("duration", "\"soon\"")]);
}

fn one_duration_null(world: &World) {
    one(world, &[("duration", "null")]);
}

fn one_status_odd(world: &World) {
    one(
        world,
        &[("status", "\"paused\""), ("exit_code", "<absent>")],
    );
}

fn one_no_status(world: &World) {
    one(world, &[("status", "<absent>"), ("exit_code", "<absent>")]);
}

fn one_exit_null(world: &World) {
    one(world, &[("exit_code", "null")]);
}

fn one_with_error(world: &World) {
    one(
        world,
        &[
            ("exit_code", "127"),
            ("error", "\"[Errno 2] No such file or directory: 'job'\""),
        ],
    );
}

fn one_no_log(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
}

fn one_binary_log(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
    log(world, 1, &[0x00, 0xff, b'\r', b'\n', 0x80, b'x']);
}

fn one_log_a_directory(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
    std::fs::create_dir_all(world.root.join("state/runs").join(id(1)).join("output.log")).unwrap();
}

fn pid(world: &World, value: &str) {
    base(world);
    tasklist(world);
    running(world, 1, &[("pid", value)]);
}

/// A pid case whose value names no process of this test's: on Unix the Python's question
/// (`os.kill(pid, 0)`) is not put to the operating system again. It is intercepted, what
/// the Python tried to pass is written down, and the answer is the test's: the one the
/// system gave when the case was first recorded (2026-12-13, on Linux, as an ordinary
/// user). The record says that the answer is simulated.
fn pid_simulated(world: &World, value: &str, pid: i64, answer: &str) {
    self::pid(world, value);
    world.write("liveness", &format!("{pid} {answer}\n"));
}

fn pid_zero(world: &World) {
    pid_simulated(world, "0", 0, "success");
}
fn pid_minus_one(world: &World) {
    pid_simulated(world, "-1", -1, "success");
}
fn pid_minus_many(world: &World) {
    pid_simulated(world, "-4194304", -4194304, "no-such-process");
}
fn pid_text(world: &World) {
    pid(world, "\"12abc\"");
}
fn pid_number_as_text(world: &World) {
    pid(world, "\"<DEAD>\"");
}
fn pid_live_as_text(world: &World) {
    pid(world, "\"<LIVE>\"");
}
fn pid_live_fraction(world: &World) {
    pid(world, "<LIVE>.9");
}
fn pid_fraction(world: &World) {
    pid(world, "<DEAD>.9");
}
fn pid_huge(world: &World) {
    pid(world, "99999999999999999999");
}
fn pid_beyond_32_bits(world: &World) {
    pid(world, "4294967297");
}
fn pid_null(world: &World) {
    pid(world, "null");
}
fn pid_true(world: &World) {
    pid_simulated(world, "true", 1, "not-permitted");
}
fn pid_absent(world: &World) {
    pid(world, "<absent>");
}
fn pid_a_list(world: &World) {
    pid(world, "[]");
}

fn two_alike(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
    seed(world, "runs", 2, &[]);
    log(world, 1, b"one\n");
    log(world, 2, b"two\n");
}

fn search_long(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
    let mut line = vec![b'x'; 70_000];
    line.extend_from_slice(b" needle here\nshort needle\n");
    log(world, 1, &line);
}

fn search_folding(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
    log(
        world,
        1,
        "Stra\u{df}e\nSTRASSE\nstrasse\n\u{130}stanbul\ni\u{307}stanbul\nistanbul\n\u{fb01}n\nFIN\n\u{3a3}\u{3b9}\u{3c3}\u{3c5}\u{3c6}\u{3bf}\u{3c2}\n"
            .as_bytes(),
    );
}

fn search_line_ends(world: &World) {
    base(world);
    seed(world, "runs", 1, &[]);
    log(
        world,
        1,
        b"one\r\ntwo\rthree\n\nfive\x0bstill five\x0cand still\n",
    );
}

// the picker ------------------------------------------------------------------------------

fn at_a_terminal(world: &World, picks: &[&str]) {
    several(world);
    job(world, b"hello\n", 0);
    world.person(picks, "");
    world.write("env", "WSFAKE_RECORD_CWD=1\n");
}

fn picker_enter(world: &World) {
    at_a_terminal(world, &[&format!("!print:\\n{}\\tshown", id(2))]);
}
fn picker_rerun(world: &World) {
    at_a_terminal(world, &[&format!("!print:ctrl-r\\n{}\\tshown", id(1))]);
}
fn picker_cancel(world: &World) {
    at_a_terminal(world, &["!cancel"]);
}
fn picker_no_match(world: &World) {
    at_a_terminal(world, &["!none"]);
}
fn picker_unoffered(world: &World) {
    at_a_terminal(world, &["!print:\\n20260101\\tnever offered"]);
}
fn picker_unoffered_latest(world: &World) {
    at_a_terminal(world, &["!print:ctrl-r\\nlatest\\tnever offered"]);
}
fn picker_other_key(world: &World) {
    at_a_terminal(world, &[&format!("!print:ctrl-x\\n{}\\tshown", id(1))]);
}
fn picker_two_rows(world: &World) {
    at_a_terminal(
        world,
        &[&format!("!print:\\n{}\\tshown\\n{}\\tshown", id(1), id(2))],
    );
}
fn picker_no_key_line(world: &World) {
    at_a_terminal(world, &[&format!("!print:{}\\tshown", id(1))]);
}
fn terminal_without_fzf(world: &World) {
    several(world);
    world.write("tty", "");
}

// bench -----------------------------------------------------------------------------------

/// `mise exec hyperfine -- hyperfine …` answered by a stand-in: what it prints, how it
/// ends, and the export it leaves where `--export-json` says (or none).
fn hyperfine(world: &World, exit: i32, export: Option<&str>) {
    base(world);
    world.write(
        "fake/mise.says",
        "Benchmark 1: sleep 0.01\n  Time (mean):  14.3 ms\n",
    );
    world.write(
        "fake/mise.rules",
        &format!("exec hyperfine\tmise.says\t{exit}\n"),
    );
    if let Some(export) = export {
        world.write("fake/mise.result", export);
        world.write("fake/mise.export", "--export-json\tmise.result\n");
    }
}

fn bench_new(world: &World) {
    hyperfine(world, 0, Some(HYPERFINE_2));
}
fn bench_legacy(world: &World) {
    hyperfine(world, 0, Some(HYPERFINE_LEGACY));
}
fn bench_fails(world: &World) {
    hyperfine(world, 1, None);
}
fn bench_fails_with_an_export(world: &World) {
    hyperfine(world, 1, Some(HYPERFINE_LEGACY));
}
fn bench_no_mise(world: &World) {
    base(world);
    let mise = world.stand_in("mise");
    std::fs::remove_file(mise).unwrap();
}
fn bench_no_export(world: &World) {
    hyperfine(world, 0, None);
}
fn bench_export_not_json(world: &World) {
    hyperfine(world, 0, Some("Benchmark 1: not json\n"));
}
fn bench_export_empty(world: &World) {
    hyperfine(world, 0, Some(""));
}
fn bench_export_no_results(world: &World) {
    hyperfine(world, 0, Some("{}\n"));
}
fn bench_export_results_empty(world: &World) {
    hyperfine(world, 0, Some("{\"results\": []}\n"));
}
fn bench_export_results_text(world: &World) {
    hyperfine(world, 0, Some("{\"results\": \"none\"}\n"));
}
fn bench_export_a_list(world: &World) {
    hyperfine(world, 0, Some("[]\n"));
}
fn bench_export_not_finite(world: &World) {
    hyperfine(
        world,
        0,
        Some("{\"results\": [{\"command\": \"x\", \"mean\": NaN, \"stddev\": Infinity}]}\n"),
    );
}
fn bench_export_not_utf8(world: &World) {
    hyperfine(world, 0, None);
    std::fs::write(
        world.root.join("fake/mise.result"),
        b"{\"results\": [\"\xff\"]}\n",
    )
    .unwrap();
    world.write("fake/mise.export", "--export-json\tmise.result\n");
}
fn bench_slow(world: &World) {
    base(world);
    world.write("fake/mise.rules", "exec hyperfine\t\t0\t\t8000\n");
}

fn benches(world: &World) {
    base(world);
    tasklist(world);
    seed(world, "bench", 1, &[]);
    seed(
        world,
        "bench",
        2,
        &[
            ("label", "\"after\""),
            (
                "result",
                "{\n    \"command\": \"sleep 0.01\",\n    \"mean\": 0.012,\n    \"stddev\": null\n  }",
            ),
        ],
    );
    seed(
        world,
        "bench",
        3,
        &[("result", NEW_RESULT), ("revision", "\"\"")],
    );
    seed(
        world,
        "bench",
        4,
        &[("exit_code", "1"), ("result", "<absent>")],
    );
    seed(
        world,
        "bench",
        5,
        &[
            ("status", "\"running\""),
            ("exit_code", "<absent>"),
            ("ended", "<absent>"),
            ("result", "<absent>"),
        ],
    );
}

fn bench_pair(world: &World, first: &[(&str, &str)], second: &[(&str, &str)]) {
    base(world);
    seed(world, "bench", 1, first);
    seed(world, "bench", 2, second);
}

fn mean(value: &str) -> String {
    format!(
        "{{\n    \"command\": \"sleep 0.01\",\n    \"mean\": {value},\n    \"stddev\": 0.001\n  }}"
    )
}

fn compare_alike(world: &World) {
    bench_pair(world, &[], &[("result", &mean("0.012"))]);
}
fn compare_new(world: &World) {
    bench_pair(world, &[("result", NEW_RESULT)], &[("result", NEW_RESULT)]);
}
fn compare_mixed(world: &World) {
    bench_pair(world, &[], &[("result", NEW_RESULT)]);
}
fn compare_host(world: &World) {
    bench_pair(world, &[("host", "\"another-host\"")], &[]);
}
fn compare_platform(world: &World) {
    bench_pair(
        world,
        &[("platform", "\"Linux-6.1.0-test-x86_64-with-glibc2.34\"")],
        &[("platform", "\"Linux-6.1.0-test-x86_64-with-glibc2.42\"")],
    );
}
fn compare_cwd(world: &World) {
    bench_pair(world, &[("cwd", "\"<ROOTJSON>/home/elsewhere\"")], &[]);
}
fn compare_command(world: &World) {
    bench_pair(world, &[("command", "\"sleep 0.02\"")], &[]);
}
fn compare_everything(world: &World) {
    bench_pair(
        world,
        &[
            ("host", "\"another-host\""),
            ("platform", "\"Plan9\""),
            ("cwd", "\"/elsewhere\""),
            ("command", "\"sleep 0.02\""),
        ],
        &[("result", &mean("0.02"))],
    );
}
fn compare_no_result(world: &World) {
    bench_pair(world, &[], &[("result", "<absent>"), ("exit_code", "1")]);
}
fn compare_zero(world: &World) {
    bench_pair(world, &[("result", &mean("0.0"))], &[]);
}
fn compare_negative(world: &World) {
    bench_pair(world, &[("result", &mean("-1.0"))], &[]);
}
fn compare_null(world: &World) {
    bench_pair(world, &[("result", &mean("null"))], &[]);
}
fn compare_not_finite(world: &World) {
    bench_pair(
        world,
        &[("result", &mean("NaN"))],
        &[("result", &mean("Infinity"))],
    );
}
fn compare_text(world: &World) {
    bench_pair(world, &[("result", &mean("\"fast\""))], &[]);
}
fn compare_whole_number(world: &World) {
    bench_pair(world, &[("result", &mean("2"))], &[("result", &mean("1"))]);
}
fn compare_result_text(world: &World) {
    bench_pair(world, &[("result", "\"none\"")], &[]);
}
fn compare_no_stddev(world: &World) {
    bench_pair(
        world,
        &[("result", "{\n    \"mean\": 0.5\n  }")],
        &[("result", "{\n    \"mean\": 0.25\n  }")],
    );
}
fn compare_no_host(world: &World) {
    bench_pair(world, &[("host", "<absent>")], &[]);
}
fn compare_no_revision(world: &World) {
    bench_pair(world, &[("revision", "<absent>")], &[]);
}
fn bench_no_command(world: &World) {
    bench_pair(world, &[("command", "<absent>")], &[]);
}
fn bench_mean_text(world: &World) {
    bench_pair(world, &[("result", &mean("\"fast\""))], &[]);
}
fn bench_result_text(world: &World) {
    bench_pair(world, &[("result", "\"none\"")], &[]);
}

// resume ----------------------------------------------------------------------------------

fn resume_reads(world: &World) {
    in_a_project(world);
    tasklist(world);
    let alpha = &[("cwd", "\"<ROOTJSON>/home/projects/alpha\"")];
    seed(world, "runs", 1, &[alpha[0], ("exit_code", "3")]);
    let mut live = RUNNING.to_vec();
    live.extend_from_slice(&[alpha[0], ("pid", "<LIVE>")]);
    seed(world, "runs", 2, &live);
    let mut dead = RUNNING.to_vec();
    dead.extend_from_slice(&[alpha[0], ("pid", "<DEAD>")]);
    seed(world, "runs", 3, &dead);
}

// --- the cases ---------------------------------------------------------------------------

const UNSAFE_PID: &str = "the Python gives this value to the operating system as a process to ask after. Decided: only a positive, representable JSON integer is a pid; a Boolean, text, a fraction, zero, a negative number, a missing or out-of-range value is rejected without calling the operating system, and such a record is not running";
const REBUILT: &str = "decided: a record's members are validated before they are used to start anything; a malformed argv, a working directory that is not one, or an argument that cannot be represented is refused, and a different command is never started in its place";
const TRACEBACK: &str = "the Python ends in a traceback. Decided: read-only commands meet damaged or incomplete records without a panic and without writing; a record asked for by name that cannot be used is refused with a message";
const H3: &str = "the Python reads only the legacy top-level statistics, so a record made with the pinned hyperfine (2.0) has no mean it can find. Decided (H3): both formats are read";
const UNUSABLE: &str = "decided (H3): a measurement that is invalid, not finite or otherwise unusable is refused with a clear message";
const ONE_SPOILS_ALL: &str = "one record's member makes the whole listing fail. Decided: read-only commands meet damaged or incomplete records without a panic and without writing, and when a record is skipped is defined";
const BROKEN_PIPE: &str = "the Python ends with status 120 and the interpreter's complaint about its stdout, not with the command's status (which the record does keep). Decided: a broken stdout pipe is not a failure of the journal; capture goes on into the log, and a non-zero child status is preserved";
const LOG_FAILED: &str = "the Python records and returns 127, the placeholder it started with, for a command that ran and that it killed without grace, and its message does not name the log. Decided: the journal failure is reported, the owned workload is safely stopped, and records are finalised only with truthful status";
const SPLIT: &str = "the Python shows a text argv as its characters. Decided: a malformed argv is never read as another command; what a read-only command shows for such a record is to be defined";
const MEMBER: &str = "a missing member is reported as its bare name, in one case after the comparison was printed. Decided: a record asked for by name that cannot be used is refused with a clear message";
const WAITS: &str = "the Python waits for as long as anything holds the output open: a descendant that never closes it would hold ws for good. Decided: no deadlock when a descendant keeps an inherited pipe open; that it waits here is not the requirement";
const NOT_UNICODE: &str = "the Python keeps an argument that is not Unicode as a lone surrogate, records it so, and runs it again as the byte it was. Decided: native record creation and execution use strict Unicode; a non-Unicode argument, label or working directory is refused before a record is made or a workload started; an existing record that holds a lone surrogate is preserved byte for byte, never repaired, and an explicit request for it fails clearly";
const SIGTERM: &str = "SIGTERM ends the Python where it stands: the record says `running` for good and the workload goes on, unrecorded. Decided: the native supervisor handles SIGTERM: it notifies the owned child or process group with SIGTERM, keeps the captured output, allows the five seconds of grace, escalates only against an identity it still owns, and records and returns 143";
const EMPTY_FILTER: &str = "the Python says there are no recorded runs when records exist and none matched. Decided: an empty filtered result says that nothing matched, apart from there being no runs (the rule for what matches, and that an interrupted record without an observed non-zero status is not among --failed, are kept)";
const NULL_EXIT: &str = "the Python shows a null exit_code as `None`, and says there are no recorded runs when none matched. Decided: a null exit_code is shown as unknown, and an empty filtered result says that nothing matched";
const LABEL: &str = "the Python copies a label that is a number into the new record and runs. Decided: a numeric or otherwise malformed label is invalid execution metadata, refused before a record is made";
const SILENT_SKIP: &str = "the Python passes over an unreadable record and says nothing. Decided: a listing may skip an unreadable record, with a concise diagnostic on stderr";
const SUBSTITUTED: &str = "the newest record cannot be read, so the Python takes the one before it for `latest` and runs that. Decided: where a rerun would silently take an older record because the intended latest cannot be interpreted, it refuses";
const UNREADABLE_NAMED: &str = "the Python cannot read the record it is asked for by its whole id and says it found none. Decided: an explicit request for a record that cannot be read or represented fails clearly, saying so";
const NO_STDDEV: &str = "the Python shows a missing standard deviation as `None`. Decided: an unavailable standard deviation may be shown as unavailable, and is never made up";
const UNOFFERED: &str = "decided (H8): the picker accepts one offered, numbered row and an action it supports; a malformed, multi-row or unoffered answer and an unexpected key are refused, and the selected record is not looked for again as a prefix or as latest";
const NO_RESULT: &str = "the Python reports the failure but leaves the record saying `running` (shown as interrupted), with no exit status. Decided: the observed exit status and the fact that no usable result was recorded are both kept, and no misleading successful measurement is left";

const START: &[&str] = &["runs", "start", "--", "job"];
const W_READY: &[&str] = &[
    "runs",
    "start",
    "--",
    "<PY>",
    "<W>",
    "on-int:polite",
    "out:started\\n",
    "who:child",
    "ready",
    "linger",
    "out:finished\\n",
];

const CASES: &[Case] = &[
    // --- runs start: what is recorded, and the bytes ---
    case("start", START, start_hello).then(&[&["runs", "show", "latest"]]),
    case("start-exit-3", START, start_fails),
    case("start-exit-255", START, start_255),
    case("start-nothing-printed", START, start_nothing),
    case("start-without-the-dashes", &["runs", "start", "job", "one", "two"], start_hello),
    case(
        "start-label",
        &["runs", "start", "--label", "nightly build", "--", "job"],
        start_hello,
    ),
    case(
        "start-label-after-the-command",
        &["runs", "start", "job", "--label", "x"],
        start_hello,
    ),
    case(
        "start-label-after-the-dashes",
        &["runs", "start", "--", "--label", "x", "job"],
        start_hello,
    ),
    case(
        "start-odd-arguments",
        &["runs", "start", "--", "job", "a b", "it's", "q\"q", "-x", "--", "", "$HOME", "caf\u{e9}"],
        start_hello,
    ),
    case("start-two-dashes", &["runs", "start", "--", "--", "job"], start_hello),
    case("start-nothing", &["runs", "start"], start_hello),
    case("start-only-dashes", &["runs", "start", "--"], start_hello),
    case("start-only-a-label", &["runs", "start", "--label", "x"], start_hello),
    case(
        "start-empty-word",
        &["runs", "start", "--", ""],
        start_hello,
    ),
    case(
        "start-no-such-program",
        &["runs", "start", "--", "no-such-program-of-this-test"],
        start_hello,
    )
    .then(&[&["runs", "show", "latest"], &["runs", "list"]]),
    case(
        "start-a-file-that-is-no-program",
        &["runs", "start", "--", "<ROOT>/home/work/plain.txt"],
        start_plain_file,
    ),
    case("start-binary-output", START, start_binary).then(&[&["runs", "show", "latest"]]),
    case("start-no-final-newline", START, start_no_newline).then(&[&["runs", "show", "latest"]]),
    case("start-carriage-returns", START, start_crlf).then(&[&["runs", "show", "latest"]]),
    case(
        "start-both-streams",
        &[
            "runs", "start", "--", "<PY>", "<W>", "out:one\\n", "err:two\\n", "out:three", "err:four\\n",
            "exit:4",
        ],
        start_workload,
    ),
    case(
        "start-much-output",
        &["runs", "start", "--", "<PY>", "<W>", "flood:300000", "out:\\nend\\n"],
        start_workload,
    ),
    case(
        "start-reads-what-is-typed",
        &["runs", "start", "--", "<PY>", "<W>", "stdin"],
        start_typed,
    ),
    case(
        "start-the-record-is-there-first",
        &["runs", "start", "--", "<PY>", "<W>", "peek"],
        start_workload,
    ),
    case("start-dirty", START, start_dirty),
    case("start-no-git", START, start_no_git),
    case("start-not-a-repository", START, start_not_a_repository),
    case("start-git-does-not-answer", START, start_git_slow),
    case("start-odd-directory", START, start_odd_directory),
    case("start-windows-status", START, start_windows_status).on(On::Windows),
    case(
        "start-ended-by-sigterm",
        &["runs", "start", "--", "<PY>", "<W>", "out:before\\n", "die:TERM"],
        start_workload,
    )
    .on(On::Linux)
    .then(&[&["runs", "list"], &["runs", "list", "--failed"]]),
    case(
        "start-ended-by-sigkill",
        &["runs", "start", "--", "<PY>", "<W>", "die:KILL"],
        start_workload,
    )
    .on(On::Linux),
    case(
        "start-ended-by-sigint",
        &["runs", "start", "--", "<PY>", "<W>", "on-int:default", "die:INT"],
        start_workload,
    )
    .on(On::Linux),
    // --- runs start: failures of the store ---
    case("start-the-store-cannot-be-written", START, start_state_closed).on(On::Unix),
    case(
        "start-the-final-save-fails",
        &["runs", "start", "--", "<PY>", "<W>", "out:done\\n", "lock", "exit:0"],
        start_workload,
    )
    .on(On::Unix)
    .then(&[&["runs", "list"]])
    .not_required("the Python loses the child's status (it returns 1 for a child that returned 0) and leaves the record saying `running`. Decided: a failed final save is visible, a non-zero child status is preserved, and a child that succeeded whose record could not be saved makes the command return non-zero"),
    case(
        "start-the-final-save-fails-after-a-failure",
        &["runs", "start", "--", "<PY>", "<W>", "lock", "exit:7"],
        start_workload,
    )
    .on(On::Unix)
    .not_required("the Python returns 1, not the child's 7. Decided: a non-zero child status is preserved"),
    case(
        "start-the-log-cannot-be-written",
        &[
            "runs", "start", "--", "<PY>", "<W>", "who:child", "flood:8192", "linger",
        ],
        start_workload,
    )
    .on(On::Linux)
    .act(Act::FileLimit(2048))
    .then(&[&["runs", "show", "latest"]])
    .not_required(LOG_FAILED),
    case(
        "start-the-reader-goes-away",
        &[
            "runs", "start", "--", "<PY>", "<W>", "out:first\\n", "who:child", "ready", "linger",
            "out:second\\n", "exit:5",
        ],
        start_workload,
    )
    .on(On::Unix)
    .act(Act::ReaderLeaves)
    .not_required(BROKEN_PIPE),
    // --- runs start: interruption, with held processes ---
    case("interrupt", W_READY, start_workload)
        .on(On::Linux)
        .act(Act::Interrupt(Until::Logged(8)))
        .then(&[&["runs", "show", "latest"], &["runs", "list", "--failed"]]),
    case(
        "interrupt-a-silent-child",
        &["runs", "start", "--", "<PY>", "<W>", "on-int:default", "who:child", "ready", "linger"],
        start_workload,
    )
    .on(On::Linux)
    .act(Act::Interrupt(Until::Ready)),
    case(
        "interrupt-a-child-that-ignores-it",
        &[
            "runs", "start", "--", "<PY>", "<W>", "on-int:deaf", "out:started\\n", "who:child", "ready",
            "linger",
        ],
        start_workload,
    )
    .on(On::Linux)
    .act(Act::Interrupt(Until::Logged(8))),
    case(
        "interrupt-a-descendant-holds-the-output",
        &[
            "runs", "start", "--", "<PY>", "<W>", "on-int:polite",
            "holder:on-int:default,who:descendant,linger", "out:started\\n", "who:child", "ready",
            "linger",
        ],
        start_workload,
    )
    .on(On::Linux)
    .act(Act::Interrupt(Until::Logged(8))),
    case(
        "interrupt-a-descendant-ignores-it",
        &[
            "runs", "start", "--", "<PY>", "<W>", "on-int:polite",
            "holder:on-int:deaf,who:descendant,linger", "out:started\\n", "who:child", "ready",
            "linger",
        ],
        start_workload,
    )
    .on(On::Linux)
    .act(Act::Interrupt(Until::Logged(8)))
    .not_required("the Python returns with a descendant of the workload still running, and says nothing of it. Decided: a process whose termination cannot be established is reported; detached descendants are a documented containment limit unless their termination is really established"),
    case(
        "interrupt-a-descendant-in-its-own-session",
        &[
            "runs", "start", "--", "<PY>", "<W>", "on-int:polite", "detached:who:descendant,linger",
            "out:started\\n", "who:child", "ready", "linger",
        ],
        start_workload,
    )
    .on(On::Linux)
    .act(Act::Interrupt(Until::Logged(8))),
    case("terminate", W_READY, start_workload)
        .on(On::Linux)
        .act(Act::Terminate(Until::Logged(8)))
        .then(&[&["runs", "list"], &["runs", "show", "latest"]])
    .not_required(SIGTERM),
    case("kill", W_READY, start_workload)
        .on(On::Linux)
        .act(Act::Kill(Until::Logged(8)))
        .then(&[&["runs", "list"], &["runs", "show", "latest"], &["runs", "list", "--failed"]])
    .not_required(EMPTY_FILTER),
    case(
        "the-child-ends-and-a-descendant-holds-the-output",
        &[
            "runs", "start", "--", "<PY>", "<W>", "holder:who:descendant,sleep:700,out:late\\n",
            "out:early\\n", "exit:6",
        ],
        start_workload,
    )
    .on(On::Linux)
    .not_required(WAITS),
    case(
        "the-child-leaves-a-background-process",
        &[
            "runs", "start", "--", "<PY>", "<W>", "detached:who:descendant,linger",
            "out:left one behind\\n", "exit:0",
        ],
        start_workload,
    )
    .on(On::Linux),
    case(
        "held-running-then-finished",
        &["runs", "start", "--label", "held", "--", "<PY>", "<W>", "out:started\\n", "who:child", "ready", "linger"],
        in_a_project,
    )
    .on(On::Linux)
    .act(Act::Hold(Until::Logged(8)))
    .during(&[&["runs", "list"], &["runs", "show", "latest"], &["resume", "--json"]])
    .then(&[&["resume", "--json"]]),
    // --- rerun ---
    case("rerun", &["runs", "rerun", "latest"], rerun_elsewhere).then(&[&["runs", "list"]]),
    case("rerun-by-prefix", &["runs", "rerun", "20260101"], rerun_elsewhere),
    case("rerun-the-directory-is-gone", &["runs", "rerun", "latest"], rerun_directory_gone),
    case("rerun-the-directory-is-a-file", &["runs", "rerun", "latest"], rerun_directory_a_file),
    case("rerun-argv-begins-with-dashes", &["runs", "rerun", "latest"], rerun_leading_dashes)
        .not_required("the Python takes a leading `--` off the recorded argv and runs what follows. Decided: dropping one leading `--` belongs to parsing `runs start`; a recorded argv loses nothing on rerun"),
    case("rerun-argv-is-text", &["runs", "rerun", "latest"], rerun_argv_text).not_required(REBUILT),
    case("rerun-argv-is-empty", &["runs", "rerun", "latest"], rerun_argv_empty),
    case("rerun-argv-holds-a-number", &["runs", "rerun", "latest"], rerun_argv_numbers)
        .not_required(REBUILT),
    case("rerun-argv-holds-a-list", &["runs", "rerun", "latest"], rerun_argv_nested)
        .not_required(REBUILT),
    case("rerun-argv-holds-a-nul", &["runs", "rerun", "latest"], rerun_argv_nul)
    .not_required(REBUILT),
    case("rerun-argv-not-unicode", &["runs", "rerun", "latest"], rerun_argv_surrogate)
        .on(On::Unix)
    .not_required(NOT_UNICODE),
    case("rerun-no-argv", &["runs", "rerun", "latest"], rerun_no_argv).not_required(TRACEBACK),
    case("rerun-no-cwd", &["runs", "rerun", "latest"], rerun_no_cwd).not_required(TRACEBACK),
    case("rerun-cwd-is-a-number", &["runs", "rerun", "latest"], rerun_cwd_number)
        .not_required(TRACEBACK),
    case("rerun-label-is-a-number", &["runs", "rerun", "latest"], rerun_label_number)
    .not_required(LABEL),
    case("rerun-of-one-that-is-running", &["runs", "rerun", "latest"], rerun_running),
    case("rerun-none", &["runs", "rerun", "latest"], none),
    // (On Unix only: added after the Windows records had been written on a runner.)
    case("rerun-latest-cannot-be-read", &["runs", "rerun", "latest"], rerun_latest_unreadable)
        .on(On::Unix)
        .not_required(SUBSTITUTED),
    // --- list ---
    case("list-none", &["runs", "list"], none),
    case("no-action-none", &["runs"], none),
    case("no-action", &["runs"], several),
    case("list", &["runs", "list"], several),
    case("list-json", &["runs", "list", "--json"], several),
    case("list-failed", &["runs", "list", "--failed"], several),
    case("list-query", &["runs", "list", "nightly"], several),
    case("list-query-of-a-member-name", &["runs", "list", "exit_code"], several),
    case("list-query-not-ascii", &["runs", "list", "caf\u{e9}"], several)
    .not_required(EMPTY_FILTER),
    case("list-query-as-json-escapes-it", &["runs", "list", "caf\\u00e9"], several),
    case("list-query-and-failed-json", &["runs", "list", "--json", "--failed", "SUITE"], several),
    case("list-query-empty", &["runs", "list", ""], several),
    // (These two on Unix only: added after the Windows records had been written on a
    // runner. Each shows, unmarked, a rule the owner kept: a word as typed is not looked
    // for in the JSON's escaped text, and a run with no observed non-zero status is not
    // among --failed.)
    case("list-query-not-ascii-json", &["runs", "list", "--json", "caf\u{e9}"], several)
        .on(On::Unix),
    case("list-failed-json", &["runs", "list", "--failed", "--json"], several).on(On::Unix),
    case("list-damaged", &["runs", "list"], damaged)
    .not_required(SILENT_SKIP),
    case("list-record-without-argv", &["runs", "list"], one_no_argv).not_required(TRACEBACK),
    case("list-record-without-cwd", &["runs", "list"], one_no_cwd).not_required(TRACEBACK),
    case("list-argv-is-text", &["runs", "list"], one_argv_text)
    .not_required(SPLIT),
    case("list-argv-holds-numbers", &["runs", "list"], one_argv_numbers).not_required(TRACEBACK),
    case("list-duration-is-text", &["runs", "list"], one_duration_text).not_required(ONE_SPOILS_ALL),
    case("list-duration-is-null", &["runs", "list"], one_duration_null).not_required(TRACEBACK),
    case("list-status-unknown", &["runs", "list"], one_status_odd),
    case("list-no-status", &["runs", "list"], one_no_status),
    case("list-exit-code-null", &["runs", "list", "--failed"], one_exit_null)
        .then(&[&["runs", "list"]])
    .not_required(NULL_EXIT),
    // --- liveness: what is asked of the operating system ---
    case("pid-zero", &["runs", "list"], pid_zero).not_required(UNSAFE_PID),
    case("pid-minus-one", &["runs", "list"], pid_minus_one).not_required(UNSAFE_PID),
    case("pid-negative", &["runs", "list"], pid_minus_many).not_required(UNSAFE_PID),
    case("pid-text", &["runs", "list"], pid_text),
    case("pid-a-number-as-text", &["runs", "list"], pid_number_as_text)
    .not_required(UNSAFE_PID),
    case("pid-a-fraction", &["runs", "list"], pid_fraction)
    .not_required(UNSAFE_PID),
    case("pid-of-a-live-process-as-text", &["runs", "list"], pid_live_as_text)
        .not_required(UNSAFE_PID),
    case("pid-of-a-live-process-as-a-fraction", &["runs", "list"], pid_live_fraction)
        .not_required(UNSAFE_PID),
    case("pid-beyond-any-pid", &["runs", "list"], pid_huge).not_required(TRACEBACK),
    case("pid-beyond-32-bits", &["runs", "list"], pid_beyond_32_bits).not_required(TRACEBACK),
    case("pid-null", &["runs", "list"], pid_null).not_required(TRACEBACK),
    case("pid-true", &["runs", "list"], pid_true).not_required(UNSAFE_PID),
    case("pid-absent", &["runs", "list"], pid_absent),
    case("pid-a-list", &["runs", "list"], pid_a_list).not_required(TRACEBACK),
    // --- show ---
    case("show", &["runs", "show", "20260102-030405-000000-aaaaaaaaaaa2"], several),
    case("show-by-prefix", &["runs", "show", "20260103"], several),
    case("show-latest", &["runs", "show", "latest"], several),
    case("show-running", &["runs", "show", "20260106"], several),
    case("show-interrupted", &["runs", "show", "20260105"], several),
    case("show-of-another-host", &["runs", "show", "20260104"], several),
    case("show-ambiguous", &["runs", "show", "2026010"], several),
    case("show-no-such", &["runs", "show", "2027"], several),
    case("show-latest-none", &["runs", "show", "latest"], none),
    case("show-a-path", &["runs", "show", "../runs/20260101"], several),
    case("show-empty", &["runs", "show", ""], several),
    case("show-a-part-that-is-no-prefix", &["runs", "show", "aaaaaaaaaaa2"], several),
    case("show-upper-case", &["runs", "show", "20260102-030405-000000-AAAAAAAAAAA2"], several),
    case("show-a-damaged-one", &["runs", "show", "20260108-030405-000000-notjson00000"], damaged)
    .not_required(UNREADABLE_NAMED),
    case("show-with-an-error", &["runs", "show", "latest"], one_with_error),
    case("show-no-log", &["runs", "show", "latest"], one_no_log),
    case("show-log-not-text", &["runs", "show", "latest"], one_binary_log),
    case("show-log-is-a-directory", &["runs", "show", "latest"], one_log_a_directory),
    case("show-record-without-argv", &["runs", "show", "latest"], one_no_argv)
        .not_required(TRACEBACK),
    case("show-argv-is-text", &["runs", "show", "latest"], one_argv_text)
    .not_required(SPLIT),
    case("show-two-alike-latest", &["runs", "show", "latest"], two_alike),
    // --- search ---
    case("search", &["runs", "search", "failed"], several),
    case("search-folds-case", &["runs", "search", "strasse"], search_folding),
    case("search-folds-more", &["runs", "search", "\u{130}STANBUL"], search_folding),
    case("search-ligature", &["runs", "search", "fin"], search_folding),
    case("search-final-sigma", &["runs", "search", "\u{3a3}\u{399}\u{3a3}\u{3a5}\u{3a6}\u{39f}\u{3a3}"], search_folding),
    case("search-one-record", &["runs", "search", "so", "--id", "20260106"], several),
    case("search-id-latest", &["runs", "search", "--id", "latest", "e"], several),
    case("search-id-ambiguous", &["runs", "search", "e", "--id", "2026010"], several),
    case("search-not-text", &["runs", "search", "not text"], several),
    case("search-the-replacement-character", &["runs", "search", "\u{fffd}"], several),
    case("search-empty", &["runs", "search", ""], several),
    case("search-nothing-found", &["runs", "search", "no such words"], several),
    case("search-a-long-line", &["runs", "search", "needle"], search_long),
    case("search-line-ends", &["runs", "search", "e"], search_line_ends),
    case("search-among-damaged", &["runs", "search", "good"], damaged)
    .not_required(SILENT_SKIP),
    case("search-log-is-a-directory", &["runs", "search", "x"], one_log_a_directory),
    case("search-none", &["runs", "search", "x"], none),
    // --- the picker ---
    case("picker-enter", &["runs"], picker_enter),
    case("picker-rerun", &["runs"], picker_rerun).then(&[&["runs", "list"]]),
    case("picker-cancel", &["runs"], picker_cancel),
    case("picker-nothing-matches", &["runs"], picker_no_match),
    case("picker-an-answer-never-offered", &["runs"], picker_unoffered).not_required(UNOFFERED),
    case("picker-latest-never-offered", &["runs"], picker_unoffered_latest)
        .not_required(UNOFFERED),
    case("picker-another-key", &["runs"], picker_other_key).not_required(UNOFFERED),
    case("picker-two-rows", &["runs"], picker_two_rows).not_required(UNOFFERED),
    case("picker-no-key-line", &["runs"], picker_no_key_line),
    case("picker-terminal-without-fzf", &["runs"], terminal_without_fzf),
    case("picker-list-at-a-terminal", &["runs", "list"], picker_cancel),
    // --- bench run ---
    case("bench-run", &["bench", "run", "sleep 0.01"], bench_new)
        .then(&[&["bench", "list"], &["bench", "compare", "latest"]])
        .not_required(H3),
    case("bench-run-legacy", &["bench", "run", "sleep 0.01"], bench_legacy)
        .then(&[&["bench", "list"], &["bench", "compare", "latest"]]),
    case(
        "bench-run-options",
        &["bench", "run", "--runs", "3", "--warmup", "0", "--label", "quick one", "job 'a b' | cat; echo $HOME"],
        bench_legacy,
    ),
    case(
        "bench-run-options-after",
        &["bench", "run", "sleep 0.01", "--warmup=2", "--runs=2"],
        bench_legacy,
    ),
    case("bench-run-dashes", &["bench", "run", "--", "--version"], bench_legacy),
    case("bench-run-empty-command", &["bench", "run", ""], bench_legacy),
    case("bench-run-fails", &["bench", "run", "sleep 0.01"], bench_fails)
        .then(&[&["bench", "list"]]),
    case(
        "bench-run-fails-leaving-an-export",
        &["bench", "run", "sleep 0.01"],
        bench_fails_with_an_export,
    ),
    case("bench-run-no-mise", &["bench", "run", "sleep 0.01"], bench_no_mise),
    case("bench-run-no-export", &["bench", "run", "sleep 0.01"], bench_no_export)
        .then(&[&["bench", "list"]])
        .not_required(NO_RESULT),
    case("bench-run-export-not-json", &["bench", "run", "sleep 0.01"], bench_export_not_json)
        .not_required(NO_RESULT),
    case("bench-run-export-empty", &["bench", "run", "sleep 0.01"], bench_export_empty)
        .not_required(NO_RESULT),
    case("bench-run-export-no-results", &["bench", "run", "sleep 0.01"], bench_export_no_results)
        .not_required(NO_RESULT),
    case(
        "bench-run-export-results-empty",
        &["bench", "run", "sleep 0.01"],
        bench_export_results_empty,
    )
    .not_required(NO_RESULT),
    case(
        "bench-run-export-results-text",
        &["bench", "run", "sleep 0.01"],
        bench_export_results_text,
    )
    .not_required("the Python keeps the first character of a text as the result and calls the measurement finished. Decided: an export without the expected result is a command-level failure"),
    case("bench-run-export-a-list", &["bench", "run", "sleep 0.01"], bench_export_a_list)
        .not_required(NO_RESULT),
    case("bench-run-export-not-finite", &["bench", "run", "sleep 0.01"], bench_export_not_finite)
        .then(&[&["bench", "list"]])
        .not_required(UNUSABLE),
    case("bench-run-export-not-utf8", &["bench", "run", "sleep 0.01"], bench_export_not_utf8)
        .not_required(NO_RESULT),
    case("bench-run-one-run", &["bench", "run", "--runs", "1", "sleep 0.01"], bench_legacy),
    case("bench-run-warmup-negative", &["bench", "run", "--warmup", "-1", "sleep 0.01"], bench_legacy),
    case("bench-run-warmup=negative", &["bench", "run", "--warmup=-1", "sleep 0.01"], bench_legacy),
    case(
        "bench-run-runs-beyond-any-count",
        &["bench", "run", "--runs", "99999999999999999999999999", "sleep 0.01"],
        bench_legacy,
    )
    .not_required("the Python hands any whole number on to hyperfine and records it. Decided: numeric bounds and overflow are checked before a record is made"),
    case("bench-run-runs-with-underscores", &["bench", "run", "--runs", "1_0", "sleep 0.01"], bench_legacy),
    case("bench-run-the-store-cannot-be-written", &["bench", "run", "sleep 0.01"], bench_store_closed)
        .on(On::Unix),
    case("bench-interrupt", &["bench", "run", "sleep 0.01"], bench_slow)
        .on(On::Linux)
        .act(Act::Interrupt(Until::Called("mise")))
        .then(&[&["bench", "list"]])
        .not_required("the Python leaves the record saying `running` with no exit status. Decided: interruption and finalisation are established for `bench run` as for `runs start`"),
    // --- bench list and compare ---
    case("bench-list-none", &["bench", "list"], none),
    case("bench-list", &["bench", "list"], benches).not_required(H3),
    case("bench-list-json", &["bench", "list", "--json"], benches),
    case("bench-list-record-without-command", &["bench", "list"], bench_no_command)
        .not_required(ONE_SPOILS_ALL),
    case("bench-list-mean-is-text", &["bench", "list"], bench_mean_text).not_required(UNUSABLE),
    case("bench-list-result-is-text", &["bench", "list"], bench_result_text)
        .not_required(TRACEBACK),
    case("compare", &["bench", "compare", "20260101", "20260102"], compare_alike),
    case("compare-with-latest", &["bench", "compare", "20260101"], compare_alike),
    case("compare-with-itself", &["bench", "compare", "latest", "latest"], compare_alike),
    case("compare-slower", &["bench", "compare", "20260102", "20260101"], compare_alike),
    case("compare-hyperfine-2", &["bench", "compare", "20260101", "20260102"], compare_new)
        .not_required(H3),
    case("compare-one-of-each-hyperfine", &["bench", "compare", "20260101", "20260102"], compare_mixed)
        .not_required(H3),
    case("compare-another-host", &["bench", "compare", "20260101"], compare_host),
    case("compare-another-platform", &["bench", "compare", "20260101"], compare_platform)
        .not_required("the Python compares the platform strings whole, so the same host seen through two interpreters (their libc suffixes) is refused as a mismatch. Decided (H2): only the recognised legacy Python libc suffix is set aside, only where a legacy record is compared with a native one, and the comparison says so"),
    case("compare-another-directory", &["bench", "compare", "20260101"], compare_cwd),
    case("compare-another-command", &["bench", "compare", "20260101"], compare_command),
    case("compare-everything-differs", &["bench", "compare", "20260101"], compare_everything),
    case(
        "compare-allowing-a-mismatch",
        &["bench", "compare", "--allow-mismatch", "20260101", "20260102"],
        compare_everything,
    ),
    case("compare-one-has-no-result", &["bench", "compare", "20260101"], compare_no_result),
    case("compare-zero-baseline", &["bench", "compare", "20260101"], compare_zero),
    case("compare-negative-baseline", &["bench", "compare", "20260101"], compare_negative)
        .not_required(UNUSABLE),
    case("compare-mean-is-null", &["bench", "compare", "20260101"], compare_null)
        .not_required(UNUSABLE),
    case("compare-not-finite", &["bench", "compare", "20260101"], compare_not_finite)
        .not_required(UNUSABLE),
    case("compare-mean-is-text", &["bench", "compare", "20260101"], compare_text)
        .not_required(UNUSABLE),
    case("compare-whole-numbers", &["bench", "compare", "20260101"], compare_whole_number),
    case("compare-result-is-text", &["bench", "compare", "20260101"], compare_result_text)
        .not_required(UNUSABLE),
    case("compare-no-stddev", &["bench", "compare", "20260101"], compare_no_stddev)
    .not_required(NO_STDDEV),
    case("compare-record-without-host", &["bench", "compare", "20260101"], compare_no_host)
    .not_required(MEMBER),
    case("compare-record-without-revision", &["bench", "compare", "20260101"], compare_no_revision)
    .not_required(MEMBER),
    case("compare-ambiguous", &["bench", "compare", "2026"], compare_alike),
    case("compare-no-such", &["bench", "compare", "2027"], compare_alike),
    case("compare-none", &["bench", "compare", "latest"], none),
    // --- what `ws resume` reads of them ---
    case("resume-reads-the-runs", &["resume", "--json"], resume_reads),
];

fn bench_store_closed(world: &World) {
    bench_legacy(world);
    std::fs::create_dir_all(world.root.join("state/bench")).unwrap();
    mode(&world.root.join("state/bench"), 0o500);
}

// --- starting things, each with its own deadline ------------------------------------------

/// A started program whose output is being read, and which is ended at its deadline.
struct Held {
    child: Child,
    out: Option<Reading>,
    err: Option<Reading>,
}

/// One stream of a started program, read to its end by a thread; what has come so far can
/// be looked at.
struct Reading {
    so_far: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    thread: std::thread::JoinHandle<()>,
}

impl Reading {
    fn of(mut from: impl Read + Send + 'static) -> Reading {
        let so_far = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let into = so_far.clone();
        let thread = std::thread::spawn(move || {
            let mut chunk = [0u8; 65536];
            loop {
                match from.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => into.lock().unwrap().extend_from_slice(&chunk[..n]),
                }
            }
        });
        Reading { so_far, thread }
    }

    fn len(&self) -> usize {
        self.so_far.lock().unwrap().len()
    }

    /// What it read, once the stream has ended; or, if something still holds the stream
    /// open after `COLLECTING`, a failure that names it. The reader is then left to end
    /// with the stream: nothing waits for it.
    fn all(self, what: &str, within: Duration) -> Vec<u8> {
        let until = Instant::now() + within;
        while !self.thread.is_finished() {
            assert!(
                Instant::now() < until,
                "{what}: the program has ended and something still holds its output open \
                 after {within:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        self.thread.join().unwrap();
        std::mem::take(&mut *self.so_far.lock().unwrap())
    }
}

impl Held {
    fn start(mut command: Command, typed: Option<Vec<u8>>, keep_stdout: bool) -> Held {
        command
            .stdin(if typed.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().expect("the program starts");
        if let Some(typed) = typed {
            use std::io::Write;
            let _ = child.stdin.take().unwrap().write_all(&typed);
        }
        let out = if keep_stdout {
            None
        } else {
            Some(Reading::of(child.stdout.take().unwrap()))
        };
        let err = Some(Reading::of(child.stderr.take().unwrap()));
        Held { child, out, err }
    }

    /// How much of its stdout has been read so far.
    fn printed(&self) -> usize {
        self.out.as_ref().map_or(0, Reading::len)
    }

    /// Wait for the end, or end it at the deadline and fail.
    fn finish(self, what: &str) -> Output {
        self.finish_within(what, COLLECTING)
    }

    fn finish_within(mut self, what: &str, collecting: Duration) -> Output {
        let until = Instant::now() + DEADLINE;
        let status = loop {
            match self
                .child
                .try_wait()
                .expect("the program can be waited for")
            {
                Some(status) => break status,
                None if Instant::now() >= until => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    panic!("{what}: not ended after {DEADLINE:?}; the test ended it");
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        Output {
            status,
            stdout: self
                .out
                .take()
                .map_or(Vec::new(), |read| read.all(what, collecting)),
            stderr: self
                .err
                .take()
                .map_or(Vec::new(), |read| read.all(what, collecting)),
        }
    }
}

/// However a test leaves (an assertion, a deadline): the program it started is not left
/// running. It is the test's own child, held and not yet waited for.
impl Drop for Held {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// However a case leaves: its workloads are told to end (each also ends by itself), and
/// the directories it closed are opened again so its world can be removed.
struct Leaving<'a>(&'a World);

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        if self.0.root.join("work").is_dir() {
            self.0.write("work/stop", "");
        }
        private_again(&self.0.root.join("state"));
        restore_modes();
    }
}

fn wait_for(what: &str, held: &mut Held, mut there: impl FnMut(&Held) -> bool) {
    let until = Instant::now() + DEADLINE;
    while !there(held) {
        if Instant::now() >= until || held.child.try_wait().ok().flatten().is_some() {
            let _ = held.child.kill();
            let _ = held.child.wait();
            panic!("{what}: what the test waited for never came (or ws ended first)");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // (What was waited for is there; a moment more, so `ws` is back at its read.)
    std::thread::sleep(Duration::from_millis(100));
}

/// A signal to a process group the test made (its leader is the child it holds, not yet
/// waited for, so the number cannot have passed to anything else), or to that one process.
fn signal(python: &Path, name: &str, pid: u32, group: bool) {
    if cfg!(not(unix)) {
        unreachable!("signals are for the Linux cases");
    }
    let code = "import os, signal, sys\n\
                pid, name, group = int(sys.argv[1]), sys.argv[2], sys.argv[3] == 'group'\n\
                (os.killpg if group else os.kill)(pid, getattr(signal, name))\n";
    let sent = Command::new(python)
        .args(["-I", "-c", code, &pid.to_string(), name])
        .arg(if group { "group" } else { "process" })
        .status()
        .expect("the signal can be sent");
    assert!(sent.success(), "{name} was not sent");
}

/// The processes a workload said it is (`work/pids/<role>`), and whether each is still
/// there: the same pid **and** the same start time, and not merely waiting to be reaped.
fn roles(world: &World) -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(world.root.join("work/pids")) else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let said = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let mut words = said.split_whitespace();
        let (Some(pid), Some(start)) = (words.next(), words.next()) else {
            continue;
        };
        let alive = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| {
                let rest = stat.rsplit_once(')')?.1.to_string();
                let fields: Vec<&str> = rest.split_whitespace().collect();
                Some(fields.first()? != &"Z" && fields.get(19)? == &start)
            })
            .unwrap_or(false);
        found.insert(name, alive);
    }
    found
}

/// Let every workload go, and see that each has gone.
fn release(case: &Case, world: &World) {
    world.write("work/stop", "");
    let until = Instant::now() + Duration::from_secs(20);
    while roles(world).values().any(|alive| *alive) {
        assert!(
            Instant::now() < until,
            "{}: a workload did not end when released: {:?} (each ends by itself within 30 s)",
            case.name,
            roles(world)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

// --- what is shown, and the little that is hidden -----------------------------------------

fn replace(hay: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return hay.to_vec();
    }
    let mut out = Vec::with_capacity(hay.len());
    let mut at = 0;
    while at < hay.len() {
        if hay[at..].starts_with(needle) {
            out.extend_from_slice(with);
            at += needle.len();
        } else {
            out.push(hay[at]);
            at += 1;
        }
    }
    out
}

/// Whether `name` has the shape of a record id the Python makes
/// (`YYYYMMDD-HHMMSS-ffffff-<12 hex>`).
fn an_id(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 35
        && bytes.iter().enumerate().all(|(at, b)| match at {
            8 | 15 | 22 => *b == b'-',
            0..=21 => b.is_ascii_digit(),
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(b),
        })
}

/// A time as the Python writes one, to the second in UTC, within a day of now.
fn a_time_of_this_run(value: &str) -> bool {
    let shaped = value.len() == 25
        && value.ends_with("+00:00")
        && value.as_bytes()[10] == b'T'
        && value
            .bytes()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19 | 22) || b.is_ascii_digit());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    shaped && seconds_of(value).is_some_and(|then| (now - then).abs() < 86_400)
}

fn seconds_of(stamp: &str) -> Option<i64> {
    let n = |from: usize, to: usize| stamp.get(from..to)?.parse::<i64>().ok();
    let (y, m, d, h, min, sec) = (
        n(0, 4)?,
        n(5, 7)?,
        n(8, 10)?,
        n(11, 13)?,
        n(14, 16)?,
        n(17, 19)?,
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400 + h * 3600 + min * 60 + sec)
}

/// What differs between two correct runs, and nothing else.
struct Hidden<'a> {
    world: &'a World,
    /// The ids of records made during this case, oldest first.
    ids: Vec<String>,
    /// The pids `ws` itself had, each time it was started.
    supervisors: Vec<u32>,
    /// The ids of the records a fixture made: never hidden.
    known: BTreeSet<String>,
}

/// `YYYYMMDD-HHMMSS` at the start of an id, as seconds since 1970.
fn id_seconds(id: &str) -> Option<i64> {
    seconds_of(&format!(
        "{}-{}-{}T{}:{}:{}",
        id.get(0..4)?,
        id.get(4..6)?,
        id.get(6..8)?,
        id.get(9..11)?,
        id.get(11..13)?,
        id.get(13..15)?
    ))
}

impl Hidden<'_> {
    /// An id of this run's that names no record directory (the Python made the name and
    /// could not make the directory): only one with the shape of an id, of a time within a
    /// day of now, that no fixture made.
    fn unmade(&self, bytes: &[u8]) -> Vec<u8> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()) as i64;
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            let candidate = bytes
                .get(at..at + 35)
                .and_then(|window| std::str::from_utf8(window).ok())
                .filter(|window| an_id(window) && !self.known.contains(*window))
                .filter(|_| at == 0 || !bytes[at - 1].is_ascii_alphanumeric())
                .filter(|window| {
                    id_seconds(window).is_some_and(|then| (now - then).abs() < 86_400)
                });
            match candidate {
                Some(_) => {
                    out.extend_from_slice(b"<an id of this run that names no record>");
                    at += 35;
                }
                None => {
                    out.push(bytes[at]);
                    at += 1;
                }
            }
        }
        out
    }

    /// A line of `ws runs list` for a record made in this case: its seconds.
    fn listed(&self, line: &str) -> Option<String> {
        let (id, rest) = line.split_once('\t')?;
        if !(id.starts_with("<id ") && id.ends_with('>'))
            || rest.len() < 20
            || !rest.is_char_boundary(20)
        {
            return None;
        }
        let seconds = rest.get(12..19)?;
        if rest.as_bytes()[19] != b's' || seconds.trim().parse::<f64>().is_err() {
            return None;
        }
        Some(format!("{id}\t{}  <n.n>{}", &rest[..12], &rest[19..]))
    }

    /// One member of a record, `"name": value`, as a line of indented JSON.
    fn member(&self, line: &str) -> Option<String> {
        let facts = facts()?;
        let indent = &line[..line.len() - line.trim_start().len()];
        let rest = line.trim_start().strip_prefix('"')?;
        let (name, value) = rest.split_once("\": ")?;
        let (value, comma) = match value.strip_suffix(',') {
            Some(value) => (value, ","),
            None => (value, ""),
        };
        let text = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
        let shown = match (name, text) {
            ("started" | "ended" | "opened", Some(time)) if a_time_of_this_run(time) => {
                "\"<now, UTC to the second>\"".to_string()
            }
            ("host", Some(host)) if host == facts.host.replace('\\', "\\\\") => {
                "\"<this host>\"".to_string()
            }
            ("platform", Some(platform)) if platform == facts.platform => {
                "\"<this platform, as the Python names it>\"".to_string()
            }
            ("platform", Some(platform)) if platform == facts.native_platform => {
                "\"<this platform, natively>\"".to_string()
            }
            ("duration", None)
                if (value.contains('.') || value.contains('e'))
                    && value
                        .parse::<f64>()
                        .is_ok_and(|d| (0.0..120.0).contains(&d)) =>
            {
                "<seconds, with a fraction>".to_string()
            }
            ("pid", None) => match value.parse::<u32>() {
                Ok(pid) if self.supervisors.contains(&pid) => "<the pid ws had>".to_string(),
                Ok(pid) if pid == std::process::id() => {
                    "<a pid that is alive: this test's>".to_string()
                }
                Ok(pid) if pid == facts.dead => "<a pid of no process>".to_string(),
                _ => return None,
            },
            _ => return None,
        };
        Some(format!("{indent}\"{name}\": {shown}{comma}"))
    }

    fn bytes(&self, bytes: &[u8]) -> Vec<u8> {
        let Some(facts) = facts() else {
            return bytes.to_vec();
        };
        let mut out = self.world.rooted(bytes);
        for (n, id) in self.ids.iter().enumerate() {
            out = replace(&out, id.as_bytes(), format!("<id {}>", n + 1).as_bytes());
        }
        out = self.unmade(&out);
        for pid in &self.supervisors {
            // The name of the temporary file a save goes through.
            out = replace(
                &out,
                format!(".ws-tmp-{pid}").as_bytes(),
                b".ws-tmp-<the pid ws had>",
            );
        }
        let python = facts.python.display().to_string();
        for spelling in [python.replace('\\', "\\\\"), python] {
            out = replace(&out, spelling.as_bytes(), b"<PYTHON>");
        }
        // The other pids of this test's, wherever they are written (a pid as text, a
        // fraction, a call to tasklist).
        for (pid, word) in [(std::process::id(), "<LIVE>"), (facts.dead, "<DEAD>")] {
            let pid = pid.to_string();
            for (before, after) in [
                ("\"", "\""),
                ("PID eq ", "\t"),
                ("\": ", ".9"),
                ("\",\"", "\""),
            ] {
                out = replace(
                    &out,
                    format!("{before}{pid}{after}").as_bytes(),
                    format!("{before}{word}{after}").as_bytes(),
                );
            }
        }
        // `bench list` prints the host between two spaces on each side.
        out = replace(
            &out,
            format!("  {}  ", facts.host).as_bytes(),
            b"  <this host>  ",
        );
        let Ok(text) = std::str::from_utf8(&out) else {
            return out;
        };
        let lines: Vec<String> = text
            .split('\n')
            .map(|line| {
                let (line, cr) = match line.strip_suffix('\r') {
                    Some(line) => (line, "\r"),
                    None => (line, ""),
                };
                let shown = self
                    .member(line)
                    .or_else(|| self.listed(line))
                    .unwrap_or_else(|| line.to_string());
                format!("{shown}{cr}")
            })
            .collect();
        lines.join("\n").into_bytes()
    }
}

fn hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Bytes, shown so that every one of them can be read back: as text where they are plain
/// text; otherwise line by line with `\r`, `\t`, `\\` and `\xNN` written out. More than
/// 4096 bytes are a count and a digest.
fn exact(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "(nothing)\n".to_string();
    }
    if bytes.len() > 4096 {
        return format!("({} bytes, SHA-256 {})\n", bytes.len(), hex(bytes));
    }
    let plain = std::str::from_utf8(bytes).is_ok_and(|text| {
        !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    });
    let mut out = String::new();
    if plain {
        out.push_str(std::str::from_utf8(bytes).unwrap());
    } else {
        out.push_str(
            "(bytes, with \\r \\t \\\\ and \\xNN written out; a line ends where one does)\n",
        );
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            let (body, end) = match line.strip_suffix(b"\n") {
                Some(body) => (body, "\n"),
                None => (line, ""),
            };
            let mut rest = body;
            while !rest.is_empty() {
                let (good, bad) = match std::str::from_utf8(rest) {
                    Ok(text) => (text, &rest[rest.len()..]),
                    Err(error) => (
                        std::str::from_utf8(&rest[..error.valid_up_to()]).unwrap(),
                        &rest[error.valid_up_to()..],
                    ),
                };
                for c in good.chars() {
                    match c {
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        '\\' => out.push_str("\\\\"),
                        c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                        c => out.push(c),
                    }
                }
                match bad.split_first() {
                    Some((byte, after)) => {
                        out.push_str(&format!("\\x{byte:02x}"));
                        rest = after;
                    }
                    None => rest = bad,
                }
            }
            out.push_str(end);
        }
    }
    if !out.ends_with('\n') {
        out.push_str("\n(no line break at its end)\n");
    }
    out
}

/// What is the interpreter's own and changes between its versions: a traceback's lines
/// (its first line and the exception are kept; of a `TypeError`, an `AttributeError` and
/// an `OverflowError` only the kind, their wording being the interpreter's), and the
/// line it prints when it cannot flush its stdout at exit.
fn settle_interpreter(err: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(err);
    if let Some(at) = text.find("Exception ignored ") {
        let line = text[at..].lines().next().unwrap_or("");
        if line.ends_with("flushing sys.stdout:") {
            return format!(
                "{}Exception ignored (the interpreter's own wording) flushing sys.stdout:{}",
                &text[..at],
                &text[at + line.len()..]
            )
            .into_bytes();
        }
    }
    let Some(at) = text.find("Traceback (most recent call last):") else {
        return err.to_vec();
    };
    let last = text.trim_end().lines().last().unwrap_or("");
    let last = match last.split_once(':') {
        Some((kind @ ("TypeError" | "AttributeError" | "OverflowError"), _)) => {
            format!("{kind}: (the interpreter's own wording)")
        }
        _ => last.to_string(),
    };
    format!(
        "{}Traceback (most recent call last):\n  (the interpreter's own lines)\n{last}\n",
        &text[..at]
    )
    .into_bytes()
}

fn umask() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("Umask:"))?;
    u32::from_str_radix(line.split_whitespace().nth(1)?, 8).ok()
}

fn mode_words(mode: u32, directory: bool) -> String {
    if cfg!(not(unix)) {
        return String::new();
    }
    let open = if directory { 0o777 } else { 0o666 };
    match umask() {
        Some(mask) if mode == open & !mask && mode != 0o700 && mode != 0o600 => {
            format!(" (mode: {open:o} less the umask)")
        }
        _ => format!(" (mode {mode:o})"),
    }
}

type State = BTreeMap<String, (Content, u32)>;

fn state_of(world: &World) -> State {
    let nothing = Output {
        status: Default::default(),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let mut state = world.seen_of(&nothing).state;
    // The test's own: its workload and what that wrote about itself, and its switches.
    state.retain(|path, _| !path.starts_with("work/") && path.contains('/'));
    state
}

fn calls_of(world: &World) -> BTreeMap<String, Vec<u8>> {
    let mut calls = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(world.root.join("fake")) else {
        return calls;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        for (suffix, title) in [
            (".calls", ""),
            (
                ".asked",
                " (asked of the operating system by the Python; intercepted: the answers are the test's, not the system's)",
            ),
            (".offered", " (rows offered)"),
            (".preview", " (preview of the pick)"),
        ] {
            if let Some(tool) = name.strip_suffix(suffix) {
                let bytes = std::fs::read(entry.path()).unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                calls.insert(format!("{tool}{title}"), text.into_bytes());
            }
        }
    }
    calls
}

struct Transcript<'a> {
    /// The stand-ins' calls as they were when the command being reported had made its
    /// own (a held command: before the commands run while it was held made theirs).
    calls_then: Option<BTreeMap<String, Vec<u8>>>,
    out: String,
    world: &'a World,
    state: State,
    calls: BTreeMap<String, Vec<u8>>,
    supervisors: Vec<u32>,
    known: BTreeSet<String>,
}

impl Transcript<'_> {
    fn hidden(&self) -> Hidden<'_> {
        let mut ids = Vec::new();
        for kind in ["runs", "bench"] {
            if let Ok(entries) = std::fs::read_dir(self.world.root.join("state").join(kind)) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if an_id(&name) && !self.known.contains(&name) {
                        ids.push(name);
                    }
                }
            }
        }
        ids.sort();
        Hidden {
            world: self.world,
            ids,
            supervisors: self.supervisors.clone(),
            known: self.known.clone(),
        }
    }

    fn part(&mut self, title: &str, body: &str) {
        self.out.push_str(&format!("--- {title}\n{body}"));
    }

    /// What one command did: its status, its two streams, the stand-ins it started and
    /// what it changed on disk, each against what was there before it.
    fn ran(&mut self, output: &Output) {
        let calls_then = self.calls_then.take();
        let hidden = self.hidden();
        let code = match output.status.code() {
            Some(code) => format!("exit: {code}\n"),
            None => format!("ended by a signal: {}\n", signal_of(&output.status)),
        };
        let out = exact(&hidden.bytes(&output.stdout));
        let err = exact(&hidden.bytes(&settle_interpreter(&output.stderr)));
        let now = calls_of(self.world);
        let calls = calls_then.unwrap_or_else(|| now.clone());
        let state = state_of(self.world);
        let mut parts = Vec::new();
        if !output.stdout.is_empty() {
            parts.push(("stdout".to_string(), out));
        }
        if !output.stderr.is_empty() {
            parts.push(("stderr".to_string(), err));
        }
        for (name, all) in &calls {
            let before = self.calls.get(name).map_or(0, Vec::len);
            if all.len() > before {
                parts.push((
                    format!("started: {name}"),
                    exact(&hidden.bytes(&all[before..])),
                ));
            }
        }
        for (path, (content, mode)) in &state {
            let title = match self.state.get(path) {
                None => "written",
                Some(old) if old != &(content.clone(), *mode) => "changed",
                Some(_) => continue,
            };
            let directory = matches!(content, Content::Directory);
            let body = match content {
                Content::Directory => String::new(),
                Content::Link(target) => format!("(a link to {target})\n"),
                Content::File(bytes) => exact(&hidden.bytes(bytes)),
            };
            let path = String::from_utf8_lossy(&hidden.bytes(path.as_bytes())).into_owned();
            parts.push((
                format!("{title}: {path}{}", mode_words(*mode, directory)),
                body,
            ));
        }
        for path in self.state.keys().filter(|path| !state.contains_key(*path)) {
            let path = String::from_utf8_lossy(&hidden.bytes(path.as_bytes())).into_owned();
            parts.push((format!("removed: {path}"), String::new()));
        }
        drop(hidden);
        self.out.push_str(&code);
        for (title, body) in parts {
            self.part(&title, &body);
        }
        self.calls = now;
        self.state = state;
    }
}

#[cfg(unix)]
fn signal_of(status: &std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    status.signal().map_or("?".to_string(), |n| n.to_string())
}

#[cfg(not(unix))]
fn signal_of(_: &std::process::ExitStatus) -> String {
    "?".to_string()
}

fn words(args: &[&str], world: &World) -> Vec<String> {
    args.iter().map(|arg| filled(arg, world)).collect()
}

fn shown_words(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|arg| format!("{arg:?}")).collect();
    format!("ws {}", args.join(" "))
}

/// The Python with a limit on the size of the files it writes, then its own entry point.
const WITH_A_FILE_LIMIT: &str = "import resource, sys\n\
resource.setrlimit(resource.RLIMIT_FSIZE, (int(sys.argv[2]), int(sys.argv[2])))\n\
sys.path.insert(0, sys.argv[1]); sys.argv[0] = sys.argv[1] + '/ws.py'\n\
from wslib import cli\n\
sys.exit(cli.main(sys.argv[3:]))\n";

/// The Python with `os.kill` watched, then its own entry point. For the pids a case lists
/// (`liveness`: a pid and an answer a line) the question never reaches the operating
/// system: what was asked is written down and the listed answer given. Any other pid is
/// one of this test's own processes and is asked for real. (A number no pid can be is
/// refused by the interpreter while it converts the argument, before any call.)
const WITH_LIVENESS_WATCHED: &str = r#"import errno, os, sys
answers = dict(line.split() for line in open(sys.argv[2]))
real = os.kill
def kill(pid, sig):
    answer = answers.get(str(pid))
    if answer is None:
        return real(pid, sig)
    with open(sys.argv[3], 'a') as said:
        said.write('os.kill(%r, %r): answered %s\n' % (pid, int(sig), answer))
    if answer == 'no-such-process':
        raise ProcessLookupError(errno.ESRCH, os.strerror(errno.ESRCH))
    if answer == 'not-permitted':
        raise PermissionError(errno.EPERM, os.strerror(errno.EPERM))
os.kill = kill
sys.path.insert(0, sys.argv[1]); sys.argv[0] = sys.argv[1] + '/ws.py'
from wslib import cli
sys.exit(cli.main(sys.argv[4:]))
"#;

/// Which program a case is run with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Python,
    /// The ws binary, with no Python but the trap; `resume` (the Python's still) goes
    /// through the binary to this world's Python, which reads what the binary wrote.
    Rust,
}

fn command(world: &World, args: &[&str], limit: Option<u64>, side: Side) -> Command {
    if side == Side::Rust {
        return rust_command(world, args, limit);
    }
    let facts = facts().expect("a Python");
    let words = words(args, world);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let command = world.python_command(&facts.python, "zsh", &words);
    let watched = cfg!(unix) && world.root.join("liveness").exists();
    let wrappers = [watched, limit.is_some(), world.at_a_terminal()];
    assert!(
        wrappers.iter().filter(|on| **on).count() <= 1,
        "a case is started through one wrapper at most (intercepted liveness, a file-size \
         limit, a terminal): with two, one would be lost unsaid"
    );
    if limit.is_none() && !watched {
        return command;
    }
    // The same environment and directory, the interpreter started through the lines above.
    let mut limited = Command::new(&facts.python);
    if let Some(limit) = limit {
        limited
            .args(["-c", WITH_A_FILE_LIMIT])
            .arg(world.ws_py().parent().unwrap())
            .arg(limit.to_string());
    } else {
        limited
            .args(["-c", WITH_LIVENESS_WATCHED])
            .arg(world.ws_py().parent().unwrap())
            .arg(world.root.join("liveness"))
            .arg(world.root.join("fake").join("os.kill.asked"));
    }
    limited.args(&words);
    if let Some(dir) = command.get_current_dir() {
        limited.current_dir(dir);
    }
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => limited.env(name, value),
            None => limited.env_remove(name),
        };
    }
    limited
}

fn rust_command(world: &World, args: &[&str], limit: Option<u64>) -> Command {
    let facts = facts().expect("a Python");
    let words = words(args, world);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    #[allow(unused_mut)]
    let mut command = if args.first() == Some(&"resume") {
        world.binary_command(&facts.python, "zsh", &words)
    } else {
        world.command("zsh", &words)
    };
    if let Some(limit) = limit {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // As the Python ran under it: a limit on the size of a file, and SIGXFSZ
            // ignored (the Python ignores it from its start), so a write past the limit
            // fails instead of ending the program.
            // SAFETY: two async-signal-safe calls between fork and exec.
            unsafe {
                command.pre_exec(move || {
                    let bound = libc::rlimit {
                        rlim_cur: limit as libc::rlim_t,
                        rlim_max: limit as libc::rlim_t,
                    };
                    if libc::setrlimit(libc::RLIMIT_FSIZE, &bound) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                    Ok(())
                });
            }
        }
        #[cfg(not(unix))]
        let _ = limit;
    }
    command
}

fn typed(world: &World) -> Option<Vec<u8>> {
    std::fs::read(world.root.join("stdin")).ok()
}

/// Two things about where the worlds are made would change what the Python does for
/// reasons that are not its own, and each is refused by name: a query of `runs list` that
/// occurs in the temporary directory's path, and a path a shell would misread, which the
/// Python quotes wherever it shows a command line.
fn refuse_a_misleading_place(case: &Case, world: &World) {
    // `runs list <query>` looks for the query in the whole record, its directory
    // included: a query that occurs in the temporary directory's own path would match
    // every record.
    if case.args.starts_with(&["runs", "list"]) {
        let lower = world.root.display().to_string().to_lowercase();
        for word in case.args.iter().skip(2).filter(|word| !word.is_empty()) {
            assert!(
                word.starts_with("--") || !lower.contains(&word.to_lowercase()),
                "{}: its query {word:?} occurs in the temporary directory's own path ({}): \
                 every record would match. Run with another TMPDIR.",
                case.name,
                world.root.display()
            );
        }
    }
    let root = world.root.display().to_string();
    let plain = if cfg!(windows) {
        !root.contains([' ', '\t', '"'])
    } else {
        root.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c))
    };
    assert!(
        plain,
        "{root}: the temporary directory's path would be quoted wherever the Python prints a \
         command line. Run with a TMPDIR whose path needs no quoting."
    );
}

/// The lines at the head of a record that are the test's own words about the case: what
/// was run, how, and whether it is a requirement. Everything below them is what was
/// observed of the Python.
fn header(case: &Case) -> String {
    let mut out = format!("# {}\n", shown_words(case.args));
    out.push_str(match case.act {
        Act::Run => "",
        Act::FileLimit(_) => "# with a limit on the size of any file ws writes (RLIMIT_FSIZE)\n",
        Act::Interrupt(_) => {
            "# interrupted: SIGINT to the process group of ws, as Ctrl-C at a terminal\n"
        }
        Act::Terminate(_) => "# SIGTERM to ws alone\n",
        Act::Kill(_) => "# ws killed outright (SIGKILL), alone\n",
        Act::Hold(_) => {
            "# held: the workload is released only after the commands under `while it ran`\n"
        }
        Act::ReaderLeaves => {
            "# the reader of ws's stdout goes away after the workload's first line\n"
        }
    });
    if !case.not_required.is_empty() {
        out.push_str(&format!(
            "# not a requirement on the Rust: {}\n",
            case.not_required
        ));
    }
    out
}

/// What can and cannot be established on this machine, said before anything is compared:
/// the permission cases need a user a closed directory stops (not root), and one file's
/// mode is recorded as the rule that made it, which is told from a private mode only
/// under an ordinary umask (022 or 002).
fn refuse_an_unsupported_machine(cases: &[&Case]) {
    if cfg!(not(target_os = "linux")) {
        return;
    }
    let status = std::fs::read_to_string("/proc/self/status")
        .expect("/proc/self/status: what this process is cannot be established");
    let field = |name: &str, at: usize| {
        status
            .lines()
            .find(|line| line.starts_with(name))
            .and_then(|line| line.split_whitespace().nth(at).map(str::to_string))
            .unwrap_or_else(|| panic!("/proc/self/status has no {name}"))
    };
    // The effective user: the one a closed directory is checked against.
    assert!(
        field("Uid:", 2) != "0",
        "these records cannot be compared as root: a directory closed to writing stops \
         nothing, so the cases of a store that cannot be written would not be the cases \
         recorded. Run as an ordinary user."
    );
    let mask = field("Umask:", 1);
    assert!(
        mask == "0022" || mask == "0002",
        "these records are compared under a umask of 022 or 002 (this is {mask}): under \
         another, the mode of the one file the Python does not make private could not be \
         told from a private one."
    );
    if let Some(case) = cases
        .iter()
        .find(|case| matches!(case.act, Act::Interrupt(_)))
    {
        assert!(
            !interrupts_are_ignored(),
            "{} and the other interrupt cases: this process ignores SIGINT (it was started as a \
             background job of a shell without job control), and so would the Python it \
             starts: an interrupt cannot be observed here. Run the tests in the foreground.",
            case.name
        );
    }
}

/// The number of the test's ended process is asked about for real (`<DEAD>`: the answer
/// "no such process" is what is recorded). On Linux a reaped process's number can be given
/// to another: if it has been, nothing is run, so the question never reaches a process
/// that is not the test's. (On Windows the test keeps the ended process's handle, and the
/// number is not given on.)
///
/// The same holds for the `ws` processes a case started and has reaped: a record `ws` left
/// `running` (it was ended by a signal, or its last save failed) names its pid, and the
/// commands run after it ask about that pid. Before each of them, every such number is
/// checked to be unused. It is a check made just before, not a reservation: between it
/// and the question another process could be given the number, and the question (signal
/// 0, which delivers nothing) would then reach it; the record would then say `running`,
/// and the case would fail, not pass.
fn refuse_a_reused_number(facts: &Facts) {
    refuse_reused(&[facts.dead], "this test's ended process");
}

fn refuse_reused(pids: &[u32], whose: &str) {
    if cfg!(target_os = "linux") {
        assert!(
            Path::new("/proc/self/stat").exists(),
            "/proc is not there: whether a number is in use cannot be established"
        );
        for pid in pids {
            assert!(
                !Path::new(&format!("/proc/{pid}")).exists(),
                "the number of {whose} ({pid}) now belongs to another process: the commands \
                 that would ask about it are not run. Run the tests again."
            );
        }
    }
}

fn observe(case: &Case) -> String {
    observe_as(case, Side::Python)
}

fn observe_as(case: &Case, side: Side) -> String {
    let facts = facts().expect("a Python");
    refuse_a_reused_number(facts);
    let world = World::build(
        case.name,
        if side == Side::Python {
            "python"
        } else {
            "rust"
        },
        &case.setup,
    );
    assert!(
        world.root.join("only-world-path").exists(),
        "{}: the machine's PATH must be kept out",
        case.name
    );
    let _leaving = Leaving(&world);
    if side == Side::Rust {
        numbered_picks(&world);
    }
    refuse_a_misleading_place(case, &world);
    let mut known = BTreeSet::new();
    for kind in ["runs", "bench"] {
        if let Ok(entries) = std::fs::read_dir(world.root.join("state").join(kind)) {
            known.extend(
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned()),
            );
        }
    }
    let mut transcript = Transcript {
        calls_then: None,
        out: String::new(),
        world: &world,
        state: state_of(&world),
        calls: calls_of(&world),
        supervisors: Vec::new(),
        known,
    };
    transcript.out.push_str(&header(case));

    let limit = match case.act {
        Act::FileLimit(limit) => Some(limit),
        _ => None,
    };
    let mut held = Held::start(
        command(&world, case.args, limit, side),
        typed(&world),
        case.act == Act::ReaderLeaves,
    );
    transcript.supervisors.push(held.child.id());
    let log_of = |world: &World| -> u64 {
        std::fs::read_dir(world.root.join("state/runs"))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| std::fs::metadata(entry.path().join("output.log")).ok())
            .map(|meta| meta.len())
            .max()
            .unwrap_or(0)
    };
    let until = |until: Until, held: &mut Held| {
        wait_for(case.name, held, |held| match until {
            Until::Ready => world.root.join("work/ready").exists(),
            Until::Logged(bytes) => {
                // "ws runs: " and the id and a line break: 45 bytes before the workload's.
                world.root.join("work/ready").exists()
                    && log_of(&world) >= bytes
                    && held.printed() >= 45 + bytes as usize
            }
            Until::Called(tool) => world.root.join(format!("fake/{tool}.calls")).exists(),
        })
    };
    let mut during = String::new();
    let mut signalled = None;
    match case.act {
        Act::Run | Act::FileLimit(_) => {}
        Act::Interrupt(when) => {
            until(when, &mut held);
            signal(&facts.python, "SIGINT", held.child.id(), true);
            signalled = Some(Instant::now());
        }
        Act::Terminate(when) => {
            until(when, &mut held);
            signal(&facts.python, "SIGTERM", held.child.id(), false);
        }
        Act::Kill(when) => {
            until(when, &mut held);
            held.child
                .kill()
                .expect("the test's own child can be killed");
        }
        Act::Hold(when) => {
            until(when, &mut held);
            transcript.calls_then = Some(calls_of(&world));
            let mut while_held = Transcript {
                calls_then: None,
                out: String::new(),
                world: &world,
                state: state_of(&world),
                calls: calls_of(&world),
                supervisors: transcript.supervisors.clone(),
                known: transcript.known.clone(),
            };
            for args in case.during {
                while_held
                    .out
                    .push_str(&format!("--- while it ran: {}\n", shown_words(args)));
                let one = Held::start(command(&world, args, None, side), typed(&world), false);
                let output = one.finish(case.name);
                while_held.ran(&output);
            }
            during = while_held.out;
            world.write("work/stop", "");
        }
        Act::ReaderLeaves => {
            // Read up to the workload's first line, then let go of the pipe and let the
            // workload write its second.
            let mut reader = held.child.stdout.take().unwrap();
            let mut seen = Vec::new();
            let mut byte = [0u8; 1];
            while !seen.ends_with(b"first\n") {
                match reader.read(&mut byte) {
                    Ok(1) => seen.push(byte[0]),
                    _ => break,
                }
            }
            until(Until::Ready, &mut held);
            drop(reader);
            world.write("work/stop", "");
            let hidden = transcript.hidden();
            let read = exact(&hidden.bytes(&seen));
            drop(hidden);
            transcript.part("what the reader had read when it went away", &read);
        }
    }
    let output = held.finish(case.name);
    let took = signalled.map(|at| at.elapsed());
    let left = roles(&world);
    release(case, &world);
    // A record directory a case closed is opened again, so the world can be removed.
    private_again(&world.root.join("state"));
    transcript.ran(&output);
    if let Some(took) = took {
        // Not a measurement: which of the two things the Python does was seen.
        let said = match took.as_millis() {
            0..2500 => "at once (well inside its five seconds of grace)\n".to_string(),
            4500..9000 => "after its five seconds of grace\n".to_string(),
            other => format!("after {other} ms\n"),
        };
        transcript.part("ws returned, after the interrupt", &said);
    }
    if !left.is_empty() {
        let lines: Vec<String> = left
            .iter()
            .map(|(role, alive)| {
                format!(
                    "{role}: {}\n",
                    if *alive { "still running" } else { "gone" }
                )
            })
            .collect();
        transcript.part("the workload's processes when ws returned", &lines.concat());
    }
    transcript.out.push_str(&during);
    for args in case.then {
        transcript
            .out
            .push_str(&format!("--- then: {}\n", shown_words(args)));
        refuse_reused(
            &transcript.supervisors,
            "a ws this case started and has ended",
        );
        let one = Held::start(command(&world, args, None, side), typed(&world), false);
        transcript.supervisors.push(one.child.id());
        let output = one.finish(case.name);
        transcript.ran(&output);
    }
    std::mem::take(&mut transcript.out)
}

/// Directories a case took write permission from, given it back (the transcript has the
/// modes as `ws` left them: this runs after the state was read).
fn private_again(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Ok(meta) = dir.symlink_metadata() else {
            return;
        };
        if !meta.is_dir() {
            return;
        }
        if meta.permissions().mode() & 0o200 == 0 {
            WRITABLE_AGAIN.with(|again| again.borrow_mut().push(dir.to_path_buf()));
        }
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            private_again(&entry.path());
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

thread_local! {
    /// Directories to make writable again once a case's state has been read.
    static WRITABLE_AGAIN: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn restore_modes() {
    #[cfg(unix)]
    WRITABLE_AGAIN.with(|again| {
        use std::os::unix::fs::PermissionsExt;
        for dir in again.borrow_mut().drain(..) {
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    });
}

/// Whether this process ignores interrupts (a shell without job control starts its
/// background jobs so). A Python started from it would never see one: it leaves an
/// ignored SIGINT ignored, which is not how it runs at a terminal.
fn interrupts_are_ignored() -> bool {
    let status = std::fs::read_to_string("/proc/self/status")
        .expect("/proc/self/status: whether SIGINT is ignored cannot be established");
    let line = status
        .lines()
        .find(|line| line.starts_with("SigIgn:"))
        .expect("/proc/self/status has no SigIgn");
    let mask = u64::from_str_radix(line.split_whitespace().nth(1).unwrap_or(""), 16)
        .expect("SigIgn is a hexadecimal mask");
    mask & 0b10 != 0
}

fn here(case: &Case) -> bool {
    match case.on {
        On::Both => true,
        On::Unix => cfg!(unix),
        On::Linux => cfg!(target_os = "linux"),
        On::Windows => cfg!(windows),
    }
}

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/records_reference")
}

fn record_of(case: &Case) -> PathBuf {
    let suffix = if cfg!(windows) {
        "windows.snap"
    } else {
        "snap"
    };
    directory().join(format!("{}.{suffix}", case.name))
}

/// Every case, against its record. With `WS_BLESS_RECORDS_REFERENCE=1` the records of
/// this OS are written instead, by the Python's own run: a rewritten record is a reviewed
/// change.
#[test]
fn the_python_keeps_records_as_its_records_say() {
    if facts().is_none() {
        eprintln!("no Python: the reference cases were not run");
        return;
    }
    // `WS_REMARK_RECORDS_REFERENCE=1`: the test's own lines at the head of every record,
    // of both systems, are written again from the cases (a case newly marked as not a
    // requirement, or marked against another decision), and nothing below them is
    // touched: what was observed of the Python stays byte for byte.
    if std::env::var_os("WS_REMARK_RECORDS_REFERENCE").is_some() {
        for case in CASES {
            for suffix in ["snap", "windows.snap"] {
                let file = directory().join(format!("{}.{suffix}", case.name));
                let Ok(kept) = std::fs::read_to_string(&file) else {
                    continue;
                };
                let observed: String = kept
                    .split_inclusive('\n')
                    .skip_while(|line| line.starts_with("# "))
                    .collect();
                std::fs::write(&file, format!("{}{observed}", header(case))).unwrap();
            }
        }
        return;
    }
    let selected: Vec<&Case> = CASES
        .iter()
        .filter(|case| here(case))
        .filter(|case| {
            std::env::var("WS_RECORDS_ONLY").map_or(true, |only| case.name.contains(&only))
        })
        .collect();
    refuse_an_unsupported_machine(&selected);
    let bless = std::env::var_os("WS_BLESS_RECORDS_REFERENCE").is_some();
    let only = std::env::var("WS_RECORDS_ONLY").ok();
    let mut problems = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        if only
            .as_deref()
            .is_some_and(|only| !case.name.contains(only))
        {
            continue;
        }
        let now = observe(case);
        let file = record_of(case);
        if bless {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &now).unwrap();
            continue;
        }
        match std::fs::read_to_string(&file) {
            Ok(kept) if kept.replace("\r\n", "\n") == now => {}
            Ok(kept) => problems.push(format!(
                "{}: the Python no longer does what its record says ({}).\n--- record\n{kept}\n--- now\n{now}",
                case.name,
                file.display()
            )),
            Err(_) => problems.push(format!(
                "{}: no record at {} (WS_BLESS_RECORDS_REFERENCE=1 writes it, from the Python, for review)\n--- now\n{now}",
                case.name,
                file.display()
            )),
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n\n"));
}

/// Every record is some case's, on the OS it is for, and every case's name is its own.
#[test]
fn every_record_has_its_case() {
    let mut names = BTreeSet::new();
    for case in CASES {
        assert!(
            names.insert(case.name),
            "{}: two cases of the name",
            case.name
        );
    }
    let mut strays = Vec::new();
    for entry in std::fs::read_dir(directory())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let (case, windows) = match name.strip_suffix(".windows.snap") {
            Some(case) => (case, true),
            None => match name.strip_suffix(".snap") {
                Some(case) => (case, false),
                None => {
                    strays.push(name);
                    continue;
                }
            },
        };
        let fits = CASES.iter().any(|known| {
            known.name == case
                && match known.on {
                    On::Both => true,
                    On::Unix | On::Linux => !windows,
                    On::Windows => windows,
                }
        });
        if !fits {
            strays.push(name);
        }
    }
    assert!(strays.is_empty(), "records of no case: {strays:?}");
}

/// A case marked as not a requirement says so in its record, and a record says so only
/// when its case does.
#[test]
fn a_record_says_when_it_is_not_a_requirement() {
    for case in CASES.iter().filter(|case| here(case)) {
        let Ok(kept) = std::fs::read_to_string(record_of(case)) else {
            continue;
        };
        let marked = kept
            .lines()
            .any(|line| line.starts_with("# not a requirement on the Rust: "));
        assert_eq!(
            marked,
            !case.not_required.is_empty(),
            "{}: its record and its case disagree about whether it is a requirement",
            case.name
        );
    }
}

/// The rules for what a transcript hides, on examples: each hides only what it names.
#[test]
fn only_a_runs_own_values_are_hidden() {
    let Some(facts) = facts() else {
        return;
    };
    let world = World::build("hidden", "rules", &base);
    let hidden = Hidden {
        world: &world,
        ids: vec!["20261213-101112-000001-0123456789ab".to_string()],
        supervisors: vec![777_777],
        known: BTreeSet::from(["20260101-030405-000000-aaaaaaaaaaa1".to_string()]),
    };
    let now = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string();
    let shown = |text: &str| String::from_utf8(hidden.bytes(text.as_bytes())).unwrap();
    // A time of this run is hidden; one of another day, or of another shape, is not.
    assert_eq!(
        shown(&format!("  \"started\": \"{now}\",")),
        "  \"started\": \"<now, UTC to the second>\","
    );
    assert_eq!(
        shown("  \"started\": \"2026-01-01T03:04:05+00:00\","),
        "  \"started\": \"2026-01-01T03:04:05+00:00\","
    );
    let local = now.replace("+00:00", "+01:00");
    assert_eq!(
        shown(&format!("  \"ended\": \"{local}\"")),
        format!("  \"ended\": \"{local}\"")
    );
    // The pid ws had is hidden; any other number is not.
    assert_eq!(shown("  \"pid\": 777777,"), "  \"pid\": <the pid ws had>,");
    assert_eq!(shown("  \"pid\": 4242,"), "  \"pid\": 4242,");
    assert_eq!(shown("  \"pid\": 0,"), "  \"pid\": 0,");
    assert_eq!(shown("  \"pid\": -1,"), "  \"pid\": -1,");
    // A duration is hidden only as a number with a fraction, under two minutes (no
    // fixture's is).
    assert_eq!(
        shown("  \"duration\": 0.0123,"),
        "  \"duration\": <seconds, with a fraction>,"
    );
    assert_eq!(shown("  \"duration\": 7,"), "  \"duration\": 7,");
    assert_eq!(
        shown("  \"duration\": \"soon\","),
        "  \"duration\": \"soon\","
    );
    assert_eq!(shown("  \"duration\": 4000.5,"), "  \"duration\": 4000.5,");
    assert_eq!(
        shown("  \"duration\": 7.02e-05,"),
        "  \"duration\": <seconds, with a fraction>,"
    );
    assert_eq!(shown("  \"duration\": 125.5,"), "  \"duration\": 125.5,");
    // This host and platform, exactly; another is kept.
    let host = facts.host.replace('\\', "\\\\");
    assert_eq!(
        shown(&format!("  \"host\": \"{host}\",")),
        "  \"host\": \"<this host>\","
    );
    assert_eq!(
        shown(&format!("  \"host\": \"{host}x\",")),
        format!("  \"host\": \"{host}x\",")
    );
    assert_eq!(
        shown("  \"platform\": \"Plan9\","),
        "  \"platform\": \"Plan9\","
    );
    // An id made in this case is numbered; another id is kept.
    assert_eq!(
        shown("ws runs: 20261213-101112-000001-0123456789ab\n"),
        "ws runs: <id 1>\n"
    );
    assert_eq!(
        shown("ws runs: 20260101-030405-000000-aaaaaaaaaaa1\n"),
        "ws runs: 20260101-030405-000000-aaaaaaaaaaa1\n"
    );
    assert!(an_id("20260101-030405-000000-aaaaaaaaaaa1"));
    assert!(!an_id("20260101-030405-000000-AAAAAAAAAAA1"));
    assert!(!an_id("20260101-030405-000000-notjson00000"));
    // Bytes are shown so that each can be read back.
    assert_eq!(exact(b"plain\n"), "plain\n");
    assert_eq!(exact(b"plain"), "plain\n(no line break at its end)\n");
    assert_eq!(exact(b""), "(nothing)\n");
    assert!(exact(b"a\r\n\xff\\\n").ends_with("a\\r\n\\xff\\\\\n"));
    assert!(exact(b"\x00x").ends_with("\\x00x\n(no line break at its end)\n"));
}

/// Two starts in the same instant are two records: the identifier is made unique by the
/// directory's exclusive creation, not by the clock.
#[test]
fn starts_at_the_same_instant_are_separate_records() {
    let Some(facts) = facts() else {
        return;
    };
    let world = World::build("together", "python", &start_hello);
    let started: Vec<Held> = (0..8)
        .map(|_| {
            let words = ["runs", "start", "--", "job"];
            Held::start(
                world.python_command(&facts.python, "zsh", &words),
                None,
                false,
            )
        })
        .collect();
    let mut printed = BTreeSet::new();
    for one in started {
        let output = one.finish("together");
        assert_eq!(output.status.code(), Some(0));
        let out = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
        let id = out
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("ws runs: "))
            .expect("the id is the first line")
            .to_string();
        assert!(an_id(&id), "{id}: not the shape of an id");
        assert!(printed.insert(id), "two starts were given one id");
    }
    let kept: BTreeSet<String> = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(kept, printed, "each start has its own record directory");
    for id in &kept {
        let record =
            std::fs::read_to_string(world.root.join("state/runs").join(id).join("record.json"))
                .unwrap();
        assert!(
            record.contains(&format!("\"id\": \"{id}\"")),
            "{id}: its record names it"
        );
        assert!(
            record.contains("\"status\": \"finished\""),
            "{id}: it was finished"
        );
    }
}

/// The export the pinned hyperfine wrote (2.0.0, recorded) and the one 1.x wrote
/// (constructed from its source at v1.20.0: `fixtures/phase2/records/PROVENANCE.md`): where each keeps the mean
/// of the wall-clock time, in what unit and as what kind of number.
#[test]
fn the_two_hyperfine_exports_are_the_shapes_the_plan_reads() {
    let new: serde_json::Value = serde_json::from_str(HYPERFINE_2).unwrap();
    assert_eq!(new["schema_version"], 2);
    assert_eq!(new["metadata"]["hyperfine_version"], "2.0.0");
    assert_eq!(new["primary_metric"], "time_wall_clock");
    let result = &new["results"][0];
    let keys: Vec<&String> = result.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["command", "measurements", "summary"]);
    assert!(result.get("mean").is_none(), "2.0 has no top-level mean");
    let wall = &result["summary"]["time_wall_clock"];
    let keys: Vec<&String> = wall.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        ["unit", "count", "mean", "stddev", "median", "min", "max"]
    );
    assert_eq!(wall["unit"], "second");
    assert!(wall["mean"].is_number() && wall["mean"].to_string().contains('.'));
    assert_eq!(wall["count"], 3);
    assert_eq!(result["measurements"].as_array().unwrap().len(), 3);
    assert_eq!(
        result["measurements"][0]["time_wall_clock"]["unit"],
        "second"
    );

    let old: serde_json::Value = serde_json::from_str(HYPERFINE_LEGACY).unwrap();
    let result = &old["results"][0];
    let keys: Vec<&String> = result.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "command",
            "mean",
            "stddev",
            "median",
            "user",
            "system",
            "min",
            "max",
            "times",
            "memory_usage_byte",
            "exit_codes"
        ]
    );
    assert!(result.get("summary").is_none());
}

fn support(script: &str, fixture: &str) -> Option<Output> {
    let facts = facts()?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    Some(
        Command::new(&facts.python)
            .arg("-I")
            .arg(dir.join("support").join(script))
            .arg("--check")
            .arg(dir.join("fixtures/phase2").join(fixture))
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("PYTHONUTF8", "1")
            .output()
            .expect("the Python starts"),
    )
}

/// The parsers of `ws runs` and `ws bench`: 17,541 command lines, each parsed again by the
/// Python at hand and compared with the record (`support/records_args.py`: what a line
/// parses to and its exit status under any Python; the words printed only under the
/// Python that wrote them, and the check prints which it did).
#[test]
fn the_parser_record_is_what_the_python_says() {
    let Some(checked) = support("records_args.py", "records_args.json") else {
        return;
    };
    let said = String::from_utf8_lossy(&checked.stdout);
    assert!(
        checked.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(said.contains("17541 command lines"), "{said}");
    eprintln!("{}", said.trim());
}

/// The bytes of a record: each is what the Python's writer makes of the value, and what
/// it makes again of what its reader read (`support/records_bytes.py`).
#[test]
fn the_bytes_record_is_what_the_python_writes() {
    let Some(checked) = support("records_bytes.py", "records_bytes.json") else {
        return;
    };
    let said = String::from_utf8_lossy(&checked.stdout);
    assert!(
        checked.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(said.contains("39 records"), "{said}");
}

/// The bytes record as a reader that is not the Python sees it: every case is ASCII,
/// two-space indented and ends in one line break; all are JSON to a strict reader but the
/// two marked `not_json` (`NaN`, `Infinity`) and the one marked `lone_surrogate` (text
/// that was not Unicode: the Python writes `\udcff`, which a reader that requires Unicode
/// strings refuses, as this one does).
#[test]
fn the_bytes_record_is_whole() {
    let kept: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/phase2/records_bytes.json")).unwrap();
    let rows = kept.as_array().unwrap();
    assert_eq!(rows.len(), 39);
    let (mut not_json, mut lone) = (0, 0);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let bytes = row["bytes"].as_str().unwrap();
        assert!(
            bytes.is_ascii() && bytes.starts_with("{\n  \"") && bytes.ends_with("\n}\n"),
            "{name}"
        );
        assert!(!bytes.contains('\r') && !bytes.contains('\t'), "{name}");
        let read = serde_json::from_str::<serde_json::Value>(bytes);
        if row.get("not_json").is_some() {
            not_json += 1;
            assert!(read.is_err(), "{name}: marked as not JSON, and it is JSON");
        } else if row.get("lone_surrogate").is_some() {
            lone += 1;
            assert!(bytes.contains("\\udcff"), "{name}");
            assert!(
                read.is_err(),
                "{name}: a strict reader took a lone surrogate"
            );
        } else {
            assert!(read.is_ok(), "{name}: not JSON");
        }
    }
    assert_eq!((not_json, lone), (2, 1));
}

/// An argument that is not Unicode is kept in the record as the Python keeps such bytes
/// in text (a lone surrogate, `\udcff` for the byte 0xff), and reaches the command as the
/// byte it was. **Historical, not a requirement on the Rust** (the owner's decision of
/// 2026-12-13): native record creation and execution use strict Unicode, and refuse such
/// an argument before a record is made or anything is started.
#[cfg(unix)]
#[test]
fn an_argument_that_is_not_unicode_is_recorded_as_a_lone_surrogate() {
    use std::os::unix::ffi::OsStrExt;
    let Some(facts) = facts() else {
        return;
    };
    let world = World::build("notunicode", "python", &start_workload);
    let script = world.root.join("work/w.py").display().to_string();
    let python = facts.python.display().to_string();
    let mut command = world.python_command(
        &facts.python,
        "zsh",
        &["runs", "start", "--", &python, &script, "args"],
    );
    command.arg(std::ffi::OsStr::from_bytes(b"a\xffb"));
    let output = Held::start(command, None, false).finish("notunicode");
    assert_eq!(output.status.code(), Some(0));
    assert!(
        output.stdout.ends_with(b"b'a\\xffb'\n"),
        "{:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    let made = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .expect("a record was made")
        .path();
    let record = std::fs::read_to_string(made.join("record.json")).unwrap();
    assert!(record.contains("\"a\\udcffb\""), "{record}");
    assert_eq!(
        std::fs::read(made.join("output.log")).unwrap(),
        b"b'a\\xffb'\n"
    );
}

/// On Windows the Python asks `tasklist` whether a record's pid is alive. Here it is the
/// system's own (this world's PATH is its stand-ins and the system directory, nothing
/// else), asked about two processes of this test's: itself, and one that has ended.
#[cfg(windows)]
#[test]
fn on_windows_liveness_is_what_the_systems_tasklist_says() {
    let Some(facts) = facts() else {
        return;
    };
    fn two(world: &World) {
        base(world);
        running(world, 1, &[("pid", "<LIVE>")]);
        running(world, 2, &[("pid", "<DEAD>")]);
        let system = std::env::var("SystemRoot").expect("SystemRoot");
        world.write("env", &format!("PATH=<ROOT>\\bin;{system}\\System32\n"));
    }
    let world = World::build("tasklist", "python", &two);
    let output = Held::start(
        world.python_command(&facts.python, "zsh", &["runs", "list"]),
        None,
        false,
    )
    .finish("tasklist");
    let out = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    assert_eq!(output.status.code(), Some(0), "{out}");
    let status = |n: u32| {
        out.lines()
            .find(|line| line.starts_with(&id(n)))
            .and_then(|line| line.split('\t').nth(1))
            .map(|rest| rest.split_whitespace().next().unwrap_or("").to_string())
    };
    assert_eq!(status(1).as_deref(), Some("running"), "{out}");
    assert_eq!(status(2).as_deref(), Some("interrupted"), "{out}");
}

/// The harness's own bound, on a program that is not `ws`: one that ends while a
/// descendant of its own keeps the stream the test reads. Collecting its output fails at
/// the bound instead of waiting for the descendant, the program is not left running, and
/// the descendant (the test's, identified by pid and start time) goes when it is told to.
#[cfg(target_os = "linux")]
#[test]
fn collecting_output_is_bounded_and_nothing_is_left() {
    let Some(facts) = facts() else {
        return;
    };
    let world = World::build("bounded", "harness", &start_workload);
    let mut command = Command::new(&facts.python);
    command
        .arg("-I")
        .arg(world.root.join("work/w.py"))
        .args(["holder:who:descendant,linger", "out:said\\n", "exit:0"])
        .current_dir(&world.root);
    let held = Held::start(command, None, false);
    let began = Instant::now();
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _leaving = Leaving(&world);
        held.finish_within("bounded", Duration::from_secs(2))
    }));
    let message = failed
        .expect_err("collection must fail while the stream is held")
        .downcast::<String>()
        .map(|text| *text)
        .unwrap_or_default();
    assert!(message.contains("still holds its output open"), "{message}");
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "{:?}",
        began.elapsed()
    );
    // `Leaving` told the descendant to end as the failure passed through it.
    let until = Instant::now() + Duration::from_secs(10);
    while roles(&world).values().any(|alive| *alive) {
        assert!(
            Instant::now() < until,
            "the descendant is still there: {:?}",
            roles(&world)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(roles(&world).len(), 1, "the descendant had said who it is");
}

/// A test that leaves without finishing what it started (an assertion, a deadline) does
/// not leave it running: `Held`'s `Drop` ends its own child, which it has not waited for.
#[cfg(target_os = "linux")]
#[test]
fn a_program_the_test_did_not_finish_is_ended_when_it_leaves() {
    let Some(facts) = facts() else {
        return;
    };
    let world = World::build("dropped", "harness", &start_workload);
    let _leaving = Leaving(&world);
    let mut command = Command::new(&facts.python);
    command
        .arg("-I")
        .arg(world.root.join("work/w.py"))
        .args(["who:child", "ready", "linger"])
        .current_dir(&world.root);
    let mut held = Held::start(command, None, false);
    wait_for("dropped", &mut held, |_| {
        world.root.join("work/ready").exists()
    });
    assert_eq!(roles(&world).get("child"), Some(&true));
    drop(held);
    // Killed and reaped by the drop, not by its own limit (30 s) nor by `stop`, which has
    // not been written.
    assert!(!world.root.join("work/stop").exists());
    assert_eq!(roles(&world).get("child"), Some(&false));
}

// --- the Rust, held to the records ----------------------------------------------------------

/// The picker cases' answers are in the Python's protocol: a line whose first field is a
/// record's id, after the line of the key (`!print:<key>\n<id>\t…`). The binary offers
/// numbered rows and reads back only one of them (H8), so for the binary an answer that
/// names a record the Python would have shown or rerun is given as fzf would give it:
/// that record's row, chosen with the same key. Every other answer is left as it is: it
/// is one the binary must refuse.
fn numbered_picks(world: &World) {
    let file = world.root.join("fake/fzf.pick");
    let Ok(picks) = std::fs::read_to_string(&file) else {
        return;
    };
    let rows = [(id(1), "          0   125.5s"), (id(2), "Nightly")];
    let translated: Vec<String> = picks
        .lines()
        .map(|pick| {
            let Some(rest) = pick.strip_prefix("!print:") else {
                return pick.to_string();
            };
            let Some((key, row)) = rest.split_once("\\n") else {
                return pick.to_string();
            };
            let picked = row.split("\\t").next().unwrap_or_default();
            match rows.iter().find(|(id, _)| id == picked) {
                Some((_, shown)) if row.ends_with("\\tshown") && !row.contains("\\n") => {
                    format!("!key:{key}:{shown}")
                }
                _ => pick.to_string(),
            }
        })
        .collect();
    world.write("fake/fzf.pick", &(translated.join("\n") + "\n"));
}

/// A transcript with what is not the same on purpose put as the record has it: the
/// platform the binary writes is its native description (H2), named in the same place;
/// and on Windows the Python's questions to `tasklist` (the binary asks the system itself,
/// decision E) are not compared.
fn comparable(transcript: &str, ours: bool) -> String {
    let mut out = String::new();
    let mut skipping = false;
    let mut in_fzf = false;
    for line in transcript.split_inclusive('\n') {
        if line.starts_with("--- ") {
            skipping = line.starts_with("--- started: tasklist")
                || (ours && line.starts_with("--- started: fzf (preview of the pick)"));
            in_fzf = line == "--- started: fzf\n";
        }
        if skipping {
            continue;
        }
        let mut line = line.to_string();
        if in_fzf && !line.starts_with("--- ") {
            line = picker_options(&line);
        }
        if ours {
            line = line.replace(
                "\"<this platform, natively>\"",
                "\"<this platform, as the Python names it>\"",
            );
        }
        out.push_str(&line);
    }
    out
}

/// fzf's arguments with the two things the owner decided differ (H8) put as one: the
/// preview command (the Python's `ws.py runs show`, the binary's own `_preview` of a file
/// it wrote) and the three options that keep the binary's answer one row.
fn picker_options(line: &str) -> String {
    let mut words: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
    if let Some(at) = words.iter().position(|word| *word == "--preview")
        && at + 1 < words.len()
    {
        words[at + 1] = "<the preview command>";
    }
    let words: Vec<&str> = words
        .into_iter()
        .filter(|word| !["--no-print-query", "--no-multi", "--no-print0"].contains(word))
        .collect();
    format!("{}\n", words.join("\t"))
}

/// A transcript as text, for the checks of a decision: the bytes `exact` writes out for a
/// stream that is not plain text (Windows' `\r` before a line's end, a tab) put back.
fn plain(transcript: &str) -> String {
    transcript
        .lines()
        .filter(|line| !line.starts_with("(bytes, with \\r \\t"))
        .map(|line| {
            let line = line.strip_suffix("\\r").unwrap_or(line);
            format!("{}\n", line.replace("\\t", "\t"))
        })
        .collect()
}

/// What the Rust is held to for a case.
enum Expect {
    /// What the Python's record says, after `comparable`.
    Record,
    /// The record, with the picker's answer given in the binary's protocol
    /// (`numbered_picks`): and the native preview of the chosen row shows that record.
    PickedAs(&'static str),
    /// A decision of the owner's that the record is marked against, checked on its own
    /// (what the Rust prints, and the record's own transcript for what is kept).
    Decided(fn(&str, &str) -> Result<(), String>),
}

fn rust_expectation(case: &Case) -> Expect {
    match case.name {
        "picker-enter" => return Expect::PickedAs("20260102-030405-000000-aaaaaaaaaaa2  exit=3"),
        "picker-rerun" => return Expect::PickedAs("20260101-030405-000000-aaaaaaaaaaa1  exit=0"),
        // Not marked in the record: the Python took a first line that was no key for the
        // key, found no row, and did nothing. The binary refuses it (H8).
        "picker-no-key-line" => return Expect::Decided(refused_by_the_picker),
        // Not marked in the record: an approved improvement over the Python's interruption
        // (the owner's decision on #237). What the command writes in its grace, after the
        // signal, is logged: here its own "interrupted". Everything else is the record's.
        "interrupt"
        | "interrupt-a-descendant-holds-the-output"
        | "interrupt-a-descendant-in-its-own-session" => {
            return Expect::Decided(logs_its_last_words);
        }
        _ => {}
    }
    if case.not_required.is_empty() {
        return Expect::Record;
    }
    Expect::Decided(match case.name {
        "start-the-final-save-fails" => |ours, _| {
            exit(ours, 1)?;
            has(
                ours,
                "ws: the run's record could not be finished: [Errno 13]",
            )?;
            has(ours, "<id 1>\tinterrupted")
        },
        "start-the-final-save-fails-after-a-failure" => |ours, _| {
            exit(ours, 7)?;
            has(ours, "ws: the run's record could not be finished")
        },
        "start-the-log-cannot-be-written" => |ours, _| {
            exit(ours, 1)?;
            has(
                ours,
                "ws: the output could not be written to the run's log: [Errno 27] File too large: '<ROOT>/state/runs/<id 1>/output.log'; the command was stopped",
            )?;
            has(ours, "\"status\": \"finished\",\n  \"error\": ")?;
            has(ours, "\"exit_code\": -15,")?;
            has(ours, "child: gone")
        },
        "start-the-reader-goes-away" => |ours, _| {
            exit(ours, 5)?;
            lacks(ours, "Exception ignored")?;
            has(ours, "output.log (mode 600)\nfirst\nsecond\n")
        },
        "interrupt-a-descendant-ignores-it" => |ours, _| {
            exit(ours, 130)?;
            has(ours, "after its five seconds of grace")?;
            has(ours, "descendant: gone")
        },
        "terminate" => |ours, _| {
            exit(ours, 143)?;
            has(ours, "\"status\": \"finished\",\n  \"exit_code\": 143,")?;
            has(ours, "child: gone")?;
            has(ours, "<id 1>  exit=143")
        },
        "kill" | "list-query-not-ascii" => |ours, _| has(ours, "No recorded runs match.\n"),
        "list-exit-code-null" => |ours, _| {
            has(ours, "No recorded runs match.\n")?;
            has(ours, "\t    unknown   125.5s")
        },
        "the-child-ends-and-a-descendant-holds-the-output" => |ours, _| {
            exit(ours, 6)?;
            has(ours, "output.log (mode 600)\nearly\nlate\n")?;
            has(ours, "descendant: gone")
        },
        "rerun-argv-begins-with-dashes" => |ours, _| {
            has(
                ours,
                if cfg!(windows) {
                    "ws: [WinError 2] The system cannot find the file specified"
                } else {
                    "ws: [Errno 2] No such file or directory: '--'"
                },
            )?;
            has(ours, "\"argv\": [\n    \"--\",\n    \"job\",\n    \"--\",")
        },
        "rerun-argv-is-text"
        | "rerun-argv-holds-a-number"
        | "rerun-argv-holds-a-list"
        | "rerun-no-argv" => |ours, _| {
            refused_with(
                ours,
                "the record's command (argv) is not a list of text; nothing was started",
            )
        },
        "rerun-no-cwd" | "rerun-cwd-is-a-number" => |ours, _| {
            refused_with(
                ours,
                "the record's working directory (cwd) is not text; nothing was started",
            )
        },
        "rerun-label-is-a-number" => {
            |ours, _| refused_with(ours, "the record's label is not text; nothing was started")
        }
        "rerun-argv-holds-a-nul" => |ours, _| refused_with(ours, "holds a NUL character"),
        "rerun-argv-not-unicode" => {
            |ours, _| refused_with(ours, "cannot be read (it holds text that is not Unicode")
        }
        "rerun-latest-cannot-be-read" => |ours, _| {
            refused_with(
                ours,
                "'latest': the runs record 20260108-030405-000000-recorddir000 cannot be read",
            )
        },
        "list-damaged" | "search-among-damaged" => |ours, theirs| {
            same_part(ours, theirs, "--- stdout")?;
            for name in [
                "recorddir000",
                "otherid00000",
                "notutf800000",
                "notjson00000",
                "empty0000000",
                "alist0000000",
            ] {
                has(
                    ours,
                    &format!("ws: passed over the runs record 20260108-030405-000000-{name}: "),
                )?;
            }
            Ok(())
        },
        "list-record-without-argv" | "list-argv-is-text" | "list-argv-holds-numbers" => {
            |ours, _| {
                exit(ours, 0)?;
                has(ours, "125.5s   (no command recorded)  <ROOT>/home/work\n")
            }
        }
        "list-record-without-cwd" => |ours, _| has(ours, "125.5s   job  (no directory recorded)\n"),
        "list-duration-is-text" | "list-duration-is-null" => |ours, _| {
            exit(ours, 0)?;
            has(ours, "          0       ?s   job  <ROOT>/home/work\n")
        },
        name if name.starts_with("pid-") => |ours, _| {
            exit(ours, 0)?;
            let shown = part(ours, "--- stdout").unwrap_or_default();
            has(&shown, "\tinterrupted     0.0s   job")?;
            lacks(&shown, "running")?;
            lacks(ours, "os.kill")
        },
        "show-a-damaged-one" => |ours, _| {
            refused_with(
                ours,
                "the runs record 20260108-030405-000000-notjson00000 cannot be read",
            )
        },
        "show-record-without-argv" | "show-argv-is-text" => |ours, _| {
            exit(ours, 0)?;
            has(ours, "$ (no command recorded)\n\nits output\n")
        },
        "picker-an-answer-never-offered"
        | "picker-latest-never-offered"
        | "picker-another-key"
        | "picker-two-rows" => refused_by_the_picker,
        "bench-run" => |ours, _| {
            exit(ours, 0)?;
            has(
                ours,
                "\"result\": {\n    \"command\": \"sleep 0.01\",\n    \"measurements\": [",
            )?;
            has(ours, "<id 1>  0.0143s  0123456789")?;
            has(ours, "Mean elapsed time: +0.00% (negative is faster)")
        },
        name if name.starts_with("bench-run-export-") || name == "bench-run-no-export" => {
            |ours, _| {
                exit(ours, 1)?;
                has(ours, "ws: hyperfine exited 0 but left no usable result (")?;
                has(
                    ours,
                    "\"status\": \"finished\",\n  \"exit_code\": 0,\n  \"ended\": ",
                )?;
                lacks(ours, "\"result\":")
            }
        }
        "bench-run-runs-beyond-any-count" => {
            |ours, _| refused_with_code(ours, "--runs and --warmup must be at most 4294967295", 2)
        }
        "bench-interrupt" => |ours, _| {
            exit(ours, 130)?;
            has(ours, "\"status\": \"finished\",\n  \"exit_code\": 130,")
        },
        "bench-list" => |ours, theirs| {
            has(ours, "20260103-030405-000000-aaaaaaaaaaa3  0.0143s ")?;
            has(theirs, "20260103-030405-000000-aaaaaaaaaaa3  exit=0 ")
        },
        "bench-list-record-without-command" => |ours, _| has(ours, "  (no command recorded)\n"),
        // hyperfine's 0 with no usable result is not shown as if it were a measurement
        // (the owner's decision on #237).
        "bench-list-mean-is-text" | "bench-list-result-is-text" => |ours, _| {
            exit(ours, 0)?;
            has(
                ours,
                "20260101-030405-000000-aaaaaaaaaaa1  exit=0 (no usable result)  ",
            )
        },
        "compare-hyperfine-2" => |ours, _| {
            exit(ours, 0)?;
            has(ours, "Mean elapsed time: +0.00% (negative is faster)")?;
            lacks(ours, "different versions of hyperfine")
        },
        "compare-one-of-each-hyperfine" => |ours, _| {
            exit(ours, 0)?;
            has(
                ours,
                "The two were measured by different versions of hyperfine (1.x and 2.0): their methods may differ.",
            )?;
            has(ours, "this is not a significance test")
        },
        // Two strings the Python wrote, differing in its libc suffix alone: not set aside.
        "compare-another-platform" => |ours, theirs| {
            same_part(ours, theirs, "--- stderr")?;
            exit(ours, 2)
        },
        "compare-negative-baseline" | "compare-mean-is-null" | "compare-mean-is-text" => {
            |ours, _| {
                refused_with_code(
                    ours,
                    "20260101-030405-000000-aaaaaaaaaaa1: its result is not usable: it has no mean that is a time",
                    2,
                )
            }
        }
        "compare-result-is-text" => |ours, _| {
            refused_with_code(
                ours,
                "its result is not usable: the result is not an object",
                2,
            )
        },
        "compare-not-finite" => |ours, _| {
            refused_with(
                ours,
                "cannot be read (it is not JSON: NaN and Infinity are not JSON",
            )
        },
        "compare-no-stddev" => |ours, _| {
            has(
                ours,
                "  20260101-030405-000000-aaaaaaaaaaa1: stddev=unavailable  ",
            )?;
            lacks(&part(ours, "--- stdout").unwrap_or_default(), "None")
        },
        "compare-record-without-host" => |ours, _| {
            refused_with_code(
                ours,
                "20260101-030405-000000-aaaaaaaaaaa1: the record has no host, so it cannot be compared",
                2,
            )
        },
        "compare-record-without-revision" => |ours, _| {
            exit(ours, 0)?;
            has(ours, "revision=(not recorded)")
        },
        _ => no_check,
    })
}

/// The record exactly, but for the command's last words, written after the signal, in the
/// log (and so in what `show` prints of it).
fn logs_its_last_words(ours: &str, theirs: &str) -> Result<(), String> {
    has(ours, "output.log (mode 600)\nstarted\ninterrupted\n")?;
    (ours.replace("started\ninterrupted\n", "started\n") == theirs)
        .then_some(())
        .ok_or_else(|| "beside the command's last words, it is not the record's".to_string())
}

fn no_check(_: &str, _: &str) -> Result<(), String> {
    Err("marked as not a requirement, and no check of the decision is written".to_string())
}

fn has(transcript: &str, text: &str) -> Result<(), String> {
    transcript
        .contains(text)
        .then_some(())
        .ok_or_else(|| format!("expected {text:?}"))
}

fn lacks(transcript: &str, text: &str) -> Result<(), String> {
    (!transcript.contains(text))
        .then_some(())
        .ok_or_else(|| format!("did not expect {text:?}"))
}

fn exit(transcript: &str, code: i32) -> Result<(), String> {
    let first = transcript
        .lines()
        .find(|line| line.starts_with("exit: ") || line.starts_with("ended by a signal"));
    (first == Some(&format!("exit: {code}")))
        .then_some(())
        .ok_or_else(|| format!("expected exit {code}, the Rust's: {first:?}"))
}

/// Refused with `words`, exit 1, and nothing made or started.
fn refused_with(transcript: &str, words: &str) -> Result<(), String> {
    refused_with_code(transcript, words, 1)
}

fn refused_with_code(transcript: &str, words: &str, code: i32) -> Result<(), String> {
    exit(transcript, code)?;
    has(transcript, words)?;
    lacks(transcript, "--- written: ")?;
    lacks(transcript, "--- started: job")?;
    lacks(transcript, "--- started: mise")
}

fn refused_by_the_picker(ours: &str, _: &str) -> Result<(), String> {
    refused_with(
        ours,
        "ws: the picker answered with something that is not one of the rows it was given, with Enter or Ctrl-R",
    )
}

/// The first part of a transcript under `title`, up to the next part.
fn part(text: &str, title: &str) -> Option<String> {
    let at = text.find(&format!("{title}\n"))?;
    let rest = &text[at + title.len() + 1..];
    let end = rest.find("\n--- ").map_or(rest.len(), |end| end + 1);
    Some(rest[..end].to_string())
}

/// The part of two transcripts that follows `title`, up to the next part: the same.
fn same_part(ours: &str, theirs: &str, title: &str) -> Result<(), String> {
    (part(ours, title) == part(theirs, title))
        .then_some(())
        .ok_or_else(|| format!("{title} is not the record's"))
}

/// Every case, the Rust against the Python's record (or the decision it is marked against).
#[test]
fn the_rust_keeps_records_as_the_records_say_or_as_was_decided() {
    if facts().is_none() {
        eprintln!("no Python: the reference cases were not run");
        return;
    }
    let only = std::env::var("WS_RECORDS_ONLY").ok();
    let selected: Vec<&Case> = CASES
        .iter()
        .filter(|case| here(case))
        .filter(|case| only.as_deref().is_none_or(|only| case.name.contains(only)))
        .collect();
    refuse_an_unsupported_machine(&selected);
    let mut problems = Vec::new();
    for case in selected {
        let ours = observe_as(case, Side::Rust);
        let Ok(kept) = std::fs::read_to_string(record_of(case)) else {
            problems.push(format!("{}: no record", case.name));
            continue;
        };
        let theirs = comparable(&kept.replace("\r\n", "\n"), false);
        let ours_shown = comparable(&ours, true);
        let differs = || {
            format!(
                "{}: the Rust does not do what the Python's record says.\n--- record\n{theirs}\n--- the Rust\n{ours_shown}",
                case.name
            )
        };
        match rust_expectation(case) {
            Expect::Record if ours_shown == theirs => {}
            Expect::Record => problems.push(differs()),
            Expect::PickedAs(head) => {
                if ours_shown != theirs {
                    problems.push(differs());
                }
                let preview = format!("--- started: fzf (preview of the pick)\n-- call 1\n{head}");
                if !ours.contains(&preview) {
                    problems.push(format!(
                        "{}: the native preview of the chosen row is not that record's ({head:?})\n{ours}",
                        case.name
                    ));
                }
            }
            Expect::Decided(check) => {
                if let Err(why) = check(&plain(&ours_shown), &plain(&theirs)) {
                    problems.push(format!(
                        "{}: {why}\n--- record\n{theirs}\n--- the Rust\n{ours_shown}",
                        case.name
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n\n"));
}

// --- the Rust: what the records could not show ------------------------------------------------

/// A record either program writes is read by the other as by itself: the Python's `runs
/// list --json`, `list`, `show` and `search` and the binary's give the same bytes over a
/// store holding one record of each.
#[test]
fn a_record_either_writes_the_other_reads_alike() {
    let Some(_) = facts() else { return };
    let world = World::build("interop", "both", &start_workload);
    let _leaving = Leaving(&world);
    for (side, said) in [
        (Side::Python, "out:from the python\\n"),
        (Side::Rust, "out:from the binary\\n"),
    ] {
        let started = Held::start(
            command(
                &world,
                &[
                    "runs", "start", "--label", "both", "--", "<PY>", "<W>", said,
                ],
                None,
                side,
            ),
            None,
            false,
        )
        .finish("interop");
        assert_eq!(started.status.code(), Some(0), "{side:?}: {started:?}");
    }
    for args in [
        &["runs", "list", "--json"][..],
        &["runs", "list"],
        &["runs", "show", "latest"],
        &["runs", "search", "FROM THE"],
    ] {
        let mut seen = Vec::new();
        for side in [Side::Python, Side::Rust] {
            let output =
                Held::start(command(&world, args, None, side), None, false).finish("interop");
            assert_eq!(
                output.status.code(),
                Some(0),
                "{side:?} {args:?}: {output:?}"
            );
            assert!(output.stderr.is_empty(), "{side:?} {args:?}: {output:?}");
            seen.push(output.stdout);
        }
        assert_eq!(
            String::from_utf8_lossy(&seen[0]),
            String::from_utf8_lossy(&seen[1]),
            "{args:?}: the Python and the binary read the store differently"
        );
    }
    // Each record is its writer's: the binary's names its platform natively, the
    // Python's as the Python does (H2), and both name this host as the Python names it.
    let facts = facts().unwrap();
    let mut platforms = BTreeSet::new();
    for entry in std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
    {
        let record: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(entry.path().join("record.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(record["host"], facts.host.as_str());
        platforms.insert(record["platform"].as_str().unwrap().to_string());
    }
    assert_eq!(
        platforms,
        BTreeSet::from([facts.platform.clone(), facts.native_platform.clone()])
    );
}

/// The case `bench-run-legacy` records a hyperfine 1.x result; the binary reads the
/// pinned hyperfine's (2.0) too, and the two compare, saying their forms differ.
#[test]
fn both_hyperfine_forms_are_read_and_compared() {
    let Some(_) = facts() else { return };
    fn both(world: &World) {
        bench_pair(world, &[], &[("result", NEW_RESULT)]);
    }
    let world = World::build("forms", "rust", &both);
    let _leaving = Leaving(&world);
    let run = |args: &[&str]| {
        Held::start(command(&world, args, None, Side::Rust), None, false).finish("forms")
    };
    let listed = String::from_utf8_lossy(&run(&["bench", "list"]).stdout).replace("\\r\\n", "\\n");
    assert!(
        listed.contains(&format!("{}  0.0143s  ", id(2))),
        "{listed}"
    );
    assert!(
        listed.contains(&format!("{}  0.0143s  ", id(1))),
        "{listed}"
    );
    let compared = run(&["bench", "compare", "20260101", "20260102"]);
    let said = String::from_utf8_lossy(&compared.stdout).replace("\\r\\n", "\\n");
    assert_eq!(compared.status.code(), Some(0), "{compared:?}");
    assert!(
        said.contains("Mean elapsed time: +0.00% (negative is faster)"),
        "{said}"
    );
    assert!(
        said.contains("different versions of hyperfine (1.x and 2.0)"),
        "{said}"
    );
    assert!(said.contains("this is not a significance test"), "{said}");
}

/// A legacy record and a native one of this host compare, the Python's libc suffix set
/// aside and said to be (H2); a native one of another release does not.
#[test]
fn a_legacy_platform_compares_with_a_native_one_saying_so() {
    let Some(known) = facts() else { return };
    if !known
        .platform
        .starts_with(&format!("{}-with-glibc", known.native_platform))
    {
        eprintln!("this Python's platform is not the native one with a glibc suffix: not run");
        return;
    }
    fn pair(world: &World) {
        let facts = facts().unwrap();
        let native = format!("\"{}\"", facts.native_platform);
        bench_pair(world, &[], &[("platform", native.as_str())]);
    }
    let world = World::build("platforms", "rust", &pair);
    let _leaving = Leaving(&world);
    let compared = Held::start(
        command(
            &world,
            &["bench", "compare", "20260101", "20260102"],
            None,
            Side::Rust,
        ),
        None,
        false,
    )
    .finish("platforms");
    let said = String::from_utf8_lossy(&compared.stdout).replace("\\r\\n", "\\n");
    assert_eq!(compared.status.code(), Some(0), "{compared:?}");
    assert!(
        said.contains("compared without the Python's C library suffix"),
        "{said}"
    );
}

/// Interrupted while git is asked (before the command can start): the record is
/// finished saying so, as handled (130), and nothing is started.
#[cfg(target_os = "linux")]
#[test]
fn an_interrupt_before_the_command_starts_starts_nothing_and_says_so() {
    let Some(facts) = facts() else { return };
    let world = World::build("early", "rust", &start_git_slow);
    let _leaving = Leaving(&world);
    let mut held = Held::start(command(&world, START, None, Side::Rust), None, false);
    wait_for("early", &mut held, |_| {
        world.root.join("fake/git.calls").exists()
    });
    signal(&facts.python, "SIGINT", held.child.id(), true);
    let output = held.finish("early");
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(
        !world.root.join("fake/job.calls").exists(),
        "the command was started"
    );
    // (git is asked after the record's directory is made, as the Python asked it.)
    let dir = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .expect("the record's directory");
    let record = std::fs::read_to_string(dir.path().join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 130"), "{record}");
    assert!(record.contains("it was not started"), "{record}");
    assert!(record.contains("\"status\": \"finished\""), "{record}");
    let log = std::fs::read(dir.path().join("output.log")).unwrap_or_default();
    assert!(log.is_empty(), "{log:?}");
}

/// A second interrupt during the grace does not begin it again: a command that ignores
/// SIGINT is killed five seconds after the first, not after the last.
#[cfg(target_os = "linux")]
#[test]
fn a_second_interrupt_does_not_extend_the_grace() {
    let Some(facts) = facts() else { return };
    let world = World::build("twice", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-int:deaf",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(command(&world, &args, None, Side::Rust), None, false);
    wait_for("twice", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= 45 + 8
    });
    let first = Instant::now();
    signal(&facts.python, "SIGINT", held.child.id(), true);
    std::thread::sleep(Duration::from_secs(3));
    signal(&facts.python, "SIGINT", held.child.id(), true);
    let output = held.finish("twice");
    let took = first.elapsed();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(
        took < Duration::from_millis(7500),
        "{took:?}: the grace began again"
    );
    assert!(
        took >= Duration::from_millis(4500),
        "{took:?}: the grace was cut short"
    );
    assert_eq!(roles(&world).get("child"), Some(&false));
}

/// After a normal completion, something the command started that keeps the output open
/// for good does not hold `ws` for good: it stops waiting after five seconds, says so,
/// keeps what was captured and the command's own status, and leaves the process running.
#[cfg(target_os = "linux")]
#[test]
fn a_descendant_that_keeps_the_output_does_not_hold_ws() {
    let Some(_) = facts() else { return };
    let world = World::build("held-open", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "holder:who:descendant,linger",
        "out:said\\n",
        "exit:4",
    ];
    let began = Instant::now();
    let output =
        Held::start(command(&world, &args, None, Side::Rust), None, false).finish("held-open");
    let took = began.elapsed();
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    assert!(
        took >= Duration::from_millis(4500) && took < Duration::from_secs(15),
        "{took:?}"
    );
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("still holds its output open"), "{err}");
    assert_eq!(roles(&world).get("descendant"), Some(&true), "it was ended");
    let dir = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("output.log")).unwrap(),
        b"said\n"
    );
    let record = std::fs::read_to_string(dir.path().join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 4,"), "{record}");
}

/// Windows: Ctrl-C, in a console of the test's own (`wsconsole`, a controlled helper: a new
/// console without a window, nothing of the test's own console). The console sends it to
/// `ws` and to the command alike; `ws` acts on its own note of it: it waits for the command
/// (which ends politely here), ends its job, records and returns 130, and the command is
/// gone. Never a key pressed, never a console that is not the test's.
#[cfg(windows)]
#[test]
fn on_windows_an_interrupt_in_a_console_of_its_own_is_handled() {
    let Some(_) = facts() else { return };
    let world = World::build("console", "rust", &start_workload);
    let _leaving = Leaving(&world);
    // A cleanup that takes 600 ms: the console's Ctrl-C reaches the command as it reaches
    // `ws`, so what the command writes at once may come before `ws` has noted it; what it
    // writes later must be logged and not shown.
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-int:cleanup",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let output = in_a_console_of_its_own(&world, rust_command(&world, &args, None));
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(130), "{out}{err}");
    let dir = std::fs::read_dir(world.root.join("state").join("runs"))
        .unwrap()
        .flatten()
        .next()
        .expect("a record");
    let record = std::fs::read_to_string(dir.path().join("record.json")).unwrap();
    assert!(record.contains("\"status\": \"finished\""), "{record}");
    assert!(record.contains("\"exit_code\": 130,"), "{record}");
    // What the command wrote in its grace, after Ctrl-C, is logged (the owner's decision
    // on #237), and what came once `ws` had noted it is not shown.
    let log = std::fs::read(dir.path().join("output.log")).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&log).replace("\r\n", "\n"),
        "started\ncleaning 1\ncleaning 2\ncleaned\n"
    );
    assert!(
        !out.contains("cleaning 2") && !out.contains("cleaned"),
        "shown after the signal: {out}"
    );
    let child =
        std::fs::read_to_string(world.root.join("work").join("pids").join("child")).unwrap();
    let pid: u32 = child.split_whitespace().next().unwrap().parse().unwrap();
    assert_eq!(
        ws::records::live::ask(pid),
        ws::records::live::Live::NotThere,
        "the command is still there"
    );
}

/// Windows: what a command left running on purpose when it finished normally stays (the
/// job's kill-on-close rule is taken off), and the full 32-bit status is kept elsewhere
/// (`start-windows-status`).
#[cfg(windows)]
#[test]
fn on_windows_what_a_finished_command_left_running_stays() {
    let Some(_) = facts() else { return };
    let world = World::build("left", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "detached:who:descendant,linger",
        "out:left one behind\\n",
        "exit:0",
    ];
    let output = Held::start(rust_command(&world, &args, None), None, false).finish("left");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let said =
        std::fs::read_to_string(world.root.join("work").join("pids").join("descendant")).unwrap();
    let pid: u32 = said.split_whitespace().next().unwrap().parse().unwrap();
    assert_eq!(
        ws::records::live::ask(pid),
        ws::records::live::Live::There,
        "it was ended with ws"
    );
    world.write("work/stop", "");
    let until = Instant::now() + Duration::from_secs(20);
    while ws::records::live::ask(pid) == ws::records::live::Live::There {
        assert!(
            Instant::now() < until,
            "the descendant did not end when told to"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A reader of stdout that is slow, or stops reading for a while, holds the command back
/// as a pipe does, but never the log: all of the output is logged and shown, and nothing
/// is taken for something left holding the output.
#[cfg(target_os = "linux")]
#[test]
fn a_slow_reader_of_stdout_loses_nothing() {
    let Some(_) = facts() else { return };
    let world = World::build("slow-reader", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "flood:1000000",
        "exit:0",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, true);
    let mut reader = held.child.stdout.take().unwrap();
    // Nothing read for seven seconds: longer than the five that a process left holding
    // the output is waited for.
    std::thread::sleep(Duration::from_secs(7));
    let reading = std::thread::spawn(move || {
        let mut all = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    all.extend_from_slice(&chunk[..n]);
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
        }
        all
    });
    let output = held.finish("slow-reader");
    let shown = reading.join().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!err.contains("still holds its output open"), "{err}");
    let dir = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .unwrap();
    let logged = std::fs::read(dir.path().join("output.log")).unwrap();
    assert_eq!(logged.len(), 1_000_000);
    assert!(shown.ends_with(&logged), "not everything logged was shown");
}

/// A reader of stdout that never reads does not keep a signal from being acted on.
#[cfg(target_os = "linux")]
#[test]
fn a_stalled_reader_of_stdout_does_not_hold_off_sigterm() {
    let Some(facts) = facts() else { return };
    let world = World::build("stalled", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "who:child",
        "flood:1000000",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, true);
    let reader = held.child.stdout.take().unwrap();
    wait_for("stalled", &mut held, |_| {
        world.root.join("work/ready").exists()
    });
    let began = Instant::now();
    signal(&facts.python, "SIGTERM", held.child.id(), false);
    let output = held.finish("stalled");
    drop(reader);
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(roles(&world).get("child"), Some(&false));
    let dir = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .unwrap();
    let record = std::fs::read_to_string(dir.path().join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 143,"), "{record}");
}

/// A command that closes its own output early does not make `ws` spin while it runs.
#[cfg(target_os = "linux")]
#[test]
fn a_command_that_closes_its_output_does_not_spin() {
    let Some(_) = facts() else { return };
    let world = World::build("closed", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "sh",
        "-c",
        "exec >/dev/null 2>&1; sleep 2",
    ];
    let mut command = rust_command(&world, &args, None);
    command.env("PATH", "/usr/bin:/bin");
    let held = Held::start(command, None, false);
    std::thread::sleep(Duration::from_millis(1500));
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", held.child.id())).unwrap();
    let fields: Vec<&str> = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    let ticks: u64 = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
    let output = held.finish("closed");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    // At 100 ticks a second: well under a third of the time spent waiting.
    assert!(ticks < 40, "ws used {ticks} ticks of CPU in 1.5 s");
}

/// Started with SIGCHLD ignored (the system would reap the command at once), `ws` still
/// sees the command end, records its status, and the command inherits SIGCHLD ignored as
/// it would have.
#[cfg(target_os = "linux")]
#[test]
fn a_sigchld_ignored_at_start_does_not_lose_the_command() {
    use std::os::unix::process::CommandExt;
    let Some(_) = facts() else { return };
    let world = World::build("sigchld", "rust", &start_workload);
    let _leaving = Leaving(&world);
    // (grep, started by ws itself: a shell may reset SIGCHLD for its own waiting.)
    let args = ["runs", "start", "--", "grep", "SigIgn", "/proc/self/status"];
    let mut command = rust_command(&world, &args, None);
    command.env("PATH", "/usr/bin:/bin");
    // SAFETY: one async-signal-safe call between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGCHLD, libc::SIG_IGN);
            Ok(())
        });
    }
    let began = Instant::now();
    let output = Held::start(command, None, false).finish("sigchld");
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let out = String::from_utf8_lossy(&output.stdout);
    let mask = out
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .map(|hex| u64::from_str_radix(hex.trim(), 16).unwrap())
        .expect("the command's SigIgn");
    assert_ne!(
        mask & (1 << 16),
        0,
        "the command did not inherit SIGCHLD ignored: {out}"
    );
}

/// Windows: a command that could not be put in a job (a debug build told not to make one,
/// `WS_DEBUG_NO_JOB`) is said to be so, and an interrupt is still handled: 130, recorded,
/// and the command gone.
#[cfg(windows)]
#[test]
fn on_windows_a_command_with_no_job_is_said_and_still_interrupted() {
    let Some(_) = facts() else { return };
    let world = World::build("nojob", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let mut inner = rust_command(&world, W_READY, None);
    inner.env("WS_DEBUG_NO_JOB", "1");
    let output = in_a_console_of_its_own(&world, inner);
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(130), "{err}");
    assert!(
        err.contains("could not be put in a job of its own"),
        "{err}"
    );
    let child =
        std::fs::read_to_string(world.root.join("work").join("pids").join("child")).unwrap();
    let pid: u32 = child.split_whitespace().next().unwrap().parse().unwrap();
    assert_eq!(
        ws::records::live::ask(pid),
        ws::records::live::Live::NotThere
    );
}

/// Windows: something the command started that keeps the output open does not hold `ws`
/// after the command has ended: five seconds, said, and it is left running.
#[cfg(windows)]
#[test]
fn on_windows_a_descendant_that_keeps_the_output_does_not_hold_ws() {
    let Some(_) = facts() else { return };
    let world = World::build("held-open", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "holder:who:descendant,linger",
        "out:said\\n",
        "exit:4",
    ];
    let began = Instant::now();
    let output = Held::start(rust_command(&world, &args, None), None, false).finish("held-open");
    let took = began.elapsed();
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    assert!(
        took >= Duration::from_millis(4500) && took < Duration::from_secs(20),
        "{took:?}"
    );
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("still holds its output open"), "{err}");
    let said =
        std::fs::read_to_string(world.root.join("work").join("pids").join("descendant")).unwrap();
    let pid: u32 = said.split_whitespace().next().unwrap().parse().unwrap();
    assert_eq!(
        ws::records::live::ask(pid),
        ws::records::live::Live::There,
        "it was ended"
    );
    world.write("work/stop", "");
    let until = Instant::now() + Duration::from_secs(20);
    while ws::records::live::ask(pid) == ws::records::live::Live::There {
        assert!(
            Instant::now() < until,
            "the descendant did not end when told to"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Windows: what a benchmark left running on purpose (here hyperfine's stand-in starts it)
/// stays after `bench run` ended normally.
#[cfg(windows)]
#[test]
fn on_windows_what_a_benchmark_left_running_stays() {
    let Some(facts) = facts() else { return };
    let world = World::build("bench-left", "rust", &bench_legacy);
    let _leaving = Leaving(&world);
    workload(&world);
    world.write(
        "fake/mise.spawn",
        &format!(
            "{}\t{}\twho:descendant\tlinger\n",
            facts.python.display(),
            world.root.join("work").join("w.py").display()
        ),
    );
    // The stand-in's process inherits what it inherited (Windows passes inheritable
    // handles on), so `ws`'s output goes to files, not to pipes that would stay open.
    let mut command = rust_command(&world, &["bench", "run", "sleep 0.01"], None);
    command
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(world.root.join("out").join("bench.out")).unwrap())
        .stderr(std::fs::File::create(world.root.join("out").join("bench.err")).unwrap());
    let mut child = command.spawn().unwrap();
    let until = Instant::now() + DEADLINE;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("bench-left: not ended after {DEADLINE:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let err = std::fs::read_to_string(world.root.join("out").join("bench.err")).unwrap_or_default();
    assert_eq!(status.code(), Some(0), "{err}");
    let pids = world.root.join("work").join("pids").join("descendant");
    let until = Instant::now() + Duration::from_secs(10);
    while !pids.exists() {
        assert!(
            Instant::now() < until,
            "the descendant never said who it is"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let pid: u32 = std::fs::read_to_string(&pids)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        ws::records::live::ask(pid),
        ws::records::live::Live::There,
        "it was ended with ws"
    );
    world.write("work/stop", "");
    let until = Instant::now() + Duration::from_secs(20);
    while ws::records::live::ask(pid) == ws::records::live::Live::There {
        assert!(
            Instant::now() < until,
            "the descendant did not end when told to"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `inner` started by `wsconsole` in a console of its own with no window.
#[cfg(windows)]
fn in_a_console_of_its_own(world: &World, inner: Command) -> Output {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let console = world.stand_in("wsconsole");
    let mut outer = Command::new(console);
    outer
        .arg(world.root.join("work").join("ready"))
        .arg("30")
        .arg("--")
        .arg(inner.get_program())
        .args(inner.get_args())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(dir) = inner.get_current_dir() {
        outer.current_dir(dir);
    }
    for (name, value) in inner.get_envs() {
        match value {
            Some(value) => outer.env(name, value),
            None => outer.env_remove(name),
        };
    }
    Held::start(outer, None, false).finish("console")
}

/// Interrupted after the command has ended while the display is behind (a reader of stdout
/// that paused): what the command wrote is all logged, the record keeps its own status,
/// and nothing is said to be left running when nothing is.
#[cfg(target_os = "linux")]
#[test]
fn an_interrupt_after_the_end_while_the_display_is_behind_loses_nothing() {
    let Some(facts) = facts() else { return };
    let world = World::build("behind", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "who:child",
        "flood:1048576",
        "exit:0",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, true);
    let reader = held.child.stdout.take().unwrap();
    // The command has written everything and ended; stdout has not been read.
    let until = Instant::now() + DEADLINE;
    while roles(&world).get("child") != Some(&false) {
        assert!(Instant::now() < until, "the command did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("behind");
    drop(reader);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!err.contains("left running"), "{err}");
    assert!(err.contains("the run's log has all of it"), "{err}");
    let dir = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .unwrap();
    assert_eq!(
        std::fs::metadata(dir.path().join("output.log"))
            .unwrap()
            .len(),
        1_048_576
    );
    let record = std::fs::read_to_string(dir.path().join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 0,"), "{record}");
}

/// Interrupted after the command has ended while something it left keeps writing to the
/// output more often than the drain's quiet moment: `ws` stops within the grace from the
/// signal, says it left that running (not that the log has all of it), and does leave it.
#[cfg(target_os = "linux")]
#[test]
fn an_interrupt_after_the_end_is_bounded_while_something_keeps_writing() {
    let Some(facts) = facts() else { return };
    let world = World::build("chatty", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let chatty = std::iter::once("who:descendant".to_string())
        .chain((0..200).map(|_| "out:tick\\n,sleep:100".to_string()))
        .collect::<Vec<_>>()
        .join(",");
    let holder = format!("holder:{chatty}");
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        holder.as_str(),
        "who:child",
        "exit:0",
    ];
    let held = Held::start(rust_command(&world, &args, None), None, false);
    let until = Instant::now() + DEADLINE;
    while roles(&world).get("child") != Some(&false) {
        assert!(Instant::now() < until, "the command did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_secs(1));
    let signalled = Instant::now();
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("chatty");
    let took = signalled.elapsed();
    assert!(
        took < Duration::from_millis(7500),
        "{took:?}: something that keeps writing held ws after the signal"
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("left it running"), "{err}");
    assert!(!err.contains("the run's log has all of it"), "{err}");
    assert_eq!(roles(&world).get("descendant"), Some(&true), "it was ended");
}

/// Interrupted while the command runs and the display is behind: what `ws` had already
/// read from the command (the display's ten pieces, the eight waiting to be logged and
/// the one the reader holds) is all in the log. The test's own stdout pipe is shrunk to
/// one page and never read, and each piece is written on its own, so each read is one
/// piece: the count is exact.
#[cfg(target_os = "linux")]
#[test]
fn an_interrupt_while_the_display_is_behind_keeps_what_was_read() {
    use std::os::fd::AsRawFd;
    const PIECE: usize = 4096;
    const PIECES: usize = 19;
    let Some(facts) = facts() else { return };
    let world = World::build("read-ahead", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let mut args = vec![
        "runs".to_string(),
        "start".into(),
        "--".into(),
        "<PY>".into(),
        "<W>".into(),
        "on-int:polite".into(),
        "who:child".into(),
    ];
    for _ in 0..PIECES {
        args.push(format!("flood:{PIECE}"));
        args.push("sleep:30".into());
    }
    args.extend(["ready".into(), "linger".into()]);
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let mut held = Held::start(rust_command(&world, &args, None), None, true);
    let reader = held.child.stdout.take().unwrap();
    // SAFETY: a pipe this test owns; F_SETPIPE_SZ takes and returns an int.
    let size = unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_SETPIPE_SZ, PIECE as libc::c_int) };
    assert_eq!(
        size, PIECE as libc::c_int,
        "the test's pipe could not be made one page: this case is not covered here"
    );
    let until = Instant::now() + DEADLINE;
    while !world.root.join("work/ready").exists() {
        assert!(
            Instant::now() < until,
            "the command did not write its pieces"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("read-ahead");
    drop(reader);
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    let dir = std::fs::read_dir(world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .next()
        .unwrap();
    let log = std::fs::read(dir.path().join("output.log")).unwrap();
    let mut expected = b"0123456789abcdef".repeat(PIECE / 16 * PIECES);
    // What it wrote in its grace, after the signal, is logged as well.
    expected.extend_from_slice(b"interrupted\n");
    assert_eq!(log, expected, "{} bytes logged", log.len());
    let record = std::fs::read_to_string(dir.path().join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 130,"), "{record}");
}

// --- the owner's decisions on #237: the grace logged, SIGHUP, failures said -------------------

#[cfg(target_os = "linux")]
/// The record directories of `kind`, oldest first.
fn records_in(world: &World, kind: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(world.root.join("state").join(kind))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs
}

#[cfg(target_os = "linux")]
/// The pid a workload's role said it has.
fn pid_of_role(world: &World, role: &str) -> u32 {
    let said = std::fs::read_to_string(world.root.join("work/pids").join(role)).unwrap();
    said.split_whitespace().next().unwrap().parse().unwrap()
}

#[cfg(target_os = "linux")]
const SAID: usize = 45; // "ws runs: <id>\n"

/// What the command writes in its grace after a signal (its cleanup) is logged as it comes,
/// and not shown, until it ends: the whole of it (the owner's decision on #237).
#[cfg(target_os = "linux")]
#[test]
fn what_the_command_writes_in_its_grace_is_logged_and_not_shown() {
    let Some(facts) = facts() else { return };
    let world = World::build("cleanup", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-int:cleanup",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, false);
    wait_for("cleanup", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    let signalled = Instant::now();
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("cleanup");
    let took = signalled.elapsed();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(
        out.ends_with("started\n"),
        "shown after the signal: {out:?}"
    );
    let dir = &records_in(&world, "runs")[0];
    assert_eq!(
        std::fs::read(dir.join("output.log")).unwrap(),
        b"started\ncleaning 1\ncleaning 2\ncleaned\n"
    );
    let record = std::fs::read_to_string(dir.join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 130,"), "{record}");
    assert_eq!(roles(&world).get("child"), Some(&false));
}

/// A descendant in the command's group that ignores the signal and keeps writing: what it
/// writes in the grace is logged, it is killed when the grace is over (never later: more
/// output does not extend it), and the run ends.
#[cfg(target_os = "linux")]
#[test]
fn a_descendant_that_keeps_writing_is_ended_with_the_grace_and_its_words_kept() {
    let Some(facts) = facts() else { return };
    let world = World::build("chatty-group", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-int:polite",
        "holder:on-int:deaf,who:descendant,chatter:50",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, false);
    wait_for("chatty-group", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    let signalled = Instant::now();
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("chatty-group");
    let took = signalled.elapsed();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(
        took >= Duration::from_millis(4500) && took < Duration::from_millis(7500),
        "{took:?}"
    );
    assert_eq!(
        roles(&world).get("descendant"),
        Some(&false),
        "it was not ended"
    );
    let log = std::fs::read_to_string(records_in(&world, "runs")[0].join("output.log")).unwrap();
    let after = log
        .split_once("interrupted\n")
        .map_or(0, |(_, after)| after.matches("tick").count());
    let shown = String::from_utf8_lossy(&output.stdout)
        .matches("tick")
        .count();
    assert!(after >= 20, "{after} ticks logged after the signal:\n{log}");
    assert!(
        log.matches("tick").count() >= shown + 20,
        "what came after the signal was shown"
    );
}

/// Something beyond the command's process group (a session of its own) that keeps its
/// output open and keeps writing does not hold `ws` past the grace: `ws` says the output
/// was incomplete, and leaves that process running (it is not the command's group's).
#[cfg(target_os = "linux")]
#[test]
fn something_beyond_the_group_that_keeps_writing_does_not_hold_ws_past_the_grace() {
    let Some(facts) = facts() else { return };
    let world = World::build("chatty-escapee", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-int:polite",
        "escaped:who:escapee,chatter:50",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, false);
    wait_for("chatty-escapee", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    let signalled = Instant::now();
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("chatty-escapee");
    let took = signalled.elapsed();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(
        took >= Duration::from_millis(4500) && took < Duration::from_millis(7500),
        "{took:?}"
    );
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains(
            "the run's log is incomplete: something beyond the command's process group still \
             held its output open"
        ),
        "{err}"
    );
    assert_eq!(roles(&world).get("child"), Some(&false));
    assert_eq!(roles(&world).get("escapee"), Some(&true), "it was ended");
    let log = std::fs::read_to_string(records_in(&world, "runs")[0].join("output.log")).unwrap();
    assert!(log.contains("interrupted\n"), "{log}");
    // Said in the record as well, so `show` says the log is short.
    let record =
        std::fs::read_to_string(records_in(&world, "runs")[0].join("record.json")).unwrap();
    assert!(
        record.contains("\"error\": \"the run's log is incomplete: something beyond"),
        "{record}"
    );
}

/// Reading the command's output fails (a failure made up in a debug build): that is said
/// as a failure, never as a complete log; the command, still running, is stopped as for
/// a log that cannot be written; `ws` returns 1.
#[cfg(target_os = "linux")]
#[test]
fn a_failed_read_of_the_output_is_a_failure_and_stops_the_command() {
    let Some(_) = facts() else { return };
    let world = World::build("read-fails", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "who:child",
        "out:first\\n",
        "ready",
        "linger",
    ];
    let mut command = rust_command(&world, &args, None);
    command.env("WS_DEBUG_FAIL_READING_AFTER", "1");
    let output = Held::start(command, None, false).finish("read-fails");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("the command's output could not be read (a failure made up for a test"),
        "{err}"
    );
    let dir = &records_in(&world, "runs")[0];
    assert_eq!(std::fs::read(dir.join("output.log")).unwrap(), b"first\n");
    let record = std::fs::read_to_string(dir.join("record.json")).unwrap();
    assert!(
        record.contains("the run's log has what was read before; the command was stopped"),
        "{record}"
    );
    assert!(record.contains("\"exit_code\": -15,"), "{record}");
    assert_eq!(roles(&world).get("child"), Some(&false));
}

/// SIGHUP (the terminal went away) is handled as SIGINT and SIGTERM are: passed to the
/// command's group, its last words logged, recorded and returned as 129.
#[cfg(target_os = "linux")]
#[test]
fn a_hangup_is_passed_on_recorded_and_returned_as_129() {
    let Some(facts) = facts() else { return };
    let world = World::build("hangup", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-hup:polite",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, false);
    wait_for("hangup", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    let signalled = Instant::now();
    signal(&facts.python, "SIGHUP", held.child.id(), false);
    let output = held.finish("hangup");
    assert!(signalled.elapsed() < Duration::from_secs(3));
    assert_eq!(output.status.code(), Some(129), "{output:?}");
    let dir = &records_in(&world, "runs")[0];
    assert_eq!(
        std::fs::read(dir.join("output.log")).unwrap(),
        b"started\nhung up\n"
    );
    let record = std::fs::read_to_string(dir.join("record.json")).unwrap();
    assert!(
        record.contains("\"status\": \"finished\",\n  \"exit_code\": 129,"),
        "{record}"
    );
    assert_eq!(roles(&world).get("child"), Some(&false));
}

/// The first signal decides the end, and its grace is not begun again: a SIGTERM after a
/// SIGHUP is not passed on (the command would end at once by it), the command, deaf to
/// SIGHUP, is killed five seconds after the first, and the run is 129.
#[cfg(target_os = "linux")]
#[test]
fn a_hangup_then_a_terminate_keep_the_first_and_its_grace() {
    let Some(facts) = facts() else { return };
    let world = World::build("hup-term", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-hup:deaf",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, false);
    wait_for("hup-term", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    let first = Instant::now();
    signal(&facts.python, "SIGHUP", held.child.id(), false);
    std::thread::sleep(Duration::from_millis(2500));
    signal(&facts.python, "SIGTERM", held.child.id(), false);
    let output = held.finish("hup-term");
    let took = first.elapsed();
    assert_eq!(output.status.code(), Some(129), "{output:?}");
    assert!(
        took >= Duration::from_millis(4500),
        "{took:?}: the second signal was passed on"
    );
    assert!(
        took < Duration::from_millis(7500),
        "{took:?}: the grace began again"
    );
    let record =
        std::fs::read_to_string(records_in(&world, "runs")[0].join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 129,"), "{record}");
    assert_eq!(roles(&world).get("child"), Some(&false));
}

/// A SIGHUP that was ignored when `ws` started (`nohup`) stays ignored: `ws` does not catch
/// it, the command inherits it ignored, and a hangup changes nothing.
#[cfg(target_os = "linux")]
#[test]
fn a_hangup_ignored_at_the_start_stays_ignored() {
    let Some(facts) = facts() else { return };
    let world = World::build("nohup", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "who:child",
        "out:started\\n",
        "ready",
        "linger",
    ];
    let mut command = rust_command(&world, &args, None);
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: one async-signal-safe call between fork and exec, in the test's child.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                Ok(())
            });
        }
    }
    let mut held = Held::start(command, None, false);
    wait_for("nohup", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    let status =
        std::fs::read_to_string(format!("/proc/{}/status", pid_of_role(&world, "child"))).unwrap();
    let ignored = status
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok())
        .unwrap();
    assert_eq!(
        ignored & 1,
        1,
        "the command does not ignore SIGHUP: {ignored:x}"
    );
    signal(&facts.python, "SIGHUP", held.child.id(), false);
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        held.child.try_wait().unwrap().is_none(),
        "ws ended by the hangup"
    );
    assert_eq!(roles(&world).get("child"), Some(&true));
    world.write("work/stop", "");
    let output = held.finish("nohup");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let record =
        std::fs::read_to_string(records_in(&world, "runs")[0].join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 0,"), "{record}");
}

#[cfg(target_os = "linux")]
fn rerun_hangup(world: &World) {
    start_workload(world);
    seed(
        world,
        "runs",
        1,
        &[(
            "argv",
            "[\n    \"<PYJSON>\",\n    \"<ROOTJSON>/work/w.py\",\n    \"on-hup:polite\",\n    \"out:started\\\\n\",\n    \"who:child\",\n    \"ready\",\n    \"linger\"\n  ]",
        )],
    );
}

/// A rerun is supervised as a start is: a hangup is 129.
#[cfg(target_os = "linux")]
#[test]
fn a_rerun_handles_a_hangup_as_a_start_does() {
    let Some(facts) = facts() else { return };
    let world = World::build("rerun-hup", "rust", &rerun_hangup);
    let _leaving = Leaving(&world);
    let mut held = Held::start(
        rust_command(&world, &["runs", "rerun", "latest"], None),
        None,
        false,
    );
    wait_for("rerun-hup", &mut held, |held| {
        world.root.join("work/ready").exists() && held.printed() >= SAID + 8
    });
    signal(&facts.python, "SIGHUP", held.child.id(), false);
    let output = held.finish("rerun-hup");
    assert_eq!(output.status.code(), Some(129), "{output:?}");
    let dirs = records_in(&world, "runs");
    assert_eq!(dirs.len(), 2);
    let record = std::fs::read_to_string(dirs[1].join("record.json")).unwrap();
    assert!(record.contains("\"exit_code\": 129,"), "{record}");
    assert_eq!(
        std::fs::read(dirs[1].join("output.log")).unwrap(),
        b"started\nhung up\n"
    );
}

/// `bench run`: a hangup goes to hyperfine (by its pid), and the run is 129; what hyperfine
/// started is said to be its own to end (the documented limit).
#[cfg(target_os = "linux")]
#[test]
fn a_bench_run_handles_a_hangup() {
    let Some(facts) = facts() else { return };
    let world = World::build("bench-hup", "rust", &bench_slow);
    let _leaving = Leaving(&world);
    let mut held = Held::start(
        rust_command(&world, &["bench", "run", "sleep 0.01"], None),
        None,
        false,
    );
    wait_for("bench-hup", &mut held, |_| {
        world.root.join("fake/mise.calls").exists()
    });
    let signalled = Instant::now();
    signal(&facts.python, "SIGHUP", held.child.id(), false);
    let output = held.finish("bench-hup");
    assert!(signalled.elapsed() < Duration::from_secs(4));
    assert_eq!(output.status.code(), Some(129), "{output:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("the signal went to hyperfine"), "{err}");
    let record =
        std::fs::read_to_string(records_in(&world, "bench")[0].join("record.json")).unwrap();
    assert!(
        record.contains("\"status\": \"finished\",\n  \"exit_code\": 129,"),
        "{record}"
    );
}

#[cfg(target_os = "linux")]
fn incomplete_newest(world: &World) {
    start_workload(world);
    seed(
        world,
        "runs",
        1,
        &[(
            "argv",
            "[\n    \"<PYJSON>\",\n    \"<ROOTJSON>/work/w.py\",\n    \"who:older\",\n    \"out:the older record ran\\\\n\"\n  ]",
        )],
    );
    // Made, never saved: newer than the record, with a record's name.
    std::fs::create_dir_all(world.root.join("state/runs").join(id(2))).unwrap();
    private(&world.root.join("state/runs"));
}

/// The newest record cannot be established (made and never saved, or not to be looked
/// at): `rerun latest` refuses, and never runs an older record in its place; a store that
/// cannot be listed is said to be so, never taken for an empty one.
#[cfg(target_os = "linux")]
#[test]
fn rerun_latest_never_runs_an_older_record_for_a_newest_it_cannot_establish() {
    let Some(_) = facts() else { return };
    // SAFETY: a plain query.
    assert_ne!(
        unsafe { libc::geteuid() },
        0,
        "these cases need a user that permissions apply to: not covered as root"
    );
    let world = World::build("newest", "rust", &incomplete_newest);
    let _leaving = Leaving(&world);
    let run =
        |args: &[&str]| Held::start(rust_command(&world, args, None), None, false).finish("newest");
    let refused = run(&["runs", "rerun", "latest"]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let err = String::from_utf8_lossy(&refused.stderr);
    assert!(
        err.contains(&format!("the runs record {} is incomplete", id(2)))
            && err.contains("nothing was started"),
        "{err}"
    );
    assert_eq!(records_in(&world, "runs").len(), 2, "a record was made");
    assert!(roles(&world).is_empty(), "something was started");
    // What is only read passes it over, as the Python did.
    let shown = run(&["runs", "show", "latest"]);
    assert!(
        String::from_utf8_lossy(&shown.stdout).starts_with(&id(1)),
        "{shown:?}"
    );
    // The newest record's file cannot be looked at: said by a listing, refused by name.
    let newest = world.root.join("state/runs").join(id(2));
    std::fs::write(newest.join("record.json"), "{}").unwrap();
    mode(&newest, 0o000);
    let listed = run(&["runs", "list"]);
    mode(&newest, 0o700);
    assert!(
        String::from_utf8_lossy(&listed.stderr).contains(&format!(
            "passed over the runs record {}: its record.json cannot be looked at ([Errno 13]",
            id(2)
        )),
        "{listed:?}"
    );
    // The store cannot be listed: never "no records", never an older one run.
    let store = world.root.join("state/runs");
    mode(&store, 0o000);
    let listed = run(&["runs", "list"]);
    let rerun = run(&["runs", "rerun", "latest"]);
    mode(&store, 0o700);
    assert_eq!(listed.status.code(), Some(1), "{listed:?}");
    assert!(
        String::from_utf8_lossy(&listed.stderr)
            .contains("ws: the runs records cannot be listed: [Errno 13] Permission denied"),
        "{listed:?}"
    );
    assert_eq!(rerun.status.code(), Some(1), "{rerun:?}");
    assert!(
        String::from_utf8_lossy(&rerun.stderr).contains("cannot be listed"),
        "{rerun:?}"
    );
    assert!(roles(&world).is_empty(), "something was started");
}

#[cfg(target_os = "linux")]
fn benches_unfinished(world: &World) {
    base(world);
    // 1: hyperfine exited 0 and left no result.
    seed(world, "bench", 1, &[("result", "<absent>")]);
    // 2: a result beside a failed end.
    seed(world, "bench", 2, &[("exit_code", "1")]);
    // 3: a result beside an unfinished one.
    seed(
        world,
        "bench",
        3,
        &[("status", "\"running\""), ("exit_code", "<absent>")],
    );
    // 4: as it should be.
    seed(world, "bench", 4, &[]);
    // 5 and 6: a baseline whose mean is too small for a percentage.
    seed(
        world,
        "bench",
        5,
        &[(
            "result",
            "{\n    \"command\": \"sleep 0.01\",\n    \"mean\": 5e-324,\n    \"stddev\": 0.0\n  }",
        )],
    );
    seed(world, "bench", 6, &[]);
}

/// hyperfine's 0 is no measurement: a benchmark without a usable result is said to have
/// none, never shown or compared as if it had one; a record holding a result beside a
/// failed or unfinished end is refused by `compare`; a percentage that comes out not
/// finite is not given as one.
#[cfg(target_os = "linux")]
#[test]
fn a_benchmark_without_a_usable_result_is_never_shown_or_compared_as_one() {
    let Some(_) = facts() else { return };
    let world = World::build("bench-unfinished", "rust", &benches_unfinished);
    let _leaving = Leaving(&world);
    let run = |args: &[&str]| {
        Held::start(rust_command(&world, args, None), None, false).finish("bench-unfinished")
    };
    let listed = run(&["bench", "list"]);
    let out = String::from_utf8_lossy(&listed.stdout);
    assert!(
        out.contains(&format!("{}  exit=0 (no usable result)  ", id(1))),
        "{out}"
    );
    for (baseline, said) in [(2, "exit_code 1,"), (3, "status running,")] {
        let refused = run(&["bench", "compare", &id(baseline), &id(4)]);
        assert_eq!(refused.status.code(), Some(2), "{refused:?}");
        let err = String::from_utf8_lossy(&refused.stderr);
        assert!(
            err.contains(&format!(
                "{}: its record holds a result but says ",
                id(baseline)
            )) && err.contains(said)
                && err.contains("nothing was compared"),
            "{err}"
        );
        assert!(refused.stdout.is_empty(), "{refused:?}");
    }
    let compared = run(&["bench", "compare", &id(5), &id(6)]);
    assert_eq!(compared.status.code(), Some(0), "{compared:?}");
    let out = String::from_utf8_lossy(&compared.stdout);
    assert!(
        out.contains("Mean elapsed time: the change cannot be given as a percentage"),
        "{out}"
    );
    assert!(!out.contains("inf%") && !out.contains("NaN"), "{out}");
}

/// Whether the process a role names is still running: the same pid and start time, and,
/// where `/proc` shows it as `Z`, a thread of it left (`Threads:` above 1).
#[cfg(target_os = "linux")]
fn still_running(world: &World, role: &str) -> (bool, String) {
    let said = std::fs::read_to_string(world.root.join("work/pids").join(role)).unwrap();
    let mut words = said.split_whitespace();
    let (pid, start) = (words.next().unwrap(), words.next().unwrap());
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return (false, "gone".into());
    };
    let rest = stat.rsplit_once(')').unwrap().1.to_string();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    if fields[19] != start {
        return (false, "another process now".into());
    }
    let state = fields[0].to_string();
    if state != "Z" && state != "X" {
        return (true, state);
    }
    let threads = std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("Threads:"))
                .and_then(|n| n.trim().parse::<u64>().ok())
        })
        .unwrap_or(0);
    (threads > 1, format!("{state} with {threads} thread(s)"))
}

/// A member of the command's group whose first thread has ended while another runs shows
/// as `Z` in `/proc`; it is not taken for gone: `ws` waits out the grace and kills the
/// group, and only then is the run over.
#[cfg(target_os = "linux")]
#[test]
fn a_member_whose_first_thread_ended_is_not_taken_for_gone() {
    let Some(facts) = facts() else { return };
    let world = World::build("zleader", "rust", &start_workload);
    let _leaving = Leaving(&world);
    let args = [
        "runs",
        "start",
        "--",
        "<PY>",
        "<W>",
        "on-int:polite",
        "holder:on-int:deaf,who:zl,zleader:20",
        "out:started\\n",
        "who:child",
        "ready",
        "linger",
    ];
    let mut held = Held::start(rust_command(&world, &args, None), None, false);
    wait_for("zleader", &mut held, |held| {
        world.root.join("work/ready").exists()
            && held.printed() >= SAID + 8
            && still_running(&world, "zl").1.starts_with('Z')
    });
    let (running, how) = still_running(&world, "zl");
    assert!(
        running,
        "the member is not running before the signal: {how}"
    );
    let signalled = Instant::now();
    signal(&facts.python, "SIGINT", held.child.id(), false);
    let output = held.finish("zleader");
    let took = signalled.elapsed();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(
        took >= Duration::from_millis(4500) && took < Duration::from_millis(7500),
        "{took:?}: the member was taken for gone"
    );
    let (running, how) = still_running(&world, "zl");
    assert!(!running, "the member outlived the kill: {how}");
}
