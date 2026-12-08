//! The catalogue's own guarantees, as tests of the Rust alone: what the Python's tests of
//! `catalog.py` held (by guarantee, named at each test), the folding of descriptions
//! against a record of Python's `textwrap`, and the inputs on which the Rust is
//! deliberately not the Python (each named in the stage 2.2 evidence).

use ws::palette::catalog::{Action, Catalogue, Places};
use ws::palette::wrap::wrap;

/// Some 13,000 foldings recorded from Python 3.14's `textwrap.wrap`: every description and
/// title in the real catalogue; random strings of words, hyphens, dashes, punctuation,
/// whitespace and non-ASCII letters; random strings of single ASCII characters weighted to
/// what the word-break rules name (the class a first corpus missed, found by the
/// independent review: `x-1-ab`); and the separators U+001C to U+001F. Each at two widths.
/// The record is Python's, never this code's: the script that writes it is in the stage
/// 2.2 evidence.
#[test]
fn descriptions_fold_as_pythons_textwrap_folds_them() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/phase2/wrap.json")).unwrap();
    let mut wrong = Vec::new();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() > 12000);
    for case in cases {
        let text = case[0].as_str().unwrap();
        let width = case[1].as_u64().unwrap() as usize;
        let want: Vec<&str> = case[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line.as_str().unwrap())
            .collect();
        let got = wrap(text, width);
        if got != want {
            wrong.push(format!(
                "{text:?} at {width}:\n  python: {want:?}\n  rust:   {got:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ, the first:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n")
    );
}

#[path = "support/worlds.rs"]
mod worlds;

use std::path::PathBuf;
use worlds::{Seen, World};

fn repo() -> PathBuf {
    worlds::repo()
}

fn real() -> Catalogue {
    Catalogue::parse(&std::fs::read_to_string(repo().join("scripts/ws/actions.toml")).unwrap())
        .unwrap()
}

fn by_id<'a>(catalogue: &'a Catalogue, id: &str) -> &'a Action {
    catalogue
        .actions
        .iter()
        .find(|action| action.id == id)
        .unwrap_or_else(|| panic!("no action {id}"))
}

// --- what the Python's tests of the catalogue held (test_palette.py, class Catalogue) -----

/// `test_loads_clean`: the real catalogue has no problem and a full set of actions.
#[test]
fn the_real_catalogue_loads_clean() {
    let catalogue = real();
    assert_eq!(catalogue.problems, Vec::<String>::new());
    assert!(catalogue.actions.len() > 30);
}

/// `test_ascii_only`: Windows PowerShell 5.1 consoles print the cheatsheet.
#[test]
fn the_real_catalogue_is_ascii() {
    let text = std::fs::read_to_string(repo().join("scripts/ws/actions.toml")).unwrap();
    let not: Vec<&str> = text.lines().filter(|line| !line.is_ascii()).collect();
    assert_eq!(not, Vec::<&str>::new());
}

