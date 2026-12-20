//! Carrying out a validated plan, in order, through one narrow door to the world.
//!
//! `carry_out` takes a `Plan` by value: the only thing that makes one is
//! `plan::validate`. It has no entry that takes a command line.
//!
//! Everything that changes anything goes through `Effects`: the registry's transaction,
//! the hand-back to the shell, a program started, a file written, a line said. The real
//! one (`Host`) does them; a test's records them in the order they were asked for and
//! answers as it is told to, which is how the order of effects is held directly: the
//! registry before any session, nothing after a registry that could not be written,
//! nothing typed before a creation succeeded.
//!
//! Between `validate` and here things can change: a directory removed, a session ended or
//! started by someone else. Before each consequential step what it rests on is looked at
//! again where that can be done (`still_a_directory`, and for sessions a fresh query).
//! That narrows the gap between deciding and doing; it does not close it, and nothing
//! here says it does.
//!
//! The registry's transaction (`Effects::record`) is the one step made under the registry's
//! lock (`workspace::lock`, stage 2.6d): taken there, and let go before it returns. Inside
//! it, before the registry is read, the directory and the caller's own question (`still`:
//! for a picked row, that it is still the directory listed) are asked again; what holds
//! sessions is asked before it, and nothing is started, typed, attached to or handed back
//! until it has returned.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use super::{Already, Directory, Entry, HcAttach, HcCreate, Inner, Plan, Tab, ZellijCreate};
use crate::core::{handback, process, term, time};
use crate::workspace::json::{self, Json};
use crate::workspace::lock;
use crate::workspace::registry::{self, Registry};
use crate::workspace::sessions::{self, Live, Mux};

/// The caller's own question, asked again from inside the registry's transaction: `Err`
/// refuses the open there, said, with nothing done.
pub type Still<'a> = &'a mut dyn FnMut() -> Result<(), String>;

/// The one door to the world. Each method is one effect or one read-only look.
pub trait Effects {
    /// A line on standard output.
    fn say(&mut self, line: &str);
    /// `ws: <line>` on standard error: something was stopped.
    fn fail(&mut self, line: &str);
    /// Record the workspace in the registry: the whole transaction, under the registry's
    /// lock (`lock::take` in the state directory, then `registry::write`). With the lock
    /// held and before the registry is read, `still_a_directory(directory)` and `still` are
    /// asked again; either failing is the refusal (`no_longer_a_directory` for the first).
    /// `also` is other text established to be this same directory; `free` is asked about
    /// the registry on every read the writer makes. The lock is let go before this returns.
    fn record(
        &mut self,
        session: &str,
        path: &str,
        also: &[String],
        directory: &Path,
        still: Still<'_>,
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String>;
    /// Hand a `cd` back to the calling shell.
    fn hand_back_cd(&mut self, directory: &str) -> Result<(), String>;
    /// Whether the directory is (still) there. Read-only.
    fn still_a_directory(&mut self, path: &Path) -> bool;
    /// Start a program with this argv, its input and output the person's own, and wait:
    /// its exit status (127 when it could not be started). `env` is set for it on top of
    /// this program's own environment.
    fn run(&mut self, argv: &[String], cwd: Option<&Path>, env: &[(String, String)]) -> i32;
    /// Write a file under the state directory (a session's generated layout), whole.
    fn write(&mut self, file: &Path, text: &str) -> Result<(), String>;
    /// The project's own mise tasks, to list. Read-only (`mise tasks ls --local --json`).
    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String);
    /// What is live now in what holds workspaces. Read-only; asked again before a
    /// session is made or attached to.
    fn live(&mut self, mux: Mux) -> Live;
    /// Start a program and take what it prints: for the one that makes a session (its
    /// answer says which terminal it made) and the one that types a line into it. At
    /// most `seconds`.
    fn capture(&mut self, argv: &[String], seconds: u64) -> Captured;
    /// Give this process over to a program (attach to a session): it does not come back
    /// but to say the program could not be started, or, where processes are not replaced
    /// (Windows, `WS_NO_EXEC=1`), with its exit status.
    fn hand_over(&mut self, argv: &[String], cwd: &Path, env: &[(String, String)]) -> i32;
}

