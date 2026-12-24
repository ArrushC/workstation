//! A merge of `~/.claude/settings.json` from its beginning to its end (the phase 3 design, 6.2 to
//! 6.6): what is there is looked at, and merged, or refused with the reason; what is replaced is
//! kept; and who put which permission rule there is recorded.
//!
//! **The order.** Three files cannot be written in one step. So the record says what is about to
//! be done to the settings (a *pending step*) before it is done, and the settings themselves show
//! afterwards whether it was: a run that is stopped anywhere leaves something that the next one
//! can go on from. A private copy of the settings comes before both.
//!
//! **Every write is a `Folder::replace`** of exactly the file that was seen, and goes through
//! `Run::put`. The last looks before the step are, in this order: at the file itself; that the
//! private directory is in its place, and what the caller asks (for the settings: that the record
//! is still the file with the pending step); at the lock and the state directory. The look at the
//! settings cannot stand for the last: they can stay the same while another `ws` changes the
//! record under a lock of its own. (That what is *in* the record is the same is looked at before
//! the settings are, so that reading it does not make the time longer in which a change is lost.)
//!
//! **A run starts over** when a file is not what it saw, at most three times. What counted of the
//! record when it began stays what it goes on from, unless it is the record that was changed.
//!
//! **An adoption** is a path of its own that has no way to the settings: it writes the record,
//! and keeps a copy of both.
//!
//! No text made here has a value in it, a person's or the repository's: files, kinds, places.

use std::cell::{OnceCell, RefCell};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::folder::{Extra, Folder, Found, Put, SOMEONE_ELSES, Stage};
use super::lock::{self, Locked};
use super::rules::{self, Decision, Entries, LISTS, List, Lists, Record, Step, Unclear};
use super::settings::{self, Layers};
use crate::core::json::{self, Fault, Json};
use crate::core::{fs, owned, time};

const NAME: &str = "settings.json";
const RECORD: &str = "permissions.json";
const QUESTION: &str = "question.json";
const COPIES: &str = "copies";
/// `ws`'s private directory, in the state directory.
const OWN: &str = "claude-settings";

/// Nothing that is longer is read.
const MOST: u64 = 16 << 20;
/// Of every file that is written here (Unix).
const MODE: u32 = 0o600;
/// How many ordinary copies are kept.
const KEPT: usize = 50;
const MARK: &[u8] = b"\xef\xbb\xbf";

/// The checkout, the home and the state directory.
pub struct Places {
    pub repo: PathBuf,
    pub home: PathBuf,
    pub state: PathBuf,
}

/// What a person has decided, and about which state.
pub struct Answer {
    pub decision: Decision,
    pub state: String,
}

/// What a run had to go on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Began {
    /// The record.
    Recorded,
    /// Nothing shows that `ws` was here before.
    First,
    /// Something does, but there is no record that can be used, for this reason.
    Recovered(&'static str),
}

/// A run that came to its end.
pub struct Merged {
    /// The settings as they are now.
    pub value: Json,
    /// They were replaced. (A mode that was corrected in its place is none.)
    pub written: bool,
    /// What was done to each list, and which wait. (After an adoption that was not carried out:
    /// what an ordinary run would do.)
    pub lists: [List; 3],
    /// What a decision about the lists has to name. `None`: there is no record.
    pub state: Option<String>,
    /// Whether the decision was carried out; `None` if there was none.
    pub applied: Option<bool>,
    pub began: Began,
    /// What was replaced, or kept for another reason.
    pub copy: Option<PathBuf>,
    /// The file with what is asked, or why it is not there.
    pub question: Result<PathBuf, String>,
    /// After an adoption: an ordinary run has something to do.
    pub behind: bool,
    pub notes: Vec<String>,
}

/// Why the settings were not merged.
pub enum Why {
    Empty,
    WhiteSpace,
    Malformed(Fault),
    Changing,
    Link,
    SomeoneElses,
    /// A new file in its place would not have this.
    Extra(Extra),
    /// `~/.claude` leads to another directory now.
    DirectoryReplaced,
    Other(String),
}

/// What has become of the settings by then.
#[derive(Debug, PartialEq, Eq)]
pub enum Fate {
    AsTheyWere,
    /// They are what this run was to write.
    Replaced,
    /// Nothing has their name; this file, if there is one, has what they were to become.
    Gone(Option<PathBuf>),
    /// Something else is there, or it cannot be looked at.
    Unknown,
}

pub struct Failure {
    pub why: Why,
    pub settings: Fate,
    /// The settings' path.
    file: Box<Path>,
    /// The copy of what they were, where they may have been replaced.
    copy: Option<Box<Path>>,
}

impl From<Why> for Failure {
    fn from(why: Why) -> Failure {
        Failure {
            why,
            settings: Fate::AsTheyWere,
            file: Path::new("").into(),
            copy: None,
        }
    }
}

