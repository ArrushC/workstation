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
use ws::provision::folder::{Folder, Found, Put, Seen, Stage};

#[path = "support/metadata.rs"]
mod metadata;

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
    assert!(matches!(put(&folder, NAME, b"old"), Put::Done(_)));
    let before = owned::identity(&file).unwrap();
    assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)));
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
    assert!(matches!(attempt(), Put::Done(_)));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
    // Nothing is read in it, the temporary file neither: that would make it longer.
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder.replace(NAME, &was, b"newer", 0o600, &mut |stage, temporary| {
        if stage == Stage::Looked {
            std::fs::write(dir.join(temporary), "theirs").unwrap();
        }
        Ok(())
    });
    assert!(matches!(answer, Ok(Put::Done(_))));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
}

/// Between the last look at the file and the step nothing is read, in no file: as the system
/// itself reports it. What reads the temporary file there makes the moment longer in which what
/// another program writes is lost.
#[cfg(target_os = "linux")]
#[test]
fn nothing_is_read_between_the_last_look_and_the_step() {
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    // SAFETY: a new descriptor, which is nobody else's.
    let mut watch = unsafe {
        let watch = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
        assert!(watch >= 0);
        std::fs::File::from_raw_fd(watch)
    };
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).unwrap();
    // SAFETY: a descriptor held open and a NUL-terminated path.
    let added = unsafe {
        libc::inotify_add_watch(
            watch.as_raw_fd(),
            path.as_ptr(),
            libc::IN_OPEN | libc::IN_ACCESS,
        )
    };
    assert!(added >= 0);
    // The names of the files that were opened or read since it was last asked, in order.
    let mut since = || {
        let mut read = [0; 4096];
        let length = watch.read(&mut read).unwrap_or(0);
        let mut rest = &read[..length];
        let mut names = Vec::new();
        while let Some((head, behind)) = rest.split_first_chunk::<16>() {
            let length = u32::from_ne_bytes(*head.last_chunk().unwrap()) as usize;
            let name = behind[..length].split(|byte| *byte == 0).next().unwrap();
            names.push(String::from_utf8(name.to_vec()).unwrap());
            rest = &behind[length..];
        }
        names
    };
    let mut seen = Vec::new();
    let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
        seen.push((stage, temporary.to_owned(), since()));
        Ok(())
    });
    assert!(matches!(answer, Ok(Put::Done(_))));
    let [
        ..,
        (Stage::Looked, temporary, before),
        (Stage::Placed, _, after),
    ] = &seen[..]
    else {
        panic!("{seen:?}");
    };
    let first = before.iter().position(|name| name == NAME).unwrap();
    // (The temporary file was read before that look, so that this can see it being read.)
    assert!(before[..first].contains(temporary), "{before:?}");
    assert!(
        before[first..].iter().all(|name| name == NAME),
        "{before:?}"
    );
    assert!(after.is_empty(), "{after:?}");
}

/// A file that can no longer be read, or a directory: an error, and not that it changed.
#[cfg(unix)]
#[test]
fn what_cannot_be_looked_at_again_is_an_error() {
    // SAFETY: `geteuid` cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        return; // (Root reads everything.)
    }
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    for (at, shut) in [(Stage::Written, &file), (Stage::Looked, &dir)] {
        let mut shut_it = |stage: Stage, _: &str| {
            if stage == at {
                set_mode(shut, 0);
            }
            Ok(())
        };
        for replaced in [false, true] {
            let answer = if replaced {
                folder.replace(NAME, &was, b"new", 0o600, &mut shut_it)
            } else {
                folder.set_mode(NAME, &was, 0o640, &mut shut_it)
            };
            set_mode(&dir, 0o700);
            set_mode(&file, 0o600);
            let error = answer.unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
            assert_eq!(std::fs::read(&file).unwrap(), b"old");
        }
    }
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
        // It says which file it is, for a caller that has to remember that.
        let Put::Unsure(known, why) = answer else {
            panic!("not unsure")
        };
        assert_eq!(why.to_string(), "no flush");
        assert!(folder.still_leads_to(NAME, &known));
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
        assert_eq!(names(&folder), [NAME]);
    }
    // Another program puts its own file there at once: ours is not what the name leads to.
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder
        .replace(NAME, &was, b"newer", 0o600, &mut |stage, _| {
            if stage == Stage::Placed {
                std::fs::write(dir.join("aside"), "theirs").unwrap();
                std::fs::rename(dir.join("aside"), dir.join(NAME)).unwrap();
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(answer, Put::Unsure(known, _) if !folder.still_leads_to(NAME, &known)));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
    assert_eq!(names(&folder), [NAME]);
}

// --- the temporary file is the one that was made ------------------------------------------

/// What another program does to the temporary file.
fn thefts() -> Vec<(&'static str, Change)> {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut thefts: Vec<(&'static str, Change)> = vec![
        ("removed", |file| std::fs::remove_file(file).unwrap()),
        ("removed, and another file there", |file| {
            std::fs::remove_file(file).unwrap();
            std::fs::write(file, "theirs").unwrap();
        }),
        ("another file renamed over it", |file| {
            let aside = file.with_extension("aside");
            std::fs::write(&aside, "theirs").unwrap();
            std::fs::rename(&aside, file).unwrap();
        }),
        ("removed, and a directory there", |file| {
            std::fs::remove_file(file).unwrap();
            std::fs::create_dir(file).unwrap();
        }),
    ];
    #[cfg(unix)]
    thefts.push(("removed, and a link there", |file| {
        std::fs::remove_file(file).unwrap();
        std::os::unix::fs::symlink(file.with_file_name(NAME), file).unwrap();
    }));
    thefts
}

/// Whatever takes the temporary file's name, whenever before the step: it is neither put in
/// place nor removed, and nothing is replaced. The same when the caller stops there.
#[test]
fn what_takes_the_temporary_name_is_neither_placed_nor_removed() {
    let scratch = Scratch::new();
    let mut case = 0;
    for (what, theft) in thefts() {
        for at in [Stage::Made, Stage::Written, Stage::Looked] {
            for (old, stop) in [(false, false), (true, false), (true, true)] {
                case += 1;
                let what = format!("{what}, at {at:?}, over a file: {old}, stopped: {stop}");
                let (dir, folder) = scratch.folder(&case.to_string());
                if old {
                    put(&folder, NAME, b"old");
                }
                let was = folder.look(NAME, MOST).unwrap();
                let mut after = Vec::new();
                let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
                    if stage == at {
                        theft(&dir.join(temporary));
                        after = state(&dir);
                        if stop {
                            return Err("not now".into());
                        }
                    }
                    Ok(())
                });
                match answer {
                    Ok(Put::Stopped(_)) => assert!(stop, "{what}"),
                    Err(_) => assert!(!stop, "{what}"),
                    Ok(_) => panic!("{what}: replaced"),
                }
                assert_eq!(state(&dir), after, "{what}");
                assert!(folder.left().is_empty(), "{what}");
            }
        }
    }
}

/// The settings made another name of the new file before the step: a rename of one name of a file
/// over another does nothing on Unix, and says that it worked. The new file is in place, and no
/// second name of it stays, with what is private in it, unsaid.
#[test]
fn a_new_file_that_has_the_name_already_leaves_no_other() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder
        .replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
            if stage == Stage::Looked {
                std::fs::remove_file(dir.join(NAME)).unwrap();
                std::fs::hard_link(dir.join(temporary), dir.join(NAME)).unwrap();
            }
            Ok(())
        })
        .unwrap();
    // (Windows may refuse such a step; then it is not known to last.)
    let (Put::Done(known) | Put::Unsure(known, _)) = &answer else {
        panic!("{answer:?}");
    };
    assert!(
        cfg!(windows) || matches!(answer, Put::Done(_)),
        "{answer:?}"
    );
    assert!(folder.still_leads_to(NAME, known));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
    assert_eq!(names(&folder), [NAME]);
    assert!(folder.left().is_empty());
}

