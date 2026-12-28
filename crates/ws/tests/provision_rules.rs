//! Phase 3, stage 3.1a: whose permission rule is whose (`provision::rules`; the design's 6.5).
//!
//! Pure calculation: nothing here reads or writes a file. Each expected value is worked out from
//! the design's text, not from the program or from the design's model (which is evidence for the
//! design, and is run by nothing here).
//!
//! A rule is a letter in these tests, and nobody's.

use std::collections::BTreeSet;
use std::path::Path;

use ws::core::json::{self, Json};
use ws::provision::rules::{
    Decision, Entries, Entry, LISTS, List, Record, Rule, Step, Unclear, begin, lists, read_record,
    settle, state, write_record,
};

/// A letter for each rule; `-` for none at all (not named, or not in the file).
fn rules(letters: &str) -> Option<Vec<Rule>> {
    (letters != "-").then(|| {
        letters
            .chars()
            .map(|letter| Rule::new(&letter.to_string()))
            .collect()
    })
}

/// The file's list: letters, `-`, or after `=` a JSON text.
fn live(list: &str) -> Option<Json> {
    if let Some(text) = list.strip_prefix('=') {
        return Some(json::read(text).unwrap());
    }
    let text = |rule: &Rule| Json::String(rule.text().to_owned());
    rules(list).map(|rules| Json::Array(rules.iter().map(text).collect()))
}

/// `ours/seen/settled` or `ours/seen/open`.
fn entry(text: &str) -> Entry {
    let fields: Vec<&str> = text.split('/').collect();
    let set = |letters| rules(letters).unwrap().into_iter().collect::<BTreeSet<_>>();
    assert!(["settled", "open"].contains(&fields[2]));
    Entry {
        ours: set(fields[0]),
        seen: set(fields[1]),
        settled: fields[2] == "settled",
    }
}

fn letters<'a>(rules: impl IntoIterator<Item = &'a Rule>) -> String {
    rules.into_iter().map(Rule::text).collect()
}

fn entry_said(entry: &Entry) -> String {
    let settled = if entry.settled { "settled" } else { "open" };
    format!(
        "{}/{}/{settled}",
        letters(&entry.ours),
        letters(&entry.seen)
    )
}

/// Everything an answer holds, as the rows below write it: the list (`-`: it stays as the file
/// has it), the entry, what waits, the numbers, and what was there before the record.
fn said(list: &List) -> String {
    let rules = list.rules.as_ref().map_or("-".into(), letters);
    let waits = match &list.waits {
        None => "nothing".into(),
        Some(Unclear::Rules(unclear)) => letters(unclear),
        Some(Unclear::NotAList) => "no list".into(),
    };
    format!(
        "{rules} {} waits: {waits} +{} -{} ={} there: {}",
        entry_said(&list.entry),
        list.added,
        list.removed,
        list.kept,
        letters(&list.there)
    )
}

const NONE: Option<Decision> = None;
const KEEP: Option<Decision> = Some(Decision::Keep);
const DROP: Option<Decision> = Some(Decision::Drop);
const ADOPT: Option<Decision> = Some(Decision::Adopt);

/// What is asked, the repository's list, the file's, the entry, the decision; the answer.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<Decision>,
    &'static str,
);

