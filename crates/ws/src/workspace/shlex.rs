//! A command line split into words as the Python's `shlex.split(text, posix=True)` splits
//! one: whitespace separates, single quotes keep everything, double quotes keep everything
//! but a backslash before `"` or `\`, and outside quotes a backslash keeps the next
//! character. A quote that is never closed, or a backslash with nothing after it, is an
//! error (the Python raises `ValueError`).
//!
//! Used to show a startup command of `projects.toml` in a preview. Nothing here runs one.

/// The words of `text`, or what is wrong with it (the Python's own two messages).
pub fn split(text: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    // Whether the word under way exists even if empty (it had a quote in it).
    let mut started = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            // shlex's own whitespace: space, tab, carriage return, newline.
            ' ' | '\t' | '\r' | '\n' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(inner) => word.push(inner),
                        None => return Err("No closing quotation"),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(escaped @ ('"' | '\\')) => word.push(escaped),
                            Some(other) => {
                                word.push('\\');
                                word.push(other);
                            }
                            None => return Err("No escaped character"),
                        },
                        Some(inner) => word.push(inner),
                        None => return Err("No closing quotation"),
                    }
                }
            }
            '\\' => {
                started = true;
                match chars.next() {
                    Some(escaped) => word.push(escaped),
                    None => return Err("No escaped character"),
                }
            }
            other => {
                started = true;
                word.push(other);
            }
        }
    }
    if started {
        words.push(word);
    }
    Ok(words)
}