impl From<String> for Failure {
    fn from(why: String) -> Failure {
        Why::Other(why).into()
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = self.file.display();
        let recover = "Close Claude Code and look at it again: if it has content now, run `ws \
                       claude-settings`. If not, put a copy of your settings in its place, or \
                       delete it, and then run that";
        let lost = |what: &str, look: &str| {
            let what = format!("it has {what}, which a new file in its place would not have");
            let look = format!("`{look}` shows it. What is to become of it is yours to decide");
            (what, look)
        };
        let (why, then) = match &self.why {
            Why::Empty => ("it is empty".to_owned(), recover.to_owned()),
            Why::WhiteSpace => ("there is only white space in it".into(), recover.into()),
            Why::Malformed(fault) => (
                fault.to_string(),
                "Put that right, and run `ws claude-settings` again".into(),
            ),
            Why::Changing => (
                "it kept changing".into(),
                "Run `ws claude-settings` again when no other program writes to it".into(),
            ),
            Why::Link => (
                "it is a link, which is not followed".into(),
                "What it leads to has the repository's settings only if you put them there".into(),
            ),
            Why::SomeoneElses => (
                "it belongs to another account".into(),
                format!(
                    "Look whose it is, and at what is in it, before anything else: `{}`",
                    match cfg!(windows) {
                        true => format!("(Get-Acl \"{file}\").Owner"),
                        false => format!("ls -l '{file}'"),
                    }
                ),
            ),
            Why::Extra(Extra::Streams) => lost(
                "a named data stream (a download has one, Zone.Identifier)",
                &format!("Get-Item \"{file}\" -Stream *"),
            ),
            Why::Extra(Extra::Label) => lost(
                "an integrity label of its own",
                &format!("icacls \"{file}\""),
            ),
            Why::Extra(Extra::Attributes) => {
                lost("an extended attribute", &format!("getfattr '{file}'"))
            }
            Why::Extra(Extra::AccessList) => lost(
                "an access list with an entry for somebody by name",
                &format!("getfacl '{file}'"),
            ),
            Why::DirectoryReplaced => (
                "the directory it is in was replaced during the merge".into(),
                "Run `ws claude-settings` again".into(),
            ),
            Why::Other(why) => (format!("the merge stopped: {why}"), String::new()),
        };
        let kept = self.copy.as_ref().map_or(String::new(), |copy| {
            format!(". What they were is in {}", copy.display())
        });
        let fate = match &self.settings {
            Fate::AsTheyWere => "The settings are as they were: the enforced settings and the \
                                 guard hooks were not updated"
                .to_owned(),
            Fate::Replaced => "The new settings are in their place all the same".into(),
            Fate::Gone(Some(new)) => format!(
                "Nothing has the settings' name now. What was in them, with what the merge added, \
                 is in {new}: `mv '{new}' '{file}'` puts it there",
                new = new.display()
            ),
            Fate::Gone(None) => format!("Nothing has the settings' name now{kept}"),
            Fate::Unknown => {
                format!("They may have been replaced: look at what is there{kept}")
            }
        };
        write!(f, "{file}: {why}. {fate}.")?;
        match then.is_empty() {
            true => Ok(()),
            false => write!(f, " {then}."),
        }
    }
}

/// Where a test looks into a run: when it waits, and before each thing that it writes, makes,
/// changes or removes, with the name of that file. A replacement (and a corrected mode) has its
/// stages; `None` is before anything that is done in another way.
pub trait Steps {
    fn pause(&self);
    fn at(&self, name: &str, stage: Option<Stage>);
}

struct Nobody;

impl Steps for Nobody {
    fn pause(&self) {
        std::thread::sleep(Duration::from_millis(250));
    }

    fn at(&self, _: &str, _: Option<Stage>) {}
}

/// Merges the settings, or carries out what a person has decided about the permission rules.
pub fn run(places: &Places, answer: Option<&Answer>) -> Result<Merged, Failure> {
    run_with(places, answer, &Nobody)
}

pub fn run_with(
    places: &Places,
    answer: Option<&Answer>,
    steps: &dyn Steps,
) -> Result<Merged, Failure> {
    let file = places.home.join(".claude").join(NAME);
    let is_adoption = answer.is_some_and(|answer| answer.decision == Decision::Adopt);
    let run = Run::begin(places, &file, is_adoption, steps).map_err(Failure::from);
    let ended = run.and_then(|run| run.attempts(answer, is_adoption));
    ended.map_err(|failure| Failure {
        file: file.into(),
        ..failure
    })
}

struct Run<'a> {
    layers: Layers,
    locked: Locked,
    file: &'a Path,
    steps: &'a dyn Steps,
    /// `~/.claude`; `None` where an adoption finds none.
    claude: Option<Folder>,
    /// `ws`'s private directory, once it is opened. It is made at the first write to it: that it
    /// is there says that `ws` has been here.
    own: OnceCell<Folder>,
    notes: RefCell<Vec<String>>,
}