/// What a captured program came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Captured {
    pub code: i32,
    pub out: String,
    pub err: String,
}

/// What `carry_out` came to: the exit status.
pub type Outcome = i32;

/// Carry out a plan, with nothing of the caller's own to ask again. Returns the exit status.
pub fn carry_out(plan: Plan, effects: &mut dyn Effects) -> Outcome {
    carry_out_with(plan, &mut || Ok(()), effects)
}

/// Carry out a plan; `still` is the caller's own question (`open::open_project`'s), asked
/// again from inside the registry's transaction. Returns the exit status.
pub fn carry_out_with(plan: Plan, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    match plan.0 {
        Inner::Directory(plan) => directory(plan, still, effects),
        Inner::Tab(plan) => tab(plan, still, effects),
        Inner::Already(plan) => already(plan, still, effects),
        Inner::HcCreate(plan) => hc_create(plan, still, effects),
        Inner::HcAttach(plan) => hc_attach(plan, still, effects),
        Inner::ZellijCreate(plan) => zellij_create(plan, still, effects),
        Inner::ZellijAttach(plan) => zellij_existing(
            &plan.entry,
            &plan.path,
            &plan.notes,
            plan.editor.as_deref(),
            plan.inside,
            "running",
            still,
            effects,
        ),
        Inner::ZellijResurrect(plan) => zellij_existing(
            &plan.entry,
            &plan.path,
            &plan.notes,
            plan.editor.as_deref(),
            plan.inside,
            "exited",
            still,
            effects,
        ),
    }
}

/// The registry: the first thing that is changed, for every kind, after what the plan
/// rests on has been looked at once more (the directory is still one; the session is
/// still what it was), and before anything else is done: an open that cannot be recorded
/// does nothing else. Under the registry's lock the directory (`directory`) and `still`
/// are asked once more before the registry is read. `false`: it was said, and nothing
/// more is to be done.
fn record(entry: &Entry, directory: &Path, still: Still<'_>, effects: &mut dyn Effects) -> bool {
    let free = |registry: Option<&Registry>| entry.free_in(registry);
    match effects.record(
        &entry.session,
        &entry.path,
        &entry.also,
        directory,
        still,
        &free,
    ) {
        Ok(()) => true,
        Err(why) => {
            effects.fail(&why);
            false
        }
    }
}

/// What is said when the directory an open rests on is no longer one.
pub fn no_longer_a_directory(path: &Path) -> String {
    format!(
        "{} was a directory a moment ago and is not one now. Nothing was recorded or done",
        path.display()
    )
}

fn gone(path: &Path, effects: &mut dyn Effects) -> Outcome {
    effects.fail(&no_longer_a_directory(path));
    1
}

fn directory(plan: Directory, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    if !record(&plan.entry, &plan.path, still, effects) {
        return 1;
    }
    let path = &plan.entry.path;
    if plan.no_tab {
        effects.say(
            "ws: no WezTerm or Windows Terminal session to open a tab in; changing directory instead",
        );
    }
    if plan.hand_back {
        if let Err(why) = effects.hand_back_cd(path) {
            effects.fail(&format!(
                "could not tell the shell to change directory ({why}). The workspace was \
                 recorded; this shell is where it was"
            ));
            return 1;
        }
    } else {
        effects.say(&format!("cd {}", process::shell_join(&[path.as_str()])));
    }
    effects.say(&format!(
        "{}: {path}  ({}; this shell is now in the project)",
        plan.label, plan.why
    ));
    if let Some(editor) = &plan.editor {
        effects.say(&format!("  editor for this project: {editor}"));
    }
    let (tasks, trust) = effects.tasks(&plan.path);
    if !tasks.is_empty() {
        let names: Vec<&str> = tasks
            .iter()
            .take(12)
            .map(|(name, _)| name.as_str())
            .collect();
        effects.say(&format!("  tasks: {}  (mise run <task>)", names.join(", ")));
    } else if !trust.is_empty() {
        effects.say(&format!("  tasks: {trust}"));
    }
    if let Some(task) = &plan.unrun {
        effects.say(&unrun(task, "no session was created"));
    }
    0
}

