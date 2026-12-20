//! What `ws resume` did, on record (stage 2.6b, step 0), and the native `resume` (stage
//! 2.6b, 0.1.19) held to it.
//!
//! **What was observed.** `resume` was the Python's (`scripts/ws/wslib/resume.py`, removed
//! at stage 2.6c), and a person reached it through the ws binary, which forwarded it. So
//! each record was made by starting the ws binary this tree then built (its release inputs
//! those of the released 0.1.18) in a closed world (`support/worlds.rs`), which forwarded
//! `resume` to the world's own copy of the Python, as it did on a host. Where `resume` opened
//! a workspace it handed `ws open` back to that same binary (`core.owned`), which opened
//! natively: what the binary was asked, and what it did with the world's stand-ins, is part
//! of the record. A few cases started the Python by itself, with no binary behind it
//! (`through: the Python alone`).
//!
//! **The Python is gone** (stage 2.6c). From 0.1.19 to 2.6c the Python was started again at
//! each run, as the released 0.1.18 started it when it forwarded `resume` (or through the
//! released 0.1.18 itself), and held to its records byte for byte
//! (`resume_does_as_its_records_say`); the parser record was asked of its parser again
//! (`the_parser_record_is_what_the_python_says`). Both went with the Python, and with them
//! the way to write the records: what they guarded (the records are the Python's, unchanged)
//! is the digest (`the_records_are_the_ones_the_python_wrote`). The binary is held to every
//! record as before.
//!
//! **The binary** (`the_binary_does_as_the_records_say`): every case is run again natively
//! in a world of its own and held to its record (`as_held`, whose few rules are each the
//! absence of the hand-over or the numbered picker), or, where the record is marked as a
//! departure, transitional or changed by a later decision of the owner's, to an assertion
//! of the decision (`native_check`). The `unverified` key every `--json` row gains (L4) is
//! checked and set aside (`as_recorded`). What no record shows is held by native tests of
//! their own at the end of this file. On Windows the Python's text streams wrote `\r\n`,
//! which the Windows records hold written out (`exact()`); `resume` writes its own lines the
//! same way, and the assertions read both through `decoded`.
//!
//! **The worlds.** The world's PATH holds its stand-ins and nothing of the machine's: `git`,
//! `zoxide`, `mise`, `fzf`, `hc`, `zellij`, `pueue`, `wezterm` and the editor are `wsfake`
//! (which records its arguments, escaped, the directory it was started in, the named
//! variables and whether the hand-off variables reached it) or absent. The guard
//! (`World::refuse_unless_isolated`, unchanged) refuses to start `resume` from any world
//! that could reach the machine's programs, home, state or sessions, whether this tree's
//! binary runs it, the Python is started as a forwarding binary started it, or the Python
//! runs alone (the Python that remains, `ws.py`, hands `resume` to a binary, and the guard
//! holds for each of those command lines all the same); on top of it, for this suite, the
//! terminal's `COLUMNS` and `LINES` and
//! herdr-core's `HC_*` variables are not inherited, and on Windows a case refuses to start
//! if a program it could start would be found in the starting program's directory or the
//! system's, which are searched before `PATH`. The binary asks about a running record's
//! pid itself: only the test's own process, or (Linux) a number above `PID_MAX_LIMIT`, is
//! allowed in a world it reads (`refuse_an_unowned_liveness_question`). No real session,
//! terminal, picker, editor, registry, note or record of the machine's is touched.
//!
//! **The observation seam** (`support/resume_seam.py`, removed with the Python at stage
//! 2.6c), only for the cases that needed it: the binary was told to start it in place of
//! `ws.py` (`WS_FORWARD_SCRIPT`), and it ran the Python's own entry point after setting up
//! at most these: a person at a terminal (the Python's one question "is a person there?");
//! its liveness question (`os.kill(pid, 0)` on Unix, `tasklist /FI "PID eq <pid>"` on
//! Windows) watched, default-deny: the test's own process was asked of the system, a listed
//! pid was answered by the test (simulated, and said so), and any other pid was refused
//! unasked and failed the test; and steps made to the world between the picker's answer and
//! its use (a directory moved away or replaced). Its sections of a record (what it answered
//! or did, what was handed to the binary) are as they were observed. Natively the picker's
//! stand-in makes the same steps (`natively`), and a person is the debug build's
//! `WS_DEBUG_TTY`.
//!
//! **What a record holds** (`fixtures/phase2/resume_reference/<case>.snap`, and
//! `.windows.snap` on Windows): the exit status, stdout and stderr as bytes, each
//! stand-in's calls, the picker's rows, what the seam answered or did, the shell hand-back
//! file (`WS_OUT`), and every file written, changed or removed with its Unix mode. Hidden,
//! and only these: the world's own path (`<ROOT>`); the interpreter's own lines of a
//! traceback; the test's pid (`<LIVE>`); the six digits that end a session name, only where
//! they are the hash of a directory of the world (`-<digits>`); and a time written by this
//! run (`<now, UTC to the second>`), only in the Python's form and within two days of now.
//!
//! **Marks.** A record of a historical behaviour an owner's decision departs from says so
//! (`not a native requirement:`, with the decision), as does one whose behaviour the owner
//! decided to keep (`kept, decided by the owner`) and one that shows the transitional double
//! resolution of stage 2.4c (`transitional:`), which is not a native requirement: natively
//! the selected project passes directly into the validated open (M3). The questions these
//! records raised were decided by the owner on 2026-12-16 (plan, section Q); only the marks
//! changed, never what was observed. Every `--json` record differs natively by approved
//! changes said once here and not in each record: one added key in each row (`unverified`,
//! L4) and `dirty` null where git's answer is unknown (5).
//!
//! The records were written only by `WS_BLESS_RESUME_REFERENCE=1`, from the Python, for the
//! OS it ran on (Windows ones on a Windows runner), and frozen by a digest once written
//! (`the_records_are_the_ones_the_python_wrote`). The parser record
//! (`fixtures/phase2/resume_args.json`, written by `support/resume_args.py`, removed at
//! 2.6c) is held the same way. Nothing writes either any more, and each record still begins
//! with the lines its case says (`every_record_has_its_case`).

#[path = "support/transcript.rs"]
mod transcript;
#[path = "support/worlds.rs"]
mod worlds;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use transcript::{Held, exact, mode_words, settle_interpreter};
use worlds::{Content, World};

#[derive(Clone, Copy, PartialEq)]
enum On {
    Both,
    /// Unix permissions, links, or a path that is not UTF-8.
    Unix,
    /// herdr-core and zellij (the Python asks neither on Windows), an argument that is not
    /// Unicode.
    Linux,
    Windows,
}

/// What is started.
#[derive(Clone, Copy, PartialEq)]
enum Through {
    /// The ws binary of this tree, which forwards `resume` to the world's Python (and is
    /// handed `open` back).
    Binary,
    /// The Python by itself (`ws.py`), with no ws binary behind it.
    Python,
}

struct Case {
    name: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    on: On,
    through: Through,
    /// Commands run afterwards in the same world, each recorded after the first.
    then: &'static [&'static [&'static str]],
    /// What the record shows.
    note: &'static str,
    /// Where it is a historical behaviour an owner's decision departs from.
    departs: &'static str,
    /// Where it is a behaviour the owner decided to keep (2026-12-16): a requirement.
    decided: &'static str,
    /// Where it shows stage 2.4c's double resolution of a picked row.
    transitional: &'static str,
    /// Where what the Python does depends on its version: why, and the record is compared
    /// only under the hosts' pinned Python (3.14), which wrote it.
    pinned: &'static str,
}

const fn case(name: &'static str, args: &'static [&'static str], setup: fn(&World)) -> Case {
    Case {
        name,
        args,
        setup,
        on: On::Both,
        through: Through::Binary,
        then: &[],
        note: "",
        departs: "",
        decided: "",
        transitional: "",
        pinned: "",
    }
}

impl Case {
    const fn on(mut self, on: On) -> Case {
        self.on = on;
        self
    }
    const fn alone(mut self) -> Case {
        self.through = Through::Python;
        self
    }
    const fn then(mut self, then: &'static [&'static [&'static str]]) -> Case {
        self.then = then;
        self
    }
    const fn note(mut self, note: &'static str) -> Case {
        self.note = note;
        self
    }
    const fn departs(mut self, departs: &'static str) -> Case {
        self.departs = departs;
        self
    }
    const fn decided(mut self, decided: &'static str) -> Case {
        self.decided = decided;
        self
    }
    const fn pinned(mut self, pinned: &'static str) -> Case {
        self.pinned = pinned;
        self
    }
    const fn transitional(mut self, transitional: &'static str) -> Case {
        self.transitional = transitional;
        self
    }
}

// --- what the machine is, asked once ------------------------------------------------------

fn python() -> Option<&'static Path> {
    static PYTHON: OnceLock<Option<PathBuf>> = OnceLock::new();
    PYTHON.get_or_init(worlds::python).as_deref()
}

/// `platform.node()`: the host name the Python writes in a record and compares with.
fn host() -> &'static str {
    static HOST: OnceLock<String> = OnceLock::new();
    HOST.get_or_init(|| {
        let asked = Command::new(python().expect("a Python"))
            .args(["-I", "-c", "import platform; print(platform.node())"])
            .output()
            .expect("the Python starts");
        String::from_utf8_lossy(&asked.stdout).trim().to_string()
    })
}

// --- fixtures -----------------------------------------------------------------------------

/// Add a line to what a case sets for the programs it starts (`NAME=value`).
fn env(world: &World, line: &str) {
    let file = world.root.join("env");
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    text.push_str(line);
    text.push('\n');
    std::fs::write(file, text).unwrap();
}

/// A path under the world as the Python writes it (`str(Path)`).
fn native(world: &World, under: &str) -> String {
    let root = world.root.display().to_string();
    if under.is_empty() {
        root
    } else if cfg!(windows) {
        format!("{root}\\{}", under.replace('/', "\\"))
    } else {
        format!("{root}/{under}")
    }
}

/// The same, as a JSON string (quoted, backslashes doubled).
fn json_path(world: &World, under: &str) -> String {
    format!("\"{}\"", native(world, under).replace('\\', "\\\\"))
}

/// The session name of the directory at `under` with this label, as the binary makes it
/// (held equal to the Python's elsewhere: `tests/open.rs`).
fn session(world: &World, under: &str, label: &str) -> String {
    ws::workspace::identity::session_name(&world.root.join(under), OsStr::new(label)).unwrap()
}

fn mkdir(world: &World, under: &str) {
    std::fs::create_dir_all(world.root.join(under)).unwrap();
}

/// Nothing of the machine's on PATH; every stand-in records where it was started, its
/// arguments escaped, the variables an opening hands on and whether the hand-off variables
/// reached it; `git` answers as a clean checkout; commands run from a plain directory.
fn base(world: &World) {
    world.write("only-world-path", "");
    env(world, "WSFAKE_RECORD_CWD=1");
    env(world, "WSFAKE_ESCAPE=1");
    env(world, "WSFAKE_RECORD_ENV=NO_COLOR,EDITOR,VISUAL");
    env(
        world,
        "WSFAKE_RECORD_PRESENCE=WS_SELF,WS_NATIVE,WS_DISPATCH_DEPTH",
    );
    world.stand_in("git");
    world.stand_in("ws-test-editor");
    mkdir(world, "home/work");
    world.write("cwd", "home/work\n");
}

/// `main`'s linked worktree `name` at `wt`, on `branch`, as git lays one out.
fn linked_worktree(world: &World, main: &str, wt: &str, name: &str, branch: &str) {
    mkdir(world, wt);
    world.write(
        &format!("{main}/.git/worktrees/{name}/gitdir"),
        &format!("{}\n", native(world, &format!("{wt}/.git"))),
    );
    world.write(
        &format!("{main}/.git/worktrees/{name}/HEAD"),
        &format!("ref: refs/heads/{branch}\n"),
    );
    world.write(
        &format!("{wt}/.git"),
        &format!(
            "gitdir: {}\n",
            native(world, &format!("{main}/.git/worktrees/{name}"))
        ),
    );
}

/// The registry, as the Python writes it, with these entries (name, directory, opened).
fn registry(world: &World, entries: &[(&str, &str, &str)]) {
    let body: Vec<String> = entries
        .iter()
        .map(|(name, under, opened)| {
            format!(
                "  \"{name}\": {{\n   \"path\": {},\n   \"opened\": \"{opened}\"\n  }}",
                json_path(world, under)
            )
        })
        .collect();
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\n \"version\": 1,\n \"workspaces\": {{\n{}\n }}\n}}\n",
            body.join(",\n")
        ),
    );
}

/// What zoxide remembers (score, directory under the world).
fn zoxide(world: &World, entries: &[(&str, &str)]) {
    let lines: Vec<String> = entries
        .iter()
        .map(|(score, under)| format!("{score:>6} {}\n", native(world, under)))
        .collect();
    world.write("fake/zoxide.stdout", &lines.concat());
}

/// `git -C <directory> status --porcelain` answers as these rules say (directory under the
/// world, what it prints on stdout and on stderr, its status, milliseconds it takes); anything
/// else is clean.
fn git(world: &World, rules: &[(&str, &str, &str, i32, u32)]) {
    let mut text = String::new();
    for (n, (under, prints, says, status, wait)) in rules.iter().enumerate() {
        world.write(&format!("fake/git-{n}.out"), prints);
        world.write(&format!("fake/git-{n}.err"), says);
        text.push_str(&format!(
            "{} status\tgit-{n}.out\t{status}\tgit-{n}.err\t{wait}\n",
            native(world, under)
        ));
    }
    world.write("fake/git.rules", &text);
}

fn note(world: &World, under: &str, label: &str, bytes: &[u8]) {
    let file = world
        .root
        .join("state/notes")
        .join(format!("{}.txt", session(world, under, label)));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
}

fn run_id(n: u32) -> String {
    format!("202503{n:02}-080000-000000-aaaaaaaa{n:04}")
}

/// A run record as the Python and 0.1.17 write one (two spaces, the members in their
/// order), its directory `cwd` (a JSON value), some members given another JSON value, left
/// out (`<absent>`) or added at the end. `<LIVE>` is the test's own pid.
fn record(world: &World, n: u32, cwd: &str, over: &[(&str, &str)]) {
    let id = run_id(n);
    let mut members: Vec<(&str, String)> = vec![
        ("cwd", cwd.to_string()),
        ("host", format!("\"{}\"", host().replace('\\', "\\\\"))),
        (
            "platform",
            "\"Linux-6.6-x86_64-with-glibc2.34\"".to_string(),
        ),
        (
            "revision",
            "\"0123456789abcdef0123456789abcdef01234567\"".to_string(),
        ),
        ("branch", "\"main\"".to_string()),
        ("dirty", "false".to_string()),
        ("started", format!("\"2025-03-{n:02}T08:00:00+00:00\"")),
        ("id", format!("\"{id}\"")),
        ("argv", "[\n    \"job\"\n  ]".to_string()),
        ("label", "\"\"".to_string()),
        ("pid", "4242".to_string()),
        ("status", "\"finished\"".to_string()),
        ("exit_code", "0".to_string()),
        ("duration", "125.5".to_string()),
        ("ended", format!("\"2025-03-{n:02}T08:02:05+00:00\"")),
    ];
    for (name, value) in over {
        match members.iter_mut().find(|(member, _)| *member == *name) {
            Some(member) => member.1 = value.to_string(),
            None => members.push((*name, value.to_string())),
        }
    }
    let lines: Vec<String> = members
        .iter()
        .filter(|(_, value)| value != "<absent>")
        .map(|(name, value)| {
            format!(
                "  \"{name}\": {}",
                value.replace("<LIVE>", &std::process::id().to_string())
            )
        })
        .collect();
    let dir = world.root.join("state/runs").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("record.json"),
        format!("{{\n{}\n}}\n", lines.join(",\n")),
    )
    .unwrap();
}

const RUNNING: &[(&str, &str)] = &[
    ("status", "\"running\""),
    ("exit_code", "<absent>"),
    ("duration", "<absent>"),
    ("ended", "<absent>"),
];

/// A running record of this host's naming `pid`.
fn running(world: &World, n: u32, cwd: &str, pid: &str) {
    let mut over = RUNNING.to_vec();
    over.push(("pid", pid));
    record(world, n, cwd, &over);
}

// Until stage 2.6c the setups that needed it started the Python through the observation
// seam (`seam`, `support/resume_seam.py`), which also watched its liveness question
// (`liveness`: the test's own pid asked of the system, the pids a case named answered by
// the test). Both went with the Python; what the seam answered is in the records, and
// natively the binary asks the system itself (`refuse_an_unowned_liveness_question`).

/// A person at a terminal, whose picker answers as `picks` says: the binary is told there is
/// a person (`WS_DEBUG_TTY`, the debug build's).
fn person(world: &World, picks: &[&str]) {
    world.person(picks, "");
}

/// Steps made between the picker's answer and its use.
fn between(world: &World, steps: &[&str]) {
    world.write("between", &(steps.join("\n") + "\n"));
}

/// herdr-core installed (Linux), holding these terminals (name, address).
fn hc(world: &World, terminals: &[(&str, &str)]) {
    world.stand_in("hc");
    let listed: Vec<String> = terminals
        .iter()
        .map(|(name, address)| format!("{{\"name\": \"{name}\", \"address\": \"{address}\"}}"))
        .collect();
    world.write(
        "fake/hc-ls.json",
        &format!("{{\"terminals\": [{}]}}\n", listed.join(", ")),
    );
    world.write(
        "fake/hc-run.json",
        "{\"address\":\"t9\",\"argv\":[\"/usr/bin/zsh\"]}\n",
    );
    world.write(
        "fake/hc.rules",
        "ls --json\thc-ls.json\t0\nrun --bg\thc-run.json\t0\n",
    );
    world.write(
        "home/.config/herdr-core/config.toml",
        "history_mb = 2048\nshell = [\"zsh\"]\n",
    );
}

fn hc_name(world: &World, under: &str, label: &str) -> String {
    ws::workspace::identity::hc_name(&session(world, under, label))
}

// --- worlds -------------------------------------------------------------------------------

/// Projects found every way discovery finds them: two levels under the default root
/// (`~/projects`: alpha, `beta tools`, group/gamma; `notes` is a plain directory there), a
/// linked worktree of alpha's (`alpha-wt`, on `feature`), the registry (delta, gamma, and
/// one whose directory is gone), zoxide (zeta and epsilon equally, alpha's `src`, a
/// directory with only a `Cargo.toml`, the gone one and the home), and the directories of
/// run records (a plain `scratch`, one that is gone, one given relatively).
fn projects(world: &World) {
    base(world);
    world.project("home/projects/alpha");
    mkdir(world, "home/projects/alpha/src");
    linked_worktree(
        world,
        "home/projects/alpha",
        "home/projects/alpha-wt",
        "alpha-wt",
        "feature",
    );
    world.project("home/projects/beta tools");
    world.project("home/projects/group/gamma");
    mkdir(world, "home/projects/notes");
    world.project("elsewhere/delta");
    world.project("elsewhere/epsilon");
    world.project("elsewhere/zeta");
    world.write("elsewhere/cargo-only/Cargo.toml", "[package]\n");
    mkdir(world, "elsewhere/scratch");
    registry(
        world,
        &[
            (
                &session(world, "elsewhere/delta", "delta"),
                "elsewhere/delta",
                "2025-03-01T10:00:00+00:00",
            ),
            (
                &session(world, "home/projects/group/gamma", "gamma"),
                "home/projects/group/gamma",
                "2025-03-05T09:30:00+00:00",
            ),
            ("gone-000000", "elsewhere/gone", "2025-03-09T00:00:00+00:00"),
        ],
    );
    zoxide(
        world,
        &[
            ("12.5", "elsewhere/zeta"),
            ("12.5", "elsewhere/epsilon"),
            ("3.0", "home/projects/alpha/src"),
            ("9.0", "elsewhere/gone"),
            ("2.0", "elsewhere/cargo-only"),
            ("1.0", "home"),
        ],
    );
}

/// `projects`, with run records: alpha's `src` (failed, the newest start), the linked
/// worktree's (finished), the plain `scratch`, a directory that is gone, and one given
/// relatively; alpha dirty; a note for alpha (two lines, a character outside the BMP) and
/// an empty one for delta.
fn rows(world: &World) {
    projects(world);
    record(
        world,
        10,
        &json_path(world, "home/projects/alpha/src"),
        &[("exit_code", "3")],
    );
    record(world, 2, &json_path(world, "home/projects/alpha-wt"), &[]);
    record(world, 3, &json_path(world, "elsewhere/scratch"), &[]);
    record(world, 4, &json_path(world, "elsewhere/vanished"), &[]);
    record(world, 5, "\"work\"", &[]);
    git(
        world,
        &[("home/projects/alpha", " M src/main.rs\n", "", 0, 0)],
    );
    note(
        world,
        "home/projects/alpha",
        "alpha",
        "look at the logs\nthen \u{1f600} the rest\n".as_bytes(),
    );
    note(world, "elsewhere/delta", "delta", b"");
}

fn rows_with_pueue(world: &World) {
    rows(world);
    world.stand_in("pueue");
    world.write(
        "fake/pueue.stdout",
        "Group \"default\" (1 parallel): running\n 0  Running  sleep 60\n",
    );
}