/// The same, and the second name cannot be removed: that is not said to be done, and it is named.
#[cfg(unix)]
#[test]
fn a_second_name_that_stays_is_said() {
    // SAFETY: `geteuid` cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        return; // (Nothing is shut to root.)
    }
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    let mut name = String::new();
    let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
        if stage == Stage::Looked {
            name = temporary.to_owned();
            std::fs::remove_file(dir.join(NAME)).unwrap();
            std::fs::hard_link(dir.join(temporary), dir.join(NAME)).unwrap();
            set_mode(&dir, 0o500);
        }
        Ok(())
    });
    set_mode(&dir, 0o700);
    let Ok(Put::Unsure(known, _)) = &answer else {
        panic!("{answer:?}");
    };
    assert!(folder.still_leads_to(NAME, known));
    assert_eq!(folder.left(), [&*name]);
    assert!(folder.still_leads_to(&name, known));
}

/// The step fails, after something was done to the file it was to replace. What the answer says is
/// what is there: the old file (an error: nothing was replaced), another program's (`Changed`),
/// or nothing at all, which is never called untouched. (A file system can take the old file's name
/// away before it finds that it cannot give the new one that name: a network one does so with a
/// file that is open. Here the test takes it.)
#[test]
fn what_a_failed_step_left_is_what_is_said() {
    // SAFETY: `geteuid` cannot fail.
    #[cfg(unix)]
    if unsafe { libc::geteuid() } == 0 {
        return; // (Nothing is shut to root.)
    }
    type Act = fn(&Path);
    let theirs: Act = |dir| {
        std::fs::write(dir.join("aside"), "theirs").unwrap();
        std::fs::rename(dir.join("aside"), dir.join(NAME)).unwrap();
    };
    let a_directory: Act = |dir| {
        let _ = std::fs::remove_file(dir.join(NAME));
        std::fs::create_dir(dir.join(NAME)).unwrap();
    };
    #[cfg_attr(windows, allow(unused_mut))]
    let mut cases: Vec<(&str, bool, Act, bool, &str)> = vec![
        (
            "a directory took its name",
            true,
            a_directory,
            false,
            "changed",
        ),
        ("a directory appeared", false, a_directory, false, "changed"),
    ];
    // (On Unix a directory that nobody may write to refuses the step.)
    #[cfg(unix)]
    cases.extend([
        ("nothing", true, (|_| {}) as Act, true, "an error"),
        ("nothing, and nothing was", false, |_| {}, true, "an error"),
        (
            "another program's took its name",
            true,
            theirs,
            true,
            "changed",
        ),
        (
            "it has no name any more",
            true,
            |dir| std::fs::rename(dir.join(NAME), dir.join(".held")).unwrap(),
            true,
            "unsure",
        ),
    ]);
    #[cfg(windows)]
    let _ = theirs;
    let scratch = Scratch::new();
    for (what, old, act, shut, expected) in cases {
        let (dir, folder) = scratch.folder(what);
        if old {
            put(&folder, NAME, b"old");
        }
        let was = folder.look(NAME, MOST).unwrap();
        let mut after = Vec::new();
        let mut name = String::new();
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
            if stage == Stage::Looked {
                act(&dir);
                name = temporary.to_owned();
                after = state(&dir);
                #[cfg(unix)]
                if shut {
                    set_mode(&dir, 0o500);
                }
            }
            Ok(())
        });
        #[cfg(unix)]
        set_mode(&dir, 0o700);
        let said = match &answer {
            Ok(Put::Changed) => "changed",
            Ok(Put::Unsure(..)) => "unsure",
            Ok(_) => "something else",
            Err(_) => "an error",
        };
        assert_eq!(said, expected, "{what}: {answer:?}");
        // The new file could not be removed either where nothing can be: then it is named.
        assert_eq!(folder.left().len(), usize::from(shut), "{what}");
        for left in folder.left() {
            assert_eq!(left, name, "{what}");
        }
        if !shut {
            after.retain(|line| !line.contains(&name));
        }
        assert_eq!(state(&dir), after, "{what}");
        if let Ok(Put::Unsure(known, _)) = &answer {
            // (The new file, which stayed: it is known again wherever it is.)
            std::fs::rename(dir.join(&name), dir.join(NAME)).unwrap();
            assert!(folder.still_leads_to(NAME, known), "{what}");
        }
    }
}

/// A temporary file that cannot be removed holds what was to be written: it is named.
#[test]
fn a_temporary_file_that_stays_is_named() {
    // SAFETY: `geteuid` cannot fail.
    #[cfg(unix)]
    if unsafe { libc::geteuid() } == 0 {
        return; // (Root removes it.)
    }
    // (Nothing in it can be removed; or, on Windows, no file that is read-only.)
    let shut = |dir: &Path, temporary: &str, on: bool| {
        let path = if cfg!(unix) {
            dir.to_path_buf()
        } else {
            dir.join(temporary)
        };
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(on);
        std::fs::set_permissions(&path, permissions).unwrap();
    };
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let mut name = String::new();
    let answer = folder.replace(
        NAME,
        &Found::Nothing,
        b"new",
        0o600,
        &mut |stage, temporary| {
            if stage == Stage::Made {
                return Ok(());
            }
            name = temporary.to_owned();
            shut(&dir, temporary, true);
            Err("not now".into())
        },
    );
    shut(&dir, &name, false);
    assert!(matches!(answer, Ok(Put::Stopped(_))));
    assert_eq!(names(&folder), [&*name]);
    assert_eq!(folder.left(), [&*name]);
    assert!(folder.remove(&name).unwrap());
    // One that is removed is not.
    let (_, folder) = scratch.folder("another");
    let stop = &mut |_: Stage, _: &str| Err("not now".into());
    let answer = folder.replace(NAME, &Found::Nothing, b"new", 0o600, stop);
    assert!(matches!(answer, Ok(Put::Stopped(_))));
    assert!(folder.left().is_empty() && names(&folder).is_empty());
    // One that cannot even be looked at is.
    #[cfg(unix)]
    for at in [Stage::Made, Stage::Written, Stage::Looked] {
        for stop in [false, true] {
            let what = format!("{at:?}, stopped: {stop}");
            let (dir, folder) = scratch.folder(&what);
            let mut name = String::new();
            let mut shut = |stage, temporary: &str| {
                if stage != at {
                    return Ok(());
                }
                name = temporary.to_owned();
                set_mode(&dir, 0);
                if stop { Err("not now".into()) } else { Ok(()) }
            };
            let answer = folder.replace(NAME, &Found::Nothing, b"new", 0o600, &mut shut);
            set_mode(&dir, 0o700);
            match answer {
                Ok(Put::Stopped(_)) => assert!(stop, "{what}"),
                Err(_) => assert!(!stop, "{what}"),
                Ok(_) => panic!("{what}: replaced"),
            }
            assert_eq!(names(&folder), [&*name], "{what}");
            assert_eq!(folder.left(), [&*name], "{what}");
        }
    }
}

/// Moved away before the step, with another program's file at its name: nothing is replaced, and
/// that file stays. Ours is removed where it is found by its handle (Windows); by its name it
/// cannot be found, and it stays what the other program made of it.
#[test]
fn a_temporary_file_that_was_moved_away_is_not_placed() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    let mut taken = PathBuf::new();
    let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
        if stage == Stage::Looked {
            taken = dir.join(temporary);
            std::fs::rename(&taken, dir.join("moved")).unwrap();
            std::fs::write(&taken, "theirs").unwrap();
        }
        Ok(())
    });
    let why = answer.unwrap_err().to_string();
    assert!(why.contains("temporary file"), "{why}");
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"old");
    assert_eq!(std::fs::read(taken).unwrap(), b"theirs");
    assert_eq!(dir.join("moved").exists(), cfg!(unix));
}

