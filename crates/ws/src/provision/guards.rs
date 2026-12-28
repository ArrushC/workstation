//! Whether Claude Code will run the guard hooks that are in the settings (the phase 3 design,
//! 6.7), as far as files and this program's own environment show it. Nothing is started.
//!
//! That nothing is found is no proof that they run: a project's settings, an argument of
//! Claude Code's, a policy from the registry or a server, or a value elsewhere in the file that
//! Claude Code refuses are not seen here. And what is found may not count: of several managed
//! sources Claude Code takes one.
//!
//! No line has a value in it: the names of settings and variables, files, places.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::settings::members;
use crate::core::json::{self, Json};

/// Claude Code goes by this one in its own environment alone, and not where a file sets it.
const RESTRICTED: &str = "CLAUDE_CODE_RESTRICTED";
const VARIABLES: [&str; 4] = [
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_CODE_SIMPLE",
    "CLAUDE_CODE_SAFE_MODE",
    RESTRICTED,
];

/// A line for each thing that stops the guard hooks, or may.
pub fn guards(home: &Path, merged: &Json, enforced: &Json) -> Vec<String> {
    let claude = home.join(".claude");
    let settings = claude.join("settings.json").display().to_string();
    let mut found = Vec::new();
    if is_set(merged, "disableAllHooks") {
        found.push(format!(
            "`disableAllHooks` is set in {settings}. ws leaves it as it is: it is yours to change"
        ));
    }
    found.extend(variables(|name| in_env(merged, name), &claude, &settings));
    let own = |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into());
    found.extend(variables(own, &claude, "the environment of this ws"));
    found.extend(managed(&managed_directory(), &claude));
    found.extend(files(home, enforced));
    found
}

/// Anything but `false` counts: what Claude Code makes of another value is not known here.
fn is_set(settings: &Json, name: &str) -> bool {
    !matches!(settings.get(name), None | Some(Json::Bool(false)))
}

/// A variable that the settings give to Claude Code.
fn in_env(settings: &Json, name: &str) -> Option<String> {
    match settings.get("env")?.get(name)? {
        _ if name == RESTRICTED => None,
        Json::String(text) => Some(text.clone()),
        other => json::write_compact(other).ok(),
    }
}

/// The variables that turn the hooks off, or lead Claude Code to other settings.
fn variables(
    value: impl Fn(&str) -> Option<String>,
    claude: &Path,
    place: &str,
) -> impl Iterator<Item = String> {
    let stops = move |name: &str, value: String| match name {
        "CLAUDE_CONFIG_DIR" => Path::new(&value) != claude,
        _ => !["", "0", "false", "no", "off"].contains(&value.to_ascii_lowercase().as_str()),
    };
    let set = VARIABLES
        .into_iter()
        .filter(move |name| value(name).is_some_and(|value| stops(name, value)));
    set.map(move |name| format!("{name} is set in {place}"))
}

/// Where the machine's administrator puts settings. (A debug build can be told another place, so
/// that no test depends on the machine.)
fn managed_directory() -> PathBuf {
    if cfg!(debug_assertions)
        && let Some(directory) = std::env::var_os("WS_DEBUG_MANAGED_SETTINGS")
    {
        return directory.into();
    }
    PathBuf::from(match cfg!(windows) {
        true => r"C:\Program Files\ClaudeCode",
        false => "/etc/claude-code",
    })
}

fn managed(directory: &Path, claude: &Path) -> Vec<String> {
    let unknown = |path: &Path, why: &str| {
        let shown = path.display();
        format!("{shown} {why}, so what it says of hooks is not known")
    };
    let mut found = Vec::new();
    let mut files = vec![directory.join("managed-settings.json")];
    let more = directory.join("managed-settings.d");
    match more.read_dir() {
        Ok(entries) => {
            // (Claude Code passes over the hidden ones, and those of another kind.)
            let names = entries.flatten().map(|entry| entry.file_name());
            let names = names.filter(|name| {
                let name = name.to_string_lossy();
                name.ends_with(".json") && !name.starts_with('.')
            });
            files.extend(names.map(|name| more.join(name)));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => found.push(unknown(&more, "cannot be read")),
    }
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file);
        // (Windows PowerShell puts a mark before what it writes.)
        let read = |text: String| json::read_private(text.trim_start_matches('\u{feff}'));
        let policy = match text.map(read) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Ok(Ok(policy @ Json::Object(_))) => policy,
            _ => {
                found.push(unknown(&file, "cannot be read as settings"));
                continue;
            }
        };
        if is_set(&policy, "policyHelper") {
            found.push(unknown(&file, "names a program that works the policy out"));
        }
        for name in ["disableAllHooks", "allowManagedHooksOnly"] {
            if is_set(&policy, name) {
                found.push(format!("`{name}` is set in {}", file.display()));
            }
        }
        const LOCKS: &str = "strictPluginOnlyCustomization";
        let is_locked = match policy.get(LOCKS) {
            Some(Json::Array(parts)) => parts.iter().any(|part| part.as_str() == Some("hooks")),
            _ => is_set(&policy, LOCKS),
        };
        if is_locked {
            found.push(format!("`{LOCKS}` is set for hooks in {}", file.display()));
        }
        let place = file.display().to_string();
        found.extend(variables(|name| in_env(&policy, name), claude, &place));
    }
    found
}

/// Every hook in a layer.
pub fn hooks(layer: &Json) -> impl Iterator<Item = &Json> {
    let events = layer.get("hooks").map_or(&[][..], members);
    let groups = events.iter().flat_map(|(_, groups)| items(Some(groups)));
    groups.flat_map(|group| items(group.get("hooks")))
}

fn items(value: Option<&Json>) -> &[Json] {
    match value {
        Some(Json::Array(items)) => items,
        _ => &[],
    }
}

/// The file that a hook of the repository's runs, from the home directory, by a command in the
/// one form that they have: `"$HOME/.claude/…"`, and what it is given.
pub fn file_of(hook: &Json) -> Option<&str> {
    let command = hook.get("command")?.as_str()?;
    let (file, _) = command.strip_prefix("\"$HOME/")?.split_once('"')?;
    file.starts_with(".claude/").then_some(file)
}

fn files(home: &Path, enforced: &Json) -> Vec<String> {
    let named: BTreeSet<_> = hooks(enforced).filter_map(file_of).collect();
    let lacking = named.into_iter().filter_map(|file| {
        let path = home.join(file);
        let why = match path.metadata() {
            Ok(meta) if !meta.is_file() => "is not a file",
            #[cfg(unix)]
            Ok(meta) if std::os::unix::fs::MetadataExt::mode(&meta) & 0o100 == 0 => {
                "cannot be run (its mode does not let you)"
            }
            Ok(_) => return None,
            Err(_) => "is not there, or cannot be looked at",
        };
        Some(format!("{}, which a hook runs, {why}", path.display()))
    });
    lacking.collect()
}

#[cfg(test)]
mod tests {
    /// (Every other test says where it is, so that none depends on the machine. This is where
    /// Claude Code's page on its settings says.)
    #[test]
    fn the_administrators_directory() {
        if std::env::var_os("WS_DEBUG_MANAGED_SETTINGS").is_none() {
            let place = match cfg!(windows) {
                true => r"C:\Program Files\ClaudeCode",
                false => "/etc/claude-code",
            };
            assert_eq!(super::managed_directory().to_str(), Some(place));
        }
    }
}
