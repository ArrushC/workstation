//! Applying mise's diff to rebuild a rendered template, and merging three sides.
//!
//! Everything here works on bytes. A dotfile is whatever bytes it is: CRLF line endings,
//! content that is not UTF-8 and a missing final newline all pass through unchanged. Lines
//! are split on `\n` only, and the `\n` stays with its line.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::core::process;

/// A NUL in the first 8 KiB: not something to show or merge as text.
pub fn is_binary(data: Option<&[u8]>) -> bool {
    data.is_some_and(|data| data[..data.len().min(8192)].contains(&0))
}

/// `data` as lines, each keeping its `\n` (the last may have none).
pub fn lines(data: &[u8]) -> Vec<&[u8]> {
    data.split_inclusive(|&byte| byte == b'\n').collect()
}

fn without_newline(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n").unwrap_or(line)
}

/// `@@ -a[,n] +b[,m] @@`: the four numbers, a missing count being 1.
fn hunk_header(line: &[u8]) -> Option<(usize, usize, usize, usize)> {
    let rest = std::str::from_utf8(line.strip_prefix(b"@@ -")?).ok()?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let range = |text: &str| -> Option<(usize, usize)> {
        let (start, count) = match text.split_once(',') {
            Some((start, count)) => (start, count),
            None => (text, "1"),
        };
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        (digits(start) && digits(count))
            .then(|| Some((start.parse().ok()?, count.parse().ok()?)))?
    };
    let (a_start, a_count) = range(old)?;
    let (b_start, b_count) = range(new)?;
    Some((a_start, a_count, b_start, b_count))
}

/// Apply the hunks of one file's unified diff to `old` and return the new content.
///
/// Used on `mise dot diff` (current -> desired) to get a template's rendered output without
/// rendering it anywhere else: the render stays mise's own, in the real home, with the real
/// variables. Every context and removed line must match `old`; a mismatch is `None`, so a
/// misparse is never mistaken for the repo's intent.
///
/// A hunk is as long as its header's line counts say, whatever its lines look like: removing
/// a line `-- x` gives `--- x`, which reads as a file header. A patch that ends inside a
/// hunk, or a line in one that is no hunk line, is `None`. So is a patch with no hunk at all.
pub fn apply_unified(old: &[u8], patch: &[u8]) -> Option<Vec<u8>> {
    let old_lines = lines(old);
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut pos = 0;
    let mut hunks = 0;
    let mut patch_lines: Vec<&[u8]> = patch.split(|&byte| byte == b'\n').collect();
    if patch_lines.last().is_some_and(|last| last.is_empty()) {
        patch_lines.pop(); // the split's trailing empty piece, not an empty context line
    }
    let mut i = 0;
    while i < patch_lines.len() {
        let header = hunk_header(patch_lines[i]);
        i += 1;
        let Some((a_start, mut a_left, b_start, mut b_left)) = header else {
            continue; // file headers and mise's own lines, between hunks
        };
        hunks += 1;
        let start = if a_left > 0 {
            a_start.checked_sub(1)?
        } else {
            a_start
        };
        if start < pos || start > old_lines.len() {
            return None;
        }
        out.extend(old_lines[pos..start].iter().map(|line| line.to_vec()));
        pos = start;
        if b_start != out.len() + usize::from(b_left > 0) {
            return None;
        }
        let mut last = b' ';
        while a_left > 0
            || b_left > 0
            || patch_lines
                .get(i)
                .is_some_and(|line| line.starts_with(b"\\"))
        {
            let line = *patch_lines.get(i)?; // None: the patch stops inside the hunk
            i += 1;
            // An empty line in a hunk is an empty context line whose leading space was lost.
            let (tag, body) = match line.split_first() {
                Some((tag, body)) => (*tag, body),
                None => (b' ', &line[..0]),
            };
            match tag {
                b'\\' => {
                    // "\ No newline at end of file" applies to the line just before it.
                    if last == b'+'
                        && let Some(previous) = out.last_mut()
                        && previous.ends_with(b"\n")
                    {
                        previous.pop();
                    }
                    continue;
                }
                b' ' | b'-' => {
                    if a_left == 0 || (tag == b' ' && b_left == 0) {
                        return None;
                    }
                    let old_line = old_lines.get(pos)?;
                    if without_newline(old_line) != body {
                        return None;
                    }
                    if tag == b' ' {
                        out.push(old_line.to_vec());
                        b_left -= 1;
                    }
                    a_left -= 1;
                    pos += 1;
                }
                b'+' if b_left > 0 => {
                    let mut added = body.to_vec();
                    added.push(b'\n');
                    out.push(added);
                    b_left -= 1;
                }
                _ => return None,
            }
            last = tag;
        }
    }
    if hunks == 0 {
        return None;
    }
    out.extend(old_lines[pos..].iter().map(|line| line.to_vec()));
    Some(out.concat())
}