fn rows_pueue_fails(world: &World) {
    rows_with_pueue(world);
    world.write(
        "fake/pueue-err.txt",
        "Error: couldn't connect to the daemon\n",
    );
    world.write("fake/pueue.rules", "status\t\t2\tpueue-err.txt\n");
}

fn rows_pueue_slow(world: &World) {
    rows_with_pueue(world);
    world.write("fake/pueue.rules", "status\tpueue.stdout\t0\t\t7000\n");
}

fn no_projects(world: &World) {
    base(world);
}

fn no_projects_pueue(world: &World) {
    base(world);
    world.stand_in("pueue");
    world.write(
        "fake/pueue.stdout",
        "Group \"default\" (1 parallel): running\n",
    );
}

/// Roots from `projects.toml`: one under `~` spelled with a tilde, one absolute, one
/// missing; a project two levels down is found, three levels down is not.
fn roots_configured(world: &World) {
    projects(world);
    world.project("work/one");
    world.project("work/two/three");
    world.project("work/a/b/too-deep");
    world.write(
        "cfg/projects.toml",
        &format!(
            "roots = [\"~/projects/group\", {}, {}]\n",
            json_path(world, "work"),
            json_path(world, "missing")
        ),
    );
}

fn project_root_variable(world: &World) {
    projects(world);
    world.project("work/one");
    env(world, &format!("PROJECT_ROOT={}", native(world, "work")));
}

fn prefs_malformed(world: &World) {
    projects(world);
    world.write("cfg/projects.toml", "roots = [\n");
}

/// TOML 1.1 (a newline inside an inline table): not TOML to the Python's 1.0 parser.
fn prefs_toml_1_1(world: &World) {
    projects(world);
    world.write(
        "cfg/projects.toml",
        "mux = \"zellij\"\nstartup = {\n  run = \"x\",\n}\n",
    );
}

fn zoxide_fails(world: &World) {
    projects(world);
    world.write("fake/zoxide.exit", "1\n");
}

fn zoxide_garbage(world: &World) {
    projects(world);
    world.write(
        "fake/zoxide.stdout",
        &format!(
            "not a score\n  -3.5 {}\n12.5\n\n inf {}\n",
            native(world, "elsewhere/zeta"),
            native(world, "elsewhere/epsilon")
        ),
    );
}

/// A link under the default root to a project elsewhere (and the project itself in zoxide).
fn linked_project(world: &World) {
    projects(world);
    world.project("elsewhere/target");
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        world.root.join("elsewhere/target"),
        world.root.join("home/projects/link"),
    )
    .unwrap();
    zoxide(world, &[("4.0", "elsewhere/target")]);
}

/// A linked worktree whose directory is gone, one whose `gitdir` file is missing, and one
/// whose `.git` file names its git directory relatively.
fn worktrees_odd(world: &World) {
    projects(world);
    world.write(
        "home/projects/alpha/.git/worktrees/gone/gitdir",
        &format!("{}\n", native(world, "elsewhere/gone-wt/.git")),
    );
    mkdir(world, "home/projects/alpha/.git/worktrees/no-gitdir");
    world.project("home/projects/rel");
    mkdir(world, "home/projects/rel-wt");
    world.write(
        "home/projects/rel/.git/worktrees/rel-wt/gitdir",
        &format!("{}\n", native(world, "home/projects/rel-wt/.git")),
    );
    world.write(
        "home/projects/rel/.git/worktrees/rel-wt/HEAD",
        "0123456789abcdef0123456789abcdef01234567\n",
    );
    world.write(
        "home/projects/rel-wt/.git",
        "gitdir: ../rel/.git/worktrees/rel-wt\n",
    );
}

/// A linked worktree outside the roots, zoxide and the registry: found only through its main
/// worktree, which the registry knows.
fn only_a_linked_worktree(world: &World) {
    base(world);
    world.project("elsewhere/main-repo");
    linked_worktree(
        world,
        "elsewhere/main-repo",
        "elsewhere/side-wt",
        "side-wt",
        "side",
    );
    registry(
        world,
        &[(
            &session(world, "elsewhere/main-repo", "main-repo"),
            "elsewhere/main-repo",
            "2025-03-01T10:00:00+00:00",
        )],
    );
}

// the registry ---------------------------------------------------------------------------------

fn registry_absent(world: &World) {
    projects(world);
    let _ = std::fs::remove_file(world.root.join("state/workspaces.json"));
}

fn registry_text(world: &World, text: &str) {
    projects(world);
    world.write("state/workspaces.json", text);
}

fn registry_not_json(world: &World) {
    registry_text(world, "{ not json\n");
}

fn registry_not_an_object(world: &World) {
    registry_text(world, "[]\n");
}

fn registry_workspaces_pairs(world: &World) {
    projects(world);
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\"version\": 1, \"workspaces\": [[\"{}\", {{\"path\": {}, \"opened\": \"2025-03-04T00:00:00+00:00\"}}]]}}\n",
            session(world, "elsewhere/delta", "delta"),
            json_path(world, "elsewhere/delta")
        ),
    );
}

fn registry_workspaces_numbers(world: &World) {
    registry_text(world, "{\"version\": 1, \"workspaces\": [1, 2]}\n");
}

fn registry_path_a_number(world: &World) {
    registry_text(
        world,
        "{\"version\": 1, \"workspaces\": {\"x\": {\"path\": 5}}}\n",
    );
}

fn registry_entry_text(world: &World) {
    registry_text(
        world,
        "{\"version\": 1, \"workspaces\": {\"x\": \"text\"}}\n",
    );
}

fn registry_not_utf8(world: &World) {
    projects(world);
    std::fs::write(
        world.root.join("state/workspaces.json"),
        b"{\"version\": 1, \"workspaces\": {\"caf\xe9\": {}}}\n",
    )
    .unwrap();
}

fn registry_a_directory(world: &World) {
    projects(world);
    let _ = std::fs::remove_file(world.root.join("state/workspaces.json"));
    mkdir(world, "state/workspaces.json");
}

fn registry_unreadable(world: &World) {
    projects(world);
    close(world, "state/workspaces.json");
}

fn registry_another_version(world: &World) {
    projects(world);
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\"version\": 2, \"workspaces\": {{\"{}\": {{\"path\": {}, \"opened\": \"2025-03-01T10:00:00+00:00\", \"pinned\": true}}}}, \"owner\": \"someone\"}}\n",
            session(world, "elsewhere/delta", "delta"),
            json_path(world, "elsewhere/delta")
        ),
    );
}

fn registry_opened_a_number(world: &World) {
    projects(world);
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\"version\": 1, \"workspaces\": {{\"{}\": {{\"path\": {}, \"opened\": 5}}}}}}\n",
            session(world, "elsewhere/delta", "delta"),
            json_path(world, "elsewhere/delta")
        ),
    );
}

/// alpha's session name holds delta's directory; delta's own name is not there.
fn registry_name_of_another(world: &World) {
    projects(world);
    registry(
        world,
        &[(
            &session(world, "home/projects/alpha", "alpha"),
            "elsewhere/delta",
            "2025-03-07T07:07:07+00:00",
        )],
    );
}

fn registry_only_gone(world: &World) {
    base(world);
    registry(
        world,
        &[
            ("gone-000000", "elsewhere/gone", "2025-03-09T00:00:00+00:00"),
            (
                "file-000000",
                "elsewhere/a-file",
                "2025-03-08T00:00:00+00:00",
            ),
        ],
    );
    world.write("elsewhere/a-file", "not a directory\n");
}

// run records ----------------------------------------------------------------------------------

fn projects_named(world: &World, names: &[&str]) {
    base(world);
    for name in names {
        world.project(&format!("home/projects/{name}"));
    }
}

/// One project for each value of `exit_code`, each with one record.
fn exit_code_forms(world: &World) {
    let forms: &[(&str, &str)] = &[
        ("int-three", "3"),
        ("int-zero", "0"),
        ("float-zero", "0.0"),
        ("false", "false"),
        ("true", "true"),
        ("text-zero", "\"0\""),
        ("fraction", "1.5"),
        ("text", "\"abc\""),
        ("null", "null"),
        ("absent", "<absent>"),
        ("negative", "-15"),
        ("a-list", "[]"),
        ("an-object", "{}"),
        ("beyond-any-status", "1180591620717411303424"),
    ];
    let names: Vec<&str> = forms.iter().map(|(name, _)| *name).collect();
    projects_named(world, &names);
    for (n, (name, value)) in forms.iter().enumerate() {
        record(
            world,
            n as u32 + 1,
            &json_path(world, &format!("home/projects/{name}")),
            &[("exit_code", value)],
        );
    }
}

/// Run records in a project's tree and beside it: the components decide (`alpha-wt` is not
/// under `alpha`), a subdirectory counts, and the record with the highest id is "newest"
/// whatever its start says.
fn runs_by_components(world: &World) {
    projects(world);
    record(
        world,
        20,
        &json_path(world, "home/projects/alpha-wt/sub"),
        &[
            ("exit_code", "4"),
            ("started", "\"2025-03-02T00:00:00+00:00\""),
        ],
    );
    record(
        world,
        11,
        &json_path(world, "home/projects/alpha/src"),
        &[
            ("exit_code", "5"),
            ("started", "\"2025-03-30T00:00:00+00:00\""),
        ],
    );
    record(
        world,
        12,
        &json_path(world, "home/projects/alpha"),
        &[("started", "\"2025-03-01T00:00:00+00:00\"")],
    );
}

/// Run records whose directory is not one by its whole path: relative, a number, empty,
/// absent, holding a NUL; and two records that cannot be read (not JSON, an id that is
/// not the directory's).
fn runs_cwd_forms(world: &World) {
    projects(world);
    record(world, 1, "\"relative/dir\"", &[]);
    record(world, 2, "5", &[]);
    record(world, 3, "\"\"", &[]);
    record(world, 4, "<absent>", &[]);
    record(world, 5, "\"/a\\u0000b\"", &[]);
    record(world, 6, "null", &[]);
    let bad = world.root.join("state/runs").join(run_id(7));
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("record.json"), "{ not json\n").unwrap();
    record(
        world,
        8,
        &json_path(world, "elsewhere/delta"),
        &[("id", "\"not-the-directory\"")],
    );
}

/// `started` in each form beside a registry time: a number, text that is no time, empty,
/// absent, another offset, older than the registry's.
fn started_forms(world: &World) {
    let forms: &[(&str, &str)] = &[
        ("a-number", "5"),
        ("words", "\"yesterday\""),
        ("empty", "\"\""),
        ("absent", "<absent>"),
        ("an-offset", "\"2025-03-10T08:00:00-05:00\""),
        ("older", "\"2024-01-01T00:00:00+00:00\""),
        ("newer", "\"2025-04-01T00:00:00+00:00\""),
    ];
    let names: Vec<&str> = forms.iter().map(|(name, _)| *name).collect();
    projects_named(world, &names);
    let entries: Vec<(String, String)> = names
        .iter()
        .map(|name| {
            (
                session(world, &format!("home/projects/{name}"), name),
                format!("home/projects/{name}"),
            )
        })
        .collect();
    let refs: Vec<(&str, &str, &str)> = entries
        .iter()
        .map(|(name, under)| (name.as_str(), under.as_str(), "2025-03-03T03:03:03+00:00"))
        .collect();
    registry(world, &refs);
    for (n, (name, value)) in forms.iter().enumerate() {
        record(
            world,
            n as u32 + 1,
            &json_path(world, &format!("home/projects/{name}")),
            &[("started", value)],
        );
    }
}

/// Equal times keep discovery's order: five projects with no time at all, found by
/// zoxide in its order, then under the root in name order.
fn equal_times(world: &World) {
    base(world);
    for name in ["e", "d", "c"] {
        world.project(&format!("elsewhere/{name}"));
    }
    for name in ["b", "a"] {
        world.project(&format!("home/projects/{name}"));
    }
    zoxide(
        world,
        &[
            ("1.0", "elsewhere/e"),
            ("9.0", "elsewhere/d"),
            ("5.0", "elsewhere/c"),
        ],
    );
}

// running jobs ---------------------------------------------------------------------------------

/// Running records of alpha's: the test's own process (asked of the system), a pid no
/// process can have (simulated: no such process), one the system would refuse to say about
/// (simulated: not permitted), another host's, and values that are no pid (never asked).
fn running_jobs(world: &World) {
    projects(world);
    let alpha = json_path(world, "home/projects/alpha");
    running(world, 1, &alpha, "<LIVE>");
    running(world, 2, &alpha, "4194305");
    running(world, 3, &alpha, "4194306");
    let mut other = RUNNING.to_vec();
    other.extend_from_slice(&[("pid", "<LIVE>"), ("host", "\"another-host\"")]);
    record(world, 4, &alpha, &other);
    for (n, value) in [
        (5, "0"),
        (6, "-1"),
        (7, "true"),
        (8, "\"<LIVE>\""),
        (9, "<LIVE>.5"),
        (10, "4294967297"),
        (11, "null"),
    ] {
        running(world, n, &alpha, value);
    }
    record(
        world,
        12,
        &alpha,
        &[("status", "\"running\""), ("pid", "<absent>")],
    );
    // (The seam answered the Python for 4194305, no such process, and 4194306, not
    // permitted: the record says so.)
}

/// A running record whose liveness question ends in an error the Python does not expect
/// (simulated: invalid argument; the seam answered the Python for 4194307).
fn running_indeterminate(world: &World) {
    projects(world);
    running(
        world,
        1,
        &json_path(world, "home/projects/alpha"),
        "4194307",
    );
}

// sessions -----------------------------------------------------------------------------------

/// herdr-core lists alpha's terminal and gamma's, gamma's being the one this is run from,
/// and entries that are no terminal of a project's.
fn sessions_hc(world: &World) {
    projects(world);
    let alpha = hc_name(world, "home/projects/alpha", "alpha");
    let gamma = hc_name(world, "home/projects/group/gamma", "gamma");
    hc(world, &[(&alpha, "t1"), (&gamma, "t2"), ("main", "t3")]);
    world.write(
        "fake/hc-ls.json",
        &format!(
            "{{\"terminals\": [{{\"name\": \"{alpha}\", \"address\": \"t1\"}}, {{\"name\": \"{gamma}\", \"address\": \"t2\"}}, {{\"name\": \"main\", \"address\": \"t3\"}}, {{\"address\": \"t4\"}}, {{\"name\": 5, \"address\": \"t5\"}}, \"not a terminal\"]}}\n"
        ),
    );
    env(world, "HC_TERMINAL_ID=t2");
}

fn sessions_hc_fails(world: &World) {
    sessions_hc(world);
    world.write("fake/hc-err.txt", "error: no core\n");
    world.write("fake/hc.rules", "ls --json\t\t3\thc-err.txt\n");
}

fn sessions_hc_not_json(world: &World) {
    sessions_hc(world);
    world.write("fake/hc-ls.json", "herdr-core is not running\n");
}

fn sessions_hc_slow(world: &World) {
    sessions_hc(world);
    world.write("fake/hc.rules", "ls --json\thc-ls.json\t0\t\t7000\n");
}

/// zellij lists alpha's session running, gamma's as the current one, delta's exited, and
/// lines that are no session of a project's.
fn sessions_zellij(world: &World) {
    projects(world);
    world.stand_in("zellij");
    world.write(
        "fake/zellij.stdout",
        &format!(
            "{} [Created 2h ago]\n{} [Created 1h ago] (current)\n{} [Created 3d ago] (EXITED - attach to resurrect)\n\n   \nother [Created 1m ago]\n",
            session(world, "home/projects/alpha", "alpha"),
            session(world, "home/projects/group/gamma", "gamma"),
            session(world, "elsewhere/delta", "delta"),
        ),
    );
}

fn sessions_zellij_fails(world: &World) {
    sessions_zellij(world);
    world.write("fake/zellij.exit", "1\n");
}

/// Both installed, `WS_MUX` naming zellij.
fn sessions_both_zellij_named(world: &World) {
    sessions_zellij(world);
    let alpha = hc_name(world, "home/projects/alpha", "alpha");
    hc(world, &[(&alpha, "t1")]);
    env(world, "WS_MUX=zellij");
}

/// On Windows neither is asked, though both are there.
fn sessions_both_on_windows(world: &World) {
    sessions_zellij(world);
    hc(world, &[]);
}

// git ------------------------------------------------------------------------------------------

fn git_fails(world: &World) {
    projects(world);
    git(
        world,
        &[(
            "home/projects/alpha",
            "",
            "fatal: not a git repository (or any of the parent directories): .git\n",
            128,
            0,
        )],
    );
}

/// git fails and prints something on stdout too: the Python reads any stdout as dirty.
fn git_fails_printing(world: &World) {
    projects(world);
    git(
        world,
        &[(
            "home/projects/alpha",
            "warning: something on stdout\n",
            "fatal: not a git repository (or any of the parent directories): .git\n",
            128,
            0,
        )],
    );
}

fn git_slow(world: &World) {
    projects(world);
    git(world, &[("home/projects/alpha", " M x\n", "", 0, 4000)]);
}

fn git_absent(world: &World) {
    projects(world);
    let _ = std::fs::remove_file(world.root.join(if cfg!(windows) {
        "bin/git.exe"
    } else {
        "bin/git"
    }));
}

// notes, read ----------------------------------------------------------------------------------

fn note_bytes(world: &World, bytes: &[u8]) {
    projects(world);
    note(world, "home/projects/alpha", "alpha", bytes);
}

fn note_not_utf8(world: &World) {
    note_bytes(world, b"caf\xe9\n");
}

fn note_crlf(world: &World) {
    note_bytes(world, b"one\r\ntwo\rthree\n");
}

fn note_unreadable(world: &World) {
    note_bytes(world, b"secret\n");
    let name = format!(
        "state/notes/{}.txt",
        session(world, "home/projects/alpha", "alpha")
    );
    close(world, &name);
}

fn note_a_directory(world: &World) {
    projects(world);
    mkdir(
        world,
        &format!(
            "state/notes/{}.txt",
            session(world, "home/projects/alpha", "alpha")
        ),
    );
}

fn note_a_link(world: &World) {
    projects(world);
    world.write("elsewhere/linked-note.txt", "through a link\n");
    let name = format!(
        "state/notes/{}.txt",
        session(world, "home/projects/alpha", "alpha")
    );
    mkdir(world, "state/notes");
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        world.root.join("elsewhere/linked-note.txt"),
        world.root.join(name),
    )
    .unwrap();
    #[cfg(not(unix))]
    let _ = name;
}

// notes, written -------------------------------------------------------------------------------

fn from(world: &World, under: &str) {
    world.write("cwd", &format!("{under}\n"));
}

fn note_here(world: &World) {
    projects(world);
    from(world, "home/projects/alpha/src");
}

fn note_here_plain(world: &World) {
    projects(world);
    from(world, "elsewhere/scratch");
}

fn note_here_checkout(world: &World) {
    projects(world);
    from(world, "home/.config/mise");
}

fn note_here_home(world: &World) {
    projects(world);
    from(world, "home");
}

fn note_existing(world: &World) {
    note_bytes(world, b"the old note\n");
    let name = format!(
        "state/notes/{}.txt",
        session(world, "home/projects/alpha", "alpha")
    );
    set_mode(world, &name, 0o644);
}

fn note_zoxide(world: &World) {
    projects(world);
    world.project("elsewhere/far/away");
    world.write(
        "fake/zoxide.rules",
        "query --list\tzoxide.stdout\t0\nquery -- faraway\tzoxide-hit.txt\t0\n",
    );
    world.write(
        "fake/zoxide-hit.txt",
        &format!("{}\n", native(world, "elsewhere/far/away")),
    );
}

fn note_registry_not_an_object(world: &World) {
    registry_not_an_object(world);
}

/// The state directory cannot be written, its `notes` directory can: the note is saved,
/// the registry is not (Unix). From 0.1.20 the registry's lock file is there already, as any
/// earlier write of the registry leaves it (empty, and so not compared with the record):
/// opening it needs no write permission on the directory, and without it a state directory
/// that cannot be written refuses the lock file it cannot make, before the note (plan 2.6d,
/// T6), which is not what this case is about.
fn note_registry_unwritable(world: &World) {
    projects(world);
    mkdir(world, "state/notes");
    set_mode(world, "state/notes", 0o700);
    world.write(worlds::LOCK_FILE, "");
    set_mode(world, "state", 0o500);
}

fn note_notes_a_file(world: &World) {
    projects(world);
    world.write("state/notes", "a file where the notes directory would be\n");
}

// opening --------------------------------------------------------------------------------------

/// `projects`, with herdr-core installed and nothing live (Linux; on Windows nothing holds
/// workspaces, and `ws open` hands a directory change back).
fn openable(world: &World) {
    projects(world);
    // (The record was made through the seam, so that what `ws open` was handed is on it.)
    if cfg!(not(windows)) {
        hc(world, &[]);
    }
}

fn open_zoxide(world: &World) {
    openable(world);
    world.project("elsewhere/far/away");
    world.write(
        "fake/zoxide.rules",
        "query --list\tzoxide.stdout\t0\nquery -- faraway\tzoxide-hit.txt\t0\n",
    );
    world.write(
        "fake/zoxide-hit.txt",
        &format!("{}\n", native(world, "elsewhere/far/away")),
    );
}

