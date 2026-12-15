//! What the Python's `ws services`, `ws debug` and `ws backup` do, on record (stage 2.6a,
//! step 0), before any of them is ported. Nothing here is a requirement on the native code
//! yet: the owner accepts these records (or marks what in them is not to be reproduced)
//! before 2.6a's implementation, which is then held to them.
//!
//! Each case is the Python started by itself in a closed world (`support/worlds.rs`): its
//! PATH is the world's stand-ins and nothing of the machine's, and every program these
//! commands start or could start (mise, and through it restic and process-compose; rr; the
//! editor) is checked to be the world's own or nothing before anything starts
//! (`World::refuse_unless_isolated`). No real repository, service, trace store or editor
//! is reached, and no setting of restic, process-compose, rr or pueue is inherited.
//!
//! What was observed is a transcript (`fixtures/phase2/tools_reference/<case>.snap`, and
//! `.windows.snap` on Windows): the exit status, stdout and stderr as bytes, every
//! stand-in's arguments (escaped, so where one ends is never in doubt), the directory it
//! was started in and which of the named variables it was given, and every file written,
//! changed or removed with its Unix mode. Hidden, and only these: the world's own path,
//! the interpreter's, the names Python's `tempfile` makes up, the pid in a temporary file's
//! name, and the fake credentials a case sets (each named, with whether it appeared in an
//! argument list). A service's key and port are hidden only after they are checked to be
//! the ones the Python's formula gives for that directory.
//!
//! The records are written only by `WS_BLESS_TOOLS_REFERENCE=1`, from the Python, for the
//! OS it runs on (Windows ones on a Windows runner), and are frozen by a digest once
//! accepted (`the_records_are_the_ones_the_python_wrote`).
//!
//! Interrupts (Linux): `ws` is started in a process group of its own, and the interrupt
//! goes to that group, as a terminal's Ctrl-C does. The tool it reaches is the test's own
//! workload (`support/records_workload.py`), told to ignore an interrupt, as rr does
//! itself: it would go on until the test says so, and ends by itself after 30 seconds
//! whatever happens. The test asks after it by pid and start time, never by name.
//! Every start has a deadline (`transcript::Held`). No console is driven.

#[path = "support/transcript.rs"]
mod transcript;
#[path = "support/worlds.rs"]
mod worlds;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::Instant;

#[cfg(not(windows))]
use transcript::signal;
use transcript::wait_for;
use transcript::{Held, exact, mode_words, replace, roles, settle_interpreter, signal_of};
use worlds::{Content, World};

const WORKLOAD: &str = include_str!("support/records_workload.py");
const BLESS: &str = "WS_BLESS_TOOLS_REFERENCE";

#[derive(Clone, Copy, PartialEq)]
enum On {
    Both,
    /// Unix permissions, links, or a Unix-only behaviour of the Python's.
    Unix,
    /// rr, interrupts through a process group, a path that is not UTF-8.
    Linux,
    Windows,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Run,
    /// An interrupt once the tool has said it is ready: on Linux SIGINT to the process group
    /// of `ws`, as a terminal's Ctrl-C; on Windows Ctrl-C in a console of the test's own with
    /// no window (`wsconsole`), to every process in it and nothing outside it.
    Interrupt,
    /// SIGTERM to `ws` alone once the tool has said it is ready (Linux).
    Terminate,
    /// SIGHUP to `ws` alone once the tool has said it is ready (Linux).
    HangUp,
}

/// Which implementation a transcript is of: the Python's (what the records are), or the
/// binary's (held to them, and to the owner's decisions where they depart: stage 2.6a).
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Python,
    Rust,
}

/// How long the binary's interrupt cases leave the tool running after the interrupt before
/// the test releases it: four times the quarter of a second the Python gave a tool before
/// killing it, so a tool killed early is seen gone.
#[cfg(not(windows))]
const GRACE: std::time::Duration = std::time::Duration::from_secs(1);

struct Case {
    name: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    on: On,
    act: Act,
    /// Started in a directory whose name is not UTF-8 (`ODD`), Linux.
    odd_cwd: bool,
    /// What the record shows.
    note: &'static str,
    /// Where the record is a historical behaviour an owner's decision departs from: which,
    /// and what (the record is then not a requirement on the native code in that).
    departs: &'static str,
    /// Where it is a behaviour the owner has yet to decide on.
    open: &'static str,
}

const fn case(name: &'static str, args: &'static [&'static str], setup: fn(&World)) -> Case {
    Case {
        name,
        args,
        setup,
        on: On::Both,
        act: Act::Run,
        odd_cwd: false,
        note: "",
        departs: "",
        open: "",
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
    const fn odd_cwd(mut self) -> Case {
        self.odd_cwd = true;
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
    // (No case is open now: every question the owner was asked was decided on 2026-12-15.)
    #[allow(dead_code)]
    const fn open(mut self, open: &'static str) -> Case {
        self.open = open;
        self
    }
}

fn python() -> Option<&'static Path> {
    static PYTHON: OnceLock<Option<PathBuf>> = OnceLock::new();
    PYTHON.get_or_init(worlds::python).as_deref()
}

// --- fixtures ---------------------------------------------------------------------------

/// The fake credentials a case may set: never real, each named in a record by what it is.
const SENTINELS: &[(&str, &str)] = &[
    ("a password", "sentinel-password-7f3a"),
    (
        "a repository's user information",
        "sentinel-user:sentinel-secret",
    ),
    ("a password file's path", "sentinel-password-file"),
];

/// The directories whose service key and port are hidden (after being checked).
const KEYED: &[&str] = &[
    "home/projects/alpha",
    "home/projects/alpha-wt",
    "home/plain",
];

/// A directory name that is not UTF-8 (Linux).
#[cfg(unix)]
const ODD: &[u8] = b"home/projects/caf\xff";

/// Append lines to the world's `env` file (`NAME=value`, `<ROOT>` the world's path).
fn env(world: &World, lines: &[&str]) {
    let file = world.root.join("env");
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    std::fs::write(file, text).unwrap();
}

/// The world every case starts from: nothing of the machine's on PATH; commands run in a
/// project's worktree; each stand-in records its arguments (escaped), its directory, the
/// trace store it was given, and only whether restic's and process-compose's settings
/// were set.
fn base(world: &World) {
    world.write("only-world-path", "");
    env(
        world,
        &[
            "WSFAKE_RECORD_CWD=1",
            "WSFAKE_ESCAPE=1",
            "WSFAKE_RECORD_ENV=NO_COLOR,_RR_TRACE_DIR",
            "WSFAKE_RECORD_PRESENCE=RESTIC_REPOSITORY,RESTIC_REPOSITORY_FILE,RESTIC_PASSWORD,\
             RESTIC_PASSWORD_FILE,RESTIC_PASSWORD_COMMAND,PC_PORT_NUM,_RR_TRACE_DIR",
        ],
    );
    world.project("home/projects/alpha");
    world.write("cwd", "home/projects/alpha");
    world.stand_in("ws-test-editor");
}

fn status(world: &World, tool: &str, code: i32) {
    world.write(&format!("fake/{tool}.exit"), &format!("{code}\n"));
}

fn without(world: &World, tool: &str) {
    for name in [tool.to_string(), format!("{tool}.exe")] {
        let _ = std::fs::remove_file(world.root.join("bin").join(name));
    }
}

/// A tool that ignores an interrupt and goes on until the test says so, standing in for
/// `name`. Linux: the test's own workload (`on-int:deaf`, set before it says it is ready),
/// started by a script that keeps what it was started with beside it and, given `--target
/// <dir>` of a directory that is there, first leaves a partly restored file in it (with the
/// shell's own commands: nothing of the machine's is on the world's PATH). Windows: the
/// stand-in's `.deaf`.
fn deaf(world: &World, name: &str) {
    if cfg!(windows) {
        // It ends by itself after 5 seconds, well inside the console helper's 30.
        world.write(&format!("fake/{name}.deaf"), "5\n");
        world.write("work/.keep", "");
        return;
    }
    tool_script(world, name, &format!("who:{name} on-int:deaf ready linger"));
}

/// A tool that the system ends with `signal` as soon as it starts (Linux).
fn dies(world: &World, name: &str, signal: &str) {
    tool_script(world, name, &format!("who:{name} die:{signal}"));
}

/// `name` on the world's PATH as a script that runs the test's workload with `steps`.
fn tool_script(world: &World, name: &str, steps: &str) {
    let python = python().expect("a Python");
    world.write("work/w.py", WORKLOAD);
    let root = world.root.display().to_string();
    assert!(
        !root.contains('\'') && !python.display().to_string().contains('\''),
        "a quote in a path the stand-in's script names"
    );
    // (Asked where the pinned restic is, as the binary asks mise first: answered at once,
    // and not counted as the tool's start. The Python never asks.)
    let script = format!(
        "#!/bin/sh\n[ \"$3\" = which ] && [ \"$4\" = --tool ] && [ \"$5 $6\" = 'restic restic' ] && {{ printf '%s\\n' '{root}/bin/restic'; exit 0; }}\n\
         printf '%s\\n' \"$@\" > '{root}/work/{name}-args'\n\
         prev=\nfor a in \"$@\"; do\n  if [ \"$prev\" = --target ] && [ -d \"$a\" ]; then printf 'partly restored\\n' > \"$a/partial\"; fi\n  prev=$a\ndone\n\
         exec '{}' '{root}/work/w.py' {steps}\n",
        python.display()
    );
    without(world, name);
    let path = world.root.join("bin").join(name);
    std::fs::write(&path, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn mode(world: &World, path: &str, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(world.root.join(path), std::fs::Permissions::from_mode(mode))
            .unwrap();
    }
    #[cfg(not(unix))]
    let _ = (world, path, mode);
}

fn link(world: &World, link: &str, to: &str) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, world.root.join(link)).unwrap();
    #[cfg(not(unix))]
    let _ = (world, link, to);
}

// services

fn services(world: &World) {
    base(world);
}
fn services_deeper(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("home/projects/alpha/src/deep")).unwrap();
    world.write("cwd", "home/projects/alpha/src/deep");
}
fn services_linked_worktree(world: &World) {
    base(world);
    world.write(
        "home/projects/alpha-wt/.git",
        "gitdir: ../alpha/.git/worktrees/wt\n",
    );
    world.write("cwd", "home/projects/alpha-wt");
}
fn services_outside(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("home/plain")).unwrap();
    world.write("cwd", "home/plain");
}
fn services_fails(world: &World) {
    base(world);
    status(world, "mise", 3);
}
fn services_no_mise(world: &World) {
    base(world);
    without(world, "mise");
}
fn services_open_state(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("state/services")).unwrap();
    mode(world, "state/services", 0o755);
}
fn port(world: &World, value: &str) {
    base(world);
    env(world, &[&format!("PC_PORT_NUM={value}")]);
}
fn port_8123(world: &World) {
    port(world, "8123");
}
fn port_text(world: &World) {
    port(world, "abc");
}
fn port_empty(world: &World) {
    port(world, "");
}
fn port_space(world: &World) {
    port(world, " 8080");
}
fn port_sign(world: &World) {
    port(world, "+80");
}
fn port_zero_first(world: &World) {
    port(world, "080");
}
fn port_too_big(world: &World) {
    port(world, "70000");
}
fn services_long_state(world: &World) {
    base(world);
    env(
        world,
        &[&format!("WS_STATE_DIR=<ROOT>/state/{}", "d".repeat(100))],
    );
}
fn services_odd_directory(world: &World) {
    base(world);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let dir = world.root.join(std::ffi::OsStr::from_bytes(ODD));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
    }
}
fn services_interrupted(world: &World) {
    base(world);
    deaf(world, "mise");
}
fn services_tool_killed(world: &World) {
    base(world);
    dies(world, "mise", "KILL");
}
fn services_status_large(world: &World) {
    base(world);
    status(world, "mise", -1_073_741_510);
}

// debug

fn debug(world: &World) {
    base(world);
    world.stand_in("rr");
}
fn debug_no_rr(world: &World) {
    base(world);
}
fn debug_record_fails(world: &World) {
    debug(world);
    world.write("fake/rr.rules", "record\t\t1\n");
}
fn debug_replay_fails(world: &World) {
    debug(world);
    world.write("fake/rr.rules", "replay\t\t4\n");
}
fn debug_fails(world: &World) {
    debug(world);
    status(world, "rr", 5);
}
fn debug_trace_store(world: &World) {
    debug(world);
    env(world, &["_RR_TRACE_DIR=<ROOT>/traces"]);
}
fn debug_interrupted(world: &World) {
    base(world);
    deaf(world, "rr");
}
fn debug_tool_killed(world: &World) {
    base(world);
    dies(world, "rr", "KILL");
}

// backup

/// `backup.toml`, with `<ROOT>` the world's path (as text TOML reads literally).
fn config(world: &World, text: &str) {
    world.write(
        "cfg/backup.toml",
        &text.replace("<ROOT>", &world.root.display().to_string()),
    );
}

const REPOSITORY: &str = "repository = '<ROOT>/repository'\n";
const WITH_PATHS: &str = "repository = '<ROOT>/repository'\npaths = ['~/notes', '<ROOT>/home/projects/alpha']\nexclude = ['node_modules', '.venv', '__pycache__']\n";

