//! Running other programs: always an argument vector, never a shell string.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};

use anyhow::Result;

use super::paths;

/// Exit code for "the program is not there", as a shell reports it.
pub const NOT_FOUND: u8 = 127;

/// `WS_SELF`, `WS_NATIVE` and `WS_DISPATCH_DEPTH`: the names of the hand-off between this
/// binary and its Python, which ended with 0.2.0 (stage 2.7: nothing is forwarded, and
/// nothing here reads them). Not a protocol any more: legacy sanitisation. The bridge
/// (`ws.py`, until stage 2.8) sets `WS_DISPATCH_DEPTH`, its own count of hand-offs, when it
/// starts this binary; `WS_SELF` and `WS_NATIVE` it removes from its own environment, so
/// they reach this binary only stale (one exported in a shell, or left in a session an older
/// binary started), and are removed as a defence. A `ws.py` started under any of them would
/// believe it (a binary to hand back to, what that binary runs, a hand-off count). So no
/// program this one starts inherits them: `main.rs` takes them out of this process's own
/// environment before anything else runs, and each place that starts a program also removes
/// them from its command, as it did while the hand-off existed.
pub const LEGACY_HAND_OFF_ENV: &[&str] = &["WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH"];

/// `mise -C <home> <args…>`. mise finds its config by walking up from the working directory,
/// so every call is pinned to the home directory: the checkout it manages is this host's own.
pub fn mise_argv<I, S>(args: I) -> Result<Vec<OsString>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    // (mise would take a home whose path is not UTF-8 for another directory, and work with what is there.)
    let mut argv = vec![
        OsString::from("mise"),
        OsString::from("-C"),
        paths::home_string().and_then(|_| paths::home())?.into(),
    ];
    argv.extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
    Ok(argv)
}

/// Where `program` is on `PATH`, if anywhere. On Windows a bare name also matches `name.exe`.
pub fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let plain = dir.join(program);
        if is_file(&plain) {
            return Some(plain);
        }
        if cfg!(windows) {
            let exe = dir.join(format!("{program}.exe"));
            if is_file(&exe) {
                return Some(exe);
            }
        }
    }
    None
}

fn is_file(path: &Path) -> bool {
    path.is_file()
}

/// A child's exit status as this process's own: its code, or 128+N when signal N ended it.
pub fn exit_code(status: ExitStatus) -> ExitCode {
    if let Some(code) = status.code() {
        return ExitCode::from(byte_code(code));
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return ExitCode::from((128 + signal) as u8);
        }
    }
    ExitCode::FAILURE
}

/// Run `command` as the rest of this process. On Unix this process becomes it, so its exit
/// status, its signals and Ctrl-C at one of its prompts behave exactly as if the shell had
/// started it. Windows has no exec: start it and wait. `program` is for the message when it
/// cannot start, which is exit 127 as a shell reports it.
pub fn hand_over(mut command: Command, program: &Path) -> ExitCode {
    #[cfg(unix)]
    let error = {
        use std::os::unix::process::CommandExt;
        command.exec() // returns only if it could not start
    };
    #[cfg(windows)]
    let error = {
        // From here until this process ends, Ctrl-C and Ctrl-Break are the child's to answer.
        if !waiting::leave_interrupts_to_the_child() {
            eprintln!(
                "ws: could not take over this console's Ctrl-C handling: an interrupt may return \
                 the shell before {} has finished",
                program.display()
            );
        }
        match command.spawn() {
            Ok(mut child) => {
                let tie = waiting::Tie::to(&child);
                match waiting::finish(child.wait(), tie) {
                    // Windows exit codes are 32 bits wide; leave with the child's own, not
                    // one byte of it.
                    Ok(code) => std::process::exit(code),
                    Err(problem) => {
                        eprintln!("ws: {}: {problem}", program.display());
                        return ExitCode::FAILURE;
                    }
                }
            }
            Err(error) => error,
        }
    };
    #[cfg(not(any(unix, windows)))]
    let error = match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => error,
    };
    eprintln!("ws: could not start {}: {error}", program.display());
    ExitCode::from(NOT_FOUND)
}

