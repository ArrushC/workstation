//! The one command `ws runs start` runs, and the one `ws bench run` runs, supervised: a
//! narrow command-recording supervisor, not a process manager (the owner's decisions L
//! and N.2).
//!
//! **`runs start`.** The command is started with its own stdin (the terminal's), its
//! stdout and stderr joined on one pipe, and on Unix in a session of its own (`setsid`,
//! decision H4: so a command that asks a question still reads the terminal, and job
//! control does not stop it). A thread reads the pipe as the command writes; this side
//! appends each piece to the log and flushes it at once, and hands it to a thread of its
//! own that writes it to stdout. A slow reader of stdout holds the command back (as a pipe
//! does: the pieces wait, and so in time does the command), but it never holds back the
//! log, the noting of a signal or the end of the run, and nothing read is dropped. If
//! whoever reads stdout goes away, the log goes on.
//!
//! - **Normal completion.** When the command has exited and its output has ended, the
//!   run is over; the record is finished, and then what is still to be shown is shown.
//!   Something the command started and left running is left so; if such a process still
//!   holds the output open for five seconds after the command exited with nothing more
//!   coming, this side stops waiting for it and says so. A signal noted then stops that
//!   wait the same way: the command has ended, its own status is recorded, and nothing it
//!   left is ended. Nothing is ended as a side effect of a success.
//! - **SIGINT and SIGTERM** (`signals`). The first one noted while the command runs ends
//!   copying; the same signal goes to the command's process group (the one its session
//!   made: on Unix the group's number is the command's pid, and the command is not waited
//!   for, so not reaped, until the end: the number stays the group's and cannot pass to
//!   anything else); after five seconds of grace, counted once from the first signal,
//!   whatever of the group is left is killed (SIGKILL). The run is recorded and returned as
//!   130 (SIGINT) or 143 (SIGTERM). Output that reaches the pipe after the signal is read
//!   and discarded, so a command that writes a great deal cannot block on a full pipe while
//!   it is ending.
//! - **A log that cannot be written.** The command is stopped the same way (SIGTERM,
//!   grace, SIGKILL): it does not go on running unrecorded. The record says why, and says
//!   whether the end of the command was established.
//! - **Ownership.** A SIGCHLD that was ignored when this program started would let the
//!   system reap the command at once, and its number could pass to another process: so
//!   it is not ignored here (and is ignored again in the command, as it inherited it). If
//!   the command's status cannot be read all the same, nothing more is sent to it, and the
//!   record says its status is unknown.
//! - **What is not established is said**: a process of the group still there after the
//!   kill, or (Windows) a command that could not be put in a job. A process that left the
//!   command's session (`setsid`, a daemon) is beyond the group and is not reached: a
//!   documented limit. SIGKILL of `ws` itself and power loss are beyond this program.
//!
//! **Windows.** No sessions: the command is put in a job object as soon as it has started
//! (the job does not hold what it started before the assignment, and the assignment can
//! fail: either is said). Ctrl-C reaches the command from the console as well; the handler
//! notes it for this side, which waits five seconds and then ends the job (or, with no
//! job, the command). What is left in the job is counted by the job itself. After a normal
//! completion the job's kill-on-close rule is taken off, so what the command left running
//! stays. Exit codes are kept whole (32 bits, unsigned).
//!
//! **`bench run`.** hyperfine runs in the terminal, with this program's stdin, stdout and
//! stderr, and (Unix) in this program's process group, as the Python ran it: a Ctrl-C at
//! the terminal reaches it directly. On a signal noted here, the same signal goes to it
//! (by its pid, not yet reaped), and after five seconds it is killed; what hyperfine had
//! started at that moment is hyperfine's to end, and that is said. On Windows, as for
//! `runs start`, its job's rule is taken off after a normal completion.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, TrySendError};
use std::time::{Duration, Instant};

use super::signals::{self, Signal};

/// How long a command is given to end after it was asked to.
pub const GRACE: Duration = Duration::from_secs(5);
/// How long, after the command exited, what it started may keep its output open.
pub const HELD_OPEN: Duration = Duration::from_secs(5);
/// How long the end of a kill is waited for before it is said not to be established.
const CONFIRM: Duration = Duration::from_secs(2);
/// The longest wait between two looks at signals, the command and its output.
const TICK: Duration = Duration::from_millis(20);

