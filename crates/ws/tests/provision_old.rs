//! Phase 3, stage 3.0: the provisioning scripts of today (`scripts/tool-env.py`,
//! `scripts/lib/claude-settings-merge.sh`), run whole in a closed world, so that a later stage
//! can hold their replacements to them. This shows that the world is close enough to a host
//! for such a comparison to mean something.
//!
//! **An exit status proves nothing here.** The merge ends with 0 when it has no jq, when a
//! layer is missing, when the live file is damaged and when it cannot write
//! (`the_old_merge_says_success_when_it_did_nothing`). So every case first shows that the work
//! was done, by what is in the files afterwards and by what was started.
//!
//! **`legacy_defects` holds what is wrong with the scripts**, written down as it is. None of it
//! is a requirement: the design says for each what `ws` does instead, and there the
//! replacement is to differ.
//!
//! The scripts are real, and so are the interpreter that runs each and, for the merge, jq and
//! the system's own utilities, each admitted by name and listed in the test. mise, uv, node,
//! npm and the Python that is built are stand-ins.

#[path = "support/worlds.rs"]
mod worlds;

use std::path::MAIN_SEPARATOR_STR;

use worlds::provision::old_python;
use worlds::{Content, Seen, World};

/// The entry point of each language server command, under `node_modules`.
const SERVERS: [(&str, &str); 10] = [
    ("bash-language-server", "bash-language-server/out/cli.js"),
    ("tsc", "typescript/bin/tsc"),
    ("tsserver", "typescript/bin/tsserver"),
    (
        "typescript-language-server",
        "typescript-language-server/lib/cli.mjs",
    ),
    (
        "vscode-css-language-server",
        "vscode-langservers-extracted/bin/vscode-css-language-server",
    ),
    (
        "vscode-eslint-language-server",
        "vscode-langservers-extracted/bin/vscode-eslint-language-server",
    ),
    (
        "vscode-html-language-server",
        "vscode-langservers-extracted/bin/vscode-html-language-server",
    ),
    (
        "vscode-json-language-server",
        "vscode-langservers-extracted/bin/vscode-json-language-server",
    ),
    (
        "vscode-markdown-language-server",
        "vscode-langservers-extracted/bin/vscode-markdown-language-server",
    ),
    (
        "yaml-language-server",
        "yaml-language-server/bin/yaml-language-server",
    ),
];

/// Where things are on this system, under the world's root. (The generations are numbered in
/// the order of their paths, which is not the same on both.)
struct Places {
    python_root: &'static str,
    python: &'static str,
    servers_root: &'static str,
    servers: &'static str,
    bin: &'static str,
    node: &'static str,
    npm: &'static str,
    /// Of a virtual environment: its programs, and what ends a program's name.
    scripts: &'static str,
    exe: &'static str,
    /// What ends a launcher's name.
    launcher: &'static str,
}

const HERE: Places = if cfg!(windows) {
    Places {
        python_root: "local/workstation/python-env",
        python: "local/workstation/python-env/<KEY 1>",
        servers_root: "local/workstation/workstation-lsp",
        servers: "local/workstation/workstation-lsp/<KEY 2>",
        bin: "local/workstation/bin",
        node: "tools/node/node.exe",
        npm: "tools/node/node_modules/npm/bin/npm-cli.js",
        scripts: ".venv/Scripts",
        exe: ".exe",
        launcher: ".cmd",
    }
} else {
    Places {
        python_root: "home/.local/share/workstation-python",
        python: "home/.local/share/workstation-python/<KEY 2>",
        servers_root: "home/.local/share/workstation-lsp",
        servers: "home/.local/share/workstation-lsp/<KEY 1>",
        bin: "home/.local/bin",
        node: "tools/node/bin/node",
        npm: "tools/node/bin/../lib/node_modules/npm/bin/npm-cli.js",
        scripts: ".venv/bin",
        exe: "",
        launcher: "",
    }
};

/// `path` under the world's root as a program here prints it.
fn at(path: &str) -> String {
    format!("<ROOT>/{path}").replace('/', MAIN_SEPARATOR_STR)
}

