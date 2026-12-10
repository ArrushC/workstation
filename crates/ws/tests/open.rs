//! Stage 2.4a: `ws open`'s three read-only forms, native; everything else still the
//! Python's.
//!
//! What is here is what the differential cases (`phase2.rs`, `support/open_cases.rs`)
//! cannot hold, because they compare two runs in two directories or run only forms that
//! write nothing:
//!
//! - the argument parser against the Python's own parser, over a record of it;
//! - the partial-routing boundary: which command lines the binary answers, and that every
//!   other one (the ones that write among them) reaches the Python with its words
//!   unchanged, where the only interpreter there is a trap that does nothing;
//! - session identity, where the Python and the Rust name the same paths;
//! - argument resolution against the Python's;
//! - the preview a Python picker asks this binary for;
//! - that a listing or a preview starts nothing but its questions, and what it asks;
//! - the pin guard, time limits, and malformed input the two answer differently.
//!
//! Nothing here reaches a program of the machine's: every world is `isolated` (its PATH is
//! its own stand-ins), and where this test's own process would ask something of the host
//! (zoxide, the home directory) the question is handed in instead.

#[path = "support/worlds.rs"]
mod worlds;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use worlds::{Seen, World, python};
use ws::workspace::args::{self, Form};
use ws::workspace::open::{Named, Resolved};
use ws::workspace::{discover, identity, open, shlex};

/// Only this world's own programs can be found.
fn isolated(world: &World) {
    world.write("only-world-path", "");
}

fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn record(name: &str) -> Vec<serde_json::Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/phase2")
        .join(name);
    let text = std::fs::read_to_string(&file).unwrap();
    let mut cases: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    let head = cases.remove(0);
    assert_eq!(
        head["cases"].as_u64().unwrap() as usize,
        cases.len(),
        "{name}: the record is not whole"
    );
    assert!(head["python"].as_str().is_some(), "{name}: no provenance");
    cases
}

// --- the argument parser and the partial-routing boundary ----------------------------------

/// Every command line in the record: where the Rust reads it at all, it reads exactly what
/// the Python's parser read; it never reads one the Python refuses or answers with the
/// help; and it classifies as a read-only form only what the Python would answer as one.
#[test]
fn the_parser_reads_what_the_pythons_reads_or_says_it_is_not_sure() {
    let cases = record("open_args.json");
    assert!(cases.len() > 20000);
    let (mut read, mut native, mut pythons_read_only, mut wrong) = (0, 0, 0, Vec::new());
    for case in &cases {
        let argv: Vec<&str> = case[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| word.as_str().unwrap())
            .collect();
        let ours = args::parse(&words(&argv));
        let form = args::read_only(&words(&argv));
        match &case[1] {
            serde_json::Value::Array(theirs) => {
                let text = |at: usize| theirs[at].as_str().map(str::to_string);
                let flag = |at: usize| theirs[at].as_bool().unwrap();
                let theirs = args::Open {
                    project: text(0),
                    layout: text(1),
                    editor: text(2),
                    run: text(3),
                    cd: flag(4),
                    tab: flag(5),
                    list: flag(6),
                    names: flag(7),
                    prefs: flag(8),
                    preview: flag(9),
                };
                // What the Python then does, in its own order: the preferences, a preview,
                // a listing, opening.
                let theirs_form = if theirs.prefs {
                    None
                } else if theirs.preview {
                    theirs.project.clone().map(Form::Preview)
                } else if theirs.names {
                    Some(Form::Names)
                } else if theirs.list {
                    Some(Form::List)
                } else {
                    None
                };
                if theirs_form.is_some() {
                    pythons_read_only += 1;
                }
                if let Some(ours) = ours {
                    read += 1;
                    if ours != theirs {
                        wrong.push(format!("{argv:?}: read {ours:?}, the Python {theirs:?}"));
                    }
                    if form != theirs_form {
                        wrong.push(format!(
                            "{argv:?}: form {form:?}, the Python's {theirs_form:?}"
                        ));
                    }
                } else if form.is_some() {
                    wrong.push(format!("{argv:?}: a form with nothing read"));
                }
            }
            outcome => {
                // The help, or a usage error: the Python's to print.
                if ours.is_some() || form.is_some() {
                    wrong.push(format!("{argv:?}: read, and the Python says {outcome}"));
                }
            }
        }
        if form.is_some() {
            native += 1;
        }
    }
    assert!(
        wrong.is_empty(),
        "{}\n{} more",
        wrong[..wrong.len().min(20)].join("\n"),
        wrong.len().saturating_sub(20)
    );
    // The boundary, in numbers: what is read at all, and how much of what the Python
    // answers as a read-only form is answered here (the rest is forwarded: a lone `-` or
    // `-1` as the project, a value that begins with `-`).
    assert!(read > 2500, "read {read}");
    assert!(native > 1000, "native {native}");
    // (In this record: 2,902 command lines read, 1,133 of the 1,873 the Python answers
    // as a read-only form answered here. The record is made of awkward words, so it is
    // weighted towards the forms that are forwarded.)
    assert!(native <= pythons_read_only);
    assert!(
        native * 2 > pythons_read_only,
        "{native} of the Python's {pythons_read_only} read-only forms are answered natively"
    );
}

