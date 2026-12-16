//! Whether a recorded run's supervisor can still be running (stage 2.6b: phase 2 plan, "2.6:
//! the plan", E, M2 and the owner's decisions Q.1 and Q.2).
//!
//! **The supervisor** is `ws runs start` itself, which waits for the command: its `pid` is in
//! the record, and from 0.1.19 so is its identity, in the one member `supervisor`, written
//! right after `pid`:
//!
//! - Linux: `{"system": "linux", "boot": <this boot's id>, "start": <ticks>}`: the boot id is
//!   `/proc/sys/kernel/random/boot_id` (new at every boot, the same in every pid namespace),
//!   the start field 22 of `/proc/self/stat` (clock ticks since boot), read after the line's
//!   last `)` because a process's name may hold spaces and parentheses.
//! - Windows: `{"system": "windows", "start": <creation time>}`: `GetProcessTimes` of the
//!   process itself, 100 ns since 1601, fixed for its life.
//! - `null` when it could not be collected (said when the run started). The member is never
//!   left out of a new record, which would make it read as one from before; there is no
//!   other form, and no schema version.
//!
//! Benchmark records carry none and are never asked about. No record is rewritten.
//!
//! **Reading** (`classify`, for `runs list`, `show`, `search` and `resume` alike):
//!
//! | The record | Answer |
//! |---|---|
//! | another host's | `Interrupted`, nothing asked (as since 0.1.17) |
//! | no host that is text, or this host's name cannot be read | `Unknown`, nothing asked |
//! | `supervisor` this system's and well formed | `Running` when the boot (Linux) and the start are the recorded ones and the process has not ended; otherwise `Interrupted` |
//! | `supervisor` `null`, malformed, or another system's | `Unknown`, nothing asked (Q.1C), never a fall back to the pid |
//! | no `supervisor` (the Python's, 0.1.17's and 0.1.18's records) | a `pid` that is no pid: `Unknown`, nothing asked (Q.1A); no process has it, or the one that has it has ended (a zombie with no thread left, Q.1F): `Interrupted`; a process that started no later than the record's `started` plus two seconds: `Unverified`, never running; one that started later: `Unknown` ("a process started after this record has its number": not called proof of reuse, Q.1E); `started` missing or not a time: `Unknown` (Q.1B) |
//! | anything that cannot be established (permission denied, an unexpected answer) | `Unknown` |
//!
//! **What is asked.** No signal is sent to any recorded pid, not even signal 0. Linux reads
//! `/proc` only: `/proc/<pid>/stat` once for the state and the start (both from one read), and
//! the boot id. A zombie (`Z`: its first thread has ended) has ended only when no thread of
//! it is left (`Threads:` in `/proc/<pid>/status` at most 1, stage 2.5's lesson), which is
//! read and then checked against the start read again; an observation that cannot be made, or
//! one that changed, is unknown (Q.1F). Windows opens the process once (limited query and
//! synchronize, not inheritable), reads its creation time and waits on it for no time through
//! that one handle, which is closed on every path; an ended process is ended whatever its exit
//! code (one that returned 259, `STILL_ACTIVE`, is not taken for a live one), and access
//! denied is unknown. A legacy start is compared in wall-clock time: Linux's is the boot time
//! (`btime` in `/proc/stat`) plus the ticks (`sysconf(_SC_CLK_TCK)`), Windows' is the creation
//! time; `started` is read with chrono (RFC 3339, with its offset).
//!
//! **Limits: evidence, not proof (M2).** Boot and start are not unique by construction: the
//! start is counted in clock ticks (100 a second on the hosts observed), so two processes can
//! share one; a record from another pid namespace (a container, a sandbox, another WSL
//! distribution sharing the state directory: they share one kernel and one boot id) names a
//! number in that namespace, and a process of the reader's with the same number that started
//! in the same tick of the same boot would read as running. Host names can be shared (two
//! hosts of one name, WSL and Windows on one machine); two machines of one name sharing a
//! state directory (unsupported: state is per host) read each other's records as of another
//! boot. The legacy comparison uses the wall clock, which can be set: a clock set forward
//! after a record was made can make its real supervisor look later (unknown, never running and
//! never interrupted). Where `/proc` hides other users' processes (`hidepid`), a number held
//! by one reads as no process (a supervisor is always the reader's own user's). A process that
//! ends between two reads is read as it was at the first; the next look sees it gone. A build
//! for a system other than Linux and Windows asks nothing and answers `Unknown`.

use std::sync::OnceLock;

use chrono::{DateTime, Utc};

use super::runs::State;
use crate::core::json::Json;

/// The pid a record names, when it names one the system can hold: a positive JSON integer,
/// nothing coerced (Unix: a `pid_t`; Windows: a 32-bit process id). Anything else is no
/// pid, and the system is not asked about it (the owner's decisions N.4 and Q.1A).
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

// --- the identity -------------------------------------------------------------------------

/// What a supervisor records of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Identity {
    /// This boot's id and the process's start, in clock ticks since boot.
    Linux { boot: String, start: u64 },
    /// The process's creation time, 100 ns since 1601.
    Windows { start: u64 },
}

impl Identity {
    pub fn start(&self) -> u64 {
        match self {
            Identity::Linux { start, .. } | Identity::Windows { start } => *start,
        }
    }

    /// The member as a record holds it, its members in this order.
    pub fn to_json(&self) -> Json {
        match self {
            Identity::Linux { boot, start } => Json::Object(vec![
                ("system".to_string(), Json::text("linux")),
                ("boot".to_string(), Json::text(boot.as_str())),
                ("start".to_string(), Json::Number(start.to_string())),
            ]),
            Identity::Windows { start } => Json::Object(vec![
                ("system".to_string(), Json::text("windows")),
                ("start".to_string(), Json::Number(start.to_string())),
            ]),
        }
    }
}

/// This system's name in a `supervisor` member, where this program can ask about a process.
pub const SYSTEM: Option<&str> = if cfg!(target_os = "linux") {
    Some("linux")
} else if cfg!(windows) {
    Some("windows")
} else {
    None
};

