"""Record what the Python's `ws open` parser answered for command lines the big record
(`open_args.json`) does not hold: clusters of one-letter options, values that need quoting
in the message, digits of other scripts, characters `repr` escapes.

    python open_args_beyond.py <scripts/ws> <fixture.json>   # prints the fixture anew

It reads the command lines from the fixture it is given and asks `wslib.cli._open_parser`
for each. That parser was removed at stage 2.4c (the binary's is the only one from 0.1.16):
this ran last against the tree before that, under the pinned Python 3.14 at 80 columns,
and `fixtures/phase2/open_args_beyond.json` is what it wrote. It is kept as the record's
provenance; it cannot run against a later tree.
"""

import contextlib
import io
import json
import os
import sys


def main() -> int:
    sys.path.insert(0, sys.argv[1])
    os.environ["COLUMNS"] = "80"
    os.environ["NO_COLOR"] = "1"
    from wslib.cli import _open_parser  # gone from 2.4c on: see above

    cases = json.load(open(sys.argv[2], encoding="utf-8"))
    out = []
    for case in cases:
        argv = case["argv"]
        o, e = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(o), contextlib.redirect_stderr(e):
            try:
                a = _open_parser().parse_args(argv)
                answer = [a.project, a.layout, a.editor, a.run, a.cd, a.tab, a.list, a.names, a.prefs, a.preview]
            except SystemExit as stop:
                answer = "help" if stop.code == 0 else e.getvalue().rsplit("ws open: error: ", 1)[1].rstrip("\n")
        out.append({"argv": argv, "answer": answer})
    sys.stdout.write(json.dumps(out, ensure_ascii=True, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