/// What another program writes into the temporary file, or lets in, is not put in place.
#[test]
fn a_temporary_file_that_another_program_changed_is_not_placed() {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut changes: Vec<(&str, Change)> = vec![
        ("other bytes", |file| std::fs::write(file, "wen").unwrap()),
        ("fewer bytes", |file| std::fs::write(file, "ne").unwrap()),
        ("more bytes", |file| std::fs::write(file, "newer").unwrap()),
    ];
    #[cfg(unix)]
    changes.push(("another mode", |file| set_mode(file, 0o644)));
    #[cfg(windows)]
    changes.push(("another list", |file| access::grant(file, "*S-1-1-0:R")));
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let before = state(&dir);
    for (what, change) in changes {
        for name in [NAME, "another"] {
            let was = folder.look(name, MOST).unwrap();
            let answer = folder.replace(name, &was, b"new", 0o600, &mut |stage, temporary| {
                if stage == Stage::Written {
                    change(&dir.join(temporary));
                }
                Ok(())
            });
            assert!(answer.is_err(), "{what}, for {name}");
            assert_eq!(state(&dir), before, "{what}, for {name}");
        }
    }
}

// --- what a replacement would lose --------------------------------------------------------

fn seen(folder: &Folder, name: &str) -> Seen {
    match folder.look(name, MOST).unwrap() {
        Found::File(seen) => seen,
        _ => panic!("no file"),
    }
}

/// Another program's data, or a restriction of access, that a new file would not have: it is part
/// of what was seen. Nothing of it is said or changed.
#[test]
fn what_a_replacement_would_lose_is_seen() {
    let scratch = Scratch::new();
    for (n, (what, extra, add)) in metadata::losses().into_iter().enumerate() {
        let (dir, folder) = scratch.folder(&n.to_string());
        let file = dir.join(NAME);
        put(&folder, NAME, b"old");
        assert_eq!(seen(&folder, NAME).extra, None, "{what}");
        add(&file);
        let before = (state(&dir), metadata::all(&file));
        assert_eq!(seen(&folder, NAME).extra, Some(extra), "{what}");
        assert_eq!((state(&dir), metadata::all(&file)), before, "{what}");
    }
}

/// It comes while the new file is being written: the content is as it was, and the file is not.
#[test]
fn what_comes_with_a_file_before_the_last_look_is_a_change() {
    let scratch = Scratch::new();
    for (n, (what, _, add)) in metadata::losses().into_iter().enumerate() {
        let (dir, folder) = scratch.folder(&n.to_string());
        let file = dir.join(NAME);
        put(&folder, NAME, b"old");
        let was = folder.look(NAME, MOST).unwrap();
        let mut before = Default::default();
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
            if stage == Stage::Written {
                add(&file);
                before = metadata::all(&file);
            }
            Ok(())
        });
        assert!(matches!(answer, Ok(Put::Changed)), "{what}: {answer:?}");
        assert_eq!(std::fs::read(&file).unwrap(), b"old", "{what}");
        assert_eq!(metadata::all(&file), before, "{what}");
        assert_eq!(names(&folder), [NAME], "{what}");
    }
}

/// A file can have both, put there in either order. The list is what is told, because it stands
/// in the way of more: a new mode takes nothing from an attribute, but rights from an entry.
#[cfg(unix)]
#[test]
fn an_access_list_is_told_before_an_attribute() {
    let scratch = Scratch::new();
    let [attribute, user, group] = <[_; 3]>::try_from(metadata::losses()).unwrap();
    for (n, list) in [user, group].into_iter().enumerate() {
        for (m, order) in [[attribute, list], [list, attribute]].iter().enumerate() {
            let (dir, folder) = scratch.folder(&format!("{n}-{m}"));
            put(&folder, NAME, b"old");
            for (_, _, add) in order {
                add(&dir.join(NAME));
            }
            let all = metadata::all(&dir.join(NAME));
            assert!(all.contains("user.") && all.contains("posix_acl"), "{all}");
            assert_eq!(seen(&folder, NAME).extra, Some(metadata::Extra::AccessList));
        }
    }
}

/// An attribute stays where only the mode is corrected, and so does the file. An access list that
/// comes to it during that is a change: its entries would lose the rights they give.
#[cfg(unix)]
#[test]
fn a_mode_takes_nothing_from_an_attribute() {
    use std::os::unix::fs::MetadataExt;
    let scratch = Scratch::new();
    let [(_, _, add), user, group] = <[_; 3]>::try_from(metadata::losses()).unwrap();
    let mut case = 0;
    let mut begin = || {
        case += 1;
        let (dir, folder) = scratch.folder(&case.to_string());
        put(&folder, NAME, b"old");
        add(&dir.join(NAME));
        set_mode(&dir.join(NAME), 0o640);
        (dir.join(NAME), folder)
    };
    let (file, folder) = begin();
    let now = || {
        (
            metadata::all(&file),
            std::fs::metadata(&file).unwrap().ino(),
        )
    };
    let before = now();
    let was = folder.look(NAME, MOST).unwrap();
    assert_eq!(seen(&folder, NAME).extra, Some(metadata::Extra::Attributes));
    let answer = folder.set_mode(NAME, &was, 0o600, &mut nothing);
    assert!(matches!(answer, Ok(Put::Done(_))), "{answer:?}");
    assert_eq!((now(), mode(&file)), (before, 0o600));
    assert_eq!(std::fs::read(&file).unwrap(), b"old");
    for (what, _, _) in [user, group] {
        let (file, folder) = begin();
        let kind = if what.contains("user") { 2 } else { 8 };
        let list = metadata::list(&[(kind, 4, 12_345)], 4);
        let was = folder.look(NAME, MOST).unwrap();
        let mut before = Default::default();
        let answer = folder.set_mode(NAME, &was, 0o600, &mut |stage, _| {
            if stage == Stage::Written {
                metadata::set(&file, metadata::LIST, &list);
                before = (metadata::all(&file), mode(&file));
            }
            Ok(())
        });
        assert!(matches!(answer, Ok(Put::Changed)), "{what}: {answer:?}");
        assert_eq!((metadata::all(&file), mode(&file)), before, "{what}");
    }
}

/// What the directory passes on, the new file has as well: a file with that is an ordinary one.
/// (On Unix an entry with other rights than those that are passed on is not, and none is that
/// lets somebody in: in a file that is 0600 nothing is left of what it gives.)
#[test]
fn what_the_directory_passes_on_is_nothing_to_lose() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    metadata::pass_on(&dir);
    std::fs::write(&file, "old").unwrap();
    let before = metadata::all(&file);
    assert!(
        before.contains(if cfg!(unix) { "posix_acl" } else { "Low" }),
        "{before}"
    );
    #[cfg(unix)]
    {
        // (Another program made it, with a mode of its own: the user that is named may read it.)
        assert_eq!(mode(&file) & 0o070, 0o040);
        assert_eq!(seen(&folder, NAME).extra, Some(metadata::Extra::AccessList));
        set_mode(&file, 0o600);
    }
    assert_eq!(seen(&folder, NAME).extra, None);
    for _ in 0..2 {
        assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)));
        assert_eq!(seen(&folder, NAME).extra, None);
        #[cfg(windows)]
        assert_eq!(metadata::all(&file).lines().next(), before.lines().next());
    }
    #[cfg(unix)]
    {
        // (It names the same user, for whom nothing is left of it in a file that is 0600.)
        let entry = metadata::list(&[(2, 4, 12_345)], 0);
        assert!(metadata::all(&file).contains(&format!("{entry:?}")));
        metadata::set(&file, metadata::LIST, &metadata::list(&[(2, 6, 12_345)], 0));
        assert!(seen(&folder, NAME).extra.is_some());
        // Rights for nobody by name are the mode, whatever way they are written.
        metadata::set(&file, metadata::LIST, &metadata::list(&[], 0));
        assert_eq!(seen(&folder, NAME).extra, None);
    }
}

