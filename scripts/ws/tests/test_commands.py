"""The commands this Python still serves, and the one place it hands the ws binary's own
commands to it: nothing here has a copy of them."""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import shutil
import re
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

from helpers import REPO, WS_BIN, WS_CMD, Scratch, needs_binary
from wslib import backup, bench, cli, core, history, resume, workflows, workspace


class Commands(Scratch):
    def test_the_python_has_no_completion_and_the_binary_offers_every_public_command(self):
        # Completion is the binary's (crates/ws/src/complete.rs); this program keeps only the
        # list the gate reads, and it is the binary's list, in the binary's order.
        self.assertFalse(hasattr(cli, "complete"))
        self.assertIn("complete", core.PORTED)
        rust = (REPO / "crates/ws/src/complete.rs").read_text()
        listed = re.search(r"const COMPLETED: &\[&str\] = &\[(.*?)\];", rust, re.S)
        assert listed
        self.assertEqual(tuple(re.findall(r'"([a-z_-]+)"', listed.group(1))), cli.COMPLETED)

    @needs_binary
    def test_every_public_command_is_completed_by_the_binary(self):
        for cmd in cli.COMPLETED:
            p = subprocess.run([*WS_CMD, "complete", cmd[:2]], capture_output=True, text=True, timeout=30)
            self.assertEqual(p.returncode, 0, p.stderr)
            self.assertIn(cmd, p.stdout.splitlines())

    def test_all_public_commands_have_help(self):
        # Help for workflows must not invoke tools, open an editor, or write state.
        for cmd in ("runs", "bench", "resume", "backup", "services", "debug"):
            with mock.patch.object(core, "run", side_effect=AssertionError("help ran a command")), redirect_stdout(io.StringIO()):
                try:
                    code = cli.main([cmd, "--help"])
                except SystemExit as error:
                    code = error.code
                self.assertEqual(code, 0)


DELETED = ("apply", "reconcile", "baseline", "dotfiles", "diffs", "commands")


