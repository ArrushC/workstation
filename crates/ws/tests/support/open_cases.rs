//! Stage 2.4a's cases: the three forms of `ws open` that only read (`--list`, `--names`,
//! `--preview <project>`), which the binary answers itself, and forms it must go on
//! handing to the Python. They join `phase2.rs`'s table: the Python by itself in one
//! world, the binary in another, everything observed compared.
//!
//! A case named `open-ro-…` must be answered by the binary alone (no Python started); one
//! named `open-fwd-…` must be forwarded. That is written down here, by name, and held to
//! what is observed: it is not read from the binary's own classification.
//!
//! Every program that could hold or change a workspace is a stand-in (`hc`, `zellij`,
//! `mise`, `zoxide`), and the forwarded forms chosen here are ones the Python answers
//! without writing or starting anything (the help, a usage error, a name that matches
//! nothing). The forms that write (`--prefs`, opening a project) are held in
//! `tests/open.rs`, where the only interpreter that could be started is a trap.
//!
//! A session name ends in six digits of a hash of the project's path, and the two sides
//! run in two directories, so those digits differ between them for the same project and
//! are settled before the comparison (`phase2::settle_session_digits`). That the digits
//! themselves are the Python's is held where both read one path: `tests/open.rs`.

use std::ffi::OsStr;

use super::{Case, Snapshot, World, nothing, run_from};

/// The session name of the project at `path` under this world, as the Rust makes it. A
/// fixture needs it to write a registry and what herdr-core lists; that it is also what
/// the Python makes is what the cases then show (a wrong name orders and labels nothing).
pub fn session(world: &World, path: &str, label: &str) -> String {
    ws::workspace::identity::session_name(&world.root.join(path), OsStr::new(label)).unwrap()
}

/// Only this world's own programs can be found: the machine's `hc`, `zellij`, `zoxide` and
/// `mise` are not on PATH, so nothing here can ask a real herdr-core or zellij anything, a
/// real zoxide for its history, or a real mise for a project's tasks. Every `open` case
/// has this (`phase2::run` refuses one that has not).
fn isolated(world: &World) {
    world.write("only-world-path", "");
}

fn at(world: &World, path: &str) -> String {
    world
        .root
        .join(path)
        .display()
        .to_string()
        .replace('\\', "\\\\")
}

/// Six projects: three under the default root (one two levels down, one with a space in
/// its name), three elsewhere. The registry knows two of them (and one that is gone);
/// zoxide remembers three, two of them equally.
pub fn workspaces(world: &World) {
    isolated(world);
    world.project("home/projects/alpha");
    world.project("home/projects/beta tools");
    world.project("home/projects/group/gamma");
    world.project("elsewhere/delta");
    world.project("elsewhere/epsilon");
    world.project("elsewhere/zeta");
    std::fs::create_dir_all(world.root.join("home/projects/alpha/src")).unwrap();
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"{}\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  }},\n  \"{}\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-05T09:30:00+00:00\"\n  }},\n  \"gone-000000\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-09T00:00:00+00:00\"\n  }}\n }}\n}}\n",
            session(world, "elsewhere/delta", "delta"),
            at(world, "elsewhere/delta"),
            session(world, "home/projects/group/gamma", "gamma"),
            at(world, "home/projects/group/gamma"),
            at(world, "elsewhere/gone"),
        ),
    );
    world.write(
        "fake/zoxide.stdout",
        &format!(
            "  12.5 {}\n  12.5 {}\n   3.0 {}\n   9.0 {}\n",
            world.root.join("elsewhere/zeta").display(),
            world.root.join("elsewhere/epsilon").display(),
            world.root.join("home/projects/alpha/src").display(),
            world.root.join("elsewhere/gone").display(),
        ),
    );
}

