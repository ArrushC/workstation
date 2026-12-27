//! Phase 3, stage 3.1a (S4): a merge of the Claude settings from its beginning to its end
//! (`provision::transaction`; the design's 6.2 to 6.6), on a host of the test's own.
//!
//! The other program of a case is the test itself, called at a step of the run (`other`). A run
//! that is stopped ends at such a step and does nothing more. No sleep stands for an ordering.

#[cfg(windows)]
#[path = "support/access.rs"]
mod access;
#[path = "support/metadata.rs"]
mod metadata;
#[path = "support/settings_host.rs"]
mod settings_host;

use std::cell::{Cell, RefCell};
use std::path::Path;

use settings_host::*;
use ws::core::json::{self, Json};
#[cfg(unix)]
use ws::core::owned;
use ws::provision::folder::{Extra, Stage};
use ws::provision::rules::Decision;
#[cfg(unix)]
use ws::provision::transaction::{Answer, Places, compare};
use ws::provision::transaction::{Began, Fate, Merged, Why, run};

const MARK: &str = "\u{feff}";

/// The state that a decision has to name.
fn state(merged: &Merged) -> String {
    merged.state.clone().expect("no state")
}

// --- the states of the file (6.2) ---------------------------------------------------------

#[test]
fn each_state_that_is_left() {
    type Is = fn(&Why) -> bool;
    let malformed: Is = |why| matches!(why, Why::Malformed(_));
    let blank: Is = |why| matches!(why, Why::WhiteSpace);
    let deep = format!("{}{}", "[".repeat(65), "]".repeat(65));
    let bytes: [(&str, Vec<u8>, Is); 14] = [
        ("no bytes", b"".to_vec(), |why| matches!(why, Why::Empty)),
        ("white space", b" \r\n\t".to_vec(), blank),
        ("only a mark", MARK.into(), blank),
        ("a mark and white space", format!("{MARK}\n").into(), blank),
        (
            "not UTF-8",
            [br#"{"privatenote":""#, &b"\xff\"}"[..]].concat(),
            malformed,
        ),
        ("not JSON", b"{privatenote}".to_vec(), malformed),
        ("cut off", br#"{"a":"privatenote"#.to_vec(), malformed),
        ("two documents", b"{} {}".to_vec(), malformed),
        ("a list", br#"["privatenote"]"#.to_vec(), malformed),
        (
            "a name twice",
            br#"{"a":{"privatenote":1,"privatenote":2}}"#.to_vec(),
            malformed,
        ),
        ("a lone surrogate", br#"{"a":"\ud800"}"#.to_vec(), malformed),
        ("too deep", deep.into(), malformed),
        (
            "a number that none is",
            br#"{"a":1e999}"#.to_vec(),
            malformed,
        ),
        ("two marks", format!("{MARK}{MARK}{{}}").into(), malformed),
    ];
    for (case, bytes, is) in bytes {
        for already_merged in [false, true] {
            let host = if already_merged {
                Host::merged()
            } else {
                Host::new()
            };
            host.write(&bytes);
            let before = host.tree();
            let failure = host.refused();
            assert!(is(&failure.why), "{case}: {failure}");
            assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
            assert_eq!(host.tree(), before, "{case}");
            let said = failure.to_string();
            let settings = host.settings().display().to_string();
            assert!(
                said.contains(&settings) && said.contains("as they were"),
                "{said}"
            );
            assert!(said.contains("not updated"), "{said}");
        }
    }
    // Where it is wrong: the line and the column, in characters.
    let host = Host::new();
    host.write([" {\n \"é\": \"".as_bytes(), b"\xff\"}"].concat());
    let Why::Malformed(fault) = host.refused().why else {
        panic!()
    };
    assert_eq!((fault.line, fault.column), (2, 8));
}

#[test]
fn what_is_no_file_to_merge_is_left() {
    type Make = fn(&Path);
    let make: Vec<(&str, &str, Make)> = vec![
        ("a directory", "is not an ordinary file", |path| {
            std::fs::create_dir(path).unwrap()
        }),
        #[cfg(unix)]
        ("a pipe", "is not an ordinary file", |path| {
            let made = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
            let made = std::ffi::CString::new(made).unwrap();
            // SAFETY: a NUL-terminated path.
            assert_eq!(unsafe { libc::mkfifo(made.as_ptr(), 0o600) }, 0);
        }),
        #[cfg(unix)]
        ("one that cannot be read", "cannot be read", |path| {
            std::fs::write(path, "{}").unwrap();
            set_mode(path, 0);
        }),
        #[cfg(windows)]
        ("a read-only file", "it is read-only", |path| {
            std::fs::write(path, "{}").unwrap();
            let mut permissions = path.metadata().unwrap().permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(path, permissions).unwrap();
        }),
    ];
    for (case, reason, make) in make {
        #[cfg(unix)]
        if case == "one that cannot be read" && is_root() {
            continue;
        }
        let host = Host::new();
        std::fs::create_dir(host.claude()).unwrap();
        make(&host.settings());
        let before = host.tree();
        let failure = host.refused();
        let is_for_that = matches!(&failure.why, Why::Other(why) if why.contains(reason));
        assert!(is_for_that, "{case}: {failure}");
        assert_eq!(failure.settings, Fate::AsTheyWere);
        assert_eq!(host.tree(), before, "{case}");
        #[cfg(windows)]
        if case == "a read-only file" {
            let mut permissions = host.settings().metadata().unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            std::fs::set_permissions(host.settings(), permissions).unwrap();
        }
    }
}

#[test]
fn a_link_is_refused() {
    #[cfg(unix)]
    let link = |to: &Path, at: &Path| std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    let link = |to: &Path, at: &Path| {
        // (A junction: an ordinary user may make one. It leads to a directory.)
        let made = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([at, to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    };
    // The file itself, also where it leads nowhere.
    for there in [true, false] {
        let host = Host::new();
        std::fs::create_dir(host.claude()).unwrap();
        let elsewhere = host.at("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        link(&elsewhere, &host.settings());
        std::fs::remove_dir(&elsewhere).unwrap();
        if there && cfg!(unix) {
            std::fs::write(&elsewhere, "{}").unwrap();
        } else if there {
            std::fs::create_dir(&elsewhere).unwrap();
        }
        let before = host.tree();
        let failure = host.refused();
        assert!(matches!(failure.why, Why::Link), "{failure}");
        assert_eq!(host.tree(), before);
        let said = failure.to_string();
        assert!(
            !said.contains("elsewhere") && said.contains("as they were"),
            "{said}"
        );
    }
    // The directory it is in.
    let host = Host::new();
    let elsewhere = host.at("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join(NAME), "{}").unwrap();
    link(&elsewhere, &host.claude());
    let before = host.tree();
    let failure = host.refused();
    assert!(failure.to_string().contains("is a link"), "{failure}");
    assert_eq!(failure.settings, Fate::AsTheyWere);
    assert_eq!(host.tree(), before);
    // (Nor is there a lock, which the tree leaves out.)
    assert!(!host.places.state.exists());
}

/// A home that is reached by a link is how a person has arranged it: `~/.claude` is made in it.
#[cfg(unix)]
#[test]
fn a_home_that_is_a_link_is_followed() {
    let mut host = Host::new();
    let link = host.at("link");
    std::os::unix::fs::symlink(&host.places.home, &link).unwrap();
    let home = std::mem::replace(&mut host.places.home, link);
    assert!(host.run().written);
    assert!(home.join(".claude").join(NAME).is_file());
}

/// Neither the ownership nor the list is changed, and the two troubles are told apart. (Another
/// account's file cannot be made on Unix without root: `transaction`'s own tests have the
/// message, and `folder`'s the refusal.)
#[cfg(windows)]
#[test]
fn a_file_of_another_account_is_refused() {
    // SYSTEM and the administrators own files in a profile, and theirs are merged; the network
    // service's are not. (An ordinary user may give none of them a file: CI's may.)
    for (sid, is_merged) in [
        ("S-1-5-18", true),
        ("S-1-5-32-544", true),
        ("S-1-5-20", false),
    ] {
        let host = Host::new();
        host.person("A");
        let file = host.settings();
        access::icacls(&file, &["/setowner", &format!("*{sid}")]);
        let (list, before) = (access::list(&file), host.tree());
        let owner = access::owner(&file);
        if is_merged {
            assert!(host.run().written);
            // (CI's temporary directory passes on a list that does not say what is inherited:
            // `provision_folder`'s `a_list_without_marks_lets_the_same_accounts_in`.)
            let now = access::list(&file);
            let unmarked = access::unmarked;
            assert!(now == list || unmarked(&list) == list && unmarked(&now) == list);
            continue;
        }
        let failure = host.refused();
        assert!(matches!(failure.why, Why::SomeoneElses), "{failure}");
        assert_eq!(host.tree(), before);
        assert_eq!((access::list(&file), access::owner(&file)), (list, owner));
        let said = failure.to_string();
        assert!(
            said.contains("Get-Acl") && said.contains("not updated"),
            "{said}"
        );
        assert!(
            !said.contains("setowner") && !said.contains("takeown"),
            "{said}"
        );
    }
}

/// A home of another account's (as under `sudo`), without a `~/.claude`: nothing is made there,
/// nor in the state directory, which would be its owner's trouble afterwards.
#[cfg(unix)]
#[test]
fn nothing_is_made_in_a_home_of_another_account() {
    let home = Path::new("/usr");
    if is_root() || home.join(".claude").exists() {
        return;
    }
    let host = Host::new();
    let places = Places {
        repo: host.places.repo.clone(),
        home: home.to_owned(),
        state: host.places.state.clone(),
    };
    let adoption = Answer {
        decision: Decision::Adopt,
        state: "00000000".to_owned(),
    };
    for answer in [None, Some(&adoption)] {
        let failure = run(&places, answer).err().unwrap();
        let said = failure.to_string();
        assert!(said.contains("/usr belongs to another"), "{said}");
        assert_eq!(failure.settings, Fate::AsTheyWere);
        assert!(!places.state.exists());
    }
}

#[cfg(windows)]
fn is_encrypted(path: &Path) -> bool {
    let meta = std::fs::symlink_metadata(path).unwrap();
    std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x4000 != 0
}

/// One file, or a directory for what is made in it from then on: what is in it stays as it is.
#[cfg(windows)]
fn encrypt(path: &Path) {
    cipher("/e", path);
}

#[cfg(windows)]
fn cipher(does: &str, path: &Path) {
    let mut cipher = std::process::Command::new("cipher");
    let run = cipher.args([does, "/b"]).arg(path).output().unwrap();
    let is_done = run.status.success() && is_encrypted(path) == (does == "/e");
    assert!(is_done, "{run:?}");
}

/// Refused because of this directory, with nothing made, changed or removed.
#[cfg(windows)]
fn is_refused_for(host: &Host, directory: &Path) {
    let before = host.tree();
    let failure = host.refused();
    let said = failure.to_string();
    let name = directory.file_name().unwrap().to_str().unwrap();
    for part in ["is encrypted", "not updated", &format!("{name} would")] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert_eq!(failure.settings, Fate::AsTheyWere);
    assert_eq!(host.tree(), before);
}

/// The settings' directory and `ws`'s own, for what is made in them, and the settings.
#[cfg(windows)]
fn encrypt_all(host: &Host) {
    for path in [
        host.claude(),
        host.settings(),
        host.places.state.join("claude-settings"),
        host.own(COPIES),
    ] {
        encrypt(&path);
    }
}

/// A record that a stopped run left under its temporary name is copied before anything else is
/// done with it. That copy is one of the things that are kept of the settings.
#[cfg(windows)]
#[test]
fn a_left_over_record_is_not_copied_into_the_clear() {
    const LEFT: &str = ".permissions.json.ws-0123456789abcdef";
    let host = Host::merged();
    std::fs::rename(host.own(RECORD), host.own(LEFT)).unwrap();
    encrypt(&host.claude());
    encrypt(&host.settings());
    for path in [host.places.state.join("claude-settings"), host.own(COPIES)] {
        is_refused_for(&host, &path);
        assert_eq!(host.copies("record-"), [""; 0]);
        encrypt(&path);
    }
    let merged = host.run();
    assert_eq!(merged.began, Began::Recovered("missing"));
    let kept = host.copies("record-");
    assert_eq!(kept.len(), 1);
    assert!(is_encrypted(&host.own(COPIES).join(&kept[0])));
}

/// The same where the settings are not encrypted, but that record is.
#[cfg(windows)]
#[test]
fn an_encrypted_record_is_not_copied_into_the_clear() {
    const LEFT: &str = ".permissions.json.ws-0123456789abcdef";
    for name in [LEFT, RECORD] {
        let host = Host::merged();
        // (The second: one that cannot be used, which is kept as well.)
        std::fs::write(host.own(RECORD), "{").unwrap();
        if name == LEFT {
            std::fs::rename(host.own(RECORD), host.own(LEFT)).unwrap();
        }
        encrypt(&host.places.state.join("claude-settings"));
        encrypt(&host.own(name));
        // (Also where the settings are to be replaced: their copy does not come first.)
        host.edit("ours ", "mine ");
        let before = host.tree();
        let failure = host.refused();
        let said = failure.to_string();
        let named = ["encrypted", "cipher", "copies"];
        assert!(named.iter().all(|part| said.contains(part)), "{said}");
        assert_eq!(failure.settings, Fate::AsTheyWere);
        assert_eq!(host.tree(), before, "{name}");
        assert!(is_encrypted(&host.own(name)));
        encrypt(&host.own(COPIES));
        host.run();
        let kept = host.copies("record-");
        assert_eq!(kept.len(), 1, "{name}");
        assert!(is_encrypted(&host.own(COPIES).join(&kept[0])), "{name}");
    }
}

/// Only the file with the settings is encrypted, not the directory it is in: a new one there would
/// not be. That is seen before anything is kept, and stops nothing where nothing is replaced.
#[cfg(windows)]
#[test]
fn a_directory_in_the_clear_is_seen_before_anything_is_made() {
    let host = Host::new();
    host.person("A");
    encrypt(&host.settings());
    std::fs::create_dir(&host.places.state).unwrap();
    encrypt(&host.places.state);
    is_refused_for(&host, &host.claude());
    assert!(!host.own("").exists());
    encrypt(&host.claude());
    assert_eq!(host.run().began, Began::First);
    assert!(is_encrypted(&host.settings()));

    let host = Host::merged();
    encrypt_all(&host);
    cipher("/d", &host.claude());
    assert!(!host.run().written);
    host.repository("ABC");
    is_refused_for(&host, &host.claude());
    assert_eq!(host.allowed(), "ABX");
}

/// The directories are encrypted when they are looked at, and one is not any more when a file is
/// made in it. Each new file is looked at itself, before anything is written into it.
#[cfg(windows)]
#[test]
fn each_new_file_has_to_be_encrypted() {
    const OWN: &str = "claude-settings";
    // The directory that is decrypted; before what, for which time; which file is not made then.
    for (which, at, nth, kind) in [
        ("copies", COPIES, 1, "recovery-"),
        ("copies", COPIES, 2, "record-"),
        ("own", OWN, 1, RECORD),
    ] {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        // (One in the clear, that cannot be used: only that the settings are encrypted says that
        // the new one and the copy of this one have to be.)
        std::fs::write(host.own(RECORD), "{").unwrap();
        encrypt_all(&host);
        let place = match which {
            "copies" => host.own(COPIES),
            _ => host.places.state.join(OWN),
        };
        let (before, copies) = (host.text(), host.copies("record-"));
        let times = Cell::new(0);
        let steps = other(|name, stage| {
            if (name, stage) == (at, None) {
                times.set(times.get() + 1);
                if times.get() == nth {
                    cipher("/d", &place);
                }
            }
        });
        let failure = host.run_with(None, &steps).err().expect(which);
        assert!(times.get() >= nth, "{which} {nth}");
        // It is said which file, and what shows it: not the words for its permissions.
        let said = failure.to_string();
        let named = [kind, "is not encrypted", "cipher"];
        assert!(named.iter().all(|part| said.contains(part)), "{said}");
        for other in ["icacls", "Get-Acl", "fault is in ws"] {
            assert!(!said.contains(other), "{said}");
        }
        assert_eq!(
            (&failure.settings, host.text()),
            (&Fate::AsTheyWere, before)
        );
        if which == "own" {
            assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), b"{");
        } else {
            assert_eq!(host.copies("record-"), copies);
        }
        // Nothing that was made is in the clear.
        for name in host
            .copies("recovery-")
            .iter()
            .chain(&host.copies("record-"))
        {
            assert!(is_encrypted(&host.own(COPIES).join(name)), "{name}");
        }
    }
}

/// The settings are encrypted while a run goes on. What it has read of them is not kept in the
/// clear from then on: it starts over, and by then `ws`'s directories have to be encrypted too.
#[cfg(windows)]
#[test]
fn settings_that_are_encrypted_meanwhile_are_not_kept_in_the_clear() {
    // Before which file, of a run that replaces the settings or not; whether the places are ready.
    for (at, is_replaced) in [("a copy", true), (RECORD, true), (RECORD, false)] {
        for stage in [Stage::Made, Stage::Written, Stage::Looked] {
            for is_ready in [false, true] {
                let case = format!("{at} {stage:?} {is_replaced} {is_ready}");
                let host = Host::merged();
                host.repository("ABX"); // (X is seen from now on: that is for the record alone.)
                if is_replaced {
                    host.edit("ours ", "mine ");
                }
                if is_ready {
                    for path in [
                        host.claude(),
                        host.places.state.join("claude-settings"),
                        host.own(COPIES),
                    ] {
                        encrypt(&path);
                    }
                }
                // (Which file it is, too: one that is written and then put back is another.)
                let seen = |host: &Host| host.tree()[host.own(RECORD).to_str().unwrap()].clone();
                let record = seen(&host);
                let (copies, is_done) = (host.copies("").len(), Cell::new(false));
                let steps = other(|name, now| {
                    let is_copy = name.starts_with(|first: char| first.is_ascii_digit());
                    let is_it = name == at || is_copy && at == "a copy";
                    if is_it && now == Some(stage) && !is_done.replace(true) {
                        encrypt(&host.settings());
                    }
                });
                let ended = host.run_with(None, &steps);
                assert!(is_done.get(), "{case}: it did not come to that");
                assert!(is_encrypted(&host.settings()), "{case}");
                if is_ready {
                    ended.unwrap_or_else(|why| panic!("{case}: {why}"));
                    assert_eq!(host.allowed(), "ABX", "{case}");
                    assert!(is_encrypted(&host.own(RECORD)), "{case}");
                    continue;
                }
                let failure = ended.err().expect(&case);
                assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
                assert!(
                    failure.to_string().contains("is encrypted"),
                    "{case}: {failure}"
                );
                // (A copy that was there before the settings were encrypted stays.)
                let made = usize::from(is_replaced && at == RECORD);
                assert_eq!(host.copies("").len(), copies + made, "{case}");
                assert_eq!(seen(&host), record, "{case}");
            }
        }
    }
}

/// The question file comes last, when the record is written: it is not written then, and why is
/// told.
#[cfg(windows)]
#[test]
fn nothing_is_asked_in_the_clear_of_settings_that_were_encrypted_meanwhile() {
    for stage in [Stage::Made, Stage::Written, Stage::Looked] {
        let host = Host::merged();
        host.repository("ABX");
        let before = std::fs::read(host.own(QUESTION)).unwrap();
        let steps = other(|name, now| {
            if (name, now) == (QUESTION, Some(stage)) {
                encrypt(&host.settings());
            }
        });
        let merged = host.run_with(None, &steps);
        let merged = merged.unwrap_or_else(|why| panic!("{stage:?}: {why}"));
        assert!(is_encrypted(&host.settings()), "it did not come to that");
        let why = merged.question.expect_err("it was written");
        assert!(why.contains("or the settings"), "{why}");
        assert!(std::fs::read(host.own(QUESTION)).unwrap() == before);
    }
}

/// The question file is one of the things that are kept of the settings: it has to be encrypted
/// itself, where only its directory was when the run looked at that.
#[cfg(windows)]
#[test]
fn a_question_file_in_the_clear_is_not_written() {
    let host = Host::merged();
    host.repository("ABX");
    encrypt_all(&host);
    let before = std::fs::read(host.own(QUESTION)).unwrap();
    assert!(!is_encrypted(&host.own(QUESTION)));
    let met = Cell::new(false);
    let steps = other(|name, stage| {
        if (name, stage) == (QUESTION, None) && !met.replace(true) {
            cipher("/d", &host.places.state.join("claude-settings"));
        }
    });
    let merged = host.run_with(None, &steps);
    let merged = merged.unwrap_or_else(|why| panic!("{why}"));
    assert!(met.get(), "it did not come to that");
    let why = merged.question.expect_err("it was written");
    assert!(why.contains("is not encrypted"), "{why}");
    assert!(std::fs::read(host.own(QUESTION)).unwrap() == before);
}

/// They were replaced, and are encrypted then, while the record in the clear still says that they
/// are about to be. Nothing more is written about them in the clear; a later run, with everything
/// encrypted, finds the step that was carried out.
#[cfg(windows)]
#[test]
fn nothing_is_written_in_the_clear_of_new_settings_that_were_encrypted() {
    // Before which file, for which time: the record is written before the settings and after.
    for (at, nth) in [(RECORD, 2), (QUESTION, 1)] {
        for stage in [Stage::Made, Stage::Written, Stage::Looked] {
            let case = format!("{at} {stage:?}");
            let host = Host::merged();
            host.repository("ABX");
            host.edit("ours ", "mine ");
            let question = std::fs::read(host.own(QUESTION)).unwrap();
            let met = Cell::new(0);
            let steps = other(|name, now| {
                if (name, now) == (at, Some(stage)) {
                    met.set(met.get() + 1);
                    if met.get() == nth {
                        encrypt(&host.settings());
                    }
                }
            });
            let merged = host.run_with(None, &steps);
            let merged = merged.unwrap_or_else(|why| panic!("{case}: {why}"));
            assert!(met.get() >= nth, "{case}: it did not come to that");
            assert!(merged.written && is_encrypted(&host.settings()), "{case}");
            assert_eq!(host.record().pending.is_some(), at == RECORD, "{case}");
            assert_eq!(
                merged
                    .notes
                    .iter()
                    .any(|note| note.contains("encrypted since")),
                at == RECORD,
                "{case}: {:?}",
                merged.notes
            );
            assert!(merged.question.is_err(), "{case}");
            assert!(std::fs::read(host.own(QUESTION)).unwrap() == question);
            is_refused_for(&host, &host.places.state.join("claude-settings"));
            encrypt_all(&host);
            assert!(!host.run().written, "{case}");
            assert!(host.record().pending.is_none(), "{case}");
            for name in [RECORD, QUESTION] {
                assert!(is_encrypted(&host.own(name)), "{case}: {name}");
            }
        }
    }
}

/// The same with something there that is no file to merge: it is not asked whether that is
/// encrypted, so it counts as if it were.
#[cfg(windows)]
#[test]
fn nothing_is_written_in_the_clear_beside_what_is_no_settings_file() {
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let (times, new) = (Cell::new(0), host.at("the new settings"));
    let steps = other(|name, stage| {
        if (name, stage) == (RECORD, Some(Stage::Made)) {
            times.set(times.get() + 1);
            if times.get() == 2 {
                std::fs::rename(host.settings(), &new).unwrap();
                let large = std::fs::File::create(host.settings()).unwrap();
                large.set_len(17 << 20).unwrap();
                drop(large);
                encrypt(&host.settings());
            }
        }
    });
    let merged = host.run_with(None, &steps);
    let merged = merged.unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(times.get(), 2, "it did not come to that");
    assert!(merged.written && merged.question.is_err());
    assert!(host.record().pending.is_some());
    let notes = merged.notes.join("\n");
    assert!(notes.contains("no ordinary file"), "{notes}");
    std::fs::remove_file(host.settings()).unwrap();
    std::fs::rename(&new, host.settings()).unwrap();
    assert!(!host.run().written);
    assert!(host.record().pending.is_none());
}

/// They are encrypted when the record says that they are about to be replaced. They stay. What the
/// record says can be taken back only where that is not in the clear, and if not, that is told.
#[cfg(windows)]
#[test]
fn settings_that_are_encrypted_before_their_replacement_stay() {
    for stage in [Stage::Made, Stage::Written] {
        for is_ready in [false, true] {
            let case = format!("{stage:?} {is_ready}");
            let host = Host::merged();
            host.edit("ours ", "mine ");
            if is_ready {
                for path in [
                    host.claude(),
                    host.places.state.join("claude-settings"),
                    host.own(COPIES),
                ] {
                    encrypt(&path);
                }
            }
            let (text, is_done) = (host.text(), Cell::new(false));
            let steps = other(|name, now| {
                if (name, now) == (NAME, Some(stage)) && !is_done.replace(true) {
                    encrypt(&host.settings());
                }
            });
            let ended = host.run_with(None, &steps);
            assert!(is_done.get(), "{case}: it did not come to that");
            assert!(is_encrypted(&host.settings()), "{case}");
            if is_ready {
                let merged = ended.unwrap_or_else(|why| panic!("{case}: {why}"));
                assert!(merged.written && host.text() != text, "{case}");
                assert!(is_encrypted(&host.own(RECORD)), "{case}");
                assert!(host.record().pending.is_none(), "{case}");
                continue;
            }
            let failure = ended.err().expect(&case);
            assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
            assert!(failure.to_string().contains("is encrypted"), "{failure}");
            assert!(host.text() == text, "{case}");
            assert!(host.record().pending.is_some(), "{case}");
            let is_told = |note: &String| note.contains("may not have been taken back");
            assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
        }
    }
}

/// `~/.claude` is encrypted, and the settings are not, or there are none yet: those that `ws`
/// writes there will be. What it keeps has to be from the first time on, not from the second.
#[cfg(windows)]
#[test]
fn settings_that_will_be_encrypted_are_not_kept_in_the_clear() {
    for has_settings in [false, true] {
        let host = Host::new();
        if has_settings {
            host.person("A");
        } else {
            std::fs::create_dir(host.claude()).unwrap();
        }
        encrypt(&host.claude());
        is_refused_for(&host, &host.places.state);
        assert!(!host.own("").exists());
        encrypt(&host.places.state);
        let merged = host.run();
        assert!(merged.written && is_encrypted(&host.settings()));
        for path in [host.own(RECORD), host.own(QUESTION)] {
            assert!(is_encrypted(&path), "{}", path.display());
        }
        assert_eq!(merged.copy.is_some(), has_settings);
        assert!(merged.copy.is_none_or(|copy| is_encrypted(&copy)));
        host.edit("ours ", "mine ");
        assert!(host.run().written);
    }
    // Where nothing is to be replaced, nothing becomes encrypted, and that is no reason.
    let host = Host::merged();
    encrypt(&host.claude());
    assert!(!host.run().written);
    host.edit("ours ", "mine ");
    std::fs::write(host.settings(), host.text()).unwrap();
    is_refused_for(&host, &host.places.state.join("claude-settings"));
}

/// An adoption keeps a copy of the settings and one of the record. Neither is made in the clear of
/// what is encrypted, or was meanwhile.
#[cfg(windows)]
#[test]
fn an_adoption_keeps_nothing_in_the_clear() {
    const KINDS: [&str; 2] = ["adoption-", "adoption-record-"];
    for what in ["the settings", "the record", "the settings, meanwhile"] {
        for is_ready in [false, true] {
            let case = format!("{what} {is_ready}");
            let host = Host::merged();
            let about = state(&host.run());
            let own = host.places.state.join("claude-settings");
            match what {
                "the settings" => encrypt(&host.settings()),
                "the record" => {
                    encrypt(&own);
                    encrypt(&host.own(RECORD));
                }
                _ => {}
            }
            if is_ready {
                encrypt(&own);
                encrypt(&host.own(COPIES));
            }
            let (text, before) = (host.text(), host.entry());
            let is_done = Cell::new(what != "the settings, meanwhile");
            let steps = other(|name, now| {
                let is_copy = name.starts_with("adoption-") && now == Some(Stage::Made);
                if is_copy && !is_done.replace(true) {
                    encrypt(&host.settings());
                }
            });
            let ended = host.run_with(Some((Decision::Adopt, &about)), &steps);
            assert!(is_done.get() && host.text() == text, "{case}");
            if is_ready {
                let merged = ended.unwrap_or_else(|why| panic!("{case}: {why}"));
                assert_eq!(merged.applied, Some(true), "{case}");
                assert!(is_encrypted(&host.own(RECORD)), "{case}");
                for kind in KINDS {
                    let copies = host.copies(kind);
                    assert_eq!(copies.len(), 1, "{case}: {kind}");
                    assert!(is_encrypted(&host.own(COPIES).join(&copies[0])), "{case}");
                }
            } else {
                let failure = ended.err().expect(&case);
                assert!(failure.to_string().contains("is encrypted"), "{failure}");
                assert!(KINDS.iter().all(|kind| host.copies(kind).is_empty()));
                assert_eq!(host.entry(), before, "{case}");
            }
        }
    }
}

/// A directory that is encrypted now can have a copy in it from before. It has the right bytes,
/// and is not what is asked for.
#[cfg(windows)]
#[test]
fn a_copy_in_the_clear_is_not_relied_on() {
    const OLD: &str = "20200101-000000-01234567.json";
    let host = Host::merged();
    host.edit("ours ", "mine ");
    std::fs::write(host.own(COPIES).join(OLD), host.text()).unwrap();
    encrypt_all(&host);
    assert!(!is_encrypted(&host.own(COPIES).join(OLD)));
    let copy = host.run().copy.unwrap();
    assert!(!copy.ends_with(OLD) && is_encrypted(&copy));
    // (What a person had there is theirs to deal with.)
    assert_eq!(host.copies("").len(), 2);
    // One that is encrypted is used again.
    host.edit("ours ", "mine ");
    encrypt(&host.settings());
    let last = host.copies("").pop().unwrap();
    std::fs::write(host.own(COPIES).join(&last), host.text()).unwrap();
    assert!(is_encrypted(&host.own(COPIES).join(&last)));
    let copy = host.run().copy.unwrap();
    assert!(copy.ends_with(&last));
    assert_eq!(host.copies("").len(), 2);
}

/// The record and the question file say what the settings hold. Where they are from before the
/// encryption, a run writes them anew, also if nothing else is to be done.
#[cfg(windows)]
#[test]
fn what_is_kept_in_the_clear_is_written_anew() {
    let host = Host::merged();
    encrypt_all(&host);
    let files = [RECORD, QUESTION].map(|name| host.own(name));
    let before = files.each_ref().map(|path| std::fs::read(path).unwrap());
    assert!(files.iter().all(|path| !is_encrypted(path)));
    let merged = host.run();
    assert!(!merged.written && merged.copy.is_none());
    assert!(files.iter().all(|path| is_encrypted(path)));
    assert_eq!(
        files.each_ref().map(|path| std::fs::read(path).unwrap()),
        before
    );
    // Once.
    let before = host.tree();
    host.run();
    assert_eq!(host.tree(), before);
}

/// Settings that are encrypted on the disk: nothing of them is kept that is not.
#[cfg(windows)]
#[test]
fn what_is_kept_of_encrypted_settings_is_encrypted() {
    let is_kept = |host: &Host| {
        let merged = host.run();
        assert!(merged.written);
        let copy = merged.copy.unwrap();
        for path in [&host.settings(), &copy, &host.own(RECORD)] {
            assert!(is_encrypted(path), "{}", path.display());
        }
    };
    for has_state in [false, true] {
        let host = Host::new();
        host.person("A");
        encrypt(&host.claude());
        encrypt(&host.settings());
        if has_state {
            host.run_with(None, &Alone).err().unwrap();
        }
        is_refused_for(&host, &host.places.state);
        assert!(!host.own("").exists());
        // With the state directory encrypted, everything that is made is.
        encrypt(&host.places.state);
        is_kept(&host);
        assert!(is_encrypted(&host.own(QUESTION)));
        assert_eq!(host.allowed(), "AB");
    }
    // Where there are directories of `ws`'s own already, each of them has to be: a directory that
    // is encrypted does nothing for one that was in it before.
    let host = Host::merged();
    host.edit("ours ", "mine ");
    encrypt(&host.claude());
    encrypt(&host.settings());
    for path in [host.places.state.join("claude-settings"), host.own(COPIES)] {
        is_refused_for(&host, &path);
        encrypt(&path);
    }
    is_kept(&host);
}

#[test]
fn no_time_makes_an_empty_file_absent() {
    for real in [false, true] {
        let host = Host::merged();
        host.write("");
        let before = host.tree();
        let failure = if real {
            // (What a person gets: a file that is being written has a quarter of a second.)
            let started = std::time::Instant::now();
            let failure = run(&host.places, None).err().unwrap();
            assert!(started.elapsed().as_millis() >= 250);
            failure
        } else {
            host.refused()
        };
        assert!(matches!(failure.why, Why::Empty));
        assert_eq!(host.tree(), before);
    }
}

#[test]
fn a_file_being_filled_is_changing_and_then_merged() {
    let host = Host::new();
    host.write("");
    let mut pauses = 0;
    let filled = other(|name, _| {
        if name == PAUSE {
            pauses += 1;
            host.person("A");
        }
    });
    let merged = host
        .run_with(None, &filled)
        .unwrap_or_else(|why| panic!("{why}"));
    assert!(merged.written);
    assert_eq!((pauses, host.allowed()), (1, "AB".to_owned()));
    assert_eq!(host.said("env.MINE"), format!("\"{PRIVATE}\""));
}

#[test]
fn a_file_that_never_rests_is_given_up() {
    let host = Host::merged();
    host.edit("ours privatenote", "mine privatenote");
    let mut writes = 0;
    let restless = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Written)) {
            writes += 1;
            host.edit(&format!("\"{PRIVATE}"), &format!("\"{PRIVATE}{writes}"));
        }
    });
    // (Each time another text: the number is put before the last one.)
    let failure = host.run_with(None, &restless).err().unwrap();
    assert!(matches!(failure.why, Why::Changing), "{failure}");
    assert_eq!((writes, &failure.settings), (3, &Fate::AsTheyWere));
    assert_eq!(host.said("env.MINE"), format!("\"{PRIVATE}321\""));
    assert!(host.said("theme").contains("mine"));
    // What counted when it began is in the record again, and no step.
    assert!(host.record().pending.is_none());
    assert_eq!(host.entry(), ("B".into(), "AB".into()));
    // And a copy of each version that it was about to replace.
    assert_eq!(host.copies("").len(), 3);
}

/// A place that is shut is not one where nothing is: nothing is reported as for a first merge, and
/// nothing is made.
#[cfg(unix)]
#[test]
fn a_place_that_is_shut_is_not_an_empty_one() {
    if is_root() {
        return;
    }
    let shut: [fn(&Host) -> std::path::PathBuf; 2] = [
        |host| host.places.home.clone(),
        |host| host.places.state.clone(),
    ];
    for of in shut {
        let host = Host::merged();
        let (path, before) = (of(&host), host.tree());
        set_mode(&path, 0);
        let compared = compare(&host.places).map(|_| "compared");
        let merged = host.run_with(None, &Alone).map(|_| "merged");
        set_mode(&path, 0o700);
        for ended in [compared, merged] {
            let said = ended.expect_err("nothing was said").to_string();
            assert!(said.contains("os error 13"), "{said}");
        }
        let kept = |tree: std::collections::BTreeMap<String, String>| {
            let mut tree = tree;
            tree.remove(path.to_str().unwrap()); // (Its mode was changed by this test.)
            tree
        };
        assert_eq!(kept(host.tree()), kept(before));
    }
}

#[test]
fn an_absent_file_is_made() {
    let host = Host::new();
    let mut pauses = 0;
    let count = other(|name, _| pauses += usize::from(name == PAUSE));
    let merged = host
        .run_with(None, &count)
        .unwrap_or_else(|why| panic!("{why}"));
    assert!(merged.written && merged.copy.is_none());
    assert_eq!((merged.began, pauses), (Began::First, 1));
    assert_eq!(
        (host.allowed(), host.said("model")),
        ("AB".into(), format!("\"seed {PRIVATE}\""))
    );
    assert!(host.is_guarded());
    assert_eq!(host.entry(), ("AB".into(), "AB".into()));
    #[cfg(unix)]
    assert_eq!(
        (mode(&host.claude()), mode(&host.settings())),
        (0o700, 0o600)
    );
    assert!(merged.notes.is_empty(), "{:?}", merged.notes);
    // One that `ws` has merged before, and that is gone: that is said.
    std::fs::remove_file(host.settings()).unwrap();
    let merged = host.run();
    assert!(
        merged.notes.iter().any(|note| note.contains("anew")),
        "{:?}",
        merged.notes
    );
    assert_eq!(host.allowed(), "AB");
}

#[test]
fn one_that_appears_meanwhile_is_merged_not_replaced() {
    for at in [Stage::Made, Stage::Written, Stage::Looked] {
        let host = Host::new();
        let came = Cell::new(false);
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(at)) && !came.replace(true) {
                host.person("B");
            }
        });
        let ended = host.run_with(None, &steps);
        ended.unwrap_or_else(|why| panic!("{at:?}: {why}"));
        assert_eq!((host.allowed(), came.get()), ("AB".into(), true), "{at:?}");
        assert_eq!(host.entry(), ("A".into(), "AB".into()));
        // What they had put there is kept, as what was there before any run.
        let first = host.copies("first-");
        assert_eq!(first.len(), 1, "{at:?}");
        let copy = json::read(&String::from_utf8(host.copy(&first[0])).unwrap()).unwrap();
        assert!(copy.get("env").is_some() && copy.get("model").is_none());
        assert_eq!(host.said("env.MINE"), format!("\"{PRIVATE}\""));
    }
    // The directory, too, right before it would be made.
    let host = Host::new();
    let came = Cell::new(false);
    let steps = other(|name, stage| {
        if (name, stage) == (".claude", None) {
            host.person("B");
            came.set(true);
        }
    });
    let ended = host.run_with(None, &steps);
    ended.unwrap_or_else(|why| panic!("{why}"));
    assert_eq!((host.allowed(), came.get()), ("AB".into(), true));
}

