//! Stage 2.4b: the zellij layout a session is created with, when it has commands to start.
//!
//! Held to what the Python wrote, byte for byte, for every layout it transformed
//! (the generated file in each `zellij-*` record of `fixtures/phase2/open_reference`),
//! and to the owner's decisions where the Python guessed: a layout that cannot be
//! transformed with confidence is refused whole.
//!
//! Text only: nothing is read but the records, and nothing is started.

use std::path::Path;

use ws::workspace::layout;

const DEV: &str = include_str!("fixtures/phase2/dev-layout.kdl");
const CWD: &str = "<ROOT>/home/projects/alpha";

/// The layout file the Python generated in a record: what follows its `written:` line.
fn generated(case: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/phase2/open_reference")
        .join(format!("{case}.snap"));
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\r\n", "\n");
    let mark = "--- written: state/workspaces/alpha-<digits>.kdl";
    let at = text
        .find(mark)
        .unwrap_or_else(|| panic!("{case}: no generated layout"));
    let body = &text[at..];
    let body = &body[body.find('\n').unwrap() + 1..];
    let end = body.find("\n--- ").map_or(body.len(), |at| at + 1);
    let body = &body[..end];
    // (The record says so when the file does not end in a line break.)
    match body.strip_suffix("\n(no line break at its end)\n") {
        Some(exact) => exact.to_string(),
        None => body.to_string(),
    }
}

fn panes(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    list.iter()
        .map(|(name, argv)| {
            (
                name.to_string(),
                argv.iter().map(|word| word.to_string()).collect(),
            )
        })
        .collect()
}

