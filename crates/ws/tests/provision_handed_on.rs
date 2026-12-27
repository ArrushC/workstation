//! Phase 3, stage 3.1a (S5): what the reviews of S4 handed on (the plan, task S5), asked of the
//! run itself and not of the command, so that each case can be held against the program from
//! before S5 and fails there for its own reason.

#[cfg(windows)]
#[path = "support/access.rs"]
mod access;
#[path = "support/metadata.rs"]
mod metadata;
#[path = "support/settings_host.rs"]
mod settings_host;

use std::path::Path;

use settings_host::*;
use ws::provision::folder::Stage;
use ws::provision::outcome::Why;
use ws::provision::transaction::{Began, compare};

/// What a comparison says that fails, without the path of the test's own directory.
#[track_caller]
fn fails(host: &Host) -> String {
    match compare(&host.places) {
        Err(failure) => failure
            .to_string()
            .replace(host.at("").to_str().unwrap(), "/"),
        Ok(_) => panic!("the comparison did not fail"),
    }
}

/// A path as it has to stand in a command: for `sh` on Unix, for PowerShell on Windows.
fn quoted(path: &Path) -> String {
    let within = if cfg!(windows) { "''" } else { "'\\''" };
    format!("'{}'", path.to_str().unwrap().replace('\'', within))
}

/// The settings have everything, and only the record would change: that is something to do too.
#[test]
fn a_record_that_is_behind_is_something_to_do() {
    let host = Host::merged();
    host.allow("ABCX");
    host.repository("ABC");
    let compared = compare(&host.places).unwrap_or_else(|why| panic!("{why}"));
    assert!(
        compared.behind,
        "an ordinary run is said to have nothing to do"
    );
    let before = host.text();
    // (`run` asks a comparison afterwards, which has to say that nothing is left to do.)
    let merged = host.run();
    assert!(!merged.written);
    assert_eq!(host.text(), before);
    assert_eq!(host.entry(), ("B".into(), "ABC".into()));
}

/// A first run, or a recovery, that was stopped after its record was written: the run that goes
/// on from there says that none had come to its end. One that did come to its end is not told
/// again; nor is it where the repository lists no rule, and none can have been seen.
#[test]
fn a_first_run_that_did_not_end_is_told_by_the_next() {
    // Before the settings are replaced, and after that, before the record says so.
    let ends = [(NAME, Stage::Looked, 1), (RECORD, Stage::Made, 2)];
    for (is_recovery, (name, stage, nth)) in [
        (false, ends[0]),
        (false, ends[1]),
        (true, ends[0]),
        (true, ends[1]),
    ] {
        let host = Host::new();
        host.person("A");
        if is_recovery {
            host.run();
            std::fs::remove_file(host.own(RECORD)).unwrap();
            host.edit("ours ", "mine ");
        }
        host.stops(None, (name, Some(stage), nth));
        assert!(host.own(RECORD).exists(), "it was stopped too early");
        let compared = compare(&host.places).unwrap_or_else(|why| panic!("{why}"));
        assert_ne!(
            compared.began,
            Began::Recorded,
            "recovery {is_recovery}, {name}: a comparison does not tell"
        );
        let merged = host.run();
        assert_eq!(merged.written, name == NAME);
        let case = format!("recovery {is_recovery}, {name}");
        assert_ne!(merged.began, Began::Recorded, "{case}");
        assert_eq!(host.run().began, Began::Recorded);
    }
    let host = Host::new();
    host.enforced("{}");
    host.person("A");
    host.run();
    assert_eq!(host.run().began, Began::Recorded);
}

/// The repository lists its first rules. No rule had been seen before, and yet the first run had
/// come to its end.
#[test]
fn the_first_rules_of_a_repository_are_no_sign_of_a_stopped_run() {
    let host = Host::new();
    host.enforced("{}");
    host.person("A");
    host.run();
    host.repository("AB");
    let compared = compare(&host.places).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(compared.began, Began::Recorded);
    assert_eq!(host.run().began, Began::Recorded);
}

