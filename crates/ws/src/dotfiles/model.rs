//! What mise manages, file by file: what is live, what the repo intends, what both last
//! agreed on, and so what happened to each file since.
//!
//! Built from `mise dot status --json` (mise knows its entries; ws never re-reads the config
//! for that), the live and source files, and the baseline store. Only `copy` and `template`
//! entries are modelled: mise's own history covers `track`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::backup::{BackupSet, LOCAL_EDIT, NO_BASELINE};
use super::store::Store;
use crate::core::{fs, paths, process};

/// What happened to a file since the live copy and the repo last agreed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Live matches the repo.
    Sync,
    /// Same content, different executable bit.
    Mode,
    /// Edited here; the repo has not changed.
    Local,
    /// The repo changed; the live file has not.
    Repo,
    /// Both changed.
    Both,
    /// Live and repo differ, with no baseline to tell which side changed.
    NoBase,
    /// In the repo, never deployed here.
    Missing,
    /// Deleted here; the repo still has it.
    Deleted,
    /// The repo dropped it; the live copy is unchanged.
    Removed,
    /// A template whose render could not be rebuilt to compare.
    Unknown,
    /// The entry's source is missing.
    SourceMissing,
}

/// One `[dotfiles]` entry, as mise reports it.
#[derive(Debug)]
pub struct Entry {
    /// As mise prints it: `~/.config/zellij`.
    pub target: String,
    /// The live path.
    pub path: PathBuf,
    pub source: PathBuf,
    /// `copy` or `template`.
    pub mode: String,
    /// `applied`, `missing`, `differs`, `source_missing`.
    pub state: String,
    /// The file that declares it.
    pub config: Option<PathBuf>,
    pub exclude: Vec<String>,
}

impl Entry {
    pub fn template(&self) -> bool {
        self.mode == "template"
    }

    pub fn is_dir(&self) -> bool {
        self.source.is_dir() || (!self.source.exists() && self.path.is_dir())
    }

    /// Whether any component of `rel` (a `/`-separated path inside the entry) matches one
    /// of the entry's exclude patterns.
    pub fn excluded(&self, rel: &str) -> bool {
        rel.split('/')
            .any(|part| self.exclude.iter().any(|pattern| fnmatch(pattern, part)))
    }
}

/// One managed file: an entry that is a file, or one file inside a directory entry.
#[derive(Debug)]
pub struct Item {
    pub entry: Rc<Entry>,
    pub live: PathBuf,
    /// copy: the source file; template: the template.
    pub source: PathBuf,
    /// The file's baseline key.
    pub key: String,
    /// `None`: the live file does not exist.
    pub live_data: Option<Vec<u8>>,
    /// `None`: not in the repo (meaningful only when `intended_known`).
    pub intended: Option<Vec<u8>>,
    pub intended_known: bool,
    pub base: Option<Vec<u8>>,
    pub has_base: bool,
    pub exec_diff: bool,
    pub note: String,
    /// Each file this item was read from, as it was then: a plan made from the item writes
    /// nothing if any of them has changed since (`reconcile::execute`).
    pub seen: Vec<(PathBuf, fs::Fingerprint)>,
}

impl Class {
    /// The class in words, as the listing and its JSON give it.
    pub fn label(self) -> &'static str {
        match self {
            Class::Sync => "in sync",
            Class::Mode => "mode differs",
            Class::Local => "local edit",
            Class::Repo => "repo change",
            Class::Both => "both changed",
            Class::NoBase => "no baseline",
            Class::Missing => "not deployed",
            Class::Deleted => "deleted locally",
            Class::Removed => "removed from repo",
            Class::Unknown => "can't render",
            Class::SourceMissing => "source missing",
        }
    }

    /// The short tag the picker and the listing show, and its colour (an SGR code).
    pub fn tag(self) -> (&'static str, &'static str) {
        match self {
            Class::Local => ("local", "33"),
            Class::Repo => ("repo", "34"),
            Class::Both => ("both", "31"),
            Class::NoBase => ("?", "35"),
            Class::Missing => ("new", "34"),
            Class::Deleted => ("deleted", "33"),
            Class::Removed => ("removed", "34"),
            Class::Mode => ("mode", "36"),
            Class::Unknown => ("render?", "31"),
            Class::SourceMissing => ("no source", "31"),
            Class::Sync => ("ok", "32"),
        }
    }
}

impl Item {
    /// One line saying what happened, for the listing, the picker and the preview.
    pub fn why(&self, home: &Path) -> String {
        let fixed = match self.class() {
            Class::Both => {
                let here = if self.live_data.is_none() {
                    "deleted here"
                } else {
                    "edited here"
                };
                let there = if self.intended.is_none() {
                    "removed from the repo"
                } else {
                    "changed in the repo"
                };
                return format!("{here} and {there} since the last deploy");
            }
            Class::Unknown if !self.note.is_empty() => return self.note.clone(),
            Class::SourceMissing => {
                return format!(
                    "the entry's source is missing: {}",
                    tilde(&self.entry.source, home)
                );
            }
            Class::Local => "edited here since the last deploy; the repo hasn't changed",
            Class::Repo => "the repo changed since the last deploy; the live file hasn't",
            Class::NoBase => {
                "live and repo differ, and there is no baseline to tell which side changed"
            }
            Class::Missing => "in the repo, never deployed here",
            Class::Deleted => "deleted here since the last deploy; the repo still has it",
            Class::Removed => {
                "the repo dropped it since the last deploy; the live copy is unchanged"
            }
            Class::Mode => "same content, different executable bit",
            Class::Unknown => "couldn't rebuild mise's render to compare",
            Class::Sync => "live matches the repo",
        };
        fixed.to_string()
    }

    /// A file inside a directory entry: acted on alone, never through the whole entry.
    pub fn in_dir(&self) -> bool {
        self.live != self.entry.path
    }

    pub fn class(&self) -> Class {
        if self.entry.state == "source_missing" && !self.in_dir() {
            return Class::SourceMissing;
        }
        if !self.intended_known {
            return Class::Unknown;
        }
        let (live, want, base) = (&self.live_data, &self.intended, &self.base);
        if live.is_some() && want.is_some() && live == want {
            return if self.exec_diff {
                Class::Mode
            } else {
                Class::Sync
            };
        }
        if live.is_none() && want.is_none() {
            return Class::Sync;
        }
        if !self.has_base {
            return if live.is_none() {
                Class::Missing
            } else {
                Class::NoBase
            };
        }
        match (live != base, want != base) {
            (true, true) => Class::Both,
            (true, false) if live.is_none() => Class::Deleted,
            (true, false) => Class::Local,
            (false, true) if want.is_none() => Class::Removed,
            (false, true) => Class::Repo,
            (false, false) => Class::Sync,
        }
    }
}

#[derive(Debug, Default)]
pub struct Model {
    pub entries: Vec<Rc<Entry>>,
    /// Both sides of every other entry (a link, or a file that mise tracks, whose source is empty): `ws`
    /// leaves those to mise.
    pub others: Vec<PathBuf>,
    pub items: Vec<Item>,
    /// Line and block edits mise has not applied.
    pub edits: Vec<Value>,
    /// Why the model could not be built. Not empty means: nothing is known about any file.
    pub errors: Vec<String>,
    /// The config root that mise named in the very answer that this was built from.
    pub root: Option<String>,
    pub status_ok: bool,
}

/// What is not said of a block that differs: nothing here compares what lies between the lines that mark one.
const MARKED: &str = ", but an edit inside a marked block is not looked for, and is lost";

impl Model {
    /// How many files were looked at, with what is `said` of them, and what that is not said of.
    pub fn checked(&self, said: &str) -> String {
        let files = self.items.len();
        // (mise says "missing" of a line, and of a block that is not in the file: nothing is lost there.)
        let differs = self.edits.iter().any(|edit| edit["state"] != "missing");
        let but = if differs { MARKED } else { "" };
        format!("{files} managed file(s){said}{but}")
    }

    /// The items that are not in sync.
    pub fn pending(&self) -> Vec<&Item> {
        self.items
            .iter()
            .filter(|item| item.class() != Class::Sync)
            .collect()
    }

