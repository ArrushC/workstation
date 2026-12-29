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
use left::{left_for, link, what_is};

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
    let mut kept = Ok(None);
    let ended = fs::atomic_write_if(&target, NEW, None, &mut || {
        kept = (case.change)(&target);
        true
    });
    if let Err(why) = kept {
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
        if !ended.ok() {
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