/// `test_tasks_exist`: every task an action runs is a file in `tasks/` or a `[tasks]` key.
#[test]
fn every_task_an_action_runs_exists() {
    let mut defined: Vec<String> = std::fs::read_dir(repo().join("tasks"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    for file in ["config.toml", "config.linux.toml", "config.windows.toml"] {
        let doc: toml::Table = std::fs::read_to_string(repo().join(file))
            .unwrap()
            .parse()
            .unwrap();
        if let Some(tasks) = doc.get("tasks").and_then(|tasks| tasks.as_table()) {
            defined.extend(tasks.keys().cloned());
        }
    }
    for action in real()
        .actions
        .iter()
        .filter(|action| !action.task.is_empty())
    {
        assert!(
            defined.contains(&action.task),
            "{}: no task {}",
            action.id,
            action.task
        );
    }
}

/// `test_docs_exist`: every `doc = "file#heading"` names a heading that file has.
#[test]
fn every_doc_an_action_shows_exists() {
    for action in real()
        .actions
        .iter()
        .filter(|action| !action.doc.is_empty())
    {
        let (name, heading) = action.doc.split_once('#').unwrap_or((&action.doc, ""));
        let text = std::fs::read_to_string(repo().join(name)).unwrap();
        let found = text.lines().any(|line| {
            let title = line.trim_start_matches('#');
            title.len() < line.len()
                && title.starts_with(char::is_whitespace)
                && title.trim().to_lowercase() == heading.trim().to_lowercase()
        });
        assert!(found, "{}: no heading {heading:?} in {name}", action.id);
    }
}

/// `test_fixes_name_health_rows`: what an action says it repairs is a row of `tasks/health`.
#[test]
fn every_row_an_action_repairs_is_a_health_row() {
    let health = std::fs::read_to_string(repo().join("tasks/health")).unwrap();
    let mut rows = Vec::new();
    for kind in ["row_ok \"", "row_warn \"", "row_bad \"", "row_skip \""] {
        for (at, _) in health.match_indices(kind) {
            let rest = &health[at + kind.len()..];
            rows.push(rest[..rest.find('"').unwrap()].to_string());
        }
    }
    for action in &real().actions {
        for fix in &action.fixes {
            assert!(
                rows.contains(fix),
                "{} fixes {fix:?}, which tasks/health has no row for",
                action.id
            );
        }
    }
}

/// `test_search_by_intent`: the words a person would type find the action they mean.
#[test]
fn searching_by_intent_finds_the_action() {
    let catalogue = real();
    let for_zsh_on_linux: Vec<Action> = catalogue
        .actions
        .iter()
        .filter(|a| {
            (a.os.is_empty() || a.os.iter().any(|os| os == "linux"))
                && (a.shells.is_empty() || a.shells.iter().any(|shell| shell == "zsh"))
        })
        .cloned()
        .collect();
    for (word, want) in [
        ("python", "python-env-rebuild"),
        ("rebuild", "python-env-rebuild"),
        ("ssh", "fssh"),
        ("clipboard", "clip-get"),
        ("paste", "osc52"),
        ("update", "wsu-linux"),
        ("upgrade", "wsu-linux"),
        ("dotfiles", "reconcile"),
        ("merge", "reconcile"),
        ("workspace", "open"),
        ("worktree", "open"),
        ("recover", "backups"),
        ("fix", "health-fix"),
    ] {
        let found = catalogue.search(&for_zsh_on_linux, &[word.to_string()]);
        let ids: Vec<&str> = found.iter().map(|action| action.id.as_str()).collect();
        assert!(ids.contains(&want), "{word} -> {ids:?}");
    }
}

/// `test_os_and_shell_filters`.
#[test]
fn os_shell_and_tool_filters() {
    let catalogue = real();
    assert!(by_id(&catalogue, "wsu-linux").available("linux", "zsh"));
    assert!(!by_id(&catalogue, "wsu-linux").available("windows", "nu"));
    assert!(by_id(&catalogue, "wsu-windows").available("windows", "pwsh"));
    assert!(!by_id(&catalogue, "fzf-shell").available("linux", "nu"));
    let needs = Catalogue::parse(
        "[[action]]\nid = \"x\"\ntitle = \"x\"\nrequires = [\"no-such-command-ws\"]\ntext = [\"x\"]\n",
    )
    .unwrap();
    assert!(!needs.actions[0].available("linux", "zsh"));
    // An action for named shells is offered when the shell is not known.
    let shells_only = Catalogue::parse(
        "[[action]]\nid = \"x\"\ntitle = \"x\"\nshells = [\"zsh\"]\ntext = [\"x\"]\n",
    )
    .unwrap();
    assert!(shells_only.actions[0].available("linux", ""));
    assert!(!shells_only.actions[0].available("linux", "nu"));
}

/// `test_help_per_shell`.
#[test]
fn the_cheatsheet_is_per_os_and_shell() {
    let catalogue = real();
    let nu = catalogue.help_text("windows", "nu");
    assert!(nu.contains("nushell\\autoload"));
    assert!(nu.contains("ws update"));
    assert!(!nu.contains("zs [name]")); // zellij is Linux-only
    let bash = catalogue.help_text("linux", "bash");
    assert!(bash.contains("~/.bashrc.local"));
    assert!(!bash.contains("~/.zshrc.local"));
    for alias in [
        "ws edit",
        "ws diff",
        "ws apply",
        "ws record",
        "ws status",
        "ws update",
        "ws help",
        "ws reconcile",
        "ws open [project]",
    ] {
        assert!(
            bash.lines().any(|line| line
                .strip_prefix(&format!("  {alias}"))
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))),
            "{alias}"
        );
    }
}

// --- the model: order, placeholders, what an action runs -----------------------------------

