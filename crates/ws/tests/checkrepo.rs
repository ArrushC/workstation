//! `ws check-repo`: a tree this binary can operate passes, in both the form the repository
//! has today (hooks and wrappers call the Python) and the form it is heading for (they call
//! the binary); a tree that breaks one contract fails with that contract named; and the real
//! checkout passes, with and without a pin. Then `ws activate`, the pointer.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WS: &str = env!("CARGO_BIN_EXE_ws");

struct Tree {
    dir: PathBuf,
}

impl Tree {
    fn empty(name: &str) -> Tree {
        let dir = std::env::temp_dir().join(format!("ws-checkrepo-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Tree { dir }
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        // A task script is one mise runs only when it is executable.
        #[cfg(unix)]
        if rel.starts_with("tasks/") {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.dir.join(rel)).unwrap()
    }

    fn replace(&self, rel: &str, from: &str, to: &str) {
        let text = self.read(rel);
        assert!(text.contains(from), "{rel} has no {from:?}");
        self.write(rel, &text.replacen(from, to, 1));
    }

    fn remove(&self, rel: &str) {
        std::fs::remove_file(self.dir.join(rel)).unwrap();
    }

    /// The tree as the repository is today: everything goes through the Python, nothing is
    /// pinned. Small, but with each thing a contract reads.
    fn transitional(name: &str) -> Tree {
        let tree = Tree::empty(name);
        tree.write(
            "config.toml",
            "[tools]\njq = \"1.8.2\"\n\n[dotfiles]\n\"~/.gitconfig\" = { source = \"dotfiles/gitconfig.tera\", mode = \"template\" }\n\"~/.claude/skills\" = { source = \"dotfiles/claude/skills\", mode = \"copy\", exclude = [\".vendor\", \".gitkeep\"] }\n",
        );
        tree.write(
            "config.linux.toml",
            "[dotfiles]\n\"~/.zshrc\" = { source = \"dotfiles/zshrc.tera\", mode = \"template\" }\n\"~/.config/x/settings\" = { line = \"a = 1\" }\n\"~/.config/y/block\" = { source = \"dotfiles/y.tera\", template = true }\n\n[bootstrap.hooks]\n\"post-tools\" = \"mise run verify-tools ::: tool-env\"\n\"post-dotfiles\" = \"chmod 700 ~/.ssh 2>/dev/null || true; mise run --skip-tools dotfiles-baseline || true\"\n\"pre-dotfiles\" = \"mise run --skip-tools dotfiles-snapshot\"\n",
        );
        tree.write(
            "config.windows.toml",
            "[dotfiles]\n\"~/x.json\" = { source = \"dotfiles/windows/x.json\", mode = \"copy\" }\n\n[tasks.update-windows]\nrun_windows = \"pwsh -File scripts/update.ps1\"\nrun = \"echo 'update-windows requires Windows' >&2; exit 1\"\n\n[tasks.dotfiles-baseline-win]\nrun_windows = 'python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline record || exit /b 0'\nrun = \"true\"\n\n[tasks.dotfiles-snapshot-win]\nrun_windows = 'python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0'\nrun = \"true\"\n\n[bootstrap.hooks]\npost-tools = \"mise run tool-env-win ::: nu-init\"\npre-dotfiles = \"mise run --skip-tools dotfiles-snapshot-win\"\npost-dotfiles = \"mise run --skip-tools dotfiles-baseline-win\"\n",
        );
        // Today's pre-apply script is the tree's own, whole: the gate compares every byte.
        tree.write(
            "tasks/dotfiles-snapshot",
            &include_str!("../src/hooks/dotfiles-snapshot.today").replace("\r\n", "\n"),
        );
        tree.write(
            "tasks/dotfiles-baseline",
            "#!/usr/bin/env bash\npy=$(command -v python3) || {\n  echo \"ws baseline: no python3 yet: skipped\" >&2\n  exit 0\n}\n\"$py\" \"$root/scripts/ws/ws.py\" baseline record || true\n",
        );
        tree.write(
            "tasks/update",
            "#!/usr/bin/env bash\ngit pull --ff-only\nmise bootstrap --yes\n",
        );
        tree.write(
            "scripts/ws/ws.py",
            "import sys\nfrom wslib import cli\nsys.exit(cli.main(sys.argv[1:]))\n",
        );
        tree.write(
            "scripts/ws/wslib/cli.py",
            "COMPLETED = (\"reconcile\", \"open\", \"apply\", \"help\", \"health\", \"actions\", \"edit\", \"diff\", \"status\",\n             \"record\", \"update\", \"runs\", \"services\", \"debug\", \"bench\", \"resume\", \"backup\")\nSUBCOMMANDS = (*COMPLETED, \"baseline\", \"complete\")\n\ndef main(argv):\n    if argv[:1] == [\"_preview\"]:\n        return 0\n    if argv and argv[0] in core.BINARY_NATIVE and core.BINARY:\n        return core.native(argv)\n",
        );
        tree.write(
            "scripts/ws/wslib/core.py",
            "BINARY = None\nBINARY_NATIVE = ()\n# What this Python no longer has.\nPORTED = frozenset({\"edit\", \"diff\", \"complete\", \"help\", \"actions\"})\n",
        );
        tree.write(
            "scripts/ws/wslib/baseline.py",
            "import json\n\nVERSION = 1\n",
        );
        tree.write(
            "scripts/ws/actions.toml",
            "[[action]]\nid = \"reconcile\"\nkind = \"open\"\nws = [\"reconcile\"]\n\n[[action]]\nid = \"backups\"\nkind = \"read\"\nws = [\"reconcile\", \"--backups\"]\n\n[[action]]\nid = \"edit\"\nkind = \"open\"\nrun = [\"mise\", \"-C\", \"{home}\", \"dot\", \"edit\", \"{arg}\"]\n\n[[action]]\nid = \"open\"\nkind = \"open\"\nws = [\"open\", \"{arg}\"]\n",
        );
        tree.write(
            "dotfiles/zshrc.tera",
            "# wsa is a function: `ws apply`, which asks before a local edit is lost.\nalias wse='ws edit'\nalias wsu='ws update'\nwsa() { ws apply \"$@\"; }\nws() {\n  WS_OUT=\"$out\" python-cli \"$HOME/.config/mise/scripts/ws/ws.py\" \"$@\"\n}\nwsh() {\n  ws help\n}\n",
        );
        tree.write(
            "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera",
            "function wse { ws edit @args }\nfunction wsa { ws apply @args }\n        (ws status --json | ConvertFrom-Json).files\n",
        );
        tree
    }

    /// The tree the migration is heading for: the binary is pinned, and the hooks and the
    /// shell wrapper call it through the pointer.
    fn native(name: &str) -> Tree {
        let tree = Tree::transitional(name);
        tree.replace(
            "config.toml",
            "jq = \"1.8.2\"\n",
            &format!("jq = \"1.8.2\"\n{}\n", pin_line("0.1.6")),
        );
        // The hook lines stay as they are; the tasks become the wrappers that find the pinned
        // binary through mise (src/hooks, tried under real mise in native_hook.rs).
        // On Windows the two tasks run the PowerShell scripts that do the same.
        let hooks = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hooks");
        for task in ["dotfiles-snapshot", "dotfiles-baseline"] {
            tree.write(
                &format!("tasks/{task}"),
                // (A Windows checkout may give them CRLF line ends; the tree is written with LF.)
                &std::fs::read_to_string(hooks.join(task))
                    .unwrap()
                    .replace("\r\n", "\n"),
            );
        }
        let linux = tree.read("config.linux.toml");
        tree.write(
            "config.linux.toml",
            &format!("{linux}\n[tasks.ws-activate]\nrun = \"~/.local/share/mise/installs/ws/latest/ws activate\"\n"),
        );
        tree.windows_native();
        tree
    }

    /// The Windows hook tasks in their stage 8 form, on a tree in today's.
    fn windows_native(&self) {
        let hooks = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hooks");
        self.replace(
            "config.windows.toml",
            "run_windows = 'python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0'",
            &format!("run_windows = '{}'", ws::checkrepo::WINDOWS_SNAPSHOT_RUN),
        );
        self.replace(
            "config.windows.toml",
            "run_windows = 'python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline record || exit /b 0'",
            &format!("run_windows = '{}'", ws::checkrepo::WINDOWS_RECORD_RUN),
        );
        for (path, name) in [
            (
                ws::checkrepo::WINDOWS_SNAPSHOT_SCRIPT,
                "ws-dotfiles-snapshot.ps1",
            ),
            (
                ws::checkrepo::WINDOWS_RECORD_SCRIPT,
                "ws-dotfiles-baseline.ps1",
            ),
        ] {
            self.write(path, &std::fs::read_to_string(hooks.join(name)).unwrap());
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn pin_line(version: &str) -> String {
    format!(
        "\"github:ArrushC/workstation\" = {{ version = \"{version}\", version_prefix = \"ws-v\", platforms = {{ linux-x64 = {{ asset_pattern = \"ws-{{{{version}}}}-x86_64-unknown-linux-musl.tar.gz\" }}, windows-x64 = {{ asset_pattern = \"ws-{{{{version}}}}-x86_64-pc-windows-msvc.zip\" }} }} }}"
    )
}

fn check(dir: &Path, json: bool) -> Output {
    let mut command = Command::new(WS);
    command.arg("check-repo");
    if json {
        command.arg("--json");
    }
    command
        .arg(dir)
        .env_remove("WS_ASSUME_RELEASE")
        .output()
        .unwrap()
}

/// The findings, as (contract, path, message).
fn findings(tree: &Tree) -> Vec<(String, String, String)> {
    let out = check(&tree.dir, true);
    let list: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&out.stdout)));
    let found: Vec<(String, String, String)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["contract"].as_str().unwrap().to_string(),
                f["path"].as_str().unwrap().to_string(),
                f["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        out.status.code(),
        Some(if found.is_empty() { 0 } else { 1 })
    );
    found
}

#[test]
fn a_tree_in_todays_form_passes() {
    let tree = Tree::transitional("transitional");
    assert_eq!(findings(&tree), []);
    let out = check(&tree.dir, false);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("can operate"));
}

#[test]
fn the_per_host_config_is_ordinary() {
    // Every real host has config.local.toml (its [vars]); it is read for what matters.
    let tree = Tree::transitional("per-host");
    tree.write(
        "config.local.toml",
        "[vars]\nname = \"Someone\"\nemail = \"a@b\"\nsudo = \"no\"\n\n[tools]\njq = \"1.7\"\n\n[settings]\nlocked = true\n\n[env]\nDO_NOT_TRACK = \"1\"\n",
    );
    // A directory entry above one of mise's own paths, carrying nothing that lands on it.
    tree.replace(
        "config.linux.toml",
        "[dotfiles]\n",
        "[dotfiles]\n\"~/.local/bin\" = { source = \"dotfiles/local/bin\", mode = \"copy\" }\n",
    );
    tree.write("dotfiles/local/bin/hcs", "#!/bin/sh\n");
    tree.write(
        "miserc.toml",
        "# Written by scripts/lib/mise-env.sh.\nenv = [\"linux\"]\nauto_env = false\n",
    );
    assert_eq!(findings(&tree), []);
}

/// Stage 8 need not switch both OSes in one change: each OS's hooks are judged alone.
#[test]
fn a_tree_with_one_os_in_the_native_form_passes() {
    let tree = Tree::transitional("windows-first");
    tree.windows_native();
    assert_eq!(findings(&tree), []);
    // CRLF line ends in the scripts, as a Windows checkout has them, change nothing.
    for path in [
        ws::checkrepo::WINDOWS_SNAPSHOT_SCRIPT,
        ws::checkrepo::WINDOWS_RECORD_SCRIPT,
    ] {
        let text = tree.read(path).replace("\r\n", "\n");
        tree.write(path, &text.replace('\n', "\r\n"));
    }
    assert_eq!(findings(&tree), []);
}

#[test]
fn a_tree_in_the_native_form_passes() {
    let tree = Tree::native("native");
    assert_eq!(findings(&tree), []);
}

/// One contract broken at a time: exactly that contract is reported, at the place, in words
/// that say what is wrong.
#[test]
fn each_broken_contract_is_named() {
    type Break = fn(&Tree);
    let cases: Vec<(&str, bool, Break, &str, &str)> = vec![
        // --- tool entry
        (
            "tool entry",
            true,
            |t| t.replace("config.toml", &format!("{}\n", pin_line("0.1.6")), ""),
            "config.toml",
            "runs the ws binary",
        ),
        (
            "tool entry",
            true,
            |t| t.replace("config.toml", "version = \"0.1.6\"", "version = \"0.0.9\""),
            "config.toml",
            "below the floor 0.1.0",
        ),
        (
            "tool entry",
            true,
            |t| t.replace("config.toml", "version = \"0.1.6\"", "version = \"latest\""),
            "config.toml",
            "not MAJOR.MINOR.PATCH",
        ),
        (
            "tool entry",
            true,
            |t| t.replace("config.toml", "version = \"0.1.6\"", "version = \"00.1.6\""),
            "config.toml",
            "not MAJOR.MINOR.PATCH",
        ),
        (
            "tool entry",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "version = \"0.1.6\"",
                    "version = \"0.1.6-rc1\"",
                )
            },
            "config.toml",
            "not MAJOR.MINOR.PATCH",
        ),
        (
            "tool entry",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "version_prefix = \"ws-v\"",
                    "version_prefix = \"v\"",
                )
            },
            "config.toml",
            "version_prefix is not",
        ),
        (
            "tool entry",
            true,
            |t| t.replace("config.toml", "x86_64-pc-windows-msvc.zip", "windows.zip"),
            "config.toml",
            "platforms.windows-x64.asset_pattern",
        ),
        (
            "tool entry",
            true,
            |t| {
                t.replace("config.toml", "linux-x64 = { asset_pattern = \"ws-{{version}}-x86_64-unknown-linux-musl.tar.gz\" }, ", "")
            },
            "config.toml",
            "platforms.linux-x64.asset_pattern is missing",
        ),
        // Spelt another way: valid TOML, read by mise, not seen by the scripts that read the line.
        (
            "tool entry",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "\"github:ArrushC/workstation\" = { version",
                    "  'github:ArrushC/workstation' = { version",
                )
            },
            "config.toml",
            "not written as scripts/ws-pin.sh writes it",
        ),
        (
            "tool entry",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "{ version = \"0.1.6\"",
                    "{ min_version = \"0.1.0\", version = \"0.1.6\"",
                )
            },
            "config.toml",
            "a key ws does not expect, `min_version`",
        ),
        (
            "tool entry",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "version_prefix = \"ws-v\"",
                    "version_prefix = \"ws-v\", os = [\"windows\"]",
                )
            },
            "config.toml",
            "a key ws does not expect, `os`",
        ),
        (
            "tool entry",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    &pin_line("0.1.6"),
                    "\"github:ArrushC/workstation\" = \"0.1.6\"",
                )
            },
            "config.toml",
            "is not a table",
        ),
        // The binary run from a shell file with nothing pinned.
        (
            "tool entry",
            false,
            |t| {
                t.replace(
                    "dotfiles/zshrc.tera",
                    "python-cli \"$HOME/.config/mise/scripts/ws/ws.py\" \"$@\"",
                    "\"$HOME/.local/bin/ws\" \"$@\"",
                )
            },
            "config.toml",
            "runs the ws binary",
        ),
        // --- subcommands in use
        (
            "subcommands in use",
            false,
            |t| {
                t.write(
                    "tasks/extra",
                    "#!/bin/sh\n\"$py\" \"$root/scripts/ws/ws.py\" frobnicate --now\n",
                )
            },
            "tasks/extra:2",
            "`ws frobnicate`",
        ),
        (
            "subcommands in use",
            false,
            |t| {
                t.replace(
                    "dotfiles/zshrc.tera",
                    "alias wsu='ws update'",
                    "alias wsu='ws upgrade'",
                )
            },
            "dotfiles/zshrc.tera:3",
            "`ws upgrade`",
        ),
        (
            "subcommands in use",
            false,
            |t| {
                t.replace(
                    "scripts/ws/actions.toml",
                    "ws = [\"reconcile\"]",
                    "ws = [\"reconsile\"]",
                )
            },
            "scripts/ws/actions.toml [reconcile]",
            "`ws reconsile`",
        ),
        (
            "subcommands in use",
            false,
            |t| t.replace("scripts/ws/actions.toml", "\"--backups\"", "\"--backup\""),
            "scripts/ws/actions.toml [backups]",
            "no option --backup",
        ),
        (
            "subcommands in use",
            false,
            |t| {
                t.replace(
                    "scripts/ws/actions.toml",
                    "ws = [\"reconcile\"]",
                    "ws = [\"reconcile\", \"nonsense\"]",
                )
            },
            "scripts/ws/actions.toml [reconcile]",
            "takes no argument `nonsense`",
        ),
        (
            "subcommands in use",
            false,
            |t| {
                t.replace(
                    "scripts/ws/actions.toml",
                    "ws = [\"reconcile\"]",
                    "ws = [\"reconcile\", \"--list=1\"]",
                )
            },
            "scripts/ws/actions.toml [reconcile]",
            "no option --list=1",
        ),
        (
            "subcommands in use",
            true,
            |t| {
                t.write(
                    "tasks/extra",
                    "#!/bin/sh\n\"$HOME/.local/bin/ws\" baseline save\n",
                )
            },
            "tasks/extra:2",
            "no action `save`",
        ),
        (
            "subcommands in use",
            true,
            |t| {
                t.write(
                    "tasks/extra",
                    "#!/bin/sh\n\"$HOME/.local/bin/ws\" baseline status --frob\n",
                )
            },
            "tasks/extra:2",
            "takes no argument `--frob`",
        ),
        (
            "subcommands in use",
            false,
            |t| {
                t.replace(
                    "dotfiles/zshrc.tera",
                    "ws apply \"$@\"",
                    "ws apply --update \"$@\"",
                )
            },
            "dotfiles/zshrc.tera:4",
            "would refuse it: --update",
        ),
        (
            "subcommands in use",
            true,
            |t| t.replace("config.linux.toml", "ws activate\"", "ws activate now\""),
            "config.linux.toml [tasks.ws-activate] run",
            "takes no argument",
        ),
        (
            "subcommands in use",
            true,
            |t| t.write("tasks/extra", "#!/bin/sh\n~/.local/bin/ws\n"),
            "tasks/extra:2",
            "opens the palette",
        ),
        // Wherever the binary is the command, not only at the start of a line.
        (
            "subcommands in use",
            true,
            |t| {
                t.write("tasks/extra", "#!/bin/sh\nif ! env X=1 \"$HOME/.local/bin/ws\" frobnicate; then\n  exit 1\nfi\n")
            },
            "tasks/extra:2",
            "`ws frobnicate`",
        ),
        (
            "subcommands in use",
            true,
            |t| t.write("tasks/extra", "#!/bin/sh\nx=\"$(command ws frobnicate)\"\n"),
            "tasks/extra:2",
            "`ws frobnicate`",
        ),
        (
            "subcommands in use",
            true,
            |t| t.write("tasks/extra", "#!/bin/sh\nexec sh -c 'ws frobnicate'\n"),
            "tasks/extra:2",
            "`ws frobnicate`",
        ),
        (
            "subcommands in use",
            true,
            |t| {
                t.replace(
                    "dotfiles/zshrc.tera",
                    "wsh() {",
                    "wsx() { \"$HOME/.local/bin/ws\" frobnicate; }\nwsh() {",
                )
            },
            "dotfiles/zshrc.tera:8",
            "`ws frobnicate`",
        ),
        (
            "subcommands in use",
            false,
            |t| t.replace("dotfiles/zshrc.tera", "  ws help\n", "  ws helpp\n"),
            "dotfiles/zshrc.tera:9",
            "`ws helpp`",
        ),
        (
            "subcommands in use",
            false,
            |t| {
                t.replace(
                    "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera",
                    "(ws status --json",
                    "(ws stat --json",
                )
            },
            "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera:3",
            "`ws stat`",
        ),
        // --- hook wiring
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "\"pre-dotfiles\" = \"mise run --skip-tools dotfiles-snapshot\"\n",
                    "",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "is not declared",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "post-dotfiles = \"mise run --skip-tools dotfiles-baseline-win\"\n",
                    "",
                )
            },
            "config.windows.toml [bootstrap.hooks] post-dotfiles",
            "is not declared",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "baseline snapshot",
                    "baseline status",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "ws.py\" baseline record",
                    "ws.py\" help",
                )
            },
            "config.windows.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to `ws baseline record`",
        ),
        (
            "hook wiring",
            false,
            |t| t.remove("tasks/dotfiles-baseline"),
            "config.linux.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        // The hook line itself swallows the failure, or is not a command at all.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "dotfiles-snapshot\"",
                    "dotfiles-snapshot || true\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "dotfiles-snapshot\"",
                    "dotfiles-snapshot; true\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "dotfiles-snapshot\"",
                    "dotfiles-snapshot ||  :\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "\"mise run --skip-tools dotfiles-snapshot\"",
                    "\"echo mise run --skip-tools dotfiles-snapshot\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "dotfiles-snapshot\"",
                    "dotfiles-snapshot --help\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        // The task swallows it, each way; or never reaches the call.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "baseline snapshot\n",
                    "baseline snapshot || true\n",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "rc=$?\n[ \"$rc\" -eq 3 ] && exit 3\n",
                    "",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "py=$(command -v python3) || {",
                    "exit 0\npy=$(command -v python3) || {",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot",
                    "if false; then\n  \"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot\nfi",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot",
                    "echo \"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot",
                    "cat <<EOF\n\"$py\" \"$root/scripts/ws/ws.py\" baseline snapshot\nEOF",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "|| (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0",
                    "& exit /b 0",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        // Each OS's hook is read as that OS runs it.
        (
            "hook wiring",
            false,
            |t| {
                t.replace("config.windows.toml", "run_windows = 'python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0'\nrun = \"true\"", "run_windows = 'exit /b 0'\nrun = 'python ws.py baseline snapshot'")
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "--skip-tools dotfiles-snapshot\"",
                    "--skip-tools dotfiles-snapshot-win\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "--skip-tools dotfiles-baseline ||",
                    "--skip-tools dotfiles-baseline-win ||",
                )
            },
            "config.linux.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        // A hook in config.toml runs on both OSes as well, and is held to the same.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[dotfiles]",
                    "[bootstrap.hooks]\npre-dotfiles = \"true\"\n\n[dotfiles]",
                )
            },
            "config.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        // One character of the task away from the known form, and things added to it.
        (
            "hook wiring",
            false,
            |t| t.replace("tasks/dotfiles-snapshot", "-eq 3", "-eq 0"),
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "py=$(command",
                    "trap 'exit 0' EXIT\npy=$(command",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| t.replace("tasks/dotfiles-snapshot", "rc=$?\n", "rc=$?\nrc=0\n"),
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "\"mise run --skip-tools dotfiles-snapshot\"",
                    "\"! mise run --skip-tools dotfiles-snapshot\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "\"mise run --skip-tools dotfiles-snapshot\"",
                    "\"mise run --dry-run dotfiles-snapshot\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "\"mise run --skip-tools dotfiles-snapshot\"",
                    "\"exit 0; mise run --skip-tools dotfiles-snapshot\"",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace("config.windows.toml", "run_windows = 'python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot", "run_windows = 'if 1==0 python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot")
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        // The stage 8 wrapper, one step away from the form the binary knows.
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "baseline snapshot || exit 3",
                    "baseline snapshot || true",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "baseline snapshot || exit 3",
                    "baseline snapshot",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "\"$dir/ws\" baseline snapshot",
                    "\"$HOME/.local/bin/ws\" baseline snapshot",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| t.replace("tasks/dotfiles-snapshot", "    exit 3\n", "    exit 0\n"),
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "dir=$(mise -C \"$HOME\" where \"$tool\") || exit 3",
                    "dir=$(mise -C \"$HOME\" where \"$tool\")",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "tool=\"github:ArrushC/workstation\"",
                    "tool=\"github:ArrushC/workstation\"\ntrap 'exit 0' EXIT",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        // More than the commands decides what happens (each of these lets real mise overwrite
        // the file: tests/native_hook.rs).
        (
            "hook wiring",
            true,
            |t| t.replace("tasks/dotfiles-snapshot", "#!/bin/bash", "#!/bin/true"),
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "#!/usr/bin/env bash",
                    "#!/bin/bash -n",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "#MISE hide=true",
                    "#MISE hide=true\n#MISE sources=[\"tasks/dotfiles-snapshot\"]",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "#MISE hide=true",
                    "#MISE env={PATH=\"/tmp/x:/usr/bin:/bin\"}",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "[ \"$rc\" -eq 3 ] && exit 3",
                    "\u{a0}[ \"$rc\" -eq 3 ] && exit 3",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            false,
            |t| {
                let body = t.read("tasks/dotfiles-snapshot");
                t.remove("tasks/dotfiles-snapshot");
                let body: String = body
                    .lines()
                    .filter(|l| !l.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join("\n");
                let linux = t.read("config.linux.toml");
                t.write("config.linux.toml", &format!("{linux}\n[tasks.dotfiles-snapshot]\nshell = \"true -c\"\nrun = \'\'\'\n{body}\n\'\'\'\n"));
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "declared in a config, where the form is a script",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "[tasks.dotfiles-snapshot-win]\n",
                    "[tasks.dotfiles-snapshot-win]\nshell = \"cmd /c rem\"\n",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "the key `shell`",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "[tasks.dotfiles-snapshot-win]\n",
                    "[tasks.dotfiles-snapshot-win]\nsources = [\"config.toml\"]\n",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "the key `sources`",
        ),
        // What surrounds the hooks: a task mise is told to skip, a config ws does not read,
        // another `mise` put in front of the real one.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n\n[tools]",
                )
            },
            "config.toml [settings] task",
            "not a setting this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "[dotfiles]",
                    "[settings]\ntask_skip = [\"dotfiles-snapshot\"]\n\n[dotfiles]",
                )
            },
            "config.linux.toml [settings] task_skip",
            "not a setting this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "conf.d/extra.toml",
                    "[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n",
                )
            },
            "conf.d/extra.toml",
            "ws does not read",
        ),
        (
            "hook wiring",
            false,
            |t| t.write("mise.toml", "[tools]\njq = \"1\"\n"),
            "mise.toml",
            "ws does not read",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "config.work.toml",
                    "[tasks.dotfiles-snapshot]\nrun = \"true\"\n",
                )
            },
            "config.work.toml",
            "ws does not read",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[env]\n_.path = [\"/tmp/fake\"]\n\n[tools]",
                )
            },
            "config.toml [env] _",
            "harmless to the hooks",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[env]\nMISE_TASK_SKIP = \"dotfiles-snapshot\"\n\n[tools]",
                )
            },
            "config.toml [env] MISE_TASK_SKIP",
            "harmless to the hooks",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "config.local.toml",
                    "[vars]\nname = \"x\"\n\n[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n",
                )
            },
            "config.local.toml [settings] task",
            "not a setting this ws knows",
        ),
        // The four the last review got through, and their kin. mise reads `# MISE` as it
        // reads `#MISE`; a table with no `run` is laid over the script; `BASH_ENV` runs a
        // file before the script; `[[env]]` is the same table written as an array.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "#MISE hide=true",
                    "#MISE hide=true\n# MISE sources=[\"tasks/dotfiles-snapshot\"]",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "tool=\"github",
                    "# MISE env={WS_BACKED_UP=\"1\"}\ntool=\"github",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "# It runs before every dotfiles apply.",
                    "# It runs before each dotfiles apply.",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "[bootstrap.hooks]",
                    "[tasks.dotfiles-snapshot]\nenv = { WS_BACKED_UP = \"1\" }\n\n[bootstrap.hooks]",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "also has a `[tasks.dotfiles-snapshot]` table",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[tasks.dotfiles-snapshot]\nsources = [\"config.toml\"]\n\n[tools]",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "also has a `[tasks.dotfiles-snapshot]` table",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.write(
                    "config.local.toml",
                    "[vars]\nname = \"x\"\n\n[tasks.dotfiles-snapshot]\nshell = \"true -c\"\n",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "also has a `[tasks.dotfiles-snapshot]` table",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "[bootstrap.hooks]",
                    "[tasks.dotfiles-snapshot-win]\nenv = { WS_BACKED_UP = \"1\" }\n\n[bootstrap.hooks]",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "declared in more than one config",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[env]\nBASH_ENV = \"/tmp/x.sh\"\n\n[tools]",
                )
            },
            "config.toml [env] BASH_ENV",
            "harmless to the hooks",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "[dotfiles]",
                    "[env]\nWS_BACKED_UP = \"1\"\n\n[dotfiles]",
                )
            },
            "config.linux.toml [env] WS_BACKED_UP",
            "harmless to the hooks",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[[env]]\nBASH_ENV = \"/tmp/x.sh\"\n\n[tools]",
                )
            },
            "config.toml [env]",
            "not one plain table",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[env]\nDO_NOT_TRACK = { value = \"1\", tools = true }\n\n[tools]",
                )
            },
            "config.toml [env] DO_NOT_TRACK",
            "not a plain value",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[task_config]\nincludes = [\"elsewhere\"]\n\n[tools]",
                )
            },
            "config.toml [task_config]",
            "not a table this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "[dotfiles]",
                    "[hooks]\nenter = \"true\"\n\n[dotfiles]",
                )
            },
            "config.linux.toml [hooks]",
            "not a table this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[tools]",
                    "[settings]\nlocked = true\nexperimental = true\n\n[tools]",
                )
            },
            "config.toml [settings] experimental",
            "not a setting this ws knows",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "config.local.toml",
                    "[vars]\nname = \"x\"\n\n[env]\nBASH_ENV = \"/tmp/x.sh\"\n",
                )
            },
            "config.local.toml [env] BASH_ENV",
            "harmless to the hooks",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "config.local.toml",
                    "[vars]\nname = \"x\"\n\n[bootstrap.hooks]\npre-dotfiles = \"true\"\n",
                )
            },
            "config.local.toml [bootstrap]",
            "the checkout's to declare",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "miserc.toml",
                    "env = [\"linux\"]\n\n[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n",
                )
            },
            "miserc.toml settings",
            "not a key this ws knows miserc.toml to have",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.write(
                    "mise.local.toml",
                    "[tasks.dotfiles-snapshot]\nrun = \"true\"\n",
                )
            },
            "mise.local.toml",
            "ws does not read",
        ),
        // The pointer is never the hook: an activation that has not happened, or an older
        // release still active, must not decide what a bootstrap overwrites.
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "\"pre-dotfiles\" = \"mise run --skip-tools dotfiles-snapshot\"",
                    "\"pre-dotfiles\" = '\"$HOME/.local/bin/ws\" baseline snapshot'",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace("config.windows.toml", "pre-dotfiles = \"mise run --skip-tools dotfiles-snapshot-win\"", "pre-dotfiles = '\"%LOCALAPPDATA%\\workstation\\bin\\ws.cmd\" baseline snapshot'")
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "not a form this ws knows",
        ),
        // The stage 8 post-apply wrapper is known by its text too.
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-baseline",
                    "baseline record || true",
                    "baseline status || true",
                )
            },
            "config.linux.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        // The same task defined twice: mise picks one, and which is not left to chance.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "[bootstrap.hooks]",
                    "[tasks.dotfiles-snapshot]\nrun = \"true\"\n\n[bootstrap.hooks]",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "also has a `[tasks.dotfiles-snapshot]` table",
        ),
        // The post hook: a record that the text does not reach.
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "mise run --skip-tools dotfiles-baseline || true",
                    "true || mise run --skip-tools dotfiles-baseline",
                )
            },
            "config.linux.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        (
            "hook wiring",
            false,
            |t| {
                t.replace(
                    "tasks/dotfiles-baseline",
                    "py=$(command",
                    "exit 0\npy=$(command",
                )
            },
            "config.linux.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        // Where an entry writes: never what mise reads on a host (each of the first three
        // lets real mise skip the snapshot from the second apply on: tests/native_hook.rs).
        (
            "dotfile entries",
            true,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.config/mise/conf.d/x.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.config/mise/conf.d/x.toml\"",
            "writes to ~/.config/mise, which mise reads",
        ),
        (
            "dotfile entries",
            true,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.config/mise/tasks/dotfiles-snapshot\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.config/mise/tasks/dotfiles-snapshot\"",
            "writes to ~/.config/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[dotfiles]\n",
                    "[dotfiles]\n\"~/mise.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n",
                )
            },
            "config.toml [dotfiles] \"~/mise.toml\"",
            "writes to ~/mise.toml, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.Config/Mise/config.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.Config/Mise/config.toml\"",
            "writes to ~/.config/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.config/./mise//conf.d/x.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.config/./mise//conf.d/x.toml\"",
            "writes to ~/.config/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/AppData\\\\Local\\\\mise\\\\config.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/AppData\\Local\\mise\\config.toml\"",
            "writes to ~/appdata/local/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.tool-versions\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.tool-versions\"",
            "writes to ~/.tool-versions, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.local/share/mise/installs/x\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.local/share/mise/installs/x\"",
            "writes to ~/.local/share/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"~/.config/x/../mise/config.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"~/.config/x/../mise/config.toml\"",
            "has a `..` in its target",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace("config.toml", "[dotfiles]\n", "[dotfiles]\n\"$HOME/.config/mise/config.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.toml [dotfiles] \"$HOME/.config/mise/config.toml\"",
            "is not written `~/...`",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.write("dotfiles/x/mise/conf.d/y.toml", "[settings]\n");
                t.replace(
                    "config.toml",
                    "[dotfiles]\n",
                    "[dotfiles]\n\"~/.config\" = { source = \"dotfiles/x\", mode = \"copy\" }\n",
                )
            },
            "config.toml [dotfiles] \"~/.config\"",
            "would write ~/.config/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.write("dotfiles/x/mise", "#!/bin/sh\n");
                t.replace(
                    "config.toml",
                    "[dotfiles]\n",
                    "[dotfiles]\n\"~/.local/bin\" = { source = \"dotfiles/x\", mode = \"copy\" }\n",
                )
            },
            "config.toml [dotfiles] \"~/.local/bin\"",
            "would write ~/.local/bin/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "[dotfiles]\n",
                    "[dotfiles]\n\"~/.config/mise/config.toml\" = { line = \"[settings]\" }\n",
                )
            },
            "config.toml [dotfiles] \"~/.config/mise/config.toml\"",
            "writes to ~/.config/mise, which mise reads",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.write("config.local.toml", "[vars]\nname = \"x\"\n\n[dotfiles]\n\"~/.mise.toml\" = { source = \"dotfiles/x\", mode = \"copy\" }\n")
            },
            "config.local.toml [dotfiles] \"~/.mise.toml\"",
            "writes to ~/.mise.toml, which mise reads",
        ),
        // bash found through PATH, where a tool that ships one would be found first.
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "tasks/dotfiles-snapshot",
                    "#!/bin/bash",
                    "#!/usr/bin/env bash",
                )
            },
            "config.linux.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        // The Windows stage 8 form: the task's command and its script, each exactly.
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "scripts/ws-dotfiles-snapshot.ps1",
                    "if ($LASTEXITCODE -ne 0) { exit 3 }",
                    "if ($LASTEXITCODE -eq 3) { exit 3 }",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "runs scripts/ws-dotfiles-snapshot.ps1, which is not, byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "scripts/ws-dotfiles-snapshot.ps1",
                    "# The binary it runs is the one",
                    "# The program it runs is the one",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "byte for byte",
        ),
        (
            "hook wiring",
            true,
            |t| t.remove("scripts/ws-dotfiles-snapshot.ps1"),
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "runs scripts/ws-dotfiles-snapshot.ps1, which is not in the tree",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "ws-dotfiles-snapshot.ps1\" || exit /b 3",
                    "ws-dotfiles-snapshot.ps1\" || exit /b 0",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "`run_windows` that is not the form's",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "ws-dotfiles-snapshot.ps1\" || exit /b 3",
                    "ws-dotfiles-snapshot.ps1\"",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "`run_windows` that is not the form's",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "pwsh -NoProfile -ExecutionPolicy Bypass -File \"{{ xdg_config_home }}/mise/scripts/ws-dotfiles-snapshot.ps1\"",
                    "pwsh -NoProfile -ExecutionPolicy Bypass -File \"{{ xdg_config_home }}/mise/scripts/other.ps1\"",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "`run_windows` that is not the form's",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "[tasks.dotfiles-snapshot-win]\n",
                    "[tasks.dotfiles-snapshot-win]\nenv = { PATH = \"C:\\\\x\" }\n",
                )
            },
            "config.windows.toml [bootstrap.hooks] pre-dotfiles",
            "the key `env`",
        ),
        (
            "hook wiring",
            true,
            |t| {
                t.replace(
                    "scripts/ws-dotfiles-baseline.ps1",
                    "baseline record",
                    "baseline status",
                )
            },
            "config.windows.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        (
            "hook wiring",
            true,
            |t| t.remove("scripts/ws-dotfiles-baseline.ps1"),
            "config.windows.toml [bootstrap.hooks] post-dotfiles",
            "does not lead to",
        ),
        // --- update entry
        (
            "update entry",
            false,
            |t| t.remove("tasks/update"),
            "tasks/update",
            "`update` task is missing",
        ),
        (
            "update entry",
            false,
            |t| t.write("tasks/update", "#!/usr/bin/env bash\n# nothing yet\n"),
            "tasks/update",
            "runs nothing",
        ),
        (
            "update entry",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "run_windows = \"pwsh -File scripts/update.ps1\"\n",
                    "",
                )
            },
            "config.windows.toml [tasks.update-windows]",
            "no `run_windows`",
        ),
        // --- dotfile entries
        (
            "dotfile entries",
            false,
            |t| t.replace("config.toml", "mode = \"copy\"", "mode = \"symlink-each\""),
            "config.toml [dotfiles] \"~/.claude/skills\"",
            "mode `symlink-each`",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace(
                    "config.windows.toml",
                    "source = \"dotfiles/windows/x.json\", ",
                    "",
                )
            },
            "config.windows.toml [dotfiles] \"~/x.json\"",
            "has no source",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace(
                    "config.toml",
                    "exclude = [\".vendor\", \".gitkeep\"]",
                    "exclude = \".vendor\"",
                )
            },
            "config.toml [dotfiles] \"~/.claude/skills\"",
            "not a list of strings",
        ),
        (
            "dotfile entries",
            false,
            |t| t.replace("config.linux.toml", ", mode = \"template\" }", " }"),
            "config.linux.toml [dotfiles] \"~/.zshrc\"",
            "has no mode",
        ),
        (
            "dotfile entries",
            false,
            |t| t.replace("config.linux.toml", "{ line = \"a = 1\" }", "\"a = 1\""),
            "config.linux.toml [dotfiles] \"~/.config/x/settings\"",
            "is not a table",
        ),
        (
            "dotfile entries",
            false,
            |t| {
                t.replace(
                    "config.linux.toml",
                    "{ line = \"a = 1\" }",
                    "{ line = \"a = 1\", mode = \"symlink\" }",
                )
            },
            "config.linux.toml [dotfiles] \"~/.config/x/settings\"",
            "both a whole-file entry",
        ),
        // --- state format
        (
            "state format",
            false,
            |t| t.replace("scripts/ws/wslib/baseline.py", "VERSION = 1", "VERSION = 2"),
            "scripts/ws/wslib/baseline.py",
            "is version 2",
        ),
        (
            "state format",
            false,
            |t| t.replace("scripts/ws/wslib/baseline.py", "VERSION = 1", "FORMAT = 1"),
            "scripts/ws/wslib/baseline.py",
            "does not say which",
        ),
        (
            "state format",
            false,
            |t| {
                t.replace(
                    "scripts/ws/wslib/baseline.py",
                    "VERSION = 1",
                    "DECOY = '''\nVERSION = 1\n'''\nVERSION = 2",
                )
            },
            "scripts/ws/wslib/baseline.py",
            "more than once",
        ),
        (
            "state format",
            false,
            |t| t.remove("scripts/ws/wslib/baseline.py"),
            "scripts/ws/wslib/baseline.py",
            "nothing says which",
        ),
        (
            "state format",
            false,
            |t| {
                t.write(
                    "crates/ws/src/dotfiles/store.rs",
                    "pub const VERSION: i64 = 3;\n",
                )
            },
            "crates/ws/src/dotfiles/store.rs",
            "is version 3",
        ),
        // --- a config that cannot be read at all
        (
            "config",
            false,
            |t| t.write("config.windows.toml", "[tasks\n"),
            "config.windows.toml",
            "not TOML",
        ),
        (
            "config",
            false,
            |t| t.remove("config.linux.toml"),
            "config.linux.toml",
            "cannot be read",
        ),
    ];
    for (n, (contract, native, breakage, path, words)) in cases.into_iter().enumerate() {
        let tree = if native {
            Tree::native(&format!("broken-{n}"))
        } else {
            Tree::transitional(&format!("broken-{n}"))
        };
        breakage(&tree);
        let found = findings(&tree);
        assert!(
            !found.is_empty(),
            "case {n} ({contract}, {words}): nothing found"
        );
        for (got, _, _) in &found {
            assert_eq!(got, contract, "case {n} ({words}): {found:?}");
        }
        assert!(
            found
                .iter()
                .any(|(_, at, message)| at == path && message.contains(words)),
            "case {n}: wanted {path}: …{words}… in {found:?}"
        );
    }
}

