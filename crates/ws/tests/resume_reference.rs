//! What `ws resume` does, on record (stage 2.6b, step 0), before it is ported. Nothing here
//! is a requirement on native code yet: the owner accepts these records (or marks what in
//! them is not to be reproduced) before 2.6b's implementation, which is then held to them.
//!
//! **What is observed.** `resume` is still the Python's (`scripts/ws/wslib/resume.py`), and
//! a person reaches it through the ws binary, which forwards it. So each case starts the ws
//! binary this tree builds (its release inputs are those of the released 0.1.18) in a
//! closed world (`support/worlds.rs`), and the binary forwards `resume` to the world's own
//! copy of the Python, as it does on a host. Where `resume` opens a workspace it hands
//! `ws open` back to that same binary (`core.owned`), which opens natively: what the binary
//! was asked, and what it did with the world's stand-ins, is part of the record. A few
//! cases start the Python by itself, with no binary behind it (`through: the Python
//! alone`).
//!
//! The world's PATH holds its stand-ins and nothing of the machine's: `git`, `zoxide`,
//! `mise`, `fzf`, `hc`, `zellij`, `pueue`, `wezterm` and the editor are `wsfake`
//! (which records its arguments, escaped, the directory it was started in, the named
//! variables and whether the hand-off variables reached it) or absent, and the guard
//! (`World::refuse_unless_isolated`) refuses to start `resume` from any world that could
//! reach the machine's programs, home, state or sessions. No real session, terminal,
//! picker, editor, registry, note or record of the machine's is touched.
//!
//! **The observation seam** (`support/resume_seam.py`), only for the cases that need it:
//! the binary is told to start it in place of `ws.py` (`WS_FORWARD_SCRIPT`), and it runs the
//! Python's own entry point after setting up at most these: a person at a terminal (the
//! Python's one question "is a person there?"); its liveness question (`os.kill(pid, 0)` on
//! Unix, `tasklist /FI "PID eq <pid>"` on Windows) watched, default-deny: the test's own
//! process is asked of the system, a listed pid is answered by the test (simulated, and said
//! so), and any other pid is refused unasked and fails the test; and steps made to the world
//! between the picker's answer and its use (a directory moved away or replaced). (On Windows
//! a stand-in `tasklist` on PATH would never be reached: CreateProcess looks in the system
//! directory first, so the Python's question is intercepted inside it, before it starts
//! anything.)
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
//! The records are written only by `WS_BLESS_RESUME_REFERENCE=1`, from the Python, for the
//! OS it runs on (Windows ones on a Windows runner), and are frozen by a digest once written
//! (`the_records_are_the_ones_the_python_wrote`). The parser record
//! (`fixtures/phase2/resume_args.json`, `support/resume_args.py`) is held the same way.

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

const BLESS: &str = "WS_BLESS_RESUME_REFERENCE";
const SEAM: &str = include_str!("support/resume_seam.py");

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

/// The Python started through the seam (`support/resume_seam.py`) in place of `ws.py`.
fn seam(world: &World) {
    world.write("work/resume_seam.py", SEAM);
    env(
        world,
        &format!("WS_FORWARD_SCRIPT={}", native(world, "work/resume_seam.py")),
    );
}

/// The Python's liveness question watched, default-deny (`os.kill` on Unix, `tasklist` on
/// Windows): the test's own pid asked of the system, these pids answered by the test.
fn liveness(world: &World, simulated: &[(&str, &str)]) {
    seam(world);
    let mut text = format!("{} real\n", std::process::id());
    for (pid, answer) in simulated {
        text.push_str(&format!("{pid} {answer}\n"));
    }
    world.write("liveness", &text);
}

/// A person at a terminal, whose picker answers as `picks` says; the Python is told there is
/// a person (through the seam), and so is the binary (`WS_DEBUG_TTY`, the debug build's).
fn person(world: &World, picks: &[&str]) {
    seam(world);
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
    liveness(
        world,
        &[("4194305", "no-such-process"), ("4194306", "not-permitted")],
    );
}

