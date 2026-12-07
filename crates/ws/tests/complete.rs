//! `ws complete` as a program, in the cases the comparison with the Python
//! (`tests/phase2.rs`) cannot hold: inputs the Python answers with a traceback, variables
//! the comparison does not vary, and what must be true of every answer: no Python is
//! started, nothing is written, the exit status is 0, and stderr stays empty unless the
//! preferences themselves are unreadable.

#[path = "support/worlds.rs"]
mod worlds;

use worlds::{Seen, World};

fn nothing(_: &World) {}

fn complete(world: &World, words: &[&str]) -> Seen {
    let mut args = vec!["complete"];
    args.extend_from_slice(words);
    let seen = world.binary_alone("zsh", &args);
    assert_eq!(seen.code, 0, "{words:?}: {seen:#?}");
    assert!(
        !seen.calls.contains_key("python-trap"),
        "{words:?}: a Python was started"
    );
    seen
}

fn lines(seen: &Seen) -> Vec<&str> {
    seen.out.lines().collect()
}

/// Every command line a completer can send, for every subcommand and none: answered by the
/// binary alone, quietly, leaving the world as it was.
#[test]
fn no_completion_starts_a_python_writes_anything_or_complains() {
    let world = World::build("complete", "all", &|world: &World| {
        world.project("home/projects/alpha");
    });
    let before = world.binary_alone("zsh", &["--version"]).state;
    let commands = [
        "",
        "reconcile",
        "open",
        "apply",
        "help",
        "health",
        "actions",
        "edit",
        "diff",
        "status",
        "record",
        "update",
        "runs",
        "services",
        "debug",
        "bench",
        "resume",
        "backup",
        "baseline",
        "complete",
        "nosuch",
        "-h",
        "--help",
        "_preview",
    ];
    for command in commands {
        for rest in [&[][..], &[""], &["-"], &["--"], &["a"], &["x", "y", ""]] {
            let mut words = vec![command];
            words.extend_from_slice(rest);
            let seen = complete(&world, &words);
            assert_eq!(seen.err, "", "{words:?}");
            assert_eq!(seen.hand_back, "", "{words:?}");
            assert_eq!(seen.state, before, "{words:?} changed the world");
        }
    }
    let seen = complete(&world, &[]);
    assert_eq!(lines(&seen).len(), 17);
}

/// zoxide is asked once for project names, mise once for dotfile targets, and neither for
/// anything else.
#[test]
fn only_the_two_lookups_start_another_program() {
    let world = World::build("complete", "helpers", &nothing);
    let calls = |words: &[&str]| {
        let world = World::build("complete", "helpers-run", &nothing);
        let seen = complete(&world, words);
        (
            seen.calls.get("mise").map_or(0, |c| c.lines().count()),
            seen.calls.get("zoxide").map_or(0, |c| c.lines().count()),
        )
    };
    drop(world);
    assert_eq!(calls(&["open", ""]), (0, 1));
    assert_eq!(calls(&["resume", "a"]), (0, 1));
    assert_eq!(calls(&["edit", ""]), (1, 0));
    assert_eq!(calls(&["diff", "~/"]), (1, 0));
    for quiet in [
        &["re"][..],
        &["open", "--"],
        &["resume", "--"],
        &["edit", "--"],
        &["reconcile", ""],
        &["runs", ""],
        &["status", ""],
    ] {
        assert_eq!(calls(quiet), (0, 0), "{quiet:?}");
    }
}

/// A registry in a shape `ws open` never writes gives no projects from it and nothing on
/// stderr. (The Python stops with a traceback on these, so they are not in the comparison.)
#[test]
fn a_registry_of_the_wrong_shape_is_no_projects_and_no_error() {
    for (name, registry) in [
        ("list", "[1, 2, 3]\n"),
        ("workspaces-list", "{\"workspaces\": [\"a\"]}\n"),
        ("workspaces-string", "{\"workspaces\": \"x\"}\n"),
        (
            "entry-not-object",
            "{\"workspaces\": {\"a\": \"b\", \"c\": 3, \"d\": null}}\n",
        ),
        (
            "path-not-string",
            "{\"workspaces\": {\"a\": {\"path\": 7}}}\n",
        ),
        ("empty", ""),
        ("not-utf8", "\u{0}"),
    ] {
        let world = World::build("complete", name, &|world: &World| {
            world.project("home/projects/alpha");
            world.write("state/workspaces.json", registry);
        });
        let seen = complete(&world, &["open", ""]);
        assert_eq!(lines(&seen), ["alpha"], "{name}");
        assert_eq!(seen.err, "", "{name}");
    }
}