/// How a diff is shown: plain, or with the colours the Python used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    Plain,
    Color,
}

/// A unified diff from `a` to `b`, for a person to read: empty when they are equal, one line
/// when either is binary. `None` means the file does not exist. Nothing here changes or is
/// used to change a file: it is a picture of two contents that are already in hand, written
/// out as they are (a line that is not UTF-8 is shown as the bytes it is), except that
/// control characters are made visible (`visible`).
///
/// The layout is the one `diff -u` and Python's difflib use: three lines of context, hunks
/// merged when their contexts touch, `\ No newline at end of file` after a last line that
/// has none. Where two alignments are equally short the lines chosen may differ from
/// another tool's; both describe the same change.
pub fn unified(
    a: Option<&[u8]>,
    b: Option<&[u8]>,
    a_label: &str,
    b_label: &str,
    paint: Paint,
) -> Vec<u8> {
    if a == b {
        return Vec::new();
    }
    if is_binary(a) || is_binary(b) {
        return format!("Binary files {a_label} and {b_label} differ\n").into_bytes();
    }
    let (old, new) = (lines(a.unwrap_or_default()), lines(b.unwrap_or_default()));
    let ops = edit_script(&old, &new);
    let mut out = Vec::new();
    let mut put = |style: &str, line: &[u8]| {
        // Every line ends with a newline on screen; one that has none in the file says so.
        let (body, missing) = match line.strip_suffix(b"\n") {
            Some(body) => (body, false),
            None => (line, true),
        };
        let body = visible(body);
        if paint == Paint::Color && !style.is_empty() {
            out.extend_from_slice(format!("\x1b[{style}m").as_bytes());
            out.extend_from_slice(&body);
            out.extend_from_slice(b"\x1b[0m\n");
        } else {
            out.extend_from_slice(&body);
            out.push(b'\n');
        }
        if missing {
            out.extend_from_slice(b"\\ No newline at end of file\n");
        }
    };
    put(
        "1",
        format!("--- {}\n", if a.is_some() { a_label } else { "/dev/null" }).as_bytes(),
    );
    put(
        "1",
        format!("+++ {}\n", if b.is_some() { b_label } else { "/dev/null" }).as_bytes(),
    );
    for hunk in hunks(&ops, 3) {
        let (a_start, a_len, b_start, b_len) = hunk_range(&hunk);
        put(
            "36",
            format!(
                "@@ -{} +{} @@\n",
                range(a_start, a_len),
                range(b_start, b_len)
            )
            .as_bytes(),
        );
        for op in &hunk {
            let (tag, style, line) = match *op {
                Op::Keep(i, _) => (b' ', "", old[i]),
                Op::Remove(i, _) => (b'-', "31", old[i]),
                Op::Add(_, j) => (b'+', "32", new[j]),
            };
            let mut shown = vec![tag];
            shown.extend_from_slice(line);
            // As the Python painted it: a line that starts +++ or --- is bold, whichever it is.
            let style = if shown.starts_with(b"+++") || shown.starts_with(b"---") {
                "1"
            } else {
                style
            };
            put(style, &shown);
        }
    }
    out
}

/// A line as it is safe to show: control characters other than a tab in caret notation
/// (`^[` for escape, `^M` for a carriage return, `^?` for delete), as `cat -v` and git show
/// them. A file's content must not be able to move the cursor or erase what is on screen
/// while its diff is what a person is asked to judge. Everything else is as it is in the file.
fn visible(line: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(line.len());
    for &byte in line {
        match byte {
            b'\t' => out.push(byte),
            0..=0x1f => out.extend_from_slice(&[b'^', byte + 0x40]),
            0x7f => out.extend_from_slice(b"^?"),
            _ => out.push(byte),
        }
    }
    out
}

