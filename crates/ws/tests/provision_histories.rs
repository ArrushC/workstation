//! Phase 3, stage 3.1a: whose permission rule is whose, over whole histories (the design's 6.5).
//!
//! The rule under test (`provision::rules`) knows the settings file, the repository's lists and
//! the record. The world here knows two things more: who put each rule into the file, and what a
//! person was shown before they decided. After every step it asks whether anything was misread.
//!
//! **What is `ws` here and what is the test's.** `begin`, `settle`, `state`, `entries_for` and
//! the reading and writing of the record are the program's. The order in which a run uses them
//! (`World::ordered`) is written here from the design, and the real transaction takes the same
//! steps beside it (`beside`): in every written-out case, and in some of the generated ones. The
//! cases are those of the design's model, written again from the design; the model is evidence
//! for the design, and is run by nothing here.
//!
//! A rule is a letter in these tests, and nobody's.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use sha2::{Digest, Sha256};
use ws::core::json::Json;
use ws::provision::rules::{
    self, Decision, Entries, Entry, LISTS, Lists, Record, Rule, Step, Unclear,
};

#[path = "support/beside.rs"]
mod beside;
#[path = "support/generate.rs"]
mod generate;
#[path = "support/settings_host.rs"]
mod settings_host;
use beside::{Beside, Content};
use generate::Generator;

const SEED: u64 = 20_261_222;
const HISTORIES: u64 = 20_000;
/// In each of four parts, beside the real transaction.
const BESIDE: u64 = 100;
const NAMES: [char; 5] = ['a', 'b', 'c', 'd', 'e'];
const SETTINGS: &str = "/home/x/.claude/settings.json";
/// The two lists that the histories use. The third is there, and stays empty.
const ALLOW: usize = 0;
const ASK: usize = 1;

/// Stands in a list of the file for what is there and is no list of texts. It is no rule.
const BROKEN: char = '!';

/// The three lists, of the file or of the repository; `None`: not there, not named.
type Three = [Option<Vec<char>>; 3];
type Item = (usize, char);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Ws,
    Person,
}

/// How a rule can be misread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A person's counts as ours.
    Claimed,
    /// One of ours counts as a person's, in a settled list.
    LetGo,
}

/// The residual cases of the design's 6.5 that a misreading can come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Case {
    /// 1: ours, and written again, wanted as well, or brought back by a person.
    Again,
    /// 3: an older record was put back.
    Older,
    /// 4: ours from before the record began, and no trace of an earlier one.
    Before,
}

/// What has just happened, by which the residual cases that it can make are known.
#[derive(Clone, Copy)]
enum Event {
    Edit,
    RecordPutBack,
    FilePutBack,
    /// The settings that a run wrote are lost, and its record is not. That may misread nothing but
    /// a rule that a person's decision had just dropped, and that the record has never seen listed.
    SettingsLost,
    /// `first`: nothing showed that there had been a record.
    Run {
        first: bool,
    },
    GaveUp {
        first: bool,
    },
}

/// What a person or another program does to the file.
#[derive(Clone, Copy, Debug)]
enum Edit {
    Add(usize, char),
    Delete(usize, char),
    Reorder(usize),
    /// A rule that is there, once more.
    Again(usize, char),
    /// Something that is no list in its place. The next `Add` puts it right, from the
    /// repository's list as it is then.
    Break(usize),
    /// Another setting.
    Other,
}

#[derive(Clone, Default)]
struct How {
    decision: Option<(Decision, String)>,
    /// The run dies after its first or its second write.
    stop: usize,
    /// One for each attempt, between the first write and the last look.
    edits: Vec<Edit>,
    /// The directory is replaced.
    swapped: bool,
    /// A record that is put back between the first and the last write.
    older: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Done,
    Waits,
    NotApplied,
    Stopped,
    Replaced,
    /// Whether rules were to go, and are gone: by a decision that was about this state.
    Unfinished(bool),
    Changing,
}

#[derive(Debug)]
struct Outcome {
    end: End,
    /// The unclear rules of each list, which is all that a list can wait for here.
    waits: [String; 3],
    state: Option<String>,
}

type Truth = [BTreeMap<char, Whose>; 3];
type Saved = (Three, Truth, usize);

struct World {
    g: Generator,
    repo: Three,
    live: Three,
    truth: Truth,
    /// Another setting in the file.
    other: usize,
    record: Option<Vec<u8>>,
    trace: bool,
    salts: u8,
    /// Every rule that the repository has ever listed here.
    ever: [BTreeSet<char>; 3],
    /// The misreadings that a residual case allows, for as long as they last.
    gap: BTreeMap<(usize, char, Kind), Case>,
    /// What the file had when a run last finished, and what runs wrote into it since.
    last: [BTreeSet<char>; 3],
    /// An older record was put back, and no run has finished since.
    older: bool,
    /// What the repository listed when a run finished, since the record began, without what a
    /// person has said is theirs; and the same for every record that can be put back.
    listed: [BTreeSet<char>; 3],
    listed_by: BTreeMap<Vec<u8>, [BTreeSet<char>; 3]>,
    /// What a person has said by a decision.
    declared: BTreeMap<Item, Whose>,
    /// What the last run's decision dropped.
    dropped: BTreeSet<Item>,
    /// For each state, what a person was shown with it: what is unclear, and what was there
    /// before the record.
    shown: BTreeMap<String, [BTreeSet<Item>; 2]>,
    /// How many decisions with something to decide were carried out: keep, drop, adopt.
    decided: [usize; 3],
    states: Vec<String>,
    files: Vec<Saved>,
    records: Vec<Vec<u8>>,
    breaches: Vec<&'static str>,
    gaps: BTreeMap<Case, usize>,
    /// What the file became by each edit during the last run.
    during: Vec<Content>,
    /// The real transaction, which takes the same steps.
    beside: Option<Beside>,
}

fn rule(letter: char) -> Rule {
    Rule::new(&letter.to_string())
}

fn letters<'a>(rules: impl IntoIterator<Item = &'a Rule>) -> String {
    rules.into_iter().map(Rule::text).collect()
}

fn has(rules: &BTreeSet<Rule>, letter: char) -> bool {
    rules.contains(&rule(letter))
}

fn json(rules: &[char]) -> Json {
    if rules == [BROKEN] {
        return Json::text("no list");
    }
    Json::Array(rules.iter().map(|x| Json::text(x.to_string())).collect())
}

/// The file's `permissions`.
fn permissions(lists: &Three) -> Json {
    let there = LISTS.iter().zip(lists);
    Json::Object(
        there
            .filter_map(|(name, list)| list.as_ref().map(|list| ((*name).to_owned(), json(list))))
            .collect(),
    )
}

fn digest(lists: &Three, other: usize) -> [u8; 32] {
    Sha256::digest(format!("{lists:?} {other}")).into()
}

fn named(repo: &Three) -> Lists {
    repo.each_ref().map(|list| {
        list.as_ref()
            .map(|list| list.iter().map(|x| rule(*x)).collect())
    })
}

fn read(record: &[u8]) -> Record {
    rules::read_record(record, Path::new(SETTINGS)).unwrap_or_else(|why| panic!("a record: {why}"))
}

