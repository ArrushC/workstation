//! Backup sets: the copies ws takes before it overwrites anything.
//!
//! ```text
//! <state>/dotfiles/backups/<YYYYmmdd-HHMMSS>-<reason>[-N]/
//!     home/<path under the home>   repo/<path under the checkout>   abs/<any other path>
//!     MANIFEST.tsv                 original <TAB> backup <TAB> why <TAB> mode, one line a file
//! ```
//!
//! A set is created on first use and claimed by creating its directory, which fails if the
//! name is taken: two processes in the same second never share one. The copies are of files
//! such as `~/.ssh/config`, so directories are 0700 and files 0600; the manifest records the
//! original's mode, which a restore puts back. The fifty newest sets are kept. What is no set (by
//! its name), or is a link, is never removed, and nothing is where `backups` itself is a link.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::core::fs::{self, PRIVATE};
use crate::core::{term, time};

pub const KEEP: usize = 50;
/// Why the pre-apply snapshot kept a file: it changed since the last deploy,
pub const LOCAL_EDIT: &str = "local edit";
/// or it differed from the repo with no baseline to say which side moved.
pub const NO_BASELINE: &str = "no baseline";

pub struct BackupSet {
    base: PathBuf,
    reason: String,
    repo: PathBuf,
    home: PathBuf,
    dir: Option<PathBuf>,
    /// (original, its copy), in the order saved.
    pub saved: Vec<(PathBuf, PathBuf)>,
    /// original -> why it was saved (the last reason, if it was saved twice).
    reasons: BTreeMap<PathBuf, String>,
    /// original -> its mode when saved, as the manifest records it.
    modes: BTreeMap<PathBuf, String>,
}

impl BackupSet {
    /// A set under `store_root/backups`, named for `reason` (`pre-apply`, `reconcile-apply`…).
    /// `repo` and `home` decide where inside the set a file's copy goes.
    pub fn new(store_root: &Path, reason: &str, repo: &Path, home: &Path) -> BackupSet {
        BackupSet {
            base: store_root.join("backups"),
            reason: reason.to_string(),
            repo: repo.to_path_buf(),
            home: home.to_path_buf(),
            dir: None,
            saved: Vec::new(),
            reasons: BTreeMap::new(),
            modes: BTreeMap::new(),
        }
    }

    /// The set's directory, once something has been saved.
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Copy a file into the set: `data` as its content, or the file as it is on disk.
    /// `None` when there was nothing to save. `why` goes in the manifest (`LOCAL_EDIT` or
    /// `NO_BASELINE` for the pre-apply snapshot), so a backup never claims more than was known.
    pub fn save(
        &mut self,
        path: &Path,
        data: Option<&[u8]>,
        why: &str,
    ) -> std::io::Result<Option<PathBuf>> {
        // Refused before anything is written: a manifest line is tab-separated text, so it can
        // name only a path that is valid UTF-8 and has no tab or line break in it. Recording
        // something close to the path instead would point a restore at a file that isn't there.
        let original = manifest_text(path, "the file to back up")?;
        let rel = backup_rel(path, &self.repo, &self.home)?;
        let read;
        let data = match data {
            Some(data) => data,
            None => match fs::read_bytes(path)? {
                Some(bytes) => {
                    read = bytes;
                    &read
                }
                None => return Ok(None),
            },
        };
        let dir = match &self.dir {
            Some(dir) => dir.clone(),
            None => {
                let dir = self.claim()?;
                self.dir = Some(dir.clone());
                prune(&self.base, KEEP);
                dir
            }
        };
        let mut dest = dir.join(&rel);
        // Two different files must never share one copy: the second would overwrite the
        // first's backup. (The same file saved again replaces its own copy, as before.)
        // Windows compares names without case, so `File` and `file` are one copy there:
        // allowed only when they are one file under two spellings, and refused otherwise.
        let same_file = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        match clash(&self.saved, path, &dest, cfg!(windows), same_file) {
            Clash::None => {}
            Clash::SameFile(existing) => dest = existing,
            Clash::Refuse(other) => {
                return Err(invalid(format!(
                    "{} and {} would share one backup copy ({}); refusing to overwrite a backup",
                    other.display(),
                    path.display(),
                    dest.display()
                )));
            }
        }
        let copy = manifest_text(&dest, "the backup copy")?;
        // One level at a time: creating all the parents at once would leave them 0755.
        let mut level = dir.clone();
        if let Some(parent) = rel.parent() {
            for part in parent.components() {
                level.push(part);
                match fs::make_private(&level) {
                    Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                        return Err(error);
                    }
                    _ => {}
                }
            }
        }
        fs::atomic_write(&dest, data, Some(PRIVATE))?;
        let mode = mode_of(path);

