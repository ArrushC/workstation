"""Pre-apply backups: the pre-dotfiles hook's outcomes (a set written, nothing to back up, a
check that couldn't run, a file at risk that couldn't be backed up) and the one that stops
the apply, and backup sets that never collide across processes."""

from __future__ import annotations

import os
import subprocess
import tempfile
import sys
import time
import unittest
from pathlib import Path

from helpers import WS, WS_BIN, WS_CMD, Scratch

from wslib import baseline, cli, dotfiles


@unittest.skipIf(os.name == "nt", "the hook is driven through bash stubs")
class SnapshotHook(Scratch):
    def setUp(self) -> None:
        super().setUp()
        self.status = self.entries({"target": "~/.rc", "source": "dotfiles/rc"})
        self.write(self.repo / "dotfiles/rc", "one\n")
        self.live = self.write(self.home / ".rc", "one\n")
        self.fake_mise(self.status)
        store = baseline.Store()
        dotfiles.record_agreed(dotfiles.load(store, status_doc=self.status), store, "t")

    def hook(self, rc: int = 0, **env: str) -> subprocess.CompletedProcess[str]:
        p = subprocess.run([*WS_CMD, "baseline", "snapshot"], capture_output=True,
                           text=True, env=dict(os.environ, **env))
        self.assertEqual(p.returncode, rc, p.stdout + p.stderr)
        return p

    def break_backups(self) -> None:
        # A file where the backups directory goes: every backup fails, on any OS, even as root.
        self.write(self.state / "dotfiles" / "backups", "not a directory")

    def test_nothing_to_back_up_goes_ahead(self) -> None:
        self.break_backups()  # irrelevant: nothing needs a backup
        p = self.hook()
        self.assertIn("pre-apply backup: nothing to back up (1 managed file(s) checked", p.stdout)
        self.assertNotIn("FAILED", p.stderr)

    def test_a_local_edit_is_backed_up(self) -> None:
        self.write(self.live, "one\nlocal\n")
        p = self.hook()
        self.assertIn("backed up 1 local edit(s) the apply may overwrite", p.stdout)
        self.assertNotIn("nothing to back up", p.stdout)

    def test_a_local_edit_that_cant_be_backed_up_stops_the_apply(self) -> None:
        self.write(self.live, "one\nlocal\n")
        self.break_backups()
        p = self.hook(rc=cli.STOP_APPLY)
        self.assertIn("PRE-APPLY BACKUP FAILED: couldn't copy ~/.rc (", p.stderr)
        self.assertIn("The apply is stopped", p.stderr)
        self.assertIn("WS_BACKED_UP=1", p.stderr)  # how to overwrite anyway
        self.assertNotIn("nothing to back up", p.stdout)

    def test_something_of_the_wrong_kind_in_the_way_stops_the_apply(self) -> None:
        # A directory where the repo has a file: mise, forced, replaces it whole.
        self.live.unlink()
        self.write(self.live / "notes.txt", "precious\n")
        p = self.hook(rc=cli.STOP_APPLY)
        self.assertIn("PRE-APPLY CHECK FAILED", p.stderr)
        self.assertIn("~/.rc is not what the repo has there (a directory where the repo has a file)", p.stderr)
        self.hook(rc=0, WS_BACKED_UP="1")  # the caller's own promise is still the way past

    # The ws binary stops the apply here instead (design 5.4: it is installed before the
    # tools phase, so "the check couldn't run" is no longer the normal state of a new host).
    # This test holds the Python's behaviour, which hosts run until the hooks switch.
    @unittest.skipIf(WS_BIN, "deliberate difference: the ws binary fails closed (crates/ws/tests/baseline.rs)")
    def test_a_check_that_cant_run_goes_ahead_and_says_so(self) -> None:
        self.write(self.live, "one\nlocal\n")
        self.fake("mise", "echo 'not json'")
        p = self.hook()
        self.assertIn("no pre-apply backup: the check couldn't run", p.stderr)
        self.assertNotIn("nothing to back up", p.stdout)

    def test_a_caller_that_backed_up_skips_it(self) -> None:
        self.write(self.live, "one\nlocal\n")
        self.break_backups()
        p = self.hook(WS_BACKED_UP="1")
        self.assertEqual((p.stdout, p.stderr), ("", ""))

    def task(self, name: str, ws: str | None, where: int = 0, install: int = 1) -> subprocess.CompletedProcess[str]:
        """Run tasks/<name> with a stand-in mise: `where` exits `where` and names a directory
        whose `ws` is the shell text `ws` (None: no such file); `install` exits `install`."""
        task = Path(__file__).resolve().parents[3] / "tasks" / name
        box = Path(tempfile.mkdtemp(dir=self.root))
        (box / "bin").mkdir()
        (box / "install").mkdir()
        if ws is not None:
            self.write(box / "install/ws", f'#!/bin/sh\necho "ws $*" >>"{box}/calls"\n{ws}\n')
            (box / "install/ws").chmod(0o755)
        self.write(
            box / "bin/mise",
            f'#!/bin/sh\necho "mise $*" >>"{box}/calls"\n'
            f'case "$*" in\n*" where "*) [ {where} -eq 0 ] && echo "{box}/install"; exit {where} ;;\n'
            f'*" install "*) exit {install} ;;\nesac\nexit 0\n',
        )
        (box / "bin/mise").chmod(0o755)
        p = subprocess.run(
            ["bash", str(task)],
            capture_output=True,
            text=True,
            env={"PATH": f"{box}/bin:/usr/bin:/bin", "HOME": str(box)},
        )
        p.calls = (box / "calls").read_text() if (box / "calls").exists() else ""  # type: ignore[attr-defined]
        return p

    def test_the_snapshot_task_stops_on_anything_but_success(self) -> None:
        # tasks/dotfiles-snapshot runs the ws the checkout pins, found through mise. 0 is 0;
        # everything else stops the bootstrap with 3: any other status, a binary that is
        # missing or cannot start, a tool that is not installed and cannot be.
        for ws, want in (("exit 0", 0), ("exit 3", 3), ("exit 1", 3), ("exit 2", 3), ("exit 4", 3), ("kill -KILL $$", 3)):
            with self.subTest(ws):
                p = self.task("dotfiles-snapshot", ws)
                self.assertEqual(p.returncode, want, p.stderr)
                self.assertIn("ws baseline snapshot\n", p.calls)
        p = self.task("dotfiles-snapshot", None)
        self.assertEqual(p.returncode, 3, p.stderr)
        p = self.task("dotfiles-snapshot", "exit 0", where=1, install=1)
        self.assertEqual(p.returncode, 3, p.stderr)
        self.assertIn("PRE-APPLY CHECK FAILED", p.stderr)
        self.assertNotIn("ws baseline", p.calls)
        # The pointer is never asked: the task names no ~/.local/bin, and only mise is called.
        task = (Path(__file__).resolve().parents[3] / "tasks" / "dotfiles-snapshot").read_text()
        commands = [line for line in task.splitlines() if not line.lstrip().startswith("#")]
        self.assertFalse(any(".local/bin" in line for line in commands))

    def test_the_record_task_never_stops_a_bootstrap(self) -> None:
        for ws in ("exit 0", "exit 1", "exit 3", "kill -KILL $$", None):
            with self.subTest(ws):
                self.assertEqual(self.task("dotfiles-baseline", ws).returncode, 0)
        p = self.task("dotfiles-baseline", "exit 0", where=1)
        self.assertEqual(p.returncode, 0)
        self.assertIn("not installed yet: skipped", p.stderr)
        # It installs nothing: that is the pre-apply task's to do.
        self.assertNotIn("install", p.calls)

    def test_the_activate_task_starts_the_pinned_binary_and_never_fails(self) -> None:
        # tasks/ws-activate: `ws activate` from the release mise installed, never the pointer.
        p = self.task("ws-activate", "exit 0")
        self.assertEqual((p.returncode, p.stderr), (0, ""))
        self.assertIn("ws activate\n", p.calls)
        p = self.task("ws-activate", "echo 'ws activate: refused' >&2; exit 1")
        self.assertEqual(p.returncode, 0)
        self.assertIn("ws activate: FAILED", p.stderr)
        # It promises nothing about the pointer's state: that is ws activate's own to say.
        self.assertNotIn("as it was", p.stderr)
        p = self.task("ws-activate", "exit 0", where=1)
        self.assertEqual(p.returncode, 0)
        self.assertIn("is not installed", p.stderr)
        self.assertNotIn("ws activate", p.calls)
        self.assertNotIn("install", p.calls)


