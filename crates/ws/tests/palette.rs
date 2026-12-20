//! Stage 2.3: what the native palette holds that the Python did not, or held differently.
//! (What the two do alike is `phase2.rs`'s, case by case against the Python.)
//!
//! - An action that is malformed or ambiguous is refused before anything happens: every
//!   refusal here checks that no stand-in was started, nothing was handed back to the
//!   shell and nothing was written.
//! - A picker's answer is the number of a row it was given, or it is nothing.
//! - A preview callback reads one file of the directory it was given.
//! - Who asks before a `change`.
//!
//! Nothing here has a terminal, a real fzf or a real mise: a stand-in picker answers from a
//! list (`World::person`), and only the world's own programs are on PATH.

#[path = "support/worlds.rs"]
mod worlds;

use worlds::{Seen, World};

const GROUPS: &str = "[groups]\norder = [\"main\"]\nmain = \"Main\"\n\n";

/// A world whose catalogue is `actions` (TOML, after a `[groups]` table), with a person who
/// picks `picks` and types `typed`.
fn world(name: &str, actions: &str, picks: &[&str], typed: &str, more: &dyn Fn(&World)) -> World {
    World::build(name, "rust", &|world| {
        world.write(
            "home/.config/mise/scripts/ws/actions.toml",
            &format!("{GROUPS}{actions}"),
        );
        world.person(picks, typed);
        more(world);
    })
}

fn action(id: &str, title: &str, rest: &str) -> String {
    format!("[[action]]\nid = \"{id}\"\ntitle = \"{title}\"\ngroup = \"main\"\n{rest}\n\n")
}