/// A program that deletes the file and then moves a new one there, as our own old script does.
#[test]
fn one_that_is_away_for_a_moment_is_merged() {
    let host = Host::merged();
    let theirs = host.text();
    std::fs::remove_file(host.settings()).unwrap();
    let mut pauses = 0;
    let steps = other(|name, _| {
        if name == PAUSE {
            pauses += 1;
            assert!(!host.settings().exists());
            host.write(&theirs);
        }
    });
    let merged = host
        .run_with(None, &steps)
        .unwrap_or_else(|why| panic!("{why}"));
    assert!(!merged.written && merged.notes.is_empty());
    assert_eq!((pauses, host.text()), (1, theirs));
}

#[test]
fn nothing_to_do_writes_nothing() {
    let host = Host::merged();
    let before = host.tree();
    let merged = host.run();
    assert!(!merged.written && merged.copy.is_none() && merged.notes.is_empty());
    assert_eq!(merged.began, Began::Recorded);
    assert_eq!(host.tree(), before);
}

#[test]
fn a_change_keeps_the_order() {
    let host = Host::new();
    host.write(r#"{"z":1.0,"theme":"x","permissions":{"deny":[],"allow":[]},"a":[1,2]}"#);
    host.run();
    let value = host.value();
    let Json::Object(members) = &value else {
        panic!()
    };
    let names: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["z", "theme", "permissions", "a", "model", "hooks"]);
    let text = host.text();
    assert!(
        text.starts_with("{\n  \"z\": 1.0,\n") && text.ends_with("}\n"),
        "{text}"
    );
    assert!(text.contains("\"deny\": [],\n    \"allow\": [\n"), "{text}");
}

