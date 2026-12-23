//! Phase 3, stage 3.1a: a directory held open, and exactly the file that was seen replaced in
//! it (`provision::folder`; the design's 6.3 and 6.4, and 6.5's private directory).
//!
//! Everything is in a scratch directory of the test's own. The other writer of each case is the
//! test itself, called at a `Stage` of the replacement: no sleep stands for an ordering, but in
//! the three Windows cases where a held file has to be let go of while it is waited for. What
//! Windows shows of an access list is read by `icacls /save`, not by `ws`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use ws::core::owned::{self, OwnedDir};
use ws::provision::folder::{Folder, Found, Put, Stage};

const MOST: u64 = 1 << 20;
const NAME: &str = "settings.json";

/// A scratch directory, removed when the test has passed.
struct Scratch(Option<OwnedDir>);

impl Scratch {
    fn new() -> Scratch {
        Scratch(Some(OwnedDir::make("ws-folder-test-").unwrap()))
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.as_ref().unwrap().path().join(name)
    }

    /// A directory in it, and it opened.
    fn folder(&self, name: &str) -> (PathBuf, Folder) {
        let path = self.at(name);
        std::fs::create_dir(&path).unwrap();
        let folder = opened(&path);
        (path, folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let left = self.0.take().unwrap().remove();
            assert!(left.complete(), "{left:?}");
        }
    }
}

fn opened(path: &Path) -> Folder {
    Folder::open(path).unwrap_or_else(|why| panic!("{why}"))
}

fn private(path: &Path) -> Folder {
    Folder::open_private(path).unwrap_or_else(|why| panic!("{why}"))
}

fn nothing(_: Stage, _: &str) -> Result<(), String> {
    Ok(())
}

/// `name` replaced with nobody else about.
fn put(folder: &Folder, name: &str, bytes: &[u8]) -> Put {
    let was = folder.look(name, MOST).unwrap();
    folder
        .replace(name, &was, bytes, 0o600, &mut nothing)
        .unwrap()
}

fn names(folder: &Folder) -> Vec<OsString> {
    let mut names = folder.names().unwrap();
    names.sort();
    names
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Runs the calling test (its name is `case`) again in processes of its own, one for each
/// umask of `masks`, which runs nothing else. In such a process: the scratch directory it is to use, and
/// from then on the umask.
#[cfg(unix)]
fn under_each_umask(case: &str, masks: &[&str]) -> Option<Scratch> {
    const VARIABLE: &str = "WS_FOLDER_TEST_UMASK";
    if let Ok(mask) = std::env::var(VARIABLE) {
        let mask = libc::mode_t::from_str_radix(&mask, 8).unwrap();
        let scratch = Scratch::new();
        // SAFETY: `umask` cannot fail; this process runs this one test.
        unsafe { libc::umask(mask) };
        return Some(scratch);
    }
    for mask in masks {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", case, "--test-threads", "1"])
            .env(VARIABLE, *mask)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(
            run.status.success() && said.contains("1 passed"),
            "umask {mask}: {said}{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    None
}

// --- what was seen, and nothing else ------------------------------------------------------

/// What another program does to the file between the look and the replacement.
type Change = fn(&Path);

fn changes() -> Vec<(&'static str, Change)> {
    let mut changes: Vec<(&'static str, Change)> = vec![
        ("other bytes", |file| {
            std::fs::write(file, "theirs").unwrap()
        }),
        ("another file with the same bytes", |file| {
            let aside = file.with_extension("aside");
            std::fs::write(&aside, "old").unwrap();
            #[cfg(unix)]
            set_mode(&aside, 0o600);
            std::fs::rename(&aside, file).unwrap();
        }),
        ("gone", |file| std::fs::remove_file(file).unwrap()),
        ("a directory", |file| {
            std::fs::remove_file(file).unwrap();
            std::fs::create_dir(file).unwrap();
        }),
    ];
    #[cfg(unix)]
    changes.extend([
        ("another mode", (|file| set_mode(file, 0o644)) as Change),
        ("a link to a file with the same bytes", |file| {
            let aside = file.with_extension("aside");
            std::fs::rename(file, &aside).unwrap();
            std::os::unix::fs::symlink(&aside, file).unwrap();
        }),
    ]);
    #[cfg(windows)]
    changes.push(("read-only", |file| {
        let mut permissions = std::fs::metadata(file).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(file, permissions).unwrap();
    }));
    changes
}

/// Everything in `dir` that a test can tell apart: names, kinds, identities, modes, bytes.
fn state(dir: &Path) -> Vec<String> {
    let mut state: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            format!(
                "{} {:?} {:?} {:?} {:?}",
                path.display(),
                meta.file_type(),
                meta.permissions(),
                owned::identity(&path).unwrap(),
                meta.is_file().then(|| std::fs::read(&path).unwrap())
            )
        })
        .collect();
    state.sort();
    state
}

#[test]
fn a_file_is_replaced_only_if_it_is_what_was_seen() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("unchanged");
    let file = dir.join(NAME);
    assert!(matches!(put(&folder, NAME, b"old"), Put::Done));
    let before = owned::identity(&file).unwrap();
    assert!(matches!(put(&folder, NAME, b"new"), Put::Done));
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert_ne!(owned::identity(&file).unwrap(), before);
    assert_eq!(names(&folder), [NAME]);

    for (case, (what, change)) in changes().into_iter().enumerate() {
        let (dir, folder) = scratch.folder(&case.to_string());
        let file = dir.join(NAME);
        put(&folder, NAME, b"old");
        let was = folder.look(NAME, MOST).unwrap();
        let mut theirs = Vec::new();
        let answer = folder
            .replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
                if matches!(stage, Stage::Written) {
                    change(&file);
                    theirs = state(&dir);
                    theirs.retain(|line| !line.contains(temporary));
                }
                Ok(())
            })
            .unwrap();
        assert!(matches!(answer, Put::Changed), "{what}");
        assert_eq!(state(&dir), theirs, "{what}");
        #[cfg(windows)]
        if let Ok(meta) = std::fs::metadata(&file) {
            let mut permissions = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            std::fs::set_permissions(&file, permissions).unwrap();
        }
    }
}

