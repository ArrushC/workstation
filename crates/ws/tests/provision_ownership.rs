//! Phase 3, stage 3.1a (S4): whose permission rule is whose, carried through a whole run
//! (`provision::transaction`; the design's 6.5): the record and its three writes, runs that are
//! stopped between them, decisions, adoption, the lock, the question file and the comparison.
//!
//! The rule itself is a calculation, and `provision_rules.rs` and `provision_histories.rs` have
//! it. Here is what the run makes of it on a disk, on a host of the test's own.

#[cfg(windows)]
#[path = "support/access.rs"]
mod access;

#[path = "support/settings_host.rs"]
mod settings_host;

use std::cell::Cell;
#[cfg(unix)]
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use settings_host::*;
use ws::core::json::{self, Json};
use ws::provision::folder::Stage;
use ws::provision::rules::{Decision, Unclear};
use ws::provision::transaction::{
    Answer, Began, Failure, Fate, Merged, Why, compare, compare_with, run_with,
};

/// The state that a decision has to name.
fn state(merged: &Merged) -> String {
    merged.state.clone().expect("no state")
}

/// Whether the list to allow waits, and for which rules.
fn waits(merged: &Merged) -> Option<String> {
    merged.lists[0].waits.as_ref().map(|unclear| match unclear {
        Unclear::Rules(rules) => letters(rules),
        Unclear::NotAList => "no list".to_owned(),
    })
}

/// For a list in the question file: the letters of the rules asked about, and of those there
/// before the record.
fn question(host: &Host, list: &str) -> (String, String) {
    let text = std::fs::read_to_string(host.own(QUESTION)).unwrap();
    let value = json::read(&text).unwrap();
    let of = |name| match value.get(list).and_then(|list| list.get(name)) {
        Some(Json::Array(rules)) => {
            let first = |rule: &Json| rule.as_str().unwrap().chars().next().unwrap();
            rules.iter().map(first).collect()
        }
        _ => panic!("no {list}.{name} in {text}"),
    };
    (of("unclear"), of("there_before"))
}

/// A host with a rule in question, and the state: the person had X first, the repository has
/// listed it since, and has dropped it again.
fn asked() -> (Host, String) {
    let host = Host::merged();
    host.repository("ABX");
    host.run();
    host.repository("AB");
    let merged = host.run();
    assert_eq!(waits(&merged).as_deref(), Some("X"));
    let state = state(&merged);
    (host, state)
}

/// What a run leaves of the settings and the record, which two hosts can be compared by. (The
/// salt is each record's own.)
fn left(host: &Host) -> (String, Vec<(String, String, bool)>, bool) {
    let record = host.record();
    let entries = record.entries.iter();
    let entries = entries
        .map(|e| (letters(&e.ours), letters(&e.seen), e.settled))
        .collect();
    (host.text(), entries, record.pending.is_some())
}

// --- what a run goes on from --------------------------------------------------------------

#[test]
fn a_trace_makes_it_a_recovery() {
    let ask = |host: &Host| {
        host.person("A");
        let mut value = host.value();
        let mut permissions = value.get("permissions").unwrap().clone();
        permissions.set("ask", json::read(&list("Q")).unwrap());
        value.set("permissions", permissions);
        host.write(json::write_kept(&value, 2));
    };
    // A first run does not look at a list that the repository does not name.
    let host = Host::new();
    ask(&host);
    let merged = host.run();
    assert_eq!(merged.began, Began::First);
    assert!(merged.lists[1].waits.is_none());
    // With anything that shows that `ws` was here, one of ours may be in it.
    let foreign = {
        let other = Host::merged();
        std::fs::read_to_string(other.own(RECORD)).unwrap()
    };
    let traces = [
        ("missing", None),
        ("damaged", Some("{".to_owned())),
        ("damaged", Some(String::new())),
        ("of a later version", Some(r#"{"version":2}"#.to_owned())),
        ("about another file", Some(foreign)),
    ];
    for (word, record) in traces {
        let host = Host::new();
        ask(&host);
        std::fs::create_dir_all(host.own("")).unwrap();
        if let Some(record) = &record {
            std::fs::write(host.own(RECORD), record).unwrap();
        }
        let merged = host.run();
        assert_eq!(merged.began, Began::Recovered(word));
        assert!(
            matches!(&merged.lists[1].waits, Some(Unclear::Rules(rules)) if letters(rules) == "Q")
        );
        assert_eq!(host.said("permissions.ask"), list("Q"));
        assert_eq!(
            host.copies("record-").len(),
            usize::from(record.is_some()),
            "{word}"
        );
        // From then on it has a record.
        assert_eq!(host.run().began, Began::Recorded);
    }
}

#[test]
fn a_conflict_leaves_its_list_and_nothing_else() {
    let (host, _) = asked();
    host.repository("ABC");
    host.edit("ours ", "mine ");
    host.edit("guard.sh", "old.sh");
    let list = host.said("permissions.allow");
    let merged = host.run();
    assert_eq!(waits(&merged).as_deref(), Some("X"));
    assert_eq!(host.said("permissions.allow"), list);
    assert!(host.is_guarded());
    assert!(host.said("theme").contains("ours"));
    let numbers = |merged: &Merged| {
        let list = &merged.lists[0];
        (list.added, list.removed, list.kept, letters(&list.there))
    };
    assert_eq!(numbers(&merged), (0, 0, 0, "A".into()));
    // Once it is decided: C added, X dropped, and D, which came since, the person's.
    host.allow("ABXD");
    let merged = host.run();
    let merged = host.decide(Decision::Drop, &state(&merged));
    assert_eq!(numbers(&merged), (1, 1, 1, "A".into()));
    assert_eq!(host.allowed(), "ABCD");
}

#[test]
fn permissions_that_are_no_object_lose_what_was_ours() {
    let host = Host::merged();
    let text = host.text();
    let mut value = host.value();
    value.set("permissions", Json::text(PRIVATE));
    host.write(json::write_kept(&value, 2));
    let merged = host.run();
    assert!(!merged.written);
    assert_eq!(waits(&merged).as_deref(), Some("no list"));
    assert_eq!(host.said("permissions"), format!("\"{PRIVATE}\""));
    assert_eq!(host.entry(), ("".into(), "AB".into()));
    host.write(&text);
    host.run();
    host.repository("A");
    assert_eq!(waits(&host.run()).as_deref(), Some("B"));
    assert_eq!(host.allowed(), "ABX");
}

// --- stopped, and what the next run makes of it -------------------------------------------

type Stop = (&'static str, Option<Stage>, usize);

/// Where a run can end: after each of its writes, and right before each. And what there is then:
/// the copy, the step in the record, the new settings.
const STOPS: [(Stop, [bool; 3]); 14] = [
    ((COPIES, None, 1), [false, false, false]),
    ((RECORD, Some(Stage::Made), 1), [true, false, false]),
    ((RECORD, Some(Stage::Written), 1), [true, false, false]),
    ((RECORD, Some(Stage::Looked), 1), [true, false, false]),
    ((RECORD, Some(Stage::Placed), 1), [true, true, false]),
    ((NAME, Some(Stage::Made), 1), [true, true, false]),
    ((NAME, Some(Stage::Written), 1), [true, true, false]),
    ((NAME, Some(Stage::Looked), 1), [true, true, false]),
    ((NAME, Some(Stage::Placed), 1), [true, true, true]),
    ((RECORD, Some(Stage::Made), 2), [true, true, true]),
    ((RECORD, Some(Stage::Looked), 2), [true, true, true]),
    ((RECORD, Some(Stage::Placed), 2), [true, false, true]),
    ((QUESTION, None, 1), [true, false, true]),
    ((QUESTION, Some(Stage::Placed), 1), [true, false, true]),
];

/// A run that ends there, and what it has left is what is said of that place.
fn stops_at(host: &Host, answer: Option<(Decision, &str)>, (stop, left): (Stop, [bool; 3])) {
    let (before, copies) = (
        host.text(),
        host.copies("").len() + host.copies("first-").len(),
    );
    host.stops(answer, stop);
    let has_step = host.own(RECORD).exists() && host.record().pending.is_some();
    let now = [
        host.copies("").len() + host.copies("first-").len() > copies,
        has_step,
        host.text() != before,
    ];
    assert_eq!(now, left, "{stop:?}");
    // (A run that is killed leaves its temporary file too, which `stops` does not.)
    let (name, stage, _) = stop;
    if matches!(stage, Some(Stage::Made | Stage::Written | Stage::Looked)) {
        let directory = if name == NAME {
            host.claude()
        } else {
            host.own("")
        };
        let file = directory.join(format!(".{name}.ws-0123456789abcdef"));
        std::fs::write(file, "{").unwrap();
    }
}

/// A host whose next run adds C, takes B out, and puts the theme right.
fn waiting() -> Host {
    let host = Host::merged();
    host.repository("AC");
    host.edit("ours ", "mine ");
    host
}

#[test]
fn stopped_between_any_two_writes() {
    let undisturbed = waiting();
    undisturbed.run();
    let expected = left(&undisturbed);
    assert_eq!(undisturbed.allowed(), "ACX");
    for (stop, there) in STOPS {
        let host = waiting();
        stops_at(&host, None, (stop, there));
        let merged = host.run();
        assert_eq!(left(&host), expected, "{stop:?}");
        assert!(waits(&merged).is_none(), "{stop:?}");
        // The copy of what was replaced is there, once.
        assert_eq!(host.copies("").len(), 1, "{stop:?}");
        // With an edit before the next run: the person's new rule stays, and so do the two that
        // were theirs; nothing of ours is forgotten or taken for theirs.
        let host = waiting();
        stops_at(&host, None, (stop, there));
        host.allow(&format!("{}N", host.allowed()));
        host.run();
        host.repository("AC");
        host.run();
        assert!(
            host.allowed().contains(['X']) && host.allowed().contains('N'),
            "{stop:?}"
        );
        assert!(!host.entry().0.contains(['A', 'X', 'N']), "{stop:?}");
        assert!(host.record().pending.is_none(), "{stop:?}");
        // B was ours, and to go. It has gone; but where a step was announced and the file is
        // neither what it began with nor what it was to write, nobody knows that any more: it
        // stays, and is asked about.
        let [_, has_step, is_done] = there;
        let is_asked = has_step && !is_done;
        assert_eq!(host.allowed().contains('B'), is_asked, "{stop:?}");
        assert_eq!(waits(&host.run()).as_deref(), is_asked.then_some("B"));
    }
    // The first run of all.
    let undisturbed = Host::new();
    undisturbed.person("A");
    undisturbed.run();
    for (stop, there) in STOPS {
        let host = Host::new();
        host.person("A");
        stops_at(&host, None, (stop, there));
        // (Without a record the next run finds only that there was one before it.)
        let is_recovery = !host.own(RECORD).exists();
        host.run();
        assert_eq!(left(&host), left(&undisturbed), "{stop:?}");
        assert_eq!(
            [host.copies("first-").len(), host.copies("recovery-").len()],
            [usize::from(there[0]), usize::from(is_recovery)],
            "{stop:?}"
        );
    }
}

/// A new file is put where there was none by a link, and then loses its first name. A run that is
/// killed between the two leaves both.
#[cfg(unix)]
#[test]
fn settings_with_two_names_are_gone_on_from() {
    let host = Host::new();
    host.stops(None, (NAME, Some(Stage::Placed), 1));
    let first = host.claude().join(".settings.json.ws-0123456789abcdef");
    std::fs::hard_link(host.settings(), &first).unwrap();
    let text = host.text();
    let merged = host.run();
    // (The first name is told, and nothing else.)
    assert!(
        !merged.written
            && matches!(&merged.notes[..], [note] if note.contains(".settings.json.ws-0123456789abcdef")),
        "{:?}",
        merged.notes
    );
    assert!(host.record().pending.is_none());
    assert_eq!(host.entry(), ("AB".into(), "AB".into()));
    // What replaces it later has one name, and the other keeps what it was.
    host.repository("ABC");
    assert!(host.run().written);
    assert_eq!(host.allowed(), "ABC");
    assert_eq!(std::fs::read_to_string(first).unwrap(), text);
}

/// One that was stopped before the settings were written is asked for again with the same state;
/// one that was stopped after them is carried out, and is not.
#[test]
fn a_decision_that_was_stopped() {
    for (stop, there) in STOPS {
        for decision in [Decision::Keep, Decision::Drop] {
            let (host, about) = asked();
            // (Keeping changes nothing in the file: something else has to be replaced.)
            host.edit("ours ", "mine ");
            stops_at(&host, Some((decision, &about)), (stop, there));
            let merged = host.run();
            let is_done = there[2];
            assert_eq!(waits(&merged).is_none(), is_done, "{stop:?}");
            if !is_done {
                assert_eq!(state(&merged), about, "{stop:?}");
                assert_eq!(host.decide(decision, &about).applied, Some(true));
            }
            let expected = if decision == Decision::Keep {
                "ABX"
            } else {
                "AB"
            };
            assert_eq!(host.allowed(), expected, "{stop:?}");
            assert!(waits(&host.run()).is_none());
        }
    }
}

/// The temporary files of runs that were killed: only in the private directory, only by the
/// exact form of the name, and only beside the file that they were to become.
#[test]
fn what_a_stopped_run_left_is_cleared() {
    let host = Host::merged();
    let gone = [
        ".permissions.json.ws-0123456789abcdef",
        ".question.json.ws-fedcba9876543210",
    ];
    let stay = [
        ".permissions.json.ws-0123456789abcde",
        ".permissions.json.ws-0123456789abcdef0",
        // (On Windows two names that differ only in the case of a letter are one.)
        ".permissions.json.ws-1123456789ABCDEF",
        "permissions.json.ws-0123456789abcdef",
        ".other.json.ws-0123456789abcdef",
        ".permissions.json.ws-tmp-1",
    ];
    for name in gone.iter().chain(&stay) {
        std::fs::write(host.own(name), "x").unwrap();
    }
    let directory = ".permissions.json.ws-aaaaaaaaaaaaaaaa";
    std::fs::create_dir(host.own(directory)).unwrap();
    std::fs::write(
        host.claude().join(".settings.json.ws-0123456789abcdef"),
        "x",
    )
    .unwrap();
    let seen = Cell::new(0);
    let steps = other(|name, _| seen.set(seen.get() + usize::from(gone.contains(&name))));
    let merged = host
        .run_with(None, &steps)
        .unwrap_or_else(|why| panic!("{why}"));
    // (What stays beside the settings is told, and nothing else.)
    assert!(
        matches!(&merged.notes[..], [note] if note.contains(".settings.json.ws-0123456789abcdef")),
        "{:?}",
        merged.notes
    );
    assert_eq!(seen.get(), 2);
    for name in gone {
        assert!(!host.own(name).exists(), "{name}");
    }
    for name in stay {
        assert!(host.own(name).exists(), "{name}");
    }
    assert!(host.own(directory).is_dir());
    assert!(
        host.claude()
            .join(".settings.json.ws-0123456789abcdef")
            .exists()
    );
    // One that cannot go is named.
    #[cfg(unix)]
    if !is_root() {
        std::fs::write(host.own(gone[0]), "x").unwrap();
        let steps = other(|name, _| {
            let is_it = name == gone[0];
            set_mode(&host.own(""), if is_it { 0o500 } else { 0o700 });
        });
        let merged = host.run_with(None, &steps);
        let notes = merged.unwrap_or_else(|why| panic!("{why}")).notes;
        assert!(notes.join("\n").contains(gone[0]), "{notes:?}");
        std::fs::remove_file(host.own(gone[0])).unwrap();
    }
    // Where the file itself is not there, it may be the only one. It stays for that run, which
    // writes a new record; and what is in it stays when the next one clears it.
    let record = std::fs::read(host.own(RECORD)).unwrap();
    std::fs::rename(host.own(RECORD), host.own(gone[0])).unwrap();
    host.run();
    assert!(host.own(gone[0]).exists());
    host.run();
    assert!(!host.own(gone[0]).exists());
    let copies = host.copies("record-");
    assert_eq!(copies.len(), 1);
    assert_eq!(host.copy(&copies[0]), record);
}

/// A record that a stopped run left under its temporary name, beside one that cannot be used: it
/// may be the good one. It is kept before anything goes, and nothing is taken from it: what the
/// run goes by is that there is no record.
#[test]
fn a_record_beside_a_damaged_one_is_kept_and_not_gone_by() {
    const LEFT: &str = ".permissions.json.ws-0123456789abcdef";
    const ASKED: &str = ".question.json.ws-0123456789abcdef";
    for damaged in ["{", "", r#"{"version":2}"#] {
        let host = waiting();
        let good = std::fs::read(host.own(RECORD)).unwrap();
        std::fs::rename(host.own(RECORD), host.own(LEFT)).unwrap();
        std::fs::write(host.own(RECORD), damaged).unwrap();
        std::fs::write(host.own(ASKED), "{").unwrap();
        let is_kept = |host: &Host| {
            let copies = host.copies("record-");
            copies.iter().any(|name| host.copy(name) == good)
        };
        // Whatever is removed first, and wherever the run is stopped.
        let seen = Cell::new(0);
        let steps = other(|name, stage| {
            if stage.is_none() && [LEFT, ASKED].contains(&name) {
                seen.set(seen.get() + 1);
                assert!(is_kept(&host), "{name} goes first");
            }
        });
        let merged = host.run_with(None, &steps);
        let merged = merged.unwrap_or_else(|why| panic!("{why}"));
        assert!(matches!(merged.began, Began::Recovered(_)));
        assert!(is_kept(&host) && seen.get() > 0, "{damaged}");
        // By the good one B would have gone. Without a record it is asked about.
        assert_eq!(waits(&merged).as_deref(), Some("BX"), "{damaged}");
        // That there was one, and where the copy of it is, is told once.
        let copies = host.copies("record-");
        let good_one = copies.iter().find(|name| host.copy(name) == good).unwrap();
        let told = merged.notes.iter().filter(|note| note.contains(good_one));
        assert_eq!(told.count(), 1, "{damaged}: {:?}", merged.notes);
        // The damaged one is kept too, and the next run clears what was left.
        let kept = host.copies("record-");
        assert_eq!(kept.len(), 2, "{damaged}");
        assert!(
            kept.iter()
                .any(|name| host.copy(name) == damaged.as_bytes())
        );
        assert_eq!(host.run().began, Began::Recorded);
        assert!(!host.own(LEFT).exists());
        assert_eq!(host.copies("record-"), kept);
    }
    // An adoption writes nothing without a record to go by, and removes nothing either.
    let host = waiting();
    std::fs::rename(host.own(RECORD), host.own(LEFT)).unwrap();
    std::fs::write(host.own(RECORD), "{").unwrap();
    let before = std::fs::read(host.own(LEFT)).unwrap();
    let adoption = Some((Decision::Adopt, "00000000"));
    let merged = host.run_with(adoption, &Alone);
    let merged = merged.unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(merged.applied, Some(false));
    assert!(std::fs::read(host.own(LEFT)).unwrap() == before);
    assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), b"{");
}

/// Something else has the private directory's name: it is not touched or followed, and nothing is
/// done to the settings.
#[test]
fn a_private_directory_that_is_none_ends_the_run() {
    let make: Vec<(&str, Does)> = vec![
        ("a file", |host| {
            std::fs::write(host.own("").components().as_path(), "x").unwrap();
        }),
        #[cfg(unix)]
        ("a link", |host| {
            std::fs::create_dir(host.at("elsewhere")).unwrap();
            let link = host.places.state.join("claude-settings");
            std::os::unix::fs::symlink(host.at("elsewhere"), link).unwrap();
        }),
    ];
    for (case, make) in make {
        let host = Host::new();
        host.person("A");
        std::fs::create_dir(&host.places.state).unwrap();
        make(&host);
        let before = host.tree();
        let failure = host.refused();
        assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
        let said = failure.to_string();
        let why = if case == "a file" {
            "is not a directory"
        } else {
            "is a link"
        };
        assert!(said.contains(&format!("claude-settings {why}")), "{said}");
        assert_eq!(host.tree(), before, "{case}");
    }
}

/// The file system took the old name away and then failed: the message says where the settings
/// are, and never that they are as they were.
#[cfg(unix)]
#[test]
fn a_step_that_took_the_settings_away_says_where_they_are() {
    if is_root() {
        return;
    }
    let host = Host::merged();
    host.edit("ours ", "mine ");
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Looked)) {
            std::fs::remove_file(host.settings()).unwrap();
            set_mode(&host.claude(), 0o500);
        }
    });
    let failure = host.run_with(None, &steps).err().unwrap();
    set_mode(&host.claude(), 0o700);
    let Fate::Gone(Some(file)) = &failure.settings else {
        panic!("{failure}")
    };
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .contains(&format!("\"MINE\": \"{PRIVATE}\""))
    );
    let said = failure.to_string();
    // (That file is what the merge made of them: what it replaced is in the copy alone.)
    let is_new = format!("What they were to become is in {}", file.display());
    assert!(said.contains(&is_new), "{said}");
    let copy = failure.copy.as_deref().unwrap();
    let is_told = format!("A copy of what they were was made: {}", copy.display());
    assert!(said.contains(&is_told), "{said}");
    // (Its command replaces nothing that has come to that name since.)
    assert!(said.contains("`mv -n '"), "{said}");
    assert!(!said.contains("as they were"), "{said}");
    assert!(std::fs::read_to_string(copy).unwrap().contains("mine "));
    // The next run makes them anew, and names the file too.
    let merged = host.run();
    let name = file.file_name().unwrap().to_str().unwrap();
    assert!(
        merged.notes.iter().any(|note| note.contains(name)),
        "{:?}",
        merged.notes
    );
    assert!(file.exists() && host.said("env.MINE").is_empty());
}

