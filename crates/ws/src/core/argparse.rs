//! argparse's procedure (Python 3.14), for the parsers this program reproduces word for word:
//! `ws runs`, `ws bench` (`records/args.rs`), `ws backup` and `ws debug` (`workflows`).
//!
//! This is argparse's own procedure (`_parse_known_args`, `_parse_optional`,
//! `_get_option_tuples`, `_match_argument`, `_match_arguments_partial`, `_get_values`, the
//! subparsers action), step for step: the words are classed (an option, a positional, the
//! `--` that ends the options), options and positionals are taken in the order argparse
//! takes them, a subparser reads what follows its name and hands back what it does not
//! know, and the first error argparse would meet is the one reported. A parser is a table
//! (`Parser`, `Arg`); each table is held to the Python's answer for every command line of
//! its record (`tests/fixtures/phase2/records_args.json`, `tools_args.json`).
//!
//! Moved from `records/args.rs` unchanged (stage 2.6a), with three of argparse's features
//! the new tables need: `append` (`Does::Append`), a required option (`required` on an
//! option), and a positional's `choices`.
//!
//! The texts are the pinned Python's at 80 columns, uncoloured (Python 3.14 colours help at a
//! terminal): fixed, not wrapped to the terminal (as `ws open`'s, decided for 2.4b).
//!
//! One answer is this program's own (the owner's decision N.1): a word that is not
//! Unicode is a usage error before anything else (the Python carried such a word on;
//! so does `ws debug record --` now refuse one meant for rr).

use std::ffi::OsString;

use crate::workspace::args::python_repr;
use crate::workspace::unicode;

/// What a member of the namespace holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    None,
    Text(String),
    /// A whole number as Python's `int` reads one, in its plain decimal form.
    Int(String),
    Bool(bool),
    List(Vec<String>),
}

/// argparse's `Namespace`: members in the order they were first set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Namespace(pub Vec<(&'static str, Value)>);

impl Namespace {
    fn set(&mut self, dest: &'static str, value: Value) {
        match self.0.iter_mut().find(|(name, _)| *name == dest) {
            Some((_, slot)) => *slot = value,
            None => self.0.push((dest, value)),
        }
    }

    fn has(&self, dest: &str) -> bool {
        self.0.iter().any(|(name, _)| *name == dest)
    }

    pub fn get(&self, dest: &str) -> &Value {
        self.0
            .iter()
            .find(|(name, _)| *name == dest)
            .map_or(&Value::None, |(_, value)| value)
    }