class NativeDispatch(Scratch):
    """Commands the ws binary owns (cli.rs NATIVE) reach it through cli.main and nowhere
    else, and nothing that remains here could run one itself."""

    def setUp(self) -> None:
        super().setUp()
        self.calls = self.state / "binary.calls"
        self.binary = str(self.fake("ws-binary", f'printf "%s|%s\\n" "$*" "$WS_DISPATCH_DEPTH" >> "{self.calls}"; exit 5'))

    def started_by_the_binary(self, native=tuple(sorted(core.PORTED)), depth: int = 1):
        return mock.patch.multiple(core, BINARY=self.binary, BINARY_NATIVE=frozenset(native), DEPTH=depth)

    def test_nothing_that_remains_needs_what_is_deleted(self):
        # Every Python file that stays, parsed: no import of a deleted module anywhere in it
        # (inside a function included), no module looked up by a name made at run time other
        # than the four workflow commands, and the files themselves are gone.
        import ast

        ws = REPO / "scripts/ws"
        for name in DELETED:
            self.assertFalse((ws / "wslib" / f"{name}.py").exists(), name)
        files = [ws / "ws.py", *sorted((ws / "wslib").glob("*.py")), *sorted((ws / "tests").glob("*.py"))]
        self.assertGreater(len(files), 20)
        for file in files:
            for node in ast.walk(ast.parse(file.read_text(encoding="utf-8"))):
                where = f"{file.relative_to(REPO)}:{getattr(node, 'lineno', 0)}"
                if isinstance(node, ast.ImportFrom):
                    module = node.module or ""
                    ours = node.level > 0 or module == "wslib" or module.startswith("wslib.")
                    if ours:
                        self.assertNotIn(module.split(".")[-1], DELETED, where)
                        if module in ("", "wslib"):
                            self.assertFalse({a.name for a in node.names} & set(DELETED), where)
                elif isinstance(node, ast.Import):
                    for alias in node.names:
                        if alias.name.startswith("wslib."):
                            self.assertNotIn(alias.name.split(".")[-1], DELETED, where)
                elif isinstance(node, ast.Call) and getattr(node.func, "id", getattr(node.func, "attr", "")) in ("import_module", "__import__"):
                    # One dynamic import, and the names it is given are these four.
                    self.assertEqual(file.name, "cli.py", where)
        source = (ws / "wslib/cli.py").read_text(encoding="utf-8")
        self.assertEqual(source.count("import_module("), 1)
        self.assertIn('if cmd in ("runs", "bench", "resume", "backup"):\n        from importlib import import_module', source)

    def test_every_native_command_is_dispatched_only_by_the_choke_point(self):
        # Each of them, whatever follows it, goes to the binary from cli.main.
        for cmd in sorted(core.PORTED):
            with self.started_by_the_binary():
                rc = cli.main([cmd, "--anything", "two words"])
            self.assertEqual(rc, 5, cmd)
            self.assertEqual(self.calls.read_text().splitlines()[-1], f"{cmd} --anything two words|2")
        self.assertEqual(len(self.calls.read_text().splitlines()), len(core.PORTED))
        # And each is one the binary has (cli.rs NATIVE); the binary may have more, still
        # served here until its release is pinned (scripts/lib/ws-ported.sh).
        rust = (REPO / "crates/ws/src/cli.rs").read_text(encoding="utf-8")
        native = re.search(r"pub const NATIVE: &\[&str\] = &\[(.*?)\];", rust, re.S)
        self.assertLessEqual(set(core.PORTED), set(re.findall(r'"([^"]+)"', native.group(1))))

    def test_a_native_command_goes_to_the_binary_when_the_binary_started_python(self):
        with self.started_by_the_binary(native=("status", "update")):
            rc = cli.main(["status", "--json"])
        self.assertEqual(rc, 5)
        self.assertEqual(self.calls.read_text(), "status --json|2\n")

    def test_started_directly_a_native_command_goes_to_the_pointer(self):
        # No binary started this program (a shell opened before the wrappers switched): the
        # command goes to this host's active ws, and with none there it says how to get one.
        from contextlib import redirect_stderr

        with mock.patch.multiple(core, BINARY=None, BINARY_NATIVE=frozenset()), redirect_stderr(io.StringIO()) as err:
            rc = cli.main(["status"])
        self.assertEqual(rc, 127)
        self.assertIn("is the ws program's now", err.getvalue())
        self.assertIn(".local/bin/ws is missing: mise -C ~ run update puts it back", err.getvalue().replace("\\", "/"))
        pointer = self.home / ".local/bin/ws"
        self.write(pointer, f'#!/bin/sh\nprintf "%s|%s\\n" "$*" "$WS_DISPATCH_DEPTH" >>"{self.calls}"\nexit 6\n', 0o755)
        with mock.patch.multiple(core, BINARY=None, BINARY_NATIVE=frozenset(), IS_WINDOWS=False):
            rc = cli.main(["reconcile", "--list"])
        self.assertEqual(rc, 6)
        self.assertEqual(self.calls.read_text(), "reconcile --list|1\n")

    def test_a_command_python_still_owns_is_not_handed_over(self):
        # `health` is still this program's, and reaches the place where a command is
        # either handed to the binary or kept (the usage text returns before it, so it
        # would not show a command being handed over by mistake).
        with self.started_by_the_binary(), redirect_stdout(io.StringIO()) as out:
            rc = cli.main(["health", "--help"])
        self.assertEqual(rc, 0)
        self.assertIn("usage: ws health", out.getvalue())
        self.assertFalse(self.calls.exists())

    def test_a_binary_that_serves_health_gets_it_back(self):
        # From 0.1.14 the binary runs `health` itself and says so, with the names of the
        # three routes it serves that are not commands. Started by such a binary, this
        # program hands `health` back; started by an older one (the test above) it serves it.
        routes = ("palette", "_preview", "usage")
        with self.started_by_the_binary(native=(*core.PORTED, "health", *routes)):
            rc = cli.main(["health", "--report"])
        self.assertEqual(rc, 5)
        self.assertEqual(self.calls.read_text(), "health --report|2\n")
        # The route names are not commands: as words they are the palette's search, here as
        # in the binary, and are never handed over.
        self.calls.unlink()
        self.fake("mise", "echo '[]'")
        for word in routes:
            self.assertNotIn(word, cli.SUBCOMMANDS)
        with self.started_by_the_binary(native=(*core.PORTED, "health", *routes)), redirect_stdout(io.StringIO()) as out:
            rc = cli.main(["palette", "zzz-no-such-word"])
        self.assertEqual((rc, out.getvalue()), (0, ""))
        self.assertFalse(self.calls.exists())

    def test_help_and_actions_are_the_binarys(self):
        # Their branches are gone and they are in PORTED. Started by a binary that does not
        # list them (one older than 0.1.13) they are refused: never served, never sent
        # elsewhere. (With no binary behind this program they go to the pointer:
        # test_wrappers.py, through the old shell functions.)
        from contextlib import redirect_stderr
        from wslib import catalog

        self.assertFalse(hasattr(catalog, "help_text"))
        for command in ("help", "actions"):
            self.assertIn(command, core.PORTED)
            self.assertIn(command, cli.SUBCOMMANDS)
            with mock.patch.multiple(core, BINARY="/old/ws", BINARY_NATIVE=frozenset({"status"})), \
                    redirect_stderr(io.StringIO()) as err, redirect_stdout(io.StringIO()) as out:
                rc = cli.main([command])
            self.assertEqual((rc, out.getvalue()), (127, ""), command)
            self.assertIn("too old to have it", err.getvalue())
        self.assertFalse(self.calls.exists())

    def test_a_palette_ws_action_for_a_native_command_reaches_the_binary(self):
        from wslib import palette
        from wslib.catalog import Action

        action = Action(id="t", title="t", kind="read", ws=["status", "--json"])
        with self.started_by_the_binary():
            rc = palette.dispatch(action)
        self.assertEqual(rc, 5)
        self.assertEqual(self.calls.read_text(), "status --json|2\n")

    def test_every_catalogue_ws_action_for_a_native_command_reaches_the_binary(self):
        from wslib import catalog, palette

        native = [a for a in catalog.load().actions if a.runner == "ws" and a.ws and a.ws[0] in core.PORTED and not a.pick]
        self.assertTrue(native, "the catalogue has ws actions for native commands")
        # The cheatsheet entry (`ws help`) is one of them since its Python was deleted.
        self.assertIn(["help"], [a.ws for a in native])
        with self.started_by_the_binary(), mock.patch.object(palette.ui, "confirm", return_value=True):
            for action in native:
                self.assertEqual(palette.dispatch(action, yes=True), 5, action.id)
        self.assertEqual(len(self.calls.read_text().splitlines()), len(native))

    def test_an_older_binary_is_not_sent_what_it_does_not_run(self):
        # The checkout is newer than the binary that started this program: the binary named
        # only `update` as its own. `status` must not go back to it (it would only forward it
        # here again), and there is no copy of it here: it stops, with the way to a newer ws.
        from contextlib import redirect_stderr

        with self.started_by_the_binary(native=("update",)), redirect_stderr(io.StringIO()) as err:
            rc = cli.main(["status"])
        self.assertEqual(rc, 127)
        self.assertIn(f"ws status is the ws program's now, and the one that started this ({self.binary}) is too old to have it", err.getvalue())
        self.assertIn("mise -C ~ run update", err.getvalue())
        self.assertFalse(self.calls.exists())

    def test_a_native_command_with_no_binary_says_what_to_run(self):
        from contextlib import redirect_stderr

        with mock.patch.object(core, "BINARY", None), redirect_stderr(io.StringIO()) as err:
            rc = core.native(["status"])
        self.assertEqual(rc, 127)
        self.assertIn("mise -C ~ run update", err.getvalue())

    def test_preview_callbacks_reenter_the_binary(self):
        with mock.patch.object(core, "BINARY", "/x/ws"):
            self.assertEqual(core.self_argv("_preview", "d"), ["/x/ws", "_preview", "d"])
        with mock.patch.object(core, "BINARY", None):
            self.assertEqual(core.self_argv("_preview")[1:], [str(core.WS_PY), "_preview"])

    def test_the_hand_off_variables_do_not_reach_other_programs(self):
        # An editor or a shell this program starts must not look "started by the binary".
        code = "import os, sys; sys.path.insert(0, sys.argv[1]); from wslib import core; print(core.BINARY, core.DEPTH, 'WS_SELF' in os.environ, 'WS_DISPATCH_DEPTH' in os.environ)"
        code = code.replace("print(core.BINARY, core.DEPTH,", "print(core.BINARY, core.DEPTH, sorted(core.BINARY_NATIVE), 'WS_NATIVE' in os.environ,")
        env = dict(os.environ, WS_SELF="/x/ws", WS_DISPATCH_DEPTH="2", WS_NATIVE="status,update")
        out = subprocess.run([sys.executable, "-c", code, str(REPO / "scripts/ws")], env=env, capture_output=True, text=True)
        self.assertEqual(out.stdout.strip(), "/x/ws 2 ['status', 'update'] False False False", out.stderr)


