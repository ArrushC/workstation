//! Where things live. The same rules as the Python it replaces (`wslib/core.py`), so both
//! read and write one state directory while both exist.

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Result, bail};

fn env(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// The home directory, from the environment only. Never looked up through libc: a static
/// binary cannot resolve a directory (SSSD) account, and a wrong home is worse than an error.
pub fn home() -> Result<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    match env(name) {
        Some(home) => Ok(PathBuf::from(home)),
        None => bail!("{name} is not set, so ws cannot tell where the home directory is"),
    }
}

/// The home directory as the index records it: the text Python's `str(Path.home())` gives,
/// so both implementations name one home the same way. That is the path with repeated
/// separators, `.` components and a trailing separator removed (`/home/u/` is `/home/u`).
pub fn home_string() -> Result<String> {
    let normal: PathBuf = home()?.components().collect();
    // The index is JSON, which holds text. A home that is not valid UTF-8 cannot be written
    // there exactly, and writing something close to it would name a different directory.
    match normal.to_str() {
        Some(text) => Ok(text.to_string()),
        None => bail!(
            "the home directory's path is not valid UTF-8 ({}), so ws cannot record it in the baseline index",
            normal.display()
        ),
    }
}

/// This host's checkout: mise's global config directory.
pub fn repo() -> Result<PathBuf> {
    match env("WS_REPO") {
        Some(repo) => Ok(PathBuf::from(repo)),
        None => Ok(home()?.join(".config").join("mise")),
    }
}

/// Host state, never in the checkout: `~/.local/state/workstation`, or
/// `%LOCALAPPDATA%\workstation`.
pub fn state_dir() -> Result<PathBuf> {
    if let Some(dir) = env("WS_STATE_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let base = if cfg!(windows) {
        match env("LOCALAPPDATA") {
            Some(base) => PathBuf::from(base),
            None => home()?.join("AppData").join("Local"),
        }
    } else {
        match env("XDG_STATE_HOME") {
            Some(base) => PathBuf::from(base),
            None => home()?.join(".local").join("state"),
        }
    };
    Ok(base.join("workstation"))
}

/// Per-host settings for ws: `~/.config/workstation` on both OSes.
pub fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = env("WS_CONFIG_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let base = match env("XDG_CONFIG_HOME").filter(|_| !cfg!(windows)) {
        Some(base) => PathBuf::from(base),
        None => home()?.join(".config"),
    };
    Ok(base.join("workstation"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Environment variables are process-wide, so everything that sets them is one test.
    #[test]
    fn follows_the_python_rules() {
        let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        // SAFETY: this is the only test in this binary that touches the environment.
        unsafe {
            for name in [
                "WS_REPO",
                "WS_STATE_DIR",
                "WS_CONFIG_DIR",
                "XDG_STATE_HOME",
                "XDG_CONFIG_HOME",
                "LOCALAPPDATA",
            ] {
                std::env::remove_var(name);
            }
            std::env::set_var(home_var, "/h");
        }
        let h = PathBuf::from("/h");
        assert_eq!(home().unwrap(), h);
        assert_eq!(repo().unwrap(), h.join(".config").join("mise"));
        assert_eq!(config_dir().unwrap(), h.join(".config").join("workstation"));
        if cfg!(windows) {
            assert_eq!(
                state_dir().unwrap(),
                h.join("AppData").join("Local").join("workstation")
            );
        } else {
            assert_eq!(
                state_dir().unwrap(),
                h.join(".local").join("state").join("workstation")
            );
            unsafe {
                std::env::set_var("XDG_STATE_HOME", "/s");
                std::env::set_var("XDG_CONFIG_HOME", "/c");
            }
            assert_eq!(state_dir().unwrap(), PathBuf::from("/s/workstation"));
            assert_eq!(config_dir().unwrap(), PathBuf::from("/c/workstation"));
        }
        unsafe {
            std::env::set_var("WS_REPO", "/r");
            std::env::set_var("WS_STATE_DIR", "/st");
            std::env::set_var("WS_CONFIG_DIR", "/cf");
        }
        assert_eq!(repo().unwrap(), PathBuf::from("/r"));
        assert_eq!(state_dir().unwrap(), PathBuf::from("/st"));
        assert_eq!(config_dir().unwrap(), PathBuf::from("/cf"));
        // The home as the index records it: as Python's Path writes it.
        unsafe { std::env::set_var(home_var, "/h//.//sub/") };
        #[cfg(unix)]
        assert_eq!(home_string().unwrap(), "/h/sub");
        // A home that is not valid UTF-8 cannot be written to the index exactly: an error
        // that says so, never a path with characters replaced.
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            unsafe { std::env::set_var(home_var, std::ffi::OsStr::from_bytes(b"/h/caf\xe9")) };
            assert!(home().is_ok());
            assert!(
                home_string()
                    .unwrap_err()
                    .to_string()
                    .contains("not valid UTF-8")
            );
        }
        // An empty value is no value; no home is an error, never a guess.
        unsafe {
            std::env::set_var("WS_REPO", "");
            std::env::remove_var(home_var);
        }
        assert!(home().is_err());
        assert!(repo().is_err());
    }
}
