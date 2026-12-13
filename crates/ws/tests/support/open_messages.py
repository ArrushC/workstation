#!/usr/bin/env python3
"""Writes fixtures/phase2/open_messages.json: what the Python's own parser for `ws open`
(wslib/cli.py `_open_parser`, argparse) SAYS for the command lines it does not accept, and
the help it prints, for stage 2.4b's parser to be held to.

    python3 crates/ws/tests/support/open_messages.py            (writes the record)
    python3 crates/ws/tests/support/open_messages.py --check    (exit 1 if it would differ)

It reads the cases from fixtures/phase2/open_args.json, which it never writes: that record
(20,477 command lines and what each parses to) is kept byte for byte as it was accepted,
and this one stands beside it. For every case there that is an error it records the line
argparse ends with (`ws open: error: …`); the usage line before it is the same for every
one and is recorded once, with the help.

The text is the pinned Python's (3.14), at 80 columns and uncoloured (the owner's decision
H2): argparse wraps to the terminal's width and other versions word some messages
differently, so this refuses to write under any other version. It is written by the Python
and never by the Rust. The first line of the file names the Python that wrote it.

The parser this recorded (`wslib.cli._open_parser`) was removed at stage 2.4c: `ws open` is
the ws binary's alone from 0.1.16. This file is kept as the provenance of
`fixtures/phase2/open_messages.json`, which is frozen (crates/ws/tests/open.rs holds it to a digest);
it cannot run against a tree later than that stage.
"""
import contextlib
import io
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "scripts" / "ws"))
os.environ["COLUMNS"] = "80"
os.environ["NO_COLOR"] = "1"
os.environ.pop("FORCE_COLOR", None)
os.environ.pop("PYTHON_COLORS", None)
from wslib.cli import _open_parser  # noqa: E402

FIXTURES = ROOT / "crates/ws/tests/fixtures/phase2"
PINNED = (3, 14)


def said(argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        try:
            _open_parser().parse_args(list(argv))
            code = None
        except SystemExit as stop:
            code = stop.code
    return code, out.getvalue(), err.getvalue()


def main() -> int:
    if sys.version_info[:2] != PINNED:
        print(f"this record is the pinned Python's ({PINNED[0]}.{PINNED[1]}); this is {sys.version.split()[0]}", file=sys.stderr)
        return 2
    cases = json.loads((FIXTURES / "open_args.json").read_text(encoding="utf-8"))[1:]
    code, help_text, err = said(["--help"])
    assert code == 0 and not err, (code, err)
    code, out, usage_error = said(["--unknown"])
    assert code == 2 and not out, (code, out)
    usage, last = usage_error.rsplit("ws open: error: ", 1)
    assert usage.startswith("usage: ws open ") and help_text.startswith(usage), usage
    errors = []
    for argv, outcome in cases:
        if outcome != "error":
            code, out, err = said(argv)
            # The record beside this one already says what these are; it must still be so.
            assert (code, err) == ((0, "") if outcome == "help" else (None, "")), (argv, code, err)
            assert out == (help_text if outcome == "help" else ""), argv
            continue
        code, out, err = said(argv)
        assert code == 2 and not out and err.startswith(usage), (argv, code, out, err)
        message = err[len(usage):]
        assert message.startswith("ws open: error: ") and message.endswith("\n") and message.count("\n") == 1, (argv, message)
        errors.append([argv, message[len("ws open: error: "):-1]])
    head = json.dumps({"python": sys.version.split()[0], "columns": 80, "errors": len(errors),
                       "usage": usage, "help": help_text})
    text = "[" + head + ",\n" + ",\n".join(json.dumps(e, ensure_ascii=False, separators=(",", ":")) for e in errors) + "\n]\n"
    out = FIXTURES / "open_messages.json"
    if "--check" in sys.argv[1:]:
        same = out.is_file() and out.read_text(encoding="utf-8") == text
        print("the record is what this Python says" if same else "the record differs from what this Python says")
        return 0 if same else 1
    out.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(errors)} error messages, the usage line and the help -> {out.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
