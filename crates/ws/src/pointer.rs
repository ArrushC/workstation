//! `ws activate`: point this host's `ws` at this binary.
//!
//! mise installs every version of `ws`; one pointer says which is the active one, and
//! everything that runs `ws` goes through it (design 5.3). The pointer names a binary inside
//! mise's install directory and installs nothing itself.
//!
//! - Linux: the symbolic link `~/.local/bin/ws`.
//! - Windows (no unprivileged links): `%LOCALAPPDATA%\workstation\bin\ws.path`, one line
//!   holding the path, and `ws.cmd` beside it for callers that are not a shell.
//!
//! Who may be activated: only a released binary whose version is the one the checkout pins.
//! A development build never is; nor is a binary older or newer than the pin, so a pointer
//! always names the binary that matches the checkout it serves.
//!
//! What may be replaced: only a pointer this program wrote. On Linux that is a symbolic link
//! whose target is one `ws activate` recorded (`<state>/ws-pointer`); a regular file, a
//! directory, or a link to anything else at `~/.local/bin/ws` is somebody's own and is
//! refused, never overwritten. On Windows the directory is this program's own by name, and a
//! `ws.cmd` there with other content is refused.
//!
//! What is not checked: that the binary lies inside mise's install directory. Whoever runs
//! `ws activate` chooses the binary by running it; a copy of the pinned release elsewhere
//! would be activated too. On Windows the path recorded is the one the binary was started
//! by, so it must be started by its versioned path, not through a `latest` link. The
//! launcher reads `ws.path` as the console's code page reads it, so a path with characters
//! outside ASCII is refused here rather than written for `ws.cmd` to misread.
//!
//! How it is replaced: the new link (or file) is made under a temporary name beside the old
//! one and renamed over it. A rename is all or nothing, so whenever this process dies the
//! pointer is the old one or the new one, never missing and never half written. That is a
//! statement about a process dying. After a power cut the directory entry may still be the
//! old one; it is never a mixture. Running it again is always safe, and when the pointer
//! already names this binary nothing is written.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use crate::core::{fs, paths};
use crate::version;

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
    /// The pointer was created, or moved from another version.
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

/// The targets `ws activate` has pointed the link at and not yet moved away from: the
/// evidence that a link found there is this program's own.
#[cfg(unix)]
fn recorded(record: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(unix)]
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

/// Point the symbolic link `dir/ws` at `exe`. `record_at` is where the targets this program
/// wrote are kept.
#[cfg(unix)]
pub fn link(dir: &Path, exe: &Path, record_at: &Path) -> Result<Outcome> {
    if exe.to_str().is_none_or(|text| text.contains(['\r', '\n'])) {
        bail!(
            "the path of this binary is not valid UTF-8 or has a line break in it ({}), so it cannot be recorded",
            exe.display()
        );
    }
    let link = dir.join("ws");
    // One activation at a time: two of different binaries, each reading the record before
    // the other wrote it, could otherwise leave a link the record does not name, which no
    // later activation would replace.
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
    // Wait for another activation, but not for ever, and say what is waited for.
    let waited = std::time::Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock)
                if waited.elapsed() < std::time::Duration::from_secs(30) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::WouldBlock) => bail!(
                "another ws activate has held {} for 30 seconds; nothing was changed",
                lock_path.display()
            ),
            Err(std::fs::TryLockError::Error(error)) => {
                bail!("can't lock {} ({error})", lock_path.display())
            }
        }
    }
    let ours = match std::fs::read(record_at) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => bail!(
            "can't read {} ({error}), so ws cannot tell whether the link at {} is its own",
            record_at.display(),
            link.display()
        ),
        Ok(_) => recorded(record_at),
    };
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
    // The record names the old targets and the new one before the link moves, and only the
    // new one after: wherever this stops, the link that is there is one the record names.
    let mut both: Vec<&Path> = ours
        .iter()
        .map(PathBuf::as_path)
        .filter(|target| *target != exe)
        .collect();
    both.push(exe);
    record(record_at, &both)?;
    // Under the lock nobody else is making one: a temporary link left by a run that was
    // killed is cleared away.
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // Exactly the name this program gives one: `.ws.ws-tmp-<process id>`.
        if entry
            .file_name()
            .to_string_lossy()
            .strip_prefix(".ws.ws-tmp-")
            .is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
            && entry
                .path()
                .symlink_metadata()
                .is_ok_and(|meta| meta.is_symlink())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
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