/// A world in which uv and npm leave what the script then looks for.
fn environments(case: &str, side: &str) -> World {
    World::provisioning(case, side, &|world| {
        world.write("fake/entry", "an entry point\n");
        let scripts = HERE.scripts;
        let exe = HERE.exe;
        world.write(
            "fake/uv.build",
            &format!(
                "sync --locked\t{scripts}/python{exe}\texe\t\n\
                 sync --locked\t{scripts}/textual{exe}\tfile\tentry\n\
                 sync --locked\t{scripts}/typer{exe}\tfile\tentry\n"
            ),
        );
        let servers: String = SERVERS
            .iter()
            .map(|(_, path)| format!("npm-cli.js ci\tnode_modules/{path}\tfile\tentry\n"))
            .collect();
        world.write("fake/node.build", &servers);
        world.write(
            "env",
            "WSFAKE_RECORD_ALL=1\nWSFAKE_RECORD_CWD=1\nWSFAKE_RECORD_SELF=1\n\
             WSFAKE_RECORD_ENV=UV_PROJECT_ENVIRONMENT,UV_PYTHON_DOWNLOADS\n",
        );
    })
}

/// One recorded call: its arguments, then what else was asked for.
struct Call {
    args: Vec<String>,
    environment: String,
    downloads: String,
    cwd: String,
    this: String,
}

fn calls(seen: &Seen, name: &str) -> Vec<Call> {
    seen.calls
        .get(name)
        .map(String::as_str)
        .unwrap_or_default()
        .lines()
        .map(|line| {
            let mut fields: Vec<&str> = line.split('\t').collect();
            let mut last = |prefix: &str| {
                let field = fields.pop().unwrap();
                field
                    .strip_prefix(prefix)
                    .unwrap_or_else(|| panic!("{line}"))
                    .to_string()
            };
            let this = last("self=");
            let cwd = last("cwd=");
            let downloads = last("UV_PYTHON_DOWNLOADS=");
            let environment = last("UV_PROJECT_ENVIRONMENT=");
            Call {
                args: fields.iter().map(|field| field.to_string()).collect(),
                environment,
                downloads,
                cwd,
                this,
            }
        })
        .collect()
}

fn args(calls: &[Call]) -> Vec<Vec<&str>> {
    calls
        .iter()
        .map(|call| call.args.iter().map(String::as_str).collect())
        .collect()
}

fn text(seen: &Seen, path: &str) -> String {
    match seen.state.get(path) {
        Some((Content::File(bytes), _)) => String::from_utf8(bytes.clone()).unwrap(),
        other => panic!("{path} is {other:?}"),
    }
}

/// The names directly in a directory, a directory's ending in `/`.
fn names<'a>(seen: &'a Seen, dir: &str) -> Vec<&'a str> {
    seen.state
        .keys()
        .filter_map(|path| path.strip_prefix(dir)?.strip_prefix('/'))
        .filter(|name| !name.is_empty() && !name.trim_end_matches('/').contains('/'))
        .collect()
}

/// A launcher that starts `words` with whatever it is given.
fn launcher(words: &[String]) -> String {
    if cfg!(windows) {
        let quoted: Vec<String> = words.iter().map(|word| format!("\"{word}\"")).collect();
        format!("@echo off\r\n{} %*\r\n", quoted.join(" "))
    } else {
        format!("#!/bin/sh\nexec {} \"$@\"\n", words.join(" "))
    }
}

/// Every launcher there is and what it starts, by its path under the root.
fn launchers() -> Vec<(String, String)> {
    let Places {
        bin,
        launcher: ends,
        exe,
        scripts,
        python,
        servers,
        node,
        ..
    } = HERE;
    let of_python = [
        ("textual", "textual"),
        ("typer", "typer"),
        ("wpy", "python"),
    ];
    let mut all: Vec<(String, String)> = of_python
        .iter()
        .map(|(name, starts)| {
            (
                format!("{bin}/{name}{ends}"),
                launcher(&[at(&format!("{python}/{scripts}/{starts}{exe}"))]),
            )
        })
        .collect();
    let beside = node.rsplit_once('/').unwrap().0;
    all.extend(SERVERS.iter().map(|(name, path)| {
        (
            format!("{beside}/{name}{ends}"),
            launcher(&[at(node), at(&format!("{servers}/node_modules/{path}"))]),
        )
    }));
    all
}