/// The seed and the enforced layer of a tree that runs the merge, with nothing wrong in them.
const SEED: &str = r#"{"model":"a model"}"#;
const RULE: &str = "privatenote";
const ENFORCED: &str = r#"{"theme":"dark","hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"\"$HOME/.claude/hooks/guard.sh\""}]}]},"permissions":{"allow":["one","two"],"deny":["three"]}}"#;

/// A tree with these layers and a task that runs `ws` with `words`, in the form that the tasks
/// of the switch have.
fn merging(name: &str, words: &str, seed: Option<&str>, enforced: Option<&str>) -> Tree {
    let tree = Tree::native(name);
    let windows = tree.read("config.windows.toml");
    let task = format!(
        "\n[tasks.claude-settings-win]\nrun_windows = '\"{{{{ tools[\"github:ArrushC/workstation\"].path }}}}\\ws.exe\" {words} || exit /b 0'\nrun = \"true\"\n"
    );
    // (Before the hooks, whose table is the last.)
    let hooks = "\n[bootstrap.hooks]";
    assert_eq!(windows.matches(hooks).count(), 1);
    tree.write(
        "config.windows.toml",
        &windows.replace(hooks, &format!("{task}{hooks}")),
    );
    for (which, text) in [("seed", seed), ("enforced", enforced)] {
        if let Some(text) = text {
            tree.write(&format!("dotfiles/claude/settings.{which}.json"), text);
        }
    }
    tree
}