/// What a run goes on from.
struct Basis {
    began: Began,
    salt: [u8; 16],
    /// What counts: worked out once, from the settings that were there then.
    entries: Entries,
    /// The record on the disk, as this run saw it or wrote it.
    record: Found,
    /// A record that cannot be used, until it is kept.
    unusable: Option<Vec<u8>>,
    /// This run has put a pending step on the disk.
    is_pending: bool,
}

/// What is made of the settings.
struct Plan {
    /// Whether a decision was given that is about this state.
    is_decided: bool,
    state: String,
    lists: [List; 3],
    value: Json,
}

/// What that takes.
#[derive(Clone, Copy, PartialEq)]
enum Need {
    Nothing,
    /// Unix: another mode of the file that is there.
    Mode,
    /// A new file.
    File,
}

impl<'a> Run<'a> {
    /// The layers read, the lock taken, and `~/.claude` opened: an ordinary run makes it when it
    /// is not there.
    fn begin(
        places: &Places,
        file: &'a Path,
        is_adoption: bool,
        steps: &'a dyn Steps,
    ) -> Result<Run<'a>, String> {
        let claude = places.home.join(".claude");
        let mut run = Run {
            layers: settings::layers(&places.repo)?,
            locked: lock::take(&places.state)?,
            file,
            steps,
            claude: open(&claude)?,
            own: OnceCell::new(),
            notes: RefCell::default(),
        };
        if run.claude.is_none() && !is_adoption {
            run.ask(".claude")?;
            match fs::make_private(&claude) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(said(&claude, error));
                }
                _ => run.claude = Some(Folder::open(&claude)?),
            }
        }
        Ok(run)
    }

    fn attempts(&self, answer: Option<&Answer>, is_adoption: bool) -> Result<Merged, Failure> {
        let mut basis = None;
        let mut failure = Why::Changing.into();
        for _ in 0..3 {
            match self.attempt(answer, is_adoption, &mut basis) {
                Ok(Some(merged)) => return Ok(merged),
                Ok(None) => {}
                Err(why) => {
                    failure = why;
                    break;
                }
            }
        }
        // What was about to be done was not: the record says again what counted. (Where that
        // fails too, or the directory is another one, the next run sees it by the settings.)
        let was_not = failure.settings == Fate::AsTheyWere;
        if let Some(basis) = basis.as_mut().filter(|basis| basis.is_pending)
            && was_not
            && !matches!(failure.why, Why::DirectoryReplaced)
        {
            let entries = basis.entries.clone();
            let _ = self.record(basis, &entries, None, &|_| true);
        }
        Err(failure)
    }

    /// `None`: something was not what it had been; start over.
    fn attempt(
        &self,
        answer: Option<&Answer>,
        is_adoption: bool,
        known: &mut Option<Basis>,
    ) -> Result<Option<Merged>, Failure> {
        let Some((was, live)) = settings(self.claude.as_ref(), self.steps)? else {
            return Ok(None);
        };
        self.enter()?;
        let own = self.own.get();
        if let (Some(basis), Some(own)) = (&known, own)
            && look(own, RECORD)? != basis.record
        {
            *known = None;
        }
        // (An adoption has written nothing yet, so it can work out what counts again.)
        let basis = match known {
            Some(basis) if !is_adoption => basis,
            _ => known.insert(basis(own, &self.layers.lists, self.file, &was)?),
        };
        let plan = plan(&self.layers, &live, basis, answer);
        match is_adoption {
            true => self.adopt(&was, live, basis, plan),
            false => self.merge(&was, live, basis, plan, answer.is_some()),
        }
    }

    fn merge(
        &self,
        was: &Found,
        live: Json,
        basis: &mut Basis,
        plan: Plan,
        is_asked: bool,
    ) -> Result<Option<Merged>, Failure> {
        let (bytes, need) = needs(was, &live, &plan.value);
        let is_replaced = need == Need::File;
        let mut copy = None;
        if let Found::File(seen) = was {
            // (A mode takes nothing from an attribute, but from an entry for somebody by name.)
            let is_lost = |extra| is_replaced || need == Need::Mode && extra == Extra::AccessList;
            if let Some(extra) = seen.extra.filter(|extra| is_lost(*extra)) {
                return Err(Why::Extra(extra).into());
            }
            let kind = match basis.began {
                Began::Recorded => "",
                Began::First => "first-",
                Began::Recovered(_) => "recovery-",
            };
            if is_replaced || !kind.is_empty() {
                copy = Some(self.keep(kind, &seen.bytes)?);
            }
        }
        if let Some(bytes) = &basis.unusable {
            self.keep("record-", bytes)?;
            basis.unusable = None;
        }
        let entries = plan.lists.each_ref().map(|list| list.entry.clone());
        if is_replaced {
            let step = Step {
                before: digest(was),
                after: Sha256::digest(&bytes).into(),
                entries: entries.clone(),
            };
            let counts = basis.entries.clone();
            if !self.record(basis, &counts, Some(step), &|_| true)? {
                return Ok(None);
            }
        }
        let new = is_replaced.then_some(&bytes[..]);
        if need != Need::Nothing && !self.write(was, new, basis, copy.as_ref())? {
            return Ok(None);
        }
        if matches!(was, Found::Nothing) {
            self.say_what_is_gone(&basis.entries);
        }
        // The settings are done. What fails from here on leaves the pending step to the next run,
        // which sees by them that it was carried out.
        let is_same = |_| is_replaced || self.are_still(was);
        match self.record(basis, &entries, None, &is_same) {
            Ok(true) => {}
            Ok(false) if !is_replaced => return Ok(None),
            Err(why) if !is_replaced => return Err(why.into()),
            Ok(false) => self.note(
                "the record of whose permission rule is whose was changed by another program \
                 during the merge: it is left as it is, and this merge is not in it"
                    .into(),
            ),
            Err(why) => self.note(format!(
                "the record of whose permission rule is whose was not finished ({why}): the \
                 next merge does that"
            )),
        }
        let value = if is_replaced { plan.value } else { live };
        let state = self.state(basis, &value, &entries);
        let question = self.question(&state, &plan.lists);
        self.locked.still().map_err(|why| Failure {
            settings: match is_replaced {
                true => Fate::Replaced,
                false => Fate::AsTheyWere,
            },
            ..why.into()
        })?;
        Ok(Some(Merged {
            value,
            written: is_replaced,
            lists: plan.lists,
            state: Some(state),
            applied: is_asked.then_some(plan.is_decided),
            began: basis.began,
            copy,
            question,
            behind: false,
            notes: self.notes.take(),
        }))
    }

    /// The record alone, and only if the decision is about what is there. Nothing here can write
    /// to the settings.
    fn adopt(
        &self,
        was: &Found,
        live: Json,
        basis: &mut Basis,
        plan: Plan,
    ) -> Result<Option<Merged>, Failure> {
        let (mut state, mut copy) = (None, None);
        if let (Began::Recorded, Found::File(seen)) = (basis.began, was) {
            if plan.is_decided {
                copy = Some(self.keep("adoption-", &seen.bytes)?);
                if let Found::File(record) = &basis.record {
                    self.keep("adoption-record-", &record.bytes)?;
                }
                let entries = plan.lists.each_ref().map(|list| list.entry.clone());
                if !self.record(basis, &entries, None, &|_| self.are_still(was))? {
                    return Ok(None);
                }
                basis.entries = entries;
            }
            state = Some(self.state(basis, &live, &basis.entries));
        }
        let question = match &state {
            Some(state) => self.question(state, &plan.lists),
            None => Err("there is no record to adopt anything into: nothing was asked".into()),
        };
        let next = self::plan(&self.layers, &live, basis, None);
        self.locked.still()?;
        Ok(Some(Merged {
            behind: needs(was, &live, &next.value).1 != Need::Nothing,
            value: live,
            written: false,
            applied: Some(copy.is_some()),
            lists: plan.lists,
            state,
            began: basis.began,
            copy,
            question,
            notes: self.notes.take(),
        }))
    }

    /// The new settings put in their place, or without any the mode corrected. `false`: they, or
    /// the record, are not what this run saw.
    fn write(
        &self,
        was: &Found,
        new: Option<&[u8]>,
        basis: &Basis,
        copy: Option<&PathBuf>,
    ) -> Result<bool, Failure> {
        let claude = self.claude.as_ref();
        let claude = claude.expect("a run that writes has opened it");
        let is_known = |stage| match (&basis.record, self.own.get()) {
            (Found::File(seen), Some(own)) if stage == Stage::Looked => {
                own.still_leads_to(RECORD, &seen.known)
            }
            (record, Some(own)) => look(own, RECORD).is_ok_and(|now| now == *record),
            (_, None) => true,
        };
        let (known, error) = match self.put(claude, NAME, was, new, &is_known)? {
            Put::Done(known) => (known, None),
            Put::Unsure(known, error) => (known, Some(error)),
            _ => return Ok(false),
        };
        if !claude.is_in_place() {
            return Err(Why::DirectoryReplaced.into());
        }
        let Some(error) = error else {
            return Ok(true);
        };
        let is_new = |name: &String| claude.still_leads_to(name, &known);
        let settings = if is_new(&NAME.to_owned()) {
            Fate::Replaced
        } else if matches!(claude.look(NAME, MOST), Ok(Found::Nothing)) {
            let left = claude.left().into_iter().find(is_new);
            Fate::Gone(left.map(|name| claude.path().join(name)))
        } else {
            Fate::Unknown
        };
        Err(Failure {
            settings,
            copy: copy.map(|copy| copy.as_path().into()),
            ..error.to_string().into()
        })
    }

    /// Whether the settings are still that file, with that in it. (Its mode may be another by now.)
    fn are_still(&self, was: &Found) -> bool {
        let now = self.claude.as_ref().map(|claude| claude.look(NAME, MOST));
        match (was, now) {
            (Found::File(was), Some(Ok(Found::File(now)))) => {
                now.known == was.known && now.bytes == was.bytes
            }
            _ => false,
        }
    }

    /// The record as it is from now on. `false`: the one on the disk is not the one this run
    /// knows, or what `last` asks is not so.
    fn record(
        &self,
        basis: &mut Basis,
        entries: &Entries,
        pending: Option<Step>,
        last: &dyn Fn(Stage) -> bool,
    ) -> Result<bool, String> {
        let is_pending = pending.is_some();
        let record = Record {
            salt: basis.salt,
            entries: entries.clone(),
            pending,
        };
        let bytes = rules::write_record(&record, self.file);
        if matches!(&basis.record, Found::File(seen) if seen.bytes == bytes) {
            return Ok(true);
        }
        let own = self.own()?;
        let known = match self.put(own, RECORD, &basis.record, Some(&bytes), last)? {
            Put::Done(known) => known,
            Put::Unsure(known, error) if own.still_leads_to(RECORD, &known) => {
                return Err(said(&own.path().join(RECORD), error));
            }
            _ => return Ok(false),
        };
        let now = look(own, RECORD)?;
        let is_ours =
            matches!(&now, Found::File(seen) if seen.known == known && seen.bytes == bytes);
        if is_ours {
            basis.record = now;
            basis.is_pending = is_pending;
        }
        Ok(is_ours)
    }

    /// A private copy, under a name that begins with `kind`: the newest of its kind, if that is
    /// one of these very bytes, or a new one. An ordinary one (`""`) is one of `KEPT`: once it is
    /// there, the oldest beyond that go.
    fn keep(&self, kind: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let own = self.own()?;
        self.ask(COPIES)?;
        let copies = Folder::open_private(&own.path().join(COPIES))?;
        let mut names = names(&copies)?;
        names.retain(|name| is_copy(name, kind));
        if let Some(newest) = names.last() {
            self.ask(newest)?;
            let is_private = copies.narrow(newest).is_ok();
            let found = look(&copies, newest);
            if is_private && matches!(found, Ok(Found::File(seen)) if seen.bytes == bytes) {
                return Ok(copies.path().join(newest));
            }
        }
        let new = format!(
            "{kind}{}-{:08x}.json",
            time::stamp(),
            owned::random() as u32
        );
        let path = copies.path().join(&new);
        match self.put(&copies, &new, &Found::Nothing, Some(bytes), &|_| true)? {
            Put::Done(_) if copies.is_in_place() => {}
            Put::Unsure(_, error) => return Err(said(&path, error)),
            _ => return Err(said(&path, "another program was in the way of this copy")),
        }
        if kind.is_empty() {
            for old in &names[..(names.len() + 1).saturating_sub(KEPT)] {
                self.ask(old)?;
                if let Err(error) = copies.remove(old) {
                    let why = format!("an old copy cannot be removed: {error}");
                    self.note(said(&copies.path().join(old), why));
                }
            }
        }
        Ok(path)
    }

    /// What is asked, for a person to read, or why it cannot be written. Nothing depends on it.
    fn question(&self, state: &str, lists: &[List; 3]) -> Result<PathBuf, String> {
        let about = "What ws asks about the permission rules in the Claude settings. This file \
                     informs, and decides nothing: ws does not go by what is in it";
        let mut value = rules::object([("about", Json::text(about)), ("state", Json::text(state))]);
        for (name, list) in LISTS.iter().zip(lists) {
            let unclear = match &list.waits {
                Some(Unclear::Rules(rules)) => &rules[..],
                _ => &[],
            };
            let members = [
                ("unclear", rules::array(unclear)),
                ("there_before", rules::array(&list.there)),
            ];
            value.set(name, rules::object(members));
        }
        let bytes = json::write_kept(&value, 2).into_bytes();
        let own = self.own()?;
        let path = own.path().join(QUESTION);
        self.ask(QUESTION)?;
        own.narrow(QUESTION).map_err(|error| said(&path, error))?;
        let was = look(own, QUESTION)?;
        if matches!(&was, Found::File(seen) if seen.bytes == bytes) {
            return Ok(path);
        }
        match self.put(own, QUESTION, &was, Some(&bytes), &|_| true)? {
            Put::Done(_) => Ok(path),
            Put::Unsure(_, error) => Err(said(&path, error)),
            _ => Err(said(&path, "another program changed it")),
        }
    }

    /// `Folder::replace`, or without new bytes `set_mode`, under the lock, and only while `last`
    /// says yes and the private directory is in its place. A `last` that says no is `Changed`.
    fn put(
        &self,
        folder: &Folder,
        name: &str,
        was: &Found,
        new: Option<&[u8]>,
        last: &dyn Fn(Stage) -> bool,
    ) -> Result<Put, String> {
        let mut first = |stage, _: &str| {
            self.steps.at(name, Some(stage));
            if stage == Stage::Placed {
                return Ok(());
            }
            self.has_its_directory()?;
            last(stage).then_some(()).ok_or_else(String::new)
        };
        let mut at = self.locked.guarding(&mut first);
        let answer = match new {
            Some(bytes) => folder.replace(name, was, bytes, MODE, &mut at),
            #[cfg(unix)]
            None => folder.set_mode(name, was, MODE, &mut at),
            #[cfg(windows)]
            None => unreachable!("no file has a mode here"),
        };
        match answer.map_err(|error| said(&folder.path().join(name), error))? {
            Put::Stopped(why) if why.is_empty() => Ok(Put::Changed),
            Put::Stopped(why) => Err(why),
            put => Ok(put),
        }
    }

    /// Before everything that is made, changed or removed in another way than by `put`.
    fn ask(&self, name: &str) -> Result<(), String> {
        self.steps.at(name, None);
        self.has_its_directory()?;
        self.locked.still()
    }

    fn has_its_directory(&self) -> Result<(), String> {
        match self.own.get() {
            Some(own) if !own.is_in_place() => {
                Err(said(own.path(), "another directory has this name now"))
            }
            _ => Ok(()),
        }
    }

    /// `ws`'s private directory, which is made when it is not there.
    fn own(&self) -> Result<&Folder, String> {
        if let Some(own) = self.own.get() {
            return Ok(own);
        }
        self.ask(OWN)?;
        let own = Folder::open_private(&self.locked.state().join(OWN))?;
        Ok(self.own.get_or_init(|| own))
    }

    /// The private directory opened, if it is there: the record in it made private, and what
    /// stopped runs left beside a file of ours removed. (Without that file it may be the only one.)
    fn enter(&self) -> Result<(), String> {
        let is_there = open(&self.locked.state().join(OWN))?.is_some();
        if self.own.get().is_some() || !is_there {
            return Ok(());
        }
        let own = self.own()?;
        self.ask(RECORD)?;
        let narrowed = own.narrow(RECORD);
        narrowed.map_err(|error| said(&own.path().join(RECORD), error))?;
        let names = names(own)?;
        for file in [RECORD, QUESTION] {
            let is_there = names.iter().any(|name| name == file);
            let left = names.iter().filter(|name| is_there && is_left(name, file));
            for name in left {
                self.ask(name)?;
                if let Err(error) = own.remove(name) {
                    self.note(said(&own.path().join(name), error));
                }
            }
        }
        Ok(())
    }

    /// The settings were made where there were none. If some had been merged before, or there is a
    /// file that may have been to become them, that is said.
    fn say_what_is_gone(&self, entries: &Entries) {
        let file = self.file.display();
        if entries.iter().any(|entry| !entry.seen.is_empty()) {
            self.note(format!(
                "{file} was gone, and is made anew: it has only what the repository gives it"
            ));
        }
        let names = self.claude.as_ref().map(names);
        for name in names.and_then(Result::ok).unwrap_or_default() {
            if is_left(&name, NAME) {
                let left = self.file.with_file_name(name);
                let what = "a merge that was stopped left this file: your settings may be in it";
                self.note(said(&left, what));
            }
        }
    }

    /// What the next decision has to name.
    fn state(&self, basis: &Basis, value: &Json, entries: &Entries) -> String {
        let permissions = value.get("permissions");
        rules::state(&basis.salt, &self.layers.lists, permissions, entries)
    }

    fn note(&self, note: String) {
        self.notes.borrow_mut().push(note);
    }
}

