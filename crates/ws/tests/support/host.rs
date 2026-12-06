//! A scratch host for the tests that run `ws` as a program: a home, a checkout, a state
//! directory and a stand-in mise. Shared by the test files that include it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const WS: &str = env!("CARGO_BIN_EXE_ws");
pub const FAKE: &str = env!("CARGO_BIN_EXE_wsfake");

/// Put the stand-in program in `dir` under `name`. A link on Unix, never a copy: a test
/// binary runs its tests on several threads, and an executable one thread has just written
/// can be "text file busy" when it is started while another thread is starting a process.
pub fn stand_in(dir: &Path, name: &str) -> PathBuf {
    #[cfg(unix)]
    {
        let path = dir.join(name);
        std::os::unix::fs::symlink(FAKE, &path).unwrap();
        path
    }
    #[cfg(not(unix))]
    {
        let path = dir.join(format!("{name}.exe"));
        std::fs::copy(FAKE, &path).unwrap();
        path
    }
}

pub struct Host {
    pub dir: PathBuf,
}

impl Host {
    pub fn new(name: &str) -> Host {
        let dir = std::env::temp_dir().join(format!("ws-baseline-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home/.config/mise/dotfiles")).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        stand_in(&dir.join("bin"), "mise");
        let host = Host { dir };
        host.mise_says("{\"files\": [], \"edits\": []}", 0);
        host
    }

    pub fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    pub fn repo(&self) -> PathBuf {
        self.home().join(".config/mise")
    }

    pub fn state(&self) -> PathBuf {
        self.dir.join("state")
    }

