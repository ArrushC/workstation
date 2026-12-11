//! `ws open`'s command line, read as the Python's parser reads it (`cli._open_parser`,
//! argparse): the whole of it. Every command line has an answer here: the values, the
//! help, or the usage error argparse reports, in argparse's words.
//!
//! The Python's parser is the reference, and it is generous: a long option may be
//! shortened to any prefix that names only one, a value may follow `=`, `--` ends the
//! options (by rules of its own: `p --list --` is an error and `--list p --` is not), a
//! lone `-` or `-1` is a project name, one-letter options cluster. `parse` is argparse's
//! own procedure for this one parser, step for step, and is held to the Python's answer
//! for 20,477 command lines and its message for each of the 12,834 it refuses
//! (`tests/fixtures/phase2/open_args.json`, `open_messages.json`: written by the Python,
//! never by this).
//!
//! (Until stage 2.4b this file read only the plain forms and said "not sure" of the
//! rest, which were then forwarded to the Python. Nothing is forwarded now.)

use super::unicode;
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

// --- the whole command line (stage 2.4b) --------------------------------------------------

/// What the whole parser makes of a command line: every command line has an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    Open(Open),
    /// `-h`, `--help` (or a prefix of it): the help is printed and nothing else is done.
    Help,
    /// A usage error: the message that follows `ws open: error: `.
    Error(String),
}

/// The usage line, as the pinned Python (3.14) writes it at 80 columns, uncoloured (the
/// owner's decision H2: one fixed text, not wrapped to the terminal). Held to the Python's
/// own record of it (`tests/fixtures/phase2/open_messages.json`).
pub const USAGE: &str = USAGE_TEXT;

/// The help, the same way: the usage line, then the rest.
pub const HELP: &str = HELP_TEXT;

/// What a usage error prints on stderr: the usage line, then the error.
pub fn usage_error(message: &str) -> String {
    format!("{USAGE}ws open: error: {message}\n")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Help,
    /// Takes one value.
    Value,
    /// Takes none.
    Flag,
}

/// Every option string the Python's parser has, in the order it registered them (the
/// order an ambiguous prefix's matches are listed in), with what it does.
const OPTIONS: &[(&str, Kind)] = &[
    ("-h", Kind::Help),
    ("--help", Kind::Help),
    ("--layout", Kind::Value),
    ("--editor", Kind::Value),
    ("--run", Kind::Value),
    ("--cd", Kind::Flag),
    ("--tab", Kind::Flag),
    ("--list", Kind::Flag),
    ("--names", Kind::Flag),
    ("--prefs", Kind::Flag),
    ("--preview", Kind::Flag),
];

fn kind_of(option: &str) -> Option<Kind> {
    OPTIONS
        .iter()
        .find(|(name, _)| *name == option)
        .map(|(_, kind)| *kind)
}

/// An option as argparse names it in an error: all its strings, `/` between them.
fn named(option: &str) -> &'static str {
    match option {
        "-h" | "--help" => "-h/--help",
        other => OPTIONS
            .iter()
            .find(|(name, _)| *name == other)
            .map_or("", |(name, _)| name),
    }
}

/// One reading of a word that begins with `-`: the option it is (none: it is no option
/// this parser has), and what was written against it (`=value`, or the rest of a cluster
/// of one-letter options).
#[derive(Clone, Debug)]
struct Reading {
    option: Option<&'static str>,
    /// `=` when the value followed one; empty when it followed a one-letter option
    /// directly; `None` with no value.
    sep: Option<&'static str>,
    explicit: Option<String>,
}

