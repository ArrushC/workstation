//! Python's `textwrap.wrap(text, width)` with its defaults, which is how the cheatsheet's
//! descriptions are folded. The cheatsheet must come out the same from both programs while
//! both exist, so this follows `textwrap.py` step for step: tabs expanded, each ASCII
//! whitespace character made a space, the text cut into chunks (runs of whitespace, words,
//! and the parts of a hyphenated word), and the chunks packed into lines no wider than
//! `width`, a word longer than a line being broken.
//!
//! Lengths are counted in characters, as Python counts them.
//!
//! One limit, stated: which characters are letters, digits and word characters is asked of
//! Rust's Unicode tables, and Python's `re` asks its own. They agree on ASCII, which is
//! all the catalogue may hold (a test keeps it so), and on the letters of ordinary text;
//! they differ on a few classes outside it (a numeric that is not a decimal digit, such as
//! a superscript or a fraction, is a letter to Python here; a combining mark that Unicode
//! calls alphabetic is a word character here and not to Python). A description with such
//! a character next to a hyphen can be folded at a different place.

/// The whitespace `textwrap` knows: `'\t\n\x0b\x0c\r '`. Nothing else separates words.
fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | ' ')
}

/// `\w` in Python's `re`: a letter or digit of any script, or `_`.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `[^\d\W]`: a word character that is not a digit.
fn is_letter(c: char) -> bool {
    is_word(c) && !c.is_numeric()
}

/// `[\w!"'&.,?]`: what may stand before a dash for it to be a break.
fn is_word_punct(c: char) -> bool {
    is_word(c) || matches!(c, '!' | '"' | '\'' | '&' | '.' | ',' | '?')
}

/// `str.expandtabs()`: a tab becomes spaces up to the next multiple of eight columns; the
/// column starts again after a line break.
fn expand_tabs(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let add = 8 - column % 8;
                out.extend(std::iter::repeat_n(' ', add));
                column += add;
            }
            '\n' | '\r' => {
                out.push(c);
                column = 0;
            }
            other => {
                out.push(other);
                column += 1;
            }
        }
    }
    out
}

/// `TextWrapper._split`: the text cut where `wordsep_re` matches. The expression is
///
/// ```text
/// ( whitespace+
/// | (?<=[\w!"'&.,?]) -{2,} (?=\w)                         an em-dash between words
/// | nonspace+? (?: -(?: (?<=letter{2}-) | (?<=letter-letter-) ) (?= letter -? letter)
///              | (?= whitespace | end )
///              | (?<=[\w!"'&.,?]) (?= -{2,}\w ) ) )
/// ```
///
/// and its alternatives are tried in that order at each position, the word lazily.
fn split(text: &[char]) -> Vec<String> {
    let n = text.len();
    let run_of = |from: usize, what: fn(char) -> bool| -> usize {
        (from..n).take_while(|&i| what(text[i])).count()
    };
    let dashes_then_word = |from: usize| -> Option<usize> {
        let dashes = run_of(from, |c| c == '-');
        (dashes >= 2 && from + dashes < n && is_word(text[from + dashes])).then_some(dashes)
    };
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < n {
        if is_space(text[i]) {
            let len = run_of(i, is_space);
            chunks.push(text[i..i + len].iter().collect());
            i += len;
            continue;
        }
        if text[i] == '-'
            && i > 0
            && is_word_punct(text[i - 1])
            && let Some(dashes) = dashes_then_word(i)
        {
            chunks.push(text[i..i + dashes].iter().collect());
            i += dashes;
            continue;
        }
        // A word: the shortest run of non-space characters after which one of the three
        // endings holds.
        let mut end = i + 1;
        loop {
            // A hyphen that ends a part of a hyphenated word (the hyphen is taken with it).
            if end < n && text[end] == '-' {
                let after = end + 1;
                let behind =
                    (after >= 3 && is_letter(text[after - 3]) && is_letter(text[after - 2]))
                        || (after >= 4
                            && is_letter(text[after - 4])
                            && text[after - 3] == '-'
                            && is_letter(text[after - 2]));
                let ahead = after < n
                    && is_letter(text[after])
                    && ((after + 1 < n && is_letter(text[after + 1]))
                        || (after + 2 < n && text[after + 1] == '-' && is_letter(text[after + 2])));
                if behind && ahead {
                    end = after;
                    break;
                }
            }
            if end == n || is_space(text[end]) {
                break;
            }
            if is_word_punct(text[end - 1]) && dashes_then_word(end).is_some() {
                break;
            }
            end += 1;
        }
        chunks.push(text[i..end].iter().collect());
        i = end;
    }
    chunks
}