#[test]
fn a_byte_order_mark_is_taken_out() {
    let host = Host::merged();
    let text = host.text();
    host.write(format!("{MARK}{text}"));
    let merged = host.run();
    assert!(merged.written);
    // (The copy has it: that is what was there.)
    let copy = std::fs::read_to_string(merged.copy.unwrap()).unwrap();
    assert_eq!(copy, format!("{MARK}{text}"));
    assert_eq!(host.text(), text);
    // With something else to do, too.
    host.write(format!("{MARK}{}", text.replace("ours ", "mine ")));
    host.run();
    assert_eq!(host.text(), text);
}

/// A person's file in another layout is left in it as long as there is nothing to change.
#[test]
fn another_layout_is_no_change() {
    let host = Host::merged();
    let compact = json::write_compact(&host.value()).unwrap();
    host.write(&compact);
    assert!(!host.run().written);
    assert_eq!(host.text(), compact);
}

// --- the repository's layers (4.4) --------------------------------------------------------

#[test]
fn the_layers_are_refused_before_anything_is_written() {
    let bad = [
        ("enforced", r#"{"permissions":null}"#),
        ("enforced", r#"{"hooks":null}"#),
        ("enforced", r#"{"env":null}"#),
        ("seed", r#"{"permissions":null}"#),
        ("seed", r#"{"hooks":[]}"#),
        ("seed", r#"{"hooks":{"Stop":[]}}"#),
        (
            "enforced",
            r#"{"hooks":{"Stop":[{"hooks":[{"command":"tool"}]}]}}"#,
        ),
        ("enforced", "{"),
    ];
    for (which, text) in bad {
        for is_absent in [true, false] {
            let host = Host::new();
            if !is_absent {
                host.person("AX");
            }
            host.layer(which, text);
            let before = host.tree();
            let failure = host.refused();
            assert!(
                failure
                    .to_string()
                    .contains(&format!("settings.{which}.json")),
                "{failure}"
            );
            assert_eq!(failure.settings, Fate::AsTheyWere);
            assert_eq!(host.tree(), before);
            assert!(!host.places.state.exists());
        }
    }
}

// --- what a replacement would lose (6.4) --------------------------------------------------

#[test]
fn what_a_replacement_would_lose_is_refused() {
    // (`Host` looks for its own word in what is said.)
    assert_eq!(metadata::PRIVATE, PRIVATE);
    for (case, extra, give) in metadata::losses() {
        for already_merged in [false, true] {
            let host = if already_merged {
                Host::merged()
            } else {
                Host::new()
            };
            host.person("AX");
            give(&host.settings());
            let before = (host.tree(), metadata::all(&host.settings()));
            let failure = host.refused();
            assert!(
                matches!(failure.why, Why::Extra(found) if found == extra),
                "{case}"
            );
            assert_eq!(failure.settings, Fate::AsTheyWere);
            let after = (host.tree(), metadata::all(&host.settings()));
            assert_eq!(after, before, "{case}");
            let command = match extra {
                Extra::Streams => "-Stream",
                Extra::Label => "icacls",
                Extra::Attributes => "getfattr",
                Extra::AccessList => "getfacl",
            };
            let said = failure.to_string();
            assert!(
                said.contains(command) && said.contains("not updated"),
                "{said}"
            );
        }
        // Where the settings need nothing, nothing would be lost.
        let host = Host::merged();
        give(&host.settings());
        let before = (host.tree(), metadata::all(&host.settings()));
        assert!(!host.run().written);
        let after = (host.tree(), metadata::all(&host.settings()));
        assert_eq!(after, before, "{case}");
    }
}

#[test]
fn what_the_directory_passes_on_is_nothing_to_lose() {
    let host = Host::new();
    std::fs::create_dir(host.claude()).unwrap();
    metadata::pass_on(&host.claude());
    std::fs::write(host.settings(), "{}").unwrap();
    #[cfg(unix)]
    {
        assert!(metadata::all(&host.settings()).contains(metadata::PASSED));
        // As another program made it, the user that is named may read it: 0600 would end that.
        assert_ne!(mode(&host.settings()) & 0o070, 0);
        let before = (host.tree(), metadata::all(&host.settings()));
        let failure = host.refused();
        let is_list = matches!(failure.why, Why::Extra(Extra::AccessList));
        assert!(is_list, "{failure}");
        assert_eq!((host.tree(), metadata::all(&host.settings())), before);
        // A person who has made it private has said that nobody else is to read it.
        set_mode(&host.settings(), 0o600);
    }
    assert!(host.run().written);
    assert_eq!(host.allowed(), "AB");
    // The file that `ws` made has it again, and is an ordinary one: another program changes what
    // is in it, and it is replaced once more.
    let has_it = || metadata::all(&host.settings()).contains(metadata::PASSED);
    assert!(has_it());
    let theirs = host.text().replace("ours ", "mine ");
    std::fs::write(host.settings(), theirs).unwrap();
    assert!(has_it());
    assert!(host.run().written && host.said("theme").contains("ours"));
    assert!(has_it());
}

/// A mode is corrected on the file itself, which keeps its attributes; not beside an entry for
/// somebody by name, from whom 0600 would take what they were given.
#[cfg(unix)]
#[test]
fn a_mode_takes_nothing_from_anybody() {
    for (case, extra, give) in metadata::losses() {
        let host = Host::merged();
        let file = host.settings();
        give(&file);
        set_mode(&file, 0o640);
        let (text, before) = (host.text(), metadata::all(&file));
        let identity = owned::identity(&file).unwrap();
        if extra == Extra::AccessList {
            // (Also beside an attribute, which alone would be no reason.)
            for both in [false, true] {
                if both {
                    metadata::set(&file, "user.other", b"x");
                }
                let before = (host.tree(), metadata::all(&file));
                let failure = host.refused();
                let is_list = matches!(failure.why, Why::Extra(Extra::AccessList));
                assert!(is_list, "{case} {both}: {failure}");
                assert_eq!((host.tree(), metadata::all(&file)), before);
            }
            continue;
        }
        let merged = host.run();
        assert!(!merged.written && merged.copy.is_none(), "{case}");
        assert_eq!(
            (mode(&file), host.text(), metadata::all(&file)),
            (0o600, text, before)
        );
        assert_eq!(owned::identity(&file).unwrap(), identity);
    }
}

/// Each of them put on the file after the first look, the content untouched: seen at the last
/// one, and then refused.
#[test]
fn what_comes_with_the_file_during_the_run_is_seen() {
    for (case, extra, give) in metadata::losses() {
        for at in [Stage::Made, Stage::Written] {
            let host = Host::merged();
            host.edit("ours ", "mine ");
            let text = host.text();
            let came = RefCell::new(None);
            let steps = other(|name, stage| {
                if (name, stage) == (NAME, Some(at)) && came.borrow().is_none() {
                    give(&host.settings());
                    *came.borrow_mut() = Some(metadata::all(&host.settings()));
                }
            });
            let failure = host.run_with(None, &steps).err().expect(case);
            assert!(
                matches!(failure.why, Why::Extra(found) if found == extra),
                "{case}"
            );
            assert_eq!(failure.settings, Fate::AsTheyWere);
            assert_eq!(host.text(), text, "{case}");
            assert_eq!(came.into_inner().unwrap(), metadata::all(&host.settings()));
            assert!(host.record().pending.is_none());
        }
    }
}

// --- the mode (Unix) ----------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn the_file_is_private_whatever_it_was() {
    for wide in [0o644, 0o666, 0o640, 0o400, 0o700] {
        // Nothing else to do: the same file, and no copy.
        let host = Host::merged();
        let identity = owned::identity(&host.settings()).unwrap();
        set_mode(&host.settings(), wide);
        let merged = host.run();
        assert!(!merged.written && merged.copy.is_none(), "{wide:o}");
        // (What it was is said: a file that was shut against its own user too is open to them now.)
        let is_told = |merged: &Merged| {
            let note = format!("its mode was {wide:04o}, and is 0600 now");
            merged.notes.len() == 1 && merged.notes[0].contains(&note)
        };
        assert!(is_told(&merged), "{wide:o}: {:?}", merged.notes);
        assert!(host.run().notes.is_empty());
        assert_eq!(mode(&host.settings()), 0o600, "{wide:o}");
        assert_eq!(owned::identity(&host.settings()).unwrap(), identity);
        assert!(host.copies("").is_empty());
        // With something else to do.
        host.edit("ours ", "mine ");
        set_mode(&host.settings(), wide);
        let merged = host.run();
        assert!(merged.written && is_told(&merged), "{:?}", merged.notes);
        assert_eq!((mode(&host.settings()), host.copies("").len()), (0o600, 1));
    }
}

/// A file with another name is not changed in place, because that name's would change with it.
/// It is replaced, and so it is copied. Also where the other name comes during the run.
#[cfg(unix)]
#[test]
fn a_linked_file_is_replaced_and_kept() {
    for late in [None, Some(Stage::Written), Some(Stage::Looked)] {
        let host = Host::merged();
        let (file, away) = (host.settings(), host.at("away"));
        // (Another layout: it is to stay as it is, byte for byte.)
        host.write(json::write_compact(&host.value()).unwrap());
        set_mode(&file, 0o644);
        let text = host.text();
        if late.is_none() {
            std::fs::hard_link(&file, &away).unwrap();
        }
        let steps = other(|name, stage| {
            if name == NAME && late.is_some() && stage == late && !away.exists() {
                std::fs::hard_link(&file, &away).unwrap();
            }
        });
        let merged = host
            .run_with(None, &steps)
            .unwrap_or_else(|why| panic!("{late:?} {why}"));
        assert!(merged.written, "{late:?}");
        assert_eq!((mode(&file), mode(&away)), (0o600, 0o644), "{late:?}");
        assert_eq!(
            (host.text(), std::fs::read_to_string(&away).unwrap()),
            (text.clone(), text.clone())
        );
        assert_eq!(host.copies("").len(), 1, "{late:?}");
        assert_eq!(host.copy(&host.copies("")[0]), text.as_bytes());
    }
}

/// The other name is there after the last look and gone at whatever the run does next, or a
/// little later. The file is either replaced, and then there is a copy of it, or it is still the
/// same file: never another one without a copy.
#[cfg(unix)]
#[test]
fn a_name_that_is_there_for_a_moment_replaces_nothing_unkept() {
    let mut replaced = 0;
    for after in 1..=16 {
        let host = Host::merged();
        let (file, away) = (host.settings(), host.at("away"));
        set_mode(&file, 0o644);
        let text = host.text();
        let identity = owned::identity(&file).unwrap();
        let (mut came, mut since) = (false, 0);
        let mut unkept = Vec::new();
        let steps = other(|name, stage| {
            if came {
                since += 1;
                if since == after {
                    std::fs::remove_file(&away).unwrap();
                }
            } else if (name, stage) == (NAME, Some(Stage::Looked)) {
                came = true;
                std::fs::hard_link(&file, &away).unwrap();
            }
            // (A new file is about to be made for the settings.)
            if (name, stage) == (NAME, Some(Stage::Made)) && host.copies("").is_empty() {
                unkept.push(since);
            }
        });
        let ended = host.run_with(None, &steps);
        ended.unwrap_or_else(|why| panic!("{after}: {why}"));
        assert!(came && since >= 1, "{after}");
        assert_eq!(
            unkept, [0; 0],
            "{after}: about to be replaced without a copy"
        );
        assert_eq!((host.text(), mode(&file)), (text.clone(), 0o600), "{after}");
        if owned::identity(&file).unwrap() != identity {
            replaced += 1;
            assert_eq!(host.copy(&host.copies("")[0]), text.as_bytes());
        }
    }
    // (Both have been met: gone in time, and there long enough.)
    assert!(replaced > 0 && replaced < 16, "{replaced}");
}

// --- the copies (6.6) ---------------------------------------------------------------------

#[test]
fn what_is_replaced_is_kept() {
    let replaces: [(&str, Does); 4] = [
        ("a changed theme", |host| host.edit("ours ", "mine ")),
        ("an outdated hook of ours", |host| {
            host.edit("guard.sh", "old.sh")
        }),
        ("a dropped rule", |host| host.repository("A")),
        ("only something added", |host| host.repository("ABC")),
    ];
    for (case, change) in replaces {
        let host = Host::merged();
        change(&host);
        let before = std::fs::read(host.settings()).unwrap();
        let merged = host.run();
        let copies = host.copies("");
        assert_eq!((merged.written, copies.len()), (true, 1), "{case}");
        let told = merged.copy.unwrap();
        assert!(is_same(&told, &host.own(COPIES).join(&copies[0])), "{case}");
        assert_eq!(host.copy(&copies[0]), before, "{case}");
        // The next run has nothing to do, and makes none.
        assert!(host.run().copy.is_none());
        assert_eq!(host.copies("").len(), 1);
    }
}

/// A run that starts over because the settings are other ones has a copy of those too.
/// What is not there any more when its copy is to be made is not copied: the run starts over, and
/// keeps what it replaces.
#[test]
fn only_what_is_still_there_is_copied() {
    for at in [Stage::Made, Stage::Written, Stage::Looked] {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        let (before, came) = (host.copies("").len(), Cell::new(false));
        let theirs = RefCell::new(String::new());
        let steps = other(|name, stage| {
            let is_copy = name.starts_with(|first: char| first.is_ascii_digit());
            if is_copy && stage == Some(at) && !came.replace(true) {
                host.edit("mine ", "mine at last ");
                theirs.replace(host.text());
            }
        });
        let merged = host.run_with(None, &steps);
        let merged = merged.unwrap_or_else(|why| panic!("{at:?}: {why}"));
        assert!(came.get() && merged.written, "{at:?}");
        assert_eq!(host.copies("").len(), before + 1, "{at:?}");
        let copy = std::fs::read_to_string(merged.copy.unwrap()).unwrap();
        assert_eq!(copy, theirs.take(), "{at:?}");
        assert!(merged.notes.is_empty(), "{:?}", merged.notes);
    }
}

/// Nor is it written beside its place, into the temporary file, which would have it for a moment:
/// that is asked before the first byte, of the new settings too.
#[test]
fn what_is_not_there_any_more_is_not_written_anywhere() {
    for (at, old) in [
        ("a copy", "mine "),
        (RECORD, "mine "),
        (NAME, "mine "),
        (QUESTION, "ours "),
    ] {
        let host = Host::merged();
        host.repository("ABX");
        if old == "mine " {
            host.edit("ours ", old);
        }
        let (came, next) = (Cell::new(false), RefCell::new(None));
        let steps = other(|name, stage| {
            if came.get() && next.borrow().is_none() {
                next.replace(Some((name.to_owned(), stage)));
            }
            let is_copy = name.starts_with(|first: char| first.is_ascii_digit());
            let is_it = name == at || is_copy && at == "a copy";
            if is_it && stage == Some(Stage::Made) && !came.replace(true) {
                host.edit(old, "mine at last ");
            }
        });
        let ended = host.run_with(None, &steps);
        ended.unwrap_or_else(|why| panic!("{at}: {why}"));
        assert!(came.get(), "{at}: it did not come to that");
        let next = next.take().map(|(_, stage)| stage);
        assert_ne!(next, Some(Some(Stage::Written)), "{at}");
    }
}

/// Another program shuts the settings, for as long as what this gives is held.
fn shut(host: &Host) -> std::fs::File {
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 0);
    let held = open.open(host.settings()).unwrap();
    #[cfg(unix)]
    set_mode(&host.settings(), 0);
    held
}

/// They are shut when the question file is about to be written: whether they are still what it is
/// about cannot be seen. It is not written, and that this can be the reason is told.
#[test]
fn nothing_is_asked_about_settings_that_are_shut() {
    #[cfg(unix)]
    if is_root() {
        return;
    }
    let host = Host::merged();
    host.repository("ABX");
    let (before, held) = (std::fs::read(host.own(QUESTION)).unwrap(), Cell::new(None));
    let steps = other(|name, stage| {
        if (name, stage) == (QUESTION, Some(Stage::Made)) {
            held.set(Some(shut(&host)));
        }
    });
    let merged = host.run_with(None, &steps);
    let merged = merged.unwrap_or_else(|why| panic!("{why}"));
    assert!(held.take().is_some(), "it did not come to that");
    #[cfg(unix)]
    set_mode(&host.settings(), 0o600);
    let why = merged.question.expect_err("it was written");
    assert!(why.contains("shut it, or the settings"), "{why}");
    assert!(std::fs::read(host.own(QUESTION)).unwrap() == before);
}

/// The settings are replaced, and are gone when the record is finished. Nothing is there that
/// could be encrypted, so the record and the question file are written as ever.
#[test]
fn settings_that_are_gone_once_they_are_replaced() {
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let times = Cell::new(0);
    let steps = other(|name, stage| {
        if (name, stage) == (RECORD, Some(Stage::Made)) {
            times.set(times.get() + 1);
            if times.get() == 2 {
                std::fs::remove_file(host.settings()).unwrap();
            }
        }
    });
    let merged = host.run_with(None, &steps);
    let merged = merged.unwrap_or_else(|why| panic!("{why}"));
    assert!(times.get() == 2 && !host.settings().exists());
    assert_eq!((merged.written, merged.notes.join("\n")), (true, "".into()));
    assert!(host.record().pending.is_none() && merged.question.is_ok());
}

/// The settings are replaced, and cannot be looked at when the record is finished: another program
/// has shut them. On Unix that is nothing to the record. On Windows it is not known then whether
/// they are encrypted: the record is left, and why is told as it is.
#[test]
fn settings_that_are_shut_once_they_are_replaced() {
    #[cfg(unix)]
    if is_root() {
        return;
    }
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let (times, held) = (Cell::new(0), RefCell::new(None));
    let steps = other(|name, stage| {
        if (name, stage) != (RECORD, Some(Stage::Made)) {
            return;
        }
        times.set(times.get() + 1);
        if times.get() == 2 {
            held.replace(Some(shut(&host)));
        }
    });
    let merged = host.run_with(None, &steps);
    let merged = merged.unwrap_or_else(|why| panic!("{why}"));
    assert!(held.take().is_some(), "it did not come to that");
    #[cfg(unix)]
    set_mode(&host.settings(), 0o600);
    assert!(merged.written && host.text().contains("ours "));
    let notes = merged.notes.join("\n");
    if cfg!(unix) {
        assert_eq!(notes, "");
        assert!(host.record().pending.is_none() && merged.question.is_ok());
    } else {
        assert!(notes.contains("cannot be looked at"), "{notes}");
        assert!(host.record().pending.is_some() && merged.question.is_err());
    }
    assert!(!host.run().written);
    assert!(host.record().pending.is_none());
}

/// The same of the step in the record, and of the question file: neither is written about settings
/// that are not there any more.
#[test]
fn only_what_is_still_there_is_written_about() {
    for at in [Stage::Made, Stage::Written, Stage::Looked] {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        let (came, written) = (Cell::new(false), Cell::new(0));
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(at)) && !came.replace(true) {
                host.edit("mine ", "mine at last ");
            }
            let is_written = (name, stage) == (RECORD, Some(Stage::Placed));
            written.set(written.get() + usize::from(is_written));
        });
        let merged = host.run_with(None, &steps);
        assert!(merged.unwrap_or_else(|why| panic!("{why}")).written);
        // (The step that was carried out, and that it was.)
        assert_eq!((came.get(), written.get()), (true, 2), "{at:?}");

        let host = Host::merged();
        host.repository("ABX");
        let before = std::fs::read(host.own(QUESTION)).unwrap();
        let steps = other(|name, stage| {
            if (name, stage) == (QUESTION, Some(at)) {
                host.edit("ours ", "mine ");
            }
        });
        let merged = host.run_with(None, &steps);
        let merged = merged.unwrap_or_else(|why| panic!("{why}"));
        assert!(host.text().contains("mine ") && !merged.written, "{at:?}");
        let why = merged.question.expect_err("it was written");
        assert!(why.contains("or the settings"), "{why}");
        assert!(std::fs::read(host.own(QUESTION)).unwrap() == before);
    }
}

#[test]
fn each_version_that_is_replaced_is_kept() {
    for at in [Stage::Made, Stage::Written] {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        let first = host.text();
        let second = RefCell::new(String::new());
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(at)) && second.borrow().is_empty() {
                host.edit("mine ", "another ");
                *second.borrow_mut() = host.text();
            }
        });
        let merged = host
            .run_with(None, &steps)
            .unwrap_or_else(|why| panic!("{why}"));
        let copies = host.copies("");
        let mut kept: Vec<String> = copies
            .iter()
            .map(|name| String::from_utf8(host.copy(name)).unwrap())
            .collect();
        kept.sort();
        let mut both = vec![first, second.into_inner()];
        both.sort();
        assert_eq!(kept, both, "{at:?}");
        let last = std::fs::read_to_string(merged.copy.unwrap()).unwrap();
        assert!(last.contains("another "));
    }
}