/// The directory, if anything has its name.
fn open(path: &Path) -> Result<Option<Folder>, String> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Folder::open(path).map(Some),
    }
}

fn look(folder: &Folder, name: &str) -> Result<Found, String> {
    let found = folder.look(name, MOST);
    found.map_err(|error| said(&folder.path().join(name), error))
}

/// The names in the directory that are text, in their order.
fn names(folder: &Folder) -> Result<Vec<String>, String> {
    let names = folder.names().map_err(|error| said(folder.path(), error))?;
    let mut names: Vec<_> = names
        .into_iter()
        .filter_map(|name| name.into_string().ok())
        .collect();
    names.sort();
    Ok(names)
}

/// What went wrong with a file, and which. (Some errors name it themselves.)
fn said(path: &Path, why: impl fmt::Display) -> String {
    let (path, why) = (path.display().to_string(), why.to_string());
    match why.contains(&path) {
        true => why,
        false => format!("{path}: {why}"),
    }
}

/// `<kind>20261223-182100-0123abcd.json`.
fn is_copy(name: &str, kind: &str) -> bool {
    let name = name.strip_prefix(kind);
    let Some(name) = name.and_then(|name| name.strip_suffix(".json")) else {
        return false;
    };
    let parts: Vec<&str> = name.split('-').collect();
    matches!(parts[..], [day, time, end]
        if is_number(day, 8, 10) && is_number(time, 6, 10) && is_number(end, 8, 16))
}

