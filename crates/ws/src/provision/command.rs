//! `ws claude-settings`: its words, what it says, and its exit status (the phase 3 design, 4.2,
//! 6.5 to 6.7). What was done is printed; what a person has to know or do goes to the error
//! stream. Numbers, names of lists, files and the state: never a rule, nor a value of a setting.
//!
//! | Status | |
//! |---|---|
//! | 0 | Merged, or there was nothing to do, and nothing that `ws` sees stops the guard hooks |
//! | 1 | Not merged; or the merge failed once the settings were replaced, or may have been, which is said |
//! | 2 | Other words than these |
//! | 3 | Merged, but something stops the guard hooks, or may (also where 4 is said too) |
//! | 4 | Merged but for the permission rules, or the decision was not carried out |
//!
//! That a merge worked is never said to mean that the hooks run: `guards` says why.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use super::guards::guards;
use super::outcome::{IN_SHELL, REVIEW, quoted};
use super::rules::{self, Decision, LISTS, List, Rule, Unclear};
use super::transaction::{Answer, Began, Compared, Merged, Places, compare, run};
use crate::core::json::Json;
use crate::core::paths;

const USAGE: &str = "usage: ws claude-settings [--compare | --keep-rules <state> | \
                     --drop-rules <state> | --adopt-rules <state>]";

/// What is asked for.
pub enum Asked {
    Merge(Option<Answer>),
    Compare,
}

/// What the words ask for. `Err` is misuse, which is said: nothing was read by then.
pub fn asked(words: &[OsString]) -> Result<Asked, ExitCode> {
    let words: Vec<_> = words.iter().map(|word| word.to_str()).collect();
    let (decision, state) = match words[..] {
        [] => return Ok(Asked::Merge(None)),
        [Some("--compare")] => return Ok(Asked::Compare),
        [Some("--keep-rules"), Some(state)] => (Decision::Keep, state),
        [Some("--drop-rules"), Some(state)] => (Decision::Drop, state),
        [Some("--adopt-rules"), Some(state)] => (Decision::Adopt, state),
        _ => (Decision::Keep, ""),
    };
    let is_digit = |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    if state.len() != 8 || !state.bytes().all(is_digit) {
        let _ = writeln!(io::stderr(), "{USAGE}");
        return Err(ExitCode::from(2));
    }
    let state = state.to_owned();
    Ok(Asked::Merge(Some(Answer { decision, state })))
}

pub fn main(asked: &Asked) -> ExitCode {
    let places = || {
        Ok::<_, anyhow::Error>(Places {
            repo: paths::repo()?,
            home: paths::home()?,
            state: paths::state_dir()?,
        })
    };
    let places = match places() {
        Ok(places) => places,
        Err(why) => {
            tell(&format!("{why:#}"));
            return ExitCode::FAILURE;
        }
    };
    let ended = match asked {
        Asked::Compare => compare(&places).map(|compared| say_compared(&compared)),
        Asked::Merge(answer) => {
            run(&places, answer.as_ref()).map(|merged| say_merged(&places, &merged, answer))
        }
    };
    match ended {
        Ok(status) => ExitCode::from(status),
        Err(failure) => {
            failure.notes.iter().for_each(|note| tell(note));
            tell(&failure.to_string());
            ExitCode::FAILURE
        }
    }
}

fn tell(line: &str) {
    let _ = writeln!(io::stderr(), "ws: {line}");
}

/// What was done is done, whoever reads of it: that the output is closed (`head`) is no failure.
/// What cannot be written for another reason is told.
fn say(line: &str) {
    match writeln!(io::stdout(), "{line}") {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            tell(&format!("the output cannot be written ({error}): {line}"));
        }
        _ => {}
    }
}

