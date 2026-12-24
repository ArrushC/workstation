//! The histories of `provision_histories.rs`, taken by the real transaction beside the test's own
//! ordering: every run and every comparison of a history is made on a host as well, by
//! `provision::transaction`, and what it leaves is held to what the ordering leaves: the lists,
//! the record, what waits, what a decision has to name, and how the run ended. So what is found
//! true of one is true of the other.
//!
//! What a person or another program did in between is put on the host right before that (`sync`).
//!
//! **What is not compared here,** because the ordering has none of it: settings that are absent,
//! malformed or have no lists; modes and metadata; the rest of what is merged but one value; what
//! a run says it began with, its notes, its copies, the question file, and `behind`. A run is
//! stopped here only before the settings are made and after they are in their place, an adoption
//! nowhere, and the directory is replaced on Unix only, and only when the settings are in their
//! place. A merge that writes the record alone meets no edit. `provision_transaction` and
//! `provision_ownership` have those.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use sha2::{Digest, Sha256};
use ws::core::json::{self, Json};
use ws::provision::folder::Stage;
use ws::provision::rules::{Decision, Entries, LISTS, Record};
use ws::provision::transaction::{Failure, Fate, Merged, Why, compare};

use crate::settings_host::{COPIES, Host, NAME, RECORD, other};
use crate::{End, How, Outcome, Three, World};

/// The lists of a file, and its other setting.
pub type Content = (Three, usize);

pub struct Beside {
    host: Host,
    /// The records of the other side, and the host's own of the same moment.
    records: BTreeMap<Vec<u8>, Vec<u8>>,
    /// What stands for what: states, and salts.
    states: BTreeMap<String, String>,
    salts: BTreeMap<[u8; 16], [u8; 16]>,
    /// How many runs were made, by how they ended; and how many times settings were replaced.
    pub ends: BTreeMap<String, usize>,
    pub replaced: usize,
}

struct Killed;

/// The settings with this content, the lists in this order.
fn text(content: &Content, order: &[usize]) -> Vec<u8> {
    let (lists, other) = content;
    let there = order
        .iter()
        .filter_map(|n| Some((LISTS[*n].to_owned(), crate::json(lists[*n].as_ref()?))));
    let value = Json::Object(vec![
        ("permissions".to_owned(), Json::Object(there.collect())),
        ("other".to_owned(), Json::text(other.to_string())),
    ]);
    json::write_kept(&value, 2).into_bytes()
}

fn content(host: &Host) -> Option<Content> {
    let text = std::fs::read_to_string(host.settings()).ok()?;
    let value = json::read(&text).unwrap();
    let permissions = value.get("permissions").unwrap();
    let list = |name| match permissions.get(name)? {
        Json::Array(rules) => Some(
            rules
                .iter()
                .map(|rule| rule.as_str().unwrap().chars().next().unwrap())
                .collect(),
        ),
        _ => Some(vec![crate::BROKEN]),
    };
    let other = value.get("other").unwrap().as_str().unwrap();
    Some((LISTS.map(list), other.parse().unwrap()))
}

/// Puts this content into the settings, as a program does that knows nothing of `ws`. For the
/// other side the same content is the same file. So here it gets the very bytes that a pending
/// step is about, if one is about this content: only the order of the lists can differ.
fn put(host: &Host, wanted: &Content) {
    let step = std::fs::read(host.own(RECORD)).ok();
    let step = step.and_then(|_| host.record().pending);
    let is_known = |bytes: &Vec<u8>| {
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let of = |step: &ws::provision::rules::Step| [step.before, Some(step.after)];
        step.as_ref()
            .is_some_and(|step| of(step).contains(&Some(digest)))
    };
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let known = orders.map(|order| text(wanted, &order));
    match known.iter().find(|bytes| is_known(bytes)) {
        Some(known) if std::fs::read(host.settings()).ok().as_ref() == Some(known) => {}
        Some(known) => host.write(known),
        None if content(host).as_ref() == Some(wanted) => {}
        None => host.write(&known[0]),
    }
}

impl Beside {
    pub fn new() -> Beside {
        let host = Host::new();
        host.layer("seed", "{}");
        Beside {
            host,
            records: BTreeMap::new(),
            states: BTreeMap::new(),
            salts: BTreeMap::new(),
            ends: BTreeMap::new(),
            replaced: 0,
        }
    }