/// zellij installed (and herdr-core not), with no session yet (Linux).
fn open_with_zellij(world: &World) {
    projects(world);
    world.stand_in("zellij");
}

/// A record that cannot be read (Unix: closed while `ws` runs), beside a readable one.
fn runs_unreadable(world: &World) {
    projects(world);
    let alpha = json_path(world, "home/projects/alpha");
    record(world, 1, &alpha, &[("exit_code", "2")]);
    record(world, 2, &alpha, &[]);
    close(world, &format!("state/runs/{}/record.json", run_id(2)));
}

fn open_in_wezterm(world: &World) {
    openable(world);
    world.stand_in("wezterm");
    env(world, "WEZTERM_PANE=4");
}

/// alpha's terminal is live and the registry has alpha's name for alpha's directory.
fn open_attach(world: &World) {
    projects(world);
    let alpha = hc_name(world, "home/projects/alpha", "alpha");
    hc(world, &[(&alpha, "t3"), ("main", "t1")]);
    registry(
        world,
        &[(
            &session(world, "home/projects/alpha", "alpha"),
            "home/projects/alpha",
            "2025-03-01T10:00:00+00:00",
        )],
    );
}

/// A binary too old to have `open` started this Python (as 0.1.15 did).
fn too_old(world: &World) {
    openable(world);
    env(world, &format!("WS_SELF={}", native(world, "bin/old-ws")));
    env(
        world,
        "WS_NATIVE=complete,help,actions,health,palette,_preview,usage",
    );
}

// the picker -----------------------------------------------------------------------------------

fn picker(world: &World, picks: &[&str]) {
    openable(world);
    person(world, picks);
}

fn pick_alpha(world: &World) {
    picker(world, &["alpha  main*"]);
    git(world, &[("home/projects/alpha", " M x\n", "", 0, 0)]);
}

fn pick_cancel(world: &World) {
    picker(world, &["!cancel"]);
}

fn pick_none(world: &World) {
    picker(world, &["!none"]);
}

fn pick_nothing_printed(world: &World) {
    picker(world, &["!print:"]);
}

fn pick_unoffered(world: &World) {
    openable(world);
    world.project("elsewhere/unshown");
    let line = format!(
        "!print:{}\\tunshown",
        plain_pick(native(world, "elsewhere/unshown"))
    );
    person(world, &[&line]);
}

fn pick_two_rows(world: &World) {
    openable(world);
    let line = format!(
        "!print:{}\\tshown\\n{}\\tshown",
        plain_pick(native(world, "home/projects/alpha")),
        plain_pick(native(world, "elsewhere/delta"))
    );
    person(world, &[&line]);
}

/// A path for the picker stand-in's `!print:`, which reads `\\t` and `\\n` as a tab and a
/// line break: refused where the path holds either (a Windows directory beginning `t` or
/// `n`), so that what it prints is the path.
fn plain_pick(path: String) -> String {
    assert!(
        !path.contains("\\t") && !path.contains("\\n"),
        "{path}: the picker stand-in would misread it"
    );
    path
}

fn pick_vanished(world: &World) {
    picker(world, &["alpha  main"]);
    between(
        world,
        &["move-away\thome/projects/alpha\telsewhere/alpha-moved"],
    );
}

fn pick_replaced_by_a_directory(world: &World) {
    picker(world, &["alpha  main"]);
    between(
        world,
        &[
            "move-away\thome/projects/alpha\telsewhere/alpha-before",
            "make-dir\thome/projects/alpha",
            "make-dir\thome/projects/alpha/.git",
        ],
    );
}

fn pick_replaced_by_a_file(world: &World) {
    picker(world, &["alpha  main"]);
    between(
        world,
        &[
            "move-away\thome/projects/alpha\telsewhere/alpha-before",
            "make-file\thome/projects/alpha",
        ],
    );
}

/// The picked directory closed (mode 000) between the list and the pick (Unix).
fn pick_unreadable(world: &World) {
    picker(world, &["alpha  main"]);
    between(world, &["close\thome/projects/alpha"]);
}

/// The picked directory's parent made unsearchable (mode 600) between the list and the pick:
/// the directory cannot be looked at at all (Unix).
fn pick_parent_unsearchable(world: &World) {
    picker(world, &["alpha  main"]);
    between(world, &["unsearchable\thome/projects"]);
}

fn pick_replaced_by_a_link(world: &World) {
    picker(world, &["alpha  main"]);
    between(
        world,
        &[
            "move-away\thome/projects/alpha\telsewhere/alpha-before",
            "make-link\thome/projects/alpha\telsewhere/delta",
        ],
    );
}

/// A directory recorded as a workspace of its own inside alpha's worktree (`src`), whose
/// name no other discovered project has: `_word_for` names it by its session name.
fn pick_nested_unique(world: &World) {
    openable(world);
    let name = session(world, "home/projects/alpha/src", "src");
    registry(
        world,
        &[(
            &name,
            "home/projects/alpha/src",
            "2025-03-11T00:00:00+00:00",
        )],
    );
    person(world, &["src  "]);
}

/// The same, and another project whose directory's name is the row's session name: no
/// word names the row alone (the one way `_word_for` finds no word: the session name ends
/// in a hash of the row's own path, so only a directory named so answers to it too).
fn pick_nested_not_unique(world: &World) {
    pick_nested_unique(world);
    let taken = format!(
        "elsewhere/{}",
        session(world, "home/projects/alpha/src", "src")
    );
    world.project(&taken);
    zoxide(world, &[("1.0", &taken)]);
}

fn pick_linked_worktree(world: &World) {
    picker(world, &["alpha-alpha-wt"]);
}

fn pick_without_fzf(world: &World) {
    rows_with_pueue(world);
    world.write("tty", "");
}

fn pick_list(world: &World) {
    rows_with_pueue(world);
    person(world, &["alpha"]);
}

// --- the cases ----------------------------------------------------------------------------

const L4: &str = "L4, M2, decided 2026-12-16 (1E): a record from before whose pid is alive is in `running` and counted in jobs=N; natively its process started after the record (beyond two seconds), so it is unknown: in neither `running` nor jobs=N, nor `unverified`";
const L4_L5: &str = "L4, L5, M2, decided 2026-12-16 (1E): the Python counts a record from before whose pid is alive, and one whose question the system refuses (permission denied), as running (in `running`, counted in jobs=N); natively both are unknown (the first because its process started after the record, beyond two seconds; the second L5): in neither `running` nor jobs=N, nor `unverified`";
const L9_TRACEBACK: &str = "L9, M3: the Python stops with a traceback; natively the listing goes on without what could not be read, it is said on stderr, and no byte is changed";
const L9_SILENT_REGISTRY: &str = "L9, M3: the Python reads a registry it cannot use as empty and says nothing; natively it is said once on stderr and the rows are listed without it";
const L9_SESSIONS: &str = "L9, M3: the Python reads a session tool that fails or does not answer as \"no sessions\"; natively an unknown state is never taken for no session, and it is said";
const L9_RECORDS: &str = "L9: the Python passes over a record it cannot read without a word; natively each one passed over is said on stderr (the line for a record whose directory is not one is kept)";
const L10: &str = "L10, M3: the Python counts any exit code but 0, 0.0, false and null as a failure (true, \"0\", 1.5, \"abc\", a list, an object and a number beyond any status included); natively only a JSON integer other than 0, within what a process status can be";
const L8: &str = "L8, M3: the Python opens whatever is a directory at the picked path when it looks again; natively a directory that has changed (its identity), vanished or cannot be read since the list is refused and nothing is opened";
const EXISTS: &str = "Python 3.14's `Path.exists` and `is_dir` answer no where they cannot look; 3.13's `exists` raises, and there the Python stops with a PermissionError traceback (seen on CI's 3.13)";
const L8_UNREADABLE: &str = "L8, M3, decided 2026-12-16 (8): the Python decides from what it can still see at the picked path; natively a directory whose identity cannot be established, or that is inaccessible or unsearchable, is refused before any terminal or session is made, and nothing is opened (unknown is not permission)";
const DOUBLE: &str = "the row is named by a word (`_word_for`: its path, or here its session name) and `ws open` resolves that word again (stage 2.4c's window; the words are on record, \"handed to the binary\"). Natively the selected project passes directly into the validated open (M3); only what is opened is required, not the word or the second lookup";
const NOT_UNIQUE: &str = "M3: the Python refuses a picked directory inside another worktree whose session name is not one discovered project's alone; natively the selected project is opened directly, with no word and no second lookup";
const NOTE_REGISTRY: &str = "M3 (L9 amended): writing a note, the Python rewrites a registry it could not use (one that is not JSON: replaced by one holding only its own entry; one of another version: written again as version 1, its entries kept and its other top-level members dropped); natively the registry is validated first and one that is damaged or incompatible is refused, and said, before the note or the registry is touched";
const NOTE_REFUSED: &str = "M3 (L9 amended): writing a note, the Python stops with a traceback (nothing written); natively a registry that is damaged or incompatible is refused, and said, before the note or the registry is touched, with a nonzero status and no traceback";
const NOTE_PARTIAL: &str = "M3: the note is saved and the registry cannot be written: the Python stops with a traceback; natively the partial outcome is said, the status is nonzero, nothing is rolled back";
const NAME_TAKEN: &str = "M3: the Python gives the name to this project, replacing the entry of the directory that had it; natively the project and its identity are validated before anything is written, and the registry never takes a name over";
const TIMES: &str = "decided 2026-12-16 (3): the Python compares `started` and `opened` as text (\"yesterday\" is later than any date; an offset is not taken into account); natively the times are parsed (RFC 3339, offsets and fractions included) and compared by their instant, the original text shown; a malformed or missing time outranks no valid one (a malformed nonempty one said once), projects with no valid time follow the dated ones, equal instants keep discovery's order";
const CRLF: &str = "(6A) a note read with universal newlines (`\\r\\n` and `\\r` shown as `\\n`), its bytes never changed by reading, Unicode outside the BMP kept";
const NOT_UNICODE: &str = "decided 2026-12-16 (6E): with a note that is not Unicode text (an argument with an invalid byte, Linux) the Python resolves the project, makes the notes directory and then stops with a traceback; natively refused with status 2 before the notes directory is made, the note written or the registry changed, with no lossy conversion";
const EMPTY_NOTE: &str =
    "(6C) an empty note is an empty file, kept (the help's \"empty clears it\")";
const HOME_NOTE: &str = "(6D) a note for the home directory, asked for from the home, is written; the home still does not appear in discovery";
const GIT_CLEAN: &str = "decided 2026-12-16 (5): the Python shows a git status that fails, does not answer in 3 s or cannot be started as clean; natively it is unknown: `dirty` null in JSON, `?` in the lines, said on stderr once, never a traceback; a project that is no git repository gets no made-up status";
const TWICE: &str = "decided 2026-12-16 (7): the Python says a `projects.toml` it cannot read twice (discovery and the session holder's choice each read it); natively once an invocation";
const PUEUE: &str = "decided 2026-12-16 (7): the Python prints the heading and lets a pueue that fails, returns nonzero or does not answer in 5 s pass unsaid (it ends one that does not answer); natively that is reported as it is, what pueue printed kept where it helps, the listing still shown, and no queued workload is ended or controlled";
const TOML_1_1: &str = "decided (plan K): native `resume` reads `projects.toml` as TOML 1.1, so this file is read, not ignored";

const CASES: &[Case] = &[
    // --- the rows ---
    case("rows-json", &["resume", "--json"], rows)
        .note("every way a project is found, the registry's and the runs' times, a linked worktree, a failed run, git dirty, notes (absent, multi-line, empty), records whose directory is gone or relative"),
    case("rows-list", &["resume", "--list"], rows),
    case("rows-not-at-a-terminal", &["resume"], rows)
        .note("no terminal: the lines, as --list"),
    case("rows-list-with-pueue", &["resume", "--list"], rows_with_pueue),
    case("rows-json-with-pueue", &["resume", "--json"], rows_with_pueue)
        .note("--json: pueue is not asked"),
    case("rows-pueue-fails", &["resume", "--list"], rows_pueue_fails).departs(PUEUE),
    case("rows-pueue-does-not-answer", &["resume", "--list"], rows_pueue_slow)
        .note("pueue answers after 7 s; the Python waits 5")
        .departs(PUEUE),
    case("no-projects", &["resume", "--list"], no_projects),
    case("no-projects-json", &["resume", "--json"], no_projects),
    case("no-projects-with-pueue", &["resume"], no_projects_pueue),
    case("equal-times-keep-discovery-order", &["resume", "--json"], equal_times),
    // --- discovery ---
    case("roots-configured", &["resume", "--json"], roots_configured),
    case("roots-from-project-root", &["resume", "--json"], project_root_variable),
    case("preferences-malformed", &["resume", "--json"], prefs_malformed).departs(TWICE),
    case("preferences-toml-1-1", &["resume", "--json"], prefs_toml_1_1)
        .departs(TOML_1_1),
    case("zoxide-fails", &["resume", "--json"], zoxide_fails),
    case("zoxide-prints-other-lines", &["resume", "--json"], zoxide_garbage),
    case("a-project-through-a-link", &["resume", "--json"], linked_project).on(On::Unix),
    case("worktrees-odd", &["resume", "--json"], worktrees_odd),
    case("worktree-found-only-through-its-main", &["resume", "--json"], only_a_linked_worktree),
    // --- the registry ---
    case("registry-absent", &["resume", "--json"], registry_absent),
    case("registry-not-json", &["resume", "--json"], registry_not_json).departs(L9_SILENT_REGISTRY),
    case("registry-not-an-object", &["resume", "--json"], registry_not_an_object)
        .departs(L9_TRACEBACK),
    case("registry-workspaces-as-pairs", &["resume", "--json"], registry_workspaces_pairs)
        .departs("L9: the Python reads a list of pairs where the registry has an object; natively a registry of another shape is unusable (said, listed without it)"),
    case("registry-workspaces-numbers", &["resume", "--json"], registry_workspaces_numbers)
        .departs(L9_TRACEBACK),
    case("registry-path-a-number", &["resume", "--json"], registry_path_a_number)
        .departs(L9_TRACEBACK),
    case("registry-entry-not-an-object", &["resume", "--json"], registry_entry_text)
        .departs(L9_TRACEBACK),
    case("registry-not-utf8", &["resume", "--json"], registry_not_utf8).departs(L9_SILENT_REGISTRY),
    case("registry-a-directory", &["resume", "--json"], registry_a_directory).departs(L9_TRACEBACK),
    case("registry-unreadable", &["resume", "--json"], registry_unreadable)
        .on(On::Unix)
        .departs(L9_TRACEBACK),
    case("registry-another-version", &["resume", "--json"], registry_another_version)
        .departs("L9: the Python reads a registry of another version as its own; natively one of an unfamiliar version is not used (said, listed without it)"),
    case("registry-opened-a-number", &["resume", "--json"], registry_opened_a_number)
        .departs(L9_TRACEBACK),
    case("registry-a-name-of-another-directory", &["resume", "--json"], registry_name_of_another)
        .departs("decided 2026-12-16 (4): the Python shows the time of an entry under this project's session name whose directory is another's; natively a registry entry counts only for the directory it identifies, by the existing path-identity rules: it gives that project no time and no permission to attach, and nothing is repaired or rewritten"),
    case("registry-only-gone-directories", &["resume", "--json"], registry_only_gone),
    // --- run records ---
    case("exit-code-forms", &["resume", "--json"], exit_code_forms).departs(L10),
    case("runs-by-path-components", &["resume", "--json"], runs_by_components),
    case("runs-whose-directory-is-not-one", &["resume", "--json"], runs_cwd_forms)
        .departs(L9_RECORDS),
    case("started-forms", &["resume", "--json"], started_forms).departs(TIMES),
    case("runs-a-record-unreadable", &["resume", "--json"], runs_unreadable)
        .on(On::Unix)
        .departs(L9_RECORDS),
    case("running-jobs", &["resume", "--json"], running_jobs)
        .on(On::Unix)
        .departs(L4_L5)
        .note("liveness: the test's own pid asked of the system; 4194305 and 4194306 answered by the test (simulated: no such process, not permitted); the rest never asked"),
    case("running-jobs-lines", &["resume", "--list"], running_jobs)
        .on(On::Unix)
        .departs(L4_L5),
    case("running-jobs", &["resume", "--json"], running_jobs_windows)
        .on(On::Windows)
        .departs(L4)
        .note("liveness: the test's own pid asked of the system's tasklist; 4194304 answered by the test (simulated: no such process); the rest never asked"),
    case("running-indeterminate", &["resume", "--json"], running_indeterminate)
        .on(On::Unix)
        .departs("L5, L9, M2: the Python stops with a traceback when the liveness question fails otherwise (simulated: invalid argument); natively that run is unknown and the listing goes on"),
    // --- sessions ---
    case("sessions-hc", &["resume", "--json"], sessions_hc).on(On::Linux),
    case("sessions-hc-lines", &["resume", "--list"], sessions_hc).on(On::Linux),
    case("sessions-hc-fails", &["resume", "--json"], sessions_hc_fails)
        .on(On::Linux)
        .departs(L9_SESSIONS),
    case("sessions-hc-not-json", &["resume", "--json"], sessions_hc_not_json)
        .on(On::Linux)
        .departs(L9_SESSIONS),
    case("sessions-hc-does-not-answer", &["resume", "--json"], sessions_hc_slow)
        .on(On::Linux)
        .departs(L9_SESSIONS)
        .note("hc answers after 7 s; the Python waits 5"),
    case("sessions-zellij", &["resume", "--json"], sessions_zellij).on(On::Linux),
    case("sessions-zellij-fails", &["resume", "--json"], sessions_zellij_fails)
        .on(On::Linux)
        .departs(L9_SESSIONS),
    case("sessions-zellij-named", &["resume", "--json"], sessions_both_zellij_named).on(On::Linux),
    case("sessions-on-windows", &["resume", "--json"], sessions_both_on_windows).on(On::Windows),
    // --- git ---
    case("git-fails", &["resume", "--json"], git_fails).departs(GIT_CLEAN),
    case("git-fails-printing-on-stdout", &["resume", "--json"], git_fails_printing)
        .departs("decided 2026-12-16 (5): the Python reads any stdout of git as dirty, whatever its status; natively a git that fails is unknown whatever it printed: `dirty` null in JSON, `?` in the lines, said on stderr once"),
    case("git-does-not-answer", &["resume", "--json"], git_slow)
        .note("git answers after 4 s; the Python waits 3")
        .departs(GIT_CLEAN),
    case("git-absent", &["resume", "--json"], git_absent).departs(GIT_CLEAN),
    // --- notes, read ---
    case("note-not-utf8", &["resume", "--json"], note_not_utf8).departs(L9_TRACEBACK),
    case("note-crlf", &["resume", "--json"], note_crlf).decided(CRLF),
    case("note-unreadable", &["resume", "--json"], note_unreadable)
        .on(On::Unix)
        .departs(L9_TRACEBACK),
    case("note-a-directory", &["resume", "--json"], note_a_directory).departs(L9_TRACEBACK),
    case("note-through-a-link", &["resume", "--json"], note_a_link)
        .on(On::Unix)
        .departs("decided 2026-12-16 (6B): the Python reads what a note that is a link points to; natively a note that is a link, junction or other reparse point is refused for reading, the reason said, and the project listed without its note; nothing is changed or removed"),
    // --- notes, written ---
    case("note-for-a-name", &["resume", "alpha", "--note", "look again"], projects)
        .then(&[&["resume", "--json"]]),
    case("note-here", &["resume", "--note", "from inside"], note_here),
    case("note-here-not-a-repository", &["resume", "--note", "plain"], note_here_plain),
    case("note-here-the-checkout", &["resume", "--note", "the checkout"], note_here_checkout),
    case("note-here-the-home", &["resume", "--note", "home"], note_here_home).decided(HOME_NOTE),
    case("note-replaced", &["resume", "alpha", "--note", "the new note"], note_existing),
    case("note-empty", &["resume", "alpha", "--note", ""], note_existing)
        .then(&[&["resume", "--list"]])
        .decided(EMPTY_NOTE),
    case("note-text", &["resume", "alpha", "--note", "two\nlines \u{1f600}\tand a tab"], projects)
        .then(&[&["resume", "--list"]]),
    case("note-not-unicode", &["resume", "alpha", "--note", "caf<FF>"], projects)
        .on(On::Linux)
        .departs(NOT_UNICODE),
    case("note-a-unique-part", &["resume", "gam", "--note", "part"], projects),
    case("note-several", &["resume", "projects", "--note", "which"], projects),
    case("note-no-such", &["resume", "nothing-like-it", "--note", "x"], projects),
    case("note-a-path", &["resume", "<NATIVE:home/projects/alpha/src>", "--note", "by path"], projects),
    case("note-zoxide", &["resume", "faraway", "--note", "zoxide"], note_zoxide),
    case("note-session-name", &["resume", "<SESSION:home/projects/alpha:alpha>", "--note", "by name"], projects),
    case("note-linked-worktree", &["resume", "alpha-alpha-wt", "--note", "worktree"], projects),
    case("note-registry-not-json", &["resume", "alpha", "--note", "x"], registry_not_json)
        .departs(NOTE_REGISTRY),
    case("note-registry-another-version", &["resume", "alpha", "--note", "x"], registry_another_version)
        .departs(NOTE_REGISTRY),
    case("note-registry-not-an-object", &["resume", "alpha", "--note", "x"], note_registry_not_an_object)
        .departs(NOTE_REFUSED),
    case("note-registry-cannot-be-written", &["resume", "alpha", "--note", "x"], note_registry_unwritable)
        .on(On::Unix)
        .departs(NOTE_PARTIAL),
    case("note-notes-directory-a-file", &["resume", "alpha", "--note", "x"], note_notes_a_file)
        .departs("M3: the Python stops with a traceback; natively the refusal is said and nothing is written"),
    case("note-name-of-another-directory", &["resume", "alpha", "--note", "x"], registry_name_of_another)
        .departs(NAME_TAKEN),
    // --- an explicit project: `ws open` in the binary ---
    case("open-a-label", &["resume", "alpha"], openable),
    case("open-a-unique-part", &["resume", "gam"], openable),
    case("open-several", &["resume", "projects"], openable),
    case("open-no-such", &["resume", "nothing-like-it"], openable),
    case("open-a-path", &["resume", "<NATIVE:home/projects/alpha/src>"], openable),
    case("open-zoxide", &["resume", "faraway"], open_zoxide),
    case("open-a-session-name", &["resume", "<SESSION:home/projects/alpha:alpha>"], openable),
    case("open-a-word-beginning-with-a-dash", &["resume", "--", "-x"], openable),
    case("open-linked-worktree", &["resume", "alpha-alpha-wt"], openable),
    case("open-cd", &["resume", "--cd", "alpha"], openable),
    case("open-tab", &["resume", "--tab", "alpha"], open_in_wezterm),
    case("open-attach", &["resume", "alpha"], open_attach).on(On::Linux),
    case("open-with-zellij", &["resume", "alpha"], open_with_zellij).on(On::Linux),
    case("open-without-a-binary", &["resume", "alpha"], openable).alone(),
    case("open-from-a-binary-too-old", &["resume", "alpha"], too_old).alone(),
    // --- the picker ---
    case("pick-a-row", &["resume"], pick_alpha).transitional(DOUBLE),
    case("pick-a-row-cd-tab", &["resume", "--cd", "--tab"], pick_alpha).transitional(DOUBLE),
    case("pick-cancelled", &["resume"], pick_cancel),
    case("pick-nothing-matches", &["resume"], pick_none),
    case("pick-prints-nothing", &["resume"], pick_nothing_printed),
    case("pick-a-row-never-offered", &["resume"], pick_unoffered),
    case("pick-two-rows", &["resume"], pick_two_rows),
    case("pick-directory-vanished", &["resume"], pick_vanished),
    case("pick-directory-replaced-by-a-directory", &["resume"], pick_replaced_by_a_directory)
        .departs(L8)
        .transitional(DOUBLE),
    case("pick-directory-replaced-by-a-file", &["resume"], pick_replaced_by_a_file),
    case("pick-directory-replaced-by-a-link", &["resume"], pick_replaced_by_a_link)
        .on(On::Unix)
        .departs(L8)
        .transitional(DOUBLE),
    case("pick-directory-unreadable", &["resume"], pick_unreadable)
        .on(On::Unix)
        .departs(L8_UNREADABLE)
        .transitional(DOUBLE)
        .pinned(EXISTS),
    case("pick-parent-not-searchable", &["resume"], pick_parent_unsearchable)
        .on(On::Unix)
        .departs(L8_UNREADABLE)
        .pinned(EXISTS),
    case("pick-nested-directory", &["resume"], pick_nested_unique).transitional(DOUBLE),
    case("pick-nested-directory-name-not-unique", &["resume"], pick_nested_not_unique)
        .departs(NOT_UNIQUE),
    case("pick-linked-worktree", &["resume"], pick_linked_worktree).transitional(DOUBLE),
    case("pick-at-a-terminal-without-fzf", &["resume"], pick_without_fzf),
    case("pick-list-at-a-terminal", &["resume", "--list"], pick_list),
    case("pick-json-at-a-terminal", &["resume", "--json"], pick_list),
    // --- the parser, through the binary ---
    case("help", &["resume", "--help"], projects),
    case("two-projects", &["resume", "alpha", "beta"], projects),
    case("note-without-text", &["resume", "--note"], projects),
];