/// Waiting for a child on Windows, where this process cannot become it.
///
/// - The console sends Ctrl-C and Ctrl-Break to every process attached to it. Left alone,
///   this process would die of one at once, and the shell would be back at its prompt while
///   the child was still answering it (still printing, still reading the keyboard). So this
///   process lets both pass: the child decides, and this process leaves with its status.
///   The handler is this process's own and is not inherited (asking the console to *ignore*
///   Ctrl-C would be, and the child would never see one). Closing the window, logging off
///   and shutting down are not touched: they end this process as they always did.
/// - The child is put in a job that the system ends when this process's handle to it
///   closes, so if this process is killed the child and what it started go too, instead of
///   running on with nobody waiting. That rule is taken off only once the wait has said the
///   child has exited: a command that opened a terminal tab or started a service has left
///   those on purpose. If the wait itself fails, the rule stays, and the child ends with
///   this process rather than being left running unwatched.
///
/// The tie is protection on a best effort, and two limits are known and left as they are:
///
/// - **Between the start and the assignment.** The child is started and then put in the
///   job; a process cannot be born into one without starting it suspended, which is a
///   launcher of its own and not worth what it would guard. In the moment between, a kill
///   of this process leaves the child running, and anything the child has already started
///   is outside the job.
/// - **Where a job cannot be made.** A terminal may run this process inside a job of its
///   own that does not allow another inside it (Windows before 8, and a few launchers).
///   Then there is no tie: the wait and the interrupts work as described, and a killed
///   `ws.exe` leaves its child, as every release before 0.1.9 did.
///
/// What is checked: that the handler was registered, and that the rule really was taken
/// off. Either failing is said on stderr; neither is passed over as if the guarantee held.
#[cfg(windows)]
pub(crate) mod waiting {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    const CTRL_C_EVENT: u32 = 0;
    const CTRL_BREAK_EVENT: u32 = 1;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    /// `JobObjectExtendedLimitInformation`.
    const EXTENDED_LIMIT_INFORMATION: i32 = 9;