/// The old sync in this world, and the proof that it did the whole of its work: every file it
/// is there to leave has the content it must have.
fn synced(world: &World, python: &std::path::Path) -> Seen {
    let seen = world.old_script(python, "tool-env.py", &[]).without_keys();
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{}", seen.out);
    assert_eq!(
        seen.out,
        format!(
            "python: locked environment ready at {}\nlsp: locked environment ready at {}\n",
            at(HERE.python),
            at(HERE.servers)
        )
    );
    for (root, generation) in [
        (HERE.python_root, HERE.python),
        (HERE.servers_root, HERE.servers),
    ] {
        let key = generation.rsplit_once('/').unwrap().1;
        assert_eq!(
            text(&seen, &format!("{root}/current.json")),
            format!("{{\"key\": \"{key}\", \"generation\": \"{key}\"}}\n")
        );
        assert_eq!(
            text(&seen, &format!("{generation}/.complete")),
            format!("{key}\n")
        );
    }
    for (path, starts) in launchers() {
        assert_eq!(text(&seen, &path), starts, "{path}");
        let mode = seen.state[&path].1;
        assert_eq!(mode, if cfg!(windows) { 0 } else { 0o755 }, "{path}");
    }
    // The one real program was the interpreter the test names.
    assert_eq!(
        world.admitted(),
        [("(interpreter)".to_string(), python.canonicalize().unwrap())]
    );
    seen
}

#[test]
fn the_old_sync_publishes_both_environments() {
    let Some(python) = old_python() else {
        return;
    };
    let world = environments("old-sync", "a");
    let seen = synced(&world, &python);

    // One generation in each root, and nothing else but the record and the lock.
    for (root, generation) in [
        (HERE.python_root, HERE.python),
        (HERE.servers_root, HERE.servers),
    ] {
        let key = generation.rsplit_once('/').unwrap().1;
        assert_eq!(
            names(&seen, root),
            [".install.lock", &format!("{key}/"), "current.json"]
        );
    }
    // Exactly the 13 launchers, where a person finds them and beside node.
    let beside = HERE.node.rsplit_once('/').unwrap().0;
    let mut there: Vec<String> = Vec::new();
    for dir in [HERE.bin, beside] {
        there.extend(names(&seen, dir).iter().map(|name| format!("{dir}/{name}")));
    }
    let mut expected: Vec<String> = launchers().into_iter().map(|(path, _)| path).collect();
    assert_eq!(expected.len(), 13);
    expected.push(HERE.node.to_string());
    expected.sort_unstable();
    there.sort_unstable();
    assert_eq!(there, expected);
    // The inputs are the checkout's, byte for byte.
    for (generation, kind, file) in [
        (HERE.python, "python", "pyproject.toml"),
        (HERE.python, "python", "uv.lock"),
        (HERE.servers, "lsp", "package.json"),
        (HERE.servers, "lsp", "package-lock.json"),
    ] {
        let given = &seen.state[&format!("home/.config/mise/environments/{kind}/{file}")].0;
        assert!(
            seen.state[&format!("{generation}/{file}")].0 == *given,
            "{file}"
        );
    }

    // What was started, in its words, its directory and what it was told.
    let home = at("home");
    let mise = calls(&seen, "mise");
    assert_eq!(
        args(&mise),
        [
            // (In one order: `without_keys`.)
            vec!["-C", &home, "which", "node"],
            vec!["-C", &home, "which", "python"],
            vec!["-C", &home, "which", "uv"],
            vec!["-C", &home, "reshim"],
        ]
    );
    let runtime = if cfg!(windows) {
        "tools/python/python.exe"
    } else {
        "tools/python/bin/python3.14"
    };
    let uv = calls(&seen, "uv");
    assert_eq!(
        args(&uv),
        [[
            "sync",
            "--locked",
            "--no-dev",
            "--python",
            &at(runtime),
            "--project",
            &at(HERE.python),
        ]]
    );
    assert_eq!(uv[0].environment, at(&format!("{}/.venv", HERE.python)));
    assert_eq!(uv[0].downloads, "never");
    let node = calls(&seen, "node");
    let tsls = at(&format!(
        "{}/node_modules/typescript-language-server/lib/cli.mjs",
        HERE.servers
    ));
    let tsc = at(&format!("{}/node_modules/typescript/bin/tsc", HERE.servers));
    assert_eq!(
        args(&node),
        [
            vec![
                &*at(HERE.npm),
                "ci",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund"
            ],
            vec![&*tsls, "--version"],
            vec![&*tsc, "--version"],
        ]
    );
    assert_eq!(node[0].cwd, at(HERE.servers));
    assert!(node.iter().all(|call| call.this == at(HERE.node)));
    // The check asked the Python that was just built, not the runtime.
    let built = calls(&seen, "python");
    assert_eq!(built.len(), 1);
    assert_eq!(
        built[0].this,
        at(&format!(
            "{}/{}/python{}",
            HERE.python, HERE.scripts, HERE.exe
        ))
    );
    assert_eq!(built[0].args[0], "-c");
    assert!(built[0].args[1].starts_with("import textual, textual_dev, "));
}