#[test]
fn a_new_file_never_replaces_one_that_appeared() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let was = folder.look(NAME, MOST).unwrap();
    assert!(matches!(was, Found::Nothing));
    let answer = folder
        .replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
            if matches!(stage, Stage::Written) {
                std::fs::write(dir.join(NAME), "theirs").unwrap();
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(answer, Put::Changed));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
    assert_eq!(names(&folder), [NAME]);
}

/// The moment that no look covers, between the last one and the step: a new file still gives
/// way to one that appears, and a replacement loses what was written (the design's 6.4 says so).
#[test]
fn what_is_written_after_the_last_look() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let attempt = || {
        let was = folder.look(NAME, MOST).unwrap();
        folder
            .replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
                if stage == Stage::Looked {
                    std::fs::write(dir.join(NAME), "theirs").unwrap();
                }
                Ok(())
            })
            .unwrap()
    };
    assert!(matches!(attempt(), Put::Changed));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
    assert_eq!(names(&folder), [NAME]);
    assert!(matches!(attempt(), Put::Done));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
}

/// A caller that finds, at the last moment, that it must not write (its lock is gone, say).
#[test]
fn a_caller_can_stop_it_until_the_step() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    for at in [Stage::Made, Stage::Written, Stage::Looked] {
        let before = state(&dir);
        let answer = folder
            .replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
                if stage == at {
                    Err("not now".into())
                } else {
                    Ok(())
                }
            })
            .unwrap();
        assert!(matches!(answer, Put::Stopped(why) if why == "not now"));
        assert_eq!(state(&dir), before);
    }
}