/// Its other name would change with it, so whether it has one is part of what was seen.
#[cfg(unix)]
#[test]
fn another_name_is_seen() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let was = folder.look(NAME, MOST).unwrap();
    assert!(!seen(&folder, NAME).linked);
    let mut link = |stage, _: &str| {
        if stage == Stage::Written {
            std::fs::hard_link(dir.join(NAME), dir.join("other")).unwrap();
        }
        Ok(())
    };
    let answer = folder.set_mode(NAME, &was, 0o640, &mut link).unwrap();
    assert!(matches!(answer, Put::Changed), "{answer:?}");
    assert_eq!(mode(&dir.join("other")), 0o600);
    assert!(seen(&folder, NAME).linked);
}

/// The directory that is held, and what its path leads to now.
#[test]
fn a_directory_that_was_replaced_is_told() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    assert!(folder.is_in_place());
    if std::fs::rename(&dir, scratch.at("away")).is_ok() {
        assert!(!folder.is_in_place());
        std::fs::create_dir(&dir).unwrap();
        assert!(!folder.is_in_place());
    } else {
        assert!(cfg!(windows) && folder.is_in_place());
    }
}

/// The temporary name is free again once the new file is in place: what another program makes
/// there then is not taken for ours.
#[test]
fn what_takes_the_temporary_name_afterwards_is_let_be() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    for _ in 0..2 {
        let was = folder.look(NAME, MOST).unwrap();
        let mut theirs = PathBuf::new();
        let answer = folder
            .replace(NAME, &was, b"new", 0o600, &mut |stage, temporary| {
                if stage == Stage::Placed {
                    theirs = dir.join(temporary);
                    std::fs::write(&theirs, "theirs").unwrap();
                }
                Ok(())
            })
            .unwrap();
        assert!(matches!(answer, Put::Done(_)));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"theirs");
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
    }
}

// --- the mode alone -----------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn a_mode_is_changed_and_nothing_else() {
    use std::os::unix::fs::MetadataExt;
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    std::fs::write(&file, "theirs").unwrap();
    set_mode(&file, 0o644);
    std::fs::write(dir.join("other"), "x").unwrap();
    set_mode(&dir.join("other"), 0o644);
    let others = |dir: &Path| {
        let mut state = state(dir);
        state.retain(|line| !line.contains(NAME));
        state
    };
    let stamp = |file: &Path| {
        let meta = std::fs::metadata(file).unwrap();
        (meta.ino(), meta.mtime_nsec(), std::fs::read(file).unwrap())
    };
    let (before, beside) = (stamp(&file), others(&dir));
    let set = || {
        let was = folder.look(NAME, MOST).unwrap();
        folder.set_mode(NAME, &was, 0o600, &mut nothing).unwrap()
    };
    let Put::Done(known) = set() else {
        panic!("not done")
    };
    assert!(folder.still_leads_to(NAME, &known));
    assert_eq!(mode(&file), 0o600);
    assert_eq!((stamp(&file), others(&dir)), (before, beside));
    // One that is right already is not touched at all.
    let changed = || {
        let meta = std::fs::metadata(&file).unwrap();
        (meta.ctime(), meta.ctime_nsec())
    };
    let before = changed();
    std::thread::sleep(Duration::from_millis(20));
    assert!(matches!(set(), Put::Done(_)));
    assert_eq!(changed(), before);
}

/// A file that is no longer what was seen keeps its mode, whatever it is now and wherever the
/// one that was seen is.
#[cfg(unix)]
#[test]
fn a_mode_is_changed_only_on_what_was_seen() {
    let scratch = Scratch::new();
    let mut case = 0;
    // (At the last moment, what is seen is whether the name still leads to the same file.)
    let moments = [
        (Stage::Written, changes()),
        (Stage::Looked, changes().split_off(1)),
    ];
    for (at, changes) in moments {
        for (what, change) in changes {
            if at == Stage::Looked && what == "another mode" {
                continue;
            }
            case += 1;
            let (dir, folder) = scratch.folder(&case.to_string());
            let file = dir.join(NAME);
            std::fs::write(&file, "old").unwrap();
            set_mode(&file, 0o640);
            let was = folder.look(NAME, MOST).unwrap();
            let mut after = Vec::new();
            let answer = folder
                .set_mode(NAME, &was, 0o600, &mut |stage, _| {
                    if stage == at {
                        change(&file);
                        after = state(&dir);
                    }
                    Ok(())
                })
                .unwrap();
            assert!(matches!(answer, Put::Changed), "{what}, at {at:?}");
            assert_eq!(state(&dir), after, "{what}, at {at:?}");
        }
    }
    let (dir, folder) = scratch.folder("stopped");
    std::fs::write(dir.join(NAME), "old").unwrap();
    set_mode(&dir.join(NAME), 0o644);
    std::os::unix::fs::symlink(NAME, dir.join("link")).unwrap();
    let before = state(&dir);
    let was = folder.look(NAME, MOST).unwrap();
    for at in [Stage::Written, Stage::Looked] {
        let answer = folder
            .set_mode(NAME, &was, 0o600, &mut |stage, _| {
                if stage == at {
                    Err("not now".into())
                } else {
                    Ok(())
                }
            })
            .unwrap();
        assert!(matches!(answer, Put::Stopped(why) if why == "not now"));
    }
    for name in ["link", "missing"] {
        let was = folder.look(name, MOST).unwrap();
        assert!(folder.set_mode(name, &was, 0o600, &mut nothing).is_err());
    }
    // (The file that was seen, asked for under the link's name.)
    let answer = folder.set_mode("link", &was, 0o600, &mut nothing).unwrap();
    assert!(matches!(answer, Put::Changed));
    assert_eq!(state(&dir), before);
}

/// What goes wrong once the mode is changed is told apart too.
#[cfg(unix)]
#[test]
fn a_failure_after_the_mode_is_not_called_untouched() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    let set = |then: &dyn Fn() -> Result<(), String>| {
        std::fs::write(&file, "x").unwrap();
        set_mode(&file, 0o644);
        let was = folder.look(NAME, MOST).unwrap();
        folder
            .set_mode(NAME, &was, 0o600, &mut |stage, _| match stage {
                Stage::Placed => then(),
                _ => Ok(()),
            })
            .unwrap()
    };
    let Put::Unsure(known, why) = set(&|| Err("no flush".into())) else {
        panic!("not unsure")
    };
    assert_eq!(why.to_string(), "no flush");
    assert!(folder.still_leads_to(NAME, &known));
    assert_eq!(mode(&file), 0o600);
    // Another program puts its own file there at once.
    let answer = set(&|| {
        std::fs::write(dir.join("aside"), "theirs").unwrap();
        std::fs::rename(dir.join("aside"), &file).unwrap();
        Ok(())
    });
    assert!(matches!(answer, Put::Unsure(known, _) if !folder.still_leads_to(NAME, &known)));
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs");
}

