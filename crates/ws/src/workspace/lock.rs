//! The workspace registry's lock (stage 2.6d, 0.1.20): `workspaces.lock`, beside the registry
//! in the established state directory, held by every writer of `workspaces.json` for its
//! whole transaction (read, check, change, replace), so that two `ws` no longer lose each
//! other's update. The owner's decisions J1 to J11 and the amendments of L (plan, 2.6d).
//!
//! **The state directory** is established once a transaction (`establish`): where the
//! configured one (`WS_STATE_DIR`, or the default) resolves, links and junctions on the way
//! followed (the owner's decision on #248). Absent, it is made; one that leads nowhere,
//! cannot be looked at or is not a directory is refused. Its file-system identity
//! (`owned::Identity`: device and inode, or the volume and file id through a handle) is taken
//! then, and the lock file and the registry are both named from that one directory, never one
//! without the other. Whether the configured directory still leads there is asked by that
//! identity, never by comparing two spellings of a path.
//!
//! **The lock file** is `<established>/workspaces.lock`. It is made when first needed (0600 on
//! Unix; on Windows the directory's access rules), and otherwise only opened, for reading and
//! writing, never truncated. Nothing here writes, truncates, renames, replaces or removes it:
//! not as stale, not on a failure. A lock file there while no `ws` runs is normal and means
//! nothing. It is opened without following a link at its last component (Unix `O_NOFOLLOW`,
//! with `O_NONBLOCK` and `O_NOCTTY` so that a pipe or a terminal put there cannot hold the
//! open; Windows `FILE_FLAG_OPEN_REPARSE_POINT`), on Windows shared for reading and writing and
//! not for deletion, so that it cannot be deleted or renamed while it is held; and through
//! that handle it must be an ordinary file. A link, a junction, a directory, a pipe, a device:
//! refused, and left as it is. On Unix it is opened once a take and never again while held
//! (the lock belongs to the open file, and another descriptor's close is not trusted on every
//! file system).
//!
//! **Taking it.** `File::try_lock` (Unix `flock`, Windows `LockFileEx`, both exclusive and
//! not waiting) every 25 ms, for at most 10 s. Another holder is waited for. An error the file
//! system gives for any lock (not supported, not implemented, invalid) is refused at once,
//! since waiting cannot help, and the registry is not written without its lock (fail closed:
//! there is no override). Any other error is tried again to the bound and then refused, with
//! it. Polling is not a queue: a writer that takes the lock again at once can keep another
//! waiting to its bound, which `ws` never does (one transaction an invocation). Once held, two
//! looks, and the lock is let go if either fails: (1) the lock file's path still names the
//! file locked (Unix: `lstat` of the path and `fstat` of the descriptor agree; Windows: the
//! path opened again as itself, its identity the handle's): if not, it was removed or replaced
//! meanwhile, and it is opened and taken again within the same bound; (2) the configured
//! state directory still leads to the directory established: if not, the transaction is
//! refused. Both are asked again (`Guard::still`) as the last look before the registry's
//! rename.
//!
//! **Held** by one transaction of one process: a value of the function that takes it, dropped
//! on every return, never stored, never kept while a program is started or a person asked. It
//! is let go (unlocked, then closed) when dropped, and by the system when the process ends,
//! however it ends; on Windows the system may take a moment to let go of a dead process's
//! lock, which the bound absorbs. The system's lock is not inherited by a child (std opens
//! files close-on-exec, and handles are not inheritable). A take in a thread that holds one
//! already would wait for itself to the bound: debug builds assert against it.
//!
//! **Another lock is taken by the same code:** the Claude settings' (`provision::lock`, phase 3).
//! It is another file beside this one, with its own words in the messages (`Which`). What is said
//! here of taking and holding is true of both; what is said of the registry is this one's.
//!
//! **What it does not do.** It is advisory: only `ws` 0.1.20 and later take it. A 0.1.19 `ws`,
//! an editor or a restore writing the registry is not excluded (`registry.rs` says what its
//! look still catches). Paths are checked as paths: the moment between the last look and the
//! rename is not covered, nor (Unix) a lock file unlinked after that look. A file system that
//! only appears to lock (a Linux NFS mount with `nolock`, or `local_lock=flock` or `all`)
//! cannot be told from one that locks: local file systems are the supported target (J10).
//! Messages name the paths as configured.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::core::owned::{self, Identity};
use crate::workspace::discover;

/// The lock file's name, in the established state directory.
pub const NAME: &str = "workspaces.lock";
/// The registry's name, beside it.
pub const REGISTRY: &str = "workspaces.json";

/// How often the lock is tried while another holds it.
const POLL: Duration = Duration::from_millis(25);
/// How long it is waited for, at most (J1).
const BOUND: Duration = Duration::from_secs(10);

