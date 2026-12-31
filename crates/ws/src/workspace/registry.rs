//! The workspace registry (`workspaces.json` in the state directory): which session name
//! was opened for which directory, and when.
//!
//! The format is the Python's, byte for byte (it read and wrote this file until stage 2.6c,
//! and a `ws` of 0.1.19 or older still does): `{"version": 1, "workspaces": {<session>:
//! {"path": …, "opened": …}}}` as `json.dumps(doc, indent=1) + "\n"` writes it (`json.rs`),
//! the time in UTC to the second.
//!
//! What this writer does (the owner's decisions H4, H6, H10, and stage 2.6d's):
//!
//! - **It writes only under the registry's lock** (`lock.rs`, from 0.1.20). `write` is given
//!   the lock held and takes the file from the directory locked, so a lock taken for one
//!   state directory cannot write another's, and nothing in this module writes the file
//!   without one (`record_at` and `record_also_at` take it themselves). The lock is held for
//!   the whole transaction: the read, the caller's checks, the change, the temporary file and
//!   the rename. Two `ws` that both lock no longer lose each other's update: the second waits,
//!   then reads what the first wrote.
//! - **It rewrites only a file it has read whole.** A registry that is damaged, empty, of
//!   another version, of a shape it does not know, with a name written twice, with an
//!   entry that is not a table, with text or a number it cannot carry: left exactly as it
//!   is, and the open refused with what is wrong. Nothing is renamed, kept aside, repaired
//!   or recreated. Only a registry that is not there is created.
//! - **It never takes an entry over.** A name already recorded for another directory is a
//!   refusal, whether that directory is there or not; under the lock this holds across
//!   writers too, since a competing claim is read before this one is decided.
//! - **It looks again before it replaces.** The file's fingerprint is taken when it is
//!   read; the replacement is prepared and written to a temporary file; and immediately
//!   before the rename the file is fingerprinted again, and the lock asked again (its file
//!   still the one held, the state directory still the one established: `Guard::still`).
//!   If the file changed, everything is done again from a fresh read (the caller's checks
//!   included), at most three times in all; then it fails. If the lock's look fails, it
//!   fails at once. It never replaces a file it has not just seen unchanged.
//!
//! What the lock does not cover: a writer that does not take it. A `ws` of 0.1.19 or older,
//! an editor, a restore: the look still catches one that writes before it (the transaction
//! is then done again under the same lock), and one that writes between the look and the
//! rename is lost, as before 0.1.20. Writers of mixed versions at the same moment are
//! outside the lock's guarantee; one after the other, either reads and extends what the
//! other wrote (the format does not change).
//!
//! The history, kept because it is why the lock is there: until 0.1.19 the look was all
//! there was. A writer arriving while another was reading and preparing was always seen;
//! writers started in the same instant each prepared, each looked, each saw the file
//! unchanged, and their renames queued in the filesystem, the last one winning. Four
//! processes started together on Linux lost more than half their entries that way (2.4b,
//! `tests/registry.rs`), and 0.1.19 was measured again with `ws` itself as the writer
//! (`tests/registry_race_reference.rs`). A look after the rename changed nothing, for the
//! same reason. The owner put a lock off until no Python wrote this file (stage 2.6c), and
//! decided its form at stage 2.6d.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::discover;
use super::json::{self, Json};
use super::lock::{self, Guard};
use crate::core::{fs, paths};

/// How many times the file is read, prepared for and looked at again before giving up.
pub const ATTEMPTS: u32 = 3;

/// The registry's file in the state directory.
pub fn file() -> Result<PathBuf, String> {
    paths::state_dir()
        .map(|dir| dir.join("workspaces.json"))
        .map_err(|error| error.to_string())
}

/// A registry read whole: every entry, in the file's order, with every member it has.
#[derive(Clone, Debug, PartialEq)]
pub struct Registry {
    entries: Vec<(String, Vec<(String, Json)>)>,
}

/// What was found where the registry is kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// Nothing is there: a first open creates it.
    Absent,
    Whole(Registry),
    /// Something is there that is not rewritten: why.
    Refused(String),
}

impl Registry {
    /// The directory recorded for a session name, as the text recorded. `None` when the
    /// name is not recorded; `Some(None)` when it is, with no path.
    pub fn path_of(&self, session: &str) -> Option<Option<&str>> {
        self.entries
            .iter()
            .find(|(name, _)| name == session)
            .map(|(_, members)| {
                members
                    .iter()
                    .find(|(name, _)| name == "path")
                    .and_then(|(_, value)| value.as_str())
            })
    }

