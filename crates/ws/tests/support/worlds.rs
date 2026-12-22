//! Two isolated worlds for comparing implementations of a `ws` command (phase 2 plan,
//! section 8).
//!
//! A case is a function that builds a scratch home, checkout, state and configuration. It
//! is called once for each side, into separate directories, and each implementation runs in
//! its own: they never share a file either could write, and are never run one after the
//! other on the same fixture.
//!
//! What a run yields, all of it compared: stdout, stderr, the exit status, every call made
//! to a stand-in program (argv, and the variables asked for), the shell hand-back file
//! (`WS_OUT`), and everything under the world afterwards: each file byte for byte, each
//! directory, each link's target, and anything else said for what it is and never read, with
//! Unix permission bits (`Content`).
//!
//! The checkout in each world holds a copy of what is left of the Python (`scripts/ws/ws.py`:
//! from stage 2.8a the notice, which hands every command to the pointer; its package `wslib`
//! is gone) and a fixture catalogue, so "the Python" is started explicitly and reads nothing
//! of the real checkout's catalogue. Stand-ins are the `wsfake` program, which runs on Linux
//! and Windows alike.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub mod provision;
mod shared;

pub const WS: &str = env!("CARGO_BIN_EXE_ws");
pub const FAKE: &str = env!("CARGO_BIN_EXE_wsfake");

/// What a side prints when it has no implementation of the command and hands it on: seen in
/// the Python's output, it means the comparison would not be of the Python at all. (From
/// stage 2.8a the notice says it, of every command, when there is no pointer to hand it to.)
pub const HANDED_ON: &str = "is the ws program's now";

/// The token a world's own path is replaced with. The one difference two correct runs in
/// two directories must have.
pub const ROOT: &str = "<ROOT>";

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// A Python 3.11+ to run the Python implementation with: `WS_TEST_PYTHON`, else `python3`,
/// else `python`. In CI its absence is a failure, never a skip.
pub fn python() -> Option<PathBuf> {
    let named = std::env::var_os("WS_TEST_PYTHON").map(PathBuf::from);
    let candidates = match named {
        Some(named) => vec![named],
        None => vec![PathBuf::from("python3"), PathBuf::from("python")],
    };
    let found = candidates.into_iter().find(|candidate| {
        Command::new(candidate)
            .args([
                "-c",
                "import sys; sys.exit(0 if sys.version_info >= (3, 11) else 1)",
            ])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    if found.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python 3.11+ to run the Python implementation: not skippable in CI"
        );
        eprintln!("skipped: no Python 3.11+ (set WS_TEST_PYTHON)");
    }
    // By its own full path: a world may be given a PATH with nothing of the machine's on
    // it (a case where a program must be nowhere), and the interpreter must still start.
    found.map(|python| {
        Command::new(&python)
            .args(["-c", "import sys; print(sys.executable)"])
            .output()
            .ok()
            .map(|out| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
            .filter(|path| path.is_absolute() && path.exists())
            .unwrap_or(python)
    })
}

pub struct World {
    pub root: PathBuf,
}

/// The settings of restic, process-compose, rr and pueue, by the prefixes of their names
/// (`RESTIC_REPOSITORY`, `PC_PORT_NUM`, `_RR_TRACE_DIR`, ...): never inherited by a world.
pub const INHERITED_TOOL_SETTINGS: &[&str] = &["RESTIC_", "PC_", "RR_", "_RR_", "PUEUE_"];

/// What `backup`, `services` and `debug` start, or could start: the programs a world must
/// hold stand-ins for or nothing (the editor is the one `EDITOR` names, besides these).
pub const TOOLS: &[&str] = &[
    "mise",
    "restic",
    "process-compose",
    "rr",
    "pueue",
    "hx",
    "nvim",
    "vim",
    "vi",
];

// (Until stage 2.6c `AT_A_TERMINAL` started the Python as if a person were at a terminal,
// answering its one question "is a person there?" (`core.interactive`) and then calling its
// own entry point. The Python asks nothing now: it hands every command to a binary, and the
// question and its helper went with the commands that asked it.)

/// Everything observed of one run.
#[derive(Debug, PartialEq, Eq)]
pub struct Seen {
    pub code: i32,
    pub out: String,
    pub err: String,
    /// Stand-in name to its call lines.
    pub calls: BTreeMap<String, String>,
    pub hand_back: String,
    /// Path under the world to (content, mode).
    pub state: BTreeMap<String, (Content, u32)>,
}

/// What is at a path under a world afterwards, kept exactly.
///
/// A file is its bytes, compared as bytes: nothing is decoded, and no line ending is
/// changed, so two files that differ in one byte (an invalid UTF-8 sequence, `\r\n` for
/// `\n`) differ here. The single change made to them is the one two correct runs in two
/// directories need: the world's own path, as a sequence of bytes, is replaced by `ROOT`
/// (a registry holds the paths of the projects it lists). A directory is itself an entry,
/// and a link is where it points. Anything else is said for what it is and never read
/// (`Special`): only an ordinary file is ever a `File` (`listed_as`).
#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    /// An ordinary file, by its own metadata (never a link, a junction or another reparse
    /// point, a pipe, a socket or a device), and its bytes.
    File(Vec<u8>),
    Directory,
    Link(String),
    /// Neither an ordinary file, a directory nor a link, by its own metadata: what it is (a
    /// named pipe, a socket, a device; on Windows a reparse point that std does not call a
    /// link). It is never opened or read, and a directory that is one is not entered. No
    /// frozen record holds one, so it differs from any.
    Special(String),
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Content::Directory => write!(f, "(directory)"),
            Content::Link(target) => write!(f, "(link to {target})"),
            Content::Special(what) => write!(f, "({what}, never read)"),
            // As text where it is text, so a difference can be read; as bytes where it is
            // not, so two different invalid sequences are not shown as the same thing.
            Content::File(bytes) => match std::str::from_utf8(bytes) {
                Ok(text) => write!(f, "{text:?}"),
                Err(_) => write!(f, "{} bytes, not UTF-8: {bytes:02x?}", bytes.len()),
            },
        }
    }
}

