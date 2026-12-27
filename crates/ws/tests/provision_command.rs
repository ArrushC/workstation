//! Phase 3, stage 3.1a (S5): `ws claude-settings` as a person or a task starts it: its words, its
//! exit status, and what it says (the design's 4.2, 6.2, 6.5 to 6.7). Each time the built program,
//! in a closed world of its own (`World::provisioning`).
//!
//! What is asked of its words is what the design asks: a number, a name, a state, a path, a
//! command that works as it is printed. Not its sentences.
//!
//! Every start goes through `Here::start`, which holds three things of all of them: nothing that
//! is said has a rule or a value of the settings in it, no program is started, and a status of 0
//! promises nothing of the hooks. (Three do not: one beside a file that nobody may read, which
//! asks for the same itself, and those with an output or an error stream of their own.)

#[path = "support/metadata.rs"]
mod metadata;
#[path = "support/settings_host.rs"]
mod settings_host;
#[path = "support/worlds.rs"]
mod worlds;

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;

use settings_host::{GUARD, PRIVATE, letters, list, other, see};
use worlds::{ROOT, Seen, World};
use ws::core::json::{self, Json};
use ws::provision::folder::Stage;
use ws::provision::rules::{self, Decision};
use ws::provision::transaction::{Answer, Places, compare, run_with};

/// The part of the README that says what to look at after an old file came back.
const HEADING: &str = "After restoring settings";

struct Here {
    world: World,
}

impl Here {
    /// A repository that lists A and B, with one guard hook, whose file is there; no settings.
    fn new(case: &str) -> Here {
        let world = World::provisioning(case, "s5", &|_| {});
        // (What a program for this could think of starting. Without a stand-in a failed start
        // would leave no trace.)
        for name in ["git", "claude", "jq", "sh", "bash", "pwsh", "powershell"] {
            world.stand_in(name);
        }
        let here = Here { world };
        here.layer("seed", &format!(r#"{{"model":"seed {PRIVATE}"}}"#));
        here.repository("AB");
        here.guard(0o755);
        here
    }

    /// One that was merged before: a person had A, and the rest came from the repository.
    fn merged(case: &str) -> Here {
        let here = Here::new(case);
        here.person("A");
        here.is(0, &[]);
        here
    }

    /// One in which X waits: the person had it first, the repository has listed it since, and has
    /// dropped it again. And its state.
    fn asked(case: &str) -> (Here, String) {
        let here = Here::merged(case);
        here.allow("ABX");
        here.repository("ABX");
        here.is(0, &[]);
        here.repository("AB");
        let said = here.is(4, &[]);
        let state = state_in(&said);
        (here, state)
    }

    fn write(&self, path: &str, text: &str) {
        self.world.write(path, text);
    }

    fn layer(&self, which: &str, text: &str) {
        self.write(
            &format!("home/.config/mise/dotfiles/claude/settings.{which}.json"),
            text,
        );
    }

    fn repository(&self, allow: &str) {
        self.enforced(&format!(r#"{{"allow":{}}}"#, list(allow)));
    }

    fn enforced(&self, permissions: &str) {
        self.layer(
            "enforced",
            &format!(
                r#"{{"theme":"ours {PRIVATE}","hooks":{{"PreToolUse":[{GUARD}]}},"permissions":{permissions}}}"#
            ),
        );
    }

    /// The hook's file, with this mode.
    fn guard(&self, mode: u32) {
        self.hook_file("guard.sh", mode);
    }

    fn hook_file(&self, name: &str, mode: u32) {
        let path = format!(".claude/hooks/{name}");
        self.write(&format!("home/{path}"), "#!/bin/sh\nexit 0\n");
        #[cfg(unix)]
        settings_host::set_mode(&self.home(&path), mode);
        #[cfg(windows)]
        let _ = mode;
    }

    /// The state that a comparison names.
    #[track_caller]
    fn compared(&self) -> String {
        let said = self.is(0, &["--compare"]);
        digits(&said).unwrap_or_else(|| panic!("no state: {said}"))
    }

    /// A run with this answer, that is not about what is there, tells something that the same run
    /// without it does not. What it says.
    #[track_caller]
    fn tells_of_the_answer(&self, words: &[&str]) -> String {
        let with = self.is(4, words);
        let without = self.start(&[], &[]);
        let without = format!("{}{}", without.out, without.err);
        assert!(
            with.lines().any(|line| !without.contains(line)),
            "{words:?} is passed over in silence: {with}"
        );
        with
    }

    fn home(&self, name: &str) -> PathBuf {
        self.world.home().join(name)
    }

    fn settings(&self) -> PathBuf {
        self.home(".claude").join("settings.json")
    }

    /// In `ws`'s private directory.
    fn own(&self, name: &str) -> PathBuf {
        self.world.root.join("state/claude-settings").join(name)
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.settings()).unwrap()
    }

    fn value(&self) -> Json {
        json::read(&self.text()).unwrap()
    }

    /// Written as a careful program does: a new file, private, moved into the place.
    fn settle(&self, text: &str) {
        let aside = self.home("aside");
        std::fs::write(&aside, text).unwrap();
        #[cfg(unix)]
        settings_host::set_mode(&aside, 0o600);
        std::fs::rename(aside, self.settings()).unwrap();
    }

    fn person(&self, allow: &str) {
        self.settle(&format!(
            r#"{{"env":{{"MINE":"{PRIVATE}"}},"theme":"mine {PRIVATE}","permissions":{{"allow":{}}}}}"#,
            list(allow)
        ));
    }

    /// The settings with one value more, or another.
    fn set(&self, name: &str, value: &str) {
        let mut all = self.value();
        all.set(name, json::read(value).unwrap());
        self.settle(&json::write_kept(&all, 2));
    }

    fn allow(&self, letters: &str) {
        let mut permissions = self.value().get("permissions").unwrap().clone();
        permissions.set("allow", json::read(&list(letters)).unwrap());
        self.set("permissions", &json::write_compact(&permissions).unwrap());
    }

    /// The letters of the rules that are allowed.
    fn allowed(&self) -> String {
        let value = self.value();
        match value
            .get("permissions")
            .and_then(|lists| lists.get("allow"))
        {
            Some(Json::Array(rules)) => {
                let first = |rule: &Json| rule.as_str().unwrap().chars().next().unwrap();
                rules.iter().map(first).collect()
            }
            _ => String::new(),
        }
    }

    /// Whose the rules to allow are by the record: those of `ws`.
    fn ours(&self) -> String {
        let bytes = std::fs::read(self.own("permissions.json")).unwrap();
        let record = rules::read_record(&bytes, &self.settings());
        letters(&record.unwrap_or_else(|why| panic!("{why}")).entries[0].ours)
    }

    fn copies(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.own("copies")) else {
            return Vec::new();
        };
        entries.map(|entry| entry.unwrap().path()).collect()
    }

    /// Everything that is in the world but the stand-ins and what they write down.
    fn tree(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        see(&self.world.root, &mut found);
        let of_the_tests = ["fake", "bin"].map(|name| self.world.root.join(name));
        found.retain(|path, _| {
            !of_the_tests
                .iter()
                .any(|dir| path.starts_with(dir.to_str().unwrap()))
        });
        found
    }

    fn start(&self, words: &[&str], more: &[(&str, &str)]) -> Seen {
        let words: Vec<_> = std::iter::once("claude-settings")
            .chain(words.iter().copied())
            .collect();
        let seen = self.world.binary_alone_with("zsh", &words, more);
        let said = format!("{}{}", seen.out, seen.err);
        assert!(
            !said.contains(PRIVATE),
            "{words:?}: a value is told: {said}"
        );
        assert!(seen.calls.is_empty(), "{words:?}: started {:?}", seen.calls);
        if seen.code == 0 {
            let said = said.to_ascii_lowercase();
            for promise in ["guard", "active", "protect"] {
                assert!(!said.contains(promise), "{words:?}: {promise}: {said}");
            }
        }
        seen
    }

    /// What is said by a run that has to end with this status.
    #[track_caller]
    fn is(&self, code: i32, words: &[&str]) -> String {
        let seen = self.start(words, &[]);
        let said = format!("{}{}", seen.out, seen.err);
        assert_eq!(seen.code, code, "{words:?}: {said}");
        said
    }

    /// The same directories, for a run that a test stops on its way.
    fn places(&self) -> Places {
        Places {
            repo: self.world.checkout(),
            home: self.world.home(),
            state: self.world.root.join("state"),
        }
    }

    /// A run that ends, as one that is killed, where `file` comes to this stage for the `nth`
    /// time.
    fn stopped(&self, answer: Option<Answer>, at: (&str, Stage, usize)) {
        struct Stopped;
        let (file, stage, nth) = at;
        let mut met = 0;
        let steps = other(|name, now| {
            met += usize::from(name == file && now == Some(stage));
            if met == nth {
                resume_unwind(Box::new(Stopped));
            }
        });
        let ended = catch_unwind(AssertUnwindSafe(|| {
            run_with(&self.places(), answer.as_ref(), &steps)
        }));
        match ended {
            Err(why) if why.is::<Stopped>() => {}
            Err(why) => resume_unwind(why),
            Ok(_) => panic!("{file} did not come to that {nth} times"),
        }
    }
}

/// The eight digits that the command to keep the rules is printed with.
#[track_caller]
fn state_in(said: &str) -> String {
    let (_, rest) = said
        .split_once("--keep-rules ")
        .unwrap_or_else(|| panic!("no command to keep them: {said}"));
    let state: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
    assert_eq!(state.len(), 8, "{said}");
    state
}

/// The first word of eight hexadecimal digits.
fn digits(said: &str) -> Option<String> {
    let mut words = said.split(|c: char| !c.is_ascii_hexdigit());
    words.find(|word| word.len() == 8).map(str::to_owned)
}

/// The commands that are printed, each between two backquotes.
fn commands(said: &str) -> Vec<&str> {
    said.split('`').skip(1).step_by(2).collect()
}

/// The one line with all of `parts` in it.
#[track_caller]
fn line<'a>(said: &'a str, parts: &[&str]) -> &'a str {
    let mut lines = said
        .lines()
        .filter(|line| parts.iter().all(|part| line.contains(part)));
    let found = lines.next();
    let found = found.unwrap_or_else(|| panic!("no line with {parts:?}: {said}"));
    assert_eq!(lines.next(), None, "a second line with {parts:?}: {said}");
    found
}

