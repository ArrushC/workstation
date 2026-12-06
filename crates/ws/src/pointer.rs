//! `ws activate`: point this host's `ws` at this binary.
//!
//! mise installs every version of `ws`; one pointer says which is the active one, for the
//! shells and for anything a person types (design 5.3). Provisioning does not depend on it:
//! the bootstrap hooks resolve the pinned binary through mise each time.
//!
//! - Linux: the symbolic link `~/.local/bin/ws`, to the binary inside mise's install.
//! - Windows (no unprivileged links): `%LOCALAPPDATA%\workstation\bin\ws.exe`, a copy of
//!   that binary. A copy holds no path, so there is nothing for a console code page to
//!   misread: a profile directory with spaces or with characters outside ASCII is like any
//!   other, arguments and the exit status are the program's own, and every caller (a shell,
//!   cmd, another program) starts it the same way. This is how `ccline` and `herdr-core`
//!   are already put in place on Windows. (Up to 0.1.6 the Windows form was a file holding
//!   the path, `ws.path`, and a batch launcher, `ws.cmd`, which read it in the console's
//!   code page; that form was never activated on any host.)
//!
//! Who may be activated: only a released binary whose version is exactly the one the
//! checkout pins. A development build never is; nor is a binary older or newer than the pin.
//!
//! What may be replaced: only a pointer this program wrote, and it keeps a record of what it
//! wrote (`<state>/ws-pointer`). On Linux the record holds the paths it has pointed at and
//! not yet moved away from, and a symbolic link is ours when its target is in the record or
//! is already this binary. On Windows it holds the SHA-256 of each copy it has put there
//! and not yet replaced, and `ws.exe` is ours when its content is in the record or is
//! already this binary's. Anything else there (a regular file where the link goes, a link
//! to another program, another program called `ws.exe`, a directory) is somebody's own: it
//! is refused and left exactly as it was.
//!
//! One at a time: the whole of an activation, on either OS, holds a lock beside the record.
//! Another activation waits for it, for a bounded time, and then gives up having changed
//! nothing.
//!
//! How it is replaced: the record first names the old pointer and the new one, then the new
//! link (or copy) is made under a temporary name and renamed over the old, then the record
//! names the new one alone. A rename is all or nothing, so whenever this process dies the
//! pointer is the old one or the new one, whole, and it is one the record names: the next
//! activation finishes the job. That is a statement about a process dying. After a power
//! cut the directory entry may still be the old one; it is never a mixture. Running it
//! again is always safe, and when the pointer already is this binary nothing is written.
//!
//! One case on Windows is two renames, not one: a copy that is running cannot be replaced,
//! but it can be renamed. Then the old copy is moved aside and the new one moved in. A
//! process that dies between the two leaves no `ws.exe` (and the old copy under its
//! temporary name), which the next activation puts right; a `ws` typed in that moment is
//! "not found", never the wrong program.
//!
//! What is not checked: that the binary lies inside mise's install directory. Whoever runs
//! `ws activate` chooses the binary by running it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::core::{fs, paths};
use crate::version;

/// How long an activation waits for another to finish before it gives up.
pub const LOCK_WAIT: Duration = Duration::from_secs(30);

/// The name of the copy in the pointer directory (the Windows form).
pub const COPY: &str = "ws.exe";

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

#[cfg(unix)]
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

/// What a copy is known by in the record: the SHA-256 of its bytes.
fn mark(bytes: &[u8]) -> PathBuf {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut text = String::from("sha256:");
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    PathBuf::from(text)
}