/// The same happens to the record. The new one, under its temporary name, is then the only one
/// that says which rules are ours. It is named, and what is in it is kept until a person has
/// looked, also when a later run removes the file.
#[cfg(unix)]
#[test]
fn a_record_that_was_taken_away_is_kept_and_named() {
    if is_root() {
        return;
    }
    // At the write of the pending step (the run starts over), and at the last one.
    for nth in [1, 2] {
        let host = waiting();
        let (times, is_shut) = (Cell::new(0), Cell::new(false));
        let steps = other(|name, stage| {
            if is_shut.take() {
                set_mode(&host.own(""), 0o700);
            }
            if (name, stage) != (RECORD, Some(Stage::Looked)) {
                return;
            }
            times.set(times.get() + 1);
            if times.get() == nth {
                std::fs::remove_file(host.own(RECORD)).unwrap();
                set_mode(&host.own(""), 0o500);
                is_shut.set(true);
            }
        });
        let merged = host.run_with(None, &steps);
        set_mode(&host.own(""), 0o700);
        let merged = merged.unwrap_or_else(|why| panic!("{why}"));
        assert!(merged.written && times.get() >= nth, "{nth}");
        let mut found = BTreeMap::new();
        see(&host.own(""), &mut found);
        let left: Vec<_> = found
            .keys()
            .filter(|name| name.contains("/.permissions.json.ws-"))
            .collect();
        assert_eq!(left.len(), 1, "{nth}: {left:?}");
        let only = std::fs::read(left[0]).unwrap();
        let notes = merged.notes.join("\n");
        assert!(notes.contains(left[0].as_str()), "{nth}: {notes}");
        assert!(!notes.contains("left as it is"), "{nth}: {notes}");
        // The next two runs end with a record, and without that file.
        host.run();
        host.run();
        assert!(!std::path::Path::new(left[0]).exists(), "{nth}");
        let copies = host.copies("record-");
        assert_eq!(copies.len(), 1, "{nth}");
        assert_eq!(host.copy(&copies[0]), only, "{nth}");
    }
}

/// Another program takes the new settings away, or puts its own there, right after the step.
/// That is not undone: its file stays, the message claims nothing, and the step stays in the
/// record for the next run (`what_was_overwritten_is_gone_on_from`).
#[test]
fn what_became_of_the_settings_is_said() {
    type Is = fn(&Fate) -> bool;
    let cases: [(&str, Does, Is); 2] = [
        (
            "removed",
            |host| std::fs::remove_file(host.settings()).unwrap(),
            |fate| matches!(fate, Fate::Gone(None)),
        ),
        (
            "replaced",
            |host| host.person("Z"),
            |fate| matches!(fate, Fate::Unknown),
        ),
    ];
    for (case, does, is) in cases {
        let host = Host::merged();
        host.edit("ours ", "mine ");
        let before = host.text();
        let (mut times, mut theirs) = (0, None);
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(Stage::Placed)) {
                // (Ours was in its place.)
                assert!(host.said("theme").contains("ours"));
                does(&host);
                times += 1;
                theirs = std::fs::read(host.settings()).ok();
            }
            // Nothing more is done to the settings, and nothing to the record.
            assert!(
                times == 0 || stage == Some(Stage::Placed),
                "{name} {stage:?}"
            );
        });
        let failure = host.run_with(None, &steps).err().expect(case);
        assert!(is(&failure.settings), "{case}: {failure}");
        assert_eq!((times, std::fs::read(host.settings()).ok()), (1, theirs));
        assert!(host.record().pending.is_some());
        let said = failure.to_string();
        let copy = failure.copy.as_deref().unwrap();
        assert!(is_same(copy, &host.own(COPIES).join(&host.copies("")[0])));
        assert!(said.contains(copy.to_str().unwrap()), "{said}");
        for claim in ["as they were", "were put in their place", "not updated"] {
            assert!(!said.contains(claim), "{said}");
        }
        assert_eq!(std::fs::read(copy).unwrap(), before.as_bytes());
    }
}

/// The same where only the mode was corrected: there is no copy that could be named. The file is
/// another one then, or gone, or the directory that it is in is another one.
#[cfg(unix)]
#[test]
fn what_is_overwritten_after_its_mode_is_not_told_as_it_was() {
    let cases: [(Does, Fate); 3] = [
        (|host| host.person("Z"), Fate::Unknown),
        (
            |host| std::fs::remove_file(host.settings()).unwrap(),
            Fate::Gone(None),
        ),
        (
            |host| {
                std::fs::rename(host.claude(), host.at("away")).unwrap();
                host.person("Z");
            },
            Fate::Unknown,
        ),
    ];
    for (does, fate) in cases {
        let host = Host::merged();
        set_mode(&host.settings(), 0o644);
        let (record, times) = (std::fs::read(host.own(RECORD)).unwrap(), Cell::new(0));
        let steps = other(|name, stage| {
            assert!(times.get() == 0, "{name} {stage:?}");
            if (name, stage) == (NAME, Some(Stage::Placed)) {
                assert_eq!(mode(&host.settings()), 0o600);
                does(&host);
                times.set(1);
            }
        });
        let failure = host.run_with(None, &steps).err().unwrap();
        assert_eq!((times.get(), &failure.settings), (1, &fate), "{failure}");
        let is_moved = host.at("away").exists();
        let is_so = matches!(failure.why, Why::DirectoryReplaced);
        assert_eq!(is_so, is_moved, "{failure}");
        assert!(failure.copy.is_none());
        // (Nor is its mode told, which is not that of what is there.)
        let said = format!("{failure} {}", failure.notes.join(" "));
        for claim in ["as they were", "in their place", "not updated", "mode"] {
            assert!(!said.contains(claim), "{said}");
        }
        assert_eq!(host.settings().exists(), fate == Fate::Unknown);
        assert!(fate != Fate::Unknown || host.allowed() == "Z");
        assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), record);
    }
}

/// The next run after that: what the other program put there stays, whatever it went on from,
/// and what cannot be known to be ours is asked about, not taken out.
#[test]
fn what_was_overwritten_is_gone_on_from() {
    // B is ours, and to go; C is to come. X is the person's, and N is what the other one adds.
    for (case, theirs, asked, now) in [
        ("their own file", "N", None, "ACN"),
        ("what was there before us", "ABXN", Some("B"), "ABXN"),
        ("what we had just written", "ACXN", None, "ACXN"),
    ] {
        let host = waiting();
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(Stage::Placed)) {
                assert_eq!(host.allowed(), "ACX");
                host.person(theirs);
            }
        });
        let failure = host.run_with(None, &steps).err().expect(case);
        assert_eq!(failure.settings, Fate::Unknown, "{case}: {failure}");
        assert_eq!(host.allowed(), theirs, "{case}");
        let merged = host.run();
        assert_eq!(waits(&merged).as_deref(), asked, "{case}");
        assert_eq!(host.allowed(), now, "{case}");
        // What was theirs is not ours from now on.
        assert!(
            !host.entry().0.contains(['X', 'N']),
            "{case}: {:?}",
            host.entry()
        );
        assert!(host.record().pending.is_none(), "{case}");
        assert!(host.is_guarded() && host.said("theme").contains("ours"));
    }
}

// --- the record that cannot be written, or is another -------------------------------------

#[test]
fn a_record_that_cannot_be_written_stops_the_run() {
    let has_changes = waiting();
    // Also where only the record would have changed.
    let has_none = Host::merged();
    has_none.repository("ABX");
    has_none.run();
    for host in [has_changes, has_none] {
        let before = host.text();
        std::fs::remove_file(host.own(RECORD)).unwrap();
        std::fs::create_dir(host.own(RECORD)).unwrap();
        let steps = other(|name, _| assert_ne!(name, NAME, "it went on to the settings"));
        let failure = host.run_with(None, &steps).err().unwrap();
        assert_eq!(failure.settings, Fate::AsTheyWere);
        assert!(failure.to_string().contains(RECORD), "{failure}");
        assert_eq!(host.text(), before);
        // (It came as far as that: the copy, which is made before the record, is there.)
        assert_eq!(host.copies("recovery-").len(), 1);
    }
}

/// The step in the record is there, and then the settings cannot be written. (Unix: their
/// directory is shut. Windows: another program has them open and lets nobody put others there,
/// for longer than is waited.) The record says again what counted, and no step.
#[test]
fn a_run_that_cannot_write_puts_the_record_back() {
    #[cfg(unix)]
    if is_root() {
        return;
    }
    let host = waiting();
    let (before, counted) = (host.text(), left(&host));
    let mut held = None;
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Made)) {
            assert!(held.is_none() && host.record().pending.is_some());
            let mut open = std::fs::OpenOptions::new();
            open.read(true);
            #[cfg(unix)]
            set_mode(&host.claude(), 0o500);
            #[cfg(windows)]
            std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 1); // to read, no more
            held = Some(open.open(host.settings()).unwrap());
        }
    });
    let failure = host.run_with(None, &steps).err().unwrap();
    #[cfg(unix)]
    set_mode(&host.claude(), 0o700);
    assert!(held.take().is_some(), "it did not come to the settings");
    assert!(matches!(failure.why, Why::Other(_)), "{failure}");
    assert_eq!(
        (&failure.settings, host.text()),
        (&Fate::AsTheyWere, before)
    );
    // The new file cannot be removed there either: it is there, and it is named.
    #[cfg(unix)]
    {
        let names = std::fs::read_dir(host.claude()).unwrap();
        let mut names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let new = names.find(|name| name.starts_with(".settings.json.ws-"));
        let new = new.expect("it was removed");
        let is_told = |note: &String| note.contains(&new) && note.contains("was not removed");
        assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
    }
    assert_eq!(left(&host), counted);
    assert!(host.record().pending.is_none());
    let is_told = |note: &String| note.contains("may not have been taken back");
    assert!(!failure.notes.iter().any(is_told), "{:?}", failure.notes);
    host.run();
    assert_eq!(host.allowed(), "ACX");
}

