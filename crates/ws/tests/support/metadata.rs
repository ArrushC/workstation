//! What a file can have beside its content, put there and read by the system's own calls and
//! tools, not by `ws`. All of it is made up.
#![allow(dead_code)]

use std::path::Path;

pub use ws::provision::folder::Extra;

/// What a replacement would lose: its name in a test, what `ws` calls it, and how a file gets it.
/// Neither the content nor the mode changes with it.
pub type Loss = (&'static str, Extra, fn(&Path));

/// A word that is in each of them, and must be in no message.
pub const PRIVATE: &str = "privatenote";

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::{Extra, Loss, PRIVATE};

    /// A POSIX access list, and the one that a directory passes on.
    pub const LIST: &str = "system.posix_acl_access";
    pub const PASSED_ON: &str = "system.posix_acl_default";
    /// What `all` says of a file that has what `pass_on` has its directory pass on.
    pub const PASSED: &str = LIST;

    pub fn losses() -> Vec<Loss> {
        vec![
            ("an attribute", Extra::Attributes, |file| {
                set(file, &format!("user.{PRIVATE}"), PRIVATE.as_bytes());
            }),
            ("an entry for a user", Extra::AccessList, |file| {
                set(file, LIST, &list(&[(2, 4, 12_345)], 0));
            }),
            ("an entry for a group", Extra::AccessList, |file| {
                set(file, LIST, &list(&[(8, 4, 12_345)], 0));
            }),
        ]
    }

    /// The owner's own rights, these entries (kind, rights, whose), and what they are cut to.
    pub fn list(named: &[(u16, u16, u32)], cut: u16) -> Vec<u8> {
        const NOBODY: u32 = u32::MAX;
        let mut entries = vec![(1, 6, NOBODY)];
        entries.extend(named);
        entries.extend([(4, 0, NOBODY), (0x10, cut, NOBODY), (0x20, 0, NOBODY)]);
        entries.sort_by_key(|entry| entry.0);
        let mut bytes = 2u32.to_le_bytes().to_vec();
        for (kind, rights, whose) in entries {
            bytes.extend(kind.to_le_bytes());
            bytes.extend(rights.to_le_bytes());
            bytes.extend(whose.to_le_bytes());
        }
        bytes
    }

    fn path(path: &Path) -> CString {
        CString::new(path.as_os_str().as_bytes()).unwrap()
    }

    pub fn set(file: &Path, name: &str, value: &[u8]) {
        let (file, name) = (path(file), CString::new(name).unwrap());
        // SAFETY: two NUL-terminated texts, and a value of the length said.
        let failed = unsafe {
            let value_at = value.as_ptr().cast();
            libc::lsetxattr(file.as_ptr(), name.as_ptr(), value_at, value.len(), 0)
        };
        assert_eq!(failed, 0, "{name:?}: {}", std::io::Error::last_os_error());
    }

    /// Every attribute of a file, with its value: its access list and its label are among them.
    pub fn all(file: &Path) -> String {
        let file = path(file);
        let mut names = vec![0u8; 1 << 16];
        // SAFETY: a NUL-terminated path, and a buffer of the length said.
        let length =
            unsafe { libc::llistxattr(file.as_ptr(), names.as_mut_ptr().cast(), names.len()) };
        names.truncate(usize::try_from(length).unwrap());
        let mut said: Vec<String> = names
            .split_inclusive(|byte| *byte == 0)
            .map(|name| {
                let mut value = vec![0u8; 1 << 16];
                // SAFETY: two NUL-terminated texts, and a buffer of the length said.
                let length = unsafe {
                    let value_at = value.as_mut_ptr().cast();
                    libc::lgetxattr(file.as_ptr(), name.as_ptr().cast(), value_at, value.len())
                };
                value.truncate(usize::try_from(length).unwrap());
                format!("{} = {value:?}", String::from_utf8_lossy(name))
            })
            .collect();
        said.sort();
        said.join("\n")
    }

    /// Has `directory` pass on an access list with an entry for a user.
    pub fn pass_on(directory: &Path) {
        set(directory, PASSED_ON, &list(&[(2, 4, 12_345)], 4));
    }
}

#[cfg(windows)]
mod windows {
    use std::path::Path;
    use std::process::Command;

    use super::{Extra, Loss, PRIVATE};

    pub fn losses() -> Vec<Loss> {
        vec![
            ("a stream", Extra::Streams, |file| {
                let stream = format!("{}:{PRIVATE}", file.display());
                std::fs::write(stream, PRIVATE).unwrap();
            }),
            ("the mark of a download", Extra::Streams, |file| {
                let stream = format!("{}:Zone.Identifier", file.display());
                let mark = format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={PRIVATE}\r\n");
                std::fs::write(stream, mark).unwrap();
            }),
            ("a label", Extra::Label, |file| {
                run(Command::new("icacls")
                    .arg(file)
                    .args(["/setintegritylevel", "L"]));
            }),
            // (Both are lost; the label is what is told.)
            ("a label beside a stream", Extra::Label, |file| {
                std::fs::write(format!("{}:{PRIVATE}", file.display()), PRIVATE).unwrap();
                run(Command::new("icacls")
                    .arg(file)
                    .args(["/setintegritylevel", "L"]));
            }),
        ]
    }

    fn run(command: &mut Command) -> String {
        let run = command.output().unwrap();
        assert!(run.status.success(), "{command:?}: {run:?}");
        String::from_utf8_lossy(&run.stdout).into_owned()
    }

    /// The access list and the label of a file, and its streams with their sizes.
    pub fn all(file: &Path) -> String {
        let name = file.file_name().unwrap().to_str().unwrap();
        let list = run(Command::new("icacls").arg(file));
        let streams = run(Command::new("cmd")
            .args(["/d", "/c", "dir", "/r"])
            .arg(file));
        let streams = streams.lines().filter(|line| line.contains(name));
        format!("{list}\n{}", streams.collect::<Vec<_>>().join("\n"))
    }

    /// What `all` says of a file that has what `pass_on` has its directory pass on.
    pub const PASSED: &str = "Low Mandatory Level";

    /// Has `directory` pass on a label.
    pub fn pass_on(directory: &Path) {
        run(Command::new("icacls")
            .arg(directory)
            .args(["/setintegritylevel", "(OI)(CI)L"]));
    }
}
