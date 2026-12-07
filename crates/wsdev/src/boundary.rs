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
/// The two programs the test suites start, and the one file each is built from. They are
/// targets of the `ws` package, declared in its manifest, and the only targets that may be
/// built from outside `src`. The production build names its one binary (`--bin ws`), so it
/// never compiles them.
const TEST_SUPPORT: &[(&str, &str)] = &[
    ("wsfake", "tests/support/wsfake.rs"),
    ("wsstore", "tests/support/wsstore.rs"),
];
const PACKAGE: &str = "crates/ws";
const INCLUDES: &[&str] = &["include_str!", "include_bytes!", "include!"];

/// Everything wrong with the boundary in the checkout at `root`, one line each. Empty when
/// it holds.
pub fn violations(root: &Path) -> Vec<String> {
    // The boundary is these directories in this checkout. A link in their place would move
    // it somewhere else, and everything below would be checked against the wrong tree.
    for part in ["crates", PACKAGE, SOURCE] {
        match root.join(part).symlink_metadata() {
            Err(_) => return vec![format!("{part} is missing")],
            Ok(meta) if meta.file_type().is_symlink() => {
                return vec![format!(
                    "{part} is a symbolic link: the production boundary is that directory in \
                     this checkout, not what a link leads to"
                )];
            }
            Ok(meta) if !meta.is_dir() => return vec![format!("{part} is not a directory")],
            Ok(_) => {}
        }
    }
    let mut found = Vec::new();
    let source = root.join(SOURCE);
    let real_source = match (root.canonicalize(), source.canonicalize()) {
        // Joined a component at a time: on Windows a resolved path is a verbatim one, in
        // which `/` is not a separator.
        (Ok(real_root), Ok(real_source))
            if real_source
                == SOURCE
                    .split('/')
                    .fold(real_root.clone(), |p, part| p.join(part)) =>
        {
            real_source
        }
        (Ok(_), Ok(real_source)) => {
            return vec![format!(
                "{SOURCE} resolves to {}, which is not that directory in this checkout",
                real_source.display()
            )];
        }
        (Err(why), _) | (_, Err(why)) => {
            return vec![format!("{SOURCE} cannot be resolved ({why})")];
        }
    };
    for file in [
        "crates/ws/Cargo.toml",
        "crates/ws/build.rs",
        "Cargo.toml",
        ".cargo/config.toml",
    ] {
        if root
            .join(file)
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            found.push(format!(
                "{file} is a symbolic link (what it names is not a release input)"
            ));
        }
    }
    let mut files = Vec::new();
    walk(&source, root, &mut files, &mut found);
    files.sort();
    for file in &files {
        if file.extension().is_some_and(|e| e == "rs") {
            source_file(file, root, &source, &real_source, &mut found);
        }
    }
    build_script(root, &mut found);
    package_manifest(root, &mut found);
    for name in ["Cargo.toml", ".cargo/config.toml"] {
        other_cargo_file(root, name, &mut found);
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

/// Every regular file under `dir`. A symbolic link of any kind is a finding and is not
/// followed; whatever cannot be listed or examined is a finding too, never passed over.
fn walk(dir: &Path, root: &Path, files: &mut Vec<PathBuf>, found: &mut Vec<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(why) => {
            found.push(format!("{}: cannot be read ({why})", shown(dir, root)));
            return;
        }
    };
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(why) => {
                found.push(format!(
                    "{}: an entry cannot be read ({why})",
                    shown(dir, root)
                ));
                continue;
            }
        };
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(why) => {
                found.push(format!(
                    "{}: cannot be examined ({why})",
                    shown(&path, root)
                ));
                continue;
            }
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

/// A Cargo file as TOML, or a finding saying why not. `None` when the file is not there.
fn toml_of(root: &Path, name: &str, found: &mut Vec<String>) -> Option<toml::Table> {
    let file = root.join(name);
    if file.symlink_metadata().is_err() {
        return None;
    }
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(why) => {
            found.push(format!("{name}: cannot be read ({why})"));
            return None;
        }
    };
    match toml::from_str::<toml::Table>(&text) {
        Ok(doc) => Some(doc),
        Err(why) => {
            let why = why.to_string();
            found.push(format!(
                "{name}: cannot be read as TOML ({})",
                why.lines().next().unwrap_or_default()
            ));
            None
        }
    }
}

