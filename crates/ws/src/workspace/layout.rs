//! A zellij layout with a project's startup commands put into it.
//!
//! When a session is created with commands to start (the person's own `startup` table in
//! `projects.toml`, or `--run`), zellij is given a copy of the layout in which the root
//! has the project's directory as its `cwd` and each named pane has its command. This
//! makes that copy, the way the Python made it, line for line (the records of what the
//! Python wrote for the shipped `dev` layout are what it is held to), and no further:
//!
//! - It is not a KDL parser. It reads lines, as the Python did: a pane is a line
//!   `pane … name="<name>" …` between `layout {` and the first swap layout.
//! - So it refuses what it cannot transform with confidence (decided by the owner, where
//!   the Python guessed): a name that is on more than one pane, a pane that already has
//!   a command or arguments, and a "pane" that is inside a comment is not a pane at all
//!   (the Python took the first line that looked like one, a commented one included).
//! - A layout it does not understand is refused, with the layout's own file named; it is
//!   never half-changed.
//!
//! Text only: nothing here reads a file or starts anything.

/// A string as KDL holds it.
pub fn kdl_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where a pane line names `name`, taken apart as the Python's pattern takes it.
struct PaneLine<'a> {
    indent: &'a str,
    /// Between `pane` and `name="…"`.
    attrs: &'a str,
    /// After `name="…"`, before a `{` or a comment, without trailing space.
    rest: &'a str,
    brace: bool,
}

/// `line` as a pane named `name`, or nothing: the Python's
/// `^(\s*)pane\b([^{]*?)\bname="NAME"([^{/]*?)\s*(\{)?\s*(?://.*)?$`.
fn pane_line<'a>(line: &'a str, name: &str) -> Option<PaneLine<'a>> {
    let body = line.trim_start_matches(char::is_whitespace);
    let indent = &line[..line.len() - body.len()];
    let after_pane = body.strip_prefix("pane")?;
    if after_pane.chars().next().is_some_and(word_char) {
        return None;
    }
    let needle = format!("name=\"{name}\"");
    let mut from = 0;
    while let Some(found) = after_pane[from..].find(&needle) {
        let at = from + found;
        from = at + 1;
        let attrs = &after_pane[..at];
        if attrs.contains('{') {
            return None;
        }
        // `\b` before `name`: the character before it is not part of a word.
        if attrs.chars().next_back().is_some_and(word_char) {
            continue;
        }
        let tail = &after_pane[at + needle.len()..];
        let stop = tail.find(['{', '/']);
        let (rest, after) = match stop {
            None => (tail, ""),
            Some(k) => (&tail[..k], &tail[k..]),
        };
        let comment = |text: &str| {
            let text = text.trim_start_matches(char::is_whitespace);
            text.is_empty() || text.starts_with("//")
        };
        let brace = match after.chars().next() {
            None => false,
            Some('{') if comment(&after[1..]) => true,
            Some('/') if after.starts_with("//") => false,
            _ => continue,
        };
        return Some(PaneLine {
            indent,
            attrs,
            rest: rest.trim_end_matches(char::is_whitespace),
            brace,
        });
    }
    None
}

/// For each line, whether it begins inside a `/* … */` comment, and for a line that is
/// not, the column from which the rest of it is comment (a `//`, or a `/*` that is not
/// closed on the line). Strings are skipped, so a `//` inside one is not a comment.
fn commented(lines: &[&str]) -> Vec<(bool, usize)> {
    let mut depth = 0usize;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let begins_inside = depth > 0;
        let mut from = line.len();
        let bytes = line.as_bytes();
        let mut at = 0;
        let mut in_string = false;
        while at < bytes.len() {
            let two = bytes.get(at..at + 2);
            if depth > 0 {
                if two == Some(b"*/") {
                    depth -= 1;
                    at += 2;
                } else if two == Some(b"/*") {
                    depth += 1;
                    at += 2;
                } else {
                    at += 1;
                }
            } else if in_string {
                match bytes[at] {
                    b'\\' => at += 2,
                    b'"' => {
                        in_string = false;
                        at += 1;
                    }
                    _ => at += 1,
                }
            } else if two == Some(b"/*") {
                from = from.min(at);
                depth += 1;
                at += 2;
            } else if two == Some(b"//") {
                from = from.min(at);
                break;
            } else {
                if bytes[at] == b'"' {
                    in_string = true;
                }
                at += 1;
            }
        }
        out.push((begins_inside, from));
    }
    out
}

fn starts(line: &str, word: &str) -> bool {
    let body = line.trim_start_matches(char::is_whitespace);
    body.strip_prefix(word)
        .is_some_and(|after| !after.chars().next().is_some_and(word_char))
}