    /// Render every template that differs, through mise (`render`): reconcile needs each
    /// one's intended content to say what happened to it. One that cannot be rendered keeps
    /// the reason in its note and is `Class::Unknown`: said, never guessed.
    pub fn render_templates(&mut self) {
        for item in &mut self.items {
            if item.intended_known || !item.entry.template() || item.entry.state == "source_missing"
            {
                continue;
            }
            match render(&item.entry, item.live_data.as_deref()) {
                // (mise's words are about the file as it was then, and not as it was read before.)
                Ok(_) if !fs::is_as_seen(&item.seen[0]) => item.note = fs::SAVED.into(),
                Ok(rendered) => {
                    item.intended = Some(rendered);
                    item.intended_known = true;
                    item.note.clear();
                    item.exec_diff = item.live_data.is_some()
                        && fs::is_executable(&item.entry.path)
                            != fs::is_executable(&item.entry.source);
                }
                Err(unknown) => item.note = unknown.why,
            }
        }
    }
}

/// `name` against a shell pattern (`*`, `?`, `[abc]`, `[!abc]`, ranges), as Python's
/// `fnmatch.fnmatch` matches one path component; case-insensitive on Windows, as there.
pub fn fnmatch(pattern: &str, name: &str) -> bool {
    let fold = |text: &str| -> Vec<char> {
        if cfg!(windows) {
            text.to_lowercase().chars().collect()
        } else {
            text.chars().collect()
        }
    };
    glob(&fold(pattern), &fold(name))
}

/// One piece of a pattern.
enum Piece {
    /// `*`: any run of characters, none included.
    Star,
    /// `?`: any one character.
    Any,
    /// `[abc]`, `[a-z]`, `[!abc]`.
    Class {
        negate: bool,
        set: Vec<char>,
    },
    Literal(char),
}

fn pieces(pattern: &[char]) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < pattern.len() {
        match pattern[i] {
            '*' => out.push(Piece::Star),
            '?' => out.push(Piece::Any),
            '[' => match class_end(&pattern[i + 1..]) {
                // No closing bracket: the '[' is an ordinary character.
                None => out.push(Piece::Literal('[')),
                Some(end) => {
                    let inside = &pattern[i + 1..i + 1 + end];
                    let (negate, set) = match inside.split_first() {
                        Some((&'!', set)) => (true, set),
                        _ => (false, inside),
                    };
                    out.push(Piece::Class {
                        negate,
                        set: set.to_vec(),
                    });
                    i += end + 1;
                }
            },
            c => out.push(Piece::Literal(c)),
        }
        i += 1;
    }
    out
}

/// Matches in time proportional to pattern length times name length: on a mismatch after a
/// `*`, only the most recent `*` is ever retried, one character further on. (Trying every
/// split at every `*` takes exponential time on a pattern such as `*a*a*a*b`, and this runs
/// inside mise's bootstrap.)
fn glob(pattern: &[char], name: &[char]) -> bool {
    let pattern = pieces(pattern);
    let (mut p, mut n) = (0, 0);
    let mut retry: Option<(usize, usize)> = None; // the piece after the last `*`, and where it was tried
    while n < name.len() {
        let matched = match pattern.get(p) {
            Some(Piece::Star) => {
                retry = Some((p + 1, n));
                p += 1;
                continue;
            }
            Some(Piece::Any) => true,
            Some(Piece::Class { negate, set }) => in_class(set, name[n]) != *negate,
            Some(Piece::Literal(c)) => *c == name[n],
            None => false,
        };
        if matched {
            p += 1;
            n += 1;
        } else if let Some((after_star, tried)) = retry {
            // Let the `*` take one more character and try again from there.
            retry = Some((after_star, tried + 1));
            p = after_star;
            n = tried + 1;
        } else {
            return false;
        }
    }
    pattern[p..]
        .iter()
        .all(|piece| matches!(piece, Piece::Star))
}

/// The index of the `]` that closes a class starting just after its `[`. A `]` straight
/// after the `[` (or after `[!`) is a member, not the end.
fn class_end(after_bracket: &[char]) -> Option<usize> {
    let mut i = usize::from(after_bracket.first() == Some(&'!'));
    if after_bracket.get(i) == Some(&']') {
        i += 1;
    }
    (i..after_bracket.len()).find(|&j| after_bracket[j] == ']')
}

fn in_class(set: &[char], c: char) -> bool {
    let mut i = 0;
    while i < set.len() {
        if i + 2 < set.len() && set[i + 1] == '-' {
            if set[i] <= c && c <= set[i + 2] {
                return true;
            }
            i += 3;
        } else {
            if set[i] == c {
                return true;
            }
            i += 1;
        }
    }
    false
}

/// mise's `~/x` spelling as a real path.
pub fn expand(target: &str, home: &Path) -> PathBuf {
    if target == "~" {
        return home.to_path_buf();
    }
    match target
        .strip_prefix("~/")
        .or_else(|| target.strip_prefix("~\\"))
    {
        Some(rest) => home.join(rest),
        None => PathBuf::from(target),
    }
}

/// A path for display: `~/…` under the home, with forward slashes.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".to_string(),
        Ok(rel) => format!("~/{}", posix(rel)),
        Err(_) => path.display().to_string(),
    }
}

fn posix(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The baseline key of a live file: its home-relative path with forward slashes, or
/// `abs:<path>` outside the home. The key goes into the index, which holds text, so a path
/// that is not valid UTF-8 is an error here, never a key with characters replaced.
pub fn key(path: &Path, home: &Path) -> Result<String> {
    let exact = |path: &Path| -> Result<String> {
        let mut parts = Vec::new();
        for part in path.components() {
            match part.as_os_str().to_str() {
                Some(text) => parts.push(text.to_string()),
                None => bail!(
                    "{} has a name that is not valid UTF-8, so it cannot be given a baseline",
                    path.display()
                ),
            }
        }
        Ok(parts.join("/"))
    };
    match path.strip_prefix(home) {
        Ok(rel) => exact(rel),
        // The whole path, with forward slashes (on Windows a drive keeps its colon).
        Err(_) => match path.to_str() {
            Some(text) if cfg!(windows) => Ok(format!("abs:{}", text.replace('\\', "/"))),
            Some(text) => Ok(format!("abs:{text}")),
            None => exact(path), // the error, with its message
        },
    }
}

#[cfg(test)]
thread_local! {
    /// What mise says to a unit test, which starts none.
    pub(crate) static SAID: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// `mise -C <home> dot status --json`, or why it could not be had.
pub fn status() -> std::result::Result<Value, String> {
    #[cfg(test)]
    if let Some(said) = SAID.with_borrow(Clone::clone) {
        return Ok(said);
    }
    let argv = process::mise_argv(["dot", "status", "--json"]).map_err(|e| format!("{e:#}"))?;
    let out = match Command::new(&argv[0])
        .args(&argv[1..])
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) => out,
        Err(error) => return Err(format!("mise could not be started ({error})")),
    };
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    if !out.status.success() {
        let said = if text(&out.stderr).is_empty() {
            text(&out.stdout)
        } else {
            text(&out.stderr)
        };
        return Err(if said.is_empty() {
            format!("mise dot status exited {}", out.status.code().unwrap_or(-1))
        } else {
            said
        });
    }
    // Strictly: output that is not valid UTF-8 is output that could not be read. Reading it
    // with characters replaced would change the very paths the check is about.
    let text = std::str::from_utf8(&out.stdout)
        .map_err(|e| format!("mise dot status --json: output that is not valid UTF-8 ({e})"))?;
    serde_json::from_str(text)
        .map_err(|e| format!("mise dot status --json: unreadable output ({e})"))
}