    /// The host as the other side is now.
    pub fn sync(&mut self, w: &World) {
        let named = LISTS.iter().zip(&w.repo);
        let named = named
            .filter_map(|(name, list)| Some(((*name).to_owned(), crate::json(list.as_ref()?))));
        let enforced = Json::Object(vec![(
            "permissions".to_owned(),
            Json::Object(named.collect()),
        )]);
        let enforced = json::write_kept(&enforced, 2);
        self.host.layer("enforced", &enforced);
        let (own, record) = (self.host.own(""), self.host.own(RECORD));
        match &w.record {
            Some(bytes) => {
                let bytes = &self.records[bytes];
                // (It is put back with its directory, where that was lost.)
                std::fs::create_dir_all(&own).unwrap();
                if std::fs::read(&record).ok().as_ref() != Some(bytes) {
                    std::fs::write(&record, bytes).unwrap();
                }
            }
            None if w.trace => {
                std::fs::create_dir_all(&own).unwrap();
                let _ = std::fs::remove_file(&record);
            }
            None if own.exists() => std::fs::remove_dir_all(&own).unwrap(),
            None => {}
        }
        put(&self.host, &(w.live.clone(), w.other));
    }

    /// The same run on the host. `during`: what the file became by each edit that another program
    /// made while the other side's run was on.
    pub fn run(&mut self, how: &How, during: &[Content], outcome: &Outcome) {
        let host = &self.host;
        let answer = how.decision.as_ref();
        let is_adoption = answer.is_some_and(|(decision, _)| *decision == Decision::Adopt);
        // (A state that was never shown here is one that cannot be meant.)
        let answer = answer.map(|(decision, about)| {
            let about = self.states.get(about).map_or("00000000", String::as_str);
            (*decision, about)
        });
        let (mut edited, mut replaced, mut met) = (0, 0, false);
        let mut before = Vec::new();
        let steps = other(|name, stage| {
            let is_last_look = stage == Some(Stage::Written);
            if is_last_look
                && name == if is_adoption { RECORD } else { NAME }
                && let Some(content) = during.get(edited)
            {
                put(host, content);
                edited += 1;
            }
            if name != NAME {
                return;
            }
            if stage == Some(Stage::Looked) {
                before = std::fs::read(host.settings()).unwrap();
                assert!(
                    is_kept(host, &before),
                    "it is about to be replaced, and not kept"
                );
            }
            replaced += usize::from(stage == Some(Stage::Placed));
            if stage == Some(Stage::Placed) && how.swapped {
                let away = host.at(&format!("away-{}", self.ends.values().sum::<usize>()));
                std::fs::rename(host.claude(), away).unwrap();
                host.write(&before);
                met = true;
            }
            if stage == Some(Stage::Placed)
                && outcome.end == End::Unfinished
                && let Some(older) = &how.older
            {
                std::fs::write(host.own(RECORD), &self.records[older]).unwrap();
                met = true;
            }
            let at = [Stage::Made, Stage::Placed];
            if outcome.end == End::Stopped && stage == Some(at[how.stop - 1]) {
                resume_unwind(Box::new(Killed));
            }
        });
        let ended = catch_unwind(AssertUnwindSafe(|| host.run_with(answer, &steps)));

        self.replaced += replaced;
        *self.ends.entry(format!("{:?}", outcome.end)).or_default() += 1;
        let ended = match ended {
            Err(why) if why.is::<Killed>() => return,
            Err(why) => resume_unwind(why),
            Ok(ended) => ended,
        };
        assert_eq!(edited, during.len(), "a moment for an edit did not come");
        match (outcome.end, ended) {
            (End::Done | End::Waits | End::NotApplied, Ok(merged)) => {
                self.answered(outcome, &merged, how, is_adoption);
            }
            (End::Unfinished, Ok(merged)) => {
                assert!(met && merged.written && !merged.notes.is_empty());
                // (Nothing of it is in the record that is there: rules that were to go are gone.)
                let decision = how.decision.as_ref().map(|(decision, _)| *decision);
                let is_done = decision.map(|decision| decision == Decision::Drop);
                assert!(merged.applied == is_done || merged.applied == Some(false));
                assert_eq!(merged.state, None);
            }
            (End::Replaced, Err(failure)) => {
                let is_so = matches!(failure.why, Why::DirectoryReplaced);
                assert!(met && is_so && failure.settings == Fate::Unknown);
            }
            (End::Changing, Err(failure)) => {
                let Failure { why, settings, .. } = &failure;
                let is_so = matches!(why, Why::Changing) && *settings == Fate::AsTheyWere;
                assert!(is_so, "{failure}");
            }
            (end, Ok(_)) => panic!("{end:?}, and here it was merged"),
            (end, Err(failure)) => panic!("{end:?}, and here: {failure}"),
        }
    }

