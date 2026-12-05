//! `ws activate`: point this host's `ws` at this binary.
//!
//! mise installs every version of `ws`; one pointer says which is the active one, for the
//! shells and for anything a person types (design 5.3). The pointer names a binary inside
//! mise's install directory and installs nothing itself. Provisioning does not depend on
//! it: the bootstrap hooks resolve the pinned binary through mise each time.
//!
//! - Linux: the symbolic link `~/.local/bin/ws`.
//! - Windows (no unprivileged links): `%LOCALAPPDATA%\workstation\bin\ws.path`, one line
//!   holding the path, and `ws.cmd` beside it for callers that are not a shell.
//!
//! Who may be activated: only a released binary whose version is exactly the one the
//! checkout pins. A development build never is; nor is a binary older or newer than the pin.
//!
//! What may be replaced: only a pointer this program wrote, and it keeps a record of what it
//! wrote (`<state>/ws-pointer`: the paths it has pointed at and not yet moved away from).
//! On Linux a symbolic link is ours when its target is in the record, or is already this
//! binary. On Windows `ws.path` is ours when the path it holds is in the record, or is
//! already this binary, and `ws.cmd` when it is byte for byte the launcher below. Anything
//! else there (a regular file where the link goes, a link to another program, a `ws.path`
//! or `ws.cmd` with other content, a directory) is somebody's own: it is refused and left
//! exactly as it was.
//!
//! One at a time: the whole of an activation, on either OS, holds a lock beside the record.
//! Another activation waits for it, for a bounded time, and then gives up having changed
//! nothing.
//!
//! How it is replaced: the record first names the old paths and the new one, then the new
//! link (or file) is made under a temporary name and renamed over the old, then the record
//! names the new one alone. A rename is all or nothing, so whenever this process dies the
//! pointer is the old one or the new one, whole, and it is one the record names: the next
//! activation finishes the job. That is a statement about a process dying. After a power
//! cut the directory entry may still be the old one; it is never a mixture. Running it
//! again is always safe, and when the pointer already names this binary nothing is written.
//!
//! What is not checked: that the binary lies inside mise's install directory. Whoever runs
//! `ws activate` chooses the binary by running it. On Windows the path recorded is the one
//! the binary was started by, so it must be started by its versioned path.
//!
//! Open, to settle before the pointer is put to use on Windows (stage 8): `ws.cmd` reads
//! `ws.path` in the console's code page, so a path with characters outside ASCII (a profile
//! named `José`) would be misread. Until that has a Unicode-safe answer such a path is
//! refused here, loudly, rather than written for the launcher to get wrong.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::core::{fs, paths};
use crate::version;

/// How long an activation waits for another to finish before it gives up.
pub const LOCK_WAIT: Duration = Duration::from_secs(30);

/// What `ws.cmd` holds: run the binary whose path is in `ws.path` beside it.
///
/// - `DisableDelayedExpansion`: a `!` in a path or an argument stays a `!`.
/// - `WS_EXE` is cleared first: with `ws.path` missing or empty, `set /p` would leave a
///   value inherited from the caller in place, and that would be run.
/// - Nothing after the last line, so its exit code is the launcher's. From another batch
///   file it must be run with `call`, as any batch file must.
pub const CMD: &str = concat!(
    "@echo off\r\n",
    "setlocal DisableDelayedExpansion\r\n",
    "set \"WS_EXE=\"\r\n",
    "set /p WS_EXE=<\"%~dp0ws.path\"\r\n",
    "if not defined WS_EXE (echo ws: ws.path names no binary: run mise run update-windows 1>&2 & exit /b 127)\r\n",
    "\"%WS_EXE%\" %*\r\n",
);

/// What an activation did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The pointer already named this binary: nothing was written.
    Already,
    /// The pointer was created, completed, or moved from another version.
    Written,
}

/// Where the pointer lives. `WS_POINTER_DIR` overrides the directory (tests, and a host
/// whose `~/.local/bin` is somewhere else).
pub fn directory() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("WS_POINTER_DIR").filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if cfg!(windows) {
        let base = match std::env::var_os("LOCALAPPDATA").filter(|dir| !dir.is_empty()) {
            Some(base) => PathBuf::from(base),
            None => paths::home()?.join("AppData").join("Local"),
        };
        Ok(base.join("workstation").join("bin"))
    } else {
        Ok(paths::home()?.join(".local").join("bin"))
    }
}

