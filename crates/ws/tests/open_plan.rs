//! Stage 2.4b: what an open will do is decided whole before anything is done, and then
//! done in an order that is held here directly.
//!
//! `plan::validate` is a function of facts: every decision and every refusal below is
//! made with no process started and no file touched. `execute::carry_out` is given a
//! recorder in place of the world, which writes down each effect in the order it was
//! asked for and answers as the test tells it to: that is how "validation before any
//! write", "nothing after a registry that could not be written" and the rest are shown,
//! which the Python's transcripts cannot show (they do not hold the order between
//! programs).
//!
//! Nothing here runs `ws`, a session holder or any tool.

use std::path::{Path, PathBuf};

use ws::core::process::shell_join;
use ws::workspace::args::{self, Open, Parsed};
use ws::workspace::plan::execute::{self, Captured, Effects};
use ws::workspace::plan::{self, Facts, Kind, Layout};
use ws::workspace::prefs::{self, Preferences};
use ws::workspace::registry::{self, Registry};
use ws::workspace::sessions::{self, Live, Mux, Session, Shell};

fn open(words: &[&str]) -> Open {
    let words: Vec<std::ffi::OsString> = words.iter().map(std::ffi::OsString::from).collect();
    match args::parse(&words) {
        Parsed::Open(open) => open,
        other => panic!("{words:?}: {other:?}"),
    }
}

fn facts() -> Facts {
    Facts {
        label: "alpha".to_string(),
        path: PathBuf::from("/home/u/projects/alpha"),
        asked: None,
        session: Ok("alpha-0a1b2c".to_string()),
        established: Ok(()),
        is_directory: true,
        preferences: Ok(Preferences::default()),
        mux: Mux::None,
        registry: Ok(None),
        wezterm: false,
        windows_terminal: false,
        hand_back: true,
        windows: false,
        live: Live::Known(Default::default()),
        inside_hc: None,
        hc_shell: Shell::Unknown("herdr-core's config.toml sets no `shell`".to_string()),
        inside_zellij: None,
        layout: Layout {
            name: "dev".to_string(),
            file: None,
        },
        state_dir: PathBuf::from("/state"),
        also: Vec::new(),
    }
}