/// One list settled: what it becomes, what the record says of it, and the unclear rules
/// (`BROKEN` for a list that waits because it is none).
fn settled(
    repo: &Option<Vec<char>>,
    live: &Option<Vec<char>>,
    entry: &Entry,
    decision: Option<Decision>,
) -> (Option<Vec<char>>, Entry, BTreeSet<char>) {
    let repo: Option<Vec<Rule>> = repo
        .as_ref()
        .map(|list| list.iter().map(|x| rule(*x)).collect());
    let list = live.as_ref().map(|list| json(list));
    let answer = rules::settle(repo.as_deref(), list.as_ref(), entry, decision);
    let result = match &answer.rules {
        None => live.clone(),
        Some(rules) => Some(letters(rules).chars().collect()),
    };
    let unclear = match &answer.waits {
        None => String::new(),
        Some(Unclear::Rules(unclear)) => letters(unclear),
        Some(Unclear::NotAList) => BROKEN.to_string(),
    };
    (result, answer.entry, unclear.chars().collect())
}

impl World {
    fn new(g: Generator, repo: Three, live: Three, truth: Truth) -> World {
        World {
            g,
            ever: repo
                .each_ref()
                .map(|list| list.iter().flatten().copied().collect()),
            repo,
            live,
            truth,
            other: 0,
            record: None,
            trace: false,
            salts: 0,
            gap: BTreeMap::new(),
            last: Default::default(),
            older: false,
            listed: Default::default(),
            listed_by: BTreeMap::new(),
            declared: BTreeMap::new(),
            dropped: BTreeSet::new(),
            shown: BTreeMap::new(),
            decided: [0; 3],
            states: Vec::new(),
            files: Vec::new(),
            records: Vec::new(),
            breaches: Vec::new(),
            gaps: BTreeMap::new(),
            during: Vec::new(),
            beside: None,
        }
    }

    fn beside(mut self) -> World {
        self.beside = Some(Beside::new());
        self
    }

    fn saved(&self) -> Saved {
        (self.live.clone(), self.truth.clone(), self.other)
    }

    /// What there is before a step, for a step that puts it back.
    fn snap(&mut self) {
        self.files.push(self.saved());
        if let Some(record) = self.record.clone() {
            self.listed_by.insert(record.clone(), self.listed.clone());
            self.records.push(record);
        }
    }

    // ---- judging

    fn misread(&self, entries: &Entries) -> BTreeSet<(usize, char, Kind)> {
        let mut found = BTreeSet::new();
        for (n, entry) in entries.iter().enumerate() {
            for x in self.live[n].iter().flatten().copied() {
                let is_ours = has(&entry.ours, x);
                match self.truth[n][&x] {
                    Whose::Person if is_ours => found.insert((n, x, Kind::Claimed)),
                    Whose::Ws if entry.settled && !is_ours && !has(&entry.seen, x) => {
                        found.insert((n, x, Kind::LetGo))
                    }
                    _ => false,
                };
            }
        }
        found
    }

    /// The residual case by which `event` may make this misreading.
    fn allowed(&self, event: Event, (n, x, kind): (usize, char, Kind)) -> Option<Case> {
        let by_person = || {
            // (The whole file is what an interrupted run was about to change, or to write.)
            let pending = self
                .record
                .as_deref()
                .and_then(|record| read(record).pending);
            let now = digest(&self.live, self.other);
            let is_known =
                pending.is_some_and(|step| step.before == Some(now) || step.after == now);
            // (The second: no run that finished has seen it gone.)
            if kind == Kind::Claimed && (is_known || self.last[n].contains(&x)) {
                return Some(Case::Again);
            }
            (self.older && kind == Kind::Claimed).then_some(Case::Older)
        };
        // (A list that the repository names is asked about, by a first run too.)
        let is_let_go = kind == Kind::LetGo;
        let by_run = |first| (first && is_let_go && self.repo[n].is_none()).then_some(Case::Before);
        // (One that the record has seen listed is asked about.)
        let is_unknown = is_let_go && !self.listed[n].contains(&x);
        match event {
            Event::Edit => by_person(),
            Event::RecordPutBack => (!is_let_go || is_unknown).then_some(Case::Older),
            Event::FilePutBack if kind == Kind::Claimed => Some(Case::Again),
            Event::FilePutBack => is_unknown.then_some(Case::Before),
            Event::SettingsLost => {
                let is_undone = is_unknown && self.dropped.contains(&(n, x));
                is_undone.then_some(Case::Before)
            }
            Event::Run { first } => by_run(first),
            Event::GaveUp { first } => by_person().or(by_run(first)),
        }
    }

    fn judge(&mut self, event: Event, entries: Option<&Entries>) {
        let now = entries
            .map(|entries| self.misread(entries))
            .unwrap_or_default();
        self.gap.retain(|item, _| now.contains(item));
        for item in now {
            if self.gap.contains_key(&item) {
                continue;
            }
            match self.allowed(event, item) {
                Some(case) => {
                    self.gap.insert(item, case);
                    *self.gaps.entry(case).or_default() += 1;
                }
                None => self.breaches.push(match item.2 {
                    Kind::Claimed => "a person's rule is claimed",
                    Kind::LetGo => "a rule of ours is let go",
                }),
            }
        }
    }

    /// The entries that count now, if there is a record.
    fn now(&self) -> Option<Entries> {
        let record = read(self.record.as_deref()?);
        Some(record.entries_for(Some(digest(&self.live, self.other))))
    }

    fn judge_now(&mut self, event: Event) {
        let entries = self.now();
        self.judge(event, entries.as_ref());
    }

    // ---- what a person or another program does

    fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Break(n) => {
                self.live[n] = Some(vec![BROKEN]);
                self.truth[n] = BTreeMap::from([(BROKEN, Whose::Person)]);
            }
            Edit::Add(n, x) if self.live[n].as_deref() == Some(&[BROKEN]) => {
                let mut list = self.repo[n].clone().unwrap_or_default();
                if !list.contains(&x) {
                    list.push(x);
                }
                self.truth[n] = list.iter().map(|x| (*x, Whose::Person)).collect();
                self.declared.retain(|(list, _), _| *list != n);
                self.live[n] = Some(list);
            }
            Edit::Again(n, x) => {
                let list = self.live[n].iter_mut().flatten();
                if list.into_iter().any(|there| *there == x) {
                    self.live[n].as_mut().unwrap().push(x);
                }
            }
            Edit::Add(n, x) => {
                let list = self.live[n].get_or_insert_default();
                if !list.contains(&x) {
                    list.push(x);
                    self.truth[n].insert(x, Whose::Person);
                    self.declared.remove(&(n, x));
                }
            }
            Edit::Delete(n, x) => {
                if let Some(list) = &mut self.live[n] {
                    list.retain(|there| *there != x);
                    self.truth[n].remove(&x);
                }
            }
            Edit::Reorder(n) => {
                let mut list = self.live[n].take();
                if let Some(list) = &mut list {
                    for end in (1..list.len()).rev() {
                        list.swap(end, self.g.below(end + 1));
                    }
                }
                self.live[n] = list;
            }
            Edit::Other => self.other += 1,
        }
    }

    fn person(&mut self, edit: Edit) {
        self.snap();
        self.edit(edit);
        self.judge_now(Event::Edit);
    }

    fn repository(&mut self, n: usize, rules: Option<&str>) {
        self.snap();
        self.repo[n] = rules.map(|rules| rules.chars().collect());
        self.ever[n].extend(self.repo[n].iter().flatten());
    }

    fn lose_record(&mut self) {
        self.snap();
        self.trace |= self.record.is_some();
        self.record = None;
        self.listed = Default::default();
        self.gap.clear();
    }

    fn lose_state(&mut self) {
        self.snap();
        self.trace = false;
        self.record = None;
        self.listed = Default::default();
        self.gap.clear();
    }

    fn put_back_record(&mut self, record: Vec<u8>) {
        self.snap();
        self.listed = self.listed_by[&record].clone();
        self.record = Some(record);
        self.trace = true;
        self.older = true;
        self.judge_now(Event::RecordPutBack);
    }

    fn put_back_file(&mut self, saved: Saved, event: Event) {
        self.snap();
        (self.live, self.truth, self.other) = saved;
        for ((n, x), whose) in &self.declared {
            if let Some(truth) = self.truth[*n].get_mut(x) {
                *truth = *whose;
            }
        }
        self.judge_now(event);
    }

    // ---- what `ws` does

    fn state(&self, salt: &[u8; 16], entries: &Entries) -> String {
        let live = permissions(&self.live);
        rules::state(salt, &named(&self.repo), Some(&live), entries)
    }

    /// The rules that `decision` is about.
    fn reach(&self, decision: Option<Decision>, entries: &Entries) -> BTreeSet<Item> {
        let mut found = BTreeSet::new();
        for (n, entry) in entries.iter().enumerate() {
            let (repo, live) = (&self.repo[n], &self.live[n]);
            match decision {
                None => {}
                Some(Decision::Adopt) => {
                    let there = live.iter().flatten().copied().filter(|x| {
                        repo.iter().flatten().any(|named| named == x) && !has(&entry.ours, *x)
                    });
                    found.extend(there.map(|x| (n, x)));
                }
                Some(Decision::Keep | Decision::Drop) => {
                    let unclear = settled(repo, live, entry, None).2.into_iter();
                    found.extend(unclear.filter(|x| *x != BROKEN).map(|x| (n, x)));
                }
            }
        }
        found
    }

    /// What a message, or `--compare`, shows: the state, and what a decision would be about.
    fn show(&mut self, salt: &[u8; 16], entries: &Entries) -> String {
        let state = self.state(salt, entries);
        let shown = [Decision::Keep, Decision::Adopt];
        let shown = shown.map(|decision| self.reach(Some(decision), entries));
        let before = self.shown.insert(state.clone(), shown.clone());
        if before.is_some_and(|before| before != shown) {
            self.breaches.push("one state for two questions");
        }
        self.states.push(state.clone());
        state
    }

    fn compare(&mut self) -> Option<String> {
        let (salt, entries) = (read(self.record.as_deref()?).salt, self.now()?);
        let state = self.show(&salt, &entries);
        if let Some(mut beside) = self.beside.take() {
            beside.sync(self);
            beside.compares(&state);
            self.beside = Some(beside);
        }
        Some(state)
    }

    /// Who put what there, once `lists` are the file's and the decision has taken effect; `real`:
    /// it has.
    fn outcome(
        &mut self,
        lists: &Three,
        decision: Option<Decision>,
        reach: &BTreeSet<Item>,
        real: bool,
    ) -> Truth {
        let says = match decision {
            Some(Decision::Keep) => Some(Whose::Person),
            Some(Decision::Adopt) => Some(Whose::Ws),
            _ => None,
        };
        if let Some(decision) = decision.filter(|_| real && !reach.is_empty()) {
            self.decided[decision as usize] += 1;
            match decision {
                Decision::Keep => {
                    for (n, x) in reach {
                        self.listed[*n].remove(x);
                    }
                }
                Decision::Drop => self.dropped = reach.clone(),
                Decision::Adopt => {}
            }
        }
        let mut truth = Truth::default();
        for (n, list) in lists.iter().enumerate() {
            for x in list.iter().flatten().copied() {
                let before = self.truth[n].get(&x).copied();
                let said = says.filter(|_| reach.contains(&(n, x)));
                truth[n].insert(x, said.or(before).unwrap_or(Whose::Ws));
                match said {
                    Some(whose) if real => drop(self.declared.insert((n, x), whose)),
                    None if real && before.is_none() => drop(self.declared.remove(&(n, x))),
                    _ => {}
                }
            }
        }
        truth
    }

    /// A record without a pending step.
    fn finished_record(salt: [u8; 16], entries: &Entries) -> Vec<u8> {
        let entries = entries.clone();
        let record = Record {
            salt,
            entries,
            pending: None,
        };
        rules::write_record(&record, Path::new(SETTINGS))
    }

    fn write(&mut self, salt: [u8; 16], entries: &Entries, pending: Option<Step>) {
        let entries = entries.clone();
        let record = Record {
            salt,
            entries,
            pending,
        };
        let bytes = rules::write_record(&record, Path::new(SETTINGS));
        // (As a run finds it again. A rule can be read here; that of a person may not be there.)
        assert!(
            read(&bytes) == record,
            "a record is not read as it was written"
        );
        self.record = Some(bytes);
    }

    /// `--adopt-rules`: the record alone is written, once, and nothing is merged. With another
    /// state, or without a record that could have one, nothing is written at all. (`how`'s stops,
    /// and what it does to a directory or a record, lie between writes that are not made here.)
    fn adopt(&mut self, about: &str, edits: Vec<Edit>) -> Outcome {
        let ends = |end, state| Outcome {
            end,
            waits: Default::default(),
            state,
        };
        let Some(record) = self.record.as_deref().map(read) else {
            return ends(End::NotApplied, None);
        };
        let salt = record.salt;
        let mut edits = edits.into_iter();
        for _ in 0..3 {
            // (What counts is worked out each time: nothing was written yet.)
            let entries = self.now().unwrap();
            if self.state(&salt, &entries) != about {
                let state = self.show(&salt, &entries);
                return ends(End::NotApplied, Some(state));
            }
            let decision = Some(Decision::Adopt);
            let reach = self.reach(decision, &entries);
            if self.shown.get(about).map(|shown| &shown[1]) != Some(&reach) {
                self.breaches
                    .push("a decision is not about just what the person was shown for it");
            }
            let left: [_; 3] = std::array::from_fn(|n| {
                settled(&self.repo[n], &self.live[n], &entries[n], decision)
            });
            let lists = left.each_ref().map(|list| list.0.clone());
            assert_eq!(lists, self.live, "an adoption changes a list");
            let new = left.each_ref().map(|list| list.1.clone());
            // (Where the record says that already nothing is written, and nothing is looked at
            // before: an edit then comes after it.)
            let is_written = self.record != Some(World::finished_record(salt, &new));
            if is_written && let Some(edit) = edits.next() {
                let before = digest(&self.live, self.other);
                self.edit(edit);
                self.during.push((self.live.clone(), self.other));
                self.judge_now(Event::Edit);
                if digest(&self.live, self.other) != before {
                    continue;
                }
            }
            self.truth = self.outcome(&lists, decision, &reach, true);
            self.write(salt, &new, None);
            self.judge(Event::Run { first: false }, Some(&new));
            self.remembered(&new);
            let waits = left.map(|list| list.2);
            let end = match waits.iter().all(BTreeSet::is_empty) {
                true => End::Done,
                false => End::Waits,
            };
            return Outcome {
                end,
                waits: waits.map(String::from_iter),
                state: Some(self.show(&salt, &new)),
            };
        }
        ends(End::Changing, None)
    }

    fn run(&mut self, how: How) -> Outcome {
        self.during.clear();
        let Some(mut beside) = self.beside.take() else {
            return self.ordered(how);
        };
        beside.sync(self);
        let outcome = self.ordered(how.clone());
        beside.run(&how, &self.during, &outcome);
        beside.agrees(self);
        self.beside = Some(beside);
        outcome
    }

    fn ordered(&mut self, how: How) -> Outcome {
        self.snap();
        self.dropped.clear();
        if let Some((Decision::Adopt, about)) = &how.decision {
            return self.adopt(about, how.edits);
        }
        let first = self.record.is_none() && !self.trace;
        let event = Event::Run { first };
        let (salt, entries) = match self.record.as_deref().map(read) {
            None => {
                self.salts += 1;
                let entries = rules::begin(&named(&self.repo), self.trace);
                self.judge(event, Some(&entries));
                ([self.salts; 16], entries)
            }
            Some(record) => (record.salt, self.now().unwrap()),
        };
        self.trace = true;
        let ends = |end| Outcome {
            end,
            waits: Default::default(),
            state: None,
        };
        let mut edits = how.edits.into_iter();
        for _ in 0..3 {
            let before = digest(&self.live, self.other);
            // (Worked out again for every attempt.)
            let asked = how.decision.as_ref();
            let about = asked.filter(|(_, about)| self.state(&salt, &entries) == *about);
            // (Where no rule waits there is none to keep or to drop: nothing is decided then.)
            let decision = about
                .map(|(decision, _)| *decision)
                .filter(|decision| !self.reach(Some(*decision), &entries).is_empty());
            let left: [_; 3] = std::array::from_fn(|n| {
                settled(&self.repo[n], &self.live[n], &entries[n], decision)
            });
            let lists = left.each_ref().map(|list| list.0.clone());
            let new = left.each_ref().map(|list| list.1.clone());
            for n in 0..3 {
                let claims = self.live[n]
                    .iter()
                    .flatten()
                    .any(|x| has(&new[n].ours, *x) && !has(&entries[n].ours, *x));
                if claims {
                    self.breaches
                        .push("an ordinary run claims a rule that was there");
                }
            }
            let reach = self.reach(decision, &entries);
            if let Some((_, about)) = about
                && self.shown.get(about).map(|shown| &shown[0]) != Some(&reach)
            {
                self.breaches
                    .push("a decision is not about just what the person was shown for it");
            }

            let after = digest(&lists, self.other);
            if after != before {
                let step = Step {
                    before: Some(before),
                    after,
                    entries: new.clone(),
                };
                self.write(salt, &entries, Some(step));
                if how.swapped {
                    let truth = self.outcome(&lists, decision, &reach, false);
                    self.files.push((lists, truth, self.other));
                    self.judge_now(event);
                    return ends(End::Replaced);
                }
                if how.stop == 1 {
                    self.judge_now(event);
                    return ends(End::Stopped);
                }
                if let Some(edit) = edits.next() {
                    self.edit(edit);
                    self.during.push((self.live.clone(), self.other));
                    self.judge(Event::Edit, Some(&entries));
                    if digest(&self.live, self.other) != before {
                        continue;
                    }
                }
                for n in 0..3 {
                    let stays = |x: &char| lists[n].iter().flatten().any(|there| there == x);
                    for x in self.live[n].iter().flatten().filter(|x| !stays(x)) {
                        let is_dropped =
                            decision == Some(Decision::Drop) && reach.contains(&(n, *x));
                        let is_explained =
                            is_dropped || self.gap.contains_key(&(n, *x, Kind::Claimed));
                        if self.truth[n][x] == Whose::Person && !is_explained {
                            self.breaches.push("a rule of the person's is removed");
                        }
                    }
                }
                self.truth = self.outcome(&lists, decision, &reach, true);
                self.live = lists;
                for (last, live) in self.last.iter_mut().zip(&self.live) {
                    last.extend(live.iter().flatten());
                }
                if how.stop == 2 {
                    self.judge_now(event);
                    return ends(End::Stopped);
                }
                // (The same one is no other.)
                let older = how
                    .older
                    .filter(|older| self.record.as_ref() != Some(older));
                if let Some(older) = older {
                    self.listed = self.listed_by[&older].clone();
                    self.record = Some(older);
                    self.older = true;
                    self.judge_now(Event::RecordPutBack);
                    return ends(End::Unfinished(decision == Some(Decision::Drop)));
                }
            } else {
                let lists = self.live.clone();
                self.truth = self.outcome(&lists, decision, &reach, true);
            }

            self.write(salt, &new, None);
            self.judge(event, Some(&new));
            let waits = left.each_ref().map(|list| list.2.clone());
            self.finished(&new, &waits);
            let is_refused = asked.is_some() && decision.is_none();
            let end = match (is_refused, waits.iter().all(BTreeSet::is_empty)) {
                (true, _) => End::NotApplied,
                (false, true) => End::Done,
                (false, false) => End::Waits,
            };
            return Outcome {
                end,
                waits: waits.map(String::from_iter),
                state: Some(self.show(&salt, &new)),
            };
        }
        // It gave up: what counted when it began.
        self.write(salt, &entries, None);
        self.judge_now(Event::GaveUp { first });
        ends(End::Changing)
    }

    /// What has to hold of the record when a run has finished, an adoption too.
    fn remembered(&mut self, new: &Entries) {
        for (n, entry) in new.iter().enumerate() {
            let named = self.repo[n].iter().flatten().copied();
            if !named.clone().all(|x| has(&entry.seen, x)) {
                self.breaches
                    .push("what the repository lists is not remembered");
            }
            self.listed[n].extend(named);
            let known = letters(entry.ours.union(&entry.seen));
            if !known.chars().all(|x| self.ever[n].contains(&x)) {
                self.breaches
                    .push("the record holds a rule that is only the person's");
            }
        }
        self.last = self
            .live
            .each_ref()
            .map(|list| list.iter().flatten().copied().collect());
        self.older = false;
    }

    /// What has to hold when a merge has finished.
    fn finished(&mut self, new: &Entries, waits: &[BTreeSet<char>; 3]) {
        for (n, entry) in new.iter().enumerate() {
            for x in self.live[n].iter().flatten().copied() {
                let is_named = self.repo[n].iter().flatten().any(|named| *named == x);
                let is_said = waits[n].contains(&x)
                    || !waits[n].is_empty() && has(&entry.ours, x)
                    || self.gap.contains_key(&(n, x, Kind::LetGo));
                if !is_named && self.truth[n][&x] == Whose::Ws && !is_said {
                    self.breaches
                        .push("an obsolete rule of ours stays unreported");
                }
            }
            let named = self.repo[n].iter().flatten().copied();
            let is_merged = waits[n].is_empty() && self.repo[n].is_some();
            let there = self.live[n].iter().flatten().copied();
            if is_merged && !there.take(named.clone().count()).eq(named) {
                self.breaches
                    .push("a merged list does not begin with the repository's");
            }
            let again = settled(&self.repo[n], &self.live[n], entry, None);
            if again != (self.live[n].clone(), entry.clone(), waits[n].clone()) {
                self.breaches.push("a second run is not quiet");
            }
        }
        self.remembered(new);
    }
}