/// A template's intended content: the live file with mise's own diff applied, byte for
/// byte. ws never renders a template itself: mise does, and `mise dot diff` is how it says
/// what it would write. `Err` is why the render is not known.
///
/// A diff with no content hunk means the difference is not in the content (the mode alone),
/// so the intended content is the live file's.
pub fn render(entry: &Entry, live: Option<&[u8]>) -> std::result::Result<Vec<u8>, Unrendered> {
    let unknown = |why: String, said: &[u8]| Unrendered {
        why,
        said: said.to_vec(),
    };
    let argv = process::mise_argv(["dot", "diff", "--", entry.target.as_str()])
        .map_err(|e| unknown(format!("{e:#}"), b""))?;
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| unknown(format!("mise could not be started ({error})"), b""))?;
    // Everything mise said, for telling one unknown render from another.
    let said = [&out.stdout[..], b"\0", &out.stderr[..]].concat();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let last = stderr
            .trim()
            .lines()
            .last()
            .unwrap_or("mise dot diff failed");
        return Err(unknown(last.to_string(), &said));
    }
    if !out.stdout.windows(2).any(|pair| pair == b"@@") {
        return match no_hunk(&String::from_utf8_lossy(&out.stdout)) {
            Ok(()) => live.map(<[u8]>::to_vec).ok_or_else(|| {
                unknown(
                    "mise showed no content for a missing file".to_string(),
                    &said,
                )
            }),
            Err(why) => Err(unknown(why, &said)),
        };
    }
    super::diffs::apply_unified(live.unwrap_or_default(), &out.stdout).ok_or_else(|| {
        unknown(
            "mise's diff didn't apply to the live file, so its render is unknown".to_string(),
            &said,
        )
    })
}

/// A render that is not known.
pub struct Unrendered {
    /// Why, for a person.
    pub why: String,
    /// What mise printed (standard output, a NUL, standard error), as it printed it.
    pub said: Vec<u8>,
}

/// What a `mise dot diff` with no content hunk means. `Ok`: mise said the permissions differ
/// and nothing else, so the content is the live file's. Anything else is not known: mise
/// prints `binary content differs` and no hunk for a live file that is not valid UTF-8, and
/// that file's content does differ. Silence is never read as "the same".
fn no_hunk(said: &str) -> std::result::Result<(), String> {
    // The details are the indented lines under `dotfile differs: <target>`.
    let details: Vec<&str> = said
        .lines()
        .filter(|line| line.starts_with([' ', '\t']))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    match details
        .iter()
        .rev()
        .find(|line| !line.starts_with("permissions differ"))
    {
        Some(other) => Err(format!("mise showed no text diff: {other}")),
        None if details.is_empty() => Err("mise showed no difference to judge".to_string()),
        None => Ok(()),
    }
}

/// How a model is built. Templates that differ are not rendered here: their intended
/// content is unknown (`Class::Unknown`) and they are treated as at risk unless the baseline
/// holds the live file. (`ws apply` renders the ones it needs with `render`.)
pub struct Load<'a> {
    /// `None`: ask mise. A test gives the document itself.
    pub status: Option<Value>,
    pub home: &'a Path,
}

/// What is managed, as mise and the files say now, with the template files confirmed.
pub fn look(store: &Store, home: &Path) -> Model {
    confirmed(load(store, Load { status: None, home }), store, home)
}

/// `first`, where each template file that counts as deployed is what mise deployed. mise says that one is applied,
/// and its live file is read only after that: what a person saved in between would pass for mise's. So where the
/// baseline does not hold what was read, mise is asked once more and the file read again, and only one that was the
/// same before and after is taken for mise's.
pub fn confirmed(first: Model, store: &Store, home: &Path) -> Model {
    let is_unsure = |item: &Item| {
        item.entry.template() && item.entry.state == "applied" && item.live_data != item.base
    };
    let unsure = first.items.iter().filter(|it| is_unsure(it));
    let before: Vec<_> = unsure.map(|it| it.seen[0].clone()).collect();
    if before.is_empty() {
        return first;
    }
    let mut model = load(store, Load { status: None, home });
    // (What the first answer was about counts too, where there is no second one.)
    model.root = model.root.or(first.root);
    for item in &mut model.items {
        if is_unsure(item) && !before.contains(&item.seen[0]) {
            item.intended_known = false;
            item.note = "it was changed while mise was asked about it".into();
        }
    }
    model
}

pub fn load(store: &Store, how: Load) -> Model {
    let mut model = Model::default();
    let doc = match how.status {
        Some(doc) => doc,
        None => match status() {
            Ok(doc) => doc,
            Err(why) => {
                model.errors.push(why);
                return model;
            }
        },
    };
    model.status_ok = true;
    model.root = super::apply::config_root(&doc).map(str::to_string);
    if let Err(error) = build(&mut model, store, &doc, how.home) {
        // A file could not be read or keyed: nothing can be said about any of them.
        model.errors.push(format!("{error:#}"));
        model.items.clear();
        model.status_ok = false;
    }
    model
}

/// The modes whose files ws answers for: an apply overwrites the live file with content.
const MANAGED_MODES: [&str; 2] = ["copy", "template"];
/// The modes mise looks after without ws: links, and `track`, which has mise's own history.
const UNMANAGED_MODES: [&str; 3] = ["symlink", "symlink-each", "track"];
/// The states a managed entry can be in and ws can reason about. Anything else (an entry
/// mise would remove, a state a later mise adds) is one ws cannot judge.
const MANAGED_STATES: [&str; 4] = ["applied", "missing", "differs", "source_missing"];

/// The text of a field, when it is a string that is not empty.
fn string(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// The status document must be what the pinned mise prints, and say everything ws relies on:
///
/// - an object whose `files` is a list (and whose `edits`, if there, is a list);
/// - every entry an object with a `target`, a `mode` and a `state`, each a string that is
///   not empty, and a mode that ws knows;
/// - every entry ws answers for (`copy`, `template`) also with a state ws can reason about
///   and a source: `origin.source`, else `source`, a string that is not empty.
///
/// Anything else is not "no managed files" and is not "this file is safe": it is a status
/// that could not be read, and nothing may be concluded from it. Fields mise prints that ws
/// does not use (`nested`, `omitted`, `history`, `origin.environment`) are not looked at.
pub fn validate_status(doc: &Value) -> Result<&Vec<Value>> {
    const WHAT: &str = "mise dot status --json: not the document ws reads";
    let Some(doc) = doc.as_object() else {
        bail!("{WHAT} (not an object)")
    };
    let Some(files) = doc.get("files").and_then(Value::as_array) else {
        bail!("{WHAT} (no list of files)");
    };
    if doc.get("edits").is_some_and(|edits| !edits.is_array()) {
        bail!("{WHAT} (`edits` is not a list)");
    }
    for (n, file) in files.iter().enumerate() {
        let Some(file) = file.as_object() else {
            bail!("{WHAT} (entry {n} is not an object)")
        };
        let Some(target) = string(file.get("target")) else {
            bail!("{WHAT} (entry {n} has no target)")
        };
        let Some(mode) = string(file.get("mode")) else {
            bail!("{WHAT} ({target} has no mode)")
        };
        let Some(state) = string(file.get("state")) else {
            bail!("{WHAT} ({target} has no state)")
        };
        if UNMANAGED_MODES.contains(&mode) {
            continue;
        }
        if !MANAGED_MODES.contains(&mode) {
            bail!("{WHAT} ({target} has mode `{mode}`, which this ws does not know)");
        }
        if !MANAGED_STATES.contains(&state) {
            bail!("{WHAT} ({target} is in state `{state}`, which this ws cannot judge)");
        }
        let origin = match file.get("origin") {
            None | Some(Value::Null) => None,
            Some(Value::Object(origin)) => Some(origin),
            Some(_) => bail!("{WHAT} ({target} has an origin that is not an object)"),
        };
        if let Some(origin) = origin {
            for field in ["source", "config"] {
                if origin
                    .get(field)
                    .is_some_and(|value| !value.is_null() && !value.is_string())
                {
                    bail!("{WHAT} ({target} has an origin.{field} that is not text)");
                }
            }
        }
        if file
            .get("source")
            .is_some_and(|value| !value.is_null() && !value.is_string())
        {
            bail!("{WHAT} ({target} has a source that is not text)");
        }
        let source = origin
            .and_then(|origin| string(origin.get("source")))
            .or_else(|| string(file.get("source")));
        if source.is_none() {
            bail!("{WHAT} ({target} has no source)");
        }
    }
    Ok(files)
}

fn build(model: &mut Model, store: &Store, doc: &Value, home: &Path) -> Result<()> {
    let mut configs: HashMap<PathBuf, toml::Table> = HashMap::new();
    let text = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    for file in validate_status(doc)? {
        let Some(file) = file.as_object() else {
            continue;
        };
        let target = text(file.get("target"));
        let origin = file.get("origin").and_then(Value::as_object);
        let config = origin
            .and_then(|o| o.get("config"))
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty());
        let source = origin
            .and_then(|o| o.get("source"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| text(file.get("source")));
        let config = config.map(PathBuf::from);
        let entry = Rc::new(Entry {
            path: expand(&target, home),
            source: expand(&source, home),
            mode: text(file.get("mode")),
            state: text(file.get("state")),
            exclude: excludes(config.as_deref(), &target, &mut configs),
            config,
            target,
        });
        if entry.mode != "copy" && entry.mode != "template" {
            let sides = [&entry.path, &entry.source];
            model.others.extend(sides.map(PathBuf::clone));
            continue; // symlink and track entries: mise's own history covers `track`
        }
        if entry.template() && entry.source.is_dir() {
            bail!(
                "{} is a template entry whose source is a directory, which ws cannot model",
                entry.target
            );
        }
        model.entries.push(Rc::clone(&entry));
        if entry.is_dir() {
            model.items.extend(dir_items(&entry, store, home)?);
        } else {
            model.items.push(file_item(&entry, store, home)?);
        }
    }
    model.edits = doc
        .get("edits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|edit| {
            edit.is_object() && edit.get("state").and_then(Value::as_str) != Some("applied")
        })
        .cloned()
        .collect();
    Ok(())
}