/// What is live: name to (state, address).
fn live(sessions: &[(&str, &'static str, &str)]) -> Live {
    Live::Known(
        sessions
            .iter()
            .map(|(name, state, address)| {
                (
                    name.to_string(),
                    Session {
                        state,
                        address: address.to_string(),
                    },
                )
            })
            .collect(),
    )
}

/// herdr-core here, alpha's own entry in the registry.
fn hc_facts() -> Facts {
    let mut f = facts();
    f.mux = Mux::Hc;
    f.registry = Ok(Some(registry_of(&[(
        "alpha-0a1b2c",
        Some("/home/u/projects/alpha"),
    )])));
    f
}

/// A registry with these entries (name, path), read from text as a real one is.
fn registry_of(entries: &[(&str, Option<&str>)]) -> Registry {
    // One directory a call: tests run at once, and two in the same nanosecond would
    // share (and remove) one.
    static CALL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ws-open-plan-{}-{}",
        std::process::id(),
        CALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("workspaces.json");
    let body: Vec<String> = entries
        .iter()
        .map(|(name, path)| match path {
            Some(path) => format!(
                "{}: {{\"path\": {}}}",
                serde_json::to_string(name).unwrap(),
                serde_json::to_string(path).unwrap()
            ),
            None => format!("{}: {{}}", serde_json::to_string(name).unwrap()),
        })
        .collect();
    std::fs::write(
        &file,
        format!(
            "{{\"version\": 1, \"workspaces\": {{{}}}}}\n",
            body.join(", ")
        ),
    )
    .unwrap();
    let registry = registry::load(&file).unwrap().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    registry
}

/// The world, written down: every effect in the order it was asked for.
#[derive(Default)]
struct Recorder {
    log: Vec<String>,
    /// What the registry's transaction answers.
    record: Option<String>,
    /// What the registry "is" when the transaction reads it (for the check it makes):
    /// the workspace's own entry unless a test says otherwise, or says there is none.
    registry: Option<Registry>,
    no_registry: bool,
    hand_back: Option<String>,
    directory_gone: bool,
    /// The directory is gone from this look on (counted from 1), when it is not from the first.
    gone_from_look: Option<usize>,
    looks: usize,
    run: i32,
    tasks: (Vec<(String, String)>, String),
    /// What each look at the live sessions answers, in order (the last one again after).
    lives: Vec<Live>,
    /// What a captured program answers, by a word of its command line.
    captures: Vec<(&'static str, Captured)>,
    hand_over: i32,
    /// What a program that is run answers, by a word of its command line.
    runs: Vec<(&'static str, i32)>,
    write: Option<String>,
    written: Option<String>,
}

impl Effects for Recorder {
    fn say(&mut self, line: &str) {
        self.log.push(format!("say: {line}"));
    }
    fn fail(&mut self, line: &str) {
        self.log.push(format!("fail: {line}"));
    }
    fn record(
        &mut self,
        session: &str,
        path: &str,
        _also: &[String],
        directory: &Path,
        still: execute::Still<'_>,
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String> {
        self.log.push(format!("record: {session} = {path}"));
        // As the real transaction does, with the registry's lock taken and before the
        // registry is read: the directory and the caller's own question, again.
        if !self.still_a_directory(directory) {
            return Err(execute::no_longer_a_directory(directory));
        }
        still()?;
        // As the real transaction does: the caller's check, on what was just read.
        let own = registry_of(&[(session, Some(path))]);
        let read = match (&self.registry, self.no_registry) {
            (_, true) => None,
            (Some(registry), _) => Some(registry),
            (None, _) => Some(&own),
        };
        free(read)?;
        match &self.record {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }
    fn hand_back_cd(&mut self, directory: &str) -> Result<(), String> {
        self.log.push(format!("hand back: cd {directory}"));
        match &self.hand_back {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }
    fn still_a_directory(&mut self, path: &Path) -> bool {
        self.log
            .push(format!("look: is {} a directory", path.display()));
        self.looks += 1;
        !(self.directory_gone || self.gone_from_look.is_some_and(|from| self.looks >= from))
    }
    fn run(&mut self, argv: &[String], cwd: Option<&Path>, env: &[(String, String)]) -> i32 {
        let place = cwd
            .map(|cwd| format!(" (in {})", cwd.display()))
            .unwrap_or_default();
        self.log
            .push(format!("run: {argv:?}{place}{}", shown_env(env)));
        self.runs
            .iter()
            .find(|(word, _)| argv.iter().any(|arg| arg == word))
            .map_or(self.run, |(_, code)| *code)
    }
    fn write(&mut self, file: &Path, text: &str) -> Result<(), String> {
        self.log
            .push(format!("write: {} ({} bytes)", file.display(), text.len()));
        self.written = Some(text.to_string());
        match &self.write {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }
    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String) {
        self.log.push(format!("ask: tasks of {}", path.display()));
        self.tasks.clone()
    }
    fn live(&mut self, mux: Mux) -> Live {
        self.log.push(format!("look: what is live in {mux:?}"));
        if self.lives.len() > 1 {
            self.lives.remove(0)
        } else {
            self.lives
                .first()
                .cloned()
                .unwrap_or(Live::Known(Default::default()))
        }
    }
    fn capture(&mut self, argv: &[String], _seconds: u64) -> Captured {
        self.log.push(format!("start: {}", argv.join(" | ")));
        self.captures
            .iter()
            .find(|(word, _)| argv.iter().any(|arg| arg == word))
            .map(|(_, answer)| answer.clone())
            .unwrap_or_default()
    }
    fn hand_over(&mut self, argv: &[String], cwd: &Path, env: &[(String, String)]) -> i32 {
        self.log.push(format!(
            "hand over: {} (in {}){}",
            argv.join(" | "),
            cwd.display(),
            shown_env(env)
        ));
        self.hand_over
    }
}

fn shown_env(env: &[(String, String)]) -> String {
    if env.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!(" with {}", pairs.join(" "))
}

fn answer(code: i32, out: &str, err: &str) -> Captured {
    Captured {
        code,
        out: out.to_string(),
        err: err.to_string(),
    }
}

fn effects(log: &[String]) -> Vec<&str> {
    log.iter()
        .map(String::as_str)
        .filter(|line| {
            !line.starts_with("say: ") && !line.starts_with("look: ") && !line.starts_with("ask: ")
        })
        .collect()
}

fn said(log: &[String]) -> Vec<&str> {
    log.iter()
        .filter_map(|line| line.strip_prefix("say: "))
        .collect()
}

// --- the directory and the tab -----------------------------------------------------------

#[test]
fn which_plan_it_is() {
    let kind = |words: &[&str], change: &dyn Fn(&mut Facts)| {
        let mut f = facts();
        change(&mut f);
        plan::validate(&open(words), &f).map(|plan| plan.kind())
    };
    assert_eq!(kind(&["alpha"], &|_| {}), Ok(Kind::Directory));
    assert_eq!(kind(&["alpha", "--cd"], &|_| {}), Ok(Kind::Directory));
    // A tab where there is a terminal to open one in: WezTerm before Windows Terminal.
    assert_eq!(
        kind(&["alpha", "--tab"], &|f| f.wezterm = true),
        Ok(Kind::Tab)
    );
    assert_eq!(
        kind(&["alpha", "--tab"], &|f| f.windows_terminal = true),
        Ok(Kind::Tab)
    );
    assert_eq!(kind(&["alpha", "--tab"], &|_| {}), Ok(Kind::Directory));
    // Without --tab a terminal is not used.
    assert_eq!(kind(&["alpha"], &|f| f.wezterm = true), Ok(Kind::Directory));
    // --cd and --tab are the directory or a tab whatever holds sessions here.
    for mux in [Mux::Hc, Mux::Zellij] {
        assert_eq!(
            kind(&["alpha", "--cd"], &|f| f.mux = mux),
            Ok(Kind::Directory)
        );
        assert_eq!(
            kind(&["alpha", "--tab"], &|f| {
                f.mux = mux;
                f.wezterm = true;
            }),
            Ok(Kind::Tab)
        );
    }
}

/// The directory form, said and done as the Python's record says it
/// (`cd-no-mux-tasks-and-editor`, `cd-flag`, `cd-no-hand-back-file`, `tab-no-terminal`),
/// with the registry the first thing changed, after the directory is looked at again.
#[test]
fn the_directory_form_in_its_order() {
    let mut f = facts();
    f.preferences = Ok(Preferences {
        editor: Some("hx".to_string()),
        ..Preferences::default()
    });
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    assert_eq!(plan.session(), "alpha-0a1b2c");
    let mut world = Recorder {
        tasks: (
            vec![
                ("build".to_string(), "compile it".to_string()),
                ("test".to_string(), String::new()),
            ],
            String::new(),
        ),
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        world.log,
        [
            "look: is /home/u/projects/alpha a directory",
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            // Under the registry's lock, before it is read: looked at again (stage 2.6d).
            "look: is /home/u/projects/alpha a directory",
            "hand back: cd /home/u/projects/alpha",
            "say: alpha: /home/u/projects/alpha  (no hc or zellij here; this shell is now in the project)",
            "say:   editor for this project: hx",
            "ask: tasks of /home/u/projects/alpha",
            "say:   tasks: build, test  (mise run <task>)",
        ]
    );

    // --cd, a path with a space, and no file to hand back in: the `cd` is printed, quoted.
    let mut f = facts();
    f.label = "beta tools".to_string();
    f.path = PathBuf::from("/home/u/projects/beta tools");
    f.session = Ok("beta-tools-0a1b2c".to_string());
    f.hand_back = false;
    let mut world = Recorder::default();
    let plan = plan::validate(&open(&["beta tools", "--cd"]), &f).unwrap();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        effects(&world.log),
        ["record: beta-tools-0a1b2c = /home/u/projects/beta tools"]
    );
    assert_eq!(
        said(&world.log),
        [
            // Quoted as this system's shells read it back (POSIX quotes; on Windows, `"`).
            format!("cd {}", shell_join(&["/home/u/projects/beta tools"])).as_str(),
            "beta tools: /home/u/projects/beta tools  (--cd; this shell is now in the project)",
        ]
    );

    // A tab asked for with no terminal to open one in.
    let mut world = Recorder::default();
    let plan = plan::validate(&open(&["alpha", "--tab"]), &facts()).unwrap();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        said(&world.log),
        [
            "ws: no WezTerm or Windows Terminal session to open a tab in; changing directory instead",
            "alpha: /home/u/projects/alpha  (--cd; this shell is now in the project)",
        ]
    );

    // Windows says why in its own words; a trust line stands in for the tasks.
    let mut f = facts();
    f.windows = true;
    let mut world = Recorder {
        tasks: (Vec::new(), "mise: config is not trusted".to_string()),
        ..Recorder::default()
    };
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        said(&world.log),
        [
            "alpha: /home/u/projects/alpha  (no kept sessions on Windows; this shell is now in the project)",
            "  tasks: mise: config is not trusted",
        ]
    );
}

#[test]
fn a_tab_is_the_terminals_own_command_and_its_status() {
    let mut f = facts();
    f.wezterm = true;
    f.windows_terminal = true;
    let mut world = Recorder {
        run: 2,
        ..Recorder::default()
    };
    let plan = plan::validate(&open(&["alpha", "--tab"]), &f).unwrap();
    assert_eq!(execute::carry_out(plan, &mut world), 2);
    assert_eq!(
        world.log,
        [
            "look: is /home/u/projects/alpha a directory",
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "look: is /home/u/projects/alpha a directory",
            "run: [\"wezterm\", \"cli\", \"spawn\", \"--cwd\", \"/home/u/projects/alpha\"]",
        ]
    );
    f.wezterm = false;
    let mut world = Recorder::default();
    let plan = plan::validate(&open(&["alpha", "--tab", "--cd"]), &f).unwrap();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        effects(&world.log),
        [
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "run: [\"wt\", \"-w\", \"0\", \"new-tab\", \"-d\", \"/home/u/projects/alpha\"]",
        ]
    );
}

// --- refused before anything ----------------------------------------------------------------

/// Every refusal is made by `validate`: there is no plan, so nothing can have been
/// recorded, handed back or started (decision H7).
#[test]
fn what_is_refused_is_refused_before_there_is_a_plan() {
    let refused = |words: &[&str], change: &dyn Fn(&mut Facts), word: &str| {
        let mut f = facts();
        change(&mut f);
        let why = plan::validate(&open(words), &f)
            .expect_err(&format!("{words:?} was planned"))
            .to_string();
        assert!(why.contains(word), "{words:?}: {why}");
    };
    let alpha: &[&str] = &["alpha"];
    refused(
        alpha,
        &|f| f.session = Err("it has no session name".to_string()),
        "no session name",
    );
    refused(
        alpha,
        &|f| f.established = Err("its workspace name is not established".to_string()),
        "not established",
    );
    refused(alpha, &|f| f.is_directory = false, "is not a directory");
    // A control character in the directory's own name (H8): the hand-back is read by line.
    refused(
        alpha,
        &|f| f.path = PathBuf::from("/home/u/x\ninsert\techo hello"),
        "control character",
    );
    refused(
        alpha,
        &|f| f.path = PathBuf::from("/home/u/x\u{1b}[31m"),
        "control character",
    );
    // Preferences that cannot be acted on (H9).
    refused(
        alpha,
        &|f| {
            f.preferences =
                Err("`editor` in projects.toml is a list where text is meant".to_string())
        },
        "`editor`",
    );
    // A registry that is not rewritten (H4), and a name that is another directory's (H10).
    refused(
        alpha,
        &|f| {
            f.registry = Err("the workspace registry is left as it is: it is version 7".to_string())
        },
        "version 7",
    );
    refused(
        alpha,
        &|f| {
            f.registry = Ok(Some(registry_of(&[(
                "alpha-0a1b2c",
                Some("/somewhere/else"),
            )])))
        },
        "already recorded for another directory",
    );
    refused(
        alpha,
        &|f| f.registry = Ok(Some(registry_of(&[("alpha-0a1b2c", None)]))),
        "recorded with no directory",
    );
    // What was asked for on the command line.
    refused(
        &["alpha", "--run=-x; rm"],
        &|_| {},
        "does not begin with `-`",
    );
    refused(&["alpha", "--run", "a\nb"], &|_| {}, "control character");
    refused(&["alpha", "--run="], &|_| {}, "names no task");
    refused(
        &["alpha", "--editor", "vi\u{7}"],
        &|_| {},
        "control character",
    );
    refused(&["alpha", "--layout", "a\tb"], &|_| {}, "control character");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        refused(
            alpha,
            &|f| f.path = PathBuf::from(std::ffi::OsString::from_vec(b"/home/u/caf\xe9".to_vec())),
            "not a Unicode path",
        );
    }
    // The same directory recorded under the same name is its own, and legitimate names
    // with spaces, quotes and other alphabets are carried.
    let mut f = facts();
    f.registry = Ok(Some(registry_of(&[
        ("alpha-0a1b2c", Some("/home/u/projects/alpha")),
        ("other-111111", Some("/o")),
    ])));
    assert!(plan::validate(&open(alpha), &f).is_ok());
    for name in [
        "/home/u/it's \"here\"",
        "/home/u/caf\u{e9} \u{1f600}",
        "/home/u/a b  c",
        "/home/u/$(x) `y` ;&|",
    ] {
        let mut f = facts();
        f.path = PathBuf::from(name);
        let mut world = Recorder::default();
        let plan = plan::validate(&open(&["x", "--cd"]), &f).unwrap();
        assert_eq!(execute::carry_out(plan, &mut world), 0, "{name}");
        assert!(
            world.log.contains(&format!("hand back: cd {name}")),
            "{name}"
        );
    }
}

// --- the order of effects, and what a failure stops -----------------------------------------

#[test]
fn a_registry_that_cannot_be_written_stops_everything_after_it() {
    for words in [&["alpha"][..], &["alpha", "--tab"]] {
        let mut f = facts();
        f.wezterm = true;
        let plan = plan::validate(&open(words), &f).unwrap();
        let mut world = Recorder {
            record: Some("the workspace registry kept being changed".to_string()),
            ..Recorder::default()
        };
        assert_eq!(execute::carry_out(plan, &mut world), 1, "{words:?}");
        assert_eq!(
            effects(&world.log),
            [
                "record: alpha-0a1b2c = /home/u/projects/alpha",
                "fail: the workspace registry kept being changed",
            ],
            "{words:?}: something was done after the registry failed"
        );
    }
}

/// The check that was made when the plan was made is made again inside the registry's
/// transaction, on the registry as it is then: a name that became another directory's
/// between deciding and writing is not taken over.
#[test]
fn a_name_taken_between_deciding_and_recording_is_not_taken_over() {
    let plan = plan::validate(&open(&["alpha"]), &facts()).unwrap();
    let mut world = Recorder {
        registry: Some(registry_of(&[("alpha-0a1b2c", Some("/somewhere/else"))])),
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    // (The look, the transaction, the look again under the registry's lock, the refusal.)
    assert_eq!(world.log.len(), 4, "{:#?}", world.log);
    assert!(world.log[3].starts_with(
        "fail: the workspace name alpha-0a1b2c is already recorded for another directory"
    ));
}

#[test]
fn a_directory_that_went_away_and_a_hand_back_that_fails_are_said_and_stop() {
    let plan = plan::validate(&open(&["alpha"]), &facts()).unwrap();
    let mut world = Recorder {
        directory_gone: true,
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    // Looked at before the registry is written: nothing is recorded for it.
    assert_eq!(effects(&world.log).len(), 1, "{:#?}", world.log);
    assert!(
        world
            .log
            .last()
            .unwrap()
            .contains("was a directory a moment ago and is not one now. Nothing was recorded")
    );

    let mut f = facts();
    f.wezterm = true;
    let plan = plan::validate(&open(&["alpha", "--tab"]), &f).unwrap();
    let mut world = Recorder {
        directory_gone: true,
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    assert!(
        !world.log.iter().any(|line| line.starts_with("run: ")),
        "a tab was opened"
    );

    let plan = plan::validate(&open(&["alpha"]), &facts()).unwrap();
    let mut world = Recorder {
        hand_back: Some("the file could not be written".to_string()),
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    assert!(world.log.last().unwrap().starts_with("fail: could not tell the shell to change directory (the file could not be written). The workspace was recorded"));
    assert!(
        said(&world.log).is_empty(),
        "it said the shell was in the project"
    );
}

// --- preferences, typed ---------------------------------------------------------------------

#[test]
fn a_preference_is_acted_on_only_when_it_is_of_its_kind() {
    let typed = |text: &str| prefs::typed(&text.parse::<toml::Table>().unwrap());
    let good = typed("editor = \"nvim -p\"\nlayout = \"dev\"\nsuspended = true\nstartup = { editor = \"nvim .\", run = [\"mise\", \"run\", \"dev server\"], blank = \"  \", none = [] }\nunknown = 5\n").unwrap();
    assert_eq!(good.editor.as_deref(), Some("nvim -p"));
    assert_eq!(good.layout.as_deref(), Some("dev"));
    assert!(good.suspended && good.has_startup);
    assert_eq!(
        good.startup,
        [
            (
                "editor".to_string(),
                vec!["nvim".to_string(), ".".to_string()]
            ),
            (
                "run".to_string(),
                vec![
                    "mise".to_string(),
                    "run".to_string(),
                    "dev server".to_string()
                ]
            ),
        ]
    );
    assert_eq!(typed("").unwrap(), Preferences::default());
    assert_eq!(
        typed("editor = \"\"\nlayout = \"\"\n").unwrap(),
        Preferences::default()
    );
    for (text, word) in [
        (
            "editor = [\"hx\", \"--wait\"]",
            "`editor` in projects.toml is a list",
        ),
        ("editor = 5", "`editor` in projects.toml is a number"),
        (
            "editor = false",
            "`editor` in projects.toml is true or false",
        ),
        ("layout = { a = 1 }", "`layout` in projects.toml is a table"),
        ("suspended = \"no\"", "`suspended` in projects.toml is text"),
        ("suspended = 1", "`suspended` in projects.toml is a number"),
        ("startup = \"hx\"", "`startup` in projects.toml is text"),
        ("startup = [\"hx\"]", "`startup` in projects.toml is a list"),
        (
            "startup = { editor = 5 }",
            "`startup.editor` in projects.toml is a number",
        ),
        (
            "startup = { editor = [\"hx\", 7, true] }",
            "`startup.editor` in projects.toml holds a number",
        ),
        (
            "startup = { editor = \"nvim 'x\" }",
            "`startup.editor` in projects.toml is not a command line",
        ),
        ("startup = { editor = [\"\"] }", "names no program"),
        (
            "startup = { editor = [\"sh\", \"-c\", \"a\\nb\"] }",
            "`startup.editor` in projects.toml holds a control character",
        ),
        (
            "startup = { 'ed\" x=\"y' = \"hx\" }",
            "holds a character a layout cannot carry safely",
        ),
        (
            "startup = { 'a{b' = \"hx\" }",
            "holds a character a layout cannot carry safely",
        ),
        (
            "startup = { 'a\\b' = \"hx\" }",
            "holds a character a layout cannot carry safely",
        ),
        (
            "startup = { '' = \"hx\" }",
            "a pane name in `startup` is empty",
        ),
        (
            "editor = \"vi\\u0007\"",
            "`editor` in projects.toml holds a control character",
        ),
    ] {
        let why = typed(text).expect_err(text);
        assert!(why.contains(word), "{text}: {why}");
    }
}

// --- herdr-core -----------------------------------------------------------------------------

const MADE: &str = "{\"address\":\"t9\",\"name\":\"alpha-0a1b2c\",\"argv\":[\"/usr/bin/zsh\"],\"cwd\":\"/home/u/projects/alpha\",\"state\":\"live\"}\n";

#[test]
fn herdr_core_which_plan_it_is() {
    let kind = |words: &[&str], change: &dyn Fn(&mut Facts)| {
        let mut f = hc_facts();
        change(&mut f);
        plan::validate(&open(words), &f)
            .map(|plan| plan.kind())
            .map_err(|why| why.to_string())
    };
    // Nothing live of the name: create.
    assert_eq!(kind(&["alpha"], &|_| {}), Ok(Kind::HcCreate));
    assert_eq!(
        kind(&["alpha"], &|f| f.registry = Ok(None)),
        Ok(Kind::HcCreate)
    );
    assert_eq!(
        kind(&["alpha"], &|f| f.live = live(&[("main", "running", "t1")])),
        Ok(Kind::HcCreate)
    );
    // Live, and the registry says the name is this directory's: attach.
    let running = live(&[("alpha-0a1b2c", "running", "t3"), ("main", "running", "t1")]);
    assert_eq!(
        kind(&["alpha"], &|f| f.live = running.clone()),
        Ok(Kind::HcAttach)
    );
    // This very terminal.
    let current = live(&[("alpha-0a1b2c", "current", "t3")]);
    assert_eq!(
        kind(&["alpha"], &|f| {
            f.live = current.clone();
            f.inside_hc = Some("t3".to_string());
        }),
        Ok(Kind::Already)
    );
    // Refused, each before anything.
    let refused = |words: &[&str], change: &dyn Fn(&mut Facts), word: &str| {
        let why = kind(words, change).expect_err(&format!("{words:?} was planned"));
        assert!(why.contains(word), "{words:?}: {why}");
    };
    // A live terminal of the name that nothing records as this project's (H10): with no
    // registry, with a registry that does not have it, and for the terminal one is in.
    refused(
        &["alpha"],
        &|f| {
            f.live = running.clone();
            f.registry = Ok(None);
        },
        "nothing records that it is this project's",
    );
    refused(
        &["alpha"],
        &|f| {
            f.live = running.clone();
            f.registry = Ok(Some(registry_of(&[("other-111111", Some("/o"))])));
        },
        "It is not attached to on a guess",
    );
    refused(
        &["alpha"],
        &|f| {
            f.live = current.clone();
            f.inside_hc = Some("t3".to_string());
            f.registry = Ok(None);
        },
        "nothing records that it is this project's",
    );
    // Inside another terminal: no nested attach, and nothing recorded for it.
    refused(
        &["alpha"],
        &|f| {
            f.live = running.clone();
            f.inside_hc = Some("t1".to_string());
        },
        "this is herdr-core terminal t1: detach (ctrl+\\), then run ws open again",
    );
    refused(
        &["alpha"],
        &|f| f.inside_hc = Some("t1".to_string()),
        "this is herdr-core terminal t1",
    );
    // What is live could not be found out: never taken for "nothing is live".
    for why in [
        "`hc ls --json` failed (exit 1: error: no core), so which herdr-core terminals are live is not known",
        "`hc ls --json` did not answer in time, so which herdr-core terminals are live is not known",
    ] {
        refused(
            &["alpha"],
            &|f| f.live = Live::Unknown(why.to_string()),
            "Nothing was created or attached to",
        );
    }
    // Two workspaces that herdr-core would hold under one name (it folds a name):
    // `Project.Dev-a1b2c3` and `project-dev-a1b2c3`.
    refused(
        &["x"],
        &|f| {
            f.session = Ok("project-dev-a1b2c3".to_string());
            f.registry = Ok(Some(registry_of(&[(
                "Project.Dev-a1b2c3",
                Some("/elsewhere/Project.Dev"),
            )])));
        },
        "herdr-core would hold it and project-dev-a1b2c3 under one name (project-dev-a1b2c3)",
    );
    assert_eq!(
        sessions_fold("Project.Dev-a1b2c3"),
        sessions_fold("project-dev-a1b2c3")
    );
    // The same two in a registry are no obstacle to a third.
    assert_eq!(
        kind(&["alpha"], &|f| f.registry = Ok(Some(registry_of(&[
            ("Project.Dev-a1b2c3", Some("/a")),
            ("alpha-0a1b2c", Some("/home/u/projects/alpha")),
        ])))),
        Ok(Kind::HcCreate)
    );
}

fn sessions_fold(name: &str) -> String {
    ws::workspace::identity::hc_name(name)
}

/// What is typed, and when it may be: only into a shell that is being created, only
/// what the person configured or asked for, only for a shell whose syntax is
/// established, and in that shell's own quoting (the lines are the Python's records'
/// `hc-create-editor-and-task`, `-from-preferences`, `-editor-with-a-quote`).
#[test]
fn what_is_typed_into_a_new_herdr_core_shell_and_when() {
    let posix = |f: &mut Facts| f.hc_shell = Shell::Posix("zsh".to_string());
    let typed = |words: &[&str], change: &dyn Fn(&mut Facts)| {
        let mut f = hc_facts();
        change(&mut f);
        plan::validate(&open(words), &f)
            .map(|plan| plan.typed().to_vec())
            .map_err(|why| why.to_string())
    };
    assert_eq!(
        typed(&["alpha", "--editor", "nvim", "--run", "dev"], &posix),
        Ok(vec![
            "export EDITOR=nvim VISUAL=nvim".to_string(),
            "mise run dev".to_string()
        ])
    );
    let with_editor = |editor: &'static str| {
        move |f: &mut Facts| {
            f.hc_shell = Shell::Posix("bash".to_string());
            f.preferences = Ok(Preferences {
                editor: Some(editor.to_string()),
                ..Preferences::default()
            });
        }
    };
    assert_eq!(
        typed(&["alpha"], &with_editor("nvim -p")),
        Ok(vec!["export 'EDITOR=nvim -p' 'VISUAL=nvim -p'".to_string()])
    );
    assert_eq!(
        typed(&["alpha"], &with_editor("my ed'itor --wait")),
        Ok(vec![
            "export 'EDITOR=my ed'\"'\"'itor --wait' 'VISUAL=my ed'\"'\"'itor --wait'".to_string()
        ])
    );
    assert_eq!(
        typed(&["alpha", "--run", "dev server; $(x)"], &posix),
        Ok(vec!["mise run 'dev server; $(x)'".to_string()])
    );
    // --editor wins over the preference; nothing to type is nothing typed.
    assert_eq!(
        typed(&["alpha", "--editor", "hx"], &with_editor("nvim")),
        Ok(vec!["export EDITOR=hx VISUAL=hx".to_string()])
    );
    assert_eq!(typed(&["alpha"], &|_| {}), Ok(vec![]));
    // A shell whose syntax is not established: a create that types nothing goes ahead;
    // one that would have to type is refused, and says how to make it possible.
    for (shell, word) in [
        (Shell::Unknown("herdr-core's config.toml sets no `shell`, so it starts its own environment's $SHELL".to_string()), "which shell that is is not established"),
        (Shell::Other("nu".to_string()), "herdr-core starts nu, whose syntax this program does not write"),
        (Shell::Other("pwsh".to_string()), "herdr-core starts pwsh"),
        (Shell::Other("fish".to_string()), "herdr-core starts fish"),
    ] {
        let set = |f: &mut Facts| f.hc_shell = shell.clone();
        assert_eq!(typed(&["alpha"], &set), Ok(vec![]));
        for words in [&["alpha", "--run", "dev"][..], &["alpha", "--editor", "hx"]] {
            let why = typed(words, &set).expect_err("it was planned");
            assert!(why.contains(word), "{why}");
            assert!(
                why.contains("`shell = [\"zsh\"]` (or bash, sh, dash, ksh) in herdr-core's config.toml")
                    && why.contains("Nothing was recorded or created"),
                "{why}"
            );
        }
        let why = typed(&["alpha"], &|f| {
            f.hc_shell = shell.clone();
            f.preferences = Ok(Preferences { editor: Some("hx".to_string()), ..Preferences::default() });
        })
        .expect_err("an editor preference was typed");
        assert!(why.contains("the editor would have to be typed"), "{why}");
    }
    // Attaching types nothing, whatever was asked for: the plan has nowhere to hold it.
    let mut f = hc_facts();
    f.hc_shell = Shell::Posix("zsh".to_string());
    f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
    f.preferences = Ok(Preferences {
        editor: Some("hx".to_string()),
        ..Preferences::default()
    });
    let plan = plan::validate(&open(&["alpha", "--run", "dev", "--editor", "nvim"]), &f).unwrap();
    assert_eq!(plan.kind(), Kind::HcAttach);
    assert!(plan.typed().is_empty());
}

#[test]
fn a_herdr_core_shell_is_made_then_typed_into_by_its_address_then_attached() {
    let mut f = hc_facts();
    f.hc_shell = Shell::Posix("zsh".to_string());
    f.preferences = Ok(Preferences {
        has_startup: true,
        ..Preferences::default()
    });
    let plan = plan::validate(&open(&["alpha", "--editor", "nvim", "--run", "dev"]), &f).unwrap();
    let mut world = Recorder {
        captures: vec![("run", answer(0, MADE, ""))],
        hand_over: 0,
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        world.log,
        [
            "look: is /home/u/projects/alpha a directory",
            "look: what is live in Hc",
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            // Under the registry's lock: the directory again, and never what is live.
            "look: is /home/u/projects/alpha a directory",
            "say:   (startup panes are zellij's: not started in a herdr-core shell)",
            "say: creating alpha-0a1b2c in /home/u/projects/alpha: a herdr-core shell (ctrl+\\ detaches; it keeps running)",
            // Asked for its answer as JSON: the address is needed.
            "start: hc | run | --bg | --keep | --no-parent | --json | --name | alpha-0a1b2c | --cwd | /home/u/projects/alpha",
            "say:   types: export EDITOR=nvim VISUAL=nvim",
            // By the address `hc run` gave, never by the name.
            "start: hc | send | t9 | export EDITOR=nvim VISUAL=nvim",
            "say:   types: mise run dev",
            "start: hc | send | t9 | mise run dev",
            // Attached to by that address too, never by the name.
            "hand over: hc | attach | --history | 1000 | t9 (in /home/u/projects/alpha)",
        ]
    );

    // With nothing to type the answer is needed all the same: it is what is attached to.
    let plan = plan::validate(&open(&["alpha"]), &hc_facts()).unwrap();
    let mut world = Recorder {
        captures: vec![("run", answer(0, "{\"address\":\"t1b\"}", ""))],
        hand_over: 7,
        ..Recorder::default()
    };
    assert_eq!(
        execute::carry_out(plan, &mut world),
        7,
        "the attach's own status"
    );
    assert_eq!(
        effects(&world.log),
        [
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "start: hc | run | --bg | --keep | --no-parent | --json | --name | alpha-0a1b2c | --cwd | /home/u/projects/alpha",
            "hand over: hc | attach | --history | 1000 | t1b (in /home/u/projects/alpha)",
        ]
    );
    // ... and an answer that does not establish the terminal is not replaced by the name.
    let plan = plan::validate(&open(&["alpha"]), &hc_facts()).unwrap();
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    assert!(!world.log.iter().any(|line| line.starts_with("hand over: ")));
    let last = world.log.last().unwrap();
    assert!(
        last.contains("which terminal it made is not established")
            && last.contains("not by its name either")
            && last.contains("A shell of that name is probably running"),
        "{last}"
    );
}

/// What a failure stops. A registry that could not be written: nothing after it.
/// A creation that failed: nothing typed, nothing attached to. An answer that does not
/// say which terminal was made: nothing typed, and not attached to as if it had been.
/// A line that could not be typed: the rest are not typed, and it is not attached to.
#[test]
fn a_failed_step_of_a_creation_stops_it_and_says_how_far_it_got() {
    let plan_for = |words: &[&str]| {
        let mut f = hc_facts();
        f.hc_shell = Shell::Posix("zsh".to_string());
        plan::validate(&open(words), &f).unwrap()
    };
    let typed: &[&str] = &["alpha", "--editor", "nvim", "--run", "dev"];

    let mut world = Recorder {
        record: Some("the registry could not be written".to_string()),
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1);
    assert_eq!(effects(&world.log).len(), 2, "{:#?}", world.log);
    assert!(world.log.last().unwrap().starts_with("fail: "));

    let mut world = Recorder {
        directory_gone: true,
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1);
    assert!(!world.log.iter().any(|line| line.starts_with("start: ")
        || line.starts_with("hand over: ")
        || line.starts_with("record: ")));

    // `hc run` fails (a name taken, say): the Python's words, and nothing after.
    let mut world = Recorder {
        captures: vec![("run", answer(1, "", "error: name_taken\n"))],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1);
    assert_eq!(
        world.log.last().unwrap(),
        "fail: hc run failed: error: name_taken"
    );
    assert_eq!(
        world
            .log
            .iter()
            .filter(|line| line.starts_with("start: "))
            .count(),
        1
    );
    assert!(!world.log.iter().any(|line| line.starts_with("hand over: ")));
    // ... saying nothing: still a failure.
    let mut world = Recorder {
        captures: vec![("run", answer(1, "", ""))],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan_for(&["alpha"]), &mut world), 1);
    assert_eq!(world.log.last().unwrap(), "fail: hc run failed: ");

    // It succeeded and its answer does not establish which terminal it made: nothing is
    // typed anywhere, and nothing is attached to, by address or by name. Each is one
    // way the identity in the answer is absent, malformed, contradictory or ambiguous.
    for (out, why) in [
        ("", "is not JSON"),
        ("created\n", "is not JSON"),
        ("[\"t9\"]", "is not a JSON object"),
        ("{\"name\":\"alpha-0a1b2c\"}", "has no address"),
        ("{\"address\": 7}", "is not text"),
        ("{\"address\": null}", "is not text"),
        (
            "{\"address\":\"\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"x; rm\"}",
            "is not a terminal's address on this core",
        ),
        // A name is not an address, though both are lower-case words; nor is `t` and
        // anything, an upper-case form, or something that only begins like one.
        (
            "{\"address\":\"alpha-0a1b2c\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"tmux\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"t\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"T9\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"t9-x\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"t9 \"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"-t9\"}",
            "is not a terminal's address on this core",
        ),
        // This run asked for no other machine.
        (
            "{\"address\":\"box/t3\"}",
            "is not a terminal's address on this core",
        ),
        (
            "{\"address\":\"a/b/t9\"}",
            "is not a terminal's address on this core",
        ),
        // Two addresses, or two names: which one is meant is not this program's to pick.
        ("{\"address\":\"t9\",\"address\":\"t4\"}", "is not JSON"),
        (
            "{\"address\":\"t9\",\"name\":\"alpha-0a1b2c\",\"name\":\"other\"}",
            "is not JSON",
        ),
        // It says it made something else.
        (
            "{\"address\":\"t9\",\"name\":\"other\"}",
            "about a terminal named \"other\"",
        ),
        (
            "{\"address\":\"t9\",\"name\":5}",
            "the name in its answer is not text",
        ),
        // Text after the answer.
        ("{\"address\":\"t9\"} {\"address\":\"t4\"}", "is not JSON"),
    ] {
        for words in [typed, &["alpha"][..]] {
            let mut world = Recorder {
                captures: vec![("run", answer(0, out, ""))],
                ..Recorder::default()
            };
            assert_eq!(
                execute::carry_out(plan_for(words), &mut world),
                1,
                "{out:?}"
            );
            let last = world.log.last().unwrap();
            assert!(
                last.contains("which terminal it made is not established") && last.contains(why),
                "{out:?}: {last}"
            );
            assert!(
                !world
                    .log
                    .iter()
                    .any(|line| line.contains("| send |") || line.starts_with("hand over: ")),
                "{out:?}"
            );
        }
    }
    // The address it gives is one that was another terminal's before this run made its
    // own, or is also a live terminal's name: not this run's, or not one reading.
    for (before, why) in [
        (
            live(&[("main", "running", "t9")]),
            "is the terminal main's, which was there before",
        ),
        (
            live(&[("t9", "running", "t2")]),
            "a terminal named t9 is live, so `t9` could mean either",
        ),
        // A terminal with no name holds its address all the same.
        (
            sessions::herdr_core_answer(0, "{\"terminals\": [{\"address\": \"t9\"}]}", "", ""),
            "is the terminal (unnamed, at t9)'s, which was there before",
        ),
    ] {
        let mut world = Recorder {
            lives: vec![before],
            captures: vec![("run", answer(0, MADE, ""))],
            ..Recorder::default()
        };
        assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1);
        let last = world.log.last().unwrap();
        assert!(last.contains(why), "{last}");
        assert!(
            !world
                .log
                .iter()
                .any(|line| line.contains("| send |") || line.starts_with("hand over: "))
        );
    }

    // What it says it started is held to what the configuration named (zsh here), as an
    // ordinary login or interactive shell: anything else, or nothing said, types nothing.
    for (argv, why) in [
        (
            "[\"/usr/bin/nu\",\"-l\"]",
            "it started nu, not the shell herdr-core's config names (zsh)",
        ),
        (
            "[\"/bin/bash\"]",
            "it started bash, and herdr-core's config names zsh",
        ),
        ("[\"zsh\",\"-c\",\"exec nu\"]", "zsh is started with \"-c\""),
        ("[\"/usr/bin/env\",\"zsh\"]", "it started env"),
        ("[\"zsh\",5]", "is not a list of words"),
        // The login dash is a bare word's, not a file's in some directory.
        ("[\"/bin/-zsh\"]", "it started -zsh"),
        ("[\"./zsh\"]", "it started ./zsh"),
        ("[]", "it names no program"),
        ("\"zsh\"", "does not say what it started"),
        ("null", "does not say what it started"),
    ] {
        let out = format!("{{\"address\":\"t9\",\"argv\":{argv}}}");
        let mut world = Recorder {
            captures: vec![("run", answer(0, &out, ""))],
            ..Recorder::default()
        };
        assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1, "{argv}");
        let last = world.log.last().unwrap();
        assert!(
            last.contains("what runs in it is not established") && last.contains(why),
            "{argv}: {last}"
        );
        assert!(
            !world
                .log
                .iter()
                .any(|line| line.contains("| send |") || line.starts_with("hand over: ")),
            "{argv}"
        );
        // With nothing to type, what it started does not matter: attached to, by address.
        let mut world = Recorder {
            captures: vec![("run", answer(0, &out, ""))],
            ..Recorder::default()
        };
        assert_eq!(
            execute::carry_out(plan_for(&["alpha"]), &mut world),
            0,
            "{argv}"
        );
        assert!(
            world
                .log
                .last()
                .unwrap()
                .starts_with("hand over: hc | attach | --history | 1000 | t9 ")
        );
    }
    let mut world = Recorder {
        captures: vec![("run", answer(0, "{\"address\":\"t9\"}", ""))],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1);
    assert!(
        world
            .log
            .last()
            .unwrap()
            .contains("does not say what it started")
    );
    // (A login shell's dash is its own, and so are a login shell's flags.)
    for login in [
        "[\"-zsh\"]",
        "[\"/bin/zsh\",\"-l\"]",
        "[\"zsh\",\"--login\",\"-i\"]",
    ] {
        let out = format!("{{\"address\":\"t9\",\"argv\":{login}}}");
        let mut world = Recorder {
            captures: vec![("run", answer(0, &out, ""))],
            ..Recorder::default()
        };
        assert_eq!(
            execute::carry_out(plan_for(&["alpha", "--run", "dev"]), &mut world),
            0,
            "{login}"
        );
    }

    // The first line cannot be typed: the second is not, and it is not attached to.
    let mut world = Recorder {
        captures: vec![
            ("run", answer(0, MADE, "")),
            ("send", answer(1, "", "error: unavailable\n")),
        ],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan_for(typed), &mut world), 1);
    assert_eq!(
        world
            .log
            .iter()
            .filter(|line| line.contains("| send |"))
            .count(),
        1
    );
    assert!(!world.log.iter().any(|line| line.starts_with("hand over: ")));
    let last = world.log.last().unwrap();
    assert!(
        last.contains("could not be typed into t9 (error: unavailable)")
            && last.contains("was created; 0 of 2 lines were typed; it was not attached to"),
        "{last}"
    );
}

/// Between deciding and doing: what is live is asked again before a shell is made or
/// attached to. A terminal of the name that appeared is not typed into or attached to
/// (this run did not make it); one that went away or became another terminal is not
/// attached to; an answer that cannot be read stops it.
#[test]
fn what_is_live_is_looked_at_again_before_a_shell_is_made_or_attached_to() {
    let mut f = hc_facts();
    f.hc_shell = Shell::Posix("zsh".to_string());
    let create = plan::validate(&open(&["alpha", "--run", "dev"]), &f).unwrap();
    for (now, word) in [
        (live(&[("alpha-0a1b2c", "running", "t5")]), "appeared while this was being opened: it was not made by this run"),
        (Live::Unknown("`hc ls --json` failed (exit 1), so which herdr-core terminals are live is not known".to_string()), "Nothing was recorded, created or attached to"),
    ] {
        let mut world = Recorder { lives: vec![now], captures: vec![("run", answer(0, MADE, ""))], ..Recorder::default() };
        assert_eq!(execute::carry_out(create.clone(), &mut world), 1);
        assert!(world.log.last().unwrap().contains(word), "{:#?}", world.log);
        assert!(!world.log.iter().any(|line| line.starts_with("start: ") || line.starts_with("hand over: ") || line.starts_with("record: ")));
    }

    f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
    let attach = plan::validate(&open(&["alpha", "--run", "dev"]), &f).unwrap();
    assert_eq!(attach.kind(), Kind::HcAttach);
    // Still the same terminal: attached to, and nothing else.
    let mut world = Recorder {
        lives: vec![live(&[("alpha-0a1b2c", "running", "t3")])],
        hand_over: 3,
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(attach.clone(), &mut world), 3);
    assert_eq!(
        world.log,
        [
            "look: is /home/u/projects/alpha a directory",
            "look: what is live in Hc",
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "look: is /home/u/projects/alpha a directory",
            "say: attaching to alpha-0a1b2c: the running shell, as you left it",
            "say:   (--run types its task only when a workspace is created)",
            // By the address that was validated, never by the name.
            "hand over: hc | attach | --history | 1000 | t3 (in /home/u/projects/alpha)",
        ]
    );
    for (now, word) in [
        (live(&[("alpha-0a1b2c", "running", "t8")]), "the name is now terminal t8 (it was t3)"),
        (live(&[("main", "running", "t1")]), "it is no longer live"),
        (Live::Unknown("`hc ls --json` did not answer in time, so which herdr-core terminals are live is not known".to_string()), "Nothing was recorded or attached to"),
    ] {
        let mut world = Recorder { lives: vec![now], ..Recorder::default() };
        assert_eq!(execute::carry_out(attach.clone(), &mut world), 1);
        assert!(world.log.last().unwrap().contains(word), "{:#?}", world.log);
        assert!(!world.log.iter().any(|line| line.starts_with("hand over: ") || line.starts_with("start: ") || line.starts_with("record: ")));
    }

    // "Already in it" records and says so, and starts nothing.
    f.live = live(&[("alpha-0a1b2c", "current", "t3")]);
    f.inside_hc = Some("t3".to_string());
    let mut world = Recorder::default();
    assert_eq!(
        execute::carry_out(plan::validate(&open(&["alpha"]), &f).unwrap(), &mut world),
        0
    );
    assert_eq!(
        world.log,
        [
            "look: is /home/u/projects/alpha a directory",
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "look: is /home/u/projects/alpha a directory",
            "say: already in alpha-0a1b2c (/home/u/projects/alpha)"
        ]
    );
}

/// `hc ls --json`, read for a decision: anything but its own answer is "not known".
#[test]
fn what_herdr_core_lists_is_known_or_it_is_not() {
    let known = sessions::herdr_core_answer(
        0,
        "{\"terminals\": [{\"name\": \"alpha-0a1b2c\", \"address\": \"t3\"}, {\"name\": \"main\", \"address\": \"t1\"}, {\"address\": \"t4\"}, {\"name\": null, \"address\": \"t5\"}, {\"name\": \"\", \"address\": \"t6\"}], \"machines\": []}",
        "",
        "t1",
    );
    assert_eq!(
        known,
        // (Terminals with no name are kept, by address, under keys no name can be.)
        live(&[
            ("(unnamed, at t4)", "running", "t4"),
            ("(unnamed, at t5)", "running", "t5"),
            ("(unnamed, at t6)", "running", "t6"),
            ("alpha-0a1b2c", "running", "t3"),
            ("main", "current", "t1")
        ])
    );
    assert_eq!(
        sessions::herdr_core_answer(0, "{\"terminals\": []}", "", ""),
        live(&[])
    );
    for (code, out, err, word) in [
        (1, "", "error: no core\n", "failed (exit 1: error: no core)"),
        (1, "", "", "failed (exit 1)"),
        (
            127,
            "",
            "[Errno 2] No such file or directory: 'hc'",
            "failed (exit 127",
        ),
        (124, "", "", "did not answer in time"),
        (0, "not json at all\n", "", "not its JSON"),
        (0, "", "", "not its JSON"),
        (0, "[]", "", "not its JSON"),
        (0, "{}", "", "without its list of terminals"),
        (
            0,
            "{\"terminals\": {}}",
            "",
            "without its list of terminals",
        ),
        (
            0,
            "{\"terminals\": [\"not a terminal\"]}",
            "",
            "something that is not a terminal",
        ),
        (
            0,
            "{\"terminals\": [{\"name\": \"a\"}]}",
            "",
            "a terminal with no address",
        ),
        (
            0,
            "{\"terminals\": [{\"name\": 5, \"address\": \"t1\"}]}",
            "",
            "whose name is not text",
        ),
        (
            0,
            "{\"terminals\": [{\"name\": \"a\", \"address\": \"t1\"}, {\"name\": \"a\", \"address\": \"t2\"}]}",
            "",
            "two live terminals named a",
        ),
    ] {
        match sessions::herdr_core_answer(code, out, err, "") {
            Live::Unknown(why) => assert!(why.contains(word), "{out:?}: {why}"),
            known => panic!("{out:?}: {known:?}"),
        }
    }
}

/// Which shell herdr-core's new terminals speak: only its own `shell` setting says.
#[test]
fn the_shell_of_a_new_herdr_core_terminal_is_what_its_config_sets_or_is_unknown() {
    for (config, shell) in [
        ("shell = [\"zsh\"]", Shell::Posix("zsh".to_string())),
        (
            "history_mb = 2048\nshell = [\"/usr/bin/bash\", \"--login\", \"-i\"]",
            Shell::Posix("bash".to_string()),
        ),
        ("shell = [\"sh\"]", Shell::Posix("sh".to_string())),
        ("shell = [\"dash\"]", Shell::Posix("dash".to_string())),
        ("shell = [\"/bin/ksh\"]", Shell::Posix("ksh".to_string())),
        ("shell = [\"nu\"]", Shell::Other("nu".to_string())),
        (
            "shell = ['C:\\Program Files\\PowerShell\\7\\pwsh.exe']",
            // (Not a bare name or an absolute path of this system: named whole.)
            Shell::Other("C:\\Program Files\\PowerShell\\7\\pwsh.exe".to_string()),
        ),
        // A bare name or an absolute path names a program; nothing else does.
        ("shell = [\"./zsh\"]", Shell::Other("./zsh".to_string())),
        ("shell = [\"bin/zsh\"]", Shell::Other("bin/zsh".to_string())),
        (
            "shell = ['C:\\x\\bash']",
            Shell::Other("C:\\x\\bash".to_string()),
        ),
        ("shell = [\"-zsh\"]", Shell::Other("-zsh".to_string())),
        ("shell = [\"/bin/\"]", Shell::Other(String::new())),
        ("shell = [\"fish\"]", Shell::Other("fish".to_string())),
        // The file's whole name, exactly: something that only resembles one is not it.
        ("shell = [\"zsh-5.9\"]", Shell::Other("zsh-5.9".to_string())),
        (
            "shell = [\"bash.exe\"]",
            Shell::Other("bash.exe".to_string()),
        ),
        (
            "shell = [\"/usr/bin/env\", \"zsh\"]",
            Shell::Other("env".to_string()),
        ),
        (
            "shell = [\"busybox\", \"sh\"]",
            Shell::Other("busybox".to_string()),
        ),
        ("shell = [\"zsh\", \"-l\"]", Shell::Posix("zsh".to_string())),
        (
            "shell = [\"zsh\", \"-il\"]",
            Shell::Posix("zsh".to_string()),
        ),
    ] {
        assert_eq!(sessions::herdr_core_shell(Some(config)), shell, "{config}");
    }
    for (config, word) in [
        (Some("history_mb = 2048\n"), "sets no `shell`"),
        (Some(""), "sets no `shell`"),
        (None, "has no config.toml"),
        (Some("shell = \"zsh\""), "is not a list"),
        (Some("shell = []"), "names no program"),
        (Some("shell = [\"\"]"), "names no program"),
        (Some("shell = [5]"), "holds something that is not text"),
        (
            Some("shell = [\"zsh\", 5]"),
            "holds something that is not text",
        ),
        // One of the five, started as something a typed line may not reach as a command.
        (
            Some("shell = [\"bash\", \"-c\", \"exec nu\"]"),
            "bash is started with \"-c\"",
        ),
        (
            Some("shell = [\"sh\", \"/opt/wrapper.sh\"]"),
            "sh is started with \"/opt/wrapper.sh\"",
        ),
        (
            Some("shell = [\"zsh\", \"-s\"]"),
            "zsh is started with \"-s\"",
        ),
        (
            Some("shell = [\"bash\", \"--rcfile\", \"x\"]"),
            "bash is started with \"--rcfile\"",
        ),
        (
            Some("shell = [\"bash\", \"-r\"]"),
            "bash is started with \"-r\"",
        ),
        (Some("shell = [\"zsh\", \"\"]"), "zsh is started with \"\""),
        (Some("shell = [\"zsh\""), "could not be read as TOML"),
    ] {
        match sessions::herdr_core_shell(config) {
            Shell::Unknown(why) => assert!(why.contains(word), "{config:?}: {why}"),
            other => panic!("{config:?}: {other:?}"),
        }
    }
}

// --- zellij ---------------------------------------------------------------------------------

const DEV: &str = include_str!("fixtures/phase2/dev-layout.kdl");

fn zellij_facts() -> Facts {
    let mut f = facts();
    f.mux = Mux::Zellij;
    f.registry = Ok(Some(registry_of(&[(
        "alpha-0a1b2c",
        Some("/home/u/projects/alpha"),
    )])));
    f.layout = Layout {
        name: "dev".to_string(),
        file: Some((
            PathBuf::from("/home/u/.config/zellij/layouts/dev.kdl"),
            Ok(DEV.to_string()),
        )),
    };
    f
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| word.to_string()).collect()
}