/// The settings cannot be written, and then the record cannot be put back either: it is told that
/// it still says what was about to be done. The next run sees by the settings that it was not.
#[cfg(unix)]
#[test]
fn a_record_that_cannot_be_put_back_is_told() {
    type Prevents = fn(&Host);
    let cases: [(&str, Prevents); 3] = [
        ("shut", |host| set_mode(&host.own(""), 0o500)),
        ("lock", |host| std::fs::remove_file(host.lock()).unwrap()),
        ("theirs", |host| {
            // (Another file with the same in it, right before it is put back.)
            let bytes = std::fs::read(host.own(RECORD)).unwrap();
            std::fs::write(host.at("aside"), bytes).unwrap();
            std::fs::rename(host.at("aside"), host.own(RECORD)).unwrap();
        }),
    ];
    for (case, prevents) in cases {
        if is_root() {
            return;
        }
        let host = waiting();
        let before = host.text();
        let (is_shut, times) = (Cell::new(false), Cell::new(0));
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(Stage::Looked)) && !is_shut.replace(true) {
                set_mode(&host.claude(), 0o500);
                if case != "theirs" {
                    prevents(&host);
                }
            }
            if (name, stage) == (RECORD, Some(Stage::Made)) {
                times.set(times.get() + 1);
                if case == "theirs" && times.get() == 2 {
                    prevents(&host);
                }
            }
        });
        let failure = host.run_with(None, &steps).err().expect(case);
        for path in [host.claude(), host.own("")] {
            set_mode(&path, 0o700);
        }
        assert!(is_shut.get(), "{case}: it did not come to the settings");
        assert_eq!(
            (&failure.settings, host.text()),
            (&Fate::AsTheyWere, before),
            "{case}"
        );
        assert!(host.record().pending.is_some(), "{case}");
        let is_told = |note: &&String| note.contains("may not have been taken back");
        let told = failure.notes.iter().filter(is_told).count();
        assert_eq!(told, 1, "{case}: {:?}", failure.notes);
        host.run();
        assert_eq!(host.allowed(), "ACX", "{case}");
    }
}

/// The step is in the record, and the settings are others by then, so the run begins again. The
/// record is another program's work by that time, and what the run does next fails before it
/// writes a record again. A step that is still in there is told, once. The record stays as that
/// program has left it: it is not replaced to take the step back.
#[test]
fn a_step_in_a_record_that_another_program_changed_is_told() {
    for (case, is_told) in [("read-only", true), ("put back", false), ("gone", false)] {
        let host = waiting();
        let first = std::fs::read(host.own(RECORD)).unwrap();
        let shut = |is_shut| {
            let mut permissions = std::fs::metadata(host.own(RECORD)).unwrap().permissions();
            permissions.set_readonly(is_shut);
            std::fs::set_permissions(host.own(RECORD), permissions).unwrap();
        };
        let there = || {
            let meta = std::fs::metadata(host.own(RECORD)).ok()?;
            let bytes = std::fs::read(host.own(RECORD)).unwrap();
            Some((
                bytes,
                meta.modified().unwrap(),
                meta.permissions().readonly(),
            ))
        };
        let (left, times) = (Cell::new(None), Cell::new(0));
        let steps = other(|name, stage| {
            if (name, stage) != (NAME, Some(Stage::Made)) {
                return;
            }
            times.set(times.get() + 1);
            assert!(host.record().pending.is_some(), "{case}");
            match case {
                "read-only" => shut(true),
                "gone" => std::fs::remove_file(host.own(RECORD)).unwrap(),
                _ => {
                    std::fs::write(host.at("aside"), &first).unwrap();
                    std::fs::rename(host.at("aside"), host.own(RECORD)).unwrap();
                }
            }
            left.set(Some(there()));
            // The settings are others, and no copy can be made of those.
            host.edit("mine ", "another ");
            std::fs::rename(host.own(COPIES), host.at("away")).unwrap();
            std::fs::write(host.own(COPIES), "").unwrap();
        });
        let failure = host.run_with(None, &steps).err().expect(case);
        assert_eq!(times.get(), 1, "{case}");
        assert!(failure.to_string().contains(COPIES), "{case}: {failure}");
        assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
        assert!(host.text().contains("another "), "{case}");
        assert!(Some(there()) == left.take(), "{case}: the record is not");
        let tells = |note: &&String| note.contains("may still say");
        let told: Vec<_> = failure.notes.iter().filter(tells).collect();
        assert_eq!(told.len(), usize::from(is_told), "{case}: {told:?}");
        for note in told {
            assert!(note.contains("another program has changed it"), "{note}");
        }
        // What was in the way is gone: the next run comes to its end, and does what this did not.
        std::fs::remove_file(host.own(COPIES)).unwrap();
        std::fs::rename(host.at("away"), host.own(COPIES)).unwrap();
        if case == "read-only" {
            shut(false);
        }
        let next = host.run();
        assert!(host.record().pending.is_none(), "{case}");
        assert!(host.text().contains("ours "), "{case}");
        // (With the step, or without the record, it cannot be told whose B is: that is asked, and
        // no rule goes. It is why the step is told of.)
        let asks = case != "put back";
        assert_eq!(waits(&next).is_some(), asks, "{case}");
        let expected = if asks { "ABX" } else { "ACX" };
        assert_eq!(host.allowed(), expected, "{case}");
    }
}

/// The settings are replaced, and their file system says that they are not: they are there under
/// both names (as after a replacement that an NFS server made and did not answer for).
#[cfg(unix)]
#[test]
fn a_step_that_was_made_and_failed_is_told_as_made() {
    if is_root() {
        return;
    }
    let host = waiting();
    let before = host.text();
    let new = RefCell::new(String::new());
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Looked)) {
            let names = std::fs::read_dir(host.claude()).unwrap();
            let mut names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
            let made = names.find(|name| name.starts_with(".settings.json.ws-"));
            *new.borrow_mut() = made.unwrap();
            std::fs::remove_file(host.settings()).unwrap();
            std::fs::hard_link(host.claude().join(&*new.borrow()), host.settings()).unwrap();
            set_mode(&host.claude(), 0o500);
        }
    });
    let failure = host.run_with(None, &steps).err().unwrap();
    set_mode(&host.claude(), 0o700);
    assert_eq!(failure.settings, Fate::Replaced, "{failure}");
    assert_eq!(host.allowed(), "ACX");
    let copy = failure.copy.as_deref().expect("no copy is named");
    assert_eq!(std::fs::read(copy).unwrap(), before.as_bytes());
    let said = failure.to_string();
    for part in ["were put in their place", copy.to_str().unwrap()] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(
        !said.contains("as they were") && !said.contains("not updated"),
        "{said}"
    );
    let new = new.into_inner();
    assert!(
        failure.notes.iter().any(|note| note.contains(&new)),
        "{:?}",
        failure.notes
    );
    // The step stays for the next run, which sees that it was made.
    assert!(host.record().pending.is_some());
    let merged = host.run();
    assert!(!merged.written && host.record().pending.is_none());
    assert_eq!(host.entry(), ("C".into(), "ABC".into()));
}

/// The settings are replaced, and the record cannot be finished: its directory is shut. That is
/// no failure of the merge, and the next run does it.
#[cfg(unix)]
#[test]
fn a_record_that_cannot_be_finished_is_finished_by_the_next_run() {
    if is_root() {
        return;
    }
    // An ordinary run, and one that carries out a decision, which is in the step.
    for decision in [None, Some(Decision::Keep), Some(Decision::Drop)] {
        let make = || match decision {
            None => (waiting(), None),
            Some(decision) => {
                let (host, about) = asked();
                host.edit("ours ", "mine ");
                (host, Some((decision, about)))
            }
        };
        let (undisturbed, made) = make();
        let answered = made.as_ref().map(|(what, about)| (*what, &about[..]));
        let ended = undisturbed.run_with(answered, &Alone);
        ended.unwrap_or_else(|why| panic!("{why}"));
        let (host, made) = make();
        let times = Cell::new(0);
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(Stage::Looked)) {
                times.set(times.get() + 1);
                if times.get() == 2 {
                    set_mode(&host.own(""), 0o500);
                }
            }
        });
        let answered = made.as_ref().map(|(what, about)| (*what, &about[..]));
        let ended = host.run_with(answered, &steps);
        set_mode(&host.own(""), 0o700);
        let merged = ended.unwrap_or_else(|why| panic!("{why}"));
        assert_eq!((times.get(), merged.written), (2, true));
        assert_eq!(merged.applied, decision.map(|_| true));
        assert!(merged.state.is_some());
        let is_told = |note: &String| {
            note.contains("was not finished (") && note.contains("the next merge does that")
        };
        assert!(merged.notes.iter().any(is_told), "{:?}", merged.notes);
        assert!(host.record().pending.is_some());
        let next = host.run();
        assert!(!next.written && waits(&next).is_none());
        assert_eq!(next.state, merged.state);
        assert_eq!(left(&host), left(&undisturbed));
    }
}

/// The record is put in its place, and its file system says that it is not: it is there, and it
/// is said that it may not last. Nothing is claimed that is not so, and the next run is right.
#[cfg(unix)]
#[test]
fn a_record_that_may_not_last_is_told() {
    if is_root() {
        return;
    }
    let undisturbed = waiting();
    undisturbed.run();
    // The record with the step; the finished one; and an adoption's.
    for (case, nth) in [("step", 1), ("finished", 2), ("adoption", 1)] {
        let (host, answer) = match case {
            "adoption" => {
                let (host, about) = asked();
                (host, Some(about))
            }
            _ => (waiting(), None),
        };
        let before = host.text();
        let times = Cell::new(0);
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(Stage::Looked)) {
                times.set(times.get() + 1);
                if times.get() == nth {
                    let names = std::fs::read_dir(host.own("")).unwrap();
                    let mut names = names.map(|entry| entry.unwrap().file_name());
                    let is_new = |name: &std::ffi::OsString| {
                        name.to_str().unwrap().starts_with(".permissions.json.ws-")
                    };
                    let new = names.find(is_new).unwrap();
                    std::fs::remove_file(host.own(RECORD)).unwrap();
                    std::fs::hard_link(host.own("").join(new), host.own(RECORD)).unwrap();
                    set_mode(&host.own(""), 0o500);
                }
            }
        });
        let answer = answer.as_ref().map(|about| (Decision::Adopt, &about[..]));
        let ended = host.run_with(answer, &steps);
        set_mode(&host.own(""), 0o700);
        assert_eq!(times.get(), nth, "{case}");
        let said = match &ended {
            Err(failure) => {
                assert_ne!(case, "finished");
                assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
                assert_eq!(host.text(), before, "{case}");
                failure.to_string()
            }
            Ok(merged) => {
                assert!(case == "finished" && merged.written, "{case}");
                merged.notes.join("\n")
            }
        };
        assert!(
            said.contains("it is written, but may not last"),
            "{case}: {said}"
        );
        // (The step is in the record, and that could not be taken back there.)
        let is_told = |failure: &Failure| {
            let notes = failure.notes.join("\n");
            notes.contains("may still say") && notes.contains("may not have been taken back")
        };
        assert_eq!(ended.as_ref().is_err_and(is_told), case == "step", "{said}");
        if case == "adoption" {
            assert_eq!(host.entry().0, "AB");
            continue;
        }
        assert_eq!(host.record().pending.is_some(), case == "step");
        host.run();
        assert_eq!(left(&host), left(&undisturbed), "{case}");
    }
}

/// The settings are replaced and the finished record is in its place, and then that cannot be
/// looked at, or its whole directory cannot. It may be finished, and is; so it is not said that it
/// was not. What each of the two looks met is said.
#[cfg(unix)]
#[test]
fn a_finished_record_that_nobody_can_see_may_not_be_finished() {
    if is_root() {
        return;
    }
    let undisturbed = waiting();
    undisturbed.run();
    for (name, mode, looks) in [(RECORD, 0o600, 1), ("", 0o700, 2)] {
        let (host, times) = (waiting(), Cell::new(0));
        let steps = other(|file, stage| {
            if (file, stage) == (RECORD, Some(Stage::Placed)) {
                times.set(times.get() + 1);
                if times.get() == 2 {
                    set_mode(&host.own(name), 0);
                }
            }
        });
        let ended = host.run_with(None, &steps);
        set_mode(&host.own(name), mode);
        let merged = ended.unwrap_or_else(|why| panic!("{name:?}: {why}"));
        assert_eq!((times.get(), merged.written), (2, true), "{name:?}");
        let told: Vec<_> = merged
            .notes
            .iter()
            .filter(|note| note.contains("finished ("))
            .collect();
        let [note] = told[..] else {
            panic!("{name:?}: {:?}", merged.notes);
        };
        assert!(note.contains("may not be finished"), "{name:?}: {note}");
        let denied = format!("os error {}", libc::EACCES);
        assert_eq!(note.matches(&denied).count(), looks, "{name:?}: {note}");
        assert_eq!(note.contains("may have been written"), looks == 2, "{note}");
        assert!(host.record().pending.is_none(), "{name:?}");
        assert!(!host.run().written);
        assert_eq!(left(&host), left(&undisturbed), "{name:?}");
    }
}

/// The finished record gives way at once to the one from before, which has this merge's step in
/// it. It is told as what it is, and not as another program's record: the next run finishes it.
#[cfg(unix)]
#[test]
fn a_record_that_still_has_the_step_is_told_as_that() {
    let undisturbed = waiting();
    undisturbed.run();
    let (host, times) = (waiting(), Cell::new(0));
    let aside = host.at("aside");
    let steps = other(|file, stage| match (file, stage) {
        (RECORD, Some(Stage::Looked)) => {
            times.set(times.get() + 1);
            if times.get() == 2 {
                std::fs::hard_link(host.own(RECORD), &aside).unwrap();
            }
        }
        (RECORD, Some(Stage::Placed)) if times.get() == 2 => {
            std::fs::rename(&aside, host.own(RECORD)).unwrap();
        }
        _ => {}
    });
    let ended = host.run_with(None, &steps);
    let merged = ended.unwrap_or_else(|why| panic!("{why}"));
    assert!(merged.written && host.record().pending.is_some());
    let notes = merged.notes.join("\n");
    assert!(
        notes.contains("was not finished (") && notes.contains("the one from before"),
        "{notes}"
    );
    assert!(!notes.contains("not the one that this merge"), "{notes}");
    assert!(!host.run().written);
    assert_eq!(left(&host), left(&undisturbed));
}

/// The step is in the record, and after that nobody can see what the record's name leads to: its
/// directory is shut altogether. The settings are not replaced, and it is told that the record may
/// say so.
#[cfg(unix)]
#[test]
fn a_step_that_may_have_been_written_is_told() {
    if is_root() {
        return;
    }
    let host = waiting();
    let (before, is_shut) = (host.text(), Cell::new(false));
    let steps = other(|name, stage| {
        if (name, stage) == (RECORD, Some(Stage::Placed)) && !is_shut.replace(true) {
            set_mode(&host.own(""), 0);
        }
    });
    let failure = host.run_with(None, &steps).err().expect("it was merged");
    set_mode(&host.own(""), 0o700);
    assert!(is_shut.get(), "it did not come to that");
    assert_eq!(
        (&failure.settings, host.text()),
        (&Fate::AsTheyWere, before)
    );
    assert!(host.record().pending.is_some());
    let is_told = |note: &String| note.contains("may still say");
    assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
    host.run();
    assert_eq!(host.allowed(), "ACX");
}

