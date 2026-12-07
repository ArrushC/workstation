//! The release rule on real git repositories: `wsdev version-check` and `wsdev
//! release-state`, run as CI runs them, in a scratch repository with the layout the rule
//! describes and a published tag.
//!
//! - A change to anything that can affect the shipped executable needs a higher version,
//!   and cannot reuse a published one (`conflict`).
//! - A change that is only tests needs neither: the check passes with the version as it
//!   is, and the release workflow would find nothing to do (`duplicate`).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use wsdev::release::RELEASE_INPUTS;

const WSDEV: &str = env!("CARGO_BIN_EXE_wsdev");

struct Repo {
    root: PathBuf,
}

/// Every file of the layout, as it is at the first release.
const LAYOUT: &[(&str, &str)] = &[
    (
        "crates/ws/Cargo.toml",
        "[package]\nname = \"ws\"\nversion = \"0.1.0\"\n\n[dev-dependencies]\n",
    ),
    ("crates/ws/build.rs", "fn main() {}\n"),
    (
        "crates/ws/src/main.rs",
        "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn one() {}\n}\n",
    ),
    (
        "crates/ws/src/checkrepo.rs",
        "const H: &str = include_str!(\"hooks/dotfiles-snapshot\");\n",
    ),
    (
        "crates/ws/src/hooks/dotfiles-snapshot",
        "#!/bin/sh\nexit 0\n",
    ),
    ("crates/ws/tests/cli.rs", "#[test]\nfn runs() {}\n"),
    ("crates/ws/tests/support/wsfake.rs", "fn main() {}\n"),
    (
        "crates/ws/tests/fixtures/mise-2026.12.0-dot-status.json",
        "{}\n",
    ),
    ("crates/wsdev/src/lib.rs", "pub fn rule() {}\n"),
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/ws\", \"crates/wsdev\"]\n",
    ),
    ("Cargo.lock", "version = 4\n"),
    ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.90.0\"\n"),
    (
        ".cargo/config.toml",
        "[build]\ntarget-dir = \"crates/target\"\n",
    ),
    (".github/workflows/ws-release.yml", "name: ws-release\n"),
    (".github/workflows/ws-ci.yml", "name: ws-ci\n"),
    ("README.md", "readme\n"),
];

impl Repo {
    /// The layout committed and published as `ws-v0.1.0`.
    fn released(name: &str) -> Repo {
        let repo = Repo::empty(name);
        for (path, text) in LAYOUT {
            repo.write(path, text);
        }
        repo.commit("the first release");
        repo.git(&["tag", "ws-v0.1.0"]);
        repo
    }