/// Which lock is taken, and the words that messages have for it. (The registry's is `LOCK`; the
/// Claude settings' is `provision::lock`'s.)
#[derive(Debug)]
pub(crate) struct Which {
    /// The lock file's name, in the established state directory.
    pub name: &'static str,
    /// Whose lock it is, before "lock".
    pub whose: &'static str,
    /// What another holder is doing.
    pub doing: &'static str,
    /// What does not happen without it, after "the".
    pub without: &'static str,
}

/// The registry's.
const LOCK: Which = Which {
    name: NAME,
    whose: "the workspace registry's",
    doing: "updating the workspace registry",
    without: "registry is not updated without its lock",
};

/// A lock file as messages name it: whose it is, and where, as configured.
struct Shown {
    which: &'static Which,
    path: PathBuf,
}

impl std::fmt::Display for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{} lock file ({})",
            self.which.whose,
            self.path.display()
        )
    }
}

#[cfg(debug_assertions)]
thread_local! {
    /// Whether this thread holds the lock: a second take in it would wait for itself.
    static HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The bound. Debug builds only (the tests' builds): `WS_DEBUG_REGISTRY_LOCK_MS` shortens
/// it, so that a holder that does not let go can be outwaited in a test. A released binary
/// always waits the 10 s.
fn bound() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("WS_DEBUG_REGISTRY_LOCK_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
    {
        return Duration::from_millis(ms);
    }
    BOUND
}

/// Debug builds only (the tests' builds): with `WS_DEBUG_REGISTRY_HOLD` naming a directory,
/// called inside the lock right after the registry is read: `<dir>/held-<pid>` is made, and
/// `<dir>/go` is waited for (every 10 ms, at most 30 s), so that a test can hold a writer
/// there and look at what others do meanwhile. A later read of the same transaction finds
/// `go` there and goes on. A released binary contains neither the variable nor the wait.
pub(crate) fn held_for_a_test() {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("WS_DEBUG_REGISTRY_HOLD").filter(|dir| !dir.is_empty()) {
        let dir = PathBuf::from(dir);
        let _ = std::fs::write(dir.join(format!("held-{}", std::process::id())), b"");
        let until = Instant::now() + Duration::from_secs(30);
        while !dir.join("go").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A length of time for a person: whole seconds when it is whole seconds.
fn span(length: Duration) -> String {
    if length.subsec_millis() == 0 {
        format!("{} s", length.as_secs())
    } else {
        format!("{} ms", length.as_millis())
    }
}

/// The state directory established for one transaction: as configured (for messages), where
/// it resolves (where everything is read and written), and what it is.
#[derive(Debug)]
pub struct Established {
    configured: PathBuf,
    path: PathBuf,
    identity: Identity,
}

/// The state directory as it is established for writing (the owner's decision on #248, and
/// D's check 2): where the configured one resolves, links and junctions on the way (it or an
/// ancestor) followed, as a person may keep `~/.local/state` or the state directory itself
/// elsewhere. Absent, it is made (as the registry's and the note's writes made it before);
/// a link that leads nowhere, a path that cannot be looked at, or anything but a directory is
/// refused. Its identity is taken of where it resolves and must be what the configured path
/// leads to at the same moment.
pub fn establish(configured: &Path) -> Result<Established, String> {
    match std::fs::symlink_metadata(configured) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            std::fs::create_dir_all(configured).map_err(|error| {
                format!(
                    "the state directory ({}) could not be made: {error}",
                    configured.display()
                )
            })?;
        }
        Err(error) => {
            return Err(format!(
                "the state directory ({}) cannot be looked at: {error}",
                configured.display()
            ));
        }
        Ok(_) => {}
    }
    match std::fs::metadata(configured) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            return Err(format!(
                "the state directory ({}) is not a directory",
                configured.display()
            ));
        }
        Err(error) => {
            return Err(format!(
                "the state directory ({}) leads nowhere that can be used: {error}",
                configured.display()
            ));
        }
    }
    let path = discover::resolve(configured).ok_or_else(|| {
        format!(
            "the state directory ({}) cannot be resolved",
            configured.display()
        )
    })?;
    let identity = owned::followed_identity(&path).map_err(|error| {
        format!(
            "the state directory ({}) cannot be looked at: {error}",
            configured.display()
        )
    })?;
    if owned::followed_identity(configured).ok() != Some(identity) {
        return Err(format!(
            "the state directory ({}) changed while it was being looked at",
            configured.display()
        ));
    }
    Ok(Established {
        configured: configured.to_path_buf(),
        path,
        identity,
    })
}

impl Established {
    /// Where it resolves.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the configured state directory still leads to the directory established, and
    /// the established path still names it: by identity (D's check 2). `Err` says which
    /// directory it now leads to, as far as that can be told.
    fn still(&self) -> Result<(), String> {
        let leads = owned::followed_identity(&self.configured);
        let names = owned::followed_identity(&self.path);
        match (&leads, &names) {
            (Ok(leads), Ok(names)) if *leads == self.identity && *names == self.identity => {
                return Ok(());
            }
            (Err(error), _) => {
                return Err(format!(
                    "the state directory ({}) no longer leads to {}, the directory established \
                     for this ({error})",
                    self.configured.display(),
                    self.path.display()
                ));
            }
            _ => {}
        }
        let now = discover::resolve(&self.configured).map_or_else(
            || "somewhere that cannot be resolved".to_string(),
            |now| now.display().to_string(),
        );
        Err(format!(
            "the state directory ({}) no longer leads to {}, the directory established for \
             this: it now leads to {now}",
            self.configured.display(),
            self.path.display()
        ))
    }

