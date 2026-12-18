//! What the Python's `ws open` did when it did something, on record, and the binary held
//! to it.
//!
//! `phase2.rs` compares a run with a snapshot and requires that it leaves nothing behind,
//! so it can hold only the forms of `open` that write nothing. The forms here write the
//! registry, hand a `cd` back, write a layout, and start `hc`, `zellij`, `wezterm`, `wt`,
//! `fzf` and an editor. Each case was the Python started by itself in a closed world where
//! every one of those is a stand-in that records how it was started and does nothing; what
//! was observed is a transcript (`fixtures/phase2/open_reference/<case>.snap`, and
//! `.windows.snap` on Windows).
//!
//! The records were written only by the Python (stage 2.4b, step 0) and are frozen: the
//! Python that wrote them was removed at stage 2.4c, after the binary that does all of
//! `open` (0.1.16) was deployed and accepted, so nothing can write them again and nothing
//! here does. `the_records_are_the_ones_the_python_wrote` holds every one of them to a
//! digest. Until 2.4c a test here ran the Python at each run and compared it with its own
//! records (`the_python_opens_as_its_records_say`); that test went with the Python, and
//! what it guarded (that the records are the Python's and unchanged) is now the digest.
//!
//! The binary is held to each record (`the_rust_opens_as_the_records_say_or_as_was_decided`),
//! with one thing said plainly in each record that needs it: a case marked `historical`
//! records a behaviour of the Python's that the Rust is **not** to reproduce (the owner's
//! decisions, plan section I). The record says what the Python did; the note says what
//! was decided, and the Rust is then held to the decision by an assertion of its own.
//!
//! No test here reaches a program of the machine's: every world keeps the machine's PATH
//! out, and `World::seen` refuses to start `open` from a world that is not closed off.

#[path = "support/worlds.rs"]
mod worlds;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use worlds::{Content, Seen, World};

#[derive(Clone, Copy, PartialEq)]
enum On {
    /// herdr-core and zellij: the Python holds sessions on Unix only.
    Unix,
    /// Everything that does not need a session holder, on each OS in its own record.
    Both,
    /// What only Windows shows.
    Windows,
}

struct Case {
    name: &'static str,
    args: &'static [&'static str],
    setup: fn(&World),
    on: On,
    /// Empty, or what in this record the Rust is not to reproduce, and what was decided.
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
    // Joined whole, so on Windows the path is half `\` and half `/`: the accepted Windows
    // records hold it so (`registry-new-entry-goes-last` keeps that entry untouched), and
    // they are not rewritten. It is the same directory in another spelling, which is
    // what an entry written by hand or by another tool can be: the Rust reopens it.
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
        // As herdr-core's `RunResult` identifies what it made: the address, and what was
        // started. (No `name`: a stand-in's one answer cannot hold each case's own, and
        // a name that is not the one asked for is refused. The Python reads none of it.)
        "{\"address\":\"t9\",\"argv\":[\"/usr/bin/zsh\"]}\n",
    );
    world.write(
        "fake/hc.rules",
        "ls --json\thc-ls.json\t0\nrun --bg\thc-run.json\t0\n",
    ); // herdr-core's own setting of the shell its new terminals run. The Python does not
    // read it (its records are the same with and without); the Rust types a line only
    // where this establishes a POSIX shell.
    world.write(
        "home/.config/herdr-core/config.toml",
        "history_mb = 2048\nshell = [\"zsh\"]\n",
    );
}

fn hc_empty(world: &World) {
    hc(world, &[]);
}

/// alpha's terminal is live, and the registry has alpha's name for alpha's directory (as
/// every workspace the Python opened has: it records before it creates).
fn hc_alpha_running(world: &World) {
    hc_live_without_a_record(world);
    let name = session(world, "home/projects/alpha", "alpha");
    registry(
        world,
        &[(&name, "home/projects/alpha", "2026-12-01T10:00:00+00:00")],
    );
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
    let name = hc_name(world, "home/projects/alpha", "alpha");
    hc(world, &[(&name, "t3"), ("main", "t1")]);
}

fn hc_name_recorded_for_a_missing_directory(world: &World) {
    hc_empty(world);
    let name = session(world, "home/projects/alpha", "alpha");
    registry(
        world,
        &[(&name, "elsewhere/gone", "2026-12-01T10:00:00+00:00")],
    );
}

fn hc_ls_does_not_answer(world: &World) {
    hc_empty(world);
    world.write(
        "fake/hc.rules",
        "ls --json\thc-ls.json\t0\t\t7000\nrun --bg\thc-run.json\t0\n",
    );
}

fn hc_attach_fails(world: &World) {
    hc_alpha_running(world);
    world.write("fake/hc.rules", "ls --json\thc-ls.json\t0\nattach \t\t3\n");
}

fn hc_run_fails_saying_nothing(world: &World) {
    hc_empty(world);
    world.write("fake/hc.rules", "ls --json\thc-ls.json\t0\nrun --bg\t\t1\n");
}

fn hc_and_a_person(world: &World) {
    hc_alpha_running(world);
    world.project("home/projects/group/alpha");
    world.person(&["group/alpha"], "");
}

/// The `dev` layout as it was shipped when these records were made: a copy, so that a
/// later edit to the dotfile does not move records that can no longer be made again.
const DEV_LAYOUT: &str = include_str!("fixtures/phase2/dev-layout.kdl");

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

fn zellij_alpha_unrecorded(world: &World, rest: &str) {
    let name = session(world, "home/projects/alpha", "alpha");
    zellij(
        world,
        &format!("other [Created 1m ago]\n{name} [Created 2h ago]{rest}\n"),
    );
}

/// alpha's session is there, and the registry has its name for alpha's directory.
fn zellij_alpha(world: &World, rest: &str) {
    zellij_alpha_unrecorded(world, rest);
    let name = session(world, "home/projects/alpha", "alpha");
    registry(
        world,
        &[(&name, "home/projects/alpha", "2026-12-01T10:00:00+00:00")],
    );
}

fn zellij_live_without_a_record(world: &World) {
    zellij_alpha_unrecorded(world, "");
}

fn zellij_list_fails(world: &World) {
    zellij_empty(world);
    world.write("fake/zellij.rules", "list-sessions\t\t1\n");
}

fn zellij_layout_preference(world: &World) {
    zellij_empty(world);
    world.write("cfg/projects.toml", "layout = \"ops\"\neditor = \"hx\"\n");
}

fn zellij_config_dir(world: &World) {
    zellij_empty(world);
    world.write(
        "elsewhere/zj/layouts/dev.kdl",
        "layout {\n    pane name=\"editor\"\n}\n",
    );
    env(world, "ZELLIJ_CONFIG_DIR=<ROOT>/elsewhere/zj");
    startup(world, "startup = { editor = \"hx\" }");
}

fn zellij_inside_its_own(world: &World) {
    zellij_alpha(world, "");
    env(world, "ZELLIJ=0");
    let name = session(world, "home/projects/alpha", "alpha");
    env(world, &format!("ZELLIJ_SESSION_NAME={name}"));
}

fn zellij_create_background_fails(world: &World) {
    zellij_inside_creating(world);
    world.write(
        "fake/zellij.rules",
        "list-sessions\tzellij-ls.txt\t0\n--create-background\t\t4\n",
    );
}

fn zellij_startup_not_a_table(world: &World) {
    zellij_empty(world);
    startup(world, "startup = \"hx\"");
}

fn layout_pane_in_a_block_comment(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        /*\n        pane name=\"editor\" size=\"10%\"\n        */\n        pane name=\"editor\"\n    }\n}\n",
    );
}

fn layout_attribute_with_a_slash(world: &World) {
    layout(
        world,
        "layout {\n    tab {\n        pane name=\"editor\" cwd=\"/srv/x\"\n    }\n}\n",
    );
}

