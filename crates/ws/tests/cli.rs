//! The binary as a whole: what it answers itself, and how it hands the rest to the Python.

#[path = "support/worlds.rs"]
mod worlds;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use worlds::{FAKE, WS, World};

/// A scratch directory with a stand-in `python` and a `ws.py` for it to be handed.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ws-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::write(dir.join("ws.py"), "").unwrap();
        Scratch { dir }
    }

    /// The stand-in, under `name`; returns its path. A link on Unix, never a copy: an
    /// executable one test thread has just written can be "text file busy" when it is started
    /// while another thread is starting a process.
    fn fake(&self, name: &str) -> PathBuf {
        #[cfg(unix)]
        {
            let path = self.dir.join(name);
            std::os::unix::fs::symlink(FAKE, &path).unwrap();
            path
        }
        #[cfg(not(unix))]
        {
            let path = self.dir.join(format!("{name}.exe"));
            std::fs::copy(FAKE, &path).unwrap();
            path
        }
    }

    fn ws(&self) -> Command {
        let mut command = Command::new(WS);
        command
            .env_remove("WS_DISPATCH_DEPTH")
            .env_remove("WS_SELF")
            .env_remove("WS_REPO")
            .env("HOME", self.dir.join("home"))
            .env("USERPROFILE", self.dir.join("home"))
            .env("WSFAKE_DIR", &self.dir)
            .env("WS_FORWARD_SCRIPT", self.dir.join("ws.py"));
        command
    }

    fn calls(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(format!("{name}.calls")))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn run(command: &mut Command) -> Output {
    command.output().unwrap()
}

#[test]
fn binary_is_named_ws() {
    assert_eq!(Path::new(WS).file_stem().unwrap(), "ws");
}

#[test]
fn version_line_shape() {
    let out = run(Command::new(WS).arg("--version"));
    assert!(out.status.success());
    let line = text(&out.stdout);
    // A local build never claims to be a release.
    assert!(
        line.starts_with(concat!("ws ", env!("CARGO_PKG_VERSION"), "-dev (")),
        "{line}"
    );
    assert!(line.trim_end().ends_with(')'));
}

#[test]
fn check_repo_needs_one_directory() {
    assert_eq!(
        run(Command::new(WS).arg("check-repo")).status.code(),
        Some(2)
    );
    assert_eq!(
        run(Command::new(WS).args(["check-repo", "a", "b"]))
            .status
            .code(),
        Some(2)
    );
}

/// A world closed off from the machine (`support/worlds.rs`) for a test of handing a
/// command to the Python: nothing is handed over since 0.1.19 (`cli::FORWARDED` is empty),
/// and the forwarding kept until stage 2.7 is reached through the debug build's
/// `WS_DEBUG_FORWARD`, which hands `resume` over as 0.1.18 did. `resume` is a workspace
/// command, started by a test only from such a world (`World::refuse_unless_isolated`). Its
/// Python is the trap stand-in (`python-trap`).
fn forwarding_world(name: &str) -> World {
    World::build(name, "rust", &|world| {
        world.write("only-world-path", "");
        world.write("env", "WS_DEBUG_FORWARD=resume\n");
    })
}

