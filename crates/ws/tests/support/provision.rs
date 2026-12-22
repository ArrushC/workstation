//! Worlds for the provisioning commands (phase 3, stage 3.0): `tool-env` and
//! `claude-settings`, and the scripts they replace. `World::provisioning` makes one.
//!
//! They differ from the other worlds (`worlds.rs`) in three ways:
//!
//! - **What a program is given starts from nothing.** Every variable this process has is
//!   taken out, by its name, and the world's own are set, with the few Windows cannot do
//!   without (`PLATFORM`). So a token of the person's or of a CI job reaches no stand-in, no
//!   record of what a stand-in was given and no message. (`Command::env_clear` would do the
//!   same, but a `Command` does not say afterwards whether it was called. Taken out one by
//!   one, it can be read off the very command that is about to be started, and is.)
//! - **A path is judged by where it leads** (`inside`), and nothing in the world may lead out
//!   of it: not the directories a program is told, not a runtime mise names, not a link lying
//!   anywhere in it.
//! - **Every program is a stand-in**, or a real one admitted by name (`real`, and the
//!   interpreter of `old_script`). mise, uv, node and npm are never admitted.
//!
//! All of it is looked at before each start, by `refuse_unless_isolated`, on the command as it
//! is then. This is isolation by what a program is given; it is not an operating-system
//! sandbox. What it does not see:
//!
//! - an absolute path a real program names by itself;
//! - a path among a command's arguments, or inside something else (an option's value in a
//!   variable, a column of an answer of mise);
//! - a second name (hard link) of a file outside;
//! - that the stand-ins in `bin` are on Unix links to the one this tree was built with: a
//!   write through one would change that. (The runtimes are files of the world.)

use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use super::shared::{FROM_NOTHING, inside};
use super::{Content, EntryFacts, FAKE, Listed, Seen, WS, World, listed_as, repo};

/// What is taken from this machine's environment all the same: a Windows program starts
/// others, finds its libraries and seeds its random numbers through these.
pub const PLATFORM: &[&str] = if cfg!(windows) {
    &["SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT"]
} else {
    &[]
};

/// Where the settings an administrator manages are looked for (a debug build only).
const MANAGED: &str = "WS_DEBUG_MANAGED_SETTINGS";

/// The real programs admitted to this world, a line each: name, tab, resolved path.
const ADMITTED: &str = "fake/admitted-programs";

/// The name the interpreter of an old script is admitted under.
const INTERPRETER: &str = "(interpreter)";

/// The files that have a stand-in start programs, or write where its arguments or a variable
/// say. None of that is looked at here, and no case needs it.
const LOOSE: &[&str] = &["spawn", "exec-env", "pick", "between", "export", "copy"];

/// Never run for real, whatever a link to them is called.
const NEVER: &[&str] = &[
    "mise", "uv", "uvx", "node", "nodejs", "npm", "npx", "corepack",
];

/// The scripts the two commands replace, by their place under `scripts/`.
const OLD_SCRIPTS: &[&str] = &[
    "tool-env.py",
    "lib/claude-settings-merge.sh",
    "claude-settings-merge.ps1",
];

/// The directories a program must be told: one it is not told it looks up for itself (a home
/// in the system's list of users, a temporary directory in the system's own).
const TOLD: &[&str] = &[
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
    "WSFAKE_DIR",
    "PATH",
];

/// A variable's name as the system compares it.
fn fold(name: &OsStr) -> OsString {
    if cfg!(windows) {
        name.to_ascii_uppercase()
    } else {
        name.to_os_string()
    }
}

