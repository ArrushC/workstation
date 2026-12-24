//! JSON as the files the Python reads and writes need it: the workspace registry and the
//! records of runs and benchmarks.
//!
//! **Read strictly.** The registry is rewritten whole by whoever opens a workspace, so
//! whatever a reader drops or changes is lost for good; a record is read to start a
//! command again. This reader keeps everything or refuses: an object's members in their
//! order, a number as the text it was written with, and it refuses what a lenient reader
//! would quietly resolve: a name written twice in one object, a lone surrogate (text that
//! is not Unicode), `NaN` and `Infinity`, a byte order mark, anything after the value.
//!
//! **Written as the Python writes it** (`json.dumps(doc, indent=N)`), byte for byte,
//! because the Python goes on reading and writing the same files: `indent` spaces a level
//! (1 for the registry, 2 for a record), `": "` after a name, ASCII only (everything
//! outside space to `~` as `\uXXXX`, lower-case, pairs beyond the BMP), `{}` and `[]` for
//! empty ones; or on one line with `", "` and `": "` (`json.dumps(doc)`).
//!
//! **Numbers** in members this program does not know keep their value exactly. The
//! Python reads a number and writes it back in its own spelling (`2.50` as `2.5`, `1e3`
//! as `1000.0`, `1E-7` as `1e-07`); that spelling is used wherever it says the same
//! number. A number with more digits than a float holds would be rounded by the Python:
//! it is written back as it was read instead. One a float cannot hold at all (`1e400`,
//! which the Python turns into `Infinity`) is refused when the file is read.
//!
//! **A person's own file** (Claude's settings) is read by the same reader and written in
//! another way: `read_private` says where a text is wrong and nothing of what is in it, and
//! `write_kept` leaves text as UTF-8 and each number as it was written.

/// A JSON value, with nothing dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// As written in the file.
    Number(String),
    String(String),
    Array(Vec<Json>),
    /// Members in the file's order; no name twice.
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }
}

/// Where a text is not what `read` accepts, and why, in fixed words: nothing of the text itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    /// Both from 1; the column in characters.
    pub line: usize,
    pub column: usize,
    pub what: &'static str,
}

impl Fault {
    /// Right behind this part of the text, from its beginning.
    pub fn after(before: &str, what: &'static str) -> Fault {
        let line = before.rfind('\n').map_or(0, |end| end + 1);
        Fault {
            line: before.matches('\n').count() + 1,
            column: before[line..].chars().count() + 1,
            what,
        }
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.what
        )
    }
}

const MARK: &str = "it begins with a byte order mark";
const AFTER: &str = "there is something after its value";
const TWICE: &str = "a name is written twice in one object";
const LONE: &str = "it holds text that is not Unicode (a lone surrogate)";
const BEYOND: &str = "a number is beyond what can be carried";

/// Why the reader stopped: the byte, the fixed words for `Fault`, and what `read` says (which
/// can name what it found).
struct Stop {
    at: usize,
    what: &'static str,
    said: String,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: u32,
}

/// Deep enough for anything a registry holds, and shallow enough that a file made to
/// exhaust the stack is refused instead.
const DEPTH: u32 = 64;

/// The value `text` is, or why it is not read.
pub fn read(text: &str) -> Result<Json, String> {
    whole(text).map_err(|stop| stop.said)
}

/// `read`, for a text whose contents are nobody's business: an error has none of it.
pub fn read_private(text: &str) -> Result<Json, Fault> {
    whole(text).map_err(|stop| {
        // (It can stop inside a character: behind a backslash.)
        Fault::after(&text[..text.floor_char_boundary(stop.at)], stop.what)
    })
}