/// The entry's `exclude` list, from the config file that declares it.
fn excludes(
    config: Option<&Path>,
    target: &str,
    cache: &mut HashMap<PathBuf, toml::Table>,
) -> Vec<String> {
    let Some(config) = config else {
        return Vec::new();
    };
    let table = cache.entry(config.to_path_buf()).or_insert_with(|| {
        std::fs::read_to_string(config)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or_default()
    });
    table
        .get("dotfiles")
        .and_then(toml::Value::as_table)
        .and_then(|dotfiles| dotfiles.get(target))
        .and_then(toml::Value::as_table)
        .and_then(|spec| spec.get("exclude"))
        .and_then(toml::Value::as_array)
        .map(|patterns| {
            patterns
                .iter()
                .map(|pattern| {
                    pattern
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| pattern.to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    fs::at_last(|| fs::read_bytes(path)).with_context(|| format!("can't read {}", path.display()))
}

/// Refuse a live path that is there but is not what the repo has: a directory where the repo
/// has a file, a file where it has a directory, or a file (or dangling link) where one of its
/// parent directories should be. mise, forced, replaces such a thing whole, and nothing here
/// can say what would be lost: the model cannot be built.
fn right_kind(live: &Path, is_dir: bool, home: &Path) -> Result<()> {
    let there = |path: &Path| path.symlink_metadata().is_ok();
    let what = |path: &Path| {
        format!(
            "{} is not what the repo has there (a {}), so ws cannot tell what an apply would replace",
            tilde(path, home),
            if path.is_dir() {
                "directory where the repo has a file"
            } else {
                "file where the repo has a directory"
            }
        )
    };
    if there(live) && live.is_dir() != is_dir {
        bail!(what(live));
    }
    for parent in live.ancestors().skip(1) {
        if parent == home || parent.parent().is_none() {
            break;
        }
        if there(parent) && !parent.is_dir() {
            bail!(what(parent));
        }
    }
    Ok(())
}

fn file_item(entry: &Rc<Entry>, store: &Store, home: &Path) -> Result<Item> {
    right_kind(&entry.path, false, home)?;
    let live = read(&entry.path)?;
    let source = read(&entry.source)?;
    let key = key(&entry.path, home)?;
    let base = store.content(&key);
    let mut item = Item {
        entry: Rc::clone(entry),
        live: entry.path.clone(),
        source: entry.source.clone(),
        key,
        has_base: base.is_some(),
        base,
        live_data: live,
        intended: None,
        intended_known: false,
        exec_diff: false,
        note: String::new(),
        seen: Vec::new(),
    };
    item.seen = vec![
        (
            entry.path.clone(),
            fs::fingerprint(&entry.path, item.live_data.as_deref()),
        ),
        (
            entry.source.clone(),
            fs::fingerprint(&entry.source, source.as_deref()),
        ),
    ];
    if entry.state == "source_missing" {
        return Ok(item);
    } else if source.is_none() && (entry.state != "applied" || item.live_data.is_some()) {
        // (As in `dir_items`: what nobody could look at is not what the repo has no more. It counts as that where mise had
        // called both sides the same and neither is there by now: nothing is lost by it.)
        bail!("{} is not there", entry.source.display());
    } else if !entry.template() {
        item.intended = source;
        item.intended_known = true;
    } else if entry.state == "applied" {
        item.intended = item.live_data.clone();
        item.intended_known = true;
    } else {
        item.note = "not rendered (hook mode)".into();
    }
    if item.live_data.is_some() && item.intended_known && item.intended.is_some() {
        item.exec_diff = fs::is_executable(&entry.path) != fs::is_executable(&entry.source);
    }
    Ok(item)
}

/// Every file of a directory entry: those in the source, and those the baseline remembers
/// (so a file the repo dropped is still seen). A file only the live directory has is not
/// managed and is never listed.
fn dir_items(entry: &Rc<Entry>, store: &Store, home: &Path) -> Result<Vec<Item>> {
    let mut rels: BTreeSet<String> = BTreeSet::new();
    // (One that is not there now, though mise does not call it missing, is not an empty one.)
    if entry.state != "source_missing" || entry.source.is_dir() {
        walk(entry, &entry.source, "", &mut rels)?;
    }
    right_kind(&entry.path, true, home)?;
    let base_key = key(&entry.path, home)?;
    let prefix = format!("{base_key}/");
    for known in store.keys_for(&entry.target) {
        // A key is a path inside the entry, name by name. One that is not (`..`, `.`, an
        // empty name, a drive or a root: a damaged or planted index) names nothing here.
        if let Some(rel) = known.strip_prefix(&prefix)
            && rel
                .split('/')
                .all(|name| !matches!(name, "" | "." | "..") && !name.contains(['\\', ':']))
            && !entry.excluded(rel)
        {
            rels.insert(rel.to_string());
        }
    }
    let mut items = Vec::new();
    for rel in rels {
        let live_path = join_rel(&entry.path, &rel);
        let source_path = join_rel(&entry.source, &rel);
        right_kind(&live_path, false, home)?;
        let live = read(&live_path)?;
        let want = read(&source_path)?;
        let key = key(&live_path, home)?;
        let base = store.content(&key);
        let exec_diff = live.is_some()
            && want.is_some()
            && fs::is_executable(&live_path) != fs::is_executable(&source_path);
        let seen = vec![
            (
                live_path.clone(),
                fs::fingerprint(&live_path, live.as_deref()),
            ),
            (
                source_path.clone(),
                fs::fingerprint(&source_path, want.as_deref()),
            ),
        ];
        items.push(Item {
            seen,
            entry: Rc::clone(entry),
            live: live_path,
            source: source_path,
            key,
            has_base: base.is_some(),
            base,
            live_data: live,
            intended: want,
            intended_known: true,
            exec_diff,
            note: String::new(),
        });
    }
    Ok(items)
}

fn join_rel(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// The files under `dir`, as `/`-separated paths from the entry's source. A directory whose
/// name is excluded is not entered; a symbolic link to a directory is not followed.
fn walk(entry: &Entry, dir: &Path, rel_dir: &str, rels: &mut BTreeSet<String>) -> Result<()> {
    for found in fs::entries(dir).with_context(|| format!("can't list {}", dir.display()))? {
        let Some(name) = found.file_name().to_str().map(str::to_string) else {
            bail!(
                "{} has a name that is not valid UTF-8, so it cannot be given a baseline",
                found.path().display()
            );
        };
        let rel = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        let kind = found.file_type()?;
        if kind.is_dir() {
            if !entry.excluded(&name) {
                walk(entry, &found.path(), &rel, rels)?;
            }
        } else if kind.is_symlink() && found.path().is_dir() {
            // Listed by a walk as a directory and not entered: not a file of the entry.
        } else if !entry.excluded(&rel) {
            rels.insert(rel);
        }
    }
    Ok(())
}

/// Baseline every file whose live copy matches the repo; forget files gone from both sides,
/// and entries no longer declared. Returns how many records changed.
pub fn record_agreed(model: &Model, store: &mut Store, how: &str) -> usize {
    let mut changed = 0;
    for item in &model.items {
        if item.class() != Class::Sync {
            continue;
        }
        match &item.live_data {
            Some(live) => {
                changed += usize::from(store.record(&item.key, live, &item.entry.target, how))
            }
            None if store.get(&item.key).is_some() => {
                store.forget(&item.key);
                changed += 1;
            }
            None => {}
        }
    }
    if model.status_ok && !model.entries.is_empty() {
        let declared: BTreeSet<&str> = model
            .entries
            .iter()
            .map(|entry| entry.target.as_str())
            .collect();
        let stale: Vec<String> = store
            .records()
            .filter(|(_, record)| {
                !record
                    .get("entry")
                    .and_then(Value::as_str)
                    .is_some_and(|entry| declared.contains(entry))
            })
            .map(|(key, _)| key.to_string())
            .collect();
        for key in stale {
            store.forget(&key);
            changed += 1;
        }
    }
    store.save();
    changed
}

/// Why an apply would lose this live file's content: `LOCAL_EDIT`, or `NO_BASELINE` when it
/// differs with nothing to say which side moved. `None` when it would not: the live file
/// matches the repo, the baseline holds it, or the apply leaves it alone.
pub fn at_risk(item: &Item) -> Option<&'static str> {
    let live = item.live_data.as_ref()?;
    // (As it was read, not as it is by now: the answer is the same each time, and who looks again sees the change.)
    let was_there = item.seen.get(1).is_none_or(|(_, seen)| seen.is_some());
    if item.class() == Class::SourceMissing && !was_there {
        return None; // mise refuses the whole apply and writes nothing
    }
    if item.intended_known && item.intended.as_ref() == Some(live) {
        return None;
    }
    if item.has_base && item.base.as_ref() == Some(live) {
        return None;
    }
    if item.intended_known && item.intended.is_none() {
        return None; // removed from the repo: an apply doesn't touch it
    }
    Some(if item.has_base {
        LOCAL_EDIT
    } else {
        NO_BASELINE
    })
}

/// Before an apply: back up every live file the apply would overwrite and the baseline does
/// not already hold (`at_risk`). Returns the set, and each such file that could not be backed
/// up, or that is not as it was read any more, with why; one failure does not stop the others.
pub fn snapshot(model: &Model, store_root: &Path) -> Result<(BackupSet, Vec<(PathBuf, String)>)> {
    let home = paths::home()?;
    let mut set = BackupSet::new(store_root, "pre-apply", &paths::repo()?, &home);
    let mut failed = Vec::new();
    for item in &model.items {
        let Some(why) = at_risk(item) else { continue };
        if let Err(error) = set.save(&item.live, item.live_data.as_deref(), why) {
            failed.push((item.live.clone(), describe(&error)));
        }
    }
    // (To keep them takes a while. What was saved meanwhile, in any of the files, is in no copy.)
    let seen = model.items.iter().flat_map(|it| &it.seen);
    let changed = seen.filter(|it| !fs::is_as_seen(it));
    failed.extend(changed.map(|(path, _)| (path.clone(), fs::SAVED.to_string())));
    Ok((set, failed))
}

/// An I/O error in the operating system's own words, without "(os error N)".
pub fn describe(error: &std::io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_with_no_hunk_is_the_mode_alone_only_when_mise_says_so() {
        // mise 2026.12.0's own words.
        assert_eq!(
            no_hunk(
                "dotfile differs: ~/.x\n  permissions differ: 0755 (current) -> 0644 (desired)\n"
            ),
            Ok(())
        );
        for (said, why) in [
            (
                "dotfile differs: ~/.x\n  content differs: a -> ~/.x\n  binary content differs\n",
                "mise showed no text diff: binary content differs",
            ),
            (
                "dotfile differs: ~/.x\n  content differs: a -> ~/.x\n  binary content differs\n  permissions differ: 0755 (current) -> 0644 (desired)\n",
                "mise showed no text diff: binary content differs",
            ),
            (
                "dotfile differs: ~/.x\n\tsomething new\n",
                "mise showed no text diff: something new",
            ),
            ("", "mise showed no difference to judge"),
            (
                "dotfile differs: ~/.x\n",
                "mise showed no difference to judge",
            ),
            (
                "permissions differ: not indented, so not a detail\n",
                "mise showed no difference to judge",
            ),
        ] {
            assert_eq!(no_hunk(said), Err(why.to_string()), "{said:?}");
        }
    }
    use super::super::reconcile::tests::in_a_process_of_its_own;
    use serde_json::json;

    /// A scratch home with a checkout, a state directory and helpers to describe entries.
    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ws-model-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("home/.config/mise/dotfiles")).unwrap();
            Scratch { dir }
        }
        fn home(&self) -> PathBuf {
            self.dir.join("home")
        }
        fn repo(&self) -> PathBuf {
            self.home().join(".config/mise")
        }
        fn write(&self, path: &Path, data: &[u8]) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        }
        fn store(&self) -> Store {
            Store::open(
                &self.dir.join("state/dotfiles"),
                &self.home().to_string_lossy(),
            )
        }
        /// A status document for entries given as (target, source under the repo, mode, state),
        /// and a config.toml declaring them with `exclude` lists.
        fn status(
            &self,
            entries: &[(&str, &str, &str, &str)],
            excludes: &[(&str, &[&str])],
        ) -> Value {
            let config = self.repo().join("config.toml");
            let mut toml = String::from("[dotfiles]\n");
            for (target, source, mode, _) in entries {
                let exclude = excludes
                    .iter()
                    .find(|(t, _)| t == target)
                    .map(|(_, patterns)| {
                        let list: Vec<String> =
                            patterns.iter().map(|p| format!("\"{p}\"")).collect();
                        format!(", exclude = [{}]", list.join(", "))
                    })
                    .unwrap_or_default();
                toml.push_str(&format!(
                    "\"{target}\" = {{ source = \"{source}\", mode = \"{mode}\"{exclude} }}\n"
                ));
            }
            std::fs::write(&config, toml).unwrap();
            let files: Vec<Value> = entries
                .iter()
                .map(|(target, source, mode, state)| {
                    let source = self.repo().join(source);
                    json!({"target": target, "source": source, "mode": mode, "state": state,
                           "origin": {"config": config, "config_root": self.home(), "source": source}})
                })
                .collect();
            json!({"files": files, "edits": [], "history": {}})
        }
        fn load(&self, store: &Store, status: Value) -> Model {
            load(
                store,
                Load {
                    status: Some(status),
                    home: &self.home(),
                },
            )
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A source whose listing fails, before its first entry or after some of them, or that of a directory in it, was not
    /// looked through. That is an error of the whole check, and never taken for what was seen until then. (Where the
    /// check can't run for another reason: `a_listing_that_ends_early_is_no_listing`, in `apply`.)
    #[test]
    fn a_source_that_is_not_listed_to_its_end_is_an_error() {
        let s = Scratch::new("cut-short");
        let source = s.repo().join("dotfiles/d");
        for at in ["one", "two", "in/one", "in/two", "in/side/one"] {
            s.write(&source.join(at), b"the repo's\n");
        }
        let store = s.store();
        let status = s.status(&[("~/d", "dotfiles/d", "copy", "differs")], &[]);
        let whole = s.load(&store, status.clone());
        assert_eq!((whole.errors.len(), whole.items.len()), (0, 5));
        let mut wrong = Vec::new();
        for cut in [
            source.clone(),
            source.join("in"),
            source.join("in").join("side"),
        ] {
            let all = std::fs::read_dir(&cut).unwrap().count();
            for seen in 0..=all {
                for kind in [
                    std::io::ErrorKind::PermissionDenied,
                    std::io::ErrorKind::NotFound,
                    std::io::ErrorKind::Other,
                ] {
                    let model =
                        fs::cut_short::listing(&cut, seen, kind, || s.load(&store, status.clone()));
                    if model.status_ok || model.errors.is_empty() || !model.items.is_empty() {
                        wrong.push((cut.clone(), seen, kind, model.items.len()));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
    }

    /// mise says that a source is missing. Whether it was is told by what was read, each time the same: one that comes or
    /// goes after that is a change, for whoever looks again.
    #[test]
    fn a_source_that_comes_back_meanwhile_is_a_change() {
        // (A backup asks where the home is, and another unit test changes that for the whole process.)
        if in_a_process_of_its_own("model", "a_source_that_comes_back_meanwhile_is_a_change")
            .is_none()
        {
            return;
        }
        for is_there in [false, true] {
            let s = Scratch::new(&format!("comes-back-{is_there}"));
            let source = s.repo().join("dotfiles").join("a");
            s.write(&s.home().join(".a"), b"an edit\n");
            if is_there {
                s.write(&source, b"a\n");
            }
            let store = s.store();
            let entries = [("~/.a", "dotfiles/a", "copy", "source_missing")];
            let model = s.load(&store, s.status(&entries, &[]));
            assert!(model.errors.is_empty(), "{:?}", model.errors);
            assert_eq!(at_risk(&model.items[0]).is_some(), is_there);
            if is_there {
                std::fs::remove_file(&source).unwrap();
            } else {
                s.write(&source, b"a\n");
            }
            assert_eq!(at_risk(&model.items[0]).is_some(), is_there);
            let (set, failed) = snapshot(&model, store.root()).unwrap();
            assert_eq!(set.saved.len(), usize::from(is_there));
            assert_eq!(failed, [(source, fs::SAVED.to_string())]);
        }
    }

    /// To keep the copies takes a while, and in it a person saves a file: the one that a copy was just made of, one
    /// that was as it is in the repo, or that one's source. No copy has it, so it counts as one that failed.
    #[test]
    fn what_is_saved_while_the_copies_are_made_is_not_backed_up() {
        // (A backup asks where the home is, and another unit test changes that for the whole process.)
        if in_a_process_of_its_own(
            "model",
            "what_is_saved_while_the_copies_are_made_is_not_backed_up",
        )
        .is_none()
        {
            return;
        }
        for saved in [
            None,
            Some("home/.a"),
            Some("home/.b"),
            Some("home/.config/mise/dotfiles/b"),
        ] {
            let s = Scratch::new(&format!(
                "copies-{}",
                saved.unwrap_or("none").replace(['/', '.'], "-")
            ));
            for (name, live) in [("a", "an edit\n"), ("b", "b\n")] {
                s.write(
                    &s.repo().join("dotfiles").join(name),
                    format!("{name}\n").as_bytes(),
                );
                s.write(&s.home().join(format!(".{name}")), live.as_bytes());
            }
            let entries = ["a", "b"].map(|name| (format!("~/.{name}"), format!("dotfiles/{name}")));
            let entries = entries
                .each_ref()
                .map(|(at, from)| (&at[..], &from[..], "copy", "differs"));
            let store = s.store();
            let model = s.load(&store, s.status(&entries, &[]));
            assert!(model.errors.is_empty(), "{:?}", model.errors);
            if let Some(path) = saved.map(|path| s.dir.join(path)) {
                fs::cut_short::meanwhile(move || {
                    std::fs::write(path, "saved meanwhile\n").unwrap()
                });
            }
            let (set, failed) = snapshot(&model, store.root()).unwrap();
            assert_eq!(set.saved.len(), 1, "{saved:?}");
            let expected = saved.map(|path| (s.dir.join(path), fs::SAVED.to_string()));
            assert_eq!(failed, expected.into_iter().collect::<Vec<_>>());
        }
    }

    fn item(live: Option<&[u8]>, want: Option<&[u8]>, base: Option<&[u8]>) -> Item {
        let entry = Rc::new(Entry {
            target: "~/f".into(),
            path: "/h/f".into(),
            source: "/r/f".into(),
            mode: "copy".into(),
            state: "differs".into(),
            config: None,
            exclude: vec![],
        });
        Item {
            entry,
            live: "/h/f".into(),
            source: "/r/f".into(),
            key: "f".into(),
            live_data: live.map(<[u8]>::to_vec),
            intended: want.map(<[u8]>::to_vec),
            intended_known: true,
            base: base.map(<[u8]>::to_vec),
            has_base: base.is_some(),
            exec_diff: false,
            note: String::new(),
            seen: Vec::new(),
        }
    }

    /// Every combination of live, repo and baseline being absent, equal or different.
    #[test]
    fn file_entry_classes() {
        let (a, b, c) = (
            Some(b"a".as_slice()),
            Some(b"b".as_slice()),
            Some(b"c".as_slice()),
        );
        let cases = [
            // live, repo, baseline -> class, at risk
            (a, a, a, Class::Sync, None),
            (a, a, None, Class::Sync, None),
            (a, a, b, Class::Sync, None),
            (None, None, a, Class::Sync, None),
            (None, None, None, Class::Sync, None),
            (b, a, a, Class::Local, Some(LOCAL_EDIT)),
            (a, b, a, Class::Repo, None),
            (b, c, a, Class::Both, Some(LOCAL_EDIT)),
            (b, a, None, Class::NoBase, Some(NO_BASELINE)),
            (None, a, None, Class::Missing, None),
            (None, a, a, Class::Deleted, None),
            (None, b, a, Class::Both, None),
            (a, None, a, Class::Removed, None),
            (b, None, a, Class::Both, None),
            (a, None, None, Class::NoBase, None),
        ];
        for (live, want, base, class, risk) in cases {
            let item = item(live, want, base);
            assert_eq!(
                item.class(),
                class,
                "live {live:?} repo {want:?} base {base:?}"
            );
            assert_eq!(
                at_risk(&item),
                risk,
                "live {live:?} repo {want:?} base {base:?}"
            );
        }
        // Same content, different executable bit.
        let mut mode = item(a, a, a);
        mode.exec_diff = true;
        assert_eq!((mode.class(), at_risk(&mode)), (Class::Mode, None));
        // A template whose render is not known: at risk unless the baseline holds the live file.
        let mut unknown = item(b, None, a);
        unknown.intended_known = false;
        assert_eq!(
            (unknown.class(), at_risk(&unknown)),
            (Class::Unknown, Some(LOCAL_EDIT))
        );
        let mut held = item(a, None, a);
        held.intended_known = false;
        assert_eq!((held.class(), at_risk(&held)), (Class::Unknown, None));
        let mut no_base = item(b, None, None);
        no_base.intended_known = false;
        assert_eq!(at_risk(&no_base), Some(NO_BASELINE));
    }

    #[test]
    fn excludes_match_any_component_as_fnmatch_does() {
        for (pattern, name, want) in [
            ("*.bak", "x.bak", true),
            ("*.bak", "x.bak2", false),
            (".vendor", ".vendor", true),
            ("?.txt", "a.txt", true),
            ("?.txt", "ab.txt", false),
            ("[abc]x", "bx", true),
            ("[!abc]x", "bx", false),
            ("[!abc]x", "dx", true),
            ("[a-c]1", "b1", true),
            ("[a-c]1", "d1", false),
            ("[]]", "]", true),
            ("[x", "[x", true),
            ("*", "", true),
            ("a*b*c", "aXXbYYc", true),
            ("a*b*c", "aXXbYY", false),
        ] {
            assert_eq!(fnmatch(pattern, name), want, "{pattern} against {name}");
        }
    }

    #[test]
    fn a_pattern_with_many_stars_is_matched_in_no_time() {
        // Exponential for a matcher that tries every split at every star: this one name
        // would not finish in a lifetime.
        let name = "a".repeat(200);
        let started = std::time::Instant::now();
        assert!(!fnmatch("*a*a*a*a*a*a*a*a*a*a*b", &name));
        assert!(fnmatch("*a*a*a*a*a*a*a*a*a*a*", &name));
        assert!(fnmatch("*[a-c]*?*a", &name));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    /// A real entry, as the pinned mise prints one, with one field changed or taken away.
    fn entry_with(change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Value {
        let mut entry = json!({
            "target": "~/.rc", "source": "~/.config/mise/dotfiles/rc", "mode": "copy", "state": "differs",
            "origin": {"config": "/h/.config/mise/config.toml", "config_root": "/h", "environment": [],
                       "source": "/h/.config/mise/dotfiles/rc"},
            "omitted": 0, "nested": 0,
        });
        change(entry.as_object_mut().unwrap());
        json!({"files": [entry], "edits": [], "history": {}})
    }

    #[test]
    fn a_status_that_does_not_say_what_ws_relies_on_is_an_error_not_a_model() {
        let s = Scratch::new("shape");
        let origin = |entry: &mut serde_json::Map<String, Value>| {
            entry["origin"].as_object_mut().unwrap().clone()
        };
        let cases: Vec<(&str, Value)> = vec![
            ("a list", json!([])),
            ("null", json!(null)),
            ("text", json!("x")),
            ("no files", json!({})),
            ("files not a list", json!({"files": {}})),
            ("an error object", json!({"error": "boom"})),
            ("edits not a list", json!({"files": [], "edits": {}})),
            ("entries that are not objects", json!({"files": [1, "x"]})),
            (
                "no target",
                entry_with(|e| {
                    e.remove("target");
                }),
            ),
            (
                "an empty target",
                entry_with(|e| {
                    e.insert("target".into(), json!(""));
                }),
            ),
            (
                "a target that is not text",
                entry_with(|e| {
                    e.insert("target".into(), json!(3));
                }),
            ),
            (
                "no mode",
                entry_with(|e| {
                    e.remove("mode");
                }),
            ),
            (
                "a mode ws does not know",
                entry_with(|e| {
                    e.insert("mode".into(), json!("merge"));
                }),
            ),
            (
                "no state",
                entry_with(|e| {
                    e.remove("state");
                }),
            ),
            (
                "an empty state",
                entry_with(|e| {
                    e.insert("state".into(), json!(""));
                }),
            ),
            (
                "a state that is not text",
                entry_with(|e| {
                    e.insert("state".into(), json!(null));
                }),
            ),
            (
                "a state ws cannot judge",
                entry_with(|e| {
                    e.insert("state".into(), json!("would_remove"));
                }),
            ),
            (
                "no source anywhere",
                entry_with(|e| {
                    e.remove("source");
                    let mut o = origin(e);
                    o.remove("source");
                    e.insert("origin".into(), Value::Object(o));
                }),
            ),
            (
                "empty sources",
                entry_with(|e| {
                    e.insert("source".into(), json!(""));
                    let mut o = origin(e);
                    o.insert("source".into(), json!(""));
                    e.insert("origin".into(), Value::Object(o));
                }),
            ),
            (
                "a source that is not text",
                entry_with(|e| {
                    e.insert("source".into(), json!(["x"]));
                }),
            ),
            (
                "an origin that is not an object",
                entry_with(|e| {
                    e.insert("origin".into(), json!("x"));
                }),
            ),
            (
                "an origin.source that is not text",
                entry_with(|e| {
                    let mut o = origin(e);
                    o.insert("source".into(), json!(7));
                    e.insert("origin".into(), Value::Object(o));
                }),
            ),
        ];
        for (what, doc) in cases {
            let model = s.load(&s.store(), doc.clone());
            assert!(!model.errors.is_empty(), "{what}: read as a status: {doc}");
            assert!(
                model.items.is_empty() && model.entries.is_empty() && !model.status_ok,
                "{what}"
            );
            assert!(
                model.errors[0].contains("not the document ws reads"),
                "{what}: {:?}",
                model.errors
            );
        }
    }

    #[test]
    fn what_mise_legitimately_prints_is_accepted() {
        let s = Scratch::new("legit");
        // Nothing managed.
        assert!(
            s.load(&s.store(), json!({"files": [], "edits": []}))
                .errors
                .is_empty()
        );
        // No `edits`, no `history`: both are optional to ws.
        assert!(validate_status(&json!({"files": []})).is_ok());
        // Every state ws reasons about, for both managed modes.
        for mode in MANAGED_MODES {
            for state in MANAGED_STATES {
                let doc = entry_with(|e| {
                    e.insert("mode".into(), json!(mode));
                    e.insert("state".into(), json!(state));
                });
                assert!(validate_status(&doc).is_ok(), "{mode} {state}");
            }
        }
        // The source may be given by either field alone.
        assert!(
            validate_status(&entry_with(|e| {
                e.remove("source");
            }))
            .is_ok()
        );
        assert!(
            validate_status(&entry_with(|e| {
                e.remove("origin");
            }))
            .is_ok()
        );
        assert!(
            validate_status(&entry_with(|e| {
                e.insert("origin".into(), json!(null));
            }))
            .is_ok()
        );
        // Entries mise looks after itself need nothing but a target, a mode and a state.
        for mode in UNMANAGED_MODES {
            let doc = entry_with(|e| {
                e.insert("mode".into(), json!(mode));
                e.insert("state".into(), json!("tracked"));
                e.remove("source");
                e.remove("origin");
            });
            assert!(validate_status(&doc).is_ok(), "{mode}");
        }
        // A field ws does not use, of a kind it has never seen, is not its business.
        assert!(
            validate_status(&entry_with(|e| {
                e.insert("something_new".into(), json!({"a": [1]}));
            }))
            .is_ok()
        );
    }

    /// The document the pinned mise printed on a real host (paths under the home rewritten).
    #[test]
    fn the_pinned_mises_own_status_is_accepted() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/mise-2026.12.0-dot-status.json");
        let doc: Value = serde_json::from_slice(&std::fs::read(fixture).unwrap()).unwrap();
        let files = validate_status(&doc).unwrap();
        assert_eq!(files.len(), 47);
        // And it is read as 47 managed entries, each with the source mise named.
        let s = Scratch::new("pinned");
        let model = s.load(&s.store(), doc);
        assert!(model.errors.is_empty(), "{:?}", model.errors);
        assert_eq!(model.entries.len(), 47);
        assert!(
            model
                .entries
                .iter()
                .all(|entry| entry.source.starts_with("/home/u/.config/mise/dotfiles"))
        );
    }

    #[test]
    fn directory_entry_is_per_file() {
        let s = Scratch::new("dir");
        let source = s.repo().join("dotfiles/app");
        let live = s.home().join(".config/app");
        s.write(&source.join("a.conf"), b"a\n");
        s.write(&source.join("sub/b.conf"), b"b\n");
        s.write(&source.join("sub/skip.bak"), b"x");
        s.write(&source.join(".vendor/big"), b"x");
        s.write(&source.join("keep/.gitkeep"), b"");
        s.write(&live.join("a.conf"), b"a\n");
        s.write(&live.join("sub/b.conf"), b"edited\n");
        s.write(&live.join("only-here.txt"), b"mine\n"); // unmanaged: never listed
        let status = s.status(
            &[("~/.config/app", "dotfiles/app", "copy", "differs")],
            &[("~/.config/app", &[".vendor", ".gitkeep", "*.bak"])],
        );
        let model = s.load(&s.store(), status);
        assert!(model.errors.is_empty(), "{:?}", model.errors);
        let seen: Vec<(String, Class)> = model
            .items
            .iter()
            .map(|i| (i.key.clone(), i.class()))
            .collect();
        assert_eq!(
            seen,
            [
                (".config/app/a.conf".to_string(), Class::Sync),
                (".config/app/sub/b.conf".to_string(), Class::NoBase)
            ]
        );
        assert!(model.items.iter().all(Item::in_dir));
    }

    #[test]
    fn removed_from_repo_and_deleted_locally() {
        let s = Scratch::new("removed");
        let source = s.repo().join("dotfiles/app");
        let live = s.home().join(".config/app");
        for name in ["stays", "dropped", "deleted"] {
            s.write(&source.join(name), name.as_bytes());
            s.write(&live.join(name), name.as_bytes());
        }
        let entries = [("~/.config/app", "dotfiles/app", "copy", "applied")];
        let mut store = s.store();
        assert_eq!(
            record_agreed(&s.load(&store, s.status(&entries, &[])), &mut store, "t"),
            3
        );

        std::fs::remove_file(source.join("dropped")).unwrap(); // the repo dropped it
        std::fs::remove_file(live.join("deleted")).unwrap(); // deleted here
        let store = s.store();
        let model = s.load(&store, s.status(&entries, &[]));
        let class = |name: &str| {
            model
                .items
                .iter()
                .find(|i| i.key.ends_with(name))
                .map(Item::class)
        };
        // The baseline remembers the dropped file, so it is still seen.
        assert_eq!(class("dropped"), Some(Class::Removed));
        assert_eq!(class("deleted"), Some(Class::Deleted));
        assert_eq!(class("stays"), Some(Class::Sync));
        // Neither is at risk: an apply does not touch a file the repo dropped, and there is
        // no live file to lose where it was deleted.
        assert!(model.items.iter().all(|i| at_risk(i).is_none()));
    }

    #[test]
    fn templates_are_judged_by_state_when_not_rendered() {
        let s = Scratch::new("template");
        s.write(&s.repo().join("dotfiles/rc.tera"), b"{{ x }}\n");
        s.write(&s.home().join(".rc"), b"rendered\n");
        let applied = s.status(&[("~/.rc", "dotfiles/rc.tera", "template", "applied")], &[]);
        let model = s.load(&s.store(), applied);
        // Applied: the live file is the render.
        assert_eq!(
            (model.items[0].class(), at_risk(&model.items[0])),
            (Class::Sync, None)
        );
        let mut store = s.store();
        assert_eq!(record_agreed(&model, &mut store, "t"), 1);

        // Differs, not rendered (hook mode): unknown, and never recorded.
        let differs = s.status(&[("~/.rc", "dotfiles/rc.tera", "template", "differs")], &[]);
        let model = s.load(&s.store(), differs.clone());
        assert_eq!(model.items[0].class(), Class::Unknown);
        assert_eq!(model.items[0].note, "not rendered (hook mode)");
        assert_eq!(at_risk(&model.items[0]), None); // the baseline holds the live content
        s.write(&s.home().join(".rc"), b"edited here\n");
        let model = s.load(&s.store(), differs);
        assert_eq!(at_risk(&model.items[0]), Some(LOCAL_EDIT));
        let mut store = s.store();
        assert_eq!(record_agreed(&model, &mut store, "t"), 0);
        assert_eq!(s.store().content(".rc").unwrap(), b"rendered\n"); // the render, never the edit
    }

    #[test]
    fn a_missing_source_is_said_and_nothing_is_at_risk() {
        let s = Scratch::new("nosource");
        s.write(&s.home().join(".rc"), b"live\n");
        let model = s.load(
            &s.store(),
            s.status(&[("~/.rc", "dotfiles/gone", "copy", "source_missing")], &[]),
        );
        assert_eq!(model.items[0].class(), Class::SourceMissing);
        assert_eq!(at_risk(&model.items[0]), None); // mise refuses the whole apply
    }

    #[test]
    fn record_forgets_entries_no_longer_declared_and_files_gone_from_both_sides() {
        let s = Scratch::new("forget");
        s.write(&s.repo().join("dotfiles/a"), b"a");
        s.write(&s.repo().join("dotfiles/b"), b"b");
        s.write(&s.home().join(".a"), b"a");
        s.write(&s.home().join(".b"), b"b");
        let both = [
            ("~/.a", "dotfiles/a", "copy", "applied"),
            ("~/.b", "dotfiles/b", "copy", "applied"),
        ];
        let mut store = s.store();
        assert_eq!(
            record_agreed(&s.load(&store, s.status(&both, &[])), &mut store, "t"),
            2
        );
        // Recording again changes nothing.
        let mut store = s.store();
        assert_eq!(
            record_agreed(&s.load(&store, s.status(&both, &[])), &mut store, "t"),
            0
        );

        // ~/.b is no longer declared: its record goes.
        let mut store = s.store();
        assert_eq!(
            record_agreed(&s.load(&store, s.status(&both[..1], &[])), &mut store, "t"),
            1
        );
        let keys: Vec<String> = s.store().keys().map(str::to_string).collect();
        assert_eq!(keys, [".a"]);

        // ~/.a gone from both sides: forgotten.
        std::fs::remove_file(s.repo().join("dotfiles/a")).unwrap();
        std::fs::remove_file(s.home().join(".a")).unwrap();
        let mut store = s.store();
        assert_eq!(
            record_agreed(&s.load(&store, s.status(&both[..1], &[])), &mut store, "t"),
            1
        );
        assert_eq!(s.store().keys().count(), 0);
    }

    #[test]
    fn a_status_with_no_entries_forgets_nothing() {
        // An empty status (mise found no config) must not wipe the baselines.
        let s = Scratch::new("empty-status");
        s.write(&s.repo().join("dotfiles/a"), b"a");
        s.write(&s.home().join(".a"), b"a");
        let one = [("~/.a", "dotfiles/a", "copy", "applied")];
        let mut store = s.store();
        record_agreed(&s.load(&store, s.status(&one, &[])), &mut store, "t");
        let mut store = s.store();
        assert_eq!(
            record_agreed(
                &s.load(&store, json!({"files": [], "edits": []})),
                &mut store,
                "t"
            ),
            0
        );
        assert_eq!(s.store().keys().count(), 1);
    }

    #[test]
    fn entries_mise_handles_itself_are_not_modelled() {
        let s = Scratch::new("modes");
        s.write(&s.repo().join("dotfiles/a"), b"a");
        let status = s.status(
            &[
                ("~/.a", "dotfiles/a", "symlink", "applied"),
                ("~/.b", "dotfiles/a", "track", "applied"),
            ],
            &[],
        );
        let model = s.load(&s.store(), status);
        assert!(model.entries.is_empty() && model.items.is_empty() && model.errors.is_empty());
    }

    #[test]
    fn content_is_compared_as_bytes() {
        let s = Scratch::new("bytes");
        let crlf = b"one\r\ntwo\r\n";
        s.write(&s.repo().join("dotfiles/crlf"), crlf);
        s.write(&s.home().join(".crlf"), b"one\ntwo\n"); // LF here: not the same file
        s.write(&s.repo().join("dotfiles/bin"), &[0xff, 0x00, 0xfe]);
        s.write(&s.home().join(".bin"), &[0xff, 0x00, 0xfe]);
        let status = s.status(
            &[
                ("~/.crlf", "dotfiles/crlf", "copy", "differs"),
                ("~/.bin", "dotfiles/bin", "copy", "applied"),
            ],
            &[],
        );
        let model = s.load(&s.store(), status);
        let classes: Vec<Class> = model.items.iter().map(Item::class).collect();
        assert_eq!(classes, [Class::NoBase, Class::Sync]);
        let mut store = s.store();
        record_agreed(&model, &mut store, "t");
        assert_eq!(s.store().content(".bin").unwrap(), [0xff, 0x00, 0xfe]);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_whose_name_is_not_utf8_stops_the_model_with_a_reason() {
        use std::os::unix::ffi::OsStrExt;
        let s = Scratch::new("badname");
        let source = s.repo().join("dotfiles/app");
        s.write(&source.join("ok"), b"x");
        s.write(&source.join(std::ffi::OsStr::from_bytes(b"caf\xe9")), b"x");
        let model = s.load(
            &s.store(),
            s.status(&[("~/.config/app", "dotfiles/app", "copy", "differs")], &[]),
        );
        // Nothing can be said about any file, and the reason is given: the caller decides.
        assert!(model.items.is_empty());
        assert!(
            model.errors[0].contains("not valid UTF-8"),
            "{:?}",
            model.errors
        );
    }

    #[test]
    fn keys_and_display_paths() {
        let home = Path::new(if cfg!(windows) {
            r"C:\Users\u"
        } else {
            "/home/u"
        });
        assert_eq!(
            key(&home.join(".config").join("app").join("x"), home).unwrap(),
            ".config/app/x"
        );
        #[cfg(unix)]
        assert_eq!(
            key(Path::new("/etc/wsl.conf"), home).unwrap(),
            "abs:/etc/wsl.conf"
        );
        assert_eq!(expand("~", home), home);
        assert_eq!(expand("~/.zshrc", home), home.join(".zshrc"));
        assert_eq!(expand("~\\x", home), home.join("x"));
        assert_eq!(
            tilde(&home.join(".ssh").join("config"), home),
            "~/.ssh/config"
        );
        assert_eq!(tilde(home, home), "~");
    }
}
