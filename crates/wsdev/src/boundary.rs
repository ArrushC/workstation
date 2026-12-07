//! The production build boundary of the `ws` program, held by reading text.
//!
//! The release rule (`release::RELEASE_INPUTS`) lists directories and files. It is true only
//! while the shipped executable is built from nothing else, so this module checks the ways
//! a source file is likely to reach outside `crates/ws/src`: `include_str!`,
//! `include_bytes!`, `include!` and `#[path = …]`, symbolic links, and a mention of `tests`
//! in the build script or the Cargo files.
//!
//! It is a regression safeguard, not a proof. It reads text and follows no macro, constant
//! or build script: what it cannot show to be inside the boundary it rejects, and what a
//! build script or a dependency reads at build time it cannot see at all. The rule beyond
//! it is for people: a build script or Cargo configuration must not depend on a path that
//! is not a release input.

use std::path::{Component, Path, PathBuf};

/// The directory everything compiled into `ws` must come from, relative to the checkout.
pub const SOURCE: &str = "crates/ws/src";
/// The hook forms the gate embeds: `SOURCE/hooks/<name>`.
pub const EMBEDDED_HOOKS: &[&str] = &[
    "dotfiles-snapshot",
    "dotfiles-baseline",
    "dotfiles-snapshot.today",
    "ws-dotfiles-snapshot.ps1",
    "ws-dotfiles-baseline.ps1",
];
/// The only lines of a Cargo file that may name a path under `tests`: the two programs the
/// test suites start. The production build names its one binary, so it never compiles them.
const TEST_SUPPORT: &[&str] = &[
    r#"path = "tests/support/wsfake.rs""#,
    r#"path = "tests/support/wsstore.rs""#,
];
const INCLUDES: &[&str] = &["include_str!", "include_bytes!", "include!"];

/// Everything wrong with the boundary in the checkout at `root`, one line each. Empty when
/// it holds.
pub fn violations(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let source = root.join(SOURCE);
    let Ok(real_source) = source.canonicalize() else {
        return vec![format!("{SOURCE} is missing")];
    };
    let mut files = Vec::new();
    walk(&source, root, &mut files, &mut found);
    files.sort();
    for file in &files {
        if file.extension().is_some_and(|e| e == "rs") {
            source_file(file, root, &source, &real_source, &mut found);
        }
    }
    build_script(root, &mut found);
    for manifest in [".cargo/config.toml", "Cargo.toml", "crates/ws/Cargo.toml"] {
        cargo_file(root, manifest, &mut found);
    }
    embedded_hooks(root, &source, &mut found);
    found
}

fn shown(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every regular file under `dir`; a symbolic link of any kind is a finding and is not
/// followed.
fn walk(dir: &Path, root: &Path, files: &mut Vec<PathBuf>, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        found.push(format!("{}: cannot be read", shown(dir, root)));
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if meta.file_type().is_symlink() {
            found.push(format!(
                "{}: a symbolic link inside {SOURCE} (what it names is not a release input)",
                shown(&path, root)
            ));
        } else if meta.is_dir() {
            walk(&path, root, files, found);
        } else {
            files.push(path);
        }
    }
}

