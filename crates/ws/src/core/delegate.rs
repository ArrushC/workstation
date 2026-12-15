//! Handing work to a program that owns it: restic, process-compose, rr (stage 2.6a; the
//! owner's decisions L18 and O.5). Narrow on purpose: no records, no supervision of what
//! the tool starts, no time limit, no forced end. The tool owns its graceful shutdown.
//!
//! - **One step** (`hand_over`): on Unix this process becomes the tool (exec), so a signal
//!   to this pid, the terminal's Ctrl-C and the exit status are the tool's own: there is no
//!   separate `ws` parent. On Windows, which has no exec, this process starts the tool and
//!   waits for it as `run_and_wait` does (so it is a waiting parent, and the same rule
//!   applies to its status), and leaves with the tool's whole 32-bit status. (Where the
//!   tool is started through `mise exec`, the process waited for is mise's: on Windows the
//!   pinned mise, 2026.12.0, installs a Ctrl-C handler that does nothing and waits for the
//!   tool with `Command::status`, by its source, so it ends only after the tool.) Unlike
//!   `process::hand_over`, the tool is **not** put in a job that ends it when `ws.exe`
//!   ends: a `ws.exe` that is killed leaves the tool running, which is the tool's to
//!   finish. Where a question is asked before the tool is started (`ws backup` asks mise
//!   where restic is), it is asked under a watch (below) held until the hand-over
//!   (`hand_over_under`): an interrupt while it is answered means the tool is not started
//!   (130). On Unix the watch is put away just before this process becomes the tool.
//! - **A step with more after it** (`run_and_wait`): `backup verify` removes its directory
//!   once restic has ended; `debug check` replays only after a record that was not
//!   cancelled. This process stays as the tool's parent. The terminal's Ctrl-C reaches the
//!   tool (the whole foreground group, as a terminal sends it), and this process notes that
//!   it saw one and goes on waiting: on Unix with a handler that does nothing else (never by
//!   ignoring the signal, which the tool would inherit; an interrupt that was already
//!   ignored when `ws` started is left so, and the tool inherits that as it would have);
//!   on Windows with a console handler that does the same. Once one has been seen, no step
//!   is started (`Step::Cancelled`, 130), whether it came while an earlier step ran or
//!   before the first. A termination or hang-up of
//!   this process alone keeps its default: this process ends, and the tool, which did not
//!   receive it, goes on (no supervisor of the tool's processes). SIGKILL, a host's shutdown
//!   and a terminal that vanishes are limits: nothing here can run after them.

use std::path::Path;
use std::process::{Command, ExitCode};

use super::process::NOT_FOUND;

/// What a step came to: the tool's status as a shell would report it (on Unix 128 plus
/// the signal that ended it; on Windows the whole code), and whether an interrupt was
/// seen while it ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
    pub code: i32,
    pub interrupted: bool,
}

impl Finished {
    /// The status `ws` reports for a step that was the last: the tool's own when it is not
    /// zero; 130 when it is zero but an interrupt was seen (the owner's decision O.5: an
    /// observed cancellation is not reported as an uninterrupted success); else 0.
    pub fn status(&self) -> i32 {
        match (self.code, self.interrupted) {
            (0, true) => 130,
            (code, _) => code,
        }
    }
}

/// Hand the rest of this process to `command` (see the module's description). `program`
/// names it when it cannot start: a message and 127, as a shell reports it.
pub fn hand_over(command: Command, program: &Path) -> ExitCode {
    hand_over_saying(command, program, "")
}

/// `hand_over`, with `also` said after the message when the tool cannot be started (what
/// was left for it, say).
pub fn hand_over_saying(command: Command, program: &Path, also: &str) -> ExitCode {
    #[cfg(windows)]
    {
        // Windows waits for the tool: under a watch, as `run_and_wait` does.
        match Watch::start() {
            Ok(watch) => hand_over_under(watch, command, program, also),
            Err(step) => said(step, program, also),
        }
    }
    #[cfg(not(windows))]
    {
        start_for_good(command, program, also)
    }
}