/// The same, however the run goes on from there. It ends today. If it starts over, as it once did,
/// it finds the directory open again, and fails before it writes a record: then the step of the
/// first time is still in there, and is to be told as well. (Those are the second and third arm.)
#[cfg(unix)]
#[test]
fn a_step_of_an_attempt_before_is_told() {
    if is_root() {
        return;
    }
    let host = waiting();
    let (came, aside) = (Cell::new(0), host.at("aside"));
    let steps = other(|name, stage| {
        let is_copy = name.starts_with(|first: char| first.is_ascii_digit());
        match came.get() {
            0 if (name, stage) == (RECORD, Some(Stage::Placed)) => {
                came.set(1);
                set_mode(&host.own(""), 0);
                std::fs::rename(host.settings(), &aside).unwrap();
            }
            1 if name == PAUSE => {
                came.set(2);
                set_mode(&host.own(""), 0o700);
                std::fs::rename(&aside, host.settings()).unwrap();
                host.edit("mine ", "mine at last ");
            }
            2 if is_copy => {
                came.set(3);
                set_mode(&host.own("copies"), 0);
            }
            _ => {}
        }
    });
    let failure = host.run_with(None, &steps).err().expect("it was merged");
    set_mode(&host.own(""), 0o700);
    set_mode(&host.own("copies"), 0o700);
    assert!(came.get() > 0, "it did not come to that");
    if came.get() == 1 {
        std::fs::rename(&aside, host.settings()).unwrap();
    }
    assert_eq!(failure.settings, Fate::AsTheyWere);
    assert!(host.record().pending.is_some());
    let is_told = |note: &String| note.contains("may still say");
    assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
    host.run();
    assert_eq!(host.allowed(), "ACX");
}

/// The step is in the record, and the record cannot be read right after that. The settings are not
/// replaced, and it is told that the record may still say so.
#[cfg(unix)]
#[test]
fn a_step_that_cannot_be_looked_at_is_told() {
    if is_root() {
        return;
    }
    let host = waiting();
    let (before, is_shut) = (host.text(), Cell::new(false));
    let steps = other(|name, stage| {
        if (name, stage) == (RECORD, Some(Stage::Placed)) && !is_shut.replace(true) {
            set_mode(&host.own(RECORD), 0);
        }
    });
    let failure = host.run_with(None, &steps).err().expect("it was merged");
    set_mode(&host.own(RECORD), 0o600);
    assert!(is_shut.get(), "it did not come to that");
    assert_eq!(
        (&failure.settings, host.text()),
        (&Fate::AsTheyWere, before)
    );
    assert!(failure.to_string().contains("the record is written, but"));
    assert!(host.record().pending.is_some());
    let is_told = |note: &String| note.contains("may still say");
    assert!(failure.notes.iter().any(is_told), "{:?}", failure.notes);
    host.run();
    assert_eq!(host.allowed(), "ACX");
}

/// The same, but something else has the record's name.
#[test]
fn a_record_that_is_gone_is_not_finished() {
    let undisturbed = waiting();
    undisturbed.run();
    let host = waiting();
    let away = host.at("away");
    let times = Cell::new(0);
    let steps = other(|name, stage| {
        times.set(times.get() + usize::from((name, stage) == (RECORD, Some(Stage::Made))));
        if (name, stage, times.get()) == (RECORD, Some(Stage::Made), 2) {
            std::fs::rename(host.own(RECORD), &away).unwrap();
            std::fs::create_dir(host.own(RECORD)).unwrap();
        }
    });
    let merged = host
        .run_with(None, &steps)
        .unwrap_or_else(|why| panic!("{why}"));
    let is_told = |note: &String| note.contains("not the one that this merge wrote");
    assert!(
        merged.written && merged.notes.iter().any(is_told),
        "{:?}",
        merged.notes
    );
    assert_eq!(times.get(), 2);
    std::fs::remove_dir(host.own(RECORD)).unwrap();
    std::fs::rename(&away, host.own(RECORD)).unwrap();
    assert!(host.record().pending.is_some());
    host.run();
    assert_eq!(left(&host), left(&undisturbed));
}

/// Another record in the place of the one that was read. Before the settings are replaced:
/// everything starts over from reading. After that: it is left as it is, and that is said.
#[test]
fn the_record_changed_during_a_run() {
    for (is_at_the_copy, at, nth, is_in_place) in [
        // (Between the look at the record and the first write of it.)
        (true, Stage::Placed, 1, false),
        (false, Stage::Made, 1, false),
        (false, Stage::Written, 1, false),
        (false, Stage::Placed, 1, false),
        (false, Stage::Made, 2, false),
        (false, Stage::Written, 2, false),
        // Written into the file that is there, which stays the same file.
        (false, Stage::Made, 1, true),
        (false, Stage::Placed, 1, true),
        (false, Stage::Made, 2, true),
        (false, Stage::Placed, 2, true),
    ] {
        let host = waiting();
        // Theirs says that X is ours and B is not.
        let theirs = {
            let mut record = host.record();
            let entry = &mut record.entries[0];
            (entry.ours, entry.seen) = {
                let rules = |letters: &str| {
                    let rules = letters
                        .chars()
                        .map(|x| ws::provision::rules::Rule::new(&rule(x)));
                    rules.collect::<std::collections::BTreeSet<_>>()
                };
                (rules("X"), rules("ABX"))
            };
            ws::provision::rules::write_record(&record, &host.settings())
        };
        let (times, before) = (Cell::new(0), host.text());
        let steps = other(|name, stage| {
            let is_there = match is_at_the_copy {
                true => name.starts_with(|c: char| c.is_ascii_digit()),
                false => name == RECORD,
            };
            if is_there && stage == Some(at) {
                times.set(times.get() + 1);
                if times.get() == nth {
                    assert_eq!(host.text() != before, nth == 2, "{at:?} {nth}");
                    let has_step = host.record().pending.is_some();
                    assert!(!is_at_the_copy || !has_step, "it is too late");
                    if is_in_place {
                        std::fs::write(host.own(RECORD), &theirs).unwrap();
                        return;
                    }
                    let aside = host.at("aside");
                    std::fs::write(&aside, &theirs).unwrap();
                    std::fs::rename(aside, host.own(RECORD)).unwrap();
                }
            }
        });
        let merged = host
            .run_with(None, &steps)
            .unwrap_or_else(|why| panic!("{why}"));
        assert!(times.get() >= nth, "{at:?} {nth}");
        if nth == 2 {
            assert_eq!((host.allowed(), merged.written), ("ACX".into(), true));
            assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), theirs);
            assert!(
                merged.notes.iter().any(|note| note.contains("record")),
                "{:?}",
                merged.notes
            );
            continue;
        }
        // By that record X goes, and B is asked about: so the list waits.
        assert_eq!(waits(&merged).as_deref(), Some("B"), "{at:?}");
        assert_eq!(host.allowed(), "ABX", "{at:?}");
        assert!(host.record().pending.is_none(), "{at:?}");
    }
}

/// The settings change while only the record is to be written: what it would say is about
/// settings that are not there any more.
#[test]
fn a_run_that_changes_only_the_record_looks_at_the_settings_again() {
    let stages = [Stage::Made, Stage::Written, Stage::Looked];
    for (at, is_in_place) in stages.iter().flat_map(|at| [(*at, false), (*at, true)]) {
        let host = Host::merged();
        host.repository("ABX"); // Nothing to change in the file: X is seen from now on.
        let came = Cell::new(false);
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(at)) && !came.replace(true) {
                host.allows("AB", is_in_place);
            }
        });
        let merged = host
            .run_with(None, &steps)
            .unwrap_or_else(|why| panic!("{why}"));
        assert!(came.get() && merged.written, "{at:?}");
        assert_eq!(
            (host.allowed(), host.entry()),
            ("ABX".into(), ("BX".into(), "ABX".into())),
            "{at:?}"
        );
    }
}

// --- decisions ----------------------------------------------------------------------------

#[test]
fn a_decision_meets_another_state() {
    type Change = fn(&Host);
    let other_state: [(&str, Change); 7] = [
        ("a rule added", |host| host.allow("ABXN")),
        ("a rule removed", |host| host.allow("BX")),
        ("the rules moved", |host| host.allow("XBA")),
        ("the repository's lists changed", |host| {
            host.repository("ABC")
        }),
        ("the record lost", |host| {
            std::fs::remove_file(host.own(RECORD)).unwrap()
        }),
        ("the record damaged", |host| {
            std::fs::write(host.own(RECORD), "{").unwrap()
        }),
        ("an older record", |host| {
            std::fs::copy(host.at("older"), host.own(RECORD)).unwrap();
        }),
    ];
    let same_state: [(&str, Change); 1] = [("a theme", |host| host.edit("mine ", "another "))];
    let changes = other_state.map(|(case, change)| (case, change, false));
    let changes = changes
        .into_iter()
        .chain(same_state.map(|(case, change)| (case, change, true)));
    for (case, change, is_same) in changes {
        for during in [false, true] {
            if during && case == "the repository's lists changed" {
                continue; // (They are read once.)
            }
            let host = Host::merged();
            host.repository("ABX");
            std::fs::copy(host.own(RECORD), host.at("older")).unwrap();
            host.run();
            host.repository("AB");
            let about = state(&host.run());
            host.edit("ours ", "mine ");
            let is_done = Cell::new(false);
            let steps = other(|name, stage| {
                let is_time = (name, stage) == (NAME, Some(Stage::Written));
                if during && is_time && !is_done.replace(true) {
                    change(&host);
                }
            });
            if !during {
                change(&host);
            }
            let answer = Some((Decision::Drop, about.as_str()));
            let merged = host
                .run_with(answer, &steps)
                .unwrap_or_else(|why| panic!("{case}: {why}"));
            assert_eq!(is_done.get(), during, "{case}");
            assert_eq!(merged.applied, Some(is_same), "{case}, {during}");
            assert!(
                host.said("theme").contains("ours"),
                "{case}: the rest is merged"
            );
            if is_same {
                assert_eq!(host.allowed(), "AB");
                continue;
            }
            assert!(host.allowed().contains('X'), "{case}, {during}");
            assert_ne!(state(&merged), about, "{case}, {during}");
        }
    }
}

/// The same settings and the same question on two hosts: the answer to one is none to the other.
#[test]
fn an_answer_is_for_one_host() {
    let ((one, about), (two, other)) = (asked(), asked());
    assert_eq!(one.text(), two.text());
    assert_ne!(about, other);
    assert_eq!(two.decide(Decision::Drop, &about).applied, Some(false));
    assert_eq!(two.allowed(), "ABX");
    assert_eq!(one.decide(Decision::Drop, &about).applied, Some(true));
    assert_eq!(one.allowed(), "AB");
}

/// Two answers with the same state: one is carried out, the other finds another state.
#[test]
fn an_answer_counts_once() {
    let (host, about) = asked();
    assert_eq!(host.decide(Decision::Keep, &about).applied, Some(true));
    let again = host.decide(Decision::Drop, &about);
    assert_eq!((again.applied, waits(&again)), (Some(false), None));
    assert_eq!(host.allowed(), "ABX");
}

// --- adoption -----------------------------------------------------------------------------

/// Everything that an ordinary run would do is waiting, and an adoption does none of it.
#[test]
fn an_adoption_changes_the_record_only() {
    let host = Host::merged(); // B is ours; A and X were there or came.
    host.enforced(&format!(
        r#"{{"allow":{},"ask":{},"deny":{}}}"#,
        list("ACX"),
        list("Q"),
        list("D")
    ));
    host.run(); // B goes, C and D and Q are added, X is seen.
    host.enforced(&format!(
        r#"{{"allow":{},"ask":{}}}"#,
        list("AEX"),
        list("QR")
    ));
    let mut value = host.value();
    let mut permissions = value.get("permissions").unwrap().clone();
    permissions.set("deny", Json::text(PRIVATE)); // no list any more
    value.set("permissions", permissions);
    value.set("theme", Json::text("mine"));
    value.set("hooks", Json::Object(vec![]));
    host.write(json::write_kept(&value, 2));
    #[cfg(unix)]
    set_mode(&host.settings(), 0o644);
    let shown = compare(&host.places).unwrap_or_else(|why| panic!("{why}"));
    let about = shown.state.unwrap();
    let of_settings = |host: &Host| host.tree()[host.settings().to_str().unwrap()].clone();
    let (settings, record) = (of_settings(&host), std::fs::read(host.own(RECORD)).unwrap());
    let text = host.text();
    let adopted = host.decide(Decision::Adopt, &about);
    assert_eq!(
        (adopted.applied, adopted.written, adopted.behind),
        (Some(true), false, true)
    );
    assert_eq!(of_settings(&host), settings, "the settings were touched");
    // A and X are ours beside C, which is in the file and was dropped; E, which is missing, is not.
    assert_eq!(host.entry(), ("ACX".into(), "ABCEX".into()));
    let copies = [host.copies("adoption-"), host.copies("adoption-record-")];
    assert_eq!(copies.each_ref().map(Vec::len), [1, 1]);
    assert_eq!(
        (host.copy(&copies[0][0]), host.copy(&copies[1][0])),
        (text.into(), record)
    );
    // An ordinary run does the rest. Where nothing else is to be done, `behind` says that too.
    host.run();
    assert_eq!(host.allowed(), "AEX");
    assert_eq!(host.entry(), ("AEX".into(), "ABCEX".into()));
    assert!(host.said("theme").contains("ours"));
    let quiet = Host::merged();
    let about = compare(&quiet.places)
        .unwrap_or_else(|why| panic!("{why}"))
        .state
        .unwrap();
    assert!(!quiet.decide(Decision::Adopt, &about).behind);
}

#[test]
fn an_adoption_of_a_list_that_waits_leaves_it_waiting() {
    let (host, about) = asked();
    let adopted = host.decide(Decision::Adopt, &about);
    assert_eq!(
        (adopted.applied, waits(&adopted).as_deref()),
        (Some(true), Some("X"))
    );
    assert_eq!(
        (host.allowed(), host.entry().0),
        ("ABX".into(), "AB".into())
    );
    assert_eq!(question(&host, "allow"), ("X".into(), "".into()));
}

#[test]
fn an_adoption_that_is_not_applied_changes_nothing() {
    // Another state: only the question file is brought up to date.
    let (host, about) = asked();
    host.allow("ABXN");
    host.edit("ours ", "mine ");
    let without = |host: &Host| {
        let mut tree = host.tree();
        tree.retain(|name, _| !name.ends_with(QUESTION) && !name.ends_with("claude-settings"));
        tree
    };
    let before = without(&host);
    let answer = host.decide(Decision::Adopt, &about);
    assert_eq!((answer.applied, answer.written), (Some(false), false));
    assert_eq!(without(&host), before);
    let text = std::fs::read_to_string(host.own(QUESTION)).unwrap();
    assert!(text.contains(&state(&answer)) && !text.contains(&about));
    // No usable record, or no settings: there is no state that could be named, and nothing is
    // made, not even the private directory.
    let make: [(&str, Does); 5] = [
        ("a first run", |host| host.person("A")),
        ("no settings", |_| {}),
        ("an empty private directory", |host| {
            host.person("A");
            std::fs::create_dir_all(host.own("")).unwrap();
        }),
        ("a damaged record", |host| {
            host.person("A");
            host.run();
            std::fs::write(host.own(RECORD), "{").unwrap();
        }),
        ("settings that are gone", |host| {
            host.person("A");
            host.run();
            std::fs::remove_file(host.settings()).unwrap();
        }),
    ];
    for (case, make) in make {
        let host = Host::new();
        make(&host);
        #[cfg(unix)]
        if host.own("").exists() {
            set_mode(&host.own(""), 0o700);
        }
        let before = host.tree();
        let answer = host.decide(Decision::Adopt, "00000000");
        assert_eq!(
            (answer.applied, answer.written),
            (Some(false), false),
            "{case}"
        );
        assert_eq!(host.tree(), before, "{case}");
    }
    // What may be the only record waits for a run that begins one.
    let host = Host::merged();
    let left = host.own(".permissions.json.ws-0123456789abcdef");
    std::fs::rename(host.own(RECORD), left).unwrap();
    let before = host.tree();
    host.decide(Decision::Adopt, "00000000");
    assert_eq!(host.tree(), before);
    host.run();
    assert_eq!(host.copies("record-").len(), 1);
}