// ---- the written-out cases

/// A world with these lists, a letter for each rule: the repository's and the file's `allow`, and
/// the rules in it that a person put there.
fn world(repo: &str, live: &str, theirs: &str) -> World {
    let whose = |x| match theirs.contains(x) {
        true => Whose::Person,
        false => Whose::Ws,
    };
    let truth = [
        live.chars().map(|x| (x, whose(x))).collect(),
        BTreeMap::new(),
        BTreeMap::new(),
    ];
    let list = |list: &str| Some(list.chars().collect());
    let (repo, live) = ([list(repo), None, None], [list(live), None, None]);
    World::new(Generator(0), repo, live, truth).beside()
}

impl World {
    /// The same, with an `ask` list: the repository's, and a person's in the file.
    fn asking(mut self, repo: &str, live: &str) -> World {
        self.repo[ASK] = Some(repo.chars().collect());
        self.ever[ASK] = repo.chars().collect();
        self.live[ASK] = Some(live.chars().collect());
        self.truth[ASK] = live.chars().map(|x| (x, Whose::Person)).collect();
        self
    }

    fn runs(&mut self) -> Outcome {
        self.run(How::default())
    }

    fn stops(&mut self, stop: usize) {
        let ended = self.run(How {
            stop,
            ..How::default()
        });
        assert_eq!(ended.end, End::Stopped);
    }

