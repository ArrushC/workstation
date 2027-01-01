//! The baseline store: the last content each managed file had when the live copy and the
//! repo agreed.
//!
//! mise keeps no record of what it deployed for copy and template entries, so a file that
//! differs cannot say which side moved. This store is that record. It is host state, in
//! `<state>/dotfiles`, never in the checkout:
//!
//! ```text
//! baseline.json   {"version": 1, "home": ..., "files": {key: {sha256, entry, at, how}}}
//! blobs/<sha256>  the content itself (a three-way merge needs the base, not its hash)
//! baseline.lock   held only while save() reads, merges and writes the index
//! ```
//!
//! Blobs are copies of files such as `~/.ssh/config`, so the store is private: directories
//! 0700, files 0600, and a store left readable is tightened when it is next opened.
//!
//! Several processes share the store (a hook during an update, a reconcile in another tab),
//! and until the Python implementation is gone some of them are Python. So this writes the
//! index byte for byte as the Python does (`json.dumps(doc, indent=1)`), keeps record fields
//! it does not know, and takes the same lock on the same file. A `Store` keeps its changes
//! in memory; `save` takes the lock, reads the index as it is now, applies just those
//! changes, and lets go. No lock is held between load and save, so none waits on a prompt.
//!
//! An index this cannot use is never overwritten unseen. A damaged one reads as no baselines
//! and is reported; the next save keeps it as `baseline.json.damaged-<time>` and starts a
//! new index, and blobs are kept while such a file exists. One in another format version, or
//! for another home, is read-only here. A blob that is missing, or whose content no longer
//! matches its name, is no baseline.
//!
//! An index that is not there while one that was to replace it is (0.3.1) is no "none yet": a
//! replacement was interrupted. The store is read-only then, no dotfile, source, record or stored
//! content is changed (`refuses`), and a person decides which index is put back. Stored contents
//! are not cleaned up while any other index lies there: it may name them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use super::pyjson;
use crate::core::fs::{self, PRIVATE};
use crate::core::{paths, term, time};

/// The index format this reads and writes.
pub const VERSION: i64 = 1;
/// How long a save, or a load, waits for another process to finish with the index.
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(30);
const LOCK_POLL: Duration = Duration::from_millis(50);

/// One file's record: `sha256` and `entry` always, usually `at` and `how`, and any other
/// field another version wrote, all kept in the order they were read.
pub type Record = Map<String, Value>;

/// A blob's name.
pub use crate::core::fs::digest as sha;

