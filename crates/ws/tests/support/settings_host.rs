//! A host of the test's own for a merge of the Claude settings (`provision::transaction`): a
//! checkout with two layers, a home and a state directory, all in one scratch directory. It starts
//! nothing, and reads and writes nothing outside that.
//!
//! Every rule and value here is made up and holds the word `PRIVATE`. `Host::run_with` looks for
//! it in all the text a run gives, in every case: its failure, its notes, and why there is no
//! question file.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use ws::core::json::{self, Json};
use ws::core::owned::{self, OwnedDir};
use ws::provision::folder::Stage;
use ws::provision::lock;
use ws::provision::rules::{self, Decision, Record, Rule};
use ws::provision::transaction::{Answer, Failure, Merged, Places, Steps, compare, run_with};

/// (The same word as in `metadata.rs`, for a test that has both.)
pub const PRIVATE: &str = "privatenote";
/// What a case does to its host.
pub type Does = fn(&Host);
pub const NAME: &str = "settings.json";
pub const RECORD: &str = "permissions.json";
pub const QUESTION: &str = "question.json";
pub const COPIES: &str = "copies";
/// The guard hook of the repository's layer here, as the real one has it.
pub const GUARD: &str =
    r#"{"hooks":[{"type":"command","command":"\"$HOME/.claude/hooks/guard.sh\""}]}"#;

/// Nobody else about, and no waiting.
pub struct Alone;

impl Steps for Alone {
    fn pause(&self) {}
    fn at(&self, _: &str, _: Option<Stage>) {}
}

/// Another program, which is called at each step of a run with the name of the file that the step
/// is about (and its stage, if it is a replacement's), and at each pause with `PAUSE`.
pub struct Other<F>(RefCell<F>);

pub const PAUSE: &str = "(a pause)";

pub fn other<F: FnMut(&str, Option<Stage>)>(does: F) -> Other<F> {
    Other(RefCell::new(does))
}

impl<F: FnMut(&str, Option<Stage>)> Steps for Other<F> {
    fn pause(&self) {
        self.at(PAUSE, None);
    }

    fn at(&self, name: &str, stage: Option<Stage>) {
        (self.0.borrow_mut())(name, stage);
    }
}

/// A letter for a rule, and the rule for the letter.
pub fn rule(letter: char) -> String {
    format!("{letter}-{PRIVATE}")
}

/// `["A-…","B-…"]` for "AB".
pub fn list(letters: &str) -> String {
    let rules = letters.chars().map(|letter| Json::text(rule(letter)));
    json::write_compact(&Json::Array(rules.collect())).unwrap()
}

pub fn letters<'a>(rules: impl IntoIterator<Item = &'a Rule>) -> String {
    let first = |rule: &Rule| rule.text().chars().next().unwrap();
    rules.into_iter().map(first).collect()
}

/// Another `ws` that has the lock until this is dropped: a thread of its own, because a second
/// lock in the same thread is a mistake at which a debug build stops.
pub struct Holder(Option<(Sender<()>, JoinHandle<()>)>);

impl Holder {
    pub fn new(state: &Path) -> Holder {
        let state = state.to_owned();
        let (taken, is_taken) = channel();
        let (done, is_done) = channel();
        let thread = std::thread::spawn(move || {
            let lock = lock::take(&state).unwrap_or_else(|why| panic!("{why}"));
            taken.send(()).unwrap();
            let _ = is_done.recv();
            drop(lock);
        });
        is_taken.recv().expect("it did not get the lock");
        Holder(Some((done, thread)))
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let (done, thread) = self.0.take().unwrap();
        drop(done);
        let _ = thread.join();
    }
}

pub struct Host {
    root: Option<OwnedDir>,
    pub places: Places,
}

impl Drop for Host {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let left = self.root.take().unwrap().remove();
            assert!(left.complete(), "{left:?}");
        }
    }
}