fn layout_crlf(world: &World) {
    layout(
        world,
        "layout {\r\n    tab {\r\n        pane name=\"editor\"\r\n    }\r\n}\r\n",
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

fn wezterm_fails(world: &World) {
    in_wezterm(world);
    world.write("fake/wezterm.exit", "2\n");
}

fn hand_back_file_has_a_line(world: &World) {
    base(world);
    world.write("out/ws-out", "insert\tearlier\n");
}

fn broken_preferences(world: &World) {
    base(world);
    world.write("cfg/projects.toml", "editor = \"hx\nroots = [\n");
}

fn editor_fails(world: &World) {
    base(world);
    world.write("fake/ws-test-editor.exit", "3\n");
}

fn no_zoxide(world: &World) {
    base(world);
    for name in ["zoxide", "zoxide.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(name));
    }
}

fn at_a_terminal_without_fzf(world: &World) {
    base(world);
    world.write("tty", "");
}

fn picks_what_matches_nothing(world: &World) {
    picking(world, "!none");
}

fn windows_with_session_holders(world: &World) {
    both(world);
    env(world, "WS_MUX=hc");
}

fn from_home(world: &World) {
    base(world);
    from(world, "home");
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
        "typed by name and quoted for a POSIX shell. The text typed is the reference; where it goes and when is decided otherwise: only into the terminal this run created, and only for a shell whose syntax is established"
    ),
    case!(
        "hc-create-from-preferences",
        ["alpha"],
        hc_prefs,
        On::Unix,
        "typed by name and quoted for a POSIX shell (as `hc-create-editor-and-task`). The text typed is the reference; where it goes and when is decided otherwise: only into the terminal this run created, and only for a shell whose syntax is established"
    ),
    case!(
        "hc-create-editor-with-a-quote",
        ["alpha"],
        hc_editor_quote,
        On::Unix,
        "typed by name and quoted for a POSIX shell (as `hc-create-editor-and-task`). The text typed is the reference; where it goes and when is decided otherwise: only into the terminal this run created, and only for a shell whose syntax is established"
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
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
    ),
    case!(
        "hc-inside-and-none-yet",
        ["beta tools"],
        hc_inside_creating,
        On::Unix,
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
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
        "a live terminal of the name is attached to though the registry has no entry saying it is this project's. Decided (H10): not adopted; the ambiguity is reported"
    ),
    case!(
        "hc-name-recorded-for-a-missing-directory",
        ["alpha"],
        hc_name_recorded_for_a_missing_directory,
        On::Unix,
        "the entry of a directory that is no longer there is taken over. Decided (H10): never taken over; refused when ownership cannot be established"
    ),
    case!(
        "hc-ls-does-not-answer",
        ["alpha"],
        hc_ls_does_not_answer,
        On::Unix,
        "a session query that does not answer in five seconds is read as `no sessions` and a create is attempted. Decided: Unknown is never permission to create"
    ),
    case!("hc-attach-fails", ["alpha"], hc_attach_fails, On::Unix),
    case!(
        "hc-run-fails-saying-nothing",
        ["alpha"],
        hc_run_fails_saying_nothing,
        On::Unix
    ),
    case!(
        "hc-pick-with-states",
        [],
        hc_and_a_person,
        On::Unix,
        "the rows, their order and their state words are the reference; the picker's command line is not (as `pick-one`)"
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
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
    ),
    case!(
        "zellij-startup-no-such-pane",
        ["alpha"],
        zellij_startup_no_such_pane,
        On::Unix,
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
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
        On::Unix,
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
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
        On::Unix,
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
    ),
    case!(
        "zellij-layout-no-layout-block",
        ["alpha"],
        layout_no_layout_block,
        On::Unix,
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
    ),
    case!(
        "zellij-layout-pane-closed-on-its-line",
        ["alpha"],
        layout_pane_closed_on_its_line,
        On::Unix,
        "the refusal is the reference; that the registry was already written is not. Decided (H7): a refused open is not recorded"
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
    case!(
        "zellij-live-session-without-a-record",
        ["alpha"],
        zellij_live_without_a_record,
        On::Unix,
        "a live session of the name is attached to though the registry has no entry saying it is this project's. Decided (H10): not adopted; the ambiguity is reported"
    ),
    case!(
        "zellij-list-fails",
        ["alpha"],
        zellij_list_fails,
        On::Unix,
        "a session query that fails is read as `no sessions` and a create is attempted. Decided: Unknown is never permission to create"
    ),
    case!(
        "zellij-layout-preference",
        ["alpha"],
        zellij_layout_preference,
        On::Unix
    ),
    case!("zellij-config-dir", ["alpha"], zellij_config_dir, On::Unix),
    case!(
        "zellij-layout-path-not-a-file",
        ["alpha", "--layout", "~/nowhere.kdl", "--run", "dev"],
        zellij_empty,
        On::Unix,
        "the refusal is the reference; that the registry was already written is not (H7)"
    ),
    case!(
        "zellij-inside-its-own-session",
        ["alpha"],
        zellij_inside_its_own,
        On::Unix
    ),
    case!(
        "zellij-create-background-fails",
        ["beta tools"],
        zellij_create_background_fails,
        On::Unix
    ),
    case!(
        "zellij-startup-not-a-table",
        ["alpha"],
        zellij_startup_not_a_table,
        On::Unix,
        "a `startup` that is not a table is passed over in silence. Decided (H9): a preference of the wrong type refuses the open, naming the key"
    ),
    case!(
        "zellij-layout-pane-in-a-block-comment",
        ["alpha"],
        layout_pane_in_a_block_comment,
        On::Unix,
        "a pane inside a comment that runs over several lines is taken for the pane, and the real one is left alone. Decided: a layout that cannot be transformed with confidence is refused"
    ),
    case!(
        "zellij-layout-attribute-with-a-slash",
        ["alpha"],
        layout_attribute_with_a_slash,
        On::Unix,
        "a pane with any `/` after its name on the line is not found (the pattern stops at one), and the registry was already written (H7). Recorded as it is; whether such a pane is to be supported is for the implementation's plan"
    ),
    case!("zellij-layout-crlf", ["alpha"], layout_crlf, On::Unix),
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
        "the Python records the path first, with a lone surrogate escape (not text a strict JSON reader accepts), and then stops with a traceback when it comes to write the hand-back, leaving that file empty. Decided (H5): a path that cannot be represented faithfully is refused before anything is written"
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
    case!(
        "tab-spawn-fails",
        ["alpha", "--tab"],
        wezterm_fails,
        On::Both
    ),
    case!(
        "cd-hand-back-file-has-a-line",
        ["alpha", "--cd"],
        hand_back_file_has_a_line,
        On::Both
    ),
    case!(
        "cd-broken-preferences",
        ["alpha", "--cd"],
        broken_preferences,
        On::Both
    ),
    case!(
        "windows-session-holders-are-not-used",
        ["alpha"],
        windows_with_session_holders,
        On::Windows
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
    case!("word-empty-is-no-word", ["", "--cd"], base, On::Both),
    case!(
        "word-only-in-a-parent-directory",
        ["group", "--cd"],
        base,
        On::Both
    ),
    case!(
        "word-absolute-path",
        ["<ROOT>/home/projects/alpha/src", "--cd"],
        base,
        On::Both
    ),
    case!(
        "word-a-file",
        ["<ROOT>/home/projects/alpha/.git/HEAD", "--cd"],
        base,
        On::Both
    ),
    case!("word-tilde-alone", ["~", "--cd"], base, On::Both),
    case!("word-session-name", ["<ALPHA>", "--cd"], base, On::Both),
    case!(
        "word-backslash",
        ["projects\\alpha", "--cd"],
        from_home,
        On::Both
    ),
    case!(
        "word-no-zoxide",
        ["nothing-like-it", "--cd"],
        no_zoxide,
        On::Both
    ),
    case!(
        "preview-with-no-project",
        ["--preview"],
        base,
        On::Both,
        "a traceback. Decided (H1): a usage error, exit 2"
    ),
    // --- the picker ---------------------------------------------------------------------
    case!(
        "pick-one",
        ["--cd"],
        picks_the_nested_one,
        On::Both,
        "what is offered, in what order, and what is then opened are the reference. The picker's own command line is not: the Python gives each row its path as a hidden first field and reads that back; decided: rows are numbered and only a row that was offered is read back (`ui::fzf_row`)"
    ),
    case!(
        "pick-among-candidates",
        ["alpha", "--cd"],
        picks_the_nested_one,
        On::Both,
        "what is offered, in what order, and what is then opened are the reference. The picker's own command line is not: the Python gives each row its path as a hidden first field and reads that back; decided: rows are numbered and only a row that was offered is read back (`ui::fzf_row`)"
    ),
    case!(
        "pick-cancelled",
        ["--cd"],
        picks_nothing,
        On::Both,
        "what is offered, in what order, and what is then opened are the reference. The picker's own command line is not: the Python gives each row its path as a hidden first field and reads that back; decided: rows are numbered and only a row that was offered is read back (`ui::fzf_row`)"
    ),
    case!(
        "pick-nothing-matches",
        ["--cd"],
        picks_what_matches_nothing,
        On::Both,
        "what is offered, in what order, and what is then opened are the reference. The picker's own command line is not: the Python gives each row its path as a hidden first field and reads that back; decided: rows are numbered and only a row that was offered is read back (`ui::fzf_row`)"
    ),
    case!(
        "pick-no-fzf-at-a-terminal",
        ["--cd"],
        at_a_terminal_without_fzf,
        On::Both
    ),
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
    case!("prefs-editor-fails", ["--prefs"], editor_fails, On::Both),
    case!(
        "prefs-wins-over-everything",
        ["--prefs", "--list", "alpha", "--cd"],
        base,
        On::Both
    ),
    // --- the registry -------------------------------------------------------------------
    case!("registry-first-entry", ["alpha", "--cd"], base, On::Both),
    case!(
        "registry-reopened-entry-keeps-its-place",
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

/// The six digits a session name ends in, for every directory of a world: each is the
/// hash of that directory's own resolved path, which is new in every run. Only these are
/// hidden. Digits that are of no directory of the world (a fixture's literal key, or a
/// name made from the wrong path) stay in the record as they are and are seen.
fn digits_of(world: &World) -> std::collections::BTreeSet<String> {
    fn walk(dir: &Path, into: &mut std::collections::BTreeSet<String>) {
        if let Ok(name) = ws::workspace::identity::session_name(dir, OsStr::new("x")) {
            into.insert(name[name.len() - 6..].to_string());
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
                walk(&path, into);
            }
        }
    }
    let mut found = std::collections::BTreeSet::new();
    for part in ["home", "elsewhere"] {
        walk(&world.root.join(part), &mut found);
    }
    found
}

/// `-` and six hexadecimal digits at the end of a word, where the digits are one of
/// `known` (a directory of this world's): `-<digits>`.
fn settle_digits(text: &str, known: &std::collections::BTreeSet<String>) -> String {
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
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'-' && *b != b'_')
            && known.contains(&text[at + 1..at + 7]);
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
/// the file as it was before. Only a value of exactly that shape, and within a day of
/// now in UTC, is hidden: a time written in another form, in local time far from UTC, or
/// made up, stays in the record and is seen.
fn settle_times(text: &str, before: &str) -> String {
    const KEY: &str = "\"opened\": \"";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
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
        let recent = shaped && seconds_of(value).is_some_and(|then| (now - then).abs() < 86_400);
        if recent && !before.contains(value) {
            out.push_str("<now, UTC to the second>");
        } else {
            out.push_str(value);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// `2026-12-11T09:08:07+00:00` as seconds since 1970 (the civil-date arithmetic, no
/// library: this file's own clock check must not lean on the code under test).
fn seconds_of(stamp: &str) -> Option<i64> {
    let n = |from: usize, to: usize| stamp.get(from..to)?.parse::<i64>().ok();
    let (y, m, d, h, min, sec) = (
        n(0, 4)?,
        n(5, 7)?,
        n(8, 10)?,
        n(11, 13)?,
        n(14, 16)?,
        n(17, 19)?,
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400 + h * 3600 + min * 60 + sec)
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
    // (A TypeError's words are the interpreter's own and change between its versions.)
    let last = match last.strip_prefix("TypeError:") {
        Some(_) => "TypeError: (the interpreter's own wording)".to_string(),
        None => last,
    };
    format!(
        "{}Traceback (most recent call last):\n  (the interpreter's own lines)\n{last}\n",
        &err[..at]
    )
}

/// The process's umask (Linux: from `/proc`), so that a mode is recorded as the rule that
/// made it and not as what this machine's umask turned it into.
fn umask() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("Umask:"))?;
    u32::from_str_radix(line.split_whitespace().nth(1)?, 8).ok()
}

fn mode_words(mode: u32, directory: bool) -> String {
    if cfg!(not(unix)) {
        return String::new();
    }
    let open = if directory { 0o777 } else { 0o666 };
    match umask() {
        Some(mask) if mode == open & !mask => {
            format!(" (mode: {open:o} less the umask)")
        }
        _ => format!(" (mode {mode:o})"),
    }
}

struct Settled<'a> {
    known: &'a std::collections::BTreeSet<String>,
}

impl Settled<'_> {
    fn shown(&self, content: &Content, before: &str) -> String {
        match content {
            Content::Directory => "(a directory)\n".to_string(),
            Content::Link(target) => format!("(a link to {target})\n"),
            // (No record holds one: it differs from any.)
            Content::Special(what) => format!("({what}, never read)\n"),
            Content::File(bytes) if bytes.is_empty() => "(an empty file)\n".to_string(),
            Content::File(bytes) => match std::str::from_utf8(bytes) {
                Ok(text) => {
                    let text = settle_times(&settle_digits(text, self.known), before);
                    if text.ends_with('\n') {
                        text
                    } else {
                        format!("{text}\n(no line break at its end)\n")
                    }
                }
                Err(_) => format!("({} bytes, not UTF-8: {bytes:02x?})\n", bytes.len()),
            },
        }
    }

    /// path -> (what is there, shown; its mode; whether it is a directory). The records are
    /// frozen from before 0.1.20: the registry's lock file, while it is an empty ordinary
    /// file, is the one thing left out (`worlds::left_out_of_frozen_records`, J11).
    fn state(
        &self,
        state: &BTreeMap<String, (Content, u32)>,
        before: &BTreeMap<String, String>,
    ) -> BTreeMap<String, (String, u32, bool)> {
        worlds::as_frozen_records_saw_it(state)
            .iter()
            .map(|(path, (content, mode))| {
                let path = settle_digits(path, self.known);
                let was = before.get(&path).map(String::as_str).unwrap_or("");
                let shown = self.shown(content, was);
                (path, (shown, *mode, matches!(content, Content::Directory)))
            })
            .collect()
    }
}

/// What one side of a case left, ready to be compared and shown.
struct Observed {
    seen: Seen,
    known: std::collections::BTreeSet<String>,
    /// The hand-back file is there (it may be empty: `Seen` cannot say).
    hand_back_there: bool,
}

fn transcript(case: &Case, before: &Observed, after: &Observed) -> String {
    let known = &after.known;
    let seen = &after.seen;
    let mut out = String::new();
    let args: Vec<String> = case.args.iter().map(|arg| format!("{arg:?}")).collect();
    out.push_str(&format!("# ws {}\n", args.join(" ")));
    if !case.historical.is_empty() {
        out.push_str(&format!(
            "# not a requirement on the Rust as it stands: {}\n",
            case.historical
        ));
    }
    out.push_str(&format!("exit: {}\n", seen.code));
    let mut part = |title: &str, body: &str| {
        out.push_str(&format!("--- {title}\n{body}"));
        if !body.ends_with('\n') {
            out.push_str("\n(no line break at its end)\n");
        }
    };
    if !seen.out.is_empty() {
        part("stdout", &settle_digits(&seen.out, known));
    }
    if !seen.err.is_empty() {
        part(
            "stderr",
            &settle_traceback(&settle_digits(&seen.err, known)),
        );
    }
    if !seen.hand_back.is_empty() {
        part(
            "handed back to the shell",
            &settle_digits(&seen.hand_back, known),
        );
    } else if after.hand_back_there {
        part(
            "handed back to the shell",
            "(the file is there, and empty)\n",
        );
    }
    for (name, calls) in &seen.calls {
        part(&format!("started: {name}"), &settle_digits(calls, known));
    }
    // What is on disk afterwards that was not before, or is different, or is gone. The
    // case's own switches (`env`, `cwd`, `tty`…) are in both and so are never listed. An
    // empty file is said to be one: a file emptied is a change like any other.
    let was_text: BTreeMap<String, String> = before
        .seen
        .state
        .iter()
        .filter_map(|(path, (content, _))| match content {
            Content::File(bytes) => Some((
                settle_digits(path, &before.known),
                settle_digits(&String::from_utf8_lossy(bytes), &before.known),
            )),
            _ => None,
        })
        .collect();
    let was = Settled {
        known: &before.known,
    }
    .state(&before.seen.state, &BTreeMap::new());
    let is = Settled { known }.state(&seen.state, &was_text);
    for (path, (content, mode, directory)) in &is {
        let title = match was.get(path) {
            None => "written",
            Some((old, old_mode, _)) if old != content || old_mode != mode => "changed",
            Some(_) => continue,
        };
        part(
            &format!("{title}: {path}{}", mode_words(*mode, *directory)),
            content,
        );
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
    match case.on {
        On::Both => true,
        On::Unix => cfg!(unix),
        On::Windows => cfg!(windows),
    }
}

/// A case's words, with what only a built world knows put in: `<ROOT>` is the world's
/// directory, `<ALPHA>` the session name of its project `alpha`.
fn words(case: &Case, world: &World) -> Vec<String> {
    case.args
        .iter()
        .map(|arg| {
            arg.replace("<ROOT>", &world.root.display().to_string())
                .replace("<ALPHA>", &session(world, "home/projects/alpha", "alpha"))
        })
        .collect()
}

/// Two things about where the worlds are made would change what the Python does, for
/// reasons that have nothing to do with it, and are refused here by name instead of
/// being seen as forty failures: the Python matches a word against a project's WHOLE
/// path, so a word of a case must not occur in the temporary directory's own path; and
/// it quotes a path with a character a shell would read, so that path must need no
/// quoting. (Set `TMPDIR` to a plain one.)
fn refuse_a_misleading_place(case: &Case, world: &World) {
    let root = world.root.display().to_string();
    let plain = if cfg!(windows) {
        !root.contains([' ', '\t', '"'])
    } else {
        root.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c))
    };
    assert!(
        plain,
        "{root}: the temporary directory's path would be quoted wherever the Python prints \
         a command line, and every record would differ for that reason alone. Run with a \
         TMPDIR whose path needs no quoting."
    );
    let lower = root.to_lowercase();
    for word in case.args.iter().skip(1).take(1) {
        let word = word.to_lowercase();
        let a_name = word.len() >= 2
            && !word.starts_with('-')
            && !word.starts_with('<')
            && !word.contains(['/', '\\', '~', '.']);
        assert!(
            !(a_name && lower.contains(&word)),
            "{}: its word {word:?} occurs in the temporary directory's own path ({root}), \
             and the Python matches a word against a project's whole path: every project \
             would match. Run with another TMPDIR.",
            case.name
        );
    }
}

/// The records are the ones the Python wrote: every transcript here, the registry record
/// and the layout fixture, by a digest of their names and contents (as git holds them: a
/// Windows checkout's line endings do not count). A record cannot be rewritten from the
/// Python any more; a change to one is a change to what the binary is required to do, and
/// is the owner's to approve, with this digest.
#[test]
fn the_records_are_the_ones_the_python_wrote() {
    use sha2::{Digest, Sha256};
    let hex = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    let manifest = |dir: &Path, wanted: &dyn Fn(&str) -> bool| -> (usize, String) {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| wanted(name))
            .collect();
        names.sort();
        let mut all = Vec::new();
        for name in &names {
            let bytes: Vec<u8> = std::fs::read(dir.join(name))
                .unwrap()
                .into_iter()
                .filter(|byte| *byte != b'\r')
                .collect();
            all.extend_from_slice(name.as_bytes());
            all.push(0);
            all.extend_from_slice(hex(&bytes).as_bytes());
            all.push(b'\n');
        }
        (names.len(), hex(&all))
    };
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2");
    assert_eq!(
        manifest(&fixtures.join("open_reference"), &|name| name
            .ends_with(".snap")),
        (
            199,
            "62f3b027a06692af20a2759486e4ed8bedbdb12d4ce011409a34dba4d317e050".to_string()
        ),
        "a transcript of the Python's open was added, removed or changed"
    );
    assert_eq!(
        manifest(&fixtures.join("snapshots"), &|name| {
            name.starts_with("open-") && name.ends_with(".snap")
        }),
        (
            173,
            "7f9dc0d0e823be6f3d65ad4bf4659cb6175ab996201a38b3eba91acc0e7f81cd".to_string()
        ),
        "a snapshot of the Python's open (phase2.rs) was added, removed or changed"
    );
    assert_eq!(
        manifest(&fixtures, &|name| {
            name == "registry_reference.json" || name == "dev-layout.kdl"
        }),
        (
            2,
            "c929d9d7cfb7608513b0eeb486bdb2e5207d04b478711b5d558c723cd927bb67".to_string()
        ),
        "the registry record or the layout fixture was changed"
    );
}

