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

/// Every job that runs the test suite installs mise first: `tests/native_hook.rs` fails
/// without it in CI. (The release of 0.1.6 stopped at its own test job for want of this.)
#[test]
fn every_job_that_runs_the_tests_installs_mise() {
    for name in ["ws-ci.yml", "ws-release.yml"] {
        let doc = workflow(name);
        let jobs = doc["jobs"].as_mapping().expect("jobs");
        let mut tested = 0;
        for (job, body) in jobs {
            let Some(steps) = body["steps"].as_sequence() else {
                continue;
            };
            let at = |wanted: &dyn Fn(&serde_yaml_ng::Value) -> bool| steps.iter().position(wanted);
            let Some(test) = at(&|step| {
                step["run"]
                    .as_str()
                    .is_some_and(|run| run.contains("cargo test"))
            }) else {
                continue;
            };
            tested += 1;
            let mise = at(&|step| {
                step["uses"]
                    .as_str()
                    .is_some_and(|uses| uses.starts_with("jdx/mise-action@"))
            });
            assert!(
                mise.is_some_and(|mise| mise < test),
                "{name}: job {job:?} runs cargo test without installing mise first"
            );
        }
        assert!(tested > 0, "{name}: no job runs cargo test");
    }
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