/// The numbers in a line, in their order.
fn numbers(line: &str) -> Vec<usize> {
    line.split(|c: char| !c.is_ascii_digit())
        .filter_map(|digits| digits.parse().ok())
        .collect()
}

/// The path of a file in the world, as `Seen` writes it.
fn shown(path: &str) -> String {
    let path = format!("{ROOT}/{path}");
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path
    }
}

// --- the words ---------------------------------------------------------------------------

/// Anything but the five forms is misuse: 2, one line, and nothing is read before that: with
/// settings that cannot be merged it is the same.
#[test]
fn the_words() {
    let here = Here::new("words");
    here.settle("{");
    let before = here.tree();
    let wrong: [&[&str]; 14] = [
        &["--keep-rules"],
        &["--drop-rules"],
        &["--adopt-rules"],
        &["--keep-rules", "1234567"],
        &["--keep-rules", "123456789"],
        &["--drop-rules", "1234567g"],
        &["--adopt-rules", "1234ABCD"],
        &["--keep-rules", ""],
        &["--keep-rules=12345678"],
        &["--keep-rules", "12345678", "--drop-rules", "12345678"],
        &["--compare", "12345678"],
        &["--compare", "--compare"],
        &["--help"],
        &["all"],
    ];
    for words in wrong {
        let seen = here.start(words, &[]);
        assert_eq!(seen.code, 2, "{words:?}: {seen:?}");
        assert_eq!(seen.out, "", "{words:?}");
        assert_eq!(seen.err.lines().count(), 1, "{words:?}: {}", seen.err);
        assert!(seen.err.contains("usage: ws claude-settings"), "{words:?}");
    }
    assert_eq!(here.tree(), before);
    // It is no command for a list: nothing completes it, and the usage does not name it.
    let seen = here.world.binary_alone("zsh", &["complete", "claude"]);
    assert!(!seen.out.contains("claude-settings"), "{seen:?}");
}

/// A program that is older than the one the checkout asks for merges nothing.
#[test]
fn an_older_binary_refuses() {
    let here = Here::new("older");
    here.person("A");
    here.write(
        "home/.config/mise/config.toml",
        "[tools]\n\"github:ArrushC/workstation\" = { version = \"99.0.0\", version_prefix = \"ws-v\" }\n",
    );
    let before = here.tree();
    for words in [&[][..], &["--compare"], &["--keep-rules", "12345678"]] {
        let seen = here.start(words, &[("WS_ASSUME_RELEASE", "1")]);
        assert_eq!(seen.code, 1, "{words:?}: {seen:?}");
        assert!(
            seen.err
                .contains("is older than this checkout's pin 99.0.0"),
            "{words:?}: {seen:?}"
        );
    }
    assert_eq!(here.tree(), before);
}

// --- a merge -----------------------------------------------------------------------------

/// What was merged is said once, with the file and the numbers; and nothing at all where nothing
/// was done and nothing is wrong.
#[test]
fn the_command_merges_and_says_so_once() {
    let here = Here::merged("merges");
    here.allow("ABX");
    here.repository("ABCD");
    let seen = here.start(&[], &[]);
    assert_eq!((seen.code, &seen.err[..]), (0, ""), "{seen:?}");
    let said = line(&seen.out, &["merged"]);
    assert!(
        said.contains(&shown("home/.claude/settings.json")),
        "{said}"
    );
    // Two rules were added, and one is the person's own.
    let (_, rules) = said.split_once("allow").expect("not a word of the list");
    let rules = numbers(rules);
    assert!(rules.contains(&2) && rules.contains(&1), "{said}");
    assert_eq!(here.allowed(), "ABCDX");
    assert!(here.text().contains("guard.sh"));

    let before = here.tree();
    let seen = here.start(&[], &[]);
    assert_eq!((seen.code, seen.out, seen.err), (0, "".into(), "".into()));
    assert_eq!(here.tree(), before);

    // How many of the values that were in it are others now is said: here two.
    here.layer(
        "enforced",
        &format!(
            r#"{{"theme":"ours {PRIVATE}","b":1,"hooks":{{"PreToolUse":[{GUARD}]}},"permissions":{{"allow":{}}}}}"#,
            list("ABCD")
        ),
    );
    here.set("theme", "\"dark\"");
    here.set("b", "2");
    let said = here.is(0, &[]);
    let merged = line(&said, &["merged"]);
    let (_, rest) = merged.split_once("settings.json").unwrap();
    assert_eq!(numbers(rest)[..1], [2], "{merged}");
    here.repository("ABCD");

    // Settings that are not there are made, and that is said.
    std::fs::remove_file(here.settings()).unwrap();
    let said = here.is(0, &[]);
    assert!(
        said.contains(&shown("home/.claude/settings.json")),
        "{said}"
    );
    assert_eq!(here.allowed(), "ABCD");
}

