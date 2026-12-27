"""analyse.py on made-up artifacts, one for each criterion and for what must not be counted.

test_analyse.py: no arguments. Everything here is made up in a temporary directory: no run of
anything, and no number here was measured. Standard library only.
"""

import contextlib
import importlib.util
import io
import json
import re
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def loaded(name):
    """A module of the kit by its path (an isolated interpreter does not look beside a script)."""
    spec = importlib.util.spec_from_file_location(name, HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


analyse = loaded("analyse")

T0 = 1_800_000_000_000_000_000
MS = 1_000_000
EXPECTED = {
    "seed-000000": "/seed",
    "alpha-aaaaaa": "/world/home/projects/alpha",
    "beta-bbbbbb": "/world/home/projects/beta",
    "wa-000000": "/world/home/elsewhere/wa",
    "wb-000000": "/world/home/elsewhere/wb",
}


def attempt(start, end, ok=True, **more):
    line = {"what": "attempt", "rename": 1, "attempt": 1, "from": "t", "to": "/r", "start": start,
            "end": end, "ok": ok, "pid": 7, **more}
    return {"of": "the writer in the test", "line": line}


def gap(first, last, reads=3, before_was="whole"):
    """A gap whose first read found nothing from `first`, and whose last one did at `last`."""
    return {"first_start": first, "first_end": first + 1000, "last_start": last,
            "last_end": last + 1000, "reads": reads, "steps": {"look": reads},
            "errors": {"2": reads}, "why": None, "before": first - 1000,
            "before_was": before_was, "after": last + 2000,
            "names": [{"begin": first + 1500, "end": first + 1600, "names": ["workspaces.lock"]}]}


class Artifacts:
    """Made-up artifacts: a whole matrix in which nothing happened, and what a test changes."""

    def __init__(self, root, runners=40):
        self.root, self.runners = Path(root), runners
        self.changed = {}
        self.more = []

    def change(self, runner, place, **how):
        """One run is other than quiet. `place` from 1."""
        self.changed[(runner, place)] = how

    def place_of(self, runner, version, nth=1):
        """Where a version's nth run (`now`, `old-raw`, ...) is in a runner's row."""
        row = [named for named, _ in analyse.order_of(runner)]
        return [place for place, named in enumerate(row, 1) if named == version][nth - 1]

    def write(self):
        for runner in range(1, self.runners + 1):
            self.runner(runner)
        for path, text in self.more:
            (self.root / path).write_text(text, encoding="utf-8")

    def runner(self, runner, mode="repeated"):
        where = self.root / f"gap-{mode}-{runner}"
        where.mkdir()
        (where / "runner.tsv").write_text(
            f"mode\t{mode}\nrunner\t{runner}\nimage\tmade up\nended\tnow\n", encoding="utf-8"
        )
        (where / "manifest.json").write_text("{}\n", encoding="utf-8")
        (where / "programs.tsv").write_text(
            "".join(f"{v}\ttest\t/{v}/test\t/{v}/crates/ws\n{v}\tws\t/{v}/ws\t/{v}/crates/ws\n"
                    for v in ("now", "now-raw", "old", "old-raw")),
            encoding="utf-8",
        )
        rows = ["place\tversion\tkind\tstatus\tseconds"]
        for number, kind in ((1, "control_gap"), (2, "control_quiet")):
            for version in ("now", "old"):
                how = self.changed.get((runner, f"{kind}.{version}"), {})
                holds = how.get("holds", True)
                rows.append(f"control-{number}\t{version}\t{kind}\t{0 if holds else 101}\t1")
                self.evidence(where, f"control-{number}.{version}.{kind}", [
                    (f"control-{number}", {"holds": holds, "why": [] if holds else ["made up"]}),
                    ("complete", {}),
                ])
        for place, (version, kind) in enumerate(analyse.order_of(runner), 1):
            how = self.changed.get((runner, place), {})
            if how.get("absent_file"):
                continue
            rows.append(f"place-{place}\t{version}\t{kind}\t{how.get('status', 0)}\t9")
            base = f"place-{place}.{version}.{kind}"
            if kind == "raw":
                self.raw(where, base, how)
            else:
                self.recorded(where, base, version, how)
        (where / "runs.tsv").write_text("\n".join(rows) + "\n", encoding="utf-8")

    def evidence(self, where, base, lines, begins=""):
        text = "".join(f"{begins}gap-evidence: {what} {json.dumps(value)}\n"
                       for what, value in lines)
        (where / f"{base}.evidence.txt").write_text(text, encoding="utf-8")
        (where / f"{base}.out.txt").write_text(f"{begins}\n{text}", encoding="utf-8")

    def raw(self, where, base, how):
        absent, reads = how.get("absent", 0), how.get("reads", 40_000)
        text = how.get("text") or (
            "\nrunning 1 test\nt-matrix: T7: 300 replacements by the crate's writer\n"
            f"t-matrix: T7: {reads} reads meanwhile: {reads - absent} whole, {absent} found no "
            "file, 0 refused [] (9.0 s)\n" + how.get("after", "")
        )
        (where / f"{base}.out.txt").write_text(text, encoding="utf-8")

    def recorded(self, where, base, version, how):
        gaps = how.get("gaps", [])
        absent, reads = sum(one["reads"] for one in gaps), how.get("reads", 40_000)
        lost = how.get("lost", [])
        there = {name: path for name, path in EXPECTED.items() if name not in lost}
        lines = [
            ("run", {"test": "recorded_run", "tree": f"/{version}/crates/ws",
                     "ws": f"/{version}/ws"}),
            ("reads", {"reads": reads, "whole": reads - absent, "absent": absent, "refused": 0,
                       "gaps": len(gaps), "seconds": 9.0}),
            *(("gap", one) for one in gaps),
            ("replacements", {"asked": 300, "written": 300, "wa-000000": 150, "wb-000000": 150,
                              "failed": []}),
            ("opens", {"started": 90, "recorded": 90, "failed": [],
                       "by_word": {"ws open --cd -- alpha": 45, "ws open --cd -- beta": 45}}),
            *(("writer", one) for one in how.get("attempts", [attempt(T0, T0 + MS)])),
            ("records", {"writers": 91, "whole": True}),
            ("mapping-expected", {"entries": EXPECTED}),
            ("mapping-there", how.get("first", {"state": "whole", "entries": there})),
            ("control-3", {"holds": True}),
            ("complete", {}),
        ]
        if "first" in how:
            lines.insert(-2, ("mapping-there-later", {"state": "whole", "entries": there}))
        lines = [line for line in lines if line[0] not in how.get("without", ())]
        self.evidence(where, base, lines, how.get("begins", ""))


class Criteria(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="gap-made-up-")
        self.addCleanup(self.directory.cleanup)
        self.made = Artifacts(self.directory.name)

    def analysed(self, *words):
        """What analyse.py says of the made-up artifacts, and its exit status."""
        self.made.write()
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            code = analyse.main([*words, self.directory.name])
        return code, said.getvalue()

    def affected(self, version, runners, nth=1):
        """These runners have one gap in the nth run of `version`."""
        for runner in runners:
            place = self.made.place_of(runner, version, nth)
            how = ({"absent": 5, "status": 101} if version.endswith("-raw")
                   else {"gaps": [gap(T0, T0 + MS)], "status": 101})
            self.made.change(runner, place, **how)

    def only(self, said, number):
        """Exactly this criterion is said to hold."""
        self.assertEqual(re.findall(r"^CRITERION (\d) HOLDS", said, re.MULTILINE), [str(number)],
                         said)

    # --- one for each criterion ---------------------------------------------------------------

    def test_5_nothing_happened(self):
        code, said = self.analysed()
        self.assertEqual(code, 0, said)
        self.only(said, 5)
        self.assertIn("not reproduced; the cause is unknown", said)
        self.assertIn("upper bound of a runner's chance at 7.2%", said)
        self.assertIn("every entry there at the end: 240 runs (160 recorded)", said)
        self.assertIn("recorded: 40 runners compared", said)
        self.assertRegex(said, r"now, recorded +0 of 3200000 +0 +0 of 80 +0 of 40")
        self.assertRegex(said, r"old, raw +0 of 1600000 +not seen +0 of 40 +0 of 40")

    def test_1_an_entry_is_missing_at_the_end(self):
        self.made.change(3, self.made.place_of(3, "now"), lost=["wa-000000"], status=101)
        code, said = self.analysed()
        self.assertEqual(code, 0)
        self.only(said, 1)
        self.assertIn("LOST: gap-repeated-3", said)
        self.assertIn("wa-000000", said)

    def test_1_an_entry_is_missing_in_a_raw_run(self):
        self.made.change(4, self.made.place_of(4, "old-raw"), status=101, after=(
            "thread 'main' panicked at tests/registry_lock.rs:1:\nassertion `left == right` "
            "failed\n  left: None\n right: Some(Some(\"/world\"))\n"))
        code, said = self.analysed()
        self.assertEqual(code, 0)
        self.only(said, 1)

    def test_2_five_runners_to_none(self):
        self.affected("now", [1, 9, 12, 23, 40])
        _, said = self.analysed()
        self.only(said, 2)
        self.assertIn("(5 to 0): one-sided (`now` more than `old`) p = 0.0312; two-sided "
                      "p = 0.0625", said)

    def test_2_in_the_raw_runs_alone(self):
        self.affected("now-raw", [1, 2, 3, 4, 5, 6, 7])
        self.affected("old-raw", [8])
        _, said = self.analysed()
        self.only(said, 2)
        self.assertIn("CRITERION 2 HOLDS (raw)", said)
        self.assertIn("(7 to 1): one-sided (`now` more than `old`) p = 0.0352", said)
        self.assertIn("came only in raw runs", said)

    def test_3_the_older_version_is_affected_too(self):
        self.affected("now", [1, 2, 3])
        self.affected("old", [3, 4])
        _, said = self.analysed()
        self.only(said, 3)
        self.assertIn("affected with both 1 [3], with `now` alone 2 [1, 2], with `old` alone 1 "
                      "[4]", said)

    def test_4_four_runners_of_the_newer_version_only(self):
        self.affected("now", [1, 2, 3, 4])
        _, said = self.analysed()
        self.only(said, 4)
        self.assertIn("not read as clearance", said)
        self.assertIn("one-sided p = 0.0625", said)
        self.assertIn("the recorder is a possible cause", said)

    # --- what the design has no word for ---------------------------------------------------------

    def test_4_and_more_than_four_over_both_kinds(self):
        self.affected("now", [1, 2, 3])
        self.affected("now-raw", [4, 5, 6])
        _, said = self.analysed()
        self.only(said, 4)
        self.assertIn("the design does not say what then", said)

    # --- what is counted once, and what is not counted ---------------------------------------------

    def test_several_gaps_in_one_run_are_one_runner(self):
        gaps = [gap(T0 + n * 10 * MS, T0 + n * 10 * MS + MS, reads=100) for n in range(30)]
        self.made.change(5, self.made.place_of(5, "now", 1), gaps=gaps, status=101)
        self.made.change(5, self.made.place_of(5, "now", 2), gaps=gaps[:2], status=101)
        _, said = self.analysed()
        self.only(said, 4)
        self.assertRegex(said, r"now, recorded +3200 of 3200000 +32 +2 of 80 +1 of 40")
        self.assertIn("(1 to 0)", said)
        self.assertIn("(10 more gaps: --gaps shows them)", said)

    def test_an_injected_file_among_the_natural_ones_is_not_counted(self):
        text = "INJECTED gap-evidence: reads {}\nINJECTED gap-evidence: gap {}\n"
        self.made.more.append(("gap-repeated-6/place-9.now.recorded.evidence.txt", text))
        code, said = self.analysed()
        self.assertEqual(code, 0, said)
        self.only(said, 5)
        self.assertIn("not counted, something was injected in it: gap-repeated-6: "
                      "place-9.now.recorded.evidence.txt", said)

    def test_an_injected_file_in_a_natural_runs_place_leaves_that_run_missing(self):
        place = self.made.place_of(6, "now")
        self.made.change(6, place, gaps=[gap(T0, T0 + MS)], begins="INJECTED ")
        code, said = self.analysed()
        self.assertEqual(code, 2)
        self.assertIn(f"gap-repeated-6: the run place-{place} now recorded", said)
        self.assertNotIn("CRITERION", said)

    def test_a_runner_with_a_failed_control_gives_no_result(self):
        self.affected("old", [2])
        self.made.change(2, "control_quiet.now", holds=False)
        code, said = self.analysed()
        self.assertEqual(code, 0)
        self.only(said, 5)
        self.assertIn("with every control: 39", said)
        self.assertIn("gives no result at all: gap-repeated-2: control 2 with now", said)

    def test_a_run_without_a_result_is_named_and_leaves_its_runner_open(self):
        self.made.change(7, self.made.place_of(7, "old"), status=124, without=("complete",))
        code, said = self.analysed()
        self.assertEqual(code, 0)
        self.assertIn("runs without a result: 1", said)
        self.assertRegex(said, r"no result: gap-repeated-7: place-\d old recorded: it ended "
                               r"with 124")
        self.assertIn("recorded: 39 runners compared", said)
        self.assertIn("not compared: runner 7", said)

    def test_a_run_without_a_result_beside_an_affected_one_leaves_nothing_open(self):
        self.made.change(7, self.made.place_of(7, "old", 1), status=124, without=("complete",))
        self.affected("old", [7], nth=2)
        _, said = self.analysed()
        self.only(said, 3)
        self.assertIn("recorded: 40 runners compared", said)

    # --- what is missing ---------------------------------------------------------------------------

    def test_a_missing_run_is_refused(self):
        self.made.change(8, 2, absent_file=True)
        code, said = self.analysed()
        self.assertEqual(code, 2)
        self.assertIn("gap-repeated-8: the run place-2 now recorded", said)
        self.assertNotIn("CRITERION", said)

    def test_a_missing_run_is_named_when_it_is_told_to_go_on(self):
        self.made.change(8, 2, absent_file=True)
        code, said = self.analysed("--go-on")
        self.assertEqual(code, 0)
        self.assertIn("gap-repeated-8: the run place-2 now recorded", said)
        self.assertIn("INCOMPLETE", said)
        self.only(said, 5)

    def test_a_missing_mapping_is_refused(self):
        self.made.change(9, self.made.place_of(9, "old"), without=("mapping-there",))
        code, said = self.analysed()
        self.assertEqual(code, 2)
        self.assertIn("a mapping (`mapping-there`)", said)

    def test_a_missing_runner_is_refused(self):
        self.made.runners = 39
        code, said = self.analysed()
        self.assertEqual(code, 2)
        self.assertIn("runner 40: 0 artifacts", said)

    def test_a_run_of_the_other_version_is_refused(self):
        place = self.made.place_of(10, "now")
        self.made.write()
        where = Path(self.directory.name) / "gap-repeated-10"
        base = where / f"place-{place}.now.recorded.evidence.txt"
        base.write_text(base.read_text(encoding="utf-8").replace("/now/", "/old/"),
                        encoding="utf-8")
        with contextlib.redirect_stdout(io.StringIO()) as said:
            code = analyse.main([self.directory.name])
        self.assertEqual(code, 2)
        self.assertIn("it is of another program", said.getvalue())

    # --- the end ---------------------------------------------------------------------------------

    def test_a_registry_that_is_back_at_a_later_look_is_not_lost(self):
        self.made.change(11, self.made.place_of(11, "now"), status=101,
                         gaps=[gap(T0, T0 + MS)], first={"state": "absent", "entries": {}})
        _, said = self.analysed()
        self.only(said, 4)
        self.assertRegex(said, r"not lost: gap-repeated-11: .*at the first look at the end: absent")

    def test_a_raw_run_that_found_no_registry_at_its_end_is_not_passed_over(self):
        self.made.change(12, self.made.place_of(12, "now-raw"), status=101, text=(
            "\nrunning 1 test\nthread 'main' panicked at tests/registry_lock.rs:1:\n"
            "the registry is there\n"))
        code, said = self.analysed()
        self.assertEqual(code, 0)
        self.assertIn("criterion 1 is not answered for 1 runs", said)

    def test_an_affected_raw_run_does_not_say_what_was_there_at_the_end(self):
        self.affected("old-raw", [13])
        _, said = self.analysed()
        self.only(said, 3)
        self.assertIn("criterion 1 is not answered for 1 runs", said)

    # --- gaps and attempts -----------------------------------------------------------------------

    def of_gap(self, *attempts, **more):
        self.made.change(1, self.made.place_of(1, "now"), status=101,
                         gaps=[gap(T0, T0 + 10 * MS, **more)], attempts=list(attempts))
        return self.analysed()[1]

    def test_a_gap_beside_no_attempt(self):
        said = self.of_gap(attempt(T0 - 9 * MS, T0 - 8 * MS), attempt(T0 + 20 * MS, T0 + 21 * MS))
        self.assertIn("a failed attempt: 0, only successful ones: 0, none: 1", said)
        self.assertIn("the last one before it ended 8.000 ms earlier: ok", said)

    def test_a_gap_over_a_successful_attempt(self):
        said = self.of_gap(attempt(T0 + MS, T0 + 2 * MS))
        self.assertIn("a failed attempt: 0, only successful ones: 1, none: 0", said)
        self.assertIn("a failed attempt took the name away: 0", said)

    def test_a_failed_attempt_whose_own_look_shows_it(self):
        failed = attempt(T0 - MS, T0 + MS, False, error=5, to_there=False, from_there=True)
        said = self.of_gap(failed)
        self.assertIn("a failed attempt: 1", said)
        self.assertIn("a failed attempt took the name away: 1", said)
        self.assertIn("<- shown", said)

    def test_a_failed_attempt_that_came_after_the_gap_began_shows_nothing(self):
        failed = attempt(T0 + MS, T0 + 2 * MS, False, error=5, to_there=False, from_there=True)
        said = self.of_gap(failed)
        self.assertIn("a failed attempt: 1", said)
        self.assertIn("a failed attempt took the name away: 0", said)

    def test_a_failed_attempt_that_left_the_name_shows_nothing(self):
        failed = attempt(T0 - MS, T0 + MS, False, error=32, to_there=True, from_there=True)
        self.assertIn("a failed attempt took the name away: 0", self.of_gap(failed))

    # --- the recorder, the pilot, and E ------------------------------------------------------------

    def test_the_ratio_of_the_reads(self):
        for runner in range(1, 41):
            for version in ("now", "old"):
                for nth in (1, 2):
                    place = self.made.place_of(runner, version, nth)
                    self.made.change(runner, place, reads=30_000 if runner % 2 else 20_000)
        _, said = self.analysed()
        self.assertIn("reads of a recorded run to a raw one, both: median 0.625, from 0.500 to "
                      "0.750, 40 runners", said)

    def test_the_pilot_and_the_injected_cases_are_shown_apart(self):
        self.made.write()
        self.made.changed = {(1, self.made.place_of(1, "old")): {
            "gaps": [gap(T0, T0 + MS)], "status": 101}}
        self.made.runner(1, mode="pilot")
        where = Path(self.directory.name) / "gap-pilot-1"
        with (where / "runs.tsv").open("a", encoding="utf-8") as rows:
            rows.write("e-1\tnow\te5\t0\t1\ne-1\told\te5\t0\t1\n")
        (where / "e-1.now.e5.evidence.txt").write_text(
            "INJECTED gap-evidence: judgement E5: DOES NOT HOLD: made up\n", encoding="utf-8")
        with contextlib.redirect_stdout(io.StringIO()) as output:
            code = analyse.main([self.directory.name])
        said = output.getvalue()
        self.assertEqual(code, 0, said)
        self.only(said, 5)
        self.assertRegex(said, r"gap-pilot-1: place-\d old recorded: 3 of 40000 reads")
        self.assertIn("gap-pilot-1: e-1 now: E5: DOES NOT HOLD: made up", said)
        self.assertIn("gap-pilot-1: e-1 old: E5: NO RESULT", said)


class TheDesign(unittest.TestCase):
    def test_the_order_is_balanced(self):
        """Over the forty runners each version is in each place equally often, recorded and raw,
        and each has two recorded runs and one raw one on each runner."""
        rows = [analyse.order_of(runner) for runner in range(1, 41)]
        for row in rows:
            self.assertEqual(sorted(version for version, _ in row),
                             ["now", "now", "now-raw", "old", "old", "old-raw"])
        for place in range(6):
            here = [row[place][0] for row in rows]
            self.assertEqual(here.count("now"), here.count("old"), place + 1)
            self.assertEqual(here.count("now-raw"), here.count("old-raw"), place + 1)

    def test_the_script_has_the_same_order(self):
        text = (HERE / "run.sh").read_text(encoding="utf-8")
        table = re.search(r"^ORDER=\(\n(.*?)^\)", text, re.MULTILINE | re.DOTALL)
        rows = re.findall(r"^  '([^']+)'", table.group(1), re.MULTILINE)
        self.assertEqual([row.split() for row in rows],
                         [[version for version, _ in analyse.order_of(n)] for n in range(1, 9)])

    def test_the_smallest_numbers_of_criterion_2(self):
        for more, fewer, holds in ((5, 0, True), (4, 0, False), (7, 1, True), (6, 1, False),
                                   (9, 2, True), (8, 2, False), (0, 5, False), (0, 0, False)):
            self.assertEqual(analyse.exact(more, fewer)[0] <= 0.05, holds, (more, fewer))


if __name__ == "__main__":
    unittest.main(verbosity=2)
