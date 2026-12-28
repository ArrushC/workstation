//! Whose permission rule is whose (the phase 3 design, 6.5): what the three lists of
//! `permissions` become, and what `ws` records of them.
//!
//! Pure calculation: nothing here reads, writes, starts or prints anything.
//!
//! A rule is ours if `ws` put it into the file, or if a person has given it to us (`Adopt`). That
//! it reads as one of the repository's proves nothing, and neither does a whole list that does.
//! What cannot be told is asked about, and the list it is in waits as it is.

use std::collections::BTreeSet;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::core::json::{self, Json};

/// The three lists of permission rules. `Lists` and `Entries` are in this order.
pub const LISTS: [&str; 3] = ["allow", "ask", "deny"];

/// One permission rule. It can hold a path, a host or a customer's name, so it has no `Debug` and
/// no `Display`: no message gets one by formatting what holds it. `text` is for the record and the
/// question file, and nothing keeps its caller from putting it elsewhere.
///
/// ```
/// let _ = format!("{:?}", ws::provision::rules::Rule::new("x").text().len());
/// ```
/// ```compile_fail
/// let _ = format!("{:?}", ws::provision::rules::Rule::new("x"));
/// ```
/// ```compile_fail
/// let _ = format!("{}", ws::provision::rules::Rule::new("x"));
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rule(String);

impl Rule {
    pub fn new(text: &str) -> Rule {
        Rule(text.to_owned())
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

/// What the record says of a list. Both sets hold only rules that the repository has listed, and
/// what is in `ours` is in `seen`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// `ws` put them there, or a person gave them to it.
    pub ours: BTreeSet<Rule>,
    /// Every rule that the repository listed at a run that finished, since the record began.
    pub seen: BTreeSet<Rule>,
    /// Whether `ws` has once gone through the list to the end: a rule in it that `ws` does not
    /// know is then the person's.
    pub settled: bool,
}

/// The repository's lists; `None` for one that it does not name.
pub type Lists = [Option<Vec<Rule>>; 3];
pub type Entries = [Entry; 3];

/// What a person has decided: that the unclear rules are theirs, that they go, or that the
/// repository's rules that are in the file are ours. The last is about the record alone: the
/// lists stay as they are, and wait for a run without it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Keep,
    Drop,
    Adopt,
}

/// Why a list waits.
pub enum Unclear {
    Rules(Vec<Rule>),
    NotAList,
}

/// What becomes of one list.
#[derive(Default)]
pub struct List {
    /// `None`: it stays as the file has it.
    pub rules: Option<Vec<Rule>>,
    /// What the record says of it from now on, also when it waits.
    pub entry: Entry,
    pub waits: Option<Unclear>,
    pub added: usize,
    pub removed: usize,
    /// The person's own, behind the repository's.
    pub kept: usize,
    /// The repository's rules that are in the file and not known to be ours.
    pub there: Vec<Rule>,
}

/// The entries of a run that has no usable record. `trace`: something shows that there was one, so
/// that a list which the repository does not name may hold rules of ours all the same.
pub fn begin(repo: &Lists, trace: bool) -> Entries {
    repo.each_ref().map(|named| Entry {
        settled: named.is_none() && !trace,
        ..Entry::default()
    })
}

