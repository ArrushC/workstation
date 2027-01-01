//! What a write through a temporary file does with that file (0.3.1; the plan of the registry
//! correction, criteria 4 and 5). It is removed after a failed replacement only where the previous
//! whole file is known to have survived; otherwise it is kept, and the error says where and why. And
//! its name is one that no other process, no older `ws` and no leftover has.
//!
//! **How a replacement is made to fail.** `WS_DEBUG_REPLACE=refused:<name>` (a debug build only) in
//! the environment of a process that does the writing: this test, started again for one case
//! (`the_child`). What happens to the old file meanwhile is done by that process itself, in the
//! question that `atomic_write_if` asks right before the replacement.

use std::any::Any;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use ws::core::fs;

#[path = "support/left.rs"]
mod left;
use left::{left_for, link, link_to_directory, what_is};

const NAME: &str = "target.json";
const OLD: &[u8] = b"the old one\n";
const NEW: &[u8] = b"the new one, whole\n";
/// Which case the child is to do.
const CASE: &str = "WS_TEST_REPLACEMENT";

/// A directory of the test's own, removed when it is done with.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let dir = std::env::temp_dir().join(format!("ws-replace-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Place(dir)
    }

    fn target(&self) -> PathBuf {
        self.0.join(NAME)
    }

    /// The name that `ws` before 0.3.1 gives the temporary file of this very process.
    fn old_name(&self) -> PathBuf {
        self.0
            .join(format!(".{NAME}.ws-tmp-{}", std::process::id()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Something that has to stay as it is until the write has ended (an open handle).
type Kept = Option<Box<dyn Any>>;

struct Case {
    name: &'static str,
    /// What is there before the write; `None`: nothing.
    before: Option<&'static [u8]>,
    /// What happens to it between the first look and the failure. `Err`: cannot be made here.
    change: fn(&Path) -> Result<Kept, &'static str>,
    /// What the error says of it. `None`: it is known to have survived, so that nothing is kept.
    says: Option<&'static str>,
}

const GONE: &str = "it is not there now";
const ANOTHER: &str = "what is there now is not what was there before";
const UNKNOWN: &str = "whether it is as it was before cannot be told";

const CASES: &[Case] = &[
    Case {
        name: "nothing-happened",
        before: Some(OLD),
        change: |_| Ok(None),
        says: None,
    },
    Case {
        name: "gone",
        before: Some(OLD),
        change: |at| {
            std::fs::remove_file(at).unwrap();
            Ok(None)
        },
        says: Some(GONE),
    },
    Case {
        name: "another-file-with-the-same-bytes",
        before: Some(OLD),
        change: |at| {
            let other = at.with_file_name("other");
            std::fs::write(&other, OLD).unwrap();
            std::fs::rename(&other, at).unwrap();
            Ok(None)
        },
        says: Some(ANOTHER),
    },
    Case {
        name: "the-same-file-with-other-bytes",
        before: Some(OLD),
        change: |at| {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().write(true).open(at).unwrap();
            file.write_all(b"THE").unwrap();
            Ok(None)
        },
        says: Some(ANOTHER),
    },
    Case {
        name: "cut-short",
        before: Some(OLD),
        change: |at| {
            let file = std::fs::OpenOptions::new().write(true).open(at).unwrap();
            file.set_len(3).unwrap();
            Ok(None)
        },
        says: Some(ANOTHER),
    },
    Case {
        name: "a-link-to-a-copy-in-its-place",
        before: Some(OLD),
        change: |at| {
            let other = at.with_file_name("other");
            std::fs::write(&other, OLD).unwrap();
            std::fs::remove_file(at).unwrap();
            link(at, &other)
                .then_some(None)
                .ok_or("no link can be made")
        },
        says: Some(UNKNOWN),
    },
    Case {
        name: "a-directory-in-its-place",
        before: Some(OLD),
        change: |at| {
            std::fs::remove_file(at).unwrap();
            std::fs::create_dir(at).unwrap();
            Ok(None)
        },
        says: Some(UNKNOWN),
    },
    Case {
        name: "not-to-be-opened",
        before: Some(OLD),
        change: |at| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if left::reads_anything(at.parent().unwrap()) {
                    return Err("root reads it all the same");
                }
                std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o000)).unwrap();
                Ok(None)
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                let alone = std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(at)
                    .unwrap();
                Ok(Some(Box::new(alone)))
            }
        },
        says: Some(UNKNOWN),
    },
    Case {
        name: "none-before-and-none-now",
        before: None,
        change: |_| Ok(None),
        says: Some(GONE),
    },
    Case {
        name: "none-before-and-something-now",
        before: None,
        change: |at| {
            std::fs::write(at, b"someone else's").unwrap();
            Ok(None)
        },
        says: Some(ANOTHER),
    },
];

