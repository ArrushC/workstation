"""The one place this Python hands the ws binary's commands and routes to it. It serves none
of them itself: nothing here has a copy of any (stage 2.6c removed the last four, `resume`,
`backup`, `services` and `debug`, after 0.1.19 ran them all natively), and what each command
does is tested in crates/ws, held to the records of what this Python did."""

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
from wslib import cli, core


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

    # (Until stage 2.6c `test_all_public_commands_have_help` held the Python's own help for
    # `resume`, `backup`, `services` and `debug` to running nothing. Their help is the
    # binary's: the parser records' help lines and the tools' and resume's references hold
    # it there, starting nothing; here each is handed over, whoever asks: NativeDispatch.)


DELETED = ("apply", "reconcile", "baseline", "dotfiles", "diffs", "commands", "palette", "catalog", "runs", "bench",
           "resume", "backup", "workflows", "workspace", "history", "ui")
# What core.py had for the commands that went at stage 2.6c, and nothing that stays uses;
# and the three it had kept with no caller at all (`read_bytes`, `stamp`, `OS`), removed by the
# owner's decision on #251.
CORE_DELETED = ("WS_DIR", "home", "repo", "state_dir", "config_dir", "expand", "tilde", "which", "run", "mise_argv",
                "atomic_write", "private_dir", "now_iso", "color_on", "paint", "interactive", "shell_join",
                "read_bytes", "stamp", "OS")
# What the binary of each release listed as its own when it started this program (WS_NATIVE).
COMMANDS_0_1_13 = ("edit", "diff", "status", "record", "update", "baseline", "apply", "reconcile", "complete", "help", "actions")
LISTED_0_1_14 = (*COMMANDS_0_1_13, "health", "palette", "_preview", "usage")
# 0.1.15 listed the same (it forwarded `open` here, and answered three read-only forms of it
# itself without listing it); 0.1.16 runs all of `open`.
LISTED_0_1_16 = (*LISTED_0_1_14, "open")
# 0.1.17 runs `runs` and `bench` itself (stage 2.5); their Python is gone (stage 2.5c).
LISTED_0_1_17 = (*LISTED_0_1_16, "runs", "bench")
# 0.1.18 runs `backup`, `debug` and `services` itself (stage 2.6a), and forwarded `resume`.
LISTED_0_1_18 = (*LISTED_0_1_17, "backup", "debug", "services")
# 0.1.19 runs `resume` itself too (stage 2.6b) and forwards nothing. The Python of all four
# is gone (stage 2.6c): an older binary that forwards one of them is told to update.
LISTED_0_1_19 = (*LISTED_0_1_18, "resume")
# Every kind of invocation, with the route it must take (phase 2 plan, section 6b). The
# words are chosen to be awkward: a search word that is a route's name, a search word that
# is a command's name in another case, a command after a search word, an empty word, spaces.
INVOCATIONS = (
    ([], "palette"),
    (["rebuild", "python"], "palette"),
    (["two words", "", "x"], "palette"),
    (["palette"], "palette"),
    (["usage", "--help"], "palette"),
    (["Health"], "palette"),
    (["frobnicate", "health", "--report"], "palette"),
    (["--version"], "palette"),
    (["-x"], "palette"),
    (["_preview"], "_preview"),
    (["_preview", "/a dir/p", "17"], "_preview"),
    (["_preview", "/a dir/p", "--safe", "a b"], "_preview"),
    (["-h"], "usage"),
    (["--help"], "usage"),
    (["--help", "health"], "usage"),
    (["health"], "health"),
    (["health", "--report"], "health"),
    (["health", "--help"], "health"),
    (["update", "--yes"], "update"),
    (["status", "--json"], "status"),
    (["help", "two words"], "help"),
    (["complete", "open", ""], "complete"),
    (["open"], "open"),
    (["open", "a project", "--cd"], "open"),
    (["open", "--", "-dash"], "open"),
    (["runs"], "runs"),
    (["runs", "start", "--", "two words", ""], "runs"),
    (["bench", "compare", "a b", "--", "-x"], "bench"),
    (["resume"], "resume"),
    (["resume", "a project", "--cd"], "resume"),
    (["resume", "--note", "", "--", "-dash"], "resume"),
    (["backup", "restore", "latest", "--target", "a dir"], "backup"),
    (["services"], "services"),
    (["services", "--", "two words", ""], "services"),
    (["debug", "record", "--", "./a b", "-x"], "debug"),
)
# What this program still has (nothing, from stage 2.6c), and of it what the current binary
# forwards to it (nothing, from 0.1.19).
STILL_PYTHON = ()
FORWARDED = ()
# Native in the binary and still served here for whoever forwarded them: none (until stage
# 2.6c, `backup`, `debug`, `resume` and `services`).
MOVING = ()