/// Preferences that cannot be read as TOML are said once, by file, and ignored: the
/// default root is used and the candidates still come.
#[test]
fn unreadable_preferences_are_said_and_ignored() {
    for (name, prefs) in [
        ("unclosed", &b"roots = [\n"[..]),
        ("not-utf8", b"roots = [\"\xff\"]\n"),
        ("duplicate-key", b"editor = \"a\"\neditor = \"b\"\n"),
    ] {
        let world = World::build("complete", name, &|world: &World| {
            world.project("home/projects/alpha");
            std::fs::write(world.root.join("cfg").join("projects.toml"), prefs).unwrap();
        });
        let seen = complete(&world, &["open", ""]);
        assert_eq!(lines(&seen), ["alpha"], "{name}");
        let line = seen.err.strip_suffix('\n').expect("one line");
        assert!(!line.contains('\n'), "{name}: {line:?}");
        assert!(
            line.starts_with("ws: ") && line.contains("projects.toml: "),
            "{name}: {line:?}"
        );
        assert!(line.ends_with(" (ignored)"), "{name}: {line:?}");
    }
    // Preferences of the wrong type for a key are not an error: the key is not used.
    let world = World::build("complete", "roots-string", &|world: &World| {
        world.project("home/projects/alpha");
        world.write("cfg/projects.toml", "roots = \"~/code\"\n");
    });
    let seen = complete(&world, &["open", ""]);
    assert_eq!((lines(&seen), seen.err.as_str()), (vec!["alpha"], ""));
}

/// `PROJECT_ROOT` names the root when the preferences name none; the preferences win.
#[test]
fn project_root_is_the_default_root_unless_the_preferences_name_roots() {
    let setup = |world: &World| {
        world.project("home/projects/default-root");
        world.project("other/from-env");
        world.project("home/code/from-prefs");
    };
    let world = World::build("complete", "project-root", &setup);
    let root = world.root.join("other").display().to_string();
    let seen =
        world.binary_alone_with("zsh", &["complete", "open", ""], &[("PROJECT_ROOT", &root)]);
    assert_eq!(lines(&seen), ["from-env"]);
    let seen = world.binary_alone_with("zsh", &["complete", "open", ""], &[("PROJECT_ROOT", "")]);
    assert_eq!(lines(&seen), ["default-root"]);
    world.write("cfg/projects.toml", "roots = [\"~/code\"]\n");
    let seen =
        world.binary_alone_with("zsh", &["complete", "open", ""], &[("PROJECT_ROOT", &root)]);
    assert_eq!(lines(&seen), ["from-prefs"]);
}

/// Without mise, or with a mise that answers something else, there are no dotfile targets
/// and nothing is printed at all: not even the empty line.
#[test]
fn dotfile_targets_need_mise_and_its_document() {
    for (name, status) in [
        ("not-json", "nope\n"),
        ("no-files", "{\"edits\": []}\n"),
        ("files-not-list", "{\"files\": {}}\n"),
        ("entry-not-object", "{\"files\": [\"~/.zshrc\"]}\n"),
        ("no-target", "{\"files\": [{\"source\": \"x\"}]}\n"),
        ("target-not-string", "{\"files\": [{\"target\": 3}]}\n"),
    ] {
        let world = World::build("complete", name, &|world: &World| {
            world.write("fake/status.json", status);
        });
        let seen = complete(&world, &["edit", ""]);
        assert_eq!((seen.out.as_str(), seen.err.as_str()), ("", ""), "{name}");
    }
    let world = World::build("complete", "empty-files", &|world: &World| {
        world.write("fake/status.json", "{\"files\": []}\n");
    });
    assert_eq!(complete(&world, &["edit", ""]).out, "\n");
    // No mise on PATH at all.
    let world = World::build("complete", "no-mise", &nothing);
    for tool in ["mise", "mise.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(tool));
    }
    let seen = world.binary_alone_with("zsh", &["complete", "edit", ""], &[("PATH", "")]);
    assert_eq!(
        (seen.code, seen.out.as_str(), seen.err.as_str()),
        (0, "", "")
    );
}

/// A zoxide that prints what it should not, exits badly or is not there costs its
/// candidates and nothing else.
#[test]
fn zoxide_is_optional() {
    let setup = |world: &World| {
        world.project("home/projects/alpha");
        world.project("far/beta");
    };
    let world = World::build("complete", "zoxide-odd", &setup);
    world.write(
        "fake/zoxide.stdout",
        &format!(
            "no-score-here\nnan {0}\n\n   \n1.5\n-3 {0}\n1e2 {0}\nx {0}\n",
            world.root.join("far").join("beta").display()
        ),
    );
    assert_eq!(lines(&complete(&world, &["open", ""])), ["alpha", "beta"]);
    let world = World::build("complete", "zoxide-gone", &setup);
    for tool in ["zoxide", "zoxide.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(tool));
    }
    let seen = world.binary_alone_with("zsh", &["complete", "open", ""], &[("PATH", "")]);
    assert_eq!((lines(&seen), seen.err.as_str()), (vec!["alpha"], ""));
}