/// The boundary, by name: the plain forms are read, and each kind of thing that is not.
#[test]
fn what_is_read_and_what_is_not() {
    let form = |list: &[&str]| args::read_only(&words(list));
    let preview = |path: &str| Some(Form::Preview(path.to_string()));
    for (argv, want) in [
        (&["--list"][..], Some(Form::List)),
        (&["--names"], Some(Form::Names)),
        (&["--list", "--names"], Some(Form::Names)),
        (&["--preview", "p"], preview("p")),
        (&["p", "--preview"], preview("p")),
        (&["--preview", "p", "--list", "--names"], preview("p")),
        (&["--li"], Some(Form::List)),
        (&["--n"], Some(Form::Names)),
        (&["--prev", "a b"], preview("a b")),
        (&["--preview", ""], preview("")),
        (&["--list", "--cd", "--tab", "x"], Some(Form::List)),
        (
            &["--layout", "l", "--editor=e", "--run", "r", "--list"],
            Some(Form::List),
        ),
        (&["--layout=", "--names"], Some(Form::Names)),
        // Not read-only: the preferences come first, and opening is not reading.
        (&["--prefs"], None),
        (&["--prefs", "--list"], None),
        (&["--list", "--pref"], None),
        (&["--preview", "p", "--prefs"], None),
        (&[], None),
        (&["p"], None),
        (&["p", "--cd"], None),
        (&["--tab", "p"], None),
        (&["--run", "t", "p"], None),
        // Not read at all: the Python's to answer.
        (&["--preview"], None),
        (&["--help"], None),
        (&["-h"], None),
        (&["--list", "-h"], None),
        (&["--list", "--he"], None),
        (&["--l"], None),
        (&["--pre", "p"], None),
        (&["--p"], None),
        (&["--list", "--frobnicate"], None),
        (&["--list=1"], None),
        (&["--names="], None),
        (&["--preview=p"], None),
        (&["--list", "a", "b"], None),
        (&["--list", "--layout"], None),
        (&["--layout", "--list"], None),
        (&["--layout", "-x", "--list"], None),
        (&["--list", "-"], None),
        (&["--list", "-1"], None),
        (&["--list", "-x"], None),
        (&["--list", "--", "--"], None),
        (&["--list", "--"], None),
        (&["--list", "--", "p"], None),
        (&["--preview", "--", "p"], None),
        (&["--", "--list"], None),
        (&["--LIST"], None),
        (&["--list "], None),
        (&["--lists"], None),
        (&[" --list"], None),
    ] {
        assert_eq!(form(argv), want, "{argv:?}");
    }
    // A word that is not Unicode is not read.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let odd = OsString::from_vec(vec![b'a', 0xff]);
        assert_eq!(
            args::read_only(&[OsString::from("--list"), odd.clone()]),
            None
        );
        assert_eq!(args::read_only(&[OsString::from("--preview"), odd]), None);
    }
}

fn pristine(setup: &dyn Fn(&World)) -> Seen {
    World::build("open", "pristine", setup).binary_alone("zsh", &["--version"])
}

fn some_projects(world: &World) {
    isolated(world);
    world.project("home/projects/alpha");
    world.project("home/projects/beta");
    for tool in ["hc", "zellij", "fzf", "ws-test-editor", "wezterm", "wt"] {
        world.stand_in(tool);
    }
}

/// Every form that is not one of the three reaches the Python, once, with its words
/// exactly as they were given, and the binary itself asks nothing of anything and writes
/// nothing. The interpreter here is a trap (it records being started and exits 97), so
/// what these forms would do (edit the preferences, write the registry, start a session,
/// open a tab, change directory) is not done: this shows where they go.
#[test]
fn everything_else_goes_to_the_python_with_its_words_unchanged() {
    let before = pristine(&some_projects);
    let forwarded: &[&[&str]] = &[
        &[],
        &["alpha"],
        &["alpha", "--cd"],
        &["--tab", "alpha"],
        &["--run", "dev", "alpha"],
        &["--layout", "ops", "alpha"],
        &["--editor=hx", "alpha"],
        &["two words", "--cd"],
        &["--prefs"],
        &["--pref"],
        &["--prefs", "--list"],
        &["--list", "--prefs"],
        &["--names", "--prefs", "--preview", "alpha"],
        &["--preview"],
        &["--prev"],
        &["--help"],
        &["-h"],
        &["--list", "-h"],
        &["--list", "--bogus"],
        &["--list=1"],
        &["--list", "a", "b"],
        &["--list", "--", "--"],
        &["--list", "--", "alpha"],
        &["--preview", "--", "alpha"],
        &["--list", "-"],
        &["--names", "-1"],
        &["--li", "--layout"],
        &["--layout", "--list"],
        &["--", "--list"],
        &["", "--cd"],
    ];
    for argv in forwarded {
        let world = World::build("open-forwarded", "rust", &some_projects);
        let mut full = vec!["open"];
        full.extend_from_slice(argv);
        let seen = world.binary_alone("zsh", &full);
        let script = world.ws_py().display().to_string();
        let want = format!(
            "{}\n",
            [
                vec![world.normalise(&script)],
                full.iter().map(|w| w.to_string()).collect()
            ]
            .concat()
            .join("\t")
        );
        let trap = seen.calls.get("python-trap").cloned().unwrap_or_default();
        assert!(
            trap.starts_with(want.trim_end_matches('\n')) && trap.lines().count() == 1,
            "{argv:?}: the Python was started as {trap:?}, not once with {want:?}"
        );
        assert_eq!(seen.code, 97, "{argv:?}: {seen:#?}");
        assert_eq!(
            seen.calls.keys().collect::<Vec<_>>(),
            ["python-trap"],
            "{argv:?}: the binary itself asked something"
        );
        assert_eq!(
            (seen.out.as_str(), seen.hand_back.as_str()),
            ("", ""),
            "{argv:?}"
        );
        assert_eq!(seen.state, before.state, "{argv:?}: something was written");
    }
}

/// The three forms are answered with no Python started, exit 0, and nothing written.
#[test]
fn the_three_forms_are_answered_without_a_python_and_write_nothing() {
    let before = pristine(&some_projects);
    for argv in [
        &["open", "--list"][..],
        &["open", "--names"],
        &["open", "--preview", "../../projects/alpha"],
        &["open", "--list", "alpha", "--cd", "--tab", "--run", "dev"],
        &["open", "--prev", "../../projects/alpha", "--li", "--na"],
    ] {
        let world = World::build("open-native", "rust", &some_projects);
        let seen = world.binary_alone("zsh", argv);
        assert_eq!(seen.code, 0, "{argv:?}: {seen:#?}");
        assert!(!seen.calls.contains_key("python-trap"), "{argv:?}");
        assert!(!seen.out.is_empty(), "{argv:?}");
        assert_eq!(
            seen.hand_back, "",
            "{argv:?}: the shell was handed something"
        );
        assert_eq!(seen.state, before.state, "{argv:?}: something was written");
        for never in ["fzf", "ws-test-editor", "wezterm", "wt"] {
            assert!(!seen.calls.contains_key(never), "{argv:?}: started {never}");
        }
    }
}

