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

use std::cell::{Cell, OnceCell, RefCell};
use std::fmt;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::folder::{Extra, Folder, Found, Put, SOMEONE_ELSES, Seen, Stage, is_absent};
use super::lock::{self, Locked};
pub use super::outcome::{Failure, Fate, Why};
use super::rules::{self, Decision, Entries, Entry, LISTS, List, Lists, Record, Step, Unclear};
use super::settings::{self, Layers};
use crate::core::json::{self, Fault, Json};
use crate::core::{fs, owned};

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
    /// One in which no rule of the repository's was seen yet: a first run, or a recovery, that did
    /// not come to its end.
    Unfinished,
    /// Nothing shows that `ws` was here before.
    First,
    /// Something does, but there is no record that can be used, for this reason.
    Recovered(&'static str),
}

impl Began {
    /// Whether there is a record that a decision can be about.
    pub fn has_record(self) -> bool {
        matches!(self, Began::Recorded | Began::Unfinished)
    }
}

/// A run that came to its end.
pub struct Merged {
    /// The settings as they are now.
    pub value: Json,
    /// The repository's layer that wins.
    pub enforced: Json,
    /// They were replaced. (A mode that was corrected in its place is none.)
    pub written: bool,
    /// How many of the values that were there are others now, or gone (`settings::changed`).
    pub changed: usize,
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

/// Where a test looks into a run: when it waits, and before each thing that it writes, makes,
/// changes or removes, with the name of that file. A replacement (and a corrected mode) has its
/// stages; `None` is before anything that is done in another way.
pub trait Steps {
    fn pause(&self);
    fn at(&self, name: &str, stage: Option<Stage>);
    /// It has looked at everything that is asked before the lock, and takes that next.
    fn comes_to_the_lock(&self) {}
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
    let run = Run::begin(places, &file, is_adoption, steps);
    let run = run.map_err(|why| Failure::of(why, &file))?;
    run.attempts(answer, is_adoption).map_err(|why| {
        let (settings, copy) = run.became.take();
        // (They were put in the directory that this run has held.)
        let is_in_place = run.claude.as_ref().is_some_and(Folder::is_in_place);
        Failure {
            settings: match settings {
                Fate::Replaced if !is_in_place => Fate::Unknown,
                settings => settings,
            },
            copy: copy.map(Into::into),
            notes: run.told().into(),
            ..Failure::of(why, &file)
        }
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
    /// Windows: the settings are encrypted for their user on the disk, and so has to be what is
    /// kept of them.
    is_encrypted: Cell<bool>,
    /// What has become of the settings, and the copy of what they were.
    became: RefCell<(Fate, Option<PathBuf>)>,
    /// This run has put a pending step in a record which another program has changed since.
    is_left: Cell<bool>,
    notes: RefCell<Vec<String>>,
}

/// What a run goes on from.
struct Basis {
    began: Began,
    /// What the names of the copies begin with that are made of the settings (`keep`).
    kind: &'static str,
    salt: [u8; 16],
    /// What counts: worked out once, from the settings that were there then.
    entries: Entries,
    /// The record on the disk, as this run saw it or wrote it.
    record: Found,
    /// That one cannot be used, and was not kept yet.
    is_unusable: bool,
    /// This run has put a pending step on the disk.
    is_pending: bool,
    /// It has a decision to carry out, and has put a record without a step on the disk.
    is_decided: bool,
    is_recorded: bool,
}

/// What is made of the settings.
struct Plan {
    /// The decision that was given, if it is about this state.
    decided: Option<Decision>,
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
    /// The lock taken, the layers read and `~/.claude` opened: an ordinary run makes the directory
    /// when it is not there. All of it is looked at before that too: where a layer is invalid, or
    /// the home or the directory another account's (Unix: whoever owns the home can put another
    /// directory in its place), or the directory (or the home it would be in) or the state
    /// directory on a file system that `folder` does not know, nothing is made at all, the lock
    /// file neither. What counts is what is there under the lock: another `ws` may have merged
    /// newer layers while this one waited, and what the paths lead to may be something else.
    fn begin(
        places: &Places,
        file: &'a Path,
        is_adoption: bool,
        steps: &'a dyn Steps,
    ) -> Result<Run<'a>, Why> {
        let claude = places.home.join(".claude");
        let home = || {
            let home = places.home.canonicalize();
            Folder::open(&home.map_err(|error| said(&places.home, error))?)
        };
        settings::layers(&places.repo)?;
        #[cfg(unix)]
        super::folder::is_the_users(&places.home)?;
        if open(&claude)?.is_none() && cfg!(unix) {
            home()?;
        }
        #[cfg(unix)]
        super::folder::is_understood(&places.state)?;
        steps.comes_to_the_lock();
        let locked = lock::take(&places.state)?;
        #[cfg(unix)]
        super::folder::is_the_users(&places.home)?;
        #[cfg(unix)]
        super::folder::is_understood(locked.state())?;
        let mut run = Run {
            layers: settings::layers(&places.repo)?,
            locked,
            file,
            steps,
            claude: open(&claude)?,
            own: OnceCell::new(),
            is_encrypted: Cell::new(false),
            became: RefCell::default(),
            is_left: Cell::default(),
            notes: RefCell::default(),
        };
        if run.claude.is_none() && !is_adoption {
            run.ask(".claude")?;
            if cfg!(unix) {
                home()?;
            }
            match fs::make_private(&claude) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(said(&claude, error).into());
                }
                _ => run.claude = Some(Folder::open(&claude)?),
            }
        }
        Ok(run)
    }

