//! `ws backup`: restic, with this host's preferences (`backup.toml`) (stage 2.6a). Restic
//! owns repositories, encryption, snapshots, backup and restore; `ws` builds its argument
//! list and runs `mise -C <home> exec restic -- <ws> _restic <the pinned restic> <options>
//! <action>`, its guard between mise and restic (below).
//!
//! **The repository** (the owner's decisions L11, L20, O.1). Its sources are `repository`
//! in `backup.toml`, `RESTIC_REPOSITORY` and `RESTIC_REPOSITORY_FILE`. An empty value is no
//! source (restic treats an empty variable as unset); a value of spaces is one, passed on
//! as it is. Exactly one is required: none is the Python's refusal, more than one is
//! refused naming the sources, never their values. The repository goes to restic in its
//! environment, never in its argument list: from the file, `RESTIC_REPOSITORY` is set for
//! restic to it (`~` expanded); from the environment, restic inherits it (`~` expanded as
//! the Python did). An environment is not secret from every other process; this only keeps
//! the repository out of the argument list, which every local user can read. `ws` never
//! prints or records a password, a password file's contents or a repository's value (its
//! guard compares a repository's SHA-256, never shows it);
//! `--password-file <path>` from the file is passed as the Python passed it (a path is not
//! a secret). No persistent environment is changed.
//!
//! **The file** is read as TOML 1.1 (the Python read 1.0: `\e` and `\xHH` escapes, newlines
//! in inline tables and a trailing comma there, and seconds left out of a time are accepted
//! here, refused there). A file that is there but cannot be looked at or read is refused
//! (2), never taken for an absent one. What cannot be parsed is refused (2), saying where
//! (line and column) and, only when the parser's message is one of its fixed descriptions,
//! what kind of error; never the file's text, nor words the parser formed from it.
//!
//! **`run`**: every path must be absolute after `~` is expanded (L12): a relative one is
//! refused rather than taken from wherever `ws` was started.
//!
//! **`restore --target`** (L13, O.2): `~` is expanded and a relative target is taken from
//! the current directory. Refused (status 2) before restic starts: an extended or device
//! form on Windows (`\\?\`, `\\.\`: never translated into another destination); a final
//! component that is a symbolic link (one that leads nowhere included), a junction or
//! another reparse point, with or without a trailing separator; anything but a plain empty
//! directory; an absent target whose parent is not a directory. An absent one is made by
//! `ws` (private on Unix, exclusively: one that appears first is not used). Links higher up
//! the path are followed; the destination they lead to is said before restic starts, and
//! must be the same directory (by identity) as the target checked. Immediately before
//! mise is started, the target is looked at again: still not a link, still that directory,
//! still empty (mise and the guard then run before restic does, and nothing looks again
//! after them). restic then gets `--overwrite never --verify`. A restore that fails leaves
//! the target and what was restored. What remains: between the last look and restic's own
//! use of the path (mise's start and the guard's among it), another process that can write
//! there (of the same user, or of anyone the permissions of an existing target or of the
//! directories above it let in: they are not checked) could put something else there; these
//! checks narrow that, they are not a sandbox, and `--overwrite never` does not establish
//! that the destination is the one intended. A target `ws` made is left whatever happens
//! next. Where `ws` itself refuses after making it (it changed, or has no ordinary form), or
//! cannot start mise, it says it made it; a refusal of the guard's, or mise's or restic's
//! own failure, comes from another process and does not say so.
//!
//! **mise's own environment** (the owner's correction on #244, item 1). restic is started
//! through `mise -C <home> exec restic --`, and mise sets what the home's configuration
//! names in `[env]` over what it inherits (by its source, 2026.12.0). So restic is not
//! started by mise directly: mise starts this program's guard (`ws _restic`, internal), in
//! the environment mise has resolved, and the guard holds that environment, the one restic
//! is then given unchanged, to the repository `ws` chose: the same variable, the same value
//! (compared by SHA-256, handed over in `WS_RESTIC_INTENT`, never the value), and no other
//! source; a value mise replaced, a source it added, took away, emptied or exchanged is
//! refused (2) and restic is never started. The restic the guard runs is the one mise
//! names when asked of the restic tool alone (`mise -C <home> which --tool restic restic`,
//! asked first: the configuration's version of that tool, and no other tool's program of
//! that name), by its path, never found by a search of `PATH`, and only if its directory
//! is on the `PATH` mise resolved (which shows that the directory is on it, not that mise
//! put it there). What is said names variables, never values, and does not claim to know
//! what changed them.
//!
//! **`verify`** restores into a directory of its own (`core::owned`), with `--verify`, and
//! removes it once restic has ended (O.3). Restic's nonzero status is kept; when restic
//! succeeded and the removal kept something, the status is 1 and what was kept is said.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

use super::args::{self, Namespace, Parsed, Value};
use crate::core::delegate::{self, Step};
use crate::core::owned::{self, OwnedDir};
use crate::core::{fs, paths, process};
use crate::records::show::{self, NL};
use crate::workspace::discover;

pub const TEMPLATE: &str =
    "# Per-host backup settings. No backup runs until you configure and invoke it.
