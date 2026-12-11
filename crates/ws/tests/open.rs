//! `ws open`, native whole (stage 2.4b, 0.1.16; its three read-only forms were 2.4a's).
//!
//! What is here is what the differential cases (`phase2.rs`, `support/open_cases.rs`)
//! cannot hold, because they compare two runs in two directories or run only forms that
//! write nothing:
//!
//! - the argument parser against the Python's own parser, over a record of it, and the
//!   character tables it reads against the pinned Python's;
//! - that no form of `open` reaches a Python, where the only interpreter there is a trap
//!   that does nothing;
//! - session identity, where the Python and the Rust name the same paths;
//! - argument resolution against the Python's;
//! - the preview a Python picker asks this binary for;
//! - that a listing or a preview starts nothing but its questions, and what it asks;
//! - the pin guard, time limits, and malformed input the two answer differently.
//!
//! Nothing here reaches a program of the machine's: every world is `isolated` (its PATH is
//! its own stand-ins), and where this test's own process would ask something of the host
//! (zoxide, the home directory) the question is handed in instead.

#[path = "support/worlds.rs"]
mod worlds;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use worlds::{Seen, World, python};
use ws::workspace::args;
use ws::workspace::open::{Named, Resolved};
use ws::workspace::{discover, identity, open, shlex};

/// Only this world's own programs can be found.
fn isolated(world: &World) {
    world.write("only-world-path", "");
}

fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn record(name: &str) -> Vec<serde_json::Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/phase2")
        .join(name);
    let text = std::fs::read_to_string(&file).unwrap();
    let mut cases: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    let head = cases.remove(0);
    assert_eq!(
        head["cases"].as_u64().unwrap() as usize,
        cases.len(),
        "{name}: the record is not whole"
    );
    assert!(head["python"].as_str().is_some(), "{name}: no provenance");
    cases
}

// --- the argument parser and the partial-routing boundary ----------------------------------

/// Stage 2.4b, step 0. The record of the Python's parser is the one that was accepted with
/// 0.1.15, byte for byte: 20,477 command lines and what each parses to. It is extended by
/// a second record beside it (`open_messages.json`) and is itself never rewritten.
#[test]
fn the_parser_record_is_the_one_that_was_accepted() {
    use sha2::{Digest, Sha256};
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/open_args.json");
    // (As git holds it: a Windows checkout may give the file CRLF line endings.)
    let bytes: Vec<u8> = std::fs::read(file)
        .unwrap()
        .into_iter()
        .filter(|byte| *byte != b'\r')
        .collect();
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        digest, "9cc74d33490cfd5bfa3aaa30a8b1862aad9378ade2b5643ad151f1bc4b67a051",
        "open_args.json is not the record accepted at stage 2.4a"
    );
    assert_eq!(record("open_args.json").len(), 20477);
}

/// What the Python's parser says for every command line it refuses, its usage line and
/// its help, as the pinned Python words them at 80 columns (the owner's decision H2):
/// one message for each error of the first record, in its order, and nothing else.
#[test]
fn the_message_record_covers_every_error_of_the_parser_record() {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/open_messages.json");
    let mut messages: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let head = messages.remove(0);
    assert!(head["python"].as_str().unwrap().starts_with("3.14."));
    assert_eq!(head["columns"], 80);
    assert_eq!(head["errors"].as_u64().unwrap() as usize, messages.len());
    let (usage, help) = (
        head["usage"].as_str().unwrap(),
        head["help"].as_str().unwrap(),
    );
    assert!(usage.starts_with("usage: ws open [-h] "), "{usage}");
    assert!(
        help.starts_with(usage) && help.contains("\noptions:\n"),
        "{help}"
    );
    // Uncoloured, and no wider than was asked.
    assert!(!help.contains('\u{1b}'));
    assert!(help.lines().all(|line| line.chars().count() <= 80));
    // The two options the Python hides from its help are not in it.
    assert!(!help.contains("--names") && !help.contains("--preview"));
    let errors: Vec<serde_json::Value> = record("open_args.json")
        .into_iter()
        .filter(|case| case[1] == "error")
        .collect();
    assert_eq!(errors.len(), messages.len());
    for (error, message) in errors.iter().zip(&messages) {
        assert_eq!(
            error[0], message[0],
            "the two records are in different orders"
        );
        let text = message[1].as_str().unwrap();
        assert!(!text.is_empty() && !text.contains('\n'), "{message}");
    }
    // The records a parser must keep apart are each there.
    for kind in [
        "ambiguous option: ",
        "unrecognized arguments: ",
        ": expected one argument",
        ": ignored explicit argument ",
    ] {
        assert!(
            messages
                .iter()
                .any(|m| m[1].as_str().unwrap().contains(kind)),
            "no message of the kind {kind:?}"
        );
    }
}

