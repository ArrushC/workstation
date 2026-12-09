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
/// `<n><TAB><text>` and only its number is read back, so what comes back is one of the rows
/// offered in this call or it is nothing: no text a picker printed is ever looked up, let
/// alone run. A tab or a line break in a row's text is shown as a space.
pub fn fzf_row(rows: &[String], how: &Fzf) -> Row {
    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(n, text)| format!("{n}\t{}", text.replace(['\t', '\n', '\r'], " ")))
        .collect();
    match fzf(&lines, how) {
        None => Row::Nothing,
        Some(pick) => match row_number(&pick.id, rows.len()) {
            Some(n) => Row::Chosen(n),
            None => Row::NotOffered(pick.id),
        },
    }
}

/// Run fzf over `id<TAB>display` lines. Only the id comes back, so nothing the picker shows
/// is ever executed. `None` when cancelled (Esc, Ctrl-C), nothing matched, or fzf is missing.
pub fn fzf(lines: &[String], how: &Fzf) -> Option<Pick> {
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
    if !how.preview.is_empty() {
        run.args([
            "--preview",
            &format!("{} {{1}}", process::shell_join(how.preview)),
        ])
        .args(["--preview-window", how.preview_window]);
    }
    if !how.expect.is_empty() {
        run.args(["--expect", &how.expect.join(",")]);
    }
    if !how.query.is_empty() {
        run.args(["--query", how.query]);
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
    let text = String::from_utf8_lossy(&out.stdout);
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
    let argv = editor_argv(files, editor);
    println!(
        "{}",
        term::paint(
            &format!("$ {}", process::shell_join(&argv)),
            "2",
            term::color_on_stdout()
        )
    );
    let _ = std::io::stdout().flush();
    match Command::new(&argv[0]).args(&argv[1..]).status() {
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
        && let Ok(mut child) = Command::new(less)
            .args(["-R", "-F", "-X"])
            .stdin(Stdio::piped())
            .spawn()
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
