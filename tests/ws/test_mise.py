"""End to end against the real mise (skipped without it), in a scratch HOME with its own
global config: the pre/post-dotfiles hooks keep the baseline and back up local edits, a
template's render comes from mise's own diff, and reconcile records, applies and refuses
as it should. Never touches the real home."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import unittest

from helpers import WS_CMD, Scratch, default_signals, needs_binary


@needs_binary
@unittest.skipUnless(shutil.which("mise"), "mise not installed")
class RealMise(Scratch):
    def setUp(self) -> None:
        super().setUp()
        self.real("mise")   # the one real tool here, on purpose; every other is a stand-in
        py = " ".join(WS_CMD).replace("\\", "/")
        self.write(self.repo / "config.toml", f"""
[vars]
name = "Scratch Host"

[dotfiles]
"~/.app conf" = {{ source = "dotfiles/app conf", mode = "copy" }}
"~/.greeting" = {{ source = "dotfiles/greeting.tera", mode = "template" }}
"~/.config/tool" = {{ source = "dotfiles/tool", mode = "copy", exclude = [".vendor"] }}

[bootstrap.hooks]
pre-dotfiles = "{py} baseline snapshot"
post-dotfiles = "{py} baseline record"
""")
        self.write(self.repo / "dotfiles/app conf", "a = 1\n")
        self.write(self.repo / "dotfiles/greeting.tera", "hello {{ vars.name }}\nline two\n")
        self.write(self.repo / "dotfiles/tool/main.kdl", "main\n")
        self.write(self.repo / "dotfiles/tool/sub/extra file.kdl", "extra\n")
        self.write(self.repo / "dotfiles/tool/.vendor", "provenance\n")
        os.environ.update({"MISE_CONFIG_DIR": str(self.repo), "MISE_STATE_DIR": str(self.root / "mise-state"),
                           "MISE_CACHE_DIR": str(self.root / "mise-cache"), "MISE_YES": "1"})
        for k in ("MISE_ENV", "MISE_DATA_DIR"):
            os.environ.pop(k, None)

    def mise(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(["mise", "-C", str(self.home), *args], capture_output=True, text=True, cwd=self.home)

    def ws(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run([*WS_CMD, *args], capture_output=True, text=True, cwd=self.home)

    def listing(self) -> dict[str, str]:
        p = self.ws("reconcile", "--json")
        self.assertEqual(p.returncode, 0, p.stderr)
        return {i["target"]: i["class"] for i in json.loads(p.stdout)["items"]}

    def test_end_to_end(self) -> None:
        p = self.mise("dot", "apply", "--force", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual((self.home / ".greeting").read_text(), "hello Scratch Host\nline two\n")
        # The post-dotfiles hook recorded every deployed file.
        index = json.loads((self.state / "dotfiles/baseline.json").read_text())
        self.assertEqual(sorted(index["files"]), [".app conf", ".config/tool/main.kdl",
                                                  ".config/tool/sub/extra file.kdl", ".greeting"])
        self.assertEqual(self.listing(), {})

        # Local edits on each kind of entry, and an unmanaged file reconcile must ignore.
        self.write(self.home / ".app conf", "a = 2\n")
        self.write(self.home / ".greeting", "hello Scratch Host\nline two\nlocal line\n")
        self.write(self.home / ".config/tool/sub/extra file.kdl", "extra edited\n")
        self.write(self.home / ".config/tool/mine.kdl", "unmanaged\n")
        self.write(self.repo / "dotfiles/tool/main.kdl", "main from the repo\n")
        self.assertEqual(self.listing(), {"~/.app conf": "local edit", "~/.greeting": "local edit",
                                          "~/.config/tool/main.kdl": "repo change",
                                          "~/.config/tool/sub/extra file.kdl": "local edit"})

        # A template is never recorded; its render came from mise's diff.
        p = self.ws("reconcile", "--record", "~/.greeting", "--yes")
        self.assertEqual(p.returncode, 1)
        self.assertIn("never copied over its template", p.stdout)
        self.assertEqual((self.repo / "dotfiles/greeting.tera").read_text(), "hello {{ vars.name }}\nline two\n")

        # Record one file inside the directory entry; its siblings and the unmanaged file stay.
        p = self.ws("reconcile", "--record", "~/.config/tool/sub/extra file.kdl", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual((self.repo / "dotfiles/tool/sub/extra file.kdl").read_text(), "extra edited\n")
        self.assertFalse((self.repo / "dotfiles/tool/mine.kdl").exists())
        self.assertEqual((self.home / ".config/tool/main.kdl").read_text(), "main\n")

        # A full apply overwrites local edits (as wsu's bootstrap does): the pre-dotfiles hook
        # backs them up first, and the post hook baselines the new state.
        p = self.mise("dot", "apply", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("backed up 2 local edit(s)", p.stdout + p.stderr)
        self.assertEqual((self.home / ".app conf").read_text(), "a = 1\n")
        backups = self.ws("reconcile", "--backups").stdout
        self.assertIn("pre-apply", backups)
        self.assertIn(".app conf", backups)
        self.assertEqual(self.listing(), {})

        # Apply one template from the repo after a repo-side change.
        self.write(self.repo / "dotfiles/greeting.tera", "hello {{ vars.name }}\nline 2\n")
        self.assertEqual(self.listing(), {"~/.greeting": "repo change"})
        p = self.ws("reconcile", "--apply", "~/.greeting", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual((self.home / ".greeting").read_text(), "hello Scratch Host\nline 2\n")
        self.assertEqual(self.listing(), {})

        # mise's diff of "-- old" -> "-- new" removes a line that reads "--- old": still a change.
        for line in ("-- old", "-- new"):
            self.write(self.repo / "dotfiles/greeting.tera", f"hello {{{{ vars.name }}}}\n{line}\n")
            self.assertEqual(self.listing(), {"~/.greeting": "repo change"})
            p = self.ws("reconcile", "--apply", "~/.greeting", "--yes")
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertEqual((self.home / ".greeting").read_text(), f"hello Scratch Host\n{line}\n")
        self.assertEqual(self.listing(), {})

    def test_wsa(self) -> None:
        # ws apply runs mise bootstrap --only dotfiles: its hooks baseline the deploy, and a
        # repo change applies without asking where a local edit refuses (no terminal here).
        p = self.ws("apply", "--force-dotfiles")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual((self.home / ".greeting").read_text(), "hello Scratch Host\nline two\n")
        self.write(self.repo / "dotfiles/app conf", "a = 2\n")
        self.write(self.repo / "dotfiles/greeting.tera", "hi {{ vars.name }}\nline two\n")
        p = self.ws("apply")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual((self.home / ".app conf").read_text(), "a = 2\n")
        self.assertEqual((self.home / ".greeting").read_text(), "hi Scratch Host\nline two\n")
        self.write(self.home / ".greeting", "hi Scratch Host\nline two\nmine\n")
        self.write(self.repo / "dotfiles/app conf", "a = 3\n")
        p = self.ws("apply")
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("-mine", p.stdout)  # the template's local edit, from mise's own render
        self.assertIn("refusing", p.stderr)
        self.assertEqual((self.home / ".greeting").read_text(), "hi Scratch Host\nline two\nmine\n")
        self.assertEqual((self.home / ".app conf").read_text(), "a = 2\n")  # nothing applied


    @unittest.skipIf(os.name == "nt", "a pty")
    def test_wsa_yes_backs_up_once_then_applies(self) -> None:
        # Answering y in a terminal: wsa backs the edit up itself and tells the hook, through
        # mise bootstrap and its task, that it needn't take a second copy.
        import pty
        import select

        p = self.mise("dot", "apply", "--force", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.write(self.home / ".app conf", "a = local\n")
        env = dict(os.environ)
        env.pop("WS_NONINTERACTIVE", None)
        pid, fd = pty.fork()
        if pid == 0:
            default_signals()   # as a terminal starts a program, whatever this run was started with
            os.chdir(self.home)
            os.execve(WS_CMD[0], [*WS_CMD, "apply"], env)
        out = b""
        while True:
            r, _, _ = select.select([fd], [], [], 30)
            if not r:
                break
            try:
                chunk = os.read(fd, 4096)
            except OSError:
                break
            if not chunk:
                break
            out += chunk
            if b"[y/N]" in out and b"y\r" not in out:
                os.write(fd, b"y\r")
        _, status = os.waitpid(pid, 0)
        text = out.decode(errors="replace")
        self.assertEqual(os.waitstatus_to_exitcode(status), 0, text)
        self.assertIn("backed up 1 file(s) first", text)
        self.assertNotIn("pre-apply backup: nothing to back up", text)  # the hook skipped
        listing = self.ws("reconcile", "--backups").stdout
        sets = [ln for ln in listing.splitlines() if ln and not ln.startswith(" ")]  # one line per set
        self.assertEqual(len(sets), 1, listing)
        self.assertTrue(sets[0].endswith("-pre-apply"), listing)
        self.assertEqual((self.home / ".app conf").read_text(), "a = 1\n")

    def test_a_backup_that_fails_stops_the_apply_only_when_something_needs_one(self) -> None:
        # The pre-dotfiles hook exits 3 when a file the apply would overwrite can't be backed
        # up, and mise stops before the dotfiles phase; with nothing at risk it goes ahead.
        p = self.mise("dot", "apply", "--force", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        backups = self.state / "dotfiles/backups"
        shutil.rmtree(backups, ignore_errors=True)
        self.write(backups, "a file where the backups directory goes")  # every backup now fails
        self.write(self.repo / "dotfiles/app conf", "a = 2\n")             # a repo change: nothing at risk
        p = self.mise("dot", "apply", "--yes")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("pre-apply backup: nothing to back up", p.stdout + p.stderr)
        self.assertEqual((self.home / ".app conf").read_text(), "a = 2\n")
        self.write(self.home / ".app conf", "a = local\n")                 # now a local edit is at risk
        self.write(self.repo / "dotfiles/greeting.tera", "hey {{ vars.name }}\nline two\n")
        p = self.mise("dot", "apply", "--yes")
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("PRE-APPLY BACKUP FAILED: couldn't copy ~/.app conf", p.stdout + p.stderr)
        self.assertIn("The apply is stopped", p.stdout + p.stderr)
        self.assertEqual((self.home / ".app conf").read_text(), "a = local\n")           # kept
        self.assertEqual((self.home / ".greeting").read_text(), "hello Scratch Host\nline two\n")  # nothing applied
        p = subprocess.run(["mise", "-C", str(self.home), "dot", "apply", "--yes"], capture_output=True, text=True,
                           cwd=self.home, env=dict(os.environ, WS_BACKED_UP="1"))
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)  # the documented way to overwrite anyway
        self.assertEqual((self.home / ".app conf").read_text(), "a = 2\n")

if __name__ == "__main__":
    unittest.main()