/// `layout` with a root `cwd` and, for each of `panes` (a pane's name and the words its
/// command is started with), that command on the pane of that name: the first tab's
/// panes only, before the swap layouts. `suspended`: the commands wait for Enter.
///
/// `Err` is why the layout is not changed at all.
pub fn inject(
    layout: &str,
    cwd: &str,
    panes: &[(String, Vec<String>)],
    suspended: bool,
) -> Result<String, String> {
    // Line ends as Python reads a text file: `\r\n` and a lone `\r` are `\n`.
    let text = layout.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let borrowed: Vec<&str> = lines.iter().map(String::as_str).collect();
    let comments = commented(&borrowed);
    // A line's own text, with what is comment on it taken off, or nothing for a line
    // that begins inside a comment.
    let live = |at: usize| -> &str {
        match comments[at] {
            (true, _) => "",
            (false, from) => &borrowed[at][..from],
        }
    };
    let root = (0..borrowed.len())
        .find(|at| {
            let body = live(*at).trim_start_matches(char::is_whitespace);
            body.strip_prefix("layout").is_some_and(|after| {
                after
                    .trim_start_matches(char::is_whitespace)
                    .starts_with('{')
            })
        })
        .ok_or("no `layout {` block")?;
    let stop = (0..borrowed.len())
        .find(|at| {
            starts(live(*at), "swap_tiled_layout") || starts(live(*at), "swap_floating_layout")
        })
        .unwrap_or(borrowed.len());
    let mut changes: Vec<(usize, String)> = Vec::new();
    for (name, argv) in panes {
        let Some((program, rest_args)) = argv.split_first() else {
            return Err(format!("the command for the pane {name:?} is empty"));
        };
        // Every line that is a pane of this name, comments apart.
        let matching: Vec<usize> = (root + 1..stop.max(root + 1))
            .filter(|at| !comments[*at].0)
            .filter(|at| pane_line(borrowed[*at], name).is_some())
            // A `pane` that is itself after a comment's start on its line is comment.
            .filter(|at| {
                let indent = borrowed[*at].len()
                    - borrowed[*at].trim_start_matches(char::is_whitespace).len();
                indent < comments[*at].1
            })
            .collect();
        let at = match matching.as_slice() {
            [] => return Err(format!("the layout has no pane named '{name}'")),
            [one] => *one,
            many => {
                return Err(format!(
                    "the layout has {} panes named '{name}' (lines {}): which one is meant \
                     cannot be told",
                    many.len(),
                    many.iter()
                        .map(|at| (at + 1).to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        };
        if changes.iter().any(|(line, _)| *line == at) {
            return Err(format!(
                "two startup commands are for one pane (line {})",
                at + 1
            ));
        }
        let found = pane_line(borrowed[at], name).expect("it matched");
        let has = |text: &str, word: &str| {
            text.split(|c: char| !(word_char(c) || c == '='))
                .any(|part| {
                    part.strip_prefix(word)
                        .is_some_and(|after| after.starts_with('='))
                })
        };
        for word in ["command", "args", "start_suspended"] {
            if has(found.attrs, word) || has(found.rest, word) {
                return Err(format!(
                    "the pane '{name}' already has `{word}` in the layout (line {}): a \
                     startup command is not put on top of it",
                    at + 1
                ));
            }
        }
        if found.brace {
            // The pane's own block: it must not already give the pane arguments.
            let mut depth = 1usize;
            for below in at + 1..borrowed.len() {
                let line = live(below);
                if depth == 1 && (starts(line, "args") || starts(line, "command")) {
                    return Err(format!(
                        "the pane '{name}' already has arguments or a command in its block \
                         (line {}): a startup command is not put on top of it",
                        below + 1
                    ));
                }
                depth += line.matches('{').count();
                depth = depth.saturating_sub(line.matches('}').count());
                if depth == 0 {
                    break;
                }
            }
            if depth != 0 {
                return Err(format!(
                    "the block of the pane '{name}' (line {}) is not closed",
                    at + 1
                ));
            }
        }
        let indent = found.indent;
        let mut head = format!(
            "{indent}pane{}name=\"{name}\"{} command={}",
            found.attrs,
            found.rest,
            kdl_string(program)
        );
        if suspended {
            head.push_str(" start_suspended=true");
        }
        let args = if rest_args.is_empty() {
            String::new()
        } else {
            format!(
                "{indent}    args {}",
                rest_args
                    .iter()
                    .map(|arg| kdl_string(arg))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        };
        let line = match (found.brace, args.is_empty()) {
            (true, true) => format!("{head} {{"),
            (true, false) => format!("{head} {{\n{args}"),
            (false, true) => head,
            (false, false) => format!("{head} {{\n{args}\n{indent}}}"),
        };
        changes.push((at, line));
    }
    drop(borrowed);
    for (at, line) in changes {
        lines[at] = line;
    }
    lines.insert(root + 1, format!("    cwd {}", kdl_string(cwd)));
    Ok(lines.join("\n"))
}