    /// The registry's lock in this directory, waited for within the bound.
    pub fn lock(self) -> Result<Guard, String> {
        self.lock_within(bound(), &mut |_| {})
    }

    /// `lock`, within `bound`; `after` is told the lock file's path each time the lock is
    /// taken, before it is looked at (for tests: something that replaces it then).
    fn lock_within(self, bound: Duration, after: &mut dyn FnMut(&Path)) -> Result<Guard, String> {
        self.lock_as(&LOCK, bound, after)
    }

    /// `lock_within`, of any lock.
    fn lock_as(
        self,
        which: &'static Which,
        bound: Duration,
        after: &mut dyn FnMut(&Path),
    ) -> Result<Guard, String> {
        #[cfg(debug_assertions)]
        assert!(
            !HELD.with(std::cell::Cell::get),
            "{} lock was taken again in a thread that holds it: the second take would wait for \
             the first to its bound",
            which.whose
        );
        let path = self.path.join(which.name);
        let shown = Shown {
            which,
            path: self.configured.join(which.name),
        };
        let deadline = Instant::now() + bound;
        loop {
            let file = open(&path, &shown, deadline)?;
            let locked = ordinary(&file, &shown)?;
            wait(&file, &shown, deadline, bound)?;
            after(&path);
            // Check 1: the path still names the file locked. If not, that file was removed
            // or replaced meanwhile: let go, and take the one there now within the bound,
            // a poll apart (never a spin). A look that fails for another reason than the
            // file being gone is said as it is.
            let now = owned::identity(&path);
            if now.as_ref().ok() != Some(&locked) {
                let_go(file);
                let at = Instant::now();
                if at >= deadline {
                    return Err(match now {
                        Err(error) if error.kind() != io::ErrorKind::NotFound => format!(
                            "{shown} could not be looked at once it was taken, for {}: {error}. \
                             Nothing was changed; try again",
                            span(bound)
                        ),
                        _ => format!(
                            "{shown} was removed or replaced each time it was taken, for {}. \
                             Nothing was changed; try again",
                            span(bound)
                        ),
                    });
                }
                std::thread::sleep(POLL.min(deadline - at));
                continue;
            }
            let guard = Guard::new(which, file, self, locked);
            // Check 2: the state directory is still the one established.
            guard
                .still_established()
                .map_err(|why| format!("{why}. Nothing was changed"))?;
            return Ok(guard);
        }
    }
}

/// The registry's lock in the configured state directory, established (`establish`) and
/// taken (`Established::lock`): every refusal says that nothing was changed.
pub fn take(configured: &Path) -> Result<Guard, String> {
    take_as(&LOCK, configured, bound(), &mut |_| {})
}

/// `take`, of any lock, waited for within `bound`; `after` as for `lock_within`.
pub(crate) fn take_as(
    which: &'static Which,
    configured: &Path,
    bound: Duration,
    after: &mut dyn FnMut(&Path),
) -> Result<Guard, String> {
    establish(configured)
        .map_err(|why| format!("{why}. Nothing was changed"))?
        .lock_as(which, bound, after)
}

/// The registry's lock, held. It is let go (unlocked, then closed) when dropped, in the thread
/// that took it (it cannot be sent to another).
#[derive(Debug)]
pub struct Guard {
    which: &'static Which,
    file: File,
    state: Established,
    /// The lock file's identity, through the handle that holds it.
    locked: Identity,
    /// Not `Send`: a lock is one transaction's, in one thread (and the debug builds' record of
    /// which thread holds one stays true).
    _one_thread: std::marker::PhantomData<*const ()>,
}

impl Guard {
    fn new(which: &'static Which, file: File, state: Established, locked: Identity) -> Guard {
        #[cfg(debug_assertions)]
        HELD.with(|held| held.set(true));
        Guard {
            which,
            file,
            state,
            locked,
            _one_thread: std::marker::PhantomData,
        }
    }

    /// The state directory as configured, for messages.
    pub fn configured(&self) -> &Path {
        &self.state.configured
    }

    /// The established state directory: where the registry, and the notes, are written.
    pub fn established(&self) -> &Path {
        &self.state.path
    }

    /// The registry this lock guards, in the established directory.
    pub fn registry(&self) -> PathBuf {
        self.state.path.join(REGISTRY)
    }

    /// The registry as configured, for messages.
    pub fn shown_registry(&self) -> PathBuf {
        self.state.configured.join(REGISTRY)
    }

    /// The lock file held, in the established directory.
    pub fn lock_file(&self) -> PathBuf {
        self.state.path.join(self.which.name)
    }