/// `--run` named a task and this form of `open` starts nothing: said, never dropped
/// without a word.
fn unrun(task: &str, why: &str) -> String {
    format!(
        "  --run {task}: not started ({why}); run it with: {}",
        process::shell_join(&["mise", "run", task])
    )
}

fn tab(plan: Tab, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    if !record(&plan.entry, &plan.path, still, effects) {
        return 1;
    }
    if let Some(task) = &plan.unrun {
        effects.say(&unrun(task, "a tab is opened with its shell only"));
    }
    effects.run(&plan.argv, None, &[])
}

fn already(plan: Already, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    // (What is live is not asked again: this terminal being the session is this
    // process's own environment, which does not change under it.)
    let path = Path::new(&plan.entry.path);
    if !effects.still_a_directory(path) {
        return gone(path, effects);
    }
    if !record(&plan.entry, path, still, effects) {
        return 1;
    }
    effects.say(&plan.line);
    if let Some(task) = &plan.unrun {
        effects.say(&unrun(task, "this terminal is the workspace already"));
    }
    0
}

/// Which terminal `hc run` made, from what it printed when asked for JSON: herdr-core's
/// `RunResult` (0.1.22, `schema/hc.openrpc.json`), whose `address` is "this terminal
/// forever on this core". Read strictly, and believed only when everything in it that
/// identifies the terminal agrees:
///
/// - the answer is one JSON object, with no member written twice (the strict reader);
/// - `address` is text of this core's own form (`sessions::local_address`: this run asked
///   for no other machine, so `machine/t7` contradicts it);
/// - `name`, when it is there, is the name this run asked for;
/// - that address is not the address or the name of a terminal that was live just
///   before this run made its own (`before`): an address is one terminal's for ever, and
///   `hc attach t7` with a terminal named `t7` would have two readings.
///
/// `Err` is what is wrong, for the person. Nothing is typed into or attached to a
/// terminal whose identity was not established this way, and its name is never used in
/// its place.
fn made_terminal(
    out: &str,
    name: &str,
    before: &BTreeMap<String, sessions::Session>,
) -> Result<(String, Json), String> {
    let doc = json::read(out.trim()).map_err(|why| format!("its answer is not JSON ({why})"))?;
    if !matches!(doc, Json::Object(_)) {
        return Err("its answer is not a JSON object".to_string());
    }
    let address = match doc.get("address") {
        Some(Json::String(address)) => address.clone(),
        Some(_) => return Err("the address in its answer is not text".to_string()),
        None => return Err("its answer has no address".to_string()),
    };
    if !sessions::local_address(&address) {
        return Err(format!(
            "the address in its answer ({address:?}) is not a terminal's address on this core"
        ));
    }
    match doc.get("name") {
        None | Some(Json::Null) => {}
        Some(Json::String(said)) if said == name => {}
        Some(Json::String(said)) => {
            return Err(format!(
                "its answer is about a terminal named {said:?}, not {name}"
            ));
        }
        Some(_) => return Err("the name in its answer is not text".to_string()),
    }
    if let Some((other, _)) = before.iter().find(|(_, live)| live.address == address) {
        return Err(format!(
            "the address in its answer ({address}) is the terminal {other}'s, which was \
             there before"
        ));
    }
    if before.contains_key(&address) {
        return Err(format!(
            "a terminal named {address} is live, so `{address}` could mean either"
        ));
    }
    Ok((address, doc))
}

