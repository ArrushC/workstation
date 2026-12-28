//! Stage 2.7 (0.2.0): `ws` needs no Python at run time, shown and not assumed (phase 2 plan,
//! stage 2.8's note), and nothing of the old hand-off between the binary and its Python
//! reaches a program it starts.
//!
//! Every command in `cli::NATIVE`, every route in `cli::ROUTES`, every command in `cli::OWN`
//! and the refusal of `ws backup`'s internal guard (`_restic`) are run by the built binary,
//! each in a world of its own closed off from the machine (`support/worlds.rs`): `PATH` is
//! the world's own `bin` and nothing else, and holds no `python`, `python3`, `py` (the
//! Windows launcher) or `wpy` (checked before every run); mise there is the `wsfake`
//! stand-in, which records every call and answers `which py…` (`python`, `python3`, `py`)
//! and `which wpy` with a failure; and `WS_PYTHON` names a stand-in outside `PATH` that
//! records being started (a tripwire: nothing reads `WS_PYTHON` from 0.2.0). Each must end
//! as documented, mise must never have been asked for an interpreter (the one `which` it may
//! be asked is where the pinned restic is), and no stand-in for a Python may have been
//! started. The workspace and tool commands (`open`, `resume`, `backup`, `services`,
//! `debug`) are started only through `World::refuse_unless_isolated`, as everywhere else.
//!
//! Then the same runs with `WS_SELF`, `WS_NATIVE` and `WS_DISPATCH_DEPTH=8` inherited. The
//! bridge (`ws.py`, until stage 2.8) sets the count when it starts the binary; it removes
//! the other two from its own environment, so they can reach the binary only stale (one
//! exported in a shell, or left in a session an older binary started), and are removed as a
//! defence. No command is refused for them, no program started, directly or through mise or
//! another stand-in, has any of the three (`core::process::LEGACY_HAND_OFF_ENV`; `main.rs`
//! takes them out of the process's own environment), and nothing asks for a Python. The
//! cases include programs that were never stripped of them one by one: `ws runs start`'s
//! command and its git questions, zoxide, process-compose through mise, and restic through
//! mise and the guard.
//!
//! Then the same cases a third time, with a tripwire first on `PATH` (the world's `bin`) for
//! each common interpreter name, `python`, `python3`, `py` and `wpy`: each a link to (Unix)
//! or a copy of (Windows) the `wsfake` stand-in, which records every start and exits 97 with
//! no output, so a caller that ignores the failure still leaves a record. `WS_PYTHON` is not
//! set, and mise's stand-in answers `which <name>` with the tripwire's path, so a lookup
//! through mise ends at one too. A case fails if any tripwire was started, whatever the
//! command did afterwards, and if mise was asked for an interpreter at all (the first test's
//! checks). The first test cannot see a start: with no interpreter on its `PATH`, a start by
//! name fails there, and a caller that ignores the failure leaves no trace.
//!
//! What these tests do not cover. The tripwires catch an interpreter started by one of those
//! four names through `PATH`, or through a mise lookup; they do not catch one started by an
//! absolute path (nothing searches for it), by another name, or through a shell or a task
//! (a `mise run`: that tool's concern, as a program a person picks is). On Windows a program
//! named without a path is looked for in the starting program's directory, System32 and the
//! Windows directory before `PATH`, so a real `py.exe` in the Windows directory would be
//! found first and not recorded. A tripwire records a start only if `WSFAKE_DIR` reaches it:
//! nothing in `crates/ws/src` clears a child's environment or removes that variable today,
//! and a case also fails if what it printed holds the line a stand-in prints without it
//! ("WSFAKE_DIR is not set"), though not if the program that started it kept that line to
//! itself. A program started with its environment cleared loses `PATH` as well: on Unix its
//! name is then looked for in the system's default directories, where a real interpreter,
//! not a tripwire, is found. The source names no interpreter (the stage 2.7 evidence shows
//! the search). This is four named tripwires, not a general interception of what a program
//! starts.
//!
//! What a program a person picks runs (an editor, a debugger, a mise task such as `health`)
//! may have dependencies of its own, Python included: that is outside the claim (the plan's
//! note), and here those are stand-ins. Linux and Windows alike: every stand-in is `wsfake`.

