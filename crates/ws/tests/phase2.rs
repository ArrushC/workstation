//! Phase 2, stage 2.0: the behaviour of the commands that move first (completion, help,
//! actions), written down before any of them is ported, and the harness that will compare
//! the Rust with the Python when one is.
//!
//! Each case runs twice, in two separate worlds built by the same function
//! (`support/worlds.rs`): once as the Python started by itself, once through the binary.
//!
//! - While the binary forwards the command (today, for all of these), the second run is the
//!   path every shell takes now: the two must agree in everything observed.
//! - Once the binary answers the command itself, the same case becomes the differential
//!   test with no edit. Which it is, is observed on every run: the binary is given an
//!   interpreter that records being started, and a run in which it was never started is the
//!   Rust answering alone. The comparison is then of two implementations and cannot be of
//!   one twice. The binary's own lists (`NATIVE`, `FORWARDED`) are checked against what was
//!   observed, not relied on.
//! - When the Python no longer has the command, its side says so (`HANDED_ON`) and the case
//!   fails by name, until the command is named in `RECORDED`. From then on the case is a
//!   regression test of the Rust alone against the record the Python left: the snapshot
//!   its last run wrote. `complete` is the first (stage 2.1).
//!
//! The Python's output is also held to a snapshot (`fixtures/phase2/snapshots`), so the
//! behaviour to preserve is on record and a change to it is seen. `WS_BLESS=1` rewrites
//! the snapshots of the commands the Python still has; a rewritten snapshot is a reviewed
//! change, never a routine one. The snapshot of a `RECORDED` command is the Python's last
//! word and `WS_BLESS` leaves it alone: only `WS_BLESS_RECORDED=1` rewrites it, from the
//! Rust, for a change of behaviour the owner has approved. That rewrite is then the Rust's
//! own words (the TOML case loses the Python parser's reason), it writes only the
//! snapshot of the OS it runs on, so the `.windows.snap` files need a run on Windows too
//! (a temporary CI step that uploads them is how the first ones were recorded), and its
//! diff is reviewed line by line.

#[path = "support/worlds.rs"]
mod worlds;

#[path = "support/palette_cases.rs"]
mod palette_cases;

#[path = "support/open_cases.rs"]
mod open_cases;

use std::path::{Path, PathBuf};

use worlds::{Content, HANDED_ON, ROOT, Seen, World, differences, python};

/// Where a snapshot is valid. The fixture catalogue filters by OS, so `help` and `actions`
/// differ between the two, and so does any output that prints a path (separators). The
/// rest of completion does not. A `PerOs` case has two snapshots: `<name>.snap` for Unix
/// and `<name>.windows.snap` for Windows, each the Python's answer on that OS.
#[derive(Clone, Copy, PartialEq)]
enum Snapshot {
    Everywhere,
    PerOs,
    /// Compared between the two sides only (the real catalogue, which changes often).
    None,
}

struct Case {
    name: &'static str,
    shell: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    snapshot: Snapshot,
}

fn nothing(_: &World) {}

/// A world whose PATH is its own stand-ins and nothing of the machine's: what `backup`,
/// `services` and `debug` need before anything is started (`World::refuse_unless_isolated`).
fn closed(world: &World) {
    world.write("only-world-path", "");
}

/// Three projects under the default root, one of them two levels down; one known only to
/// the registry; one that zoxide remembers and nothing else does.
fn projects(world: &World) {
    world.project("home/projects/alpha");
    world.project("home/projects/beta tools");
    world.project("home/projects/group/gamma");
    world.project("elsewhere/delta");
    world.project("elsewhere/epsilon");
    let path = |name: &str| {
        world
            .root
            .join("elsewhere")
            .join(name)
            .display()
            .to_string()
    };
    // The registry as `ws open` writes it; zoxide as `query --list --score` prints it.
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"delta-0a1b2c\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  }}\n }}\n}}\n",
            path("delta").replace('\\', "\\\\")
        ),
    );
    world.write(
        "fake/zoxide.stdout",
        &format!(
            "  12.5 {}\n   3.0 {}\nnot a line zoxide prints\n",
            path("epsilon"),
            path("gone")
        ),
    );
}

fn mise_fails(world: &World) {
    world.write(
        "fake/mise.rules",
        "dot status\t\t1\ntasks ls\ttasks.json\t0\n",
    );
}

fn mise_prints_rubbish(world: &World) {
    world.write("fake/status.json", "not json\n");
}

fn with_tasks(world: &World) {
    world.write(
        "fake/tasks.json",
        "[{\"name\": \"lint\", \"description\": \"Run every check\", \"source\": \"tasks/lint\"}, {\"name\": \"python-env\", \"description\": \"the curated one replaces this\"}]\n",
    );
}

fn broken_prefs(world: &World) {
    projects(world);
    world.write("cfg/projects.toml", "roots = [\n");
}

/// A main worktree with two linked ones (one sharing its name), as `git worktree add`
/// leaves them: the main's `.git/worktrees/<name>/gitdir` names the linked one's `.git`
/// file, which names that directory back.
fn worktrees(world: &World) {
    world.project("home/projects/engine");
    let at = |path: &str| world.root.join(path).display().to_string();
    for (name, place) in [("fix", "home/wt/fix"), ("engine", "home/wt/other/engine")] {
        world.write(
            &format!("home/projects/engine/.git/worktrees/{name}/gitdir"),
            &format!("{}\n", at(&format!("{place}/.git"))),
        );
        world.write(
            &format!("home/projects/engine/.git/worktrees/{name}/HEAD"),
            "ref: refs/heads/topic\n",
        );
        world.write(
            &format!("{place}/.git"),
            &format!(
                "gitdir: {}\n",
                at(&format!("home/projects/engine/.git/worktrees/{name}"))
            ),
        );
    }
    // One whose directory is gone, and one whose record is unreadable.
    world.write(
        "home/projects/engine/.git/worktrees/gone/gitdir",
        &format!("{}\n", at("home/wt/gone/.git")),
    );
    std::fs::create_dir_all(world.root.join("home/projects/engine/.git/worktrees/empty")).unwrap();
}

/// Roots named in the preferences, one with `~`, one absolute, one that is not there; the
/// default root is then not looked at.
fn configured_roots(world: &World) {
    world.project("home/projects/not-looked-at");
    world.project("home/code/one");
    world.project("home/code/nested/two");
    world.project("home/code/nested/deeper/three"); // three levels: too deep
    world.project("home/code/.hidden/four");
    world.project("home/code/nested/.five");
    world.project("work/six");
    std::fs::create_dir_all(world.root.join("home/code/plain")).unwrap();
    world.write(
        "cfg/projects.toml",
        &format!(
            "roots = [\"~/code\", '{}', \"~/absent\"]\neditor = \"hx\"\n",
            world.root.join("work").display()
        ),
    );
}

/// What zoxide remembers: a directory inside a worktree, a directory that is a project by
/// a marker file, a plain directory, the home itself, a path that is gone.
fn zoxide_history(world: &World) {
    world.project("far/repo");
    std::fs::create_dir_all(world.root.join("far/repo/src/deep")).unwrap();
    world.write("far/marked/Cargo.toml", "[package]\n");
    world.write("far/make/Makefile", "all:\n");
    std::fs::create_dir_all(world.root.join("far/plain")).unwrap();
    let at = |path: &str| world.root.join(path).display().to_string();
    world.write(
        "fake/zoxide.stdout",
        &format!(
            "  40.0 {}\n  30.5 {}\n  20 {}\n  10.0 {}\n   5.0 {}\n   2.0 {}\n   1.0 {}\n",
            at("far/repo/src/deep"),
            at("far/marked"),
            at("far/make"),
            at("far/plain"),
            at("home"),
            at("far/gone"),
            at("far/repo"),
        ),
    );
}

fn zoxide_fails(world: &World) {
    projects(world);
    world.write("fake/zoxide.exit", "1\n");
}

/// The registry in the states it can be left in that both implementations read the same
/// way: not JSON, an entry whose directory is gone, an entry with no path.
fn registry_not_json(world: &World) {
    projects(world);
    world.write("state/workspaces.json", "{ not json\n");
}

fn registry_stale_entries(world: &World) {
    world.project("elsewhere/kept");
    let at = |name: &str| {
        world
            .root
            .join("elsewhere")
            .join(name)
            .display()
            .to_string()
            .replace('\\', "\\\\")
    };
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"kept-000000\": {{\"path\": \"{}\", \"opened\": \"x\"}},\n  \"gone-000000\": {{\"path\": \"{}\"}},\n  \"extra-000000\": {{\"path\": \"{}\", \"unknown\": [1, 2]}}\n }}\n}}\n",
            at("kept"),
            at("gone"),
            at("kept"),
        ),
    );
}

/// An entry with no path, or an empty one, names the directory the command runs in: here
/// the checkout, which discovery (unlike the catalogue) counts as a project.
fn registry_entry_without_a_path(world: &World) {
    world.project("home/projects/alpha");
    world.write(
        "state/workspaces.json",
        "{\"version\": 1, \"workspaces\": {\"a-000000\": {\"opened\": \"x\"}, \"b-000000\": {\"path\": \"\"}}}\n",
    );
}

/// Two projects with one name, from two sources, are one candidate.
fn same_name_twice(world: &World) {
    world.project("home/projects/app");
    world.project("home/projects/group/app");
    world.project("home/projects/group/tool");
}

/// Lines zoxide does not print but the reading of them is defined for: a score with no
/// path (which names the current directory), a line with no score, blanks, odd scores.
fn zoxide_odd_lines(world: &World) {
    world.project("home/projects/alpha");
    world.project("far/beta");
    world.write(
        "fake/zoxide.stdout",
        &format!(
            "no-score-here\n\n   \n  12.5\n-3 {0}\n1e2 {0}\nx {0}\ninf {0}\n",
            world.root.join("far").join("beta").display()
        ),
    );
}

/// Worktree records that name no directory: empty, and a bare name. Each names the
/// current directory.
fn worktree_records_naming_nothing(world: &World) {
    world.project("home/projects/engine");
    world.write("home/projects/engine/.git/worktrees/empty/gitdir", "\n");
    world.write(
        "home/projects/engine/.git/worktrees/bare/gitdir",
        "name-only\n",
    );
}

/// A linked worktree whose `.git` file names its main through `..`: the main's name is
/// then `..`, and the label says so.
fn worktree_main_through_dotdot(world: &World) {
    world.project("home/projects/engine");
    std::fs::create_dir_all(world.root.join("home/projects/engine/sub")).unwrap();
    let main = world.root.join("home/projects/engine");
    world.write(
        "home/projects/engine/.git/worktrees/fix/gitdir",
        &format!("{}\n", world.root.join("home/wt/fix/.git").display()),
    );
    world.write(
        "home/wt/fix/.git",
        &format!(
            "gitdir: {}\n",
            main.join("sub")
                .join("..")
                .join(".git")
                .join("worktrees")
                .join("fix")
                .display()
        ),
    );
}

/// A relative `gitdir:` that goes through a link to a main whose record is gone: the path
/// is resolved as far as it exists.
#[cfg(unix)]
fn worktree_relative_through_a_link(world: &World) {
    world.project("home/projects/other");
    std::os::unix::fs::symlink(
        world.root.join("home/projects/other"),
        world.root.join("home/projects/mainlink"),
    )
    .unwrap();
    world.write(
        "home/projects/fix/.git",
        "gitdir: ../mainlink/.git/worktrees/gone\n",
    );
}
#[cfg(not(unix))]
fn worktree_relative_through_a_link(_: &World) {}