fn with_startup(f: &mut Facts) {
    f.preferences = Ok(Preferences {
        editor: Some("nvim".to_string()),
        startup: vec![
            ("editor".to_string(), words(&["nvim", "."])),
            ("run".to_string(), words(&["mise", "run", "dev server"])),
        ],
        has_startup: true,
        ..Preferences::default()
    });
}

#[test]
fn zellij_which_plan_it_is() {
    let kind = |words: &[&str], change: &dyn Fn(&mut Facts)| {
        let mut f = zellij_facts();
        change(&mut f);
        plan::validate(&open(words), &f)
            .map(|plan| plan.kind())
            .map_err(|why| why.to_string())
    };
    let running = live(&[("other", "running", ""), ("alpha-0a1b2c", "running", "")]);
    let exited = live(&[("alpha-0a1b2c", "exited", "")]);
    let current = live(&[("alpha-0a1b2c", "current", "")]);
    assert_eq!(kind(&["alpha"], &|_| {}), Ok(Kind::ZellijCreate));
    assert_eq!(
        kind(&["alpha"], &|f| f.live = running.clone()),
        Ok(Kind::ZellijAttach)
    );
    assert_eq!(
        kind(&["alpha"], &|f| f.live = exited.clone()),
        Ok(Kind::ZellijResurrect)
    );
    assert_eq!(
        kind(&["alpha"], &|f| f.live = current.clone()),
        Ok(Kind::Already)
    );
    // Inside the session of that name, whatever the listing says of it.
    assert_eq!(
        kind(&["alpha"], &|f| {
            f.live = running.clone();
            f.inside_zellij = Some("alpha-0a1b2c".to_string());
        }),
        Ok(Kind::Already)
    );
    // Inside another: still attach (it switches) or create (in the background).
    for inside in ["other", "?"] {
        assert_eq!(
            kind(&["alpha"], &|f| {
                f.live = running.clone();
                f.inside_zellij = Some(inside.to_string());
            }),
            Ok(Kind::ZellijAttach)
        );
        assert_eq!(
            kind(&["alpha"], &|f| f.inside_zellij = Some(inside.to_string())),
            Ok(Kind::ZellijCreate)
        );
    }
    let refused = |words: &[&str], change: &dyn Fn(&mut Facts), word: &str| {
        let why = kind(words, change).expect_err(&format!("{words:?} was planned"));
        assert!(why.contains(word), "{words:?}: {why}");
    };
    // A session of the name that nothing records as this project's is not adopted.
    for state in [&running, &exited, &current] {
        refused(
            &["alpha"],
            &|f| {
                f.live = state.clone();
                f.registry = Ok(None);
            },
            "nothing records that it is this project's",
        );
    }
    // What sessions there are could not be found out.
    refused(
        &["alpha"],
        &|f| {
            f.live = Live::Unknown(
                "`zellij list-sessions` failed (exit 1), so which zellij sessions there are is not known"
                    .to_string(),
            )
        },
        "Nothing was created or attached to",
    );
    // Startup commands and no layout file; a layout that cannot be read or transformed.
    refused(
        &["alpha", "--run", "dev"],
        &|f| f.layout.file = None,
        "startup commands need the layout as a file; no dev.kdl in ~/.config/zellij/layouts",
    );
    refused(
        &["alpha", "--run", "dev", "--layout", "ops"],
        &|f| {
            f.layout = Layout {
                name: "ops".to_string(),
                file: None,
            };
        },
        "no ops.kdl in ~/.config/zellij/layouts",
    );
    refused(
        &["alpha", "--run", "dev"],
        &|f| {
            f.layout.file = Some((
                PathBuf::from("/l/dev.kdl"),
                Err("it is not UTF-8".to_string()),
            ));
        },
        "/l/dev.kdl: it is not UTF-8",
    );
    refused(
        &["alpha"],
        &|f| {
            f.preferences = Ok(Preferences {
                startup: vec![("logs".to_string(), words(&["tail"]))],
                has_startup: true,
                ..Preferences::default()
            });
        },
        "dev.kdl: the layout has no pane named 'logs'",
    );
    refused(
        &["alpha", "--run", "dev"],
        &|f| {
            f.layout.file = Some((
                PathBuf::from("/l/dev.kdl"),
                Ok("layout {\n    pane name=\"run\"\n    pane name=\"run\"\n}\n".to_string()),
            ));
        },
        "2 panes named 'run'",
    );
    // With nothing to start, no file is needed and none is read.
    assert_eq!(
        kind(&["alpha"], &|f| f.layout.file = None),
        Ok(Kind::ZellijCreate)
    );
}

