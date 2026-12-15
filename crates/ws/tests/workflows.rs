//! The native `ws backup`, `ws services` and `ws debug` (stage 2.6a, 0.1.18): their parsers
//! held to the Python's record of 11,080 command lines, word for word.

use std::ffi::OsString;

use serde_json::{Map, Value as J};
use ws::workflows::args::{self, Namespace, Parsed, Value};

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

/// Every command line of the Python's record (11,080), parsed here: the same namespace,
/// or the same exit status with the same words (the pinned Python's, 3.14, at 80 columns).
#[test]
fn every_command_line_is_read_as_the_pythons_parser_read_it() {
    let record: J = serde_json::from_str(include_str!("fixtures/phase2/tools_args.json")).unwrap();
    assert_eq!(record["python"], "3.14");
    let outcomes = record["outcomes"].as_array().unwrap();
    let cases = record["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 11_080);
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
            "backup" => args::backup(&words),
            "debug" => args::debug(&words),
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

/// The owner's decision N.1 holds for these parsers too: a word that is not Unicode is
/// refused by the parser itself.
#[cfg(unix)]
#[test]
fn a_word_that_is_not_unicode_is_a_usage_error() {
    use std::os::unix::ffi::OsStringExt;
    let word = OsString::from_vec(b"a\xffb".to_vec());
    for parsed in [
        args::backup(&[OsString::from("ls"), word.clone()]),
        args::debug(&[OsString::from("record"), OsString::from("--"), word]),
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