fn whole(text: &str) -> Result<Json, Stop> {
    if text.starts_with('\u{feff}') {
        return Err(Stop {
            at: 0,
            what: MARK,
            said: MARK.to_string(),
        });
    }
    let mut reader = Reader {
        text,
        at: 0,
        depth: 0,
    };
    reader.space();
    let value = reader.value()?;
    reader.space();
    if reader.at != text.len() {
        return Err(Stop {
            at: reader.at,
            what: AFTER,
            said: format!("{AFTER} (at byte {})", reader.at),
        });
    }
    Ok(value)
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn fail<T>(&self, what: &'static str) -> Result<T, Stop> {
        Err(Stop {
            at: self.at,
            what,
            said: format!("it is not JSON: {what} (at byte {})", self.at),
        })
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json, Stop> {
        if self.text[self.at..].starts_with(word) {
            self.at += word.len();
            Ok(value)
        } else {
            self.fail("a value was expected")
        }
    }

    fn value(&mut self) -> Result<Json, Stop> {
        match self.peek() {
            Some(b'{') => self.nested(Self::object),
            Some(b'[') => self.nested(Self::array),
            Some(b'"') => self.string().map(Json::String),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b'N' | b'I') => self.fail("NaN and Infinity are not JSON"),
            Some(_) => self.fail("a value was expected"),
            None => self.fail("it ends where a value was expected"),
        }
    }

    fn nested(&mut self, read: fn(&mut Self) -> Result<Json, Stop>) -> Result<Json, Stop> {
        if self.depth >= DEPTH {
            return self.fail("it is nested too deeply");
        }
        self.depth += 1;
        let value = read(self);
        self.depth -= 1;
        value
    }

    fn object(&mut self) -> Result<Json, Stop> {
        self.at += 1;
        let mut members: Vec<(String, Json)> = Vec::new();
        self.space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Object(members));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return self.fail("a name was expected");
            }
            let at = self.at;
            let name = self.string()?;
            if members.iter().any(|(known, _)| *known == name) {
                return Err(Stop {
                    at,
                    what: TWICE,
                    said: format!(
                        "the name {name:?} is written twice in one object: reading it would \
                         drop one of the two"
                    ),
                });
            }
            self.space();
            if self.peek() != Some(b':') {
                return self.fail("`:` was expected after a name");
            }
            self.at += 1;
            self.space();
            let value = self.value()?;
            members.push((name, value));
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object(members));
                }
                _ => return self.fail("`,` or `}` was expected"),
            }
        }
    }

    fn array(&mut self) -> Result<Json, Stop> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            self.space();
            items.push(self.value()?);
            self.space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                _ => return self.fail("`,` or `]` was expected"),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, Stop> {
        let digits = self.text.get(self.at..self.at + 4);
        match digits.and_then(|d| {
            d.bytes()
                .all(|b| b.is_ascii_hexdigit())
                .then(|| u32::from_str_radix(d, 16).ok())
                .flatten()
        }) {
            Some(unit) => {
                self.at += 4;
                Ok(unit)
            }
            None => self.fail("four hexadecimal digits were expected after `\\u`"),
        }
    }

    fn string(&mut self) -> Result<String, Stop> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let from = self.at;
            let rest = &self.text[from..];
            let Some(c) = rest.chars().next() else {
                return self.fail("a string is not closed");
            };
            self.at += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(escape) = self.peek() else {
                        return self.fail("a string is not closed");
                    };
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let unit = self.hex4()?;
                            let scalar = match unit {
                                0xD800..=0xDBFF => {
                                    // A pair, or text that is not Unicode.
                                    if self.text[self.at..].starts_with("\\u") {
                                        self.at += 2;
                                        let low = self.hex4()?;
                                        if !(0xDC00..=0xDFFF).contains(&low) {
                                            return Err(lone(from));
                                        }
                                        0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
                                    } else {
                                        return Err(lone(from));
                                    }
                                }
                                0xDC00..=0xDFFF => return Err(lone(from)),
                                unit => unit,
                            };
                            out.push(char::from_u32(scalar).ok_or_else(|| lone(from))?);
                        }
                        _ => return self.fail("an escape that is not JSON's"),
                    }
                }
                c if (c as u32) < 0x20 => {
                    return self.fail("a control character inside a string");
                }
                c => out.push(c),
            }
        }
    }

    fn number(&mut self) -> Result<Json, Stop> {
        let start = self.at;
        let bytes = self.text.as_bytes();
        let digits = |at: &mut usize| {
            let from = *at;
            while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
                *at += 1;
            }
            *at - from
        };
        let mut at = self.at;
        if bytes.get(at) == Some(&b'-') {
            at += 1;
        }
        match bytes.get(at) {
            Some(b'0') => at += 1,
            Some(b'1'..=b'9') => {
                digits(&mut at);
            }
            _ => {
                self.at = at;
                return self.fail("a number was expected");
            }
        }
        if bytes.get(at) == Some(&b'.') {
            at += 1;
            if digits(&mut at) == 0 {
                self.at = at;
                return self.fail("digits were expected after `.`");
            }
        }
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            at += 1;
            if matches!(bytes.get(at), Some(b'+' | b'-')) {
                at += 1;
            }
            if digits(&mut at) == 0 {
                self.at = at;
                return self.fail("digits were expected in an exponent");
            }
        }
        // (`01`: a number that goes on after its `0`.)
        if bytes.get(at).is_some_and(u8::is_ascii_digit) {
            self.at = at;
            return self.fail("a number begins with a zero");
        }
        self.at = at;
        let raw = &self.text[start..at];
        // A number is written back at once, so one that cannot be is refused here.
        python_number(raw).map_err(|said| Stop {
            at: start,
            what: BEYOND,
            said,
        })?;
        Ok(Json::Number(raw.to_string()))
    }
}