/// What uv and node are given is the world's environment and what the script adds to it:
/// nothing of this machine's comes through the real interpreter in between.
#[test]
fn the_old_sync_hands_on_nothing_of_this_machine() {
    let Some(python) = old_python() else {
        return;
    };
    let world = environments("old-sync-given", "a");
    let seen = synced(&world, &python);
    // Of every call: the names it was given.
    let given = |name: &str| -> Vec<Vec<String>> {
        seen.calls[&format!("{name} (given)")]
            .split("-- call ")
            .skip(1)
            .map(|call| {
                let mut names: Vec<String> = call
                    .lines()
                    .take_while(|line| !line.starts_with("-- in "))
                    .filter_map(|line| line.split_once('='))
                    .map(|(name, _)| name.to_uppercase())
                    // Python itself sets this one for a C locale (PEP 538).
                    .filter(|name| name != "LC_CTYPE")
                    .collect();
                names.sort_unstable();
                names
            })
            .collect()
    };
    let mut world_gives: Vec<String> = world
        .program_command(&world.stand_in("uv"), &[])
        .get_envs()
        .filter(|(_, value)| value.is_some())
        .map(|(name, _)| name.to_string_lossy().to_uppercase())
        .collect();
    world_gives.sort_unstable();
    assert!(world_gives.len() < 40, "{world_gives:?}");
    assert_eq!(given("mise"), vec![world_gives.clone(); 4]);
    assert_eq!(given("node"), vec![world_gives.clone(); 3]);
    assert_eq!(given("python"), vec![world_gives.clone(); 1]);
    world_gives.extend(["UV_PROJECT_ENVIRONMENT", "UV_PYTHON_DOWNLOADS"].map(String::from));
    world_gives.sort_unstable();
    assert_eq!(given("uv"), [world_gives]);
}

/// A second sync finds the work done: it builds nothing, asks both environments again whether
/// they work, and leaves every file as it was.
#[test]
fn a_second_old_sync_builds_nothing() {
    let Some(python) = old_python() else {
        return;
    };
    let world = environments("old-sync-again", "a");
    let first = synced(&world, &python);
    let second = synced(&world, &python);
    let asked = |seen: &Seen, name: &str| args(&calls(seen, name)).len();
    assert_eq!((asked(&first, "uv"), asked(&second, "uv")), (1, 1));
    assert_eq!((asked(&first, "node"), asked(&second, "node")), (3, 5));
    assert_eq!((asked(&first, "python"), asked(&second, "python")), (1, 2));
    // (On Windows the script writes a byte into the lock file at every run.)
    let left = |seen: &Seen| {
        let mut state = seen.state.clone();
        state.retain(|path, _| !path.ends_with(".install.lock"));
        state
    };
    assert!(left(&first) == left(&second));
}

