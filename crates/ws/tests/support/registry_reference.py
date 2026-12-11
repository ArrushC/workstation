#!/usr/bin/env python3
"""Writes fixtures/phase2/registry_reference.json: the bytes the Python's own writer of the
workspace registry (`wslib.workspace.remember`) leaves, for a file as it was and one
workspace opened, for stage 2.4b's writer to be held to.

    python3 crates/ws/tests/support/registry_reference.py            (writes the record)
    python3 crates/ws/tests/support/registry_reference.py --check    (exit 1 if it would differ)

Each case: the file before (absent, or its bytes), the session name and the path recorded,
and the file after. The time is fixed (the writer's clock is replaced: nothing else of it
is touched) and the state directory is a temporary one. Bytes are written as hexadecimal,
because some of them are not text any JSON reader accepts (a path that is not UTF-8 is
written by the Python as lone surrogate escapes); `shown` beside each is the same bytes
for a person to read, where they are text. `path_code_points` is the path recorded, one
number a character as the Python holds it: a Unicode code point (above 0xFFFF for a
character outside the BMP: these are NOT UTF-16 units), or a lone surrogate 0xDC80-0xDCFF
standing for one byte that was not UTF-8.

Every case is the Python's bytes, kept as they were recorded. What each is FOR is said
in its `kind` (the owner's decisions of 2026-12-11, plan section I and its amendments):

- `transaction`: a registry transaction the Rust also makes; its writer leaves these
  bytes. (Numbers in fields this version does not know keep their VALUE exactly; the
  Python's spelling of them is reproduced where that loses nothing, and a value that
  cannot be carried is a refusal, never a rounding.)
- `serializer reference`: how the Python's formatter writes such text. NOT a transaction
  the Rust makes: the open that would lead to it is refused before anything is written.
  The bytes are the reference for the formatter alone.
- `refused`: history. The Python rewrote the file; the Rust preserves the file as it was,
  byte for byte, and refuses the open (H4: only a registry that is not there is created;
  H10: an entry that names another directory is never taken over).

`why` says which decision.

Written by the Python and never by the Rust.
"""
import json
import os
import sys
import tempfile
import types
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "scripts" / "ws"))

WHEN = "2026-12-11T09:08:07+00:00"
OLD = '{\n "version": 1,\n "workspaces": {\n  "old-000000": {\n   "path": "/old",\n   "opened": "2026-12-01T10:00:00+00:00"\n  }\n }\n}\n'