/// The settings change between the look and the write of the record: the state is worked out
/// again, and is another or the same.
#[test]
fn an_adoption_looks_at_the_settings_again() {
    let stages = [Stage::Made, Stage::Written, Stage::Looked];
    let cases = stages.map(|at| {
        [
            ("ABXN", false, at, false),
            ("ABXN", false, at, true),
            ("ABX", true, at, false),
        ]
    });
    for (letters, is_applied, at, is_in_place) in cases.into_iter().flatten() {
        let (host, about) = asked();
        let before = std::fs::read(host.own(RECORD)).unwrap();
        let of_settings = || host.tree()[host.settings().to_str().unwrap()].clone();
        let mut theirs = None;
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(at)) && theirs.is_none() {
                host.allows(letters, is_in_place);
                if !is_in_place {
                    host.edit("ours ", "mine ");
                }
                theirs = Some(of_settings());
            }
        });
        let answer = host.run_with(Some((Decision::Adopt, &about)), &steps);
        let answer = answer.unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(theirs, Some(of_settings()), "the settings were touched");
        assert_eq!(answer.applied, Some(is_applied), "{at:?}");
        assert_eq!(
            std::fs::read(host.own(RECORD)).unwrap() == before,
            !is_applied
        );
    }
}

/// The same while its copy of them is made: that copy is not made, and the run starts over with
/// what is there now, which the decision is not about.
#[test]
fn an_adoption_starts_over_when_the_settings_change_under_its_copy() {
    for at in [Stage::Made, Stage::Written, Stage::Looked] {
        let (host, about) = asked();
        let record = std::fs::read(host.own(RECORD)).unwrap();
        let came = Cell::new(false);
        let steps = other(|name, stage| {
            let is_copy = name.starts_with("adoption-");
            if is_copy && stage == Some(at) && !came.replace(true) {
                host.allow("ABQ");
            }
        });
        let ended = host.run_with(Some((Decision::Adopt, &about)), &steps);
        let merged = ended.unwrap_or_else(|why| panic!("{at:?}: {why}"));
        assert!(came.get(), "{at:?}");
        assert_eq!(merged.applied, Some(false), "{at:?}");
        assert_eq!(host.copies("adoption-"), [""; 0], "{at:?}");
        assert!(std::fs::read(host.own(RECORD)).unwrap() == record, "{at:?}");
        assert_eq!(host.allowed(), "ABQ");
    }
}

/// An adoption that is stopped is made or not made, and the settings are as they were. Before the
/// record is there the same answer counts again; after that it is about another state.
#[test]
fn an_adoption_that_was_stopped() {
    for (stop, is_made) in [
        ((COPIES, None, 1), false),
        ((COPIES, None, 2), false),
        ((RECORD, Some(Stage::Made), 1), false),
        ((RECORD, Some(Stage::Looked), 1), false),
        ((RECORD, Some(Stage::Placed), 1), true),
        ((QUESTION, None, 1), true),
    ] {
        let (host, about) = asked();
        let of_settings = |host: &Host| host.tree()[host.settings().to_str().unwrap()].clone();
        let (settings, before) = (of_settings(&host), host.entry());
        assert_eq!(before.0, "B");
        host.stops(Some((Decision::Adopt, &about)), stop);
        assert_eq!(host.entry() != before, is_made, "{stop:?}");
        assert!(host.record().pending.is_none(), "{stop:?}");
        let again = host.decide(Decision::Adopt, &about);
        assert_eq!(again.applied, Some(!is_made), "{stop:?}");
        assert_eq!(host.entry().0, "AB", "{stop:?}");
        assert_eq!(of_settings(&host), settings, "{stop:?}");
    }
}

#[test]
fn an_adoption_without_its_copies_is_none() {
    let (host, about) = asked();
    let _ = std::fs::remove_dir_all(host.own(COPIES));
    std::fs::write(host.own(COPIES), "").unwrap();
    let before = host.tree();
    let failure = host
        .run_with(Some((Decision::Adopt, &about)), &Alone)
        .err()
        .unwrap();
    assert_eq!(failure.settings, Fate::AsTheyWere);
    assert!(failure.to_string().contains(COPIES), "{failure}");
    assert_eq!(host.tree(), before);
}

// --- the lock -----------------------------------------------------------------------------

/// A host for each kind of run, and what is decided there, if anything. One that makes
/// everything; one that has a mode to correct and nothing else; an adoption; and one that does
/// all that a run can: it narrows, clears, copies, removes a copy too many, writes the record
/// twice.
#[cfg(unix)]
fn busy(kind: &str) -> (Host, Option<(Decision, String)>) {
    if kind == "makes all" {
        return (Host::new(), None);
    } else if kind == "a mode" {
        let host = Host::merged();
        set_mode(&host.settings(), 0o644);
        return (host, None);
    } else if kind == "an adoption" || kind == "rules kept" {
        let (host, about) = asked();
        let decision = match kind {
            "rules kept" => Decision::Keep,
            _ => Decision::Adopt,
        };
        return (host, Some((decision, about)));
    } else if kind == "rules dropped" || kind == "rules kept, and more" {
        let (host, about) = asked();
        host.edit("ours ", "mine ");
        let decision = match kind {
            "rules dropped" => Decision::Drop,
            _ => Decision::Keep,
        };
        return (host, Some((decision, about)));
    }
    let host = waiting();
    for n in 0..50 {
        let name = format!("20200101-0000{n:02}-01234567.json");
        std::fs::write(host.own(COPIES).join(name), "x").unwrap();
    }
    std::fs::write(host.own(".permissions.json.ws-0123456789abcdef"), "x").unwrap();
    for name in [RECORD, QUESTION, ""] {
        set_mode(&host.own(name), if name.is_empty() { 0o755 } else { 0o644 });
    }
    (host, None)
}

/// The lock taken away at every point at which a run looks in: from there on it writes, makes and
/// removes nothing, and it ends with an error that says what has become of the settings.
#[cfg(unix)]
#[test]
fn a_lost_lock_ends_the_run() {
    let steps_of = |kind| {
        let points = RefCell::new(Vec::new());
        let (host, answer) = busy(kind);
        let steps = other(|name, stage| {
            points.borrow_mut().push((name.to_owned(), stage));
        });
        let answer = answer.as_ref().map(|(what, about)| (*what, &about[..]));
        host.run_with(answer, &steps)
            .unwrap_or_else(|why| panic!("{why}"));
        points.take()
    };
    // (A temporary file of the run itself goes in any case.)
    let settled = |host: &Host| -> BTreeMap<String, String> {
        let mut tree = host.tree();
        tree.retain(|name, _| !name.contains(".ws-") || name.ends_with("0123456789abcdef"));
        for said in tree.values_mut() {
            // (The times of a directory change with that.)
            if said.starts_with("a directory ") {
                said.truncate(said.find(TIMES).unwrap());
            }
        }
        tree
    };
    type Lose = fn(&Host) -> Option<Holder>;
    let loses: [(&str, Lose); 3] = [
        ("removed", |host| {
            std::fs::remove_file(host.lock()).unwrap();
            None
        }),
        ("held by another", |host| {
            std::fs::remove_file(host.lock()).unwrap();
            Some(Holder::new(&host.places.state))
        }),
        ("led elsewhere", |host| {
            let elsewhere = host.at("elsewhere");
            std::fs::rename(&host.places.state, &elsewhere).unwrap();
            std::fs::create_dir(&host.places.state).unwrap();
            None
        }),
    ];
    let mut met = [0, 0, 0];
    let replaced = [Stage::Made, Stage::Written, Stage::Looked, Stage::Placed];
    const LEFT: &str = ".permissions.json.ws-0123456789abcdef";
    type Files = &'static [&'static str];
    let kinds: [(&str, Files, Files); 7] = [
        // What is replaced, or has its mode changed; and what is done in another way.
        ("all", &[NAME, RECORD], &[RECORD, COPIES, LEFT, QUESTION]),
        (
            "makes all",
            &[NAME, RECORD],
            &[".claude", "claude-settings", PAUSE, QUESTION],
        ),
        ("a mode", &[NAME], &[RECORD, QUESTION]),
        ("an adoption", &[RECORD], &[RECORD, COPIES, QUESTION]),
        ("rules kept", &[RECORD], &[RECORD, QUESTION]),
        (
            "rules kept, and more",
            &[NAME, RECORD],
            &[RECORD, COPIES, QUESTION],
        ),
        (
            "rules dropped",
            &[NAME, RECORD],
            &[RECORD, COPIES, QUESTION],
        ),
    ];
    for (kind, puts, does) in kinds {
        let points = steps_of(kind);
        // Every kind of thing that such a run does is among them, and an adoption never comes to
        // the settings.
        let has = |name: &str, stage| points.contains(&(name.to_owned(), stage));
        for name in puts {
            // (A mode is changed on the file that is there: none is made.)
            let first = usize::from(kind == "a mode");
            for stage in &replaced[first..] {
                assert!(has(name, Some(*stage)), "{kind}: {name}: {points:?}");
            }
        }
        for name in does {
            assert!(has(name, None), "{kind}: {name}: {points:?}");
        }
        assert_eq!(
            points.iter().any(|(name, _)| name == NAME),
            puts.contains(&NAME)
        );
        for (case, lose) in loses {
            for (at, point) in points.iter().enumerate() {
                let (host, answer) = busy(kind);
                let answer = answer.as_ref().map(|(what, about)| (*what, &about[..]));
                let made_answer = answer.is_some();
                let entry = |host: &Host| {
                    let places = [host.places.state.clone(), host.at("elsewhere")];
                    let record = |state: &std::path::PathBuf| {
                        std::fs::read(state.join("claude-settings").join(RECORD)).ok()
                    };
                    places.iter().find_map(record)
                };
                let recorded = entry(&host);
                let (count, held) = (Cell::new(0), RefCell::new(None));
                let then = RefCell::new(None);
                let steps = other(|_, _| {
                    if count.replace(count.get() + 1) == at {
                        *held.borrow_mut() = lose(&host);
                        let text = std::fs::read_to_string(host.settings()).ok();
                        *then.borrow_mut() = Some((settled(&host), text));
                    }
                });
                let ended = host.run_with(answer, &steps);
                let shown = format!("{case}, {kind}, {at}: {point:?}");
                let (tree, text) = then.into_inner().expect(&shown);
                assert_eq!(settled(&host), tree, "{shown}");
                let failure = ended.err().expect(&shown);
                let is_new = text.as_ref().is_some_and(|text| text.contains("ours "));
                let is_replaced = is_new && puts.contains(&NAME) && kind != "a mode";
                // A decision that is on the disk by then is said to have been carried out.
                let notes = failure.notes.join("\n");
                let now = entry(&host);
                // (Rules that go may leave the record as it was. It has the step in between.)
                let is_written = now != recorded || is_replaced;
                let is_finished = |record: &Vec<u8>| {
                    let record = ws::provision::rules::read_record(record, &host.settings());
                    record.is_ok_and(|record| record.pending.is_none())
                };
                let is_recorded = is_written && now.as_ref().is_some_and(is_finished);
                // (Rules that went are gone also if the record does not say it yet.)
                let is_gone = kind == "rules dropped" && is_replaced;
                let is_there = made_answer && (is_recorded || is_gone);
                let is_told = notes.contains("had been carried out by then");
                assert_eq!(is_told, is_there, "{shown}: {notes}");
                met[2] += usize::from(is_there);
                // Nothing is promised of a next run, which may not find what this one has left.
                assert!(!notes.contains("the next merge"), "{shown}: {notes}");
                let fate = if is_replaced {
                    Fate::Replaced
                } else {
                    Fate::AsTheyWere
                };
                assert_eq!(failure.settings, fate, "{shown}: {failure}");
                // (It ended for that, and not for another reason.)
                let said = failure.to_string();
                let is_moved = said.contains("does not lead to the directory")
                    || said.contains("was in the way of this copy");
                let is_for_that =
                    said.contains("claude-settings.lock") || case == "led elsewhere" && is_moved;
                assert!(is_for_that, "{shown}: {said}");
                met[usize::from(is_replaced)] += 1;
                if case == "led elsewhere" {
                    drop(held);
                    assert_eq!(
                        std::fs::read_dir(&host.places.state).unwrap().count(),
                        0,
                        "{shown}"
                    );
                }
            }
        }
    }
    assert!(met[0] > 100 && met[1] > 10 && met[2] > 3, "{met:?}");
}

/// The state directory is reached by a link, which leads to another one all of a sudden: the lock
/// file itself is as it was, and nothing that is written now would be found by the next run.
#[cfg(unix)]
#[test]
fn a_state_directory_that_leads_elsewhere_ends_the_run() {
    for (name, at, nth) in [
        (RECORD, Stage::Made, 1),
        (RECORD, Stage::Looked, 1),
        (NAME, Stage::Made, 1),
        (NAME, Stage::Looked, 1),
        (RECORD, Stage::Looked, 2),
    ] {
        let host = waiting();
        let (state, [first, second]) =
            (&host.places.state, ["first", "second"].map(|n| host.at(n)));
        std::fs::rename(state, &first).unwrap();
        std::fs::create_dir(&second).unwrap();
        std::os::unix::fs::symlink(&first, state).unwrap();
        let before = host.text();
        let times = Cell::new(0);
        let steps = other(|now, stage| {
            if (now, stage) == (name, Some(at)) {
                times.set(times.get() + 1);
                if times.get() == nth {
                    std::fs::remove_file(state).unwrap();
                    std::os::unix::fs::symlink(&second, state).unwrap();
                }
            }
        });
        let failure = host.run_with(None, &steps).err().unwrap();
        let shown = format!("{name} {at:?} {nth}: {failure}");
        assert_eq!(times.get(), nth, "{shown}");
        assert_eq!(host.text() != before, nth == 2, "{shown}");
        let fate = if nth == 2 {
            Fate::Replaced
        } else {
            Fate::AsTheyWere
        };
        assert_eq!(failure.settings, fate, "{shown}");
        let why = format!("the state directory ({}) no longer leads", state.display());
        assert!(failure.to_string().contains(&why), "{shown}");
        assert_eq!(std::fs::read_dir(&second).unwrap().count(), 0, "{shown}");
        // With the link put right the next run goes on from there.
        std::fs::remove_file(state).unwrap();
        std::os::unix::fs::symlink(&first, state).unwrap();
        host.run();
        assert_eq!(host.allowed(), "ACX", "{shown}");
    }
}

