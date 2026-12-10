#!/usr/bin/env python3
"""Writes fixtures/phase2/shlex.json: what Python's `shlex.split(text, posix=True)` makes
of a command line, which is how the Python's `ws open` reads a startup command of
projects.toml. Each case is [text, words], or [text, "error: <the message>"] where it
raises ValueError.

    python3 crates/ws/tests/support/shlex_cases.py

The reference for `ws::workspace::shlex::split` (crates/ws/tests/open.rs). Written by the
Python, never by the Rust; the first entry names the Python that wrote it.
"""
import itertools
import json
import shlex
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
PIECES = ["a", "b c", " ", "\t", "\n", "'", '"', "\\", "\\\\", "#", "$x", "'q'", '"d"', "\\'", '\\"', "\\ ", "é", "=", ";", "''", '""', "\r"]
GIVEN = [
    "nvim .", "mise run dev", "mise run 'dev server' --port 8080", 'cargo watch -x "test -- --nocapture"',
    "  leading and trailing  ", "", "   ", "a\\ b c", 'say "it\'s"', "say 'it\"s'", 'a "b\\"c" d', "a 'b\\'c",
    'a "b\\nc"', "a b\\", 'x "unterminated', "x 'unterminated", "one\ttwo\nthree", "a#b #c", "~/bin/x --flag=y",
    'printf "%s\\n" "$HOME"', "a''b", 'a""b', "'' \"\"", "a\\\nb", 'C:\\Users\\x "C:\\Program Files\\y"',
]


def split(text):
    try:
        return shlex.split(text, posix=True)
    except ValueError as error:
        return f"error: {error}"


seen, cases = set(), []
for text in itertools.chain(GIVEN, ("".join(p) for n in (1, 2, 3) for p in itertools.product(PIECES, repeat=n))):
    if text not in seen:
        seen.add(text)
        cases.append([text, split(text)])
out = ROOT / "crates/ws/tests/fixtures/phase2/shlex.json"
head = json.dumps({"python": sys.version.split()[0], "cases": len(cases)})
out.write_text("[" + head + ",\n" + ",\n".join(json.dumps(c, ensure_ascii=False, separators=(",", ":")) for c in cases) + "\n]\n", encoding="utf-8")
print(f"{len(cases)} cases -> {out.relative_to(ROOT)}")
