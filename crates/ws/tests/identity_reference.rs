//! Supervisor identity (phase 2 plan, sections E, L3 to L7, M2, and the owner's decisions of
//! 2026-12-16, Q.1 and Q.2): what the readers of run records do with a record whose
//! supervisor may or may not be there, and with a record carrying the `supervisor` member.
//! The records were written at step 0b, when the dev build was 0.1.18 in its release inputs:
//! they are what 0.1.18 did, they are frozen, and nothing writes them any more.
//!
//! The readers: the ws binary (the dev build, 0.1.19 from stage 2.6b, and the released 0.1.17
//! and 0.1.18 when `WS_REFERENCE_WS_0_1_17` and `WS_REFERENCE_WS_0_1_18` name them, each
//! checked against its pinned SHA-256 and `--version` first): `runs list`, `list --json`,
//! `list <words>`, `show`, `search`, `bench list`. And the Python's, which serves `ws resume`
//! until 2.6b is deployed: `ws resume --json` (its `running` lists) and `history.running` of
//! each record, a table.
//!
//! How each is held. The released 0.1.18 to the records; the released 0.1.17 to its own
//! (`<case>@0.1.17.snap`); the dev build to each record as the owner's decisions change it
//! (`Native`: the word computed for a record, or what one command prints), every other byte
//! held, and every word computed for a running record that a record shows is one its case
//! decides (`native_expected`). The held `ws runs start` of `held-ws-runs-start` is the dev
//! build whichever binary reads, and from 0.1.19 it records its own identity: the member of a
//! record it wrote is checked to be exactly the identity the test read of that `ws` while
//! holding it, and only then set aside, before anything is compared
//! (`transcript::set_aside_members`). So the released binaries and the Python are shown
//! reading a record the new binary wrote, as they read one from before.
//!
//! Each case is a closed world (`support/worlds.rs`: its PATH the world's stand-ins only)
//! holding records, and processes of the test's own whose numbers the records name. What
//! is observed is a transcript (`fixtures/phase2/identity_reference/<case>.snap`, and
//! `.windows.snap` on Windows; `<case>@0.1.17.snap` for the released 0.1.17, whose answers
//! are its own; the released 0.1.18 is held to the dev build's record): each reader's exit
//! status, stdout and stderr as bytes, the stand-ins it started, what it changed on disk
//! (each reader's before and after), and the records' bytes at the end against what the
//! fixture wrote. Hidden, and only these: the world's path, the interpreter's, this host's
//! name and platform, this boot's id, times of this run, the test's processes' numbers and
//! start times (each named by its role), and the id of a record written during the case.
//!
//! Observations are ACTUAL or SIMULATED, and every case's header and every section says
//! which. Actual: the system was asked, about the test's own processes only (an unreaped
//! child on Linux, a child whose handle the test holds on Windows), or, by the binary on
//! Linux, about 4194305, above PID_MAX_LIMIT (4194304), which no process can have.
//! Simulated: the Python is started through a seam that is default-deny: every `os.kill` it
//! makes is written down; a number the case lists with an answer gets that answer, a number
//! of the test's own processes is passed to the system (on Unix only), and any other number
//! ends the Python at once (status 86) without the system being asked. On Windows the
//! Python asks the system's own `tasklist` (a read-only enumeration filtered by pid: its
//! bare name is given to `CreateProcess`, which looks in the system's directory before
//! PATH, so no stand-in can answer), and its answers there are ACTUAL; it and the binary
//! (which opens the process) are only ever asked about the test's own children, whose
//! handles the test holds. A simulated answer on Windows is not observable without
//! changing the program the Python starts, and is not staged.
//!
//! No process a record names is signalled by this test's own code, not even with signal 0:
//! a process's state is read from `/proc` (Linux) or through the handle the test holds
//! (Windows). The test's processes end when
//! the file `work/stop` appears, and by themselves after a limit (45 s, 30 s for
//! `records_workload.py`); only on a failure path is one that is still there ended,
//! through the child the test holds. The Windows child that is terminated is terminated
//! through its handle before any record names it.
//!
//! The records were written under `WS_BLESS_IDENTITY_REFERENCE=1` at step 0b, from the dev
//! build of then (and from the released 0.1.17 for its own), and are frozen by a digest
//! (`the_records_are_the_ones_that_were_written`); the variable is now refused.
//!
//! What the records cannot show has tests of its own, with assertions and no records: an
//! identity that could not be collected (`null`, a debug build told so), and a name holding
//! `) (` read through an identity. `records::live`'s own tests hold every branch of the
//! classification through a seam, the answers no process of the test's can give (permission
//! denied, an observation that cannot be made) included; how the system's answers become
//! those (a zombie's second look among them) is read from the sources.
//!
//! The reconciliation of plan E's counts with the accepted corpus is
//! `the_accepted_corpus_is_as_plan_e_counts_it`, and what is established from the sources
//! rather than observed is `what_is_not_observed_is_read_from_the_sources`.

#[path = "support/plan_e.rs"]
mod plan_e;
#[path = "support/transcript.rs"]
mod transcript;
#[path = "support/worlds.rs"]
mod worlds;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use transcript::{
    Held, Supervisor, exact, hex, mode_words, replace, set_aside_members, settle_interpreter,
    signal_of, supervisor_of,
};
use worlds::{Content, World};

const IDENTITY_WORKLOAD: &str = include_str!("support/identity_workload.py");
const RECORDS_WORKLOAD: &str = include_str!("support/records_workload.py");
const BLESS: &str = "WS_BLESS_IDENTITY_REFERENCE";

/// A number no Linux process can have: above PID_MAX_LIMIT (4194304, the largest
/// `kernel.pid_max` a 64-bit kernel allows; a pid is below it).
const NO_PROCESS: u32 = 4_194_305;

// --- the cases' vocabulary -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum On {
    Both,
    Linux,
    Windows,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// What the readers asked the system was the system's answer (each section says what
    /// was asked of whom).
    Actual,
    /// The Python's answers are the seam's, never the system's; the binary is not run.
    Simulated,
    /// Records carrying the approved `supervisor` member, which no released program writes.
    Constructed,
}

#[derive(Clone, Copy, PartialEq)]
enum Read {
    /// The binary (the dev build, or a released one in its place): `ws <args>`.
    Ws(&'static [&'static str]),
    /// The Python's `ws resume --json`, through the seam.
    Resume,
    /// The Python's `history.running` of each record, through the seam.
    Table,
    /// The test's processes as the system has them: read, nothing signalled.
    Facts,
    /// The held `ws runs start` let go (its workload told to end), and waited for.
    Release,
}

struct Case {
    name: &'static str,
    on: On,
    kind: Kind,
    setup: fn(&mut Scene),
    reads: &'static [Read],
    /// What the case shows.
    note: &'static str,
    /// What the readers do today (the record shows it).
    historical: &'static str,
    /// The approved native classification (plan E, M2).
    future: &'static str,
    /// Per record: its label, the historical answer, the approved future one.
    records: &'static [&'static str],
    /// Where the historical behaviour is not the approved native one: which decision.
    departs: &'static str,
}

/// What the dev build shows where a record (0.1.18's) shows otherwise: the owner's decisions
/// (Q.1, L7), each a narrow change to the record.
#[derive(Clone, Copy)]
enum Native {
    /// The word computed for the record a fixture made as number `n` (`id(n)`), wherever the
    /// binary shows one: a `runs list` row's status column, a `runs show` head.
    Word(u32, &'static str),
    /// The same, of the record written during the case (`<id 1>`).
    Written(&'static str),
    /// All that the binary's `ws <words>` prints on stdout (its lines ending `\n`, `\r\n` on
    /// Windows).
    Stdout(&'static [&'static str], &'static str),
}

const fn case(
    name: &'static str,
    kind: Kind,
    setup: fn(&mut Scene),
    reads: &'static [Read],
) -> Case {
    Case {
        name,
        on: On::Both,
        kind,
        setup,
        reads,
        note: "",
        historical: "",
        future: "",
        records: &[],
        departs: "",
    }
}

impl Case {
    const fn on(mut self, on: On) -> Case {
        self.on = on;
        self
    }
    const fn note(mut self, note: &'static str) -> Case {
        self.note = note;
        self
    }
    const fn historical(mut self, historical: &'static str) -> Case {
        self.historical = historical;
        self
    }
    const fn future(mut self, future: &'static str) -> Case {
        self.future = future;
        self
    }
    const fn records(mut self, records: &'static [&'static str]) -> Case {
        self.records = records;
        self
    }
    const fn departs(mut self, departs: &'static str) -> Case {
        self.departs = departs;
        self
    }
    fn reads_a_binary(&self) -> bool {
        self.reads.iter().any(|read| matches!(read, Read::Ws(_)))
    }
}

// --- what the machine is, asked once ----------------------------------------------------

struct Facts {
    python: PathBuf,
    /// `platform.node()` and `platform.platform()`: what the Python writes in a record.
    host: String,
    platform: String,
    /// This program's own description of the platform (the binary writes this).
    native_platform: String,
    /// Linux: this boot's id (`/proc/sys/kernel/random/boot_id`); elsewhere empty.
    boot: String,
}

fn facts() -> Option<&'static Facts> {
    static FACTS: OnceLock<Option<Facts>> = OnceLock::new();
    FACTS
        .get_or_init(|| {
            let python = worlds::python()?;
            let mut asked = Command::new(&python);
            asked.args([
                "-I",
                "-c",
                "import platform; print(platform.node()); print(platform.platform())",
            ]);
            let asked = Held::start(asked, None, false).finish("the Python's names for this host");
            let text = String::from_utf8_lossy(&asked.stdout).replace("\r\n", "\n");
            let mut lines = text.lines();
            let host = lines.next()?.to_string();
            let platform = lines.next()?.to_string();
            let boot = if cfg!(target_os = "linux") {
                std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                    .expect("this boot's id")
                    .trim()
                    .to_string()
            } else {
                String::new()
            };
            Some(Facts {
                python,
                host,
                platform,
                native_platform: ws::records::context::platform().ok()?,
                boot,
            })
        })
        .as_ref()
}

// --- the binaries -------------------------------------------------------------------------

/// A released binary this suite can compare: its version, the variable that names it, what
/// its `--version` says, and its SHA-256 on Linux and on Windows.
struct Release {
    version: &'static str,
    variable: &'static str,
    says: &'static str,
    linux: &'static str,
    windows: &'static str,
}

const RELEASES: &[Release] = &[
    Release {
        version: "0.1.17",
        variable: "WS_REFERENCE_WS_0_1_17",
        says: "ws 0.1.17 (8b4df7bf66a4)",
        linux: "3a8906686c17754beab587fa5cf9093a5c02c9158e1a455bcb51722703773bd9",
        windows: "b6ac1d40a0cc5f315d89ec4e0ffd2bed48468654642b8b8d00d241f77ae7e419",
    },
    Release {
        version: "0.1.18",
        variable: "WS_REFERENCE_WS_0_1_18",
        says: "ws 0.1.18 (e9658820864f)",
        linux: "346bed2b41e674954d3447a56d648f6effef7b05318b176e9b3fbda5f6aff59d",
        windows: "3eaa53879388b1d49b08428630a9be0dd6df98b44cc02fb81f4b25d45d904cfd",
    },
];

#[derive(Clone)]
enum Binary {
    /// `CARGO_BIN_EXE_ws`: this tree, 0.1.18 in its release inputs.
    Dev,
    Released {
        version: &'static str,
        path: PathBuf,
    },
}

impl Binary {
    /// What a world made for it is called (short: a query must not be in the path).
    fn side(&self) -> &'static str {
        match self {
            Binary::Dev => "dev",
            Binary::Released { version, .. } if *version == "0.1.17" => "r17",
            Binary::Released { .. } => "r18",
        }
    }

    /// `ws <words>` in `world`, with the world's environment (`World::command`), started as
    /// this binary.
    fn command(&self, world: &World, words: &[String]) -> Command {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let mut built = world.command("zsh", &words);
        // Under the guard as a workspace command is (`WS_TEST_WORKSPACE`, which the binary
        // does not read): nothing of the machine's reachable; and nothing of the terminal's or
        // herdr-core's inherited.
        built.env("WS_TEST_WORKSPACE", "1");
        not_inherited(&mut built);
        world.refuse_unless_isolated(&built);
        refuse_a_program_found_before_path(Path::new(worlds::WS));
        match self {
            Binary::Dev => built,
            Binary::Released { path, .. } => {
                let mut command = Command::new(path);
                command.args(built.get_args());
                if let Some(dir) = built.get_current_dir() {
                    command.current_dir(dir);
                }
                for (name, value) in built.get_envs() {
                    match value {
                        Some(value) => command.env(name, value),
                        None => command.env_remove(name),
                    };
                }
                world.refuse_unless_isolated(&command);
                command
            }
        }
    }
}

/// The released binary `release` names, when its variable is set: checked to be the one
/// pinned (its SHA-256 on this system and its `--version`) before it is used.
fn released(release: &Release) -> Option<Binary> {
    let path = PathBuf::from(std::env::var_os(release.variable)?);
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|error| panic!("{}: {} ({error})", release.variable, path.display()));
    let pinned = if cfg!(windows) {
        release.windows
    } else {
        release.linux
    };
    assert_eq!(
        hex(&bytes),
        pinned,
        "{}: {} is not the released {} (its SHA-256 is not the pinned one)",
        release.variable,
        path.display(),
        release.version
    );
    let binary = Binary::Released {
        version: release.version,
        path: path.clone(),
    };
    let world = World::build("version", binary.side(), &|world: &World| {
        world.write("only-world-path", "")
    });
    let said = Held::start(
        binary.command(&world, &["--version".to_string()]),
        None,
        false,
    )
    .finish("--version");
    assert_eq!(
        String::from_utf8_lossy(&said.stdout).trim(),
        release.says,
        "{}: {} says another version",
        release.variable,
        path.display()
    );
    Some(binary)
}

// --- the scene: a world, its records, the test's processes --------------------------------

/// A process of the test's own whose number a record may name.
struct Owned {
    role: &'static str,
    /// The child, held: not waited for until the case ends (on Linux its number cannot
    /// pass to another process; on Windows its handle stays open), with its deadline.
    held: Option<Held>,
    pid: u32,
    /// Linux: field 22 of `/proc/<pid>/stat` (clock ticks since boot), read when it was
    /// made; Windows: its creation time (100 ns since 1601), through its handle.
    start: u64,
}