    pub fn write(&self, path: &Path, data: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    /// What `mise dot status --json` prints, and its exit status.
    pub fn mise_says(&self, status: &str, exit: u8) {
        std::fs::write(self.dir.join("status.json"), status).unwrap();
        // `mise dot diff` prints diff.txt when a test wrote one; `mise bootstrap` exits with
        // the number in bootstrap.code, or 0.
        let bootstrap =
            std::fs::read_to_string(self.dir.join("bootstrap.code")).unwrap_or_else(|_| "0".into());
        std::fs::write(
            self.dir.join("mise.rules"),
            // extra.rules, when a test wrote it, is asked first: a diff for one target, say.
            format!(
                "{}dot status --json\tstatus.json\t{exit}\ndot diff\tdiff.txt\t0\nbootstrap\t\t{}\n",
                std::fs::read_to_string(self.dir.join("extra.rules")).unwrap_or_default(),
                bootstrap.trim()
            ),
        )
        .unwrap();
    }

    /// Entries as (target, source under the repo, mode, state), with their config.toml.
    pub fn entries(&self, entries: &[(&str, &str, &str, &str)], exclude: &str) {
        let config = self.repo().join("config.toml");
        let mut toml = String::from("[dotfiles]\n");
        let mut files = Vec::new();
        for (target, source, mode, state) in entries {
            toml.push_str(&format!(
                "\"{target}\" = {{ source = \"{source}\", mode = \"{mode}\"{exclude} }}\n"
            ));
            let source = self.repo().join(source);
            files.push(serde_json::json!({
                "target": target, "source": source, "mode": mode, "state": state,
                "origin": {"config": config, "config_root": self.home(), "source": source},
            }));
        }
        std::fs::write(&config, toml).unwrap();
        self.mise_says(
            &serde_json::json!({"files": files, "edits": [], "history": {}}).to_string(),
            0,
        );
    }

    pub fn env(&self, command: &mut Command) {
        let mut path = vec![self.dir.join("bin")];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        command
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            .env("WS_REPO", self.repo())
            .env("WS_STATE_DIR", self.state())
            .env("WSFAKE_DIR", &self.dir)
            .env("NO_COLOR", "1")
            .env("WS_NONINTERACTIVE", "1")
            // Where this is the Python run by itself (the comparisons), it is to run its own
            // copy of a command, not look for a ws binary to hand it to: from stage 9.1 a
            // `ws.py` nobody's binary started sends a ported command to the pointer.
            .env("WS_PYTHON_COPY", "1")
            .env_remove("XDG_STATE_HOME")
            .env_remove("WS_BACKED_UP")
            .env_remove("WS_NO_BACKUP")
            .env_remove("WS_SELF")
            .env_remove("LD_LIBRARY_PATH")
            .stdin(Stdio::null());
    }

    pub fn ws(&self, args: &[&str]) -> Command {
        let mut command = Command::new(WS);
        command.args(args);
        self.env(&mut command);
        command
    }

    pub fn baseline(&self, action: &str) -> Seen {
        Seen::of(self.ws(&["baseline", action]).output().unwrap())
    }

    pub fn backup_sets(&self) -> Vec<(PathBuf, Vec<ws::dotfiles::backup::Entry>)> {
        ws::dotfiles::backup::backup_sets(&self.state().join("dotfiles"))
    }

    /// One managed file, recorded as in sync, then edited: the usual "local edit".
    pub fn with_a_local_edit(name: &str) -> Host {
        let host = Host::new(name);
        host.write(&host.repo().join("dotfiles/rc"), b"one\n");
        host.write(&host.home().join(".rc"), b"one\n");
        host.entries(&[("~/.rc", "dotfiles/rc", "copy", "applied")], "");
        assert_eq!(host.baseline("record").code, 0);
        host.write(&host.home().join(".rc"), b"one\nlocal\n");
        host.entries(&[("~/.rc", "dotfiles/rc", "copy", "differs")], "");
        host
    }

    /// A file where the backups directory goes: every backup fails, on any OS, even as root.
    pub fn break_backups(&self) {
        let _ = std::fs::remove_dir_all(self.state().join("dotfiles/backups"));
        self.write(&self.state().join("dotfiles/backups"), b"not a directory");
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug)]
pub struct Seen {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Seen {
    pub fn of(output: Output) -> Seen {
        Seen {
            code: output.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

pub fn python() -> Option<PathBuf> {
    let named = std::env::var_os("WS_TEST_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("python3"));
    let ok = Command::new(&named)
        .args([
            "-c",
            "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)",
        ])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python 3.11+: the comparison cannot be skipped in CI"
        );
        eprintln!("skipped: no Python 3.11+ to run the old implementation (set WS_TEST_PYTHON)");
    }
    ok.then_some(named)
}

/// The state directory as a list of facts, with times and set names left out: the index's
/// records, the blobs, and each backup set's entries with the content of each copy.
pub fn state_of(host: &Host) -> String {
    let root = host.state().join("dotfiles");
    let home = host.home().display().to_string();
    let mut facts = Vec::new();
    if let Ok(raw) = std::fs::read(root.join("baseline.json")) {
        let doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        for (key, record) in doc["files"].as_object().unwrap() {
            facts.push(format!(
                "record {key} {} {} {}",
                record["sha256"], record["entry"], record["how"]
            ));
        }
    }
    let mut blobs: Vec<String> = std::fs::read_dir(root.join("blobs"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    blobs.sort();
    facts.push(format!("blobs {}", blobs.join(" ")));
    for (dir, entries) in host.backup_sets() {
        let reason = dir.file_name().unwrap().to_string_lossy()[15..].to_string();
        let mut lines: Vec<String> = entries
            .iter()
            .map(|e| {
                let copy = std::fs::read(&e.backup).unwrap();
                let within = e.backup.replace(&dir.display().to_string(), "<set>");
                format!(
                    "  {} -> {within} [{}] mode {} {:?}",
                    e.original.replace(&home, "~"),
                    e.why,
                    e.mode,
                    copy
                )
            })
            .collect();
        lines.sort();
        facts.push(format!("set{reason}\n{}", lines.join("\n")));
    }
    facts.join("\n")
}

/// stdout with what differs from run to run made the same: the scratch directory and the
/// time in a backup set's name.
pub fn settled(host: &Host, text: &str) -> String {
    let text = text.replace(&host.dir.display().to_string(), "<scratch>");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("/backups/") {
        let (before, after) = rest.split_at(at + "/backups/".len());
        out.push_str(before);
        out.push_str("<time>");
        rest = &after[15.min(after.len())..];
    }
    out + rest
}

/// Run `command` at a prompt: wait for a yes/no question, run `meanwhile` while it waits,
/// then type `answer` (`None`: the input ends). The debug build's `WS_DEBUG_TTY` stands in
/// for the terminal.
pub fn prompted(mut command: Command, answer: Option<&str>, meanwhile: impl FnOnce()) -> Seen {
    use std::io::{Read, Write};
    command
        .env_remove("WS_NONINTERACTIVE")
        .env("WS_DEBUG_TTY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    let asked = |out: &[u8]| out.ends_with(b"[y/N] ") || out.ends_with(b"[Y/n] ");
    while !asked(&out) {
        match stdout.read(&mut byte) {
            Ok(1) => out.push(byte[0]),
            _ => break,
        }
    }
    assert!(
        asked(&out),
        "never asked: {}",
        String::from_utf8_lossy(&out)
    );
    meanwhile();
    let mut stdin = child.stdin.take().unwrap();
    if let Some(answer) = answer {
        stdin.write_all(answer.as_bytes()).unwrap();
    }
    drop(stdin);
    stdout.read_to_end(&mut out).unwrap();
    let mut err = Vec::new();
    child.stderr.take().unwrap().read_to_end(&mut err).unwrap();
    Seen {
        code: child.wait().unwrap().code().unwrap_or(-1),
        out: String::from_utf8_lossy(&out).into_owned(),
        err: String::from_utf8_lossy(&err).into_owned(),
    }
}

/// Every file under `dir`, by its path from there with forward slashes, with its content.
pub fn tree(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Ok(data) = std::fs::read(&path) {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, data);
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// How many times the stand-in mise was asked for something containing `what`.
pub fn calls(host: &Host, what: &str) -> usize {
    std::fs::read_to_string(host.dir.join("mise.calls"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.replace('\t', " ").contains(what))
        .count()
}