    fn decides(&mut self, decision: Decision, about: &str) -> Outcome {
        self.run(How {
            decision: Some((decision, about.to_owned())),
            ..How::default()
        })
    }

    fn list(&self, n: usize) -> String {
        self.live[n].iter().flatten().collect()
    }

    fn entry(&self) -> Entry {
        read(self.record.as_deref().unwrap()).entries[ALLOW].clone()
    }

    fn met(&self, case: Case) -> usize {
        self.gaps.get(&case).copied().unwrap_or_default()
    }

    /// Nothing was misread or taken, but for what a residual case allows.
    fn right(&self) {
        assert!(self.breaches.is_empty(), "{:?}", self.breaches);
    }
}

fn waits(outcome: &Outcome, allow: &str, ask: &str) {
    assert_eq!(outcome.waits, [allow, ask, ""], "{:?}", outcome.end);
}

#[test]
fn a_list_equal_to_the_repositorys_is_not_claimed() {
    let mut w = world("XY", "XY", "X");
    assert_eq!(w.runs().end, End::Done);
    w.repository(ALLOW, Some("Y"));
    waits(&w.runs(), "X", "");
    assert_eq!(w.list(ALLOW), "XY");
    w.right();
}

#[test]
fn a_shorter_list_is_not_claimed() {
    let mut w = world("XY", "X", "X");
    w.runs();
    w.repository(ALLOW, Some("Y"));
    waits(&w.runs(), "X", "");
    assert_eq!(letters(&w.entry().ours), "Y");
    w.right();
}

#[test]
fn written_after_a_stop() {
    let mut w = world("Y", "Y", "");
    w.runs();
    w.repository(ALLOW, Some("XY"));
    w.stops(1);
    w.person(Edit::Add(ALLOW, 'X'));
    w.repository(ALLOW, Some("Y"));
    waits(&w.runs(), "X", "");
    assert!(w.list(ALLOW).contains('X'));
    w.right();
}

#[test]
fn a_first_run_stopped_after_the_settings() {
    let mut w = world("XY", "X", "X");
    w.stops(2);
    w.person(Edit::Other);
    w.runs();
    w.repository(ALLOW, Some("Y"));
    waits(&w.runs(), "X", "");
    assert!(w.list(ALLOW).contains('X'));
    w.right();
}

#[test]
fn written_again_after_a_stop_and_two_runs() {
    let mut w = world("Y", "Y", "").asking("M", "");
    w.repository(ALLOW, Some("XY"));
    w.runs(); // X is ours.
    w.repository(ALLOW, Some("Y"));
    w.stops(2);
    w.person(Edit::Add(ALLOW, 'X'));
    w.repository(ASK, Some("MN")); // The other list is written meanwhile.
    waits(&w.runs(), "X", "");
    waits(&w.runs(), "X", "");
    assert!(w.list(ALLOW).contains('X'));
    w.right();
}

#[test]
fn dropped_after_a_stop_and_two_runs() {
    let mut w = world("Y", "Y", "");
    w.runs();
    w.repository(ALLOW, Some("XY"));
    w.stops(2);
    w.repository(ALLOW, Some("Y"));
    w.person(Edit::Other);
    waits(&w.runs(), "X", "");
    waits(&w.runs(), "X", "");
    w.right();
}

#[test]
fn a_waiting_list_the_repository_stops_naming() {
    let mut w = world("XY", "XYP", "P");
    waits(&w.runs(), "P", "");
    w.repository(ALLOW, None);
    waits(&w.runs(), "PXY", "");
    w.right();
}

#[test]
fn written_again_while_its_list_waits() {
    let mut w = world("Z", "ZU", "U"); // U is in the file, and nobody knows whose.
    let state = w.runs().state.unwrap();
    w.decides(Decision::Keep, &state);
    w.repository(ALLOW, Some("ZUY"));
    w.runs(); // Y is ours, U the person's, and now the repository's too.
    w.repository(ALLOW, Some("Z")); // Both dropped: U is asked about, and Y waits with it.
    waits(&w.runs(), "U", "");
    w.person(Edit::Delete(ALLOW, 'Y'));
    w.runs();
    w.person(Edit::Add(ALLOW, 'Y'));
    let state = w.compare().unwrap();
    w.decides(Decision::Keep, &state);
    assert_eq!(w.list(ALLOW), "ZUY");
    w.right();
}

#[test]
fn a_lost_record_is_not_a_first_run() {
    let mut w = world("Z", "Z", "").asking("Q", "");
    w.runs(); // Q in `ask` is ours.
    w.lose_record();
    w.repository(ASK, None);
    waits(&w.runs(), "", "Q");
    w.right();
}

#[test]
fn a_rule_that_came_after_the_question() {
    let mut w = world("Z", "ZUV", "V");
    w.person(Edit::Delete(ALLOW, 'V'));
    let asked = w.runs().state.unwrap();
    w.person(Edit::Add(ALLOW, 'V')); // The list is not settled: V is unclear as well.
    let then = w.decides(Decision::Drop, &asked);
    assert_eq!(then.end, End::NotApplied);
    waits(&then, "UV", "");
    assert_eq!(
        w.decides(Decision::Drop, &then.state.unwrap()).end,
        End::Done
    );
    assert_eq!(w.list(ALLOW), "Z");
    w.right();
}

#[test]
fn a_rule_that_came_during_the_answer() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    let then = w.run(How {
        decision: Some((Decision::Drop, asked)),
        edits: vec![Edit::Add(ALLOW, 'V')],
        ..How::default()
    });
    assert_eq!(then.end, End::NotApplied);
    waits(&then, "UV", "");
    assert_eq!(w.list(ALLOW), "ZUV");
    w.right();
}

#[test]
fn a_record_lost_after_the_question() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    w.lose_record();
    assert_eq!(w.decides(Decision::Drop, &asked).end, End::NotApplied);
    assert!(w.list(ALLOW).contains('U'));
    w.right();
}

#[test]
fn a_repository_that_changed_after_the_question() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    w.repository(ALLOW, Some("ZN"));
    assert_eq!(w.decides(Decision::Drop, &asked).end, End::NotApplied);
    assert!(w.list(ALLOW).contains('U'));
    w.right();
}

#[test]
fn another_setting_does_not_undo_a_decision() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    w.person(Edit::Other);
    let then = w.run(How {
        decision: Some((Decision::Drop, asked)),
        edits: vec![Edit::Other],
        ..How::default()
    });
    assert_eq!(then.end, End::Done);
    assert_eq!(w.list(ALLOW), "Z");
    w.right();
}