struct Scene {
    owned: Vec<Owned>,
    /// A `ws runs start` held running (the dev build's), and its pid.
    held: Option<Held>,
    supervisor: Option<u32>,
    /// Numbers the seam answers for the Python without asking the system: the number,
    /// its answer, how the transcript names it.
    simulated: Vec<(u32, &'static str, String)>,
    /// Each record a fixture wrote: its path under the world, and its bytes.
    written: BTreeMap<String, Vec<u8>>,
    /// The ids a fixture gave records (never hidden).
    seeded: BTreeSet<String>,
    /// `<NOW>`: a time after every process of the case was made, to the second.
    now: Option<String>,
    /// The identity of each `ws runs start` the case holds, read while it is held: the member
    /// of a record it writes is checked against it and set aside (`hidden`).
    supervisors: Vec<Supervisor>,
    /// What was found of those members, wherever a record was shown.
    members: RefCell<Vec<transcript::Member>>,
    world: World,
}

impl Drop for Scene {
    fn drop(&mut self) {
        // Every workload is told to end, and is waited for briefly; one that is still
        // there is then ended by `Held`'s own drop, through the child the test holds.
        self.world.write("work/stop", "");
        let until = Instant::now() + Duration::from_secs(10);
        for owned in &mut self.owned {
            if let Some(held) = owned.held.as_mut() {
                while matches!(held.child.try_wait(), Ok(None)) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }
}

impl Scene {
    fn new(world: World) -> Scene {
        Scene {
            owned: Vec::new(),
            held: None,
            supervisor: None,
            simulated: Vec::new(),
            written: BTreeMap::new(),
            seeded: BTreeSet::new(),
            now: None,
            supervisors: Vec::new(),
            members: RefCell::new(Vec::new()),
            world,
        }
    }

    /// Start one of the test's processes: the Python running `script` (in `work`) with
    /// `steps`, nothing of the machine's in its environment. Its pid and start are read at
    /// once (its child is held, so the number is its own).
    fn start(&mut self, role: &'static str, script: &str, steps: &[&str]) -> usize {
        assert!(
            self.now.is_none(),
            "{role}: a process made after `<NOW>` was taken"
        );
        let facts = facts().expect("a Python");
        let mut command = Command::new(&facts.python);
        command
            .args(["-I", "-B"])
            .arg(self.world.root.join("work").join(script))
            .args(steps)
            .current_dir(self.world.root.join("work"))
            .env_clear()
            .env("PATH", self.world.root.join("bin"))
            .env("TEMP", self.world.root.join("tmp"))
            .env("TMP", self.world.root.join("tmp"))
            .env("TMPDIR", self.world.root.join("tmp"));
        if let Some(system) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", system);
        }
        let held = Held::start(command, None, false);
        let pid = held.child.id();
        let start = start_of(&held);
        for other in &self.owned {
            assert!(
                other.start.abs_diff(start) > 1,
                "{role} and {} started within one tick of each other: run again",
                other.role
            );
        }
        self.owned.push(Owned {
            role,
            held: Some(held),
            pid,
            start,
        });
        // A tick (Linux: 10 ms on the hosts observed) or more between two starts, so that
        // no two processes of a case share a start, or a start and another's start + 1.
        std::thread::sleep(Duration::from_millis(50));
        self.owned.len() - 1
    }

    /// A process of the test's own that runs until the case ends.
    fn live(&mut self, role: &'static str) {
        let ready = format!("ready:{role}");
        let at = self.start(role, "i.py", &[ready.as_str(), "linger"]);
        self.wait_for_file(at, &format!("work/ready-{role}"));
    }

    /// Linux: a process of the test's own given a name (`comm`).
    fn named(&mut self, role: &'static str, name: &str) {
        if !cfg!(target_os = "linux") {
            panic!("a process's name is set on Linux");
        }
        let ready = format!("ready:{role}");
        let name = format!("name:{name}");
        let at = self.start(role, "i.py", &[name.as_str(), ready.as_str(), "linger"]);
        self.wait_for_file(at, &format!("work/ready-{role}"));
    }

    /// Linux: a child of the test's own that has ended and is not waited for (`Z`).
    fn zombie(&mut self, role: &'static str) {
        if !cfg!(target_os = "linux") {
            panic!("a zombie is a Linux case's");
        }
        let at = self.start(role, "i.py", &["exit:0"]);
        let pid = self.owned[at].pid;
        self.wait_until(role, || {
            proc_stat(pid).is_some_and(|stat| stat.state == "Z") && threads(pid) == Some(1)
        });
    }

    /// Linux: `records_workload.py`'s `zleader`: the first thread ended, another runs.
    fn thread_left(&mut self, role: &'static str) {
        if !cfg!(target_os = "linux") {
            panic!("a thread left is a Linux case's");
        }
        self.world.write("work/w.py", RECORDS_WORKLOAD);
        let who = format!("who:{role}");
        let at = self.start(role, "w.py", &[who.as_str(), "ready", "zleader:25"]);
        self.wait_for_file(at, "work/ready");
        let pid = self.owned[at].pid;
        self.wait_until(role, || {
            proc_stat(pid).is_some_and(|stat| stat.state == "Z")
                && threads(pid).is_some_and(|n| n >= 2)
        });
    }

    /// A child of the test's own that has ended with `code` and been waited for; its
    /// handle (Windows) is held, so its number is not given on.
    fn ended(&mut self, role: &'static str, code: i32) {
        // On Linux a child waited for gives up its number, which another process may then
        // be given: no record names one.
        if !cfg!(windows) {
            panic!("an ended child is a Windows case's");
        }
        let exit = format!("exit:{code}");
        let at = self.start(role, "i.py", &[exit.as_str()]);
        let held = self.owned[at].held.as_mut().unwrap();
        let until = Instant::now() + transcript::DEADLINE;
        while matches!(held.child.try_wait(), Ok(None)) {
            assert!(Instant::now() < until, "{role}: did not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Windows: a child of the test's own terminated through its handle (TerminateProcess,
    /// exit code 1) before any record names it, and waited for; the handle is held.
    fn terminated(&mut self, role: &'static str) {
        self.live(role);
        let at = self.owned.len() - 1;
        let held = self.owned[at].held.as_mut().unwrap();
        held.child
            .kill()
            .expect("the test's own child, through its handle");
        held.child.wait().expect("waited for");
    }

    fn wait_for_file(&mut self, at: usize, file: &str) {
        let role = self.owned[at].role;
        let path = self.world.root.join(file);
        let until = Instant::now() + transcript::DEADLINE;
        while !path.exists() {
            let held = self.owned[at].held.as_mut().unwrap();
            assert!(
                matches!(held.child.try_wait(), Ok(None)) && Instant::now() < until,
                "{role}: never made {file}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_until(&self, role: &str, mut there: impl FnMut() -> bool) {
        let until = Instant::now() + transcript::DEADLINE;
        while !there() {
            assert!(
                Instant::now() < until,
                "{role}: the state waited for never came"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// `<NOW>`: the next whole second after now, waited for, so that a record stamped with
    /// it was started after every process of the case (as a supervisor's record is).
    fn now(&mut self) -> String {
        if let Some(now) = &self.now {
            return now.clone();
        }
        let wait = 1_000 - chrono::Utc::now().timestamp_subsec_millis().min(999);
        std::thread::sleep(Duration::from_millis(u64::from(wait) + 20));
        let now = chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S+00:00")
            .to_string();
        self.now = Some(now.clone());
        now
    }

    fn simulate(&mut self, pid: u32, answer: &'static str) {
        self.simulated.push((pid, answer, pid.to_string()));
    }

    /// Text of a record with what only this run knows put in.
    fn filled(&mut self, text: &str) -> String {
        let facts = facts().expect("a Python");
        let json = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
        let mut out = text
            .replace("<ROOTJSON>", &json(&self.world.root.display().to_string()))
            .replace("<HOST>", &json(&facts.host))
            .replace("<PLATFORM>", &json(&facts.platform))
            .replace("<BOOT>", &facts.boot);
        if out.contains("<NOW>") {
            out = out.replace("<NOW>", &self.now());
        }
        for owned in &self.owned {
            out = out
                .replace(&format!("<PID:{}>", owned.role), &owned.pid.to_string())
                .replace(
                    &format!("<START+1:{}>", owned.role),
                    &(owned.start + 1).to_string(),
                )
                .replace(&format!("<START:{}>", owned.role), &owned.start.to_string());
        }
        assert!(
            !out.contains("<PID:") && !out.contains("<START"),
            "a placeholder of no process: {out}"
        );
        out
    }

    /// A run record (`runs`) or a benchmark record (`bench`), number `n`.
    fn seed(&mut self, kind: &str, n: u32, over: &[(&str, &str)]) {
        let text = if kind == "runs" {
            record(n, over)
        } else {
            bench(n, over)
        };
        let id = id(n);
        let text = self.filled(&text);
        let dir = self.world.root.join("state").join(kind).join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("record.json"), &text).unwrap();
        private(&self.world.root.join("state"));
        self.written
            .insert(format!("state/{kind}/{id}/record.json"), text.into_bytes());
        self.seeded.insert(id);
    }

    fn log(&mut self, n: u32, text: &str) {
        let dir = self.world.root.join("state/runs").join(id(n));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("output.log"), text).unwrap();
        private(&self.world.root.join("state"));
    }

    /// The seam's table: the test's own processes (passed to the system), and the answers
    /// it simulates.
    fn write_seam(&self) {
        let mut lines = String::new();
        // (On Windows they are asked about only through `tasklist`: the seam never passes an
        // `os.kill` to the system there, since it ends a process.)
        for owned in self.owned.iter() {
            if owned.held.is_some() {
                lines.push_str(&format!(
                    "{}\ttest-owned\t<pid of {}>\n",
                    owned.pid, owned.role
                ));
            }
        }
        if let (Some(pid), Some(_)) = (self.supervisor, self.held.as_ref()) {
            lines.push_str(&format!("{pid}\ttest-owned\t<pid of the held ws>\n"));
        }
        for (pid, answer, token) in &self.simulated {
            lines.push_str(&format!("{pid}\t{answer}\t{token}\n"));
        }
        self.world.write("work/seam.table", &lines);
    }

    /// The numbers a transcript names by role: every process's, and the held ws's.
    fn pids(&self) -> Vec<(u32, String)> {
        let mut pids: Vec<(u32, String)> = self
            .owned
            .iter()
            .map(|owned| (owned.pid, format!("<pid of {}>", owned.role)))
            .collect();
        if let Some(pid) = self.supervisor {
            pids.push((pid, "<pid of the held ws>".to_string()));
        }
        pids
    }

    fn starts(&self) -> Vec<(u64, String)> {
        let mut starts = Vec::new();
        for owned in &self.owned {
            starts.push((owned.start, format!("<start of {}>", owned.role)));
            starts.push((
                owned.start + 1,
                format!("<start of {}, plus one>", owned.role),
            ));
        }
        starts
    }

    /// The ids of records written during the case (by the held ws), oldest first.
    fn new_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for kind in ["runs", "bench"] {
            if let Ok(entries) = std::fs::read_dir(self.world.root.join("state").join(kind)) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !self.seeded.contains(&name) {
                        ids.push(name);
                    }
                }
            }
        }
        ids.sort();
        ids
    }

    fn words(&self, args: &[&str]) -> Vec<String> {
        let facts = facts().expect("a Python");
        args.iter()
            .map(|arg| {
                arg.replace("<PY>", &facts.python.display().to_string())
                    .replace(
                        "<W>",
                        &self
                            .world
                            .root
                            .join("work")
                            .join("w.py")
                            .display()
                            .to_string(),
                    )
                    .replace("<ROOT>", &self.world.root.display().to_string())
            })
            .collect()
    }
}

/// The start of a process the test holds: Linux, field 22 of its `stat`; Windows, its
/// creation time through its handle.
fn start_of(held: &Held) -> u64 {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        win::times(held.child.as_raw_handle())
            .expect("the creation time of the test's own child")
            .0
    }
    #[cfg(not(windows))]
    {
        let pid = held.child.id();
        proc_stat(pid)
            .and_then(|stat| stat.after.get(19)?.parse().ok())
            .unwrap_or_else(|| panic!("/proc/{pid}/stat: the start of the test's own child"))
    }
}

/// The modes `ws` gives what it makes, on what a fixture made.
fn private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let mode = if path.is_dir() { 0o700 } else { 0o600 };
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
            if path.is_dir() {
                private(&path);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

// --- records ------------------------------------------------------------------------------

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

fn id(n: u32) -> String {
    format!("202601{n:02}-030405-000000-aaaaaaaaaa{n:02}")
}

/// Members in the Python's order (two spaces, one a line), as the Python and the binary
/// write a record; `over` gives a member another value, leaves it out (`<absent>`), or adds
/// it at the end. A record names no pid unless `over` gives one: no number a case did not
/// choose is ever written.
fn members<'a>(base: Vec<(&'a str, String)>, over: &[(&'a str, &str)]) -> String {
    let mut members = base;
    for (name, value) in over {
        match members.iter_mut().find(|(member, _)| member == name) {
            Some(member) => member.1 = value.to_string(),
            None => members.push((*name, value.to_string())),
        }
    }
    let lines: Vec<String> = members
        .iter()
        .filter(|(_, value)| value != "<absent>")
        .map(|(name, value)| format!("  \"{name}\": {value}"))
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

/// A run record whose status is `running` (`over` may finish it).
fn record(n: u32, over: &[(&str, &str)]) -> String {
    members(
        vec![
            ("cwd", "\"<ROOTJSON>/home/projects/alpha\"".to_string()),
            ("host", "\"<HOST>\"".to_string()),
            ("platform", "\"<PLATFORM>\"".to_string()),
            ("revision", format!("\"{REVISION}\"")),
            ("branch", "\"main\"".to_string()),
            ("dirty", "false".to_string()),
            ("started", format!("\"2026-01-{n:02}T03:04:05+00:00\"")),
            ("id", format!("\"{}\"", id(n))),
            ("argv", "[\n    \"job\"\n  ]".to_string()),
            ("label", "\"\"".to_string()),
            ("pid", "<absent>".to_string()),
            ("status", "\"running\"".to_string()),
        ],
        over,
    )
}

fn bench(n: u32, over: &[(&str, &str)]) -> String {
    members(
        vec![
            ("cwd", "\"<ROOTJSON>/home/projects/alpha\"".to_string()),
            ("host", "\"<HOST>\"".to_string()),
            ("platform", "\"<PLATFORM>\"".to_string()),
            ("revision", format!("\"{REVISION}\"")),
            ("branch", "\"main\"".to_string()),
            ("dirty", "false".to_string()),
            ("started", format!("\"2026-01-{n:02}T03:04:05+00:00\"")),
            ("id", format!("\"{}\"", id(n))),
            ("label", "\"\"".to_string()),
            ("command", "\"sleep 0.01\"".to_string()),
            ("runs", "10".to_string()),
            ("warmup", "1".to_string()),
            ("status", "\"running\"".to_string()),
        ],
        over,
    )
}

const FINISHED: &[(&str, &str)] = &[
    ("status", "\"finished\""),
    ("exit_code", "0"),
    ("duration", "125.5"),
    ("ended", "\"2026-01-01T03:06:10+00:00\""),
];

/// The approved member, Linux's form, for the role's process (constructed).
const LINUX_MEMBER: &str =
    "{\n    \"system\": \"linux\",\n    \"boot\": \"<BOOT>\",\n    \"start\": <START:live>\n  }";
/// Windows' form.
const WINDOWS_MEMBER: &str = "{\n    \"system\": \"windows\",\n    \"start\": <START:live>\n  }";
/// A boot id that is not this one (constructed).
const OTHER_BOOT: &str = "0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f";

fn this_systems_member() -> &'static str {
    if cfg!(windows) {
        WINDOWS_MEMBER
    } else {
        LINUX_MEMBER
    }
}

// --- the world every case starts from -----------------------------------------------------

/// Nothing of the machine's on PATH; commands run in a project (`home/projects/alpha`,
/// where every record's directory is); each stand-in records where it was started; `git`
/// answers as a clean checkout on `main` would; the test's own workload in `work`.
fn base(world: &World) {
    world.write("only-world-path", "");
    world.write("env", "WSFAKE_RECORD_CWD=1\n");
    world.project("home/projects/alpha");
    world.write("cwd", "home/projects/alpha\n");
    world.stand_in("git");
    world.write("fake/git.head", &format!("{REVISION}\n"));
    world.write("fake/git.branch", "main\n");
    world.write("fake/git.status", "");
    world.write(
        "fake/git.rules",
        "rev-parse HEAD\tgit.head\t0\nbranch --show-current\tgit.branch\t0\nstatus --porcelain\tgit.status\t0\n",
    );
    world.write("work/i.py", IDENTITY_WORKLOAD);
}

// --- the cases' fixtures ------------------------------------------------------------------

fn held_ws(scene: &mut Scene) {
    scene.world.write("work/w.py", RECORDS_WORKLOAD);
    std::fs::create_dir_all(scene.world.root.join("work/pids")).unwrap();
    let words = scene.words(&[
        "runs",
        "start",
        "--label",
        "held",
        "--",
        "<PY>",
        "<W>",
        "who:child",
        "ready",
        "linger",
    ]);
    // The writer is the dev build, whichever binary reads; its identity read while it is
    // held (not yet waited for: its number is its own).
    let mut held = Held::start(Binary::Dev.command(&scene.world, &words), None, false);
    scene.supervisors.push(supervisor_of(&held.child));
    let world = &scene.world;
    transcript::wait_for("held-ws-runs-start", &mut held, |_| {
        world.root.join("work/ready").exists()
            && std::fs::read_dir(world.root.join("state/runs"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| entry.path().join("record.json").exists())
    });
    scene.supervisor = Some(held.child.id());
    scene.held = Some(held);
}

fn not_a_supervisor(scene: &mut Scene) {
    scene.live("live");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"finished\""),
            ("pid", "<PID:live>"),
            FINISHED[0],
            FINISHED[1],
            FINISHED[2],
            FINISHED[3],
        ],
    );
    scene.seed(
        "runs",
        2,
        &[
            ("label", "\"started before the process\""),
            ("pid", "<PID:live>"),
        ],
    );
    scene.seed(
        "runs",
        3,
        &[
            ("label", "\"started after the process\""),
            ("pid", "<PID:live>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn no_process(scene: &mut Scene) {
    scene.simulate(NO_PROCESS, "no-such-process");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"a number no process can have\""),
            ("pid", "4194305"),
        ],
    );
}

fn an_ended_child(scene: &mut Scene) {
    scene.ended("ended", 0);
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"its supervisor ended\""),
            ("pid", "<PID:ended>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn a_zombie(scene: &mut Scene) {
    scene.zombie("zombie");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"its supervisor a zombie\""),
            ("pid", "<PID:zombie>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn a_thread_left(scene: &mut Scene) {
    scene.thread_left("leader");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"its first thread ended\""),
            ("pid", "<PID:leader>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn a_name_with_parentheses(scene: &mut Scene) {
    scene.named("named", "w) (x y");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"its supervisor oddly named\""),
            ("pid", "<PID:named>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn another_host(scene: &mut Scene) {
    scene.live("live");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"another host's\""),
            ("host", "\"another-host\""),
            ("pid", "<PID:live>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

/// The pid forms. Each names the test's live process, or no process (a form no reader asks
/// about), or (Linux) 4194305. On Windows no number that could be another process's is
/// written: only forms both readers refuse, and the live process's own.
fn pid_forms(scene: &mut Scene) {
    scene.live("live");
    let mut forms: Vec<(&str, String)> = vec![
        ("pid 0", "0".into()),
        ("pid -1", "-1".into()),
        ("pid -4194304", "-4194304".into()),
        ("pid true", "true".into()),
        ("pid false", "false".into()),
        ("pid null", "null".into()),
        ("pid as text", "\"<PID:live>\"".into()),
        ("pid with .0", "<PID:live>.0".into()),
        ("pid with .9", "<PID:live>.9".into()),
        ("pid 4.2e3", "4.2e3".into()),
        ("pid absent", "<absent>".into()),
        ("pid []", "[]".into()),
        ("pid {}", "{}".into()),
        ("pid 4294967296", "4294967296".into()),
        ("pid 99999999999999999999", "99999999999999999999".into()),
        ("pid of the live process", "<PID:live>".into()),
    ];
    if cfg!(target_os = "linux") {
        forms.push(("pid 2147483648", "2147483648".into()));
        forms.push(("pid 4194305", "4194305".into()));
        scene.simulate(NO_PROCESS, "no-such-process");
    }
    for (n, (label, pid)) in forms.iter().enumerate() {
        let label = format!("\"{label}\"");
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", pid.as_str()),
                ("started", "\"<NOW>\""),
            ],
        );
    }
}

fn started_forms(scene: &mut Scene) {
    scene.live("live");
    for (n, (label, started)) in [
        ("started after the process", "\"<NOW>\""),
        ("started absent", "<absent>"),
        ("started a number", "1767236645"),
        ("started not a time", "\"not a time\""),
        ("started a time to come", "\"2999-01-01T00:00:00+00:00\""),
    ]
    .iter()
    .enumerate()
    {
        let label = format!("\"{label}\"");
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", "<PID:live>"),
                ("started", started),
            ],
        );
    }
}