# Use RESTIC_REPOSITORY / RESTIC_PASSWORD_COMMAND / RESTIC_PASSWORD_FILE, or set
# repository and password_file below. Keep passwords out of this file.
# repository = \"/path/to/backup-repository\"
# password_file = \"~/.config/restic/password\"
# Select the notes, preferences and working directories you want protected.
paths = []
# paths = [\"~/.nb\", \"~/.config/workstation\", \"~/projects/my-project\"]
exclude = [\"node_modules\", \".venv\", \"__pycache__\"]
";

const NOT_NEW_OR_EMPTY: &str = "restore target must be a new or empty directory";

pub fn main(words: &[OsString]) -> ExitCode {
    let namespace = match args::backup(words) {
        Parsed::Namespace(namespace) => namespace,
        Parsed::Exit {
            code,
            stdout,
            stderr,
        } => return super::answered(code, &stdout, &stderr),
    };
    let action = namespace.text("action").unwrap_or_default().to_string();
    if action == "config" {
        return config();
    }
    let settings = match Settings::read() {
        Ok(settings) => settings,
        Err(why) => return show::die(&why, 2),
    };
    let text = |dest: &str| namespace.text(dest).unwrap_or_default().to_string();
    match action.as_str() {
        "run" => run(&settings, namespace.flag("dry_run")),
        "init" => restic(&settings, &["init".into()]),
        "snapshots" => {
            let mut more: Vec<OsString> = vec!["snapshots".into()];
            if namespace.flag("json") {
                more.push("--json".into());
            }
            restic(&settings, &more)
        }
        "ls" => restic(
            &settings,
            &["ls".into(), "--".into(), text("snapshot").into()],
        ),
        "check" => {
            let mut more: Vec<OsString> = vec!["check".into()];
            if namespace.flag("read_data") {
                more.push("--read-data".into());
            }
            restic(&settings, &more)
        }
        "verify" => verify(&settings, &text("snapshot"), &includes(&namespace)),
        "restore" => restore(
            &settings,
            &text("snapshot"),
            &text("target"),
            &includes(&namespace),
        ),
        other => show::die(&format!("no backup action {other:?}"), 2),
    }
}

/// `--include <pattern>` for each pattern given.
fn includes(namespace: &Namespace) -> Vec<OsString> {
    match namespace.get("include") {
        Value::List(patterns) => patterns
            .iter()
            .flat_map(|pattern| [OsString::from("--include"), OsString::from(pattern)])
            .collect(),
        _ => Vec::new(),
    }
}

fn config_file() -> Result<PathBuf, String> {
    paths::config_dir()
        .map(|dir| dir.join("backup.toml"))
        .map_err(|error| error.to_string())
}

/// `ws backup config`: the template written (private, in a private directory) when there
/// is no file, then the person's editor on it.
fn config() -> ExitCode {
    let path = match config_file() {
        Ok(path) => path,
        Err(why) => return show::die(&why, 2),
    };
    // The template is written only where nothing at all is at that path: a file (or a link)
    // that is there but cannot be looked at or read is never written over.
    let absent = match path.symlink_metadata() {
        Ok(_) => false,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) => {
            return show::die(&format!("could not look at {}: {error}", path.display()), 2);
        }
    };
    if absent {
        let parent = path.parent().unwrap_or(Path::new("."));
        if let Err(error) = fs::private_dir(parent) {
            return show::die(&format!("could not make {}: {error}", parent.display()), 2);
        }
        if let Err(error) = fs::atomic_write(&path, TEMPLATE.as_bytes(), Some(fs::PRIVATE)) {
            return show::die(&format!("could not write {}: {error}", path.display()), 2);
        }
    }
    match crate::ui::edit_ending(&[path], None, NL) {
        Some(status) => process::exit_code(status),
        None => ExitCode::from(process::NOT_FOUND),
    }
}

/// Which of restic's repository variables names the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// `RESTIC_REPOSITORY`: the repository itself.
    Repository,
    /// `RESTIC_REPOSITORY_FILE`: a file holding it.
    RepositoryFile,
}

impl Source {
    pub fn variable(self) -> &'static str {
        match self {
            Source::Repository => "RESTIC_REPOSITORY",
            Source::RepositoryFile => "RESTIC_REPOSITORY_FILE",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Source::Repository => "repository",
            Source::RepositoryFile => "repository-file",
        }
    }

    fn from_word(word: &str) -> Option<Source> {
        match word {
            "repository" => Some(Source::Repository),
            "repository-file" => Some(Source::RepositoryFile),
            _ => None,
        }
    }
}

/// The repository restic is to be given: through which variable, its value (a repository,
/// or a repository file's path), and whether ws sets it for restic (from `backup.toml`, or
/// `~` expanded) or restic inherits it as it is.
#[derive(Debug, PartialEq)]
struct Repository {
    source: Source,
    value: OsString,
    set: bool,
}

/// What `backup.toml` and the environment say, checked.
struct Settings {
    repository: Repository,
    /// Restic's options before the action: `--password-file <path>`, when the file names one.
    options: Vec<OsString>,
    paths: Vec<String>,
    exclude: Vec<String>,
}

impl Settings {
    fn read() -> Result<Settings, String> {
        let path = config_file()?;
        let table = if present(&path)? {
            parse(&path)?
        } else {
            toml::Table::new()
        };
        for key in ["repository", "password_file"] {
            if table.get(key).is_some_and(|value| !value.is_str()) {
                return Err(format!("backup.toml: {key} must be a string"));
            }
        }
        let from_file = table
            .get("repository")
            .and_then(toml::Value::as_str)
            .filter(|value| !value.is_empty());
        let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let repository = choose(
            from_file,
            variable("RESTIC_REPOSITORY"),
            variable("RESTIC_REPOSITORY_FILE"),
            &path,
        )?;
        let mut options = Vec::new();
        if let Some(file) = table
            .get("password_file")
            .and_then(toml::Value::as_str)
            .filter(|value| !value.is_empty())
        {
            options.push("--password-file".into());
            options.push(as_python_writes(&expanded(file)?).into_os_string());
        }
        let texts = |key: &str| -> Result<Vec<String>, String> {
            match table.get(key) {
                None => Ok(Vec::new()),
                Some(toml::Value::Array(items)) => items
                    .iter()
                    .map(|item| item.as_str().map(str::to_string).ok_or(()))
                    .collect::<Result<_, _>>()
                    .map_err(|()| format!("backup.toml: {key} must be an array of strings")),
                Some(_) => Err(format!("backup.toml: {key} must be an array of strings")),
            }
        };
        Ok(Settings {
            repository,
            options,
            paths: texts("paths")?,
            exclude: texts("exclude")?,
        })
    }
}

/// The one repository source, or why not: none, or more than one (named, never shown).
fn choose(
    from_file: Option<&str>,
    variable: Option<OsString>,
    repository_file: Option<OsString>,
    path: &Path,
) -> Result<Repository, String> {
    let mut sources = Vec::new();
    if from_file.is_some() {
        sources.push(format!("repository in {}", path.display()));
    }
    if variable.is_some() {
        sources.push("RESTIC_REPOSITORY".to_string());
    }
    if repository_file.is_some() {
        sources.push("RESTIC_REPOSITORY_FILE".to_string());
    }
    if sources.len() > 1 {
        return Err(format!(
            "a repository is named in more than one place ({}): name it in one only",
            sources.join(" and ")
        ));
    }
    let set = |value: OsString| Repository {
        source: Source::Repository,
        value,
        set: true,
    };
    match (from_file, variable, repository_file) {
        (Some(value), _, _) => Ok(set(tilde_expanded(value)?)),
        (None, Some(value), _) => Ok(match value.to_str() {
            Some(text) if text.starts_with('~') => set(tilde_expanded(text)?),
            _ => Repository {
                source: Source::Repository,
                value,
                set: false,
            },
        }),
        (None, None, Some(value)) => Ok(Repository {
            source: Source::RepositoryFile,
            value,
            set: false,
        }),
        (None, None, None) => {
            Err("choose a repository with ws backup config, or set RESTIC_REPOSITORY".into())
        }
    }
}

/// A repository as the Python passed it: `~`, `~/` and `~\` expanded when it begins with
/// `~` (as a path, so written as Python writes one), else the text as it is.
fn tilde_expanded(value: &str) -> Result<OsString, String> {
    tilde_expanded_from(value, home)
}

