//! fzf pickers, yes/no prompts and the editor: what the interactive commands share.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use crate::core::{process, term};

/// Catppuccin Mocha with the mauve accent, as the rest of the toolbelt.
const FZF_COLORS: &str = "--color=bg+:#313244,spinner:#f5e0dc,hl:#f38ba8,fg:#cdd6f4,header:#f38ba8,\
                          info:#cba6f7,pointer:#cba6f7,marker:#b4befe,fg+:#cdd6f4,prompt:#cba6f7,hl+:#f38ba8,border:#6c7086";

/// What a picker returned.
#[derive(Debug, PartialEq, Eq)]
pub struct Pick {
    /// The `--expect` key that ended the picker (empty for Enter).
    pub key: String,
    /// The first tab-separated field of the chosen line.
    pub id: String,
}

#[derive(Default)]
pub struct Fzf<'a> {
    pub prompt: &'a str,
    pub header: &'a str,
    /// The command fzf runs for the preview; the chosen line's id is added to it.
    pub preview: &'a [String],
    pub preview_window: &'a str,
    pub expect: &'a [&'a str],
    /// What the search starts with.
    pub query: &'a str,
}

/// What came back from a picker whose rows are numbered.
#[derive(Debug, PartialEq, Eq)]
pub enum Row {
    /// Cancelled, nothing matched, or no fzf.
    Nothing,
    /// The row chosen: one of those offered, by its place among them.
    Chosen(usize),
    /// Something that is not the number of a row that was offered. Never acted on.
    NotOffered(String),
}

/// The number of a row as this program wrote it: digits only, no sign, no space, no
/// leading zero, and below `rows`. Anything else is not a row.
pub fn row_number(text: &str, rows: usize) -> Option<usize> {
    let plain = !text.is_empty()
        && text.len() <= 9
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    let n: usize = if plain {
        text.parse().ok()?
    } else {
        return None;
    };
    (n < rows).then_some(n)
}

/// Run fzf over rows of display text, and say which was chosen. Each row goes to fzf as
/// `<n><TAB><text>`, and what comes back is acted on only when it is, whole and to the
/// letter, one of the rows that were sent, and only one: then that row's number is the
/// answer. So what comes back is one of the rows offered in this call or it is nothing: no
/// text a picker printed is ever looked up, let alone run, whatever options the person's
/// own fzf settings add (a line with the search typed, several rows at once, part of a
/// row). A tab or a line break in a row's text is shown as a space.
pub fn fzf_row(rows: &[String], how: &Fzf) -> Row {
    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(n, text)| format!("{n}\t{}", plain_row(text)))
        .collect();
    match fzf_output(&lines, how, ONE_ROW) {
        None => Row::Nothing,
        Some(printed) => chosen_row(&lines, &printed),
    }
}

/// A row's text as it is sent: every control character made a space, except the colour
/// sequences this program writes itself (`ESC [ <digits and ;> m`). What a title, a task's
/// description or a health row may hold (a tab, a line break, an escape sequence fzf would
/// take out or act on) can then neither draw on the terminal nor make the row that comes
/// back differ from the row that was sent.
fn plain_row(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c == '\x1b' && chars.get(at + 1) == Some(&'[') {
            let body = chars[at + 2..]
                .iter()
                .take_while(|c| c.is_ascii_digit() || **c == ';')
                .count();
            if chars.get(at + 2 + body) == Some(&'m') {
                out.extend(&chars[at..at + 3 + body]);
                at += 3 + body;
                continue;
            }
        }
        out.push(if c.is_control() { ' ' } else { c });
        at += 1;
    }
    out
}

/// What a picker of numbered rows must print: the one row accepted, and nothing else. These
/// options are given after everything else, the person's own `FZF_DEFAULT_OPTS` included,
/// so they stand: no line with the search typed, no second row, no NUL for a line end.
/// Everything else of the person's fzf (keys, colours, layout) is left as it is.
const ONE_ROW: &[&str] = &["--no-print-query", "--no-multi", "--no-print0"];

