"""The bootstrap hook tasks (tasks/dotfiles-snapshot, dotfiles-baseline, ws-activate) with a
stand-in mise and ws: what each exits with, and that none of them asks the pointer. What
the hooks themselves do is the ws binary's (crates/ws/tests/baseline.rs, native_hook.rs)."""

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from helpers import Scratch


@unittest.skipIf(os.name == "nt", "the hook is driven through bash stubs")
class HookTasks(Scratch):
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


if __name__ == "__main__":
    unittest.main()