/// The temporary file of a replacement of `file`, by its name.
fn is_left(name: &str, file: &str) -> bool {
    let end = name.strip_prefix(&format!(".{file}.ws-"));
    end.is_some_and(|end| is_number(end, 16, 16))
}

fn is_number(text: &str, digits: usize, radix: u32) -> bool {
    let is_digit = |c: char| c.is_digit(radix) && !c.is_ascii_uppercase();
    text.len() == digits && text.chars().all(is_digit)
}

fn digest(found: &Found) -> Option<[u8; 32]> {
    match found {
        Found::File(seen) => Some(Sha256::digest(&seen.bytes).into()),
        _ => None,
    }
}

/// The settings and their value: an empty object where nothing is, at two looks. `None`: they are
/// something else at the second. (There is one only where the first finds nothing to merge.)
fn settings(claude: Option<&Folder>, steps: &dyn Steps) -> Result<Option<(Found, Json)>, Failure> {
    let look = || match claude {
        None => Ok(Found::Nothing),
        Some(claude) => claude.look(NAME, MOST).map_err(|error| {
            format!("it cannot be read: {error}. Its owner or its access rules can be the reason")
        }),
    };
    let first = look()?;
    let value = match &first {
        Found::Nothing => Ok(Json::Object(Vec::new())),
        Found::File(seen) if cfg!(windows) && seen.read_only => {
            return Err("it is read-only".to_owned().into());
        }
        Found::File(seen) => value(&seen.bytes),
        Found::Link => return Err(Why::Link.into()),
        Found::Other(SOMEONE_ELSES) => return Err(Why::SomeoneElses.into()),
        Found::Other(what) => return Err(format!("it {what}").into()),
    };
    if matches!(first, Found::Nothing) || value.is_err() {
        steps.pause();
        if look()? != first {
            return Ok(None);
        }
    }
    Ok(Some((first, value?)))
}