/// Stage 2.4b. The whole parser: for every command line of the record it gives exactly
/// what the Python's parser gives: the values, the help, or an error, and for an error
/// the Python's own message, word for word. (One answer differs by decision, H1:
/// `--preview` with no project, which the Python parses and then stops on with a
/// traceback, is a usage error.)
#[test]
fn the_whole_parser_gives_the_pythons_answer_for_every_command_line() {
    use ws::workspace::args::Parsed;
    let cases = record("open_args.json");
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/open_messages.json");
    let mut messages: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let head = messages.remove(0);
    assert_eq!(args::USAGE, head["usage"].as_str().unwrap());
    assert_eq!(args::HELP, head["help"].as_str().unwrap());
    let mut messages = messages.iter();
    let (mut opened, mut helped, mut refused, mut decided, mut wrong) = (0, 0, 0, 0, Vec::new());
    for case in &cases {
        let argv: Vec<&str> = case[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| word.as_str().unwrap())
            .collect();
        let ours = args::parse(&words(&argv));
        match &case[1] {
            serde_json::Value::Array(theirs) => {
                let text = |at: usize| theirs[at].as_str().map(str::to_string);
                let flag = |at: usize| theirs[at].as_bool().unwrap();
                let theirs = args::Open {
                    project: text(0),
                    layout: text(1),
                    editor: text(2),
                    run: text(3),
                    cd: flag(4),
                    tab: flag(5),
                    list: flag(6),
                    names: flag(7),
                    prefs: flag(8),
                    preview: flag(9),
                };
                if theirs.preview && !theirs.prefs && theirs.project.is_none() {
                    decided += 1;
                    if ours != Parsed::Error("argument --preview: expected a project".to_string()) {
                        wrong.push(format!("{argv:?}: {ours:?}"));
                    }
                    continue;
                }
                opened += 1;
                if ours != Parsed::Open(theirs.clone()) {
                    wrong.push(format!(
                        "{argv:?}: the Python {theirs:?}, the Rust {ours:?}"
                    ));
                }
            }
            serde_json::Value::String(outcome) if outcome == "help" => {
                helped += 1;
                if ours != Parsed::Help {
                    wrong.push(format!(
                        "{argv:?}: the Python prints the help, the Rust {ours:?}"
                    ));
                }
            }
            _ => {
                refused += 1;
                let message = messages.next().unwrap();
                assert_eq!(message[0], case[0]);
                let theirs = message[1].as_str().unwrap();
                if ours != Parsed::Error(theirs.to_string()) {
                    wrong.push(format!(
                        "{argv:?}: the Python says {theirs:?}, the Rust {ours:?}"
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ, the first:\n{}",
        wrong.len(),
        cases.len(),
        wrong[..wrong.len().min(25)].join("\n")
    );
    assert_eq!(opened + helped + refused + decided, 20477);
    assert_eq!((helped, refused), (3203, 12834));
    println!("{opened} parsed, {helped} help, {refused} errors, {decided} decided otherwise (H1)");
    // What a usage error prints: the usage line, then the error.
    assert_eq!(
        args::usage_error("x"),
        format!("{}ws open: error: x\n", head["usage"].as_str().unwrap())
    );
}

/// The two character tables the parser reads (a digit of any script, what is not
/// printable) are the pinned Python's, whole: the file is what the generator prints.
/// Only under a Python with the same Unicode data (3.14 has 16.0.0).
#[test]
fn the_character_tables_are_the_pinned_pythons() {
    let Some(python) = python() else { return };
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/unicode_tables.py");
    let version = std::process::Command::new(&python)
        .args([
            "-I",
            "-c",
            "import unicodedata; print(unicodedata.unidata_version)",
        ])
        .output()
        .unwrap();
    if String::from_utf8_lossy(&version.stdout).trim() != "16.0.0" {
        eprintln!("not the pinned Python's Unicode data (16.0.0): the tables were not compared");
        return;
    }
    let made = std::process::Command::new(&python)
        .arg("-I")
        .arg(&script)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let plain = |text: &str| text.replace('\r', "");
    assert_eq!(
        plain(&String::from_utf8(made.stdout).unwrap()),
        plain(include_str!("../src/workspace/unicode.rs")),
        "src/workspace/unicode.rs is not what tests/support/unicode_tables.py prints"
    );
}

/// Command lines the record does not hold (clusters of one-letter options, values that
/// need quoting in the message, words that are not ASCII), asked of the Python's parser
/// now and of the Rust: the same answer, the message included. Only under the pinned
/// Python, whose wording the messages are.
#[test]
fn the_whole_parser_agrees_with_the_python_beyond_the_record() {
    use ws::workspace::args::Parsed;
    let Some(python) = python() else { return };
    let version = std::process::Command::new(&python)
        .args(["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .output()
        .unwrap();
    if String::from_utf8_lossy(&version.stdout).trim() != "3.14" {
        eprintln!("not the pinned Python (3.14): the extra command lines were not compared");
        return;
    }
    let lines: &[&[&str]] = &[
        &["-hx"],
        &["-h=x"],
        &["-hh"],
        &["-h-x"],
        &["-xh"],
        &["--=x"],
        &["---"],
        &["--"],
        &["--list=it's"],
        &["--list=say \"hi\""],
        &["--list=it's \"both\""],
        &["--cd=a\\b"],
        &["--tab=caf\u{e9}"],
        &["--names=\u{1f600}"],
        &["--list=a\tb"],
        &["--list=a\nb"],
        &["--layout", "--", "x"],
        &["--layout=--x"],
        &["--layout=", "p"],
        &["--run", "a b"],
        &["--run", "-1"],
        &["--run", "-.5"],
        &["--run", "-x y"],
        &["-1", "--list"],
        &["-.5"],
        &["-1x"],
        &["- x"],
        &["--unknown thing"],
        &["--un=x y"],
        &["caf\u{e9}", "--cd"],
        &["p", "--", "--list"],
        &["--", "p", "--list"],
        &["p", "--"],
        &["--", "p"],
        &["--", "--"],
        &["--", "--", "--"],
        &["p", "q"],
        &["p", "--cd", "q"],
        &["--cd", "p", "--tab", "q", "r"],
        &["--preview", "--prefs"],
        &["--prefs", "--preview"],
        &["--e", "hx", "--la", "dev", "--ru", "t", "p"],
        &["--l=x"],
        &["--pre=x"],
        &["--h=x"],
        &["--help=x"],
        &["--he"],
        &["-h", "--unknown"],
        &["--unknown", "-h"],
        &["--layout", "-h"],
        &["x", "-h", "y", "z"],
        &["--li", "--na", "--cd", "--t"],
        &["--LIST"],
        &["--list", "--list=x"],
        &["--editor=a=b=c"],
        &["--editor", ""],
        &["", ""],
        // A negative number is a positional, and a digit is one of any script (the
        // independent review of the implementation: these were read as options).
        &["-\u{967}"],
        &["-\u{967}", "--list"],
        &["-.\u{663}"],
        &["-\u{ff11}x"],
        &["--run", "-\u{ff11}"],
        &["-\u{b2}"],
        &["-\u{2460}"],
        // What `repr` escapes: everything that is not printable, by its code point.
        &["--list=a\u{200b}b"],
        &["--list=a\u{a0}b"],
        &["--list=a\u{2028}b"],
        &["--list=a\u{e000}b"],
        &["--list=a\u{e0001}b"],
        &["--list=\u{ad}\u{7f}\u{1b}\u{85}"],
        &["--list=\u{3000} \u{feff}"],
        &["--list=\u{378}"],
    ];
    let code = "import sys, json, io, contextlib; sys.path.insert(0, sys.argv[1])\n\
                import os; os.environ['COLUMNS'] = '80'; os.environ['NO_COLOR'] = '1'\n\
                from wslib.cli import _open_parser\n\
                out = []\n\
                for argv in json.loads(sys.argv[2]):\n\
                \x20   o, e = io.StringIO(), io.StringIO()\n\
                \x20   with contextlib.redirect_stdout(o), contextlib.redirect_stderr(e):\n\
                \x20       try:\n\
                \x20           a = _open_parser().parse_args(argv)\n\
                \x20           out.append([a.project, a.layout, a.editor, a.run, a.cd, a.tab, a.list, a.names, a.prefs, a.preview])\n\
                \x20       except SystemExit as stop:\n\
                \x20           out.append('help' if stop.code == 0 else e.getvalue().rsplit('ws open: error: ', 1)[1].rstrip('\\n'))\n\
                print(json.dumps(out))\n";
    let world = World::build("open-parser", "beyond", &isolated);
    let asked = serde_json::to_string(lines).unwrap();
    let theirs = world.python_code(&python, code, &[&asked]);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let theirs: Vec<serde_json::Value> = serde_json::from_str(&theirs.out).unwrap();
    assert_eq!(theirs.len(), lines.len());
    let mut wrong = Vec::new();
    for (argv, theirs) in lines.iter().zip(&theirs) {
        let ours = args::parse(&words(argv));
        let same = match theirs {
            serde_json::Value::Array(v) => {
                let text = |at: usize| v[at].as_str().map(str::to_string);
                let flag = |at: usize| v[at].as_bool().unwrap();
                let open = args::Open {
                    project: text(0),
                    layout: text(1),
                    editor: text(2),
                    run: text(3),
                    cd: flag(4),
                    tab: flag(5),
                    list: flag(6),
                    names: flag(7),
                    prefs: flag(8),
                    preview: flag(9),
                };
                if open.preview && !open.prefs && open.project.is_none() {
                    matches!(ours, Parsed::Error(_))
                } else {
                    ours == Parsed::Open(open)
                }
            }
            serde_json::Value::String(s) if s == "help" => ours == Parsed::Help,
            serde_json::Value::String(message) => ours == Parsed::Error(message.clone()),
            _ => false,
        };
        if !same {
            wrong.push(format!("{argv:?}: the Python {theirs}, the Rust {ours:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The two answers that are this program's own (H1), and that the preferences still come
/// first: a word that is not Unicode, and a preview of no project, are usage errors.
#[test]
fn what_the_python_stops_on_or_carries_on_with_is_a_usage_error() {
    use ws::workspace::args::Parsed;
    assert_eq!(
        args::parse(&words(&["--preview"])),
        Parsed::Error("argument --preview: expected a project".to_string())
    );
    assert_eq!(
        args::parse(&words(&["--preview", "--list", "--cd"])),
        Parsed::Error("argument --preview: expected a project".to_string())
    );
    assert!(matches!(
        args::parse(&words(&["--preview", "--prefs"])),
        Parsed::Open(open) if open.prefs
    ));
    // The help is reached before it, as argparse reaches it.
    assert_eq!(args::parse(&words(&["--preview", "-h"])), Parsed::Help);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let odd = OsString::from_vec(b"caf\xe9".to_vec());
        for line in [
            vec![odd.clone()],
            vec![OsString::from("--list"), odd.clone()],
            vec![
                OsString::from("--layout"),
                odd.clone(),
                OsString::from("-h"),
            ],
        ] {
            let Parsed::Error(message) = args::parse(&line) else {
                panic!("{line:?} was read");
            };
            assert!(
                message.starts_with("an argument is not Unicode: 'caf"),
                "{message}"
            );
        }
    }
}

/// What `ws open --prefs` writes for a first `projects.toml` is the Python's template,
/// byte for byte, while there is a Python to have one.
#[test]
fn the_preferences_template_is_the_pythons() {
    let Some(python) = python() else { return };
    let world = World::build("open-prefs", "template", &isolated);
    let theirs = world.python_code(
        &python,
        "import sys; sys.path.insert(0, sys.argv[1])\nfrom wslib import workspace\nsys.stdout.write(workspace.PREFS_TEMPLATE)\n",
        &[],
    );
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    assert_eq!(ws::workspace::prefs::TEMPLATE, theirs.out);
    assert!(ws::workspace::prefs::TEMPLATE.is_ascii());
}

/// The message record is what the pinned Python says now (when that Python is the one at
/// hand: under another version the wording differs and this says so instead of comparing).
#[test]
fn the_message_record_is_what_the_pinned_python_says() {
    let Some(python) = python() else { return };
    let version = std::process::Command::new(&python)
        .args(["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .output()
        .unwrap();
    if String::from_utf8_lossy(&version.stdout).trim() != "3.14" {
        eprintln!("not the pinned Python (3.14): the message record was not compared");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/open_messages.py");
    let checked = std::process::Command::new(&python)
        .arg(script)
        .arg("--check")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONUTF8", "1")
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}{}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
}

fn pristine(setup: &dyn Fn(&World)) -> Seen {
    World::build("open", "pristine", setup).binary_alone("zsh", &["--version"])
}

fn some_projects(world: &World) {
    isolated(world);
    world.project("home/projects/alpha");
    world.project("home/projects/beta");
    for tool in ["hc", "zellij", "fzf", "ws-test-editor", "wezterm", "wt"] {
        world.stand_in(tool);
    }
}

/// Stage 2.4b: `open` is this program's, all of it. No form of it starts a Python: the
/// only interpreter there is here is a trap that records being started, and it never is.
/// (What each form then does is held elsewhere: `open_reference.rs` against the Python's
/// records, `open_plan.rs` for the order of effects.)
#[test]
fn no_form_of_open_reaches_a_python() {
    let forms: &[&[&str]] = &[
        &[],
        &["alpha"],
        &["alpha", "--cd"],
        &["--tab", "alpha"],
        &["--run", "dev", "alpha"],
        &["--layout", "ops", "alpha"],
        &["--editor=hx", "alpha"],
        &["two words", "--cd"],
        &["--prefs"],
        &["--pref"],
        &["--prefs", "--list"],
        &["--names", "--prefs", "--preview", "alpha"],
        &["--preview"],
        &["--help"],
        &["-h"],
        &["--list", "-h"],
        &["--list", "--bogus"],
        &["--list=1"],
        &["--list", "a", "b"],
        &["--list", "--", "alpha"],
        &["--preview", "--", "alpha"],
        &["--list", "-"],
        &["--li", "--layout"],
        &["--", "--list"],
        &["", "--cd"],
        &["--list"],
        &["--names"],
        &["--preview", "../../projects/alpha"],
    ];
    for argv in forms {
        let world = World::build("open-native", "all", &some_projects);
        let mut full = vec!["open"];
        full.extend_from_slice(argv);
        let seen = world.binary_alone("zsh", &full);
        assert!(
            !seen.calls.contains_key("python-trap"),
            "{argv:?}: a Python was started: {:?}",
            seen.calls["python-trap"]
        );
        assert_ne!(seen.code, 97, "{argv:?}: {seen:#?}");
        assert!(
            !seen.err.contains("the ws program's now") && !seen.err.contains("Traceback"),
            "{argv:?}: {}",
            seen.err
        );
    }
    // It is in the list the binary gives a Python it starts for something else, so that
    // Python hands `open` back and never serves it for this binary.
    assert!(ws::cli::NATIVE.contains(&"open") && !ws::cli::FORWARDED.contains(&"open"));
}

/// The help and a usage error are the fixed text (decision H2), on the right stream with
/// the right status, and say nothing about this host: nothing is asked, read or written
/// for them.
#[test]
fn the_help_and_a_usage_error_are_answered_before_anything_is_looked_at() {
    let before = pristine(&some_projects);
    for argv in [
        &["open", "--help"][..],
        &["open", "-h"],
        &["open", "--list", "--he"],
        &["open", "alpha", "--cd", "-h"],
    ] {
        let world = World::build("open-help", "rust", &some_projects);
        let seen = world.binary_alone("zsh", argv);
        assert_eq!(
            (seen.code, seen.out.as_str(), seen.err.as_str()),
            (0, args::HELP, ""),
            "{argv:?}"
        );
        assert!(seen.calls.is_empty(), "{argv:?}: {:?}", seen.calls);
        assert_eq!(seen.state, before.state, "{argv:?}");
    }
    for (argv, message) in [
        (&["open", "--bogus"][..], "unrecognized arguments: --bogus"),
        (
            &["open", "--l"],
            "ambiguous option: --l could match --layout, --list",
        ),
        (
            &["open", "--layout"],
            "argument --layout: expected one argument",
        ),
        (
            &["open", "--list=1"],
            "argument --list: ignored explicit argument '1'",
        ),
        (&["open", "a", "b"], "unrecognized arguments: b"),
        (
            &["open", "--preview"],
            "argument --preview: expected a project",
        ),
    ] {
        let world = World::build("open-usage", "rust", &some_projects);
        let seen = world.binary_alone("zsh", argv);
        assert_eq!(seen.code, 2, "{argv:?}");
        assert_eq!(seen.out, "", "{argv:?}");
        assert_eq!(
            seen.err,
            format!("{}ws open: error: {message}\n", args::USAGE),
            "{argv:?}"
        );
        assert!(seen.calls.is_empty(), "{argv:?}: {:?}", seen.calls);
        assert_eq!(seen.state, before.state, "{argv:?}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let world = World::build("open-usage", "not-unicode", &some_projects);
        let mut command = world.command("zsh", &["open", "--cd"]);
        command.arg(OsString::from_vec(b"caf\xe9".to_vec()));
        let out = command.output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("ws open: error: an argument is not Unicode: 'caf"),
            "{err}"
        );
        assert!(out.stdout.is_empty());
    }
}

/// The three forms are answered with no Python started, exit 0, and nothing written.
#[test]
fn the_three_forms_are_answered_without_a_python_and_write_nothing() {
    let before = pristine(&some_projects);
    for argv in [
        &["open", "--list"][..],
        &["open", "--names"],
        &["open", "--preview", "../../projects/alpha"],
        &["open", "--list", "alpha", "--cd", "--tab", "--run", "dev"],
        &["open", "--prev", "../../projects/alpha", "--li", "--na"],
    ] {
        let world = World::build("open-native", "rust", &some_projects);
        let seen = world.binary_alone("zsh", argv);
        assert_eq!(seen.code, 0, "{argv:?}: {seen:#?}");
        assert!(!seen.calls.contains_key("python-trap"), "{argv:?}");
        assert!(!seen.out.is_empty(), "{argv:?}");
        assert_eq!(
            seen.hand_back, "",
            "{argv:?}: the shell was handed something"
        );
        assert_eq!(seen.state, before.state, "{argv:?}: something was written");
        for never in ["fzf", "ws-test-editor", "wezterm", "wt"] {
            assert!(!seen.calls.contains_key(never), "{argv:?}: started {never}");
        }
    }
}

// --- a workspace command starts only where nothing of the machine's can be reached ---------

/// The harness itself refuses to start a workspace command from a world that is not
/// closed off, before anything is started: a fixture that forgets to keep the machine's
/// `PATH` out, or that points the home, the sockets directory or `PATH` back at the
/// machine, does not run. (On 2026-12-10 two runs of this stage's first cases did reach
/// the machine's herdr-core, read-only, through exactly such a fixture.) Nothing here
/// starts anything: each attempt must end in the refusal, with no stand-in called and no
/// interpreter started.
#[test]
fn a_workspace_command_is_not_started_from_a_world_that_is_not_closed_off() {
    let refused = |name: &str, setup: &dyn Fn(&World), args: &[&str]| {
        let world = World::build("open-guard", name, setup);
        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.binary_alone("zsh", args)
        }));
        let why = match attempt {
            Ok(seen) => panic!("{name}: it was started: {seen:#?}"),
            Err(why) => why.downcast_ref::<String>().cloned().unwrap_or_default(),
        };
        assert!(
            why.starts_with("refused: a workspace command"),
            "{name}: {why}"
        );
        let started: Vec<_> = std::fs::read_dir(world.root.join("fake"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".calls"))
            .collect();
        assert!(
            started.is_empty(),
            "{name}: something was started: {started:?}"
        );
        why
    };
    // The fixture forgot: the machine's PATH is still there.
    let why = refused(
        "forgot",
        &|world| world.project("home/projects/a"),
        &["open", "--list"],
    );
    assert!(why.contains("PATH holds "), "{why}");
    // Closed off, and then opened again by the fixture's own environment.
    for (name, line, says) in [
        ("path", "PATH=/usr/bin", "PATH holds /usr/bin"),
        ("home", "HOME=/nonexistent/home", "HOME is "),
        (
            "sockets",
            "XDG_RUNTIME_DIR=/run/user/0",
            "XDG_RUNTIME_DIR is ",
        ),
        (
            "state",
            "WS_STATE_DIR=/nonexistent/state",
            "WS_STATE_DIR is ",
        ),
        (
            "zoxide",
            "_ZO_DATA_DIR=/nonexistent/zoxide",
            "_ZO_DATA_DIR is ",
        ),
    ] {
        let why = refused(
            name,
            &|world| {
                isolated(world);
                world.write("env", &format!("{line}\n"));
            },
            &["open", "--names"],
        );
        assert!(why.contains(says), "{name}: {why}");
    }
    // Every form of the command, a forwarded one included, and the Python asked directly.
    for args in [
        &["open"][..],
        &["open", "alpha", "--cd"],
        &["open", "--preview", "x"],
        &["resume", "--list"],
    ] {
        refused("forms", &|world| world.project("home/projects/a"), args);
    }
    let Some(python) = python() else { return };
    let world = World::build("open-guard", "python", &|world| {
        world.project("home/projects/a")
    });
    for attempt in [
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.python(&python, "zsh", &["open", "--list"])
        })),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.python_code(&python, "print(1)", &[])
        })),
    ] {
        assert!(
            attempt.is_err(),
            "the Python was started from a world that is not closed off"
        );
    }
    // And a command that is no workspace command is not held to this: the harness's other
    // cases keep the machine's PATH where they need it.
    let world = World::build("open-guard", "other", &|_| {});
    assert_eq!(world.binary_alone("zsh", &["--version"]).code, 0);
}

// --- what a listing and a preview ask, and that they start nothing else --------------------

fn a_project_with_everything(world: &World) {
    isolated(world);
    world.project("home/projects/main");
    for tool in ["hc", "zellij", "ws-test-editor", "nvim", "cargo", "fzf"] {
        world.stand_in(tool);
    }
    world.write("fake/hc.stdout", "{\"terminals\": []}\n");
    world.write(
        "cfg/projects.toml",
        "editor = \"ws-test-editor\"\n\n[project.\"~/projects/main\"]\nstartup = { editor = \"nvim .\", run = [\"cargo\", \"run\"] }\n",
    );
    world.write(
        "fake/mise.rules",
        "tasks ls --local --json\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
    );
    world.write(
        "fake/local.json",
        "[{\"name\": \"deploy\", \"description\": \"would change things\"}]\n",
    );
    world.write("env", "WSFAKE_RECORD_CWD=1\n");
}

/// A preview shows a project's startup commands and tasks and runs none of them: the only
/// programs started are the questions (what holds workspaces and which are live, and
/// mise's listing of the project's tasks, asked in the project with no colour), each with
/// exactly these words.
#[test]
fn a_preview_asks_its_questions_and_starts_nothing_else() {
    for (mux, question) in [
        ("hc", "ls\t--json"),
        ("zellij", "list-sessions\t--no-formatting"),
    ] {
        let world = World::build("open-preview-asks", mux, &a_project_with_everything);
        let seen = world.binary_alone_with(
            "zsh",
            &["open", "--preview", "../../projects/main"],
            &[("WS_MUX", mux)],
        );
        assert_eq!(seen.code, 0, "{seen:#?}");
        // (Nothing holds workspaces on Windows: there it asks mise alone.)
        let mut started = if cfg!(windows) {
            vec!["mise"]
        } else {
            vec![mux, "mise"]
        };
        started.sort();
        assert_eq!(
            seen.calls.keys().map(String::as_str).collect::<Vec<_>>(),
            started,
            "{mux}: {:#?}",
            seen.calls
        );
        if cfg!(unix) {
            let asked = &seen.calls[mux];
            assert!(
                asked.lines().count() == 1 && asked.starts_with(question),
                "{asked:?}"
            );
        }
        let mise = &seen.calls["mise"];
        assert_eq!(mise.lines().count(), 1, "{mise:?}");
        assert!(
            mise.replace('\\', "/").starts_with(
                "tasks\tls\t--local\t--json\tNO_COLOR=1\tcwd=<ROOT>/home/projects/main"
            ),
            "{mise:?}"
        );
        assert!(
            seen.out
                .contains("  deploy           would change things\n"),
            "{}",
            seen.out
        );
        if mux == "zellij" && cfg!(unix) {
            assert!(
                seen.out.contains("  editor: nvim .\n  run: cargo run\n"),
                "{}",
                seen.out
            );
        }
    }
    // A listing asks zoxide for what it remembers and the holder for what is live, and
    // mise nothing.
    let world = World::build("open-list-asks", "rust", &a_project_with_everything);
    let seen = world.binary_alone("zsh", &["open", "--list"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert_eq!(
        seen.calls.keys().map(String::as_str).collect::<Vec<_>>(),
        if cfg!(windows) {
            vec!["zoxide"]
        } else {
            vec!["hc", "zoxide"]
        }
    );
    assert!(
        seen.calls["zoxide"].starts_with("query\t--list\t--score\t"),
        "{:?}",
        seen.calls["zoxide"]
    );
    assert_eq!(seen.calls["zoxide"].lines().count(), 1);
}

/// A holder that does not answer is waited for no longer than its limit, and a mise that
/// does not answer no longer than its own; the listing and the preview then go on without.
#[test]
fn a_tool_that_does_not_answer_is_not_waited_for_for_ever() {
    let slow = |world: &World| {
        a_project_with_everything(world);
        world.write("fake/hc.rules", "ls\thc.stdout\t0\t\t4000\n");
        world.write(
            "fake/mise.rules",
            "tasks ls --local --json\tlocal.json\t0\t\t4000\ntasks ls\ttasks.json\t0\n",
        );
        world.write(
            "fake/hc.stdout",
            "{\"terminals\": [{\"name\": \"main\"}]}\n",
        );
    };
    let world = World::build("open-slow", "rust", &slow);
    let started = std::time::Instant::now();
    let seen = world.binary_alone_with(
        "zsh",
        &["open", "--preview", "../../projects/main"],
        &[
            ("WS_DEBUG_MUX_LIMIT_MS", "200"),
            ("WS_DEBUG_TASKS_LIMIT_MS", "200"),
        ],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(seen.out.contains("(none yet: create)"), "{}", seen.out);
    assert!(!seen.out.contains("mise tasks"), "{}", seen.out);
}

/// herdr-core, end to end: a create that would have to type (a task, an editor) where
/// herdr-core's own config does not say which shell its terminals run is refused before
/// anything is recorded or created, and says how to make it possible; the same open with
/// the shell set goes ahead and types by the address `hc run` gave; and a create that
/// types nothing never needed to know.
#[cfg(unix)]
#[test]
fn a_new_herdr_core_shell_is_typed_into_only_where_its_shell_is_established() {
    let hc = |world: &World| {
        isolated(world);
        world.project("home/projects/alpha");
        world.stand_in("hc");
        world.write("fake/hc-ls.json", "{\"terminals\": []}\n");
        world.write(
            "fake/hc-run.json",
            "{\"address\":\"t9\",\"argv\":[\"/usr/bin/zsh\"]}\n",
        );
        world.write(
            "fake/hc.rules",
            "ls --json\thc-ls.json\t0\nrun --bg\thc-run.json\t0\n",
        );
    };
    let before = pristine(&hc);
    for (words, what) in [
        (
            &["open", "alpha", "--run", "dev"][..],
            "the task would have to be typed",
        ),
        (
            &["open", "alpha", "--editor", "hx"],
            "the editor would have to be typed",
        ),
    ] {
        let world = World::build("open-hc-shell", "unknown", &hc);
        let seen = world.binary_alone("zsh", words);
        assert_eq!(seen.code, 1, "{seen:#?}");
        assert!(
            seen.err.contains(what)
                && seen.err.contains("which shell that is is not established")
                && seen.err.contains(
                    "`shell = [\"zsh\"]` (or bash, sh, dash, ksh) in herdr-core's config.toml"
                )
                && seen.err.contains("Nothing was recorded or created"),
            "{}",
            seen.err
        );
        assert_eq!(
            seen.calls["hc"].lines().count(),
            1,
            "only the question: {}",
            seen.calls["hc"]
        );
        assert_eq!(seen.state, before.state, "something was written");
    }
    // A shell this program does not write for is said by name.
    let nu = |world: &World| {
        hc(world);
        world.write("home/.config/herdr-core/config.toml", "shell = [\"nu\"]\n");
    };
    let seen = World::build("open-hc-shell", "nu", &nu)
        .binary_alone("zsh", &["open", "alpha", "--run", "dev"]);
    assert_eq!(seen.code, 1);
    assert!(
        seen.err
            .contains("herdr-core starts nu, whose syntax this program does not write"),
        "{}",
        seen.err
    );
    assert!(!seen.calls["hc"].contains("run\t"), "{}", seen.calls["hc"]);
    // With nothing to type the shell does not matter.
    let seen = World::build("open-hc-shell", "plain", &hc).binary_alone("zsh", &["open", "alpha"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        seen.calls["hc"].contains("\nrun\t--bg\t")
            && seen.calls["hc"].contains("\nattach\t--history\t1000\t")
    );
    assert!(!seen.calls["hc"].contains("send\t"));
    // And with the shell set (here through XDG_CONFIG_HOME, which herdr-core reads
    // first), the line goes to the terminal `hc run` made, by its address.
    let set = |world: &World| {
        hc(world);
        world.write(
            "xdg/herdr-core/config.toml",
            "shell = [\"/usr/bin/bash\", \"--login\"]\n",
        );
        world.write("env", "XDG_CONFIG_HOME=<ROOT>/xdg\n");
    };
    // What `hc run` says it started is not what the configuration named (the stand-in
    // says zsh): the shell is made, and nothing is typed into it or attached to.
    let seen = World::build("open-hc-shell", "contradicted", &set)
        .binary_alone("zsh", &["open", "alpha", "--run", "dev"]);
    assert_eq!(seen.code, 1, "{seen:#?}");
    assert!(
        seen.err
            .contains("it started zsh, and herdr-core's config names bash")
            && !seen.calls["hc"].contains("send\t")
            && !seen.calls["hc"].contains("attach\t"),
        "{seen:#?}"
    );
    let agreed = |world: &World| {
        set(world);
        world.write(
            "fake/hc-run.json",
            "{\"address\":\"t9\",\"argv\":[\"/usr/bin/bash\",\"--login\"]}\n",
        );
    };
    let seen = World::build("open-hc-shell", "bash", &agreed)
        .binary_alone("zsh", &["open", "alpha", "--run", "dev"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        seen.calls["hc"].contains("\nsend\tt9\tmise run dev\t")
            // Attached to by that address, never by the name.
            && seen.calls["hc"].contains("\nattach\t--history\t1000\tt9\t"),
        "{}",
        seen.calls["hc"]
    );
}

/// herdr-core, end to end with stand-ins: an existing terminal is attached to by the
/// address the listing gave for its name, and the name is in no command that is started.
/// (A name given to another terminal between the two looks, and after them, is the plan
/// tests' `a_name_given_to_another_terminal_does_not_move_the_attach`: a stand-in here
/// answers every listing alike.)
#[cfg(unix)]
#[test]
fn an_existing_terminal_is_attached_to_by_its_address() {
    let setup = |world: &World| {
        isolated(world);
        world.project("home/projects/alpha");
        world.stand_in("hc");
        let session = ws::workspace::identity::session_name(
            &world.root.join("home/projects/alpha"),
            std::ffi::OsStr::new("alpha"),
        )
        .unwrap();
        let name = ws::workspace::identity::hc_name(&session);
        world.write(
            "state/workspaces.json",
            &format!(
                "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"{session}\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  }}\n }}\n}}\n",
                world.root.join("home/projects/alpha").display()
            ),
        );
        world.write(
            "fake/hc-ls.json",
            &format!("{{\"terminals\": [{{\"name\": \"{name}\", \"address\": \"t3\"}}]}}\n"),
        );
        world.write("fake/hc.rules", "ls --json\thc-ls.json\t0\n");
    };
    // Unchanged between the two looks: attached to, by the address.
    let world = World::build("open-hc-address", "attach", &setup);
    let seen = world.binary_alone("zsh", &["open", "alpha"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let attach: Vec<&str> = seen.calls["hc"]
        .lines()
        .filter(|line| line.starts_with("attach\t"))
        .collect();
    assert_eq!(attach.len(), 1, "{}", seen.calls["hc"]);
    assert!(
        attach[0].starts_with("attach\t--history\t1000\tt3\t"),
        "{}",
        attach[0]
    );
    let session = ws::workspace::identity::session_name(
        &world.root.join("home/projects/alpha"),
        std::ffi::OsStr::new("alpha"),
    )
    .unwrap();
    assert!(
        !seen.calls["hc"].contains(&ws::workspace::identity::hc_name(&session)),
        "the name was put on a command line: {}",
        seen.calls["hc"]
    );
}

/// A directory recorded once in another spelling (through a link to it, as a path zoxide
/// gave may be) is the same workspace when it is opened again: the entry is this
/// directory's own and is rewritten, not refused as "another directory" (found by the
/// independent review of the implementation). A name recorded for what really is another
/// directory, or for a link that leads elsewhere, is still not taken over.
#[cfg(unix)]
#[test]
fn a_directory_recorded_in_another_spelling_is_reopened() {
    let recorded_as = |target: &'static str| {
        move |world: &World| {
            isolated(world);
            world.project("home/projects/alpha");
            world.project("home/projects/beta");
            std::fs::create_dir_all(world.root.join("home/links")).unwrap();
            std::os::unix::fs::symlink(
                world.root.join("home/projects").join(target),
                world.root.join("home/links/one"),
            )
            .unwrap();
            let session = ws::workspace::identity::session_name(
                &world.root.join("home/projects/alpha"),
                std::ffi::OsStr::new("alpha"),
            )
            .unwrap();
            world.write(
                "state/workspaces.json",
                &format!(
                    "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"{session}\": {{\n   \"path\": \"{}\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  }}\n }}\n}}\n",
                    world.root.join("home/links/one").display()
                ),
            );
        }
    };
    // The link is to this directory: opened, and the entry now holds the path as found.
    let world = World::build("open-respelled", "same", &recorded_as("alpha"));
    let seen = world.binary_alone("zsh", &["open", "alpha", "--cd"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    let registry = std::fs::read_to_string(world.root.join("state/workspaces.json")).unwrap();
    let alpha = world.root.join("home/projects/alpha").display().to_string();
    assert!(
        registry.contains(&format!("\"path\": \"{alpha}\"")) && !registry.contains("links/one"),
        "{registry}"
    );
    // The link is to another directory: the name is that one's, and is not taken.
    let world = World::build("open-respelled", "other", &recorded_as("beta"));
    let file = world.root.join("state/workspaces.json");
    let before = std::fs::read(&file).unwrap();
    let seen = world.binary_alone("zsh", &["open", "alpha", "--cd"]);
    assert_eq!(seen.code, 1, "{seen:#?}");
    assert!(
        seen.err
            .contains("is already recorded for another directory"),
        "{}",
        seen.err
    );
    assert_eq!(seen.hand_back, "");
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the registry was changed"
    );
}

/// Windows, end to end: a path asked for in the extended form is not opened (it would be
/// given another workspace name than the same directory asked for plainly), and nothing
/// is written or handed back for it; the plain form of the same directory is.
#[cfg(windows)]
#[test]
fn a_windows_path_outside_the_boundary_is_refused_before_anything() {
    let before = pristine(&some_projects);
    let world = World::build("open-boundary", "extended", &some_projects);
    let alpha = world.root.join("home").join("projects").join("alpha");
    let extended = format!(r"\\?\{}", alpha.display());
    let seen = world.binary_alone("pwsh", &["open", &extended, "--cd"]);
    assert_eq!(seen.code, 1, "{seen:#?}");
    assert!(
        seen.err.contains("is not opened as a workspace") && seen.err.contains("extended form"),
        "{}",
        seen.err
    );
    assert_eq!(seen.hand_back, "");
    assert_eq!(seen.state, before.state, "something was written");
    let world = World::build("open-boundary", "plain", &some_projects);
    let alpha = world
        .root
        .join("home")
        .join("projects")
        .join("alpha")
        .display()
        .to_string();
    let seen = world.binary_alone("pwsh", &["open", &alpha, "--cd"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(
        seen.hand_back.starts_with("cd\t") && seen.hand_back.trim_end().ends_with("alpha"),
        "{}",
        seen.hand_back
    );
}

/// A binary older than the release this checkout pins does not read or write this
/// host's workspace data: a listing, a preview, an open, the preferences. What says
/// nothing about the host (the help, a usage error) it still answers.
#[test]
fn an_older_binary_than_the_pin_refuses_open_and_still_answers_its_help() {
    let pinned = |world: &World| {
        some_projects(world);
        world.write(
            "home/.config/mise/config.toml",
            "[tools]\n\"github:ArrushC/workstation\" = { version = \"999.0.0\", version_prefix = \"ws-v\" }\n",
        );
    };
    let before = pristine(&pinned);
    let release = [("WS_ASSUME_RELEASE", "1")];
    for argv in [
        &["open", "--list"][..],
        &["open", "--names"],
        &["open", "--preview", "../../projects/alpha"],
        &["open", "alpha", "--cd"],
        &["open", "alpha"],
        &["open", "--prefs"],
        &["open"],
    ] {
        let world = World::build("open-pin", "rust", &pinned);
        let seen = world.binary_alone_with("zsh", argv, &release);
        assert_eq!(seen.code, 1, "{argv:?}: {seen:#?}");
        assert!(
            seen.err
                .contains("is older than this checkout's pin 999.0.0"),
            "{}",
            seen.err
        );
        assert_eq!((seen.out.as_str(), seen.hand_back.as_str()), ("", ""));
        assert!(seen.calls.is_empty(), "{argv:?}: {:?}", seen.calls);
        assert_eq!(seen.state, before.state, "{argv:?}: something was written");
    }
    let world = World::build("open-pin", "help", &pinned);
    let seen = world.binary_alone_with("zsh", &["open", "--help"], &release);
    assert_eq!((seen.code, seen.out.as_str()), (0, args::HELP));
    let world = World::build("open-pin", "usage", &pinned);
    let seen = world.binary_alone_with("zsh", &["open", "--bogus"], &release);
    assert_eq!(seen.code, 2);
    assert!(
        seen.err
            .ends_with("ws open: error: unrecognized arguments: --bogus\n")
    );
}

// --- session identity, where both name the same paths --------------------------------------

/// Projects of every shape the name is made from.
fn shapes(world: &World) {
    isolated(world);
    for path in [
        "home/projects/app",
        "home/projects/group/app",
        "home/projects/with space",
        "home/projects/caf\u{e9} na\u{ef}ve",
        "home/projects/..weird--name!!",
        "home/projects/a-label-that-is-longer-than-twenty-four-characters",
        "home/projects/UPPER.Case_x",
        "home/projects/main",
    ] {
        world.project(path);
    }
    world.write(
        "home/projects/app/.git/HEAD",
        "0123456789abcdef0123456789abcdef01234567\n",
    );
    // Two linked worktrees of `main`: one that shares no name with it, one named as it is.
    for (name, at) in [
        ("fix", "home/projects/main-fix"),
        ("main", "elsewhere/main"),
    ] {
        world.write(
            &format!("{at}/.git"),
            &format!(
                "gitdir: {}\n",
                world
                    .root
                    .join(format!("home/projects/main/.git/worktrees/{name}"))
                    .display()
            ),
        );
        world.write(
            &format!("home/projects/main/.git/worktrees/{name}/gitdir"),
            &format!("{}\n", world.root.join(format!("{at}/.git")).display()),
        );
        world.write(
            &format!("home/projects/main/.git/worktrees/{name}/HEAD"),
            "ref: refs/heads/topic\n",
        );
    }
    // A root reached through a link: the name is of where it leads.
    #[cfg(unix)]
    {
        world.project("real/linked-project");
        std::os::unix::fs::symlink(world.root.join("real"), world.root.join("home/through"))
            .unwrap();
        world.write(
            "cfg/projects.toml",
            &format!(
                "roots = [\"~/projects\", \"{}\"]\n",
                world.root.join("home/through").display()
            ),
        );
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        world.root.join("nowhere/at all"),
        world.root.join("home/dangling"),
    )
    .unwrap();
    world.stand_in("hc");
    world.write("fake/hc.stdout", "{\"terminals\": []}\n");
}

/// The Python and the Rust, in one world: both only read it, one after the other, and the
/// whole listing (every session name with its digits, every label, the order) is the same
/// text. The world is as it was afterwards.
#[test]
fn the_python_and_the_rust_give_the_same_paths_the_same_names() {
    let Some(python) = python() else { return };
    let world = World::build("open-identity", "both", &shapes);
    let before = world.binary_alone("zsh", &["--version"]).state;
    for form in ["--list", "--names"] {
        let theirs = world.python(&python, "zsh", &["open", form]);
        let ours = world.binary_alone("zsh", &["open", form]);
        assert_eq!(theirs.code, 0, "{theirs:#?}");
        assert!(!ours.calls.contains_key("python-trap"));
        assert_eq!(
            (ours.code, &ours.out, &ours.err),
            (0, &theirs.out, &theirs.err),
            "{form}"
        );
        // (Nine everywhere, and on Unix the one reached through a link. The directory
        // whose name begins with a dot is not found by looking under a root, here or by
        // the Python: it is asked about by path below.)
        assert!(
            theirs.out.lines().count() >= if cfg!(unix) { 10 } else { 9 },
            "{}",
            theirs.out
        );
        assert_eq!(ours.state, before, "{form}: something was written");
    }
    // And each name, asked of the Python's own function for each path: the label it is
    // given, the digits, and what herdr-core is told.
    let code = "import sys, json; sys.path.insert(0, sys.argv[1])\n\
                from pathlib import Path\n\
                from wslib import workspace\n\
                out = []\n\
                for p in sys.argv[2:]:\n\
                \x20   proj = workspace.describe(workspace.toplevel(Path(p)) or Path(p))\n\
                \x20   out.append([proj.label, proj.session, workspace.hc_name(proj.session), proj.branch])\n\
                print(json.dumps(out))\n";
    let mut paths: Vec<PathBuf> = [
        "home/projects/app",
        "home/projects/group/app",
        "home/projects/with space",
        "home/projects/caf\u{e9} na\u{ef}ve",
        "home/projects/..weird--name!!",
        "home/projects/a-label-that-is-longer-than-twenty-four-characters",
        "home/projects/UPPER.Case_x",
        "home/projects/main",
        "home/projects/main-fix",
        "elsewhere/main",
        "home/projects/app/does/not/exist",
        "nowhere",
    ]
    .iter()
    .map(|path| world.root.join(path))
    .collect();
    if cfg!(unix) {
        paths.push(world.root.join("home/through/linked-project"));
        // A link that leads nowhere is followed all the same, as the Python follows it:
        // the name is of where it points, and of what is asked for beyond it.
        for path in ["home/dangling", "home/dangling/x", "home/dangling/.."] {
            paths.push(world.root.join(path));
        }
    }
    let asked: Vec<String> = paths
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
    let theirs = world.python_code(&python, code, &asked);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    // (`python_code` puts `<ROOT>` for the world's path in what it prints: no path is
    // printed here, only names.)
    let theirs: Vec<Vec<String>> = serde_json::from_str(&theirs.out).unwrap();
    assert_eq!(theirs.len(), paths.len());
    for (path, theirs) in paths.iter().zip(&theirs) {
        let project = match discover::toplevel_of_any(path) {
            Some(top) => discover::describe(top),
            None => discover::describe(path.clone()),
        };
        let session = identity::of(&project).unwrap();
        let ours = [
            project.label().to_string_lossy().into_owned(),
            session.clone(),
            identity::hc_name(&session),
            project.branch.clone(),
        ];
        assert_eq!(&ours[..], &theirs[..], "{}", path.display());
        // The shape that is the contract: a cleaned label of at most 24, `-`, six digits.
        let (label, digits) = session.rsplit_once('-').unwrap();
        assert!(
            label.chars().count() <= 24 && !label.is_empty(),
            "{session}"
        );
        assert!(
            digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit()),
            "{session}"
        );
    }
    // Two directories of one name are two workspaces; a worktree named as its main one too.
    assert_ne!(theirs[0][1], theirs[1][1]);
    assert_ne!(theirs[7][1], theirs[9][1]);
    assert_eq!(
        (theirs[8][0].as_str(), theirs[9][0].as_str()),
        ("main-main-fix", "main")
    );
}

/// Stage 2.4b, step 0: the forms of a local Windows path, asked of both. Measured first on
/// a Windows 11 host with the released 0.1.15 (evidence, "Windows identity"), and held
/// here in CI. What is asserted is what the boundary in the plan rests on:
///
/// - another case, forward slashes, a trailing separator, a path inside the project, and a
///   junction to it all name the one workspace, in both programs;
/// - a path asked for in the extended form (`\\?\C:\…`) is named differently from the same
///   directory asked for plainly, in both programs alike: one directory, two names, which
///   is why that form is refused before anything is written;
/// - under 260 UTF-16 units the two agree, a name outside the BMP included.
///
/// At 260 units and beyond nothing is asserted: what the Python does there depends on the
/// system's long-path setting (on the host measured, with it off, the two differed). Both
/// answers are printed.
#[cfg(windows)]
#[test]
fn the_forms_of_a_local_windows_path_name_one_workspace_in_both() {
    let Some(python) = python() else { return };
    let world = World::build("open-identity", "windows-forms", &isolated);
    world.project("home/projects/alpha");
    std::fs::create_dir_all(world.root.join("home/projects/alpha/src")).unwrap();
    let alpha = world.root.join("home").join("projects").join("alpha");
    let plain = alpha.display().to_string();
    let junction = world.root.join("home").join("projects").join("jn");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&alpha)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    // Paths of an exact length in UTF-16 units, each a project of its own.
    let units = |text: &str| text.encode_utf16().count();
    let long = |total: usize, tail: &str| -> String {
        let mut path = world.root.join("home").join("long").display().to_string();
        while units(&path) + 62 < total - units(tail) {
            path.push('\\');
            path.push_str(&"p".repeat(60));
        }
        path.push('\\');
        let fill = total - units(&path) - units(tail);
        path.push_str(&"c".repeat(fill));
        path.push_str(tail);
        assert_eq!(units(&path), total);
        std::fs::create_dir_all(Path::new(&path).join(".git")).unwrap();
        std::fs::write(
            Path::new(&path).join(".git").join("HEAD"),
            "ref: refs/heads/main\n",
        )
        .unwrap();
        path
    };
    let forms: Vec<(&str, String)> = vec![
        ("plain", plain.clone()),
        ("lower case", plain.to_lowercase()),
        ("upper case", plain.to_uppercase()),
        ("forward slashes", plain.replace('\\', "/")),
        ("a trailing separator", format!("{plain}\\")),
        ("inside it", format!("{plain}\\src")),
        ("through a junction", junction.display().to_string()),
        (
            "inside, through a junction",
            format!("{}\\src", junction.display()),
        ),
        ("the extended form", format!(r"\\?\{plain}")),
        ("259 units", long(259, "")),
        (
            "258 units, one character outside the BMP",
            long(258, "\u{1f600}"),
        ),
        ("260 units", long(260, "")),
        (
            "260 units, one character outside the BMP",
            long(260, "\u{1f600}"),
        ),
    ];
    let code = "import sys, json; sys.path.insert(0, sys.argv[1])\n\
                from pathlib import Path\n\
                from wslib import workspace\n\
                out = []\n\
                for p in sys.argv[2:]:\n\
                \x20   try:\n\
                \x20       out.append(workspace.describe(workspace.toplevel(Path(p)) or Path(p)).session)\n\
                \x20   except Exception as e:\n\
                \x20       out.append('!' + type(e).__name__)\n\
                print(json.dumps(out))\n";
    let asked: Vec<&str> = forms.iter().map(|(_, path)| path.as_str()).collect();
    let theirs = world.python_code(&python, code, &asked);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let theirs: Vec<String> = serde_json::from_str(&theirs.out).unwrap();
    let ours: Vec<String> = forms
        .iter()
        .map(|(_, path)| {
            let path = PathBuf::from(path);
            let project = match discover::toplevel_of_any(&path) {
                Some(top) => discover::describe(top),
                None => discover::describe(path),
            };
            identity::of(&project).unwrap_or_else(|why| format!("!{why}"))
        })
        .collect();
    for (((what, path), theirs), ours) in forms.iter().zip(&theirs).zip(&ours) {
        println!(
            "{what} ({} units): the Python {theirs}, the Rust {ours}",
            units(path)
        );
    }
    // One workspace, whatever the spelling.
    for at in 1..8 {
        assert_eq!(theirs[at], theirs[0], "the Python: {}", forms[at].0);
        assert_eq!(ours[at], ours[0], "the Rust: {}", forms[at].0);
    }
    assert_eq!(ours[0], theirs[0]);
    // The extended form: the same in both, and not the plain form's name.
    assert_eq!(ours[8], theirs[8], "the extended form");
    assert_ne!(
        theirs[8], theirs[0],
        "the extended form is named as the plain one"
    );
    // Under 260 units the two agree.
    assert_eq!(ours[9], theirs[9], "259 units");
    assert_eq!(
        ours[10], theirs[10],
        "258 units with a character outside the BMP"
    );
}

/// A name that is not UTF-8 (Unix): the digits are of the path's own bytes, which is what
/// the Python hashes (it holds such a name with its bytes escaped and writes them back).
/// The Python cannot print such a label, so it is asked for the name alone.
#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_named_from_its_own_bytes() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let Some(python) = python() else { return };
    let world = World::build("open-identity", "bytes", &isolated);
    let odd = OsString::from_vec(b"caf\xe9-latin1".to_vec());
    let dir = world.root.join("home/projects").join(&odd);
    if std::fs::create_dir_all(dir.join(".git")).is_err() {
        eprintln!("skipped: this filesystem does not take a name that is not UTF-8");
        return;
    }
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let code = "import sys, os; sys.path.insert(0, sys.argv[1])\n\
                from pathlib import Path\n\
                from wslib import workspace\n\
                root = Path(sys.argv[2])\n\
                (name,) = [n for n in os.listdir(root) if n.startswith('caf')]\n\
                print(workspace.describe(root / name).session)\n";
    let parent = world.root.join("home/projects").display().to_string();
    let theirs = world.python_code(&python, code, &[&parent]);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let ours = identity::of(&discover::describe(dir.clone())).unwrap();
    assert_eq!(ours, theirs.out.trim());
    // (The byte that is no character is one `-`, and the `-` after it is kept.)
    assert!(ours.starts_with("caf--latin1-"), "{ours}");
    // The digits are of those bytes and no others.
    use sha2::Digest;
    let digest = sha2::Sha256::digest(dir.as_os_str().as_bytes());
    assert!(ours.ends_with(&format!(
        "{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2]
    )));
    // And the listing names it, with the label's bytes as they are, where the Python's
    // listing stops (it cannot print the label).
    let seen = world.binary_alone("zsh", &["open", "--list"]);
    assert_eq!(seen.code, 0, "{seen:#?}");
    assert!(seen.out.contains(&ours), "{}", seen.out);
    // The path and the label are written as the filesystem has them, byte for byte.
    for form in ["--list", "--names"] {
        let out = world.command("zsh", &["open", form]).output().unwrap();
        assert!(
            out.stdout.windows(odd.len()).any(|w| w == odd.as_bytes()),
            "{form}: {:?}",
            out.stdout
        );
    }
}

/// The path a session name's digits are made from is the one Python's `os.path.realpath`
/// gives, whatever links are on the way: links that lead somewhere, nowhere, to each
/// other, round in a circle; parts that are not there before and after them; `..` that
/// climbs back over a link.
#[cfg(unix)]
#[test]
fn a_path_is_resolved_as_pythons_realpath_resolves_it() {
    use std::os::unix::fs::symlink;
    let Some(python) = python() else { return };
    let world = World::build("open-realpath", "both", &isolated);
    let root = world.root.join("links");
    std::fs::create_dir_all(root.join("real/sub/deep")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    std::fs::write(root.join("real/file"), "").unwrap();
    for (link, target) in [
        ("dir", "real"),
        ("abs", root.join("real/sub").to_str().unwrap()),
        ("dangling", "missing/target"),
        ("dangling-abs", root.join("nowhere").to_str().unwrap()),
        ("to-dangling", "dangling"),
        ("dotdot", "missing/../dir"),
        ("up", "real/sub/.."),
        ("a", "b"),
        ("b", "a"),
        ("self", "self"),
        ("c1", "c2"),
        ("c2", "c3"),
        ("c3", "c1"),
        ("into-loop", "a/x"),
        ("to-file", "real/file"),
        ("real/sub/back", "../../other"),
        ("chain0", "chain1"),
        ("chain1", "chain2"),
        ("chain2", "real/sub"),
        ("untidy", "real//sub/"),
        (
            "abs-up",
            root.join("real/sub/../../other").to_str().unwrap(),
        ),
    ] {
        symlink(target, root.join(link)).unwrap();
    }
    let asked: Vec<String> = [
        "real",
        "real/sub/deep",
        "dir",
        "dir/sub",
        "dir/sub/deep/..",
        "dir/missing/x",
        "abs",
        "abs/deep",
        "dangling",
        "dangling/x",
        "dangling/..",
        "dangling/./y/",
        "dangling-abs/x",
        "to-dangling",
        "to-dangling/z",
        "dotdot",
        "dotdot/sub",
        "up",
        "up/sub",
        "a",
        "b",
        "a/x",
        "self",
        "self/x",
        "c1",
        "c2",
        "c3",
        "c1/..",
        "into-loop",
        "into-loop/y",
        "to-file",
        "to-file/x",
        "real/sub/back",
        "real/sub/back/..",
        "dir/sub/back/x",
        "chain0",
        "chain0/deep",
        "chain0/../file",
        "nothing",
        "nothing/../dir/sub",
        "nothing/../../links/dir",
        "missing/a/../b",
        "dir//sub/./deep",
        "dir/../dir/../real",
        "../links/dir",
        "real/sub/../../other/../dir/sub",
        "untidy",
        "untidy/deep",
        "abs-up",
        "abs-up/../dir/sub",
    ]
    .iter()
    .map(|path| root.join(path).display().to_string())
    .collect();
    let code =
        "import os, sys, json\nprint(json.dumps([os.path.realpath(p) for p in sys.argv[2:]]))\n";
    let words: Vec<&str> = asked.iter().map(String::as_str).collect();
    let theirs = world.python_code(&python, code, &words);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let theirs: Vec<String> = serde_json::from_str(&theirs.out).unwrap();
    assert_eq!(theirs.len(), asked.len());
    for (path, theirs) in asked.iter().zip(&theirs) {
        let ours = world.normalise(
            &discover::resolve_loosely(Path::new(path))
                .display()
                .to_string(),
        );
        assert_eq!(&ours, theirs, "{path}");
    }
    // The table is of different answers, not of one: links were followed and loops kept.
    let distinct: std::collections::BTreeSet<&String> = theirs.iter().collect();
    assert!(distinct.len() > 25, "{distinct:?}");
}

// --- argument resolution -------------------------------------------------------------------

/// A word resolved by the Rust and by the Python's `resolve`, over the same projects: an
/// exact label, a directory name, a session name in any case, a part of a label or of a
/// path, a word several match, a path, a path inside a project, what zoxide makes of it,
/// and nothing.
#[test]
fn a_word_resolves_to_what_the_python_resolves_it_to() {
    let Some(python) = python() else { return };
    let setup = |world: &World| {
        shapes(world);
        std::fs::create_dir_all(world.root.join("home/projects/app/src")).unwrap();
        std::fs::create_dir_all(world.root.join("plain/dir")).unwrap();
        world.write("marked/dir/Cargo.toml", "[package]\n");
        // zoxide answers one word with a directory inside a project, and nothing else.
        world.write(
            "fake/zoxide.rules",
            "query -- deepword\tzoxide.hit\t0\nquery --list\t\t0\nquery --\t\t1\n",
        );
        world.write(
            "fake/zoxide.hit",
            &format!("{}\n", world.root.join("home/projects/app/src").display()),
        );
    };
    let world = World::build("open-resolve", "both", &setup);
    let root = |path: &str| world.root.join(path).display().to_string();
    let session_of_app =
        identity::session_name(&world.root.join("home/projects/app"), OsStr::new("app")).unwrap();
    let asked = vec![
        "main".to_string(),
        "MAIN".to_string(),
        "main-fix".to_string(),
        "main-main-fix".to_string(),
        "app".to_string(),
        session_of_app.to_uppercase(),
        "with space".to_string(),
        "weird".to_string(),
        "label-that-is-longer".to_string(),
        "caf".to_string(),
        "group".to_string(),
        "a".to_string(),
        "zzz-nothing".to_string(),
        "deepword".to_string(),
        root("home/projects/app"),
        root("home/projects/app/src"),
        root("plain/dir"),
        root("marked/dir"),
        root("nowhere/at/all"),
        "~/projects/main".to_string(),
        "~/projects".to_string(),
        "~nobody".to_string(),
    ];
    let code = "import sys, json; sys.path.insert(0, sys.argv[1])\n\
                from wslib import workspace\n\
                projects = workspace.discover()\n\
                out = []\n\
                for word in sys.argv[2:]:\n\
                \x20   one, among = workspace.resolve(word, projects)\n\
                \x20   out.append(['one', str(one.path), one.label] if one else ['among', sorted(str(p.path) for p in among)])\n\
                print(json.dumps(out))\n";
    let words: Vec<&str> = asked.iter().map(String::as_str).collect();
    let theirs = world.python_code(&python, code, &words);
    assert_eq!(theirs.code, 0, "{theirs:#?}");
    let theirs: Vec<serde_json::Value> = serde_json::from_str(&theirs.out).unwrap();

    // The same projects for the Rust, described from the same directories (this process
    // has another home and PATH than the world: the home and zoxide are handed in).
    let listed = world.binary_alone("zsh", &["open", "--list"]);
    let projects: Vec<Named> = listed
        .out
        .lines()
        .map(|line| {
            // (Two columns of fixed width, then the path: `~/…` under the home.)
            let path = line[62..]
                .trim()
                .replace(worlds::ROOT, &world.root.display().to_string());
            let real = if let Some(rest) = path.strip_prefix("~/") {
                // (Part by part: the listing writes `/` on every system.)
                rest.split('/').fold(world.home(), |at, part| at.join(part))
            } else {
                PathBuf::from(&path)
            };
            let project = discover::describe(real);
            let session = identity::of(&project).unwrap();
            Named { project, session }
        })
        .collect();
    assert!(projects.len() >= if cfg!(unix) { 10 } else { 9 });
    let home = world.home();
    let expand = |word: &str| match word.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if word == "~" => home.clone(),
        None => PathBuf::from(word),
    };
    let hit = world
        .root
        .join("home/projects/app/src")
        .display()
        .to_string();
    let zoxide = |word: &str| (word == "deepword").then(|| format!("{hit}\n"));
    for (word, theirs) in asked.iter().zip(&theirs) {
        let shown = |path: &Path| world.normalise(&path.display().to_string());
        let ours = match open::resolve_with(word, &projects, &expand, &zoxide) {
            Resolved::One(project) => serde_json::json!([
                "one",
                shown(&project.path),
                project.label().to_string_lossy()
            ]),
            Resolved::Among(many) => {
                let mut paths: Vec<String> = many.iter().map(|p| shown(&p.path)).collect();
                paths.sort();
                serde_json::json!(["among", paths])
            }
        };
        assert_eq!(&ours, theirs, "{word:?}");
    }
    // What the table must have shown, so that it is not a table of nothings.
    let kinds: Vec<&str> = theirs.iter().map(|r| r[0].as_str().unwrap()).collect();
    assert!(
        kinds.iter().filter(|k| **k == "one").count() >= 10,
        "{kinds:?}"
    );
    assert!(
        theirs
            .iter()
            .any(|r| r[0] == "among" && r[1].as_array().unwrap().len() > 1)
    );
    assert!(
        theirs
            .iter()
            .any(|r| r[0] == "among" && r[1].as_array().unwrap().is_empty())
    );
}

// --- the picker, and what it shows beside a row --------------------------------------------

/// `ws open` with no project is this program's own picker (stage 2.4b). Its rows are
/// numbered and its preview is `ws _preview <dir> <row>`: the row's project is read from
/// a file the picker wrote under that number, and its preview is worked out then. What a
/// person sees is what the Python's picker showed them: the same rows, the same preview
/// for the row chosen (the Python's own, asked of the Python alone), and the same open.
/// The picker's scratch directory is gone before anything is opened.
#[test]
fn the_picker_shows_what_the_pythons_showed_and_its_preview_is_by_row_number() {
    let Some(python) = python() else { return };
    let setup = |world: &World| {
        isolated(world);
        world.project("home/projects/main");
        world.project("home/projects/other");
        world.write(
            "home/projects/main/.git/HEAD",
            "ref: refs/heads/feature/x\n",
        );
        world.write(
            "fake/mise.rules",
            "tasks ls --local --json\tlocal.json\t0\ntasks ls\ttasks.json\t0\n",
        );
        world.write(
            "fake/local.json",
            "[{\"name\": \"build\", \"description\": \"compile it\"}]\n",
        );
        world.write("cfg/projects.toml", "editor = \"hx\"\n");
        world.person(&["main"], "");
    };
    let digits = |text: &str| -> String {
        // `main-<six digits>`: the two worlds are two paths.
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("main-") {
            out.push_str(&rest[..at + 5]);
            let tail = &rest[at + 5..];
            let n = tail
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .count()
                .min(6);
            out.push_str(if n == 6 { "<digits>" } else { &tail[..n] });
            rest = &tail[n..];
        }
        out + rest
    };
    let alone = World::build("open-picker", "python", &setup).python(&python, "zsh", &["open"]);
    let world = World::build("open-picker", "binary", &setup);
    let ours = world.binary_alone("zsh", &["open"]);
    assert!(!ours.calls.contains_key("python-trap"));
    let preview = "fzf (preview of the pick)";
    let rows = "fzf (rows offered)";
    assert!(
        alone.calls.contains_key(preview) && ours.calls.contains_key(preview),
        "alone: {alone:#?}\nours: {ours:#?}"
    );
    let theirs = digits(&alone.calls[preview]);
    assert!(
        theirs.contains("branch:  feature/x") && theirs.contains("  build            compile it"),
        "{theirs}"
    );
    assert!(theirs.contains("editor: hx"), "{theirs}");
    assert_eq!(digits(&ours.calls[preview]), theirs);
    assert_eq!(ours.calls[rows], alone.calls[rows]);
    // The preview is asked for by the row's number, of this binary: no path, no
    // interpreter, nothing a row itself says.
    let asked = &ours.calls["fzf"];
    assert!(
        asked.contains("_preview") && asked.contains(" {1}") && asked.contains("\t--preview\t"),
        "{asked}"
    );
    assert!(
        !asked.contains("--preview\topen") && !asked.contains("ws.py"),
        "{asked}"
    );
    for one_row in ["--no-print-query", "--no-multi", "--no-print0"] {
        assert!(asked.contains(one_row), "{asked}");
    }
    // What a person then saw and got is the same from both: the directory handed back,
    // the registry written.
    assert_eq!(
        (ours.code, digits(&ours.out), ours.hand_back.as_str()),
        (alone.code, digits(&alone.out), alone.hand_back.as_str())
    );
    // The picker's scratch directory did not outlive it.
    assert!(
        !ours
            .state
            .keys()
            .any(|path| path.starts_with("tmp/ws-open")),
        "{:?}",
        ours.state.keys().collect::<Vec<_>>()
    );
}

/// The callback for a workspace picker's row reads only the file of that row's number,
/// in the directory it was given: not a path, not a name with a separator, not a link.
#[test]
fn a_workspace_preview_is_only_ever_of_a_row_the_picker_wrote() {
    let world = World::build("open-preview-row", "rust", &|world: &World| {
        isolated(world);
        world.project("home/projects/alpha");
        world.write("picker/0.workspace", "");
        world.write("picker/x.workspace", "");
    });
    let alpha = world.root.join("home/projects/alpha");
    let picker = world.root.join("picker");
    std::fs::write(picker.join("0.workspace"), alpha.display().to_string()).unwrap();
    std::fs::write(picker.join("x.workspace"), alpha.display().to_string()).unwrap();
    let ask = |id: &str| {
        let dir = picker.display().to_string();
        world.binary_alone("zsh", &["_preview", &dir, id])
    };
    let shown = ask("0");
    assert_eq!(shown.code, 0);
    assert!(
        shown.out.contains("session: alpha-") && shown.out.contains("branch:  main"),
        "{}",
        shown.out
    );
    for id in ["1", "x", "00", "-0", "0.workspace", "../picker/0", "0/", ""] {
        let seen = ask(id);
        assert!(
            seen.out.starts_with("(no preview for "),
            "{id:?}: {}",
            seen.out
        );
    }
    // `--safe` (the Python palette's old form) is never a workspace row.
    let dir = picker.display().to_string();
    let seen = world.binary_alone("zsh", &["_preview", &dir, "--safe", "0"]);
    assert!(seen.out.starts_with("(no preview for "), "{}", seen.out);
}

// --- malformed input the two answer differently (each stated in the evidence) --------------

/// Input no tool writes, where the Python stops with an error of its own (a traceback) or
/// prints Python's own spelling of a value. The Rust answers; what it answers is fixed
/// here so that it is a decision and not an accident.
#[test]
fn malformed_input_is_answered_and_not_a_crash() {
    // herdr-core's `terminals` is a number (the Python: TypeError): no live workspaces.
    let world = World::build("open-odd", "hc", &|world| {
        some_projects(world);
        world.write("fake/hc.stdout", "{\"terminals\": 5}\n");
    });
    let seen = world.binary_alone_with("zsh", &["open", "--list"], &[("WS_MUX", "hc")]);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{seen:#?}");
    assert_eq!(seen.out.lines().count(), 2);
    assert!(
        seen.out
            .lines()
            .all(|line| line.starts_with("none yet: create"))
    );

    // The registry's entry for a project is not a table, and its time is not text (the
    // Python: AttributeError, TypeError): that project counts as never opened.
    let world = World::build("open-odd", "registry", &|world| {
        some_projects(world);
        let alpha =
            identity::session_name(&world.root.join("home/projects/alpha"), OsStr::new("alpha"))
                .unwrap();
        let beta =
            identity::session_name(&world.root.join("home/projects/beta"), OsStr::new("beta"))
                .unwrap();
        world.write(
            "state/workspaces.json",
            &format!("{{\"workspaces\": {{\"{alpha}\": \"not a table\", \"{beta}\": {{\"opened\": 5}}}}}}\n"),
        );
    });
    let before = world.binary_alone("zsh", &["--version"]).state;
    let seen = world.binary_alone_with("zsh", &["open", "--names"], &[("WS_MUX", "none")]);
    // (The second entry names no path, which is the directory this is run from, the
    // checkout: it is listed, as the Python lists it. Both entries are in the registry
    // with no time that can be read, so they come first, in the order they were found.)
    assert_eq!(
        (seen.code, seen.out.as_str(), seen.err.as_str()),
        (0, "alpha\nbeta\nmise\n", ""),
        "{seen:#?}"
    );
    assert_eq!(seen.state, before, "the registry was touched");

    // A task whose description is a list is shown as JSON writes it (the Python: as Python
    // writes a list); mise's answer being a number is no tasks (the Python: TypeError).
    for (answer, want) in [
        (
            "[{\"name\": \"x\", \"description\": [\"a\", \"b\"]}]\n",
            Some("  x                [\"a\",\"b\"]\n"),
        ),
        ("5\n", None),
    ] {
        let world = World::build("open-odd", "tasks", &|world| {
            a_project_with_everything(world);
            world.write("fake/local.json", answer);
        });
        let seen = world.binary_alone_with(
            "zsh",
            &["open", "--preview", "../../projects/main"],
            &[("WS_MUX", "none")],
        );
        assert_eq!(seen.code, 0, "{seen:#?}");
        match want {
            Some(line) => assert!(seen.out.contains(line), "{}", seen.out),
            None => assert!(!seen.out.contains("mise tasks"), "{}", seen.out),
        }
    }

    // A startup command that is not a command line (a quote never closed; the Python:
    // ValueError): the preview says so beside its pane and goes on.
    let world = World::build("open-odd", "startup", &|world| {
        a_project_with_everything(world);
        world.write(
            "cfg/projects.toml",
            "[project.\"~/projects/main\"]\nstartup = { editor = \"nvim 'unclosed\", run = \"cargo run\" }\n",
        );
    });
    let seen = world.binary_alone_with(
        "zsh",
        &["open", "--preview", "../../projects/main"],
        &[("WS_MUX", "zellij")],
    );
    assert_eq!(seen.code, 0, "{seen:#?}");
    // (zellij's startup panes: shown only where zellij can hold a workspace, so not on
    // Windows.)
    if cfg!(unix) {
        assert!(
            seen.out.contains(
                "  editor: (not a command line: No closing quotation)\n  run: cargo run\n"
            ),
            "{}",
            seen.out
        );
    }

    // A preview of a directory that is not there: named, with no tasks. (On Windows the
    // Python stops with a traceback here: mise cannot be started in such a directory, and
    // there that is an error it does not catch. On Unix the two agree, which the
    // differential case `open-ro-preview-not-there` holds.)
    let world = World::build("open-odd", "nowhere", &a_project_with_everything);
    let seen = world.binary_alone_with(
        "zsh",
        &["open", "--preview", "../../nowhere/at all"],
        &[("WS_MUX", "none")],
    );
    assert_eq!((seen.code, seen.err.as_str()), (0, ""), "{seen:#?}");
    assert!(seen.out.contains("\nsession: at-all-"), "{}", seen.out);
    assert!(!seen.out.contains("mise tasks"), "{}", seen.out);
}

// --- a startup command's words --------------------------------------------------------------

/// A command line split as Python's `shlex.split` splits it, over a record of it.
#[test]
fn a_startup_command_is_split_as_pythons_shlex_splits_it() {
    let cases = record("shlex.json");
    assert!(cases.len() > 10000);
    let mut wrong = Vec::new();
    for case in &cases {
        let text = case[0].as_str().unwrap();
        let ours = match shlex::split(text) {
            Ok(words) => serde_json::json!(words),
            Err(why) => serde_json::json!(format!("error: {why}")),
        };
        if ours != case[1] {
            wrong.push(format!("{text:?}: {ours} and the Python {}", case[1]));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong, the first:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(15)].join("\n")
    );
}
