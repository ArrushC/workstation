//! What a child process cannot do for the shell that started it, asked of that shell.
//!
//! Each shell's `ws` function gives the program a file (`WS_OUT`) and reads it back,
//! line by line, when the program ends: `cd<TAB><directory>` changes the shell's
//! directory, `insert<TAB><text>` puts text on its prompt for the person to run.
//!
//! The wrappers read by line, so a value with a line break in it would be read as a
//! second line, and so as a second request: a directory named `x<newline>insert<TAB>…`
//! would put text on the prompt. Nothing with a control character in it is ever written
//! here (the callers refuse it before, with their own words; this is the last door).

use std::io::Write;

/// Whether text holds a character that draws, moves or ends a line.
pub fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// Whether the shell gave this program a file to hand things back in.
pub fn there() -> bool {
    std::env::var_os("WS_OUT").is_some_and(|out| !out.is_empty())
}

/// Ask the calling shell's `ws` function for `kind` (`cd` or `insert`) with `value`.
/// `Ok(false)` when there is no file to ask in: the caller then says what to do instead.
pub fn hand_back(kind: &str, value: &str) -> std::io::Result<bool> {
    let Some(out) = std::env::var_os("WS_OUT").filter(|out| !out.is_empty()) else {
        return Ok(false);
    };
    if has_control(value) || has_control(kind) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "it holds a control character, which the shell would read as another request",
        ));
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)?;
    file.write_all(format!("{kind}\t{value}\n").as_bytes())?;
    Ok(true)
}