fn lone(at: usize) -> Stop {
    Stop {
        at,
        what: LONE,
        said:
            "it holds text that is not Unicode (a lone surrogate, as a path that is not UTF-8 is \
               written): it cannot be read and written back faithfully"
                .to_string(),
    }
}

/// A number's value in a form two spellings of one value share: its sign, its digits
/// without the zeros at either end, and the power of ten of the first digit.
fn decimal(raw: &str) -> (bool, String, i64) {
    let (negative, rest) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    let (mantissa, exponent) = match rest.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().unwrap_or(0)),
        None => (rest, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let leading = digits.len() - digits.trim_start_matches('0').len();
    let trimmed = digits.trim_matches('0').to_string();
    if trimmed.is_empty() {
        return (negative, String::new(), 0);
    }
    // The power of ten of the first digit that counts.
    let power = whole.len() as i64 - 1 - leading as i64 + exponent;
    (negative, trimmed, power)
}

/// A float as Python's `repr` writes it: the shortest digits that read back as the same
/// float; plain notation from 1e-4 up to 1e16, otherwise `d.ddde±XX` with at least two
/// exponent digits; always a `.0` or an exponent.
pub fn python_float(value: f64) -> String {
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let shortest = format!("{:e}", value.abs());
    let (mantissa, exponent) = shortest.split_once('e').expect("an exponent");
    let exponent: i64 = exponent.parse().expect("a number");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    if !(-4..16).contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let mark = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{first}{rest}e{mark}{:02}", exponent.abs());
    }
    if exponent < 0 {
        let zeros = "0".repeat((-exponent - 1) as usize);
        return format!("{sign}0.{zeros}{digits}");
    }
    let point = exponent as usize + 1;
    if digits.len() <= point {
        let zeros = "0".repeat(point - digits.len());
        format!("{sign}{digits}{zeros}.0")
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

/// A number as it is written back: the Python's spelling of it where that is the same
/// number, its own text where the Python would round it, and an error where it cannot
/// be carried at all.
pub fn python_number(raw: &str) -> Result<String, String> {
    if !raw.contains(['.', 'e', 'E']) {
        // An integer, of any size: the Python keeps every digit. (`-0` is its `0`.)
        return Ok(if raw == "-0" { "0" } else { raw }.to_string());
    }
    let value: f64 = raw
        .parse()
        .map_err(|_| format!("the number {raw} cannot be read"))?;
    if !value.is_finite() {
        return Err(format!(
            "the number {raw} is beyond what can be carried (the Python would write it \
             back as Infinity, which is not JSON)"
        ));
    }
    let spelled = python_float(value);
    if decimal(&spelled) == decimal(raw) {
        Ok(spelled)
    } else {
        // More digits than a float holds: kept as written, never rounded.
        Ok(raw.to_string())
    }
}

/// `kept`: other characters as they are, and not as the Python escapes them.
fn write_string(text: &str, kept: bool, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c if kept && c >= ' ' => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// How a value is laid out: `Some(n)` is `indent=n` (a line a member, `n` spaces a
/// level), `None` is one line with `", "` between members. `kept`: numbers and characters as
/// they were read, which cannot fail.
fn write_value(
    value: &Json,
    level: usize,
    indent: Option<usize>,
    kept: bool,
    out: &mut String,
) -> Result<(), String> {
    let next = |level: usize, out: &mut String, first: bool| match indent {
        Some(width) => {
            out.push('\n');
            for _ in 0..level * width {
                out.push(' ');
            }
        }
        None if first => {}
        None => out.push(' '),
    };
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(raw) if kept => out.push_str(raw),
        Json::Number(raw) => out.push_str(&python_number(raw)?),
        Json::String(text) => write_string(text, kept, out),
        Json::Array(items) if items.is_empty() => out.push_str("[]"),
        Json::Array(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                next(level + 1, out, at == 0);
                write_value(item, level + 1, indent, kept, out)?;
            }
            if indent.is_some() {
                next(level, out, false);
            }
            out.push(']');
        }
        Json::Object(members) if members.is_empty() => out.push_str("{}"),
        Json::Object(members) => {
            out.push('{');
            for (at, (name, member)) in members.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                next(level + 1, out, at == 0);
                write_string(name, kept, out);
                out.push_str(": ");
                write_value(member, level + 1, indent, kept, out)?;
            }
            if indent.is_some() {
                next(level, out, false);
            }
            out.push('}');
        }
    }
    Ok(())
}

