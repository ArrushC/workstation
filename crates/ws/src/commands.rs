//! Commands that mise already implements. ws only names them; it never duplicates their logic.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitCode};

use crate::core::process;

/// `ws edit|diff|status|record` are `mise dot …`; `ws update` is this host's update task.
/// Arguments pass through untouched, mise's output is the output, and its exit status is
/// the exit status.
pub fn delegated(command: &str, args: &[OsString]) -> ExitCode {
    let mise: &[&str] = match command {
        "edit" => &["dot", "edit"],
        "diff" => &["dot", "diff"],
        "status" => &["dot", "status"],
        "record" => &["dot", "add", "--changed"],
        "update" if cfg!(windows) => &["run", "update-windows"],
        "update" => &["run", "update"],
        other => unreachable!("not a delegated command: {other}"),
    };
    let argv = match process::mise_argv(mise) {
        Ok(argv) => argv,
        Err(error) => {
            eprintln!("ws: {error:#}");
            return ExitCode::from(2);
        }
    };
    let mut run = Command::new(&argv[0]);
    run.args(&argv[1..]).args(args);
    // mise and what it starts inherit nothing of the old hand-off (legacy sanitisation).
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        run.env_remove(name);
    }
    process::hand_over(run, Path::new("mise"))
}