/// argparse's `_parse_optional`: `None` for a word that is a positional; otherwise every
/// option it could be (more than one: ambiguous).
fn readings(word: &str) -> Option<Vec<Reading>> {
    let first = word.chars().next()?;
    if first != '-' {
        return None;
    }
    let exact = |name: &str| OPTIONS.iter().find(|(o, _)| *o == name).map(|(o, _)| *o);
    if let Some(option) = exact(word) {
        return Some(vec![Reading {
            option: Some(option),
            sep: None,
            explicit: None,
        }]);
    }
    if word.chars().count() == 1 {
        return None;
    }
    let split = word.split_once('=');
    if let Some((name, value)) = split
        && let Some(option) = exact(name)
    {
        return Some(vec![Reading {
            option: Some(option),
            sep: Some("="),
            explicit: Some(value.to_string()),
        }]);
    }
    // `_get_option_tuples`: prefixes.
    let mut found = Vec::new();
    let second = word.chars().nth(1);
    let (prefix, sep, explicit) = match split {
        Some((name, value)) => (name, Some("="), Some(value.to_string())),
        None => (word, None, None),
    };
    if second == Some('-') {
        for (option, _) in OPTIONS {
            if option.starts_with(prefix) {
                found.push(Reading {
                    option: Some(option),
                    sep,
                    explicit: explicit.clone(),
                });
            }
        }
    } else {
        // One dash: a one-letter option with the rest of the word against it, or a
        // prefix of an option that begins with one dash.
        let cut = word.char_indices().nth(2).map_or(word.len(), |(at, _)| at);
        let (short, rest) = word.split_at(cut);
        for (option, _) in OPTIONS {
            if *option == short {
                found.push(Reading {
                    option: Some(option),
                    sep: Some(""),
                    explicit: Some(rest.to_string()),
                });
            } else if option.starts_with(prefix) {
                found.push(Reading {
                    option: Some(option),
                    sep,
                    explicit: explicit.clone(),
                });
            }
        }
    }
    if !found.is_empty() {
        return Some(found);
    }
    // `-1`, `-.5`: a negative number is a positional (this parser has no option that
    // looks like one). A word with a space in it is a positional too. The rule is
    // argparse's `-\.?\d` on a `str`, where `\d` is a decimal digit of any script.
    let mut after = word.chars().skip(1);
    let number = match after.next() {
        Some('.') => after.next().is_some_and(unicode::is_digit),
        Some(c) => unicode::is_digit(c),
        None => false,
    };
    if number || word.contains(' ') {
        return None;
    }
    Some(vec![Reading {
        option: None,
        sep: None,
        explicit: None,
    }])
}

/// A string as Python's `repr` writes it, for the one message that quotes a value
/// (`ignored explicit argument 'x'`): `'` around it, or `"` when it holds a `'` and no
/// `"`; a backslash, the quote and what is not printable escaped.
pub(crate) fn python_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            // What is not printable (`str.isprintable`) is an escape of its code point,
            // as short as holds it.
            c if unicode::not_printable(c) => match c as u32 {
                code @ ..=0xff => out.push_str(&format!("\\x{code:02x}")),
                code @ ..=0xffff => out.push_str(&format!("\\u{code:04x}")),
                code => out.push_str(&format!("\\U{code:08x}")),
            },
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// The whole of `ws open`'s command line, as the Python's parser (argparse) reads it:
/// the values, the help, or the error it reports, for every command line. This is
/// `ArgumentParser._parse_known_args` for this one parser, step for step: the words are
/// first classed (an option, a positional, the `--` that ends the options), then options
/// and the one positional are taken in the order argparse takes them, so that the first
/// error it would meet is the one reported and a help it would reach first is a help.
///
/// Held to the Python's own answers for 20,477 command lines and to its message for each
/// of the 12,834 it refuses (`tests/fixtures/phase2/open_args.json`,
/// `open_messages.json`).
///
/// Two answers are this program's own, decided by the owner (H1): a word that is not
/// Unicode is a usage error (the Python carries such a word on); and `--preview` with no
/// project is a usage error (the Python stops with a traceback).
pub fn parse(words: &[OsString]) -> Parsed {
    let mut texts: Vec<&str> = Vec::with_capacity(words.len());
    for word in words {
        match word.to_str() {
            Some(text) => texts.push(text),
            None => {
                return Parsed::Error(format!(
                    "an argument is not Unicode: {}",
                    python_repr(&word.to_string_lossy())
                ));
            }
        }
    }
    match Machine::new(&texts).run() {
        Parsed::Open(open) if open.preview && !open.prefs && open.project.is_none() => {
            Parsed::Error("argument --preview: expected a project".to_string())
        }
        other => other,
    }
}

/// How a word was classed: argparse's pattern of `O`, `A` and `-`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Option,
    Positional,
    /// The `--` that ends the options.
    End,
}