#[path = "support/worlds.rs"]
mod worlds;

use std::path::PathBuf;
use std::process::{Command, Stdio};

use worlds::{Seen, World};

/// The names an interpreter is found by (`py`: the Windows launcher): none may be on a
/// world's `PATH`, and mise may not be asked for any.
const PYTHONS: &[&str] = &["python", "python3", "py", "wpy"];

/// The hand-off's names (`core::process::LEGACY_HAND_OFF_ENV`), written out here so that the
/// test does not take them from the code it tests.
const LEGACY: [&str; 3] = ["WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH"];

/// What 0.1.19 and 0.1.20 would have told a Python they ran (`NATIVE` and `ROUTES`), had
/// they forwarded a command: in those releases that was on the forwarding path alone, which
/// no released command reached. A realistic stale value.
const LISTED: &str = "edit,diff,status,record,update,baseline,apply,reconcile,complete,help,actions,health,open,runs,bench,backup,debug,services,resume,palette,_preview,usage";

struct Case {
    /// Short: a world's directory is named after it, and a services socket must fit.
    name: &'static str,
    /// The words; `<ROOT>` is the world's own path.
    args: &'static [&'static str],
    setup: fn(&World),
    code: i32,
    /// What stdout and stderr must hold (empty: anything).
    out: &'static str,
    err: &'static str,
    /// The stand-ins this case must have started (its children, or theirs), so that what is
    /// said about the programs it starts is never said of none.
    started: &'static [&'static str],
    /// A person at a terminal (`World::person`): the palette picks, rather than lists.
    person: bool,
}

const fn case(
    name: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    code: i32,
) -> Case {
    Case {
        name,
        args,
        setup,
        code,
        out: "",
        err: "",
        started: &[],
        person: false,
    }
}

impl Case {
    const fn out(mut self, out: &'static str) -> Case {
        self.out = out;
        self
    }
    const fn err(mut self, err: &'static str) -> Case {
        self.err = err;
        self
    }
    const fn started(mut self, started: &'static [&'static str]) -> Case {
        self.started = started;
        self
    }
    /// The case's setup puts a person at a terminal (checked when it runs).
    const fn person(mut self) -> Case {
        self.person = true;
        self
    }
}

/// `name` as the world's stand-in for it is named on this system.
fn exe(world: &World, name: &str) -> PathBuf {
    world.root.join("bin").join(if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    })
}

/// Every case's world: nothing of the machine's on `PATH`; mise answers a question for an
/// interpreter (`which py…`, `which wpy`) with a failure (recorded, as every call is), names
/// the world's restic when asked for the pinned one, and answers everything else as
/// `World::build` set it up; a project with its worktree; stand-ins for git and for a program
/// to run.
fn base(world: &World) {
    world.write("only-world-path", "");
    let rules = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap();
    world.write(
        "fake/restic-path",
        &format!("{}\n", exe(world, "restic").display()),
    );
    world.write(
        "fake/mise.rules",
        &format!(
            "which py\t\t1\nwhich wpy\t\t1\nwhich --tool restic restic\trestic-path\t0\n\
             dot edit\t\t3\ndot diff\tdiff.txt\t0\n{rules}"
        ),
    );
    world.write("fake/diff.txt", "a diff from mise\n");
    world.project("home/projects/alpha");
    world.stand_in("git");
    world.stand_in("job");
}

/// mise manages no dotfile here (its status in the form ws reads): nothing an apply could
/// overwrite, nothing to reconcile.
fn no_dotfiles(world: &World) {
    base(world);
    world.write(
        "fake/status.json",
        "{\"files\": [], \"edits\": [], \"history\": {}}\n",
    );
}

/// Run from inside the project.
fn in_project(world: &World) {
    base(world);
    world.write("cwd", "home/projects/alpha");
}