/// The workspace registry's lock file (stage 2.6d, 0.1.20), where a world's state directory
/// is: `ws` makes it, empty, with the first write of the registry, and never removes it.
pub const LOCK_FILE: &str = "state/workspaces.lock";

/// Whether an entry of what a run left is the one thing left out when that run is compared
/// with a record frozen before 0.1.20 (`open_reference`, `resume_reference`; the owner's
/// amended J11, plan 2.6d I): exactly `LOCK_FILE`, and only while it is an empty ordinary
/// file: `Content::File` with no bytes, which `World::list` gives only to an entry whose own
/// metadata says ordinary file (`listed_as`: never a link, a junction or any other reparse
/// point, a pipe, a socket or a device). A directory, a link, a special entry, a file with
/// anything in it, or an empty file at any other path is not left out, and differs from the
/// record as anything else would. `World::seen_of` is never filtered: every other test sees
/// the lock file as it is.
pub fn left_out_of_frozen_records(path: &str, content: &Content) -> bool {
    path == LOCK_FILE && matches!(content, Content::File(bytes) if bytes.is_empty())
}

/// Windows' `FILE_ATTRIBUTE_REPARSE_POINT`.
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// What `World::list` is told of one entry, all of it from the entry's own metadata (never
/// followed): std's `is_dir`, `is_symlink` and `is_file` of its file type; on Windows its file
/// attributes (0 elsewhere); on Unix what special file it is, when it is a pipe, a socket or a
/// device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntryFacts {
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_file: bool,
    pub attributes: u32,
    pub special: Option<&'static str>,
}

impl EntryFacts {
    /// The facts of `meta`, an entry's own metadata (`symlink_metadata`).
    pub fn of(meta: &std::fs::Metadata) -> EntryFacts {
        let kind = meta.file_type();
        #[cfg(windows)]
        let attributes = {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes()
        };
        #[cfg(not(windows))]
        let attributes = 0;
        #[cfg(unix)]
        let special = {
            use std::os::unix::fs::FileTypeExt;
            if kind.is_fifo() {
                Some("a named pipe")
            } else if kind.is_socket() {
                Some("a socket")
            } else if kind.is_char_device() {
                Some("a character device")
            } else if kind.is_block_device() {
                Some("a block device")
            } else {
                None
            }
        };
        #[cfg(not(unix))]
        let special = None;
        EntryFacts {
            is_dir: kind.is_dir(),
            is_symlink: kind.is_symlink(),
            is_file: kind.is_file(),
            attributes,
            special,
        }
    }
}

/// How `World::list` records an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// An entry of its own, and what it holds listed.
    Directory,
    /// Where it points (read, never followed).
    Link,
    /// Its bytes: an ordinary file, and nothing else, is read.
    File,
    /// What it is; never opened, read or entered.
    Special(&'static str),
}

/// How an entry with `facts` is recorded: what std calls a link (on Windows a symbolic link or
/// a junction, the name-surrogate reparse points) is a link; any other reparse point (a cloud
/// placeholder, a deduplicated file, another product's tag), whatever std calls it (std calls
/// such a file a file), is special, and so are a pipe, a socket and a device; then a directory
/// is a directory; a file is a file only when nothing above has said otherwise; anything else
/// is special. A pure function of the facts, so that each rule is tested on every system
/// with the attributes another system would give.
pub fn listed_as(facts: EntryFacts) -> Listed {
    if facts.is_symlink {
        return Listed::Link;
    }
    if facts.attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Listed::Special("a reparse point that is not a link");
    }
    if let Some(what) = facts.special {
        return Listed::Special(what);
    }
    if facts.is_dir {
        return Listed::Directory;
    }
    if facts.is_file {
        return Listed::File;
    }
    Listed::Special("neither a file, a directory nor a link")
}

/// What a run left, as a record frozen before 0.1.20 is compared with it: every entry but the
/// one `left_out_of_frozen_records` names.
pub fn as_frozen_records_saw_it(
    state: &BTreeMap<String, (Content, u32)>,
) -> BTreeMap<String, (Content, u32)> {
    state
        .iter()
        .filter(|(path, (content, _))| !left_out_of_frozen_records(path, content))
        .map(|(path, entry)| (path.clone(), entry.clone()))
        .collect()
}

