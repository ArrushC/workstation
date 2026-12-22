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
use worlds::provision::pythons;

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

/// What `make` was refused with, which must say `because`: several checks look at the same
/// command, and a refusal by another one would show nothing. `make` builds a command line;
/// where it would start it too, the refusal comes first.
#[track_caller]
fn refused(what: &str, because: &str, make: impl FnOnce()) -> String {
    let said = match catch_unwind(AssertUnwindSafe(make)) {
        Ok(()) => panic!("not refused: {what}"),
        Err(said) => said
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_else(|| panic!("{what}: a panic without a text")),
    };
    assert!(
        said.contains(because),
        "{what}: refused, but not because {because:?}: {said}"
    );
    said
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
            let said = refused(command, "it would inherit", || {
                world.command("zsh", &[command]);
            });
            // What lies in this machine's directories is nobody's to read in a log.
            assert!(!said.contains("is on PATH"), "programs are listed");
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
        refused(script, "it would inherit", || {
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
    let none = "WS_DEBUG_MANAGED_SETTINGS names no directory in the world";
    let leads_out = "WS_DEBUG_MANAGED_SETTINGS leads out of the world";
    let asked = |change: &dyn Fn(&mut Command)| {
        let mut command = world.command("zsh", &["claude-settings"]);
        change(&mut command);
        world.refuse_unless_isolated(&command);
    };
    // The control: the directory the world gives it.
    asked(&|_| {});
    refused("not set", none, || {
        asked(&|command| {
            command.env_remove(managed);
        })
    });
    refused("outside", leads_out, || {
        asked(&|command| {
            command.env(managed, &outside.root);
        })
    });
    refused("out through ..", leads_out, || {
        let name = outside.root.file_name().unwrap();
        let path = world.root.join("managed").join("..").join("..").join(name);
        assert!(path.join("kept").exists(), "the path does lead there");
        asked(&|command| {
            command.env(managed, &path);
        })
    });
    refused("not a full path", none, || {
        asked(&|command| {
            command.env(managed, "managed");
        })
    });
    refused("nothing there", none, || {
        asked(&|command| {
            command.env(managed, world.root.join("managed-not-made"));
        })
    });
    // In the world by its name, and outside by where it leads. (The command is there before
    // the link is, which would be refused by itself.)
    let mut command = world.command("zsh", &["claude-settings"]);
    link_directory(&world.root.join("managed-link"), &outside.root);
    command.env(managed, world.root.join("managed-link"));
    refused("out through a link", leads_out, || {
        world.refuse_unless_isolated(&command);
    });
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
        refused(
            "an answer outside, from the setup",
            "mise would answer",
            || {
                world.command("zsh", &["tool-env"]);
            },
        );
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
            refused(what, "mise would answer", || {
                world.command("zsh", &["tool-env"]);
            });
        }
        // In the world by its name, and outside by where its directory leads: the launchers
        // of the language servers are written beside node.
        link_directory(&world.root.join("tools").join("led-out"), &outside.root);
        let led = world.root.join("tools").join("led-out").join(name);
        world.write(&answer, &format!("{}\n", led.display()));
        refused("out through a link", "mise would answer", || {
            world.command("zsh", &["tool-env"]);
        });
        nothing_started(&world);
    }
    outside.untouched();
}

/// Other forms of an answer: not text, quoted (as in JSON), and one that cannot be read.
#[test]
fn an_answer_of_mise_in_another_form_is_looked_at_too() {
    let outside = Outside::new("answer");
    let outer = outside.root.join("node");
    let mut not_text = outer.display().to_string().into_bytes();
    not_text.extend(b"-\xff\n");
    let quoted = format!("{{\"node\": {:?}}}\n", outer.display().to_string());
    for (what, file, held) in [
        ("not text", "which-node", not_text),
        ("quoted", "listed", quoted.into_bytes()),
    ] {
        // (A question that is not for a runtime: there a line need not be a path.)
        let world = World::provisioning("prov-answer", "a", &|world| {
            let rules = world.root.join("fake/mise.rules");
            let rules = std::fs::read_to_string(rules).unwrap();
            world.write("fake/mise.rules", &format!("{rules}ls --json\tlisted\t0\n"));
            world.write("fake/listed", "{\"node\": \"27.0.0\"}\n");
        });
        world.command("zsh", &["tool-env"]);
        std::fs::write(world.root.join("fake").join(file), held).unwrap();
        refused(what, "mise would answer", || {
            world.command("zsh", &["tool-env"]);
        });
        nothing_started(&world);
    }
    // Out by `..`, from the directory the program was started in.
    let name = outside.root.file_name().unwrap().to_str().unwrap();
    // And the file an answer, or what goes with it to stderr, is read from: also one that is
    // not there yet.
    let place = "is read outside the world";
    let later = outside.root.join("later").display().to_string();
    for (what, tool, rule, because) in [
        (
            "climbs",
            "mise",
            "ls --json\tlisted\t0".to_string(),
            "mise would answer",
        ),
        (
            "a full path",
            "mise",
            format!("ls --json\t{later}\t0"),
            place,
        ),
        (
            "through ..",
            "mise",
            format!("ls --json\t../../{name}/later\t0"),
            place,
        ),
        (
            "to stderr",
            "mise",
            format!("ls --json\t\t0\t{later}"),
            place,
        ),
        // Any stand-in's, not only mise's.
        ("of uv", "uv", format!("sync\t{later}\t0"), place),
        (
            "of uv to stderr",
            "uv",
            format!("sync\t\t1\t{later}"),
            place,
        ),
    ] {
        let world = World::provisioning("prov-answer-place", "a", &|world| {
            let file = format!("fake/{tool}.rules");
            let rules = std::fs::read_to_string(world.root.join(&file)).unwrap_or_default();
            world.write(&file, &format!("{rules}{rule}\n"));
            world.write("fake/listed", &format!("../../../../{name}/node\n"));
        });
        refused(what, because, || {
            world.command("zsh", &["tool-env"]);
        });
        nothing_started(&world);
    }
    let world = World::provisioning("prov-answer", "a", &|_| {});
    std::fs::remove_file(world.root.join("fake/which-node")).unwrap();
    std::fs::create_dir(world.root.join("fake/which-node")).unwrap();
    refused("a directory", "cannot be read", || {
        world.command("zsh", &["tool-env"]);
    });
    // The control: a mise that has no such runtime, and says so in words.
    let world = World::provisioning("prov-answer-none", "a", &|world| {
        world.write("fake/mise.rules", "which node\t\t1\tno-node\n");
        world.write("fake/no-node", "mise ERROR node is not a mise bin\n");
    });
    world.command("zsh", &["tool-env"]);
    outside.untouched();
}