fn backup(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("home/notes")).unwrap();
}
fn backup_configured(world: &World) {
    backup(world);
    config(world, WITH_PATHS);
}
fn config_present(world: &World) {
    backup(world);
    config(world, "# mine\npaths = []\n");
}
fn config_editor_fails(world: &World) {
    backup(world);
    status(world, "ws-test-editor", 3);
}
fn config_no_editor(world: &World) {
    backup(world);
    env(world, &["EDITOR="]);
}
fn config_closed(world: &World) {
    backup(world);
    mode(world, "cfg", 0o500);
}
fn repository_from_file(world: &World) {
    backup(world);
    config(
        world,
        "repository = '<ROOT>/repository'\npassword_file = '~/.config/restic/password'\n",
    );
}
fn repository_from_environment(world: &World) {
    backup(world);
    env(
        world,
        &["RESTIC_REPOSITORY=<ROOT>/repository-from-the-environment"],
    );
}
fn repository_from_both(world: &World) {
    backup(world);
    config(world, REPOSITORY);
    env(
        world,
        &["RESTIC_REPOSITORY=<ROOT>/repository-from-the-environment"],
    );
}
fn repository_file_only(world: &World) {
    backup(world);
    env(world, &["RESTIC_REPOSITORY_FILE=<ROOT>/repository-name"]);
}
fn repository_file_and_config(world: &World) {
    backup(world);
    config(world, REPOSITORY);
    env(world, &["RESTIC_REPOSITORY_FILE=<ROOT>/repository-name"]);
}
fn repository_both_environment(world: &World) {
    backup(world);
    env(
        world,
        &[
            "RESTIC_REPOSITORY=<ROOT>/repository-from-the-environment",
            "RESTIC_REPOSITORY_FILE=<ROOT>/repository-name",
        ],
    );
}
fn repository_empty_in_file(world: &World) {
    backup(world);
    config(world, "repository = ''\n");
    env(
        world,
        &["RESTIC_REPOSITORY=<ROOT>/repository-from-the-environment"],
    );
}
fn repository_empty_environment(world: &World) {
    backup(world);
    env(world, &["RESTIC_REPOSITORY="]);
}
fn repository_tilde(world: &World) {
    backup(world);
    config(world, "repository = '~/backups'\n");
}
fn repository_tilde_user(world: &World) {
    backup(world);
    config(world, "repository = '~someone/backups'\n");
}
fn repository_not_text(world: &World) {
    backup(world);
    config(world, "repository = 3\n");
}
fn password_file_not_text(world: &World) {
    backup(world);
    config(
        world,
        "repository = '<ROOT>/repository'\npassword_file = []\n",
    );
}
fn paths_not_a_list(world: &World) {
    backup(world);
    config(
        world,
        "repository = '<ROOT>/repository'\npaths = '~/notes'\n",
    );
}
fn exclude_not_text(world: &World) {
    backup(world);
    config(
        world,
        "repository = '<ROOT>/repository'\npaths = ['~/notes']\nexclude = [1]\n",
    );
}
fn config_malformed(world: &World) {
    backup(world);
    config(world, "repository = \n");
}
fn config_toml_1_1(world: &World) {
    backup(world);
    // `\e` is an escape of TOML 1.1, not of 1.0.
    config(world, "repository = \"\\e<ROOT>/repository\"\n");
}
fn config_a_directory(world: &World) {
    backup(world);
    std::fs::create_dir_all(world.root.join("cfg/backup.toml")).unwrap();
}
fn credentials(world: &World) {
    backup(world);
    env(
        world,
        &[
            "RESTIC_PASSWORD=sentinel-password-7f3a",
            "RESTIC_REPOSITORY=rest:https://sentinel-user:sentinel-secret@example.invalid/repository",
        ],
    );
}
fn credentials_in_the_file(world: &World) {
    backup(world);
    config(
        world,
        "repository = 'rest:https://sentinel-user:sentinel-secret@example.invalid/repository'\npassword_file = '<ROOT>/sentinel-password-file'\n",
    );
}
fn run_fails(world: &World) {
    backup_configured(world);
    status(world, "mise", 3);
}
fn run_no_mise(world: &World) {
    backup_configured(world);
    without(world, "mise");
}
fn run_no_paths(world: &World) {
    backup(world);
    config(world, "repository = '<ROOT>/repository'\npaths = []\n");
}
fn run_missing_path(world: &World) {
    backup(world);
    config(
        world,
        "repository = '<ROOT>/repository'\npaths = ['~/notes', '~/gone']\n",
    );
}
fn run_relative_path(world: &World) {
    backup(world);
    std::fs::create_dir_all(world.root.join("home/projects/alpha/notes")).unwrap();
    config(
        world,
        "repository = '<ROOT>/repository'\npaths = ['notes']\n",
    );
}
fn run_linked_path(world: &World) {
    backup(world);
    link(world, "home/notes-link", "notes");
    config(
        world,
        "repository = '<ROOT>/repository'\npaths = ['~/notes-link']\n",
    );
}
fn run_odd_excludes(world: &World) {
    backup(world);
    config(
        world,
        "repository = '<ROOT>/repository'\npaths = ['~/notes']\nexclude = ['*.tmp', 'two words', '--not-an-option']\n",
    );
}
fn run_interrupted(world: &World) {
    backup_configured(world);
    deaf(world, "mise");
}
fn restore_empty(world: &World) {
    backup_configured(world);
    std::fs::create_dir_all(world.root.join("home/restored")).unwrap();
}
fn restore_not_empty(world: &World) {
    backup_configured(world);
    world.write("home/restored/kept", "mine\n");
}
fn restore_a_file(world: &World) {
    backup_configured(world);
    world.write("home/restored", "a file\n");
}
fn restore_link_to_empty(world: &World) {
    backup_configured(world);
    std::fs::create_dir_all(world.root.join("home/elsewhere")).unwrap();
    link(world, "home/restored", "elsewhere");
}
fn restore_link_to_full(world: &World) {
    backup_configured(world);
    world.write("home/elsewhere/kept", "mine\n");
    link(world, "home/restored", "elsewhere");
}
fn restore_dangling(world: &World) {
    backup_configured(world);
    link(world, "home/restored", "nowhere");
}
fn restore_junction(world: &World) {
    backup_configured(world);
    std::fs::create_dir_all(world.root.join("home/elsewhere")).unwrap();
    #[cfg(windows)]
    {
        let made = Command::new("cmd")
            .arg("/c")
            .arg("mklink")
            .arg("/J")
            .arg(world.root.join("home").join("restored"))
            .arg(world.root.join("home").join("elsewhere"))
            .output()
            .expect("cmd starts");
        assert!(made.status.success(), "the junction: {made:?}");
    }
}
/// A restore that leaves something behind in its target before it fails.
fn partly(world: &World) {
    world.write("fake/mise.tree", "notes\tdir\t750\nnotes/a\tfile\t640\n");
}
fn restore_fails(world: &World) {
    backup_configured(world);
    status(world, "mise", 1);
    partly(world);
}
fn verify_fails(world: &World) {
    backup_configured(world);
    status(world, "mise", 3);
    partly(world);
}
fn verify_hard_link(world: &World) {
    backup_configured(world);
    world.write("home/outside", "a file outside the restore\n");
    mode(world, "home/outside", 0o444);
    world.write(
        "fake/mise.tree",
        "notes\tdir\t555\nnotes/outside\thardlink\thome/outside\n",
    );
}
fn restore_link_above(world: &World) {
    backup_configured(world);
    std::fs::create_dir_all(world.root.join("home/elsewhere")).unwrap();
    link(world, "home/via", "elsewhere");
}
fn restore_link_to_a_file(world: &World) {
    backup_configured(world);
    world.write("home/a-file", "a file\n");
    link(world, "home/restored", "a-file");
}
fn run_tool_killed(world: &World) {
    backup_configured(world);
    dies(world, "mise", "KILL");
}
fn run_status_large(world: &World) {
    backup_configured(world);
    // What Windows gives a program ended by Ctrl-C (STATUS_CONTROL_C_EXIT).
    status(world, "mise", -1_073_741_510);
}
fn verify_interrupted(world: &World) {
    backup_configured(world);
    deaf(world, "mise");
}
fn verify_read_only(world: &World) {
    backup_configured(world);
    world.write(
        "fake/mise.tree",
        "notes\tdir\t555\nnotes/a\tfile\t444\nnotes/deeper\tdir\t500\nnotes/deeper/b\tfile\t400\n",
    );
}

const SERVICES_LIMIT: &str = "L16, M5: the socket path is passed on whatever its length (a Unix socket path holds 107 bytes and a terminating NUL; natively refused before process-compose starts)";
const KILLED: &str = "L18, M6, decided 2026-12-15: the interrupt reaches the tool and ws alike. On Linux the Python gives the tool a quarter of a second (`subprocess.run`) and then kills it; on Windows its wait for the tool is not interrupted, so it waits for the tool to end. Either way it then returns 130, whatever the tool returned. Natively the interrupt is the tool's and ws waits for it: a nonzero status of the tool is kept, and 130 if it returned 0 after the interrupt was observed";
const PORT: &str = "L16, M5, decided 2026-12-15: PC_PORT_NUM is passed as it is; natively it must be ASCII decimal digits naming a port from 1 to 65535 (leading zeros accepted, the value passed as given); empty, whitespace, a sign, zero, other text and overflow are refused";
const SIGNALLED: &str = "L19, M6: a tool ended by a signal: the Python returns 256 less the signal's number (247 for a kill); natively 128 plus it (137)";
const EXEC: &str = "decided 2026-12-15: natively `ws services` hands over to process-compose by exec on Unix, so a signal to that pid reaches the tool itself: there is no separate ws parent";
const LEFT: &str = "decided 2026-12-15: ws ended alone leaves the tool running and its directory with what was restored; ws neither ends the tool nor removes the directory, and no later run recovers it";
const SYSTEM_WORDS: &str = "decided 2026-12-15: the system's error as the Python words it (`[Errno N]`, a temporary file's name) is not held; the refusal, its relevant information, its order and status 2 are";

const CASES: &[Case] = &[
    // --- services ---
    case("services-help", &["services", "--help"], services)
        .note("the fixed text; nothing started, no directory made"),
    case("services-help-short", &["services", "-h"], services),
    case("services-help-later", &["services", "up", "--help"], services)
        .note("help is the Python's only as the first word: here process-compose is asked"),
    case("services-default", &["services"], services).note("no arguments: `up`"),
    case(
        "services-arguments",
        &[
            "services",
            "up",
            "-D",
            "--",
            "two words",
            "--flag=a b",
            "tab\there",
        ],
        services,
    ),
    case("services-deeper", &["services", "up"], services_deeper)
        .note("the worktree around the current directory"),
    case(
        "services-linked-worktree",
        &["services", "up"],
        services_linked_worktree,
    ),
    case("services-outside", &["services", "up"], services_outside)
        .note("no worktree around it: the directory itself"),
    case("services-status", &["services", "up"], services_fails),
    case("services-no-mise", &["services", "up"], services_no_mise)
        .departs("L19, M6: mise missing is 127 and nothing said; natively a program that cannot be started is said, with 127"),
    case("services-open-state", &["services", "up"], services_open_state)
        .on(On::Unix)
        .note("an existing services directory open to others is made 0700"),
    case("services-port", &["services", "up"], port_8123).note(
        "Windows: PC_PORT_NUM is the port; elsewhere it is only inherited by process-compose",
    ),
    case("services-port-text", &["services", "up"], port_text)
        .on(On::Windows)
        .departs(PORT),
    case("services-port-empty", &["services", "up"], port_empty)
    .departs(PORT).on(On::Windows),
    case("services-port-space", &["services", "up"], port_space)
    .departs(PORT).on(On::Windows),
    case("services-port-sign", &["services", "up"], port_sign)
    .departs(PORT).on(On::Windows),
    case("services-port-zero-first", &["services", "up"], port_zero_first)
    .note("decided 2026-12-15: a leading zero is accepted and the value passed as given").on(On::Windows),
    case("services-port-too-big", &["services", "up"], port_too_big)
    .departs(PORT).on(On::Windows),
    case("services-long-socket", &["services", "up"], services_long_state)
        .on(On::Linux)
        .departs(SERVICES_LIMIT),
    case(
        "services-path-not-utf8",
        &["services", "up"],
        services_odd_directory,
    )
    .on(On::Linux)
    .odd_cwd()
    .departs("L16, M5: a directory whose path is not UTF-8 stops the Python; natively refused"),
    case(
        "services-interrupted",
        &["services", "up"],
        services_interrupted,
    )
    .on(On::Both)
    .act(Act::Interrupt)
    .departs(KILLED),
    // --- debug ---
    case("debug-help", &["debug", "--help"], debug),
    case("debug-nothing", &["debug"], debug),
    case("debug-unknown", &["debug", "bogus"], debug),
    case("debug-windows", &["debug", "check"], debug)
        .on(On::Windows)
        .note("refused on Windows, after parsing"),
    case(
        "debug-windows-record",
        &["debug", "record", "--", "prog"],
        debug,
    )
    .on(On::Windows),
    case("debug-no-rr", &["debug", "check"], debug_no_rr).on(On::Linux),
    case("debug-check", &["debug", "check"], debug)
        .on(On::Linux)
        .note("a private temporary trace store for the check alone, removed after"),
    case("debug-check-record-fails", &["debug", "check"], debug_record_fails)
        .on(On::Linux)
        .note("no replay after a failed record"),
    case("debug-check-replay-fails", &["debug", "check"], debug_replay_fails).on(On::Linux),
    case(
        "debug-record",
        &["debug", "record", "--", "./prog", "a b", "--flag"],
        debug,
    )
    .on(On::Linux),
    case(
        "debug-record-without-dashes",
        &["debug", "record", "prog", "--flag"],
        debug,
    )
    .on(On::Linux),
    case(
        "debug-record-two-dashes",
        &["debug", "record", "--", "--", "x"],
        debug,
    )
    .on(On::Linux)
    .note("one `--` is taken off"),
    case("debug-record-nothing", &["debug", "record"], debug).on(On::Linux),
    case("debug-record-only-dashes", &["debug", "record", "--"], debug).on(On::Linux),
    case("debug-replay", &["debug", "replay"], debug).on(On::Linux),
    case(
        "debug-replay-arguments",
        &["debug", "replay", "-a", "trace dir"],
        debug,
    )
    .on(On::Linux),
    case("debug-status", &["debug", "replay"], debug_fails).on(On::Linux),
    case(
        "debug-trace-store",
        &["debug", "record", "--", "prog"],
        debug_trace_store,
    )
    .on(On::Linux)
    .note("a trace store the person set is passed on to record"),
    case(
        "debug-check-trace-store",
        &["debug", "check"],
        debug_trace_store,
    )
    .on(On::Linux)
    .note("the check's own store replaces the person's for the check"),
    case(
        "debug-record-interrupted",
        &["debug", "record", "--", "prog"],
        debug_interrupted,
    )
    .on(On::Linux)
    .act(Act::Interrupt)
    .departs(KILLED),
    case(
        "debug-check-interrupted",
        &["debug", "check"],
        debug_interrupted,
    )
    .on(On::Linux)
    .act(Act::Interrupt)
    .note("the record is interrupted; replay is never started")
    .departs(KILLED),
    // --- backup: the command line and the configuration ---
    case("backup-help", &["backup", "--help"], backup),
    case("backup-nothing", &["backup"], backup),
    case("backup-run-help", &["backup", "run", "--help"], backup),
    case("backup-restore-help", &["backup", "restore", "--help"], backup),
    case("backup-config", &["backup", "config"], backup)
        .note("the template written private, then the editor"),
    case("backup-config-present", &["backup", "config"], config_present)
        .note("an existing file is left as it is"),
    case(
        "backup-config-editor-fails",
        &["backup", "config"],
        config_editor_fails,
    ),
    case("backup-config-no-editor", &["backup", "config"], config_no_editor)
    .departs("L19, M6: an editor that cannot be started is 127 and nothing said; natively said, with 127")
        .note("no editor named and none found: `vi`, which is nowhere"),
    case("backup-config-closed", &["backup", "config"], config_closed)
    .departs(SYSTEM_WORDS).on(On::Unix),
    case("backup-no-repository", &["backup", "snapshots"], backup),
    case(
        "backup-repository-from-file",
        &["backup", "snapshots"],
        repository_from_file,
    ),
    case(
        "backup-repository-from-environment",
        &["backup", "snapshots"],
        repository_from_environment,
    )
    .departs("L20, M4: the environment's repository is put in the argument list"),
    case(
        "backup-repository-from-both",
        &["backup", "snapshots"],
        repository_from_both,
    )
    .departs("L11, M4: the file's repository wins, silently; natively refused, naming both sources"),
    case(
        "backup-repository-file-only",
        &["backup", "snapshots"],
        repository_file_only,
    ),
    case(
        "backup-repository-file-and-config",
        &["backup", "snapshots"],
        repository_file_and_config,
    )
    .departs("L11, M4: `--repo` beside RESTIC_REPOSITORY_FILE, which restic 0.20 refuses (by its source, not observed); natively refused, naming both sources"),
    case(
        "backup-repository-both-environment",
        &["backup", "snapshots"],
        repository_both_environment,
    )
    .departs("L11, M4: two non-empty sources of a repository in the environment; natively refused, naming both"),
    case(
        "backup-repository-empty-in-file",
        &["backup", "snapshots"],
        repository_empty_in_file,
    )
    .note("decided 2026-12-15: an empty `repository` in the file is absent; the environment's is then the one source"),
    case(
        "backup-repository-empty-environment",
        &["backup", "snapshots"],
        repository_empty_environment,
    ),
    case("backup-repository-tilde", &["backup", "snapshots"], repository_tilde),
    case(
        "backup-repository-tilde-user",
        &["backup", "snapshots"],
        repository_tilde_user,
    )
    .note("only `~`, `~/` and `~\\` are expanded"),
    case(
        "backup-repository-not-text",
        &["backup", "snapshots"],
        repository_not_text,
    ),
    case(
        "backup-password-file-not-text",
        &["backup", "snapshots"],
        password_file_not_text,
    ),
    case(
        "backup-paths-not-a-list",
        &["backup", "snapshots"],
        paths_not_a_list,
    ),
    case(
        "backup-exclude-not-text",
        &["backup", "snapshots"],
        exclude_not_text,
    ),
    case(
        "backup-config-malformed",
        &["backup", "snapshots"],
        config_malformed,
    )
    .departs("L21, M4: the Python's TOML parser's own wording; natively the native parser's, status 2 as here"),
    case(
        "backup-config-toml-1-1",
        &["backup", "snapshots"],
        config_toml_1_1,
    )
    .departs("L21, M4: the Python reads TOML 1.0 and refuses a TOML 1.1 escape (`\\e`); natively the binary reads TOML 1.1 and accepts it, and the difference is documented"),
    case(
        "backup-config-a-directory",
        &["backup", "snapshots"],
        config_a_directory,
    )
    .departs(SYSTEM_WORDS),
    case("backup-credentials", &["backup", "snapshots"], credentials)
        .note("fake credentials in the environment: where they went"),
    case(
        "backup-credentials-in-the-file",
        &["backup", "snapshots"],
        credentials_in_the_file,
    )
    .note("fake credentials in backup.toml: where they went"),
    // --- backup: the actions ---
    case("backup-init", &["backup", "init"], backup_configured),
    case("backup-snapshots", &["backup", "snapshots"], backup_configured),
    case(
        "backup-snapshots-json",
        &["backup", "snapshots", "--json"],
        backup_configured,
    ),
    case("backup-ls", &["backup", "ls"], backup_configured),
    case(
        "backup-ls-a-snapshot",
        &["backup", "ls", "--", "-odd"],
        backup_configured,
    ),
    case("backup-check", &["backup", "check"], backup_configured),
    case(
        "backup-check-read-data",
        &["backup", "check", "--read-data"],
        backup_configured,
    ),
    case("backup-run", &["backup", "run"], backup_configured),
    case(
        "backup-run-dry-run",
        &["backup", "run", "--dry-run"],
        backup_configured,
    ),
    case("backup-run-status", &["backup", "run"], run_fails),
    case("backup-run-no-mise", &["backup", "run"], run_no_mise)
        .departs("L19, M6: mise missing is 127 and nothing said; natively a program that cannot be started is said, with 127"),
    case("backup-run-no-paths", &["backup", "run"], run_no_paths),
    case("backup-run-missing-path", &["backup", "run"], run_missing_path),
    case(
        "backup-run-relative-path",
        &["backup", "run"],
        run_relative_path,
    )
    .departs("L12, M4: a relative path is taken from the current directory; natively refused"),
    case("backup-run-linked-path", &["backup", "run"], run_linked_path)
        .on(On::Unix)
        .note("a path through a link is given to restic resolved"),
    case("backup-run-excludes", &["backup", "run"], run_odd_excludes),
    case(
        "backup-run-interrupted",
        &["backup", "run"],
        run_interrupted,
    )
    .on(On::Both)
    .act(Act::Interrupt)
    .departs(KILLED),
    // --- backup: restore and verify ---
    case(
        "backup-restore-absent",
        &["backup", "restore", "latest", "--target", "~/restored"],
        backup_configured,
    )
    .departs("L13, M4: natively ws creates an absent target itself (its parent existing), private and exclusively"),
    case(
        "backup-restore-empty",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_empty,
    ),
    case(
        "backup-restore-not-empty",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_not_empty,
    ),
    case(
        "backup-restore-a-file",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_a_file,
    ),
    case(
        "backup-restore-link-to-empty",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_link_to_empty,
    )
    .on(On::Unix)
    .departs("L13, M4: a link is followed, and the restore goes where it points; natively refused"),
    case(
        "backup-restore-link-to-full",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_link_to_full,
    )
    .departs("L13, M4: natively refused as a link, whatever it points to (the refusal is the same; its words may differ)")
    .on(On::Unix),
    case(
        "backup-restore-dangling",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_dangling,
    )
    .on(On::Unix)
    .departs("L13, M4: a dangling link is followed to where it points; natively refused"),
    case(
        "backup-restore-junction",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_junction,
    )
    .on(On::Windows)
    .departs("L13, M4: a junction is followed; natively refused"),
    case(
        "backup-restore-missing-parent",
        &["backup", "restore", "latest", "--target", "~/not/yet/restored"],
        backup_configured,
    )
    .departs("L13, M4: natively refused: an absent target's parent must exist"),
    case(
        "backup-restore-relative",
        &["backup", "restore", "latest", "--target", "restored"],
        backup_configured,
    ),
    case(
        "backup-restore-trailing-separator",
        &["backup", "restore", "latest", "--target", "~/restored/"],
        restore_empty,
    )
    .note("decided 2026-12-15: a trailing separator is accepted, and does not bypass the refusal of a link as the final component"),
    case(
        "backup-restore-includes",
        &[
            "backup",
            "restore",
            "latest",
            "--target",
            "~/restored",
            "--include",
            "notes",
            "--include",
            "two words",
        ],
        backup_configured,
    ),
    case(
        "backup-restore-status",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_fails,
    )
    .note("restic's status; nothing removed"),
    case("backup-verify", &["backup", "verify"], backup_configured)
        .note("a temporary directory of its own, removed after"),
    case(
        "backup-verify-includes",
        &["backup", "verify", "older", "--include", "notes"],
        backup_configured,
    ),
    case("backup-verify-fails", &["backup", "verify"], verify_fails),
    case("backup-verify-read-only", &["backup", "verify"], verify_read_only)
    .departs("L14, M4, decided 2026-12-15: the Python makes read-only entries writable, files included, to remove them; natively a file is unlinked without changing its permissions, and only an owned directory is made writable where that is needed")
        .note("a restore that leaves read-only files and directories: removed all the same"),
    case(
        "backup-verify-interrupted",
        &["backup", "verify"],
        verify_interrupted,
    )
    .on(On::Both)
    .act(Act::Interrupt)
    .departs(KILLED),
    // --- signals, statuses, odd arguments and the remaining targets ---
    case(
        "services-awkward-arguments",
        &["services", "up", "", "a\"b", "trail\\", "a b\\"],
        services,
    )
    .note("an empty argument, a quote, a trailing backslash: where each argument ends"),
    case("services-terminated", &["services", "up"], services_interrupted)
        .on(On::Linux)
        .act(Act::Terminate)
        .departs(EXEC),
    case("services-hung-up", &["services", "up"], services_interrupted)
        .on(On::Linux)
        .act(Act::HangUp)
        .departs(EXEC),
    case("services-tool-killed", &["services", "up"], services_tool_killed)
        .on(On::Linux)
        .departs(SIGNALLED),
    case("services-status-large", &["services", "up"], services_status_large)
        .on(On::Windows)
        .note("a Windows status beyond 255 (STATUS_CONTROL_C_EXIT)"),
    case(
        "debug-record-awkward-arguments",
        &["debug", "record", "--", "prog", "", "a\"b", "trail\\"],
        debug,
    )
    .on(On::Linux),
    case(
        "debug-record-tool-killed",
        &["debug", "record", "--", "prog"],
        debug_tool_killed,
    )
    .on(On::Linux)
    .departs(SIGNALLED),
    case("debug-replay-trace-store", &["debug", "replay"], debug_trace_store)
        .on(On::Linux)
        .note("a trace store the person set is passed on to replay"),
    case("backup-run-tool-killed", &["backup", "run"], run_tool_killed)
        .on(On::Linux)
        .departs(SIGNALLED),
    case("backup-run-status-large", &["backup", "run"], run_status_large)
        .on(On::Windows)
        .note("a Windows status beyond 255 (STATUS_CONTROL_C_EXIT)"),
    case("backup-verify-terminated", &["backup", "verify"], verify_interrupted)
        .on(On::Linux)
        .act(Act::Terminate)
        .note(LEFT),
    case("backup-verify-hung-up", &["backup", "verify"], verify_interrupted)
        .on(On::Linux)
        .act(Act::HangUp)
        .note(LEFT),
    case("backup-verify-hard-link", &["backup", "verify"], verify_hard_link)
        .on(On::Unix)
        .departs("L14, M4: to remove a read-only restored tree the Python changes the mode of a file outside it, through a hard link (`home/outside`); natively nothing outside the tree it owns is changed"),
    case(
        "backup-restore-through-a-link-above",
        &["backup", "restore", "latest", "--target", "~/via/restored"],
        restore_link_above,
    )
    .on(On::Unix)
    .note("decided 2026-12-15: a link higher up the path is accepted when the resolved destination's identity can be established; the final component must be a plain directory or absent"),
    case(
        "backup-restore-link-to-a-file",
        &["backup", "restore", "latest", "--target", "~/restored"],
        restore_link_to_a_file,
    )
    .on(On::Unix)
    .departs("L13, M4: natively refused as a link (the refusal is the same; its words may differ)"),
    case(
        "backup-restore-extended-form",
        &["backup", "restore", "latest", "--target", "\\\\?\\<ROOT>\\home\\restored"],
        backup_configured,
    )
    .on(On::Windows)
    .departs("decided 2026-12-15: an extended or device namespace form of the target is refused, never translated into another destination"),
];