impl Host {
    /// One whose repository lists A and B, whose home has nothing in it, and which has no state
    /// directory.
    pub fn new() -> Host {
        let root = OwnedDir::make("ws-merge-test-").unwrap();
        let at = |name| root.path().join(name);
        let places = Places {
            repo: at("repo"),
            home: at("home"),
            state: at("state"),
        };
        std::fs::create_dir_all(places.repo.join("dotfiles/claude")).unwrap();
        std::fs::create_dir(&places.home).unwrap();
        let host = Host {
            root: Some(root),
            places,
        };
        host.layer("seed", &format!(r#"{{"model":"seed {PRIVATE}"}}"#));
        host.repository("AB");
        host
    }

    /// One that was merged: a person had A, `ws` has added B and the rest of the layers, and the
    /// person has added X since. Nothing waits, and there is nothing to do.
    pub fn merged() -> Host {
        let host = Host::new();
        host.person("A");
        host.run();
        host.allow("ABX");
        assert!(!host.run().written);
        host
    }

    /// The person's settings with another list of rules to allow, all else as it is.
    pub fn allow(&self, letters: &str) {
        self.allows(letters, false);
    }

    /// The same, if it `is_in_place` by a program that writes into the file that is there.
    pub fn allows(&self, letters: &str, is_in_place: bool) {
        let mut value = self.value();
        let mut permissions = value.get("permissions").unwrap().clone();
        permissions.set("allow", json::read(&list(letters)).unwrap());
        value.set("permissions", permissions);
        let text = json::write_kept(&value, 2);
        match is_in_place {
            true => std::fs::write(self.settings(), text).unwrap(),
            false => self.write(text),
        }
    }

    /// What is in the scratch directory.
    pub fn at(&self, name: &str) -> PathBuf {
        self.root.as_ref().unwrap().path().join(name)
    }

    pub fn layer(&self, which: &str, text: &str) {
        let name = format!("dotfiles/claude/settings.{which}.json");
        std::fs::write(self.places.repo.join(name), text).unwrap();
    }

    /// The enforced layer: a theme, the guard hook, and these rules to allow.
    pub fn repository(&self, allow: &str) {
        self.enforced(&format!(r#"{{"allow":{}}}"#, list(allow)));
    }

    /// The enforced layer with this `permissions`.
    pub fn enforced(&self, permissions: &str) {
        self.layer(
            "enforced",
            &format!(
                r#"{{"theme":"ours {PRIVATE}","hooks":{{"PreToolUse":[{GUARD}]}},"permissions":{permissions}}}"#
            ),
        );
    }

    pub fn claude(&self) -> PathBuf {
        self.places.home.join(".claude")
    }

    pub fn settings(&self) -> PathBuf {
        self.claude().join(NAME)
    }

    /// In `ws`'s private directory.
    pub fn own(&self, name: &str) -> PathBuf {
        self.places.state.join("claude-settings").join(name)
    }

    pub fn lock(&self) -> PathBuf {
        self.places.state.join("claude-settings.lock")
    }

    /// The settings of a person: a theme and a variable of their own, and these rules to allow.
    pub fn person(&self, allow: &str) {
        self.write(format!(
            r#"{{"env":{{"MINE":"{PRIVATE}"}},"theme":"mine {PRIVATE}","permissions":{{"allow":{}}}}}"#,
            list(allow)
        ));
    }

    /// Written as a careful program does: a new file, private, moved into the place.
    pub fn write(&self, text: impl AsRef<[u8]>) {
        let claude = self.claude();
        let _ = std::fs::create_dir(&claude);
        let aside = self.places.home.join("aside");
        std::fs::write(&aside, text).unwrap();
        private(&aside);
        std::fs::rename(aside, self.settings()).unwrap();
    }

    /// One text in the settings put for another that is there once.
    pub fn edit(&self, old: &str, new: &str) {
        let text = self.text();
        assert_eq!(text.matches(old).count(), 1, "{old} in {text}");
        self.write(text.replace(old, new));
    }

    pub fn text(&self) -> String {
        std::fs::read_to_string(self.settings()).unwrap()
    }

    pub fn value(&self) -> Json {
        json::read(&self.text()).unwrap()
    }

    /// The value at a path of names in the settings, as text; empty where there is none.
    pub fn said(&self, path: &str) -> String {
        let value = self.value();
        let found = path
            .split('.')
            .try_fold(&value, |value, name| value.get(name));
        found.map_or(String::new(), |found| json::write_compact(found).unwrap())
    }

    /// Whether the guard hook, and no other, runs before a tool.
    pub fn is_guarded(&self) -> bool {
        let value = self.value();
        let hooks = value.get("hooks").and_then(|hooks| hooks.get("PreToolUse"));
        let guard = json::read(&format!("[{GUARD}]")).unwrap();
        hooks.is_some_and(|hooks| hooks.same(&guard))
    }

    /// The letters of the rules that are allowed.
    pub fn allowed(&self) -> String {
        let value = self.value();
        let Some(Json::Array(rules)) = value.get("permissions").and_then(|p| p.get("allow")) else {
            return String::new();
        };
        rules
            .iter()
            .map(|rule| rule.as_str().unwrap().chars().next().unwrap())
            .collect()
    }

    pub fn record(&self) -> Record {
        let bytes = std::fs::read(self.own(RECORD)).unwrap();
        rules::read_record(&bytes, &self.settings()).unwrap_or_else(|why| panic!("{why}"))
    }

    /// Of the list to allow: what is ours, and what was seen, in letters.
    pub fn entry(&self) -> (String, String) {
        let entry = &self.record().entries[0];
        (letters(&entry.ours), letters(&entry.seen))
    }

    /// The names of the copies that begin so, in their order; those of the ordinary kind for "".
    pub fn copies(&self, kind: &str) -> Vec<String> {
        let Ok(names) = std::fs::read_dir(self.own(COPIES)) else {
            return Vec::new();
        };
        let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let of_kind = |name: &String| {
            name.strip_prefix(kind)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        };
        let mut names: Vec<String> = names.filter(of_kind).collect();
        names.sort();
        names
    }

    pub fn copy(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.own(COPIES).join(name)).unwrap()
    }

    pub fn run_with(
        &self,
        answer: Option<(Decision, &str)>,
        steps: &dyn Steps,
    ) -> Result<Merged, Failure> {
        let answer = answer.map(|(decision, state)| Answer {
            decision,
            state: state.to_owned(),
        });
        let ended = run_with(&self.places, answer.as_ref(), steps);
        let said = match &ended {
            Err(failure) => format!("{failure}\n{}", failure.notes.join("\n")),
            Ok(merged) => {
                let question = merged.question.as_ref().err().cloned();
                let said = merged.notes.iter().cloned().chain(question);
                said.collect::<Vec<_>>().join("\n")
            }
        };
        assert!(!said.contains(PRIVATE), "a value is told: {said}");
        ended
    }

    /// A merge with nobody else about. What it says that the settings are is what is there, and
    /// the next one has nothing to do, by its own word and by that of a comparison.
    pub fn run(&self) -> Merged {
        let ended = self.run_with(None, &Alone);
        let merged = ended.unwrap_or_else(|why| panic!("{why}"));
        assert!(merged.value.same(&self.value()));
        let compared = compare(&self.places).unwrap_or_else(|why| panic!("{why}"));
        assert!(compared.live.same(&merged.value));
        assert!(!merged.behind && !compared.behind);
        merged
    }

    pub fn decide(&self, decision: Decision, state: &str) -> Merged {
        let ended = self.run_with(Some((decision, state)), &Alone);
        let merged = ended.unwrap_or_else(|why| panic!("{why}"));
        if self.settings().exists() {
            assert!(merged.value.same(&self.value()));
        }
        merged
    }

    pub fn refused(&self) -> Failure {
        self.run_with(None, &Alone).err().expect("it was merged")
    }

    /// A run that ends where the file reaches the stage for the `nth` time, as one that is
    /// killed there: nothing that it would do later is done. (Its temporary file goes, and its
    /// lock.)
    pub fn stops(
        &self,
        answer: Option<(Decision, &str)>,
        (file, stage, nth): (&str, Option<Stage>, usize),
    ) {
        struct Stopped;
        let mut met = 0;
        let steps = other(|name, now| {
            met += usize::from(name == file && now == stage);
            if met == nth {
                resume_unwind(Box::new(Stopped));
            }
        });
        let ended = catch_unwind(AssertUnwindSafe(|| self.run_with(answer, &steps)));
        match ended {
            Err(why) if why.is::<Stopped>() => {}
            Err(why) => resume_unwind(why),
            Ok(_) => panic!("{file} did not come to {stage:?} {nth} times"),
        }
    }

    /// Everything there is on this host but the lock, and the directory it is in: kinds, modes,
    /// identities, bytes and times (on Unix also when anything of a file was last changed).
    pub fn tree(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        see(self.root.as_ref().unwrap().path(), &mut found);
        for name in [self.lock(), self.places.state.clone()] {
            found.remove(name.to_str().unwrap());
        }
        found
    }
}

/// Whether two paths lead to the same thing. (CI's temporary directory has a short name on
/// Windows, `RUNNER~1`, which a path that `ws` has resolved spells out.)
pub fn is_same(one: &Path, other: &Path) -> bool {
    owned::identity(one).unwrap() == owned::identity(other).unwrap()
}

/// What the times come after, in what `see` says of a file.
pub const TIMES: &str = " times ";

/// Everything below a directory, no link followed.
pub fn see(directory: &Path, found: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let meta = std::fs::symlink_metadata(&path).unwrap();
        let what = if meta.is_file() {
            format!(
                "{:?}",
                String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default())
            )
        } else if meta.is_symlink() {
            format!("to {:?}", std::fs::read_link(&path).unwrap())
        } else if meta.is_dir() {
            "a directory".to_owned()
        } else {
            String::new()
        };
        #[cfg(unix)]
        let changed = {
            use std::os::unix::fs::MetadataExt;
            (meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(windows)]
        let changed = ();
        let said = format!(
            "{what} {:?} {:?} {:?}{TIMES}{:?} {changed:?}",
            meta.file_type(),
            meta.permissions(),
            owned::identity(&path).ok(),
            meta.modified().unwrap(),
        );
        found.insert(path.to_str().unwrap().to_owned(), said);
        if meta.is_dir() {
            see(&path, found);
        }
    }
}

#[cfg(unix)]
pub fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::symlink_metadata(path).unwrap();
    meta.permissions().mode() & 0o7777
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn private(path: &Path) {
    #[cfg(unix)]
    set_mode(path, 0o600);
    #[cfg(windows)]
    let _ = path;
}

/// Whether nothing is shut to whoever runs the tests.
#[cfg(unix)]
pub fn is_root() -> bool {
    // SAFETY: `geteuid` cannot fail.
    let is_root = unsafe { libc::geteuid() == 0 };
    if is_root {
        // (No mode keeps root out. CI and the hosts run the tests as an ordinary user.)
        eprintln!("as root this test does not show all that it is for");
    }
    is_root
}