/// Why this binary may not be activated for `repo`, when it may not.
pub fn refusal(current: &str, is_dev: bool, pinned: Option<&str>) -> Option<String> {
    if is_dev {
        return Some(format!(
            "ws {current} is a development build, and a development build is never activated"
        ));
    }
    let Some(pinned) = pinned else {
        return Some("this checkout pins no ws, so there is no version to activate".to_string());
    };
    // Exactly the pin, as text: `0.1.6` is not `00.1.6`, `+0.1.6` or `0.1.6-rc1`. (A test
    // build that stands for a release carries `-dev`, and only that is set aside.)
    if current.strip_suffix("-dev").unwrap_or(current) == pinned {
        return None;
    }
    Some(format!(
        "ws {current} is not the version this checkout pins ({pinned}), so it is not activated: \
         run mise -C ~ run update"
    ))
}

/// The lock every activation holds from before it reads anything until it is done. It is
/// released when this is dropped (or the process ends, however it ends).
struct Held {
    _lock: std::fs::File,
}

/// Take the lock beside the record, waiting at most `wait` for another activation.
fn hold(record_at: &Path, wait: Duration) -> Result<Held> {
    if let Some(parent) = record_at.parent() {
        fs::private_dir(parent).with_context(|| format!("can't create {}", parent.display()))?;
    }
    let lock_path = record_at.with_extension("lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("can't open {}", lock_path.display()))?;
    let waited = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Held { _lock: lock }),
            Err(std::fs::TryLockError::WouldBlock) if waited.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(std::fs::TryLockError::WouldBlock) => bail!(
                "another ws activate has held {} for {} seconds; nothing was changed",
                lock_path.display(),
                wait.as_secs_f32().ceil()
            ),
            Err(std::fs::TryLockError::Error(error)) => {
                bail!("can't lock {} ({error})", lock_path.display())
            }
        }
    }
}

/// The paths `ws activate` has pointed at and not yet moved away from: the evidence that a
/// pointer found there is this program's own. A record that is there and cannot be read is
/// an error, never "nothing recorded": `at` is the pointer whose owner would then be unknown.
fn recorded(record_at: &Path, at: &Path) -> Result<Vec<PathBuf>> {
    match std::fs::read_to_string(record_at) {
        Ok(text) => Ok(text
            .lines()
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => bail!(
            "can't read {} ({error}), so ws cannot tell whether {} is its own",
            record_at.display(),
            at.display()
        ),
    }
}

fn record(path: &Path, targets: &[&Path]) -> Result<()> {
    let mut text = String::new();
    for target in targets {
        let Some(target) = target.to_str() else {
            bail!(
                "{} is not valid UTF-8, so it cannot be recorded",
                target.display()
            );
        };
        text.push_str(target);
        text.push('\n');
    }
    fs::atomic_write(path, text.as_bytes(), Some(fs::PRIVATE))
        .with_context(|| format!("can't write {}", path.display()))
}

/// The record with `exe` added: what the pointer may name while it is being moved.
fn with<'a>(ours: &'a [PathBuf], exe: &'a Path) -> Vec<&'a Path> {
    let mut both: Vec<&Path> = ours
        .iter()
        .map(PathBuf::as_path)
        .filter(|target| *target != exe)
        .collect();
    both.push(exe);
    both
}

/// Temporary files of this program's own naming (`<prefix><process id>`) left in `dir` by a
/// run that was killed. Called under the lock, when nobody else can be making one.
fn clear_leftovers(dir: &Path, prefix: &str, is_ours: impl Fn(&std::fs::Metadata) -> bool) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let numbered = entry
            .file_name()
            .to_string_lossy()
            .strip_prefix(prefix)
            .is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()));
        if numbered
            && entry
                .path()
                .symlink_metadata()
                .is_ok_and(|meta| is_ours(&meta))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn recordable(exe: &Path) -> Result<&str> {
    match exe.to_str() {
        Some(text) if !text.contains(['\r', '\n']) => Ok(text),
        _ => bail!(
            "the path of this binary is not valid UTF-8 or has a line break in it ({}), so it \
             cannot be recorded",
            exe.display()
        ),
    }
}