/// Creating: the registry, the layout written, what is said, then zellij, with the
/// editor in its environment. The generated layout is the Python's own
/// (`zellij-create-startup`), and `--run` takes the `run` pane.
#[test]
fn a_zellij_session_is_created_with_its_layout_and_nothing_else_starts_anything() {
    let mut f = zellij_facts();
    with_startup(&mut f);
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    assert_eq!(
        plan.starts(),
        [
            ("editor".to_string(), words(&["nvim", "."])),
            ("run".to_string(), words(&["mise", "run", "dev server"])),
        ]
    );
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    let layout = world.written.clone().unwrap();
    // (Under the state directory, with this system's separator.)
    let generated = Path::new("/state")
        .join("workspaces")
        .join("alpha-0a1b2c.kdl")
        .display()
        .to_string();
    assert_eq!(
        world.log,
        [
            "look: is /home/u/projects/alpha a directory".to_string(),
            "look: what is live in Zellij".to_string(),
            "record: alpha-0a1b2c = /home/u/projects/alpha".to_string(),
            "look: is /home/u/projects/alpha a directory".to_string(),
            format!("write: {generated} ({} bytes)", layout.len()),
            "say: creating alpha-0a1b2c in /home/u/projects/alpha with the dev layout".to_string(),
            "say:   editor pane starts: nvim .".to_string(),
            format!(
                "say:   run pane starts: {}",
                shell_join(&["mise", "run", "dev server"])
            ),
            format!(
                "hand over: zellij | --session | alpha-0a1b2c | --new-session-with-layout | {generated} (in /home/u/projects/alpha) with EDITOR=nvim VISUAL=nvim"
            ),
        ]
    );
    // The file is the Python's, but for the directory (the record's is its own world's).
    let record = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/phase2/open_reference/zellij-create-startup.snap"),
    )
    .unwrap()
    .replace("\r\n", "\n");
    let theirs = &record[record.find("// ~/.config/zellij/layouts/dev.kdl").unwrap()..];
    assert_eq!(
        layout.replace("/home/u/projects/alpha", "<ROOT>/home/projects/alpha"),
        theirs
    );

    // --run is the run pane's command, in place of a startup command for it.
    let plan = plan::validate(&open(&["alpha", "--run", "dev"]), &f).unwrap();
    assert_eq!(
        plan.starts()[1],
        ("run".to_string(), words(&["mise", "run", "dev"]))
    );
    assert_eq!(plan.starts().len(), 2);

    // Nothing to start: the layout by its name, nothing written.
    let mut plain = zellij_facts();
    plain.layout = Layout {
        name: "ops".to_string(),
        file: None,
    };
    let plan = plan::validate(
        &open(&["alpha", "--layout", "ops", "--editor", "hx"]),
        &plain,
    )
    .unwrap();
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        effects(&world.log),
        [
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "hand over: zellij | --session | alpha-0a1b2c | --new-session-with-layout | ops (in /home/u/projects/alpha) with EDITOR=hx VISUAL=hx",
        ]
    );
    assert_eq!(
        said(&world.log),
        ["creating alpha-0a1b2c in /home/u/projects/alpha with the ops layout"]
    );

    // From inside zellij: made in the background, then switched to; a failed create is
    // said and is not switched to.
    let mut f = zellij_facts();
    f.inside_zellij = Some("other".to_string());
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan.clone(), &mut world), 0);
    assert_eq!(
        effects(&world.log),
        [
            "record: alpha-0a1b2c = /home/u/projects/alpha",
            "run: [\"zellij\", \"attach\", \"--create-background\", \"alpha-0a1b2c\", \"options\", \"--default-layout\", \"dev\"] (in /home/u/projects/alpha)",
            "run: [\"zellij\", \"action\", \"switch-session\", \"alpha-0a1b2c\"] (in /home/u/projects/alpha)",
        ]
    );
    let mut world = Recorder {
        runs: vec![("--create-background", 4)],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 4);
    assert!(!world.log.iter().any(|line| line.contains("switch-session")));
    assert!(
        world
            .log
            .last()
            .unwrap()
            .starts_with("fail: zellij did not create alpha-0a1b2c in the background (exit 4)")
    );
    // Created, and the switch to it fails: said, with the switch's status (found by the
    // independent review of the implementation: it ended without a word).
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    let mut world = Recorder {
        runs: vec![("switch-session", 3)],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 3);
    assert_eq!(
        world.log.last().unwrap(),
        "say: ws: alpha-0a1b2c was created in the background, and zellij could not switch to it (exit 3); detach (Ctrl+S, then d) and run ws open again"
    );
}