/// A new file that a killed run has left beside the settings is named by each later run, also
/// where the settings are there and nothing is to be done; and it stays.
#[test]
fn what_a_killed_run_left_beside_the_settings_is_named() {
    let host = Host::merged();
    let name = ".settings.json.ws-0123456789abcdef";
    let left = host.claude().join(name);
    std::fs::write(&left, PRIVATE).unwrap();
    // Names of another form are not `ws`'s.
    let others = [
        ".settings.json.ws-0123456789abcdeg",
        "settings.json.ws-aaaaaaaaaaaaaaaa",
    ];
    for other in others {
        std::fs::write(host.claude().join(other), PRIVATE).unwrap();
    }
    for is_written in [false, true] {
        if is_written {
            host.edit("ours ", "mine ");
        }
        let merged = host.run();
        assert_eq!(merged.written, is_written);
        let told = merged.notes.iter().filter(|note| note.contains(name));
        assert_eq!(told.count(), 1, "{:?}", merged.notes);
        for other in others {
            assert!(!merged.notes.iter().any(|note| note.contains(other)));
        }
        assert_eq!(std::fs::read_to_string(&left).unwrap(), PRIVATE);
    }
    std::fs::remove_file(left).unwrap();
    assert!(host.run().notes.is_empty());
}

/// The settings are replaced by a run that was to drop the rules, and their file system says that
/// they are not. That the decision was carried out is said, and only where it was.
#[cfg(unix)]
#[test]
fn a_drop_is_told_where_its_step_may_not_last() {
    use ws::provision::rules::Decision;
    if is_root() {
        return;
    }
    for decision in [None, Some(Decision::Drop)] {
        let host = Host::merged();
        host.repository("ABX");
        host.run();
        host.repository("AB");
        let about = host.run().state.unwrap();
        // (So that an ordinary run has something to replace as well.)
        host.edit("ours ", "mine ");
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(Stage::Looked)) {
                let names = std::fs::read_dir(host.claude()).unwrap();
                let mut paths = names.map(|entry| entry.unwrap().path());
                let is_new = |path: &std::path::PathBuf| {
                    let name = path.file_name().unwrap().to_str().unwrap();
                    name.starts_with(".settings.json.ws-")
                };
                let new = paths.find(is_new).unwrap();
                std::fs::remove_file(host.settings()).unwrap();
                std::fs::hard_link(new, host.settings()).unwrap();
                set_mode(&host.claude(), 0o500);
            }
        });
        let answer = decision.map(|decision| (decision, &about[..]));
        let failure = host.run_with(answer, &steps).err().expect("it was merged");
        set_mode(&host.claude(), 0o700);
        let said = failure.to_string();
        assert!(said.contains("were put in their place"), "{said}");
        let is_told = |note: &String| note.contains("what was decided about the permission rules");
        assert_eq!(
            failure.notes.iter().any(is_told),
            decision.is_some(),
            "{:?}",
            failure.notes
        );
        let expected = if decision.is_some() { "AB" } else { "ABX" };
        assert_eq!(host.allowed(), expected);
    }
}

/// A comparison merges nothing, and one that fails is not told as a merge that did.
#[test]
fn a_comparison_that_fails_speaks_of_no_merge() {
    let host = Host::merged();
    let whole = host.text();
    for text in ["", " \n", "{", "[]", "{\"a\":1,\"a\":2}"] {
        host.write(text);
        let said = fails(&host);
        assert!(!said.contains("merge"), "{text:?}: {said}");
    }
    // Settings that cannot be read at all.
    std::fs::remove_file(host.settings()).unwrap();
    std::fs::create_dir(host.settings()).unwrap();
    let said = fails(&host);
    assert!(!said.contains("merge"), "{said}");
    std::fs::remove_dir(host.settings()).unwrap();
    host.write(whole);
    host.run();
}

/// A command that is printed has the path as its shell reads it, also one with an apostrophe.
#[test]
fn a_path_with_an_apostrophe_is_quoted() {
    let mut host = Host::new();
    let home = host.at("the person's home");
    std::fs::rename(&host.places.home, &home).unwrap();
    host.places.home = home;
    host.person("A");
    let (what, _, add) = metadata::losses().remove(0);
    add(&host.settings());
    let said = host.refused().to_string();
    // (Resolved, as `ws` names it. A path of Windows's own form is not one that it prints.)
    let named = quoted(&host.settings());
    assert!(said.contains(&named), "{what}: not {named} in {said}");
}