/// Try `action` again for up to a second on Windows while something else has the file
/// open: an on-access scanner opens each new file as it is closed, and for that long a
/// rename or a read fails with "access denied" or "in use" (errors 5 and 32).
fn patiently<T>(mut action: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let started = Instant::now();
    loop {
        match action() {
            Err(error)
                if cfg!(windows)
                    && matches!(error.raw_os_error(), Some(5 | 32))
                    && started.elapsed() < Duration::from_secs(1) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    patiently(|| std::fs::rename(from, to))
}

/// Move `temporary` to `target`. When that is refused and there is a file at `target` (on
/// Windows, a copy that is running), move the old one to `aside` first and then the new one
/// in; if the second move fails the old one is put back. `aside` is removed afterwards
/// when it can be (a running program cannot be; a later activation clears it).
fn put(
    temporary: &Path,
    target: &Path,
    aside: &Path,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    let Err(first) = rename(temporary, target) else {
        return Ok(());
    };
    let give_up = |why: String| -> Result<()> {
        let _ = std::fs::remove_file(temporary);
        bail!(why)
    };
    if target.symlink_metadata().is_err() {
        return give_up(format!(
            "can't put the copy at {} ({first})",
            target.display()
        ));
    }
    if let Err(error) = rename(target, aside) {
        return give_up(format!(
            "can't replace {} ({first}), nor move it aside ({error}); it is as it was",
            target.display()
        ));
    }
    if let Err(error) = rename(temporary, target) {
        let back = match rename(aside, target) {
            Ok(()) => "it is as it was".to_string(),
            Err(back) => format!(
                "and the old one could not be put back ({back}): it is at {}",
                aside.display()
            ),
        };
        return give_up(format!(
            "can't put the copy at {} ({error}); {back}",
            target.display()
        ));
    }
    let _ = std::fs::remove_file(aside);
    Ok(())
}

/// Put a copy of `exe` at `dir/ws.exe`: the Windows form of the pointer. It is plain files,
/// so it is written and tested on every platform. `record_at` and `wait` are as for `link`.
pub fn copy(dir: &Path, exe: &Path, record_at: &Path, wait: Duration) -> Result<Outcome> {
    let target = dir.join(COPY);
    let _held = hold(record_at, wait)?;
    let ours = recorded(record_at, &target)?;
    let bytes = std::fs::read(exe).with_context(|| format!("can't read {}", exe.display()))?;
    if bytes.is_empty() {
        bail!("{} is empty, so it is not activated", exe.display());
    }
    let this = mark(&bytes);
    match target.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => bail!("can't look at {} ({error})", target.display()),
        Ok(meta) if meta.is_file() => {
            let now = std::fs::read(&target)
                .with_context(|| format!("can't read {}", target.display()))?;
            let there = mark(&now);
            if there == this {
                // Make sure the record says so (a first run by hand, a lost state directory).
                if ours != [this.clone()] {
                    record(record_at, &[this.as_path()])?;
                }
                // An old copy that was running when it was moved aside may have stopped.
                clear_leftovers(dir, ".ws.exe.ws-old-", |meta| meta.is_file());
                return Ok(Outcome::Already);
            }
            if !ours.contains(&there) {
                bail!(
                    "{} is not a copy ws put there. It is left alone: move it aside if ws should \
                     take its place, then run this again",
                    target.display()
                );
            }
        }
        Ok(_) => bail!(
            "{} exists and is not a file ws wrote. It is left alone: move it aside if ws should \
             take its place, then run this again",
            target.display()
        ),
    }
    std::fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
    record(record_at, &with(&ours, &this))?;
    clear_leftovers(dir, ".ws.exe.ws-tmp-", |meta| meta.is_file());
    clear_leftovers(dir, ".ws.exe.ws-old-", |meta| meta.is_file());
    let temporary = dir.join(format!(".ws.exe.ws-tmp-{}", std::process::id()));
    let written = (|| -> std::io::Result<bool> {
        use std::io::Write;
        // A new file, never one that is there: whatever has this name (a link somebody
        // put there would be written through) is removed first, and if it cannot be,
        // creating fails.
        match std::fs::remove_file(&temporary) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        drop(file);
        // What is on the disk is what was read: nothing is moved into place unseen.
        Ok(mark(&patiently(|| std::fs::read(&temporary))?) == this)
    })();
    match written {
        Ok(true) => {}
        Ok(false) => {
            let _ = std::fs::remove_file(&temporary);
            bail!(
                "the copy written in {} is not the binary that was read; nothing was changed",
                dir.display()
            );
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            bail!("can't write a copy in {} ({error})", dir.display());
        }
    }
    let aside = dir.join(format!(".ws.exe.ws-old-{}", std::process::id()));
    put(&temporary, &target, &aside, &rename_patiently)?;
    record(record_at, &[this.as_path()])?;
    Ok(Outcome::Written)
}

pub fn main(args: &[OsString]) -> ExitCode {
    if let Some(arg) = args.first() {
        if arg == "-h" || arg == "--help" {
            println!(
                "usage: ws activate\n\nPoint this host's ws at this binary: the link ~/.local/bin/ws on Linux, \
                 a copy at\n%LOCALAPPDATA%\\workstation\\bin\\ws.exe on Windows. Only the version the \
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
        let outcome = copy(&dir, &exe, &record_at, wait)?;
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

    /// A scratch pointer directory, record and a place for stand-in binaries. The names
    /// have a space and characters outside ASCII in them, as a profile directory may.
    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!(
                "ws pointer \u{fc}\u{7528}\u{6237} {}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { dir }
        }

        fn bin(&self) -> PathBuf {
            self.dir.join("bin d\u{e9}j\u{e0}")
        }

        fn record(&self) -> PathBuf {
            self.dir.join("state").join("ws-pointer")
        }

        /// A stand-in binary: a file with this content, under `installs/<content>/`.
        fn exe(&self, content: &str) -> PathBuf {
            let path = self
                .dir
                .join("installs Jos\u{e9}")
                .join(content)
                .join("ws.exe");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            path
        }

        fn copy(&self, content: &str) -> Result<Outcome> {
            copy(&self.bin(), &self.exe(content), &self.record(), WAIT)
        }

        fn pointer(&self) -> String {
            std::fs::read_to_string(self.bin().join(COPY)).unwrap()
        }

        fn recorded(&self) -> String {
            std::fs::read_to_string(self.record()).unwrap()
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

    const OLD: &str = "the 0.2.0 binary";
    const NEW: &str = "the 0.3.0 binary";

    fn marked(content: &str) -> String {
        format!("{}\n", mark(content.as_bytes()).display())
    }

    #[test]
    fn the_copy_is_written_once_and_moves_with_the_version() {
        let s = Scratch::new("copy");
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        assert_eq!(s.pointer(), OLD);
        assert_eq!(s.recorded(), marked(OLD));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = s.bin().join(COPY).metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let before = s.bin().join(COPY).metadata().unwrap().modified().unwrap();
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Already);
        assert_eq!(
            s.bin().join(COPY).metadata().unwrap().modified().unwrap(),
            before
        );
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
        assert_eq!(s.pointer(), NEW);
        assert_eq!(s.recorded(), marked(NEW));
        // Nothing is left beside it, and the record holds no path at all.
        assert_eq!(s.listing(), [COPY]);
        assert!(s.recorded().starts_with("sha256:"), "{}", s.recorded());
    }

    #[test]
    fn a_binary_that_is_missing_or_empty_is_not_activated() {
        let s = Scratch::new("no-binary");
        let missing = s.dir.join("nowhere").join("ws.exe");
        assert!(copy(&s.bin(), &missing, &s.record(), WAIT).is_err());
        let empty = s.exe("");
        let error = copy(&s.bin(), &empty, &s.record(), WAIT)
            .unwrap_err()
            .to_string();
        assert!(error.contains("is empty"), "{error}");
        assert_eq!(s.listing(), Vec::<String>::new());
        assert!(!s.record().exists());
    }

    /// Each foreign thing, alone: refused, exactly as it was, and nothing claimed.
    #[test]
    fn the_copy_is_never_written_over_somebody_elses() {
        // Another program of that name.
        let s = Scratch::new("foreign-exe");
        std::fs::create_dir_all(s.bin()).unwrap();
        std::fs::write(s.bin().join(COPY), "somebody's own ws.exe").unwrap();
        let error = s.copy(NEW).unwrap_err().to_string();
        assert!(error.contains("is not a copy ws put there"), "{error}");
        assert!(error.contains("It is left alone"), "{error}");
        assert_eq!(s.pointer(), "somebody's own ws.exe");
        assert_eq!(s.listing(), [COPY]);
        assert!(!s.record().exists());
        // An empty file of that name.
        let s = Scratch::new("foreign-empty");
        std::fs::create_dir_all(s.bin()).unwrap();
        std::fs::write(s.bin().join(COPY), "").unwrap();
        assert!(s.copy(NEW).is_err());
        assert_eq!(s.pointer(), "");
        // A directory there.
        let s = Scratch::new("foreign-dir");
        std::fs::create_dir_all(s.bin().join(COPY)).unwrap();
        let error = s.copy(NEW).unwrap_err().to_string();
        assert!(error.contains("is not a file ws wrote"), "{error}");
        assert!(s.bin().join(COPY).is_dir());
        assert_eq!(s.listing(), [COPY]);
        assert!(!s.record().exists());
        // A link there, even one to a copy of ours.
        #[cfg(unix)]
        {
            let s = Scratch::new("foreign-link");
            std::fs::create_dir_all(s.bin()).unwrap();
            let elsewhere = s.exe(NEW);
            std::os::unix::fs::symlink(&elsewhere, s.bin().join(COPY)).unwrap();
            assert!(s.copy(NEW).is_err());
            assert!(s.bin().join(COPY).symlink_metadata().unwrap().is_symlink());
        }
        // A copy of ours once, changed since by somebody: no longer provably ours.
        let s = Scratch::new("changed-since");
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        std::fs::write(s.bin().join(COPY), "patched by hand").unwrap();
        assert!(s.copy(NEW).is_err());
        assert_eq!(s.pointer(), "patched by hand");
        assert_eq!(s.recorded(), marked(OLD));
        // A link under the very name this run's temporary file will have: the copy is not
        // written through it. The link goes; what it pointed at is untouched.
        #[cfg(unix)]
        {
            let s = Scratch::new("planted-link");
            std::fs::create_dir_all(s.bin()).unwrap();
            let victim = s.dir.join("victim");
            std::fs::write(&victim, "somebody's file").unwrap();
            let planted = s
                .bin()
                .join(format!(".ws.exe.ws-tmp-{}", std::process::id()));
            std::os::unix::fs::symlink(&victim, &planted).unwrap();
            assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), "somebody's file");
            assert!(s.bin().join(COPY).symlink_metadata().unwrap().is_file());
            assert_eq!(s.pointer(), NEW);
            assert_eq!(s.listing(), [COPY]);
        }
        // A record that cannot be read as text: whose the copy is cannot be told.
        let s = Scratch::new("unreadable-record");
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        std::fs::write(s.record(), [0xff, 0xfe, 0x00]).unwrap();
        let error = s.copy(NEW).unwrap_err().to_string();
        assert!(error.contains("cannot tell whether"), "{error}");
        assert_eq!(s.pointer(), OLD);
        // Somebody's file that only looks like a temporary one of ours stays.
        let s = Scratch::new("foreign-leftover");
        std::fs::create_dir_all(s.bin()).unwrap();
        std::fs::write(s.bin().join(".ws.exe.ws-tmp-notes"), "mine").unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
        assert_eq!(s.listing(), [".ws.exe.ws-tmp-notes", COPY]);
    }

    /// Wherever an activation died, the next one finishes the job.
    #[test]
    fn an_interrupted_activation_is_finished_by_the_next() {
        let both = format!("{}{}", marked(OLD), marked(NEW));
        // Moving from OLD to NEW, stopped before the rename: the record names both, the copy
        // is still the old one, and half a temporary file lies beside it.
        let s = Scratch::new("interrupted-before");
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        std::fs::write(s.record(), &both).unwrap();
        std::fs::write(s.bin().join(".ws.exe.ws-tmp-4242"), "half").unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
        assert_eq!(s.pointer(), NEW);
        assert_eq!(s.listing(), [COPY]); // the leftover is gone
        assert_eq!(s.recorded(), marked(NEW));
        // Stopped after the rename, before the record was brought up to date: the copy is
        // already the new one. Either version can be activated from there.
        std::fs::write(s.record(), &both).unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Already);
        assert_eq!(s.recorded(), marked(NEW));
        std::fs::write(s.record(), &both).unwrap();
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        assert_eq!(s.recorded(), marked(OLD));
        // The two-rename case (a running copy), stopped between them: no `ws.exe`, the old
        // copy under its temporary name.
        let s = Scratch::new("interrupted-between");
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        std::fs::write(s.record(), &both).unwrap();
        std::fs::rename(s.bin().join(COPY), s.bin().join(".ws.exe.ws-old-777")).unwrap();
        std::fs::write(s.bin().join(".ws.exe.ws-tmp-777"), NEW).unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
        assert_eq!(s.pointer(), NEW);
        assert_eq!(s.listing(), [COPY]);
        // An old copy left aside because it was still running is cleared by a later
        // activation that has nothing else to do.
        std::fs::write(s.bin().join(".ws.exe.ws-old-778"), OLD).unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Already);
        assert_eq!(s.listing(), [COPY]);
        // A first activation that died before anything was in place: only a record.
        let s = Scratch::new("interrupted-first");
        std::fs::create_dir_all(s.record().parent().unwrap()).unwrap();
        std::fs::write(s.record(), marked(NEW)).unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Already);
        // The record lost: a copy that already is this binary is accepted and recorded
        // again; one that is another is not provably ours.
        std::fs::remove_file(s.record()).unwrap();
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Already);
        assert_eq!(s.recorded(), marked(NEW));
        std::fs::remove_file(s.record()).unwrap();
        assert!(
            s.copy(OLD)
                .unwrap_err()
                .to_string()
                .contains("is not a copy ws put there")
        );
        assert_eq!(s.pointer(), NEW);
    }

    /// A copy that cannot be replaced where it stands (on Windows: it is running) is moved
    /// aside and the new one moved in; and if that fails too, the old one is put back.
    #[test]
    fn a_copy_that_cannot_be_replaced_in_place_is_moved_aside() {
        let s = Scratch::new("aside");
        std::fs::create_dir_all(s.bin()).unwrap();
        let (target, temporary, aside) = (
            s.bin().join(COPY),
            s.bin().join(".ws.exe.ws-tmp-1"),
            s.bin().join(".ws.exe.ws-old-1"),
        );
        let arrange = || {
            std::fs::write(&target, OLD).unwrap();
            std::fs::write(&temporary, NEW).unwrap();
        };
        let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        // Replacing in place is refused; moving aside and moving in are allowed.
        arrange();
        let onto_a_copy = |from: &Path, to: &Path| {
            if to == target && to.exists() {
                Err(denied())
            } else {
                std::fs::rename(from, to)
            }
        };
        put(&temporary, &target, &aside, &onto_a_copy).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), NEW);
        assert_eq!(s.listing(), [COPY]);
        // The new one cannot be moved in at all: the old one is put back, the temporary
        // file is gone, and the message says the pointer is as it was.
        arrange();
        let never_in = |from: &Path, to: &Path| {
            if from == temporary {
                Err(denied())
            } else {
                std::fs::rename(from, to)
            }
        };
        let error = put(&temporary, &target, &aside, &never_in)
            .unwrap_err()
            .to_string();
        assert!(error.contains("it is as it was"), "{error}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), OLD);
        assert_eq!(s.listing(), [COPY]);
        // Nothing can be moved: nothing is changed.
        arrange();
        let nothing = |_: &Path, _: &Path| Err(denied());
        let error = put(&temporary, &target, &aside, &nothing)
            .unwrap_err()
            .to_string();
        assert!(error.contains("it is as it was"), "{error}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), OLD);
        assert_eq!(s.listing(), [COPY]);
        // The old one moved aside, the new one refused, and the old one cannot be put back
        // either: the message says where it is, and the next activation starts from there.
        arrange();
        let aside_only = |from: &Path, to: &Path| {
            if from == target && to == aside {
                std::fs::rename(from, to)
            } else {
                Err(denied())
            }
        };
        let error = put(&temporary, &target, &aside, &aside_only)
            .unwrap_err()
            .to_string();
        assert!(error.contains("could not be put back"), "{error}");
        assert!(error.contains(".ws.exe.ws-old-1"), "{error}");
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), OLD);
        assert_eq!(s.listing(), [".ws.exe.ws-old-1"]);
        std::fs::remove_file(&aside).unwrap();
        // No file there and the move refused: said, and nothing left behind.
        assert!(!target.exists());
        std::fs::write(&temporary, NEW).unwrap();
        assert!(put(&temporary, &target, &aside, &nothing).is_err());
        assert_eq!(s.listing(), Vec::<String>::new());
    }

    #[test]
    fn two_copy_activations_at_once_leave_a_pointer_the_record_names() {
        let s = Scratch::new("copy-race");
        let exes = [s.exe(OLD), s.exe(NEW)];
        for round in 0..60 {
            std::thread::scope(|scope| {
                for exe in &exes {
                    let s = &s;
                    scope.spawn(move || {
                        copy(&s.bin(), exe, &s.record(), WAIT)
                            .unwrap_or_else(|error| panic!("round {round}: {error:#}"));
                    });
                }
            });
            let content = s.pointer();
            assert!(
                content == OLD || content == NEW,
                "round {round}: {content:?}"
            );
            assert_eq!(s.recorded(), marked(&content), "round {round}");
            assert_eq!(s.listing(), [COPY], "round {round}");
        }
        assert!(s.copy(OLD).is_ok() && s.copy(NEW).is_ok());
    }

    /// The wait for another activation is bounded, and giving up changes nothing.
    #[test]
    fn an_activation_gives_up_when_another_holds_the_lock_too_long() {
        let s = Scratch::new("lock-timeout");
        assert_eq!(s.copy(OLD).unwrap(), Outcome::Written);
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(s.record().with_extension("lock"))
            .unwrap();
        lock.lock().unwrap();
        let started = Instant::now();
        let error = copy(
            &s.bin(),
            &s.exe(NEW),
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
        assert_eq!(s.pointer(), OLD);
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
        assert_eq!(s.copy(NEW).unwrap(), Outcome::Written);
    }
}
