//! Where records are, and how one is made, saved and read.
//!
//! A record is `<state>/<kind>/<id>/record.json`: a JSON object, written as the Python
//! writes it (`json.dumps(record, indent=2)` and a line break: `core::json`), whole, by a
//! temporary file and a rename, mode 0600, in a directory of its own made 0700.
//!
//! **The id** is `YYYYMMDD-HHMMSS-ffffff-<12 hex digits>`: the time in UTC to the
//! microsecond, which orders records (`latest` is the greatest name), and a suffix that
//! separates two made in the same microsecond. What makes a record its writer's own is not
//! the suffix but the directory's exclusive creation: a name that is taken is never used,
//! and an existing directory is never written into. The suffix comes from the standard
//! library's hashing (`RandomState`, which the operating system seeds), the process id and
//! the clock. That is not a promise of cryptographic randomness, and nothing here needs
//! one: the ids are not secrets. A taken name is tried again with a new suffix, three
//! attempts in all, and only for "already exists"; any other failure ends it at once.
//!
//! **Reading.** Every directory holding a `record.json` is an entry, newest name first. An
//! entry is a record when its file is UTF-8, strict JSON (`core::json::read`: no lone
//! surrogate, no `NaN`, no name twice), an object, and its `id` is its directory's name;
//! otherwise it is unreadable, with the reason. A listing passes over an unreadable entry
//! and says so on stderr. A request for one record never resolves to another: a name that
//! is an unreadable entry's is refused saying so, and `latest` is the newest entry, read or
//! not, so a rerun of `latest` never silently becomes a rerun of an older record (the
//! owner's decision of 2026-12-13, plan section N). Nothing here repairs, rewrites or
//! removes an entry it cannot read.

use std::io;
use std::path::{Path, PathBuf};

use crate::core::json::{self, Json};
use crate::core::{fs, paths};
use crate::workspace::args::python_repr;

/// The two kinds of record, by the directory each is kept in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Runs,
    Bench,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Runs => "runs",
            Kind::Bench => "bench",
        }
    }
}

/// `<state>/<kind>`.
pub fn root(kind: Kind) -> anyhow::Result<PathBuf> {
    Ok(paths::state_dir()?.join(kind.name()))
}

/// How many names are tried for a new record, in all.
pub const ATTEMPTS: usize = 3;

/// A record's directory, just made, and its id (the directory's name).
#[derive(Debug)]
pub struct Made {
    pub dir: PathBuf,
    pub id: String,
}

/// Why a record could not be made: the failure, and the path it was about.
#[derive(Debug)]
pub struct NotMade {
    pub error: io::Error,
    pub path: PathBuf,
}

impl NotMade {
    /// As the Python's `OSError` reads.
    pub fn said(&self) -> String {
        if self.error.raw_os_error().is_some() {
            super::show::os_error(&self.error, &self.path)
        } else {
            self.error.to_string()
        }
    }
}

/// Make a new record's directory under `root` (made private, as are its parents' last).
pub fn create(root: &Path) -> Result<Made, NotMade> {
    create_with(root, &mut || id_at(chrono::Utc::now(), &suffix()))
}

/// `create`, with the names to try given: so a test can make them collide.
pub fn create_with(root: &Path, next_id: &mut dyn FnMut() -> String) -> Result<Made, NotMade> {
    fs::private_dir(root).map_err(|error| NotMade {
        error,
        path: root.to_path_buf(),
    })?;
    let mut taken = Vec::new();
    for _ in 0..ATTEMPTS {
        let id = next_id();
        let dir = root.join(&id);
        match fs::make_private(&dir) {
            Ok(()) => return Ok(Made { dir, id }),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => taken.push(id),
            Err(error) => return Err(NotMade { error, path: dir }),
        }
    }
    Err(NotMade {
        error: io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "no new record could be made in {}: each of {} names was taken ({})",
                root.display(),
                ATTEMPTS,
                taken.join(", ")
            ),
        ),
        path: root.to_path_buf(),
    })
}

/// An id for a record made at `now`: `YYYYMMDD-HHMMSS-ffffff-<suffix>`.
pub fn id_at(now: chrono::DateTime<chrono::Utc>, suffix: &str) -> String {
    format!("{}-{suffix}", now.format("%Y%m%d-%H%M%S-%6f"))
}

/// Twelve hexadecimal digits that are unlikely to repeat: see the module's description.
fn suffix() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u64(CALLS.fetch_add(1, Ordering::Relaxed));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    hasher.write_u128(nanos);
    format!("{:012x}", hasher.finish() & 0xffff_ffff_ffff)
}

