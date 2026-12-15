//! `ws backup`: restic, with this host's preferences (`backup.toml`) (stage 2.6a). Restic
//! owns repositories, encryption, snapshots, backup and restore; `ws` builds its argument
//! list and runs `mise -C <home> exec restic -- restic <options> <action>`.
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
//! prints, records or reads a password, a password file's contents or a repository's value;
//! `--password-file <path>` from the file is passed as the Python passed it (a path is not
//! a secret). No persistent environment is changed.
//!
//! **The file** is read as TOML 1.1 (the Python read 1.0: `\e` and `\xHH` escapes, newlines
//! in inline tables and a trailing comma there, and seconds left out of a time are accepted
//! here, refused there). What cannot be read is refused with status 2, saying where (line
//! and column) and what, never quoting the file, which may hold a credential.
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
//! restic starts, the target is looked at again: still not a link, still that directory,
//! still empty. restic then gets `--overwrite never --verify`. A restore that fails leaves
//! the target and what was restored. What remains: between the last look and restic's own
//! use of the path, another process that can write there (of the same user, or of anyone
//! the permissions of an existing target or of the directories above it let in: they are
//! not checked) could put something else there; these checks narrow that, they are not a
//! sandbox, and `--overwrite never` does not establish that the destination is the one
//! intended. A target `ws` made and then refused (it changed, or has no ordinary form) is
//! left, and the refusal says `ws` made it; so is one made when mise then cannot be started.
//!
//! **mise's own environment.** restic is started through `mise -C <home> exec`, and mise
//! sets what the home's configuration names in `[env]` over what it inherits (by its
//! source, 2026.12.0). A `RESTIC_REPOSITORY` named there replaces the one `ws` hands
//! restic, without a word; with `RESTIC_REPOSITORY_FILE` named there restic refuses the
//! two. `ws` sees only its own environment: name the repository in one place.
//!
//! **`verify`** restores into a directory of its own (`core::owned`), with `--verify`, and
//! removes it once restic has ended (O.3). Restic's nonzero status is kept; when restic
//! succeeded and the removal kept something, the status is 1 and what was kept is said.

use std::ffi::OsString;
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
    if !path.exists() {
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

/// Where restic's repository comes from, for its environment.
#[derive(Debug, PartialEq)]
enum Repository {
    /// `RESTIC_REPOSITORY` is set for restic to this.
    Set(OsString),
    /// Restic finds it in what it inherits (`RESTIC_REPOSITORY` as it is, or
    /// `RESTIC_REPOSITORY_FILE`).
    Inherited,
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
        let table = if path.exists() {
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
            variable("RESTIC_REPOSITORY_FILE").is_some(),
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
    repository_file: bool,
    path: &Path,
) -> Result<Repository, String> {
    let mut sources = Vec::new();
    if from_file.is_some() {
        sources.push(format!("repository in {}", path.display()));
    }
    if variable.is_some() {
        sources.push("RESTIC_REPOSITORY".to_string());
    }
    if repository_file {
        sources.push("RESTIC_REPOSITORY_FILE".to_string());
    }
    match sources.len() {
        0 => Err("choose a repository with ws backup config, or set RESTIC_REPOSITORY".into()),
        1 => Ok(match (from_file, variable) {
            (Some(value), _) => Repository::Set(tilde_expanded(value)?),
            (None, Some(value)) => match value.to_str() {
                Some(text) if text.starts_with('~') => Repository::Set(tilde_expanded(text)?),
                _ => Repository::Inherited,
            },
            (None, None) => Repository::Inherited,
        }),
        _ => Err(format!(
            "a repository is named in more than one place ({}): name it in one only",
            sources.join(" and ")
        )),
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

/// `backup.toml` read, or why not: the file named, and where and what is wrong in it, never
/// any of its text (it may hold a credential).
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
        format!(
            "{} is not valid TOML{}: {}",
            path.display(),
            at.unwrap_or_default(),
            error.message().trim_end()
        )
    })
}

/// restic's command: `mise -C <home> exec restic -- restic <options> <more>`, with the
/// repository in its environment.
fn restic_command(settings: &Settings, more: &[OsString]) -> Result<Command, String> {
    let mut argv: Vec<OsString> =
        vec!["exec".into(), "restic".into(), "--".into(), "restic".into()];
    argv.extend(settings.options.iter().cloned());
    argv.extend(more.iter().cloned());
    let argv = process::mise_argv(argv).map_err(|error| error.to_string())?;
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]);
    if let Repository::Set(value) = &settings.repository {
        command.env("RESTIC_REPOSITORY", value);
    }
    Ok(command)
}

fn restic(settings: &Settings, more: &[OsString]) -> ExitCode {
    match restic_command(settings, more) {
        Ok(command) => delegate::hand_over(command, Path::new("mise")),
        Err(why) => show::die(&why, 2),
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
    let command = match restic_command(settings, &more) {
        Ok(command) => command,
        Err(why) => {
            super::report(&dir.remove());
            return show::die(&why, 2);
        }
    };
    // Held until the directory is removed: a second Ctrl-C then does not stop the removal.
    let watch = delegate::Watch::start();
    let status = match watch.run(command) {
        Ok(finished) => finished.status(),
        Err(Step::NotStarted(error)) => {
            show::warn(&format!("could not start mise: {error}"));
            i32::from(process::NOT_FOUND)
        }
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
    // restic's command line is known to be makeable before a target is made for it.
    if let Err(why) = restic_command(settings, &[]) {
        return show::die(&why, 2);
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
    let command = match restic_command(settings, &more) {
        Ok(command) => command,
        Err(why) => return show::die(&why, 2),
    };
    if let Err(why) = checked.still_the_same() {
        return show::die(&checked.left(why), 2);
    }
    let after = checked.left(String::new());
    delegate::hand_over_saying(command, Path::new("mise"), after.trim_start())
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
        let set = |text: &str| Some(OsString::from(text));
        assert_eq!(
            choose(Some("/r"), None, false, path),
            Ok(Repository::Set("/r".into()))
        );
        assert_eq!(
            choose(None, set("/r"), false, path),
            Ok(Repository::Inherited)
        );
        assert_eq!(choose(None, None, true, path), Ok(Repository::Inherited));
        // Spaces are a value, passed on as they are.
        assert_eq!(
            choose(Some(" "), None, false, path),
            Ok(Repository::Set(" ".into()))
        );
        let none = choose(None, None, false, path).unwrap_err();
        assert_eq!(
            none,
            "choose a repository with ws backup config, or set RESTIC_REPOSITORY"
        );
        for (file, variable, from_file) in [
            (Some("/secret-a"), set("/secret-b"), false),
            (Some("/secret-a"), None, true),
            (None, set("/secret-b"), true),
            (Some("/secret-a"), set("/secret-b"), true),
        ] {
            let refused = choose(file, variable, from_file, path).unwrap_err();
            assert!(refused.starts_with("a repository is named in more than one place ("));
            assert!(!refused.contains("secret"), "a value was shown: {refused}");
        }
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
            "sentinel-secret = \"\\q\"\n",
            "p = [\"sentinel-secret\", 1\n",
        ] {
            std::fs::write(&path, text).unwrap();
            let refused = parse(&path).unwrap_err();
            assert!(refused.contains("is not valid TOML at line"), "{refused}");
            assert!(
                !refused.contains("sentinel"),
                "the file's text was shown: {refused}"
            );
        }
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