#[test]
fn a_layout_is_transformed_as_the_python_transformed_it() {
    let block_open = "layout {\n    tab {\n        pane size=\"50%\" name=\"editor\" borderless=true {\n            // kept\n        }\n        pane name=\"run\"\n    }\n}\n";
    let before_the_real_one = "layout {\n    tab {\n        /* pane name=\"editor\" */\n        pane name=\"editor\" // the real one\n    }\n}\n";
    let crlf = "layout {\r\n    tab {\r\n        pane name=\"editor\"\r\n    }\r\n}\r\n";
    let elsewhere = "layout {\n    pane name=\"editor\"\n}\n";
    type Case<'a> = (&'a str, &'a str, &'a [(&'a str, &'a [&'a str])], bool);
    let cases: &[Case] = &[
        (
            "zellij-create-startup",
            DEV,
            &[
                ("editor", &["nvim", "."]),
                ("run", &["mise", "run", "dev server"]),
            ],
            false,
        ),
        (
            "zellij-create-startup-and-task",
            DEV,
            &[("editor", &["nvim", "."]), ("run", &["mise", "run", "dev"])],
            false,
        ),
        (
            "zellij-create-task-alone",
            DEV,
            &[("run", &["mise", "run", "dev"])],
            false,
        ),
        (
            "zellij-create-startup-suspended",
            DEV,
            &[
                ("terminal", &["git", "status", "--short"]),
                ("editor", &["hx"]),
            ],
            true,
        ),
        (
            "zellij-create-layout-by-path",
            DEV,
            &[("run", &["make"])],
            false,
        ),
        (
            "zellij-layout-block-open",
            block_open,
            &[("editor", &["hx", "src/main.rs"]), ("run", &["true"])],
            false,
        ),
        (
            "zellij-layout-commented-before-the-real-one",
            before_the_real_one,
            &[("editor", &["hx"])],
            false,
        ),
        ("zellij-layout-crlf", crlf, &[("editor", &["hx"])], false),
        (
            "zellij-config-dir",
            elsewhere,
            &[("editor", &["hx"])],
            false,
        ),
    ];
    for (case, source, list, suspended) in cases {
        let ours = layout::inject(source, CWD, &panes(list), *suspended)
            .unwrap_or_else(|why| panic!("{case}: {why}"));
        assert_eq!(ours, generated(case), "{case}");
    }
}

/// What the Python refused, refused in its words; what it guessed at, refused (decided).
#[test]
fn a_layout_that_cannot_be_transformed_with_confidence_is_refused_whole() {
    let editor = panes(&[("editor", &["hx"])]);
    let refused = |source: &str, panes: &[(String, Vec<String>)], word: &str| {
        let why = layout::inject(source, CWD, panes, false).expect_err(source);
        assert!(why.contains(word), "{source}\n{why}");
    };
    // The Python's own refusals, as it worded them.
    refused(
        "tab {\n    pane name=\"editor\"\n}\n",
        &editor,
        "no `layout {` block",
    );
    refused(
        "layout {\n    tab {\n        // pane name=\"editor\"\n        pane name=\"terminal\"\n    }\n}\n",
        &editor,
        "the layout has no pane named 'editor'",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"terminal\"\n    }\n    swap_tiled_layout name=\"v\" {\n        pane name=\"editor\"\n    }\n}\n",
        &editor,
        "the layout has no pane named 'editor'",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" { }\n    }\n}\n",
        &editor,
        "the layout has no pane named 'editor'",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" cwd=\"/srv/x\"\n    }\n}\n",
        &editor,
        "the layout has no pane named 'editor'",
    );
    refused(
        include_str!("fixtures/phase2/dev-layout.kdl"),
        &panes(&[("logs", &["tail", "-f", "x"])]),
        "the layout has no pane named 'logs'",
    );
    // What reading lines cannot follow is refused, never transformed on a guess (found
    // by the independent review of the implementation: each of these was transformed).
    let tab = |inner: &str| format!("layout {{\n    tab {{\n{inner}\n    }}\n}}\n");
    for (source, word) in [
        // A second node on the pane's line.
        (
            tab("        pane name=\"editor\"; pane name=\"other\" command=\"x\""),
            "line 3 has a `;`",
        ),
        // Raw strings: their end is not a plain quote.
        (
            tab("        pane name=\"editor\" cwd=r#\"a \" { b\"#"),
            "line 3 has a raw string",
        ),
        (
            tab("        pane name=\"terminal\" cwd=r\"c:\\\"\n        pane name=\"editor\""),
            "line 3 has a raw string",
        ),
        // A slashdash comments out the node after it: that pane is not a pane.
        (
            tab("        /- pane name=\"terminal\"\n        pane name=\"editor\""),
            "line 3 has a slashdash",
        ),
        (
            tab("        /-\n        pane name=\"editor\""),
            "line 3 has a slashdash",
        ),
        // A node continued on the next line.
        (
            tab("        pane \\\n            name=\"editor\"\n        pane name=\"editor\""),
            "line 3 has a line continuation",
        ),
        // KDL's other line ends: two nodes that reading by newline would take for one.
        (
            tab("        pane name=\"editor\"\u{c}pane name=\"other\""),
            "line 3 has a line end that is not a newline",
        ),
        (
            tab("        pane name=\"editor\" // c\u{2028}pane name=\"editor\""),
            "line 3 has a line end that is not a newline",
        ),
        (
            tab("        pane name=\"editor\"\u{85}pane name=\"other\"\u{2029}"),
            "line 3 has a line end that is not a newline",
        ),
        // A string open at the end of its line.
        (
            tab("        pane name=\"terminal\" cwd=\"a\n        pane name=\"editor\"\n\""),
            "line 3 has a string that is not closed",
        ),
        // The layout block is closed before the pane: the pane is not in the layout.
        (
            "layout { }\ntab {\n    pane name=\"editor\"\n}\n".to_string(),
            "holds more than the block's opening",
        ),
        (
            "layout {\n}\ntab {\n    pane name=\"editor\"\n}\n".to_string(),
            "the layout has no pane named 'editor'",
        ),
        (
            "layout {\n    tab {\n        pane name=\"terminal\"\n    }\n".to_string(),
            "the `layout {` block is not closed",
        ),
        (
            "outer {\n    layout {\n        pane name=\"editor\"\n    }\n}\n".to_string(),
            "is inside another block",
        ),
        // A second pane of the name after its parent's `{` on one line.
        (
            tab(
                "        pane name=\"editor\"\n        pane split_direction=\"vertical\" { pane name=\"editor\" }",
            ),
            "line 4 names a pane 'editor' in a form this does not read",
        ),
        // A `}` inside a string does not end the pane's block: the `args` after it are
        // the pane's own.
        (
            tab(
                "        pane name=\"editor\" {\n            plugin location=\"}\"\n            args \"x\"\n        }",
            ),
            "already has arguments or a command in its block (line 5)",
        ),
    ] {
        refused(&source, &editor, word);
    }
    // And what only looks like those is still transformed: a `;`, a `}`, a `/-`, a `\`
    // and an `r"` inside a string or a comment are text.
    let harmless = tab(
        "        pane name=\"terminal\" cwd=\"a;b}c/-d\\\\e r\" // ; } /- \\ r\"x\"\n        /* ; } /- */ pane name=\"other\"\n        pane name=\"editor\"",
    );
    let ours = layout::inject(&harmless, CWD, &editor, false).unwrap();
    assert!(
        ours.contains("        pane name=\"editor\" command=\"hx\"\n"),
        "{ours}"
    );
    assert_eq!(
        ours.lines().count(),
        harmless.lines().count() + 1,
        "only the cwd was added"
    );
    // Decided: a name on two panes is not "the first of them".
    refused(
        "layout {\n    tab {\n        pane name=\"editor\"\n        pane name=\"editor\" size=\"30%\"\n    }\n}\n",
        &editor,
        "2 panes named 'editor' (lines 3, 4)",
    );
    // Decided: a pane that has a command already does not get a second.
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" command=\"vi\" {\n            args \"x\"\n        }\n    }\n}\n",
        &editor,
        "already has `command`",
    );
    refused(
        "layout {\n    tab {\n        pane command=\"vi\" name=\"editor\"\n    }\n}\n",
        &editor,
        "already has `command`",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" start_suspended=true\n    }\n}\n",
        &editor,
        "already has `start_suspended`",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" {\n            args \"x\"\n        }\n    }\n}\n",
        &editor,
        "already has arguments or a command in its block",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" {\n            command \"vi\"\n        }\n    }\n}\n",
        &editor,
        "already has arguments or a command in its block",
    );
    refused(
        "layout {\n    tab {\n        pane name=\"editor\" {\n            pane\n",
        &editor,
        "is not closed",
    );
    refused(
        "layout {\n    pane name=\"editor\"\n}\n",
        &panes(&[("editor", &[])]),
        "is empty",
    );
    // `layout {` that is only in a comment is no layout.
    refused(
        "// layout {\n/*\nlayout {\n    pane name=\"editor\"\n}\n*/\n",
        &editor,
        "no `layout {` block",
    );

    // A pane inside a comment of several lines is not a pane (the Python gave IT the
    // command and left the real one alone): the real one gets it.
    let block = "layout {\n    tab {\n        /*\n        pane name=\"editor\" size=\"10%\"\n        */\n        pane name=\"editor\"\n    }\n}\n";
    assert_eq!(
        layout::inject(block, CWD, &editor, false).unwrap(),
        "layout {\n    cwd \"<ROOT>/home/projects/alpha\"\n    tab {\n        /*\n        pane name=\"editor\" size=\"10%\"\n        */\n        pane name=\"editor\" command=\"hx\"\n    }\n}\n"
    );
    // ... and when the only one is in such a comment, there is none.
    refused(
        "layout {\n    tab {\n        /*\n        pane name=\"editor\"\n        */\n        pane name=\"terminal\"\n    }\n}\n",
        &editor,
        "the layout has no pane named 'editor'",
    );
    // A `//` or `/*` inside a string is not a comment; a name inside another name is not it.
    assert!(
        layout::inject(
            "layout {\n    pane cwd=\"a//b /* c\" name=\"editor\"\n}\n",
            CWD,
            &editor,
            false
        )
        .unwrap()
        .contains("name=\"editor\" command=\"hx\"")
    );
    refused(
        "layout {\n    pane name=\"editor2\"\n    pane xname=\"editor\"\n}\n",
        &editor,
        "the layout has no pane named 'editor'",
    );
}

/// What goes into the layout is written so that KDL reads it back as it was: a quote and
/// a backslash in a word, a space, another alphabet. (A control character never reaches
/// here: `prefs::typed` and `plan::validate` refuse it.)
#[test]
fn words_are_written_as_kdl_strings() {
    let out = layout::inject(
        "layout {\n    pane name=\"editor\"\n}\n",
        "/home/u/it's \"here\" \\ caf\u{e9}",
        &panes(&[("editor", &["sh", "-c", "echo \"a b\" \\ $x 'y'", ""])]),
        true,
    )
    .unwrap();
    assert_eq!(
        out,
        "layout {\n    cwd \"/home/u/it's \\\"here\\\" \\\\ caf\u{e9}\"\n    pane name=\"editor\" command=\"sh\" start_suspended=true {\n        args \"-c\" \"echo \\\"a b\\\" \\\\ $x 'y'\" \"\"\n    }\n}\n"
    );
    assert_eq!(layout::kdl_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
}
