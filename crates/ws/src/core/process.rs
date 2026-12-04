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
        return ExitCode::from(byte_code(code));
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

/// Run `command` as the rest of this process. On Unix this process becomes it, so its exit
/// status, its signals and Ctrl-C at one of its prompts behave exactly as if the shell had
/// started it. Windows has no exec: start it and wait. `program` is for the message when it
/// cannot start, which is exit 127 as a shell reports it.
pub fn hand_over(mut command: Command, program: &Path) -> ExitCode {
    #[cfg(unix)]
    let error = {
        use std::os::unix::process::CommandExt;
        command.exec() // returns only if it could not start
    };
    #[cfg(not(unix))]
    let error = match command.status() {
        // Windows exit codes are 32 bits wide; leave with the child's own, not one byte of it.
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => error,
    };
    eprintln!("ws: could not start {}: {error}", program.display());
    ExitCode::from(NOT_FOUND)
}

/// A child's exit code as one byte. Windows codes are wider: a failure whose low byte happens
/// to be zero (256, or an NTSTATUS such as 0xC0000100) must not come out as success.
fn byte_code(code: i32) -> u8 {
    match (code & 0xff) as u8 {
        0 if code != 0 => 1,
        low => low,
    }
}

/// An argument vector as a person would type it, for display and for fzf's preview command:
/// POSIX shell quoting, or on Windows the quoting its C runtime reads back.
pub fn shell_join<S: AsRef<str>>(argv: &[S]) -> String {
    let quote = |arg: &str| -> String {
        if cfg!(windows) {
            if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
                return arg.to_string();
            }
            let mut out = String::from("\"");
            let mut backslashes = 0;
            for c in arg.chars() {
                match c {
                    '\\' => backslashes += 1,
                    '"' => {
                        out.push_str(&"\\".repeat(backslashes * 2 + 1));
                        out.push('"');
                        backslashes = 0;
                    }
                    other => {
                        out.push_str(&"\\".repeat(backslashes));
                        out.push(other);
                        backslashes = 0;
                    }
                }
            }
            out.push_str(&"\\".repeat(backslashes * 2));
            out.push('"');
            return out;
        }
        let safe = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
        if !arg.is_empty() && arg.chars().all(safe) {
            arg.to_string()
        } else {
            format!("'{}'", arg.replace('\'', "'\"'\"'"))
        }
    };
    argv.iter()
        .map(|arg| quote(arg.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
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

#[cfg(test)]
mod tests {
    use super::byte_code;

    #[cfg(unix)]
    #[test]
    fn an_argv_is_quoted_as_python_shlex_quotes_it() {
        use super::shell_join;
        assert_eq!(
            shell_join(&["cp", "--", "/a b/c", "it's", "", "x=1,y:z@%+-_./"]),
            "cp -- '/a b/c' 'it'\"'\"'s' '' x=1,y:z@%+-_./"
        );
    }

    #[test]
    fn a_wide_failure_code_never_becomes_success() {
        assert_eq!(byte_code(0), 0);
        assert_eq!(byte_code(3), 3);
        assert_eq!(byte_code(255), 255);
        assert_eq!(byte_code(256), 1);
        assert_eq!(byte_code(0x0100_0000), 1);
        assert_eq!(byte_code(-1), 255);
        assert_eq!(byte_code(0xC000_0100_u32 as i32), 1);
    }
}