fn roots_not_text(world: &World) {
    world.project("home/True/one");
    world.project("home/projects/default");
    world.write("cfg/projects.toml", "roots = [true]\n");
}

fn registry_workspaces_a_list(world: &World) {
    world.project("home/projects/alpha");
    world.write("state/workspaces.json", "{\"workspaces\": [\"a\"]}\n");
}

fn registry_workspaces_text(world: &World) {
    world.project("home/projects/alpha");
    world.write("state/workspaces.json", "{\"workspaces\": \"x\"}\n");
}

fn registry_empty_file(world: &World) {
    world.project("home/projects/alpha");
    world.write("state/workspaces.json", "");
}

fn status_files_empty_object(world: &World) {
    world.write("fake/status.json", "{\"files\": {}}\n");
}

fn status_files_empty_text(world: &World) {
    world.write("fake/status.json", "{\"files\": \"\"}\n");
}

fn status_files_an_object(world: &World) {
    world.write("fake/status.json", "{\"files\": {\"a\": 1}}\n");
}

fn status_good_but_mise_exits_badly(world: &World) {
    world.write(
        "fake/mise.rules",
        "dot status\tstatus.json\t1\ntasks ls\ttasks.json\t0\n",
    );
}

/// Cases whose fixture needs something only Unix has (a symbolic link, a file name that is
/// not Unicode). On Windows they are not run, and are not counted as run there.
///
/// `open-ro-preview-not-there`: a preview of a directory that does not exist. On Unix the
/// Python lists no tasks for it (mise cannot be started there, which it takes as a
/// failure); on Windows starting mise in a directory that is not there raises an error
/// the Python does not catch, and it stops with a traceback. The Rust answers alike on
/// both. So there is nothing of the Python's to compare with on Windows; what the Rust
/// prints there is held by `tests/open.rs`.
///
/// The two `…-backslash-in-a-name` cases: a `\` in a directory's name, which only Unix
/// allows.
const UNIX_ONLY: &[&str] = &[
    "complete-open-worktree-through-link",
    "open-ro-preview-not-there",
    "open-ro-list-backslash-in-a-name",
    "open-ro-names-backslash-in-a-name",
];

// --- stage 2.2: the catalogue, mise's tasks, projects -------------------------------------

/// The command is run from `place` (a path under the world's root), not from the checkout.
fn run_from(world: &World, place: &str) {
    std::fs::create_dir_all(world.root.join(place)).unwrap();
    world.write("cwd", place);
}

/// mise answers `tasks ls --json --local` from one file and `tasks ls --json` from another.
fn tasks_rules(world: &World, local: &str) {
    world.write(
        "fake/mise.rules",
        &format!("tasks ls --json --local\t{local}\ntasks ls\ttasks.json\t0\n"),
    );
}

/// The tool one fixture action requires is on PATH.
fn tool_present(world: &World) {
    world.stand_in("ws-test-no-such-tool");
}

/// Global tasks of every kind the listing treats differently: one an action already runs
/// (not listed twice), a hidden one, one from a file (not listed on Windows), ones with no
/// name, a description that is null, sources under the home and elsewhere, and values that
/// are not text where text is expected.
fn tasks_of_every_kind(world: &World) {
    let home = world.home().display().to_string().replace('\\', "\\\\");
    world.write(
        "fake/tasks.json",
        &format!(
            r#"[
 {{"name": "python-env", "description": "curated already", "source": "{home}/.config/mise/config.toml"}},
 {{"name": "lint", "description": "Run every check", "source": "{home}/.config/mise/tasks/lint", "file": "{home}/.config/mise/tasks/lint"}},
 {{"name": "fmt-all-files", "description": null, "source": "{home}/.config/mise/config.toml", "hide": false, "file": null}},
 {{"name": "secret", "description": "not shown", "hide": true}},
 {{"name": "", "description": "no name"}},
 {{"description": "no name key"}},
 {{"name": "elsewhere", "description": "", "source": "/opt/tasks/elsewhere"}},
 {{"name": "no-source", "description": 7}},
 {{"name": "home-itself", "source": "{home}"}},
 "not a task",
 3
]
"#
        ),
    );
}

/// A git project under the home with tasks of its own: a plain one, one whose name has
/// colons, one mise marks global (the checkout's, seen from here), a hidden one, one with
/// no description.
fn project_with_tasks(world: &World) {
    world.project("home/projects/app");
    run_from(world, "home/projects/app/src/deep");
    tasks_rules(world, "local.json\t0");
    with_tasks(world);
    let app = world
        .root
        .join("home/projects/app")
        .display()
        .to_string()
        .replace('\\', "\\\\");
    world.write(
        "fake/local.json",
        &format!(
            r#"[
 {{"name": "build", "description": "compile it", "source": "{app}/mise.toml"}},
 {{"name": "db:migrate:up", "description": "", "source": "{app}/mise.toml"}},
 {{"name": "lint", "description": "the checkout's", "global": true}},
 {{"name": "internal", "hide": true}},
 {{"name": "test"}}
]
"#
        ),
    );
}

/// A directory that is a project only because it holds a mise config; the command is run
/// two levels below it.
fn project_by_mise_config(world: &World) {
    world.write("home/work/tool/mise.toml", "[tasks.x]\nrun = \"true\"\n");
    run_from(world, "home/work/tool/a/b");
    tasks_rules(world, "local.json\t0");
    world.write(
        "fake/local.json",
        "[{\"name\": \"x\", \"description\": \"from mise.toml\"}]\n",
    );
}

/// A project whose config mise does not trust: mise fails and says so among other lines.
fn project_untrusted(world: &World) {
    world.project("home/projects/app");
    run_from(world, "home/projects/app");
    tasks_rules(world, "\t1\tlocal.err");
    world.write(
        "fake/local.err",
        "mise WARN  something else first\nmise ERROR Config files in ~/projects/app/mise.toml are not trusted.\nTrust them with `mise trust`.\n",
    );
}

/// The project's tasks cannot be listed, and mise's complaint does not mention trust.
fn project_tasks_fail(world: &World) {
    world.project("home/projects/app");
    run_from(world, "home/projects/app");
    tasks_rules(world, "\t3\tlocal.err");
    world.write("fake/local.err", "mise ERROR no such file\nmore\n");
}

/// The same, with nothing on stderr at all.
fn project_tasks_fail_silently(world: &World) {
    world.project("home/projects/app");
    run_from(world, "home/projects/app");
    tasks_rules(world, "\t1");
}

/// mise prints something that is not a list of tasks for the project.
fn project_tasks_unreadable(world: &World) {
    world.project("home/projects/app");
    run_from(world, "home/projects/app");
    tasks_rules(world, "local.json\t0");
    world.write("fake/local.json", "mise: not json\n");
}

/// Run from the home itself, and from a directory under it that is no project: neither
/// has tasks of its own, and mise is not asked for any.
fn in_the_home(world: &World) {
    run_from(world, "home");
    tasks_rules(world, "local.json\t0");
    world.write("fake/local.json", "[{\"name\": \"never-asked\"}]\n");
}

fn in_a_plain_directory(world: &World) {
    run_from(world, "home/notes/2026");
    tasks_rules(world, "local.json\t0");
    world.write("fake/local.json", "[{\"name\": \"never-asked\"}]\n");
}

/// mise is nowhere: not among the world's stand-ins and not on the machine's PATH.
fn no_mise(world: &World) {
    world.write("only-world-path", "");
    for name in ["mise", "mise.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(name));
    }
}

fn no_mise_in_a_project(world: &World) {
    no_mise(world);
    world.project("home/projects/app");
    run_from(world, "home/projects/app");
}

fn tasks_not_json(world: &World) {
    world.write("fake/tasks.json", "this is not json\n");
}

fn tasks_an_object(world: &World) {
    world.write("fake/tasks.json", "{\"name\": \"lint\", \"tasks\": []}\n");
}

fn tasks_empty_output(world: &World) {
    world.write("fake/tasks.json", "");
}

/// A catalogue whose entries have every fault the loader names without refusing the
/// entry: a duplicate id, a kind and a shell that are not ones, a group that is not
/// declared, no runner, two runners, `pick` without `run`.
fn faulty_entries(world: &World) {
    world.write(
        "home/.config/mise/scripts/ws/actions.toml",
        r#"[groups]
order = ["main", "other"]
main = "Main"
other = "Other things"

[synonyms]
fix = ["repair"]

[[action]]
id = "one"
title = "The first"
desc = "is fine"
group = "main"
kind = "read"
alias = "one"
run = ["true"]

[[action]]
id = "one"
title = "The same id again"
group = "main"
kind = "read"
alias = "one-again"
run = ["true"]

[[action]]
id = "bad-kind"
title = "A kind that is not one"
group = "main"
kind = "destroy"
alias = "bad-kind"
run = ["true"]

[[action]]
id = "bad-shell"
title = "A shell that is not one"
group = "main"
kind = "read"
shells = ["fish", "zsh"]
alias = "bad-shell"
run = ["true"]

[[action]]
id = "no-group"
title = "A group nobody declared"
group = "nowhere"
kind = "read"
alias = "no-group"
run = ["true"]

[[action]]
id = "default-group"
title = "No group at all"
kind = "read"
alias = "default-group"
run = ["true"]

[[action]]
id = "no-runner"
title = "Nothing to run"
group = "other"
kind = "info"
alias = "no-runner"

[[action]]
id = "two-runners"
title = "Two ways to run"
group = "other"
kind = "change"
alias = "two-runners"
run = ["true"]
task = "lint"
insert = "zs"

[[action]]
id = "pick-alone"
title = "A picker and nothing to give it to"
group = "other"
kind = "open"
alias = "pick-alone"
pick = "dotfile-targets"
ws = ["status"]

[[action]]
id = "it's"
title = "An id with a quote in it"
group = "it's"
kind = "it's \"so\""
alias = "quote"
run = ["true"]
"#,
    );
}

/// A catalogue that uses what the model allows and the fixture does not: an alias longer
/// than the name column, a description that begins with the alias, one with nothing to
/// fold, tabs and hyphens to fold at, a group in `order` that has no heading and one with
/// a heading that is not in `order`, placeholders in every runner, `wsh` set against the
/// default, a note for two shells, text that is not ASCII.
fn rich_catalogue(world: &World) {
    world.write(
        "home/.config/mise/scripts/ws/actions.toml",
        r#"[groups]
order = ["first", "unnamed", "last"]
first = "First things"
last = "Last things"
unlisted = "Never printed"

[synonyms]
zeta = ["omega"]
alpha = ["beta", "gamma"]
beta = ["delta"]

[[action]]
id = "long-alias"
title = "Long"
desc = "its name is wider than the column, so the description starts on the next line and is folded there"
group = "first"
kind = "read"
alias = "ws reconcile --apply --yes"
run = ["mise", "-C", "{home}", "dot", "status", "--json"]

[[action]]
id = "alias-prefix"
title = "Prefix"
desc = "wsx:   the alias and a colon are dropped from the front; a well-known re-run of non-interactive long-running things -- with dashes --and a/very/long/path/that/cannot/be/broken/anywhere/at/all/so/it/is/cut"
group = "first"
kind = "change"
alias = "wsx"
keywords = ["alpha", "Prefix"]
run = ["{repo}/scripts/x.sh", "{state}/x", "a b", "it's", "{arg}"]
pick = "dotfile-targets"

[[action]]
id = "no-desc"
title = "No description"
group = "first"
kind = "open"
alias = "nd"
cd = "{state}/somewhere else"

[[action]]
id = "title-shown"
title = "Shown by its title"
desc = "has no alias but says wsh\tand a tab"
group = "unnamed"
kind = "info"
wsh = true
text = ["x"]

[[action]]
id = "alias-hidden"
title = "Has an alias and is hidden"
group = "unnamed"
kind = "read"
alias = "hidden"
wsh = false
ws = ["status", "--json", "two words"]

[[action]]
id = "edits"
title = "Édite un fichier"
desc = "café: naïve, 日本語 text"
group = "last"
kind = "open"
alias = "édite"
keywords = ["omega"]
edit = "{home}//x/./y.toml"

[[action]]
id = "in-unlisted"
title = "In a group that is not in order"
group = "unlisted"
kind = "read"
alias = "unlisted"
doc = "docs/x.md"

[[action]]
id = "task-plain"
title = "A task with arguments"
group = "last"
kind = "change"
alias = "tp"
task = "deploy"
task_args = ["--to", "{home}/x y"]

[[note]]
title = "Two shells"
shells = ["nu", "pwsh"]
text = ["only there"]

[[note]]
text = ["a note with no title"]

[[note]]
title = "No text"
"#,
    );
}