/// 6.5's rule for one list: the repository's, the file's, what the record says, and what a
/// person has decided, if anything.
pub fn settle(
    repo: Option<&[Rule]>,
    live: Option<&Json>,
    entry: &Entry,
    decision: Option<Decision>,
) -> List {
    let mut entry = entry.clone();
    let is_named = repo.is_some() || !entry.ours.is_empty() || !entry.seen.is_empty();
    if entry.settled && !is_named {
        return List {
            entry,
            ..List::default()
        };
    }
    let Some(there) = texts(live) else {
        entry.ours.clear();
        entry.seen.extend(repo.unwrap_or_default().iter().cloned());
        return List {
            entry,
            waits: Some(Unclear::NotAList),
            ..List::default()
        };
    };
    let mut rules: Vec<Rule> = Vec::new();
    for rule in repo.unwrap_or_default() {
        if !rules.contains(rule) {
            rules.push(rule.clone());
        }
    }
    let (common, missing): (Vec<Rule>, Vec<Rule>) =
        rules.iter().cloned().partition(|rule| there.contains(rule));
    if decision == Some(Decision::Adopt) {
        entry.ours.extend(common.iter().cloned());
    }
    let before = common.into_iter().filter(|rule| !entry.ours.contains(rule));
    let before = before.collect();

    let others = || there.iter().filter(|rule| !rules.contains(rule));
    let is_unclear =
        |rule: &&Rule| !entry.ours.contains(rule) && (entry.seen.contains(rule) || !entry.settled);
    let unclear: BTreeSet<Rule> = others().filter(is_unclear).cloned().collect();
    let is_unanswered = !unclear.is_empty() && decision.is_none();
    if is_unanswered || decision == Some(Decision::Adopt) {
        entry.ours.retain(|rule| there.contains(rule));
        entry.seen.extend(rules);
        let unclear: Vec<Rule> = unclear.into_iter().collect();
        return List {
            entry,
            waits: (!unclear.is_empty()).then_some(Unclear::Rules(unclear)),
            there: before,
            ..List::default()
        };
    }
    let goes = |rule: &Rule| {
        entry.ours.contains(rule) || decision == Some(Decision::Drop) && unclear.contains(rule)
    };
    let gone: BTreeSet<&Rule> = others().filter(|rule| goes(rule)).collect();
    let kept: Vec<Rule> = others().filter(|rule| !goes(rule)).cloned().collect();
    let (added, removed) = (missing.len(), gone.len());
    if decision == Some(Decision::Keep) {
        entry.seen.retain(|rule| !unclear.contains(rule));
    }
    entry.seen.extend(rules.iter().cloned());
    entry.ours.extend(missing);
    entry.ours.retain(|rule| rules.contains(rule));
    entry.settled = true;
    let is_absent = live.is_none() && repo.is_none();
    let kept_count = kept.len();
    rules.extend(kept);
    List {
        rules: (!is_absent).then_some(rules),
        entry,
        waits: None,
        added,
        removed,
        kept: kept_count,
        there: before,
    }
}

/// The rules of the file's list; `None` for what is there and no list of texts.
pub(super) fn texts(live: Option<&Json>) -> Option<Vec<Rule>> {
    match live {
        None => Some(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(Rule::new))
            .collect(),
        Some(_) => None,
    }
}

/// What a run is about to write, noted in the record before the settings are replaced: the
/// digest of the file as it was (`None`: there was none) and as it is to be, and the entries that
/// count from then on.
#[derive(Clone, PartialEq, Eq)]
pub struct Step {
    pub before: Option<[u8; 32]>,
    pub after: [u8; 32],
    pub entries: Entries,
}

/// What `ws` knows of the rules in one settings file.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    /// Random, and the record's own: without it a rule could be guessed from a state in a log.
    pub salt: [u8; 16],
    pub entries: Entries,
    pub pending: Option<Step>,
}

impl Record {
    /// What counts for a settings file with this digest (`None`: there is no file). If it is
    /// neither what a pending step began with nor what it was to write, nobody knows whether the
    /// step was made: a rule is ours only if it is so either way.
    pub fn entries_for(&self, file: Option<[u8; 32]>) -> Entries {
        match &self.pending {
            Some(step) if file == step.before => self.entries.clone(),
            Some(step) if file == Some(step.after) => step.entries.clone(),
            Some(step) => std::array::from_fn(|n| {
                let (old, new) = (&self.entries[n], &step.entries[n]);
                Entry {
                    ours: &old.ours & &new.ours,
                    seen: &old.seen | &new.seen,
                    settled: old.settled && new.settled,
                }
            }),
            None => self.entries.clone(),
        }
    }
}

/// The three lists in the file's `permissions`. One that is not an object has no list of texts.
pub fn lists(permissions: Option<&Json>) -> [Option<&Json>; 3] {
    match permissions {
        None => [None; 3],
        Some(object @ Json::Object(_)) => LISTS.map(|name| object.get(name)),
        Some(_) => [Some(&Json::Null); 3],
    }
}

/// What a decision is about, in 8 hex digits: the repository's lists and, for each, what an
/// ordinary run would leave in the file and in the record.
pub fn state(
    salt: &[u8; 16],
    repo: &Lists,
    permissions: Option<&Json>,
    entries: &Entries,
) -> String {
    let live = lists(permissions);
    let parts = (0..3).flat_map(|n| {
        let named = repo[n].as_deref();
        let left = settle(named, live[n], &entries[n], None);
        let stays = left.rules.as_ref().map(array).or(live[n].cloned());
        // (In a list of its own: a file without the list is not one with `null` there.)
        let of = |value: Option<Json>| Json::Array(value.into_iter().collect());
        [of(named.map(array)), of(stays), entry_json(&left.entry)]
    });
    let parts = [Json::text(hex(salt))].into_iter().chain(parts);
    let text = json::write_kept(&Json::Array(parts.collect()), 0);
    hex(&Sha256::digest(text)[..4])
}