    /// Both of D's looks again (the last look before the registry's rename): the lock file's
    /// path still names the file held, and the state directory still leads to the directory
    /// established.
    pub fn still(&self) -> Result<(), String> {
        if owned::identity(&self.lock_file()).ok() != Some(self.locked) {
            let shown = Shown {
                which: self.which,
                path: self.configured().join(self.which.name),
            };
            return Err(format!("{shown} was removed or replaced while it was held"));
        }
        self.still_established()
    }

    /// D's check 2 alone: the configured state directory still leads to the directory
    /// established, by identity.
    pub fn still_established(&self) -> Result<(), String> {
        self.state.still()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // Unlocked, then closed (the file's own drop, after this).
        let _ = self.file.unlock();
        #[cfg(debug_assertions)]
        HELD.with(|held| held.set(false));
    }
}

/// A lock file opened and perhaps locked by this take, let go: unlocked, then closed.
fn let_go(file: File) {
    let _ = file.unlock();
    drop(file);
}

/// Whether an error taking a lock is one waiting cannot help: the file system does not lock
/// (D's table). Contention is not an error here (std's `WouldBlock`).
fn permanent(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    #[cfg(unix)]
    let codes = [libc::EOPNOTSUPP, libc::ENOTSUP, libc::ENOSYS, libc::EINVAL];
    // ERROR_NOT_SUPPORTED, ERROR_INVALID_FUNCTION.
    #[cfg(windows)]
    let codes = [50, 1];
    #[cfg(not(any(unix, windows)))]
    let codes: [i32; 0] = [];
    error
        .raw_os_error()
        .is_some_and(|code| codes.contains(&code))
}

/// The lock taken, trying every `POLL` until `deadline`.
fn wait(file: &File, shown: &Shown, deadline: Instant, bound: Duration) -> Result<(), String> {
    let Which { doing, without, .. } = shown.which;
    loop {
        // This try's error, when it was one (and not another holder).
        let last = match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Error(error)) if permanent(&error) => {
                return Err(format!(
                    "{shown} cannot be locked: {error}. This file system does not lock files \
                     here, and the {without}. Nothing was changed"
                ));
            }
            Err(TryLockError::Error(error)) => Some(error),
        };
        let now = Instant::now();
        if now >= deadline {
            return Err(match last {
                None => format!(
                    "another ws has been {doing} for {}: it holds the lock file {}. Nothing was \
                     changed; try again. A ws that was stopped (Ctrl-Z) holds it until it is \
                     resumed or ended",
                    span(bound),
                    shown.path.display()
                ),
                Some(error) => format!(
                    "{shown} could not be locked in {}: {error}. The {without}. Nothing was \
                     changed; try again",
                    span(bound)
                ),
            });
        }
        std::thread::sleep(POLL.min(deadline - now));
    }
}

/// What a path is, said for a person, when it is not an ordinary file (`meta` not followed).
fn not_ordinary(meta: &std::fs::Metadata) -> Option<&'static str> {
    let kind = meta.file_type();
    if kind.is_symlink() {
        return Some("a link");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attributes = meta.file_attributes();
        // FILE_ATTRIBUTE_REPARSE_POINT: a junction, a mount point, a cloud placeholder.
        if attributes & 0x400 != 0 {
            return Some("a junction or another reparse point");
        }
        // FILE_ATTRIBUTE_DEVICE.
        if attributes & 0x40 != 0 {
            return Some("a device");
        }
    }
    if kind.is_dir() {
        return Some("a directory");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if kind.is_fifo() {
            return Some("a named pipe");
        }
        if kind.is_socket() {
            return Some("a socket");
        }
        if kind.is_char_device() || kind.is_block_device() {
            return Some("a device");
        }
    }
    if !kind.is_file() {
        return Some("not an ordinary file");
    }
    None
}

/// Why the lock file is not used: what it is.
fn not_used(shown: &Shown, what: &str) -> String {
    format!(
        "{shown} is {what}, which is never used as the lock: it is left as it is. Nothing was \
         changed; move it away and try again"
    )
}

/// Why opening the lock file failed: what is there, when it is not an ordinary file (a link
/// met where none is followed; on Windows a directory or a junction, which fail to open with
/// "access denied"), else the error.
fn not_opened(path: &Path, shown: &Shown, error: &io::Error) -> String {
    if let Some(what) = std::fs::symlink_metadata(path)
        .ok()
        .and_then(|meta| not_ordinary(&meta))
    {
        return not_used(shown, what);
    }
    let without = shown.which.without;
    format!("{shown} cannot be opened: {error}. The {without}. Nothing was changed")
}

/// The lock file, opened (made when it is not there) for reading and writing, its last
/// component never followed, never truncated.
#[cfg(unix)]
fn open(path: &Path, shown: &Shown, _deadline: Instant) -> Result<File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(|error| not_opened(path, shown, &error))
}

