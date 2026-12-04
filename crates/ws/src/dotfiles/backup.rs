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
//! original's mode, which a restore puts back. The fifty newest sets are kept.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::core::fs::{self, PRIVATE};
use crate::core::time;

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
        let rel = backup_rel(path, &self.repo, &self.home);
        // One level at a time: creating all the parents at once would leave them 0755.
        let mut dest = dir.clone();
        if let Some(parent) = rel.parent() {
            for part in parent.components() {
                dest.push(part);
                match fs::make_private(&dest) {
                    Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                        return Err(error);
                    }
                    _ => {}
                }
            }
        }
        let dest = dir.join(&rel);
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
        manifest.write_all(
            format!("{}\t{}\t{why}\t{mode}\n", path.display(), dest.display()).as_bytes(),
        )?;

        self.saved.push((path.to_path_buf(), dest.clone()));
        self.reasons.insert(path.to_path_buf(), why.to_string());
        Ok(Some(dest))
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

/// Where in a set a file's copy goes: under `repo/` or `home/` by its path relative to them
/// (the checkout first: it lies inside the home), else under `abs/` by its whole path, the
/// Windows drive letter without its colon.
fn backup_rel(path: &Path, repo: &Path, home: &Path) -> PathBuf {
    let (mut rel, rest) = [("repo", repo), ("home", home)]
        .into_iter()
        .find_map(|(prefix, root)| Some((PathBuf::from(prefix), path.strip_prefix(root).ok()?)))
        .unwrap_or((PathBuf::from("abs"), path));
    // Only plain names go into the set's path: a root, a `..` or a Windows prefix pushed onto
    // it would put the copy outside the set (a `\\\\server\\share` prefix would replace it whole).
    for part in rest.components() {
        match part {
            Component::Normal(name) => rel.push(name),
            Component::Prefix(prefix) => {
                let drive: String = prefix
                    .as_os_str()
                    .to_string_lossy()
                    .chars()
                    .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
                    .collect();
                if !drive.is_empty() {
                    rel.push(drive);
                }
            }
            Component::RootDir | Component::CurDir | Component::ParentDir => {}
        }
    }
    rel
}

/// Keep the `keep` newest sets (their names sort by time) and remove the rest.
fn prune(base: &Path, keep: usize) {
    let mut sets = set_dirs(base);
    if sets.len() > keep {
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
        let home = Path::new("/home/u");
        let repo = Path::new("/home/u/.config/mise");
        assert_eq!(
            backup_rel(Path::new("/home/u/.zshrc"), repo, home),
            Path::new("home/.zshrc")
        );
        assert_eq!(
            backup_rel(Path::new("/home/u/.config/mise/dotfiles/a"), repo, home),
            Path::new("repo/dotfiles/a")
        );
        assert_eq!(
            backup_rel(Path::new("/etc/wsl.conf"), repo, home),
            Path::new("abs/etc/wsl.conf")
        );
        #[cfg(windows)]
        assert_eq!(
            backup_rel(Path::new(r"D:\data\x"), repo, home),
            Path::new(r"abs\D\data\x")
        );
    }

    #[test]
    fn nothing_in_a_path_takes_the_copy_out_of_the_set() {
        let home = Path::new("/home/u");
        let repo = Path::new("/home/u/.config/mise");
        assert_eq!(
            backup_rel(Path::new("/home/u/a/../../../etc/x"), repo, home),
            Path::new("home/a/etc/x")
        );
        assert_eq!(
            backup_rel(Path::new("/../../x"), repo, home),
            Path::new("abs/x")
        );
        #[cfg(windows)]
        assert_eq!(
            backup_rel(Path::new(r"\\server\share\dir\x"), repo, home),
            Path::new(r"abs\servershare\dir\x")
        );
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
