//! `ws services [process-compose arguments...]`: process-compose in the current project
//! (stage 2.6a). process-compose owns the services and its own interrupts.
//!
//! The project is the worktree around the current directory, or the directory itself. It is
//! named by a key, the first 12 hex digits of the SHA-256 of its resolved path as text (on
//! Windows as Python's `realpath` writes it), and the key names its control socket (Linux:
//! `<state>/services/<key>.sock`, `--use-uds`), its port (Windows: `PC_PORT_NUM`, else
//! `20000 + key mod 30000`) and its log (`<state>/services/<key>.log`): the same names the
//! Python gave, so sockets, logs and ports already in use stay where they are.
//!
//! Refused before anything is started or made (status 2): a directory whose path is not
//! text (it has no key), on Windows one with no ordinary form, a Unix socket path longer
//! than a socket's address holds (107 bytes and the terminating NUL), and on Windows a
//! `PC_PORT_NUM` that is not a port from 1 to 65535 in decimal digits (leading zeros are
//! accepted and the value is passed on as given). `PC_PORT_NUM` is the explicit way to give
//! a project another port; no port is ever chosen or scanned for.
//!
//! `mise exec process-compose -- process-compose <connection> <arguments or up>` then runs
//! in the project's directory, with `mise` not pinned to the home, so the project's own
//! mise environment applies. On Unix this process becomes it (exec).

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::core::{delegate, fs, paths};
use crate::records::show;
use crate::workspace::discover;

pub const HELP: &str = "usage: ws services [process-compose arguments...]\n\
Defaults to up in the current project. Uses process-compose.yaml and mise's environment.\n\
Examples: ws services up -D; ws services attach; ws services process restart api\n\
Each project has its own local control socket/port. Tool help: ws services up --help\n";

/// The most bytes a Unix socket's path can have: `sun_path` holds 108, with the NUL.
pub const SOCKET_PATH_MOST: usize = 107;

/// Whether `ws services <words>` is only its help: `-h` or `--help` as the first word (a
/// later one is process-compose's).
pub fn is_help(words: &[OsString]) -> bool {
    words
        .first()
        .is_some_and(|word| word == "-h" || word == "--help")
}

pub fn main(words: &[OsString]) -> ExitCode {
    if is_help(words) {
        let _ = std::io::stdout().write_all(show::lines(HELP).as_bytes());
        return ExitCode::SUCCESS;
    }
    let here = match std::env::current_dir() {
        Ok(here) => here,
        Err(error) => return show::die(&format!("the current directory: {error}"), 2),
    };
    let root = discover::toplevel(&here).unwrap_or(here);
    let key = match key_of(&root) {
        Ok(key) => key,
        Err(why) => return show::die(&why, 2),
    };
    let state = match paths::state_dir() {
        Ok(state) => state,
        Err(error) => return show::die(&error.to_string(), 2),
    };
    let dir = state.join("services");
    let mut connection: Vec<OsString> = Vec::new();
    if cfg!(windows) {
        let port = match std::env::var_os("PC_PORT_NUM") {
            None => default_port(&key).to_string(),
            Some(value) => match port(&value) {
                Ok(port) => port.to_string(),
                Err(why) => return show::die(&why, 2),
            },
        };
        connection.extend(["--port".into(), port.into()]);
    } else {
        let socket = dir.join(format!("{key}.sock"));
        if let Err(why) = socket_fits(&socket) {
            return show::die(&why, 2);
        }
        connection.extend(["--use-uds".into(), "--unix-socket".into(), socket.into()]);
    }
    connection.extend([
        "--log-file".into(),
        dir.join(format!("{key}.log")).into_os_string(),
    ]);
    if let Err(error) = fs::private_dir(&dir) {
        return show::die(&format!("could not make {}: {error}", dir.display()), 1);
    }
    let mut command = Command::new("mise");
    command
        .args(["exec", "process-compose", "--", "process-compose"])
        .args(&connection);
    if words.is_empty() {
        command.arg("up");
    } else {
        command.args(words);
    }
    command.current_dir(&root);
    delegate::hand_over(command, Path::new("mise"))
}

/// The project's key: the first 12 hex digits of the SHA-256 of its resolved path as text.
fn key_of(root: &Path) -> Result<String, String> {
    let resolved: PathBuf = discover::resolve(root).ok_or_else(|| {
        format!(
            "the project's directory {} cannot be resolved",
            root.display()
        )
    })?;
    let Some(text) = resolved.to_str() else {
        return Err(format!(
            "the project's directory is not UTF-8 text ({}): its services are named from its \
             path as text, so they cannot be named",
            resolved.to_string_lossy()
        ));
    };
    if cfg!(windows) && text.starts_with(r"\\?\") {
        return Err(format!(
            "the project's directory has no ordinary Windows form ({text}): its services are \
             named from that form, so they cannot be named"
        ));
    }
    Ok(key(text))
}