/// `hand_over_saying` under a watch put in place for a question asked first (mise asked
/// where the tool is, say), so that an interrupt then is not lost: if one has been seen,
/// the tool is not started (130, and `also` said). On Unix the watch is put away first
/// (what was in place before is back), and only then is what it saw read: an interrupt
/// up to that moment was noted and stops the start; one after it has the action this
/// process was started with (by default it ends this process, which has started nothing;
/// after the exec it is the tool's). On Windows the tool is run and waited for under the
/// same watch.
pub fn hand_over_under(watch: Watch, command: Command, program: &Path, also: &str) -> ExitCode {
    #[cfg(windows)]
    {
        match watch.run(command) {
            Ok(finished) => leave(finished.status()),
            Err(step) => said(step, program, also),
        }
    }
    #[cfg(not(windows))]
    {
        if watch.put_away() {
            return said(Step::Cancelled, program, also);
        }
        start_for_good(command, program, also)
    }
}

/// What is said, and the status, when a hand-over has no status of the tool's.
fn said(step: Step, program: &Path, also: &str) -> ExitCode {
    let also = if also.is_empty() {
        String::new()
    } else {
        format!(" {also}")
    };
    match step {
        Step::NotStarted(error) => {
            eprintln!("ws: could not start {}: {error}{also}", program.display());
            ExitCode::from(NOT_FOUND)
        }
        Step::NotWaited(error) => {
            eprintln!(
                "ws: could not wait for {} ({error}); it may still be running",
                program.display()
            );
            ExitCode::FAILURE
        }
        Step::NotWatched(error) => {
            eprintln!("ws: {}{also}", not_watched(&error, program));
            ExitCode::FAILURE
        }
        Step::Cancelled => {
            if !also.is_empty() {
                eprintln!(
                    "ws: interrupted: {} was not started{also}",
                    program.display()
                );
            }
            ExitCode::from(130)
        }
    }
}

/// This process becomes the tool (Unix: exec); returns only if it could not.
#[cfg(not(windows))]
#[cfg_attr(not(unix), allow(unused_mut))]
fn start_for_good(mut command: Command, program: &Path, also: &str) -> ExitCode {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec(); // returns only if it could not start
        said(Step::NotStarted(error), program, also)
    }
    #[cfg(not(unix))]
    {
        match command.status() {
            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
            Err(error) => said(Step::NotStarted(error), program, also),
        }
    }
}

/// Why a step has no status.
#[derive(Debug)]
pub enum Step {
    /// The tool could not be started: nothing ran.
    NotStarted(std::io::Error),
    /// The tool was started and could not be waited for: it may still be running, so
    /// nothing that depends on its end (a cleanup, a next step) may be done.
    NotWaited(std::io::Error),
    /// The handling of an interrupt this process needs while it waits could not be put in
    /// place: the tool was not started (the owner's decision on #244, item 4).
    NotWatched(std::io::Error),
    /// An interrupt was seen before the tool would have started: it was not started, and
    /// the status is 130, as for an observed cancellation (the owner's decision on #244,
    /// item 4).
    Cancelled,
}

/// What is said when the interrupt handling could not be put in place.
pub fn not_watched(error: &std::io::Error, program: &Path) -> String {
    format!(
        "could not set up the handling of Ctrl-C that ws needs while it waits for {} \
         ({error}): it was not started",
        program.display()
    )
}

/// Run `command` to its end, this process staying its parent (see the module's
/// description).
pub fn run_and_wait(command: Command) -> Result<Finished, Step> {
    Watch::start()?.run(command)
}

/// While steps run, and afterwards while what they leave is removed: an interrupt is
/// noted, not acted on, so a second Ctrl-C during the removal does not end this process
/// half-way through it (the tool has ended by then). What was in place before is put
/// back when the watch is dropped.
pub struct Watch(Option<Noting>);

impl Watch {
    /// The interrupt handling in place, or why not (`Step::NotWatched`): then nothing may
    /// be started that this process would wait for. An interrupt this process was started
    /// with ignored is left so, on purpose: that is not a failure.
    pub fn start() -> Result<Watch, Step> {
        Noting::start()
            .map(|noting| Watch(Some(noting)))
            .map_err(Step::NotWatched)
    }