    fn attempts(&self, answer: Option<&Answer>, is_adoption: bool) -> Result<Merged, Why> {
        let mut basis = None;
        let mut why = Why::Changing;
        for _ in 0..3 {
            match self.attempt(answer, is_adoption, &mut basis) {
                Ok(Some(merged)) => return Ok(merged),
                Ok(None) => {}
                Err(error) => {
                    why = error;
                    break;
                }
            }
        }
        // What was about to be done was not: the record says again what counted. (Where that
        // fails too, or a directory is another one, the next run sees it by the settings.)
        if self.became.borrow().0 == Fate::AsTheyWere {
            // (Of a run that had nothing to put in the settings.)
            let last = basis.as_ref();
            self.note_a_decision(last.is_some_and(|last| last.is_decided && last.is_recorded));
            let failed = match basis.as_mut().filter(|basis| basis.is_pending) {
                Some(basis) => {
                    let entries = basis.entries.clone();
                    match self.record(basis, &entries, None, &|_| true) {
                        Ok(true) => None,
                        Ok(false) => Some("it is not the one that this merge knows".to_owned()),
                        Err(why) => Some(why.text()),
                    }
                }
                // (It stays as that program has left it.)
                None => self
                    .has_a_step_left()
                    .then(|| "another program has changed it since".to_owned()),
            };
            if let Some(why) = failed {
                self.note(format!(
                    "the record of whose permission rule is whose may still say that the settings \
                     are about to be replaced: that may not have been taken back ({why})"
                ));
            }
        }
        Err(why)
    }

    /// Whether a step of this run's can still be in the record that another program has changed.
    fn has_a_step_left(&self) -> bool {
        let own = self.own.get().filter(|_| self.is_left.get());
        match own.map(|own| look(own, RECORD)) {
            Some(Ok(Found::File(seen))) => rules::read_record(&seen.bytes, self.file)
                .is_ok_and(|record| record.pending.is_some()),
            Some(Err(_)) => true,
            _ => false,
        }
    }

    /// `None`: something was not what it had been; start over.
    fn attempt(
        &self,
        answer: Option<&Answer>,
        is_adoption: bool,
        known: &mut Option<Basis>,
    ) -> Result<Option<Merged>, Why> {
        let Some((was, live)) = settings(self.claude.as_ref(), self.steps)? else {
            return Ok(None);
        };
        // (Before anything is kept: `enter` copies a record that a stopped run has left.)
        #[cfg(windows)]
        if was.is_encrypted() {
            self.is_encrypted.set(true);
            self.places_are_encrypted("it")?;
        }
        self.enter(is_adoption)?;
        let own = self.own.get();
        if let (Some(basis), Some(own)) = (&known, own)
            && look(own, RECORD)? != basis.record
        {
            self.is_left.set(self.is_left.get() || basis.is_pending);
            *known = None;
        }
        // (An adoption has written nothing yet, so it can work out what counts again.)
        let basis = match known {
            Some(basis) if !is_adoption => basis,
            _ => known.insert(basis(own, &self.layers.lists, self.file, &was)?),
        };
        let plan = plan(&self.layers, &live, basis, answer);
        basis.is_decided = plan.decided.is_some();
        match is_adoption {
            true => self.adopt(&was, live, basis, plan),
            false => self.merge(&was, live, basis, plan, answer.is_some()),
        }
    }

    /// Whether what is made in `ws`'s directories will be encrypted, so that a run that cannot
    /// keep anything makes nothing. A directory that is encrypted does nothing for one that was in
    /// it before. (That each file is, is seen of the file itself: `Folder::encrypted`.)
    #[cfg(windows)]
    fn places_are_encrypted(&self, what: &str) -> Result<(), Why> {
        let state = self.locked.state();
        let (own, copies) = (state.join(OWN), state.join(OWN).join(COPIES));
        let into = match own.symlink_metadata() {
            Err(error) if is_absent(&error) => state,
            _ => &own,
        };
        are_encrypted(what, &[into, &copies])
    }

    /// The same of the record, which can be encrypted when the settings are not: before anything
    /// is kept, of the new one and, where it `is_kept`, of a copy of this one.
    #[cfg(windows)]
    fn record_stays_encrypted(&self, record: &Found, is_kept: bool) -> Result<(), Why> {
        let own = self.locked.state().join(OWN);
        let places = [&own, &*own.join(COPIES)];
        match record.is_encrypted() {
            true => are_encrypted(
                "the record of whose permission rule is whose",
                &places[..1 + usize::from(is_kept)],
            ),
            false => Ok(()),
        }
    }

    /// Whether a file that was kept before can be relied on: one from before the settings were
    /// encrypted is in the clear, whatever its directory is now.
    fn will_do(&self, kept: &Seen) -> bool {
        kept.is_encrypted() || !self.is_encrypted.get()
    }

