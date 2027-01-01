//! Finding the projects on this host, without changing anything.
//!
//! The same sources and the same rules as the Python's `workspace.discover`: what zoxide
//! remembers, the configured roots two levels down, what `ws open` has opened before (the
//! registry), and the linked worktrees of what those find. Nothing here writes: the
//! preferences and the registry are read, and zoxide is asked.
//!
//! A project is a directory. Its identity is its resolved path; what a person sees and
//! types is its label. This is the one model of a project: completion takes the labels
//! from it (sorted), and `ws open` the order things were found in, the branch, how each
//! was found and zoxide's score (`workspace::open`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::core::{paths, process};

/// What marks a directory as a project when it is no git worktree.
const MARKERS: &[&str] = &[
    "mise.toml",
    ".mise.toml",
    "package.json",
    "Cargo.toml",
    "go.mod",
    "pyproject.toml",
    "CMakeLists.txt",
    "meson.build",
    "Makefile",
];

/// How long zoxide is waited for before discovery goes on without it.
const ZOXIDE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    /// The resolved directory.
    pub path: PathBuf,
    /// The main worktree, when this is one of its linked worktrees.
    pub main: Option<PathBuf>,
    /// The branch `HEAD` names, or the first ten characters of what it holds when it is
    /// detached; nothing when it could not be read.
    pub branch: String,
    /// How it was found: `zoxide`, `root`, `opened`, `worktree`, and `workstation` for this
    /// checkout itself.
    pub sources: BTreeSet<&'static str>,
    /// The highest score zoxide gave a directory inside it; 0 when zoxide did not name it.
    pub score: f64,
}

/// The last component of a path as text is made from it: a name, `..` where the path ends
/// in one, nothing for a root. (What Python's `Path.name` gives.)
fn name(path: &Path) -> OsString {
    match path.components().next_back() {
        Some(Component::Normal(name)) => name.to_os_string(),
        Some(Component::ParentDir) => OsString::from(".."),
        _ => OsString::new(),
    }
}

impl Project {
    /// Whether this is a linked worktree of another.
    pub fn linked(&self) -> bool {
        self.main.as_ref().is_some_and(|main| main != &self.path)
    }

    /// A linked worktree is named after its main one too, unless they share a name:
    /// `ws` and its worktree `fix` is `ws-fix`. A name is kept as the filesystem has it,
    /// bytes that are not UTF-8 included.
    pub fn label(&self) -> OsString {
        let own = name(&self.path);
        if let Some(main) = &self.main
            && main != &self.path
            && name(main) != own
        {
            let mut label = name(main);
            label.push("-");
            label.push(&own);
            return label;
        }
        if own.is_empty() {
            OsString::from("root")
        } else {
            own
        }
    }
}

/// `projects.toml`, or nothing. A file that cannot be read as TOML is said on stderr and
/// then ignored, so a typo there never takes completion or `ws open` away.
pub fn load_prefs() -> toml::Table {
    let (prefs, said) = read_prefs();
    if let Some(said) = said {
        eprintln!("{said}");
    }
    prefs
}

/// `load_prefs`, saying nothing: the preferences, and the line `load_prefs` would print
/// (`ws: <file>: <why> (ignored)`, without its line ending) when the file is ignored. For a
/// command that writes its own stderr (`ws resume`, with the line ending the Python's text
/// streams wrote).
pub fn read_prefs() -> (toml::Table, Option<String>) {
    let Ok(path) = paths::config_dir().map(|dir| dir.join("projects.toml")) else {
        return (toml::Table::new(), None);
    };
    let text = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (toml::Table::new(), None);
        }
        Err(error) => {
            return (
                toml::Table::new(),
                Some(format!("ws: {}: {error} (ignored)", tilde(&path))),
            );
        }
    };
    let parsed = String::from_utf8(text)
        .map_err(|_| "not UTF-8".to_string())
        .and_then(|text| {
            // A byte order mark is not TOML to the Python, which ignores the whole file for
            // it; this must not read preferences that `ws open` then does not have.
            if text.starts_with('\u{feff}') {
                return Err("begins with a byte order mark (at byte 0)".to_string());
            }
            toml::from_str::<toml::Table>(&text).map_err(|e| reason(&e))
        });
    match parsed {
        Ok(table) => (table, None),
        Err(why) => (
            toml::Table::new(),
            Some(format!("ws: {}: {why} (ignored)", tilde(&path))),
        ),
    }
}

