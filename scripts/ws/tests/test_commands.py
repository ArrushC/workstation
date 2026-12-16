"""The commands this Python still serves, and the one place it hands the ws binary's own
commands to it: nothing here has a copy of them."""

from __future__ import annotations

import contextlib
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
from wslib import backup, cli, core, history, resume, workflows, workspace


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
        for cmd in ("resume", "backup", "services", "debug"):
            with mock.patch.object(core, "run", side_effect=AssertionError("help ran a command")), redirect_stdout(io.StringIO()):
                try:
                    code = cli.main([cmd, "--help"])
                except SystemExit as error:
                    code = error.code
                self.assertEqual(code, 0)


DELETED = ("apply", "reconcile", "baseline", "dotfiles", "diffs", "commands", "palette", "catalog", "runs", "bench")
# What the binary of each release listed as its own when it started this program (WS_NATIVE).
COMMANDS_0_1_13 = ("edit", "diff", "status", "record", "update", "baseline", "apply", "reconcile", "complete", "help", "actions")
LISTED_0_1_14 = (*COMMANDS_0_1_13, "health", "palette", "_preview", "usage")
# 0.1.15 listed the same (it forwarded `open` here, and answered three read-only forms of it
# itself without listing it); 0.1.16 runs all of `open`.
LISTED_0_1_16 = (*LISTED_0_1_14, "open")
# 0.1.17 runs `runs` and `bench` itself (stage 2.5); their Python is gone (stage 2.5c).
LISTED_0_1_17 = (*LISTED_0_1_16, "runs", "bench")
# 0.1.18 runs `backup`, `debug` and `services` itself (stage 2.6a); their Python stays until
# stage 2.6c, for a binary that still forwards them and for a shell still running ws.py.
LISTED_0_1_18 = (*LISTED_0_1_17, "backup", "debug", "services")
# 0.1.19 runs `resume` itself too (stage 2.6b) and forwards nothing; the Python of all four
# stays until stage 2.6c, for an older binary that still forwards them and for a shell still
# running ws.py.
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
)
# What this program still has, and of it what the current binary forwards to it.
STILL_PYTHON = ("backup", "debug", "resume", "services")
FORWARDED = ()
# Native in the binary, still served here for whoever forwards them (until stage 2.6c).
MOVING = ("backup", "debug", "resume", "services")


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
        # (inside a function included), no module looked up by a name made at run time other
        # than the four workflow commands, and the files themselves are gone.
        import ast

        ws = REPO / "scripts/ws"
        for name in DELETED:
            self.assertFalse((ws / "wslib" / f"{name}.py").exists(), name)
        files = [ws / "ws.py", *sorted((ws / "wslib").glob("*.py")), *sorted((ws / "tests").glob("*.py"))]
        self.assertGreater(len(files), 16)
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
                elif isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id in ("ui", "core"):
                    # Nothing that stays calls a helper that went with the palette.
                    self.assertNotIn((node.value.id, node.attr), (("ui", "confirm"), ("ui", "pager"), ("core", "shell_name"), ("core", "mise"),
                                                                  ("core", "self_argv"), ("core", "WS_PY")), where)
        source = (ws / "wslib/cli.py").read_text(encoding="utf-8")
        self.assertEqual(source.count("import_module("), 1)
        self.assertIn('if cmd in ("resume", "backup"):\n        from importlib import import_module', source)
        # The two modules that one dynamic import can name are there.
        for name in ("resume", "backup"):
            self.assertTrue((ws / "wslib" / f"{name}.py").is_file(), name)

    def test_the_lists_say_who_serves_what(self):
        # PORTED is what this program no longer has: every name in it is the binary's (a
        # command in cli.rs NATIVE or a route in ROUTES), the routes are the binary's three
        # by the same names, no route is a command name (it would stop being a search word),
        # and every command is either the binary's or one this program still serves.
        rust = (REPO / "crates/ws/src/cli.rs").read_text(encoding="utf-8")
        listed = lambda name: tuple(re.findall(r'"([^"]+)"', re.search(rf"pub const {name}: &\[&str\] = &\[(.*?)\];", rust, re.S).group(1)))  # noqa: E731
        native, routes, forwarded = listed("NATIVE"), listed("ROUTES"), listed("FORWARDED")
        self.assertEqual(cli.ROUTES, routes)
        # A command on its way (native, its Python not yet deleted) is not PORTED.
        self.assertEqual(set(core.PORTED), (set(native) - set(MOVING)) | set(routes))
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
        # this program has is still served here. Both are taken out of the environment.
        code = ("import os, sys; sys.path.insert(0, sys.argv[1]); from wslib import core; "
                "print(core.BINARY, sorted(core.BINARY_NATIVE), 'WS_NATIVE' in os.environ)")
        env = {k: v for k, v in os.environ.items() if k != "WS_SELF"}
        out = subprocess.run([sys.executable, "-c", code, str(REPO / "scripts/ws")], env=dict(env, WS_NATIVE="open,resume"),
                             capture_output=True, text=True)
        self.assertEqual(out.stdout.strip(), "None [] False", out.stderr)
        p = subprocess.run([sys.executable, str(REPO / "scripts/ws/ws.py"), "resume", "--help"], env=dict(env, WS_NATIVE="open,resume"),
                           capture_output=True, text=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn("usage: ws resume", p.stdout)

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

    def test_what_the_binary_forwards_is_still_served_here_whoever_asks(self):
        # The four commands this program still has are never handed over: started by the
        # current binary, by an older one, or by nothing, with a pointer present.
        self.a_pointer()
        for how, commands in ((self.started_by_the_binary, FORWARDED),
                              (lambda: self.started_by_the_binary(native=LISTED_0_1_18), ("resume",)),
                              (lambda: self.started_by_the_binary(native=LISTED_0_1_17), STILL_PYTHON),
                              (lambda: self.started_by_the_binary(native=LISTED_0_1_16), STILL_PYTHON),
                              (lambda: self.started_by_the_binary(native=COMMANDS_0_1_13), STILL_PYTHON),
                              (self.started_by_nothing, STILL_PYTHON)):
            for command in commands:
                with how(), mock.patch.object(core, "run", side_effect=AssertionError("help ran a command")):
                    rc, out, _ = self.quietly([command, "--help"])
                self.assertEqual(rc, 0, command)
                self.assertIn(f"ws {command}", out)
        self.assertEqual(self.seen(), [])

    def test_backup_debug_and_services_go_back_to_a_binary_that_runs_them(self):
        # Started by 0.1.18, which lists them as its own: handed back, arguments and exit
        # status as they are, and nothing of this program's `backup`, `debug` or `services`
        # runs (their Python stays, until stage 2.6c, for an older binary and old shells).
        asked = (["backup", "snapshots", "--json"], ["debug", "record", "--", "a b"], ["services", "up", "-D"])
        for argv in asked:
            with self.started_by_the_binary(), mock.patch.object(core, "run", side_effect=AssertionError("ran here")):
                rc, _, _ = self.quietly(argv)
            self.assertEqual(rc, 5, argv)
        self.assertEqual([call["argv"] for call in self.seen()], [list(argv) for argv in asked])

    def test_runs_and_bench_go_back_to_a_binary_that_runs_them(self):
        # Started by 0.1.17, which lists them as its own: handed back, arguments and exit
        # status as they are, and nothing of this program's `runs` or `bench` runs.
        for argv in (["runs", "list", "--json"], ["bench", "compare", "a b", "--", "-x"], ["runs"]):
            with self.started_by_the_binary(), mock.patch.object(core, "run", side_effect=AssertionError("ran here")):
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
        with mock.patch.object(core, "run", side_effect=AssertionError("ran here")):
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


class SurvivingHistory(Scratch):
    """What is left of the Python's record store (stage 2.5c): what `ws resume` reads. A
    record's pid reaches the system only when it is one (plan, section N.4)."""

    def put(self, rid: str, record: dict, text: str | None = None) -> Path:
        path = self.state / "runs" / rid / "record.json"
        self.write(path, text if text is not None else json.dumps({**record, "id": rid}, indent=2) + "\n")
        return path

    def running_record(self, pid) -> dict:
        import platform

        return {"status": "running", "host": platform.node(), "pid": pid}

    def test_records_reads_what_either_writer_made_newest_first(self):
        # A record as the Python wrote it and one as the binary writes it (the same bytes:
        # records_bytes.json), with the members either kept; one whose id is not its
        # directory's name, and one that is not JSON, are not records.
        self.put("20260101-000000-000000-aaaaaaaaaaa1", {"cwd": "/w", "exit_code": 0})
        self.put("20260102-000000-000000-aaaaaaaaaaa2", {"cwd": "/w", "exit_code": None, "status": "finished"})
        self.put("20260103-000000-000000-aaaaaaaaaaa3", {}, '{"id": "another"}\n')
        self.put("20260104-000000-000000-aaaaaaaaaaa4", {}, "not json\n")
        got = history.records("runs")
        self.assertEqual([r["id"] for r in got], ["20260102-000000-000000-aaaaaaaaaaa2", "20260101-000000-000000-aaaaaaaaaaa1"])
        self.assertEqual(history.records("bench"), [])

    def test_records_reads_every_case_of_the_bytes_record(self):
        # The 39 records of bytes (crates/ws/tests/fixtures/phase2/records_bytes.json, frozen):
        # what the Python wrote and the binary writes alike, and three only the Python wrote
        # (text that was not Unicode, NaN, Infinity), which the binary's store refuses
        # (records_reference.rs, the_store_reads_and_writes_the_bytes_record_as_recorded).
        # `resume` reads every one through `records`, as it was written: each, written again
        # as the Python wrote records, is its bytes.
        cases = json.loads((REPO / "crates/ws/tests/fixtures/phase2/records_bytes.json").read_text(encoding="utf-8"))
        self.assertEqual(len(cases), 39)
        for case in cases:
            rid = json.loads(case["bytes"])["id"]
            path = self.put(rid, {}, case["bytes"])
            got = history.records("runs")
            self.assertEqual(len(got), 1, case["name"])
            self.assertEqual(json.dumps(got[0], indent=2) + "\n", case["bytes"], case["name"])
            path.unlink()
            path.parent.rmdir()

    def test_a_pid_that_is_not_one_never_reaches_the_system(self):
        # Booleans, text, fractions, zero, negative numbers (a process group to the
        # system), numbers no pid can be, and no pid at all: none is converted, and the
        # system is never asked, on either system's path.
        never = mock.Mock(side_effect=AssertionError("the system was asked"))
        for windows in (False, True):
            most = 0xFFFFFFFF if windows else 0x7FFFFFFF
            invalid = (True, False, "4242", "0x10", 4242.0, 0.5, 0, -1, -4194304, most + 1, 2 ** 64, None, [4242], {"pid": 4242})
            with mock.patch.object(core, "IS_WINDOWS", windows), mock.patch.object(history, "MOST_PID", most), \
                    mock.patch.object(history.os, "kill", never), mock.patch.object(core, "run", never):
                for pid in invalid:
                    self.assertIsNone(history.pid_of({"pid": pid}), pid)
                    self.assertFalse(history.running(self.running_record(pid)), (windows, pid))
                record = self.running_record(1)
                del record["pid"]
                self.assertFalse(history.running(record))
        never.assert_not_called()

    def test_a_valid_pid_is_asked_once_and_the_answer_believed(self):
        record = self.running_record(4242)
        for raised, want in ((None, True), (ProcessLookupError(), False), (PermissionError(), True)):
            kill = mock.Mock(side_effect=raised)
            with mock.patch.object(core, "IS_WINDOWS", False), mock.patch.object(history.os, "kill", kill):
                self.assertEqual(history.running(record), want)
            kill.assert_called_once_with(4242, 0)
        # Windows asks tasklist about exactly that number, and believes only its own row.
        for stdout, want in (('"python.exe","4242","Console","1","10,000 K"\n', True),
                             ('"python.exe","42421","Console","1","10,000 K"\n', False), ("", False)):
            run = mock.Mock(return_value=mock.Mock(stdout=stdout, returncode=0))
            with mock.patch.object(core, "IS_WINDOWS", True), mock.patch.object(history, "MOST_PID", 0xFFFFFFFF), \
                    mock.patch.object(core, "run", run):
                self.assertEqual(history.running(record), want)
            run.assert_called_once_with(["tasklist", "/FI", "PID eq 4242", "/FO", "CSV", "/NH"], timeout=5)
        # The largest pid each system can name is asked about; it is a number, not a group.
        with mock.patch.object(core, "IS_WINDOWS", False), mock.patch.object(history, "MOST_PID", 0x7FFFFFFF), \
                mock.patch.object(history.os, "kill", side_effect=ProcessLookupError()) as kill:
            self.assertFalse(history.running(self.running_record(0x7FFFFFFF)))
            kill.assert_called_once_with(0x7FFFFFFF, 0)

    def test_another_host_or_a_finished_record_is_not_asked_about(self):
        never = mock.Mock(side_effect=AssertionError("the system was asked"))
        with mock.patch.object(history.os, "kill", never), mock.patch.object(core, "run", never):
            self.assertFalse(history.running({**self.running_record(4242), "host": "another host"}))
            self.assertFalse(history.running({**self.running_record(4242), "status": "finished"}))
            self.assertFalse(history.running({"status": "running", "pid": 4242}))

    @unittest.skipIf(os.name == "nt", "a Unix process of this test's own")
    def test_a_real_process_of_this_tests_own_is_running_and_then_not(self):
        # The one real question: this test's own child, alive, then ended and reaped.
        child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)"])
        try:
            self.assertTrue(history.running(self.running_record(child.pid)))
        finally:
            child.kill()
            child.wait()
        self.assertFalse(history.running(self.running_record(child.pid)))