/// The row that `printed` (fzf's output) names, among `lines` (what fzf was given). The
/// output is read as one thing and no part of it is skipped: it must be exactly one line,
/// and that line must be, whole, the row sent under the number it begins with. An option
/// that still changes what fzf prints (a key's name before the row, part of a row, another
/// field) therefore gives an answer that is not a row, which is acted on by nobody.
fn chosen_row(lines: &[String], printed: &str) -> Row {
    let printed = printed.strip_suffix('\n').unwrap_or(printed);
    let printed = printed.strip_suffix('\r').unwrap_or(printed);
    if printed.chars().all(|c| matches!(c, '\n' | '\r')) {
        return Row::Nothing;
    }
    let line = without_colour(printed);
    let chosen = (!line.contains(['\n', '\r']))
        .then(|| row_number(line.split('\t').next()?, lines.len()))
        .flatten()
        .filter(|n| without_colour(&lines[*n]) == line);
    match chosen {
        Some(n) => Row::Chosen(n),
        None => Row::NotOffered(printed.lines().next().unwrap_or_default().to_string()),
    }
}

/// What came back from a picker of numbered rows that ends on a key (`--expect`).
#[derive(Debug, PartialEq, Eq)]
pub enum KeyedRow {
    /// Cancelled, nothing matched, or no fzf.
    Nothing,
    /// The key that ended the picker (empty for Enter) and the row chosen.
    Chosen(String, usize),
    /// Anything else: not acted on.
    NotOffered(String),
}

/// `fzf_row`, for a picker that ends on one of `how.expect` or on Enter. fzf then prints
/// the key's name (an empty line for Enter) and then the row: what comes back is acted on
/// only when it is exactly those two lines, the key one of `how.expect` or none, and the
/// row whole and to the letter one of the rows sent.
pub fn fzf_row_keyed(rows: &[String], how: &Fzf) -> KeyedRow {
    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(n, text)| format!("{n}\t{}", plain_row(text)))
        .collect();
    let Some(printed) = fzf_output(&lines, how, ONE_ROW) else {
        return KeyedRow::Nothing;
    };
    chosen_keyed(&lines, how.expect, &printed)
}

fn chosen_keyed(lines: &[String], expect: &[&str], printed: &str) -> KeyedRow {
    let body = printed.strip_suffix('\n').unwrap_or(printed);
    let body = body.strip_suffix('\r').unwrap_or(body);
    let refused = || KeyedRow::NotOffered(printed.lines().take(2).collect::<Vec<_>>().join(" | "));
    let Some((key, row)) = body.split_once('\n') else {
        return refused();
    };
    let key = key.strip_suffix('\r').unwrap_or(key);
    if !(key.is_empty() || expect.contains(&key)) {
        return refused();
    }
    match chosen_row(lines, row) {
        Row::Chosen(n) => KeyedRow::Chosen(key.to_string(), n),
        Row::Nothing => KeyedRow::Nothing,
        Row::NotOffered(_) => refused(),
    }
}

/// Run fzf over `id<TAB>display` lines. Only the id comes back, so nothing the picker shows
/// is ever executed. `None` when cancelled (Esc, Ctrl-C), nothing matched, or fzf is missing.
pub fn fzf(lines: &[String], how: &Fzf) -> Option<Pick> {
    let text = fzf_output(lines, how, &[])?;
    let mut rows = text.split('\n');
    let key = if how.expect.is_empty() {
        String::new()
    } else {
        rows.next().unwrap_or_default().to_string()
    };
    let id = rows
        .find(|row| !row.is_empty())?
        .split('\t')
        .next()?
        .to_string();
    Some(Pick { key, id })
}

