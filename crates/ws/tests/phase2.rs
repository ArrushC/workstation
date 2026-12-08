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
const UNIX_ONLY: &[&str] = &["complete-open-worktree-through-link"];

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
/// and accepted (2026-12-08).
const RECORDED: &[&str] = &["complete"];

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
    let before = pristine.binary_alone(case.shell, &["--version"]).state;
    let world = World::build(case.name, "rust", &case.setup);
    let seen = world.binary_alone(case.shell, case.args);
    if seen.calls.contains_key("python-trap") {
        problems.push(format!(
            "{}: the binary started a Python for a command it alone has",
            case.name
        ));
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
    assert!(
        case.snapshot != Snapshot::None,
        "{}: a recorded case needs the Python's snapshot",
        case.name
    );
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
    let pristine = World::build(case.name, "pristine", &case.setup);
    let before = pristine.binary_alone(case.shell, &["--version"]).state;

    let a = World::build(case.name, "python", &case.setup);
    let old = a.python(python, case.shell, case.args);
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
    let probed = probe.binary_alone(case.shell, case.args);
    let native = !probed.calls.contains_key("python-trap");
    let which = route(case.args);
    if ws::cli::NATIVE.contains(&which) && !native {
        problems.push(format!(
            "{}: `{which}` is listed as native, but the binary started a Python for it",
            case.name
        ));
    }
    if ws::cli::FORWARDED.contains(&which) && native {
        problems.push(format!(
            "{}: `{which}` is listed as forwarded, but the binary answered without a Python",
            case.name
        ));
    }
    let new = if native {
        probed
    } else {
        World::build(case.name, "binary", &case.setup).binary(python, case.shell, case.args)
    };
    let sides = if native {
        "the Rust"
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
    for difference in differences("the Python", &old, sides, &new) {
        problems.push(format!("{}: {difference}", case.name));
    }

    // These three commands read: neither side may leave anything behind.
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
    for case in CASES.iter().filter(|case| case.name.starts_with(prefix)) {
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

#[test]
fn help_and_usage_are_as_recorded_and_the_same_through_the_binary() {
    run_all("help-");
    run_all("usage-");
}

#[test]
fn actions_are_as_recorded_and_the_same_through_the_binary() {
    run_all("actions");
}

#[test]
fn the_real_catalogue_reads_the_same_through_the_binary() {
    run_all("real-");
}

// --- the cases themselves ------------------------------------------------------------------

#[test]
fn every_case_has_its_snapshot_and_every_snapshot_its_case() {
    let mut names: Vec<&str> = CASES.iter().map(|case| case.name).collect();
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
    for case in CASES.iter().filter(|case| case.snapshot != Snapshot::None) {
        wanted.insert(case.name.to_string());
        if case.snapshot == Snapshot::PerOs && !UNIX_ONLY.contains(&case.name) {
            wanted.insert(format!("{}.windows", case.name));
        }
    }
    let wanted: Vec<String> = wanted.into_iter().collect();
    assert_eq!(kept, wanted);
}

/// Every command these cases cover is one the binary knows, and none is taken for search
/// words: the route of each case is its command.
#[test]
fn every_case_is_of_a_command_the_binary_knows() {
    for case in CASES {
        let which = route(case.args);
        let expected = match case.args[0] {
            "-h" | "--help" => "usage",
            first => first,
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
    // Forwarded: the trap is what answers, with its own exit status.
    let world = World::build("which", "forwarded", &nothing);
    let seen = world.binary_alone("zsh", &["help"]);
    assert_eq!(seen.code, 97, "{seen:#?}");
    let trap = &seen.calls["python-trap"];
    assert!(trap.contains("ws.py\thelp"), "{trap}");
    // The Python by itself, for a command only the binary has: it hands it on, and with no
    // pointer in a scratch home that is a refusal. It never looks like an answer.
    let world = World::build("which", "ported", &nothing);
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
    // And for a command it has, it is the Python that answers: no binary is anywhere.
    let seen = world.python(&python, "zsh", &["help"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(!seen.out.is_empty() && !seen.err.contains(HANDED_ON));
}
