"""From the artifacts of all runners to the tables of design.md, section 5, and its criteria.

analyse.py [--runners 40] [--go-on] [--gaps 20] <directory>

The directory holds an artifact (what run.sh wrote) in each of its directories. Only runs of the
matrix (`repeated`) are counted. The pilot's natural runs and the injected cases are shown apart,
and a file in which something was injected is never counted.

Exit 2: a runner, a run or a mapping is missing (or something is there twice, or is not of the
same programs), and no table is made. With --go-on the tables are made of what there is, and what
is missing is named above them and beside the result.

Standard library only.
"""

import argparse
import json
import re
import statistics
import sys
from math import comb
from pathlib import Path

VERSIONS = ("now", "old")
KINDS = ("recorded", "raw")
# Section 4's table: a runner's six places, by (runner - 1) mod 8. (n o: raw; N O: recorded.)
ORDER = ("no NOON", "on ONNO", "NOON on", "ONNO no", "no ONNO", "on NOON", "NOON no", "ONNO on")
LETTER = {
    "N": ("now", "recorded"),
    "O": ("old", "recorded"),
    "n": ("now-raw", "raw"),
    "o": ("old-raw", "raw"),
}
CASES = ("e0", "e1", "e2", "e3", "e4", "e5", "e6")
RAW_READS = re.compile(
    r"^t-matrix: T7: (\d+) reads meanwhile: (\d+) whole, (\d+) found no file, (\d+) refused",
    re.MULTILINE,
)
EVIDENCE = re.compile(r"^(INJECTED )?gap-evidence: (\S+) (.*)$")


def order_of(runner):
    """The six runs of a runner as the design has them: version (as in the files) and kind."""
    return [LETTER[letter] for letter in ORDER[(runner - 1) % 8] if letter != " "]


def table_of(path):
    """A file of names and values with a tab between them."""
    pairs = (line.split("\t", 1) for line in path.read_text(encoding="utf-8").splitlines())
    return {pair[0]: pair[1] for pair in pairs if len(pair) == 2}


class Evidence:
    """What a test wrote down: its lines by name."""

    def __init__(self, path):
        self.lines = {}
        self.injected = False
        self.judgement = None
        self.there = path.is_file()
        if not self.there:
            return
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            self.injected = self.injected or line.startswith("INJECTED")
            found = EVIDENCE.match(line)
            if not found:
                continue
            _, what, rest = found.groups()
            if what == "judgement":
                self.judgement = rest
                continue
            try:
                value = json.loads(rest)
            except ValueError:
                continue  # (A line cut short: the run did not end by itself.)
            self.lines.setdefault(what, []).append(value)

    def one(self, what):
        found = self.lines.get(what, [])
        return found[0] if found else None

    def all(self, what):
        return self.lines.get(what, [])

    @property
    def complete(self):
        return "complete" in self.lines


