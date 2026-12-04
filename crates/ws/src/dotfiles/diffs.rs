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

/// A line that starts with seven `<`, `=`, `>` or `|` and then a space or nothing: what a
/// conflicted merge leaves behind.
pub fn has_conflict_markers(data: &[u8]) -> bool {
    data.split(|&byte| byte == b'\n').any(|line| {
        b"<=>|".iter().any(|&marker| {
            line.len() >= 7
                && line[..7].iter().all(|&byte| byte == marker)
                && matches!(line.get(7), None | Some(b' '))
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