/// Where a task runs the merge, layers that the merge would refuse, or that the look at the hook
/// files could not follow, are one finding each, with the name of the contract. The same layers
/// in a tree that does not run it are none of the gate's concern.
#[test]
fn a_tree_that_calls_the_merge_must_have_its_layers() {
    let good = merging("merge", "claude-settings", Some(SEED), Some(ENFORCED));
    assert_eq!(findings(&good), []);

    let hook = |command: &str| {
        format!(r#"{{"hooks":{{"Stop":[{{"hooks":[{{"command":"{command}"}}]}}]}}}}"#)
    };
    let quoted = hook(r#"\"$HOME/.claude/hooks/a.sh\""#);
    let tool = hook("tool");
    // Ours by its place, and in a form whose file cannot be read out of it.
    let unquoted = hook("$HOME/.claude/hooks/a.sh");
    // Beginning as it should, and in no place that the merge knows as ours.
    let elsewhere = hook(r#"\"$HOME/.claude/other/a.sh\""#);
    let cases = [
        // (No file, or no settings.)
        ("no-seed", None, Some(ENFORCED)),
        ("no-enforced", Some(SEED), None),
        ("a-list", Some("[]"), Some(ENFORCED)),
        ("a-list-2", Some(SEED), Some("[]")),
        ("not-json", Some(SEED), Some("{")),
        ("twice", Some(SEED), Some(r#"{"a":1,"a":2}"#)),
        // (The design's table of shapes that must never reach the merge, 4.4.)
        ("null-rules", Some("{}"), Some(r#"{"permissions":null}"#)),
        ("null-hooks", Some("{}"), Some(r#"{"hooks":null}"#)),
        ("null-env", Some("{}"), Some(r#"{"env":null}"#)),
        ("both", Some(r#"{"a":{"b":1}}"#), Some(r#"{"a":{"c":2}}"#)),
        ("not-ours", Some("{}"), Some(&tool[..])),
        // (Hooks.)
        ("event", Some("{}"), Some(r#"{"hooks":{"Stop":{}}}"#)),
        (
            "no-hooks",
            Some("{}"),
            Some(r#"{"hooks":{"Stop":[{"hooks":[]}]}}"#),
        ),
        ("unquoted", Some("{}"), Some(&unquoted[..])),
        ("elsewhere", Some("{}"), Some(&elsewhere[..])),
        // (Permission rules.)
        (
            "no-list",
            Some("{}"),
            Some(r#"{"permissions":{"allow":"privatenote"}}"#),
        ),
        (
            "no-text",
            Some("{}"),
            Some(r#"{"permissions":{"ask":[1]}}"#),
        ),
        (
            "again",
            Some("{}"),
            Some(r#"{"permissions":{"allow":["privatenote","privatenote"]}}"#),
        ),
        (
            "two-lists",
            Some("{}"),
            Some(r#"{"permissions":{"allow":["privatenote"],"deny":["privatenote"]}}"#),
        ),
    ];
    let mut wrong = Vec::new();
    for (name, seed, enforced) in cases {
        let tree = merging(name, "claude-settings", seed, enforced);
        let found = findings(&tree);
        let is_named = |(contract, path, _): &(String, String, String)| {
            contract == "claude settings" && path.starts_with("dotfiles/claude")
        };
        if found.len() != 1 || !is_named(&found[0]) {
            wrong.push(format!("{name}: {found:?}"));
        }
        // (No rule is printed.)
        if found.iter().any(|(_, _, message)| message.contains(RULE)) {
            wrong.push(format!("{name}: a rule is told: {found:?}"));
        }
        let tree = merging(name, "health", seed, enforced);
        let found = findings(&tree);
        if !found.is_empty() {
            wrong.push(format!("{name}, where nothing runs it: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let tree = merging("sound", "claude-settings", Some("{}"), Some(&quoted));
    assert_eq!(findings(&tree), []);
}

/// What becomes of a permission rule is a person's to say: a task that gives the merge any word,
/// or words that are only known when it runs, is a finding, and it names the task.
#[test]
fn a_task_never_answers_for_a_person() {
    for words in [
        "--compare",
        "--keep-rules 12345678",
        "--drop-rules 12345678",
        "--adopt-rules 12345678",
    ] {
        let words = format!("claude-settings {words}");
        let tree = merging("answers", &words, Some(SEED), Some(ENFORCED));
        let found = findings(&tree);
        assert!(
            matches!(&found[..], [(contract, path, _)]
                if contract == "claude settings" && path.contains("claude-settings-win")),
            "{words}: {found:?}"
        );
    }
    // An action of the palette's, which a person starts, but not with an answer of the catalogue's.
    let tree = merging("action", "claude-settings", Some(SEED), Some(ENFORCED));
    let actions = tree.read("scripts/ws/actions.toml");
    let with = |words: &str| {
        let action = format!(
            "\n[[action]]\nid = \"merge\"\ntitle = \"Merge\"\ndesc = \"Merge the settings\"\ngroup = \"config\"\nkind = \"change\"\nws = [\"claude-settings\"{words}]\n"
        );
        tree.write("scripts/ws/actions.toml", &format!("{actions}{action}"));
        findings(&tree)
    };
    assert_eq!(with(""), []);
    let found = with(", \"--keep-rules\", \"12345678\"");
    assert!(
        matches!(&found[..], [(contract, path, _)]
            if contract == "claude settings" && path.contains("actions.toml")),
        "{found:?}"
    );
    let tree = merging("rest", "claude-settings", Some(SEED), Some(ENFORCED));
    tree.write(
        "tasks/claude",
        "#!/usr/bin/env bash\n\"$HOME/.local/bin/ws\" claude-settings \"$@\"\n",
    );
    let found = findings(&tree);
    assert!(
        matches!(&found[..], [(contract, path, _)]
            if contract == "claude settings" && path.contains("tasks/claude")),
        "{found:?}"
    );
}

#[test]
fn what_is_not_a_call_is_not_checked() {
    // Comments and prose that mention ws, and `ws` given its arguments at run time.
    let tree = Tree::transitional("prose");
    tree.write(
        "tasks/chatty",
        "#!/bin/sh\n# ws.py exits 3; ws frobnicate would not exist\necho \"then run ws reconcile, or ws nonsense\"\ntest -f scripts/ws/ws.py\n",
    );
    tree.replace(
        "dotfiles/zshrc.tera",
        "wsh() {",
        "# ws templates are rendered by mise\necho \"ws owns the palette\"\nwsx() { ws \"$@\"; }\nwsh() {",
    );
    assert_eq!(findings(&tree), []);
}

#[test]
fn the_findings_are_printed_one_a_line_and_the_exit_status_is_1() {
    let tree = Tree::transitional("printed");
    tree.remove("tasks/update");
    tree.replace("scripts/ws/wslib/baseline.py", "VERSION = 1", "VERSION = 2");
    let out = check(&tree.dir, false);
    assert_eq!(out.status.code(), Some(1));
    let printed = String::from_utf8_lossy(&out.stdout);
    assert_eq!(printed.lines().count(), 2, "{printed}");
    assert!(
        printed.contains("update entry: tasks/update: "),
        "{printed}"
    );
    assert!(
        printed.contains("state format: scripts/ws/wslib/baseline.py: "),
        "{printed}"
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("cannot operate"),
        "{out:?}"
    );
}

fn real_checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn the_real_checkout_passes() {
    let out = check(&real_checkout(), false);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The tree the pin PR proposes: the real checkout with the tool line the pin script writes.
#[test]
fn the_real_checkout_with_a_pin_passes() {
    let real = real_checkout();
    let tree = Tree::empty("real-pinned");
    fn copy(from: &Path, to: &Path) {
        if from.is_dir() {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let name = entry.file_name();
                if name != "__pycache__" {
                    copy(&entry.path(), &to.join(name));
                }
            }
        } else {
            std::fs::copy(from, to).unwrap();
        }
    }
    for part in [
        "config.toml",
        "config.linux.toml",
        "config.windows.toml",
        "tasks",
        "scripts/ws",
        "dotfiles/zshrc.tera",
        "dotfiles/bashrc.tera",
        "dotfiles/windows/Documents",
        "dotfiles/windows/AppData/Roaming/nushell",
        "dotfiles/local/bin",
        "dotfiles/claude",
        "crates/ws/src/dotfiles/store.rs",
    ] {
        let to = tree.dir.join(part);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        copy(&real.join(part), &to);
    }
    // The scripts the Windows hook tasks run, once the tree has them (stage 8): the gate
    // reads them where the tasks name them.
    for script in [
        ws::checkrepo::WINDOWS_SNAPSHOT_SCRIPT,
        ws::checkrepo::WINDOWS_RECORD_SCRIPT,
    ] {
        if real.join(script).is_file() {
            copy(&real.join(script), &tree.dir.join(script));
        }
    }
    assert_eq!(findings(&tree), [], "the copy alone");
    // The checkout as it is may pin the tool already (it does since stage 7.2) or not yet
    // (as it did before, and as a tree would again with the pin taken out). Both are made
    // here, whichever the checkout is: with this build's version pinned, and with no pin.
    let config = tree.read("config.toml").replace("\r\n", "\n");
    let pinned_already = config
        .lines()
        .any(|line| line.starts_with("\"github:ArrushC/workstation\" = "));
    let without: String = config
        .lines()
        .filter(|line| !line.starts_with("\"github:ArrushC/workstation\" = "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(!without.contains("ArrushC/workstation = "), "{without}");
    // After the `[tools]` line.
    let table = without.find("[tools]\n").expect("a [tools] table");
    let at = table + "[tools]\n".len();
    let version = env!("CARGO_PKG_VERSION");
    let with = format!(
        "{}{}\n{}",
        &without[..at],
        pin_line(version),
        &without[at..]
    );
    tree.write("config.toml", &without);
    let unpinned = findings(&tree);
    // With no pin the tree passes for as long as nothing in it runs the binary (until
    // stage 8); after that the only complaint there can be is the missing tool entry.
    assert!(
        unpinned
            .iter()
            .all(|(contract, _, _)| contract == "tool entry"),
        "without a pin: {unpinned:?}"
    );
    tree.write("config.toml", &with);
    assert_eq!(findings(&tree), [], "with the pin");
    assert!(
        pinned_already || unpinned.is_empty(),
        "an unpinned checkout that runs the binary: {unpinned:?}"
    );
    // And a pin that is wrong is caught in the real tree too.
    tree.replace(
        "config.toml",
        "version_prefix = \"ws-v\"",
        "version_prefix = \"\"",
    );
    assert_eq!(findings(&tree).len(), 1);
}

// --- ws activate --------------------------------------------------------------------------

struct Host {
    tree: Tree,
}

impl Host {
    /// A checkout that pins this build's version, with scratch places for the pointer and
    /// the state. `WS_ASSUME_RELEASE` makes the test build stand for a released one.
    fn pinning(name: &str, version: &str) -> Host {
        let tree = Tree::empty(name);
        tree.write(
            "repo/config.toml",
            &format!("[tools]\n{}\n", pin_line(version)),
        );
        Host { tree }
    }

    fn bin(&self) -> PathBuf {
        self.tree.dir.join("bin")
    }

    fn activate(&self, exe: &Path) -> Output {
        let mut command = Command::new(exe);
        command
            .arg("activate")
            .env("WS_REPO", self.tree.dir.join("repo"))
            .env("WS_POINTER_DIR", self.bin())
            .env("WS_STATE_DIR", self.tree.dir.join("state"))
            .env("HOME", &self.tree.dir)
            .env("USERPROFILE", &self.tree.dir)
            .env("WS_ASSUME_RELEASE", "1");
        // A binary this test has just copied can be "text file busy" for a moment while
        // another test thread is starting a process: wait for that to pass.
        for _ in 0..200 {
            match command.output() {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                other => return other.unwrap(),
            }
        }
        panic!("{} stayed busy", exe.display());
    }
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[cfg(unix)]
#[test]
fn activate_is_atomic_and_idempotent() {
    let host = Host::pinning("activate", env!("CARGO_PKG_VERSION"));
    let exe = Path::new(WS).canonicalize().unwrap();
    let out = host.activate(&exe);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert!(said(&out).contains("now names ws"), "{}", said(&out));
    let link = host.bin().join("ws");
    assert_eq!(std::fs::read_link(&link).unwrap(), exe);
    // The pointer is the program.
    let version = Command::new(&link).arg("--version").output().unwrap();
    assert!(
        String::from_utf8_lossy(&version.stdout).starts_with("ws "),
        "{version:?}"
    );
    // Again, and again: nothing is written, nothing is left beside it.
    let before = link.symlink_metadata().unwrap().modified().unwrap();
    for _ in 0..3 {
        let out = host.activate(&exe);
        assert_eq!(out.status.code(), Some(0), "{}", said(&out));
        assert!(said(&out).contains("already active"), "{}", said(&out));
    }
    assert_eq!(link.symlink_metadata().unwrap().modified().unwrap(), before);
    assert_eq!(listing(&host.bin()), ["ws"]);
    // Many at once: each renames a whole link into place, so the pointer is never missing
    // and never half made.
    std::fs::remove_file(&link).unwrap();
    let racers: Vec<_> = (0..8)
        .map(|_| {
            let (bin, repo, state, home, exe) = (
                host.bin(),
                host.tree.dir.join("repo"),
                host.tree.dir.join("state"),
                host.tree.dir.clone(),
                exe.clone(),
            );
            std::thread::spawn(move || {
                Command::new(exe)
                    .arg("activate")
                    .env("WS_REPO", repo)
                    .env("WS_POINTER_DIR", bin)
                    .env("WS_STATE_DIR", state)
                    .env("HOME", home)
                    .env("WS_ASSUME_RELEASE", "1")
                    .output()
                    .unwrap()
            })
        })
        .collect();
    for racer in racers {
        let out = racer.join().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    }
    assert_eq!(std::fs::read_link(&link).unwrap(), exe);
    assert_eq!(listing(&host.bin()), ["ws"]);
}

#[cfg(unix)]
#[test]
fn activate_moves_its_own_pointer_and_only_its_own() {
    // An "older version": the same program under another path, activated first.
    let host = Host::pinning("activate-moves", env!("CARGO_PKG_VERSION"));
    let old = host.tree.dir.join("installs/0.0.1/ws");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::copy(WS, &old).unwrap();
    let old = old.canonicalize().unwrap();
    assert_eq!(host.activate(&old).status.code(), Some(0));
    assert_eq!(std::fs::read_link(host.bin().join("ws")).unwrap(), old);
    // The new one takes the pointer over: it is a link ws recorded making.
    let exe = Path::new(WS).canonicalize().unwrap();
    let out = host.activate(&exe);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(std::fs::read_link(host.bin().join("ws")).unwrap(), exe);
    // The record lost, the link still ours by what it names: nothing to do, and said so.
    std::fs::remove_file(host.tree.dir.join("state/ws-pointer")).unwrap();
    assert!(said(&host.activate(&exe)).contains("already active"));
    // The record lost and the link naming another version: not provably ours, so refused.
    std::fs::remove_file(host.tree.dir.join("state/ws-pointer")).unwrap();
    let out = host.activate(&old);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("which ws did not put there"),
        "{}",
        said(&out)
    );
    assert_eq!(std::fs::read_link(host.bin().join("ws")).unwrap(), exe);
}

/// A copy of this build under `installs/<name>/`, standing for another install of the
/// pinned version. A few bytes are added at its end, which a program ignores and which
/// make it another file: on Windows the pointer is known by its content.
fn another_install(host: &Host, name: &str) -> PathBuf {
    let exe = host
        .tree
        .dir
        .join("installs")
        .join(name)
        .join(if cfg!(windows) { "ws.exe" } else { "ws" });
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    let mut bytes = std::fs::read(WS).unwrap();
    bytes.extend_from_slice(format!("\ninstall {name}\n").as_bytes());
    std::fs::write(&exe, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    exe
}

/// Which of `exes` the pointer is now: the link's target on Linux, the copy's content on
/// Windows. And that the record names exactly that one.
fn pointed(host: &Host, exes: &[PathBuf]) -> usize {
    let record = std::fs::read_to_string(host.tree.dir.join("state/ws-pointer")).unwrap();
    #[cfg(unix)]
    {
        let target = std::fs::read_link(host.bin().join("ws")).unwrap();
        assert_eq!(record.trim_end(), target.to_str().unwrap());
        exes.iter()
            .position(|exe| *exe == target)
            .unwrap_or_else(|| panic!("the pointer names {}", target.display()))
    }
    #[cfg(not(unix))]
    {
        let copy = std::fs::read(host.bin().join("ws.exe")).unwrap();
        use sha2::{Digest, Sha256};
        let hash: String = Sha256::digest(&copy)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(record, format!("sha256:{hash}\n"));
        exes.iter()
            .position(|exe| std::fs::read(exe).unwrap() == copy)
            .expect("the pointer is a copy of neither")
    }
}

#[test]
fn two_binaries_activated_at_once_never_leave_a_pointer_nobody_owns() {
    // Two installs of the pinned version, activated together, again and again. Whoever
    // wins, the pointer must be one the record names: either can be activated afterwards.
    // On both OSes: the link on Linux, the copy on Windows.
    let host = Host::pinning("activate-two", env!("CARGO_PKG_VERSION"));
    let exes = [another_install(&host, "a"), another_install(&host, "b")];
    let whole: &[&str] = if cfg!(windows) { &["ws.exe"] } else { &["ws"] };
    for round in 0..40 {
        std::thread::scope(|scope| {
            for exe in &exes {
                let host = &host;
                scope.spawn(move || {
                    let out = host.activate(exe);
                    assert_eq!(out.status.code(), Some(0), "round {round}: {}", said(&out));
                });
            }
        });
        pointed(&host, &exes);
        assert_eq!(listing(&host.bin()), whole, "round {round}");
    }
    for exe in &exes {
        let out = host.activate(exe);
        assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    }
}

/// The wait for another activation is bounded, on both OSes, and giving up changes nothing.
#[test]
fn an_activation_gives_up_when_the_lock_is_held_too_long() {
    let host = Host::pinning("activate-lock", env!("CARGO_PKG_VERSION"));
    let first = another_install(&host, "a");
    let second = another_install(&host, "b");
    let exes = [first.clone(), second.clone()];
    assert_eq!(host.activate(&first).status.code(), Some(0));
    let before = pointed(&host, &exes);
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .open(host.tree.dir.join("state/ws-pointer.lock"))
        .unwrap();
    lock.lock().unwrap();
    let started = std::time::Instant::now();
    let mut command = Command::new(&second);
    command
        .arg("activate")
        .env("WS_REPO", host.tree.dir.join("repo"))
        .env("WS_POINTER_DIR", host.bin())
        .env("WS_STATE_DIR", host.tree.dir.join("state"))
        .env("HOME", &host.tree.dir)
        .env("USERPROFILE", &host.tree.dir)
        .env("WS_ASSUME_RELEASE", "1")
        .env("WS_DEBUG_LOCK_WAIT_MS", "400");
    let out = loop {
        match command.output() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            other => break other.unwrap(),
        }
    };
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("another ws activate has held"),
        "{}",
        said(&out)
    );
    assert!(said(&out).contains("nothing was changed"), "{}", said(&out));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(pointed(&host, &exes), before);
    // Released: it goes through.
    drop(lock);
    let out = host.activate(&second);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_ne!(pointed(&host, &exes), before);
}

#[cfg(unix)]
#[test]
fn what_a_killed_activation_left_behind_is_cleared_or_said() {
    use std::os::unix::fs::PermissionsExt;
    let exe = Path::new(WS).canonicalize().unwrap();
    // A temporary link from a run that never finished: gone after the next activation.
    let host = Host::pinning("activate-stale", env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(host.bin()).unwrap();
    std::os::unix::fs::symlink("/nowhere", host.bin().join(".ws.ws-tmp-99999")).unwrap();
    // A file of that name that is not a link is somebody's, and stays.
    std::fs::write(host.bin().join(".ws.ws-tmp-notes"), "mine").unwrap();
    assert_eq!(host.activate(&exe).status.code(), Some(0));
    assert_eq!(listing(&host.bin()), [".ws.ws-tmp-notes", "ws"]);
    // A record that cannot be read: ws cannot tell whose the link is, and says that.
    let other = host.tree.dir.join("installs/other/ws");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::copy(WS, &other).unwrap();
    let record = host.tree.dir.join("state/ws-pointer");
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&record).is_err() {
        let out = host.activate(&other.canonicalize().unwrap());
        assert_eq!(out.status.code(), Some(1), "{}", said(&out));
        assert!(
            said(&out).contains("so ws cannot tell whether"),
            "{}",
            said(&out)
        );
        assert_eq!(std::fs::read_link(host.bin().join("ws")).unwrap(), exe);
    }
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[cfg(unix)]
#[test]
fn activate_refuses_a_foreign_file() {
    let exe = Path::new(WS).canonicalize().unwrap();
    // Somebody's own script, a directory, and a link to another program.
    let host = Host::pinning("activate-foreign-file", env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(host.bin()).unwrap();
    std::fs::write(host.bin().join("ws"), "#!/bin/sh\necho my own ws\n").unwrap();
    let out = host.activate(&exe);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("is not a link ws made"),
        "{}",
        said(&out)
    );
    assert_eq!(
        std::fs::read_to_string(host.bin().join("ws")).unwrap(),
        "#!/bin/sh\necho my own ws\n"
    );

    let host = Host::pinning("activate-foreign-dir", env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(host.bin().join("ws")).unwrap();
    assert_eq!(host.activate(&exe).status.code(), Some(1));
    assert!(host.bin().join("ws").is_dir());

    let host = Host::pinning("activate-foreign-link", env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(host.bin()).unwrap();
    std::os::unix::fs::symlink("/usr/bin/env", host.bin().join("ws")).unwrap();
    let out = host.activate(&exe);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("which ws did not put there"),
        "{}",
        said(&out)
    );
    assert_eq!(
        std::fs::read_link(host.bin().join("ws")).unwrap(),
        Path::new("/usr/bin/env")
    );
    assert_eq!(listing(&host.bin()), ["ws"]);
    assert!(!host.tree.dir.join("state/ws-pointer").exists()); // nothing claimed either
}

#[test]
fn activate_refuses_when_not_the_pin() {
    let exe = Path::new(WS).canonicalize().unwrap();
    for (pin, words) in [
        ("99.0.0", "is not the version this checkout pins (99.0.0)"),
        ("0.0.1", "is not the version this checkout pins (0.0.1)"),
    ] {
        let host = Host::pinning("activate-not-pin", pin);
        let out = host.activate(&exe);
        assert_eq!(out.status.code(), Some(1), "{}", said(&out));
        assert!(said(&out).contains(words), "{}", said(&out));
        assert!(
            said(&out).contains("mise -C ~ run update"),
            "{}",
            said(&out)
        );
        assert_eq!(listing(&host.bin()), Vec::<String>::new());
    }
    // A checkout that pins nothing.
    let host = Host::pinning("activate-no-pin", "0.1.0");
    host.tree.write("repo/config.toml", "[tools]\njq = \"1\"\n");
    let out = host.activate(&exe);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(said(&out).contains("pins no ws"), "{}", said(&out));
    // A development build, whatever is pinned.
    let host = Host::pinning("activate-dev", env!("CARGO_PKG_VERSION"));
    let out = Command::new(&exe)
        .arg("activate")
        .env("WS_REPO", host.tree.dir.join("repo"))
        .env("WS_POINTER_DIR", host.bin())
        .env("WS_STATE_DIR", host.tree.dir.join("state"))
        .env_remove("WS_ASSUME_RELEASE")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("development build is never activated"),
        "{}",
        said(&out)
    );
    assert_eq!(listing(&host.bin()), Vec::<String>::new());
    // And it takes no argument.
    let out = Command::new(&exe)
        .args(["activate", "now"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

/// The Windows pointer through the program, on Windows: a copy that is the program, in a
/// directory whose name has spaces and characters outside ASCII, started by cmd and by
/// PowerShell, with its arguments and its exit status its own.
#[cfg(windows)]
#[test]
fn activate_puts_a_copy_that_runs_from_any_directory_name() {
    let host = Host::pinning(
        "activate win d\u{e9}j\u{e0} \u{7528}\u{6237}",
        env!("CARGO_PKG_VERSION"),
    );
    let exe = another_install(&host, "Jos\u{e9} \u{7528}\u{6237}");
    let out = host.activate(&exe);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(listing(&host.bin()), ["ws.exe"]);
    let copy = host.bin().join("ws.exe");
    assert_eq!(std::fs::read(&copy).unwrap(), std::fs::read(&exe).unwrap());
    assert!(said(&host.activate(&exe)).contains("already active"));
    // Started directly, by cmd and by PowerShell: the version, then a usage error (exit 2)
    // and a failing check (exit 1) with an argument that has a space, a `!`, a `%` and
    // characters outside ASCII in it. The argument comes back in the message, whole.
    let odd = host.tree.dir.join("no such d\u{ef}r \u{7528} 100% !");
    let direct = Command::new(&copy).arg("--version").output().unwrap();
    assert!(
        String::from_utf8_lossy(&direct.stdout).starts_with("ws "),
        "{direct:?}"
    );
    let failing = Command::new(&copy)
        .arg("check-repo")
        .arg(&odd)
        .output()
        .unwrap();
    assert_eq!(failing.status.code(), Some(1), "{failing:?}");
    assert!(
        String::from_utf8_lossy(&failing.stderr).contains("no such d\u{ef}r \u{7528} 100% !")
            || String::from_utf8_lossy(&failing.stdout)
                .contains("no such d\u{ef}r \u{7528} 100% !"),
        "{failing:?}"
    );
    let usage = Command::new(&copy)
        .args(["check-repo", "one", "two"])
        .output()
        .unwrap();
    assert_eq!(usage.status.code(), Some(2), "{usage:?}");
    // cmd takes its command as one string: with `/s`, everything between the first quote
    // and the last is the command, so a program path with spaces in it can be quoted.
    let by_cmd = {
        use std::os::windows::process::CommandExt;
        Command::new("cmd.exe")
            .args(["/d", "/s", "/c"])
            .raw_arg(format!(
                "\"\"{}\" check-repo \"one dir\" two!\"",
                copy.display()
            ))
            .output()
            .unwrap()
    };
    assert_eq!(by_cmd.status.code(), Some(2), "{by_cmd:?}");
    let script = "& $env:WS_COPY --version; if ($LASTEXITCODE -ne 0) { exit 90 }; & $env:WS_COPY check-repo $env:WS_ODD; exit $LASTEXITCODE";
    let by_pwsh = Command::new("pwsh")
        .args(["-NoProfile", "-Command", script])
        .env("WS_COPY", &copy)
        .env("WS_ODD", &odd)
        .output()
        .unwrap();
    assert_eq!(by_pwsh.status.code(), Some(1), "{by_pwsh:?}");
    assert!(
        String::from_utf8_lossy(&by_pwsh.stdout).contains("ws "),
        "{by_pwsh:?}"
    );
}

/// A copy that is running cannot be replaced where it stands on Windows. It is moved aside,
/// the new one moved in, and the old one cleared once it has stopped.
#[cfg(windows)]
#[test]
fn a_running_copy_is_moved_aside_for_the_new_one() {
    let host = Host::pinning("activate-win-running", env!("CARGO_PKG_VERSION"));
    let exes = [another_install(&host, "a"), another_install(&host, "b")];
    assert_eq!(host.activate(&exes[0]).status.code(), Some(0));
    let copy = host.bin().join("ws.exe");
    // The copy itself, running, and staying so: it waits for a lock this test holds, in a
    // state directory of its own.
    let waiting = host.tree.dir.join("state-waiting");
    std::fs::create_dir_all(&waiting).unwrap();
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(waiting.join("ws-pointer.lock"))
        .unwrap();
    lock.lock().unwrap();
    let mut running = Command::new(&copy)
        .arg("activate")
        .env("WS_REPO", host.tree.dir.join("repo"))
        .env("WS_POINTER_DIR", host.tree.dir.join("bin-elsewhere"))
        .env("WS_STATE_DIR", &waiting)
        .env("USERPROFILE", &host.tree.dir)
        .env("WS_ASSUME_RELEASE", "1")
        .env("WS_DEBUG_LOCK_WAIT_MS", "120000")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(
        running.try_wait().unwrap().is_none(),
        "the copy is not running"
    );
    // The other install is activated while it runs.
    let out = host.activate(&exes[1]);
    let left = listing(&host.bin());
    running.kill().unwrap();
    running.wait().unwrap();
    drop(lock);
    assert_eq!(out.status.code(), Some(0), "{}\n{left:?}", said(&out));
    assert_eq!(pointed(&host, &exes), 1);
    // Whatever was left beside it while the old one ran is this program's own temporary
    // name, and the next activation clears it.
    assert!(
        left.iter()
            .all(|name| name == "ws.exe" || name.starts_with(".ws.exe.ws-old-")),
        "{left:?}"
    );
    assert_eq!(host.activate(&exes[0]).status.code(), Some(0));
    assert_eq!(listing(&host.bin()), ["ws.exe"]);
    assert_eq!(pointed(&host, &exes), 0);
}

/// Somebody else's `ws.exe`, and what a killed activation left, through the program.
#[cfg(windows)]
#[test]
fn activate_leaves_a_foreign_copy_alone_and_finishes_an_interrupted_one() {
    let host = Host::pinning("activate-win-foreign", env!("CARGO_PKG_VERSION"));
    let exes = [another_install(&host, "a"), another_install(&host, "b")];
    std::fs::create_dir_all(host.bin()).unwrap();
    std::fs::write(host.bin().join("ws.exe"), "somebody's own ws.exe").unwrap();
    let out = host.activate(&exes[0]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(
        said(&out).contains("is not a copy ws put there"),
        "{}",
        said(&out)
    );
    assert_eq!(
        std::fs::read(host.bin().join("ws.exe")).unwrap(),
        b"somebody's own ws.exe"
    );
    assert!(!host.tree.dir.join("state/ws-pointer").exists());
    // An activation that died between moving the old copy aside and the new one in: no
    // `ws.exe`, the old copy and half a new one under temporary names.
    let host = Host::pinning("activate-win-interrupted", env!("CARGO_PKG_VERSION"));
    assert_eq!(host.activate(&exes[0]).status.code(), Some(0));
    std::fs::rename(
        host.bin().join("ws.exe"),
        host.bin().join(".ws.exe.ws-old-4242"),
    )
    .unwrap();
    std::fs::write(host.bin().join(".ws.exe.ws-tmp-4242"), "half").unwrap();
    let out = host.activate(&exes[1]);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(listing(&host.bin()), ["ws.exe"]);
    assert_eq!(pointed(&host, &exes), 1);
}

/// What the tree's Python hands to the ws program may be commands this binary runs and the
/// routes it serves that are not commands (the palette, `_preview`, the usage text).
#[test]
fn a_tree_whose_python_has_handed_over_the_routes_this_binary_serves_passes() {
    let tree = Tree::transitional("routes");
    tree.replace(
        "scripts/ws/wslib/core.py",
        "\"actions\"})",
        "\"actions\", \"health\", \"palette\", \"_preview\", \"usage\"})",
    );
    assert_eq!(findings(&tree), []);
    // A tree may run the preview callback by name; it is this binary's own.
    let tree = Tree::native("routes-native");
    tree.write("tasks/show", "#!/bin/sh\nws _preview \"$1\" 0\n");
    assert_eq!(findings(&tree), []);
}

/// From 0.2.0 this binary hands nothing to the Python, and the contract that held what it
/// handed over (the forwarding target: the script, its modules, the command lists and the
/// dispatch back, each there and readable) is gone from the gate with the forwarding. So
/// each breakage of the tree's Python that contract's cases made is no finding of this
/// binary's: the tree is one it can operate. (From 0.1.19, with nothing forwarded, the
/// contract already returned at once and these cases were held to no finding; they are
/// held to it here, by themselves.)
#[test]
fn a_tree_whose_python_is_broken_is_no_concern_of_this_binary() {
    /// What is broken, and how.
    type Breakage = (&'static str, fn(&Tree));
    let breakages: &[Breakage] = &[
        ("core.py removed", |t| t.remove("scripts/ws/wslib/core.py")),
        ("ws.py emptied", |t| {
            t.write("scripts/ws/ws.py", "# nothing here\n")
        }),
        ("resume left out of SUBCOMMANDS", |t| {
            t.replace("scripts/ws/wslib/cli.py", "\"resume\", ", "")
        }),
        ("resume ported", |t| {
            t.replace(
                "scripts/ws/wslib/core.py",
                "\"actions\"})",
                "\"actions\", \"resume\"})",
            )
        }),
        ("a route this binary never had", |t| {
            t.replace(
                "scripts/ws/wslib/core.py",
                "\"actions\"})",
                "\"actions\", \"teleport\"})",
            )
        }),
        ("PORTED over two lines", |t| {
            t.replace(
                "scripts/ws/wslib/core.py",
                "PORTED = frozenset({\"edit\", ",
                "PORTED = frozenset({\n    \"edit\", ",
            )
        }),
        ("PORTED commented out", |t| {
            t.replace("scripts/ws/wslib/core.py", "PORTED = ", "# PORTED = ")
        }),
        ("no dispatch back", |t| {
            t.replace(
                "scripts/ws/wslib/cli.py",
                "    if argv and argv[0] in core.BINARY_NATIVE and core.BINARY:",
                "    # core.BINARY_NATIVE used to be consulted here\n    if False:",
            )
        }),
    ];
    for (n, (what, breakage)) in breakages.iter().enumerate() {
        let tree = Tree::transitional(&format!("python-broken-{n}"));
        breakage(&tree);
        assert_eq!(findings(&tree), [], "{what}");
    }
}