/// `value` as `json.dumps(value, indent=1) + "\n"` writes it: the registry.
pub fn write(value: &Json) -> Result<String, String> {
    write_indented(value, 1)
}

/// `value` as `json.dumps(value, indent=<indent>) + "\n"` writes it.
pub fn write_indented(value: &Json, indent: usize) -> Result<String, String> {
    let mut out = String::new();
    write_value(value, 0, Some(indent), false, &mut out)?;
    out.push('\n');
    Ok(out)
}

/// `value` as `json.dumps(value)` writes it: one line, no line break at its end.
pub fn write_compact(value: &Json) -> Result<String, String> {
    let mut out = String::new();
    write_value(value, 0, None, false, &mut out)?;
    Ok(out)
}

/// `value` with `indent` spaces a level, text as UTF-8, numbers as they were read, and a last
/// newline.
pub fn write_kept(value: &Json, indent: usize) -> String {
    let mut out = String::new();
    let written = write_value(value, 0, Some(indent), true, &mut out);
    debug_assert!(written.is_ok());
    out.push('\n');
    out
}

impl Json {
    /// A whole number, as the Python writes one.
    pub fn int(value: i64) -> Json {
        Json::Number(value.to_string())
    }

    /// A float, spelled as the Python's `repr` spells it; `None` for one that is not
    /// finite, which JSON cannot hold.
    pub fn float(value: f64) -> Option<Json> {
        value.is_finite().then(|| Json::Number(python_float(value)))
    }

    pub fn text(value: impl Into<String>) -> Json {
        Json::String(value.into())
    }