/// The lock file, opened (made when it is not there) for reading and writing, the reparse
/// point itself opened (never followed), never truncated, shared for reading and writing and
/// not for deletion. "Access denied" (5) and "sharing violation" (32) are tried again within
/// the bound (endpoint protection can hold a just-closed file for a moment, as `fs.rs`'s
/// rename retries), unless what is there is a directory or a junction, which is refused at once.
#[cfg(windows)]
fn open(path: &Path, shown: &Shown, deadline: Instant) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ | FILE_SHARE_WRITE; FILE_FLAG_OPEN_REPARSE_POINT.
    const SHARE: u32 = 0x1 | 0x2;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    loop {
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(SHARE)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(path);
        let error = match opened {
            Ok(file) => return Ok(file),
            Err(error) => error,
        };
        let what = std::fs::symlink_metadata(path)
            .ok()
            .and_then(|meta| not_ordinary(&meta));
        if let Some(what) = what {
            return Err(not_used(shown, what));
        }
        let now = Instant::now();
        if !matches!(error.raw_os_error(), Some(5) | Some(32)) || now >= deadline {
            return Err(not_opened(path, shown, &error));
        }
        std::thread::sleep(POLL.min(deadline - now));
    }
}

#[cfg(not(any(unix, windows)))]
fn open(path: &Path, shown: &Shown, _deadline: Instant) -> Result<File, String> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| not_opened(path, shown, &error))
}