const VERSION: &str = "1";

/// The record's bytes. It names the settings file that it is about.
pub fn write_record(record: &Record, settings: &Path) -> Vec<u8> {
    let entries = |entries: &Entries| {
        let named = LISTS.iter().zip(entries);
        Json::Object(
            named
                .map(|(name, entry)| (name.to_string(), entry_json(entry)))
                .collect(),
        )
    };
    let mut members = vec![
        ("version", Json::Number(VERSION.to_owned())),
        ("settings", Json::text(name_of(settings))),
        ("salt", Json::text(hex(&record.salt))),
        ("lists", entries(&record.entries)),
    ];
    if let Some(step) = &record.pending {
        let before = step
            .before
            .map_or(Json::Null, |before| Json::text(hex(&before)));
        let step = [
            ("before", before),
            ("after", Json::text(hex(&step.after))),
            ("lists", entries(&step.entries)),
        ];
        members.push(("pending", object(step)));
    }
    json::write_kept(&object(members), 2).into_bytes()
}

/// The record in these bytes, or why it cannot be used. It has to be what `write_record` makes of
/// it, byte for byte: whatever else is in it, or missing, was not written by this version. (What
/// is changed within a rule, the salt or a digest is mostly not seen: that is a record too.)
pub fn read_record(bytes: &[u8], settings: &Path) -> Result<Record, &'static str> {
    const DAMAGED: &str = "damaged";
    let value = std::str::from_utf8(bytes).ok().map(json::read_private);
    let Some(Ok(value)) = value else {
        return Err(DAMAGED);
    };
    match value.get("version") {
        Some(Json::Number(version)) if version == VERSION => {}
        Some(Json::Number(version)) if version.parse().is_ok_and(|version: u64| version > 1) => {
            return Err("of a later version");
        }
        _ => return Err(DAMAGED),
    }
    match value.get("settings").and_then(Json::as_str) {
        None => return Err(DAMAGED),
        Some(about) if about != name_of(settings) => return Err("about another file"),
        Some(_) => {}
    }
    let record = record(&value).ok_or(DAMAGED)?;
    match write_record(&record, settings) == bytes {
        true => Ok(record),
        false => Err(DAMAGED),
    }
}

fn record(value: &Json) -> Option<Record> {
    let text = |value: &Json, name| value.get(name).and_then(Json::as_str).map(str::to_owned);
    let pending = match value.get("pending") {
        None => None,
        Some(step) => Some(Step {
            before: match step.get("before")? {
                Json::Null => None,
                digest => Some(unhex(digest.as_str()?)?),
            },
            after: unhex(&text(step, "after")?)?,
            entries: entries(step.get("lists")?)?,
        }),
    };
    Some(Record {
        salt: unhex(&text(value, "salt")?)?,
        entries: entries(value.get("lists")?)?,
        pending,
    })
}

fn entries(value: &Json) -> Option<Entries> {
    let mut found = Entries::default();
    for (name, entry) in LISTS.iter().zip(&mut found) {
        let list = value.get(name)?;
        let set = |name| Some(texts(Some(list.get(name)?))?.into_iter().collect());
        *entry = Entry {
            ours: set("ours")?,
            seen: set("seen")?,
            settled: matches!(list.get("settled")?, Json::Bool(true)),
        };
        if !entry.ours.is_subset(&entry.seen) {
            return None;
        }
    }
    Some(found)
}

fn entry_json(entry: &Entry) -> Json {
    object([
        ("ours", array(&entry.ours)),
        ("seen", array(&entry.seen)),
        ("settled", Json::Bool(entry.settled)),
    ])
}

pub(super) fn object(members: impl IntoIterator<Item = (&'static str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

pub(super) fn array<'a>(rules: impl IntoIterator<Item = &'a Rule>) -> Json {
    Json::Array(
        rules
            .into_iter()
            .map(|rule| Json::text(rule.text()))
            .collect(),
    )
}

/// An absolute path as the record has it. One that is no text is there as the digits of its
/// bytes, which are never an absolute path, so that no two are written alike.
fn name_of(path: &Path) -> String {
    let bytes = path.as_os_str().as_encoded_bytes();
    path.to_str().map_or_else(|| hex(bytes), str::to_owned)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex<const N: usize>(digits: &str) -> Option<[u8; N]> {
    let byte = |n: usize| u8::from_str_radix(digits.get(2 * n..2 * n + 2)?, 16).ok();
    let bytes: Option<Vec<u8>> = (0..N).map(byte).collect();
    bytes?.try_into().ok()
}