    pub fn text(&self, dest: &str) -> Option<&str> {
        match self.get(dest) {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn flag(&self, dest: &str) -> bool {
        matches!(self.get(dest), Value::Bool(true))
    }
}

/// What a command line comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    Namespace(Namespace),
    /// Help (`code` 0, on stdout) or a usage error (`code` 2, on stderr).
    Exit {
        code: u8,
        stdout: String,
        stderr: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nargs {
    /// One value (argparse's `None`).
    One,
    /// `?`
    Optional,
    /// `argparse.REMAINDER`
    Remainder,
    /// A subparser's name and what follows it (`argparse.PARSER`).
    Parser,
    /// No value (`store_true`, `help`).
    Zero,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Does {
    Help,
    Store,
    StoreInt,
    StoreTrue,
    /// `action="append"`: each value added to a list.
    Append,
    Sub,
}

#[derive(Clone, Copy, Debug)]
pub enum Default {
    Suppress,
    None,
    Text(&'static str),
    Int(i64),
    False,
    /// An empty list (`default=[]`).
    List,
}

pub struct Arg {
    pub strings: &'static [&'static str],
    pub dest: &'static str,
    pub nargs: Nargs,
    pub does: Does,
    pub required: bool,
    pub default: Default,
    /// `choices`: the values a positional may have (none: any).
    pub choices: &'static [&'static str],
}

pub struct Parser {
    pub prog: &'static str,
    pub help: &'static str,
    pub args: &'static [Arg],
    /// The subparsers, in the order they were added (the order of `choices`).
    pub subs: &'static [(&'static str, &'static Parser)],
}

pub const HELP: Arg = Arg {
    strings: &["-h", "--help"],
    dest: "help",
    nargs: Nargs::Zero,
    does: Does::Help,
    required: false,
    default: Default::Suppress,
    choices: &[],
};

pub const fn option(
    name: &'static [&'static str],
    dest: &'static str,
    does: Does,
    default: Default,
) -> Arg {
    Arg {
        strings: name,
        dest,
        nargs: if matches!(does, Does::StoreTrue) {
            Nargs::Zero
        } else {
            Nargs::One
        },
        does,
        required: false,
        default,
        choices: &[],
    }
}

pub const fn positional(dest: &'static str, nargs: Nargs, default: Default) -> Arg {
    Arg {
        strings: &[],
        dest,
        nargs,
        does: Does::Store,
        required: matches!(nargs, Nargs::One | Nargs::Parser),
        default,
        choices: &[],
    }
}

/// A parser's usage block: its help up to the first blank line.
fn usage(parser: &Parser) -> &'static str {
    let end = parser
        .help
        .find("\n\n")
        .map_or(parser.help.len(), |at| at + 1);
    &parser.help[..end]
}

fn error(parser: &Parser, message: &str) -> Parsed {
    Parsed::Exit {
        code: 2,
        stdout: String::new(),
        stderr: format!("{}{}: error: {message}\n", usage(parser), parser.prog),
    }
}

pub fn parse_args(parser: &'static Parser, words: &[OsString]) -> Parsed {
    let mut texts = Vec::with_capacity(words.len());
    for word in words {
        match word.to_str() {
            Some(text) => texts.push(text.to_string()),
            None => {
                return error(
                    parser,
                    &format!(
                        "an argument is not Unicode: {}",
                        python_repr(&word.to_string_lossy())
                    ),
                );
            }
        }
    }
    match parse_known(parser, &texts) {
        Err(exit) => exit,
        Ok((_, extras)) if !extras.is_empty() => error(
            parser,
            &format!("unrecognized arguments: {}", extras.join(" ")),
        ),
        Ok((namespace, _)) => Parsed::Namespace(namespace),
    }
}

/// One way a word that begins with `-` can be read: the argument it names (none: no
/// argument of this parser's), the option string, and what was written against it.
#[derive(Clone, Debug)]
struct Tuple {
    arg: Option<usize>,
    string: String,
    sep: Option<String>,
    explicit: Option<String>,
}

fn find_string(parser: &Parser, string: &str) -> Option<usize> {
    parser
        .args
        .iter()
        .position(|arg| arg.strings.contains(&string))
}

/// Every option string, in the order they were registered.
fn option_strings(parser: &Parser) -> impl Iterator<Item = (&'static str, usize)> + '_ {
    parser
        .args
        .iter()
        .enumerate()
        .flat_map(|(at, arg)| arg.strings.iter().map(move |string| (*string, at)))
}

/// argparse's `_parse_optional`.
fn parse_optional(parser: &Parser, word: &str) -> Option<Vec<Tuple>> {
    if !word.starts_with('-') {
        return None;
    }
    if let Some(arg) = find_string(parser, word) {
        return Some(vec![Tuple {
            arg: Some(arg),
            string: word.to_string(),
            sep: None,
            explicit: None,
        }]);
    }
    if word.chars().count() == 1 {
        return None;
    }
    if let Some((name, value)) = word.split_once('=')
        && let Some(arg) = find_string(parser, name)
    {
        return Some(vec![Tuple {
            arg: Some(arg),
            string: name.to_string(),
            sep: Some("=".to_string()),
            explicit: Some(value.to_string()),
        }]);
    }
    let tuples = option_tuples(parser, word);
    if !tuples.is_empty() {
        return Some(tuples);
    }
    // `_negative_number_matcher`: `-\.?\d` (this parser has no option like a number).
    let mut after = word.chars().skip(1);
    let number = match after.next() {
        Some('.') => after.next().is_some_and(unicode::is_digit),
        Some(c) => unicode::is_digit(c),
        None => false,
    };
    if number || word.contains(' ') {
        return None;
    }
    Some(vec![Tuple {
        arg: None,
        string: word.to_string(),
        sep: None,
        explicit: None,
    }])
}

/// argparse's `_get_option_tuples` (abbreviations allowed).
fn option_tuples(parser: &Parser, word: &str) -> Vec<Tuple> {
    let mut found = Vec::new();
    let (prefix, sep, explicit) = match word.split_once('=') {
        Some((name, value)) => (name, Some("=".to_string()), Some(value.to_string())),
        None => (word, None, None),
    };
    if word[1..].starts_with('-') {
        for (string, arg) in option_strings(parser) {
            if string.starts_with(prefix) {
                found.push(Tuple {
                    arg: Some(arg),
                    string: string.to_string(),
                    sep: sep.clone(),
                    explicit: explicit.clone(),
                });
            }
        }
    } else {
        let cut = word.char_indices().nth(2).map_or(word.len(), |(at, _)| at);
        let (short, rest) = word.split_at(cut);
        for (string, arg) in option_strings(parser) {
            if string == short {
                found.push(Tuple {
                    arg: Some(arg),
                    string: string.to_string(),
                    sep: Some(String::new()),
                    explicit: Some(rest.to_string()),
                });
            } else if string.starts_with(prefix) {
                found.push(Tuple {
                    arg: Some(arg),
                    string: string.to_string(),
                    sep: sep.clone(),
                    explicit: explicit.clone(),
                });
            }
        }
    }
    found
}

/// The pattern `_get_nargs_pattern` gives an argument, as a sequence of parts.
#[derive(Clone, Copy)]
enum Part {
    /// One of these classes, between `min` and `max` times, greedily.
    Class {
        of: &'static [u8],
        min: usize,
        max: usize,
    },
}

const ANY: usize = usize::MAX;

/// argparse's `_get_nargs_pattern`, as a group of parts.
fn pattern(arg: &Arg) -> Vec<Part> {
    let option = !arg.strings.is_empty();
    let class = |of: &'static [u8], min: usize, max: usize| Part::Class { of, min, max };
    match (arg.nargs, option) {
        (Nargs::One, true) => vec![class(b"A", 1, 1)],
        (Nargs::One, false) => vec![class(b"-", 0, ANY), class(b"A", 1, 1), class(b"-", 0, ANY)],
        (Nargs::Optional, true) => vec![class(b"A", 0, 1)],
        (Nargs::Optional, false) => {
            vec![class(b"-", 0, ANY), class(b"A", 0, 1), class(b"-", 0, ANY)]
        }
        (Nargs::Remainder, true) => vec![class(b"AO", 0, ANY)],
        (Nargs::Remainder, false) => vec![class(b"AO-", 0, ANY)],
        (Nargs::Parser, true) => vec![class(b"A", 1, 1), class(b"AO", 0, ANY)],
        (Nargs::Parser, false) => {
            vec![
                class(b"-", 0, ANY),
                class(b"A", 1, 1),
                class(b"-AO", 0, ANY),
            ]
        }
        (Nargs::Zero, true) => vec![],
        (Nargs::Zero, false) => vec![class(b"-", 0, ANY)],
    }
}

/// Python's `re.match` of a concatenation of groups against `text`: anchored at the
/// start, not at the end, greedy, backtracking in the order the regular expression engine
/// does. The length of each group, or `None` when nothing matches.
fn match_groups(groups: &[Vec<Part>], text: &[u8]) -> Option<Vec<usize>> {
    let flat: Vec<(usize, Part)> = groups
        .iter()
        .enumerate()
        .flat_map(|(group, parts)| parts.iter().map(move |part| (group, *part)))
        .collect();
    let mut lengths = vec![0; groups.len()];
    fn go(flat: &[(usize, Part)], text: &[u8], at: usize, lengths: &mut [usize]) -> bool {
        let Some(((group, Part::Class { of, min, max }), rest)) = flat.split_first() else {
            return true;
        };
        let mut most = 0;
        while most < *max && at + most < text.len() && of.contains(&text[at + most]) {
            most += 1;
        }
        let mut count = most;
        loop {
            if count < *min {
                return false;
            }
            lengths[*group] += count;
            if go(rest, text, at + count, lengths) {
                return true;
            }
            lengths[*group] -= count;
            if count == 0 {
                return false;
            }
            count -= 1;
        }
    }
    go(&flat, text, 0, &mut lengths).then_some(lengths)
}

/// What stops parsing: help, or an error with the parser that reports it.
enum Stop {
    Exit(Parsed),
}

struct Run<'p> {
    parser: &'p Parser,
    words: Vec<String>,
    classes: Vec<u8>,
    tuples: Vec<Option<Vec<Tuple>>>,
    namespace: Namespace,
    seen: Vec<bool>,
    extras: Vec<String>,
    /// The positionals not yet taken, by index into `parser.args`.
    positionals: Vec<usize>,
}

fn arg_name(arg: &Arg) -> String {
    if arg.strings.is_empty() {
        arg.dest.to_string()
    } else {
        arg.strings.join("/")
    }
}

/// argparse's `parse_known_args` for one parser.
fn parse_known(
    parser: &'static Parser,
    words: &[String],
) -> Result<(Namespace, Vec<String>), Parsed> {
    let mut namespace = Namespace::default();
    for arg in parser.args {
        let value = match arg.default {
            Default::Suppress => continue,
            Default::None => Value::None,
            Default::Text(text) => Value::Text(text.to_string()),
            Default::Int(n) => Value::Int(n.to_string()),
            Default::False => Value::Bool(false),
            Default::List => Value::List(Vec::new()),
        };
        if !namespace.has(arg.dest) {
            namespace.set(arg.dest, value);
        }
    }
    let mut classes = Vec::with_capacity(words.len());
    let mut tuples = Vec::with_capacity(words.len());
    let mut ended = false;
    for word in words {
        if ended {
            classes.push(b'A');
            tuples.push(None);
        } else if word == "--" {
            ended = true;
            classes.push(b'-');
            tuples.push(None);
        } else {
            let found = parse_optional(parser, word);
            classes.push(if found.is_some() { b'O' } else { b'A' });
            tuples.push(found);
        }
    }
    let positionals = parser
        .args
        .iter()
        .enumerate()
        .filter(|(_, arg)| arg.strings.is_empty())
        .map(|(at, _)| at)
        .collect();
    let mut run = Run {
        parser,
        words: words.to_vec(),
        classes,
        tuples,
        namespace,
        seen: vec![false; parser.args.len()],
        extras: Vec::new(),
        positionals,
    };
    match run.consume() {
        Ok(()) => {}
        Err(Stop::Exit(exit)) => return Err(exit),
    }
    let missing: Vec<String> = parser
        .args
        .iter()
        .zip(&run.seen)
        .filter(|(arg, seen)| arg.required && !**seen)
        .map(|(arg, _)| arg_name(arg))
        .collect();
    if !missing.is_empty() {
        return Err(error(
            parser,
            &format!(
                "the following arguments are required: {}",
                missing.join(", ")
            ),
        ));
    }
    Ok((run.namespace, run.extras))
}

impl Run<'_> {
    fn fail(&self, arg: Option<usize>, message: &str) -> Stop {
        let text = match arg {
            Some(at) => format!("argument {}: {message}", arg_name(&self.parser.args[at])),
            None => message.to_string(),
        };
        Stop::Exit(error(self.parser, &text))
    }

