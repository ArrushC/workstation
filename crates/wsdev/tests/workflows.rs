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
            "crates/ws/src" => "crates/ws/src/**".to_string(),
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

/// The production-pin check asks the base branch, fetched when the job runs. Reading the
/// flag from the checked-out merge is how the first live promotion failed (the merge was
/// older than the approval).
#[test]
fn production_pin_asks_the_base_not_the_merge() {
    let doc = workflow("ws-compat.yml");
    let steps = doc["jobs"]["production-pin"]["steps"]
        .as_sequence()
        .expect("production-pin has steps");
    let runs: Vec<&str> = steps
        .iter()
        .filter_map(|step| step["run"].as_str())
        .collect();
    let all = runs.join("\n");
    assert!(
        all.contains("git fetch") && all.contains("$BASE_REF"),
        "{all}"
    );
    assert!(all.contains("scripts/ws-production-approved.sh"), "{all}");
    assert!(!all.contains("ws-pin.sh --production"), "{all}");
}

/// The pin job marks a PR ready only in the steps that have just written its branch again
/// on main: never as it stands (the first live promotion did, and its checks had run on a
/// base that was no longer main).
#[test]
fn the_pin_job_readies_only_a_branch_it_has_rewritten() {
    let doc = workflow("ws-release.yml");
    let steps = doc["jobs"]["pin"]["steps"].as_sequence().expect("steps");
    let mut readied = 0;
    for step in steps {
        let run = step["run"].as_str().unwrap_or_default();
        if run.contains("gh pr ready") {
            readied += 1;
            let when = step["if"].as_str().unwrap_or_default();
            assert!(
                when.contains("steps.state.outputs.action == 'rewrite'")
                    && when.contains("steps.pin.outputs.changed == 'true'"),
                "a step marks the PR ready without the branch having been rewritten: {when}"
            );
        }
        assert!(
            !step["if"].as_str().unwrap_or_default().contains("promote"),
            "the pin job still has a promote step"
        );
    }
    assert_eq!(readied, 1);
}