/// Settings that another program holds for a moment are waited for at the first look, as they
/// are at the step. So is the record.
#[cfg(windows)]
#[test]
fn settings_that_are_held_at_the_first_look_are_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let host = Host::merged();
    for path in [host.settings(), host.own(RECORD)] {
        host.edit("ours ", "mine ");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        let merged = host.run_with(None, &Alone);
        release.join().unwrap();
        let merged = merged.unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        assert!(merged.written, "{}", path.display());
    }
}

// --- What the pass before S5 handed on ----------------------------------------------------
//
// (These were written before the corrections that they are about, and seen to fail.)

/// The mode of the settings is corrected, and what comes after that fails. They are not told as
/// untouched: what is in them is as it was, and their mode is told.
#[cfg(unix)]
#[test]
fn a_corrected_mode_is_not_told_as_nothing() {
    let host = Host::merged();
    // (The record has something to say as well: C is the repository's from now on.)
    host.allow("ABC");
    host.repository("ABC");
    set_mode(&host.settings(), 0o644);
    let (before, aside) = (host.text(), host.at("aside"));
    let steps = other(|name, stage| {
        if (name, stage) == (RECORD, Some(Stage::Made)) {
            std::fs::rename(host.own(""), &aside).unwrap();
        }
    });
    let failure = host.run_with(None, &steps).err().expect("it was merged");
    assert_eq!((mode(&host.settings()), host.text()), (0o600, before));
    let said = failure.to_string();
    assert!(
        said.contains("left the contents of the settings as they"),
        "{said}"
    );
    let notes = failure.notes.join("\n");
    assert!(notes.contains("its mode was 0644, and is 0600"), "{notes}");
}

/// A merge looks for what a stopped one has left beside the settings. Where it cannot, it says so.
/// (On Unix the directory is held open for that, and only a fault of the disk stops it.)
#[cfg(windows)]
#[test]
fn a_directory_that_cannot_be_listed_is_told() {
    let host = Host::merged();
    let left = ".settings.json.ws-0123456789abcdef";
    std::fs::write(host.claude().join(left), "x").unwrap();
    host.edit("ours ", "mine ");
    let user = format!("*{}", access::user().0);
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Placed)) {
            access::icacls(&host.claude(), &["/deny", &format!("{user}:(RD)")]);
        }
    });
    let ended = host.run_with(None, &steps);
    access::icacls(&host.claude(), &["/remove:d", &user]);
    let merged = ended.unwrap_or_else(|why| panic!("{why}"));
    let is_told = |note: &String| note.contains(".claude") && note.contains("os error 5");
    assert!(
        merged.written && merged.notes.iter().any(is_told),
        "{:?}",
        merged.notes
    );
}

// --- What the review of the whole found ----------------------------------------------------
//
// (These were written before the corrections that they are about, and seen to fail.)

/// A comparison says that a merge would refuse the settings for what they have beside their
/// content, and only where it would: where nothing is to be replaced, nothing would be lost.
#[test]
fn a_comparison_tells_what_would_be_lost() {
    for (what, extra, add) in metadata::losses() {
        let host = Host::merged();
        add(&host.settings());
        let compared = || {
            let compared = compare(&host.places);
            compared.unwrap_or_else(|why| panic!("{what}: {why}"))
        };
        assert!(compared().refused.is_none(), "{what}");
        host.edit("ours ", "mine ");
        add(&host.settings());
        let before = host.tree();
        let compared = compared();
        let failure = compared.refused.expect(what);
        assert!(
            matches!(failure.why, Why::Extra(found) if found == extra),
            "{what}: {failure}"
        );
        let said = failure
            .to_string()
            .replace(host.at("").to_str().unwrap(), "");
        assert!(!said.contains("merge"), "{what}: {said}");
        assert!(compared.behind && compared.state.is_some(), "{what}");
        assert_eq!(host.tree(), before);
        let refused = host.refused();
        assert!(matches!(refused.why, Why::Extra(found) if found == extra));
    }
}

/// Only the mode of the settings would be corrected, and an entry in their access list stops
/// that. No new file is spoken of: none would be made.
#[cfg(unix)]
#[test]
fn a_mode_that_is_not_corrected_is_told_as_that() {
    let host = Host::merged();
    metadata::set(
        &host.settings(),
        metadata::LIST,
        &metadata::list(&[(2, 4, 12_345)], 4),
    );
    assert_ne!(mode(&host.settings()), 0o600);
    let said = host.refused().to_string();
    assert!(
        said.contains("getfacl") && !said.contains("new file"),
        "{said}"
    );
}