/// One line saying what is wrong with a TOML file and where.
fn reason(error: &toml::de::Error) -> String {
    let message = error.message().lines().next().unwrap_or("not TOML");
    match error.span() {
        Some(span) => format!("{message} (at byte {})", span.start),
        None => message.to_string(),
    }
}

/// A path for display: `~/…` under the home.
pub fn tilde(path: &Path) -> String {
    let Ok(home) = paths::home() else {
        return path.display().to_string();
    };
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", as_posix(&rest.to_string_lossy())),
        Err(_) => path.display().to_string(),
    }
}

/// The part of a path below the home with `/` between its parts, as Python's `as_posix`
/// writes it: on Windows `\` separates and becomes `/`; on Unix `\` is a character of a
/// name like any other and stays.
pub(crate) fn as_posix(below: &str) -> String {
    if cfg!(windows) {
        below.replace('\\', "/")
    } else {
        below.to_string()
    }
}

/// `tilde`, as the bytes of the path itself: a name that is not UTF-8 is written as it is.
pub fn tilde_bytes(path: &Path) -> Vec<u8> {
    let whole = || path.as_os_str().as_encoded_bytes().to_vec();
    let Ok(home) = paths::home() else {
        return whole();
    };
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => b"~".to_vec(),
        Ok(rest) => {
            let mut out = b"~/".to_vec();
            // (`\` separates on Windows only: see `as_posix`.)
            out.extend(rest.as_os_str().as_encoded_bytes().iter().map(|byte| {
                if cfg!(windows) && *byte == b'\\' {
                    b'/'
                } else {
                    *byte
                }
            }));
            out
        }
        Err(_) => whole(),
    }
}

/// mise's `~/x` spelling as a real path.
pub fn expand(target: &str) -> PathBuf {
    let home = || paths::home().unwrap_or_default();
    if target == "~" {
        return home();
    }
    match target
        .strip_prefix("~/")
        .or_else(|| target.strip_prefix("~\\"))
    {
        Some(rest) => home().join(rest),
        None => PathBuf::from(target),
    }
}

/// Where projects are looked for: `roots` in the preferences, else `PROJECT_ROOT`, else
/// `~/projects`.
fn roots(prefs: &toml::Table) -> Vec<PathBuf> {
    if let Some(toml::Value::Array(list)) = prefs.get("roots")
        && !list.is_empty()
    {
        return list
            .iter()
            // Anything that is not text is taken as the text Python makes of it.
            .map(|root| match root {
                toml::Value::String(text) => expand(text),
                toml::Value::Boolean(true) => PathBuf::from("True"),
                toml::Value::Boolean(false) => PathBuf::from("False"),
                other => PathBuf::from(other.to_string()),
            })
            .collect();
    }
    match std::env::var_os("PROJECT_ROOT").filter(|root| !root.is_empty()) {
        Some(root) => vec![PathBuf::from(root)],
        None => vec![paths::home().unwrap_or_default().join("projects")],
    }
}

/// The registry `ws open` keeps (`workspaces.json`): its `workspaces` table, session name
/// to what was recorded, in the file's order. A registry that is missing, is not JSON or is
/// not the shape `ws open` writes gives none; it is never an error here, and it is only
/// ever read here: nothing in this module writes, repairs or rewrites it.
pub fn registry() -> serde_json::Map<String, serde_json::Value> {
    read_registry().unwrap_or_default()
}

/// `registry`, or why it cannot be read now.
pub(super) fn read_registry() -> std::io::Result<serde_json::Map<String, serde_json::Value>> {
    let state = paths::state_dir().map_err(std::io::Error::other)?;
    let file = state.join("workspaces.json");
    let bytes = crate::core::fs::read_bytes(&file)?;
    // (One that has just gone, or a link to nowhere, is not one without entries.)
    if bytes.is_none() && !file.is_dir() && !state.ancestors().any(Path::is_file) {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let doc: serde_json::Value =
        serde_json::from_slice(&bytes.unwrap_or_default()).unwrap_or_default();
    let workspaces = doc.get("workspaces").and_then(|it| it.as_object());
    Ok(workspaces.cloned().unwrap_or_default())
}

/// The directories in `registry`: those that `ws open` has opened before.
pub(super) fn paths_in(registry: &serde_json::Map<String, serde_json::Value>) -> Vec<PathBuf> {
    registry
        .values()
        .filter_map(|entry| entry.as_object())
        // An entry with no path names the current directory, as an empty path does (the
        // Python reads it so). A path that is not text names nothing.
        .filter_map(|entry| match entry.get("path") {
            None => Some(PathBuf::new()),
            Some(serde_json::Value::String(path)) => Some(PathBuf::from(path)),
            Some(_) => None,
        })
        .collect()
}

/// The directories zoxide remembers (`zoxide query --list --score`: a score, a space, a
/// path). No zoxide, a zoxide that fails or one that takes too long gives none.
fn zoxide_dirs() -> Vec<(f64, PathBuf)> {
    let Some(zoxide) = process::which("zoxide") else {
        return Vec::new();
    };
    let mut command = Command::new(zoxide);
    command.args(["query", "--list", "--score"]);
    let Some(out) = output_within(command, ZOXIDE_TIMEOUT) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            // A score alone names no path, which is the current directory (as an empty
            // path is everywhere here).
            let line = line.trim();
            let (score, path) = line.split_once(' ').unwrap_or((line, ""));
            let score = score.parse::<f64>().ok()?;
            Some((score, PathBuf::from(path.trim())))
        })
        .collect()
}