fn tilde_expanded_from(
    value: &str,
    home: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<OsString, String> {
    Ok(if value.starts_with('~') {
        as_python_writes(&expanded_from(value, home)?).into_os_string()
    } else {
        OsString::from(value)
    })
}

/// mise's `~/x` spelling as a path (`~`, `~/…`, `~\…`; `~name` is not expanded). The home
/// is looked up only when it is needed, and a home that cannot be found is an error, never
/// an empty path.
fn expanded(value: &str) -> Result<PathBuf, String> {
    expanded_from(value, home)
}

fn expanded_from(
    value: &str,
    home: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
        Ok(crate::dotfiles::model::expand(value, &home()?))
    } else {
        Ok(PathBuf::from(value))
    }
}

fn home() -> Result<PathBuf, String> {
    paths::home().map_err(|error| error.to_string())
}

/// A path as Python's `str(Path(...))` writes it: no `.` parts, no repeated or trailing
/// separator (and on Windows, `\` between parts).
fn as_python_writes(path: &Path) -> PathBuf {
    let parts: PathBuf = path
        .components()
        .filter(|part| !matches!(part, Component::CurDir))
        .collect();
    if parts.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        parts
    }
}

/// Whether `backup.toml` is there: only a genuine absence is "no", for which nothing at
/// all is at the path (a link that leads nowhere is there, and refused). Anything that
/// stops it being looked at is a refusal, never taken for an absence: otherwise a file that
/// cannot be read would let the environment's repository be used instead.
fn present(path: &Path) -> Result<bool, String> {
    match std::fs::metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match path.symlink_metadata() {
                Err(again) if again.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Ok(_) => Err(format!(
                    "{} is a link that leads nowhere: it cannot be read",
                    path.display()
                )),
                Err(again) => Err(format!("could not look at {}: {again}", path.display())),
            }
        }
        Err(error) => Err(format!("could not look at {}: {error}", path.display())),
    }
}

/// What the TOML parser's fixed descriptions of a syntax error are (toml 0.9.12,
/// toml_parser 1.1.7): the only words of its message ever shown, and only when the message
/// begins with exactly one of them. A message built from the file (a key, a value) is never
/// shown: then only the line and column are said.
const TOML_CATEGORIES: &[&str] = &[
    "cannot recurse further; max recursion depth met",
    "carriage return must be followed by newline",
    "duplicate key",
    "extra `=`",
    "extra assignment between key-value pairs",
    "extra comma in array",
    "extra comma in inline table",
    "integers with a radix cannot be signed",
    "invalid boolean",
    "invalid comment character",
    "invalid hexadecimal number",
    "invalid inline table element",
    "invalid integer number",
    "invalid key-value pair",
    "invalid string",
    "invalid unquoted key",
    "invalid value",
    "keys cannot be multi-line basic strings",
    "keys cannot be multi-line literal strings",
    "key with no value",
    "`_` may only go between digits",
    "missing array opening",
    "missing assignment between key-value pairs",
    "missing comma between array elements",
    "missing comma between key-value pairs",
    "missing comment start",
    "missing escaped value",
    "missing inline table opening",
    "missing key for inline table element",
    "missing opening quote",
    "missing table open",
    "missing value",
    "missing value for key",
    "radix must be lowercase",
    "recursion limit",
    "redundant integer number prefix",
    "redundant numeric sign",
    "string values must be quoted",
    "too few unicode value digits",
    "unclosed array",
    "unclosed array table",
    "unclosed inline table",
    "unclosed table",
    "unexpected content",
    "unexpected content between comment and newline",
    "unexpected `=` in array",
    "unexpected key or value",
    "unexpected leading zero",
    "unexpected sign",
    "unquoted keys cannot be empty",
];

/// The kind of a TOML error, when its message begins with one of the parser's fixed
/// descriptions (its first part, before what was expected); else none.
fn toml_category(message: &str) -> Option<&'static str> {
    let first = message.split(", expected").next().unwrap_or("").trim();
    if let Some(known) = TOML_CATEGORIES.iter().find(|known| **known == first) {
        return Some(known);
    }
    [
        "invalid date",
        "invalid time",
        "invalid offset",
        "invalid datetime",
    ]
    .iter()
    .any(|prefix| first == *prefix || first == format!("{prefix}-time"))
    .then_some("invalid date or time")
}

/// `backup.toml` read, or why not: the file named, and where and what kind of thing is
/// wrong in it, never any of its text (it may hold a credential), nor any of the parser's
/// words but its fixed descriptions.
fn parse(path: &Path) -> Result<toml::Table, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|error| {
        format!(
            "{} is not UTF-8 text (at byte {})",
            path.display(),
            error.utf8_error().valid_up_to()
        )
    })?;
    toml::from_str::<toml::Table>(&text).map_err(|error| {
        let at = error.span().map(|span| {
            // (On a character's boundary: slicing inside one would panic, and a panic's
            // message would show the file's text.)
            let mut start = span.start.min(text.len());
            while !text.is_char_boundary(start) {
                start -= 1;
            }
            let before = &text[..start];
            let line = before.matches('\n').count() + 1;
            let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
            format!(" at line {line}, column {column}")
        });
        let kind = toml_category(error.message())
            .map(|kind| format!(" ({kind})"))
            .unwrap_or_default();
        format!(
            "{} is not valid TOML{}{kind}",
            path.display(),
            at.unwrap_or_default(),
        )
    })
}

/// The name of `ws`'s own step between mise and restic (the owner's decision on #244,
/// item 1). Internal: in no usage text, completion or catalogue, and refused without
/// `INTENT`.
pub const GUARD: &str = "_restic";

/// How `ws` tells its guard which repository it chose: `<repository|repository-file>:` and
/// the SHA-256 of the value, never the value (which is in restic's own variable already).
const INTENT: &str = "WS_RESTIC_INTENT";

/// What starts restic: the pinned restic (mise's own answer to `mise -C <home> which
/// --tool restic restic`, the restic tool its configuration pins, never a search of a
/// `PATH`), and this program,
/// whose guard `mise -C <home> exec restic --` starts in the environment it has resolved.
struct Runner {
    restic: PathBuf,
    me: PathBuf,
}