fn value(bytes: &[u8]) -> Result<Json, Why> {
    let text = bytes.strip_prefix(MARK).unwrap_or(bytes);
    if bytes.is_empty() {
        return Err(Why::Empty);
    } else if text.iter().all(|byte| b" \t\r\n".contains(byte)) {
        return Err(Why::WhiteSpace);
    }
    let text = std::str::from_utf8(text).map_err(|_| {
        let before = text.utf8_chunks().next().map_or("", |chunk| chunk.valid());
        Why::Malformed(Fault::after(before, "it is not UTF-8"))
    })?;
    match json::read_private(text).map_err(Why::Malformed)? {
        value @ Json::Object(_) => Ok(value),
        _ => Err(Why::Malformed(Fault::after("", "it is not an object"))),
    }
}

/// What the record in the private directory says for these settings, or what a run begins with
/// that has none it can use.
fn basis(
    own: Option<&Folder>,
    repo: &Lists,
    file: &Path,
    settings: &Found,
) -> Result<Basis, String> {
    let record = own.map_or(Ok(Found::Nothing), |own| look(own, RECORD))?;
    let mut unusable = None;
    let read = match &record {
        Found::Nothing => Err("missing"),
        Found::File(seen) => rules::read_record(&seen.bytes, file).inspect_err(|_| {
            unusable = Some(seen.bytes.clone());
        }),
        _ => Err("damaged"),
    };
    let (began, salt, entries) = match read {
        Ok(read) => {
            let entries = read.entries_for(digest(settings));
            (Began::Recorded, read.salt, entries)
        }
        Err(why) => {
            let is_trace = own.is_some();
            let began = match is_trace {
                true => Began::Recovered(why),
                false => Began::First,
            };
            let mut salt = [0; 16];
            for half in salt.chunks_mut(8) {
                half.copy_from_slice(&owned::random().to_le_bytes());
            }
            (began, salt, rules::begin(repo, is_trace))
        }
    };
    Ok(Basis {
        began,
        salt,
        entries,
        record,
        unusable,
        is_pending: false,
    })
}