/// A stand-in can be told to start any program, and to write where its arguments say. Neither
/// is looked at here, so neither is to be had here.
#[test]
fn a_stand_in_that_starts_programs_is_refused() {
    for file in [
        "uv.spawn",
        "mise.exec-env",
        "fzf.pick",
        "uv.between",
        "uv.export",
    ] {
        let world = World::provisioning("prov-loose", "a", &|_| {});
        world.command("zsh", &["tool-env"]);
        world.write(&format!("fake/{file}"), "");
        refused(file, &format!("fake/{file} is not looked at"), || {
            world.command("zsh", &["tool-env"]);
        });
        nothing_started(&world);
    }
}

/// And it can be told to copy a file to wherever a variable says (`.copy`). No provisioning
/// case needs that, so it is not to be had here either; other worlds have it as they did.
#[test]
fn a_stand_in_that_copies_is_refused() {
    let copies = |world: &World| {
        world.write("fake/rows.tsv", "a row\n");
        world.write("fake/mise.copy", "WS_HEALTH_ROWS\trows.tsv\n");
    };
    let world = World::provisioning("prov-copy", "a", &|_| {});
    // The variable leads nowhere else: it is the copying itself that is refused.
    let to = world.root.join("tmp").join("rows");
    let mut command = world.program_command(&world.stand_in("mise"), &["run", "health"]);
    command.env("WS_HEALTH_ROWS", &to);
    world.refuse_unless_isolated(&command);
    copies(&world);
    refused("a copy", "fake/mise.copy is not looked at", || {
        world.run(command);
    });
    nothing_started(&world);
    assert!(!to.exists());
    // The control: in a world of another kind it is taken, and copies.
    let world = World::build("copy-other-kind", "a", &copies);
    let to = world.root.join("tmp").join("rows");
    let mut command = world.program_command(&world.stand_in("mise"), &["run", "health"]);
    command.env("WS_HEALTH_ROWS", &to);
    assert_eq!(world.run(command).code, 0);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "a row\n");
}