/// Give `command` what a Windows program cannot do without (`PLATFORM`).
fn platform(command: &mut Command) {
    for name in PLATFORM {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
}

/// Whether `path`, links followed, is the stand-in: `wsfake` itself, or a file with its bytes.
fn is_stand_in(path: &Path) -> bool {
    static WSFAKE: OnceLock<(PathBuf, Vec<u8>)> = OnceLock::new();
    let (at, bytes) = WSFAKE.get_or_init(|| {
        let at = Path::new(FAKE).canonicalize().unwrap();
        let bytes = std::fs::read(&at).unwrap();
        (at, bytes)
    });
    let Ok(real) = path.canonicalize() else {
        return false;
    };
    real == *at
        || real
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() == bytes.len() as u64)
            && std::fs::read(&real).is_ok_and(|there| there == *bytes)
}

/// Whether what a link leads to is in `world`, as far as it can be followed. A target that is
/// not there yet is judged by the nearest directory that is.
fn stays(world: &Path, link: &Path) -> bool {
    let Ok(world) = world.canonicalize() else {
        return false;
    };
    let Ok(target) = link.read_link() else {
        return false;
    };
    let mut at = link.parent().unwrap_or(link).join(target);
    loop {
        if let Ok(real) = at.canonicalize() {
            return real.starts_with(&world);
        }
        // Only a plain name may be missing: what `..` after it means cannot be known.
        if at.file_name().is_none() || !at.pop() {
            return false;
        }
    }
}

/// Whether `path` says itself where it begins: a full path, or on Windows also one from the
/// root of a drive (`\\x`) or from a drive's own current directory (`C:x`).
fn rooted(path: &Path) -> bool {
    path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_)))
}

/// Whether `path` goes up anywhere (`..`).
fn climbs(path: &Path) -> bool {
    path.components().any(|part| part == Component::ParentDir)
}

/// Whether a program of this name, or one on mise's shims, may never be admitted.
fn never(path: &Path) -> bool {
    let named = path.file_stem().unwrap_or_default().to_string_lossy();
    NEVER.iter().any(|name| named.eq_ignore_ascii_case(name))
        || path.components().any(|part| part.as_os_str() == "shims")
}

/// The files a stand-in's `.rules` name in their fields `nth`, each with the text it is for.
fn rules(path: &Path, nth: &[usize]) -> Vec<(String, String)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .flat_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            nth.iter()
                .filter_map(|nth| Some((fields[0].to_string(), fields.get(*nth)?.to_string())))
                .filter(|(_, file)| !file.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The Pythons that may be asked their version: the one `named`, by its path, else those on
/// `path`, in its order. Never a shim of mise's: that one would start mise.
pub fn pythons(named: Option<OsString>, path: &OsStr) -> Vec<PathBuf> {
    let candidates: Vec<PathBuf> = match named {
        Some(named) => vec![PathBuf::from(named)],
        None => std::env::split_paths(path)
            .flat_map(|dir| ["python3", "python"].map(|name| dir.join(name)))
            .map(|file| file.with_extension(std::env::consts::EXE_EXTENSION))
            .collect(),
    };
    candidates
        .into_iter()
        .filter(|file| file.is_file() && !never(file))
        .filter(|file| file.canonicalize().is_ok_and(|real| !never(&real)))
        .collect()
}

/// The Python 3.11+ that runs `tool-env.py` in a test: `WS_TEST_PYTHON`, else the first on
/// this process's `PATH`, of `pythons`. (`worlds::python` starts whatever is first there.) In
/// CI its absence is a failure, never a skip.
pub fn old_python() -> Option<PathBuf> {
    let candidates = pythons(
        std::env::var_os("WS_TEST_PYTHON"),
        &std::env::var_os("PATH").unwrap_or_default(),
    );
    let found = candidates.into_iter().find_map(|path| {
        let asked = "import sys; assert sys.version_info >= (3, 11); print(sys.executable)";
        let out = Command::new(path).args(["-I", "-c", asked]).output().ok()?;
        let named = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
        (out.status.success() && named.is_absolute()).then_some(named)
    });
    if found.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "no Python 3.11+ for the old script: not skippable in CI"
        );
        eprintln!("skipped: no Python 3.11+ but a shim of mise's (set WS_TEST_PYTHON)");
    }
    found
}