/// Attaching and resurrecting start nothing: they have no layout, no command and no task,
/// whatever was asked for and whatever the preferences hold; they say so.
#[test]
fn attaching_and_resurrecting_cannot_start_anything() {
    for (state, kind, first) in [
        (
            "running",
            Kind::ZellijAttach,
            "attaching to alpha-0a1b2c: the running session, panes and processes as you left them",
        ),
        (
            "exited",
            Kind::ZellijResurrect,
            "resurrecting alpha-0a1b2c: zellij rebuilds its tabs and panes from its last save in /home/u/projects/alpha; commands in panes wait for Enter, other processes don't come back",
        ),
    ] {
        let mut f = zellij_facts();
        with_startup(&mut f);
        f.live = live(&[("alpha-0a1b2c", state, "")]);
        let plan =
            plan::validate(&open(&["alpha", "--run", "dev", "--layout", "ops"]), &f).unwrap();
        assert_eq!(plan.kind(), kind);
        assert!(plan.starts().is_empty() && plan.typed().is_empty());
        let mut world = Recorder {
            lives: vec![f.live.clone()],
            hand_over: 5,
            ..Recorder::default()
        };
        assert_eq!(execute::carry_out(plan.clone(), &mut world), 5);
        assert_eq!(
            world.log,
            [
                "look: is /home/u/projects/alpha a directory".to_string(),
                "look: what is live in Zellij".to_string(),
                "record: alpha-0a1b2c = /home/u/projects/alpha".to_string(),
                "look: is /home/u/projects/alpha a directory".to_string(),
                format!("say: {first}"),
                "say:   (startup commands run only when a session is created)".to_string(),
                "hand over: zellij | attach | alpha-0a1b2c (in /home/u/projects/alpha) with EDITOR=nvim VISUAL=nvim".to_string(),
            ],
            "{state}"
        );
        assert!(world.written.is_none(), "{state}: a layout was written");

        // From inside zellij it is a switch; one that fails is said, with its status.
        f.inside_zellij = Some("other".to_string());
        let inside = plan::validate(&open(&["alpha"]), &f).unwrap();
        let mut world = Recorder {
            lives: vec![f.live.clone()],
            runs: vec![("switch-session", 1)],
            ..Recorder::default()
        };
        assert_eq!(execute::carry_out(inside, &mut world), 1);
        assert_eq!(
            world.log[world.log.len() - 2..],
            [
                "run: [\"zellij\", \"action\", \"switch-session\", \"alpha-0a1b2c\"] (in /home/u/projects/alpha) with EDITOR=nvim VISUAL=nvim".to_string(),
                "say: ws: couldn't switch to alpha-0a1b2c from inside zellij; detach (Ctrl+S, then d) and run ws open again".to_string(),
            ]
        );

        // What it was when the plan was made is what it must still be.
        let other = if state == "running" {
            "exited"
        } else {
            "running"
        };
        for (now, word) in [
            (
                live(&[("alpha-0a1b2c", other, "")]),
                format!("it is now {other} (it was {state})"),
            ),
            (live(&[]), "it is no longer there".to_string()),
            (
                Live::Unknown(
                    "`zellij list-sessions` did not answer in time, so which zellij sessions there are is not known"
                        .to_string(),
                ),
                "Nothing was recorded or attached to".to_string(),
            ),
        ] {
            let mut world = Recorder {
                lives: vec![now],
                ..Recorder::default()
            };
            assert_eq!(execute::carry_out(plan.clone(), &mut world), 1);
            assert!(world.log.last().unwrap().contains(&word), "{:#?}", world.log);
            assert!(
                !world
                    .log
                    .iter()
                    .any(|line| line.starts_with("hand over: ")
                        || line.starts_with("run: ")
                        || line.starts_with("record: "))
            );
        }
    }
}