/// The trap's calls in a world.
fn trap_calls(world: &World) -> Vec<String> {
    std::fs::read_to_string(world.root.join("fake").join("python-trap.calls"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// `command`, checked again for isolation after a test changed it, then run.
fn run_in(world: &World, command: &mut Command) -> Output {
    world.refuse_unless_isolated(command);
    command.output().unwrap()
}

#[test]
fn forwarding_passes_arguments_and_exit_code() {
    let world = forwarding_world("forward");
    let mut command = world.command("zsh", &["resume", "my project", "--tab"]);
    world.write("fake/python-trap.exit", "7\n");
    world.write("fake/python-trap.stdout", "from python\n");
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(7));
    assert_eq!(text(&out.stdout), "from python\n");
    let calls = trap_calls(&world);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(
        calls[0].starts_with(&format!(
            "{}\tresume\tmy project\t--tab\t",
            world.ws_py().display()
        )),
        "{calls:?}"
    );
}

/// From 0.1.19 `resume` is this program's own: the Python is never started for it, its
/// help included, whatever words follow (without the debug build's `WS_DEBUG_FORWARD`).
#[test]
fn resume_never_starts_the_python() {
    let world = World::build("native-resume", "rust", &|world| {
        world.write("only-world-path", "")
    });
    for args in [
        &["resume", "--help"][..],
        &["resume", "--json"],
        &["resume", "--list"],
        &["resume", "--bogus"],
    ] {
        let mut command = world.command("zsh", args);
        let out = run_in(&world, &mut command);
        assert_ne!(
            out.status.code(),
            Some(97),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
    assert_eq!(trap_calls(&world), Vec::<String>::new());
}

/// From 0.1.14 the palette (no words, or words that begin with no command), the usage
/// text, `health` and fzf's preview callback are this program's own: the Python is never
/// started for any of them.
#[test]
fn search_words_usage_health_and_previews_never_start_the_python() {
    let s = Scratch::new("words");
    let python = s.fake("python");
    std::fs::write(s.dir.join("python.exit"), "97\n").unwrap();
    for args in [
        &["--help"][..],
        &["-h"],
        &["-h", "more"],
        &["health", "--help"],
        &["_preview", "no such directory", "0"],
    ] {
        let out = run(s.ws().env("WS_PYTHON", &python).args(args));
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
    }
    // The palette needs a catalogue, and this scratch has none: it says so itself.
    for args in [&["rebuild", "python"][..], &[], &[""], &["--version", "x"]] {
        let out = run(s.ws().env("WS_PYTHON", &python).args(args));
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            text(&out.stderr).contains("actions.toml"),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
    assert_eq!(s.calls("python"), Vec::<String>::new());
    let usage = run(s.ws().env("WS_PYTHON", &python).arg("--help"));
    assert!(text(&usage.stdout).starts_with("usage: ws [words...]"));
    assert!(text(&usage.stdout).ends_with("Legacy wse/wsd/wss/wsr/wsu/wsa/wsh still work.\n"));
}

#[test]
fn forwarding_sets_ws_self_and_counts_the_hand_off() {
    let world = forwarding_world("self");
    let mut command = world.command("zsh", &["resume"]);
    command.env("WSFAKE_RECORD_ENV", "WS_SELF,WS_DISPATCH_DEPTH");
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(97), "{}", text(&out.stderr));
    let call = trap_calls(&world).pop().unwrap();
    let me = std::fs::canonicalize(WS).unwrap();
    let recorded = call
        .split('\t')
        .find_map(|f| f.strip_prefix("WS_SELF="))
        .unwrap();
    assert_eq!(std::fs::canonicalize(recorded).unwrap(), me);
    assert!(call.ends_with("\tWS_DISPATCH_DEPTH=1"), "{call}");
}

#[test]
fn a_dispatch_chain_deeper_than_eight_is_refused() {
    let world = forwarding_world("depth");
    let mut command = world.command("zsh", &["resume"]);
    command.env("WS_DISPATCH_DEPTH", "8");
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(70));
    assert!(text(&out.stderr).contains("refusing to hand a command over again"));
    assert!(trap_calls(&world).is_empty());
}

#[test]
fn forwarding_without_python_says_so_and_exits_127() {
    let world = forwarding_world("nopython");
    // No WS_PYTHON, and nothing on the world's PATH: no mise to ask, no python3.
    for name in ["mise", "mise.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(name));
    }
    let mut command = world.command("zsh", &["resume"]);
    command.env_remove("WS_PYTHON");
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(127));
    assert!(
        text(&out.stderr).contains("run mise -C ~ run update"),
        "{}",
        text(&out.stderr)
    );
    assert!(trap_calls(&world).is_empty());
}

#[test]
fn forwarding_without_the_script_says_so_and_exits_127() {
    let world = forwarding_world("noscript");
    std::fs::remove_file(world.ws_py()).unwrap();
    let mut command = world.command("zsh", &["resume"]);
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(127));
    assert!(trap_calls(&world).is_empty());
}

#[test]
fn python_is_found_through_mise_for_the_home_directory() {
    let world = forwarding_world("mise");
    let mut command = world.command("zsh", &["resume"]);
    command.env_remove("WS_PYTHON");
    // The world's mise answers `which` with the trap.
    let name = if cfg!(windows) { "python" } else { "python3" };
    let trap = world.root.join("bin").join(if cfg!(windows) {
        "python-trap.exe"
    } else {
        "python-trap"
    });
    world.write("fake/python-path", &format!("{}\n", trap.display()));
    world.write(
        "fake/mise.rules",
        &format!("which {name}\tpython-path\t0\n"),
    );
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(97), "{}", text(&out.stderr));
    let calls = std::fs::read_to_string(world.root.join("fake").join("mise.calls")).unwrap();
    let home = world.home();
    assert_eq!(
        calls
            .lines()
            .map(|line| line.split("\tNO_COLOR=").next().unwrap())
            .collect::<Vec<_>>(),
        [format!("-C\t{}\twhich\t{name}", home.display())]
    );
    assert_eq!(trap_calls(&world).len(), 1);
}

