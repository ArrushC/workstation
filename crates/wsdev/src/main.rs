//! Maintenance commands for this checkout, built from the tree they act on.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};

use wsdev::release::{self, Check, RELEASE_INPUTS, State, TAG_PREFIX, Version};

#[derive(Parser)]
#[command(name = "wsdev", about = "Maintenance for the workstation checkout")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print the paths that can change the released ws executable, one per line
    ReleaseInputs,
    /// Fail when the release inputs changed since the highest tag without a version bump
    VersionCheck,
    /// Print what the release workflow should do: publish, duplicate, conflict or stale
    ReleaseState {
        /// The published versions, comma-separated (the workflow passes the releases GitHub
        /// lists). Without it, tags stand in for releases, which a hand-pushed tag can fool.
        #[arg(long)]
        published: Option<String>,
    },
    /// Print the version crates/ws declares
    DeclaredVersion,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("wsdev: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run(command: Cmd) -> Result<ExitCode> {
    match command {
        Cmd::ReleaseInputs => {
            for path in RELEASE_INPUTS {
                println!("{path}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::DeclaredVersion => {
            println!("{}", declared_version(&repo_root()?)?);
            Ok(ExitCode::SUCCESS)
        }
        Cmd::VersionCheck => {
            let root = repo_root()?;
            let declared = declared_version(&root)?;
            let highest = release::highest(&tags(&root)?)?;
            let check = release::version_check(&declared, highest.as_ref(), |tag| {
                inputs_differ(&root, tag)
            })?;
            match check {
                Check::Ok { basis } => {
                    println!("{basis}");
                    println!("ok: crates/ws declares {declared}");
                    Ok(ExitCode::SUCCESS)
                }
                Check::NeedsBump { highest } => {
                    println!("compared against {}", highest.tag());
                    eprintln!(
                        "the ws program's sources changed since {} but crates/ws still declares \
                         {declared}: raise the version in crates/ws/Cargo.toml above {highest}",
                        highest.tag()
                    );
                    Ok(ExitCode::FAILURE)
                }
            }
        }
        Cmd::ReleaseState { published } => {
            let root = repo_root()?;
            let declared = declared_version(&root)?;
            let published = match published {
                Some(list) => parse_versions(&list)?,
                None => tags(&root)?
                    .iter()
                    .filter_map(|tag| tag.strip_prefix(TAG_PREFIX))
                    .map(str::parse)
                    .collect::<Result<Vec<Version>>>()?,
            };
            let state =
                release::release_state(&declared, &published, |tag| inputs_differ(&root, tag))?;
            Ok(match state {
                State::Publish => {
                    println!("publish");
                    ExitCode::SUCCESS
                }
                State::Duplicate => {
                    println!("duplicate");
                    ExitCode::SUCCESS
                }
                State::Stale => {
                    println!("stale");
                    eprintln!(
                        "{declared} was never published and a higher version has been since: \
                         this is an old run; nothing is published"
                    );
                    ExitCode::FAILURE
                }
                State::Conflict => {
                    println!("conflict");
                    eprintln!(
                        "{} is already published from different sources: two changes claimed \
                         version {declared}; raise the version in crates/ws/Cargo.toml",
                        declared.tag()
                    );
                    ExitCode::FAILURE
                }
            })
        }
    }
}

/// `0.1.0,0.1.1` (or with the tag prefix); empty means none.
fn parse_versions(list: &str) -> Result<Vec<Version>> {
    list.split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.strip_prefix(TAG_PREFIX).unwrap_or(v).parse())
        .collect()
}

fn git(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .with_context(|| format!("running git {}", args.join(" ")))
}

fn repo_root() -> Result<PathBuf> {
    let cwd = std::env::current_dir()?;
    let out = git(&cwd, &["rev-parse", "--show-toplevel"])?;
    if !out.status.success() {
        bail!("not inside a git checkout");
    }
    Ok(PathBuf::from(String::from_utf8(out.stdout)?.trim()))
}

fn declared_version(root: &Path) -> Result<Version> {
    let path = root.join("crates/ws/Cargo.toml");
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {path:?}"))?;
    let manifest: toml::Table = text.parse().with_context(|| format!("parsing {path:?}"))?;
    manifest
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| anyhow!("{path:?} has no package.version string"))?
        .parse()
}

fn tags(root: &Path) -> Result<Vec<String>> {
    let pattern = format!("{TAG_PREFIX}*");
    let out = git(root, &["tag", "--list", &pattern])?;
    if !out.status.success() {
        bail!("git tag --list failed");
    }
    Ok(String::from_utf8(out.stdout)?
        .lines()
        .map(str::to_string)
        .collect())
}

/// Whether any release input differs between `version`'s tag and the working tree's HEAD.
fn inputs_differ(root: &Path, version: &Version) -> Result<bool> {
    let tag = version.tag();
    let mut args = vec!["diff", "--quiet", tag.as_str(), "HEAD", "--"];
    args.extend(RELEASE_INPUTS);
    match git(root, &args)?.status.code() {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        _ => bail!("git diff against {tag} failed (is the tag fetched?)"),
    }
}
