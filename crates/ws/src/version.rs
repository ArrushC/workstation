//! What this build is: its version, whether a release workflow built it, and from which commit.

/// `0.1.0`, or `0.1.0-dev` for any build the release workflow did not make.
pub fn current() -> String {
    format!("{}{}", env!("CARGO_PKG_VERSION"), env!("WS_VERSION_SUFFIX"))
}

pub fn is_dev() -> bool {
    !env!("WS_VERSION_SUFFIX").is_empty()
}

pub fn commit() -> &'static str {
    env!("WS_COMMIT")
}

/// The line `ws --version` prints.
pub fn line() -> String {
    format!("ws {} ({})", current(), commit())
}