/// What `command` prints, if it finishes in time: it must have exited and its output must
/// have ended within `limit`. (Something it started can hold its output open after it has
/// gone; that is waited for no longer than the limit either.) Its stdin is closed and its
/// stderr is not shown: a helper's complaint must not land in a prompt being completed.
pub fn output_within(mut command: Command, limit: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (done, output) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut bytes);
        let _ = done.send(bytes);
    });
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let bytes = output
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `path` with every link followed and `.` and `..` taken out, whether or not all of it
/// is there: what Python's `os.path.realpath` gives (not strict), which is what the
/// Python makes a session name and a per-project preference from. A relative path is
/// taken from the current directory.
///
/// On Unix this is Python's own walk, part by part: a part that is a link is replaced by
/// where it points (a link that leads nowhere included), a part that is not there is
/// kept as written and the walk goes on, and a link met again while it is still being
/// followed (a loop) is kept as it is. On Windows the longest leading part that is there
/// is resolved by the system (which also gives a short name its long one) and the rest is
/// kept as written, with a link that leads nowhere followed.
pub fn resolve_loosely(path: &Path) -> PathBuf {
    let absolute;
    let path = if path.is_absolute() {
        path
    } else {
        absolute = std::env::current_dir().unwrap_or_default().join(path);
        &absolute
    };
    #[cfg(unix)]
    {
        walk(path)
    }
    #[cfg(not(unix))]
    {
        resolve_loosely_within(path, 40)
    }
}

/// Python's `posixpath.realpath`, not strict, for an absolute path.
#[cfg(unix)]
fn walk(path: &Path) -> PathBuf {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    // What is still to be walked, the next part last. `Done(link)` marks the end of what
    // a link pointed to: what the walk has reached by then is where that link leads.
    enum Next {
        Part(Vec<u8>),
        Done(PathBuf),
    }
    let parts = |bytes: &[u8]| -> Vec<Next> {
        bytes
            .split(|byte| *byte == b'/')
            .rev()
            .map(|part| Next::Part(part.to_vec()))
            .collect()
    };
    let mut rest = parts(path.as_os_str().as_bytes());
    let mut at = PathBuf::from("/");
    // Each link met: where it leads once that is known, `None` while it is being followed.
    let mut seen: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    while let Some(next) = rest.pop() {
        let name = match next {
            Next::Done(link) => {
                seen.insert(link, Some(at.clone()));
                continue;
            }
            Next::Part(name) => name,
        };
        if name.is_empty() || name == b"." {
            continue;
        }
        if name == b".." {
            at.pop();
            continue;
        }
        let here = at.join(OsString::from_vec(name));
        let is_link = here
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink());
        if !is_link {
            // Not a link, or not there: kept, and the walk goes on.
            at = here;
            continue;
        }
        match seen.get(&here) {
            Some(Some(leads_to)) => {
                at = leads_to.clone();
                continue;
            }
            // Met again while still being followed: a loop. It stays as it is.
            Some(None) => {
                at = here;
                continue;
            }
            None => {}
        }
        let Ok(target) = std::fs::read_link(&here) else {
            at = here;
            continue;
        };
        if target.is_absolute() {
            at = PathBuf::from("/");
        }
        seen.insert(here.clone(), None);
        rest.push(Next::Done(here));
        rest.extend(parts(target.as_os_str().as_bytes()));
    }
    at
}