/// Two correct runs in two worlds agree once the names of the generations are set aside, and a
/// difference in one built file is still seen: a comparison like this can carry a later one.
#[test]
fn two_worlds_agree_on_the_old_sync_and_show_a_difference() {
    let Some(python) = old_python() else {
        return;
    };
    let run = |side: &str, entry: &str| {
        let world = environments("old-sync-two", side);
        world.write("fake/entry", entry);
        synced(&world, &python)
    };
    let a = run("a", "an entry point\n");
    let b = run("b", "an entry point\n");
    assert_eq!(worlds::differences("a", &a, "b", &b), [""; 0]);
    let c = run("c", "another entry point\n");
    let found = worlds::differences("a", &a, "c", &c);
    // The ten servers and the two programs of the Python environment.
    assert_eq!(found.len(), 12, "{found:?}");
    assert!(found.iter().all(|one| one.contains("another entry point")));
}

#[cfg(unix)]
mod merge {
    use super::*;
    use serde_json::{Value, json};
    use std::path::Path;

    /// The programs the merge uses, and bash.
    const UTILITIES: [&str; 7] = ["chmod", "dirname", "jq", "mkdir", "mktemp", "mv", "rm"];
    const LIVE: &str = "home/.claude/settings.json";
    pub const MERGED: &str = "claude-settings-merge.sh: merged seed + live + enforced -> \
                              <ROOT>/home/.claude/settings.json\n";

    /// A world with a live settings file, and in the checkout's two layers a key of the test's
    /// own each (`from-seed`, `from-enforced`), so that it can be told which were merged.
    pub fn settings(case: &str, live: Option<&str>) -> World {
        World::provisioning(case, "a", &|world| {
            for layer in ["seed", "enforced"] {
                let path = format!("home/.config/mise/dotfiles/claude/settings.{layer}.json");
                let mut held: Value = read(world, &path);
                held[format!("from-{layer}")] = json!(true);
                world.write(&path, &held.to_string());
            }
            if let Some(live) = live {
                world.write(LIVE, live);
            }
        })
    }

    pub fn read(world: &World, path: &str) -> Value {
        serde_json::from_slice(&std::fs::read(world.root.join(path)).unwrap()).unwrap()
    }

    pub fn layer(world: &World, layer: &str) -> Value {
        read(
            world,
            &format!("home/.config/mise/dotfiles/claude/settings.{layer}.json"),
        )
    }

    pub fn run(world: &World) -> Seen {
        for tool in UTILITIES {
            if !world.root.join("bin").join(tool).exists() {
                world.real(tool);
            }
        }
        world.old_script(
            Path::new("/usr/bin/bash"),
            "lib/claude-settings-merge.sh",
            &[],
        )
    }

    /// The merge in this world, and the proof that it took place: the file is new, holds one
    /// document with the seed layer's key in it, is the person's alone, and nothing is left
    /// beside it. What it says and its exit status come second.
    pub fn merged(world: &World) -> Value {
        let before = std::fs::read(world.root.join(LIVE)).ok();
        let seen = run(world);
        let Some((Content::File(after), mode)) = seen.state.get(LIVE) else {
            panic!("no settings file: {}{}", seen.out, seen.err);
        };
        assert!(
            before.as_ref() != Some(after),
            "nothing was written: {}",
            seen.err
        );
        assert_eq!(*mode, 0o600);
        let result: Value = serde_json::from_slice(after).expect("one JSON document");
        assert_eq!(result["from-seed"], true, "the seed layer was not merged");
        assert_eq!(names(&seen, "home/.claude"), ["settings.json"]);
        assert_eq!(
            (seen.code, seen.out.as_str(), seen.err.as_str()),
            (0, MERGED, "")
        );
        let mut admitted: Vec<String> =
            world.admitted().into_iter().map(|(name, _)| name).collect();
        admitted.sort_unstable();
        let mut expected = vec!["(interpreter)"];
        expected.extend(UTILITIES);
        assert_eq!(admitted, expected);
        result
    }