pub(crate) fn is_sha(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What the index on disk is, as far as this version is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexState {
    Ok,
    Missing,
    /// Not JSON, or not the shape this reads: `why` says which.
    Damaged(String),
    /// Written in another format version.
    OtherVersion(String),
    /// Written for another home (a scratch HOME sharing the state directory).
    OtherHome(String),
    Unreadable(String),
    /// Valid, and readable by the Python that also writes it, but holding something this
    /// program cannot keep in memory (a file name that is not UTF-8, `NaN`). It is live data:
    /// never set aside as damaged.
    Unsupported(String),
    /// Not there, but what was to replace it may be: what a person has to know.
    Interrupted(String),
}

impl IndexState {
    /// Why the index cannot be used as it is, when it cannot.
    fn problem(&self) -> &str {
        match self {
            IndexState::Damaged(why)
            | IndexState::OtherVersion(why)
            | IndexState::OtherHome(why)
            | IndexState::Unreadable(why)
            | IndexState::Unsupported(why) => why,
            IndexState::Interrupted(_) => "its replacement was interrupted",
            IndexState::Ok | IndexState::Missing => "",
        }
    }
}

/// The most that is read of a file that was to be the index.
const MOST: u64 = 16 << 20;

/// Whether nothing may be changed now, because the index of this host is gone and what was to
/// replace it may be there, or because that cannot be told: no managed dotfile, source, record or
/// stored content, until a person has decided. So also where the index is there and cannot be read, or
/// nobody knows where it would be. That is said, with what follows from it (`so`). It has to be asked
/// right before each change, and says nothing and does not open the store where the index can be read,
/// whatever is in it, or there is no directory that it could be in.
///
/// Before all that: nothing may be where the home is not known or its path is not valid UTF-8. mise makes text
/// of the path, and would work with the directory of the converted name, which may have a checkout of its own.
pub fn refuses(so: &str) -> bool {
    use IndexState::{Interrupted, Unreadable};
    let is_open = paths::home_string().and_then(|home| {
        let root = paths::state_dir()?.join("dotfiles");
        let is_nowhere = |error: std::io::Error| error.kind() == std::io::ErrorKind::NotADirectory;
        // (Where another program holds it for a moment, the store waits for it.)
        let is_known = std::fs::read(root.join("baseline.json")).map_or_else(is_nowhere, |_| true);
        let is_unsettled = |store: Store| matches!(store.state, Interrupted(_) | Unreadable(_));
        Ok(!is_known && is_unsettled(Store::open(&root, &home)))
    });
    match is_open {
        Ok(false) => return false,
        Ok(true) => {}
        Err(error) => term::warn(&format!("{error:#}")),
    }
    term::fail(&format!(
        "{so}: what is said above has to be settled first. Put that right (a file named there that was to \
         replace the baseline index can also be moved to another directory), and run this again. (WS_BACKED_UP \
         and WS_NO_BACKUP do not change that.)"
    ));
    true
}

pub struct Store {
    root: PathBuf,
    index_path: PathBuf,
    home: String,
    files: Map<String, Value>,
    /// key -> its new record, or `None` when forgotten. Applied over the index at save.
    changes: BTreeMap<String, Option<Record>>,
    /// sha256 -> content not yet written.
    pending: HashMap<String, Vec<u8>>,
    dirty: bool,
    state: IndexState,
    lock_timeout: Duration,
}

impl Store {
    /// The store for this host: `<state>/dotfiles`, for the current home.
    pub fn open_default() -> anyhow::Result<Store> {
        let root = paths::state_dir()?.join("dotfiles");
        Ok(Store::open(&root, &paths::home_string()?))
    }

    /// Open the store at `root` for `home`. An index that cannot be used is reported on
    /// standard error here, once, and reads as no baselines.
    pub fn open(root: &Path, home: &str) -> Store {
        Store::open_waiting(root, home, LOCK_TIMEOUT)
    }

    /// `open`, waiting at most `lock_timeout` for the lock, now and at each save.
    pub fn open_waiting(root: &Path, home: &str, lock_timeout: Duration) -> Store {
        secure(root);
        let mut store = Store::at(root, home, lock_timeout);
        let (state, files) = store.load();
        let index = store.index_path.display().to_string();
        match &state {
            IndexState::Ok => store.files = files,
            IndexState::Missing => {}
            IndexState::Damaged(why) => term::warn(&format!(
                "{index} can't be used ({why}). Until it is replaced every file reads as having \
                 no baseline (?). The next baseline update keeps it as baseline.json.damaged-<time> and \
                 starts a new index; blobs are kept while that file exists."
            )),
            IndexState::OtherVersion(why) => term::warn(&format!(
                "{index} {why}, so baselines are read-only here: nothing is recorded or \
                 removed until this checkout is updated (wsu)."
            )),
            IndexState::Unreadable(why) => term::warn(&format!(
                "can't read {index} ({why}); baselines are read-only until it can be read."
            )),
            IndexState::Unsupported(why) => term::warn(&format!(
                "{index} holds something this ws can't represent ({why}), so baselines are read-only here: \
                 nothing is recorded or removed."
            )),
            IndexState::Interrupted(why) => term::warn(&format!(
                "of the baseline index ({index}), {why}\nUntil then nothing is recorded, removed or \
                 applied. Stored contents that only such a file names stay while it lies there (a ws before \
                 0.3.1 removes them), and are removed once it is moved away and a new index is begun: to \
                 keep them, copy the directory `blobs` too."
            )),
            IndexState::OtherHome(_) => {}
        }
        store.state = state;
        store
    }

    /// The store at `root`, nothing of it read.
    fn at(root: &Path, home: &str, lock_timeout: Duration) -> Store {
        Store {
            root: root.to_path_buf(),
            index_path: root.join("baseline.json"),
            home: home.to_string(),
            files: Map::new(),
            changes: BTreeMap::new(),
            pending: HashMap::new(),
            dirty: false,
            state: IndexState::Missing,
            lock_timeout,
        }
    }

    /// Put back the index that a person chose by its `digest`, under the lock. `false`: none is so.
    pub fn put_back(digest: &str) -> anyhow::Result<bool> {
        let root = paths::state_dir()?.join("dotfiles");
        if fs::is_gone(&root) && !fs::leads_nowhere(&root) {
            return Ok(false); // (and the lock would make it)
        }
        let store = Store::at(&root, &paths::home_string()?, LOCK_TIMEOUT);
        let _lock = store.lock().map_err(anyhow::Error::msg)?;
        fs::put_back(&store.index_path, MOST, &|bytes| store.whole(bytes), digest)
            .map_err(anyhow::Error::msg)
    }

    /// How many records the index in `bytes` has, or why it is none for this home.
    fn whole(&self, bytes: &[u8]) -> Result<usize, String> {
        match self.interpret(bytes) {
            (IndexState::Ok, files) => Ok(files.len()),
            (state, _) => Err(state.problem().to_string()),
        }
    }

    /// For tests: how long `save` waits for the lock.
    pub fn set_lock_timeout(&mut self, timeout: Duration) {
        self.lock_timeout = timeout;
    }

    pub fn state(&self) -> &IndexState {
        &self.state
    }

    /// Nothing can be recorded or removed: the index is another version's, another home's,
    /// unreadable, or was being replaced. (A damaged one is not read-only: the next save
    /// replaces it.)
    pub fn read_only(&self) -> bool {
        matches!(
            self.state,
            IndexState::OtherVersion(_)
                | IndexState::OtherHome(_)
                | IndexState::Unreadable(_)
                | IndexState::Unsupported(_)
                | IndexState::Interrupted(_)
        )
    }

    pub fn foreign(&self) -> bool {
        matches!(self.state, IndexState::OtherHome(_))
    }

    /// Why the index cannot be used as it is, when it cannot.
    pub fn problem(&self) -> &str {
        self.state.problem()
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// The keys with a baseline, in index order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// Every key with its record, in index order.
    pub fn records(&self) -> impl Iterator<Item = (&str, &Record)> {
        self.files
            .iter()
            .filter_map(|(key, record)| Some((key.as_str(), record.as_object()?)))
    }

    /// The store's directory: `<state>/dotfiles`.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The index file.
    pub fn index_path(&self) -> &Path {
        &self.index_path
    }

    pub fn get(&self, key: &str) -> Option<&Record> {
        self.files.get(key).and_then(Value::as_object)
    }

    /// The baseline's content, or `None`: no record, or its blob is missing or no longer
    /// matches its name (then there is no baseline to trust).
    pub fn content(&self, key: &str) -> Option<Vec<u8>> {
        let digest = self.get(key)?.get("sha256")?.as_str()?;
        if let Some(data) = self.pending.get(digest) {
            return Some(data.clone());
        }
        let data = fs::read_bytes(&self.root.join("blobs").join(digest)).ok()??;
        (sha(&data) == digest).then_some(data)
    }

    /// Remember `data` as what `key` last agreed on (written by `save`). False when nothing
    /// changed, or the store is read-only.
    pub fn record(&mut self, key: &str, data: &[u8], entry: &str, how: &str) -> bool {
        if self.read_only() {
            return false;
        }
        let digest = sha(data);
        if let Some(old) = self.get(key)
            && old.get("sha256").and_then(Value::as_str) == Some(&digest)
            && old.get("entry").and_then(Value::as_str) == Some(entry)
            && self.content(key).is_some()
        {
            return false;
        }
        let mut record = Record::new();
        record.insert("sha256".into(), Value::String(digest.clone()));
        record.insert("entry".into(), Value::String(entry.into()));
        record.insert("at".into(), Value::String(time::now_iso()));
        record.insert("how".into(), Value::String(how.into()));
        self.files
            .insert(key.to_string(), Value::Object(record.clone()));
        self.changes.insert(key.to_string(), Some(record));
        self.pending.insert(digest, data.to_vec());
        self.dirty = true;
        true
    }

    pub fn forget(&mut self, key: &str) {
        if !self.read_only() && self.files.shift_remove(key).is_some() {
            self.changes.insert(key.to_string(), None);
            self.dirty = true;
        }
    }

    /// The keys whose record names `entry`.
    pub fn keys_for(&self, entry: &str) -> Vec<String> {
        self.files
            .iter()
            .filter(|(_, record)| record.get("entry").and_then(Value::as_str) == Some(entry))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Write this store's changes over the index as it is now, under the lock. False when
    /// they could not be written; they stay pending, for a later save.
    pub fn save(&mut self) -> bool {
        if !self.dirty || self.read_only() {
            return !self.dirty;
        }
        let _lock = match self.lock() {
            Ok(lock) => lock,
            Err(why) => {
                term::warn(&format!("baselines not saved: {why}"));
                return false;
            }
        };
        let index = self.index_path.display().to_string();
        let (state, mut files) = self.read();
        // (It has gone since it was read here, and this is the last whole copy: it is kept, not put back.)
        let lost = state == IndexState::Missing && self.state == IndexState::Ok;
        if lost {
            files = self.files.clone();
        }
        match &state {
            IndexState::OtherVersion(why) | IndexState::OtherHome(why) => {
                term::warn(&format!("baselines not saved: {index} {why}"));
                return false;
            }
            IndexState::Unsupported(why) => {
                term::warn(&format!(
                    "baselines not saved: {index} holds something this ws can't represent ({why})"
                ));
                return false;
            }
            IndexState::Unreadable(why) => {
                term::warn(&format!(
                    "baselines not saved: {index} is unreadable: {why}"
                ));
                return false;
            }
            IndexState::Interrupted(why) => {
                term::warn(&format!("baselines not saved: of {index}, {why}"));
                return false;
            }
            IndexState::Damaged(_) => {
                let kept = self.damaged_name();
                if let Err(error) = std::fs::rename(&self.index_path, &kept) {
                    term::warn(&format!(
                        "baselines not saved: can't keep the damaged index aside ({error})"
                    ));
                    return false;
                }
                term::warn(&format!(
                    "kept the damaged baseline index as {} and started a new one",
                    kept.display()
                ));
            }
            IndexState::Ok | IndexState::Missing => {}
        }
        for (key, change) in &self.changes {
            match change {
                Some(record) => {
                    files.insert(key.clone(), Value::Object(record.clone()));
                }
                None => {
                    files.shift_remove(key);
                }
            }
        }
        files.sort_keys(); // by code point, as the Python's sorted() on its keys
        if let Err(error) = self.write(&files, state != IndexState::Ok, lost) {
            term::warn(&format!("baselines not saved: {error}"));
            return false;
        }
        self.clean_blobs(&files);
        self.files = files;
        self.changes.clear();
        self.pending.clear();
        self.dirty = false;
        self.state = IndexState::Ok;
        true
    }

    /// Blobs first, then the index that names them: a reader never finds a record without
    /// its content.
    /// Where there was no index (`is_new`), one that is put back meanwhile is not replaced; and where it
    /// is `lost`, this is an error that says where the new one is kept.
    fn write(&self, files: &Map<String, Value>, is_new: bool, lost: bool) -> std::io::Result<()> {
        let blobs = self.root.join("blobs");
        fs::private_dir(&blobs)?;
        let used: HashSet<&str> = digests(files).collect();
        for (digest, data) in &self.pending {
            if !used.contains(digest.as_str()) {
                continue;
            }
            let on_disk = fs::read_bytes(&blobs.join(digest))?;
            if on_disk.is_none_or(|bytes| sha(&bytes) != *digest) {
                fs::atomic_write(&blobs.join(digest), data, Some(PRIVATE))?; // missing, or altered
            }
        }
        let mut doc = Map::new();
        doc.insert("version".into(), Value::from(VERSION));
        doc.insert("home".into(), Value::String(self.home.clone()));
        doc.insert("files".into(), Value::Object(files.clone()));
        let mut text = python_json(&Value::Object(doc));
        text.push('\n');
        let mut still = || !is_new || !(lost || self.index_path.exists());
        let (dirs, to) = ([&*self.root; 2], &self.index_path);
        match fs::replace(dirs, to, text.as_bytes(), Some(PRIVATE), lost, &mut still)? {
            true => Ok(()),
            false => Err(std::io::Error::other("there is an index again")),
        }
    }

    /// Remove blobs no record uses, unless another index lies beside this one, or may: a damaged
    /// one, or one that was to replace it (which is said, because nothing else says it). Any blob
    /// may be one of theirs. What is no file with a blob's name is not one (another writer's temporary
    /// file, a link, a person's own) and is left alone; and so is everything where the directory, or the store
    /// that it is in, is a link: it may lead to what is somebody else's.
    fn clean_blobs(&self, files: &Map<String, Value>) {
        let live: HashSet<&str> = digests(files).collect();
        let dir = self.root.join("blobs");
        let Ok(mut unused) = fs::entries(&dir) else {
            return;
        };
        unused.retain(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            is_file && is_sha(&name) && !live.contains(name.as_ref())
        });
        if unused.is_empty() || self.damaged_kept() {
            return;
        }
        let why = match fs::left_beside(&self.index_path).as_deref() {
            _ if self.root.is_symlink() || dir.is_symlink() => "a link leads to them".to_string(),
            Ok([]) => {
                for entry in unused {
                    let _ = std::fs::remove_file(entry.path());
                }
                return;
            }
            Ok([one, ..]) => format!(
                "another index lies beside it and may need them: {}. Once you don't, delete it",
                one.display()
            ),
            Err(why) => why.clone(),
        };
        term::warn(&format!(
            "stored contents that the baseline index does not name are not cleaned up: {why}"
        ));
    }

    /// Whether a damaged index is kept, or may be: a directory that cannot be listed whole is no
    /// "no".
    fn damaged_kept(&self) -> bool {
        let is_one = |entry: &std::fs::DirEntry| {
            let name = entry.file_name();
            name.to_string_lossy().starts_with("baseline.json.damaged-")
        };
        fs::entries(&self.root).map_or(true, |entries| entries.iter().any(is_one))
    }

    fn damaged_name(&self) -> PathBuf {
        let mut kept = self
            .root
            .join(format!("baseline.json.damaged-{}", time::stamp()));
        let mut n = 1;
        while kept.exists() {
            n += 1;
            kept = self
                .root
                .join(format!("baseline.json.damaged-{}-{n}", time::stamp()));
        }
        kept
    }

    /// The index, read under the lock so it never meets a save halfway (on Windows an open
    /// index would also make that save's rename fail). Unlocked when the lock cannot be had.
    ///
    /// Where the index is missing and something that was to replace it may lie there, the lock
    /// says whether a writer is at it just now. Without the lock, one that is then missing is not
    /// taken for "none yet".
    fn load(&self) -> (IndexState, Map<String, Value>) {
        if !self.index_path.exists() {
            let found = self.read();
            if !matches!(found.0, IndexState::Interrupted(_)) {
                return found;
            }
        }
        let lock = self.lock();
        match (self.read(), lock) {
            ((IndexState::Missing, none), Err(why)) => (IndexState::Unreadable(why), none),
            (found, _) => found,
        }
    }

    /// The index as it is on disk.
    fn read(&self) -> (IndexState, Map<String, Value>) {
        let none = Map::new;
        let raw = match fs::at_last(|| std::fs::read(&self.index_path)) {
            Ok(raw) => raw,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && !fs::leads_nowhere(&self.index_path) =>
            {
                let why = fs::interrupted(&self.index_path, MOST, &|bytes| self.whole(bytes));
                return (
                    why.map_or(IndexState::Missing, IndexState::Interrupted),
                    none(),
                );
            }
            Err(error) => return (IndexState::Unreadable(describe(&error)), none()),
        };
        self.interpret(&raw)
    }

    /// What the bytes of an index say.
    fn interpret(&self, raw: &[u8]) -> (IndexState, Map<String, Value>) {
        let none = Map::new;
        let data: Value = match serde_json::from_slice(raw) {
            Ok(data) => data,
            // Damaged only if the Python could not read it either. Text it accepts and this
            // cannot hold (a lone surrogate from a file name that is not UTF-8, NaN) is a
            // valid index: read-only here, and left exactly as it is.
            Err(error) => {
                let python_reads_it = std::str::from_utf8(raw).is_ok_and(pyjson::python_accepts);
                let state = if python_reads_it {
                    IndexState::Unsupported(error.to_string())
                } else {
                    IndexState::Damaged(format!("not JSON: {error}"))
                };
                return (state, none());
            }
        };
        let Value::Object(mut data) = data else {
            return (IndexState::Damaged("not a JSON object".into()), none());
        };
        match data.get("home") {
            None | Some(Value::Null) => {}
            Some(Value::String(home)) if *home == self.home => {}
            Some(other) => {
                let shown = other
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| other.to_string());
                return (
                    IndexState::OtherHome(format!("written for another home ({shown})")),
                    none(),
                );
            }
        }
        // An integer of any size is a version (Python has no upper limit); anything else,
        // `true` and `1.0` included, is no version at all.
        let version = match data.get("version") {
            Some(Value::Number(n)) if is_integer(&n.to_string()) => n.to_string(),
            _ => return (IndexState::Damaged("no format version".into()), none()),
        };
        if version != VERSION.to_string() {
            let shown = version;
            return (
                IndexState::OtherVersion(format!(
                    "is format version {shown}, and this ws reads version {VERSION}"
                )),
                none(),
            );
        }
        let Some(Value::Object(files)) = data.remove("files") else {
            return (IndexState::Damaged("no files table".into()), none());
        };
        for (key, record) in &files {
            let good = record.as_object().is_some_and(|record| {
                record
                    .get("sha256")
                    .and_then(Value::as_str)
                    .is_some_and(is_sha)
                    && record.get("entry").is_some_and(Value::is_string)
            });
            if !good {
                return (
                    IndexState::Damaged(format!("a bad record for '{key}'")),
                    none(),
                );
            }
        }
        (IndexState::Ok, files)
    }

    /// `baseline.lock`, exclusively: `flock` on Unix, a byte-range lock on Windows, on the
    /// file the Python locks the same way, so the two exclude each other. It goes when the
    /// process does, so a crash never leaves the store locked.
    pub fn lock(&self) -> Result<StoreLock, String> {
        self.lock_file("baseline.lock")
    }

    /// The same for two `ws reconcile` that change dotfiles: one after another. (Held while mise writes one,
    /// and while the index is saved under its own lock. An apply does not take it, nor does one that has
    /// mise change some lines of a file.)
    pub fn lock_changes(&self) -> Result<StoreLock, String> {
        self.lock_file("reconcile.lock")
    }

    fn lock_file(&self, name: &str) -> Result<StoreLock, String> {
        let path = self.root.join(name);
        let open = || -> std::io::Result<File> {
            fs::private_dir(&self.root)?;
            let mut options = std::fs::OpenOptions::new();
            options.read(true).write(true).create(true).truncate(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(PRIVATE);
            }
            options.open(&path)
        };
        let file = open().map_err(|error| format!("can't open {} ({error})", path.display()))?;
        let deadline = Instant::now() + self.lock_timeout;
        loop {
            let why = match file.try_lock() {
                Ok(()) => return Ok(StoreLock { file }),
                Err(std::fs::TryLockError::WouldBlock) => "another ws held".to_string(),
                // Tried again until the deadline, as the Python does with any error here.
                Err(std::fs::TryLockError::Error(error)) => format!("no lock ({error}) on"),
            };
            if Instant::now() > deadline {
                return Err(format!(
                    "{why} {} for {:.0}s",
                    path.display(),
                    self.lock_timeout.as_secs_f64()
                ));
            }
            std::thread::sleep(LOCK_POLL);
        }
    }
}

/// The store's lock, held until dropped.
pub struct StoreLock {
    file: File,
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// `-?digits`, as JSON writes an integer.
fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn digests(files: &Map<String, Value>) -> impl Iterator<Item = &str> {
    files
        .values()
        .filter_map(|record| record.get("sha256").and_then(Value::as_str))
}

fn describe(error: &std::io::Error) -> String {
    // The operating system's own words, without Rust's "(os error N)".
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_string()
}

/// Tighten a store written before it was private (0755 directories, 0644 files). The root
/// goes last, so an interrupted pass runs again; symbolic links are never followed.
pub fn secure(root: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let loose = |path: &Path| {
            std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o077 != 0)
        };
        // (Nor is anything touched in a directory that has only the name of a store: a checkout has a `dotfiles`.)
        let ours = ["baseline.json", "blobs", "backups"];
        if !ours.iter().any(|name| root.join(name).exists()) || !loose(root) {
            return;
        }
        fn walk(dir: &Path) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    walk(&path);
                    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
                } else {
                    let _ =
                        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(PRIVATE));
                }
            }
        }
        walk(root);
        // Never fail over this: the next open tries again.
        let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = root;
}