/// What becomes of the settings: the decision counts only if it is about what is there.
fn plan(layers: &Layers, live: &Json, basis: &Basis, answer: Option<&Answer>) -> Plan {
    let permissions = live.get("permissions");
    let state = rules::state(&basis.salt, &layers.lists, permissions, &basis.entries);
    let decision = answer
        .filter(|answer| answer.state == state)
        .map(|answer| answer.decision);
    let there = rules::lists(permissions);
    let lists = std::array::from_fn(|n| {
        let named = layers.lists[n].as_deref();
        rules::settle(named, there[n], &basis.entries[n], decision)
    });
    let mut value = settings::merge(&layers.seed, live, &layers.enforced);
    let mut permissions = value.get("permissions").cloned();
    for (name, list) in LISTS.iter().zip::<&[List; 3]>(&lists) {
        if let Some(rules) = &list.rules {
            let held = permissions.get_or_insert(Json::Object(Vec::new()));
            held.set(name, rules::array(rules));
        }
    }
    if let Some(permissions) = permissions {
        value.set("permissions", permissions);
    }
    Plan {
        is_decided: decision.is_some(),
        state,
        lists,
        value,
    }
}

/// The bytes that the settings are to be, and what that takes. Where the value is the same they
/// are the file's own, but for a byte order mark.
fn needs(was: &Found, live: &Json, value: &Json) -> (Vec<u8>, Need) {
    let written = || json::write_kept(value, 2).into_bytes();
    let Found::File(seen) = was else {
        return (written(), Need::File);
    };
    let bytes = match value.same(live) {
        true => seen
            .bytes
            .strip_prefix(MARK)
            .unwrap_or(&seen.bytes)
            .to_vec(),
        false => written(),
    };
    let need = if bytes != seen.bytes {
        Need::File
    } else if cfg!(windows) || seen.mode == MODE {
        Need::Nothing
    } else if seen.linked {
        // (Its other name would get the mode too.)
        Need::File
    } else {
        Need::Mode
    };
    (bytes, need)
}