/// One case, in a process whose replacements of `target.json` are refused.
fn child(case: &Case) {
    let place = Place::new(case.name);
    let target = place.target();
    if let Some(bytes) = case.before {
        std::fs::write(&target, bytes).unwrap();
    }
    let mut kept = None;
    let ended = fs::atomic_write_if(&target, NEW, None, &mut || {
        // (Once: on Windows it is asked again before each further try.)
        kept.get_or_insert_with(|| (case.change)(&target));
        true
    });
    if let Some(Err(why)) = kept {
        println!("not shown here: {}: {why}", case.name);
        return;
    }
    let error = ended.expect_err("the replacement was refused");
    let left = left_for(&place.0, NAME);
    match case.says {
        None => {
            assert_eq!(left, Vec::<PathBuf>::new(), "{error}");
            assert_eq!(error.raw_os_error(), Some(5), "{error}: the system's own");
            assert_eq!(std::fs::read(&target).unwrap(), OLD);
        }
        Some(says) => {
            assert_eq!(left.len(), 1, "the new content is lost: {error}");
            assert_eq!(std::fs::read(&left[0]).unwrap(), NEW);
            let kept = format!("what was to replace it is kept: {}", left[0].display());
            let said = error.to_string();
            assert!(said.contains(says) && said.contains(&kept), "{said}");
        }
    }
}

#[test]
fn the_child() {
    if let Ok(name) = std::env::var(CASE) {
        child(CASES.iter().find(|case| case.name == name).unwrap());
    }
}

/// This test's program, started again for `case`, with the replacement of `target.json` refused.
fn again(case: &str) -> left::Ended {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "the_child", "--nocapture"])
        .env(CASE, case)
        .env("WS_DEBUG_REPLACE", format!("refused:{NAME}"));
    left::start(command, "").finish()
}

