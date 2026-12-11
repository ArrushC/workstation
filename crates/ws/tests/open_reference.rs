//! Stage 2.4b, step 0: what the Python's `ws open` does when it does something, written
//! down before any of it is ported.
//!
//! `phase2.rs` compares two runs and requires that neither leaves anything behind, so it
//! can hold only the forms of `open` that write nothing. The forms here write the
//! registry, hand a `cd` back, write a layout, and start `hc`, `zellij`, `wezterm`, `wt`,
//! `fzf` and an editor. Each case is the Python started by itself in a closed world where
//! every one of those is a stand-in that records how it was started and does nothing; what
//! is observed is written as a transcript and held to a record of it
//! (`fixtures/phase2/open_reference/<case>.snap`, and `.windows.snap` on Windows).
//!
//! The records are the Python's and are written only by the Python
//! (`WS_BLESS_REFERENCE=1`, the snapshot of the OS it runs on); nothing here runs the Rust
//! `open`. They are the reference the implementation is later compared with, with one
//! thing said plainly in each record that needs it: a case marked `historical` records a
//! behaviour of the Python's that the Rust is **not** to reproduce (the owner's decisions,
//! plan section I). The record says what the Python did; the note says what was decided.
//!
//! No test here reaches a program of the machine's: every world keeps the machine's PATH
//! out, and `World::seen` refuses to start `open` from a world that is not closed off.

#[path = "support/worlds.rs"]
mod worlds;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use worlds::{Content, Seen, World, python};

#[derive(Clone, Copy, PartialEq)]
enum On {
    /// herdr-core and zellij: the Python holds sessions on Unix only.
    Unix,
    /// Everything that does not need a session holder, on each OS in its own record.
    Both,
}

struct Case {
    name: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    on: On,
    /// Empty, or why the Rust is not to do what this record shows.
    historical: &'static str,
}

// --- fixtures -------------------------------------------------------------------------

fn session(world: &World, path: &str, label: &str) -> String {
    ws::workspace::identity::session_name(&world.root.join(path), OsStr::new(label)).unwrap()
}

fn hc_name(world: &World, path: &str, label: &str) -> String {
    ws::workspace::identity::hc_name(&session(world, path, label))
}

fn add(world: &World, file: &str, text: &str) {
    let path = world.root.join(file);
    let mut all = std::fs::read_to_string(&path).unwrap_or_default();
    all.push_str(text);
    world.write(file, &all);
}

fn env(world: &World, line: &str) {
    add(world, "env", &format!("{line}\n"));
}

fn json_path(world: &World, path: &str) -> String {
    world
        .root
        .join(path)
        .display()
        .to_string()
        .replace('\\', "\\\\")
}

/// A closed world with three projects under the default root, an editor stand-in, and
/// every stand-in recording the editor it was given and where it was started.
fn base(world: &World) {
    world.write("only-world-path", "");
    env(world, "WSFAKE_RECORD_ENV=NO_COLOR,EDITOR,VISUAL");
    env(world, "WSFAKE_RECORD_CWD=1");
    world.stand_in("ws-test-editor");
    world.project("home/projects/alpha");
    world.project("home/projects/beta tools");
    world.project("home/projects/group/gamma");
    std::fs::create_dir_all(world.root.join("home/projects/alpha/src/deep")).unwrap();
    std::fs::create_dir_all(world.root.join("home/plain/qqdir")).unwrap();
}