/// Synonyms and groups are read in the file's order, not sorted: the search words of an
/// action list them as the file does.
#[test]
fn tables_keep_the_files_order() {
    let catalogue = Catalogue::parse(
        "[groups]\norder = [\"b\", \"a\"]\nzz = \"Z\"\nb = \"B\"\na = \"A\"\n\n[synonyms]\nzeta = [\"omega\"]\nalpha = [\"omega\", \"beta\"]\nmiddle = [\"omega\"]\n\n[[action]]\nid = \"x\"\ntitle = \"x\"\ngroup = \"a\"\nkeywords = [\"omega\"]\ntext = [\"x\"]\n",
    )
    .unwrap();
    let groups: Vec<&str> = catalogue.groups.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(groups, ["zz", "b", "a"]);
    let synonyms: Vec<&str> = catalogue
        .synonyms
        .iter()
        .map(|(word, _)| word.as_str())
        .collect();
    assert_eq!(synonyms, ["zeta", "alpha", "middle"]);
    assert_eq!(
        catalogue.search_words(&catalogue.actions[0]),
        ["omega", "zeta", "alpha", "beta", "middle"]
    );
}

#[test]
fn placeholders_are_filled_in_every_word() {
    let places = Places {
        home: "/h".to_string(),
        repo: "/h/.config/mise".to_string(),
        state: "/s".to_string(),
    };
    assert_eq!(
        places.fill("{home}/a {repo} {state} {arg} {other}", "x y"),
        "/h/a /h/.config/mise /s x y {other}"
    );
    let catalogue = Catalogue::parse(
        "[[action]]\nid = \"t\"\ntitle = \"t\"\ntask = \"deploy\"\ntask_args = [\"--to\", \"{home}/x\"]\n",
    )
    .unwrap();
    assert_eq!(
        catalogue.actions[0].argv(&places, ""),
        ["mise", "-C", "/h", "run", "deploy", "--to", "/h/x"]
    );
}

// --- deliberately not the Python (each named in the stage 2.2 evidence) --------------------

/// An entry the model cannot hold is refused by name and left out; the rest are kept. The
/// Python refuses such an entry too, with CPython's own words for a bad call
/// ("Action.__init__() got an unexpected keyword argument …"), or accepts a value of the
/// wrong type and fails later with a traceback.
#[test]
fn an_entry_the_model_cannot_hold_is_named_and_left_out() {
    let catalogue = Catalogue::parse(
        r#"[groups]
tasks = "Tasks"

[[action]]
id = "fine"
title = "Fine"
text = ["x"]

[[action]]
id = "typo"
title = "A field that is not one"
titel = "x"
colour = "red"
text = ["x"]

[[action]]
title = "No id"
text = ["x"]

[[action]]
id = "no-title"
text = ["x"]

[[action]]
id = "wrong-types"
title = 5
keywords = "one two"
wsh = "yes"
run = ["ok", 3]

[[action]]
id = 7
title = "An id that is not text"
text = ["x"]
"#,
    )
    .unwrap();
    let kept: Vec<&str> = catalogue
        .actions
        .iter()
        .map(|action| action.id.as_str())
        .collect();
    assert_eq!(kept, ["fine"]);
    assert_eq!(
        catalogue.problems,
        [
            "typo: unknown field `titel`",
            "typo: unknown field `colour`",
            "?: missing `id`",
            "no-title: missing `title`",
            "wrong-types: `title` must be text",
            "wrong-types: `keywords` must be a list of text",
            "wrong-types: `wsh` must be true or false",
            "wrong-types: `run` must be a list of text",
            "7: `id` must be text",
        ]
    );
}

/// A file that is not a catalogue at all is one line and no catalogue. (The Python stops
/// with a traceback on each of these.)
#[test]
fn a_file_that_is_not_a_catalogue_is_refused_whole() {
    for (text, part) in [
        ("[[action]\nid = 1\n", "at byte"),
        ("groups = 3\n", "[groups] must be a table"),
        (
            "[action]\nid = \"x\"\n",
            "[[action]] must be a list of tables",
        ),
        ("action = [1, 2]\n", "each [[action]] must be a table"),
        ("synonyms = []\n", "[synonyms] must be a table"),
        ("note = \"x\"\n", "[[note]] must be a list of tables"),
    ] {
        let why = Catalogue::parse(text).expect_err(text);
        assert!(why.contains(part), "{text:?}: {why}");
    }
}