/// Quoted names inside `NAME = ( … )` in the Python source, with `*OTHER` expanded.
fn python_tuple(source: &str, name: &str) -> Vec<String> {
    let start = source
        .find(&format!("\n{name} = ("))
        .unwrap_or_else(|| panic!("no {name} tuple in cli.py"));
    let body = &source[start..];
    let body = &body[body.find('(').unwrap() + 1..body.find(')').unwrap()];
    let mut names = Vec::new();
    for part in body.split(',') {
        let part = part.trim();
        if let Some(other) = part.strip_prefix('*') {
            names.extend(python_tuple(source, other));
        } else if part.len() >= 2 && part.starts_with('"') && part.ends_with('"') {
            names.push(part[1..part.len() - 1].to_string());
        }
    }
    names
}

/// Every native command is one the Python CLI has, and this program's own commands are none
/// of them. (Which commands go back to this binary is not a second list to keep in step: the
/// binary tells the Python at run time, see `forwarding_names_the_native_commands`.)
#[test]
fn native_commands_are_python_subcommands() {
    let cli_py = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/wslib/cli.py");
    let source = std::fs::read_to_string(cli_py).unwrap();
    let subcommands: BTreeSet<String> = python_tuple(&source, "SUBCOMMANDS").into_iter().collect();
    assert!(
        subcommands.len() >= 19,
        "could not read SUBCOMMANDS: {subcommands:?}"
    );
    for native in ws::cli::NATIVE {
        assert!(
            subcommands.contains(*native),
            "{native} is not a Python subcommand"
        );
    }
    for own in ws::cli::OWN {
        assert!(
            !subcommands.contains(*own),
            "{own} is also a Python subcommand"
        );
    }
}

/// After phase 2's stage 2.6b nothing is the Python's alone: everything it had is native,
/// the palette, `_preview` and the usage text included (`ROUTES`: they are not subcommands
/// there).
#[test]
fn the_forward_list_is_exactly_this() {
    let cli_py = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws/wslib/cli.py");
    let source = std::fs::read_to_string(cli_py).unwrap();
    let native: BTreeSet<&str> = ws::cli::NATIVE.iter().copied().collect();
    let forwarded: BTreeSet<String> = python_tuple(&source, "SUBCOMMANDS")
        .into_iter()
        .filter(|name| !native.contains(name.as_str()))
        .collect();
    let want: [&str; 0] = [];
    assert_eq!(
        forwarded.iter().map(String::as_str).collect::<Vec<_>>(),
        want
    );
    // And it is the list the binary itself holds a tree to (`check-repo`).
    let mut held: Vec<&str> = ws::cli::FORWARDED.to_vec();
    held.sort();
    assert_eq!(held, want);
    assert_eq!(
        ws::cli::NATIVE,
        [
            "edit",
            "diff",
            "status",
            "record",
            "update",
            "baseline",
            "apply",
            "reconcile",
            "complete",
            "help",
            "actions",
            "health",
            "open",
            "runs",
            "bench",
            "backup",
            "debug",
            "services",
            "resume"
        ]
    );
    assert_eq!(ws::cli::ROUTES, ["palette", "_preview", "usage"]);
}