/// Windows: the test's own pid (asked of the system's `tasklist`), one answered by the test
/// (simulated: no such process; never put to the system), another host's, and values that
/// are no pid (never asked).
fn running_jobs_windows(world: &World) {
    projects(world);
    let alpha = json_path(world, "home/projects/alpha");
    running(world, 1, &alpha, "<LIVE>");
    running(world, 2, &alpha, "4194304");
    let mut other = RUNNING.to_vec();
    other.extend_from_slice(&[("pid", "<LIVE>"), ("host", "\"another-host\"")]);
    record(world, 3, &alpha, &other);
    for (n, value) in [
        (5, "0"),
        (6, "-1"),
        (7, "true"),
        (8, "\"<LIVE>\""),
        (9, "<LIVE>.5"),
        (10, "4294967296"),
    ] {
        running(world, n, &alpha, value);
    }
    // (The seam answered the Python for 4194304, no such process: the record says so.
    // Natively that record is left out on Windows, `native_setup`.)
}

/// A file the run finds closed (mode 000): closed only while `ws` runs, so that what the
/// world holds can be read before and after (`observe`, `Closed`).
fn close(world: &World, under: &str) {
    let file = world.root.join("work/close");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    text.push_str(under);
    text.push('\n');
    std::fs::write(file, text).unwrap();
}

/// What `close` listed, closed for as long as this lives, then given its mode back.
struct Closed<'a> {
    world: &'a World,
    modes: Vec<(String, u32)>,
}

impl<'a> Closed<'a> {
    fn now(world: &'a World) -> Closed<'a> {
        let listed = std::fs::read_to_string(world.root.join("work/close")).unwrap_or_default();
        let mut modes = Vec::new();
        for under in listed.lines() {
            modes.push((under.to_string(), mode_of(world, under)));
            set_mode(world, under, 0o000);
        }
        Closed { world, modes }
    }
}

impl Drop for Closed<'_> {
    fn drop(&mut self) {
        for (under, mode) in &self.modes {
            set_mode(self.world, under, *mode);
        }
    }
}

#[cfg(unix)]
fn mode_of(world: &World, under: &str) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(world.root.join(under))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

#[cfg(not(unix))]
fn mode_of(_: &World, _: &str) -> u32 {
    0
}

#[cfg(unix)]
fn set_mode(world: &World, under: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        world.root.join(under),
        std::fs::Permissions::from_mode(mode),
    )
    .unwrap();
}

#[cfg(not(unix))]
fn set_mode(_: &World, _: &str, _: u32) {}

// --- the transcript -----------------------------------------------------------------------

/// Gives back what a case closed (modes), so the world can be removed.
struct Leaving<'a>(&'a World);

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        opened_again(&self.0.root);
    }
}

fn opened_again(dir: &Path) {
    let Ok(meta) = dir.symlink_metadata() else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let wanted = if meta.is_dir() { 0o700 } else { 0o600 };
        if meta.permissions().mode() & wanted != wanted {
            let _ = std::fs::set_permissions(
                dir,
                std::fs::Permissions::from_mode(meta.permissions().mode() | wanted),
            );
        }
    }
    if meta.is_dir() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            opened_again(&entry.path());
        }
    }
}

/// A world made where a repository encloses it would be inside a project; a world whose
/// path would be quoted, or holds a word a case looks for, would change what is printed.
fn refuse_a_misleading_place(world: &World) {
    for dir in world.root.ancestors().skip(1) {
        assert!(
            !dir.join(".git").exists(),
            "{} is inside a repository ({}): set TMPDIR to a directory outside one",
            world.root.display(),
            dir.display()
        );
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
        "{root}: the temporary directory's path would be quoted: run with a plain TMPDIR"
    );
    let lower = root.to_lowercase();
    for word in [
        "projects",
        "alpha",
        "gam",
        "faraway",
        "nothing-like-it",
        "src",
    ] {
        assert!(
            !lower.contains(word),
            "{root}: holds {word:?}, which a case looks for: run with another TMPDIR"
        );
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
    // The test's own: the seam, its switches at the root, the hand-back file.
    state.retain(|path, _| !path.starts_with("work/") && path.contains('/'));
    state
}

/// `state_of`, as a record frozen before 0.1.20 is compared with it: less the one exclusion
/// of the owner's amended J11 (`worlds::left_out_of_frozen_records`: the registry's lock file,
/// while it is an empty ordinary file at `state/workspaces.lock`), and nothing else.
fn compared_state_of(world: &World) -> State {
    worlds::as_frozen_records_saw_it(&state_of(world))
}

/// The one exclusion, as this file's comparison makes it: the lock file left out only while
/// it is an empty ordinary file at `state/workspaces.lock`; with something in it, or a
/// directory or (Unix) a link there, it is compared like anything else; nothing else is
/// left out.
#[test]
fn the_lock_file_is_the_one_thing_the_records_are_not_compared_with() {
    let world = World::build("lock-file", "compared", &|world: &World| {
        world.write("state/workspaces.json", "{}\n");
        world.write("state/notes/x.txt", "");
    });
    let lock = world.root.join("state").join("workspaces.lock");
    assert_eq!(compared_state_of(&world), state_of(&world));
    world.write(worlds::LOCK_FILE, "");
    let mut all = state_of(&world);
    assert!(all.contains_key(worlds::LOCK_FILE));
    all.remove(worlds::LOCK_FILE);
    assert_eq!(compared_state_of(&world), all);
    world.write(worlds::LOCK_FILE, "x");
    assert!(compared_state_of(&world).contains_key(worlds::LOCK_FILE));
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    assert!(compared_state_of(&world).contains_key("state/workspaces.lock/"));
    std::fs::remove_dir(&lock).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("workspaces.json", &lock).unwrap();
        assert!(compared_state_of(&world).contains_key(worlds::LOCK_FILE));
        std::fs::remove_file(&lock).unwrap();
    }
}

/// `World::list`'s rule (`worlds::listed_as`), given the facts each system gives, so that every
/// rule is held on every system: only an ordinary file is ever listed (and read) as a file.
/// The reparse attribute without std calling the entry a link (std calls such a file a file:
/// a cloud placeholder, a deduplicated file, another product's tag) is never a file, nor a
/// directory, whatever other attributes it has; a link (Unix; on Windows a symbolic link or a
/// junction, whose attributes say reparse point too) is a link; a pipe, a socket or a device
/// is special even if a file were also said; an ordinary file or directory is what it is.
#[test]
fn only_an_ordinary_file_is_listed_as_a_file() {
    use worlds::{EntryFacts, Listed, listed_as};
    const REPARSE: u32 = worlds::FILE_ATTRIBUTE_REPARSE_POINT;
    // FILE_ATTRIBUTE_DIRECTORY, _ARCHIVE, _NORMAL, _SPARSE_FILE, _OFFLINE, _PINNED,
    // _RECALL_ON_DATA_ACCESS.
    const DIRECTORY: u32 = 0x10;
    const ARCHIVE: u32 = 0x20;
    const NORMAL: u32 = 0x80;
    const SPARSE: u32 = 0x200;
    const OFFLINE: u32 = 0x1000;
    const PINNED: u32 = 0x0008_0000;
    const RECALL: u32 = 0x0040_0000;
    let file = EntryFacts {
        is_file: true,
        ..EntryFacts::default()
    };
    let directory = EntryFacts {
        is_dir: true,
        ..EntryFacts::default()
    };
    let link = EntryFacts {
        is_symlink: true,
        ..EntryFacts::default()
    };

    for attributes in [0, ARCHIVE, NORMAL, ARCHIVE | SPARSE] {
        let facts = EntryFacts { attributes, ..file };
        assert_eq!(listed_as(facts), Listed::File, "{facts:?}");
    }
    for attributes in [0, DIRECTORY] {
        let facts = EntryFacts {
            attributes,
            ..directory
        };
        assert_eq!(listed_as(facts), Listed::Directory, "{facts:?}");
    }
    for attributes in [0, REPARSE | ARCHIVE, REPARSE | DIRECTORY] {
        let facts = EntryFacts { attributes, ..link };
        assert_eq!(listed_as(facts), Listed::Link, "{facts:?}");
    }
    let reparse = Listed::Special("a reparse point that is not a link");
    for attributes in [
        REPARSE,
        REPARSE | ARCHIVE,
        REPARSE | NORMAL,
        REPARSE | ARCHIVE | SPARSE,
        REPARSE | ARCHIVE | OFFLINE,
        REPARSE | ARCHIVE | RECALL,
        REPARSE | ARCHIVE | PINNED,
    ] {
        for facts in [
            EntryFacts { attributes, ..file },
            EntryFacts {
                attributes: attributes | DIRECTORY,
                ..directory
            },
            EntryFacts {
                attributes,
                ..EntryFacts::default()
            },
        ] {
            assert_eq!(listed_as(facts), reparse, "{facts:?}");
            assert_ne!(listed_as(facts), Listed::File, "{facts:?}");
        }
    }
    for what in [
        "a named pipe",
        "a socket",
        "a character device",
        "a block device",
    ] {
        for facts in [
            EntryFacts {
                special: Some(what),
                ..EntryFacts::default()
            },
            EntryFacts {
                special: Some(what),
                ..file
            },
        ] {
            assert_eq!(listed_as(facts), Listed::Special(what), "{facts:?}");
        }
    }
    assert_eq!(
        listed_as(EntryFacts::default()),
        Listed::Special("neither a file, a directory nor a link")
    );

    // And the facts this system gives of its own entries.
    let world = World::build("lock-file", "facts", &|world: &World| {
        world.write("state/workspaces.lock", "");
    });
    let of = |path: &Path| listed_as(EntryFacts::of(&std::fs::symlink_metadata(path).unwrap()));
    let state = world.root.join("state");
    assert_eq!(of(&state.join("workspaces.lock")), Listed::File);
    assert_eq!(of(&state), Listed::Directory);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("workspaces.lock", state.join("a-link")).unwrap();
        assert_eq!(of(&state.join("a-link")), Listed::Link);
    }
}

/// Unix: a named pipe at the lock file's path is listed at once and never opened (a read of
/// it would wait for a writer that never comes), as what it is, and is not the lock file the
/// comparison with the records leaves out.
#[cfg(unix)]
#[test]
fn a_named_pipe_at_the_lock_files_path_is_never_read_or_left_out() {
    let world = World::build("lock-file", "pipe", &|world: &World| {
        world.write("state/workspaces.json", "{}\n");
    });
    let lock = world.root.join("state").join("workspaces.lock");
    let made = std::ffi::CString::new(lock.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a NUL-terminated path of this test's own.
    assert_eq!(unsafe { libc::mkfifo(made.as_ptr(), 0o600) }, 0);
    // Listed in a thread of its own, so that a listing that opened the pipe fails the test
    // instead of waiting forever.
    let root = world.root.clone();
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Another handle on the same world, never dropped: only `world` removes it.
        let same = std::mem::ManuallyDrop::new(World { root });
        let _ = said.send((state_of(&same), compared_state_of(&same)));
    });
    let (all, compared) = heard
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("the listing did not end in 30 s: it opened the named pipe");
    let pipe = Content::Special("a named pipe".to_string());
    assert!(
        matches!(all.get(worlds::LOCK_FILE), Some((content, _)) if *content == pipe),
        "{all:?}"
    );
    assert!(!worlds::left_out_of_frozen_records(
        worlds::LOCK_FILE,
        &pipe
    ));
    assert_eq!(compared, all, "the pipe was left out");
    std::fs::remove_file(&lock).unwrap();
}

/// Windows: a real reparse point that is not a link at the lock file's path (an empty file
/// given a third-party reparse tag, `FSCTL_SET_REPARSE_POINT`) has the reparse attribute and
/// is not what std calls a link (std calls it a file, which `World::list` used to open and
/// read: with no filter for this tag that read would most likely have failed, while one a
/// filter serves, such as a cloud placeholder or a deduplicated file, would have been read as
/// its content, empty or not); it is listed as what it is, never read, and the comparison with the records
/// does not leave it out. With its reparse point deleted again, it is the empty ordinary file
/// that is left out. A tag that cannot be set fails the test: nothing here is skipped.
#[cfg(windows)]
#[test]
fn a_reparse_point_that_is_not_a_link_at_the_lock_files_path_is_never_read_or_left_out() {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            device: *mut std::ffi::c_void,
            code: u32,
            in_buffer: *const std::ffi::c_void,
            in_size: u32,
            out_buffer: *mut std::ffi::c_void,
            out_size: u32,
            returned: *mut u32,
            overlapped: *mut std::ffi::c_void,
        ) -> i32;
    }

    // CTL_CODE(FILE_DEVICE_FILE_SYSTEM (9), 41 and 43, METHOD_BUFFERED, FILE_ANY_ACCESS).
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const FSCTL_DELETE_REPARSE_POINT: u32 = 0x0009_00AC;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    // The tag: a valid third-party one. A reparse tag's high 16 bits are, from bit 31: M (a
    // Microsoft tag), R (reserved), N (a name surrogate: what std calls a link), R (reserved;
    // D in newer headers), then 12 reserved bits; all must be 0 for a non-Microsoft tag. The
    // low 16 bits are the tag's value, where 0, 1 (and 2, `IO_REPARSE_TAG_RESERVED_RANGE` in
    // newer headers) are reserved and invalid (`IsReparseTagValid`: no bit outside
    // 0xF000FFFF, and above the reserved range). 0x00007357: M = 0, N = 0, the reserved bits
    // 0, the value 0x7357; not a Microsoft tag (so no Microsoft filter handles it, and a
    // REPARSE_GUID_DATA_BUFFER with a GUID is what such a tag is set with) and not a name
    // surrogate (so std does not call it a link).
    const TAG: u32 = 0x0000_7357;

    /// `GUID`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }
    /// A fixed GUID, this test's own: {73570001-2026-1218-8A5E-726570617273}.
    const GUID: Guid = Guid {
        data1: 0x7357_0001,
        data2: 0x2026,
        data3: 0x1218,
        data4: [0x8a, 0x5e, 0x72, 0x65, 0x70, 0x61, 0x72, 0x73],
    };
    /// `REPARSE_GUID_DATA_BUFFER`, with eight bytes of data.
    #[repr(C)]
    struct ReparseGuidData {
        tag: u32,
        length: u16,
        reserved: u16,
        guid: Guid,
        data: [u8; 8],
    }
    /// `REPARSE_GUID_DATA_BUFFER_HEADER_SIZE`: all of it before the data.
    const HEADER: usize = std::mem::offset_of!(ReparseGuidData, data);
    assert_eq!(HEADER, 24);

    /// `code` asked of the file at `path`, opened as itself (never followed) with write
    /// access, with the first `size` bytes of `buffer` as its input.
    fn control(
        path: &Path,
        code: u32,
        buffer: &ReparseGuidData,
        size: usize,
    ) -> std::io::Result<()> {
        assert!(size <= std::mem::size_of::<ReparseGuidData>());
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let mut returned = 0u32;
        // SAFETY: a handle held open here; an input buffer of at least `size` bytes, read
        // only; no output buffer; not overlapped, so the count returned is given a place.
        let done = unsafe {
            DeviceIoControl(
                file.as_raw_handle().cast(),
                code,
                std::ptr::from_ref(buffer).cast(),
                size as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if done == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    let world = World::build("lock-file", "reparse", &|world: &World| {
        world.write("state/workspaces.json", "{}\n");
        world.write("state/workspaces.lock", "");
    });
    let lock = world.root.join("state").join("workspaces.lock");
    let set = ReparseGuidData {
        tag: TAG,
        length: 8,
        reserved: 0,
        guid: GUID,
        data: *b"ws-test\0",
    };
    if let Err(error) = control(
        &lock,
        FSCTL_SET_REPARSE_POINT,
        &set,
        std::mem::size_of::<ReparseGuidData>(),
    ) {
        panic!(
            "FSCTL_SET_REPARSE_POINT with the tag {TAG:#010x} on {} failed: {error}. The case \
             this test holds could not be made, and it is not skipped",
            lock.display()
        );
    }
    let meta = std::fs::symlink_metadata(&lock).unwrap();
    assert_ne!(
        meta.file_attributes() & worlds::FILE_ATTRIBUTE_REPARSE_POINT,
        0,
        "{:#x}",
        meta.file_attributes()
    );
    assert!(!meta.file_type().is_symlink(), "{meta:?}");
    println!(
        "a reparse point of the tag {TAG:#010x}: attributes {:#x}; std's is_file {}, is_dir {}, \
         is_symlink {}",
        meta.file_attributes(),
        meta.file_type().is_file(),
        meta.file_type().is_dir(),
        meta.file_type().is_symlink()
    );
    let special = Content::Special("a reparse point that is not a link".to_string());
    let all = state_of(&world);
    assert!(
        matches!(all.get(worlds::LOCK_FILE), Some((content, _)) if *content == special),
        "{all:?}"
    );
    assert!(!worlds::left_out_of_frozen_records(
        worlds::LOCK_FILE,
        &special
    ));
    assert_eq!(
        compared_state_of(&world),
        all,
        "the reparse point was left out"
    );

    let delete = ReparseGuidData { length: 0, ..set };
    if let Err(error) = control(&lock, FSCTL_DELETE_REPARSE_POINT, &delete, HEADER) {
        panic!(
            "FSCTL_DELETE_REPARSE_POINT on {} failed: {error}",
            lock.display()
        );
    }
    let meta = std::fs::symlink_metadata(&lock).unwrap();
    assert_eq!(
        meta.file_attributes() & worlds::FILE_ATTRIBUTE_REPARSE_POINT,
        0
    );
    let all = state_of(&world);
    assert!(
        matches!(all.get(worlds::LOCK_FILE), Some((Content::File(bytes), _)) if bytes.is_empty()),
        "{all:?}"
    );
    assert!(!compared_state_of(&world).contains_key(worlds::LOCK_FILE));
}

/// Each stand-in's record of calls, the picker's rows, what the seam answered or did.
fn records_of(world: &World) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(world.root.join("fake"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let title = if let Some(tool) = name.strip_suffix(".calls") {
            format!("started: {tool}")
        } else if let Some(tool) = name.strip_suffix(".offered") {
            format!("rows offered to the picker ({tool})")
        } else if name == "liveness.asked" {
            "the Python's liveness question (the seam)".to_string()
        } else if name == "between.done" {
            "made between the pick and its use (the seam)".to_string()
        } else if name == "owned.asked" {
            "handed to the ws binary (core.owned), one argument a line (the seam)".to_string()
        } else {
            continue;
        };
        let bytes = std::fs::read(entry.path()).unwrap_or_default();
        found.insert(title, bytes);
    }
    found
}

fn hand_back(world: &World) -> Vec<u8> {
    std::fs::read(world.root.join("out/ws-out")).unwrap_or_default()
}

/// The six digits a session name ends in, for every directory of a world (each is the hash
/// of that directory's resolved path, new in every run), and that directory: only these are
/// hidden, each by the directory it is of, so a record shows which directory a session name,
/// note or registry key was made from.
fn digits_of(world: &World, into: &mut BTreeMap<String, String>) {
    fn walk(root: &Path, dir: &Path, into: &mut BTreeMap<String, String>) {
        if let Ok(name) = ws::workspace::identity::session_name(dir, OsStr::new("x")) {
            let under = dir
                .strip_prefix(root)
                .unwrap_or(dir)
                .to_string_lossy()
                .replace('\\', "/");
            into.entry(name[name.len() - 6..].to_string())
                .or_insert(under);
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
                walk(root, &path, into);
            }
        }
    }
    for part in ["home", "elsewhere", "work", "missing"] {
        walk(&world.root, &world.root.join(part), into);
    }
}

/// `-` and six hexadecimal digits at the end of a word, where the digits are a directory's
/// of this world: `-<digits of that directory>`.
fn settle_digits(text: &str, known: &BTreeMap<String, String>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < bytes.len() {
        let of = (bytes[at] == b'-'
            && at + 7 <= bytes.len()
            && bytes[at + 1..at + 7]
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            && bytes
                .get(at + 7)
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'-' && *b != b'_'))
        .then(|| known.get(&text[at + 1..at + 7]))
        .flatten();
        if let Some(under) = of {
            out.push_str(&format!("-<digits of {under}>"));
            at += 7;
        } else {
            let c = text[at..].chars().next().unwrap();
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

/// A time this run wrote: `2026-12-11T09:00:00+00:00` that was in no file of the world
/// before, within two days of now. Anything else stays as it is and is seen.
fn settle_times(text: &str, before: &BTreeSet<String>) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < bytes.len() {
        if let Some(stamp) = text.get(at..at + 25)
            && stamp.ends_with("+00:00")
            && stamp.as_bytes()[10] == b'T'
            && stamp
                .bytes()
                .enumerate()
                .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19 | 22) || b.is_ascii_digit())
            && seconds_of(stamp).is_some_and(|then| (now - then).abs() < 2 * 86_400)
            && !before.contains(stamp)
        {
            out.push_str("<now, UTC to the second>");
            at += 25;
            continue;
        }
        let c = text[at..].chars().next().unwrap();
        out.push(c);
        at += c.len_utf8();
    }
    out
}