/// The settings stay exactly the same, so that a look at them finds nothing, while another `ws`
/// takes a lock of its own and changes whose rule is whose. The look at the lock, which comes
/// after that one, does.
#[cfg(unix)]
#[test]
fn the_lock_is_looked_at_after_the_settings() {
    let host = waiting();
    let settings = |host: &Host| host.tree()[host.settings().to_str().unwrap()].clone();
    let (before, times) = (settings(&host), Cell::new(0));
    let second = RefCell::new(None);
    let steps = other(|name, stage| {
        if (name, stage) != (NAME, Some(Stage::Looked)) {
            return;
        }
        // The last look at the settings is over, and the step has not been made.
        times.set(times.get() + 1);
        assert_eq!(settings(&host), before);
        std::fs::remove_file(host.lock()).unwrap();
        let lock = Holder::new(&host.places.state);
        let mut theirs = host.record();
        assert!(theirs.pending.take().is_some());
        let entry = &mut theirs.entries[0];
        (entry.ours, entry.seen) = Default::default();
        let bytes = ws::provision::rules::write_record(&theirs, &host.settings());
        std::fs::write(host.own(RECORD), &bytes).unwrap();
        assert_eq!(settings(&host), before);
        *second.borrow_mut() = Some((lock, bytes));
    });
    let failure = host
        .run_with(None, &steps)
        .err()
        .expect("it was replaced all the same");
    assert_eq!((times.get(), &failure.settings), (1, &Fate::AsTheyWere));
    assert!(
        failure.to_string().contains("claude-settings.lock"),
        "{failure}"
    );
    assert_eq!(settings(&host), before);
    let (_lock, theirs) = second.into_inner().unwrap();
    assert_eq!(
        std::fs::read(host.own(RECORD)).unwrap(),
        theirs,
        "it was written back over theirs"
    );
}

/// The record changes at every attempt, and the settings do not: that is what is said.
#[test]
fn a_record_that_keeps_changing_is_told() {
    let host = waiting();
    let (before, times) = (host.text(), Cell::new(0));
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Made)) {
            times.set(times.get() + 1);
            let bytes = std::fs::read(host.own(RECORD)).unwrap();
            let aside = host.at("aside");
            std::fs::write(&aside, bytes).unwrap();
            std::fs::rename(aside, host.own(RECORD)).unwrap();
        }
    });
    let failure = host.run_with(None, &steps).err().expect("it was merged");
    assert_eq!((times.get(), &failure.settings), (3, &Fate::AsTheyWere));
    assert!(matches!(failure.why, Why::Changing), "{failure}");
    let said = failure.to_string();
    for part in ["the record of whose", "kept changing", "writes to either"] {
        assert!(said.contains(part), "{said}");
    }
    assert_eq!(host.text(), before);
}

/// A file that cannot be cleared is met at each of three attempts, and named once.
#[cfg(unix)]
#[test]
fn what_every_attempt_meets_is_told_once() {
    if is_root() {
        return;
    }
    let host = waiting();
    let left = ".permissions.json.ws-0123456789abcdef";
    std::fs::write(host.own(left), "x").unwrap();
    let met = Cell::new(0);
    let steps = other(|name, stage| {
        set_mode(&host.own(""), if name == left { 0o500 } else { 0o700 });
        met.set(met.get() + usize::from(name == left));
        if (name, stage) == (NAME, Some(Stage::Written)) {
            // (The same settings in another file.)
            host.write(host.text());
        }
    });
    let failure = host.run_with(None, &steps).err().expect("it was merged");
    assert!(matches!(failure.why, Why::Changing), "{failure}");
    let notes = failure.notes.iter().filter(|note| note.contains(left));
    assert_eq!((met.get(), notes.count()), (3, 1), "{:?}", failure.notes);
}

/// The same with the lock in its place: the record alone tells that somebody else was here.
#[test]
fn the_record_is_looked_at_after_the_settings() {
    let host = waiting();
    let times = Cell::new(0);
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Looked)) && times.replace(times.get() + 1) == 0 {
            let mut theirs = host.record();
            theirs.pending = None;
            theirs.entries[0].ours.clear();
            let aside = host.at("aside");
            let bytes = ws::provision::rules::write_record(&theirs, &host.settings());
            std::fs::write(&aside, bytes).unwrap();
            std::fs::rename(aside, host.own(RECORD)).unwrap();
        }
    });
    let merged = host
        .run_with(None, &steps)
        .unwrap_or_else(|why| panic!("{why}"));
    // By their record B is not ours, so that it is asked about, and not taken out.
    assert_eq!((times.get(), waits(&merged).as_deref()), (2, Some("B")));
    assert_eq!(host.allowed(), "ABX");
}

/// `<state>/claude-settings` moved away, and another in its place: the settings are left, because
/// the record of what is about to be done to them is where nobody looks.
#[cfg(unix)]
#[test]
fn the_private_directory_replaced_during_the_run() {
    for (name, at, nth) in [
        (RECORD, Stage::Made, 1),
        (RECORD, Stage::Looked, 1),
        (RECORD, Stage::Placed, 1),
        (NAME, Stage::Made, 1),
        (NAME, Stage::Looked, 1),
        (NAME, Stage::Placed, 1),
        (RECORD, Stage::Made, 2),
        (RECORD, Stage::Looked, 2),
    ] {
        let host = waiting();
        let before = host.text();
        let times = Cell::new(0);
        let steps = other(|now, stage| {
            if (now, stage) == (name, Some(at)) && times.replace(times.get() + 1) == nth - 1 {
                std::fs::rename(host.own(""), host.at("away")).unwrap();
                std::fs::create_dir(host.own("")).unwrap();
            }
        });
        let ended = host.run_with(None, &steps);
        assert_eq!(
            std::fs::read_dir(host.own("")).unwrap().count(),
            0,
            "{name} {at:?} {nth}"
        );
        assert!(times.get() >= nth, "{name} {at:?} {nth}");
        let is_replaced = nth == 2 || (name, at) == (NAME, Stage::Placed);
        assert_eq!(host.text() != before, is_replaced, "{name} {at:?} {nth}");
        // (Merged or not, what a run has kept and recorded is not where anybody looks.)
        let failure = ended.err().expect("it was merged");
        let fate = match is_replaced {
            true => Fate::Replaced,
            false => Fate::AsTheyWere,
        };
        assert_eq!(failure.settings, fate, "{name} {at:?} {nth}");
        let said = failure.to_string();
        assert!(said.contains("does not lead to the directory"), "{said}");
        // (The copy went with the directory: its name is what a person can find it by.)
        let copy = std::fs::read_dir(host.at("away").join(COPIES));
        let copies = copy.into_iter().flatten().map(|entry| entry.unwrap());
        let copies = copies.map(|copy| copy.file_name().into_string().unwrap());
        // (Not those of the first run, which have a word before the time.)
        let newest = copies.filter(|name| name.starts_with("20")).max();
        let is_told = newest.is_some_and(|name| said.contains(&name));
        assert_eq!(is_told, is_replaced, "{name} {at:?} {nth}: {said}");
        let notes = failure.notes.join("\n");
        assert!(!notes.contains("the next merge"), "{notes}");
    }
}

/// `~/.claude` itself is replaced. Until the step nothing is replaced, in neither directory. After
/// it the settings in the one that was moved away are the new ones, and the pending step stays.
/// The next run is right with either directory in place.
#[cfg(unix)]
#[test]
fn the_directory_replaced_during_the_run() {
    let cases = [Stage::Made, Stage::Looked, Stage::Placed];
    for (at, is_put_back) in cases.iter().flat_map(|at| [(*at, false), (*at, true)]) {
        let host = waiting();
        let away = host.at("away");
        let before = host.text();
        let steps = other(|name, stage| {
            if (name, stage) == (NAME, Some(at)) {
                assert_eq!(host.text() != before, at == Stage::Placed);
                std::fs::create_dir(host.at("new")).unwrap();
                std::fs::write(host.at("new").join(NAME), &before).unwrap();
                std::fs::rename(host.claude(), &away).unwrap();
                std::fs::rename(host.at("new"), host.claude()).unwrap();
            }
        });
        let failure = host.run_with(None, &steps).err().unwrap();
        assert!(matches!(failure.why, Why::DirectoryReplaced), "{failure}");
        let is_done = at == Stage::Placed;
        let fate = match is_done {
            true => Fate::Unknown,
            false => Fate::AsTheyWere,
        };
        assert_eq!(
            (&failure.settings, &host.text()),
            (&fate, &before),
            "{at:?}"
        );
        let moved = std::fs::read_to_string(away.join(NAME)).unwrap();
        assert_eq!(moved != before, is_done, "{at:?}");
        // (Nor is the record written back under a path that leads somewhere else.)
        assert!(host.record().pending.is_some(), "{at:?}");
        if is_put_back {
            std::fs::rename(host.claude(), host.at("new")).unwrap();
            std::fs::rename(&away, host.claude()).unwrap();
        }
        // The repository has dropped C since, which the stopped run added.
        host.repository("A");
        let merged = host.run();
        assert_eq!(
            (host.allowed(), waits(&merged)),
            ("AX".into(), None),
            "{at:?} {is_put_back}"
        );
    }
}

/// The same later in the run, when the settings have been in their place for a while: it is not
/// said either that they are what the run wrote.
#[cfg(unix)]
#[test]
fn a_directory_that_is_lost_later_is_told_as_unsure() {
    let points = [(RECORD, Some(Stage::Made), 2), (QUESTION, None, 1)];
    for (file, at, nth) in points {
        let host = waiting();
        let (away, before) = (host.at("away"), host.text());
        let times = Cell::new(0);
        let steps = other(|name, stage| {
            times.set(times.get() + usize::from((name, stage) == (file, at)));
            if (name, stage, times.get()) == (file, at, nth) {
                assert_ne!(host.text(), before);
                std::fs::rename(host.claude(), &away).unwrap();
                host.write(&before);
            }
        });
        let failure = host.run_with(None, &steps).err().expect(file);
        assert!(matches!(failure.why, Why::DirectoryReplaced), "{failure}");
        assert_eq!(failure.settings, Fate::Unknown, "{file}");
        let said = failure.to_string();
        let copy = host.copies("").pop().unwrap();
        assert!(said.contains(&copy), "{said}");
        for claim in ["as they were", "were put in their place", "not updated"] {
            assert!(!said.contains(claim), "{file}: {said}");
        }
        assert_eq!(host.text(), before, "{file}");
    }
}

/// Both directories are replaced at once, as when a home is put back whole. What is said of the
/// settings and of a decision goes by neither of the two that this run has held.
#[cfg(unix)]
#[test]
fn a_home_that_is_put_back_meanwhile_is_told_as_unsure() {
    for is_both in [true, false] {
        let (host, about) = asked();
        let before = host.text();
        let met = Cell::new(false);
        let steps = other(|name, stage| {
            if (name, stage) != (QUESTION, None) {
                return;
            }
            met.set(true);
            assert_eq!(host.allowed(), "AB");
            std::fs::rename(host.claude(), host.at("away")).unwrap();
            host.write(&before);
            if is_both {
                std::fs::rename(host.own(""), host.at("away as well")).unwrap();
                std::fs::create_dir(host.own("")).unwrap();
            }
        });
        let ended = host.run_with(Some((Decision::Drop, &about)), &steps);
        assert!(met.get());
        let failure = ended.err().expect("it was merged");
        assert_eq!(matches!(failure.why, Why::DirectoryReplaced), !is_both);
        assert_eq!(failure.settings, Fate::Unknown, "{failure}");
        let said = failure.to_string();
        // (A copy was made in any case. It is not said that it is where it was.)
        assert!(
            said.contains("A copy of what they were was made: "),
            "{said}"
        );
        for claim in ["as they were", "were put in their place", "not updated"] {
            assert!(!said.contains(claim), "{said}");
        }
        let notes = failure.notes.join("\n");
        assert!(notes.contains("goes by what is there now"), "{notes}");
        assert_eq!(host.allowed(), "ABX");
    }
}

/// What another `ws` did while this one waited for the lock counts: newer layers, a `~/.claude`
/// that was not there, or another one.
#[test]
fn what_came_while_it_waited_for_the_lock_counts() {
    use std::sync::mpsc::{Sender, channel};
    /// Says that the run has looked at everything that comes before the lock.
    struct Comes(Sender<()>);
    impl ws::provision::transaction::Steps for Comes {
        fn pause(&self) {}
        fn at(&self, _: &str, _: Option<Stage>) {}
        fn comes_to_the_lock(&self) {
            self.0.send(()).unwrap();
        }
    }
    let waited = |host: &Host, answer: Option<Answer>, does: &dyn Fn()| {
        let lock = Holder::new(&host.places.state);
        std::thread::scope(|scope| {
            let places = &host.places;
            let (comes, has_come) = channel();
            let run = scope.spawn(move || run_with(places, answer.as_ref(), &Comes(comes)));
            has_come.recv().expect("it did not come to the lock");
            does();
            assert!(!run.is_finished(), "it did not wait");
            drop(lock);
            run.join().unwrap().unwrap_or_else(|why| panic!("{why}"))
        })
    };
    let host = Host::merged();
    let merged = waited(&host, None, &|| host.repository("ABC"));
    assert!(merged.written);
    assert_eq!(host.allowed(), "ABCX");

    let (host, about) = asked();
    let away = host.at("away");
    std::fs::rename(host.claude(), &away).unwrap();
    let answer = Answer {
        decision: Decision::Adopt,
        state: about,
    };
    let back = || std::fs::rename(&away, host.claude()).unwrap();
    let merged = waited(&host, Some(answer), &back);
    assert_eq!(merged.applied, Some(true));

    let host = Host::merged();
    let away = host.at("away");
    host.repository("ABC");
    let another = || {
        let text = host.text();
        std::fs::rename(host.claude(), &away).unwrap();
        host.write(text);
    };
    waited(&host, None, &another);
    assert_eq!(host.allowed(), "ABCX");
}

/// The settings are put in their place, and right after that the path leads to another directory,
/// to none, or cannot be looked at: it is not said that they are as they were.
#[cfg(unix)]
#[test]
fn a_directory_that_is_lost_after_the_step_is_no_settings_as_they_were() {
    for case in ["another", "emptied first", "none", "shut"] {
        if case == "shut" && is_root() {
            continue;
        }
        let host = waiting();
        let (away, home) = (host.at("away"), &host.places.home);
        let before = host.text();
        let met = Cell::new(false);
        let steps = other(|name, stage| {
            if (name, stage) != (NAME, Some(Stage::Placed)) {
                return;
            }
            met.set(true);
            assert_ne!(host.text(), before);
            if case == "shut" {
                return set_mode(home, 0);
            }
            if case == "emptied first" {
                std::fs::remove_file(host.settings()).unwrap();
            }
            std::fs::rename(host.claude(), &away).unwrap();
            if case.starts_with(['a', 'e']) {
                host.write(&before);
            }
        });
        let ended = host.run_with(None, &steps);
        if case == "shut" {
            set_mode(home, 0o700);
        }
        assert!(met.get(), "{case}");
        let failure = ended.err().expect(case);
        assert!(matches!(failure.why, Why::DirectoryReplaced), "{failure}");
        assert_eq!(failure.settings, Fate::Unknown, "{case}");
        let (said, copies) = (failure.to_string(), host.copies(""));
        assert!(said.contains(&copies[0]), "{said}");
        assert_eq!(host.copy(&copies[0]), before.as_bytes());
        for part in ["as they were", "not updated"] {
            assert!(!said.contains(part), "{case}: {said}");
        }
        assert!(host.record().pending.is_some(), "{case}");
        if case == "emptied first" {
            continue;
        }
        if case != "shut" {
            let _ = std::fs::remove_dir_all(host.claude());
            std::fs::rename(&away, host.claude()).unwrap();
        }
        host.run();
        assert_eq!(host.allowed(), "ACX", "{case}");
    }
}

