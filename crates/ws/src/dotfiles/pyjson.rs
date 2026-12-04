//! Would Python's `json.loads` accept this text?
//!
//! The store replaces an index it finds damaged. "Damaged" has to mean what it meant to the
//! Python that also writes that index: text Python itself could not read. Python accepts a
//! little more than this program can hold in memory: a lone surrogate escape (how it writes
//! a file name that is not UTF-8), `NaN` and `Infinity`, and numbers of any size. An index
//! with one of those is valid and somebody's live data: it must be left alone, never set
//! aside as damaged. This checks syntax exactly as CPython's scanner does, and nothing else.

/// True when `text` is one JSON value as CPython's `json.loads` (strict mode) parses it.
pub fn python_accepts(text: &str) -> bool {
    let mut scan = Scan {
        bytes: text.as_bytes(),
        at: 0,
    };
    scan.space();
    scan.value(0) && {
        scan.space();
        scan.at == scan.bytes.len()
    }
}

struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
}

/// Far deeper than any index; Python's own limit is its recursion limit.
const MAX_DEPTH: usize = 500;

impl Scan<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &str) -> bool {
        let found = self.bytes[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    fn value(&mut self, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string(),
            Some(b't') => self.word("true"),
            Some(b'f') => self.word("false"),
            Some(b'n') => self.word("null"),
            Some(b'N') => self.word("NaN"),
            Some(b'I') => self.word("Infinity"),
            Some(b'-') if self.bytes[self.at..].starts_with(b"-Infinity") => self.word("-Infinity"),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => false,
        }
    }

    fn object(&mut self, depth: usize) -> bool {
        self.at += 1;
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return true;
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') || !self.string() {
                return false;
            }
            self.space();
            if self.peek() != Some(b':') {
                return false;
            }
            self.at += 1;
            self.space();
            if !self.value(depth + 1) {
                return false;
            }
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn array(&mut self, depth: usize) -> bool {
        self.at += 1;
        self.space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return true;
        }
        loop {
            self.space();
            if !self.value(depth + 1) {
                return false;
            }
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    /// Any `\uXXXX` is accepted, paired or not: that is the difference that matters.
    fn string(&mut self) -> bool {
        self.at += 1;
        loop {
            match self.peek() {
                None => return false,
                Some(b'"') => {
                    self.at += 1;
                    return true;
                }
                Some(b'\\') => {
                    self.at += 1;
                    match self.peek() {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                            self.at += 1
                        }
                        Some(b'u') => {
                            let hex = self.bytes.get(self.at + 1..self.at + 5);
                            if !hex.is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) {
                                return false;
                            }
                            self.at += 5;
                        }
                        _ => return false,
                    }
                }
                Some(control) if control < 0x20 => return false,
                Some(_) => self.at += 1,
            }
        }
    }

    /// `-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?`, of any length.
    fn number(&mut self) -> bool {
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return false,
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return false;
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return false;
            }
            self.digits();
        }
        true
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::python_accepts;

    #[test]
    fn accepts_what_python_accepts() {
        for text in [
            "{}",
            " [ ] ",
            r#"{"a": [1, -2.5e+10, 0, 1E400, 18446744073709551616], "b": {"c": null}}"#,
            r#"{"k": NaN, "i": Infinity, "n": -Infinity}"#,
            r#"{"caf\udce9": "lone surrogate, as Python writes a non-UTF-8 name"}"#,
            r#""😀 \/ \b\f\n\r\t \u0000""#,
            "true",
            "\t\r\n 7 \n",
        ] {
            assert!(python_accepts(text), "{text}");
        }
    }

    #[test]
    fn refuses_what_python_refuses() {
        for text in [
            "",
            "{",
            r#"{"version": 1, "files": {"old": "#,
            r#"{"a": 1,}"#,
            "[1 2]",
            "{'a': 1}",
            "{\"a\": 01}",
            "{\"a\": 1.}",
            "{\"a\": .5}",
            "{\"a\": +1}",
            "{\"a\": 1e}",
            r#""\x41""#,
            r#""\u12g4""#,
            "\"raw\ttab\"",
            "nan",
            "{} {}",
            "{\"a\": tru}",
        ] {
            assert!(!python_accepts(text), "{text}");
        }
    }
}