/// Another name of the file (a hard link) keeps the file and its mode; the name asked for gets
/// a new one with the same bytes.
#[cfg(unix)]
#[test]
fn a_mode_does_not_change_under_another_name() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let away = scratch.at("away");
    std::fs::create_dir(&away).unwrap();
    std::fs::write(away.join("theirs"), "bytes").unwrap();
    set_mode(&away.join("theirs"), 0o644);
    std::fs::hard_link(away.join("theirs"), dir.join(NAME)).unwrap();
    let before = state(&away);
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder.set_mode(NAME, &was, 0o600, &mut nothing).unwrap();
    assert!(matches!(answer, Put::Done(_)));
    assert_eq!(state(&away), before);
    assert_eq!(mode(&dir.join(NAME)), 0o600);
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"bytes");
    assert_eq!(names(&folder), [NAME]);
    // A name that is given while the file is looked at is a change: nothing is done, because the
    // caller has to know that the file is replaced (and to keep what it was). Then as above.
    for (case, at) in [Stage::Written, Stage::Looked].into_iter().enumerate() {
        let name = format!("late-{case}");
        let other = away.join(&name);
        std::fs::write(dir.join(&name), "bytes").unwrap();
        set_mode(&dir.join(&name), 0o644);
        let was = folder.look(&name, MOST).unwrap();
        let answer = folder.set_mode(&name, &was, 0o600, &mut |stage, _| {
            if stage == at && !other.exists() {
                std::fs::hard_link(dir.join(&name), &other).unwrap();
            }
            Ok(())
        });
        assert!(matches!(answer.unwrap(), Put::Changed), "{at:?}");
        assert_eq!((mode(&other), mode(&dir.join(&name))), (0o644, 0o644));
        let now = folder.look(&name, MOST).unwrap();
        let answer = folder.set_mode(&name, &now, 0o600, &mut nothing);
        assert!(matches!(answer.unwrap(), Put::Done(_)), "{at:?}");
        assert_eq!((mode(&other), mode(&dir.join(&name))), (0o644, 0o600));
        assert_eq!(std::fs::read(dir.join(&name)).unwrap(), b"bytes");
        std::fs::remove_file(dir.join(&name)).unwrap();
    }
    // The same, and the name is gone again before anything could be put in the file's place. That
    // it would have been replaced is what the caller has to know, and not whether it still would.
    let (file, other) = (dir.join("brief"), away.join("brief"));
    std::fs::write(&file, "bytes").unwrap();
    set_mode(&file, 0o644);
    let inode = |file: &Path| std::os::unix::fs::MetadataExt::ino(&file.metadata().unwrap());
    let before = inode(&file);
    let was = folder.look("brief", MOST).unwrap();
    let mut stages = Vec::new();
    let answer = folder.set_mode("brief", &was, 0o600, &mut |stage, _| {
        stages.push(stage);
        match stages[..] {
            [Stage::Written, Stage::Looked] => std::fs::hard_link(&file, &other).unwrap(),
            [.., Stage::Made] => std::fs::remove_file(&other).unwrap(),
            _ => {}
        }
        Ok(())
    });
    assert!(matches!(answer, Ok(Put::Changed)), "{answer:?}, {stages:?}");
    assert_eq!(stages, [Stage::Written, Stage::Looked]);
    assert_eq!((inode(&file), mode(&file)), (before, 0o644));
    assert_eq!(mode(&other), 0o644);
    std::fs::remove_file(&file).unwrap();
    // One that has the mode is left as it is, with its other name.
    set_mode(&away.join("theirs"), 0o600);
    std::fs::hard_link(away.join("theirs"), dir.join("linked")).unwrap();
    let before = state(&dir);
    let was = folder.look("linked", MOST).unwrap();
    let answer = folder.set_mode("linked", &was, 0o600, &mut nothing);
    assert!(matches!(answer.unwrap(), Put::Done(_)));
    assert_eq!(state(&dir), before);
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
            assert!(matches!(answer, Put::Done(_)));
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
        let error = folder.replace(link, &was, b"new", 0o600, &mut nothing);
        let why = error.unwrap_err().to_string();
        assert!(why.ends_with("is a link"), "{why}");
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
    // (With a separator at its end, a path leads through a link.)
    let through = link.join("");
    for refused in [
        Folder::open(&link),
        Folder::open_private(&link),
        Folder::open(&through),
        Folder::open_private(&through),
    ] {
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
    let Put::Done(known) = answer else {
        panic!("not done")
    };
    #[cfg(unix)]
    {
        assert_eq!(std::fs::read(aside.join(NAME)).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
        assert!(!folder.still_leads_to(NAME, &known));
        assert_eq!(names(&folder), [NAME]);
        assert!(folder.remove(NAME).unwrap());
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
    }
    #[cfg(windows)]
    {
        assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
        assert!(folder.still_leads_to(NAME, &known));
    }
}

/// Whether the path still leads to the file that was installed, or seen: its name alone says
/// nothing, and neither does its number, which a file system gives again (ext4 does at once).
#[test]
fn the_path_leads_to_the_file_or_to_another() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    for round in 0..50 {
        let Put::Done(installed) = put(&folder, NAME, b"new") else {
            panic!("not done")
        };
        let Found::File(seen) = folder.look(NAME, MOST).unwrap() else {
            panic!("no file")
        };
        assert!(installed == seen.known);
        std::fs::write(&file, "edited in place").unwrap();
        assert!(folder.still_leads_to(NAME, &installed));
        assert!(!folder.still_leads_to("other", &installed));
        std::fs::remove_file(&file).unwrap();
        assert!(!folder.still_leads_to(NAME, &installed));
        std::fs::write(&file, "new").unwrap();
        for known in [&installed, &seen.known] {
            assert!(!folder.still_leads_to(NAME, known), "round {round}");
        }
    }
}

// --- private ------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn a_private_directory_is_private_from_its_creation() {
    // (Under 777 a directory is made that its own user cannot open: an error.)
    let case = "a_private_directory_is_private_from_its_creation";
    let Some(scratch) = under_each_umask(case, &["000", "022", "177", "277"]) else {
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
    assert!(matches!(answer, Put::Done(_)));
    assert_eq!(mode(&dir.join(NAME)), 0o600);
}

#[cfg(unix)]
#[test]
fn a_private_directory_that_is_wider_is_narrowed() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    std::fs::create_dir(&dir).unwrap();
    set_mode(&dir, 0o755);
    for (wide, mode) in [("wide", 0o644), ("group", 0o640), ("others", 0o601)] {
        std::fs::write(dir.join(wide), "x").unwrap();
        set_mode(&dir.join(wide), mode);
    }
    std::fs::create_dir(dir.join("directory")).unwrap();
    set_mode(&dir.join("directory"), 0o755);
    let away = scratch.at("away");
    std::fs::write(&away, "x").unwrap();
    set_mode(&away, 0o644);
    std::os::unix::fs::symlink(&away, dir.join("link")).unwrap();
    std::fs::write(dir.join("unrelated"), "x").unwrap();
    set_mode(&dir.join("unrelated"), 0o644);
    std::fs::hard_link(&away, dir.join("linked")).unwrap();
    let before = (state(&dir), owned::identity(&dir).unwrap());
    let folder = private(&dir);
    assert_eq!(mode(&dir), 0o700);
    // Nothing in it is changed, but the files that are asked for.
    assert_eq!((state(&dir), owned::identity(&dir).unwrap()), before);
    for name in ["directory", "link", "missing"] {
        folder.narrow(name).unwrap();
    }
    // (What is done to a file is done to all its names.)
    let why = folder.narrow("linked").unwrap_err();
    assert!(why.to_string().contains("another name"), "{why}");
    assert_eq!(state(&dir), before.0);
    for wide in ["wide", "group", "others"] {
        folder.narrow(wide).unwrap();
        assert_eq!(mode(&dir.join(wide)), 0o600);
        assert_eq!(std::fs::read(dir.join(wide)).unwrap(), b"x");
    }
    assert_eq!(mode(&dir.join("unrelated")), 0o644);
    assert_eq!(mode(&away), 0o644);
    // An ordinary directory is not touched.
    let (plain, _folder) = scratch.folder("plain");
    set_mode(&plain, 0o755);
    opened(&plain);
    assert_eq!(mode(&plain), 0o755);
}