#[test]
fn a_zellij_creation_stops_where_it_fails() {
    let mut f = zellij_facts();
    with_startup(&mut f);
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    // The registry: nothing after it.
    let mut world = Recorder {
        record: Some("the registry could not be written".to_string()),
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan.clone(), &mut world), 1);
    assert_eq!(effects(&world.log).len(), 2);
    assert!(world.log.last().unwrap().starts_with("fail: "));
    // A session of the name that appeared: not written for, not created over.
    let mut world = Recorder {
        lives: vec![live(&[("alpha-0a1b2c", "running", "")])],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan.clone(), &mut world), 1);
    assert!(
        world
            .log
            .last()
            .unwrap()
            .contains("appeared while this was being opened")
    );
    assert!(world.written.is_none());
    assert!(
        !world
            .log
            .iter()
            .any(|line| line.starts_with("hand over: ") || line.starts_with("record: "))
    );
    // The layout cannot be written: no session.
    let mut world = Recorder {
        write: Some("no space left".to_string()),
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    let last = world.log.last().unwrap();
    assert!(
        last.contains("the session's layout could not be written")
            && last.contains("no session was created"),
        "{last}"
    );
    assert!(
        !world
            .log
            .iter()
            .any(|line| line.starts_with("hand over: ") || line.starts_with("say: "))
    );
}

/// `zellij list-sessions --no-formatting`, read for a decision (its forms from zellij's
/// own source): sessions, none (its sentence, exit 1), or not known.
#[test]
fn what_zellij_lists_is_known_or_it_is_not() {
    assert_eq!(
        sessions::zellij_answer(
            0,
            "other [Created 1m ago]\nalpha-0a1b2c [Created 2h 3m ago] (EXITED - attach to resurrect)\n\nzeta-111111 [Created 1h ago] (current)\n",
            ""
        ),
        live(&[
            ("other", "running", ""),
            ("alpha-0a1b2c", "exited", ""),
            ("zeta-111111", "current", "")
        ])
    );
    assert_eq!(sessions::zellij_answer(0, "", ""), live(&[]));
    assert_eq!(
        sessions::zellij_answer(1, "", "No active zellij sessions found.\n"),
        live(&[])
    );
    for (code, out, err, word) in [
        (1, "", "", "failed (exit 1)"),
        (
            1,
            "",
            "Error occurred: Os { code: 13 }\n",
            "failed (exit 1: Error occurred",
        ),
        (
            2,
            "",
            "No active zellij sessions found.\n",
            "failed (exit 2",
        ),
        (
            127,
            "",
            "[Errno 2] No such file or directory: 'zellij'",
            "failed (exit 127",
        ),
        (124, "", "", "did not answer in time"),
        (
            0,
            "something else entirely\n",
            "",
            "a line that is not a session's",
        ),
        (
            0,
            "a [Created 1m ago]\na [Created 2m ago]\n",
            "",
            "two sessions named a",
        ),
    ] {
        match sessions::zellij_answer(code, out, err) {
            Live::Unknown(why) => assert!(why.contains(word), "{out:?}: {why}"),
            known => panic!("{out:?} {err:?}: {known:?}"),
        }
    }
}

/// A creation or a typed line that was stopped at its deadline: what the core did with
/// it is not known, and that is what is said, with the limit that was really applied
/// (found by the independent review of the implementation: it named another limit and
/// said nothing of the shell that may be there). Nothing is typed or attached to after.
#[test]
fn a_creation_that_does_not_answer_says_what_is_not_known() {
    let mut f = hc_facts();
    f.hc_shell = Shell::Posix("zsh".to_string());
    let plan = plan::validate(&open(&["alpha", "--editor", "nvim", "--run", "dev"]), &f).unwrap();
    let mut world = Recorder {
        captures: vec![(
            "run",
            answer(execute::TIMED_OUT, "", "did not answer in 30 s"),
        )],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan.clone(), &mut world), 1);
    assert_eq!(
        world.log.last().unwrap(),
        "fail: hc run did not answer in 30 s. The shell alpha-0a1b2c may or may not have been made; nothing was typed into it and it was not attached to. Run ws open again: it attaches to the shell if it is there"
    );
    assert!(
        !world
            .log
            .iter()
            .any(|line| line.contains("| send |") || line.starts_with("hand over: "))
    );

    let mut world = Recorder {
        captures: vec![
            ("run", answer(0, MADE, "")),
            (
                "send",
                answer(execute::TIMED_OUT, "", "did not answer in 30 s"),
            ),
        ],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    let last = world.log.last().unwrap();
    assert!(
        last.contains(
            "hc send did not answer in 30 s: that line may or may not have been typed into t9"
        ) && last.contains("0 of 2 lines are known to have been typed; it was not attached to"),
        "{last}"
    );
    assert_eq!(
        world
            .log
            .iter()
            .filter(|line| line.contains("| send |"))
            .count(),
        1,
        "a line was typed after one that did not answer"
    );
    assert!(!world.log.iter().any(|line| line.starts_with("hand over: ")));
}

