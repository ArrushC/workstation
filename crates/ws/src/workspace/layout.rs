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
//! - And it refuses the KDL that reading lines cannot follow: a raw string (`r"…"`,
//!   `r#"…"#`), a string that is not closed on its line, a slashdash (`/-`, which
//!   comments out the node after it), a line continuation (`\`) and one of KDL's other
//!   line ends (form feed, U+0085, U+2028, U+2029), each anywhere in the file; a `;` (a
//!   second node on a line) between `layout {` and the first swap layout (the swap
//!   layouts are full of them and are not changed); anything after `layout {` on its
//!   line; and a pane named on a line that does not begin with it. A pane is looked for only inside the
//!   `layout { … }` block, whose end is found by counting braces that are neither in a
//!   string nor in a comment.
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
    /// The column of `name="…"` in the line.
    name_at: usize,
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
            name_at: indent.len() + "pane".len() + at,
            indent,
            attrs,
            rest: rest.trim_end_matches(char::is_whitespace),
            brace,
        });
    }
    None
}

/// Each line as its structure only: what is comment is taken off (a `/* … */` becomes
/// spaces, a `//` ends the line) and what is inside a string becomes spaces between its
/// quotes, byte for byte, so a column in a line is the same column in its structure.
/// Braces, `;` and words are then read from this, never from the text of a string or a
/// comment.
///
/// `Err` names the KDL this does not follow, with its line.
fn structure(lines: &[&str]) -> Result<Vec<String>, String> {
    let mut depth = 0usize;
    let mut out = Vec::with_capacity(lines.len());
    for (number, line) in lines.iter().enumerate() {
        let number = number + 1;
        // KDL ends a line at these too, and this reads lines by `\n` alone: two nodes
        // would be read as one.
        if line.contains(['\u{c}', '\u{85}', '\u{2028}', '\u{2029}']) {
            return Err(format!(
                "line {number} has a line end that is not a newline (a form feed, U+0085, \
                 U+2028 or U+2029): this reads a layout a line at a time"
            ));
        }
        let bytes = line.as_bytes();
        let mut kept: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut at = 0;
        let mut in_string = false;
        while at < bytes.len() {
            let two = bytes.get(at..at + 2);
            if depth > 0 {
                if two == Some(b"*/") {
                    depth -= 1;
                    kept.extend(b"  ");
                    at += 2;
                } else if two == Some(b"/*") {
                    depth += 1;
                    kept.extend(b"  ");
                    at += 2;
                } else {
                    kept.push(b' ');
                    at += 1;
                }
            } else if in_string {
                match bytes[at] {
                    b'\\' if at + 1 < bytes.len() => {
                        kept.extend(b"  ");
                        at += 2;
                    }
                    b'"' => {
                        in_string = false;
                        kept.push(b'"');
                        at += 1;
                    }
                    _ => {
                        kept.push(b' ');
                        at += 1;
                    }
                }
            } else if two == Some(b"/*") {
                depth += 1;
                kept.extend(b"  ");
                at += 2;
            } else if two == Some(b"//") {
                break;
            } else if two == Some(b"/-") {
                return Err(format!(
                    "line {number} has a slashdash (`/-`), which comments out what follows \
                     it: this does not follow that"
                ));
            } else if bytes[at] == b'\\' {
                return Err(format!(
                    "line {number} has a line continuation (`\\`): this reads a layout a \
                     line at a time"
                ));
            } else if bytes[at] == b'"' {
                // `r"…"` and `r#"…"#` are raw strings, whose end is not a plain quote.
                let before = &bytes[..at];
                let hashes = before.iter().rev().take_while(|b| **b == b'#').count();
                let lead = &before[..before.len() - hashes];
                let raw = lead.last() == Some(&b'r')
                    && !lead[..lead.len() - 1]
                        .last()
                        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80);
                if raw {
                    return Err(format!(
                        "line {number} has a raw string (r\"…\"): this does not read those"
                    ));
                }
                in_string = true;
                kept.push(b'"');
                at += 1;
            } else {
                kept.push(bytes[at]);
                at += 1;
            }
        }
        if in_string {
            return Err(format!(
                "line {number} has a string that is not closed on that line"
            ));
        }
        // Only whole strings and comments were replaced, each byte by a space.
        out.push(String::from_utf8(kept).expect("code bytes are kept whole"));
    }
    Ok(out)
}