/// The one exclusion of the comparison with the frozen records (the owner's amended J11,
/// plan 2.6d I): the registry's lock file, exactly at `state/workspaces.lock` and only while
/// it is an empty ordinary file, is left out of what is compared. Every other form at that
/// path (a special entry included: a pipe, a reparse point that is not a link), and an empty
/// file at any other path, is still compared and shown, and nothing else is touched.
#[test]
fn the_lock_file_is_the_one_thing_the_records_are_not_compared_with() {
    let known = std::collections::BTreeSet::new();
    let settled = Settled { known: &known };
    let shown = |entries: &[(&str, Content)]| -> Vec<String> {
        let state: BTreeMap<String, (Content, u32)> = entries
            .iter()
            .map(|(path, content)| (path.to_string(), (content.clone(), 0o600)))
            .collect();
        settled
            .state(&state, &BTreeMap::new())
            .into_keys()
            .collect()
    };
    let registry = ("state/workspaces.json", Content::File(b"{}\n".to_vec()));
    assert_eq!(
        shown(&[
            registry.clone(),
            (worlds::LOCK_FILE, Content::File(Vec::new()))
        ]),
        ["state/workspaces.json"]
    );
    for (what, entry) in [
        (
            "a lock file with something in it",
            (worlds::LOCK_FILE, Content::File(b"x".to_vec())),
        ),
        (
            "a directory at its path",
            (worlds::LOCK_FILE, Content::Directory),
        ),
        (
            "a directory there, as a listing names one",
            ("state/workspaces.lock/", Content::Directory),
        ),
        (
            "a link at its path",
            (worlds::LOCK_FILE, Content::Link("elsewhere".to_string())),
        ),
        (
            "a named pipe at its path",
            (
                worlds::LOCK_FILE,
                Content::Special("a named pipe".to_string()),
            ),
        ),
        (
            "a reparse point that is not a link at its path",
            (
                worlds::LOCK_FILE,
                Content::Special("a reparse point that is not a link".to_string()),
            ),
        ),
        (
            "an empty file at another path",
            ("workspaces.lock", Content::File(Vec::new())),
        ),
        (
            "an empty file below it",
            ("state/sub/workspaces.lock", Content::File(Vec::new())),
        ),
        (
            "an empty file of another name",
            ("state/workspaces.lock.tmp", Content::File(Vec::new())),
        ),
        (
            "an empty file of another case",
            ("state/Workspaces.lock", Content::File(Vec::new())),
        ),
        (
            "an empty file in another state directory",
            ("home/state/workspaces.lock", Content::File(Vec::new())),
        ),
        (
            "an empty registry",
            ("state/workspaces.json", Content::File(Vec::new())),
        ),
    ] {
        let mut expected = vec![entry.0.to_string()];
        if entry.0 != registry.0 {
            expected.push(registry.0.to_string());
        }
        expected.sort();
        assert_eq!(
            shown(&[registry.clone(), entry.clone()]),
            expected,
            "{what}"
        );
    }
    // A special entry is shown for what it is, never as the empty file it is not.
    let special = settled.shown(
        &Content::Special("a reparse point that is not a link".to_string()),
        "",
    );
    assert_eq!(
        special,
        "(a reparse point that is not a link, never read)\n"
    );
    assert_ne!(special, settled.shown(&Content::File(Vec::new()), ""));
}