/// A traceback ends at its exception's line: the notes Python 3.13 and later may add after
/// it (3.14 adds one to a `TypeError` from `dict()`) are the interpreter's own and differ
/// between versions, so they are left out.
fn without_notes(err: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(err);
    let Some(at) = text.find("Traceback (most recent call last):") else {
        return err.to_vec();
    };
    let lines: Vec<&str> = text[at..].lines().collect();
    let exception = lines.iter().rposition(|line| {
        let name = line.split(':').next().unwrap_or("");
        !line.starts_with(' ')
            && !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            && (name.ends_with("Error") || name.ends_with("Exception") || name.ends_with("Exit"))
    });
    match exception {
        Some(last) => format!("{}{}\n", &text[..at], lines[..=last].join("\n")).into_bytes(),
        None => err.to_vec(),
    }
}

/// The pid in the name of the Python's temporary file (`.<name>.ws-tmp-<pid>`): `<pid>`.
fn settle_temporary(text: &str) -> String {
    const MARK: &str = ".ws-tmp-";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(MARK) {
        let (head, tail) = rest.split_at(at + MARK.len());
        out.push_str(head);
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            out.push_str("<pid>");
        }
        rest = &tail[digits..];
    }
    out.push_str(rest);
    out
}

/// Every time of that form in the world's files before a run.
fn stamps_of(state: &State) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (content, _) in state.values() {
        if let Content::File(bytes) = content {
            let text = String::from_utf8_lossy(bytes);
            for (at, _) in text.match_indices("+00:00") {
                if at >= 19
                    && let Some(stamp) = text.get(at - 19..at + 6)
                {
                    found.insert(stamp.to_string());
                }
            }
        }
    }
    found
}

/// `2026-12-11T09:08:07+00:00` as seconds since 1970 (the civil-date arithmetic, no
/// library: this file's own clock check must not lean on the code under test).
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

fn shown_words(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|arg| format!("{arg:?}")).collect();
    args.join(" ")
}

/// A case's words for this world: `<NATIVE:dir>` a directory of the world as the Python
/// writes it, `<SESSION:dir:label>` its session name, `<FF>` a byte that is not UTF-8.
fn words(args: &[&str], world: &World) -> Vec<OsString> {
    args.iter()
        .map(|arg| {
            let mut text = arg.to_string();
            if let Some(rest) = text.strip_prefix("<NATIVE:") {
                text = native(world, rest.trim_end_matches('>'));
            } else if let Some(rest) = text.strip_prefix("<SESSION:") {
                let (under, label) = rest.trim_end_matches('>').split_once(':').unwrap();
                text = session(world, under, label);
            }
            #[cfg(unix)]
            if text.contains("<FF>") {
                use std::os::unix::ffi::OsStringExt;
                let bytes = text.replace("<FF>", "\u{0}").into_bytes();
                let bytes: Vec<u8> = bytes
                    .into_iter()
                    .map(|b| if b == 0 { 0xff } else { b })
                    .collect();
                return OsString::from_vec(bytes);
            }
            OsString::from(text)
        })
        .collect()
}

fn header(case: &Case) -> String {
    let mut out = format!("# ws {}\n", shown_words(case.args));
    out.push_str(match case.through {
        Through::Binary => "# through: the ws binary of this tree (the release inputs of 0.1.18), which forwards resume to the Python\n",
        Through::Python => "# through: the Python alone (ws.py), with no ws binary behind it\n",
    });
    if !case.note.is_empty() {
        out.push_str(&format!("# {}\n", case.note));
    }
    if !case.departs.is_empty() {
        out.push_str(&format!("# not a native requirement: {}\n", case.departs));
    }
    if !case.transitional.is_empty() {
        out.push_str(&format!("# transitional: {}\n", case.transitional));
    }
    if !case.decided.is_empty() {
        out.push_str(&format!(
            "# kept, decided by the owner (2026-12-16): {}\n",
            case.decided
        ));
    }
    if !case.pinned.is_empty() {
        out.push_str(&format!(
            "# compared only under the pinned Python (3.14): {}\n",
            case.pinned
        ));
    }
    out
}

/// What a case's run must not get from whoever runs the tests: the terminal's width and
/// height (argparse wraps its help to `COLUMNS`) and any of herdr-core's own variables that
/// the case does not set itself.
fn not_inherited(command: &mut Command) {
    command.env_remove("COLUMNS").env_remove("LINES");
    // (What a case sets itself, `HC_TERMINAL_ID` say, stays.)
    let set: Vec<std::ffi::OsString> = command
        .get_envs()
        .filter(|(_, value)| value.is_some())
        .map(|(name, _)| name.to_os_string())
        .collect();
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("HC_")
            && !set.contains(&name)
        {
            command.env_remove(&name);
        }
    }
}

/// Modes the seam changed between the pick and its use, given back as soon as `ws` returns.
fn given_back(world: &World) {
    let file = world.root.join("work/restore");
    let Ok(listed) = std::fs::read_to_string(&file) else {
        return;
    };
    for line in listed.lines() {
        let (under, mode) = line.split_once('\t').expect("path and mode");
        set_mode(
            world,
            under,
            u32::from_str_radix(mode, 8).expect("an octal mode"),
        );
    }
    std::fs::remove_file(file).unwrap();
}

/// Windows: a program `resume` and `ws open` can start is looked for in the starting
/// program's directory and the system's directories before PATH (and in the working
/// directory, which is the world's) (by
/// CreateProcess for the Python, by the standard library for the binary): none of them may
/// hold one, so that only the world's stand-ins (or nothing) can be started. (`tasklist` is in
/// the system's directory; the seam intercepts the Python's question before it is started.)
#[cfg(windows)]
fn refuse_a_program_found_before_path(case: &str, python: &Path) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for program in [python, Path::new(worlds::WS)] {
        if let Some(parent) = program.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        dirs.push(system.join("System32"));
        dirs.push(system.join("System"));
        dirs.push(system);
    }
    for dir in &dirs {
        for name in [
            "git",
            "zoxide",
            "fzf",
            "hc",
            "zellij",
            "pueue",
            "wezterm",
            "wt",
            "mise",
            "herdr-core",
            "ws-test-editor",
        ] {
            let file = dir.join(format!("{name}.exe"));
            assert!(
                !file.is_file(),
                "{case}: {} would be started before the world's PATH is searched",
                file.display()
            );
        }
    }
}

#[cfg(not(windows))]
fn refuse_a_program_found_before_path(_: &str, _: &Path) {}

// Until stage 2.6c the Python was observed here too: started as the released 0.1.18 started
// it when it forwarded `resume` (`forwarded`, with that release's `WS_NATIVE`, or the
// released 0.1.18 itself when `WS_REFERENCE_WS_0_1_18` named it, checked by its SHA-256),
// with what the seam was set up to do said in the record's head (`seam_said`), and a running
// record of this host's refused unless the seam watched the Python's liveness question
// (`refuse_an_unwatched_liveness_question`). All of it went with the Python.

/// `ws <words>` run natively by this tree's binary in `world` (its Python the trap).
fn native_command(world: &World, words: &[OsString]) -> Command {
    let mut command = world.command("zsh", &[]);
    command.args(words);
    world.refuse_unless_isolated(&command);
    command
}

/// What natively takes the seam's place, for the steps between the list and the pick: the
/// picker's stand-in makes them (`wsfake`'s `between`), once the rows are offered and
/// before it answers.
fn natively(case: &Case, world: &World) {
    if let Ok(steps) = std::fs::read_to_string(world.root.join("between")) {
        world.write("fake/fzf.between", &steps);
        // Where the stand-in writes down the modes it changed (`work/restore`), which are
        // given back as soon as `ws` returns (`given_back`). (Until stage 2.6c the seam's own
        // file was there in every world that had steps, and so was this directory.)
        std::fs::create_dir_all(world.root.join("work")).unwrap();
    }
    refuse_an_unowned_liveness_question(case, world);
}

/// The binary answers "is this run still running?" itself (`records::runs::state`): it may
/// look at a running record's pid only where that is the test's own process, or (Linux) a
/// number above `PID_MAX_LIMIT` (4194304), which no process can have. Checked on the
/// records on disk before the binary starts.
fn refuse_an_unowned_liveness_question(case: &Case, world: &World) {
    let me = std::process::id();
    let runs = world.root.join("state/runs");
    for entry in std::fs::read_dir(&runs).into_iter().flatten().flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path().join("record.json")) else {
            continue;
        };
        let Ok(serde_json::Value::Object(record)) =
            serde_json::from_str::<serde_json::Value>(&text)
        else {
            continue;
        };
        if record.get("status").and_then(|s| s.as_str()) != Some("running") {
            continue;
        }
        // Only a whole number the system could hold is ever asked about.
        let Some(pid) = record
            .get("pid")
            .filter(|pid| pid.is_u64())
            .and_then(|pid| pid.as_u64())
        else {
            continue;
        };
        let askable = pid > 0
            && pid
                <= if cfg!(windows) {
                    u64::from(u32::MAX)
                } else {
                    i32::MAX as u64
                };
        let nobody = cfg!(target_os = "linux") && pid > 4_194_304;
        assert!(
            !askable || nobody || pid == u64::from(me),
            "{}: a running record names {pid}, which the binary would ask the system about \
             and which is not the test's own",
            case.name
        );
    }
}

/// What this tree's binary does with a case, natively, as a transcript of the record's
/// shape (its head says it is the binary's).
fn observe(case: &Case) -> String {
    let python = python().expect("a Python");
    // (A world is named by the case's place in CASES, not its name: a case's name holds
    // words other cases look for, and the world's path is in what they search.)
    let at = CASES
        .iter()
        .position(|each| std::ptr::eq(each, case))
        .expect("a case of CASES");
    let world = World::build(&format!("n{at}"), "rust", &native_setup(case));
    assert!(
        world.root.join("only-world-path").exists(),
        "{}: the machine's PATH must be kept out",
        case.name
    );
    let _leaving = Leaving(&world);
    refuse_a_misleading_place(&world);
    // (Made before the world is looked at: the binary's command line puts the trap for a
    // Python in the world, which is then part of what was there before.)
    natively(case, &world);
    let _ = world.command("zsh", &[]);
    let mut known = BTreeMap::new();
    digits_of(&world, &mut known);
    let live = std::process::id().to_string();
    let mut out = format!(
        "# ws {}\n# through: the ws binary of this tree, natively\n",
        shown_words(case.args)
    );
    for under in std::fs::read_to_string(world.root.join("work/close"))
        .unwrap_or_default()
        .lines()
    {
        let shown = settle_digits(under, &known);
        out.push_str(&format!("# closed (mode 000) while ws runs: {shown}\n"));
    }
    let mut runs: Vec<&[&str]> = vec![case.args];
    runs.extend(case.then);
    // (The times the world held before the first run: any other is this case's own.)
    let stamps = stamps_of(&state_of(&world));
    for (n, args) in runs.into_iter().enumerate() {
        if n > 0 {
            out.push_str(&format!("=== then: ws {}\n", shown_words(args)));
        }
        let state = compared_state_of(&world);
        let records = records_of(&world);
        let handed = hand_back(&world);
        let words = words(args, &world);
        let mut command = native_command(&world, &words);
        not_inherited(&mut command);
        world.refuse_unless_isolated(&command);
        refuse_a_program_found_before_path(case.name, python);
        let typed = std::fs::read(world.root.join("stdin")).ok();
        let output = {
            let _closed = Closed::now(&world);
            Held::start(command, typed, false).finish(case.name)
        };
        given_back(&world);
        if let Ok(refused) = std::fs::read_to_string(world.root.join("work/seam-refused")) {
            panic!(
                "{}: the seam refused a liveness question about a process that is not the test's:\n{refused}",
                case.name
            );
        }
        let after = compared_state_of(&world);
        digits_of(&world, &mut known);
        let settle = |bytes: &[u8]| -> Vec<u8> {
            let rooted = world.rooted(bytes);
            let rooted =
                transcript::replace(&rooted, python.display().to_string().as_bytes(), b"<PY>");
            match String::from_utf8(rooted) {
                Ok(text) => settle_temporary(&settle_times(&settle_digits(&text, &known), &stamps))
                    .into_bytes(),
                Err(error) => error.into_bytes(),
            }
        };
        out.push_str(&format!(
            "exit: {}\n",
            output
                .status
                .code()
                .map_or_else(|| "(ended by a signal)".to_string(), |c| c.to_string())
        ));
        let mut part = |title: &str, body: String| out.push_str(&format!("--- {title}\n{body}"));
        if !output.stdout.is_empty() {
            let stdout = settle(&output.stdout);
            if args.contains(&"--json") && output.status.success() {
                // The decided addition, taken out after it is checked (`as_recorded`), and
                // shown on its own when it holds anything.
                let (recorded, unverified) = as_recorded(case.name, &stdout);
                part("stdout", exact(&recorded));
                if !unverified.is_empty() {
                    part("unverified (natively, L4)", unverified);
                }
            } else {
                part("stdout", exact(&stdout));
            }
        }
        if !output.stderr.is_empty() {
            part(
                "stderr",
                exact(&settle_interpreter(&without_notes(&settle(&output.stderr)))),
            );
        }
        for (title, bytes) in records_of(&world) {
            let before = records.get(&title).map_or(0, Vec::len);
            if bytes.len() > before {
                let new = String::from_utf8_lossy(&bytes[before..]).replace("\r\n", "\n");
                let new = new
                    .replace(&format!("os.kill({live},"), "os.kill(<LIVE>,")
                    .replace(&format!("PID eq {live} "), "PID eq <LIVE> ");
                part(&title, exact(&settle(new.as_bytes())));
            }
        }
        let back = hand_back(&world);
        if back != handed {
            part("hand-back (WS_OUT)", exact(&settle(&back)));
        }
        for (path, (content, mode)) in &after {
            let title = match state.get(path) {
                None => "written",
                Some(old) if old != &(content.clone(), *mode) => "changed",
                Some(_) => continue,
            };
            let directory = matches!(content, Content::Directory);
            let body = match content {
                Content::Directory => String::new(),
                Content::Link(target) => format!("(a link to {target})\n"),
                // (No record holds one: it differs from any.)
                Content::Special(what) => format!("({what}, never read)\n"),
                Content::File(bytes) => exact(&settle(bytes)),
            };
            let path = String::from_utf8_lossy(&settle(path.as_bytes())).into_owned();
            part(
                &format!("{title}: {path}{}", mode_words(*mode, directory)),
                body,
            );
        }
        for path in state.keys().filter(|path| !after.contains_key(*path)) {
            let path = String::from_utf8_lossy(&settle(path.as_bytes())).into_owned();
            part(&format!("removed: {path}"), String::new());
        }
    }
    out
}

/// The native `--json`, as the Python's would be: each row's `unverified` (L4), which
/// every row must have, last, a list of run ids, taken out; and the JSON written again in
/// the Python's layout, which must give back the very bytes the binary printed (so nothing
/// the binary wrote is tidied away). Also what the rows' `unverified` held, a line a row
/// that holds anything (`<path>: <ids>`).
fn as_recorded(case: &str, stdout: &[u8]) -> (Vec<u8>, String) {
    use ws::core::json::{self, Json};
    let text = std::str::from_utf8(stdout)
        .unwrap_or_else(|_| panic!("{case}: the binary's JSON is not UTF-8"));
    let doc = json::read(text.trim_end_matches(['\r', '\n']))
        .unwrap_or_else(|why| panic!("{case}: the binary's JSON does not read: {why}"));
    // (Each line ending as the Python's text streams wrote it: `\r\n` on Windows.)
    let layout = |doc: &Json| json::write_indented(doc, 2).unwrap().replace('\n', NL);
    assert_eq!(
        layout(&doc),
        text,
        "{case}: the binary's JSON is not in the Python's layout"
    );
    let Json::Array(rows) = doc else {
        panic!("{case}: the binary's JSON is not a list");
    };
    let mut held = String::new();
    let mut plain = Vec::new();
    for row in rows {
        let Json::Object(mut members) = row else {
            panic!("{case}: a row is not an object");
        };
        let (name, value) = members
            .pop()
            .unwrap_or_else(|| panic!("{case}: an empty row"));
        assert_eq!(
            name, "unverified",
            "{case}: `unverified` is not a row's last member"
        );
        let Json::Array(ids) = value else {
            panic!("{case}: `unverified` is not a list");
        };
        let ids: Vec<String> = ids
            .iter()
            .map(|id| match id {
                Json::String(id) => id.clone(),
                other => panic!("{case}: `unverified` holds {other:?}"),
            })
            .collect();
        if !ids.is_empty() {
            let path = members
                .iter()
                .find(|(name, _)| name == "path")
                .and_then(|(_, path)| path.as_str())
                .unwrap_or_default()
                .to_string();
            held.push_str(&format!("{path}: {}\n", ids.join(" ")));
        }
        plain.push(Json::Object(members));
    }
    (layout(&Json::Array(plain)).into_bytes(), held)
}