/// What is there, and what an ordinary run would make of it.
pub struct Compared {
    pub began: Began,
    /// What a decision has to name. `None`: there is no record.
    pub state: Option<String>,
    pub repo: Lists,
    pub live: Json,
    pub lists: [List; 3],
    /// An ordinary run has something to do.
    pub behind: bool,
    /// The file with what is asked, and whether it is there and about this state.
    pub question: PathBuf,
    pub is_current: bool,
}

/// Reads, and makes, changes and waits for nothing: the lock is not even looked at.
pub fn compare(places: &Places) -> Result<Compared, Failure> {
    let file = places.home.join(".claude").join(NAME);
    let compared = || {
        let layers = settings::layers(&places.repo)?;
        let claude = open(&places.home.join(".claude"))?;
        let mut found = None;
        for _ in 0..3 {
            found = found.or(settings(claude.as_ref(), &Nobody)?);
        }
        let (was, live) = found.ok_or(Why::Changing)?;
        let path = places.state.join(OWN);
        let own = open(&path)?;
        let basis = basis(own.as_ref(), &layers.lists, &file, &was)?;
        let plan = plan(&layers, &live, &basis, None);
        let asked = own.and_then(|own| own.look(QUESTION, MOST).ok());
        let asked = match &asked {
            Some(Found::File(seen)) => value(&seen.bytes).ok(),
            _ => None,
        };
        let asked = asked.as_ref().and_then(|asked| asked.get("state"));
        Ok(Compared {
            is_current: asked.and_then(Json::as_str) == Some(&plan.state),
            state: (basis.began == Began::Recorded).then_some(plan.state),
            began: basis.began,
            behind: needs(&was, &live, &plan.value).1 != Need::Nothing,
            repo: layers.lists,
            live,
            lists: plan.lists,
            question: path.join(QUESTION),
        })
    };
    compared().map_err(|failure: Failure| Failure {
        file: file.clone().into(),
        ..failure
    })
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    /// (No test can make a file on Unix that is another account's, so the folder is told that the
    /// user is somebody else. On Windows CI's tests make one: `provision_transaction`.)
    #[test]
    fn a_file_of_another_account_is_left() {
        let scratch = owned::OwnedDir::make("ws-merge-owner-").unwrap();
        let path = scratch.path().join(NAME);
        std::fs::write(&path, "{\"privatenote\": 1}").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        assert!(settings(Some(&folder), &Nobody).is_ok());
        let folder = folder.of_another_user();
        let Err(failure) = settings(Some(&folder), &Nobody) else {
            panic!("it was read");
        };
        assert!(matches!(failure.why, Why::SomeoneElses), "{failure}");
        assert_eq!(failure.settings, Fate::AsTheyWere);
        let file = path.as_path().into();
        let said = Failure { file, ..failure }.to_string();
        // What it is, that nothing was done, and how to look. Not how to take it.
        for part in ["another account", "as they were", "not updated", "ls -l"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        for part in ["privatenote", "chown", "sudo"] {
            assert!(!said.contains(part), "{part}: {said}");
        }
        drop(folder);
        assert!(scratch.remove().complete());
    }
}