/// What goes wrong once the new file is in place is told apart from what went wrong before.
#[test]
fn a_failure_after_the_replacement_is_not_called_untouched() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    for old in [None, Some(b"old")] {
        if let Some(old) = old {
            put(&folder, NAME, old);
        }
        let was = folder.look(NAME, MOST).unwrap();
        let answer = folder
            .replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
                if stage == Stage::Placed {
                    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
                    return Err("no flush".into());
                }
                Ok(())
            })
            .unwrap();
        assert!(matches!(answer, Put::Unsure(why) if why.to_string() == "no flush"));
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
        assert_eq!(names(&folder), [NAME]);
    }
    // The move fails, and whether it was made cannot be told: never "untouched".
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder
        .replace(NAME, &was, b"newer", 0o600, &mut |stage, temporary| {
            if stage == Stage::Written {
                std::fs::remove_file(dir.join(temporary)).unwrap();
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(answer, Put::Unsure(_)));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
}

#[cfg(unix)]
#[test]
fn the_mode_is_the_one_asked_for() {
    let masks = ["000", "022", "277", "777"];
    let Some(scratch) = under_each_umask("the_mode_is_the_one_asked_for", &masks) else {
        return;
    };
    let dir = scratch.at("d");
    std::fs::create_dir(&dir).unwrap();
    set_mode(&dir, 0o755);
    let folder = opened(&dir);
    for asked in [0o600, 0o755] {
        for _ in 0..2 {
            let was = folder.look(NAME, MOST).unwrap();
            let answer = folder
                .replace(NAME, &was, b"x", asked, &mut |stage, temporary| {
                    if stage == Stage::Made {
                        assert_eq!(mode(&dir.join(temporary)), asked);
                        assert_eq!(std::fs::read(dir.join(temporary)).unwrap(), b"");
                    }
                    Ok(())
                })
                .unwrap();
            assert!(matches!(answer, Put::Done));
            assert_eq!(mode(&dir.join(NAME)), asked);
            assert!(
                matches!(folder.look(NAME, MOST).unwrap(), Found::File(seen) if seen.mode == asked)
            );
        }
    }
}

#[test]
fn a_large_file_is_not_read() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    std::fs::write(dir.join(NAME), "12345").unwrap();
    assert!(matches!(folder.look(NAME, 5).unwrap(), Found::File(seen) if seen.bytes == b"12345"));
    assert!(matches!(
        folder.look(NAME, 4).unwrap(),
        Found::Other("is too large")
    ));
}

// --- links, and what is no ordinary file --------------------------------------------------

/// `link` made to lead to the directory `to`: a symbolic link, or a junction on Windows (which
/// needs no privilege).
fn point(link: &Path, to: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

#[test]
fn a_link_is_seen_as_a_link() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let away = scratch.at("away");
    std::fs::create_dir(&away).unwrap();
    std::fs::write(away.join("file"), "theirs").unwrap();
    point(&dir.join("to-directory"), &away);
    let mut links = vec!["to-directory"];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(away.join("file"), dir.join("to-file")).unwrap();
        std::os::unix::fs::symlink(away.join("missing"), dir.join("dangling")).unwrap();
        links.extend(["to-file", "dangling"]);
    }
    // (A symbolic link needs a privilege there that a runner may not have.)
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(away.join("file"), dir.join("to-file")).is_ok() {
        links.push("to-file");
    }
    let before = (state(&dir), state(&away));
    for link in links {
        let was = folder.look(link, MOST).unwrap();
        assert!(matches!(was, Found::Link), "{link}");
        assert!(
            folder
                .replace(link, &was, b"new", 0o600, &mut nothing)
                .is_err(),
            "{link}"
        );
        assert!(!folder.remove(link).unwrap(), "{link}");
    }
    assert_eq!((state(&dir), state(&away)), before);
}

#[test]
fn a_directory_is_never_opened_through_a_link() {
    let scratch = Scratch::new();
    let (dir, _folder) = scratch.folder("d");
    let link = scratch.at("link");
    point(&link, &dir);
    for refused in [Folder::open(&link), Folder::open_private(&link)] {
        let why = refused.err().unwrap();
        assert!(why.contains(&link.display().to_string()), "{why}");
        assert!(!why.contains(&dir.display().to_string()), "{why}");
    }
    let file = scratch.at("file");
    std::fs::write(&file, "x").unwrap();
    assert!(Folder::open(&file).is_err());
    assert!(Folder::open_private(&file).is_err());
    assert!(Folder::open(&scratch.at("missing")).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"x");
    // (A junction is removed as a directory.)
    #[cfg(windows)]
    std::fs::remove_dir(&link).unwrap();
}

#[cfg(unix)]
#[test]
fn a_pipe_does_not_block() {
    use std::os::unix::ffi::OsStrExt;
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let name = std::ffi::CString::new(dir.join(NAME).as_os_str().as_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let _socket = std::os::unix::net::UnixListener::bind(dir.join("socket")).unwrap();
    // (In a thread, so that a look that waits fails the test and does not hang it.)
    let (done, looked) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for name in [NAME, "socket"] {
            let found = folder.look(name, MOST).unwrap();
            let other = matches!(found, Found::Other("is not an ordinary file"));
            done.send(other && !folder.remove(name).unwrap()).unwrap();
        }
    });
    for _ in 0..2 {
        assert!(looked.recv_timeout(Duration::from_secs(10)).unwrap());
    }
}