/// Another `ws` has it open, or a shell is in it: it is private already, and opened.
#[test]
fn a_private_directory_that_is_in_use_is_opened() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    let first = private(&dir);
    put(&first, NAME, b"old");
    let mut child = std::process::Command::new(if cfg!(windows) { "cmd" } else { "cat" });
    #[cfg(windows)]
    child.args(["/d", "/c", "set /p x="]);
    let mut child = child
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let second = Folder::open_private(&dir).map(|folder| {
        let put = put(&folder, NAME, b"new");
        matches!(put, Put::Done(_))
    });
    drop(child.stdin.take());
    child.wait().unwrap();
    assert_eq!(second, Ok(true));
}

/// A file that nobody can open (`question.json`, say) is its own trouble: the directory is
/// opened and made private, and the files beside it are read, narrowed and replaced.
#[test]
fn a_file_that_cannot_be_opened_is_its_own_trouble() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    std::fs::create_dir(&dir).unwrap();
    let shut = dir.join("shut");
    for file in [&shut, &dir.join(NAME)] {
        std::fs::write(file, "old").unwrap();
    }
    #[cfg(unix)]
    {
        set_mode(&dir, 0o755);
        set_mode(&shut, 0o044);
        set_mode(&dir.join(NAME), 0o644);
    }
    // (Somebody has it open alone. Its list can be changed all the same.)
    #[cfg(windows)]
    let held = {
        access::grant(&shut, "*S-1-1-0:R");
        use std::os::windows::fs::OpenOptionsExt;
        let mut alone = std::fs::OpenOptions::new();
        alone.read(true).share_mode(0).open(&shut).unwrap()
    };
    let folder = private(&dir);
    // (Root opens everything.)
    #[cfg(unix)]
    // SAFETY: `geteuid` cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    #[cfg(windows)]
    let root = false;
    assert!(root || folder.look("shut", MOST).is_err());
    assert!(root || folder.narrow("shut").is_err() == cfg!(unix));
    #[cfg(windows)]
    {
        assert_eq!(access::accounts(&access::list(&shut)), access::ours());
        drop(held);
    }
    folder.narrow(NAME).unwrap();
    assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)));
    #[cfg(unix)]
    assert_eq!((mode(&dir), mode(&dir.join(NAME))), (0o700, 0o600));
    #[cfg(windows)]
    for path in [&dir, &dir.join(NAME)] {
        assert_eq!(access::accounts(&access::list(path)), access::ours());
    }
    assert_eq!(names(&folder), [NAME, "shut"]);
}

/// A mode that lets anybody else in is refused in a private directory, before anything is made or
/// changed there.
#[test]
fn a_private_directory_takes_no_wider_mode() {
    let scratch = Scratch::new();
    let dir = scratch.at("private");
    let folder = private(&dir);
    let begun = &mut |stage: Stage, _: &str| -> Result<(), String> { panic!("{stage:?}") };
    for mode in [0o644, 0o640, 0o604, 0o601] {
        let answer = folder.replace(NAME, &Found::Nothing, b"new", mode, begun);
        assert!(answer.is_err(), "{mode:o}");
    }
    assert!(names(&folder).is_empty());
    #[cfg(unix)]
    {
        put(&folder, NAME, b"old");
        let before = state(&dir);
        let was = folder.look(NAME, MOST).unwrap();
        assert!(folder.set_mode(NAME, &was, 0o644, begun).is_err());
        assert_eq!(state(&dir), before);
    }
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

    /// `path` cut off from what it inherits, with this one entry and no other.
    pub fn only(path: &Path, whom: &str) {
        icacls(path, &["/inheritance:r"]);
        // (What a directory without the auto-inherit flag passed on counts as the file's own.)
        let user = format!("*{}", user().0);
        icacls(path, &["/remove", "*S-1-5-18", "*S-1-5-32-544", &user]);
        grant(path, whom);
        let now = list(path);
        assert!(protected(&now) && now.matches('(').count() == 1, "{now}");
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

    /// The line of `dir` that says whose `file` is.
    pub fn owner(file: &Path) -> String {
        let said = run(Command::new("cmd")
            .args(["/d", "/c", "dir", "/q"])
            .arg(file));
        let name = file.file_name().unwrap().to_str().unwrap();
        let line = said.lines().find(|line| line.ends_with(name));
        line.unwrap_or_else(|| panic!("{said}")).to_owned()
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

    /// The user's SID, and how a list spells it.
    pub fn user() -> (String, String) {
        let who = run(Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]));
        let sid = who.trim().rsplit(',').next().unwrap().trim_matches('"');
        // (The machine's own administrator is spelled LA in a list.)
        let spelled = if sid.ends_with("-500") { "LA" } else { sid };
        (sid.to_owned(), spelled.to_owned())
    }

    /// The three who may read what is private: SYSTEM, the administrators, the user.
    pub fn ours() -> BTreeSet<String> {
        BTreeSet::from(["SY".to_owned(), "BA".to_owned(), user().1])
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
    assert!(matches!(answer, Put::Done(_)));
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
    std::fs::write(dir.join("unrelated"), "x").unwrap();
    // A name in it of a file that is somewhere else.
    let away = parent.join("away");
    std::fs::write(&away, "x").unwrap();
    std::fs::hard_link(&away, dir.join("linked")).unwrap();
    let files = ["inherits", "own", "unrelated", "linked"];
    let before = files.map(|name| access::list(&dir.join(name)));
    let folder = private(&dir);
    let list = access::list(&dir);
    assert!(access::protected(&list), "{list}");
    assert_eq!(access::accounts(&list), access::ours());
    // Nothing in it is changed, but the files that are asked for.
    assert_eq!(files.map(|name| access::list(&dir.join(name))), before);
    let why = folder.narrow("linked").unwrap_err();
    assert!(why.to_string().contains("another name"), "{why}");
    folder.narrow("missing").unwrap();
    assert_eq!(files.map(|name| access::list(&dir.join(name))), before);
    // (What a network that is away says too: "the path was not found", and not "the file".)
    assert!(folder.narrow(r"missing\file").is_err());
    assert!(folder.remove(r"missing\file").is_err());
    for name in ["inherits", "own"] {
        folder.narrow(name).unwrap();
        assert_eq!(
            access::accounts(&access::list(&dir.join(name))),
            access::ours()
        );
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"x");
    }
    assert_eq!(access::list(&dir.join("unrelated")), before[2]);
    assert_eq!(access::list(&away), before[3]);
}

/// One that is cut off and passes nothing on to what is made in it is put right. One that does
/// not let its user in at all is an error, and stays as it is.
#[cfg(windows)]
#[test]
fn a_private_directory_that_cannot_be_used_is_put_right() {
    let scratch = Scratch::new();
    let shut = scratch.at("shut");
    std::fs::create_dir(&shut).unwrap();
    access::only(&shut, "*S-1-5-18:(F)");
    let before = access::list(&shut);
    assert!(Folder::open_private(&shut).is_err());
    assert_eq!(access::list(&shut), before);
    access::icacls(&shut, &["/reset"]);
    let user = format!("*{}:(F)", access::user().0);
    for (case, grant) in [&*user, "*S-1-3-4:(F)"].into_iter().enumerate() {
        let dir = scratch.at(&case.to_string());
        std::fs::create_dir(&dir).unwrap();
        access::only(&dir, grant);
        let folder = private(&dir);
        let list = access::list(&dir);
        assert!(access::protected(&list), "{list}");
        assert_eq!(access::accounts(&list), access::ours());
        assert_eq!(list.matches("OICI").count(), 3, "{list}");
        assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)));
        let list = access::list(&dir.join(NAME));
        assert_eq!(access::accounts(&list), access::ours());
    }
}