struct Machine<'a> {
    words: &'a [&'a str],
    classes: Vec<Class>,
    readings: Vec<Option<Vec<Reading>>>,
    open: Open,
    /// The one positional has been taken (with a value or without).
    project_taken: bool,
    extras: Vec<String>,
}

enum Stop {
    Help,
    Error(String),
}

impl<'a> Machine<'a> {
    fn new(words: &'a [&'a str]) -> Self {
        let mut classes = Vec::with_capacity(words.len());
        let mut readings_of = Vec::with_capacity(words.len());
        let mut ended = false;
        for word in words {
            if ended {
                classes.push(Class::Positional);
                readings_of.push(None);
            } else if *word == "--" {
                ended = true;
                classes.push(Class::End);
                readings_of.push(None);
            } else {
                let found = readings(word);
                classes.push(if found.is_some() {
                    Class::Option
                } else {
                    Class::Positional
                });
                readings_of.push(found);
            }
        }
        Machine {
            words,
            classes,
            readings: readings_of,
            open: Open::default(),
            project_taken: false,
            extras: Vec::new(),
        }
    }

    fn run(mut self) -> Parsed {
        match self.consume() {
            Err(Stop::Help) => Parsed::Help,
            Err(Stop::Error(message)) => Parsed::Error(message),
            Ok(()) if !self.extras.is_empty() => {
                Parsed::Error(format!("unrecognized arguments: {}", self.extras.join(" ")))
            }
            Ok(()) => Parsed::Open(self.open),
        }
    }

    fn consume(&mut self) -> Result<(), Stop> {
        let last_option = self
            .classes
            .iter()
            .rposition(|class| *class == Class::Option);
        let mut at = 0;
        while last_option.is_some_and(|last| at <= last) {
            let next = (at..self.words.len())
                .find(|i| self.classes[*i] == Class::Option)
                .unwrap_or(self.words.len());
            if at != next {
                let end = self.positionals(at);
                if end > at {
                    at = end;
                    continue;
                }
            }
            if self.classes[at] != Class::Option {
                for i in at..next {
                    self.extras.push(self.words[i].to_string());
                }
                at = next;
            }
            at = self.option(at)?;
        }
        let stop = self.positionals(at);
        for i in stop..self.words.len() {
            self.extras.push(self.words[i].to_string());
        }
        Ok(())
    }

    /// argparse's `consume_positionals` for one positional that takes at most one word:
    /// its pattern is `-*A?-*`.
    fn positionals(&mut self, start: usize) -> usize {
        if self.project_taken {
            return start;
        }
        let mut end = start;
        while end < self.classes.len() && self.classes[end] == Class::End {
            end += 1;
        }
        if end < self.classes.len() && self.classes[end] == Class::Positional {
            end += 1;
        }
        while end < self.classes.len() && self.classes[end] == Class::End {
            end += 1;
        }
        // Nothing matched and an option follows: the positional is left for later.
        if end == start && end < self.classes.len() && self.classes[end] == Class::Option {
            return start;
        }
        self.project_taken = true;
        // The words taken, without the `--` (argparse removes the first one).
        let mut taken: Vec<&str> = self.words[start..end].to_vec();
        if (start..end).any(|i| self.classes[i] == Class::End)
            && let Some(at) = taken.iter().position(|word| *word == "--")
        {
            taken.remove(at);
        }
        if let [project] = taken.as_slice() {
            self.open.project = Some(project.to_string());
        }
        end
    }

    /// argparse's `consume_optional`.
    fn option(&mut self, start: usize) -> Result<usize, Stop> {
        let found = self.readings[start].clone().unwrap_or_default();
        if found.len() > 1 {
            let matches: Vec<&str> = found.iter().filter_map(|reading| reading.option).collect();
            return Err(Stop::Error(format!(
                "ambiguous option: {} could match {}",
                self.words[start],
                matches.join(", ")
            )));
        }
        let Reading {
            mut option,
            mut sep,
            mut explicit,
        } = found.into_iter().next().expect("an option has a reading");
        let mut taken: Vec<(&'static str, Option<String>)> = Vec::new();
        let stop;
        loop {
            let Some(name) = option else {
                self.extras.push(self.words[start].to_string());
                return Ok(start + 1);
            };
            let takes_value = kind_of(name) == Some(Kind::Value);
            match explicit.take() {
                Some(value) => {
                    let one_dash = !name.starts_with("--");
                    if !takes_value && one_dash && !value.is_empty() {
                        if sep.is_some_and(|sep| !sep.is_empty()) || value.starts_with('-') {
                            return Err(Stop::Error(format!(
                                "argument {}: ignored explicit argument {}",
                                named(name),
                                python_repr(&value)
                            )));
                        }
                        // A cluster of one-letter options: this one, then the next letter.
                        taken.push((name, None));
                        let mut letters = value.chars();
                        let letter = letters.next().expect("not empty");
                        let rest = letters.as_str();
                        let next = format!("-{letter}");
                        match OPTIONS.iter().find(|(o, _)| *o == next) {
                            Some((known, _)) => {
                                option = Some(known);
                                if rest.is_empty() {
                                    sep = None;
                                    explicit = None;
                                } else if let Some(after) = rest.strip_prefix('=') {
                                    sep = Some("=");
                                    explicit = Some(after.to_string());
                                } else {
                                    sep = Some("");
                                    explicit = Some(rest.to_string());
                                }
                            }
                            None => {
                                self.extras.push(format!("-{value}"));
                                stop = start + 1;
                                break;
                            }
                        }
                    } else if takes_value {
                        taken.push((name, Some(value)));
                        stop = start + 1;
                        break;
                    } else {
                        return Err(Stop::Error(format!(
                            "argument {}: ignored explicit argument {}",
                            named(name),
                            python_repr(&value)
                        )));
                    }
                }
                None => {
                    if takes_value {
                        // The next word must be a positional (not an option, not `--`).
                        match self.classes.get(start + 1) {
                            Some(Class::Positional) => {
                                taken.push((name, Some(self.words[start + 1].to_string())));
                                stop = start + 2;
                            }
                            _ => {
                                return Err(Stop::Error(format!(
                                    "argument {}: expected one argument",
                                    named(name)
                                )));
                            }
                        }
                    } else {
                        taken.push((name, None));
                        stop = start + 1;
                    }
                    break;
                }
            }
        }
        for (name, value) in taken {
            match name {
                "-h" | "--help" => return Err(Stop::Help),
                "--layout" => self.open.layout = value,
                "--editor" => self.open.editor = value,
                "--run" => self.open.run = value,
                "--cd" => self.open.cd = true,
                "--tab" => self.open.tab = true,
                "--list" => self.open.list = true,
                "--names" => self.open.names = true,
                "--prefs" => self.open.prefs = true,
                "--preview" => self.open.preview = true,
                _ => unreachable!("every option is one of these"),
            }
        }
        Ok(stop)
    }
}