/// `resolve_loosely` where the system resolves what is there: following no more than
/// `links` links that lead nowhere.
#[cfg(not(unix))]
fn resolve_loosely_within(path: &Path, links: u32) -> PathBuf {
    // The longest leading part that is there, resolved; then what follows it, as written.
    let parts: Vec<Component> = path.components().collect();
    for kept in (1..=parts.len()).rev() {
        let leading: PathBuf = parts[..kept].iter().collect();
        let Some(mut out) = resolve(&leading) else {
            // A link whose target is not there is still followed (Python follows it): the
            // path goes on from where the link points, with what came after it.
            if links > 0
                && leading
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.file_type().is_symlink())
                && let Ok(target) = std::fs::read_link(&leading)
            {
                let mut onward = match leading.parent() {
                    Some(parent) if !target.is_absolute() => parent.join(target),
                    _ => target,
                };
                for part in &parts[kept..] {
                    onward.push(part);
                }
                return resolve_loosely_within(&onward, links - 1);
            }
            continue;
        };
        for part in &parts[kept..] {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other),
            }
        }
        return out;
    }
    path.to_path_buf()
}

/// `path` with links followed and made absolute, or `None` when it is not there.
pub fn resolve(path: &Path) -> Option<PathBuf> {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    let real = path.canonicalize().ok()?;
    // Windows gives a resolved path its extended form (`\\?\C:\…`, `\\?\UNC\server\…`). A
    // path is compared, shown and hashed in the form Python's `realpath` gives it.
    #[cfg(windows)]
    if let (Some(resolved), Some(asked)) = (real.to_str(), path.to_str()) {
        let plain = plain_windows_path(resolved, asked);
        // As Python does: the plain form is used only when it names the same file. A path
        // of 260 UTF-16 units or more (what Windows counts) keeps the extended form
        // outright: whether the plain form can be opened then depends on the system's
        // long-path setting and on the program asking, so it is not a form the two
        // programs can be held to agree on (measured: they differ at 260). Such a path
        // is shown, and is never opened (`identity::established`).
        if plain != resolved
            && plain.encode_utf16().count() < 260
            && Path::new(&plain)
                .canonicalize()
                .is_ok_and(|again| again == real)
        {
            return Some(PathBuf::from(plain));
        }
    }
    Some(real)
}

/// The form Python's `os.path.realpath` gives a path Windows has resolved: the system
/// answers in its extended form, and Python takes the prefix off again unless the path was
/// asked for with it. `\\?\C:\x` is `C:\x`, and `\\?\UNC\server\share\x` is the ordinary
/// `\\server\share\x`; a path asked for as `\\?\…` stays as the system gave it. A session
/// name's digits are made from this text, so it must be the Python's: the same share must
/// not be two workspaces. (Text only: nothing is looked up, so it is the same on every
/// system and needs no share to test.)
pub fn plain_windows_path(resolved: &str, asked: &str) -> String {
    const EXTENDED: &str = r"\\?\";
    const EXTENDED_UNC: &str = r"\\?\UNC\";
    // (Python looks at the path as asked with `/` already made `\`.)
    if asked.replace('/', "\\").starts_with(EXTENDED) {
        return resolved.to_string();
    }
    if let Some(rest) = resolved.strip_prefix(EXTENDED_UNC) {
        return format!(r"\\{rest}");
    }
    match resolved.strip_prefix(EXTENDED) {
        // A drive letter: `\\?\C:\…`. Anything else in the extended form (a volume by its
        // GUID) can only be named that way, and stays.
        Some(rest) if rest.chars().nth(1) == Some(':') && rest.chars().nth(2) == Some('\\') => {
            rest.to_string()
        }
        _ => resolved.to_string(),
    }
}

/// The worktree containing `path`: the nearest directory, from it upwards, holding `.git`
/// (a directory, or the file a linked worktree has).
pub fn toplevel(path: &Path) -> Option<PathBuf> {
    let real = resolve(path)?;
    real.ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok() && dir.join(".git").exists())
        .map(Path::to_path_buf)
}