    /// Whether the two are one value: the members of an object in any order, numbers as they
    /// are written.
    pub fn same(&self, other: &Json) -> bool {
        match (self, other) {
            (Json::Object(a), Json::Object(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(name, value)| other.get(name).is_some_and(|held| value.same(held)))
            }
            (Json::Array(a), Json::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.same(b))
            }
            _ => self == other,
        }
    }

    /// The member `name`, replaced where it is, or added at the end (as a Python dict's
    /// `update` does).
    pub fn set(&mut self, name: &str, value: Json) {
        if let Json::Object(members) = self {
            match members.iter_mut().find(|(n, _)| n == name) {
                Some((_, slot)) => *slot = value,
                None => members.push((name.to_string(), value)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each from the Python: `json.dumps(v, indent=2) + "\n"` and `json.dumps(v)`.
    #[test]
    fn the_other_layouts_are_the_pythons() {
        let value = read("{\"a\": [1, {\"b\": []}, {}], \"c\": \"\\u00e9\", \"d\": {\"e\": null}}")
            .unwrap();
        assert_eq!(
            write_indented(&value, 2).unwrap(),
            "{\n  \"a\": [\n    1,\n    {\n      \"b\": []\n    },\n    {}\n  ],\n  \"c\": \"\\u00e9\",\n  \"d\": {\n    \"e\": null\n  }\n}\n"
        );
        assert_eq!(
            write_compact(&value).unwrap(),
            "{\"a\": [1, {\"b\": []}, {}], \"c\": \"\\u00e9\", \"d\": {\"e\": null}}"
        );
        assert_eq!(write_compact(&Json::Array(vec![])).unwrap(), "[]");
        assert_eq!(write_indented(&Json::Array(vec![]), 2).unwrap(), "[]\n");
    }

    #[test]
    fn a_float_is_spelled_as_python_spells_it() {
        // Each pair from the Python's `repr(float(text))`.
        for (text, python) in [
            ("2.50", "2.5"),
            ("1e3", "1000.0"),
            ("1e30", "1e+30"),
            ("1E-7", "1e-07"),
            ("-0.0", "-0.0"),
            ("10000000000000000.0", "1e+16"),
            ("1000000000000000.0", "1000000000000000.0"),
            ("0.0001", "0.0001"),
            ("0.00001", "1e-05"),
            ("0.1", "0.1"),
            ("1.5e300", "1.5e+300"),
            ("123456.789e3", "123456789.0"),
            ("5e-324", "5e-324"),
            ("1.7976931348623157e308", "1.7976931348623157e+308"),
            ("0e0", "0.0"),
            ("-1E+2", "-100.0"),
        ] {
            assert_eq!(python_number(text).unwrap(), python, "{text}");
        }
        // Integers keep every digit.
        assert_eq!(
            python_number("123456789012345678901234567890").unwrap(),
            "123456789012345678901234567890"
        );
        assert_eq!(python_number("-0").unwrap(), "0");
        assert_eq!(python_number("-7").unwrap(), "-7");
        // More digits than a float holds: kept, not rounded (the Python writes 0.1).
        assert_eq!(
            python_number("0.1000000000000000055511151231257827").unwrap(),
            "0.1000000000000000055511151231257827"
        );
        // Beyond a float: refused (the Python writes Infinity).
        assert!(python_number("1e400").is_err());
        assert!(read("{\"a\": 1e400}").is_err());
    }

    #[test]
    fn what_a_lenient_reader_would_resolve_in_silence_is_refused() {
        for text in [
            "{\"a\": 1, \"a\": 2}",
            "{\"a\": {\"b\": 1, \"b\": 1}}",
            "{\"a\": \"\\udce9\"}",
            "{\"a\": \"\\ud83d\"}",
            "{\"a\": \"\\ud83dx\"}",
            "{\"a\": NaN}",
            "{\"a\": Infinity}",
            "{\"a\": -Infinity}",
            "\u{feff}{}",
            "{} x",
            "{\"a\": 01}",
            "{\"a\": 1.}",
            "{\"a\": .5}",
            "{\"a\": +1}",
            "{'a': 1}",
            "{\"a\": 1,}",
            "[1,]",
            "{\"a\": \"x\ny\"}",
            "{\"a\": \"\\x41\"}",
            "",
            "   ",
            "{",
            "tru",
        ] {
            assert!(read(text).is_err(), "{text:?} was read");
        }
        assert!(read(&("[".repeat(100) + &"]".repeat(100))).is_err());
    }

    #[test]
    fn everything_else_is_kept_and_written_as_python_writes_it() {
        let text = "{\"b\": [1, 2.50, true, null, {\"k\": \"v\"}], \"a\": {}, \"c\": [], \"d\": \"caf\\u00e9 \\ud83d\\ude00\\u007f\\t\\\"\"}";
        let value = read(text).unwrap();
        assert_eq!(
            write(&value).unwrap(),
            "{\n \"b\": [\n  1,\n  2.5,\n  true,\n  null,\n  {\n   \"k\": \"v\"\n  }\n ],\n \"a\": {},\n \"c\": [],\n \"d\": \"caf\\u00e9 \\ud83d\\ude00\\u007f\\t\\\"\"\n}\n"
        );
        assert_eq!(
            value.get("d").and_then(Json::as_str),
            Some("caf\u{e9} \u{1f600}\u{7f}\t\"")
        );
    }

    /// Where, and one of the fixed texts: nothing of what was read.
    #[test]
    fn a_fault_tells_the_place_and_nothing_else() {
        let deep = "[".repeat(65);
        for (text, line, column, what) in [
            (r#"{"secret-name":1,"secret-name":2}"#, 1, 18, TWICE),
            (
                "{\"a\":\n {\"b\":[1,\n  {\"secret\":1,\"secret\":2}]}}",
                3,
                15,
                TWICE,
            ),
            (r#"{"\u0061":1,"a":2}"#, 1, 13, TWICE),
            (r#"{"é":1,"é":2}"#, 1, 8, TWICE),
            (r#"{"a":"secret"#, 1, 13, "a string is not closed"),
            (r#"{"a":"xy\udce9"}"#, 1, 9, LONE),
            (r#"{"a":"\ud83dsecret"}"#, 1, 7, LONE),
            (r#"{"a":"\ud83d\u0041"}"#, 1, 7, LONE),
            (r#"{"a":NaN}"#, 1, 6, "NaN and Infinity are not JSON"),
            (deep.as_str(), 1, 65, "it is nested too deeply"),
            (r#"{"a":1e400}"#, 1, 6, BEYOND),
            (r#"{}{"a":1}"#, 1, 3, AFTER),
            ("{}\r\n x", 2, 2, AFTER),
            ("\u{feff}{}", 1, 1, MARK),
            ("", 1, 1, "it ends where a value was expected"),
            (r#"{"a":"é\é"}"#, 1, 9, "an escape that is not JSON's"),
            (
                r#"{"a":"\u00é"}"#,
                1,
                9,
                "four hexadecimal digits were expected after `\\u`",
            ),
        ] {
            let fault = read_private(text).unwrap_err();
            assert_eq!(
                (fault.line, fault.column, fault.what),
                (line, column, what),
                "{text}"
            );
        }
        assert_eq!(
            read_private("{\"a\": [1]}"),
            read("{\"a\": [1]}").map_err(|_| unreachable!())
        );
    }

    /// A marker word anywhere in a broken document is in no fault. (The words of a fault are
    /// `&'static str`: they cannot come from the text. This holds it to more than its type.)
    #[test]
    fn no_fault_holds_a_piece_of_the_text() {
        let good = r#"{"MARKER":{"b":["MARKER",1.5,null,{"MARKER":"é\nMARKER"}]},"é":true}"#;
        let (mut faults, mut state) = (0, 20_261_222u64);
        for _ in 0..4000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let mut broken = good.to_string();
            let at = broken.floor_char_boundary((state >> 33) as usize % broken.len());
            match state >> 62 {
                0 => broken.truncate(at),
                1 => broken.insert_str(at, ["MARKER", "\\é"][(state >> 20) as usize % 2]),
                2 => drop(broken.remove(at)),
                _ => broken.insert(at, ['"', '{', ',', '\\'][(state >> 20) as usize % 4]),
            }
            if let Err(fault) = read_private(&broken) {
                assert!(
                    !format!("{fault:?} {fault}").contains("MARKER"),
                    "{fault:?}"
                );
                // One reader: what the other says no to, this one does.
                assert!(read(&broken).is_err());
                faults += 1;
            }
        }
        assert!(faults > 2000, "{faults}");
    }

    #[test]
    fn reading_and_writing_keeps_the_text_of_values() {
        let text = "{\n  \"b\": 1.0,\n  \"a\": [\n    1e3,\n    12345678901234567890,\n    -0,\n    0.1000000000000000055511151231257827\n  ],\n  \"é\": \"é\u{2028}😀\",\n  \"c\": {},\n  \"d\": \"\\\"\\\\\\n\\u0001\"\n}\n";
        assert_eq!(write_kept(&read_private(text).unwrap(), 2), text);
    }

    #[test]
    fn the_same_value_in_any_order_of_its_members() {
        let same = |a: &str, b: &str| read(a).unwrap().same(&read(b).unwrap());
        assert!(same(
            r#"{"a":1,"b":{"c":[1],"d":2}}"#,
            r#"{"b":{"d":2,"c":[1]},"a":1}"#
        ));
        for (a, b) in [
            (r#"{"a":1}"#, r#"{"a":1,"b":1}"#),
            (r#"{"a":1,"b":1}"#, r#"{"a":1}"#),
            (r#"{"a":1}"#, r#"{"b":1}"#),
            ("[1,2]", "[2,1]"),
            ("[1]", "[1,1]"),
            ("5", "5.0"),
            ("null", "false"),
            ("{}", "[]"),
        ] {
            assert!(!same(a, b), "{a} {b}");
        }
    }
}
