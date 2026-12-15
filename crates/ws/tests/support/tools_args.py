"""What the Python's parsers of `ws backup` and `ws debug` answer, for many command lines
(tests/tools_reference.rs, stage 2.6a step 0). Usage: python -I -B tools_args.py <scripts/ws>

Each command line is given to the command's own `main`, with `argparse`'s `parse_args`
wrapped so that it parses as it always does and then stops the command before anything
else of it runs: what is recorded is what argparse decided (the namespace), or how it
ended (its exit status and what it printed: usage, help, an error). Nothing a command
does after parsing (a configuration read, a tool started, a file written) can run.
`ws services` has no parser (only a check of its first word), and is in the transcripts.

Printed: one JSON document in the form of `fixtures/phase2/records_args.json` (stage 2.5):
the outcomes listed once each, one a line, and every case (`[command, words, outcome]`)
naming its outcome by number, one a line. Help and errors are at 80 columns.
"""
import argparse
import contextlib
import io
import itertools
import json
import os
import sys

os.environ["COLUMNS"] = "80"
os.environ.pop("LINES", None)
sys.path.insert(0, sys.argv[1])

from wslib import backup, workflows  # noqa: E402


class Parsed(Exception):
    """Raised by the wrapped `parse_args` with the namespace it made."""


ORIGINAL = argparse.ArgumentParser.parse_args


def stop_after_parsing(self, args=None, namespace=None):
    raise Parsed(vars(ORIGINAL(self, args, namespace)))


argparse.ArgumentParser.parse_args = stop_after_parsing


def outcome(main, argv):
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            main(argv)
    except Parsed as parsed:
        found = {"parsed": parsed.args[0]}
        # (argparse prints nothing when it parses; were it ever to, it is kept.)
        if out.getvalue() or err.getvalue():
            found.update(stdout=out.getvalue(), stderr=err.getvalue())
        return found
    except SystemExit as ended:
        return {"exit": ended.code, "stdout": out.getvalue(), "stderr": err.getvalue()}
    raise AssertionError(f"{argv!r}: the command went on without parsing")


BACKUP = ["config", "init", "run", "snapshots", "ls", "restore", "check", "verify", "--dry-run",
          "--dry", "--json", "--target", "--target=t", "--include", "--include=p", "--read-data",
          "--read", "-h", "--help", "--", "-x", "x", "latest", "snap", "", "snapshot", "-"]
DEBUG = ["check", "record", "replay", "--", "-h", "--help", "-x", "x", "-a", "prog", "--flag",
         "", "-", "rec"]


def lines(words, most):
    for n in range(most + 1):
        yield from itertools.product(words, repeat=n)


def backup_lines():
    """Every line of up to two words; of three, those beginning with a subcommand."""
    yield from lines(BACKUP, 2)
    for first in BACKUP[:8]:
        for rest in itertools.product(BACKUP, repeat=2):
            yield (first, *rest)


DEBUG_TAIL = ["--", "-h", "-x", "x", "-a", "prog", "--flag", ""]


def debug_lines():
    """Every line of up to three words; of four, those beginning with an action."""
    yield from lines(DEBUG, 3)
    for first in ("check", "record", "replay"):
        for rest in itertools.product(DEBUG_TAIL, repeat=3):
            yield (first, *rest)


outcomes, index, cases = [], {}, []
for command, main, generated in (
    ("backup", backup.main, backup_lines()),
    ("debug", lambda argv: workflows.main(argv, command="debug"), debug_lines()),
):
    for words in generated:
        argv = list(words)
        found = outcome(main, argv)
        key = json.dumps(found, sort_keys=True)
        if key not in index:
            index[key] = len(outcomes)
            outcomes.append(found)
        cases.append([command, argv, index[key]])


def one(value):
    return json.dumps(value, ensure_ascii=False)


print("{")
print(f'  "python": "{sys.version_info[0]}.{sys.version_info[1]}",')
print('  "columns": 80,')
print('  "outcomes": [')
print(",\n".join("    " + one(found) for found in outcomes))
print("  ],")
print('  "cases": [')
print(",\n".join("    " + one(case) for case in cases))
print("  ]")
print("}")