fn nested(scene: &mut Scene) {
    scene.live("live");
    scene.world.project("home/projects/alpha/sub");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"in alpha\""),
            ("pid", "<PID:live>"),
            ("started", "\"<NOW>\""),
        ],
    );
    scene.seed(
        "runs",
        2,
        &[
            ("cwd", "\"<ROOTJSON>/home/projects/alpha/sub\""),
            ("label", "\"in alpha/sub\""),
            ("pid", "<PID:live>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn exited_259(scene: &mut Scene) {
    scene.ended("ended", 259);
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"its supervisor ended with 259\""),
            ("pid", "<PID:ended>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn a_terminated_child(scene: &mut Scene) {
    scene.terminated("terminated");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"its supervisor terminated\""),
            ("pid", "<PID:terminated>"),
            ("started", "\"<NOW>\""),
        ],
    );
}

fn three_children(scene: &mut Scene) {
    scene.live("live");
    scene.ended("ended", 0);
    scene.ended("ended-259", 259);
    for (n, role) in ["live", "ended", "ended-259"].iter().enumerate() {
        let label = format!("\"{role}\"");
        let pid = format!("<PID:{role}>");
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", pid.as_str()),
                ("started", "\"<NOW>\""),
            ],
        );
    }
}

fn python_permission_denied(scene: &mut Scene) {
    scene.simulate(NO_PROCESS + 1, "not-permitted");
    scene.seed(
        "runs",
        1,
        &[
            ("label", "\"another user's process has the number\""),
            ("pid", "4194306"),
        ],
    );
}

fn python_indeterminate(scene: &mut Scene) {
    scene.simulate(NO_PROCESS + 2, "invalid");
    scene.seed(
        "runs",
        1,
        &[("label", "\"the system cannot say\""), ("pid", "4194307")],
    );
}

fn future_linux(scene: &mut Scene) {
    scene.live("live");
    let other_boot = LINUX_MEMBER.replace("<BOOT>", OTHER_BOOT);
    let plus_one = LINUX_MEMBER.replace("<START:live>", "<START+1:live>");
    // Another system's member, with a creation time of its own (constructed).
    let windows = WINDOWS_MEMBER.replace("<START:live>", "133990000000000000");
    let windows = windows.as_str();
    for (n, (label, member)) in [
        ("its identity", LINUX_MEMBER),
        ("another start", plus_one.as_str()),
        ("another boot", other_boot.as_str()),
        ("another system's", windows),
    ]
    .iter()
    .enumerate()
    {
        let label = format!("\"{label}\"");
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", "<PID:live>"),
                ("started", "\"<NOW>\""),
                ("supervisor", member),
            ],
        );
    }
}

fn future_linux_ended(scene: &mut Scene) {
    scene.zombie("zombie");
    scene.thread_left("leader");
    for (n, role) in ["zombie", "leader"].iter().enumerate() {
        let label = format!("\"its identity: {role}\"");
        let pid = format!("<PID:{role}>");
        let member = LINUX_MEMBER.replace("<START:live>", &format!("<START:{role}>"));
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", pid.as_str()),
                ("started", "\"<NOW>\""),
                ("supervisor", member.as_str()),
            ],
        );
    }
}

fn future_windows(scene: &mut Scene) {
    scene.live("live");
    scene.ended("ended", 0);
    scene.ended("ended-259", 259);
    // Another system's member, with a boot and a start of its own (constructed).
    let linux = LINUX_MEMBER
        .replace("<BOOT>", OTHER_BOOT)
        .replace("<START:live>", "123456");
    let plus_one = WINDOWS_MEMBER.replace("<START:live>", "<START+1:live>");
    let ended = WINDOWS_MEMBER.replace("<START:live>", "<START:ended>");
    let ended_259 = WINDOWS_MEMBER.replace("<START:live>", "<START:ended-259>");
    for (n, (label, pid, member)) in [
        ("its identity", "<PID:live>", WINDOWS_MEMBER),
        ("another start", "<PID:live>", plus_one.as_str()),
        ("another system's", "<PID:live>", linux.as_str()),
        ("its identity: ended", "<PID:ended>", ended.as_str()),
        (
            "its identity: ended with 259",
            "<PID:ended-259>",
            ended_259.as_str(),
        ),
    ]
    .iter()
    .enumerate()
    {
        let label = format!("\"{label}\"");
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", pid),
                ("started", "\"<NOW>\""),
                ("supervisor", member),
            ],
        );
    }
}

/// The malformed members, each on a record naming the test's live process.
fn malformed_members() -> Vec<(&'static str, String)> {
    let member = this_systems_member();
    let system = if cfg!(windows) { "windows" } else { "linux" };
    let mut forms: Vec<(&'static str, String)> = vec![
        (
            "system another name",
            member.replace(&format!("\"{system}\""), "\"plan9\""),
        ),
        (
            "system in capitals",
            member.replace(
                &format!("\"{system}\""),
                &format!("\"{}\"", system.to_uppercase()),
            ),
        ),
        (
            "system missing",
            member.replace(&format!("\"system\": \"{system}\",\n    "), ""),
        ),
        (
            "system a number",
            member.replace(&format!("\"{system}\""), "7"),
        ),
        (
            "start missing",
            member.replace(",\n    \"start\": <START:live>", ""),
        ),
        (
            "start as text",
            member.replace("<START:live>", "\"<START:live>\""),
        ),
        ("start negative", member.replace("<START:live>", "-1")),
        (
            "start beyond 64 bits",
            member.replace("<START:live>", "18446744073709551616"),
        ),
        (
            "start a fraction",
            member.replace("<START:live>", "<START:live>.5"),
        ),
        (
            "start beyond a float",
            member.replace("<START:live>", "1e400"),
        ),
        (
            "an extra member",
            member.replace("\n  }", ",\n    \"note\": \"x\"\n  }"),
        ),
        ("not an object: text", format!("\"{system}\"")),
        ("not an object: a list", "[]".to_string()),
        ("not an object: null", "null".to_string()),
        ("an empty object", "{}".to_string()),
    ];
    if cfg!(windows) {
        forms.push((
            "a boot on windows",
            member.replace(
                "\"start\"",
                &format!("\"boot\": \"{OTHER_BOOT}\",\n    \"start\""),
            ),
        ));
    } else {
        forms.push((
            "boot missing",
            member.replace("\n    \"boot\": \"<BOOT>\",", ""),
        ));
        forms.push(("boot a number", member.replace("\"<BOOT>\"", "12345")));
    }
    forms
}

fn future_malformed(scene: &mut Scene) {
    scene.live("live");
    for (n, (label, member)) in malformed_members().iter().enumerate() {
        let label = format!("\"{label}\"");
        scene.seed(
            "runs",
            n as u32 + 1,
            &[
                ("label", label.as_str()),
                ("pid", "<PID:live>"),
                ("started", "\"<NOW>\""),
                ("supervisor", member),
            ],
        );
    }
}

fn future_matching(scene: &mut Scene) {
    scene.live("live");
    let member = if cfg!(windows) {
        "{\n    \"system\": \"windows\",\n    \"start\": 4242424242\n  }".to_string()
    } else {
        format!(
            "{{\n    \"system\": \"linux\",\n    \"boot\": \"{OTHER_BOOT}\",\n    \"start\": 4242424242\n  }}"
        )
    };
    let mut first = vec![("label", "\"no member\""), ("pid", "<PID:live>")];
    first.extend_from_slice(FINISHED);
    scene.seed("runs", 1, &first);
    scene.log(1, "built\n");
    let mut second = vec![("label", "\"with the member\""), ("pid", "<PID:live>")];
    second.extend_from_slice(FINISHED);
    second.push(("supervisor", member.as_str()));
    scene.seed("runs", 2, &second);
    scene.log(2, "built again\n");
}

fn future_bench(scene: &mut Scene) {
    scene.live("live");
    let member = this_systems_member();
    scene.seed(
        "bench",
        1,
        &[
            ("label", "\"a benchmark still running\""),
            ("pid", "<PID:live>"),
            ("supervisor", member),
        ],
    );
}

// --- the cases ----------------------------------------------------------------------------

const LIST: Read = Read::Ws(&["runs", "list"]);
const JSON: Read = Read::Ws(&["runs", "list", "--json"]);
const L4: &str = "L4, M2: a live pid without identity evidence is never `running`: `unverified` when its process started no later than the record's `started` (two seconds' slack), otherwise, or with no usable `started`, `unknown` (decided 2026-12-16, 1E) (the binary's `runs list`/`show`/`search`; in resume, an unverified one in the new `unverified` key, an unknown one in neither list)";