/// The record from before comes back while the decision is carried out: the rule is gone all the
/// same, and the real run says so too.
#[test]
fn a_decision_is_carried_out_though_its_record_is_lost() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    let older = w.record.clone();
    let then = w.run(How {
        decision: Some((Decision::Drop, asked)),
        older,
        ..How::default()
    });
    assert_eq!(then.end, End::Unfinished(true));
    assert_eq!(w.list(ALLOW), "Z");
    w.right();
}

#[test]
fn a_decision_stopped_before_the_settings_is_asked_for_again() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    w.run(How {
        decision: Some((Decision::Drop, asked.clone())),
        stop: 1,
        ..How::default()
    });
    let again = w.runs();
    waits(&again, "U", "");
    assert_eq!(again.state, Some(asked));
    w.right();
}

#[test]
fn a_decision_stopped_after_the_settings_is_not() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    w.run(How {
        decision: Some((Decision::Drop, asked)),
        stop: 2,
        ..How::default()
    });
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "Z");
    w.right();
}

/// A decision was carried out, and a power cut took the settings of that run and not its record:
/// the old file is back. A rule that the record has seen listed is asked about again. One that it
/// has not (residual case 4) counts as the person's, and nothing says so.
#[test]
fn a_decision_whose_settings_were_lost() {
    for (is_known, then) in [(true, "U"), (false, "")] {
        let mut w = world(if is_known { "ZU" } else { "Z" }, "ZU", "");
        w.runs();
        w.repository(ALLOW, Some("Z"));
        let asked = w.runs();
        waits(&asked, "U", "");
        let before = w.saved();
        w.decides(Decision::Drop, &asked.state.unwrap());
        assert_eq!(w.list(ALLOW), "Z");
        w.put_back_file(before, Event::SettingsLost);
        waits(&w.runs(), then, "");
        assert_eq!(w.list(ALLOW), "ZU");
        assert_eq!(w.met(Case::Before), usize::from(!is_known));
        w.right();
    }
}

/// The same for a decision that leaves the settings as they are: there is only the record to
/// write, so it is carried out or it is not.
#[test]
fn a_decision_that_changes_only_the_record() {
    let mut w = world("Z", "ZU", "");
    let asked = w.runs().state.unwrap();
    assert_eq!(w.decides(Decision::Keep, &asked).end, End::Done);
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "ZU");
    assert!(!has(&w.entry().seen, 'U'));
    w.right();
}

#[test]
fn adoption_is_a_decision() {
    let mut w = world("XY", "XY", "");
    w.runs();
    assert_eq!(letters(&w.entry().ours), "");
    let state = w.compare().unwrap();
    w.decides(Decision::Adopt, &state);
    assert_eq!(letters(&w.entry().ours), "XY");
    w.repository(ALLOW, Some("Y"));
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "Y");
    w.right();
}

#[test]
fn adoption_does_not_reach_a_rule_that_came_later() {
    let mut w = world("XY", "X", "");
    w.repository(ALLOW, Some("X"));
    w.runs();
    let seen = w.compare().unwrap();
    w.person(Edit::Add(ALLOW, 'N'));
    w.repository(ALLOW, Some("XN"));
    assert_eq!(w.decides(Decision::Adopt, &seen).end, End::NotApplied);
    assert_eq!(letters(&w.entry().ours), "");
    w.right();
}

/// The person has deleted a rule, the repository has dropped one of ours and added another: an
/// adoption leaves all of that to the next run, in the list and in the record.
#[test]
fn adoption_changes_no_list() {
    let mut w = world("XYD", "XY", "XY");
    w.runs(); // D is ours, X and Y were there.
    w.repository(ALLOW, Some("XYN"));
    w.person(Edit::Delete(ALLOW, 'Y'));
    w.person(Edit::Add(ALLOW, 'P'));
    let asked = w.compare().unwrap();
    assert_eq!(w.decides(Decision::Adopt, &asked).end, End::Done);
    assert_eq!(w.list(ALLOW), "XDP");
    assert_eq!(letters(&w.entry().ours), "DX");
    w.runs();
    assert_eq!(w.list(ALLOW), "XYNP");
    assert_eq!(letters(&w.entry().ours), "NXY");
    w.right();
}

/// With another state an adoption does nothing, and neither does it without a record: then there
/// is still nothing that would show that `ws` had been here.
#[test]
fn a_stale_adoption_does_nothing() {
    let mut w = world("XY", "X", "");
    let nothing = w.decides(Decision::Adopt, "00000000");
    assert_eq!((nothing.end, nothing.state), (End::NotApplied, None));
    assert!(w.record.is_none() && !w.trace);
    w.runs();
    let asked = w.compare().unwrap();
    w.repository(ALLOW, Some("XYN"));
    let record = w.record.clone();
    let then = w.decides(Decision::Adopt, &asked);
    assert_eq!(then.end, End::NotApplied);
    assert_eq!(w.list(ALLOW), "XY");
    assert!(w.record == record);
    let then = w.decides(Decision::Adopt, &then.state.unwrap());
    assert_eq!(then.end, End::Done);
    assert_eq!(letters(&w.entry().ours), "XY");
    w.right();
}

#[test]
fn adoption_forgets_no_rule_of_ours() {
    let mut w = world("XYU", "U", "U");
    w.runs(); // X and Y are ours, U was there.
    w.repository(ALLOW, Some("Y"));
    let asked = w.runs();
    waits(&asked, "U", "");
    // The list waits for U. X is certain, and waits with it.
    let adopted = w.decides(Decision::Adopt, &asked.state.unwrap());
    waits(&adopted, "U", "");
    w.decides(Decision::Keep, &adopted.state.unwrap());
    assert_eq!(w.list(ALLOW), "YU");
    w.right();
}

#[test]
fn a_second_switch_with_the_record_set_aside() {
    let mut w = world("Z", "Z", "").asking("Q", "Q");
    w.runs();
    // After a revert the old merge wrote N and M, and the record was renamed.
    let ours = |list: &str| list.chars().map(|x| (x, Whose::Ws)).collect();
    w.live = [Some(vec!['Z', 'N']), Some(vec!['Q', 'M']), None];
    w.truth = [ours("ZN"), ours("QM"), BTreeMap::new()];
    w.lose_record();
    w.repository(ASK, None); // N, M and the `ask` list are dropped before the second switch.
    waits(&w.runs(), "N", "MQ");
    w.right();
}

// The residual cases: what the rule does where nobody can know. A change of the rule that closes
// or widens one is seen here.

#[test]
fn residual_1_ours_deleted_and_written_again() {
    let mut w = world("Y", "Y", "");
    w.runs();
    w.repository(ALLOW, Some("XY"));
    w.runs();
    w.person(Edit::Delete(ALLOW, 'X'));
    w.person(Edit::Add(ALLOW, 'X'));
    w.repository(ALLOW, Some("Y"));
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "Y");
    assert_eq!(w.met(Case::Again), 1);
    w.right();
}

/// The same, where the runs that put X there and that found it to be ours were both stopped after
/// the settings: no finished run has seen it gone. (The model found this one too.)
#[test]
fn residual_1_after_two_stopped_runs() {
    let mut w = world("Y", "Y", "");
    w.runs();
    w.repository(ALLOW, Some("YX"));
    w.stops(2);
    w.repository(ALLOW, Some("YXZ"));
    w.stops(2);
    w.person(Edit::Delete(ALLOW, 'X'));
    w.person(Edit::Add(ALLOW, 'X'));
    w.repository(ALLOW, Some("YZ"));
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "YZ");
    assert_eq!(w.met(Case::Again), 1);
    w.right();
}