// --- running a case ---------------------------------------------------------------------

/// However a case leaves: its workloads are told to end (each also ends by itself), and
/// what it closed is opened again so its world can be removed (the world's own files only:
/// no link is followed).
struct Leaving<'a>(&'a World);

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        if self.0.root.join("work").is_dir() {
            self.0.write("work/stop", "");
        }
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
    #[cfg(not(unix))]
    if !meta.is_dir() && meta.permissions().readonly() {
        let mut permissions = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(dir, permissions);
    }
    if meta.is_dir() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            opened_again(&entry.path());
        }
    }
}

/// A world made where a repository encloses it would not be "outside a repository".
fn refuse_a_misleading_place(world: &World) {
    for dir in world.root.ancestors().skip(1) {
        assert!(
            !dir.join(".git").exists(),
            "{} is inside a repository ({}): set TMPDIR to a directory outside one",
            world.root.display(),
            dir.display()
        );
    }
}

/// Whether this process ignores interrupts: a Python started from it would never see one.
#[cfg(not(windows))]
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

fn release(name: &str, world: &World) {
    if !world.root.join("work").is_dir() {
        return;
    }
    world.write("work/stop", "");
    let until = Instant::now() + std::time::Duration::from_secs(20);
    while roles(world).values().any(|alive| *alive) {
        assert!(
            Instant::now() < until,
            "{name}: a workload did not end when released: {:?} (each ends by itself within 30 s)",
            roles(world)
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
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
    // The test's own: its workload and its switches at the root.
    state.retain(|path, _| !path.starts_with("work/") && path.contains('/'));
    state
}

fn calls_of(world: &World) -> BTreeMap<String, Vec<u8>> {
    let mut calls = BTreeMap::new();
    for entry in std::fs::read_dir(world.root.join("fake"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(tool) = name.strip_suffix(".calls") {
            let bytes = std::fs::read(entry.path()).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            calls.insert(tool.to_string(), text.into_bytes());
        }
    }
    calls
}

/// The path of a directory under the world as the Python's `Path.resolve()` writes it.
fn as_the_python_has_it(world: &World, under: &str) -> String {
    let root = world.root.display().to_string();
    if cfg!(windows) {
        format!("{root}\\{}", under.replace('/', "\\"))
    } else {
        format!("{root}/{under}")
    }
}

/// The Python's service key of a directory and its Windows port.
fn key_and_port(path: &str) -> (String, u64) {
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(path.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let key = digest[..12].to_string();
    let port = 20_000 + u64::from_str_radix(&key, 16).unwrap() % 30_000;
    (key, port)
}

/// Where mise's stand-in says the pinned restic is, in the binary's worlds.
fn pinned_restic(world: &World) -> PathBuf {
    world.root.join("bin").join(if cfg!(windows) {
        "restic.exe"
    } else {
        "restic"
    })
}

/// Everything that differs between two correct runs, and nothing else, hidden.
fn hidden(world: &World, python: &Path, names: &[Vec<u8>], bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    // The binary itself, which the guard's call names (outside the world).
    let me = Path::new(worlds::WS);
    let canonical = me.canonicalize().unwrap_or_default().display().to_string();
    let plain = canonical
        .strip_prefix(r"\\?\")
        .unwrap_or(&canonical)
        .to_string();
    let as_given = me.display().to_string();
    for path in [
        as_given.clone(),
        as_given.replace('/', "\\"),
        canonical.clone(),
        plain,
    ] {
        if path.is_empty() {
            continue;
        }
        for spelling in [path.replace('\\', "\\\\"), path] {
            out = replace(&out, spelling.as_bytes(), b"<WS>");
        }
    }
    let mut out = world.rooted(&out);
    for (n, name) in names.iter().enumerate() {
        let prefix: &[u8] = MADE_UP
            .iter()
            .map(|prefix| prefix.as_bytes())
            .find(|prefix| name.starts_with(prefix))
            .unwrap_or(&name[..0]);
        let mut shown = prefix.to_vec();
        shown.extend_from_slice(format!("<made up {}>", n + 1).as_bytes());
        out = replace(&out, name, &shown);
    }
    let python = python.display().to_string();
    for spelling in [python.replace('\\', "\\\\"), python] {
        out = replace(&out, spelling.as_bytes(), b"<PYTHON>");
    }
    for (what, value) in SENTINELS {
        out = replace(
            &out,
            value.as_bytes(),
            format!("<sentinel: {what}>").as_bytes(),
        );
    }
    for under in KEYED {
        let (key, port) = key_and_port(&as_the_python_has_it(world, under));
        out = replace(
            &out,
            key.as_bytes(),
            format!("<the key of ROOT/{under}>").as_bytes(),
        );
        out = replace(
            &out,
            format!("--port\t{port}\t").as_bytes(),
            format!("--port\t<the port of ROOT/{under}>\t").as_bytes(),
        );
    }
    // The names Python's `tempfile` makes up (eight letters, digits or `_`), and the pid
    // in the name of a temporary file a write goes through.
    for prefix in MADE_UP {
        out = made_up(&out, prefix.as_bytes(), 8, |b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
        });
    }
    made_up(&out, b".ws-tmp-", 0, |b| b.is_ascii_digit())
}

/// `in position <digits>` (a `UnicodeEncodeError`'s) written `in position <n>`.
fn position_hidden(bytes: &[u8]) -> Vec<u8> {
    let needle = b"in position ";
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(needle) {
            let digits = bytes[at + needle.len()..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 {
                out.extend_from_slice(b"in position <n>");
                at += needle.len() + digits;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    out
}

/// The prefixes of the temporary directories the commands make.
const MADE_UP: [&str; 2] = ["ws-restore-check-", "ws-rr-check-"];

/// The names made in these bytes, in the order they first appear, each once: a prefix and
/// what Python's `tempfile` makes up (eight letters, digits or `_`), or what the binary's
/// `core::owned` does (its pid, `-` and a number).
fn names_made_up(bytes: &[u8], into: &mut Vec<Vec<u8>>) {
    for prefix in MADE_UP.map(str::as_bytes) {
        let mut at = 0;
        while at + prefix.len() < bytes.len() {
            let rest = &bytes[at + prefix.len()..];
            let length = if bytes[at..].starts_with(prefix) {
                native_name(rest).or_else(|| {
                    (rest.len() >= 8
                        && rest[..8]
                            .iter()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_'))
                    .then_some(8)
                })
            } else {
                None
            };
            match length {
                Some(length) => {
                    let name = bytes[at..at + prefix.len() + length].to_vec();
                    if !into.contains(&name) {
                        into.push(name);
                    }
                    at += prefix.len() + length;
                }
                None => at += 1,
            }
        }
    }
}

/// The length of a name `core::owned` makes after its prefix (digits, `-`, digits), if
/// `rest` begins with one. (A name of Python's never holds `-`.)
fn native_name(rest: &[u8]) -> Option<usize> {
    let pid = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if pid == 0 || rest.get(pid) != Some(&b'-') {
        return None;
    }
    let n = rest[pid + 1..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    (n > 0).then_some(pid + 1 + n)
}

/// `prefix` followed by `length` bytes that pass `fits` (any number of them when `length`
/// is 0), written `prefix<made up>`.
fn made_up(bytes: &[u8], prefix: &[u8], length: usize, fits: impl Fn(u8) -> bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(prefix) {
            let rest = &bytes[at + prefix.len()..];
            let n = rest.iter().take_while(|b| fits(**b)).count();
            if (length == 0 && n > 0) || (length > 0 && n >= length) {
                let n = if length == 0 { n } else { length };
                out.extend_from_slice(prefix);
                out.extend_from_slice(b"<made up>");
                at += prefix.len() + n;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    out
}

fn shown_words(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|arg| format!("{arg:?}")).collect();
    args.join(" ")
}

/// The header of a record: the command, what it shows, and where it departs from or waits
/// on an owner's decision. `repository_in_arguments`: a tool was given `--repo` (L20).
fn header(case: &Case, repository_in_arguments: bool) -> String {
    let mut out = format!("# ws {}\n", shown_words(case.args));
    if !case.note.is_empty() {
        out.push_str(&format!("# {}\n", case.note));
    }
    if !case.departs.is_empty() {
        out.push_str(&format!("# not a native requirement: {}\n", case.departs));
    }
    if repository_in_arguments && !case.departs.contains("L20") {
        out.push_str(
            "# not a native requirement: L20, M4: the repository is in an argument list; natively it goes to restic in its environment\n",
        );
    }
    if !case.open.is_empty() {
        out.push_str(&format!("# for the owner to decide: {}\n", case.open));
    }
    out
}

/// A case's arguments, `<ROOT>` the world's own path.
fn words(args: &[&str], world: &World) -> Vec<String> {
    let root = world.root.display().to_string();
    args.iter()
        .map(|arg| arg.replace("<ROOT>", &root))
        .collect()
}

/// Refuse what the records cannot be compared under: another Python than the two they were
/// checked with (argparse's words change between versions), and on Linux root (a closed
/// directory stops nothing) or a umask other than 022 or 002 (a mode would read otherwise).
fn refuse_an_unsupported_machine(python: &Path) {
    let asked = Command::new(python)
        .args([
            "-I",
            "-c",
            "import sys; print('%d.%d' % sys.version_info[:2])",
        ])
        .output()
        .expect("the Python starts");
    let version = String::from_utf8_lossy(&asked.stdout).trim().to_string();
    // The Windows records were written and compared under 3.13 (CI's) only; the Linux ones
    // under 3.13 (CI's) and 3.14 (the pinned one).
    let supported: &[&str] = if cfg!(windows) {
        &["3.13"]
    } else {
        &["3.13", "3.14"]
    };
    assert!(
        supported.contains(&version.as_str()),
        "these records were checked under Python {} on this system (this is {version}): set \
         WS_TEST_PYTHON to one of them",
        supported.join(" and ")
    );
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
    assert!(
        field("Uid:", 2) != "0",
        "these records cannot be compared as root: a directory closed to writing stops \
         nothing. Run as an ordinary user."
    );
    let mask = field("Umask:", 1);
    assert!(
        mask == "0022" || mask == "0002",
        "these records are compared under a umask of 022 or 002 (this is {mask})"
    );
}

/// `inner` started by `wsconsole` in a console of its own with no window, which sends it
/// Ctrl-C once `work/ready` exists (Windows).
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

/// What became of a stand-in told to wait (`.deaf`, Windows), once `ws` has returned: it
/// had ended by itself at its own limit (so `ws` waited for it), it was still waiting (it
/// ends when released), or it was gone without reaching its end (ended by another). It is
/// then released.
fn deaf_ones(world: &World) -> BTreeMap<String, String> {
    let deaf: Vec<String> = std::fs::read_dir(world.root.join("fake"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".deaf").map(str::to_string)
        })
        .collect();
    let mut found = BTreeMap::new();
    if deaf.is_empty() {
        return found;
    }
    let ended = |name: &str| {
        std::fs::read_to_string(world.root.join("fake").join(format!("{name}.ended"))).ok()
    };
    let before: Vec<Option<String>> = deaf.iter().map(|name| ended(name)).collect();
    world.write("work/stop", "");
    let until = Instant::now() + std::time::Duration::from_secs(5);
    for (name, before) in deaf.iter().zip(before) {
        let state = match before {
            Some(said) => format!("ended by itself ({said}) before ws returned"),
            None => {
                while ended(name).is_none() && Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                if ended(name).is_some() {
                    "still running".to_string()
                } else {
                    "gone".to_string()
                }
            }
        };
        found.insert(name.clone(), state);
    }
    found
}

/// What an implementation did in a case, as a record shows it (the Python's is the
/// record).
fn observe(case: &Case, side: Side) -> String {
    let python = python().expect("a Python");
    let world = World::build(
        &world_name(case, side),
        if side == Side::Rust { "rust" } else { "python" },
        &case.setup,
    );
    assert!(
        world.root.join("only-world-path").exists(),
        "{}: the machine's PATH must be kept out",
        case.name
    );
    let _leaving = Leaving(&world);
    refuse_a_misleading_place(&world);
    let args = words(case.args, &world);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // The binary asks mise where the pinned restic is before it starts it (the owner's
    // decision on #244, item 1): mise's stand-in answers that the restic is the world's.
    if side == Side::Rust {
        world.write(
            "fake/restic-path",
            &format!("{}\n", pinned_restic(&world).display()),
        );
        let rules = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap_or_default();
        world.write(
            "fake/mise.rules",
            &format!("which --tool restic restic\trestic-path\t0\n{rules}"),
        );
    }
    // (Made before the world is looked at: the binary's command line puts the trap for a
    // Python in the world, which is then part of what was there before.)
    #[allow(unused_mut)]
    let mut command = match side {
        Side::Python => world.python_command(python, "zsh", &args),
        Side::Rust => world.command("zsh", &args),
    };
    #[cfg(unix)]
    if case.odd_cwd {
        use std::os::unix::ffi::OsStrExt;
        command.current_dir(world.root.join(std::ffi::OsStr::from_bytes(ODD)));
        world.refuse_unless_isolated(&command);
    }
    let state = state_of(&world);
    let calls = calls_of(&world);
    // (On Windows the console's helper decides when Ctrl-C is sent: no time is taken.)
    #[cfg(windows)]
    let (output, took, seen_left): (
        Output,
        Option<std::time::Duration>,
        Option<BTreeMap<String, bool>>,
    ) = if case.act == Act::Interrupt {
        (in_a_console_of_its_own(&world, command), None, None)
    } else {
        (
            Held::start(command, None, false).finish(case.name),
            None,
            None,
        )
    };
    #[cfg(not(windows))]
    let mut after_grace: Option<BTreeMap<String, bool>> = None;
    #[cfg(windows)]
    let after_grace: Option<BTreeMap<String, bool>> = None;
    #[cfg(not(windows))]
    let (output, took, seen_left) = {
        let mut held = Held::start(command, None, false);
        let sent = match case.act {
            Act::Run => None,
            Act::Interrupt => Some(("SIGINT", true)),
            Act::Terminate => Some(("SIGTERM", false)),
            Act::HangUp => Some(("SIGHUP", false)),
        };
        let mut signalled = None;
        if let Some((name, group)) = sent {
            assert!(
                name != "SIGINT" || !interrupts_are_ignored(),
                "this test process ignores interrupts (a shell's background job?): the Python would never see one"
            );
            wait_for(case.name, &mut held, |_| {
                world.root.join("work/ready").exists()
            });
            signal(python, name, held.child.id(), group);
            signalled = Some(Instant::now());
            // The binary leaves an interrupt to the tool and waits for it: the tool is
            // looked at after a grace far longer than the Python gave it, then released.
            if side == Side::Rust && case.act == Act::Interrupt {
                std::thread::sleep(GRACE);
                after_grace = Some(roles(&world));
                world.write("work/stop", "");
            }
        }
        // A tool `ws` was ended without (a termination or hang-up of `ws` alone) still holds
        // its output: what is left is looked at, then let go, before the output is read.
        let mut seen_left = None;
        let output = if matches!(case.act, Act::Terminate | Act::HangUp) {
            held.finish_after(case.name, || {
                seen_left = Some(roles(&world));
                world.write("work/stop", "");
            })
        } else {
            held.finish(case.name)
        };
        (output, signalled.map(|at| at.elapsed()), seen_left)
    };
    let words = |seen: BTreeMap<String, bool>| -> BTreeMap<String, String> {
        seen.into_iter()
            .map(|(role, alive)| {
                let state = if alive { "still running" } else { "gone" };
                (role, state.to_string())
            })
            .collect()
    };
    let mut left = words(seen_left.unwrap_or_else(|| roles(&world)));
    left.extend(deaf_ones(&world));
    release(case.name, &world);

    let now = calls_of(&world);
    let after = state_of(&world);
    let made: BTreeMap<String, Vec<u8>> = std::fs::read_dir(world.root.join("fake"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let tool = name.strip_suffix(".made")?.to_string();
            Some((tool, std::fs::read(entry.path()).unwrap_or_default()))
        })
        .collect();
    let started_with: BTreeMap<String, Vec<u8>> = std::fs::read_dir(world.root.join("work"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let tool = name.strip_suffix("-args")?.to_string();
            Some((tool, std::fs::read(entry.path()).unwrap_or_default()))
        })
        .collect();
    // The made-up names, numbered in the order the transcript shows them.
    let mut names = Vec::new();
    names_made_up(&output.stdout, &mut names);
    names_made_up(&output.stderr, &mut names);
    for bytes in now
        .values()
        .chain(made.values())
        .chain(started_with.values())
    {
        names_made_up(bytes, &mut names);
    }
    for (path, (content, _)) in &after {
        names_made_up(path.as_bytes(), &mut names);
        if let Content::File(bytes) = content {
            names_made_up(bytes, &mut names);
        }
    }
    let hide = |bytes: &[u8]| hidden(&world, python, &names, bytes);
    let new_calls: BTreeMap<&String, &[u8]> = now
        .iter()
        .filter_map(|(name, all)| {
            let before = calls.get(name).map_or(0, Vec::len);
            (all.len() > before).then(|| (name, &all[before..]))
        })
        .collect();
    let repository_in_arguments = new_calls
        .values()
        .chain(
            started_with
                .values()
                .map(|bytes| &bytes[..])
                .collect::<Vec<_>>()
                .iter(),
        )
        .any(|bytes| {
            let text = String::from_utf8_lossy(bytes);
            text.contains("\t--repo\t") || text.lines().any(|line| line == "--repo")
        });
    let mut out = header(case, repository_in_arguments);
    out.push_str(&match output.status.code() {
        Some(code) => format!("exit: {code}\n"),
        None => format!("ended by a signal: {}\n", signal_of(&output.status)),
    });
    let mut part = |title: &str, body: String| out.push_str(&format!("--- {title}\n{body}"));
    if !output.stdout.is_empty() {
        part("stdout", exact(&hide(&output.stdout)));
    }
    if !output.stderr.is_empty() {
        // (Where an encoder stopped in a path that is not UTF-8 depends on how long the
        // world's path is: that count alone is hidden, and only here.)
        part(
            "stderr",
            exact(&position_hidden(&hide(&settle_interpreter(&output.stderr)))),
        );
    }
    for (name, bytes) in &new_calls {
        part(&format!("started: {name}"), exact(&hide(bytes)));
    }
    for (tool, bytes) in &made {
        part(
            &format!("made by the stand-in for {tool} while it ran"),
            exact(&hide(bytes)),
        );
    }
    for (tool, bytes) in &started_with {
        part(
            &format!("the stand-in for {tool} was started with (one argument a line)"),
            exact(&hide(bytes)),
        );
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
            Content::File(bytes) => exact(&hide(bytes)),
        };
        let path = String::from_utf8_lossy(&hide(path.as_bytes())).into_owned();
        part(
            &format!("{title}: {path}{}", mode_words(*mode, directory)),
            body,
        );
    }
    for path in state.keys().filter(|path| !after.contains_key(*path)) {
        let path = String::from_utf8_lossy(&hide(path.as_bytes())).into_owned();
        part(&format!("removed: {path}"), String::new());
    }
    // Where each fake credential went: in an argument list a tool was started with, or in
    // what ws itself printed.
    let set: Vec<&(&str, &str)> = SENTINELS
        .iter()
        .filter(|(_, value)| {
            std::fs::read_to_string(world.root.join("env")).is_ok_and(|env| env.contains(value))
                || std::fs::read_to_string(world.root.join("cfg/backup.toml"))
                    .is_ok_and(|config| config.contains(value))
        })
        .collect();
    if !set.is_empty() {
        let in_calls = |value: &str| {
            now.values()
                .any(|bytes| String::from_utf8_lossy(bytes).contains(value))
        };
        let printed = |value: &str| {
            String::from_utf8_lossy(&output.stdout).contains(value)
                || String::from_utf8_lossy(&output.stderr).contains(value)
        };
        let lines: Vec<String> = set
            .iter()
            .map(|(what, value)| {
                format!(
                    "{what}: in an argument list: {}; in what ws printed: {}\n",
                    if in_calls(value) { "yes" } else { "no" },
                    if printed(value) { "yes" } else { "no" }
                )
            })
            .collect();
        part("the fake credentials", lines.concat());
    }
    if let Some(seen) = after_grace {
        // The binary's interrupt cases (Linux): what became of the tool, which ignores the
        // interrupt, a second after it; then it was released, and ws returned after it.
        let lines: Vec<String> = words(seen)
            .iter()
            .map(|(role, state)| format!("{role}: {state}\n"))
            .collect();
        part(
            "the tool's process a second after the interrupt (then released)",
            lines.concat(),
        );
        let lines: Vec<String> = left
            .iter()
            .map(|(role, state)| format!("{role}: {state}\n"))
            .collect();
        part("the tool's process when ws returned", lines.concat());
    } else if case.act != Act::Run {
        // Not a measurement: whether ws waited for the tool, which would have gone on until
        // the test released it.
        let ended_by_itself = left
            .values()
            .any(|state| state.starts_with("ended by itself"));
        let waited = match took {
            Some(took) if took.as_millis() >= 10_000 => format!("after {} ms\n", took.as_millis()),
            _ if ended_by_itself => {
                "once the tool had ended by itself (it ignored the interrupt): it was waited for\n"
                    .to_string()
            }
            _ => "before the tool would have ended (it waits to be released): it was not waited for\n"
                .to_string(),
        };
        let what = match case.act {
            Act::Terminate => "ws returned, after its termination",
            Act::HangUp => "ws returned, after its hang-up",
            _ => "ws returned, after the interrupt",
        };
        part(what, waited);
        let lines: Vec<String> = left
            .iter()
            .map(|(role, state)| format!("{role}: {state}\n"))
            .collect();
        part("the tool's process when ws returned", lines.concat());
    }
    out
}

/// A world's name for a case: the case's own, as the records were made (a stand-in's
/// rules match text in its arguments, and the world's path is among them: in
/// `debug-check-replay-fails` the rule `replay` matched the world's name, so the record step
/// failed there, and the binary is held to that record in the same world). The binary's
/// services cases are the exception: short (`t` and the case's place in `CASES`), so that
/// a socket's path under it fits a Unix socket's 107 bytes (their records hold nothing of
/// the world's name: its path is hidden, and their stand-ins have no rules).
fn world_name(case: &Case, side: Side) -> String {
    if side == Side::Rust && case.name.starts_with("services") {
        let at = CASES
            .iter()
            .position(|each| each.name == case.name)
            .expect("a case of CASES");
        format!("t{at}")
    } else {
        case.name.to_string()
    }
}

/// Refuse to hold the binary to the services records where a world's socket path could not
/// fit (the binary refuses such a path before starting anything: L16, O.6).
#[cfg(unix)]
fn refuse_a_long_temporary_directory() {
    let base = std::env::temp_dir();
    let base = base.canonicalize().unwrap_or(base);
    // The longest a world's socket can be: its name with the longest pid and clock a
    // world's name holds, the longest case number, and the key.
    let socket = base.join(format!(
        "ws-worlds-{}-999999999-t{}-rust/state/services/0123456789ab.sock",
        u32::MAX,
        CASES.len()
    ));
    let length = socket.as_os_str().len();
    assert!(
        length <= 107,
        "a world's control socket here could be {length} bytes, and a Unix socket's path holds \
         107: the binary would refuse every services case. Set TMPDIR to a shorter directory \
         (at most {} bytes)",
        base.as_os_str().len() + 107 - length
    );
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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/tools_reference")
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

// --- the tests ------------------------------------------------------------------------------

/// Every case, the Python run again and compared with its record (written instead under
/// `WS_BLESS_TOOLS_REFERENCE=1`).
#[test]
fn the_python_does_as_its_records_say() {
    if python().is_none() {
        return;
    }
    refuse_an_unsupported_machine(python().unwrap());
    let mut wrong = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        let seen = observe(case, Side::Python);
        let file = record_of(case);
        if blessing() {
            std::fs::create_dir_all(directory()).unwrap();
            std::fs::write(&file, &seen).unwrap();
            continue;
        }
        let kept = std::fs::read_to_string(&file)
            .map(|text| text.replace("\r\n", "\n"))
            .unwrap_or_else(|_| format!("(no record at {})", file.display()));
        if kept != seen {
            wrong.push(format!(
                "{}:\n--- the record\n{kept}--- now\n{seen}",
                case.name
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The records, frozen: what the Python wrote, held to a digest, so that none is changed,
/// added or removed by accident (the parser record and the transcripts of both systems).
/// A record holds no carriage return; a Windows checkout may put one before each line
/// feed, and only that is undone, and only there.
#[test]
fn the_records_are_the_ones_the_python_wrote() {
    use sha2::{Digest, Sha256};
    if blessing() {
        return;
    }
    let hex = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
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
            all.extend_from_slice(hex(&bytes).as_bytes());
            all.push(b'\n');
        }
        (files.len(), hex(&all))
    };
    let transcripts = std::fs::read_dir(directory())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "snap"))
        .collect();
    assert_eq!(
        manifest(transcripts),
        (
            196,
            "3cb8cc2222b75ffaed27261696c5bce5e60da6ca44da7b2335a0ffa32d7eb59b".to_string()
        ),
        "a transcript of the Python's services, debug or backup was added, removed or changed"
    );
    let parser =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/tools_args.json");
    assert_eq!(
        manifest(vec![parser]),
        (
            1,
            "1c8278f26365be2a053622040e5aede0d3e2b1c91812ab701fedf380bc4c8e75".to_string()
        ),
        "the parser record was changed"
    );
}

/// A record names a case, a case that runs here has its record, and every name is once.
#[test]
fn every_record_has_its_case() {
    let mut names = std::collections::BTreeSet::new();
    for case in CASES {
        assert!(names.insert(case.name), "{} twice", case.name);
    }
    let Ok(entries) = std::fs::read_dir(directory()) else {
        assert!(blessing(), "no records");
        return;
    };
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let name = file
            .strip_suffix(".windows.snap")
            .or_else(|| file.strip_suffix(".snap"))
            .unwrap_or(&file);
        let case = CASES.iter().find(|case| case.name == name);
        assert!(case.is_some(), "{file}: no case of that name");
        let windows = file.ends_with(".windows.snap");
        let case = case.unwrap();
        assert!(
            match case.on {
                On::Both => true,
                On::Unix | On::Linux => !windows,
                On::Windows => windows,
            },
            "{file}: a record for a system the case is not run on"
        );
    }
    if !blessing() {
        for case in CASES.iter().filter(|case| here(case)) {
            assert!(record_of(case).exists(), "{}: no record", case.name);
        }
    }
}

/// The parser record: what the Python's own parsers of `backup` and `debug` answer for
/// 11,080 command lines (`support/tools_args.py`), compared with the Python at hand. What a
/// line parses to and its exit status are compared under any Python; the words argparse
/// prints (usage, help, errors) change between Python versions and are compared only under
/// the Python that wrote the record (3.14, the pinned one; CI's is another). Written instead
/// under `WS_BLESS_TOOLS_REFERENCE=1`, by that Python only.
#[test]
fn the_parser_record_is_what_the_python_says() {
    const PINNED: &str = "3.14";
    let Some(python) = python() else {
        return;
    };
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let made = Command::new(python)
        .args(["-I", "-B"])
        .arg(tests.join("support/tools_args.py"))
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
    let file = tests.join("fixtures/phase2/tools_args.json");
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
        serde_json::from_str(include_str!("fixtures/phase2/tools_args.json")).unwrap();
    assert_eq!(record["python"], "3.14");
    assert_eq!(record["columns"], 80);
    let outcomes = record["outcomes"].as_array().unwrap();
    let cases = record["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 11_080);
    let mut commands = BTreeMap::new();
    for case in cases {
        let at = case[2].as_u64().unwrap() as usize;
        assert!(at < outcomes.len());
        *commands
            .entry(case[0].as_str().unwrap().to_string())
            .or_insert(0) += 1;
    }
    assert_eq!(
        commands,
        BTreeMap::from([("backup".to_string(), 6589), ("debug".to_string(), 4491)])
    );
    for outcome in outcomes {
        assert!(
            outcome.get("parsed").is_some() || outcome.get("exit").is_some(),
            "{outcome}"
        );
    }
}

/// The guard: `backup`, `services` and `debug` are not started from a world that could
/// reach the machine's programs, with an editor outside the world (named by `VISUAL` or
/// `EDITOR`), or with a tool setting the machine has.
#[test]
fn a_tool_command_is_not_started_from_a_world_that_is_not_closed_off() {
    let Some(python) = python() else {
        return;
    };
    let refused = |world: &World, args: &[&str]| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = world.python_command(python, "zsh", args);
        }))
        .is_err()
    };
    // The machine's PATH kept: refused, for each of the three, wherever its word is.
    let open = World::build("guard", "open", &|_: &World| {});
    for args in [
        &["backup", "run"][..],
        &["services"],
        &["debug", "check"],
        &["--", "backup"],
        &["services", "complete"],
        &["services", "up", "complete"],
        &["debug", "record", "complete"],
    ] {
        assert!(refused(&open, args), "{args:?} was not refused");
    }
    // `ws complete backup` completes a word: not one of them.
    assert!(!refused(&open, &["complete", "backup"]));
    // The binary's command lines are held to the same guard (stage 2.6a: it runs them).
    let binary_refused = |world: &World, args: &[&str]| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = world.command("zsh", args);
        }))
        .is_err()
    };
    for args in [&["backup", "run"][..], &["services"], &["debug", "check"]] {
        assert!(binary_refused(&open, args), "{args:?} was not refused");
    }
    // Closed: allowed.
    let closed = World::build("guard", "closed", &base);
    assert!(!refused(&closed, &["backup", "run"]));
    assert!(!binary_refused(&closed, &["backup", "run"]));
    // An editor named by a path outside the world, by either variable: refused.
    for variable in ["EDITOR", "VISUAL"] {
        let outside = World::build("guard", variable, &|world: &World| {
            base(world);
            env(world, &[&format!("{variable}=/usr/bin/vi")]);
        });
        assert!(
            refused(&outside, &["backup", "config"]),
            "{variable} outside the world was not refused"
        );
    }
    // Windows: an editor the system's own search would find (in its directory) is refused.
    #[cfg(windows)]
    {
        let system = World::build("guard", "notepad", &|world: &World| {
            base(world);
            env(world, &["EDITOR=notepad"]);
        });
        assert!(refused(&system, &["backup", "config"]));
    }
    // A tool setting the machine has: refused unless the command sets or removes it (every
    // world removes them; a fixture may set one).
    let mut set = BTreeMap::new();
    set.insert("RESTIC_PASSWORD".to_string(), Some("x".into()));
    set.insert("PC_PORT_NUM".to_string(), None);
    let machine = [
        "RESTIC_PASSWORD".to_string(),
        "PC_PORT_NUM".to_string(),
        "RESTIC_REPOSITORY".to_string(),
        "_RR_TRACE_DIR".to_string(),
        "PUEUE_CONFIG".to_string(),
        "HOME".to_string(),
    ];
    let inherited = World::tool_settings_inherited(&set, &machine);
    assert_eq!(
        inherited,
        [
            "RESTIC_REPOSITORY is inherited from the machine",
            "_RR_TRACE_DIR is inherited from the machine",
            "PUEUE_CONFIG is inherited from the machine",
        ]
    );
    // Names are compared as the system compares them.
    let other_case = World::tool_settings_inherited(&set, &["restic_repository".to_string()]);
    assert_eq!(
        other_case.len(),
        usize::from(cfg!(windows)),
        "{other_case:?}"
    );
    // And every world removes them: a command a world makes sets or removes no tool
    // setting of the machine's that it would then inherit.
    let mut command = closed.python_command(python, "zsh", &["backup", "run"]);
    for prefix in worlds::INHERITED_TOOL_SETTINGS {
        command.env(format!("{prefix}WS_TEST_PROBE"), "x");
    }
    closed.refuse_unless_isolated(&command);
}

/// The stand-in records an argument whole however it is made, a credential's presence and
/// never its value, and makes the read-only tree a restore can leave.
#[test]
fn the_stand_in_records_what_it_must_and_nothing_more() {
    let world = World::build("stand-in", "records", &base);
    let tool = world.stand_in("probe");
    world.write("fake/probe.tree", "a\tdir\t555\na/b\tfile\t444\n");
    let target = world.root.join("tmp").join("target");
    let ran = Command::new(&tool)
        .args(["tab\there", "line\nbreak", "back\\slash", "--target"])
        .arg(&target)
        .env("WSFAKE_DIR", world.root.join("fake"))
        .env("WSFAKE_ESCAPE", "1")
        .env(
            "WSFAKE_RECORD_PRESENCE",
            "SECRET_SET,SECRET_EMPTY,SECRET_UNSET",
        )
        .env("SECRET_SET", "do-not-record-me")
        .env("SECRET_EMPTY", "")
        .env_remove("SECRET_UNSET")
        .env_remove("WSFAKE_RECORD_ENV")
        .env_remove("WSFAKE_RECORD_CWD")
        .status()
        .unwrap();
    assert!(ran.success());
    let calls = std::fs::read_to_string(world.root.join("fake/probe.calls")).unwrap();
    assert!(
        calls.starts_with("tab\\there\tline\\nbreak\tback\\\\slash\t--target\t"),
        "{calls:?}"
    );
    assert!(
        calls.ends_with("\tSECRET_SET=<set>\tSECRET_EMPTY=<empty>\tSECRET_UNSET=<unset>\n"),
        "{calls:?}"
    );
    assert!(!calls.contains("do-not-record-me"), "{calls:?}");
    assert!(target.join("a/b").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (mode(&target.join("a")), mode(&target.join("a/b"))),
            (0o555, 0o444)
        );
    }
    #[cfg(windows)]
    assert!(
        std::fs::metadata(target.join("a/b"))
            .unwrap()
            .permissions()
            .readonly()
    );
    // A hard link to a file of the world; and nothing made outside the world.
    world.write("home/outside", "outside\n");
    world.write("fake/probe.tree", "c\thardlink\thome/outside\n");
    let linked = world.root.join("tmp").join("linked");
    let ran = Command::new(&tool)
        .arg("--target")
        .arg(&linked)
        .env("WSFAKE_DIR", world.root.join("fake"))
        .status()
        .unwrap();
    assert!(ran.success());
    assert_eq!(
        std::fs::read_to_string(linked.join("c")).unwrap(),
        "outside\n"
    );
    let elsewhere = std::env::temp_dir().join(format!("ws-never-made-{}", std::process::id()));
    let ran = Command::new(&tool)
        .arg("--target")
        .arg(&elsewhere)
        .env("WSFAKE_DIR", world.root.join("fake"))
        .status()
        .unwrap();
    assert!(ran.success());
    assert!(!elsewhere.exists(), "made outside its world");
    let made = std::fs::read_to_string(world.root.join("fake/probe.made")).unwrap();
    assert!(
        made.contains("(outside this world: nothing made)"),
        "{made}"
    );
    // Through a link that leads out of the world: nothing made either.
    #[cfg(unix)]
    {
        let away = std::env::temp_dir().join(format!("ws-never-made-{}-away", std::process::id()));
        std::os::unix::fs::symlink(&away, world.root.join("tmp").join("away")).unwrap();
        let ran = Command::new(&tool)
            .arg("--target")
            .arg(world.root.join("tmp").join("away").join("x"))
            .env("WSFAKE_DIR", world.root.join("fake"))
            .status()
            .unwrap();
        assert!(ran.success());
        assert!(!away.exists(), "made through a link out of its world");
    }
    opened_again(&world.root);
}