/// The Python hands back only what this binary says it runs itself; and the command handed
/// over (here `resume`, which this binary runs itself and the debug build hands over as
/// 0.1.18 did) is not among them, or a real Python would hand it straight back.
#[test]
fn forwarding_names_the_native_commands() {
    let world = forwarding_world("native-env");
    let mut command = world.command("zsh", &["resume"]);
    command.env("WSFAKE_RECORD_ENV", "WS_NATIVE");
    let out = run_in(&world, &mut command);
    assert_eq!(out.status.code(), Some(97), "{}", text(&out.stderr));
    let call = trap_calls(&world).pop().unwrap();
    let listed: Vec<&str> = ws::cli::NATIVE
        .iter()
        .copied()
        .filter(|name| *name != "resume")
        .collect();
    assert!(
        call.ends_with(&format!(
            "\tWS_NATIVE={},palette,_preview,usage",
            listed.join(",")
        )),
        "{call}"
    );
}

/// mise, and whatever it starts, is no part of the hand-off between ws and its Python.
#[test]
fn hand_off_variables_do_not_reach_mise() {
    let s = with_mise("no-leak");
    let out = run(s
        .ws()
        .env("PATH", path_with(&s.dir))
        .env("WS_SELF", "/x/ws")
        .env("WS_NATIVE", "status")
        .env("WS_DISPATCH_DEPTH", "2")
        .env("WSFAKE_RECORD_ENV", "WS_SELF,WS_NATIVE,WS_DISPATCH_DEPTH")
        .arg("status"));
    assert!(out.status.success());
    let call = s.calls("mise").pop().unwrap();
    assert!(
        call.ends_with("\tWS_SELF=\tWS_NATIVE=\tWS_DISPATCH_DEPTH="),
        "{call}"
    );
}

// --- commands mise implements: ws names them, mise does them -----------------------------

/// A scratch home with a stand-in mise first on PATH.
fn with_mise(name: &str) -> Scratch {
    let s = Scratch::new(name);
    s.fake("mise");
    s
}

fn path_with(dir: &Path) -> std::ffi::OsString {
    let mut dirs = vec![dir.to_path_buf()];
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    std::env::join_paths(dirs).unwrap()
}

#[test]
fn mise_delegation_from_another_directory() {
    let s = with_mise("delegate");
    std::fs::write(s.dir.join("mise.exit"), "4").unwrap();
    std::fs::write(s.dir.join("mise.stdout"), "{\"files\": []}\n").unwrap();
    let elsewhere = s.dir.join("some project");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let home = s.dir.join("home");
    let home = home.display();

    let out = run(s
        .ws()
        .env("PATH", path_with(&s.dir))
        .current_dir(&elsewhere)
        .args(["status", "--json"]));
    // mise's output and exit status are ws's, byte for byte.
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(text(&out.stdout), "{\"files\": []}\n");

    for args in [
        &["diff", "~/.zshrc"][..],
        &["edit", "a file"],
        &["record"],
        &["record", "-n"],
    ] {
        run(s
            .ws()
            .env("PATH", path_with(&s.dir))
            .current_dir(&elsewhere)
            .args(args));
    }
    assert_eq!(
        s.calls("mise"),
        [
            format!("-C\t{home}\tdot\tstatus\t--json"),
            format!("-C\t{home}\tdot\tdiff\t~/.zshrc"),
            format!("-C\t{home}\tdot\tedit\ta file"),
            format!("-C\t{home}\tdot\tadd\t--changed"),
            format!("-C\t{home}\tdot\tadd\t--changed\t-n"),
        ]
    );
}

#[test]
fn update_runs_this_hosts_mise_task() {
    let s = with_mise("update");
    let out = run(s
        .ws()
        .env("PATH", path_with(&s.dir))
        .args(["update", "--only", "dotfiles"]));
    assert!(out.status.success());
    let task = if cfg!(windows) {
        "update-windows"
    } else {
        "update"
    };
    let home = s.dir.join("home");
    assert_eq!(
        s.calls("mise"),
        [format!(
            "-C\t{}\trun\t{task}\t--only\tdotfiles",
            home.display()
        )]
    );
}