        let mut options = std::fs::OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(PRIVATE);
        }
        let mut manifest = options.open(dir.join("MANIFEST.tsv"))?;
        manifest.write_all(format!("{original}\t{copy}\t{why}\t{mode}\n").as_bytes())?;
        // As for the copy itself: a failure that shows only when the data reaches the disk
        // (a full disk, a quota) is found here, before this save is reported as done. A copy
        // the manifest does not list is a backup nobody can find.
        manifest.sync_all()?;

        self.saved.push((path.to_path_buf(), dest.clone()));
        self.reasons.insert(path.to_path_buf(), why.to_string());
        self.modes.insert(path.to_path_buf(), mode);
        Ok(Some(dest))
    }

    /// The mode `original` had when it was saved (`0644`); empty when not recorded.
    pub fn mode(&self, original: &Path) -> &str {
        self.modes.get(original).map(String::as_str).unwrap_or("")
    }

    /// How many files were saved for each reason.
    pub fn counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for why in self.reasons.values() {
            *counts.entry(why.clone()).or_insert(0) += 1;
        }
        counts
    }

    /// Create this set's directory. Creating it is the claim: it fails when the name
    /// exists, and then the next name is tried (a check beforehand would race).
    fn claim(&self) -> std::io::Result<PathBuf> {
        if let Some(store) = self.base.parent() {
            fs::private_dir(store)?;
        }
        fs::private_dir(&self.base)?;
        let name = format!("{}-{}", time::stamp(), self.reason);
        let mut n = 1;
        loop {
            let dir = self.base.join(if n == 1 {
                name.clone()
            } else {
                format!("{name}-{n}")
            });
            match fs::make_private(&dir) {
                Ok(()) => return Ok(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(error) => return Err(error),
            }
        }
    }
}

/// What saving `path` at `dest` would do to the copies already in the set.
#[derive(Debug, PartialEq, Eq)]
enum Clash {
    /// Nothing is in the way, or it is this same path saved again.
    None,
    /// The place is taken by this same file under another spelling: use that copy's path.
    SameFile(PathBuf),
    /// The place is taken by another file, named here.
    Refuse(PathBuf),
}

/// `fold`: the filesystem compares names without case (Windows), so two destinations that
/// differ only in case are one place. Two originals that differ only in case are then
/// usually one file, but not always (a directory can be made case-sensitive), so it is asked
/// (`same_file`) and never assumed.
fn clash(
    saved: &[(PathBuf, PathBuf)],
    path: &Path,
    dest: &Path,
    fold: bool,
    same_file: impl Fn(&Path, &Path) -> bool,
) -> Clash {
    let folded = |path: &Path| path.to_string_lossy().to_lowercase();
    for (original, at) in saved {
        let same_place = at == dest || (fold && folded(at) == folded(dest));
        if !same_place || original == path {
            continue;
        }
        return if fold && folded(original) == folded(path) && same_file(original, path) {
            Clash::SameFile(at.clone())
        } else {
            Clash::Refuse(original.clone())
        };
    }
    Clash::None
}

