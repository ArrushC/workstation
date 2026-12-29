//! What the tests of an interrupted replacement share (`interrupted.rs`, `interrupted_index.rs`,
//! `replacement.rs`; 0.3.1): a program run to its end within a deadline, the files that lie beside
//! one that is not there, what a directory holds, and the recovery command in a message, run as a
//! person would run it.
//!
//! **The recovery command is run by the test, on purpose.** It is what `ws` tells a person to do,
//! so it is what has to work. It is taken from the message as it is, given to a shell of the test's
//! own as one argument (never typed into a terminal, and never to a shell that somebody uses), and
//! that shell gets nothing of this process's environment: the world's home and state directory, and
//! no program but the `ws` that is tested and the system's own.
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

/// `line` for `shell`, not yet started: in the world at `root`, whose state directory is `state`, with
/// nothing of this process's environment, and with the `ws` that is tested and the system's own programs
/// as the only ones that have a name. (The recovery is a text for a shell so far, which starts some.)
pub fn as_a_person_would(shell: &Path, line: &str, root: &Path, state: &Path) -> Command {
    let mut command = Command::new(shell);
    let ws = Path::new(env!("CARGO_BIN_EXE_ws")).parent().unwrap();
    let home = root.join("home");
    command.env_clear().current_dir(root).env("PATH", ws);
    command.env("WS_STATE_DIR", state).env("HOME", &home);
    if cfg!(windows) {
        for name in ["SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.env("USERPROFILE", &home);
        for name in ["TEMP", "TMP", "APPDATA", "LOCALAPPDATA"] {
            command.env(name, root);
        }
        command.args(["-NoProfile", "-NonInteractive", "-Command", line]);
    } else {
        command.env("PATH", format!("{}:/usr/bin:/bin", ws.display()));
        command.args(["-c", line]);
    }
    command
}

/// The command in a message, run to its end.
pub fn recover(shell: &Path, line: &str, root: &Path, state: &Path) -> Ended {
    start(as_a_person_would(shell, line, root, state), "").finish()
}

/// What another program of the same account does with the copy that a recovery is making, which is found
/// at `at`, right before it gets its place; `theirs` is another whole registry or index. False: it was
/// not let.
type Meanwhile = (&'static str, fn(&Path, &[u8]) -> bool, Comes);

/// What comes of the recovery then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Comes {
    /// What was asked for is at its place.
    Done,
    /// Nothing is, and that is said.
    Refused,
    /// What was not asked for is (Linux alone: the file itself was written to), and that is said.
    Said,
}

const MEANWHILE: [Meanwhile; 5] = [
    ("nothing", |_, _| true, Comes::Done),
    (
        "another file takes its name",
        |at, theirs| {
            let other = at.with_file_name("theirs");
            std::fs::write(&other, theirs).unwrap();
            std::fs::rename(&other, at).is_ok()
        },
        Comes::Refused,
    ),
    (
        "it is removed",
        |at, _| std::fs::remove_file(at).is_ok(),
        Comes::Refused,
    ),
    (
        "it is moved, and another file has its name",
        |at, theirs| {
            let moved = std::fs::rename(at, at.with_file_name("moved")).is_ok();
            moved && std::fs::write(at, theirs).is_ok()
        },
        Comes::Done,
    ),
    (
        "it is written to",
        |at, theirs| std::fs::write(at, theirs).is_ok(),
        if cfg!(windows) {
            Comes::Done
        } else {
            Comes::Said
        },
    ),
];

/// Two whole ones that are different: `kept` is asked for by the line, and `theirs` is what another
/// program puts in its way, at each moment there is. What was not asked for never gets the place without
/// a word, and `kept` is never touched. `begin`: a world of its own for each case, in which `kept` was
/// interrupted: the file that is to be there, `kept` and the line; `name` is what cleans up.
pub fn another_whole_one_is_not_put_back<P>(
    theirs: &[u8],
    begin: impl Fn(&str) -> (P, PathBuf, PathBuf, String, PathBuf),
) {
    let shell = &shells()[0];
    let mut wrong = Vec::new();
    for (n, (what, act, comes)) in MEANWHILE.into_iter().enumerate() {
        let (_place, at, kept, line, root) = begin(&format!("between-{n}"));
        let (dir, name) = (
            at.parent().unwrap(),
            at.file_name().unwrap().to_str().unwrap(),
        );
        let asked = std::fs::read(&kept).unwrap();
        let before = left_for(dir, name);
        let state = root.join("state");
        let state = if dir.starts_with(&state) { &state } else { dir };
        // (The copy is written and waits for its place: for 0.4 s, which only a debug build does.)
        let mut command = as_a_person_would(shell, &line, &root, state);
        command.env("WS_DEBUG_REPLACE", format!("late:{name}"));
        let mut running = start(command, "");
        let copy = loop {
            let left = left_for(dir, name);
            if let Some(copy) = left.iter().find(|file| !before.contains(file)) {
                // (Whole, as it waits.)
                if std::fs::read(copy).is_ok_and(|bytes| bytes == asked) {
                    break copy.clone();
                }
            }
            assert!(
                running.child.try_wait().unwrap().is_none(),
                "{what}: it ended before"
            );
        };
        let was_let = act(&copy, theirs);
        let ended = running.finish();
        let there = std::fs::read(&at).ok();
        let holds = match comes {
            Comes::Done => ended.ok() && there.as_ref() == Some(&asked),
            Comes::Refused => !ended.ok() && there.is_none() && !ended.err.is_empty(),
            Comes::Said => {
                !ended.ok()
                    && there.as_deref() == Some(theirs)
                    && ended.err.contains("Look at it before ws is used")
            }
        };
        // (Windows does not let anyone write to it.)
        let is_let = !(cfg!(windows) && what == "it is written to");
        if !holds || was_let != is_let || std::fs::read(&kept).unwrap() != asked {
            println!("{what}: let: {was_let}; there: {there:?}; {ended:?}");
            wrong.push(what);
        }
        // What was refused works when nothing comes between.
        if comes == Comes::Refused {
            let again = recover(shell, &line, &root, state);
            assert!(again.ok(), "{what}: {again:?}");
            assert_eq!(std::fs::read(&at).unwrap(), asked, "{what}");
        }
    }
    // Before the line is run: the name that was looked at has the other one, and nothing has that digest.
    let (_place, at, kept, line, root) = begin("before");
    let dir = at.parent().unwrap();
    let state = root.join("state");
    let state = if dir.starts_with(&state) { &state } else { dir };
    let aside = root.join("aside");
    std::fs::rename(&kept, &aside).unwrap();
    std::fs::write(&kept, theirs).unwrap();
    let ended = recover(shell, &line, &root, state);
    assert!(!ended.ok() && !at.exists(), "{ended:?}");
    // And after it: what is at its place is another file than the one it was copied from.
    std::fs::rename(&aside, &kept).unwrap();
    let ended = recover(shell, &line, &root, state);
    assert!(ended.ok(), "{ended:?}");
    let asked = std::fs::read(&kept).unwrap();
    std::fs::write(&kept, theirs).unwrap();
    assert_eq!(std::fs::read(&at).unwrap(), asked);
    assert!(wrong.is_empty(), "these do not hold: {wrong:?}");
}

/// Two are put back in the same moment, `lines` of two whole ones: one of them is, and the other is told
/// that something is there.
pub fn only_one_of_two_is_put_back(
    at: &Path,
    kept: [&Path; 2],
    lines: [&str; 2],
    root: &Path,
    state: &Path,
) {
    let shell = &shells()[0];
    for n in 0..8 {
        let running = lines.map(|line| start(as_a_person_would(shell, line, root, state), ""));
        let ended = running.map(Running::finish);
        assert_ne!(ended[0].ok(), ended[1].ok(), "{ended:?}");
        let first = usize::from(ended[1].ok());
        assert_eq!(
            std::fs::read(at).unwrap(),
            std::fs::read(kept[first]).unwrap()
        );
        assert!(!ended[1 - first].err.is_empty(), "{ended:?}");
        std::fs::rename(at, root.join(format!("done-{n}"))).unwrap();
    }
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

/// `path` marked to be removed, which Windows does once the last handle is closed: until what is returned is
/// dropped its name is there, and nobody can open it or put anything in its place.
#[cfg(windows)]
pub fn being_removed(path: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
    };
    let mut options = std::fs::OpenOptions::new();
    let held = options
        .access_mode(DELETE)
        .share_mode(7)
        .open(path)
        .unwrap();
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: an open handle, and a structure of the size that is given.
    let marked = unsafe {
        SetFileInformationByHandle(
            held.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    assert_ne!(marked, 0, "{}", std::io::Error::last_os_error());
    held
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
