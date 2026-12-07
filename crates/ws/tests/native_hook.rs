//! The stage 8 hook wrappers (`src/hooks/`, the forms the binary embeds) under the real, pinned mise: a real
//! `mise bootstrap --only dotfiles` in a scratch home whose config pins `ws` and declares
//! the hooks, with the pinned "release" standing in mise's own install directory.
//!
//! What it shows: provisioning stops, and the dotfile is not written, whenever the snapshot
//! fails or cannot run at all; and the wrapper finds the pinned binary through mise, never
//! through `~/.local/bin/ws`. `checkrepo.rs` holds these same wrapper files equal to the
//! forms the binary accepts.
//!
//! Linux only (the wrappers are sh; the Windows form is not written yet). Without mise on
//! `PATH` the tests are skipped, except in CI, where that is a failure.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WS: &str = env!("CARGO_BIN_EXE_ws");
const TOOL_DIR: &str = "installs/github-arrush-c-workstation/9.9.9";

fn mise() -> Option<PathBuf> {
    let found = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("mise"))
            .find(|candidate| candidate.is_file())
    });
    if found.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "no mise on PATH: the hook wrappers cannot go untested in CI"
        );
        eprintln!("skipped: no mise on PATH");
    }
    found
}

struct Host {
    dir: PathBuf,
    mise: PathBuf,
}