/// Where the copy cannot be made, or not be made private, or is not what was to be kept, nothing
/// is replaced, and the record is not touched either.
#[test]
fn without_its_copy_nothing_is_replaced() {
    // (Its temporary file, and what it is to be.)
    type Spoil = fn(&Host, &Path, &Path);
    let spoils: Vec<(&str, Stage, Spoil)> = vec![
        // (Windows lets nobody move a directory that is held.)
        #[cfg(unix)]
        (
            "in a directory that is moved away",
            Stage::Made,
            |host, _, _| {
                std::fs::rename(host.own(COPIES), host.at("away")).unwrap();
                std::fs::create_dir(host.own(COPIES)).unwrap();
            },
        ),
        ("made wider", Stage::Made, |_, file, _| {
            #[cfg(unix)]
            set_mode(file, 0o640);
            #[cfg(windows)]
            access::grant(file, "*S-1-1-0:R");
        }),
        #[cfg(unix)]
        (
            "written into by another program",
            Stage::Written,
            |_, file, _| {
                std::fs::write(file, "theirs").unwrap();
            },
        ),
        #[cfg(unix)]
        ("taken away", Stage::Written, |_, file, _| {
            std::fs::remove_file(file).unwrap()
        }),
        (
            "taken away when it was in its place",
            Stage::Placed,
            |_, _, copy| std::fs::remove_file(copy).unwrap(),
        ),
        // (The step reports an error, and has been made.)
        #[cfg(unix)]
        (
            "in its place all the same",
            Stage::Looked,
            |_, file, copy| std::fs::hard_link(file, copy).unwrap(),
        ),
    ];
    for (case, at, spoil) in spoils {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        let (text, record) = (host.text(), std::fs::read(host.own(RECORD)).unwrap());
        let mut spoilt = 0;
        let steps = other(|name, stage| {
            let is_copy = name.starts_with(|c: char| c.is_ascii_digit());
            assert!(is_copy || spoilt == 0 || stage.is_none(), "{case}: {name}");
            if is_copy && stage == Some(at) {
                spoilt += 1;
                let copies = std::fs::read_dir(host.own(COPIES)).unwrap();
                let temporary = copies
                    .map(|entry| entry.unwrap().file_name())
                    .find(|name| name.to_str().unwrap().contains(".ws-"));
                let of = |name: &Path| host.own(COPIES).join(name);
                let temporary = temporary.map(|name| of(name.as_ref()));
                assert_eq!(temporary.is_none(), at == Stage::Placed, "{case}");
                let copy = of(name.as_ref());
                spoil(&host, temporary.as_ref().unwrap_or(&copy), &copy);
            }
        });
        let failure = host.run_with(None, &steps).err().expect(case);
        assert_eq!(
            (spoilt, &failure.settings),
            (1, &Fate::AsTheyWere),
            "{case}"
        );
        assert!(failure.to_string().contains(COPIES), "{case}: {failure}");
        assert_eq!(host.text(), text, "{case}");
        assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), record, "{case}");
    }
    // A copy that cannot be put in its place, and whose temporary file cannot be removed either:
    // it has what is in the settings, so it is named.
    #[cfg(unix)]
    if !is_root() {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        let steps = other(|name, stage| {
            let is_copy = name.starts_with(|c: char| c.is_ascii_digit());
            if is_copy && stage == Some(Stage::Looked) {
                set_mode(&host.own(COPIES), 0o500);
            }
        });
        let failure = host.run_with(None, &steps).err().unwrap();
        set_mode(&host.own(COPIES), 0o700);
        assert_eq!(failure.settings, Fate::AsTheyWere, "{failure}");
        let copies = std::fs::read_dir(host.own(COPIES)).unwrap();
        let mut copies = copies.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let left = copies
            .find(|name| name.contains(".ws-"))
            .expect("it was removed");
        let is_told = |note: &String| note.contains(&left) && note.contains("was not removed");
        assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
    }
    // Each kind of copy, and an adoption that has nothing to do with the settings but this: one
    // that is not private is none, whatever it is a copy of.
    type Make = fn(&Host) -> Option<Decision>;
    let kinds: [(&str, Make); 5] = [
        ("first-", |host| {
            host.person("A");
            None
        }),
        ("recovery-", |host| {
            host.person("A");
            host.run();
            std::fs::write(host.own(RECORD), "{}").unwrap();
            None
        }),
        ("record-", |host| {
            host.person("A");
            host.run();
            std::fs::write(host.own(RECORD), "{}").unwrap();
            None
        }),
        ("adoption-", |host| {
            host.person("A");
            host.run();
            Some(Decision::Adopt)
        }),
        ("adoption-record-", |host| {
            host.person("A");
            host.run();
            Some(Decision::Adopt)
        }),
    ];
    for (kind, make) in kinds {
        let host = Host::new();
        let decision = make(&host);
        let about = decision.map(|_| state(&host.run()));
        let theme = if kind == "first-" { "mine " } else { "ours " };
        host.edit(theme, "another ");
        let of = |name| std::fs::read(host.own(name)).ok();
        let (text, record) = (host.text(), of(RECORD));
        let mut spoilt = 0;
        let steps = other(|name, stage| {
            let is_it = name
                .strip_prefix(kind)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
            assert!(spoilt == 0 || stage.is_none(), "{kind}: {name} {stage:?}");
            assert!(name != NAME || stage.is_none(), "{kind}");
            if is_it && stage == Some(Stage::Made) {
                spoilt += 1;
                let copies = std::fs::read_dir(host.own(COPIES)).unwrap();
                let mut copies = copies.map(|entry| entry.unwrap().path());
                let new = copies.find(|path| path.to_str().unwrap().contains(".ws-"));
                #[cfg(unix)]
                set_mode(&new.unwrap(), 0o640);
                #[cfg(windows)]
                access::grant(&new.unwrap(), "*S-1-1-0:R");
            }
        });
        let answer = decision.zip(about.as_deref());
        let failure = host.run_with(answer, &steps).err().expect(kind);
        assert_eq!(
            (spoilt, &failure.settings),
            (1, &Fate::AsTheyWere),
            "{kind}"
        );
        assert!(failure.to_string().contains(COPIES), "{kind}: {failure}");
        assert_eq!((host.text(), of(RECORD)), (text, record), "{kind}");
        assert!(host.copies(kind).is_empty(), "{kind}");
    }
    // Something else has the directory's name from the beginning.
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let _ = std::fs::remove_dir_all(host.own(COPIES));
    std::fs::write(host.own(COPIES), "").unwrap();
    let before = host.tree();
    let failure = host.refused();
    assert_eq!(failure.settings, Fate::AsTheyWere);
    assert!(failure.to_string().contains(COPIES), "{failure}");
    assert_eq!(host.tree(), before);
}

