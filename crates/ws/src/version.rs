//! What this build is: its version, whether a release workflow built it, and from which
//! commit; and what version the checkout it is asked to work on pins.

use std::path::Path;

/// The tool's name in `config.toml`'s `[tools]`.
pub const TOOL: &str = "github:ArrushC/workstation";

/// `0.1.0`, or `0.1.0-dev` for any build the release workflow did not make.
pub fn current() -> String {
    format!("{}{}", env!("CARGO_PKG_VERSION"), env!("WS_VERSION_SUFFIX"))
}

/// A development build: never pinned, never refuses a checkout. `WS_ASSUME_RELEASE=1` makes
/// one behave as a release, for tests of what a released binary does.
pub fn is_dev() -> bool {
    !env!("WS_VERSION_SUFFIX").is_empty()
        && std::env::var_os("WS_ASSUME_RELEASE").is_none_or(|v| v != "1")
}

pub fn commit() -> &'static str {
    env!("WS_COMMIT")
}

/// The line `ws --version` prints.
pub fn line() -> String {
    format!("ws {} ({})", current(), commit())
}

/// The version of this program that `repo`'s config.toml pins, if it pins one: what mise
/// itself would read there, however the entry is spelt (`check-repo` holds the tree to the
/// one spelling the scripts read; the guards must not depend on it).
pub fn pinned(repo: &Path) -> Option<String> {
    let config = std::fs::read_to_string(repo.join("config.toml")).ok()?;
    let Ok(table) = config.trim_start_matches('\u{feff}').parse::<toml::Table>() else {
        // A config mise could not read either. The guards must not go quiet because of
        // that: the line the pin script writes is still looked for, as text.
        let start = format!("\"{TOOL}\" = {{ version = \"");
        return config.lines().find_map(|line| {
            let rest = line.strip_prefix(&start)?;
            Some(rest[..rest.find('"')?].to_string())
        });
    };
    match table.get("tools")?.as_table()?.get(TOOL)? {
        toml::Value::String(version) => Some(version.clone()),
        entry => Some(entry.get("version")?.as_str()?.to_string()),
    }
}

/// Why this binary must not work on a checkout that pins `pinned`, or `None` when it may.
/// Only an older release refuses: a development build is the developer's own choice, and a
/// newer binary reads everything an older checkout holds.
pub fn refusal(current: &str, is_dev: bool, pinned: Option<&str>) -> Option<String> {
    let pinned = pinned?;
    if is_dev {
        return None;
    }
    let (mine, theirs) = (numbers(current)?, numbers(pinned)?);
    (mine < theirs).then(|| {
        format!("ws {current} is older than this checkout's pin {pinned}: run mise -C ~ run update")
    })
}

/// `1.2.3` (a `-dev` suffix ignored) as numbers that order correctly.
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut fields = version
        .split('-')
        .next()?
        .split('.')
        .map(|f| f.parse::<u64>().ok());
    let triple = (fields.next()??, fields.next()??, fields.next()??);
    fields.next().is_none().then_some(triple)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_older_release_refuses() {
        assert!(
            refusal("0.1.0", false, Some("0.2.0"))
                .unwrap()
                .contains("mise -C ~ run update")
        );
        assert!(refusal("0.9.0", false, Some("0.10.0")).is_some()); // numeric, not text, order
        assert_eq!(refusal("0.2.0", false, Some("0.2.0")), None);
        assert_eq!(refusal("0.3.0", false, Some("0.2.0")), None);
        assert_eq!(refusal("0.1.0", false, None), None); // nothing pinned
        assert_eq!(refusal("0.1.0-dev", true, Some("9.9.9")), None);
        assert_eq!(refusal("0.1.0", false, Some("not a version")), None);
    }

    #[test]
    fn reads_the_pin_as_the_pin_script_writes_it() {
        let dir = std::env::temp_dir().join(format!("ws-pin-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(pinned(&dir), None);
        std::fs::write(dir.join("config.toml"), "[tools]\njq = \"1.8.2\"\n").unwrap();
        assert_eq!(pinned(&dir), None);
        std::fs::write(
            dir.join("config.toml"),
            "[tools]\n\"github:ArrushC/workstation\" = { version = \"0.4.2\", version_prefix = \"ws-v\", platforms = {} }\n",
        )
        .unwrap();
        assert_eq!(pinned(&dir).as_deref(), Some("0.4.2"));
        // However it is spelt, as long as mise would read it: the guards must see it.
        for spelling in [
            "[tools]\n  \"github:ArrushC/workstation\"={version='9.9.9'}\n",
            "[tools]\n'github:ArrushC/workstation' = { min_version = \"0.1.0\", version = \"9.9.9\" }\n",
            "[tools.\"github:ArrushC/workstation\"]\nversion = \"9.9.9\"\n",
            "[tools]\n\"github:ArrushC/workstation\" = \"9.9.9\"\n",
            "\u{feff}[tools]\r\n\"github:ArrushC/workstation\" = { version = \"9.9.9\" }\r\n",
            "note = \'\'\'\n\"github:ArrushC/workstation\" = { version = \"0.0.1\" }\n\'\'\'\n[tools]\n'github:ArrushC/workstation' = { version = \"9.9.9\" }\n",
        ] {
            std::fs::write(dir.join("config.toml"), spelling).unwrap();
            assert_eq!(pinned(&dir).as_deref(), Some("9.9.9"), "{spelling}");
        }
        // A pin in a comment is no pin; a config mise could not read pins nothing.
        std::fs::write(
            dir.join("config.toml"),
            "[tools]\n# \"github:ArrushC/workstation\" = { version = \"9.9.9\" }\n",
        )
        .unwrap();
        assert_eq!(pinned(&dir), None);
        std::fs::write(dir.join("config.toml"), "[tools\n").unwrap();
        assert_eq!(pinned(&dir), None);
        // But a broken config with the pin line in it still shows the pin to the guards.
        std::fs::write(
            dir.join("config.toml"),
            "[tools\n\"github:ArrushC/workstation\" = { version = \"9.9.9\", version_prefix = \"ws-v\" }\n",
        )
        .unwrap();
        assert_eq!(pinned(&dir).as_deref(), Some("9.9.9"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