    fn consume(&mut self) -> Result<(), Stop> {
        let last = self.classes.iter().rposition(|class| *class == b'O');
        let mut start = 0;
        while let Some(last) = last
            && start <= last
        {
            let mut next = start;
            while next <= last && self.classes[next] != b'O' {
                next += 1;
            }
            if start != next {
                let end = self.consume_positionals(start)?;
                if end > start {
                    start = end;
                    continue;
                }
                start = end;
            }
            if self.classes.get(start) != Some(&b'O') {
                for at in start..next {
                    self.extras.push(self.words[at].clone());
                }
                start = next;
            }
            start = self.consume_optional(start)?;
        }
        let stop = self.consume_positionals(start)?;
        for at in stop..self.words.len() {
            self.extras.push(self.words[at].clone());
        }
        Ok(())
    }

    /// argparse's `consume_optional`.
    fn consume_optional(&mut self, start: usize) -> Result<usize, Stop> {
        let tuples = self.tuples[start].clone().expect("an option");
        if tuples.len() > 1 {
            let matches: Vec<&str> = tuples.iter().map(|t| t.string.as_str()).collect();
            return Err(self.fail(
                None,
                &format!(
                    "ambiguous option: {} could match {}",
                    self.words[start],
                    matches.join(", ")
                ),
            ));
        }
        let Tuple {
            arg,
            mut string,
            mut sep,
            mut explicit,
        } = tuples[0].clone();
        let mut arg = arg;
        let mut taken: Vec<(usize, Vec<String>)> = Vec::new();
        let stop;
        loop {
            let Some(at) = arg else {
                self.extras.push(self.words[start].clone());
                return Ok(start + 1);
            };
            if let Some(value) = explicit.clone() {
                let count = self.match_argument(at, b"A")?;
                let second = string.chars().nth(1);
                if count == 0 && second != Some('-') && !value.is_empty() {
                    if sep.as_deref().is_some_and(|s| !s.is_empty()) || value.starts_with('-') {
                        return Err(self.fail(
                            Some(at),
                            &format!("ignored explicit argument {}", python_repr(&value)),
                        ));
                    }
                    taken.push((at, Vec::new()));
                    let first = value.chars().next().unwrap();
                    string = format!("-{first}");
                    if let Some(next) = find_string(self.parser, &string) {
                        arg = Some(next);
                        let rest = &value[first.len_utf8()..];
                        if rest.is_empty() {
                            sep = None;
                            explicit = None;
                        } else if let Some(after) = rest.strip_prefix('=') {
                            sep = Some("=".to_string());
                            explicit = Some(after.to_string());
                        } else {
                            sep = Some(String::new());
                            explicit = Some(rest.to_string());
                        }
                    } else {
                        self.extras.push(format!("-{value}"));
                        stop = start + 1;
                        break;
                    }
                } else if count == 1 {
                    taken.push((at, vec![value]));
                    stop = start + 1;
                    break;
                } else {
                    return Err(self.fail(
                        Some(at),
                        &format!("ignored explicit argument {}", python_repr(&value)),
                    ));
                }
            } else {
                let from = start + 1;
                let rest: Vec<u8> = self.classes[from..].to_vec();
                let count = self.match_argument(at, &rest)?;
                taken.push((at, self.words[from..from + count].to_vec()));
                stop = from + count;
                break;
            }
        }
        for (at, values) in taken {
            self.take(at, values)?;
        }
        Ok(stop)
    }

