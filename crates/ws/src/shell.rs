//! Reading command text (a task script, a hook line, a shell file) well enough to say what
//! commands it runs, in order, and how deeply each is nested. Nothing here runs anything.
//!
//! It is not a shell. It knows quoting, comments, line continuations, here-documents,
//! command separators, command substitution and block structure for sh, with enough of
//! cmd, PowerShell and Nushell that their one-line forms read the same way. `check-repo`
//! uses it to find the `ws` commands a tree runs. Where the text is beyond it, a command is
//! simply not found, and the contract that needed to find it fails: the reader is allowed
//! to miss, never to invent.

/// One simple command: a command word and its arguments, between separators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simple {
    /// The words, quotes removed, after any leading `if`, `while`, `then`, `do`, `else`, `!`.
    pub words: Vec<String>,
    /// The line it starts on, from 1.
    pub line: usize,
    /// How many blocks it is inside: `{ }`, `then … fi`, `do … done`, `case … esac`, a
    /// function body. 0 is the top level of the text.
    pub depth: usize,
    /// Inside `$( )`, backticks or `( )`.
    pub substituted: bool,
    /// The condition of an `if`, `while` or `until`.
    pub condition: bool,
    /// The separator before it on its line (`||`, `&&`, `|`, `;`, `&`), if any.
    pub before: Option<&'static str>,
    /// The separator after it on its line, if any.
    pub after: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Sep(&'static str),
}