/// This process's own identity, for the record `ws runs start` makes; or why it cannot be
/// collected. Nothing is made up: what would not read back as itself is not used.
pub fn own() -> Result<Identity, String> {
    // Debug builds only (the tests'): an identity that cannot be collected, to see what is
    // said and recorded then. A released binary always collects it.
    #[cfg(debug_assertions)]
    if std::env::var_os("WS_DEBUG_NO_IDENTITY").is_some_and(|value| value == "1") {
        return Err("WS_DEBUG_NO_IDENTITY".to_string());
    }
    let identity = os::own()?;
    match identity_of(&identity.to_json(), SYSTEM) {
        Ok(read) if read == identity => Ok(identity),
        Ok(_) => Err("it would not read back as itself".to_string()),
        Err(why) => Err(why),
    }
}

/// A record's `supervisor` member, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Member {
    /// None: a record from before identities were recorded.
    Absent,
    /// `null`: its identity could not be collected when the run started.
    Unavailable,
    /// Malformed, or another system's: why.
    Unusable(String),
    Valid(Identity),
}

/// The `supervisor` member of `record`, validated strictly for `system` (Q.1C): an object
/// whose members are exactly that system's (`system`, `boot` and `start` on Linux; `system`
/// and `start` on Windows), none twice; `system` this system's name; `boot` a boot id as the
/// kernel writes one; `start` a whole number (no sign, fraction or exponent) that 64 bits
/// hold, and on Windows not zero. Anything else is unusable, never read in part.
pub fn member(record: &Json, system: Option<&str>) -> Member {
    match record.get("supervisor") {
        None => Member::Absent,
        Some(Json::Null) => Member::Unavailable,
        Some(value) => match identity_of(value, system) {
            Ok(identity) => Member::Valid(identity),
            Err(why) => Member::Unusable(why),
        },
    }
}

fn identity_of(value: &Json, system: Option<&str>) -> Result<Identity, String> {
    let Json::Object(members) = value else {
        return Err("its supervisor's identity is not an object".to_string());
    };
    let mut names: Vec<&str> = Vec::new();
    for (name, _) in members {
        if names.contains(&name.as_str()) {
            return Err(format!(
                "its supervisor's identity has the member {name:?} twice"
            ));
        }
        names.push(name);
    }
    let named = match value.get("system") {
        Some(Json::String(named)) => named.as_str(),
        Some(_) => return Err("its supervisor's system is not text".to_string()),
        None => return Err("its supervisor's identity names no system".to_string()),
    };
    let expected: &[&str] = match named {
        "linux" => &["system", "boot", "start"],
        "windows" => &["system", "start"],
        _ => {
            return Err(format!(
                "its supervisor's system {named:?} is not one this program knows"
            ));
        }
    };
    if system != Some(named) {
        return Err(format!(
            "its supervisor's identity is another system's ({named}), which this one cannot ask \
             about"
        ));
    }
    if let Some(extra) = names.iter().find(|name| !expected.contains(name)) {
        return Err(format!(
            "its supervisor's identity has a member its system's has not ({extra:?})"
        ));
    }
    if let Some(missing) = expected.iter().find(|name| !names.contains(name)) {
        return Err(format!("its supervisor's identity has no {missing:?}"));
    }
    let start = match value.get("start") {
        Some(Json::Number(raw)) if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) => {
            raw.parse::<u64>()
                .map_err(|_| "its supervisor's start is beyond what 64 bits hold".to_string())?
        }
        _ => return Err("its supervisor's start is not a whole number".to_string()),
    };
    if named == "windows" {
        if start == 0 {
            return Err("its supervisor's creation time is zero".to_string());
        }
        return Ok(Identity::Windows { start });
    }
    match value.get("boot") {
        Some(Json::String(boot)) if is_boot_id(boot) => Ok(Identity::Linux {
            boot: boot.clone(),
            start,
        }),
        _ => Err("its supervisor's boot is not a boot id".to_string()),
    }
}

/// A boot id as the kernel writes one: a UUID, in lower-case hexadecimal.
pub fn is_boot_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, b)| match at {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

// --- what is asked ------------------------------------------------------------------------

/// What the system shows of the process a number names, read consistently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// No process has the number.
    Nothing,
    /// A process has it: its start (Linux: clock ticks since boot; Windows: its creation
    /// time, 100 ns since 1601), and whether it has ended (Linux: a zombie with no thread
    /// left; Windows: its handle signalled, whatever its exit code).
    Process { start: u64, ended: bool },
    /// Nothing could be established: why.
    Unknown(String),
}

/// The questions a reader puts: a look at a number, this boot's id, and a start (as a look
/// gives it) as a time. The system's answers are `System`'s; a test gives its own.
pub trait Ask {
    fn look(&mut self, pid: u32) -> Look;
    /// Linux: this boot's id.
    fn boot(&mut self) -> Result<String, String>;
    /// A start as `look` gives it, as a time.
    fn when(&mut self, start: u64) -> Result<DateTime<Utc>, String>;
}

/// The system's own answers.
pub struct System;

impl Ask for System {
    fn look(&mut self, pid: u32) -> Look {
        os::look(pid)
    }

    fn boot(&mut self) -> Result<String, String> {
        // The same for as long as this process lives.
        static BOOT: OnceLock<Result<String, String>> = OnceLock::new();
        BOOT.get_or_init(os::boot).clone()
    }

    fn when(&mut self, start: u64) -> Result<DateTime<Utc>, String> {
        os::when(start)
    }
}

/// Where a reader is: this host's name (as a record holds it), and this system's.
pub struct Here {
    pub host: Result<String, String>,
    pub system: Option<&'static str>,
}

/// This reader's `Here`: the host's name is read once a process.
pub fn here() -> Here {
    static HOST: OnceLock<Result<String, String>> = OnceLock::new();
    Here {
        host: HOST.get_or_init(super::context::host).clone(),
        system: SYSTEM,
    }
}