/// How a supervised command ended, as the record and the shell are told.
pub struct Supervised {
    /// The record's `exit_code`: the command's code (Windows: unsigned, 32 bits), minus
    /// the number of a signal that ended it by itself (Unix), or 130/143 for a signal this
    /// side handled. `None` when it could not be read: the record says `null`.
    pub recorded: Option<i64>,
    /// What `ws` returns: the command's code, 128 plus a signal's number, 130/143.
    pub returned: i64,
    /// The record's `error`, when there is one.
    pub error: Option<String>,
    /// What could not be established, for stderr.
    pub said: Vec<String>,
    /// What is still to be shown on stdout after the record is finished.
    pub showing: Option<Showing>,
}

impl std::fmt::Debug for Supervised {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supervised")
            .field("recorded", &self.recorded)
            .field("returned", &self.returned)
            .field("error", &self.error)
            .field("said", &self.said)
            .finish()
    }
}

impl Supervised {
    fn silent_127() -> Self {
        Supervised {
            recorded: Some(127),
            returned: 127,
            error: None,
            said: Vec::new(),
            showing: None,
        }
    }

    fn not_started(error: String) -> Self {
        Supervised {
            recorded: Some(127),
            returned: 127,
            error: Some(error),
            said: Vec::new(),
            showing: None,
        }
    }

    fn handled(signal: Signal, error: Option<String>, said: Vec<String>) -> Self {
        let code = i64::from(signal.status());
        Supervised {
            recorded: Some(code),
            returned: code,
            error,
            said,
            showing: None,
        }
    }

    fn of(status: Option<ExitStatus>, said: Vec<String>) -> Self {
        match status {
            Some(status) => {
                let (recorded, returned) = codes(status);
                Supervised {
                    recorded: Some(recorded),
                    returned,
                    error: None,
                    said,
                    showing: None,
                }
            }
            None => Supervised {
                recorded: None,
                returned: 1,
                error: Some("the command's status could not be read".to_string()),
                said,
                showing: None,
            },
        }
    }

    /// Show what is still to be shown: until it is shown, its reader goes away, or a
    /// signal is noted (then it is left: the record is already finished).
    pub fn finish_showing(&mut self) {
        if let Some(showing) = self.showing.take()
            && let Some(error) = showing.finish()
        {
            super::show::warn(&format!(
                "the output could not be shown ({error}); the run's log has all of it"
            ));
        }
    }
}

/// The thread that writes the command's output to stdout, and what is still to go to it.
pub struct Showing {
    pending: Option<Vec<u8>>,
    to_show: Option<mpsc::SyncSender<Vec<u8>>>,
    display: std::thread::JoinHandle<Option<io::Error>>,
    /// Disconnected when the display thread has ended (nothing is ever sent on it).
    display_ended: mpsc::Receiver<()>,
}

impl Showing {
    fn start() -> Self {
        let (to_show, shown) = mpsc::sync_channel::<Vec<u8>>(8);
        let (ending, display_ended) = mpsc::channel::<()>();
        let display = std::thread::spawn(move || {
            // Dropped when this thread ends: what `finish` waits for.
            let _ending = ending;
            let mut out = io::stdout().lock();
            for chunk in shown {
                if let Err(error) = out.write_all(&chunk).and_then(|()| out.flush()) {
                    return (error.kind() != io::ErrorKind::BrokenPipe).then_some(error);
                }
            }
            None
        });
        Showing {
            pending: None,
            to_show: Some(to_show),
            display,
            display_ended,
        }
    }

    /// Whether a piece is waiting to be handed to the display.
    fn holding(&self) -> bool {
        self.pending.is_some()
    }

    /// Hand `chunk` over, or keep it while the display is full.
    fn offer(&mut self, chunk: Vec<u8>) {
        if self.to_show.is_some() {
            self.pending = Some(chunk);
            self.hand_over();
        }
    }

    /// Try to hand the waiting piece over; it stays waiting if the display is full.
    fn hand_over(&mut self) {
        let Some(chunk) = self.pending.take() else {
            return;
        };
        let Some(to_show) = &self.to_show else {
            return;
        };
        match to_show.try_send(chunk) {
            Ok(()) => {}
            Err(TrySendError::Full(chunk)) => self.pending = Some(chunk),
            // The display has ended (its reader went away): nothing more is shown.
            Err(TrySendError::Disconnected(_)) => self.to_show = None,
        }
    }

