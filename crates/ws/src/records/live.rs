//! Whether a recorded run can still be running: its `status` says `running`, its `host`
//! is this host's, and the process its `pid` names is there.
//!
//! **The pid** is the supervisor's (`ws runs start` itself, which waits for the command),
//! not the command's. It is only ever a positive whole number that the system can hold
//! (Unix: a `pid_t`; Windows: a process id, a 32-bit number); anything else in a record
//! (`true`, text, a fraction, zero, a negative number, nothing, a number beyond that) is
//! no pid, the record is not running, and the system is not asked (the owner's decision
//! N.4). The Python asked the system about such values; the references record what it
//! did.
//!
//! **The answer.** Unix: `kill(pid, 0)`, which delivers nothing: no such process is "not
//! there"; permission denied means a process of another user has the number, and it is
//! taken as "there", as the Python takes it. Windows: the process is opened for a limited
//! query and asked whether it has ended, by waiting on it for no time: an ended process
//! is "not there" whatever its exit code (one that exited with the code `STILL_ACTIVE` is
//! not taken for a running one), a pid that names nothing is "not there", and access
//! denied is "there". Every handle is closed. Any other failure is said to be
//! indeterminate, and the record is shown as `unknown`, not as running.
//!
//! **Limits**, as the schema has them (H6): a pid is a number the system reuses. A
//! supervisor that died without finishing its record (killed, power lost) leaves a pid
//! that another process may be given, and the record then shows `running` for as long as
//! that process lives. The host is a name: two hosts of one name sharing a state
//! directory would read each other's records as their own. A stronger identity for the
//! supervisor is required of stage 2.6.

use crate::core::json::Json;

/// What the system said about a pid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    /// A process has the number (or one of another user's does).
    There,
    NotThere,
    /// The system could not say.
    Unknown(String),
}

/// The pid a record names, when it names one the system can hold.
pub fn pid_of(value: Option<&Json>) -> Option<u32> {
    let Some(Json::Number(raw)) = value else {
        return None;
    };
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let pid: u32 = raw.parse().ok()?;
    let largest = if cfg!(unix) {
        i32::MAX as u32
    } else {
        u32::MAX
    };
    (pid > 0 && pid <= largest).then_some(pid)
}

/// Whether a process has the number `pid` (one that `pid_of` gave).
pub fn ask(pid: u32) -> Live {
    os::ask(pid)
}

#[cfg(unix)]
mod os {
    use super::Live;

    pub fn ask(pid: u32) -> Live {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return Live::NotThere;
        };
        if pid <= 0 {
            return Live::NotThere;
        }
        // SAFETY: signal 0 delivers nothing; the call only says whether the process is.
        if unsafe { libc::kill(pid, 0) } == 0 {
            return Live::There;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Live::NotThere,
            Some(libc::EPERM) => Live::There,
            _ => Live::Unknown(error.to_string()),
        }
    }
}

#[cfg(windows)]
mod os {
    use super::Live;
    use std::ffi::c_void;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 0x102;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_INVALID_PARAMETER: i32 = 87;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub fn ask(pid: u32) -> Live {
        if pid == 0 {
            return Live::NotThere;
        }
        // SAFETY: a plain call; a null handle is a failure, read at once.
        let handle =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            let error = std::io::Error::last_os_error();
            return match error.raw_os_error() {
                Some(ERROR_INVALID_PARAMETER) => Live::NotThere,
                Some(ERROR_ACCESS_DENIED) => Live::There,
                _ => Live::Unknown(error.to_string()),
            };
        }
        // SAFETY: the handle just opened, waited on for no time, then closed once.
        let waited = unsafe { WaitForSingleObject(handle, 0) };
        let error = std::io::Error::last_os_error();
        unsafe { CloseHandle(handle) };
        match waited {
            WAIT_OBJECT_0 => Live::NotThere,
            WAIT_TIMEOUT => Live::There,
            _ => Live::Unknown(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::json;

    fn pid(text: &str) -> Option<u32> {
        let value = json::read(&format!("{{\"pid\": {text}}}")).unwrap();
        pid_of(value.get("pid"))
    }

    /// Only a positive whole number the system can hold is a pid.
    #[test]
    fn only_a_positive_representable_whole_number_is_a_pid() {
        assert_eq!(pid("4242"), Some(4242));
        assert_eq!(pid("1"), Some(1));
        for not_one in [
            "0",
            "-1",
            "-4194304",
            "true",
            "false",
            "null",
            "\"4242\"",
            "4242.9",
            "4242.0",
            "4.2e3",
            "[]",
            "{}",
            "99999999999999999999",
            "-0",
        ] {
            assert_eq!(pid(not_one), None, "{not_one}");
        }
        assert_eq!(pid_of(None), None);
        if cfg!(unix) {
            assert_eq!(pid("2147483647"), Some(2147483647));
            assert_eq!(pid("2147483648"), None);
            assert_eq!(pid("4294967297"), None);
        } else {
            assert_eq!(pid("4294967295"), Some(4294967295));
            assert_eq!(pid("4294967296"), None);
        }
    }

    /// Asked only of the test's own processes: itself, and a child it has ended and still
    /// holds (so its number is given to nothing else while it is asked about).
    #[test]
    fn this_process_is_there_and_an_ended_child_it_holds_is_not() {
        assert_eq!(ask(std::process::id()), Live::There);
        let program = if cfg!(windows) { "cmd" } else { "true" };
        let mut child = std::process::Command::new(program);
        if cfg!(windows) {
            child.args(["/c", "exit 0"]);
        }
        let mut child = child.spawn().unwrap();
        #[cfg(windows)]
        {
            // The handle is held: the number is not given on, and the process has ended.
            let _ = child.wait();
            assert_eq!(ask(child.id()), Live::NotThere);
        }
        #[cfg(unix)]
        {
            // Ended and not yet waited for: its number is still its own (a zombie), and
            // `kill(pid, 0)` finds it. After the wait the number is free and is not asked
            // about: another process could have been given it.
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert_eq!(ask(child.id()), Live::There);
            let _ = child.wait();
        }
    }
}