// --- the binary, held to the records (stage 2.6a) ---------------------------------------

/// A record as the binary is held to it where the owner decided L20 (the repository goes
/// to restic in its environment, never in its argument list): `--repo <repository>` taken
/// out of each argument list, `RESTIC_REPOSITORY` then present for restic, the fake user
/// information in no argument list, and the header's note of that decision gone.
fn repository_in_the_environment(record: &str) -> String {
    const L20: &str = "# not a native requirement: L20, M4: the repository is in an argument list; natively it goes to restic in its environment\n";
    let mut out = String::new();
    let mut listed_one_a_line = false;
    let mut its_value = false;
    for line in record.split_inclusive('\n') {
        if line == L20 {
            continue;
        }
        if line.starts_with("--- ") {
            listed_one_a_line = line.starts_with("--- the stand-in for mise was started with");
        } else if listed_one_a_line {
            if its_value {
                its_value = false;
                continue;
            }
            if line == "--repo\n" {
                its_value = true;
                continue;
            }
        }
        let mut line = line.to_string();
        if let Some(at) = line.find("\t--repo\t") {
            let end = line[at + 8..]
                .find('\t')
                .map_or(line.len(), |end| at + 8 + end);
            line.replace_range(at..end, "");
            line = line.replace("RESTIC_REPOSITORY=<unset>", "RESTIC_REPOSITORY=<set>");
        }
        out.push_str(&line.replace(
            "a repository's user information: in an argument list: yes",
            "a repository's user information: in an argument list: no",
        ));
    }
    out
}