/// One step of turning the old lines into the new: indices into the old and the new.
#[derive(Clone, Copy)]
enum Op {
    Keep(usize, usize),
    Remove(usize, usize),
    Add(usize, usize),
}

/// A shortest edit script, by the longest common subsequence of lines. The common start and
/// end are set aside first, so the table is as big as the part that changed. Past a size no
/// dotfile reaches (the table would be over 16 million cells) the middle is shown as one
/// block removed and one added, which is still a true picture.
fn edit_script(old: &[&[u8]], new: &[&[u8]]) -> Vec<Op> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut ops: Vec<Op> = (0..head).map(|i| Op::Keep(i, i)).collect();
    if a.len().saturating_mul(b.len()) > 16_000_000 {
        ops.extend((0..a.len()).map(|i| Op::Remove(head + i, head)));
        ops.extend((0..b.len()).map(|j| Op::Add(head + a.len(), head + j)));
    } else {
        // lcs[i][j]: the longest common subsequence of a[i..] and b[j..].
        let width = b.len() + 1;
        let mut lcs = vec![0u32; (a.len() + 1) * width];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                lcs[i * width + j] = if a[i] == b[j] {
                    lcs[(i + 1) * width + j + 1] + 1
                } else {
                    lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                ops.push(Op::Keep(head + i, head + j));
                i += 1;
                j += 1;
            } else if i < a.len()
                && (j == b.len() || lcs[(i + 1) * width + j] >= lcs[i * width + j + 1])
            {
                ops.push(Op::Remove(head + i, head + j));
                i += 1;
            } else {
                ops.push(Op::Add(head + i, head + j));
                j += 1;
            }
        }
    }
    let (old_end, new_end) = (old.len() - tail, new.len() - tail);
    ops.extend((0..tail).map(|k| Op::Keep(old_end + k, new_end + k)));
    ops
}

/// The script cut into hunks: each change with `context` kept lines either side, and changes
/// whose contexts touch or overlap in one hunk.
fn hunks(ops: &[Op], context: usize) -> Vec<Vec<Op>> {
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, Op::Keep(..)))
        .map(|(at, _)| at)
        .collect();
    let mut out: Vec<(usize, usize)> = Vec::new(); // [start, end) into ops
    for at in changed {
        let (start, end) = (
            at.saturating_sub(context),
            (at + context + 1).min(ops.len()),
        );
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => out.push((start, end)),
        }
    }
    out.into_iter()
        .map(|(start, end)| ops[start..end].to_vec())
        .collect()
}

/// Where a hunk starts in each file (from 0) and how many lines of each it covers.
fn hunk_range(hunk: &[Op]) -> (usize, usize, usize, usize) {
    let (a_start, b_start) = match hunk[0] {
        Op::Keep(i, j) | Op::Remove(i, j) | Op::Add(i, j) => (i, j),
    };
    let a_len = hunk.iter().filter(|op| !matches!(op, Op::Add(..))).count();
    let b_len = hunk
        .iter()
        .filter(|op| !matches!(op, Op::Remove(..)))
        .count();
    (a_start, a_len, b_start, b_len)
}

/// `start,length` as a hunk header writes it: from 1, the length left out when it is 1, and
/// an empty range placed at the line before it.
fn range(start: usize, length: usize) -> String {
    match length {
        1 => format!("{}", start + 1),
        0 => format!("{start},0"),
        n => format!("{},{n}", start + 1),
    }
}

/// A scratch directory for one merge, removed when dropped.
struct MergeDir(PathBuf);

impl MergeDir {
    fn new() -> std::io::Result<MergeDir> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "ws-merge-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        crate::core::fs::make_private(&dir)?; // the three sides may be private files
        Ok(MergeDir(dir))
    }
}