impl World {
    /// A new world: home, checkout (with the Python and the fixture catalogue), state and
    /// configuration directories, and stand-ins for mise and zoxide. `setup` adds the rest.
    pub fn build(case: &str, side: &str, setup: &dyn Fn(&World)) -> World {
        // The temporary directory as the filesystem spells it: with links followed and, on
        // Windows, long names (a runner's is given as `RUNNER~1`). The Python compares a
        // path it resolved with one it was given, so a world reached by another spelling
        // is not recognised as itself. (Windows' `\\?\` prefix is taken off again: it is
        // not how a path reaches a program from a shell.)
        let base = std::env::temp_dir();
        let base = base.canonicalize().unwrap_or(base);
        let base = match base.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            Some(plain) => PathBuf::from(plain),
            None => base,
        };
        let root = base.join(format!(
            "ws-worlds-{}-{}-{case}-{side}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        // Made here and now, exclusively: a directory of that name already there is not
        // this world's, and is neither used nor removed.
        std::fs::create_dir(&root).unwrap_or_else(|error| {
            panic!(
                "{}: a world's directory must be new ({error})",
                root.display()
            )
        });
        let world = World { root };
        for dir in ["home", "state", "cfg", "bin", "fake", "out", "local", "tmp"] {
            std::fs::create_dir_all(world.root.join(dir)).unwrap();
        }
        // What is left of the Python, copied: the notice (stage 2.8a), whole in one file (its
        // package, `wslib`, is gone: tests/cli.rs). The catalogue is found beside it.
        let from = repo().join("scripts").join("ws");
        let to = world.checkout().join("scripts").join("ws");
        std::fs::create_dir_all(&to).unwrap();
        std::fs::copy(from.join("ws.py"), to.join("ws.py")).unwrap();
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/actions.toml"),
            to.join("actions.toml"),
        )
        .unwrap();
        world.write(
            "home/.config/mise/README.md",
            "# checkout\n\n## ws\n\nthe commands\n",
        );
        // The checkout is a git worktree, and commands run from inside it: "the project the
        // current directory is in" is then this checkout, which ws never counts as a
        // project, wherever the temporary directory happens to be (inside a repository,
        // say). Without this the search for a project walks up out of the world.
        world.write("home/.config/mise/.git/HEAD", "ref: refs/heads/main\n");
        for tool in ["mise", "zoxide"] {
            world.stand_in(tool);
        }
        // mise: no tasks unless a case says otherwise; a status with two targets.
        world.write("fake/tasks.json", "[]\n");
        world.write(
            "fake/status.json",
            "{\"files\": [{\"target\": \"~/.zshrc\"}, {\"target\": \"~/.zshenv\"}, {\"target\": \"~/.gitconfig\"}]}\n",
        );
        world.write(
            "fake/mise.rules",
            "tasks ls\ttasks.json\t0\ndot status --json\tstatus.json\t0\n",
        );
        setup(&world);
        world
    }

    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    pub fn checkout(&self) -> PathBuf {
        self.home().join(".config").join("mise")
    }

    pub fn ws_py(&self) -> PathBuf {
        self.checkout().join("scripts").join("ws").join("ws.py")
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    /// A git worktree as discovery sees one: a directory holding `.git`.
    pub fn project(&self, path: &str) {
        std::fs::create_dir_all(self.root.join(path).join(".git")).unwrap();
        self.write(&format!("{path}/.git/HEAD"), "ref: refs/heads/main\n");
    }

    /// Put `wsfake` on this world's PATH under `name` (once: asked again, it is already there).
    pub fn stand_in(&self, name: &str) -> PathBuf {
        let dir = self.root.join("bin");
        #[cfg(unix)]
        {
            let path = dir.join(name);
            if path.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(FAKE, &path).unwrap();
            }
            path
        }
        #[cfg(not(unix))]
        {
            let path = dir.join(format!("{name}.exe"));
            if !path.exists() {
                std::fs::copy(FAKE, &path).unwrap();
            }
            path
        }
    }