/// The shell `hc run` says it started (`argv` of its answer), held to what herdr-core's
/// configuration said it would start: the same one of the five, as an ordinary login or
/// interactive shell. `Err`: why a line is not typed (no `argv`, one that is not a list
/// of text, another program, arguments that make it something else).
fn made_shell(doc: &Json, expected: &str) -> Result<(), String> {
    let Some(Json::Array(argv)) = doc.get("argv") else {
        return Err("its answer does not say what it started".to_string());
    };
    let mut words = Vec::with_capacity(argv.len());
    for word in argv {
        match word {
            Json::String(word) => words.push(word.as_str()),
            _ => return Err("what it says it started is not a list of words".to_string()),
        }
    }
    match sessions::posix_shell(&words, true) {
        Ok(shell) if shell == expected => Ok(()),
        Ok(shell) => Err(format!(
            "it started {shell}, and herdr-core's config names {expected}"
        )),
        Err(sessions::Shell::Other(shell)) => Err(format!(
            "it started {shell}, not the shell herdr-core's config names ({expected})"
        )),
        Err(sessions::Shell::Unknown(why)) => Err(why),
        Err(sessions::Shell::Posix(_)) => unreachable!("an error is never a shell"),
    }
}

/// How long `hc run` and each `hc send` of a creation may take.
const CREATE_SECONDS: u64 = 30;
/// The status of a captured program that was stopped at its deadline (`Effects::capture`).
/// A program that itself ends with 124 is read the same way: "may or may not" is then
/// more cautious than it need be, never less.
pub const TIMED_OUT: i32 = 124;

fn hc_create(plan: HcCreate, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    // Looked at again: the plan was made for a name that was not live.
    let before = match effects.live(Mux::Hc) {
        Live::Known(live) if !live.contains_key(&plan.name) => live,
        Live::Known(_) => {
            effects.fail(&format!(
                "a herdr-core terminal named {} appeared while this was being opened: it \
                 was not made by this run. Nothing was recorded, created, typed or \
                 attached to; run ws open again",
                plan.name
            ));
            return 1;
        }
        Live::Unknown(why) => {
            effects.fail(&format!(
                "{why}. Nothing was recorded, created or attached to"
            ));
            return 1;
        }
    };
    if !record(&plan.entry, &plan.path, still, effects) {
        return 1;
    }
    for note in &plan.notes {
        effects.say(note);
    }
    let path = &plan.entry.path;
    effects.say(&format!(
        "creating {} in {path}: a herdr-core shell (ctrl+\\ detaches; it keeps running)",
        plan.name
    ));
    // Asked for its answer as JSON, always: the terminal is typed into and attached to
    // by the address in that answer, and `run` prints text when piped unless asked
    // (herdr-core 0.1.22, docs/commands.md: "--json (default when piped; run and read
    // print text)"; `hc run`'s own `--json`).
    let argv: Vec<String> = [
        "hc",
        "run",
        "--bg",
        "--keep",
        "--no-parent",
        "--json",
        "--name",
        &plan.name,
        "--cwd",
        path,
    ]
    .map(str::to_string)
    .to_vec();
    let made = effects.capture(&argv, CREATE_SECONDS);
    if made.code == TIMED_OUT {
        // Stopped at the deadline: what the core did with the request is not known.
        effects.fail(&format!(
            "hc run did not answer in {CREATE_SECONDS} s. The shell {} may or may not have \
             been made; nothing was typed into it and it was not attached to. Run ws open \
             again: it attaches to the shell if it is there",
            plan.name
        ));
        return 1;
    }
    if made.code != 0 {
        let said = if made.err.trim().is_empty() {
            made.out.trim()
        } else {
            made.err.trim()
        };
        effects.fail(&format!("hc run failed: {said}"));
        return 1;
    }
    // From here the terminal is this run's only by the address in this answer: never by
    // its name, which something else can hold a moment later.
    let (address, answer) = match made_terminal(&made.out, &plan.name, &before) {
        Ok(made) => made,
        Err(why) => {
            effects.fail(&format!(
                "hc run reported success for the shell {}, and which terminal it made is \
                 not established: {why}. Nothing was typed into it and it was not attached \
                 to (not by its name either: the name is not proof of the terminal). A \
                 shell of that name is probably running: look with `hc ls`, and `ws open` \
                 attaches to it",
                plan.name
            ));
            return 1;
        }
    };
    if !plan.typed.is_empty() {
        let expected = plan.shell.as_deref().unwrap_or_default();
        if let Err(why) = made_shell(&answer, expected) {
            effects.fail(&format!(
                "hc run made the shell {} (terminal {address}), and what runs in it is not \
                 established to be the shell the lines were written for: {why}. Nothing \
                 was typed into it and it was not attached to. The shell is running: `ws \
                 open` attaches to it",
                plan.name
            ));
            return 1;
        }
        for (done, line) in plan.typed.iter().enumerate() {
            effects.say(&format!("  types: {line}"));
            let sent = effects.capture(
                &["hc", "send", &address, line].map(str::to_string),
                CREATE_SECONDS,
            );
            if sent.code == TIMED_OUT {
                effects.fail(&format!(
                    "hc send did not answer in {CREATE_SECONDS} s: that line may or may not \
                     have been typed into {address}. The shell {} was created; {done} of {} \
                     lines are known to have been typed; it was not attached to. `ws open` \
                     attaches to it",
                    plan.name,
                    plan.typed.len()
                ));
                return 1;
            }
            if sent.code != 0 {
                let said = [sent.err.trim(), sent.out.trim()]
                    .into_iter()
                    .find(|said| !said.is_empty())
                    .map_or(format!("exit {}", sent.code), str::to_string);
                effects.fail(&format!(
                    "that line could not be typed into {address} ({said}). The shell {} \
                     was created; {done} of {} lines were typed; it was not attached to. \
                     `ws open` attaches to it",
                    plan.name,
                    plan.typed.len()
                ));
                return 1;
            }
        }
    }
    // Attached to by that same address.
    effects.hand_over(
        &["hc", "attach", "--history", "1000", &address].map(str::to_string),
        &plan.path,
        &[],
    )
}

