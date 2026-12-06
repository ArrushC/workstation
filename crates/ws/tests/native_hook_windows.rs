//! The stage 8 Windows hook wrappers (`tests/fixtures/hooks/ws-dotfiles-*.ps1`) under the
//! real, pinned mise on Windows: a real `mise bootstrap --only dotfiles` in a scratch home
//! whose config pins `ws` and declares the two hook tasks exactly as `check-repo` knows
//! them, with the pinned "release" standing in mise's own install directory.
//!
//! What it shows, as `native_hook.rs` does for Linux: provisioning stops, and the dotfile
//! is not written, whenever the snapshot fails or cannot run at all (PowerShell not
//! starting included); and the wrapper finds the pinned binary through mise, never through
//! the pointer. Every path here has a space and characters outside ASCII in it, the scratch
//! home and mise's install directory included, because the wrapper reads the install
//! directory from mise as text.
//!
//! Windows only. Without mise on `PATH` the tests are skipped, except in CI, where that is
//! a failure.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ws::checkrepo::{
    WINDOWS_RECORD_RUN, WINDOWS_RECORD_SCRIPT, WINDOWS_SNAPSHOT_RUN, WINDOWS_SNAPSHOT_SCRIPT,
};

const WS: &str = env!("CARGO_BIN_EXE_ws");
const FAKE: &str = env!("CARGO_BIN_EXE_wsfake");
const TOOL_DIR: &str = "installs/github-arrush-c-workstation/9.9.9";