/// 6.5's rule and its table of cases, a row for each.
#[rustfmt::skip]
const ROWS: &[Row] = &[
    // Without a record, a list that the repository names.
    ("the repository's list, rule for rule", "XY", "XY", "//open", NONE,
        "XY /XY/settled waits: nothing +0 -0 =0 there: XY"),
    ("the same in another order", "XY", "YX", "//open", NONE,
        "XY /XY/settled waits: nothing +0 -0 =0 there: XY"),
    ("fewer rules: only what was missing is ours", "XY", "X", "//open", NONE,
        "XY Y/XY/settled waits: nothing +1 -0 =0 there: X"),
    ("no list in the file", "XY", "-", "//open", NONE,
        "XY XY/XY/settled waits: nothing +2 -0 =0 there: "),
    ("one more rule than the repository's: a conflict", "XY", "PXY", "//open", NONE,
        "- /XY/open waits: P +0 -0 =0 there: XY"),
    // Without a record, a list that the repository does not name.
    ("a first run does not look at it", "-", "Q", "//settled", NONE,
        "- //settled waits: nothing +0 -0 =0 there: "),
    ("a recovery asks about it", "-", "Q", "//open", NONE,
        "- //open waits: Q +0 -0 =0 there: "),
    ("a recovery with nothing in it", "-", "", "//open", NONE,
        " //settled waits: nothing +0 -0 =0 there: "),
    ("a recovery without it", "-", "-", "//open", NONE,
        "- //settled waits: nothing +0 -0 =0 there: "),
    // With a record.
    ("nothing has changed", "XY", "XY", "XY/XY/settled", NONE,
        "XY XY/XY/settled waits: nothing +0 -0 =0 there: "),
    ("the order is the repository's", "XY", "YX", "XY/XY/settled", NONE,
        "XY XY/XY/settled waits: nothing +0 -0 =0 there: "),
    ("a rule of ours that the repository dropped", "Y", "XY", "XY/XY/settled", NONE,
        "Y Y/XY/settled waits: nothing +0 -1 =0 there: "),
    ("a dropped one that a person had first, or that came back", "Y", "XY", "Y/XY/settled", NONE,
        "- Y/XY/settled waits: X +0 -0 =0 there: "),
    ("a renamed one", "ZY", "XY", "XY/XY/settled", NONE,
        "ZY YZ/XYZ/settled waits: nothing +1 -1 =0 there: "),
    ("one that a person deleted comes back", "XY", "Y", "XY/XY/settled", NONE,
        "XY XY/XY/settled waits: nothing +1 -0 =0 there: "),
    ("a person's stay, behind, in their order", "Y", "QYP", "Y/Y/settled", NONE,
        "YQP Y/Y/settled waits: nothing +0 -0 =2 there: "),
    ("a person's that the repository lists as well", "YP", "YP", "Y/Y/settled", NONE,
        "YP Y/PY/settled waits: nothing +0 -0 =0 there: P"),
    ("a list named for the first time, with a person's rules", "M", "Q", "//settled", NONE,
        "MQ M/M/settled waits: nothing +1 -0 =1 there: "),
    ("a list that is no longer named", "-", "XP", "X/X/settled", NONE,
        "P /X/settled waits: nothing +0 -1 =1 there: "),
    ("one that held only ours", "-", "X", "X/X/settled", NONE,
        " /X/settled waits: nothing +0 -1 =0 there: "),
    ("one that is no longer named, and waits", "-", "PXY", "/XY/open", NONE,
        "- /XY/open waits: PXY +0 -0 =0 there: "),
    ("a list that waits forgets a rule of ours that is gone", "Z", "ZU", "YZ/UYZ/settled", NONE,
        "- Z/UYZ/settled waits: U +0 -0 =0 there: "),
    ("a list that waits gets none of the new rules", "NZ", "ZU", "Z/UZ/settled", NONE,
        "- Z/NUZ/settled waits: U +0 -0 =0 there: "),
    // What is no list of texts.
    ("a number in it", "X", r#"=["X",1]"#, "X/X/settled", NONE,
        "- /X/settled waits: no list +0 -0 =0 there: "),
    ("a text", "X", r#"="X""#, "//open", NONE,
        "- /X/open waits: no list +0 -0 =0 there: "),
    ("a rule that the repository adds meanwhile is remembered", "XN", "=5", "X/X/settled", NONE,
        "- /NX/settled waits: no list +0 -0 =0 there: "),
    ("null", "X", "=null", "X/X/settled", NONE,
        "- /X/settled waits: no list +0 -0 =0 there: "),
    ("no longer named", "-", "=5", "X/X/settled", NONE,
        "- /X/settled waits: no list +0 -0 =0 there: "),
    ("not named, in a recovery", "-", "=5", "//open", NONE,
        "- //open waits: no list +0 -0 =0 there: "),
    ("never named: not looked at", "-", "=5", "//settled", NONE,
        "- //settled waits: nothing +0 -0 =0 there: "),
    // Twice.
    ("ours twice in the file", "X", "XX", "X/X/settled", NONE,
        "X X/X/settled waits: nothing +0 -0 =0 there: "),
    ("a person's twice in the file", "X", "PXP", "X/X/settled", NONE,
        "XPP X/X/settled waits: nothing +0 -0 =2 there: "),
    ("an unclear one twice", "X", "PXP", "//open", NONE,
        "- /X/open waits: P +0 -0 =0 there: X"),
    ("a dropped one of ours twice", "Y", "XYX", "XY/XY/settled", NONE,
        "Y Y/XY/settled waits: nothing +0 -1 =0 there: "),
    ("twice in the repository's", "XX", "-", "//settled", NONE,
        "X X/X/settled waits: nothing +1 -0 =0 there: "),
    // Decisions: X is ours and dropped, U is unclear, P is a person's, Y was there before.
    ("asked", "Y", "XUPY", "X/UXY/settled", NONE,
        "- X/UXY/settled waits: U +0 -0 =0 there: Y"),
    ("kept: only the unclear one, which is a person's from now on", "Y", "XUPY", "X/UXY/settled", KEEP,
        "YUP /XY/settled waits: nothing +0 -1 =2 there: Y"),
    ("dropped: only the unclear one", "Y", "XUPY", "X/UXY/settled", DROP,
        "YP /UXY/settled waits: nothing +0 -2 =1 there: Y"),
    ("adopted: only what was there before, and it still waits", "Y", "XUPY", "X/UXY/settled", ADOPT,
        "- XY/UXY/settled waits: U +0 -0 =0 there: "),
    ("adopted in a list that does not wait", "XY", "XY", "/XY/settled", ADOPT,
        "- XY/XY/settled waits: nothing +0 -0 =0 there: "),
    ("adopted, and the missing rule is not added", "XY", "X", "//open", ADOPT,
        "- X/XY/open waits: nothing +0 -0 =0 there: "),
    ("adopted, and what the repository dropped is not removed", "Y", "XYP", "X/XY/settled", ADOPT,
        "- XY/XY/settled waits: nothing +0 -0 =0 there: "),
    ("adopted, and one of ours is not in the file", "XY", "Y", "X/XY/settled", ADOPT,
        "- Y/XY/settled waits: nothing +0 -0 =0 there: "),
    ("adopted in a list that is not named", "-", "P", "//settled", ADOPT,
        "- //settled waits: nothing +0 -0 =0 there: "),
    ("kept on a first run", "Z", "UZ", "//open", KEEP,
        "ZU /Z/settled waits: nothing +0 -0 =1 there: Z"),
    ("dropped on a first run", "Z", "UZ", "//open", DROP,
        "Z /Z/settled waits: nothing +0 -1 =0 there: Z"),
    ("kept where nothing waits", "Y", "XYP", "XY/XY/settled", KEEP,
        "YP Y/XY/settled waits: nothing +0 -1 =1 there: "),
    ("dropped where nothing waits", "Y", "XYP", "XY/XY/settled", DROP,
        "YP Y/XY/settled waits: nothing +0 -1 =1 there: "),
    ("kept, and no list", "X", "=5", "X/X/settled", KEEP,
        "- /X/settled waits: no list +0 -0 =0 there: "),
    ("dropped, and no list", "X", "=5", "X/X/settled", DROP,
        "- /X/settled waits: no list +0 -0 =0 there: "),
    ("adopted, and no list", "X", "=5", "X/X/settled", ADOPT,
        "- /X/settled waits: no list +0 -0 =0 there: "),
];