fn real_catalogue(world: &World) {
    std::fs::copy(
        worlds::repo().join("scripts/ws/actions.toml"),
        world.checkout().join("scripts/ws/actions.toml"),
    )
    .unwrap();
}

const CASES: &[Case] = &[
    // --- completion ----------------------------------------------------------------------
    Case {
        name: "complete-nothing-typed",
        shell: "zsh",
        args: &["complete"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-empty-word",
        shell: "zsh",
        args: &["complete", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-re",
        shell: "zsh",
        args: &["complete", "re"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-no-match",
        shell: "zsh",
        args: &["complete", "zz"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-hidden-subcommands",
        shell: "zsh",
        args: &["complete", "ba"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-projects",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-prefix",
        shell: "bash",
        args: &["complete", "open", "b"],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-no-projects",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-flags",
        shell: "zsh",
        args: &["complete", "open", "--"],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-flag-prefix",
        shell: "zsh",
        args: &["complete", "open", "--l"],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-after-a-flag",
        shell: "zsh",
        args: &["complete", "open", "--cd", "a"],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-broken-prefs",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: broken_prefs,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-resume-projects",
        shell: "zsh",
        args: &["complete", "resume", ""],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-resume-flags",
        shell: "zsh",
        args: &["complete", "resume", "--"],
        setup: projects,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-reconcile-flags",
        shell: "zsh",
        args: &["complete", "reconcile", "--"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-reconcile-flag-prefix",
        shell: "zsh",
        args: &["complete", "reconcile", "--re"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-reconcile-word",
        shell: "zsh",
        args: &["complete", "reconcile", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-edit-targets",
        shell: "zsh",
        args: &["complete", "edit", ""],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-prefix",
        shell: "zsh",
        args: &["complete", "edit", "~/.zsh"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-diff-targets",
        shell: "nu",
        args: &["complete", "diff", "~/.g"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-flag",
        shell: "zsh",
        args: &["complete", "edit", "--"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-mise-fails",
        shell: "zsh",
        args: &["complete", "edit", ""],
        setup: mise_fails,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-mise-rubbish",
        shell: "zsh",
        args: &["complete", "edit", ""],
        setup: mise_prints_rubbish,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-runs",
        shell: "zsh",
        args: &["complete", "runs", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-runs-prefix",
        shell: "zsh",
        args: &["complete", "runs", "s"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-bench",
        shell: "zsh",
        args: &["complete", "bench", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-backup",
        shell: "pwsh",
        args: &["complete", "backup", "r"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-debug",
        shell: "zsh",
        args: &["complete", "debug", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-services",
        shell: "zsh",
        args: &["complete", "services", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-health",
        shell: "zsh",
        args: &["complete", "health", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-status",
        shell: "zsh",
        args: &["complete", "status", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-apply",
        shell: "zsh",
        args: &["complete", "apply", "--"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-unknown-command",
        shell: "zsh",
        args: &["complete", "nosuch", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-third-word",
        shell: "zsh",
        args: &["complete", "runs", "show", ""],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    // --- discovery, through completion -----------------------------------------------------
    Case {
        name: "complete-open-worktrees",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: worktrees,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-worktree-prefix",
        shell: "zsh",
        args: &["complete", "open", "engine-"],
        setup: worktrees,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-configured-roots",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: configured_roots,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-zoxide",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: zoxide_history,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-zoxide-fails",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: zoxide_fails,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-registry-not-json",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: registry_not_json,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-registry-stale",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: registry_stale_entries,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-registry-no-path",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: registry_entry_without_a_path,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-same-name",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: same_name_twice,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-resume-worktrees",
        shell: "nu",
        args: &["complete", "resume", "e"],
        setup: worktrees,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "complete-open-zoxide-odd-lines",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: zoxide_odd_lines,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-worktree-records-empty",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: worktree_records_naming_nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-worktree-dotdot",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: worktree_main_through_dotdot,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-worktree-through-link",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: worktree_relative_through_a_link,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-roots-not-text",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: roots_not_text,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-registry-workspaces-list",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: registry_workspaces_a_list,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-registry-workspaces-text",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: registry_workspaces_text,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-open-registry-empty-file",
        shell: "zsh",
        args: &["complete", "open", ""],
        setup: registry_empty_file,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-files-empty-object",
        shell: "zsh",
        args: &["complete", "edit", ""],
        setup: status_files_empty_object,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-files-empty-text",
        shell: "zsh",
        args: &["complete", "edit", ""],
        setup: status_files_empty_text,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-files-an-object",
        shell: "zsh",
        args: &["complete", "edit", ""],
        setup: status_files_an_object,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "complete-edit-mise-exits-badly",
        shell: "zsh",
        args: &["complete", "edit", "~/.z"],
        setup: status_good_but_mise_exits_badly,
        snapshot: Snapshot::PerOs,
    },
    // --- help: the cheatsheet, per shell --------------------------------------------------
    Case {
        name: "help-zsh",
        shell: "zsh",
        args: &["help"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-bash",
        shell: "bash",
        args: &["help"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-nu",
        shell: "nu",
        args: &["help"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-pwsh",
        shell: "pwsh",
        args: &["help"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-no-shell",
        shell: "",
        args: &["help"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-extra-words",
        shell: "zsh",
        args: &["help", "reconcile"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "usage-long",
        shell: "zsh",
        args: &["--help"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    Case {
        name: "usage-short",
        shell: "zsh",
        args: &["-h"],
        setup: nothing,
        snapshot: Snapshot::Everywhere,
    },
    // --- actions: the catalogue as a list --------------------------------------------------
    Case {
        name: "actions",
        shell: "zsh",
        args: &["actions"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-json",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-json-pwsh",
        shell: "pwsh",
        args: &["actions", "--json"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-words",
        shell: "zsh",
        args: &["actions", "dotfiles"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-synonym",
        shell: "zsh",
        args: &["actions", "--json", "fix"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-two-words",
        shell: "zsh",
        args: &["actions", "python", "rebuild"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-no-match",
        shell: "zsh",
        args: &["actions", "zzzz"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-with-tasks",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: with_tasks,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-mise-fails",
        shell: "zsh",
        args: &["actions"],
        setup: |w| w.write("fake/mise.rules", "tasks ls\t\t1\n"),
        snapshot: Snapshot::PerOs,
    },
    // --- the real catalogue: the two sides against each other, no snapshot -----------------
    // --- stage 2.2: more of the catalogue, tasks and projects ---------------------------------
    Case {
        name: "help-faulty-entries",
        shell: "zsh",
        args: &["help"],
        setup: faulty_entries,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-rich-zsh",
        shell: "zsh",
        args: &["help"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-rich-nu",
        shell: "nu",
        args: &["help"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-rich-pwsh",
        shell: "pwsh",
        args: &["help"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-rich-no-shell",
        shell: "",
        args: &["help"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-nu",
        shell: "nu",
        args: &["actions"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-bash-json",
        shell: "bash",
        args: &["actions", "--json"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-no-shell",
        shell: "",
        args: &["actions"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-flags-ignored",
        shell: "zsh",
        args: &["actions", "--nope", "dotfiles", "--json", "--help"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-case-insensitive",
        shell: "zsh",
        args: &["actions", "DOTFILES", "Reconcile"],
        setup: nothing,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-tool-present",
        shell: "zsh",
        args: &["actions"],
        setup: tool_present,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-tasks-of-every-kind",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: tasks_of_every_kind,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-tasks-of-every-kind-text",
        shell: "pwsh",
        args: &["actions", "task"],
        setup: tasks_of_every_kind,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-no-mise",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: no_mise,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-no-mise-in-a-project",
        shell: "zsh",
        args: &["actions"],
        setup: no_mise_in_a_project,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "help-no-mise",
        shell: "zsh",
        args: &["help"],
        setup: no_mise,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-tasks-not-json",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: tasks_not_json,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-tasks-an-object",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: tasks_an_object,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-tasks-empty-output",
        shell: "zsh",
        args: &["actions"],
        setup: tasks_empty_output,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-tasks",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: project_with_tasks,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-tasks-text",
        shell: "nu",
        args: &["actions", "project"],
        setup: project_with_tasks,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-by-mise-config",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: project_by_mise_config,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-untrusted",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: project_untrusted,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-tasks-fail",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: project_tasks_fail,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-tasks-fail-silently",
        shell: "zsh",
        args: &["actions"],
        setup: project_tasks_fail_silently,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-project-tasks-unreadable",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: project_tasks_unreadable,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-in-the-home",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: in_the_home,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-in-a-plain-directory",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: in_a_plain_directory,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-faulty-entries",
        shell: "zsh",
        args: &["actions"],
        setup: faulty_entries,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-faulty-entries-json",
        shell: "pwsh",
        args: &["actions", "--json"],
        setup: faulty_entries,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-rich",
        shell: "zsh",
        args: &["actions"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-rich-json",
        shell: "nu",
        args: &["actions", "--json"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-rich-synonyms",
        shell: "zsh",
        args: &["actions", "delta"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "actions-rich-synonym-chain",
        shell: "zsh",
        args: &["actions", "gamma"],
        setup: rich_catalogue,
        snapshot: Snapshot::PerOs,
    },
    Case {
        name: "real-help-zsh",
        shell: "zsh",
        args: &["help"],
        setup: real_catalogue,
        snapshot: Snapshot::None,
    },
    Case {
        name: "real-help-bash",
        shell: "bash",
        args: &["help"],
        setup: real_catalogue,
        snapshot: Snapshot::None,
    },
    Case {
        name: "real-help-nu",
        shell: "nu",
        args: &["help"],
        setup: real_catalogue,
        snapshot: Snapshot::None,
    },
    Case {
        name: "real-help-pwsh",
        shell: "pwsh",
        args: &["help"],
        setup: real_catalogue,
        snapshot: Snapshot::None,
    },
    Case {
        name: "real-actions-json",
        shell: "zsh",
        args: &["actions", "--json"],
        setup: real_catalogue,
        snapshot: Snapshot::None,
    },
    Case {
        name: "real-actions",
        shell: "pwsh",
        args: &["actions"],
        setup: real_catalogue,
        snapshot: Snapshot::None,
    },
];

/// How many cases stage 2.3 added and compared with the Python while it existed
/// (`palette_cases::CASES`), and how many snapshots the Python wrote for them; the usage
/// text's cases are older and are held with them (`none_of_stage_2_3s_cases_or_records_has_been_dropped`).
const STAGE_2_3_CASES: usize = 87;
const STAGE_2_3_RECORDS: usize = 156;
const USAGE_CASES: usize = 2;
/// How many cases of `ws open` were compared with the Python while it had `open`
/// (`open_cases::CASES`: stages 2.4a and 2.4b), and how many snapshots it wrote for them
/// (`none_of_the_open_cases_or_their_records_has_been_dropped`).
const STAGE_2_4_CASES: usize = 88;
const STAGE_2_4_RECORDS: usize = 173;

/// Every case: the first stages' table and stage 2.3's.
fn cases() -> impl Iterator<Item = &'static Case> + Clone {
    CASES
        .iter()
        .chain(palette_cases::CASES)
        .chain(open_cases::CASES)
}

/// The route of a command line, as the plan names them (section 6b).
fn route(args: &[&str]) -> &'static str {
    match args.first().copied() {
        None => "palette",
        Some("-h" | "--help") => "usage",
        Some("_preview") => "_preview",
        Some(first) => ws::cli::NATIVE
            .iter()
            .chain(ws::cli::FORWARDED)
            .find(|name| **name == first)
            .copied()
            .unwrap_or("palette"),
    }
}

/// Deliberate differences between the two implementations, each as narrow as it can be
/// made and each approved by the owner. A case not named here is compared exactly.
///
/// `TOML_REASON`: an unreadable `projects.toml` is reported on stderr as
/// `ws: <file>: <the parser's reason> (ignored)` and then ignored. The reason is the TOML
/// parser's own wording, and Python's parser and Rust's word it differently. What is held
/// equal: that there is exactly this one line, the file it names, the "(ignored)", the exit
/// status, the candidates printed and everything else observed. What is not: the reason's
/// text, which must only be there. Nothing else on stderr is excused, in this case or any.
const TOML_REASON: &[&str] = &["complete-open-broken-prefs"];

/// The same allowance where `ws open` says the line more than once: the Python reads
/// `projects.toml` once for the projects and once more to see what holds workspaces, and
/// says what is wrong with it each time; the Rust reads it at the same places and says it
/// as often. Held: that there are exactly this many lines, each of the one shape, and
/// everything else. Excused: the parser's wording, in each.
/// (On Windows nothing holds workspaces, so the second reading is never made: once.)
const TOML_REASON_REPEATED: &[(&str, usize)] = &[
    (
        "open-ro-list-broken-prefs",
        if cfg!(windows) { 1 } else { 2 },
    ),
    (
        "open-ro-list-prefs-with-bom",
        if cfg!(windows) { 1 } else { 2 },
    ),
    // A preview reads it for the project, for what holds workspaces, and for which are
    // live: three times.
    (
        "open-ro-preview-prefs-with-bom",
        if cfg!(windows) { 1 } else { 3 },
    ),
];

/// `stderr` as `count` lines of the one shape, the reason replaced in each.
fn without_toml_reasons(stderr: &str, count: usize) -> Result<String, String> {
    let lines: Vec<&str> = stderr.split_inclusive('\n').collect();
    if lines.len() != count {
        return Err(format!("not exactly {count} lines: {stderr:?}"));
    }
    lines.into_iter().map(without_toml_reason).collect()
}

/// `COULD_NOT_START`: a program an action names is not there. Both implementations print
/// the command, start nothing and exit 127. The Python then says nothing; the Rust says
/// why on stderr, in one line that begins as written here (the rest is the operating
/// system's reason). Held equal: everything else. Approved with stage 2.3.
const COULD_NOT_START: &[(&str, &str)] = &[
    (
        "palette-pick-absent",
        "ws: could not start ws-test-no-such-program: ",
    ),
    (
        "palette-pick-edit-absent",
        "ws: could not start ws-test-editor: ",
    ),
];

/// `NOT_OFFERED`: the picker printed something that is not one of its rows (a picker that
/// has been tampered with). Both implementations run nothing and exit 1. The Python looks
/// the text up as an action id and says `no action '<text>'`; the Rust reads only a row's
/// number and says the answer was not one of the rows. Held equal: everything else.
const NOT_OFFERED: &[(&str, &str, &str)] = &[(
    "palette-pick-tampered",
    "ws: no action 'mise -C / dot apply --yes'\n",
    "ws: the picker answered \"mise -C / dot apply --yes x\", which is not one of the rows it was given: nothing ran\n",
)];

/// Cases where the palette itself is the Rust's and the action picked is a `ws` command
/// the binary still forwards: a Python is started, on purpose, for that command alone.
///
/// None from 0.1.17: the one case (`palette-pick-forwarded-command`, named when `runs`
/// was forwarded) picks `ws runs list`, which the binary now answers itself, and it is
/// held to the same record as every other palette case.
const FORWARDS_WHAT_WAS_PICKED: &[&str] = &[];

const ONE_ROW: [&str; 3] = ["--no-print-query", "--no-multi", "--no-print0"];

/// A session name ends `-` and six hexadecimal digits of a hash of the project's resolved
/// path. The two sides of a case run in two directories, so for one project those six
/// digits differ between them, and only they do: each such ending is replaced with
/// `-<digits>` in what `ws open` printed and in what it asked of other programs. That the
/// digits are the right ones is not held here (it cannot be, across two paths) but where
/// both implementations name the same path: `tests/open.rs`.
fn settle_session_digits(seen: &mut Seen) {
    fn settle(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while at < bytes.len() {
            let is_digits = bytes[at] == b'-'
                && at + 7 <= bytes.len()
                && bytes[at + 1..at + 7]
                    .iter()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
                && bytes
                    .get(at + 7)
                    .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'-' && *b != b'_');
            if is_digits {
                out.push_str("-<digits>");
                at += 7;
            } else {
                // (Whole characters: `at` is only ever advanced past ASCII or a character.)
                let c = text[at..].chars().next().unwrap();
                out.push(c);
                at += c.len_utf8();
            }
        }
        out
    }
    seen.out = settle(&seen.out);
    seen.err = settle(&seen.err);
    for record in seen.calls.values_mut() {
        *record = settle(record);
    }
    // A fixture's registry is keyed by session names: the same file in two worlds differs
    // in those digits before anything is run. Settled in what is compared, never on disk.
    settle_state_digits(&mut seen.state);
}

fn settle_state_digits(state: &mut std::collections::BTreeMap<String, (Content, u32)>) {
    let mut probe = Seen {
        code: 0,
        out: String::new(),
        err: String::new(),
        calls: Default::default(),
        hand_back: String::new(),
        state: Default::default(),
    };
    for (content, _) in state.values_mut() {
        if let Content::File(bytes) = content
            && let Ok(text) = std::str::from_utf8(bytes)
        {
            probe.out = text.to_string();
            settle_session_digits(&mut probe);
            *bytes = std::mem::take(&mut probe.out).into_bytes();
        }
    }
}

/// What a stand-in picker was asked: the command it was given for previews names the
/// program that started it and a scratch directory, which differ between any two runs. That
/// one argument is replaced; every other argument is compared as it is.
fn settle_picker_calls(seen: &mut Seen) {
    let Some(record) = seen.calls.get_mut("fzf") else {
        return;
    };
    let settled: Vec<String> = record
        .lines()
        .map(|line| {
            let mut fields: Vec<&str> = line.split('\t').collect();
            if let Some(at) = fields.iter().position(|field| *field == "--preview")
                && at + 1 < fields.len()
            {
                fields[at + 1] = "<the preview command> {1}";
            }
            // The Rust ends a picker of numbered rows with three options that fix what
            // fzf prints (one row, nothing else): approved with stage 2.3. They are taken
            // out here, together and only as those three, so that every other argument of
            // the two programs is compared as it is.
            if let Some(at) = fields
                .windows(ONE_ROW.len())
                .position(|window| window == ONE_ROW)
            {
                fields.drain(at..at + ONE_ROW.len());
            }
            fields.join("\t")
        })
        .collect();
    *record = settled.join("\n") + "\n";
}
const REASON: &str = "<the parser's reason>";

/// `stderr` with the parser's reason replaced, if it is exactly the one line that carries
/// one; otherwise what is wrong with it.
fn without_toml_reason(stderr: &str) -> Result<String, String> {
    let line = stderr
        .strip_suffix('\n')
        .filter(|line| !line.contains('\n'))
        .ok_or_else(|| format!("not exactly one line: {stderr:?}"))?;
    let (before, rest) = line
        .split_once("projects.toml: ")
        .ok_or_else(|| format!("does not name projects.toml: {line:?}"))?;
    let reason = rest
        .strip_suffix(" (ignored)")
        .ok_or_else(|| format!("does not end \" (ignored)\": {line:?}"))?;
    if !before.starts_with("ws: ") || reason.trim().is_empty() {
        return Err(format!("not `ws: <file>: <reason> (ignored)`: {line:?}"));
    }
    Ok(format!("{before}projects.toml: {REASON} (ignored)\n"))
}

/// The two task listings are asked of mise at the same moment, by both implementations
/// (two threads in the Python, two in the Rust), so which of the two stand-ins writes its
/// line in the call record first is not decided by either program and changes from run to
/// run. Those two lines, and only those, are put in one order (the checkout's listing
/// first) before anything is compared or recorded. Every other line keeps its place: a
/// call that is missing, repeated, or made with other arguments is still a difference.
fn settle_simultaneous_calls(seen: &mut Seen) {
    let Some(record) = seen.calls.get_mut("mise") else {
        return;
    };
    let is_local = |line: &str| line.starts_with("tasks\tls\t--json\t--local\t");
    let is_global = |line: &str| line.starts_with("-C\t") && line.contains("\ttasks\tls\t--json\t");
    let mut lines: Vec<&str> = record.lines().collect();
    for i in 1..lines.len() {
        if is_local(lines[i - 1]) && is_global(lines[i]) {
            lines.swap(i - 1, i);
            let settled = lines.join("\n") + "\n";
            *record = settled;
            return;
        }
    }
}

fn render(seen: &Seen) -> String {
    let mut text = format!("exit: {}\n--- stdout\n{}", seen.code, seen.out);
    text.push_str(&format!("--- stderr\n{}", seen.err));
    text.push_str(&format!("--- hand-back\n{}", seen.hand_back));
    for (name, calls) in &seen.calls {
        text.push_str(&format!("--- calls to {name}\n{calls}"));
    }
    text
}

fn snapshot_file(case: &Case) -> PathBuf {
    let suffix = if case.snapshot == Snapshot::PerOs && cfg!(windows) {
        "windows.snap"
    } else {
        "snap"
    };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/phase2/snapshots")
        .join(format!("{}.{suffix}", case.name))
}

/// Commands whose Python is deleted (the plan's step 4), with the release that took them.
/// Their cases are no longer a comparison of two programs: the binary is run alone and
/// held to the snapshot the Python wrote before it went. Everything the comparison held
/// is still held, against that record: stdout, stderr, the exit status, the calls to
/// mise and zoxide, the hand-back, that no Python is started and that nothing is written.
///
/// `complete`: native from 0.1.12; its Python removed after 0.1.12 was pinned, deployed
/// and accepted (2026-12-08). `help`, `actions`: native from 0.1.13; their Python removed
/// after 0.1.13 was pinned, deployed and accepted (2026-12-09).
///
/// A case on the real catalogue has no snapshot (the catalogue changes with the tree, and
/// a record of it would be stale at the next edit): for those what is still held is what
/// needs no record, that the binary answers alone, exits 0, says nothing on stderr,
/// prints the catalogue's own entries, asks mise for nothing (`help`) or once for the
/// checkout's tasks (`actions`), and writes nothing. What the real catalogue must print
/// is held by `tests/catalog.rs`.
///
/// `health` and the routes that are not command names, `palette`, `_preview` and `usage`:
/// native from 0.1.14; their Python (`palette.py`, `catalog.py`, the dispatcher's `health`
/// branch and usage text) removed after 0.1.14 was pinned, deployed and accepted
/// (2026-12-10). Their 87 cases keep the 156 snapshots the Python wrote. Where a person is
/// needed the stand-in picker and the typed answers are the same as they were for the
/// Python. The differences from the Python that the owner approved are still excused, and
/// only those, each checked for its exact shape before it is excused (`COULD_NOT_START`,
/// `NOT_OFFERED`, the three picker options of `settle_picker_calls`). One case still
/// starts a Python on purpose: see `FORWARDS_WHAT_WAS_PICKED`.
///
/// `open`: native whole from 0.1.16; its Python (the parser, the dispatcher's branch and
/// everything in `workspace.py` that opened, listed, previewed, laid out, typed or edited
/// preferences) removed at stage 2.4c, after 0.1.16 was pinned, deployed and accepted
/// (2026-12-13). Its cases (`open_cases::CASES`) keep the snapshots the Python wrote for
/// the forms that only read and for the help, usage errors and a name that matches
/// nothing. What `open` does when it acts is on record elsewhere, as transcripts
/// (`tests/open_reference.rs`).
const RECORDED: &[&str] = &[
    "complete", "help", "actions", "health", "palette", "_preview", "usage", "open",
];

/// The stderr section of a rendered run, with the TOML parser's reason replaced.
fn render_without_toml_reason(rendered: &str) -> Result<String, String> {
    let (before, rest) = rendered
        .split_once("--- stderr\n")
        .ok_or("no stderr section")?;
    let (stderr, after) = rest
        .split_once("--- hand-back\n")
        .ok_or("no hand-back section")?;
    Ok(format!(
        "{before}--- stderr\n{}--- hand-back\n{after}",
        without_toml_reason(stderr)?
    ))
}

/// A case of a `RECORDED` command: the Rust alone, against the Python's last answer.
fn run_recorded(case: &Case) -> Vec<String> {
    let mut problems = Vec::new();
    if cfg!(not(unix)) && UNIX_ONLY.contains(&case.name) {
        return problems;
    }
    let pristine = World::build(case.name, "pristine", &case.setup);
    let mut before = pristine.binary_alone(case.shell, &["--version"]).state;
    let world = World::build(case.name, "rust", &case.setup);
    let mut seen = world.binary_alone(case.shell, case.args);
    settle_simultaneous_calls(&mut seen);
    settle_picker_calls(&mut seen);
    if route(case.args) == "open" {
        // As when the two were compared live: a session name's six digits are a hash of the
        // world's own path, so they differ between the two worlds here and from the world
        // the record was made in. Settled in what is compared, never on disk.
        settle_session_digits(&mut seen);
        settle_state_digits(&mut before);
    }
    if FORWARDS_WHAT_WAS_PICKED.contains(&case.name) {
        // The palette is the Rust's; what was picked is a command the binary forwards. With
        // only the trap to start, it must have started it once, for that command alone.
        let trap = seen.calls.get("python-trap").cloned().unwrap_or_default();
        if trap.lines().count() != 1 || !trap.contains("ws.py\truns\tlist") {
            problems.push(format!(
                "{}: the binary alone should have started a Python once, for `runs list`: {trap:?}",
                case.name
            ));
        }
        // What the record holds is that command's own answer, which is still the Python's
        // to give: the same run with the real interpreter to forward to. Without one on
        // this machine that half cannot be run (the lint job's and CI's runs have one).
        let Some(python) = python() else {
            eprintln!(
                "{}: no Python 3.11+ to forward `runs list` to: only the hand-over was checked",
                case.name
            );
            return problems;
        };
        seen = World::build(case.name, "forwarding", &case.setup)
            .binary(&python, case.shell, case.args);
        settle_simultaneous_calls(&mut seen);
        settle_picker_calls(&mut seen);
    } else if seen.calls.contains_key("python-trap") {
        problems.push(format!(
            "{}: the binary started a Python for a command it alone has",
            case.name
        ));
    }
    // The approved differences in wording, each held to its exact shape and then put as
    // the record has it, so that everything else is still compared whole.
    if let Some((_, begins)) = COULD_NOT_START.iter().find(|(name, _)| *name == case.name) {
        let one_line = seen.err.ends_with('\n') && seen.err.lines().count() == 1;
        if !seen.err.starts_with(begins) || !one_line {
            problems.push(format!(
                "{}: stderr should be one line beginning {begins:?} (the Python said nothing): {:?}",
                case.name, seen.err
            ));
        }
        seen.err.clear();
    }
    if let Some((_, python_said, rust_says)) =
        NOT_OFFERED.iter().find(|(name, _, _)| *name == case.name)
    {
        if seen.err != *rust_says {
            problems.push(format!(
                "{}: stderr should be {rust_says:?}: {:?}",
                case.name, seen.err
            ));
        }
        seen.err = python_said.to_string();
    }
    if seen.state != before {
        let changed: Vec<&String> = seen
            .state
            .iter()
            .filter(|(path, entry)| before.get(*path) != Some(entry))
            .map(|(path, _)| path)
            .chain(before.keys().filter(|path| !seen.state.contains_key(*path)))
            .collect();
        problems.push(format!(
            "{}: the Rust changed state: {changed:?}",
            case.name
        ));
    }
    if case.snapshot == Snapshot::None {
        // The real catalogue: no record to hold it to (see `RECORDED`). What is held is
        // what must be so whatever the catalogue says: it is read (an entry every tree
        // has, `ws reconcile`, is in what is printed), mise is not asked by `help` and is
        // asked exactly once, for the checkout's tasks, by `actions` (the world's command
        // is run from the checkout, which is no project).
        if seen.code != 0 || !seen.err.is_empty() {
            problems.push(format!(
                "{}: exit {}, stderr {:?}",
                case.name, seen.code, seen.err
            ));
        }
        if !seen.out.contains("reconcile") {
            problems.push(format!(
                "{}: the real catalogue's own actions are not in what was printed ({} bytes)",
                case.name,
                seen.out.len()
            ));
        }
        let asked: Vec<&str> = seen
            .calls
            .get("mise")
            .map(|record| record.lines().collect())
            .unwrap_or_default();
        let as_expected = match route(case.args) {
            "help" => asked.is_empty(),
            _ => {
                asked.len() == 1
                    && asked[0].contains("\ttasks\tls\t--json\t")
                    && !asked[0].contains("--local")
            }
        };
        if !as_expected {
            problems.push(format!("{}: mise was asked: {asked:?}", case.name));
        }
        return problems;
    }
    let file = snapshot_file(case);
    let mut now = render(&seen);
    if std::env::var_os("WS_BLESS_RECORDED").is_some() {
        std::fs::write(&file, &now).unwrap();
        return problems;
    }
    let mut kept = match std::fs::read_to_string(&file) {
        Ok(kept) => kept.replace("\r\n", "\n"),
        Err(_) => {
            problems.push(format!(
                "{}: the Python's record is missing at {}",
                case.name,
                file.display()
            ));
            return problems;
        }
    };
    // The one approved difference in wording (see `TOML_REASON`): the record has the
    // Python parser's reason, the Rust its own. Both must have the one line's exact shape.
    if TOML_REASON.contains(&case.name) {
        for (who, text) in [("the record", &mut kept), ("the Rust", &mut now)] {
            match render_without_toml_reason(text) {
                Ok(masked) => *text = masked,
                Err(why) => problems.push(format!("{}: {who}'s stderr is {why}", case.name)),
            }
        }
    }
    // The same allowance where `ws open` says the line more than once (see
    // `TOML_REASON_REPEATED`): the record and the Rust must each have exactly that many
    // lines of the one shape; only the parser's wording in them is excused.
    if let Some((_, count)) = TOML_REASON_REPEATED
        .iter()
        .find(|(name, _)| *name == case.name)
    {
        for (who, text) in [("the record", &mut kept), ("the Rust", &mut now)] {
            let masked = text
                .split_once("--- stderr\n")
                .and_then(|(before, rest)| {
                    let (stderr, after) = rest.split_once("--- hand-back\n")?;
                    Some((before, stderr, after))
                })
                .ok_or_else(|| "missing its stderr section".to_string())
                .and_then(|(before, stderr, after)| {
                    Ok(format!(
                        "{before}--- stderr\n{}--- hand-back\n{after}",
                        without_toml_reasons(stderr, *count)?
                    ))
                });
            match masked {
                Ok(masked) => *text = masked,
                Err(why) => problems.push(format!("{}: {who}'s stderr is {why}", case.name)),
            }
        }
    }
    if kept != now {
        let (kept_lines, now_lines): (Vec<&str>, Vec<&str>) =
            (kept.lines().collect(), now.lines().collect());
        let first = (0..kept_lines.len().max(now_lines.len()))
            .find(|i| kept_lines.get(*i) != now_lines.get(*i))
            .unwrap_or(0);
        problems.push(format!(
            "{}: the Rust is not what the Python recorded ({}).\n  first difference at line \
             {}:\n    recorded: {:?}\n    now:      {:?}\n  The record is the Python's last \
             answer. A change of behaviour here needs the owner's approval; \
             WS_BLESS_RECORDED=1 then rewrites it for review.\n--- now, whole\n{now}",
            case.name,
            file.display(),
            first + 1,
            kept_lines.get(first),
            now_lines.get(first)
        ));
    }
    problems
}

fn run(case: &Case, python: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    if cfg!(not(unix)) && UNIX_ONLY.contains(&case.name) {
        return problems;
    }
    let of_open = route(case.args) == "open";
    let pristine = World::build(case.name, "pristine", &case.setup);
    let mut before = pristine.binary_alone(case.shell, &["--version"]).state;
    if of_open {
        settle_state_digits(&mut before);
    }

    let a = World::build(case.name, "python", &case.setup);
    if of_open {
        // Before anything is started: an `open` case reaches only its own stand-ins. The
        // machine's herdr-core, zellij, zoxide and mise must not be findable from it.
        assert!(
            a.root.join("only-world-path").exists(),
            "{}: an `open` case must keep the machine's PATH out (open_cases::isolated)",
            case.name
        );
    }
    let mut old = a.python(python, case.shell, case.args);
    settle_simultaneous_calls(&mut old);
    settle_picker_calls(&mut old);
    if of_open {
        settle_session_digits(&mut old);
    }
    if old.err.contains(HANDED_ON) {
        return vec![format!(
            "{}: the Python no longer has this command. Map the case to the Rust test that \
             holds its guarantee, then remove it.",
            case.name
        )];
    }

    // Who answers for the binary is found out, not read from a list: the binary is first
    // run where the only interpreter it could start is one that records the call and exits
    // 97. If that interpreter was never started, the binary answered by itself and that run
    // is the Rust side. If it was, the binary forwards this, and the comparison is with the
    // binary forwarding to the real Python, in a world of its own. This holds for the routes
    // that are not command names too (`ws --help`, the palette).
    let probe = World::build(case.name, "probe", &case.setup);
    let mut probed = probe.binary_alone(case.shell, case.args);
    settle_simultaneous_calls(&mut probed);
    settle_picker_calls(&mut probed);
    if of_open {
        settle_session_digits(&mut probed);
    }
    let forwards_the_pick = FORWARDS_WHAT_WAS_PICKED.contains(&case.name);
    let native = !probed.calls.contains_key("python-trap");
    let which = route(case.args);
    if forwards_the_pick {
        // The palette is the Rust's; what was picked is a command it forwards. The trap
        // must have been started for that command and for nothing else.
        let trap = probed.calls.get("python-trap").cloned().unwrap_or_default();
        if trap.lines().count() != 1 || !trap.contains("ws.py\truns\tlist") {
            problems.push(format!(
                "{}: the binary alone should have started a Python once, for `runs list`: {trap:?}",
                case.name
            ));
        }
    } else if (ws::cli::NATIVE.contains(&which) || ws::cli::ROUTES.contains(&which)) && !native {
        problems.push(format!(
            "{}: `{which}` is listed as native, but the binary started a Python for it",
            case.name
        ));
    }
    if of_open {
        // Stage 2.4b: `open` is the binary's, all of it. (In stage 2.4a three forms were
        // and the rest were forwarded; the cases keep the names they were recorded under,
        // `open-ro-…` and `open-fwd-…`, and every one of them is now answered with no
        // Python started.)
        assert!(
            case.name.starts_with("open-ro-") || case.name.starts_with("open-fwd-"),
            "{}: an `open` case is named open-ro-… or open-fwd-…",
            case.name
        );
        if !native {
            problems.push(format!(
                "{}: `open` is the binary's, and it started a Python for this form",
                case.name
            ));
        }
    } else if ws::cli::FORWARDED.contains(&which) && native {
        problems.push(format!(
            "{}: `{which}` is listed as forwarded, but the binary answered without a Python",
            case.name
        ));
    }
    let new = if native {
        probed
    } else {
        let mut forwarded =
            World::build(case.name, "binary", &case.setup).binary(python, case.shell, case.args);
        settle_simultaneous_calls(&mut forwarded);
        settle_picker_calls(&mut forwarded);
        if of_open {
            settle_session_digits(&mut forwarded);
        }
        forwarded
    };
    let sides = if native {
        "the Rust"
    } else if forwards_the_pick {
        "the Rust (forwarding what was picked)"
    } else {
        "the binary (forwarding)"
    };
    // The snapshot keeps the Python's own words; the comparison of the two sides excuses
    // only what is named in `TOML_REASON`, and only when both sides have that exact shape.
    let snapshot_of = render(&old);
    let (mut old, mut new) = (old, new);
    if native && TOML_REASON.contains(&case.name) {
        for (who, seen) in [("the Python", &mut old), (sides, &mut new)] {
            match without_toml_reason(&seen.err) {
                Ok(masked) => seen.err = masked,
                Err(why) => problems.push(format!("{}: {who}'s stderr is {why}", case.name)),
            }
        }
    }
    if let Some((_, count)) = TOML_REASON_REPEATED
        .iter()
        .find(|(name, _)| native && *name == case.name)
    {
        for (who, seen) in [("the Python", &mut old), (sides, &mut new)] {
            match without_toml_reasons(&seen.err, *count) {
                Ok(masked) => seen.err = masked,
                Err(why) => problems.push(format!("{}: {who}'s stderr is {why}", case.name)),
            }
        }
    }
    if let Some((_, begins)) = COULD_NOT_START.iter().find(|(name, _)| *name == case.name) {
        let one_line = new.err.ends_with('\n') && new.err.lines().count() == 1;
        if !old.err.is_empty() || !new.err.starts_with(begins) || !one_line {
            problems.push(format!(
                "{}: stderr should be nothing from the Python and one line beginning {begins:?} \
                 from the Rust: {:?} and {:?}",
                case.name, old.err, new.err
            ));
        }
        new.err.clear();
    }
    if let Some((_, python_says, rust_says)) =
        NOT_OFFERED.iter().find(|(name, _, _)| *name == case.name)
    {
        if old.err != *python_says || new.err != *rust_says {
            problems.push(format!(
                "{}: stderr should be {python_says:?} from the Python and {rust_says:?} from \
                 the Rust: {:?} and {:?}",
                case.name, old.err, new.err
            ));
        }
        old.err.clear();
        new.err.clear();
    }
    for difference in differences("the Python", &old, sides, &new) {
        problems.push(format!("{}: {difference}", case.name));
    }

    // Neither side may leave anything behind: nothing in the home, the checkout, the state
    // or the configuration, and no scratch directory (they are made inside the world).
    for (who, seen) in [("the Python", &old), (sides, &new)] {
        if seen.state != before {
            let changed: Vec<&String> = seen
                .state
                .iter()
                .filter(|(path, entry)| before.get(*path) != Some(entry))
                .map(|(path, _)| path)
                .chain(before.keys().filter(|path| !seen.state.contains_key(*path)))
                .collect();
            problems.push(format!("{}: {who} changed state: {changed:?}", case.name));
        }
    }

    if case.snapshot != Snapshot::None {
        let file = snapshot_file(case);
        let now = snapshot_of;
        if std::env::var_os("WS_BLESS").is_some() {
            std::fs::write(&file, &now).unwrap();
        } else {
            match std::fs::read_to_string(&file) {
                Ok(kept) if kept.replace("\r\n", "\n") == now => {}
                Ok(kept) => {
                    let (kept_lines, now_lines): (Vec<&str>, Vec<&str>) =
                        (kept.lines().collect(), now.lines().collect());
                    let first = (0..kept_lines.len().max(now_lines.len()))
                        .find(|i| kept_lines.get(*i) != now_lines.get(*i))
                        .unwrap_or(0);
                    problems.push(format!(
                        "{}: the Python's behaviour is not the snapshot's ({}).\n  first \
                         difference at line {}:\n    snapshot: {:?}\n    now:      {:?}\n  If \
                         the Python was changed on purpose, WS_BLESS=1 rewrites the snapshots \
                         for review; otherwise this is a regression.\n--- now, whole\n{now}",
                        case.name,
                        file.display(),
                        first + 1,
                        kept_lines.get(first),
                        now_lines.get(first)
                    ));
                }
                Err(_) => problems.push(format!(
                    "{}: no snapshot at {} (WS_BLESS=1 writes it, for review)",
                    case.name,
                    file.display()
                )),
            }
        }
    }
    problems
}

fn run_all(prefix: &str) {
    // A recorded case needs no Python; the others are skipped without one (as before).
    let python = python();
    let mut problems = Vec::new();
    let mut ran = 0;
    for case in cases().filter(|case| case.name.starts_with(prefix)) {
        if RECORDED.contains(&route(case.args)) {
            problems.extend(run_recorded(case));
        } else if let Some(python) = &python {
            problems.extend(run(case, python));
        }
        ran += 1;
    }
    assert!(ran > 0, "no case is named {prefix}*");
    assert!(problems.is_empty(), "\n{}", problems.join("\n\n"));
}

/// Completion is the binary's alone (stage 2.1): every case is the Rust against the
/// record the Python left, and needs no Python to run.
#[test]
fn completion_is_what_the_python_recorded() {
    let cases = CASES.iter().filter(|c| c.name.starts_with("complete-"));
    assert!(cases.clone().count() >= 56);
    for case in cases {
        assert!(
            RECORDED.contains(&route(case.args)),
            "{}: not a recorded command",
            case.name
        );
    }
    run_all("complete-");
}

/// A difference from the record is seen. (Not run while the records are being rewritten:
/// it puts one case's answer against another's record on purpose, and must never be the
/// one that writes a record.)
#[test]
fn a_recorded_case_fails_when_the_rust_differs_from_the_record() {
    if std::env::var_os("WS_BLESS_RECORDED").is_some() {
        return;
    }
    let case = CASES.iter().find(|c| c.name == "complete-re").unwrap();
    assert!(run_recorded(case).is_empty());
    // The same case against another case's record: a different answer is a problem.
    let other = Case {
        name: "complete-no-match",
        shell: case.shell,
        args: case.args,
        setup: case.setup,
        snapshot: case.snapshot,
    };
    let problems = run_recorded(&other);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("not what the Python recorded")),
        "{problems:#?}"
    );
}

/// `ws help` is the binary's alone (stage 2.2): each case is the Rust against the record
/// the Python left.
#[test]
fn help_is_what_the_python_recorded() {
    assert_recorded("help-", 12);
    run_all("help-");
}

/// The usage text (`ws --help`, `ws -h`) is the binary's alone (0.1.14; its Python removed
/// with stage 2.3's): the Rust against what the Python printed.
#[test]
fn usage_is_as_recorded_and_the_same_through_the_binary() {
    assert_recorded("usage-", USAGE_CASES);
    run_all("usage-");
}

/// Stage 2.3, the binary's alone since its Python was removed: every case below is the
/// Rust against the Python's last answer. The palette with nobody at a terminal: the lines
/// the Python listed.
#[test]
fn the_palette_lists_what_the_python_lists() {
    assert_recorded("palette-list-", 18);
    run_all("palette-list-");
}

/// A person at the picker: what is offered, the preview of the row chosen, what is asked,
/// what is run and how it ends, as the Python did it.
#[test]
fn a_pick_does_what_the_python_did() {
    assert_recorded("palette-pick-", 40);
    run_all("palette-pick-");
}

/// fzf's callback, in the forms the Python's pickers use.
#[test]
fn a_preview_callback_prints_what_the_python_printed() {
    assert_recorded("preview-", 14);
    run_all("preview-");
}

/// `ws health`: the report's rows mapped to repairs, with and without a person.
#[test]
fn the_health_picker_does_what_the_python_did() {
    assert_recorded("health-", 15);
    run_all("health-");
}

/// Stage 2.3's cases and the Python's records of them are all still here: as many cases
/// as were compared with the Python while it existed, each with the snapshot (or the two,
/// one an operating system) it wrote, and each run by one of the tests above.
#[test]
fn none_of_stage_2_3s_cases_or_records_has_been_dropped() {
    let routes = ["palette", "_preview", "health"];
    let ours: Vec<&Case> = palette_cases::CASES.iter().collect();
    assert_eq!(ours.len(), STAGE_2_3_CASES);
    for case in &ours {
        assert!(routes.contains(&route(case.args)), "{}", case.name);
    }
    // Nothing of those routes is anywhere else, but for the usage text's two older cases.
    let elsewhere: Vec<&str> = CASES
        .iter()
        .filter(|case| routes.contains(&route(case.args)) || route(case.args) == "usage")
        .map(|case| case.name)
        .collect();
    assert_eq!(elsewhere.len(), USAGE_CASES, "{elsewhere:?}");
    assert!(elsewhere.iter().all(|name| name.starts_with("usage-")));
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/snapshots");
    let mut records = 0;
    for case in &ours {
        assert!(case.snapshot != Snapshot::None, "{}: no record", case.name);
        let mut files = vec![format!("{}.snap", case.name)];
        if case.snapshot == Snapshot::PerOs && !UNIX_ONLY.contains(&case.name) {
            files.push(format!("{}.windows.snap", case.name));
        }
        for file in files {
            assert!(dir.join(&file).is_file(), "{file} is missing");
            records += 1;
        }
        let run_by = ["palette-list-", "palette-pick-", "preview-", "health-"]
            .iter()
            .filter(|prefix| case.name.starts_with(**prefix))
            .count();
        assert_eq!(run_by, 1, "{}: run by {run_by} of the tests", case.name);
    }
    assert_eq!(records, STAGE_2_3_RECORDS);
}

/// Stage 2.4a. The three forms of `ws open` that only read, answered by the binary alone:
/// what the Python prints, asks of other programs and exits with, case by case.
#[test]
fn open_lists_what_the_python_lists() {
    assert!(
        cases()
            .filter(|c| c.name.starts_with("open-ro-list"))
            .count()
            >= 24
    );
    run_all("open-ro-list");
}

#[test]
fn open_names_what_the_python_names() {
    assert!(
        cases()
            .filter(|c| c.name.starts_with("open-ro-names"))
            .count()
            >= 6
    );
    run_all("open-ro-names");
}

#[test]
fn open_previews_what_the_python_previews() {
    assert!(
        cases()
            .filter(|c| c.name.starts_with("open-ro-preview"))
            .count()
            >= 30
    );
    run_all("open-ro-preview");
}

/// The forms of `ws open` that stage 2.4a forwarded (the help, usage errors, a name that
/// matches nothing): the binary's own now, and what it answers is what the Python
/// answers, case by case.
#[test]
fn open_answers_what_it_used_to_forward() {
    assert!(cases().filter(|c| c.name.starts_with("open-fwd-")).count() >= 20);
    run_all("open-fwd-");
}

/// Stage 2.4c removed the Python these cases were compared with. None of them is gone:
/// each is still run, by one of the four tests above, as the Rust against the snapshot the
/// Python wrote (or the two, one an operating system), and no snapshot was rewritten.
#[test]
fn none_of_the_open_cases_or_their_records_has_been_dropped() {
    let ours: Vec<&Case> = open_cases::CASES.iter().collect();
    assert_eq!(ours.len(), STAGE_2_4_CASES);
    let prefixes = [
        "open-ro-list",
        "open-ro-names",
        "open-ro-preview",
        "open-fwd-",
    ];
    for case in &ours {
        assert_eq!(route(case.args), "open", "{}", case.name);
        assert!(
            prefixes.iter().any(|prefix| case.name.starts_with(prefix)),
            "{}: run by none of the four tests",
            case.name
        );
    }
    assert!(RECORDED.contains(&"open"));
    // No case of `open` is anywhere else (completion of `ws open …` is `complete`'s).
    assert!(
        CASES
            .iter()
            .chain(palette_cases::CASES)
            .all(|case| route(case.args) != "open")
    );
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/snapshots");
    let mut records = 0;
    for case in &ours {
        assert!(case.snapshot != Snapshot::None, "{}: no record", case.name);
        let mut files = vec![format!("{}.snap", case.name)];
        if case.snapshot == Snapshot::PerOs && !UNIX_ONLY.contains(&case.name) {
            files.push(format!("{}.windows.snap", case.name));
        }
        for file in files {
            assert!(dir.join(&file).is_file(), "{file}: the record is gone");
            records += 1;
        }
    }
    assert_eq!(records, STAGE_2_4_RECORDS);
    // And nothing in that directory named for `open` belongs to no case.
    let kept = std::fs::read_dir(&dir)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("open-")
        })
        .count();
    assert_eq!(kept, STAGE_2_4_RECORDS);
}

/// `ws actions` is the binary's alone (stage 2.2).
#[test]
fn actions_are_what_the_python_recorded() {
    assert_recorded("actions", 37);
    run_all("actions");
}

/// The real catalogue through the binary alone: no record (see `RECORDED`).
#[test]
fn the_real_catalogue_is_answered_by_the_binary_alone() {
    assert_recorded("real-", 6);
    run_all("real-");
}

/// Every case of that prefix is of a command the Python no longer has, and there are as
/// many as there were when its Python was deleted: none has been dropped.
fn assert_recorded(prefix: &str, at_least: usize) {
    let cases: Vec<&Case> = cases().filter(|c| c.name.starts_with(prefix)).collect();
    assert!(cases.len() >= at_least, "{prefix}: {} cases", cases.len());
    for case in cases {
        assert!(
            RECORDED.contains(&route(case.args)),
            "{}: not a recorded command",
            case.name
        );
    }
}

// --- the cases themselves ------------------------------------------------------------------

#[test]
fn every_case_has_its_snapshot_and_every_snapshot_its_case() {
    let mut names: Vec<&str> = cases().map(|case| case.name).collect();
    names.sort();
    let unique: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len(), "two cases share a name");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/snapshots");
    let mut kept: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter_map(|name| name.strip_suffix(".snap").map(str::to_string))
        .collect();
    kept.sort();
    // One snapshot a case, and a second, the Python's answer on Windows, where the answer
    // differs by OS (unless the case is not run on Windows at all).
    let mut wanted = std::collections::BTreeSet::new();
    for case in cases().filter(|case| case.snapshot != Snapshot::None) {
        wanted.insert(case.name.to_string());
        if case.snapshot == Snapshot::PerOs && !UNIX_ONLY.contains(&case.name) {
            wanted.insert(format!("{}.windows", case.name));
        }
    }
    let wanted: Vec<String> = wanted.into_iter().collect();
    assert_eq!(kept, wanted);
}

/// The one reordering the comparison makes is of the two simultaneous task listings, and
/// of nothing else.
#[test]
fn only_the_two_simultaneous_listings_are_put_in_order() {
    let seen_with = |record: &str| {
        let world = World::build("settle", "x", &nothing);
        let mut seen = world.binary_alone("zsh", &["--version"]);
        seen.calls.insert("mise".to_string(), record.to_string());
        settle_simultaneous_calls(&mut seen);
        seen.calls["mise"].clone()
    };
    let global = "-C\t/h\ttasks\tls\t--json\tNO_COLOR=1\n";
    let local = "tasks\tls\t--json\t--local\tNO_COLOR=1\n";
    assert_eq!(
        seen_with(&format!("{local}{global}")),
        format!("{global}{local}")
    );
    assert_eq!(
        seen_with(&format!("{global}{local}")),
        format!("{global}{local}")
    );
    // Anything else is left exactly as recorded: other calls, a missing one, a repeat.
    for record in [
        "dot\tstatus\t--json\tNO_COLOR=1\n-C\t/h\tdot\tstatus\n".to_string(),
        local.to_string(),
        format!("{local}{local}"),
        format!("{local}-C\t/h\ttasks\tls\tNO_COLOR=1\n"),
        format!("{local}-C\t/h\trun\tx\n"),
    ] {
        assert_eq!(seen_with(&record), record);
    }
}

/// Every command these cases cover is one the binary knows, and none is taken for search
/// words: the route of each case is its command.
#[test]
fn every_case_is_of_a_command_the_binary_knows() {
    for case in cases() {
        let which = route(case.args);
        let expected = match case.args.first().copied() {
            // The palette: no words, or words that begin with no command.
            _ if case.name.starts_with("palette-") => "palette",
            Some("-h" | "--help") => "usage",
            Some(first) => first,
            None => unreachable!("{}: no words, and not a palette case", case.name),
        };
        assert_eq!(which, expected, "{}", case.name);
    }
}

/// The one excused difference is as narrow as it says: the reason's wording, and nothing
/// around it.
#[test]
fn the_toml_reason_allowance_excuses_only_the_reason() {
    let python = "ws: <ROOT>/cfg/projects.toml: Invalid value (at end of document) (ignored)\n";
    let rust = "ws: <ROOT>/cfg/projects.toml: unclosed array, expected `]` (at byte 9) (ignored)\n";
    assert_eq!(without_toml_reason(python), without_toml_reason(rust));
    assert!(without_toml_reason(python).unwrap().contains(REASON));
    // Another file, no "(ignored)", no reason, a second line, another prefix, nothing at
    // all: none of these is the line, so none is excused.
    let other_file = "ws: <ROOT>/cfg/backup.toml: bad (ignored)\n";
    assert!(without_toml_reason(other_file).is_err());
    assert_ne!(
        without_toml_reason("ws: <ROOT>/other/projects.toml: bad (ignored)\n"),
        without_toml_reason(python)
    );
    for not_it in [
        "ws: <ROOT>/cfg/projects.toml: bad\n",
        "ws: <ROOT>/cfg/projects.toml:  (ignored)\n",
        "ws: <ROOT>/cfg/projects.toml: bad (ignored)\nTraceback (most recent call last):\n",
        "warning: <ROOT>/cfg/projects.toml: bad (ignored)\n",
        "ws: <ROOT>/cfg/projects.toml: bad (ignored)",
        "",
    ] {
        assert!(without_toml_reason(not_it).is_err(), "{not_it:?}");
    }
    // And it is one case, by name.
    assert_eq!(TOML_REASON, ["complete-open-broken-prefs"]);
}

// --- the harness, held to what it claims ---------------------------------------------------

/// Two worlds built by one function are equal in content and separate on disk.
#[test]
fn two_worlds_are_built_alike_and_share_nothing() {
    let a = World::build("isolation", "a", &projects);
    let b = World::build("isolation", "b", &projects);
    assert_ne!(a.root, b.root);
    let (seen_a, seen_b) = (
        a.binary_alone("zsh", &["--version"]),
        b.binary_alone("zsh", &["--version"]),
    );
    assert_eq!(seen_a.state, seen_b.state);
    assert!(seen_a.state.contains_key("state/workspaces.json"));
    assert!(
        seen_a.state.contains_key("state/"),
        "directories are entries"
    );
    // A write in one is seen there, and only there.
    a.write("state/only-here", "x\n");
    let (after_a, after_b) = (
        a.binary_alone("zsh", &["--version"]),
        b.binary_alone("zsh", &["--version"]),
    );
    assert!(after_a.state.contains_key("state/only-here"));
    assert!(!after_b.state.contains_key("state/only-here"));
    let found = differences("a", &after_a, "b", &after_b);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("state: state/only-here"), "{found:#?}");
}

/// The one normalisation replaces a world's own path and nothing else: a different path
/// under the root, a different number and a different word are all still differences.
#[test]
fn normalisation_hides_only_the_worlds_own_path() {
    let a = World::build("normalise", "a", &nothing);
    let b = World::build("normalise", "b", &nothing);
    let native = |world: &World, tail: &str| format!("{}{tail}", world.root.display());
    assert_eq!(
        a.normalise(&native(&a, "/home/x")),
        format!("{ROOT}/home/x")
    );
    assert_eq!(
        a.normalise(&native(&a, "/home/x")),
        b.normalise(&native(&b, "/home/x"))
    );
    // The same path as JSON writes it on Windows, and with forward slashes.
    let slashes = a.root.display().to_string().replace('\\', "/");
    assert_eq!(a.normalise(&format!("{slashes}/y")), format!("{ROOT}/y"));
    let doubled = a.root.display().to_string().replace('\\', "\\\\");
    assert_eq!(
        a.normalise(&format!("\"{doubled}\"")),
        format!("\"{ROOT}\"")
    );
    assert_eq!(a.normalise("line\r\nline\r\n"), "line\nline\n");
    // What it must not hide.
    for (left, right) in [
        (native(&a, "/home/one"), native(&b, "/home/two")),
        ("3 file(s)".to_string(), "4 file(s)".to_string()),
        (
            "reconcile record".to_string(),
            "reconcile resume".to_string(),
        ),
        (
            "/tmp/elsewhere/a".to_string(),
            "/tmp/elsewhere/b".to_string(),
        ),
        (
            "2026-12-07T10:00:00".to_string(),
            "2026-12-07T10:00:01".to_string(),
        ),
    ] {
        assert_ne!(a.normalise(&left), b.normalise(&right), "{left} / {right}");
    }
    // Another world's path is not this world's to replace.
    assert_ne!(a.normalise(&native(&b, "/x")), format!("{ROOT}/x"));
}

/// Each kind of difference is reported by name: status, both streams, the hand-back, a
/// stand-in's calls, a file's content, a file's mode, a file only one side has.
#[test]
fn every_kind_of_difference_is_reported() {
    let world = World::build("differences", "a", &nothing);
    let base = world.binary_alone("zsh", &["--version"]);
    let changed = |change: &dyn Fn(&mut Seen)| {
        let mut other = world.binary_alone("zsh", &["--version"]);
        change(&mut other);
        differences("a", &base, "b", &other)
    };
    assert!(changed(&|_| {}).is_empty());
    type Change<'a> = &'a dyn Fn(&mut Seen);
    let cases: [(&str, Change); 8] = [
        ("exit status", &|s| s.code = 3),
        ("stdout", &|s| s.out.push('x')),
        ("stderr", &|s| s.err.push_str("warning\n")),
        ("hand-back (WS_OUT)", &|s| {
            s.hand_back = "cd\t/x\n".to_string()
        }),
        ("calls to mise", &|s| {
            s.calls
                .insert("mise".to_string(), "dot\tstatus\n".to_string());
        }),
        ("state: home/.config/mise/README.md", &|s| {
            s.state.get_mut("home/.config/mise/README.md").unwrap().0 =
                Content::File(b"changed".to_vec());
        }),
        ("state: home/.config/mise/README.md", &|s| {
            s.state.get_mut("home/.config/mise/README.md").unwrap().1 = 0o600;
        }),
        ("state: state/new", &|s| {
            s.state
                .insert("state/new".to_string(), (Content::File(Vec::new()), 0o644));
        }),
    ];
    for (want, change) in cases {
        let found = changed(change);
        assert_eq!(found.len(), 1, "{want}: {found:#?}");
        assert!(found[0].starts_with(want), "{want}: {found:#?}");
    }
    // An empty directory one side made, and a link to somewhere else, are differences too.
    std::fs::create_dir_all(world.root.join("state").join("runs")).unwrap();
    let found = differences("a", &base, "b", &world.binary_alone("zsh", &["--version"]));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("state: state/runs/"), "{found:#?}");
    std::fs::remove_dir(world.root.join("state").join("runs")).unwrap();
    #[cfg(unix)]
    {
        let link = world.root.join("state").join("link");
        std::os::unix::fs::symlink("one", &link).unwrap();
        let one = world.binary_alone("zsh", &["--version"]);
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("two", &link).unwrap();
        let two = world.binary_alone("zsh", &["--version"]);
        let found = differences("a", &one, "b", &two);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].contains("(link to one)") && found[0].contains("(link to two)"));
    }
}

/// Files left behind are compared as the bytes they are. Two files that differ only in an
/// invalid UTF-8 sequence, or only in their line endings, are different files; a text
/// decoding would have shown the first pair as the same replacement character, and a
/// line-ending normalisation would have hidden the second.
#[test]
fn files_are_compared_byte_for_byte() {
    let state_of = |name: &str, bytes: &[u8]| {
        let world = World::build("bytes", name, &nothing);
        std::fs::write(world.root.join("state").join("blob"), bytes).unwrap();
        world.binary_alone("zsh", &["--version"])
    };
    let same = differences(
        "a",
        &state_of("same-a", b"caf\xc3\xa9\n"),
        "b",
        &state_of("same-b", b"caf\xc3\xa9\n"),
    );
    assert!(same.is_empty(), "{same:#?}");
    for (name, left, right) in [
        ("invalid-utf8", &b"name \xff\n"[..], &b"name \xfe\n"[..]),
        ("lone-continuation", b"\x80", b"\xbf"),
        ("truncated-sequence", b"caf\xc3", b"caf\xe2"),
        ("crlf", b"one\r\ntwo\r\n", b"one\ntwo\n"),
        ("one-crlf", b"one\ntwo\r\n", b"one\ntwo\n"),
        ("final-newline", b"one\n", b"one"),
        ("nul", b"a\0b", b"ab"),
    ] {
        let found = differences(
            "a",
            &state_of(&format!("{name}-a"), left),
            "b",
            &state_of(&format!("{name}-b"), right),
        );
        assert_eq!(found.len(), 1, "{name}: {found:#?}");
        assert!(
            found[0].starts_with("state: state/blob"),
            "{name}: {found:#?}"
        );
    }
    // The two invalid sequences are shown as what they are, not as one replacement mark.
    let found = differences(
        "a",
        &state_of("shown-a", b"\xff"),
        "b",
        &state_of("shown-b", b"\xfe"),
    );
    assert!(
        found[0].contains("[ff]") && found[0].contains("[fe]"),
        "{found:#?}"
    );

    // The one thing replaced in a file is the world's own path, as bytes, and only that:
    // a registry naming a project under each world is the same registry; one naming a
    // different project is not; and bytes around the path are kept as they are.
    let registry = |name: &str, project: &str, ending: &[u8]| {
        let world = World::build("bytes", name, &nothing);
        let mut bytes = world.root.join(project).display().to_string().into_bytes();
        bytes.extend_from_slice(ending);
        std::fs::write(world.root.join("state").join("blob"), bytes).unwrap();
        world.binary_alone("zsh", &["--version"])
    };
    let (a, b) = (
        registry("root-a", "alpha", b"\xff\r\n"),
        registry("root-b", "alpha", b"\xff\r\n"),
    );
    assert!(differences("a", &a, "b", &b).is_empty());
    assert_eq!(
        a.state["state/blob"].0,
        Content::File(
            [
                ROOT.as_bytes(),
                std::path::MAIN_SEPARATOR_STR.as_bytes(),
                b"alpha\xff\r\n"
            ]
            .concat()
        )
    );
    let other = registry("root-c", "beta", b"\xff\r\n");
    assert_eq!(differences("a", &a, "c", &other).len(), 1);
    let ending = registry("root-d", "alpha", b"\xff\n");
    assert_eq!(differences("a", &a, "d", &ending).len(), 1);
}

/// A directory's permission bits are compared on Unix: one side making a private
/// directory 0755 where the other makes it 0700 is a difference. (On Windows the bits are
/// not a thing a directory has; access there is by ACL, which this harness does not read.)
#[cfg(unix)]
#[test]
fn directory_permissions_are_compared() {
    use std::os::unix::fs::PermissionsExt;
    let with_mode = |name: &str, mode: u32| {
        let world = World::build("dir-mode", name, &nothing);
        let dir = world.root.join("state").join("runs");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        world.binary_alone("zsh", &["--version"])
    };
    let private = with_mode("private", 0o700);
    assert_eq!(private.state["state/runs/"], (Content::Directory, 0o700));
    assert!(differences("a", &private, "b", &with_mode("private-too", 0o700)).is_empty());
    let found = differences("a", &private, "b", &with_mode("open", 0o755));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("state: state/runs/"), "{found:#?}");
    assert!(
        found[0].contains("448") && found[0].contains("493"),
        "{found:#?}"
    ); // 0o700, 0o755
    // And a file's, as before.
    let world = World::build("dir-mode", "file", &nothing);
    let file = world.root.join("state").join("secret");
    std::fs::write(&file, "x").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        world.binary_alone("zsh", &["--version"]).state["state/secret"].1,
        0o600
    );
}

/// Which side answered is shown, not assumed. A command the binary runs itself never
/// starts the Python; one it forwards does; and the Python by itself, asked for a command
/// it no longer has, says so instead of running anything.
#[test]
fn which_implementation_answered_can_be_told() {
    let Some(python) = python() else { return };
    // Native: the trap is never started.
    let world = World::build("which", "native", &nothing);
    let seen = world.binary_alone("zsh", &["baseline", "status"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(!seen.calls.contains_key("python-trap"), "{seen:#?}");
    // `resume`, native from 0.1.19 (a workspace command, started only from a closed
    // world): the trap is never started.
    let world = World::build("which", "resume", &closed);
    let seen = world.binary_alone("zsh", &["resume", "--help"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(seen.out.starts_with("usage: ws resume"), "{seen:#?}");
    assert!(!seen.calls.contains_key("python-trap"), "{seen:#?}");
    // Forwarded: the trap is what answers, with its own exit status. (Nothing is forwarded
    // from 0.1.19; the forwarding kept until stage 2.7 is reached through the debug build's
    // `WS_DEBUG_FORWARD`, which hands `resume` over as 0.1.18 did.)
    let world = World::build("which", "forwarded", &closed);
    let seen = world.binary_alone_with(
        "zsh",
        &["resume", "--help"],
        &[("WS_DEBUG_FORWARD", "resume")],
    );
    assert_eq!(seen.code, 97, "{seen:#?}");
    let trap = &seen.calls["python-trap"];
    assert!(trap.contains("ws.py\tresume\t--help"), "{trap}");
    // The Python by itself, for a command only the binary has: it hands it on, and with no
    // pointer in a scratch home that is a refusal. It never looks like an answer.
    let world = World::build("which", "ported", &closed);
    let seen = world.python(&python, "zsh", &["status", "--json"]);
    assert_eq!(seen.code, 127, "{seen:#?}");
    assert!(seen.err.contains(HANDED_ON), "{seen:#?}");
    assert_eq!(seen.out, "");
    // Completion is the binary's too now (its Python was deleted after 0.1.12): the same
    // refusal, and no candidate printed by the Python.
    let seen = world.python(&python, "zsh", &["complete", "re"]);
    assert_eq!(seen.code, 127, "{seen:#?}");
    assert!(seen.err.contains(HANDED_ON), "{seen:#?}");
    assert_eq!(seen.out, "");
    // `help` and `actions` went the same way after 0.1.13.
    for args in [&["help"][..], &["actions", "--json"]] {
        let seen = world.python(&python, "zsh", args);
        assert_eq!(
            (seen.code, seen.out.as_str()),
            (127, ""),
            "{args:?}: {seen:#?}"
        );
        assert!(seen.err.contains(HANDED_ON), "{seen:#?}");
    }
    // Stage 2.3's went after 0.1.14: `health`, and the routes that are not command names
    // (the palette with and without words, the usage text, the preview callback).
    for args in [
        &["health"][..],
        &["health", "--report"],
        &[],
        &["rebuild", "python"],
        &["--help"],
        &["-h"],
        &["_preview", "nowhere", "0"],
    ] {
        let seen = world.python(&python, "zsh", args);
        assert_eq!(
            (seen.code, seen.out.as_str()),
            (127, ""),
            "{args:?}: {seen:#?}"
        );
        assert!(seen.err.contains(HANDED_ON), "{seen:#?}");
    }
    // And the last four went after 0.1.19 (stage 2.6c: `resume`, which the binary forwarded
    // until 0.1.19, and `backup`, `services` and `debug`, which it forwarded until 0.1.18):
    // the Python answered them, their help included, with no binary anywhere; now it hands
    // each on, and with no pointer that is the same refusal.
    for args in [
        &["resume", "--help"][..],
        &["resume", "--json"],
        &["backup", "--help"],
        &["services", "--help"],
        &["debug", "--help"],
    ] {
        let seen = world.python(&python, "zsh", args);
        assert_eq!(
            (seen.code, seen.out.as_str()),
            (127, ""),
            "{args:?}: {seen:#?}"
        );
        assert!(seen.err.contains(HANDED_ON), "{seen:#?}");
    }
}