    /// `JOBOBJECT_BASIC_LIMIT_INFORMATION`, as the system lays it out.
    #[repr(C)]
    #[derive(Default)]
    struct BasicLimits {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`.
    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io_counters: [u64; 6],
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            job: *mut c_void,
            class: i32,
            information: *const c_void,
            length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn TerminateJobObject(job: *mut c_void, exit_code: u32) -> i32;
        fn QueryInformationJobObject(
            job: *mut c_void,
            class: i32,
            information: *mut c_void,
            length: u32,
            returned: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// "Handled" for the two interrupts, so the system does not end this process for them;
    /// anything else goes on to the default (the window closing still ends it).
    unsafe extern "system" fn interrupts(event: u32) -> i32 {
        i32::from(event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT)
    }

    /// Whether the handler was registered. When it was not, an interrupt ends this process
    /// as it always did, and the caller says so.
    #[must_use]
    pub fn leave_interrupts_to_the_child() -> bool {
        // SAFETY: registers a handler that touches nothing; it stays for the life of the
        // process, which ends when the child does.
        unsafe { SetConsoleCtrlHandler(Some(interrupts), 1) != 0 }
    }

    /// The job that ties a child's life to this process's, or nothing where one could not
    /// be made. Dropping it closes the handle: with the rule still on, that ends the child.
    pub struct Tie(*mut c_void);

    impl Tie {
        pub fn to(child: &std::process::Child) -> Tie {
            // SAFETY: plain calls with a null name and attributes, a zeroed struct of the
            // size passed, and the child's own live handle. A failure of any is a job that
            // was not made: the handle is closed with the rule off, and none is kept.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Tie(job);
                }
                if !set_limit(job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
                    || AssignProcessToJobObject(job, child.as_raw_handle().cast()) == 0
                {
                    // Not tied after all. The child is not in the job, so closing it ends
                    // nothing, whatever the rule says.
                    CloseHandle(job);
                    return Tie(std::ptr::null_mut());
                }
                Tie(job)
            }
        }

        pub fn made(&self) -> bool {
            !self.0.is_null()
        }

        /// No job: what is used where one could not be made.
        pub fn none() -> Tie {
            Tie(std::ptr::null_mut())
        }

        /// How many processes are in the job now, as the job counts them; `None` with no
        /// job or when the system does not say.
        pub fn active(&self) -> Option<u32> {
            if self.0.is_null() {
                return None;
            }
            /// `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION`.
            #[repr(C)]
            #[derive(Default)]
            struct Accounting {
                total_user_time: i64,
                total_kernel_time: i64,
                this_period_user_time: i64,
                this_period_kernel_time: i64,
                total_page_faults: u32,
                total_processes: u32,
                active_processes: u32,
                total_terminated: u32,
            }
            /// `JobObjectBasicAccountingInformation`.
            const BASIC_ACCOUNTING: i32 = 1;
            let mut info = Accounting::default();
            // SAFETY: the job handle made above, and a struct of the size passed.
            let done = unsafe {
                QueryInformationJobObject(
                    self.0,
                    BASIC_ACCOUNTING,
                    (&raw mut info).cast(),
                    std::mem::size_of::<Accounting>() as u32,
                    std::ptr::null_mut(),
                )
            };
            (done != 0).then_some(info.active_processes)
        }

        /// End every process in the job (the child, and what it started after it was
        /// put in the job), with `code`. Whether the system did it; `false` with no job.
        pub fn terminate(&self, code: u32) -> bool {
            // SAFETY: the job handle made above, still open.
            !self.0.is_null() && unsafe { TerminateJobObject(self.0, code) != 0 }
        }

        /// Take the rule off, so what the child left running stays when the handle closes.
        /// Whether it was taken off: `false` means closing the handle will still end
        /// whatever is in the job.
        #[must_use]
        pub fn release(&self) -> bool {
            // SAFETY: the job handle made above, still open.
            self.0.is_null() || unsafe { set_limit(self.0, 0) }
        }
    }

    impl Drop for Tie {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the handle is this value's own and is closed once.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    /// What to do once the wait is over. The child has exited, and that was confirmed:
    /// take the rule off and give its status (saying so if the rule could not be taken
    /// off, because what the command started will then end with this process). The wait
    /// failed: nothing says the child has exited, so the rule stays and the tie is dropped
    /// with it on, which ends the child rather than leaving it running unwatched; where
    /// there is no tie, the message says the child may still be running.
    pub fn finish(
        waited: std::io::Result<std::process::ExitStatus>,
        tie: Tie,
    ) -> Result<i32, String> {
        match waited {
            Ok(status) => {
                if !tie.release() {
                    eprintln!(
                        "ws: could not release what this command started from ws's own lifetime: \
                         anything it left running ends as ws exits"
                    );
                }
                Ok(status.code().unwrap_or(1))
            }
            Err(error) if tie.made() => Err(format!(
                "could not wait for it ({error}); it is ended with ws, not left running"
            )),
            Err(error) => Err(format!(
                "could not wait for it ({error}), and it could not be tied to ws: it may still be running"
            )),
        }
    }

    unsafe fn set_limit(job: *mut c_void, flags: u32) -> bool {
        let limits = ExtendedLimits {
            basic: BasicLimits {
                limit_flags: flags,
                ..BasicLimits::default()
            },
            ..ExtendedLimits::default()
        };
        // SAFETY: `limits` is the struct this information class takes, and its size is passed.
        unsafe {
            SetInformationJobObject(
                job,
                EXTENDED_LIMIT_INFORMATION,
                (&raw const limits).cast(),
                std::mem::size_of::<ExtendedLimits>() as u32,
            ) != 0
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::process::{Child, Command, Stdio};
        use std::time::{Duration, Instant};

        /// The system rejects the call when the size is not the struct's: 144 bytes on a
        /// 64-bit Windows, which is what the layout above must come to.
        #[test]
        fn the_limits_struct_is_the_size_the_system_expects() {
            #[cfg(target_pointer_width = "64")]
            {
                assert_eq!(std::mem::size_of::<BasicLimits>(), 64);
                assert_eq!(std::mem::size_of::<ExtendedLimits>(), 144);
            }
        }

        /// A child that stays for a minute unless something ends it.
        fn sleeper() -> Child {
            Command::new("ping")
                .args(["-n", "60", "127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        }

        fn ended_within(child: &mut Child, limit: Duration) -> bool {
            let started = Instant::now();
            while started.elapsed() < limit {
                if child.try_wait().unwrap().is_some() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            false
        }

        #[test]
        fn the_handler_registers() {
            assert!(leave_interrupts_to_the_child());
        }

        /// The wait failed, so nothing says the child has exited: the rule is not taken
        /// off, the tie is dropped with it on, and the child is ended, not left running.
        #[test]
        fn a_wait_that_fails_does_not_release_the_child() {
            let mut child = sleeper();
            let tie = Tie::to(&child);
            assert!(tie.made(), "no job could be made for the test's child");
            let failed = Err(std::io::Error::other("the wait failed"));
            let said = finish(failed, tie).unwrap_err();
            assert!(said.contains("the wait failed"), "{said}");
            assert!(said.contains("ended with ws, not left running"), "{said}");
            let ended = ended_within(&mut child, Duration::from_secs(10));
            if !ended {
                child.kill().unwrap();
            }
            assert!(ended, "the child was left running after a failed wait");
        }

        /// The wait succeeded: the rule is taken off, and what is still in the job stays
        /// when the tie is dropped. (A second, long-lived child stands for what a finished
        /// command left running.)
        #[test]
        fn a_confirmed_exit_releases_what_was_left_running() {
            let mut kept = sleeper();
            let tie = Tie::to(&kept);
            assert!(tie.made());
            let mut done = Command::new("cmd").args(["/c", "exit 7"]).spawn().unwrap();
            assert_eq!(finish(done.wait(), tie), Ok(7));
            let ended = ended_within(&mut kept, Duration::from_secs(2));
            kept.kill().ok();
            assert!(!ended, "what was left running was ended with the tie");
        }

        /// Taking the rule off is checked, not assumed: on a handle that is not a job it
        /// says it failed. With no tie at all there is nothing to take off.
        #[test]
        fn releasing_reports_whether_the_rule_came_off() {
            let child = sleeper();
            // A process handle is a real handle and not a job: the call is refused.
            let not_a_job = Tie(child.as_raw_handle().cast());
            assert!(!not_a_job.release());
            std::mem::forget(not_a_job); // the handle is the child's, not this value's to close
            assert!(Tie(std::ptr::null_mut()).release());
            assert!(!Tie(std::ptr::null_mut()).made());
            let mut child = child;
            child.kill().ok();
            // And with no tie, a failed wait says the child may still be running.
            let said =
                finish(Err(std::io::Error::other("x")), Tie(std::ptr::null_mut())).unwrap_err();
            assert!(said.contains("may still be running"), "{said}");
        }
    }
}

/// A child's exit code as one byte. Windows codes are wider: a failure whose low byte happens
/// to be zero (256, or an NTSTATUS such as 0xC0000100) must not come out as success.
fn byte_code(code: i32) -> u8 {
    match (code & 0xff) as u8 {
        0 if code != 0 => 1,
        low => low,
    }
}

/// An argument vector as a person would type it, for display and for fzf's preview command:
/// POSIX shell quoting, or on Windows the quoting its C runtime reads back.
pub fn shell_join<S: AsRef<str>>(argv: &[S]) -> String {
    let quote = |arg: &str| -> String {
        if cfg!(windows) {
            if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
                return arg.to_string();
            }
            let mut out = String::from("\"");
            let mut backslashes = 0;
            for c in arg.chars() {
                match c {
                    '\\' => backslashes += 1,
                    '"' => {
                        out.push_str(&"\\".repeat(backslashes * 2 + 1));
                        out.push('"');
                        backslashes = 0;
                    }
                    other => {
                        out.push_str(&"\\".repeat(backslashes));
                        out.push(other);
                        backslashes = 0;
                    }
                }
            }
            out.push_str(&"\\".repeat(backslashes * 2));
            out.push('"');
            return out;
        }
        posix_quote(arg)
    };
    argv.iter()
        .map(|arg| quote(arg.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One word as a POSIX shell reads it back unchanged (Python's `shlex.quote`).
fn posix_quote(arg: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
    if !arg.is_empty() && arg.chars().all(safe) {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\"'\"'"))
    }
}

/// Words as a line for a POSIX shell, on every system: for text that a POSIX shell will
/// read whatever this program runs on (a line typed into one).
pub fn posix_join<S: AsRef<str>>(argv: &[S]) -> String {
    argv.iter()
        .map(|arg| posix_quote(arg.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::byte_code;

    #[cfg(unix)]
    #[test]
    fn an_argv_is_quoted_as_python_shlex_quotes_it() {
        use super::shell_join;
        assert_eq!(
            shell_join(&["cp", "--", "/a b/c", "it's", "", "x=1,y:z@%+-_./"]),
            "cp -- '/a b/c' 'it'\"'\"'s' '' x=1,y:z@%+-_./"
        );
    }

    #[test]
    fn a_wide_failure_code_never_becomes_success() {
        assert_eq!(byte_code(0), 0);
        assert_eq!(byte_code(3), 3);
        assert_eq!(byte_code(255), 255);
        assert_eq!(byte_code(256), 1);
        assert_eq!(byte_code(0x0100_0000), 1);
        assert_eq!(byte_code(-1), 255);
        assert_eq!(byte_code(0xC000_0100_u32 as i32), 1);
    }
}
