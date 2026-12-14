//! How records are shown: as the Python's `str` and `repr` show values, its line endings,
//! and its words for a failed file operation. What the commands print is the Python's, so
//! that a person, a script reading it, and the references see the same text.

use std::io::{self, Write};
use std::path::Path;

use crate::core::json::{self, Json};
use crate::workspace::args::python_repr;

/// The end of a line this program writes itself: the Python's text streams write `\r\n`
/// on Windows. (What a command printed, a log's bytes, is never changed.)
pub const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// `text` with each `\n` written as `NL`.
pub fn lines(text: &str) -> String {
    if cfg!(windows) {
        text.replace('\n', "\r\n")
    } else {
        text.to_string()
    }
}

/// `ws: <message>` on stderr, as the Python's `core.die` writes it; exit status `code`.
pub fn die(message: &str, code: u8) -> std::process::ExitCode {
    let mut err = io::stderr().lock();
    let _ = write!(err, "ws: {message}{NL}");
    let _ = err.flush();
    std::process::ExitCode::from(code)
}

/// `ws: <message>` on stderr, without ending anything.
pub fn warn(message: &str) {
    let mut err = io::stderr().lock();
    let _ = write!(err, "ws: {message}{NL}");
    let _ = err.flush();
}

/// A value as the Python's `str()` writes it.
pub fn python_str(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        other => python_value(other),
    }
}

