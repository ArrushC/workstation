use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_ws-spike");

fn run(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().unwrap()
}

#[test]
fn binary_is_not_named_ws() {
    let stem = std::path::Path::new(BIN).file_stem().unwrap();
    assert_eq!(stem, "ws-spike");
}

#[test]
fn version_line_shape() {
    let out = run(&["--version"]);
    assert!(out.status.success());
    let line = String::from_utf8(out.stdout).unwrap();
    // A local build never claims to be a release.
    assert!(
        line.starts_with(concat!("ws-spike ", env!("CARGO_PKG_VERSION"), "-dev (")),
        "{line}"
    );
    assert!(line.trim_end().ends_with(')'));
}

#[test]
fn check_repo_is_a_labelled_placeholder() {
    let out = run(&["check-repo", "."]);
    assert!(out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("placeholder: no compatibility guarantee"),
        "{err}"
    );
    assert!(err.contains("(asked about .)"), "{err}");
}

#[test]
fn unknown_command_exits_2() {
    assert_eq!(run(&["help"]).status.code(), Some(2));
    assert_eq!(run(&[]).status.code(), Some(2));
    assert_eq!(run(&["check-repo"]).status.code(), Some(2));
}

#[test]
fn hold_is_bounded() {
    assert_eq!(run(&["hold", "0"]).status.code(), Some(0));
    // Over the bound, or not a number: refused, so a stray process can't linger.
    assert_eq!(run(&["hold", "601"]).status.code(), Some(2));
    assert_eq!(run(&["hold", "soon"]).status.code(), Some(2));
    assert_eq!(run(&["hold"]).status.code(), Some(2));
}