/// What the binary does for a case: the same world, the same words, the same transcript.
fn observe_rust(case: &Case) -> String {
    let pristine = World::build(case.name, "pristine", &case.setup);
    let before = Observed {
        known: digits_of(&pristine),
        hand_back_there: false,
        seen: pristine.binary_alone("zsh", &["--version"]),
    };
    let world = World::build(case.name, "rust", &case.setup);
    refuse_a_misleading_place(case, &world);
    let words = words(case, &world);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let known = digits_of(&world);
    let seen = world.binary_alone("zsh", &words);
    assert!(
        !seen.calls.contains_key("python-trap"),
        "{}: a Python was started",
        case.name
    );
    let after = Observed {
        known: known.union(&digits_of(&world)).cloned().collect(),
        hand_back_there: world.root.join("out").join("ws-out").exists(),
        seen,
    };
    transcript(case, &before, &after)
}

/// A transcript with each question of what is live counted once. The Rust asks what
/// holds workspaces what is live when it decides and again before it creates or
/// attaches (the Python asks once); in the picker it asks for the rows and for the
/// open. The question is read-only and its repetition is the decided re-validation, so
/// the comparison is of everything else.
fn looks_once(transcript: &str) -> String {
    let mut out = Vec::new();
    let mut seen_look = false;
    for line in transcript.lines() {
        if line.starts_with("--- ") {
            seen_look = false;
        }
        let look = line.starts_with("ls\t--json\t")
            || line.starts_with("list-sessions\t--no-formatting\t");
        if look && seen_look {
            continue;
        }
        seen_look |= look;
        out.push(line);
    }
    out.join("\n") + "\n"
}

