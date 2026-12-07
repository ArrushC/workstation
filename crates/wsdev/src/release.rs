//! The release rules for the `ws` program (design section 6.2).
//!
//! A version is an ordering, not an API promise. The rule: when the release inputs differ
//! from those at the highest published tag, the declared version must be higher than it.

use std::fmt;
use std::str::FromStr;

use anyhow::{Result, anyhow, bail};

/// Everything that can change the shipped executable, as paths git understands. The release
/// workflow's `paths:` filter must name the same set (`tests/workflows.rs` holds them equal).
///
/// `crates/ws/tests` is not here: integration tests, their support programs and the
/// fixtures only tests read cannot reach the executable, so a change to them needs no
/// release. That is true because everything the program embeds lives in `crates/ws/src`
/// (the hook forms are in `src/hooks`), which `boundary` and `tests/boundary.rs` hold. A
/// test module inside a source file is a change to a source file, and needs a release.
/// Manifests, the lock file and the build script are inputs whole, with no attempt to tell
/// a test-only edit apart. A build script or Cargo setting that comes to depend on another
/// path adds that path here in the same change.
pub const RELEASE_INPUTS: &[&str] = &[
    "crates/ws/src",
    "crates/ws/build.rs",
    "crates/ws/Cargo.toml",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    ".github/workflows/ws-release.yml",
];

/// Prefix of a release tag: `ws-v0.1.0`.
pub const TAG_PREFIX: &str = "ws-v";

/// `major.minor.patch`, decimal, no leading zeros, nothing else. Deliberately not semver:
/// no pre-releases or build metadata exist here, so none can be mis-ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

impl Version {
    pub fn tag(&self) -> String {
        format!("{TAG_PREFIX}{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl FromStr for Version {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let field = |part: &str| -> Result<u64> {
            let plain = !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'));
            if !plain {
                bail!("not a version (want major.minor.patch): {s:?}");
            }
            part.parse()
                .map_err(|_| anyhow!("version field out of range: {s:?}"))
        };
        match s.split('.').collect::<Vec<_>>().as_slice() {
            [major, minor, patch] => Ok(Version {
                major: field(major)?,
                minor: field(minor)?,
                patch: field(patch)?,
            }),
            _ => bail!("not a version (want major.minor.patch): {s:?}"),
        }
    }
}

/// The highest version among tag names such as `ws-v0.0.1`. Other tags are ignored; a tag
/// with the prefix that isn't a version is an error, never skipped.
pub fn highest(tags: &[String]) -> Result<Option<Version>> {
    let mut best = None;
    for tag in tags {
        let Some(rest) = tag.strip_prefix(TAG_PREFIX) else {
            continue;
        };
        let version: Version = rest
            .parse()
            .map_err(|e| anyhow!("tag {tag:?} has the release prefix but: {e}"))?;
        best = best.max(Some(version));
    }
    Ok(best)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    /// `basis` says what the tree was compared with, so a checkout fetched without tags
    /// shows in the log instead of passing unnoticed.
    Ok {
        basis: String,
    },
    NeedsBump {
        highest: Version,
    },
}