fn hc_attach(plan: HcAttach, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    // Looked at again: the terminal the plan was made for is still that terminal.
    match effects.live(Mux::Hc) {
        // ... and its address is still not also another live terminal's name (asked when
        // the plan was made, and again of this listing).
        Live::Known(live) if plan.name != plan.address && live.contains_key(&plan.address) => {
            effects.fail(&format!(
                "a live herdr-core terminal is now named {0}, which is also the address of \
                 {1}: `hc attach {0}` could mean either. Nothing was recorded or attached \
                 to. Attach to it yourself (hc attach {1})",
                plan.address, plan.name
            ));
            return 1;
        }
        Live::Known(live)
            if live
                .get(&plan.name)
                .is_some_and(|session| session.address == plan.address) => {}
        Live::Known(live) => {
            let now = match live.get(&plan.name) {
                Some(session) => format!(
                    "the name is now terminal {} (it was {})",
                    session.address, plan.address
                ),
                None => "it is no longer live".to_string(),
            };
            effects.fail(&format!(
                "the herdr-core shell {} changed while this was being opened: {now}. \
                 Nothing was recorded and it was not attached to; run ws open again",
                plan.name
            ));
            return 1;
        }
        Live::Unknown(why) => {
            effects.fail(&format!("{why}. Nothing was recorded or attached to"));
            return 1;
        }
    }
    if !record(&plan.entry, &plan.path, still, effects) {
        return 1;
    }
    for note in &plan.notes {
        effects.say(note);
    }
    // By the address that was validated and just seen again, never by the name: a name
    // given to another terminal after that look does not move the attach to it.
    effects.hand_over(
        &["hc", "attach", "--history", "1000", &plan.address].map(str::to_string),
        &plan.path,
        &[],
    )
}

/// `EDITOR` and `VISUAL` for a session, when the person named an editor.
fn editor_env(editor: Option<&str>) -> Vec<(String, String)> {
    match editor {
        Some(editor) => vec![
            ("EDITOR".to_string(), editor.to_string()),
            ("VISUAL".to_string(), editor.to_string()),
        ],
        None => Vec::new(),
    }
}