/// The newest copy has the highest number that a name has room for. The next ones are made all
/// the same, each under a name of its own.
#[test]
fn the_highest_number_is_in_no_copys_way() {
    let host = Host::merged();
    let last = "20990101-000000-ffffffff.json";
    std::fs::write(host.own(COPIES).join(last), "x").unwrap();
    let before = host.copies("").len();
    for n in 0..12 {
        host.edit("ours ", &format!("mine {n} "));
        assert!(host.run().copy.is_some());
    }
    let mut copies = host.copies("");
    assert_eq!(copies.len(), before + 12);
    // (No number that a run takes by itself is near that one, so none comes there by counting.)
    copies.retain(|name| name != last);
    let is_low = |name: &String| name.trim_end_matches(".json").rsplit('-').next() < Some("8");
    assert!(copies.iter().all(is_low), "{copies:?}");
}

/// The clock is put back behind every copy that is there. The next copies are the last ones all
/// the same, and the one of a run is not what the run after it removes.
#[test]
fn a_clock_that_is_put_back_costs_no_copy() {
    let host = Host::merged();
    for n in 0..50 {
        let name = format!("20990101-0000{n:02}-01234567.json");
        std::fs::write(host.own(COPIES).join(name), "x").unwrap();
    }
    let mut made = Vec::new();
    for n in 0..3 {
        host.edit("ours ", &format!("mine {n} "));
        let copy = host.run().copy.unwrap();
        let name = copy.file_name().unwrap().to_str().unwrap().to_owned();
        assert_eq!(
            host.copies("").last(),
            Some(&name),
            "it is not the last one"
        );
        made.push(copy);
    }
    assert_eq!(host.copies("").len(), 50);
    for (n, copy) in made.iter().enumerate() {
        let text = std::fs::read_to_string(copy).unwrap_or_default();
        assert!(text.contains(&format!("mine {n} ")), "copy {n} is gone");
    }
}

/// A run that has nothing to put in the settings fails, and what is in them is not told as
/// lacking: that they have the guard hooks can be so.
#[cfg(unix)]
#[test]
fn settings_that_lack_nothing_are_not_told_as_lacking() {
    if is_root() {
        return;
    }
    let host = Host::merged();
    host.allow("ABCX");
    host.repository("ABC");
    let steps = other(|name, stage| {
        if (name, stage) == (RECORD, Some(Stage::Made)) {
            set_mode(&host.own(""), 0o500);
        }
    });
    let ended = host.run_with(None, &steps);
    set_mode(&host.own(""), 0o700);
    let said = ended.err().expect("it was merged").to_string();
    assert!(host.is_guarded());
    let left = "it has not updated the enforced settings and the guard hooks in them. ";
    assert!(format!("{said} ").contains(left), "{said}");
}

/// The record with a decision in it is written, and cannot be looked at then: the run fails, and
/// says that the decision can count all the same. A run without one does not speak of any.
#[cfg(unix)]
#[test]
fn a_decision_that_may_be_recorded_is_told() {
    use ws::provision::rules::Decision;
    if is_root() {
        return;
    }
    for decision in [None, Some(Decision::Keep), Some(Decision::Adopt)] {
        // X waits. To keep it, or to adopt A, changes the record and nothing else.
        let host = Host::merged();
        host.repository("ABX");
        host.run();
        host.repository("AB");
        let about = host.run().state.unwrap();
        if decision.is_none() {
            // (So that an ordinary run has something to record as well.)
            host.allow("ABCX");
            host.repository("ABC");
        }
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(Stage::Placed)) {
                set_mode(&host.own(""), 0);
            }
        });
        let answer = decision.map(|decision| (decision, &about[..]));
        let ended = host.run_with(answer, &steps);
        set_mode(&host.own(""), 0o700);
        let failure = ended.err().expect("it was merged");
        // (It was written, or may have been. What came of it can be looked at.)
        let is_told = |note: &String| {
            note.contains("what was decided about the permission rules")
                && note.contains("may have been")
                && note.contains("--compare")
        };
        assert_eq!(
            failure.notes.iter().any(is_told),
            decision.is_some(),
            "{failure}: {:?}",
            failure.notes
        );
    }
}