class Run:
    """One natural run: what it came to."""

    def __init__(self, where, runner, place, version, kind, status):
        self.runner, self.place, self.kind, self.status = runner, place, kind, status
        self.version = version.removesuffix("-raw")
        self.name = f"{where.name}: {place} {version} {kind}"
        base = where / f"{place}.{version}.{kind}"
        self.none = None  # why there is no result
        self.missing = []  # what should be in a run with a result and is not
        self.injected = False
        self.reads = self.absent = self.refused = None
        self.gaps, self.attempts, self.refusals = [], [], []
        self.lost = []  # entries that were written and are missing at the end
        self.unsure = None  # why that cannot be said
        self.back = None  # missing at the first look at the end, and there at a later one
        self.notes = []
        output = Path(f"{base}.out.txt")
        self.output = (
            output.read_text(encoding="utf-8", errors="replace") if output.is_file() else None
        )
        if self.output is None:
            self.missing.append(f"{self.name}: its output")
            return
        self.injected = any(line.startswith("INJECTED") for line in self.output.splitlines())
        if kind == "recorded":
            self.recorded(Evidence(Path(f"{base}.evidence.txt")), where)
        else:
            self.raw()

    @property
    def affected(self):
        """At least one read found no file. None: not known."""
        return None if self.none or self.absent is None else self.absent > 0

    def last_words(self):
        said = [line for line in self.output.splitlines() if "panicked at" in line or "timed" in line]
        return said[0].strip() if said else "it says nothing of itself"

    def ended_otherwise(self):
        """Another end than the test's own (0) or its own assertion's (101)."""
        return self.status not in (0, 101)

    def recorded(self, evidence, where):
        self.injected = self.injected or evidence.injected
        if self.injected:
            return
        if self.ended_otherwise() or not evidence.complete:
            self.none = f"it ended with {self.status}: {self.last_words()}"
            return
        for what in ("run", "reads", "replacements", "opens", "records", "control-3"):
            if evidence.one(what) is None:
                self.missing.append(f"{self.name}: its line `{what}`")
        for what in ("mapping-expected", "mapping-there"):
            if evidence.one(what) is None:
                self.missing.append(f"{self.name}: a mapping (`{what}`)")
        if self.missing:
            return
        reads = evidence.one("reads")
        self.reads, self.absent, self.refused = reads["reads"], reads["absent"], reads["refused"]
        self.gaps, self.refusals = evidence.all("gap"), evidence.all("refusal")
        self.attempts = [
            {**line["line"], "of": line["of"]}
            for line in evidence.all("writer")
            if line["line"].get("what") == "attempt"
        ]
        if len(self.gaps) != reads["gaps"] or sum(gap["reads"] for gap in self.gaps) != self.absent:
            self.missing.append(f"{self.name}: some of its gaps")
        self.programs(evidence.one("run"), where)
        if not evidence.one("control-3")["holds"]:
            self.missing.append(f"{self.name}: control 3 does not hold")
        if not evidence.one("records")["whole"]:
            self.notes.append("not every writer's record is there")
        for what in ("replacements", "opens"):
            failed = evidence.one(what)["failed"]
            if failed:
                self.notes.append(f"{len(failed)} {what} failed, the first: {failed[0]}")
        self.at_the_end(evidence)

    def programs(self, run, where):
        """That it is the version it is said to be, by the path that its program knows."""
        table = where / "programs.tsv"
        if not table.is_file():
            return  # (Named as missing with the runner.)
        for line in table.read_text(encoding="utf-8").splitlines():
            version, role, path, cwd = line.split("\t")
            if version != self.version:
                continue
            if role == "ws" and run["ws"] != path or role == "test" and run["tree"] != cwd:
                self.missing.append(f"{self.name}: it is of another program: {run['tree']}")

    def at_the_end(self, evidence):
        expected = evidence.one("mapping-expected")["entries"]
        first = evidence.one("mapping-there")
        last = evidence.one("mapping-there-later") or first
        opens = evidence.one("opens")["by_word"]
        replaced = evidence.one("replacements")

        def written(name):
            """Whether a writer said that it had written this entry."""
            if name in ("wa-000000", "wb-000000"):
                return replaced[name] > 0
            word = {"alpha": "alpha", "beta": "beta"}.get(name.rpartition("-")[0])
            return word is None or opens.get(f"ws open --cd -- {word}", 0) > 0

        def without(there):
            return [
                name
                for name, path in expected.items()
                if there["entries"].get(name) != path and written(name)
            ]

        if last["state"] == "refused":
            self.unsure = f"the registry could not be read whole at the end: {last.get('why')}"
            return
        self.lost = without(last)
        if without(first) and not self.lost:
            self.back = f"at the first look at the end: {first['state']}; whole at a later one"

    def raw(self):
        """T7's own output. It has no look at the mapping that it prints: what it says of the end
        is which of its assertions failed."""
        if self.injected:
            return
        found = RAW_READS.search(self.output)
        whole = "the registry is not whole" in self.output
        there = "the registry is there" in self.output
        if self.ended_otherwise() or not found:
            self.none = f"it ended with {self.status}: {self.last_words()}"
            if self.status == 101 and (whole or there):
                self.unsure = "its one look at the end found no whole registry (before it printed)"
            return
        self.reads, _, self.absent, self.refused = map(int, found.groups())
        if self.status == 0:
            return
        # Its assertions stop at the first one that fails, and the entries come last.
        if re.search(r"left: None\s+right: Some\(\s*Some\(", self.output):
            self.lost = ["(one that T7 looks for: see its output)"]
        else:
            self.unsure = "an earlier assertion failed, so it did not compare the entries"