/// `value` as Python's `json.dumps(value, indent=1)` writes it: one space of indent per
/// level, `", "` never (each item on its own line), `": "` after a key, and every character
/// outside printable ASCII as `\uXXXX`. The index must come out the same from both
/// implementations while both write it.
pub fn python_json(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, 0, &mut out);
    out
}

fn write_json(value: &Value, level: usize, out: &mut String) {
    let indent = |out: &mut String, level: usize| out.extend(std::iter::repeat_n(' ', level));
    match value {
        Value::Object(map) if map.is_empty() => out.push_str("{}"),
        Value::Object(map) => {
            out.push_str("{\n");
            for (i, (key, item)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                indent(out, level + 1);
                write_string(key, out);
                out.push_str(": ");
                write_json(item, level + 1, out);
            }
            out.push('\n');
            indent(out, level);
            out.push('}');
        }
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                indent(out, level + 1);
                write_json(item, level + 1, out);
            }
            out.push('\n');
            indent(out, level);
            out.push(']');
        }
        Value::String(text) => write_string(text, out),
        other => out.push_str(&other.to_string()), // numbers, true, false, null
    }
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ws-store-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { dir }
        }
        fn root(&self) -> PathBuf {
            self.dir.join("dotfiles")
        }
        fn index(&self) -> PathBuf {
            self.root().join("baseline.json")
        }
        fn store(&self) -> Store {
            Store::open(&self.root(), "/home/scratch")
        }
        fn blob(&self, data: &[u8]) -> PathBuf {
            self.root().join("blobs").join(sha(data))
        }
        fn damaged(&self) -> Vec<PathBuf> {
            let mut kept: Vec<_> = std::fs::read_dir(self.root())
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("baseline.json.damaged-")
                })
                .collect();
            kept.sort();
            kept
        }
        fn write_index(&self, text: &[u8]) {
            std::fs::create_dir_all(self.root()).unwrap();
            std::fs::write(self.index(), text).unwrap();
        }
        fn index_keys(&self) -> Vec<String> {
            let doc: Value = serde_json::from_slice(&std::fs::read(self.index()).unwrap()).unwrap();
            doc["files"].as_object().unwrap().keys().cloned().collect()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn keys(store: &Store) -> Vec<String> {
        let mut keys: Vec<String> = store.keys().map(str::to_string).collect();
        keys.sort();
        keys
    }

    // --- the format ---------------------------------------------------------------------

    #[test]
    fn index_is_written_as_python_writes_it() {
        let doc: Value = serde_json::from_str(
            r#"{"version": 1, "home": "/h", "files": {"a": {"sha256": "x", "extra": [1, {"k": null}], "t": true}, "empty": {}}, "list": []}"#,
        )
        .unwrap();
        let want = "{\n \"version\": 1,\n \"home\": \"/h\",\n \"files\": {\n  \"a\": {\n   \"sha256\": \"x\",\n   \"extra\": [\n    1,\n    {\n     \"k\": null\n    }\n   ],\n   \"t\": true\n  },\n  \"empty\": {}\n },\n \"list\": []\n}";
        assert_eq!(python_json(&doc), want);
    }

    #[test]
    fn strings_are_escaped_as_python_escapes_them() {
        let text = "q\" b\\ n\n r\r t\t \u{8}\u{c} \u{1f} \u{7f} é ✓ 😀";
        let want = r#""q\" b\\ n\n r\r t\t \b\f \u001f \u007f \u00e9 \u2713 \ud83d\ude00""#;
        assert_eq!(python_json(&Value::String(text.into())), want);
    }

    #[test]
    fn a_saved_index_is_sorted_private_and_ends_with_a_newline() {
        let s = Scratch::new("format");
        let mut store = s.store();
        store.record("zeta", b"z", "~/z", "t");
        store.record("alpha é", b"a", "~/a", "t");
        assert!(store.save());
        let raw = std::fs::read_to_string(s.index()).unwrap();
        assert!(raw.starts_with("{\n \"version\": 1,\n \"home\": \"/home/scratch\",\n \"files\": {\n  \"alpha \\u00e9\": {\n   \"sha256\": \""));
        assert!(raw.ends_with("\n }\n}\n"));
        assert!(raw.find("alpha").unwrap() < raw.find("zeta").unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
            assert_eq!(mode(&s.index()), 0o600);
            assert_eq!(mode(&s.blob(b"z")), 0o600);
            assert_eq!(mode(&s.root()), 0o700);
            assert_eq!(mode(&s.root().join("blobs")), 0o700);
            assert_eq!(mode(&s.root().join("baseline.lock")), 0o600);
        }
    }

    #[test]
    fn unknown_record_fields_survive_a_save_in_their_order() {
        let s = Scratch::new("unknown");
        let digest = "1".repeat(64);
        s.write_index(
            format!(r#"{{"version": 1, "home": "/home/scratch", "files": {{"k": {{"zz": 1, "sha256": "{digest}", "entry": "~/k", "note": "kept"}}}}}}"#)
                .as_bytes(),
        );
        let mut store = s.store();
        store.record("other", b"o", "~/o", "t");
        assert!(store.save());
        let raw = std::fs::read_to_string(s.index()).unwrap();
        assert!(
            raw.contains("  \"k\": {\n   \"zz\": 1,\n   \"sha256\": \""),
            "{raw}"
        );
        assert!(raw.contains("   \"note\": \"kept\"\n  }"), "{raw}");
    }

    #[test]
    fn non_utf8_and_crlf_content_round_trips() {
        let s = Scratch::new("bytes");
        let data = [b'a', b'\r', b'\n', 0xff, 0xfe, 0x00, b'\r', b'\n'];
        let mut store = s.store();
        assert!(store.record("bin", &data, "~/bin", "t"));
        assert_eq!(store.content("bin").unwrap(), data); // pending
        assert!(store.save());
        assert_eq!(s.store().content("bin").unwrap(), data);
        assert_eq!(std::fs::read(s.blob(&data)).unwrap(), data);
    }

    // --- an index that cannot be used (the Python's Damage tests, by name) ---------------

    #[test]
    fn a_damaged_index_is_reported_kept_and_replaced() {
        let s = Scratch::new("damaged");
        let mut good = s.store();
        good.record("old", b"old content\n", "~/old", "t");
        assert!(good.save());
        let old_blob = s.blob(b"old content\n");
        let damaged = br#"{"version": 1, "files": {"old": "#; // cut off mid-write
        s.write_index(damaged);

        let mut store = s.store();
        assert!(matches!(store.state(), IndexState::Damaged(why) if why.starts_with("not JSON")));
        assert_eq!(
            (keys(&store), store.content("old"), store.read_only()),
            (vec![], None, false)
        );
        store.record("new", b"new\n", "~/new", "t");
        assert!(store.save());
        let kept = s.damaged();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read(&kept[0]).unwrap(), damaged); // kept as it was
        assert_eq!(s.index_keys(), ["new"]);
        assert!(old_blob.exists()); // its records can't be read: every blob is kept

        std::fs::remove_file(&kept[0]).unwrap();
        let mut again = s.store();
        again.record("newer", b"newer\n", "~/newer", "t");
        assert!(again.save());
        assert!(!old_blob.exists()); // cleaned up once the kept index is gone
    }

    #[test]
    fn every_shape_ws_cant_use_counts_as_damaged() {
        let s = Scratch::new("shapes");
        let digest = "0".repeat(64);
        let shapes: Vec<Vec<u8>> = vec![
            b"[]".to_vec(),
            b"{}".to_vec(),
            br#"{"version": "1", "files": {}}"#.to_vec(),
            br#"{"version": true, "files": {}}"#.to_vec(),
            br#"{"version": 1.0, "files": {}}"#.to_vec(),
            br#"{"version": 1}"#.to_vec(),
            br#"{"version": 1, "files": []}"#.to_vec(),
            br#"{"version": 1, "files": {"k": {"sha256": "nothex", "entry": "~/k"}}}"#.to_vec(),
            format!(r#"{{"version": 1, "files": {{"k": {{"sha256": "{digest}"}}}}}}"#).into_bytes(),
            format!(
                r#"{{"version": 1, "files": {{"k": {{"sha256": "{}", "entry": "~/k"}}}}}}"#,
                digest.to_uppercase().replace('0', "A")
            )
            .into_bytes(),
            vec![0xff, 0xfe, b' ', b'n', b'o'],
        ];
        for shape in shapes {
            s.write_index(&shape);
            let store = s.store();
            assert!(
                matches!(store.state(), IndexState::Damaged(_)),
                "{:?}",
                String::from_utf8_lossy(&shape)
            );
            assert!(!store.read_only()); // its next save keeps it and starts afresh
        }
    }

    /// What Python reads and this cannot hold is somebody's live index, not a damaged one.
    #[test]
    fn an_index_python_reads_and_this_cannot_is_left_alone() {
        let s = Scratch::new("unsupported");
        let digest = "2".repeat(64);
        let record = format!(r#"{{"sha256": "{digest}", "entry": "~/k"}}"#);
        let indexes = [
            // A file name that is not UTF-8, as Python's json writes it: a lone surrogate.
            format!(
                r#"{{"version": 1, "home": "/home/scratch", "files": {{".config/caf\udce9.conf": {record}}}}}"#
            ),
            format!(
                r#"{{"version": 1, "home": "/home/scratch", "files": {{"k": {record}}}, "extra": NaN}}"#
            ),
            format!(
                r#"{{"version": 1, "home": "/home/scratch", "files": {{"k": {record}}}, "extra": -Infinity}}"#
            ),
        ];
        for index in indexes {
            s.write_index(index.as_bytes());
            let mut store = s.store();
            assert!(
                matches!(store.state(), IndexState::Unsupported(_)),
                "{index}: {:?}",
                store.state()
            );
            assert!(store.read_only());
            assert!(!store.record("mine", b"m", "~/m", "t"));
            store.forget("k");
            assert!(store.save()); // nothing was taken on, so nothing to save
            assert_eq!(std::fs::read(s.index()).unwrap(), index.as_bytes()); // untouched
            assert!(s.damaged().is_empty()); // and never set aside
        }
    }

    #[test]
    fn a_save_meeting_such_an_index_keeps_its_changes_and_the_index() {
        let s = Scratch::new("unsupported-meanwhile");
        let mut store = s.store();
        store.record("mine", b"m", "~/m", "t");
        let theirs = br#"{"version": 1, "home": "/home/scratch", "files": {}, "n": NaN}"#;
        s.write_index(theirs);
        assert!(!store.save());
        assert!(store.dirty());
        assert_eq!(std::fs::read(s.index()).unwrap(), theirs);
        assert!(s.damaged().is_empty());
    }

    #[test]
    fn numbers_this_version_does_not_know_are_written_back_as_python_wrote_them() {
        // In the spellings Python's own encoder produces (it is the only other writer).
        let s = Scratch::new("numbers");
        let digest = "3".repeat(64);
        s.write_index(
            format!(r#"{{"version": 1, "home": "/home/scratch", "files": {{"k": {{"sha256": "{digest}", "entry": "~/k", "a": 1e-07, "b": 18446744073709551616, "c": 9007199254740993.0, "d": -0.0, "e": 1e+300}}}}}}"#).as_bytes(),
        );
        let mut store = s.store();
        assert_eq!(store.state(), &IndexState::Ok);
        store.record("other", b"o", "~/o", "t");
        assert!(store.save());
        let raw = std::fs::read_to_string(s.index()).unwrap();
        for kept in [
            "\"a\": 1e-07,",
            "\"b\": 18446744073709551616,",
            "\"c\": 9007199254740993.0,",
            "\"d\": -0.0,",
            "\"e\": 1e+300\n",
        ] {
            assert!(raw.contains(kept), "{kept} missing from\n{raw}");
        }
    }

    #[test]
    fn a_version_of_any_size_is_a_version() {
        let s = Scratch::new("bigversion");
        s.write_index(
            br#"{"version": 18446744073709551616, "home": "/home/scratch", "files": {}}"#,
        );
        let store = s.store();
        assert!(
            matches!(store.state(), IndexState::OtherVersion(_)),
            "{:?}",
            store.state()
        );
        assert!(store.read_only()); // not damaged: never replaced
    }

    #[test]
    fn another_format_version_is_read_only() {
        let s = Scratch::new("version");
        let digest = "1".repeat(64);
        let doc = format!(
            r#"{{"version": 2, "home": "/home/scratch", "files": {{"k": {{"sha256": "{digest}", "entry": "~/k", "v2": true}}}}}}"#
        );
        s.write_index(doc.as_bytes());
        let mut store = s.store();
        assert_eq!(
            store.problem(),
            "is format version 2, and this ws reads version 1"
        );
        assert!(store.read_only());
        assert!(!store.record("x", b"x", "~/x", "t"));
        store.forget("k");
        assert!(store.save()); // nothing to save
        assert_eq!(std::fs::read(s.index()).unwrap(), doc.as_bytes());
        assert!(s.damaged().is_empty());
    }

    #[test]
    fn a_newer_format_written_meanwhile_is_not_overwritten() {
        let s = Scratch::new("meanwhile");
        let mut store = s.store();
        store.record("x", b"x", "~/x", "t");
        let newer = br#"{"version": 2, "home": "/home/scratch", "files": {}}"#;
        s.write_index(newer);
        assert!(!store.save());
        assert!(store.dirty()); // still pending
        assert_eq!(std::fs::read(s.index()).unwrap(), newer);
    }

    #[test]
    fn store_for_another_home_is_read_only() {
        let s = Scratch::new("home");
        let theirs = br#"{"version": 1, "home": "/home/someone-else", "files": {}}"#;
        s.write_index(theirs);
        let mut store = s.store();
        assert!(store.foreign() && store.read_only());
        assert!(!store.record("x", b"x", "~/x", "t"));
        assert_eq!(std::fs::read(s.index()).unwrap(), theirs);
        // No "home" at all (an index from before it was recorded) is this home's.
        s.write_index(br#"{"version": 1, "files": {}}"#);
        assert_eq!(s.store().state(), &IndexState::Ok);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_index_is_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let s = Scratch::new("unreadable");
        fs::private_dir(&s.root()).unwrap();
        s.write_index(br#"{"version": 1, "files": {}}"#);
        std::fs::set_permissions(s.index(), std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(s.index()).is_ok() {
            return; // running as root: nothing is unreadable
        }
        let store = s.store();
        assert!(matches!(store.state(), IndexState::Unreadable(_)));
        assert!(store.read_only());
    }

    #[test]
    fn a_missing_or_altered_blob_is_no_baseline() {
        let s = Scratch::new("blob");
        let mut store = s.store();
        store.record("rc", b"one\n", "~/.rc", "t");
        assert!(store.save());
        let blob = s.blob(b"one\n");

        std::fs::remove_file(&blob).unwrap();
        assert_eq!(s.store().content("rc"), None); // missing
        std::fs::write(&blob, b"something else\n").unwrap();
        assert_eq!(s.store().content("rc"), None); // altered: not "edited here"

        // Recording the same content again puts the blob back.
        let mut store = s.store();
        assert!(store.record("rc", b"one\n", "~/.rc", "t"));
        assert!(store.save());
        assert_eq!(std::fs::read(&blob).unwrap(), b"one\n");
        // And once it is whole, recording it again changes nothing.
        let mut store = s.store();
        assert!(!store.record("rc", b"one\n", "~/.rc", "t"));
        assert!(!store.dirty());
    }

    #[cfg(unix)]
    #[test]
    fn a_readable_store_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        let s = Scratch::new("tighten");
        let mut store = s.store();
        store.record("k", b"k", "~/k", "t");
        assert!(store.save());
        for (path, loose) in [
            (s.root(), 0o755),
            (s.root().join("blobs"), 0o755),
            (s.index(), 0o644),
            (s.blob(b"k"), 0o644),
        ] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(loose)).unwrap();
        }
        let outside = s.dir.join("outside");
        std::fs::write(&outside, b"not ours").unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&outside, s.root().join("link")).unwrap();

        s.store();
        assert_eq!(
            (mode(&s.root()), mode(&s.root().join("blobs"))),
            (0o700, 0o700)
        );
        assert_eq!((mode(&s.index()), mode(&s.blob(b"k"))), (0o600, 0o600));
        assert_eq!(mode(&outside), 0o644); // a link is never followed
    }

    // --- several stores at once (the Python's Concurrency tests, by name) ----------

    #[test]
    fn two_stores_keep_each_others_updates() {
        let s = Scratch::new("two");
        let mut seed = s.store();
        seed.record("gone", b"gone", "~/gone", "t");
        assert!(seed.save());
        let (mut a, mut b) = (s.store(), s.store());
        a.record("from a", b"a", "~/a", "t");
        a.forget("gone");
        b.record("from b", b"b", "~/b", "t");
        assert!(a.save());
        assert!(b.save()); // b loaded before a saved, and keeps a's changes
        let last = s.store();
        assert_eq!(keys(&last), ["from a", "from b"]);
        assert_eq!(
            (
                last.content("from a").unwrap(),
                last.content("from b").unwrap()
            ),
            (b"a".to_vec(), b"b".to_vec())
        );
        assert_eq!(keys(&b), ["from a", "from b"]); // and now sees them
    }

    #[test]
    fn one_stores_cleanup_spares_anothers_unsaved_blob() {
        let s = Scratch::new("spare");
        let (mut a, mut b) = (s.store(), s.store());
        a.record("k", b"pending in a", "~/k", "t"); // not on disk until a saves
        b.record("other", b"b", "~/b", "t");
        assert!(b.save()); // removes every blob its merged index doesn't use
        assert!(a.save());
        assert_eq!(s.store().content("k").unwrap(), b"pending in a");
    }

    #[test]
    fn no_lock_is_held_between_load_and_save() {
        // A reconcile waiting at a prompt holds changes, not the lock: a hook still saves.
        let s = Scratch::new("nolock");
        let mut waiting = s.store();
        waiting.record("k", b"k", "~/k", "t");
        let mut hook = s.store();
        hook.record("h", b"h", "~/h", "t");
        hook.set_lock_timeout(Duration::from_millis(200));
        assert!(hook.save());
        assert!(waiting.save());
        assert_eq!(keys(&s.store()), ["h", "k"]);
    }

    #[test]
    fn a_held_lock_makes_save_wait_then_give_up_keeping_the_changes() {
        let s = Scratch::new("held");
        let holder = s.store();
        let mut store = s.store();
        store.record("k", b"k", "~/k", "t");
        store.set_lock_timeout(Duration::from_millis(200));
        let started = Instant::now();
        {
            let _held = holder.lock().unwrap();
            assert!(!store.save());
        }
        assert!(started.elapsed() >= Duration::from_millis(200)); // it waited
        assert!(!s.index().exists());
        assert!(store.dirty());
        assert!(store.save()); // still pending: saved once the lock is free
        assert_eq!(s.store().content("k").unwrap(), b"k");
    }

    #[test]
    fn a_write_cut_short_leaves_the_old_index_and_is_cleaned_past() {
        // What a save killed between its temporary file and its rename leaves behind.
        let s = Scratch::new("killed");
        let mut store = s.store();
        store.record("k", b"k", "~/k", "t");
        assert!(store.save());
        let before = std::fs::read(s.index()).unwrap();
        std::fs::write(
            s.root().join(".baseline.json.ws-tmp-99999"),
            b"{\"version\": 1, \"fil",
        )
        .unwrap();
        std::fs::write(
            s.root().join("blobs").join(".deadbeef.ws-tmp-99999"),
            b"half a blo",
        )
        .unwrap();

        let mut next = s.store();
        assert_eq!(next.state(), &IndexState::Ok);
        assert_eq!(std::fs::read(s.index()).unwrap(), before);
        assert_eq!(next.content("k").unwrap(), b"k");
        next.record("n", b"n", "~/n", "t");
        assert!(next.save());
        assert_eq!(keys(&s.store()), ["k", "n"]);
        // Another writer's temporary blob is not this save's to remove.
        assert!(
            s.root()
                .join("blobs")
                .join(".deadbeef.ws-tmp-99999")
                .exists()
        );
    }
}