fn registry(world: &World, entries: &[(&str, &str, &str)]) {
    let body: Vec<String> = entries
        .iter()
        .map(|(name, path, opened)| {
            format!(
                "  \"{name}\": {{\n   \"path\": \"{}\",\n   \"opened\": \"{opened}\"\n  }}",
                json_path(world, path)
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

/// herdr-core installed, holding these terminals. `run` answers as the core does when its
/// output is piped (the new terminal as JSON: `hcs` reads its address the same way).
fn hc(world: &World, terminals: &[(&str, &str)]) {
    base(world);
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
        "{\"address\":\"t9\",\"name\":\"made\"}\n",
    );
    world.write(
        "fake/hc.rules",
        "ls --json\thc-ls.json\t0\nrun --bg\thc-run.json\t0\n",
    );
}

fn hc_empty(world: &World) {
    hc(world, &[]);
}

fn hc_alpha_running(world: &World) {
    let name = hc_name(world, "home/projects/alpha", "alpha");
    hc(world, &[(&name, "t3"), ("main", "t1")]);
}

fn hc_alpha_current(world: &World) {
    hc_alpha_running(world);
    env(world, "HC_TERMINAL_ID=t3");
}

fn hc_inside_another(world: &World) {
    hc_alpha_running(world);
    env(world, "HC_TERMINAL_ID=t1");
}

fn hc_inside_creating(world: &World) {
    hc(world, &[("main", "t1")]);
    env(world, "HC_TERMINAL_ID=t1");
}

fn hc_prefs(world: &World) {
    hc_empty(world);
    world.write(
        "cfg/projects.toml",
        "editor = \"hx\"\n\n[project.\"~/projects/alpha\"]\neditor = \"nvim -p\"\nstartup = { editor = \"nvim .\", run = \"mise run dev\" }\n",
    );
}

fn hc_editor_quote(world: &World) {
    hc_empty(world);
    world.write("cfg/projects.toml", "editor = \"my ed'itor --wait\"\n");
}

fn hc_editor_a_list(world: &World) {
    hc_empty(world);
    world.write("cfg/projects.toml", "editor = [\"hx\", \"--wait\"]\n");
}

fn hc_run_fails(world: &World) {
    hc_empty(world);
    world.write("fake/hc-err.txt", "error: name_taken\n");
    world.write(
        "fake/hc.rules",
        "ls --json\thc-ls.json\t0\nrun --bg\t\t1\thc-err.txt\n",
    );
}

fn hc_ls_fails(world: &World) {
    hc_empty(world);
    world.write("fake/hc-err.txt", "error: no core\n");
    world.write(
        "fake/hc.rules",
        "ls --json\t\t1\thc-err.txt\nrun --bg\thc-run.json\t0\n",
    );
}

fn hc_ls_not_json(world: &World) {
    hc_empty(world);
    world.write("fake/hc-ls.json", "not json at all\n");
}

fn hc_send_fails(world: &World) {
    hc_empty(world);
    world.write(
        "fake/hc.rules",
        "ls --json\thc-ls.json\t0\nrun --bg\thc-run.json\t0\nsend \t\t1\n",
    );
}

fn hc_no_exec(world: &World) {
    hc_empty(world);
    env(world, "WS_NO_EXEC=1");
}

fn hc_folded_name(world: &World) {
    hc_empty(world);
    world.project("home/projects/Project.Dev");
}

/// The registry already gives this project's name to another directory, which exists.
fn hc_name_recorded_for_another(world: &World) {
    hc_empty(world);
    world.project("elsewhere/other");
    let name = session(world, "home/projects/alpha", "alpha");
    registry(
        world,
        &[(&name, "elsewhere/other", "2026-12-01T10:00:00+00:00")],
    );
}

/// A terminal of this project's name is live and the registry knows nothing of it (as one
/// `hcs` made would be).
fn hc_live_without_a_record(world: &World) {
    hc_alpha_running(world);
}

const DEV_LAYOUT: &str = include_str!("../../../dotfiles/config/zellij/layouts/dev.kdl");

fn zellij(world: &World, sessions: &str) {
    base(world);
    world.stand_in("zellij");
    world.write("fake/zellij-ls.txt", sessions);
    world.write("fake/zellij.rules", "list-sessions\tzellij-ls.txt\t0\n");
    world.write("home/.config/zellij/layouts/dev.kdl", DEV_LAYOUT);
}

fn zellij_empty(world: &World) {
    zellij(world, "");
}

fn startup(world: &World, table: &str) {
    world.write(
        "cfg/projects.toml",
        &format!("[project.\"~/projects/alpha\"]\n{table}\n"),
    );
}

fn zellij_startup(world: &World) {
    zellij_empty(world);
    startup(
        world,
        "editor = \"nvim\"\nstartup = { editor = \"nvim .\", run = \"mise run 'dev server'\" }",
    );
}

fn zellij_startup_suspended(world: &World) {
    zellij_empty(world);
    startup(
        world,
        "suspended = true\nstartup = { terminal = [\"git\", \"status\", \"--short\"], editor = \"hx\" }",
    );
}

fn zellij_startup_no_layout_file(world: &World) {
    zellij_empty(world);
    startup(world, "layout = \"ops\"\nstartup = { editor = \"hx\" }");
}

fn zellij_startup_no_such_pane(world: &World) {
    zellij_empty(world);
    startup(world, "startup = { logs = \"tail -f x\" }");
}

fn zellij_startup_quote_never_closed(world: &World) {
    zellij_empty(world);
    startup(world, "startup = { editor = \"nvim 'x\" }");
}

fn zellij_startup_not_text(world: &World) {
    zellij_empty(world);
    startup(
        world,
        "suspended = \"no\"\nstartup = { editor = [\"hx\", 7, true], run = 5 }",
    );
}

fn zellij_pane_name_with_a_quote(world: &World) {
    zellij_empty(world);
    startup(world, "startup = { 'ed\" x=\"y' = \"hx\" }");
}

fn zellij_command_with_controls(world: &World) {
    zellij_empty(world);
    startup(
        world,
        "startup = { editor = [\"sh\", \"-c\", \"a\\nb\\\"c\"] }",
    );
}

fn layout(world: &World, text: &str) {
    zellij_empty(world);
    world.write("home/.config/zellij/layouts/dev.kdl", text);
    startup(world, "startup = { editor = \"hx\" }");
}

fn layout_pane_has_a_command(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        pane name=\"editor\" command=\"vi\" {\n            args \"x\"\n        }\n    }\n}\n",
    );
}

fn layout_two_panes_of_the_name(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        pane name=\"editor\"\n        pane name=\"editor\" size=\"30%\"\n    }\n}\n",
    );
}

fn layout_name_only_in_a_comment(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        // pane name=\"editor\"\n        pane name=\"terminal\"\n    }\n}\n",
    );
}

fn layout_commented_before_the_real_one(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        /* pane name=\"editor\" */\n        pane name=\"editor\" // the real one\n    }\n}\n",
    );
}

fn layout_name_only_in_a_swap_layout(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        pane name=\"terminal\"\n    }\n    swap_tiled_layout name=\"v\" {\n        pane name=\"editor\"\n    }\n}\n",
    );
}

fn layout_no_layout_block(world: &World) {
    layout(world, "tab {\n    pane name=\"editor\"\n}\n");
}

fn layout_pane_closed_on_its_line(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        pane name=\"editor\" { }\n        pane size=\"50%\" name=\"editor2\" borderless=true {\n        }\n    }\n}\n",
    );
}

fn layout_block_open(world: &World) {
    zellij_empty(world);
    world.write(
        "home/.config/zellij/layouts/dev.kdl",
        "layout {\n    tab {\n        pane size=\"50%\" name=\"editor\" borderless=true {\n            // kept\n        }\n        pane name=\"run\"\n    }\n}\n",
    );
    startup(
        world,
        "startup = { editor = \"hx src/main.rs\", run = \"true\" }",
    );
}

fn zellij_alpha(world: &World, rest: &str) {
    let name = session(world, "home/projects/alpha", "alpha");
    zellij(
        world,
        &format!("other [Created 1m ago]\n{name} [Created 2h ago]{rest}\n"),
    );
}

fn zellij_running(world: &World) {
    zellij_alpha(world, "");
    startup(world, "startup = { editor = \"hx\" }");
}

fn zellij_exited(world: &World) {
    zellij_alpha(world, " (EXITED - attach to resurrect)");
    startup(world, "startup = { editor = \"hx\" }");
}

fn zellij_current(world: &World) {
    zellij_alpha(world, " (current)");
}

fn zellij_inside_running(world: &World) {
    zellij_alpha(world, "");
    env(world, "ZELLIJ=0");
    env(world, "ZELLIJ_SESSION_NAME=other");
}

fn zellij_inside_creating(world: &World) {
    zellij(world, "other [Created 1m ago] (current)\n");
    env(world, "ZELLIJ=0");
    env(world, "ZELLIJ_SESSION_NAME=other");
}