/// What a merge or a decision came to, and the exit status.
fn say_merged(places: &Places, merged: &Merged, answer: &Option<Answer>) -> u8 {
    let file = places.home.join(".claude").join("settings.json");
    let shown = file.display();
    if merged.written {
        let changed = match (&merged.copy, merged.changed) {
            (None, _) => "made, with what the repository gives it".to_owned(),
            (_, 0) => "merged. Nothing that was in it is another now".to_owned(),
            (_, changed) => {
                format!("merged. {changed} of the values in it are others now, or gone")
            }
        };
        say(&format!(
            "{shown}: {changed}{}",
            said_of_lists(&merged.lists)
        ));
    }
    let was_there: usize = merged.lists.iter().map(|list| list.there.len()).sum();
    let begun = match merged.began {
        Began::Recorded => None,
        Began::First => Some(
            "This is the first merge here: a record of whose permission rule is whose is begun"
                .into(),
        ),
        Began::Unfinished => Some(
            "The first merge with this record had not come to its end: this one goes on from there"
                .into(),
        ),
        Began::Recovered(why) => Some(format!(
            "The record of whose permission rule is whose was {why}: a new one is begun"
        )),
    };
    let is_adoption = matches!(answer, Some(answer) if answer.decision == Decision::Adopt);
    if let Some(begun) = begun.as_ref().filter(|_| !is_adoption) {
        say(&format!(
            "{begun}. {was_there} of the repository's rules were in the settings before it, and \
             count as nobody's"
        ));
    }
    if let Some(copy) = merged.copy.as_ref().filter(|_| merged.written) {
        say(&format!(
            "What it was is in {}. To go back to that, close Claude Code and run{IN_SHELL} `{}`",
            copy.display(),
            put_back(copy, &file)
        ));
    }
    if !is_adoption && (begun.is_some() || merged.written && merged.copy.is_some()) {
        say(&format!(
            "Permission rules that the repository has dropped can have stayed, or come back with \
             an old file, and ws does not know them: {REVIEW}"
        ));
    }
    match (merged.applied, is_adoption) {
        (Some(true), true) => say(&format!(
            "Recorded: the repository's rules that are in {shown} count as ws's from now on. \
             Nothing in the settings was changed"
        )),
        (Some(true), false) => say("What you decided about the permission rules is done"),
        _ => {}
    }
    if merged.behind {
        say("An ordinary `ws claude-settings` has something to do");
    }
    merged.notes.iter().for_each(|note| tell(note));
    let is_object = can_have_lists(&merged.value);
    let waits = !is_object || merged.lists.iter().any(|list| list.waits.is_some());
    let is_open = |list: &List| matches!(list.waits, Some(Unclear::Rules(_)));
    let is_open = merged.lists.iter().any(is_open);
    if merged.applied == Some(false) {
        tell(&match &merged.state {
            None => "what you decided was not done, or may not be recorded: a decision is about \
                     the settings and the record of them that a merge leaves, and ws does not \
                     have those two now"
                .to_owned(),
            Some(state) if !is_open && !is_adoption => format!(
                "nothing waits for a decision now: there was no rule to keep or to remove, or \
                 that was done before. The state is {state}"
            ),
            Some(state) => format!(
                "what you decided was not done now: the rules, or what ws knows of them, are not \
                 those that it was about (or not any more: it can have been done before). The \
                 state is {state}"
            ),
        });
    }
    if let Err(why) = &merged.question {
        tell(&format!(
            "the file with what is asked can be missing, or be from before this run: {why}"
        ));
    }
    if waits {
        ask(merged, &file, is_object);
    }
    let stopped = guards(&places.home, &merged.value, &merged.enforced);
    for why in &stopped {
        tell(&format!(
            "do not count on the hooks that guard Claude Code: {why}"
        ));
    }
    match (stopped.is_empty(), waits || merged.applied == Some(false)) {
        (false, _) => 3,
        (true, true) => 4,
        (true, false) => 0,
    }
}

/// Whether the permissions of these settings are an object, or are still to be made.
fn can_have_lists(settings: &Json) -> bool {
    matches!(settings.get("permissions"), None | Some(Json::Object(_)))
}

/// The command that puts a copy in the settings' place.
fn put_back(copy: &Path, file: &Path) -> String {
    let command = if cfg!(windows) {
        "Copy-Item -LiteralPath"
    } else {
        "cp"
    };
    format!("{command} {} {}", quoted(copy), quoted(file))
}

/// ". Permission rules (allow): 3 added, 1 removed, 5 of your own kept", for each list in which
/// something was done.
fn said_of_lists(lists: &[List; 3]) -> String {
    let done = LISTS.iter().zip(lists);
    let done = done.filter(|(_, list)| list.added + list.removed > 0);
    let said = done.map(|(name, list)| {
        let (added, removed, kept) = (list.added, list.removed, list.kept);
        format!(
            ". Permission rules ({name}): {added} added, {removed} removed, {kept} of your own kept"
        )
    });
    said.collect()
}

