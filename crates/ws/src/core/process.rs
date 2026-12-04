//! Running other programs: always an argument vector, never a shell string.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};

use anyhow::Result;

use super::paths;

/// Exit code for "the program is not there", as a shell reports it.
pub const NOT_FOUND: u8 = 127;

/// `mise -C <home> <args…>`. mise finds its config by walking up from the working directory,
/// so every call is pinned to the home directory: the checkout it manages is this host's own.
pub fn mise_argv<I, S>(args: I) -> Result<Vec<OsString>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut argv = vec![
        OsString::from("mise"),
        OsString::from("-C"),
        paths::home()?.into_os_string(),
    ];
    argv.extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
    Ok(argv)
}

/// Where `program` is on `PATH`, if anywhere. On Windows a bare name also matches `name.exe`.
pub fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let plain = dir.join(program);
        if is_file(&plain) {
            return Some(plain);
        }
        if cfg!(windows) {
            let exe = dir.join(format!("{program}.exe"));
            if is_file(&exe) {
                return Some(exe);
            }
        }
    }
    None
}

fn is_file(path: &Path) -> bool {
    path.is_file()
}

/// A child's exit status as this process's own: its code, or 128+N when signal N ended it.
pub fn exit_code(status: ExitStatus) -> ExitCode {
    if let Some(code) = status.code() {
        // Exit codes are 0..=255 on Unix; Windows codes are wider and are cut to a byte.
        return ExitCode::from((code & 0xff) as u8);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return ExitCode::from((128 + signal) as u8);
        }
    }
    ExitCode::FAILURE
}

/// Standard output of `argv`, trimmed, when it ran and succeeded.
pub fn output_line(argv: &[OsString]) -> Option<String> {
    let (program, args) = argv.split_first()?;
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!line.is_empty()).then_some(line)
}