    /// When a session name was last opened, as the text recorded (a whole registry's
    /// `opened` is text wherever it is there). `None` when the name is not recorded or its
    /// entry has no `opened`.
    pub fn opened_of(&self, session: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(name, _)| name == session)
            .and_then(|(_, members)| {
                members
                    .iter()
                    .find(|(name, _)| name == "opened")
                    .and_then(|(_, value)| value.as_str())
            })
    }

    /// Every session name recorded, in the file's order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    /// Record `session` for `path`, opened at `opened`: in its place when it is already
    /// there for this directory (its other members go, as the Python's writer drops
    /// them), last otherwise. A name recorded for another directory is not taken over.
    /// `also` is other text the caller has established to be this same directory (an
    /// entry written through a link to it, say): an entry holding one of those is this
    /// directory's own, and is rewritten with `path`.
    fn remember(
        &mut self,
        session: &str,
        path: &str,
        also: &[String],
        opened: &str,
    ) -> Result<(), String> {
        let entry = vec![
            ("path".to_string(), Json::String(path.to_string())),
            ("opened".to_string(), Json::String(opened.to_string())),
        ];
        match self.entries.iter_mut().find(|(name, _)| name == session) {
            Some((_, members)) => {
                let recorded = members
                    .iter()
                    .find(|(name, _)| name == "path")
                    .and_then(|(_, value)| value.as_str());
                let same = recorded == Some(path)
                    || recorded.is_some_and(|recorded| also.iter().any(|known| known == recorded));
                if !same {
                    return Err(taken(session, recorded, path));
                }
                *members = entry;
            }
            None => self.entries.push((session.to_string(), entry)),
        }
        Ok(())
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        let workspaces = self
            .entries
            .iter()
            .map(|(name, members)| (name.clone(), Json::Object(members.clone())))
            .collect();
        let doc = Json::Object(vec![
            ("version".to_string(), Json::Number("1".to_string())),
            ("workspaces".to_string(), Json::Object(workspaces)),
        ]);
        json::write(&doc).map(String::into_bytes)
    }
}

/// Why a name recorded for another directory is not taken.
pub fn taken(session: &str, recorded: Option<&str>, path: &str) -> String {
    match recorded {
        Some(recorded) => format!(
            "the workspace name {session} is already recorded for another directory \
             ({recorded}), and {path} would take it over. Nothing was changed. If that \
             entry is stale, remove it from the registry yourself"
        ),
        None => format!(
            "the workspace name {session} is recorded with no directory, so whose it is \
             cannot be told; {path} does not take it over. Nothing was changed"
        ),
    }
}