class Runner:
    """One artifact."""

    def __init__(self, where):
        self.where = where
        self.about = table_of(where / "runner.tsv")
        self.mode = self.about.get("mode")
        self.number = int(self.about.get("runner", "0"))
        self.missing = []
        self.fails = []
        self.runs = []
        self.cases = []
        self.not_counted = []
        if "ended" not in self.about:
            self.missing.append(f"{where.name}: it did not come to its end")
        for name in ("programs.tsv", "manifest.json", "runs.tsv"):
            if not (where / name).is_file():
                self.missing.append(f"{where.name}: {name}")
        self.manifest = (
            (where / "manifest.json").read_bytes() if (where / "manifest.json").is_file() else None
        )
        rows = []
        if (where / "runs.tsv").is_file():
            lines = (where / "runs.tsv").read_text(encoding="utf-8").splitlines()[1:]
            rows = [line.split("\t") for line in lines]
        named = set()
        for place, version, kind, status, _ in rows:
            named.add(f"{place}.{version}.{kind}")
            if kind in KINDS:
                self.runs.append(Run(where, self.number, place, version, kind, int(status)))
            elif kind.startswith("control"):
                self.control(place, version, kind, int(status))
            else:
                evidence = Evidence(where / f"{place}.{version}.{kind}.evidence.txt")
                self.cases.append((place, version, kind, evidence))
        # A file with something injected in it, wherever it lies and whatever it is called.
        for path in sorted(where.rglob("*.txt")):
            base = path.name.removesuffix(".txt").removesuffix(".evidence").removesuffix(".out")
            text = path.read_text(encoding="utf-8", errors="replace")
            if text.startswith("INJECTED") or "\nINJECTED" in text:
                if self.mode == "repeated" or base not in named:
                    self.not_counted.append(f"{where.name}: {path.name}")
        self.injected_runs = [run for run in self.runs if run.injected]
        self.runs = [run for run in self.runs if not run.injected]

    def control(self, place, version, kind, status):
        number = {"control_gap": 1, "control_quiet": 2}[kind]
        evidence = Evidence(self.where / f"{place}.{version}.{kind}.evidence.txt")
        said = evidence.one(f"control-{number}")
        if status != 0 or not said or not said["holds"]:
            why = "; ".join(said["why"]) if said else "it says nothing"
            self.fails.append(f"control {number} with {version} (exit {status}): {why}")

    def as_the_design(self):
        """That a runner of the matrix has its six runs, in its order, and its four controls."""
        have = [(run.place, f"{run.version}{'-raw' if run.kind == 'raw' else ''}", run.kind)
                for run in self.runs]
        for place, (version, kind) in enumerate(order_of(self.number), 1):
            wanted = (f"place-{place}", version, kind)
            if have.count(wanted) != 1:
                self.missing.append(f"{self.where.name}: the run {' '.join(wanted)}")
        for extra in have:
            place = extra[0].removeprefix("place-")
            row = order_of(self.number)
            if not place.isdigit() or not 1 <= int(place) <= 6 or row[int(place) - 1] != extra[1:]:
                self.missing.append(f"{self.where.name}: {' '.join(extra)} is not in its row")
        for number, kind in ((1, "control_gap"), (2, "control_quiet")):
            for version in VERSIONS:
                if not (self.where / f"control-{number}.{version}.{kind}.evidence.txt").is_file():
                    self.missing.append(f"{self.where.name}: control {number} with {version}")


def exact(more, fewer):
    """McNemar's exact test: of `more + fewer` discordant runners, at least `more` on one side
    by an even chance; and the two-sided value."""
    pairs = more + fewer
    if pairs == 0:
        return 1.0, 1.0
    one = sum(comb(pairs, k) for k in range(more, pairs + 1)) / 2**pairs
    other = sum(comb(pairs, k) for k in range(0, more + 1)) / 2**pairs
    return one, min(1.0, 2 * min(one, other))