class ResumeReadsRecords(Scratch):
    """`ws resume`'s rows from the run records: the most recent start, the latest failed run
    and what is still running, from records either program wrote; a record it cannot read
    is passed over, said, and never guessed at (stage 2.5c)."""

    def project(self) -> Path:
        path = self.home / "projects" / "alpha"
        self.write(path / ".git" / "HEAD", "ref: refs/heads/main\n")
        return path

    def put(self, rid: str, text: str) -> None:
        self.write(self.state / "runs" / rid / "record.json", text)

    def record(self, rid: str, cwd, **over) -> str:
        import platform

        doc = {"cwd": cwd, "host": platform.node(), "platform": "p", "revision": "", "branch": "", "dirty": False,
               "started": f"{rid[:4]}-{rid[4:6]}-{rid[6:8]}T00:00:00+00:00", "id": rid, "argv": ["job"], "label": "",
               "pid": 4242, "status": "finished", "exit_code": 0, "duration": 1.0, "ended": "x"}
        doc.update(over)
        return json.dumps(doc, indent=2) + "\n"

    def rows(self):
        # git and zoxide answer nothing here; tasklist (Windows' liveness) is the system's own.
        real = core.run

        def run(argv, **kw):
            return real(argv, **kw) if argv[0] == "tasklist" else mock.Mock(stdout="", returncode=0)

        with mock.patch.object(workspace, "sessions", return_value={}), mock.patch.object(core, "run", run), \
                redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
            got = resume.rows()
        return got, err.getvalue()

    def test_recent_failed_and_running_come_from_the_records(self):
        path = self.project()
        # Oldest first: a failed run; a finished one; one still running (this test's own
        # process, so the one real question asked is about a process that is there).
        self.put("20260101-000000-000000-aaaaaaaaaaa1", self.record("20260101-000000-000000-aaaaaaaaaaa1", str(path), exit_code=3))
        self.put("20260102-000000-000000-aaaaaaaaaaa2", self.record("20260102-000000-000000-aaaaaaaaaaa2", str(path)))
        self.put("20260103-000000-000000-aaaaaaaaaaa3", self.record("20260103-000000-000000-aaaaaaaaaaa3", str(path),
                                                                     status="running", exit_code=None, pid=os.getpid()))
        got, err = self.rows()
        row = next(r for r in got if r["path"] == str(path))
        self.assertEqual((row["failed_run"], row["running"], row["opened"]),
                         ("20260101-000000-000000-aaaaaaaaaaa1", ["20260103-000000-000000-aaaaaaaaaaa3"], "2026-01-03T00:00:00+00:00"))
        self.assertEqual(err, "")

    def test_a_record_it_cannot_read_is_passed_over_and_said(self):
        path = self.project()
        good = "20260105-000000-000000-aaaaaaaaaaa5"
        self.put(good, self.record(good, str(path), started=7, pid=True, status="running"))
        # The fifth names the project relative to where `ws resume` is started (the home
        # here): never taken from there.
        relative = os.path.relpath(path, self.home)
        for n, cwd in ((1, None), (2, 42), (3, ""), (4, "/a\u0000b"), (6, relative)):
            rid = f"2026010{n}-000000-000000-aaaaaaaaaaa{n}"
            self.put(rid, self.record(rid, cwd, exit_code=9))
        never = mock.Mock(side_effect=AssertionError("the system was asked"))
        with mock.patch.object(history.os, "kill", never), contextlib.chdir(self.home):
            got, err = self.rows()
        row = next(r for r in got if r["path"] == str(path))
        # The good record is read as it is: its start time that is not text says nothing,
        # its pid that is not one makes it "not running" without a question, and the five
        # records with no usable directory are none of its runs (none of their exit codes 9)
        # and make no row of their own.
        self.assertEqual((row["failed_run"], row["running"]), ("", []))
        self.assertEqual([r["path"] for r in got], [str(path)])
        self.assertEqual(sorted(line.split(":")[1].split()[-1] for line in err.splitlines()),
                         [f"2026010{n}-000000-000000-aaaaaaaaaaa{n}" for n in (1, 2, 3, 4, 6)])
        self.assertTrue(all("its directory (cwd) is not text naming one by its whole path" in line
                            for line in err.splitlines()), err)