/// Which lists wait, for what, and the ways out.
fn ask(merged: &Merged, file: &Path, is_object: bool) {
    let misshapen = |what: &str, why: &str| {
        tell(&format!(
            "`{what}` waits as it is: it is not {why}. Put that right in {}. What is in it then \
             can be asked about, also rules that ws has put there",
            file.display()
        ));
    };
    if !is_object {
        let why = "an object, and nothing that the repository has for it was put in";
        misshapen("permissions", why);
    }
    let mut unclear = 0;
    for (name, list) in LISTS.iter().zip(&merged.lists) {
        match &list.waits {
            Some(Unclear::Rules(rules)) => {
                unclear += rules.len();
                tell(&format!(
                    "`permissions.{name}` waits as it is: {} of its rules can be yours, or ones \
                     that the repository has dropped",
                    rules.len()
                ));
            }
            Some(Unclear::NotAList) if is_object => {
                misshapen(&format!("permissions.{name}"), "a list of texts");
            }
            _ => {}
        }
    }
    if let (Some(state), true) = (&merged.state, unclear > 0) {
        // (Where that file could not be written, that is said already.)
        let place = merged.question.as_ref().map_or(String::new(), |question| {
            format!("those rules are in {}. ", question.display())
        });
        tell(&format!(
            "{place}`ws claude-settings --keep-rules {state}` keeps them all as yours, `ws \
             claude-settings --drop-rules {state}` removes them all. To keep only some, delete \
             the others from {} yourself, run `ws claude-settings`, and keep the rest by the \
             state that it names then",
            file.display()
        ));
    }
}

/// Each rule at its first place.
fn once(rules: &[Rule]) -> Vec<&Rule> {
    let is_first = |(n, rule): &(usize, &Rule)| !rules[..*n].contains(rule);
    let first = rules.iter().enumerate().filter(is_first);
    first.map(|(_, rule)| rule).collect()
}

/// What `--compare` says, and its status. (The guards are no part of it.)
fn say_compared(compared: &Compared) -> u8 {
    let live = rules::lists(compared.live.get("permissions"));
    let is_object = can_have_lists(&compared.live);
    if compared.refused.is_some() {
        say("A merge refuses as things are. What follows is what it would do otherwise");
    }
    if !is_object {
        say("permissions: what the settings have is not an object, and waits");
    }
    for (n, list) in compared.lists.iter().enumerate() {
        let (name, named) = (LISTS[n], compared.repo[n].as_deref());
        if !is_object || named.is_none() && live[n].is_none() {
            continue;
        }
        let Some(has) = rules::texts(live[n]) else {
            let then = list.waits.as_ref().map_or("stays", |_| "waits");
            say(&format!(
                "permissions.{name}: what the settings have is not a list of texts, and {then}"
            ));
            continue;
        };
        if list.rules.is_none() && list.waits.is_none() {
            say(&format!(
                "permissions.{name}: the repository names none, and a merge leaves the {} that \
                 the settings have",
                has.len()
            ));
            continue;
        }
        let named = once(named.unwrap_or_default());
        let ours: Vec<_> = named.iter().filter(|rule| has.contains(rule)).collect();
        let theirs = once(&has);
        let theirs: Vec<_> = theirs.iter().filter(|rule| named.contains(rule)).collect();
        let (both, before) = (ours.len(), list.there.len());
        let order = if ours == theirs {
            "the same"
        } else {
            "another"
        };
        let then = match &list.waits {
            Some(Unclear::Rules(rules)) => format!(
                "{} can be yours or ones that the repository has dropped, and the list waits",
                rules.len()
            ),
            _ => format!(
                "a merge adds {}, removes {}, and keeps {} of your own",
                list.added, list.removed, list.kept
            ),
        };
        say(&format!(
            "permissions.{name}: the repository names {}, the settings have {}. {both} are in \
             both, in {order} order: {} known to be from ws, {before} that were there before. \
             Then: {then}",
            named.len(),
            has.len(),
            both - before
        ));
    }
    say(&match compared.began {
        Began::Recorded => "ws has a record of whose rule is whose".to_owned(),
        Began::Unfinished => "The first merge with the record did not come to its end".into(),
        Began::First => "There was no merge here yet: the next one is the first".into(),
        Began::Recovered(why) => {
            format!("The record of whose rule is whose is {why}: the next merge begins one")
        }
    });
    if let Some(state) = &compared.state {
        let question = compared.question.display();
        say(&match compared.is_current {
            true => format!("The state is {state}. What is asked is in {question}"),
            false => format!(
                "The state is {state}. {question} is not about that, or cannot be read: `ws \
                 claude-settings` writes it"
            ),
        });
    }
    let has = if compared.behind {
        "something"
    } else {
        "nothing"
    };
    say(&format!("`ws claude-settings` has {has} to do"));
    if let Some(refused) = &compared.refused {
        tell(&refused.to_string());
        return 1;
    }
    match !is_object || compared.lists.iter().any(|list| list.waits.is_some()) {
        true => 4,
        false => 0,
    }
}