    /// The whole result, not a part of it: each layer where it must win, and the person's.
    #[test]
    fn the_old_merge_puts_the_three_layers_together() {
        let theirs =
            json!({"matcher": "Made-up", "hooks": [{"type": "command", "command": "other-tool"}]});
        let live = json!({
            "model": "made-up-model",
            "theme": "made-up-theme",
            "mine": {"kept": [1, 2]},
            "hooks": {"PreToolUse": [theirs], "Stop": [theirs]},
        });
        let world = settings("old-merge", Some(&live.to_string()));
        let (seed, enforced) = (layer(&world, "seed"), layer(&world, "enforced"));
        // The case is one: each key is in the layers it is about.
        assert!(seed["model"].is_string() && enforced["theme"].is_string());
        let ours = enforced["hooks"]["PreToolUse"].as_array().unwrap().clone();
        assert!(!ours.is_empty() && enforced["hooks"]["Stop"].is_null());

        let mut expected = enforced.clone();
        for (key, value) in seed.as_object().unwrap() {
            if expected[key].is_null() {
                expected[key] = value.clone();
            }
        }
        expected["model"] = json!("made-up-model");
        expected["mine"] = json!({"kept": [1, 2]});
        expected["hooks"]["Stop"] = json!([theirs]);
        expected["hooks"]["PreToolUse"] = ours.into_iter().chain([theirs.clone()]).collect();
        assert!(
            merged(&world) == expected,
            "the result is not the three layers"
        );
    }

    /// Without a file of the person's: the two layers.
    #[test]
    fn the_old_merge_begins_a_file() {
        let world = settings("old-merge-first", None);
        let result = merged(&world);
        assert_eq!(result["from-enforced"], true);
        assert_eq!(result["model"], layer(&world, "seed")["model"]);
        assert!(result["permissions"] == layer(&world, "enforced")["permissions"]);
    }

    /// Why no case here goes by the exit status: 0, and nothing was done.
    #[test]
    fn the_old_merge_says_success_when_it_did_nothing() {
        for (what, live, said) in [
            ("no-jq", "{\"mine\": 1}\n", "jq not found on PATH"),
            ("damaged", "{\"mine\": \n", "is not valid JSON"),
            ("no-layer", "{\"mine\": 1}\n", "settings.enforced.json"),
        ] {
            let world = settings(&format!("old-merge-{what}"), Some(live));
            let enforced = "home/.config/mise/dotfiles/claude/settings.enforced.json";
            if what == "no-layer" {
                std::fs::remove_file(world.root.join(enforced)).unwrap();
            }
            let seen = if what == "no-jq" {
                for tool in UTILITIES.iter().filter(|tool| **tool != "jq") {
                    world.real(tool);
                }
                world.old_script(
                    Path::new("/usr/bin/bash"),
                    "lib/claude-settings-merge.sh",
                    &[],
                )
            } else {
                run(&world)
            };
            assert_eq!((seen.code, seen.out.as_str()), (0, ""), "{what}");
            assert!(seen.err.contains(said), "{what}: {}", seen.err);
            assert_eq!(text(&seen, LIVE), live, "{what}: the file was changed");
        }
        // And where it cannot write: a file is where the directory would be.
        let world = settings("old-merge-no-place", None);
        world.write("home/.claude", "a file\n");
        let seen = run(&world);
        assert_eq!((seen.code, seen.out.as_str()), (0, ""));
        assert!(seen.err.contains("could not create"), "{}", seen.err);
        assert_eq!(text(&seen, "home/.claude"), "a file\n");
    }
}

/// Faults of today's scripts, each written down as it is. **None is a requirement.** The
/// number is the problem's in the design (`2026-12-22-ws-phase3-design.md`, section 3), and
/// each says what the replacement does instead. A replacement that did what one of these
/// tests shows would be wrong.
mod legacy_defects {
    use super::*;