/// The runtimes are files of the world, not links to the stand-in this tree was built with:
/// what is written beside one, or into it, stays in the world, also when its path is
/// resolved first.
#[test]
fn a_runtime_leads_nowhere_else() {
    let world = World::provisioning("prov-runtime-file", "a", &|_| {});
    let within = world.root.canonicalize().unwrap();
    for runtime in RUNTIMES {
        let answer = format!("fake/which-{runtime}");
        let at = std::fs::read_to_string(world.root.join(&answer)).unwrap();
        let at = Path::new(at.trim());
        assert!(at.symlink_metadata().unwrap().is_file(), "{runtime}");
        assert!(at.canonicalize().unwrap().starts_with(&within), "{runtime}");
        #[cfg(unix)]
        {
            std::fs::remove_file(at).unwrap();
            std::os::unix::fs::symlink(worlds::FAKE, at).unwrap();
            refused("a link to the stand-in", "mise would answer", || {
                world.command("zsh", &["tool-env"]);
            });
            std::fs::remove_file(at).unwrap();
        }
    }
    // Making them left no trace of a call.
    nothing_started(&world);
    let seen = world.run(world.program_command(&world.stand_in("uv"), &[]));
    assert_eq!(seen.calls.keys().collect::<Vec<_>>(), ["uv"]);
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
        refused("no stand-in", "mise would answer", || {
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
    refused("a program that is neither", "bin/node is on PATH", || {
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
        refused(never, "is never run for real", || {
            world.real(never);
        });
    }
    // The link changed afterwards is no longer the program that was admitted.
    std::fs::remove_file(&linked).unwrap();
    let another = Path::new("/usr/bin/env").canonicalize().unwrap();
    std::os::unix::fs::symlink(another, &linked).unwrap();
    let because = "bin/mktemp is on PATH";
    refused("another program under an admitted name", because, || {
        world.command("zsh", &["tool-env"]);
    });
}

/// The interpreter of an old script is a real program too: admitted by naming it for that
/// script, and good for nothing else. Nothing is started here; the interpreter is a text file.
#[test]
fn an_interpreter_is_admitted_for_an_old_script_alone() {
    let outside = Outside::new("interpreter");
    let world = World::provisioning("prov-interpreter", "a", &|_| {});
    let interpreter = outside.root.join("kept");
    let script = "tool-env.py";
    let command = world.old_script_command(&interpreter, script, &["status"]);
    let at = world.checkout().join("scripts").join(script);
    let words: Vec<_> = command.get_args().collect();
    assert_eq!(words, [at.as_os_str(), "status".as_ref()]);
    let real = interpreter.canonicalize().unwrap();
    assert_eq!(world.admitted(), [("(interpreter)".to_string(), real)]);
    // It is named once, however often it is used.
    world.old_script_command(&interpreter, script, &[]);
    assert_eq!(world.admitted().len(), 1);
    // The same interpreter for anything else, and a script that is not the checkout's copy.
    let elsewhere = outside.root.join(script);
    let not_admitted = "neither ws, a stand-in nor an admitted interpreter";
    for words in [
        vec!["-c", "print()"],
        vec![elsewhere.to_str().unwrap()],
        vec!["-c", at.to_str().unwrap()],
    ] {
        refused("another use of the interpreter", not_admitted, || {
            world.program_command(&interpreter, &words);
        });
    }
    // One that was never named, and one that never may be, under a shim's path too.
    let another = World::provisioning("prov-interpreter-none", "a", &|_| {});
    another.write("home/.config/mise/scripts/tool-env.py", "");
    let copy = another.checkout().join("scripts").join(script);
    refused("an interpreter nobody named", not_admitted, || {
        another.program_command(&interpreter, &[copy.to_str().unwrap()]);
    });
    another.write("tmp/mise", "");
    another.write("tmp/shims/python3", "");
    let mut names = vec!["mise", "shims/python3"];
    #[cfg(unix)]
    {
        // Another name for one of them, too.
        another.write("tmp/node", "");
        std::os::unix::fs::symlink("node", another.root.join("tmp/python3")).unwrap();
        names.push("python3");
    }
    for never in names.drain(..) {
        let never = another.root.join("tmp").join(never);
        refused("never for real", "is never run for real", || {
            another.old_script_command(&never, script, &[]);
        });
    }
    nothing_started(&world);
    nothing_started(&another);
    outside.untouched();
}

/// The Python looked for on `PATH` is never a shim of mise's, by its place or by where it
/// leads: starting one would start mise.
#[test]
fn a_shim_is_no_python_for_an_old_script() {
    let outside = Outside::new("shims");
    let exe = std::env::consts::EXE_SUFFIX;
    let place = |name: &str| {
        let file = outside.root.join(format!("{name}{exe}"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "never started\n").unwrap();
        file
    };
    place("shims/python3");
    place("shims/python");
    let python = place("real/python");
    let mut path = vec![outside.root.join("shims")];
    #[cfg(unix)]
    {
        let mise = place("installed/mise");
        std::fs::create_dir(outside.root.join("linked")).unwrap();
        std::os::unix::fs::symlink(mise, outside.root.join("linked/python3")).unwrap();
        path.push(outside.root.join("linked"));
    }
    path.push(outside.root.join("real"));
    let path = std::env::join_paths(path).unwrap();
    let only = vec![python.clone()];
    assert_eq!(pythons(None, &path), only);
    // One named by the person (`WS_TEST_PYTHON`) is the only one, and held to the same.
    assert_eq!(pythons(Some(python.into()), &path), only);
    let shim = outside.root.join(format!("shims/python3{exe}"));
    assert!(pythons(Some(shim.into()), &path).is_empty());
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
        refused(place, &format!("{place} leads out of the world"), || {
            world.command("zsh", &["tool-env"]);
        });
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
            let because = "home/.claude.json leads out of the world";
            refused("a link to what is not there yet", because, || {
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
    // This one leads nowhere yet, and out as soon as someone makes the directory in it.
    let up_later = world.root.join("absent").join("..").join("..");
    // And this one is not from any root, but from the directory a program is started in.
    let name = outside.root.file_name().unwrap();
    let relative = Path::new("../../../..").join(name);
    assert!(world.checkout().join(&relative).join("kept").exists());
    let names = [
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
        // None the world sets, one the old merge takes its destination from, and one no list
        // names.
        "XDG_DATA_HOME",
        "CLAUDE_SETTINGS_MERGE_DEST",
        "SOME_OTHER_DIRECTORY",
    ];
    let leads_out = |name: &str| format!("{name} leads out of the world");
    for name in names {
        for value in [&outside.root, &up, &up_later, &relative] {
            let said = refused(name, &leads_out(name), || {
                let mut command = world.command("zsh", &["tool-env"]);
                command.env(name, value);
                world.refuse_unless_isolated(&command);
            });
            assert!(!said.contains("kept"), "what is there is listed: {said}");
        }
    }
    // An address is no path, but only what is one from its beginning is taken for one.
    let list = format!(
        "{}{}http://proxy.invalid",
        outside.root.display(),
        if cfg!(windows) { ";" } else { ":" }
    );
    refused(&list, &leads_out("SOME_OTHER_DIRECTORY"), || {
        let mut command = world.command("zsh", &["tool-env"]);
        command.env("SOME_OTHER_DIRECTORY", &list);
        world.refuse_unless_isolated(&command);
    });
    // From the root of the world's own drive, and from the directory another drive is in.
    #[cfg(windows)]
    for value in [r"\outside", "Q:outside", "Q:"] {
        refused(value, &leads_out("SOME_OTHER_DIRECTORY"), || {
            let mut command = world.command("zsh", &["tool-env"]);
            command.env("SOME_OTHER_DIRECTORY", value);
            world.refuse_unless_isolated(&command);
        });
    }
    // An address is no path.
    let mut command = world.command("zsh", &["tool-env"]);
    command.env("HTTPS_PROXY", "http://proxy.invalid:8080");
    world.refuse_unless_isolated(&command);
    // One that Windows needs, only with the value it has here.
    #[cfg(windows)]
    refused("another SystemRoot", "SYSTEMROOT leads out", || {
        let mut command = world.command("zsh", &["tool-env"]);
        command.env("SystemRoot", &outside.root);
        world.refuse_unless_isolated(&command);
    });
    let directory = "its working directory is not in the world";
    refused("the working directory", directory, || {
        let mut command = world.command("zsh", &["tool-env"]);
        command.current_dir(&outside.root);
        world.refuse_unless_isolated(&command);
    });
    // A home that is not set at all would be looked up in the system's own list of users.
    refused("no home", "HOME is not set", || {
        let mut command = world.command("zsh", &["tool-env"]);
        command.env_remove("HOME").env_remove("USERPROFILE");
        world.refuse_unless_isolated(&command);
    });
    nothing_started(&world);
    outside.untouched();
}

/// In the world by its name and outside by where it leads: each of them is refused for that
/// itself, not only for the link that lies there.
#[test]
fn a_directory_is_judged_by_where_it_leads() {
    let outside = Outside::new("leads");
    let world = World::provisioning("prov-leads", "a", &|_| {});
    // The commands are there before the link is, which would be refused by itself.
    let names = ["HOME", "WS_STATE_DIR", "PATH", "XDG_DATA_HOME"];
    let mut commands = names.map(|_| world.command("zsh", &["tool-env"]));
    let mut started_there = world.command("zsh", &["tool-env"]);
    let led = world.root.join("led");
    link_directory(&led, &outside.root);
    for (name, command) in names.into_iter().zip(&mut commands) {
        for value in [led.clone(), led.join("not-made-yet")] {
            command.env(name, value);
            refused(name, &format!("{name} leads out of the world"), || {
                world.refuse_unless_isolated(command);
            });
        }
    }
    started_there.current_dir(&led);
    let directory = "its working directory is not in the world";
    refused("the working directory", directory, || {
        world.refuse_unless_isolated(&started_there);
    });
    nothing_started(&world);
    outside.untouched();
}

/// Windows looks for a program in the directory it is started in before it looks on `PATH`.
#[cfg(windows)]
#[test]
fn a_program_in_the_working_directory_is_refused() {
    let world = World::provisioning("prov-here", "a", &|_| {});
    world.command("zsh", &["tool-env"]);
    world.write("home/.config/mise/node.exe", "some other program\n");
    refused("found first", "node.exe would be found before PATH", || {
        world.command("zsh", &["tool-env"]);
    });
    nothing_started(&world);
}

/// The check of the workspace and tool commands (`worlds.rs`) takes a provisioning world for
/// the closed one it is, whatever this system calls its `PATH` (`Path`, on Windows).
#[test]
fn a_tool_command_is_not_refused_here() {
    let world = World::provisioning("prov-tool", "a", &|_| {});
    world.command("zsh", &["services", "status"]);
    nothing_started(&world);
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
    let because = "it would inherit";
    let said = refused("a command with this process's environment", because, || {
        let mut command = Command::new(worlds::WS);
        command.arg("tool-env").current_dir(world.checkout());
        world.refuse_unless_isolated(&command);
    });
    assert!(said.contains(SENTINEL), "{said}");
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
    // (Not shown where it differs: it is the machine's.)
    let same = std::env::split_paths(&path).eq(whole);
    assert!(same, "PATH is not what it was");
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

// --- G2: a stand-in that builds --------------------------------------------------------

/// A provisioning world with an empty directory `project`, and what `uv` builds there.
fn building(case: &str, build: &str) -> World {
    World::provisioning(case, "a", &|world| {
        std::fs::create_dir(world.root.join("project")).unwrap();
        world.write("fake/entry", "the entry point\n");
        world.write("fake/uv.build", build);
        world.stand_in("uv");
    })
}

/// `uv` started in that world with `args`, `more` set, in the directory `project`.
fn uv(world: &World, args: &[&str], more: &[(&str, &str)]) -> worlds::Seen {
    let mut command = world.program_command(&world.stand_in("uv"), args);
    command
        .envs(more.iter().copied())
        .current_dir(world.root.join("project"));
    world.run(command)
}

/// What is under `project` afterwards, by name.
fn built(seen: &worlds::Seen) -> Vec<&str> {
    let mut names: Vec<&str> = seen
        .state
        .keys()
        .filter_map(|path| path.strip_prefix("project/"))
        .filter(|name| !name.is_empty())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_stand_in_builds_under_its_project() {
    let world = building(
        "build-project",
        "sync\t.venv/bin/tool\tfile\tentry\nsync\t.venv/bin/python\texe\t\n",
    );
    let project = world.root.join("project");
    // Started somewhere else: `--project` says where.
    let mut command = world.program_command(
        &world.stand_in("uv"),
        &["sync", "--project", project.to_str().unwrap(), "--locked"],
    );
    command.current_dir(world.home());
    let seen = world.run(command);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""));
    assert_eq!(
        built(&seen),
        [".venv/", ".venv/bin/", ".venv/bin/python", ".venv/bin/tool"]
    );
    let held = |path: &str| seen.state[path].0.clone();
    assert!(held("project/.venv/bin/tool") == worlds::Content::File(b"the entry point\n".to_vec()));
    // The program it made runs, and its call is written down as any stand-in's is.
    let python = project.join(".venv").join("bin").join("python");
    let seen = world.run(world.program_command(&python, &["-c", "import typer"]));
    assert_eq!((seen.code, seen.err.as_str()), (0, ""));
    assert_eq!(seen.calls["python"], "-c\timport typer\tNO_COLOR=\n");
}

#[test]
fn a_stand_in_builds_in_its_directory() {
    let world = building(
        "build-directory",
        "ci\tnode_modules/one/cli.js\tfile\tentry\n",
    );
    let seen = uv(&world, &["npm-cli.js", "ci"], &[]);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""));
    assert_eq!(
        built(&seen),
        [
            "node_modules/",
            "node_modules/one/",
            "node_modules/one/cli.js"
        ]
    );
}

#[test]
fn a_stand_in_builds_only_for_the_call_named() {
    let world = building("build-named", "npm-cli.js ci\tmade\tfile\tentry\n");
    assert_eq!(built(&uv(&world, &["--version"], &[])), [""; 0]);
    assert_eq!(built(&uv(&world, &["npm-cli.js", "ls"], &[])), [""; 0]);
    assert_eq!(built(&uv(&world, &["npm-cli.js", "ci"], &[])), ["made"]);
}

#[test]
fn a_stand_in_builds_after_its_hold() {
    let world = building(
        "build-late",
        "sync\tearly\tfile\tentry\nsync\tlast\tfile\tentry\tlate\n",
    );
    world.write("fake/uv.hold", "60");
    let mut command = world.program_command(&world.stand_in("uv"), &["sync"]);
    command.current_dir(world.root.join("project"));
    world.refuse_unless_isolated(&command);
    let mut child = command.spawn().unwrap();
    let began = std::time::Instant::now();
    while !world.root.join("work").join("uv.ready").exists() {
        assert!(began.elapsed().as_secs() < 30, "it never held");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let there = |name: &str| world.root.join("project").join(name).exists();
    let while_held = (there("early"), there("last"));
    world.write("work/stop", "");
    assert!(child.wait().unwrap().success());
    assert_eq!(while_held, (true, false));
    assert!(there("early") && there("last"));
}

/// The virtual environment's `python` is a link to the runtime, outside the generation.
#[cfg(unix)]
#[test]
fn a_stand_in_builds_a_link() {
    let world = building(
        "build-link",
        "sync\t.venv/bin/python\tlink\ttools/python/bin/python3.14\n",
    );
    let seen = uv(&world, &["sync"], &[]);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""));
    let link = world.root.join("project/.venv/bin/python");
    assert_eq!(
        link.read_link().unwrap(),
        world.root.join("tools/python/bin/python3.14")
    );
    // Where it leads is what a comparison sees, not only that a stand-in is there.
    assert!(
        seen.state["project/.venv/bin/python"].0
            == worlds::Content::Link("<ROOT>/tools/python/bin/python3.14".to_string())
    );
}

/// Whatever leads out of the world, by its name or by a link, makes nothing at all: not the
/// other lines of the same call either.
#[test]
fn a_stand_in_never_builds_outside_its_world() {
    let outside = Outside::new("build");
    let name = outside.root.file_name().unwrap().to_str().unwrap();
    let full = outside.root.join("made");
    let up = format!("../../{name}/made");
    let makes_nothing = |what: &str, build: &str, make: &dyn Fn(&World) -> Vec<String>| {
        let world = building(
            "build-outside",
            &format!("sync\tgood\tfile\tentry\n{build}"),
        );
        // The world's own check comes first and would refuse most of what follows. It is left
        // out here, after it has seen the world as it was: this is about what the stand-in,
        // the only program started, does by itself.
        let mut command = world.program_command(&world.stand_in("uv"), &["sync"]);
        command
            .args(make(&world))
            .current_dir(world.root.join("project"));
        let output = command.output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        outside.untouched();
        assert_eq!(output.status.code(), Some(97), "{what}: {said}");
        assert!(said.contains("nothing made"), "{what}: {said}");
        assert!(
            !world.root.join("project").join("good").exists(),
            "{what}: a line of the refused call was made"
        );
    };
    let nothing = |_: &World| Vec::new();
    makes_nothing(
        "a path through ..",
        &format!("sync\t{up}\tfile\tentry\n"),
        &nothing,
    );
    makes_nothing(
        "a full path",
        &format!("sync\t{}\tfile\tentry\n", full.display()),
        &nothing,
    );
    #[cfg(windows)]
    {
        makes_nothing(
            "the root of the drive",
            "sync\t\\made\tfile\tentry\n",
            &nothing,
        );
        makes_nothing(
            "a drive's own directory",
            "sync\tC:made\tfile\tentry\n",
            &nothing,
        );
    }
    makes_nothing("a project outside", "", &|_| {
        vec!["--project".to_string(), outside.root.display().to_string()]
    });
    makes_nothing("a project through ..", "", &|world| {
        let up = world.root.join("home").join("..").join("..").join(name);
        assert!(up.join("kept").exists(), "the path does lead there");
        vec!["--project".to_string(), up.display().to_string()]
    });
    makes_nothing("a project that is a link", "", &|world| {
        let link = world.root.join("led-out");
        link_directory(&link, &outside.root);
        vec!["--project".to_string(), link.display().to_string()]
    });
    makes_nothing(
        "a directory that is a link",
        "sync\tsub/made\tfile\tentry\n",
        &|world| {
            link_directory(&world.root.join("project").join("sub"), &outside.root);
            Vec::new()
        },
    );
    // Content from outside is not brought in either: it could be the machine's.
    makes_nothing(
        "content from outside",
        &format!("sync\tcopied\tfile\t../../{name}/kept\n"),
        &nothing,
    );
    #[cfg(unix)]
    {
        makes_nothing(
            "a link whose target is not there",
            "sync\tnew\tfile\tentry\n",
            &|world| {
                let link = world.root.join("project").join("new");
                std::os::unix::fs::symlink(&full, link).unwrap();
                Vec::new()
            },
        );
        makes_nothing(
            "a link to outside",
            &format!("sync\tout\tlink\t{up}\n"),
            &nothing,
        );
        makes_nothing(
            "a link to a full path",
            &format!("sync\tout\tlink\t{}\n", full.display()),
            &nothing,
        );
    }
    // What is there already is never written over: it could be a second name of another file.
    makes_nothing(
        "something there already",
        "sync\tthere\tfile\tentry\n",
        &|world| {
            std::fs::hard_link(
                outside.root.join("kept"),
                world.root.join("project").join("there"),
            )
            .unwrap();
            Vec::new()
        },
    );
}

/// The older `.tree`, a restore that leaves files behind, goes by the same rule: it used to
/// write through a link whose target was not there, and so make that target.
#[cfg(unix)]
#[test]
fn a_tree_is_not_made_through_a_link_to_what_is_not_there() {
    let outside = Outside::new("tree");
    let world = building("tree-dangling", "");
    world.write("fake/uv.tree", "good\tfile\t644\nled-out\tfile\t644\n");
    let project = world.root.join("project");
    std::os::unix::fs::symlink(outside.root.join("made"), project.join("led-out")).unwrap();
    // (Past the world's own check, as above.)
    let output = Command::new(world.stand_in("uv"))
        .args(["restore", "--target", project.to_str().unwrap()])
        .env_clear()
        .env("WSFAKE_DIR", world.root.join("fake"))
        .current_dir(&project)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    outside.untouched();
    let made = std::fs::read_to_string(world.root.join("fake/uv.made")).unwrap();
    assert!(
        made.contains("led-out\t(outside this world: not made)"),
        "{made}"
    );
    assert!(project.join("good").exists());
}

#[test]
fn a_stand_in_records_which_one_it_was() {
    let world = building("record-self", "");
    let runtime = std::fs::read_to_string(world.root.join("fake/which-python")).unwrap();
    let tripwire = world.stand_in("python3");
    let mut seen = Vec::new();
    for program in [Path::new(runtime.trim()), &tripwire] {
        let mut command = world.program_command(program, &["-V"]);
        command.env("WSFAKE_RECORD_SELF", "1");
        seen.push(world.run(command));
    }
    let last = |seen: &worlds::Seen, program: &Path| {
        let name = program.file_stem().unwrap().to_str().unwrap();
        seen.calls[name].lines().last().unwrap().to_string()
    };
    let shown =
        |program: &Path| format!("\tself={}", world.normalise(&program.display().to_string()));
    let runtime = Path::new(runtime.trim());
    assert!(last(&seen[0], runtime).ends_with(&shown(runtime)));
    assert!(last(&seen[1], &tripwire).ends_with(&shown(&tripwire)));
    assert_ne!(shown(runtime), shown(&tripwire));
}

/// The whole environment a stand-in was given is the world's, name by name, whatever this
/// process has: and the record of it holds nothing else.
#[test]
fn a_stand_in_records_what_it_was_given() {
    let name = "a_stand_in_records_what_it_was_given";
    if !again_with(name, &[(SENTINEL, SENTINEL_VALUE)]) {
        return;
    }
    let world = building("record-all", "sync\tmade/by-the-call\tfile\tentry\n");
    world.write("project/there/before", "");
    let seen = uv(
        &world,
        &["sync"],
        &[("WSFAKE_RECORD_ALL", "1"), ("GIVEN", "a\tb")],
    );
    assert_eq!((seen.code, seen.err.as_str()), (0, ""));
    let record = &seen.calls["uv (given)"];
    let (environment, directory) = record.split_once("-- in <ROOT>/project\n").unwrap();
    // As it was started: not what the call then made.
    assert_eq!(directory, "there/\nthere/before\n");
    let names: Vec<&str> = environment
        .strip_prefix("-- call 1\n")
        .unwrap()
        .lines()
        .map(|line| line.split_once('=').unwrap().0)
        .collect();
    let mut expected = vec![
        "EDITOR",
        "GIVEN",
        "HOME",
        "LOCALAPPDATA",
        "PATH",
        "PYTHONDONTWRITEBYTECODE",
        "PYTHONIOENCODING",
        "PYTHONUTF8",
        "TEMP",
        "TMP",
        "TMPDIR",
        "USERPROFILE",
        "WSFAKE_DIR",
        "WSFAKE_RECORD_ALL",
        "WSFAKE_RECORD_ENV",
        "WS_CONFIG_DIR",
        "WS_DEBUG_MANAGED_SETTINGS",
        "WS_NONINTERACTIVE",
        "WS_OUT",
        "WS_REPO",
        "WS_SHELL",
        "WS_STATE_DIR",
        "XDG_RUNTIME_DIR",
    ];
    if cfg!(windows) {
        expected.extend(["SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT"]);
    }
    let folded = |names: &[&str]| {
        let mut names: Vec<String> = names.iter().map(|name| name.to_uppercase()).collect();
        names.sort_unstable();
        names
    };
    assert_eq!(folded(&names), folded(&expected));
    assert!(environment.contains("GIVEN=a\\tb\n"), "a value is one line");
    // Nowhere in what the test sees, and in no file of the world.
    assert!(!format!("{seen:?}").contains(SENTINEL_VALUE));
    assert_eq!(files_with(&world, SENTINEL_VALUE), Vec::<PathBuf>::new());
}

/// The files of this world that hold `text`.
fn files_with(world: &World, text: &str) -> Vec<PathBuf> {
    // (The stand-ins by themselves are most of what is in a world.)
    let stand_in = std::fs::read(worlds::FAKE).unwrap();
    let mut found = Vec::new();
    let mut files = 0;
    let mut dirs = vec![world.root.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if kind.is_file() {
                files += 1;
                let held = std::fs::read(entry.path()).unwrap();
                let holds = |text: &[u8]| held.windows(text.len()).any(|part| part == text);
                if held != stand_in && holds(text.as_bytes()) {
                    found.push(entry.path());
                }
            }
        }
    }
    assert!(files > 20, "only {files} files were looked at");
    found
}

/// A name in a directory outside, which no record and no message may show.
const PRIVATE: &str = "private-name-7b31e0";

/// All that is under `dir`: each name, when it was changed, and what a file holds.
fn everything(dir: &Path) -> Vec<(PathBuf, std::time::SystemTime, Vec<u8>)> {
    let mut all = vec![(
        dir.to_path_buf(),
        dir.metadata().unwrap().modified().unwrap(),
        vec![],
    )];
    for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
        if entry.file_type().unwrap().is_dir() {
            all.extend(everything(&entry.path()));
        } else {
            let changed = entry.metadata().unwrap().modified().unwrap();
            all.push((entry.path(), changed, std::fs::read(entry.path()).unwrap()));
        }
    }
    all.sort_unstable();
    all
}

/// Say that `dir` was last read a day before now, for `was_listed` to tell.
#[cfg(unix)]
fn as_if_never_listed(dir: &Path) {
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
    let times = std::fs::FileTimes::new().set_accessed(then);
    std::fs::File::open(dir).unwrap().set_times(times).unwrap();
}

/// Whether `dir` has been listed since `as_if_never_listed`.
#[cfg(unix)]
fn was_listed(dir: &Path) -> bool {
    let read = dir.metadata().unwrap().accessed().unwrap();
    read.elapsed().is_ok_and(|ago| ago.as_secs() < 24 * 3600)
}

/// What the check itself goes by (`fake`) is read only where it is the world's own: through a
/// link that leads out it would list, and say, what is there.
#[test]
fn what_the_check_reads_is_in_the_world() {
    let outside = Outside::new("told");
    std::fs::write(outside.root.join(format!("{PRIVATE}.pick")), "").unwrap();
    std::fs::write(
        outside.root.join("rules"),
        format!("{PRIVATE}\t/{PRIVATE}\t0\n"),
    )
    .unwrap();
    let before = everything(&outside.root);
    let world = World::provisioning("prov-told", "a", &|_| {});
    let command = world.command("zsh", &["tool-env"]);
    let fake = world.root.join("fake");
    #[cfg(unix)]
    {
        let rules = fake.join("mise.rules");
        std::fs::remove_file(&rules).unwrap();
        std::os::unix::fs::symlink(outside.root.join("rules"), &rules).unwrap();
        let because = "fake/mise.rules leads out of the world";
        let said = refused("the rules", because, || {
            world.refuse_unless_isolated(&command);
        });
        assert!(!said.contains(PRIVATE), "{said}");
    }
    std::fs::rename(&fake, world.root.join("fake-before")).unwrap();
    link_directory(&fake, &outside.root);
    let said = refused("the directory", "fake leads out of the world", || {
        world.refuse_unless_isolated(&command);
    });
    assert!(!said.contains(PRIVATE), "{said}");
    assert_eq!(everything(&outside.root), before);
}

/// Where a stand-in would list a directory outside its world for the record of what it was
/// given, it looks at the place first: it lists nothing, writes nothing down and says so. So
/// too when it has nothing to build, or nothing for this call.
#[test]
fn a_stand_in_never_lists_outside_its_world() {
    let outside = Outside::new("listed");
    let below = outside.root.join(PRIVATE);
    std::fs::create_dir(&below).unwrap();
    std::fs::write(below.join(format!("{PRIVATE}.txt")), "").unwrap();
    let before = everything(&outside.root);
    let name = outside.root.file_name().unwrap();
    // The control: that a directory was listed can be told here. (Not on Windows, nor where a
    // file system keeps no access times: there only what is said and written down is looked
    // at.)
    #[cfg(unix)]
    let can_tell = {
        as_if_never_listed(&outside.root);
        let never = !was_listed(&outside.root);
        everything(&outside.root);
        never && was_listed(&outside.root)
    };
    #[cfg(unix)]
    if !can_tell {
        let why = "no access times in the temporary directory: whether a directory was listed";
        assert!(std::env::var_os("CI").is_none(), "{why} must be told in CI");
        eprintln!("skipped: {why}");
    }

    let project = |at: &Path| vec!["--project".to_string(), at.display().to_string()];
    type Way<'a> = (&'a str, &'a dyn Fn(&World, &mut Command));
    let ways: [Way; 4] = [
        ("a project outside", &|_, command| {
            command.args(project(&outside.root));
        }),
        ("a project through ..", &|world, command| {
            let up = world.root.join("home").join("..").join("..").join(name);
            assert!(up.join(PRIVATE).exists(), "the path does lead there");
            command.args(project(&up));
        }),
        ("a project that is a link", &|world, command| {
            let link = world.root.join("led-out");
            link_directory(&link, &outside.root);
            command.args(project(&link));
        }),
        ("started outside", &|_, command| {
            command.current_dir(&outside.root);
        }),
    ];
    let builds = [
        ("nothing to build", None),
        ("nothing for this call", Some("other\tmade\tfile\tentry\n")),
        ("something for this call", Some("sync\tmade\tfile\tentry\n")),
    ];
    let mut wrong = Vec::new();
    for (what, way) in ways {
        for (which, build) in builds {
            let world = building("list-outside", build.unwrap_or_default());
            if build.is_none() {
                std::fs::remove_file(world.root.join("fake/uv.build")).unwrap();
            }
            // (Past the world's own check, as above: this is what the stand-in does by itself.)
            let mut command = world.program_command(&world.stand_in("uv"), &["sync"]);
            command
                .env("WSFAKE_RECORD_ALL", "1")
                .current_dir(world.root.join("project"));
            way(&world, &mut command);
            #[cfg(unix)]
            as_if_never_listed(&outside.root);
            let output = command.output().unwrap();
            #[cfg(unix)]
            let listed = can_tell && was_listed(&outside.root);
            #[cfg(not(unix))]
            let listed = false;
            let said = String::from_utf8_lossy(&output.stderr);
            let shown = String::from_utf8_lossy(&output.stdout).contains(PRIVATE);
            for (held, claim) in [
                (!listed, "nothing outside is listed"),
                (output.status.code() == Some(97), "it is refused"),
                (said.contains("not inside this world"), "it says why"),
                (!shown && !said.contains(PRIVATE), "no name is said"),
                (
                    !world.root.join("fake/uv.seen").exists(),
                    "no record is made",
                ),
                (
                    files_with(&world, PRIVATE).is_empty(),
                    "no name is written down",
                ),
                (
                    everything(&outside.root) == before,
                    "nothing outside is changed",
                ),
            ] {
                if !held {
                    wrong.push(format!("{what}, {which}: not so: {claim}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // What is recorded in the world is what it was: another project than the directory it was
    // started in, one that is not there yet, and one with a link in it, which is named and not
    // followed.
    let world = building("list-inside", "");
    world.write("elsewhere/there/file", "");
    let mut asked = [
        ("elsewhere", ""),
        ("not-made-yet", ""),
        ("project", "led-out\n"),
    ]
    .map(|(at, link)| {
        let at = world.root.join(at);
        let args = ["sync", "--project", at.to_str().unwrap()];
        let mut command = world.program_command(&world.stand_in("uv"), &args);
        command.env("WSFAKE_RECORD_ALL", "1");
        (command, at, link)
    });
    link_directory(&world.root.join("project/led-out"), &outside.root);
    for (nth, (command, at, link)) in asked.iter_mut().enumerate() {
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let record = std::fs::read_to_string(world.root.join("fake/uv.seen")).unwrap();
        let of_this = record
            .split_once(&format!("-- call {}\n", nth + 1))
            .unwrap()
            .1;
        let place = format!("-- in {}\n", at.display()).replace('\\', "/");
        let expected = if nth == 0 {
            "there/\nthere/file\n"
        } else {
            *link
        };
        assert_eq!(of_this.split_once(&place).unwrap().1, expected);
    }
    assert_eq!(files_with(&world, PRIVATE), Vec::<PathBuf>::new());
    assert_eq!(everything(&outside.root), before);
}

/// Where a program is given this process's environment, a stand-in does not write all of it
/// down: the world refuses the start, and so does the stand-in by itself.
#[test]
fn an_inherited_environment_is_never_recorded_whole() {
    let name = "an_inherited_environment_is_never_recorded_whole";
    if !again_with(name, &[(SENTINEL, SENTINEL_VALUE)]) {
        return;
    }
    let world = World::build("record-inherited", "a", &|_| {});
    let uv = world.stand_in("uv");
    refused("in a world of another kind", "it would inherit", || {
        let mut command = world.command("zsh", &["status"]);
        command.env("WSFAKE_RECORD_ALL", "1");
        world.refuse_unless_isolated(&command);
    });
    // (Given the sentinel and nothing else of this machine's, should it not refuse.)
    let platform = worlds::provision::PLATFORM.iter();
    let output = Command::new(&uv)
        .env_clear()
        .envs(platform.filter_map(|name| Some((name, std::env::var_os(name)?))))
        .env(SENTINEL, SENTINEL_VALUE)
        .env("WSFAKE_DIR", world.root.join("fake"))
        .env("WSFAKE_RECORD_ALL", "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(97));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("not written down") && !said.contains(SENTINEL_VALUE),
        "{said}"
    );
    assert!(!world.root.join("fake").join("uv.seen").exists());
}