    fn env(&self, command: &mut Command, shell: &str) {
        if self.starts_from_nothing() {
            self.empty(command);
        }
        // The world's stand-ins first, then the machine's PATH; or the stand-ins alone, for
        // a case that needs a program to be nowhere (a file `only-world-path` in the root).
        let mut path = vec![self.root.join("bin")];
        if !self.root.join("only-world-path").exists() {
            path.extend(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            ));
        }
        command
            // Commands run in the checkout, unless a case names another directory in the
            // world (a file `cwd` holding its path under the root): a project's own tasks
            // are found from where the command is run.
            .current_dir(match std::fs::read_to_string(self.root.join("cwd")) {
                Ok(place) => self.root.join(place.trim()),
                Err(_) => self.checkout(),
            })
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            // On Windows the active ws is under LOCALAPPDATA, not the home: without this
            // the Python could hand a command to the machine's installed ws.exe.
            .env("LOCALAPPDATA", self.root.join("local"))
            .env("WS_REPO", self.checkout())
            .env("WS_STATE_DIR", self.root.join("state"))
            .env("WS_CONFIG_DIR", self.root.join("cfg"))
            .env("WS_SHELL", shell)
            // Scratch directories are made inside the world, so one left behind is seen in
            // the state afterwards.
            .env("TMPDIR", self.root.join("tmp"))
            .env("TEMP", self.root.join("tmp"))
            .env("TMP", self.root.join("tmp"))
            // Where a session holder keeps its sockets: this world's own, never the
            // person's (herdr-core finds its core there).
            .env("XDG_RUNTIME_DIR", self.root.join("run"))
            .env("WSFAKE_DIR", self.root.join("fake"))
            // Each call to a stand-in records whether NO_COLOR was set for it. It is not set
            // for the world as a whole (nothing here writes to a terminal, so nothing is
            // coloured anyway): only then does the record show what the implementation
            // itself set for the program it started, and a difference there is seen.
            .env("WSFAKE_RECORD_ENV", "NO_COLOR")
            // A fixed editor: what an action "runs" must not depend on which editors the
            // machine running the tests has.
            .env("EDITOR", "ws-test-editor")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .stdin(Stdio::null());
        // The hand-back file, unless a case is of a shell with none (a file `no-ws-out`).
        if self.root.join("no-ws-out").exists() {
            command.env_remove("WS_OUT");
        } else {
            command.env("WS_OUT", self.root.join("out").join("ws-out"));
        }
        // No terminal, unless a case says a person is at one (a file `tty`): then both
        // implementations are told so without one (`at_a_terminal`), and what the person
        // types is the file `stdin`.
        if self.at_a_terminal() {
            command
                .env_remove("WS_NONINTERACTIVE")
                .env("WS_DEBUG_TTY", "1");
        } else {
            command
                .env("WS_NONINTERACTIVE", "1")
                .env_remove("WS_DEBUG_TTY");
        }
        for gone in [
            "WS_SELF",
            "WS_NATIVE",
            "WS_DISPATCH_DEPTH",
            "WS_PYTHON",
            "WS_FORWARD_SCRIPT",
            "WS_MUX",
            "WS_COLOR",
            "NO_COLOR",
            "XDG_STATE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "HC_SESSION",
            "ZELLIJ_SOCKET_DIR",
            "ZELLIJ_CONFIG_DIR",
            "_ZO_DATA_DIR",
            // What terminal the tests happen to be run from must not decide what a case
            // does (a new tab is asked of these).
            "WEZTERM_PANE",
            "WT_SESSION",
            "PROJECT_ROOT",
            "HC_TERMINAL_ID",
            "ZELLIJ",
            "ZELLIJ_SESSION_NAME",
            "VISUAL",
            "SHELL",
            "LD_LIBRARY_PATH",
            "FZF_DEFAULT_OPTS",
            "FZF_DEFAULT_OPTS_FILE",
            "FZF_DEFAULT_COMMAND",
            "WS_HEALTH_ROWS",
        ] {
            command.env_remove(gone);
        }
        // Whatever the person running the tests has set for restic, process-compose, rr or
        // pueue (a repository, a password, a port, a trace store): nothing a world starts
        // may reach a real repository, service or trace through it. A case that needs one
        // sets it in its `env` file, below.
        for (name, _) in std::env::vars_os() {
            let text = name.to_string_lossy();
            let text = if cfg!(windows) {
                text.to_ascii_uppercase()
            } else {
                text.into_owned()
            };
            if INHERITED_TOOL_SETTINGS
                .iter()
                .any(|prefix| text.starts_with(prefix))
            {
                command.env_remove(&name);
            }
        }
        // What a case sets for both sides (a file `env`: `NAME=value` a line, `<ROOT>` in a
        // value being this world's own path): after everything above, so a case can name
        // what holds workspaces (`WS_MUX`), the terminal it is in, or an editor.
        if let Ok(lines) = std::fs::read_to_string(self.root.join("env")) {
            for line in lines.lines() {
                if let Some((name, value)) = line.split_once('=') {
                    command.env(name, value.replace(ROOT, &self.root.display().to_string()));
                }
            }
        }
    }

    /// The Python implementation, started as itself: the interpreter and this world's
    /// `ws.py`, with no binary behind it. A scratch home has no pointer, so a command the
    /// Python no longer has cannot be answered by anything else: it says so (`HANDED_ON`).
    /// (From stage 2.8a `ws.py` is the notice, which has no command at all: every one is
    /// that refusal here, after the notice's own line.)
    pub fn python(&self, python: &Path, shell: &str, args: &[&str]) -> Seen {
        let command = self.python_command(python, shell, args);
        self.seen(command)
    }

    /// The command line `python` starts, not yet started: for a test that must start the
    /// Python itself (to hold its process, interrupt it, or read its output as bytes).
    /// What was observed is then put together by `seen_of`.
    pub fn python_command(&self, python: &Path, shell: &str, args: &[&str]) -> Command {
        for pointer in [
            self.home().join(".local").join("bin").join("ws"),
            self.root
                .join("local")
                .join("workstation")
                .join("bin")
                .join("ws.exe"),
        ] {
            assert!(
                pointer.symlink_metadata().is_err(),
                "{} exists: the Python could hand a command to it",
                pointer.display()
            );
        }
        let mut command = Command::new(python);
        // (At a terminal or not alike: the Python asks nothing of the terminal from stage
        // 2.6c. Until then a case of a person at one started it through `AT_A_TERMINAL`.)
        command.arg(self.ws_py());
        command.args(args);
        self.env(&mut command, shell);
        self.refuse_unless_isolated(&command);
        command
    }

    /// Whether this world's case is of a person at a terminal (a file `tty` in the root).
    pub fn at_a_terminal(&self) -> bool {
        self.root.join("tty").exists()
    }

    /// A piece of Python run in this world, with this world's environment (`sys.argv[1]` is
    /// the directory that held the package `wslib` until stage 2.8a, and holds only the
    /// notice now): for asking the Python something no command prints. Read-only uses only.
    pub fn python_code(&self, python: &Path, code: &str, args: &[&str]) -> Seen {
        let mut command = Command::new(python);
        command
            .arg("-c")
            .arg(code)
            .arg(self.ws_py().parent().unwrap())
            .args(args);
        self.env(&mut command, "zsh");
        command.env("WS_TEST_WORKSPACE", "1");
        self.seen(command)
    }

    /// Make this world's case one of a person at a terminal: the picker (a stand-in fzf)
    /// answers each of its calls as `picks` says, in order, and `typed` is what the person
    /// types at any question. Only the world's own programs are on PATH, so no real fzf,
    /// editor, pager or viewer of the machine's can be started.
    pub fn person(&self, picks: &[&str], typed: &str) {
        self.write("tty", "");
        self.write("only-world-path", "");
        self.write("stdin", typed);
        self.stand_in("fzf");
        self.write("fake/fzf.pick", &(picks.join("\n") + "\n"));
    }

    /// `binary`'s command line, not yet started.
    pub fn binary_command(&self, python: &Path, shell: &str, args: &[&str]) -> Command {
        let mut command = Command::new(WS);
        command.args(args);
        self.env(&mut command, shell);
        command.env("WS_PYTHON", python);
        self.refuse_unless_isolated(&command);
        command
    }

    /// The command line a released binary (`program`, by its path) starts in this world, as
    /// `binary_command` starts this tree's: for a reference that was made through an earlier
    /// release, held to that release itself.
    pub fn released_command(
        &self,
        program: &Path,
        python: &Path,
        shell: &str,
        args: &[std::ffi::OsString],
    ) -> Command {
        let mut command = Command::new(program);
        command.args(args);
        self.env(&mut command, shell);
        command.env("WS_PYTHON", python);
        self.refuse_unless_isolated(&command);
        command
    }

    /// The Python as a binary that forwarded a command started it: the interpreter, the
    /// script the binary named (`script`: this world's `ws.py`, or what `WS_FORWARD_SCRIPT`
    /// names), the command's words, this world's environment as the binary had it
    /// (`binary_command`'s), and what the binary added for the hand-off (`handed`:
    /// `WS_SELF`, `WS_NATIVE`, `WS_DISPATCH_DEPTH`). For a reference recorded through a
    /// release that forwarded the command, replayed now that this tree's binary no longer
    /// does.
    pub fn forwarded_command(
        &self,
        python: &Path,
        shell: &str,
        script: &Path,
        args: &[std::ffi::OsString],
        handed: &[(&str, &str)],
    ) -> Command {
        let mut command = Command::new(python);
        command.arg(script).args(args);
        self.env(&mut command, shell);
        command.env("WS_PYTHON", python);
        for (name, value) in handed {
            command.env(name, value);
        }
        self.refuse_unless_isolated(&command);
        command
    }

    /// The binary, forwarding what it has not ported to this world's Python.
    pub fn binary(&self, python: &Path, shell: &str, args: &[&str]) -> Seen {
        let mut command = Command::new(WS);
        command.args(args);
        self.env(&mut command, shell);
        command.env("WS_PYTHON", python);
        self.seen(command)
    }

    /// The binary's command line in this world, not yet started: for a test that must start
    /// it in a way `binary_alone` does not (a reader of its output that goes away). The
    /// interpreter it could start is the trap.
    pub fn command(&self, shell: &str, args: &[&str]) -> Command {
        let trap = self.stand_in("python-trap");
        self.write("fake/python-trap.exit", "97\n");
        let mut command = Command::new(WS);
        command.args(args);
        self.env(&mut command, shell);
        command.env("WS_PYTHON", trap);
        // (A test that starts this itself adds to it first, then asks again:
        // `refuse_unless_isolated`.)
        self.refuse_unless_isolated(&command);
        command
    }

    /// The binary with no Python it could use: the interpreter it would start is a
    /// stand-in that records the call and exits 97. A command the binary runs itself never
    /// starts it (`python-trap` has no calls afterwards); one it forwards does.
    pub fn binary_alone(&self, shell: &str, args: &[&str]) -> Seen {
        self.binary_alone_with(shell, args, &[])
    }

    /// `binary_alone`, with these variables set on top of the world's own.
    pub fn binary_alone_with(&self, shell: &str, args: &[&str], more: &[(&str, &str)]) -> Seen {
        let trap = self.stand_in("python-trap");
        self.write("fake/python-trap.exit", "97\n");
        let mut command = Command::new(WS);
        command.args(args);
        self.env(&mut command, shell);
        command.env("WS_PYTHON", trap);
        for (name, value) in more {
            command.env(name, value);
        }
        self.seen(command)
    }

    /// Whether a command line is of a workspace command: one that looks for what holds
    /// workspaces and asks it, zoxide and mise things (`ws open`, `ws resume`, or a piece
    /// of Python asking the workspace module, which `python_code` marks).
    fn of_a_workspace(command: &Command) -> bool {
        // (`ws complete open …` completes the word. It starts one program, `zoxide query
        // --list --score`, which every world has a stand-in for ahead of anything else on
        // `PATH`, and never asks what holds workspaces. It is not a workspace command.)
        Self::command_word_among(command, &["open", "resume"])
            || command
                .get_envs()
                .any(|(name, value)| name == "WS_TEST_WORKSPACE" && value.is_some())
    }

    /// Whether a command line is of `backup`, `services` or `debug`: commands that start
    /// restic, process-compose or rr (through mise, or directly) and an editor.
    fn of_a_tool(command: &Command) -> bool {
        Self::command_word_among(command, &["backup", "services", "debug"])
    }

    /// Whether one of `words` is among the first four arguments (after the interpreter's
    /// own, for the Python) with no `complete` before it: `ws complete backup …` completes
    /// a word, but `ws backup … complete` is `backup`. Any later place counts too: what is
    /// refused is a superset of what runs.
    fn command_word_among(command: &Command, words: &[&str]) -> bool {
        let first: Vec<_> = command.get_args().take(4).collect();
        let at = first
            .iter()
            .position(|arg| words.iter().any(|word| *arg == *word));
        let completing = first.iter().position(|arg| *arg == "complete");
        match (at, completing) {
            (Some(at), Some(completing)) => at < completing,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// Refuse to start a workspace command, or `backup`, `services` or `debug`, from a
    /// world that could reach anything of the machine's. This is checked here, for every
    /// start, on the environment the program would really be given (after the world's
    /// defaults, a case's `env` file and any variables a test added), so that isolation is
    /// not something each fixture has to remember: a fixture that forgets it does not run.
    /// It panics before anything is started.
    ///
    /// Held: every directory on `PATH` is inside the world, so `hc`, `zellij`, `zoxide`,
    /// `mise` and `fzf` are this world's stand-ins or nothing; the working directory, the
    /// home, the state, configuration and temporary directories and where a session
    /// holder keeps its sockets are inside the world; and nothing that names a real
    /// session or a tool's own data is inherited from whoever runs the tests.
    ///
    /// And for `backup`, `services` and `debug` (stage 2.6a): restic, process-compose, rr,
    /// pueue, mise and the editors are this world's stand-ins or nothing, wherever the
    /// system would look for them (on Windows also the starting program's directory and the
    /// system's, which are searched before `PATH`); an editor named by path is inside the
    /// world; and no setting of those tools is inherited (`INHERITED_TOOL_SETTINGS`).
    ///
    /// And for a provisioning command or a script it replaces, and for anything started in a
    /// world made for one (phase 3, stage 3.0; `provision.rs`): nothing at all is inherited,
    /// every path it is told leads into the world, and every program is a stand-in or a real
    /// one admitted by name (`not_closed`; what it does not see is listed in `provision.rs`).
    pub fn refuse_unless_isolated(&self, command: &Command) {
        if self.starts_from_nothing()
            || provision::of_provisioning(command)
            || provision::records_all(command)
        {
            let wrong = self.not_closed(command);
            assert!(
                wrong.is_empty(),
                "refused: a provisioning command is started only in a world of its own \
                 (`World::provisioning`): {}",
                wrong.join("; ")
            );
        }
        let tool = Self::of_a_tool(command);
        if !Self::of_a_workspace(command) && !tool {
            return;
        }
        let set: BTreeMap<String, Option<std::ffi::OsString>> = command
            .get_envs()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.map(|v| v.to_os_string()),
                )
            })
            .collect();
        // What the program would see: what was set for it, else (unless removed) what
        // this process has.
        let effective = |name: &str| match set.get(name) {
            Some(value) => value.clone(),
            None => std::env::var_os(name),
        };
        // Inside the world as written: no `..` to climb back out with.
        let inside = |path: &Path| {
            path.starts_with(&self.root)
                && !path
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
        };
        let mut wrong = Vec::new();
        let path = effective("PATH").unwrap_or_default();
        for dir in std::env::split_paths(&path) {
            if !inside(&dir) {
                wrong.push(format!("PATH holds {}", dir.display()));
            }
        }
        for tool in ["hc", "zellij", "zoxide", "mise", "fzf"] {
            for dir in std::env::split_paths(&path) {
                for name in [tool.to_string(), format!("{tool}.exe")] {
                    let found = dir.join(name);
                    if found.is_file() && !inside(&found) {
                        wrong.push(format!("{tool} would be {}", found.display()));
                    }
                }
            }
        }
        match command.get_current_dir() {
            Some(dir) if inside(dir) => {}
            other => wrong.push(format!("the working directory is {other:?}")),
        }
        for name in [
            "HOME",
            "USERPROFILE",
            "LOCALAPPDATA",
            "WS_REPO",
            "WS_STATE_DIR",
            "WS_CONFIG_DIR",
            "TMPDIR",
            "TEMP",
            "TMP",
            "XDG_RUNTIME_DIR",
        ] {
            match effective(name) {
                Some(value) if inside(Path::new(&value)) => {}
                other => wrong.push(format!("{name} is {other:?}")),
            }
        }
        for name in [
            "XDG_STATE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "ZELLIJ_SOCKET_DIR",
            "_ZO_DATA_DIR",
        ] {
            if let Some(value) = effective(name)
                && !inside(Path::new(&value))
            {
                wrong.push(format!("{name} is {value:?}"));
            }
        }
        if tool {
            self.tools_unreachable(command, &set, &mut wrong);
        }
        // A real session's name or terminal: only ever what a fixture set, never inherited.
        for name in [
            "HC_SESSION",
            "HC_TERMINAL_ID",
            "ZELLIJ",
            "ZELLIJ_SESSION_NAME",
            "WS_MUX",
        ] {
            if !set.contains_key(name) && std::env::var_os(name).is_some() {
                wrong.push(format!("{name} is inherited from the machine"));
            }
        }
        assert!(
            wrong.is_empty(),
            "refused: a workspace command, `backup`, `services` and `debug` are started only \
             from a world that reaches nothing of the machine's (write the file \
             `only-world-path` in the fixture, and keep its `env` inside the world): {}",
            wrong.join("; ")
        );
    }

    /// For `backup`, `services` and `debug`: every program they could start is this world's
    /// or nothing, and nothing of those tools' settings comes from the machine.
    fn tools_unreachable(
        &self,
        command: &Command,
        set: &BTreeMap<String, Option<std::ffi::OsString>>,
        wrong: &mut Vec<String>,
    ) {
        let effective = |name: &str| match set.get(name) {
            Some(value) => value.clone(),
            None => std::env::var_os(name),
        };
        let inside = |path: &Path| {
            path.starts_with(&self.root)
                && !path
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
        };
        // The editor: whichever of `VISUAL` and `EDITOR` is set (the Python reads `VISUAL`
        // first; both are checked, so neither order can reach the machine's).
        let mut names: Vec<String> = TOOLS.iter().map(|name| name.to_string()).collect();
        for variable in ["VISUAL", "EDITOR"] {
            let Some(editor) = effective(variable).filter(|value| !value.is_empty()) else {
                continue;
            };
            let editor = editor.to_string_lossy().into_owned();
            let first = editor.split_whitespace().next().unwrap_or("").to_string();
            let named = Path::new(&first);
            if named.components().count() > 1 || named.is_absolute() {
                if !inside(named) {
                    wrong.push(format!(
                        "the editor ({variable}) is {first}, outside the world"
                    ));
                }
            } else if !first.is_empty() {
                names.push(first);
            }
        }
        // Where else a program is looked for before PATH: on Windows, the directory of the
        // program that starts it (the binary, and the Python it forwards to) and the system's
        // own directories. (`notepad` is one of the Python's editor candidates and is in the
        // system's directory on every Windows host; it is not among `TOOLS` because the
        // Python looks its candidates up on `PATH` alone, `shutil.which`. An implementation
        // must not find a candidate through the system's own search.)
        let mut elsewhere: Vec<PathBuf> = Vec::new();
        if cfg!(windows) {
            if let Some(parent) = Path::new(command.get_program()).parent() {
                elsewhere.push(parent.to_path_buf());
            }
            if let Some(python) = effective("WS_PYTHON")
                && let Some(parent) = Path::new(&python).parent()
            {
                elsewhere.push(parent.to_path_buf());
            }
            if let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) {
                elsewhere.push(system.join("System32"));
                elsewhere.push(system.join("System"));
                elsewhere.push(system);
            }
        }
        for dir in elsewhere.iter().filter(|dir| !inside(dir)) {
            for name in &names {
                for file in [name.clone(), format!("{name}.exe")] {
                    if dir.join(&file).is_file() {
                        wrong.push(format!("{name} would be {}", dir.join(&file).display()));
                    }
                }
            }
        }
        let machine: Vec<String> = std::env::vars_os()
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        wrong.extend(Self::tool_settings_inherited(set, &machine));
    }

    /// Which of the machine's variables (`machine`, by name) are tool settings that the
    /// command would inherit: neither set nor removed for it. Names are compared as the
    /// system does (without regard to case on Windows).
    pub fn tool_settings_inherited(
        set: &BTreeMap<String, Option<std::ffi::OsString>>,
        machine: &[String],
    ) -> Vec<String> {
        let fold = |text: &str| {
            if cfg!(windows) {
                text.to_ascii_uppercase()
            } else {
                text.to_string()
            }
        };
        let handled: Vec<String> = set.keys().map(|name| fold(name)).collect();
        machine
            .iter()
            .filter(|name| {
                INHERITED_TOOL_SETTINGS
                    .iter()
                    .any(|prefix| fold(name).starts_with(prefix))
                    && !handled.contains(&fold(name))
            })
            .map(|name| format!("{name} is inherited from the machine"))
            .collect()
    }

    fn seen(&self, mut command: Command) -> Seen {
        self.refuse_unless_isolated(&command);
        let output = match std::fs::read(self.root.join("stdin")) {
            Ok(typed) => {
                use std::io::Write;
                let mut child = command
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("the program starts");
                // It may not read all of it (or any): that is not the test's failure.
                let _ = child.stdin.take().unwrap().write_all(&typed);
                child.wait_with_output().expect("the program ends")
            }
            Err(_) => command.output().expect("the program starts"),
        };
        self.seen_of(&output)
    }

    /// What a run that has ended left, from its output and this world as it now is.
    pub fn seen_of(&self, output: &std::process::Output) -> Seen {
        let text = |bytes: &[u8]| self.normalise(&String::from_utf8_lossy(bytes));
        let mut calls = BTreeMap::new();
        let mut state = BTreeMap::new();
        self.list(&self.root, &mut state);
        // A stand-in's record of its calls and the hand-back file are text ws or a test
        // program wrote for a reader: they are compared as text, line endings made `\n`.
        let as_text = |content: &Content| match content {
            Content::File(bytes) => String::from_utf8_lossy(bytes).replace("\r\n", "\n"),
            other => format!("{other:?}"),
        };
        for (path, (content, _)) in &state {
            let Some(file) = path.strip_prefix("fake/") else {
                continue;
            };
            if let Some(name) = file.strip_suffix(".calls") {
                calls.insert(name.to_string(), self.normalise(&as_text(content)));
            }
            // What a stand-in was given, when it was told to write that down.
            if let Some(name) = file.strip_suffix(".seen") {
                calls.insert(format!("{name} (given)"), self.normalise(&as_text(content)));
            }
            // A stand-in picker's own records: the rows it was given, and what the preview
            // command printed for the row it chose.
            if let Some(name) = file.strip_suffix(".offered") {
                calls.insert(format!("{name} (rows offered)"), as_text(content));
            }
            if let Some(name) = file.strip_suffix(".preview") {
                calls.insert(format!("{name} (preview of the pick)"), as_text(content));
            }
        }
        // The stand-ins' own files and the hand-back file are reported on their own.
        state.retain(|path, _| !path.starts_with("fake/") && !path.starts_with("bin/"));
        let hand_back = state
            .remove("out/ws-out")
            .map(|(content, _)| as_text(&content))
            .unwrap_or_default();
        Seen {
            code: output.status.code().unwrap_or(-1),
            out: text(&output.stdout),
            err: text(&output.stderr),
            calls,
            hand_back,
            state,
        }
    }

    fn list(&self, dir: &Path, into: &mut BTreeMap<String, (Content, u32)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = path.symlink_metadata().unwrap();
            let name = path
                .strip_prefix(&self.root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            // The permission bits, on Unix. On Windows this is 0 for everything: access
            // there is by ACL, which these bits say nothing about and this does not compare.
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o7777
            };
            #[cfg(not(unix))]
            let mode = 0;
            // Recorded as it really is (`listed_as`), and nothing left out: only an ordinary
            // file is read, so a pipe never holds the listing, and nothing but an ordinary
            // file can be taken for one (an empty lock file, say).
            let content = match listed_as(EntryFacts::of(&meta)) {
                Listed::Link | Listed::File if let Some(it) = self.as_stand_in(&path) => it,
                Listed::Directory => {
                    // A directory is an entry too, with its own permissions: an empty one a
                    // side creates, or one made 0755 where the other made it 0700, differs.
                    into.insert(format!("{name}/"), (Content::Directory, mode));
                    self.list(&path, into);
                    continue;
                }
                Listed::Link => {
                    let target = std::fs::read_link(&path).unwrap_or_default();
                    Content::Link(self.normalise(&target.to_string_lossy()))
                }
                Listed::File => Content::File(self.rooted(&std::fs::read(&path).unwrap())),
                Listed::Special(what) => Content::Special(what.to_string()),
            };
            into.insert(name, (content, mode));
        }
    }

    /// `bytes` with this world's own path replaced by `ROOT`, and nothing else touched: no
    /// decoding, no line endings. The spellings are the ones `normalise` knows.
    pub fn rooted(&self, bytes: &[u8]) -> Vec<u8> {
        let native = self.root.display().to_string();
        let mut out = bytes.to_vec();
        for spelling in [
            native.replace('\\', "\\\\"),
            native.replace('\\', "/"),
            native.clone(),
        ] {
            let needle = spelling.as_bytes();
            let mut replaced = Vec::with_capacity(out.len());
            let mut at = 0;
            while at < out.len() {
                if out[at..].starts_with(needle) {
                    replaced.extend_from_slice(ROOT.as_bytes());
                    at += needle.len();
                } else {
                    replaced.push(out[at]);
                    at += 1;
                }
            }
            out = replaced;
        }
        out
    }

    /// For what a program prints (stdout, stderr), which is text: this world's own path,
    /// however it is written (as the OS writes it, with forward slashes, or with the
    /// backslashes doubled as JSON writes them), becomes `ROOT`, and line endings are made
    /// `\n`, because a Windows program's text streams write `\r\n`. Nothing else is
    /// changed: not a path under the root, not a count, not a word. Files left on disk are
    /// not passed through this (`rooted`): their line endings are part of what they are.
    pub fn normalise(&self, text: &str) -> String {
        let native = self.root.display().to_string();
        let mut out = text.replace("\r\n", "\n");
        for spelling in [
            native.replace('\\', "\\\\"),
            native.replace('\\', "/"),
            native.clone(),
        ] {
            out = out.replace(&spelling, ROOT);
        }
        out
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Every way two runs differ, one line each. Empty when they agree.
pub fn differences(a_name: &str, a: &Seen, b_name: &str, b: &Seen) -> Vec<String> {
    let mut found = Vec::new();
    let mut field =
        |what: &str, left: &dyn std::fmt::Debug, right: &dyn std::fmt::Debug, same: bool| {
            if !same {
                found.push(format!(
                    "{what}:\n  {a_name}: {left:?}\n  {b_name}: {right:?}"
                ));
            }
        };
    field("exit status", &a.code, &b.code, a.code == b.code);
    field("stdout", &a.out, &b.out, a.out == b.out);
    field("stderr", &a.err, &b.err, a.err == b.err);
    field(
        "hand-back (WS_OUT)",
        &a.hand_back,
        &b.hand_back,
        a.hand_back == b.hand_back,
    );
    let names: std::collections::BTreeSet<&String> = a.calls.keys().chain(b.calls.keys()).collect();
    for name in names {
        let (left, right) = (a.calls.get(name), b.calls.get(name));
        field(&format!("calls to {name}"), &left, &right, left == right);
    }
    let paths: std::collections::BTreeSet<&String> = a.state.keys().chain(b.state.keys()).collect();
    for path in paths {
        let (left, right) = (a.state.get(path), b.state.get(path));
        field(&format!("state: {path}"), &left, &right, left == right);
    }
    found
}