class ResumeOpens(BinaryRecorder):
    """`ws resume` opens a workspace in two ways, and both hand it to the ws binary (stage
    2.4c: the Python that opened workspaces is gone). An explicit project is `ws open` with
    that word; a row picked from the list is `ws open` of exactly the directory that row
    names. Neither creates, attaches, changes directory or reads a preference here."""

    def setUp(self) -> None:
        super().setUp()
        os.environ["WS_OUT"] = str(self.root / "hand back")
        os.environ["WS_SHELL"] = "nu"
        self.projects = self.home / "projects"
        self.dirs = {}
        for name in ("repo", "with space", "café", "-dash"):
            d = self.projects / name
            (d / ".git").mkdir(parents=True)
            (d / ".git" / "HEAD").write_text("ref: refs/heads/main\n")
            self.dirs[name] = d.resolve()
        # A linked worktree of repo.
        wt = self.projects / "repo-wt"
        gd = self.dirs["repo"] / ".git" / "worktrees" / "wt"
        gd.mkdir(parents=True)
        wt.mkdir()
        (wt / ".git").write_text(f"gitdir: {gd}\n")
        (gd / "gitdir").write_text(f"{wt / '.git'}\n")
        (gd / "HEAD").write_text("ref: refs/heads/wt\n")
        self.dirs["worktree"] = wt.resolve()
        # A directory in no repository, and one nested in a repository: each recorded as a
        # workspace of its own (the registry is one of the places the list comes from).
        plain = self.home / "plain" / "dir"
        plain.mkdir(parents=True)
        nested = self.dirs["repo"] / "nested" / "deep"
        nested.mkdir(parents=True)
        self.dirs["plain"], self.dirs["nested"] = plain.resolve(), nested.resolve()
        self.write(self.root / "cfg/projects.toml", f'roots = ["{self.projects}"]\n')
        entries = {workspace.describe(d).session: {"path": str(d), "opened": "2026-12-01T10:00:00+00:00"}
                   for d in (self.dirs["plain"], self.dirs["nested"])}
        self.write(self.state / "workspaces.json", json.dumps({"version": 1, "workspaces": entries}, indent=1) + "\n")
        # Nothing of the machine's is asked anything: no zoxide, no session holder, no pueue.
        for target, value in ((workspace, {"zoxide_dirs": lambda: [], "sessions": lambda: {}}),):
            patcher = mock.patch.multiple(target, **value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def picking(self, ids, before=None):
        """The list at a terminal, with a picker that answers `ids` (None: cancelled)."""
        from wslib import ui

        def fzf(lines, **kw):
            self.offered = [line.split("\t", 1)[0] for line in lines]
            if before:
                before()
            return None if ids is None else ui.Pick(list(ids))

        real_which = core.which
        return mock.patch.multiple(core, interactive=lambda: True,
                                   which=lambda name: "/stand-in/fzf" if name == "fzf" else None if name in ("pueue", "zoxide", "hc", "zellij") else real_which(name)), \
            mock.patch.object(ui, "fzf", side_effect=fzf)

    def resume(self, argv, ids="unset", before=None, how=None):
        self.calls.unlink(missing_ok=True)
        how = how or self.started_by_the_binary
        if ids == "unset":
            with how():
                return self.quietly_resume(argv)
        a, b = self.picking(ids, before)
        with how(), a, b:
            return self.quietly_resume(argv)

    def quietly_resume(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = resume.main(list(argv))
        return rc, out.getvalue(), err.getvalue()

    def argvs(self):
        return [c["argv"] for c in self.seen()]

    def test_an_explicit_project_is_ws_open_with_that_word(self):
        # The word goes on whole, after `--`, with the two flags `ws resume` has; the
        # binary's status comes back; one hand-off is counted; the shell's hand-back file
        # and name are still in the environment the binary gets.
        for argv, want in (
            (["repo"], ["open", "--", "repo"]),
            (["with space", "--cd"], ["open", "--cd", "--", "with space"]),
            (["--tab", "café"], ["open", "--tab", "--", "café"]),
            (["--cd", "--tab", str(self.dirs["nested"])], ["open", "--cd", "--tab", "--", str(self.dirs["nested"])]),
            (["--cd", "--", "-dash"], ["open", "--cd", "--", "-dash"]),
            (["two  spaces and a 'quote'"], ["open", "--", "two  spaces and a 'quote'"]),
        ):
            rc, out, err = self.resume(argv)
            self.assertEqual((rc, out, err), (5, "", ""), argv)
            self.assertEqual(self.seen(), [{"argv": want, "depth": "2", "out": str(self.root / "hand back"),
                                            "shell": "nu", "self": None, "native": None}], argv)

    def test_a_picked_row_opens_exactly_the_directory_it_names(self):
        # Every kind of row: a repository, a linked worktree, names with a space, a letter
        # that is not ASCII and a leading dash, a directory in no repository. The absolute
        # path names each exactly, and goes after `--`.
        for kind in ("repo", "worktree", "with space", "café", "-dash", "plain"):
            d = self.dirs[kind]
            rc, out, err = self.resume([], ids=[str(d)])
            self.assertEqual((rc, err), (5, ""), kind)
            self.assertIn(str(d), self.offered, kind)
            self.assertEqual(self.argvs(), [["open", "--", str(d)]], kind)
        # --cd and --tab go with it.
        self.resume(["--cd", "--tab"], ids=[str(self.dirs["repo"])])
        self.assertEqual(self.argvs(), [["open", "--cd", "--tab", "--", str(self.dirs["repo"])]])

    def test_a_row_nested_in_another_worktree_is_opened_by_its_own_name_not_its_path(self):
        # `ws open <path>` opens the worktree a path lies in, which here is `repo`, not the
        # row. The row's own session name resolves to it and to nothing else, so that is the
        # word: the directory opened is the one picked, not its enclosing repository.
        nested = self.dirs["nested"]
        name = workspace.describe(nested).session
        self.assertEqual(workspace.resolve(str(nested), [])[0].path, self.dirs["repo"])
        rc, out, err = self.resume(["--cd"], ids=[str(nested)])
        self.assertEqual((rc, err), (5, ""))
        self.assertEqual(self.argvs(), [["open", "--cd", "--", name]])
        # ... and when that name would not resolve to it alone (another project is called
        # exactly that), nothing is opened, and it is said: never the enclosing repository,
        # never a search.
        twin = self.projects / name
        (twin / ".git").mkdir(parents=True)
        rc, out, err = self.resume([], ids=[str(nested)])
        self.assertEqual((rc, out), (1, ""))
        self.assertIn(f"ws open has no word that names exactly {nested}", err)
        self.assertIn("nothing was opened", err)
        self.assertEqual(self.seen(), [])

    def test_only_an_exact_unique_match_lets_a_name_stand_for_a_nested_row(self):
        # The name is handed over only when exactly one discovered project answers to it by
        # a label, a directory's name or a session name, and that one is the row. The general
        # resolver is not asked: its partial matches, its "a directory of that name" and its
        # zoxide lookup guess at a typed word, and cannot authorise this.
        nested = self.dirs["nested"]
        name = workspace.describe(nested).session
        found = workspace.discover()
        refuse = AssertionError("the general resolver was asked")
        with mock.patch.object(workspace, "resolve", side_effect=refuse), mock.patch.object(core, "run", side_effect=refuse):
            self.assertEqual(resume._word_for(nested), name)
            self.assertEqual(resume._word_for(self.dirs["repo"]), str(self.dirs["repo"]))
            # Not among what discovery finds: no name, whatever else could be found.
            with mock.patch.object(workspace, "discover", return_value=[p for p in found if p.path != nested]):
                self.assertIsNone(resume._word_for(nested))
        # A partial match: one project whose label and path merely contain the name, and
        # which leads to this very directory (a link to it). `resolve` would return it (its
        # partial step), and it is this directory; it is not an exact match, so the name is
        # not handed over.
        link = self.projects / f"zz-{name}-zz"
        link.symlink_to(nested, target_is_directory=True)
        from types import SimpleNamespace
        partial = SimpleNamespace(label=f"x {name} y", session="other-000000", path=link)
        self.assertIs(workspace.resolve(name, [partial])[0], partial)
        self.assertEqual(os.path.realpath(partial.path), str(nested))
        with mock.patch.object(workspace, "discover", return_value=[partial]):
            self.assertIsNone(resume._word_for(nested))
        link.unlink()
        # zoxide knows the directory, and discovery does not: `resolve` would take zoxide's
        # answer (its last step); here zoxide is never asked, and there is no name.
        zoxide = self.fake("zoxide", f'echo "{nested}"')
        with mock.patch.object(workspace, "discover", return_value=[]), \
                mock.patch.object(core, "which", side_effect=lambda tool: str(zoxide) if tool == "zoxide" else None):
            with mock.patch.object(core, "run", side_effect=refuse):
                self.assertIsNone(resume._word_for(nested))
        # Two exact matches by different fields (another project's label, another's
        # directory name) are each a collision.
        for field in ("label", "dirname"):
            twin = self.projects / (name if field == "dirname" else f"twin-{field}")
            (twin / ".git").mkdir(parents=True)
            other = workspace.describe(twin.resolve())
            if field == "label":
                other = mock.Mock(label=name.upper(), session="twin-000000", path=twin.resolve())
            with mock.patch.object(workspace, "discover", return_value=[*found, other]):
                self.assertIsNone(resume._word_for(nested), field)
        # And through the whole route: nothing is handed over.
        with mock.patch.object(workspace, "discover", return_value=[p for p in found if p.path != nested] + [workspace.describe(nested), other]):
            rc, out, err = self.resume([], ids=[str(nested)])
        self.assertEqual((rc, out), (1, ""))
        self.assertIn("its own name is not one discovered project's alone", err)
        self.assertEqual(self.seen(), [])

    def test_a_cancelled_picker_opens_nothing(self):
        rc, out, err = self.resume([], ids=None)
        self.assertEqual((rc, out, err), (0, "", ""))
        self.assertEqual(self.seen(), [])

    def test_an_answer_that_is_not_an_offered_row_opens_nothing(self):
        # Whatever the picker's output is taken to be, only a row that was offered is ever
        # opened: not a path nobody was shown, not two rows, not an empty one, not a row's
        # text with something added, not a word that `ws open` would search for.
        elsewhere = self.home / "elsewhere"
        (elsewhere / ".git").mkdir(parents=True)
        for ids in ([str(elsewhere)], [str(self.dirs["repo"]), str(self.dirs["plain"])], [""], [str(self.dirs["repo"]) + "/"],
                    ["repo"], ["--prefs"], [str(self.dirs["repo"]) + "\n" + str(elsewhere)], []):
            rc, out, err = self.resume([], ids=ids)
            self.assertEqual((rc, out), (1, ""), ids)
            self.assertIn("is not one of the rows it was given; nothing was opened", err, ids)
            self.assertEqual(self.seen(), [], ids)

    def test_a_row_whose_directory_has_gone_is_not_taken_for_a_search_word(self):
        # Removed between the list and the pick: `ws open <that path>` would look for
        # projects whose path contains it. Nothing is handed over.
        import shutil

        gone = self.dirs["with space"]
        rc, out, err = self.resume([], ids=[str(gone)], before=lambda: shutil.rmtree(gone))
        self.assertEqual((rc, out), (1, ""))
        self.assertIn(f"{gone} is no longer a directory; nothing was opened", err)
        self.assertEqual(self.seen(), [])

    def test_a_binary_too_old_for_open_is_refused_on_both_routes(self):
        # 0.1.15 and earlier forward `resume` here and do not have `open`: nothing can open
        # a workspace for them, and they are told how to get a binary that can. A pointer is
        # there to show it is not used on their behalf.
        self.a_pointer()
        old = lambda: self.started_by_the_binary(native=LISTED_0_1_14)  # noqa: E731
        for argv, ids in ((["repo", "--cd"], "unset"), ([], [str(self.dirs["repo"])])):
            rc, out, err = self.resume(argv, ids=ids, how=old)
            self.assertEqual((rc, out), (127, ""), argv)
            self.assertIn(f"ws open is the ws program's now, and the one that started this ({self.binary}) is too old to have it: "
                          "mise -C ~ run update brings it up to date", err)
            self.assertEqual(self.seen(), [])

    def test_a_shell_from_before_the_wrappers_reaches_the_active_binary_or_is_told_the_update(self):
        # ws.py run by itself (no binary started it): the opening goes to this host's
        # active binary, with its status; with none there it stops and names the update.
        rc, out, err = self.resume(["repo"], how=self.started_by_nothing)
        self.assertEqual(rc, 127)
        self.assertIn("ws open is the ws program's now, and", err)
        self.assertIn("is missing: mise -C ~ run update puts it back", err)
        self.assertEqual(self.seen(), [])
        self.a_pointer()
        for argv, ids, want in ((["repo", "--tab"], "unset", ["open", "--tab", "--", "repo"]),
                                ([], [str(self.dirs["plain"])], ["open", "--", str(self.dirs["plain"])])):
            rc, out, err = self.resume(argv, ids=ids, how=self.started_by_nothing)
            self.assertEqual((rc, err), (6, ""), argv)
            self.assertEqual(self.seen(), [{"argv": want, "depth": "1", "out": str(self.root / "hand back"),
                                            "shell": "nu", "self": None, "native": None}])

    @needs_binary
    def test_the_real_binary_opens_what_was_asked_for_and_what_was_picked(self):
        # The same two routes with the ws binary itself in place of the recorder (the
        # others show what it is handed; this shows what it then does with it): `--cd`, so
        # nothing holds a session and all it does is record the workspace and hand the
        # directory back. zoxide and mise are stand-ins that say nothing.
        self.fake("zoxide", "exit 1")
        self.fake("mise", "exit 0")
        out = Path(os.environ["WS_OUT"])
        real = lambda: mock.patch.multiple(core, BINARY=WS_BIN, BINARY_NATIVE=frozenset(LISTED_0_1_16), DEPTH=1)  # noqa: E731
        opened = {}
        for kind, argv, ids in (("with space", ["with space", "--cd"], "unset"),
                                ("-dash", ["--cd", "--", "-dash"], "unset"),
                                ("worktree", ["--cd"], [str(self.dirs["worktree"])]),
                                ("plain", ["--cd"], [str(self.dirs["plain"])]),
                                ("nested", ["--cd"], [str(self.dirs["nested"])])):
            out.unlink(missing_ok=True)
            rc, _, err = self.resume(argv, ids=ids, how=real)
            self.assertEqual((rc, err), (0, ""), kind)
            self.assertEqual(out.read_text(), f"cd\t{self.dirs[kind]}\n", kind)
            opened[kind] = workspace.describe(self.dirs[kind]).session
        # Each is recorded under its own name, for its own directory: the nested one as
        # itself, not as the repository around it.
        registry = workspace.load_registry()
        for kind, session in opened.items():
            self.assertEqual(registry[session]["path"], str(self.dirs[kind]), kind)
        self.assertNotIn(workspace.describe(self.dirs["repo"]).session, registry)

    def test_the_hand_off_count_still_bounds_it(self):
        with self.started_by_the_binary(depth=core.MAX_DEPTH):
            rc, out, err = self.quietly_resume(["repo"])
        self.assertEqual((rc, out), (70, ""))
        self.assertIn("refusing to hand a command over again", err)
        self.assertEqual(self.seen(), [])

    def test_listing_json_and_notes_are_this_programs_and_open_nothing(self):
        note = resume.note_path(workspace.describe(self.dirs["plain"]))
        with self.started_by_the_binary():
            self.assertEqual(self.quietly_resume([str(self.dirs["plain"]), "--note", "look at the logs"])[0], 0)
        self.assertEqual(note.read_text(), "look at the logs")
        rc, out, err = self.resume(["--json"])
        rows = json.loads(out)
        self.assertEqual(rc, 0)
        self.assertEqual({r["path"] for r in rows}, {str(d) for d in self.dirs.values()})
        self.assertEqual(set(rows[0]), {"path", "label", "session", "branch", "dirty", "opened", "note", "failed_run", "running"})
        by_path = {r["path"]: r for r in rows}
        self.assertEqual(by_path[str(self.dirs["plain"])]["note"], "look at the logs")
        self.assertEqual(by_path[str(self.dirs["worktree"])]["branch"], "wt")
        # The list, not at a terminal: one line a project, its path first, then what is known.
        real_which = core.which
        with mock.patch.object(core, "which", side_effect=lambda name: None if name == "pueue" else real_which(name)):
            rc, out, err = self.resume(["--list"])
        lines = out.splitlines()
        self.assertEqual((rc, len(lines)), (0, len(self.dirs)))
        self.assertTrue(all("\t" in line for line in lines))
        self.assertIn("look at the logs", next(line for line in lines if line.startswith(str(self.dirs["plain"]) + "\t")))
        self.assertEqual(self.seen(), [], "listing or noting handed something to the binary")

    def test_nothing_in_this_package_opens_a_workspace_any_more(self):
        # The names that did are gone, and no source here holds the commands that create,
        # type into, attach to or lay out a session, open a tab or edit the preferences.
        for name in ("open_project", "_open_hc", "_fallback", "_pick", "_exec", "main", "preview", "inject", "layout_file",
                     "kdl_str", "startup_commands", "project_tasks", "project_prefs", "ordered", "state_of",
                     "PREFS_TEMPLATE", "DEFAULT_LAYOUT"):
            self.assertFalse(hasattr(workspace, name), name)
        self.assertFalse(hasattr(cli, "_open_parser"))
        self.assertIn("open", core.PORTED)
        for file in sorted((REPO / "scripts/ws/wslib").glob("*.py")):
            text = file.read_text(encoding="utf-8")
            for words in ('"attach"', '"send"', "--new-session-with-layout", "--create-background", "switch-session",
                          '"spawn"', "new-tab", "--no-parent", "open_project", "_open_parser"):
                self.assertNotIn(words, text, f"{file.name}: {words}")
        # The two openings in resume.py are the hand-over, and there is one hand-over.
        source = (REPO / "scripts/ws/wslib/resume.py").read_text(encoding="utf-8")
        self.assertEqual(source.count("core.owned("), 1)
        self.assertEqual(source.count("_open(["), 2)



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

    def test_resume_note_is_kept_for_the_project(self):
        path = self.home / "projects" / "example"
        (path / ".git").mkdir(parents=True)
        with mock.patch.object(workspace, "discover", return_value=[workspace.describe(path)]):
            self.assertEqual(resume.main([str(path), "--note", "Investigate the flaky test"]), 0)
        self.assertIn("flaky", resume.note_path(workspace.describe(path)).read_text())
        # The note also records the project as opened (the registry's writer, still here).
        self.assertIn(workspace.describe(path).session, workspace.load_registry())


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
        # Python serves (completion, help and open need the binary). mise is asked for no interpreter: a `which` would
        # be answered with nothing.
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
