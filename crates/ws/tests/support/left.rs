//! What the tests of an interrupted replacement share (`interrupted.rs`, `interrupted_index.rs`,
//! `replacement.rs`; 0.3.1): a program run to its end within a deadline, the files that lie beside
//! one that is not there, what a directory holds, and the recovery command in a message, run as a
//! person would run it.
//!
//! **The recovery command is run by the test, on purpose.** It is what `ws` tells a person to do,
//! so it is what has to work. It is taken from the message as it is, given to a shell of the test's
//! own as one argument (never typed into a terminal, and never to a shell that somebody uses), and
//! that shell gets nothing of this process's environment: a directory of the world as its working
//! directory and its home, and the system's own programs.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long one program may take before it is ended through its own handle and the test fails.
const LIMIT: Duration = Duration::from_secs(60);

/// What a program came to, its line endings made `\n`.
#[derive(Debug)]
pub struct Ended {
    /// `None`: a signal ended it (Unix).
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
    pub took: Duration,
}

impl Ended {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

/// A program of the test's own, started and not yet waited for.
pub struct Running {
    pub child: Child,
    started: Instant,
    out: Option<JoinHandle<String>>,
    err: Option<JoinHandle<String>>,
}

fn drain(mut pipe: impl Read + Send + 'static) -> Option<JoinHandle<String>> {
    Some(std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
    }))
}

/// Start `command`; `typed` is what its standard input holds.
pub fn start(mut command: Command, typed: &str) -> Running {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("{command:?} could not be started: {error}"));
    // (It may not read all of it, or any: that is not the test's failure.)
    let _ = child.stdin.take().unwrap().write_all(typed.as_bytes());
    Running {
        started: Instant::now(),
        out: drain(child.stdout.take().unwrap()),
        err: drain(child.stderr.take().unwrap()),
        child,
    }
}

impl Running {
    /// Wait for it. Past its deadline it is ended through its own handle, and the test fails.
    pub fn finish(mut self) -> Ended {
        let status = loop {
            match self.child.try_wait().expect("a child can be asked") {
                Some(status) => break status,
                None if self.started.elapsed() > LIMIT => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    panic!("it did not end within {LIMIT:?}: ended through its own handle");
                }
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        };
        let took = self.started.elapsed();
        Ended {
            code: status.code(),
            out: self.out.take().unwrap().join().unwrap(),
            err: self.err.take().unwrap().join().unwrap(),
            took,
        }
    }
}

impl Drop for Running {
    /// Only on a failing test's way out: it is ended through its own handle.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The files in `dir` that were to replace `name`, the older ones' names included, sorted.
pub fn left_for(dir: &Path, name: &str) -> Vec<PathBuf> {
    let start = format!(".{name}.ws-tmp-");
    let mut left: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&start))
        .map(|entry| entry.path())
        .collect();
    left.sort();
    left
}

/// What is at a path, without following a link or opening anything but an ordinary file: enough
/// to say afterwards that nothing was done to it.
pub fn what_is(path: &Path) -> String {
    let Ok(meta) = path.symlink_metadata() else {
        return "nothing".to_string();
    };
    let when = meta.modified().unwrap();
    let kind = meta.file_type();
    let id = ws::core::owned::identity(path).unwrap();
    if let Ok(target) = std::fs::read_link(path) {
        return format!("a link to {}, {id:?}", target.display());
    }
    if kind.is_dir() {
        return format!("a directory, {id:?}");
    }
    if !kind.is_file() {
        return format!("{kind:?}, {id:?}");
    }
    match std::fs::read(path) {
        Ok(bytes) => format!(
            "a file, {id:?}, {when:?}, {}",
            ws::dotfiles::store::sha(&bytes)
        ),
        Err(error) => format!("a file, {id:?}, {when:?}, not readable: {}", error.kind()),
    }
}