/// A synonym or a group heading of the wrong type is named and left out; the catalogue is
/// still used. (The Python takes a synonym that is text as its letters, and fails on a
/// heading that is not text when the cheatsheet reaches it.)
#[test]
fn a_synonym_or_heading_of_the_wrong_type_is_named_and_left_out() {
    let catalogue = Catalogue::parse(
        "[groups]\norder = [\"main\"]\nmain = 3\nother = \"Other\"\n\n[synonyms]\nfix = \"repair\"\nok = [\"fine\"]\n\n[[action]]\nid = \"a\"\ntitle = \"fix it\"\ngroup = \"other\"\ntext = [\"x\"]\n",
    )
    .unwrap();
    assert_eq!(
        catalogue.problems,
        [
            "groups: `main` must be a heading (text)",
            "synonyms: `fix` must be a list of words"
        ]
    );
    assert_eq!(
        catalogue.groups,
        [("other".to_string(), "Other".to_string())]
    );
    assert_eq!(
        catalogue.synonyms,
        [("ok".to_string(), vec!["fine".to_string()])]
    );
    assert_eq!(catalogue.actions.len(), 1);
}

/// `[groups] order` that is not a list of names: the names that are there are used, and it
/// is said. (The Python reads text letter by letter, and ignores what is not a name.)
#[test]
fn an_order_of_the_wrong_shape_is_named_and_what_can_be_used_is() {
    let catalogue = Catalogue::parse("[groups]\norder = [\"g\", 5, \"h\"]\ng = \"G\"\n").unwrap();
    assert_eq!(catalogue.order, ["g", "h"]);
    assert_eq!(
        catalogue.problems,
        ["groups: `order` must be a list of group names"]
    );
    let catalogue = Catalogue::parse("[groups]\norder = \"gh\"\ng = \"G\"\n").unwrap();
    assert_eq!(catalogue.order, Vec::<String>::new());
    assert_eq!(
        catalogue.problems,
        ["groups: `order` must be a list of group names"]
    );
}

fn actions(world: &World, more: &[(&str, &str)]) -> Seen {
    let seen = world.binary_alone_with("zsh", &["actions", "--json"], more);
    assert!(
        !seen.calls.contains_key("python-trap"),
        "a Python was started"
    );
    seen
}

fn ids(seen: &Seen) -> Vec<String> {
    let document: serde_json::Value = serde_json::from_str(&seen.out).unwrap();
    document
        .as_array()
        .unwrap()
        .iter()
        .map(|action| action["id"].as_str().unwrap().to_string())
        .collect()
}

/// The command lines: a catalogue that cannot be read is one line on stderr and exit 1,
/// for `help` and for `actions`, and nothing on stdout.
#[test]
fn an_unreadable_catalogue_is_one_line_and_exit_1() {
    for (name, content) in [("not-toml", Some("[[action]\n")), ("absent", None)] {
        let world = World::build("catalog", name, &|world: &World| {
            let file = world.checkout().join("scripts/ws/actions.toml");
            match content {
                Some(text) => std::fs::write(&file, text).unwrap(),
                None => std::fs::remove_file(&file).unwrap(),
            }
        });
        for args in [&["help"][..], &["actions"], &["actions", "--json"]] {
            let seen = world.binary_alone("zsh", args);
            assert_eq!(
                (seen.code, seen.out.as_str()),
                (1, ""),
                "{name} {args:?}: {seen:#?}"
            );
            let line = seen.err.strip_suffix('\n').expect("one line");
            assert!(
                !line.contains('\n') && line.starts_with("ws: ") && line.contains("actions.toml: "),
                "{name} {args:?}: {line:?}"
            );
            assert!(!seen.calls.contains_key("mise"), "mise was asked for tasks");
        }
    }
}

/// `test_discovered_tasks`: a curated task is not listed twice, a hidden one not at all;
/// a project's task runs in its project, the checkout's from the home.
#[test]
fn discovered_tasks_are_listed_with_what_they_run() {
    let world = World::build("catalog", "discovered", &|world: &World| {
        world.project("home/proj");
        world.write("cwd", "home/proj");
        world.write(
            "fake/mise.rules",
            "tasks ls --json --local\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
        );
        world.write(
            "fake/tasks.json",
            "[{\"name\": \"python-env\", \"description\": \"curated already\", \"global\": true}, {\"name\": \"fmt\", \"description\": \"format\", \"global\": true}, {\"name\": \"secret\", \"hide\": true, \"global\": true}]\n",
        );
        world.write(
            "fake/local.json",
            "[{\"name\": \"build\", \"description\": \"Build it\", \"global\": false, \"source\": \"mise.toml\"}]\n",
        );
    });
    let seen = actions(&world, &[]);
    let document: serde_json::Value = serde_json::from_str(&seen.out).unwrap();
    let found: Vec<(&str, &str)> = document
        .as_array()
        .unwrap()
        .iter()
        .filter(|action| action["id"].as_str().unwrap().contains(':'))
        .map(|action| {
            (
                action["id"].as_str().unwrap(),
                action["runs"].as_str().unwrap(),
            )
        })
        .collect();
    let sep = std::path::MAIN_SEPARATOR;
    assert_eq!(
        found,
        [
            (
                "task:fmt",
                format!("mise -C <ROOT>{sep}home run fmt").as_str()
            ),
            (
                "project:build",
                format!("cd <ROOT>{sep}home{sep}proj && mise run build").as_str()
            ),
        ]
    );
}