class Journal(Scratch):
    def test_latest_uses_creation_order_even_with_reverse_uuid_order(self):
        with mock.patch("wslib.history.uuid.uuid4", side_effect=[mock.Mock(hex="f" * 32), mock.Mock(hex="0" * 32)]):
            first = history.create("runs")
            history.save(first, {"id": first.name})
            second = history.create("runs")
            history.save(second, {"id": second.name})
        self.assertEqual(history.find("runs", "latest")[0], second)

    def invoke(self, *args, cwd=None):
        return subprocess.run([*WS_CMD, *args],
                              cwd=cwd or self.home, capture_output=True, text=True)

    def test_capture_exit_output_and_rerun_argv_in_original_directory(self):
        value = 'two words; $(touch nope) "quotes"'
        command = [sys.executable, "-c", "import os,sys; print(os.getcwd()); print(sys.argv[1]); sys.exit(7)", value]
        result = self.invoke("runs", "start", "--", *command)
        self.assertEqual(result.returncode, 7, result.stderr)
        record = history.records("runs")[0]
        self.assertEqual(record["argv"], command)
        self.assertEqual(record["exit_code"], 7)
        output = self.state / "runs" / record["id"] / "output.log"
        self.assertIn(value, output.read_text())
        self.assertEqual(output.stat().st_mode & 0o777, 0o600)
        self.assertFalse((self.home / "nope").exists())
        self.assertIn(value, self.invoke("runs", "search", value, "--id", record["id"]).stdout)
        result = self.invoke("runs", "rerun", record["id"], cwd=self.root)
        self.assertEqual(result.returncode, 7)
        self.assertIn(str(self.home), result.stdout)
        self.assertEqual(len(history.records("runs")), 2)

    def test_missing_program_is_recorded_and_bad_ids_cannot_escape_store(self):
        result = self.invoke("runs", "start", "--", "/no/such/program")
        self.assertEqual(result.returncode, 127)
        self.assertEqual(history.records("runs")[0]["exit_code"], 127)
        self.assertNotEqual(self.invoke("runs", "show", "../../outside").returncode, 0)

    def test_failed_filter_and_stale_process(self):
        self.invoke("runs", "start", "--", sys.executable, "-c", "pass")
        self.invoke("runs", "start", "--", sys.executable, "-c", "raise SystemExit(3)")
        found = json.loads(self.invoke("runs", "list", "--failed", "--json").stdout)
        self.assertEqual([r["exit_code"] for r in found], [3])
        record = {"status": "running", "host": history.context(self.home)["host"], "pid": 999999999}
        self.assertEqual(history.status(record), "interrupted")