fn mise() -> Option<PathBuf> {
    let found = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("mise.exe"))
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
        let dir = std::env::temp_dir().join(format!(
            "ws hook d\u{e9}j\u{e0} \u{7528}\u{6237} {}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let host = Host {
            dir,
            mise: mise.to_path_buf(),
        };
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooks");
        // mise on Windows asks the system for the home directory and takes no word from the
        // environment, so `~` in a dotfile target would be the runner's own profile. The
        // target is written out in full instead, inside the scratch home.
        let target = host
            .home()
            .join(".rc")
            .display()
            .to_string()
            .replace('\\', "/");
        host.write(
            "home/.config/mise/config.toml",
            &format!(
                "[settings]\nlocked = true\n\n[tools]\n\"github:ArrushC/workstation\" = {{ version = \"9.9.9\", version_prefix = \"ws-v\", platforms = {{ linux-x64 = {{ asset_pattern = \"ws-{{{{version}}}}-x86_64-unknown-linux-musl.tar.gz\" }}, windows-x64 = {{ asset_pattern = \"ws-{{{{version}}}}-x86_64-pc-windows-msvc.zip\" }} }} }}\n\n[dotfiles]\n\"{target}\" = {{ source = \"dotfiles/rc\", mode = \"copy\" }}\n\n[tasks.dotfiles-snapshot-win]\nrun_windows = '{WINDOWS_SNAPSHOT_RUN}'\nrun = \"true\"\n\n[tasks.dotfiles-baseline-win]\nrun_windows = '{WINDOWS_RECORD_RUN}'\nrun = \"true\"\n\n[bootstrap.hooks]\npre-dotfiles = \"mise run --skip-tools dotfiles-snapshot-win\"\npost-dotfiles = \"mise run --skip-tools dotfiles-baseline-win\"\n"
            ),
        );
        // The lock a pin PR carries, for a release that cannot be fetched: an install that
        // is attempted fails at once (nothing listens on that port).
        host.write(
            "home/.config/mise/mise.lock",
            "[[tools.\"github:ArrushC/workstation\"]]\nversion = \"9.9.9\"\nbackend = \"github:ArrushC/workstation\"\nspecifiers = [\"9.9.9\"]\n\n[tools.\"github:ArrushC/workstation\".options]\nasset_pattern = \"ws-{{ version }}-x86_64-pc-windows-msvc.zip\"\nversion_prefix = \"ws-v\"\n\n[tools.\"github:ArrushC/workstation\".\"platforms.windows-x64\"]\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\nurl = \"http://127.0.0.1:9/ws-9.9.9-x86_64-pc-windows-msvc.zip\"\n",
        );
        host.write("home/.config/mise/dotfiles/rc", "from the repo\n");
        for (path, name) in [
            (WINDOWS_SNAPSHOT_SCRIPT, "ws-dotfiles-snapshot.ps1"),
            (WINDOWS_RECORD_SCRIPT, "ws-dotfiles-baseline.ps1"),
        ] {
            host.write(
                &format!("home/.config/mise/{path}"),
                &std::fs::read_to_string(fixtures.join(name)).unwrap(),
            );
        }
        host
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn install_dir(&self) -> PathBuf {
        self.dir.join("data").join(TOOL_DIR)
    }

    /// Put a stand-in where mise keeps the pinned ws: it records how it was called and
    /// exits with `status`.
    fn pinned_ws(&self, status: i64) {
        std::fs::create_dir_all(self.install_dir()).unwrap();
        // Another test thread starting a process can hold the file for a moment.
        for attempt in 0.. {
            match std::fs::copy(FAKE, self.install_dir().join("ws.exe")) {
                Ok(_) => break,
                Err(error) if attempt < 100 => {
                    let _ = error;
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(error) => panic!("{error}"),
            }
        }
        self.write("fake/ws.exit", &status.to_string());
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        // The runner's own environment, with every place mise and ws keep things moved
        // into the scratch directory.
        command
            .env("USERPROFILE", self.home())
            .env("HOME", self.home())
            .env("LOCALAPPDATA", self.dir.join("local"))
            .env("APPDATA", self.dir.join("roaming"))
            // For the same reason `{{ xdg_config_home }}` in the tasks is given here: it is
            // where the scripts they run are.
            .env("XDG_CONFIG_HOME", self.home().join(".config"))
            .env_remove("MISE_ENV")
            .env_remove("MISE_GLOBAL_CONFIG_FILE")
            .env("MISE_CONFIG_DIR", self.home().join(".config").join("mise"))
            .env("MISE_DATA_DIR", self.dir.join("data"))
            .env("MISE_STATE_DIR", self.dir.join("mise-state"))
            .env("MISE_CACHE_DIR", self.dir.join("cache"))
            .env("MISE_YES", "1")
            .env("WS_REPO", self.home().join(".config").join("mise"))
            .env("WS_STATE_DIR", self.dir.join("ws-state"))
            .env("WSFAKE_DIR", self.dir.join("fake"))
            .env("NO_COLOR", "1")
            .current_dir(self.home());
        command
    }

    /// `mise bootstrap --only dotfiles`, as `ws apply` and an update run it.
    fn bootstrap(&self) -> Output {
        self.bootstrap_with(|_| {})
    }

    fn bootstrap_with(&self, change: impl FnOnce(&mut Command)) -> Output {
        let mut command = self.command(&self.mise);
        command.arg("-C").arg(self.home()).args([
            "bootstrap",
            "--only",
            "dotfiles",
            "--yes",
            "--force-dotfiles",
        ]);
        change(&mut command);
        command.output().unwrap()
    }

    /// How the pinned stand-in was called, one call a line.
    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.join("fake/ws.calls")).unwrap_or_default()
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
    host.pinned_ws(0);
    let out = host.bootstrap();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("from the repo\n"),
        "{}",
        said(&out)
    );
    // Both hooks ran the pinned binary, in order, with exactly these arguments: found
    // through mise in an install directory whose path is not ASCII.
    assert_eq!(
        host.calls(),
        "baseline\tsnapshot\nbaseline\trecord\n",
        "{}",
        said(&out)
    );
}

/// Every way the snapshot can fail to say "go ahead": the apply does not happen.
#[test]
fn a_snapshot_that_fails_or_cannot_start_stops_provisioning() {
    let Some(mise) = mise() else { return };
    // With each: whether the pinned binary is there to be asked. Where it is, it must have
    // been asked, so that the bootstrap failed because of its answer and not before it.
    type Arrange = fn(&Host);
    let cases: [(&str, bool, Arrange); 8] = [
        ("it exits 3: a file could not be backed up", true, |host| {
            host.pinned_ws(3)
        }),
        ("it exits 1: any other failure", true, |host| {
            host.pinned_ws(1)
        }),
        ("it exits 2: a usage error", true, |host| host.pinned_ws(2)),
        ("it ends as a killed program does", true, |host| {
            host.pinned_ws(-1073741510)
        }),
        ("it exits with a status above 255", true, |host| {
            host.pinned_ws(4096)
        }),
        (
            "the binary is missing from its install directory",
            false,
            |host| {
                std::fs::create_dir_all(host.install_dir()).unwrap();
            },
        ),
        ("the binary is there and is not a program", false, |host| {
            std::fs::create_dir_all(host.install_dir()).unwrap();
            std::fs::write(host.install_dir().join("ws.exe"), "not a program").unwrap();
        }),
        (
            "the pinned release is not installed and cannot be installed",
            false,
            |_| {},
        ),
    ];
    for (n, (what, asked, arrange)) in cases.into_iter().enumerate() {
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
        assert_eq!(
            host.calls(),
            if asked { "baseline\tsnapshot\n" } else { "" },
            "{what}: what the pinned binary was asked\n{}",
            said(&out)
        );
    }
}