/// What the Rust is held to for a case.
enum Expect {
    /// The Python's record, exactly (each question of what is live counted once).
    Same,
    /// The Python's record, after the same lines are taken out of both: what a decision
    /// changed, which the check beside it then holds on its own.
    SameWithout(fn(&str) -> String, fn(&str)),
    /// The Python's record with these lines rewritten as the decision has them.
    Rewritten(fn(&str) -> String),
    /// Refused, before anything: this exit status, this in what is said on standard
    /// error; nothing written, changed, handed back or started (questions apart).
    Refused(i32, &'static str),
    /// Refused as the Python refused (the same words, the same status), and, unlike
    /// the Python, with nothing written.
    RefusedInThePythonsWords,
    /// Held by a check of its own.
    Check(fn(&str)),
}

/// The section of a transcript under `--- <title>`.
fn section<'a>(transcript: &'a str, title: &str) -> &'a str {
    let mark = format!("--- {title}");
    let Some(at) = transcript
        .match_indices(&mark)
        .map(|(at, _)| at)
        .find(|at| *at == 0 || transcript.as_bytes()[at - 1] == b'\n')
    else {
        return "";
    };
    let body = &transcript[at..];
    let body = &body[body.find('\n').map_or(body.len(), |nl| nl + 1)..];
    &body[..body.find("\n--- ").map_or(body.len(), |end| end + 1)]
}

/// Nothing was written, changed, removed or handed back, and nothing was started but
/// questions: what is live, what zoxide knows, and a picker.
fn nothing_was_done(name: &str, ours: &str) {
    for mark in [
        "--- written:",
        "--- changed:",
        "--- removed:",
        "--- handed back",
    ] {
        assert!(!ours.contains(mark), "{name}: {mark}\n{ours}");
    }
    let mut program = "";
    for line in ours.lines() {
        if let Some(started) = line.strip_prefix("--- started: ") {
            program = started;
            continue;
        }
        if line.starts_with("--- ") {
            program = "";
            continue;
        }
        let asked = line.split('\t').next().unwrap_or_default();
        let a_question = match program {
            "" => true,
            "hc" => asked == "ls",
            "zellij" => asked == "list-sessions",
            "zoxide" => asked == "query",
            picker => picker.starts_with("fzf"),
        };
        assert!(
            a_question,
            "{name}: {program} was started with {line:?}\n{ours}"
        );
    }
}