/// Where nothing is written but the record, or nothing at all, the path has to lead to the same
/// directory all the same: what was read is not what counts any more.
#[cfg(unix)]
#[test]
fn another_directory_is_seen_where_the_settings_are_not_written() {
    // An adoption, a run that writes the record alone, and one that has nothing to do.
    for case in ["adoption", "record", "nothing"] {
        let (host, about) = asked();
        let answer = match case {
            "adoption" => Some((Decision::Adopt, &about[..])),
            "record" => Some((Decision::Keep, &about[..])),
            _ => None,
        };
        let before = std::fs::read(host.own(RECORD)).unwrap();
        let met = Cell::new(false);
        let steps = other(|name, stage| {
            let is_there = match case {
                "nothing" => name == QUESTION,
                _ => (name, stage) == (RECORD, Some(Stage::Written)),
            };
            if is_there && !met.replace(true) {
                std::fs::rename(host.claude(), host.at("away")).unwrap();
                host.person("AN");
            }
        });
        let ended = host.run_with(answer, &steps);
        assert!(met.get(), "{case}");
        let failure = ended.err().expect(case);
        assert!(matches!(failure.why, Why::DirectoryReplaced), "{failure}");
        assert_eq!(failure.settings, Fate::AsTheyWere, "{case}");
        assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), before, "{case}");
        assert_eq!(host.allowed(), "AN", "{case}");
    }
}

/// The settings are replaced, and then another program's record is found: the decision is not in
/// it. What is said to be done is what was done to the settings, and no state is named that
/// nobody will ask about.
#[test]
fn a_decision_that_is_in_no_record_is_told_by_the_settings() {
    for decision in [Decision::Keep, Decision::Drop] {
        let (host, about) = asked();
        host.edit("ours ", "mine ");
        let theirs = std::fs::read(host.own(RECORD)).unwrap();
        let times = Cell::new(0);
        let steps = other(|name, stage| {
            if (name, stage) == (RECORD, Some(Stage::Made)) {
                times.set(times.get() + 1);
                if times.get() == 2 {
                    let aside = host.at("aside");
                    std::fs::write(&aside, &theirs).unwrap();
                    std::fs::rename(aside, host.own(RECORD)).unwrap();
                }
            }
        });
        let merged = host.run_with(Some((decision, &about)), &steps);
        let merged = merged.unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(times.get(), 2);
        assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), theirs);
        assert!(merged.written && host.said("theme").contains("ours"));
        // Rules that were to go are gone, record or not. Those that were to stay are asked about
        // again.
        let is_kept = decision == Decision::Keep;
        assert_eq!(host.allowed(), if is_kept { "ABX" } else { "AB" });
        assert_eq!(merged.applied, Some(!is_kept));
        assert_eq!(merged.state, None);
        let why = merged.question.unwrap_err();
        assert!(why.contains("there are no such two"), "{why}");
        assert!(merged.notes.iter().any(|note| note.contains("record")));
        // What the record on the disk makes of them is what the next run asks.
        let next = host.run();
        assert_eq!(waits(&next).as_deref(), is_kept.then_some("X"));
    }
}

/// An earlier run was stopped after it had announced the very step that this one takes. This one
/// writes nothing for that, and takes it back all the same when it cannot go on.
#[cfg(unix)]
#[test]
fn a_step_that_was_there_already_is_taken_back() {
    if is_root() {
        return;
    }
    let host = waiting();
    let counted = left(&host);
    host.stops(None, (NAME, Some(Stage::Made), 1));
    let announced = std::fs::read(host.own(RECORD)).unwrap();
    assert!(host.record().pending.is_some());
    let met = Cell::new(false);
    let steps = other(|name, stage| {
        if (name, stage) == (NAME, Some(Stage::Made)) {
            assert_eq!(std::fs::read(host.own(RECORD)).unwrap(), announced);
            met.set(true);
            set_mode(&host.claude(), 0o500);
        }
    });
    let failure = host.run_with(None, &steps).err().unwrap();
    set_mode(&host.claude(), 0o700);
    assert!(met.get());
    assert_eq!(failure.settings, Fate::AsTheyWere, "{failure}");
    assert_eq!(left(&host), counted);
}

// --- the question file --------------------------------------------------------------------

#[test]
fn the_question_file_says_what_is_asked() {
    // A first run: A was there before.
    let host = Host::new();
    host.person("A");
    let merged = host.run();
    let told = merged.question.as_deref().unwrap();
    assert!(is_same(told, &host.own(QUESTION)), "{}", told.display());
    assert_eq!(question(&host, "allow"), ("".into(), "A".into()));
    let text = std::fs::read_to_string(host.own(QUESTION)).unwrap();
    assert!(
        text.contains(&state(&merged)) && text.contains("decides nothing"),
        "{text}"
    );
    // A conflict: X is asked about, N is the person's and not in the file.
    let (host, about) = asked();
    host.allow("ABXN");
    let merged = host.run();
    assert_ne!(state(&merged), about);
    assert_eq!(question(&host, "allow"), ("X".into(), "A".into()));
    assert_eq!(question(&host, "deny"), ("".into(), "".into()));
    let text = std::fs::read_to_string(host.own(QUESTION)).unwrap();
    assert!(text.contains(&state(&merged)) && !text.contains(&rule('N')));
    // A second run does not write it. After the decision there is nothing asked in it.
    let before = host.tree();
    host.run();
    assert_eq!(host.tree(), before);
    host.decide(Decision::Keep, &state(&merged));
    assert_eq!(question(&host, "allow"), ("".into(), "A".into()));
}

/// No merge depends on it: what a stopped run left of one is not even looked at.
#[cfg(unix)]
#[test]
fn what_is_left_of_a_question_file_stops_nothing() {
    if is_root() {
        return;
    }
    let host = waiting();
    std::fs::remove_file(host.own(QUESTION)).unwrap();
    let left = host.own(".question.json.ws-0123456789abcdef");
    std::fs::write(&left, "x").unwrap();
    set_mode(&left, 0);
    assert!(host.run().written);
    assert!(left.exists() && host.own(QUESTION).exists());
    // Once there is a whole one it is cleared.
    host.run();
    assert!(!left.exists());
    // Nor does an adoption look at what is left of a record: it would keep none.
    let (host, about) = asked();
    let left = host.own(".permissions.json.ws-0123456789abcdef");
    std::fs::rename(host.own(RECORD), &left).unwrap();
    set_mode(&left, 0);
    assert_eq!(host.decide(Decision::Adopt, &about).applied, Some(false));
    assert!(left.exists());
}

/// Another program changes the question file while it is written, or takes it away right after
/// that: that is said, and the merge is what it is.
#[test]
fn a_question_file_that_is_changed_meanwhile_is_said() {
    let cases: [(Stage, Does); 2] = [
        (Stage::Written, |host| {
            let aside = host.at("aside");
            std::fs::write(&aside, "theirs").unwrap();
            std::fs::rename(aside, host.own(QUESTION)).unwrap();
        }),
        (Stage::Placed, |host| {
            std::fs::remove_file(host.own(QUESTION)).unwrap()
        }),
    ];
    for (at, does) in cases {
        let host = waiting();
        let met = Cell::new(0);
        let steps = other(|name, stage| {
            if (name, stage) == (QUESTION, Some(at)) {
                met.set(met.get() + 1);
                does(&host);
            }
        });
        let merged = host.run_with(None, &steps);
        let merged = merged.unwrap_or_else(|why| panic!("{why}"));
        assert_eq!((met.get(), merged.written), (1, true));
        let why = merged.question.unwrap_err();
        assert!(
            why.contains(QUESTION) && why.contains("another program"),
            "{why}"
        );
        let theirs = std::fs::read(host.own(QUESTION)).ok();
        let is_theirs = theirs.is_some_and(|theirs| theirs == b"theirs");
        assert_eq!(is_theirs, at == Stage::Written);
        assert!(host.record().pending.is_none());
    }
}

/// Whatever is in it, or at its name, changes what is said about the file and nothing else.
#[test]
fn the_question_file_decides_nothing() {
    type Make = fn(&Host);
    let states: Vec<(&str, bool, Make)> = vec![
        ("as it was", true, |_| {}),
        ("missing", true, |host| {
            std::fs::remove_file(host.own(QUESTION)).unwrap()
        }),
        ("empty", true, |host| {
            std::fs::write(host.own(QUESTION), "").unwrap()
        }),
        ("damaged", true, |host| {
            std::fs::write(host.own(QUESTION), "{").unwrap()
        }),
        ("with other rules", true, |host| {
            let text = std::fs::read_to_string(host.own(QUESTION)).unwrap();
            let text = text
                .replace(&rule('X'), &rule('A'))
                .replace("\"state\": \"", "\"state\": \"0");
            std::fs::write(host.own(QUESTION), text).unwrap();
        }),
        ("a directory", false, |host| {
            std::fs::remove_file(host.own(QUESTION)).unwrap();
            std::fs::create_dir(host.own(QUESTION)).unwrap();
        }),
        #[cfg(unix)]
        ("a link", false, |host| {
            std::fs::write(host.at("target"), "theirs").unwrap();
            std::fs::remove_file(host.own(QUESTION)).unwrap();
            std::os::unix::fs::symlink(host.at("target"), host.own(QUESTION)).unwrap();
        }),
    ];
    let answers = [
        None,
        Some(Decision::Keep),
        Some(Decision::Drop),
        Some(Decision::Adopt),
    ];
    for answer in answers {
        for is_current in [true, false] {
            let mut expected = None;
            for (case, is_written, make) in &states {
                let (host, about) = asked();
                host.edit("ours ", "mine ");
                make(&host);
                let about = if is_current {
                    about
                } else {
                    "00000000".to_owned()
                };
                let answer = answer.map(|decision| (decision, about.as_str()));
                let merged = host
                    .run_with(answer, &Alone)
                    .unwrap_or_else(|why| panic!("{why}"));
                assert_eq!(merged.question.is_ok(), *is_written, "{case}");
                let now = (left(&host), merged.applied, waits(&merged), merged.written);
                assert_eq!(*expected.get_or_insert(now.clone()), now, "{case}");
                if host.at("target").exists() {
                    assert_eq!(std::fs::read(host.at("target")).unwrap(), b"theirs");
                }
                if let Err(why) = &merged.question {
                    assert!(why.contains(QUESTION), "{why}");
                }
            }
        }
    }
}

/// On both systems, after each kind of run: the directories, the record, the question file and
/// every copy are the user's alone, also where they had been opened to others.
#[test]
fn what_ws_keeps_is_private() {
    let (host, about) = asked();
    host.decide(Decision::Adopt, &about);
    std::fs::write(host.own(RECORD), "{").unwrap();
    host.run();
    host.edit("ours ", "mine ");
    host.run();
    let kinds = [
        "first-",
        "recovery-",
        "record-",
        "adoption-",
        "adoption-record-",
        "",
    ];
    assert!(kinds.iter().all(|kind| !host.copies(kind).is_empty()));
    let mut kept: Vec<_> = ["", COPIES, RECORD, QUESTION]
        .map(|name| host.own(name))
        .into();
    for kind in kinds {
        kept.extend(
            host.copies(kind)
                .iter()
                .map(|name| host.own(COPIES).join(name)),
        );
    }
    let is_private = |path: &std::path::Path| {
        #[cfg(unix)]
        return mode(path) & 0o077 == 0;
        #[cfg(windows)]
        return access::accounts(&access::list(path)).is_subset(&access::ours());
    };
    for path in &kept {
        assert!(is_private(path), "{}", path.display());
    }
    #[cfg(unix)]
    {
        for path in &kept {
            set_mode(path, if path.is_dir() { 0o755 } else { 0o644 });
        }
        host.run();
        for name in ["", RECORD, QUESTION] {
            assert!(is_private(&host.own(name)), "{name}");
        }
        // What cannot be made private: a file whose other name would change with it. Without the
        // question file the settings are merged all the same.
        std::fs::hard_link(host.own(QUESTION), host.at("question")).unwrap();
        set_mode(&host.own(QUESTION), 0o644);
        host.edit("ours ", "mine ");
        let merged = host.run();
        assert!(merged.written);
        let why = merged.question.unwrap_err();
        assert!(why.contains(QUESTION), "{why}");
        assert_eq!(mode(&host.at("question")), 0o644);
        std::fs::hard_link(host.own(RECORD), host.at("other-name")).unwrap();
        set_mode(&host.own(RECORD), 0o644);
        host.edit("ours ", "mine ");
        let before = host.text();
        let failure = host.refused();
        assert_eq!(failure.settings, Fate::AsTheyWere);
        assert!(failure.to_string().contains(RECORD), "{failure}");
        assert_eq!((host.text(), mode(&host.at("other-name"))), (before, 0o644));
    }
}

// --- the comparison -----------------------------------------------------------------------

/// `--compare` reads, and makes and changes nothing: neither the lock nor a directory nor the time
/// of a change. (When a file was last read is not looked at here.)
#[test]
fn compare_writes_nothing() {
    let everything = |host: &Host| {
        let mut found = BTreeMap::new();
        see(&host.at(""), &mut found);
        found
    };
    type Make = fn(&Host);
    let hosts: Vec<(&str, Make, bool)> = vec![
        ("nothing at all", |_| {}, true),
        (
            "a file that was never merged",
            |host| host.person("AX"),
            true,
        ),
        ("an empty file", |host| host.write(""), false),
        ("a malformed one", |host| host.write("{"), false),
        (
            "one that was merged",
            |host| {
                host.person("A");
                host.run();
            },
            true,
        ),
        (
            "a damaged record",
            |host| {
                host.person("A");
                host.run();
                std::fs::write(host.own(RECORD), "{").unwrap();
            },
            true,
        ),
        #[cfg(unix)]
        (
            "a wider private directory",
            |host| {
                host.person("A");
                host.run();
                set_mode(&host.own(""), 0o755);
                set_mode(&host.own(RECORD), 0o644);
                set_mode(&host.settings(), 0o644);
            },
            true,
        ),
        (
            "layers that are refused",
            |host| host.layer("enforced", "[]"),
            false,
        ),
    ];
    for (case, make, is_ok) in hosts {
        let host = Host::new();
        make(&host);
        let before = everything(&host);
        // (While another merge runs, too: no lock is waited for.)
        let lock = host
            .places
            .state
            .exists()
            .then(|| ws::provision::lock::take(&host.places.state).unwrap());
        let shown = compare(&host.places);
        drop(lock);
        assert_eq!(shown.is_ok(), is_ok, "{case}");
        if let Err(why) = shown {
            assert!(!why.to_string().contains(PRIVATE), "{why}");
        }
        assert_eq!(everything(&host), before, "{case}");
    }
}

#[test]
fn compare_names_the_state_of_the_next_question() {
    let (host, about) = asked();
    let shown = compare(&host.places).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(
        (shown.state.as_ref(), shown.began),
        (Some(&about), Began::Recorded)
    );
    assert!(shown.is_current && !shown.behind);
    // What it counts with: the repository's lists, the file's, and what waits. And the file.
    let repo = shown
        .repo
        .each_ref()
        .map(|list| list.as_deref().map(letters));
    assert_eq!(repo, [Some("AB".into()), None, None]);
    assert!(shown.live.same(&host.value()));
    let waiting = shown.lists[0].waits.as_ref();
    assert!(matches!(waiting, Some(Unclear::Rules(rules)) if letters(rules) == "X"));
    assert!(is_same(&shown.question, &host.own(QUESTION)));
    // The repository drops B, too: another state, the file of questions is about the old one, and
    // the next run says what this says.
    host.repository("A");
    let shown = compare(&host.places).unwrap_or_else(|why| panic!("{why}"));
    assert!(!shown.is_current);
    assert_ne!(shown.state.as_ref(), Some(&about));
    assert_eq!(shown.state.unwrap(), state(&host.run()));
    host.edit("ours ", "mine ");
    assert!(
        compare(&host.places)
            .unwrap_or_else(|why| panic!("{why}"))
            .behind
    );
    // Without a record there is no state.
    let fresh = Host::new();
    fresh.person("AX");
    let shown = compare(&fresh.places).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!((shown.state, shown.began), (None, Began::First));
}

