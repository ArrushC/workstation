//! The command lines of `ws runs` and `ws bench`, read as the Python's parsers read them
//! (argparse, Python 3.14): every command line has an answer, the values, the help, or the
//! usage error in argparse's words.
//!
//! This is argparse's own procedure (`_parse_known_args`, `_parse_optional`,
//! `_get_option_tuples`, `_match_argument`, `_match_arguments_partial`,
//! `_get_values`, the subparsers action), for these two parsers and their nine
//! subparsers, step for step: the words are classed (an option, a positional, the `--`
//! that ends the options), options and positionals are taken in the order argparse takes
//! them, a subparser reads what follows its name and hands back what it does not know,
//! and the first error argparse would meet is the one reported. Held to the Python's
//! answer for 17,541 command lines and to its words for each
//! (`tests/fixtures/phase2/records_args.json`, written by the Python, never by this).
//!
//! The texts are the pinned Python's at 80 columns, uncoloured: fixed, not wrapped to the
//! terminal (as `ws open`'s, decided for 2.4b).
//!
//! One answer is this program's own (the owner's decision N.1): a word that is not
//! Unicode is a usage error before anything else (the Python carried such a word on).

use std::ffi::OsString;

use crate::workspace::args::python_repr;
use crate::workspace::unicode;

const RUNS_HELP: &str = "usage: ws runs [-h] {start,list,search,show,rerun} ...\n\nOpt-in command logs with exit status, duration and Git revision.\n\npositional arguments:\n  {start,list,search,show,rerun}\n    start               capture a command, e.g. ws runs start -- mise run test\n    list                list or search previous runs\n    search              search saved output for literal text\n\noptions:\n  -h, --help            show this help message and exit\n";
const RUNS_START_HELP: &str = "usage: ws runs start [-h] [--label LABEL] ...\n\npositional arguments:\n  command\n\noptions:\n  -h, --help     show this help message and exit\n  --label LABEL\n";
const RUNS_LIST_HELP: &str = "usage: ws runs list [-h] [--json] [--failed] [query]\n\npositional arguments:\n  query\n\noptions:\n  -h, --help  show this help message and exit\n  --json\n  --failed\n";
const RUNS_SEARCH_HELP: &str = "usage: ws runs search [-h] [--id ID] text\n\npositional arguments:\n  text\n\noptions:\n  -h, --help  show this help message and exit\n  --id ID     limit search to a record id, unique prefix or latest\n";
const RUNS_SHOW_HELP: &str = "usage: ws runs show [-h] id\n\npositional arguments:\n  id          record id, unique prefix, or latest\n\noptions:\n  -h, --help  show this help message and exit\n";
const RUNS_RERUN_HELP: &str = "usage: ws runs rerun [-h] id\n\npositional arguments:\n  id          record id, unique prefix, or latest\n\noptions:\n  -h, --help  show this help message and exit\n";
const BENCH_HELP: &str = "usage: ws bench [-h] {run,list,compare} ...\n\nKeep hyperfine measurements with Git and machine metadata.\n\npositional arguments:\n  {run,list,compare}\n    run               benchmark a quoted shell command, e.g. ws bench run\n                      'mise run build'\n\noptions:\n  -h, --help          show this help message and exit\n";
const BENCH_RUN_HELP: &str = "usage: ws bench run [-h] [--label LABEL] [--runs RUNS] [--warmup WARMUP]\n                    command\n\npositional arguments:\n  command\n\noptions:\n  -h, --help       show this help message and exit\n  --label LABEL\n  --runs RUNS\n  --warmup WARMUP\n";
const BENCH_LIST_HELP: &str = "usage: ws bench list [-h] [--json]\n\noptions:\n  -h, --help  show this help message and exit\n  --json\n";
const BENCH_COMPARE_HELP: &str = "usage: ws bench compare [-h] [--allow-mismatch] baseline [candidate]\n\npositional arguments:\n  baseline\n  candidate\n\noptions:\n  -h, --help        show this help message and exit\n  --allow-mismatch  compare different hosts, directories or commands\n";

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
enum Nargs {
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
enum Does {
    Help,
    Store,
    StoreInt,
    StoreTrue,
    Sub,
}

#[derive(Clone, Copy, Debug)]
enum Default {
    Suppress,
    None,
    Text(&'static str),
    Int(i64),
    False,
}

struct Arg {
    strings: &'static [&'static str],
    dest: &'static str,
    nargs: Nargs,
    does: Does,
    required: bool,
    default: Default,
}

struct Parser {
    prog: &'static str,
    help: &'static str,
    args: &'static [Arg],
    /// The subparsers, in the order they were added (the order of `choices`).
    subs: &'static [(&'static str, &'static Parser)],
}

const HELP: Arg = Arg {
    strings: &["-h", "--help"],
    dest: "help",
    nargs: Nargs::Zero,
    does: Does::Help,
    required: false,
    default: Default::Suppress,
};

const fn option(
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
    }
}

const fn positional(dest: &'static str, nargs: Nargs, default: Default) -> Arg {
    Arg {
        strings: &[],
        dest,
        nargs,
        does: Does::Store,
        required: matches!(nargs, Nargs::One | Nargs::Parser),
        default,
    }
}

static RUNS_START: Parser = Parser {
    prog: "ws runs start",
    help: RUNS_START_HELP,
    args: &[
        HELP,
        option(&["--label"], "label", Does::Store, Default::Text("")),
        Arg {
            required: false,
            ..positional("command", Nargs::Remainder, Default::None)
        },
    ],
    subs: &[],
};

