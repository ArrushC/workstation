//! The terminal: whether to colour, and warnings.

use std::io::IsTerminal;

fn env_is(name: &str, value: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == value)
}

/// Colour on standard error: never with `NO_COLOR`, always with `WS_COLOR=1`, else when it is
/// a terminal.
pub fn color_on_stderr() -> bool {
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    env_is("WS_COLOR", "1") || std::io::stderr().is_terminal()
}

/// `ws: <message>` on standard error, red when colour is on: something was stopped.
pub fn fail(message: &str) {
    if color_on_stderr() {
        eprintln!("\x1b[31mws: {message}\x1b[0m");
    } else {
        eprintln!("ws: {message}");
    }
}

/// `ws: <message>` on standard error, yellow when colour is on.
pub fn warn(message: &str) {
    if color_on_stderr() {
        eprintln!("\x1b[33mws: {message}\x1b[0m");
    } else {
        eprintln!("ws: {message}");
    }
}