fn zellij_inside_switch_fails(world: &World) {
    zellij_inside_running(world);
    world.write(
        "fake/zellij.rules",
        "list-sessions\tzellij-ls.txt\t0\nswitch-session\t\t1\n",
    );
}

fn zellij_inside_unnamed(world: &World) {
    zellij_alpha(world, "");
    env(world, "ZELLIJ=0");
}

fn zellij_no_exec(world: &World) {
    zellij_empty(world);
    env(world, "WS_NO_EXEC=1");
}

fn zellij_layout_by_path(world: &World) {
    zellij_empty(world);
    world.write("home/my layouts/wide.kdl", DEV_LAYOUT);
    startup(world, "startup = { run = \"make\" }");
}

fn both(world: &World) {
    hc_empty(world);
    world.stand_in("zellij");
    world.write("fake/zellij-ls.txt", "");
    world.write("fake/zellij.rules", "list-sessions\tzellij-ls.txt\t0\n");
}

fn both_asked_for_zellij(world: &World) {
    both(world);
    env(world, "WS_MUX=zellij");
}

fn both_preferring_zellij(world: &World) {
    both(world);
    world.write("cfg/projects.toml", "mux = \"zellij\"\n");
}

fn zellij_asked_for_hc(world: &World) {
    zellij_empty(world);
    env(world, "WS_MUX=hc");
}

fn mux_named_wrongly(world: &World) {
    both(world);
    env(world, "WS_MUX=tmux");
}

fn with_tasks(world: &World) {
    base(world);
    world.write(
        "fake/tasks.json",
        "[{\"name\": \"build\", \"description\": \"compile it\"}, {\"name\": \"test\", \"description\": \"\"}]\n",
    );
    world.write("cfg/projects.toml", "editor = \"hx\"\n");
}

fn no_hand_back(world: &World) {
    base(world);
    world.write("no-ws-out", "");
}

fn in_wezterm(world: &World) {
    base(world);
    world.stand_in("wezterm");
    env(world, "WEZTERM_PANE=4");
}

fn in_windows_terminal(world: &World) {
    base(world);
    world.stand_in("wt");
    env(world, "WT_SESSION=abc");
}

fn in_both_terminals(world: &World) {
    in_wezterm(world);
    world.stand_in("wt");
    env(world, "WT_SESSION=abc");
}

fn in_wezterm_without_the_tool(world: &World) {
    base(world);
    env(world, "WEZTERM_PANE=4");
}

fn hc_and_wezterm(world: &World) {
    hc_empty(world);
    world.stand_in("wezterm");
    env(world, "WEZTERM_PANE=4");
}

fn odd_names(world: &World) {
    base(world);
    // (Windows allows no `"` in a name.)
    world.project(if cfg!(windows) {
        "home/projects/it's here & there"
    } else {
        "home/projects/it's \"here\""
    });
    world.project("home/projects/caf\u{e9} \u{1f600}");
}

#[cfg(unix)]
fn a_name_with_a_line_break(world: &World) {
    base(world);
    world.project("home/projects/x\ninsert\techo hello");
}
#[cfg(not(unix))]
fn a_name_with_a_line_break(world: &World) {
    base(world);
}

/// A project whose directory name is not UTF-8 (Unix only: the byte 0xE9 alone).
#[cfg(unix)]
fn a_name_that_is_not_utf8(world: &World) {
    use std::os::unix::ffi::OsStringExt;
    base(world);
    let dir = world
        .root
        .join("home/projects")
        .join(std::ffi::OsString::from_vec(b"caf\xe9-latin1".to_vec()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
}
#[cfg(not(unix))]
fn a_name_that_is_not_utf8(world: &World) {
    base(world);
}

fn from(world: &World, place: &str) {
    world.write("cwd", place);
}

fn from_inside(world: &World) {
    base(world);
    from(world, "home/projects/alpha/src/deep");
}

fn from_the_root(world: &World) {
    base(world);
    from(world, "home/projects");
}

fn from_a_plain_directory(world: &World) {
    base(world);
    from(world, "home/plain");
}

fn a_directory_named_as_a_project(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("home/plain/alpha")).unwrap();
    from(world, "home/plain");
}

fn zoxide_knows_it(world: &World) {
    base(world);
    world.project("elsewhere/far away");
    world.write(
        "fake/zoxide-hit.txt",
        &format!("{}\n", world.root.join("elsewhere/far away").display()),
    );
    world.write("fake/zoxide.rules", "query -- far\tzoxide-hit.txt\t0\n");
}

fn zoxide_names_a_subdirectory(world: &World) {
    base(world);
    world.write(
        "fake/zoxide-hit.txt",
        &format!(
            "{}\n",
            world.root.join("home/projects/alpha/src/deep").display()
        ),
    );
    world.write("fake/zoxide.rules", "query -- dee\tzoxide-hit.txt\t0\n");
    // (`dee` is in no label and no path of a project found: the default root lists alpha,
    // not what is inside it.)
}

fn two_alphas(world: &World) {
    base(world);
    world.project("home/projects/group/alpha");
}

fn picking(world: &World, pick: &str) {
    base(world);
    world.project("home/projects/group/alpha");
    world.person(&[pick], "");
}

fn picks_the_nested_one(world: &World) {
    picking(world, "group/alpha");
}

fn picks_nothing(world: &World) {
    picking(world, "!cancel");
}

fn picker_answers_a_path_it_never_offered(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("elsewhere/never offered")).unwrap();
    world.person(&["!print:<ROOT>/elsewhere/never offered\\tx"], "");
    let pick = std::fs::read_to_string(world.root.join("fake/fzf.pick")).unwrap();
    world.write(
        "fake/fzf.pick",
        &pick.replace("<ROOT>", &world.root.display().to_string()),
    );
}

fn nothing_anywhere(world: &World) {
    world.write("only-world-path", "");
    env(world, "WSFAKE_RECORD_ENV=NO_COLOR,EDITOR,VISUAL");
    env(world, "WSFAKE_RECORD_CWD=1");
}

fn prefs_there(world: &World) {
    base(world);
    world.write("cfg/projects.toml", "roots = [\"~/projects\"]\n# mine\n");
}

