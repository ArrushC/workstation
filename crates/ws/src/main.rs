//! Phase 0 placeholder. It exists to prove the build, release and mise install path; it is
//! not the workstation CLI and is never installed under the name `ws`.

use std::process::ExitCode;
use std::time::Duration;

/// `hold` keeps the process alive so a Windows host can be shown replacing nothing under a
/// running executable. Bounded, so a forgotten one ends by itself.
const MAX_HOLD_SECONDS: u64 = 600;

const USAGE: &str = "usage: ws-spike --version | check-repo <dir> | hold <seconds, at most 600>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--version"] => {
            println!(
                "ws-spike {}{} ({})",
                env!("CARGO_PKG_VERSION"),
                env!("WS_VERSION_SUFFIX"),
                env!("WS_COMMIT")
            );
            ExitCode::SUCCESS
        }
        ["check-repo", dir] => {
            eprintln!("placeholder: no compatibility guarantee until phase 1 (asked about {dir})");
            ExitCode::SUCCESS
        }
        ["hold", seconds] => match seconds.parse::<u64>() {
            Ok(seconds) if seconds <= MAX_HOLD_SECONDS => {
                std::thread::sleep(Duration::from_secs(seconds));
                ExitCode::SUCCESS
            }
            _ => usage(),
        },
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