#[test]
fn each_case_of_ownership() {
    for (what, repo, list, before, decision, expected) in ROWS {
        let (repo, list) = (rules(repo), live(list));
        let answer = settle(repo.as_deref(), list.as_ref(), &entry(before), *decision);
        assert_eq!(said(&answer), *expected, "{what}");
        if *decision == ADOPT {
            // (It leaves the list to a run: `an_adoption_and_a_run_can_change_places`.)
            assert!(answer.rules.is_none(), "{what}");
            continue;
        }

        // The same again, without a decision: nothing more happens. What waited waits still.
        let result = match &answer.rules {
            None => list,
            Some(rules) => live(&letters(rules)),
        };
        let again = settle(repo.as_deref(), result.as_ref(), &answer.entry, None);
        assert_eq!(
            entry_said(&again.entry),
            entry_said(&answer.entry),
            "{what}"
        );
        assert_eq!((again.added, again.removed), (0, 0), "{what}");
        assert_eq!(letters(&again.there), letters(&answer.there), "{what}");
        let waits = |list: &List| said(list).split("waits: ").nth(1).map(str::to_owned);
        if answer.waits.is_some() {
            assert_eq!(waits(&again), waits(&answer), "{what}");
        } else {
            assert!(again.waits.is_none(), "{what}");
            assert_eq!(live_of(&again, &result), result, "{what}");
        }
    }
}