/// The text with whole-line comments blanked, so prose about a macro is not taken for a use
/// of it. Line numbers are kept.
fn code_lines(text: &str) -> String {
    text.lines()
        .map(|line| {
            if line.trim_start().starts_with("//") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

/// Every `include…!( … )` in `code`: where it starts and the text between its brackets.
/// `None` for the text when there is no bracket or it does not close. However it is
/// written: `std::include_str!`, `include_str !`, `include_str![…]`.
fn includes(code: &str) -> Vec<(usize, &'static str, Option<&str>)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut seen = Vec::new();
    let mut from = 0;
    while let Some(offset) = code[from..].find("include") {
        let at = from + offset;
        from = at + "include".len();
        // Part of a longer name (`my_include!`, `include_all`) is not this macro.
        if code[..at].chars().next_back().is_some_and(word) {
            continue;
        }
        let end = code[at..].find(|c| !word(c)).map_or(code.len(), |n| at + n);
        let name = match &code[at..end] {
            "include" => INCLUDES[2],
            "include_str" => INCLUDES[0],
            "include_bytes" => INCLUDES[1],
            _ => continue,
        };
        let Some(rest) = code[end..].trim_start().strip_prefix('!') else {
            continue;
        };
        let rest = rest.trim_start();
        let open = rest.chars().next();
        let close = match open {
            Some('(') => ')',
            Some('[') => ']',
            Some('{') => '}',
            _ => {
                seen.push((at, name, None));
                continue;
            }
        };
        seen.push((at, name, bracketed(&rest[1..], open.unwrap(), close)));
    }
    seen
}

/// Every attribute in `code` that sets `path`: the line it starts on and what is between
/// its square brackets, which may run over several lines.
fn path_attributes(code: &str) -> Vec<(usize, &str)> {
    let mut seen = Vec::new();
    let mut offset = 0;
    for (index, line) in code.split('\n').enumerate() {
        let trimmed = line.trim_start();
        let start = offset + (line.len() - trimmed.len());
        offset += line.len() + 1;
        let opened = if trimmed.starts_with("#![") {
            3
        } else if trimmed.starts_with("#[") {
            2
        } else {
            continue;
        };
        // An attribute that never closes is taken to the end of its line.
        let content = bracketed(&code[start + opened..], '[', ']').unwrap_or(&trimmed[opened..]);
        if path_attribute(content).is_some() {
            seen.push((index + 1, content));
        }
    }
    seen
}

/// The text up to the bracket that closes the one just opened, strings respected.
fn bracketed(text: &str, open: char, close: char) -> Option<&str> {
    let mut depth = 1;
    let mut in_string = false;
    let mut escaped = false;
    for (index, c) in text.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
        } else if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(&text[..index]);
            }
        }
    }
    None
}

/// `"…"` and nothing else: the path as written. Anything built (a macro, a constant, a
/// second literal, an escape) is `None`: it cannot be read from the text.
fn plain_literal(argument: &str) -> Option<&str> {
    let inner = argument.trim().strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains('"') && !inner.contains('\\')).then_some(inner)
}

fn source_file(
    file: &Path,
    root: &Path,
    source: &Path,
    real_source: &Path,
    found: &mut Vec<String>,
) {
    let Ok(text) = std::fs::read_to_string(file) else {
        found.push(format!("{}: cannot be read as text", shown(file, root)));
        return;
    };
    let code = code_lines(&text);
    let here = shown(file, root);
    for (at, name, argument) in includes(&code) {
        let line = line_of(&code, at);
        match argument.and_then(plain_literal) {
            Some(path) if name == "include!" && !path.ends_with(".rs") => found.push(format!(
                "{here}:{line}: {name}(\"{path}\") is code from a file that is not .rs, \
                 which this check does not read"
            )),
            Some(path) => {
                if let Err(why) = inside(file, path, source, real_source) {
                    found.push(format!("{here}:{line}: {name}(\"{path}\") {why}"));
                }
            }
            None => found.push(format!(
                "{here}:{line}: {name} with a path that is built, not written as one string \
                 literal: it cannot be shown to stay inside {SOURCE}"
            )),
        }
    }
    for (line, content) in path_attributes(&code) {
        // `path = "…"` and nothing else in the attribute; anything more (a `cfg_attr`,
        // a second key) is not read.
        let literal = content
            .trim()
            .strip_prefix("path")
            .map(str::trim_start)
            .and_then(|rest| rest.strip_prefix('='))
            .and_then(plain_literal);
        match literal {
            Some(path) => {
                if let Err(why) = inside(file, path, source, real_source) {
                    found.push(format!("{here}:{line}: #[path = \"{path}\"] {why}"));
                }
            }
            None => found.push(format!(
                "{here}:{line}: a #[path] attribute that is not `#[path = \"…\"]` alone: it \
                 cannot be shown to stay inside {SOURCE}"
            )),
        }
    }
}

