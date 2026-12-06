//! Running other programs: always an argument vector, never a shell string.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};

use anyhow::Result;

use super::paths;

/// Exit code for "the program is not there", as a shell reports it.
pub const NOT_FOUND: u8 = 127;

/// `mise -C <home> <args…>`. mise finds its config by walking up from the working directory,
/// so every call is pinned to the home directory: the checkout it manages is this host's own.
pub fn mise_argv<I, S>(args: I) -> Result<Vec<OsString>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut argv = vec![
        OsString::from("mise"),
        OsString::from("-C"),
        paths::home()?.into_os_string(),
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
        waiting::leave_interrupts_to_the_child();
        match command.spawn() {
            Ok(mut child) => {
                let tie = waiting::Tie::to(&child);
                let status = child.wait();
                // It ended by itself: whatever it left running on purpose stays.
                tie.release();
                match status {
                    // Windows exit codes are 32 bits wide; leave with the child's own, not
                    // one byte of it.
                    Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                    Err(error) => error,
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
///   running on with nobody waiting. When the child ends by itself that rule is taken off
///   first: a command that opened a terminal tab or started a service has left those on
///   purpose. All of it is best effort: where a job cannot be made, the wait still works.
#[cfg(windows)]
mod waiting {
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
    }

    /// "Handled" for the two interrupts, so the system does not end this process for them;
    /// anything else goes on to the default (the window closing still ends it).
    unsafe extern "system" fn interrupts(event: u32) -> i32 {
        i32::from(event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT)
    }

    pub fn leave_interrupts_to_the_child() {
        // SAFETY: registers a handler that touches nothing; it stays for the life of the
        // process, which ends when the child does.
        unsafe { SetConsoleCtrlHandler(Some(interrupts), 1) };
    }

    /// The job that ties a child's life to this process's.
    pub struct Tie(*mut c_void);

    impl Tie {
        pub fn to(child: &std::process::Child) -> Tie {
            // SAFETY: plain calls with a null name and attributes, a zeroed struct of the
            // size passed, and the child's own live handle. A failure of any is a job that
            // was not made, which is carried as a null handle.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Tie(job);
                }
                if !set_limit(job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
                    || AssignProcessToJobObject(job, child.as_raw_handle().cast()) == 0
                {
                    // Not tied after all: make sure closing the handle ends nothing.
                    set_limit(job, 0);
                    return Tie(std::ptr::null_mut());
                }
                Tie(job)
            }
        }

        /// The child ended by itself: take the rule off, so what it left running stays when
        /// this process exits and the handle closes.
        pub fn release(self) {
            if !self.0.is_null() {
                // SAFETY: the job handle made above, still open.
                unsafe { set_limit(self.0, 0) };
            }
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
        let safe = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
        if !arg.is_empty() && arg.chars().all(safe) {
            arg.to_string()
        } else {
            format!("'{}'", arg.replace('\'', "'\"'\"'"))
        }
    };
    argv.iter()
        .map(|arg| quote(arg.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Standard output of `argv`, trimmed, when it ran and succeeded.
pub fn output_line(argv: &[OsString]) -> Option<String> {
    let (program, args) = argv.split_first()?;
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!line.is_empty()).then_some(line)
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