fn zellij_create(plan: ZellijCreate, still: Still<'_>, effects: &mut dyn Effects) -> Outcome {
    if !effects.still_a_directory(&plan.path) {
        return gone(&plan.path, effects);
    }
    let name = &plan.entry.session;
    // Looked at again: the plan was made for a name with no session.
    match effects.live(Mux::Zellij) {
        Live::Known(live) if !live.contains_key(name) => {}
        Live::Known(_) => {
            effects.fail(&format!(
                "a zellij session named {name} appeared while this was being opened: it \
                 was not made by this run. Nothing was recorded, created or attached to; \
                 run ws open again"
            ));
            return 1;
        }
        Live::Unknown(why) => {
            effects.fail(&format!(
                "{why}. Nothing was recorded, created or attached to"
            ));
            return 1;
        }
    }
    if !record(&plan.entry, &plan.path, still, effects) {
        return 1;
    }
    if let Some((file, text)) = &plan.generated
        && let Err(why) = effects.write(file, text)
    {
        effects.fail(&format!(
            "the session's layout could not be written ({}: {why}). The workspace was \
             recorded; no session was created",
            file.display()
        ));
        return 1;
    }
    effects.say(&format!(
        "creating {name} in {} with the {} layout",
        plan.entry.path, plan.layout
    ));
    for (pane, argv) in &plan.starts {
        effects.say(&format!(
            "  {pane} pane starts: {}",
            process::shell_join(argv)
        ));
    }
    let env = editor_env(plan.editor.as_deref());
    if plan.inside {
        let made = effects.run(
            &[
                "zellij",
                "attach",
                "--create-background",
                name,
                "options",
                "--default-layout",
                &plan.layout_arg,
            ]
            .map(str::to_string),
            Some(&plan.path),
            &env,
        );
        if made != 0 {
            effects.fail(&format!(
                "zellij did not create {name} in the background (exit {made}); it was not \
                 switched to"
            ));
            return made;
        }
        let switched = effects.run(
            &["zellij", "action", "switch-session", name].map(str::to_string),
            Some(&plan.path),
            &env,
        );
        if switched != 0 {
            effects.say(&format!(
                "ws: {name} was created in the background, and zellij could not switch to \
                 it (exit {switched}); detach (Ctrl+S, then d) and run ws open again"
            ));
        }
        return switched;
    }
    effects.hand_over(
        &[
            "zellij",
            "--session",
            name,
            "--new-session-with-layout",
            &plan.layout_arg,
        ]
        .map(str::to_string),
        &plan.path,
        &env,
    )
}

/// Attach to a running session, or resurrect an exited one: the same command to zellij
/// (it decides which from what the session is), and nothing else. `was` is the state
/// the plan was made for.
#[allow(clippy::too_many_arguments)]
fn zellij_existing(
    entry: &Entry,
    path: &Path,
    notes: &[String],
    editor: Option<&str>,
    inside: bool,
    was: &str,
    still: Still<'_>,
    effects: &mut dyn Effects,
) -> Outcome {
    if !effects.still_a_directory(path) {
        return gone(path, effects);
    }
    let name = &entry.session;
    // Looked at again: the session is still there and still what the plan was made for.
    match effects.live(Mux::Zellij) {
        Live::Known(live) if live.get(name).is_some_and(|session| session.state == was) => {}
        Live::Known(live) => {
            let now = match live.get(name) {
                Some(session) => format!("it is now {} (it was {was})", session.state),
                None => "it is no longer there".to_string(),
            };
            effects.fail(&format!(
                "the zellij session {name} changed while this was being opened: {now}. \
                 Nothing was recorded and it was not attached to; run ws open again"
            ));
            return 1;
        }
        Live::Unknown(why) => {
            effects.fail(&format!("{why}. Nothing was recorded or attached to"));
            return 1;
        }
    }
    if !record(entry, path, still, effects) {
        return 1;
    }
    for note in notes {
        effects.say(note);
    }
    let env = editor_env(editor);
    if inside {
        let switched = effects.run(
            &["zellij", "action", "switch-session", name].map(str::to_string),
            Some(path),
            &env,
        );
        if switched != 0 {
            effects.say(&format!(
                "ws: couldn't switch to {name} from inside zellij; detach (Ctrl+S, then d) \
                 and run ws open again"
            ));
        }
        return switched;
    }
    effects.hand_over(&["zellij", "attach", name].map(str::to_string), path, &env)
}