/// How much later than its record a legacy supervisor may seem to have started: `started`
/// is cut to the second, and so is Linux's boot time.
pub const SLACK_SECONDS: i64 = 2;

/// The state of a run record that says it is running (the table in the module's
/// description). Only `ask` is asked anything, and only what the record calls for: nothing
/// for another host's record, or for a pid or a member that cannot be used.
pub fn classify(record: &Json, here: &Here, ask: &mut dyn Ask) -> State {
    let host = match &here.host {
        Ok(host) => host,
        Err(why) => return State::Unknown(why.clone()),
    };
    match record.get("host") {
        Some(Json::String(theirs)) if theirs == host => {}
        // Another host's: what runs there is not this one's to ask about.
        Some(Json::String(_)) => return State::Interrupted,
        _ => {
            return State::Unknown(
                "the record does not say, as text, which host it ran on".to_string(),
            );
        }
    }
    match member(record, here.system) {
        Member::Valid(identity) => verified(record, &identity, ask),
        Member::Absent => legacy(record, ask),
        Member::Unavailable => State::Unknown(
            "its supervisor's identity could not be collected when the run started".to_string(),
        ),
        Member::Unusable(why) => State::Unknown(why),
    }
}

fn no_pid() -> State {
    State::Unknown("its pid is not a process number this system can have".to_string())
}

/// A record with its supervisor's identity: running only when that process is the one.
fn verified(record: &Json, identity: &Identity, ask: &mut dyn Ask) -> State {
    let Some(pid) = pid_of(record.get("pid")) else {
        return no_pid();
    };
    if let Identity::Linux { boot, .. } = identity {
        match ask.boot() {
            Ok(now) if &now == boot => {}
            // Started in another boot: everything of that boot has ended.
            Ok(_) => return State::Interrupted,
            Err(why) => return State::Unknown(why),
        }
    }
    match ask.look(pid) {
        Look::Nothing => State::Interrupted,
        Look::Unknown(why) => State::Unknown(why),
        // Another process has the number.
        Look::Process { start, .. } if start != identity.start() => State::Interrupted,
        Look::Process { ended: true, .. } => State::Interrupted,
        Look::Process { ended: false, .. } => State::Running,
    }
}

/// A record from before identities (the Python's, 0.1.17's, 0.1.18's): at most unverified.
fn legacy(record: &Json, ask: &mut dyn Ask) -> State {
    let Some(pid) = pid_of(record.get("pid")) else {
        return no_pid();
    };
    let start = match ask.look(pid) {
        Look::Nothing => return State::Interrupted,
        Look::Unknown(why) => return State::Unknown(why),
        Look::Process { ended: true, .. } => return State::Interrupted,
        Look::Process {
            start,
            ended: false,
        } => start,
    };
    let Some(started) = record
        .get("started")
        .and_then(Json::as_str)
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
    else {
        return State::Unknown(
            "a process has its number, and its `started` is missing or not a time to compare \
             that process's start with"
                .to_string(),
        );
    };
    let began = match ask.when(start) {
        Ok(began) => began,
        Err(why) => return State::Unknown(why),
    };
    let latest = started
        .with_timezone(&Utc)
        .checked_add_signed(chrono::TimeDelta::seconds(SLACK_SECONDS));
    match latest {
        Some(latest) if began <= latest => State::Unverified,
        Some(_) => State::Unknown("a process started after this record has its number".to_string()),
        None => State::Unknown("its `started` is beyond what a time can hold".to_string()),
    }
}

// --- one look, for a caller's own processes -----------------------------------------------

/// What the system shows of the process `pid` names (`Look`). Nothing is signalled.
pub fn look(pid: u32) -> Look {
    os::look(pid)
}

/// What `look` says, in three words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    /// A process that has not ended has the number.
    There,
    /// None has it, or the one that has it has ended.
    NotThere,
    /// The system could not say.
    Unknown(String),
}

/// Whether a process that has not ended has the number `pid`: for a caller's own processes
/// (the tests'); a record's are read by `classify`. Nothing is signalled.
pub fn ask(pid: u32) -> Live {
    match os::look(pid) {
        Look::Process { ended: false, .. } => Live::There,
        Look::Nothing | Look::Process { ended: true, .. } => Live::NotThere,
        Look::Unknown(why) => Live::Unknown(why),
    }
}

/// The state (field 3) and the start (field 22) of a `/proc/<pid>/stat` line, read as bytes
/// after its last `)`: the process's name before it may hold spaces, parentheses and bytes
/// that are not UTF-8, and what follows it is numbers and a letter.
#[cfg(any(target_os = "linux", test))]
fn stat_fields(line: &[u8]) -> Option<(String, u64)> {
    let end = line.iter().rposition(|byte| *byte == b')')?;
    let after = std::str::from_utf8(&line[end + 1..]).ok()?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    let state = fields.first()?.to_string();
    let start = fields.get(19)?.parse::<u64>().ok()?;
    Some((state, start))
}

/// `Threads:` of a `/proc/<pid>/status`, read as bytes: its `Name:` line may hold bytes that
/// are not UTF-8.
#[cfg(any(target_os = "linux", test))]
fn threads_field(status: &[u8]) -> Option<u64> {
    status
        .split(|byte| *byte == b'\n')
        .find_map(|line| line.strip_prefix(b"Threads:"))
        .and_then(|count| std::str::from_utf8(count).ok())
        .and_then(|count| count.trim().parse().ok())
}

#[cfg(target_os = "linux")]
mod os {
    use super::{Identity, Look, is_boot_id};
    use chrono::{DateTime, Utc};
    use std::io;

    /// What `/proc/<pid>/stat` says: its state (field 3) and its start (field 22), both
    /// read after the line's last `)`.
    struct Stat {
        state: String,
        start: u64,
    }

    enum Unread {
        /// No process has the number.
        Absent,
        Unreadable(String),
    }