/// The setup a case's native world is built with: its own, but for one: the Windows
/// `running-jobs` names a pid (4194304) that a Windows process can have and that the test
/// answered for the Python without asking the system; the binary would ask the system, so
/// natively that record is left out (the rest of the world is the case's).
fn native_setup(case: &Case) -> fn(&World) {
    if case.name == "running-jobs" && cfg!(windows) {
        running_jobs_windows_native
    } else {
        case.setup
    }
}

fn running_jobs_windows_native(world: &World) {
    running_jobs_windows(world);
    let left_out = world.root.join("state/runs").join(run_id(2));
    std::fs::remove_file(left_out.join("record.json")).unwrap();
    std::fs::remove_dir(left_out).unwrap();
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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/resume_reference")
}

fn record_of(case: &Case) -> PathBuf {
    let suffix = if cfg!(windows) {
        ".windows.snap"
    } else {
        ".snap"
    };
    directory().join(format!("{}{suffix}", case.name))
}

// --- the tests ------------------------------------------------------------------------------

// Until stage 2.6c `resume_does_as_its_records_say` ran every case of this system through the
// Python again (`observe` on the Python's side, under a Python the records were checked
// with, as an ordinary user with the umask 022 or 002) and compared it with its record, or
// wrote the records under `WS_BLESS_RESUME_REFERENCE=1`. It went with the Python: the records
// are frozen (`the_records_are_the_ones_the_python_wrote`), and the binary is held to each
// (`the_binary_does_as_the_records_say`).

/// A record names a case, a case that runs here has its record, every name is once for each
/// system, and each record, of either system, begins with the lines its case says
/// (`header`: the command, how it was observed, and its marks).
#[test]
fn every_record_has_its_case() {
    let mut names = BTreeSet::new();
    for case in CASES {
        for system in ["unix", "windows"] {
            let runs = match case.on {
                On::Both => true,
                On::Unix | On::Linux => system == "unix",
                On::Windows => system == "windows",
            };
            if runs {
                assert!(
                    names.insert((case.name, system)),
                    "{} twice for {system}",
                    case.name
                );
            }
        }
    }
    let entries = std::fs::read_dir(directory()).expect("the records");
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let windows = file.ends_with(".windows.snap");
        let name = file
            .strip_suffix(".windows.snap")
            .or_else(|| file.strip_suffix(".snap"))
            .unwrap_or(&file);
        let system = if windows { "windows" } else { "unix" };
        assert!(
            names.contains(&(name, system)),
            "{file}: no case of that name for that system"
        );
        // (`running-jobs` is two cases, one for each system.)
        let case = CASES
            .iter()
            .find(|case| {
                case.name == name
                    && match case.on {
                        On::Both => true,
                        On::Unix | On::Linux => !windows,
                        On::Windows => windows,
                    }
            })
            .expect("a case of that name for that system");
        let kept = std::fs::read_to_string(entry.path())
            .unwrap()
            .replace("\r\n", "\n");
        assert!(
            kept.starts_with(&header(case)),
            "{file}: does not begin with its case's lines:\n{}",
            header(case)
        );
    }
    for case in CASES.iter().filter(|case| here(case)) {
        assert!(record_of(case).exists(), "{}: no record", case.name);
    }
}

/// The records, frozen: what the Python wrote, held to a digest, so that none is changed,
/// added or removed (the parser record and the transcripts of both systems). Nothing
/// writes them any more (stage 2.6c). A record holds no carriage return; a Windows checkout
/// may put one before each line feed, and only that is undone, and only there.
#[test]
fn the_records_are_the_ones_the_python_wrote() {
    let manifest = |files: Vec<PathBuf>| -> (usize, String) {
        let mut files = files;
        files.sort_by_key(|file| file.file_name().unwrap().to_os_string());
        let mut all = Vec::new();
        for file in &files {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let raw = std::fs::read(file).unwrap();
            let mut bytes = Vec::with_capacity(raw.len());
            for (at, byte) in raw.iter().enumerate() {
                if !(cfg!(windows) && *byte == b'\r' && raw.get(at + 1) == Some(&b'\n')) {
                    bytes.push(*byte);
                }
            }
            assert!(
                !bytes.contains(&b'\r'),
                "{name}: a carriage return in a frozen record"
            );
            all.extend_from_slice(name.as_bytes());
            all.push(0);
            all.extend_from_slice(transcript::hex(&bytes).as_bytes());
            all.push(b'\n');
        }
        (files.len(), transcript::hex(&all))
    };
    let transcripts: Vec<PathBuf> = std::fs::read_dir(directory())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "snap"))
        .collect();
    assert_eq!(
        manifest(transcripts),
        (
            215,
            "17491b40a51756a06ade855c4c38e4759971cd231c43136938b6a3ed92d0472d".to_string()
        ),
        "a transcript of the Python's resume was added, removed or changed"
    );
    let parser =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/resume_args.json");
    assert_eq!(
        manifest(vec![parser]),
        (
            1,
            "d5580056761d844fd73acd9216d5ce69f94c95d4dca06780f996230cd8fd2d16".to_string()
        ),
        "the parser record was changed"
    );
}

// Until stage 2.6c `the_parser_record_is_what_the_python_says` had the Python's own parser of
// `resume` answer every command line again (`support/resume_args.py`) and compared it with the
// record (the words only under the pinned 3.14), or wrote it under
// `WS_BLESS_RESUME_REFERENCE=1`. Both went with the Python; the record is held to its digest
// above, and the binary's parser to every line of it
// (`the_binary_reads_every_command_line_as_the_record_says`).

/// The parser record is whole: its form, and every case naming an outcome it holds.
#[test]
fn the_parser_record_is_whole() {
    let record: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/phase2/resume_args.json")).unwrap();
    assert_eq!(record["python"], "3.14");
    assert_eq!(record["columns"], 80);
    let outcomes = record["outcomes"].as_array().unwrap();
    let cases = record["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 1476);
    for case in cases {
        assert_eq!(case[0], "resume");
        assert!((case[2].as_u64().unwrap() as usize) < outcomes.len());
    }
    for outcome in outcomes {
        assert!(
            outcome.get("parsed").is_some() || outcome.get("exit").is_some(),
            "{outcome}"
        );
    }
}

// Until stage 2.6c `the_seam_refuses_a_question_about_a_process_that_is_not_the_tests` held
// the observation seam to its default-deny (a liveness question about a pid it was not told
// of refused without the system being asked). The seam went with the Python it watched.

/// `resume` is not started from a world that could reach the machine's programs: the guard
/// holds for the binary (which runs it natively), for the Python as a forwarding binary
/// started it, for the released 0.1.18's command line, and for the Python alone. (The Python
/// that remains, `ws.py`, hands `resume` to a binary; its command lines are held all the same.)
#[test]
fn resume_is_not_started_from_a_world_that_is_not_closed_off() {
    let Some(python) = python() else {
        return;
    };
    let world = World::build("not-closed", "python", &|world: &World| {
        projects(world);
        let _ = std::fs::remove_file(world.root.join("only-world-path"));
    });
    let words = [OsString::from("resume"), OsString::from("--json")];
    for start in [
        Box::new(|| {
            world.binary_command(python, "zsh", &["resume", "--json"]);
        }) as Box<dyn Fn()>,
        Box::new(|| {
            native_command(&world, &words);
        }),
        Box::new(|| {
            world.forwarded_command(python, "zsh", &world.ws_py(), &words, &[]);
        }),
        Box::new(|| {
            world.released_command(Path::new(worlds::WS), python, "zsh", &words);
        }),
        Box::new(|| {
            world.python_command(python, "zsh", &["resume", "--json"]);
        }),
    ] {
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(start));
        assert!(refused.is_err(), "resume was let start from an open world");
    }
}

// --- natively (stage 2.6b) ------------------------------------------------------------------

/// A transcript without its header (the lines before the first run's `exit:` that begin
/// with `#`): how a case was observed, which differs between the sides.
fn body(transcript: &str) -> String {
    transcript
        .split_inclusive('\n')
        .skip_while(|line| line.starts_with('#'))
        .collect()
}

/// The sections of a transcript, by title, each run's apart: (run, title, body).
fn sections(transcript: &str) -> Vec<(usize, String, String)> {
    let mut out: Vec<(usize, String, String)> = Vec::new();
    let mut run = 0;
    for line in body(transcript).split_inclusive('\n') {
        if line.starts_with("=== then: ") {
            run += 1;
            out.push((run, line.trim_end().to_string(), String::new()));
        } else if line.starts_with("exit: ") {
            out.push((run, line.trim_end().to_string(), String::new()));
        } else if let Some(title) = line.strip_prefix("--- ") {
            out.push((run, title.trim_end().to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.2.push_str(line);
        }
    }
    out
}

fn joined(sections: &[(usize, String, String)]) -> String {
    let mut out = String::new();
    for (_, title, body) in sections {
        if title.starts_with("exit: ") || title.starts_with("=== then: ") {
            out.push_str(title);
            out.push('\n');
        } else {
            out.push_str(&format!("--- {title}\n{body}"));
        }
    }
    out
}

/// A record as the binary is held to it, by these rules and no others:
///
/// - its header is not compared (`body`);
/// - what the Python handed to the binary (`handed to the ws binary`, the seam's) is not
///   there natively: there is no hand-over;
/// - so neither is the hand-over's `WS_DISPATCH_DEPTH`, which the programs the binary's
///   `ws open` only asks (`hc ls`, `zoxide`) inherited from it;
/// - fzf is given three options more, last (`--no-print-query --no-multi --no-print0`):
///   rows are numbered and only a row's number is read back (`ui::fzf_row`, Q.8).
fn as_held(record: &str) -> String {
    let kept: Vec<(usize, String, String)> = sections(record)
        .into_iter()
        .filter(|(_, title, _)| !title.starts_with("handed to the ws binary"))
        .map(|(run, title, body)| {
            let body = if title.starts_with("started: ") {
                body.replace("WS_DISPATCH_DEPTH=<set>", "WS_DISPATCH_DEPTH=<unset>")
            } else {
                body
            };
            let body = if title == "started: fzf" {
                body.lines()
                    .map(|line| match line.find("\tNO_COLOR=") {
                        Some(at) => format!(
                            "{}\t--no-print-query\t--no-multi\t--no-print0{}\n",
                            &line[..at],
                            &line[at..]
                        ),
                        None => format!("{line}\n"),
                    })
                    .collect()
            } else {
                body
            };
            (run, title, body)
        })
        .collect();
    joined(&kept)
}

/// A transcript read into its sections, for the decided assertions.
struct Seen {
    sections: Vec<(usize, String, String)>,
}

impl Seen {
    fn of(transcript: &str) -> Seen {
        Seen {
            sections: sections(transcript),
        }
    }

    /// The body of a run's section whose title begins with `title`.
    fn get(&self, run: usize, title: &str) -> Option<&str> {
        self.sections
            .iter()
            .find(|(at, each, _)| *at == run && each.starts_with(title))
            .map(|(_, _, body)| body.as_str())
    }

    fn exit(&self, run: usize) -> Option<i32> {
        self.sections
            .iter()
            .find(|(at, title, _)| *at == run && title.starts_with("exit: "))
            .and_then(|(_, title, _)| title["exit: ".len()..].parse().ok())
    }

    /// The transcript without the sections whose titles begin with any of `titles`.
    fn without(&self, titles: &[&str]) -> String {
        let kept: Vec<_> = self
            .sections
            .iter()
            .filter(|(_, title, _)| !titles.iter().any(|t| title.starts_with(t)))
            .cloned()
            .collect();
        joined(&kept)
    }

    /// Whether any file of the world was written, changed or removed.
    fn changed_anything(&self) -> bool {
        self.sections.iter().any(|(_, title, _)| {
            title.starts_with("written: ")
                || title.starts_with("changed: ")
                || title.starts_with("removed: ")
        })
    }
}

/// The line ending of what `resume` (and the Python before it) writes: the platform's text
/// streams' (`\r\n` on Windows).
const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// The heading `exact()` puts before bytes it writes out (a carriage return among them, as
/// in every line the Python and `resume` write on Windows).
const WRITTEN_OUT: &str =
    "(bytes, with \\r \\t \\\\ and \\xNN written out; a line ends where one does)\n";

/// A section's body as the bytes it shows (`exact()` undone), as text: written out
/// (`WRITTEN_OUT`) or plain, with or without a line break at its end.
fn decoded(body: &str) -> String {
    const UNENDED: &str = "\n(no line break at its end)\n";
    // (Without its line break at its end, the bytes end where that note begins.)
    let body = body.strip_suffix(UNENDED).unwrap_or(body);
    let Some(escaped) = body.strip_prefix(WRITTEN_OUT) else {
        return body.to_string();
    };
    let mut bytes = Vec::with_capacity(escaped.len());
    let mut chars = escaped.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buffer = [0; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
            continue;
        }
        match chars.next() {
            Some('r') => bytes.push(b'\r'),
            Some('t') => bytes.push(b'\t'),
            Some('\\') => bytes.push(b'\\'),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                bytes.push(u8::from_str_radix(&hex, 16).expect("\\xNN"));
            }
            other => panic!("{other:?} after a backslash in a written-out section"),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `path` (under `<ROOT>`, with `/`) as a transcript shows a path the system wrote: with
/// `\` on Windows.
fn spelled(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

type Rows = Vec<serde_json::Map<String, serde_json::Value>>;

/// The rows of a `--json` run's stdout.
fn rows_of(seen: &Seen, run: usize) -> Result<Rows, String> {
    let text = decoded(seen.get(run, "stdout").ok_or("no stdout")?);
    let rows: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("stdout is not JSON: {error}"))?;
    Ok(rows
        .as_array()
        .ok_or("stdout is not a list")?
        .iter()
        .map(|row| row.as_object().cloned().unwrap_or_default())
        .collect())
}

fn row<'a>(
    rows: &'a Rows,
    under: &str,
) -> Result<&'a serde_json::Map<String, serde_json::Value>, String> {
    let path = format!("{}/{under}", worlds::ROOT);
    let path = if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path
    };
    rows.iter()
        .find(|row| row["path"] == path.as_str())
        .ok_or(format!("no row for {under}"))
}

fn equal<T: std::fmt::Debug + PartialEq>(what: &str, ours: T, want: T) -> Result<(), String> {
    if ours == want {
        Ok(())
    } else {
        Err(format!(
            "{what}:\n  the binary's: {ours:?}\n  wanted:       {want:?}"
        ))
    }
}

/// The record's rows with `change` made to them, in `order` (directories under the world)
/// when given, else in the record's order.
fn rows_changed(
    record: &Seen,
    run: usize,
    order_wanted: Option<&[&str]>,
    change: &dyn Fn(&str, &mut serde_json::Map<String, serde_json::Value>),
) -> Result<Rows, String> {
    let mut rows = rows_of(record, run)?;
    for row in &mut rows {
        let under = row["path"]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches(worlds::ROOT)
            .trim_start_matches(['/', '\\'])
            .replace('\\', "/");
        change(&under, row);
    }
    if let Some(wanted) = order_wanted {
        let mut sorted = Vec::new();
        for under in wanted {
            sorted.push(row(&rows, under)?.clone());
        }
        equal("the rows (as a set)", sorted.len(), rows.len())?;
        rows = sorted;
    }
    Ok(rows)
}

/// Everything as the record (as held) but the sections named, which are checked apart.
fn as_held_but(ours: &Seen, record: &Seen, titles: &[&str]) -> Result<(), String> {
    equal(
        "the sections not checked apart",
        ours.without(titles),
        record.without(titles),
    )
}

/// A run's stream (`stdout`, `stderr`) as the bytes written, as text; empty when nothing.
fn stream(seen: &Seen, run: usize, title: &str) -> String {
    seen.get(run, title).map(decoded).unwrap_or_default()
}

/// One line on stderr, beginning with `begins`, ending as `resume`'s lines end (`NL`).
fn said_once(ours: &Seen, run: usize, begins: &str) -> Result<(), String> {
    let err = stream(ours, run, "stderr");
    let one = err
        .strip_suffix(NL)
        .is_some_and(|line| !line.contains('\n') && line.starts_with(begins));
    if one {
        Ok(())
    } else {
        Err(format!(
            "stderr is not one line beginning {begins:?}: {err:?}"
        ))
    }
}

/// What `--json` held of `unverified`, natively: nothing (no section) unless a row held some.
fn nothing_unverified(ours: &Seen) -> Result<(), String> {
    match ours
        .sections
        .iter()
        .find(|(_, title, _)| title.starts_with("unverified"))
    {
        None => Ok(()),
        Some((_, _, body)) => Err(format!("rows hold unverified runs: {body:?}")),
    }
}

/// How an unusable registry is said, up to its reason.
fn registry_not_used() -> String {
    format!(
        "ws resume: the workspace registry ({}) is not used: ",
        spelled("<ROOT>/state/workspaces.json")
    )
}

/// A run record's id (`run_id`) of the cases' fixtures.
fn id(n: u32) -> String {
    run_id(n)
}

/// For `running-jobs`: what `running` (and `jobs=N`) and `unverified` must hold, as the owner
/// decided (Q.1E), on both systems: nothing. Record 1 names the test's own live process
/// with a `started` long before that process began, and no `supervisor` member: `unknown`,
/// in neither list. Every other record names another host, no pid, or a number no process
/// has (or, Linux, one the Python's answer was simulated for and no process has natively):
/// in neither list. No record of that world is of a supervisor verified to be running.
fn running_jobs_wanted() -> (Vec<String>, Vec<String>) {
    (Vec::new(), Vec::new())
}

/// How a refused pick of alpha's row begins.
fn pick_refused() -> String {
    format!("ws: {} ", spelled("<ROOT>/home/projects/alpha"))
}

/// How the note of alpha is named in what is said.
fn alpha_note() -> String {
    format!(
        "{}alpha-<digits of home/projects/alpha>.txt",
        spelled("<ROOT>/state/notes/")
    )
}