/// Criterion 4: what is there afterwards decides, and never that *something* has the name.
#[test]
fn the_new_file_goes_only_where_the_old_one_is_known_to_have_survived() {
    let mut wrong = Vec::new();
    for case in CASES {
        let ended = again(case.name);
        assert!(ended.out.contains("1 passed") || !ended.ok(), "{ended:?}");
        print!("{}: {}", case.name, if ended.ok() { "holds\n" } else { "" });
        for line in ended.out.lines().filter(|line| line.contains("not shown")) {
            println!("{line}");
        }
        if !ended.ok() {
            println!("does not hold: {}", ended.err);
            wrong.push(case.name);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Of the three functions that write, each keeps it.
#[test]
fn each_of_the_three_functions_keeps_it() {
    const HOW: &str = "WS_TEST_REPLACEMENT_BY";
    if let Ok(how) = std::env::var(HOW) {
        let place = Place::new(&format!("by-{how}"));
        let target = place.target();
        let error = match how.as_str() {
            "write" => fs::atomic_write(&target, NEW, Some(fs::PRIVATE)).unwrap_err(),
            "existing" => fs::atomic_write_existing(&target, NEW, None).unwrap_err(),
            _ => fs::atomic_write_if(&target, NEW, None, &mut || true).unwrap_err(),
        };
        let left = left_for(&place.0, NAME);
        assert_eq!(left.len(), 1, "{how}: the new content is lost: {error}");
        assert!(error.to_string().contains(&left[0].display().to_string()));
        return;
    }
    let mut wrong = Vec::new();
    for how in ["write", "existing", "if"] {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "each_of_the_three_functions_keeps_it"])
            .env(HOW, how)
            .env("WS_DEBUG_REPLACE", format!("refused:{NAME}"));
        let ended = left::start(command, "").finish();
        if !(ended.ok() && ended.out.contains("1 passed")) {
            println!("{how}: {}{}", ended.out, ended.err);
            wrong.push(how);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The clean-up removes the file that this very write made, and not another one that has its name
/// by then.
#[test]
fn a_file_that_took_the_temporary_files_name_is_not_removed() {
    let place = Place::new("taken");
    let target = place.target();
    std::fs::write(&target, OLD).unwrap();
    let mut theirs = PathBuf::new();
    let replaced = fs::atomic_write_if(&target, NEW, None, &mut || {
        theirs = left_for(&place.0, NAME).pop().unwrap();
        std::fs::remove_file(&theirs).unwrap();
        std::fs::write(&theirs, b"someone else's").unwrap();
        false
    });
    assert!(!replaced.unwrap());
    assert_eq!(std::fs::read(&target).unwrap(), OLD);
    assert_eq!(
        std::fs::read(&theirs).expect("another's file was removed"),
        b"someone else's"
    );
}

/// What takes the temporary file's name right before the replacement: another file, a link to one, a
/// directory, or nothing.
type Taken = (&'static str, fn(&Path) -> bool);
const TAKEN: &[Taken] = &[
    ("another file", |at| {
        std::fs::write(at.with_file_name("theirs"), b"someone else's").unwrap();
        std::fs::rename(at.with_file_name("theirs"), at).is_ok()
    }),
    ("a link to a file", |at| {
        std::fs::write(at.with_file_name("theirs"), b"someone else's").unwrap();
        std::fs::remove_file(at).unwrap();
        link(at, &at.with_file_name("theirs"))
    }),
    ("a directory", |at| {
        std::fs::remove_file(at).unwrap();
        std::fs::create_dir(at).is_ok()
    }),
    ("nothing", |at| std::fs::remove_file(at).is_ok()),
];

/// A file that took the temporary file's name is not put in the target's place: the write fails, the
/// target is what it was, and what has the name now is not touched.
#[test]
fn what_took_the_temporary_files_name_is_not_put_in_place() {
    let mut wrong = Vec::new();
    for (what, take) in TAKEN {
        for before in [Some(OLD), None] {
            let place = Place::new(&format!("took-{}-{}", what.len(), before.is_some()));
            let target = place.target();
            if let Some(bytes) = before {
                std::fs::write(&target, bytes).unwrap();
            }
            let was = what_is(&target);
            let mut taken = None;
            let ended = fs::atomic_write_if(&target, NEW, None, &mut || {
                // (Once: on Windows it is asked again before each further try.)
                taken.get_or_insert_with(|| {
                    let name = left_for(&place.0, NAME).pop().unwrap();
                    let is_made = take(&name);
                    let now = what_is(&name);
                    (name, is_made, now)
                });
                true
            });
            let (name, is_made, theirs) = taken.unwrap();
            if !is_made {
                println!("not shown here: {what}");
                continue;
            }
            // (Where nothing was there, what was to be written is kept under another name.)
            let kept = left_for(&place.0, NAME)
                .iter()
                .any(|file| *file != name && std::fs::read(file).is_ok_and(|now| now == NEW));
            let holds = ended.is_err()
                && what_is(&target) == was
                && what_is(&name) == theirs
                && kept == before.is_none();
            if !holds {
                println!(
                    "{what}, {}: {ended:?}; there now: {}; kept: {kept}",
                    if before.is_some() {
                        "over one"
                    } else {
                        "over none"
                    },
                    what_is(&target)
                );
                wrong.push(format!("{what}, before: {}", before.is_some()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The temporary file is still the one that was made, and another program has written to it. On Windows
/// that is not let, and all is well. On Linux nobody can be kept from it: what is in place then is not
/// what was to be, which is said, and that is kept, whole.
#[test]
fn a_temporary_file_that_is_written_to() {
    for before in [Some(OLD), None] {
        let place = Place::new(&format!("written-to-{}", before.is_some()));
        let target = place.target();
        if let Some(bytes) = before {
            std::fs::write(&target, bytes).unwrap();
        }
        let mut was_let = false;
        let ended = fs::atomic_write_if(&target, NEW, None, &mut || {
            let temp = left_for(&place.0, NAME).pop().unwrap();
            let is = what_is(&temp);
            was_let = std::fs::write(&temp, b"someone else's").is_ok();
            // (The same file: only its content is another.)
            let number = |what: &str| what.split(',').nth(1).map(str::to_string);
            assert_eq!(number(&is), number(&what_is(&temp)));
            true
        });
        assert_eq!(was_let, cfg!(unix), "{ended:?}");
        if was_let {
            let said = ended.expect_err("that is no success").to_string();
            assert!(said.contains("another program changed it"), "{said}");
            assert_eq!(std::fs::read(&target).unwrap(), b"someone else's");
            let left = left_for(&place.0, NAME);
            assert_eq!(left.len(), 1, "{said}");
            assert_eq!(std::fs::read(&left[0]).unwrap(), NEW);
            assert!(said.contains(&left[0].display().to_string()), "{said}");
        } else {
            assert!(ended.unwrap());
            assert_eq!(std::fs::read(&target).unwrap(), NEW);
            assert_eq!(left_for(&place.0, NAME), Vec::<PathBuf>::new());
        }
    }
}

/// A path without a directory, one that is relative, and one that is longer than Windows takes as it is
/// (its rename through the handle is given a whole path).
#[test]
fn short_and_long_paths_are_replaced_alike() {
    const HERE: &str = "WS_TEST_PATHS";
    if std::env::var_os(HERE).is_some() {
        let long: PathBuf = (0..6).map(|n| format!("{n}{}", "x".repeat(60))).collect();
        let whole = std::env::current_dir().unwrap().join(long);
        assert!(whole.as_os_str().len() > 300);
        for dir in [
            Path::new(""),
            Path::new("sub"),
            Path::new("./sub/../sub/b"),
            &whole,
        ] {
            let target = dir.join(NAME);
            for data in [OLD, NEW] {
                fs::atomic_write(&target, data, Some(fs::PRIVATE))
                    .unwrap_or_else(|error| panic!("{}: {error}", target.display()));
                assert_eq!(std::fs::read(&target).unwrap(), data);
            }
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            assert_eq!(left_for(dir, NAME), Vec::<PathBuf>::new());
        }
        return;
    }
    let place = Place::new("paths");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "short_and_long_paths_are_replaced_alike"])
        .current_dir(&place.0)
        .env(HERE, "1");
    let ended = left::start(command, "").finish();
    assert!(ended.ok() && ended.out.contains("1 passed"), "{ended:?}");
}

/// A directory of the test's own on another file system than `place`, where this machine has one.
fn elsewhere(place: &Path) -> Option<Place> {
    let system = |dir: &Path| ws::core::owned::identity(dir).ok().map(|is| is.device);
    let others = [
        Path::new("/dev/shm"),
        Path::new(env!("CARGO_TARGET_TMPDIR")),
    ];
    let other = others
        .into_iter()
        .find(|dir| dir.is_dir() && system(dir) != system(place));
    let Some(other) = other else {
        println!("not shown here: this machine has one file system");
        return None;
    };
    let dir = other.join(format!("ws-replace-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    Some(Place(dir))
}

/// The private directory for what has to be kept (`aside`), as it can be, and whether it is used then:
/// made for it, on another file system, not to be written to, something else, or a link to elsewhere.
type Aside = (&'static str, fn(&Path) -> bool, bool);
const ASIDE: &[Aside] = &[
    ("not there yet", |_| true, true),
    ("there", |at| std::fs::create_dir(at).is_ok(), true),
    ("a file", |at| std::fs::write(at, b"a file").is_ok(), false),
    (
        "a link to a directory",
        |at| {
            std::fs::create_dir(at.with_file_name("theirs")).unwrap();
            link_to_directory(at, &at.with_file_name("theirs"));
            true
        },
        false,
    ),
    (
        "a link to nowhere",
        |at| link(at, &at.with_file_name("nowhere")),
        false,
    ),
    #[cfg(unix)]
    (
        "below a directory that is closed",
        |at| {
            use std::os::unix::fs::PermissionsExt;
            let parent = at.parent().unwrap();
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o500)).unwrap();
            !left::reads_anything(parent.parent().unwrap())
        },
        false,
    ),
];

/// A dotfile whose replacement failed, and the previous one is gone: what was to replace it is in `aside`
/// where that can be, and otherwise where it was written first. There is a whole one in every case, just
/// one, and it is named; and nothing is put behind a link.
#[test]
fn what_is_kept_is_kept_somewhere_whatever_the_private_directory_is() {
    const HOW: &str = "WS_TEST_ASIDE";
    if let Ok(how) = std::env::var(HOW) {
        let (n, is_elsewhere) = how.split_once(' ').unwrap();
        let (what, make, is_used) = &ASIDE[n.parse::<usize>().unwrap()];
        let place = Place::new(&format!("aside-{}", how.replace(' ', "-")));
        let state = place.0.join("state");
        let other = (is_elsewhere == "true")
            .then(|| elsewhere(&place.0))
            .flatten();
        if is_elsewhere == "true" && other.is_none() {
            return;
        }
        let state = other.as_ref().map_or(&state, |other| &other.0);
        std::fs::create_dir_all(state).unwrap();
        let (aside, managed) = (state.join("kept"), place.0.join("managed"));
        std::fs::create_dir(&managed).unwrap();
        let target = managed.join(NAME);
        std::fs::write(&target, OLD).unwrap();
        if make(&aside) {
            let ended = fs::atomic_write_by(
                [&place.0, &aside],
                &target,
                NEW,
                None,
                &fs::seen(&target, u64::MAX).unwrap(),
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(state, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
            let said = ended.expect_err("it was made to fail").to_string();
            assert!(!target.exists(), "{said}");
            let mut left = left_for(&place.0, NAME);
            assert_eq!(left.is_empty(), *is_used, "{what}: {said}");
            if *is_used {
                left = left_for(&aside, NAME);
            }
            assert_eq!(left.len(), 1, "{what}: {said}");
            assert_eq!(std::fs::read(&left[0]).unwrap(), NEW);
            assert!(
                said.contains(&format!("is kept: {}", left[0].display())),
                "{said}"
            );
            assert_eq!(left_for(&managed, NAME), Vec::<PathBuf>::new());
            let theirs = std::fs::read_dir(state.join("theirs"))
                .into_iter()
                .flatten();
            assert_eq!(theirs.count(), 0, "it is behind the link");
        } else {
            println!("not shown here: {what}");
        }
        return;
    }
    let mut wrong = Vec::new();
    for (n, (what, ..)) in ASIDE.iter().enumerate() {
        for is_elsewhere in [false, true] {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "what_is_kept_is_kept_somewhere_whatever_the_private_directory_is",
                    "--nocapture",
                ])
                .env(HOW, format!("{n} {is_elsewhere}"))
                .env("WS_DEBUG_REPLACE", format!("gone:{NAME}"));
            let ended = left::start(command, "").finish();
            for line in ended.out.lines().filter(|line| line.contains("not shown")) {
                println!("{}: {line}", what);
            }
            if !(ended.ok() && ended.out.contains("1 passed")) {
                println!("{}, elsewhere: {is_elsewhere}: {ended:?}", what);
                wrong.push(what);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The directory that a file is written by way of is on another file system than the file: no rename leads
/// from there, and beside the file nothing is written, not even for a moment, because mise may copy what lies
/// there. The file stays as it is, and that is an error.
#[test]
fn a_file_on_another_file_system_is_not_written_beside_itself() {
    let place = Place::new("two-systems");
    let Some(other) = elsewhere(&place.0) else {
        return;
    };
    let target = place.target();
    std::fs::write(&target, OLD).unwrap();
    let (dirs, before) = (
        [&*other.0, &other.0.join("kept")],
        fs::seen(&target, u64::MAX).unwrap(),
    );
    // (A directory that nothing can be made in: what were written beside the file would fail otherwise.)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&place.0, std::fs::Permissions::from_mode(0o500)).unwrap();
    }
    let ended = fs::atomic_write_by(dirs, &target, NEW, None, &before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&place.0, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let error = ended.expect_err("it was written all the same");
    assert_eq!(error.kind(), std::io::ErrorKind::CrossesDevices, "{error}");
    assert_eq!(std::fs::read(&target).unwrap(), OLD);
    for dir in [&place.0, &other.0] {
        assert_eq!(left_for(dir, NAME), Vec::<PathBuf>::new());
    }
    assert!(!other.0.join("kept").exists(), "nothing had to be kept");
}

/// What the target was made from is gone, so that the question is answered with no: the new file may
/// be the last whole copy, and is kept.
#[test]
fn a_no_because_the_target_is_gone_keeps_the_new_file() {
    let place = Place::new("no-and-gone");
    let target = place.target();
    std::fs::write(&target, OLD).unwrap();
    let ended = fs::atomic_write_if(&target, NEW, None, &mut || {
        std::fs::remove_file(&target).unwrap();
        false
    });
    let left = left_for(&place.0, NAME);
    assert_eq!(left.len(), 1, "the last copy was removed: {ended:?}");
    assert_eq!(std::fs::read(&left[0]).unwrap(), NEW);
    let said = ended.expect_err("nothing was replaced").to_string();
    assert!(said.contains(GONE), "{said}");
    assert!(said.contains(&left[0].display().to_string()), "{said}");
}

/// The name says whose it is (as before), and then something that nobody can know beforehand.
#[test]
fn every_temporary_file_has_a_name_of_its_own() {
    let place = Place::new("names");
    let mut seen = Vec::new();
    for _ in 0..5 {
        fs::atomic_write_if(&place.target(), NEW, None, &mut || {
            seen.extend(left_for(&place.0, NAME));
            true
        })
        .unwrap();
    }
    let start = format!("{}-", place.old_name().display());
    for path in &seen {
        let path = path.display().to_string();
        let random = path
            .strip_prefix(&start)
            .unwrap_or_else(|| panic!("{path}"));
        let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        assert!(random.len() == 16 && random.bytes().all(is_hex), "{path}");
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 5);
    assert_eq!(left_for(&place.0, NAME), Vec::<PathBuf>::new());
}

/// Have `path` refuse everybody who would write to it, for as long as what is returned is kept (on
/// Unix: from now on). It can still be removed.
fn close_to_writers(path: &Path) -> std::fs::File {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = std::fs::File::open(path).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
        file
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let (to_read, to_remove) = (0x1, 0x4);
        let mut options = std::fs::OpenOptions::new();
        options
            .read(true)
            .share_mode(to_read | to_remove)
            .open(path)
            .unwrap()
    }
}

/// T1, T2, T4: whatever lies under the name that an older `ws` with this process's own id would
/// take stays as it is, and the write goes on.
#[test]
fn what_lies_under_this_processs_old_name_is_not_touched() {
    let mut wrong = Vec::new();
    for kind in ["a file", "a closed file", "a link", "a directory"] {
        let place = Place::new(&format!("old-{}", kind.replace(' ', "-")));
        let (target, leftover) = (place.target(), place.old_name());
        let victim = place.0.join("victim");
        std::fs::write(&victim, b"not to be written over").unwrap();
        std::fs::write(&target, OLD).unwrap();
        match kind {
            "a directory" => std::fs::create_dir(&leftover).unwrap(),
            "a link" => {
                if !link(&leftover, &victim) {
                    continue;
                }
            }
            _ => std::fs::write(&leftover, b"a kept copy").unwrap(),
        }
        let held = (kind == "a closed file").then(|| close_to_writers(&leftover));
        if kind == "a file" {
            let long_ago = SystemTime::now() - Duration::from_secs(86_400);
            let file = std::fs::File::options().write(true).open(&leftover);
            file.unwrap().set_modified(long_ago).unwrap();
        }
        let before = what_is(&leftover);
        let ended = fs::atomic_write(&target, NEW, None);
        let now = (
            std::fs::read(&target).unwrap(),
            std::fs::read(&victim).unwrap(),
        );
        drop(held);
        let holds = ended.is_ok()
            && now == (NEW.to_vec(), b"not to be written over".to_vec())
            && what_is(&leftover) == before;
        if !holds {
            println!(
                "{kind}: {ended:?}; before: {before}; now: {}",
                what_is(&leftover)
            );
            wrong.push(kind);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// E1 and E2 as Windows itself makes them: another program holds the old file open without letting
/// it be replaced, for a moment, or for longer than `ws` tries.
#[cfg(windows)]
#[test]
fn a_file_that_another_program_holds() {
    use std::os::windows::fs::OpenOptionsExt;
    let hold = |target: &Path| {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).share_mode(0x1).open(target).unwrap()
    };
    let place = Place::new("held");
    let target = place.target();
    std::fs::write(&target, OLD).unwrap();
    let held = hold(&target);
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(held);
    });
    fs::atomic_write(&target, NEW, None).unwrap();
    letting_go.join().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), NEW);
    assert_eq!(left_for(&place.0, NAME), Vec::<PathBuf>::new());

    std::fs::write(&target, OLD).unwrap();
    let held = hold(&target);
    let error = fs::atomic_write(&target, NEW, None).unwrap_err();
    drop(held);
    assert!(matches!(error.raw_os_error(), Some(5 | 32)), "{error}");
    assert_eq!(std::fs::read(&target).unwrap(), OLD);
    assert_eq!(left_for(&place.0, NAME), Vec::<PathBuf>::new());
}

/// While Windows tries again, because another program holds the old file, or the old one is being removed:
/// what happens meanwhile, and what has to come of it. (The new one is held by `ws` itself, so that nobody
/// can hold it against its rename.)
#[cfg(windows)]
#[test]
fn what_comes_while_windows_tries_again() {
    use std::os::windows::fs::OpenOptionsExt;
    const LATER: &[u8] = b"put there meanwhile\n";
    type Meanwhile = fn(&Path, &Path);
    // (What happens; whether the old one goes then or is only held; how; what is there at the end;
    // whether that is a success; what lies beside it.)
    type Case = (
        &'static str,
        bool,
        Meanwhile,
        &'static [u8],
        bool,
        &'static [&'static [u8]],
    );
    let cases: [Case; 5] = [
        ("nothing", false, |_, _| {}, NEW, true, &[]),
        ("it goes", true, |_, _| {}, NEW, true, &[]),
        (
            "it goes, and another one comes",
            true,
            |target, _| std::fs::write(target, LATER).unwrap(),
            LATER,
            false,
            &[NEW],
        ),
        (
            "another takes the new one's name",
            false,
            |target, temp| {
                let other = target.with_file_name("other");
                std::fs::write(&other, LATER).unwrap();
                std::fs::rename(&other, temp).unwrap();
            },
            OLD,
            false,
            &[LATER],
        ),
        (
            "the new one gets another name, and another file its own",
            false,
            |target, temp| {
                std::fs::rename(temp, target.with_file_name("moved")).unwrap();
                std::fs::write(temp, LATER).unwrap();
            },
            NEW,
            true,
            &[LATER],
        ),
    ];
    let mut wrong = Vec::new();
    for (n, (what, goes, meanwhile, now, is_done, beside)) in cases.into_iter().enumerate() {
        let place = Place::new(&format!("again-{n}"));
        let target = place.target();
        std::fs::write(&target, OLD).unwrap();
        let mut later = None;
        let ended = fs::atomic_write_if(&target, NEW, None, &mut || {
            // (Asked a second time, it says yes and does nothing.)
            if later.is_none() {
                let temp = left_for(&place.0, NAME).pop().unwrap();
                let held = if goes {
                    left::being_removed(&target)
                } else {
                    let mut options = std::fs::OpenOptions::new();
                    options.read(true).share_mode(0x1).open(&target).unwrap()
                };
                let target = target.clone();
                later = Some(std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(150));
                    if goes {
                        drop(held);
                        meanwhile(&target, &temp);
                    } else {
                        meanwhile(&target, &temp);
                        std::thread::sleep(Duration::from_millis(250));
                        drop(held);
                    }
                }));
            }
            true
        });
        later.unwrap().join().unwrap();
        let there = std::fs::read(&target).unwrap_or_default();
        let left: Vec<_> = left_for(&place.0, NAME)
            .iter()
            .map(|file| std::fs::read(file).unwrap())
            .collect();
        if ended.is_ok() != is_done || there != now || left != beside {
            println!("{what}: {ended:?}; there: {there:?}; beside it: {left:?}");
            wrong.push(what);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// A dotfile that an editor holds and saves in place while Windows tries again: the same file, with
/// something else in it, which is in no backup. It stays, and the write says that it failed.
#[cfg(windows)]
#[test]
fn a_dotfile_that_is_saved_while_windows_tries_again_stays() {
    use std::os::windows::fs::OpenOptionsExt;
    const LATER: &[u8] = b"saved meanwhile\n";
    let place = Place::new("saved");
    let target = place.target();
    std::fs::write(&target, OLD).unwrap();
    let mut options = std::fs::OpenOptions::new();
    let held = options.read(true).share_mode(0x1 | 0x2);
    let held = held.open(&target).unwrap();
    let editor = std::thread::spawn({
        let (dir, target) = (place.0.clone(), target.clone());
        move || {
            while left_for(&dir, NAME).is_empty() {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(100));
            std::fs::write(&target, LATER).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        }
    });
    let before = fs::seen(&target, u64::MAX).unwrap();
    let dirs = [&*place.0, &place.0.join("kept")];
    let ended = fs::atomic_write_by(dirs, &target, NEW, None, &before);
    editor.join().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), LATER, "{ended:?}");
    assert!(ended.is_err());
}

// --- what the review of 0.3.1 found -----------------------------------------------------------------

/// A temporary file that cannot be removed is said, with its name: it lies beside the file from now
/// on, where it is taken for one that was to replace it.
#[cfg(unix)]
#[test]
fn a_temporary_file_that_stays_is_said() {
    use std::os::unix::fs::PermissionsExt;
    const HERE: &str = "WS_TEST_STAYS";
    let mode = |dir: &Path, mode| {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    if std::env::var_os(HERE).is_some() {
        let place = Place::new("stays");
        if left::reads_anything(&place.0) {
            println!("not shown: this account is not held to permissions");
            return;
        }
        let target = place.target();
        std::fs::write(&target, OLD).unwrap();
        let replaced = fs::atomic_write_if(&target, NEW, None, &mut || {
            mode(&place.0, 0o500);
            false
        });
        mode(&place.0, 0o700);
        assert!(!replaced.unwrap());
        assert_eq!(
            left_for(&place.0, NAME).len(),
            1,
            "it was removed after all"
        );
        println!("stays: {}", left_for(&place.0, NAME)[0].display());
        return;
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "a_temporary_file_that_stays_is_said",
            "--nocapture",
        ])
        .env(HERE, "1");
    let ended = left::start(command, "").finish();
    assert!(ended.ok() && ended.out.contains("1 passed"), "{ended:?}");
    let Some(stays) = ended
        .out
        .lines()
        .find_map(|line| line.split_once("stays: "))
    else {
        assert!(ended.out.contains("not shown"), "{ended:?}");
        return;
    };
    assert!(ended.err.contains(stays.1), "it is not said: {ended:?}");
    assert!(ended.err.contains("Remove it"), "{ended:?}");
}

/// A replacement that was made though a failure was reported (a network that lost the answer) is one
/// that was made.
#[test]
fn a_replacement_that_took_effect_is_no_failure() {
    const HERE: &str = "WS_TEST_MADE";
    if std::env::var_os(HERE).is_some() {
        let place = Place::new("made");
        let target = place.target();
        std::fs::write(&target, OLD).unwrap();
        let ended = fs::atomic_write(&target, NEW, None);
        assert_eq!(std::fs::read(&target).unwrap(), NEW, "it was not made");
        assert_eq!(left_for(&place.0, NAME), Vec::<PathBuf>::new());
        ended.unwrap();
        return;
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "a_replacement_that_took_effect_is_no_failure"])
        .env(HERE, "1")
        .env("WS_DEBUG_REPLACE", format!("made:{NAME}"));
    let ended = left::start(command, "").finish();
    assert!(ended.ok() && ended.out.contains("1 passed"), "{ended:?}");
}
