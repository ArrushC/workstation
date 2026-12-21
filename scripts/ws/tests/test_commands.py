"""The ws binary as a program: the commands every shell completes, two hooks and the
cheatsheet through it, and the PowerShell profile's functions (new and as they were). What
each command does is tested in crates/ws, held to the records of what the Python did.

Until stage 2.8a this file also held the bridge's own tests (`Commands`' list checks and
`NativeDispatch`: the Python's routes, its lists and who served what, held against
`wslib`). The bridge went at 2.8a; what is left of the Python is the notice
(scripts/ws/ws.py), tested in test_shim.py. Where each of those tests' guarantees is now held
is in the phase 2 evidence ("Stage 2.8a", the mapping table)."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import unittest
from pathlib import Path

from helpers import REPO, WS_BIN, WS_CMD, Scratch, needs_binary

# The commands every shell completes, as the binary lists them (crates/ws/src/complete.rs).
COMPLETED = tuple(re.findall(r'"([a-z_-]+)"', re.search(r"const COMPLETED: &\[&str\] = &\[(.*?)\];",
                                                       (REPO / "crates/ws/src/complete.rs").read_text(), re.S).group(1)))


class Commands(Scratch):
    def test_the_list_is_read(self):
        # Every public command, in the binary's order (the Python kept a copy of this list,
        # `wslib/cli.py`'s COMPLETED, until stage 2.8a).
        self.assertGreaterEqual(len(COMPLETED), 17)
        for command in ("reconcile", "open", "apply", "help", "health", "resume", "backup"):
            self.assertIn(command, COMPLETED)

    @needs_binary
    def test_every_public_command_is_completed_by_the_binary(self):
        for cmd in COMPLETED:
            p = subprocess.run([*WS_CMD, "complete", cmd[:2]], capture_output=True, text=True, timeout=30)
            self.assertEqual(p.returncode, 0, p.stderr)
            self.assertIn(cmd, p.stdout.splitlines())


class ThroughTheBinary(Scratch):
    """Two checks of the binary as a program that lived beside the Python palette's tests
    (test_palette.py, class Cli) and are not about the palette."""

    def run_ws(self, *args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        return subprocess.run([*WS_CMD, *args], capture_output=True,
                              text=True, env=dict(os.environ, **(env or {})))

    @needs_binary
    def test_hooks_never_fail(self) -> None:
        # No mise on PATH at all: the post-apply hook says so and exits 0, so a bootstrap
        # carries on. The pre-apply hook fails closed (design 5.4): a check that can't run
        # stops the apply.
        p = self.run_ws("baseline", "record", env={"PATH": str(self.bin)})
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("not recorded", p.stderr)
        self.fake("mise", "echo 'not json'")
        p = self.run_ws("baseline", "snapshot")
        self.assertEqual(p.returncode, 3, p.stderr)
        self.assertIn("PRE-APPLY CHECK FAILED: the check couldn't run", p.stderr)

    @needs_binary
    def test_help_matches_catalogue(self) -> None:
        # `ws help` is the binary's: through it, the real catalogue's cheatsheet for Nushell.
        p = self.run_ws("help", env={"WS_SHELL": "nu"})
        self.assertEqual(p.returncode, 0)
        self.assertIn("ws reconcile", p.stdout)


# Until stage 2.6c this file also held the Python's own `resume`, `backup`, `services` and
# `debug`, and what they read: `SurvivingHistory` (history.records and history.running, the
# pid rule), `ResumeReadsRecords` (resume's rows from the run records), `ResumeOpens` (its two
# openings handed to the binary), `Workflows` (services' endpoints, debug check, a resume
# note) and `Backups`. That Python went at stage 2.6c, after 0.1.19 (all four native) was
# deployed and accepted; each of their guarantees is held natively (crates/ws/tests:
# resume_reference.rs, tools_reference.rs, identity_reference.rs, records_reference.rs,
# workflows.rs and the native tests in each, against the records this Python wrote).


@unittest.skipUnless(shutil.which("pwsh"), "PowerShell not installed")
class PowerShell(Scratch):
    def setUp(self):
        super().setUp()
        source = (REPO / "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera").read_text()
        definitions = []
        for name in ("ws", "wse", "wsd", "wss", "wsr", "wsu", "wsa", "wsh"):
            found = re.search(rf"^function {name} \{{(?:[^\n]*\}}|\n.*?^\}})", source, re.M | re.S)
            assert found
            definitions.append(found.group())
        definitions.append(source[source.index("Register-ArgumentCompleter -Native -CommandName ws"):].split("\n}\n", 1)[0] + "\n}\n")
        self.profile = self.write(self.root / "profile.ps1", "\n".join(definitions))
        # This PC's active ws, where the profile looks for it: the ws binary when the suite has
        # one (WS_BIN; helpers.py tells it where the catalogue is), else a stand-in that
        # answers nothing and exits 127, so the tests that need an answer need the binary.
        # (Until stage 2.8a the stand-in handed every command to this tree's ws.py, which
        # refused it; nothing here needs the Python now.) mise is asked for no interpreter: a
        # `which` would be answered with nothing.
        self.local = self.root / "local app data"
        self.pointer = self.local / "workstation/bin/ws.exe"
        if WS_BIN:
            # A script that starts it, never a link to it: a test here writes its own stand-in
            # at this path, and through a link that would overwrite the binary itself.
            self.write(self.pointer, f'#!/bin/sh\nexec "{WS_BIN}" "$@"\n', 0o755)
        else:
            self.write(self.pointer, '#!/bin/sh\necho "ws: no ws binary in this test (WS_BIN)" >&2\nexit 127\n', 0o755)
        self.fake("mise", f'''case " $* " in
  *" which "*) echo "mise which was asked" >>"{self.root}/mise.which"; exit 1 ;;
  *" dot status --json "*) echo '{{"files":[{{"target":"~/.zshrc","mode":"copy","state":"differs"}}]}}' ;;
  *" dot edit "*) printf '%s\\n' "$@"; exit 7 ;;
  *) printf '%s\\n' "$@" ;;
esac''')

    def ps(self, text):
        env = dict(os.environ, USERPROFILE=str(self.home), WORKSTATION_REPO=str(REPO), LOCALAPPDATA=str(self.local))
        return subprocess.run(["pwsh", "-NoProfile", "-Command", f". '{self.profile}'; {text}"],
                              env=env, capture_output=True, text=True, timeout=60)

    @needs_binary
    def test_status_objects_and_exit_code(self):
        result = self.ps("ws status | ConvertTo-Json -Compress; wse 'two words'; Write-Output ('exit=' + $LASTEXITCODE)")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('"state":"differs"', result.stdout)
        self.assertIn("two words\nexit=7", result.stdout)

    @needs_binary
    def test_completion(self):
        # Through PowerShell's completion engine and this tree's ws: what is offered is what
        # ws answers for the words typed, not every subcommand (which is what a completer
        # that hands ws no words gets back). scripts/test-ws-completion.ps1 holds the
        # argument handling itself, on Windows, in both PowerShells.
        def offered(line: str, at: int | None = None) -> list[str]:
            result = self.ps(f"(TabExpansion2 '{line}' {len(line) if at is None else at}).CompletionMatches.CompletionText")
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout.split()
        self.assertEqual(offered("ws up"), ["update"])
        self.assertEqual(offered("ws re"), ["reconcile", "record", "resume"])
        self.assertEqual(offered("ws reconcile --l"), ["--list"])
        self.assertEqual(offered("ws re --list", 5), ["reconcile", "record", "resume"])
        self.assertIn("reconcile", offered("ws "))
        self.assertFalse((self.root / "mise.which").exists(), "the profile asked mise for an interpreter")

    @needs_binary
    def test_the_wrapper_starts_the_copy_by_its_path_and_asks_mise_nothing(self):
        source = (REPO / "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera").read_text()
        body = re.search(r"^function ws \{\n.*?^\}", source, re.M | re.S).group()
        self.assertIn("Join-Path $env:LOCALAPPDATA 'workstation\\bin\\ws.exe'", body)
        self.assertIn("& $wsBin @args", body)
        for gone in ("ws.py", "mise -C $env:USERPROFILE which", "$py"):
            self.assertNotIn(gone, body)
        result = self.ps("wse 'two words'; Write-Output ('exit=' + $LASTEXITCODE)")
        self.assertIn("two words\nexit=7", result.stdout, result.stderr)
        self.assertFalse((self.root / "mise.which").exists(), "the profile asked mise for an interpreter")

    def test_a_missing_copy_says_the_command_and_returns_127(self):
        self.pointer.unlink()
        result = self.ps("ws status --json; Write-Output ('exit=' + $LASTEXITCODE); ws reconcile --list; Write-Output ('exit=' + $LASTEXITCODE)")
        self.assertEqual([line for line in result.stdout.splitlines() if line.startswith("exit=")], ["exit=127", "exit=127"], result.stderr)
        said = " ".join((result.stdout + result.stderr).split())
        self.assertEqual(said.count("run update-windows puts it back"), 2, said)
        self.assertIn("ws.exe is missing", said)
        # Completion has nothing to offer and says nothing.
        result = self.ps("(TabExpansion2 'ws up' 5).CompletionMatches.CompletionText")
        self.assertNotIn("update", result.stdout)

    def test_a_copy_that_cannot_be_started_is_127_not_the_last_status(self):
        self.pointer.chmod(0o644)
        result = self.ps("$global:LASTEXITCODE = 0; ws reconcile --list 2>$null; Write-Output ('exit=' + $LASTEXITCODE)")
        self.assertEqual([line for line in result.stdout.splitlines() if line.startswith("exit=")], ["exit=127"], result.stderr)

    def test_the_old_function_still_reaches_the_binary(self):
        # The function a PowerShell opened before the switch still has: it runs ws.py on
        # mise's Python, and ws.py (the notice, from stage 2.8a) says once that the shell is
        # stale and hands the command to the copy, whose output and status come back as
        # they are.
        calls = self.root / "binary.calls"
        # (Where this test runs, the Python's idea of the pointer is the Linux one.)
        for where in (self.local / "workstation/bin/ws.exe", self.home / ".local/bin/ws"):
            self.write(where, f'#!/bin/sh\necho "$*" >>"{calls}"\necho "the binary ran: $*"\nexit 4\n', 0o755)
        self.fake("mise", f'[ "$3" = which ] && echo "{sys.executable}"')
        old = self.write(self.root / "old.ps1", (Path(__file__).parent / "old_wrappers/ps1").read_text())
        env = {k: v for k, v in os.environ.items() if k not in ("WS_SELF", "WS_NATIVE")}
        env.update(USERPROFILE=str(self.home), WORKSTATION_REPO=str(REPO), LOCALAPPDATA=str(self.local))
        result = subprocess.run(["pwsh", "-NoProfile", "-Command", f". '{old}'; ws reconcile --list; Write-Output ('exit=' + $LASTEXITCODE)"],
                                env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual(result.stdout.splitlines(), ["the binary ran: reconcile --list", "exit=4"], result.stderr)
        self.assertEqual(calls.read_text().splitlines(), ["reconcile --list"])
        self.assertEqual(result.stderr.count("ws: this shell's ws is from before an update: open a new shell"), 1, result.stderr)

    def test_windows_update_passes_flags_to_mise(self):
        # -Pulled skips network and exercises the actual Windows task's argument binding.
        env = dict(os.environ, USERPROFILE=str(self.home))
        result = subprocess.run(["pwsh", "-NoProfile", "-File", str(REPO / "scripts/update.ps1"),
                                 "-Pulled", "--skip", "tools"], env=env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(), ["-C", str(self.home), "bootstrap", "--only", "dotfiles,tools", "--yes", "--skip", "tools"])

    def test_windows_update_runs_shared_maintenance_after_success(self):
        # Copy only the entrypoint and provide a recording bootstrap. No real
        # user integration, registry, installer, or network operation can run.
        repo = self.home / "update-fixture"
        (repo / "scripts").mkdir(parents=True)
        script = repo / "scripts/update.ps1"
        script.write_text((REPO / "scripts/update.ps1").read_text())
        (repo / "bootstrap.ps1").write_text(
            "param($RepoPath, [switch]$MaintenanceOnly, [switch]$SkipKeyGen, [switch]$SkipElevated)\n"
            "if (-not $MaintenanceOnly -or -not $SkipKeyGen -or -not $SkipElevated) { throw 'unsafe update' }\n"
            "Write-Output 'maintenance'; exit 0\n")
        result = subprocess.run(["pwsh", "-NoProfile", "-File", str(script), "-Pulled"],
                                env=dict(os.environ, USERPROFILE=str(self.home)), capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines()[-1], "maintenance")