/// The file's permission bits in octal (`0644`); empty on Windows or when it is gone.
fn mode_of(path: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) => format!("{:04o}", meta.permissions().mode() & 0o7777),
            Err(_) => String::new(),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        String::new()
    }
}

fn invalid(message: String) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
}

/// `path` as a manifest field, exactly: valid UTF-8, with no tab or line break. Anything
/// else cannot be written to the manifest without changing it, so it is an error that says so.
fn manifest_text(path: &Path, what: &str) -> std::io::Result<String> {
    let Some(text) = path.to_str() else {
        return Err(invalid(format!(
            "the path of {what} is not valid UTF-8 ({}), so a backup set cannot record it",
            path.display()
        )));
    };
    if text.contains(['\t', '\n', '\r']) {
        return Err(invalid(format!(
            "the path of {what} contains a tab or a line break ({text:?}), so a backup set cannot record it"
        )));
    }
    Ok(text.to_string())
}

/// Where in a set a file's copy goes: under `repo/` or `home/` by its path relative to them
/// (the checkout first: it lies inside the home), else under `abs/` by its whole path, the
/// Windows drive letter without its colon.
///
/// The path must be absolute and already resolved: one with a `..` in it is refused, because
/// dropping the `..` could send two different files to one copy, and keeping it could put
/// the copy outside the set.
fn backup_rel(path: &Path, repo: &Path, home: &Path) -> std::io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(invalid(format!(
            "{} is not an absolute path, so it cannot be backed up",
            path.display()
        )));
    }
    let (mut rel, rest) = [("repo", repo), ("home", home)]
        .into_iter()
        .find_map(|(prefix, root)| Some((PathBuf::from(prefix), path.strip_prefix(root).ok()?)))
        .unwrap_or((PathBuf::from("abs"), path));
    for part in rest.components() {
        match part {
            Component::Normal(name) => rel.push(name),
            // `C:` becomes `C`, as it always has. Any other prefix (a network share, a
            // verbatim path) has no place in the layout: pushed as it is it would replace the
            // set's own path, and squeezed into a name it could collide with another.
            Component::Prefix(prefix) => match prefix.kind() {
                std::path::Prefix::Disk(letter) => rel.push((letter as char).to_string()),
                _ => {
                    return Err(invalid(format!(
                        "{} is on a network share or uses a path form a backup set has no place for",
                        path.display()
                    )));
                }
            },
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                return Err(invalid(format!(
                    "{} has a `..` in it: a backup needs the file's resolved path",
                    path.display()
                )));
            }
        }
    }
    Ok(rel)
}

/// The command that puts a backup back, with the original's mode when it was recorded (the
/// copy itself is 0600).
pub fn restore_hint(backup: &str, original: &str, mode: &str) -> String {
    if cfg!(windows) {
        // Single quotes: PowerShell expands nothing inside them; a quote is doubled.
        let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
        return format!(
            "Copy-Item -LiteralPath {} -Destination {}",
            quote(backup),
            quote(original)
        );
    }
    let mut hint = crate::core::process::shell_join(&["cp", "--", backup, original]);
    if !mode.is_empty() {
        hint.push_str(" && ");
        hint.push_str(&crate::core::process::shell_join(&[
            "chmod", mode, "--", original,
        ]));
    }
    hint
}

/// Whether `name` is that of a set: the time it was made at, and why.
pub(crate) fn is_set(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    let time = chrono::NaiveDateTime::parse_and_remainder(&name, "%Y%m%d-%H%M%S");
    time.is_ok_and(|(_, reason)| reason.starts_with('-'))
}