/// The rule for a tree: if the release inputs differ from the highest published tag's, the
/// declared version must be higher than that tag. `inputs_differ(tag)` answers for one tag.
pub fn version_check(
    declared: &Version,
    highest: Option<&Version>,
    inputs_differ: impl FnOnce(&Version) -> Result<bool>,
) -> Result<Check> {
    let Some(highest) = highest else {
        return Ok(Check::Ok {
            basis: format!("no {TAG_PREFIX}* tags found"),
        });
    };
    if inputs_differ(highest)? && declared <= highest {
        return Ok(Check::NeedsBump { highest: *highest });
    }
    Ok(Check::Ok {
        basis: format!("compared against {}", highest.tag()),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    /// The declared version has no published release: build and publish it.
    Publish,
    /// Published already, from these same inputs: a repeated run, nothing to do.
    Duplicate,
    /// Published already from different inputs: two changes claimed one version.
    Conflict,
    /// Not published, but lower than a version that is: an old run started again. Publishing
    /// it now would put an older program out as the newest release.
    Stale,
}

/// What the release workflow should do with the declared version. `published` holds the
/// versions that have a tag; a draft left by a failed run has none, so it counts as absent.
pub fn release_state(
    declared: &Version,
    published: &[Version],
    inputs_differ: impl FnOnce(&Version) -> Result<bool>,
) -> Result<State> {
    if !published.contains(declared) {
        return Ok(match published.iter().max() {
            Some(highest) if declared < highest => State::Stale,
            _ => State::Publish,
        });
    }
    Ok(if inputs_differ(declared)? {
        State::Conflict
    } else {
        State::Duplicate
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn orders_numerically() {
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
    }

    #[test]
    fn rejects_malformed() {
        for s in [
            "1.2",
            "01.2.3",
            "1.2.3-rc1",
            "",
            "1.2.3.4",
            "v1.2.3",
            "1..3",
            "1.2.+3",
        ] {
            assert!(s.parse::<Version>().is_err(), "{s}");
        }
    }

    #[test]
    fn displays_as_parsed() {
        assert_eq!(v("0.10.2").to_string(), "0.10.2");
    }

    #[test]
    fn highest_ignores_foreign_tags() {
        let got = highest(&tags(&["v9.9.9", "ws-v0.0.2", "ws-v0.0.10"])).unwrap();
        assert_eq!(got, Some(v("0.0.10")));
    }

    #[test]
    fn highest_errors_on_bad_ws_tag() {
        assert!(highest(&tags(&["ws-vx"])).is_err());
    }

    #[test]
    fn no_tags_is_ok() {
        let got = version_check(&v("0.0.1"), None, |_| unreachable!()).unwrap();
        assert!(matches!(got, Check::Ok { .. }));
    }

    #[test]
    fn reports_basis() {
        let Check::Ok { basis } = version_check(&v("0.0.1"), None, |_| unreachable!()).unwrap()
        else {
            panic!()
        };
        assert_eq!(basis, "no ws-v* tags found");
        let Check::Ok { basis } =
            version_check(&v("0.0.1"), Some(&v("0.0.1")), |_| Ok(false)).unwrap()
        else {
            panic!()
        };
        assert_eq!(basis, "compared against ws-v0.0.1");
    }

    #[test]
    fn unchanged_inputs_need_no_bump() {
        let got = version_check(&v("0.0.1"), Some(&v("0.0.1")), |_| Ok(false)).unwrap();
        assert!(matches!(got, Check::Ok { .. }));
    }

    #[test]
    fn changed_inputs_need_a_higher_version() {
        let same = version_check(&v("0.0.1"), Some(&v("0.0.1")), |_| Ok(true)).unwrap();
        assert!(matches!(same, Check::NeedsBump { .. }));
        let higher = version_check(&v("0.0.2"), Some(&v("0.0.1")), |_| Ok(true)).unwrap();
        assert!(matches!(higher, Check::Ok { .. }));
    }

    #[test]
    fn lower_than_highest_with_changes_needs_bump() {
        let got = version_check(&v("0.0.1"), Some(&v("0.0.2")), |_| Ok(true)).unwrap();
        assert!(matches!(got, Check::NeedsBump { .. }));
    }

    #[test]
    fn unpublished_version_publishes() {
        let got = release_state(&v("0.0.2"), &[v("0.0.1")], |_| unreachable!()).unwrap();
        assert_eq!(got, State::Publish);
    }

    #[test]
    fn draft_is_not_published() {
        // A draft release has no tag, so it never appears in `published`.
        let got = release_state(&v("0.0.2"), &[], |_| unreachable!()).unwrap();
        assert_eq!(got, State::Publish);
    }

    #[test]
    fn lower_than_highest_is_refused() {
        // 0.0.2 was never published (its run failed) and 0.0.3 since was: re-running the old
        // run must not publish 0.0.2 now.
        let got =
            release_state(&v("0.0.2"), &[v("0.0.1"), v("0.0.3")], |_| unreachable!()).unwrap();
        assert_eq!(got, State::Stale);
    }

    #[test]
    fn same_inputs_is_duplicate() {
        let got = release_state(&v("0.0.1"), &[v("0.0.1")], |_| Ok(false)).unwrap();
        assert_eq!(got, State::Duplicate);
    }

    #[test]
    fn different_inputs_is_conflict() {
        let got = release_state(&v("0.0.1"), &[v("0.0.1")], |_| Ok(true)).unwrap();
        assert_eq!(got, State::Conflict);
    }

    #[test]
    fn inputs_are_checked_against_the_right_tag() {
        let mut asked = None;
        version_check(&v("0.0.3"), Some(&v("0.0.2")), |tag| {
            asked = Some(tag.to_string());
            Ok(false)
        })
        .unwrap();
        assert_eq!(asked.as_deref(), Some("0.0.2"));
    }
}