    fn stat(of: &str) -> Result<Stat, Unread> {
        let path = format!("/proc/{of}/stat");
        let line = std::fs::read(&path).map_err(|error| absent_or(&error, &path))?;
        let (state, start) = super::stat_fields(&line)
            .ok_or_else(|| Unread::Unreadable(format!("{path} is not as proc(5) has it")))?;
        Ok(Stat { state, start })
    }

    fn absent_or(error: &io::Error, path: &str) -> Unread {
        let gone =
            error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(libc::ESRCH);
        if gone && std::path::Path::new("/proc/self/stat").exists() {
            Unread::Absent
        } else if gone {
            Unread::Unreadable("/proc is not there to ask".to_string())
        } else {
            Unread::Unreadable(format!("{path}: {error}"))
        }
    }

    /// `Threads:` in `/proc/<pid>/status`.
    fn threads(pid: u32) -> Result<u64, String> {
        let path = format!("/proc/{pid}/status");
        let text = std::fs::read(&path).map_err(|error| format!("{path}: {error}"))?;
        super::threads_field(&text).ok_or_else(|| format!("{path} says no number of threads"))
    }

    pub fn look(pid: u32) -> Look {
        let first = match stat(&pid.to_string()) {
            Ok(first) => first,
            Err(Unread::Absent) => return Look::Nothing,
            Err(Unread::Unreadable(why)) => return Look::Unknown(why),
        };
        // `Z`: its first thread has ended (`X`, `x`: the process is being released).
        if !matches!(first.state.as_str(), "Z" | "X" | "x") {
            return Look::Process {
                start: first.start,
                ended: false,
            };
        }
        // Whether a thread of it is left; then that it is still the process first read.
        let count = match threads(pid) {
            Ok(count) => count,
            Err(why) => {
                return Look::Unknown(format!(
                    "its first thread has ended, and whether another is left cannot be read \
                     ({why})"
                ));
            }
        };
        match stat(&pid.to_string()) {
            Ok(again) if again.start == first.start => Look::Process {
                start: first.start,
                ended: count <= 1,
            },
            _ => Look::Unknown(
                "its first thread has ended, and the process changed while it was read".to_string(),
            ),
        }
    }

    pub fn boot() -> Result<String, String> {
        let path = "/proc/sys/kernel/random/boot_id";
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("this boot's id cannot be read ({path}: {error})"))?;
        let boot = text.trim();
        if is_boot_id(boot) {
            Ok(boot.to_string())
        } else {
            Err(format!("{path} does not hold a boot id"))
        }
    }

    pub fn own() -> Result<Identity, String> {
        let boot = boot()?;
        let start = match stat("self") {
            Ok(own) => own.start,
            Err(Unread::Absent) => return Err("/proc/self/stat is not there".to_string()),
            Err(Unread::Unreadable(why)) => return Err(why),
        };
        Ok(Identity::Linux { boot, start })
    }

    /// The boot time (`btime`, whole seconds) plus `start` ticks.
    pub fn when(start: u64) -> Result<DateTime<Utc>, String> {
        let text = std::fs::read_to_string("/proc/stat")
            .map_err(|error| format!("the boot time cannot be read (/proc/stat: {error})"))?;
        let btime: i64 = text
            .lines()
            .find_map(|line| line.strip_prefix("btime "))
            .and_then(|seconds| seconds.trim().parse().ok())
            .ok_or_else(|| "/proc/stat says no boot time".to_string())?;
        // SAFETY: a plain query of a constant.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if hz <= 0 {
            return Err("the clock's ticks a second cannot be read".to_string());
        }
        let hz = hz as u64;
        let seconds = i64::try_from(start / hz)
            .ok()
            .and_then(|seconds| btime.checked_add(seconds));
        let nanos = ((start % hz) * 1_000_000_000 / hz) as u32;
        seconds
            .and_then(|seconds| DateTime::from_timestamp(seconds, nanos))
            .ok_or_else(|| "a process's start is beyond what a time can hold".to_string())
    }
}

#[cfg(windows)]
mod os {
    use super::{Identity, Look};
    use chrono::{DateTime, Utc};
    use std::ffi::c_void;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 0x102;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_INVALID_PARAMETER: i32 = 87;
    /// 1970-01-01, in 100 ns since 1601.
    const UNIX_EPOCH: u64 = 116_444_736_000_000_000;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    /// A handle `look` opened: closed once, however `look` is left.
    struct Handle(*mut c_void);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle `OpenProcess` gave, closed only here.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The creation time of the process `handle` is of.
    fn creation(handle: *mut c_void) -> Result<u64, std::io::Error> {
        let (mut creation, mut exit) = (FileTime::default(), FileTime::default());
        let (mut kernel, mut user) = (FileTime::default(), FileTime::default());
        // SAFETY: a handle with query access, and four structures the call fills.
        let done =
            unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
        if done == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((u64::from(creation.high) << 32) | u64::from(creation.low))
    }

    pub fn look(pid: u32) -> Look {
        if pid == 0 {
            return Look::Nothing;
        }
        // SAFETY: a plain call, the handle not inheritable; a null one is a failure, read at
        // once.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) };
        if raw.is_null() {
            let error = std::io::Error::last_os_error();
            return match error.raw_os_error() {
                Some(ERROR_INVALID_PARAMETER) => Look::Nothing,
                Some(ERROR_ACCESS_DENIED) => {
                    Look::Unknown(format!("the process cannot be asked about ({error})"))
                }
                _ => Look::Unknown(error.to_string()),
            };
        }
        let handle = Handle(raw);
        let start = match creation(handle.0) {
            Ok(start) => start,
            Err(error) => {
                return Look::Unknown(format!("its creation time cannot be read ({error})"));
            }
        };
        // SAFETY: the handle just opened (with SYNCHRONIZE), waited on for no time.
        let waited = unsafe { WaitForSingleObject(handle.0, 0) };
        let error = std::io::Error::last_os_error();
        drop(handle);
        match waited {
            WAIT_OBJECT_0 => Look::Process { start, ended: true },
            WAIT_TIMEOUT => Look::Process {
                start,
                ended: false,
            },
            _ => Look::Unknown(format!("whether it has ended cannot be read ({error})")),
        }
    }

