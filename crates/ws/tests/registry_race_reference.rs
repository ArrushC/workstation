//! Stage 2.6d, step 0: what 0.1.19's workspace registry writer does when another writer
//! meets it, on record, before a lock is planned for 0.1.20.
//!
//! The writer (`workspace/registry.rs`, `record_at` / `record_also_at`) reads the file whole,
//! checks, prepares the replacement in a temporary file, looks at the file once more
//! (`still`, a fingerprint compared with the one read) and renames. It is not a lock: a
//! writer that replaces the file between another's last look and its rename is lost.
//! `registry.rs` says so and `tests/registry.rs` measures it for writers started in the same
//! instant. Here the window itself is made, the same way every run, with `ws` itself as the
//! other writer.
//!
//! **The seam.** `seam_record` does for one entry what 0.1.19's writer does, through the
//! crate's public functions alone: the same read (`registry::read`), the same refusals (a
//! registry it does not rewrite; a name another directory holds, `registry::taken`), the
//! same document (`json::write` of `{"version": 1, "workspaces": {...}}`, the entry in its
//! place or last), the same `fs::atomic_write_if` and the same look (`read_fingerprint`, as
//! `registry.rs` computes it). Between that look and the rename it calls `at_look`, which
//! starts the competing `ws` and waits for it to end: the look has already seen the file
//! unchanged, the competitor writes, and the seam's rename then replaces what it wrote. It
//! makes one attempt (0.1.19 makes up to three, each only after a look that saw a change: no
//! case here has its look see one). It carries entries holding `path` and `opened` only, and
//! checks that it does (`carried`). `the_seam_writes_what_record_at_writes` holds it, not
//! paused, to `registry::record_at`'s bytes and answers.
//!
//! **The binary.** `program()`: the released 0.1.19 named by `WS_RACE_REFERENCE_BIN` (its
//! SHA-256 checked against the release's), else this tree's `ws`. From 0.1.20 this tree's
//! takes the registry's lock (`workspace/lock.rs`) and leaves its lock file beside the
//! registry, which the state listings here expect of it and not of 0.1.19; the seam takes
//! no lock, so what a seamed case holds of a writer that does not lock stays true with either.
//!
//! **What is held and what is printed.** A seamed case holds the loss it makes: that stays
//! true of any writer that takes no lock, whatever 0.1.20 does. A measurement prints its
//! counts and holds only what 0.1.19 guarantees: every writer recorded or gave up saying so,
//! the file whole and strict JSON, an entry that was there kept, nothing in it that no writer
//! wrote, no temporary file left. Each observation is one line on stdout beginning
//! `reference: <case>: ` (run with `--nocapture` to see them).
//!
//! **Isolation.** Every `ws` is started from a world closed off from the machine
//! (`only-world-path`, `World::released_command`, so `refuse_unless_isolated` is asked of the
//! environment it really gets), its Python a trap that exits 97 and is never started, its
//! standard input closed. Each is waited for under a limit and, past it or on a failing
//! test's way out, ended through its own `Child` handle and nothing else.

#[path = "support/worlds.rs"]
mod worlds;

use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use worlds::World;
use ws::core::fs;
use ws::workspace::identity;
use ws::workspace::json::{self, Json};
use ws::workspace::registry::{self, Found, Registry};

/// The released 0.1.19's SHA-256, on each system it is released for.
const RELEASED_LINUX: &str = "3156a18be29a6555cea59d76819e7a477987c6f78dad245ee21475a10ee4922b";
const RELEASED_WINDOWS: &str = "3cdf4d0fa6a49b26136d00982117d4cd8d3584b7a4861692594fce995c2bc1ff";

/// When the seam says it opened something: a time no `ws` started now writes.
const SEAM_WHEN: &str = "2026-12-17T12:00:00+00:00";
/// An `opened` from long ago, for an entry whose update is to be seen (or not).
const OLD: &str = "2026-01-01T00:00:00+00:00";

const SEED_NAME: &str = "seed-000000";
/// A registry with one entry, as `ws` writes one.
const SEED: &str = "{\n \"version\": 1,\n \"workspaces\": {\n  \"seed-000000\": {\n   \"path\": \"/seed\",\n   \"opened\": \"2026-01-01T00:00:00+00:00\"\n  }\n }\n}\n";

/// How long one `ws` may take before it is ended by its handle and the test fails.
const LIMIT: Duration = Duration::from_secs(60);

/// What 0.1.19 says when its look saw the file change three times.
const KEPT_CHANGING: &str = "kept being changed";
/// What 0.1.19 says when a name is another directory's.
const TAKEN: &str = "already recorded for another directory";
/// What 0.1.19 says of a registry it does not rewrite.
const LEFT: &str = "is left as it is";
/// The registry's lock file, which 0.1.20 makes beside the registry and 0.1.19 does not.
const LOCK_FILE: &str = "workspaces.lock";

/// The projects every world has, under `home/projects`.
const PROJECTS: [&str; 6] = ["alpha", "beta", "p0", "p1", "p2", "p3"];
/// The ones the measurements open, at most four at once.
const MEASURED: [&str; 4] = ["p0", "p1", "p2", "p3"];

// --- the binary --------------------------------------------------------------------------

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The `ws` under test: the released 0.1.19 that `WS_RACE_REFERENCE_BIN` names (refused
/// unless its SHA-256 is the release's), else this tree's. Said once, with its digest and
/// what it says its version is.
fn program() -> PathBuf {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM
        .get_or_init(|| {
            let (path, which, released) = match std::env::var_os("WS_RACE_REFERENCE_BIN") {
                Some(named) => {
                    let path = PathBuf::from(named);
                    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
                        panic!(
                            "WS_RACE_REFERENCE_BIN: {} cannot be read ({error})",
                            path.display()
                        )
                    });
                    let pinned = if cfg!(windows) {
                        RELEASED_WINDOWS
                    } else {
                        RELEASED_LINUX
                    };
                    assert_eq!(
                        sha256(&bytes),
                        pinned,
                        "WS_RACE_REFERENCE_BIN: {} is not the released 0.1.19 (its SHA-256 is \
                         not the release's)",
                        path.display()
                    );
                    (path, "the released 0.1.19 (WS_RACE_REFERENCE_BIN)", true)
                }
                None => (PathBuf::from(worlds::WS), "this tree's ws", false),
            };
            let digest = sha256(&std::fs::read(&path).unwrap());
            let world = closed_world("binary", "version");
            let said =
                Running::spawn(command(&world, &path, &["--version"], &[]), "--version").finish();
            assert!(said.ok(), "{said:?}");
            let version = said.out.trim().to_string();
            if released {
                assert!(version.starts_with("ws 0.1.19 "), "{version}");
            }
            println!(
                "reference: binary: {which}: {} (sha256 {digest}; it says \"{version}\")",
                path.display()
            );
            path
        })
        .clone()
}