/// `toplevel` for a path that need not be there: resolved as far as it exists, then the
/// nearest directory upwards holding `.git` (what the Python's `toplevel` does for any
/// path it is given; `ws open --preview` is given one by a person or a picker).
pub fn toplevel_of_any(path: &Path) -> Option<PathBuf> {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    let real = if path.is_absolute() {
        resolve_loosely(path)
    } else {
        resolve_loosely(&std::env::current_dir().ok()?.join(path))
    };
    real.ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

/// The project a remembered directory belongs to: its worktree, else itself when it holds a
/// project marker.
pub fn project_root(dir: &Path) -> Option<PathBuf> {
    if let Some(top) = toplevel(dir) {
        return Some(top);
    }
    MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
        .then(|| dir.to_path_buf())
}

/// Where a worktree's git directory is: `.git` itself, or what the `.git` file of a linked
/// worktree names (`gitdir: <path>`, relative to the worktree when it is relative).
fn gitdir(top: &Path) -> Option<PathBuf> {
    let dot = top.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let named = Path::new(text.trim().strip_prefix("gitdir:")?.trim()).to_path_buf();
    if named.is_absolute() {
        Some(named)
    } else {
        Some(resolve_loosely(&top.join(named)))
    }
}

/// A worktree as a project: read from the git files themselves, no git process. A linked
/// worktree's git directory is `<main>/.git/worktrees/<name>`.
pub fn describe(top: PathBuf) -> Project {
    let dir = gitdir(&top);
    let main = dir.as_ref().and_then(|dir| {
        let worktrees = dir.parent()?;
        let dot = worktrees.parent()?;
        (worktrees.file_name()? == "worktrees" && dot.file_name()? == ".git")
            .then(|| dot.parent().map(Path::to_path_buf))?
    });
    // `HEAD` is `ref: refs/heads/<branch>`, or a commit when detached (its first ten
    // characters are shown). One that cannot be read, or is not text, gives no branch.
    let branch = dir
        .and_then(|dir| std::fs::read_to_string(dir.join("HEAD")).ok())
        .map(|head| {
            let head = head.trim_matches(crate::palette::wrap::is_python_space);
            if head.starts_with("ref:") {
                head.strip_prefix("ref: refs/heads/")
                    .unwrap_or(head)
                    .to_string()
            } else {
                head.chars().take(10).collect()
            }
        })
        .unwrap_or_default();
    Project {
        path: top,
        main,
        branch,
        sources: BTreeSet::new(),
        score: 0.0,
    }
}

/// The linked worktrees of a main worktree: each `<top>/.git/worktrees/<name>/gitdir`
/// names the `.git` file of one.
fn linked_worktrees(top: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(top.join(".git").join("worktrees")) else {
        return Vec::new();
    };
    // In the order of their names: it is the order they are found in, which `ws open`
    // keeps for projects nothing else tells apart.
    let mut records: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    records.sort();
    records
        .into_iter()
        .filter_map(|record| {
            let text = std::fs::read_to_string(record.join("gitdir")).ok()?;
            // The directory holding the `.git` file named. A record that names no
            // directory (empty, or a bare name) names the current one.
            let worktree = match Path::new(text.trim()).parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
                _ => PathBuf::from("."),
            };
            worktree.is_dir().then_some(worktree)
        })
        .collect()
}

/// The subdirectories of `dir` whose names do not start with a dot.
fn children(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        })
        .collect();
    found.sort();
    found
}

/// Every project found, each once (by its resolved path), in the order it was first found:
/// what zoxide remembers, then the roots, then what was opened before, then the linked
/// worktrees of those. Never the home directory or a filesystem root. (Completion sorts
/// the labels, so the order here is `ws open`'s alone: it is what breaks a tie there.)
/// `opened`: those that were opened before, as one look at the registry found them (without an entry a
/// word can name another project).
pub fn discover(prefs: &toml::Table, opened: Vec<PathBuf>) -> Vec<Project> {
    let mut found = Found {
        home: paths::home().ok().and_then(|home| resolve(&home)),
        list: Vec::new(),
        at: BTreeMap::new(),
    };

    for (score, dir) in zoxide_dirs() {
        let dir = if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir
        };
        if dir.is_dir()
            && let Some(top) = project_root(&dir)
        {
            found.add(&top, "zoxide", score);
        }
    }
    for root in roots(prefs) {
        if !root.is_dir() {
            continue;
        }
        for child in children(&root) {
            if child.join(".git").exists() {
                found.add(&child, "root", 0.0);
            } else {
                for grand in children(&child) {
                    if grand.join(".git").exists() {
                        found.add(&grand, "root", 0.0);
                    }
                }
            }
        }
    }
    for path in opened {
        let path = if path.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            path
        };
        if path.is_dir() {
            found.add(&path, "opened", 0.0);
        }
    }
    let mains: Vec<PathBuf> = found
        .list
        .iter()
        .map(|project| project.path.clone())
        .filter(|path| path.join(".git").is_dir())
        .collect();
    for main in mains {
        for worktree in linked_worktrees(&main) {
            found.add(&worktree, "worktree", 0.0);
        }
    }
    if let Some(repo) = paths::repo().ok().and_then(|repo| resolve(&repo))
        && let Some(index) = found.at.get(&repo)
    {
        found.list[*index].sources.insert("workstation");
    }
    found.list
}

