//! The command lines of `ws backup` and `ws debug`, read as the Python's parsers read them
//! (argparse, Python 3.14, `core::argparse`): every command line has an answer, the
//! values, the help, or the usage error in argparse's words. Held to the Python's answer
//! for 11,080 command lines (`tests/fixtures/phase2/tools_args.json`, written by the
//! Python, never by this). `ws services` has no parser: only its first word is looked at
//! (`services.rs`).

use std::ffi::OsString;

use crate::core::argparse::{
    Arg, Default, Does, HELP, Nargs, Parser, option, parse_args, positional,
};
pub use crate::core::argparse::{Namespace, Parsed, Value};

const BACKUP_HELP: &str = "usage: ws backup [-h] {config,init,run,snapshots,ls,restore,check,verify} ...\n\nConfigured restic backups, snapshot browsing and restore checks.\n\npositional arguments:\n  {config,init,run,snapshots,ls,restore,check,verify}\n    config              create/open this host's backup preferences\n    init                initialize the explicitly configured repository\n    run                 back up the configured paths\n    snapshots           browse snapshots\n    ls                  browse paths in a snapshot\n    restore             restore into a new or empty directory\n    check               check repository integrity\n    verify              restore a snapshot into temporary storage and verify\n                        its contents\n\noptions:\n  -h, --help            show this help message and exit\n";
const BACKUP_CONFIG_HELP: &str =
    "usage: ws backup config [-h]\n\noptions:\n  -h, --help  show this help message and exit\n";
const BACKUP_INIT_HELP: &str =
    "usage: ws backup init [-h]\n\noptions:\n  -h, --help  show this help message and exit\n";
const BACKUP_RUN_HELP: &str = "usage: ws backup run [-h] [--dry-run]\n\noptions:\n  -h, --help  show this help message and exit\n  --dry-run\n";
const BACKUP_SNAPSHOTS_HELP: &str = "usage: ws backup snapshots [-h] [--json]\n\noptions:\n  -h, --help  show this help message and exit\n  --json\n";
const BACKUP_LS_HELP: &str = "usage: ws backup ls [-h] [snapshot]\n\npositional arguments:\n  snapshot\n\noptions:\n  -h, --help  show this help message and exit\n";
const BACKUP_RESTORE_HELP: &str = "usage: ws backup restore [-h] --target TARGET [--include INCLUDE] snapshot\n\npositional arguments:\n  snapshot\n\noptions:\n  -h, --help         show this help message and exit\n  --target TARGET\n  --include INCLUDE\n";
const BACKUP_CHECK_HELP: &str = "usage: ws backup check [-h] [--read-data]\n\noptions:\n  -h, --help   show this help message and exit\n  --read-data\n";
const BACKUP_VERIFY_HELP: &str = "usage: ws backup verify [-h] [--include INCLUDE] [snapshot]\n\npositional arguments:\n  snapshot\n\noptions:\n  -h, --help         show this help message and exit\n  --include INCLUDE  restrict the restore drill to selected paths\n";
const DEBUG_HELP: &str = "usage: ws debug [-h] {check,record,replay} ...\n\nLinux rr record/replay debugging. rr owns its trace store.\n\npositional arguments:\n  {check,record,replay}\n  args\n\noptions:\n  -h, --help            show this help message and exit\n";

static BACKUP_CONFIG: Parser = Parser {
    prog: "ws backup config",
    help: BACKUP_CONFIG_HELP,
    args: &[HELP],
    subs: &[],
};

static BACKUP_INIT: Parser = Parser {
    prog: "ws backup init",
    help: BACKUP_INIT_HELP,
    args: &[HELP],
    subs: &[],
};

static BACKUP_RUN: Parser = Parser {
    prog: "ws backup run",
    help: BACKUP_RUN_HELP,
    args: &[
        HELP,
        option(&["--dry-run"], "dry_run", Does::StoreTrue, Default::False),
    ],
    subs: &[],
};

static BACKUP_SNAPSHOTS: Parser = Parser {
    prog: "ws backup snapshots",
    help: BACKUP_SNAPSHOTS_HELP,
    args: &[
        HELP,
        option(&["--json"], "json", Does::StoreTrue, Default::False),
    ],
    subs: &[],
};

static BACKUP_LS: Parser = Parser {
    prog: "ws backup ls",
    help: BACKUP_LS_HELP,
    args: &[
        HELP,
        positional("snapshot", Nargs::Optional, Default::Text("latest")),
    ],
    subs: &[],
};

static BACKUP_RESTORE: Parser = Parser {
    prog: "ws backup restore",
    help: BACKUP_RESTORE_HELP,
    args: &[
        HELP,
        positional("snapshot", Nargs::One, Default::None),
        Arg {
            required: true,
            ..option(&["--target"], "target", Does::Store, Default::None)
        },
        option(&["--include"], "include", Does::Append, Default::List),
    ],
    subs: &[],
};

static BACKUP_CHECK: Parser = Parser {
    prog: "ws backup check",
    help: BACKUP_CHECK_HELP,
    args: &[
        HELP,
        option(
            &["--read-data"],
            "read_data",
            Does::StoreTrue,
            Default::False,
        ),
    ],
    subs: &[],
};

static BACKUP_VERIFY: Parser = Parser {
    prog: "ws backup verify",
    help: BACKUP_VERIFY_HELP,
    args: &[
        HELP,
        positional("snapshot", Nargs::Optional, Default::Text("latest")),
        option(&["--include"], "include", Does::Append, Default::List),
    ],
    subs: &[],
};

static BACKUP: Parser = Parser {
    prog: "ws backup",
    help: BACKUP_HELP,
    args: &[
        HELP,
        Arg {
            does: Does::Sub,
            required: true,
            ..positional("action", Nargs::Parser, Default::None)
        },
    ],
    subs: &[
        ("config", &BACKUP_CONFIG),
        ("init", &BACKUP_INIT),
        ("run", &BACKUP_RUN),
        ("snapshots", &BACKUP_SNAPSHOTS),
        ("ls", &BACKUP_LS),
        ("restore", &BACKUP_RESTORE),
        ("check", &BACKUP_CHECK),
        ("verify", &BACKUP_VERIFY),
    ],
};

static DEBUG: Parser = Parser {
    prog: "ws debug",
    help: DEBUG_HELP,
    args: &[
        HELP,
        Arg {
            choices: &["check", "record", "replay"],
            ..positional("action", Nargs::One, Default::None)
        },
        Arg {
            required: false,
            ..positional("args", Nargs::Remainder, Default::None)
        },
    ],
    subs: &[],
};

/// `ws backup <words>` as the Python's parser reads them.
pub fn backup(words: &[OsString]) -> Parsed {
    parse_args(&BACKUP, words)
}

/// `ws debug <words>` as the Python's parser reads them.
pub fn debug(words: &[OsString]) -> Parsed {
    parse_args(&DEBUG, words)
}
