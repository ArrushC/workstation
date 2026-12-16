"""What the Python's parser of `ws resume` answers, for many command lines
(tests/resume_reference.rs, stage 2.6b step 0). Usage: python -I -B resume_args.py <scripts/ws>

Each command line is given to `resume.main`, with `argparse`'s `parse_args` wrapped so that
it parses as it always does and then stops the command before anything else of it runs:
what is recorded is what argparse decided (the namespace), or how it ended (its exit status
and what it printed: usage, help, an error). Nothing `resume` does after parsing (a project
resolved, a note written, the registry read, a workspace opened, a picker shown) can run.

Printed: one JSON document in the form of `fixtures/phase2/records_args.json` (stage 2.5)
and `tools_args.json` (stage 2.6a): the outcomes listed once each, one a line, and every
case (`[command, words, outcome]`) naming its outcome by number, one a line. Help and
errors are at 80 columns.
"""
import argparse
import contextlib
import io
import itertools
import json
import os
import sys

# UTF-8 whatever the console's code page (a Windows runner's is cp1252), and `\n` alone.
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
os.environ["COLUMNS"] = "80"
os.environ.pop("LINES", None)
sys.path.insert(0, sys.argv[1])

from wslib import resume  # noqa: E402


class Parsed(Exception):
    """Raised by the wrapped `parse_args` with the namespace it made."""


ORIGINAL = argparse.ArgumentParser.parse_args


def stop_after_parsing(self, args=None, namespace=None):
    raise Parsed(vars(ORIGINAL(self, args, namespace)))


argparse.ArgumentParser.parse_args = stop_after_parsing


def outcome(argv):
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            resume.main(argv)
    except Parsed as parsed:
        found = {"parsed": parsed.args[0]}
        # (argparse prints nothing when it parses; were it ever to, it is kept.)
        if out.getvalue() or err.getvalue():
            found.update(stdout=out.getvalue(), stderr=err.getvalue())
        return found
    except SystemExit as ended:
        return {"exit": ended.code, "stdout": out.getvalue(), "stderr": err.getvalue()}
    raise AssertionError(f"{argv!r}: the command went on without parsing")


# Each option whole and by its prefixes, `--` and the words that look like options, values
# given with `=` (empty, text, to a flag that takes none), a negative number, an empty word,
# a word that is only a dash, a word with a space, and words that are not ASCII.
WORDS = ["--list", "--json", "--note", "--cd", "--tab", "-h", "--help", "--", "x", "-x", "", "-",
         "--l", "--j", "--n", "--no", "--c", "--t", "--he", "--note=", "--note=n", "--cd=1", "-1",
         "café", "x y"]
FIRST = ["--note", "--n", "x", "--", "--list", "--json", "--cd", "--tab"]
TAIL = ["--note", "x", "--", "-x", "", "-1", "--json", "--cd", "café", "-h"]
# Longer lines: every option at once, an option repeated with two values, words after `--`,
# a supplementary-plane character, a line break and a tab inside a word.
MORE = [
    ["--list", "--json", "--cd", "--tab", "x"],
    ["x", "--list", "--json", "--cd", "--tab"],
    ["--note", "a", "--note", "b"],
    ["--note", "", "--json"],
    ["--note", "\U0001f600", "x"],
    ["--note=two\nlines", "x"],
    ["--note", "a\tb", "--", "-y"],
    ["--", "--note", "x"],
    ["--", "x", "y"],
    ["--", "-x"],
    ["--", ""],
    ["--json", "--json", "--json"],
    ["--cd", "--cd", "--tab", "--tab"],
    ["-hx"],
    ["--help", "--note"],
    ["--note", "--help"],
    ["--note", "-h"],
    ["--note", "-1"],
    ["--note", "--"],
    ["--li", "--js", "--not", "n"],
    ["--lis=1"],
    ["--ta=x"],
    ["--List"],
    ["-l"],
    ["--note", "x", "y", "z"],
]


def lines():
    """Every line of up to two words; of three, those beginning with one of FIRST; then MORE."""
    for n in range(3):
        yield from itertools.product(WORDS, repeat=n)
    for first in FIRST:
        for rest in itertools.product(TAIL, repeat=2):
            yield (first, *rest)
    yield from MORE


outcomes, index, cases = [], {}, []
for words in lines():
    argv = list(words)
    found = outcome(argv)
    key = json.dumps(found, sort_keys=True)
    if key not in index:
        index[key] = len(outcomes)
        outcomes.append(found)
    cases.append(["resume", argv, index[key]])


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