/// A preview file, as a picker writes one.
fn previews(world: &World) {
    base(world);
    world.write("previews/0.txt", "the first row\n");
}

/// A person at a terminal picks "Dotfile status", whose action runs mise.
fn picks(world: &World) {
    base(world);
    world.person(&["Dotfile status"], "");
}

/// What `ws open` can open: herdr-core, zellij and zoxide as stand-ins.
fn workspaces(world: &World) {
    base(world);
    for tool in ["hc", "zellij", "fzf"] {
        world.stand_in(tool);
    }
}

/// mise runs what follows `--` when asked to `exec` (as `mise exec` does), and
/// process-compose is a stand-in.
fn services(world: &World) {
    in_project(world);
    world.write("fake/mise.exec-env", "\n");
    world.stand_in("process-compose");
}

/// A backup configuration, and mise that runs the guard and through it the world's restic.
fn backup(world: &World) {
    base(world);
    world.write(
        "cfg/backup.toml",
        &format!(
            "repository = '{}'\n",
            world.root.join("repository").display()
        ),
    );
    world.write("fake/mise.exec-env", "\n");
    world.stand_in("restic");
}

fn debug(world: &World) {
    in_project(world);
    world.stand_in("rr");
}

/// The files that the repository's hooks run, where they are deployed to, so that nothing that
/// can be seen stops the hooks. (No `base`: a provisioning world has its own answers for mise.)
fn hooks(world: &World) {
    let from = world.checkout().join("dotfiles/claude");
    let names = std::fs::read_dir(from.join("hooks")).unwrap();
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let files = names.map(|name| format!("hooks/{name}"));
    for file in files.chain(["notify.sh".to_owned()]) {
        let to = format!("home/.claude/{file}");
        world.write(&to, &std::fs::read_to_string(from.join(&file)).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(world.root.join(to), mode).unwrap();
        }
    }
}

/// rr is Linux's: on Windows `ws debug` says so, exits 2 and starts nothing.
const DEBUG: Case = if cfg!(windows) {
    case("debug", &["debug", "check"], debug, 2).err("rr requires Linux")
} else {
    case("debug", &["debug", "check"], debug, 0)
        .out("Recording and replaying")
        .started(&["rr"])
};

const CASES: &[Case] = &[
    // cli::NATIVE
    case("edit", &["edit", "~/.zshrc"], base, 3).started(&["mise"]),
    case("diff", &["diff"], base, 0)
        .out("a diff from mise\n")
        .started(&["mise"]),
    case("status", &["status", "--json"], base, 0)
        .out("{\"files\": [")
        .started(&["mise"]),
    case("record", &["record"], base, 0).started(&["mise"]),
    case("update", &["update"], base, 0).started(&["mise"]),
    case("baseline", &["baseline", "status"], base, 0).out("0 file(s) recorded"),
    case("apply", &["apply"], no_dotfiles, 0)
        .out("no local edit would be overwritten")
        .started(&["mise"]),
    case("reconc", &["reconcile", "--list"], no_dotfiles, 0)
        .out("Nothing to reconcile")
        .started(&["mise"]),
    case("compl", &["complete", "re"], base, 0).out("reconcile\nrecord\nresume\n"),
    case("complop", &["complete", "open", "a"], base, 0).started(&["zoxide"]),
    case("help", &["help"], base, 0).out("ws status"),
    case("actions", &["actions", "--json"], base, 0)
        .out("\"id\": \"status\"")
        .started(&["mise"]),
    case("health", &["health", "--report"], base, 0).started(&["mise"]),
    case("openls", &["open", "--list"], workspaces, 0)
        .out("alpha")
        .started(&["zoxide"]),
    case("opencd", &["open", "--cd", "alpha"], workspaces, 0).out("alpha"),
    case("runsls", &["runs", "list"], base, 0).out("No recorded runs."),
    case(
        "runs",
        &["runs", "start", "--", "job", "an argument"],
        in_project,
        0,
    )
    .out("ws runs: ")
    .started(&["job", "git"]),
    case("bench", &["bench", "list"], base, 0),
    case("backup", &["backup", "snapshots"], backup, 0).started(&["mise", "restic"]),
    DEBUG,
    case("svc", &["services"], services, 0).started(&["mise", "process-compose"]),
    case("resume", &["resume", "--json"], in_project, 0),
    // cli::ROUTES: the palette (no words, search words, and a person picking an action),
    // fzf's preview callback, the usage text.
    case("palette", &[], base, 0)
        .out("Dotfile status")
        .started(&["mise"]),
    case("search", &["dotfile", "status"], base, 0).out("Dotfile status"),
    case("pick", &[], picks, 0)
        .person()
        .started(&["fzf", "mise"]),
    case(
        "preview",
        &["_preview", "<ROOT>/previews", "0"],
        previews,
        0,
    )
    .out("the first row\n"),
    case("usage", &["--help"], base, 0).out("usage: ws [words...]"),
    // cli::OWN
    case("version", &["--version"], base, 0).out(concat!("ws ", env!("CARGO_PKG_VERSION"))),
    case(
        "checkrp",
        &["check-repo", "<ROOT>/home/.config/mise"],
        base,
        1,
    )
    .err("cannot operate"),
    case("activate", &["activate"], base, 1).err("a development build is never activated"),
    // (A provisioning command: `world_of`. It starts nothing at all, git included.)
    case("claudes", &["claude-settings"], hooks, 0).out("settings.json"),
    // `ws backup`'s internal step, run by itself: refused, nothing started.
    case("guard", &["_restic"], base, 2).err("is ws backup's own step"),
];