impl Runner {
    /// Asks mise where the pinned restic is. Said, with 127 (a program that cannot be
    /// started): mise not started, or naming no restic. mise's own words on stderr are its.
    fn find() -> Result<Runner, (String, u8)> {
        let argv = process::mise_argv(["which", "--tool", "restic", "restic"])
            .map_err(|error| (error.to_string(), 2))?;
        let out = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::inherit())
            .output()
            .map_err(|error| (format!("could not start mise: {error}"), process::NOT_FOUND))?;
        if ended_by_an_interrupt(out.status) {
            return Err((String::new(), INTERRUPTED));
        }
        let named = String::from_utf8(out.stdout)
            .ok()
            .and_then(|text| text.lines().next().map(|line| PathBuf::from(line.trim())))
            .filter(|path| path.is_absolute() && is_restic(path));
        let restic = match (out.status.success(), named) {
            (true, Some(restic)) => restic,
            _ => {
                return Err((
                    "mise names no restic for this home (mise -C ~ which --tool restic \
                     restic): is restic installed (mise -C ~ install)?"
                        .into(),
                    process::NOT_FOUND,
                ));
            }
        };
        let me = std::env::current_exe().map_err(|error| (error.to_string(), 1))?;
        Ok(Runner { restic, me })
    }

    /// `mise -C <home> exec restic -- <this program> _restic <the pinned restic> <options>
    /// <more>`, with the repository ws chose in restic's variable where ws sets it, and what
    /// it chose (`INTENT`) for the guard to hold the resolved environment to.
    fn command(&self, settings: &Settings, more: &[OsString]) -> Result<Command, String> {
        let mut argv: Vec<OsString> = vec![
            "exec".into(),
            "restic".into(),
            "--".into(),
            self.me.clone().into_os_string(),
            GUARD.into(),
            self.restic.clone().into_os_string(),
        ];
        argv.extend(settings.options.iter().cloned());
        argv.extend(more.iter().cloned());
        let argv = process::mise_argv(argv).map_err(|error| error.to_string())?;
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        let repository = &settings.repository;
        if repository.set {
            command.env(repository.source.variable(), &repository.value);
        }
        command.env(
            INTENT,
            format!("{}:{}", repository.source.word(), digest(&repository.value)),
        );
        Ok(command)
    }
}

/// `Runner::find`'s answer when mise was ended by an interrupt: an observed cancellation.
const INTERRUPTED: u8 = 130;

/// Whether a program was ended by an interrupt: SIGINT on Unix; on Windows the status a
/// console program gets when Ctrl-C ends it (`STATUS_CONTROL_C_EXIT`). (On Windows the
/// console's handler runs on a thread of its own, which may not yet have noted the
/// interrupt when mise's end is seen: this does not wait for it.)
fn ended_by_an_interrupt(status: std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal() == Some(libc::SIGINT)
    }
    #[cfg(windows)]
    {
        status.code() == Some(-1_073_741_510) // 0xC000013A
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = status;
        false
    }
}