/// While an adoption runs, the person writes, byte for byte, what a run that was stopped was
/// about to write: X counts as that run's, as it does without an adoption. What the decision is
/// about, Y alone, is the same after it, and so it is applied. (The model found this one.)
#[test]
fn residual_1_while_an_adoption_runs() {
    let mut w = world("Y", "Y", "");
    w.runs();
    let asked = w.compare().unwrap();
    w.repository(ALLOW, Some("YX"));
    w.stops(1);
    let then = w.run(How {
        decision: Some((Decision::Adopt, asked)),
        ..How::default()
    });
    assert_eq!(then.end, End::NotApplied);
    let then = w.run(How {
        decision: Some((Decision::Adopt, then.state.unwrap())),
        edits: vec![Edit::Add(ALLOW, 'X')],
        ..How::default()
    });
    assert_eq!(then.end, End::Done);
    assert_eq!(letters(&w.entry().ours), "XY");
    assert_eq!(w.met(Case::Again), 1);
    w.repository(ALLOW, Some("Y"));
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "Y");
    w.right();
}

#[test]
fn residual_2_there_before_the_record() {
    // The same file whoever put X there: nothing tells the two apart. So it is asked about, once.
    for theirs in ["X", ""] {
        let mut w = world("XY", "XY", theirs);
        w.runs();
        w.repository(ALLOW, Some("Y"));
        let asked = w.runs();
        waits(&asked, "X", "");
        w.decides(Decision::Drop, &asked.state.unwrap());
        assert_eq!(w.list(ALLOW), "Y");
        w.right();
    }
}

#[test]
fn residual_3_an_older_record() {
    let mut w = world("Y", "Y", "");
    w.repository(ALLOW, Some("XY"));
    w.runs(); // X is ours.
    let old = w.record.clone().unwrap();
    w.repository(ALLOW, Some("Y"));
    w.runs();
    w.put_back_record(old);
    w.person(Edit::Add(ALLOW, 'X'));
    w.runs();
    assert_eq!(w.list(ALLOW), "Y"); // Written again, and gone.
    let old = w.record.clone().unwrap();
    w.repository(ALLOW, Some("YN"));
    w.runs();
    w.put_back_record(old);
    w.repository(ALLOW, Some("Y"));
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "YN"); // Added and dropped since: it stays.
    assert_eq!(w.met(Case::Older), 2);
    w.right();
}

#[test]
fn residual_4_from_before_the_record() {
    let mut w = world("Z", "ZO", ""); // O: an old rule of ours.
    let saved = w.saved();
    w.person(Edit::Delete(ALLOW, 'O'));
    w.runs();
    w.put_back_file(saved, Event::FilePutBack);
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ALLOW), "ZO");
    assert_eq!(w.met(Case::Before), 1);
    w.right();

    let mut w = world("Z", "Z", "").asking("Q", "");
    w.runs();
    w.lose_state(); // Nothing shows that there was a record.
    w.repository(ASK, None);
    assert_eq!(w.runs().end, End::Done);
    assert_eq!(w.list(ASK), "Q");
    assert_eq!(w.met(Case::Before), 1);
    w.right();
}

/// The same history on two hosts, and the conflict decided on one: the other still has its own,
/// and the first one's state is no answer there. (That two records have two salts is what the case
/// begins with; `provision_ownership`'s `an_answer_is_for_one_host` shows it of real ones.)
#[test]
fn two_hosts_have_two_records() {
    let host = |salts| {
        let mut w = world("Z", "ZU", "");
        w.salts = salts;
        let asked = w.runs().state.unwrap();
        (w, asked)
    };
    let ((mut one, asked), (mut two, other)) = (host(0), host(100));
    assert_ne!(asked, other);
    assert_eq!(one.decides(Decision::Drop, &asked).end, End::Done);
    let then = two.decides(Decision::Drop, &asked);
    assert_eq!(then.end, End::NotApplied);
    waits(&then, "U", "");
    assert_eq!(then.state, Some(other));
    assert_eq!(two.list(ALLOW), "ZU");
    one.right();
    two.right();
}

/// The list is no list for a while, an update brings N meanwhile, and the person puts the list
/// right from the repository's as it is then. The repository drops N before the next run. It is
/// asked about: a run has seen it listed, and it was not `ws` that put it there.
#[test]
fn a_rule_that_came_while_the_list_was_none() {
    let mut w = world("Z", "Z", "");
    assert_eq!(w.runs().end, End::Done);
    w.person(Edit::Break(ALLOW));
    w.repository(ALLOW, Some("ZN"));
    waits(&w.runs(), "!", "");
    w.person(Edit::Add(ALLOW, 'N'));
    assert_eq!(w.list(ALLOW), "ZN");
    w.repository(ALLOW, Some("Z"));
    waits(&w.runs(), "N", "");
    assert_eq!(w.list(ALLOW), "ZN");
    w.right();
}

// ---- the generated histories

fn sample(g: &mut Generator, count: usize) -> Vec<char> {
    let mut names = NAMES.to_vec();
    (0..count)
        .map(|_| names.remove(g.below(names.len())))
        .collect()
}

fn any_world(mut g: Generator) -> World {
    let count = 1 + g.below(3);
    let allow = sample(&mut g, count);
    let mut live = allow.clone();
    match g.below(4) {
        0 => drop(live.pop()),
        1 => {
            let more = sample(&mut g, 5).into_iter().find(|x| !allow.contains(x));
            live.extend(more);
        }
        _ => {}
    }
    let ask = match g.below(4) {
        0 | 1 => None,
        2 => Some(Vec::new()),
        _ => Some(sample(&mut g, 1)),
    };
    let named = (g.below(3) == 0).then(|| sample(&mut g, 1));
    let mut truth = Truth::default();
    for x in &live {
        let whose = *g.pick(&[Whose::Ws, Whose::Ws, Whose::Person]);
        truth[ALLOW].insert(*x, whose);
    }
    truth[ASK].extend(ask.iter().flatten().map(|x| (*x, Whose::Person)));
    let (repo, live) = ([Some(allow), named, None], [Some(live), ask, None]);
    World::new(g, repo, live, truth)
}

fn any_edit(g: &mut Generator) -> Edit {
    let n = *g.pick(&[ALLOW, ASK]);
    let x = *g.pick(&NAMES);
    match g.below(16) {
        0..6 => Edit::Add(n, x),
        6..10 => Edit::Delete(n, x),
        10 | 11 => Edit::Reorder(n),
        12 => Edit::Again(n, x),
        13 => Edit::Break(n),
        _ => Edit::Other,
    }
}

/// A decision with the last state that was shown, or with any.
fn any_decision(w: &mut World) -> Option<(Decision, String)> {
    let last = w.states.last()?.clone();
    let about = match w.g.chance(70) {
        true => last,
        false => w.g.pick(&w.states).clone(),
    };
    let decision = *w.g.pick(&[Decision::Keep, Decision::Drop, Decision::Adopt]);
    Some((decision, about))
}

