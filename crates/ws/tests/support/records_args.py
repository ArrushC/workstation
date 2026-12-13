"""What the Python's parsers of `ws runs` and `ws bench` make of a command line
(stage 2.5, step 0): `fixtures/phase2/records_args.json`.

    python records_args.py --write FILE     (the pinned Python only: 3.14)
    python records_args.py --check FILE     (any Python 3.11+)

Each command line is given to the command's own `main`, with `parse_args` watched: what
comes back is the namespace it parsed (and nothing of the command is run), or the exit
status and what it printed (an error, or the help). Nothing is read or written but FILE.

`--check` parses every command line again and compares. What a line parses to, and its
exit status, are compared under any Python; the words printed (messages, usage, help) are
argparse's and change between Python versions, so they are compared only under the Python
that wrote them, and the check says which it did.
"""
import argparse
import contextlib
import io
import itertools
import json
import os
import sys
from pathlib import Path

PINNED = (3, 14)
REPO = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(REPO / "scripts" / "ws"))
os.environ["COLUMNS"] = "80"
os.environ["NO_COLOR"] = "1"
os.environ.pop("FORCE_COLOR", None)
os.environ.pop("PYTHON_COLORS", None)

from wslib import bench, runs  # noqa: E402


class Parsed(Exception):
    pass


_real = argparse.ArgumentParser.parse_args


def _watched(self, args=None, namespace=None):
    raise Parsed(vars(_real(self, args, namespace)))


def outcome(main, argv):
    out, err = io.StringIO(), io.StringIO()
    argparse.ArgumentParser.parse_args = _watched
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            main(list(argv))
    except Parsed as parsed:
        return {"parsed": parsed.args[0]}
    except SystemExit as stop:
        return {"exit": stop.code, "stdout": out.getvalue(), "stderr": err.getvalue()}
    finally:
        argparse.ArgumentParser.parse_args = _real
    raise AssertionError("%r: the command ran" % (argv,))


def lines(first, words, depth):
    for n in range(depth + 1):
        for rest in itertools.product(words, repeat=n):
            yield (*first, *rest)


def cases():
    found = {}

    def add(command, main, argvs):
        for argv in argvs:
            found.setdefault((command, tuple(argv)), main)

    r, b = runs.main, bench.main
    # No action, a word that is no action, and the help.
    add("runs", r, lines((), ["start", "list", "search", "show", "rerun", "frob", "st", "LIST", "", "-h",
                              "--help", "--", "--label", "--json", "-x", "x"], 2))
    add("runs", r, lines(("start",), ["--", "--label", "--label=x", "--lab", "-l", "-h", "--help", "job",
                                       "-x", "--json", "", "x y"], 3))
    add("runs", r, lines(("list",), ["--json", "--js", "--failed", "--fail", "--f", "-h", "--", "q", "",
                                      "-q", "--id", "x y"], 3))
    add("runs", r, lines(("search",), ["--id", "--id=p", "--i", "-h", "--", "text", "", "-t", "latest",
                                        "--json", "p"], 3))
    for action in ("show", "rerun"):
        add("runs", r, lines((action,), ["latest", "x", "", "-x", "--", "-h", "--id", "--json", "-1"], 3))
    add("bench", b, lines((), ["run", "list", "compare", "frob", "ru", "", "-h", "--help", "--", "--runs",
                               "--json", "x"], 2))
    add("bench", b, lines(("run",), ["--runs", "--runs=3", "--warmup", "--warmup=0", "--label", "--label=x",
                                      "--r", "--w", "-h", "--", "cmd", "3", "-1", "x", "", "1.5", "0x10",
                                      " 7 ", "1_0", "+2"], 3))
    add("bench", b, lines(("list",), ["--json", "--js", "-h", "--", "x", "", "--failed"], 3))
    add("bench", b, lines(("compare",), ["--allow-mismatch", "--allow", "--a", "-h", "--", "a", "b", "c", "",
                                          "latest", "-x"], 3))
    return found


def record():
    outcomes, index, rows = [], {}, []
    for (command, argv), main in cases().items():
        got = outcome(main, argv)
        key = json.dumps(got, sort_keys=True)
        if key not in index:
            index[key] = len(outcomes)
            outcomes.append(got)
        rows.append([command, list(argv), index[key]])
    return {"python": "%d.%d" % sys.version_info[:2], "columns": 80, "outcomes": outcomes, "cases": rows}


def dump(doc):
    head = {k: v for k, v in doc.items() if k not in ("outcomes", "cases")}
    text = ["{"]
    for key, value in head.items():
        text.append("  %s: %s," % (json.dumps(key), json.dumps(value)))
    text.append('  "outcomes": [')
    text.append(",\n".join("    " + json.dumps(o, ensure_ascii=True) for o in doc["outcomes"]))
    text.append("  ],")
    text.append('  "cases": [')
    text.append(",\n".join("    " + json.dumps(c, ensure_ascii=True) for c in doc["cases"]))
    text.append("  ]")
    text.append("}")
    return "\n".join(text) + "\n"


def main(argv):
    if len(argv) != 2 or argv[0] not in ("--write", "--check"):
        sys.exit(__doc__)
    path = Path(argv[1])
    if argv[0] == "--write":
        if sys.version_info[:2] != PINNED:
            sys.exit("records_args: written only by Python %d.%d (this is %d.%d)" % (*PINNED, *sys.version_info[:2]))
        path.write_text(dump(record()), encoding="utf-8", newline="\n")
        return 0
    kept = json.loads(path.read_text(encoding="utf-8"))
    words = kept["python"] == "%d.%d" % sys.version_info[:2]
    known = cases()
    if len(known) != len(kept["cases"]):
        sys.exit("records_args: %d command lines here, %d in the record" % (len(known), len(kept["cases"])))
    wrong = []
    for command, argv, at in kept["cases"]:
        main_of = known.get((command, tuple(argv)))
        if main_of is None:
            wrong.append("%s %r: not a case any more" % (command, argv))
            continue
        want, got = kept["outcomes"][at], outcome(main_of, argv)
        if not words:
            want = {k: v for k, v in want.items() if k in ("parsed", "exit")}
            got = {k: v for k, v in got.items() if k in ("parsed", "exit")}
        if want != got:
            wrong.append("ws %s %r:\n  record: %r\n  now:    %r" % (command, argv, want, got))
    if wrong:
        sys.exit("records_args: %d of %d differ\n%s" % (len(wrong), len(kept["cases"]), "\n".join(wrong[:20])))
    print("records_args: %d command lines, %d outcomes; %s" % (
        len(kept["cases"]), len(kept["outcomes"]),
        "namespaces, statuses and words compared" if words else
        "namespaces and statuses compared; the words are Python %s's and this is %d.%d: not compared" % (
            kept["python"], *sys.version_info[:2])))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
