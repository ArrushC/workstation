//! The workflows and the rules they act on must agree.

use std::collections::BTreeSet;
use std::path::Path;

use wsdev::release::RELEASE_INPUTS;

fn workflow(name: &str) -> serde_yaml_ng::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.github/workflows")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_yaml_ng::from_str(&text).unwrap()
}

/// A release happens when a release input changes on main, so the workflow's path filter
/// must be exactly the list the version rule uses. A directory is written `dir/**` there.
#[test]
#[ignore = "ws-release.yml arrives with the release workflow"]
fn release_workflow_paths_match_inputs() {
    let doc = workflow("ws-release.yml");
    let filter: BTreeSet<String> = doc["on"]["push"]["paths"]
        .as_sequence()
        .expect("on.push.paths is a list")
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect();
    let inputs: BTreeSet<String> = RELEASE_INPUTS
        .iter()
        .map(|p| match *p {
            "crates/ws" => "crates/ws/**".to_string(),
            other => other.to_string(),
        })
        .collect();
    assert_eq!(filter, inputs);
}

/// The CI workflow has to run for every release input too, or a change could merge untested.
#[test]
fn ci_workflow_covers_every_release_input() {
    let doc = workflow("ws-ci.yml");
    let filter: Vec<String> = doc["on"]["pull_request"]["paths"]
        .as_sequence()
        .expect("on.pull_request.paths is a list")
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect();
    for input in RELEASE_INPUTS {
        let covered = filter.iter().any(|pattern| {
            pattern == input
                || pattern
                    .strip_suffix("/**")
                    .is_some_and(|dir| input.starts_with(dir))
                || (pattern.contains('*') && glob_prefix_suffix(pattern, input))
        });
        assert!(covered, "ws-ci.yml's paths do not cover {input}");
    }
}

/// `prefix*suffix` against a path: enough for the one-star patterns the workflow uses.
fn glob_prefix_suffix(pattern: &str, path: &str) -> bool {
    match pattern.split_once('*') {
        Some((prefix, suffix)) => path.starts_with(prefix) && path.ends_with(suffix),
        None => false,
    }
}