class BackupSets(Scratch):
    def test_sets_made_at_once_never_collide(self) -> None:
        # Eight processes in the same second (the stamp pinned), all starting together: each
        # gets a set of its own, holding just its file.
        start = time.time() + 1.0
        script = f"""import sys, time
sys.path.insert(0, {str(WS)!r})
from pathlib import Path
from wslib import baseline, core
core.stamp = lambda: "20260101-000000"
time.sleep(max(0.0, {start!r} - time.time()))
b = baseline.Backup("pre-apply")
b.save(Path(sys.argv[1]), sys.argv[1].encode(), "t")
print(b.dir)
"""
        procs = [subprocess.Popen([sys.executable, "-c", script, str(self.home / f"f{i}")], stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, text=True) for i in range(8)]
        results = [p.communicate(timeout=120) for p in procs]
        self.assertEqual([p.returncode for p in procs], [0] * 8, [err for _, err in results])
        self.assertEqual(len({out.strip() for out, _ in results}), 8)
        sets = baseline.backup_sets()
        self.assertEqual(sorted(len(entries) for _, entries in sets), [1] * 8)
        self.assertEqual(sorted(e[0] for _, entries in sets for e in entries),
                         sorted(str(self.home / f"f{i}") for i in range(8)))


if __name__ == "__main__":
    unittest.main()