/// Point the symbolic link `dir/ws` at `exe`. `record_at` is where the paths this program
/// wrote are kept; `wait` is how long to wait for another activation.
#[cfg(unix)]
pub fn link(dir: &Path, exe: &Path, record_at: &Path, wait: Duration) -> Result<Outcome> {
    recordable(exe)?;
    let link = dir.join("ws");
    let _held = hold(record_at, wait)?;
    let ours = recorded(record_at, &link)?;
    match link.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => bail!("can't look at {} ({error})", link.display()),
        Ok(meta) if meta.is_symlink() => {
            let target = std::fs::read_link(&link)
                .with_context(|| format!("can't read the link {}", link.display()))?;
            if target == exe {
                // Make sure the record says so (a first run by hand, a lost state directory).
                if ours != [exe.to_path_buf()] {
                    record(record_at, &[exe])?;
                }
                return Ok(Outcome::Already);
            }
            if !ours.contains(&target) {
                bail!(
                    "{} is a link to {}, which ws did not put there. It is left alone: remove it \
                     yourself if ws should take its place, then run this again",
                    link.display(),
                    target.display()
                );
            }
        }
        Ok(_) => bail!(
            "{} exists and is not a link ws made. It is left alone: move it aside if ws should \
             take its place, then run this again",
            link.display()
        ),
    }
    std::fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
    record(record_at, &with(&ours, exe))?;
    clear_leftovers(dir, ".ws.ws-tmp-", |meta| meta.is_symlink());
    let temporary = dir.join(format!(".ws.ws-tmp-{}", std::process::id()));
    std::os::unix::fs::symlink(exe, &temporary)
        .with_context(|| format!("can't create a link in {}", dir.display()))?;
    if let Err(error) = std::fs::rename(&temporary, &link) {
        let _ = std::fs::remove_file(&temporary);
        bail!("can't put the link at {} ({error})", link.display());
    }
    record(record_at, &[exe])?;
    Ok(Outcome::Written)
}

/// Write `dir/ws.path` (the path of `exe`, one line) and `dir/ws.cmd`: the Windows form of
/// the pointer. It is plain files, so it is written and tested on every platform.
/// `record_at` and `wait` are as for `link`.
pub fn files(dir: &Path, exe: &Path, record_at: &Path, wait: Duration) -> Result<Outcome> {
    let text = recordable(exe)?;
    if !text.is_ascii() {
        bail!(
            "the path of this binary has characters outside ASCII ({text}), which ws.cmd would read \
             in the console's code page and get wrong: not activated"
        );
    }
    let (path_file, cmd_file) = (dir.join("ws.path"), dir.join("ws.cmd"));
    let _held = hold(record_at, wait)?;
    let ours = recorded(record_at, &path_file)?;
    // Both files are looked at before either is touched: a refusal leaves both as they were.
    for file in [&path_file, &cmd_file] {
        if file.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
            bail!(
                "{} exists and is not a file ws wrote. It is left alone: move it aside, then run \
                 this again",
                file.display()
            );
        }
    }
    let cmd_now =
        fs::read_bytes(&cmd_file).with_context(|| format!("can't read {}", cmd_file.display()))?;
    if cmd_now.as_deref().is_some_and(|now| now != CMD.as_bytes()) {
        bail!(
            "{} is not the launcher ws writes. It is left alone: move it aside if ws should take \
             its place, then run this again",
            cmd_file.display()
        );
    }
    let path_now = fs::read_bytes(&path_file)
        .with_context(|| format!("can't read {}", path_file.display()))?;
    let wanted = format!("{text}\r\n");
    let names_this = path_now.as_deref() == Some(wanted.as_bytes());
    if let Some(now) = &path_now
        && !names_this
    {
        // Ours only if it holds, exactly, one line this program recorded writing.
        let held = std::str::from_utf8(now)
            .ok()
            .and_then(|text| text.strip_suffix("\r\n"))
            .filter(|line| !line.contains(['\r', '\n']))
            .map(PathBuf::from);
        if !held.is_some_and(|path| ours.contains(&path)) {
            bail!(
                "{} is not a path file ws wrote. It is left alone: move it aside if ws should \
                 take its place, then run this again",
                path_file.display()
            );
        }
    }
    if names_this && cmd_now.is_some() {
        if ours != [exe.to_path_buf()] {
            record(record_at, &[exe])?;
        }
        return Ok(Outcome::Already);
    }
    std::fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
    record(record_at, &with(&ours, exe))?;
    clear_leftovers(dir, ".ws.path.ws-tmp-", |meta| meta.is_file());
    clear_leftovers(dir, ".ws.cmd.ws-tmp-", |meta| meta.is_file());
    // The path file first, then the launcher when there is none yet: a launcher never
    // exists without a path to read. (An existing launcher reads the path file each time,
    // so it starts the old binary until the rename and the new one after.) A run that dies
    // between the two leaves a path file the record names, and the next run adds the
    // launcher.
    if !names_this {
        fs::atomic_write(&path_file, wanted.as_bytes(), None)
            .with_context(|| format!("can't write {}", path_file.display()))?;
    }
    if cmd_now.is_none() {
        fs::atomic_write(&cmd_file, CMD.as_bytes(), None)
            .with_context(|| format!("can't write {}", cmd_file.display()))?;
    }
    record(record_at, &[exe])?;
    Ok(Outcome::Written)
}