/// The calls to mise that are not the listing of tasks (which every palette makes).
fn mise_ran(seen: &Seen) -> Vec<String> {
    seen.calls
        .get("mise")
        .map(|calls| {
            calls
                .lines()
                .filter(|line| !line.contains("tasks\tls\t--json"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Nothing happened: no program but the picker (and mise's listing of tasks) was started,
/// nothing was handed back, and the world is as it was.
#[track_caller]
fn nothing_happened(what: &str, world: &World, seen: &Seen, before: &Seen) {
    assert_eq!(
        mise_ran(seen),
        Vec::<String>::new(),
        "{what}: mise was run\n{seen:#?}"
    );
    for (name, calls) in &seen.calls {
        let allowed = name == "mise" || name.starts_with("fzf");
        assert!(allowed, "{what}: {name} was started: {calls}");
    }
    assert_eq!(seen.hand_back, "", "{what}");
    assert_eq!(
        seen.state, before.state,
        "{what}: something was written or left behind"
    );
    let _ = world;
}

/// The world as it is before the command: the same setup, nothing run but `--version`.
fn untouched(
    name: &str,
    actions: &str,
    picks: &[&str],
    typed: &str,
    more: &dyn Fn(&World),
) -> Seen {
    let pristine = World::build(name, "pristine", &|world| {
        world.write(
            "home/.config/mise/scripts/ws/actions.toml",
            &format!("{GROUPS}{actions}"),
        );
        world.person(picks, typed);
        more(world);
    });
    pristine.binary_alone("zsh", &["--version"])
}

/// Pick the action titled `title` from `actions`, answer yes to anything asked, and expect
/// a refusal that says `why`.
#[track_caller]
fn refused(name: &str, actions: &str, title: &str, why: &str, more: &dyn Fn(&World)) -> Seen {
    let before = untouched(name, actions, &[title], "y\ny\ny\n", more);
    let world = world(name, actions, &[title], "y\ny\ny\n", more);
    let seen = world.binary_alone("zsh", &[]);
    assert_eq!(seen.code, 1, "{name}: {seen:#?}");
    assert!(
        seen.err.contains("not run: ") && seen.err.contains(why),
        "{name}: wanted …{why}… in {:?}",
        seen.err
    );
    assert_eq!(seen.out, "", "{name}");
    nothing_happened(name, &world, &seen, &before);
    // The picker showed it as it is: its preview says it would not be run, and why.
    let preview = seen
        .calls
        .get("fzf (preview of the pick)")
        .cloned()
        .unwrap_or_default();
    assert!(
        preview.contains("not run: ") && preview.contains(why),
        "{name}: the preview does not say so: {preview}"
    );
    seen
}

fn nothing(_: &World) {}

#[test]
fn a_malformed_action_is_refused_before_anything_happens() {
    // (name, the action's own fields, what the refusal says)
    let cases: &[(&str, &str, &str)] = &[
        (
            "bad-kind",
            "kind = \"destroy\"\nrun = [\"mise\", \"x\"]",
            "its kind \"destroy\" is not one of",
        ),
        (
            "kind-case",
            "kind = \"Change\"\nrun = [\"mise\", \"x\"]",
            "its kind \"Change\" is not one of",
        ),
        ("no-runner", "kind = \"read\"", "it has nothing to run"),
        (
            "two-runners",
            "kind = \"change\"\nrun = [\"mise\", \"x\"]\ninsert = \"zs\"",
            "more than one thing to run (run, insert)",
        ),
        (
            "pick-without-run",
            "kind = \"open\"\npick = \"dotfile-targets\"\nws = [\"status\"]",
            "`pick` means nothing to a `ws` action",
        ),
        (
            "unknown-picker",
            "kind = \"open\"\npick = \"anything\"\nrun = [\"mise\", \"{arg}\"]",
            "there is no picker \"anything\"",
        ),
        (
            "pick-unused",
            "kind = \"open\"\npick = \"dotfile-targets\"\nrun = [\"mise\", \"x\"]",
            "`pick` asks for something no word of `run` uses",
        ),
        (
            "arg-without-pick",
            "kind = \"read\"\nrun = [\"mise\", \"{arg}\"]",
            "{arg} has no `pick`",
        ),
        (
            "unknown-placeholder",
            "kind = \"read\"\nrun = [\"mise\", \"{user}/x\"]",
            "{user} is not something ws fills in",
        ),
        (
            "empty-program",
            "kind = \"read\"\nrun = [\"\", \"mise\"]",
            "the program's name is empty",
        ),
        (
            "task-args-on-run",
            "kind = \"read\"\nrun = [\"mise\"]\ntask_args = [\"x\"]",
            "`task_args` means nothing to a `run` action",
        ),
        (
            "task-option",
            "kind = \"read\"\ntask = \"--help\"",
            "begins with `-`",
        ),
        (
            "task-control",
            "kind = \"read\"\ntask = \"a\\nb\"",
            "holds a control character",
        ),
        (
            "task-cwd-args",
            "kind = \"read\"\ntask = \"t\"\ntask_args = [\"x\"]\ncwd = \"/\"",
            "`task_args` means nothing to a `task (with cwd)` action",
        ),
        (
            "cwd-relative",
            "kind = \"read\"\nrun = [\"mise\"]\ncwd = \"some/dir\"",
            "is not an absolute path",
        ),
        (
            "cwd-missing",
            "kind = \"read\"\nrun = [\"mise\"]\ncwd = \"/no/such/directory/anywhere\"",
            // `/x` is a path from the root only on Unix.
            if cfg!(windows) {
                "is not an absolute path"
            } else {
                "is not a directory"
            },
        ),
        (
            "cd-control",
            "kind = \"open\"\ncd = \"{home}/a\\nb\"",
            "holds a control character",
        ),
        (
            "run-control",
            "kind = \"change\"\nrun = [\"mise\", \"x\\r$ harmless\"]",
            "a word holds a control character",
        ),
        (
            "program-picked",
            "kind = \"open\"\npick = \"dotfile-targets\"\nrun = [\"{arg}\", \"x\"]",
            "the program itself would be whatever is picked",
        ),
        (
            "placeholder-after-a-place",
            "kind = \"read\"\nrun = [\"mise\", \"{repo}{nothing}\"]",
            "{nothing} is not something ws fills in",
        ),
        (
            "cwd-placeholder",
            "kind = \"read\"\nrun = [\"mise\"]\ncwd = \"{home}\"",
            "is not an absolute path",
        ),
        (
            "cwd-on-text",
            "kind = \"info\"\ntext = [\"x\"]\ncwd = \"/\"",
            "`cwd` means nothing to a `text` action",
        ),
        (
            "ws-not-a-command",
            "kind = \"read\"\nws = [\"frobnicate\"]",
            "`ws frobnicate` is not a ws command",
        ),
        (
            "ws-words",
            "kind = \"read\"\nws = [\"rebuild\", \"python\"]",
            "`ws rebuild` is not a ws command",
        ),
        (
            "ws-flag",
            "kind = \"read\"\nws = [\"--help\"]",
            "`ws --help` is not a ws command",
        ),
        (
            "ws-preview",
            "kind = \"read\"\nws = [\"_preview\", \"/\", \"x\"]",
            "`ws _preview` is not a ws command",
        ),
        (
            "ws-placeholder",
            "kind = \"read\"\nws = [\"open\", \"{home}\"]",
            "{home} is not something ws fills in",
        ),
        (
            "insert-two-lines",
            "kind = \"open\"\ninsert = \"zs\\ncd\\t/\"",
            "must be one plain line",
        ),
        (
            "insert-escape",
            "kind = \"open\"\ninsert = \"zs\\u001b[2J\"",
            "must be one plain line",
        ),
        (
            "cd-missing",
            "kind = \"open\"\ncd = \"{home}/no such directory\"",
            "is not a directory",
        ),
        (
            "cd-relative",
            "kind = \"open\"\ncd = \"projects\"",
            "is not an absolute path",
        ),
        (
            "cd-arg",
            "kind = \"open\"\ncd = \"{arg}\"",
            "{arg} has no `pick`",
        ),
        (
            "edit-relative",
            "kind = \"open\"\nedit = \"notes.txt\"",
            "is not an absolute path",
        ),
        (
            "edit-dotdot",
            "kind = \"open\"\nedit = \"{home}/../outside.txt\"",
            "leaves the directory it names",
        ),
        (
            "edit-directory",
            "kind = \"open\"\nedit = \"{home}\"",
            "is a directory, not a file",
        ),
        (
            "doc-dotdot",
            "kind = \"open\"\ndoc = \"../outside.md#x\"",
            "is not the name of a file in the checkout",
        ),
        (
            "doc-inner-dotdot",
            "kind = \"open\"\ndoc = \"docs/../../outside.md\"",
            "is not the name of a file in the checkout",
        ),
        (
            "doc-absolute",
            "kind = \"open\"\ndoc = \"/etc/hostname\"",
            "is not the name of a file in the checkout",
        ),
        (
            "doc-missing",
            "kind = \"open\"\ndoc = \"NO-SUCH.md\"",
            "cannot be read",
        ),
        (
            "doc-directory",
            "kind = \"open\"\ndoc = \"scripts\"",
            "is not a file",
        ),
    ];
    for (name, fields, why) in cases {
        let actions = action(name, "The one to pick", fields)
            + &action("other", "Another", "kind = \"info\"\ntext = [\"x\"]");
        refused(name, &actions, "The one to pick", why, &|world| {
            world.stand_in("ws-test-editor");
            world.write("home/outside.md", "outside the checkout\n");
        });
    }
}

#[cfg(unix)]
#[test]
fn a_document_that_leads_outside_the_checkout_through_a_link_is_refused() {
    let actions = action(
        "doc-link",
        "The one to pick",
        "kind = \"open\"\ndoc = \"linked.md\"",
    );
    refused(
        "doc-link",
        &actions,
        "The one to pick",
        "leads outside the checkout",
        &|world| {
            world.write("home/outside.md", "outside the checkout\n");
            std::os::unix::fs::symlink(
                world.home().join("outside.md"),
                world.checkout().join("linked.md"),
            )
            .unwrap();
        },
    );
}

#[test]
fn an_id_that_names_two_actions_runs_neither() {
    let actions = action(
        "twin",
        "The first twin",
        "kind = \"info\"\ntext = [\"harmless\"]",
    ) + &action(
        "twin",
        "The second twin",
        "kind = \"read\"\nrun = [\"mise\", \"destroy\"]",
    );
    for title in ["The first twin", "The second twin"] {
        let seen = refused("twins", &actions, title, "2 actions have this id", &nothing);
        assert!(seen.err.contains("twin: duplicate id"), "{}", seen.err);
    }
    // The same id on an action for another OS is still two actions.
    let other_os = if cfg!(windows) { "linux" } else { "windows" };
    let actions = action(
        "twin",
        "The one for here",
        "kind = \"read\"\nrun = [\"mise\", \"x\"]",
    ) + &action(
        "twin",
        "The one for elsewhere",
        &format!("kind = \"read\"\nos = [\"{other_os}\"]\nrun = [\"mise\", \"y\"]"),
    );
    refused(
        "twins-os",
        &actions,
        "The one for here",
        "2 actions have this id",
        &nothing,
    );
}

#[test]
fn a_discovered_task_that_collides_or_was_not_named_as_text_is_not_run() {
    let actions = action(
        "task:lint",
        "Curated under a task's id",
        "kind = \"info\"\ntext = [\"x\"]",
    );
    let tasks = |world: &World| {
        world.write(
            "fake/tasks.json",
            r#"[{"name": "lint", "description": "collides with a curated id"},
 {"name": "twice", "description": "listed twice"},
 {"name": "twice", "description": "listed twice again"},
 {"name": 7, "description": "a number for a name"},
 {"name": true, "description": "a flag for a name"},
 {"name": "-C", "description": "an option for a name"},
 {"name": "fine", "description": "an ordinary task"}]
"#,
        );
    };
    refused(
        "task-collides",
        &actions,
        "mise run lint",
        "2 actions have this id",
        &tasks,
    );
    refused(
        "task-collides-curated",
        &actions,
        "Curated under a task's id",
        "its id begins `task:` or `project:`",
        &tasks,
    );
    refused(
        "task-twice",
        &actions,
        "listed twice again",
        "2 actions have this id",
        &tasks,
    );
    // Shown as `mise run 7` and `mise run True`: what mise printed was not a name.
    refused(
        "task-number",
        &actions,
        "mise run 7",
        "mise did not give this task's name as text",
        &tasks,
    );
    refused(
        "task-flag",
        &actions,
        "mise run True",
        "mise did not give this task's name as text",
        &tasks,
    );
    refused(
        "task-option",
        &actions,
        "mise run -C",
        "begins with `-`",
        &tasks,
    );
    // And one that is as it should be runs, once asked.
    let world = world("task-fine", &actions, &["mise run fine"], "y\n", &tasks);
    let seen = world.binary_alone("zsh", &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let ran = mise_ran(&seen);
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(ran[0].ends_with("\trun\tfine\tNO_COLOR="), "{ran:?}");
}

#[test]
fn a_project_task_that_collides_with_a_curated_id_is_not_run() {
    let actions = action(
        "project:build",
        "Curated under a project task's id",
        "kind = \"info\"\ntext = [\"x\"]",
    );
    // (The curated one is refused for its id alone: the unit tests hold that. Here, that
    // the task listed under the same id is not run in its place.)
    let project = |world: &World| {
        world.project("home/projects/app");
        world.write("cwd", "home/projects/app");
        world.write(
            "fake/mise.rules",
            "tasks ls --json --local\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
        );
        world.write(
            "fake/local.json",
            "[{\"name\": \"build\"}, {\"name\": [\"x\"]}]\n",
        );
    };
    refused(
        "project-collides",
        &actions,
        "app: mise run build",
        "2 actions have this id",
        &project,
    );
    refused(
        "project-unnamed",
        &actions,
        "app: mise run [",
        "mise did not give this task's name as text",
        &project,
    );
}

#[test]
fn only_the_number_of_a_row_that_was_offered_is_acted_on() {
    let actions = action(
        "danger",
        "Would change things",
        "kind = \"read\"\nrun = [\"mise\", \"destroy\"]",
    ) + &action("other", "Another", "kind = \"info\"\ntext = [\"x\"]");
    for answer in [
        "!print:danger\\tx",
        "!print:0",
        "!print:0\\t",
        "!print:0\\tmise destroy",
        "!print:1\\tAnother",
        "!print:Would change things",
        "!print:mise destroy",
        "!print:2\\tx",
        "!print:99",
        "!print:-1",
        "!print:+0",
        "!print:00",
        "!print:0x0",
        "!print: 0",
        "!print:0 ",
        "!print:0;mise destroy",
        "!print:../0",
        "!print:٠",
    ] {
        let before = untouched("answer", &actions, &[answer], "y\n", &nothing);
        let world = world("answer", &actions, &[answer], "y\n", &nothing);
        let seen = world.binary_alone("zsh", &[]);
        assert_eq!(seen.code, 1, "{answer}: {seen:#?}");
        assert!(
            seen.err.contains("not one of the rows it was given"),
            "{answer}: {}",
            seen.err
        );
        nothing_happened(answer, &world, &seen, &before);
    }
}

#[test]
fn a_dotfile_target_is_one_of_those_mise_listed_and_fit_to_be_an_argument() {
    let actions = action(
        "edit-one",
        "Edit a dotfile",
        "kind = \"open\"\npick = \"dotfile-targets\"\nrun = [\"mise\", \"-C\", \"{home}\", \"dot\", \"edit\", \"{arg}\"]",
    );
    let odd_targets = |world: &World| {
        world.write(
            "fake/status.json",
            r#"{"files": [{"target": "~/.zshrc", "mode": "copy", "state": "ok"}, {"target": "--force"}, {"target": "-"}, {"target": "a\nb"}, {"target": ""}, {"target": 3}, "x", {"target": "~/{home}"}]}"#,
        );
    };
    // What cannot be given to a command as it is, is not offered.
    let world_ = world(
        "targets",
        &actions,
        &["Edit a dotfile", "{home}"],
        "",
        &odd_targets,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let offered = &seen.calls["fzf (rows offered)"];
    assert!(
        offered.ends_with("-- call 2\n~/.zshrc  copy ok\n~/{home}   \n"),
        "{offered}"
    );
    assert!(
        seen.err
            .contains("3 target(s) mise listed cannot be given to a command"),
        "{}",
        seen.err
    );
    // A picked value is put in as it is: it is not filled in again.
    let ran = mise_ran(&seen);
    assert!(
        ran.iter()
            .any(|line| line.ends_with("\tdot\tedit\t~/{home}\tNO_COLOR=")),
        "{ran:?}"
    );
    // An answer that is not a row's number picks nothing.
    for answer in ["!print:--force\\tx", "!print:~/.zshrc", "!print:7"] {
        let before = untouched(
            "target-answer",
            &actions,
            &["Edit a dotfile", answer],
            "",
            &odd_targets,
        );
        let world = world(
            "target-answer",
            &actions,
            &["Edit a dotfile", answer],
            "",
            &odd_targets,
        );
        let seen = world.binary_alone("zsh", &[]);
        assert_eq!(
            (seen.code, seen.out.as_str()),
            (0, "cancelled: nothing ran\n"),
            "{answer}: {seen:#?}"
        );
        assert!(
            seen.err.contains("not one of the targets it was given"),
            "{answer}: {}",
            seen.err
        );
        let ran: Vec<String> = mise_ran(&seen)
            .into_iter()
            .filter(|line| !line.contains("dot\tstatus"))
            .collect();
        assert_eq!(ran, Vec::<String>::new(), "{answer}");
        assert_eq!(seen.state, before.state, "{answer}");
    }
}

/// Who asks before a `change`, for the `ws` runner: the Python's branch for it returned
/// before the question; here it is asked unless the command asks for itself.
#[test]
fn a_change_through_a_ws_command_is_asked_about_unless_the_command_asks_itself() {
    let actions = action(
        "wsu",
        "Update this host",
        "kind = \"change\"\nws = [\"update\", \"--skip\", \"packages\"]",
    ) + &action(
        "wsa",
        "Apply the dotfiles",
        "kind = \"change\"\nws = [\"apply\", \"--help\"]",
    ) + &action(
        "wss",
        "Dotfile status",
        "kind = \"read\"\nws = [\"status\", \"--json\"]",
    );
    let update = if cfg!(windows) {
        "update-windows"
    } else {
        "update"
    };
    // No: nothing runs.
    for typed in ["n\n", "\n", ""] {
        let before = untouched(
            "ws-change-no",
            &actions,
            &["Update this host"],
            typed,
            &nothing,
        );
        let world = world(
            "ws-change-no",
            &actions,
            &["Update this host"],
            typed,
            &nothing,
        );
        let seen = world.binary_alone("zsh", &[]);
        assert_eq!(seen.code, 0, "{seen:#?}");
        assert!(
            seen.out
                .starts_with("$ ws update --skip packages\nRun it? [y/N] "),
            "{}",
            seen.out
        );
        assert!(
            seen.out.ends_with("cancelled: nothing ran\n"),
            "{}",
            seen.out
        );
        nothing_happened("ws-change-no", &world, &seen, &before);
    }
    // Yes: the command runs, in this program, with its words as they are.
    let world_ = world(
        "ws-change-yes",
        &actions,
        &["Update this host"],
        "y\n",
        &nothing,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let ran = mise_ran(&seen);
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(
        ran[0].ends_with(&format!("\trun\t{update}\t--skip\tpackages\tNO_COLOR=")),
        "{ran:?}"
    );
    assert!(!seen.calls.contains_key("python-trap"), "{seen:#?}");
    // `ws apply` asks for itself: the palette does not ask first.
    let world_ = world(
        "ws-delegated",
        &actions,
        &["Apply the dotfiles"],
        "",
        &nothing,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(!seen.out.contains("Run it?"), "{}", seen.out);
    assert!(
        seen.out.contains("ws apply"),
        "the command's own help: {}",
        seen.out
    );
    // A `read` through a ws command is not asked about, and reaches the native command.
    let world_ = world("ws-read", &actions, &["Dotfile status"], "", &nothing);
    let seen = world_.binary_alone("zsh", &[]);
    assert!(!seen.out.contains("Run it?"), "{}", seen.out);
    let ran = mise_ran(&seen);
    assert!(
        ran.iter()
            .any(|line| line.contains("\tdot\tstatus\t--json")),
        "{ran:?}"
    );
    assert!(!seen.calls.contains_key("python-trap"), "{seen:#?}");
}

/// The Python named a preview file after the id with every other character made `_`, so
/// two ids could share one. Here each row has its own.
#[test]
fn two_ids_the_python_gave_one_preview_file_have_one_each() {
    let actions = action("a b", "With a space", "kind = \"info\"\ntext = [\"space\"]")
        + &action(
            "a_b",
            "With an underscore",
            "kind = \"info\"\ntext = [\"underscore\"]",
        )
        + &action("a/b", "With a slash", "kind = \"info\"\ntext = [\"slash\"]");
    for (title, id) in [
        ("With a space", "a b"),
        ("With an underscore", "a_b"),
        ("With a slash", "a/b"),
    ] {
        let world_ = world("collide", &actions, &[title], "", &nothing);
        let seen = world_.binary_alone("zsh", &[]);
        let preview = &seen.calls["fzf (preview of the pick)"];
        assert!(
            preview.contains(&format!("\u{1b}[1m{title}\u{1b}[0m")),
            "{title}: {preview}"
        );
        assert!(preview.contains(&format!("({id})")), "{title}: {preview}");
    }
    // What this put right: the Python named a preview file after the id with every other
    // character made `_`, so all three wrote one file and the last written ("With a slash")
    // is what all three showed. That was asserted here against the Python itself until its
    // palette was removed (stage 2.3 cleanup, 2026-12-10); it cannot be run any more.
}

/// A callback is given a directory and a name, and reads that directory's file of that
/// name: never a path the name was made to spell.
#[test]
fn a_preview_callback_cannot_be_made_to_read_outside_its_directory() {
    let files = |world: &World| {
        world.write("previews/0.txt", "a row\n");
        world.write("secret.txt", "outside the directory\n");
        world.write("previews/sub/deep.txt", "below the directory\n");
    };
    let world_ = World::build("preview-escape", "rust", &files);
    let secret = world_.root.join("secret").display().to_string();
    let mut asked: Vec<Vec<String>> = Vec::new();
    for id in [
        "../secret",
        "sub/deep",
        "sub\\deep",
        "..",
        ".",
        "",
        &secret,
        "0/../../secret",
    ] {
        asked.push(vec![
            "_preview".into(),
            "../../../previews".into(),
            id.to_string(),
        ]);
    }
    asked.push(vec![
        "_preview".into(),
        "../../..".into(),
        "--safe".into(),
        "../secret".into(),
    ]);
    for args in &asked {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let seen = world_.binary_alone("zsh", &args);
        assert_eq!(seen.code, 0, "{args:?}");
        assert!(
            seen.out.starts_with("(no preview for "),
            "{args:?}: {:?}",
            seen.out
        );
        assert!(
            !seen.out.contains("outside") && !seen.out.contains("below"),
            "{args:?}"
        );
    }
    // What this put right: the Python read whatever the name spelt (`_preview <dir>
    // ../secret` printed "outside the directory"). That was asserted here against the
    // Python itself until its palette was removed (stage 2.3 cleanup, 2026-12-10).
}

#[cfg(unix)]
#[test]
fn a_preview_callback_does_not_follow_a_link() {
    let world_ = World::build("preview-link", "rust", &|world| {
        world.write("secret.txt", "outside the directory\n");
        world.write("previews/0.txt", "a row\n");
        std::os::unix::fs::symlink(
            world.root.join("secret.txt"),
            world.root.join("previews/1.txt"),
        )
        .unwrap();
    });
    let seen = world_.binary_alone("zsh", &["_preview", "../../../previews", "1"]);
    assert_eq!(seen.out, "(no preview for 1)\n");
    let seen = world_.binary_alone("zsh", &["_preview", "../../../previews", "0"]);
    assert_eq!(seen.out, "a row\n");
}

#[cfg(unix)]
const REPAIRS: &str = "bad\tpython-env\twpy reports 3.9\nwarn\tbroken repair\tits action is malformed\nbad\tlogin shell\tdotfiles-only drift\n";

#[cfg(unix)]
fn health_world(name: &str, picks: &[&str], typed: &str) -> (World, Seen) {
    let actions = action(
        "rebuild",
        "Rebuild the Python env",
        "kind = \"change\"\nfixes = [\"python-env\"]\ntask = \"python-env\"",
    ) + &action(
        "broken",
        "A repair that is malformed",
        "kind = \"change\"\nfixes = [\"broken repair\"]\nrun = [\"mise\", \"{nothing}\"]",
    ) + &action(
        "reconcile",
        "Reconcile dotfiles",
        "kind = \"open\"\nfixes = [\"dotfiles\"]\nws = [\"reconcile\", \"--help\"]",
    );
    let more = |world: &World| {
        world.write("fake/rows.tsv", REPAIRS);
        world.write("fake/mise.copy", "WS_HEALTH_ROWS\trows.tsv\n");
        world.write(
            "fake/mise.rules",
            "run health\t\t3\ntasks ls\ttasks.json\t0\n",
        );
    };
    let before = untouched(name, &actions, picks, typed, &more);
    (world(name, &actions, picks, typed, &more), before)
}

#[cfg(unix)]
#[test]
fn a_health_repair_is_a_row_that_was_offered_and_an_action_that_may_be_run() {
    let repairs_run = |seen: &Seen| -> Vec<String> {
        mise_ran(seen)
            .into_iter()
            .filter(|line| !line.contains("\trun\thealth\t"))
            .collect()
    };
    // An answer that is not a row's number repairs nothing.
    for answer in [
        "!print:9\\tx",
        "!print:python-env",
        "!print:-1",
        "!print:0 ",
    ] {
        let (world, before) = health_world("health-answer", &[answer], "y\n");
        let seen = world.binary_alone("zsh", &["health"]);
        assert_eq!(seen.code, 1, "{answer}: {seen:#?}");
        assert!(
            seen.err.contains("not one of the rows it was given"),
            "{answer}: {}",
            seen.err
        );
        assert_eq!(repairs_run(&seen), Vec::<String>::new(), "{answer}");
        assert_eq!(seen.state, before.state, "{answer}");
    }
    // A repair whose action is malformed is not run, and its row says so beforehand.
    let (world, before) = health_world("health-broken", &["broken repair"], "y\n");
    let seen = world.binary_alone("zsh", &["health"]);
    assert_eq!(seen.code, 1, "{seen:#?}");
    assert!(
        seen.err
            .contains("broken: not run: {nothing} is not something ws fills in"),
        "{}",
        seen.err
    );
    assert_eq!(repairs_run(&seen), Vec::<String>::new());
    assert_eq!(seen.state, before.state);
    assert!(seen.calls["fzf (preview of the pick)"].contains("not run: {nothing}"));
    // A repair that changes things is asked about; refused, nothing runs and the report's
    // own status is not what is returned (as before: 0, cancelled).
    let (world, before) = health_world("health-refused", &["python-env"], "n\n");
    let seen = world.binary_alone("zsh", &["health"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        seen.out.ends_with("cancelled: nothing ran\n"),
        "{}",
        seen.out
    );
    assert_eq!(repairs_run(&seen), Vec::<String>::new());
    assert_eq!(seen.state, before.state);
    // Drift that is only dotfiles is reconcile's, which is this program's own command.
    let (world, _) = health_world("health-reconcile", &["login shell"], "");
    let seen = world.binary_alone("zsh", &["health"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        seen.out.contains("ws reconcile"),
        "reconcile's own help: {}",
        seen.out
    );
    assert!(!seen.calls.contains_key("python-trap"), "{seen:#?}");
    // With nobody to ask, the rows are printed and nothing is offered or run.
    let (world, before) = health_world("health-nobody", &["python-env"], "y\n");
    let _ = std::fs::remove_file(world.root.join("tty"));
    let seen = world.binary_alone("zsh", &["health"]);
    assert_eq!(seen.code, 3, "the report's own status: {seen:#?}");
    assert!(
        seen.out
            .contains("x python-env: -> Rebuild the Python env  wpy reports 3.9\n"),
        "{}",
        seen.out
    );
    assert!(!seen.calls.contains_key("fzf"), "{seen:#?}");
    assert_eq!(repairs_run(&seen), Vec::<String>::new());
    let _ = before;
}

#[test]
fn a_hand_back_that_cannot_be_written_is_a_failure_not_a_silence() {
    let actions = action("go", "Go there", "kind = \"open\"\ncd = \"{home}\"")
        + &action(
            "put",
            "Put it on the prompt",
            "kind = \"open\"\ninsert = \"zs\"",
        );
    for title in ["Go there", "Put it on the prompt"] {
        let world_ = world("hand-back", &actions, &[title], "", &nothing);
        // The file the shell named is a directory: nothing can be appended to it.
        let seen = world_.binary_alone_with(
            "zsh",
            &[],
            &[("WS_OUT", world_.root.join("out").to_str().unwrap())],
        );
        assert_eq!(seen.code, 1, "{title}: {seen:#?}");
        assert!(
            seen.err.contains("could not tell the shell what to do"),
            "{title}: {}",
            seen.err
        );
    }
}

/// A binary older than the checkout's pin must not interpret its catalogue: the palette,
/// the health picker and the preview callback refuse; the usage text, which says nothing
/// of the checkout, does not.
#[test]
fn an_older_binary_than_the_pin_refuses_the_palette_and_still_prints_the_usage() {
    let world_ = World::build("pin", "rust", &|world| {
        world.write(
            "home/.config/mise/config.toml",
            "[tools]\n\"github:ArrushC/workstation\" = { version = \"999.0.0\", version_prefix = \"ws-v\" }\n",
        );
        world.person(&["Dotfile status"], "y\n");
        world.write("previews/0.txt", "a row\n");
    });
    let release = [("WS_ASSUME_RELEASE", "1")];
    for args in [
        &[][..],
        &["rebuild"],
        &["health"],
        &["_preview", "../../../previews", "0"],
    ] {
        let seen = world_.binary_alone_with("zsh", args, &release);
        assert_eq!(seen.code, 1, "{args:?}: {seen:#?}");
        assert!(
            seen.err
                .contains("is older than this checkout's pin 999.0.0"),
            "{args:?}: {}",
            seen.err
        );
        assert_eq!(seen.out, "", "{args:?}");
        assert!(seen.calls.is_empty(), "{args:?}: {:?}", seen.calls);
    }
    let seen = world_.binary_alone_with("zsh", &["--help"], &release);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(seen.out.starts_with("usage: ws [words...]"), "{}", seen.out);
}

/// What is shown before a change is the command that then runs: the same words, the same
/// directory.
#[test]
fn what_is_shown_before_a_change_is_what_runs() {
    let world_ = World::build("shown", "rust", &|world| {
        let here = world.home().display().to_string().replace('\\', "\\\\");
        let actions = action(
            "odd",
            "Odd words",
            &format!(
                "kind = \"change\"\nrun = [\"mise\", \"a b\", \"it's\", \"$(x)\", \"\", \"{{home}}/x y\"]\ncwd = \"{here}\""
            ),
        );
        world.write(
            "home/.config/mise/scripts/ws/actions.toml",
            &format!("{GROUPS}{actions}"),
        );
        world.person(&["Odd words"], "y\n");
    });
    let seen = world_.binary_alone_with("zsh", &[], &[("WSFAKE_RECORD_CWD", "1")]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    if cfg!(unix) {
        assert!(
            seen.out.starts_with(
                "$ cd <ROOT>/home && mise 'a b' 'it'\"'\"'s' '$(x)' '' '<ROOT>/home/x y'\nRun it? [y/N] "
            ),
            "{}",
            seen.out
        );
    }
    let ran = mise_ran(&seen);
    assert_eq!(ran.len(), 1, "{ran:?}");
    let home = if cfg!(windows) {
        "<ROOT>\\home"
    } else {
        "<ROOT>/home"
    };
    // A word of `run` is filled in and passed as it is: the `/` the action wrote stays.
    assert_eq!(
        ran[0],
        format!("a b\tit's\t$(x)\t\t{home}/x y\tNO_COLOR=\tcwd={home}"),
        "{ran:?}"
    );
}

/// A `change` through `ws reconcile` or `ws apply` is left to the command only while the
/// command will ask: a word that answers its question for the person is asked about here.
#[test]
fn a_ws_command_told_to_answer_yes_for_the_person_is_asked_about_here() {
    let actions = action(
        "sure",
        "Reconcile without asking",
        "kind = \"change\"\nws = [\"reconcile\", \"--yes\", \"--help\"]",
    ) + &action(
        "plain",
        "Reconcile and ask",
        "kind = \"change\"\nws = [\"reconcile\", \"--help\"]",
    );
    let before = untouched(
        "ws-yes",
        &actions,
        &["Reconcile without asking"],
        "n\n",
        &nothing,
    );
    let world_ = world(
        "ws-yes",
        &actions,
        &["Reconcile without asking"],
        "n\n",
        &nothing,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert_eq!(
        seen.out,
        "$ ws reconcile --yes --help\nRun it? [y/N] cancelled: nothing ran\n"
    );
    nothing_happened("ws-yes", &world_, &seen, &before);
    let world_ = world("ws-ask", &actions, &["Reconcile and ask"], "n\n", &nothing);
    let seen = world_.binary_alone("zsh", &[]);
    assert!(!seen.out.contains("Run it?"), "{}", seen.out);
    assert!(seen.out.contains("usage: ws reconcile"), "{}", seen.out);
}

/// A `ws` action whose command delegates to another program (`ws status --json`, to mise)
/// reaches it with the shell's hand-back file and shell name as they were and nothing of the
/// old hand-off, even when the palette was started with all of it (the count as the bridge
/// sets it, `WS_SELF` and `WS_NATIVE` as a stale value would bring them); mise's own status
/// is the palette's; and the palette's scratch directory is gone before mise starts. (Until
/// 0.2.0 this was the forwarded action's test: a `ws` action the binary forwarded reached
/// the Python one hand-off deep, `WS_DISPATCH_DEPTH=1` and the binary's `WS_NATIVE` list
/// included. From 0.2.0 nothing is forwarded.)
#[test]
fn a_ws_action_keeps_the_hand_back_and_leaves_nothing_behind() {
    let actions = action(
        "status",
        "Dotfile status as JSON",
        "kind = \"read\"\nws = [\"status\", \"--json\"]",
    );
    let fails = |world: &World| {
        // mise's own status for the status it is asked (5), so it is seen to be the palette's.
        let rules = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap();
        world.write(
            "fake/mise.rules",
            &format!("dot status --json\tstatus.json\t5\n{rules}"),
        );
    };
    let picked = ["Dotfile status as JSON"];
    let before = untouched("ws-action", &actions, &picked, "", &fails);
    let world_ = world("ws-action", &actions, &picked, "", &fails);
    let legacy = world_.root.join("legacy").join("ws").display().to_string();
    let seen = world_.binary_alone_with(
        "nu",
        &[],
        &[
            ("WSFAKE_RECORD_ENV", "WS_OUT,WS_SHELL"),
            (
                "WSFAKE_RECORD_PRESENCE",
                "WS_SELF,WS_NATIVE,WS_DISPATCH_DEPTH",
            ),
            ("WS_SELF", legacy.as_str()),
            ("WS_NATIVE", "status,palette"),
            ("WS_DISPATCH_DEPTH", "1"),
        ],
    );
    assert_eq!(seen.code, 5, "mise's own status: {}", seen.err);
    assert!(!seen.calls.contains_key("python-trap"), "{seen:#?}");
    let ran = mise_ran(&seen);
    assert_eq!(ran.len(), 1, "{ran:?}");
    let call = &ran[0];
    assert!(call.contains("\tdot\tstatus\t--json\t"), "{call}");
    let sep = if cfg!(windows) { "\\" } else { "/" };
    assert!(
        call.contains(&format!("\tWS_OUT=<ROOT>{sep}out{sep}ws-out\t")),
        "{call}"
    );
    assert!(
        call.ends_with(
            "\tWS_SHELL=nu\tWS_SELF=<unset>\tWS_NATIVE=<unset>\tWS_DISPATCH_DEPTH=<unset>"
        ),
        "{call}"
    );
    assert_eq!(seen.state, before.state, "a scratch directory was left");
}

/// What a pick starts takes this process's place (Unix), so the palette's scratch
/// directory must already be gone: after each of these, the world is as it was.
#[test]
fn nothing_is_left_behind_when_a_pick_runs_a_program() {
    let actions = action(
        "read",
        "Read something",
        "kind = \"read\"\nrun = [\"mise\", \"doctor\"]",
    ) + &action(
        "change",
        "Change something",
        "kind = \"change\"\ntask = \"fonts\"",
    ) + &action(
        "native",
        "A native command",
        "kind = \"read\"\nws = [\"status\", \"--json\"]",
    );
    for (title, typed) in [
        ("Read something", ""),
        ("Change something", "y\n"),
        ("A native command", ""),
    ] {
        let before = untouched("left", &actions, &[title], typed, &nothing);
        let world_ = world("left", &actions, &[title], typed, &nothing);
        let seen = world_.binary_alone("zsh", &[]);
        assert_eq!(seen.code, 0, "{title}: {}", seen.err);
        assert_eq!(mise_ran(&seen).len(), 1, "{title}");
        assert_eq!(
            seen.state, before.state,
            "{title}: something was left behind"
        );
    }
}

/// The catalogue this tree ships: every action in it, whichever OS or shell it is for, is
/// one `dispatch` would run. (A faulty entry would be listed, shown as not run and refused.)
#[test]
fn every_action_of_the_shipped_catalogue_may_be_run() {
    use ws::palette::catalog::{Catalogue, Places};
    use ws::palette::dispatch::validate;
    let repo = worlds::repo().canonicalize().unwrap();
    let text = std::fs::read_to_string(repo.join("scripts/ws/actions.toml")).unwrap();
    let catalogue = Catalogue::parse(&text).unwrap();
    assert_eq!(catalogue.problems, Vec::<String>::new());
    let scratch = World::build("shipped", "rust", &nothing);
    let places = Places {
        home: scratch.home().display().to_string(),
        repo: repo.display().to_string(),
        state: scratch.root.join("state").display().to_string(),
    };
    assert!(catalogue.actions.len() > 60);
    for action in &catalogue.actions {
        if let Err(why) = validate(action, &catalogue.actions, &places) {
            panic!("{}: not run: {why}", action.id);
        }
    }
}

/// `ws health | head`: a reader that goes away does not make the command fail differently.
#[cfg(unix)]
#[test]
fn health_with_a_reader_that_has_gone_ends_with_the_reports_status() {
    let (world_, _) = health_world("health-pipe", &["python-env"], "");
    let _ = std::fs::remove_file(world_.root.join("tty"));
    let mut command = world_.command("zsh", &["health"]);
    // The report (a stand-in) prints nothing; ws then prints its rows to a pipe nobody reads.
    let mut child = command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

/// A curated repair under an id of the form mise's tasks have is refused by the health
/// picker as by the palette, which never lists tasks to compare it with.
#[cfg(unix)]
#[test]
fn the_health_picker_refuses_a_repair_under_a_tasks_id() {
    let actions = action(
        "task:lint",
        "A repair under a task's id",
        "kind = \"read\"\nfixes = [\"python-env\"]\nrun = [\"mise\", \"curated-repair-ran\"]",
    );
    let more = |world: &World| {
        world.write("fake/rows.tsv", "bad\tpython-env\twpy reports 3.9\n");
        world.write("fake/mise.copy", "WS_HEALTH_ROWS\trows.tsv\n");
        world.write("fake/tasks.json", "[{\"name\": \"lint\"}]\n");
    };
    let world_ = world("health-reserved", &actions, &["python-env"], "y\n", &more);
    let seen = world_.binary_alone("zsh", &["health"]);
    assert_eq!(seen.code, 1, "{}", seen.out);
    assert!(
        seen.err
            .contains("task:lint: not run: its id begins `task:` or `project:`"),
        "{}",
        seen.err
    );
    assert!(
        !seen.calls["mise"].contains("curated-repair-ran"),
        "{}",
        seen.calls["mise"]
    );
    assert!(seen.calls["fzf (preview of the pick)"].contains("not run: its id begins"));
}

/// What a picker prints is one row and nothing else. A line with the search typed, a
/// second row, anything after the row, a row fzf was told to alter: each is no answer.
/// Nothing runs and nothing is handed back to the shell.
#[test]
fn a_picker_that_prints_more_or_other_than_one_row_is_no_answer() {
    // Row 0 would hand a `cd` back, row 1 a line for the prompt, row 2 would run mise.
    let actions = action("go", "Go home", "kind = \"open\"\ncd = \"{home}\"")
        + &action(
            "put",
            "Put on the prompt",
            "kind = \"open\"\ninsert = \"zs\"",
        )
        + &action(
            "run",
            "Run mise",
            "kind = \"read\"\nrun = [\"mise\", \"destroy\"]",
        );
    for answer in [
        // `--print-query`: the search, then the row
        "!print:mise\\n2\\tread   Run mise    ",
        // the search is itself a whole row, and the row accepted came out altered
        "!print:0\\topen   Go home    \\nGo home",
        "!print:2\\tread   Run mise    \\nRun mise",
        "!print:1\\topen   Put on the prompt    \\n7",
        // two rows
        "!print:0\\topen   Go home    \\n2\\tread   Run mise    ",
        "!print:2\\tread   Run mise    \\n2\\tread   Run mise    ",
        // lines before or after the row
        "!print:\\n2\\tread   Run mise    ",
        "!print:2\\tread   Run mise    \\n",
        "!print:2\\tread   Run mise    \\nenter",
    ] {
        let before = untouched("protocol", &actions, &[answer], "y\n", &nothing);
        let world_ = world("protocol", &actions, &[answer], "y\n", &nothing);
        let seen = world_.binary_alone("zsh", &[]);
        assert_eq!(seen.code, 1, "{answer}: {} {}", seen.out, seen.err);
        assert!(
            seen.err
                .contains("not one of the rows it was given: nothing ran"),
            "{answer}: {}",
            seen.err
        );
        assert_eq!(seen.out, "", "{answer}");
        nothing_happened(answer, &world_, &seen, &before);
    }
    // The rows as the stand-in was given them, so the answers above are real rows of this
    // call and not near misses; and one of them alone is an answer.
    let world_ = world(
        "protocol-row",
        &actions,
        &["!print:1\\topen   Put on the prompt    "],
        "",
        &nothing,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert!(
        seen.calls["fzf (rows offered)"]
            .contains("open   Go home    \nopen   Put on the prompt    \nread   Run mise    \n"),
        "{}",
        seen.calls["fzf (rows offered)"]
    );
    assert_eq!(
        (seen.code, seen.hand_back.as_str()),
        (0, "insert\tzs\n"),
        "{}",
        seen.err
    );
    // Cancelled: nothing, and no complaint.
    let world_ = world("protocol-cancel", &actions, &["!cancel"], "", &nothing);
    let seen = world_.binary_alone("zsh", &[]);
    assert_eq!(
        (
            seen.code,
            seen.out.as_str(),
            seen.err.as_str(),
            seen.hand_back.as_str()
        ),
        (0, "", "", "")
    );
    // And the picker is told to print one row: the three options come last.
    let asked = seen.calls["fzf"].lines().next().unwrap().to_string();
    assert!(
        asked.contains("\t--no-print-query\t--no-multi\t--no-print0\tNO_COLOR="),
        "{asked}"
    );
}

/// The targets offered are mise's own answer, and only a mise that succeeded has answered:
/// a list printed by one that then failed is not picked from.
#[test]
fn targets_from_a_mise_that_failed_are_not_offered() {
    let actions = action(
        "edit-one",
        "Edit a dotfile",
        "kind = \"open\"\npick = \"dotfile-targets\"\nrun = [\"mise\", \"-C\", \"{home}\", \"dot\", \"edit\", \"{arg}\"]",
    );
    let failing = |world: &World| {
        // Valid JSON, two targets, and exit status 1.
        world.write(
            "fake/mise.rules",
            "dot status --json\tstatus.json\t1\ntasks ls\ttasks.json\t0\n",
        );
    };
    let before = untouched(
        "targets-fail",
        &actions,
        &["Edit a dotfile", ".zshrc"],
        "y\n",
        &failing,
    );
    let world_ = world(
        "targets-fail",
        &actions,
        &["Edit a dotfile", ".zshrc"],
        "y\n",
        &failing,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert_eq!(
        (seen.code, seen.out.as_str()),
        (0, "cancelled: nothing ran\n"),
        "{}",
        seen.err
    );
    assert!(
        seen.err.contains("mise could not list the dotfile targets"),
        "{}",
        seen.err
    );
    let mise = &seen.calls["mise"];
    assert!(
        mise.contains("\tdot\tstatus\t--json\t"),
        "mise was asked: {mise}"
    );
    assert!(!mise.contains("\tdot\tedit\t"), "{mise}");
    // The second picker was never opened: there was nothing to offer.
    assert_eq!(
        seen.calls["fzf"].lines().count(),
        1,
        "{}",
        seen.calls["fzf"]
    );
    assert_eq!(seen.state, before.state);
    // The same list from a mise that succeeds is offered and used.
    let world_ = world(
        "targets-ok",
        &actions,
        &["Edit a dotfile", ".zshrc"],
        "",
        &nothing,
    );
    let seen = world_.binary_alone("zsh", &[]);
    assert!(
        seen.calls["mise"].contains("\tdot\tedit\t~/.zshrc\t"),
        "{}",
        seen.calls["mise"]
    );
}

/// At the question for a change, the command and the question go to a terminal that has
/// gone: nothing was shown, so the yes that is waiting is not a yes, and nothing runs.
#[test]
fn a_change_whose_question_cannot_be_shown_does_not_run() {
    let actions = action(
        "change",
        "Change something",
        "kind = \"change\"\nrun = [\"mise\", \"destroy\"]",
    ) + &action(
        "wsu",
        "Update through ws",
        "kind = \"change\"\nws = [\"update\"]",
    );
    for title in ["Change something", "Update through ws"] {
        let world_ = world("unshown", &actions, &[title], "y\ny\ny\n", &nothing);
        let mut command = world_.command("zsh", &[]);
        let mut child = command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Nobody reads what it prints; a yes is already typed.
        drop(child.stdout.take());
        {
            use std::io::Write;
            let _ = child.stdin.take().unwrap().write_all(b"y\ny\ny\n");
        }
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{title}: {err}");
        assert!(
            err.contains("could not be shown and asked about") && err.contains("nothing ran"),
            "{title}: {err}"
        );
        let ran = std::fs::read_to_string(world_.root.join("fake/mise.calls")).unwrap_or_default();
        let ran: Vec<&str> = ran
            .lines()
            .filter(|line| !line.contains("tasks\tls"))
            .collect();
        assert_eq!(ran, Vec::<&str>::new(), "{title}");
    }
}

/// A `change` on a runner that is never asked about is refused, end to end.
#[test]
fn a_change_that_nobody_would_ask_about_is_refused() {
    for (name, fields, runner) in [
        ("change-cd", "kind = \"change\"\ncd = \"{home}\"", "cd"),
        (
            "change-edit",
            "kind = \"change\"\nedit = \"{home}/x\"",
            "edit",
        ),
        (
            "change-doc",
            "kind = \"change\"\ndoc = \"README.md\"",
            "doc",
        ),
        ("change-text", "kind = \"change\"\ntext = [\"x\"]", "text"),
        // `kind` left out is `change`: the catalogue's default.
        ("default-kind-cd", "cd = \"{home}\"", "cd"),
    ] {
        let actions = action(name, "The one to pick", fields);
        refused(
            name,
            &actions,
            "The one to pick",
            &format!("its kind is `change`, and a `{runner}` action is never asked about"),
            &|world| {
                world.stand_in("ws-test-editor");
            },
        );
    }
}