const CASES: &[Case] = &[
    // --- item 5: what the readers do today, actual -----------------------------------------
    case(
        "held-ws-runs-start",
        Kind::Actual,
        held_ws,
        &[
            LIST,
            Read::Ws(&["runs", "show", "latest"]),
            JSON,
            Read::Resume,
            Read::Table,
            Read::Release,
            LIST,
            Read::Ws(&["runs", "show", "latest"]),
            Read::Resume,
            Read::Table,
        ],
    )
    .note("a real supervisor: `ws runs start` of the dev build (0.1.18; it writes the record whichever binary reads) held running, its record read, then let go and read again. Its record carries no `supervisor` member: 0.1.18 writes none")
    .historical("held: the binary `running`; the Python's `running` list holds it. Finished: its exit code, nothing asked")
    .future("held: `unverified` (a record without the member, L4; a record the new binary writes carries the member and reads `running`). Finished: as now")
    .departs(L4),
    case(
        "a-live-process-not-a-supervisor",
        Kind::Actual,
        not_a_supervisor,
        &[
            LIST,
            Read::Ws(&["runs", "show", "20260103"]),
            JSON,
            Read::Resume,
            Read::Table,
            Read::Facts,
        ],
    )
    .note("a live process of the test's own that is no supervisor, named by running records (the number of a supervisor that is gone can be given to anything)")
    .records(&[
        "3 \"started after the process\": historical `running` (binary), running (Python); approved future `unverified` (there, and started no later than the record); DEPARTS",
        "2 \"started before the process\": historical `running`, running; approved future `unknown` (\"a process started after this record has its number\"); DEPARTS",
        "1 \"finished\": historical its exit code, nothing asked; approved future the same",
    ])
    .historical("the pid alone decides: a live number is running, whatever started it and whenever")
    .future("no `supervisor` member: the process's start against the record's `started`, two seconds' slack")
    .departs(L4),
    case(
        "a-number-no-process-can-have",
        Kind::Actual,
        no_process,
        &[LIST, Read::Ws(&["runs", "show", "latest"]), Read::Resume, Read::Table],
    )
    .on(On::Linux)
    .note("a supervisor that is gone with its record still `running`, as a number no Linux process can have: 4194305, above PID_MAX_LIMIT (4194304). The binary asks the system (kill(4194305, 0): ACTUAL); the Python's question is answered by the seam (SIMULATED: no such process), which passes only the test's own processes to the system")
    .historical("the binary `interrupted`; the Python not running")
    .future("`interrupted` (no process has the number: gone)"),
    case(
        "an-ended-child",
        Kind::Actual,
        an_ended_child,
        &[LIST, Read::Ws(&["runs", "show", "latest"]), Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Windows)
    .note("a supervisor that is gone: the test's own child, ended (exit 0) and waited for, its handle held so its number is not given on. The binary opens it and waits on it for no time (ACTUAL); the Python asks the system's own tasklist (ACTUAL: a read-only enumeration filtered by the number)")
    .historical("the binary `interrupted`; the Python not running")
    .future("`interrupted`"),
    case(
        "a-zombie",
        Kind::Actual,
        a_zombie,
        &[LIST, Read::Ws(&["runs", "show", "latest"]), Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Linux)
    .note("the test's own child, ended and not yet waited for: `Z`, Threads: 1. kill(pid, 0) finds a zombie")
    .historical("the binary `running`; the Python running (os.kill on the test's own process, ACTUAL)")
    .future("`interrupted`, this record (no member) and one with its identity alike: a zombie with no thread left has ended (decided 2026-12-16, 1F; with an identity: case future-linux-ended-or-a-thread-left)")
    .departs("decided 2026-12-16 (1F): both readers take a zombie for running; natively a `Z` with no live thread left is `interrupted`, its number still allocated or not; an inaccessible or inconsistent thread-group observation is `unknown`"),
    case(
        "a-leader-gone-a-thread-left",
        Kind::Actual,
        a_thread_left,
        &[LIST, Read::Ws(&["runs", "show", "latest"]), Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Linux)
    .note("records_workload.py's `zleader`: the process's first thread has ended and a second runs; /proc shows it `Z` with Threads: 2 (stage 2.5's thread-group lesson)")
    .historical("the binary `running`; the Python running (ACTUAL)")
    .future("this record (no member): `unverified`; with its identity: `running` (a thread left, the start unchanged)")
    .departs(L4),
    case(
        "a-name-with-spaces-and-parentheses",
        Kind::Actual,
        a_name_with_parentheses,
        &[LIST, Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Linux)
    .note("a process of the test's own named `w) (x y`: its /proc/<pid>/stat read after the last `)` (field 22, the start) and by a naive split on spaces (shifted by the name's spaces)")
    .historical("the binary `running`; the Python running: neither reads the stat line (the pid alone)")
    .future("this record (no member): `unverified`; a native reader reads field 22 after the last `)`")
    .departs(L4),
    case(
        "another-hosts-record",
        Kind::Actual,
        another_host,
        &[LIST, Read::Ws(&["runs", "show", "latest"]), Read::Resume, Read::Table],
    )
    .note("a running record of another host's naming a live process of the test's own")
    .historical("the binary `interrupted`, the Python not running: nothing is asked")
    .future("as now: another host's record is not asked about (`interrupted`)"),
    case("pid-forms", Kind::Actual, pid_forms, &[LIST, Read::Resume, Read::Table])
        .note("one running record a form of `pid`, each labelled with its form, naming the test's live process or nothing. The binary's pid_of and the Python's refuse every form but a positive integer in range; Linux 4194305 is asked of the system by the binary (ACTUAL: ESRCH) and answered by the seam for the Python (SIMULATED)")
        .historical("a refused form: `interrupted` (binary) and not running (Python), nothing asked; the live process's own number: `running`, running")
        .future("the live process's own number: `unverified` (DEPARTS, L4); 4194305 (a valid number no process has): `interrupted`; a refused form: `unknown`, with no question asked (decided 2026-12-16, 1A)")
        .departs("L4, and decided 2026-12-16 (1A): a malformed or absent legacy pid does not establish that the supervisor ended: `unknown`, not `interrupted` (the binary's answer today, and in the 14 accepted `pid-*` cases, whose expectations change without their fixtures being rewritten); validation stays strict (a positive JSON integer the system can hold, nothing coerced) and no question is asked of the system"),
    case(
        "started-missing-or-malformed",
        Kind::Actual,
        started_forms,
        &[LIST, JSON, Read::Resume, Read::Table],
    )
    .note("running records naming the test's live process, `started` absent, a number, text that is no time, a time to come, and (control) a time after the process")
    .historical("all `running` (binary) and running (Python): neither reads `started` to decide; resume's `opened` takes the newest related record's `started` when it is text")
    .records(&[
        "1 \"started after the process\": approved future `unverified`; DEPARTS (L4)",
        "2 \"started absent\": approved future `unknown` (nothing to compare the start with: indeterminate); DEPARTS",
        "3 \"started a number\": approved future `unknown` (malformed); DEPARTS",
        "4 \"started not a time\": approved future `unknown` (malformed); DEPARTS",
        "5 \"started a time to come\": approved future `unverified` (the process started before it); DEPARTS (L4)",
    ])
    .future("the legacy comparison (E): the process's start against `started`, two seconds' slack")
    .departs("L4, and decided 2026-12-16 (1B): a legacy record whose pid is alive and whose `started` is absent, malformed or cannot be parsed (chrono) is `unknown`; no time is guessed from the id, the file system or anything else"),
    case(
        "one-record-asked-once-per-project",
        Kind::Actual,
        nested,
        &[LIST, Read::Resume],
    )
    .note("a record in a project nested in another (alpha/sub in alpha) is related to both: the Python's resume asks about its pid once for each row (two questions: on Linux the os.kill lines below; on Windows the system's tasklist is asked twice, which nothing here records); the binary asks once per record a command shows (`status`, by its source: what_is_not_observed_is_read_from_the_sources). A process ending between two questions is not staged")
    .historical("`running` for both records; the Python's two rows each list the nested record")
    .future("`unverified` for both (no member); one question per record and command natively")
    .departs(L4),
    case(
        "a-child-that-exited-259",
        Kind::Actual,
        exited_259,
        &[LIST, Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Windows)
    .note("the test's own child ended with status 259 (STILL_ACTIVE) and waited for, its handle held: GetExitCodeProcess says 259, the wait is signalled")
    .historical("the binary `interrupted` (it waits on the process; the exit code is not read); the Python as the system's tasklist answers (ACTUAL)")
    .future("`interrupted`"),
    case(
        "a-terminated-child",
        Kind::Actual,
        a_terminated_child,
        &[LIST, Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Windows)
    .note("the test's own child terminated by the test through its handle (TerminateProcess, exit code 1) before any record named it, and waited for, its handle held")
    .historical("the binary `interrupted`; the Python as the system's tasklist answers (ACTUAL)")
    .future("`interrupted`"),
    case(
        "three-children-side-by-side",
        Kind::Actual,
        three_children,
        &[LIST, Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Windows)
    .note("three children of the test's own, handles held: running, ended (0) and ended (259). The binary opens each; the Python asks the system's own tasklist about each (both ACTUAL)")
    .records(&[
        "3 \"ended-259\": historical `interrupted` (binary); approved future `interrupted`; the same",
        "2 \"ended\": historical `interrupted` (binary); approved future `interrupted`; the same",
        "1 \"live\": historical `running` (binary); approved future `unverified` (no member); DEPARTS (L4)",
    ])
    .historical("the binary by the process (open and a wait for no time); the Python as the system's tasklist lists the number")
    .future("the Python's reader goes with 2.6b; natively as the binary's records say, `unverified` for the live one")
    .departs(L4),
    // --- item 5: what the readers do today, simulated --------------------------------------
    case(
        "python-permission-denied",
        Kind::Simulated,
        python_permission_denied,
        &[Read::Resume, Read::Table],
    )
    .on(On::Linux)
    .note("os.kill answers EPERM (a process of another user has the number), given by the seam for 4194306. The binary, by its source (live.rs `os::ask`; not observed: no process of another user is the test's to ask about): EPERM is `Live::There`, shown `running`; on Windows ERROR_ACCESS_DENIED is `There` too. Not observable for the Python on Windows (its tasklist lists every user's processes; a refusal cannot be given to it without changing the program it starts)")
    .historical("the Python running (PermissionError is taken as running); the binary `running` (by its source)")
    .future("`unknown` (L5, M2: permission denied is unknown)")
    .departs("L5, M2: permission denied is `unknown`, never running"),
    case(
        "python-indeterminate",
        Kind::Simulated,
        python_indeterminate,
        &[Read::Resume, Read::Table],
    )
    .on(On::Linux)
    .note("os.kill fails otherwise (EINVAL), given by the seam for 4194307. The binary, by its source (not observed): any other error is `Live::Unknown`, shown `unknown`. Not observable for the Python on Windows (a failing tasklist is not running, by its source: `core.run` returns the failure and no row is found)")
    .historical("the Python's history.running raises it: `ws resume` ends in a traceback; the binary `unknown` (by its source)")
    .future("`unknown`; resume shows the row without it and says so on stderr (L9: never a traceback)")
    .departs("L5, L9, M2, M3: an indeterminate answer is `unknown`, and resume never ends in a traceback"),
    // --- item 6: the approved member, constructed -------------------------------------------
    case(
        "future-linux-identity",
        Kind::Constructed,
        future_linux,
        &[
            LIST,
            JSON,
            Read::Ws(&["runs", "show", "20260101"]),
            Read::Ws(&["runs", "search", "supervisor"]),
            Read::Resume,
            Read::Table,
            Read::Facts,
        ],
    )
    .on(On::Linux)
    .note("records naming the test's live process, each with a Linux `supervisor` member: its own boot and start, the start plus one, another boot, and a Windows member")
    .records(&[
        "1 \"its identity\": historical `running`, running; approved future `running` (verified); the same",
        "2 \"another start\": historical `running`, running; approved future `interrupted` (gone); DEPARTS",
        "3 \"another boot\": historical `running`, running; approved future `interrupted` (gone); DEPARTS",
        "4 \"another system's\": historical `running`, running; approved future `unknown` (another system's member, nothing asked); DEPARTS",
    ])
    .historical("every reader ignores the member and decides by the pid; `list --json` shows the member whole; nothing is rewritten")
    .future("by the member (E): boot and start read from /proc and compared")
    .departs("L3, M2: an identity-bearing record is decided by its identity, never by its pid alone"),
    case(
        "future-linux-ended-or-a-thread-left",
        Kind::Constructed,
        future_linux_ended,
        &[LIST, JSON, Read::Resume, Read::Table, Read::Facts],
    )
    .on(On::Linux)
    .note("a zombie of the test's own (`Z`, Threads: 1) and a process whose first thread ended (`Z`, Threads: 2), each named with its own boot and start")
    .records(&[
        "1 \"its identity: zombie\": historical `running`, running; approved future `interrupted` (`Z` and no thread left); DEPARTS",
        "2 \"its identity: leader\": historical `running`, running; approved future `running` (a thread left, the start read again unchanged); the same",
    ])
    .historical("the pid alone: both running")
    .future("a `Z` process has ended only when no thread of it is left (`Threads:` at most 1); one with threads left has its start read again, unchanged")
    .departs("L3, M2: identity and thread count, not the pid alone"),
    case(
        "future-windows-identity",
        Kind::Constructed,
        future_windows,
        &[
            LIST,
            JSON,
            Read::Ws(&["runs", "show", "20260101"]),
            Read::Ws(&["runs", "search", "supervisor"]),
            Read::Resume,
            Read::Table,
            Read::Facts,
        ],
    )
    .on(On::Windows)
    .note("records each with a Windows `supervisor` member: the live child's creation time, that plus one, a Linux member, and the ended children's own (exit 0 and exit 259, handles held)")
    .records(&[
        "1 \"its identity\": historical `running`, running; approved future `running`; the same",
        "2 \"another start\": historical `running`, running; approved future `interrupted`; DEPARTS",
        "3 \"another system's\": historical `running`, running; approved future `unknown`; DEPARTS",
        "4 \"its identity: ended\": historical `interrupted`, not running; approved future `interrupted`; the same",
        "5 \"its identity: ended with 259\": historical `interrupted`, not running; approved future `interrupted`; the same",
    ])
    .historical("every reader ignores the member and decides by the pid")
    .future("by the member (E): the creation time through one handle, and whether it has ended")
    .departs("L3, M2: an identity-bearing record is decided by its identity"),
    case(
        "future-malformed-members",
        Kind::Constructed,
        future_malformed,
        &[LIST, JSON, Read::Ws(&["runs", "show", "20260101"]), Read::Resume, Read::Table],
    )
    .note("records naming the test's live process, each with a malformed `supervisor` member (its label says how)")
    .historical("the pid alone: `running` and running for every record the reader can read. The binary passes over the record whose start is `1e400` (its reader refuses a number beyond a float, saying so on stderr): it is not listed, and not rewritten; the Python reads it (`inf`) and says running")
    .future("`unknown` for every one, nothing asked (M2); the record with `1e400` is malformed too")
    .departs("M2, decided 2026-12-16 (1C, 1D): the supervisor object is validated strictly: a member unexpected, duplicated, missing, malformed or unsupported (\"an extra member\" included) makes the identity `unknown`, never a fall back to the pid alone; unknown top-level members of the record stay kept. A record holding a number beyond what can be carried (`1e400`) keeps today's unreadable-record handling: its bytes kept, a short line said, passed over in listings, an explicit request for it refused; the general record parser is not changed for it"),
    case(
        "future-member-and-matching",
        Kind::Constructed,
        future_matching,
        &[
            Read::Ws(&["runs", "list", "supervisor"]),
            Read::Ws(&["runs", "list", "4242424242"]),
            Read::Ws(&["runs", "list", "system"]),
            Read::Ws(&["runs", "list", "--json", "supervisor"]),
            Read::Ws(&["runs", "list", "job"]),
            Read::Ws(&["runs", "search", "supervisor"]),
            Read::Ws(&["runs", "show", "20260102"]),
        ],
    )
    .note("two finished records (nothing is asked), one with a `supervisor` member; what `runs list <words>` and `runs search` match. `runs search` reads the logs only")
    .historical("`runs list supervisor`, `list 4242424242` and `list system` match the record with the member (its text is in what is matched); `search` matches nothing of it; `show` shows no identity")
    .future("L7, M2: the member is left out of what `runs list <words>` and `search` match; `list --json` shows it whole; `show` and `search` unchanged")
    .departs("L7, M2: the identity is left out of ordinary text matching (here: the record with the member is matched by its member's text)"),
    case(
        "future-bench-record-not-asked",
        Kind::Constructed,
        future_bench,
        &[
            Read::Ws(&["bench", "list"]),
            Read::Ws(&["bench", "list", "--json"]),
            Read::Resume,
            Read::Table,
        ],
    )
    .note("a benchmark record saying `running`, naming the test's live process and carrying a `supervisor` member (constructed: no program writes either in a benchmark record)")
    .historical("`bench list` shows no liveness (nothing is asked: bench.rs has no question, by its source); the Python reads no benchmark record")
    .future("unchanged: benchmark records are not asked about (E, M2)"),
];

// --- what the dev build is held to ---------------------------------------------------------

use Native::{Stdout, Word, Written};

const NO_MATCH: &str = "No recorded runs match.\n";

/// Plan E's `pid-forms` (its records' numbers by `pid_forms`): every form that is no pid
/// `unknown` (Q.1A), the live process's own `unverified` (Q.1E), and on Linux 4194305, a
/// valid number no process has, `interrupted`.
const PID_FORMS: &[Native] = &[
    Word(1, "unknown"),
    Word(2, "unknown"),
    Word(3, "unknown"),
    Word(4, "unknown"),
    Word(5, "unknown"),
    Word(6, "unknown"),
    Word(7, "unknown"),
    Word(8, "unknown"),
    Word(9, "unknown"),
    Word(10, "unknown"),
    Word(11, "unknown"),
    Word(12, "unknown"),
    Word(13, "unknown"),
    Word(14, "unknown"),
    Word(15, "unknown"),
    Word(16, "unverified"),
    // Linux's own: 2147483648 (beyond a `pid_t`) and 4194305.
    Word(17, "unknown"),
    Word(18, "interrupted"),
];

/// `future-malformed-members` (by `malformed_members`): every one `unknown`, `null` (14)
/// included (Q.1C, Q.2); the one holding `1e400` (10) is passed over unread, as it was
/// (Q.1D), and has no word.
const MALFORMED: &[Native] = &[
    Word(1, "unknown"),
    Word(2, "unknown"),
    Word(3, "unknown"),
    Word(4, "unknown"),
    Word(5, "unknown"),
    Word(6, "unknown"),
    Word(7, "unknown"),
    Word(8, "unknown"),
    Word(9, "unknown"),
    Word(11, "unknown"),
    Word(12, "unknown"),
    Word(13, "unknown"),
    Word(14, "unknown"),
    Word(15, "unknown"),
    Word(16, "unknown"),
    // Linux's own: "boot a number".
    Word(17, "unknown"),
];

/// What the dev build (0.1.19) shows of each case where its record (0.1.18's) shows
/// otherwise, and the word it computes for every running record the binary shows: the
/// approved classification (plan E and M2, as the owner decided it in Q.1), case by case and
/// record by record. A case not named here is refused.
fn native(case: &Case) -> &'static [Native] {
    let linux = cfg!(target_os = "linux");
    match case.name {
        // Its record is the new binary's, with the member: verified, then finished.
        "held-ws-runs-start" => &[Written("running")],
        // 3 started no later than its record; 2's record predates the process (Q.1E).
        "a-live-process-not-a-supervisor" => &[Word(3, "unverified"), Word(2, "unknown")],
        "a-number-no-process-can-have" => &[Word(1, "interrupted")],
        "an-ended-child" => &[Word(1, "interrupted")],
        // `Z` and no thread left: ended (Q.1F).
        "a-zombie" => &[Word(1, "interrupted")],
        // `Z` with a thread left: the legacy comparison (Q.1F, Q.1E).
        "a-leader-gone-a-thread-left" => &[Word(1, "unverified")],
        "a-name-with-spaces-and-parentheses" => &[Word(1, "unverified")],
        "another-hosts-record" => &[Word(1, "interrupted")],
        "pid-forms" if linux => PID_FORMS,
        "pid-forms" => &PID_FORMS[..16],
        // After the process, absent, a number, not a time, a time to come (Q.1B, Q.1E).
        "started-missing-or-malformed" => &[
            Word(1, "unverified"),
            Word(2, "unknown"),
            Word(3, "unknown"),
            Word(4, "unknown"),
            Word(5, "unverified"),
        ],
        "one-record-asked-once-per-project" => &[Word(1, "unverified"), Word(2, "unverified")],
        "a-child-that-exited-259" => &[Word(1, "interrupted")],
        "a-terminated-child" => &[Word(1, "interrupted")],
        "three-children-side-by-side" => &[
            Word(1, "unverified"),
            Word(2, "interrupted"),
            Word(3, "interrupted"),
        ],
        // The Python alone.
        "python-permission-denied" | "python-indeterminate" => &[],
        // Its identity; its start plus one; another boot; a Windows member.
        "future-linux-identity" => &[
            Word(1, "running"),
            Word(2, "interrupted"),
            Word(3, "interrupted"),
            Word(4, "unknown"),
        ],
        // A zombie with no thread left; a leader with a thread left, its start unchanged.
        "future-linux-ended-or-a-thread-left" => &[Word(1, "interrupted"), Word(2, "running")],
        // Its identity; plus one; a Linux member; ended; ended with 259.
        "future-windows-identity" => &[
            Word(1, "running"),
            Word(2, "interrupted"),
            Word(3, "unknown"),
            Word(4, "interrupted"),
            Word(5, "interrupted"),
        ],
        "future-malformed-members" if linux => MALFORMED,
        "future-malformed-members" => &MALFORMED[..15],
        // L7: the member is not what `list <words>` matches; `--json` shows records whole.
        "future-member-and-matching" => &[
            Stdout(&["runs", "list", "supervisor"], NO_MATCH),
            Stdout(&["runs", "list", "4242424242"], NO_MATCH),
            Stdout(&["runs", "list", "system"], NO_MATCH),
            Stdout(&["runs", "list", "--json", "supervisor"], "[]\n"),
        ],
        "future-bench-record-not-asked" => &[],
        other => panic!("{other}: the dev build's expectation is not written"),
    }
}

/// The words a reader computes for a record that says it is running.
const COMPUTED: [&str; 4] = ["running", "unverified", "unknown", "interrupted"];

/// A line of the binary's that shows a word computed for a record: a `runs list` row
/// (`<id><TAB><word, 11 wide> `; the tab written `\t` where a stream is shown as bytes) or a
/// `runs show` head (`<id>  exit=<word>  `).
struct ComputedLine<'a> {
    /// The record's id.
    id: &'a str,
    /// The line before the word, and after it.
    before: &'a str,
    after: &'a str,
    /// Whether the word is right-aligned in eleven columns (a row), or as it is (a head).
    column: bool,
}

impl ComputedLine<'_> {
    /// The line with `to` in the word's place.
    fn with(&self, to: &str) -> String {
        if self.column {
            format!("{}{to:>11}{}", self.before, self.after)
        } else {
            format!("{}{to}{}", self.before, self.after)
        }
    }
}

fn computed_word(line: &str) -> Option<ComputedLine<'_>> {
    let record = |id: &str| seeded_id(id) || (id.starts_with("<id ") && id.ends_with('>'));
    for tab in ["\t", "\\t"] {
        if let Some((id, rest)) = line.split_once(tab)
            && record(id)
            && rest.len() > 11
            && rest.is_char_boundary(11)
            && rest.as_bytes()[11] == b' '
            && COMPUTED.contains(&rest[..11].trim_start())
        {
            let at = id.len() + tab.len();
            return Some(ComputedLine {
                id,
                before: &line[..at],
                after: &line[at + 11..],
                column: true,
            });
        }
    }
    let (id, rest) = line.split_once("  exit=")?;
    let (word, _) = rest.split_once("  ")?;
    if !record(id) || !COMPUTED.contains(&word) {
        return None;
    }
    let at = id.len() + "  exit=".len();
    Some(ComputedLine {
        id,
        before: &line[..at],
        after: &line[at + word.len()..],
        column: false,
    })
}

/// `kept` (a case's record, 0.1.18's) as the dev build is to show it: in the binary's
/// sections every word computed for a running record replaced by the one `native` decides
/// for that record, and each `Stdout` put in place of what the record shows. A word computed
/// for a record the case does not decide, or a decision the record gives no place to, is an
/// error: every one is asserted, none vacuously.
fn native_expected(case: &Case, kept: &str) -> Result<String, String> {
    let decided = native(case);
    let mut used = vec![0usize; decided.len()];
    let mut out = String::new();
    let mut binary = false;
    for line in kept.split_inclusive('\n') {
        if line.starts_with("=== ") {
            binary = line.starts_with("=== ws \"");
        }
        let Some(shown) = binary.then(|| computed_word(line)).flatten() else {
            out.push_str(line);
            continue;
        };
        let found = decided.iter().position(|native| match native {
            Word(n, _) => shown.id == id(*n),
            Written(_) => shown.id == "<id 1>",
            Stdout(..) => false,
        });
        let Some(at) = found else {
            return Err(format!(
                "{}: the record shows a word computed for {}, and the case does not decide \
                 the dev build's ({line:?})",
                case.name, shown.id
            ));
        };
        used[at] += 1;
        let (Word(_, to) | Written(to)) = decided[at] else {
            unreachable!()
        };
        out.push_str(&shown.with(to));
    }
    for (at, native) in decided.iter().enumerate() {
        let Stdout(words, text) = native else {
            continue;
        };
        let heading = format!(
            "=== {} (the binary: what it asks the system is ACTUAL)\n",
            shown_words(words)
        );
        let Some(start) = out
            .find(&heading)
            .filter(|_| out.matches(&heading).count() == 1)
        else {
            return Err(format!("{}: no one section {heading:?}", case.name));
        };
        let section = start + heading.len();
        let end = out[section..]
            .find("\n=== ")
            .map_or(out.len(), |end| section + end + 1);
        let Some(body) = out[section..end]
            .find("--- stdout\n")
            .map(|at| section + at + 11)
        else {
            return Err(format!("{}: {heading:?} shows no stdout", case.name));
        };
        let body_end = out[body..end]
            .find("\n--- ")
            .map_or(end, |at| body + at + 1);
        let bytes = if cfg!(windows) {
            text.replace('\n', "\r\n")
        } else {
            text.to_string()
        };
        out.replace_range(body..body_end, &whole(bytes.as_bytes()));
        used[at] += 1;
    }
    if let Some(at) = used.iter().position(|n| *n == 0) {
        return Err(format!(
            "{}: the record gives no place to what is decided ({})",
            case.name,
            match decided[at] {
                Word(n, word) => format!("record {n} {word}"),
                Written(word) => format!("<id 1> {word}"),
                Stdout(words, _) => shown_words(words),
            }
        ));
    }
    Ok(out)
}

// --- the Python, through the seam ----------------------------------------------------------

/// The Python with `os.kill` default-deny, then its own entry point (or, `table`, its
/// `history.running` of each record). Arguments: the directory holding `wslib`, the seam's
/// table (`pid<TAB>answer<TAB>token` a line: `test-owned`, or an answer to simulate), the
/// log it appends to, then `table` or `ws` and the command's words. Nothing else of the
/// Python is changed (on Windows its `tasklist` is the system's).
const SEAM: &str = r#"import errno, os, subprocess, sys
folder, table, log, mode = sys.argv[1:5]
WINDOWS = os.name == 'nt'
entries = {}
with open(table, encoding='utf-8') as fh:
    for line in fh:
        if line.strip():
            pid, answer, token = line.rstrip('\n').split('\t')
            entries[int(pid)] = (answer, token)
def said(text):
    with open(log, 'a', encoding='utf-8', newline='\n') as fh:
        fh.write(text + '\n')
def refuse(asked):
    said('%s: REFUSED by the seam: not a question about a process of the test\'s own or a number it answers for; the system was not asked' % asked)
    sys.stderr.write('identity seam: %s refused\n' % asked)
    sys.stderr.flush()
    os._exit(86)
real = os.kill
def kill(pid, sig):
    # (On Windows `os.kill` ends a process: it is never passed to the system there.)
    entry = entries.get(pid) if type(pid) is int and int(sig) == 0 and not WINDOWS else None
    if entry is None:
        refuse('os.kill(%r, %r)' % (pid, sig))
    answer, token = entry
    if answer == 'test-owned':
        try:
            real(pid, sig)
        except OSError as error:
            said('os.kill(%s, %r): ACTUAL, asked of the system about a process of the test\'s own: %s' % (token, sig, errno.errorcode.get(error.errno, error.errno)))
            raise
        said('os.kill(%s, %r): ACTUAL, asked of the system about a process of the test\'s own: success' % (token, sig))
        return None
    said('os.kill(%s, %r): SIMULATED, the seam answered %s; the system was not asked' % (token, sig, answer))
    if answer == 'success':
        return None
    code = {'no-such-process': errno.ESRCH, 'not-permitted': errno.EPERM, 'invalid': errno.EINVAL}[answer]
    raise OSError(code, os.strerror(code))
os.kill = kill
sys.path.insert(0, folder)
sys.argv[0] = os.path.join(folder, 'ws.py')
from wslib import core
system_run = core.run
def run(argv, *args, **kwargs):
    # Windows' question (`history.running`): the system's own tasklist, which no stand-in on
    # PATH can answer; only about a process of the test's own.
    if not argv or argv[0] != 'tasklist':
        return system_run(argv, *args, **kwargs)
    asked = ' '.join(argv)
    found = argv[2][len('PID eq '):] if len(argv) > 2 and argv[2].startswith('PID eq ') else ''
    entry = entries.get(int(found)) if found.isdigit() else None
    if entry is None or entry[0] != 'test-owned':
        refuse(asked)
    said('%s: ACTUAL, asked of the system about a process of the test\'s own' % asked.replace('PID eq ' + found, 'PID eq ' + entry[1]))
    return system_run(argv, *args, **kwargs)
core.run = run
if mode == 'table':
    from wslib import history
    for record in history.records('runs'):
        try:
            answer = 'running' if history.running(record) else 'not running'
        except Exception as error:
            answer = 'raised %s: %s' % (type(error).__name__, error)
        print('%s  label %r  pid_of: %s  running: %s' % (record.get('id'), record.get('label'), 'None' if history.pid_of(record) is None else 'a pid', answer))
    sys.exit(0)
from wslib import cli
sys.exit(cli.main(sys.argv[5:]))
"#;

/// The Python in `scene`'s world through the seam: `ws <words>` (mode `ws`) or the table.
fn python_command(scene: &Scene, mode: &str, words: &[&str]) -> Command {
    let facts = facts().expect("a Python");
    let world = &scene.world;
    // The world's environment and directory for the Python, as `ws resume` is given them.
    let built = world.python_command(&facts.python, "zsh", &["resume", "--json"]);
    let mut command = Command::new(&facts.python);
    command
        .args(["-B", "-c", SEAM])
        .arg(world.ws_py().parent().unwrap())
        .arg(world.root.join("work").join("seam.table"))
        .arg(world.root.join("work").join("seam.log"))
        .arg(mode)
        .args(words);
    if let Some(dir) = built.get_current_dir() {
        command.current_dir(dir);
    }
    for (name, value) in built.get_envs() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    // A workspace command: refused unless the world reaches nothing of the machine's.
    command.env("WS_TEST_WORKSPACE", "1");
    not_inherited(&mut command);
    world.refuse_unless_isolated(&command);
    refuse_a_program_found_before_path(&facts.python);
    command
}

/// What a reader must not get from whoever runs the tests: the terminal's width and height
/// and herdr-core's variables (any a case sets itself stays).
fn not_inherited(command: &mut Command) {
    command.env_remove("COLUMNS").env_remove("LINES");
    let set: Vec<std::ffi::OsString> = command
        .get_envs()
        .filter(|(_, value)| value.is_some())
        .map(|(name, _)| name.to_os_string())
        .collect();
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("HC_")
            && !set.contains(&name)
        {
            command.env_remove(&name);
        }
    }
}

/// Windows: a program a reader can start (git, zoxide, and the rest `resume` or `runs start`
/// could reach) is looked for in the starting program's directory and the system's
/// directories before PATH: none of them may hold one.
#[cfg(windows)]
fn refuse_a_program_found_before_path(program: &Path) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for starter in [program, Path::new(worlds::WS)] {
        if let Some(parent) = starter.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        dirs.push(system.join("System32"));
        dirs.push(system.join("System"));
        dirs.push(system);
    }
    for dir in &dirs {
        for name in [
            "git",
            "zoxide",
            "fzf",
            "hc",
            "zellij",
            "pueue",
            "wezterm",
            "wt",
            "mise",
            "herdr-core",
        ] {
            let file = dir.join(format!("{name}.exe"));
            assert!(
                !file.is_file(),
                "{} would be started before the world's PATH is searched",
                file.display()
            );
        }
    }
}

#[cfg(not(windows))]
fn refuse_a_program_found_before_path(_: &Path) {}

// --- what the system says of the test's processes ----------------------------------------

/// A `/proc/<pid>/stat` line: the name as written between the first `(` and the last `)`,
/// the fields after the last `)` (field 3 onwards), and the whole line's words split on
/// spaces (a naive reader's fields).
#[cfg_attr(windows, allow(dead_code))]
struct Stat {
    comm: String,
    after: Vec<String>,
    naive: Vec<String>,
    state: String,
}

fn proc_stat(pid: u32) -> Option<Stat> {
    let line = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    let after: Vec<String> = line[close + 1..]
        .split_whitespace()
        .map(str::to_string)
        .collect();
    Some(Stat {
        comm: line[open + 1..close].to_string(),
        state: after.first()?.clone(),
        naive: line.split_whitespace().map(str::to_string).collect(),
        after,
    })
}

fn threads(pid: u32) -> Option<u32> {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("Threads:"))?
        .trim()
        .parse()
        .ok()
}