    /// Whether an interrupt has been seen since the watch started.
    pub fn seen(&self) -> bool {
        SEEN.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Put back what was in place before, and only then say whether an interrupt was seen
    /// while the watch was in place (none is lost between the look and the putting back).
    #[cfg_attr(windows, allow(dead_code))]
    pub fn put_away(mut self) -> bool {
        match self.0.take() {
            Some(noting) => noting.stop(),
            None => SEEN.load(std::sync::atomic::Ordering::SeqCst),
        }
    }

    /// Run `command` to its end under this watch; never once an interrupt has been seen
    /// (`Step::Cancelled`: it was not started). One that comes between that look and the
    /// start is noted all the same, and counts as seen while the tool ran.
    pub fn run(&self, mut command: Command) -> Result<Finished, Step> {
        if self.seen() {
            return Err(Step::Cancelled);
        }
        let mut child = command.spawn().map_err(Step::NotStarted)?;
        let waited = child.wait().map_err(Step::NotWaited)?;
        Ok(Finished {
            code: code_of(waited),
            interrupted: self.seen(),
        })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(noting) = self.0.take() {
            noting.stop();
        }
    }
}

/// Leave with `code` as this process's status: on Windows the whole 32-bit code (what
/// `ExitCode` cannot carry is given to the system directly, after the output is flushed);
/// elsewhere its low byte, which is all a status holds.
pub fn leave(code: i32) -> ExitCode {
    if let Ok(byte) = u8::try_from(code) {
        return ExitCode::from(byte);
    }
    if cfg!(windows) {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        std::process::exit(code);
    }
    ExitCode::from(code.to_le_bytes()[0])
}

/// A status as a shell reports it: the code, or 128 plus the signal that ended the tool.
fn code_of(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// While a step runs: an interrupt is noted, not acted on.
struct Noting {
    #[cfg(unix)]
    previous: Option<libc::sigaction>,
    #[cfg(windows)]
    registered: bool,
}

#[cfg(unix)]
extern "C" fn note(_: libc::c_int) {
    SEEN.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(windows)]
unsafe extern "system" fn note_console(event: u32) -> i32 {
    // Ctrl-C and Ctrl-Break: noted, and handled (this process goes on waiting). Anything
    // else (the window closing, a log-off) goes on to the default.
    if event == 0 || event == 1 {
        SEEN.store(true, std::sync::atomic::Ordering::SeqCst);
        1
    } else {
        0
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

#[cfg(test)]
thread_local! {
    /// A test's seam: the next handler installation on this thread fails.
    static FAIL_TO_NOTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Noting {
    fn start() -> std::io::Result<Noting> {
        SEEN.store(false, std::sync::atomic::Ordering::SeqCst);
        #[cfg(test)]
        if FAIL_TO_NOTE.with(|fail| fail.replace(false)) {
            return Err(std::io::Error::other("a test's seam"));
        }
        #[cfg(unix)]
        {
            // SAFETY: plain `sigaction` calls with zeroed structs; the handler only stores
            // to an atomic, which is safe in a signal handler.
            unsafe {
                let mut current: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(libc::SIGINT, std::ptr::null(), &mut current) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if current.sa_sigaction == libc::SIG_IGN {
                    // Ignored when this process was started: left so on purpose, and the
                    // tool inherits it as it would have (no interrupt can be seen).
                    return Ok(Noting { previous: None });
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = note as extern "C" fn(libc::c_int) as usize;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut()) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(Noting {
                    previous: Some(current),
                })
            }
        }
        #[cfg(windows)]
        {
            // SAFETY: registers a handler that only stores to an atomic.
            if unsafe { SetConsoleCtrlHandler(Some(note_console), 1) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Noting { registered: true })
        }
        #[cfg(not(any(unix, windows)))]
        Ok(Noting {})
    }

    /// Put back what was there, and say whether an interrupt was seen.
    fn stop(self) -> bool {
        #[cfg(unix)]
        if let Some(previous) = self.previous {
            // SAFETY: restores the action saved by `start`.
            unsafe { libc::sigaction(libc::SIGINT, &previous, std::ptr::null_mut()) };
        }
        #[cfg(windows)]
        if self.registered {
            // SAFETY: removes the handler `start` registered.
            unsafe { SetConsoleCtrlHandler(Some(note_console), 0) };
        }
        SEEN.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_observed_cancellation_is_never_reported_as_success() {
        let at = |code, interrupted| Finished { code, interrupted }.status();
        assert_eq!(at(0, false), 0);
        assert_eq!(at(0, true), 130);
        assert_eq!(at(7, true), 7);
        assert_eq!(at(130, true), 130);
        assert_eq!(at(3, false), 3);
        assert_eq!(at(-1_073_741_510, true), -1_073_741_510);
    }

    #[cfg(unix)]
    #[test]
    fn a_step_gives_the_tools_status_and_a_missing_tool_is_an_error() {
        let _alone = ALONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut ok = Command::new("/bin/sh");
        ok.args(["-c", "exit 5"]);
        assert_eq!(
            run_and_wait(ok).unwrap(),
            Finished {
                code: 5,
                interrupted: false
            }
        );
        let mut killed = Command::new("/bin/sh");
        killed.args(["-c", "kill -9 $$"]);
        assert_eq!(run_and_wait(killed).unwrap().code, 137);
        assert!(run_and_wait(Command::new("/nonexistent/ws-no-such-tool")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_step_gives_the_tools_whole_status_and_a_missing_tool_is_an_error() {
        let _alone = ALONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut big = Command::new("cmd");
        big.args(["/c", "exit -1073741510"]);
        assert_eq!(run_and_wait(big).unwrap().code, -1_073_741_510);
        assert!(run_and_wait(Command::new("C:\\nonexistent\\ws-no-such-tool.exe")).is_err());
    }

    /// A failure to put the interrupt handling in place is an error, and the tool is not
    /// started (it would otherwise run with no way to see a Ctrl-C).
    #[cfg(unix)]
    #[test]
    fn no_tool_is_started_without_the_interrupt_handling() {
        let _alone = ALONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = crate::core::owned::OwnedDir::make("ws-delegate-test-").unwrap();
        let marker = dir.path().join("started");
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo > \"$0\""]).arg(&marker);
        FAIL_TO_NOTE.with(|fail| fail.set(true));
        let refused = run_and_wait(command);
        assert!(matches!(refused, Err(Step::NotWatched(_))), "{refused:?}");
        assert!(!marker.exists(), "the tool was started");
        // And it is said so.
        let said = not_watched(&std::io::Error::other("x"), Path::new("restic"));
        assert!(
            said.contains("Ctrl-C") && said.ends_with("it was not started"),
            "{said}"
        );
        // The seam is spent: the next start has the handling, and runs the tool.
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo > \"$0\""]).arg(&marker);
        assert_eq!(run_and_wait(command).unwrap().code, 0);
        assert!(marker.exists());
        assert!(dir.remove().complete());
    }

    /// Once an interrupt has been seen, no step is started under that watch (the first
    /// or a later one): `Step::Cancelled`, and nothing ran.
    #[cfg(unix)]
    #[test]
    fn no_step_is_started_after_an_interrupt_was_seen() {
        let _alone = ALONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = crate::core::owned::OwnedDir::make("ws-delegate-test-").unwrap();
        let marker = dir.path().join("started");
        let step = || {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "echo > \"$0\""]).arg(&marker);
            command
        };
        let watch = Watch::start().unwrap();
        assert!(!watch.seen());
        // (What the handler does on an interrupt; raised for real only where SIGINT is not
        // ignored, which a test cannot count on.)
        SEEN.store(true, std::sync::atomic::Ordering::SeqCst);
        let refused = watch.run(step());
        assert!(matches!(refused, Err(Step::Cancelled)), "{refused:?}");
        assert!(!marker.exists(), "a step was started after the interrupt");
        drop(watch);
        // A new watch starts with nothing seen.
        let watch = Watch::start().unwrap();
        assert_eq!(watch.run(step()).unwrap().code, 0);
        assert!(marker.exists());
        drop(watch);
        assert!(dir.remove().complete());
    }

    /// A hand-over under a watch that has seen an interrupt starts nothing: 130. (The tool
    /// named cannot be started, so a start that should not happen shows as 127 instead,
    /// and never replaces the test's own process.)
    #[cfg(unix)]
    #[test]
    fn a_hand_over_after_an_interrupt_starts_nothing() {
        let _alone = ALONE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let none = || Command::new("/nonexistent/ws-delegate-test-no-such-tool");
        let watch = Watch::start().unwrap();
        SEEN.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            hand_over_under(watch, none(), Path::new("tool"), "(left)"),
            ExitCode::from(130)
        );
        // With nothing seen, it is started (here: tried, and named as not found).
        let watch = Watch::start().unwrap();
        assert_eq!(
            hand_over_under(watch, none(), Path::new("tool"), ""),
            ExitCode::from(NOT_FOUND)
        );
    }

    /// The watch is process-wide (one handler, one flag): its tests run one at a time.
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
}
