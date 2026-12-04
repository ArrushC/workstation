//! Embeds what `--version` reports: a `-dev` suffix unless the release workflow built this,
//! and the source commit.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=WS_RELEASE");
    println!("cargo:rerun-if-env-changed=WS_BUILD_COMMIT");

    let release = std::env::var("WS_RELEASE").is_ok_and(|v| v == "1");
    println!(
        "cargo:rustc-env=WS_VERSION_SUFFIX={}",
        if release { "" } else { "-dev" }
    );

    let commit = std::env::var("WS_BUILD_COMMIT")
        .ok()
        .filter(|c| !c.is_empty())
        .or_else(git_head)
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=WS_COMMIT={commit}");
}

fn git_head() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let head = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!head.is_empty()).then_some(head)
}
