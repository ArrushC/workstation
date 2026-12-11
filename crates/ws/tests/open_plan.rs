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

use ws::workspace::args::{self, Open, Parsed};
use ws::workspace::plan::execute::{self, Effects};
use ws::workspace::plan::{self, Facts, Kind};
use ws::workspace::prefs::{self, Preferences};
use ws::workspace::registry::{self, Registry};
use ws::workspace::sessions::Mux;

fn open(words: &[&str]) -> Open {
    let words: Vec<std::ffi::OsString> = words.iter().map(std::ffi::OsString::from).collect();
    match args::parse_all(&words) {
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
    }
}

/// A registry with these entries (name, path), read from text as a real one is.
fn registry_of(entries: &[(&str, Option<&str>)]) -> Registry {
    let dir = std::env::temp_dir().join(format!(
        "ws-open-plan-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("workspaces.json");
    let body: Vec<String> = entries
        .iter()
        .map(|(name, path)| match path {
            Some(path) => format!("\"{name}\": {{\"path\": \"{path}\"}}"),
            None => format!("\"{name}\": {{}}"),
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
    /// What the registry "is" when the transaction reads it (for the check it makes).
    registry: Option<Registry>,
    hand_back: Option<String>,
    directory_gone: bool,
    run: i32,
    tasks: (Vec<(String, String)>, String),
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
        free: &dyn Fn(Option<&Registry>) -> Result<(), String>,
    ) -> Result<(), String> {
        self.log.push(format!("record: {session} = {path}"));
        // As the real transaction does: the caller's check, on what was just read.
        free(self.registry.as_ref())?;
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
        !self.directory_gone
    }
    fn run(&mut self, argv: &[String], _cwd: Option<&Path>) -> i32 {
        self.log.push(format!("run: {argv:?}"));
        self.run
    }
    fn tasks(&mut self, path: &Path) -> (Vec<(String, String)>, String) {
        self.log.push(format!("ask: tasks of {}", path.display()));
        self.tasks.clone()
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
/// with the registry first.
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
            "record: alpha-0a1b2c = /home/u/projects/alpha",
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
            "cd '/home/u/projects/beta tools'",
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
            world.log,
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
    assert_eq!(world.log.len(), 2, "{:#?}", world.log);
    assert!(world.log[1].starts_with(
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
    assert_eq!(effects(&world.log).len(), 2);
    assert!(
        world.log.last().unwrap().contains(
            "was a directory a moment ago and is not one now. The workspace was recorded"
        )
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