    /// Show nothing more.
    fn stop(&mut self) {
        self.pending = None;
        self.to_show = None;
    }

    fn finish(mut self) -> Option<io::Error> {
        while self.pending.is_some() && self.to_show.is_some() {
            if signals::noted().is_some() {
                return None;
            }
            self.hand_over();
            if self.pending.is_some() {
                std::thread::sleep(TICK);
            }
        }
        self.to_show = None;
        // Until the display has written what it has (waited for as it happens, looking
        // at the signals at least every `TICK`).
        loop {
            if signals::noted().is_some() {
                return None;
            }
            match self.display_ended.recv_timeout(TICK) {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                _ => break,
            }
        }
        self.display.join().ok().flatten()
    }
}

/// (recorded, returned) for an exit status.
fn codes(status: ExitStatus) -> (i64, i64) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return (-i64::from(signal), 128 + i64::from(signal));
        }
        let code = i64::from(status.code().unwrap_or(1));
        (code, code)
    }
    #[cfg(windows)]
    {
        let code = i64::from(status.code().unwrap_or(1) as u32);
        (code, code)
    }
}

/// What the Python's `OSError` says when a program cannot be started.
pub fn start_error(error: &io::Error, program: &str) -> String {
    // Windows: the standard library looks for the program itself before the system is
    // asked, and says so in words of its own. The Python asks the system, whose answers
    // for the same two cases these are.
    #[cfg(windows)]
    if error.raw_os_error().is_none() {
        match error.kind() {
            io::ErrorKind::NotFound => {
                return "[WinError 2] The system cannot find the file specified".to_string();
            }
            io::ErrorKind::InvalidInput => {
                return "[WinError 87] The parameter is incorrect".to_string();
            }
            _ => {}
        }
    }
    let text = error.to_string();
    let words = match text.find(" (os error ") {
        Some(at) => text[..at].trim_end_matches('.').to_string(),
        None => text,
    };
    let number = error.raw_os_error().unwrap_or(0);
    if cfg!(windows) {
        format!("[WinError {number}] {words}")
    } else {
        format!(
            "[Errno {number}] {words}: {}",
            crate::workspace::args::python_repr(program)
        )
    }
}

/// The command for `argv` in `cwd`. On Unix a name without a `/` is looked for as the
/// Python's `subprocess` looks for it: in each directory of `PATH` (one relative to `cwd`
/// as the command will be there), the first that can be run; if none can be, the first
/// refusal that is not "not there" is the error (so an empty name, which names each
/// directory itself, is "Permission denied").
fn command_for(argv: &[String], cwd: &Path) -> Result<Command, String> {
    let (program, args) = argv.split_first().ok_or("no command")?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let found = if program.contains('/') {
            std::path::PathBuf::from(program)
        } else {
            let path = std::env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into());
            let mut refused: Option<i32> = None;
            let mut found = None;
            for dir in std::env::split_paths(&path) {
                let candidate = dir.join(program);
                let at = if candidate.is_absolute() {
                    candidate.clone()
                } else {
                    cwd.join(&candidate)
                };
                let Ok(c_path) = std::ffi::CString::new(at.as_os_str().as_encoded_bytes()) else {
                    continue;
                };
                // SAFETY: a NUL-terminated path; `access` only asks.
                let runnable = unsafe { libc::access(c_path.as_ptr(), libc::X_OK) } == 0
                    && std::fs::metadata(&at).is_ok_and(|meta| meta.is_file());
                if runnable {
                    found = Some(at);
                    break;
                }
                let error = if std::fs::metadata(&at).is_ok() {
                    libc::EACCES
                } else {
                    io::Error::last_os_error()
                        .raw_os_error()
                        .unwrap_or(libc::ENOENT)
                };
                if refused.is_none() && error != libc::ENOENT && error != libc::ENOTDIR {
                    refused = Some(error);
                }
            }
            match found {
                Some(found) => found,
                None => {
                    let error = io::Error::from_raw_os_error(refused.unwrap_or(libc::ENOENT));
                    return Err(start_error(&error, program));
                }
            }
        };
        let mut command = Command::new(found);
        command.arg0(program).args(args).current_dir(cwd);
        Ok(command)
    }
    #[cfg(not(unix))]
    {
        let mut command = Command::new(program);
        command.args(args).current_dir(cwd);
        Ok(command)
    }
}

