//! The terminal: whether to colour, and warnings.

use std::io::{IsTerminal, Write};

/// One line on standard error. A message that cannot be written (a full disk, a closed pipe)
/// is dropped: it must never change what the program then does or how it exits.
fn line(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

fn env_is(name: &str, value: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == value)
}

/// Colour: never with `NO_COLOR`, always with `WS_COLOR=1`, else when the stream is a terminal.
fn color_on(is_terminal: bool) -> bool {
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    env_is("WS_COLOR", "1") || is_terminal
}

pub fn color_on_stderr() -> bool {
    color_on(std::io::stderr().is_terminal())
}

pub fn color_on_stdout() -> bool {
    color_on(std::io::stdout().is_terminal())
}

/// Whether a person can be asked: standard input and output are both a terminal, and
/// `WS_NONINTERACTIVE` is not `1`.
pub fn interactive() -> bool {
    if env_is("WS_NONINTERACTIVE", "1") {
        return false;
    }
    // Debug builds only (the tests' builds): answer a prompt through a pipe. A released
    // binary asks only at a real terminal.
    #[cfg(debug_assertions)]
    if env_is("WS_DEBUG_TTY", "1") {
        return true;
    }
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// `text` in an SGR style (`33` yellow, `31` red, …) when `on`.
pub fn paint(text: &str, style: &str, on: bool) -> String {
    if on {
        format!("\x1b[{style}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// `ws: <message>` on standard error, red when colour is on: something was stopped.
pub fn fail(message: &str) {
    if color_on_stderr() {
        line(&format!("\x1b[31mws: {message}\x1b[0m"));
    } else {
        line(&format!("ws: {message}"));
    }
}

/// `ws: <message>` on standard error, yellow when colour is on.
pub fn warn(message: &str) {
    if color_on_stderr() {
        line(&format!("\x1b[33mws: {message}\x1b[0m"));
    } else {
        line(&format!("ws: {message}"));
    }
}