/// The command line fzf is given for previews: this program and its arguments, then fzf's
/// own `{1}` (the row's first field, which fzf quotes). fzf hands it to a shell, the one
/// string here that a shell reads, so every argument is quoted for that shell or there is
/// no preview at all: on Windows the shell is `cmd`, where `%`, `!`, `"` and a line break
/// cannot be made plain inside a quoted argument.
fn preview_line(preview: &[String]) -> Option<String> {
    if cfg!(windows) {
        let mut line = String::new();
        for arg in preview {
            if arg
                .chars()
                .any(|c| matches!(c, '%' | '!' | '"') || c.is_control())
            {
                return None;
            }
            // Quoted, `&`, `|`, `<`, `>`, `^`, `(`, `)` and spaces are plain text to cmd; a
            // backslash before the closing quote is doubled for the program's own parsing.
            let closing = arg.chars().rev().take_while(|c| *c == '\\').count();
            line.push_str(&format!("\"{arg}{}\" ", "\\".repeat(closing)));
        }
        return Some(format!("{line}{{1}}"));
    }
    Some(format!("{} {{1}}", process::shell_join(preview)))
}

/// What fzf printed for these lines, when a row was accepted. `None` when cancelled,
/// nothing matched, or fzf is missing or could not be started.
fn fzf_output(lines: &[String], how: &Fzf, last: &[&str]) -> Option<String> {
    let program = process::which("fzf")?;
    let mut run = Command::new(program);
    run.args(["--ansi", "--delimiter", "\t", "--with-nth", "2.."])
        .args(["--prompt", &format!("{} ", how.prompt)])
        .args([
            "--layout", "reverse", "--height", "90%", "--border", "rounded",
        ])
        .args([
            "--info",
            "inline-right",
            "--tiebreak",
            "begin,index",
            FZF_COLORS,
        ]);
    if !how.header.is_empty() {
        run.args(["--header", how.header, "--header-first"]);
    }
    if !how.preview.is_empty()
        && let Some(line) = preview_line(how.preview)
    {
        run.args(["--preview", &line])
            .args(["--preview-window", how.preview_window]);
    }
    if !how.expect.is_empty() {
        run.args(["--expect", &how.expect.join(",")]);
    }
    if !how.query.is_empty() {
        run.args(["--query", how.query]);
    }
    // Last, so that they stand whatever came before, the person's own settings included.
    run.args(last);
    // fzf, and what it starts for a preview, inherit nothing of the old hand-off between
    // ws and its Python (legacy sanitisation).
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        run.env_remove(name);
    }
    // fzf hands the preview command to `$SHELL` when that is set. The command is quoted
    // for one shell: `sh` on Unix, `cmd` (fzf's own choice with no `SHELL`) on Windows. So
    // that is the shell fzf is given, whatever the person's own is.
    if cfg!(windows) {
        run.env_remove("SHELL");
    } else if Path::new("/bin/sh").exists() {
        run.env("SHELL", "/bin/sh");
    }
    let mut child = run
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        // fzf may stop reading early (cancelled): a failed write is not an answer.
        let _ = stdin.write_all((lines.join("\n") + "\n").as_bytes());
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None; // 1: no match, 130: cancelled
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `text` without the colour sequences fzf takes out of a row before it prints it: the
/// ones `plain_row` lets through, `ESC [ <digits and ;> m`.
fn without_colour(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '\x1b' && chars.get(at + 1) == Some(&'[') {
            let body = chars[at + 2..]
                .iter()
                .take_while(|c| c.is_ascii_digit() || **c == ';')
                .count();
            if chars.get(at + 2 + body) == Some(&'m') {
                at += 3 + body;
                continue;
            }
        }
        out.push(chars[at]);
        at += 1;
    }
    out
}

/// A line typed at the terminal, trimmed and in lower case; `None` at the end of input or
/// when it cannot be read (a new line is printed then, as after Ctrl-D).
fn reply(prompt: &str) -> Option<String> {
    let mut stdout = std::io::stdout();
    let _ = write!(stdout, "{prompt}");
    let _ = stdout.flush();
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(read) if read > 0 => Some(line.trim().to_lowercase()),
        _ => {
            let _ = writeln!(stdout);
            None
        }
    }
}