// --- removing -----------------------------------------------------------------------------

#[test]
fn only_an_ordinary_file_is_removed() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    std::fs::write(dir.join("file"), "x").unwrap();
    std::fs::write(dir.join("other"), "x").unwrap();
    std::fs::create_dir(dir.join("empty")).unwrap();
    assert!(folder.remove("file").unwrap());
    assert!(!folder.remove("empty").unwrap());
    assert!(!folder.remove("missing").unwrap());
    assert_eq!(names(&folder), ["empty", "other"]);
}

// --- the directory stays the one that was opened ------------------------------------------

#[test]
fn the_directory_is_held() {
    let scratch = Scratch::new();
    let above = scratch.at("above");
    std::fs::create_dir(&above).unwrap();
    let (dir, folder) = scratch.folder("above/d");
    let aside = scratch.at("aside");
    put(&folder, NAME, b"old");
    assert!(folder.still());
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder
        .replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
            if stage == Stage::Made {
                #[cfg(unix)]
                {
                    std::fs::rename(&dir, &aside).unwrap();
                    std::fs::create_dir(&dir).unwrap();
                    std::fs::write(dir.join(NAME), "theirs").unwrap();
                }
                #[cfg(windows)]
                {
                    assert!(std::fs::rename(&dir, &aside).is_err());
                    assert!(std::fs::rename(&above, &aside).is_err());
                }
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(answer, Put::Done));
    #[cfg(unix)]
    {
        assert_eq!(std::fs::read(aside.join(NAME)).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
        assert!(!folder.still());
        assert_eq!(names(&folder), [NAME]);
        assert!(folder.remove(NAME).unwrap());
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
    }
    #[cfg(windows)]
    {
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
        assert!(folder.still());
    }
}

// --- private ------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn a_private_directory_is_private_from_its_creation() {
    // (Under 777 a directory is made that its own user cannot open: an error.)
    let case = "a_private_directory_is_private_from_its_creation";
    let Some(scratch) = under_each_umask(case, &["000", "022", "277"]) else {
        return;
    };
    let dir = scratch.at("private");
    let folder = private(&dir);
    assert_eq!(mode(&dir), 0o700);
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder
        .replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
            if stage == Stage::Made {
                assert_eq!(mode(&dir.join(temporary)), 0o600);
                assert_eq!(std::fs::read(dir.join(temporary)).unwrap(), b"");
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(answer, Put::Done));
    assert_eq!(mode(&dir.join(NAME)), 0o600);
}

#[cfg(unix)]
#[test]
fn a_private_directory_that_is_wider_is_narrowed() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    std::fs::create_dir(&dir).unwrap();
    set_mode(&dir, 0o755);
    std::fs::write(dir.join("wide"), "x").unwrap();
    set_mode(&dir.join("wide"), 0o644);
    std::fs::create_dir(dir.join("directory")).unwrap();
    set_mode(&dir.join("directory"), 0o755);
    let away = scratch.at("away");
    std::fs::write(&away, "x").unwrap();
    set_mode(&away, 0o644);
    std::os::unix::fs::symlink(&away, dir.join("link")).unwrap();
    private(&dir);
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("wide")), 0o600);
    // What is not an ordinary file of its own is let be: the directory guards it.
    assert_eq!(mode(&dir.join("directory")), 0o755);
    assert_eq!(mode(&away), 0o644);
    // An ordinary directory is not touched.
    let (plain, _folder) = scratch.folder("plain");
    set_mode(&plain, 0o755);
    opened(&plain);
    assert_eq!(mode(&plain), 0o755);
}