    fn answered(&mut self, outcome: &Outcome, merged: &Merged, how: &How, is_adoption: bool) {
        let is_applied = outcome.end != End::NotApplied;
        assert_eq!(merged.applied, how.decision.as_ref().map(|_| is_applied));
        assert!(!is_adoption || !merged.written);
        // (An adoption that is not carried out has no lists on the other side.)
        if is_applied || !is_adoption {
            let waits = merged.lists.each_ref().map(|list| match &list.waits {
                None => String::new(),
                Some(ws::provision::rules::Unclear::Rules(rules)) => crate::letters(rules),
                Some(ws::provision::rules::Unclear::NotAList) => crate::BROKEN.to_string(),
            });
            assert_eq!(waits, outcome.waits);
        }
        self.stands_for(outcome.state.as_ref(), merged.state.as_ref());
    }

    /// One state here for one there, and none for none.
    fn stands_for(&mut self, there: Option<&String>, here: Option<&String>) {
        let (Some(there), Some(here)) = (there, here) else {
            assert_eq!((there, here), (None, None));
            return;
        };
        let known = self.states.entry(there.clone()).or_insert(here.clone());
        assert_eq!(known, here, "another state than before");
        let count = self.states.values().filter(|state| *state == here).count();
        assert_eq!(count, 1, "one state for two");
    }

    pub fn compares(&mut self, state: &str) {
        let before = self.host.tree();
        let compared = compare(&self.host.places).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(self.host.tree(), before);
        self.stands_for(Some(&state.to_owned()), compared.state.as_ref());
    }

    /// The host is left as the other side is.
    pub fn agrees(&mut self, w: &World) {
        let host = &self.host;
        let now = content(host).unwrap();
        assert_eq!(now, (w.live.clone(), w.other), "the settings");
        let Some(there) = &w.record else {
            assert!(!host.own(RECORD).exists(), "a record");
            return;
        };
        let (bytes, there, here) = (there.clone(), crate::read(there), host.record());
        let (ours, theirs) = (entries(&here.entries), entries(&there.entries));
        assert_eq!(ours, theirs, "the record's entries");
        let digests = (
            crate::digest(&w.live, w.other),
            Sha256::digest(std::fs::read(host.settings()).unwrap()).into(),
        );
        let step = |record: &Record, now: [u8; 32]| {
            let step = record.pending.as_ref()?;
            let is_now = [step.before == Some(now), step.after == now];
            Some((entries(&step.entries), is_now))
        };
        assert_eq!(
            step(&here, digests.1),
            step(&there, digests.0),
            "the pending step"
        );
        let salt = *self.salts.entry(there.salt).or_insert(here.salt);
        assert_eq!(salt, here.salt, "another salt");
        self.records
            .insert(bytes, std::fs::read(host.own(RECORD)).unwrap());
    }
}

/// What a record says of each list, in letters: ours, seen, and whether it is settled.
fn entries(entries: &Entries) -> [(String, String, bool); 3] {
    entries.each_ref().map(|entry| {
        let [ours, seen] = [&entry.ours, &entry.seen].map(crate::letters);
        (ours, seen, entry.settled)
    })
}

/// Whether one of the copies is of these very bytes.
fn is_kept(host: &Host, bytes: &[u8]) -> bool {
    std::fs::read_dir(host.own(COPIES))
        .unwrap()
        .any(|copy| std::fs::read(copy.unwrap().path()).unwrap() == bytes)
}