/// `path` as a manifest writes it names a file inside the package's `src`: relative,
/// forward slashes, no `..`, and under `src/`.
fn in_src(path: &str) -> bool {
    let path = path.strip_prefix("./").unwrap_or(path);
    let mut parts = path.split('/');
    parts.next() == Some("src")
        && !path.contains('\\')
        && !path.contains(':')
        && parts.clone().count() >= 1
        && parts.all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The package's manifest, read as TOML so that the way a line is written decides nothing:
/// what the program is built from is `src` and `build.rs`; the two test-support programs
/// are the two named targets and nothing else; no dependency of the program is a path.
/// Test-only entries (`[dev-dependencies]`, `[[test]]`, `[[bench]]`, `[[example]]`) are
/// not the program's and are not read.
fn package_manifest(root: &Path, found: &mut Vec<String>) {
    let name = "crates/ws/Cargo.toml";
    let Some(doc) = toml_of(root, name, found) else {
        return;
    };
    let text = |value: &toml::Value| match value {
        toml::Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    match doc.get("package").and_then(|package| package.get("build")) {
        None | Some(toml::Value::Boolean(_)) => {}
        Some(toml::Value::String(script)) if script == "build.rs" => {}
        Some(other) => found.push(format!(
            "{name}: [package] build = {other}: the build script must be build.rs, which is \
             a release input"
        )),
    }
    if let Some(path) = doc.get("lib").and_then(|lib| lib.get("path"))
        && !path.as_str().is_some_and(in_src)
    {
        found.push(format!(
            "{name}: [lib]: path \"{}\" is outside src, which is not a release input",
            text(path)
        ));
    }
    let bins = match doc.get("bin") {
        None => &[][..],
        Some(toml::Value::Array(bins)) => bins.as_slice(),
        Some(_) => {
            found.push(format!("{name}: `bin` is not a list of targets"));
            &[][..]
        }
    };
    for bin in bins {
        let target = bin
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or("(unnamed)");
        let Some(path) = bin.get("path") else {
            continue; // Cargo's default, src/main.rs or src/bin/<name>.rs
        };
        let written = text(path);
        if path.as_str().is_some_and(in_src) {
            continue;
        }
        match TEST_SUPPORT.iter().find(|(program, _)| *program == target) {
            Some((_, file)) if written == *file => {}
            Some((_, file)) => found.push(format!(
                "{name}: [[bin]] {target}: path \"{written}\" is not {file}, the one file \
                 that test-support program is built from"
            )),
            None => found.push(format!(
                "{name}: [[bin]] {target}: path \"{written}\" is outside src, which is not a \
                 release input (only wsfake and wsstore are built from tests/support, each \
                 from its own file)"
            )),
        }
    }
    let mut sections: Vec<(String, &toml::Value)> = Vec::new();
    for kind in ["dependencies", "build-dependencies"] {
        if let Some(table) = doc.get(kind) {
            sections.push((kind.to_string(), table));
        }
        if let Some(toml::Value::Table(targets)) = doc.get("target") {
            for (cfg, target) in targets {
                if let Some(table) = target.get(kind) {
                    sections.push((format!("target.{cfg}.{kind}"), table));
                }
            }
        }
    }
    for (section, table) in sections {
        let Some(table) = table.as_table() else {
            continue;
        };
        for (dependency, spec) in table {
            if let Some(path) = spec.get("path") {
                found.push(format!(
                    "{name}: [{section}] {dependency}: a path dependency (\"{}\"), which is \
                     not a release input",
                    text(path)
                ));
            }
        }
    }
    for kind in ["patch", "replace"] {
        if let Some(table) = doc.get(kind) {
            paths_in(name, kind, table, found);
        }
    }
}

/// The workspace manifest or the Cargo configuration: no `path` to anywhere (a patch, a
/// replacement, an override), and nothing named under `tests`.
fn other_cargo_file(root: &Path, name: &str, found: &mut Vec<String>) {
    let Some(doc) = toml_of(root, name, found) else {
        return;
    };
    for (key, value) in &doc {
        paths_in(name, key, value, found);
    }
}

/// Every `path`/`paths` key and every string naming `tests/` under `value`, reported with
/// the key that leads to it.
fn paths_in(name: &str, key: &str, value: &toml::Value, found: &mut Vec<String>) {
    let last = key.rsplit('.').next().unwrap_or(key);
    if last == "path" {
        found.push(format!(
            "{name}: {key} = {value}: a path to another directory, which is not a release input"
        ));
        return;
    }
    if last == "paths" {
        found.push(format!(
            "{name}: {key} is set: an override of where packages come from, which is not a \
             release input"
        ));
        return;
    }
    match value {
        toml::Value::String(text) if text.contains("tests/") || text.contains("tests\\") => {
            found.push(format!(
                "{name}: {key} names a path under `tests`, which is not a release input: {text}"
            ));
        }
        toml::Value::Array(items) => {
            for item in items {
                paths_in(name, key, item, found);
            }
        }
        toml::Value::Table(table) => {
            for (inner, item) in table {
                paths_in(name, &format!("{key}.{inner}"), item, found);
            }
        }
        _ => {}
    }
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