/// The first 12 hex digits of the SHA-256 of `text`.
pub fn key(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The Windows port of a project with no `PC_PORT_NUM`: 20000 + its key mod 30000.
pub fn default_port(key: &str) -> u64 {
    20_000 + u64::from_str_radix(key, 16).unwrap_or_default() % 30_000
}

/// `PC_PORT_NUM` as given, if it is a port from 1 to 65535 in ASCII decimal digits (leading
/// zeros accepted); else why not.
pub fn port(value: &OsStr) -> Result<&str, String> {
    let refused = |shown: &str| {
        format!(
            "PC_PORT_NUM must be a port from 1 to 65535 in decimal digits (it is {shown}); \
             unset it for the project's own port"
        )
    };
    let Some(text) = value.to_str() else {
        return Err(refused("not text"));
    };
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(refused(&format!("{text:?}")));
    }
    let digits = text.trim_start_matches('0');
    if digits.is_empty() || digits.len() > 5 || digits.parse::<u32>().map_or(true, |n| n > 65_535) {
        return Err(refused(&format!("{text:?}")));
    }
    Ok(text)
}

/// Whether a Unix socket can be bound at `socket`: its path, in bytes, at most 107 (the
/// address holds 108 with the terminating NUL) and with no NUL of its own.
pub fn socket_fits(socket: &Path) -> Result<(), String> {
    let bytes = socket.as_os_str().as_encoded_bytes();
    if bytes.contains(&0) {
        return Err(format!(
            "the services' control socket path holds a NUL byte: {}",
            socket.display()
        ));
    }
    if bytes.len() > SOCKET_PATH_MOST {
        return Err(format!(
            "the services' control socket would be {} ({} bytes), and a Unix socket's path \
             holds at most {SOCKET_PATH_MOST}: process-compose was not started",
            socket.display(),
            bytes.len()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_is_the_first_word_only() {
        let words = |list: &[&str]| -> Vec<OsString> { list.iter().map(OsString::from).collect() };
        assert!(is_help(&words(&["-h"])));
        assert!(is_help(&words(&["--help", "x"])));
        assert!(!is_help(&words(&["up", "--help"])));
        assert!(!is_help(&words(&[])));
        assert!(!is_help(&words(&["--he"])));
    }

    #[test]
    fn the_key_and_port_are_the_pythons() {
        // sha256("/home/u/projects/alpha") in Python: 12 digits, then the port formula.
        let key = key("/home/u/projects/alpha");
        assert_eq!(key.len(), 12);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        let n = u64::from_str_radix(&key, 16).unwrap();
        assert_eq!(default_port(&key), 20_000 + n % 30_000);
        assert_eq!(super::key(""), "e3b0c44298fc");
    }

    #[test]
    fn a_port_is_decimal_digits_from_1_to_65535() {
        fn ok(text: &str) -> Result<&str, String> {
            port(OsStr::new(text))
        }
        for good in ["1", "80", "8123", "65535", "080", "00001", "0065535"] {
            assert_eq!(ok(good), Ok(good), "{good}");
        }
        for bad in [
            "",
            " ",
            " 8080",
            "8080 ",
            "+80",
            "-80",
            "0",
            "000",
            "65536",
            "70000",
            "99999999999",
            "abc",
            "80a",
            "８０",
            "0x50",
            "1e3",
            "80\n",
        ] {
            assert!(ok(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_path_of_107_bytes_fits_and_108_does_not() {
        let at = |n: usize| PathBuf::from(format!("/{}", "s".repeat(n - 1)));
        assert_eq!(at(107).as_os_str().len(), 107);
        assert!(socket_fits(&at(107)).is_ok());
        let refused = socket_fits(&at(108)).unwrap_err();
        assert!(refused.contains("(108 bytes)"), "{refused}");
        assert!(socket_fits(&at(400)).is_err());
        // Counted in bytes, not characters: 53 two-byte characters and a slash are 107.
        let wide = PathBuf::from(format!("/{}", "é".repeat(53)));
        assert_eq!(wide.as_os_str().len(), 107);
        assert!(socket_fits(&wide).is_ok());
        let wider = PathBuf::from(format!("/{}x", "é".repeat(53)));
        assert!(socket_fits(&wider).is_err());
    }
}