    fn merge(
        &self,
        was: &Found,
        live: Json,
        basis: &mut Basis,
        plan: Plan,
        is_asked: bool,
    ) -> Result<Option<Merged>, Why> {
        let (bytes, need) = needs(was, &live, &plan.value);
        let is_replaced = need == Need::File;
        // (Rules that were to go are gone once the settings are replaced, whatever the record
        // says.)
        let is_dropped = plan.decided == Some(Decision::Drop);
        // (Before the first copy. A new file is as its directory is, not as the old one was.)
        #[cfg(windows)]
        if is_replaced || basis.is_unusable {
            self.record_stays_encrypted(&basis.record, basis.is_unusable)?;
            if is_replaced {
                let will_be = are_encrypted("it", self.file.parent().as_slice());
                if was.is_encrypted() {
                    will_be?;
                } else if will_be.is_ok() {
                    self.is_encrypted.set(true);
                    self.places_are_encrypted("its directory")?;
                }
            }
        }
        let mut copy = None;
        if let Found::File(seen) = was {
            would_keep(seen, need)?;
            if is_replaced || !basis.kind.is_empty() {
                copy = self.keep_settings(basis.kind, was, seen)?;
                if copy.is_none() {
                    return Ok(None);
                }
            }
        }
        if let (true, Found::File(seen)) = (basis.is_unusable, &basis.record) {
            self.keep("record-", seen, &|_| true)?;
            basis.is_unusable = false;
        }
        let entries = plan.entries();
        // 1. What counts, with the step that is about to be made.
        if is_replaced {
            let step = Step {
                before: digest(was),
                after: Sha256::digest(&bytes).into(),
                entries: entries.clone(),
            };
            let counts = basis.entries.clone();
            if !self.record(basis, &counts, Some(step), &|_| self.are_still(was))? {
                return Ok(None);
            }
        }
        // 2. The settings.
        let new = is_replaced.then_some(&bytes[..]);
        if need != Need::Nothing {
            let is_written = self.write(was, new, basis, &copy).inspect_err(|_| {
                let may_be_there = self.became.borrow().0 != Fate::AsTheyWere;
                self.note_a_decision(is_dropped && may_be_there);
            });
            if !is_written? {
                return Ok(None);
            }
        }
        self.note_what_is_gone(was, &basis.entries);
        // 3. The record without the step. Where the settings were replaced, what fails from here
        // on leaves the step to the next run, which sees by them that it was carried out.
        let is_same = |_| match is_replaced {
            true => self.are_kept_as_they_are(),
            false => self.are_still(was),
        };
        let is_recorded = match self.record(basis, &entries, None, &is_same) {
            Ok(true) => true,
            Ok(false) if !is_replaced => return Ok(None),
            Err(why) if !is_replaced => return Err(why),
            Ok(false) => {
                self.note(
                    "the record of whose permission rule is whose is gone, or not the one that \
                     this merge wrote, or the settings were encrypted since, cannot be looked at \
                     or are no ordinary file. Nothing is done to that: what this merge did may \
                     not be in it, and then rules that you have decided to keep are asked about \
                     again"
                        .into(),
                );
                false
            }
            Err(why) => {
                // (Where the lock or a directory is lost, the next merge does not find the step.)
                self.ends(is_dropped || basis.is_decided && basis.is_recorded)?;
                let how = if basis.is_pending {
                    "was not"
                } else {
                    "may not be"
                };
                self.note(format!(
                    "the record of whose permission rule is whose {how} finished ({}): the next \
                     merge does that, if it finds it and the settings as they are now. If not, \
                     rules that you have decided to keep are asked about again",
                    why.text()
                ));
                true
            }
        };
        let changed = settings::changed(&live, Some(&plan.value));
        let value = if is_replaced { plan.value } else { live };
        let state = is_recorded.then(|| self.state(basis, &value, &entries));
        let question = self.asked(state.as_deref(), &plan.lists, &is_same);
        let is_carried_out = is_dropped || plan.decided.is_some() && is_recorded;
        self.ends(is_carried_out)?;
        Ok(Some(Merged {
            value,
            enforced: self.layers.enforced.clone(),
            written: is_replaced,
            changed,
            lists: plan.lists,
            state,
            applied: is_asked.then_some(is_carried_out),
            began: basis.began,
            copy,
            question,
            behind: false,
            notes: self.told(),
        }))
    }

    /// The record alone, and only if the decision is about what is there. Nothing here writes to
    /// the settings.
    fn adopt(
        &self,
        was: &Found,
        live: Json,
        basis: &mut Basis,
        plan: Plan,
    ) -> Result<Option<Merged>, Why> {
        let (mut state, mut copy) = (None, None);
        if let (true, Found::File(seen)) = (basis.began.has_record(), was) {
            if plan.decided.is_some() {
                #[cfg(windows)]
                self.record_stays_encrypted(&basis.record, true)?;
                copy = self.keep_settings("adoption-", was, seen)?;
                if copy.is_none() {
                    return Ok(None);
                }
                if let Found::File(record) = &basis.record {
                    self.keep("adoption-record-", record, &|_| true)?;
                }
                let entries = plan.entries();
                if !self.record(basis, &entries, None, &|_| self.are_still(was))? {
                    return Ok(None);
                }
                basis.entries = entries;
            }
            state = Some(self.state(basis, &live, &basis.entries));
        }
        let question = self.asked(state.as_deref(), &plan.lists, &|_| self.are_still(was));
        let next = self::plan(&self.layers, &live, basis, None);
        self.ends(copy.is_some())?;
        Ok(Some(Merged {
            behind: is_behind(was, &live, basis, &next, self.file),
            value: live,
            enforced: self.layers.enforced.clone(),
            written: false,
            changed: 0,
            applied: Some(copy.is_some()),
            lists: plan.lists,
            state,
            began: basis.began,
            copy,
            question,
            notes: self.told(),
        }))
    }