/// Everything below `dir` (`what_is` of each), but the locks, which come and go with a writer.
pub fn all_of(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut all = BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(next) = dirs.pop() {
        for entry in std::fs::read_dir(next).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.extension().is_some_and(|end| end == "lock") {
                continue;
            }
            all.insert(path.clone(), what_is(&path));
            if entry.file_type().unwrap().is_dir() {
                dirs.push(path);
            }
        }
    }
    all
}

/// The command that a message gives for putting `file` back: the line after the one that names it.
/// `None`: it gives none.
pub fn the_command(said: &str, file: &Path) -> Option<String> {
    let mut lines = said.lines();
    let named = format!("  {}", file.display());
    lines.find(|line| line.starts_with(&named))?;
    lines.next()?.strip_prefix("    ").map(str::to_string)
}

/// The shells that a person of this system may give the command to, by their whole path.
pub fn shells() -> Vec<PathBuf> {
    let named: Vec<PathBuf> = if cfg!(windows) {
        let below = |variable: &str, rest: &str| {
            PathBuf::from(std::env::var_os(variable).expect("the system says where it is"))
                .join(rest)
        };
        vec![
            below(
                "SystemRoot",
                r"System32\WindowsPowerShell\v1.0\powershell.exe",
            ),
            below("ProgramFiles", r"PowerShell\7\pwsh.exe"),
        ]
    } else {
        ["/usr/bin/sh", "/usr/bin/bash", "/usr/bin/zsh"]
            .map(PathBuf::from)
            .into()
    };
    let there: Vec<PathBuf> = named.into_iter().filter(|shell| shell.is_file()).collect();
    assert!(!there.is_empty(), "no shell to run the recovery with");
    there
}

/// `line` for `shell`, not yet started: in `place` (a directory of the world), with nothing of
/// this process's environment. `first`: a directory whose programs come before the system's.
pub fn as_a_person_would(shell: &Path, line: &str, place: &Path, first: Option<&Path>) -> Command {
    let mut command = Command::new(shell);
    command.env_clear().current_dir(place).env("HOME", place);
    if cfg!(windows) {
        for name in ["SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        for name in ["USERPROFILE", "TEMP", "TMP", "APPDATA", "LOCALAPPDATA"] {
            command.env(name, place);
        }
        command.args(["-NoProfile", "-NonInteractive", "-Command", line]);
    } else {
        let mut path = first
            .map(|dir| format!("{}:", dir.display()))
            .unwrap_or_default();
        path.push_str("/usr/bin:/bin");
        command.env("PATH", path).args(["-c", line]);
    }
    command
}

/// The command in a message, run to its end.
pub fn recover(shell: &Path, line: &str, place: &Path) -> Ended {
    start(as_a_person_would(shell, line, place, None), "").finish()
}

/// A link at `at` to `target` (a file, or a name that is not there). False: it cannot be made here
/// (Windows without the right to), which is said.
pub fn link(at: &Path, target: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, at);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(target, at);
    if let Err(error) = &made {
        println!("not shown here: a symbolic link cannot be made ({error})");
    }
    made.is_ok()
}

/// A junction at `at` to the directory `target`, made by `cmd /c mklink /J`; elsewhere a link.
pub fn link_to_directory(at: &Path, target: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("cmd");
        command.raw_arg(format!(
            "/S /C \"mklink /J \"{}\" \"{}\"\"",
            at.display(),
            target.display()
        ));
        let ended = start(command, "").finish();
        assert!(ended.ok() && at.symlink_metadata().is_ok(), "{ended:?}");
    }
}

/// Whether this process reads a file whatever its mode says (root): such a case cannot be made.
#[cfg(unix)]
pub fn reads_anything(scratch: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let probe = scratch.join("probe");
    std::fs::write(&probe, b"").unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o000)).unwrap();
    let read = std::fs::read(&probe).is_ok();
    std::fs::remove_file(&probe).unwrap();
    if read {
        println!("not shown here: this process reads a file whatever its mode says");
    }
    read
}