/// herdr-core is installed and lists two of the projects' shells (one of them the
/// terminal this is run from) and one that is no project's.
fn with_hc(world: &World) {
    workspaces(world);
    world.stand_in("hc");
    let name =
        |path: &str, label: &str| ws::workspace::identity::hc_name(&session(world, path, label));
    world.write(
        "fake/hc.stdout",
        &format!(
            "{{\"terminals\": [{{\"name\": \"{}\", \"address\": \"t-1\"}}, {{\"name\": \"{}\", \"address\": \"t-2\"}}, {{\"name\": \"main\", \"address\": \"t-3\"}}, {{\"address\": \"t-4\"}}, \"not a terminal\"]}}\n",
            name("home/projects/beta tools", "beta tools"),
            name("elsewhere/epsilon", "epsilon"),
        ),
    );
}

fn with_hc_here(world: &World) {
    with_hc(world);
    world.write("env", "HC_TERMINAL_ID=t-2\n");
}

/// zellij is installed (and herdr-core is not): one session running, one that is the
/// current one, one exited, and a line that names nothing.
fn with_zellij(world: &World) {
    workspaces(world);
    world.stand_in("zellij");
    world.write(
        "fake/zellij.stdout",
        &format!(
            "{} [Created 2h ago]\n{} [Created 1h ago] (current)\n{} [Created 3d ago] (EXITED - attach to resurrect)\n\n   \nother-session [Created 1m ago]\n",
            session(world, "home/projects/alpha", "alpha"),
            session(world, "elsewhere/zeta", "zeta"),
            session(world, "elsewhere/delta", "delta"),
        ),
    );
}

fn with_both(world: &World) {
    with_hc(world);
    world.stand_in("zellij");
    world.write(
        "fake/zellij.stdout",
        &format!(
            "{} [Created 2h ago]\n",
            session(world, "home/projects/alpha", "alpha")
        ),
    );
}

fn both_and_zellij_named_in_the_environment(world: &World) {
    with_both(world);
    world.write("cfg/projects.toml", "mux = \"hc\"\n");
    world.write("env", "WS_MUX=zellij\n");
}

fn both_and_zellij_preferred(world: &World) {
    with_both(world);
    world.write("cfg/projects.toml", "mux = \"zellij\"\n");
}

fn hc_only_and_zellij_preferred(world: &World) {
    with_hc(world);
    world.write("cfg/projects.toml", "mux = \"zellij\"\n");
}

fn both_and_a_preference_that_names_neither(world: &World) {
    with_both(world);
    world.write("cfg/projects.toml", "mux = \"tmux\"\n");
}

fn hc_fails(world: &World) {
    with_hc(world);
    world.write("fake/hc.exit", "3\n");
}

fn hc_prints_something_else(world: &World) {
    with_hc(world);
    world.write("fake/hc.stdout", "[\"a list\"]\n");
}

fn hc_prints_no_json(world: &World) {
    with_hc(world);
    world.write("fake/hc.stdout", "herdr-core is not running\n");
}

fn hc_terminals_not_a_list(world: &World) {
    with_hc(world);
    world.write("fake/hc.stdout", "{\"terminals\": {\"a\": 1}}\n");
}

fn broken_prefs(world: &World) {
    with_hc(world);
    world.write("cfg/projects.toml", "roots = [\n");
}

/// `projects.toml` begins with a byte order mark: not TOML to the Python, which says so
/// and ignores the file (its `mux` with it).
fn prefs_with_a_byte_order_mark(world: &World) {
    with_both(world);
    world.write("cfg/projects.toml", "\u{feff}mux = \"zellij\"\n");
}

fn registry_not_json(world: &World) {
    workspaces(world);
    world.write("state/workspaces.json", "{ not json\n");
}

fn registry_entries_without_a_time(world: &World) {
    workspaces(world);
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\"workspaces\": {{\"{}\": {{\"path\": \"{}\"}}, \"{}\": {{\"path\": \"{}\", \"opened\": \"\"}}}}}}\n",
            session(world, "elsewhere/delta", "delta"),
            at(world, "elsewhere/delta"),
            session(world, "elsewhere/zeta", "zeta"),
            at(world, "elsewhere/zeta"),
        ),
    );
}