/// Rules that were to go, in a run that cannot tell whether the settings were replaced: that is
/// said, and that the decision may have been carried out with it.
#[cfg(unix)]
#[test]
fn a_decision_is_told_where_the_settings_may_have_been_replaced() {
    use ws::provision::outcome::Fate;
    use ws::provision::rules::Decision;
    let host = Host::merged();
    host.repository("ABX");
    host.run();
    host.repository("AB");
    let about = host.run().state.unwrap();
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Placed)) {
            std::fs::rename(host.claude(), host.at("away")).unwrap();
            std::fs::create_dir(host.claude()).unwrap();
        }
    });
    let ended = host.run_with(Some((Decision::Drop, &about)), &steps);
    let failure = ended.err().expect("it was merged");
    assert_eq!(failure.settings, Fate::Unknown, "{failure}");
    let is_told = |note: &String| note.contains("or may have been");
    assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
}

/// The same where the settings were replaced as well: the record with the decision in it is
/// written and cannot be looked at, and its directory is another one by then.
#[cfg(unix)]
#[test]
fn a_decision_of_a_run_that_ends_without_its_directory_is_told() {
    use ws::provision::outcome::Fate;
    use ws::provision::rules::Decision;
    if is_root() {
        return;
    }
    let host = Host::merged();
    host.repository("ABX");
    host.run();
    host.repository("AB");
    let about = host.run().state.unwrap();
    host.edit("ours ", "mine ");
    // (Beside it: a directory that is shut cannot be put in another one.)
    let (aside, mut met) = (host.places.state.join("aside"), 0);
    let steps = other(|name, stage| {
        met += usize::from((name, stage) == (RECORD, Some(Stage::Placed)));
        if met == 2 && !aside.exists() {
            set_mode(&host.own(""), 0);
            std::fs::rename(host.own(""), &aside).unwrap();
        }
    });
    let ended = host.run_with(Some((Decision::Keep, &about)), &steps);
    set_mode(&aside, 0o700);
    let failure = ended.err().expect("it was merged");
    assert_eq!(failure.settings, Fate::Replaced);
    let is_told = |note: &String| note.contains("what was decided about the permission rules");
    assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
}

/// The record is not finished after the settings were replaced. The next run finishes it only if
/// it finds the settings as this one left them, and that is said.
#[cfg(unix)]
#[test]
fn what_the_next_run_can_do_is_not_promised() {
    if is_root() {
        return;
    }
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let times = std::cell::Cell::new(0);
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Placed)) {
            times.set(times.get() + 1);
            set_mode(&host.own(""), 0o500);
        }
    });
    let ended = host.run_with(None, &steps);
    set_mode(&host.own(""), 0o700);
    let merged = ended.unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(times.get(), 1);
    let note = merged.notes.iter().find(|note| note.contains("finished ("));
    let note = note.unwrap_or_else(|| panic!("{:?}", merged.notes));
    assert!(note.contains("asked about again"), "{note}");
}

/// A home of another account's is refused with a way to see whose it is.
#[cfg(unix)]
#[test]
fn whose_a_home_is_can_be_seen() {
    let mut host = Host::new();
    if is_root() {
        return;
    }
    host.places.home = "/usr".into();
    let said = host.refused().to_string();
    assert!(said.contains("/usr belongs to another"), "{said}");
    assert!(said.contains("`ls -ld` with that path"), "{said}");
    assert!(!host.places.state.exists());
}

/// A scanner has the new settings for a moment, right after they were put in their place. The
/// run waits for that, as it does everywhere else, and finishes its record and its question.
#[cfg(windows)]
#[test]
fn settings_that_are_held_once_they_are_replaced_are_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let (mut met, mut release) = (0, None);
    let steps = other(|name, stage| {
        met += usize::from((name, stage) == (RECORD, Some(Stage::Made)));
        if met == 2 && release.is_none() {
            // (It is held from here on, before the look that comes next in this thread.)
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(host.settings())
                .unwrap();
            release = Some(std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                drop(held);
            }));
        }
    });
    let ended = host.run_with(None, &steps);
    release.expect("it did not come to that").join().unwrap();
    let merged = ended.unwrap_or_else(|why| panic!("{why}"));
    assert!(
        merged.written && merged.notes.is_empty(),
        "{:?}",
        merged.notes
    );
    assert!(merged.state.is_some() && merged.question.is_ok());
    assert!(host.record().pending.is_none());
}