// --- a workspace command starts only where nothing of the machine's can be reached ---------

/// The harness itself refuses to start a workspace command from a world that is not
/// closed off, before anything is started: a fixture that forgets to keep the machine's
/// `PATH` out, or that points the home, the sockets directory or `PATH` back at the
/// machine, does not run. (On 2026-12-10 two runs of this stage's first cases did reach
/// the machine's herdr-core, read-only, through exactly such a fixture.) Nothing here
/// starts anything: each attempt must end in the refusal, with no stand-in called and no
/// interpreter started.
#[test]
fn a_workspace_command_is_not_started_from_a_world_that_is_not_closed_off() {
    let refused = |name: &str, setup: &dyn Fn(&World), args: &[&str]| {
        let world = World::build("open-guard", name, setup);
        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.binary_alone("zsh", args)
        }));
        let why = match attempt {
            Ok(seen) => panic!("{name}: it was started: {seen:#?}"),
            Err(why) => why.downcast_ref::<String>().cloned().unwrap_or_default(),
        };
        assert!(
            why.starts_with("refused: a workspace command"),
            "{name}: {why}"
        );
        let started: Vec<_> = std::fs::read_dir(world.root.join("fake"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".calls"))
            .collect();
        assert!(
            started.is_empty(),
            "{name}: something was started: {started:?}"
        );
        why
    };
    // The fixture forgot: the machine's PATH is still there.
    let why = refused(
        "forgot",
        &|world| world.project("home/projects/a"),
        &["open", "--list"],
    );
    assert!(why.contains("PATH holds "), "{why}");
    // Closed off, and then opened again by the fixture's own environment.
    for (name, line, says) in [
        ("path", "PATH=/usr/bin", "PATH holds /usr/bin"),
        ("home", "HOME=/nonexistent/home", "HOME is "),
        (
            "sockets",
            "XDG_RUNTIME_DIR=/run/user/0",
            "XDG_RUNTIME_DIR is ",
        ),
        (
            "state",
            "WS_STATE_DIR=/nonexistent/state",
            "WS_STATE_DIR is ",
        ),
        (
            "zoxide",
            "_ZO_DATA_DIR=/nonexistent/zoxide",
            "_ZO_DATA_DIR is ",
        ),
    ] {
        let why = refused(
            name,
            &|world| {
                isolated(world);
                world.write("env", &format!("{line}\n"));
            },
            &["open", "--names"],
        );
        assert!(why.contains(says), "{name}: {why}");
    }
    // Every form of the command, a forwarded one included, and the Python asked directly.
    for args in [
        &["open"][..],
        &["open", "alpha", "--cd"],
        &["open", "--preview", "x"],
        &["resume", "--list"],
    ] {
        refused("forms", &|world| world.project("home/projects/a"), args);
    }
    let Some(python) = python() else { return };
    let world = World::build("open-guard", "python", &|world| {
        world.project("home/projects/a")
    });
    for attempt in [
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.python(&python, "zsh", &["open", "--list"])
        })),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.python_code(&python, "print(1)", &[])
        })),
    ] {
        assert!(
            attempt.is_err(),
            "the Python was started from a world that is not closed off"
        );
    }
    // And a command that is no workspace command is not held to this: the harness's other
    // cases keep the machine's PATH where they need it.
    let world = World::build("open-guard", "other", &|_| {});
    assert_eq!(world.binary_alone("zsh", &["--version"]).code, 0);
}

// --- what a listing and a preview ask, and that they start nothing else --------------------

fn a_project_with_everything(world: &World) {
    isolated(world);
    world.project("home/projects/main");
    for tool in ["hc", "zellij", "ws-test-editor", "nvim", "cargo", "fzf"] {
        world.stand_in(tool);
    }
    world.write("fake/hc.stdout", "{\"terminals\": []}\n");
    world.write(
        "cfg/projects.toml",
        "editor = \"ws-test-editor\"\n\n[project.\"~/projects/main\"]\nstartup = { editor = \"nvim .\", run = [\"cargo\", \"run\"] }\n",
    );
    world.write(
        "fake/mise.rules",
        "tasks ls --local --json\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
    );
    world.write(
        "fake/local.json",
        "[{\"name\": \"deploy\", \"description\": \"would change things\"}]\n",
    );
    world.write("env", "WSFAKE_RECORD_CWD=1\n");
}