/// One line cut into words and separators, and the delimiter of a here-document it opens.
fn lex(line: &str) -> (Vec<Token>, Option<String>) {
    #[derive(PartialEq)]
    enum Context {
        /// Plain text; the number is how many `(` are open in it.
        Plain(usize),
        Double,
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut stack = vec![Context::Plain(0)];
    let mut heredoc = None;
    let mut at = 0;
    macro_rules! flush {
        () => {
            if started {
                out.push(Token::Word(std::mem::take(&mut word)));
                started = false;
            }
        };
    }
    while at < chars.len() {
        let c = chars[at];
        let next = chars.get(at + 1).copied();
        match stack.last() {
            Some(Context::Double) => {
                match c {
                    '"' => {
                        stack.pop();
                    }
                    '$' if next == Some('(') => {
                        flush!();
                        out.push(Token::Sep("$("));
                        stack.push(Context::Plain(0));
                        at += 1;
                    }
                    '`' => {
                        flush!();
                        out.push(Token::Sep("`"));
                    }
                    '\\' if matches!(next, Some('"' | '\\' | '$' | '`')) => {
                        word.push(next.unwrap_or('\\'));
                        started = true;
                        at += 1;
                    }
                    c => {
                        word.push(c);
                        started = true;
                    }
                }
                at += 1;
                continue;
            }
            Some(Context::Plain(_)) | None => {}
        }
        match c {
            '\'' => {
                started = true;
                at += 1;
                while at < chars.len() && chars[at] != '\'' {
                    word.push(chars[at]);
                    at += 1;
                }
            }
            '"' => {
                started = true;
                stack.push(Context::Double);
            }
            '#' if !started => break, // a comment to the end of the line
            c if c.is_whitespace() => flush!(),
            // A backslash escapes a space or a quote; before anything else it is itself (a
            // Windows path).
            '\\' if matches!(next, Some(' ' | '"' | '\'' | '\\' | ';' | '|' | '&' | '#')) => {
                word.push(next.unwrap_or('\\'));
                started = true;
                at += 1;
            }
            '$' if next == Some('(') => {
                flush!();
                out.push(Token::Sep("$("));
                stack.push(Context::Plain(0));
                at += 1;
            }
            '`' => {
                flush!();
                out.push(Token::Sep("`"));
            }
            ';' => {
                flush!();
                out.push(Token::Sep(";"));
            }
            '|' => {
                flush!();
                if next == Some('|') {
                    out.push(Token::Sep("||"));
                    at += 1;
                } else {
                    out.push(Token::Sep("|"));
                }
            }
            // `2>&1`, `>&2`, `&>file`: part of a redirection, not a separator.
            '&' if word.ends_with('>') || next == Some('>') => {
                word.push(c);
                started = true;
            }
            '&' => {
                flush!();
                if next == Some('&') {
                    out.push(Token::Sep("&&"));
                    at += 1;
                } else {
                    out.push(Token::Sep("&"));
                }
            }
            '<' if next == Some('<') && chars.get(at + 2) != Some(&'<') && heredoc.is_none() => {
                flush!();
                let mut rest: String = chars[at + 2..].iter().collect();
                rest = rest.trim_start_matches('-').trim_start().to_string();
                let name: String = rest
                    .chars()
                    .take_while(|c| !c.is_whitespace() && !matches!(c, ';' | '|' | '&' | ')'))
                    .collect();
                let name = name.trim_matches(['\'', '"']).to_string();
                if !name.is_empty() {
                    heredoc = Some(name);
                }
                // The delimiter is not a word of the command.
                at += 2;
                while at < chars.len() && (chars[at] == '-' || chars[at].is_whitespace()) {
                    at += 1;
                }
                while at < chars.len()
                    && !chars[at].is_whitespace()
                    && !matches!(chars[at], ';' | '|' | '&' | ')')
                {
                    at += 1;
                }
                continue;
            }
            '(' => {
                flush!();
                if let Some(Context::Plain(open)) = stack.last_mut() {
                    *open += 1;
                }
                out.push(Token::Sep("("));
            }
            ')' => {
                flush!();
                let nested = stack.len() > 1;
                match stack.last_mut() {
                    Some(Context::Plain(open)) if *open > 0 => {
                        *open -= 1;
                        out.push(Token::Sep(")"));
                    }
                    // The end of a `$(`: back to whatever it was in.
                    Some(Context::Plain(_)) if nested => {
                        stack.pop();
                        out.push(Token::Sep(")"));
                    }
                    // A `)` nothing opened: the end of a `case` pattern.
                    _ => out.push(Token::Sep("pattern)")),
                }
            }
            // A brace on its own is a block; inside a word (`${x}`, `{{ tera }}`) it is text.
            '{' | '}'
                if !started
                    && next.is_none_or(|n| n.is_whitespace() || n == ';')
                    && (at == 0 || chars[at - 1].is_whitespace() || chars[at - 1] == ';') =>
            {
                out.push(Token::Sep(if c == '{' { "{" } else { "}" }));
            }
            // Nushell's `^command` and cmd's escape: the caret is not part of the name.
            '^' if !started => {}
            c => {
                word.push(c);
                started = true;
            }
        }
        at += 1;
    }
    if started {
        out.push(Token::Word(word));
    }
    (out, heredoc)
}

/// The text as lines that are each a whole command line: comments gone, a trailing
/// backslash joined to the next line, the body of a here-document left out.
fn logical_lines(text: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    let mut skip_until: Option<String> = None;
    for (n, raw) in text.lines().enumerate() {
        let raw = raw.trim_end_matches('\r');
        if let Some(delimiter) = &skip_until {
            if raw.trim() == delimiter {
                skip_until = None;
            }
            continue;
        }
        let trimmed = raw.trim_start();
        if pending.is_none()
            && (trimmed.starts_with('#')
                || trimmed.starts_with("REM ")
                || trimmed.starts_with("::"))
        {
            continue;
        }
        let (start, mut line) = pending.take().unwrap_or((n + 1, String::new()));
        match raw.strip_suffix('\\') {
            Some(head) if !head.ends_with('\\') => {
                line.push_str(head);
                line.push(' ');
                pending = Some((start, line));
                continue;
            }
            _ => line.push_str(raw),
        }
        if let (_, Some(delimiter)) = lex(&line) {
            skip_until = Some(delimiter);
        }
        out.push((start, line));
    }
    if let Some(rest) = pending {
        out.push(rest);
    }
    out
}

/// Every simple command in the text, in order.
pub fn simples(text: &str) -> Vec<Simple> {
    let mut out: Vec<Simple> = Vec::new();
    let mut depth: usize = 0;
    let mut substituted: usize = 0;
    let mut backtick = false;
    for (line, content) in logical_lines(text) {
        let (tokens, _) = lex(&content);
        let mut words: Vec<String> = Vec::new();
        let mut before: Option<&'static str> = None;
        // What ends the command being gathered, and with which separator.
        let close = |words: &mut Vec<String>,
                     after: Option<&'static str>,
                     before: &mut Option<&'static str>,
                     depth: &mut usize,
                     substituted: usize,
                     out: &mut Vec<Simple>| {
            let mut words = std::mem::take(words);
            let mut condition = false;
            // Leading keywords say where the command stands; they are not part of it.
            loop {
                match words.first().map(String::as_str) {
                    Some("if" | "while" | "until" | "elif") => {
                        if words[0] == "elif" {
                            *depth = depth.saturating_sub(1);
                        }
                        condition = true;
                        words.remove(0);
                    }
                    Some("then" | "do") => {
                        *depth += 1;
                        words.remove(0);
                    }
                    Some("else") => {
                        words.remove(0);
                    }
                    Some("fi" | "done" | "esac") => {
                        *depth = depth.saturating_sub(1);
                        words.remove(0);
                    }
                    Some("!") => {
                        words.remove(0);
                    }
                    _ => break,
                }
            }
            // `case x in`: what follows is inside it.
            let opens_case = words.first().is_some_and(|w| w == "case")
                && words.last().is_some_and(|w| w == "in");
            if !words.is_empty() && !opens_case {
                out.push(Simple {
                    words,
                    line,
                    depth: *depth,
                    substituted: substituted > 0,
                    condition,
                    before: *before,
                    after,
                });
            }
            if opens_case {
                *depth += 1;
            }
            *before = after;
        };
        for token in tokens {
            match token {
                Token::Word(word) => words.push(word),
                Token::Sep("pattern)") => {
                    // What was gathered is a `case` pattern, not a command.
                    words.clear();
                    before = None;
                }
                Token::Sep(sep @ ("{" | "}")) => {
                    close(
                        &mut words,
                        None,
                        &mut before,
                        &mut depth,
                        substituted,
                        &mut out,
                    );
                    before = None;
                    if sep == "{" {
                        depth += 1;
                    } else {
                        depth = depth.saturating_sub(1);
                    }
                }
                Token::Sep(sep @ ("(" | "$(")) => {
                    // `name() {`: the word before `(` is a function's name, not a command.
                    if sep == "(" && words.len() == 1 {
                        words.clear();
                    }
                    close(
                        &mut words,
                        None,
                        &mut before,
                        &mut depth,
                        substituted,
                        &mut out,
                    );
                    before = None;
                    substituted += 1;
                }
                Token::Sep(")") => {
                    close(
                        &mut words,
                        None,
                        &mut before,
                        &mut depth,
                        substituted,
                        &mut out,
                    );
                    before = None;
                    substituted = substituted.saturating_sub(1);
                }
                Token::Sep("`") => {
                    close(
                        &mut words,
                        None,
                        &mut before,
                        &mut depth,
                        substituted,
                        &mut out,
                    );
                    before = None;
                    backtick = !backtick;
                    if backtick {
                        substituted += 1;
                    } else {
                        substituted = substituted.saturating_sub(1);
                    }
                }
                Token::Sep(sep) => {
                    close(
                        &mut words,
                        Some(sep),
                        &mut before,
                        &mut depth,
                        substituted,
                        &mut out,
                    );
                }
            }
        }
        close(
            &mut words,
            None,
            &mut before,
            &mut depth,
            substituted,
            &mut out,
        );
    }
    out
}

/// Where the command itself starts in a simple command's words: after any `NAME=value`
/// assignments and after the commands that only run another (`command`, `exec`, `env`,
/// `sudo`, `nohup`, `time`, `timeout N`, `xargs`, `mise exec … --`, PowerShell's `&`).
/// The second value says whether `exec` was among them.
pub fn command_at(words: &[String]) -> (usize, bool) {
    let assignment = |word: &str| {
        word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    };
    let mut at = 0;
    let mut exec = false;
    while at < words.len() {
        let word = words[at].as_str();
        if assignment(word) {
            at += 1;
            continue;
        }
        match word {
            "exec" => {
                exec = true;
                at += 1;
            }
            "command" | "nohup" | "time" | "builtin" | "call" => at += 1,
            "env" | "sudo" | "xargs" => {
                at += 1;
                while at < words.len() && (words[at].starts_with('-') || assignment(&words[at])) {
                    at += 1;
                }
            }
            "timeout" => {
                at += 1;
                while at < words.len() && words[at].starts_with('-') {
                    at += 1;
                }
                at += 1; // the duration
            }
            "mise" if matches!(words.get(at + 1).map(String::as_str), Some("exec" | "x")) => {
                match words[at..].iter().position(|w| w == "--") {
                    Some(dashes) => at += dashes + 1,
                    None => break,
                }
            }
            _ => break,
        }
    }
    (at.min(words.len()), exec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<Vec<String>> {
        simples(text)
            .into_iter()
            .map(|simple| simple.words)
            .collect()
    }

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn commands_are_cut_at_separators_with_quotes_kept_whole() {
        assert_eq!(
            all(r#""$py" "$root/scripts/ws/ws.py" baseline snapshot || true; echo 'a b' "c d""#),
            [
                list(&["$py", "$root/scripts/ws/ws.py", "baseline", "snapshot"]),
                list(&["true"]),
                list(&["echo", "a b", "c d"]),
            ]
        );
        let seen = simples("a && b || c | d & e");
        assert_eq!(
            seen.iter().map(|s| (s.before, s.after)).collect::<Vec<_>>(),
            [
                (None, Some("&&")),
                (Some("&&"), Some("||")),
                (Some("||"), Some("|")),
                (Some("|"), Some("&")),
                (Some("&"), None)
            ]
        );
        // A redirection's ampersand is not a separator.
        assert_eq!(
            all("echo x >&2; cmd 2>&1 | tee log"),
            [
                list(&["echo", "x", ">&2"]),
                list(&["cmd", "2>&1"]),
                list(&["tee", "log"])
            ]
        );
    }

    #[test]
    fn comments_continuations_and_here_documents_are_not_commands() {
        assert_eq!(
            all("# ws frobnicate\n  # another\nexit 0 # ws.py baseline snapshot"),
            [list(&["exit", "0"])]
        );
        assert_eq!(
            all("ws \\\n  baseline \\\n  snapshot\necho done"),
            [
                list(&["ws", "baseline", "snapshot"]),
                list(&["echo", "done"])
            ]
        );
        assert_eq!(
            all(
                "cat <<EOF\nws frobnicate\n$(ws nonsense)\nEOF\necho after\ncat <<-'END' | tee x\n\tws no\n\tEND\nlast"
            ),
            [
                list(&["cat"]),
                list(&["echo", "after"]),
                list(&["cat"]),
                list(&["tee", "x"]),
                list(&["last"])
            ]
        );
        assert_eq!(
            all("REM ws frobnicate\r\n:: ws again\r\necho hi\r\n"),
            [list(&["echo", "hi"])]
        );
    }

    #[test]
    fn substitutions_are_commands_and_say_so() {
        let seen = simples("x=\"$(ws status --json)\"; y=`ws help`; (ws open)");
        let inner: Vec<_> = seen
            .iter()
            .filter(|s| s.substituted)
            .map(|s| s.words.clone())
            .collect();
        assert_eq!(
            inner,
            [
                list(&["ws", "status", "--json"]),
                list(&["ws", "help"]),
                list(&["ws", "open"])
            ]
        );
        assert!(
            seen.iter()
                .any(|s| !s.substituted && s.words == list(&["x="]))
        );
    }

    #[test]
    fn depth_follows_blocks() {
        let script = "py=$(command -v python3) || {\n  echo none >&2\n  exit 0\n}\n\"$py\" ws.py baseline snapshot\nrc=$?\n[ \"$rc\" -eq 3 ] && exit 3\nexit 0\n";
        let seen: Vec<(Vec<String>, usize)> = simples(script)
            .into_iter()
            .map(|s| (s.words, s.depth))
            .collect();
        assert!(seen.contains(&(list(&["exit", "0"]), 1)), "{seen:?}"); // inside the braces
        assert!(
            seen.contains(&(list(&["$py", "ws.py", "baseline", "snapshot"]), 0)),
            "{seen:?}"
        );
        assert!(seen.contains(&(list(&["exit", "3"]), 0)), "{seen:?}");
        assert_eq!(seen.last().unwrap(), &(list(&["exit", "0"]), 0));

        let seen = simples(
            "if ! ws baseline snapshot; then exit 3; fi\nif false; then ws no; fi\nwhile true; do ws again; done\nlast",
        );
        let brief: Vec<(String, usize, bool)> = seen
            .iter()
            .map(|s| (s.words.join(" "), s.depth, s.condition))
            .collect();
        assert_eq!(
            brief,
            [
                ("ws baseline snapshot".to_string(), 0, true),
                ("exit 3".to_string(), 1, false),
                ("false".to_string(), 0, true),
                ("ws no".to_string(), 1, false),
                ("true".to_string(), 0, true),
                ("ws again".to_string(), 1, false),
                ("last".to_string(), 0, false),
            ]
        );
        // A function body and a `case` arm are inside something; the arm's pattern is not a command.
        let seen = simples(
            "wsa() { ws apply \"$@\"; }\ncase \"$1\" in\n  ws) echo it ;;\n  *) ws help ;;\nesac\nws end",
        );
        let brief: Vec<(String, usize)> =
            seen.iter().map(|s| (s.words.join(" "), s.depth)).collect();
        assert_eq!(
            brief,
            [
                ("ws apply $@".to_string(), 1),
                ("echo it".to_string(), 1),
                ("ws help".to_string(), 1),
                ("ws end".to_string(), 0)
            ]
        );
    }

    #[test]
    fn other_shells_one_liners_read_the_same_way() {
        assert_eq!(
            all("def --wrapped wse [...args] { ^ws edit ...$args }")
                .last()
                .unwrap(),
            &list(&["ws", "edit", "...$args"])
        );
        assert_eq!(
            all("function wsa { ws apply @args }").last().unwrap(),
            &list(&["ws", "apply", "@args"])
        );
        assert_eq!(
            all(
                "python \"{{ xdg_config_home }}/mise/scripts/ws/ws.py\" baseline snapshot || (if errorlevel 3 if not errorlevel 4 exit /b 3) & exit /b 0"
            ),
            [
                list(&[
                    "python",
                    "{{ xdg_config_home }}/mise/scripts/ws/ws.py",
                    "baseline",
                    "snapshot"
                ]),
                list(&[
                    "errorlevel",
                    "3",
                    "if",
                    "not",
                    "errorlevel",
                    "4",
                    "exit",
                    "/b",
                    "3"
                ]),
                list(&["exit", "/b", "0"]),
            ]
        );
        assert_eq!(
            all(r"C:\Users\me\ws.exe status"),
            [list(&[r"C:\Users\me\ws.exe", "status"])]
        );
    }

    #[test]
    fn the_command_is_found_after_what_only_runs_it() {
        let at = |text: &str| {
            let words: Vec<String> = text.split(' ').map(str::to_string).collect();
            let (at, exec) = command_at(&words);
            (words.get(at).cloned().unwrap_or_default(), exec)
        };
        assert_eq!(at("ws apply"), ("ws".to_string(), false));
        assert_eq!(at("WS_REPO=/x FOO=1 ws apply"), ("ws".to_string(), false));
        assert_eq!(at("exec ws baseline snapshot"), ("ws".to_string(), true));
        assert_eq!(at("command ws x"), ("ws".to_string(), false));
        assert_eq!(at("env -i X=1 ws x"), ("ws".to_string(), false));
        assert_eq!(at("sudo -n ws x"), ("ws".to_string(), false));
        assert_eq!(at("timeout 5 ws x"), ("ws".to_string(), false));
        assert_eq!(at("mise exec -- ws x"), ("ws".to_string(), false));
        assert_eq!(at("mise which ws"), ("mise".to_string(), false));
        assert_eq!(at("x=1"), (String::new(), false));
    }
}