fn prefs_editor_from_visual(world: &World) {
    base(world);
    world.stand_in("code");
    env(world, "VISUAL=code --new-window");
}

fn registry_kept(world: &World) {
    base(world);
    let alpha = session(world, "home/projects/alpha", "alpha");
    world.write(
        "state/workspaces.json",
        &format!(
            "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"gone-000000\": {{\n   \"path\": \"/nowhere\",\n   \"opened\": \"2026-12-09T00:00:00+00:00\",\n   \"note\": \"kept\"\n  }},\n  \"{alpha}\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\",\n   \"extra\": [1, 2.50, 1e3]\n  }},\n  \"caf\\u00e9-111111\": {{\n   \"path\": \"/x/caf\\u00e9 \\ud83d\\ude00\\u007f\"\n  }}\n }}\n}}\n",
            json_path(world, "home/projects/alpha"),
        ),
    );
}

fn registry_of_another_version(world: &World) {
    base(world);
    world.write(
        "state/workspaces.json",
        "{\"version\": 7, \"future\": {\"a\": 1}, \"workspaces\": {\"old-000000\": {\"path\": \"/old\", \"opened\": \"2026-12-01T10:00:00+00:00\"}}}\n",
    );
}

fn registry_cut_short(world: &World) {
    base(world);
    world.write(
        "state/workspaces.json",
        "{\n \"version\": 1,\n \"workspaces\": {\n  \"old-000000\": {\n   \"path\": \"/old\",\n",
    );
}

fn registry_empty_file(world: &World) {
    base(world);
    world.write("state/workspaces.json", "");
}

fn registry_workspaces_a_list(world: &World) {
    base(world);
    world.write(
        "state/workspaces.json",
        "{\"version\": 1, \"workspaces\": [[\"a\", {\"path\": \"/a\"}]]}\n",
    );
}

fn registry_workspaces_text(world: &World) {
    base(world);
    world.write(
        "state/workspaces.json",
        "{\"version\": 1, \"workspaces\": \"none\"}\n",
    );
}

fn registry_not_an_object(world: &World) {
    base(world);
    world.write("state/workspaces.json", "[1, 2, 3]\n");
}

fn registry_not_utf8(world: &World) {
    base(world);
    std::fs::write(
        world.root.join("state/workspaces.json"),
        b"{\"version\": 1, \"workspaces\": {\"a-000000\": {\"path\": \"/a\xff\"}}}\n",
    )
    .unwrap();
}

fn registry_is_a_directory(world: &World) {
    base(world);
    std::fs::create_dir_all(world.root.join("state/workspaces.json")).unwrap();
}

macro_rules! case {
    ($name:literal, [$($arg:literal),*], $setup:expr, $on:expr) => {
        Case { name: $name, args: &["open", $($arg),*], setup: $setup, on: $on, historical: "" }
    };
    ($name:literal, [$($arg:literal),*], $setup:expr, $on:expr, $why:literal) => {
        Case { name: $name, args: &["open", $($arg),*], setup: $setup, on: $on, historical: $why }
    };
}