static RUNS_LIST: Parser = Parser {
    prog: "ws runs list",
    help: RUNS_LIST_HELP,
    args: &[
        HELP,
        positional("query", Nargs::Optional, Default::Text("")),
        option(&["--json"], "json", Does::StoreTrue, Default::False),
        option(&["--failed"], "failed", Does::StoreTrue, Default::False),
    ],
    subs: &[],
};

static RUNS_SEARCH: Parser = Parser {
    prog: "ws runs search",
    help: RUNS_SEARCH_HELP,
    args: &[
        HELP,
        positional("text", Nargs::One, Default::None),
        option(&["--id"], "id", Does::Store, Default::None),
    ],
    subs: &[],
};

static RUNS_SHOW: Parser = Parser {
    prog: "ws runs show",
    help: RUNS_SHOW_HELP,
    args: &[HELP, positional("id", Nargs::One, Default::None)],
    subs: &[],
};

static RUNS_RERUN: Parser = Parser {
    prog: "ws runs rerun",
    help: RUNS_RERUN_HELP,
    args: &[HELP, positional("id", Nargs::One, Default::None)],
    subs: &[],
};

static RUNS: Parser = Parser {
    prog: "ws runs",
    help: RUNS_HELP,
    args: &[
        HELP,
        Arg {
            does: Does::Sub,
            required: false,
            ..positional("action", Nargs::Parser, Default::None)
        },
    ],
    subs: &[
        ("start", &RUNS_START),
        ("list", &RUNS_LIST),
        ("search", &RUNS_SEARCH),
        ("show", &RUNS_SHOW),
        ("rerun", &RUNS_RERUN),
    ],
};

static BENCH_RUN: Parser = Parser {
    prog: "ws bench run",
    help: BENCH_RUN_HELP,
    args: &[
        HELP,
        positional("command", Nargs::One, Default::None),
        option(&["--label"], "label", Does::Store, Default::Text("")),
        option(&["--runs"], "runs", Does::StoreInt, Default::Int(10)),
        option(&["--warmup"], "warmup", Does::StoreInt, Default::Int(1)),
    ],
    subs: &[],
};

static BENCH_LIST: Parser = Parser {
    prog: "ws bench list",
    help: BENCH_LIST_HELP,
    args: &[
        HELP,
        option(&["--json"], "json", Does::StoreTrue, Default::False),
    ],
    subs: &[],
};

static BENCH_COMPARE: Parser = Parser {
    prog: "ws bench compare",
    help: BENCH_COMPARE_HELP,
    args: &[
        HELP,
        positional("baseline", Nargs::One, Default::None),
        positional("candidate", Nargs::Optional, Default::Text("latest")),
        option(
            &["--allow-mismatch"],
            "allow_mismatch",
            Does::StoreTrue,
            Default::False,
        ),
    ],
    subs: &[],
};

static BENCH: Parser = Parser {
    prog: "ws bench",
    help: BENCH_HELP,
    args: &[
        HELP,
        Arg {
            does: Does::Sub,
            required: true,
            ..positional("action", Nargs::Parser, Default::None)
        },
    ],
    subs: &[
        ("run", &BENCH_RUN),
        ("list", &BENCH_LIST),
        ("compare", &BENCH_COMPARE),
    ],
};

/// `ws runs <words>` as the Python's parser reads them.
pub fn runs(words: &[OsString]) -> Parsed {
    parse_args(&RUNS, words)
}

/// `ws bench <words>` as the Python's parser reads them.
pub fn bench(words: &[OsString]) -> Parsed {
    parse_args(&BENCH, words)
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

fn parse_args(parser: &'static Parser, words: &[OsString]) -> Parsed {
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
            Does::Store => {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &[&str]) -> Vec<OsString> {
        text.iter().map(OsString::from).collect()
    }

    #[test]
    fn whole_numbers_are_read_as_python_reads_them() {
        for (text, number) in [
            ("3", Some("3")),
            (" 7 ", Some("7")),
            ("1_0", Some("10")),
            ("+2", Some("2")),
            ("-1", Some("-1")),
            ("007", Some("7")),
            ("-0", Some("0")),
            ("\u{663}", Some("3")),
            ("\u{1d7d8}", Some("0")),
            ("1__0", None),
            ("_1", None),
            ("1_", None),
            ("1.5", None),
            ("0x10", None),
            ("", None),
            ("x", None),
            ("--1", None),
        ] {
            assert_eq!(python_int(text).as_deref(), number, "{text:?}");
        }
    }

    #[test]
    fn the_plain_forms() {
        let Parsed::Namespace(ns) = runs(&words(&["start", "--label", "x", "--", "job"])) else {
            panic!()
        };
        assert_eq!(ns.text("action"), Some("start"));
        assert_eq!(ns.text("label"), Some("x"));
        assert_eq!(
            ns.get("command"),
            &Value::List(vec!["--".into(), "job".into()])
        );
        let Parsed::Exit { code, stderr, .. } = runs(&words(&["--json", "list"])) else {
            panic!()
        };
        assert_eq!(code, 2);
        assert!(
            stderr.ends_with("ws runs: error: unrecognized arguments: --json\n"),
            "{stderr}"
        );
        let Parsed::Exit { code, stderr, .. } = bench(&[]) else {
            panic!()
        };
        assert_eq!(code, 2);
        assert!(
            stderr.ends_with("ws bench: error: the following arguments are required: action\n")
        );
    }
}
