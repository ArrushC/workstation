//! Showing a document of the checkout, or one section of it, from the palette.

use std::process::{Command, ExitCode};

use super::dispatch::Doc;
use crate::core::fs::Scratch;
use crate::core::{process, term};

/// Python's `\s` for one character.
fn is_space(c: char) -> bool {
    super::wrap::is_python_space(c)
}

/// A markdown heading line: how many `#`, and the text after them. `^(#+)\s+(.*)$`.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[level..];
    if level == 0 || !rest.starts_with(is_space) {
        return None;
    }
    Some((level, rest.trim_start_matches(is_space)))
}

/// Whether line `at` is inside a fenced block: an odd number of lines before it open or
/// close one.
fn in_fence(lines: &[&str], at: usize) -> bool {
    lines[..at]
        .iter()
        .filter(|line| line.starts_with("```"))
        .count()
        % 2
        == 1
}

/// One markdown section: from the heading (compared without case or surrounding space) to
/// the next heading of its level or above that is not inside a fenced block. Empty when
/// there is no such heading.
pub fn section(text: &str, wanted: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let wanted = wanted.trim_matches(is_space).to_lowercase();
    for (i, line) in lines.iter().enumerate() {
        let Some((level, title)) = heading(line) else {
            continue;
        };
        if title.trim_matches(is_space).to_lowercase() != wanted {
            continue;
        }
        let end = (i + 1..lines.len())
            .find(|&j| {
                heading_level(lines[j]).is_some_and(|other| other <= level) && !in_fence(&lines, j)
            })
            .unwrap_or(lines.len());
        return format!("{}\n", lines[i..end].join("\n"));
    }
    String::new()
}

/// `^(#+)\s`: the level of a line that starts a heading.
fn heading_level(line: &str) -> Option<usize> {
    let level = line.chars().take_while(|c| *c == '#').count();
    (level > 0 && line[level..].starts_with(is_space)).then_some(level)
}

/// Show the document: its section when it names one that is there, else all of it. Through
/// `glow -p`, else `bat`, at a terminal that has one; else the pager, else printed. The
/// file was found inside the checkout by `dispatch::validate`.
pub fn show(doc: &Doc) -> ExitCode {
    let text = match std::fs::read(&doc.file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => {
            term::fail(&format!("can't read {}: {error}", doc.file.display()));
            return ExitCode::FAILURE;
        }
    };
    let text = match section(&text, &doc.heading) {
        part if !doc.heading.is_empty() && !part.is_empty() => part,
        _ => text,
    };
    if term::interactive() {
        // A viewer is given a file: a copy of what is shown, in a directory of its own that
        // goes when the viewer has finished.
        let stem = std::path::Path::new(&doc.name)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "doc".to_string());
        let viewers: [&[&str]; 2] = [
            &["glow", "-p"],
            &["bat", "--paging=always", "--style=plain", "-l", "md"],
        ];
        for viewer in viewers {
            let Some(program) = process::which(viewer[0]) else {
                continue;
            };
            let Ok(scratch) = Scratch::new("ws-doc-") else {
                break;
            };
            let copy = scratch.0.join(format!("{stem}.md"));
            if std::fs::write(&copy, &text).is_err() {
                break;
            }
            let mut command = Command::new(program);
            command.args(&viewer[1..]).arg(&copy);
            for name in crate::core::process::LEGACY_HAND_OFF_ENV {
                command.env_remove(name);
            }
            return match command.status() {
                Ok(status) => process::exit_code(status),
                Err(error) => {
                    term::fail(&format!("could not start {}: {error}", viewer[0]));
                    ExitCode::from(process::NOT_FOUND)
                }
            };
        }
    }
    crate::ui::pager(&text);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# Top\n\nintro\n\n## Daily use\n\nbody\n\n```sh\n# not a heading\n## nor this\n```\n\n### Deeper\n\nmore\n\n## Next\n\nafter\n";

    #[test]
    fn a_section_runs_to_the_next_heading_of_its_level_or_above() {
        assert_eq!(
            section(TEXT, "Daily use"),
            "## Daily use\n\nbody\n\n```sh\n# not a heading\n## nor this\n```\n\n### Deeper\n\nmore\n\n"
        );
        assert_eq!(section(TEXT, "  daily USE "), section(TEXT, "Daily use"));
        assert_eq!(section(TEXT, "Next"), "## Next\n\nafter\n\n");
        assert_eq!(section(TEXT, "Deeper"), "### Deeper\n\nmore\n\n");
        assert!(
            section(TEXT, "Top").starts_with("# Top\n")
                && section(TEXT, "Top").ends_with("after\n\n")
        );
    }

    #[test]
    fn a_heading_that_is_not_there_is_no_section() {
        assert_eq!(section(TEXT, "Missing"), "");
        assert_eq!(
            section(TEXT, "not a heading"),
            "# not a heading\n## nor this\n```\n\n### Deeper\n\nmore\n\n## Next\n\nafter\n\n"
        );
        assert_eq!(section("#NoSpace\n", "NoSpace"), "");
        assert_eq!(section("", "x"), "");
    }
}