    /// argparse's `_match_argument`.
    fn match_argument(&self, at: usize, classes: &[u8]) -> Result<usize, Stop> {
        let arg = &self.parser.args[at];
        match match_groups(&[pattern(arg)], classes) {
            Some(lengths) => Ok(lengths[0]),
            None => {
                let message = match arg.nargs {
                    Nargs::Optional => "expected at most one argument",
                    _ => "expected one argument",
                };
                Err(self.fail(Some(at), message))
            }
        }
    }

    /// argparse's `consume_positionals`.
    fn consume_positionals(&mut self, mut start: usize) -> Result<usize, Stop> {
        let rest = &self.classes[start..];
        let mut counts = Vec::new();
        for size in (1..=self.positionals.len()).rev() {
            let groups: Vec<Vec<Part>> = self.positionals[..size]
                .iter()
                .map(|at| pattern(&self.parser.args[*at]))
                .collect();
            if let Some(lengths) = match_groups(&groups, rest) {
                let end: usize = lengths.iter().sum();
                counts = lengths;
                if end < rest.len() && rest[end] == b'O' {
                    while counts.last() == Some(&0) {
                        counts.pop();
                    }
                }
                break;
            }
        }
        let taking: Vec<usize> = self.positionals[..counts.len()].to_vec();
        for (at, count) in taking.iter().zip(&counts) {
            let mut values: Vec<String> = self.words[start..start + count].to_vec();
            let nargs = self.parser.args[*at].nargs;
            if nargs == Nargs::Parser {
                if self.classes.get(start) == Some(&b'-') {
                    values.remove(0);
                }
            } else if nargs != Nargs::Remainder
                && self.classes[start..start + count].contains(&b'-')
                && let Some(dash) = values.iter().position(|word| word == "--")
            {
                values.remove(dash);
            }
            start += count;
            self.take(*at, values)?;
        }
        self.positionals.drain(..counts.len());
        Ok(start)
    }

