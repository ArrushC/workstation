//! What Windows' own tools show and change of a file's access: `icacls`, `dir`, `whoami`.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

fn run(command: &mut Command) -> String {
    let run = command.output().unwrap();
    assert!(run.status.success(), "{command:?}: {run:?}");
    String::from_utf8_lossy(&run.stdout).into_owned()
}

pub fn icacls(path: &Path, arguments: &[&str]) {
    run(Command::new("icacls").arg(path).args(arguments));
}

pub fn grant(path: &Path, whom: &str) {
    icacls(path, &["/grant", whom]);
}

/// `path` cut off from what it inherits, with this one entry and no other.
pub fn only(path: &Path, whom: &str) {
    icacls(path, &["/inheritance:r"]);
    // (What a directory without the auto-inherit flag passed on counts as the file's own.)
    let user = format!("*{}", user().0);
    icacls(path, &["/remove", "*S-1-5-18", "*S-1-5-32-544", &user]);
    grant(path, whom);
    let now = list(path);
    assert!(protected(&now) && now.matches('(').count() == 1, "{now}");
}

/// The access list of `path` as text (SDDL), as Windows' own tool saves it.
pub fn list(path: &Path) -> String {
    let out = ws::core::owned::OwnedDir::make("ws-folder-list-").unwrap();
    let file = out.path().join("list");
    run(Command::new("icacls").arg(path).arg("/save").arg(&file));
    let units: Vec<u16> = std::fs::read(&file)
        .unwrap()
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let text = String::from_utf16(&units).unwrap();
    assert!(out.remove().complete());
    let list = text.lines().find(|line| line.starts_with("D:"));
    list.unwrap_or_else(|| panic!("no list: {text}")).to_owned()
}

/// The same list without the marks of what is inherited, and nothing else left out.
pub fn unmarked(list: &str) -> String {
    list.replacen("D:AI(", "D:(", 1).replace(";ID;", ";;")
}

/// The line of `dir` that says whose `file` is.
pub fn owner(file: &Path) -> String {
    let said = run(Command::new("cmd")
        .args(["/d", "/c", "dir", "/q"])
        .arg(file));
    let name = file.file_name().unwrap().to_str().unwrap();
    let line = said.lines().find(|line| line.ends_with(name));
    line.unwrap_or_else(|| panic!("{said}")).to_owned()
}

/// Who a list names, each as the list spells it.
pub fn accounts(list: &str) -> BTreeSet<String> {
    list.split('(')
        .skip(1)
        .map(|entry| {
            entry
                .split(')')
                .next()
                .unwrap()
                .split(';')
                .nth(5)
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// The user's SID, and how a list spells it.
pub fn user() -> (String, String) {
    let who = run(Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]));
    let sid = who.trim().rsplit(',').next().unwrap().trim_matches('"');
    // (The machine's own administrator is spelled LA in a list.)
    let spelled = if sid.ends_with("-500") { "LA" } else { sid };
    (sid.to_owned(), spelled.to_owned())
}

/// The three who may read what is private: SYSTEM, the administrators, the user.
pub fn ours() -> BTreeSet<String> {
    BTreeSet::from(["SY".to_owned(), "BA".to_owned(), user().1])
}

pub fn protected(list: &str) -> bool {
    list[2..].split('(').next().unwrap().contains('P')
}