/// Keep the `keep` newest sets (their names sort by time) and remove the rest. What has another name is no
/// set, nor is a link; and where the directory, or the store that it is in, is a link, which may lead to what is
/// somebody else's, nothing is removed.
fn prune(base: &Path, keep: usize) {
    let mut sets = set_dirs(base);
    sets.retain(|set| !set.is_symlink() && set.file_name().is_some_and(is_set));
    if sets.len() > keep && base.ancestors().take(2).any(Path::is_symlink) {
        term::warn("old backups are not cleaned up: a link leads to their directory");
    } else if sets.len() > keep {
        sets.truncate(sets.len() - keep);
        for old in sets {
            let _ = std::fs::remove_dir_all(old);
        }
    }
}

/// Every set directory under `base`, oldest first.
fn set_dirs(base: &Path) -> Vec<PathBuf> {
    let mut sets: Vec<PathBuf> = std::fs::read_dir(base)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    sets.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    sets
}

/// One line of a set's manifest. `why` is empty for reconcile's own backups, and `why` and
/// `mode` are empty in sets written before they were recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub original: String,
    pub backup: String,
    pub why: String,
    pub mode: String,
}

/// Every backup set under `store_root`, newest first, with its entries.
pub fn backup_sets(store_root: &Path) -> Vec<(PathBuf, Vec<Entry>)> {
    let mut sets = set_dirs(&store_root.join("backups"));
    sets.reverse();
    sets.into_iter()
        .map(|dir| {
            // Read as bytes: one line that is not UTF-8 must not hide the rest of the set.
            let manifest = std::fs::read(dir.join("MANIFEST.tsv")).unwrap_or_default();
            let manifest = String::from_utf8_lossy(&manifest);
            let entries = manifest
                .lines()
                .filter_map(|line| {
                    let mut parts = line.split('\t').map(str::to_string);
                    let original = parts.next().unwrap_or_default();
                    let backup = parts.next().filter(|b| !b.is_empty())?;
                    Some(Entry {
                        original,
                        backup,
                        why: parts.next().unwrap_or_default(),
                        mode: parts.next().unwrap_or_default(),
                    })
                })
                .collect();
            (dir, entries)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On Windows itself: one file saved under two spellings is one copy, listed twice.
    #[cfg(windows)]
    #[test]
    fn on_windows_one_file_under_two_spellings_is_one_copy() {
        let dir = std::env::temp_dir().join(format!("ws-backup-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("File.txt"), b"first").unwrap();
        let mut set = BackupSet::new(&dir.join("store"), "test", &dir.join("repo"), &home);
        let first = set.save(&home.join("File.txt"), None, "").unwrap().unwrap();
        std::fs::write(home.join("File.txt"), b"second").unwrap();
        let second = set.save(&home.join("file.TXT"), None, "").unwrap().unwrap();
        assert_eq!(first, second);
        assert_eq!(std::fs::read(&second).unwrap(), b"second");
        assert_eq!(set.saved.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_spellings_of_one_place_never_lose_a_copy() {
        let saved = vec![(PathBuf::from("/h/File"), PathBuf::from("/set/home/File"))];
        let (yes, no) = (|_: &Path, _: &Path| true, |_: &Path, _: &Path| false);
        // The same path again: its own copy is replaced.
        assert_eq!(
            clash(
                &saved,
                Path::new("/h/File"),
                Path::new("/set/home/File"),
                true,
                no
            ),
            Clash::None
        );
        // Where names keep their case, `file` is another file with another copy.
        assert_eq!(
            clash(
                &saved,
                Path::new("/h/file"),
                Path::new("/set/home/file"),
                false,
                no
            ),
            Clash::None
        );
        // Where they do not: one file under two spellings shares the copy it already has,
        assert_eq!(
            clash(
                &saved,
                Path::new("/h/file"),
                Path::new("/set/home/file"),
                true,
                yes
            ),
            Clash::SameFile(PathBuf::from("/set/home/File"))
        );
        // and two different files (a case-sensitive directory) are refused, not overwritten.
        assert_eq!(
            clash(
                &saved,
                Path::new("/h/file"),
                Path::new("/set/home/file"),
                true,
                no
            ),
            Clash::Refuse(PathBuf::from("/h/File"))
        );
        // Another file altogether arriving at the same place is refused on every platform.
        for fold in [true, false] {
            assert_eq!(
                clash(
                    &saved,
                    Path::new("/elsewhere"),
                    Path::new("/set/home/File"),
                    fold,
                    yes
                ),
                Clash::Refuse(PathBuf::from("/h/File"))
            );
        }
    }

    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ws-backup-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("home/.config/mise/dotfiles")).unwrap();
            Scratch { dir }
        }
        fn home(&self) -> PathBuf {
            self.dir.join("home")
        }
        fn repo(&self) -> PathBuf {
            self.home().join(".config/mise")
        }
        fn store(&self) -> PathBuf {
            self.dir.join("state/dotfiles")
        }
        fn set(&self, reason: &str) -> BackupSet {
            BackupSet::new(&self.store(), reason, &self.repo(), &self.home())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_set_holds_the_bytes_and_says_where_they_came_from() {
        let s = Scratch::new("holds");
        let live = s.home().join(".ssh/config");
        std::fs::create_dir_all(live.parent().unwrap()).unwrap();
        let content = [b'H', b'o', b's', b't', b'\r', b'\n', 0xff, 0x00];
        std::fs::write(&live, content).unwrap();
        let source = s.repo().join("dotfiles/zshrc");
        std::fs::write(&source, b"repo side\n").unwrap();

        let mut set = s.set("pre-apply");
        assert!(set.dir().is_none()); // nothing is created until something is saved
        let copy = set.save(&live, None, LOCAL_EDIT).unwrap().unwrap();
        let given = set
            .save(&source, Some(b"what was checked\n"), "")
            .unwrap()
            .unwrap();
        assert_eq!(
            set.save(&s.home().join("absent"), None, LOCAL_EDIT)
                .unwrap(),
            None
        );

        let dir = set.dir().unwrap().to_path_buf();
        assert_eq!(copy, dir.join("home/.ssh/config"));
        assert_eq!(given, dir.join("repo/dotfiles/zshrc"));
        assert_eq!(std::fs::read(&copy).unwrap(), content); // byte for byte
        assert_eq!(std::fs::read(&given).unwrap(), b"what was checked\n"); // the bytes given, not the file's
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.len() == "20260101-000000-pre-apply".len() && name.ends_with("-pre-apply"),
            "{name}"
        );

        let sets = backup_sets(&s.store());
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].1.len(), 2);
        assert_eq!(sets[0].1[0].original, live.display().to_string());
        assert_eq!(sets[0].1[0].backup, copy.display().to_string());
        assert_eq!(sets[0].1[0].why, LOCAL_EDIT);
        assert_eq!(sets[0].1[1].why, "");
        assert_eq!(set.counts().get(LOCAL_EDIT), Some(&1));
        #[cfg(unix)]
        assert_eq!(sets[0].1[0].mode, "0644");
    }

    #[cfg(unix)]
    #[test]
    fn store_and_backups_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        let s = Scratch::new("private");
        let live = s.home().join(".config/app/deep/secret");
        std::fs::create_dir_all(live.parent().unwrap()).unwrap();
        std::fs::write(&live, b"key").unwrap();
        std::fs::set_permissions(&live, std::fs::Permissions::from_mode(0o640)).unwrap();
        let mut set = s.set("reconcile-apply");
        let copy = set.save(&live, None, "").unwrap().unwrap();
        let dir = set.dir().unwrap();
        for d in [
            s.store(),
            s.store().join("backups"),
            dir.to_path_buf(),
            dir.join("home"),
            dir.join("home/.config/app/deep"),
        ] {
            assert_eq!(mode(&d), 0o700, "{}", d.display());
        }
        assert_eq!(mode(&copy), 0o600);
        assert_eq!(mode(&dir.join("MANIFEST.tsv")), 0o600);
        // The copy is private; the manifest remembers what the original was.
        assert_eq!(backup_sets(&s.store())[0].1[0].mode, "0640");
    }

    #[test]
    fn a_path_outside_home_and_checkout_goes_under_abs() {
        let home = Path::new(if cfg!(windows) {
            r"C:\Users\u"
        } else {
            "/home/u"
        });
        let repo = home.join(".config").join("mise");
        let rel = |path: &Path| backup_rel(path, &repo, home).unwrap();
        assert_eq!(rel(&home.join(".zshrc")), Path::new("home").join(".zshrc"));
        assert_eq!(
            rel(&repo.join("dotfiles").join("a")),
            Path::new("repo").join("dotfiles").join("a")
        );
        #[cfg(unix)]
        assert_eq!(
            rel(Path::new("/etc/wsl.conf")),
            Path::new("abs/etc/wsl.conf")
        );
        #[cfg(windows)]
        assert_eq!(rel(Path::new(r"D:\data\x")), Path::new(r"abs\D\data\x"));
    }

    /// A path that could be read two ways is refused, never guessed at: guessing is how two
    /// different files end up sharing one copy.
    #[test]
    fn a_path_that_is_not_plain_and_resolved_is_refused() {
        let home = Path::new(if cfg!(windows) {
            r"C:\Users\u"
        } else {
            "/home/u"
        });
        let repo = home.join(".config").join("mise");
        let refused = |path: &Path| backup_rel(path, &repo, home).unwrap_err().to_string();
        assert!(refused(&home.join("a").join("..").join("x")).contains("`..`"));
        assert!(refused(Path::new("relative/x")).contains("not an absolute path"));
        #[cfg(windows)]
        assert!(refused(Path::new(r"\\server\share\dir\x")).contains("network share"));
    }

    #[test]
    fn two_files_never_share_one_copy() {
        let s = Scratch::new("share");
        let mut set = s.set("pre-apply");
        let one = s.home().join("dir").join("f");
        set.save(&one, Some(b"one"), "t").unwrap();
        // The same file again replaces its own copy, as it always has.
        let again = set.save(&one, Some(b"one, later"), "t").unwrap().unwrap();
        assert_eq!(std::fs::read(&again).unwrap(), b"one, later");
        // Every path that is accepted has a place of its own, so no two accepted files can
        // meet. The check behind that is still there, and is exercised here directly: with
        // another file on record at this copy, saving this one is refused and the copy stands.
        set.saved
            .push((s.home().join("somewhere-else"), again.clone()));
        let error = set
            .save(&one, Some(b"would overwrite"), "t")
            .unwrap_err()
            .to_string();
        assert!(error.contains("would share one backup copy"), "{error}");
        assert_eq!(std::fs::read(&again).unwrap(), b"one, later");
        assert_eq!(backup_sets(&s.store())[0].1.len(), 2); // two lines, both for the one file
    }

    #[test]
    fn a_path_the_manifest_cannot_hold_exactly_is_refused_before_anything_is_written() {
        let s = Scratch::new("manifest-text");
        let mut set = s.set("pre-apply");
        let error = set
            .save(&s.home().join("tab\there"), Some(b"x"), "t")
            .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("tab or a line break"), "{error}");
        assert!(
            set.save(&s.home().join("line\nbreak"), Some(b"x"), "t")
                .is_err()
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let name = std::ffi::OsStr::from_bytes(b"caf\xe9.conf");
            let error = set.save(&s.home().join(name), Some(b"x"), "t").unwrap_err();
            assert!(error.to_string().contains("not valid UTF-8"), "{error}");
        }
        // Refused up front: no set was claimed, no copy made, no manifest started.
        assert!(set.dir().is_none());
        assert!(backup_sets(&s.store()).is_empty());
        // The content has no such limit: bytes that are not UTF-8 are a file's own business.
        let copy = set
            .save(&s.home().join("fine"), Some(&[0xff, 0x00, 0xfe]), "t")
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read(copy).unwrap(), [0xff, 0x00, 0xfe]);
    }

    /// The manifest line is part of the backup: if it cannot be written, the save failed.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_manifest_that_cannot_be_written_fails_the_save() {
        let s = Scratch::new("manifest-full");
        let mut set = s.set("pre-apply");
        set.save(&s.home().join("first"), Some(b"1"), "t").unwrap();
        let manifest = set.dir().unwrap().join("MANIFEST.tsv");
        // From here on every write to the manifest meets a full disk.
        std::fs::remove_file(&manifest).unwrap();
        std::os::unix::fs::symlink("/dev/full", &manifest).unwrap();
        let error = set
            .save(&s.home().join("second"), Some(b"2"), "t")
            .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(28), "{error}"); // ENOSPC
        // Not reported as saved, in the result or in the set's own record.
        assert_eq!(set.saved.len(), 1);
        assert_eq!(set.counts().values().sum::<usize>(), 1);
    }

    #[test]
    fn a_file_saved_twice_counts_once() {
        let s = Scratch::new("twice");
        let mut set = s.set("pre-apply");
        let file = s.home().join("f");
        set.save(&file, Some(b"one"), NO_BASELINE).unwrap();
        set.save(&file, Some(b"two"), LOCAL_EDIT).unwrap();
        assert_eq!(
            set.counts().into_iter().collect::<Vec<_>>(),
            [(LOCAL_EDIT.to_string(), 1)]
        );
    }

    #[test]
    fn sets_made_in_the_same_second_never_collide() {
        let s = Scratch::new("collide");
        let mut dirs = Vec::new();
        for i in 0..6 {
            let mut set = s.set("pre-apply");
            set.save(&s.home().join(format!("f{i}")), Some(b"x"), "t")
                .unwrap();
            dirs.push(set.dir().unwrap().to_path_buf());
        }
        let unique: std::collections::BTreeSet<_> = dirs.iter().collect();
        assert_eq!(unique.len(), 6);
        let sets = backup_sets(&s.store());
        assert!(sets.iter().all(|(_, entries)| entries.len() == 1));
        assert_eq!(sets.len(), 6);
    }

    #[test]
    fn only_the_newest_fifty_sets_are_kept() {
        let s = Scratch::new("prune");
        let base = s.store().join("backups");
        for i in 0..55 {
            std::fs::create_dir_all(base.join(format!("20200101-0000{i:02}-old"))).unwrap();
        }
        let mut set = s.set("pre-apply");
        set.save(&s.home().join("f"), Some(b"x"), "t").unwrap();
        let left = set_dirs(&base);
        assert_eq!(left.len(), KEEP);
        assert!(left.contains(&set.dir().unwrap().to_path_buf())); // the new one is the newest
        assert!(!left.contains(&base.join("20200101-000000-old")));
        assert!(left.contains(&base.join("20200101-000054-old")));
    }

    #[test]
    fn manifests_from_before_why_and_mode_were_recorded_still_read() {
        let s = Scratch::new("old-manifest");
        let dir = s.store().join("backups/20250101-000000-pre-apply");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("MANIFEST.tsv"),
            "/h/a\t/b/a\n/h/b\t/b/b\tlocal edit\n\nbroken line\n",
        )
        .unwrap();
        std::fs::create_dir_all(s.store().join("backups/20250102-000000-empty")).unwrap();
        let sets = backup_sets(&s.store());
        assert_eq!(sets[0].1, []); // newest first; a set with no manifest has no entries
        assert_eq!(
            sets[1].1,
            [
                Entry {
                    original: "/h/a".into(),
                    backup: "/b/a".into(),
                    why: "".into(),
                    mode: "".into()
                },
                Entry {
                    original: "/h/b".into(),
                    backup: "/b/b".into(),
                    why: "local edit".into(),
                    mode: "".into()
                },
            ]
        );
    }
}