class BinaryRecorder(Scratch):
    """A stand-in for the ws binary that records each start (its arguments, the hand-off
    count, what the shell's wrapper passed down), and the three ways this program is
    started: by a binary that lists what it serves, by an older one, by nothing."""

    def setUp(self) -> None:
        super().setUp()
        self.calls = self.state / "binary.calls"
        # One JSON line a start: the arguments as received (so their boundaries show), the
        # hand-off count, and what the shell's wrapper passed down.
        recorder = self.write(self.root / "recorder.py", (
            "import json, os, sys\n"
            f"open(r'{self.calls}', 'a').write(json.dumps({{'argv': sys.argv[1:], 'depth': os.environ.get('WS_DISPATCH_DEPTH'), "
            "'out': os.environ.get('WS_OUT'), 'shell': os.environ.get('WS_SHELL'), 'self': os.environ.get('WS_SELF'), "
            "'native': os.environ.get('WS_NATIVE')}) + '\\n')\n"
            "sys.exit(int(os.environ.get('RECORDER_EXIT', '5')))\n"))
        self.binary = str(self.fake("ws-binary", f'exec "{sys.executable}" "{recorder}" "$@"'))

    def started_by_the_binary(self, native=LISTED_0_1_19, depth: int = 1):
        return mock.patch.multiple(core, BINARY=self.binary, BINARY_NATIVE=frozenset(native), DEPTH=depth)

    def started_by_nothing(self):
        return mock.patch.multiple(core, BINARY=None, BINARY_NATIVE=frozenset(), DEPTH=0, IS_WINDOWS=False)

    def a_pointer(self) -> None:
        pointer = self.home / ".local/bin/ws"
        self.write(pointer, f'#!/bin/sh\nRECORDER_EXIT=6 exec "{self.binary}" "$@"\n', 0o755)

    def seen(self) -> list[dict]:
        return [json.loads(line) for line in self.calls.read_text().splitlines()] if self.calls.exists() else []

    def quietly(self, argv: list[str]) -> tuple[int, str, str]:
        from contextlib import redirect_stderr

        with redirect_stdout(io.StringIO()) as out, redirect_stderr(io.StringIO()) as err:
            try:
                rc = cli.main(list(argv))
            except SystemExit as error:  # argparse's --help
                rc = error.code
        return rc, out.getvalue(), err.getvalue()