/// One failure, one status: the file is as it was, and what is said of an empty one is how to go
/// on.
#[test]
fn a_failure_is_one_and_says_how_to_recover() {
    let cases = [
        (
            "",
            &[
                "empty",
                "Close Claude Code",
                "`ws claude-settings`",
                HEADING,
            ][..],
        ),
        (
            " \n",
            &[
                "white space",
                "Close Claude Code",
                "`ws claude-settings`",
                HEADING,
            ],
        ),
        // (With the marker in them: a message that quoted the text would be found out.)
        (
            "{\n  \"privatenote\": 1,\n  \"privatenote\": 2\n}\n",
            &["3"],
        ),
        ("[\"privatenote\"]", &["object"]),
    ];
    let here = Here::merged("fails");
    for (text, words) in cases {
        here.settle(text);
        let before = here.tree();
        let seen = here.start(&[], &[]);
        assert_eq!((seen.code, &seen.out[..]), (1, ""), "{text:?}: {seen:?}");
        let file = shown("home/.claude/settings.json");
        for word in words.iter().copied().chain([&file[..]]) {
            assert!(seen.err.contains(word), "{text:?}: {word}: {}", seen.err);
        }
        assert_eq!(here.text(), text);
        assert_eq!(here.tree(), before, "{text:?}");
        // To look is no merge, and is not told as one.
        let seen = here.start(&["--compare"], &[]);
        assert_eq!((seen.code, &seen.out[..]), (1, ""), "{text:?}: {seen:?}");
        for of_a_merge in ["merge", "not updated"] {
            assert!(!seen.err.contains(of_a_merge), "{of_a_merge}: {}", seen.err);
        }
    }
}

/// What was noted before a run failed is said too: here, that a stopped run had left a record,
/// and where the copy of it is.
#[cfg(unix)]
#[test]
fn a_failure_says_what_was_noted_before_it() {
    if settings_host::is_root() {
        return;
    }
    let here = Here::merged("noted");
    let left = here.own(".permissions.json.ws-0123456789abcdef");
    std::fs::rename(here.own("permissions.json"), left).unwrap();
    here.set("theme", "\"dark\"");
    let before = here.text();
    settings_host::set_mode(&here.home(".claude"), 0o500);
    let seen = here.start(&[], &[]);
    settings_host::set_mode(&here.home(".claude"), 0o700);
    assert_eq!((seen.code, here.text()), (1, before), "{seen:?}");
    let copies = here.copies();
    let mut names = copies
        .iter()
        .map(|path| path.file_name().unwrap().to_str().unwrap());
    let kept = names.find(|name| name.starts_with("record-"));
    line(&seen.err, &[kept.expect("it is not kept")]);
}

/// The first merge says how many of the repository's rules it found there, and that it was the
/// first; one that finds the traces of an earlier one says why it begins again.
#[test]
fn the_first_merge_says_how_many_rules_were_there() {
    let here = Here::new("first");
    here.repository("ABCDE");
    here.person("ABC");
    let first = here.is(0, &[]);
    assert!(
        first.lines().any(|line| numbers(line).contains(&3)),
        "not how many were there: {first}"
    );
    assert!(first.contains("first"), "{first}");
    // (The second is an ordinary one.)
    here.set("theme", "\"dark\"");
    let ordinary = here.is(0, &[]);
    let line_of_the_first = first
        .lines()
        .find(|line| numbers(line).contains(&3))
        .unwrap();
    assert!(!ordinary.contains(line_of_the_first), "{ordinary}");
    for (why, record) in [("missing", None), ("damaged", Some("{"))] {
        std::fs::remove_file(here.own("permissions.json")).unwrap();
        if let Some(text) = record {
            std::fs::write(here.own("permissions.json"), text).unwrap();
        }
        let again = here.is(0, &[]);
        assert!(again.contains(why), "{again}");
        assert!(
            again.lines().any(|line| numbers(line).contains(&5)),
            "not how many were there: {again}"
        );
    }
}

/// A first merge that was stopped after its record was written is still the first when it is
/// gone on with (handed on by S4's reviews).
#[test]
fn a_first_merge_that_was_stopped_is_told_by_the_next() {
    let undisturbed = Here::new("first-a");
    undisturbed.person("A");
    let said = undisturbed.is(0, &[]);
    let of_the_rules = said.lines().find(|line| numbers(line).contains(&1));
    assert!(of_the_rules.is_some(), "{said}");

    let here = Here::new("first-b");
    here.person("A");
    here.stopped(None, ("settings.json", Stage::Looked, 1));
    assert!(here.own("permissions.json").exists());
    assert_eq!(
        here.allowed(),
        "A",
        "it was not stopped before the settings"
    );
    let said = here.is(0, &[]);
    assert!(
        said.contains("first") && said.lines().any(|line| numbers(line).contains(&1)),
        "{said}"
    );
    assert!(said.contains(HEADING), "{said}");
    // (The record is the one that the stopped run has begun.)
    let about = said.lines().find(|line| line.contains("first"));
    assert!(!about.unwrap().contains("new"), "{said}");
}

/// Wherever an old rule can have come back or stayed without a word, it is said that one has to
/// look, and where to read how.
#[test]
fn the_advice_to_review_is_given() {
    let readme = std::fs::read_to_string(worlds::repo().join("README.md")).unwrap();
    let is_there = |line: &str| line.starts_with('#') && line.contains(HEADING);
    assert!(readme.lines().any(is_there), "the README has no such part");

    let here = Here::new("advice");
    here.person("A");
    let first = here.is(0, &[]);
    here.set("theme", "\"dark\"");
    let restore = here.is(0, &[]);
    std::fs::remove_file(here.own("permissions.json")).unwrap();
    let recovery = here.is(0, &[]);
    for (case, said) in [
        ("first", first),
        ("restore", restore),
        ("recovery", recovery),
    ] {
        assert!(
            said.contains(HEADING) && said.contains("README"),
            "{case}: {said}"
        );
    }
}

/// The words of a command as `sh` reads them, of the three things that are printed: what stands
/// between two apostrophes, an apostrophe after a backslash, and spaces. Anything else that a
/// shell would make something of is an error here. (No shell may be started in this world.)
#[cfg(unix)]
fn words_of(command: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let (mut rest, mut is_quoted) = (command.chars(), false);
    while let Some(c) = rest.next() {
        match c {
            '\'' => is_quoted = !is_quoted,
            _ if is_quoted => words.last_mut().unwrap().push(c),
            '\\' => words.last_mut().unwrap().extend(rest.next()),
            ' ' => words.push(String::new()),
            _ if c.is_ascii_alphanumeric() || "-_./".contains(c) => {
                words.last_mut().unwrap().push(c);
            }
            _ => panic!("a shell reads something else than a word: {command}"),
        }
    }
    assert!(!is_quoted, "{command}");
    words
}