const CASES: &[Case] = &[
    // --- herdr-core ---------------------------------------------------------------------
    case!("hc-create", ["alpha"], hc_empty, On::Unix),
    case!(
        "hc-create-editor-and-task",
        ["alpha", "--editor", "nvim", "--run", "dev"],
        hc_empty,
        On::Unix,
        "the lines are typed into the terminal of that NAME, found by name after the create, and are quoted for a POSIX shell whatever shell the terminal runs. Decided: only into the terminal this run created, and only for a shell whose syntax is established"
    ),
    case!("hc-create-from-preferences", ["alpha"], hc_prefs, On::Unix),
    case!(
        "hc-create-editor-with-a-quote",
        ["alpha"],
        hc_editor_quote,
        On::Unix
    ),
    case!(
        "hc-create-task-with-spaces-and-a-dash",
        ["alpha", "--run=-x; rm"],
        hc_empty,
        On::Unix,
        "a task that begins with `-` is passed to mise as written. Decided (H9): refused"
    ),
    case!(
        "hc-create-editor-a-list",
        ["alpha"],
        hc_editor_a_list,
        On::Unix,
        "a preference of the wrong type is turned into text and typed. Decided (H9): refused, naming the key"
    ),
    case!(
        "hc-create-name-folded",
        ["Project.Dev"],
        hc_folded_name,
        On::Unix
    ),
    case!(
        "hc-attach",
        ["alpha", "--run", "dev"],
        hc_alpha_running,
        On::Unix
    ),
    case!("hc-already-in-it", ["alpha"], hc_alpha_current, On::Unix),
    case!(
        "hc-inside-another-terminal",
        ["alpha"],
        hc_inside_another,
        On::Unix,
        "the open is refused after the registry was written. Decided (H7): a refused open is not recorded"
    ),
    case!(
        "hc-inside-and-none-yet",
        ["beta tools"],
        hc_inside_creating,
        On::Unix,
        "as above: recorded, then refused"
    ),
    case!(
        "hc-run-fails",
        ["alpha", "--run", "dev"],
        hc_run_fails,
        On::Unix
    ),
    case!(
        "hc-ls-fails",
        ["alpha"],
        hc_ls_fails,
        On::Unix,
        "a session query that fails is read as `no sessions` and a create is attempted. Decided: Unknown is never permission to create"
    ),
    case!(
        "hc-ls-not-json",
        ["alpha"],
        hc_ls_not_json,
        On::Unix,
        "as above, for an answer that cannot be read"
    ),
    case!(
        "hc-send-fails",
        ["alpha", "--run", "dev"],
        hc_send_fails,
        On::Unix,
        "a line that could not be typed is not noticed. Decided: reported, with what was and was not done"
    ),
    case!("hc-no-exec", ["alpha"], hc_no_exec, On::Unix),
    case!(
        "hc-name-recorded-for-another-directory",
        ["alpha"],
        hc_name_recorded_for_another,
        On::Unix,
        "the registry entry of another existing directory is taken over without a word. Decided (H10): refused, naming both"
    ),
    case!(
        "hc-live-terminal-without-a-record",
        ["alpha"],
        hc_live_without_a_record,
        On::Unix,
        "a live terminal of the name is attached to with no evidence it is this project's. Decided (H10): not adopted; the ambiguity is reported"
    ),
    case!("hc-cd-flag", ["alpha", "--cd"], hc_empty, On::Unix),
    case!("hc-tab-flag", ["alpha", "--tab"], hc_and_wezterm, On::Unix),
    // --- zellij -------------------------------------------------------------------------
    case!("zellij-create", ["alpha"], zellij_empty, On::Unix),
    case!(
        "zellij-create-layout-and-editor-flags",
        ["alpha", "--layout", "ops", "--editor", "nvim"],
        zellij_empty,
        On::Unix
    ),
    case!("zellij-create-startup", ["alpha"], zellij_startup, On::Unix),
    case!(
        "zellij-create-startup-and-task",
        ["alpha", "--run", "dev"],
        zellij_startup,
        On::Unix
    ),
    case!(
        "zellij-create-task-alone",
        ["alpha", "--run", "dev"],
        zellij_empty,
        On::Unix
    ),
    case!(
        "zellij-create-startup-suspended",
        ["alpha"],
        zellij_startup_suspended,
        On::Unix
    ),
    case!(
        "zellij-create-layout-by-path",
        ["alpha", "--layout", "~/my layouts/wide.kdl"],
        zellij_layout_by_path,
        On::Unix
    ),
    case!(
        "zellij-startup-no-layout-file",
        ["alpha"],
        zellij_startup_no_layout_file,
        On::Unix,
        "refused after the registry was written (H7)"
    ),
    case!(
        "zellij-startup-no-such-pane",
        ["alpha"],
        zellij_startup_no_such_pane,
        On::Unix,
        "refused after the registry was written (H7)"
    ),
    case!(
        "zellij-startup-quote-never-closed",
        ["alpha"],
        zellij_startup_quote_never_closed,
        On::Unix,
        "a traceback, after the registry was written. Decided: a refusal that names the key, before anything"
    ),
    case!(
        "zellij-startup-not-text",
        ["alpha"],
        zellij_startup_not_text,
        On::Unix,
        "values of the wrong type are turned into text and started. Decided (H9): refused"
    ),
    case!(
        "zellij-pane-name-with-a-quote",
        ["alpha"],
        zellij_pane_name_with_a_quote,
        On::Unix,
        "refused here only because no pane happens to match: the name itself is never looked at, and is put into the layout as it is when one does. Decided (H8): an unsafe pane name is refused as such"
    ),
    case!(
        "zellij-command-with-a-line-break",
        ["alpha"],
        zellij_command_with_controls,
        On::Unix,
        "a control character goes into the layout. Decided (H8): refused"
    ),
    case!(
        "zellij-layout-pane-has-a-command",
        ["alpha"],
        layout_pane_has_a_command,
        On::Unix,
        "a second `command` is added to a pane that has one. Decided: a layout that cannot be transformed with confidence is refused"
    ),
    case!(
        "zellij-layout-two-panes-of-the-name",
        ["alpha"],
        layout_two_panes_of_the_name,
        On::Unix,
        "the first of two panes of one name is taken. Decided: an ambiguous match is refused"
    ),
    case!(
        "zellij-layout-name-only-in-a-comment",
        ["alpha"],
        layout_name_only_in_a_comment,
        On::Unix
    ),
    case!(
        "zellij-layout-commented-before-the-real-one",
        ["alpha"],
        layout_commented_before_the_real_one,
        On::Unix
    ),
    case!(
        "zellij-layout-name-only-in-a-swap-layout",
        ["alpha"],
        layout_name_only_in_a_swap_layout,
        On::Unix
    ),
    case!(
        "zellij-layout-no-layout-block",
        ["alpha"],
        layout_no_layout_block,
        On::Unix
    ),
    case!(
        "zellij-layout-pane-closed-on-its-line",
        ["alpha"],
        layout_pane_closed_on_its_line,
        On::Unix
    ),
    case!(
        "zellij-layout-block-open",
        ["alpha"],
        layout_block_open,
        On::Unix
    ),
    case!(
        "zellij-attach-running",
        ["alpha", "--run", "dev"],
        zellij_running,
        On::Unix
    ),
    case!(
        "zellij-resurrect-exited",
        ["alpha"],
        zellij_exited,
        On::Unix
    ),
    case!("zellij-already-in-it", ["alpha"], zellij_current, On::Unix),
    case!(
        "zellij-inside-switch",
        ["alpha"],
        zellij_inside_running,
        On::Unix
    ),
    case!(
        "zellij-inside-switch-fails",
        ["alpha"],
        zellij_inside_switch_fails,
        On::Unix
    ),
    case!(
        "zellij-inside-create",
        ["beta tools"],
        zellij_inside_creating,
        On::Unix
    ),
    case!(
        "zellij-inside-unnamed",
        ["alpha"],
        zellij_inside_unnamed,
        On::Unix
    ),
    case!("zellij-no-exec", ["alpha"], zellij_no_exec, On::Unix),
    // --- which holds workspaces ---------------------------------------------------------
    case!("mux-both-is-hc", ["alpha"], both, On::Unix),
    case!(
        "mux-ws-mux-zellij",
        ["alpha"],
        both_asked_for_zellij,
        On::Unix
    ),
    case!(
        "mux-preference-zellij",
        ["alpha"],
        both_preferring_zellij,
        On::Unix
    ),
    case!(
        "mux-named-and-not-installed",
        ["alpha"],
        zellij_asked_for_hc,
        On::Unix
    ),
    case!("mux-named-wrongly", ["alpha"], mux_named_wrongly, On::Unix),
    // --- no session holder: the directory, or a tab -------------------------------------
    case!("cd-no-mux", ["alpha"], base, On::Both),
    case!(
        "cd-no-mux-tasks-and-editor",
        ["alpha"],
        with_tasks,
        On::Both
    ),
    case!("cd-flag", ["beta tools", "--cd"], base, On::Both),
    case!(
        "cd-no-hand-back-file",
        ["beta tools"],
        no_hand_back,
        On::Both
    ),
    case!("cd-odd-names", ["it's"], odd_names, On::Both),
    case!("cd-not-ascii", ["caf"], odd_names, On::Both),
    case!(
        "cd-name-with-a-line-break",
        ["insert"],
        a_name_with_a_line_break,
        On::Unix,
        "a directory name holding a line break and a tab is handed back as it is, and the shell's wrapper reads it as a second line: `insert`, text for the prompt. Decided (H8): a hand-back value with a control character is refused"
    ),
    case!(
        "cd-name-not-utf8",
        ["latin1", "--cd"],
        a_name_that_is_not_utf8,
        On::Unix,
        "the Python records the path first, with a lone surrogate escape (not text a strict JSON reader accepts), and then stops with a traceback when it comes to print it. Decided (H5): a path that cannot be represented faithfully is refused before anything is written"
    ),
    case!("tab-wezterm", ["alpha", "--tab"], in_wezterm, On::Both),
    case!(
        "tab-windows-terminal",
        ["beta tools", "--tab"],
        in_windows_terminal,
        On::Both
    ),
    case!(
        "tab-both-is-wezterm",
        ["alpha", "--tab"],
        in_both_terminals,
        On::Both
    ),
    case!("tab-no-terminal", ["alpha", "--tab"], base, On::Both),
    case!(
        "tab-terminal-without-its-tool",
        ["alpha", "--tab"],
        in_wezterm_without_the_tool,
        On::Both
    ),
    case!(
        "tab-and-cd",
        ["alpha", "--tab", "--cd"],
        in_wezterm,
        On::Both
    ),
    // --- which project a word is --------------------------------------------------------
    case!(
        "word-dot-inside-a-project",
        [".", "--cd"],
        from_inside,
        On::Both
    ),
    case!("word-dotdot", ["..", "--cd"], from_inside, On::Both),
    case!(
        "word-relative-path",
        ["alpha/src", "--cd"],
        from_the_root,
        On::Both
    ),
    case!(
        "word-dot-slash",
        ["./beta tools", "--cd"],
        from_the_root,
        On::Both
    ),
    case!(
        "word-tilde",
        ["~/projects/group/gamma", "--cd"],
        base,
        On::Both
    ),
    case!(
        "word-relative-plain-directory",
        ["../plain/qqdir", "--cd"],
        from_the_root,
        On::Both
    ),
    case!("word-label", ["gamma", "--cd"], base, On::Both),
    case!(
        "word-label-in-another-case",
        ["GAMMA", "--cd"],
        base,
        On::Both
    ),
    case!("word-part-of-one", ["bet", "--cd"], base, On::Both),
    case!(
        "word-label-before-a-directory-of-the-name",
        ["alpha", "--cd"],
        a_directory_named_as_a_project,
        On::Both
    ),
    case!(
        "word-plain-directory-when-no-project-matches",
        ["qqdir", "--cd"],
        from_a_plain_directory,
        On::Both
    ),
    case!(
        "word-matches-several",
        ["alpha", "--cd"],
        two_alphas,
        On::Both
    ),
    case!(
        "word-matches-nothing",
        ["nothing-like-it", "--cd"],
        base,
        On::Both
    ),
    case!(
        "word-zoxide-last",
        ["far", "--cd"],
        zoxide_knows_it,
        On::Both
    ),
    case!(
        "word-zoxide-names-a-subdirectory",
        ["dee", "--cd"],
        zoxide_names_a_subdirectory,
        On::Both
    ),
    case!("word-empty", ["", "--cd"], base, On::Both),
    // --- the picker ---------------------------------------------------------------------
    case!("pick-one", ["--cd"], picks_the_nested_one, On::Both),
    case!(
        "pick-among-candidates",
        ["alpha", "--cd"],
        picks_the_nested_one,
        On::Both
    ),
    case!("pick-cancelled", ["--cd"], picks_nothing, On::Both),
    case!(
        "pick-a-path-never-offered",
        ["--cd"],
        picker_answers_a_path_it_never_offered,
        On::Both,
        "a picker's answer that names a directory it was never given is opened. Decided: only a row that was offered is a selection"
    ),
    case!("pick-no-terminal-lists", [], base, On::Both),
    case!("pick-no-projects", [], nothing_anywhere, On::Both),
    // --- the preferences ----------------------------------------------------------------
    case!("prefs-first-time", ["--prefs"], base, On::Both),
    case!("prefs-already-there", ["--prefs"], prefs_there, On::Both),
    case!(
        "prefs-editor-from-visual",
        ["--prefs"],
        prefs_editor_from_visual,
        On::Both
    ),
    case!(
        "prefs-wins-over-everything",
        ["--prefs", "--list", "alpha", "--cd"],
        base,
        On::Both
    ),
    // --- the registry -------------------------------------------------------------------
    case!("registry-first-entry", ["alpha", "--cd"], base, On::Both),
    case!(
        "registry-entries-order-and-fields-kept",
        ["alpha", "--cd"],
        registry_kept,
        On::Both
    ),
    case!(
        "registry-new-entry-goes-last",
        ["gamma", "--cd"],
        registry_kept,
        On::Both
    ),
    case!(
        "registry-of-another-version",
        ["alpha", "--cd"],
        registry_of_another_version,
        On::Both,
        "a registry of a version this does not know is rewritten as version 1 and its other keys dropped. Decided (H4): never rewritten; the open is refused"
    ),
    case!(
        "registry-cut-short",
        ["alpha", "--cd"],
        registry_cut_short,
        On::Both,
        "a damaged registry is replaced by one holding only the new entry, silently. Decided (H4): preserved byte for byte; the open is refused"
    ),
    case!(
        "registry-empty-file",
        ["alpha", "--cd"],
        registry_empty_file,
        On::Both,
        "as above, for a file that is there and empty (it is not a missing file)"
    ),
    case!(
        "registry-workspaces-a-list",
        ["alpha", "--cd"],
        registry_workspaces_a_list,
        On::Both,
        "a registry of a shape this does not know is rewritten. Decided (H4): refused"
    ),
    case!(
        "registry-workspaces-text",
        ["alpha", "--cd"],
        registry_workspaces_text,
        On::Both,
        "as above"
    ),
    case!(
        "registry-not-an-object",
        ["alpha", "--cd"],
        registry_not_an_object,
        On::Both,
        "a traceback. Decided (H4): refused with what is wrong"
    ),
    case!(
        "registry-not-utf8",
        ["alpha", "--cd"],
        registry_not_utf8,
        On::Both,
        "replaced, silently. Decided (H4, H5): preserved; refused"
    ),
    case!(
        "registry-is-a-directory",
        ["alpha", "--cd"],
        registry_is_a_directory,
        On::Both,
        "a traceback. Decided: refused with what is wrong, nothing after it"
    ),
];