/// The opened lock file's identity, after checking through the handle that it is an ordinary
/// file; anything else is let go of and refused (and left as it is).
fn ordinary(file: &File, shown: &Shown) -> Result<Identity, String> {
    let looked =
        |error: io::Error| format!("{shown} cannot be looked at: {error}. Nothing was changed");
    let meta = file.metadata().map_err(&looked)?;
    if let Some(what) = not_ordinary(&meta) {
        return Err(not_used(shown, what));
    }
    owned::identity_of_open(file).map_err(&looked)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch directory of this test's own, made new (one already there is neither used
    /// nor removed).
    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "ws-lock-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        std::fs::create_dir(&root).unwrap();
        root
    }

    /// Another holder of the lock file at `path`: its own open file, locked.
    fn holder(path: &Path) -> File {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        file.try_lock().unwrap();
        file
    }

    /// Whether another open of the lock file at `path` could take the lock now (and lets go).
    fn free(path: &Path) -> bool {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        match file.try_lock() {
            Ok(()) => {
                file.unlock().unwrap();
                true
            }
            Err(TryLockError::WouldBlock) => false,
            Err(TryLockError::Error(error)) => panic!("{error}"),
        }
    }

    #[test]
    fn taken_held_and_let_go() {
        let root = scratch("taken");
        let state = root.join("state");
        let guard = take(&state).unwrap();
        // As `establish` resolves it (on Windows a plain path, never the `\\?\` form that
        // `canonicalize` gives).
        let established = discover::resolve(&state).unwrap();
        assert_eq!(guard.established(), established);
        assert_eq!(guard.configured(), state);
        assert_eq!(guard.registry(), established.join("workspaces.json"));
        assert_eq!(guard.shown_registry(), state.join("workspaces.json"));
        let lock = established.join(NAME);
        assert_eq!(guard.lock_file(), lock);
        assert_eq!(guard.still(), Ok(()));
        let meta = std::fs::symlink_metadata(&lock).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.len(), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        assert!(!free(&lock), "the lock is not held");
        drop(guard);
        assert!(free(&lock), "the lock was not let go");
        // Nothing else was made.
        let names: Vec<_> = std::fs::read_dir(&state)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [NAME]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn another_holder_is_waited_for_to_the_bound_and_then_refused() {
        let root = scratch("bound");
        let state = root.join("state");
        drop(take(&state).unwrap());
        let lock = state.join(NAME);
        let before = owned::identity(&lock).unwrap();
        let held = holder(&lock);
        let started = Instant::now();
        let why = establish(&state)
            .unwrap()
            .lock_within(Duration::from_millis(150), &mut |_| {})
            .unwrap_err();
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(150), "{waited:?}");
        assert!(waited < Duration::from_secs(5), "{waited:?}");
        assert!(
            why.starts_with("another ws has been updating the workspace registry for 150 ms: it holds the lock file ")
                && why.contains(&lock.display().to_string())
                && why.contains("Nothing was changed; try again")
                && why.ends_with("(Ctrl-Z) holds it until it is resumed or ended"),
            "{why}"
        );
        assert_eq!(owned::identity(&lock).unwrap(), before);
        assert_eq!(std::fs::metadata(&lock).unwrap().len(), 0);
        // A holder that lets go while it is waited for: the take goes on.
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            let_go(held);
        });
        let guard = establish(&state)
            .unwrap()
            .lock_within(Duration::from_secs(5), &mut |_| {})
            .unwrap();
        letting_go.join().unwrap();
        assert_eq!(guard.still(), Ok(()));
        drop(guard);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn errors_that_waiting_cannot_help_are_told_apart() {
        assert!(permanent(&io::Error::from(io::ErrorKind::Unsupported)));
        #[cfg(unix)]
        {
            for code in [libc::EOPNOTSUPP, libc::ENOTSUP, libc::ENOSYS, libc::EINVAL] {
                assert!(permanent(&io::Error::from_raw_os_error(code)), "{code}");
            }
            for code in [libc::ENOLCK, libc::EINTR, libc::EIO, libc::EAGAIN] {
                assert!(!permanent(&io::Error::from_raw_os_error(code)), "{code}");
            }
        }
        #[cfg(windows)]
        {
            for code in [50, 1] {
                assert!(permanent(&io::Error::from_raw_os_error(code)), "{code}");
            }
            for code in [33, 5, 32, 6] {
                assert!(!permanent(&io::Error::from_raw_os_error(code)), "{code}");
            }
        }
        assert!(!permanent(&io::Error::other("something else")));
    }

    /// The messages about the lock file that a test can bring about, whole, as releases since
    /// 0.1.20 have worded them: the words come from `Which` now, which another lock has others of.
    /// (Not here: that it cannot be locked at all, or in time for another reason than a holder,
    /// and that it cannot be looked at, when it is opened or once it is taken.)
    #[test]
    fn the_registrys_messages_are_the_ones_it_has_had() {
        let root = scratch("messages");
        let state = root.join("state");
        let lock = state.join(NAME);
        let shown = lock.display().to_string();
        let of = |why: String| why.replace(&shown, "<lock>");
        let taken = |after: &mut dyn FnMut(&Path)| {
            let established = establish(&state).unwrap();
            of(established
                .lock_within(Duration::from_millis(60), after)
                .unwrap_err())
        };
        std::fs::create_dir_all(&lock).unwrap();
        assert_eq!(
            of(take(&state).unwrap_err()),
            "the workspace registry's lock file (<lock>) is a directory, which is never used as \
             the lock: it is left as it is. Nothing was changed; move it away and try again"
        );
        std::fs::remove_dir(&lock).unwrap();
        drop(take(&state).unwrap());
        let held = holder(&lock);
        assert_eq!(
            taken(&mut |_| {}),
            "another ws has been updating the workspace registry for 60 ms: it holds the lock \
             file <lock>. Nothing was changed; try again. A ws that was stopped (Ctrl-Z) holds \
             it until it is resumed or ended"
        );
        let_go(held);
        #[cfg(unix)]
        {
            let guard = take(&state).unwrap();
            std::fs::remove_file(&lock).unwrap();
            assert_eq!(
                of(guard.still().unwrap_err()),
                "the workspace registry's lock file (<lock>) was removed or replaced while it \
                 was held"
            );
            drop(guard);
            assert_eq!(
                taken(&mut |path| std::fs::remove_file(path).unwrap()),
                "the workspace registry's lock file (<lock>) was removed or replaced each time \
                 it was taken, for 60 ms. Nothing was changed; try again"
            );
            use std::os::unix::fs::PermissionsExt;
            let mode = |mode| {
                std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(mode)).unwrap();
            };
            drop(take(&state).unwrap());
            mode(0);
            // (Root opens it all the same.)
            if let Err(why) = take(&state) {
                assert_eq!(
                    of(why),
                    "the workspace registry's lock file (<lock>) cannot be opened: Permission \
                     denied (os error 13). The registry is not updated without its lock. Nothing \
                     was changed"
                );
            }
            mode(0o600);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A directory at the lock's path is refused at once (on Windows its open fails with
    /// "access denied", and what is there is looked at), and left as it is.
    #[test]
    fn a_directory_where_the_lock_file_would_be_is_refused_and_left() {
        let root = scratch("lock-dir");
        let state = root.join("state");
        std::fs::create_dir_all(state.join(NAME).join("inside")).unwrap();
        let started = Instant::now();
        let why = take(&state).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(
            why.contains(") is a directory, which is never used as the lock: it is left as it is")
                && why.ends_with("Nothing was changed; move it away and try again"),
            "{why}"
        );
        assert!(state.join(NAME).join("inside").is_dir());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A link (to a file, or leading nowhere) or a named pipe at the lock's path: refused at
    /// once, never followed, left as it is; a link's missing target is not made.
    #[cfg(unix)]
    #[test]
    fn a_link_or_a_pipe_where_the_lock_file_would_be_is_refused_and_left() {
        use std::os::unix::fs::FileTypeExt;
        let root = scratch("lock-link");
        let state = root.join("state");
        std::fs::create_dir(&state).unwrap();
        let lock = state.join(NAME);
        let target = root.join("target");
        std::fs::write(&target, b"someone else's").unwrap();
        for (what, to) in [
            ("to a file", &target),
            ("to nothing", &root.join("nothing")),
        ] {
            std::os::unix::fs::symlink(to, &lock).unwrap();
            let why = take(&state).unwrap_err();
            assert!(
                why.contains(") is a link, which is never used"),
                "{what}: {why}"
            );
            assert!(
                std::fs::symlink_metadata(&lock)
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{what}"
            );
            std::fs::remove_file(&lock).unwrap();
        }
        assert_eq!(std::fs::read(&target).unwrap(), b"someone else's");
        assert!(!root.join("nothing").exists());
        let made = std::ffi::CString::new(lock.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a NUL-terminated path of this test's own.
        assert_eq!(unsafe { libc::mkfifo(made.as_ptr(), 0o600) }, 0);
        let started = Instant::now();
        let why = take(&state).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(
            why.contains(") is a named pipe, which is never used"),
            "{why}"
        );
        assert!(
            std::fs::symlink_metadata(&lock)
                .unwrap()
                .file_type()
                .is_fifo()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A lock file that cannot be made (a state directory that cannot be written, with no lock
    /// file in it yet) is refused at once with the error; one already there is opened (that
    /// needs no write permission on the directory).
    #[cfg(unix)]
    #[test]
    fn a_lock_file_that_cannot_be_made_is_refused_at_once() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("lock-unwritable");
        let state = root.join("state");
        std::fs::create_dir(&state).unwrap();
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o555)).unwrap();
        // (Root writes anywhere: the case is then not one that can be made.)
        if std::fs::write(state.join("probe"), b"").is_err() {
            let started = Instant::now();
            let why = take(&state).unwrap_err();
            assert!(started.elapsed() < Duration::from_secs(5));
            assert!(
                why.contains(") cannot be opened: ") && why.ends_with("Nothing was changed"),
                "{why}"
            );
            assert!(!state.join(NAME).exists());
        }
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_file(state.join("probe"));
        drop(take(&state).unwrap());
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o555)).unwrap();
        let guard = take(&state);
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(guard.is_ok(), "{guard:?}");
        drop(guard);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The lock file is never written, truncated or replaced: what is in one that is there
    /// stays, and its identity is the same after any number of takes.
    #[test]
    fn the_lock_file_is_never_rewritten() {
        let root = scratch("kept");
        let state = root.join("state");
        drop(take(&state).unwrap());
        let lock = state.join(NAME);
        let made = owned::identity(&lock).unwrap();
        for _ in 0..5 {
            drop(take(&state).unwrap());
        }
        assert_eq!(owned::identity(&lock).unwrap(), made);
        assert_eq!(std::fs::metadata(&lock).unwrap().len(), 0);
        std::fs::write(&lock, b"written by something else").unwrap();
        let there = owned::identity(&lock).unwrap();
        for _ in 0..3 {
            drop(take(&state).unwrap());
        }
        assert_eq!(owned::identity(&lock).unwrap(), there);
        assert_eq!(std::fs::read(&lock).unwrap(), b"written by something else");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Check 1 when it is taken: the lock file replaced after this take locked it is let go,
    /// and the one now there is taken (once), within the same bound; the one replaced is left.
    #[cfg(unix)]
    #[test]
    fn a_lock_file_replaced_as_it_is_taken_is_taken_again() {
        let root = scratch("retaken");
        let state = root.join("state");
        drop(take(&state).unwrap());
        let lock = state.join(NAME);
        let first = owned::identity(&lock).unwrap();
        let mut taken = 0;
        let guard = establish(&state)
            .unwrap()
            .lock_within(Duration::from_secs(5), &mut |path| {
                taken += 1;
                if taken == 1 {
                    std::fs::rename(path, root.join("moved-away")).unwrap();
                    std::fs::write(path, b"").unwrap();
                }
            })
            .unwrap();
        assert_eq!(taken, 2);
        let now = owned::identity(&lock).unwrap();
        assert_ne!(now, first);
        assert_eq!(guard.still(), Ok(()));
        assert!(!free(&lock));
        assert_eq!(owned::identity(&root.join("moved-away")).unwrap(), first);
        drop(guard);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Check 1 at the last look: a lock file removed or replaced while it is held is seen.
    #[cfg(unix)]
    #[test]
    fn a_lock_file_replaced_while_held_is_seen() {
        let root = scratch("replaced");
        let state = root.join("state");
        let guard = take(&state).unwrap();
        let lock = state.join(NAME);
        std::fs::rename(&lock, root.join("moved-away")).unwrap();
        let why = guard.still().unwrap_err();
        assert!(
            why.ends_with(") was removed or replaced while it was held"),
            "{why}"
        );
        std::fs::write(&lock, b"").unwrap();
        assert!(guard.still().is_err());
        assert_eq!(guard.still_established(), Ok(()));
        drop(guard);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Windows: the lock file cannot be deleted or renamed while it is held (J6).
    #[cfg(windows)]
    #[test]
    fn a_lock_file_held_cannot_be_deleted_or_renamed() {
        let root = scratch("undeletable");
        let state = root.join("state");
        let guard = take(&state).unwrap();
        let lock = state.join(NAME);
        assert!(std::fs::remove_file(&lock).is_err());
        assert!(std::fs::rename(&lock, root.join("moved-away")).is_err());
        assert_eq!(guard.still(), Ok(()));
        drop(guard);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Check 2, by identity: a state directory that is a link is followed and established
    /// where it leads; pointed elsewhere, taken away, or its directory replaced by another at
    /// the same path (which a comparison of spellings would not see), it is refused.
    #[cfg(unix)]
    #[test]
    fn the_state_directory_is_held_to_the_directory_established() {
        let root = scratch("state");
        let (one, two, link) = (root.join("one"), root.join("two"), root.join("state"));
        std::fs::create_dir(&one).unwrap();
        std::fs::create_dir(&two).unwrap();
        // (Made, or pointed elsewhere: whatever is at `link` is replaced by a link to `to`.)
        let point = |to: &Path| {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(to, &link).unwrap();
        };
        point(&one);

        let guard = take(&link).unwrap();
        assert_eq!(guard.established(), one.canonicalize().unwrap());
        assert!(one.join(NAME).is_file());
        assert_eq!(guard.still(), Ok(()));
        point(&two);
        let why = guard.still_established().unwrap_err();
        let now = format!("it now leads to {}", two.canonicalize().unwrap().display());
        assert!(
            why.contains(") no longer leads to ") && why.ends_with(&now),
            "{why}"
        );
        assert!(guard.still().is_err());
        std::fs::remove_file(&link).unwrap();
        let why = guard.still_established().unwrap_err();
        assert!(why.contains(") no longer leads to "), "{why}");
        drop(guard);

        // The directory replaced by another of the same path: the same spelling, another
        // directory.
        point(&one);
        let guard = take(&link).unwrap();
        std::fs::rename(&one, root.join("one-before")).unwrap();
        std::fs::create_dir(&one).unwrap();
        assert_eq!(
            discover::resolve(&link).as_deref(),
            Some(guard.established())
        );
        let why = guard.still_established().unwrap_err();
        assert!(why.contains(") no longer leads to "), "{why}");
        drop(guard);

        // Pointed elsewhere between its establishment and the lock: refused, nothing changed.
        let why = establish(&link)
            .unwrap()
            .lock_within(Duration::from_secs(5), &mut |_| point(&two))
            .unwrap_err();
        assert!(
            why.contains(") no longer leads to ") && why.ends_with(". Nothing was changed"),
            "{why}"
        );
        assert!(free(&one.join(NAME)), "the lock was not let go");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Established as before (the owner's decision on #248): an absent state directory is
    /// made; a file, or (Unix) a link that leads nowhere, is refused and its target not made.
    #[test]
    fn a_state_directory_is_made_or_refused() {
        let root = scratch("establish");
        let absent = root.join("absent").join("state");
        let established = establish(&absent).unwrap();
        assert_eq!(established.path(), discover::resolve(&absent).unwrap());
        let file = root.join("a-file");
        std::fs::write(&file, b"").unwrap();
        let why = establish(&file).unwrap_err();
        assert!(why.ends_with(") is not a directory"), "{why}");
        let why = take(&file).unwrap_err();
        assert!(
            why.ends_with(") is not a directory. Nothing was changed"),
            "{why}"
        );
        #[cfg(unix)]
        {
            let dangling = root.join("dangling");
            std::os::unix::fs::symlink(root.join("nowhere"), &dangling).unwrap();
            let why = establish(&dangling).unwrap_err();
            assert!(why.contains(") leads nowhere that can be used: "), "{why}");
            assert!(!root.join("nowhere").exists());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A second take in a thread that holds the lock would wait for itself: debug builds stop
    /// it at once.
    #[cfg(debug_assertions)]
    #[test]
    fn a_second_take_in_the_same_thread_is_caught() {
        let root = scratch("nested");
        let state = root.join("state");
        let held = take(&state).unwrap();
        let started = Instant::now();
        let again = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| take(&state)));
        assert!(started.elapsed() < Duration::from_secs(5));
        let said = match again {
            Err(panic) => panic
                .downcast_ref::<&str>()
                .map(|said| said.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default(),
            Ok(taken) => panic!("a second take in the same thread was not caught: {taken:?}"),
        };
        assert!(
            said.contains("taken again in a thread that holds it"),
            "{said}"
        );
        drop(held);
        // Let go, the thread may take it again.
        drop(take(&state).unwrap());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Another thread's take is no nested one: it waits for the first, as another process's.
    #[test]
    fn another_threads_take_waits() {
        let root = scratch("threads");
        let state = root.join("state");
        let guard = take(&state).unwrap();
        let other = state.clone();
        let waiting = std::thread::spawn(move || {
            establish(&other)
                .unwrap()
                .lock_within(Duration::from_millis(100), &mut |_| {})
                .map(drop)
        });
        assert!(waiting.join().unwrap().is_err());
        drop(guard);
        let other = state.clone();
        let after = std::thread::spawn(move || take(&other).map(drop));
        assert_eq!(after.join().unwrap(), Ok(()));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