    /// Problem 17: whatever stands at a launcher's place is replaced without a word, another
    /// tool's program too. `ws` leaves what is not its own and says so (5.5).
    #[test]
    fn the_old_sync_replaces_another_tools_file() {
        let Some(python) = old_python() else {
            return;
        };
        let world = environments("defect-17", "a");
        let place = format!("{}/typer{}", HERE.bin, HERE.launcher);
        let beside = format!("{}/another-tool", HERE.bin);
        world.write(&place, "another tool's program\n");
        world.write(&beside, "another tool's program\n");
        // `synced` holds every launcher to what the script writes, this one with them, and what
        // the script prints to its two ordinary lines: not a word about it.
        let seen = synced(&world, &python);
        assert!(!text(&seen, &place).contains("another tool's"));
        // The control: what is at no launcher's place stays.
        assert_eq!(text(&seen, &beside), "another tool's program\n");
        let kept = seen.state.iter().filter(|(_, (content, _))| {
            matches!(content, Content::File(bytes) if bytes == b"another tool's program\n")
        });
        assert_eq!(kept.count(), 1, "a copy of what was replaced was kept");
    }

    /// Problem 1: a live file of two documents is "merged" without the enforced layer, and
    /// said to be merged with it. `ws` leaves a file that is not one document as it is and
    /// fails (6.2).
    #[cfg(unix)]
    #[test]
    fn the_old_merge_leaves_out_the_enforced_layer_for_two_documents() {
        // The control: the same keys in one document get all three layers.
        let one = merge::merged(&merge::settings("defect-1-one", Some("{\"mine\": 1}")));
        assert_eq!(
            (&one["mine"], &one["from-enforced"]),
            (&1.into(), &true.into())
        );
        assert!(one["hooks"].is_object());
        // `merged` holds this one to having been written, with the seed layer in it.
        let two = merge::merged(&merge::settings("defect-1-two", Some("{}{\"mine\": 1}")));
        assert_eq!(two["mine"], 1);
        for enforced in ["from-enforced", "hooks", "permissions", "statusLine"] {
            assert!(two.get(enforced).is_none(), "{enforced} is there");
        }
    }

    /// Problem 7: a permission rule of the person's goes at every merge, unsaid. `ws` keeps it
    /// (6.5).
    #[cfg(unix)]
    #[test]
    fn the_old_merge_removes_a_personal_rule_without_a_word() {
        let personal = "Made-up-tool(of the person:*)";
        let live = serde_json::json!({
            "mine": 1,
            "permissions": {"allow": [personal], "defaultMode": "made-up"},
        });
        let world = merge::settings("defect-7", Some(&live.to_string()));
        // `merged` holds the script to its one ordinary line: nothing about a rule.
        let result = merge::merged(&world);
        let enforced = merge::layer(&world, "enforced");
        let rules = result["permissions"]["allow"].as_array().unwrap();
        assert!(!rules.is_empty() && !rules.iter().any(|rule| rule == personal));
        assert!(result["permissions"]["allow"] == enforced["permissions"]["allow"]);
        // Only that: what else the person had is there, in the same object too.
        assert_eq!(result["mine"], 1);
        assert_eq!(result["permissions"]["defaultMode"], "made-up");
    }

    /// Problem 14: of a name written twice, one value is dropped, unsaid. `ws` leaves such a
    /// file as it is and fails (6.2).
    #[cfg(unix)]
    #[test]
    fn the_old_merge_drops_one_of_two_equal_names() {
        let live = "{\"twice\": \"first\", \"mine\": 1, \"twice\": \"second\"}";
        let world = merge::settings("defect-14", Some(live));
        let result = merge::merged(&world);
        assert_eq!(
            (&result["twice"], &result["mine"]),
            (&"second".into(), &1.into())
        );
        assert_eq!(result["from-enforced"], true);
        let left = std::fs::read_to_string(world.root.join("home/.claude/settings.json")).unwrap();
        assert_eq!(left.matches("\"twice\"").count(), 1);
        assert!(!left.contains("first"));
    }
}