/// The real world.
pub struct Host;

impl Effects for Host {
    fn say(&mut self, line: &str) {
        use std::io::Write;
        // A reader that has gone away is not this program's failure.
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    fn fail(&mut self, line: &str) {
        term::fail(line);
    }

    fn record(
        &mut self,
        session: &str,
        path: &str,
        also: &[String],
        directory: &Path,
        still: Still<'_>,
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String> {
        let state = crate::core::paths::state_dir().map_err(|error| error.to_string())?;
        // Held until this returns: nothing is started, typed, attached to or handed back
        // while it is.
        let guard = lock::take(&state)?;
        // With the lock held and before the registry is read: what the open rests on.
        if !self.still_a_directory(directory) {
            return Err(no_longer_a_directory(directory));
        }
        still()?;
        let written = registry::write(
            &guard,
            session,
            path,
            also,
            &time::now_iso(),
            free,
            &mut |_| {},
        );
        drop(guard);
        written
    }

    fn hand_back_cd(&mut self, directory: &str) -> Result<(), String> {
        match handback::hand_back("cd", directory) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the shell gave no file to answer in".to_string()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn still_a_directory(&mut self, path: &Path) -> bool {
        path.is_dir()
    }

    fn write(&mut self, file: &Path, text: &str) -> Result<(), String> {
        crate::core::fs::atomic_write(file, text.as_bytes(), None)
            .map_err(|error| error.to_string())
    }

    fn run(&mut self, argv: &[String], cwd: Option<&Path>, env: &[(String, String)]) -> i32 {
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]).envs(env.iter().cloned());
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        for name in crate::core::process::LEGACY_HAND_OFF_ENV {
            command.env_remove(name);
        }
        match command.status() {
            Ok(status) => status_code(status),
            Err(error) => {
                term::fail(&format!("could not start {}: {error}", argv[0]));
                i32::from(process::NOT_FOUND)
            }
        }
    }

    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String) {
        crate::workspace::open::project_tasks(path)
    }

    fn live(&mut self, mux: Mux) -> Live {
        sessions::query(mux)
    }

    fn capture(&mut self, argv: &[String], seconds: u64) -> Captured {
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        for name in crate::core::process::LEGACY_HAND_OFF_ENV {
            command.env_remove(name);
        }
        let ran = crate::palette::catalog::run_within(
            command,
            &argv[0],
            std::time::Duration::from_secs(seconds),
        );
        // The runner's own words for a deadline name another limit: this one's are said.
        let err = if ran.code == TIMED_OUT {
            format!("did not answer in {seconds} s")
        } else {
            ran.err
        };
        Captured {
            code: ran.code,
            out: ran.out,
            err,
        }
    }

    fn hand_over(&mut self, argv: &[String], cwd: &Path, env: &[(String, String)]) -> i32 {
        // What was said so far is on its way before this process is another program.
        {
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
        if cfg!(windows) || std::env::var_os("WS_NO_EXEC").is_some_and(|value| value == "1") {
            return self.run(argv, Some(cwd), env);
        }
        let mut command = Command::new(&argv[0]);
        command
            .args(&argv[1..])
            .current_dir(cwd)
            .envs(env.iter().cloned());
        for name in crate::core::process::LEGACY_HAND_OFF_ENV {
            command.env_remove(name);
        }
        let _ = process::hand_over(command, Path::new(&argv[0]));
        // (Only when it could not be started: `process::hand_over` has said so.)
        i32::from(process::NOT_FOUND)
    }
}

/// A program's exit status as a shell reports it: its code, or 128 and its signal.
pub(crate) fn status_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}