/// A path longer than the 260 characters that Windows' older calls take.
#[cfg(windows)]
#[test]
fn a_private_directory_may_have_a_long_path() {
    let scratch = Scratch::new();
    let mut dir = scratch.at("long");
    for _ in 0..3 {
        std::fs::create_dir(&dir).unwrap();
        dir.push("x".repeat(100));
    }
    assert!(dir.as_os_str().len() > 260);
    for bytes in [b"old", b"new"] {
        assert!(matches!(put(&private(&dir), NAME, bytes), Put::Done(_)));
    }
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"new");
}

/// A held directory that is empty can become a junction where it is, and keeps its identity:
/// nothing is written into what it then leads to.
#[cfg(windows)]
#[test]
fn a_held_directory_that_became_a_junction_is_not_written_through() {
    let scratch = Scratch::new();
    let away = scratch.at("away");
    std::fs::create_dir(&away).unwrap();
    let dir = scratch.at("private");
    let folder = private(&dir);
    make_a_junction_of(&dir, &away);
    let answer = folder.replace(NAME, &Found::Nothing, b"new", 0o600, &mut |stage, _| {
        panic!("it was made: {stage:?}")
    });
    assert!(answer.is_err());
    assert!(state(&away).is_empty());
    let theirs = away.join(NAME);
    std::fs::write(&theirs, "theirs").unwrap();
    access::grant(&theirs, "*S-1-1-0:R");
    let before = (state(&away), access::list(&theirs));
    assert!(folder.narrow(NAME).is_err());
    assert_eq!((state(&away), access::list(&theirs)), before);
    assert!(folder.remove(NAME).is_err());
    assert!(folder.look(NAME, MOST).is_err());
    assert!(folder.names().is_err());
    assert_eq!((state(&away), access::list(&theirs)), before);
    drop(folder);
    std::fs::remove_dir(&dir).unwrap();
}

/// The empty directory `dir` made a junction to `to`, as itself.
#[cfg(windows)]
fn make_a_junction_of(dir: &Path, to: &Path) {
    use std::ffi::c_void;
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            device: *mut c_void,
            code: u32,
            input: *const c_void,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00a4;
    const MOUNT_POINT: u32 = 0xa000_0003;
    let to = to.to_str().unwrap().trim_start_matches(r"\\?\");
    let to: Vec<u16> = OsString::from(format!(r"\??\{to}")).encode_wide().collect();
    let length = to.len() as u16 * 2;
    // `REPARSE_DATA_BUFFER`: the tag, the length of what follows, a reserved field; where in
    // the names the target and the (empty) name to show are; the names, each with its NUL.
    let mut buffer = MOUNT_POINT.to_le_bytes().to_vec();
    for field in [length + 12, 0, 0, length, length + 2, 0] {
        buffer.extend(field.to_le_bytes());
    }
    for unit in to.into_iter().chain([0, 0]) {
        buffer.extend(unit.to_le_bytes());
    }
    let open = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(0x0200_0000 | 0x0020_0000)
        .open(dir)
        .unwrap();
    // SAFETY: a handle held open, a buffer of the length said, and nothing asked back.
    let done = unsafe {
        DeviceIoControl(
            open.as_raw_handle().cast(),
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr().cast(),
            buffer.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut 0,
            std::ptr::null_mut(),
        )
    };
    assert!(done != 0, "{}", std::io::Error::last_os_error());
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
    assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)));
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
    access::grant(&parent, "*S-1-3-0:(OI)(CI)(IO)(R)");
    access::grant(&parent, "*S-1-5-32-545:(OI)(CI)(IO)(GR,GE)");
    let (sid, user) = access::user();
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
        // (An administrator's program makes files that are the administrators'.)
        access::icacls(&file, &["/setowner", &format!("*{sid}")]);
        access::icacls(&file, &["/reset"]);
        assert!(access::list(&file).contains(&format!(";FR;;;{user})")));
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
        assert!(matches!(answer, Put::Done(_)), "{name}");
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(access::list(&file), before, "{name}");
    }
}

/// What is made where nothing was is the user's, whoever an elevated prompt would make the owner:
/// an entry for whoever makes a file then means the same in it as in the one that replaces it.
#[cfg(windows)]
#[test]
fn a_file_that_it_made_can_be_replaced() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    access::grant(&dir, "*S-1-3-0:(OI)(CI)(IO)(R)");
    assert!(matches!(put(&folder, NAME, b"old"), Put::Done(_)));
    let list = access::list(&dir.join(NAME));
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
    assert!(matches!(answer, Ok(Put::Done(_))), "{list}: {answer:?}");
    assert_eq!(access::list(&dir.join(NAME)), list);
}

/// The settings may belong to the user, to SYSTEM or to the administrators. Those of any other
/// account stay as they are, and that is said in other words than that a list cannot be kept.
/// (To give a file to another account takes an elevated prompt, which CI's is.)
#[cfg(windows)]
#[test]
fn a_file_of_another_account_is_left() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let file = dir.join(NAME);
    let give_to = |whom: &str| access::icacls(&file, &["/setowner", whom]);
    let user = format!("*{}", access::user().0);
    for whom in [&*user, "*S-1-5-18", "*S-1-5-32-544"] {
        put(&folder, NAME, b"old");
        // (So that its list has the marks of what is inherited: the test after this one.)
        access::icacls(&file, &["/reset"]);
        give_to(whom);
        let list = access::list(&file);
        assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)), "{whom}");
        assert_eq!(access::list(&file), list, "{whom}");
    }
    // A service's account, and a group the user may be in.
    for whom in ["*S-1-5-19", "*S-1-5-32-545"] {
        let was = folder.look(NAME, MOST).unwrap();
        give_to(whom);
        let now = || (state(&dir), access::list(&file), access::owner(&file));
        let before = now();
        let found = folder.look(NAME, MOST).unwrap();
        assert!(
            matches!(found, Found::Other("belongs to another user")),
            "{whom}"
        );
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
        assert!(matches!(answer, Ok(Put::Changed)), "{whom}: {answer:?}");
        assert_eq!(now(), before, "{whom}");
        give_to(&user);
        assert_ne!(access::owner(&file), before.2, "{whom}");
    }
}

/// A list whose inherited entries do not say so (CI's temporary directory passes such on) lets
/// the same accounts do the same afterwards. Only the marks are new: Windows' reader of lists
/// finds out what is inherited, for the old file as for the new one. The files are as another
/// program leaves them, in an elevated prompt too (CI's is one): only what a case says is done
/// to them before.
#[cfg(windows)]
#[test]
fn a_list_without_marks_lets_the_same_accounts_in() {
    let scratch = Scratch::new();
    let unmarked = |list: &str| list.replacen("D:AI(", "D:(", 1).replace(";ID;", ";;");
    let user = format!("*{}", access::user().0);
    let cases: [(&str, &[&str]); 5] = [
        ("written", &[]),
        ("the user's", &["/setowner", &user]),
        ("an entry more", &["/grant", "*S-1-5-32-545:(R,W)"]),
        ("a refusal", &["/deny", "*S-1-5-32-546:(W)"]),
        ("cut off", &["/inheritance:d"]),
    ];
    for (case, change) in cases {
        let (dir, folder) = scratch.folder(case);
        let file = dir.join(NAME);
        std::fs::write(&file, "old").unwrap();
        if !change.is_empty() {
            access::icacls(&file, change);
        }
        let before = access::list(&file);
        let was = folder.look(NAME, MOST).unwrap();
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
        assert!(matches!(answer, Ok(Put::Done(_))), "{case}: {answer:?}");
        let after = access::list(&file);
        assert_eq!(unmarked(&after), unmarked(&before), "{case}");
        assert_eq!(access::protected(&after), case == "cut off", "{after}");
        assert_eq!(std::fs::read(&file).unwrap(), b"new", "{case}");
    }
}