/// The SHA-256 of a value, in hex.
fn digest(value: &OsStr) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(value.as_encoded_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A file named as restic is (`restic`, `restic.exe` on Windows).
fn is_restic(path: &Path) -> bool {
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or("");
    if cfg!(windows) {
        name.eq_ignore_ascii_case("restic.exe")
    } else {
        name == "restic"
    }
}

fn restic(settings: &Settings, more: &[OsString]) -> ExitCode {
    let (watch, runner) = match watched_find() {
        Ok(found) => found,
        Err(status) => return status,
    };
    match runner.command(settings, more) {
        Ok(command) => delegate::hand_over_under(watch, command, Path::new("mise"), ""),
        Err(why) => show::die(&why, 2),
    }
}

/// mise asked where the pinned restic is, under a watch held until restic is handed over
/// (the owner's item 4 on #244): an interrupt while mise answers (one that ends it included)
/// is an observed cancellation, 130, and nothing is made or started after it. Without the
/// watch in place, nothing is asked or started.
fn watched_find() -> Result<(delegate::Watch, Runner), ExitCode> {
    let watch = match delegate::Watch::start() {
        Ok(watch) => watch,
        Err(Step::NotWatched(error)) => {
            return Err(show::die(
                &delegate::not_watched(&error, Path::new("mise")),
                1,
            ));
        }
        Err(other) => return Err(show::die(&format!("{other:?}"), 1)),
    };
    let found = Runner::find();
    if watch.seen() || matches!(found, Err((_, INTERRUPTED))) {
        return Err(ExitCode::from(INTERRUPTED));
    }
    match found {
        Ok(runner) => Ok((watch, runner)),
        Err((why, code)) => Err(show::die(&why, code)),
    }
}

/// `ws _restic <the pinned restic> <its arguments…>`: run by mise (`mise exec restic --`)
/// in the environment it has resolved for restic, which is the environment restic is then
/// given, unchanged but for `INTENT` taken out. Before restic is started (status 2 and
/// nothing started otherwise): the environment must name the repository `ws` chose, in the
/// variable it chose, with the same value (by SHA-256), and no other; and the restic must
/// be the pinned one `ws` was told of, a program named as restic whose directory is on this
/// `PATH`. It is never looked for on `PATH`. On Unix this process then becomes it.
pub fn guard(words: &[OsString]) -> ExitCode {
    let not_started = |why: String| show::die(&format!("{why}: restic was not started"), 2);
    let Some((source, hash)) = std::env::var(INTENT).ok().and_then(|intent| {
        let (word, hash) = intent.split_once(':')?;
        Some((Source::from_word(word)?, hash.to_string()))
    }) else {
        return not_started(format!(
            "ws {GUARD} is ws backup's own step between mise and restic, and is not run by \
             itself"
        ));
    };
    let Some((restic, rest)) = words.split_first() else {
        return not_started(format!("ws {GUARD}: no restic named"));
    };
    let restic = PathBuf::from(restic);
    if let Err(why) = pinned(&restic, std::env::var_os("PATH").as_deref()) {
        return not_started(why);
    }
    let variable = |source: Source| std::env::var_os(source.variable());
    if let Err(why) = effective(
        source,
        &hash,
        variable(Source::Repository).as_deref(),
        variable(Source::RepositoryFile).as_deref(),
    ) {
        return not_started(why);
    }
    let mut command = Command::new(&restic);
    command.args(rest).env_remove(INTENT);
    delegate::hand_over(command, &restic)
}

/// The restic to run is the pinned one: absolute, named as restic, a file that can be run,
/// in a directory on the `PATH` mise resolved (as the same directory, its links followed).
fn pinned(restic: &Path, path: Option<&OsStr>) -> Result<(), String> {
    if !restic.is_absolute() || !is_restic(restic) {
        return Err(format!(
            "{} is not the pinned restic's path mise named",
            restic.display()
        ));
    }
    // (Windows has no mode to run by: a file named `restic.exe` is the program.)
    let runnable = cfg!(windows) || crate::core::fs::is_executable(restic);
    if !restic.is_file() || !runnable {
        return Err(format!(
            "{} is not a program that can be run",
            restic.display()
        ));
    }
    let home = restic
        .parent()
        .and_then(|dir| dir.canonicalize().ok())
        .ok_or_else(|| format!("{}'s directory cannot be looked at", restic.display()))?;
    let on_path = std::env::split_paths(path.unwrap_or_default())
        .filter_map(|dir| dir.canonicalize().ok())
        .any(|dir| dir == home);
    if !on_path {
        return Err(format!(
            "the pinned restic ({}) is not on the PATH mise resolved for it",
            restic.display()
        ));
    }
    Ok(())
}

/// The repository the resolved environment names is the one `ws` chose: in the variable
/// it chose, with a value whose SHA-256 is `hash`, and no second source; empty values are
/// no source. What is said names variables, never values, and does not claim to know what
/// changed them (mise sets its configured environment between `ws` and restic).
pub fn effective(
    source: Source,
    hash: &str,
    repository: Option<&OsStr>,
    repository_file: Option<&OsStr>,
) -> Result<(), String> {
    fn present(value: Option<&OsStr>) -> Option<&OsStr> {
        value.filter(|value| !value.is_empty())
    }
    let after = "after ws chose it (mise sets its configured environment in between)";
    match (present(repository), present(repository_file)) {
        (Some(_), Some(_)) => Err(format!(
            "restic would be given two repositories, RESTIC_REPOSITORY and \
             RESTIC_REPOSITORY_FILE: a second was added {after}"
        )),
        (None, None) => Err(format!(
            "restic would be given no repository: {} was taken away or emptied {after}",
            source.variable()
        )),
        (Some(_), None) if source == Source::RepositoryFile => Err(format!(
            "restic would be given RESTIC_REPOSITORY in place of RESTIC_REPOSITORY_FILE, \
             changed {after}"
        )),
        (None, Some(_)) if source == Source::Repository => Err(format!(
            "restic would be given RESTIC_REPOSITORY_FILE in place of RESTIC_REPOSITORY, \
             changed {after}"
        )),
        (Some(value), None) | (None, Some(value)) if digest(value) != hash => Err(format!(
            "restic would be given another value of {} than ws chose: it was changed {after}",
            source.variable()
        )),
        _ => Ok(()),
    }
}

/// `ws backup run [--dry-run]`.
fn run(settings: &Settings, dry_run: bool) -> ExitCode {
    let expanded: Vec<PathBuf> = match settings.paths.iter().map(|path| expanded(path)).collect() {
        Ok(expanded) => expanded,
        Err(why) => return show::die(&why, 2),
    };
    let relative: Vec<String> = expanded
        .iter()
        .filter(|path| !path.is_absolute())
        .map(|path| path.display().to_string())
        .collect();
    if !relative.is_empty() {
        return show::die(
            &format!(
                "backup.toml: paths must be absolute or begin with ~ (relative: {})",
                relative.join(", ")
            ),
            2,
        );
    }
    let resolved: Vec<PathBuf> = expanded
        .iter()
        .map(|path| discover::resolve(path).unwrap_or_else(|| discover::resolve_loosely(path)))
        .collect();
    if resolved.is_empty() {
        return show::die("select backup paths with ws backup config", 2);
    }
    let missing: Vec<String> = resolved
        .iter()
        .filter(|path| !path.exists())
        .map(|path| path.display().to_string())
        .collect();
    if !missing.is_empty() {
        return show::die(
            &format!("backup paths are missing: {}", missing.join(", ")),
            2,
        );
    }
    let mut more: Vec<OsString> = vec!["backup".into()];
    if dry_run {
        more.push("--dry-run".into());
    }
    for pattern in &settings.exclude {
        more.push("--exclude".into());
        more.push(pattern.into());
    }
    more.push("--".into());
    more.extend(resolved.into_iter().map(PathBuf::into_os_string));
    restic(settings, &more)
}

/// `ws backup verify [snapshot] [--include …]`: a restore drill in a directory of its own.
fn verify(settings: &Settings, snapshot: &str, includes: &[OsString]) -> ExitCode {
    // In place before anything is asked, made or started, and held until the directory is
    // removed: a second Ctrl-C then does not stop the removal.
    let (watch, runner) = match watched_find() {
        Ok(found) => found,
        Err(status) => return status,
    };
    let dir = match OwnedDir::make("ws-restore-check-") {
        Ok(dir) => dir,
        Err(error) => {
            // (The Python's status for an error of the system here, as for every refusal.)
            return show::die(
                &format!("could not make a directory for the restore check: {error}"),
                2,
            );
        }
    };
    let mut more: Vec<OsString> = vec![
        "restore".into(),
        "--target".into(),
        dir.path().as_os_str().to_owned(),
        "--verify".into(),
    ];
    more.extend(includes.iter().cloned());
    more.push("--".into());
    more.push(snapshot.into());
    let command = match runner.command(settings, &more) {
        Ok(command) => command,
        Err(why) => {
            super::report(&dir.remove());
            return show::die(&why, 2);
        }
    };
    let status = match watch.run(command) {
        Ok(finished) => finished.status(),
        Err(Step::NotStarted(error)) => {
            show::warn(&format!("could not start mise: {error}"));
            i32::from(process::NOT_FOUND)
        }
        Err(Step::NotWatched(_)) => unreachable!("the watch is in place"),
        // An interrupt seen before mise would have started: nothing was started.
        Err(Step::Cancelled) => 130,
        Err(Step::NotWaited(error)) => {
            // restic may still be restoring into it: it is left as it is.
            show::warn(&format!(
                "could not wait for restic ({error}); it may still be running, and {} is kept",
                dir.path().display()
            ));
            return ExitCode::FAILURE;
        }
    };
    let cleanup = dir.remove();
    super::report(&cleanup);
    let status = if status == 0 && watch.seen() {
        130
    } else {
        status
    };
    drop(watch);
    if status == 0 && cleanup.complete() {
        let mut out = std::io::stdout().lock();
        let _ = write!(
            out,
            "Restore check passed; temporary restored files removed.{NL}"
        );
        let _ = out.flush();
    }
    delegate::leave(super::after_cleanup(status, &cleanup))
}

/// `ws backup restore <snapshot> --target <t> [--include …]`.
fn restore(settings: &Settings, snapshot: &str, target: &str, includes: &[OsString]) -> ExitCode {
    // restic is found, and its command line known to be makeable, before a target is made
    // for it.
    let (watch, runner) = match watched_find() {
        Ok(found) => found,
        Err(status) => return status,
    };
    if let Err(why) = runner.command(settings, &[]) {
        return show::die(&why, 2);
    }
    // No target is made after an interrupt.
    if watch.seen() {
        return ExitCode::from(INTERRUPTED);
    }
    let checked = match Target::check(target) {
        Ok(checked) => checked,
        Err(why) => return show::die(&why, 2),
    };
    {
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "Restoring into {}{NL}", checked.destination.display());
        let _ = out.flush();
    }
    let mut more: Vec<OsString> = vec![
        "restore".into(),
        "--target".into(),
        checked.destination.clone().into_os_string(),
        "--overwrite".into(),
        "never".into(),
        "--verify".into(),
    ];
    more.extend(includes.iter().cloned());
    more.push("--".into());
    more.push(snapshot.into());
    let command = match runner.command(settings, &more) {
        Ok(command) => command,
        Err(why) => return show::die(&why, 2),
    };
    if let Err(why) = checked.still_the_same() {
        return show::die(&checked.left(why), 2);
    }
    let after = checked.left(String::new());
    delegate::hand_over_under(watch, command, Path::new("mise"), after.trim_start())
}