    fn empty(name: &str) -> Repo {
        let root = std::env::temp_dir().join(format!(
            "wsdev-rule-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let repo = Repo { root };
        repo.git(&["init", "-q", "-b", "main"]);
        repo
    }

    fn git(&self, args: &[&str]) -> Output {
        let mut command = Command::new("git");
        command
            .current_dir(&self.root)
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "tag.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=",
            ])
            .args(args);
        // A commit hook or a rebase exports git's own variables; this repository is not theirs.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(&key);
            }
        }
        let out = command.output().expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn append(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        let mut all = std::fs::read_to_string(&file).unwrap_or_default();
        all.push_str(text);
        self.write(path, &all);
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn declare(&self, version: &str) {
        let manifest = std::fs::read_to_string(self.root.join("crates/ws/Cargo.toml")).unwrap();
        let line = manifest
            .lines()
            .find(|l| l.starts_with("version = "))
            .unwrap()
            .to_string();
        self.write(
            "crates/ws/Cargo.toml",
            &manifest.replace(&line, &format!("version = \"{version}\"")),
        );
    }

    fn wsdev(&self, args: &[&str]) -> (i32, String, String) {
        let mut command = Command::new(WSDEV);
        command.current_dir(&self.root).args(args);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(&key);
            }
        }
        let out = command.output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).trim().to_string(),
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        )
    }

    /// The version rule's exit status: 0 passes, 1 asks for a higher version.
    fn version_check(&self) -> i32 {
        self.wsdev(&["version-check"]).0
    }

    /// What the release workflow would do, given what is published.
    fn state(&self, published: &str) -> String {
        self.wsdev(&["release-state", "--published", published]).1
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn path_of(repo: &Repo, path: &str) -> PathBuf {
    Path::new(&repo.root).join(path)
}

#[test]
fn the_inputs_are_exactly_these() {
    assert_eq!(
        RELEASE_INPUTS,
        [
            "crates/ws/src",
            "crates/ws/build.rs",
            "crates/ws/Cargo.toml",
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            ".cargo/config.toml",
            ".github/workflows/ws-release.yml",
        ]
    );
}

#[test]
fn a_tree_as_released_needs_nothing() {
    let repo = Repo::released("as-released");
    assert_eq!(repo.version_check(), 0);
    assert_eq!(repo.state("0.1.0"), "duplicate");
}

/// Each of these can change the shipped executable. Without a higher version the check
/// fails and the published version cannot be reused; with one, it passes and is published.
#[test]
fn a_production_change_needs_a_higher_version_and_cannot_reuse_a_published_one() {
    type Change = fn(&Repo);
    let cases: [(&str, Change); 11] = [
        ("source", |r| {
            r.append("crates/ws/src/main.rs", "// changed\n")
        }),
        ("new-source-file", |r| {
            r.write("crates/ws/src/extra.rs", "pub fn f() {}\n")
        }),
        ("embedded-hook", |r| {
            r.append("crates/ws/src/hooks/dotfiles-snapshot", "# changed\n")
        }),
        ("in-source-test-module", |r| {
            r.write(
                "crates/ws/src/main.rs",
                "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn one() {}\n    #[test]\n    fn two() {}\n}\n",
            )
        }),
        ("build-script", |r| {
            r.append("crates/ws/build.rs", "// changed\n")
        }),
        ("package-manifest-dev-dependency", |r| {
            r.append("crates/ws/Cargo.toml", "tempfile = \"3\"\n")
        }),
        ("workspace-manifest", |r| {
            r.append("Cargo.toml", "\n[profile.release]\nlto = true\n")
        }),
        ("lock-file", |r| {
            r.append("Cargo.lock", "\n[[package]]\nname = \"clap\"\n")
        }),
        ("toolchain", |r| {
            r.write("rust-toolchain.toml", "[toolchain]\nchannel = \"1.91.0\"\n")
        }),
        ("cargo-config", |r| {
            r.append(".cargo/config.toml", "\n[env]\nX = \"1\"\n")
        }),
        ("release-workflow", |r| {
            r.append(".github/workflows/ws-release.yml", "# changed\n")
        }),
    ];
    for (name, change) in cases {
        let repo = Repo::released(name);
        change(&repo);
        repo.commit(name);
        let (code, out, err) = repo.wsdev(&["version-check"]);
        assert_eq!(code, 1, "{name}: {out}\n{err}");
        assert!(
            err.contains("raise the version in crates/ws/Cargo.toml above 0.1.0"),
            "{name}: {err}"
        );
        assert_eq!(repo.state("0.1.0"), "conflict", "{name}");
        assert_eq!(
            repo.wsdev(&["release-state", "--published", "0.1.0"]).0,
            1,
            "{name}"
        );

        repo.declare("0.1.1");
        repo.commit("the version raised");
        assert_eq!(repo.version_check(), 0, "{name}");
        assert_eq!(repo.state("0.1.0"), "publish", "{name}");
    }
}

/// None of these can reach the executable: no higher version is asked for, and the release
/// workflow, if it ran, would find the published version unchanged.
#[test]
fn a_test_only_change_needs_no_version_and_no_release() {
    type Change = fn(&Repo);
    let cases: [(&str, Change); 7] = [
        ("integration-test", |r| {
            r.append("crates/ws/tests/cli.rs", "#[test]\nfn more() {}\n")
        }),
        ("new-integration-test", |r| {
            r.write(
                "crates/ws/tests/store_processes.rs",
                "#[test]\nfn new() {}\n",
            )
        }),
        ("test-support-program", |r| {
            r.append("crates/ws/tests/support/wsfake.rs", "// changed\n")
        }),
        ("test-only-fixture", |r| {
            r.write(
                "crates/ws/tests/fixtures/mise-2026.12.0-dot-status.json",
                "{\"files\": []}\n",
            )
        }),
        ("deleted-test", |r| {
            std::fs::remove_file(path_of(r, "crates/ws/tests/cli.rs")).unwrap()
        }),
        ("maintenance-crate", |r| {
            r.append("crates/wsdev/src/lib.rs", "pub fn more() {}\n")
        }),
        ("everything-else", |r| {
            r.append("README.md", "more\n");
            r.append(".github/workflows/ws-ci.yml", "# changed\n");
        }),
    ];
    for (name, change) in cases {
        let repo = Repo::released(name);
        change(&repo);
        repo.commit(name);
        let (code, out, err) = repo.wsdev(&["version-check"]);
        assert_eq!(code, 0, "{name}: {out}\n{err}");
        assert!(out.contains("compared against ws-v0.1.0"), "{name}: {out}");
        assert_eq!(repo.state("0.1.0"), "duplicate", "{name}");
    }
    // All of them at once.
    let repo = Repo::released("together");
    for (_, change) in cases {
        change(&repo);
    }
    repo.commit("tests only, several");
    assert_eq!(repo.version_check(), 0);
    assert_eq!(repo.state("0.1.0"), "duplicate");
}

/// A test-only change beside a production one is a production change.
#[test]
fn a_test_change_does_not_hide_a_production_change() {
    let repo = Repo::released("mixed");
    repo.append("crates/ws/tests/cli.rs", "#[test]\nfn more() {}\n");
    repo.append("crates/ws/src/hooks/dotfiles-snapshot", "# changed\n");
    repo.commit("both");
    assert_eq!(repo.version_check(), 1);
    assert_eq!(repo.state("0.1.0"), "conflict");
}

#[test]
fn an_unpublished_version_below_a_published_one_is_stale() {
    let repo = Repo::released("stale");
    repo.append("crates/ws/src/main.rs", "// changed\n");
    repo.declare("0.1.1");
    repo.commit("0.1.1, never published");
    // 0.1.2 went out meanwhile, from another change.
    let (code, out, err) = repo.wsdev(&["release-state", "--published", "0.1.0,0.1.2"]);
    assert_eq!((code, out.as_str()), (1, "stale"), "{err}");
    // And a test-only change after that does not make it publishable.
    repo.append("crates/ws/tests/cli.rs", "#[test]\nfn more() {}\n");
    repo.commit("tests");
    assert_eq!(repo.state("0.1.0,0.1.2"), "stale");
}

/// The rule compares with the highest tag, whatever came before it; a run of releases
/// leaves each comparison sound, and a failed release (a tag never made) is still publish.
#[test]
fn several_releases_and_test_only_changes_between_them() {
    let repo = Repo::released("history");
    repo.append("crates/ws/src/main.rs", "// 0.1.1\n");
    repo.declare("0.1.1");
    repo.commit("0.1.1");
    repo.git(&["tag", "ws-v0.1.1"]);
    assert_eq!(repo.state("0.1.0,0.1.1"), "duplicate");

    repo.append("crates/ws/tests/cli.rs", "#[test]\nfn after() {}\n");
    repo.commit("tests after 0.1.1");
    assert_eq!(repo.version_check(), 0);
    assert_eq!(repo.state("0.1.0,0.1.1"), "duplicate");

    // A production change that keeps 0.1.1: refused, both ways.
    repo.append("crates/ws/src/main.rs", "// more\n");
    repo.commit("source, no bump");
    assert_eq!(repo.version_check(), 1);
    assert_eq!(repo.state("0.1.0,0.1.1"), "conflict");

    // Raised, and its release run failed before tagging: still to publish, on any later run.
    repo.declare("0.1.2");
    repo.commit("0.1.2");
    assert_eq!(repo.version_check(), 0);
    assert_eq!(repo.state("0.1.0,0.1.1"), "publish");
    repo.append("crates/ws/tests/cli.rs", "#[test]\nfn later() {}\n");
    repo.commit("tests after the failed run");
    assert_eq!(repo.state("0.1.0,0.1.1"), "publish");
}

/// The layout before this rule: the embedded hook forms under `crates/ws/tests`, as every
/// release up to 0.1.10 has them. Moving them into the source is itself a production
/// change against such a tag, so the transition can never pass as "nothing changed"; and
/// once it is released, test-only changes are free.
#[test]
fn the_move_out_of_tests_is_a_release_against_a_historical_tag() {
    let repo = Repo::empty("transition");
    for (path, text) in LAYOUT {
        if !path.contains("src/hooks/") && *path != "crates/ws/src/checkrepo.rs" {
            repo.write(path, text);
        }
    }
    repo.write(
        "crates/ws/src/checkrepo.rs",
        "const H: &str = include_str!(\"../tests/fixtures/hooks/dotfiles-snapshot\");\n",
    );
    repo.write(
        "crates/ws/tests/fixtures/hooks/dotfiles-snapshot",
        "#!/bin/sh\nexit 0\n",
    );
    repo.commit("the old layout");
    repo.git(&["tag", "ws-v0.1.0"]);
    assert_eq!(repo.version_check(), 0);

    // The move, bytes unchanged.
    repo.git(&[
        "mv",
        "crates/ws/tests/fixtures/hooks",
        "crates/ws/src/hooks",
    ]);
    repo.write(
        "crates/ws/src/checkrepo.rs",
        "const H: &str = include_str!(\"hooks/dotfiles-snapshot\");\n",
    );
    repo.commit("the hook forms move into the source");
    assert_eq!(repo.version_check(), 1, "the move must need a release");
    assert_eq!(repo.state("0.1.0"), "conflict");

    repo.declare("0.1.1");
    repo.commit("0.1.1");
    assert_eq!(repo.version_check(), 0);
    assert_eq!(repo.state("0.1.0"), "publish");
    repo.git(&["tag", "ws-v0.1.1"]);

    // From here a hook form is production data, and a test is not.
    repo.append("crates/ws/tests/cli.rs", "#[test]\nfn after() {}\n");
    repo.commit("tests");
    assert_eq!(repo.version_check(), 0);
    assert_eq!(repo.state("0.1.0,0.1.1"), "duplicate");
    repo.append("crates/ws/src/hooks/dotfiles-snapshot", "# changed\n");
    repo.commit("a hook form");
    assert_eq!(repo.version_check(), 1);
    assert_eq!(repo.state("0.1.0,0.1.1"), "conflict");
}