# (name, the file before or None, session, path, historical)
CASES = [
    ("no file yet", None, "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("one entry already", OLD, "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("a space, quotes and a backslash", OLD, "it-s-here-0a1b2c", "/home/u/it's \"here\"\\x", ""),
    ("a Windows path", OLD, "proj-0a1b2c", "C:\\Users\\u\\My Projects\\proj", ""),
    ("not ASCII", OLD, "caf-0a1b2c", "/home/u/caf\u00e9 na\u00efve/\u65e5\u672c", ""),
    ("outside the BMP", OLD, "x-0a1b2c", "/home/u/\U0001f600 x", ""),
    ("control characters and DEL", OLD, "x-0a1b2c", "/home/u/a\tb\nc\x01d\x7fe\x1b[0m", ""),
    ("a path that is not UTF-8 (as the Python holds one)", OLD, "caf-latin1-0a1b2c", "/home/u/caf\udce9-latin1", ""),
    ("the same workspace again: its place is kept, its other fields go",
     '{\n "version": 1,\n "workspaces": {\n  "a-111111": {\n   "path": "/a",\n   "opened": "2026-12-02T00:00:00+00:00"\n  },\n  "alpha-0a1b2c": {\n   "path": "/somewhere/else",\n   "opened": "2026-12-01T10:00:00+00:00",\n   "note": "gone after this"\n  },\n  "z-222222": {\n   "path": "/z"\n  }\n }\n}\n',
     "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("other entries: unknown fields kept, in their order, respelled as the Python spells them",
     '{"version":1,"workspaces":{"b-333333":{"opened":"x","path":"/b","extra":[1,2.50,1e3,true,null,{"k":"v"}],"big":1180591620717411303424},"caf\\u00e9-444444":{"path":"/c/\\ud83d\\ude00"}}}',
     "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("other entries: numbers as the Python respells them, empty values, an entry that is not a table",
     '{"version":1,"workspaces":{"n-666666":{"path":"/n","a":1e30,"b":1E-7,"c":-0.0,"d":10000000000000000.0,"e":[],"f":{},"g":""},"t-777777":"just text","l-888888":[1,2]}}',
     "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("the same workspace again, for the same directory: its place is kept, its other fields go",
     '{\n "version": 1,\n "workspaces": {\n  "a-111111": {\n   "path": "/a",\n   "opened": "2026-12-02T00:00:00+00:00"\n  },\n  "alpha-0a1b2c": {\n   "path": "/home/u/projects/alpha",\n   "opened": "2026-12-01T10:00:00+00:00",\n   "note": "gone after this"\n  },\n  "z-222222": {\n   "path": "/z"\n  }\n }\n}\n',
     "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("other entries: numbers and empty values in fields this does not know",
     '{"version":1,"workspaces":{"n-666666":{"path":"/n","a":1e30,"b":1E-7,"c":-0.0,"d":10000000000000000.0,"e":[],"f":{},"g":"","h":0.1,"i":123456789012345678901234567890,"j":1.5e300,"k":-7}}}',
     "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("no workspaces yet", '{"version": 1, "workspaces": {}}\n', "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("a name written twice in the file: the later one counts",
     '{"version": 1, "workspaces": {"d-555555": {"path": "/first"}, "d-555555": {"path": "/second"}}}\n',
     "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("CRLF line endings before: LF after", OLD.replace("\n", "\r\n"), "alpha-0a1b2c", "/home/u/projects/alpha", ""),
    ("another version, and keys this does not know", '{"version": 7, "future": {"a": 1}, "workspaces": {"old-000000": {"path": "/old"}}}\n',
     "alpha-0a1b2c", "/home/u/projects/alpha", "rewritten as version 1, the other keys dropped"),
    ("cut short", OLD[:60], "alpha-0a1b2c", "/home/u/projects/alpha", "replaced by a file holding only the new entry"),
    ("an empty file", "", "alpha-0a1b2c", "/home/u/projects/alpha", "replaced (it is there: it is not a missing file)"),
    ("workspaces is a list of pairs", '{"version": 1, "workspaces": [["a", {"path": "/a"}]]}\n',
     "alpha-0a1b2c", "/home/u/projects/alpha", "read as a table and rewritten"),
    ("workspaces is text", '{"version": 1, "workspaces": "none"}\n', "alpha-0a1b2c", "/home/u/projects/alpha", "replaced"),
    ("no workspaces key", '{"version": 1}\n', "alpha-0a1b2c", "/home/u/projects/alpha", "a file with no `workspaces` is taken as empty and rewritten"),
    ("NaN and Infinity in another entry", '{"version": 1, "workspaces": {"x-999999": {"path": "/x", "a": NaN, "b": Infinity, "c": -Infinity}}}\n',
     "alpha-0a1b2c", "/home/u/projects/alpha", "the Python reads these (they are not JSON) and writes them back: the file it leaves is not JSON either"),
    ("a byte order mark", "\ufeff" + OLD, "alpha-0a1b2c", "/home/u/projects/alpha", "not read (the Python's reader refuses the mark): replaced"),
]


REFUSED_H4 = "H4: a registry that cannot be interpreted faithfully is preserved byte for byte and the open refused"
# What each case is for, where it is not a transaction the Rust also makes.
KIND = {
    "control characters and DEL": ("serializer reference", "H8: a path holding a control character is never opened; these are the formatter's escapes"),
    "a path that is not UTF-8 (as the Python holds one)": ("refused", "H5: a path that cannot be represented faithfully is not opened; the Rust never writes a lone surrogate"),
    "the same workspace again: its place is kept, its other fields go": ("refused", "H10: the entry of this name records another directory, and is never taken over (the case after this one is the same reopening for the same directory)"),
    "other entries: numbers as the Python respells them, empty values, an entry that is not a table": ("refused", REFUSED_H4 + " (two entries are not tables)"),
    "a name written twice in the file: the later one counts": ("refused", REFUSED_H4 + " (reading it drops an entry in silence)"),
    "another version, and keys this does not know": ("refused", REFUSED_H4),
    "cut short": ("refused", REFUSED_H4),
    "an empty file": ("refused", REFUSED_H4 + " (a file that is there and empty is not a missing file: confirmed by the owner)"),
    "workspaces is a list of pairs": ("refused", REFUSED_H4),
    "workspaces is text": ("refused", REFUSED_H4),
    "no workspaces key": ("refused", REFUSED_H4 + " (confirmed by the owner)"),
    "NaN and Infinity in another entry": ("refused", REFUSED_H4 + " (NaN and Infinity are not JSON and are not a supported registry representation)"),
    "a byte order mark": ("refused", REFUSED_H4 + " (confirmed by the owner)"),
}


def after(before, session, path):
    from wslib import core, workspace

    with tempfile.TemporaryDirectory(prefix="ws-registry-") as tmp:
        state = Path(tmp) / "state"
        state.mkdir()
        file = state / "workspaces.json"
        if before is not None:
            file.write_bytes(before.encode("utf-8"))
        project = types.SimpleNamespace(session=session, path=path)
        with mock.patch.dict(os.environ, {"WS_STATE_DIR": str(state)}), mock.patch.object(core, "now_iso", lambda: WHEN):
            try:
                workspace.remember(project)
            except Exception as error:  # what the Python does is the record, a crash included
                return None, type(error).__name__, sorted(p.name for p in state.iterdir())
        return file.read_bytes(), "", sorted(p.name for p in state.iterdir())


def record():
    out = []
    for name, before, session, path, historical in CASES:
        got, raised, left = after(before, session, path)
        entry = {"case": name, "before": None if before is None else before.encode("utf-8").hex(),
                 "session": session, "path_code_points": [ord(c) for c in path], "opened": WHEN,
                 "after": None if got is None else got.hex(), "raised": raised, "left_in_the_directory": left}
        if got is not None:
            entry["shown"] = got.decode("ascii")   # the writer's output is always ASCII: a failure here is a finding
        kind, why = KIND.get(name, ("transaction", ""))
        assert bool(historical) <= (kind == "refused"), name
        entry["kind"] = kind
        if why:
            entry["why"] = why
        if historical:
            entry["python_did"] = historical
        out.append(entry)
    assert not set(KIND) - {case[0] for case in CASES}, "a kind is given for a case that is not there"
    head = {"python": sys.version.split()[0], "cases": len(out)}
    return "[" + json.dumps(head) + ",\n" + ",\n".join(json.dumps(e, ensure_ascii=True, sort_keys=True) for e in out) + "\n]\n"


def main() -> int:
    text = record()
    out = ROOT / "crates/ws/tests/fixtures/phase2/registry_reference.json"
    if "--check" in sys.argv[1:]:
        kept = out.read_text(encoding="utf-8") if out.is_file() else ""
        # (The first line names the Python that wrote the record: any 3.11+ writes the same cases.)
        same = kept.split("\n", 1)[1:] == text.split("\n", 1)[1:]
        print("the record is what this Python writes" if same else "the record differs from what this Python writes")
        return 0 if same else 1
    out.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(CASES)} cases -> {out.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