/// A record as the binary calls mise for restic (the owner's decision on #244, item 1):
/// `mise -C <home> exec restic -- <the binary> _restic <the pinned restic> <arguments>`,
/// where the Python called `… -- restic <arguments>`.
fn as_the_binary_calls_restic(record: &str) -> String {
    let restic = spelled(if cfg!(windows) {
        "<ROOT>/bin/restic.exe"
    } else {
        "<ROOT>/bin/restic"
    });
    record
        .replace(
            "\texec\trestic\t--\trestic\t",
            &format!("\texec\trestic\t--\t<WS>\t_restic\t{restic}\t"),
        )
        .replace(
            "\nexec\nrestic\n--\nrestic\n",
            &format!("\nexec\nrestic\n--\n<WS>\n_restic\n{restic}\n"),
        )
}

/// The binary's transcript without its question to mise of where the pinned restic is
/// (held on its own: `the_pinned_restic_is_asked_of_mise_first`).
fn without_asking_for_restic(transcript: &str) -> String {
    let lines: Vec<&str> = transcript
        .split_inclusive('\n')
        .filter(|line| {
            !(line.starts_with("-C\t") && line.contains("\twhich\t--tool\trestic\trestic\t"))
        })
        .collect();
    // A call section left empty (mise was asked nothing else) goes with it.
    lines
        .iter()
        .enumerate()
        .filter(|(at, line)| {
            !(line.starts_with("--- started: ")
                && lines
                    .get(at + 1)
                    .is_none_or(|next| next.starts_with("--- ")))
        })
        .map(|(_, line)| *line)
        .collect()
}

/// What the binary is held to in a case.
enum Expect {
    /// The record (after `repository_in_the_environment`), exactly.
    Record,
    /// A decision of the owner's the record is marked against (or a native addition it
    /// made, such as the restore's destination said), checked on its own: the binary's
    /// transcript, and the record as above.
    Decided(fn(&str, &str) -> Result<(), String>),
}

fn has(ours: &str, text: &str) -> Result<(), String> {
    if ours.contains(text) {
        Ok(())
    } else {
        Err(format!("the binary's transcript lacks {text:?}"))
    }
}

fn lacks(ours: &str, text: &str) -> Result<(), String> {
    if ours.contains(text) {
        Err(format!("the binary's transcript holds {text:?}"))
    } else {
        Ok(())
    }
}

fn exit(ours: &str, code: i32) -> Result<(), String> {
    has(ours, &format!("\nexit: {code}\n"))
}

/// A section of a transcript (`--- <title>` to the next), when there is one.
fn section<'a>(transcript: &'a str, title: &str) -> Option<&'a str> {
    let start = transcript.find(&format!("--- {title}"))?;
    let body = &transcript[start..];
    let body = &body[body.find('\n').map_or(body.len(), |n| n + 1)..];
    Some(&body[..body.find("\n--- ").map_or(body.len(), |n| n + 1)])
}

/// The same section in both, and present.
fn same_section(ours: &str, record: &str, title: &str) -> Result<(), String> {
    match (section(ours, title), section(record, title)) {
        (Some(a), Some(b)) if a == b => Ok(()),
        (a, b) => Err(format!(
            "--- {title}:\n  the binary's: {a:?}\n  the record's: {b:?}"
        )),
    }
}

/// A path under the world as a transcript spells it here: `/` on Unix; on Windows `\`,
/// which `exact` writes escaped (`\\`).
fn spelled(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\\\")
    } else {
        path.to_string()
    }
}

/// The heading of a directory `ws` made private (Windows shows no mode).
fn made_private(path: &str) -> String {
    if cfg!(windows) {
        format!("--- written: {path}\n")
    } else {
        format!("--- written: {path} (mode 700)\n")
    }
}

/// A line of a stream, as `exact` wrote it: on Windows a line may end in `\r`.
fn a_line(transcript: &str, stream: &str, begins: &str) -> Result<(), String> {
    let lines = section(transcript, stream).ok_or(format!("nothing on {stream}"))?;
    if lines.lines().any(|line| line.starts_with(begins)) {
        Ok(())
    } else {
        Err(format!(
            "{stream} has no line beginning {begins:?}: {lines:?}"
        ))
    }
}