/// The tripwire `WS_PYTHON` names: a stand-in outside `PATH` that records being started.
fn tripwire(world: &World) -> PathBuf {
    let dir = world.root.join("traps");
    std::fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    {
        let path = dir.join("python-trap");
        std::os::unix::fs::symlink(worlds::FAKE, &path).unwrap();
        path
    }
    #[cfg(not(unix))]
    {
        let path = dir.join("python-trap.exe");
        std::fs::copy(worlds::FAKE, &path).unwrap();
        path
    }
}

/// Before anything is started: the command's `PATH` is this world's `bin` alone, and nothing
/// in it is an interpreter by name.
fn no_python_on_path(world: &World, command: &Command) {
    let path = command
        .get_envs()
        .find(|(name, _)| *name == "PATH")
        .and_then(|(_, value)| value)
        .expect("a world's command has its own PATH")
        .to_os_string();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    assert_eq!(dirs, [world.root.join("bin")], "PATH is the world's alone");
    for entry in std::fs::read_dir(&dirs[0]).unwrap() {
        let path = entry.unwrap().path();
        let stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        assert!(
            !PYTHONS.contains(&stem.as_str()),
            "{} is on the world's PATH",
            path.display()
        );
    }
}

/// Whether the case is a provisioning command: its world is made for those, and it starts nothing.
fn is_provisioning(case: &Case) -> bool {
    case.args.first() == Some(&"claude-settings")
}

fn world_of(case: &Case, side: &str) -> World {
    if is_provisioning(case) {
        return World::provisioning(case.name, side, &case.setup);
    }
    World::build(case.name, side, &case.setup)
}

/// Run `case` in a world of its own; with `inherited`, the hand-off's three variables set (the
/// count as the bridge sets it, the other two as a stale value would be). Every stand-in
/// records whether each of the three reached it.
fn run(case: &Case, inherited: bool) -> Seen {
    let world = world_of(case, if inherited { "lg" } else { "np" });
    let trap = tripwire(&world);
    let root = world.root.display().to_string();
    let args: Vec<String> = case
        .args
        .iter()
        .map(|arg| arg.replace("<ROOT>", &root))
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_eq!(
        world.at_a_terminal(),
        case.person,
        "{}: a person at a terminal, or not, as the case says",
        case.name
    );
    let mut command = world.binary_command(&trap, "zsh", &args);
    command.env("WSFAKE_RECORD_PRESENCE", LEGACY.join(","));
    if inherited {
        command
            .env("WS_SELF", world.root.join("legacy").join("ws"))
            .env("WS_NATIVE", LISTED)
            .env("WS_DISPATCH_DEPTH", "8");
    }
    world.refuse_unless_isolated(&command);
    no_python_on_path(&world, &command);
    let output = match std::fs::read(world.root.join("stdin")) {
        Ok(typed) => {
            use std::io::Write;
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("ws starts");
            let _ = child.stdin.take().unwrap().write_all(&typed);
            child.wait_with_output().expect("ws ends")
        }
        Err(_) => command.output().expect("ws starts"),
    };
    world.seen_of(&output)
}