/// `ws runs start`'s command: run, its output copied to `log` and to stdout.
pub fn run_captured(
    argv: &[String],
    cwd: &Path,
    log: &mut std::fs::File,
    log_path: &Path,
) -> Supervised {
    if let Some(signal) = signals::noted() {
        return Supervised::handled(
            signal,
            Some("interrupted before the command was started; it was not started".into()),
            Vec::new(),
        );
    }
    let mut command = match command_for(argv, cwd) {
        Ok(command) => command,
        Err(error) => return Supervised::not_started(error),
    };
    let (reader, writer) = match io::pipe() {
        Ok(pair) => pair,
        Err(error) => return Supervised::not_started(error.to_string()),
    };
    let second = match writer.try_clone() {
        Ok(second) => second,
        Err(error) => return Supervised::not_started(error.to_string()),
    };
    command
        .stdin(Stdio::inherit())
        .stdout(writer)
        .stderr(second);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: `setsid` is async-signal-safe, and nothing else runs between fork and exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                signals::as_inherited_in_the_child();
                Ok(())
            });
        }
    }
    let spawned = command.spawn();
    // The pipe's writing ends are the command's alone now: dropping them here is what lets
    // the reading end see the end of the output.
    drop(command);
    let child = match spawned {
        Ok(child) => child,
        Err(error) => return Supervised::not_started(start_error(&error, &argv[0])),
    };
    Owned::new(child).supervise_captured(reader, log, log_path)
}

/// `ws bench run`'s command: run in this terminal, as it is.
pub fn run_inherited(argv: &[String], cwd: &Path) -> Supervised {
    if let Some(signal) = signals::noted() {
        return Supervised::handled(
            signal,
            Some("interrupted before the command was started; it was not started".into()),
            Vec::new(),
        );
    }
    let mut command = match command_for(argv, cwd) {
        Ok(command) => command,
        Err(_) => return Supervised::silent_127(),
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: one async-signal-safe call between fork and exec.
        unsafe {
            command.pre_exec(|| {
                signals::as_inherited_in_the_child();
                Ok(())
            });
        }
    }
    match command.spawn() {
        Ok(child) => Owned::new(child).supervise_inherited(),
        // As the Python's `core.run`: a program that cannot be started is 127, unsaid.
        Err(_) => Supervised::silent_127(),
    }
}

/// The command this side started, held: not reaped until the end (Unix), its handle and
/// job kept (Windows).
struct Owned {
    child: Child,
    #[cfg(windows)]
    tie: crate::core::process::waiting::Tie,
    said: Vec<String>,
    /// The command's status cannot be read: nothing more is sent to it.
    lost: bool,
}

/// What `Owned::exited` found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    Running,
    Exited,
    /// Its status cannot be read: it is not this side's to signal any more.
    Lost,
}

impl Owned {
    fn new(child: Child) -> Self {
        #[allow(unused_mut)]
        let mut said = Vec::new();
        #[cfg(windows)]
        let tie = {
            // Debug builds only (the tests'): a job that could not be made, to see what is
            // said and done then. A released binary always asks for one.
            #[cfg(debug_assertions)]
            let refused = std::env::var_os("WS_DEBUG_NO_JOB").is_some_and(|value| value == "1");
            #[cfg(not(debug_assertions))]
            let refused = false;
            let tie = if refused {
                crate::core::process::waiting::Tie::none()
            } else {
                crate::core::process::waiting::Tie::to(&child)
            };
            if !tie.made() {
                said.push(
                    "the command could not be put in a job of its own: what it starts may \
                     outlive an interrupt"
                        .to_string(),
                );
            }
            tie
        };
        Owned {
            child,
            #[cfg(windows)]
            tie,
            said,
            lost: false,
        }
    }