/// The access is looked at again when the file is still empty: what is not private then is
/// never written into, and the error has the path and nothing of the content.
#[test]
fn what_cannot_be_private_is_not_written() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    let folder = private(&dir);
    let mut widened = None;
    let error = folder
        .replace(
            NAME,
            &Found::Nothing,
            b"a secret",
            0o600,
            &mut |stage, temporary| {
                assert!(stage == Stage::Made, "it was written");
                let file = dir.join(temporary);
                #[cfg(unix)]
                set_mode(&file, 0o640);
                #[cfg(windows)]
                access::grant(&file, "*S-1-1-0:R");
                // Another name of the same file shows what was ever written into it.
                let other = scratch.at("other-name");
                std::fs::hard_link(&file, &other).unwrap();
                widened = Some(other);
                Ok(())
            },
        )
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains(&dir.join(NAME).display().to_string()),
        "{error}"
    );
    assert!(!error.contains("secret"), "{error}");
    assert_eq!(std::fs::read(widened.unwrap()).unwrap(), b"");
    assert!(names(&folder).is_empty());
}

// --- Windows: access lists, and files held by others --------------------------------------

#[cfg(windows)]
mod access {
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;

    fn run(command: &mut Command) -> String {
        let run = command.output().unwrap();
        assert!(run.status.success(), "{command:?}: {run:?}");
        String::from_utf8_lossy(&run.stdout).into_owned()
    }

    pub fn icacls(path: &Path, arguments: &[&str]) {
        run(Command::new("icacls").arg(path).args(arguments));
    }

    pub fn grant(path: &Path, whom: &str) {
        icacls(path, &["/grant", whom]);
    }

    /// The access list of `path` as text (SDDL), as Windows' own tool saves it.
    pub fn list(path: &Path) -> String {
        let out = super::OwnedDir::make("ws-folder-list-").unwrap();
        let file = out.path().join("list");
        run(Command::new("icacls").arg(path).arg("/save").arg(&file));
        let units: Vec<u16> = std::fs::read(&file)
            .unwrap()
            .as_chunks()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        let text = String::from_utf16(&units).unwrap();
        assert!(out.remove().complete());
        let list = text.lines().find(|line| line.starts_with("D:"));
        list.unwrap_or_else(|| panic!("no list: {text}")).to_owned()
    }

    /// Who a list names, each as the list spells it.
    pub fn accounts(list: &str) -> BTreeSet<String> {
        list.split('(')
            .skip(1)
            .map(|entry| {
                entry
                    .split(')')
                    .next()
                    .unwrap()
                    .split(';')
                    .nth(5)
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    /// The three who may read what is private: SYSTEM, the administrators, the user.
    pub fn ours() -> BTreeSet<String> {
        let who = run(Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]));
        let sid = who.trim().rsplit(',').next().unwrap().trim_matches('"');
        // (The machine's own administrator is spelled LA in a list.)
        let user = if sid.ends_with("-500") { "LA" } else { sid };
        BTreeSet::from(["SY".to_owned(), "BA".to_owned(), user.to_owned()])
    }

    pub fn protected(list: &str) -> bool {
        list[2..].split('(').next().unwrap().contains('P')
    }
}

/// A directory whose list lets everyone read what is made in it.
#[cfg(windows)]
fn open_to_everyone(scratch: &Scratch) -> PathBuf {
    let parent = scratch.at("parent");
    std::fs::create_dir(&parent).unwrap();
    access::grant(&parent, "*S-1-1-0:(OI)(CI)R");
    parent
}

#[cfg(windows)]
#[test]
fn a_private_directory_is_private_from_its_creation() {
    let scratch = Scratch::new();
    let parent = open_to_everyone(&scratch);
    // The control: an ordinary directory there, and a file in it, are everyone's to read.
    let plain = parent.join("plain");
    std::fs::create_dir(&plain).unwrap();
    std::fs::write(plain.join("file"), "x").unwrap();
    for path in [&plain, &plain.join("file")] {
        assert!(access::accounts(&access::list(path)).contains("WD"));
    }
    let dir = parent.join("private");
    let folder = private(&dir);
    let list = access::list(&dir);
    assert!(access::protected(&list), "{list}");
    assert_eq!(access::accounts(&list), access::ours());
    let answer = folder
        .replace(
            NAME,
            &Found::Nothing,
            b"new",
            0o600,
            &mut |stage, temporary| {
                if stage == Stage::Made {
                    let file = dir.join(temporary);
                    assert_eq!(std::fs::read(&file).unwrap(), b"");
                    assert_eq!(access::accounts(&access::list(&file)), access::ours());
                }
                Ok(())
            },
        )
        .unwrap();
    assert!(matches!(answer, Put::Done));
    assert_eq!(
        access::accounts(&access::list(&dir.join(NAME))),
        access::ours()
    );
}

#[cfg(windows)]
#[test]
fn a_private_directory_that_is_wider_is_narrowed() {
    let scratch = Scratch::new();
    let parent = open_to_everyone(&scratch);
    let dir = parent.join("private");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("inherits"), "x").unwrap();
    std::fs::write(dir.join("own"), "x").unwrap();
    access::grant(&dir.join("own"), "*S-1-1-0:R");
    private(&dir);
    let list = access::list(&dir);
    assert!(access::protected(&list), "{list}");
    for path in [dir.clone(), dir.join("inherits"), dir.join("own")] {
        assert_eq!(access::accounts(&access::list(&path)), access::ours());
        assert!(path == dir || std::fs::read(&path).unwrap() == b"x");
    }
}