// --- the transcript -------------------------------------------------------------------

/// `-` and six hexadecimal digits at the end of a word: a session name's hash of a path
/// that is different in every run (the world's directory is new each time).
fn settle_digits(text: &str) -> String {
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
            let c = text[at..].chars().next().unwrap();
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

/// A time this run wrote: `"opened": "2026-12-11T09:00:00+00:00"` whose value is not in
/// the file as it was before. Only a value of exactly that shape is hidden, so a time
/// written in another form stays in the record and is seen.
fn settle_times(text: &str, before: &str) -> String {
    const KEY: &str = "\"opened\": \"";
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(KEY) {
        let (head, tail) = rest.split_at(at + KEY.len());
        out.push_str(head);
        let end = tail.find('"').unwrap_or(tail.len());
        let value = &tail[..end];
        let shaped = value.len() == 25
            && value.ends_with("+00:00")
            && value.as_bytes()[10] == b'T'
            && value
                .bytes()
                .enumerate()
                .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19 | 22) || b.is_ascii_digit());
        if shaped && !before.contains(value) {
            out.push_str("<now, UTC to the second>");
        } else {
            out.push_str(value);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// A traceback is the interpreter's, with its own files and line numbers: the first line
/// and the exception are kept.
fn settle_traceback(err: &str) -> String {
    let Some(at) = err.find("Traceback (most recent call last):") else {
        return err.to_string();
    };
    let last = err.trim_end().lines().last().unwrap_or("");
    // (Where in a string an encoder stopped counts the world's own path.)
    let last = match last.split_once(" in position ") {
        Some((before, after)) => {
            let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
            format!("{before} in position <n>{rest}")
        }
        None => last.to_string(),
    };
    format!(
        "{}Traceback (most recent call last):\n  (the interpreter's own lines)\n{last}\n",
        &err[..at]
    )
}

fn shown(content: &Content, before: &str) -> String {
    match content {
        Content::Directory => "(a directory)\n".to_string(),
        Content::Link(target) => format!("(a link to {target})\n"),
        Content::File(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => {
                let text = settle_times(&settle_digits(text), before);
                if text.ends_with('\n') || text.is_empty() {
                    text
                } else {
                    format!("{text}\n(no line break at its end)\n")
                }
            }
            Err(_) => format!("({} bytes, not UTF-8: {bytes:02x?})\n", bytes.len()),
        },
    }
}

fn text_of(state: &BTreeMap<String, (Content, u32)>, path: &str) -> String {
    match state.get(path) {
        Some((Content::File(bytes), _)) => settle_digits(&String::from_utf8_lossy(bytes)),
        _ => String::new(),
    }
}

fn transcript(case: &Case, before: &BTreeMap<String, (Content, u32)>, seen: &Seen) -> String {
    let mut out = String::new();
    let args: Vec<String> = case.args.iter().map(|arg| format!("{arg:?}")).collect();
    out.push_str(&format!("# ws {}\n", args.join(" ")));
    if !case.historical.is_empty() {
        out.push_str(&format!(
            "# historical: what the Python did, not what the Rust is to do: {}\n",
            case.historical
        ));
    }
    out.push_str(&format!("exit: {}\n", seen.code));
    let mut part = |title: &str, body: &str| {
        if !body.is_empty() {
            out.push_str(&format!("--- {title}\n{body}"));
            if !body.ends_with('\n') {
                out.push_str("\n(no line break at its end)\n");
            }
        }
    };
    part("stdout", &settle_digits(&seen.out));
    part("stderr", &settle_traceback(&settle_digits(&seen.err)));
    part("handed back to the shell", &settle_digits(&seen.hand_back));
    for (name, calls) in &seen.calls {
        part(&format!("started: {name}"), &settle_digits(calls));
    }
    // What is on disk afterwards that was not before, or is different, or is gone. The
    // case's own switches (`env`, `cwd`, `tty`…) are in both and so are never listed.
    let settled = |state: &BTreeMap<String, (Content, u32)>| -> BTreeMap<String, (String, u32)> {
        state
            .iter()
            .map(|(path, (content, mode))| {
                (
                    settle_digits(path),
                    (shown(content, &text_of(before, path)), *mode),
                )
            })
            .collect()
    };
    let (was, is) = (settled(before), settled(&seen.state));
    for (path, (content, mode)) in &is {
        let title = match was.get(path) {
            None => "written",
            Some((old, old_mode)) if old != content || old_mode != mode => "changed",
            Some(_) => continue,
        };
        let mode = if cfg!(unix) {
            format!(" (mode {mode:o})")
        } else {
            String::new()
        };
        part(&format!("{title}: {path}{mode}"), content);
    }
    for path in was.keys().filter(|path| !is.contains_key(*path)) {
        out.push_str(&format!("--- removed: {path}\n"));
    }
    out
}

fn record_of(case: &Case) -> PathBuf {
    let suffix = if cfg!(windows) {
        "windows.snap"
    } else {
        "snap"
    };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/phase2/open_reference")
        .join(format!("{}.{suffix}", case.name))
}

fn here(case: &Case) -> bool {
    case.on == On::Both || cfg!(unix)
}

/// The interpreter's own path is in what a picker is told to run for a preview: it is
/// the machine's, not the Python's behaviour.
fn settle_interpreter(seen: &mut Seen, python: &Path) {
    let python = python.display().to_string();
    for record in seen.calls.values_mut() {
        *record = record.replace(&python, "<python>");
    }
}

fn observe(case: &Case, python: &Path) -> String {
    let pristine = World::build(case.name, "pristine", &case.setup);
    // (`--version` is the binary's and touches nothing: the state it is given is the
    // world as the fixture made it.)
    let before = pristine.binary_alone("zsh", &["--version"]).state;
    let world = World::build(case.name, "python", &case.setup);
    assert!(
        world.root.join("only-world-path").exists(),
        "{}: the machine's PATH must be kept out",
        case.name
    );
    let mut seen = world.python(python, "zsh", case.args);
    settle_interpreter(&mut seen, python);
    transcript(case, &before, &seen)
}

/// Every case, against its record. With `WS_BLESS_REFERENCE=1` the records of this OS are
/// written instead, by the Python's own run: a rewritten record is a reviewed change.
#[test]
fn the_python_opens_as_its_records_say() {
    let Some(python) = python() else {
        eprintln!("no Python: the reference cases were not run");
        return;
    };
    let bless = std::env::var_os("WS_BLESS_REFERENCE").is_some();
    let mut problems = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        let now = observe(case, &python);
        let file = record_of(case);
        if bless {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &now).unwrap();
            continue;
        }
        match std::fs::read_to_string(&file) {
            Ok(kept) if kept.replace("\r\n", "\n") == now => {}
            Ok(kept) => problems.push(format!(
                "{}: the Python no longer does what its record says ({}).\n--- record\n{kept}\n--- now\n{now}",
                case.name,
                file.display()
            )),
            Err(_) => problems.push(format!(
                "{}: no record at {} (WS_BLESS_REFERENCE=1 writes it, from the Python, for review)\n--- now\n{now}",
                case.name,
                file.display()
            )),
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n\n"));
}

/// No record without a case and no case without a name of its own: a record left behind
/// by a renamed case would be read as evidence of something nothing checks.
#[test]
fn every_record_has_its_case() {
    let mut names: Vec<&str> = CASES.iter().map(|case| case.name).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(before, names.len(), "two cases share a name");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/open_reference");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let file = entry.unwrap().file_name().to_string_lossy().into_owned();
        let name = file
            .strip_suffix(".windows.snap")
            .or_else(|| file.strip_suffix(".snap"))
            .unwrap_or_else(|| panic!("{file}: not a record"));
        let case = CASES
            .iter()
            .find(|case| case.name == name)
            .unwrap_or_else(|| panic!("{file}: a record of no case"));
        assert!(
            case.on == On::Both || !file.ends_with(".windows.snap"),
            "{file}: a Windows record of a case that is not run there"
        );
    }
}

/// The registry's bytes, as the Python's own writer leaves them (`registry_reference.json`,
/// written by `support/registry_reference.py`): the record is what the Python at hand
/// writes now, on this OS.
#[test]
fn the_registry_record_is_what_the_python_writes() {
    let Some(python) = python() else {
        eprintln!("no Python: the registry record was not compared");
        return;
    };
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/registry_reference.py");
    let scratch = World::build("registry-reference", "check", &|_| {});
    let checked = std::process::Command::new(&python)
        .arg(script)
        .arg("--check")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONUTF8", "1")
        // Its temporary state directories are made here and go with this world.
        .env("TMPDIR", scratch.root.join("tmp"))
        .env("TEMP", scratch.root.join("tmp"))
        .env("TMP", scratch.root.join("tmp"))
        .env_remove("WS_STATE_DIR")
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}{}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
}

