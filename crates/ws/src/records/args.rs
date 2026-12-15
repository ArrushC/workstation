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

use crate::core::argparse::{
    Arg, Default, Does, HELP, Nargs, Parser, option, parse_args, positional,
};
pub use crate::core::argparse::{Namespace, Parsed, Value, python_int};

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