#[cfg(windows)]
#[test]
fn a_wider_file_is_not_carried_over() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    let folder = private(&dir);
    put(&folder, NAME, b"old");
    access::grant(&dir.join(NAME), "*S-1-1-0:R");
    assert!(access::accounts(&access::list(&dir.join(NAME))).contains("WD"));
    assert!(matches!(put(&folder, NAME, b"new"), Put::Done));
    assert_eq!(
        access::accounts(&access::list(&dir.join(NAME))),
        access::ours()
    );
}

#[cfg(windows)]
#[test]
fn the_access_list_is_kept() {
    let scratch = Scratch::new();
    let parent = open_to_everyone(&scratch);
    let folder = opened(&parent);
    let cases: [(&str, &[&[&str]]); 4] = [
        ("inherits", &[]),
        ("own", &[&["/grant", "*S-1-5-32-545:(R,W)"]]),
        ("denies", &[&["/deny", "*S-1-5-32-546:(W)"]]),
        (
            "cut-off",
            &[&["/inheritance:d"], &["/remove:g", "*S-1-1-0"]],
        ),
    ];
    for (name, changes) in cases {
        let file = parent.join(name);
        std::fs::write(&file, "old").unwrap();
        for change in changes {
            access::icacls(&file, change);
        }
        let before = access::list(&file);
        let was = folder.look(name, MOST).unwrap();
        let answer = folder
            .replace(name, &was, b"new", 0o600, &mut |stage, temporary| {
                if stage == Stage::Made {
                    let file = parent.join(temporary);
                    assert_eq!(std::fs::read(&file).unwrap(), b"");
                    assert_eq!(access::list(&file), before, "{name}, while it is empty");
                }
                Ok(())
            })
            .unwrap();
        assert!(matches!(answer, Put::Done), "{name}");
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(access::list(&file), before, "{name}");
    }
}

/// `file` opened so that no one else can, and let go after `length` (having `last` done with it).
#[cfg(windows)]
fn hold(
    file: &Path,
    length: Duration,
    last: fn(&mut std::fs::File),
) -> std::thread::JoinHandle<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(file)
        .unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(length);
        last(&mut held);
    })
}

#[cfg(windows)]
#[test]
fn a_file_that_is_held_is_waited_for_a_second() {
    use std::io::Write;
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    let attempt = |length, last| {
        let was = folder.look(NAME, MOST).unwrap();
        let held = hold(&file, Duration::from_millis(length), last);
        let started = Instant::now();
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
        let took = started.elapsed();
        held.join().unwrap();
        assert_eq!(names(&folder), [NAME]);
        (answer, took)
    };
    put(&folder, NAME, b"old");
    let (answer, _) = attempt(200, |_| {});
    assert!(matches!(answer, Ok(Put::Done)));
    assert_eq!(std::fs::read(&file).unwrap(), b"new");

    put(&folder, NAME, b"old");
    let (answer, _) = attempt(200, |held| held.write_all(b"theirs").unwrap());
    assert!(matches!(answer, Ok(Put::Changed)));
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs");

    put(&folder, NAME, b"old");
    let (answer, took) = attempt(3000, |_| {});
    assert!(answer.is_err());
    assert!(took >= Duration::from_secs(1) && took < Duration::from_secs(3));
    assert_eq!(std::fs::read(&file).unwrap(), b"old");
}