/// Whether `name` has the shape of an id this program or the Python makes.
pub fn is_id(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 35
        && bytes.iter().enumerate().all(|(at, b)| match at {
            8 | 15 | 22 => *b == b'-',
            0..=21 => b.is_ascii_digit(),
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(b),
        })
}

/// Write a record into its directory, which must still be there.
pub fn save(dir: &Path, record: &Json) -> io::Result<()> {
    let text = json::write_indented(record, 2).map_err(io::Error::other)?;
    fs::atomic_write_existing(&dir.join("record.json"), text.as_bytes(), Some(fs::PRIVATE))
}

/// A record that was read: its directory's name is its id.
#[derive(Clone, Debug)]
pub struct Record {
    pub id: String,
    pub dir: PathBuf,
    pub value: Json,
}

impl Record {
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.value.get(name)
    }

    /// A member that is text, or nothing.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name).and_then(Json::as_str)
    }
}

/// An entry that is not a record that can be read, and why.
#[derive(Clone, Debug)]
pub struct Unreadable {
    pub name: String,
    pub dir: PathBuf,
    pub why: String,
}

#[derive(Clone, Debug)]
pub enum Entry {
    Record(Record),
    Unreadable(Unreadable),
}

impl Entry {
    pub fn name(&self) -> &str {
        match self {
            Entry::Record(record) => &record.id,
            Entry::Unreadable(entry) => &entry.name,
        }
    }
}

/// Every entry under `root`, greatest name first. No directory is no entries.
pub fn entries(root: &Path) -> Vec<Entry> {
    let Ok(listing) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = listing
        .flatten()
        .filter(|entry| entry.path().join("record.json").symlink_metadata().is_ok())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .collect();
    // As the Python sorts its paths: by name (on Windows, as it compares them, in lower case).
    let key = |name: &str| {
        if cfg!(windows) {
            name.to_lowercase()
        } else {
            name.to_string()
        }
    };
    found.sort_by_key(|entry| std::cmp::Reverse(key(&entry.0)));
    found
        .into_iter()
        .map(|(name, dir)| match read_record(&name, &dir) {
            Ok(value) => Entry::Record(Record {
                id: name,
                dir,
                value,
            }),
            Err(why) => Entry::Unreadable(Unreadable { name, dir, why }),
        })
        .collect()
}

/// The record in `dir`, read again, as it is now: never another.
pub fn read_at(dir: &Path) -> Result<Record, String> {
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    read_record(&name, dir).map(|value| Record {
        id: name,
        dir: dir.to_path_buf(),
        value,
    })
}

fn read_record(name: &str, dir: &Path) -> Result<Json, String> {
    let bytes =
        std::fs::read(dir.join("record.json")).map_err(|error| super::show::errno_words(&error))?;
    let text = String::from_utf8(bytes).map_err(|_| "it is not UTF-8".to_string())?;
    let value = json::read(&text)?;
    if !matches!(value, Json::Object(_)) {
        return Err("it is not a JSON object".to_string());
    }
    match value.get("id") {
        Some(Json::String(id)) if id == name => Ok(value),
        Some(Json::String(_)) => Err("its id is not its directory's name".to_string()),
        _ => Err("it has no id".to_string()),
    }
}

/// The records among `entries`, each unreadable one said on stderr (once, briefly).
pub fn readable(kind: Kind, entries: Vec<Entry>) -> Vec<Record> {
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Record(record) => Some(record),
            Entry::Unreadable(entry) => {
                eprintln!(
                    "ws: passed over the {} record {}: {}",
                    kind.name(),
                    entry.name,
                    entry.why
                );
                None
            }
        })
        .collect()
}