impl Drop for MergeDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `git merge-file --diff3` (git is a prerequisite on both OSes): the merged bytes and the
/// conflict count (0 = clean). `None` when git cannot run or fails.
pub fn merge3(live: &[u8], base: &[u8], repo: &[u8], labels: [&str; 3]) -> Option<(Vec<u8>, u32)> {
    let git = process::which("git")?;
    let dir = MergeDir::new().ok()?;
    let mut paths = Vec::new();
    for (name, data) in [("live", live), ("base", base), ("repo", repo)] {
        let path = dir.0.join(name);
        std::fs::write(&path, data).ok()?;
        paths.push(path);
    }
    // No user or system git config: the file being merged may be ~/.gitconfig itself,
    // mid-edit and unparseable (git then exits 128). HOME too: EL8's git 2.27 predates
    // GIT_CONFIG_GLOBAL.
    let out = Command::new(git)
        .args(["merge-file", "-p", "--diff3"])
        .args(["-L", labels[0], "-L", labels[1], "-L", labels[2]])
        .args(&paths)
        .env("HOME", &dir.0)
        .env("XDG_CONFIG_HOME", &dir.0)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    // The exit status is the number of conflicts; above 127, or a signal, is a failure.
    let code = out.status.code().filter(|code| (0..=127).contains(code))?;
    Some((out.stdout, code as u32))
}