/// What discovery has found so far: each project once, in the order it was first found.
struct Found {
    home: Option<PathBuf>,
    list: Vec<Project>,
    at: BTreeMap<PathBuf, usize>,
}

impl Found {
    fn add(&mut self, path: &Path, source: &'static str, score: f64) {
        let Some(real) = resolve(path) else { return };
        if Some(&real) == self.home.as_ref() || real.parent().is_none() || !real.is_dir() {
            return;
        }
        let index = match self.at.get(&real) {
            Some(index) => *index,
            None => {
                self.at.insert(real.clone(), self.list.len());
                self.list.push(describe(real));
                self.list.len() - 1
            }
        };
        self.list[index].sources.insert(source);
        // (Python's `max(a, b)`: the first of the two unless the second is greater.)
        if score > self.list[index].score {
            self.list[index].score = score;
        }
    }
}

/// The labels of every project, each once, sorted: what `ws open <Tab>` offers.
pub fn labels(prefs: &toml::Table) -> Vec<OsString> {
    let mut labels: Vec<OsString> = discover(prefs, paths_in(&registry()))
        .iter()
        .map(Project::label)
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form a resolved Windows path is used in, against what CPython 3.14's
    /// `ntpath.realpath` does with the same two texts (read from its source: the prefix is
    /// kept when the path was asked for with it; `\\?\UNC\` becomes `\\`; `\\?\X:\` loses
    /// the prefix; any other extended path, a volume by its GUID, is left). No share or
    /// drive is touched: it is text.
    #[test]
    fn a_resolved_windows_path_is_put_as_python_puts_it() {
        for (resolved, asked, want) in [
            // An ordinary drive path.
            (
                r"\\?\C:\Users\me\proj",
                r"C:\Users\me\proj",
                r"C:\Users\me\proj",
            ),
            (r"\\?\C:\Users\me\proj", r"proj", r"C:\Users\me\proj"),
            (r"\\?\C:\", r"C:\", r"C:\"),
            // An ordinary UNC path: the same share is one path, however it was resolved.
            (
                r"\\?\UNC\server\share\proj",
                r"\\server\share\proj",
                r"\\server\share\proj",
            ),
            (
                r"\\?\UNC\server\share\proj",
                r"//server/share/proj",
                r"\\server\share\proj",
            ),
            (r"\\?\UNC\server\share", r"Z:\", r"\\server\share"),
            // Asked for in the extended form: kept as the system gave it, drive or share.
            (
                r"\\?\C:\Users\me\proj",
                r"\\?\C:\Users\me\proj",
                r"\\?\C:\Users\me\proj",
            ),
            (
                r"\\?\UNC\server\share\proj",
                r"\\?\UNC\server\share\proj",
                r"\\?\UNC\server\share\proj",
            ),
            (
                r"\\?\UNC\server\share\proj",
                r"//?/UNC/server/share/proj",
                r"\\?\UNC\server\share\proj",
            ),
            // A volume by its GUID has no other name.
            (
                r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\proj",
                r"D:\proj",
                r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\proj",
            ),
            // Not in the extended form at all: as it is.
            (r"C:\Users\me", r"C:\Users\me", r"C:\Users\me"),
            (
                r"\\server\share\x",
                r"\\server\share\x",
                r"\\server\share\x",
            ),
            // `UNC` as an ordinary directory name on a drive is not a share.
            (r"\\?\C:\UNC\x", r"C:\UNC\x", r"C:\UNC\x"),
        ] {
            assert_eq!(
                plain_windows_path(resolved, asked),
                want,
                "{resolved} asked as {asked}"
            );
        }
    }

    /// Below the home a path is written with `/` between its parts. On Unix a `\` is a
    /// character of a name and is kept; on Windows it is the separator.
    #[test]
    fn a_backslash_is_a_separator_on_windows_only() {
        let below = r"projects\back\slash";
        if cfg!(windows) {
            assert_eq!(as_posix(below), "projects/back/slash");
        } else {
            assert_eq!(as_posix(below), below);
            assert_eq!(as_posix(r"a/b\c"), r"a/b\c");
        }
    }
}