/// Whether a command line is of a provisioning command, or of a script one replaces.
pub(super) fn of_provisioning(command: &Command) -> bool {
    World::command_word_among(command, &["tool-env", "claude-settings"])
        || std::iter::once(command.get_program())
            .chain(command.get_args())
            .any(|word| {
                OLD_SCRIPTS.iter().any(|script| {
                    Path::new(word)
                        .file_name()
                        .is_some_and(|name| Some(name) == Path::new(script).file_name())
                })
            })
}

/// Whether a command line has its stand-ins write down all they are given.
pub(super) fn records_all(command: &Command) -> bool {
    command
        .get_envs()
        .any(|(name, value)| fold(name) == "WSFAKE_RECORD_ALL" && value.is_some())
}

impl World {
    /// A world for a provisioning command: `build`, and
    ///
    /// - an environment from nothing, and only this world's programs on `PATH`;
    /// - the runtimes, stand-ins **outside `bin`** (what is under `bin` is left out of `Seen`,
    ///   and the launchers of the language servers are written beside node), and mise's
    ///   answers to `which node`, `which uv` and `which python`;
    /// - an empty directory `managed`, named by `WS_DEBUG_MANAGED_SETTINGS`;
    /// - what the commands read of the repository, copied into the checkout.
    pub fn provisioning(case: &str, side: &str, setup: &dyn Fn(&World)) -> World {
        World::build(case, side, &|world| {
            world.write("only-world-path", "");
            world.write(FROM_NOTHING, "");
            std::fs::create_dir(world.root.join("managed")).unwrap();
            world.copy_of_the_repository();
            let runtimes = if cfg!(windows) {
                [
                    "tools/node/node.exe",
                    "tools/uv/uv.exe",
                    "tools/python/python.exe",
                ]
            } else {
                [
                    "tools/node/bin/node",
                    "tools/uv/uv",
                    "tools/python/bin/python3.14",
                ]
            };
            world.make_stand_ins(&runtimes);
            let mut rules = std::fs::read_to_string(world.root.join("fake/mise.rules")).unwrap();
            for (tool, path) in ["node", "uv", "python"].into_iter().zip(runtimes) {
                let at: PathBuf = world.root.join(path).components().collect();
                world.write(
                    &format!("fake/which-{tool}"),
                    &format!("{}\n", at.display()),
                );
                rules.push_str(&format!("which {tool}\twhich-{tool}\t0\n"));
            }
            world.write("fake/mise.rules", &rules);
            setup(world);
        })
    }

    /// The stand-in at each of `paths`, a file of its own. It makes them itself (`.build`):
    /// on Unix a program cannot be started while anyone has it open for writing, and a child
    /// another test starts meanwhile would have, for a moment, whatever this process has open.
    fn make_stand_ins(&self, paths: &[&str]) {
        let lines: String = paths
            .iter()
            .map(|path| format!("\t{path}\texe\t\n"))
            .collect();
        self.write("fake/wsfake.build", &lines);
        let mut command = Command::new(FAKE);
        command
            .env_clear()
            .env("WSFAKE_DIR", self.root.join("fake"));
        platform(&mut command);
        let made = command.current_dir(&self.root).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        for file in ["wsfake.build", "wsfake.calls"] {
            std::fs::remove_file(self.root.join("fake").join(file)).unwrap();
        }
    }