/// The record's own shape, with no Python: every case has the bytes before and after (or
/// says the Python raised), the writer's output is ASCII with a final line break and LF
/// only, nothing but the registry is left in the directory, and the cases the owner
/// decided against are marked as history.
#[test]
fn the_registry_record_is_whole() {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/registry_reference.json");
    let mut cases: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let head = cases.remove(0);
    assert_eq!(head["cases"].as_u64().unwrap() as usize, cases.len());
    assert!(cases.len() >= 20);
    let bytes = |hex: &str| -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    };
    let mut historical = 0;
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        assert_eq!(case["raised"], "", "{name}");
        assert_eq!(
            case["left_in_the_directory"],
            serde_json::json!(["workspaces.json"]),
            "{name}: a temporary file was left"
        );
        let after = bytes(case["after"].as_str().unwrap());
        assert!(after.is_ascii(), "{name}: the writer's output is not ASCII");
        assert!(
            after.ends_with(b"\n}\n") && !after.contains(&b'\r'),
            "{name}"
        );
        assert!(
            after.starts_with(b"{\n \"version\": 1,\n \"workspaces\": {\n"),
            "{name}"
        );
        let text = String::from_utf8(after).unwrap();
        assert_eq!(case["shown"].as_str().unwrap(), text, "{name}");
        // The entry written: last unless it was there before, and exactly these two fields.
        let session = case["session"].as_str().unwrap();
        assert!(
            text.contains(&format!("  \"{session}\": {{\n   \"path\": \""))
                && text.contains("\",\n   \"opened\": \"2026-12-11T09:08:07+00:00\"\n  }"),
            "{name}"
        );
        historical += usize::from(case.get("historical").is_some());
    }
    assert_eq!(historical, 7, "the cases the Rust is not to reproduce");
}