    /// The new settings put in their place, or without any the mode corrected. `false`: they, or
    /// the record, are not what this run saw. From here on `became` says what they are.
    fn write(
        &self,
        was: &Found,
        new: Option<&[u8]>,
        basis: &Basis,
        copy: &Option<PathBuf>,
    ) -> Result<bool, Why> {
        let claude = self.claude.as_ref();
        let claude = claude.expect("a run that writes has opened it");
        let is_known = |stage| match (&basis.record, self.own.get()) {
            // (Before the first byte: what is there now may be encrypted, and that be in the clear.)
            _ if stage == Stage::Made && !self.are_still(was) => false,
            (Found::File(seen), Some(own)) if stage == Stage::Looked => {
                own.still_leads_to(RECORD, &seen.known)
            }
            (record, Some(own)) => look(own, RECORD).is_ok_and(|now| now == *record),
            (_, None) => true,
        };
        let (known, error) = match self.put(claude, NAME, was, new, &is_known)? {
            Put::Done(known) => (known, None),
            Put::Unsure(known, error) => (known, Some(error)),
            Put::Changed | Put::Stopped(_) => return Ok(false),
        };
        // (`Done` is an answer after a look. What another program does after that look is done to
        // the settings of a run that has succeeded.)
        let is_there = claude.is_in_place();
        let is_it = |name: &String| claude.still_leads_to(name, &known);
        let fate = if is_there && (error.is_none() || is_it(&NAME.to_owned())) {
            if let Found::File(Seen { mode, .. }) = was
                && cfg!(unix)
                && *mode != MODE
            {
                let what = format!("its mode was {mode:04o}, and is {MODE:04o} now");
                self.note(said(self.file, what));
            }
            match new {
                Some(_) => Fate::Replaced,
                None => Fate::AsTheyWere,
            }
        } else if is_there && matches!(claude.look(NAME, MOST), Ok(Found::Nothing)) {
            let left = claude.left().into_iter().find(is_it);
            Fate::Gone(left.map(|name| claude.path().join(name).into()))
        } else {
            Fate::Unknown
        };
        self.became.replace((fate, copy.clone()));
        match error {
            _ if !is_there => Err(Why::DirectoryReplaced),
            Some(error) => Err(error.to_string().into()),
            None => Ok(true),
        }
    }

    /// Whether the settings are still that file, with that in it, and in the clear only if they
    /// were (or still nothing). (Their mode may be another by now.) This, or once they are
    /// replaced `are_kept_as_they_are`, is asked before anything new of them is written, so that
    /// nothing is kept in the clear from the moment that they are not. It is not asked for a copy
    /// of the record, nor when that is put back: they have what is in the clear already. What is
    /// open: that they are encrypted between this look and the step behind it, and what was in
    /// place by then, which stays as it is until a run writes it anew; a copy is not.
    fn are_still(&self, was: &Found) -> bool {
        let now = self.claude.as_ref().map(|claude| claude.look(NAME, MOST));
        match (was, now) {
            (Found::File(was), Some(Ok(Found::File(now)))) => {
                let is_same = now.known == was.known && now.bytes == was.bytes;
                is_same && now.is_encrypted() == was.is_encrypted()
            }
            (Found::Nothing, None | Some(Ok(Found::Nothing))) => true,
            _ => false,
        }
    }

    /// Whether what is there now, whoever wrote it, is encrypted only if what this run keeps is.
    /// (Windows. One that cannot be looked at may be, and so may what is no file to merge: that is
    /// not asked. Unix has nothing to ask.)
    fn are_kept_as_they_are(&self) -> bool {
        // (A scanner can have a file that was just put there.)
        let claude = self.claude.as_ref();
        let now = claude.map(|claude| claude.look_patiently(NAME, MOST));
        let is_plain =
            matches!(now, Some(Ok(now @ (Found::Nothing | Found::File(_)))) if !now.is_encrypted());
        cfg!(unix) || self.is_encrypted.get() || is_plain
    }

    /// The record as it is from now on. `false`: the one on the disk is not the one this run
    /// knows, or what `last` asks is not so.
    fn record(
        &self,
        basis: &mut Basis,
        entries: &Entries,
        pending: Option<Step>,
        last: &dyn Fn(Stage) -> bool,
    ) -> Result<bool, Why> {
        let is_pending = pending.is_some();
        let record = Record {
            salt: basis.salt,
            entries: entries.clone(),
            pending,
        };
        let bytes = rules::write_record(&record, self.file);
        let own = self.own()?;
        let may_not_last = |error| {
            let why = format!("it is written, but may not last: {error}");
            Why::Other(said(&own.path().join(RECORD), why))
        };
        if matches!(&basis.record, Found::File(seen) if seen.bytes == bytes && self.will_do(seen)) {
            // (Also a step that a stopped run has left, which is this one's. That one may have
            // ended before it was flushed, and the settings are not touched before that is done.)
            basis.is_pending = is_pending;
            return match own.flush() {
                Err(error) if is_pending => Err(may_not_last(error)),
                _ => Ok(true),
            };
        }
        let (known, error) = match self.put(own, RECORD, &basis.record, Some(&bytes), last)? {
            Put::Done(known) => (known, None),
            Put::Unsure(known, error) => (known, Some(error)),
            Put::Changed | Put::Stopped(_) => return Ok(false),
        };
        // (It is there, or may be: that a step in it may stay is told, also when this look fails.
        // What was not seen is not replaced, so such a step is not taken back. And the one from
        // before is not what this run goes by any more.)
        let had_a_step = mem::replace(&mut basis.is_pending, is_pending);
        basis.is_recorded = !is_pending;
        let unknown = Found::Other("is not one that this merge knows");
        let before = mem::replace(&mut basis.record, unknown);
        let now = look(own, RECORD).map_err(|why| match &error {
            None => format!("the record is written, but {why}"),
            Some(error) => format!("the record may have been written ({error}), but {why}"),
        })?;
        let is_ours =
            matches!(&now, Found::File(seen) if seen.known == known && seen.bytes == bytes);
        if is_ours {
            basis.record = now;
        } else if had_a_step && !is_pending && now == before {
            // (That step is not another program's, and it is still to be taken out.)
            (basis.record, basis.is_pending, basis.is_recorded) = (now, true, false);
            let why = "the one from before is still in its place";
            return Err(said(&own.path().join(RECORD), why).into());
        }
        // (Where it is not the new one, that did not get there, or did not stay: it is another
        // program's, the one from before, or none.)
        let error = error.filter(|_| is_ours);
        error.map_or(Ok(is_ours), |error| Err(may_not_last(error)))
    }