/// It waits only where the first look finds nothing that can be merged, gives up a file that never
/// rests, and says so.
#[test]
fn compare_waits_only_where_it_must() {
    let pauses = |host: &Host, does: &dyn Fn(usize)| {
        let mut pauses = 0;
        let steps = other(|name, stage| {
            assert_eq!((name, stage), (PAUSE, None));
            pauses += 1;
            does(pauses);
        });
        let ended = compare_with(&host.places, &steps);
        (pauses, ended)
    };
    let host = Host::merged();
    let (times, ended) = pauses(&host, &|_| {});
    assert!(times == 0 && ended.is_ok());
    std::fs::remove_file(host.settings()).unwrap();
    let (times, ended) = pauses(&host, &|_| {});
    assert!(times == 1 && ended.is_ok());
    // Empty at the first look, and whole at the second.
    host.write("");
    let (times, ended) = pauses(&host, &|_| host.person("AX"));
    let shown = ended.unwrap_or_else(|why| panic!("{why}"));
    assert_eq!((times, shown.behind), (1, true));
    // Another one each time.
    host.write("{");
    let (times, ended) = pauses(&host, &|n| host.write("{".repeat(n + 1)));
    let failure = ended.err().unwrap();
    assert!(matches!(failure.why, Why::Changing), "{failure}");
    assert_eq!((times, failure.settings), (3, Fate::AsTheyWere));
}

// --- several at once ----------------------------------------------------------------------

/// Processes of a test's own. Whatever becomes of the test, none of them stays: each is ended,
/// and waited for.
struct Parts(Vec<std::process::Child>);

impl Drop for Parts {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Parts {
    fn are_running(&mut self) -> bool {
        let is_running = |child: &mut std::process::Child| child.try_wait().unwrap().is_none();
        self.0.iter_mut().all(is_running)
    }

    /// What they said, once all have ended. One that takes longer than a minute is ended, so
    /// that it is told what the others saw of it.
    fn ended(mut self) -> Vec<std::process::Output> {
        let until = Instant::now() + Duration::from_secs(60);
        for child in &mut self.0 {
            while child.try_wait().unwrap().is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = child.kill();
        }
        let ended = self.0.drain(..).map(|child| child.wait_with_output());
        ended.map(|ended| ended.unwrap()).collect()
    }
}

/// Runs this very test in processes of its own, each told its part by a variable. (Unix: where
/// they are it is nine hours later than in UTC.)
fn in_processes(case: &str, parts: &[&str], host: &Host) -> Parts {
    let start = |part: &&str| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", case, "--test-threads", "1", "--nocapture"])
            .env("TZ", "TEST-9")
            .env("WS_MERGE_TEST_PART", part)
            .env("WS_MERGE_TEST_HOST", host.at(""))
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let mut started = Parts(Vec::new());
    for part in parts {
        started.0.push(start(part));
    }
    started
}

/// In such a process: its part, and the host. It ends by itself after seven minutes, longer than
/// any test waits: also where whoever started it is gone and cannot end it.
fn part() -> Option<(String, ws::provision::transaction::Places)> {
    let part = std::env::var("WS_MERGE_TEST_PART").ok()?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(420));
        eprintln!("this part of the test did not come to its end");
        std::process::exit(101);
    });
    let root = std::path::PathBuf::from(std::env::var_os("WS_MERGE_TEST_HOST").unwrap());
    let places = ws::provision::transaction::Places {
        repo: root.join("repo"),
        home: root.join("home"),
        state: root.join("state"),
    };
    Some((part, places))
}

/// A part that would never end is gone when the test that started it is left.
#[test]
fn a_part_does_not_outlive_its_test() {
    // The file that it holds locked for as long as it is there.
    let held = |places: &ws::provision::transaction::Places| {
        let mut open = std::fs::OpenOptions::new();
        let open = open.write(true).create(true).truncate(false);
        open.open(places.state.with_file_name("held")).unwrap()
    };
    if let Some((_, places)) = part() {
        let _held = held(&places);
        _held.try_lock().unwrap();
        std::fs::write(places.state.with_file_name("started"), "").unwrap();
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    for fails in [false, true] {
        let host = Host::new();
        let mut parts = in_processes("a_part_does_not_outlive_its_test", &["1"], &host);
        while !host.at("started").exists() {
            assert!(parts.are_running(), "it did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
        let held = held(&host.places);
        assert!(held.try_lock().is_err(), "it is not there");
        let left = Instant::now();
        let test = std::panic::AssertUnwindSafe(move || {
            let _parts = parts;
            if fails {
                std::panic::resume_unwind(Box::new("as a test that fails"));
            }
        });
        assert_eq!(std::panic::catch_unwind(test).is_err(), fails);
        assert!(left.elapsed() < Duration::from_secs(30));
        // (Windows may take a moment to let go of what a process had that has ended.)
        while held.try_lock().is_err() {
            assert!(
                left.elapsed() < Duration::from_secs(30),
                "it is still there"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

/// Four merge again and again while a fifth, which takes no lock, takes an enforced value out by
/// a careful write of its own; a reader finds a whole file every time. The fifth writes in turn
/// as soon as it sees the value, and when the run that put it there has finished its record.
///
/// (What this shows is what is there and what is said in a crowd, not that the four exclude each
/// other: the lock's own tests show that.)
#[test]
fn four_writers_leave_a_whole_file() {
    const TIMES: usize = 40;
    if let Some((_, places)) = part() {
        let stop = places.state.with_file_name("stop");
        let (mut written, mut runs, mut refused) = (0, 0, 0);
        let (mut held, mut longest) = (Duration::ZERO, Duration::ZERO);
        // Where that time went, by step.
        let mut each = BTreeMap::new();
        // One byte for each run of the four that has had the lock and has ended.
        let mut turns = std::fs::OpenOptions::new();
        let turns = turns.read(true).append(true).create(true);
        let turns = turns.open(places.state.with_file_name("turns")).unwrap();
        let had = || turns.metadata().unwrap().len();
        while !stop.exists() {
            // (Longer than the 25 ms between two tries of who waits for the lock. Without it the
            // one that has let go would mostly take it again.)
            std::thread::sleep(Duration::from_millis(30));
            let (began, before) = (Instant::now(), had());
            // The steps of this run, all of them under the lock, which is held from a little
            // before the first. (A copy's name has its time in it.)
            let mut steps = Vec::new();
            let see = other(|name, stage| {
                let is_copy = name.starts_with(|first: char| first.is_ascii_digit());
                let name = if is_copy { "a copy" } else { name };
                steps.push((began.elapsed(), format!("{name} {stage:?}")));
            });
            let ended = ws::provision::transaction::run_with(&places, None, &see);
            steps.push((began.elapsed(), "the end".into()));
            let its = steps[steps.len() - 1].0 - steps[0].0;
            assert!(its < Duration::from_secs(10), "held for {its:?}: {steps:?}");
            // (Added up: who waits for a file that another program has open is at `Written` and
            // `Looked` again and again.)
            for two in steps.windows(2) {
                *each.entry(two[0].1.clone()).or_insert(Duration::ZERO) += two[1].0 - two[0].0;
            }
            (runs, held, longest) = (runs + 1, held + its, longest.max(its));
            // Who waits for the lock may be refused after 10 s: it has no queue, so others can be
            // the quicker ones each time. That is so only if they had their turns meanwhile: one
            // run that holds it for so long is a fault.
            let is_refused = matches!(&ended, Err(Failure { why: Why::Other(why), .. })
                if why.starts_with("another ws has been merging the Claude settings for 10 s"));
            if is_refused {
                let (others, waited) = (had() - before, began.elapsed());
                assert!(others >= 3, "{others} runs in 10 s");
                assert!(
                    waited >= Duration::from_secs(10),
                    "refused after {waited:?}"
                );
                refused += 1;
                // (Both of its first two can be, by chance.)
                assert!(2 * refused <= runs + 2, "{refused} refused of {runs}");
            } else {
                std::io::Write::write_all(&mut &turns, b"x").unwrap();
            }
            match ended {
                Ok(merged) => written += usize::from(merged.written),
                Err(failure) => {
                    // The fifth wrote right after our step: what is there is its, and nothing is
                    // claimed. Or it wrote before, three times over.
                    let is_unsure = failure.settings == Fate::Unknown;
                    let said = failure.to_string();
                    // (Windows: the reader or the fifth holds the file, for longer than is waited.)
                    // (The text of the whole failure begins with the settings' path. The first
                    // look does not wait, and names no file.)
                    let is_held = ["5", "32", "33", "1224"].map(|n| format!("(os error {n})"));
                    let is_held = matches!(&failure.why, Why::Other(why)
                        if (why.contains(NAME) || why.starts_with("it cannot be read"))
                            && is_held.iter().any(|error| why.contains(&error[..])));
                    let is_allowed = is_unsure
                        || is_refused
                        || matches!(failure.why, Why::Changing)
                        || cfg!(windows) && is_held;
                    let is_told = is_unsure || failure.settings == Fate::AsTheyWere;
                    assert!(is_allowed && is_told, "{said}");
                    assert_eq!(said.contains("may have been replaced"), is_unsure, "{said}");
                    assert_eq!(said.contains("as they were"), !is_unsure, "{said}");
                }
            }
        }
        let mut each: Vec<_> = each.into_iter().map(|(step, all)| (all, step)).collect();
        each.sort_by(|one, other| other.cmp(one));
        each.truncate(5);
        println!(
            "written {written}; {runs} runs, {refused} refused; the lock held for {held:?}, at most {longest:?} at once; most of it after {each:?}"
        );
        return;
    }
    // (Told to stop also where this test fails.)
    struct Stop(std::path::PathBuf);
    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.0, "");
        }
    }
    let host = Host::merged();
    let stop = Stop(host.at("stop"));
    let mut children = in_processes(
        "four_writers_leave_a_whole_file",
        &["1", "2", "3", "4"],
        &host,
    );
    let is_finished = || {
        let text = std::fs::read_to_string(host.own(RECORD)).unwrap_or_default();
        json::read(&text).is_ok_and(|record| record.get("pending").is_none())
    };
    let (mut taken_out, mut read) = (0, 0);
    let started = std::time::Instant::now();
    // (Until one of the four has failed, too, or for five minutes: what they said is below.)
    while taken_out < TIMES && started.elapsed().as_secs() < 300 && children.are_running() {
        // (Windows refuses a file for a moment that another program is putting in place.)
        let text = match std::fs::read_to_string(host.settings()) {
            Ok(text) => text,
            Err(_) if cfg!(windows) => continue,
            Err(why) => panic!("it was not there: {why}"),
        };
        let value = json::read(&text).unwrap_or_else(|why| panic!("{why}: {text}"));
        assert!(value.get("env").is_some());
        read += 1;
        if value.get("theme").is_some() && (taken_out % 2 == 0 || is_finished()) {
            let Json::Object(mut members) = value else {
                panic!()
            };
            members.retain(|(name, _)| name != "theme");

            let aside = host.at("aside");
            std::fs::write(&aside, json::write_kept(&Json::Object(members), 2)).unwrap();
            taken_out += usize::from(std::fs::rename(aside, host.settings()).is_ok());
        }
    }
    drop(stop);
    let mut written = 0;
    // (All of them first: where one has waited too long, what the others did meanwhile says why.)
    let ended = children.ended();
    let is_success = ended.iter().all(|ended| ended.status.success());
    assert!(is_success, "{taken_out} {read} {ended:#?}");
    for ended in ended {
        let said = String::from_utf8_lossy(&ended.stdout).into_owned();
        let said = said.split("written ").nth(1).unwrap().lines().next();
        let (number, how) = said.unwrap().split_once(';').unwrap();
        written += number.parse::<usize>().unwrap();
        // (Past the harness, which keeps what a test that passes prints: a refusal that is
        // allowed is to be seen.)
        let _ = std::io::Write::write_all(
            &mut std::io::stderr(),
            format!("one of the four writers: {number} written;{how}\n").as_bytes(),
        );
    }
    assert_eq!(taken_out, TIMES);
    assert!(written >= TIMES / 2 && read > TIMES, "{written} {read}");
    host.run();
    assert_eq!(
        (host.allowed(), host.entry()),
        ("ABX".into(), ("B".into(), "AB".into()))
    );
    assert!(host.said("theme").contains("ours") && host.copies("").len() <= 50);
}

/// The names of the copies are their order. The local time has an hour twice a year in which the
/// newest would come before the oldest: UTC has not.
#[cfg(unix)]
#[test]
fn a_copy_is_named_in_utc() {
    let form = "%Y%m%d-%H%M%S";
    if let Some((_, places)) = part() {
        let local = chrono::Local::now().format("%z").to_string();
        assert_eq!(local, "+0900");
        let ended = ws::provision::transaction::run_with(&places, None, &Alone);
        assert!(ended.unwrap_or_else(|why| panic!("{why}")).written);
        return;
    }
    let host = waiting();
    let before = chrono::Utc::now().format(form).to_string();
    let ended = in_processes("a_copy_is_named_in_utc", &["1"], &host).ended();
    let ended = &ended[0];
    assert!(
        ended.status.success(),
        "{}",
        String::from_utf8_lossy(&ended.stderr)
    );
    let after = chrono::Utc::now().format(form).to_string();
    let copies = host.copies("");
    assert_eq!(copies.len(), 1);
    let time = &copies[0][..before.len()];
    assert!(before.as_str() <= time && time <= after.as_str(), "{time}");
}

/// Two answers at the same moment, in two processes: one is carried out. Both processes are
/// there before either can have the lock. (That one waits for the other is shown by the lock's
/// own tests. Here the looks at the files would be enough for this end.)
#[test]
fn two_answers_at_once() {
    if let Some((part, places)) = part() {
        let (number, about) = part.split_once(' ').unwrap();
        let about = about.to_owned();
        std::fs::write(places.state.with_file_name(number), "").unwrap();
        let answer = ws::provision::transaction::Answer {
            decision: Decision::Drop,
            state: about,
        };
        let ended = ws::provision::transaction::run_with(&places, Some(&answer), &Alone);
        println!(
            "applied {:?};",
            ended.unwrap_or_else(|why| panic!("{why}")).applied
        );
        return;
    }
    let (host, about) = asked();
    let lock = Holder::new(&host.places.state);
    let parts = ["one", "two"].map(|number| format!("{number} {about}"));
    let parts = [&parts[0][..], &parts[1][..]];
    let mut children = in_processes("two_answers_at_once", &parts, &host);
    while !["one", "two"].iter().all(|number| host.at(number).exists()) {
        assert!(children.are_running(), "one ended before the other began");
        std::thread::yield_now();
    }
    drop(lock);
    let mut applied: Vec<bool> = children
        .ended()
        .into_iter()
        .map(|ended| {
            let said = String::from_utf8_lossy(&ended.stdout).into_owned();
            assert!(
                ended.status.success(),
                "{said}{}",
                String::from_utf8_lossy(&ended.stderr)
            );
            said.contains("applied Some(true);")
        })
        .collect();
    applied.sort();
    assert_eq!((applied, host.allowed()), (vec![false, true], "AB".into()));
}