/// A state directory's listing as the program under test leaves it: `names`, and with this
/// tree's `ws` (0.1.20 and later, which locks) the registry's lock file too; the released
/// 0.1.19 makes none. (Its one user, the aliases case, is Unix's.)
#[cfg_attr(not(unix), allow(dead_code))]
fn as_left_by_the_program(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    if std::env::var_os("WS_RACE_REFERENCE_BIN").is_none() {
        names.push(LOCK_FILE.to_string());
        names.sort();
    }
    names
}

// --- worlds and the processes started in them ---------------------------------------------

/// A world closed off from the machine, with six projects, three plain directories
/// elsewhere, no hand-back file (each `ws open --cd` prints its `cd`) and a Python trap.
fn closed_world(case: &str, side: &str) -> World {
    World::build("race", &format!("{case}-{side}"), &|world: &World| {
        world.write("only-world-path", "");
        world.write("no-ws-out", "");
        world.stand_in("python-trap");
        world.write("fake/python-trap.exit", "97\n");
        for name in PROJECTS {
            world.project(&format!("home/projects/{name}"));
        }
        for name in ["x", "other", "wa", "wb"] {
            std::fs::create_dir_all(elsewhere(world, name)).unwrap();
        }
    })
}

fn project_dir(world: &World, name: &str) -> PathBuf {
    world.root.join("home").join("projects").join(name)
}

fn elsewhere(world: &World, name: &str) -> PathBuf {
    world.root.join("home").join("elsewhere").join(name)
}

fn text(path: &Path) -> String {
    path.to_str()
        .expect("a world's paths are Unicode")
        .to_string()
}

/// The session name `ws` gives the directory `dir` under `label`.
fn session_of(dir: &Path, label: &str) -> String {
    identity::session_name(dir, OsStr::new(label)).unwrap()
}

fn registry_file(world: &World) -> PathBuf {
    world.root.join("state").join("workspaces.json")
}

fn open(name: &str) -> [&str; 4] {
    ["open", "--cd", "--", name]
}

/// `program` in `world` with `args`, the Python it could start a trap, and `more` set on top
/// of the world's environment (and the isolation asked again of what it then gets).
fn command(world: &World, program: &Path, args: &[&str], more: &[(&str, &Path)]) -> Command {
    let trap = world.stand_in("python-trap");
    let words: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut command = world.released_command(program, &trap, "zsh", &words);
    for (name, value) in more {
        command.env(name, value);
    }
    // (Asked again of the environment as it now is: `World::command`'s rule.)
    world.refuse_unless_isolated(&command);
    command
}

/// The `ws` under test started in `world`.
fn start(world: &World, args: &[&str]) -> Running {
    start_with(world, args, &[])
}

fn start_with(world: &World, args: &[&str], more: &[(&str, &Path)]) -> Running {
    Running::spawn(command(world, &program(), args, more), &args.join(" "))
}

/// A process of this test's own, with its deadline.
struct Running {
    child: Child,
    what: String,
    deadline: Instant,
}

/// What a process came to.
#[derive(Debug)]
struct Ended {
    what: String,
    code: Option<i32>,
    out: String,
    err: String,
}

impl Ended {
    fn ok(&self) -> bool {
        self.code == Some(0)
    }

    fn say(&self) -> String {
        format!("`ws {}` exited {:?}", self.what, self.code)
    }
}

fn drain(pipe: Option<impl std::io::Read>) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_string(&mut text);
    }
    text
}

