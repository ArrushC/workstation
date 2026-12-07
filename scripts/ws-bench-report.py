#!/usr/bin/env python3
"""Turn scripts/ws-bench.sh (or ws-bench.ps1) results into a table.

    ws-bench-report.py <dir> [<dir> ...]

Each `<label>@<case>@<side>.json` is one hyperfine result (`@` cannot occur in a label or a
case name, so the three parts are never confused). Rows are cases, columns are
`<label> <side>`, cells are `mean ± standard deviation` in milliseconds. With exactly two
columns for a case the ratio of the first to the second is added. Parts (`<label>@part@…`)
and the number of times each side started mise are listed after the table. Markdown.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path


def result(path: Path) -> tuple[float, float, int]:
    summary = json.loads(path.read_text(encoding="utf-8"))["results"][0]
    wall = summary["summary"]["time_wall_clock"] if "summary" in summary else {
        "mean": summary["mean"], "stddev": summary.get("stddev") or 0.0, "count": len(summary.get("times", []))}
    return wall["mean"] * 1000, (wall.get("stddev") or 0.0) * 1000, int(wall.get("count", 0))


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__, file=sys.stderr)
        return 2
    cases: dict[str, dict[str, tuple[float, float, int]]] = {}
    parts: dict[str, tuple[float, float, int]] = {}
    calls: dict[str, list[str]] = {}
    hosts: list[str] = []
    for directory in map(Path, argv):
        if not directory.is_dir():
            print(f"ws-bench-report: {directory} is not a directory", file=sys.stderr)
            return 2
        for host in sorted(directory.glob("*@host.txt")):
            hosts.append(host.read_text(encoding="utf-8").strip())
        for path in sorted(directory.glob("*.json")):
            fields = path.stem.split("@")
            if len(fields) != 3:
                print(f"ws-bench-report: {path.name} is not <label>@<case>@<side>.json", file=sys.stderr)
                return 2
            label, case, side = fields
            column = f"{label} {side}"
            store = parts if case == "part" else cases.setdefault(case, {})
            if column in store:
                print(f"ws-bench-report: {case} has {column} twice", file=sys.stderr)
                return 2
            store[column] = result(path)
        for path in sorted(directory.glob("*.mise-calls")):
            calls[path.name[: -len(".mise-calls")].replace("@", " ")] = path.read_text(encoding="utf-8").splitlines()
    if not cases and not parts:
        print("ws-bench-report: no results found", file=sys.stderr)
        return 1
    for host in hosts:
        print("```\n" + host + "\n```\n")
    columns = sorted({column for sides in cases.values() for column in sides})
    cell = lambda r: "n/a" if r is None else f"{r[0]:.1f} ± {r[1]:.1f}"  # noqa: E731
    print("| Case | " + " | ".join(columns) + " | first / second |")
    print("|---|" + "---|" * (len(columns) + 1))
    for case in sorted(cases):
        sides = cases[case]
        have = [c for c in columns if c in sides]
        ratio = f"{sides[have[0]][0] / sides[have[1]][0]:.2f}x" if len(have) == 2 and sides[have[1]][0] else ""
        print(f"| `{case}` | " + " | ".join(cell(sides.get(c)) for c in columns) + f" | {ratio} |")
    if parts:
        print("\n| Part | ms |\n|---|---|")
        for name in sorted(parts):
            print(f"| {name} | {cell(parts[name])} |")
    if calls:
        print("\n| Run | mise started | for |\n|---|---|---|")
        for name in sorted(calls):
            what = "; ".join(" ".join(line.split()[2:6]) if line.startswith("-C ") else line for line in calls[name])
            print(f"| {name} | {len(calls[name])} | {what} |")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