class NativeDispatch(BinaryRecorder):
    """What the ws binary owns (its commands, cli.rs NATIVE, and the three routes that are
    not commands, ROUTES) reaches it through cli.main and nowhere else, whoever started
    this program, and nothing that remains here could serve any of it."""

    def test_nothing_that_remains_needs_what_is_deleted(self):
        # Every Python file that stays, parsed: no import of a deleted module anywhere in it
        # (inside a function included), no module looked up by a name made at run time (the
        # one there was, for `resume` and `backup`, went at stage 2.6c), no use of a helper
        # that went, and the files themselves are gone: what is left of the package is the
        # entry, cli.py and core.py.
        import ast

        ws = REPO / "scripts/ws"
        for name in DELETED:
            self.assertFalse((ws / "wslib" / f"{name}.py").exists(), name)
        self.assertEqual(sorted(p.name for p in (ws / "wslib").glob("*.py")), ["__init__.py", "cli.py", "core.py"])
        for name in CORE_DELETED:
            self.assertFalse(hasattr(core, name), name)
        files = [ws / "ws.py", *sorted((ws / "wslib").glob("*.py")), *sorted((ws / "tests").glob("*.py"))]
        self.assertGreaterEqual(len(files), 12)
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
                    self.fail(f"{where}: a module looked up by a name made at run time")
                elif isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id in ("ui", "core"):
                    # Nothing that stays uses a helper that went: with the palette, or with
                    # the last of the commands (stage 2.6c).
                    self.assertNotEqual(node.value.id, "ui", where)
                    self.assertNotIn((node.value.id, node.attr), (("core", "shell_name"), ("core", "mise"), ("core", "self_argv"),
                                                                  ("core", "WS_PY")), where)
                    self.assertNotIn(node.attr, CORE_DELETED, where)
        source = (ws / "wslib/cli.py").read_text(encoding="utf-8")
        self.assertNotIn("import_module", source)
        self.assertNotIn("importlib", source)

    def test_the_lists_say_who_serves_what(self):
        # PORTED is what this program no longer has: every name in it is the binary's (a
        # command in cli.rs NATIVE or a route in ROUTES), the routes are the binary's three
        # by the same names, no route is a command name (it would stop being a search word),
        # and every command is either the binary's or one this program still serves. From
        # stage 2.6c nothing is on its way and this program serves nothing: PORTED is every
        # command the binary has and every route.
        rust = (REPO / "crates/ws/src/cli.rs").read_text(encoding="utf-8")
        listed = lambda name: tuple(re.findall(r'"([^"]+)"', re.search(rf"pub const {name}: &\[&str\] = &\[(.*?)\];", rust, re.S).group(1)))  # noqa: E731
        native, routes = listed("NATIVE"), listed("ROUTES")
        # From 0.2.0 (stage 2.7) the binary forwards nothing and has no FORWARDED list at all.
        self.assertNotIn("pub const FORWARDED", rust)
        forwarded = ()
        self.assertEqual(cli.ROUTES, routes)
        # A command on its way (native, its Python not yet deleted) is not PORTED.
        self.assertEqual(set(core.PORTED), (set(native) - set(MOVING)) | set(routes))
        self.assertEqual(set(core.PORTED), set(native) | set(routes))
        self.assertEqual(set(LISTED_0_1_19), set(native) | set(routes))
        self.assertFalse(set(cli.ROUTES) & set(cli.SUBCOMMANDS))
        self.assertEqual(set(cli.SUBCOMMANDS), set(native) | set(forwarded))
        # What the binary forwards, and what is on its way, is what this program still
        # serves, and nothing else is.
        self.assertEqual(tuple(sorted(forwarded)), FORWARDED)
        self.assertEqual(tuple(sorted({*forwarded, *MOVING})), STILL_PYTHON)
        self.assertFalse(set(STILL_PYTHON) & set(core.PORTED))
        # The usage text and the palette's own words are not in this program any more.
        self.assertFalse(hasattr(cli, "USAGE"))

    def test_the_route_of_every_kind_of_invocation(self):
        for argv, want in INVOCATIONS:
            self.assertEqual(cli.route(list(argv)), want, argv)
        for command in cli.SUBCOMMANDS:
            self.assertEqual(cli.route([command, "anything"]), command)
        # Decided by the first word alone, exactly as written: no prefix, no other case.
        for word in ("health ", "HEALTH", "heal", "-help", "--Help", "_previews", " _preview", "open\n"):
            self.assertEqual(cli.route([word]), "palette", repr(word))

    def test_started_by_a_binary_that_lists_it_everything_ported_goes_back_to_it_as_it_came(self):
        # 0.1.16: the routes, health and `open` are in what the binary listed. Each
        # invocation is handed back once, with exactly its arguments (none, an empty one and
        # one with spaces included), one hand-off counted, the binary's own exit status
        # returned, and the shell's hand-back file and name still in the environment.
        os.environ["WS_OUT"] = str(self.root / "hand back")
        os.environ["WS_SHELL"] = "nu"
        for argv, want in INVOCATIONS:
            self.calls.unlink(missing_ok=True)
            with self.started_by_the_binary():
                rc, out, err = self.quietly(argv)
            self.assertEqual((rc, out, err), (5, "", ""), argv)
            self.assertEqual(self.seen(), [{"argv": list(argv), "depth": "2", "out": str(self.root / "hand back"),
                                            "shell": "nu", "self": None, "native": None}], want)
        for command in sorted(set(core.PORTED) - set(cli.ROUTES)):
            self.calls.unlink(missing_ok=True)
            with self.started_by_the_binary():
                self.assertEqual(self.quietly([command, "--anything", "two words"])[0], 5, command)
            self.assertEqual([c["argv"] for c in self.seen()], [[command, "--anything", "two words"]])

    def test_started_by_a_binary_too_old_for_a_route_it_is_refused_and_goes_nowhere(self):
        # 0.1.13 forwards the palette, the previews, the usage text and health here, and
        # lists none of them. This program no longer has them: sending one back would only
        # bring it here again (a loop), and it is not given to the pointer on that binary's
        # behalf. It stops: 127, nothing on stdout, the update named, nothing started. A
        # pointer is there, to show that it is not used.
        self.a_pointer()
        for argv, want in INVOCATIONS:
            if want in COMMANDS_0_1_13:
                continue
            with self.started_by_the_binary(native=COMMANDS_0_1_13):
                rc, out, err = self.quietly(argv)
            self.assertEqual((rc, out), (127, ""), argv)
            self.assertIn(f"is the ws program's now, and the one that started this ({self.binary}) is too old to have it: "
                          "mise -C ~ run update brings it up to date", err)
            self.assertEqual(err.count("\n"), 1, err)
        self.assertEqual(self.seen(), [])
        # What it says names the route as a person would ask for it.
        with self.started_by_the_binary(native=COMMANDS_0_1_13):
            said = {want: self.quietly(argv)[2].split(" is the ws program's now")[0] for argv, want in
                    (([], "palette"), (["_preview", "d", "1"], "_preview"), (["-h"], "usage"), (["health"], "health"))}
        self.assertEqual(said, {"palette": "ws: the ws palette", "_preview": "ws: ws _preview",
                                "usage": "ws: ws --help", "health": "ws: ws health"})
        # Words are named by the first of them: a search, or a command only the binary has.
        with self.started_by_the_binary(native=COMMANDS_0_1_13):
            for argv, begins in ((["rebuild", "python"], "ws: ws rebuild is"), (["--version"], "ws: ws --version is"),
                                 (["", "x"], "ws: the ws palette is")):
                self.assertTrue(self.quietly(argv)[2].startswith(begins), argv)
        # The way out is still open to that binary: `update` is its own and goes back to it.
        with self.started_by_the_binary(native=COMMANDS_0_1_13):
            self.assertEqual(self.quietly(["update"])[0], 5)
        self.assertEqual([c["argv"] for c in self.seen()], [["update"]])
        # A binary older still (one that listed only `update`) is told the same about a command.
        self.calls.unlink()
        for command in ("status", "help", "actions", "complete"):
            with self.started_by_the_binary(native=("update",)):
                rc, out, err = self.quietly([command])
            self.assertEqual((rc, out), (127, ""), command)
            self.assertIn(f"ws {command} is the ws program's now, and the one that started this ({self.binary}) is too old to have it", err)
        self.assertEqual(self.seen(), [])
        # `open` is the binary's from 0.1.16 and its Python is gone (stage 2.4c). A binary
        # that forwards it here (0.1.14 and 0.1.15 list the same) cannot be given it back:
        # refused, the update named, nothing started, no Python `open` to fall back to.
        for argv in (["open"], ["open", "a project", "--cd"], ["open", "--list"], ["open", "--help"]):
            with self.started_by_the_binary(native=LISTED_0_1_14):
                rc, out, err = self.quietly(argv)
            self.assertEqual((rc, out), (127, ""), argv)
            self.assertIn(f"ws open is the ws program's now, and the one that started this ({self.binary}) is too old to have it: "
                          "mise -C ~ run update brings it up to date", err)
        self.assertEqual(self.seen(), [])

    def test_started_by_no_binary_everything_ported_goes_to_the_pointer_as_it_came(self):
        # A shell opened before the wrappers switched runs ws.py itself. Every route this
        # program no longer has goes to this host's active ws: the same arguments, the first
        # hand-off, its exit status, and the wrapper's WS_OUT and WS_SHELL with it.
        self.a_pointer()
        os.environ["WS_OUT"] = str(self.root / "hand back")
        os.environ["WS_SHELL"] = "bash"
        for argv, want in INVOCATIONS:
            self.calls.unlink(missing_ok=True)
            with self.started_by_nothing():
                rc, out, err = self.quietly(argv)
            self.assertEqual((rc, out, err), (6, "", ""), argv)
            self.assertEqual(self.seen(), [{"argv": list(argv), "depth": "1", "out": str(self.root / "hand back"),
                                            "shell": "bash", "self": None, "native": None}], want)

    def test_started_by_no_binary_and_with_no_pointer_it_says_how_to_get_one(self):
        for argv, want in INVOCATIONS:
            with self.started_by_nothing():
                rc, out, err = self.quietly(argv)
            self.assertEqual((rc, out), (127, ""), argv)
            self.assertIn("is the ws program's now, and ", err)
            self.assertIn(".local/bin/ws is missing: mise -C ~ run update puts it back", err.replace("\\", "/"))
            self.assertEqual(err.count("\n"), 1, err)
        self.assertEqual(self.seen(), [])
        with self.started_by_nothing():
            self.assertTrue(self.quietly([])[2].startswith("ws: the ws palette is the ws program's now"))
            self.assertTrue(self.quietly(["--help"])[2].startswith("ws: ws --help is the ws program's now"))
            self.assertTrue(self.quietly(["update"])[2].startswith("ws: ws update is the ws program's now"))
        # A pointer that cannot be started is the same answer.
        self.write(self.home / ".local/bin/ws", "not a program\n", 0o644)
        with self.started_by_nothing():
            rc, _, err = self.quietly(["health"])
        self.assertEqual(rc, 127)
        self.assertIn("mise -C ~ run update puts it back", err)

    def test_what_a_binary_listed_is_believed_only_when_a_binary_started_this(self):
        # WS_NATIVE without WS_SELF (a stray variable in a shell): nobody started this
        # program, so nothing is "the binary's own" on that variable's word, and a command
        # goes where it goes for a shell still running ws.py: to this host's active binary.
        # Both are taken out of the environment. (Until stage 2.6c the command here was one
        # this program still had, `resume --help`, and it was served here.)
        code = ("import os, sys; sys.path.insert(0, sys.argv[1]); from wslib import core; "
                "print(core.BINARY, sorted(core.BINARY_NATIVE), 'WS_NATIVE' in os.environ)")
        env = {k: v for k, v in os.environ.items() if k != "WS_SELF"}
        out = subprocess.run([sys.executable, "-c", code, str(REPO / "scripts/ws")], env=dict(env, WS_NATIVE="open,resume"),
                             capture_output=True, text=True)
        self.assertEqual(out.stdout.strip(), "None [] False", out.stderr)
        self.a_pointer()
        p = subprocess.run([sys.executable, str(REPO / "scripts/ws/ws.py"), "resume", "--help"], env=dict(env, WS_NATIVE="open,resume"),
                           capture_output=True, text=True)
        self.assertEqual((p.returncode, p.stdout, p.stderr), (6, "", ""))
        self.assertEqual(self.seen(), [{"argv": ["resume", "--help"], "depth": "1", "out": None, "shell": "zsh", "self": None,
                                        "native": None}])

    @unittest.skipIf(os.name == "nt", "signals to a process group")
    def test_an_interrupt_is_left_to_the_binary_and_its_status_is_returned(self):
        # Ctrl-C reaches this program and the binary it handed a command to alike. The
        # binary decides what that means; this program waits for it and passes on its
        # status. Here the "binary" takes a moment over the interrupt and then exits 3.
        # The session is this test's own (start_new_session): the signal goes to that
        # group and to nothing else.
        import signal
        import time

        started, finished = self.root / "started", self.root / "finished"
        pointer = self.home / ".local/bin/ws"
        self.write(pointer, f"""#!/bin/sh
trap 'sleep 0.6; echo done >"{finished}"; exit 3' INT
echo "$$" >"{started}"
i=0; while [ $i -lt 300 ]; do sleep 0.1; i=$((i + 1)); done
exit 9
""", 0o755)
        env = {k: v for k, v in os.environ.items() if k not in ("WS_SELF", "WS_NATIVE")}
        for argv in (["status"], [], ["health"]):
            for f in (started, finished):
                f.unlink(missing_ok=True)
            # (A test run started in the background has the interrupt ignored, and what is
            # ignored stays ignored in every program started from it: put back for this one.)
            p = subprocess.Popen([sys.executable, str(REPO / "scripts/ws/ws.py"), *argv], env=env, start_new_session=True,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
                                 preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL))
            try:
                deadline = time.monotonic() + 30
                while not started.exists() and time.monotonic() < deadline:
                    time.sleep(0.05)
                self.assertTrue(started.exists(), "the pointer was never started")
                time.sleep(0.2)
                os.killpg(p.pid, signal.SIGINT)   # the group this test made, by its own id
                rc = p.wait(timeout=30)
            finally:
                if p.poll() is None:
                    os.killpg(p.pid, signal.SIGKILL)
                    p.wait()
            said = p.stderr.read()
            p.stderr.close()
            self.assertEqual(rc, 3, (argv, said))
            self.assertTrue(finished.exists(), f"{argv}: the binary was ended before it had finished")
        # A binary that does not handle the interrupt is ended by it, and that is what is
        # reported: 130, as a shell would say, and this program did not outlive it.
        self.write(pointer, f"""#!/bin/sh
echo "$$" >"{started}"
exec sleep 30
""", 0o755)
        started.unlink(missing_ok=True)
        p = subprocess.Popen([sys.executable, str(REPO / "scripts/ws/ws.py"), "status"], env=env, start_new_session=True,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                             preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL))
        try:
            deadline = time.monotonic() + 30
            while not started.exists() and time.monotonic() < deadline:
                time.sleep(0.05)
            self.assertTrue(started.exists(), "the pointer was never started")
            time.sleep(0.2)
            os.killpg(p.pid, signal.SIGINT)
            out, err = p.communicate(timeout=30)
        finally:
            if p.poll() is None:
                os.killpg(p.pid, signal.SIGKILL)
                p.communicate()
        # 130 because the binary was ended by the interrupt, and not because this program
        # gave up on it: that would print a line of its own (cli.main's own interrupt).
        self.assertEqual((p.returncode, out, err), (130, "", ""))

    @unittest.skipIf(os.name == "nt", "signals")
    def test_a_binary_ended_by_a_signal_is_reported_as_a_shell_reports_it(self):
        # Its exit codes come back as they are, 0 to 255. Ended by a signal it has no exit
        # code: 128 plus the signal's number, never the negative number Python holds.
        pointer = self.home / ".local/bin/ws"
        env = {k: v for k, v in os.environ.items() if k not in ("WS_SELF", "WS_NATIVE")}
        for how, want in (("exit 0", 0), ("exit 1", 1), ("exit 3", 3), ("exit 130", 130), ("exit 255", 255),
                          ("kill -TERM $$", 143), ("kill -KILL $$", 137), ("kill -HUP $$", 129)):
            self.write(pointer, f"#!/bin/sh\n{how}\n", 0o755)
            for argv in (["status"], []):
                p = subprocess.run([sys.executable, str(REPO / "scripts/ws/ws.py"), *argv], env=env, capture_output=True, text=True, timeout=60)
                self.assertEqual((p.returncode, p.stderr), (want, ""), (how, argv))
        # In-process too: what cli.main returns is what ws.py exits with.
        self.write(pointer, "#!/bin/sh\nkill -TERM $$\n", 0o755)
        with self.started_by_nothing():
            self.assertEqual(self.quietly(["health"])[0], 143)

    # What `core.native` does about an interrupt, asked of it in a process of its own (the
    # handlers it sets are that process's, never this test run's), which has 60 s.
    INTERRUPT_PROBE = """
import json, os, signal, sys, threading
sys.path.insert(0, sys.argv[1])
from wslib import core
how, before = sys.argv[2], {"default": signal.default_int_handler, "ignored": signal.SIG_IGN}[sys.argv[3]]
signal.signal(signal.SIGINT, before)
real, reaped = os.waitpid, []
def waitpid(pid, flags):
    got = real(pid, flags)
    if got[0] == pid and not reaped:
        # The child's status has just been handed over and nothing has stored it yet:
        # the interrupt arrives now, and Python runs its handler before the next line.
        reaped.append(os.waitstatus_to_exitcode(got[1]))
        os.kill(os.getpid(), signal.SIGINT)
        for _ in range(1000):
            pass
    return got
if how == "boundary":
    os.waitpid = waitpid
answer = {}
def ask():
    try:
        answer["rc"] = core.native(["status"], "ws status")
    except BaseException as error:
        answer["raised"] = type(error).__name__
if how == "thread":
    t = threading.Thread(target=ask)
    t.start()
    t.join()
else:
    ask()
answer["reaped"] = reaped
answer["put back"] = signal.getsignal(signal.SIGINT) is before
print(json.dumps(answer))
"""

    def interrupt_probe(self, how: str, before: str = "default") -> dict:
        env = {k: v for k, v in os.environ.items() if k not in ("WS_SELF", "WS_NATIVE")}
        p = subprocess.run([sys.executable, "-c", self.INTERRUPT_PROBE, str(REPO / "scripts/ws"), how, before],
                           env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual(p.returncode, 0, p.stderr)
        return json.loads(p.stdout.splitlines()[-1])

    @unittest.skipIf(os.name == "nt", "signals")
    def test_an_interrupt_at_the_moment_the_binary_is_reaped_does_not_lose_its_status(self):
        # The failure this was written for: the interrupt found this program between the
        # system handing over the binary's status and subprocess storing it. Caught and
        # waited for again, the status was gone and 0 came back: a stopped command read as
        # a success. Here that moment is made, not hoped for: a real SIGINT is delivered
        # to the process as soon as the real waitpid has returned the child's status.
        pointer = self.home / ".local/bin/ws"
        for how, want in (("exit 3", 3), ("exit 0", 0), ("exit 130", 130), ("kill -INT $$", 130), ("kill -TERM $$", 143)):
            self.write(pointer, f"#!/bin/sh\n{how}\n", 0o755)
            got = self.interrupt_probe("boundary")
            self.assertEqual(got.get("rc"), want, (how, got))
            # The moment was really made (the status seen there is Python's: negative for a signal).
            self.assertEqual(got["reaped"], [want if want < 128 or how.startswith("exit") else 128 - want], (how, got))
            self.assertTrue(got["put back"], (how, got))

    @unittest.skipIf(os.name == "nt", "signals")
    def test_holding_the_interrupt_changes_nothing_for_the_binary_or_after_it(self):
        # What the binary starts with is what it always started with: the default where
        # this program had Python's handler (a handler is not inherited), "ignored" where
        # this program was started that way. And what handled the interrupt here before is
        # what handles it after, the binary started or not.
        pointer = self.home / ".local/bin/ws"
        told = self.root / "disposition"
        self.write(pointer, f"""#!/bin/sh
exec "{sys.executable}" -c 'import signal, sys; open(sys.argv[1], "w").write(str(signal.getsignal(signal.SIGINT) == signal.SIG_IGN))' "{told}"
""", 0o755)
        for before, ignored in (("default", "False"), ("ignored", "True")):
            told.unlink(missing_ok=True)
            got = self.interrupt_probe("plain", before)
            self.assertEqual((got.get("rc"), got["put back"]), (0, True), (before, got))
            self.assertEqual(told.read_text(), ignored, before)
        # A pointer that cannot be started: 127 as before, and the handler is back.
        self.write(pointer, "#!/no/such/interpreter\n", 0o755)
        got = self.interrupt_probe("plain")
        self.assertEqual((got.get("rc"), got["put back"]), (127, True), got)
        # Not the main thread (a handler cannot be set from one): the status still comes
        # back and nothing was touched.
        self.write(pointer, "#!/bin/sh\nexit 3\n", 0o755)
        got = self.interrupt_probe("thread")
        self.assertEqual((got.get("rc"), got["put back"]), (3, True), got)

    def test_a_route_that_keeps_coming_back_is_stopped(self):
        # Something that is not the binary answering as one: at eight hand-offs it stops.
        for argv in ([], ["--help"], ["_preview", "d", "1"], ["health"], ["status"]):
            with self.started_by_the_binary(depth=8):
                rc, _, err = self.quietly(argv)
            self.assertEqual(rc, 70, argv)
            self.assertIn("this is a bug in ws", err)
        self.assertEqual(self.seen(), [])

    # (Until stage 2.6c `test_what_the_binary_forwards_is_still_served_here_whoever_asks`
    # held `resume`, `backup`, `services` and `debug` to being served here, whoever started
    # this program. Their Python is gone: they are handed over or refused like every other
    # command, `test_resume_backup_services_and_debug_are_never_served_by_this_program`.)

    def test_resume_backup_debug_and_services_go_back_to_a_binary_that_runs_them(self):
        # Started by 0.1.19, which lists all four as its own: handed back, arguments and exit
        # status as they are, and nothing else is started here (only the hand-over's own
        # start: no `subprocess.run`, what the commands' Python ran its tools through).
        asked = (["backup", "snapshots", "--json"], ["debug", "record", "--", "a b"], ["services", "up", "-D"],
                 ["resume", "--", "-dash"], ["resume", "a project", "--cd", "--tab"])
        for argv in asked:
            with self.started_by_the_binary(), mock.patch.object(subprocess, "run", side_effect=AssertionError("ran here")):
                rc, _, _ = self.quietly(argv)
            self.assertEqual(rc, 5, argv)
        self.assertEqual([call["argv"] for call in self.seen()], [list(argv) for argv in asked])

    def test_resume_backup_services_and_debug_are_never_served_by_this_program(self):
        # Their Python is gone (stage 2.6c). A binary too old to run one of them is told so,
        # and nothing is started: 0.1.18 forwarded `resume`, 0.1.17 and older all four. A
        # shell still running ws.py reaches the active binary, with the arguments as they came
        # and that binary's exit status; with no active binary, the way back is the update.
        asked = (["resume"], ["resume", "--json"], ["resume", "a project", "--cd"], ["resume", "--note", "two words", "--", "-x"],
                 ["backup", "config"], ["backup", "restore", "latest", "--target", "a dir"], ["services"],
                 ["services", "up", "--", "two words", ""], ["debug", "check"], ["debug", "record", "--", "./a b"])
        with mock.patch.object(subprocess, "run", side_effect=AssertionError("ran here")):
            for native, refused in ((LISTED_0_1_18, ("resume",)), (LISTED_0_1_17, ("resume", "backup", "services", "debug")),
                                    (COMMANDS_0_1_13, ("resume", "backup", "services", "debug"))):
                for argv in asked:
                    with self.started_by_the_binary(native=native):
                        rc, out, err = self.quietly(argv)
                    if argv[0] in refused:
                        self.assertEqual((rc, out), (127, ""), (native, argv))
                        self.assertIn(f"ws {argv[0]} is the ws program's now, and the one that started this ({self.binary}) is "
                                      "too old to have it: mise -C ~ run update brings it up to date", err)
                        self.assertEqual(err.count("\n"), 1, err)
                    else:
                        # (0.1.18 lists backup, debug and services as its own: back to it.)
                        self.assertEqual((rc, out, err), (5, "", ""), (native, argv))
            self.assertEqual([call["argv"] for call in self.seen()], [list(argv) for argv in asked if argv[0] != "resume"])
            self.calls.unlink()
            for argv in asked:
                with self.started_by_nothing():
                    rc, out, err = self.quietly(argv)
                self.assertEqual((rc, out), (127, ""), argv)
                self.assertIn(f"ws {argv[0]} is the ws program's now, and ", err)
                self.assertIn(".local/bin/ws is missing: mise -C ~ run update puts it back", err.replace("\\", "/"))
            self.assertEqual(self.seen(), [])
            self.a_pointer()
            for argv in asked:
                with self.started_by_nothing():
                    rc, out, err = self.quietly(argv)
                self.assertEqual((rc, out, err), (6, "", ""), argv)
        self.assertEqual([call["argv"] for call in self.seen()], [list(argv) for argv in asked])
        self.assertEqual({call["depth"] for call in self.seen()}, {"1"})
        for name in ("resume", "backup", "workflows", "workspace", "history", "ui"):
            self.assertFalse((REPO / "scripts/ws/wslib" / f"{name}.py").exists(), name)

    def test_runs_and_bench_go_back_to_a_binary_that_runs_them(self):
        # Started by 0.1.17, which lists them as its own: handed back, arguments and exit
        # status as they are, and nothing else is started here.
        for argv in (["runs", "list", "--json"], ["bench", "compare", "a b", "--", "-x"], ["runs"]):
            with self.started_by_the_binary(), mock.patch.object(subprocess, "run", side_effect=AssertionError("ran here")):
                rc, _, _ = self.quietly(argv)
            self.assertEqual(rc, 5, argv)
        self.assertEqual([call["argv"] for call in self.seen()],
                         [["runs", "list", "--json"], ["bench", "compare", "a b", "--", "-x"], ["runs"]])

    def test_runs_and_bench_are_never_served_by_this_program(self):
        # Their Python is gone (stage 2.5c). A binary too old to run them (0.1.16 forwarded
        # them) is told so, and nothing is started; a shell still running ws.py reaches the
        # active binary, with the arguments as they came and that binary's exit status; with
        # no active binary, the way back is the update. Nothing of `runs` or `bench` runs here.
        asked = (["runs", "list", "--json"], ["runs", "start", "--", "two words", ""], ["bench", "compare", "a b", "--", "-x"], ["bench"])
        with mock.patch.object(subprocess, "run", side_effect=AssertionError("ran here")):
            for argv in asked:
                with self.started_by_the_binary(native=LISTED_0_1_16):
                    rc, out, err = self.quietly(argv)
                self.assertEqual((rc, out), (127, ""), argv)
                self.assertIn("too old to have it: mise -C ~ run update brings it up to date", err)
            self.assertEqual(self.seen(), [])
            for argv in asked:
                with self.started_by_nothing():
                    rc, out, err = self.quietly(argv)
                self.assertEqual((rc, out), (127, ""), argv)
                self.assertIn(".local/bin/ws is missing: mise -C ~ run update puts it back", err.replace("\\", "/"))
            self.a_pointer()
            for argv in asked:
                with self.started_by_nothing():
                    rc, _, _ = self.quietly(argv)
                self.assertEqual(rc, 6, argv)
        self.assertEqual([call["argv"] for call in self.seen()], [list(argv) for argv in asked])
        self.assertEqual({call["depth"] for call in self.seen()}, {"1"})
        for name in ("runs", "bench"):
            self.assertFalse((REPO / "scripts/ws/wslib" / f"{name}.py").exists(), name)

    def test_health_and_the_usage_text_are_not_served_here(self):
        # Their Python is gone: no branch answers `health --help`, `health --report` or
        # `--help` from this program, whoever started it (it once printed them itself).
        for argv in (["health", "--help"], ["health", "--report"], ["health", "nonsense"], ["--help"], ["-h"]):
            with self.started_by_the_binary(native=COMMANDS_0_1_13):
                rc, out, _ = self.quietly(argv)
            self.assertEqual((rc, out), (127, ""), argv)
        self.fake("mise", f'echo "mise $*" >>"{self.calls}"')
        with self.started_by_the_binary():
            self.assertEqual(self.quietly(["health", "--report"])[0], 5)
        self.assertEqual([c["argv"] for c in self.seen()], [["health", "--report"]])   # and no mise

    def test_a_command_name_nobody_serves_is_a_bug_not_a_search(self):
        # If a name were ever left in SUBCOMMANDS with no branch and out of PORTED, it must
        # not fall through to anything: it stops.
        with mock.patch.object(core, "PORTED", frozenset(core.PORTED - {"health"})), self.started_by_nothing():
            rc, out, err = self.quietly(["health"])
        self.assertEqual((rc, out), (70, ""))
        self.assertIn("this is a bug in ws", err)

    def test_the_hand_off_variables_do_not_reach_other_programs(self):
        # An editor or a shell this program starts must not look "started by the binary".
        code = "import os, sys; sys.path.insert(0, sys.argv[1]); from wslib import core; print(core.BINARY, core.DEPTH, 'WS_SELF' in os.environ, 'WS_DISPATCH_DEPTH' in os.environ)"
        code = code.replace("print(core.BINARY, core.DEPTH,", "print(core.BINARY, core.DEPTH, sorted(core.BINARY_NATIVE), 'WS_NATIVE' in os.environ,")
        env = dict(os.environ, WS_SELF="/x/ws", WS_DISPATCH_DEPTH="2", WS_NATIVE="status,update")
        out = subprocess.run([sys.executable, "-c", code, str(REPO / "scripts/ws")], env=env, capture_output=True, text=True)
        self.assertEqual(out.stdout.strip(), "/x/ws 2 ['status', 'update'] False False False", out.stderr)

    def test_nothing_in_this_package_opens_a_workspace(self):
        # The modules that listed, noted and opened workspaces are gone (`workspace.py` and
        # `resume.py`, stage 2.6c; `open`'s own code, 2.4c), and no source here holds the
        # commands that create, type into, attach to or lay out a session, open a tab or
        # edit the preferences. The one hand-over is the dispatcher's.
        for name in ("workspace", "resume", "ui"):
            self.assertFalse((REPO / "scripts/ws/wslib" / f"{name}.py").exists(), name)
        self.assertFalse(hasattr(cli, "_open_parser"))
        self.assertTrue({"open", "resume"} <= core.PORTED)
        owned = 0
        for file in sorted((REPO / "scripts/ws/wslib").glob("*.py")):
            text = file.read_text(encoding="utf-8")
            for words in ('"attach"', '"send"', "--new-session-with-layout", "--create-background", "switch-session",
                          '"spawn"', "new-tab", "--no-parent", "open_project", "_open_parser"):
                self.assertNotIn(words, text, f"{file.name}: {words}")
            owned += text.count("core.owned(")
        self.assertEqual(owned, 1)
        self.assertEqual((REPO / "scripts/ws/wslib/cli.py").read_text(encoding="utf-8").count("core.owned("), 1)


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
# workflows.rs and the native tests in each, against the records this Python wrote). What
# stays here is the hand-over, which these commands now take like every other
# (NativeDispatch).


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
        # stand-in that hands every command to this tree's ws.py as a binary that lists
        # nothing, which ws.py then refuses (it serves no command itself, from stage 2.6c): the
        # tests that need an answer need the binary. mise is asked for no interpreter: a
        # `which` would be answered with nothing.
        self.local = self.root / "local app data"
        self.pointer = self.local / "workstation/bin/ws.exe"
        if WS_BIN:
            # A script that starts it, never a link to it: a test here writes its own stand-in
            # at this path, and through a link that would overwrite the binary itself.
            self.write(self.pointer, f'#!/bin/sh\nexec "{WS_BIN}" "$@"\n', 0o755)
        else:
            # It comes back into ws.py, so it has a bound of its own: its thirteenth start
            # in one test is refused, whatever the code under test does.
            starts = self.root / "pointer.starts"
            self.write(self.pointer, f'#!/bin/sh\necho x >>"{starts}"\n[ "$(wc -l <"{starts}")" -le 12 ] || exit 99\n'
                                     f'WS_SELF="$0" WS_NATIVE="" exec "{sys.executable}" "{REPO}/scripts/ws/ws.py" "$@"\n', 0o755)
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