/// Where the value of a `path = …` starts in `line`, if it has one.
fn path_attribute(line: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(offset) = line[from..].find("path") {
        let at = from + offset;
        from = at + 4;
        let before = line[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rest = line[from..].trim_start();
        if let Some(value) = rest.strip_prefix('=') {
            return Some(line.len() - value.len());
        }
    }
    None
}

/// `path`, written in `file`, names a regular file inside the source directory: it is
/// relative, never steps out of that directory on the way, and is not reached through a link.
fn inside(file: &Path, path: &str, source: &Path, real_source: &Path) -> Result<(), String> {
    let written = Path::new(path);
    if written.is_absolute() || path.starts_with('/') || path.contains(':') {
        return Err("is not a relative path".to_string());
    }
    let start = file.parent().unwrap_or(source);
    let mut depth = start
        .strip_prefix(source)
        .map_or(0, |p| p.components().count());
    let mut resolved = start.to_path_buf();
    for part in written.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return Err(format!("leaves {SOURCE}"));
                }
                depth -= 1;
                resolved.pop();
            }
            Component::Normal(name) => {
                depth += 1;
                resolved.push(name);
            }
            _ => return Err("is not a relative path".to_string()),
        }
    }
    let meta = resolved
        .symlink_metadata()
        .map_err(|_| "names a file that does not exist".to_string())?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("does not name a regular file".to_string());
    }
    let real = resolved
        .canonicalize()
        .map_err(|_| "names a file that cannot be resolved".to_string())?;
    if !real.starts_with(real_source) {
        return Err(format!("resolves outside {SOURCE}"));
    }
    Ok(())
}

fn build_script(root: &Path, found: &mut Vec<String>) {
    let name = "crates/ws/build.rs";
    let Ok(text) = std::fs::read_to_string(root.join(name)) else {
        return; // no build script is no dependency
    };
    let code = code_lines(&text);
    for (at, macro_name, _) in includes(&code) {
        found.push(format!(
            "{name}:{}: {macro_name} in the build script",
            line_of(&code, at)
        ));
    }
    for (line, _) in path_attributes(&code) {
        found.push(format!(
            "{name}:{line}: a #[path] attribute in the build script"
        ));
    }
    for (index, line) in code.lines().enumerate() {
        if line.contains("tests") {
            found.push(format!(
                "{name}:{}: the build script names `tests`, which is not a release input",
                index + 1
            ));
        }
    }
}

fn cargo_file(root: &Path, name: &str, found: &mut Vec<String>) {
    let Ok(text) = std::fs::read_to_string(root.join(name)) else {
        return;
    };
    let mut support = 0;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if name == "crates/ws/Cargo.toml" && TEST_SUPPORT.contains(&line) {
            support += 1;
            continue;
        }
        if line.contains("tests/") || line.contains("tests\\") {
            found.push(format!(
                "{name}:{}: names a path under `tests`, which is not a release input: {line}",
                index + 1
            ));
            continue;
        }
        // A path dependency, a patch or a target elsewhere makes another directory part of
        // the program. In the package's own manifest a target inside `src` is what there is;
        // anywhere else, no `path` at all. One that is needed is added to
        // `release::RELEASE_INPUTS` and allowed here in the same change.
        for value in path_values(line) {
            if name == "crates/ws/Cargo.toml" {
                if !(value.starts_with("src/") && !value.contains("..")) {
                    found.push(format!(
                        "{name}:{}: a path outside src, which is not a release input: {line}",
                        index + 1
                    ));
                }
            } else {
                found.push(format!(
                    "{name}:{}: a path to another directory, which is not a release input: {line}",
                    index + 1
                ));
            }
        }
    }
    if support > TEST_SUPPORT.len() {
        found.push(format!(
            "{name}: a test-support program is declared more than once"
        ));
    }
}

/// The value of every `path = "…"` on a line of a Cargo file.
fn path_values(line: &str) -> Vec<&str> {
    let mut values = Vec::new();
    let mut rest = line;
    while let Some(at) = path_attribute(rest) {
        rest = rest[at..].trim_start();
        let Some(value) = rest.strip_prefix('"') else {
            continue;
        };
        let end = value.find('"').unwrap_or(value.len());
        values.push(&value[..end]);
        rest = &value[end..];
    }
    values
}

fn embedded_hooks(root: &Path, source: &Path, found: &mut Vec<String>) {
    let gate = std::fs::read_to_string(source.join("checkrepo.rs")).unwrap_or_default();
    for name in EMBEDDED_HOOKS {
        let file = source.join("hooks").join(name);
        if !file.is_file() {
            found.push(format!("{} is missing", shown(&file, root)));
        }
        let embedded = includes(&code_lines(&gate)).iter().any(|(_, _, argument)| {
            argument.and_then(plain_literal) == Some(&format!("hooks/{name}"))
        });
        if !embedded {
            found.push(format!("{SOURCE}/checkrepo.rs does not embed hooks/{name}"));
        }
    }
}
