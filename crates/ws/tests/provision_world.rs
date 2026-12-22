//! Phase 3, stage 3.0: the closed world the provisioning tests run in, itself tested
//! (`support/provision.rs`, `support/worlds.rs`, `support/wsfake.rs`).
//!
//! The provisioning commands (`tool-env`, `claude-settings`, which do not exist yet) and the
//! scripts they replace write into a home, beside the node mise names and into Claude's
//! settings. So a start of one of them is refused unless its environment, its programs and
//! every path it is told lie in a world of its own. Each refusal here is asked for without
//! anything being started, also when it does not come: a command is built and never spawned.
//!
//! What this is not: an operating-system sandbox. It checks what a program is given before it
//! is started. What a real program (an old script's interpreter) then does with an absolute
//! path of its own is not held by anything here.

#[path = "support/worlds.rs"]
mod worlds;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use worlds::World;

/// The runtimes mise is asked for.
const RUNTIMES: [&str; 3] = ["node", "uv", "python"];

/// A directory of the test's own beside the worlds, for what a world must not reach. It holds
/// one file, and `untouched` says that it holds that file and nothing else.
struct Outside {
    root: PathBuf,
}

impl Outside {
    fn new(case: &str) -> Outside {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = match base.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            Some(plain) => PathBuf::from(plain),
            None => base,
        };
        let root = base.join(format!("ws-outside-{}-{case}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("kept"), "not the world's\n").unwrap();
        Outside { root }
    }

    #[track_caller]
    fn untouched(&self) {
        let names: Vec<_> = std::fs::read_dir(&self.root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["kept"], "something was made outside the world");
        let kept = std::fs::read_to_string(self.root.join("kept")).unwrap();
        assert_eq!(kept, "not the world's\n");
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A link at `link` to the directory `target`: a symbolic link, and on Windows a junction,
/// which any account can make.
fn link_directory(link: &Path, target: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let made = Command::new("cmd")
            .raw_arg(format!(
                "/S /C \"mklink /J \"{}\" \"{}\"\"",
                link.display(),
                target.display()
            ))
            .output()
            .unwrap();
        assert!(made.status.success(), "mklink /J: {made:?}");
    }
    let meta = link.symlink_metadata().unwrap();
    assert!(
        meta.file_type().is_symlink(),
        "{} is no link",
        link.display()
    );
}

/// What `make` was refused with. `make` builds a command line and starts nothing.
#[track_caller]
fn refused(what: &str, make: impl FnOnce()) -> String {
    match catch_unwind(AssertUnwindSafe(make)) {
        Ok(()) => panic!("not refused: {what}"),
        Err(said) => said
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_else(|| panic!("{what}: a panic without a text")),
    }
}

/// No stand-in of this world was started.
#[track_caller]
fn nothing_started(world: &World) {
    let started: Vec<_> = std::fs::read_dir(world.root.join("fake"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".calls"))
        .collect();
    assert!(started.is_empty(), "started: {started:?}");
}

/// Whether this is the test `name` run again, in a process of its own that was given `more`.
/// Called in an ordinary run it runs that process, holds it to having passed that one test,
/// and says no: other tests of this binary never see these variables.
#[track_caller]
fn again_with(name: &str, more: &[(&str, &str)]) -> bool {
    if std::env::var_os("WS_TEST_AGAIN").is_some() {
        return true;
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .envs(more.iter().copied())
        .env("WS_TEST_AGAIN", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success() && said.contains("test result: ok. 1 passed"),
        "{name}, in a process of its own:\n{said}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    false
}

/// A variable no list of ours names: what a person or a CI job has set for something else.
const SENTINEL: &str = "UNRELATED_SERVICE_TOKEN";
const SENTINEL_VALUE: &str = "sentinel-5e0c1f";

// --- G1: what is refused ---------------------------------------------------------------

#[test]
fn a_provisioning_command_is_refused_outside_a_closed_world() {
    for command in ["tool-env", "claude-settings"] {
        // With this machine's PATH, and with only the world's but this process's environment.
        for closed_path in [false, true] {
            let world = World::build("prov-open", command, &|world| {
                if closed_path {
                    world.write("only-world-path", "");
                }
            });
            refused(command, || {
                world.command("zsh", &[command]);
            });
            nothing_started(&world);
        }
        // The control: in a world made for it, it is not refused.
        let world = World::provisioning("prov-closed", command, &|_| {});
        world.command("zsh", &[command]);
        nothing_started(&world);
    }
}

#[test]
fn an_old_script_is_refused_outside_a_closed_world() {
    for script in [
        "tool-env.py",
        "lib/claude-settings-merge.sh",
        "claude-settings-merge.ps1",
    ] {
        let world = World::build("prov-old-open", "a", &|world| {
            world.write("only-world-path", "");
        });
        let program = world.stand_in("interpreter");
        let at = world.checkout().join("scripts").join(script);
        refused(script, || {
            world.program_command(&program, &[at.to_str().unwrap()]);
        });
        nothing_started(&world);
        let world = World::provisioning("prov-old-closed", "a", &|_| {});
        let program = world.stand_in("interpreter");
        let at = world.checkout().join("scripts").join(script);
        world.program_command(&program, &[at.to_str().unwrap()]);
    }
}

#[test]
fn a_settings_command_without_its_managed_directory_is_refused() {
    let outside = Outside::new("managed");
    let world = World::provisioning("prov-managed", "a", &|_| {});
    let managed = "WS_DEBUG_MANAGED_SETTINGS";
    let asked = |change: &dyn Fn(&mut Command)| {
        let mut command = world.command("zsh", &["claude-settings"]);
        change(&mut command);
        world.refuse_unless_isolated(&command);
    };
    // The control: the directory the world gives it.
    asked(&|_| {});
    refused("not set", || {
        asked(&|command| {
            command.env_remove(managed);
        })
    });
    refused("outside", || {
        asked(&|command| {
            command.env(managed, &outside.root);
        })
    });
    refused("out through ..", || {
        let name = outside.root.file_name().unwrap();
        let path = world.root.join("managed").join("..").join("..").join(name);
        assert!(path.join("kept").exists(), "the path does lead there");
        asked(&|command| {
            command.env(managed, &path);
        })
    });
    refused("not a full path", || {
        asked(&|command| {
            command.env(managed, "managed");
        })
    });
    refused("nothing there", || {
        asked(&|command| {
            command.env(managed, world.root.join("managed-not-made"));
        })
    });
    // In the world by its name, and outside by where it leads.
    link_directory(&world.root.join("managed-link"), &outside.root);
    let said = refused("out through a link", || {
        asked(&|command| {
            command.env(managed, world.root.join("managed-link"));
        })
    });
    assert!(said.contains("managed-link"), "{said}");
    nothing_started(&world);
    outside.untouched();
}

#[test]
fn a_runtime_outside_the_world_is_refused() {
    let outside = Outside::new("runtime");
    for runtime in RUNTIMES {
        let answer = format!("fake/which-{runtime}");
        let outer = outside.root.join(runtime);
        let up = |world: &World| {
            let name = outside.root.file_name().unwrap();
            let path = world.root.join("tools").join("..").join("..").join(name);
            path.join(runtime)
        };
        // Written by the case's own setup.
        let world = World::provisioning("prov-runtime-setup", runtime, &|world| {
            world.write(&answer, &format!("{}\n", outer.display()));
        });
        refused("an answer outside, from the setup", || {
            world.command("zsh", &["tool-env"]);
        });
        nothing_started(&world);
        // And afterwards.
        let world = World::provisioning("prov-runtime-after", runtime, &|_| {});
        world.command("zsh", &["tool-env"]);
        let of_the_world = std::fs::read_to_string(world.root.join(&answer)).unwrap();
        let name = Path::new(of_the_world.trim()).file_name().unwrap();
        for (what, path) in [
            ("outside", outer.clone()),
            ("out through ..", up(&world)),
            ("not a full path", Path::new("tools").join(name)),
        ] {
            world.write(&answer, &format!("{}\n", path.display()));
            refused(what, || {
                world.command("zsh", &["tool-env"]);
            });
        }
        // In the world by its name, and outside by where its directory leads: the launchers
        // of the language servers are written beside node.
        link_directory(&world.root.join("tools").join("led-out"), &outside.root);
        let led = world.root.join("tools").join("led-out").join(name);
        world.write(&answer, &format!("{}\n", led.display()));
        let said = refused("out through a link", || {
            world.command("zsh", &["tool-env"]);
        });
        assert!(said.contains("led-out"), "{said}");
        nothing_started(&world);
    }
    outside.untouched();
}

/// In the world, and still not to be started: anything there that is not the stand-in could be
/// a copy of the real thing.
#[test]
fn a_runtime_that_is_no_stand_in_is_refused() {
    for runtime in RUNTIMES {
        let world = World::provisioning("prov-runtime-real", runtime, &|_| {});
        world.write("tools/other/program", "some other program\n");
        let other = world.root.join("tools").join("other").join("program");
        world.write(
            &format!("fake/which-{runtime}"),
            &format!("{}\n", other.display()),
        );
        refused("no stand-in", || {
            world.command("zsh", &["tool-env"]);
        });
        // One that is not there at all is a case a test may want.
        world.write(
            &format!("fake/which-{runtime}"),
            &format!("{}\n", other.with_file_name("not-there").display()),
        );
        world.command("zsh", &["tool-env"]);
        nothing_started(&world);
    }
}

#[test]
fn a_program_on_the_path_is_a_stand_in_or_admitted_by_name() {
    let world = World::provisioning("prov-path", "a", &|_| {});
    world.command("zsh", &["tool-env"]);
    assert_eq!(world.admitted(), []);
    world.write("bin/node", "some other program\n");
    refused("a program that is neither", || {
        world.command("zsh", &["tool-env"]);
    });
    nothing_started(&world);
}

/// The real programs an old script needs are linked in one by one, from the system's own
/// directories; the four that must never run for real cannot be.
#[cfg(unix)]
#[test]
fn a_real_program_is_admitted_on_purpose_and_never_a_package_manager() {
    let world = World::provisioning("prov-real", "a", &|_| {});
    let linked = world.real("mktemp");
    assert_eq!(linked, world.root.join("bin").join("mktemp"));
    let admitted = world.admitted();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].0, "mktemp");
    assert_eq!(admitted[0].1, linked.canonicalize().unwrap());
    world.command("zsh", &["tool-env"]);
    for never in ["mise", "uv", "uvx", "node", "npm", "npx"] {
        refused(never, || {
            world.real(never);
        });
    }
    // The link changed afterwards is no longer the program that was admitted.
    std::fs::remove_file(&linked).unwrap();
    let another = Path::new("/usr/bin/env").canonicalize().unwrap();
    std::os::unix::fs::symlink(another, &linked).unwrap();
    refused("another program under an admitted name", || {
        world.command("zsh", &["tool-env"]);
    });
}

/// Every place a program could write through: a link anywhere in the world that leads out of
/// it, also one whose target is not there yet (a write through it would make it).
#[test]
fn a_link_out_of_the_world_is_refused() {
    let outside = Outside::new("link");
    for place in ["home/.claude", "home/.local", "local/workstation", "tmp/x"] {
        let world = World::provisioning("prov-link", "a", &|_| {});
        // The controls: a link that stays in the world, and one there whose target is missing.
        world.write("home/inner/file", "");
        link_directory(
            &world.root.join("home/to-inner"),
            &world.root.join("home/inner"),
        );
        world.command("zsh", &["tool-env"]);
        link_directory(&world.root.join(place), &outside.root);
        let said = refused(place, || {
            world.command("zsh", &["tool-env"]);
        });
        assert!(said.contains(place), "{said}");
        nothing_started(&world);
    }
    #[cfg(unix)]
    {
        let world = World::provisioning("prov-link-dangling", "a", &|_| {});
        let link = world.root.join("home/.claude.json");
        std::os::unix::fs::symlink("not-there-but-here", &link).unwrap();
        world.command("zsh", &["tool-env"]);
        for target in [
            outside.root.join("made-through-the-link"),
            Path::new("../..")
                .join(outside.root.file_name().unwrap())
                .join("made-through-the-link"),
        ] {
            std::fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(&target, &link).unwrap();
            refused("a link to what is not there yet", || {
                world.command("zsh", &["tool-env"]);
            });
        }
    }
    outside.untouched();
}

/// Every directory a program is told lies in the world, by its name and by where it leads.
#[test]
fn a_directory_outside_the_world_is_refused() {
    let outside = Outside::new("directory");
    let world = World::provisioning("prov-directory", "a", &|_| {});
    let up = world.root.join("home").join("..").join("..");
    for name in [
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "WS_REPO",
        "WS_STATE_DIR",
        "WS_CONFIG_DIR",
        "TMPDIR",
        "TEMP",
        "TMP",
        "XDG_RUNTIME_DIR",
        "WSFAKE_DIR",
        "PATH",
        // None the world sets, and one no list names.
        "XDG_DATA_HOME",
        "SOME_OTHER_DIRECTORY",
    ] {
        for value in [outside.root.as_path(), up.as_path()] {
            refused(name, || {
                let mut command = world.command("zsh", &["tool-env"]);
                command.env(name, value);
                world.refuse_unless_isolated(&command);
            });
        }
    }
    // From the root of the world's own drive, and from the directory another drive is in.
    #[cfg(windows)]
    for value in [r"\outside", "Q:outside", "Q:"] {
        refused(value, || {
            let mut command = world.command("zsh", &["tool-env"]);
            command.env("SOME_OTHER_DIRECTORY", value);
            world.refuse_unless_isolated(&command);
        });
    }
    // An address is no path.
    let mut command = world.command("zsh", &["tool-env"]);
    command.env("HTTPS_PROXY", "http://proxy.invalid:8080");
    world.refuse_unless_isolated(&command);
    refused("the working directory", || {
        let mut command = world.command("zsh", &["tool-env"]);
        command.current_dir(&outside.root);
        world.refuse_unless_isolated(&command);
    });
    // A home that is not set at all would be looked up in the system's own list of users.
    refused("no home", || {
        let mut command = world.command("zsh", &["tool-env"]);
        command.env_remove("HOME").env_remove("USERPROFILE");
        world.refuse_unless_isolated(&command);
    });
    nothing_started(&world);
    outside.untouched();
}

// --- G1: what a program is given -------------------------------------------------------

#[test]
fn package_manager_settings_are_not_inherited() {
    const SETTINGS: [&str; 7] = [
        "UV_CACHE_DIR",
        "UV_PROJECT_ENVIRONMENT",
        "npm_config_prefix",
        "NODE_PATH",
        "PYTHONPATH",
        "CLAUDE_CONFIG_DIR",
        "XDG_DATA_HOME",
    ];
    let set: Vec<_> = SETTINGS.iter().map(|name| (*name, "/not/ours")).collect();
    if !again_with("package_manager_settings_are_not_inherited", &set) {
        return;
    }
    let presence = SETTINGS.join(",");
    let world = World::provisioning("prov-settings", "a", &|_| {});
    let uv = world.stand_in("uv");
    let mut command = world.program_command(&uv, &["sync"]);
    command.env("WSFAKE_RECORD_PRESENCE", &presence);
    let seen = world.run(command);
    assert_eq!(seen.code, 0, "{}", seen.err);
    let calls = &seen.calls["uv"];
    for name in SETTINGS {
        assert!(calls.contains(&format!("\t{name}=<unset>")), "{calls}");
    }
    // The control: one the case sets does reach it.
    let mut command = world.program_command(&uv, &["sync"]);
    command
        .env("WSFAKE_RECORD_PRESENCE", &presence)
        .env("UV_CACHE_DIR", world.root.join("tmp").join("uv-cache"));
    let seen = world.run(command);
    let last = seen.calls["uv"].lines().last().unwrap().to_string();
    assert!(last.contains("\tUV_CACHE_DIR=<set>"), "{last}");
    assert!(last.contains("\tNODE_PATH=<unset>"), "{last}");
}

#[test]
fn nothing_this_process_was_given_reaches_a_provisioning_world() {
    let name = "nothing_this_process_was_given_reaches_a_provisioning_world";
    if !again_with(name, &[(SENTINEL, SENTINEL_VALUE)]) {
        return;
    }
    assert_eq!(std::env::var(SENTINEL).unwrap(), SENTINEL_VALUE);
    let world = World::provisioning("prov-sentinel", "a", &|_| {});
    let uv = world.stand_in("uv");
    let mut command = world.program_command(&uv, &["sync"]);
    command.env("WSFAKE_RECORD_PRESENCE", SENTINEL);
    let seen = world.run(command);
    assert_eq!(seen.code, 0, "{}", seen.err);
    let calls = &seen.calls["uv"];
    assert!(calls.contains(&format!("\t{SENTINEL}=<unset>")), "{calls}");

    // A command that would inherit it is refused, and the refusal names the variable and does
    // not show what it holds.
    let said = refused("a command with this process's environment", || {
        let mut command = Command::new(worlds::WS);
        command.arg("tool-env").current_dir(world.checkout());
        world.refuse_unless_isolated(&command);
    });
    assert!(said.contains("inherit"), "{said}");
    assert!(!said.contains(SENTINEL_VALUE), "the value is shown");
}

/// A world of any other kind is given what it always was: this process's environment, without
/// the variables `World::env` takes out.
#[test]
fn a_world_of_another_kind_inherits_as_it_did() {
    let name = "a_world_of_another_kind_inherits_as_it_did";
    if !again_with(
        name,
        &[
            (SENTINEL, SENTINEL_VALUE),
            ("RESTIC_REPOSITORY", "/not/ours"),
        ],
    ) {
        return;
    }
    let world = World::build("prov-other-kind", "a", &|_| {});
    let command = world.command("zsh", &["status"]);
    let handled: Vec<_> = command
        .get_envs()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    assert!(!handled.iter().any(|name| name == SENTINEL), "{handled:?}");
    assert!(handled.iter().any(|name| name == "RESTIC_REPOSITORY"));
    let path = command.get_envs().find(|(name, _)| *name == "PATH");
    let path = path.unwrap().1.unwrap().to_os_string();
    let mut whole = vec![world.root.join("bin")];
    whole.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    assert_eq!(std::env::split_paths(&path).collect::<Vec<_>>(), whole);
}

/// What a program cannot do without on Windows is there, and has this machine's value.
#[cfg(windows)]
#[test]
fn a_provisioning_world_keeps_what_windows_needs() {
    let world = World::provisioning("prov-windows", "a", &|_| {});
    let uv = world.stand_in("uv");
    let names = ["SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT"];
    let mut command = world.program_command(&uv, &["sync"]);
    command.env("WSFAKE_RECORD_ENV", names.join(","));
    let seen = world.run(command);
    assert_eq!(seen.code, 0, "{}", seen.err);
    for name in names {
        let value = std::env::var(name).unwrap();
        assert!(!value.is_empty(), "{name} is empty here");
        let shown = format!("\t{name}={value}");
        assert!(seen.calls["uv"].contains(&shown), "{}", seen.calls["uv"]);
    }
}

// --- G1: what a run left, without the names that differ --------------------------------

#[test]
fn two_generations_are_named_in_the_order_of_their_paths() {
    use worlds::{Content, Seen};
    let (first, second) = ("0123456789abcdef0123", "fedcba98765432100000");
    let mut seen = Seen {
        code: 0,
        out: format!("ready at {second}-89abcdef\n"),
        err: String::new(),
        calls: Default::default(),
        hand_back: String::new(),
        state: Default::default(),
    };
    seen.calls.insert(
        "mise".to_string(),
        "-C\t<ROOT>/home\twhich\tuv\n-C\t<ROOT>/home\twhich\tnode\n-C\t<ROOT>/home\treshim\n"
            .to_string(),
    );
    for (path, content) in [
        (format!("env/{second}-89abcdef/"), Content::Directory),
        (format!("env/{first}/"), Content::Directory),
        (format!("env/{second}/"), Content::Directory),
        (
            "env/current.json".to_string(),
            Content::File(format!("{second}-89abcdef").into_bytes()),
        ),
        (
            "env/link".to_string(),
            Content::Link(format!("env/{first}")),
        ),
        // Not a generation's name: longer, and part of another word.
        (format!("env/{first}0/"), Content::Directory),
    ] {
        seen.state.insert(path, (content, 0));
    }
    let seen = seen.without_keys();
    assert_eq!(seen.out, "ready at <KEY 2>-<RANDOM 1>\n");
    assert_eq!(
        seen.state.keys().collect::<Vec<_>>(),
        [
            "env/0123456789abcdef01230/",
            "env/<KEY 1>/",
            "env/<KEY 2>-<RANDOM 1>/",
            "env/<KEY 2>/",
            "env/current.json",
            "env/link",
        ]
    );
    let content = |path: &str| seen.state[path].0.clone();
    assert!(content("env/link") == Content::Link("env/<KEY 1>".to_string()));
    assert!(content("env/current.json") == Content::File(b"<KEY 2>-<RANDOM 1>".to_vec()));
    // The questions to mise in one order, whichever was asked first; what is not a question
    // stays where it was.
    assert_eq!(
        seen.calls["mise"],
        "-C\t<ROOT>/home\twhich\tnode\n-C\t<ROOT>/home\twhich\tuv\n-C\t<ROOT>/home\treshim\n"
    );
}