/// A running record whose liveness question ends in an error the Python does not expect
/// (simulated: invalid argument).
fn running_indeterminate(world: &World) {
    projects(world);
    running(
        world,
        1,
        &json_path(world, "home/projects/alpha"),
        "4194307",
    );
    liveness(world, &[("4194307", "invalid")]);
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
/// the registry is not (Unix).
fn note_registry_unwritable(world: &World) {
    projects(world);
    mkdir(world, "state/notes");
    set_mode(world, "state/notes", 0o700);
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
    // (Through the seam, so that what `ws open` is handed is on record.)
    seam(world);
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
    seam(world);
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
    seam(world);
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
    seam(world);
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
    liveness(world, &[("4194304", "no-such-process")]);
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

/// What the seam was set up to do in this world, said in the record.
fn seam_said(case: &Case, world: &World) -> String {
    if case.through != Through::Binary || !world.root.join("work/resume_seam.py").exists() {
        return String::new();
    }
    let mut what = vec!["every hand-over to the binary written down"];
    if world.root.join("tty").exists() {
        what.push("a person at a terminal");
    }
    if world.root.join("liveness").exists() {
        what.push("its liveness question watched (default-deny)");
    }
    if world.root.join("between").exists() {
        what.push("steps between the pick and its use");
    }
    format!(
        "# started through the seam (support/resume_seam.py): {}\n",
        what.join("; ")
    )
}

/// A running record of this host's would have the Python ask the system about its pid: only
/// through the seam's default-deny watch.
fn refuse_an_unwatched_liveness_question(case: &Case, world: &World) {
    let runs = world.root.join("state/runs");
    for entry in std::fs::read_dir(&runs).into_iter().flatten().flatten() {
        let text = std::fs::read_to_string(entry.path().join("record.json")).unwrap_or_default();
        if text.contains("\"running\"") {
            // (The seam is started by the binary in place of ws.py: the Python started by
            // itself, `.alone()`, never goes through it.)
            assert!(
                world.root.join("liveness").exists() && case.through == Through::Binary,
                "{}: a running record without the seam's liveness watch",
                case.name
            );
        }
    }
}

fn observe(case: &Case) -> String {
    let python = python().expect("a Python");
    // (A world is named by the case's place in CASES, not its name: a case's name holds
    // words other cases look for, and the world's path is in what they search.)
    let at = CASES
        .iter()
        .position(|each| std::ptr::eq(each, case))
        .expect("a case of CASES");
    let world = World::build(&format!("r{at}"), "python", &case.setup);
    assert!(
        world.root.join("only-world-path").exists(),
        "{}: the machine's PATH must be kept out",
        case.name
    );
    let _leaving = Leaving(&world);
    refuse_a_misleading_place(&world);
    refuse_an_unwatched_liveness_question(case, &world);
    let mut known = BTreeMap::new();
    digits_of(&world, &mut known);
    let live = std::process::id().to_string();
    let mut out = header(case);
    out.push_str(&seam_said(case, &world));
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
        let state = state_of(&world);
        let records = records_of(&world);
        let handed = hand_back(&world);
        let words = words(args, &world);
        let mut command = match case.through {
            Through::Binary => {
                let mut command = world.binary_command(python, "zsh", &[]);
                command.args(&words);
                command
            }
            Through::Python => {
                let plain: Vec<&str> = words.iter().map(|w| w.to_str().unwrap()).collect();
                world.python_command(python, "zsh", &plain)
            }
        };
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
        let after = state_of(&world);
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
            part("stdout", exact(&settle(&output.stdout)));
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

fn blessing() -> bool {
    std::env::var_os(BLESS).is_some_and(|value| value == "1")
}

/// Refuse what the records cannot be compared under: another Python than the ones they
/// were checked with, root on Unix (a closed file stops nothing), a umask other than 022 or
/// 002 (a mode would read otherwise).
fn python_version(python: &Path) -> String {
    let asked = Command::new(python)
        .args([
            "-I",
            "-c",
            "import sys; print('%d.%d' % sys.version_info[:2])",
        ])
        .output()
        .expect("the Python starts");
    String::from_utf8_lossy(&asked.stdout).trim().to_string()
}

fn refuse_an_unsupported_machine(python: &Path) {
    let version = python_version(python);
    let known: &[&str] = if cfg!(windows) {
        &["3.13"]
    } else {
        &["3.13", "3.14"]
    };
    assert!(
        known.contains(&version.as_str()),
        "the records were checked under Python {known:?}; this is {version}"
    );
    #[cfg(unix)]
    {
        // SAFETY: a plain call with no arguments.
        assert!(
            unsafe { libc::geteuid() } != 0,
            "run as an ordinary user: as root a closed file is no obstacle"
        );
        let mask = transcript::umask().unwrap_or(0o022);
        assert!(
            mask == 0o022 || mask == 0o002,
            "the records were made with the umask 022 or 002; this is {mask:03o}"
        );
    }
}

// --- the tests ------------------------------------------------------------------------------

/// Every case, run again and compared with its record (written instead under
/// `WS_BLESS_RESUME_REFERENCE=1`).
#[test]
fn resume_does_as_its_records_say() {
    let Some(python) = python() else {
        return;
    };
    refuse_an_unsupported_machine(python);
    let version = python_version(python);
    let mut wrong = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        if !case.pinned.is_empty() && version != "3.14" {
            assert!(!blessing(), "{}: written only by Python 3.14", case.name);
            eprintln!(
                "{}: not compared under Python {version} ({})",
                case.name, case.pinned
            );
            continue;
        }
        let seen = observe(case);
        let file = record_of(case);
        if blessing() {
            std::fs::create_dir_all(directory()).unwrap();
            std::fs::write(&file, &seen).unwrap();
            continue;
        }
        let kept = std::fs::read_to_string(&file)
            .map(|text| text.replace("\r\n", "\n"))
            .unwrap_or_else(|_| format!("(no record at {})\n", file.display()));
        if kept != seen {
            wrong.push(format!(
                "{}:\n--- the record\n{kept}--- now\n{seen}",
                case.name
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A record names a case, a case that runs here has its record, and every name is once
/// for each system.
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
    let Ok(entries) = std::fs::read_dir(directory()) else {
        assert!(blessing(), "no records");
        return;
    };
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
    }
    if !blessing() {
        for case in CASES.iter().filter(|case| here(case)) {
            assert!(record_of(case).exists(), "{}: no record", case.name);
        }
    }
}

/// The records, frozen: what the Python wrote, held to a digest, so that none is changed,
/// added or removed by accident (the parser record and the transcripts of both systems).
/// A record holds no carriage return; a Windows checkout may put one before each line
/// feed, and only that is undone, and only there.
#[test]
fn the_records_are_the_ones_the_python_wrote() {
    if blessing() {
        return;
    }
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

/// The parser record: what the Python's own parser of `resume` answers for each command
/// line (`support/resume_args.py`), compared with the Python at hand. What a line parses to
/// and its exit status are compared under any Python; the words argparse prints (usage,
/// help, errors) change between Python versions and are compared only under the Python that
/// wrote the record (3.14, the pinned one; CI's is another). Written instead under
/// `WS_BLESS_RESUME_REFERENCE=1`, by that Python only.
#[test]
fn the_parser_record_is_what_the_python_says() {
    const PINNED: &str = "3.14";
    let Some(python) = python() else {
        return;
    };
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let made = Command::new(python)
        .args(["-I", "-B"])
        .arg(tests.join("support/resume_args.py"))
        .arg(worlds::repo().join("scripts").join("ws"))
        .env_remove("COLUMNS")
        .env_remove("LINES")
        .output()
        .expect("the Python starts");
    assert!(made.status.success(), "{made:?}");
    let now_text = String::from_utf8(made.stdout)
        .unwrap()
        .replace("\r\n", "\n");
    let now: serde_json::Value = serde_json::from_str(&now_text).unwrap();
    let file = tests.join("fixtures/phase2/resume_args.json");
    if blessing() {
        assert_eq!(
            now["python"], PINNED,
            "the parser record is written only by Python {PINNED}"
        );
        std::fs::write(&file, &now_text).unwrap();
        return;
    }
    let kept_text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\r\n", "\n");
    if now["python"] == PINNED {
        assert!(
            kept_text == now_text,
            "the parser record differs from what Python {PINNED} says now"
        );
        return;
    }
    let kept: serde_json::Value = serde_json::from_str(&kept_text).unwrap();
    let outcome = |record: &serde_json::Value, case: &serde_json::Value| {
        let found = &record["outcomes"][case[2].as_u64().unwrap() as usize];
        match found.get("parsed") {
            Some(parsed) => format!("parsed {parsed}"),
            None => format!("exit {}", found["exit"]),
        }
    };
    let (kept_cases, now_cases) = (
        kept["cases"].as_array().unwrap(),
        now["cases"].as_array().unwrap(),
    );
    assert_eq!(kept_cases.len(), now_cases.len());
    let mut wrong = Vec::new();
    for (k, n) in kept_cases.iter().zip(now_cases) {
        assert_eq!((&k[0], &k[1]), (&n[0], &n[1]), "the command lines differ");
        let (was, is) = (outcome(&kept, k), outcome(&now, n));
        if was != is {
            wrong.push(format!("{} {}: recorded {was}, now {is}", k[0], k[1]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!(
        "compared what each line parses to and its exit status; the words only under Python {PINNED} (this is {})",
        now["python"]
    );
}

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

/// The seam is default-deny: a liveness question about a pid it was not told of is refused
/// without the system being asked, and the test that met it fails (`os.kill` on Unix,
/// `tasklist` on Windows).
#[test]
fn the_seam_refuses_a_question_about_a_process_that_is_not_the_tests() {
    let Some(python) = python() else {
        return;
    };
    let world = World::build("seam-refuses", "python", &|world: &World| {
        projects(world);
        running(
            world,
            1,
            &json_path(world, "home/projects/alpha"),
            "4194309",
        );
        liveness(world, &[]);
    });
    let _leaving = Leaving(&world);
    let mut command = world.binary_command(python, "zsh", &[]);
    command.args(["resume", "--json"]);
    not_inherited(&mut command);
    world.refuse_unless_isolated(&command);
    refuse_a_program_found_before_path("seam-refuses", python);
    let output = Held::start(command, None, false).finish("seam-refuses");
    assert!(!output.status.success());
    let question = if cfg!(windows) {
        "tasklist /FI PID eq 4194309 /FO CSV /NH"
    } else {
        "os.kill(4194309, 0)"
    };
    let refused = std::fs::read_to_string(world.root.join("work/seam-refused")).unwrap();
    assert_eq!(refused, format!("{question}\n"));
    let asked = std::fs::read_to_string(world.root.join("fake/liveness.asked")).unwrap();
    assert_eq!(
        asked,
        format!("{question}: refused by the seam: the system was not asked\n")
    );
}

/// `resume` is not started from a world that could reach the machine's programs: the guard
/// holds for the binary that forwards it and for the Python alone.
#[test]
fn resume_is_not_started_from_a_world_that_is_not_closed_off() {
    let Some(python) = python() else {
        return;
    };
    let world = World::build("not-closed", "python", &|world: &World| {
        projects(world);
        let _ = std::fs::remove_file(world.root.join("only-world-path"));
    });
    for start in [
        Box::new(|| {
            world.binary_command(python, "zsh", &["resume", "--json"]);
        }) as Box<dyn Fn()>,
        Box::new(|| {
            world.python_command(python, "zsh", &["resume", "--json"]);
        }),
    ] {
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(start));
        assert!(refused.is_err(), "resume was let start from an open world");
    }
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