pub fn main(args: &[OsString]) -> ExitCode {
    if let Some(arg) = args.first() {
        if arg == "-h" || arg == "--help" {
            println!(
                "usage: ws activate\n\nPoint this host's ws at this binary: ~/.local/bin/ws on Linux, \
                 ws.path and ws.cmd under\n%LOCALAPPDATA%\\workstation\\bin on Windows. Only the version the \
                 checkout pins is activated,\nand only a pointer ws wrote is replaced."
            );
            return ExitCode::SUCCESS;
        }
        eprintln!("usage: ws activate");
        return ExitCode::from(2);
    }
    let attempt = || -> Result<(Outcome, PathBuf)> {
        let repo = paths::repo()?;
        if let Some(why) = refusal(
            &version::current(),
            version::is_dev(),
            version::pinned(&repo).as_deref(),
        ) {
            bail!(why);
        }
        let exe = std::env::current_exe().context("can't tell where this binary is")?;
        if !exe.is_file() {
            bail!(
                "{} is not there any more (was it replaced while running?), so it is not activated",
                exe.display()
            );
        }
        let dir = directory()?;
        let record_at = paths::state_dir()?.join("ws-pointer");
        // Debug builds only (the tests' builds): a shorter wait, to show the limit.
        #[cfg(debug_assertions)]
        let wait = std::env::var("WS_DEBUG_LOCK_WAIT_MS")
            .ok()
            .and_then(|ms| ms.parse().ok())
            .map(Duration::from_millis)
            .unwrap_or(LOCK_WAIT);
        #[cfg(not(debug_assertions))]
        let wait = LOCK_WAIT;
        #[cfg(unix)]
        let outcome = link(&dir, &exe, &record_at, wait)?;
        #[cfg(not(unix))]
        let outcome = files(&dir, &exe, &record_at, wait)?;
        Ok((outcome, dir))
    };
    match attempt() {
        Ok((Outcome::Already, dir)) => {
            println!(
                "ws: already active: {} names ws {}",
                dir.display(),
                version::current()
            );
            ExitCode::SUCCESS
        }
        Ok((Outcome::Written, dir)) => {
            println!(
                "ws: active: {} now names ws {}",
                dir.display(),
                version::current()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ws activate: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    #[test]
    fn only_the_pinned_release_is_activated() {
        assert_eq!(refusal("0.2.0", false, Some("0.2.0")), None);
        assert!(
            refusal("0.2.0-dev", true, Some("0.2.0"))
                .unwrap()
                .contains("development build")
        );
        assert!(
            refusal("0.2.0", false, None)
                .unwrap()
                .contains("pins no ws")
        );
        for (mine, pin) in [
            ("0.1.9", "0.2.0"),
            ("0.3.0", "0.2.0"),
            ("0.2.0", "0.2"),
            ("0.2.0", "nonsense"),
            ("0.2.0", "+0.2.0"),
            ("0.2.0", "00.2.0"),
            ("0.2.0", "0.2.0-rc1"),
        ] {
            let why = refusal(mine, false, Some(pin)).unwrap();
            assert!(
                why.contains("is not the version this checkout pins"),
                "{why}"
            );
            assert!(why.contains("mise -C ~ run update"), "{why}");
        }
    }

    /// A scratch pointer directory and record.
    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir =
                std::env::temp_dir().join(format!("ws-pointer-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { dir }
        }

        fn bin(&self) -> PathBuf {
            self.dir.join("bin")
        }

        fn record(&self) -> PathBuf {
            self.dir.join("state").join("ws-pointer")
        }

        fn files(&self, exe: &str) -> Result<Outcome> {
            files(&self.bin(), Path::new(exe), &self.record(), WAIT)
        }

        fn listing(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(self.bin())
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
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const OLD: &str = "C:\\mise\\ws\\0.2.0\\ws.exe";
    const NEW: &str = "C:\\mise\\ws\\0.3.0\\ws.exe";

    #[test]
    fn the_file_pointer_is_written_once_and_moves_with_the_version() {
        let s = Scratch::new("files");
        assert_eq!(s.files(OLD).unwrap(), Outcome::Written);
        assert_eq!(
            std::fs::read(s.bin().join("ws.path")).unwrap(),
            format!("{OLD}\r\n").as_bytes()
        );
        assert_eq!(
            std::fs::read(s.bin().join("ws.cmd")).unwrap(),
            CMD.as_bytes()
        );
        assert_eq!(s.files(OLD).unwrap(), Outcome::Already);
        assert_eq!(s.files(NEW).unwrap(), Outcome::Written);
        assert_eq!(
            std::fs::read(s.bin().join("ws.path")).unwrap(),
            format!("{NEW}\r\n").as_bytes()
        );
        assert_eq!(
            std::fs::read_to_string(s.record()).unwrap(),
            format!("{NEW}\n")
        );
        // Nothing is left beside them.
        assert_eq!(s.listing(), ["ws.cmd", "ws.path"]);
    }

    #[test]
    fn a_path_the_launcher_would_misread_is_refused() {
        let s = Scratch::new("non-ascii");
        let error = s
            .files("C:\\Users\\Jos\u{e9}\\ws.exe")
            .unwrap_err()
            .to_string();
        assert!(error.contains("outside ASCII"), "{error}");
        assert!(s.files("C:\\x\ny\\ws.exe").is_err());
        assert_eq!(s.listing(), Vec::<String>::new());
    }

    /// Each foreign thing, alone: refused, and both files exactly as they were.
    #[test]
    fn neither_file_of_the_pointer_is_written_over_somebody_elses() {
        let untouched = |s: &Scratch, name: &str, content: &[u8], other: &str| {
            let error = s.files(NEW).unwrap_err().to_string();
            assert!(error.contains("It is left alone"), "{name}: {error}");
            assert_eq!(
                std::fs::read(s.bin().join(name)).unwrap(),
                content,
                "{name}"
            );
            assert!(
                !s.bin().join(other).exists(),
                "{other} was created beside a foreign {name}"
            );
            assert!(
                !s.record().exists(),
                "{name}: something was claimed in the record"
            );
        };
        // A launcher that is not ours.
        let s = Scratch::new("foreign-cmd");
        std::fs::create_dir_all(s.bin()).unwrap();
        std::fs::write(s.bin().join("ws.cmd"), "@echo my own launcher\r\n").unwrap();
        untouched(&s, "ws.cmd", b"@echo my own launcher\r\n", "ws.path");
        // A path file that is not ours: another path, a note, an empty file, two lines.
        for (n, content) in [
            &b"C:\\somebody\\else\\ws.exe\r\n"[..],
            b"my notes\n",
            b"",
            b"C:\\mise\\ws\\0.2.0\\ws.exe\r\nand more\r\n",
        ]
        .into_iter()
        .enumerate()
        {
            let s = Scratch::new(&format!("foreign-path-{n}"));
            std::fs::create_dir_all(s.bin()).unwrap();
            std::fs::write(s.bin().join("ws.path"), content).unwrap();
            untouched(&s, "ws.path", content, "ws.cmd");
        }
        // Our launcher beside somebody else's path file: still refused, launcher untouched.
        let s = Scratch::new("foreign-path-our-cmd");
        std::fs::create_dir_all(s.bin()).unwrap();
        std::fs::write(s.bin().join("ws.cmd"), CMD).unwrap();
        std::fs::write(s.bin().join("ws.path"), "C:\\other\\ws.exe\r\n").unwrap();
        assert!(
            s.files(NEW)
                .unwrap_err()
                .to_string()
                .contains("is not a path file ws wrote")
        );
        assert_eq!(
            std::fs::read(s.bin().join("ws.path")).unwrap(),
            b"C:\\other\\ws.exe\r\n"
        );
        // A directory where either file goes.
        for name in ["ws.path", "ws.cmd"] {
            let s = Scratch::new(&format!("dir-for-{name}"));
            std::fs::create_dir_all(s.bin().join(name)).unwrap();
            assert!(s.files(NEW).is_err());
            assert!(s.bin().join(name).is_dir());
            assert_eq!(s.listing(), [name]);
        }
    }

    /// A first activation that died between its two files, and one that died before the
    /// record was brought up to date: the next run finishes the job.
    #[test]
    fn an_interrupted_activation_is_finished_by_the_next() {
        // The path file written, the launcher not yet: the record names the path.
        let s = Scratch::new("interrupted-first");
        std::fs::create_dir_all(s.bin()).unwrap();
        std::fs::create_dir_all(s.record().parent().unwrap()).unwrap();
        std::fs::write(s.record(), format!("{NEW}\n")).unwrap();
        std::fs::write(s.bin().join("ws.path"), format!("{NEW}\r\n")).unwrap();
        assert_eq!(s.files(NEW).unwrap(), Outcome::Written);
        assert_eq!(s.listing(), ["ws.cmd", "ws.path"]);
        assert_eq!(s.files(NEW).unwrap(), Outcome::Already);
        // Moving from OLD to NEW, stopped before the rename: the record names both, the path
        // file still the old one.
        let s = Scratch::new("interrupted-move");
        assert_eq!(s.files(OLD).unwrap(), Outcome::Written);
        std::fs::write(s.record(), format!("{OLD}\n{NEW}\n")).unwrap();
        std::fs::write(s.bin().join(".ws.path.ws-tmp-4242"), "half").unwrap();
        assert_eq!(s.files(NEW).unwrap(), Outcome::Written);
        assert_eq!(
            std::fs::read(s.bin().join("ws.path")).unwrap(),
            format!("{NEW}\r\n").as_bytes()
        );
        assert_eq!(s.listing(), ["ws.cmd", "ws.path"]); // the leftover is gone
        // ...and stopped after it: the path file already the new one.
        std::fs::write(s.record(), format!("{NEW}\n{OLD}\n")).unwrap();
        assert_eq!(s.files(OLD).unwrap(), Outcome::Written);
        assert_eq!(
            std::fs::read_to_string(s.record()).unwrap(),
            format!("{OLD}\n")
        );
        // The record lost: a path file that already names this binary is accepted, one
        // that names another is not provably ours.
        std::fs::remove_file(s.record()).unwrap();
        assert_eq!(s.files(OLD).unwrap(), Outcome::Already);
        std::fs::remove_file(s.record()).unwrap();
        assert!(
            s.files(NEW)
                .unwrap_err()
                .to_string()
                .contains("is not a path file ws wrote")
        );
    }

    #[test]
    fn two_file_activations_at_once_leave_a_pointer_the_record_names() {
        let s = Scratch::new("files-race");
        for round in 0..60 {
            std::thread::scope(|scope| {
                for exe in [OLD, NEW] {
                    let s = &s;
                    scope.spawn(move || {
                        s.files(exe)
                            .unwrap_or_else(|error| panic!("round {round}: {error:#}"));
                    });
                }
            });
            let path = std::fs::read_to_string(s.bin().join("ws.path")).unwrap();
            let named = path.strip_suffix("\r\n").expect("one whole line");
            assert!(named == OLD || named == NEW, "round {round}: {path:?}");
            assert_eq!(
                std::fs::read_to_string(s.record()).unwrap(),
                format!("{named}\n"),
                "round {round}"
            );
            assert_eq!(s.listing(), ["ws.cmd", "ws.path"], "round {round}");
        }
        assert!(s.files(OLD).is_ok() && s.files(NEW).is_ok());
    }

    /// The wait for another activation is bounded, and giving up changes nothing.
    #[test]
    fn an_activation_gives_up_when_another_holds_the_lock_too_long() {
        let s = Scratch::new("lock-timeout");
        assert_eq!(s.files(OLD).unwrap(), Outcome::Written);
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(s.record().with_extension("lock"))
            .unwrap();
        lock.lock().unwrap();
        let started = Instant::now();
        let error = files(
            &s.bin(),
            Path::new(NEW),
            &s.record(),
            Duration::from_millis(300),
        )
        .unwrap_err()
        .to_string();
        let took = started.elapsed();
        assert!(error.contains("another ws activate has held"), "{error}");
        assert!(error.contains("nothing was changed"), "{error}");
        assert!(
            took >= Duration::from_millis(300) && took < Duration::from_secs(5),
            "{took:?}"
        );
        assert_eq!(
            std::fs::read(s.bin().join("ws.path")).unwrap(),
            format!("{OLD}\r\n").as_bytes()
        );
        #[cfg(unix)]
        {
            let error = link(
                &s.dir.join("links"),
                Path::new("/x/ws"),
                &s.record(),
                Duration::from_millis(300),
            )
            .unwrap_err()
            .to_string();
            assert!(error.contains("another ws activate has held"), "{error}");
            assert!(!s.dir.join("links").exists());
        }
        // Released: the next one goes through.
        drop(lock);
        assert_eq!(s.files(NEW).unwrap(), Outcome::Written);
    }
}