/// The names of `stat`'s fields 1 to 22 (proc(5)).
#[cfg(not(windows))]
const FIELDS: [&str; 22] = [
    "pid",
    "comm",
    "state",
    "ppid",
    "pgrp",
    "session",
    "tty_nr",
    "tpgid",
    "flags",
    "minflt",
    "cminflt",
    "majflt",
    "cmajflt",
    "utime",
    "stime",
    "cutime",
    "cstime",
    "priority",
    "nice",
    "num_threads",
    "itrealvalue",
    "starttime",
];

#[cfg(not(windows))]
fn linux_facts(scene: &Scene) -> String {
    // The name of a process the test did not name is its interpreter's file name (the
    // first 15 bytes), which is the machine's: said so, not shown.
    let interpreter: String = facts()
        .and_then(|facts| facts.python.file_name())
        .map(|name| name.to_string_lossy().chars().take(15).collect())
        .unwrap_or_default();
    let mut out = String::new();
    for owned in &scene.owned {
        let Some(stat) = proc_stat(owned.pid) else {
            out.push_str(&format!(
                "{}: /proc/<pid>/stat cannot be read\n",
                owned.role
            ));
            continue;
        };
        let start = stat.after.get(19).cloned().unwrap_or_default();
        let retained = owned.start.to_string();
        let name = if stat.comm == interpreter {
            "the interpreter's file name".to_string()
        } else {
            format!("{:?}", stat.comm)
        };
        out.push_str(&format!(
            "{}: /proc/<pid>/stat: the name between the first `(` and the last `)` is {name}; {} fields follow the last `)` ({} in all)\n",
            owned.role,
            stat.after.len(),
            stat.after.len() + 2
        ));
        // (A live process is caught running or sleeping as it happens to be at that instant:
        // only whether it is a zombie is shown as it is.)
        let state = match stat.state.as_str() {
            "R" | "S" | "D" => "R, S or D (live: running, sleeping or waiting at that instant)",
            other => other,
        };
        out.push_str(&format!("  state (field 3): {state}\n"));
        out.push_str(&format!(
            "  field 22 (starttime), read after the last `)`: {}\n",
            if start == retained {
                "the start the test read when it made the process"
            } else {
                "NOT the start the test read when it made the process"
            }
        ));
        let spaces = stat.comm.split_whitespace().count().saturating_sub(1);
        let naive = stat.naive.get(21).cloned().unwrap_or_default();
        if spaces == 0 {
            out.push_str(&format!(
                "  field 22 by a naive split of the line on spaces: {} (the name holds no space)\n",
                if naive == retained {
                    "the same"
                } else {
                    "ANOTHER value"
                }
            ));
        } else {
            let field = 22 - spaces;
            out.push_str(&format!(
                "  field 22 by a naive split of the line on spaces: {naive:?}, which is field {field} ({}), not the start: the name holds {spaces} space(s)\n",
                FIELDS[field - 1]
            ));
        }
        out.push_str(&format!(
            "  /proc/<pid>/status Threads: {}\n",
            threads(owned.pid).map_or("(cannot be read)".to_string(), |n| n.to_string())
        ));
    }
    out
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    pub const WAIT_OBJECT_0: u32 = 0;
    pub const WAIT_TIMEOUT: u32 = 0x102;
    pub const STILL_ACTIVE: u32 = 259;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    /// Creation and exit time (100 ns since 1601) through `handle`.
    pub fn times(handle: *mut c_void) -> Option<(u64, u64)> {
        let (mut creation, mut exit) = (FileTime::default(), FileTime::default());
        let (mut kernel, mut user) = (FileTime::default(), FileTime::default());
        // SAFETY: a handle the test holds, and four structures the call fills.
        let done =
            unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
        let both = |time: &FileTime| (u64::from(time.high) << 32) | u64::from(time.low);
        (done != 0).then(|| (both(&creation), both(&exit)))
    }

    pub fn own_creation() -> Option<u64> {
        // SAFETY: the pseudo-handle of this process, which needs no closing.
        times(unsafe { GetCurrentProcess() }).map(|(creation, _)| creation)
    }

    pub fn wait(handle: *mut c_void) -> u32 {
        // SAFETY: a handle the test holds, waited on for no time.
        unsafe { WaitForSingleObject(handle, 0) }
    }

    pub fn exit_code(handle: *mut c_void) -> Option<u32> {
        let mut code = 0u32;
        // SAFETY: a handle the test holds.
        (unsafe { GetExitCodeProcess(handle, &mut code) } != 0).then_some(code)
    }
}

#[cfg(windows)]
fn windows_facts(scene: &Scene) -> String {
    use std::os::windows::io::AsRawHandle;
    let mine = win::own_creation().expect("this process's creation time");
    let mut out = String::new();
    for owned in &scene.owned {
        let Some(held) = owned.held.as_ref() else {
            continue;
        };
        let handle = held.child.as_raw_handle();
        let first = win::times(handle);
        let again = win::times(handle);
        out.push_str(&format!(
            "{}: through the child's own handle, which the test has held since it made it\n",
            owned.role
        ));
        match first {
            None => out.push_str("  GetProcessTimes: failed\n"),
            Some((creation, exit)) => {
                out.push_str(&format!(
                    "  creation time (GetProcessTimes, 100 ns since 1601): {}; later than this test's own: {}; the same when read again: {}\n",
                    if creation == owned.start {
                        "the one read when the test made it"
                    } else {
                        "NOT the one read when the test made it"
                    },
                    if creation > mine { "yes" } else { "no" },
                    if again.map(|(c, _)| c) == Some(creation) { "yes" } else { "no" }
                ));
                out.push_str(&format!(
                    "  exit time: {}\n",
                    if exit == 0 {
                        "none (zero)"
                    } else if exit >= creation {
                        "set, not before its creation"
                    } else {
                        "set, BEFORE its creation"
                    }
                ));
            }
        }
        out.push_str(&format!(
            "  WaitForSingleObject(handle, 0): {}\n",
            match win::wait(handle) {
                win::WAIT_OBJECT_0 => "WAIT_OBJECT_0: it has ended".to_string(),
                win::WAIT_TIMEOUT => "WAIT_TIMEOUT: it has not ended".to_string(),
                other => format!("{other:#x}"),
            }
        ));
        out.push_str(&format!(
            "  GetExitCodeProcess: {}\n",
            match win::exit_code(handle) {
                Some(win::STILL_ACTIVE) => "259 (STILL_ACTIVE: what a process that has not ended reports, and one that ended with 259)".to_string(),
                Some(code) => code.to_string(),
                None => "failed".to_string(),
            }
        ));
    }
    out
}

fn facts_of(scene: &Scene) -> String {
    #[cfg(windows)]
    {
        windows_facts(scene)
    }
    #[cfg(not(windows))]
    {
        linux_facts(scene)
    }
}

// --- what a transcript shows, and the little that is hidden -------------------------------

fn seconds_of(stamp: &str) -> Option<i64> {
    let n = |from: usize, to: usize| stamp.get(from..to)?.parse::<i64>().ok();
    let (y, m, d, h, min, sec) = (
        n(0, 4)?,
        n(5, 7)?,
        n(8, 10)?,
        n(11, 13)?,
        n(14, 16)?,
        n(17, 19)?,
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400 + h * 3600 + min * 60 + sec)
}

