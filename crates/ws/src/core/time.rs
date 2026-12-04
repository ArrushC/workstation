//! Timestamps, in the two forms the state on disk uses.

/// `20261204-170500`, local time: the start of a backup set's name (and of a kept damaged
/// index). Local, as the Python wrote it: the names are read by people and sorted as text.
pub fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// `2026-12-04T17:05:00+00:00`: when a baseline was recorded, UTC to the second.
pub fn now_iso() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        let s = stamp();
        assert_eq!(s.len(), 15);
        assert_eq!(s.as_bytes()[8], b'-');
        assert!(
            s.bytes()
                .enumerate()
                .all(|(i, b)| i == 8 || b.is_ascii_digit())
        );
        let iso = now_iso();
        assert_eq!(iso.len(), 25);
        assert!(iso.ends_with("+00:00") && iso.as_bytes()[10] == b'T');
    }
}
