//! `ws resume`'s command line, read as the Python's parser reads it (`resume.main`,
//! argparse, Python 3.14, `core::argparse`): every command line has an answer, the values,
//! the help, or the usage error in argparse's words. Held to the Python's answer for 1,476
//! command lines (`tests/fixtures/phase2/resume_args.json`, written by the Python, never by
//! this).
//!
//! One answer is this program's own (the owner's decisions N.1 and Q.6E): a word that is
//! not Unicode (a note with an invalid byte, say) is a usage error, status 2, before
//! anything is read or written. The Python carried such a note on, made the notes
//! directory and then stopped with a traceback.

use std::ffi::OsString;

use crate::core::argparse::{Default, Does, HELP, Nargs, Parser, option, parse_args, positional};
pub use crate::core::argparse::{Namespace, Parsed, Value};

/// The help, as the pinned Python prints it at 80 columns.
pub const HELP_TEXT: &str = "usage: ws resume [-h] [--list] [--json] [--note TEXT] [--cd] [--tab] [project]\n\nRecent projects, unfinished work, notes and failed runs.\n\npositional arguments:\n  project\n\noptions:\n  -h, --help   show this help message and exit\n  --list\n  --json\n  --note TEXT  leave a note for this directory or the named project (empty\n               clears it)\n  --cd\n  --tab\n";

static RESUME: Parser = Parser {
    prog: "ws resume",
    help: HELP_TEXT,
    args: &[
        HELP,
        positional("project", Nargs::Optional, Default::None),
        option(&["--list"], "list", Does::StoreTrue, Default::False),
        option(&["--json"], "json", Does::StoreTrue, Default::False),
        option(&["--note"], "note", Does::Store, Default::None),
        option(&["--cd"], "cd", Does::StoreTrue, Default::False),
        option(&["--tab"], "tab", Does::StoreTrue, Default::False),
    ],
    subs: &[],
};

/// `ws resume <words>` as the Python's parser reads them.
pub fn parse(words: &[OsString]) -> Parsed {
    parse_args(&RESUME, words)
}

/// What `ws resume` was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    /// The project word, as given (an empty word is no word, as the Python takes it).
    pub project: Option<String>,
    pub list: bool,
    pub json: bool,
    /// `--note TEXT`: the note to leave (empty is an empty note).
    pub note: Option<String>,
    pub cd: bool,
    pub tab: bool,
}

impl Resume {
    pub fn of(namespace: &Namespace) -> Resume {
        Resume {
            project: namespace.text("project").map(str::to_string),
            list: namespace.flag("list"),
            json: namespace.flag("json"),
            note: namespace.text("note").map(str::to_string),
            cd: namespace.flag("cd"),
            tab: namespace.flag("tab"),
        }
    }
}