/// Refused by `ws` itself with status 2, saying `what`, before anything was started.
fn refused_with(ours: &str, what: &str) -> Result<(), String> {
    exit(ours, 2)?;
    a_line(ours, "stderr", &format!("ws: {what}"))?;
    lacks(ours, "--- started:")?;
    lacks(ours, "--- the stand-in for")
}

/// The record's call of the tool and its status, with the destination said before it.
fn restored_into(ours: &str, record: &str, destination: &str) -> Result<(), String> {
    a_line(
        ours,
        "stdout",
        &format!("Restoring into {}", spelled(destination)),
    )?;
    same_section(ours, record, "started: mise")?;
    let status = |transcript: &str| {
        transcript
            .lines()
            .find(|l| l.starts_with("exit: "))
            .map(str::to_string)
    };
    if status(ours) != status(record) {
        return Err(format!(
            "status {:?}, the record's {:?}",
            status(ours),
            status(record)
        ));
    }
    if section(record, "made by the stand-in").is_some() {
        same_section(ours, record, "made by the stand-in for mise while it ran")?;
    }
    Ok(())
}

/// What the binary's interrupt cases show (L18, O.5). Linux: the tool, which ignores the
/// interrupt, is still running a second after it (the Python's had been killed after a
/// quarter of one); it is then released and ends with 0, which `ws` reports as the tool's
/// own status where it became the tool (exec), and as 130 where it waited for it. Windows:
/// `ws` waits for the tool (it ends by itself at its limit, with 0) and, having seen the
/// interrupt, reports 130.
fn interrupted(ours: &str, tool: &str, waited: bool) -> Result<(), String> {
    if cfg!(windows) {
        exit(ours, 130)?;
        return has(ours, &format!("{tool}: ended by itself"));
    }
    has(
        ours,
        &format!(
            "--- the tool's process a second after the interrupt (then released)\n{tool}: still running\n"
        ),
    )?;
    exit(ours, if waited { 130 } else { 0 })
}

/// The tool's call as the record has it: one argument a line on Linux (the test's own
/// workload), the stand-in's own line on Windows.
fn same_call(ours: &str, record: &str, tool: &str) -> Result<(), String> {
    if cfg!(windows) {
        same_section(ours, record, &format!("started: {tool}"))
    } else {
        same_section(
            ours,
            record,
            &format!("the stand-in for {tool} was started with"),
        )
    }
}

/// A tool killed by a signal where `ws` became it (exec): the shell sees what any killed
/// program gives, 128 plus the signal (137).
fn killed(ours: &str) -> Result<(), String> {
    has(ours, "\nended by a signal: 9\n")
}

const PASSED: &str = "Restore check passed; temporary restored files removed.";

fn rust_expectation(case: &Case) -> Expect {
    Expect::Decided(match case.name {
        // --- services (L16, L18, L19, O.5, O.6) ---
        "services-no-mise" | "backup-run-no-mise" => |ours, _| {
            exit(ours, 127)?;
            a_line(ours, "stderr", "ws: could not start mise: ")
        },
        "services-port-text"
        | "services-port-empty"
        | "services-port-space"
        | "services-port-sign"
        | "services-port-too-big" => |ours, _| {
            refused_with(
                ours,
                "PC_PORT_NUM must be a port from 1 to 65535 in decimal digits (it is ",
            )?;
            lacks(ours, "--- written: state/services/")
        },
        "services-long-socket" => |ours, _| {
            refused_with(
                ours,
                "the services' control socket would be <ROOT>/state/dddd",
            )?;
            has(
                ours,
                " bytes), and a Unix socket's path holds at most 107: process-compose was not started\n",
            )?;
            lacks(ours, "--- written: state/")
        },
        "services-path-not-utf8" => |ours, _| {
            refused_with(ours, "the project's directory is not UTF-8 text (")?;
            lacks(ours, "--- written: state/")
        },
        "services-interrupted" => |ours, record| {
            interrupted(ours, "mise", false)?;
            same_call(ours, record, "mise")
        },
        // exec: the signal to that pid is the tool's own (it ends of it, ws being it).
        "services-terminated" => |ours, record| {
            has(ours, "\nended by a signal: 15\n")?;
            has(
                ours,
                "--- the tool's process when ws returned\nmise: gone\n",
            )?;
            same_call(ours, record, "mise")
        },
        "services-hung-up" => |ours, record| {
            has(ours, "\nended by a signal: 1\n")?;
            has(
                ours,
                "--- the tool's process when ws returned\nmise: gone\n",
            )?;
            same_call(ours, record, "mise")
        },
        "services-tool-killed" | "debug-record-tool-killed" | "backup-run-tool-killed" => {
            |ours, _| killed(ours)
        }
        // --- debug ---
        "debug-record-interrupted" => |ours, record| {
            interrupted(ours, "rr", false)?;
            same_call(ours, record, "rr")
        },
        // A cancellation seen while recording: the replay is never started, the record's
        // 0 notwithstanding, and the trace store is removed once rr has ended.
        "debug-check-interrupted" => |ours, record| {
            interrupted(ours, "rr", true)?;
            same_call(ours, record, "rr")?;
            has(
                ours,
                "--- the stand-in for rr was started with (one argument a line)\nrecord\n-o\n",
            )?;
            lacks(ours, "\nreplay")?;
            lacks(ours, "--- written: tmp/")
        },
        // --- backup: configuration (L11, L19, L20, L21, O.1, O.4) ---
        "backup-config-no-editor" => |ours, record| {
            exit(ours, 127)?;
            a_line(
                ours,
                "stdout",
                &format!("$ vi {}", spelled("<ROOT>/cfg/backup.toml")),
            )?;
            a_line(ours, "stderr", "ws: could not start vi: ")?;
            same_section(ours, record, "written: cfg/backup.toml")
        },
        "backup-config-closed" => |ours, _| {
            refused_with(
                ours,
                "could not write <ROOT>/cfg/backup.toml: Permission denied",
            )
        },
        "backup-config-a-directory" => |ours, _| {
            refused_with(
                ours,
                &format!("could not read {}: ", spelled("<ROOT>/cfg/backup.toml")),
            )
        },
        "backup-repository-from-environment" => |ours, record| {
            // The record, with the repository in restic's environment and not its arguments.
            if ours != record {
                return Err("not the record (with L20)".into());
            }
            lacks(ours, "--repo")?;
            has(ours, "\tRESTIC_REPOSITORY=<set>\t")
        },
        "backup-repository-from-both" => |ours, _| {
            refused_with(
                ours,
                &format!(
                    "a repository is named in more than one place (repository in {} and RESTIC_REPOSITORY): name it in one only",
                    spelled("<ROOT>/cfg/backup.toml")
                ),
            )?;
            lacks(ours, "<ROOT>/repository")
        },
        "backup-repository-file-and-config" => |ours, _| {
            refused_with(
                ours,
                &format!(
                    "a repository is named in more than one place (repository in {} and RESTIC_REPOSITORY_FILE): name it in one only",
                    spelled("<ROOT>/cfg/backup.toml")
                ),
            )?;
            lacks(ours, "<ROOT>/repository")
        },
        "backup-repository-both-environment" => |ours, _| {
            refused_with(
                ours,
                "a repository is named in more than one place (RESTIC_REPOSITORY and RESTIC_REPOSITORY_FILE): name it in one only",
            )?;
            lacks(ours, "<ROOT>/repository")
        },
        "backup-config-malformed" => |ours, _| {
            refused_with(
                ours,
                &format!(
                    "{} is not valid TOML at line 1, column 14 (string values must be quoted)",
                    spelled("<ROOT>/cfg/backup.toml")
                ),
            )
        },
        // TOML 1.1: `\e` is an escape, and the command goes on (documented in the README).
        "backup-config-toml-1-1" => |ours, _| {
            // On Windows the world's path, written into the TOML string, begins `C:\Users`:
            // `\U` begins an escape of eight hex digits in both versions, and `sers` is none,
            // so both refuse there (the record's own artifact); `\e` itself is held by a unit
            // test of `backup`.
            if cfg!(windows) {
                return refused_with(
                    ours,
                    &format!(
                        "{} is not valid TOML at line 1, column ",
                        spelled("<ROOT>/cfg/backup.toml")
                    ),
                );
            }
            exit(ours, 0)?;
            has(
                ours,
                &format!(
                    "--- started: mise\n-C\t{}\texec\trestic\t--\t<WS>\t_restic\t{}\tsnapshots\t",
                    spelled("<ROOT>/home"),
                    spelled("<ROOT>/bin/restic")
                ),
            )?;
            has(ours, "\tRESTIC_REPOSITORY=<set>\t")
        },
        // --- backup: run (L12, L18) ---
        "backup-run-relative-path" => |ours, _| {
            refused_with(
                ours,
                "backup.toml: paths must be absolute or begin with ~ (relative: notes)",
            )
        },
        "backup-run-interrupted" => |ours, record| {
            interrupted(ours, "mise", false)?;
            same_call(ours, record, "mise")
        },
        // --- backup: restore (L13, O.2): the destination said before restic starts ---
        "backup-restore-absent" | "backup-restore-includes" => |ours, record| {
            restored_into(ours, record, "<ROOT>/home/restored")?;
            has(ours, &made_private("home/restored/"))
        },
        "backup-restore-empty" | "backup-restore-trailing-separator" => {
            |ours, record| restored_into(ours, record, "<ROOT>/home/restored")
        }
        "backup-restore-status" => |ours, record| {
            // restic's status; what it restored before failing stays, as it was.
            restored_into(ours, record, "<ROOT>/home/restored")?;
            same_section(ours, record, "written: home/restored/notes/a")?;
            lacks(ours, "removed: home/restored")
        },
        "backup-restore-relative" => |ours, record| {
            restored_into(ours, record, "<ROOT>/home/projects/alpha/restored")?;
            has(ours, &made_private("home/projects/alpha/restored/"))
        },
        "backup-restore-through-a-link-above" => |ours, record| {
            restored_into(ours, record, "<ROOT>/home/elsewhere/restored")?;
            has(ours, &made_private("home/elsewhere/restored/"))
        },
        "backup-restore-link-to-empty"
        | "backup-restore-link-to-full"
        | "backup-restore-dangling"
        | "backup-restore-link-to-a-file"
        | "backup-restore-junction" => |ours, _| {
            refused_with(
                ours,
                &format!(
                    "restore target {} is a link (a symbolic link, junction or other reparse point): give the directory itself",
                    spelled("<ROOT>/home/restored")
                ),
            )?;
            lacks(ours, "--- written:")
        },
        "backup-restore-missing-parent" => |ours, _| {
            refused_with(
                ours,
                &format!(
                    "restore target {}: its parent {} is not a directory that exists (ws makes only the target itself)",
                    spelled("<ROOT>/home/not/yet/restored"),
                    spelled("<ROOT>/home/not/yet")
                ),
            )?;
            lacks(ours, "--- written:")
        },
        "backup-restore-extended-form" => |ours, _| {
            refused_with(
                ours,
                "restore target \\\\\\\\?\\\\<ROOT>\\\\home\\\\restored: an extended or device path",
            )?;
            lacks(ours, "--- written:")
        },
        // --- backup: verify (L14, L18, O.3, O.5) ---
        "backup-verify-read-only" => |ours, record| {
            // A restored tree of read-only files and directories: removed all the same (a
            // file unlinked, its mode untouched; only the tree's directories opened up).
            if ours != record {
                return Err("not the record".into());
            }
            exit(ours, 0)?;
            has(ours, PASSED)?;
            lacks(ours, "ws: kept")
        },
        "backup-verify-hard-link" => |ours, record| {
            // Nothing outside the tree is changed: the Python made `home/outside` 0700.
            exit(ours, 0)?;
            has(ours, PASSED)?;
            has(record, "--- changed: home/outside")?;
            lacks(ours, "--- changed: home/outside")?;
            same_section(ours, record, "made by the stand-in for mise while it ran")
        },
        "backup-verify-interrupted" => |ours, record| {
            interrupted(ours, "mise", true)?;
            lacks(ours, "Restore check passed")?;
            lacks(ours, "--- written: tmp/")?;
            same_call(ours, record, "mise")
        },
        _ if case.departs.is_empty() => return Expect::Record,
        other => panic!("{other}: a departure from its record with no check of its own"),
    })
}

