//! Finding the projects on this host, without changing anything.
//!
//! The same sources and the same rules as the Python's `workspace.discover`: what zoxide
//! remembers, the configured roots two levels down, what `ws open` has opened before (the
//! registry), and the linked worktrees of what those find. Nothing here writes: the
//! preferences and the registry are read, and zoxide is asked.
//!
//! A project is a directory. Its identity is its resolved path; what a person sees and
//! types is its label.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The resolved directory.
    pub path: PathBuf,
    /// The main worktree, when this is one of its linked worktrees.
    pub main: Option<PathBuf>,
}

impl Project {
    /// A linked worktree is named after its main one too, unless they share a name:
    /// `ws` and its worktree `fix` is `ws-fix`.
    pub fn label(&self) -> String {
        let name = |path: &Path| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let own = name(&self.path);
        if let Some(main) = &self.main
            && main != &self.path
            && name(main) != own
        {
            return format!("{}-{own}", name(main));
        }
        if own.is_empty() {
            "root".to_string()
        } else {
            own
        }
    }
}

/// `projects.toml`, or nothing. A file that cannot be read as TOML is said on stderr and
/// then ignored, so a typo there never takes completion or `ws open` away.
pub fn load_prefs() -> toml::Table {
    let Ok(path) = paths::config_dir().map(|dir| dir.join("projects.toml")) else {
        return toml::Table::new();
    };
    let text = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return toml::Table::new(),
        Err(error) => {
            eprintln!("ws: {}: {error} (ignored)", tilde(&path));
            return toml::Table::new();
        }
    };
    let parsed = String::from_utf8(text)
        .map_err(|_| "not UTF-8".to_string())
        .and_then(|text| toml::from_str::<toml::Table>(&text).map_err(|e| reason(&e)));
    match parsed {
        Ok(table) => table,
        Err(why) => {
            eprintln!("ws: {}: {why} (ignored)", tilde(&path));
            toml::Table::new()
        }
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
        Ok(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
        Err(_) => path.display().to_string(),
    }
}

/// mise's `~/x` spelling as a real path.
fn expand(target: &str) -> PathBuf {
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
            .map(|root| match root {
                toml::Value::String(text) => expand(text),
                other => PathBuf::from(other.to_string()),
            })
            .collect();
    }
    match std::env::var_os("PROJECT_ROOT").filter(|root| !root.is_empty()) {
        Some(root) => vec![PathBuf::from(root)],
        None => vec![paths::home().unwrap_or_default().join("projects")],
    }
}

/// The directories `ws open` has opened before. A registry that is missing, is not JSON or
/// is not the shape `ws open` writes gives none; it is never an error here.
fn registry_paths() -> Vec<PathBuf> {
    let Ok(file) = paths::state_dir().map(|dir| dir.join("workspaces.json")) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Object(doc)) = serde_json::from_str::<serde_json::Value>(&text)
    else {
        return Vec::new();
    };
    let Some(serde_json::Value::Object(workspaces)) = doc.get("workspaces") else {
        return Vec::new();
    };
    workspaces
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
fn zoxide_dirs() -> Vec<PathBuf> {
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
            let (score, path) = line.trim().split_once(' ')?;
            score.parse::<f64>().ok()?;
            Some(PathBuf::from(path.trim()))
        })
        .collect()
}

/// What `command` prints, if it finishes in time. Its stdin is closed and its stderr is not
/// shown: a helper's complaint must not land in a prompt that is being completed.
pub fn output_within(mut command: Command, limit: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut bytes);
        bytes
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
    let bytes = reader.join().ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `path` with links followed and made absolute, or `None` when it is not there.
fn resolve(path: &Path) -> Option<PathBuf> {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    let real = path.canonicalize().ok()?;
    // Windows gives a resolved path its `\\?\` form; a path is compared and shown without.
    #[cfg(windows)]
    if let Some(plain) = real.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
        && !plain.starts_with("UNC\\")
    {
        return Some(PathBuf::from(plain));
    }
    Some(real)
}

/// The worktree containing `path`: the nearest directory, from it upwards, holding `.git`
/// (a directory, or the file a linked worktree has).
pub fn toplevel(path: &Path) -> Option<PathBuf> {
    let real = resolve(path)?;
    real.ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok() && dir.join(".git").exists())
        .map(Path::to_path_buf)
}

/// The project a remembered directory belongs to: its worktree, else itself when it holds a
/// project marker.
fn project_root(dir: &Path) -> Option<PathBuf> {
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
        // Resolved where it exists; left as written where it does not, as it is only read.
        let joined = top.join(named);
        Some(resolve(&joined).unwrap_or(joined))
    }
}

/// A worktree as a project: read from the git files themselves, no git process. A linked
/// worktree's git directory is `<main>/.git/worktrees/<name>`.
fn describe(top: PathBuf) -> Project {
    let main = gitdir(&top).and_then(|dir| {
        let worktrees = dir.parent()?;
        let dot = worktrees.parent()?;
        (worktrees.file_name()? == "worktrees" && dot.file_name()? == ".git")
            .then(|| dot.parent().map(Path::to_path_buf))?
    });
    Project { path: top, main }
}

/// The linked worktrees of a main worktree: each `<top>/.git/worktrees/<name>/gitdir`
/// names the `.git` file of one.
fn linked_worktrees(top: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(top.join(".git").join("worktrees")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let text = std::fs::read_to_string(entry.path().join("gitdir")).ok()?;
            let worktree = Path::new(text.trim()).parent()?.to_path_buf();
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

/// Every project found, each once, keyed and ordered by its resolved path. Never the home
/// directory or a filesystem root.
pub fn discover(prefs: &toml::Table) -> Vec<Project> {
    let home = paths::home().ok().and_then(|home| resolve(&home));
    let mut found: BTreeMap<PathBuf, Project> = BTreeMap::new();
    let add = |path: &Path, found: &mut BTreeMap<PathBuf, Project>| {
        let Some(real) = resolve(path) else { return };
        if Some(&real) == home.as_ref() || real.parent().is_none() || !real.is_dir() {
            return;
        }
        found.entry(real.clone()).or_insert_with(|| describe(real));
    };

    for dir in zoxide_dirs() {
        if dir.is_dir()
            && let Some(top) = project_root(&dir)
        {
            add(&top, &mut found);
        }
    }
    for root in roots(prefs) {
        if !root.is_dir() {
            continue;
        }
        for child in children(&root) {
            if child.join(".git").exists() {
                add(&child, &mut found);
            } else {
                for grand in children(&child) {
                    if grand.join(".git").exists() {
                        add(&grand, &mut found);
                    }
                }
            }
        }
    }
    for path in registry_paths() {
        let path = if path.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            path
        };
        if path.is_dir() {
            add(&path, &mut found);
        }
    }
    let mains: Vec<PathBuf> = found
        .keys()
        .filter(|path| path.join(".git").is_dir())
        .cloned()
        .collect();
    for main in mains {
        for worktree in linked_worktrees(&main) {
            add(&worktree, &mut found);
        }
    }
    found.into_values().collect()
}

/// The labels of every project, each once, sorted: what `ws open <Tab>` offers.
pub fn labels(prefs: &toml::Table) -> Vec<String> {
    let mut labels: Vec<String> = discover(prefs).iter().map(Project::label).collect();
    labels.sort();
    labels.dedup();
    labels
}