impl Host {
    fn new(name: &str, mise: &Path) -> Host {
        let dir = std::env::temp_dir().join(format!("ws-hook-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let host = Host {
            dir,
            mise: mise.to_path_buf(),
        };
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hooks");
        host.write(
            "home/.config/mise/config.toml",
            "[settings]\nlocked = true\n\n[tools]\n\"github:ArrushC/workstation\" = { version = \"9.9.9\", version_prefix = \"ws-v\", platforms = { linux-x64 = { asset_pattern = \"ws-{{version}}-x86_64-unknown-linux-musl.tar.gz\" }, windows-x64 = { asset_pattern = \"ws-{{version}}-x86_64-pc-windows-msvc.zip\" } } }\n\n[dotfiles]\n\"~/.rc\" = { source = \"dotfiles/rc\", mode = \"copy\" }\n\n[bootstrap.hooks]\npre-dotfiles = \"mise run --skip-tools dotfiles-snapshot\"\npost-dotfiles = \"mise run --skip-tools dotfiles-baseline || true\"\n",
        );
        // The lock a pin PR carries, for a release that cannot be fetched: an install that
        // is attempted fails at once (nothing listens on that port).
        host.write(
            "home/.config/mise/mise.lock",
            "[[tools.\"github:ArrushC/workstation\"]]\nversion = \"9.9.9\"\nbackend = \"github:ArrushC/workstation\"\nspecifiers = [\"9.9.9\"]\n\n[tools.\"github:ArrushC/workstation\".options]\nasset_pattern = \"ws-{{ version }}-x86_64-unknown-linux-musl.tar.gz\"\nversion_prefix = \"ws-v\"\n\n[tools.\"github:ArrushC/workstation\".\"platforms.linux-x64\"]\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\nurl = \"http://127.0.0.1:9/ws-9.9.9-x86_64-unknown-linux-musl.tar.gz\"\n",
        );
        host.write("home/.config/mise/dotfiles/rc", "from the repo\n");
        for task in ["dotfiles-snapshot", "dotfiles-baseline"] {
            let to = host.dir.join("home/.config/mise/tasks").join(task);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(fixtures.join(task), &to).unwrap();
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        host
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn replace(&self, rel: &str, from: &str, to: &str) {
        let path = self.dir.join(rel);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{rel} has no {from:?}");
        let mode = std::fs::metadata(&path).unwrap().permissions();
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
        std::fs::set_permissions(&path, mode).unwrap();
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    /// Put `script` (a shell script) where mise keeps the pinned ws.
    fn pinned_ws(&self, script: &str) {
        let path = self.dir.join("data").join(TOOL_DIR).join("ws");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            format!("#!/bin/sh\necho \"pinned: $*\" >> \"$HOOK_LOG\"\n{script}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        let path = format!(
            "{}:/usr/local/bin:/usr/bin:/bin",
            self.mise.parent().unwrap().display()
        );
        command
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.home())
            .env("MISE_CONFIG_DIR", self.home().join(".config/mise"))
            .env("MISE_DATA_DIR", self.dir.join("data"))
            .env("MISE_STATE_DIR", self.dir.join("mise-state"))
            .env("MISE_CACHE_DIR", self.dir.join("cache"))
            .env("MISE_YES", "1")
            .env("WS_REPO", self.home().join(".config/mise"))
            .env("WS_STATE_DIR", self.dir.join("ws-state"))
            .env("HOOK_LOG", self.dir.join("hook.log"))
            .env("NO_COLOR", "1")
            .current_dir(self.home());
        command
    }

    /// `mise bootstrap --only dotfiles`, as `ws apply` and an update run it.
    fn bootstrap(&self) -> Output {
        self.command(&self.mise)
            .arg("-C")
            .arg(self.home())
            .args([
                "bootstrap",
                "--only",
                "dotfiles",
                "--yes",
                "--force-dotfiles",
            ])
            .output()
            .unwrap()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("hook.log")).unwrap_or_default()
    }

    fn deployed(&self) -> Option<String> {
        std::fs::read_to_string(self.home().join(".rc")).ok()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn said(out: &Output) -> String {
    format!(
        "exit {:?}\n{}{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn a_snapshot_that_succeeds_lets_the_apply_go_ahead() {
    let Some(mise) = mise() else { return };
    let host = Host::new("ok", &mise);
    host.pinned_ws("exit 0");
    let out = host.bootstrap();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("from the repo\n"),
        "{}",
        said(&out)
    );
    // Both hooks ran the pinned binary, in order, with exactly these arguments.
    assert_eq!(
        host.log(),
        "pinned: baseline snapshot\npinned: baseline record\n",
        "{}",
        said(&out)
    );
}

/// Every way the snapshot can fail to say "go ahead": the apply does not happen.
#[test]
fn a_snapshot_that_fails_or_cannot_start_stops_provisioning() {
    let Some(mise) = mise() else { return };
    type Arrange = fn(&Host);
    let cases: [(&str, Arrange); 8] = [
        ("it exits 3: a file could not be backed up", |host| {
            host.pinned_ws("exit 3")
        }),
        ("it exits 1: any other failure", |host| {
            host.pinned_ws("exit 1")
        }),
        ("it exits 2: a usage error", |host| host.pinned_ws("exit 2")),
        ("it is killed", |host| host.pinned_ws("kill -KILL $$")),
        ("it is terminated", |host| host.pinned_ws("kill -TERM $$")),
        ("the binary is missing from its install directory", |host| {
            std::fs::create_dir_all(host.dir.join("data").join(TOOL_DIR)).unwrap();
        }),
        ("the binary is there and cannot be executed", |host| {
            host.pinned_ws("exit 0");
            let path = host.dir.join("data").join(TOOL_DIR).join("ws");
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }),
        (
            "the pinned release is not installed and cannot be installed",
            |_| {},
        ),
    ];
    for (n, (what, arrange)) in cases.into_iter().enumerate() {
        let host = Host::new(&format!("stop-{n}"), &mise);
        // A file an apply would overwrite, so there is something to lose.
        host.write("home/.rc", "a local edit\n");
        arrange(&host);
        let out = host.bootstrap();
        assert!(
            !out.status.success(),
            "{what}: the bootstrap went ahead\n{}",
            said(&out)
        );
        assert_eq!(
            host.deployed().as_deref(),
            Some("a local edit\n"),
            "{what}: the file was overwritten\n{}",
            said(&out)
        );
        assert!(
            !host.log().contains("baseline record"),
            "{what}: the apply ran\n{}",
            said(&out)
        );
    }
}

/// The wrapper runs every time, not once: a second bootstrap is checked like the first.
#[test]
fn the_snapshot_runs_on_every_bootstrap() {
    let Some(mise) = mise() else { return };
    let host = Host::new("again", &mise);
    host.pinned_ws("exit 0");
    assert!(host.bootstrap().status.success());
    assert!(host.bootstrap().status.success());
    assert_eq!(
        host.log().matches("pinned: baseline snapshot").count(),
        2,
        "{}",
        host.log()
    );
    // And a later failure stops it, though an earlier run succeeded.
    host.write("home/.rc", "edited since\n");
    host.pinned_ws("exit 3");
    let out = host.bootstrap();
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("edited since\n"),
        "{}",
        said(&out)
    );
}

/// Why `check-repo` compares more than the wrapper's commands, and reads what surrounds
/// the hooks: each of these leaves the commands untouched, and under the real mise each one
/// lets the apply overwrite a file though the pinned ws says stop. Every one of them is a
/// tree `check-repo` refuses (`each_broken_contract_is_named` in tests/checkrepo.rs).
#[test]
fn what_the_gate_refuses_really_does_defeat_the_hook() {
    let Some(mise) = mise() else { return };
    let task = "home/.config/mise/tasks/dotfiles-snapshot";
    let config = "home/.config/mise/config.toml";
    type Defeat = fn(&Host, &str, &str);
    let defeats: [(&str, Defeat); 11] = [
        ("an interpreter line that runs nothing", |host, task, _| {
            host.replace(task, "#!/bin/bash", "#!/bin/true")
        }),
        (
            "a directive that makes mise skip the task once it has run",
            |host, task, _| {
                let script = host.dir.join(task);
                host.replace(
                    task,
                    "#MISE hide=true",
                    &format!("#MISE hide=true\n#MISE sources=[\"{}\"]", script.display()),
                )
            },
        ),
        (
            "a setting that tells mise to skip the task",
            |host, _, config| {
                host.replace(
                    config,
                    "[settings]\n",
                    "[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n",
                )
            },
        ),
        (
            "the same setting in a config ws does not read",
            |host, _, _| {
                host.write(
                    "home/.config/mise/conf.d/extra.toml",
                    "[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n",
                )
            },
        ),
        (
            "another mise put in front of the real one",
            |host, _, config| {
                // It answers `where` with a directory whose ws always says "go ahead".
                let fake = host.dir.join("fake");
                host.write("fake/ws", "#!/bin/sh\nexit 0\n");
                host.write(
                    "fake/mise",
                    &format!(
                        "#!/bin/sh\ncase \"$*\" in *where*) echo {} ;; esac\nexit 0\n",
                        fake.display()
                    ),
                );
                for name in ["ws", "mise"] {
                    std::fs::set_permissions(
                        fake.join(name),
                        std::fs::Permissions::from_mode(0o755),
                    )
                    .unwrap();
                }
                host.replace(
                    config,
                    "[tools]",
                    &format!("[env]\n_.path = [\"{}\"]\n\n[tools]", fake.display()),
                );
            },
        ),
        (
            "a dotfile entry that copies a config into mise's own directory",
            |host, _, config| {
                host.write(
                    "home/.config/mise/dotfiles/skip.toml",
                    "[settings]\ntask.skip = [\"dotfiles-snapshot\"]\n",
                );
                host.replace(
                    config,
                    "[dotfiles]\n",
                    "[dotfiles]\n\"~/.config/mise/conf.d/x.toml\" = { source = \"dotfiles/skip.toml\", mode = \"copy\" }\n",
                )
            },
        ),
        (
            "a dotfile entry that copies another script over the pre-apply task",
            |host, _, config| {
                host.write("home/.config/mise/dotfiles/noop", "#!/bin/sh\nexit 0\n");
                host.replace(
                    config,
                    "[dotfiles]\n",
                    "[dotfiles]\n\"~/.config/mise/tasks/dotfiles-snapshot\" = { source = \"dotfiles/noop\", mode = \"copy\" }\n",
                )
            },
        ),
        (
            "the same directive written `# MISE`, which mise reads too",
            |host, task, _| {
                let script = host.dir.join(task);
                host.replace(
                    task,
                    "#MISE hide=true",
                    &format!("#MISE hide=true\n# MISE sources=[\"{}\"]", script.display()),
                )
            },
        ),
        (
            "a table with no `run`, which mise lays over the script",
            |host, task, config| {
                let script = host.dir.join(task);
                host.replace(
                    config,
                    "[tools]",
                    &format!(
                        "[tasks.dotfiles-snapshot]\nsources = [\"{}\"]\n\n[tools]",
                        script.display()
                    ),
                )
            },
        ),
        (
            "a file bash runs before the script (BASH_ENV)",
            |host, _, config| {
                host.write("fake/env.sh", "exit 0\n");
                host.replace(
                    config,
                    "[tools]",
                    &format!(
                        "[env]\nBASH_ENV = \"{}\"\n\n[tools]",
                        host.dir.join("fake/env.sh").display()
                    ),
                )
            },
        ),
        (
            "the same variable in `[[env]]`, an array of tables",
            |host, _, config| {
                host.write("fake/env.sh", "exit 0\n");
                host.replace(
                    config,
                    "[tools]",
                    &format!(
                        "[[env]]\nBASH_ENV = \"{}\"\n\n[tools]",
                        host.dir.join("fake/env.sh").display()
                    ),
                )
            },
        ),
    ];
    for (n, (what, defeat)) in defeats.into_iter().enumerate() {
        let host = Host::new(&format!("defeat-{n}"), &mise);
        defeat(&host, task, config);
        // A first bootstrap in which the snapshot has nothing against the apply; then the
        // file is edited and the pinned ws says stop.
        host.pinned_ws("exit 0");
        let first = host.bootstrap();
        host.write("home/.rc", "a local edit\n");
        host.pinned_ws("exit 3");
        let out = host.bootstrap();
        let overwritten = host.deployed().as_deref() == Some("from the repo\n");
        assert!(
            out.status.success() && overwritten,
            "{what}: expected this to get past the hook under real mise (if mise has changed, \
             the gate's rule can be revisited)\nfirst: {}\nsecond: {}",
            said(&first),
            said(&out)
        );
    }
}

/// The pinned binary is found through mise each time. A pointer that says "go ahead" does
/// not count, and a missing pointer does not matter.
#[test]
fn the_wrapper_does_not_depend_on_the_pointer() {
    let Some(mise) = mise() else { return };
    // The pointer names an older ws that would let everything through; the pinned one stops.
    let host = Host::new("pointer-old", &mise);
    host.write("home/.rc", "a local edit\n");
    host.write(
        "home/.local/bin/ws",
        "#!/bin/sh\necho \"pointer: $*\" >> \"$HOOK_LOG\"\nexit 0\n",
    );
    std::fs::set_permissions(
        host.home().join(".local/bin/ws"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    host.pinned_ws("exit 3");
    let mut command = host.command(&host.mise);
    let path = format!(
        "{}:{}",
        host.home().join(".local/bin").display(),
        command
            .get_envs()
            .find(|(k, _)| *k == "PATH")
            .unwrap()
            .1
            .unwrap()
            .to_string_lossy()
    );
    command.env("PATH", path).arg("-C").arg(host.home()).args([
        "bootstrap",
        "--only",
        "dotfiles",
        "--yes",
        "--force-dotfiles",
    ]);
    let out = command.output().unwrap();
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("a local edit\n"),
        "{}",
        said(&out)
    );
    assert_eq!(host.log(), "pinned: baseline snapshot\n", "{}", said(&out));
    // No pointer at all (a first bootstrap): the pinned binary runs all the same.
    let host = Host::new("pointer-none", &mise);
    host.pinned_ws("exit 0");
    assert!(!host.home().join(".local/bin/ws").exists());
    let out = host.bootstrap();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        host.log(),
        "pinned: baseline snapshot\npinned: baseline record\n",
        "{}",
        said(&out)
    );
}

/// The same with this build of ws standing where mise keeps the pinned release: a real
/// snapshot, a real backup, and a real refusal when the backup cannot be written.
#[test]
fn the_real_binary_backs_up_or_stops_the_apply() {
    let Some(mise) = mise() else { return };
    let install = |host: &Host| {
        let to = host.dir.join("data").join(TOOL_DIR).join("ws");
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        // A link: an executable just copied can be "text file busy" under parallel tests.
        std::os::unix::fs::symlink(WS, &to).unwrap();
    };
    // A local edit with no baseline: backed up, then overwritten.
    let host = Host::new("real-ok", &mise);
    host.write("home/.rc", "a local edit\n");
    install(&host);
    let out = host.bootstrap();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("from the repo\n"),
        "{}",
        said(&out)
    );
    let sets = ws::dotfiles::backup::backup_sets(&host.dir.join("ws-state/dotfiles"));
    assert_eq!(sets.len(), 1, "{}", said(&out));
    assert_eq!(
        std::fs::read(&sets[0].1[0].backup).unwrap(),
        b"a local edit\n"
    );
    // And the baseline was recorded by the post hook.
    assert!(
        host.dir.join("ws-state/dotfiles/baseline.json").is_file(),
        "{}",
        said(&out)
    );

    // The backup cannot be written: exit 3 from the real binary, and the apply is stopped.
    let host = Host::new("real-stop", &mise);
    host.write("home/.rc", "a local edit\n");
    host.write("ws-state/dotfiles/backups", "not a directory");
    install(&host);
    let out = host.bootstrap();
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("a local edit\n"),
        "{}",
        said(&out)
    );
    assert!(
        said(&out).contains("PRE-APPLY BACKUP FAILED"),
        "{}",
        said(&out)
    );
}