    /// The inputs of the two environments, the two layers of Claude's settings, the scripts
    /// they name, and the tables the commands will read.
    fn copy_of_the_repository(&self) {
        let mut files = vec![
            PathBuf::from("config.toml"),
            PathBuf::from("config.linux.toml"),
            PathBuf::from("dotfiles/claude/notify.sh"),
        ];
        for (dir, prefix) in [
            ("environments/python", ""),
            ("environments/lsp", ""),
            ("dotfiles/claude", "settings."),
            ("dotfiles/claude/hooks", ""),
        ] {
            for entry in std::fs::read_dir(repo().join(dir)).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_file()
                    && entry.file_name().to_string_lossy().starts_with(prefix)
                {
                    files.push(Path::new(dir).join(entry.file_name()));
                }
            }
        }
        for file in files {
            self.copy_from_the_repository(&file);
        }
        // The table the design adds to the manifest (its section 5.2), until it is there.
        let manifest = "home/.config/mise/environments/python/pyproject.toml";
        let text = std::fs::read_to_string(self.root.join(manifest)).unwrap();
        if !text.contains("[tool.workstation]") {
            self.write(
                manifest,
                &format!(
                    "{text}\n[tool.workstation]\nlaunchers = [\"textual\", \"typer\"]\n\
                     check = [\"textual\", \"textual_dev\", \"click\", \"rich\", \"httpx\", \
                     \"pydantic\", \"typer\", \"polars\", \"duckdb\"]\n"
                ),
            );
        }
    }

    fn copy_from_the_repository(&self, file: &Path) {
        let to = self.checkout().join(file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(repo().join(file), to).unwrap();
    }

    /// Whether this is a world whose programs are given an environment from nothing.
    pub(super) fn starts_from_nothing(&self) -> bool {
        self.root.join(FROM_NOTHING).exists()
    }

    /// The beginning of what `World::env` gives a program here: nothing of this process's.
    pub(super) fn empty(&self, command: &mut Command) {
        for (name, _) in std::env::vars_os() {
            // (As `fold` has it, so that Windows' `Path` is `PATH` to whoever asks for it.)
            command.env_remove(fold(&name));
        }
        platform(command);
        command.env(MANAGED, self.root.join("managed"));
    }

    /// `program` (a stand-in of this world, by its path) with `args`, not yet started.
    pub fn program_command(&self, program: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command.args(args);
        self.env(&mut command, "zsh");
        self.refuse_unless_isolated(&command);
        command
    }

    /// `command`, looked at once more as it is now, run to its end: what it left.
    pub fn run(&self, command: Command) -> Seen {
        self.seen(command)
    }

    /// The real programs admitted to this world: the name each goes by, and where it is.
    pub fn admitted(&self) -> Vec<(String, PathBuf)> {
        std::fs::read_to_string(self.root.join(ADMITTED))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(name, path)| (name.to_string(), PathBuf::from(path)))
            .collect()
    }

    fn admit(&self, name: &str, program: &Path) {
        let real = program.canonicalize().unwrap();
        assert!(
            !never(program) && !never(&real),
            "{name}: {} is never run for real in a test",
            real.display()
        );
        let mut admitted = self.admitted();
        admitted.push((name.to_string(), real));
        let lines: String = admitted
            .iter()
            .map(|(name, path)| format!("{name}\t{}\n", path.display()))
            .collect();
        self.write(ADMITTED, &lines);
    }

    /// Admit one real program, linked into this world's `bin`: the system's own, never what
    /// this process's `PATH` happens to find first (a wrapper, a shim of mise's).
    #[cfg(unix)]
    pub fn real(&self, tool: &str) -> PathBuf {
        assert!(!never(Path::new(tool)), "{tool} is never run for real here");
        let program = ["/usr/bin", "/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(tool))
            .find(|path| path.is_file())
            .unwrap_or_else(|| panic!("{tool} is neither in /usr/bin nor in /bin"));
        self.admit(tool, &program);
        let link = self.root.join("bin").join(tool);
        std::os::unix::fs::symlink(program.canonicalize().unwrap(), &link).unwrap();
        link
    }

    /// One of the old scripts, from a copy in this world's checkout (made now, unless the case
    /// has put one there), run whole by `interpreter`, a real one, which this admits.
    pub fn old_script(&self, interpreter: &Path, script: &str, args: &[&str]) -> Seen {
        self.run(self.old_script_command(interpreter, script, args))
    }

    /// The command line `old_script` runs, not yet started.
    pub fn old_script_command(&self, interpreter: &Path, script: &str, args: &[&str]) -> Command {
        assert!(OLD_SCRIPTS.contains(&script), "{script} is no old script");
        let scripts = Path::new("scripts");
        let mut files = vec![scripts.join(script)];
        if script.ends_with(".sh") {
            files.push(scripts.join("lib/claude-settings-merge.jq"));
        }
        for file in files {
            if !self.checkout().join(&file).exists() {
                self.copy_from_the_repository(&file);
            }
        }
        let real = interpreter.canonicalize().unwrap();
        if !self.admitted().contains(&(INTERPRETER.to_string(), real)) {
            self.admit(INTERPRETER, interpreter);
        }
        let mut command = Command::new(interpreter);
        command.arg(self.checkout().join(scripts).join(script));
        command.args(args);
        self.env(&mut command, "zsh");
        self.refuse_unless_isolated(&command);
        command
    }

    /// Whether `path` is what it is called in `admitted`.
    fn is_admitted(&self, path: &Path) -> bool {
        let named = path.file_name().unwrap_or_default().to_string_lossy();
        path.parent() == Some(&self.root.join("bin"))
            && path.canonicalize().is_ok_and(|real| {
                !never(&real)
                    && self
                        .admitted()
                        .iter()
                        .any(|(name, program)| *name == named && *program == real)
            })
    }

    /// Whether `path` is written as a full path into this world and leads into it.
    fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.root) && inside(&self.root, path)
    }

    /// Why `command` may not be started here: for a provisioning command in any world, for a
    /// record of a whole environment, and for anything at all in a world made for one. Nothing
    /// of a variable but its name is said: what it holds may be the machine's.
    pub(super) fn not_closed(&self, command: &Command) -> Vec<String> {
        let mut wrong = Vec::new();
        // First what is read here itself: through a link that leads out, nothing is.
        let fake = self.root.join("fake");
        if self.holds(&fake) {
            self.links_out(&fake, &mut wrong);
        } else {
            wrong.push("fake leads out of the world".to_string());
        }
        if !wrong.is_empty() {
            return wrong;
        }
        let given: Vec<(OsString, Option<OsString>)> = command
            .get_envs()
            .map(|(name, value)| (name.to_os_string(), value.map(OsStr::to_os_string)))
            .collect();
        let value = |wanted: &str| {
            given
                .iter()
                .find(|(name, _)| fold(name) == fold(OsStr::new(wanted)))
                .and_then(|(_, value)| value.clone())
        };

        // What it would inherit: whatever this process has that is neither taken out nor set.
        let handled: Vec<OsString> = given.iter().map(|(name, _)| fold(name)).collect();
        let inherited: Vec<String> = std::env::vars_os()
            .map(|(name, _)| fold(&name))
            .filter(|name| !handled.contains(name))
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        if !inherited.is_empty() {
            wrong.push(format!(
                "it would inherit {} variables: {}",
                inherited.len(),
                inherited.join(", ")
            ));
        }

        // Where it is told to look and to write.
        for name in TOLD {
            if value(name).is_none_or(|value| value.is_empty()) {
                wrong.push(format!("{name} is not set"));
            }
        }
        for (name, value) in &given {
            let Some(value) = value else { continue };
            let told = TOLD.iter().any(|told| fold(name) == *told);
            // An address (a proxy, a package index) is not a path, whatever it looks like.
            let text = value.to_string_lossy();
            let address = !told && (text.starts_with("http://") || text.starts_with("https://"));
            // What Windows needs, as this process has it.
            let kept = PLATFORM.iter().any(|kept| {
                fold(name) == fold(OsStr::new(kept))
                    && std::env::var_os(kept).as_ref() == Some(value)
            });
            if address || kept {
                continue;
            }
            // (A path from no root is from the directory the program is started in.)
            let leads_out = std::env::split_paths(value).any(|path| {
                (told || rooted(&path) || climbs(&path))
                    && !self.holds(&path)
                    && !self.is_its_stand_in(&path)
            });
            if leads_out {
                wrong.push(format!("{} leads out of the world", name.to_string_lossy()));
            }
        }
        if !command.get_current_dir().is_some_and(|dir| self.holds(dir)) {
            wrong.push("its working directory is not in the world".to_string());
        }
        if World::command_word_among(command, &["claude-settings"])
            && !value(MANAGED).is_some_and(|dir| {
                let dir = Path::new(&dir);
                self.holds(dir) && dir.is_dir()
            })
        {
            wrong.push(format!("{MANAGED} names no directory in the world"));
        }

        // What it could start, and what it could write through.
        self.program_is_known(command, &mut wrong);
        // (Of a directory outside, refused above, nothing is listed: it is the machine's.)
        for dir in std::env::split_paths(&value("PATH").unwrap_or_default()) {
            if self.holds(&dir) {
                self.programs_in(&dir, &mut wrong);
            }
        }
        for entry in std::fs::read_dir(&fake).into_iter().flatten() {
            let path = entry.unwrap().path();
            let kind = path.extension().unwrap_or_default();
            if LOOSE.iter().any(|loose| kind == *loose) {
                wrong.push(format!(
                    "{} is not looked at, so it is not to be had here",
                    self.named(&path)
                ));
            }
            // What a stand-in answers by its rules, and says to stderr with it.
            if kind == "rules" {
                for (text, file) in rules(&path, &[1, 3]) {
                    if !self.holds(&fake.join(file)) {
                        wrong.push(format!(
                            "the answer of {} to {text:?} is read outside the world",
                            self.named(&path)
                        ));
                    }
                }
            }
        }
        self.runtimes_are_stand_ins(&mut wrong);
        self.links_out(&self.root, &mut wrong);
        if cfg!(windows) {
            self.found_before_path(command, &mut wrong);
        }
        wrong
    }

    /// Whether `path` is a stand-in of this world: written into it, in a directory that is
    /// there, whatever file the stand-in itself is a link to.
    fn is_its_stand_in(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
            && path.parent().is_some_and(|dir| self.holds(dir))
            && is_stand_in(path)
    }

    /// The program itself: this tree's `ws`, a stand-in, or the interpreter admitted for an
    /// old script of the checkout's copy.
    fn program_is_known(&self, command: &Command, wrong: &mut Vec<String>) {
        let program = Path::new(command.get_program());
        if program == Path::new(WS) || self.is_its_stand_in(program) {
            return;
        }
        let scripts = self.checkout().join("scripts");
        let runs_a_copy = command.get_args().next().is_some_and(|script| {
            let script = Path::new(script);
            script.starts_with(&scripts) && self.holds(script) && of_provisioning(command)
        });
        let admitted = program.canonicalize().is_ok_and(|real| {
            !never(&real)
                && self
                    .admitted()
                    .iter()
                    .any(|(name, path)| name == INTERPRETER && *path == real)
        });
        if !(runs_a_copy && admitted) {
            wrong.push("the program is neither ws, a stand-in nor an admitted interpreter".into());
        }
    }

    fn programs_in(&self, dir: &Path, wrong: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if !path.is_dir() && !is_stand_in(&path) && !self.is_admitted(&path) {
                wrong.push(format!(
                    "{} is on PATH, and neither a stand-in nor admitted",
                    self.named(&path)
                ));
            }
        }
    }

    /// Every path mise's stand-in could answer with: to any `which`, a full path to a stand-in
    /// that is a file of the world, or to nothing (so not one in `bin`, which on Unix is a
    /// link); to anything else, a path in the world.
    fn runtimes_are_stand_ins(&self, wrong: &mut Vec<String>) {
        let fake = self.root.join("fake");
        let mut answers = rules(&fake.join("mise.rules"), &[1]);
        // What it prints when no rule is for the question.
        answers.push((String::new(), "mise.stdout".to_string()));
        let home = self.home().display().to_string();
        for (text, file) in answers {
            let asked = text.contains("which")
                || NEVER
                    .iter()
                    .chain(&["python", "python3"])
                    .any(|tool| format!("-C {home} which {tool}").contains(&text));
            // (Refused already, for any stand-in.)
            if !self.holds(&fake.join(&file)) {
                continue;
            }
            let answer = match std::fs::read(fake.join(&file)) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
                Err(_) => {
                    wrong.push(format!("mise's answer to {text:?} cannot be read"));
                    continue;
                }
            };
            // Line by line, and what a line quotes (an answer in JSON) by itself.
            for part in String::from_utf8_lossy(&answer)
                .split(['\n', '"'])
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                let path = Path::new(part);
                let there = path.symlink_metadata().is_ok();
                let fine = if asked {
                    self.holds(path) && (!there || is_stand_in(path))
                } else {
                    !(rooted(path) || climbs(path))
                        || self.is_its_stand_in(path)
                        || self.holds(path)
                };
                if !fine {
                    wrong.push(format!(
                        "mise would answer {text:?} with {}, which is no stand-in in the world",
                        self.named(path)
                    ));
                }
            }
        }
    }

    /// Links anywhere in the world that lead out of it, but for the stand-ins and the
    /// programs admitted (and what is neither a link nor what it seems, on Windows).
    fn links_out(&self, dir: &Path, wrong: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            wrong.push(format!("{} cannot be looked at", self.named(dir)));
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let Ok(meta) = path.symlink_metadata() else {
                wrong.push(format!("{} cannot be looked at", self.named(&path)));
                continue;
            };
            let facts = EntryFacts::of(&meta);
            match listed_as(facts) {
                Listed::Directory => self.links_out(&path, wrong),
                Listed::Link => {
                    if !stays(&self.root, &path) && !is_stand_in(&path) && !self.is_admitted(&path)
                    {
                        wrong.push(format!("{} leads out of the world", self.named(&path)));
                    }
                }
                Listed::Special(_) if facts.attributes != 0 => {
                    wrong.push(format!("{} may lead anywhere", self.named(&path)));
                }
                Listed::File | Listed::Special(_) => {}
            }
        }
    }

    /// On Windows a program named without a path is looked for beside the program that starts
    /// it, in the directory that one was started in and in the system's directories, all
    /// before `PATH`.
    fn found_before_path(&self, command: &Command, wrong: &mut Vec<String>) {
        let beside = Path::new(command.get_program()).parent();
        let mut dirs: Vec<PathBuf> = [beside, command.get_current_dir()]
            .into_iter()
            .flatten()
            .map(Path::to_path_buf)
            .collect();
        if let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) {
            dirs.extend([system.join("System32"), system.join("System"), system]);
        }
        for dir in dirs {
            for name in NEVER.iter().chain(&["jq"]) {
                for file in [format!("{name}.exe"), format!("{name}.cmd")] {
                    let found = dir.join(&file);
                    if found.is_file() && !self.is_its_stand_in(&found) {
                        wrong.push(format!("{file} would be found before PATH"));
                    }
                }
            }
        }
    }

    /// `path` as it is said: from the world's root, with `/`.
    fn named(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// What `World::list` says of a file here that is the stand-in, or a link to the one this
    /// tree was built with: not where it is or what is in it, which differ between systems and
    /// between builds. (A link to a stand-in in the world is listed as the link it is.)
    pub(super) fn as_stand_in(&self, path: &Path) -> Option<Content> {
        let it = self.starts_from_nothing()
            && match path.read_link() {
                Ok(target) => target == Path::new(FAKE),
                Err(_) => is_stand_in(path),
            };
        it.then(|| Content::Special("the stand-in".to_string()))
    }
}

