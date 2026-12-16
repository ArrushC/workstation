//! What a reference test shows of a run, and how it holds a program it started (moved
//! unchanged from `records_reference.rs`, stage 2.6a step 0, so that the references of
//! `services`, `debug` and `backup` are made the same way: `tools_reference.rs`).
//!
//! Bytes shown so every one can be read back (`exact`), the interpreter's own wording set
//! aside (`settle_interpreter`), a mode as words, a program held with its two streams read
//! as they come and a deadline on everything (`Held`), a signal to a process group the test
//! made, and the test's own workloads asked after by pid and start time (`roles`).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use super::worlds::World;

/// How long any one start may take before the test ends it and fails.
pub const DEADLINE: Duration = Duration::from_secs(60);
/// How long, once a program has ended, its output may take to end too.
pub const COLLECTING: Duration = Duration::from_secs(15);

/// A started program whose output is being read, and which is ended at its deadline.
pub struct Held {
    pub child: Child,
    out: Option<Reading>,
    err: Option<Reading>,
}

/// One stream of a started program, read to its end by a thread; what has come so far can
/// be looked at.
struct Reading {
    so_far: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    thread: std::thread::JoinHandle<()>,
}

impl Reading {
    fn of(mut from: impl Read + Send + 'static) -> Reading {
        let so_far = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let into = so_far.clone();
        let thread = std::thread::spawn(move || {
            let mut chunk = [0u8; 65536];
            loop {
                match from.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => into.lock().unwrap().extend_from_slice(&chunk[..n]),
                }
            }
        });
        Reading { so_far, thread }
    }

    fn len(&self) -> usize {
        self.so_far.lock().unwrap().len()
    }

    /// What it read, once the stream has ended; or, if something still holds the stream
    /// open after `COLLECTING`, a failure that names it. The reader is then left to end
    /// with the stream: nothing waits for it.
    fn all(self, what: &str, within: Duration) -> Vec<u8> {
        let until = Instant::now() + within;
        while !self.thread.is_finished() {
            assert!(
                Instant::now() < until,
                "{what}: the program has ended and something still holds its output open \
                 after {within:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        self.thread.join().unwrap();
        std::mem::take(&mut *self.so_far.lock().unwrap())
    }
}

impl Held {
    pub fn start(mut command: Command, typed: Option<Vec<u8>>, keep_stdout: bool) -> Held {
        command
            .stdin(if typed.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().expect("the program starts");
        if let Some(typed) = typed {
            use std::io::Write;
            let _ = child.stdin.take().unwrap().write_all(&typed);
        }
        let out = if keep_stdout {
            None
        } else {
            Some(Reading::of(child.stdout.take().unwrap()))
        };
        let err = Some(Reading::of(child.stderr.take().unwrap()));
        Held { child, out, err }
    }

    /// How much of its stdout has been read so far.
    pub fn printed(&self) -> usize {
        self.out.as_ref().map_or(0, Reading::len)
    }

    /// Wait for the end, or end it at the deadline and fail.
    pub fn finish(self, what: &str) -> Output {
        self.finish_within(what, COLLECTING)
    }

    /// Wait for the end (or end it at the deadline and fail); then `between`, before the
    /// output is collected: for a case whose program leaves something running that holds
    /// its output (a tool `ws` was ended without), which `between` looks at and lets go.
    pub fn finish_after(mut self, what: &str, between: impl FnOnce()) -> Output {
        let until = Instant::now() + DEADLINE;
        let status = loop {
            match self
                .child
                .try_wait()
                .expect("the program can be waited for")
            {
                Some(status) => break status,
                None if Instant::now() >= until => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    panic!("{what}: not ended after {DEADLINE:?}; the test ended it");
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        between();
        Output {
            status,
            stdout: self
                .out
                .take()
                .map_or(Vec::new(), |read| read.all(what, COLLECTING)),
            stderr: self
                .err
                .take()
                .map_or(Vec::new(), |read| read.all(what, COLLECTING)),
        }
    }

    pub fn finish_within(mut self, what: &str, collecting: Duration) -> Output {
        let until = Instant::now() + DEADLINE;
        let status = loop {
            match self
                .child
                .try_wait()
                .expect("the program can be waited for")
            {
                Some(status) => break status,
                None if Instant::now() >= until => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    panic!("{what}: not ended after {DEADLINE:?}; the test ended it");
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        Output {
            status,
            stdout: self
                .out
                .take()
                .map_or(Vec::new(), |read| read.all(what, collecting)),
            stderr: self
                .err
                .take()
                .map_or(Vec::new(), |read| read.all(what, collecting)),
        }
    }
}

/// However a test leaves (an assertion, a deadline): the program it started is not left
/// running. It is the test's own child, held and not yet waited for.
impl Drop for Held {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn wait_for(what: &str, held: &mut Held, mut there: impl FnMut(&Held) -> bool) {
    let until = Instant::now() + DEADLINE;
    while !there(held) {
        if Instant::now() >= until || held.child.try_wait().ok().flatten().is_some() {
            let _ = held.child.kill();
            let _ = held.child.wait();
            panic!("{what}: what the test waited for never came (or ws ended first)");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // (What was waited for is there; a moment more, so `ws` is back at its read.)
    std::thread::sleep(Duration::from_millis(100));
}

/// A signal to a process group the test made (its leader is the child it holds, not yet
/// waited for, so the number cannot have passed to anything else), or to that one process.
pub fn signal(python: &Path, name: &str, pid: u32, group: bool) {
    if cfg!(not(unix)) {
        unreachable!("signals are for the Linux cases");
    }
    let code = "import os, signal, sys\n\
                pid, name, group = int(sys.argv[1]), sys.argv[2], sys.argv[3] == 'group'\n\
                (os.killpg if group else os.kill)(pid, getattr(signal, name))\n";
    let sent = Command::new(python)
        .args(["-I", "-c", code, &pid.to_string(), name])
        .arg(if group { "group" } else { "process" })
        .status()
        .expect("the signal can be sent");
    assert!(sent.success(), "{name} was not sent");
}

/// The processes a workload said it is (`work/pids/<role>`), and whether each is still
/// there: the same pid **and** the same start time, and not merely waiting to be reaped.
pub fn roles(world: &World) -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(world.root.join("work/pids")) else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let said = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let mut words = said.split_whitespace();
        let (Some(pid), Some(start)) = (words.next(), words.next()) else {
            continue;
        };
        let alive = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| {
                let rest = stat.rsplit_once(')')?.1.to_string();
                let fields: Vec<&str> = rest.split_whitespace().collect();
                Some(fields.first()? != &"Z" && fields.get(19)? == &start)
            })
            .unwrap_or(false);
        found.insert(name, alive);
    }
    found
}

pub fn replace(hay: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return hay.to_vec();
    }
    let mut out = Vec::with_capacity(hay.len());
    let mut at = 0;
    while at < hay.len() {
        if hay[at..].starts_with(needle) {
            out.extend_from_slice(with);
            at += needle.len();
        } else {
            out.push(hay[at]);
            at += 1;
        }
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Bytes, shown so that every one of them can be read back: as text where they are plain
/// text; otherwise line by line with `\r`, `\t`, `\\` and `\xNN` written out. More than
/// 4096 bytes are a count and a digest.
pub fn exact(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "(nothing)\n".to_string();
    }
    if bytes.len() > 4096 {
        return format!("({} bytes, SHA-256 {})\n", bytes.len(), hex(bytes));
    }
    let plain = std::str::from_utf8(bytes).is_ok_and(|text| {
        !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    });
    let mut out = String::new();
    if plain {
        out.push_str(std::str::from_utf8(bytes).unwrap());
    } else {
        out.push_str(
            "(bytes, with \\r \\t \\\\ and \\xNN written out; a line ends where one does)\n",
        );
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            let (body, end) = match line.strip_suffix(b"\n") {
                Some(body) => (body, "\n"),
                None => (line, ""),
            };
            let mut rest = body;
            while !rest.is_empty() {
                let (good, bad) = match std::str::from_utf8(rest) {
                    Ok(text) => (text, &rest[rest.len()..]),
                    Err(error) => (
                        std::str::from_utf8(&rest[..error.valid_up_to()]).unwrap(),
                        &rest[error.valid_up_to()..],
                    ),
                };
                for c in good.chars() {
                    match c {
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        '\\' => out.push_str("\\\\"),
                        c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                        c => out.push(c),
                    }
                }
                match bad.split_first() {
                    Some((byte, after)) => {
                        out.push_str(&format!("\\x{byte:02x}"));
                        rest = after;
                    }
                    None => rest = bad,
                }
            }
            out.push_str(end);
        }
    }
    if !out.ends_with('\n') {
        out.push_str("\n(no line break at its end)\n");
    }
    out
}

/// What is the interpreter's own and changes between its versions: a traceback's lines
/// (its first line and the exception are kept; of a `TypeError`, an `AttributeError` and
/// an `OverflowError` only the kind, their wording being the interpreter's), and the
/// line it prints when it cannot flush its stdout at exit.
pub fn settle_interpreter(err: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(err);
    if let Some(at) = text.find("Exception ignored ") {
        let line = text[at..].lines().next().unwrap_or("");
        if line.ends_with("flushing sys.stdout:") {
            return format!(
                "{}Exception ignored (the interpreter's own wording) flushing sys.stdout:{}",
                &text[..at],
                &text[at + line.len()..]
            )
            .into_bytes();
        }
    }
    let Some(at) = text.find("Traceback (most recent call last):") else {
        return err.to_vec();
    };
    let last = text.trim_end().lines().last().unwrap_or("");
    let last = match last.split_once(':') {
        Some((kind @ ("TypeError" | "AttributeError" | "OverflowError"), _)) => {
            format!("{kind}: (the interpreter's own wording)")
        }
        _ => last.to_string(),
    };
    format!(
        "{}Traceback (most recent call last):\n  (the interpreter's own lines)\n{last}\n",
        &text[..at]
    )
    .into_bytes()
}

pub fn umask() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("Umask:"))?;
    u32::from_str_radix(line.split_whitespace().nth(1)?, 8).ok()
}

pub fn mode_words(mode: u32, directory: bool) -> String {
    if cfg!(not(unix)) {
        return String::new();
    }
    let open = if directory { 0o777 } else { 0o666 };
    match umask() {
        Some(mask) if mode == open & !mask && mode != 0o700 && mode != 0o600 => {
            format!(" (mode: {open:o} less the umask)")
        }
        _ => format!(" (mode {mode:o})"),
    }
}

#[cfg(unix)]
pub fn signal_of(status: &std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    status.signal().map_or("?".to_string(), |n| n.to_string())
}

#[cfg(not(unix))]
pub fn signal_of(_: &std::process::ExitStatus) -> String {
    "?".to_string()
}

// --- the supervisor's identity (stage 2.6b) ------------------------------------------------

/// The identity of a `ws` the test started, as `ws runs start` (from 0.1.19) records its own
/// in the member `supervisor`: read by the test through what it holds, while it holds it.
#[derive(Clone, Debug)]
pub struct Supervisor {
    pub pid: u32,
    /// Linux: this boot's id; elsewhere empty.
    pub boot: String,
    /// Linux: field 22 of `/proc/<pid>/stat` (clock ticks since boot); Windows: the creation
    /// time (100 ns since 1601).
    pub start: u64,
}

impl Supervisor {
    /// The member's lines exactly as a record written with `indent` spaces before its
    /// members shows them (the last one `},`: `status` always follows).
    pub fn member_lines(&self, indent: &str) -> Vec<String> {
        let mut lines = vec![format!("{indent}\"supervisor\": {{")];
        if cfg!(windows) {
            lines.push(format!("{indent}  \"system\": \"windows\","));
        } else {
            lines.push(format!("{indent}  \"system\": \"linux\","));
            lines.push(format!("{indent}  \"boot\": \"{}\",", self.boot));
        }
        lines.push(format!("{indent}  \"start\": {}", self.start));
        lines.push(format!("{indent}}},"));
        lines
    }
}

/// The identity of the process `child` is, read through what the test holds (never by
/// asking about a number it no longer holds): on Linux the child is not yet waited for, so
/// its number is its own, and `/proc/<pid>/stat` (field 22, after the last `)`) and the boot
/// id are read; on Windows its creation time is read through its handle.
pub fn supervisor_of(child: &Child) -> Supervisor {
    let pid = child.id();
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        Supervisor {
            pid,
            boot: String::new(),
            start: windows_creation(child.as_raw_handle())
                .expect("the creation time of the test's own child, through its handle"),
        }
    }
    #[cfg(not(windows))]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .expect("/proc/<pid>/stat of the test's own child, not yet waited for");
        let start = stat
            .rsplit_once(')')
            .and_then(|(_, after)| after.split_whitespace().nth(19)?.parse().ok())
            .expect("field 22 of the test's own child's stat");
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .expect("this boot's id")
            .trim()
            .to_string();
        Supervisor { pid, boot, start }
    }
}

#[cfg(windows)]
fn windows_creation(handle: std::os::windows::io::RawHandle) -> Option<u64> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessTimes(
            process: std::os::windows::io::RawHandle,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let (mut creation, mut exit) = (FileTime::default(), FileTime::default());
    let (mut kernel, mut user) = (FileTime::default(), FileTime::default());
    // SAFETY: a handle the test holds, and four structures the call fills.
    let done = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    (done != 0).then(|| (u64::from(creation.high) << 32) | u64::from(creation.low))
}

/// What was found of one `supervisor` member: the pid of the record it was in, and whether
/// it was exactly that supervisor's identity (then taken out) or not (left where it was).
pub type Member = Result<u32, String>;

/// `bytes` with the `supervisor` member of each record that names one of `supervisors` in
/// its `pid` taken out, after it is checked to be exactly that supervisor's identity, and
/// what was found. A member is looked for only right after a `"pid": <n>,` line (where `ws`
/// writes it), at that line's indent, whatever the line ends with (`\n` or `\r\n`); one in a
/// record naming no supervisor of the test's (a record a fixture wrote) is left alone and is
/// not counted. Nothing else is changed.
pub fn set_aside_members(bytes: &[u8], supervisors: &[Supervisor]) -> (Vec<u8>, Vec<Member>) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        let found = if bytes
            .windows(b"\"supervisor\": ".len())
            .any(|w| w == b"\"supervisor\": ")
        {
            vec![Err("a member in bytes that are not UTF-8".to_string())]
        } else {
            Vec::new()
        };
        return (bytes.to_vec(), found);
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |line: &str| -> String {
        line.strip_suffix('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .unwrap_or(line)
            .to_string()
    };
    let mut out = String::with_capacity(text.len());
    let mut found = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = bare(lines[at]);
        let indent = &line[..line.len() - line.trim_start().len()];
        let pid = line
            .trim_start()
            .strip_prefix("\"pid\": ")
            .and_then(|rest| rest.strip_suffix(','))
            .and_then(|digits| digits.parse::<u32>().ok());
        out.push_str(lines[at]);
        at += 1;
        let Some(pid) = pid else { continue };
        let Some(next) = lines.get(at).map(|next| bare(next)) else {
            continue;
        };
        if !next.starts_with(&format!("{indent}\"supervisor\": ")) {
            continue;
        }
        let Some(supervisor) = supervisors.iter().find(|s| s.pid == pid) else {
            continue;
        };
        let expected = supervisor.member_lines(indent);
        let seen: Vec<String> = lines[at..]
            .iter()
            .take(expected.len())
            .map(|line| bare(line))
            .collect();
        if seen == expected {
            at += expected.len();
            found.push(Ok(pid));
        } else {
            found.push(Err(format!(
                "the member of the record naming {pid} is not that supervisor's identity: \
                 {seen:?}, not {expected:?}"
            )));
        }
    }
    (out.into_bytes(), found)
}