/// How many blocks a line opens, less how many it closes: from its structure.
fn braces(structure: &str) -> (usize, usize) {
    (
        structure.matches('{').count(),
        structure.matches('}').count(),
    )
}

fn starts(line: &str, word: &str) -> bool {
    let body = line.trim_start_matches(char::is_whitespace);
    body.strip_prefix(word)
        .is_some_and(|after| !after.chars().next().is_some_and(word_char))
}

/// `layout` with a root `cwd` and, for each of `panes` (a pane's name and the words its
/// command is started with), that command on the pane of that name: among the
/// panes before the first swap layout, whichever tab they are in. `suspended`: the commands wait for Enter.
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
    let structure = structure(&borrowed)?;
    // A line's structure: no comment, no string's text.
    let live = |at: usize| -> &str { &structure[at] };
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
    // The root is a block of the file itself, and its line holds its opening and nothing
    // else: the `cwd` goes on the line after it.
    let before: (usize, usize) = (0..root)
        .map(|at| braces(live(at)))
        .fold((0, 0), |sum, line| (sum.0 + line.0, sum.1 + line.1));
    if before.0 != before.1 {
        return Err(format!(
            "`layout {{` (line {}) is inside another block",
            root + 1
        ));
    }
    let after_open = live(root)
        .split_once('{')
        .map_or("", |(_, after)| after.trim());
    if !after_open.is_empty() {
        return Err(format!(
            "the `layout {{` line (line {}) holds more than the block's opening",
            root + 1
        ));
    }
    // Where the layout block ends: the line that closes it.
    let mut depth = 0usize;
    let mut end = None;
    for at in root..borrowed.len() {
        let (opens, closes) = braces(live(at));
        depth += opens;
        if closes >= depth {
            end = Some(at);
            break;
        }
        depth -= closes;
    }
    let end = end.ok_or("the `layout {` block is not closed")?;
    let stop = (root..end)
        .find(|at| {
            starts(live(*at), "swap_tiled_layout") || starts(live(*at), "swap_floating_layout")
        })
        .unwrap_or(end);
    if let Some(at) = (root..stop).find(|at| live(*at).contains(';')) {
        return Err(format!(
            "line {} has a `;` (a second node on one line): this reads a layout a line at \
             a time",
            at + 1
        ));
    }
    // `name="NAME"` at a column of a line, as structure: a property, not text in a string.
    let named_at = |at: usize, name: &str, column: usize| {
        let blank = format!("name=\"{}\"", " ".repeat(name.len()));
        live(at).get(column..column + blank.len()) == Some(blank.as_str())
    };
    let mut changes: Vec<(usize, String)> = Vec::new();
    for (name, argv) in panes {
        let Some((program, rest_args)) = argv.split_first() else {
            return Err(format!("the command for the pane {name:?} is empty"));
        };
        // Every line that is a pane of this name: a `pane` that is not comment, with the
        // name as a property of it.
        let matching: Vec<usize> = (root + 1..stop.max(root + 1))
            .filter(|at| starts(live(*at), "pane"))
            .filter(|at| {
                pane_line(borrowed[*at], name)
                    .is_some_and(|found| named_at(*at, name, found.name_at))
            })
            .collect();
        // The name also on a line that is not such a pane line (a pane after its parent's
        // `{`, say): a second pane of the name, in a form reading lines does not follow.
        // (With no pane line at all it is the Python's "no pane named", below.)
        let needle = format!("name=\"{name}\"");
        if let Some(at) = (root + 1..stop.max(root + 1)).find(|at| {
            !matching.is_empty()
                && !matching.contains(at)
                && live(*at)
                    .split(|c: char| !word_char(c))
                    .any(|word| word == "pane")
                && borrowed[*at]
                    .match_indices(&needle)
                    .any(|(column, _)| named_at(*at, name, column))
        }) {
            return Err(format!(
                "line {} names a pane '{name}' in a form this does not read (a pane line is \
                 `pane … name=\"{name}\" …` on a line of its own)",
                at + 1
            ));
        }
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
            for below in at + 1..=end {
                let line = live(below);
                if depth == 1 && (starts(line, "args") || starts(line, "command")) {
                    return Err(format!(
                        "the pane '{name}' already has arguments or a command in its block \
                         (line {}): a startup command is not put on top of it",
                        below + 1
                    ));
                }
                let (opens, closes) = braces(line);
                depth += opens;
                depth = depth.saturating_sub(closes);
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