fn native_check(case: &Case, ours: &Seen, record: &Seen) -> Result<(), String> {
    // (The registry's directories as discovery finds them when the registry is unusable.)
    const ABSENT: &str = "registry-absent";
    let absent = || -> Result<Seen, String> {
        let file = directory().join(format!(
            "{ABSENT}{}",
            if cfg!(windows) {
                ".windows.snap"
            } else {
                ".snap"
            }
        ));
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        Ok(Seen::of(&as_held(&text.replace("\r\n", "\n"))))
    };
    match case.name {
        // --- pueue (Q.7) ---
        "rows-pueue-fails" => {
            as_held_but(ours, record, &["stderr"])?;
            equal(
                "stderr",
                stream(ours, 0, "stderr"),
                format!(
                    "{}ws resume: pueue status failed (exit 2); what it said is above{NL}",
                    stream(record, 0, "stderr")
                ),
            )
        }
        "rows-pueue-does-not-answer" => {
            as_held_but(ours, record, &["stderr"])?;
            equal(
                "stderr",
                stream(ours, 0, "stderr"),
                format!(
                    "{}ws resume: pueue status did not answer in 5 s and was stopped (only that query: no queued job was touched){NL}",
                    stream(record, 0, "stderr")
                ),
            )
        }
        // --- projects.toml (Q.7, plan K) ---
        "preferences-malformed" => {
            as_held_but(ours, record, &["stderr"])?;
            // (On Windows the Python reads the file once: it asks what holds workspaces only
            // elsewhere, and that is its second reading.)
            equal(
                "the record says it twice (Windows: once)",
                stream(record, 0, "stderr").lines().count(),
                if cfg!(windows) { 1 } else { 2 },
            )?;
            said_once(
                ours,
                0,
                &format!("ws: {}: ", spelled("<ROOT>/cfg/projects.toml")),
            )?;
            equal(
                "said as ignored",
                stream(ours, 0, "stderr").ends_with(&format!(" (ignored){NL}")),
                true,
            )
        }
        "preferences-toml-1-1" => {
            as_held_but(ours, record, &["stderr"])?;
            equal("stderr", ours.get(0, "stderr"), None)
        }
        // --- the registry (L9, Q.4) ---
        "registry-not-json" | "registry-not-utf8" => {
            as_held_but(ours, record, &["stderr"])?;
            said_once(ours, 0, &registry_not_used())
        }
        "registry-not-an-object"
        | "registry-workspaces-numbers"
        | "registry-path-a-number"
        | "registry-entry-not-an-object"
        | "registry-a-directory"
        | "registry-unreadable" => {
            // Listed as with no registry at all: discovery finds nothing in it either.
            let absent = absent()?;
            equal("exit", ours.exit(0), Some(0))?;
            said_once(ours, 0, &registry_not_used())?;
            equal("no byte changed", ours.changed_anything(), false)?;
            as_held_but(ours, &absent, &["stderr"])
        }
        "registry-opened-a-number" => {
            // Discovery finds delta (its path is a directory); the registry gives no time.
            equal("exit", ours.exit(0), Some(0))?;
            said_once(ours, 0, &registry_not_used())?;
            equal("no byte changed", ours.changed_anything(), false)?;
            let mut want = rows_of(&absent()?, 0)?;
            let ours_rows = rows_of(ours, 0)?;
            let delta = row(&ours_rows, "elsewhere/delta")?.clone();
            equal("delta's time", delta["opened"].as_str(), Some(""))?;
            want.push(delta);
            equal("the rows", ours_rows, want)
        }
        "registry-workspaces-as-pairs" => {
            // Not a registry: delta, which only it named, is not found, and no time is used.
            equal("exit", ours.exit(0), Some(0))?;
            said_once(ours, 0, &registry_not_used())?;
            let mut want = rows_of(record, 0)?;
            want.retain(|row| !row["path"].as_str().unwrap_or_default().ends_with("delta"));
            equal("the rows", rows_of(ours, 0)?, want)?;
            let git = record.get(0, "started: git").unwrap_or_default();
            let git: String = git
                .lines()
                .filter(|line| {
                    !line.contains("elsewhere/delta") && !line.contains("elsewhere\\\\delta")
                })
                .map(|line| format!("{line}\n"))
                .collect();
            equal(
                "git",
                ours.get(0, "started: git").unwrap_or_default(),
                git.as_str(),
            )
        }
        "registry-another-version" => {
            as_held_but(ours, record, &["stderr", "stdout"])?;
            said_once(ours, 0, &registry_not_used())?;
            let want = rows_changed(
                record,
                0,
                Some(&[
                    "elsewhere/zeta",
                    "elsewhere/epsilon",
                    "home/projects/alpha",
                    "elsewhere/cargo-only",
                    "home/projects/alpha-wt",
                    "home/projects/beta tools",
                    "home/projects/group/gamma",
                    "elsewhere/delta",
                ]),
                &|_, row| {
                    row.insert("opened".into(), "".into());
                },
            )?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        "registry-a-name-of-another-directory" => {
            // alpha's name holds delta's directory: no time for alpha (nor for delta).
            as_held_but(ours, record, &["stdout"])?;
            let want = rows_changed(
                record,
                0,
                Some(&[
                    "elsewhere/zeta",
                    "elsewhere/epsilon",
                    "home/projects/alpha",
                    "elsewhere/cargo-only",
                    "home/projects/alpha-wt",
                    "home/projects/beta tools",
                    "home/projects/group/gamma",
                    "elsewhere/delta",
                ]),
                &|under, row| {
                    if under == "home/projects/alpha" {
                        row.insert("opened".into(), "".into());
                    }
                },
            )?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        // --- run records (L9, L10, Q.3) ---
        "exit-code-forms" => {
            as_held_but(ours, record, &["stdout"])?;
            let want = rows_changed(record, 0, None, &|under, row| {
                let failing = matches!(under, "home/projects/int-three" | "home/projects/negative");
                if !failing {
                    row.insert("failed_run".into(), "".into());
                }
            })?;
            let ours_rows = rows_of(ours, 0)?;
            equal(
                "a failure only for a whole number other than 0",
                ours_rows
                    .iter()
                    .filter(|row| row["failed_run"] != "")
                    .count(),
                2,
            )?;
            equal("the rows", ours_rows, want)
        }
        "runs-by-path-components" => {
            // Q.3: alpha's time is the latest valid start among its runs (record 11, in its
            // `src`, 2025-03-30), not the start of the one with the highest id (record 12,
            // 2025-03-01); its failed run is still the newest failing by id.
            as_held_but(ours, record, &["stdout"])?;
            let want = rows_changed(
                record,
                0,
                Some(&[
                    "home/projects/alpha",
                    "home/projects/group/gamma",
                    "home/projects/alpha-wt",
                    "elsewhere/delta",
                    "elsewhere/zeta",
                    "elsewhere/epsilon",
                    "elsewhere/cargo-only",
                    "home/projects/beta tools",
                ]),
                &|under, row| {
                    if under == "home/projects/alpha" {
                        row.insert("opened".into(), "2025-03-30T00:00:00+00:00".into());
                    }
                },
            )?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        "runs-whose-directory-is-not-one" => {
            as_held_but(ours, record, &["stderr"])?;
            let err = stream(ours, 0, "stderr");
            let (first, rest) = err.split_once(NL).unwrap_or_default();
            let (second, rest) = rest.split_once(NL).unwrap_or_default();
            equal(
                "the record whose id is not its directory's, said",
                first.to_string(),
                format!(
                    "ws resume: passed over the runs record {}: its id is not its directory's name",
                    id(8)
                ),
            )?;
            equal(
                "the record that is not JSON, said",
                second.starts_with(&format!(
                    "ws resume: passed over the runs record {}: it is not JSON",
                    id(7)
                )),
                true,
            )?;
            equal(
                "the Python's lines, kept",
                rest.to_string(),
                stream(record, 0, "stderr"),
            )
        }
        "runs-a-record-unreadable" => {
            as_held_but(ours, record, &["stderr"])?;
            said_once(
                ours,
                0,
                &format!("ws resume: passed over the runs record {}: ", id(2)),
            )
        }
        "started-forms" => {
            as_held_but(ours, record, &["stdout", "stderr"])?;
            equal(
                "stderr",
                stream(ours, 0, "stderr"),
                format!(
                    "ws resume: the runs record {} has a start time that is not a time (5); it is not used{NL}ws resume: the runs record {} has a start time that is not a time (yesterday); it is not used{NL}",
                    id(1),
                    id(2)
                ),
            )?;
            let want = rows_changed(
                record,
                0,
                Some(&[
                    "home/projects/newer",
                    "home/projects/an-offset",
                    "home/projects/a-number",
                    "home/projects/absent",
                    "home/projects/empty",
                    "home/projects/older",
                    "home/projects/words",
                ]),
                &|under, row| {
                    if under == "home/projects/words" {
                        row.insert("opened".into(), "2025-03-03T03:03:03+00:00".into());
                    }
                },
            )?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        "running-jobs" | "running-jobs-lines" => {
            let (running, unverified) = running_jobs_wanted();
            let lines = case.args.contains(&"--list");
            let titles: &[&str] = &["stdout", "unverified", "the Python's liveness question"];
            as_held_but(ours, record, titles)?;
            if lines {
                let want: String = record
                    .get(0, "stdout")
                    .unwrap_or_default()
                    .replace("  jobs=2  ", &format!("  jobs={}  ", running.len()));
                equal(
                    "the lines",
                    ours.get(0, "stdout").unwrap_or_default(),
                    want.as_str(),
                )
            } else {
                let want = rows_changed(record, 0, None, &|under, row| {
                    if under == "home/projects/alpha" {
                        row.insert("running".into(), running.clone().into());
                    }
                })?;
                equal("the rows", rows_of(ours, 0)?, want)?;
                let held = ours.get(0, "unverified").unwrap_or_default().to_string();
                let want_held = if unverified.is_empty() {
                    String::new()
                } else {
                    format!(
                        "{}: {}\n",
                        if cfg!(windows) {
                            "<ROOT>\\home\\projects\\alpha"
                        } else {
                            "<ROOT>/home/projects/alpha"
                        },
                        unverified.join(" ")
                    )
                };
                equal("unverified", held, want_held)
            }
        }
        "running-indeterminate" => {
            // Natively the number (no process has it) is asked of the system, which says
            // nothing is there: the record is not running, the listing goes on.
            equal("exit", ours.exit(0), Some(0))?;
            equal("stderr", ours.get(0, "stderr"), None)?;
            let rows = rows_of(ours, 0)?;
            let alpha = row(&rows, "home/projects/alpha")?;
            equal(
                "alpha's running",
                alpha["running"].clone(),
                serde_json::json!([]),
            )?;
            equal("rows", rows.len(), 8)
        }
        // --- sessions (L9) ---
        "sessions-hc-fails"
        | "sessions-hc-not-json"
        | "sessions-hc-does-not-answer"
        | "sessions-zellij-fails" => {
            as_held_but(ours, record, &["stdout", "stderr"])?;
            said_once(ours, 0, "ws resume: `")?;
            equal(
                "said as unknown",
                stream(ours, 0, "stderr").ends_with(&format!(
                    "so which workspaces are live is not known: each is shown as unknown{NL}"
                )),
                true,
            )?;
            let want = rows_changed(record, 0, None, &|_, row| {
                row.insert("session".into(), "unknown".into());
            })?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        // --- git (Q.5) ---
        "git-fails" | "git-fails-printing-on-stdout" | "git-does-not-answer" => {
            as_held_but(ours, record, &["stdout", "stderr"])?;
            said_once(ours, 0, "ws resume: <ROOT>")?;
            let want = rows_changed(record, 0, None, &|under, row| {
                if under == "home/projects/alpha" {
                    row.insert("dirty".into(), serde_json::Value::Null);
                }
            })?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        "git-absent" => {
            as_held_but(ours, record, &["stdout", "stderr"])?;
            said_once(ours, 0, "ws resume: git is not on PATH")?;
            let want = rows_changed(record, 0, None, &|_, row| {
                row.insert("dirty".into(), serde_json::Value::Null);
            })?;
            equal("the rows", rows_of(ours, 0)?, want)
        }
        // --- notes, read (L9, Q.6) ---
        "note-not-utf8" | "note-unreadable" | "note-a-directory" | "note-through-a-link" => {
            equal("exit", ours.exit(0), Some(0))?;
            said_once(
                ours,
                0,
                &format!(
                    "ws resume: the note for alpha ({}) is not shown: ",
                    alpha_note()
                ),
            )?;
            equal("no byte changed", ours.changed_anything(), false)?;
            // The projects as listed with no note for alpha: `note-crlf`'s rows, but for
            // that note.
            let crlf = std::fs::read_to_string(directory().join(format!(
                "note-crlf{}",
                if cfg!(windows) {
                    ".windows.snap"
                } else {
                    ".snap"
                }
            )))
            .map_err(|e| e.to_string())?;
            let crlf = Seen::of(&as_held(&crlf.replace("\r\n", "\n")));
            let want = rows_changed(&crlf, 0, None, &|under, row| {
                if under == "home/projects/alpha" {
                    row.insert("note".into(), "".into());
                }
            })?;
            equal("the rows", rows_of(ours, 0)?, want)?;
            as_held_but(ours, &crlf, &["stdout", "stderr"])
        }
        // --- notes, written (M3, Q.6) ---
        "note-not-unicode" => {
            equal("exit", ours.exit(0), Some(2))?;
            equal("stdout", ours.get(0, "stdout"), None)?;
            let err = stream(ours, 0, "stderr");
            equal(
                "a usage error",
                err.starts_with("usage: ws resume ")
                    && err.contains("ws resume: error: an argument is not Unicode: "),
                true,
            )?;
            equal("nothing made or written", ours.changed_anything(), false)?;
            equal(
                "nothing started",
                ours.sections
                    .iter()
                    .any(|(_, t, _)| t.starts_with("started: ")),
                false,
            )
        }
        "note-registry-not-json"
        | "note-registry-another-version"
        | "note-registry-not-an-object" => {
            equal("exit", ours.exit(0), Some(1))?;
            said_once(
                ours,
                0,
                &format!(
                    "ws: the workspace registry ({}) is not one this program rewrites (",
                    spelled("<ROOT>/state/workspaces.json")
                ),
            )?;
            equal(
                "said: nothing written",
                stream(ours, 0, "stderr").ends_with(&format!("Nothing was written{NL}")),
                true,
            )?;
            equal("stdout", ours.get(0, "stdout"), None)?;
            equal("nothing made or written", ours.changed_anything(), false)
        }
        "note-registry-cannot-be-written" => {
            equal("exit", ours.exit(0), Some(1))?;
            said_once(
                ours,
                0,
                &format!(
                    "ws: the note for alpha was saved ({}), and the workspace registry was not updated: ",
                    alpha_note()
                ),
            )?;
            equal("stdout", ours.get(0, "stdout"), None)?;
            // The note, as the Python wrote it; the registry untouched; nothing rolled back.
            as_held_but(ours, record, &["stderr", "exit"])
        }
        "note-notes-directory-a-file" => {
            equal("exit", ours.exit(0), Some(1))?;
            said_once(
                ours,
                0,
                &format!(
                    "ws: the notes directory ({}) is not a directory",
                    spelled("<ROOT>/state/notes")
                ),
            )?;
            equal("nothing made or written", ours.changed_anything(), false)
        }
        "note-name-of-another-directory" => {
            equal("exit", ours.exit(0), Some(1))?;
            said_once(
                ours,
                0,
                "ws: the workspace name alpha-<digits of home/projects/alpha> is already recorded for another directory (<ROOT>",
            )?;
            equal("stdout", ours.get(0, "stdout"), None)?;
            equal("nothing made or written", ours.changed_anything(), false)
        }
        // --- the Python without a binary behind it: natively the binary is what was asked ---
        "open-without-a-binary" | "open-from-a-binary-too-old" => {
            // As `open-a-label`: alpha opened. (The second case's world sets `WS_SELF` and
            // `WS_NATIVE` as an old binary would for the Python. From 0.2.0 the binary takes
            // both out of its own environment as it starts, so the programs its `ws open`
            // asks are held to the record as they are, with neither of them: until 0.2.0
            // they inherited both, and this comparison rewrote them first.)
            let label = std::fs::read_to_string(directory().join(format!(
                "open-a-label{}",
                if cfg!(windows) {
                    ".windows.snap"
                } else {
                    ".snap"
                }
            )))
            .map_err(|e| e.to_string())?;
            let label = as_held(&label.replace("\r\n", "\n"));
            equal("as open-a-label", joined(&ours.sections), label)
        }
        // --- the picker (L8, M3, Q.8) ---
        "pick-a-row" | "pick-a-row-cd-tab" | "pick-nested-directory" | "pick-linked-worktree" => {
            // Transitional: the record's second discovery is the binary's `ws open`
            // resolving the word it was handed; natively the picked project is opened as it
            // was listed, with no word and no second lookup.
            as_held_but(ours, record, &["started: zoxide"])?;
            let first: String = record
                .get(0, "started: zoxide")
                .unwrap_or_default()
                .lines()
                .take(1)
                .map(|line| format!("{line}\n"))
                .collect();
            equal(
                "zoxide asked once, for the listing",
                ours.get(0, "started: zoxide").unwrap_or_default(),
                first.as_str(),
            )
        }
        "pick-directory-replaced-by-a-directory"
        | "pick-directory-replaced-by-a-link"
        | "pick-directory-unreadable"
        | "pick-parent-not-searchable" => {
            equal("exit", ours.exit(0), Some(1))?;
            equal("stdout", ours.get(0, "stdout"), None)?;
            said_once(ours, 0, &pick_refused())?;
            let err = stream(ours, 0, "stderr");
            equal(
                "nothing opened",
                err.ends_with(&format!("; nothing was opened{NL}")),
                true,
            )?;
            // Refused before any terminal or session is made: herdr-core (Linux; nothing holds
            // workspaces on Windows) was asked only what is live, for the listing; no project's
            // tasks were listed (an open that changes directory lists them); nothing was
            // recorded or handed back.
            let hc = ours.get(0, "started: hc").unwrap_or_default();
            equal(
                "herdr-core only listed",
                hc.lines().all(|line| line.starts_with("ls\t--json\t")),
                true,
            )?;
            equal(
                "herdr-core asked once",
                hc.lines().count(),
                usize::from(cfg!(not(windows))),
            )?;
            equal("no open's tasks", ours.get(0, "started: mise"), None)?;
            equal(
                "the registry",
                ours.get(0, "changed: state/workspaces.json"),
                None,
            )?;
            equal("hand-back", ours.get(0, "hand-back"), None)?;
            // The steps between the list and the pick, as the record made them.
            equal(
                "the steps",
                ours.get(0, "made between the pick"),
                record.get(0, "made between the pick"),
            )?;
            let why = match case.name {
                "pick-directory-unreadable" => "cannot be entered and listed (",
                "pick-parent-not-searchable" => "cannot be looked at now (",
                _ => "is not the directory that was listed",
            };
            equal(
                "why",
                err.starts_with(&format!("{}{why}", pick_refused())),
                true,
            )
        }
        "pick-nested-directory-name-not-unique" => {
            // M3: the row's project is opened directly: `src`. On Linux made in herdr-core
            // and attached to by the address it gave; on Windows, where nothing holds
            // workspaces, the shell is handed `cd` to it. Either way it is recorded as `src`'s.
            equal("exit", ours.exit(0), Some(0))?;
            let src = spelled("<ROOT>/home/projects/alpha/src");
            if cfg!(windows) {
                equal(
                    "stdout",
                    ours.get(0, "stdout").map(str::to_string),
                    Some(format!(
                        "src: {src}  (no kept sessions on Windows; this shell is now in the project)\n"
                    )),
                )?;
                equal(
                    "hand-back",
                    ours.get(0, "hand-back").map(str::to_string),
                    Some(format!("cd\t{src}\n")),
                )?;
            } else {
                equal(
                    "stdout",
                    ours.get(0, "stdout"),
                    Some(
                        "creating src-<digits of home/projects/alpha/src> in <ROOT>/home/projects/alpha/src: a herdr-core shell (ctrl+\\ detaches; it keeps running)\n",
                    ),
                )?;
                let hc = ours.get(0, "started: hc").unwrap_or_default();
                equal(
                    "made in src, attached by its address",
                    hc.contains("run\t--bg\t--keep\t--no-parent\t--json\t--name\tsrc-<digits of home/projects/alpha/src>\t--cwd\t<ROOT>/home/projects/alpha/src\t")
                        && hc.contains("attach\t--history\t1000\tt9\t"),
                    true,
                )?;
            }
            let as_json = serde_json::Value::String(src).to_string();
            equal(
                "recorded",
                ours.get(0, "changed: state/workspaces.json")
                    .unwrap_or_default()
                    .contains(&format!("\"path\": {as_json}")),
                true,
            )
        }
        other => Err(format!("{other}: no decided expectation written")),
    }
}

/// Whether a case's record is held as it is (after `as_held`), or a decision of the
/// owner's is asserted in its place (`native_check`).
fn held_as_recorded(case: &Case) -> bool {
    case.departs.is_empty()
        && case.transitional.is_empty()
        && case.through == Through::Binary
        // Unmarked, and changed by the owner's decision Q.3 (2026-12-16): a project's
        // time is the latest valid start among its runs, not the start of the run with the
        // highest id, which this record shows.
        && case.name != "runs-by-path-components"
}

/// Every case, natively: the binary is held to each record (as `as_held` holds it), or,
/// where the owner decided otherwise, to that decision (`native_check`). Every `--json`
/// row's added `unverified` (L4) is checked before it is set aside (`as_recorded`), and
/// must hold nothing but where `running-jobs` says.
#[test]
fn the_binary_does_as_the_records_say() {
    if python().is_none() {
        return;
    }
    let mut wrong = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        let ours = observe(case);
        let record = std::fs::read_to_string(record_of(case))
            .map(|text| text.replace("\r\n", "\n"))
            .unwrap_or_else(|_| format!("(no record at {})\n", record_of(case).display()));
        let held = as_held(&record);
        let result = if held_as_recorded(case) {
            equal("the transcript", body(&ours), held.clone())
        } else {
            let seen = Seen::of(&ours);
            let checked = native_check(case, &seen, &Seen::of(&held));
            if case.name.starts_with("running-jobs") {
                checked
            } else {
                checked.and_then(|()| nothing_unverified(&seen))
            }
        };
        if let Err(why) = result {
            wrong.push(format!(
                "{}: {why}\n--- the binary\n{}--- the record (as held)\n{held}",
                case.name,
                body(&ours)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of the cases:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The binary's parser of `ws resume` (`workspace::resume::args`), held to the Python's
/// answer for every command line of the parser record (1,476): the same namespace, member
/// for member and in the same order, or the same exit status with the same words (the
/// pinned Python's, 3.14, at 80 columns), as `tools_args.json` holds `backup` and `debug`.
#[test]
fn the_binary_reads_every_command_line_as_the_record_says() {
    use serde_json::{Map, Value as J};
    use ws::workspace::resume::args::{self, Parsed, Value};
    let record: J = serde_json::from_str(include_str!("fixtures/phase2/resume_args.json")).unwrap();
    assert_eq!(record["python"], "3.14");
    assert_eq!(record["columns"], 80);
    let outcomes = record["outcomes"].as_array().unwrap();
    let cases = record["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 1476);
    let mut wrong = Vec::new();
    for case in cases {
        assert_eq!(case[0], "resume");
        let words: Vec<OsString> = case[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| OsString::from(word.as_str().unwrap()))
            .collect();
        let want = &outcomes[case[2].as_u64().unwrap() as usize];
        let got = match args::parse(&words) {
            Parsed::Namespace(namespace) => {
                let mut map = Map::new();
                for (dest, value) in &namespace.0 {
                    let value = match value {
                        Value::None => J::Null,
                        Value::Text(text) => J::String(text.clone()),
                        Value::Bool(flag) => J::Bool(*flag),
                        other => panic!("{other:?}: not a value this parser has"),
                    };
                    map.insert((*dest).to_string(), value);
                }
                let keys: Vec<&String> = map.keys().collect();
                let wanted: Vec<&String> = want["parsed"]
                    .as_object()
                    .map(|parsed| parsed.keys().collect())
                    .unwrap_or_default();
                if !wanted.is_empty() && keys != wanted {
                    wrong.push(format!("{:?}: the members' order {keys:?}", case[1]));
                }
                serde_json::json!({ "parsed": J::Object(map) })
            }
            Parsed::Exit {
                code,
                stdout,
                stderr,
            } => serde_json::json!({"exit": code, "stdout": stdout, "stderr": stderr}),
        };
        if &got != want {
            wrong.push(format!(
                "ws resume {:?}\n  python: {want}\n  rust:   {got}",
                case[1]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong
            .iter()
            .take(15)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The owner's decision Q.6E: a note that is not Unicode is refused by the parser itself,
/// status 2, before anything is read or written.
#[cfg(unix)]
#[test]
fn a_note_that_is_not_unicode_is_a_usage_error() {
    use std::os::unix::ffi::OsStringExt;
    use ws::workspace::resume::args::{self, Parsed};
    let note = OsString::from_vec(b"caf\xff".to_vec());
    let Parsed::Exit { code, stderr, .. } = args::parse(&[OsString::from("--note"), note]) else {
        panic!("parsed");
    };
    assert_eq!(code, 2);
    assert!(
        stderr.contains("ws resume: error: an argument is not Unicode: "),
        "{stderr}"
    );
}

// --- natively, what no record shows (stage 2.6b) -------------------------------------------

/// `ws resume <args>` natively in a closed world made by `setup` (over `base`): its output,
/// with the world's path written `<ROOT>`, and the world, for what it holds afterwards.
fn natively_in(name: &str, setup: &dyn Fn(&World), args: &[&str]) -> (World, Output) {
    natively_with_state(name, setup, args, "state")
}

/// `natively_in`, with the state directory (`WS_STATE_DIR`) at `state` under the world: a
/// path that may lead through a link the case made.
fn natively_with_state(
    name: &str,
    setup: &dyn Fn(&World),
    args: &[&str],
    state: &str,
) -> (World, Output) {
    let world = World::build(name, "rust", &|world: &World| {
        base(world);
        setup(world);
    });
    let words: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut command = native_command(&world, &words);
    command.env("WS_STATE_DIR", under_world(&world, state));
    not_inherited(&mut command);
    world.refuse_unless_isolated(&command);
    let output = {
        let _leaving = Leaving(&world);
        Held::start(command, None, false).finish(name)
    };
    (world, output)
}

fn text_of(world: &World, bytes: &[u8]) -> String {
    world.normalise(&String::from_utf8_lossy(bytes))
}

/// Q.3, natively: times are compared by their instants (equal instants in different
/// offsets are equal, a fraction counts), a project's time is the latest valid one among its
/// runs and its registry entry whatever the runs' ids say, a malformed time outranks nothing
/// and is said once, projects with no valid time follow the dated ones, and equal instants
/// keep discovery's order. The failed run is still chosen by id.
#[test]
fn times_are_compared_by_their_instants() {
    if python().is_none() {
        return;
    }
    let (world, output) = natively_in(
        "times",
        &|world: &World| {
            for name in ["p-a", "p-b", "p-c", "p-d", "p-e", "p-f", "p-g"] {
                world.project(&format!("home/projects/{name}"));
            }
            let at = |name: &str| json_path(world, &format!("home/projects/{name}"));
            let started = |text: &str| format!("\"{text}\"");
            record(
                world,
                11,
                &at("p-a"),
                &[("started", &started("2025-03-10T08:00:00-05:00"))],
            );
            record(
                world,
                12,
                &at("p-b"),
                &[("started", &started("2025-03-10T13:00:00+00:00"))],
            );
            record(
                world,
                13,
                &at("p-c"),
                &[("started", &started("2025-03-10T13:00:00.5+00:00"))],
            );
            // p-d: the higher id started earlier; the later start is the time, the higher
            // id the failed run.
            record(
                world,
                30,
                &at("p-d"),
                &[
                    ("started", &started("2025-03-01T00:00:00+00:00")),
                    ("exit_code", "1"),
                ],
            );
            record(
                world,
                21,
                &at("p-d"),
                &[
                    ("started", &started("2025-03-20T00:00:00+00:00")),
                    ("exit_code", "2"),
                ],
            );
            record(
                world,
                14,
                &at("p-e"),
                &[("started", &started("not a time"))],
            );
            registry(
                world,
                &[(
                    &session(world, "home/projects/p-g", "p-g"),
                    "home/projects/p-g",
                    "2025-03-10T08:00:00-05:00",
                )],
            );
        },
        &["resume", "--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        text_of(&world, &output.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = rows.as_array().unwrap();
    let shown: Vec<(String, String)> = rows
        .iter()
        .map(|row| {
            let path = row["path"].as_str().unwrap();
            let name = path.rsplit(['/', '\\']).next().unwrap().to_string();
            (name, row["opened"].as_str().unwrap().to_string())
        })
        .collect();
    let want: Vec<(String, String)> = [
        ("p-d", "2025-03-20T00:00:00+00:00"),
        ("p-c", "2025-03-10T13:00:00.5+00:00"),
        ("p-a", "2025-03-10T08:00:00-05:00"),
        ("p-b", "2025-03-10T13:00:00+00:00"),
        ("p-g", "2025-03-10T08:00:00-05:00"),
        ("p-e", ""),
        ("p-f", ""),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    assert_eq!(shown, want);
    let failed = rows
        .iter()
        .find(|row| row["path"].as_str().unwrap().ends_with("p-d"))
        .unwrap()["failed_run"]
        .clone();
    assert_eq!(
        failed,
        serde_json::json!(run_id(30)),
        "the newest failing run by id"
    );
    assert_eq!(
        text_of(&world, &output.stderr),
        format!(
            "ws resume: the runs record {} has a start time that is not a time (not a time); it is not used\n",
            run_id(14)
        )
    );
}

/// Q.6B: a note that is a link is not written through, replaced or removed; nothing is
/// written, and the registry is untouched.
#[cfg(unix)]
#[test]
fn a_note_is_not_written_through_a_link() {
    if python().is_none() {
        return;
    }
    let (world, output) = natively_in(
        "note-link",
        &|world: &World| {
            projects(world);
            world.write("elsewhere/target.txt", "theirs\n");
            mkdir(world, "state/notes");
            std::os::unix::fs::symlink(
                world.root.join("elsewhere/target.txt"),
                world.root.join(format!(
                    "state/notes/{}.txt",
                    session(world, "home/projects/alpha", "alpha")
                )),
            )
            .unwrap();
        },
        &["resume", "alpha", "--note", "mine"],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = text_of(&world, &output.stderr);
    assert!(
        err.starts_with("ws: the note (<ROOT>/state/notes/alpha-")
            && err.contains("is a link, a junction or another reparse point")
            && err.ends_with("Nothing was written\n"),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(world.root.join("elsewhere/target.txt")).unwrap(),
        "theirs\n"
    );
    let note = world.root.join(format!(
        "state/notes/{}.txt",
        session(&world, "home/projects/alpha", "alpha")
    ));
    assert!(note.symlink_metadata().unwrap().file_type().is_symlink());
    // The registry was not written: alpha is not in it (the fixture's has delta, gamma
    // and a gone directory).
    let registry = std::fs::read_to_string(world.root.join("state/workspaces.json")).unwrap();
    assert!(
        !registry.contains(&session(&world, "home/projects/alpha", "alpha")),
        "{registry}"
    );
}

/// Q.6B: a notes directory that is a link cannot send a write elsewhere, and is not read.
#[cfg(unix)]
#[test]
fn a_linked_notes_directory_is_neither_written_into_nor_read() {
    if python().is_none() {
        return;
    }
    let linked = |world: &World| {
        projects(world);
        mkdir(world, "elsewhere/notes-elsewhere");
        world.write(
            &format!(
                "elsewhere/notes-elsewhere/{}.txt",
                session(world, "home/projects/alpha", "alpha")
            ),
            "not to be read\n",
        );
        std::os::unix::fs::symlink(
            world.root.join("elsewhere/notes-elsewhere"),
            world.root.join("state/notes"),
        )
        .unwrap();
    };
    let (world, output) = natively_in(
        "notes-link-w",
        &linked,
        &["resume", "alpha", "--note", "mine"],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = text_of(&world, &output.stderr);
    assert!(
        err.starts_with("ws: the notes directory (<ROOT>/state/notes) is a link"),
        "{err}"
    );
    let listed: Vec<_> = std::fs::read_dir(world.root.join("elsewhere/notes-elsewhere"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        listed.len(),
        1,
        "nothing written through the link: {listed:?}"
    );

    let (world, output) = natively_in("notes-link-r", &linked, &["resume", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let err = text_of(&world, &output.stderr);
    assert_eq!(
        err,
        "ws resume: the notes directory (<ROOT>/state/notes) is not read: it is a link, a junction or another reparse point, which is not followed; the projects are listed without their notes\n"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("not to be read"));
}

/// `under` (`/`-separated) in the world, in the system's own separators (`mklink` reads a `/`
/// as the start of an option).
fn under_world(world: &World, under: &str) -> PathBuf {
    under
        .split('/')
        .fold(world.root.clone(), |path, part| path.join(part))
}

/// A link to the directory `target` at `link` (both under the world; `target` need not be
/// there): a symbolic link on Unix, a junction on Windows (which takes no privilege).
fn directory_link(world: &World, target: &str, link: &str) {
    let (target, link) = (under_world(world, target), under_world(world, link));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(windows)]
    {
        let made = Command::new("cmd")
            .arg("/c")
            .arg("mklink")
            .arg("/J")
            .arg(&link)
            .arg(&target)
            .output()
            .expect("cmd starts");
        assert!(made.status.success(), "the junction: {made:?}");
    }
}

/// Whether `path` itself is a link (on Windows a junction or another reparse point).
fn is_a_link(path: &Path) -> bool {
    let meta = path.symlink_metadata().unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// The world's state directory (with the fixture's registry) moved to `to`.
fn move_state(world: &World, to: &str) {
    let to = under_world(world, to);
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(world.root.join("state"), to).unwrap();
}

/// The owner's decision on #248: a state directory that is a link (a junction on Windows) is
/// the person's own arrangement and is used. The note and the registry's entry are written
/// where it leads, the link is left as it is, and a note kept there is read back.
#[test]
fn a_linked_state_directory_is_written_through_and_read() {
    if python().is_none() {
        return;
    }
    let linked = |world: &World| {
        projects(world);
        move_state(world, "elsewhere/real-state");
        directory_link(world, "elsewhere/real-state", "state");
    };
    let (world, output) = natively_in(
        "state-link-w",
        &linked,
        &["resume", "alpha", "--note", "mine"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        text_of(&world, &output.stderr)
    );
    assert_eq!(text_of(&world, &output.stdout), "Note saved for alpha\n");
    assert_eq!(text_of(&world, &output.stderr), "");
    let alpha = session(&world, "home/projects/alpha", "alpha");
    let real = under_world(&world, "elsewhere/real-state");
    assert_eq!(
        std::fs::read_to_string(real.join("notes").join(format!("{alpha}.txt"))).unwrap(),
        "mine"
    );
    let registry = std::fs::read_to_string(real.join("workspaces.json")).unwrap();
    assert!(registry.contains(&alpha), "{registry}");
    assert!(is_a_link(&world.root.join("state")), "the link is left");

    let with_note = |world: &World| {
        linked(world);
        world.write(
            &format!(
                "elsewhere/real-state/notes/{}.txt",
                session(world, "home/projects/alpha", "alpha")
            ),
            "kept there",
        );
    };
    let (world, output) = natively_in("state-link-r", &with_note, &["resume", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text_of(&world, &output.stderr), "");
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let alpha = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["label"] == "alpha")
        .unwrap();
    assert_eq!(alpha["note"], "kept there");
}

/// The owner's decision on #248: a state directory reached through a linked ancestor (a
/// junction on Windows) is used as well.
#[test]
fn a_state_directory_reached_through_a_linked_ancestor_is_written_through() {
    if python().is_none() {
        return;
    }
    let (world, output) = natively_with_state(
        "state-via-link",
        &|world: &World| {
            projects(world);
            move_state(world, "elsewhere/kept/state");
            directory_link(world, "elsewhere/kept", "via");
        },
        &["resume", "alpha", "--note", "mine"],
        "via/state",
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        text_of(&world, &output.stderr)
    );
    assert_eq!(text_of(&world, &output.stdout), "Note saved for alpha\n");
    let alpha = session(&world, "home/projects/alpha", "alpha");
    let real = under_world(&world, "elsewhere/kept/state");
    assert_eq!(
        std::fs::read_to_string(real.join("notes").join(format!("{alpha}.txt"))).unwrap(),
        "mine"
    );
    let registry = std::fs::read_to_string(real.join("workspaces.json")).unwrap();
    assert!(registry.contains(&alpha), "{registry}");
}

/// The owner's decision on #248: a state directory that is a link leading nowhere, or that
/// is not a directory, is refused before the registry is read: nothing is written, and the
/// link's missing target is not made.
#[test]
fn a_state_directory_that_cannot_be_used_is_refused() {
    if python().is_none() {
        return;
    }
    let (world, output) = natively_in(
        "state-dangling",
        &|world: &World| {
            projects(world);
            move_state(world, "elsewhere/moved-state");
            directory_link(world, "elsewhere/nowhere", "state");
        },
        &["resume", "alpha", "--note", "mine"],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = text_of(&world, &output.stderr);
    assert!(
        err.starts_with("ws: the state directory (<ROOT>")
            && err.contains(") leads nowhere that can be used: ")
            && err.ends_with(". Nothing was written\n"),
        "{err}"
    );
    assert!(!under_world(&world, "elsewhere/nowhere").exists());
    let moved = under_world(&world, "elsewhere/moved-state");
    assert!(!moved.join("notes").exists());
    let registry = std::fs::read_to_string(moved.join("workspaces.json")).unwrap();
    assert!(
        !registry.contains(&session(&world, "home/projects/alpha", "alpha")),
        "{registry}"
    );

    let (world, output) = natively_in(
        "state-a-file",
        &|world: &World| {
            projects(world);
            move_state(world, "elsewhere/moved-state");
            world.write("state", "a file where the state directory would be\n");
        },
        &["resume", "alpha", "--note", "mine"],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = text_of(&world, &output.stderr);
    assert!(
        err.starts_with("ws: the state directory (<ROOT>")
            && err.ends_with(") is not a directory. Nothing was written\n"),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(world.root.join("state")).unwrap(),
        "a file where the state directory would be\n"
    );
}

/// Q.6B on Windows: a notes directory that is a junction cannot send a write elsewhere, and
/// is not read (a note that is a link needs a privilege there to be made, and is left to the
/// Unix case, `a_note_is_not_written_through_a_link`).
#[cfg(windows)]
#[test]
fn a_notes_directory_that_is_a_junction_is_neither_written_into_nor_read() {
    if python().is_none() {
        return;
    }
    let linked = |world: &World| {
        projects(world);
        mkdir(world, "elsewhere/notes-elsewhere");
        world.write(
            &format!(
                "elsewhere/notes-elsewhere/{}.txt",
                session(world, "home/projects/alpha", "alpha")
            ),
            "not to be read\n",
        );
        directory_link(world, "elsewhere/notes-elsewhere", "state/notes");
    };
    let (world, output) = natively_in(
        "notes-junction-w",
        &linked,
        &["resume", "alpha", "--note", "mine"],
    );
    assert_eq!(output.status.code(), Some(1));
    let err = text_of(&world, &output.stderr);
    assert!(
        err.starts_with("ws: the notes directory (<ROOT>")
            && err.contains(") is a link, a junction or another reparse point")
            && err.ends_with("Nothing was written\n"),
        "{err}"
    );
    let kept = under_world(
        &world,
        &format!(
            "elsewhere/notes-elsewhere/{}.txt",
            session(&world, "home/projects/alpha", "alpha")
        ),
    );
    let listed: Vec<_> = std::fs::read_dir(kept.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        listed.len(),
        1,
        "nothing written through the junction: {listed:?}"
    );
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "not to be read\n");

    let (world, output) = natively_in("notes-junction-r", &linked, &["resume", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let err = text_of(&world, &output.stderr);
    assert!(
        err.starts_with("ws resume: the notes directory (<ROOT>")
            && err.contains(
                ") is not read: it is a link, a junction or another reparse point, which is \
                 not followed; the projects are listed without their notes"
            ),
        "{err}"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("not to be read"));
}

/// The record of a running job of this host's, naming the test's own process, started at
/// `started` (`running`'s, with another start).
fn running_since(world: &World, n: u32, under: &str, started: &str) {
    let mut over = RUNNING.to_vec();
    over.push(("pid", "<LIVE>"));
    let started = format!("\"{started}\"");
    over.push(("started", &started));
    record(world, n, &json_path(world, under), &over);
}

/// Q.1E, natively: a record from before supervisor identities, whose pid is a live process
/// that started before the record says its run did (within two seconds' slack: here the
/// test's own process, started before this record's time), is `unverified`: in that list
/// alone, not in `running` and not counted in `jobs=N`.
#[test]
fn a_live_legacy_pid_with_a_compatible_start_is_unverified() {
    if python().is_none() {
        return;
    }
    let now = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string();
    let setup = move |world: &World| {
        projects(world);
        running_since(world, 1, "home/projects/alpha", &now);
    };
    let (world, output) = natively_in("unverified", &setup, &["resume", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        text_of(&world, &output.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let alpha = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["label"] == "alpha")
        .unwrap();
    assert_eq!(alpha["running"], serde_json::json!([]));
    assert_eq!(alpha["unverified"], serde_json::json!([run_id(1)]));
    let (_, output) = natively_in("unverified-lines", &setup, &["resume", "--list"]);
    let lines = String::from_utf8_lossy(&output.stdout).into_owned();
    let alpha = lines
        .lines()
        .find(|line| line.contains("\talpha  "))
        .unwrap();
    assert!(alpha.contains("  jobs=0  "), "{alpha}");
}

/// Q.1E, natively: a record from before supervisor identities whose pid is a live process
/// that started after the record (beyond two seconds) is `unknown`: in neither list. (The
/// accepted `resume-reads-the-runs` of `records_reference.rs` and this suite's
/// `running-jobs` are such records.)
#[test]
fn a_live_legacy_pid_that_started_after_its_record_is_in_neither_list() {
    if python().is_none() {
        return;
    }
    let (world, output) = natively_in(
        "legacy-later",
        &|world: &World| {
            projects(world);
            running_since(world, 1, "home/projects/alpha", "2025-03-01T08:00:00+00:00");
        },
        &["resume", "--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        text_of(&world, &output.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let alpha = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["label"] == "alpha")
        .unwrap();
    assert_eq!(alpha["running"], serde_json::json!([]));
    assert_eq!(alpha["unverified"], serde_json::json!([]));
}

/// `decoded` undoes `exact()`, written out or plain, ended or not: what the Windows records'
/// streams (each line ending `\r\n`) are read back through, held here on every system.
#[test]
fn a_written_out_section_is_read_back_as_its_bytes() {
    for text in [
        "[\r\n  \"<ROOT>\\\\home\",\r\n  1\r\n]\r\n",
        "plain\nlines\n",
        "no end\r",
        "a\ttab, a \\ backslash and \u{1f600}\r\nnext\n",
        "\u{7}bell\n",
    ] {
        assert_eq!(decoded(&exact(text.as_bytes())), text, "{text:?}");
    }
}

/// Q.8: the picked directory is looked at once more immediately before the open's first
/// effect (`open_project`'s `still`). Here it is replaced by another directory after the
/// pick's first look: herdr-core's stand-in replaces it when it is asked what is live for
/// the open (its second `ls --json`; the first is the listing's). The open is refused there,
/// with nothing done: exit 1, no terminal made or attached to, no registry change, nothing
/// handed back. (Without that last look the open would make a terminal in the new
/// directory.) Linux: on Windows nothing holds workspaces and no program is asked between
/// the two looks.
#[cfg(target_os = "linux")]
#[test]
fn a_directory_replaced_after_the_pick_is_refused_before_the_first_effect() {
    if python().is_none() {
        return;
    }
    let (world, output) = natively_in(
        "still",
        &|world: &World| {
            picker(world, &["alpha  main"]);
            world.write(
                "fake/hc.between",
                "move-away\thome/projects/alpha\telsewhere/alpha-before\nmake-dir\thome/projects/alpha\nmake-dir\thome/projects/alpha/.git\n",
            );
            world.write("fake/hc.between-at", "ls --json\t2\n");
        },
        &["resume"],
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        text_of(&world, &output.stderr)
    );
    assert_eq!(text_of(&world, &output.stdout), "");
    assert_eq!(
        text_of(&world, &output.stderr),
        "ws: <ROOT>/home/projects/alpha is not the directory that was listed: another directory (or a link to one) has taken its place since; nothing was opened\n"
    );
    let calls = std::fs::read_to_string(world.root.join("fake/hc.calls")).unwrap();
    let asked: Vec<&str> = calls
        .lines()
        .map(|line| line.split("\tNO_COLOR=").next().unwrap())
        .collect();
    assert_eq!(asked, ["ls\t--json", "ls\t--json"], "{calls}");
    assert_eq!(
        std::fs::read_to_string(world.root.join("fake/between.done")).unwrap(),
        "move-away\thome/projects/alpha\telsewhere/alpha-before\nmake-dir\thome/projects/alpha\nmake-dir\thome/projects/alpha/.git\n"
    );
    let registry = std::fs::read_to_string(world.root.join("state/workspaces.json")).unwrap();
    assert!(
        !registry.contains(&session(&world, "home/projects/alpha", "alpha")),
        "{registry}"
    );
    assert!(
        !world.root.join("out/ws-out").exists(),
        "something was handed back"
    );
}