fn no_projects(world: &World) {
    isolated(world);
}

/// Two projects with one directory name, a linked worktree and its main one, and a name
/// that is not ASCII.
fn alike(world: &World) {
    isolated(world);
    world.project("home/projects/app");
    world.project("home/projects/group/app");
    world.project("home/projects/caf\u{e9} na\u{ef}ve");
    world.project("home/projects/main");
    world.write(
        "home/projects/main-fix/.git",
        &format!(
            "gitdir: {}\n",
            world
                .root
                .join("home/projects/main/.git/worktrees/main-fix")
                .display()
        ),
    );
    world.write(
        "home/projects/main/.git/worktrees/main-fix/gitdir",
        &format!(
            "{}\n",
            world.root.join("home/projects/main-fix/.git").display()
        ),
    );
    world.write(
        "home/projects/main/.git/worktrees/main-fix/HEAD",
        "ref: refs/heads/fix/the-thing\n",
    );
}

/// A project under the home whose name has a `\` in it: on Unix that is a character of
/// the name, and it is listed as it is (`~/projects/back\slash`), never as `back/slash`.
fn a_name_with_a_backslash(world: &World) {
    isolated(world);
    world.project("home/projects/back\\slash");
    world.project("home/projects/plain");
}

// --- previews ------------------------------------------------------------------------------

fn preview_world(world: &World) {
    alike(world);
    world.write(
        "home/projects/app/.git/HEAD",
        "0123456789abcdef0123456789abcdef01234567\n",
    );
    std::fs::create_dir_all(world.root.join("home/projects/app/src/deep")).unwrap();
    std::fs::create_dir_all(world.root.join("home/plain dir")).unwrap();
    world.write("home/marked/Cargo.toml", "[package]\n");
    world.write(
        "fake/mise.rules",
        "tasks ls --local --json\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
    );
    world.write(
        "fake/local.json",
        r#"[
 {"name": "build", "description": "compile it"},
 {"name": "db:migrate:up-and-a-long-name", "description": ""},
 {"name": "lint", "description": "the checkout's", "global": true},
 {"name": "internal", "hide": true},
 {"name": "test"},
 {"name": 7, "description": 3},
 "not a task"
]
"#,
    );
}

fn preview_with_hc(world: &World) {
    preview_world(world);
    world.stand_in("hc");
    world.write(
        "fake/hc.stdout",
        &format!(
            "{{\"terminals\": [{{\"name\": \"{}\", \"address\": \"t-1\"}}]}}\n",
            ws::workspace::identity::hc_name(&session(world, "home/projects/main", "main"))
        ),
    );
}

fn preview_with_zellij(world: &World) {
    preview_world(world);
    world.stand_in("zellij");
    world.write(
        "fake/zellij.stdout",
        &format!(
            "{} [Created 3d ago] (EXITED - attach to resurrect)\n",
            session(world, "home/projects/main", "main")
        ),
    );
    world.write(
        "cfg/projects.toml",
        &format!(
            r#"editor = "hx"
layout = "ops"

[project."~/projects/main"]
editor = "nvim"
startup = {{ editor = "nvim .", run = "mise run 'dev server' --port 8080", blank = "   ", words = ["cargo", "watch", "-x", "test it"], number = 5, none = [] }}

[project."{}"]
layout = "wide"

[project."~/projects/app"]
editor = ""
layout = 5
"#,
            at(world, "home/projects/main")
        ),
    );
}

fn preview_many_tasks(world: &World) {
    preview_world(world);
    let tasks: Vec<String> = (1..=25)
        .map(|n| format!("{{\"name\": \"task-{n:02}\", \"description\": \"number {n}\"}}"))
        .collect();
    world.write("fake/local.json", &format!("[{}]\n", tasks.join(", ")));
}