/// Write `dir/ws.path` (the path of `exe`, one line) and `dir/ws.cmd`. The Windows form of
/// the pointer; it is plain files, so it is written and tested on every platform.
pub fn files(dir: &Path, exe: &Path) -> Result<Outcome> {
    let Some(text) = exe.to_str() else {
        bail!(
            "{} is not valid UTF-8, so it cannot be written to ws.path",
            exe.display()
        );
    };
    if text.contains(['\r', '\n']) {
        bail!("the path of this binary has a line break in it, so it cannot be written to ws.path");
    }
    if !text.is_ascii() {
        bail!(
            "the path of this binary has characters outside ASCII ({text}), which ws.cmd would read \
             in the console's code page and get wrong: not activated"
        );
    }
    let (path_file, cmd_file) = (dir.join("ws.path"), dir.join("ws.cmd"));
    for file in [&path_file, &cmd_file] {
        if file.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
            bail!(
                "{} exists and is not a file. It is left alone: move it aside, then run this again",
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
    let wanted = format!("{text}\r\n");
    let path_now = fs::read_bytes(&path_file)
        .with_context(|| format!("can't read {}", path_file.display()))?;
    if path_now.as_deref() == Some(wanted.as_bytes()) && cmd_now.is_some() {
        return Ok(Outcome::Already);
    }
    std::fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
    // The path file first, then the launcher when there is none yet: a launcher never
    // exists without a path to read. (An existing launcher reads the path file each time,
    // so it starts the old binary until the rename and the new one after.)
    fs::atomic_write(&path_file, wanted.as_bytes(), None)
        .with_context(|| format!("can't write {}", path_file.display()))?;
    if cmd_now.is_none() {
        fs::atomic_write(&cmd_file, CMD.as_bytes(), None)
            .with_context(|| format!("can't write {}", cmd_file.display()))?;
    }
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
        #[cfg(unix)]
        let outcome = link(&dir, &exe, &paths::state_dir()?.join("ws-pointer"))?;
        #[cfg(not(unix))]
        let outcome = files(&dir, &exe)?;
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

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ws-pointer-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_file_pointer_is_written_once_and_moves_with_the_version() {
        let dir = scratch("files");
        let bin = dir.join("bin");
        assert_eq!(
            files(&bin, Path::new("C:\\mise\\ws\\0.2.0\\ws.exe")).unwrap(),
            Outcome::Written
        );
        assert_eq!(
            std::fs::read(bin.join("ws.path")).unwrap(),
            b"C:\\mise\\ws\\0.2.0\\ws.exe\r\n"
        );
        assert_eq!(std::fs::read(bin.join("ws.cmd")).unwrap(), CMD.as_bytes());
        assert_eq!(
            files(&bin, Path::new("C:\\mise\\ws\\0.2.0\\ws.exe")).unwrap(),
            Outcome::Already
        );
        assert_eq!(
            files(&bin, Path::new("C:\\mise\\ws\\0.3.0\\ws.exe")).unwrap(),
            Outcome::Written
        );
        assert_eq!(
            std::fs::read(bin.join("ws.path")).unwrap(),
            b"C:\\mise\\ws\\0.3.0\\ws.exe\r\n"
        );
        // Nothing is left beside them.
        let mut names: Vec<String> = std::fs::read_dir(&bin)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["ws.cmd", "ws.path"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_the_launcher_would_misread_is_refused() {
        let dir = scratch("non-ascii");
        let error = files(&dir, Path::new("C:\\Users\\Jos\u{e9}\\ws.exe"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("outside ASCII"), "{error}");
        assert!(files(&dir, Path::new("C:\\x\ny\\ws.exe")).is_err());
        assert!(!dir.join("ws.path").exists() && !dir.join("ws.cmd").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_launcher_that_is_not_ours_is_left_alone() {
        let dir = scratch("foreign-cmd");
        std::fs::write(dir.join("ws.cmd"), "@echo my own launcher\r\n").unwrap();
        let error = files(&dir, Path::new("C:\\x\\ws.exe"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("is not the launcher ws writes"), "{error}");
        assert_eq!(
            std::fs::read(dir.join("ws.cmd")).unwrap(),
            b"@echo my own launcher\r\n"
        );
        assert!(!dir.join("ws.path").exists());
        // Nor is a directory where a file should be.
        let dir = scratch("dir-for-file");
        std::fs::create_dir_all(dir.join("ws.path")).unwrap();
        assert!(files(&dir, Path::new("C:\\x\\ws.exe")).is_err());
        assert!(dir.join("ws.path").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