fn without_the_pickers_own_command_line(transcript: &str) -> String {
    transcript
        .lines()
        .filter(|line| !line.starts_with("--ansi\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn the_picker_is_asked_by_row_number(ours: &str) {
    let asked = section(ours, "started: fzf");
    assert!(
        asked.contains("\t--preview\t") && asked.contains("_preview") && asked.contains(" {1}"),
        "{asked}"
    );
    for one_row in ["--no-print-query", "--no-multi", "--no-print0"] {
        assert!(asked.contains(one_row), "{asked}");
    }
    assert!(!asked.contains("open --preview"), "{asked}");
}

/// A record of the Python's, with `hc run` asked for its answer as JSON: what the Rust
/// starts when it will type into what is made (it needs the address; `hc run` prints
/// text when piped unless asked).
fn asks_for_json(theirs: &str) -> String {
    theirs.replace(
        "run\t--bg\t--keep\t--no-parent\t--name\t",
        "run\t--bg\t--keep\t--no-parent\t--json\t--name\t",
    )
}

/// A record of the Python's, with the attach made by `address` where the Python's was by
/// name: what the Rust starts (decided 2026-12-11: a terminal is attached to by the
/// address that was validated, never by a name something else can hold a moment later).
fn attaches_at(theirs: &str, address: &str) -> String {
    let lead = "attach\t--history\t1000\t";
    let mut out = String::new();
    let mut rest = theirs;
    while let Some(at) = rest.find(lead) {
        let after = &rest[at + lead.len()..];
        let end = after.find(['\t', '\n']).unwrap_or(after.len());
        out.push_str(&rest[..at + lead.len()]);
        out.push_str(address);
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// A creation as the Rust makes it: `hc run` asked for JSON, and the attach by the
/// address in its answer (the stand-in's says `t9`).
fn creates_by_address(theirs: &str) -> String {
    attaches_at(&asks_for_json(theirs), "t9")
}

fn without_stderr(transcript: &str) -> String {
    let err = section(transcript, "stderr");
    transcript.replacen(&format!("--- stderr\n{err}"), "", 1)
}

fn expectation(name: &str) -> Expect {
    use Expect::*;
    let not_known = "is not known. Nothing was created or attached to";
    let not_ours = "nothing records that it is this project's";
    let registry = "is left as it is and nothing was opened";
    match name {
        // --- typed lines: into the terminal `hc run` made, by its address (the stand-in's
        // answer says t9), never by the name, and `hc run` is asked for its answer as
        // JSON (it prints text when piped otherwise); everything else as recorded.
        "hc-create-editor-and-task"
        | "hc-create-from-preferences"
        | "hc-create-editor-with-a-quote" => Rewritten(|theirs| {
            creates_by_address(theirs).replace("send\talpha-<digits>\t", "send\tt9\t")
        }),
        // A creation with nothing to type: as recorded, but that `hc run` is asked for
        // JSON and the attach is to the address in its answer, not to the name.
        "hc-create"
        | "hc-create-name-folded"
        | "hc-no-exec"
        | "mux-both-is-hc"
        | "mux-named-wrongly" => Rewritten(creates_by_address),
        // An attach: as recorded, but to the address the listing gave for the name.
        "hc-attach" | "hc-attach-fails" => Rewritten(|theirs| attaches_at(theirs, "t3")),
        // A creation that failed: as recorded, but for the JSON asked of `hc run`.
        "hc-run-fails" | "hc-run-fails-saying-nothing" => Rewritten(asks_for_json),
        "hc-send-fails" => Check(|ours| {
            assert!(
                ours.starts_with("# ws") && ours.contains("\nexit: 1\n"),
                "{ours}"
            );
            let hc = section(ours, "started: hc");
            assert!(
                hc.contains("\nsend\tt9\tmise run dev\t") && !hc.contains("attach\t"),
                "{hc}"
            );
            let err = section(ours, "stderr");
            assert!(
                err.contains("could not be typed into t9")
                    && err.contains("was created; 0 of 1 lines were typed; it was not attached to"),
                "{err}"
            );
        }),
        "hc-create-task-with-spaces-and-a-dash" => Refused(1, "does not begin with `-`"),
        "hc-create-editor-a-list" => {
            Refused(1, "`editor` in projects.toml is a list where text is meant")
        }
        "hc-inside-another-terminal" | "hc-inside-and-none-yet" => Refused(
            1,
            "ws: this is herdr-core terminal t1: detach (ctrl+\\), then run ws open again (or ws open --cd to change directory here)",
        ),
        "hc-ls-fails" | "hc-ls-not-json" | "hc-ls-does-not-answer" | "zellij-list-fails" => {
            Refused(1, not_known)
        }
        "hc-name-recorded-for-another-directory" | "hc-name-recorded-for-a-missing-directory" => {
            Refused(1, "is already recorded for another directory")
        }
        "hc-live-terminal-without-a-record" | "zellij-live-session-without-a-record" => {
            Refused(1, not_ours)
        }
        // --- refused as the Python refused, and (H7) with nothing recorded.
        "zellij-startup-no-layout-file"
        | "zellij-startup-no-such-pane"
        | "zellij-layout-name-only-in-a-comment"
        | "zellij-layout-name-only-in-a-swap-layout"
        | "zellij-layout-no-layout-block"
        | "zellij-layout-pane-closed-on-its-line"
        | "zellij-layout-attribute-with-a-slash"
        | "zellij-layout-path-not-a-file" => RefusedInThePythonsWords,
        "zellij-startup-quote-never-closed" => Refused(
            1,
            "`startup.editor` in projects.toml is not a command line: No closing quotation",
        ),
        "zellij-startup-not-text" => Refused(
            1,
            "`suspended` in projects.toml is text where true or false is meant",
        ),
        "zellij-startup-not-a-table" => Refused(
            1,
            "`startup` in projects.toml is text where a table of panes is meant",
        ),
        "zellij-pane-name-with-a-quote" => {
            Refused(1, "holds a character a layout cannot carry safely")
        }
        "zellij-command-with-a-line-break" => Refused(
            1,
            "`startup.editor` in projects.toml holds a control character",
        ),
        "zellij-layout-pane-has-a-command" => {
            Refused(1, "the pane 'editor' already has `command` in the layout")
        }
        "zellij-layout-two-panes-of-the-name" => {
            Refused(1, "the layout has 2 panes named 'editor'")
        }
        "zellij-layout-pane-in-a-block-comment" => Check(|ours| {
            assert!(ours.contains("\nexit: 0\n"), "{ours}");
            // The pane in the comment is left as it was; the real one has the command.
            assert!(
                ours.contains("        /*\n        pane name=\"editor\" size=\"10%\"\n        */\n        pane name=\"editor\" command=\"hx\"\n"),
                "{ours}"
            );
        }),
        "zellij-create-background-fails" => SameWithout(without_stderr, |ours| {
            assert!(
                section(ours, "stderr").starts_with("ws: zellij did not create beta-tools-<digits> in the background (exit 4); it was not switched to"),
                "{ours}"
            );
        }),
        // --- the directory.
        "cd-name-with-a-line-break" => {
            Refused(1, "the directory's own name holds a control character")
        }
        "cd-name-not-utf8" => Refused(1, "is not a Unicode path: it cannot be recorded faithfully"),
        "cd-broken-preferences" => SameWithout(without_stderr, |ours| {
            // Said once (the Python says it at each of its two readings), in this
            // program's parser's words (approved at stage 2.1).
            let err = section(ours, "stderr");
            assert_eq!(err.lines().count(), 1, "{err}");
            assert!(
                err.starts_with("ws: <ROOT>") && err.trim_end().ends_with("(ignored)"),
                "{err}"
            );
        }),
        "preview-with-no-project" => {
            Refused(2, "ws open: error: argument --preview: expected a project")
        }
        // --- the picker: rows, order, preview and what is opened as recorded; its own
        // command line by row number.
        "pick-one" | "pick-among-candidates" | "pick-cancelled" | "pick-nothing-matches" => {
            SameWithout(
                without_the_pickers_own_command_line,
                the_picker_is_asked_by_row_number,
            )
        }
        // ... and what is picked is created by address, as every creation is.
        "hc-pick-with-states" => SameWithout(
            |transcript| {
                without_the_pickers_own_command_line(transcript)
                    .lines()
                    .filter(|line| {
                        !line.starts_with("run\t--bg\t") && !line.starts_with("attach\t--history\t")
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            },
            |ours| {
                the_picker_is_asked_by_row_number(ours);
                let hc = section(ours, "started: hc");
                assert!(
                    hc.contains("\nrun\t--bg\t--keep\t--no-parent\t--json\t--name\t")
                        && hc.contains("\nattach\t--history\t1000\tt9\t"),
                    "{hc}"
                );
            },
        ),
        "pick-a-path-never-offered" => Refused(1, "is not one of the rows it was given"),
        // --- the registry: preserved, and the open refused.
        "registry-of-another-version"
        | "registry-cut-short"
        | "registry-empty-file"
        | "registry-workspaces-a-list"
        | "registry-workspaces-text"
        | "registry-not-an-object"
        | "registry-not-utf8"
        | "registry-is-a-directory" => Refused(1, registry),
        _ => Same,
    }
}

/// Stage 2.4b: the Rust `open`, held to every record. Where the Python's behaviour is
/// the reference the transcript is the Python's, line for line: what is said, on which
/// stream, the exit status, the hand-back, every program's command line with the editor
/// it was given and the directory it was started in, and every file written, byte for
/// byte. Where the owner decided otherwise the decided behaviour is asserted on its own
/// (never "whatever the Rust does"): `expectation` says which, case by case.
#[test]
fn the_rust_opens_as_the_records_say_or_as_was_decided() {
    let mut problems = Vec::new();
    for case in CASES.iter().filter(|case| here(case)) {
        let ours = looks_once(&observe_rust(case));
        let theirs = looks_once(
            &std::fs::read_to_string(record_of(case))
                .unwrap()
                .replace("\r\n", "\n"),
        );
        let differ = |ours: &str, theirs: &str| {
            format!(
                "{}: the Rust does not do what the record says.\n--- the record\n{theirs}\n--- the Rust\n{ours}",
                case.name
            )
        };
        match expectation(case.name) {
            Expect::Same => {
                if ours != theirs {
                    problems.push(differ(&ours, &theirs));
                }
            }
            Expect::SameWithout(without, check) => {
                if without(&ours) != without(&theirs) {
                    problems.push(differ(&without(&ours), &without(&theirs)));
                }
                check(&ours);
            }
            Expect::Rewritten(rewrite) => {
                let decided = rewrite(&theirs);
                assert_ne!(
                    decided, theirs,
                    "{}: the rewrite changes nothing",
                    case.name
                );
                if ours != decided {
                    problems.push(differ(&ours, &decided));
                }
            }
            Expect::Refused(code, word) => {
                assert!(
                    ours.contains(&format!("\nexit: {code}\n")),
                    "{}:\n{ours}",
                    case.name
                );
                assert!(
                    section(&ours, "stderr").contains(word),
                    "{}:\n{ours}",
                    case.name
                );
                assert_eq!(
                    section(&ours, "stdout"),
                    "",
                    "{}: it said something on stdout",
                    case.name
                );
                nothing_was_done(case.name, &ours);
            }
            Expect::RefusedInThePythonsWords => {
                assert!(
                    ours.contains("\nexit: 1\n") && theirs.contains("\nexit: 1\n"),
                    "{}",
                    case.name
                );
                assert_eq!(
                    section(&ours, "stderr"),
                    section(&theirs, "stderr"),
                    "{}",
                    case.name
                );
                assert!(!section(&ours, "stderr").is_empty(), "{}", case.name);
                nothing_was_done(case.name, &ours);
                // (And the Python had written the registry by then: the record says so.)
                assert!(theirs.contains("state/workspaces.json"), "{}", case.name);
            }
            Expect::Check(check) => check(&ours),
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n\n"));
}

/// The table above cannot drift from the records: every record that says it is not a
/// requirement as it stands has an expectation of its own (it is never held to plain
/// equality with what was decided against), and the only records held to anything but
/// equality without saying so are the ones named here, each a difference stated in the
/// evidence.
#[test]
fn every_record_that_is_not_a_requirement_has_its_own_expectation() {
    for case in CASES {
        let same = matches!(expectation(case.name), Expect::Same);
        match case.name {
            // A failed background create is said (the Python is silent); a file that
            // does not parse is said once, in this parser's words; `hc run` is asked for
            // JSON when its answer's address will be needed.
            "zellij-create-background-fails"
            | "cd-broken-preferences"
            // herdr-core by address (decided 2026-12-11): `hc run --json` always, and
            // the attach to the terminal's address, where the Python's was to its name.
            | "hc-run-fails"
            | "hc-run-fails-saying-nothing"
            | "hc-create"
            | "hc-create-name-folded"
            | "hc-no-exec"
            | "mux-both-is-hc"
            | "mux-named-wrongly"
            | "hc-attach"
            | "hc-attach-fails" => {
                assert!(case.historical.is_empty() && !same, "{}", case.name)
            }
            _ => assert_eq!(
                same,
                case.historical.is_empty(),
                "{}: marked {:?}, held to {}",
                case.name,
                case.historical,
                if same { "equality" } else { "something else" }
            ),
        }
    }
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
    let mut kept = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let file = entry.unwrap().file_name().to_string_lossy().into_owned();
        let name = file
            .strip_suffix(".windows.snap")
            .or_else(|| file.strip_suffix(".snap"))
            .unwrap_or_else(|| panic!("{file}: not a record"));
        assert!(
            CASES.iter().any(|case| case.name == name),
            "{file}: a record of no case"
        );
        kept.insert(file);
    }
    // And every case has the record of each OS it is run on, whichever OS this is.
    let mut wanted = std::collections::BTreeSet::new();
    for case in CASES {
        if case.on != On::Windows {
            wanted.insert(format!("{}.snap", case.name));
        }
        if case.on != On::Unix {
            wanted.insert(format!("{}.windows.snap", case.name));
        }
    }
    assert_eq!(kept, wanted);
}

// The registry's bytes, as the Python's own writer left them (`registry_reference.json`),
// were until stage 2.6c also written again by that writer at each run and compared with the
// record (`the_registry_record_is_what_the_python_writes`, through
// `support/registry_reference.py`). The writer (`workspace.remember`) went with the Python's
// `ws resume`, and with it that test and its script: the record is frozen, held to a digest
// (`the_records_are_the_ones_the_python_wrote`), and the binary's writer is held to every
// case of it (`registry.rs`).

/// The record's own shape, with no Python: every case has the bytes before and after
/// (the Python raised in none), the writer's output is ASCII with a final line break and LF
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
    assert_eq!(cases.len(), 24);
    let bytes = |hex: &str| -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    };
    let mut kinds = BTreeMap::new();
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
        // The entry written: exactly these two fields.
        let session = case["session"].as_str().unwrap();
        assert!(
            text.contains(&format!("  \"{session}\": {{\n   \"path\": \""))
                && text.contains("\",\n   \"opened\": \"2026-12-11T09:08:07+00:00\"\n  }"),
            "{name}"
        );
        // What the case is for is said, and a case that is not a transaction says why.
        let kind = case["kind"].as_str().unwrap();
        assert!(
            ["transaction", "serializer reference", "refused"].contains(&kind),
            "{name}: {kind}"
        );
        assert_eq!(
            kind == "transaction",
            case.get("why").is_none(),
            "{name}: a case that is not a transaction says which decision"
        );
        *kinds.entry(kind.to_string()).or_insert(0) += 1;
        // A transaction's file after is JSON a strict reader takes, and is the registry's
        // shape: nothing the Rust is to write is outside what it can read back.
        let strict: Result<serde_json::Value, _> = serde_json::from_str(&text);
        if kind == "transaction" {
            let doc = strict.unwrap_or_else(|why| panic!("{name}: {why}"));
            assert!(
                doc["workspaces"]
                    .as_object()
                    .unwrap()
                    .values()
                    .all(serde_json::Value::is_object),
                "{name}: an entry that is not a table"
            );
            let before = case["before"].as_str().map(bytes);
            if let Some(before) = before {
                let was: serde_json::Value = serde_json::from_slice(&before)
                    .unwrap_or_else(|why| panic!("{name}: before: {why}"));
                assert_eq!(was["version"], 1, "{name}");
                // The entry replaced, if there was one, was this directory's own.
                if let Some(old) = was["workspaces"].get(session) {
                    assert_eq!(
                        old["path"], doc["workspaces"][session]["path"],
                        "{name}: a transaction that takes over another directory's entry"
                    );
                }
            }
        }
    }
    // Which case is of which kind, by name: a swap of two would keep the counts.
    let not_transactions: BTreeMap<&str, &str> = cases
        .iter()
        .filter(|case| case["kind"] != "transaction")
        .map(|case| {
            (
                case["case"].as_str().unwrap(),
                case["kind"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        not_transactions,
        BTreeMap::from([
            ("control characters and DEL", "serializer reference"),
            (
                "a path that is not UTF-8 (as the Python holds one)",
                "refused"
            ),
            (
                "the same workspace again: its place is kept, its other fields go",
                "refused"
            ),
            (
                "other entries: numbers as the Python respells them, empty values, an entry that is not a table",
                "refused"
            ),
            (
                "a name written twice in the file: the later one counts",
                "refused"
            ),
            ("another version, and keys this does not know", "refused"),
            ("cut short", "refused"),
            ("an empty file", "refused"),
            ("workspaces is a list of pairs", "refused"),
            ("workspaces is text", "refused"),
            ("no workspaces key", "refused"),
            ("NaN and Infinity in another entry", "refused"),
            ("a byte order mark", "refused"),
        ])
    );
    assert_eq!(
        kinds,
        BTreeMap::from([
            ("refused".to_string(), 12),
            ("serializer reference".to_string(), 1),
            ("transaction".to_string(), 11),
        ]),
        "what each registry case is for"
    );
    // A path is recorded as code points, never as UTF-16 units: one outside the BMP is
    // one number above 0xFFFF.
    assert!(cases.iter().any(|case| {
        case["path_code_points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|point| point.as_u64().unwrap() > 0xFFFF)
    }));
}

/// The fixtures make some of their inputs with the Rust's own identity functions (a
/// registry's keys, what herdr-core and zellij list) and hide a run's hashes by them. So
/// that a later change to those functions cannot move the "expected" names along with
/// the implementation, the names are held here to things that are not the Rust's identity
/// functions: constants worked out from the Python's rule by the Python (SHA-256 of the
/// resolved path's text, six digits; the label cleaned; herdr-core's folding), and, for
/// every project the fixtures name, the same rule applied here: the label as the Python's
/// rule cleaned and folded it, written out, and the digits of the SHA-256 of the directory's
/// resolved path, worked out by this test. (Until stage 2.6c the second was the Python's own
/// answer, asked at each run; its `workspace` module went with its `ws resume`. The cleaned
/// labels written here are what it answered, and the binary was held equal to it then.)
#[test]
fn the_fixtures_names_are_the_pythons_and_not_only_the_rusts() {
    use sha2::{Digest, Sha256};
    // A path that is nowhere resolves to itself: its name is a constant.
    let (fixed, name, folded) = if cfg!(windows) {
        (
            r"C:\ws-reference\fixed\Project.Dev",
            "Project.Dev-3a83f0",
            "project-dev-3a83f0",
        )
    } else {
        (
            "/ws-reference/fixed/Project.Dev",
            "Project.Dev-ee513f",
            "project-dev-ee513f",
        )
    };
    let ours =
        ws::workspace::identity::session_name(Path::new(fixed), OsStr::new("Project.Dev")).unwrap();
    assert_eq!(
        ours, name,
        "the Rust no longer names a path as the Python's rule does"
    );
    assert_eq!(ws::workspace::identity::hc_name(&ours), folded);

    let world = World::build("reference-names", "both", &|world: &World| {
        odd_names(world);
        world.project("home/projects/Project.Dev");
        world.project("home/projects/group/alpha");
        world.project("elsewhere/other");
        world.project("elsewhere/far away");
    });
    // (Under the world, its label, the label as the Python's rule cleaned it, and as
    // herdr-core's folding then made it.)
    let mut projects = vec![
        ("home/projects/alpha", "alpha", "alpha", "alpha"),
        (
            "home/projects/beta tools",
            "beta tools",
            "beta-tools",
            "beta-tools",
        ),
        ("home/projects/group/gamma", "gamma", "gamma", "gamma"),
        ("home/projects/group/alpha", "alpha", "alpha", "alpha"),
        (
            "home/projects/Project.Dev",
            "Project.Dev",
            "Project.Dev",
            "project-dev",
        ),
        (
            "home/projects/caf\u{e9} \u{1f600}",
            "caf\u{e9} \u{1f600}",
            "caf",
            "caf",
        ),
        ("elsewhere/other", "other", "other", "other"),
        ("elsewhere/far away", "far away", "far-away", "far-away"),
    ];
    projects.push(if cfg!(windows) {
        (
            "home/projects/it's here & there",
            "it's here & there",
            "it-s-here-there",
            "it-s-here-there",
        )
    } else {
        (
            "home/projects/it's \"here\"",
            "it's \"here\"",
            "it-s-here",
            "it-s-here",
        )
    });
    let known = digits_of(&world);
    for (path, label, cleaned, folded) in &projects {
        // The directory's resolved path, as Python's `os.path.realpath` gives it: the
        // system's own resolution (on Windows without the `\\?\` it puts in front, as the
        // world's own root is spelled), and its text's UTF-8 bytes hashed.
        let real = std::fs::canonicalize(world.root.join(path)).unwrap();
        let real = real.to_str().unwrap();
        let real = real.strip_prefix(r"\\?\").unwrap_or(real);
        let digits: String = Sha256::digest(real.as_bytes())[..3]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            session(&world, path, label),
            format!("{cleaned}-{digits}"),
            "{path}"
        );
        assert_eq!(
            hc_name(&world, path, label),
            format!("{folded}-{digits}"),
            "{path}"
        );
        // And what is hidden in a record as "a directory of the world's hash" is that hash
        // of that directory.
        assert!(known.contains(&digits), "{path}: {digits} is not hidden");
    }
}

/// What the settling hides: a hash only when it is of a directory of the world, a time
/// only when it has the writer's shape and is of now, a traceback's inner lines. (What
/// it does NOT hold: that a record is complete. The transcript shows the exit status,
/// both streams, the hand-back file, each stand-in's calls in its own order, and every
/// file written, changed, emptied or removed; it does not show the order of calls
/// between two programs.)
#[test]
fn only_a_runs_own_digits_and_times_are_hidden() {
    let known: std::collections::BTreeSet<String> =
        ["0a1b2c", "ffffff"].iter().map(|d| d.to_string()).collect();
    assert_eq!(
        settle_digits(
            "alpha-0a1b2c x-0a1b2cd y-0a1b2 z-0A1B2C beta-tools-ffffff gone-000000 wrong-123abc\n",
            &known
        ),
        "alpha-<digits> x-0a1b2cd y-0a1b2 z-0A1B2C beta-tools-<digits> gone-000000 wrong-123abc\n"
    );
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert_eq!(seconds_of("1970-01-01T00:00:00+00:00"), Some(0));
    assert_eq!(seconds_of("2026-12-11T09:08:07+00:00"), Some(1_796_980_087));
    let stamp = |seconds: i64| {
        // The inverse, for the test only.
        let days = seconds.div_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        let s = seconds.rem_euclid(86_400);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
            s / 3600,
            s % 3600 / 60,
            s % 60
        )
    };
    let (fresh, stale) = (stamp(now - 5), stamp(now - 3 * 86_400));
    assert_eq!(seconds_of(&fresh), Some(now - 5));
    let before = "\"opened\": \"2026-12-01T10:00:00+00:00\"";
    assert_eq!(
        settle_times(
            &format!(
                "\"opened\": \"2026-12-01T10:00:00+00:00\" \"opened\": \"{fresh}\" \"opened\": \"{stale}\" \"opened\": \"2026-12-11 09:08:07\" \"opened\": \"x\""
            ),
            before
        ),
        format!(
            "\"opened\": \"2026-12-01T10:00:00+00:00\" \"opened\": \"<now, UTC to the second>\" \"opened\": \"{stale}\" \"opened\": \"2026-12-11 09:08:07\" \"opened\": \"x\""
        )
    );
    assert_eq!(
        settle_traceback(
            "ws: x\nTraceback (most recent call last):\n  File \"a\", line 3\nValueError: No closing quotation\n"
        ),
        "ws: x\nTraceback (most recent call last):\n  (the interpreter's own lines)\nValueError: No closing quotation\n"
    );
    if cfg!(unix) {
        if let Some(mask) = umask() {
            assert_eq!(
                mode_words(0o666 & !mask, false),
                " (mode: 666 less the umask)"
            );
            assert_eq!(
                mode_words(0o777 & !mask, true),
                " (mode: 777 less the umask)"
            );
        }
        assert_eq!(mode_words(0o600, false), " (mode 600)");
    }
}