    /// argparse's `take_action` and the action itself.
    fn take(&mut self, at: usize, values: Vec<String>) -> Result<(), Stop> {
        self.seen[at] = true;
        let arg = &self.parser.args[at];
        match arg.does {
            Does::Help => Err(Stop::Exit(Parsed::Exit {
                code: 0,
                stdout: self.parser.help.to_string(),
                stderr: String::new(),
            })),
            Does::StoreTrue => {
                self.namespace.set(arg.dest, Value::Bool(true));
                Ok(())
            }
            Does::StoreInt => {
                let word = &values[0];
                match python_int(word) {
                    Some(n) => {
                        self.namespace.set(arg.dest, Value::Int(n));
                        Ok(())
                    }
                    None => Err(self.fail(
                        Some(at),
                        &format!("invalid int value: {}", python_repr(word)),
                    )),
                }
            }
            Does::Append => {
                let mut items = match self.namespace.get(arg.dest) {
                    Value::List(items) => items.clone(),
                    _ => Vec::new(),
                };
                items.push(values[0].clone());
                self.namespace.set(arg.dest, Value::List(items));
                Ok(())
            }
            Does::Store => {
                // argparse's `_check_value`, for a value that must be one of `choices`.
                if !arg.choices.is_empty()
                    && let Some(value) = values.first()
                    && !arg.choices.contains(&value.as_str())
                {
                    let choices: Vec<String> = arg.choices.iter().map(|c| python_repr(c)).collect();
                    return Err(self.fail(
                        Some(at),
                        &format!(
                            "invalid choice: {} (choose from {})",
                            python_repr(value),
                            choices.join(", ")
                        ),
                    ));
                }
                let value = match arg.nargs {
                    Nargs::Remainder => Value::List(values),
                    Nargs::Optional if values.is_empty() => match arg.default {
                        Default::Text(text) => Value::Text(text.to_string()),
                        _ => Value::None,
                    },
                    _ => Value::Text(values[0].clone()),
                };
                self.namespace.set(arg.dest, value);
                Ok(())
            }
            Does::Sub => {
                let name = values[0].clone();
                let Some((_, sub)) = self.parser.subs.iter().find(|(n, _)| *n == name) else {
                    let choices: Vec<String> = self
                        .parser
                        .subs
                        .iter()
                        .map(|(n, _)| python_repr(n))
                        .collect();
                    return Err(self.fail(
                        Some(at),
                        &format!(
                            "invalid choice: {} (choose from {})",
                            python_repr(&name),
                            choices.join(", ")
                        ),
                    ));
                };
                self.namespace.set(arg.dest, Value::Text(name));
                let (inner, extras) = parse_known(sub, &values[1..]).map_err(Stop::Exit)?;
                for (dest, value) in inner.0 {
                    self.namespace.set(dest, value);
                }
                self.extras.extend(extras);
                Ok(())
            }
        }
    }
}

/// What Python's `str.isspace` says is white space (and so `int` strips).
fn python_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// The value of a decimal digit of any script (`\d`), as `int` reads it.
fn digit_value(c: char) -> Option<u32> {
    if c.is_ascii_digit() {
        return c.to_digit(10);
    }
    let code = c as u32;
    unicode::DIGITS
        .iter()
        .find(|(from, to)| (*from..=*to).contains(&code))
        .map(|(from, _)| (code - from) % 10)
}

/// Python's `int(text)`, for text: white space around it, a sign, decimal digits of any
/// script with single `_` between them. The number in plain decimal, or `None`.
pub fn python_int(text: &str) -> Option<String> {
    let text = text.trim_matches(python_space);
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut plain = String::new();
    for c in digits.chars() {
        if c == '_' {
            continue;
        }
        plain.push(char::from_digit(digit_value(c)?, 10)?);
    }
    let plain = plain.trim_start_matches('0');
    Some(match (plain.is_empty(), negative) {
        (true, _) => "0".to_string(),
        (false, true) => format!("-{plain}"),
        (false, false) => plain.to_string(),
    })
}