    /// Whether the command has exited. Unix: asked without reaping it, so its number
    /// stays its own (and its group's) until `reap`.
    fn exited(&mut self) -> Seen {
        if self.lost {
            return Seen::Lost;
        }
        #[cfg(unix)]
        {
            let pid: libc::id_t = self.child.id();
            // SAFETY: a zeroed structure the call fills; `WNOWAIT` leaves the child unreaped.
            let (done, from, error) = unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                let done = libc::waitid(
                    libc::P_PID,
                    pid,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                );
                (done, info.si_pid(), std::io::Error::last_os_error())
            };
            match (done, from) {
                (0, 0) => Seen::Running,
                (0, _) => Seen::Exited,
                _ if error.raw_os_error() == Some(libc::EINTR) => Seen::Running,
                _ => {
                    self.lost = true;
                    self.said.push(format!(
                        "the command's status cannot be read ({error}): ws sends it nothing more"
                    ));
                    Seen::Lost
                }
            }
        }
        #[cfg(windows)]
        {
            match self.child.try_wait() {
                Ok(Some(_)) => Seen::Exited,
                Ok(None) => Seen::Running,
                Err(error) => {
                    self.lost = true;
                    self.said.push(format!(
                        "the command's status cannot be read ({error}): ws sends it nothing more"
                    ));
                    Seen::Lost
                }
            }
        }
    }

    /// Send `signal` to the command's process group (`group`) or to the command alone.
    /// Only while it is not reaped, and never once its status is lost. Windows: nothing
    /// to send (the console has).
    #[cfg_attr(windows, allow(unused_variables))]
    fn send(&self, number: i32, group: bool) {
        #[cfg(unix)]
        {
            if self.lost {
                return;
            }
            let Ok(pid) = libc::pid_t::try_from(self.child.id()) else {
                return;
            };
            if pid <= 0 {
                return;
            }
            let target = if group { -pid } else { pid };
            // SAFETY: the pid of a child this side holds and has not reaped.
            unsafe { libc::kill(target, number) };
        }
    }

    /// Whether anything of the command's other than the command itself is still there:
    /// its process group (Linux: read from `/proc`), or its job (Windows: counted by the
    /// job). `None` where that cannot be told.
    fn others_alive(&self, command_exited: bool) -> Option<bool> {
        #[cfg(target_os = "linux")]
        {
            let _ = command_exited;
            let leader = self.child.id();
            let entries = std::fs::read_dir("/proc").ok()?;
            for entry in entries.flatten() {
                let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                    continue;
                };
                if pid == leader {
                    continue;
                }
                let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
                    continue;
                };
                let Some((_, rest)) = stat.rsplit_once(')') else {
                    continue;
                };
                let fields: Vec<&str> = rest.split_whitespace().collect();
                let (Some(state), Some(group)) = (fields.first(), fields.get(2)) else {
                    continue;
                };
                if group.parse::<u32>().ok() == Some(leader) && *state != "Z" && *state != "X" {
                    return Some(true);
                }
            }
            Some(false)
        }
        #[cfg(windows)]
        {
            let active = self.tie.active()?;
            Some(active > u32::from(!command_exited))
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = command_exited;
            None
        }
    }

    /// Everything that is left ended at once: the group (Unix) or the job, else the
    /// command (Windows).
    fn kill(&mut self) {
        #[cfg(unix)]
        self.send(libc::SIGKILL, true);
        #[cfg(windows)]
        if !self.lost && !self.tie.terminate(1) {
            let _ = self.child.kill();
        }
    }

    /// The command's status, once it has exited (Unix: reaping it now).
    fn reap(&mut self) -> Option<ExitStatus> {
        if self.lost {
            return None;
        }
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status),
            _ => None,
        }
    }

    /// Windows: after a normal completion, what the command left running is let go of.
    fn let_go(&mut self) {
        #[cfg(windows)]
        if !self.tie.release() {
            self.said.push(
                "what the command left running could not be released from ws's job: it ends \
                 when ws exits"
                    .to_string(),
            );
        }
    }

    fn supervise_captured(
        mut self,
        reader: io::PipeReader,
        log: &mut std::fs::File,
        log_path: &Path,
    ) -> Supervised {
        let (sender, chunks) = mpsc::sync_channel::<Vec<u8>>(READ_AHEAD);
        std::thread::spawn(move || {
            let mut reader = reader;
            let mut buffer = vec![0u8; 65536];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => {
                        if sender.send(buffer[..read].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
        let mut showing = Showing::start();
        let mut ended = false;
        let mut exited_at: Option<Instant> = None;
        // From when the command has exited and nothing has come since (and nothing is
        // waiting to be shown): what `HELD_OPEN` counts.
        let mut quiet_since: Option<Instant> = None;
        let mut stopping: Option<Stopping> = None;
        let mut journal: Option<String> = None;
        let mut waited_out = false;
        loop {
            if stopping.is_none()
                && !self.lost
                && let Some(signal) = signals::noted()
            {
                if exited_at.is_some() {
                    // The command has ended: nothing more is shown, and nothing it left is
                    // ended. What it wrote and is not yet logged (the display was behind,
                    // so reading had paused) is logged now, until its output ends, nothing
                    // more comes for a moment, or the grace from the signal is over.
                    showing.stop();
                    match drain(&chunks, log, Instant::now() + GRACE) {
                        Drained::Ended => self.said.push(
                            "interrupted after the command had ended: the rest of its output \
                             was not shown; the run's log has all of it"
                                .to_string(),
                        ),
                        Drained::StillHeld => self.said.push(
                            "interrupted while waiting for the output of what the command left \
                             running: ws stopped waiting, and left it running"
                                .to_string(),
                        ),
                        Drained::Failed(error) => {
                            journal = Some(format!(
                                "the output could not be written to the run's log: {}",
                                super::show::os_error(&error, log_path)
                            ));
                        }
                    }
                    waited_out = true;
                    break;
                }
                showing.stop();
                // What the reader had already taken from the pipe (the display was
                // behind, or it had not yet been looked at) was captured before the
                // signal: it is logged, not shown. What comes after is read and let go.
                if let Err(error) = log_what_was_read(&chunks, log) {
                    journal = Some(format!(
                        "the output could not be written to the run's log: {}",
                        super::show::os_error(&error, log_path)
                    ));
                }
                stopping = Some(self.begin(Reason::Signal(signal)));
            }
            if showing.holding() {
                // The display is behind: the next piece waits (so, in time, does the
                // command, as with any pipe), and so does reading.
                showing.hand_over();
                if showing.holding() {
                    std::thread::sleep(TICK);
                }
            } else if ended {
                std::thread::sleep(TICK);
            } else {
                match chunks.recv_timeout(TICK) {
                    Ok(chunk) if stopping.is_none() => {
                        quiet_since = None;
                        if let Err(error) = log.write_all(&chunk).and_then(|()| log.flush()) {
                            journal = Some(format!(
                                "the output could not be written to the run's log: {}",
                                super::show::os_error(&error, log_path)
                            ));
                            showing.stop();
                            stopping = Some(self.begin(Reason::Journal));
                        } else {
                            showing.offer(chunk);
                        }
                    }
                    // After a signal or a journal failure: read and let go.
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => ended = true,
                }
            }
            if exited_at.is_none() {
                match self.exited() {
                    Seen::Running => {}
                    Seen::Exited => exited_at = Some(Instant::now()),
                    Seen::Lost => break,
                }
            }
            match &mut stopping {
                None => {
                    if exited_at.is_some() && !showing.holding() {
                        if ended {
                            break;
                        }
                        let quiet = *quiet_since.get_or_insert_with(Instant::now);
                        if quiet.elapsed() >= HELD_OPEN {
                            self.said.push(format!(
                                "something the command started still holds its output open; ws \
                                 stopped waiting for it after {} s and left it running",
                                HELD_OPEN.as_secs()
                            ));
                            break;
                        }
                    } else {
                        quiet_since = None;
                    }
                }
                Some(stop) => {
                    let alone = exited_at.is_some()
                        && match self.others_alive(true) {
                            Some(any) => !any,
                            // Windows with no job: nothing beyond the command can be
                            // reached (and that was said).
                            None => cfg!(windows),
                        };
                    if alone {
                        break;
                    }
                    if Instant::now() >= stop.until {
                        if stop.killed {
                            self.said.push(
                                "it could not be established that every process of the \
                                 command ended"
                                    .to_string(),
                            );
                            break;
                        }
                        self.kill();
                        stop.killed = true;
                        stop.until = Instant::now() + CONFIRM;
                    }
                }
            }
        }
        let status = self.reap();
        if stopping.is_none() {
            self.let_go();
        }
        let said = std::mem::take(&mut self.said);
        if stopping.is_none()
            && let Some(journal) = journal.take()
        {
            // (A log that failed while what was written after the command ended was
            // being logged: the command's own status stands, and the record says so.)
            let mut supervised = Supervised::of(status, said);
            supervised.error = Some(journal);
            supervised.returned = if supervised.returned != 0 {
                supervised.returned
            } else {
                1
            };
            supervised.showing = Some(showing);
            return supervised;
        }
        let mut supervised = match (stopping.map(|stop| stop.reason), status) {
            // (A log that failed as what was read before the signal was being logged:
            // the run still ends as the signal says, and the record says why.)
            (Some(Reason::Signal(signal)), _) => Supervised::handled(signal, journal, said),
            (Some(Reason::Journal), status) => Supervised {
                recorded: status.map(|status| codes(status).0),
                returned: 1,
                error: journal.map(|journal| match status {
                    Some(_) => format!("{journal}; the command was stopped"),
                    None => format!(
                        "{journal}; ws tried to stop the command, and its end could not be \
                         established"
                    ),
                }),
                said,
                showing: None,
            },
            (None, status) => Supervised::of(status, said),
        };
        // (After a signal it shows nothing more: `finish_showing` sees the note.)
        let _ = waited_out;
        supervised.showing = Some(showing);
        supervised
    }

    fn begin(&mut self, reason: Reason) -> Stopping {
        #[cfg(unix)]
        {
            let number = match reason {
                Reason::Signal(signal) => signal.number(),
                Reason::Journal => libc::SIGTERM,
            };
            self.send(number, true);
        }
        #[cfg(windows)]
        if matches!(reason, Reason::Journal) {
            // No signal to ask a Windows program to end by: it is ended now.
            self.kill();
            return Stopping {
                reason,
                until: Instant::now() + CONFIRM,
                killed: true,
            };
        }
        Stopping {
            reason,
            until: Instant::now() + GRACE,
            killed: false,
        }
    }

    fn supervise_inherited(mut self) -> Supervised {
        let mut stopping: Option<(Signal, Instant, bool)> = None;
        while self.exited() == Seen::Running {
            if stopping.is_none()
                && let Some(signal) = signals::noted()
            {
                self.send(signal.number(), false);
                stopping = Some((signal, Instant::now() + GRACE, false));
            }
            if let Some((_, until, killed)) = &mut stopping
                && Instant::now() >= *until
            {
                if *killed {
                    self.said
                        .push("it could not be established that the command ended".into());
                    break;
                }
                #[cfg(unix)]
                self.send(libc::SIGKILL, false);
                #[cfg(windows)]
                self.kill();
                *killed = true;
                *until = Instant::now() + CONFIRM;
            }
            std::thread::sleep(TICK);
        }
        let status = self.reap();
        // A signal this side noted is the run's end, even when the command it reached on
        // its own (hyperfine shares the terminal's interrupt) ended before this side
        // passed it on: it is recorded and returned as handled (130, 143).
        let stopping = stopping.or_else(|| signals::noted().map(|s| (s, Instant::now(), false)));
        match stopping {
            Some((signal, _, _)) => {
                if cfg!(unix) {
                    self.said.push(
                        "the signal went to hyperfine; what it had started at that moment is \
                         hyperfine's to end, and ws does not establish that it did"
                            .to_string(),
                    );
                }
                let said = std::mem::take(&mut self.said);
                Supervised::handled(signal, None, said)
            }
            None => {
                self.let_go();
                let said = std::mem::take(&mut self.said);
                Supervised::of(status, said)
            }
        }
    }
}

/// How many pieces the reader may have taken from the pipe that are not yet logged.
const READ_AHEAD: usize = 8;

/// Log the pieces the reader had already taken when a signal was noted: those in the
/// channel, and, when it was full, the one the reader was waiting to put in (waited for
/// one `TICK` at most). Never more than that, so a command that keeps writing cannot
/// keep it here.
fn log_what_was_read(chunks: &mpsc::Receiver<Vec<u8>>, log: &mut std::fs::File) -> io::Result<()> {
    let mut taken = 0;
    while taken < READ_AHEAD {
        let Ok(chunk) = chunks.try_recv() else {
            return Ok(());
        };
        log.write_all(&chunk).and_then(|()| log.flush())?;
        taken += 1;
    }
    if let Ok(chunk) = chunks.recv_timeout(TICK) {
        log.write_all(&chunk).and_then(|()| log.flush())?;
    }
    Ok(())
}

/// How long the output is read, once the command has ended and a signal says to stop,
/// for what it wrote and is not yet logged.
const DRAIN_QUIET: Duration = Duration::from_millis(500);

enum Drained {
    /// The output ended: all of it is in the log.
    Ended,
    /// Nothing came for `DRAIN_QUIET`, or output still came at `until`: something the
    /// command left still holds it.
    StillHeld,
    Failed(io::Error),
}

/// Log what the reader has, and what comes, until the output ends, stays quiet, or
/// `until` (so something that keeps writing cannot hold `ws` after a signal).
fn drain(chunks: &mpsc::Receiver<Vec<u8>>, log: &mut std::fs::File, until: Instant) -> Drained {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Drained::StillHeld;
        }
        match chunks.recv_timeout(left.min(DRAIN_QUIET)) {
            Ok(chunk) => {
                if let Err(error) = log.write_all(&chunk).and_then(|()| log.flush()) {
                    return Drained::Failed(error);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Drained::Ended,
            Err(mpsc::RecvTimeoutError::Timeout) => return Drained::StillHeld,
        }
    }
}

#[derive(Clone, Copy)]
enum Reason {
    Signal(Signal),
    Journal,
}

struct Stopping {
    reason: Reason,
    until: Instant,
    killed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_log(name: &str) -> (std::path::PathBuf, std::fs::File) {
        let path =
            std::env::temp_dir().join(format!("ws-supervise-{}-{name}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = std::fs::File::create(&path).unwrap();
        (path, file)
    }

    /// At a signal, what the reader had already taken is logged in order: a full channel
    /// and the piece the reader was waiting to put in, and nothing it read afterwards.
    #[test]
    fn what_was_read_before_a_signal_is_logged_and_no_more() {
        let (sender, chunks) = mpsc::sync_channel::<Vec<u8>>(READ_AHEAD);
        for n in 0..READ_AHEAD {
            sender.send(vec![b'a' + n as u8]).unwrap();
        }
        // The reader, waiting to put in the piece it read before the signal, then reading
        // one more after it.
        let ready = std::sync::Arc::new(std::sync::Barrier::new(2));
        let reader = std::thread::spawn({
            let ready = ready.clone();
            move || {
                ready.wait();
                sender.send(b"9".to_vec()).unwrap();
                sender.send(b"after".to_vec()).unwrap();
            }
        });
        ready.wait();
        // (So that it is waiting in `send` when the signal is looked at.)
        std::thread::sleep(Duration::from_millis(100));
        let (path, mut log) = scratch_log("read");
        log_what_was_read(&chunks, &mut log).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdefgh9");
        assert_eq!(chunks.recv().unwrap(), b"after");
        reader.join().unwrap();
        std::fs::remove_file(&path).unwrap();
    }

    /// A channel that was not full is logged without waiting for more.
    #[test]
    fn a_channel_that_was_not_full_is_logged_as_it_is() {
        let (sender, chunks) = mpsc::sync_channel::<Vec<u8>>(READ_AHEAD);
        sender.send(b"one ".to_vec()).unwrap();
        sender.send(b"two".to_vec()).unwrap();
        let (path, mut log) = scratch_log("partial");
        log_what_was_read(&chunks, &mut log).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"one two");
        sender.send(b"later".to_vec()).unwrap();
        assert_eq!(chunks.recv().unwrap(), b"later");
        std::fs::remove_file(&path).unwrap();
    }

    /// A log that cannot be written is said, not passed over.
    #[test]
    fn a_log_that_cannot_be_written_is_said() {
        let (sender, chunks) = mpsc::sync_channel::<Vec<u8>>(READ_AHEAD);
        sender.send(b"lost?".to_vec()).unwrap();
        let (path, log) = scratch_log("readonly");
        drop(log);
        let mut read_only = std::fs::File::open(&path).unwrap();
        assert!(log_what_was_read(&chunks, &mut read_only).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