def paired(runners, kind):
    """For each runner and version: affected, not, or None (not known: a run without a result and
    no other one that is affected)."""
    pairs = {}
    for runner in runners:
        states = {}
        for version in VERSIONS:
            seen = [r.affected for r in runner.runs if r.kind == kind and r.version == version]
            states[version] = (
                True if True in seen else None if None in seen or not seen else False
            )
        pairs[runner.number] = states
    return pairs


def overlaps(gap, attempts):
    """The attempts that overlap a gap in time: from the start of its first read to the end of
    its last one (what was missing lies between those)."""
    return [
        attempt
        for attempt in attempts
        if attempt["start"] <= gap["last_end"] and attempt["end"] >= gap["first_start"]
    ]


def shows_it(gap, attempt):
    """Whether what was recorded shows that this attempt took the name away: it failed, right
    after it its own look found the target's name gone and the temporary file there, and the name
    was seen before it (the read before the gap found a whole file, and no read had found nothing
    when the attempt began)."""
    return (
        not attempt["ok"]
        and attempt.get("to_there") is False
        and attempt.get("from_there") is True
        and gap.get("before_was") == "whole"
        and attempt["start"] <= gap["first_end"]
    )


def percent(value):
    return f"{100 * value:.1f}%"


class Report:
    def __init__(self, runners, others, wanted, gaps):
        self.all, self.others, self.wanted, self.most_gaps = runners, others, wanted, gaps
        self.excluded = [runner for runner in runners if runner.fails]
        self.valid = [runner for runner in runners if not runner.fails]
        self.runs = [run for runner in self.valid for run in runner.runs]
        self.p = {}
        self.only = {}
        self.any = {}

    def of(self, version, kind):
        return [run for run in self.runs if run.version == version and run.kind == kind]

    def print(self):
        self.what_there_is()
        self.counts()
        self.runners()
        self.gaps()
        self.ends()
        self.recorder()
        self.criteria()
        self.apart()

    def what_there_is(self):
        print("== What there is ==")
        print(f"runners: {len(self.all)} of {self.wanted}; with every control: {len(self.valid)}")
        for runner in self.excluded:
            print(f"  gives no result at all: {runner.where.name}: {'; '.join(runner.fails)}")
        images = {}
        for runner in self.all:
            images.setdefault(runner.about.get("image", "unknown"), []).append(runner.number)
        for image, numbers in sorted(images.items()):
            print(f"  image {image}: {len(numbers)} runners")
        none = [run for run in self.runs if run.none]
        print(f"runs without a result: {len(none)}")
        for run in none:
            print(f"  no result: {run.name}: {run.none}")
        for runner in self.all:
            for name in runner.not_counted:
                print(f"  not counted, something was injected in it: {name}")
        for run in self.runs:
            for note in run.notes:
                print(f"  {run.name}: {note}")
            if run.refused:
                steps = sorted({
                    f"{step} (error {raw})"
                    for row in run.refusals for step in row["steps"] for raw in row["errors"]
                })
                print(f"  {run.name}: {run.refused} reads were refused, not counted as reads "
                      f"without a file: {', '.join(steps) or 'the raw program does not say why'}")

    def counts(self):
        print("\n== Four counts, never mixed: (a) reads, (b) gaps, (c) runs, (d) runners ==")
        print(f"{'':16}{'(a) reads without a file':>30}{'(b) gaps':>10}"
              f"{'(c) affected runs':>20}{'(d) affected runners':>22}")
        for kind in KINDS:
            pairs = paired(self.valid, kind)
            for version in VERSIONS:
                runs = [run for run in self.of(version, kind) if run.affected is not None]
                known = [state[version] for state in pairs.values() if state[version] is not None]
                absent, reads = sum(r.absent for r in runs), sum(r.reads for r in runs)
                gaps = str(sum(len(r.gaps) for r in runs)) if kind == "recorded" else "not seen"
                affected = sum(r.affected for r in runs)
                print(f"{version + ', ' + kind:16}{f'{absent} of {reads}':>30}{gaps:>10}"
                      f"{f'{affected} of {len(runs)}':>20}{f'{sum(known)} of {len(known)}':>22}")
        print("Reads in one gap, and gaps on one runner, hang together: they are described here, "
              "and never counted as independent.")

    def runners(self):
        print("\n== The comparison: the runner is the unit ==")
        for kind in KINDS:
            pairs = paired(self.valid, kind)
            known = {n: s for n, s in pairs.items() if None not in s.values()}
            both = [n for n, s in known.items() if s["now"] and s["old"]]
            now = [n for n, s in known.items() if s["now"] and not s["old"]]
            old = [n for n, s in known.items() if s["old"] and not s["now"]]
            one, two = exact(len(now), len(old))
            self.p[kind], self.only[kind] = one, (now, old)
            self.any[kind] = {v: [n for n, s in pairs.items() if s[v]] for v in VERSIONS}
            print(f"{kind}: {len(known)} runners compared; affected with both {len(both)} {both}, "
                  f"with `now` alone {len(now)} {now}, with `old` alone {len(old)} {old}, "
                  f"with neither {len(known) - len(both) - len(now) - len(old)}")
            print(f"  exact test on the {len(now) + len(old)} discordant runners "
                  f"({len(now)} to {len(old)}): one-sided (`now` more than `old`) p = {one:.4f}; "
                  f"two-sided p = {two:.4f}")
            for number in sorted(set(pairs) - set(known)):
                print(f"  not compared: runner {number}: a run without a result leaves open "
                      f"whether it is affected ({pairs[number]})")

    def gaps(self):
        print("\n== Gaps, and the attempts that overlap them in time ==")
        runs = [run for run in self.runs if run.gaps]
        if not runs:
            print("no gap in any recorded run")
            return
        for run in runs:
            tally = {"a failed attempt": 0, "only successful ones": 0, "none": 0}
            shown = 0
            print(f"{run.name}: {len(run.gaps)} gaps, {run.absent} reads")
            for number, gap in enumerate(run.gaps, 1):
                over = overlaps(gap, run.attempts)
                failed = [attempt for attempt in over if not attempt["ok"]]
                by = [attempt for attempt in failed if shows_it(gap, attempt)]
                shown += bool(by)
                kind = "a failed attempt" if failed else "only successful ones" if over else "none"
                tally[kind] += 1
                if number <= self.most_gaps:
                    self.gap(run, number, gap, over, by)
            if len(run.gaps) > self.most_gaps:
                print(f"  ({len(run.gaps) - self.most_gaps} more gaps: --gaps shows them)")
            print("  overlapped by: " + ", ".join(f"{k}: {n}" for k, n in tally.items()))
            print(f"  gaps for which the record shows that a failed attempt took the name away: "
                  f"{shown}")
        print("An overlap is association. That a call made a gap is only said where its own look "
              "shows it.")

    def gap(self, run, number, gap, over, by):
        long = (gap["last_start"] - gap["first_end"]) / 1e6
        most = (gap["last_end"] - gap["first_start"]) / 1e6
        print(f"  gap {number}: {gap['reads']} reads, at least {max(0.0, long):.3f} ms and at most "
              f"{most:.3f} ms between its first and its last read; steps {gap['steps']}, "
              f"raw errors {gap['errors']}")
        for look in gap["names"]:
            print(f"    names after {(look['begin'] - gap['first_end']) / 1e6:.3f} ms: "
                  f"{look['names']}")
        for attempt in over:
            what = "ok" if attempt["ok"] else (
                f"error {attempt['error']}, right after it the registry's name there: "
                f"{attempt['to_there']}, the temporary file there: {attempt['from_there']}"
            )
            sure = " <- shown: it took the name away" if attempt in by else ""
            print(f"    overlaps: attempt {attempt['attempt']} of rename {attempt['rename']} of "
                  f"{attempt['of']} (pid {attempt['pid']}), from "
                  f"{(attempt['start'] - gap['first_start']) / 1e6:+.3f} ms for "
                  f"{(attempt['end'] - attempt['start']) / 1e6:.3f} ms: {what}{sure}")
        if not over:
            earlier = [a for a in run.attempts if a["end"] < gap["first_start"]]
            if earlier:
                last = max(earlier, key=lambda attempt: attempt["end"])
                print(f"    overlaps none; the last one before it ended "
                      f"{(gap['first_start'] - last['end']) / 1e6:.3f} ms earlier: "
                      f"{'ok' if last['ok'] else 'error ' + str(last['error'])}, of {last['of']}")

    def ends(self):
        print("\n== The entries at the end ==")
        good = [run for run in self.runs
                if not run.none and not run.lost and not run.unsure and not run.back]
        print(f"every entry there at the end: {len(good)} runs "
              f"({sum(run.kind == 'recorded' for run in good)} recorded)")
        for run in self.runs:
            if run.lost:
                print(f"  LOST: {run.name}: {', '.join(run.lost)}")
            if run.back:
                print(f"  not lost: {run.name}: {run.back}")
            if run.unsure:
                print(f"  not known: {run.name}: {run.unsure}")

    def recorder(self):
        print("\n== The recorder's own effect ==")
        for version in VERSIONS + ("both",):
            ratios = []
            for runner in self.valid:
                reads = {
                    kind: [run.reads for run in runner.runs if run.kind == kind
                           and run.reads and version in (run.version, "both")]
                    for kind in KINDS
                }
                if reads["recorded"] and reads["raw"]:
                    ratios.append(
                        statistics.mean(reads["recorded"]) / statistics.mean(reads["raw"])
                    )
            if ratios:
                print(f"reads of a recorded run to a raw one, {version}: median "
                      f"{statistics.median(ratios):.3f}, from {min(ratios):.3f} to "
                      f"{max(ratios):.3f}, {len(ratios)} runners")
        seen = {
            kind: [run for run in self.runs if run.kind == kind and run.affected is not None]
            for kind in KINDS
        }
        hit = {kind: sum(run.affected for run in runs) for kind, runs in seen.items()}
        print("affected runs: " + ", ".join(
            f"{hit[kind]} of {len(seen[kind])} {kind}" for kind in KINDS))
        if hit["recorded"] and not hit["raw"]:
            print("Gaps came only in recorded runs: the recorder is a possible cause. (There are "
                  "twice as many of those, so that alone does not show it.)")
        elif hit["raw"] and not hit["recorded"]:
            print("Reads without a file came only in raw runs: not caused by the recorder; it may "
                  "have hidden them.")
        elif hit["raw"]:
            print("Both kinds are affected: it comes about without the recorder too.")
        else:
            print("Neither kind is affected: nothing to compare.")

    def criteria(self):
        print("\n== The criteria, fixed beforehand ==")
        lost = [run for run in self.runs if run.lost]
        worse = [kind for kind in KINDS if self.p[kind] <= 0.05]
        old = sorted({n for kind in KINDS for n in self.any[kind]["old"]})
        now = sorted({n for kind in KINDS for n in self.any[kind]["now"]})
        numbers = "; ".join(
            f"{kind}: {len(self.any[kind]['now'])} runners with `now`, "
            f"{len(self.any[kind]['old'])} with `old`, {len(self.only[kind][0])} to "
            f"{len(self.only[kind][1])} discordant, one-sided p = {self.p[kind]:.4f}"
            for kind in KINDS
        )
        holds = []
        if lost:
            holds.append(1)
            print(f"CRITERION 1 HOLDS: entry loss is established: "
                  f"{'; '.join(run.name for run in lost)}. Stop; propose the sequence, with 0.2.1 "
                  "before 0.3.0.")
        if worse:
            holds.append(2)
            print(f"CRITERION 2 HOLDS ({', '.join(worse)}): credible evidence that this branch "
                  f"made it worse ({numbers}). Stop; propose the sequence.")
        if not holds and old:
            holds.append(3)
            print(f"CRITERION 3 HOLDS: runners {old} are affected with `old`: it is in 0.2.0. "
                  f"Whether this branch makes it more frequent is not decided by that ({numbers}).")
        elif not holds and now:
            holds.append(4)
            print(f"CRITERION 4 HOLDS: affected runners with `now` only, {len(now)}: {now}. Not "
                  f"decided, and suspicious; it is not read as clearance ({numbers}).")
            if len(now) >= 5:
                print("  (The design has \"fewer than five\" here. These are five or more over "
                      "recorded and raw runs together, and neither comparison alone comes to "
                      "criterion 2: the design does not say what then.)")
        elif not holds:
            holds.append(5)
            runners = len(self.valid)
            print("CRITERION 5 HOLDS: not reproduced; the cause is unknown.")
            if runners:
                print(f"  (No affected runner of {runners}. If the runners were independent and "
                      "alike, which is not known, that would put the 95% upper bound of a "
                      f"runner's chance at {percent(1 - 0.05 ** (1 / runners))}.)")
        unsure = [run for run in self.runs if run.unsure]
        if unsure and not lost:
            print(f"  But criterion 1 is not answered for {len(unsure)} runs, whose entries at "
                  f"the end are not known: {'; '.join(run.name for run in unsure)}")
        for runner in self.others:
            for run in runner.runs:
                if run.lost:
                    print(f"  And {run.name} lost {', '.join(run.lost)}: it is not among the runs "
                          "counted, but criterion 1 is about any natural run.")
        self.holds = holds

    def apart(self):
        print("\n== Apart: the pilot's natural runs, not among those above ==")
        for runner in self.others:
            for run in runner.runs:
                said = run.none or (f"{run.absent} of {run.reads} reads without a file"
                                    f"{', LOST: ' + ', '.join(run.lost) if run.lost else ''}")
                print(f"{run.name}: {said}")
            for why in runner.fails:
                print(f"{runner.where.name}: DOES NOT HOLD: {why}")
        print("\n== Apart: INJECTED, what `ws` does after a failure that this kit made ==")
        for runner in self.others:
            for place, version, kind, evidence in runner.cases:
                said = evidence.judgement or f"{kind.upper()}: NO RESULT: it wrote none"
                print(f"{runner.where.name}: {place} {version}: {said}")
        print("No injected result says anything about what Windows does.")