/// `text` as a generation's name, `<20 hex digits>` or `<20 hex digits>-<8 hex digits>`.
fn generation(text: &str) -> Option<(&str, Option<&str>)> {
    let hex = |text: &str, length: usize| {
        text.len() == length
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    match text.split_once('-') {
        Some((key, random)) => (hex(key, 20) && hex(random, 8)).then_some((key, Some(random))),
        None => hex(text, 20).then_some((text, None)),
    }
}

impl Seen {
    /// The same, with each generation's name made `<KEY n>` or `<KEY n>-<RANDOM n>`, numbered
    /// as they first appear in the order of the paths: in paths, links, contents, calls and
    /// what was printed. A key is made of the runtime's path, so two worlds never share one.
    /// (Two generations in one directory are in the order of their random names: a case that
    /// compares two worlds with more than one needs another way to number them.)
    /// And mise's `which` questions are put in one order among themselves: who asks them all at
    /// once gets no fixed one.
    pub fn without_keys(self) -> Seen {
        let mut keys: Vec<String> = Vec::new();
        let mut randoms: Vec<String> = Vec::new();
        let mut names: Vec<(String, String)> = Vec::new();
        let number = |known: &mut Vec<String>, text: &str| {
            known.iter().position(|one| one == text).unwrap_or_else(|| {
                known.push(text.to_string());
                known.len() - 1
            }) + 1
        };
        for part in self.state.keys().flat_map(|path| path.split('/')) {
            let Some((key, random)) = generation(part) else {
                continue;
            };
            let mut called = format!("<KEY {}>", number(&mut keys, key));
            if let Some(random) = random {
                called.push_str(&format!("-<RANDOM {}>", number(&mut randoms, random)));
            }
            if !names.iter().any(|(name, _)| name == part) {
                names.push((part.to_string(), called));
            }
        }
        // The longer name first: a key is the beginning of the name with a random part.
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        let bytes = |text: &[u8]| -> Vec<u8> {
            let mut out = Vec::with_capacity(text.len());
            let mut at = 0;
            while at < text.len() {
                let alone = |name: &str| {
                    let word = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_alphanumeric);
                    text[at..].starts_with(name.as_bytes())
                        && !(at > 0 && word(text.get(at - 1)))
                        && !word(text.get(at + name.len()))
                };
                match names.iter().find(|(name, _)| alone(name)) {
                    Some((name, called)) => {
                        out.extend_from_slice(called.as_bytes());
                        at += name.len();
                    }
                    None => {
                        out.push(text[at]);
                        at += 1;
                    }
                }
            }
            out
        };
        let text = |text: &str| String::from_utf8(bytes(text.as_bytes())).unwrap();
        let mut calls: std::collections::BTreeMap<String, String> = self
            .calls
            .iter()
            .map(|(name, lines)| (name.clone(), text(lines)))
            .collect();
        if let Some(asked) = calls.get_mut("mise") {
            let which = |line: &&str| line.split('\t').any(|word| word == "which");
            let mut sorted: Vec<&str> = asked.lines().filter(which).collect();
            sorted.sort_unstable();
            let mut sorted = sorted.into_iter();
            *asked = asked
                .lines()
                .map(|line| {
                    if which(&line) {
                        sorted.next().unwrap()
                    } else {
                        line
                    }
                })
                .map(|line| format!("{line}\n"))
                .collect();
        }
        Seen {
            code: self.code,
            out: text(&self.out),
            err: text(&self.err),
            hand_back: text(&self.hand_back),
            calls,
            state: self
                .state
                .iter()
                .map(|(path, (content, mode))| {
                    let content = match content {
                        Content::File(held) => Content::File(bytes(held)),
                        Content::Link(target) => Content::Link(text(target)),
                        other => other.clone(),
                    };
                    (text(path), (content, *mode))
                })
                .collect(),
        }
    }
}