/// Phase 4 gives `ws update` a marker to stop it running inside itself. Until then the
/// direction is ws -> the mise task, and a marker in the environment must not refuse it.
#[test]
fn update_still_delegates_with_the_marker_set() {
    let s = with_mise("marker");
    let out = run(s
        .ws()
        .env("PATH", path_with(&s.dir))
        .env("WS_UPDATE_ACTIVE", "1")
        .arg("update"));
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(s.calls("mise").len(), 1);
}

#[test]
fn a_delegated_command_without_mise_exits_127() {
    let s = Scratch::new("nomise");
    let out = run(s.ws().env("PATH", s.dir.join("empty")).arg("status"));
    assert_eq!(out.status.code(), Some(127));
}

/// A scratch checkout whose config.toml pins `version` of this program.
fn pinning(s: &Scratch, version: &str) -> PathBuf {
    let repo = s.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(
        repo.join("config.toml"),
        format!("[tools]\n\"github:ArrushC/workstation\" = {{ version = \"{version}\", version_prefix = \"ws-v\" }}\n"),
    )
    .unwrap();
    repo
}

/// A released binary older than the checkout's pin must not interpret that checkout, but it
/// must still be able to update the host (that is how the newer binary arrives) and to run
/// the commands that only name a mise command.
#[test]
fn an_older_binary_refuses_repo_commands_but_runs_update() {
    let s = with_mise("older");
    let repo = pinning(&s, "99.0.0");
    let released = |s: &Scratch| {
        let mut c = s.ws();
        c.env("PATH", path_with(&s.dir))
            .env("WS_REPO", &repo)
            .env("WS_ASSUME_RELEASE", "1");
        c
    };

    // The pin that counts is the one in the tree it is asked about, wherever that tree is.
    let out = run(released(&s)
        .env_remove("WS_REPO")
        .arg("check-repo")
        .arg(&repo));
    assert_eq!(out.status.code(), Some(1));
    let err = text(&out.stderr);
    assert!(
        err.contains("is older than this checkout's pin 99.0.0"),
        "{err}"
    );
    assert!(err.contains("run mise -C ~ run update"), "{err}");
    assert!(s.calls("mise").is_empty());

    // The catalogue is the checkout's own data: `help` and `actions` are refused the same
    // way, print nothing, and ask mise for nothing. Completion is not (it must never put
    // an error on a prompt).
    for args in [&["help"][..], &["actions"], &["actions", "--json"]] {
        let out = run(released(&s).args(args));
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert_eq!(text(&out.stdout), "", "{args:?}");
        let err = text(&out.stderr);
        assert!(
            err.contains("is older than this checkout's pin 99.0.0")
                && err.contains("run mise -C ~ run update"),
            "{args:?}: {err}"
        );
    }
    assert!(s.calls("mise").is_empty());
    let out = run(released(&s).args(["complete", "re"]));
    assert_eq!(
        (
            out.status.code(),
            text(&out.stdout).as_str(),
            text(&out.stderr).as_str()
        ),
        (Some(0), "reconcile\nrecord\nresume\n", "")
    );

    assert!(run(released(&s).arg("update")).status.success());
    assert!(run(released(&s).arg("status")).status.success());
    assert_eq!(s.calls("mise").len(), 2);
}

#[test]
fn a_binary_at_or_above_the_pin_does_not_refuse() {
    let s = Scratch::new("current");
    let repo = pinning(&s, "0.0.1");
    let out = run(s
        .ws()
        .env("WS_REPO", &repo)
        .env("WS_ASSUME_RELEASE", "1")
        .args(["check-repo", "."]));
    // What it finds in so bare a tree is another matter (tests/checkrepo.rs): it looked.
    assert!(
        !text(&out.stderr).contains("is older than"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        text(&out.stderr).contains("finding(s)"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_dev_build_never_refuses() {
    let s = Scratch::new("dev");
    let repo = pinning(&s, "99.0.0");
    let out = run(s
        .ws()
        .env("WS_REPO", &repo)
        .env_remove("WS_ASSUME_RELEASE")
        .args(["check-repo", "."]));
    assert!(
        !text(&out.stderr).contains("is older than"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        text(&out.stderr).contains("finding(s)"),
        "{}",
        text(&out.stderr)
    );
}
