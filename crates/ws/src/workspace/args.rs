//! `ws open`'s command line, read as the Python's parser reads it (`cli._open_parser`,
//! argparse), for the forms this reads at all.
//!
//! The Python's parser is the reference while it exists, and it is generous: a long option
//! may be shortened to any prefix that names only one, a value may follow `=`, `--` ends
//! the options (by rules of its own: `p --list --` is an error and `--list p --` is not),
//! a lone `-` or `-1` is a project name. This reads the plain forms and says
//! `None` for every other: that is "not sure", and the caller hands the command line to
//! the Python unchanged, which then parses it itself. So nothing here needs to print a
//! usage error or the help, and nothing is ever read here differently from the Python:
//! `tests/open.rs` holds every answer this gives to the Python's own, over twenty thousand
//! command lines (`tests/fixtures/phase2/open_args.json`).
//!
//! Read here:
//! - each long option, whole or shortened to a prefix that names exactly one option;
//! - a value for `--layout`, `--editor` and `--run`, as the next word when that word does
//!   not begin with `-`, or after `=`;
//! - one project, anywhere among the options.
//!
//! Not read (`None`): the help (`-h`, `--help` and its prefixes: the Python prints it), a
//! word beginning with one `-` (argparse has rules of its own for `-`, `-1` and `-x`), an
//! option that is unknown or shortened to something two options begin with, `=` after an
//! option that takes no value, a value option with no value or with one that begins with
//! `-`, a second project, `--` anywhere, and any word that is not Unicode.

use std::ffi::OsString;

/// What `ws open` was asked, option by option.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Open {
    pub project: Option<String>,
    pub layout: Option<String>,
    pub editor: Option<String>,
    pub run: Option<String>,
    pub cd: bool,
    pub tab: bool,
    pub list: bool,
    pub names: bool,
    pub prefs: bool,
    pub preview: bool,
}

/// Every long option the Python's parser has, the help among them: a prefix is matched
/// against all of these, as argparse matches it.
const LONG: &[&str] = &[
    "--help",
    "--layout",
    "--editor",
    "--run",
    "--cd",
    "--tab",
    "--list",
    "--names",
    "--prefs",
    "--preview",
];

/// The one option `name` is or is a prefix of.
fn option(name: &str) -> Option<&'static str> {
    if let Some(exact) = LONG.iter().find(|option| **option == name) {
        return Some(exact);
    }
    let mut matching = LONG.iter().filter(|option| option.starts_with(name));
    match (matching.next(), matching.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// The command line after `open`, read; `None` when this is not sure of it.
pub fn parse(words: &[OsString]) -> Option<Open> {
    let words: Vec<&str> = words
        .iter()
        .map(|word| word.to_str())
        .collect::<Option<_>>()?;
    let mut open = Open::default();
    let mut projects: Vec<&str> = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let word = words[at];
        at += 1;
        if word == "--" {
            return None;
        }
        if !word.starts_with('-') {
            projects.push(word);
            continue;
        }
        if !word.starts_with("--") {
            return None;
        }
        let (name, given) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (word, None),
        };
        let option = option(name)?;
        let value = match option {
            "--layout" | "--editor" | "--run" => Some(match given {
                Some(value) => value,
                None => {
                    let next = *words.get(at)?;
                    if next.starts_with('-') {
                        return None;
                    }
                    at += 1;
                    next
                }
            }),
            _ if given.is_some() => return None,
            _ => None,
        };
        match option {
            "--layout" => open.layout = value.map(str::to_string),
            "--editor" => open.editor = value.map(str::to_string),
            "--run" => open.run = value.map(str::to_string),
            "--cd" => open.cd = true,
            "--tab" => open.tab = true,
            "--list" => open.list = true,
            "--names" => open.names = true,
            "--prefs" => open.prefs = true,
            "--preview" => open.preview = true,
            // The help: the Python prints it.
            _ => return None,
        }
    }
    match projects.as_slice() {
        [] => {}
        [project] => open.project = Some(project.to_string()),
        _ => return None,
    }
    Some(open)
}

/// What `ws open` does with a command line, in the order the Python decides it: the
/// preferences first, then a preview, then a listing, then opening a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Form {
    /// `--prefs`: edit `projects.toml` (writes it when it is not there, starts an editor).
    Prefs,
    /// `--preview <project>`: what a picker shows for a project.
    Preview(String),
    /// `--names`, with or without `--list`: one label a line.
    Names,
    /// `--list`: one line a workspace.
    List,
    /// Everything else: resolve a project, or pick one, and open it.
    Open,
}

impl Open {
    /// Which of its forms this is. `None` for a preview of no project: the Python does not
    /// answer that (it stops with an error of its own), so it is not classified here.
    pub fn form(&self) -> Option<Form> {
        if self.prefs {
            return Some(Form::Prefs);
        }
        if self.preview {
            return self.project.clone().map(Form::Preview);
        }
        if self.names {
            return Some(Form::Names);
        }
        if self.list {
            return Some(Form::List);
        }
        Some(Form::Open)
    }
}

/// The read-only form a command line is, when it is one and this is sure of it: a
/// preview, the names or the list. Everything else (opening, the preferences, the help, an
/// error, anything not read) is `None` and is the Python's, with its words unchanged.
pub fn read_only(words: &[OsString]) -> Option<Form> {
    match parse(words)?.form()? {
        form @ (Form::Preview(_) | Form::Names | Form::List) => Some(form),
        Form::Prefs | Form::Open => None,
    }
}