/// `--run` where nothing can start a task (the directory form, a tab): said, with the
/// command to run it, never dropped without a word (the Python dropped it).
#[test]
fn a_task_that_is_not_started_is_said() {
    let plan = plan::validate(&open(&["alpha", "--cd", "--run", "dev server"]), &facts()).unwrap();
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert_eq!(
        world.log.last().unwrap(),
        &format!(
            "say:   --run dev server: not started (no session was created); run it with: {}",
            shell_join(&["mise", "run", "dev server"])
        )
    );
    assert!(!world.log.iter().any(|line| line.starts_with("run: ")));

    let mut f = facts();
    f.wezterm = true;
    let plan = plan::validate(&open(&["alpha", "--tab", "--run", "dev"]), &f).unwrap();
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    let said = said(&world.log);
    assert_eq!(
        said,
        [
            "  --run dev: not started (a tab is opened with its shell only); run it with: mise run dev"
        ]
    );
    // Without --run nothing of the kind is said.
    let plan = plan::validate(&open(&["alpha", "--cd"]), &facts()).unwrap();
    let mut world = Recorder::default();
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    assert!(!world.log.iter().any(|line| line.contains("not started")));
}

/// What counts as this project's session, stated as it is and no further (decision H10,
/// and the independent review of the implementation): the registry holding this name for
/// this directory. A live session with no such entry is not attached to, and the refusal
/// does not offer `--cd` as a way on; an entry is written by every form of `open`
/// (`--cd` among them: the registry has no field that says a session was made), so it
/// is necessary evidence and not proof of who made the session.
#[test]
fn a_live_session_is_this_projects_only_by_the_registry() {
    for (mux, holder) in [
        (Mux::Hc, "hc attach alpha-0a1b2c"),
        (Mux::Zellij, "zellij attach alpha-0a1b2c"),
    ] {
        let mut f = if mux == Mux::Hc {
            hc_facts()
        } else {
            zellij_facts()
        };
        f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
        f.registry = Ok(None);
        let refusal = plan::validate(&open(&["alpha"]), &f)
            .unwrap_err()
            .to_string();
        assert!(
            refusal.contains("nothing records that it is this project's")
                && refusal.contains(&format!("attach to it yourself ({holder})"))
                && refusal.contains("end it and run ws open again"),
            "{refusal}"
        );
        assert!(!refusal.contains("--cd"), "{refusal}");
        // Another directory's entry under the name is no evidence either.
        f.registry = Ok(Some(registry_of(&[(
            "alpha-0a1b2c",
            Some("/somewhere/else"),
        )])));
        assert!(plan::validate(&open(&["alpha"]), &f).is_err());
        // This directory's entry is, whichever open wrote it.
        f.registry = Ok(Some(registry_of(&[(
            "alpha-0a1b2c",
            Some("/home/u/projects/alpha"),
        )])));
        let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
        assert!(matches!(plan.kind(), Kind::HcAttach | Kind::ZellijAttach));
        // And so is an entry in another spelling that was found to be this directory.
        f.registry = Ok(Some(registry_of(&[(
            "alpha-0a1b2c",
            Some("/home/u/link-to-alpha"),
        )])));
        assert!(plan::validate(&open(&["alpha"]), &f).is_err());
        f.also = vec!["/home/u/link-to-alpha".to_string()];
        assert!(plan::validate(&open(&["alpha"]), &f).is_ok());
    }
    // In the session itself: said as it is, with nothing to attach to.
    let mut f = hc_facts();
    f.live = live(&[("alpha-0a1b2c", "current", "t3")]);
    f.inside_hc = Some("t3".to_string());
    f.registry = Ok(None);
    let refusal = plan::validate(&open(&["alpha"]), &f)
        .unwrap_err()
        .to_string();
    assert!(
        refusal.contains("You are in it; nothing was recorded or changed")
            && !refusal.contains("attach to it yourself"),
        "{refusal}"
    );
}

/// From inside another herdr-core terminal, with a live terminal of this workspace's name
/// that nothing records as this project's: said as that, and `--cd` (which would record
/// an entry and so make it this project's) is not offered (found by the second
/// independent review). With no such terminal the Python's own words stand.
#[test]
fn inside_herdr_core_the_cd_advice_is_not_given_over_an_unrecorded_terminal() {
    let mut f = hc_facts();
    f.inside_hc = Some("t7".to_string());
    f.live = live(&[("alpha-0a1b2c", "running", "t3"), ("x", "current", "t7")]);
    f.registry = Ok(None);
    let refusal = plan::validate(&open(&["alpha"]), &f)
        .unwrap_err()
        .to_string();
    assert!(
        refusal.contains("nothing records that it is this project's") && !refusal.contains("--cd"),
        "{refusal}"
    );
    // Recorded as this project's: the Python's refusal (detach first), as recorded.
    let f2 = {
        let mut f = hc_facts();
        f.inside_hc = Some("t7".to_string());
        f.live = live(&[("alpha-0a1b2c", "running", "t3"), ("x", "current", "t7")]);
        f
    };
    let refusal = plan::validate(&open(&["alpha"]), &f2)
        .unwrap_err()
        .to_string();
    assert!(
        refusal.starts_with("this is herdr-core terminal t7: detach"),
        "{refusal}"
    );
    // No terminal of the name: the same.
    f.live = live(&[("x", "current", "t7")]);
    let refusal = plan::validate(&open(&["alpha"]), &f)
        .unwrap_err()
        .to_string();
    assert!(
        refusal.starts_with("this is herdr-core terminal t7: detach"),
        "{refusal}"
    );
}

/// Every kind looks at the directory again before it records anything: one that went
/// away between deciding and doing leaves nothing recorded, attached to or said as done.
#[test]
fn a_directory_that_went_away_stops_every_kind_before_the_registry() {
    let mut plans = Vec::new();
    let mut f = hc_facts();
    f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
    plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
    f.live = live(&[("alpha-0a1b2c", "current", "t3")]);
    f.inside_hc = Some("t3".to_string());
    plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
    plans.push(plan::validate(&open(&["alpha"]), &hc_facts()).unwrap());
    for state in ["running", "exited"] {
        let mut f = zellij_facts();
        f.live = live(&[("alpha-0a1b2c", state, "")]);
        plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
    }
    plans.push(plan::validate(&open(&["alpha"]), &zellij_facts()).unwrap());
    plans.push(plan::validate(&open(&["alpha", "--cd"]), &facts()).unwrap());
    let mut kinds = Vec::new();
    for plan in plans {
        kinds.push(plan.kind());
        let mut world = Recorder {
            directory_gone: true,
            ..Recorder::default()
        };
        assert_eq!(execute::carry_out(plan, &mut world), 1);
        assert_eq!(
            effects(&world.log).len(),
            1,
            "only the failure: {:#?}",
            world.log
        );
        assert!(world.log.last().unwrap().contains("Nothing was recorded"));
    }
    assert_eq!(
        kinds,
        [
            Kind::HcAttach,
            Kind::Already,
            Kind::HcCreate,
            Kind::ZellijAttach,
            Kind::ZellijResurrect,
            Kind::ZellijCreate,
            Kind::Directory
        ]
    );
}

/// Stage 2.6d: inside the registry's transaction (its lock held, before the registry is
/// read) every kind asks again whether the directory is still one, and then the caller's
/// own question (`open_project`'s `still`, passed through `carry_out_with`): either failing
/// is said, and nothing is written, started, typed, attached to or handed back.
#[test]
fn the_directory_and_the_callers_question_are_asked_again_inside_the_registrys_transaction() {
    let plans = || {
        let mut plans = Vec::new();
        let mut f = hc_facts();
        f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
        plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
        f.live = live(&[("alpha-0a1b2c", "current", "t3")]);
        f.inside_hc = Some("t3".to_string());
        plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
        plans.push(plan::validate(&open(&["alpha"]), &hc_facts()).unwrap());
        for state in ["running", "exited"] {
            let mut f = zellij_facts();
            f.live = live(&[("alpha-0a1b2c", state, "")]);
            plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
        }
        plans.push(plan::validate(&open(&["alpha"]), &zellij_facts()).unwrap());
        plans.push(plan::validate(&open(&["alpha", "--cd"]), &facts()).unwrap());
        let mut f = facts();
        f.wezterm = true;
        plans.push(plan::validate(&open(&["alpha", "--tab"]), &f).unwrap());
        plans
    };
    let nothing_after = |log: &[String], what: &str| {
        let at = log
            .iter()
            .position(|line| line.starts_with("record: "))
            .unwrap_or_else(|| panic!("{what}: not recorded: {log:#?}"));
        let after: Vec<&String> = log[at + 1..]
            .iter()
            .filter(|line| !line.starts_with("look: is "))
            .collect();
        assert_eq!(
            after.len(),
            1,
            "{what}: only the failure after it: {log:#?}"
        );
        assert!(after[0].starts_with("fail: "), "{what}: {log:#?}");
        after[0].clone()
    };
    for plan in plans() {
        let kind = plan.kind();
        // The directory gone between the first look and the transaction.
        let mut world = Recorder {
            gone_from_look: Some(2),
            lives: vec![live(&[("alpha-0a1b2c", "running", "t3")])],
            ..Recorder::default()
        };
        if matches!(kind, Kind::ZellijResurrect) {
            world.lives = vec![live(&[("alpha-0a1b2c", "exited", "")])];
        }
        if matches!(kind, Kind::ZellijAttach) {
            world.lives = vec![live(&[("alpha-0a1b2c", "running", "")])];
        }
        if matches!(kind, Kind::HcCreate | Kind::ZellijCreate) {
            world.lives = Vec::new();
        }
        let lives = world.lives.clone();
        let asked = std::cell::Cell::new(0);
        let outcome = execute::carry_out_with(
            plan.clone(),
            &mut || {
                asked.set(asked.get() + 1);
                Ok(())
            },
            &mut world,
        );
        assert_eq!(outcome, 1, "{kind:?}: {:#?}", world.log);
        let failed = nothing_after(&world.log, &format!("{kind:?}, the directory"));
        assert!(
            failed.ends_with("is not one now. Nothing was recorded or done"),
            "{kind:?}: {failed}"
        );
        assert_eq!(
            asked.get(),
            0,
            "{kind:?}: asked after the directory was gone"
        );

        // The caller's question failing there.
        let mut world = Recorder {
            lives,
            ..Recorder::default()
        };
        let outcome = execute::carry_out_with(
            plan,
            &mut || {
                asked.set(asked.get() + 1);
                Err("the picked directory is not the one listed".to_string())
            },
            &mut world,
        );
        assert_eq!(outcome, 1, "{kind:?}: {:#?}", world.log);
        let failed = nothing_after(&world.log, &format!("{kind:?}, the question"));
        assert_eq!(
            failed, "fail: the picked directory is not the one listed",
            "{kind:?}"
        );
        assert_eq!(asked.get(), 1, "{kind:?}: asked once, inside");
    }
}