fn any_repository(w: &mut World) {
    let n = *w.g.pick(&[ALLOW, ASK]);
    let how = w.g.below(7);
    let rules = match (w.repo[n].clone(), how) {
        (_, 0) => None,
        (None, 1) => {
            let count = w.g.below(3);
            Some(sample(&mut w.g, count))
        }
        (None, _) => None,
        (Some(mut rules), _) => {
            let free: Vec<char> = NAMES.into_iter().filter(|x| !rules.contains(x)).collect();
            // (2, 3: one goes; 4: one is renamed; 1, 5, 6: one comes.)
            if matches!(how, 2..=4) && !rules.is_empty() {
                rules.remove(w.g.below(rules.len()));
            }
            if !matches!(how, 2 | 3) && !free.is_empty() {
                rules.insert(w.g.below(rules.len() + 1), *w.g.pick(&free));
            }
            Some(rules)
        }
    };
    w.repository(n, rules.map(String::from_iter).as_deref());
}

fn any_step(w: &mut World) -> &'static str {
    match w.g.below(37) {
        0..4 => {
            any_repository(w);
            "repository"
        }
        4..9 => {
            let edit = any_edit(&mut w.g);
            w.person(edit);
            "edit"
        }
        9..13 => {
            w.runs();
            "run"
        }
        13..16 => {
            let stop = 1 + w.g.below(2);
            w.run(How {
                stop,
                ..How::default()
            });
            "a stop"
        }
        16 | 17 => {
            let stop = w.g.below(4).saturating_sub(1);
            let edits = (0..=w.g.below(2)).map(|_| any_edit(&mut w.g)).collect();
            w.run(How {
                stop,
                edits,
                ..How::default()
            });
            "edits during a run"
        }
        18..22 => {
            let decision = any_decision(w);
            w.run(How {
                decision,
                ..How::default()
            });
            "a decision"
        }
        22 => {
            let (decision, stop) = (any_decision(w), 1 + w.g.below(2));
            w.run(How {
                decision,
                stop,
                ..How::default()
            });
            "a decision, stopped"
        }
        23 | 24 => {
            let (decision, edits) = (any_decision(w), vec![any_edit(&mut w.g)]);
            w.run(How {
                decision,
                edits,
                ..How::default()
            });
            "an edit during a decision"
        }
        25 => {
            w.compare();
            "a comparison"
        }
        26 => {
            w.lose_record();
            "the record lost"
        }
        27 => {
            w.lose_state();
            "the state directory lost"
        }
        28 | 29 if !w.records.is_empty() => {
            let record = w.g.pick(&w.records).clone();
            w.put_back_record(record);
            "an older record put back"
        }
        30 if !w.files.is_empty() => {
            let file = w.g.pick(&w.files).clone();
            w.put_back_file(file, Event::FilePutBack);
            "an older file put back"
        }
        31 => {
            let nothing = (Three::default(), Truth::default(), w.other);
            w.put_back_file(nothing, Event::FilePutBack);
            "the file lost"
        }
        32 => {
            let edits = vec![any_edit(&mut w.g), Edit::Other, Edit::Other];
            w.run(How {
                edits,
                ..How::default()
            });
            "a run that gives up"
        }
        33 => {
            let decision = any_decision(w).filter(|_| w.g.chance(50));
            w.run(How {
                decision,
                // (Windows lets nobody move a directory that a run has open.)
                swapped: w.beside.is_none() || cfg!(unix),
                ..How::default()
            });
            "a replaced directory"
        }
        34 if !w.records.is_empty() => {
            let older = Some(w.g.pick(&w.records).clone());
            let decision = any_decision(w).filter(|_| w.g.chance(50));
            w.run(How {
                older,
                decision,
                ..How::default()
            });
            "an older record put back during a run"
        }
        // After a power cut a later step can be there without an earlier one.
        35 => {
            let (file, decision) = (w.saved(), any_decision(w).filter(|_| w.g.chance(50)));
            w.run(How {
                decision,
                ..How::default()
            });
            w.put_back_file(file, Event::SettingsLost);
            "a run whose settings are lost"
        }
        36 if w.record.is_some() => {
            let record = w.record.clone().unwrap();
            w.runs();
            w.put_back_record(record);
            "a run whose record is lost"
        }
        _ => "nothing",
    }
}

#[test]
fn histories() {
    let (mut wrong, mut met, mut decided) = (Vec::new(), BTreeMap::new(), [0; 3]);
    let mut steps: BTreeMap<&str, usize> = BTreeMap::new();
    for n in 0..HISTORIES {
        let mut g = Generator(SEED + n);
        let length = 4 + g.below(15);
        let mut w = any_world(g);
        let mut past = Vec::new();
        for _ in 0..length {
            past.push(any_step(&mut w));
            *steps.entry(past[past.len() - 1]).or_default() += 1;
            if !w.breaches.is_empty() {
                wrong.push((past.len(), n, w.breaches.clone(), past));
                break;
            }
        }
        for case in w.gaps.keys() {
            *met.entry(*case).or_insert(0) += 1;
        }
        decided = std::array::from_fn(|n| decided[n] + w.decided[n]);
    }
    wrong.sort_by_key(|(length, n, ..)| (*length, *n));
    let shortest = wrong.first();
    assert!(
        wrong.is_empty(),
        "{} read wrongly; the shortest: {shortest:?}",
        wrong.len()
    );
    // (That they reach what they are for.)
    println!("{HISTORIES} histories; decided {decided:?}; residual cases {met:?}; steps {steps:?}");
    assert!(decided.iter().all(|count| *count > 1_000), "{decided:?}");
    assert!(
        [Case::Again, Case::Older, Case::Before]
            .iter()
            .all(|case| met.get(case) > Some(&100)),
        "{met:?}"
    );
    assert!(
        steps.len() == 20 && steps.values().all(|count| *count > 1_000),
        "{steps:?}"
    );
}

/// Some of them again, other ones, with the real transaction beside every step.
fn histories_beside(part: u64) {
    let (mut ends, mut replaced) = (BTreeMap::<String, usize>::new(), 0);
    for n in 0..BESIDE {
        let seed = SEED + HISTORIES + 4 * n + part;
        let mut g = Generator(seed);
        let length = 4 + g.below(15);
        let mut w = any_world(g).beside();
        for step in 0..length {
            let what = catch_unwind(AssertUnwindSafe(|| any_step(&mut w)));
            let what = what.unwrap_or_else(|_| panic!("history {seed}, step {step}"));
            assert!(
                w.breaches.is_empty(),
                "history {seed}, step {step}, {what}: {:?}",
                w.breaches
            );
        }
        let beside = w.beside.unwrap();
        for (end, count) in &beside.ends {
            // (`Unfinished` with and without rules that went is one kind here.)
            let kind = end.split('(').next().unwrap().to_owned();
            *ends.entry(kind).or_default() += count;
        }
        replaced += beside.replaced;
    }
    // (That the real one came to every kind of end, and wrote.)
    let kinds = if cfg!(unix) { 7 } else { 6 };
    println!("{BESIDE} histories; {ends:?}; replaced {replaced}");
    assert!(ends.len() == kinds && replaced > 100, "{ends:?} {replaced}");
}

#[test]
fn histories_beside_the_real_run_1() {
    histories_beside(0);
}

#[test]
fn histories_beside_the_real_run_2() {
    histories_beside(1);
}

#[test]
fn histories_beside_the_real_run_3() {
    histories_beside(2);
}

#[test]
fn histories_beside_the_real_run_4() {
    histories_beside(3);
}