#[test]
fn the_copies_have_their_own_fifty() {
    let host = Host::merged();
    let copies = host.own(COPIES);
    // What is not exactly one of ours stays, whatever it looks like.
    let others = [
        "note.txt",
        "20200101-000000-0123456.json",
        "20200101-000000-012345678.json",
        "20200101-000000-0123456G.json",
        "20200101-0000000-1234567.json",
        "a20200101-000000-01234567.json",
        "20200101-000000-01234567.json.old",
        ".20200101-000000-01234567.json.ws-0123456789abcdef",
        "first-20200101-000000-01234567.json",
        "adoption-20200101-000000-01234567.json",
    ];
    for name in others {
        std::fs::write(copies.join(name), "x").unwrap();
    }
    std::fs::create_dir(copies.join("20200101-000000-01234567.json")).unwrap();
    // Ten that are older than all of the fifty that come. (Those of one second have no order among
    // them, and a fast disk has time for the fifty in one.)
    for n in 0..10 {
        let name = format!("20190101-00000{n}-01234567.json");
        std::fs::write(copies.join(name), "an old one").unwrap();
    }
    for n in 0..50 {
        host.edit("ours ", &format!("mine {n} "));
        let merged = host.run();
        assert!(merged.notes.is_empty(), "{:?}", merged.notes);
        let made = merged.copy.unwrap();
        assert!(
            made.exists()
                && std::fs::read_to_string(made)
                    .unwrap()
                    .contains(&format!("mine {n} "))
        );
    }
    let kept: Vec<String> = host
        .copies("")
        .into_iter()
        .filter(|name| !others.contains(&name.as_str()) && copies.join(name).is_file())
        .collect();
    assert_eq!(kept.len(), 50);
    let all: String = kept
        .iter()
        .map(|name| String::from_utf8(host.copy(name)).unwrap())
        .collect();
    assert!((0..50).all(|n| all.contains(&format!("mine {n} "))));
    assert!(!all.contains("an old one"));
    for name in others {
        assert!(copies.join(name).is_file(), "{name}");
    }
    assert!(copies.join("20200101-000000-01234567.json").is_dir());
    // The dotfiles' sets are elsewhere, and nothing was made there.
    assert!(!host.places.state.join("backups").exists());
}