/// What the file has after an answer.
fn live_of(answer: &List, before: &Option<Json>) -> Option<Json> {
    match &answer.rules {
        None => before.clone(),
        Some(rules) => live(&letters(rules)),
    }
}

/// Every list of up to three of these letters, and none, in each order.
fn every(letters: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    let mut from = 0;
    while from < found.len() {
        let more = letters.chars().filter(|x| !found[from].contains(*x));
        let more: Vec<String> = more.map(|x| format!("{}{x}", found[from])).collect();
        found.extend(more);
        from += 1;
    }
    found
}

/// An adoption changes who owns what, and nothing that a run does or decides: to adopt and then
/// merge is to merge and then adopt, in every small case. Neither the list nor what waits is
/// touched by it, and it forgets no rule of ours that is in the file.
#[test]
fn an_adoption_and_a_run_can_change_places() {
    let mut cases = 0;
    let named = || every("XY").into_iter().map(Some).chain([None]);
    let sets = |letters: &str| -> Vec<BTreeSet<Rule>> {
        let sorted = |list: &String| list.chars().is_sorted();
        let lists = every(letters).into_iter().filter(sorted);
        lists
            .map(|list| rules(&list).unwrap().into_iter().collect())
            .collect()
    };
    for (repo, list) in named().flat_map(|repo| {
        every("XYU")
            .into_iter()
            .map(move |list| (repo.clone(), list))
    }) {
        for seen in sets("XYU") {
            for ours in sets("XYU").into_iter().filter(|ours| ours.is_subset(&seen)) {
                for settled in [false, true] {
                    let entry = Entry {
                        ours: ours.clone(),
                        seen: seen.clone(),
                        settled,
                    };
                    let what = format!("{repo:?} {list} {}", entry_said(&entry));
                    let repo = repo.as_deref().and_then(rules);
                    let start = live(&list);
                    let run = |list: &Option<Json>, entry: &Entry, decision| {
                        let answer = settle(repo.as_deref(), list.as_ref(), entry, decision);
                        (live_of(&answer, list), answer)
                    };
                    let (same, adopted) = run(&start, &entry, ADOPT);
                    assert_eq!(same, start, "{what}");
                    let (merged, first) = run(&start, &entry, NONE);
                    assert_eq!(adopted.entry.settled, settled, "{what}");
                    let waits = |list: &List| {
                        let said = said(list);
                        let (_, waits) = said.split_once("waits: ").unwrap();
                        waits.split_once(" +").unwrap().0.to_owned()
                    };
                    assert_eq!(waits(&adopted), waits(&first), "{what}");
                    let there = |rule: &Rule| list.contains(rule.text());
                    let is_named = |rule: &Rule| repo.iter().flatten().any(|named| named == rule);
                    for rule in seen.iter().filter(|rule| there(rule)) {
                        let is_ours = ours.contains(rule) || is_named(rule);
                        assert_eq!(adopted.entry.ours.contains(rule), is_ours, "{what}");
                    }
                    assert!(adopted.entry.ours.iter().all(there), "{what}");

                    let (then_merged, second) = run(&same, &adopted.entry, NONE);
                    let (_, then_adopted) = run(&merged, &first.entry, ADOPT);
                    assert_eq!(then_merged, merged, "{what}");
                    assert_eq!(
                        entry_said(&second.entry),
                        entry_said(&then_adopted.entry),
                        "{what}"
                    );
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 5_184);
}

/// Without a record every set is empty. A list that the repository does not name is a person's
/// only where nothing shows that there was a record.
#[test]
fn a_first_run_and_a_recovery() {
    let repo = [rules("XY"), rules(""), None];
    let all = |trace| begin(&repo, trace).each_ref().map(entry_said).join(" ");
    assert_eq!(all(false), "//open //open //settled");
    assert_eq!(all(true), "//open //open //open");
}

/// Letters for each of the three lists, and what the record says of each.
fn three<T>(of: impl Fn(&str) -> T, texts: [&str; 3]) -> [T; 3] {
    texts.map(of)
}

/// The file's `permissions` with these lists.
fn permissions(lists: [&str; 3]) -> Json {
    let members = LISTS.iter().zip(three(live, lists));
    let there = members.filter_map(|(name, list)| list.map(|list| (name.to_string(), list)));
    Json::Object(there.collect())
}

/// `permissions` is no object: then none of its lists is one, and each is dealt with as such.
#[test]
fn what_the_lists_of_the_file_are() {
    assert!(lists(None) == [None; 3]);
    assert!(lists(Some(&permissions(["-", "-", "-"]))) == [None; 3]);
    let some = permissions(["X", "-", ""]);
    let found = lists(Some(&some));
    assert!(found.map(|list| list.cloned()) == [live("X"), None, live("")]);
    for text in ["null", "[]", "5", r#""allow""#] {
        let not_an_object = json::read(text).unwrap();
        for list in lists(Some(&not_an_object)) {
            let answer = settle(rules("X").as_deref(), list, &entry("//open"), None);
            assert!(matches!(answer.waits, Some(Unclear::NotAList)), "{text}");
        }
    }
}

/// 6.5, "between the question and the answer": what has changed, and whether the state is still
/// the one that was asked about. In `allow` nothing waits, `ask` waits for U, `deny` has never
/// been named and is not looked at.
#[test]
fn the_state() {
    struct Case {
        salt: u8,
        repo: [&'static str; 3],
        live: [&'static str; 3],
        entries: [&'static str; 3],
    }
    let asked = || Case {
        salt: 7,
        repo: ["XY", "MN", "-"],
        live: ["XYPQ", "MUN", "D"],
        entries: ["XY/XY/settled", "M/MNU/settled", "//settled"],
    };
    let of = |case: &Case| {
        let (repo, entries) = (three(rules, case.repo), three(entry, case.entries));
        state(
            &[case.salt; 16],
            &repo,
            Some(&permissions(case.live)),
            &entries,
        )
    };
    let first = of(&asked());
    assert_eq!(first.len(), 8);
    assert!(
        first.bytes().all(|x| b"0123456789abcdef".contains(&x)),
        "{first}"
    );

    type Change = fn(&mut Case);
    let same: [(&str, Change); 3] = [
        ("nothing", |_| {}),
        ("a rule known to be ours deleted", |case| {
            case.live[0] = "YPQ"
        }),
        ("the repository's in another order", |case| {
            case.live[0] = "PYXQ"
        }),
    ];
    for (what, change) in same {
        let mut case = asked();
        change(&mut case);
        assert_eq!(of(&case), first, "{what}");
    }
    // An ordinary run in between.
    let case = asked();
    let after: Vec<List> = (0..3)
        .map(|n| {
            let (repo, list) = (rules(case.repo[n]), live(case.live[n]));
            settle(
                repo.as_deref(),
                list.as_ref(),
                &entry(case.entries[n]),
                None,
            )
        })
        .collect();
    let left = |n: usize| match &after[n].rules {
        None => live(case.live[n]),
        Some(rules) => live(&letters(rules)),
    };
    let members = LISTS.iter().enumerate();
    let members = members.filter_map(|(n, name)| left(n).map(|list| (name.to_string(), list)));
    let live_after = Json::Object(members.collect());
    let entries: Entries = std::array::from_fn(|n| after[n].entry.clone());
    let again = state(
        &[7; 16],
        &three(rules, case.repo),
        Some(&live_after),
        &entries,
    );
    assert_eq!(again, first, "an ordinary run in between");

    let another: [(&str, Change); 19] = [
        ("another salt", |case| case.salt = 8),
        ("a rule of the person's added", |case| {
            case.live[0] = "XYPQR"
        }),
        ("one removed", |case| case.live[0] = "XYP"),
        ("one moved", |case| case.live[0] = "XYQP"),
        ("a rule added in the list that waits", |case| {
            case.live[1] = "MUNV"
        }),
        ("one of ours deleted there", |case| case.live[1] = "UN"),
        ("the unclear one deleted there", |case| case.live[1] = "MN"),
        ("another order there", |case| case.live[1] = "UMN"),
        ("a rule in the list that is not looked at", |case| {
            case.live[2] = "DE"
        }),
        ("that list gone", |case| case.live[2] = "-"),
        ("that list empty", |case| case.live[2] = ""),
        ("a rule moved to another list", |case| {
            case.live[0] = "XYP";
            case.live[2] = "DQ";
        }),
        ("the repository adds one", |case| case.repo[0] = "XYZ"),
        ("the repository drops one", |case| case.repo[0] = "X"),
        ("the repository has another order", |case| {
            case.repo[0] = "YX"
        }),
        ("the repository names a list, with nothing in it", |case| {
            case.repo[2] = ""
        }),
        ("another decision: a rule is ours now", |case| {
            case.entries[1] = "MN/MNU/settled"
        }),
        ("another record: it has seen one rule more", |case| {
            case.entries[0] = "XY/XYZ/settled"
        }),
        ("a record made anew", |case| {
            case.entries = ["//open", "//open", "//open"]
        }),
    ];
    let mut met = BTreeSet::from([first.clone()]);
    for (what, change) in another {
        let mut case = asked();
        change(&mut case);
        let state = of(&case);
        assert_ne!(state, first, "{what}");
        assert_eq!(state.len(), 8, "{what}");
        assert!(met.insert(state), "{what}: as another one of these");
    }
    // A rule of ours that was dropped, before and after the run that takes it away.
    let (mut before, mut after) = (asked(), asked());
    before.live[0] = "XYZPQ";
    before.entries[0] = "XYZ/XYZ/settled";
    after.entries[0] = "XY/XYZ/settled";
    assert_eq!(of(&before), of(&after));
}

const SETTINGS: &str = "/home/x/.claude/settings.json";

fn record() -> Record {
    Record {
        salt: std::array::from_fn(|n| n as u8 * 17),
        entries: three(entry, ["X/XY/settled", "//open", "//settled"]),
        pending: None,
    }
}

fn stepping() -> Record {
    let step = Step {
        before: Some([0xab; 32]),
        after: [0x01; 32],
        entries: three(entry, ["XZ/XYZ/settled", "M/M/settled", "/D/open"]),
    };
    Record {
        pending: Some(step),
        ..record()
    }
}

/// 6.5, "interrupted between the two files".
#[test]
fn the_file_says_which_step_was_done() {
    let said = |record: &Record, file| record.entries_for(file).each_ref().map(entry_said);
    let old = ["X/XY/settled", "//open", "//settled"];
    let new = ["XZ/XYZ/settled", "M/M/settled", "/D/open"];
    // Ours only what both say, seen what either says, settled only if both say so.
    let unknown = ["X/XYZ/settled", "/M/open", "/D/open"];
    let mut record = stepping();
    assert_eq!(said(&record, Some([0xab; 32])), old);
    assert_eq!(said(&record, Some([0x01; 32])), new);
    assert_eq!(said(&record, Some([0x02; 32])), unknown);
    assert_eq!(said(&record, None), unknown);
    // There was no file when the step began.
    record.pending.as_mut().unwrap().before = None;
    assert_eq!(said(&record, None), old);
    assert_eq!(said(&record, Some([0x01; 32])), new);
    assert_eq!(said(&record, Some([0xab; 32])), unknown);
    // No step: the file does not matter.
    for file in [None, Some([0x01; 32])] {
        assert_eq!(said(&self::record(), file), old);
    }
}

const WRITTEN: &str = r#"{
  "version": 1,
  "settings": "/home/x/.claude/settings.json",
  "salt": "00112233445566778899aabbccddeeff",
  "lists": {
    "allow": {
      "ours": [
        "X"
      ],
      "seen": [
        "X",
        "Y"
      ],
      "settled": true
    },
    "ask": {
      "ours": [],
      "seen": [],
      "settled": false
    },
    "deny": {
      "ours": [],
      "seen": [],
      "settled": true
    }
  }
}
"#;

#[test]
fn a_record_is_read_as_it_was_written() {
    let settings = Path::new(SETTINGS);
    let written = String::from_utf8(write_record(&record(), settings)).unwrap();
    assert_eq!(written, WRITTEN);
    let mut without_a_file = stepping();
    without_a_file.pending.as_mut().unwrap().before = None;
    let mut odd = record();
    let odd_rule = Rule::new("Bash(\"é\" \\ \u{1}\u{2028}\n:*)");
    odd.entries[2].seen.insert(odd_rule);
    for record in [record(), stepping(), without_a_file, odd] {
        let bytes = write_record(&record, settings);
        assert!(read_record(&bytes, settings) == Ok(record));
    }
}

/// What cannot be used is said in fixed words, which name nothing that is in it.
#[test]
fn a_record_that_cannot_be_used_is_not() {
    let settings = Path::new(SETTINGS);
    let why = |text: &str| read_record(text.as_bytes(), settings).err();
    let changed = |from: &str, to: &str| {
        assert_eq!(WRITTEN.matches(from).count(), 1, "{from}");
        WRITTEN.replacen(from, to, 1)
    };
    let step = String::from_utf8(write_record(&stepping(), settings)).unwrap();
    let step = |from: &str, to: &str| {
        assert!(step.contains(from), "{from}");
        step.replacen(from, to, 1)
    };
    let (ab, one) = ("ab".repeat(32), "01".repeat(32));

    assert_eq!(why(WRITTEN), None);
    for later in ["2", "10", "18446744073709551615"] {
        let text = changed("\"version\": 1", &format!("\"version\": {later}"));
        assert_eq!(why(&text), Some("of a later version"));
    }
    // (A later version may have anything else in it, and still says so.)
    assert_eq!(why(r#"{"version": 2}"#), Some("of a later version"));
    let other = changed(SETTINGS, "/home/y/.claude/settings.json");
    assert_eq!(why(&other), Some("about another file"));

    let damaged = [
        String::new(),
        "null".into(),
        "{}".into(),
        // (It does not say what it is about: that is not another file.)
        r#"{"version": 1}"#.into(),
        changed(&format!("\"{SETTINGS}\""), "5"),
        // One of ours that the repository has never listed.
        changed("\"ours\": [\n        \"X\"", "\"ours\": [\n        \"Z\""),
        step(
            "\"ours\": [\n          \"M\"",
            "\"ours\": [\n          \"N\"",
        ),
        WRITTEN[..WRITTEN.len() / 2].into(),
        // One text for one record.
        WRITTEN.trim_end().into(),
        format!("{WRITTEN}\n"),
        WRITTEN.replace("  ", " "),
        changed("\"version\": 1", "\"version\": 0"),
        changed("\"version\": 1", "\"version\": 1.0"),
        changed("\"version\": 1", "\"version\": -2"),
        changed("\"version\": 1", "\"version\": \"1\""),
        changed("  \"version\": 1,\n", ""),
        changed("aabbccddeeff", "AABBCCDDEEFF"),
        changed("ddeeff", "ddee"),
        changed("ddeeff", "ddeeffff"),
        changed("ddeeff", "ddeegg"),
        changed("ddeeff", "ddee+f"),
        changed("ddeeff", "ddeeé"),
        changed(
            "\"settled\": false",
            "\"settled\": false,\n      \"more\": 1",
        ),
        changed("\"settled\": false", "\"settled\": null"),
        changed(
            "        \"X\",\n        \"Y\"\n",
            "        \"Y\",\n        \"X\"\n",
        ),
        changed(
            "        \"X\",\n        \"Y\"\n",
            "        \"X\",\n        \"X\"\n",
        ),
        changed("\"X\",\n        \"Y\"", "\"X\",\n        5"),
        changed("\"deny\"", "\"denied\""),
        changed(
            "\"settings\": \"/home/x/.claude/settings.json\",\n",
            "\"settings\": \"/home/x/.claude/settings.json\",\n  \"more\": 1,\n",
        ),
        step(&ab, &ab[..62]),
        step(&format!("\"{ab}\""), "5"),
        step(&format!("  \"after\": \"{one}\",\n"), ""),
        step("\"pending\": {", "\"pending\": null, \"was\": {"),
    ];
    for (n, text) in damaged.iter().enumerate() {
        assert_eq!(why(text), Some("damaged"), "{n}");
    }
    let not_text = [WRITTEN.as_bytes(), b"\xff"].concat();
    assert!(read_record(&not_text, settings).err() == Some("damaged"));
}

/// The path that the record is about, though it is no text: another one is told from it.
#[cfg(unix)]
#[test]
fn a_record_is_about_one_path_whatever_is_in_it() {
    use std::os::unix::ffi::OsStrExt;
    let path = |bytes| Path::new(std::ffi::OsStr::from_bytes(bytes));
    let one = write_record(&record(), path(b"/home/\xff/settings.json"));
    assert!(read_record(&one, path(b"/home/\xff/settings.json")).is_ok());
    let other = read_record(&one, path(b"/home/\xfe/settings.json"));
    assert!(other.err() == Some("about another file"));
}