fn preview_untrusted(world: &World) {
    preview_world(world);
    world.write(
        "fake/mise.rules",
        "tasks ls --local --json\t\t1\ttrust.err\ntasks ls\ttasks.json\t0\n",
    );
    world.write(
        "fake/trust.err",
        "mise WARN  something first\nmise ERROR Config files in ~/projects/app are not trusted. Trust them with `mise trust`.\nmise ERROR Run with --verbose\n",
    );
}

fn preview_tasks_fail(world: &World) {
    preview_world(world);
    world.write(
        "fake/mise.rules",
        "tasks ls --local --json\t\t1\tfail.err\ntasks ls\ttasks.json\t0\n",
    );
    world.write("fake/fail.err", "mise ERROR no such thing\n");
}

fn preview_tasks_not_json(world: &World) {
    preview_world(world);
    world.write("fake/local.json", "not json\n");
}

fn preview_tasks_an_object(world: &World) {
    preview_world(world);
    world.write("fake/local.json", "{\"build\": {\"name\": \"build\"}}\n");
}

fn preview_no_mise(world: &World) {
    preview_world(world);
    std::fs::remove_file(world.stand_in("mise")).unwrap();
}

fn preview_in_colour(world: &World) {
    preview_world(world);
    world.write("env", "WS_COLOR=1\n");
}

fn preview_no_editor(world: &World) {
    preview_world(world);
    world.write("env", "EDITOR=\n");
}

fn preview_from_inside(world: &World) {
    preview_world(world);
    run_from(world, "home/projects/app/src/deep");
}

macro_rules! case {
    ($name:literal, [$($arg:literal),*], $setup:expr) => {
        Case {
            name: $name,
            shell: "zsh",
            args: &["open", $($arg),*],
            setup: $setup,
            snapshot: Snapshot::PerOs,
        }
    };
}