/// Nothing is removed before the new copy is there, and what cannot be removed is said.
#[test]
fn a_copy_goes_only_after_the_new_one_is_there() {
    let host = Host::merged();
    for n in 0..50 {
        let name = format!("20200101-0000{:02}-01234567.json", n % 60);
        std::fs::write(host.own(COPIES).join(name), "x").unwrap();
    }
    host.edit("ours ", "mine ");
    let counts = RefCell::new(Vec::new());
    let steps = other(|name, stage| {
        if name.starts_with("2020") || name == RECORD && stage == Some(Stage::Made) {
            counts.borrow_mut().push(host.copies("").len());
        }
    });
    host.run_with(None, &steps)
        .unwrap_or_else(|why| panic!("{why}"));
    // One look at the newest there was; then the 51st is there before the oldest goes.
    assert_eq!(counts.into_inner()[1..], [51, 50, 50]);
    assert!(
        !host
            .own(COPIES)
            .join("20200101-000000-01234567.json")
            .exists()
    );
    #[cfg(unix)]
    if !is_root() {
        // A file in a directory that is shut cannot go: it stays, and that is said.
        host.edit("ours ", "mine again ");
        let steps = other(|name, _| {
            if name.starts_with("20200101-000001") {
                set_mode(&host.own(COPIES), 0o500);
            } else if name == RECORD {
                set_mode(&host.own(COPIES), 0o700);
            }
        });
        let merged = host
            .run_with(None, &steps)
            .unwrap_or_else(|why| panic!("{why}"));
        assert!(merged.written);
        assert!(
            merged
                .notes
                .iter()
                .any(|note| note.contains("20200101-000001")),
            "{:?}",
            merged.notes
        );
        assert_eq!(host.copies("").len(), 51);
        // A run that fails after that says it all the same. (Its lock is lost at the settings.)
        host.edit("ours ", "mine once more ");
        let steps = other(|name, stage| {
            if name.starts_with("20200101-000001") {
                set_mode(&host.own(COPIES), 0o500);
            } else if name == RECORD {
                set_mode(&host.own(COPIES), 0o700);
            } else if (name, stage) == (NAME, Some(Stage::Made)) {
                std::fs::remove_file(host.lock()).unwrap();
            }
        });
        let failure = host.run_with(None, &steps).err().unwrap();
        assert!(failure.to_string().contains("claude-settings.lock"));
        let is_told = |note: &String| note.contains("20200101-000001");
        assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
    }
}

