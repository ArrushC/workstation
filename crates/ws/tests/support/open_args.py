#!/usr/bin/env python3
"""Writes fixtures/phase2/open_args.json: what the Python's own parser for `ws open`
(wslib/cli.py `_open_parser`, argparse) makes of a command line, for every sequence of up
to three of the words below and some longer ones.

    python3 crates/ws/tests/support/open_args.py     (from the checkout; Python 3.11+)

Each case is [arguments, outcome]: the parsed values as a list
[project, layout, editor, run, cd, tab, list, names, prefs, preview], or "help" (argparse
printed the help and exited 0), or "error" (it printed a usage error and exited 2).

The record is the reference for `ws::workspace::args` (crates/ws/tests/open.rs): the Rust
must give the same values wherever it gives any, and may say "not sure" instead, which is
then forwarded to this parser. It is written by the Python and never by the Rust. The
first line of the file names the Python that wrote it.

The parser this recorded (`wslib.cli._open_parser`) was removed at stage 2.4c: `ws open` is
the ws binary's alone from 0.1.16. This file is kept as the provenance of
`fixtures/phase2/open_args.json`, which is frozen (crates/ws/tests/open.rs holds it to a digest);
it cannot run against a tree later than that stage.
"""
import contextlib
import io
import itertools
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "scripts" / "ws"))
from wslib.cli import _open_parser  # noqa: E402

WORDS = ["--list", "--names", "--preview", "--prefs", "--cd", "--tab", "--layout", "--editor", "--run",
         "-h", "--help", "--", "proj", "a b", "", "--l", "--li", "--n", "--pre", "--prev", "--pref",
         "--layout=x", "--list=x", "-x", "-", "-1", "--unknown"]
MORE = [
    ["--list", "--names", "--preview", "proj"], ["--preview", "proj", "--list", "--names"],
    ["--prefs", "--preview", "proj", "--list"], ["--layout", "x", "--list", "--editor", "y"],
    ["--layout", "x", "--layout", "y", "--list"], ["--run", "t", "--preview", "proj", "--cd"],
    ["proj", "--list", "--", "--names"], ["--list", "--", "proj", "other"], ["--", "--list"],
    ["--", "--", "proj"], ["--list", "--", "--"], ["--preview", "--", "-x"], ["--preview", "--", "--list"],
    ["--layout", "--", "x"], ["--layout=", "--list"], ["--layout=a=b", "--names"], ["--run=", "--names"],
    ["--names=", "proj"], ["--preview=", "proj"], ["--prev", "proj", "--li"], ["--na", "--li", "--prev", "proj"],
    ["--tab", "--cd", "--list", "proj"], ["--edi", "hx", "--lay", "dev", "--nam"], ["--r", "t", "--list"],
    ["--c", "--t", "--names"], ["--h"], ["--he", "--list"], ["--hel"], ["--list", "-h"], ["--preview", "proj", "--help"],
    ["--LIST"], ["--List", "proj"], ["--list ", "proj"], [" --list"], ["--lis"], ["--lists"], ["--name"],
    ["--preview", "~/x y"], ["--preview", "é"], ["--preview", "-"], ["--preview", "--1"], ["-l"], ["-n"], ["-p", "proj"],
    ["--list", "proj", "other"], ["proj", "other", "--list"], ["--editor", "-x", "--list"], ["--editor", "-1", "--list"],
    ["--layout", "", "--list"], ["--list", ""], ["", "--list"], ["--preview", ""], ["--list", "--list", "--list"],
    ["--names", "--names"], ["--preview", "--preview", "proj"], ["--prefs", "--prefs"],
]


def outcome(argv):
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        try:
            a = _open_parser().parse_args(list(argv))
        except SystemExit as stop:
            return "help" if stop.code == 0 else "error"
    return [a.project, a.layout, a.editor, a.run, a.cd, a.tab, a.list, a.names, a.prefs, a.preview]


cases, seen = [], set()
for argv in itertools.chain(*(itertools.product(WORDS, repeat=n) for n in range(0, 4)), MORE):
    key = tuple(argv)
    if key in seen:
        continue
    seen.add(key)
    cases.append([list(argv), outcome(argv)])
out = ROOT / "crates/ws/tests/fixtures/phase2/open_args.json"
head = json.dumps({"python": sys.version.split()[0], "cases": len(cases)})
out.write_text("[" + head + ",\n" + ",\n".join(json.dumps(c, ensure_ascii=False, separators=(",", ":")) for c in cases) + "\n]\n",
               encoding="utf-8")
print(f"{len(cases)} cases -> {out.relative_to(ROOT)}")
