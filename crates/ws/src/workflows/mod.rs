//! The commands that hand their work to another program, which owns it: `ws backup`
//! (restic), `ws services` (process-compose), `ws debug` (rr). Native from 0.1.18 (stage
//! 2.6a), held to what the Python did (`tests/tools_reference.rs`) and to the owner's
//! decisions where they depart from it (phase 2 plan, "2.6: the plan", L, M and O).
//!
//! What they share: the tool is started through `core::delegate` (no kill-on-close job, no
//! time limit, no forced end: the tool owns its shutdown), a temporary directory is an
//! `core::owned::OwnedDir` removed only once the tool has ended, and every refusal of
//! `ws`'s own comes before anything is started.

pub mod args;
pub mod backup;
pub mod debug;
pub mod services;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::core::owned::Cleanup;
use crate::records::show;

/// A parser's answer that ends the command (help, a usage error): its text, as the
/// Python's text streams wrote it, and its status.
fn answered(code: u8, stdout: &str, stderr: &str) -> ExitCode {
    let _ = std::io::stdout().write_all(show::lines(stdout).as_bytes());
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().write_all(show::lines(stderr).as_bytes());
    ExitCode::from(code)
}

/// Where `name` is on `PATH` as a file that can be run, as Python's `shutil.which` finds
/// it (a directory, or a file without permission to run it, is passed over).
fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file() && crate::core::fs::is_executable(candidate))
}

/// Say what a removal kept, one line each.
fn report(cleanup: &Cleanup) {
    for (path, why) in &cleanup.kept {
        show::warn(&format!("kept {}: {why}", path.display()));
    }
}

/// The status of a step that ended, once its directory's removal is known: the tool's (or
/// the cancellation's) when it is not 0; when it is 0 and the removal kept something, 1.
fn after_cleanup(status: i32, cleanup: &Cleanup) -> i32 {
    if status == 0 && !cleanup.complete() {
        1
    } else {
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_entry_turns_only_a_success_into_a_failure() {
        let mut kept = Cleanup::default();
        kept.kept.push((PathBuf::from("x"), "why".into()));
        let clean = Cleanup::default();
        assert_eq!(after_cleanup(0, &clean), 0);
        assert_eq!(after_cleanup(0, &kept), 1);
        assert_eq!(after_cleanup(7, &kept), 7);
        assert_eq!(after_cleanup(130, &kept), 130);
    }
}