/// A yes-or-no question. Without a terminal the answer is no, whatever the default. Only an
/// answer that starts with `y` is a yes; an empty line is the default.
pub fn confirm(question: &str, default: bool) -> bool {
    if !term::interactive() {
        return false;
    }
    let hint = if default { "[Y/n]" } else { "[y/N]" };
    match reply(&format!("{question} {hint} ")) {
        Some(answer) if answer.is_empty() => default,
        Some(answer) => answer.starts_with('y'),
        None => false,
    }
}

pub fn pause() {
    let _ = reply("Press Enter to go back ");
}

/// A one-letter menu: options are (key, label). Empty without a terminal.
pub fn choose(question: &str, options: &[(&str, String)], default: &str) -> String {
    if !term::interactive() {
        return String::new();
    }
    for (key, label) in options {
        println!("  {key}  {label}");
    }
    match reply(&format!("{question} ")) {
        Some(answer) if answer.is_empty() => default.to_string(),
        Some(answer) => answer,
        None => String::new(),
    }
}

/// A command line split into words: quotes group, a backslash escapes (outside single
/// quotes; not on Windows, where it is a path separator).
fn split_words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quote, mut started) = (None, false);
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (Some(q), c) if c == q => quote = None,
            (None | Some('"'), '\\') if !cfg!(windows) => {
                word.push(chars.next().unwrap_or('\\'));
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (_, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The person's editor on these files, side by side where the editor can split: `editor`,
/// else `VISUAL`, `EDITOR`, else the first of hx, nvim, vim, vi, notepad that is installed.
pub fn editor_argv(files: &[PathBuf], editor: Option<&str>) -> Vec<String> {
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let command = editor
        .map(str::to_string)
        .filter(|value| !value.is_empty())
        .or_else(|| env("VISUAL"))
        .or_else(|| env("EDITOR"))
        .or_else(|| {
            ["hx", "nvim", "vim", "vi", "notepad"]
                .into_iter()
                .find(|name| process::which(name).is_some())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let mut argv = split_words(&command);
    if argv.is_empty() {
        argv.push("vi".to_string());
    }
    let name = Path::new(&argv[0])
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let waits = matches!(name.as_str(), "code" | "codium" | "zed");
    if waits {
        argv.push("--wait".to_string());
    } else if files.len() > 1 {
        match name.as_str() {
            "hx" | "helix" => argv.push("--vsplit".to_string()),
            "nvim" | "vim" | "vi" => argv.push("-O".to_string()),
            _ => {}
        }
    }
    argv.extend(files.iter().map(|file| file.to_string_lossy().into_owned()));
    argv
}

/// Open the files in the editor and wait for it. `None` when it could not be started.
pub fn edit(files: &[PathBuf], editor: Option<&str>) -> Option<ExitStatus> {
    edit_ending(files, editor, "\n")
}

/// `edit`, its `$ <command>` line ended with `end` (`ws backup config` ends it as the
/// Python's text stream did: `\r\n` on Windows).
pub fn edit_ending(files: &[PathBuf], editor: Option<&str>, end: &str) -> Option<ExitStatus> {
    let argv = editor_argv(files, editor);
    {
        // A reader of the output that has gone does not stop the editor from opening.
        let mut out = std::io::stdout().lock();
        let line = term::paint(
            &format!("$ {}", process::shell_join(&argv)),
            "2",
            term::color_on_stdout(),
        );
        let _ = write!(out, "{line}{end}");
        let _ = out.flush();
    }
    let mut command = Command::new(&argv[0]);
    for name in crate::core::process::LEGACY_HAND_OFF_ENV {
        command.env_remove(name);
    }
    match command.args(&argv[1..]).status() {
        Ok(status) => Some(status),
        Err(error) => {
            eprintln!("ws: could not start {}: {error}", argv[0]);
            None
        }
    }
}

/// Show long text: through `less -R -F -X` at a terminal that has it, else printed.
pub fn pager(content: &str) {
    if term::interactive()
        && let Some(less) = process::which("less")
        && let Ok(mut child) = {
            let mut pager = Command::new(less);
            for name in crate::core::process::LEGACY_HAND_OFF_ENV {
                pager.env_remove(name);
            }
            pager.args(["-R", "-F", "-X"]).stdin(Stdio::piped()).spawn()
        }
    {
        if let Some(mut stdin) = child.stdin.take() {
            // The reader may leave before the end: that is not a failure.
            let _ = stdin.write_all(content.as_bytes());
        }
        let _ = child.wait();
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(content.as_bytes());
    let _ = out.flush();
}

#[cfg(test)]
mod keyed_tests {
    use super::*;

    #[test]
    fn only_two_lines_a_known_key_and_an_offered_row_are_an_answer() {
        let lines = vec!["0\tone".to_string(), "1\ttwo".to_string()];
        let keys = ["ctrl-r"];
        assert_eq!(
            chosen_keyed(&lines, &keys, "\n1\ttwo\n"),
            KeyedRow::Chosen(String::new(), 1)
        );
        assert_eq!(
            chosen_keyed(&lines, &keys, "ctrl-r\n0\tone\n"),
            KeyedRow::Chosen("ctrl-r".into(), 0)
        );
        for wrong in [
            "1\ttwo\n",
            "ctrl-x\n0\tone\n",
            "\n0\tone\n1\ttwo\n",
            "\n2\tthree\n",
            "\n0\tonE\n",
            "\n20260101-030405-000000-aaaaaaaaaaa1\tshown\n",
            "\nlatest\tshown\n",
        ] {
            assert!(
                matches!(chosen_keyed(&lines, &keys, wrong), KeyedRow::NotOffered(_)),
                "{wrong:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_number_of_a_row_that_was_offered_is_a_row() {
        assert_eq!(row_number("0", 3), Some(0));
        assert_eq!(row_number("2", 3), Some(2));
        for not in [
            "3",
            "",
            "-1",
            "+1",
            " 1",
            "1 ",
            "01",
            "1\n",
            "0x1",
            "1.0",
            "one",
            "9999999999",
            "\u{0661}",
            "1;rm -rf x",
            "../1",
            "mise -C / dot apply --yes",
        ] {
            assert_eq!(row_number(not, 3), None, "{not:?}");
        }
        assert_eq!(row_number("0", 0), None);
    }

    #[test]
    fn a_row_is_sent_without_anything_that_could_draw_or_be_taken_out() {
        assert_eq!(plain_row("a\tb\nc\rd"), "a b c d");
        // This program's own colours stay; they are what fzf takes out again.
        let painted = "\x1b[33mchange\x1b[0m title \x1b[2;1mdim\x1b[0m";
        assert_eq!(plain_row(painted), painted);
        assert_eq!(without_colour(painted), "change title dim");
        // Anything else that begins with an escape, or is a control character, is a space.
        for (text, sent) in [
            ("a\x1b]8;;http://x\x1b\\b", "a ]8;;http://x \\b"),
            ("a\x1b[2Kb", "a [2Kb"),
            ("a\x1b[31", "a [31"),
            ("ab\x08c", "ab c"),
            ("a\x07b\x0eb\u{9b}1m", "a b b 1m"),
        ] {
            assert_eq!(plain_row(text), sent, "{text:?}");
            assert_eq!(without_colour(&plain_row(text)), sent, "{text:?}");
        }
    }

    #[test]
    fn a_picker_answer_is_one_whole_row_that_was_sent_and_nothing_else() {
        let lines: Vec<String> = [
            "0\t\x1b[32mread  \x1b[0m Status  \x1b[2mevery file\x1b[0m  ",
            "1\tchange Record",
            "2\tchange Record",
        ]
        .iter()
        .map(|line| line.to_string())
        .collect();
        let row = |printed: &str| chosen_row(&lines, printed);
        // A legitimate row: fzf prints it without its colours; a stand-in may keep them.
        assert_eq!(row("0\tread   Status  every file  \n"), Row::Chosen(0));
        assert_eq!(row(&format!("{}\n", lines[0])), Row::Chosen(0));
        assert_eq!(row("2\tchange Record\r\n"), Row::Chosen(2));
        assert_eq!(row("1\tchange Record"), Row::Chosen(1));
        // Nothing printed: nothing chosen.
        assert_eq!(row(""), Row::Nothing);
        assert_eq!(row("\n"), Row::Nothing);
        // Anything but exactly one row is no answer, whatever else is in it.
        for not in [
            // the search typed, printed before the row (`--print-query`)
            "status\n1\tchange Record\n",
            "1\n0\tread   Status  every file  \n",
            // a printed search that is itself a whole row, before a row fzf altered
            "1\tchange Record\nchange Record\n",
            "1\tchange Record\nRecord\n",
            "1\tchange Record\n\n",
            // an empty first line (a key's name, with `--expect`), then the row
            "\n1\tchange Record\n",
            // two rows
            "1\tchange Record\n2\tchange Record\n",
            "1\tchange Record\n1\tchange Record\n",
            // lines after the row
            "1\tchange Record\nanything\n",
            "1\tchange Record\n\n\n",
            // a number alone, a number with other text, part of a row, a row changed
            "1\n",
            "1\tmise destroy\n",
            "1\tchange Record \n",
            "0\tread   Status\n",
            "change Record\n",
            "3\tchange Record\n",
            "01\tchange Record\n",
            "1\tchange Record\0",
        ] {
            assert!(
                matches!(row(not), Row::NotOffered(_)),
                "{not:?}: {:?}",
                row(not)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_preview_command_is_quoted_for_the_shell_that_reads_it() {
        let line = preview_line(&[
            "/opt/my ws/ws".to_string(),
            "_preview".to_string(),
            "/tmp/a b; rm -rf x $(y) 'q'".to_string(),
        ]);
        assert_eq!(
            line.as_deref(),
            Some("'/opt/my ws/ws' _preview '/tmp/a b; rm -rf x $(y) '\"'\"'q'\"'\"'' {1}")
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_preview_command_is_quoted_for_cmd_or_left_out() {
        let line = |dir: &str| {
            preview_line(&[
                r"C:\ws\ws.exe".to_string(),
                "_preview".to_string(),
                dir.to_string(),
            ])
        };
        assert_eq!(
            line(r"C:\Users\A&B (x)\Temp\ws-palette-1-0").as_deref(),
            Some(r#""C:\ws\ws.exe" "_preview" "C:\Users\A&B (x)\Temp\ws-palette-1-0" {1}"#)
        );
        assert_eq!(
            line(r"C:\tmp\").as_deref(),
            Some(r#""C:\ws\ws.exe" "_preview" "C:\tmp\\" {1}"#)
        );
        assert_eq!(line(r"C:\Users\100%\x"), None);
        assert_eq!(line("C:\\a\"b"), None);
    }

    #[test]
    fn an_editor_command_is_split_into_words() {
        assert_eq!(split_words("code --wait"), ["code", "--wait"]);
        assert_eq!(
            split_words("  'my editor'  -x \"a b\" "),
            ["my editor", "-x", "a b"]
        );
        assert_eq!(split_words(""), Vec::<String>::new());
        assert_eq!(split_words("''"), [""]);
        if !cfg!(windows) {
            assert_eq!(split_words(r"my\ editor"), ["my editor"]);
        }
    }

    #[test]
    fn the_editor_gets_its_own_way_of_showing_two_files() {
        let two = [PathBuf::from("/a"), PathBuf::from("/b c")];
        assert_eq!(
            editor_argv(&two, Some("hx")),
            ["hx", "--vsplit", "/a", "/b c"]
        );
        assert_eq!(
            editor_argv(&two, Some("/usr/bin/nvim -u NONE")),
            ["/usr/bin/nvim", "-u", "NONE", "-O", "/a", "/b c"]
        );
        assert_eq!(editor_argv(&two[..1], Some("vim")), ["vim", "/a"]);
        assert_eq!(
            editor_argv(&two[..1], Some("code")),
            ["code", "--wait", "/a"]
        );
        assert_eq!(
            editor_argv(&two, Some("zed")),
            ["zed", "--wait", "/a", "/b c"]
        );
        assert_eq!(editor_argv(&two, Some("nano")), ["nano", "/a", "/b c"]);
    }
}