const USAGE_TEXT: &str = concat!(
    "usage: ws open [-h] [--layout LAYOUT] [--editor EDITOR] [--run TASK] [--cd]\n",
    "               [--tab] [--list] [--prefs]\n",
    "               [project]\n",
);

const HELP_TEXT: &str = concat!(
    "usage: ws open [-h] [--layout LAYOUT] [--editor EDITOR] [--run TASK] [--cd]\n",
    "               [--tab] [--list] [--prefs]\n",
    "               [project]\n",
    "\n",
    "Open a project workspace: attach to its herdr-core shell (hc) if it is\n",
    "running, or start one in the project; it keeps running when you detach\n",
    "(ctrl+\\) or the connection drops. With zellij instead (projects.toml: mux), a\n",
    "session with the dev layout. Windows: change to the project.\n",
    "\n",
    "positional arguments:\n",
    "  project          a name (as listed), a session name or a path; picks when\n",
    "                   ambiguous\n",
    "\n",
    "options:\n",
    "  -h, --help       show this help message and exit\n",
    "  --layout LAYOUT  zellij: layout for a new session (default: projects.toml,\n",
    "                   else dev)\n",
    "  --editor EDITOR  EDITOR/VISUAL inside a new session (default: projects.toml)\n",
    "  --run TASK       start this mise task in a new session (hc: typed into its\n",
    "                   shell; zellij: the run pane)\n",
    "  --cd             just change this shell to the project\n",
    "  --tab            open it in a new WezTerm or Windows Terminal tab\n",
    "  --list           list known workspaces and their session state\n",
    "  --prefs          edit projects.toml (roots, editor, layout, startup)\n",
);