fn width_of(text: &str) -> usize {
    text.chars().count()
}

/// Whitespace as Python's `str.strip()` and `str.isspace()` see it: Unicode's, and the four
/// separators U+001C to U+001F, which Unicode does not count.
pub fn is_python_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn is_blank(text: &str) -> bool {
    text.chars().all(is_python_space)
}

/// `textwrap.wrap(text, width)`: the lines, none wider than `width`, none starting or
/// ending with whitespace. No lines at all for a text that is empty or all whitespace.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut expanded = expand_tabs(text);
    for c in &mut expanded {
        if is_space(*c) {
            *c = ' ';
        }
    }
    let mut chunks = split(&expanded);
    chunks.reverse();
    let mut lines: Vec<String> = Vec::new();
    while !chunks.is_empty() {
        let mut line: Vec<String> = Vec::new();
        let mut length = 0;
        // Whitespace at the start of a line is dropped, except on the very first.
        if chunks.last().is_some_and(|chunk| is_blank(chunk)) && !lines.is_empty() {
            chunks.pop();
        }
        while let Some(chunk) = chunks.last() {
            let len = width_of(chunk);
            if length + len > width {
                break;
            }
            length += len;
            line.push(chunks.pop().unwrap_or_default());
        }
        // A chunk too long for any line: as much of it as fits in what is left of this
        // one, cut after a hyphen where it has one; with nothing left, it starts the next
        // line (or, on a line of its own that cannot hold it, goes whole).
        if chunks.last().is_some_and(|chunk| width_of(chunk) > width) {
            let space_left = if width < 1 { 1 } else { width - length };
            if space_left > 0 {
                let chunk: Vec<char> = chunks.pop().unwrap_or_default().chars().collect();
                let mut end = space_left;
                if chunk.len() > space_left {
                    let hyphen = chunk[..space_left].iter().rposition(|c| *c == '-');
                    if let Some(hyphen) = hyphen
                        && hyphen > 0
                        && chunk[..hyphen].iter().any(|c| *c != '-')
                    {
                        end = hyphen + 1;
                    }
                }
                let end = end.min(chunk.len());
                line.push(chunk[..end].iter().collect());
                chunks.push(chunk[end..].iter().collect());
            } else if line.is_empty() {
                line.push(chunks.pop().unwrap_or_default());
            }
        }
        if line.last().is_some_and(|chunk| is_blank(chunk)) {
            line.pop();
        }
        if !line.is_empty() {
            lines.push(line.concat());
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each expectation below was produced by Python 3.14's `textwrap.wrap(text, width)`.
    #[test]
    fn folds_as_python_does() {
        assert_eq!(wrap("", 52), Vec::<String>::new());
        assert_eq!(wrap("   ", 52), Vec::<String>::new());
        assert_eq!(wrap("one", 52), ["one"]);
        assert_eq!(
            wrap("the quick brown fox jumps over the lazy dog", 10),
            ["the quick", "brown fox", "jumps over", "the lazy", "dog"]
        );
        assert_eq!(
            wrap(
                "a well-known long-running re-run of non-interactive tools",
                12
            ),
            [
                "a well-known",
                "long-running",
                "re-run of",
                "non-",
                "interactive",
                "tools"
            ]
        );
        assert_eq!(
            wrap("supercalifragilisticexpialidocious", 10),
            ["supercalif", "ragilistic", "expialidoc", "ious"]
        );
        assert_eq!(
            wrap("tab\tand\nnewline  two   spaces", 9),
            ["tab", "and", "newline", "two", "spaces"]
        );
        assert_eq!(
            wrap("x--y dash -- alone a---b", 6),
            ["x--y", "dash", "--", "alone", "a---b"]
        );
        assert_eq!(
            wrap("mise run health --report (`ws health`); ~/.config/mise", 20),
            [
                "mise run health",
                "--report (`ws",
                "health`);",
                "~/.config/mise"
            ]
        );
        assert_eq!(
            wrap("  leading and trailing  ", 8),
            ["leading", "and", "trailing"]
        );
        assert_eq!(
            wrap("ab-cd-ef-gh-ij-kl", 5),
            ["ab-", "cd-", "ef-", "gh-", "ij-kl"]
        );
        assert_eq!(wrap("--flag-name=value", 6), ["--flag", "-name=", "value"]);
    }
}