/// The command that is printed to put a copy back does that, as it is printed, also where a path
/// has an apostrophe in it.
#[test]
fn the_command_in_the_message_puts_the_copy_back() {
    let here = Here::merged("it's it\u{2019}s");
    here.set("theme", "\"dark\"");
    let before = here.text();
    let said = here.is(0, &[]);
    assert_ne!(here.text(), before);
    let copy = here
        .copies()
        .into_iter()
        .find(|copy| std::fs::read_to_string(copy).unwrap() == before)
        .expect("no copy of what was replaced");
    let name = copy.file_name().unwrap().to_str().unwrap();
    let command = commands(&said)
        .into_iter()
        .find(|command| command.contains(name))
        .unwrap_or_else(|| panic!("no command with {name}: {said}"))
        .replace(ROOT, here.world.root.to_str().unwrap());
    #[cfg(unix)]
    {
        let words = words_of(&command);
        let [program, from, to] = &words[..] else {
            panic!("not three words: {command}");
        };
        let as_said = [program.as_str(), from, to].map(PathBuf::from);
        assert_eq!(as_said, ["cp".into(), copy, here.settings()], "{command}");
        std::fs::copy(from, to).unwrap();
        assert_eq!(here.text(), before);
    }
    #[cfg(windows)]
    {
        // (PowerShell's own quoting: a quote within is written twice. It is not started here.)
        let quoted = |path: PathBuf| {
            let mut quoted = String::from("'");
            for c in path.to_str().unwrap().chars() {
                quoted.push(c);
                // (These all end a text between quotes, and are one if they stand there twice.)
                if "'\u{2018}\u{2019}\u{201a}\u{201b}".contains(c) {
                    quoted.push(c);
                }
            }
            quoted + "'"
        };
        // (The test's own path has a `/` in it.)
        let copy = copy.components().collect();
        let (copy, file) = (quoted(copy), quoted(here.settings()));
        assert!(command.starts_with("Copy-Item "), "{command}");
        assert!(command.ends_with(&format!("{copy} {file}")), "{command}");
    }
}

/// A new file that a killed run has left beside the settings is named by every later run, and
/// stays (handed on by S4's reviews).
#[test]
fn what_a_killed_run_left_is_named() {
    let here = Here::merged("left");
    let left = here.home(".claude/.settings.json.ws-0123456789abcdef");
    std::fs::write(&left, format!("{{\"a\":\"{PRIVATE}\"}}")).unwrap();
    for _ in 0..2 {
        let said = here.is(0, &[]);
        assert!(
            said.contains(".settings.json.ws-0123456789abcdef"),
            "{said}"
        );
        assert!(left.exists());
    }
}

// --- what waits, and a person's decision --------------------------------------------------

/// Rules that can be the person's or old ones of the repository's wait, and all else is merged.
/// The number, the list, the file with the rules and three ways on are said; the two commands
/// work as they are printed, and so does the third way.
#[test]
fn a_conflict_is_four_and_names_the_three_ways_out() {
    for way in ["keep", "drop", "some"] {
        let here = Here::new(way);
        here.person("AXYZ");
        let said = here.is(4, &[]);
        let about = said
            .lines()
            .find(|line| line.contains("permissions.allow") && numbers(line).contains(&3));
        assert!(about.is_some(), "not how many wait, and where: {said}");
        let state = state_in(&said);
        let question = shown("state/claude-settings/question.json");
        assert!(said.contains(&question), "{said}");
        // The third way is said beside the two commands: with the file that it is done in.
        let ways = line(&said, &["--keep-rules", "--drop-rules"]);
        let file = shown("home/.claude/settings.json");
        assert!(ways.contains(&file) && ways.contains("delete"), "{ways}");
        let asked = std::fs::read_to_string(here.own("question.json")).unwrap();
        assert!(asked.contains(&state), "the file is about another state");
        assert_eq!(here.allowed(), "AXYZ");
        assert!(here.text().contains("guard.sh"), "the rest is not merged");
        // Asked again, it is the same question.
        assert_eq!(state_in(&here.is(4, &[])), state);

        let printed = |option: &str| {
            let command = commands(&said)
                .into_iter()
                .find(|command| command.contains(option))
                .unwrap_or_else(|| panic!("no {option}: {said}"));
            let words = command.strip_prefix("ws claude-settings ").expect(command);
            words.split(' ').map(str::to_owned).collect::<Vec<_>>()
        };
        let start = |words: Vec<String>| {
            let words: Vec<_> = words.iter().map(String::as_str).collect();
            here.is(0, &words)
        };
        match way {
            "keep" => {
                start(printed("--keep-rules"));
                assert_eq!(here.allowed(), "ABXYZ");
            }
            "drop" => {
                start(printed("--drop-rules"));
                assert_eq!(here.allowed(), "AB");
            }
            _ => {
                here.allow("AXZ");
                let other = state_in(&here.is(4, &[]));
                assert_ne!(other, state);
                here.is(0, &["--keep-rules", &other]);
                assert_eq!(here.allowed(), "ABXZ");
            }
        }
        // It is asked once.
        let seen = here.start(&[], &[]);
        assert_eq!((seen.code, seen.out, seen.err), (0, "".into(), "".into()));
    }
}

/// Something else has the question file's name. That is said, and what waits, the state and the
/// commands as well: they work without that file.
#[test]
fn without_a_question_file_the_ways_out_are_told() {
    let (here, state) = Here::asked("noquestion");
    std::fs::remove_file(here.own("question.json")).unwrap();
    std::fs::create_dir(here.own("question.json")).unwrap();
    let said = here.is(4, &[]);
    assert!(said.contains("question.json"), "{said}");
    assert_eq!(state_in(&said), state);
    assert!(said.contains(&format!("--drop-rules {state}")), "{said}");
    here.is(0, &["--drop-rules", &state]);
    assert_eq!(here.allowed(), "AB");
}

