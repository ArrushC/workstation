//! The native record store, `ws runs` and `ws bench` (stage 2.5), held to what the Python
//! did (`tests/records_reference.rs` and its fixtures, accepted by the owner) and to the
//! owner's decisions where they depart from it (phase 2 plan, "2.5: the plan", L and N).

use std::ffi::OsString;

use serde_json::{Map, Value as J};
use ws::records::args::{self, Namespace, Parsed, Value};

fn as_json(namespace: &Namespace) -> J {
    let mut map = Map::new();
    for (dest, value) in &namespace.0 {
        let value = match value {
            Value::None => J::Null,
            Value::Text(text) => J::String(text.clone()),
            Value::Int(n) => J::Number(n.parse().unwrap()),
            Value::Bool(b) => J::Bool(*b),
            Value::List(items) => J::Array(items.iter().cloned().map(J::String).collect()),
        };
        map.insert((*dest).to_string(), value);
    }
    J::Object(map)
}

/// Every command line of the Python's record (17,541), parsed here: the same namespace,
/// or the same exit status with the same words (the pinned Python's, 3.14, at 80 columns).
#[test]
fn every_command_line_is_read_as_the_pythons_parser_read_it() {
    let record: J =
        serde_json::from_str(include_str!("fixtures/phase2/records_args.json")).unwrap();
    assert_eq!(record["python"], "3.14");
    let outcomes = record["outcomes"].as_array().unwrap();
    let cases = record["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 17_541);
    let mut wrong = Vec::new();
    for case in cases {
        let command = case[0].as_str().unwrap();
        let words: Vec<OsString> = case[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| OsString::from(w.as_str().unwrap()))
            .collect();
        let want = &outcomes[case[2].as_u64().unwrap() as usize];
        let got = match command {
            "runs" => args::runs(&words),
            "bench" => args::bench(&words),
            other => panic!("{other}"),
        };
        let got = match got {
            Parsed::Namespace(namespace) => serde_json::json!({"parsed": as_json(&namespace)}),
            Parsed::Exit {
                code,
                stdout,
                stderr,
            } => serde_json::json!({"exit": code, "stdout": stdout, "stderr": stderr}),
        };
        if &got != want {
            wrong.push(format!(
                "ws {command} {:?}\n  python: {want}\n  rust:   {got}",
                case[1]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong
            .iter()
            .take(15)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The owner's decision N.1: a word that is not Unicode is refused by the parser itself.
#[cfg(unix)]
#[test]
fn a_word_that_is_not_unicode_is_a_usage_error() {
    use std::os::unix::ffi::OsStringExt;
    let word = OsString::from_vec(b"a\xffb".to_vec());
    for parsed in [
        args::runs(&[OsString::from("start"), OsString::from("--"), word.clone()]),
        args::bench(&[OsString::from("run"), word]),
    ] {
        let Parsed::Exit { code, stderr, .. } = parsed else {
            panic!("{parsed:?}")
        };
        assert_eq!(code, 2);
        assert!(
            stderr.contains("error: an argument is not Unicode: 'a\u{fffd}b'"),
            "{stderr}"
        );
    }
}

/// The case tables are the pinned Python's, whole: the file is what the generator prints.
/// Only under a Python with the same Unicode data (3.14 has 16.0.0).
#[test]
fn the_case_tables_are_the_pinned_pythons() {
    let named = std::env::var_os("WS_TEST_PYTHON").map(std::path::PathBuf::from);
    let Some(python) = named.or_else(|| Some("python3".into())) else {
        return;
    };
    let version = std::process::Command::new(&python)
        .args([
            "-I",
            "-c",
            "import unicodedata; print(unicodedata.unidata_version)",
        ])
        .output();
    let Ok(version) = version else {
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python to compare the tables with"
        );
        return;
    };
    if String::from_utf8_lossy(&version.stdout).trim() != "16.0.0" {
        eprintln!("not the pinned Python's Unicode data (16.0.0): the tables were not compared");
        return;
    }
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/casefold_table.py");
    let made = std::process::Command::new(&python)
        .arg("-I")
        .arg(&script)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let plain = |text: &str| text.replace('\r', "");
    assert_eq!(
        plain(&String::from_utf8(made.stdout).unwrap()),
        plain(include_str!("../src/records/casefold.rs")),
        "src/records/casefold.rs is not what tests/support/casefold_table.py prints"
    );
}

#[test]
fn case_is_folded_as_the_python_folds_it() {
    use ws::records::casefold::{casefold, lower_ascii};
    assert_eq!(casefold("Straße"), "strasse");
    assert_eq!(casefold("\u{130}stanbul"), "i\u{307}stanbul");
    assert_eq!(casefold("\u{fb01}n"), "fin");
    assert_eq!(casefold("ΣΙΣΥΦΟΣ"), "σισυφοσ");
    assert_eq!(casefold("Σίσυφος"), "σίσυφοσ");
    assert_eq!(lower_ascii("SUITE"), Some("suite".to_string()));
    assert_eq!(lower_ascii("\u{212a}"), Some("k".to_string()));
    assert_eq!(lower_ascii("café"), None);
}