/// A restore target, checked: the path as given (made absolute, trailing separators
/// taken off), the directory it is (by identity), and where its links lead.
#[derive(Debug)]
pub struct Target {
    pub given: PathBuf,
    pub destination: PathBuf,
    identity: owned::Identity,
    /// `ws` made it (it was absent).
    made: bool,
}

impl Target {
    /// The checks the module describes, and an absent target made. Everything refused is
    /// said with status 2 by the caller.
    pub fn check(target: &str) -> Result<Target, String> {
        if cfg!(windows) {
            let slashed = target.replace('/', "\\");
            if [r"\\?\", r"\\.\", r"\??\"]
                .iter()
                .any(|form| slashed.starts_with(form))
            {
                return Err(format!(
                    "restore target {target}: an extended or device path (\\\\?\\, \\\\.\\) \
                     is not accepted; give the directory in its ordinary form"
                ));
            }
        }
        let expanded = expanded(target)?;
        let absolute = if expanded.is_absolute() {
            expanded
        } else {
            std::env::current_dir()
                .map_err(|error| format!("the current directory: {error}"))?
                .join(expanded)
        };
        // The path's parts: a trailing separator is not one, so the final component is
        // looked at as itself (a trailing separator would make the system follow a link).
        let given: PathBuf = absolute.components().collect();
        let (identity, made_here) = match given.symlink_metadata() {
            Ok(meta) if is_link(&meta) => {
                return Err(format!(
                    "restore target {} is a link (a symbolic link, junction or other reparse \
                     point): give the directory itself",
                    given.display()
                ));
            }
            Ok(meta) if meta.is_dir() => {
                if !empty(&given)? {
                    return Err(NOT_NEW_OR_EMPTY.into());
                }
                let identity = owned::identity(&given)
                    .map_err(|error| format!("restore target {}: {error}", given.display()))?;
                (identity, false)
            }
            Ok(_) => return Err(NOT_NEW_OR_EMPTY.into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (made(&given)?, true),
            Err(error) => return Err(format!("restore target {}: {error}", given.display())),
        };
        let left = |why: String| left_note(why, &given, made_here);
        let destination = discover::resolve(&given).ok_or_else(|| {
            left(format!(
                "restore target {}: where it leads could not be established",
                given.display()
            ))
        })?;
        if cfg!(windows) && destination.to_string_lossy().starts_with(r"\\?\") {
            return Err(left(format!(
                "restore target {} leads to {}, which has no ordinary Windows form",
                given.display(),
                destination.display()
            )));
        }
        let checked = Target {
            given,
            destination,
            identity,
            made: made_here,
        };
        checked.still_the_same().map_err(|why| checked.left(why))?;
        Ok(checked)
    }

    /// `why`, with a word on the target when `ws` made it for this restore: it is left,
    /// empty (nothing is removed automatically).
    pub fn left(&self, why: String) -> String {
        left_note(why, &self.given, self.made)
    }

    /// Looked at again: the target still not a link, still the directory checked, still
    /// empty, and the destination still that directory.
    pub fn still_the_same(&self) -> Result<(), String> {
        let changed = || {
            format!(
                "restore target {} changed while it was checked: nothing was restored",
                self.given.display()
            )
        };
        let meta = self.given.symlink_metadata().map_err(|_| changed())?;
        if is_link(&meta) || !meta.is_dir() {
            return Err(changed());
        }
        if owned::identity(&self.given).ok() != Some(self.identity)
            || owned::identity(&self.destination).ok() != Some(self.identity)
            || discover::resolve(&self.destination).as_deref() != Some(self.destination.as_path())
        {
            return Err(changed());
        }
        if !empty(&self.given)? {
            return Err(NOT_NEW_OR_EMPTY.into());
        }
        Ok(())
    }
}

/// A symbolic link, a junction or another reparse point (itself, not where it leads).
fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// `why`, and when `ws` made `target` for this restore, that it made it and left it there
/// (nothing is removed automatically; what is there now may not be what it made).
fn left_note(why: String, target: &Path, made: bool) -> String {
    if made {
        format!(
            "{why} (ws made {} for the restore and has left it there)",
            target.display()
        )
    } else {
        why
    }
}

fn empty(dir: &Path) -> Result<bool, String> {
    let mut entries = std::fs::read_dir(dir)
        .map_err(|error| format!("restore target {}: {error}", dir.display()))?;
    Ok(entries.next().is_none())
}

/// An absent target made: its parent must be a directory already; it is made exclusively
/// (one that appears first is not used), private on Unix.
fn made(target: &Path) -> Result<owned::Identity, String> {
    let parent = target.parent().unwrap_or(Path::new("/"));
    if !parent.is_dir() {
        return Err(format!(
            "restore target {}: its parent {} is not a directory that exists (ws makes only \
             the target itself)",
            target.display(),
            parent.display()
        ));
    }
    fs::make_private(target).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            format!(
                "restore target {} appeared while it was checked: nothing was restored",
                target.display()
            )
        } else {
            format!(
                "could not make restore target {}: {error}",
                target.display()
            )
        }
    })?;
    owned::identity(target).map_err(|error| format!("restore target {}: {error}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_non_empty_source_names_the_repository() {
        let path = Path::new("/c/backup.toml");
        let some = |text: &str| Some(OsString::from(text));
        let repository = |source, value: &str, set| Repository {
            source,
            value: value.into(),
            set,
        };
        assert_eq!(
            choose(Some("/r"), None, None, path),
            Ok(repository(Source::Repository, "/r", true))
        );
        assert_eq!(
            choose(None, some("/r"), None, path),
            Ok(repository(Source::Repository, "/r", false))
        );
        assert_eq!(
            choose(None, None, some("/name"), path),
            Ok(repository(Source::RepositoryFile, "/name", false))
        );
        // Spaces are a value, passed on as they are.
        assert_eq!(
            choose(Some(" "), None, None, path),
            Ok(repository(Source::Repository, " ", true))
        );
        let none = choose(None, None, None, path).unwrap_err();
        assert_eq!(
            none,
            "choose a repository with ws backup config, or set RESTIC_REPOSITORY"
        );
        for (file, variable, from_file) in [
            (Some("/secret-a"), some("/secret-b"), None),
            (Some("/secret-a"), None, some("/secret-c")),
            (None, some("/secret-b"), some("/secret-c")),
            (Some("/secret-a"), some("/secret-b"), some("/secret-c")),
        ] {
            let refused = choose(file, variable, from_file, path).unwrap_err();
            assert!(refused.starts_with("a repository is named in more than one place ("));
            assert!(!refused.contains("secret"), "a value was shown: {refused}");
        }
    }

    /// The guard holds the resolved environment to the repository ws chose: unchanged is
    /// accepted; a value replaced, a source added, taken away, emptied or exchanged for the
    /// other is refused, and nothing said holds a value.
    #[test]
    fn the_guard_holds_the_environment_to_the_repository_chosen() {
        let os = |text: &str| OsString::from(text);
        let chosen = digest(&os("rest:https://u:sentinel-secret@h/r"));
        let file = digest(&os("/sentinel/name"));
        let check =
            |source, hash: &str, repository: Option<&str>, repository_file: Option<&str>| {
                effective(
                    source,
                    hash,
                    repository.map(OsStr::new),
                    repository_file.map(OsStr::new),
                )
            };
        let r = Source::Repository;
        let f = Source::RepositoryFile;
        assert_eq!(
            check(r, &chosen, Some("rest:https://u:sentinel-secret@h/r"), None),
            Ok(())
        );
        assert_eq!(
            check(
                r,
                &chosen,
                Some("rest:https://u:sentinel-secret@h/r"),
                Some("")
            ),
            Ok(())
        );
        assert_eq!(check(f, &file, None, Some("/sentinel/name")), Ok(()));
        for (source, hash, repository, repository_file, said) in [
            (
                r,
                &chosen,
                Some("rest:https://u:sentinel-other@h/r"),
                None,
                "another value of RESTIC_REPOSITORY",
            ),
            (
                r,
                &chosen,
                Some("rest:https://u:sentinel-secret@h/r"),
                Some("/sentinel/name"),
                "two repositories",
            ),
            (r, &chosen, None, None, "no repository"),
            (r, &chosen, Some(""), None, "no repository"),
            (
                r,
                &chosen,
                None,
                Some("/sentinel/name"),
                "RESTIC_REPOSITORY_FILE in place of RESTIC_REPOSITORY",
            ),
            (
                f,
                &file,
                None,
                Some("/sentinel/other"),
                "another value of RESTIC_REPOSITORY_FILE",
            ),
            (
                f,
                &file,
                Some("rest:https://u:sentinel-secret@h/r"),
                None,
                "RESTIC_REPOSITORY in place of RESTIC_REPOSITORY_FILE",
            ),
            (f, &file, None, Some(""), "no repository"),
        ] {
            let refused = check(source, hash, repository, repository_file).unwrap_err();
            assert!(refused.contains(said), "{refused}");
            assert!(
                !refused.contains("sentinel"),
                "a value was shown: {refused}"
            );
            assert!(refused.contains("mise sets its configured environment in between"));
        }
    }

    /// The restic run is the pinned one mise named, on the PATH mise resolved; never one
    /// found by a search, nor one in a directory mise did not put there.
    #[cfg(unix)]
    #[test]
    fn the_guard_runs_only_the_pinned_restic() {
        use std::os::unix::fs::PermissionsExt;
        let dir = OwnedDir::make("ws-backup-test-pinned-").unwrap();
        let pinned_dir = dir.path().join("installs");
        let elsewhere = dir.path().join("elsewhere");
        for at in [&pinned_dir, &elsewhere] {
            std::fs::create_dir(at).unwrap();
            std::fs::write(at.join("restic"), "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(at.join("restic"), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        let restic = pinned_dir.join("restic");
        let path = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
        assert_eq!(
            pinned(&restic, Some(&path(&[&elsewhere, &pinned_dir]))),
            Ok(())
        );
        let refused = pinned(&restic, Some(&path(&[&elsewhere]))).unwrap_err();
        assert!(
            refused.contains("is not on the PATH mise resolved"),
            "{refused}"
        );
        assert!(pinned(&restic, None).is_err());
        assert!(pinned(Path::new("restic"), Some(&path(&[&pinned_dir]))).is_err());
        assert!(pinned(&pinned_dir.join("rr"), Some(&path(&[&pinned_dir]))).is_err());
        std::fs::set_permissions(&restic, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(pinned(&restic, Some(&path(&[&pinned_dir]))).is_err());
        assert!(dir.remove().complete());
    }

    #[test]
    fn a_tilde_repository_is_expanded_as_the_python_did() {
        let home = || Ok(PathBuf::from("/h"));
        let expanded = PathBuf::from(tilde_expanded_from("~/backups/", home).unwrap());
        assert_eq!(expanded, Path::new("/h").join("backups"));
        assert_eq!(
            PathBuf::from(tilde_expanded_from("~", home).unwrap()),
            PathBuf::from("/h")
        );
        // Not expanded: no home is asked for. (`~name/x` begins with `~`, so it is written
        // as Python writes a path: on Windows with `\`.)
        let unknown = || Err("HOME is not set".to_string());
        let tilde_user = if cfg!(windows) {
            "~someone\\x"
        } else {
            "~someone/x"
        };
        assert_eq!(
            tilde_expanded_from("~someone/x", unknown),
            Ok(OsString::from(tilde_user))
        );
        for text in ["rest:https://h/r", "/r"] {
            assert_eq!(tilde_expanded_from(text, unknown), Ok(OsString::from(text)));
        }
        // Expanded, with no home: an error, never an empty home.
        assert_eq!(
            tilde_expanded_from("~/x", unknown),
            Err("HOME is not set".to_string())
        );
        assert_eq!(
            expanded_from("~/x", unknown),
            Err("HOME is not set".to_string())
        );
    }

    /// A TOML error names the file, the line and column and what is wrong, and never shows
    /// the text of the file (a credential may be on that line).
    #[test]
    fn a_toml_error_shows_none_of_the_file() {
        let dir = OwnedDir::make("ws-backup-test-toml-").unwrap();
        let path = dir.path().join("backup.toml");
        for text in [
            "repository = rest:https://user:sentinel-secret@host/r\n",
            "repository = 'rest:https://user:sentinel-secret@host/r\n",
            "repository = \"sentinel-secret\" sentinel-secret\n",
            "[a]\nx = 1\n[a]\nsentinel-secret = 2\n",
            "sentinel-secret = 1\nsentinel-secret = 2\n",
            "\"sentinel-secret\" = 1\n\"sentinel-secret\" = 2\n",
            "sentinel-secret.x = 1\nsentinel-secret = 2\n",
            "t = { sentinel-secret = 1, sentinel-secret = 2 }\n",
            "sentinel-secret = \"\\q\"\n",
            "p = [\"sentinel-secret\", 1\n",
            "sentinel secret = 1\n",
            "[sentinel-secret\n",
            "x = 1979-05-27Tsentinel-secret\n",
            "x = 0xsentinel\n",
            "x = sentinel-secret\n",
            "\"\"\"sentinel-secret\"\"\" = 1\n",
        ] {
            std::fs::write(&path, text).unwrap();
            let refused = parse(&path).unwrap_err();
            assert!(refused.contains(" is not valid TOML at line "), "{refused}");
            assert!(
                !refused.contains("sentinel"),
                "the file's text was shown: {refused}"
            );
            // Only a fixed description, if anything, after the place.
            if let Some(kind) = refused.split(" (").nth(1) {
                let kind = kind.trim_end_matches(')');
                assert!(
                    TOML_CATEGORIES.contains(&kind) || kind == "invalid date or time",
                    "{refused}"
                );
            }
        }
        assert!(dir.remove().complete());
    }

    /// A configuration that is there but cannot be read is refused, never taken for an
    /// absent one (which would let the environment's repository be used); only a genuine
    /// absence is absent.
    #[cfg(unix)]
    #[test]
    fn a_configuration_that_cannot_be_looked_at_is_not_absent() {
        use std::os::unix::fs::PermissionsExt;
        let dir = OwnedDir::make("ws-backup-test-present-").unwrap();
        let closed = dir.path().join("closed");
        std::fs::create_dir(&closed).unwrap();
        std::fs::write(closed.join("backup.toml"), "repository = '/r'\n").unwrap();
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
        let refused = present(&closed.join("backup.toml")).unwrap_err();
        assert!(refused.starts_with("could not look at "), "{refused}");
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
        let dangling = dir.path().join("dangling.toml");
        std::os::unix::fs::symlink("nowhere", &dangling).unwrap();
        assert!(
            present(&dangling)
                .unwrap_err()
                .contains("a link that leads nowhere")
        );
        assert_eq!(present(&dir.path().join("absent.toml")), Ok(false));
        assert_eq!(present(&closed.join("backup.toml")), Ok(true));
        assert!(dir.remove().complete());
    }

    fn text(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    /// An absent target is made by `ws`, private, exclusively: one that appears first is
    /// refused, not used.
    #[test]
    fn an_absent_target_is_made_exclusively() {
        let scratch = OwnedDir::make("ws-backup-test-absent-").unwrap();
        let target = scratch.path().join("restored");
        let checked = Target::check(text(&target)).unwrap();
        assert!(target.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        assert!(checked.still_the_same().is_ok());
        let again = made(&target).unwrap_err();
        assert!(again.contains("appeared while it was checked"), "{again}");
        let deeper = scratch.path().join("not").join("there");
        let refused = Target::check(text(&deeper)).unwrap_err();
        assert!(
            refused.contains("is not a directory that exists"),
            "{refused}"
        );
        assert!(!deeper.parent().unwrap().exists(), "a parent was made");
        assert!(scratch.remove().complete());
    }

    /// The target looked at again just before restic starts: replaced, filled, or made a
    /// link meanwhile, it is refused.
    #[test]
    fn a_target_changed_after_it_was_checked_is_refused() {
        let scratch = OwnedDir::make("ws-backup-test-changed-").unwrap();
        let target = scratch.path().join("restored");
        std::fs::create_dir(&target).unwrap();
        let checked = Target::check(text(&target)).unwrap();
        // Replaced (the original kept, so the new one cannot have its identity).
        std::fs::rename(&target, scratch.path().join("moved")).unwrap();
        std::fs::create_dir(&target).unwrap();
        let refused = checked.still_the_same().unwrap_err();
        assert!(
            refused.contains("changed while it was checked"),
            "{refused}"
        );
        // Filled.
        let checked = Target::check(text(&target)).unwrap();
        std::fs::write(target.join("appeared"), "x").unwrap();
        assert_eq!(checked.still_the_same().unwrap_err(), NOT_NEW_OR_EMPTY);
        std::fs::remove_file(target.join("appeared")).unwrap();
        // Made a link to the directory checked.
        #[cfg(unix)]
        {
            let checked = Target::check(text(&target)).unwrap();
            let elsewhere = scratch.path().join("elsewhere");
            std::fs::rename(&target, &elsewhere).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &target).unwrap();
            let refused = checked.still_the_same().unwrap_err();
            assert!(
                refused.contains("changed while it was checked"),
                "{refused}"
            );
            std::fs::remove_file(&target).unwrap();
            std::fs::rename(&elsewhere, &target).unwrap();
        }
        assert!(scratch.remove().complete());
    }

    /// What is not a plain empty directory or absent is refused.
    #[test]
    fn only_a_plain_empty_directory_or_nothing_is_a_target() {
        let scratch = OwnedDir::make("ws-backup-test-plain-").unwrap();
        let file = scratch.path().join("a-file");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(Target::check(text(&file)).unwrap_err(), NOT_NEW_OR_EMPTY);
        let full = scratch.path().join("full");
        std::fs::create_dir(&full).unwrap();
        std::fs::write(full.join("kept"), "x").unwrap();
        assert_eq!(Target::check(text(&full)).unwrap_err(), NOT_NEW_OR_EMPTY);
        #[cfg(unix)]
        for (name, to) in [
            ("dangling", "nowhere"),
            ("to-full", "full"),
            ("to-file", "a-file"),
        ] {
            let link = scratch.path().join(name);
            std::os::unix::fs::symlink(to, &link).unwrap();
            for spelled in [text(&link).to_string(), format!("{}/", text(&link))] {
                let refused = Target::check(&spelled).unwrap_err();
                assert!(refused.contains("is a link"), "{spelled}: {refused}");
            }
        }
        assert!(scratch.remove().complete());
    }

    /// Windows: an extended or device form is refused as given, never translated.
    #[cfg(windows)]
    #[test]
    fn an_extended_or_device_form_is_refused() {
        for form in [r"\\?\C:\x", r"\\.\C:\x", "//?/C:/x", r"\??\C:\x"] {
            let refused = Target::check(form).unwrap_err();
            assert!(
                refused.contains("an extended or device path"),
                "{form}: {refused}"
            );
        }
    }

    /// What the README says TOML 1.1 accepts here and the Python's TOML 1.0 refused.
    #[test]
    fn the_toml_1_1_forms_the_readme_names_are_read() {
        let dir = OwnedDir::make("ws-backup-test-toml11-").unwrap();
        let path = dir.path().join("backup.toml");
        for (text, key) in [
            ("repository = \"\\e[x\"\n", "repository"),
            ("repository = \"\\x41\"\n", "repository"),
            ("t = { a = 1,\n b = 2, }\n", "t"),
            ("t = 07:32\n", "t"),
        ] {
            std::fs::write(&path, text).unwrap();
            let table = parse(&path).unwrap_or_else(|why| panic!("{text:?}: {why}"));
            assert!(table.contains_key(key), "{text:?}");
        }
        assert!(dir.remove().complete());
    }
}
