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

use crate::core::json::Json;

/// The three lists of permission rules. `Lists` and `Entries` are in this order.
pub const LISTS: [&str; 3] = ["allow", "ask", "deny"];

/// One permission rule. It can hold a path, a host or a customer's name, so it has no `Debug` and
/// no `Display`: a message with one in it does not compile. `text` is for the record and the
/// question file.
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

/// What the record says of a list. Both sets hold only rules that the repository has listed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// `ws` put them there, or a person gave them to it.
    pub ours: BTreeSet<Rule>,
    /// Every rule the repository has listed since the record began.
    pub seen: BTreeSet<Rule>,
    /// Whether `ws` has once gone through the list to the end: a rule in it that `ws` does not
    /// know is then the person's.
    pub settled: bool,
}

/// The repository's lists; `None` for one that it does not name.
pub type Lists = [Option<Vec<Rule>>; 3];
pub type Entries = [Entry; 3];

/// What a person has decided: that the unclear rules are theirs, that they go, or that the
/// repository's rules that are in the file are ours.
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
    todo!()
}

/// 6.5's rule for one list: the repository's, the file's, what the record says, and what a
/// person has decided, if anything.
pub fn settle(
    repo: Option<&[Rule]>,
    live: Option<&Json>,
    entry: &Entry,
    decision: Option<Decision>,
) -> List {
    todo!()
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
        todo!()
    }
}

/// The three lists in the file's `permissions`. One that is not an object has no list of texts.
pub fn lists(permissions: Option<&Json>) -> [Option<&Json>; 3] {
    todo!()
}

/// What a decision is about, in 8 hex digits: the repository's lists and, for each, what an
/// ordinary run would leave in the file and in the record.
pub fn state(
    salt: &[u8; 16],
    repo: &Lists,
    permissions: Option<&Json>,
    entries: &Entries,
) -> String {
    todo!()
}

/// The record's bytes. It names the settings file that it is about.
pub fn write_record(record: &Record, settings: &Path) -> Vec<u8> {
    todo!()
}

/// The record in these bytes, or why it cannot be used. It has to be what `write_record` makes of
/// it, byte for byte: whatever else is in it, or missing, was not written by this version.
pub fn read_record(bytes: &[u8], settings: &Path) -> Result<Record, &'static str> {
    todo!()
}