class Workflows(Scratch):
    def test_service_worktrees_get_different_endpoints(self):
        paths = [self.root / "project", self.root / "other"]
        endpoints = []
        for path in paths:
            (path / ".git").mkdir(parents=True)
            with mock.patch("pathlib.Path.cwd", return_value=path), mock.patch.object(core, "run") as run:
                run.return_value.returncode = 0
                workflows.main(["up", "-D"], command="services")
            args = run.call_args.args[0]
            self.assertEqual(args[:5], ["mise", "exec", "process-compose", "--", "process-compose"])
            self.assertIn("--use-uds", args)
            self.assertEqual(args[-2:], ["up", "-D"])
            endpoints.append(args[args.index("--unix-socket") + 1])
        self.assertNotEqual(*endpoints)

    def test_debug_check_stops_when_recording_fails(self):
        with mock.patch.object(core, "which", return_value="/usr/bin/rr"), mock.patch.object(core, "run") as run:
            run.return_value.returncode = 2
            self.assertEqual(workflows.main(["check"], command="debug"), 2)
            self.assertEqual(run.call_count, 1)
            self.assertEqual(run.call_args.args[0][:2], ["rr", "record"])

    def test_resume_note_and_reopen_use_existing_workspace(self):
        path = self.home / "projects" / "example"
        (path / ".git").mkdir(parents=True)
        with mock.patch.object(workspace, "discover", return_value=[workspace.describe(path)]):
            self.assertEqual(resume.main([str(path), "--note", "Investigate the flaky test"]), 0)
            with mock.patch.object(workspace, "open_project", return_value=0) as opened:
                self.assertEqual(resume.main([str(path), "--cd"]), 0)
        self.assertEqual(opened.call_args.args[0].path, path)
        self.assertTrue(opened.call_args.kwargs["cd_only"])
        self.assertIn("flaky", resume.note_path(workspace.describe(path)).read_text())

    def test_benchmark_comparison_refuses_unrelated_hosts(self):
        ids = []
        for host, mean in (("one", 2.0), ("two", 1.0)):
            path = history.create("bench")
            history.save(path, {"id": path.name, "host": host, "platform": "linux", "cwd": str(self.home),
                                "command": "mise run build", "revision": "abc", "dirty": False,
                                "result": {"mean": mean, "stddev": 0.01}})
            ids.append(path.name)
        self.assertEqual(bench.main(["compare", *ids]), 2)
        with redirect_stdout(io.StringIO()) as out:
            self.assertEqual(bench.main(["compare", *ids, "--allow-mismatch"]), 0)
        self.assertIn("-50.00%", out.getvalue())


