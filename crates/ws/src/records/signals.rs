//! The interrupts `ws runs start` and `ws bench run` act on, so that a run is finished
//! truthfully instead of being left `running` (the owner's decisions L and N.2).
//!
//! **Unix.** SIGINT, SIGTERM and SIGHUP are caught, each only where it was not being
//! ignored when this program started (a job a shell started in the background ignores
//! SIGINT, `nohup` ignores SIGHUP, and the command must go on ignoring them; the Python
//! behaves so too). The handler does one thing,
//! which is safe in a signal handler: it notes the first signal in an atomic number. No
//! allocation, no lock, no output. The supervisor looks at the number between the short
//! waits of its loop, so a blocking read of the command's output never delays it.
//!
//! **Windows.** Ctrl-C and Ctrl-Break are caught by a console handler that notes them the
//! same way and tells the system they were handled, so this program outlives them and
//! finishes the record. (The console sends them to the command too; the supervisor acts on
//! the note: see `supervise`.) Closing the window, logging off and shutting down are left
//! to the system's default.
//!
//! Repeated signals change nothing: the first is the one acted on, and it decides what is
//! recorded (130, 143 or 129).

use std::sync::atomic::{AtomicI32, Ordering};

/// The first signal noted, or 0.
static NOTED: AtomicI32 = AtomicI32::new(0);

/// A signal the supervisor acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// Ctrl-C: recorded and returned as 130.
    Interrupt,
    /// SIGTERM: recorded and returned as 143.
    Terminate,
    /// SIGHUP (the terminal went away): recorded and returned as 129.
    Hangup,
}

impl Signal {
    pub fn number(self) -> i32 {
        match self {
            Signal::Interrupt => 2,
            Signal::Terminate => 15,
            Signal::Hangup => 1,
        }
    }

    /// What is recorded and returned when the supervisor handled it.
    pub fn status(self) -> i32 {
        128 + self.number()
    }
}

/// The signal noted, if one was.
pub fn noted() -> Option<Signal> {
    match NOTED.load(Ordering::SeqCst) {
        2 => Some(Signal::Interrupt),
        15 => Some(Signal::Terminate),
        1 => Some(Signal::Hangup),
        _ => None,
    }
}

fn note(number: i32) {
    let _ = NOTED.compare_exchange(0, number, Ordering::SeqCst, Ordering::SeqCst);
}

/// Start noting the signals. Whether each could be caught, for the caller to say so when
/// one could not. On Unix also: SIGCHLD is not left ignored (were it, the system would
/// reap the command at once and its number could pass to another process while this side
/// still meant to signal it); `as_inherited_in_the_child` puts it back in the command.
pub fn catch() -> Result<(), String> {
    os::catch()
}

/// In the command, between fork and exec: SIGCHLD as the command would have inherited it
/// (ignored, if it was ignored when this program started). Async-signal-safe.
#[cfg(unix)]
pub fn as_inherited_in_the_child() {
    if CHLD_WAS_IGNORED.load(Ordering::SeqCst) {
        // SAFETY: `signal` is async-signal-safe.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    }
}

#[cfg(unix)]
static CHLD_WAS_IGNORED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(unix)]
mod os {
    extern "C" fn handler(number: libc::c_int) {
        super::note(number);
    }

    pub fn catch() -> Result<(), String> {
        // SAFETY: plain calls with zeroed structures.
        unsafe {
            let mut current: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut current) == 0
                && current.sa_sigaction == libc::SIG_IGN
            {
                super::CHLD_WAS_IGNORED.store(true, std::sync::atomic::Ordering::SeqCst);
                libc::signal(libc::SIGCHLD, libc::SIG_DFL);
            }
        }
        for number in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: plain calls with zeroed structures; the handler only stores to an
            // atomic, which is safe in a signal handler.
            unsafe {
                let mut current: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(number, std::ptr::null(), &mut current) != 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                if current.sa_sigaction == libc::SIG_IGN {
                    continue;
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = handler as *const () as libc::sighandler_t;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(number, &action, std::ptr::null_mut()) != 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod os {
    const CTRL_C_EVENT: u32 = 0;
    const CTRL_BREAK_EVENT: u32 = 1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }

    unsafe extern "system" fn handler(event: u32) -> i32 {
        if event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT {
            super::note(2);
            return 1;
        }
        0
    }

    pub fn catch() -> Result<(), String> {
        // SAFETY: registers a handler that only stores to an atomic.
        if unsafe { SetConsoleCtrlHandler(Some(handler), 1) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
}