/// Every time of this run (UTC to the second, within a day of now) made a word.
fn times_hidden(bytes: &[u8]) -> Vec<u8> {
    let now = chrono::Utc::now().timestamp();
    let shaped = |window: &[u8]| {
        window.len() == 25
            && window.ends_with(b"+00:00")
            && window.iter().enumerate().all(|(at, b)| match at {
                4 | 7 => *b == b'-',
                10 => *b == b'T',
                13 | 16 => *b == b':',
                19..=24 => true,
                _ => b.is_ascii_digit(),
            })
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let window = bytes.get(at..at + 25);
        let recent = window
            .filter(|window| shaped(window))
            .is_some_and(|window| {
                seconds_of(std::str::from_utf8(window).unwrap_or(""))
                    .is_some_and(|then| (now - then).abs() < 86_400)
            });
        if recent {
            out.extend_from_slice(b"<now, UTC to the second>");
            at += 25;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

/// One member of a record on a line of indented JSON, its value hidden where it is one
/// only this run has: a process's number or start, this host, this platform, a duration
/// of this run.
fn member_hidden(scene: &Scene, line: &str) -> Option<String> {
    let facts = facts()?;
    let indent = &line[..line.len() - line.trim_start().len()];
    let rest = line.trim_start().strip_prefix('"')?;
    let (name, value) = rest.split_once("\": ")?;
    let (value, comma) = match value.strip_suffix(',') {
        Some(value) => (value, ","),
        None => (value, ""),
    };
    let shown = match name {
        "pid" => {
            let (quote, digits, tail) = number_parts(value)?;
            let (_, token) = scene
                .pids()
                .into_iter()
                .find(|(pid, _)| pid.to_string() == digits)?;
            format!("{quote}{token}{tail}{quote}")
        }
        "start" => {
            let (quote, digits, tail) = number_parts(value)?;
            let (_, token) = scene
                .starts()
                .into_iter()
                .find(|(start, _)| start.to_string() == digits)?;
            format!("{quote}{token}{tail}{quote}")
        }
        "host" if value == format!("\"{}\"", facts.host.replace('\\', "\\\\")) => {
            "\"<this host>\"".to_string()
        }
        "platform" if value == format!("\"{}\"", facts.platform) => {
            "\"<this platform, as the Python names it>\"".to_string()
        }
        "platform" if value == format!("\"{}\"", facts.native_platform) => {
            "\"<this platform, natively>\"".to_string()
        }
        "duration"
            if value.contains('.')
                && value
                    .parse::<f64>()
                    .is_ok_and(|seconds| (0.0..120.0).contains(&seconds)) =>
        {
            "<seconds, with a fraction>".to_string()
        }
        _ => return None,
    };
    Some(format!("{indent}\"{name}\": {shown}{comma}"))
}

/// A `runs list` row of a record written during the case (`<id N>`): its duration, which
/// is this run's, hidden.
fn listed(line: &str) -> Option<String> {
    let (id, rest) = line.split_once('\t')?;
    if !(id.starts_with("<id ") && id.ends_with('>'))
        || rest.len() < 20
        || !rest.is_char_boundary(20)
    {
        return None;
    }
    let seconds = rest.get(12..19)?;
    if rest.as_bytes()[19] != b's' || seconds.trim().parse::<f64>().is_err() {
        return None;
    }
    Some(format!("{id}\t{}  <n.n>{}", &rest[..12], &rest[19..]))
}

/// A number as a record may hold it: its quotes (if it is text), its digits, and what
/// follows them (a fraction).
fn number_parts(value: &str) -> Option<(&'static str, &str, &str)> {
    let (quote, inner) = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        Some(inner) => ("\"", inner),
        None => ("", value),
    };
    let end = inner
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(inner.len());
    if end == 0 {
        return None;
    }
    let tail = &inner[end..];
    (tail.is_empty() || (tail.starts_with('.') && tail[1..].bytes().all(|b| b.is_ascii_digit())))
        .then_some((quote, &inner[..end], tail))
}

fn hidden(scene: &Scene, bytes: &[u8]) -> Vec<u8> {
    let facts = facts().expect("a Python");
    // The member of a record the case's own `ws runs start` wrote: checked to be exactly its
    // identity, then set aside (what was found is checked by `observe`).
    let (bytes, found) = set_aside_members(bytes, &scene.supervisors);
    scene.members.borrow_mut().extend(found);
    let mut out = scene.world.rooted(&bytes);
    let python = facts.python.display().to_string();
    for spelling in [python.replace('\\', "\\\\"), python] {
        out = replace(&out, spelling.as_bytes(), b"<PYTHON>");
    }
    if !facts.boot.is_empty() {
        out = replace(&out, facts.boot.as_bytes(), b"<this boot>");
    }
    for (n, id) in scene.new_ids().iter().enumerate() {
        out = replace(&out, id.as_bytes(), format!("<id {}>", n + 1).as_bytes());
    }
    out = times_hidden(&out);
    // `bench list` prints the host between two spaces on each side.
    out = replace(
        &out,
        format!("  {}  ", facts.host).as_bytes(),
        b"  <this host>  ",
    );
    let Ok(text) = std::str::from_utf8(&out) else {
        return out;
    };
    text.split('\n')
        .map(|line| {
            let (line, cr) = match line.strip_suffix('\r') {
                Some(line) => (line, "\r"),
                None => (line, ""),
            };
            let shown = member_hidden(scene, line)
                .or_else(|| listed(line))
                .unwrap_or_else(|| line.to_string());
            format!("{shown}{cr}")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .into_bytes()
}

/// Bytes as `exact` shows them, whole: more than 4096 are shown in pieces of whole lines
/// (`exact` would give a count and a digest), so a listing can be read.
fn whole(bytes: &[u8]) -> String {
    if bytes.len() <= 4096 {
        return exact(bytes);
    }
    let mut out = String::new();
    let mut piece: Vec<u8> = Vec::new();
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        if !piece.is_empty() && piece.len() + line.len() > 4096 {
            out.push_str(&exact(&piece));
            piece.clear();
        }
        piece.extend_from_slice(line);
    }
    if !piece.is_empty() {
        out.push_str(&exact(&piece));
    }
    out
}

type State = BTreeMap<String, (Content, u32)>;

/// Everything under the world but the test's own (`work`, the stand-ins and their records,
/// the files at the top that set the world up).
fn state_of(world: &World) -> State {
    let nothing = Output {
        status: Default::default(),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let mut state = world.seen_of(&nothing).state;
    state.retain(|path, _| !path.starts_with("work/") && path.contains('/'));
    state
}

fn calls_of(world: &World) -> BTreeMap<String, Vec<u8>> {
    let mut calls = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(world.root.join("fake")) else {
        return calls;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(tool) = name.strip_suffix(".calls") {
            let bytes = std::fs::read(entry.path()).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            calls.insert(tool.to_string(), text.into_bytes());
        }
    }
    calls
}

struct Transcript {
    out: String,
    state: State,
    calls: BTreeMap<String, Vec<u8>>,
    /// How much of the seam's log has been shown.
    seam: usize,
}

impl Transcript {
    fn new(scene: &Scene) -> Transcript {
        Transcript {
            out: String::new(),
            state: state_of(&scene.world),
            calls: calls_of(&scene.world),
            seam: 0,
        }
    }

    fn heading(&mut self, title: &str) {
        self.out.push_str(&format!("=== {title}\n"));
    }

    fn part(&mut self, title: &str, body: &str) {
        self.out.push_str(&format!("--- {title}\n{body}"));
    }

    /// What one start did: its status, its two streams, the stand-ins it started, what the
    /// seam saw, and what it changed on disk.
    fn ran(&mut self, scene: &Scene, output: &Output) {
        match output.status.code() {
            Some(code) => self.out.push_str(&format!("exit: {code}\n")),
            None => self.out.push_str(&format!(
                "ended by a signal: {}\n",
                signal_of(&output.status)
            )),
        }
        if !output.stdout.is_empty() {
            let body = whole(&hidden(scene, &output.stdout));
            self.part("stdout", &body);
        }
        if !output.stderr.is_empty() {
            let body = whole(&hidden(scene, &settle_interpreter(&output.stderr)));
            self.part("stderr", &body);
        }
        let calls = calls_of(&scene.world);
        for (name, all) in &calls {
            let before = self.calls.get(name).map_or(0, Vec::len);
            if all.len() > before {
                let title = format!("started: {name}");
                let body = whole(&hidden(scene, &all[before..]));
                self.part(&title, &body);
            }
        }
        self.calls = calls;
        let log = std::fs::read(scene.world.root.join("work/seam.log")).unwrap_or_default();
        // A refusal is a failure of the case, written or compared alike: never a record.
        assert!(
            !String::from_utf8_lossy(&log).contains("REFUSED") && output.status.code() != Some(86),
            "the seam refused a question about a process that is not the test's:\n{}",
            String::from_utf8_lossy(&log)
        );
        if log.len() > self.seam {
            let body = whole(&hidden(scene, &log[self.seam..]));
            self.part("the liveness question, as the seam saw it", &body);
            self.seam = log.len();
        }
        self.changed(scene);
    }

    /// What changed on disk since the last look: every path written, changed or removed;
    /// or that nothing was.
    fn changed(&mut self, scene: &Scene) {
        let state = state_of(&scene.world);
        let mut parts = Vec::new();
        for (path, (content, mode)) in &state {
            let title = match self.state.get(path) {
                None => "written",
                Some(old) if old != &(content.clone(), *mode) => "changed",
                Some(_) => continue,
            };
            let directory = matches!(content, Content::Directory);
            let body = match content {
                Content::Directory => String::new(),
                Content::Link(target) => format!("(a link to {target})\n"),
                Content::File(bytes) => whole(&hidden(scene, bytes)),
            };
            let path = String::from_utf8_lossy(&hidden(scene, path.as_bytes())).into_owned();
            parts.push((
                format!("{title}: {path}{}", mode_words(*mode, directory)),
                body,
            ));
        }
        for path in self.state.keys().filter(|path| !state.contains_key(*path)) {
            let path = String::from_utf8_lossy(&hidden(scene, path.as_bytes())).into_owned();
            parts.push((format!("removed: {path}"), String::new()));
        }
        if parts.is_empty() {
            self.out
                .push_str("--- on disk: nothing written, changed or removed\n");
        }
        for (title, body) in parts {
            self.part(&title, &body);
        }
        self.state = state;
    }

    /// The records a fixture wrote, against their bytes now.
    fn afterwards(&mut self, scene: &Scene) {
        self.heading("the records the fixture wrote, after every reader");
        let mut same = 0;
        for (path, bytes) in &scene.written {
            match std::fs::read(scene.world.root.join(path)) {
                Ok(now) if &now == bytes => same += 1,
                Ok(_) => self.out.push_str(&format!("{path}: CHANGED\n")),
                Err(error) => self.out.push_str(&format!("{path}: GONE ({error})\n")),
            }
        }
        self.out.push_str(&format!(
            "{same} of {} as they were written, byte for byte\n",
            scene.written.len()
        ));
    }
}

fn shown_words(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|arg| format!("{arg:?}")).collect();
    format!("ws {}", args.join(" "))
}

/// The lines at the head of a record: the test's own words about the case.
fn header(case: &Case) -> String {
    let mut out = format!("# identity reference: {}\n", case.name);
    out.push_str(match case.kind {
        Kind::Actual => "# observations: ACTUAL; each section says what was asked, and of whom\n",
        Kind::Simulated => {
            "# observations: SIMULATED: the Python's answers are the seam's (os.kill), never the system's; the binary is not run\n"
        }
        Kind::Constructed => {
            "# CONSTRUCTED records, not historical: the approved `supervisor` member (plan E, M2), which no released program writes. Observations ACTUAL; each section says what was asked, and of whom\n"
        }
    });
    if !case.note.is_empty() {
        out.push_str(&format!("# {}\n", case.note));
    }
    if !case.historical.is_empty() {
        out.push_str(&format!("# historical: {}\n", case.historical));
    }
    if !case.future.is_empty() {
        out.push_str(&format!("# approved future (E, M2): {}\n", case.future));
    }
    for record in case.records {
        out.push_str(&format!("# record {record}\n"));
    }
    if !case.departs.is_empty() {
        out.push_str(&format!(
            "# departs (not a native requirement): {}\n",
            case.departs
        ));
    }
    out
}

/// `runs list <query>` looks for the query in the whole record, its directory included: a
/// query in the world's own path would match every record. And a path a shell would quote
/// is quoted where a command line is shown.
fn refuse_a_misleading_place(case: &Case, world: &World) {
    let lower = world.root.display().to_string().to_lowercase();
    for read in case.reads {
        if let Read::Ws(args) = read
            && args.starts_with(&["runs", "list"])
        {
            for word in args.iter().skip(2).filter(|word| !word.starts_with("--")) {
                assert!(
                    !lower.contains(&word.to_lowercase()),
                    "{}: its query {word:?} occurs in the world's own path ({}): run with another TMPDIR",
                    case.name,
                    world.root.display()
                );
            }
        }
    }
    let root = world.root.display().to_string();
    let plain = if cfg!(windows) {
        !root.contains([' ', '\t', '"'])
    } else {
        root.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c))
    };
    assert!(
        plain,
        "{root}: the world's path would be quoted where a command line is shown; run with a TMPDIR whose path needs no quoting"
    );
}

const PYTHON_RESUME: &str = if cfg!(windows) {
    "the Python: ws \"resume\" \"--json\" (its tasklist through the seam, passed on only for the test's own children: the system's own, ACTUAL, a read-only enumeration filtered by pid)"
} else {
    "the Python: ws \"resume\" \"--json\" (os.kill through the seam)"
};
const PYTHON_TABLE: &str = if cfg!(windows) {
    "the Python: history.running of each record (its tasklist through the seam, passed on only for the test's own children: the system's own, ACTUAL, a read-only enumeration filtered by pid)"
} else {
    "the Python: history.running of each record (os.kill through the seam)"
};

/// What the readers of a case do, as a transcript, with `binary` as the ws binary.
fn observe(case: &Case, binary: &Binary) -> String {
    let world = World::build(case.name, binary.side(), &base);
    let mut scene = Scene::new(world);
    (case.setup)(&mut scene);
    scene.write_seam();
    refuse_a_misleading_place(case, &scene.world);
    let mut transcript = Transcript::new(&scene);
    transcript.out.push_str(&header(case));
    for read in case.reads {
        if matches!(read, Read::Ws(_) | Read::Resume | Read::Table) {
            refuse_a_pid_that_is_not_the_tests(case.name, &scene);
        }
        match read {
            Read::Ws(args) => {
                transcript.heading(&format!(
                    "{} (the binary: what it asks the system is ACTUAL)",
                    shown_words(args)
                ));
                let words = scene.words(args);
                let output = Held::start(binary.command(&scene.world, &words), None, false)
                    .finish(case.name);
                transcript.ran(&scene, &output);
            }
            Read::Resume => {
                transcript.heading(PYTHON_RESUME);
                let output = Held::start(
                    python_command(&scene, "ws", &["resume", "--json"]),
                    None,
                    false,
                )
                .finish(case.name);
                transcript.ran(&scene, &output);
            }
            Read::Table => {
                transcript.heading(PYTHON_TABLE);
                let output = Held::start(python_command(&scene, "table", &[]), None, false)
                    .finish(case.name);
                transcript.ran(&scene, &output);
            }
            Read::Facts => {
                transcript.heading(if cfg!(windows) {
                    "the system's own view of the test's processes (ACTUAL: through the handles the test holds; nothing signalled)"
                } else {
                    "the system's own view of the test's processes (ACTUAL: read from /proc; nothing signalled)"
                });
                let body = facts_of(&scene);
                transcript.out.push_str(&body);
            }
            Read::Release => {
                transcript.heading("the held ws runs start, its workload told to end, waited for");
                scene.world.write("work/stop", "");
                let held = scene.held.take().expect("a held ws");
                let output = held.finish(case.name);
                // Its number is no longer the test's to have asked about.
                scene.write_seam();
                transcript.ran(&scene, &output);
            }
        }
    }
    transcript.afterwards(&scene);
    members_found(case.name, &scene, shown_whole(case.reads));
    let out = std::mem::take(&mut transcript.out);
    drop(scene);
    out
}

/// How many times `reads` show a run record whole: `runs list --json`, and the held `ws runs
/// start` let go (its record as it finished).
fn shown_whole(reads: &[Read]) -> usize {
    reads
        .iter()
        .filter(|read| match read {
            Read::Ws(args) => args.starts_with(&["runs", "list"]) && args.contains(&"--json"),
            Read::Release => true,
            _ => false,
        })
        .count()
}

/// The members of the records the case's own `ws runs start` wrote, as `hidden` found them:
/// each exactly that `ws`'s identity (from 0.1.19 every record it writes has it, right after
/// `pid`), once each time such a record was shown whole (`shown`); none where the case holds
/// no `ws runs start`.
fn members_found(name: &str, scene: &Scene, shown: usize) {
    let found = scene.members.take();
    let wanted = if scene.supervisors.is_empty() {
        0
    } else {
        shown
    };
    let ours = |member: &transcript::Member| {
        member
            .as_ref()
            .is_ok_and(|pid| scene.supervisors.iter().any(|s| s.pid == *pid))
    };
    assert!(
        found.len() == wanted && found.iter().all(ours),
        "{name}: the `supervisor` member of a record its `ws runs start` wrote: {wanted} \
         expected, each its identity; found {found:?}"
    );
}

/// Every running run record of this host's on disk that names a pid a reader would ask the
/// system about (a positive JSON integer it can hold) names one of the test's own processes
/// that it still holds (unreaped on Linux, its handle open on Windows), or, on Linux, a number
/// no process can have (above PID_MAX_LIMIT): checked before every read, whatever the seam and
/// the fixtures do (a record the held `ws runs start` left running after it was let go would
/// be refused here).
fn refuse_a_pid_that_is_not_the_tests(name: &str, scene: &Scene) {
    let facts = facts().expect("a Python");
    let mut ours: BTreeSet<u64> = scene
        .owned
        .iter()
        .filter(|owned| owned.held.is_some())
        .map(|owned| u64::from(owned.pid))
        .collect();
    if let (Some(pid), Some(_)) = (scene.supervisor, scene.held.as_ref()) {
        ours.insert(u64::from(pid));
    }
    let mut on_disk = Vec::new();
    for entry in std::fs::read_dir(scene.world.root.join("state/runs"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if let Ok(bytes) = std::fs::read(entry.path().join("record.json")) {
            on_disk.push((
                format!("state/runs/{}", entry.file_name().to_string_lossy()),
                bytes,
            ));
        }
    }
    for (path, bytes) in &on_disk {
        if !path.starts_with("state/runs/") {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            continue;
        };
        if record.get("status").and_then(|v| v.as_str()) != Some("running")
            || record.get("host").and_then(|v| v.as_str()) != Some(facts.host.as_str())
        {
            continue;
        }
        // (The most a reader asks about: a `pid_t` on Unix, a DWORD on Windows.)
        let most = if cfg!(windows) {
            u64::from(u32::MAX)
        } else {
            i32::MAX as u64
        };
        let Some(pid) = record
            .get("pid")
            .and_then(|v| v.as_u64())
            .filter(|pid| *pid > 0 && *pid <= most)
        else {
            continue;
        };
        let impossible = cfg!(target_os = "linux") && pid > 4_194_304;
        assert!(
            ours.contains(&pid) || impossible,
            "{name}: {path} names pid {pid}, which is not one of the test's own processes"
        );
    }
}

// --- where the records are ------------------------------------------------------------------

fn here(case: &Case) -> bool {
    match case.on {
        On::Both => true,
        On::Linux => cfg!(target_os = "linux"),
        On::Windows => cfg!(windows),
    }
}

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/identity_reference")
}

/// The record of a case on this system: the dev build's (which the released 0.1.18 is held
/// to), or a released binary's own (`@0.1.17`).
fn record_of(case: &Case, version: Option<&str>) -> PathBuf {
    let at = version.map_or(String::new(), |version| format!("@{version}"));
    let suffix = if cfg!(windows) {
        ".windows.snap"
    } else {
        ".snap"
    };
    directory().join(format!("{}{at}{suffix}", case.name))
}

/// The records are 0.1.18's and frozen (stage 2.6b): the dev build is no longer what they
/// record, and nothing writes them. The variable that wrote them is refused.
fn refuse_a_blessing() {
    assert!(
        std::env::var_os(BLESS).is_none(),
        "{BLESS}: the identity reference's records are frozen: nothing writes them any more"
    );
}

fn kept(file: &Path) -> String {
    std::fs::read_to_string(file)
        .map(|text| text.replace("\r\n", "\n"))
        .unwrap_or_else(|_| format!("(no record at {})\n", file.display()))
}

fn compare(case: &Case, file: &Path, seen: &str, wrong: &mut Vec<String>) {
    let kept = kept(file);
    if kept != seen {
        wrong.push(format!(
            "{} ({}):\n--- the record\n{kept}--- now\n{seen}",
            case.name,
            file.display()
        ));
    }
}

/// Not root: a process of another user is not this one's to be refused by, and the modes
/// of what a reader writes read as they would for a person.
fn refuse_an_unsupported_machine() {
    if cfg!(not(target_os = "linux")) {
        return;
    }
    let status = std::fs::read_to_string("/proc/self/status").expect("/proc/self/status");
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|line| line.split_whitespace().nth(1).map(str::to_string))
        .expect("Uid");
    assert_ne!(uid, "0", "these records are not compared as root");
}