/// What the settling hides is only what differs between two correct runs.
#[test]
fn only_a_runs_own_digits_and_times_are_hidden() {
    assert_eq!(
        settle_digits("alpha-0a1b2c x-0a1b2cd y-0a1b2 z-0A1B2C beta-tools-ffffff\n"),
        "alpha-<digits> x-0a1b2cd y-0a1b2 z-0A1B2C beta-tools-<digits>\n"
    );
    let before = "\"opened\": \"2026-12-01T10:00:00+00:00\"";
    assert_eq!(
        settle_times(
            "\"opened\": \"2026-12-01T10:00:00+00:00\" \"opened\": \"2026-12-11T09:08:07+00:00\" \"opened\": \"2026-12-11 09:08:07\" \"opened\": \"x\"",
            before
        ),
        "\"opened\": \"2026-12-01T10:00:00+00:00\" \"opened\": \"<now, UTC to the second>\" \"opened\": \"2026-12-11 09:08:07\" \"opened\": \"x\""
    );
    assert_eq!(
        settle_traceback(
            "ws: x\nTraceback (most recent call last):\n  File \"a\", line 3\nValueError: No closing quotation\n"
        ),
        "ws: x\nTraceback (most recent call last):\n  (the interpreter's own lines)\nValueError: No closing quotation\n"
    );
}