#[test]
fn the_first_merge_keeps_a_copy_always() {
    // A first run, also one that only adds; and a recovery, with the record that was no use.
    let host = Host::new();
    host.person("AX");
    let theirs = host.text();
    let merged = host.run();
    let first = host.copies("first-");
    assert_eq!(
        (merged.began, first.len(), host.copies("").len()),
        (Began::First, 1, 0)
    );
    assert_eq!(host.copy(&first[0]), theirs.as_bytes());
    // One that only adds, and one that has nothing to do to the settings.
    for (text, is_written) in [("{\"env\":{\"MINE\":\"\"}}", true), (&host.text(), false)] {
        let host = Host::new();
        host.write(text);
        let merged = host.run();
        assert_eq!((merged.began, merged.written), (Began::First, is_written));
        let first = host.copies("first-");
        assert_eq!((first.len(), host.copies("").len()), (1, 0));
        assert_eq!(host.copy(&first[0]), text.as_bytes());
    }
    std::fs::write(host.own(RECORD), "{}").unwrap();
    let merged = host.run();
    assert_eq!(merged.began, Began::Recovered("damaged"));
    assert!(!merged.written);
    let (recovery, record) = (host.copies("recovery-"), host.copies("record-"));
    assert_eq!((recovery.len(), record.len()), (1, 1));
    assert_eq!(host.copy(&recovery[0]), host.text().as_bytes());
    assert_eq!(host.copy(&record[0]), b"{}");
    // An adoption keeps both.
    let (settings, before) = (host.text(), std::fs::read(host.own(RECORD)).unwrap());
    host.decide(Decision::Adopt, &state(&merged));
    let (adoption, record) = (host.copies("adoption-"), host.copies("adoption-record-"));
    assert_eq!((adoption.len(), record.len()), (1, 1));
    assert_eq!(
        (host.copy(&adoption[0]), host.copy(&record[0])),
        (settings.into(), before)
    );
    // Sixty more leave them all.
    for n in 0..60 {
        host.edit("ours ", &format!("mine {n} "));
        host.run();
    }
    let kinds = [
        "first-",
        "recovery-",
        "record-",
        "adoption-",
        "adoption-record-",
        "",
    ];
    assert_eq!(
        kinds.map(|kind| host.copies(kind).len()),
        [1, 1, 1, 1, 1, 50]
    );
}