// --- the tests ------------------------------------------------------------------------------

/// Every case, its readers the dev build (0.1.19) and the Python, compared with its record
/// (0.1.18's) as the owner's decisions change it (`native_expected`): the word computed for
/// each running record the binary shows, and what `list <words>` matches; every other byte
/// as recorded, the Python's included.
#[test]
fn the_readers_do_as_the_records_say() {
    refuse_a_blessing();
    if facts().is_none() {
        eprintln!("no Python: the identity reference was not run");
        return;
    }
    refuse_an_unsupported_machine();
    let only = std::env::var("WS_IDENTITY_ONLY").ok();
    let mut wrong = Vec::new();
    for case in CASES
        .iter()
        .filter(|case| here(case))
        .filter(|case| only.as_deref().is_none_or(|only| case.name.contains(only)))
    {
        let seen = observe(case, &Binary::Dev);
        let file = record_of(case, None);
        match native_expected(case, &kept(&file)) {
            Ok(expected) if expected == seen => {}
            Ok(expected) => wrong.push(format!(
                "{} ({}, as decided for 0.1.19):\n--- expected\n{expected}--- now\n{seen}",
                case.name,
                file.display()
            )),
            Err(why) => wrong.push(why),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The released 0.1.17 and 0.1.18 as the binary of every case that runs one, when
/// `WS_REFERENCE_WS_0_1_17` and `WS_REFERENCE_WS_0_1_18` name them (checked against their
/// pins first). 0.1.18's transcripts must be the records (the dev build's when it was
/// 0.1.18); 0.1.17's are its own (`<case>@0.1.17.snap`). The held `ws runs start` is the dev
/// build's, 0.1.19, whichever binary reads: both are shown reading a record with the member
/// (checked and set aside, `members_found`) as one from before. Without the variables nothing
/// is run, and it says so.
#[test]
fn the_released_binaries_read_as_recorded() {
    refuse_a_blessing();
    if facts().is_none() {
        eprintln!("no Python: the released binaries were not compared");
        return;
    }
    refuse_an_unsupported_machine();
    let only = std::env::var("WS_IDENTITY_ONLY").ok();
    let mut wrong = Vec::new();
    for release in RELEASES {
        let Some(binary) = released(release) else {
            eprintln!(
                "the released {} was not compared: {} is not set",
                release.version, release.variable
            );
            continue;
        };
        let own = release.version == "0.1.17";
        let mut compared = 0;
        for case in CASES
            .iter()
            .filter(|case| here(case) && case.reads_a_binary())
            .filter(|case| only.as_deref().is_none_or(|only| case.name.contains(only)))
        {
            let seen = observe(case, &binary);
            let file = record_of(case, own.then_some(release.version));
            compare(case, &file, &seen, &mut wrong);
            compared += 1;
        }
        eprintln!(
            "the released {} compared on {compared} cases ({})",
            release.version,
            if own {
                "with its own records"
            } else {
                "with the dev build's records"
            }
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The records, frozen: a change to any of them (added, removed or edited) is caught here.
/// Linux's are pinned; Windows' are pinned once written on a runner (`WINDOWS_RECORDS`:
/// until then there must be none). A record holds no carriage return; a Windows checkout
/// may put one before each line feed, and only that is undone, and only there.
#[test]
fn the_records_are_the_ones_that_were_written() {
    // Linux: written on WSL (kernel 6.6) under Python 3.14.8, the dev build's and the
    // released 0.1.17's (`@0.1.17`).
    const LINUX_RECORDS: (usize, &str) = (
        32,
        "91dc5240bbe14d1a65c8626c3f642e9d1b4fbe0a93eaeecd3174bd8e08f55978",
    );
    // Windows: written on a runner under `WS_BLESS_IDENTITY_REFERENCE=1` (with
    // `WS_REFERENCE_WS_0_1_17` set for 0.1.17's own), then compared there again without it.
    const WINDOWS_RECORDS: Option<(usize, &str)> = Some((
        28,
        "cc3446e5052eac948f852944b843ead149d7a2fec24544846207e72f647b3b6f",
    ));
    refuse_a_blessing();
    let manifest = |windows: bool| -> (usize, String) {
        let mut names: Vec<String> = std::fs::read_dir(directory())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".snap") && name.ends_with(".windows.snap") == windows)
            .collect();
        names.sort();
        let mut all = Vec::new();
        for name in &names {
            let raw = std::fs::read(directory().join(name)).unwrap();
            let mut bytes = Vec::with_capacity(raw.len());
            for (at, byte) in raw.iter().enumerate() {
                if !(cfg!(windows) && *byte == b'\r' && raw.get(at + 1) == Some(&b'\n')) {
                    bytes.push(*byte);
                }
            }
            assert!(
                !bytes.contains(&b'\r'),
                "{name}: a carriage return in a frozen record"
            );
            all.extend_from_slice(name.as_bytes());
            all.push(0);
            all.extend_from_slice(hex(&bytes).as_bytes());
            all.push(b'\n');
        }
        (names.len(), hex(&all))
    };
    assert_eq!(
        manifest(false),
        (LINUX_RECORDS.0, LINUX_RECORDS.1.to_string()),
        "a Linux record of the identity reference was added, removed or changed"
    );
    match WINDOWS_RECORDS {
        Some((count, digest)) => assert_eq!(
            manifest(true),
            (count, digest.to_string()),
            "a Windows record of the identity reference was added, removed or changed"
        ),
        None => assert_eq!(
            manifest(true).0,
            0,
            "Windows records are there and no digest pins them: pin WINDOWS_RECORDS"
        ),
    }
}

/// The seam is default-deny: the Python's question about a number that is neither the
/// test's own process nor one it answers for ends the Python (86) without the system being
/// asked (`os.kill` on Unix, `tasklist` on Windows).
#[test]
fn the_seam_refuses_a_question_about_a_process_that_is_not_the_tests() {
    if facts().is_none() {
        return;
    }
    let world = World::build("seam-refuses", "dev", &base);
    let mut scene = Scene::new(world);
    scene.seed(
        "runs",
        1,
        &[
            ("status", "\"running\""),
            ("pid", "4194309"),
            ("exit_code", "<absent>"),
            ("duration", "<absent>"),
            ("ended", "<absent>"),
        ],
    );
    scene.write_seam();
    let output = Held::start(
        python_command(&scene, "ws", &["resume", "--json"]),
        None,
        false,
    )
    .finish("seam-refuses");
    assert_eq!(output.status.code(), Some(86), "{output:?}");
    let log = std::fs::read_to_string(scene.world.root.join("work/seam.log")).unwrap();
    let question = if cfg!(windows) {
        "tasklist /FI PID eq 4194309 /FO CSV /NH"
    } else {
        "os.kill(4194309, 0)"
    };
    assert_eq!(
        log,
        format!(
            "{question}: REFUSED by the seam: not a question about a process of the test's own or a number it answers for; the system was not asked\n"
        )
    );
}

// --- what the records could not show -------------------------------------------------------

/// `ws runs <words>` of `binary` in `scene`'s world, after the pids of its running records
/// are checked to be the test's own: its stdout.
fn runs_of(scene: &Scene, binary: &Binary, words: &[&str], name: &str) -> String {
    refuse_a_pid_that_is_not_the_tests(name, scene);
    let words: Vec<String> = words.iter().map(|word| word.to_string()).collect();
    let output = Held::start(binary.command(&scene.world, &words), None, false).finish(name);
    assert_eq!(output.status.code(), Some(0), "{name}: {output:?}");
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

/// The one run record in `scene`'s world.
fn the_record(scene: &Scene) -> String {
    let dirs: Vec<PathBuf> = std::fs::read_dir(scene.world.root.join("state/runs"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    std::fs::read_to_string(dirs[0].join("record.json")).unwrap()
}

/// Q.2: a run whose supervisor's identity cannot be collected (a debug build told so,
/// `WS_DEBUG_NO_IDENTITY`) is still recorded, with `"supervisor": null` right after `pid`,
/// and said on stderr; while it runs the dev build reads it `unknown`, and the released
/// binaries (when given) and the Python read it by its pid, as a record from before; when it
/// has finished, its exit code is shown and the member is kept. ACTUAL: the held `ws` is the
/// test's own child, asked about by the Python through the seam and by the released binaries
/// as their own reading does; the dev build asks nothing.
#[test]
fn an_identity_that_cannot_be_collected_is_null_and_reads_as_unknown() {
    refuse_a_blessing();
    if facts().is_none() {
        return;
    }
    refuse_an_unsupported_machine();
    let name = "no-identity";
    let mut scene = Scene::new(World::build(name, "dev", &base));
    scene.world.write("work/w.py", RECORDS_WORKLOAD);
    std::fs::create_dir_all(scene.world.root.join("work/pids")).unwrap();
    let words = scene.words(&[
        "runs",
        "start",
        "--label",
        "held",
        "--",
        "<PY>",
        "<W>",
        "who:child",
        "ready",
        "linger",
    ]);
    let mut command = Binary::Dev.command(&scene.world, &words);
    command.env("WS_DEBUG_NO_IDENTITY", "1");
    let mut held = Held::start(command, None, false);
    let pid = held.child.id();
    {
        let root = scene.world.root.clone();
        transcript::wait_for(name, &mut held, |_| {
            root.join("work/ready").exists()
                && std::fs::read_dir(root.join("state/runs"))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|entry| entry.path().join("record.json").exists())
        });
    }
    scene.supervisor = Some(pid);
    scene.held = Some(held);
    scene.write_seam();
    let running = the_record(&scene);
    assert!(
        running.contains(&format!(
            "  \"pid\": {pid},\n  \"supervisor\": null,\n  \"status\": \"running\"\n}}\n"
        )),
        "{running}"
    );
    let shown = runs_of(&scene, &Binary::Dev, &["runs", "list"], name);
    assert!(shown.contains("\t    unknown "), "{shown}");
    let shown = runs_of(&scene, &Binary::Dev, &["runs", "list", "--json"], name);
    assert!(shown.contains("    \"supervisor\": null,\n"), "{shown}");
    for release in RELEASES {
        if let Some(binary) = released(release) {
            let shown = runs_of(&scene, &binary, &["runs", "list"], name);
            assert!(
                shown.contains("\t    running "),
                "{}: {shown}",
                release.version
            );
            let shown = runs_of(&scene, &binary, &["runs", "list", "--json"], name);
            assert!(
                shown.contains("    \"supervisor\": null,\n"),
                "{}: {shown}",
                release.version
            );
        }
    }
    refuse_a_pid_that_is_not_the_tests(name, &scene);
    let table = Held::start(python_command(&scene, "table", &[]), None, false).finish(name);
    let table = String::from_utf8_lossy(&table.stdout).replace("\r\n", "\n");
    assert!(table.contains("pid_of: a pid  running: running"), "{table}");
    scene.world.write("work/stop", "");
    let output = scene.held.take().unwrap().finish(name);
    scene.write_seam();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains(
            "ws: this run's supervisor could not be identified (WS_DEBUG_NO_IDENTITY); it is \
             recorded without an identity, and reads as unknown while it is running"
        ),
        "{err}"
    );
    let finished = the_record(&scene);
    assert!(
        finished.contains(&format!(
            "  \"pid\": {pid},\n  \"supervisor\": null,\n  \"status\": \"finished\",\n  \"exit_code\": 0,\n"
        )),
        "{finished}"
    );
    let shown = runs_of(&scene, &Binary::Dev, &["runs", "list"], name);
    assert!(shown.contains("\t          0 "), "{shown}");
}

/// A process named `w) (x y`: its start is field 22 read after the line's last `)`, not
/// by a split of the line on spaces. A record naming it with that start reads `running`;
/// with what a naive reader takes for field 22 (field 20, `num_threads`), `interrupted`;
/// without the member, `unverified` (it started before the record). ACTUAL: the test's own
/// child, read from `/proc`, nothing signalled.
#[cfg(target_os = "linux")]
#[test]
fn a_name_holding_parentheses_is_read_after_its_last_parenthesis() {
    refuse_a_blessing();
    if facts().is_none() {
        return;
    }
    refuse_an_unsupported_machine();
    let name = "named-identity";
    let mut scene = Scene::new(World::build(name, "dev", &base));
    scene.named("named", "w) (x y");
    let stat = proc_stat(scene.owned[0].pid).expect("the test's own child's stat");
    assert_eq!(stat.comm, "w) (x y");
    let naive: u64 = stat.naive[21]
        .parse()
        .expect("a number where a naive reader looks for the start");
    assert_ne!(naive, scene.owned[0].start);
    let member = LINUX_MEMBER.replace("<START:live>", "<START:named>");
    let naive_member = LINUX_MEMBER.replace("<START:live>", &naive.to_string());
    for (n, label, over) in [
        (1, "\"its identity\"", Some(member.as_str())),
        (2, "\"a naive reader's start\"", Some(naive_member.as_str())),
        (3, "\"no member\"", None),
    ] {
        let mut members = vec![
            ("label", label),
            ("pid", "<PID:named>"),
            ("started", "\"<NOW>\""),
        ];
        if let Some(over) = over {
            members.push(("supervisor", over));
        }
        scene.seed("runs", n, &members);
    }
    let shown = runs_of(&scene, &Binary::Dev, &["runs", "list"], name);
    for (n, word) in [(1, "running"), (2, "interrupted"), (3, "unverified")] {
        assert!(
            shown.contains(&format!("{}\t{word:>11} ", id(n))),
            "record {n}: {shown}"
        );
    }
}

/// A record names a case of the system it is for (and a released binary's only a case that
/// runs one); a case that runs here has its record; every name is once.
#[test]
fn every_record_has_its_case() {
    let mut names = BTreeSet::new();
    for case in CASES {
        assert!(names.insert(case.name), "{} twice", case.name);
    }
    for entry in std::fs::read_dir(directory())
        .into_iter()
        .flatten()
        .flatten()
    {
        let file = entry.file_name().to_string_lossy().into_owned();
        let windows = file.ends_with(".windows.snap");
        let stem = file
            .strip_suffix(".windows.snap")
            .or_else(|| file.strip_suffix(".snap"))
            .unwrap_or_else(|| panic!("{file}: not a record"));
        let (name, version) = match stem.split_once('@') {
            Some((name, version)) => (name, Some(version)),
            None => (stem, None),
        };
        let case = CASES
            .iter()
            .find(|case| case.name == name)
            .unwrap_or_else(|| panic!("{file}: no case of that name"));
        assert!(
            match case.on {
                On::Both => true,
                On::Linux => !windows,
                On::Windows => windows,
            },
            "{file}: a record for a system the case is not run on"
        );
        if let Some(version) = version {
            assert_eq!(
                version, "0.1.17",
                "{file}: only 0.1.17 has records of its own"
            );
            assert!(case.reads_a_binary(), "{file}: its case runs no binary");
        }
    }
    refuse_a_blessing();
    let seventeen = std::env::var_os("WS_REFERENCE_WS_0_1_17").is_some();
    for case in CASES.iter().filter(|case| here(case)) {
        assert!(record_of(case, None).exists(), "{}: no record", case.name);
        if seventeen && case.reads_a_binary() {
            assert!(
                record_of(case, Some("0.1.17")).exists(),
                "{}: no record of the released 0.1.17",
                case.name
            );
        }
        // Every case's decisions are written, and give each word a place.
        if let Ok(kept) = std::fs::read_to_string(record_of(case, None)) {
            native_expected(case, &kept.replace("\r\n", "\n")).unwrap();
        }
    }
}

/// What a case's records say about the past and the future is in its header, and a record
/// says it departs only when its case does.
#[test]
fn a_record_says_what_it_is() {
    for case in CASES.iter().filter(|case| here(case)) {
        let Ok(kept) = std::fs::read_to_string(record_of(case, None)) else {
            continue;
        };
        let kept = kept.replace("\r\n", "\n");
        assert!(
            kept.starts_with(&header(case)),
            "{}: its record's header is not its case's",
            case.name
        );
        let constructed = kept.contains("# CONSTRUCTED records, not historical");
        assert_eq!(constructed, case.kind == Kind::Constructed, "{}", case.name);
        assert!(
            !case.historical.is_empty() && !case.future.is_empty(),
            "{}: a case says what is done today and what is approved",
            case.name
        );
    }
}

/// What the binary answers where it is not observed here (a process of another user's, an
/// error that is neither "no such process" nor "denied", a process that changes between two
/// looks), and what the Python asks, are read from the sources: if they change, what relies on
/// them is to be read again. The records' headers say what 0.1.18 did, by its source then
/// (`live.rs` at `ws-v0.1.18`: `kill(pid, 0)`, `EPERM` and Windows' access denied taken as
/// there); the dev build's (0.1.19) is pinned here, and `records::live`'s own tests hold each
/// of these answers through a seam.
#[test]
fn what_is_not_observed_is_read_from_the_sources() {
    // (A Windows checkout may end each line with a carriage return: read as `\n`.)
    let read = |path: &str| {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
            .unwrap_or_else(|error| panic!("{path}: {error}"))
            .replace("\r\n", "\n")
    };
    // The program's own lines, its tests set apart.
    let program = |text: String| -> String {
        match text.find("#[cfg(test)]") {
            Some(at) => text[..at].to_string(),
            None => text,
        }
    };
    let live = program(read("src/records/live.rs"));
    let runs = program(read("src/records/runs.rs"));
    // No signal to any recorded pid, signal 0 included: the readers call no `kill`.
    for (path, text) in [("live.rs", &live), ("runs.rs", &runs)] {
        assert!(!text.contains("kill("), "{path} calls kill");
    }
    for line in [
        // Linux: `/proc` only. No process has the number only where `/proc` is there to say
        // so; any other failure to read (permission denied included) is unknown.
        "let line = std::fs::read(&path).map_err(|error| absent_or(&error, &path))?;",
        "if gone && std::path::Path::new(\"/proc/self/stat\").exists() {",
        "Unread::Unreadable(format!(\"{path}: {error}\"))",
        "Err(Unread::Unreadable(why)) => return Look::Unknown(why),",
        // A zombie: its threads counted, then its start read again; a change is unknown.
        "Ok(again) if again.start == first.start => Look::Process {",
        "ended: count <= 1,",
        // Windows: one handle, not inheritable, with the access it needs, closed on every
        // path; denied is unknown; ended is ended whatever its exit code.
        "let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) };",
        "Some(ERROR_INVALID_PARAMETER) => Look::Nothing,",
        "Look::Unknown(format!(\"the process cannot be asked about ({error})\"))",
        "unsafe { CloseHandle(self.0) };",
        "WAIT_OBJECT_0 => Look::Process { start, ended: true },",
    ] {
        assert!(live.contains(line), "live.rs no longer holds {line:?}");
    }
    assert!(
        !live.contains("GetExitCodeProcess"),
        "live.rs reads an exit code"
    );
    // One look a record and command: `status` asks `state` once, `state` asks `classify`
    // once, `classify` looks once on either path (an identity's, a record's from before), and
    // only `line` (the list, the picker's rows) and `show_one` (show, a picked row, the
    // preview) call `status`.
    assert_eq!(runs.matches("live::classify(").count(), 1, "runs.rs");
    assert_eq!(runs.matches("state(record)").count(), 1, "runs.rs");
    assert_eq!(runs.matches("status(record)").count(), 2, "runs.rs");
    assert_eq!(live.matches("ask.look(pid)").count(), 2, "live.rs");
    // Nothing else in the binary asks about a pid (`runs::state` is the one question other
    // readers ask).
    let mut sources = Vec::new();
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                sources.push(path);
            }
        }
    }
    for path in sources {
        let text = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy();
        if name != "live.rs" && name != "runs.rs" {
            for call in [
                "live::classify(",
                "live::look(",
                "live::ask(",
                "live::pid_of(",
                "runs::running(",
                "runs::status(",
            ] {
                assert!(!text.contains(call), "{} calls {call}", path.display());
            }
        }
    }
    // Benchmark records are never asked about.
    let bench = read("src/records/bench.rs");
    assert!(
        !bench.contains("live::") && !bench.contains("state("),
        "bench.rs"
    );
    // The Python: one os.kill (Unix) or one tasklist (Windows) per call of `running`; a
    // denied answer is running; resume calls it once per row a record is related to.
    let history = read("../../scripts/ws/wslib/history.py");
    for text in [
        "os.kill(pid, 0)\n        return True\n    except ProcessLookupError:\n        return False\n    except PermissionError:\n        return True",
        "result = core.run([\"tasklist\", \"/FI\", f\"PID eq {pid}\", \"/FO\", \"CSV\", \"/NH\"], timeout=5)",
        "if record.get(\"status\") != \"running\" or record.get(\"host\") != platform.node():",
    ] {
        assert!(
            history.contains(text),
            "history.py no longer holds {text:?}"
        );
    }
    let resume = read("../../scripts/ws/wslib/resume.py");
    for text in [
        "related = [r for r in runs if Path(r[\"cwd\"]).is_relative_to(p.path)]",
        "\"running\": [r[\"id\"] for r in related if history.running(r)]",
    ] {
        assert!(resume.contains(text), "resume.py no longer holds {text:?}");
    }
}

// --- item 7: plan E's counts, from the accepted corpus ------------------------------------

/// Every accepted transcript (`fixtures/phase2/**/*.snap`, this suite's own excepted), read
/// only: its path under `fixtures/phase2`, and its text.
fn corpus() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2");
    let mut found = Vec::new();
    let mut dirs = vec![root.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path
                    .file_name()
                    .is_some_and(|name| name == "identity_reference")
                {
                    continue;
                }
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "snap") {
                let name = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let text =
                    String::from_utf8_lossy(&std::fs::read(&path).unwrap()).replace("\r\n", "\n");
                found.push((name, text));
            }
        }
    }
    found.sort();
    found
}