impl Running {
    fn spawn(mut command: Command, what: &str) -> Running {
        let child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("`ws {what}` could not be started: {error}"));
        Running {
            child,
            what: what.to_string(),
            deadline: Instant::now() + LIMIT,
        }
    }

    /// What it came to, or `None` while it runs. Past its deadline it is ended through its
    /// own handle, and the test fails.
    fn poll(&mut self) -> Option<Ended> {
        match self
            .child
            .try_wait()
            .expect("a child of this test's can be asked")
        {
            Some(status) => Some(Ended {
                what: self.what.clone(),
                code: status.code(),
                out: drain(self.child.stdout.take()),
                err: drain(self.child.stderr.take()),
            }),
            None if Instant::now() > self.deadline => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!(
                    "`ws {}` did not end within {} s: ended through its own handle",
                    self.what,
                    LIMIT.as_secs()
                );
            }
            None => None,
        }
    }

    fn finish(mut self) -> Ended {
        loop {
            if let Some(ended) = self.poll() {
                return ended;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Running {
    /// Only on a failing test's way out: a process of this test's still running is ended
    /// through its own handle.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

// --- the seam: a writer that does not lock, paused between its look and its rename ----------

/// (session name, path, opened): an entry as `ws` writes one.
type Entry = (String, String, String);

/// What the seam's write came to.
#[derive(Debug, PartialEq, Eq)]
enum Seam {
    /// Its look saw the file unchanged, and it renamed over whatever was there by then.
    Replaced,
    /// Its look saw a change, and it replaced nothing (0.1.19 would then try again).
    SawAChange,
}

/// The fingerprint of the file as it is now, as `registry.rs`'s `read_fingerprint` takes it.
fn read_fingerprint(file: &Path) -> fs::Fingerprint {
    match std::fs::read(file) {
        Ok(bytes) => fs::fingerprint(file, Some(&bytes)),
        Err(_) => fs::fingerprint(file, None),
    }
}

/// `{"version": 1, "workspaces": {...}}` as `registry.rs`'s `bytes()` lays it out.
fn document(entries: &[Entry]) -> String {
    let workspaces = entries
        .iter()
        .map(|(name, path, opened)| {
            (
                name.clone(),
                Json::Object(vec![
                    ("path".to_string(), Json::String(path.clone())),
                    ("opened".to_string(), Json::String(opened.clone())),
                ]),
            )
        })
        .collect();
    json::write(&Json::Object(vec![
        ("version".to_string(), Json::Number("1".to_string())),
        ("workspaces".to_string(), Json::Object(workspaces)),
    ]))
    .unwrap()
}

/// Every entry of a whole registry, which must hold `path` and `opened` only: the document
/// rebuilt from them is the file read, byte for byte (so the seam drops nothing).
fn carried(file: &Path, registry: &Registry, seen: &fs::Fingerprint) -> Vec<Entry> {
    let entries: Vec<Entry> = registry
        .names()
        .map(|name| {
            let path = registry
                .path_of(name)
                .flatten()
                .unwrap_or_else(|| panic!("the seam carries entries with a path ({name})"));
            let opened = registry
                .opened_of(name)
                .unwrap_or_else(|| panic!("the seam carries entries with `opened` ({name})"));
            (name.to_string(), path.to_string(), opened.to_string())
        })
        .collect();
    let on_disk = std::fs::read(file).unwrap();
    assert_eq!(
        &fs::fingerprint(file, Some(&on_disk)),
        seen,
        "the registry changed under the seam's own read"
    );
    assert_eq!(
        document(&entries).as_bytes(),
        on_disk.as_slice(),
        "the seam would not carry this registry faithfully"
    );
    entries
}

/// Record `session` for `path`, opened at `opened`, in the registry at `file`, as 0.1.19's
/// writer does it once; `at_look` is called after the look and before the rename.
fn seam_record(
    file: &Path,
    session: &str,
    path: &str,
    opened: &str,
    at_look: &mut dyn FnMut(),
) -> Result<Seam, String> {
    let (found, seen) = registry::read(file);
    let mut entries = match found {
        Found::Absent => Vec::new(),
        Found::Whole(registry) => carried(file, &registry, &seen),
        Found::Refused(why) => {
            return Err(format!(
                "the workspace registry ({}) {LEFT}: {why}",
                file.display()
            ));
        }
    };
    match entries.iter_mut().find(|(name, _, _)| name == session) {
        Some((_, recorded, when)) => {
            if recorded != path {
                return Err(registry::taken(session, Some(recorded), path));
            }
            *when = opened.to_string();
        }
        None => entries.push((session.to_string(), path.to_string(), opened.to_string())),
    }
    let bytes = document(&entries).into_bytes();
    let mut looks = 0;
    let mut still = || {
        looks += 1;
        let same = read_fingerprint(file) == seen;
        at_look();
        same
    };
    let replaced = fs::atomic_write_if(file, &bytes, None, &mut still)
        .map_err(|error| format!("could not be written: {error}"))?;
    assert_eq!(looks, 1, "the seam looks once");
    Ok(if replaced {
        Seam::Replaced
    } else {
        Seam::SawAChange
    })
}

// --- what is there --------------------------------------------------------------------------

/// The registry, which must be whole and strict JSON whatever reads it.
fn whole(file: &Path) -> Registry {
    let registry = registry::load(file)
        .unwrap_or_else(|why| panic!("the registry is not whole: {why}"))
        .expect("the registry is there");
    let text = std::fs::read_to_string(file).unwrap();
    serde_json::from_str::<serde_json::Value>(&text).expect("the registry is strict JSON");
    registry
}

fn names(registry: &Registry) -> Vec<String> {
    registry.names().map(str::to_string).collect()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn temporaries(dir: &Path) -> Vec<String> {
    listing(dir)
        .into_iter()
        .filter(|name| name.contains(".ws-tmp-"))
        .collect()
}

/// The trap was never started: every `ws` here did its work itself.
fn no_python(world: &World) {
    assert!(
        !world.root.join("fake").join("python-trap.calls").exists(),
        "a Python was started"
    );
}

fn say(case: &str, line: impl Display) {
    println!("reference: {case}: {line}");
}

/// What `seam_record` came to while `at_look` ran one `ws` to its end: the seam's answer,
/// how the process ended, and the registry as it was the moment it had ended.
fn seamed(
    world: &World,
    file: &Path,
    entry: (&str, &str, &str),
    competitor: &[&str],
    more: &[(&str, &Path)],
    seen: &dyn Fn(&Path) -> Registry,
) -> (Seam, Ended, Registry) {
    let (session, path, opened) = entry;
    let mut during = None;
    let seam = seam_record(file, session, path, opened, &mut || {
        let ended = start_with(world, competitor, more).finish();
        during = Some((ended, seen(file)));
    })
    .unwrap_or_else(|why| panic!("the seam was refused: {why}"));
    let (ended, between) = during.expect("the seam looked");
    assert_eq!(
        seam,
        Seam::Replaced,
        "the seam's look saw the file unchanged"
    );
    (seam, ended, between)
}

// --- the seam itself ---------------------------------------------------------------------------

/// Not paused, the seam leaves byte for byte the file `registry::record_at` leaves for the
/// same operation on an identical copy, and answers as it does (a name another directory
/// holds in the same words; a registry it does not rewrite refused, and left).
#[test]
fn the_seam_writes_what_record_at_writes() {
    const CASE: &str = "the_seam_writes_what_record_at_writes";
    let world = closed_world("seam", "sanity");
    let two = document(&[
        (SEED_NAME.into(), "/seed".into(), OLD.into()),
        ("x-111111".into(), "/x".into(), OLD.into()),
    ]);
    let cases: [(&str, Option<&[u8]>, &str, &str); 7] = [
        ("absent: created", None, "x-111111", "/x"),
        (
            "one entry: another added last",
            Some(SEED.as_bytes()),
            "x-111111",
            "/x",
        ),
        (
            "two entries: the first updated in place",
            Some(two.as_bytes()),
            SEED_NAME,
            "/seed",
        ),
        (
            "two entries: the last updated in place",
            Some(two.as_bytes()),
            "x-111111",
            "/x",
        ),
        (
            "a name another directory holds: refused",
            Some(two.as_bytes()),
            "x-111111",
            "/elsewhere",
        ),
        (
            "not JSON: refused",
            Some(b"this is not JSON\n"),
            "x-111111",
            "/x",
        ),
        (
            "version 2: refused",
            Some(b"{\"version\": 2, \"workspaces\": {}}\n"),
            "x-111111",
            "/x",
        ),
    ];
    for (n, (what, before, session, path)) in cases.into_iter().enumerate() {
        let theirs = world
            .root
            .join("state")
            .join(format!("record-at-{n}"))
            .join("workspaces.json");
        let ours = world
            .root
            .join("state")
            .join(format!("seam-{n}"))
            .join("workspaces.json");
        for file in [&theirs, &ours] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            if let Some(before) = before {
                std::fs::write(file, before).unwrap();
            }
        }
        let said = registry::record_at(&theirs, session, path, SEAM_WHEN, &|_| Ok(()), &mut |_| {});
        let looked = std::cell::Cell::new(0);
        let did = seam_record(&ours, session, path, SEAM_WHEN, &mut || {
            looked.set(looked.get() + 1);
        });
        match (&said, &did) {
            (Ok(()), Ok(Seam::Replaced)) => assert_eq!(looked.get(), 1, "{what}"),
            (Err(their_why), Err(our_why)) => {
                if their_why.contains(TAKEN) {
                    assert_eq!(their_why, our_why, "{what}");
                } else {
                    assert!(
                        their_why.contains(LEFT) && our_why.contains(LEFT),
                        "{what}: {their_why} / {our_why}"
                    );
                }
                assert_eq!(looked.get(), 0, "{what}: a refusal prepared a replacement");
                assert_eq!(std::fs::read(&ours).ok().as_deref(), before, "{what}");
            }
            other => panic!("{what}: record_at and the seam differ: {other:?}"),
        }
        assert_eq!(
            fs::read_bytes(&theirs).unwrap(),
            fs::read_bytes(&ours).unwrap(),
            "{what}: the seam's file is not record_at's"
        );
        // (`record_at` takes the registry's lock from 0.1.20, and the seam takes none: its
        // lock file is left out of the comparison, and nothing else.)
        let theirs_listed: Vec<String> = listing(theirs.parent().unwrap())
            .into_iter()
            .filter(|name| name != LOCK_FILE)
            .collect();
        assert_eq!(theirs_listed, listing(ours.parent().unwrap()), "{what}");
        say(
            CASE,
            format!(
                "{what}: the same bytes and the same answer as record_at ({})",
                if said.is_ok() { "written" } else { "refused" }
            ),
        );
    }
}

// --- the cases -------------------------------------------------------------------------------

/// Two writers of different entries. Seamed: `ws open --cd -- beta` runs whole during the
/// seam's look, exits 0 and prints its `cd`, its entry is in the file when it ends, and the
/// seam's rename then replaces it: beta's entry is lost. Measured: several `ws open --cd`
/// started together, each of a project of its own.
#[test]
fn independent_entries() {
    const CASE: &str = "independent_entries";
    let world = closed_world("independent", "seamed");
    let file = registry_file(&world);
    std::fs::write(&file, SEED).unwrap();
    let x = (
        session_of(&elsewhere(&world, "x"), "x"),
        text(&elsewhere(&world, "x")),
    );
    let beta = session_of(&project_dir(&world, "beta"), "beta");
    let (_, ended, between) = seamed(
        &world,
        &file,
        (&x.0, &x.1, SEAM_WHEN),
        &open("beta"),
        &[],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    assert!(
        ended.out.contains("cd ") && ended.out.contains("beta"),
        "{ended:?}"
    );
    assert!(
        between.path_of(&beta).is_some(),
        "beta's entry was not written: {:?}",
        names(&between)
    );
    let after = whole(&file);
    assert_eq!(after.path_of(SEED_NAME), Some(Some("/seed")));
    assert_eq!(after.path_of(&x.0), Some(Some(x.1.as_str())));
    assert_eq!(after.path_of(&beta), None, "beta's entry is there");
    assert!(temporaries(&world.root.join("state")).is_empty());
    no_python(&world);
    say(
        CASE,
        format!(
            "seamed: {} and printed its cd; when it had ended the file held {:?}; after the \
             seam's rename it holds {:?}: beta's entry is lost",
            ended.say(),
            names(&between),
            names(&after)
        ),
    );
    for at_once in [2, 4] {
        opens_at_once(CASE, at_once, 10, Some(SEED));
    }
}

/// `at_once` `ws open --cd` of projects of their own started together, `rounds` times, into
/// a registry that is `seed` (or none). Held: each exits 0 or gives up saying the file kept
/// being changed; the file whole and strict JSON; the seed kept; nothing in it that no
/// process that exited 0 wrote; no temporary file left. Printed: how many were lost.
fn opens_at_once(case: &str, at_once: usize, rounds: usize, seed: Option<&str>) {
    let world = closed_world(
        &format!("{}-measured", &case[..case.len().min(12)]),
        &at_once.to_string(),
    );
    let file = registry_file(&world);
    let state = world.root.join("state");
    let projects = &MEASURED[..at_once];
    let sessions: Vec<String> = projects
        .iter()
        .map(|name| session_of(&project_dir(&world, name), name))
        .collect();
    let (mut started, mut recorded, mut gave_up, mut lost) = (0, 0, 0, 0);
    for _ in 0..rounds {
        match seed {
            Some(seed) => std::fs::write(&file, seed).unwrap(),
            None if file.exists() => std::fs::remove_file(&file).unwrap(),
            None => {}
        }
        let running: Vec<Running> = projects
            .iter()
            .map(|name| start(&world, &open(name)))
            .collect();
        started += running.len();
        let ended: Vec<Ended> = running.into_iter().map(Running::finish).collect();
        let mut said = Vec::new();
        for (n, ended) in ended.iter().enumerate() {
            if ended.ok() {
                said.push(sessions[n].clone());
            } else {
                assert!(ended.err.contains(KEPT_CHANGING), "{ended:?}");
                gave_up += 1;
            }
        }
        let after = whole(&file);
        if seed.is_some() {
            assert_eq!(
                after.path_of(SEED_NAME),
                Some(Some("/seed")),
                "the seed is gone"
            );
        }
        let present: Vec<String> = names(&after)
            .into_iter()
            .filter(|name| name != SEED_NAME)
            .collect();
        assert!(
            present.iter().all(|name| said.contains(name)),
            "an entry no process wrote: {present:?} (recorded: {said:?})"
        );
        assert!(temporaries(&state).is_empty(), "{:?}", listing(&state));
        recorded += said.len();
        lost += said.iter().filter(|name| !present.contains(name)).count();
    }
    no_python(&world);
    say(
        case,
        format!(
            "measured, {at_once} `ws open --cd` of projects of their own started together, \
             {rounds} rounds, {}: {started} started, {recorded} exited 0, {gave_up} gave up \
             ({KEPT_CHANGING}), {lost} of the {recorded} that exited 0 not in the file afterwards",
            if seed.is_some() {
                "into a registry of one entry"
            } else {
                "into no registry"
            }
        ),
    );
}

/// Two claims for one name. Seamed: the seam claims beta's session name for another
/// directory, and `ws open --cd -- beta` runs whole during its look (exit 0, the name
/// recorded for beta when it ends); afterwards the name is the other directory's, and the
/// next `ws open --cd -- beta` is refused and changes nothing. Control, one after the other:
/// beta first, then the seam's claim is refused and changes nothing.
#[test]
fn two_claims_for_one_name() {
    const CASE: &str = "two_claims_for_one_name";
    // Control, no concurrency.
    let world = closed_world("two-claims", "control");
    let file = registry_file(&world);
    std::fs::write(&file, SEED).unwrap();
    let name = session_of(&project_dir(&world, "beta"), "beta");
    let first = start(&world, &open("beta")).finish();
    assert!(first.ok(), "{first:?}");
    let recorded = whole(&file);
    let beta_path = recorded
        .path_of(&name)
        .flatten()
        .unwrap_or_else(|| panic!("beta is not recorded under {name}: {:?}", names(&recorded)))
        .to_string();
    let before = std::fs::read(&file).unwrap();
    let other = text(&elsewhere(&world, "other"));
    let why = seam_record(&file, &name, &other, SEAM_WHEN, &mut || {
        panic!("a refused claim prepared a replacement")
    })
    .unwrap_err();
    assert!(why.contains(TAKEN), "{why}");
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the file was changed"
    );
    no_python(&world);
    say(
        CASE,
        format!(
            "control, one after the other: {} and recorded {name} for {}; the seam's claim of \
             {name} for {} is then refused ({TAKEN}) and the file is unchanged",
            first.say(),
            world.normalise(&beta_path),
            world.normalise(&other)
        ),
    );

    // Seamed.
    let world = closed_world("two-claims", "seamed");
    let file = registry_file(&world);
    std::fs::write(&file, SEED).unwrap();
    let name = session_of(&project_dir(&world, "beta"), "beta");
    let other = text(&elsewhere(&world, "other"));
    let (_, ended, between) = seamed(
        &world,
        &file,
        (&name, &other, SEAM_WHEN),
        &open("beta"),
        &[],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    let beta_had = between
        .path_of(&name)
        .flatten()
        .expect("beta's open recorded the name")
        .to_string();
    assert_ne!(beta_had, other);
    let after = whole(&file);
    assert_eq!(after.path_of(&name), Some(Some(other.as_str())));
    assert!(temporaries(&world.root.join("state")).is_empty());
    let before = std::fs::read(&file).unwrap();
    let second = start(&world, &open("beta")).finish();
    assert!(!second.ok(), "{second:?}");
    assert!(second.err.contains(TAKEN), "{second:?}");
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the file was changed"
    );
    no_python(&world);
    say(
        CASE,
        format!(
            "seamed: {} with {name} recorded for {} when it ended; after the seam's rename \
             {name} is {}'s",
            ended.say(),
            world.normalise(&beta_had),
            world.normalise(&other)
        ),
    );
    say(
        CASE,
        format!(
            "seamed, then: the next {} ({TAKEN}); the file byte for byte as it was",
            second.say()
        ),
    );
}

/// An entry that is there, updated. (a) The seam adds another entry and `ws open --cd --
/// alpha` runs whole during its look: alpha's `opened` is back to its old value afterwards.
/// (b) The seam updates alpha's `opened`, and `ws open --cd -- beta` runs whole during its
/// look: beta's entry is lost.
#[test]
fn an_existing_entry_updated() {
    const CASE: &str = "an_existing_entry_updated";
    let world = closed_world("existing", "seamed");
    let file = registry_file(&world);
    let alpha = session_of(&project_dir(&world, "alpha"), "alpha");
    let beta = session_of(&project_dir(&world, "beta"), "beta");
    let first = start(&world, &open("alpha")).finish();
    assert!(first.ok(), "{first:?}");
    let alpha_path = whole(&file)
        .path_of(&alpha)
        .flatten()
        .expect("alpha is recorded")
        .to_string();
    // alpha's `opened` made old, by the seam not paused (record_at's bytes, as held above).
    assert_eq!(
        seam_record(&file, &alpha, &alpha_path, OLD, &mut || {}),
        Ok(Seam::Replaced)
    );
    assert_eq!(whole(&file).opened_of(&alpha), Some(OLD));

    // (a)
    let x = (
        session_of(&elsewhere(&world, "x"), "x"),
        text(&elsewhere(&world, "x")),
    );
    let (_, ended, between) = seamed(
        &world,
        &file,
        (&x.0, &x.1, SEAM_WHEN),
        &open("alpha"),
        &[],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    let updated = between
        .opened_of(&alpha)
        .expect("alpha is there")
        .to_string();
    assert_ne!(updated, OLD, "alpha's open did not update its entry");
    let after = whole(&file);
    assert_eq!(
        after.opened_of(&alpha),
        Some(OLD),
        "alpha's update was kept"
    );
    assert_eq!(after.path_of(&x.0), Some(Some(x.1.as_str())));
    say(
        CASE,
        format!(
            "(a) seamed: {} with alpha's opened {updated} when it ended; after the seam's \
             rename alpha's opened is {OLD} again: its update is lost",
            ended.say()
        ),
    );

    // (b)
    let (_, ended, between) = seamed(
        &world,
        &file,
        (&alpha, &alpha_path, SEAM_WHEN),
        &open("beta"),
        &[],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    assert!(between.path_of(&beta).is_some(), "{:?}", names(&between));
    let after = whole(&file);
    assert_eq!(after.opened_of(&alpha), Some(SEAM_WHEN));
    assert_eq!(after.path_of(&beta), None, "beta's entry is there");
    assert_eq!(after.path_of(&x.0), Some(Some(x.1.as_str())));
    assert!(temporaries(&world.root.join("state")).is_empty());
    no_python(&world);
    say(
        CASE,
        format!(
            "(b) seamed: the seam updates alpha's opened; {} with {:?} in the file when it \
             ended; afterwards {:?}: beta's entry is lost",
            ended.say(),
            names(&between),
            names(&after)
        ),
    );
}

/// A registry that is not there yet. Seamed: the seam sees none and creates one; `ws open
/// --cd -- beta` creates it during the seam's look (exit 0); afterwards only the seam's
/// entry is there. Measured: several `ws open --cd` started together into no registry.
///
/// That is the released 0.1.19, and it stays on record. This tree's `ws` (0.3.1 and later, by the
/// owner's approval of 2026-12-29) sees that the seam's own registry lies there and is not in its
/// place yet: `refused_while_another_creates_it`.
#[test]
fn creation() {
    const CASE: &str = "creation";
    let world = closed_world("creation", "seamed");
    let file = registry_file(&world);
    assert!(!file.exists());
    let x = (
        session_of(&elsewhere(&world, "x"), "x"),
        text(&elsewhere(&world, "x")),
    );
    let beta = session_of(&project_dir(&world, "beta"), "beta");
    if std::env::var_os("WS_RACE_REFERENCE_BIN").is_none() {
        refused_while_another_creates_it(CASE, &world, &file, &x, &beta);
    } else {
        let (_, ended, between) = seamed(
            &world,
            &file,
            (&x.0, &x.1, SEAM_WHEN),
            &open("beta"),
            &[],
            &whole,
        );
        assert!(ended.ok(), "{ended:?}");
        assert_eq!(
            names(&between),
            [beta.as_str()],
            "beta's open made the file"
        );
        let after = whole(&file);
        assert_eq!(names(&after), [x.0.as_str()]);
        assert!(temporaries(&world.root.join("state")).is_empty());
        no_python(&world);
        say(
            CASE,
            format!(
                "seamed: the seam saw no registry; {} and made the file holding {:?}; after the \
             seam's rename it holds {:?}: beta's entry is lost",
                ended.say(),
                names(&between),
                names(&after)
            ),
        );
    }
    for at_once in [2, 4] {
        opens_at_once(CASE, at_once, 10, None);
    }
}

/// `creation` with this tree's `ws`: while the seam's new registry is written and not yet in its
/// place, `ws open --cd -- beta` refuses, makes no registry, opens nothing and leaves the seam's file
/// as it is; the seam completes; and the next open records beta beside the seam's entry.
fn refused_while_another_creates_it(
    case: &str,
    world: &World,
    file: &Path,
    x: &(String, String),
    beta: &str,
) {
    let state = world.root.join("state");
    let left = || -> Vec<(String, Vec<u8>)> {
        let read = |name: String| (name.clone(), std::fs::read(state.join(name)).unwrap());
        temporaries(&state).into_iter().map(read).collect()
    };
    let mut during = None;
    let seam = seam_record(file, &x.0, &x.1, SEAM_WHEN, &mut || {
        let before = left();
        let ended = start_with(world, &open("beta"), &[]).finish();
        during = Some((before, ended, file.exists(), left()));
    });
    let (before, ended, was_made, after) = during.expect("the seam looked");
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert_eq!(before.len(), 1, "the seam's own file");
    for says in ["nothing was opened", "was interrupted", &before[0].0] {
        assert!(ended.err.contains(says), "{says}: {ended:?}");
    }
    assert!(!ended.out.contains("cd "), "beta was opened: {ended:?}");
    assert!(!was_made, "another registry was made");
    assert_eq!(after, before, "the seam's file is not as it was");
    assert_eq!(seam, Ok(Seam::Replaced), "the seam did not complete");
    assert_eq!(names(&whole(file)), [x.0.as_str()]);

    let later = start_with(world, &open("beta"), &[]).finish();
    assert!(later.ok() && later.out.contains("cd "), "{later:?}");
    let both = whole(file);
    assert_eq!(both.opened_of(&x.0), Some(SEAM_WHEN));
    assert_eq!(both.path_of(&x.0), Some(Some(x.1.as_str())));
    assert!(both.path_of(beta).is_some(), "{:?}", names(&both));
    assert_eq!(names(&both).len(), 2);
    assert_eq!(temporaries(&state), Vec::<String>::new());
    no_python(world);
    say(
        case,
        format!(
            "seamed: the seam saw no registry; {} and made none; the seam completed; the next \
             open: {}, and the registry holds {:?}: nothing is lost",
            ended.say(),
            later.say(),
            names(&both)
        ),
    );
}

/// A reader while the file is replaced, over and over (`registry::record_at`, 300 times, in a
/// thread of this test's): the reads (`registry::read`) and `ws open --cd -- alpha` started
/// one after another meanwhile. Held on Unix: no read is refused or finds no file, and no
/// open fails but by giving up after three looks. Windows: printed only.
#[test]
fn a_reader_while_the_file_is_replaced() {
    const CASE: &str = "a_reader_while_the_file_is_replaced";
    const REPLACEMENTS: usize = 300;
    let world = closed_world("reader", "replaced");
    let file = registry_file(&world);
    let state = world.root.join("state");
    std::fs::write(&file, SEED).unwrap();
    let wa = text(&elsewhere(&world, "wa"));
    let wb = text(&elsewhere(&world, "wb"));
    let (mut reads, mut found_whole, mut absent, mut refused) = (0usize, 0usize, 0usize, 0usize);
    let mut refusals: Vec<String> = Vec::new();
    let (mut started, mut opened, mut gave_up) = (0usize, 0usize, 0usize);
    let mut others: Vec<String> = Vec::new();
    let mut tally = |ended: Ended| {
        if ended.ok() {
            opened += 1;
        } else if ended.err.contains(KEPT_CHANGING) {
            gave_up += 1;
        } else {
            others.push(format!("{}: {}", ended.say(), ended.err.trim()));
        }
    };
    let (written, writer_gave_up, writer_failed) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let (mut written, mut gave_up, mut failed) = (0usize, 0usize, Vec::new());
            for k in 0..REPLACEMENTS {
                // Two entries in turn, each `opened` in turn: every write changes the file.
                let (session, path) = if k % 2 == 0 {
                    ("wa-000000", &wa)
                } else {
                    ("wb-000000", &wb)
                };
                let opened = if (k / 2) % 2 == 0 { OLD } else { SEAM_WHEN };
                match registry::record_at(&file, session, path, opened, &|_| Ok(()), &mut |_| {}) {
                    Ok(()) => written += 1,
                    Err(why) if why.contains(KEPT_CHANGING) => gave_up += 1,
                    Err(why) => failed.push(why),
                }
                // A pause outside the registry's lock (which `record_at` takes from 0.1.20)
                // between takes: polling is not a queue, and a writer that took it again at
                // once could keep a waiting `ws` to its bound (plan 2.6d, D, fairness).
                std::thread::sleep(Duration::from_millis(5));
            }
            (written, gave_up, failed)
        });
        let mut current: Option<Running> = None;
        loop {
            let done = writer.is_finished();
            if let Some(running) = current.as_mut()
                && let Some(ended) = running.poll()
            {
                tally(ended);
                current = None;
            }
            if done {
                break;
            }
            if current.is_none() {
                current = Some(start(&world, &open("alpha")));
                started += 1;
            }
            reads += 1;
            match registry::read(&file).0 {
                Found::Whole(_) => found_whole += 1,
                Found::Absent => absent += 1,
                Found::Refused(why) => {
                    refused += 1;
                    if refusals.len() < 3 {
                        refusals.push(why);
                    }
                }
            }
        }
        if let Some(running) = current.take() {
            tally(running.finish());
        }
        writer.join().expect("the writer thread")
    });
    let after = whole(&file);
    let left = temporaries(&state);
    no_python(&world);
    say(
        CASE,
        format!(
            "{REPLACEMENTS} replacements by record_at: {written} written, {writer_gave_up} gave \
             up ({KEPT_CHANGING}), {} failed otherwise {writer_failed:?}",
            writer_failed.len()
        ),
    );
    say(
        CASE,
        format!(
            "{reads} reads meanwhile: {found_whole} whole, {absent} found no file, {refused} \
             refused {refusals:?}"
        ),
    );
    say(
        CASE,
        format!(
            "{started} `ws open --cd -- alpha` started one after another meanwhile: {opened} \
             exited 0, {gave_up} gave up ({KEPT_CHANGING}), {} failed otherwise {others:?}",
            others.len()
        ),
    );
    say(
        CASE,
        format!(
            "afterwards: {:?}, temporary files left {left:?}",
            names(&after)
        ),
    );
    if cfg!(unix) {
        assert_eq!(
            (absent, refused),
            (0, 0),
            "a read found no file or was refused"
        );
        assert!(others.is_empty(), "{others:?}");
        assert!(writer_failed.is_empty(), "{writer_failed:?}");
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(after.path_of(SEED_NAME), Some(Some("/seed")));
    }
}

/// A registry 0.1.19 does not rewrite, met by four `ws open --cd` at once: each refused with
/// the registry left as it is, the file byte for byte as it was, and nothing else (no
/// temporary file) in the state directory.
#[test]
fn malformed_and_incompatible() {
    const CASE: &str = "malformed_and_incompatible";
    let world = closed_world("malformed", "four");
    let file = registry_file(&world);
    let state = world.root.join("state");
    let contents: [(&str, &[u8]); 5] = [
        ("not JSON", b"this is not JSON\n"),
        ("an empty file", b""),
        ("version 2", b"{\"version\": 2, \"workspaces\": {}}\n"),
        (
            "an unknown top-level member",
            b"{\"version\": 1, \"workspaces\": {}, \"future\": 1}\n",
        ),
        (
            "an entry that is not a table",
            b"{\"version\": 1, \"workspaces\": {\"a\": \"text\"}}\n",
        ),
    ];
    for (what, content) in contents {
        std::fs::write(&file, content).unwrap();
        let listed = listing(&state);
        let running: Vec<Running> = MEASURED
            .iter()
            .map(|name| start(&world, &open(name)))
            .collect();
        let ended: Vec<Ended> = running.into_iter().map(Running::finish).collect();
        for ended in &ended {
            assert!(!ended.ok(), "{what}: {ended:?}");
            assert!(ended.err.contains(LEFT), "{what}: {ended:?}");
        }
        assert_eq!(
            std::fs::read(&file).unwrap(),
            content,
            "{what}: the file was changed"
        );
        assert_eq!(
            listing(&state),
            listed,
            "{what}: something else is in the state directory"
        );
        let codes: Vec<Option<i32>> = ended.iter().map(|ended| ended.code).collect();
        say(
            CASE,
            format!(
                "{what}: 4 `ws open --cd` at once, exits {codes:?}, each \"{LEFT}\"; the file \
                 byte for byte as it was; the state directory holds {listed:?}"
            ),
        );
    }
    no_python(&world);
}

/// Two spellings of one state directory (`state`, and `state-alias`, a link to it). (a) The
/// seam writes through the alias while `ws open --cd -- beta` writes the real one: one
/// file, beta's entry lost. (b) `ws resume --note` given the alias writes its note and its
/// entry in the real directory while the seam writes through the real path: the note kept,
/// the entry lost.
#[cfg(unix)]
#[test]
fn aliases_of_the_state_directory() {
    const CASE: &str = "aliases_of_the_state_directory";
    let world = closed_world("aliases", "seamed");
    let state = world.root.join("state");
    let alias = world.root.join("state-alias");
    std::os::unix::fs::symlink("state", &alias).unwrap();
    let real_file = state.join("workspaces.json");
    let alias_file = alias.join("workspaces.json");
    let x = (
        session_of(&elsewhere(&world, "x"), "x"),
        text(&elsewhere(&world, "x")),
    );
    let beta = session_of(&project_dir(&world, "beta"), "beta");

    // (a)
    std::fs::write(&real_file, SEED).unwrap();
    let (_, ended, between) = seamed(
        &world,
        &alias_file,
        (&x.0, &x.1, SEAM_WHEN),
        &open("beta"),
        &[("WS_STATE_DIR", &state)],
        &|_| whole(&real_file),
    );
    assert!(ended.ok(), "{ended:?}");
    assert!(between.path_of(&beta).is_some(), "{:?}", names(&between));
    let after = whole(&real_file);
    assert_eq!(after.path_of(&beta), None, "beta's entry is there");
    assert_eq!(after.path_of(&x.0), Some(Some(x.1.as_str())));
    assert_eq!(
        listing(&state),
        as_left_by_the_program(&["workspaces.json"])
    );
    assert!(
        std::fs::symlink_metadata(&alias)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    say(
        CASE,
        format!(
            "(a) the seam through state-alias, {} with WS_STATE_DIR the real state: the file \
             held {:?} when it ended; afterwards state/ holds {:?} and the one registry {:?}: \
             beta's entry is lost",
            ended.say(),
            names(&between),
            listing(&state),
            names(&after)
        ),
    );

    // (b)
    std::fs::write(&real_file, SEED).unwrap();
    let (_, ended, between) = seamed(
        &world,
        &real_file,
        (&x.0, &x.1, SEAM_WHEN),
        &["resume", "--note", "a note", "beta"],
        &[("WS_STATE_DIR", &alias)],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    assert!(ended.out.contains("Note saved"), "{ended:?}");
    assert!(between.path_of(&beta).is_some(), "{:?}", names(&between));
    let note = state.join("notes").join(format!("{beta}.txt"));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "a note");
    let after = whole(&real_file);
    assert_eq!(after.path_of(&beta), None, "beta's entry is there");
    assert_eq!(
        listing(&state),
        as_left_by_the_program(&["notes", "workspaces.json"])
    );
    assert!(temporaries(&state).is_empty());
    no_python(&world);
    say(
        CASE,
        format!(
            "(b) {} with WS_STATE_DIR state-alias, the seam through the real state: the note \
             is at state/notes/{beta}.txt (state/notes holds {:?}); the registry held {:?} \
             when it ended and holds {:?} afterwards: the note is kept and beta's entry is lost",
            ended.say(),
            listing(&state.join("notes")),
            names(&between),
            names(&after)
        ),
    );
}

/// A note and an open. (a) The seam records alpha's open while `ws resume --note n beta`
/// runs whole during its look: the note is there, beta's entry is not. (b) The seam claims
/// beta's session name for another directory while the same note is written: the note
/// stands under a name the registry gives another directory.
#[test]
fn a_note_and_an_open() {
    const CASE: &str = "a_note_and_an_open";
    // (a)
    let world = closed_world("note", "independent");
    let file = registry_file(&world);
    std::fs::write(&file, SEED).unwrap();
    let alpha = session_of(&project_dir(&world, "alpha"), "alpha");
    let alpha_path = text(&project_dir(&world, "alpha"));
    let beta = session_of(&project_dir(&world, "beta"), "beta");
    let (_, ended, between) = seamed(
        &world,
        &file,
        (&alpha, &alpha_path, SEAM_WHEN),
        &["resume", "--note", "n", "beta"],
        &[],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    assert!(ended.out.contains("Note saved"), "{ended:?}");
    let note = world
        .root
        .join("state")
        .join("notes")
        .join(format!("{beta}.txt"));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "n");
    assert!(between.path_of(&beta).is_some(), "{:?}", names(&between));
    let after = whole(&file);
    assert_eq!(after.path_of(&beta), None, "beta's entry is there");
    assert_eq!(after.path_of(&alpha), Some(Some(alpha_path.as_str())));
    assert!(temporaries(&world.root.join("state")).is_empty());
    no_python(&world);
    say(
        CASE,
        format!(
            "(a) the seam records alpha; {} (\"{}\"): notes/{beta}.txt holds \"n\"; the \
             registry held {:?} when it ended and holds {:?} afterwards: beta's entry is lost, \
             its note kept",
            ended.say(),
            ended.out.trim(),
            names(&between),
            names(&after)
        ),
    );

    // (b)
    let world = closed_world("note", "same-name");
    let file = registry_file(&world);
    std::fs::write(&file, SEED).unwrap();
    let beta = session_of(&project_dir(&world, "beta"), "beta");
    let other = text(&elsewhere(&world, "other"));
    let (_, ended, between) = seamed(
        &world,
        &file,
        (&beta, &other, SEAM_WHEN),
        &["resume", "--note", "n", "beta"],
        &[],
        &whole,
    );
    assert!(ended.ok(), "{ended:?}");
    assert!(ended.out.contains("Note saved"), "{ended:?}");
    let note = world
        .root
        .join("state")
        .join("notes")
        .join(format!("{beta}.txt"));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "n");
    let beta_had = between
        .path_of(&beta)
        .flatten()
        .expect("the note's registry entry was written")
        .to_string();
    assert_ne!(beta_had, other);
    let after = whole(&file);
    assert_eq!(after.path_of(&beta), Some(Some(other.as_str())));
    assert!(temporaries(&world.root.join("state")).is_empty());
    no_python(&world);
    say(
        CASE,
        format!(
            "(b) the seam claims {beta} for {}; {}: notes/{beta}.txt holds \"n\"; {beta} was \
             {}'s when it ended and is {}'s afterwards: the note stands under a name the \
             registry gives another directory",
            world.normalise(&other),
            ended.say(),
            world.normalise(&beta_had),
            world.normalise(&other)
        ),
    );
}