class Backups(Scratch):
    def configure_backup(self):
        data = self.home / "notes with spaces"
        data.mkdir()
        self.write(core.config_dir() / "backup.toml",
                   f'repository = "{self.root}/backup"\npaths = [{json.dumps(str(data))}]\nexclude = ["node_modules"]\n')
        return data

    def test_backup_requires_explicit_configuration(self):
        for key in ("RESTIC_REPOSITORY", "RESTIC_REPOSITORY_FILE"):
            os.environ.pop(key, None)
        with mock.patch.object(core, "run", side_effect=AssertionError("must not run restic")):
            self.assertEqual(backup.main(["run"]), 2)

    def test_backup_delegates_paths_and_failure_to_mise_restic(self):
        path = self.configure_backup()
        with mock.patch.object(core, "run") as run:
            run.return_value.returncode = 3
            self.assertEqual(backup.main(["run", "--dry-run"]), 3)
        args = run.call_args.args[0]
        self.assertEqual(args[:7], ["mise", "-C", str(self.home), "exec", "restic", "--", "restic"])
        self.assertEqual(args[-6:], ["backup", "--dry-run", "--exclude", "node_modules", "--", str(path)])

    def test_restore_refuses_nonempty_target(self):
        self.configure_backup()
        target = self.root / "restore"
        self.write(target / "keep", "valuable")
        with mock.patch.object(core, "run", side_effect=AssertionError("must not restore")):
            self.assertEqual(backup.main(["restore", "latest", "--target", str(target)]), 2)
        self.assertEqual((target / "keep").read_text(), "valuable")

    def test_verify_uses_disposable_target_and_propagates_failure(self):
        self.configure_backup()
        with mock.patch.object(core, "run") as run:
            run.return_value.returncode = 9
            self.assertEqual(backup.main(["verify", "latest", "--include", "/notes"]), 9)
        args = run.call_args.args[0]
        self.assertIn("--verify", args)
        self.assertIn("/notes", args)
        self.assertFalse(Path(args[args.index("--target") + 1]).exists())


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
        # one (WS_BIN; helpers.py tells it which Python and ws.py to forward to), else a
        # stand-in that hands every command to this tree's ws.py, which is enough for what the
        # Python serves (the usage text, open; completion and help need the binary). mise is asked for no interpreter: a `which` would
        # be answered with nothing.
        self.local = self.root / "local app data"
        self.pointer = self.local / "workstation/bin/ws.exe"
        if WS_BIN:
            # A script that starts it, never a link to it: a test here writes its own stand-in
            # at this path, and through a link that would overwrite the binary itself.
            self.write(self.pointer, f'#!/bin/sh\nexec "{WS_BIN}" "$@"\n', 0o755)
        else:
            self.write(self.pointer, f'#!/bin/sh\nWS_SELF="$0" WS_NATIVE="" exec "{sys.executable}" "{REPO}/scripts/ws/ws.py" "$@"\n', 0o755)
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
        # mise's Python, and ws.py takes a ported command to the copy.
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