/// A file that was moved here keeps what it inherited where it was made, which no new file can
/// be given: it stays, and the error says what is wrong.
#[cfg(windows)]
#[test]
fn a_list_inherited_elsewhere_stops_the_replacement() {
    let scratch = Scratch::new();
    let parent = open_to_everyone(&scratch);
    let elsewhere = scratch.at("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    access::grant(&elsewhere, "*S-1-5-32-545:(OI)(CI)R");
    std::fs::write(elsewhere.join(NAME), "old").unwrap();
    std::fs::rename(elsewhere.join(NAME), parent.join(NAME)).unwrap();
    assert!(access::list(&parent.join(NAME)).contains("(A;ID;FR;;;BU)"));
    let before = state(&parent);
    let folder = opened(&parent);
    let was = folder.look(NAME, MOST).unwrap();
    let answer = folder.replace(NAME, &was, b"new", 0o600, &mut |stage, _| {
        assert!(stage == Stage::Made, "it was written");
        Ok(())
    });
    let why = answer.unwrap_err().to_string();
    assert!(why.contains(NAME) && why.contains("inherited"), "{why}");
    assert!(!why.contains("another user"), "{why}");
    // It says how to look, and not what to change: why the two differ is not known.
    assert!(why.contains("icacls"), "{why}");
    for change in ["/reset", "/setowner", "/grant", "takeown"] {
        assert!(!why.contains(change), "{why}");
    }
    assert_eq!(state(&parent), before);
    // (With the list that its directory passes on, it is an ordinary file again.)
    access::icacls(&parent.join(NAME), &["/reset"]);
    assert!(matches!(put(&folder, NAME, b"new"), Put::Done(_)));
}

/// `file` opened so that others can do no more than `share` with it, and let go after `length`
/// (having `last` done with it).
#[cfg(windows)]
fn hold(
    file: &Path,
    share: u32,
    length: Duration,
    last: fn(&mut std::fs::File),
) -> std::thread::JoinHandle<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(share)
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
    let attempt = |share, length, last| {
        let was = folder.look(NAME, MOST).unwrap();
        let held = hold(&file, share, Duration::from_millis(length), last);
        let started = Instant::now();
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
        let took = started.elapsed();
        held.join().unwrap();
        assert_eq!(names(&folder), [NAME]);
        (answer, took)
    };
    // Shared with nobody, the look is refused; shared to be read and written, only the step.
    for share in [0, 0x1 | 0x2] {
        put(&folder, NAME, b"old");
        let (answer, _) = attempt(share, 200, |_| {});
        assert!(matches!(answer, Ok(Put::Done(_))), "{share}");
        assert_eq!(std::fs::read(&file).unwrap(), b"new");

        put(&folder, NAME, b"old");
        let (answer, _) = attempt(share, 200, |held| held.write_all(b"theirs").unwrap());
        assert!(matches!(answer, Ok(Put::Changed)), "{share}");
        assert_eq!(std::fs::read(&file).unwrap(), b"theirs");

        put(&folder, NAME, b"old");
        let (answer, took) = attempt(share, 3000, |_| {});
        assert!(answer.is_err(), "{share}");
        assert!(took >= Duration::from_secs(1) && took < Duration::from_secs(3));
        assert_eq!(std::fs::read(&file).unwrap(), b"old");
    }
}

/// The same for a part of the file that another program has locked: reading it is refused.
#[cfg(windows)]
#[test]
fn a_file_with_a_lock_in_it_is_waited_for_a_second() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    for (length, is_replaced) in [(200, true), (3000, false)] {
        put(&folder, NAME, b"old");
        let was = folder.look(NAME, MOST).unwrap();
        let mut options = std::fs::OpenOptions::new();
        let locked = options.read(true).write(true).open(dir.join(NAME)).unwrap();
        locked.lock().unwrap();
        let error = folder.look(NAME, MOST).err().unwrap();
        assert_eq!(error.raw_os_error(), Some(33));
        let held = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(length));
            drop(locked);
        });
        let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
        held.join().unwrap();
        assert_eq!(
            matches!(answer, Ok(Put::Done(_))),
            is_replaced,
            "{answer:?}"
        );
        assert_eq!(answer.is_err(), !is_replaced);
        assert_eq!(names(&folder), [NAME]);
    }
}

/// Ours cannot be removed and is somewhere else, and another program's file has its name: that
/// one is not named as one of ours.
#[cfg(windows)]
#[test]
fn another_programs_file_is_not_named_as_ours() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let read_only = |file: &Path, on| {
        let mut permissions = std::fs::metadata(file).unwrap().permissions();
        permissions.set_readonly(on);
        std::fs::set_permissions(file, permissions).unwrap();
    };
    let moved = dir.join("moved");
    let mut taken = PathBuf::new();
    let answer = folder.replace(
        NAME,
        &Found::Nothing,
        b"new",
        0o600,
        &mut |stage, temporary| {
            if stage == Stage::Made {
                return Ok(());
            }
            taken = dir.join(temporary);
            read_only(&taken, true);
            std::fs::rename(&taken, &moved).unwrap();
            std::fs::write(&taken, "theirs").unwrap();
            Err("not now".into())
        },
    );
    assert!(matches!(answer, Ok(Put::Stopped(_))));
    assert_eq!(std::fs::read(&taken).unwrap(), b"theirs");
    // (The control: ours is still there.)
    assert_eq!(std::fs::read(&moved).unwrap(), b"new");
    assert!(folder.left().is_empty());
    read_only(&moved, false);
}

/// Windows refuses to replace a read-only file: an error, and nothing is changed.
#[cfg(windows)]
#[test]
fn a_read_only_file_is_not_replaced() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    put(&folder, NAME, b"old");
    let read_only = |on| {
        let mut permissions = std::fs::metadata(dir.join(NAME)).unwrap().permissions();
        permissions.set_readonly(on);
        std::fs::set_permissions(dir.join(NAME), permissions).unwrap();
    };
    read_only(true);
    let was = folder.look(NAME, MOST).unwrap();
    assert!(matches!(&was, Found::File(seen) if seen.read_only));
    let before = state(&dir);
    let answer = folder.replace(NAME, &was, b"new", 0o600, &mut nothing);
    assert!(answer.is_err());
    assert_eq!(state(&dir), before);
    read_only(false);
}

/// Once the new file is in place `ws` has it open no more: another program can open it, also
/// one that shares it with nobody.
#[cfg(windows)]
#[test]
fn nobody_is_kept_from_the_new_file() {
    let scratch = Scratch::new();
    let (dir, folder) = scratch.folder("d");
    let answer = folder
        .replace(NAME, &Found::Nothing, b"new", 0o600, &mut |stage, _| {
            if stage == Stage::Placed {
                use std::os::windows::fs::OpenOptionsExt;
                let mut alone = std::fs::OpenOptions::new();
                alone.read(true).write(true).share_mode(0);
                let mut file = alone.open(dir.join(NAME)).unwrap();
                std::io::Write::write_all(&mut file, b"theirs").unwrap();
            }
            Ok(())
        })
        .unwrap();
    assert!(matches!(answer, Put::Done(_)));
    assert_eq!(std::fs::read(dir.join(NAME)).unwrap(), b"theirs");
}