/// A preview shows a project's startup commands and tasks and runs none of them: the only
/// programs started are the questions (what holds workspaces and which are live, and
/// mise's listing of the project's tasks, asked in the project with no colour), each with
/// exactly these words.
#[test]
fn a_preview_asks_its_questions_and_starts_nothing_else() {
    for (mux, question) in [
        ("hc", "ls\t--json"),
        ("zellij", "list-sessions\t--no-formatting"),
    ] {
        let world = World::build("open-preview-asks", mux, &a_project_with_everything);
        let seen = world.binary_alone_with(
            "zsh",
            &["open", "--preview", "../../projects/main"],
            &[("WS_MUX", mux)],
        );
        assert_eq!(seen.code, 0, "{seen:#?}");
        // (Nothing holds workspaces on Windows: there it asks mise alone.)
        let mut started = if cfg!(windows) {
            vec!["mise"]
        } else {
            vec![mux, "mise"]
        };
        started.sort();
        assert_eq!(
            seen.calls.keys().map(String::as_str).collect::<Vec<_>>(),
            started,
            "{mux}: {:#?}",
            seen.calls
        );
        if cfg!(unix) {
            let asked = &seen.calls[mux];
            assert!(
                asked.lines().count() == 1 && asked.starts_with(question),
                "{asked:?}"
            );
        }
        let mise = &seen.calls["mise"];
        assert_eq!(mise.lines().count(), 1, "{mise:?}");
        assert!(
            mise.replace('\\', "/").starts_with(
                "tasks\tls\t--local\t--json\tNO_COLOR=1\tcwd=<ROOT>/home/projects/main"
            ),
            "{mise:?}"
        );
        assert!(
            seen.out
                .contains("  deploy           would change things\n"),
            "{}",
            seen.out
        );
        if mux == "zellij" && cfg!(unix) {
            assert!(
                seen.out.contains("  editor: nvim .\n  run: cargo run\n"),
                "{}",
                seen.out
            );
        }
    }
    // A listing asks zoxide for what it remembers and the holder for what is live, and
    // mise nothing.
    let world = World::build("open-list-asks", "rust", &a_project_with_everything);
    let seen = world.binary_alone("zsh", &["open", "--list"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert_eq!(
        seen.calls.keys().map(String::as_str).collect::<Vec<_>>(),
        if cfg!(windows) {
            vec!["zoxide"]
        } else {
            vec!["hc", "zoxide"]
        }
    );
    assert!(
        seen.calls["zoxide"].starts_with("query\t--list\t--score\t"),
        "{:?}",
        seen.calls["zoxide"]
    );
    assert_eq!(seen.calls["zoxide"].lines().count(), 1);
}

/// A holder that does not answer is waited for no longer than its limit, and a mise that
/// does not answer no longer than its own; the listing and the preview then go on without.
#[test]
fn a_tool_that_does_not_answer_is_not_waited_for_for_ever() {
    let slow = |world: &World| {
        a_project_with_everything(world);
        world.write("fake/hc.rules", "ls\thc.stdout\t0\t\t4000\n");
        world.write(
            "fake/mise.rules",
            "tasks ls --local --json\tlocal.json\t0\t\t4000\ntasks ls\ttasks.json\t0\n",
        );
        world.write(
            "fake/hc.stdout",
            "{\"terminals\": [{\"name\": \"main\"}]}\n",
        );
    };
    let world = World::build("open-slow", "rust", &slow);
    let started = std::time::Instant::now();
    let seen = world.binary_alone_with(
        "zsh",
        &["open", "--preview", "../../projects/main"],
        &[
            ("WS_DEBUG_MUX_LIMIT_MS", "200"),
            ("WS_DEBUG_TASKS_LIMIT_MS", "200"),
        ],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(seen.out.contains("(none yet: create)"), "{}", seen.out);
    assert!(!seen.out.contains("mise tasks"), "{}", seen.out);
}

/// A binary older than the release this checkout pins does not read this host's workspace
/// data for a listing or a preview; what it forwards it still forwards.
#[test]
fn an_older_binary_than_the_pin_refuses_the_three_forms_and_still_forwards_the_rest() {
    let pinned = |world: &World| {
        some_projects(world);
        world.write(
            "home/.config/mise/config.toml",
            "[tools]\n\"github:ArrushC/workstation\" = { version = \"999.0.0\", version_prefix = \"ws-v\" }\n",
        );
    };
    let release = [("WS_ASSUME_RELEASE", "1")];
    for argv in [
        &["open", "--list"][..],
        &["open", "--names"],
        &["open", "--preview", "../../projects/alpha"],
    ] {
        let world = World::build("open-pin", "rust", &pinned);
        let seen = world.binary_alone_with("zsh", argv, &release);
        assert_eq!(seen.code, 1, "{argv:?}: {seen:#?}");
        assert!(
            seen.err
                .contains("is older than this checkout's pin 999.0.0"),
            "{}",
            seen.err
        );
        assert_eq!(seen.out, "");
        assert!(seen.calls.is_empty(), "{argv:?}: {:?}", seen.calls);
    }
    let world = World::build("open-pin", "forwarded", &pinned);
    let seen = world.binary_alone_with("zsh", &["open", "alpha", "--cd"], &release);
    assert_eq!(seen.code, 97, "{seen:#?}");
    assert!(seen.calls["python-trap"].contains("\topen\talpha\t--cd"));
}

// --- session identity, where both name the same paths --------------------------------------

/// Projects of every shape the name is made from.
fn shapes(world: &World) {
    isolated(world);
    for path in [
        "home/projects/app",
        "home/projects/group/app",
        "home/projects/with space",
        "home/projects/caf\u{e9} na\u{ef}ve",
        "home/projects/..weird--name!!",
        "home/projects/a-label-that-is-longer-than-twenty-four-characters",
        "home/projects/UPPER.Case_x",
        "home/projects/main",
    ] {
        world.project(path);
    }
    world.write(
        "home/projects/app/.git/HEAD",
        "0123456789abcdef0123456789abcdef01234567\n",
    );
    // Two linked worktrees of `main`: one that shares no name with it, one named as it is.
    for (name, at) in [
        ("fix", "home/projects/main-fix"),
        ("main", "elsewhere/main"),
    ] {
        world.write(
            &format!("{at}/.git"),
            &format!(
                "gitdir: {}\n",
                world
                    .root
                    .join(format!("home/projects/main/.git/worktrees/{name}"))
                    .display()
            ),
        );
        world.write(
            &format!("home/projects/main/.git/worktrees/{name}/gitdir"),
            &format!("{}\n", world.root.join(format!("{at}/.git")).display()),
        );
        world.write(
            &format!("home/projects/main/.git/worktrees/{name}/HEAD"),
            "ref: refs/heads/topic\n",
        );
    }
    // A root reached through a link: the name is of where it leads.
    #[cfg(unix)]
    {
        world.project("real/linked-project");
        std::os::unix::fs::symlink(world.root.join("real"), world.root.join("home/through"))
            .unwrap();
        world.write(
            "cfg/projects.toml",
            &format!(
                "roots = [\"~/projects\", \"{}\"]\n",
                world.root.join("home/through").display()
            ),
        );
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        world.root.join("nowhere/at all"),
        world.root.join("home/dangling"),
    )
    .unwrap();
    world.stand_in("hc");
    world.write("fake/hc.stdout", "{\"terminals\": []}\n");
}

/// The Python and the Rust, in one world: both only read it, one after the other, and the
/// whole listing (every session name with its digits, every label, the order) is the same
/// text. The world is as it was afterwards.
#[test]
fn the_python_and_the_rust_give_the_same_paths_the_same_names() {
    let Some(python) = python() else { return };
    let world = World::build("open-identity", "both", &shapes);
    let before = world.binary_alone("zsh", &["--version"]).state;
    for form in ["--list", "--names"] {
        let theirs = world.python(&python, "zsh", &["open", form]);
        let ours = world.binary_alone("zsh", &["open", form]);
        assert_eq!(theirs.code, 0, "{theirs:#?}");
        assert!(!ours.calls.contains_key("python-trap"));
        assert_eq!(
            (ours.code, &ours.out, &ours.err),
            (0, &theirs.out, &theirs.err),
            "{form}"
        );
        // (Nine everywhere, and on Unix the one reached through a link. The directory
        // whose name begins with a dot is not found by looking under a root, here or by
        // the Python: it is asked about by path below.)
        assert!(
            theirs.out.lines().count() >= if cfg!(unix) { 10 } else { 9 },
            "{}",
            theirs.out
        );
        assert_eq!(ours.state, before, "{form}: something was written");
    }
    // And each name, asked of the Python's own function for each path: the label it is
    // given, the digits, and what herdr-core is told.
    let code = "import sys, json; sys.path.insert(0, sys.argv[1])\n\
                from pathlib import Path\n\
                from wslib import workspace\n\
                out = []\n\
                for p in sys.argv[2:]:\n\
                \x20   proj = workspace.describe(workspace.toplevel(Path(p)) or Path(p))\n\
                \x20   out.append([proj.label, proj.session, workspace.hc_name(proj.session), proj.branch])\n\
                print(json.dumps(out))\n";
    let mut paths: Vec<PathBuf> = [
        "home/projects/app",
        "home/projects/group/app",
        "home/projects/with space",
        "home/projects/caf\u{e9} na\u{ef}ve",
        "home/projects/..weird--name!!",
        "home/projects/a-label-that-is-longer-than-twenty-four-characters",
        "home/projects/UPPER.Case_x",
        "home/projects/main",
        "home/projects/main-fix",
        "elsewhere/main",
        "home/projects/app/does/not/exist",
        "nowhere",
    ]
    .iter()
    .map(|path| world.root.join(path))
    .collect();
    if cfg!(unix) {
        paths.push(world.root.join("home/through/linked-project"));
        // A link that leads nowhere is followed all the same, as the Python follows it:
        // the name is of where it points, and of what is asked for beyond it.
        for path in ["home/dangling", "home/dangling/x", "home/dangling/.."] {
            paths.push(world.root.join(path));
        }
    }
    let asked: Vec<String> = paths
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
    let theirs = world.python_code(&python, code, &asked);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    // (`python_code` puts `<ROOT>` for the world's path in what it prints: no path is
    // printed here, only names.)
    let theirs: Vec<Vec<String>> = serde_json::from_str(&theirs.out).unwrap();
    assert_eq!(theirs.len(), paths.len());
    for (path, theirs) in paths.iter().zip(&theirs) {
        let project = match discover::toplevel_of_any(path) {
            Some(top) => discover::describe(top),
            None => discover::describe(path.clone()),
        };
        let session = identity::of(&project).unwrap();
        let ours = [
            project.label().to_string_lossy().into_owned(),
            session.clone(),
            identity::hc_name(&session),
            project.branch.clone(),
        ];
        assert_eq!(&ours[..], &theirs[..], "{}", path.display());
        // The shape that is the contract: a cleaned label of at most 24, `-`, six digits.
        let (label, digits) = session.rsplit_once('-').unwrap();
        assert!(
            label.chars().count() <= 24 && !label.is_empty(),
            "{session}"
        );
        assert!(
            digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit()),
            "{session}"
        );
    }
    // Two directories of one name are two workspaces; a worktree named as its main one too.
    assert_ne!(theirs[0][1], theirs[1][1]);
    assert_ne!(theirs[7][1], theirs[9][1]);
    assert_eq!(
        (theirs[8][0].as_str(), theirs[9][0].as_str()),
        ("main-main-fix", "main")
    );
}

/// A name that is not UTF-8 (Unix): the digits are of the path's own bytes, which is what
/// the Python hashes (it holds such a name with its bytes escaped and writes them back).
/// The Python cannot print such a label, so it is asked for the name alone.
#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_named_from_its_own_bytes() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let Some(python) = python() else { return };
    let world = World::build("open-identity", "bytes", &isolated);
    let odd = OsString::from_vec(b"caf\xe9-latin1".to_vec());
    let dir = world.root.join("home/projects").join(&odd);
    if std::fs::create_dir_all(dir.join(".git")).is_err() {
        eprintln!("skipped: this filesystem does not take a name that is not UTF-8");
        return;
    }
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let code = "import sys, os; sys.path.insert(0, sys.argv[1])\n\
                from pathlib import Path\n\
                from wslib import workspace\n\
                root = Path(sys.argv[2])\n\
                (name,) = [n for n in os.listdir(root) if n.startswith('caf')]\n\
                print(workspace.describe(root / name).session)\n";
    let parent = world.root.join("home/projects").display().to_string();
    let theirs = world.python_code(&python, code, &[&parent]);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let ours = identity::of(&discover::describe(dir.clone())).unwrap();
    assert_eq!(ours, theirs.out.trim());
    // (The byte that is no character is one `-`, and the `-` after it is kept.)
    assert!(ours.starts_with("caf--latin1-"), "{ours}");
    // The digits are of those bytes and no others.
    use sha2::Digest;
    let digest = sha2::Sha256::digest(dir.as_os_str().as_bytes());
    assert!(ours.ends_with(&format!(
        "{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2]
    )));
    // And the listing names it, with the label's bytes as they are, where the Python's
    // listing stops (it cannot print the label).
    let seen = world.binary_alone("zsh", &["open", "--list"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(seen.out.contains(&ours), "{}", seen.out);
    // The path and the label are written as the filesystem has them, byte for byte.
    for form in ["--list", "--names"] {
        let out = world.command("zsh", &["open", form]).output().unwrap();
        assert!(
            out.stdout.windows(odd.len()).any(|w| w == odd.as_bytes()),
            "{form}: {:?}",
            out.stdout
        );
    }
}

/// The path a session name's digits are made from is the one Python's `os.path.realpath`
/// gives, whatever links are on the way: links that lead somewhere, nowhere, to each
/// other, round in a circle; parts that are not there before and after them; `..` that
/// climbs back over a link.
#[cfg(unix)]
#[test]
fn a_path_is_resolved_as_pythons_realpath_resolves_it() {
    use std::os::unix::fs::symlink;
    let Some(python) = python() else { return };
    let world = World::build("open-realpath", "both", &isolated);
    let root = world.root.join("links");
    std::fs::create_dir_all(root.join("real/sub/deep")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    std::fs::write(root.join("real/file"), "").unwrap();
    for (link, target) in [
        ("dir", "real"),
        ("abs", root.join("real/sub").to_str().unwrap()),
        ("dangling", "missing/target"),
        ("dangling-abs", root.join("nowhere").to_str().unwrap()),
        ("to-dangling", "dangling"),
        ("dotdot", "missing/../dir"),
        ("up", "real/sub/.."),
        ("a", "b"),
        ("b", "a"),
        ("self", "self"),
        ("c1", "c2"),
        ("c2", "c3"),
        ("c3", "c1"),
        ("into-loop", "a/x"),
        ("to-file", "real/file"),
        ("real/sub/back", "../../other"),
        ("chain0", "chain1"),
        ("chain1", "chain2"),
        ("chain2", "real/sub"),
        ("untidy", "real//sub/"),
        (
            "abs-up",
            root.join("real/sub/../../other").to_str().unwrap(),
        ),
    ] {
        symlink(target, root.join(link)).unwrap();
    }
    let asked: Vec<String> = [
        "real",
        "real/sub/deep",
        "dir",
        "dir/sub",
        "dir/sub/deep/..",
        "dir/missing/x",
        "abs",
        "abs/deep",
        "dangling",
        "dangling/x",
        "dangling/..",
        "dangling/./y/",
        "dangling-abs/x",
        "to-dangling",
        "to-dangling/z",
        "dotdot",
        "dotdot/sub",
        "up",
        "up/sub",
        "a",
        "b",
        "a/x",
        "self",
        "self/x",
        "c1",
        "c2",
        "c3",
        "c1/..",
        "into-loop",
        "into-loop/y",
        "to-file",
        "to-file/x",
        "real/sub/back",
        "real/sub/back/..",
        "dir/sub/back/x",
        "chain0",
        "chain0/deep",
        "chain0/../file",
        "nothing",
        "nothing/../dir/sub",
        "nothing/../../links/dir",
        "missing/a/../b",
        "dir//sub/./deep",
        "dir/../dir/../real",
        "../links/dir",
        "real/sub/../../other/../dir/sub",
        "untidy",
        "untidy/deep",
        "abs-up",
        "abs-up/../dir/sub",
    ]
    .iter()
    .map(|path| root.join(path).display().to_string())
    .collect();
    let code =
        "import os, sys, json\nprint(json.dumps([os.path.realpath(p) for p in sys.argv[2:]]))\n";
    let words: Vec<&str> = asked.iter().map(String::as_str).collect();
    let theirs = world.python_code(&python, code, &words);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let theirs: Vec<String> = serde_json::from_str(&theirs.out).unwrap();
    assert_eq!(theirs.len(), asked.len());
    for (path, theirs) in asked.iter().zip(&theirs) {
        let ours = world.normalise(
            &discover::resolve_loosely(Path::new(path))
                .display()
                .to_string(),
        );
        assert_eq!(&ours, theirs, "{path}");
    }
    // The table is of different answers, not of one: links were followed and loops kept.
    let distinct: std::collections::BTreeSet<&String> = theirs.iter().collect();
    assert!(distinct.len() > 25, "{distinct:?}");
}

// --- argument resolution -------------------------------------------------------------------

/// A word resolved by the Rust and by the Python's `resolve`, over the same projects: an
/// exact label, a directory name, a session name in any case, a part of a label or of a
/// path, a word several match, a path, a path inside a project, what zoxide makes of it,
/// and nothing.
#[test]
fn a_word_resolves_to_what_the_python_resolves_it_to() {
    let Some(python) = python() else { return };
    let setup = |world: &World| {
        shapes(world);
        std::fs::create_dir_all(world.root.join("home/projects/app/src")).unwrap();
        std::fs::create_dir_all(world.root.join("plain/dir")).unwrap();
        world.write("marked/dir/Cargo.toml", "[package]\n");
        // zoxide answers one word with a directory inside a project, and nothing else.
        world.write(
            "fake/zoxide.rules",
            "query -- deepword\tzoxide.hit\t0\nquery --list\t\t0\nquery --\t\t1\n",
        );
        world.write(
            "fake/zoxide.hit",
            &format!("{}\n", world.root.join("home/projects/app/src").display()),
        );
    };
    let world = World::build("open-resolve", "both", &setup);
    let root = |path: &str| world.root.join(path).display().to_string();
    let session_of_app =
        identity::session_name(&world.root.join("home/projects/app"), OsStr::new("app")).unwrap();
    let asked = vec![
        "main".to_string(),
        "MAIN".to_string(),
        "main-fix".to_string(),
        "main-main-fix".to_string(),
        "app".to_string(),
        session_of_app.to_uppercase(),
        "with space".to_string(),
        "weird".to_string(),
        "label-that-is-longer".to_string(),
        "caf".to_string(),
        "group".to_string(),
        "a".to_string(),
        "zzz-nothing".to_string(),
        "deepword".to_string(),
        root("home/projects/app"),
        root("home/projects/app/src"),
        root("plain/dir"),
        root("marked/dir"),
        root("nowhere/at/all"),
        "~/projects/main".to_string(),
        "~/projects".to_string(),
        "~nobody".to_string(),
    ];
    let code = "import sys, json; sys.path.insert(0, sys.argv[1])\n\
                from wslib import workspace\n\
                projects = workspace.discover()\n\
                out = []\n\
                for word in sys.argv[2:]:\n\
                \x20   one, among = workspace.resolve(word, projects)\n\
                \x20   out.append(['one', str(one.path), one.label] if one else ['among', sorted(str(p.path) for p in among)])\n\
                print(json.dumps(out))\n";
    let words: Vec<&str> = asked.iter().map(String::as_str).collect();
    let theirs = world.python_code(&python, code, &words);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let theirs: Vec<serde_json::Value> = serde_json::from_str(&theirs.out).unwrap();

    // The same projects for the Rust, described from the same directories (this process
    // has another home and PATH than the world: the home and zoxide are handed in).
    let listed = world.binary_alone("zsh", &["open", "--list"]);
    let projects: Vec<Named> = listed
        .out
        .lines()
        .map(|line| {
            // (Two columns of fixed width, then the path: `~/…` under the home.)
            let path = line[62..]
                .trim()
                .replace(worlds::ROOT, &world.root.display().to_string());
            let real = if let Some(rest) = path.strip_prefix("~/") {
                // (Part by part: the listing writes `/` on every system.)
                rest.split('/').fold(world.home(), |at, part| at.join(part))
            } else {
                PathBuf::from(&path)
            };
            let project = discover::describe(real);
            let session = identity::of(&project).unwrap();
            Named { project, session }
        })
        .collect();
    assert!(projects.len() >= if cfg!(unix) { 10 } else { 9 });
    let home = world.home();
    let expand = |word: &str| match word.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if word == "~" => home.clone(),
        None => PathBuf::from(word),
    };
    let hit = world
        .root
        .join("home/projects/app/src")
        .display()
        .to_string();
    let zoxide = |word: &str| (word == "deepword").then(|| format!("{hit}\n"));
    for (word, theirs) in asked.iter().zip(&theirs) {
        let shown = |path: &Path| world.normalise(&path.display().to_string());
        let ours = match open::resolve_with(word, &projects, &expand, &zoxide) {
            Resolved::One(project) => serde_json::json!([
                "one",
                shown(&project.path),
                project.label().to_string_lossy()
            ]),
            Resolved::Among(many) => {
                let mut paths: Vec<String> = many.iter().map(|p| shown(&p.path)).collect();
                paths.sort();
                serde_json::json!(["among", paths])
            }
        };
        assert_eq!(&ours, theirs, "{word:?}");
    }
    // What the table must have shown, so that it is not a table of nothings.
    let kinds: Vec<&str> = theirs.iter().map(|r| r[0].as_str().unwrap()).collect();
    assert!(
        kinds.iter().filter(|k| **k == "one").count() >= 10,
        "{kinds:?}"
    );
    assert!(
        theirs
            .iter()
            .any(|r| r[0] == "among" && r[1].as_array().unwrap().len() > 1)
    );
    assert!(
        theirs
            .iter()
            .any(|r| r[0] == "among" && r[1].as_array().unwrap().is_empty())
    );
}

// --- the preview a Python picker asks this binary for --------------------------------------

/// While both exist, `ws open` with no project is the Python's picker, and the preview it
/// shows for a row is a call back into the program that started it: this binary, which
/// answers `open --preview <path>` itself. What that prints for the row chosen is what the
/// Python prints for it when the Python is alone. (The pick is then opened by the Python,
/// in a world where nothing holds workspaces: it writes its registry entry there and hands
/// back a directory. That is the Python's `open`, unchanged, and not what is held here.)
#[test]
fn a_python_picker_is_given_the_rusts_preview_and_it_is_the_pythons() {
    let Some(python) = python() else { return };
    let setup = |world: &World| {
        isolated(world);
        world.project("home/projects/main");
        world.project("home/projects/other");
        world.write(
            "home/projects/main/.git/HEAD",
            "ref: refs/heads/feature/x\n",
        );
        world.write(
            "fake/mise.rules",
            "tasks ls --local --json\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
        );
        world.write(
            "fake/local.json",
            "[{\"name\": \"build\", \"description\": \"compile it\"}]\n",
        );
        world.write("cfg/projects.toml", "editor = \"hx\"\n");
        world.person(&["main"], "");
    };
    let digits = |text: &str| -> String {
        // `main-<six digits>`: the two worlds are two paths.
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("main-") {
            out.push_str(&rest[..at + 5]);
            let tail = &rest[at + 5..];
            let n = tail
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .count()
                .min(6);
            out.push_str(if n == 6 { "<digits>" } else { &tail[..n] });
            rest = &tail[n..];
        }
        out + rest
    };
    let alone = World::build("open-picker", "python", &setup).python(&python, "zsh", &["open"]);
    // Through the binary the Python is started by the binary, on pipes. It is told a person
    // is there as `World::python` tells it (the harness's own three lines), by being
    // started from a script beside `ws.py` that says so and then runs the same `cli.main`.
    let through = World::build("open-picker", "binary", &|world: &World| {
        setup(world);
        world.write(
            "home/.config/mise/scripts/ws/at_a_terminal.py",
            "import os, sys\nsys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))\n\
             from wslib import core, cli\ncore.interactive = lambda: True\nsys.exit(cli.main(sys.argv[1:]))\n",
        );
        world.write(
            "env",
            "WS_FORWARD_SCRIPT=<ROOT>/home/.config/mise/scripts/ws/at_a_terminal.py\n",
        );
    });
    let through = through.binary(&python, "zsh", &["open"]);
    let key = "fzf (preview of the pick)";
    assert!(
        alone.calls.contains_key(key) && through.calls.contains_key(key),
        "alone: {alone:#?}\nthrough: {through:#?}"
    );
    let (theirs, ours) = (digits(&alone.calls[key]), digits(&through.calls[key]));
    assert!(
        theirs.contains("branch:  feature/x") && theirs.contains("  build            compile it"),
        "{theirs}"
    );
    assert!(theirs.contains("editor: hx"), "{theirs}");
    assert_eq!(ours, theirs);
    // The command the picker was given for previews names this binary, not an interpreter.
    let asked = &through.calls["fzf"];
    assert!(
        asked.contains(&format!("{} open --preview {{1}}", worlds::WS))
            || asked.contains("open --preview {1}"),
        "{asked}"
    );
    assert!(!asked.contains("ws.py open --preview"), "{asked}");
    assert!(
        alone.calls["fzf"].contains("ws.py open --preview {1}"),
        "{}",
        alone.calls["fzf"]
    );
    // And the rest of what a person saw is the same from both.
    assert_eq!(
        (through.code, digits(&through.out)),
        (alone.code, digits(&alone.out))
    );
}

// --- malformed input the two answer differently (each stated in the evidence) --------------

/// Input no tool writes, where the Python stops with an error of its own (a traceback) or
/// prints Python's own spelling of a value. The Rust answers; what it answers is fixed
/// here so that it is a decision and not an accident.
#[test]
fn malformed_input_is_answered_and_not_a_crash() {
    // herdr-core's `terminals` is a number (the Python: TypeError): no live workspaces.
    let world = World::build("open-odd", "hc", &|world| {
        some_projects(world);
        world.write("fake/hc.stdout", "{\"terminals\": 5}\n");
    });
    let seen = world.binary_alone_with("zsh", &["open", "--list"], &[("WS_MUX", "hc")]);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{seen:#?}");
    assert_eq!(seen.out.lines().count(), 2);
    assert!(
        seen.out
            .lines()
            .all(|line| line.starts_with("none yet: create"))
    );

    // The registry's entry for a project is not a table, and its time is not text (the
    // Python: AttributeError, TypeError): that project counts as never opened.
    let world = World::build("open-odd", "registry", &|world| {
        some_projects(world);
        let alpha =
            identity::session_name(&world.root.join("home/projects/alpha"), OsStr::new("alpha"))
                .unwrap();
        let beta =
            identity::session_name(&world.root.join("home/projects/beta"), OsStr::new("beta"))
                .unwrap();
        world.write(
            "state/workspaces.json",
            &format!("{{\"workspaces\": {{\"{alpha}\": \"not a table\", \"{beta}\": {{\"opened\": 5}}}}}}\n"),
        );
    });
    let before = world.binary_alone("zsh", &["--version"]).state;
    let seen = world.binary_alone_with("zsh", &["open", "--names"], &[("WS_MUX", "none")]);
    // (The second entry names no path, which is the directory this is run from, the
    // checkout: it is listed, as the Python lists it. Both entries are in the registry
    // with no time that can be read, so they come first, in the order they were found.)
    assert_eq!(
        (seen.code, seen.out.as_str(), seen.err.as_str()),
        (0, "alpha\nbeta\nmise\n", ""),
        "{seen:#?}"
    );
    assert_eq!(seen.state, before, "the registry was touched");

    // A task whose description is a list is shown as JSON writes it (the Python: as Python
    // writes a list); mise's answer being a number is no tasks (the Python: TypeError).
    for (answer, want) in [
        (
            "[{\"name\": \"x\", \"description\": [\"a\", \"b\"]}]\n",
            Some("  x                [\"a\",\"b\"]\n"),
        ),
        ("5\n", None),
    ] {
        let world = World::build("open-odd", "tasks", &|world| {
            a_project_with_everything(world);
            world.write("fake/local.json", answer);
        });
        let seen = world.binary_alone_with(
            "zsh",
            &["open", "--preview", "../../projects/main"],
            &[("WS_MUX", "none")],
        );
        assert_eq!(seen.code, 0, "{seen:#?}");
        match want {
            Some(line) => assert!(seen.out.contains(line), "{}", seen.out),
            None => assert!(!seen.out.contains("mise tasks"), "{}", seen.out),
        }
    }

    // A startup command that is not a command line (a quote never closed; the Python:
    // ValueError): the preview says so beside its pane and goes on.
    let world = World::build("open-odd", "startup", &|world| {
        a_project_with_everything(world);
        world.write(
            "cfg/projects.toml",
            "[project.\"~/projects/main\"]\nstartup = { editor = \"nvim 'unclosed\", run = \"cargo run\" }\n",
        );
    });
    let seen = world.binary_alone_with(
        "zsh",
        &["open", "--preview", "../../projects/main"],
        &[("WS_MUX", "zellij")],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    // (zellij's startup panes: shown only where zellij can hold a workspace, so not on
    // Windows.)
    if cfg!(unix) {
        assert!(
            seen.out.contains(
                "  editor: (not a command line: No closing quotation)\n  run: cargo run\n"
            ),
            "{}",
            seen.out
        );
    }

    // A preview of a directory that is not there: named, with no tasks. (On Windows the
    // Python stops with a traceback here: mise cannot be started in such a directory, and
    // there that is an error it does not catch. On Unix the two agree, which the
    // differential case `open-ro-preview-not-there` holds.)
    let world = World::build("open-odd", "nowhere", &a_project_with_everything);
    let seen = world.binary_alone_with(
        "zsh",
        &["open", "--preview", "../../nowhere/at all"],
        &[("WS_MUX", "none")],
    );
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{seen:#?}");
    assert!(seen.out.contains("\nsession: at-all-"), "{}", seen.out);
    assert!(!seen.out.contains("mise tasks"), "{}", seen.out);
}

// --- a startup command's words --------------------------------------------------------------

/// A command line split as Python's `shlex.split` splits it, over a record of it.
#[test]
fn a_startup_command_is_split_as_pythons_shlex_splits_it() {
    let cases = record("shlex.json");
    assert!(cases.len() > 10000);
    let mut wrong = Vec::new();
    for case in &cases {
        let text = case[0].as_str().unwrap();
        let ours = match shlex::split(text) {
            Ok(words) => serde_json::json!(words),
            Err(why) => serde_json::json!(format!("error: {why}")),
        };
        if ours != case[1] {
            wrong.push(format!("{text:?}: {ours} and the Python {}", case[1]));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong, the first:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(15)].join("\n")
    );
}