    /// `keep`, of the settings. `None`: they are not what this run saw any more, and there may be
    /// no copy; start over.
    fn keep_settings(&self, kind: &str, was: &Found, seen: &Seen) -> Result<Option<PathBuf>, Why> {
        match self.keep(kind, seen, &|_| self.are_still(was)) {
            Err(_) if !self.are_still(was) => Ok(None),
            kept => kept.map(Some),
        }
    }

    /// A private copy of a file, under a name that begins with `kind`: the newest of its kind, if
    /// that is one of these very bytes, or a new one. It is encrypted if the file is, or the
    /// settings are. An ordinary one (`""`) is one of `KEPT`: once it is there, the oldest beyond
    /// that go. A new one is not made when `last` says no, which is an error.
    fn keep(&self, kind: &str, file: &Seen, last: &dyn Fn(Stage) -> bool) -> Result<PathBuf, Why> {
        let own = self.own()?;
        self.ask(COPIES)?;
        let copies = Folder::open_private(&own.path().join(COPIES))?;
        let is_encrypted = file.is_encrypted() || self.is_encrypted.get();
        copies.encrypted.set(is_encrypted);
        let will_do =
            |kept: &Seen| kept.bytes == file.bytes && (kept.is_encrypted() || !is_encrypted);
        let mut names = names(&copies)?;
        names.retain(|name| is_copy(name, kind));
        if let Some(newest) = names.last() {
            self.ask(newest)?;
            let is_private = copies.narrow(newest).is_ok();
            let found = look(&copies, newest);
            if is_private && matches!(found, Ok(Found::File(kept)) if will_do(&kept)) {
                // (The run that made it may have ended before it had this done. Where it cannot be
                // done, it cannot for a new one either.)
                let path = copies.path().join(newest);
                copies.flush().map_err(|error| said(&path, error))?;
                return Ok(path);
            }
        }
        // (In UTC: a clock that is put back an hour would make the newest one the oldest.)
        let now = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        // (Half of the numbers are left to those that come behind this one.)
        let mut new = format!("{kind}{now}-{:08x}.json", owned::random() as u32 / 2);
        // (The newest is the last by its name, also in one second, and where the clock was put
        // back: this one then comes right behind the one that was the last.)
        if let Some(last) = names.last().filter(|last| **last >= new) {
            let (first, end) = last
                .trim_end_matches(".json")
                .rsplit_once('-')
                .unwrap_or_default();
            // (Behind the last number there is none. This one is then not the last by its name.)
            let end = u32::from_str_radix(end, 16).map(|end| end.checked_add(1));
            if let Ok(Some(end)) = end {
                new = format!("{first}-{end:08x}.json");
            }
        }
        let path = copies.path().join(&new);
        let put = self.put(&copies, &new, &Found::Nothing, Some(&file.bytes), last);
        self.note_what_stays(&copies);
        match put? {
            Put::Done(_) if copies.is_in_place() => {}
            Put::Unsure(_, error) => return Err(said(&path, error).into()),
            _ => return Err(said(&path, "another program was in the way of this copy").into()),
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

    /// The file with what is asked, or why it is not there. Nothing depends on it.
    fn asked(
        &self,
        state: Option<&str>,
        lists: &[List; 3],
        last: &dyn Fn(Stage) -> bool,
    ) -> Result<PathBuf, String> {
        match state {
            Some(state) => self.question(state, lists, last).map_err(Why::text),
            None => Err(
                "nothing was asked: a decision is about the settings and the record of \
                         them that a merge leaves, and there are no such two"
                    .into(),
            ),
        }
    }

    fn question(
        &self,
        state: &str,
        lists: &[List; 3],
        last: &dyn Fn(Stage) -> bool,
    ) -> Result<PathBuf, Why> {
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
        if matches!(&was, Found::File(seen) if seen.bytes == bytes && self.will_do(seen)) {
            return Ok(path);
        }
        match self.put(own, QUESTION, &was, Some(&bytes), last)? {
            Put::Done(_) => Ok(path),
            Put::Unsure(_, error) => Err(said(&path, error).into()),
            _ => Err(said(&path, "another program changed or shut it, or the settings").into()),
        }
    }

    /// `Folder::replace`, or without new bytes `set_mode`, under the lock, and only while `last`
    /// says yes and both directories are in their places. A `last` that says no is `Changed`.
    fn put(
        &self,
        folder: &Folder,
        name: &str,
        was: &Found,
        new: Option<&[u8]>,
        last: &dyn Fn(Stage) -> bool,
    ) -> Result<Put, Why> {
        // Why it was stopped here: `None` for a `last` that said no.
        let stopped = RefCell::new(None::<Option<Why>>);
        let mut first = |stage, _: &str| {
            self.steps.at(name, Some(stage));
            if stage == Stage::Placed {
                return Ok(());
            }
            let why = match self.have_their_places() {
                Ok(()) if last(stage) => return Ok(()),
                Ok(()) => None,
                Err(why) => Some(why),
            };
            stopped.replace(Some(why));
            Err(String::new())
        };
        let mut at = self.locked.guarding(&mut first);
        let answer = match new {
            Some(bytes) => folder.replace(name, was, bytes, MODE, &mut at),
            #[cfg(unix)]
            None => folder.set_mode(name, was, MODE, &mut at),
            #[cfg(windows)]
            None => unreachable!("no file has a mode here"),
        };
        if let Some(why) = stopped.take() {
            return why.map_or(Ok(Put::Changed), Err);
        }
        match answer.map_err(|error| said(&folder.path().join(name), error))? {
            Put::Stopped(why) => Err(why.into()),
            put => Ok(put),
        }
    }

    /// Before everything that is made, changed or removed in another way than by `put`.
    fn ask(&self, name: &str) -> Result<(), Why> {
        self.steps.at(name, None);
        self.holds()
    }

    /// Whether this run may go on writing.
    fn holds(&self) -> Result<(), Why> {
        self.have_their_places()?;
        Ok(self.locked.still()?)
    }

    /// The last look of a run, also of one that has written nothing. A decision that is carried
    /// out by then, or may be, is said to be: in the directories that this run has held.
    fn ends(&self, is_carried_out: bool) -> Result<(), Why> {
        let held = self.holds();
        held.inspect_err(|_| self.note_a_decision(is_carried_out))
    }

    /// Of a run that fails: that it has done what was decided, or may have, if that is so.
    fn note_a_decision(&self, is_carried_out: bool) {
        if is_carried_out {
            self.note(
                "what was decided about the permission rules had been carried out by then, or may \
                 have been: whether it holds goes by what is there now, which `ws claude-settings \
                 --compare` shows"
                    .into(),
            );
        }
    }

    /// Whether the settings' directory and the private one are where this run has opened them.
    fn have_their_places(&self) -> Result<(), Why> {
        if let Some(own) = self.own.get().filter(|own| !own.is_in_place()) {
            let why = "this path does not lead to the directory that it led to";
            return Err(said(own.path(), why).into());
        }
        match &self.claude {
            Some(claude) if !claude.is_in_place() => Err(Why::DirectoryReplaced),
            _ => Ok(()),
        }
    }

    /// `ws`'s private directory, which is made when it is not there.
    fn own(&self) -> Result<&Folder, Why> {
        if self.own.get().is_none() {
            self.ask(OWN)?;
            let own = Folder::open_private(&self.locked.state().join(OWN))?;
            let _ = self.own.set(own);
        }
        let own = self.own.get().expect("it was opened right above");
        own.encrypted.set(self.is_encrypted.get());
        Ok(own)
    }

    /// The private directory opened, if it is there: the record in it made private, and what
    /// stopped runs left beside a file of ours removed. Without a record that can be used one of
    /// those may be the only good one, also one that this run could not put in its place: it is
    /// kept, because the next run finds the record of this one and removes it. Nothing goes by it.
    /// (An adoption writes none.)
    fn enter(&self, is_adoption: bool) -> Result<(), Why> {
        if self.own.get().is_none() && open(&self.locked.state().join(OWN))?.is_none() {
            return Ok(());
        }
        let own = self.own()?;
        self.ask(RECORD)?;
        let narrowed = own.narrow(RECORD);
        narrowed.map_err(|error| said(&own.path().join(RECORD), error))?;
        let names = names(own)?;
        let is_usable = matches!(look(own, RECORD)?, Found::File(seen)
            if rules::read_record(&seen.bytes, self.file).is_ok());
        for file in [RECORD, QUESTION] {
            let is_there = match file {
                RECORD => is_usable,
                _ => names.iter().any(|name| name == file),
            };
            for name in names.iter().filter(|name| is_left(name, file)) {
                if !is_there {
                    if file == RECORD && !is_adoption {
                        let left = look(own, name)?;
                        #[cfg(windows)]
                        self.record_stays_encrypted(&left, true)?;
                        if let Found::File(seen) = &left {
                            let copy = self.keep("record-", seen, &|_| true)?;
                            self.note(format!(
                                "a run that was stopped left a record of whose permission rule is \
                                 whose. ws does not go by it; a copy of it is {}",
                                copy.display()
                            ));
                        }
                    }
                    continue;
                }
                self.ask(name)?;
                if let Err(error) = own.remove(name) {
                    self.note(said(&own.path().join(name), error));
                }
            }
        }
        Ok(())
    }

    /// That the settings were gone, if they were and some had been merged before; and each file
    /// that was to become them and never did.
    fn note_what_is_gone(&self, was: &Found, entries: &Entries) {
        let file = self.file.display();
        let is_known = entries.iter().any(|entry| !entry.seen.is_empty());
        if *was == Found::Nothing && is_known {
            self.note(format!(
                "{file} was gone, and is made anew: it has only what the repository gives it"
            ));
        }
        let names = self.claude.as_ref().map_or(Ok(Vec::new()), names);
        let names = names.unwrap_or_else(|why| {
            let what = "whether a stopped merge has left a file there is not known";
            self.note(format!("{why}: {what}"));
            Vec::new()
        });
        for name in names {
            if is_left(&name, NAME) {
                let left = self.file.with_file_name(name);
                let what = "a merge that was stopped left this file: your settings may be in it. \
                            Nothing reads it, and it can go once they are complete without it";
                self.note(said(&left, what));
            }
        }
    }

    /// What the next decision has to name.
    fn state(&self, basis: &Basis, value: &Json, entries: &Entries) -> String {
        let permissions = value.get("permissions");
        rules::state(&basis.salt, &self.layers.lists, permissions, entries)
    }

    /// (Once, also if every attempt meets the same.)
    fn note(&self, note: String) {
        let mut notes = self.notes.borrow_mut();
        notes.retain(|known| *known != note);
        notes.push(note);
    }

    /// The temporary files that could not be removed, or that may be the only whole one.
    fn note_what_stays(&self, folder: &Folder) {
        for name in folder.left() {
            let why = "this file may have what the merge was to write, and was not removed";
            self.note(said(&folder.path().join(name), why));
        }
    }

    /// Everything that was noted.
    fn told(&self) -> Vec<String> {
        for folder in self.claude.iter().chain(self.own.get()) {
            self.note_what_stays(folder);
        }
        self.notes.take()
    }
}

/// The directory, if anything has its name.
fn open(path: &Path) -> Result<Option<Folder>, String> {
    match path.symlink_metadata() {
        Err(error) if is_nowhere(&error) => Ok(None),
        _ => Folder::open(path).map(Some),
    }
}

/// Nothing has the path, or not even the directory that it would be in is there, which Windows
/// tells apart (3). That a network is not there is another matter.
fn is_nowhere(error: &io::Error) -> bool {
    is_absent(error) || cfg!(windows) && error.raw_os_error() == Some(3)
}

/// An error if one of these directories is there, and what is made of the file `what`, which is
/// encrypted, would not be encrypted in it.
#[cfg(windows)]
fn are_encrypted(what: &str, places: &[&Path]) -> Result<(), Why> {
    match places.iter().find(|path| is_plain(path)) {
        None => Ok(()),
        Some(into) => Err(format!(
            "{what} is encrypted on the disk, and what is made of it in {} would not be, or that \
             cannot be told. `cipher /c` shows it of both; what is to change is yours to decide",
            into.display()
        )
        .into()),
    }
}

/// Whether there is something at the path that is not encrypted for its user on the disk, or
/// cannot be asked.
#[cfg(windows)]
fn is_plain(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const ENCRYPTED: u32 = 0x4000;
    match path.symlink_metadata() {
        Ok(meta) => meta.file_attributes() & ENCRYPTED == 0,
        Err(error) => !is_nowhere(&error),
    }
}

fn look(folder: &Folder, name: &str) -> Result<Found, String> {
    let found = folder.look_patiently(name, MOST);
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

/// `<kind>20261223-182100-0123abcd.json`: when it was made (UTC), and a random end.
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
fn settings(claude: Option<&Folder>, steps: &dyn Steps) -> Result<Option<(Found, Json)>, Why> {
    let look = || match claude {
        None => Ok(Found::Nothing),
        Some(claude) => claude.look_patiently(NAME, MOST).map_err(|error| {
            // (What `ws` itself refuses says why.)
            let reason = match error.raw_os_error() {
                None => "",
                Some(_) => {
                    ". Its owner, its access rules or, on Windows, another program that holds it \
                     can be the reason"
                }
            };
            format!("it cannot be read: {error}{reason}")
        }),
    };
    let first = look()?;
    let value = match &first {
        Found::Nothing => Ok(Json::Object(Vec::new())),
        Found::File(seen) if cfg!(windows) && seen.read_only => {
            return Err("it is read-only".to_owned().into());
        }
        Found::File(seen) => value(&seen.bytes),
        Found::Link => return Err(Why::Link),
        Found::Other(SOMEONE_ELSES) => return Err(Why::SomeoneElses),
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
    let read = match &record {
        Found::Nothing => Err("missing"),
        Found::File(seen) => rules::read_record(&seen.bytes, file),
        _ => Err("damaged"),
    };
    let is_unusable = read.is_err();
    let (began, kind, salt, entries) = match read {
        Ok(read) => {
            let now = digest(settings);
            let entries = read.entries_for(now);
            // (A run that comes to its end has seen what the repository lists, or where that is
            // nothing has settled each list.)
            let is_unseen = |entries: &Entries| {
                let is_open = |(rules, entry): (&Option<Vec<_>>, &Entry)| {
                    !entry.settled && rules.as_ref().is_some_and(|rules| !rules.is_empty())
                };
                entries.iter().all(|entry| entry.seen.is_empty())
                    && repo.iter().zip(entries).any(is_open)
            };
            let began = match is_unseen(&read.entries) {
                true => Began::Unfinished,
                false => Began::Recorded,
            };
            // (Without that these are still settings that no run has replaced.)
            let done = read.pending.filter(|step| now == Some(step.after));
            let done = done.map_or(read.entries, |step| step.entries);
            let kind = if is_unseen(&done) { "first-" } else { "" };
            (began, kind, read.salt, entries)
        }
        Err(why) => {
            let is_trace = own.is_some();
            let (began, kind) = match is_trace {
                true => (Began::Recovered(why), "recovery-"),
                false => (Began::First, "first-"),
            };
            let mut salt = [0; 16];
            for half in salt.chunks_mut(8) {
                half.copy_from_slice(&owned::random().to_le_bytes());
            }
            (began, kind, salt, rules::begin(repo, is_trace))
        }
    };
    Ok(Basis {
        began,
        kind,
        salt,
        entries,
        record,
        is_unusable,
        is_pending: false,
        is_decided: false,
        is_recorded: false,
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
    let settled = |decision| -> [List; 3] {
        std::array::from_fn(|n| {
            let named = layers.lists[n].as_deref();
            rules::settle(named, there[n], &basis.entries[n], decision)
        })
    };
    // (Where no rule waits there is none to keep or to drop: nothing is decided then.)
    let is_open = |list: &List| matches!(list.waits, Some(Unclear::Rules(_)));
    let decision = decision
        .filter(|decision| *decision == Decision::Adopt || settled(None).iter().any(is_open));
    let lists = settled(decision);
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
        decided: decision,
        state,
        lists,
        value,
    }
}

impl Plan {
    /// What the record is to say of the lists.
    fn entries(&self) -> Entries {
        self.lists.each_ref().map(|list| list.entry.clone())
    }
}

/// Whether an ordinary run has something to do: to the settings, or to the record alone.
fn is_behind(was: &Found, live: &Json, basis: &Basis, plan: &Plan, file: &Path) -> bool {
    let record = Record {
        salt: basis.salt,
        entries: plan.entries(),
        pending: None,
    };
    let record = rules::write_record(&record, file);
    let is_recorded = matches!(&basis.record, Found::File(seen) if seen.bytes == record);
    needs(was, live, &plan.value).1 != Need::Nothing || !is_recorded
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

/// An error if the file has something beside its content that would be lost by that.
fn would_keep(seen: &Seen, need: Need) -> Result<(), Why> {
    // (A mode takes nothing from an attribute, but from an entry for somebody by name.)
    let is_lost = |extra: &Extra| match need {
        Need::Nothing => false,
        Need::Mode => *extra == Extra::AccessList,
        Need::File => true,
    };
    let lost = seen.extra.filter(is_lost);
    lost.map_or(Ok(()), |extra| Err(Why::Extra(extra)))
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
    /// Why it would refuse to do that. (An adoption loses nothing, and needs the state.)
    pub refused: Option<Failure>,
    /// The file with what is asked, and whether it is there and about this state.
    pub question: PathBuf,
    pub is_current: bool,
}

/// Reads, and makes and changes nothing: the lock is not even looked at.
pub fn compare(places: &Places) -> Result<Compared, Failure> {
    compare_with(places, &Nobody)
}

pub fn compare_with(places: &Places, steps: &dyn Steps) -> Result<Compared, Failure> {
    let file = places.home.join(".claude").join(NAME);
    let failed = |why| Failure {
        is_comparison: true,
        ..Failure::of(why, &file)
    };
    let compared = || {
        let layers = settings::layers(&places.repo)?;
        #[cfg(unix)]
        super::folder::is_the_users(&places.home)?;
        let claude = open(&places.home.join(".claude"))?;
        let mut found = None;
        for _ in 0..3 {
            if found.is_none() {
                found = settings(claude.as_ref(), steps)?;
            }
        }
        let (was, live) = found.ok_or(Why::Changing)?;
        let path = places.state.join(OWN);
        let own = open(&path)?;
        let basis = basis(own.as_ref(), &layers.lists, &file, &was)?;
        // (No merge can use or replace such a record.)
        if let (Some(own), Found::Link | Found::Other(_)) = (&own, &basis.record) {
            return Err(own.not_ordinary(RECORD, &basis.record).to_string().into());
        }
        let plan = plan(&layers, &live, &basis, None);
        let refused = match &was {
            Found::File(seen) => would_keep(seen, needs(&was, &live, &plan.value).1).err(),
            _ => None,
        };
        let asked = own.and_then(|own| own.look(QUESTION, MOST).ok());
        let asked = match &asked {
            Some(Found::File(seen)) => value(&seen.bytes).ok(),
            _ => None,
        };
        let asked = asked.as_ref().and_then(|asked| asked.get("state"));
        Ok(Compared {
            is_current: asked.and_then(Json::as_str) == Some(&plan.state),
            behind: is_behind(&was, &live, &basis, &plan, &file),
            refused: refused.map(failed),
            state: basis.began.has_record().then_some(plan.state),
            began: basis.began,
            repo: layers.lists,
            live,
            lists: plan.lists,
            question: path.join(QUESTION),
        })
    };
    compared().map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only that nothing has the name says that nothing is there. A place that is shut or in use,
    /// a file system that fails and a network that is not found (which std calls the same) do not.
    #[test]
    fn what_cannot_be_reached_is_not_nowhere() {
        let is = |code| is_nowhere(&io::Error::from_raw_os_error(code));
        assert!(is(2));
        assert_eq!(is(3), cfg!(windows));
        // (Of Windows: no access, in use, no network path, no network name.)
        for code in [5, 32, 53, 67] {
            assert!(!is(code), "{code}");
        }
        #[cfg(unix)]
        for code in [libc::EACCES, libc::ENOTDIR, libc::ELOOP, libc::ESTALE] {
            assert!(!is(code), "{code}");
        }
    }

    /// (No test can make a file on Unix that is another account's, so the folder is told that the
    /// user is somebody else. On Windows CI's tests make one: `provision_transaction`.)
    #[cfg(unix)]
    #[test]
    fn a_file_of_another_account_is_left() {
        let scratch = owned::OwnedDir::make("ws-merge-owner-").unwrap();
        let path = scratch.path().join(NAME);
        std::fs::write(&path, "{\"privatenote\": 1}").unwrap();
        let folder = Folder::open(scratch.path()).unwrap_or_else(|why| panic!("{why}"));
        assert!(settings(Some(&folder), &Nobody).is_ok());
        let folder = folder.of_another_user();
        let Err(why) = settings(Some(&folder), &Nobody) else {
            panic!("it was read");
        };
        assert!(matches!(why, Why::SomeoneElses));
        let said = Failure::of(why, &path).to_string();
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