/// A mise that does not answer is stopped at the limit and its tasks are not listed; the
/// catalogue's own actions still are. (The limit is 20 seconds; the test's build is given
/// a shorter one. The Python waits the same 20 seconds, which no test of it outwaits.)
#[test]
fn a_mise_that_does_not_answer_is_stopped_at_the_limit() {
    let world = World::build("catalog", "slow", &|world: &World| {
        world.project("home/proj");
        world.write("cwd", "home/proj");
        world.write(
            "fake/mise.rules",
            "tasks ls --json --local\tlocal.json\t0\t\t30000\ntasks ls\ttasks.json\t0\t\t30000\n",
        );
        world.write("fake/tasks.json", "[{\"name\": \"late\"}]\n");
        world.write("fake/local.json", "[{\"name\": \"later\"}]\n");
    });
    let started = std::time::Instant::now();
    let seen = actions(&world, &[("WS_DEBUG_TASKS_LIMIT_MS", "400")]);
    let took = started.elapsed();
    assert!(
        took < std::time::Duration::from_secs(15),
        "took {took:?}: the limit did not hold"
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    let listed = ids(&seen);
    assert!(listed.contains(&"status".to_string()));
    assert!(
        !listed.iter().any(|id| id.starts_with("task:")),
        "{listed:?}"
    );
    // The project's listing failed, and that is said as an action of its own.
    assert_eq!(
        listed
            .iter()
            .filter(|id| id.starts_with("project:"))
            .collect::<Vec<_>>(),
        ["project:untrusted"]
    );
}

/// The two listings are asked at once: two mises that each take two seconds are both
/// answered in well under four.
#[test]
fn the_two_task_listings_run_at_the_same_time() {
    let world = World::build("catalog", "both", &|world: &World| {
        world.project("home/proj");
        world.write("cwd", "home/proj");
        world.write(
            "fake/mise.rules",
            "tasks ls --json --local\tlocal.json\t0\t\t2000\ntasks ls\ttasks.json\t0\t\t2000\n",
        );
        world.write("fake/tasks.json", "[{\"name\": \"one\"}]\n");
        world.write("fake/local.json", "[{\"name\": \"two\"}]\n");
    });
    let started = std::time::Instant::now();
    let seen = actions(&world, &[]);
    let took = started.elapsed();
    let listed = ids(&seen);
    assert!(
        listed.contains(&"task:one".to_string()) && listed.contains(&"project:two".to_string()),
        "{listed:?}"
    );
    assert!(
        took < std::time::Duration::from_millis(3600),
        "took {took:?}: one after the other"
    );
}

/// mise printing JSON that is not a list (a number, null, true) is no tasks. (The Python
/// stops with a traceback on these: it iterates what it was given.)
#[test]
fn task_output_that_is_not_a_list_is_no_tasks() {
    for output in ["3\n", "null\n", "true\n"] {
        let world = World::build("catalog", "not-a-list", &|world: &World| {
            world.write("fake/tasks.json", output);
        });
        let seen = actions(&world, &[]);
        assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{output:?}");
        assert!(!ids(&seen).iter().any(|id| id.contains(':')), "{output:?}");
        // mise was asked, and it is its answer that was read as no tasks.
        assert!(
            seen.calls["mise"].contains("tasks\tls\t--json"),
            "{output:?}"
        );
    }
}

/// The home and the checkout are known by where they really are. Here the home is reached
/// through a link: the checkout is still not a project of its own, so its tasks are listed
/// once, as the checkout's. (The Python compares the resolved directory with the home as
/// the environment spells it; through a link they differ, the checkout is taken for a
/// project, mise is asked for its tasks a second time and they are listed again as the
/// project's. On Windows a short name in the path does the same. Recorded in the evidence
/// with the Python's output for this set-up.)
#[cfg(unix)]
#[test]
fn the_checkout_is_not_a_project_when_the_home_is_reached_through_a_link() {
    let world = World::build("catalog", "linked-home", &|world: &World| {
        std::os::unix::fs::symlink(world.root.join("home"), world.root.join("link")).unwrap();
        world.write(
            "fake/mise.rules",
            "tasks ls --json --local\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
        );
        world.write("fake/tasks.json", "[{\"name\": \"fmt\"}]\n");
        world.write("fake/local.json", "[{\"name\": \"fmt\"}]\n");
    });
    let link = world.root.join("link");
    let seen = actions(
        &world,
        &[
            ("HOME", link.to_str().unwrap()),
            ("WS_REPO", link.join(".config/mise").to_str().unwrap()),
        ],
    );
    let listed: Vec<String> = ids(&seen)
        .into_iter()
        .filter(|id| id.contains(':'))
        .collect();
    assert_eq!(listed, ["task:fmt"]);
    assert!(
        !seen.calls["mise"].contains("--local"),
        "mise was asked for the checkout's tasks as a project's"
    );
}

/// With no home in the environment there is no true answer to what an action runs
/// (`mise -C <home> …`): `ws actions` says so and exits 1. (The Python looks the home up in
/// the password database; ws never does, since phase 1.) The cheatsheet names no path and
/// is printed.
#[test]
fn without_a_home_actions_says_so_and_help_is_printed() {
    let world = World::build("catalog", "no-home", &|_: &World| {});
    let seen = world.binary_alone_with("zsh", &["actions"], &[("HOME", ""), ("USERPROFILE", "")]);
    assert_eq!((seen.code, seen.out.as_str()), (1, ""), "{seen:#?}");
    assert!(seen.err.starts_with("ws: "), "{seen:#?}");
    assert!(!seen.calls.contains_key("mise"));
    let seen = world.binary_alone_with("zsh", &["help"], &[("HOME", ""), ("USERPROFILE", "")]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(seen.out.starts_with("workstation commands."));
}

/// Output that cannot be written is a failure that is said, not an answer; a reader that
/// has gone is neither. (The Python exits 120 for both, with the interpreter's message.)
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_a_failure_and_a_closed_pipe_is_not() {
    use std::process::{Command, Stdio};
    let world = World::build("catalog", "write", &|_: &World| {});
    let run = |stdout: Stdio| {
        let mut command = Command::new(worlds::WS);
        command
            .args(["actions", "--json"])
            .current_dir(world.checkout())
            .env("HOME", world.home())
            .env("WS_REPO", world.checkout())
            .env("WS_STATE_DIR", world.root.join("state"))
            .env("WSFAKE_DIR", world.root.join("fake"))
            .env("PATH", world.root.join("bin"))
            .env_remove("WS_FORWARD_SCRIPT")
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(Stdio::piped());
        command.spawn().unwrap()
    };
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let out = run(Stdio::from(full)).wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).starts_with("ws: the output could not be written")
    );
    // A pipe whose reader closes without reading.
    let mut child = run(Stdio::piped());
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).as_ref()
        ),
        (Some(0), "")
    );
}

/// Run from a directory that has since been removed: there is no project, and the
/// checkout's own tasks are still listed. (The Python stops with a traceback.)
#[cfg(unix)]
#[test]
fn a_current_directory_that_is_gone_is_no_project() {
    use std::process::{Command, Stdio};
    let world = World::build("catalog", "gone", &|world: &World| {
        world.write("fake/tasks.json", "[{\"name\": \"fmt\"}]\n");
    });
    let gone = world.root.join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    let mut command = Command::new(worlds::WS);
    command
        .args(["actions", "--json"])
        .current_dir(&gone)
        .env("HOME", world.home())
        .env("WS_REPO", world.checkout())
        .env("WS_STATE_DIR", world.root.join("state"))
        .env("WSFAKE_DIR", world.root.join("fake"))
        .env("PATH", world.root.join("bin"))
        .env_remove("WS_FORWARD_SCRIPT")
        .stdin(Stdio::null());
    // The directory is removed after the child has it as its own.
    use std::os::unix::process::CommandExt;
    let dir = gone.clone();
    unsafe {
        command.pre_exec(move || std::fs::remove_dir(&dir));
    }
    let out = command.output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("\"id\": \"task:fmt\"") && !text.contains("\"id\": \"project:"),
        "{text}"
    );
}