/// A first run that was stopped after it had written its record: what the next one replaces is
/// still what nothing of `ws`'s has been at, and is kept outside the fifty. Until a run has come
/// to its end; then it is an ordinary version.
#[test]
fn what_an_unfinished_first_run_leaves_is_kept_apart() {
    for is_killed in [true, false] {
        let host = Host::new();
        host.person("A");
        let mut edits = 0;
        if is_killed {
            host.stops(None, (NAME, Some(Stage::Made), 1));
        } else {
            let restless = other(|name, stage| {
                if (name, stage) == (NAME, Some(Stage::Made)) {
                    edits += 1;
                    host.edit("mine ", &format!("mine {edits} "));
                }
            });
            let failure = host.run_with(None, &restless).err().unwrap();
            assert!(matches!(failure.why, Why::Changing), "{failure}");
        }
        // The record is there, with the step or without it.
        assert_eq!(host.record().pending.is_some(), is_killed);
        let kept = host.copies("first-").len();
        assert_eq!((kept, host.copies("").len()), (1.max(edits), 0));
        host.edit("mine ", "mine at last ");
        let theirs = host.text();
        let merged = host.run();
        assert!(merged.written);
        assert_eq!(merged.began, Began::Unfinished);
        let first = host.copies("first-");
        assert_eq!((first.len(), host.copies("").len()), (kept + 1, 0));
        let copy = std::fs::read_to_string(merged.copy.unwrap()).unwrap();
        assert_eq!(copy, theirs, "{is_killed}");
        host.edit("ours ", "mine ");
        assert!(host.run().written);
        assert_eq!(host.copies("first-"), first);
        assert_eq!(host.copies("").len(), 1);
    }
    // Where the repository lists no rule there is none that a finished run has seen. That does
    // not make each version a first one.
    let host = Host::new();
    host.enforced("{}");
    host.person("A");
    host.run();
    host.edit("ours ", "mine ");
    assert!(host.run().written);
    assert_eq!([host.copies("first-").len(), host.copies("").len()], [1, 1]);
}

/// A run that fails again and again does not fill the directory: what is the same as the newest
/// of its kind is not kept twice, once that one is found to be private and to be the same.
#[test]
fn the_same_is_not_kept_twice() {
    let host = Host::merged();
    let first = host.copies("first-");
    std::fs::remove_file(host.own(RECORD)).unwrap();
    std::fs::create_dir(host.own(RECORD)).unwrap();
    for _ in 0..5 {
        let failure = host.refused();
        assert_eq!(failure.settings, Fate::AsTheyWere);
        assert!(failure.to_string().contains(RECORD), "{failure}");
    }
    assert_eq!(host.copies("recovery-").len(), 1);
    assert_eq!(host.copies("first-"), first);
    // One that is wider is made private before it counts.
    #[cfg(unix)]
    {
        let copy = host.own(COPIES).join(&host.copies("recovery-")[0]);
        set_mode(&copy, 0o644);
        host.refused();
        assert_eq!((mode(&copy), host.copies("recovery-").len()), (0o600, 1));
        // One that cannot be, because another name would change with it, does not count.
        std::fs::hard_link(&copy, host.at("away")).unwrap();
        set_mode(&copy, 0o644);
        host.refused();
        assert_eq!((mode(&copy), host.copies("recovery-").len()), (0o644, 2));
        std::fs::remove_file(&copy).unwrap();
        assert_eq!(host.copies("recovery-").len(), 1);
    }
    let copy = host.own(COPIES).join(&host.copies("recovery-")[0]);
    // One that is not the same any more does not count. It is the older one from now on, and the
    // newer one does.
    std::fs::remove_file(&copy).unwrap();
    let older = host
        .own(COPIES)
        .join("recovery-20200101-000000-01234567.json");
    std::fs::write(&older, "something else").unwrap();
    for _ in 0..3 {
        host.refused();
        assert_eq!(host.copies("recovery-").len(), 2);
    }
}

/// What is kept apart from the fifty stays, however many there are.
#[test]
fn what_is_kept_apart_has_no_number() {
    let kinds = [
        "first-",
        "recovery-",
        "record-",
        "adoption-",
        "adoption-record-",
    ];
    let plant = |host: &Host| {
        std::fs::create_dir_all(host.own(COPIES)).unwrap();
        #[cfg(unix)]
        for name in ["", COPIES] {
            set_mode(&host.own(name), 0o700);
        }
        for kind in kinds {
            for n in 0..60 {
                let name = format!("{kind}20200101-0000{n:02}-01234567.json");
                std::fs::write(host.own(COPIES).join(name), "x").unwrap();
            }
        }
    };
    let counts = |host: &Host| kinds.map(|kind| host.copies(kind).len());
    // A recovery, with a record that is no use, and an adoption after it.
    let host = Host::merged();
    for name in host.copies("first-") {
        std::fs::remove_file(host.own(COPIES).join(name)).unwrap();
    }
    plant(&host);
    std::fs::write(host.own(RECORD), "{}").unwrap();
    let merged = host.run();
    assert_eq!(counts(&host), [60, 61, 61, 60, 60]);
    assert_eq!(
        host.decide(Decision::Adopt, &state(&merged)).applied,
        Some(true)
    );
    assert_eq!(counts(&host), [60, 61, 61, 61, 61]);
    // A first run that was stopped, and the next one, which replaces another version.
    let host = Host::new();
    host.person("A");
    host.stops(None, (NAME, Some(Stage::Made), 1));
    plant(&host);
    host.edit("mine ", "mine again ");
    host.run();
    assert_eq!(counts(&host)[0], 62);
}