/// What is wrong with a run of `case`, one line each: its status and its output, and the
/// programs it must have started.
fn as_documented(case: &Case, seen: &Seen) -> Vec<String> {
    let mut wrong = Vec::new();
    if seen.code != case.code {
        wrong.push(format!("exit {} (documented: {})", seen.code, case.code));
    }
    if !seen.out.contains(case.out) {
        wrong.push(format!("stdout does not hold {:?}", case.out));
    }
    if !seen.err.contains(case.err) {
        wrong.push(format!("stderr does not hold {:?}", case.err));
    }
    for name in case.started {
        if !seen.calls.contains_key(*name) {
            wrong.push(format!("{name} was not started"));
        }
    }
    if is_provisioning(case) && !seen.calls.is_empty() {
        wrong.push(format!("it started something: {:?}", seen.calls));
    }
    wrong
}

/// Whether a word of a recorded call names an interpreter.
fn names_a_python(word: &str) -> bool {
    let stem = std::path::Path::new(word)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let word = word.to_ascii_lowercase();
    PYTHONS.contains(&stem.as_str())
        || PYTHONS.contains(&word.as_str())
        || word.starts_with("python")
}

/// Whether some case is of each route, by what its words are, and with a person picking
/// from the palette as well as without: the palette is no words, or a first word that is
/// none of the binary's commands, routes or internal steps; `_preview` is its own word; the
/// usage text is `-h` or `--help`. What is missing, a line each.
fn routes_not_covered(cases: &[Case]) -> Vec<String> {
    let palette = |case: &&Case| match case.args.first() {
        None => true,
        Some(first) => {
            !ws::cli::NATIVE.contains(first)
                && !ws::cli::OWN.contains(first)
                && !ws::cli::ROUTES.contains(first)
                && !["_restic", "-h", "--help"].contains(first)
        }
    };
    let first_is =
        |case: &Case, words: &[&str]| case.args.first().is_some_and(|w| words.contains(w));
    let mut missing = Vec::new();
    for route in ws::cli::ROUTES {
        let wanted: Vec<(&str, bool)> = match *route {
            "palette" => vec![
                (
                    "with no words",
                    cases
                        .iter()
                        .any(|case| case.args.is_empty() && !case.person),
                ),
                (
                    "with search words",
                    cases
                        .iter()
                        .filter(palette)
                        .any(|case| !case.args.is_empty()),
                ),
                (
                    "with a person picking",
                    cases.iter().filter(palette).any(|case| case.person),
                ),
            ],
            "_preview" => vec![("", cases.iter().any(|case| first_is(case, &["_preview"])))],
            "usage" => vec![(
                "",
                cases.iter().any(|case| first_is(case, &["-h", "--help"])),
            )],
            // A route added to the binary needs a rule here, and a case.
            _ => vec![("(a route this test has no rule for)", false)],
        };
        for (how, covered) in wanted {
            if !covered {
                missing.push(format!("no case is of the route `{route}` {how}"));
            }
        }
    }
    missing
}