/// The attach is to the terminal that was validated, not to whatever holds the name when
/// the attach is made (decided 2026-12-11). The name given to another terminal:
/// before the second look, the open stops (the look sees another address); after it,
/// the command that is started names the original address, so the replacement is not
/// what is attached to, whatever the core then answers.
#[test]
fn a_name_given_to_another_terminal_does_not_move_the_attach() {
    let mut f = hc_facts();
    f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
    let plan = plan::validate(&open(&["alpha"]), &f).unwrap();
    assert_eq!(plan.kind(), Kind::HcAttach);
    // Before the look: seen, and nothing is recorded or attached to.
    let mut world = Recorder {
        lives: vec![live(&[
            ("alpha-0a1b2c", "running", "t8"),
            ("old", "running", "t3"),
        ])],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan.clone(), &mut world), 1);
    assert!(
        !world
            .log
            .iter()
            .any(|line| line.starts_with("hand over: ") || line.starts_with("record: "))
    );
    // After the look (the stand-in cannot be asked again: the executor does not ask):
    // what is handed over to names t3, and the name appears nowhere in it.
    let mut world = Recorder {
        lives: vec![live(&[("alpha-0a1b2c", "running", "t3")])],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    let handed = world.log.last().unwrap();
    assert_eq!(
        handed,
        "hand over: hc | attach | --history | 1000 | t3 (in /home/u/projects/alpha)"
    );
    assert!(!handed.contains("alpha-0a1b2c"));
    // At the second look another live terminal has taken the address as its NAME: which
    // of the two `hc attach t3` would reach is not documented, so nothing is attached to.
    let plan = {
        let mut f = hc_facts();
        f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
        plan::validate(&open(&["alpha"]), &f).unwrap()
    };
    let mut world = Recorder {
        lives: vec![live(&[
            ("alpha-0a1b2c", "running", "t3"),
            ("t3", "running", "t12"),
        ])],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 1);
    assert!(
        world
            .log
            .last()
            .unwrap()
            .contains("is now named t3, which is also the address of alpha-0a1b2c"),
        "{:#?}",
        world.log
    );
    assert!(
        !world
            .log
            .iter()
            .any(|line| line.starts_with("hand over: ") || line.starts_with("record: "))
    );

    // A new terminal: the same. What is typed into and attached to is the address of
    // this run's own `hc run`, with the name in no command after the creation.
    let mut f = hc_facts();
    f.hc_shell = Shell::Posix("zsh".to_string());
    let plan = plan::validate(&open(&["alpha", "--run", "dev"]), &f).unwrap();
    let mut world = Recorder {
        captures: vec![("run", answer(0, MADE, ""))],
        ..Recorder::default()
    };
    assert_eq!(execute::carry_out(plan, &mut world), 0);
    let after: Vec<&String> = world
        .log
        .iter()
        .skip_while(|line| !line.starts_with("start: hc | run "))
        .skip(1)
        .filter(|line| line.starts_with("start: ") || line.starts_with("hand over: "))
        .collect();
    assert_eq!(after.len(), 2, "{after:#?}");
    for line in after {
        assert!(
            line.contains(" | t9") && !line.contains("alpha-0a1b2c"),
            "{line}"
        );
    }

    // An existing terminal whose address is not this core's own form, or is also another
    // live terminal's name, is not attached to at all.
    for (listing, why) in [
        (
            live(&[("alpha-0a1b2c", "running", "box/t3")]),
            "is not a terminal's address on this core",
        ),
        (
            live(&[("alpha-0a1b2c", "running", "tty")]),
            "is not a terminal's address on this core",
        ),
        (
            live(&[("alpha-0a1b2c", "running", "")]),
            "is not a terminal's address on this core",
        ),
        (
            live(&[("alpha-0a1b2c", "running", "t3"), ("t3", "running", "t5")]),
            "another live terminal is named t3",
        ),
    ] {
        let mut f = hc_facts();
        f.live = listing;
        let refusal = plan::validate(&open(&["alpha"]), &f)
            .unwrap_err()
            .to_string();
        assert!(refusal.contains(why), "{refusal}");
    }
}

/// An attach, a resurrection and "already in it" rest on the registry holding this name
/// for this directory, and that is asked again each time the registry is read to be
/// written (decided 2026-12-11): an entry that has gone, become another directory's or
/// lost its directory between deciding and writing stops the open, and the entry is not
/// written back as if it had been there. A creation needs no entry and makes one.
#[test]
fn the_ownership_an_attach_rests_on_must_still_be_there_when_it_is_recorded() {
    let mut plans = Vec::new();
    let mut f = hc_facts();
    f.live = live(&[("alpha-0a1b2c", "running", "t3")]);
    plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
    f.live = live(&[("alpha-0a1b2c", "current", "t3")]);
    f.inside_hc = Some("t3".to_string());
    plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
    for state in ["running", "exited", "current"] {
        let mut f = zellij_facts();
        f.live = live(&[("alpha-0a1b2c", state, "")]);
        plans.push(plan::validate(&open(&["alpha"]), &f).unwrap());
    }
    let kinds: Vec<Kind> = plans.iter().map(plan::Plan::kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::HcAttach,
            Kind::Already,
            Kind::ZellijAttach,
            Kind::ZellijResurrect,
            Kind::Already
        ]
    );
    for plan in &plans {
        let live_now = match plan.kind() {
            Kind::HcAttach => live(&[("alpha-0a1b2c", "running", "t3")]),
            Kind::ZellijAttach => live(&[("alpha-0a1b2c", "running", "")]),
            _ => live(&[("alpha-0a1b2c", "exited", "")]),
        };
        for (what, registry, none, why) in [
            ("no registry", None, true, "it is no longer there"),
            (
                "another workspace only",
                Some(registry_of(&[(
                    "beta-111111",
                    Some("/home/u/projects/beta"),
                )])),
                false,
                "it is no longer there",
            ),
            (
                "another directory's",
                Some(registry_of(&[("alpha-0a1b2c", Some("/somewhere/else"))])),
                false,
                "it is now /somewhere/else's",
            ),
            (
                "no directory",
                Some(registry_of(&[("alpha-0a1b2c", None)])),
                false,
                "it now has no directory",
            ),
        ] {
            let mut world = Recorder {
                registry,
                no_registry: none,
                lives: vec![live_now.clone()],
                ..Recorder::default()
            };
            assert_eq!(execute::carry_out(plan.clone(), &mut world), 1, "{what}");
            let last = world.log.last().unwrap();
            assert!(
                last.starts_with(
                    "fail: the registry's entry that says alpha-0a1b2c is this directory's"
                ) && last.contains(why),
                "{:?} {what}: {last}",
                plan.kind()
            );
            assert!(
                !world.log.iter().any(|line| line.starts_with("hand over: ")
                    || line.starts_with("run: ")
                    || line.starts_with("say: ")),
                "{:?} {what}: {:#?}",
                plan.kind(),
                world.log
            );
        }
        // Still there: carried out.
        let mut world = Recorder {
            lives: vec![live_now],
            ..Recorder::default()
        };
        assert_eq!(
            execute::carry_out(plan.clone(), &mut world),
            0,
            "{:?}",
            plan.kind()
        );
    }
    // A creation rests on no entry: with none, it is made.
    for (registry, none) in [
        (None, true),
        (Some(registry_of(&[("beta-111111", Some("/b"))])), false),
    ] {
        let mut world = Recorder {
            registry,
            no_registry: none,
            captures: vec![("run", answer(0, MADE, ""))],
            ..Recorder::default()
        };
        let plan = plan::validate(&open(&["alpha"]), &hc_facts()).unwrap();
        assert_eq!(execute::carry_out(plan, &mut world), 0);
    }
}

/// "Already in it" with `--run`: the task is not started, and that is said (decided
/// 2026-12-11), as in the directory and tab forms.
#[test]
fn already_in_the_session_says_a_task_was_not_started() {
    let mut f = hc_facts();
    f.live = live(&[("alpha-0a1b2c", "current", "t3")]);
    f.inside_hc = Some("t3".to_string());
    let mut z = zellij_facts();
    z.live = live(&[("alpha-0a1b2c", "current", "")]);
    for facts in [f, z] {
        let plan = plan::validate(&open(&["alpha", "--run", "dev"]), &facts).unwrap();
        assert_eq!(plan.kind(), Kind::Already);
        let mut world = Recorder::default();
        assert_eq!(execute::carry_out(plan, &mut world), 0);
        assert_eq!(
            said(&world.log),
            [
                "already in alpha-0a1b2c (/home/u/projects/alpha)",
                "  --run dev: not started (this terminal is the workspace already); run it with: mise run dev",
            ]
        );
        let plan = plan::validate(&open(&["alpha"]), &facts).unwrap();
        let mut world = Recorder::default();
        assert_eq!(execute::carry_out(plan, &mut world), 0);
        assert_eq!(said(&world.log).len(), 1);
    }
}

/// The Windows boundary as an open is really decided on it (`windows_boundary_of_open`,
/// which is what gathering the facts calls on Windows): the path as held and the path it
/// resolves to must both be inside. A path that is local, short and plainly asked for is
/// refused when what it resolves to is on a network or redirected drive, is a share, is
/// 260 UTF-16 units long, or is on a drive whose kind cannot be read. The drive's kind is
/// handed in here (no share, mapped drive or DFS path is touched), and the refusal comes
/// before there is a plan: nothing is recorded, started or handed back for it.
#[test]
fn a_path_accepted_as_asked_is_refused_when_it_resolves_outside_the_boundary() {
    use ws::workspace::identity::{Drive, windows_boundary_of_open};
    let drives = |root: &str| match root {
        r"C:\" | r"D:\" => Drive::Local,
        r"Z:\" => Drive::Remote,
        _ => Drive::Unknown,
    };
    let here = r"C:\Users\u";
    let held = r"C:\Users\u\projects\link";
    // Inside as held and as resolved: opened.
    for resolved in [held, r"C:\Users\u\projects\alpha", r"D:\work\alpha"] {
        assert_eq!(
            windows_boundary_of_open(Some(held), held, resolved, here, &drives),
            Ok(()),
            "{resolved}"
        );
    }
    let long = format!(r"C:\{}", "a".repeat(257));
    assert_eq!(long.encode_utf16().count(), 260);
    let just_under = format!(r"C:\{}", "a".repeat(256));
    assert_eq!(
        windows_boundary_of_open(Some(held), held, &just_under, here, &drives),
        Ok(())
    );
    // Two UTF-16 units to a character: 130 of them and the root are 263 units, 133 chars.
    let astral = format!(r"C:\{}", "\u{1f600}".repeat(130));
    assert!(astral.chars().count() < 260 && astral.encode_utf16().count() >= 260);
    for (resolved, why) in [
        (
            r"Z:\share\alpha".to_string(),
            "drive Z: is a network or redirected drive",
        ),
        (
            r"Q:\alpha".to_string(),
            "what kind of drive Q: is could not be read",
        ),
        (
            r"\\server\share\alpha".to_string(),
            "is not a path on a drive of this machine",
        ),
        (
            r"\\?\Volume{0000}\alpha".to_string(),
            "is not a path on a drive of this machine",
        ),
        (long, "260 UTF-16 units long"),
        (astral, "UTF-16 units long"),
    ] {
        let refusal = windows_boundary_of_open(Some(held), held, &resolved, here, &drives)
            .expect_err(&resolved);
        assert!(
            refusal.starts_with(&format!(
                "{held} is not opened as a workspace: as resolved ("
            )) && refusal.contains(why),
            "{resolved}: {refusal}"
        );
        // Decided on that fact, there is no plan: so nothing to record, start or hand back.
        let mut f = facts();
        f.windows = true;
        f.path = PathBuf::from(held);
        f.established = Err(refusal.clone());
        for words in [
            &["alpha"][..],
            &["alpha", "--cd"],
            &["alpha", "--tab"],
            &["alpha", "--run", "dev"],
        ] {
            let refused = plan::validate(&open(words), &f).unwrap_err().to_string();
            assert_eq!(refused, refusal, "{words:?}");
        }
    }
    // What was held of the path as asked still holds: the extended form, the length and
    // the drive of the path as held are refused whatever it resolves to.
    let fine = r"C:\Users\u\projects\alpha";
    let long_held = format!(r"C:\{}", "b".repeat(257));
    for (asked, held, why) in [
        (r"\\?\C:\Users\u\projects\alpha", fine, "extended form"),
        (r"Z:\alpha", r"Z:\alpha", "network or redirected drive"),
        (
            long_held.as_str(),
            long_held.as_str(),
            "260 UTF-16 units long",
        ),
    ] {
        let refusal = windows_boundary_of_open(Some(asked), held, fine, here, &drives).unwrap_err();
        assert!(
            refusal.contains(why) && !refusal.contains("as resolved"),
            "{refusal}"
        );
    }
}

/// The listing an attach's address comes from is read as strictly as a creation's answer
/// (found by the third independent review): a member written twice, or two terminals at
/// one address, is not known, and unknown never creates or attaches.
#[test]
fn a_listing_that_contradicts_itself_is_not_known() {
    for (out, why) in [
        (
            "{\"terminals\":[{\"address\":\"t3\",\"address\":\"t5\",\"name\":\"alpha-0a1b2c\"}]}",
            "something that is not its JSON",
        ),
        (
            "{\"terminals\":[{\"address\":\"t3\",\"name\":\"alpha-0a1b2c\"}],\"terminals\":[]}",
            "something that is not its JSON",
        ),
        (
            "{\"terminals\":[{\"address\":\"t4\",\"name\":\"a\"},{\"address\":\"t4\",\"name\":\"b\"}]}",
            "listed two terminals at the address t4",
        ),
        (
            "{\"terminals\":[{\"address\":\"t4\"},{\"address\":\"t4\",\"name\":\"b\"}]}",
            "listed two terminals at the address t4",
        ),
    ] {
        match sessions::herdr_core_answer(0, out, "", "") {
            Live::Unknown(said) => assert!(said.contains(why), "{out}: {said}"),
            known => panic!("{out}: {known:?}"),
        }
    }
}