/// PowerShell itself not starting is a failure of the check, not a pass: the task's own
/// `|| exit /b 3` is what holds then.
#[test]
fn powershell_that_cannot_be_started_stops_provisioning() {
    let Some(mise) = mise() else { return };
    let host = Host::new("no-pwsh", &mise);
    host.write("home/.rc", "a local edit\n");
    host.pinned_ws(0);
    // A PATH with mise and Windows on it and no pwsh.
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
    let path = std::env::join_paths([
        mise.parent().unwrap().to_path_buf(),
        windows.join("System32"),
        windows.clone(),
    ])
    .unwrap();
    let out = host.bootstrap_with(|command| {
        command.env("PATH", &path);
    });
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("a local edit\n"),
        "{}",
        said(&out)
    );
    assert_eq!(host.calls(), "", "{}", said(&out));
    // With PowerShell there again, the same host goes through.
    let out = host.bootstrap();
    assert!(out.status.success(), "{}", said(&out));
}

/// The wrapper runs every time, not once: a second bootstrap is checked like the first.
#[test]
fn the_snapshot_runs_on_every_bootstrap() {
    let Some(mise) = mise() else { return };
    let host = Host::new("again", &mise);
    host.pinned_ws(0);
    assert!(host.bootstrap().status.success());
    assert!(host.bootstrap().status.success());
    assert_eq!(
        host.calls().matches("baseline\tsnapshot").count(),
        2,
        "{}",
        host.calls()
    );
    // And a later failure stops it, though an earlier run succeeded.
    host.write("home/.rc", "edited since\n");
    host.pinned_ws(3);
    let out = host.bootstrap();
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("edited since\n"),
        "{}",
        said(&out)
    );
}

/// The pinned binary is found through mise each time. A pointer that would say "go ahead"
/// does not count, and a missing pointer does not matter.
#[test]
fn the_wrapper_does_not_depend_on_the_pointer() {
    let Some(mise) = mise() else { return };
    // The pointer is this build, which with nothing to back up would let the apply through;
    // the pinned one says stop. The pointer's directory is first on PATH.
    let host = Host::new("pointer-old", &mise);
    host.write("home/.rc", "a local edit\n");
    let pointer = host.dir.join("local").join("workstation").join("bin");
    std::fs::create_dir_all(&pointer).unwrap();
    std::fs::copy(WS, pointer.join("ws.exe")).unwrap();
    host.pinned_ws(3);
    let mut dirs = vec![pointer];
    dirs.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(dirs).unwrap();
    let out = host.bootstrap_with(|command| {
        command.env("PATH", &path);
    });
    assert!(!out.status.success(), "{}", said(&out));
    assert_eq!(
        host.deployed().as_deref(),
        Some("a local edit\n"),
        "{}",
        said(&out)
    );
    // It was the pinned one that was asked.
    assert_eq!(host.calls(), "baseline\tsnapshot\n", "{}", said(&out));
    // No pointer at all: the pinned binary runs all the same.
    let host = Host::new("pointer-none", &mise);
    host.pinned_ws(0);
    let out = host.bootstrap();
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(host.calls(), "baseline\tsnapshot\nbaseline\trecord\n");
}

/// With this build standing as the pinned release: the wrapper and the real `ws baseline
/// snapshot` together, as stage 8 will run them on Windows.
#[test]
fn the_real_binary_backs_up_or_stops_the_apply() {
    let Some(mise) = mise() else { return };
    let install = |host: &Host| {
        std::fs::create_dir_all(host.install_dir()).unwrap();
        std::fs::copy(WS, host.install_dir().join("ws.exe")).unwrap();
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