/// A value as the Python's `repr()` writes it.
pub fn python_value(value: &Json) -> String {
    match value {
        Json::Null => "None".to_string(),
        Json::Bool(true) => "True".to_string(),
        Json::Bool(false) => "False".to_string(),
        Json::Number(raw) => json::python_number(raw).unwrap_or_else(|_| raw.clone()),
        Json::String(text) => python_repr(text),
        Json::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(python_value)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Json::Object(members) => format!(
            "{{{}}}",
            members
                .iter()
                .map(|(name, member)| format!("{}: {}", python_repr(name), python_value(member)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Whether the Python would take a value as true (`if value:`).
pub fn truthy(value: &Json) -> bool {
    match value {
        Json::Null | Json::Bool(false) => false,
        Json::Bool(true) => true,
        Json::Number(raw) => raw.parse::<f64>() != Ok(0.0),
        Json::String(text) => !text.is_empty(),
        Json::Array(items) => !items.is_empty(),
        Json::Object(members) => !members.is_empty(),
    }
}

/// A list of text, when the value is one.
pub fn texts(value: Option<&Json>) -> Option<Vec<String>> {
    match value? {
        Json::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect(),
        _ => None,
    }
}

/// A failed file operation as the Python's `OSError` reads: `[Errno N] <words>: '<file>'`.
/// On Windows the Python opens files through the C library, whose numbers these are.
pub fn os_error(error: &io::Error, file: &Path) -> String {
    let (number, words) = errno(error);
    format!(
        "[Errno {number}] {words}: {}",
        python_repr(&file.to_string_lossy())
    )
}

/// A failure as the Python's `OSError` reads without a file: `[Errno N] <words>`.
pub fn errno_words(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(_) => {
            let (number, words) = errno(error);
            format!("[Errno {number}] {words}")
        }
        None => error.to_string(),
    }
}

fn errno(error: &io::Error) -> (i32, String) {
    #[cfg(windows)]
    {
        // The C library's numbers for what Windows says (`_dosmaperr`).
        match error.raw_os_error() {
            Some(2) | Some(3) => return (2, "No such file or directory".to_string()),
            Some(5) | Some(32) => return (13, "Permission denied".to_string()),
            _ => {}
        }
    }
    let number = error.raw_os_error().unwrap_or(0);
    let text = error.to_string();
    let words = match text.find(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    };
    (number, words)
}

/// The error the Python's `open()` gives for a directory: it opens the path and then
/// refuses a directory (`EISDIR`); on Windows the system refuses it first (`EACCES`).
pub fn is_a_directory(file: &Path) -> String {
    if cfg!(windows) {
        format!(
            "[Errno 13] Permission denied: {}",
            python_repr(&file.to_string_lossy())
        )
    } else {
        format!(
            "[Errno 21] Is a directory: {}",
            python_repr(&file.to_string_lossy())
        )
    }
}

/// A file opened for reading as the Python's `open()` opens it: a directory is refused.
pub fn open(file: &Path) -> Result<std::fs::File, String> {
    match std::fs::File::open(file) {
        Ok(opened) => match opened.metadata() {
            Ok(meta) if meta.is_dir() => Err(is_a_directory(file)),
            _ => Ok(opened),
        },
        Err(error) => Err(os_error(&error, file)),
    }
}

/// Lines as the Python's text mode reads them (`newline=None`): `\n`, `\r\n` and `\r` each
/// end a line and are given back as `\n`; nothing else ends one. Bytes, not yet decoded.
pub struct Lines<R> {
    from: R,
}

impl<R: io::BufRead> Lines<R> {
    pub fn new(from: R) -> Self {
        Lines { from }
    }
}

impl<R: io::BufRead> Iterator for Lines<R> {
    type Item = io::Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut line = Vec::new();
        loop {
            let buffer = match self.from.fill_buf() {
                Ok(buffer) => buffer,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Some(Err(error)),
            };
            if buffer.is_empty() {
                if line.last() == Some(&b'\r') {
                    *line.last_mut().unwrap() = b'\n';
                }
                return (!line.is_empty()).then_some(Ok(line));
            }
            if line.last() == Some(&b'\r') {
                // A `\r` ended the last buffer: a `\n` here belongs to it.
                if buffer[0] == b'\n' {
                    self.from.consume(1);
                }
                *line.last_mut().unwrap() = b'\n';
                return Some(Ok(line));
            }
            match buffer.iter().position(|b| *b == b'\n' || *b == b'\r') {
                Some(at) => {
                    let end = buffer[at];
                    line.extend_from_slice(&buffer[..at]);
                    if end == b'\n' {
                        line.push(b'\n');
                        self.from.consume(at + 1);
                        return Some(Ok(line));
                    }
                    // `\r`: a `\n` may follow, here or in the next buffer.
                    if at + 1 < buffer.len() {
                        let both = buffer[at + 1] == b'\n';
                        line.push(b'\n');
                        self.from.consume(at + 1 + usize::from(both));
                        return Some(Ok(line));
                    }
                    line.push(b'\r');
                    self.from.consume(at + 1);
                }
                None => {
                    let all = buffer.len();
                    line.extend_from_slice(buffer);
                    self.from.consume(all);
                }
            }
        }
    }
}

/// What Python's `str.rstrip()` strips: its white space.
pub fn rstrip(text: &str) -> &str {
    text.trim_end_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_as_the_python_writes_them() {
        let value =
            json::read("[null, true, false, 3, -0, 1.50, \"it's\", [1, \"a\"], {\"k\": [\"v\"]}]")
                .unwrap();
        assert_eq!(
            python_value(&value),
            "[None, True, False, 3, 0, 1.5, \"it's\", [1, 'a'], {'k': ['v']}]"
        );
        assert_eq!(python_str(&Json::text("x y")), "x y");
        assert!(!truthy(&Json::text("")));
        assert!(truthy(&Json::int(127)));
        assert!(!truthy(&Json::Number("0.0".into())));
    }

    #[test]
    fn lines_end_as_the_pythons_text_mode_ends_them() {
        let read = |bytes: &[u8], capacity: usize| -> Vec<Vec<u8>> {
            let reader = io::BufReader::with_capacity(capacity, bytes);
            Lines::new(reader).map(Result::unwrap).collect()
        };
        let text = b"one\r\ntwo\rthree\n\nfive\x0bstill\x0cfive\nno end";
        let want: Vec<&[u8]> = vec![
            b"one\n",
            b"two\n",
            b"three\n",
            b"\n",
            b"five\x0bstill\x0cfive\n",
            b"no end",
        ];
        for capacity in [1, 2, 3, 4, 7, 64] {
            assert_eq!(read(text, capacity), want, "capacity {capacity}");
        }
        assert_eq!(read(b"a\r", 1), vec![b"a\n".to_vec()]);
        assert_eq!(read(b"a\r\r\n", 1), vec![b"a\n".to_vec(), b"\n".to_vec()]);
        assert!(read(b"", 8).is_empty());
    }
}