/// Whether `id` is one a fixture gave (`YYYYMMDD-HHMMSS-ffffff-<12>`), not one of a record
/// written during the case (shown `<id N>`).
fn seeded_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 35
        && bytes.iter().enumerate().all(|(at, b)| match at {
            8 | 15 | 22 => *b == b'-',
            0..=21 => b.is_ascii_digit(),
            _ => b.is_ascii_alphanumeric(),
        })
}

/// What a transcript computed as `running`, by the rule (each line read with a trailing
/// `\r` and `\t` as a transcript writes them out put back):
///
/// - a `runs list` row: `<id><TAB>    running ` (the status column, 11 wide);
/// - a `runs show` head: `<id>  exit=running  `;
/// - a picker's row (`--- started: fzf (rows offered)`), shown without its id: a line
///   beginning `    running `; its record is one a fixture made (a picker in the corpus is
///   the case's first command, before anything is written);
/// - `resume --json`: an id in a `"running": [...]` list.
///
/// The answer: whether any was of a record a fixture made, and whether any was of a record
/// written during the case.
fn computed_running(text: &str) -> (bool, bool) {
    let (mut seeded, mut written) = (false, false);
    let note = |id: &str, seeded: &mut bool, written: &mut bool| {
        if seeded_id(id) {
            *seeded = true;
        } else if id.starts_with("<id ") {
            *written = true;
        }
    };
    let mut in_rows = false;
    let mut in_running = false;
    for raw in text.lines() {
        let line = raw.strip_suffix("\\r").unwrap_or(raw).replace("\\t", "\t");
        if line.starts_with("--- ") || line.starts_with("=== ") {
            in_rows = line == "--- started: fzf (rows offered)";
            in_running = false;
            continue;
        }
        if let Some((id, rest)) = line.split_once('\t')
            && rest.starts_with("    running ")
        {
            note(id, &mut seeded, &mut written);
        }
        if let Some((id, rest)) = line.split_once("  exit=running  ")
            && !rest.is_empty()
        {
            note(id, &mut seeded, &mut written);
        }
        if in_rows && line.starts_with("    running ") {
            seeded = true;
        }
        let trimmed = line.trim();
        if trimmed == "\"running\": [" {
            in_running = true;
            continue;
        }
        if in_running {
            if trimmed.starts_with(']') {
                in_running = false;
            } else {
                note(
                    trimmed.trim_end_matches(',').trim_matches('"'),
                    &mut seeded,
                    &mut written,
                );
            }
        }
    }
    (seeded, written)
}

/// A transcript whose case is marked under N.4 (stage 2.5): its record's `pid` is a value
/// that is no pid.
fn marked_no_pid(text: &str) -> bool {
    text.lines()
        .take_while(|line| line.starts_with('#'))
        .any(|line| line.contains("only a positive, representable JSON integer is a pid"))
}

use plan_e::{PID_CASES, PLAN_E_RUNNING, writes_a_run_record};

fn case_of(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".windows.snap")
        .or_else(|| file.strip_suffix(".snap"))
        .unwrap_or(file)
        .to_string()
}

// Plan E's eighteen cases (`plan_e::PLAN_E_RUNNING`): a record from before whose pid is the
// test's live process, computed `running`; and its fourteen `pid-*` cases
// (`plan_e::PID_CASES`). `records_reference.rs` holds the binary to them as decided (Q.1A,
// Q.1E), from the same lists.

/// Plan E's five `pid-*` cases computed `running` for a value that is no pid (marked under
/// N.4), by transcript.
const MARKED_NO_PID_RUNNING: &[&str] = &[
    "records_reference/pid-minus-one.snap",
    "records_reference/pid-of-a-live-process-as-a-fraction.snap",
    "records_reference/pid-of-a-live-process-as-a-fraction.windows.snap",
    "records_reference/pid-of-a-live-process-as-text.snap",
    "records_reference/pid-of-a-live-process-as-text.windows.snap",
    "records_reference/pid-true.snap",
    "records_reference/pid-zero.snap",
    "records_reference/pid-zero.windows.snap",
];

/// The transcripts writing a run record whose case is not named `start…` or `rerun…`.
const WRITTEN_NOT_START_OR_RERUN: &[&str] = &[
    "records_reference/held-running-then-finished.snap",
    "records_reference/interrupt-a-child-that-ignores-it.snap",
    "records_reference/interrupt-a-descendant-holds-the-output.snap",
    "records_reference/interrupt-a-descendant-ignores-it.snap",
    "records_reference/interrupt-a-descendant-in-its-own-session.snap",
    "records_reference/interrupt-a-silent-child.snap",
    "records_reference/interrupt.snap",
    "records_reference/kill.snap",
    "records_reference/picker-latest-never-offered.snap",
    "records_reference/picker-latest-never-offered.windows.snap",
    "records_reference/picker-rerun.snap",
    "records_reference/picker-rerun.windows.snap",
    "records_reference/terminate.snap",
    "records_reference/the-child-ends-and-a-descendant-holds-the-output.snap",
    "records_reference/the-child-leaves-a-background-process.snap",
];

/// Plan E's counts, derived again from the accepted corpus by the rules above, and pinned:
/// the eighteen cases (36 transcripts) whose record from before is computed `running`; the
/// five `pid-*` cases already marked (N.4); the one case whose `running` is of a record
/// written during it (`held-running-then-finished`, which stays required as it is); and the
/// 93 transcripts showing a run record written (78 of them `start` or `rerun` cases).
#[test]
fn the_accepted_corpus_is_as_plan_e_counts_it() {
    // This step's own `resume` records are not the accepted corpus: they are checked apart,
    // below.
    let (step0b, corpus): (Vec<_>, Vec<_>) = corpus()
        .into_iter()
        .partition(|(path, _)| path.starts_with("resume_reference/"));
    assert!(
        corpus.len() > 1000,
        "the corpus is not there: {}",
        corpus.len()
    );
    let mut running = Vec::new();
    let mut marked = Vec::new();
    let mut own = Vec::new();
    let mut written = Vec::new();
    for (path, text) in &corpus {
        let (seeded, during) = computed_running(text);
        if seeded && marked_no_pid(text) {
            marked.push(path.clone());
        } else if seeded {
            running.push(path.clone());
        }
        if during {
            own.push(path.clone());
        }
        if writes_a_run_record(text) {
            written.push(path.clone());
        }
    }
    // Every one is of records_reference: no other suite shows a run's state.
    for path in running.iter().chain(&marked).chain(&own).chain(&written) {
        assert!(path.starts_with("records_reference/"), "{path}");
    }
    let cases: BTreeSet<String> = running.iter().map(|path| case_of(path)).collect();
    assert_eq!(
        cases.iter().map(String::as_str).collect::<Vec<_>>(),
        PLAN_E_RUNNING,
        "the cases whose record from before is computed `running`"
    );
    assert_eq!(running.len(), 36, "{running:#?}");
    for case in PLAN_E_RUNNING {
        for suffix in [".snap", ".windows.snap"] {
            let path = format!("records_reference/{case}{suffix}");
            assert!(running.contains(&path), "{path}");
        }
    }
    assert_eq!(marked, MARKED_NO_PID_RUNNING, "the N.4-marked pid cases");
    // The fourteen `pid-*` cases (decided 2026-12-16, Q.1A: `unknown`), on both systems.
    let pid_cases: BTreeSet<String> = corpus
        .iter()
        .filter(|(path, _)| path.starts_with("records_reference/pid-"))
        .map(|(path, _)| case_of(path))
        .collect();
    assert_eq!(
        pid_cases.iter().map(String::as_str).collect::<Vec<_>>(),
        PID_CASES,
        "the `pid-*` cases"
    );
    for case in PID_CASES {
        for suffix in [".snap", ".windows.snap"] {
            let path = format!("records_reference/{case}{suffix}");
            assert!(corpus.iter().any(|(kept, _)| *kept == path), "{path}");
        }
    }
    assert_eq!(
        own,
        ["records_reference/held-running-then-finished.snap"],
        "`running` of a record written during the case"
    );
    assert_eq!(written.len(), 93, "{written:#?}");
    let named: Vec<&String> = written
        .iter()
        .filter(|path| {
            let case = case_of(path);
            case.starts_with("start") || case.starts_with("rerun")
        })
        .collect();
    assert_eq!(named.len(), 78);
    let others: Vec<&str> = written
        .iter()
        .filter(|path| !named.contains(path))
        .map(String::as_str)
        .collect();
    assert_eq!(others, WRITTEN_NOT_START_OR_RERUN);
    // The whole list, by digest of its names.
    assert_eq!(
        hex(written.join("\n").as_bytes()),
        WRITTEN_DIGEST,
        "the transcripts showing a run record written: {written:#?}"
    );
    // Step 0b's own `resume` records: by the same rule, a record from before computed
    // `running` only in `running-jobs` (each system's), whose header marks it under L4 (and
    // L5 on Linux, where a denied answer is simulated); none writes a run record. (`running-jobs-lines` shows the same as a count,
    // `jobs=N`, which the rule does not read; it is marked alike.)
    let mut new_running = BTreeSet::new();
    for (path, text) in &step0b {
        let (seeded, during) = computed_running(text);
        assert!(!during && !writes_a_run_record(text), "{path}");
        if seeded {
            assert!(
                text.lines()
                    .take_while(|line| line.starts_with('#'))
                    .any(|line| line.starts_with("# not a native requirement: L4")),
                "{path}: computed `running` and not marked under L4"
            );
            new_running.insert(case_of(path));
        }
    }
    assert!(
        step0b.is_empty() || new_running == BTreeSet::from(["running-jobs".to_string()]),
        "{new_running:?}"
    );
}

const WRITTEN_DIGEST: &str = "84b06d51acb21f9681f8874bd33fd5d439f3ed64deb99f712e7c63f5088b8668";