pub const CASES: &[Case] = &[
    // --- --list: what would happen, the session, where ------------------------------------
    case!("open-ro-list-no-mux", ["--list"], workspaces),
    case!("open-ro-list-hc", ["--list"], with_hc),
    case!("open-ro-list-hc-from-inside", ["--list"], with_hc_here),
    case!("open-ro-list-zellij", ["--list"], with_zellij),
    case!("open-ro-list-both-is-hc", ["--list"], with_both),
    case!(
        "open-ro-list-env-names-zellij",
        ["--list"],
        both_and_zellij_named_in_the_environment
    ),
    case!(
        "open-ro-list-prefs-name-zellij",
        ["--list"],
        both_and_zellij_preferred
    ),
    case!(
        "open-ro-list-preferred-not-installed",
        ["--list"],
        hc_only_and_zellij_preferred
    ),
    case!(
        "open-ro-list-prefs-name-neither",
        ["--list"],
        both_and_a_preference_that_names_neither
    ),
    case!("open-ro-list-hc-fails", ["--list"], hc_fails),
    case!(
        "open-ro-list-hc-prints-a-list",
        ["--list"],
        hc_prints_something_else
    ),
    case!(
        "open-ro-list-hc-prints-no-json",
        ["--list"],
        hc_prints_no_json
    ),
    case!(
        "open-ro-list-hc-terminals-a-table",
        ["--list"],
        hc_terminals_not_a_list
    ),
    case!("open-ro-list-broken-prefs", ["--list"], broken_prefs),
    case!(
        "open-ro-list-prefs-with-bom",
        ["--list"],
        prefs_with_a_byte_order_mark
    ),
    case!(
        "open-ro-preview-prefs-with-bom",
        ["--preview", "../../projects/alpha"],
        prefs_with_a_byte_order_mark
    ),
    case!(
        "open-ro-list-registry-not-json",
        ["--list"],
        registry_not_json
    ),
    case!(
        "open-ro-list-registry-no-times",
        ["--list"],
        registry_entries_without_a_time
    ),
    case!("open-ro-list-no-projects", ["--list"], no_projects),
    case!("open-ro-list-alike", ["--list"], alike),
    // The options are read as the Python reads them: shortened, mixed, repeated, with a
    // project and other options that a listing does not use.
    case!("open-ro-list-shortened", ["--li"], with_hc),
    case!("open-ro-list-with-a-project", ["alpha", "--list"], with_hc),
    case!("open-ro-list-project-after", ["--list", "alpha"], with_hc),
    case!(
        "open-ro-list-with-cd-and-tab",
        ["--cd", "--list", "--tab"],
        with_hc
    ),
    case!(
        "open-ro-list-with-values",
        ["--layout", "ops", "--list", "--editor=hx", "--run", "dev"],
        with_hc
    ),
    case!("open-ro-list-twice", ["--list", "--list"], with_hc),
    case!(
        "open-ro-list-backslash-in-a-name",
        ["--list"],
        a_name_with_a_backslash
    ),
    // --- --names --------------------------------------------------------------------------
    case!(
        "open-ro-names-backslash-in-a-name",
        ["--names"],
        a_name_with_a_backslash
    ),
    case!("open-ro-names", ["--names"], with_hc),
    case!("open-ro-names-and-list", ["--list", "--names"], with_hc),
    case!("open-ro-names-shortened", ["--n"], workspaces),
    case!("open-ro-names-alike", ["--names"], alike),
    case!("open-ro-names-no-projects", ["--names"], no_projects),
    case!("open-ro-names-zellij", ["--names"], with_zellij),
    // --- --preview ------------------------------------------------------------------------
    case!(
        "open-ro-preview-main-worktree",
        ["--preview", "../../projects/main"],
        preview_world
    ),
    case!(
        "open-ro-preview-linked-worktree",
        ["--preview", "../../projects/main-fix"],
        preview_world
    ),
    case!(
        "open-ro-preview-detached",
        ["--preview", "../../projects/app"],
        preview_world
    ),
    case!(
        "open-ro-preview-inside-a-project",
        ["--preview", "../../projects/app/src/deep"],
        preview_world
    ),
    case!(
        "open-ro-preview-here",
        ["--preview", "."],
        preview_from_inside
    ),
    case!(
        "open-ro-preview-above",
        ["--preview", ".."],
        preview_from_inside
    ),
    case!(
        "open-ro-preview-empty-name",
        ["--preview", ""],
        preview_from_inside
    ),
    case!(
        "open-ro-preview-not-ascii",
        ["--preview", "../../projects/caf\u{e9} na\u{ef}ve"],
        preview_world
    ),
    case!(
        "open-ro-preview-no-git",
        ["--preview", "../../plain dir"],
        preview_world
    ),
    case!(
        "open-ro-preview-marked",
        ["--preview", "../../marked/"],
        preview_world
    ),
    case!(
        "open-ro-preview-not-there",
        ["--preview", "../../nowhere/at all"],
        preview_world
    ),
    case!(
        "open-ro-preview-not-there-in-a-project",
        ["--preview", "../../projects/app/not/there"],
        preview_world
    ),
    case!(
        "open-ro-preview-untidy-path",
        ["--preview", "..//../projects/./main/"],
        preview_world
    ),
    case!(
        "open-ro-preview-tilde-is-a-name",
        ["--preview", "~/projects/main"],
        preview_world
    ),
    case!(
        "open-ro-preview-hc-running",
        ["--preview", "../../projects/main"],
        preview_with_hc
    ),
    case!(
        "open-ro-preview-hc-none",
        ["--preview", "../../projects/app"],
        preview_with_hc
    ),
    case!(
        "open-ro-preview-zellij-prefs",
        ["--preview", "../../projects/main"],
        preview_with_zellij
    ),
    case!(
        "open-ro-preview-zellij-defaults",
        ["--preview", "../../projects/main-fix"],
        preview_with_zellij
    ),
    case!(
        "open-ro-preview-zellij-odd-prefs",
        ["--preview", "../../projects/app"],
        preview_with_zellij
    ),
    case!(
        "open-ro-preview-many-tasks",
        ["--preview", "../../projects/main"],
        preview_many_tasks
    ),
    case!(
        "open-ro-preview-untrusted",
        ["--preview", "../../projects/app"],
        preview_untrusted
    ),
    case!(
        "open-ro-preview-tasks-fail",
        ["--preview", "../../projects/app"],
        preview_tasks_fail
    ),
    case!(
        "open-ro-preview-tasks-not-json",
        ["--preview", "../../projects/app"],
        preview_tasks_not_json
    ),
    case!(
        "open-ro-preview-tasks-an-object",
        ["--preview", "../../projects/app"],
        preview_tasks_an_object
    ),
    case!(
        "open-ro-preview-no-mise",
        ["--preview", "../../projects/app"],
        preview_no_mise
    ),
    case!(
        "open-ro-preview-in-colour",
        ["--preview", "../../projects/main"],
        preview_in_colour
    ),
    case!(
        "open-ro-preview-no-editor",
        ["--preview", "../../projects/main"],
        preview_no_editor
    ),
    case!(
        "open-ro-preview-shortened",
        ["--prev", "../../projects/main"],
        preview_world
    ),
    case!(
        "open-ro-preview-project-first",
        ["../../projects/main", "--preview"],
        preview_world
    ),
    case!(
        "open-ro-preview-over-list",
        ["--list", "--preview", "../../projects/main", "--names"],
        preview_world
    ),
    // --- forms the binary must go on handing to the Python --------------------------------
    case!("open-fwd-help", ["--help"], with_hc),
    case!("open-fwd-help-short", ["-h"], with_hc),
    case!("open-fwd-help-with-list", ["--list", "--help"], with_hc),
    case!("open-fwd-help-shortened", ["--he"], with_hc),
    case!("open-fwd-ambiguous", ["--l"], with_hc),
    case!("open-fwd-ambiguous-preview", ["--pre", "x"], with_hc),
    case!(
        "open-fwd-unknown-option",
        ["--list", "--frobnicate"],
        with_hc
    ),
    case!("open-fwd-one-dash", ["--list", "-x"], with_hc),
    case!("open-fwd-list-with-a-value", ["--list=yes"], with_hc),
    case!("open-fwd-names-with-a-value", ["--names="], with_hc),
    case!(
        "open-fwd-two-projects",
        ["--list", "alpha", "beta"],
        with_hc
    ),
    case!(
        "open-fwd-layout-without-a-value",
        ["--list", "--layout"],
        with_hc
    ),
    case!(
        "open-fwd-layout-then-an-option",
        ["--layout", "--list"],
        with_hc
    ),
    case!("open-fwd-wrong-case", ["--LIST"], with_hc),
    case!("open-fwd-not-quite", ["--lists"], with_hc),
    case!(
        "open-fwd-no-such-project",
        ["no-such-project-anywhere"],
        workspaces
    ),
    case!(
        "open-fwd-an-option-as-a-project",
        ["--", "--list"],
        workspaces
    ),
    // `--` has rules of its own in the Python's parser: any command line with one is the
    // Python's to read, and it lists or previews as it always did.
    case!(
        "open-fwd-list-after-two-dashes",
        ["--list", "--", "alpha"],
        with_hc
    ),
    case!("open-fwd-list-then-two-dashes", ["--list", "--"], with_hc),
    case!(
        "open-fwd-preview-after-two-dashes",
        ["--preview", "--", "../../projects/main"],
        preview_world
    ),
    // A lone `-` and `-1` are project names to the Python: not read here, so forwarded,
    // and the Python lists all the same (or finds no such project).
    case!("open-fwd-list-and-a-dash", ["--list", "-"], with_hc),
    case!("open-fwd-list-and-a-number", ["--names", "-1"], with_hc),
    case!("open-fwd-a-dash-alone", ["-"], workspaces),
    case!(
        "open-fwd-list-two-double-dashes",
        ["--list", "--", "--"],
        with_hc
    ),
];

#[allow(dead_code)]
fn _unused() {
    let _ = nothing;
}