def gathered(root, wanted):
    """The artifacts: the matrix's runners, the others, and all that is missing."""
    found = [Runner(path.parent) for path in sorted(root.rglob("runner.tsv"))]
    matrix = [runner for runner in found if runner.mode == "repeated"]
    others = [runner for runner in found if runner.mode != "repeated"]
    missing = []
    numbers = [runner.number for runner in matrix]
    for number in range(1, wanted + 1):
        if numbers.count(number) != 1:
            missing.append(f"runner {number}: {numbers.count(number)} artifacts")
    for number in sorted(set(numbers)):
        if not 1 <= number <= wanted:
            missing.append(f"runner {number} is not one of {wanted}")
    for runner in matrix:
        runner.as_the_design()
    for runner in matrix + others:
        missing += runner.missing
        missing += [line for run in runner.runs for line in run.missing]
    if len({runner.manifest for runner in found if runner.manifest}) > 1:
        missing.append("not all of them had the same programs: there is more than one manifest")
    return matrix, others, missing


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("directory", type=Path)
    parser.add_argument("--runners", type=int, default=40)
    parser.add_argument("--go-on", action="store_true")
    parser.add_argument("--gaps", type=int, default=20, help="gaps shown of one run")
    args = parser.parse_args(argv)
    if not args.directory.is_dir():
        print(f"analyse.py: no directory: {args.directory}", file=sys.stderr)
        return 2
    matrix, others, missing = gathered(args.directory, args.runners)
    if missing:
        print(f"MISSING, or not as the design has it ({len(missing)}):")
        for what in missing:
            print(f"  {what}")
        if not args.go_on:
            print("analyse.py: refused: no table is made of an incomplete matrix (--go-on makes "
                  "one of what there is)")
            return 2
        print("Going on, as asked: everything below is of an INCOMPLETE matrix.\n")
        for runner in matrix:
            runner.runs = [run for run in runner.runs if not run.missing]
    report = Report(matrix, others, args.runners, args.gaps)
    report.print()
    if missing:
        print(f"\nINCOMPLETE: {len(missing)} things are missing (named at the top).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