/// A line that starts with seven `<`, `=`, `>` or `|` and then a space, a carriage return (a
/// CRLF file) or nothing: what a conflicted merge leaves behind.
pub fn has_conflict_markers(data: &[u8]) -> bool {
    data.split(|&byte| byte == b'\n').any(|line| {
        b"<=>|".iter().any(|&marker| {
            line.len() >= 7
                && line[..7].iter().all(|&byte| byte == marker)
                && matches!(line.get(7), None | Some(b' ' | b'\r'))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(old: &[u8], patch: &str) -> Option<Vec<u8>> {
        apply_unified(old, patch.as_bytes())
    }

    #[test]
    fn mise_style_missing_file_and_mismatch() {
        let patch = "dotfile differs: ~/x\n  current: ~/x missing\n--- ~/x (current)\n+++ src (desired)\n@@ -0,0 +1,2 @@\n+a\n+b\n";
        assert_eq!(apply(b"", patch).unwrap(), b"a\nb\n");
        let bad = "--- a\n+++ b\n@@ -1,1 +1,1 @@\n-not this\n+x\n";
        assert_eq!(apply(b"something else\n", bad), None);
        assert_eq!(apply(b"x\n", "no hunks here"), None);
        assert_eq!(apply(b"x\n", ""), None);
    }

    #[test]
    fn header_like_content() {
        // mise's own output for a template changed from "-- old" to "-- new": the removal
        // reads "--- old", which once ended the hunk and left the old line in the render.
        let patch = "dotfile differs: ~/.conf\n  content differs: src -> ~/.conf\n--- ~/.conf (current)\n+++ src (desired)\n@@ -1,3 +1,3 @@\n a\n--- old\n+-- new\n b\n";
        assert_eq!(apply(b"a\n-- old\nb\n", patch).unwrap(), b"a\n-- new\nb\n");
        // Added lines that look like headers and hunk headers are content too.
        let patch =
            "--- current\n+++ desired\n@@ -1 +1,4 @@\n a\n+++ added\n++++ more\n+@@ -1 +1 @@\n";
        assert_eq!(
            apply(b"a\n", patch).unwrap(),
            b"a\n++ added\n+++ more\n@@ -1 +1 @@\n"
        );
    }

    #[test]
    fn incomplete_patches_are_refused() {
        let old = b"a\n-- old\nb\nc\n";
        let whole = [
            "--- current\n",
            "+++ desired\n",
            "@@ -1,4 +1,4 @@\n",
            " a\n",
            "--- old\n",
            "+-- new\n",
            " b\n",
            " c\n",
        ];
        assert_eq!(apply(old, &whole.concat()).unwrap(), b"a\n-- new\nb\nc\n");
        for cut in 3..whole.len() {
            assert_eq!(apply(old, &whole[..cut].concat()), None, "cut at {cut}"); // every truncation inside the hunk
        }
        let patch = whole.concat();
        assert_eq!(
            apply(old, &patch.replace("@@ -1,4 +1,4 @@", "@@ -1,5 +1,5 @@")),
            None
        );
        assert_eq!(
            apply(old, &patch.replace("@@ -1,4 +1,4 @@", "@@ -1,4 +2,4 @@")),
            None
        );
        assert_eq!(apply(old, &patch.replace(" b\n", "junk\n")), None);
        assert_eq!(
            apply(old, &patch.replace("@@ -1,4 +1,4 @@", "@@ -0,4 +1,4 @@")),
            None
        );
    }

    #[test]
    fn crlf_lines_survive() {
        let patch = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n one\r\n-two\r\n+2\r\n";
        assert_eq!(apply(b"one\r\ntwo\r\n", patch).unwrap(), b"one\r\n2\r\n");
        // A CRLF file is not an LF file: the context must match byte for byte.
        assert_eq!(apply(b"one\ntwo\n", patch), None);
    }

    #[test]
    fn a_missing_final_newline_is_kept_or_made_as_the_patch_says() {
        // New content ends without a newline.
        let patch = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n+B\n\\ No newline at end of file\n";
        assert_eq!(apply(b"a\nb\n", patch).unwrap(), b"a\nB");
        // Old content had none; the new one has.
        let patch = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+B\n";
        assert_eq!(apply(b"a\nb", patch).unwrap(), b"a\nB\n");
        // Neither has.
        let patch = "--- a\n+++ b\n@@ -1 +1 @@\n-b\n\\ No newline at end of file\n+B\n\\ No newline at end of file\n";
        assert_eq!(apply(b"b", patch).unwrap(), b"B");
    }

    #[test]
    fn bytes_that_are_not_utf8_pass_through() {
        let old = [b"keep \xff\xfe\n".as_slice(), b"old \x80\n", b"tail\x00\n"].concat();
        let patch = [
            b"--- a\n+++ b\n@@ -1,3 +1,3 @@\n keep \xff\xfe\n-old \x80\n+new \xc3\x28\n tail\x00\n"
                .as_slice(),
        ]
        .concat();
        let want = [
            b"keep \xff\xfe\n".as_slice(),
            b"new \xc3\x28\n",
            b"tail\x00\n",
        ]
        .concat();
        assert_eq!(apply_unified(&old, &patch).unwrap(), want);
    }

    #[test]
    fn several_hunks_and_lines_between_them() {
        let old = b"1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let patch = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n-1\n+one\n 2\n@@ -8,2 +8,3 @@\n 8\n 9\n+ten\n";
        assert_eq!(
            apply(old, patch).unwrap(),
            b"one\n2\n3\n4\n5\n6\n7\n8\n9\nten\n"
        );
        // Hunks out of order, or overlapping, are refused.
        let patch = "--- a\n+++ b\n@@ -8,1 +8,1 @@\n 8\n@@ -1,1 +1,1 @@\n 1\n";
        assert_eq!(apply(old, patch), None);
    }

    fn shown(a: Option<&[u8]>, b: Option<&[u8]>) -> String {
        String::from_utf8(unified(a, b, "live", "repo", Paint::Plain)).unwrap()
    }

    #[test]
    fn a_diff_is_laid_out_as_diff_u_lays_it_out() {
        assert_eq!(shown(Some(b"a\n"), Some(b"a\n")), "");
        assert_eq!(
            shown(Some(b"a\nb\nc\n"), Some(b"a\nB\nc\n")),
            "--- live\n+++ repo\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n"
        );
        // One line each side: no length in the header.
        assert_eq!(
            shown(Some(b"x\n"), Some(b"y\n")),
            "--- live\n+++ repo\n@@ -1 +1 @@\n-x\n+y\n"
        );
        // A file that does not exist, either way round.
        assert_eq!(
            shown(None, Some(b"new\n")),
            "--- /dev/null\n+++ repo\n@@ -0,0 +1 @@\n+new\n"
        );
        assert_eq!(
            shown(Some(b"old\n"), None),
            "--- live\n+++ /dev/null\n@@ -1 +0,0 @@\n-old\n"
        );
        // Three lines of context, and two changes far apart are two hunks.
        let old = b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
        let new = b"one\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\ntwelve\n";
        assert_eq!(
            shown(Some(old), Some(new)),
            "--- live\n+++ repo\n@@ -1,4 +1,4 @@\n-1\n+one\n 2\n 3\n 4\n@@ -9,4 +9,4 @@\n 9\n 10\n 11\n-12\n+twelve\n"
        );
        // Close together: one hunk.
        let new = b"1\n2\nthree\n4\n5\n6\nseven\n8\n9\n10\n11\n12\n";
        assert_eq!(shown(Some(old), Some(new)).matches("@@ -").count(), 1);
    }

    #[test]
    fn a_missing_final_newline_is_said_and_crlf_is_shown_as_it_is() {
        assert_eq!(
            shown(Some(b"a\nb"), Some(b"a\nb\n")),
            "--- live\n+++ repo\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n"
        );
        // A carriage return or an escape cannot rewrite the screen: it is shown.
        let hidden = unified(
            Some(b"safe\n"),
            Some(b"evil\r\x1b[2Ksafe\x7f\ttab\n"),
            "l",
            "r",
            Paint::Plain,
        );
        assert_eq!(
            hidden,
            b"--- l\n+++ r\n@@ -1 +1 @@\n-safe\n+evil^M^[[2Ksafe^?\ttab\n"
        );
        let crlf = unified(
            Some(b"one\r\ntwo\r\n"),
            Some(b"one\r\n2\r\n"),
            "l",
            "r",
            Paint::Plain,
        );
        assert_eq!(
            crlf,
            b"--- l\n+++ r\n@@ -1,2 +1,2 @@\n one^M\n-two^M\n+2^M\n"
        );
        // Bytes that are not UTF-8 are written as they are.
        let raw = unified(Some(b"\xff\n"), Some(b"\xfe\n"), "l", "r", Paint::Plain);
        assert_eq!(raw, b"--- l\n+++ r\n@@ -1 +1 @@\n-\xff\n+\xfe\n");
        assert_eq!(
            shown(Some(b"a\0b"), Some(b"c")),
            "Binary files live and repo differ\n"
        );
    }

    /// A few hundred made-up edits, lines that look like diff syntax among them: the patch
    /// `unified` writes always applies back to exactly the new content. (The sequence is
    /// fixed, so a failure is the same failure every run.)
    #[test]
    fn apply_unified_round_trips() {
        const TRICKY: [&str; 8] = [
            "-- x\n",
            "++ y\n",
            "--- z\n",
            "+++ w\n",
            "@@ -1 +1 @@\n",
            "dotfile differs: q\n",
            "\n",
            " \n",
        ];
        let mut state: u64 = 7;
        let mut next = |below: usize| -> usize {
            // A 64-bit linear congruential generator; the high bits are the good ones.
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as usize) % below
        };
        let mut checked = 0;
        for _ in 0..400 {
            let line =
                |next: &mut dyn FnMut(usize) -> usize, word: &str, range: usize| match next(11) {
                    pick @ 0..=7 => TRICKY[pick].to_string(),
                    _ => format!("{word} {}\n", next(range)),
                };
            let mut old: Vec<String> = Vec::new();
            for _ in 0..next(13) {
                old.push(line(&mut next, "line", 10));
            }
            let mut new = old.clone();
            for _ in 0..1 + next(4) {
                let at = next(new.len() + 1);
                match next(3) {
                    0 => new.insert(at, line(&mut next, "added", 100)),
                    _ if new.is_empty() => new.insert(0, line(&mut next, "added", 100)),
                    1 => {
                        new.remove(at.min(new.len() - 1));
                    }
                    _ => {
                        let at = at.min(new.len() - 1);
                        new[at] = line(&mut next, "changed", 100);
                    }
                }
            }
            let mut a = old.concat().into_bytes();
            let mut b = new.concat().into_bytes();
            // Sometimes without the final newline, on either side.
            if next(10) < 3 && b.last() == Some(&b'\n') {
                b.pop();
            }
            if next(10) < 3 && a.last() == Some(&b'\n') {
                a.pop();
            }
            if a == b {
                continue;
            }
            let patch = unified(Some(&a), Some(&b), "current", "desired", Paint::Plain);
            assert_eq!(
                apply_unified(&a, &patch).as_deref(),
                Some(b.as_slice()),
                "old {:?}\npatch:\n{}",
                String::from_utf8_lossy(&a),
                String::from_utf8_lossy(&patch)
            );
            checked += 1;
        }
        assert!(checked > 300, "only {checked} edits were checked");
    }

    #[test]
    fn what_a_diff_shows_applies_back_to_the_same_bytes() {
        // The picture is true: applying it to the old content gives the new, for edits of
        // every kind, with and without final newlines. (Not for content with control
        // characters: those are shown in caret notation, which is not what is in the file.)
        let cases: [(&[u8], &[u8]); 8] = [
            (b"", b"a\n"),
            (b"a\n", b""),
            (b"a\nb\nc\n", b"a\nc\n"),
            (b"a\nc\n", b"a\nb\nc\n"),
            (b"a\nb\nc", b"A\nb\nC"),
            (
                b"-- x\n++ y\n@@ -1 +1 @@\n",
                b"-- x\n+++ w\n@@ -1 +1 @@\nmore\n",
            ),
            (
                b"1\n2\n3\n4\n5\n6\n7\n8\n9\n",
                b"0\n1\n2\n3\n5\n6\n7\n8\n9\n10\n",
            ),
            (b"caf\xc3\xa9 \xff\n", b"caf\xc3\xa9 \xfe\ttab\n"),
        ];
        for (old, new) in cases {
            let patch = unified(Some(old), Some(new), "a", "b", Paint::Plain);
            assert_eq!(
                apply_unified(old, &patch).as_deref(),
                Some(new),
                "{}",
                String::from_utf8_lossy(&patch)
            );
        }
    }

    #[test]
    fn colour_marks_the_lines_and_leaves_their_content_alone() {
        let painted = String::from_utf8(unified(
            Some(b"a\nb\n"),
            Some(b"a\nB\n"),
            "l",
            "r",
            Paint::Color,
        ))
        .unwrap();
        assert_eq!(
            painted,
            "\x1b[1m--- l\x1b[0m\n\x1b[1m+++ r\x1b[0m\n\x1b[36m@@ -1,2 +1,2 @@\x1b[0m\n a\n\x1b[31m-b\x1b[0m\n\x1b[32m+B\x1b[0m\n"
        );
    }

    #[test]
    fn binary_is_a_nul_in_the_first_8k() {
        assert!(!is_binary(None));
        assert!(!is_binary(Some(b"text\n")));
        assert!(is_binary(Some(b"a\0b")));
        let mut late = vec![b'a'; 8192];
        late.push(0);
        assert!(!is_binary(Some(&late)));
    }

    #[test]
    fn merge3_merges_and_counts_conflicts() {
        if process::which("git").is_none() {
            eprintln!("skipped: no git");
            return;
        }
        let base = b"a\nb\nc\nd\ne\n";
        let (merged, conflicts) = merge3(
            b"a\nB\nc\nd\ne\n",
            base,
            b"a\nb\nc\nd\nE\n",
            ["live", "base", "repo"],
        )
        .unwrap();
        assert_eq!(
            (merged.as_slice(), conflicts),
            (b"a\nB\nc\nd\nE\n".as_slice(), 0)
        );
        let (merged, conflicts) = merge3(
            b"a\nX\nc\nd\ne\n",
            base,
            b"a\nY\nc\nd\ne\n",
            ["live", "base", "repo"],
        )
        .unwrap();
        assert!(conflicts > 0);
        assert!(has_conflict_markers(&merged));
        assert!(!has_conflict_markers(b"a\n=======x\n<<<<<<\n"));
        // A CRLF file's markers end with a carriage return.
        assert!(has_conflict_markers(b"one\r\nLIVE\r\n=======\r\nREPO\r\n"));
        assert!(has_conflict_markers(b"<<<<<<< live\r\n"));
        assert!(!has_conflict_markers(b"======== eight\r\n=====\r\n"));
        // CRLF and bytes that are not UTF-8 come through a merge as they went in.
        let base = b"a\r\nb \xff\r\nc\r\nd\r\ne\r\n";
        let (merged, conflicts) = merge3(
            b"A\r\nb \xff\r\nc\r\nd\r\ne\r\n",
            base,
            b"a\r\nb \xff\r\nc\r\nd\r\nE\r\n",
            ["l", "b", "r"],
        )
        .unwrap();
        assert_eq!(
            (merged.as_slice(), conflicts),
            (b"A\r\nb \xff\r\nc\r\nd\r\nE\r\n".as_slice(), 0)
        );
    }
}
