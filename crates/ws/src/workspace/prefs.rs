//! `projects.toml`: the template `ws open --prefs` starts a person with, and a project's
//! preferences as typed values, checked before any of them is acted on.
//!
//! Showing a value and acting on it are different things (the owner's condition from
//! stage 2.4a, and decision H9). `--list` and `--preview` show whatever is in the file,
//! a list where text was meant included. Opening a workspace acts on the file: an editor
//! is exported, a command is started in a pane. So for an open every key this program
//! acts on must be of the kind it is meant to be, or the open is refused with the key
//! named. (The Python turns a list or a number into text and carries on.)

use std::path::PathBuf;

use super::shlex;
use crate::core::handback::has_control;
use crate::core::paths;

/// What `ws open --prefs` writes when there is no `projects.toml` yet. It is the
/// Python's template, byte for byte, while the Python exists (a test holds the two
/// equal), and stays TOML 1.0 while a Python reads the file. Written out here line by
/// line, each with its `\n`: a file embedded from the checkout would carry the checkout's
/// line endings, which on Windows are `\r\n`.
pub const TEMPLATE: &str = concat!(
    "# ws open preferences (per host; not tracked). `ws open --prefs` opens this file.\n",
    "#\n",
    "# roots: where `ws open` looks for projects besides zoxide's history (two levels deep).\n",
    "# roots = [\"~/projects\", \"~/src\"]\n",
    "#\n",
    "# What holds a workspace: \"hc\" (herdr-core, a shell that keeps running) or \"zellij\" (a\n",
    "# session with a layout). Default: hc where it is installed, else zellij, else just cd.\n",
    "# mux = \"hc\"\n",
    "#\n",
    "# Defaults for every workspace:\n",
    "# editor = \"hx\"      # EDITOR/VISUAL inside the workspace's session\n",
    "# layout = \"dev\"     # zellij only: a layout in ~/.config/zellij/layouts (dev, ops) or a .kdl path\n",
    "#\n",
    "# Per project, keyed by its path. `startup` is opt-in and zellij only: each key is a pane\n",
    "# name in the layout (dev has editor, terminal and run), each value the command that pane\n",
    "# starts with when the session is CREATED. Nothing runs on attach, and nothing is read from\n",
    "# the project. (With hc, `ws open --run <task>` types `mise run <task>` into the new shell.)\n",
    "# [project.\"~/projects/example\"]\n",
    "# editor = \"nvim\"\n",
    "# layout = \"dev\"\n",
    "# startup = { editor = \"nvim .\", run = \"mise run dev\" }\n",
    "# suspended = true   # startup commands wait for Enter\n",
);

/// Where the preferences are kept.
pub fn file() -> Result<PathBuf, String> {
    paths::config_dir()
        .map(|dir| dir.join("projects.toml"))
        .map_err(|error| error.to_string())
}

/// A project's preferences, each of the kind it is meant to be.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    /// `EDITOR`/`VISUAL` for a new session; none when not set or empty.
    pub editor: Option<String>,
    /// zellij: the layout for a new session; none when not set or empty.
    pub layout: Option<String>,
    /// zellij: pane name to the words its command is started with, in the file's order.
    pub startup: Vec<(String, Vec<String>)>,
    /// A `startup` table is there with something in it (whatever its commands come to).
    pub has_startup: bool,
    /// zellij: startup commands wait for Enter.
    pub suspended: bool,
}

fn text(table: &toml::Table, key: &str) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(toml::Value::String(text)) if text.is_empty() => Ok(None),
        Some(toml::Value::String(text)) if has_control(text) => Err(format!(
            "`{key}` in projects.toml holds a control character"
        )),
        Some(toml::Value::String(text)) => Ok(Some(text.clone())),
        Some(other) => Err(format!(
            "`{key}` in projects.toml is {} where text is meant: {other}",
            kind(other)
        )),
    }
}

fn kind(value: &toml::Value) -> &'static str {
    match value {
        toml::Value::String(_) => "text",
        toml::Value::Integer(_) | toml::Value::Float(_) => "a number",
        toml::Value::Boolean(_) => "true or false",
        toml::Value::Datetime(_) => "a date",
        toml::Value::Array(_) => "a list",
        toml::Value::Table(_) => "a table",
    }
}

/// A pane's name as it can be put into a layout and looked for there: no quote, no
/// backslash, no brace, no control character (decision H8). A layout names its panes in
/// plain words; a name that could end the string it is written in is not a pane's name.
fn pane_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("a pane name in `startup` is empty".to_string());
    }
    if has_control(name) || name.contains(['"', '\\', '{', '}']) {
        return Err(format!(
            "the pane name {name:?} in `startup` holds a character a layout cannot carry \
             safely (a quote, a backslash, a brace or a control character)"
        ));
    }
    Ok(())
}

/// The preferences in `table` (a project's own view: the defaults with its table laid
/// over them), typed; or the first thing in them that cannot be acted on.
pub fn typed(table: &toml::Table) -> Result<Preferences, String> {
    let mut out = Preferences {
        editor: text(table, "editor")?,
        layout: text(table, "layout")?,
        ..Preferences::default()
    };
    match table.get("suspended") {
        None => {}
        Some(toml::Value::Boolean(flag)) => out.suspended = *flag,
        Some(other) => {
            return Err(format!(
                "`suspended` in projects.toml is {} where true or false is meant: {other}",
                kind(other)
            ));
        }
    }
    match table.get("startup") {
        None => {}
        Some(toml::Value::Table(startup)) => {
            out.has_startup = !startup.is_empty();
            for (pane, command) in startup {
                pane_name(pane)?;
                let words = match command {
                    // A blank command is no command (as the Python passes over it).
                    toml::Value::String(line)
                        if line
                            .trim_matches(crate::palette::wrap::is_python_space)
                            .is_empty() =>
                    {
                        continue;
                    }
                    toml::Value::String(line) => shlex::split(line).map_err(|why| {
                        format!("`startup.{pane}` in projects.toml is not a command line: {why}")
                    })?,
                    toml::Value::Array(items) if items.is_empty() => continue,
                    toml::Value::Array(items) => items
                        .iter()
                        .map(|item| match item {
                            toml::Value::String(word) => Ok(word.clone()),
                            other => Err(format!(
                                "`startup.{pane}` in projects.toml holds {} where a word of \
                                 a command is meant: {other}",
                                kind(other)
                            )),
                        })
                        .collect::<Result<Vec<String>, String>>()?,
                    other => {
                        return Err(format!(
                            "`startup.{pane}` in projects.toml is {} where a command is \
                             meant: {other}",
                            kind(other)
                        ));
                    }
                };
                if words.is_empty() || words[0].is_empty() {
                    return Err(format!(
                        "`startup.{pane}` in projects.toml names no program"
                    ));
                }
                if words.iter().any(|word| has_control(word)) {
                    return Err(format!(
                        "`startup.{pane}` in projects.toml holds a control character"
                    ));
                }
                out.startup.push((pane.clone(), words));
            }
        }
        Some(other) => {
            return Err(format!(
                "`startup` in projects.toml is {} where a table of panes is meant: {other}",
                kind(other)
            ));
        }
    }
    Ok(out)
}