/// The registry in `bytes`, or why it is not one this program rewrites.
fn interpret(bytes: &[u8]) -> Result<Registry, String> {
    if bytes.is_empty() {
        return Err(
            "it is empty (a file that is there and empty is not a missing one)".to_string(),
        );
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not UTF-8".to_string())?;
    let doc = json::read(text)?;
    // A second reader's opinion: what this reader takes, a standard one takes too.
    if serde_json::from_str::<serde_json::Value>(text).is_err() {
        return Err("it is not JSON".to_string());
    }
    let Json::Object(top) = &doc else {
        return Err("its root is not a table".to_string());
    };
    match doc.get("version") {
        Some(Json::Number(version)) if version == "1" => {}
        Some(Json::Number(version)) => {
            return Err(format!(
                "it is version {version}, and this program writes version 1"
            ));
        }
        Some(_) => return Err("its `version` is not a number".to_string()),
        None => return Err("it has no `version`".to_string()),
    }
    if let Some((name, _)) = top
        .iter()
        .find(|(name, _)| name != "version" && name != "workspaces")
    {
        return Err(format!(
            "it has a member this version does not know (`{name}`), which rewriting would drop"
        ));
    }
    let Some(workspaces) = doc.get("workspaces") else {
        return Err("it has no `workspaces`".to_string());
    };
    let Json::Object(workspaces) = workspaces else {
        return Err("its `workspaces` is not a table".to_string());
    };
    let mut entries = Vec::with_capacity(workspaces.len());
    for (name, entry) in workspaces {
        let Json::Object(members) = entry else {
            return Err(format!("its entry `{name}` is not a table"));
        };
        for known in ["path", "opened"] {
            if let Some((_, value)) = members.iter().find(|(member, _)| member == known)
                && value.as_str().is_none()
            {
                return Err(format!(
                    "its entry `{name}` has a `{known}` that is not text"
                ));
            }
        }
        entries.push((name.clone(), members.clone()));
    }
    Ok(Registry { entries })
}

/// The most that is read of a file that was to be the registry.
const MOST: u64 = 1 << 20;

/// How many entries the registry in `bytes` has, or why it is none.
fn whole(bytes: &[u8]) -> Result<usize, String> {
    interpret(bytes).map(|registry| registry.entries.len())
}

/// Put back the one that a person chose by its `digest`, under the lock. `false`: none is so.
pub fn put_back(digest: &str) -> Result<bool, String> {
    let guard = lock::take(file()?.parent().unwrap_or(Path::new("")))?;
    fs::put_back(&guard.registry(), MOST, &whole, digest)
}

/// How long a reader waits for a writer that may be replacing the registry just now. (On Windows
/// one tries for a second.)
const REPLACED_WITHIN: Duration = Duration::from_millis(1500);

/// `read`, for a reader, which does not hold the lock: it looks again before it says that a
/// replacement was interrupted (`Err`: what follows from that, `so`, and what a person has to know).
/// Where the registry is there, or nothing says that one was, nothing is waited for. Where the state
/// directory is a link to one that is away, that is an error too: nobody can tell what is in it.
pub fn look(file: &Path, so: &str) -> Result<Found, String> {
    let state = file.parent().unwrap_or(Path::new(""));
    if fs::leads_nowhere(state) {
        let state = state.display();
        return Err(format!(
            "the state directory ({state}) leads nowhere that can be used: it is a link, so {so}"
        ));
    }
    let started = Instant::now();
    loop {
        let why = match look_once(file) {
            Ok((found, _)) => return Ok(found),
            Err(why) => why,
        };
        if started.elapsed() >= REPLACED_WITHIN {
            return Err(of_the_registry(file, so, &why));
        }
        while fs::is_gone(file) && started.elapsed() < REPLACED_WITHIN {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

/// What a writer finds under the lock (`guard`), and its fingerprint. `Err`: what follows (`so`)
/// from an interrupted replacement, and what a person has to know.
pub fn under(guard: &Guard, so: &str) -> Result<(Found, fs::Fingerprint), String> {
    look_once(&guard.registry()).map_err(|why| of_the_registry(&guard.shown_registry(), so, &why))
}

/// What is at `file`, and its fingerprint as read (for the look before a replacement).
pub fn read(file: &Path) -> (Found, fs::Fingerprint) {
    look_once(file).unwrap_or_else(|why| (Found::Refused(why), None))
}

/// `read`, where an interrupted replacement is told apart from what is there: `Err`, with what a
/// person has to know. (One that is there again by the time that is worked out is said to be.)
fn look_once(file: &Path) -> Result<(Found, fs::Fingerprint), String> {
    let nothing = || fs::interrupted(file, MOST, &whole).map_or(Ok((Found::Absent, None)), Err);
    match std::fs::symlink_metadata(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return nothing(),
        Err(error) => {
            return Ok((
                Found::Refused(format!("it cannot be looked at: {error}")),
                None,
            ));
        }
        // (Through a link, as the Python reads and replaces it.)
        Ok(meta) if !meta.is_file() && !file.is_file() => {
            return Ok((
                Found::Refused("it is not a file".to_string()),
                fs::fingerprint(file, None),
            ));
        }
        Ok(_) => {}
    }
    Ok(match fs::at_last(|| std::fs::read(file)) {
        Ok(bytes) => {
            let seen = fs::fingerprint(file, Some(&bytes));
            match interpret(&bytes) {
                Ok(registry) => (Found::Whole(registry), seen),
                Err(why) => (Found::Refused(why), seen),
            }
        }
        // Gone between the two looks: it is not there.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return nothing(),
        Err(error) => (Found::Refused(format!("it cannot be read: {error}")), None),
    })
}

fn refused(file: &Path, why: &str) -> String {
    format!(
        "the workspace registry ({}) is left as it is and nothing was opened: {why}. This \
         program rewrites that file whole, so it does not rewrite one it cannot read \
         whole. Put it right or move it away yourself; a registry that is not there is \
         made afresh",
        file.display()
    )
}

/// What follows (`so`), and why, from something that is not as it has to be.
fn of_the_registry(file: &Path, so: &str, why: &str) -> String {
    let file = file.display();
    format!("{so}: of the workspace registry ({file}), {why}")
}

/// What follows for what is listed or looked up from an interrupted registry.
pub const INCOMPLETE: &str = "the list of projects is incomplete";

/// The directories that were opened before, as one look finds them; or why a list has to be called
/// incomplete: also where the registry is there and cannot be read now, or the state directory is a
/// link to one that is away. (A word would name another project then.)
pub fn opened() -> Result<Vec<PathBuf>, String> {
    let Ok(file) = file() else {
        return Ok(Vec::new());
    };
    let why = |error| of_the_registry(&file, INCOMPLETE, &format!("it cannot be read: {error}"));
    directories(&look(&file, INCOMPLETE)?).map_err(why)
}

/// The directories that were opened before. (Of a registry that is not taken whole, what `discover`
/// makes of it.)
pub fn directories(found: &Found) -> std::io::Result<Vec<PathBuf>> {
    Ok(match found {
        Found::Whole(registry) => {
            let path = |name| registry.path_of(name).flatten().unwrap_or_default();
            registry.names().map(path).map(PathBuf::from).collect()
        }
        Found::Refused(_) => discover::paths_in(&discover::read_registry()?),
        Found::Absent => Vec::new(),
    })
}

/// The registry as it is now, for a decision that must not be made on a registry this
/// program would refuse to write: `Ok(None)` when there is none yet.
pub fn load(file: &Path) -> Result<Option<Registry>, String> {
    match look(file, "nothing was opened")? {
        Found::Absent => Ok(None),
        Found::Whole(registry) => Ok(Some(registry)),
        Found::Refused(why) => Err(refused(file, &why)),
    }
}

/// Record `session` for `path` in the registry at `file`, opened at `opened`, under the
/// registry's lock, taken here in the file's own directory (its state directory) and let go
/// before this returns. Only a file named `workspaces.json` is written: the lock's registry is
/// that file of the directory it locks, and any other name would be another file.
///
/// `check` and `meanwhile` are `write`'s, and so is what `Err` means.
pub fn record_at(
    file: &Path,
    session: &str,
    path: &str,
    opened: &str,
    check: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    meanwhile: &mut dyn FnMut(u32),
) -> Result<(), String> {
    record_also_at(file, session, path, &[], opened, check, meanwhile)
}

/// `record_at`, where `also` is other text established to be this same directory.
pub fn record_also_at(
    file: &Path,
    session: &str,
    path: &str,
    also: &[String],
    opened: &str,
    check: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    meanwhile: &mut dyn FnMut(u32),
) -> Result<(), String> {
    if file.file_name() != Some(std::ffi::OsStr::new(lock::REGISTRY)) {
        return Err(format!(
            "{} is not a workspace registry: the registry is the {} of a state directory, and \
             nothing else is written as one. Nothing was changed",
            file.display(),
            lock::REGISTRY
        ));
    }
    let directory = match file.parent() {
        Some(directory) if !directory.as_os_str().is_empty() => directory,
        _ => Path::new("."),
    };
    let guard = lock::take(directory)?;
    write(&guard, session, path, also, opened, check, meanwhile)
}

/// Record `session` for `path`, opened at `opened`, in the registry of the lock `guard`
/// holds (`workspaces.json` in the directory it locked; named as configured in what is said).
/// The one writer of the registry: its whole transaction is made under that lock.
///
/// `also` is other text established to be this same directory. `check` is asked about the
/// registry as just read, every time it is read (a first time, and again after something
/// that does not lock was seen to change it): the caller's own conditions (a name another
/// workspace's session holder would share, say) are judged on what is about to be replaced,
/// not on what was there a moment ago. `meanwhile` is called after the replacement has been
/// prepared and before the file is looked at again; it does nothing outside tests, where it
/// is another writer arriving at that moment.
///
/// `Err` means that nothing was recorded: no session is then started and nothing is handed back to
/// the shell. The file is as some writer left it, unless its replacement itself failed and took the
/// old one away: then the message says what became of the new one.
pub fn write(
    guard: &Guard,
    session: &str,
    path: &str,
    also: &[String],
    opened: &str,
    check: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    meanwhile: &mut dyn FnMut(u32),
) -> Result<(), String> {
    let file = guard.registry();
    let shown = guard.shown_registry();
    for attempt in 1..=ATTEMPTS {
        let (found, seen) = under(guard, "nothing was recorded or opened")?;
        lock::held_for_a_test();
        let mut registry = match found {
            Found::Absent if attempt > 1 => return Err(refused(&shown, "it has gone meanwhile")),
            Found::Absent => {
                check(None)?;
                Registry {
                    entries: Vec::new(),
                }
            }
            Found::Whole(registry) => {
                check(Some(&registry))?;
                registry
            }
            Found::Refused(why) => return Err(refused(&shown, &why)),
        };
        registry.remember(session, path, also, opened)?;
        let bytes = registry.bytes().map_err(|why| refused(&shown, &why))?;
        meanwhile(attempt);
        // The temporary file is written and flushed first; the look is the last thing
        // before the rename: the lock first (a failure there is not tried again), then
        // the file itself.
        let mut lost = None;
        let mut unchanged = || match guard.still() {
            Err(why) => {
                lost = Some(why);
                false
            }
            Ok(()) => read_fingerprint(&file) == seen,
        };
        let (dir, was_there) = (guard.established(), seen.is_some());
        let written = fs::replace([dir; 2], &file, &bytes, None, was_there, &mut unchanged);
        match written {
            Ok(true) => return Ok(()),
            Ok(false) => {
                if let Some(why) = lost {
                    return Err(format!(
                        "{why}, so the workspace registry ({}) was not replaced. Nothing was \
                         opened",
                        shown.display()
                    ));
                }
            }
            Err(error) => {
                return Err(format!(
                    "the workspace registry ({}) could not be written: {error}. Nothing \
                     was opened",
                    shown.display()
                ));
            }
        }
    }
    Err(format!(
        "the workspace registry ({}) kept being changed by something else while this was \
         about to write it ({ATTEMPTS} tries). It was not replaced unseen, and nothing was \
         opened: try again",
        shown.display()
    ))
}

fn read_fingerprint(file: &Path) -> fs::Fingerprint {
    match fs::at_last(|| std::fs::read(file)) {
        Ok(bytes) => fs::fingerprint(file, Some(&bytes)),
        Err(_) => fs::fingerprint(file, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEN: &str = "2026-01-01T00:00:00+00:00";

    fn document(names: &[&str]) -> String {
        let mut workspaces = serde_json::Map::new();
        for name in names {
            let entry = serde_json::json!({"path": format!("/p/{name}"), "opened": WHEN});
            workspaces.insert(name.to_string(), entry);
        }
        serde_json::json!({"version": 1, "workspaces": workspaces}).to_string()
    }

    /// The registry is changed by something else while its replacement is prepared, and is gone when it is
    /// read for the next try (Windows keeps the name of a removed file until the last handle is closed, so
    /// that it need not be gone at the look before): it was there, so no other one is begun.
    #[test]
    fn a_registry_that_goes_between_two_tries_is_not_begun_anew() {
        let dir = fs::Scratch::new("ws-registry-").unwrap();
        let file = dir.0.join(lock::REGISTRY);
        std::fs::write(&file, document(&["alpha", "beta"])).unwrap();
        assert!(matches!(read(&file).0, Found::Whole(_)));
        let to_remove = file.clone();
        fs::cut_short::afterwards(move || std::fs::remove_file(&to_remove).unwrap());
        let mut tries = Vec::new();
        let mut meanwhile = |attempt| {
            tries.push(attempt);
            if attempt == 1 {
                std::fs::write(&file, document(&["alpha", "beta", "other"])).unwrap();
            }
        };
        let ended = record_at(
            &file,
            "gamma",
            "/p/gamma",
            WHEN,
            &|_| Ok(()),
            &mut meanwhile,
        );
        assert!(!file.exists(), "another was begun: {ended:?}");
        assert!(ended.is_err());
        assert_eq!(tries, [1]);
    }

    /// The name goes and comes back, again and again: that is never something there which is no file (it
    /// would not be waited for).
    #[cfg(unix)]
    #[test]
    fn a_registry_that_is_gone_for_an_instant_is_not_called_something_else() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = fs::Scratch::new("ws-registry-").unwrap();
        let (file, aside) = (dir.0.join(lock::REGISTRY), dir.0.join("aside"));
        std::fs::write(&file, document(&["alpha"])).unwrap();
        let is_over = AtomicBool::new(false);
        let wrong = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !is_over.load(Ordering::Relaxed) {
                    std::fs::rename(&file, &aside).unwrap();
                    std::fs::rename(&aside, &file).unwrap();
                }
            });
            let is_wrong =
                |it: &Found| matches!(it, Found::Refused(why) if why.contains("not a file"));
            let wrong = (0..5_000).filter(|_| is_wrong(&read(&file).0)).count();
            is_over.store(true, Ordering::Relaxed);
            wrong
        });
        assert_eq!(wrong, 0);
    }
}