/// What `ws` asked of mise or started, where that is a Python: mise asked `which` for
/// anything but the pinned restic, any word of any call naming an interpreter, or a stand-in
/// for one started.
fn pythons_asked_for(seen: &Seen) -> Vec<String> {
    let mut wrong = Vec::new();
    for (name, calls) in &seen.calls {
        if names_a_python(name) || name.starts_with("python-trap") {
            wrong.push(format!("{name} was started: {calls:?}"));
            continue;
        }
        for call in calls.lines() {
            let words: Vec<&str> = call.split('\t').collect();
            if words.iter().any(|word| names_a_python(word)) {
                wrong.push(format!("{name} was asked for an interpreter: {call:?}"));
            }
            if name == "mise"
                && let Some(at) = words.iter().position(|word| *word == "which")
                && words.get(at + 1..at + 4) != Some(&["--tool", "restic", "restic"][..])
            {
                wrong.push(format!(
                    "mise was asked `which` for something else: {call:?}"
                ));
            }
        }
    }
    wrong
}

#[test]
fn every_command_and_route_runs_with_no_python_anywhere() {
    // Each of the binary's lists is covered by a case, whatever is added to them.
    let first_words: Vec<&str> = CASES
        .iter()
        .filter_map(|case| case.args.first().copied())
        .collect();
    for command in ws::cli::NATIVE {
        assert!(first_words.contains(command), "no case runs `ws {command}`");
    }
    for own in ws::cli::OWN {
        assert!(first_words.contains(own), "no case runs `ws {own}`");
    }
    let missing = routes_not_covered(CASES);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    assert!(first_words.contains(&"_restic"));

    let mut wrong = Vec::new();
    for case in CASES {
        let seen = run(case, false);
        for problem in as_documented(case, &seen)
            .into_iter()
            .chain(pythons_asked_for(&seen))
        {
            wrong.push(format!("{} ({:?}): {problem}", case.name, case.args));
        }
        // For a reviewer: `WS_TEST_SHOW=1` (with `--nocapture`) prints what each case saw.
        if std::env::var_os("WS_TEST_SHOW").is_some() {
            eprintln!("{}: {seen:#?}", case.name);
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problem(s):\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn an_inherited_hand_off_neither_refuses_nor_reaches_a_child() {
    let mut wrong = Vec::new();
    for case in CASES {
        let seen = run(case, true);
        for problem in as_documented(case, &seen)
            .into_iter()
            .chain(pythons_asked_for(&seen))
        {
            wrong.push(format!("{} ({:?}): {problem}", case.name, case.args));
        }
        if seen.err.contains("hand a command over") || seen.err.contains("this is a bug in ws") {
            wrong.push(format!("{}: refused: {:?}", case.name, seen.err));
        }
        for (name, calls) in &seen.calls {
            // A picker's own records (rows, previews) are not calls.
            if name.contains(" (") {
                continue;
            }
            for call in calls.lines() {
                for variable in LEGACY {
                    if !call.contains(&format!("\t{variable}=<unset>")) {
                        wrong.push(format!(
                            "{}: {variable} reached {name}: {call:?}",
                            case.name
                        ));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problem(s):\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// What a `wsfake` stand-in prints (on stderr) when it is started without `WSFAKE_DIR`, and
/// so records nothing (`support/wsfake.rs`).
const STAND_IN_UNRECORDED: &str = "WSFAKE_DIR is not set";

/// The interpreter tripwires of the third test, in the order mise's stand-in is given its
/// rules for them (its first matching rule answers: `which python3` before `which python`,
/// and `which py` last, since `which py` is in all three).
const TRIPWIRES: [&str; 4] = ["python3", "python", "wpy", "py"];

/// Where a search of `path`'s directories, in order, first finds a program called `name`
/// (on Windows also `name.exe`), as a search of `PATH` does.
fn first_on_path(path: &std::ffi::OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path).find_map(|dir| {
        let mut names = vec![dir.join(name)];
        if cfg!(windows) {
            names.insert(0, dir.join(format!("{name}.exe")));
        }
        names.into_iter().find(|candidate| candidate.is_file())
    })
}

/// Run `case` in a world of its own whose `bin` (all of `PATH`) also holds a tripwire for
/// each interpreter name: a link to (Unix) or a copy of (Windows) the `wsfake` stand-in,
/// which records each start and exits 97 with no output, so a start whose failure is ignored
/// is still on record. `WS_PYTHON` is not set, and mise's stand-in answers `which <name>`
/// with that tripwire's path, so a lookup through mise also ends at a tripwire.
fn run_with_tripwires(case: &Case) -> Seen {
    let world = world_of(case, "tw");
    assert_eq!(
        world.at_a_terminal(),
        case.person,
        "{}: a person at a terminal, or not, as the case says",
        case.name
    );
    let mut rules = String::new();
    let mut tripwires = Vec::new();
    for name in TRIPWIRES {
        let tripwire = world.stand_in(name);
        world.write(&format!("fake/{name}.exit"), "97\n");
        world.write(
            &format!("fake/path-{name}"),
            &format!("{}\n", tripwire.display()),
        );
        rules.push_str(&format!("which {name}\tpath-{name}\t0\n"));
        tripwires.push((name, tripwire));
    }
    // (A provisioning world lets mise name no program that is a link. It must not be asked there
    // for anything: `as_documented`.)
    if !is_provisioning(case) {
        let others = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap();
        world.write("fake/mise.rules", &(rules + &others));
    }
    let root = world.root.display().to_string();
    let args: Vec<String> = case
        .args
        .iter()
        .map(|arg| arg.replace("<ROOT>", &root))
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // (`binary_command` names an interpreter for `WS_PYTHON`: a path in the world that is
    // nothing, taken away again at once. Here there is no `WS_PYTHON` at all.)
    let mut command = world.binary_command(&world.root.join("no-python"), "zsh", &args);
    command.env_remove("WS_PYTHON");
    world.refuse_unless_isolated(&command);
    // Before anything is started: `PATH` is the world's `bin` alone, and a search of it
    // finds each tripwire first.
    let path = command
        .get_envs()
        .find(|(name, _)| *name == "PATH")
        .and_then(|(_, value)| value)
        .expect("a world's command has its own PATH")
        .to_os_string();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    assert_eq!(dirs, [world.root.join("bin")], "PATH is the world's alone");
    for (name, tripwire) in &tripwires {
        assert_eq!(
            first_on_path(&path, name).as_ref(),
            Some(tripwire),
            "{}: `{name}` on PATH is not the tripwire",
            case.name
        );
    }
    assert!(
        !command
            .get_envs()
            .any(|(name, value)| name == "WS_PYTHON" && value.is_some()),
        "WS_PYTHON is set"
    );
    let output = match std::fs::read(world.root.join("stdin")) {
        Ok(typed) => {
            use std::io::Write;
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("ws starts");
            let _ = child.stdin.take().unwrap().write_all(&typed);
            child.wait_with_output().expect("ws ends")
        }
        Err(_) => command.output().expect("ws starts"),
    };
    world.seen_of(&output)
}

/// With an interpreter under every common name first on `PATH` (and named by mise when it is
/// asked), no case starts one: a start fails the case whatever the command did afterwards,
/// its documented status and output included. This complements the first test, whose `PATH`
/// holds no interpreter at all: there, a program that started one by name and ignored the
/// failure would leave no trace.
#[test]
fn no_interpreter_on_path_is_ever_started() {
    let mut wrong = Vec::new();
    for case in CASES {
        let seen = run_with_tripwires(case);
        for problem in as_documented(case, &seen)
            .into_iter()
            .chain(pythons_asked_for(&seen))
        {
            wrong.push(format!("{} ({:?}): {problem}", case.name, case.args));
        }
        // A stand-in started without `WSFAKE_DIR` records nothing and says so: a tripwire
        // started so would otherwise go unseen.
        for (stream, text) in [("stdout", &seen.out), ("stderr", &seen.err)] {
            if text.contains(STAND_IN_UNRECORDED) {
                wrong.push(format!(
                    "{} ({:?}): a stand-in was started without WSFAKE_DIR, and recorded \
                     nothing ({stream}: {text:?})",
                    case.name, case.args
                ));
            }
        }
        for name in TRIPWIRES {
            if let Some(calls) = seen.calls.get(name) {
                wrong.push(format!(
                    "{} ({:?}): the `{name}` tripwire was started: {calls:?}",
                    case.name, case.args
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problem(s):\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