/// The one record `ident` names: `latest`, an id, or the start of one. The refusals are
/// the Python's words where it refuses, and say so where an entry cannot be read.
pub fn find(kind: Kind, entries: &[Entry], ident: &str) -> Result<Record, String> {
    let plain = !ident.is_empty()
        && ident
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !plain {
        return Err("invalid record id".to_string());
    }
    let matching: Vec<&Entry> = if ident == "latest" {
        entries.iter().take(1).collect()
    } else {
        entries
            .iter()
            .filter(|entry| entry.name().starts_with(ident))
            .collect()
    };
    match matching.as_slice() {
        [Entry::Record(record)] => Ok(record.clone()),
        [Entry::Unreadable(entry)] => Err(format!(
            "{}: the {} record {} cannot be read ({}); it is left as it is",
            python_repr(ident),
            kind.name(),
            entry.name,
            entry.why
        )),
        other => Err(format!(
            "{}: expected one {} record, found {}",
            python_repr(ident),
            kind.name(),
            other.len()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ws-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn an_id_has_the_pythons_shape() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-13T10:11:12.000034Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let id = id_at(at, &suffix());
        assert!(id.starts_with("20261213-101112-000034-"), "{id}");
        assert!(is_id(&id), "{id}");
        assert_ne!(suffix(), suffix());
        assert!(!is_id("20260108-030405-000000-notjson00000"));
        assert!(!is_id("20260101-030405-000000-AAAAAAAAAAA1"));
    }

    /// A taken name is tried again with another, three attempts in all; an existing
    /// directory is never used; any failure but "already exists" ends it at once.
    #[test]
    fn a_taken_name_is_never_used_and_three_attempts_are_all() {
        let root = scratch("collide");
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        let mut names = ["a", "b", "c", "d"].into_iter();
        let mut asked = 0;
        let made = create_with(&root, &mut || {
            asked += 1;
            names.next().unwrap().to_string()
        })
        .unwrap();
        assert_eq!((made.id.as_str(), asked), ("c", 3));
        std::fs::create_dir_all(root.join("x")).unwrap();
        let mut asked = 0;
        let error = create_with(&root, &mut || {
            asked += 1;
            "x".to_string()
        })
        .unwrap_err();
        assert_eq!(error.error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(asked, ATTEMPTS);
        // A name that cannot be a directory at all is not tried again.
        let mut asked = 0;
        let error = create_with(&root, &mut || {
            asked += 1;
            "no/such/parent".to_string()
        })
        .unwrap_err();
        assert_ne!(error.error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(asked, 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&root), 0o700);
            assert_eq!(mode(&made.dir), 0o700);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_record_is_written_as_the_python_writes_it_and_only_into_its_own_directory() {
        let root = scratch("save");
        let made = create(&root).unwrap();
        let record = json::read("{\"cwd\": \"/w\", \"id\": \"x\", \"duration\": 1.50}").unwrap();
        save(&made.dir, &record).unwrap();
        assert_eq!(
            std::fs::read_to_string(made.dir.join("record.json")).unwrap(),
            "{\n  \"cwd\": \"/w\",\n  \"id\": \"x\",\n  \"duration\": 1.5\n}\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(made.dir.join("record.json")).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&made.dir).unwrap();
        assert!(save(&made.dir, &record).is_err());
        assert!(!made.dir.exists(), "a directory that went was made again");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn put(root: &Path, name: &str, text: &[u8]) {
        std::fs::create_dir_all(root.join(name)).unwrap();
        std::fs::write(root.join(name).join("record.json"), text).unwrap();
    }

    #[test]
    fn what_cannot_be_read_is_said_and_never_taken_for_another_record() {
        let root = scratch("read");
        put(
            &root,
            "20260101-000000-000000-aaaaaaaaaaa1",
            b"{\"id\": \"20260101-000000-000000-aaaaaaaaaaa1\"}",
        );
        put(
            &root,
            "20260102-000000-000000-aaaaaaaaaaa2",
            b"{\"id\": \"20260102-000000-000000-aaaaaaaaaaa2\"}",
        );
        put(
            &root,
            "20260103-000000-000000-aaaaaaaaaaa3",
            b"{\"id\": \"\\udcff\"}",
        );
        std::fs::create_dir_all(root.join("no-record")).unwrap();
        let all = entries(&root);
        let names: Vec<&str> = all.iter().map(Entry::name).collect();
        assert_eq!(
            names,
            [
                "20260103-000000-000000-aaaaaaaaaaa3",
                "20260102-000000-000000-aaaaaaaaaaa2",
                "20260101-000000-000000-aaaaaaaaaaa1"
            ]
        );
        // `latest` is the newest entry; it cannot be read, so nothing older stands for it.
        let refused = find(Kind::Runs, &all, "latest").unwrap_err();
        assert!(refused.contains("cannot be read"), "{refused}");
        let refused = find(Kind::Runs, &all, "20260103").unwrap_err();
        assert!(refused.contains("cannot be read"), "{refused}");
        assert_eq!(
            find(Kind::Runs, &all, "20260102").unwrap().id,
            "20260102-000000-000000-aaaaaaaaaaa2"
        );
        assert_eq!(
            find(Kind::Runs, &all, "2026010").unwrap_err(),
            "'2026010': expected one runs record, found 3"
        );
        assert_eq!(
            find(Kind::Runs, &all, "../x").unwrap_err(),
            "invalid record id"
        );
        assert_eq!(find(Kind::Runs, &all, "").unwrap_err(), "invalid record id");
        assert_eq!(
            find(Kind::Bench, &[], "latest").unwrap_err(),
            "'latest': expected one bench record, found 0"
        );
        assert_eq!(readable(Kind::Runs, all).len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