/// Every case, the binary run in the same closed world and compared with the Python's
/// record as the owner's decisions have it.
#[test]
fn the_binary_does_as_the_records_say() {
    let Some(python) = python() else {
        return;
    };
    if blessing() {
        return;
    }
    refuse_an_unsupported_machine(python);
    #[cfg(unix)]
    refuse_a_long_temporary_directory();
    let mut wrong = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        let ours = without_asking_for_restic(&observe(case, Side::Rust));
        let record = std::fs::read_to_string(record_of(case))
            .map(|text| text.replace("\r\n", "\n"))
            .unwrap_or_else(|_| format!("(no record at {})", record_of(case).display()));
        let record = as_the_binary_calls_restic(&repository_in_the_environment(&record));
        let result = match rust_expectation(case) {
            Expect::Record if ours == record => Ok(()),
            Expect::Record => Err("not the record".to_string()),
            Expect::Decided(check) => check(&ours, &record),
        };
        if let Err(why) = result {
            wrong.push(format!(
                "{}: {why}\n--- the binary\n{ours}--- the record\n{record}",
                case.name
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

// --- the binary alone: what no record shows (stage 2.6a) ------------------------------------

/// mise's stand-in in `world` says where the pinned restic is, as the binary asks it first.
fn restic_pinned_by_mise(world: &World) {
    let rules = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap_or_default();
    if !rules.contains("which --tool restic restic\t") {
        world.write(
            "fake/restic-path",
            &format!("{}\n", pinned_restic(world).display()),
        );
        world.write(
            "fake/mise.rules",
            &format!("which --tool restic restic\trestic-path\t0\n{rules}"),
        );
    }
}

/// The binary in `world`, with `<ROOT>` in its arguments the world's path.
fn native(world: &World, args: &[&str]) -> worlds::Seen {
    restic_pinned_by_mise(world);
    let args = words(args, world);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    world.binary_alone("zsh", &args)
}

/// The one call of the stand-in `tool`, or a failure naming what was seen.
#[cfg(unix)]
fn the_call(seen: &worlds::Seen, tool: &str) -> String {
    // (mise is first asked where the pinned restic is: that question is set aside here.)
    let calls = without_asking_for_restic(&seen.calls.get(tool).cloned().unwrap_or_default());
    assert_eq!(calls.lines().count(), 1, "{tool}: {seen:#?}");
    calls
}

/// Whether mise was asked to start anything (`exec`), its question of where the pinned
/// restic is aside.
fn started_through_mise(seen: &worlds::Seen) -> bool {
    seen.calls.get("mise").is_some_and(|calls| {
        calls
            .lines()
            .any(|line| line.split('\t').any(|word| word == "exec"))
    })
}

/// The repository goes to restic in its environment, with the value the Python gave it
/// (`~` expanded; spaces kept as they are), and in no argument list and nothing `ws` says
/// (L20, O.1). One non-empty source only; empty values are no source.
#[cfg(unix)]
#[test]
fn the_repository_reaches_restic_in_its_environment_and_in_no_argument() {
    let values = "WSFAKE_RECORD_ENV=RESTIC_REPOSITORY,RESTIC_REPOSITORY_FILE";
    let scenario = |name: &str, toml: Option<&'static str>, lines: &[&str]| {
        let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        let world = World::build("repository", name, &move |world: &World| {
            backup(world);
            if let Some(text) = toml {
                config(world, text);
            }
            let mut all: Vec<&str> = lines.iter().map(String::as_str).collect();
            all.push(values);
            env(world, &all);
        });
        let seen = native(&world, &["backup", "snapshots"]);
        (world, seen)
    };
    let tail = |call: &str| call.split("\tsnapshots\t").nth(1).unwrap_or("").to_string();
    // From the file, `~` expanded.
    let (_world, seen) = scenario("tilde", Some("repository = '~/backups'\n"), &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let call = the_call(&seen, "mise");
    assert!(
        call.starts_with("-C\t<ROOT>/home\texec\trestic\t--\t")
            && call.contains("\t_restic\t<ROOT>/bin/restic\tsnapshots\t"),
        "{call}"
    );
    assert!(
        tail(&call).starts_with("RESTIC_REPOSITORY=<ROOT>/home/backups\tRESTIC_REPOSITORY_FILE=\t"),
        "{call}"
    );
    // From the file, spaces as they are.
    let (_world, seen) = scenario("spaces", Some("repository = ' '\n"), &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(tail(&the_call(&seen, "mise")).starts_with("RESTIC_REPOSITORY= \t"));
    // From the environment: inherited as it is; `~` expanded as the Python did.
    let url = "rest:https://sentinel-user:sentinel-secret@example.invalid/r";
    let (_world, seen) = scenario("url", None, &[&format!("RESTIC_REPOSITORY={url}")]);
    let call = the_call(&seen, "mise");
    assert!(
        tail(&call).starts_with(&format!("RESTIC_REPOSITORY={url}\t")),
        "{call}"
    );
    // (What precedes the recorded variables is the argument list.)
    let arguments = call.split("\tRESTIC_REPOSITORY=").next().unwrap();
    assert!(!arguments.contains("sentinel"), "{call}");
    assert!(!seen.out.contains("sentinel") && !seen.err.contains("sentinel"));
    let (_world, seen) = scenario("env-tilde", None, &["RESTIC_REPOSITORY=~/r"]);
    assert!(tail(&the_call(&seen, "mise")).starts_with("RESTIC_REPOSITORY=<ROOT>/home/r\t"));
    // A repository file: restic reads it; nothing is set for it.
    let (_world, seen) = scenario(
        "file",
        Some("repository = ''\n"),
        &["RESTIC_REPOSITORY=", "RESTIC_REPOSITORY_FILE=<ROOT>/name"],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        tail(&the_call(&seen, "mise"))
            .starts_with("RESTIC_REPOSITORY=\tRESTIC_REPOSITORY_FILE=<ROOT>/name\t")
    );
    // Two sources of spaces are two sources: refused, naming them, never their values.
    let (_world, seen) = scenario(
        "two-blank",
        Some("repository = ' '\n"),
        &["RESTIC_REPOSITORY=  "],
    );
    assert_eq!(seen.code, 2, "{seen:#?}");
    assert!(seen.calls.is_empty(), "{seen:#?}");
    assert!(
        seen.err
            .contains("(repository in <ROOT>/cfg/backup.toml and RESTIC_REPOSITORY)")
    );
    // Every source empty: none.
    let (_world, seen) = scenario(
        "all-empty",
        Some("repository = ''\n"),
        &["RESTIC_REPOSITORY=", "RESTIC_REPOSITORY_FILE="],
    );
    assert_eq!(seen.code, 2, "{seen:#?}");
    assert_eq!(
        seen.err,
        "ws: choose a repository with ws backup config, or set RESTIC_REPOSITORY\n"
    );
    assert!(seen.calls.is_empty());
}

/// A trailing separator does not get a link through as the final component, and a
/// directory given with trailing separators is that directory (O.2).
#[cfg(unix)]
#[test]
fn a_trailing_separator_neither_hides_a_link_nor_changes_the_destination() {
    for target in [
        "~/restored/",
        "~/restored//",
        "~/restored/.",
        "~/./restored/./",
    ] {
        let world = World::build("trailing", "link", &restore_link_to_empty);
        let seen = native(&world, &["backup", "restore", "latest", "--target", target]);
        assert_eq!(seen.code, 2, "{target}: {seen:#?}");
        assert!(seen.err.contains("is a link"), "{}", seen.err);
        assert!(!started_through_mise(&seen), "{seen:#?}");
        let world = World::build("trailing", "dir", &restore_empty);
        let seen = native(&world, &["backup", "restore", "latest", "--target", target]);
        assert_eq!(seen.code, 0, "{target}: {seen:#?}");
        assert_eq!(seen.out, "Restoring into <ROOT>/home/restored\n");
        assert!(
            the_call(&seen, "mise")
                .contains("\t--target\t<ROOT>/home/restored\t--overwrite\tnever\t--verify\t")
        );
    }
}

/// Windows: a junction is refused with a trailing separator as without one.
#[cfg(windows)]
#[test]
fn a_trailing_separator_does_not_hide_a_junction() {
    for target in ["~/restored/", "~\\restored\\"] {
        let world = World::build("trailing", "junction", &restore_junction);
        let seen = native(&world, &["backup", "restore", "latest", "--target", target]);
        assert_eq!(seen.code, 2, "{target}: {seen:#?}");
        assert!(seen.err.contains("is a link"), "{}", seen.err);
        assert!(!started_through_mise(&seen), "{seen:#?}");
    }
}

/// `verify`'s directory replaced while restic ran: nothing in what is there now is removed,
/// the place is said, and a restore check that restic passed fails (O.3).
#[cfg(target_os = "linux")]
#[test]
fn a_replaced_temporary_directory_is_kept_said_and_fails_the_check() {
    let world = World::build("replaced", "rust", &|world: &World| {
        backup_configured(world);
        tool_script(world, "mise", "who:mise ready linger");
    });
    let mut held = Held::start(world.command("zsh", &["backup", "verify"]), None, false);
    wait_for("replaced", &mut held, |_| {
        world.root.join("work/ready").exists()
    });
    let args = std::fs::read_to_string(world.root.join("work/mise-args")).unwrap();
    let target = args
        .lines()
        .skip_while(|line| *line != "--target")
        .nth(1)
        .map(PathBuf::from)
        .expect("the restore's target");
    std::fs::rename(&target, target.with_extension("moved")).unwrap();
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("somebody else's"), "x").unwrap();
    world.write("work/stop", "");
    let output = held.finish("replaced");
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(
        err.contains(&format!(
            "ws: kept {}: is no longer the directory made for this run",
            target.display()
        )),
        "{err}"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Restore check passed"));
    assert!(
        target.join("somebody else's").exists(),
        "a replaced directory was emptied"
    );
    // The directory made, moved away, was emptied through its held descriptor.
    assert!(target.with_extension("moved").is_dir());
    assert_eq!(
        std::fs::read_dir(target.with_extension("moved"))
            .unwrap()
            .count(),
        0,
        "the directory made was not emptied"
    );
}

/// A tool that tidies up when interrupted is given all the time it takes, and its status is
/// kept; nothing comes after it (no replay), and the directory goes once it has ended (O.5).
#[cfg(target_os = "linux")]
#[test]
fn a_tool_that_tidies_up_on_an_interrupt_is_waited_for_and_its_status_kept() {
    let python = python().expect("a Python");
    for (tool, args) in [
        ("mise", &["backup", "verify"][..]),
        ("rr", &["debug", "check"]),
    ] {
        let world = World::build("tidies", tool, &|world: &World| {
            backup_configured(world);
            tool_script(
                world,
                tool,
                &format!("who:{tool} on-int:cleanup ready linger"),
            );
        });
        let mut held = Held::start(world.command("zsh", args), None, false);
        wait_for("tidies", &mut held, |_| {
            world.root.join("work/ready").exists()
        });
        signal(python, "SIGINT", held.child.id(), true);
        let output = held.finish("tidies");
        let out = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(7), "{tool}: {out}");
        assert!(
            out.ends_with("cleaning 1\ncleaning 2\ncleaned\n"),
            "{tool}: {out}"
        );
        assert!(!out.contains("Restore check passed"));
        let started =
            std::fs::read_to_string(world.root.join(format!("work/{tool}-args"))).unwrap();
        assert!(!started.contains("replay"), "{started}");
        let left: Vec<_> = std::fs::read_dir(world.root.join("tmp")).unwrap().collect();
        assert!(left.is_empty(), "{tool}: its directory was left: {left:?}");
    }
}

/// A tool that keeps the default handling of an interrupt (it sets none of its own: so a
/// tool that inherited an ignored interrupt would go on) is ended by Ctrl-C at once: `ws`
/// waited for it and reports 130, nothing comes after it, its directory goes. Nothing in
/// `ws` makes the tool ignore an interrupt.
#[cfg(target_os = "linux")]
#[test]
fn a_tool_with_the_default_interrupt_handling_ends_at_ctrl_c() {
    let python = python().expect("a Python");
    assert!(
        !interrupts_are_ignored(),
        "this test process ignores interrupts (a shell's background job?): what it starts \
         inherits that, and the test could not tell"
    );
    for (tool, args) in [
        ("mise", &["backup", "verify"][..]),
        ("rr", &["debug", "check"]),
    ] {
        let world = World::build("default-int", tool, &|world: &World| {
            backup_configured(world);
            tool_script(world, tool, &format!("who:{tool} ready linger"));
        });
        let mut held = Held::start(world.command("zsh", args), None, false);
        wait_for("default-int", &mut held, |_| {
            world.root.join("work/ready").exists()
        });
        signal(python, "SIGINT", held.child.id(), true);
        let until = Instant::now() + std::time::Duration::from_secs(10);
        while held.child.try_wait().ok().flatten().is_none() && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let ended_by_itself = held.child.try_wait().ok().flatten().is_some();
        world.write("work/stop", "");
        let output = held.finish("default-int");
        assert!(
            ended_by_itself,
            "{tool}: the tool did not end at Ctrl-C: it was given an ignored interrupt"
        );
        assert_eq!(output.status.code(), Some(130), "{tool}");
        let started =
            std::fs::read_to_string(world.root.join(format!("work/{tool}-args"))).unwrap();
        assert!(!started.contains("replay"), "{started}");
        let left: Vec<_> = std::fs::read_dir(world.root.join("tmp")).unwrap().collect();
        assert!(left.is_empty(), "{tool}: its directory was left: {left:?}");
    }
}

/// An interrupt while mise is asked where the pinned restic is, before anything is made
/// or started (the owner's item 4 on #244): `backup verify` and `backup snapshots` (a
/// hand-over) make no directory, start nothing, and report 130. mise's answer is held back
/// until the test releases it, and mise ignores the interrupt (its shell too: dash would
/// otherwise end), so the interrupt certainly comes first and mise does answer after it.
#[cfg(target_os = "linux")]
#[test]
fn an_interrupt_before_the_tool_starts_starts_nothing() {
    let python = python().expect("a Python");
    for args in [&["backup", "verify"][..], &["backup", "snapshots"]] {
        let world = World::build("early-int", args[1], &|world: &World| {
            backup_configured(world);
            world.write("work/w.py", WORKLOAD);
            let root = world.root.display().to_string();
            assert!(!root.contains('\'') && !python.display().to_string().contains('\''));
            let script = format!(
                "#!/bin/sh\ntrap '' INT\nif [ \"$3\" = which ]; then\n  '{py}' '{root}/work/w.py' who:mise on-int:deaf ready linger\n  printf '%s\\n' '{root}/bin/restic'\n  exit 0\nfi\nprintf '%s\\n' \"$@\" > '{root}/work/mise-started'\n",
                py = python.display()
            );
            without(world, "mise");
            let path = world.root.join("bin").join("mise");
            std::fs::write(&path, script).unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        });
        let mut held = Held::start(world.command("zsh", args), None, false);
        wait_for("early-int", &mut held, |_| {
            world.root.join("work/ready").exists()
        });
        signal(python, "SIGINT", held.child.id(), true);
        world.write("work/stop", "");
        let output = held.finish("early-int");
        assert_eq!(
            output.status.code(),
            Some(130),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !world.root.join("work/mise-started").exists(),
            "{args:?}: something was started after the interrupt"
        );
        let left: Vec<_> = std::fs::read_dir(world.root.join("tmp")).unwrap().collect();
        assert!(left.is_empty(), "{args:?}: a directory was made: {left:?}");
        release("early-int", &world);
    }
}

/// Windows: the same, with Ctrl-C sent to a console of the test's own while mise (which
/// ignores it, then answers) is asked where restic is: 130, and mise asked nothing else.
#[cfg(windows)]
#[test]
fn an_interrupt_while_mise_is_asked_starts_nothing() {
    for args in [&["backup", "snapshots"][..], &["backup", "verify"]] {
        let world = World::build("early-int", args[1], &|world: &World| {
            backup_configured(world);
            // No rule: every call waits deaf (10 s, inside the helper's 30: room for the
            // helper to send Ctrl-C while the first call waits), then answers with the
            // pinned restic's path.
            world.write(
                "fake/mise.stdout",
                &format!("{}\n", pinned_restic(world).display()),
            );
            world.write("fake/mise.deaf", "10\n");
            world.write("work/.keep", "");
        });
        let output = in_a_console_of_its_own(&world, world.command("zsh", args));
        assert_eq!(
            output.status.code(),
            Some(130),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let calls = std::fs::read_to_string(world.root.join("fake/mise.calls")).unwrap_or_default();
        assert_eq!(calls.lines().count(), 1, "{args:?}: {calls}");
        assert!(
            calls.contains("\twhich\t--tool\trestic\trestic"),
            "{args:?}: {calls}"
        );
        let left: Vec<_> = std::fs::read_dir(world.root.join("tmp")).unwrap().collect();
        assert!(left.is_empty(), "{args:?}: a directory was made: {left:?}");
    }
}

/// A tool killed by a signal while `ws` waits for it: 128 plus the signal, nothing after it,
/// and its directory removed (L19).
#[cfg(target_os = "linux")]
#[test]
fn a_killed_tool_that_ws_waited_for_is_137() {
    for (tool, args) in [
        ("mise", &["backup", "verify"][..]),
        ("rr", &["debug", "check"]),
    ] {
        let world = World::build("killed", tool, &|world: &World| {
            backup_configured(world);
            dies(world, tool, "KILL");
        });
        let seen = native(&world, args);
        assert_eq!(seen.code, 137, "{tool}: {seen:#?}");
        assert!(!seen.out.contains("Restore check passed"));
        assert!(
            !seen
                .state
                .keys()
                .any(|path| path.starts_with("tmp/") && path != "tmp/"),
            "{tool}: {seen:#?}"
        );
    }
}

/// `debug check` whose replay fails (its record does not show that: there the stand-in's
/// rule matched the world's name, and the record step failed): both steps, the replay's
/// status, the trace store removed.
#[cfg(target_os = "linux")]
#[test]
fn a_check_whose_replay_fails_has_the_replays_status() {
    let world = World::build("check", "replay", &|world: &World| {
        debug(world);
        world.write("fake/rr.rules", "replay -a\t\t4\n");
    });
    let seen = native(&world, &["debug", "check"]);
    assert_eq!(seen.code, 4, "{seen:#?}");
    let calls: Vec<&str> = seen.calls["rr"].lines().collect();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].starts_with("record\t-o\t<ROOT>/tmp/ws-rr-check-"));
    assert!(calls[1].starts_with("replay\t-a\t<ROOT>/tmp/ws-rr-check-"));
    assert!(
        !seen
            .state
            .keys()
            .any(|path| path.starts_with("tmp/") && path != "tmp/"),
        "{seen:#?}"
    );
}

/// A Unix socket's path of exactly 107 bytes is used; one of 108 is refused before
/// process-compose starts or anything is made (O.6).
#[cfg(target_os = "linux")]
#[test]
fn a_socket_path_of_107_bytes_is_used_and_108_is_refused() {
    for (length, used) in [(107usize, true), (108, false)] {
        let world = World::build("socket", &length.to_string(), &base);
        // <state>/services/<key>.sock: the state directory is what is left of the length.
        let fixed = "/services/".len() + 12 + ".sock".len();
        let root = world.root.display().to_string();
        let pad = length - fixed - root.len() - 1;
        assert!(
            pad >= 1,
            "the world's path is too long for this test: {root}"
        );
        let state = format!("{root}/{}", "s".repeat(pad));
        assert_eq!(state.len() + fixed, length);
        env(&world, &[&format!("WS_STATE_DIR={state}")]);
        let seen = native(&world, &["services", "up"]);
        if used {
            assert_eq!(seen.code, 0, "{seen:#?}");
            let call = the_call(&seen, "mise");
            let socket = call.split('\t').nth(6).unwrap().replace("<ROOT>", &root);
            assert_eq!(socket.len(), 107, "{call}");
        } else {
            assert_eq!(seen.code, 2, "{seen:#?}");
            assert!(
                seen.err
                    .contains("(108 bytes), and a Unix socket's path holds at most 107"),
                "{}",
                seen.err
            );
            assert!(seen.calls.is_empty());
            assert!(
                !seen.state.keys().any(|path| path.ends_with("/services/")),
                "{seen:#?}"
            );
        }
    }
}

/// An older binary than the checkout pins answers `backup`, `debug` and `services` help and
/// usage errors, which say nothing about the host, and refuses everything else before
/// reading or starting anything.
#[test]
fn an_older_binary_than_the_pin_still_answers_help_and_nothing_else() {
    let pinned = |world: &World| {
        backup_configured(world);
        world.stand_in("rr");
        world.write(
            "home/.config/mise/config.toml",
            "[tools]\n\"github:ArrushC/workstation\" = { version = \"999.0.0\", version_prefix = \"ws-v\" }\n",
        );
    };
    let release = [("WS_ASSUME_RELEASE", "1")];
    for (args, code) in [
        (&["backup", "--help"][..], 0),
        (&["backup", "restore", "--help"], 0),
        (&["backup"], 2),
        (&["backup", "bogus"], 2),
        (&["debug", "--help"], 0),
        (&["debug", "bogus"], 2),
        (&["services", "--help"], 0),
        (&["services", "-h", "up"], 0),
    ] {
        let world = World::build("pin", "answered", &pinned);
        let seen = world.binary_alone_with("zsh", args, &release);
        assert_eq!(seen.code, code, "{args:?}: {seen:#?}");
        assert!(seen.calls.is_empty(), "{args:?}: {seen:#?}");
        assert!(!seen.err.contains("pin"), "{args:?}: {}", seen.err);
    }
    for args in [
        &["backup", "snapshots"][..],
        &["backup", "config"],
        &["backup", "verify"],
        &["debug", "check"],
        &["services"],
        &["services", "up", "--help"],
    ] {
        let world = World::build("pin", "refused", &pinned);
        let seen = world.binary_alone_with("zsh", args, &release);
        assert_eq!(seen.code, 1, "{args:?}: {seen:#?}");
        assert!(
            seen.err
                .contains("is older than this checkout's pin 999.0.0"),
            "{}",
            seen.err
        );
        assert!(seen.calls.is_empty(), "{args:?}: {seen:#?}");
        assert_eq!(seen.out, "");
    }
}

/// Windows: the tool is in no job that ends it with `ws.exe` (the owner's decision O.5):
/// `ws.exe` killed while it waits leaves the tool running, which then ends when it is done.
#[cfg(windows)]
#[test]
fn a_killed_ws_leaves_the_tool_running() {
    for args in [&["services", "up"][..], &["backup", "verify"]] {
        let world = World::build("no-job", args[0], &|world: &World| {
            backup_configured(world);
            // (mise's answer to where the pinned restic is comes at once: the call that
            // waits, and that outlives ws.exe, is the one that starts the tool.)
            restic_pinned_by_mise(world);
            world.write("fake/mise.deaf", "30\n");
            world.write("work/.keep", "");
        });
        let mut held = Held::start(world.command("zsh", args), None, false);
        wait_for("no-job", &mut held, |_| {
            world.root.join("work/ready").exists()
        });
        // What waits is mise starting the tool, not mise answering a question.
        let calls = std::fs::read_to_string(world.root.join("fake/mise.calls")).unwrap_or_default();
        assert!(
            calls
                .lines()
                .last()
                .is_some_and(|line| line.split('\t').any(|word| word == "exec")),
            "{args:?}: {calls}"
        );
        // The test's own child, by its handle: `ws.exe`, never the tool.
        held.child.kill().unwrap();
        let _ = held.child.wait();
        let ended = world.root.join("fake").join("mise.ended");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!ended.exists(), "{args:?}: the tool ended with ws.exe");
        world.write("work/stop", "");
        let until = Instant::now() + std::time::Duration::from_secs(20);
        while !ended.exists() && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(
            std::fs::read_to_string(&ended).unwrap_or_default().trim(),
            "released",
            "{args:?}: the tool did not outlive ws.exe"
        );
    }
}

// --- mise's environment, checked where restic is given it (the owner's item 1 on #244) --------

/// A world whose mise behaves as `mise exec` does: asked `which --tool restic restic` it names the pinned
/// restic (a stand-in in a directory of its own); asked to `exec` it puts that directory on
/// `PATH`, sets over what it inherits what `changes` say (as a configuration's `[env]`
/// would: `set<TAB>NAME<TAB>VALUE`, `unset<TAB>NAME`, `prepend-path<TAB>DIR`, `<ROOT>` the
/// world's path) and runs what follows `--`: the binary's guard, which runs the restic.
fn through_mise(world: &World, changes: &[&str]) -> PathBuf {
    let installs = world.root.join("installs");
    std::fs::create_dir_all(&installs).unwrap();
    let restic = installs.join(if cfg!(windows) {
        "restic.exe"
    } else {
        "restic"
    });
    #[cfg(unix)]
    std::os::unix::fs::symlink(worlds::FAKE, &restic).unwrap();
    #[cfg(not(unix))]
    std::fs::copy(worlds::FAKE, &restic).unwrap();
    world.write("fake/restic-path", &format!("{}\n", restic.display()));
    let rules = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap_or_default();
    world.write(
        "fake/mise.rules",
        &format!("which --tool restic restic\trestic-path\t0\n{rules}"),
    );
    let root = world.root.display().to_string();
    let mut lines = vec![format!("prepend-path\t{}", installs.display())];
    lines.extend(changes.iter().map(|change| change.replace("<ROOT>", &root)));
    world.write("fake/mise.exec-env", &(lines.join("\n") + "\n"));
    restic
}

/// The binary's `backup snapshots` through such a mise, with these lines in the world's
/// `env` (the values recorded are fake, and named so).
fn snapshots_through_mise(
    name: &str,
    toml: Option<&'static str>,
    env_lines: &[&str],
    changes: &[&str],
) -> (World, worlds::Seen) {
    let env_lines: Vec<String> = env_lines.iter().map(|line| line.to_string()).collect();
    let changes: Vec<String> = changes.iter().map(|line| line.to_string()).collect();
    let world = World::build("through-mise", name, &move |world: &World| {
        backup(world);
        if let Some(text) = toml {
            config(world, text);
        }
        let mut all: Vec<&str> = env_lines.iter().map(String::as_str).collect();
        all.push(
            "WSFAKE_RECORD_ENV=RESTIC_REPOSITORY,RESTIC_REPOSITORY_FILE,WS_RESTIC_INTENT,RESTIC_PASSWORD_COMMAND",
        );
        env(world, &all);
        let changes: Vec<&str> = changes.iter().map(String::as_str).collect();
        through_mise(world, &changes);
    });
    let args = words(&["backup", "snapshots"], &world);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let seen = world.binary_alone("zsh", &args);
    (world, seen)
}

/// The repository mise's environment would give restic is checked in that environment
/// itself, as restic is given it: unchanged, restic runs with it (and with whatever else
/// mise sets); replaced, added to, exchanged, taken away or emptied, it is refused and
/// restic is never started. Nothing said or put in an argument holds a value.
#[test]
fn mises_environment_is_checked_where_restic_is_given_it() {
    let refused = |name: &str, seen: &worlds::Seen, said: &str| {
        assert_eq!(seen.code, 2, "{name}: {seen:#?}");
        assert!(
            !seen.calls.contains_key("restic"),
            "{name}: restic was started"
        );
        assert!(seen.err.contains(said), "{name}: {}", seen.err);
        assert!(
            seen.err.ends_with(": restic was not started\n"),
            "{name}: {}",
            seen.err
        );
        assert!(
            !seen.err.contains("sentinel"),
            "{name}: a value was shown: {}",
            seen.err
        );
    };
    let from_file = Some("repository = '<ROOT>/repository'\n");
    // Unchanged: restic runs with it, the guard's word taken out, mise's other settings kept.
    let (_world, seen) = snapshots_through_mise(
        "unchanged",
        from_file,
        &[],
        &["set\tRESTIC_PASSWORD_COMMAND\tsentinel-command"],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    let call = seen.calls["restic"].clone();
    assert_eq!(call.lines().count(), 1, "{call}");
    assert!(call.starts_with("snapshots\t"), "{call}");
    let sep = if cfg!(windows) { "\\" } else { "/" };
    assert!(
        call.contains(&format!("\tRESTIC_REPOSITORY=<ROOT>{sep}repository\t"))
            || call.contains("\tRESTIC_REPOSITORY=<ROOT>/repository\t"),
        "{call}"
    );
    assert!(
        call.contains("\tWS_RESTIC_INTENT=\t"),
        "the guard's word reached restic: {call}"
    );
    assert!(
        call.contains("\tRESTIC_PASSWORD_COMMAND=sentinel-command\t"),
        "{call}"
    );
    // Replaced by mise.
    let (_world, seen) = snapshots_through_mise(
        "replaced",
        from_file,
        &[],
        &["set\tRESTIC_REPOSITORY\tsentinel-other-repository"],
    );
    refused(
        "replaced",
        &seen,
        "another value of RESTIC_REPOSITORY than ws chose",
    );
    // A second source brought in by mise.
    let (_world, seen) = snapshots_through_mise(
        "added",
        from_file,
        &[],
        &["set\tRESTIC_REPOSITORY_FILE\t<ROOT>/sentinel-name"],
    );
    refused("added", &seen, "two repositories");
    // Taken away, or emptied.
    let (_world, seen) =
        snapshots_through_mise("removed", from_file, &[], &["unset\tRESTIC_REPOSITORY"]);
    refused("removed", &seen, "no repository");
    let (_world, seen) =
        snapshots_through_mise("emptied", from_file, &[], &["set\tRESTIC_REPOSITORY\t"]);
    refused("emptied", &seen, "no repository");
    // The environment's own repository: unchanged it runs (and is in no argument and in
    // nothing said); exchanged for a repository file, refused.
    let url = "RESTIC_REPOSITORY=rest:https://sentinel-user:sentinel-secret@example.invalid/r";
    let (_world, seen) = snapshots_through_mise("inherited", None, &[url], &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let call = seen.calls["restic"].clone();
    assert!(
        call.starts_with("snapshots\tRESTIC_REPOSITORY=rest:https://sentinel-user"),
        "{call}"
    );
    for (tool, calls) in &seen.calls {
        let arguments: String = calls
            .lines()
            .map(|line| line.split("\tRESTIC_REPOSITORY=").next().unwrap_or(""))
            .collect();
        assert!(
            !arguments.contains("sentinel"),
            "{tool}'s arguments hold the repository"
        );
    }
    assert!(!seen.out.contains("sentinel") && !seen.err.contains("sentinel"));
    let (_world, seen) = snapshots_through_mise(
        "exchanged",
        None,
        &[url],
        &[
            "unset\tRESTIC_REPOSITORY",
            "set\tRESTIC_REPOSITORY_FILE\t<ROOT>/sentinel-name",
        ],
    );
    refused(
        "exchanged",
        &seen,
        "RESTIC_REPOSITORY_FILE in place of RESTIC_REPOSITORY",
    );
    // A repository file: unchanged it runs; its path changed by mise, refused.
    let (_world, seen) = snapshots_through_mise(
        "file-unchanged",
        None,
        &["RESTIC_REPOSITORY_FILE=<ROOT>/name"],
        &[],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(seen.calls["restic"].contains("\tRESTIC_REPOSITORY_FILE=<ROOT>"));
    let (_world, seen) = snapshots_through_mise(
        "file-changed",
        None,
        &["RESTIC_REPOSITORY_FILE=<ROOT>/name"],
        &["set\tRESTIC_REPOSITORY_FILE\t<ROOT>/sentinel-other-name"],
    );
    refused(
        "file-changed",
        &seen,
        "another value of RESTIC_REPOSITORY_FILE than ws chose",
    );
}

/// mise is asked where the pinned restic is first, and only that restic is run: one mise
/// puts ahead of it on `PATH` is never started, and one whose directory mise did not put on
/// `PATH` is refused; a mise that names no restic stops everything (127).
#[cfg(unix)]
#[test]
fn the_pinned_restic_is_asked_of_mise_first_and_no_other_is_run() {
    use std::os::unix::fs::PermissionsExt;
    let decoy = |world: &World| {
        world.write(
            "decoy/restic",
            &format!(
                "#!/bin/sh\necho ran > '{}/decoy-ran'\n",
                world.root.display()
            ),
        );
        std::fs::set_permissions(
            world.root.join("decoy/restic"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    };
    let world = World::build("pinned", "decoy", &|world: &World| {
        backup_configured(world);
        decoy(world);
        through_mise(world, &["prepend-path\t<ROOT>/decoy"]);
    });
    let seen = world.binary_alone("zsh", &["backup", "snapshots"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        !world.root.join("decoy-ran").exists(),
        "a restic other than the pinned one ran"
    );
    assert_eq!(seen.calls["restic"].lines().count(), 1);
    let mise: Vec<&str> = seen.calls["mise"].lines().collect();
    assert_eq!(mise.len(), 2, "{mise:?}");
    assert!(
        mise[0].starts_with("-C\t<ROOT>/home\twhich\t--tool\trestic\trestic\t"),
        "{mise:?}"
    );
    assert!(
        mise[1].starts_with("-C\t<ROOT>/home\texec\trestic\t--\t"),
        "{mise:?}"
    );
    // mise's environment without the pinned restic's directory: refused, nothing run.
    let world = World::build("pinned", "off-path", &|world: &World| {
        backup_configured(world);
        through_mise(world, &[]);
        let changes = std::fs::read_to_string(world.root.join("fake/mise.exec-env")).unwrap();
        let without: Vec<&str> = changes
            .lines()
            .filter(|line| !line.starts_with("prepend-path"))
            .collect();
        world.write(
            "fake/mise.exec-env",
            &(without.join("\n") + "\nunset\tWSFAKE_UNUSED\n"),
        );
    });
    let seen = world.binary_alone("zsh", &["backup", "snapshots"]);
    assert_eq!(seen.code, 2, "{seen:#?}");
    assert!(
        seen.err.contains("is not on the PATH mise resolved"),
        "{}",
        seen.err
    );
    assert!(!seen.calls.contains_key("restic"));
    // A mise that names no restic.
    let world = World::build("pinned", "none", &|world: &World| {
        backup_configured(world);
        through_mise(world, &[]);
        world.write("fake/mise.rules", "which --tool restic restic\t\t1\n");
    });
    let seen = world.binary_alone("zsh", &["backup", "snapshots"]);
    assert_eq!(seen.code, 127, "{seen:#?}");
    assert!(seen.err.contains("mise names no restic"), "{}", seen.err);
    assert_eq!(
        seen.calls["mise"].lines().count(),
        1,
        "mise was asked to start something"
    );
}

/// TOML 1.1, read by the binary itself (independent of any world's path): an escape of
/// 1.1's in `backup.toml` is accepted and the command goes on.
#[test]
fn a_toml_1_1_configuration_is_read() {
    let world = World::build("toml11", "native", &|world: &World| {
        backup(world);
        world.write(
            "cfg/backup.toml",
            "repository = \"r\\x65po\"\nexclude = [\n  'x',\n]\n",
        );
    });
    let seen = native(&world, &["backup", "snapshots"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert_eq!(seen.err, "");
    assert!(started_through_mise(&seen), "{seen:#?}");
}

/// A `backup.toml` that is there but cannot be looked at is refused (2) before anything is
/// started, never taken for an absent one; and `backup config` does not write over it.
#[cfg(unix)]
#[test]
fn a_configuration_that_cannot_be_looked_at_is_refused() {
    let world = World::build("closed-config", "native", &|world: &World| {
        backup_configured(world);
        env(
            world,
            &["RESTIC_REPOSITORY=<ROOT>/repository-from-the-environment"],
        );
    });
    restic_pinned_by_mise(&world);
    mode(&world, "cfg", 0o000);
    for args in [&["backup", "snapshots"][..], &["backup", "config"]] {
        // (Run and read directly: the world's own listing cannot enter `cfg` either.)
        let output = world.command("zsh", args).output().unwrap();
        let err = String::from_utf8_lossy(&output.stderr)
            .replace(&world.root.display().to_string(), "<ROOT>");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {err}");
        assert!(
            err.starts_with("ws: could not look at <ROOT>/cfg/backup.toml: "),
            "{err}"
        );
        let calls = std::fs::read_to_string(world.root.join("fake/mise.calls")).unwrap_or_default();
        assert!(
            calls.is_empty(),
            "{args:?}: mise was asked something: {calls}"
        );
        assert!(
            !world.root.join("fake/ws-test-editor.calls").exists(),
            "{args:?}: the editor was started"
        );
    }
    mode(&world, "cfg", 0o700);
    let kept = std::fs::read_to_string(world.root.join("cfg/backup.toml")).unwrap();
    assert!(
        kept.starts_with("repository = "),
        "the configuration was written over: {kept}"
    );
}