/// The Rust suite reads the checkout it is in (`the_real_checkout_passes` and its pinned
/// twin), so the CI workflow must run when those parts of the checkout change, on a pull
/// request and on main alike, without any of them being a release input.
#[test]
fn ci_runs_when_what_the_real_checkout_tests_read_changes() {
    let doc = workflow("ws-ci.yml");
    let paths = |event: &str| -> BTreeSet<String> {
        doc["on"][event]["paths"]
            .as_sequence()
            .unwrap_or_else(|| panic!("on.{event}.paths is a list"))
            .iter()
            .map(|p| p.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(paths("pull_request"), paths("push"));
    for read in [
        "config*.toml",
        "tasks/**",
        // It reads the pin for the notice's job, out of the files in the test after this one.
        "scripts/ws-pinned-release.py",
        "scripts/ws/**",
        "tests/ws/**",
        "dotfiles/zshrc.tera",
        "dotfiles/bashrc.tera",
        "dotfiles/local/bin/**",
        "dotfiles/windows/Documents/**",
        "dotfiles/windows/AppData/Roaming/nushell/**",
        "scripts/ws-dotfiles-*.ps1",
        // Copied into the worlds of the provisioning tests (tests/support/provision.rs).
        "environments/**",
        "dotfiles/claude/settings.*.json",
        "dotfiles/claude/hooks/**",
        "dotfiles/claude/notify.sh",
        // The scripts tests/provision_old.rs runs, while there are any.
        "scripts/tool-env.py",
        "scripts/lib/claude-settings-merge.*",
    ] {
        assert!(
            paths("pull_request").contains(read),
            "ws-ci.yml does not run for {read}"
        );
        // Not a release input: a pin, a task or a dotfile must never start a release.
        assert!(
            !RELEASE_INPUTS.iter().any(|input| read.starts_with(input)),
            "{read} is a release input"
        );
    }
}

/// The notice's job refuses a checkout with a second pin in any config or lock that its script
/// reads, so a change to any of those runs it, on a pull request and on main. The patterns are the
/// script's own (READ_BY_MISE): one added there has to come here too. Its globs and GitHub's
/// filters say the same with them (a `*` stops at a `/`).
#[test]
fn the_notice_job_runs_for_every_file_it_takes_the_pin_from() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ws-pinned-release.py");
    let script = std::fs::read_to_string(script).unwrap();
    let list = script
        .lines()
        .find_map(|line| line.strip_prefix("READ_BY_MISE = (")?.strip_suffix(')'))
        .expect("READ_BY_MISE, one list on one line");
    let read: Vec<&str> = list.split(", ").map(|p| p.trim_matches('"')).collect();

    let ci = workflow("ws-ci.yml");
    let mut missing = Vec::new();
    for event in ["pull_request", "push"] {
        let filter = paths(&ci, event);
        for pattern in &read {
            if !filter.iter().any(|p| p == pattern) {
                missing.push(format!("{event}: the pattern {pattern}"));
            }
            assert!(
                PINNED_IN.iter().any(|path| covers(pattern, path)),
                "no file of {pattern} is tried"
            );
        }
        for path in PINNED_IN {
            if !filter.iter().any(|p| covers(p, path)) {
                missing.push(format!("{event}: {path}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "ws-ci.yml does not run for {missing:#?}"
    );

    let release = paths(&workflow("ws-release.yml"), "push");
    for path in PINNED_IN {
        assert!(read.iter().any(|p| covers(p, path)), "{path} is not read");
        assert!(
            !release.iter().any(|p| covers(p, path)),
            "{path} would start a release"
        );
    }
}

/// Files that the script reads: of each of its patterns, at least one.
const PINNED_IN: [&str; 10] = [
    "config.toml",
    "config.linux.toml",
    "conf.d/config.toml",
    "conf.d/another.toml",
    "mise.toml",
    "mise.local.toml",
    ".mise.toml",
    ".mise.local.toml",
    "mise.linux.lock",
    "mise.lock",
];

/// The notice's job runs the release that the checkout pins (scripts/ws-pinned-release.py): a ws
/// refuses a checkout that pins a newer one, so one named here stops answering at the next pin,
/// as 0.2.0 did at 0.3.0's. And it gets it in no other way, has nothing that could write, and
/// starts it in the container alone, held to the version and commit that were verified.
#[test]
fn the_notice_job_follows_the_pin() {
    let doc = workflow("ws-ci.yml");
    let job = &doc["jobs"]["notice-on-python-3-6"];
    assert_eq!(
        serde_yaml_ng::to_string(&doc["permissions"]).unwrap(),
        "contents: read\n"
    );
    assert!(
        job["permissions"].is_null(),
        "the job has permissions of its own"
    );
    let steps = job["steps"].as_sequence().expect("steps");
    let runs: Vec<&str> = steps
        .iter()
        .filter_map(|step| step["run"].as_str())
        .collect();
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert_eq!(
        runs[0],
        r#"python3 -I scripts/ws-pinned-release.py . "$RUNNER_TEMP/ws-pinned""#
    );
    // The container sees the checkout, and so would see a token left in its .git.
    assert_eq!(steps[0]["with"]["persist-credentials"], false);
    let says = "${{ steps.pinned.outputs.says }}";
    assert_eq!(steps[1]["id"].as_str(), Some("pinned"));
    assert_eq!(steps[2]["env"]["SAYS"].as_str(), Some(says));
    let at = |wanted: &str| {
        let found = runs[1].find(wanted);
        found.unwrap_or_else(|| panic!("no {wanted:?} in {}", runs[1]))
    };
    at(r#"-v "$PWD:/src:ro" -v "$RUNNER_TEMP/ws-pinned:/rel:ro""#);
    at("almalinux:8@sha256:974135fa35c47f8406ae9f81e8479fe0c372bdd64244a48770848466ceb694ce");
    assert!(at(r#"[ "$says" = "${SAYS:?}" ]"#) < at("notice-smoke.sh"));
    // A step that may fail, or that may be left out, would leave the job green.
    for key in ["continue-on-error", "if"] {
        assert!(
            job[key].is_null() && steps.iter().all(|step| step[key].is_null()),
            "{key}"
        );
    }
    for step in steps {
        let text = serde_yaml_ng::to_string(step).unwrap();
        for never in [
            "releases/download",
            "ws-v",
            "latest",
            "secrets.",
            "cargo",
            "target/",
        ] {
            assert!(!text.contains(never), "{never} in {text}");
        }
    }
}

/// The production build compiles the one binary it ships and nothing else of the package:
/// `wsfake` and `wsstore` (tests/support) are for the test suites, which build them themselves.
#[test]
fn the_release_build_names_the_one_binary_it_ships() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows/ws-release.yml"),
    )
    .unwrap();
    let builds: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#') && line.contains("cargo build"))
        .collect();
    assert_eq!(builds.len(), 1, "{builds:?}");
    assert!(
        builds[0].ends_with(r#"cargo build --release --locked -p ws --bin ws --target "$TARGET""#),
        "{}",
        builds[0]
    );
}

/// Tests are not release inputs, and they still run: a change under `crates/ws/tests`
/// (or anywhere else in the workspace) starts the CI workflow, on a pull request and on main.
#[test]
fn ci_runs_for_a_test_only_change() {
    let doc = workflow("ws-ci.yml");
    for event in ["pull_request", "push"] {
        let filter: Vec<String> = doc["on"][event]["paths"]
            .as_sequence()
            .expect("paths is a list")
            .iter()
            .map(|p| p.as_str().unwrap().to_string())
            .collect();
        assert!(
            filter.iter().any(|p| p == "crates/**"),
            "{event}: {filter:?}"
        );
    }
    assert!(
        !RELEASE_INPUTS
            .iter()
            .any(|input| input.starts_with("crates/ws/tests")),
        "a path under crates/ws/tests is a release input"
    );
}

/// The CI workflow has to run for every release input too, or a change could merge untested.
#[test]
fn ci_workflow_covers_every_release_input() {
    let doc = workflow("ws-ci.yml");
    let filter = paths(&doc, "pull_request");
    for input in RELEASE_INPUTS {
        let covered = filter.iter().any(|pattern| covers(pattern, input));
        assert!(covered, "ws-ci.yml's paths do not cover {input}");
    }
}

/// The path filter of a workflow for an event. An exclusion would take away again what an entry
/// before it covers, which `covers` does not see: there is none.
fn paths(doc: &serde_yaml_ng::Value, event: &str) -> Vec<String> {
    doc["on"][event]["paths"]
        .as_sequence()
        .unwrap_or_else(|| panic!("on.{event}.paths is a list"))
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .inspect(|p| assert!(!p.starts_with('!'), "on.{event}.paths excludes {p}"))
        .collect()
}

/// A path filter of GitHub's against a path: enough for the three kinds that the workflows use, a
/// path, `dir/**` and `prefix*suffix`, whose `*` stops at a `/`.
fn covers(pattern: &str, path: &str) -> bool {
    if let Some(dir) = pattern.strip_suffix("**") {
        return dir.ends_with('/') && path.starts_with(dir);
    }
    match pattern.split_once('*') {
        Some((prefix, suffix)) => path
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .is_some_and(|star| !star.contains('/')),
        None => pattern == path,
    }
}