    pub fn boot() -> Result<String, String> {
        Err("a Windows identity has no boot id".to_string())
    }

    pub fn own() -> Result<Identity, String> {
        // SAFETY: the pseudo-handle of this process, which needs no closing.
        let start = creation(unsafe { GetCurrentProcess() })
            .map_err(|error| format!("its creation time cannot be read ({error})"))?;
        Ok(Identity::Windows { start })
    }

    /// A creation time (100 ns since 1601) as a time.
    pub fn when(start: u64) -> Result<DateTime<Utc>, String> {
        let beyond = || "a process's creation time is beyond what a time can hold".to_string();
        let since = start
            .checked_sub(UNIX_EPOCH)
            .ok_or_else(|| "a process's creation time is before 1970".to_string())?;
        let seconds = i64::try_from(since / 10_000_000).map_err(|_| beyond())?;
        let nanos = ((since % 10_000_000) * 100) as u32;
        DateTime::from_timestamp(seconds, nanos).ok_or_else(beyond)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod os {
    use super::{Identity, Look};
    use chrono::{DateTime, Utc};

    const NOT_HERE: &str = "this program cannot ask about another process on this system";

    pub fn look(_: u32) -> Look {
        Look::Unknown(NOT_HERE.to_string())
    }

    pub fn boot() -> Result<String, String> {
        Err(NOT_HERE.to_string())
    }

    pub fn own() -> Result<Identity, String> {
        Err("this program does not identify a process on this system".to_string())
    }

    pub fn when(_: u64) -> Result<DateTime<Utc>, String> {
        Err(NOT_HERE.to_string())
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

    /// A process whose name holds `) (`, spaces and bytes that are not UTF-8 is read, not
    /// taken for one that cannot be: the fields after the name's last `)`.
    #[test]
    fn a_name_that_is_not_utf8_is_read_past() {
        let mut line = b"4242 (a\xff) (b c\xfe) ".to_vec();
        // Fields 3 to 22: the state, then seventeen numbers, then the start.
        line.extend_from_slice(b"Z 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 123456 21 22\n");
        assert_eq!(stat_fields(&line), Some(("Z".to_string(), 123_456)));
        assert_eq!(stat_fields(b"4242 (no end S 1"), None);
        assert_eq!(stat_fields(b"4242 (short) S 1 2\n"), None);
        let status = b"Name:\ta\xff) (b\nState:\tZ (zombie)\nThreads:\t3\n";
        assert_eq!(threads_field(status), Some(3));
        assert_eq!(threads_field(b"Name:\t\xff\n"), None);
    }

    /// Only a positive whole number the system can hold is a pid.
    #[test]
    fn only_a_positive_representable_whole_number_is_a_pid() {
        assert_eq!(pid("4242"), Some(4242));
        assert_eq!(pid("1"), Some(1));
        for not_one in NOT_PIDS {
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

    const NOT_PIDS: [&str; 14] = [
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
    ];

    // --- the classification, through a seam: what was asked is written down ----------------

    const BOOT: &str = "0123abcd-0123-4567-89ab-0123456789ab";
    const OTHER_BOOT: &str = "0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f";
    /// 2026-01-01T03:04:05Z, as `when` gives it for a start of `T0`.
    const T0: u64 = 1_000_000;

    /// The system as a test has it: each number's look, this boot's id, and a start as a
    /// time (`T0` is 2026-01-01T03:04:05Z, one tick 10 ms). Every question is written down.
    struct Seam {
        looks: Vec<(u32, Look)>,
        boot: Result<String, String>,
        clock: Result<(), String>,
        asked: Vec<String>,
    }

    impl Seam {
        fn new(looks: &[(u32, Look)]) -> Seam {
            Seam {
                looks: looks.to_vec(),
                boot: Ok(BOOT.to_string()),
                clock: Ok(()),
                asked: Vec::new(),
            }
        }
    }

    impl Ask for Seam {
        fn look(&mut self, pid: u32) -> Look {
            self.asked.push(format!("look {pid}"));
            self.looks
                .iter()
                .find(|(n, _)| *n == pid)
                .map_or(Look::Nothing, |(_, look)| look.clone())
        }
        fn boot(&mut self) -> Result<String, String> {
            self.asked.push("boot".to_string());
            self.boot.clone()
        }
        fn when(&mut self, start: u64) -> Result<DateTime<Utc>, String> {
            self.asked.push(format!("when {start}"));
            self.clock.clone()?;
            let base = DateTime::parse_from_rfc3339("2026-01-01T03:04:05+00:00")
                .unwrap()
                .with_timezone(&Utc);
            let ticks = start as i64 - T0 as i64;
            Ok(base + chrono::Duration::milliseconds(ticks * 10))
        }
    }

    fn at(system: &'static str) -> Here {
        Here {
            host: Ok("this-host".to_string()),
            system: Some(system),
        }
    }

    /// A running record of this host's with these members (JSON text each) added or put.
    fn record(over: &[(&str, &str)]) -> Json {
        let mut value = json::read(
            "{\"host\": \"this-host\", \"started\": \"2026-01-01T03:04:05+00:00\", \
             \"pid\": 4242, \"status\": \"running\"}",
        )
        .unwrap();
        for (name, text) in over {
            if *text == "<absent>" {
                if let Json::Object(members) = &mut value {
                    members.retain(|(member, _)| member != name);
                }
            } else {
                value.set(name, json::read(text).unwrap());
            }
        }
        value
    }

    fn linux(boot: &str, start: u64) -> String {
        format!("{{\"system\": \"linux\", \"boot\": \"{boot}\", \"start\": {start}}}")
    }

    fn windows(start: u64) -> String {
        format!("{{\"system\": \"windows\", \"start\": {start}}}")
    }

    fn live(start: u64) -> Look {
        Look::Process {
            start,
            ended: false,
        }
    }

    fn ended(start: u64) -> Look {
        Look::Process { start, ended: true }
    }

    fn unknown(state: &State) -> bool {
        matches!(state, State::Unknown(_))
    }

    /// Another host's record is `Interrupted` and nothing is asked; a record that says no
    /// host as text, or a reader that cannot read its own host's name, is `Unknown`.
    #[test]
    fn another_hosts_record_is_not_asked_about() {
        let mut seam = Seam::new(&[(4242, live(T0))]);
        let theirs = record(&[("host", "\"another-host\"")]);
        assert_eq!(
            classify(&theirs, &at("linux"), &mut seam),
            State::Interrupted
        );
        for host in ["<absent>", "7", "null"] {
            let state = classify(&record(&[("host", host)]), &at("linux"), &mut seam);
            assert!(unknown(&state), "{host}: {state:?}");
        }
        let blind = Here {
            host: Err("this host's name cannot be read".to_string()),
            system: Some("linux"),
        };
        assert!(unknown(&classify(&record(&[]), &blind, &mut seam)));
        assert!(seam.asked.is_empty(), "{:?}", seam.asked);
    }

    /// Q.1A: a legacy pid that is no pid is `Unknown`, and nothing is asked.
    #[test]
    fn a_legacy_pid_that_is_no_pid_is_unknown_and_not_asked_about() {
        for form in NOT_PIDS.iter().copied().chain(["<absent>"]) {
            let mut seam = Seam::new(&[]);
            let state = classify(&record(&[("pid", form)]), &at("linux"), &mut seam);
            assert!(unknown(&state), "{form}: {state:?}");
            assert!(seam.asked.is_empty(), "{form}: {:?}", seam.asked);
        }
    }

    /// A legacy record: no process `Interrupted`; ended (a zombie with no thread left, or an
    /// ended Windows process) `Interrupted`; one that cannot be read `Unknown`; a live one
    /// `Unverified` when it started no later than `started` plus two seconds, else `Unknown`
    /// (Q.1E), and `Unknown` when `started` cannot be read (Q.1B). Never `Running`.
    #[test]
    fn a_legacy_record_is_at_most_unverified() {
        let ask = |look: Look, over: &[(&str, &str)]| {
            let mut seam = Seam::new(&[(4242, look)]);
            let state = classify(&record(over), &at("linux"), &mut seam);
            (state, seam.asked)
        };
        assert_eq!(ask(Look::Nothing, &[]).0, State::Interrupted);
        assert_eq!(ask(ended(T0), &[]).0, State::Interrupted);
        let (state, asked) = ask(Look::Unknown("permission denied".to_string()), &[]);
        assert_eq!(state, State::Unknown("permission denied".to_string()));
        assert_eq!(asked, ["look 4242"]);
        // Started before the record, at it, and up to two seconds after it.
        for start in [T0 - 100_000, T0, T0 + 200] {
            let (state, asked) = ask(live(start), &[]);
            assert_eq!(state, State::Unverified, "{start}");
            assert_eq!(asked, ["look 4242".to_string(), format!("when {start}")]);
        }
        // Later than that: a process started after this record has its number.
        for start in [T0 + 201, T0 + 100_000] {
            assert_eq!(
                ask(live(start), &[]).0,
                State::Unknown("a process started after this record has its number".to_string()),
                "{start}"
            );
        }
        // `started` in another offset and with a fraction: compared as instants.
        let offset = [("started", "\"2026-01-01T05:04:05+02:00\"")];
        assert_eq!(ask(live(T0 + 200), &offset).0, State::Unverified);
        assert!(unknown(&ask(live(T0 + 201), &offset).0));
        let fraction = [("started", "\"2026-01-01T03:04:04.5+00:00\"")];
        assert_eq!(ask(live(T0 + 150), &fraction).0, State::Unverified);
        assert!(unknown(&ask(live(T0 + 151), &fraction).0));
        // A time to come: the process started before it.
        let future = [("started", "\"2999-01-01T00:00:00+00:00\"")];
        assert_eq!(ask(live(T0), &future).0, State::Unverified);
        // Q.1B: no time to compare with.
        for started in [
            "<absent>",
            "1767236645",
            "\"not a time\"",
            "\"2026-01-01T03:04:05\"",
            "\"2026-13-01T03:04:05+00:00\"",
            "null",
        ] {
            let (state, asked) = ask(live(T0), &[("started", started)]);
            assert!(unknown(&state), "{started}: {state:?}");
            assert_eq!(asked, ["look 4242"], "{started}");
        }
        // A start that cannot be put as a time.
        let mut seam = Seam::new(&[(4242, live(T0))]);
        seam.clock = Err("the boot time cannot be read".to_string());
        assert_eq!(
            classify(&record(&[]), &at("linux"), &mut seam),
            State::Unknown("the boot time cannot be read".to_string())
        );
        // The boot is never asked of a legacy record.
        assert!(!seam.asked.contains(&"boot".to_string()));
    }

    /// A Linux identity: `Running` only with this boot, its start and the process not
    /// ended; another boot `Interrupted` without a look; another start, no process, an
    /// ended one `Interrupted`; what cannot be read `Unknown`. The time is never asked.
    #[test]
    fn a_linux_identity_is_running_only_when_it_is_the_one() {
        let ask = |boot: Result<String, String>, look: Look, member: &str| {
            let mut seam = Seam::new(&[(4242, look)]);
            seam.boot = boot;
            let state = classify(&record(&[("supervisor", member)]), &at("linux"), &mut seam);
            (state, seam.asked)
        };
        let ours = linux(BOOT, T0);
        let (state, asked) = ask(Ok(BOOT.to_string()), live(T0), &ours);
        assert_eq!(state, State::Running);
        assert_eq!(asked, ["boot", "look 4242"]);
        let (state, asked) = ask(Ok(OTHER_BOOT.to_string()), live(T0), &ours);
        assert_eq!(state, State::Interrupted);
        assert_eq!(asked, ["boot"]);
        for look in [live(T0 + 1), ended(T0), ended(T0 + 1), Look::Nothing] {
            assert_eq!(
                ask(Ok(BOOT.to_string()), look.clone(), &ours).0,
                State::Interrupted,
                "{look:?}"
            );
        }
        let denied = Look::Unknown("permission denied".to_string());
        assert_eq!(
            ask(Ok(BOOT.to_string()), denied, &ours).0,
            State::Unknown("permission denied".to_string())
        );
        let (state, asked) = ask(Err("no boot id".to_string()), live(T0), &ours);
        assert_eq!(state, State::Unknown("no boot id".to_string()));
        assert_eq!(asked, ["boot"]);
        // Started later than the record: the identity decides, not the record's time.
        let later = [
            ("supervisor", ours.as_str()),
            ("started", "\"2000-01-01T00:00:00+00:00\""),
        ];
        let mut seam = Seam::new(&[(4242, live(T0))]);
        assert_eq!(
            classify(&record(&later), &at("linux"), &mut seam),
            State::Running
        );
        // With an identity, a pid that is no pid is not asked about.
        let mut seam = Seam::new(&[]);
        let state = classify(
            &record(&[("supervisor", ours.as_str()), ("pid", "\"4242\"")]),
            &at("linux"),
            &mut seam,
        );
        assert!(unknown(&state));
        assert!(seam.asked.is_empty(), "{:?}", seam.asked);
    }

    /// A Windows identity: its creation time and whether it has ended, through one look;
    /// no boot is asked.
    #[test]
    fn a_windows_identity_is_running_only_when_it_is_the_one() {
        let start = 134_100_000_000_000_000;
        let ask = |look: Look| {
            let mut seam = Seam::new(&[(4242, look)]);
            let state = classify(
                &record(&[("supervisor", &windows(start))]),
                &at("windows"),
                &mut seam,
            );
            (state, seam.asked)
        };
        assert_eq!(
            ask(live(start)),
            (State::Running, vec!["look 4242".to_string()])
        );
        for look in [live(start + 1), ended(start), Look::Nothing] {
            assert_eq!(ask(look.clone()).0, State::Interrupted, "{look:?}");
        }
        assert!(unknown(&ask(Look::Unknown("access denied".to_string())).0));
    }

    /// Q.1C, Q.2: `null`, another system's member and every malformed one are `Unknown`,
    /// and nothing is asked: never a fall back to the pid.
    #[test]
    fn a_member_that_cannot_be_used_is_unknown_and_nothing_is_asked() {
        // Linux's member with its `start`, `boot` or `system` written as `value`.
        let start = |value: &str| {
            format!("{{\"system\": \"linux\", \"boot\": \"{BOOT}\", \"start\": {value}}}")
        };
        let boot =
            |value: &str| format!("{{\"system\": \"linux\", \"boot\": {value}, \"start\": {T0}}}");
        let system =
            |value: &str| format!("{{\"system\": {value}, \"boot\": \"{BOOT}\", \"start\": {T0}}}");
        let on_linux: Vec<(&str, String)> = vec![
            ("null", "null".to_string()),
            ("text", "\"linux\"".to_string()),
            ("a list", "[]".to_string()),
            ("an empty object", "{}".to_string()),
            ("a number", "7".to_string()),
            ("another system's (Windows)", windows(T0)),
            ("system plan9", system("\"plan9\"")),
            ("system in capitals", system("\"LINUX\"")),
            ("system a number", system("7")),
            ("system null", system("null")),
            (
                "system missing",
                format!("{{\"boot\": \"{BOOT}\", \"start\": {T0}}}"),
            ),
            (
                "boot missing",
                format!("{{\"system\": \"linux\", \"start\": {T0}}}"),
            ),
            ("boot a number", boot("12345")),
            (
                "boot in capitals",
                boot(&format!("\"{}\"", BOOT.to_uppercase())),
            ),
            ("boot empty", boot("\"\"")),
            ("boot not a uuid", boot("\"boot\"")),
            (
                "start missing",
                format!("{{\"system\": \"linux\", \"boot\": \"{BOOT}\"}}"),
            ),
            ("start as text", start(&format!("\"{T0}\""))),
            ("start negative", start("-1")),
            ("start minus zero", start("-0")),
            ("start beyond 64 bits", start("18446744073709551616")),
            ("start a fraction", start("5.5")),
            ("start a whole fraction", start("5.0")),
            ("start an exponent", start("5e3")),
            ("start true", start("true")),
            ("start null", start("null")),
            ("an extra member", start(&format!("{T0}, \"note\": \"x\""))),
        ];
        let on_windows: Vec<(&str, String)> = vec![
            ("another system's (Linux)", linux(BOOT, T0)),
            ("a boot on Windows", system("\"windows\"")),
            ("a creation time of zero", windows(0)),
            ("start negative", windows(0).replace(": 0}", ": -1}")),
        ];
        let forms = on_linux
            .iter()
            .map(|(label, member)| (label, member, "linux"))
            .chain(
                on_windows
                    .iter()
                    .map(|(label, member)| (label, member, "windows")),
            );
        let mut seen = 0;
        for (label, member, system) in forms {
            let mut seam = Seam::new(&[(4242, live(T0))]);
            let value = record(&[("supervisor", member.as_str())]);
            let state = classify(&value, &at(system), &mut seam);
            assert!(unknown(&state), "{label}: {state:?}");
            assert!(seam.asked.is_empty(), "{label}: {:?}", seam.asked);
            seen += 1;
        }
        assert_eq!(seen, 31);
        // A member twice (which the record reader refuses in a file: made here directly).
        let mut twice = record(&[]);
        twice.set(
            "supervisor",
            Json::Object(vec![
                ("system".to_string(), Json::text("linux")),
                ("boot".to_string(), Json::text(BOOT)),
                ("start".to_string(), Json::Number("5".to_string())),
                ("start".to_string(), Json::Number("5".to_string())),
            ]),
        );
        let mut seam = Seam::new(&[(4242, live(5))]);
        assert!(unknown(&classify(&twice, &at("linux"), &mut seam)));
        assert!(seam.asked.is_empty());
        // A system this program does not ask on.
        let nowhere = Here {
            host: Ok("this-host".to_string()),
            system: None,
        };
        let mut seam = Seam::new(&[(4242, live(T0))]);
        let value = record(&[("supervisor", &linux(BOOT, T0))]);
        assert!(unknown(&classify(&value, &nowhere, &mut seam)));
        assert!(seam.asked.is_empty());
    }

    /// The well-formed members read as what they say, whatever their order.
    #[test]
    fn a_well_formed_member_reads_as_itself() {
        let value = record(&[(
            "supervisor",
            &format!("{{\"start\": 0, \"boot\": \"{BOOT}\", \"system\": \"linux\"}}"),
        )]);
        assert_eq!(
            member(&value, Some("linux")),
            Member::Valid(Identity::Linux {
                boot: BOOT.to_string(),
                start: 0
            })
        );
        let value = record(&[(
            "supervisor",
            "{\"system\": \"windows\", \"start\": 18446744073709551615}",
        )]);
        assert_eq!(
            member(&value, Some("windows")),
            Member::Valid(Identity::Windows { start: u64::MAX })
        );
        assert_eq!(member(&record(&[]), Some("linux")), Member::Absent);
        assert_eq!(
            member(&record(&[("supervisor", "null")]), Some("linux")),
            Member::Unavailable
        );
        // As written, and read back.
        for identity in [
            Identity::Linux {
                boot: BOOT.to_string(),
                start: 12345,
            },
            Identity::Windows { start: 1 },
        ] {
            let system = match identity {
                Identity::Linux { .. } => "linux",
                Identity::Windows { .. } => "windows",
            };
            let mut value = record(&[]);
            value.set("supervisor", identity.to_json());
            assert_eq!(
                member(&value, Some(system)),
                Member::Valid(identity.clone())
            );
        }
        assert_eq!(
            json::write_indented(
                &Identity::Linux {
                    boot: BOOT.to_string(),
                    start: 7
                }
                .to_json(),
                2
            )
            .unwrap(),
            format!("{{\n  \"system\": \"linux\",\n  \"boot\": \"{BOOT}\",\n  \"start\": 7\n}}\n")
        );
    }

    // --- the system's answers, about this test's own processes ----------------------------

    /// This process's identity is what the system shows of it; it is running, and reads as
    /// running when a record names it with its identity.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn this_process_is_itself() {
        let own = own().expect("this process's identity");
        let pid = std::process::id();
        assert_eq!(look(pid), live(own.start()));
        assert_eq!(ask(pid), Live::There);
        #[cfg(target_os = "linux")]
        {
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
            let after: Vec<&str> = stat
                .rsplit_once(')')
                .unwrap()
                .1
                .split_whitespace()
                .collect();
            let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
            assert_eq!(
                own,
                Identity::Linux {
                    boot: boot.trim().to_string(),
                    start: after[19].parse().unwrap()
                }
            );
        }
        let here = super::here();
        let mut value = json::read(&format!(
            "{{\"host\": {}, \"started\": \"{}\", \"pid\": {pid}, \"status\": \"running\"}}",
            json::write_compact(&Json::text(here.host.clone().unwrap())).unwrap(),
            crate::core::time::now_iso()
        ))
        .unwrap();
        // Without the member: this process started before the record: unverified.
        assert_eq!(classify(&value, &here, &mut System), State::Unverified);
        value.set("supervisor", own.to_json());
        assert_eq!(classify(&value, &here, &mut System), State::Running);
        // Its start plus one: another process.
        let other = match own {
            Identity::Linux { boot, start } => Identity::Linux {
                boot,
                start: start + 1,
            },
            Identity::Windows { start } => Identity::Windows { start: start + 1 },
        };
        value.set("supervisor", other.to_json());
        assert_eq!(classify(&value, &here, &mut System), State::Interrupted);
    }

    /// Linux: a child of the test's own that has ended and is not yet waited for (a zombie,
    /// `Threads: 1`) has ended, its number still its own; a number above PID_MAX_LIMIT is no
    /// process. After the wait the number is free and is not looked at.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_zombie_child_has_ended_and_a_number_no_process_can_have_is_nothing() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
            if stat.rsplit_once(')').unwrap().1.split_whitespace().next() == Some("Z") {
                break;
            }
            assert!(std::time::Instant::now() < until, "never a zombie");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            matches!(look(pid), Look::Process { ended: true, .. }),
            "{:?}",
            look(pid)
        );
        assert_eq!(ask(pid), Live::NotThere);
        let _ = child.wait();
        assert_eq!(look(4_194_305), Look::Nothing);
    }

    /// Windows: the test's own children, through the handles it holds: one live, one that
    /// ended with 0 and one with 259 (`STILL_ACTIVE`): only the live one is not ended.
    #[cfg(windows)]
    #[test]
    fn an_ended_child_has_ended_whatever_its_exit_code() {
        let spawn = |code: &str| {
            std::process::Command::new("cmd")
                .args(["/c", &format!("exit {code}")])
                .spawn()
                .unwrap()
        };
        for code in ["0", "259"] {
            let mut child = spawn(code);
            let status = child.wait().unwrap();
            assert_eq!(status.code(), Some(code.parse().unwrap()));
            // The handle is held: the number is not given on.
            assert!(
                matches!(look(child.id()), Look::Process { ended: true, .. }),
                "{code}"
            );
            assert_eq!(ask(child.id()), Live::NotThere);
        }
        // A child that stays for half a minute unless ended, through its handle.
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let seen = look(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            matches!(seen, Look::Process { ended: false, .. }),
            "{seen:?}"
        );
    }
}