/// A list that is none waits as well, and neither command is offered for it: it has to be put
/// right. What is in it then is asked about, also what was `ws`'s own: that is said.
#[test]
fn a_list_that_is_none_is_put_right_by_hand() {
    let here = Here::merged("no-list");
    here.set("permissions", &format!(r#"{{"allow":"{PRIVATE}"}}"#));
    let said = here.is(4, &[]);
    assert!(said.contains("permissions.allow"), "{said}");
    assert!(
        !said.contains("--keep-rules") && !said.contains("--drop-rules"),
        "{said}"
    );
    assert!(
        line(&said, &["permissions.allow"]).contains("asked"),
        "{said}"
    );
    here.set("permissions", r#"{"allow":[]}"#);
    here.is(0, &[]);
    assert_eq!(here.allowed(), "AB");
}

/// A decision about another state is not carried out, and the rest is merged: 4, also where
/// nothing waits.
#[test]
fn a_decision_for_another_state_is_four_and_changes_nothing_it_was_about() {
    let (here, state) = Here::asked("another");
    // The person has added a rule since.
    here.allow("ABXY");
    here.set("theme", "\"dark\"");
    for option in ["--keep-rules", "--drop-rules"] {
        let said = here.is(4, &[option, &state]);
        assert_eq!(here.allowed(), "ABXY", "{option}");
        assert_ne!(state_in(&said), state, "{option}");
        assert!(!here.text().contains("dark"), "the rest is not merged");
    }
    here.tells_of_the_answer(&["--drop-rules", &state]);
    let before = here.text();
    let said = here.tells_of_the_answer(&["--adopt-rules", &state]);
    assert_eq!((here.text(), here.ours()), (before, "B".to_owned()));
    let now = state_in(&said);
    here.is(0, &["--drop-rules", &now]);
    assert_eq!(here.allowed(), "ABY");
    // Nothing waits now, and an answer that comes again is about nothing.
    let said = here.is(4, &["--drop-rules", &now]);
    assert!(!said.contains("--keep-rules"), "it asks again: {said}");
    assert!(said.contains("othing waits"), "{said}");
    assert_eq!(here.allowed(), "ABY");
}

/// A run that is killed right after the settings were written has carried the decision out. The
/// same command again has nothing to decide, and says so.
#[test]
fn the_same_decision_after_a_kill() {
    let (here, state) = Here::asked("killed");
    let answer = Answer {
        decision: Decision::Drop,
        state: state.clone(),
    };
    // (The record is written before the settings, and again after them.)
    here.stopped(Some(answer), ("permissions.json", Stage::Made, 2));
    assert_eq!(here.allowed(), "AB", "it was stopped before that");
    let said = here.is(4, &["--drop-rules", &state]);
    assert!(!said.contains("--keep-rules"), "it asks again: {said}");
    // Nor is it said that what was decided was not done: it was, by the run that was killed.
    assert!(
        said.contains("othing waits") && !said.contains("was not done"),
        "{said}"
    );
    assert_eq!(here.allowed(), "AB");
    here.is(0, &[]);
}

/// To adopt the rules changes the record and no byte of the settings. Without a record there is
/// nothing that could be adopted, and nothing is made.
#[test]
fn an_adoption_is_said_and_touches_no_setting() {
    let here = Here::new("adopts");
    here.person("A");
    let before = here.tree();
    here.is(4, &["--adopt-rules", "12345678"]);
    let mut after = here.tree();
    after.retain(|path, _| !path.ends_with("claude-settings.lock"));
    let state = here.world.root.join("state");
    let mut before = before;
    // (The lock file may be there, and so its directory has another time.)
    for tree in [&mut before, &mut after] {
        tree.remove(state.to_str().unwrap());
    }
    assert_eq!(after, before);

    here.is(0, &[]);
    assert_eq!(here.ours(), "B");
    here.set("theme", "\"dark\"");
    let settings = here.text();
    let state = here.compared();
    let said = here.is(0, &["--adopt-rules", &state]);
    assert_eq!(here.text(), settings);
    assert_eq!(here.ours(), "AB");
    // (An ordinary run would put the repository's theme back. Where it has nothing to do, that is
    // not said.)
    assert!(said.contains("`ws claude-settings`"), "{said}");
    here.is(0, &[]);
    let said = here.is(0, &["--adopt-rules", &here.compared()]);
    assert!(!said.contains("`ws claude-settings`"), "{said}");
}

/// The other ends of an adoption: a list still waits, the hooks are stopped, it cannot be
/// recorded.
#[test]
fn what_an_adoption_comes_to() {
    let here = Here::new("adopt-waits");
    here.person("AX");
    let state = state_in(&here.is(4, &[]));
    assert_eq!(here.ours(), "");
    let said = here.is(4, &["--adopt-rules", &state]);
    assert_eq!((here.ours(), here.allowed()), ("A".into(), "AX".into()));
    assert_ne!(state_in(&said), state);

    let here = Here::merged("adopt-stopped");
    here.set("disableAllHooks", "true");
    let state = here.compared();
    let said = here.is(3, &["--adopt-rules", &state]);
    line(&said, &["disableAllHooks"]);
    assert_eq!(here.ours(), "AB");

    let here = Here::merged("adopt-fails");
    let state = here.compared();
    let copies = here.own("copies");
    if copies.exists() {
        std::fs::remove_dir_all(&copies).unwrap();
    }
    std::fs::write(&copies, "").unwrap();
    let before = here.text();
    here.is(1, &["--adopt-rules", &state]);
    assert_eq!((here.ours(), here.text()), ("B".into(), before));
}

/// Also if an ordinary run would change nothing but the record, it has something to do (handed
/// on by S4's reviews).
#[test]
fn a_record_that_is_behind_is_something_to_do() {
    let here = Here::merged("behind");
    here.allow("ABC");
    here.repository("ABC");
    // The settings have everything. That C is the repository's too is not in the record yet.
    let compared = compare(&here.places()).unwrap_or_else(|why| panic!("{why}"));
    assert!(compared.behind);
    let before = here.text();
    here.is(0, &[]);
    assert_eq!(here.text(), before);
    let compared = compare(&here.places()).unwrap_or_else(|why| panic!("{why}"));
    assert!(!compared.behind);
}

// --- a comparison ------------------------------------------------------------------------

/// `--compare` says in numbers what the lists hold and what a run would do, and the state. It
/// writes nothing, makes nothing and takes no lock.
#[test]
fn compare_speaks_in_numbers() {
    let here = Here::new("compare");
    here.person("A");
    let looked = |code: i32| {
        let before = here.tree();
        let said = here.is(code, &["--compare"]);
        assert_eq!(here.tree(), before, "it has changed something: {said}");
        said
    };
    // Before the first run: no state, and nothing is made.
    let said = looked(0);
    assert!(said.contains("first"), "{said}");
    assert!(!here.world.root.join("state/claude-settings.lock").exists());

    assert_eq!(digits(&said), None, "a state before there is a record");

    here.repository("ABCDEFGHIJ");
    here.is(0, &[]);
    here.allow("BACDEFGHIJWXYZ");
    here.repository("ABCDEFGKL");
    // The repository names 9, the settings have 14, 7 are in both, 6 of them known to be ours and
    // 1 there before; a run adds 2, removes 3, and keeps 4 of the person's own.
    let said = looked(0);
    let allow = line(&said, &["permissions.allow"]);
    let mut told = numbers(allow);
    told.sort_unstable();
    assert_eq!(told, [1, 2, 3, 4, 6, 7, 9, 14], "{allow}");
    digits(&said).unwrap_or_else(|| panic!("no state: {said}"));
    // Whether the rules of both are in the same order.
    let another = allow.to_owned();
    here.allow("ABCDEFGHIJWXYZ");
    let said = looked(0);
    let same = line(&said, &["permissions.allow"]);
    assert_eq!(numbers(same), numbers(&another));
    assert_ne!(same, another, "the order is not told");
    // An ordinary comparison is not told as one that begins a record; one without it says why.
    std::fs::remove_file(here.own("permissions.json")).unwrap();
    let recovery = looked(4);
    assert!(recovery.contains("missing") && !said.contains("missing"));
    assert_eq!(digits(&recovery), None, "{recovery}");

    // A list that waits, or would: 4, and the state is the one of the question.
    let (here, state) = Here::asked("comparew");
    let before = here.tree();
    let said = here.is(4, &["--compare"]);
    assert!(said.contains(&state), "{said}");
    assert!(
        said.contains(&shown("state/claude-settings/question.json")),
        "{said}"
    );
    assert_eq!(here.tree(), before);
    // That the file with the question is about another state is told.
    let of_the_file = line(&said, &["question.json"]).to_owned();
    here.allow("ABXY");
    let said = here.is(4, &["--compare"]);
    let now = line(&said, &["question.json"]);
    assert!(!said.contains(&state));
    assert!(now.contains("not") && !of_the_file.contains("not"), "{now}");
}

/// What would wait before the first run, and a list that is none, are 4 as well. How many rules
/// can be the person's or old ones is said.
#[test]
fn compare_tells_what_would_wait() {
    let here = Here::new("wouldwait");
    here.person("AVWXYZ");
    let said = here.is(4, &["--compare"]);
    let allow = line(&said, &["permissions.allow"]);
    assert!(numbers(allow).contains(&5), "{allow}");
    assert!(!here.own("").exists());

    let here = Here::merged("nolist");
    here.set("permissions", &format!(r#"{{"allow":"{PRIVATE}"}}"#));
    let said = here.is(4, &["--compare"]);
    line(&said, &["permissions.allow", "not a list"]);
}

/// While another `ws` holds the lock, a comparison does not wait for it.
#[test]
fn compare_takes_no_lock() {
    let here = Here::merged("nolock");
    let holder = settings_host::Holder::new(&here.places().state);
    let started = std::time::Instant::now();
    // (Not by `start`: that reads every file of the world, and Windows lets nobody read a
    // locked one.)
    let mut command = here.world.command("zsh", &["claude-settings", "--compare"]);
    let ran = command.output().unwrap();
    let took = started.elapsed();
    drop(holder);
    let said = String::from_utf8_lossy(&[ran.stdout, ran.stderr].concat()).into_owned();
    assert_eq!(ran.status.code(), Some(0), "{said}");
    assert!(took.as_secs() < 8, "it waited: {took:?}");
    // (What `start` holds of the others.)
    assert!(!said.contains(PRIVATE), "a value is told: {said}");
    for promise in ["guard", "active", "protect"] {
        assert!(!said.to_ascii_lowercase().contains(promise), "{said}");
    }
    let records = std::fs::read_dir(here.world.root.join("fake")).unwrap();
    let mut names = records.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let call = names.find(|name| name.ends_with(".calls"));
    assert_eq!(call, None, "it is started");
}

/// A record that is no file, a link to one or one that is too large is replaced by no merge. A
/// comparison refuses it too, for the reason that the merge gives, and does not say that the next
/// merge begins a new one.
#[test]
fn a_record_that_is_no_file_is_refused_by_a_comparison_too() {
    for why in ["is not an ordinary file", "is too large", "is a link"] {
        let here = Here::merged("norecord");
        let (record, aside) = (here.own("permissions.json"), here.world.root.join("aside"));
        std::fs::rename(&record, &aside).unwrap();
        match why {
            "is a link" => {
                #[cfg(windows)]
                continue;
                #[cfg(unix)]
                std::os::unix::fs::symlink(&aside, &record).unwrap();
            }
            "is too large" => {
                let file = std::fs::File::create(&record).unwrap();
                file.set_len((16 << 20) + 1).unwrap();
            }
            _ => std::fs::create_dir(&record).unwrap(),
        }
        for words in [&["--compare"][..], &[]] {
            let said = here.is(1, words);
            line(&said, &["permissions.json", why]);
            assert!(!said.contains("next merge"), "{words:?}: {said}");
        }
    }
}

// --- whether the hooks run ----------------------------------------------------------------

impl Here {
    /// Two runs, of which the second has nothing to write: 3 and one line about hooks with all of
    /// `told` in it, or, where nothing is to be told, 0 and no line.
    #[track_caller]
    fn check(&self, case: &str, told: &[&str], more: &[(&str, &str)]) {
        let mut before = None;
        for turn in ["first", "second"] {
            let seen = self.start(&[], more);
            let code = if told.is_empty() { 0 } else { 3 };
            assert_eq!(seen.code, code, "{case}, {turn}: {seen:?}");
            match told {
                [] => assert_eq!(seen.err, "", "{case}, {turn}"),
                told => assert!(
                    line(&seen.err, told).to_ascii_lowercase().contains("hook"),
                    "{case}, {turn}: {seen:?}"
                ),
            }
            if let Some(before) = before.replace(self.tree()) {
                assert_eq!(self.tree(), before, "{case}");
            }
        }
    }
}

/// Everything in the settings and in the environment that can be seen to stop the guard hooks is 3
/// and one line that names it, also in a run that has nothing to write. The same names with
/// values that stop nothing are not told. (What counts as off is what Claude Code's page on its
/// variables says: `0`, `false`, `no` and `off` in any case, and nothing.)
#[test]
fn the_switch_that_stops_the_guards_is_told() {
    let here = Here::merged("switch");
    here.is(0, &[]);
    let whole = here.text();
    // In the settings themselves.
    for (value, is_told) in [
        ("true", true),
        ("\"true\"", true),
        ("\"privatenote\"", true),
        ("1", true),
        ("null", true),
        ("false", false),
    ] {
        here.set("disableAllHooks", value);
        let told: &[&str] = &["disableAllHooks", "settings.json"];
        here.check(value, if is_told { told } else { &[] }, &[]);
        // It is told, never reset.
        let now = here.value().get("disableAllHooks").cloned().unwrap();
        assert!(now.same(&json::read(value).unwrap()), "{value}");
        here.settle(&whole);
    }
}

/// The three variables in one of the places that Claude Code takes them from.
fn variables_are_told(here: &Here, does: impl Fn(&str, &str, &str, &[&str])) {
    let elsewhere = here.home(&format!("another-{PRIVATE}"));
    let at_home = here.home(".claude");
    let variables = [
        ("CLAUDE_CONFIG_DIR", elsewhere.to_str().unwrap(), true),
        ("CLAUDE_CONFIG_DIR", at_home.to_str().unwrap(), false),
        ("CLAUDE_CODE_SIMPLE", "1", true),
        ("CLAUDE_CODE_SAFE_MODE", "true", true),
        ("CLAUDE_CODE_SIMPLE", "", false),
        ("CLAUDE_CODE_SIMPLE", "0", false),
        ("CLAUDE_CODE_SAFE_MODE", "False", false),
        ("CLAUDE_CODE_SAFE_MODE", "no", false),
        ("CLAUDE_CODE_SIMPLE", "OFF", false),
        // What it makes of anything else is not known, and so it is told.
        ("CLAUDE_CODE_SIMPLE", PRIVATE, true),
    ];
    for (name, value, is_told) in variables {
        let told: &[&str] = if is_told { &[name] } else { &[] };
        does(&format!("{name}={value}"), name, value, told);
    }
}

fn in_env(name: &str, value: &str) -> String {
    let value = json::write_compact(&Json::text(value.to_owned())).unwrap();
    format!(r#"{{"{name}":{value}}}"#)
}

#[test]
fn a_variable_in_the_settings_is_told() {
    let here = Here::merged("in-settings");
    let whole = here.text();
    variables_are_told(&here, |case, name, value, told| {
        here.set("env", &in_env(name, value));
        here.check(case, told, &[]);
        here.settle(&whole);
    });
}

#[test]
fn a_variable_of_this_program_is_told() {
    let here = Here::merged("in-own");
    here.is(0, &[]);
    variables_are_told(&here, |case, name, value, told| {
        here.check(case, told, &[(name, value)]);
    });
}

#[test]
fn a_variable_that_the_administrator_has_set_is_told() {
    let here = Here::merged("in-managed");
    here.is(0, &[]);
    variables_are_told(&here, |case, name, value, told| {
        let policy = format!(r#"{{"env":{}}}"#, in_env(name, value));
        here.write("managed/managed-settings.json", &policy);
        here.check(case, told, &[]);
    });
}

/// The same of what the administrator has set, in the file and in the directory beside it.
#[test]
fn what_the_administrator_has_set_is_told() {
    policies_are_told("managed-file", "managed-settings.json");
}

#[test]
fn what_is_set_in_the_administrators_directory_is_told() {
    let here = policies_are_told("managed-more", "managed-settings.d/50-more.json");
    // A file of another kind there is none of Claude Code's.
    let more = here.world.root.join("managed/managed-settings.d");
    here.write("managed/managed-settings.d/notes.txt", "{");
    here.check("another file", &[], &[]);
    std::fs::remove_dir_all(&more).unwrap();
    // What has the directory's name and is none cannot be read as one.
    std::fs::write(&more, "").unwrap();
    here.check("no directory", &["managed-settings.d"], &[]);
}

fn policies_are_told(case: &str, name: &str) -> Here {
    let here = Here::merged(case);
    let program = here.world.stand_in("claude");
    let program = json::write_compact(&Json::text(program.to_str().unwrap())).unwrap();
    let helper = format!(r#"{{"policyHelper":{{"path":{program}}}}}"#);
    let managed = [
        (r#"{"disableAllHooks":true}"#, "disableAllHooks"),
        (r#"{"disableAllHooks":false}"#, ""),
        (r#"{"allowManagedHooksOnly":true}"#, "allowManagedHooksOnly"),
        (r#"{"allowManagedHooksOnly":false}"#, ""),
        (
            r#"{"strictPluginOnlyCustomization":true}"#,
            "strictPluginOnlyCustomization",
        ),
        (
            r#"{"strictPluginOnlyCustomization":["skills","hooks"]}"#,
            "strictPluginOnlyCustomization",
        ),
        (r#"{"strictPluginOnlyCustomization":["skills"]}"#, ""),
        (r#"{"strictPluginOnlyCustomization":false}"#, ""),
        (
            r#"{"strictPluginOnlyCustomization":7}"#,
            "strictPluginOnlyCustomization",
        ),
        // What cannot be told is told as that.
        (&helper, "managed"),
        ("{", "managed"),
        ("[]", "managed"),
        ("{}", ""),
        // (Windows PowerShell writes a mark before the text.)
        ("\u{feff}{}", ""),
        ("\u{feff}{\"disableAllHooks\":true}", "disableAllHooks"),
    ];
    for (text, word) in managed {
        let path = format!("managed/{name}");
        here.write(&path, text);
        let file = name.rsplit('/').next().unwrap();
        let told: &[&str] = if word.is_empty() { &[] } else { &[word, file] };
        here.check(&format!("{name}: {text}"), told, &[]);
        std::fs::remove_file(here.world.root.join(&path)).unwrap();
    }
    here
}

/// Each reason has a line of its own.
#[test]
fn every_reason_is_told() {
    let here = Here::merged("reasons");
    here.set("disableAllHooks", "true");
    std::fs::remove_file(here.home(".claude/hooks/guard.sh")).unwrap();
    here.write(
        "managed/managed-settings.json",
        r#"{"allowManagedHooksOnly":true}"#,
    );
    let seen = here.start(&[], &[("CLAUDE_CODE_SIMPLE", "1")]);
    assert_eq!(seen.code, 3, "{seen:?}");
    let reasons = [
        "disableAllHooks",
        "guard.sh",
        "allowManagedHooksOnly",
        "CLAUDE_CODE_SIMPLE",
    ];
    for reason in reasons {
        line(&seen.err, &[reason]);
    }
    assert_eq!(seen.err.lines().count(), reasons.len(), "{}", seen.err);
}

/// And of a file that a hook of the repository's runs.
#[test]
fn a_hook_whose_file_cannot_run_is_told() {
    let here = Here::merged("hookfile");
    let guard = here.home(".claude/hooks/guard.sh");
    std::fs::remove_file(&guard).unwrap();
    here.check("no file", &["guard.sh"], &[]);
    std::fs::create_dir(&guard).unwrap();
    here.check("a directory", &["guard.sh"], &[]);
    std::fs::remove_dir(&guard).unwrap();
    #[cfg(unix)]
    {
        here.guard(0o644);
        here.check("not executable", &["guard.sh"], &[]);
    }
    here.guard(0o755);
    here.check("all of it put right", &[], &[]);

    // Each hook's file is looked at: one of another event, and the second in its group.
    let hook = |name: &str| {
        format!(r#"{{"type":"command","command":"\"$HOME/.claude/hooks/{name}\" --now"}}"#)
    };
    here.layer(
        "enforced",
        &format!(
            r#"{{"theme":"ours {PRIVATE}","hooks":{{"PreToolUse":[{GUARD}],"Stop":[{{"hooks":[{},{}]}}]}},"permissions":{{"allow":{}}}}}"#,
            hook("two.sh"),
            hook("three.sh"),
            list("AB")
        ),
    );
    here.hook_file("two.sh", 0o755);
    here.hook_file("three.sh", 0o755);
    here.is(0, &[]);
    here.check("three hooks", &[], &[]);
    for name in ["two.sh", "three.sh"] {
        std::fs::remove_file(here.home(".claude/hooks").join(name)).unwrap();
        here.check(name, &[name], &[]);
        here.hook_file(name, 0o755);
    }
}

/// Where rules wait and the hooks are stopped too, both are said, and the status is 3.
#[test]
fn both_are_said_and_three_is_the_status() {
    let here = Here::new("both");
    here.person("AX");
    here.set("disableAllHooks", "true");
    let said = here.is(3, &[]);
    state_in(&said);
    assert!(said.contains("disableAllHooks"), "{said}");
    let said = here.is(3, &["--keep-rules", "12345678"]);
    state_in(&said);
    assert!(said.contains("disableAllHooks"), "{said}");
}

// --- What the review of the whole found ----------------------------------------------------
//
// (These were written before the corrections that they are about, and seen to fail.)

impl Here {
    /// The program with this as its output: how it ended, and what is on its error stream.
    fn start_into(&self, words: &[&str], out: impl Into<std::process::Stdio>) -> (i32, String) {
        let trap = self.world.stand_in("python-trap");
        self.write("fake/python-trap.exit", "97\n");
        let words: Vec<_> = std::iter::once("claude-settings")
            .chain(words.iter().copied())
            .map(std::ffi::OsString::from)
            .collect();
        let program = std::path::Path::new(worlds::WS);
        let mut command = self.world.released_command(program, &trap, "zsh", &words);
        command
            .stdin(std::process::Stdio::null())
            .stdout(out)
            .stderr(std::process::Stdio::piped());
        let ended = command.spawn().unwrap().wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&ended.stderr).into_owned();
        assert!(!said.contains(PRIVATE), "a value is told: {said}");
        (ended.status.code().unwrap(), said)
    }
}

/// A list that the repository does not name stays as it is, and a comparison says that: how many
/// rules it has, and not that none of them is kept.
#[test]
fn compare_says_that_a_list_of_the_persons_stays() {
    let here = Here::new("unnamed");
    let lists = format!(r#"{{"allow":{},"deny":{}}}"#, list("A"), list("XYZ"));
    here.settle(&format!(r#"{{"permissions":{lists}}}"#));
    // Before the first merge, and after it.
    for _ in 0..2 {
        let said = here.is(0, &["--compare"]);
        let deny = line(&said, &["permissions.deny"]);
        assert_eq!(numbers(deny), [3], "{deny}");
        here.is(0, &[]);
        let deny = json::read(&list("XYZ")).unwrap();
        let there = here.value();
        let there = there.get("permissions").and_then(|lists| lists.get("deny"));
        assert!(there.unwrap().same(&deny));
    }
}

/// A rule that is there twice makes no other order, and one that the repository lists twice no
/// rule more.
#[test]
fn compare_counts_a_rule_once() {
    let here = Here::merged("twice");
    let compared = || {
        let said = here.is(0, &["--compare"]);
        line(&said, &["permissions.allow"]).to_owned()
    };
    let once = compared();
    here.repository("ABB");
    assert_eq!(compared(), once);
    here.repository("AB");
    here.allow("ABA");
    let order = |line: &str| line.contains("the same order");
    assert!(order(&once) && order(&compared()), "{}", compared());
}

/// What is no list of texts has no rules that could be counted.
#[test]
fn compare_counts_nothing_in_what_is_no_list() {
    let here = Here::merged("uncounted");
    here.set("permissions", &format!(r#"{{"allow":"{PRIVATE}"}}"#));
    let said = here.is(4, &["--compare"]);
    let allow = line(&said, &["permissions.allow", "not a list"]);
    assert_eq!(numbers(allow), [0; 0], "{allow}");
    // (That is why it is 4.)
    assert!(allow.contains("waits"), "{allow}");
    // One that the repository has never named waits for nothing.
    let lists = format!(r#"{{"allow":{},"deny":"{PRIVATE}"}}"#, list("AB"));
    here.set("permissions", &lists);
    let said = here.is(0, &["--compare"]);
    let deny = line(&said, &["permissions.deny", "not a list"]);
    assert!(deny.contains("stays"), "{deny}");
}

/// `permissions` that is no object waits, also where the repository names no list. A comparison
/// says that as the merge does, and speaks of no list in it.
#[test]
fn compare_tells_of_permissions_that_are_no_object() {
    let here = Here::new("compare-no-object");
    here.enforced(r#"{"defaultMode":"plan"}"#);
    here.person("A");
    here.is(0, &[]);
    here.set("permissions", &format!("\"{PRIVATE}\""));
    for words in [&["--compare"][..], &[]] {
        let said = here.is(4, words);
        line(&said, &["permissions", "waits", "not an object"]);
        assert!(!said.contains("permissions.allow"), "{said}");
    }
}

/// A comparison tells what a merge would refuse to lose, with the merge's own reason, and what
/// else there is to tell all the same: the lists, and the state. An adoption needs that one. It
/// loses nothing, so it is not refused.
#[test]
fn a_comparison_that_refuses_names_the_state_all_the_same() {
    for (what, _, add) in metadata::losses() {
        let here = Here::merged("refuses");
        here.repository("ABC");
        add(&here.places().home.join(".claude").join("settings.json"));
        let why = |said: &str| {
            let why = line(said, &["would not keep"]).split(". ").next();
            why.unwrap().to_owned()
        };
        let before = here.tree();
        let said = here.is(1, &["--compare"]);
        assert_eq!(here.tree(), before, "{what}");
        // (What a merge would do is not told as what it does.)
        let first = said.lines().next().unwrap();
        assert!(
            first.contains("refuses") && first.contains("otherwise"),
            "{said}"
        );
        // (Nor is that a run writes the question file, which this one would not.)
        line(&said, &["question.json", "is not about that"]);
        assert!(!said.contains("claude-settings` writes"), "{what}: {said}");
        line(&said, &["permissions.allow"]);
        assert_eq!(why(&said), why(&here.is(1, &[])), "{what}");
        assert_eq!(here.ours(), "B", "{what}");
        here.is(0, &["--adopt-rules", &digits(&said).unwrap()]);
        assert_eq!(here.ours(), "AB", "{what}");
    }
}

/// Other words than its own are 2, whether anybody reads what is said of them or not.
#[test]
fn misuse_is_told_to_nobody_without_a_panic() {
    let here = Here::new("misuse");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let mut command = here.world.command("zsh", &["claude-settings", "all"]);
    command.stdin(std::process::Stdio::null()).stderr(writer);
    assert_eq!(command.status().unwrap().code(), Some(2));
}

/// A decision about this very state, where no rule waits for one: nothing was decided, and it is
/// not said that it was carried out. Nor, where a list waits because it is none, that the
/// decision was about other rules.
#[test]
fn where_no_rule_waits_nothing_is_decided() {
    let here = Here::merged("nothing");
    for is_a_list in [true, false] {
        if !is_a_list {
            here.set("permissions", &format!(r#"{{"allow":"{PRIVATE}"}}"#));
            here.is(4, &[]);
        }
        let before = here.text();
        let state = digits(&here.start(&["--compare"], &[]).out).unwrap();
        for option in ["--keep-rules", "--drop-rules"] {
            let said = here.is(4, &[option, &state]);
            assert!(!said.contains("is done"), "{option}: {said}");
            assert!(said.contains("othing waits"), "{option}: {said}");
            assert!(!said.contains("was not done"), "{option}: {said}");
            assert_eq!(here.text(), before);
        }
    }
}

/// An adoption that comes again was carried out the first time: the second does not deny that.
#[test]
fn an_adoption_that_comes_again_is_not_denied() {
    let here = Here::merged("adopt-again");
    let state = here.compared();
    here.is(0, &["--adopt-rules", &state]);
    assert_eq!(here.ours(), "AB");
    let said = here.is(4, &["--adopt-rules", &state]);
    assert!(
        line(&said, &["not done"]).contains("have been done before"),
        "{said}"
    );
    assert_eq!(here.ours(), "AB");
}

/// Whoever reads the output has gone (`ws claude-settings | head -1`). What was done is done, and
/// what a person has to know and the status are the same.
#[test]
fn a_closed_output_changes_nothing() {
    let here = Here::new("closed");
    here.person("AX");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let (code, said) = here.start_into(&[], writer);
    assert_eq!(code, 4, "{said}");
    state_in(&said);
    assert!(here.text().contains("guard.sh"));
    // The same of a comparison.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    assert_eq!(here.start_into(&["--compare"], writer), (4, "".into()));
}

/// The output cannot be written for another reason, as on a full disk: what it was to say goes to
/// the error stream.
#[cfg(target_os = "linux")]
#[test]
fn what_cannot_be_put_out_is_told() {
    let here = Here::merged("full");
    let full = || {
        let full = std::fs::OpenOptions::new().write(true).open("/dev/full");
        full.unwrap()
    };
    let (code, said) = here.start_into(&["--compare"], full());
    assert_eq!(code, 0, "{said}");
    line(&said, &["permissions.allow"]);
    here.set("theme", "\"dark\"");
    let (code, said) = here.start_into(&[], full());
    assert_eq!(code, 0, "{said}");
    line(&said, &["merged"]);
}

/// `permissions` itself is something else than an object: that is said once, and of it, also where
/// the repository names no list and there would be nothing else to say. All that the repository
/// has for it is not in the file then.
#[test]
fn permissions_that_are_no_object_are_told_as_that() {
    for permissions in [
        format!(r#"{{"allow":{}}}"#, list("AB")),
        r#"{"defaultMode":"plan"}"#.to_owned(),
    ] {
        let here = Here::new("no-object");
        here.enforced(&permissions);
        here.person("A");
        here.is(0, &[]);
        here.set("permissions", &format!("\"{PRIVATE}\""));
        for _ in 0..2 {
            let said = here.is(4, &[]);
            line(&said, &["`permissions`"]);
            assert!(!said.contains("permissions.allow"), "{said}");
        }
        here.set("permissions", "{}");
        here.is(0, &[]);
    }
}

/// Claude Code passes over a hidden file among the administrator's.
#[test]
fn a_hidden_file_of_the_administrators_is_none() {
    let here = Here::merged("hidden");
    here.is(0, &[]);
    let policy = r#"{"disableAllHooks":true}"#;
    here.write("managed/managed-settings.d/.50-more.json", policy);
    here.check("hidden", &[], &[]);
    here.write("managed/managed-settings.d/50-more.json", policy);
    here.check("beside it", &["disableAllHooks", "50-more.json"], &[]);
}

/// In its restricted mode Claude Code takes no settings of the user's, and so no hooks. It goes by
/// the variable in its own environment, and not by one in the settings.
#[test]
fn the_restricted_mode_is_told() {
    const NAME: &str = "CLAUDE_CODE_RESTRICTED";
    let here = Here::merged("restricted");
    here.is(0, &[]);
    here.check("on", &[NAME], &[(NAME, "1")]);
    here.check("off", &[], &[(NAME, "0")]);
    here.set("env", &in_env(NAME, "1"));
    here.check("in the settings", &[], &[]);
}

/// The command that puts a copy back is one of PowerShell's on Windows, which is said: Nushell and
/// cmd have none of that name.
#[cfg(windows)]
#[test]
fn whose_command_it_is_is_said() {
    let here = Here::merged("whose");
    here.set("theme", "\"dark\"");
    let said = here.is(0, &[]);
    assert!(line(&said, &["Copy-Item"]).contains("PowerShell"), "{said}");
}

/// A question file that cannot be written: that is said, and not that there is none, because what
/// has its name can be one about something else.
#[test]
fn it_is_not_said_that_there_is_no_question_file() {
    let (here, _) = Here::asked("anotherquestion");
    std::fs::remove_file(here.own("question.json")).unwrap();
    std::fs::create_dir(here.own("question.json")).unwrap();
    let said = here.is(4, &[]);
    assert!(
        line(&said, &["question.json"]).contains("can be missing"),
        "{said}"
    );
    assert!(!said.contains("there is no file"), "{said}");
}
