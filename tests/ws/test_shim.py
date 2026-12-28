"""scripts/ws/ws.py, the notice (stage 2.8a), started as a shell from before stage 9.1 starts
it: one line on stderr that says the shell is stale, then this host's ws binary (the
pointer) with the same words, its output, its hand-back and its status as if the shell had
started it; and the refusals: no pointer, a pointer that cannot be started, a start by an
older binary (WS_SELF), a hand-off that keeps coming back.

Each case is compared with the pointer run directly, in the same scratch home: the status,
stdout, stderr (the notice's line and then the pointer's own), the hand-back file, and what
the pointer was given. The pointer is a stand-in here (`Shim`), and the real ws binary in
`ThroughABinary`: this tree's (WS_BIN), the released 0.2.0 (WS_RELEASED_0200) and the
released 0.1.18 (WS_RELEASED_0118), which still forwards `resume` to the Python: each a
scratch copy, checked by SHA-256. ws-ci.yml gives all three; without one, its tests are
skipped and counted."""

from __future__ import annotations

import ast
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
import unittest
from pathlib import Path
from unittest import mock

from helpers import REPO, TOOLS, UNSET, UNSET_PREFIXES, WS_BIN, Scratch, binary_names, default_signals

SHIM = REPO / "scripts/ws/ws.py"
UPDATE = "mise -C ~ run update"
NOTICE = b"ws: this shell's ws is from before an update: open a new shell (or exec $SHELL) to get the current one\n"
LOOPED = b"ws: refusing to hand a command over again (8 hand-offs already): this is a bug in ws\n"
HANDED = ("WS_OUT", "WS_SHELL", "WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH")
# The released executables these tests may be given, by their SHA-256 (the archives' are in
# ws-ci.yml): 0.2.0, pinned since stage 2.7; 0.1.18, the last release that forwards a command
# (`resume`) to the Python.
RELEASED = {
    "WS_RELEASED_0200": "953a53a4494157f270662e8c32e2e7c3233dd358679229c3f0eb95990fc19d51",
    "WS_RELEASED_0118": "346bed2b41e674954d3447a56d648f6effef7b05318b176e9b3fbda5f6aff59d",
}


def python_beside_the_notice(root: Path) -> list[Path]:
    """The Python source a tree's scripts/ws holds besides the notice (check_ws holds the same).
    Compiled caches are not counted: an update keeps the `__pycache__` files git ignores while it
    removes the modules they were made from, and Python never loads a cache whose source is gone."""
    ws = root / "scripts/ws"
    return sorted(p for p in ws.rglob("*.py") if p != ws / "ws.py")


def missing(pointer: object) -> bytes:
    return f"ws: every command is the ws program's now, and {pointer} is missing: {UPDATE} puts it back\n".encode()


def refused(binary: object) -> bytes:
    return (f"ws: this command is the ws program's now, and the one that started this ({binary}) is too old to have it: "
            f"{UPDATE} brings it up to date, or open a new shell\n").encode()



# Every kind of invocation, chosen to be awkward (until stage 2.8a each one took a route of
# the Python's: the palette, `_preview`, the usage text or a command; now none is decided by
# anything before the binary): none, empty words, spaces, a search word that is a route's or
# a command's name in another case, a command after a search word, leading dashes, `--`,
# words that are not ASCII.
INVOCATIONS = (
    [], [""], ["", ""], ["rebuild", "python"], ["two words", "", "x"], ["palette"], ["usage", "--help"], ["Health"],
    ["frobnicate", "health", "--report"], ["--version"], ["-x"], ["-"], ["--"], ["--", "-dash"], ["_preview"],
    ["_preview", "/a dir/p", "17"], ["_preview", "/a dir/p", "--safe", "a b"], ["-h"], ["--help"], ["--help", "health"],
    ["health", "--report"], ["update", "--yes"], ["status", "--json"], ["complete", "open", ""],
    ["open", "a project", "--cd"], ["open", "--", "-dash"], ["runs", "start", "--", "two words", ""],
    ["resume", "--note", "", "--", "-dash"], ["backup", "restore", "latest", "--target", "a dir"],
    ["debug", "record", "--", "./a b", "-x"], ["baseline", "snapshot"], ["apply"], ["café", "日本語", "🙂"],
    ["tab\there", "new\nline", "quote'\"", "$HOME", "*", "~/x"],
)

RECORDER = r'''import json, os, sys
seen = {"argv": [os.fsencode(a).hex() for a in sys.argv[1:]], "pid": os.getpid(),
        "env": {k: os.environ.get(k) for k in ("WS_OUT", "WS_SHELL", "WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH")}}
fd = os.open(os.environ["SHIM_TEST_CALLS"], os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
os.write(fd, (json.dumps(seen) + "\n").encode())
os.close(fd)
if os.environ.get("WS_OUT"):
    with open(os.environ["WS_OUT"], "a") as fh:
        fh.write("cd\t/a dir handed back\n")
sys.stdout.buffer.write(b"out: " + b"|".join(os.fsencode(a) for a in sys.argv[1:]) + b"\n")
sys.stderr.write("err: the stand-in's own\n")
sys.exit(int(os.environ.get("RECORDER_EXIT", "5")))
'''


def older_pythons() -> list[str]:
    """The system's own Python 3 interpreters older than 3.11 (EL9's 3.9, EL8's 3.6), where
    there are any: what an old function's `command -v python3` finds before mise's Python is
    installed. Looked for by path only (never through PATH, which may hold mise's shims)."""
    found = []
    for minor in range(6, 11):
        for where in ("/usr/bin", "/usr/local/bin"):
            path = Path(where) / f"python3.{minor}"
            if path.is_file() and os.access(path, os.X_OK) and "mise" not in os.path.realpath(path):
                found.append(str(path))
                break
    return found


class Shim(Scratch):
    """The notice, with a stand-in at the pointer that records what it was given."""

    def setUp(self) -> None:
        super().setUp()
        self.calls = self.root / "pointer.calls"
        self.pointer = self.home / ".local/bin/ws"
        recorder = self.write(self.root / "recorder.py", RECORDER)
        self.write(self.pointer, f'#!/bin/sh\nexec "{sys.executable}" "{recorder}" "$@"\n', 0o755)
        self.env = {k: v for k, v in os.environ.items() if k not in HANDED}
        self.env["SHIM_TEST_CALLS"] = str(self.calls)

    def run_it(self, command: list, env: dict | None = None, **kwargs) -> subprocess.CompletedProcess:
        return subprocess.run(command, capture_output=True, env={**self.env, **(env or {})}, timeout=60, **kwargs)

    def shim(self, argv: list, env: dict | None = None, python: str = sys.executable) -> subprocess.CompletedProcess:
        return self.run_it([python, str(SHIM), *argv], env)

    def seen(self) -> list[dict]:
        found = [json.loads(line) for line in self.calls.read_text().splitlines()] if self.calls.exists() else []
        self.calls.unlink(missing_ok=True)
        return found

    def compare(self, argv: list, env: dict | None = None) -> None:
        """The notice and the pointer run directly, alike in everything but the notice's
        line and the hand-off count."""
        outs = {}
        for side in ("shim", "direct"):
            out = self.root / f"out.{side}"
            out.unlink(missing_ok=True)
            given = {**(env or {}), "WS_OUT": str(out), "WS_SHELL": "zsh"}
            done = self.shim(argv, given) if side == "shim" else self.run_it([str(self.pointer), *argv], given)
            seen = self.seen()
            self.assertEqual(len(seen), 1, (argv, side, seen))
            self.assertEqual(seen[0]["argv"], [os.fsencode(a).hex() for a in argv], (argv, side))
            # Through the notice: the shell's own WS_OUT and WS_SHELL, one hand-off, and never
            # WS_SELF or WS_NATIVE. Started directly: what it was given.
            want = {"WS_SELF": None, "WS_NATIVE": None, "WS_DISPATCH_DEPTH": "1"} if side == "shim" else \
                {k: given.get(k) for k in ("WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH")}
            self.assertEqual(seen[0]["env"], {"WS_OUT": str(out), "WS_SHELL": "zsh", **want}, (argv, side))
            outs[side] = (done, out.read_bytes())
        (shim, handed), (direct, handed_direct) = outs["shim"], outs["direct"]
        self.assertEqual((shim.returncode, shim.stdout, shim.stderr, handed),
                         (direct.returncode, direct.stdout, NOTICE + direct.stderr, handed_direct), argv)

    def test_the_words_reach_the_pointer_as_they_came(self) -> None:
        for argv in INVOCATIONS:
            with self.subTest(argv=argv):
                self.compare(list(argv))

    def test_every_command_and_route_of_the_binary_goes_to_it_whole(self) -> None:
        # Until stage 2.8a the Python held a list of these (`wslib/cli.py` SUBCOMMANDS,
        # `core.py` PORTED, kept equal to cli.rs by scripts/lib/ws-ported.sh); the notice has
        # none, so every one of them, and anything after it, is handed on as it is.
        names = binary_names()
        self.assertGreaterEqual(len(names), 25)
        for name in names:
            with self.subTest(name=name):
                self.compare([name, "--anything", "two words", ""])

    @unittest.skipIf(os.name == "nt", "bytes that are not text in an argument")
    def test_bytes_that_are_not_text_reach_it_unchanged(self) -> None:
        for argv in ([b"\xff\xfe"], [b"caf\xc3\xa9", b"\xe2\x82"], [b"-\x80", b""]):
            with self.subTest(argv=argv):
                self.compare(argv)

    def test_the_status_is_the_pointers(self) -> None:
        for code in ("0", "1", "3", "70", "126", "127", "130", "255"):
            with self.subTest(code=code):
                self.compare(["status"], {"RECORDER_EXIT": code})

    @unittest.skipIf(os.name == "nt", "signals")
    def test_a_pointer_ended_by_a_signal_ends_it_the_same_way(self) -> None:
        # This process becomes the pointer (exec): ended by a signal, it ends by that signal,
        # as the pointer started directly does (a shell reports 128 plus its number). Until
        # stage 2.8a the Python outlived the binary and exited with 128 plus the number. Both
        # are started with every signal at its default (helpers.default_signals), whatever this
        # run was started with: CI's lint job starts the suite with SIGINT ignored, and then the
        # stand-in survives its own `kill -INT` (the next test).
        for name in ("TERM", "KILL", "HUP", "INT", "PIPE"):
            with self.subTest(name=name):
                self.write(self.pointer, f"#!/bin/sh\nkill -{name} $$\nexit 9\n", 0o755)
                shim = self.run_it([sys.executable, str(SHIM), "status"], preexec_fn=default_signals)
                direct = self.run_it([str(self.pointer), "status"], preexec_fn=default_signals)
                number = getattr(signal, f"SIG{name}")
                self.assertEqual((direct.returncode, direct.stdout, direct.stderr), (-number, b"", b""), name)
                self.assertEqual((shim.returncode, shim.stdout, shim.stderr),
                                 (direct.returncode, direct.stdout, NOTICE + direct.stderr), name)

    @unittest.skipIf(os.name == "nt", "signals")
    def test_an_interrupt_ignored_by_whoever_started_it_stays_ignored(self) -> None:
        # Started with SIGINT ignored (a background job, as in CI's lint job), the notice leaves
        # it ignored into the pointer, as starting the pointer directly would: the stand-in
        # survives its own `kill -INT` and exits 9, both ways. The notice never un-ignores an
        # interrupt. (CI's first run of this branch found the previous test assuming SIGINT was
        # not ignored, which is how this case came to light.)
        self.write(self.pointer, "#!/bin/sh\nkill -INT $$\nexit 9\n", 0o755)
        ignoring = lambda: default_signals(ignored=(signal.SIGINT,))  # noqa: E731
        shim = self.run_it([sys.executable, str(SHIM), "status"], preexec_fn=ignoring)
        direct = self.run_it([str(self.pointer), "status"], preexec_fn=ignoring)
        self.assertEqual((direct.returncode, direct.stdout, direct.stderr), (9, b"", b""))
        self.assertEqual((shim.returncode, shim.stdout, shim.stderr), (9, b"", NOTICE))

    @unittest.skipIf(os.name == "nt", "exec")
    def test_this_process_becomes_the_pointer(self) -> None:
        # Nothing of Python is left waiting: the pointer runs in the process the shell started.
        p = subprocess.Popen([sys.executable, str(SHIM), "status"], env=self.env, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE)
        out, err = p.communicate(timeout=60)
        seen = self.seen()
        self.assertEqual((p.returncode, err), (5, NOTICE + b"err: the stand-in's own\n"), out)
        self.assertEqual([call["pid"] for call in seen], [p.pid])

    def test_a_missing_pointer_is_127_naming_the_update(self) -> None:
        self.pointer.unlink()
        for how in ("absent", "a link to nothing", "a directory"):
            if how == "a link to nothing":
                self.pointer.symlink_to(self.root / "gone")
            elif how == "a directory":
                self.pointer.unlink()
                self.pointer.mkdir()
            for argv in ([], ["status", "--json"], ["complete", "re"], ["--help"]):
                with self.subTest(how=how, argv=argv):
                    done = self.shim(argv)
                    self.assertEqual((done.returncode, done.stdout, done.stderr), (127, b"", NOTICE + missing(self.pointer)))
        self.assertEqual(self.seen(), [])

    def test_a_pointer_that_cannot_be_started_is_127_naming_the_update(self) -> None:
        cases = {
            "not executable": ("#!/bin/sh\nexit 0\n", 0o644),
            "not a program": ("this is text, not a program\n", 0o755),
            "an empty file": ("", 0o755),
            "an interpreter that is not there": ("#!/no/such/interpreter\n", 0o755),
        }
        for how, (text, mode) in cases.items():
            with self.subTest(how=how):
                self.pointer.unlink()
                self.write(self.pointer, text, mode)
                done = self.shim(["status"])
                self.assertEqual((done.returncode, done.stdout), (127, b""), how)
                self.assertTrue(done.stderr.startswith(NOTICE + f"ws: could not start {self.pointer}: ".encode()), done.stderr)
                self.assertTrue(done.stderr.endswith(f". {UPDATE} puts it back\n".encode()), done.stderr)
                self.assertEqual(done.stderr.count(b"\n"), 2, done.stderr)
        self.assertEqual(self.seen(), [])

    def test_a_start_by_a_binary_is_refused_and_goes_nowhere(self) -> None:
        # WS_SELF: an older binary forwarded a command here. The notice has nothing to run it
        # with: 127, that binary and the update named, no notice (the binary is stale, not
        # the shell), and nothing started, whatever that binary listed as its own
        # (WS_NATIVE) and whatever the count. Until stage 2.8a what it listed went back to it.
        for listed in (None, "", "status", "status,update,palette,_preview,usage,resume"):
            for depth in (None, "1", "7", "8"):
                for argv in ([], ["status"], ["resume", "--json"], ["update"]):
                    with self.subTest(listed=listed, depth=depth, argv=argv):
                        env = {"WS_SELF": "/an older/ws"}
                        if listed is not None:
                            env["WS_NATIVE"] = listed
                        if depth is not None:
                            env["WS_DISPATCH_DEPTH"] = depth
                        done = self.shim(argv, env)
                        self.assertEqual((done.returncode, done.stdout, done.stderr), (127, b"", refused("/an older/ws")))
        self.assertEqual(self.seen(), [])
        # An empty WS_SELF names no binary: the command goes on, and WS_SELF does not.
        self.compare(["status"], {"WS_SELF": ""})

    def test_what_a_binary_listed_is_never_passed_on(self) -> None:
        # WS_NATIVE without WS_SELF (a stray variable in a shell): no binary started this, so
        # the command goes to the pointer, and the variable does not.
        self.compare(["resume", "--help"], {"WS_NATIVE": "open,resume"})

    def test_the_hand_off_count(self) -> None:
        # One more for the binary; the notice once, for the shell's own command (no count);
        # at eight, nothing is started.
        for given, passed, noticed in ((None, "1", True), ("0", "1", True), ("", "1", True), ("x", "1", True),
                                       ("3", "4", False), ("7", "8", False)):
            with self.subTest(given=given):
                done = self.shim(["status"], {} if given is None else {"WS_DISPATCH_DEPTH": given})
                self.assertEqual((done.returncode, done.stderr),
                                 (5, (NOTICE if noticed else b"") + b"err: the stand-in's own\n"), given)
                self.assertEqual([call["env"]["WS_DISPATCH_DEPTH"] for call in self.seen()], [passed])
        for given in ("8", "9", "100"):
            with self.subTest(given=given):
                done = self.shim(["status"], {"WS_DISPATCH_DEPTH": given})
                self.assertEqual((done.returncode, done.stdout, done.stderr),
                                 (70, b"", LOOPED.replace(b"8 hand-offs", f"{given} hand-offs".encode())))
        self.assertEqual(self.seen(), [])

    @unittest.skipIf(os.name == "nt", "a session of this test's own")
    def test_a_pointer_that_comes_back_here_is_stopped(self) -> None:
        # Something at the pointer that is not the binary (an old script that runs ws.py):
        # each hand-off is counted, and at eight it stops, with one notice. The stand-in has a
        # bound of its own (it refuses its thirteenth start), so a count that stopped counting
        # ends as a failed test and not as a chain with no end; the chain is a session of this
        # test's making, ended as one if it outlives the wait.
        rounds = self.root / "rounds"
        self.write(self.pointer, f'#!/bin/sh\necho round >>"{rounds}"\n[ "$(wc -l <"{rounds}")" -le 12 ] || exit 99\n'
                                 f'exec "{sys.executable}" "{SHIM}" "$@"\n', 0o755)
        for argv in (["status"], [], ["--help"]):
            with self.subTest(argv=argv):
                rounds.unlink(missing_ok=True)
                p = subprocess.Popen([sys.executable, str(SHIM), *argv], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                     env=self.env, start_new_session=True)
                try:
                    out, err = p.communicate(timeout=120)
                except subprocess.TimeoutExpired:
                    os.killpg(p.pid, signal.SIGKILL)   # this test's own session, by its id
                    p.communicate()
                    self.fail("the chain did not end")
                self.assertEqual((p.returncode, out, err), (70, b"", NOTICE + LOOPED))
                self.assertEqual(len(rounds.read_text().splitlines()), 8)

    @unittest.skipIf(os.name == "nt", "signals to a process group")
    def test_an_interrupt_is_the_pointers(self) -> None:
        # Ctrl-C reaches the foreground group: here that is the pointer alone, since this
        # process has become it. It decides what the interrupt means, and its status is what
        # comes back, exactly as when the pointer is started directly. The session is this
        # test's own (start_new_session): the signal goes to that group and nowhere else.
        started, finished = self.root / "started", self.root / "finished"
        env = {"SHIM_TEST_STARTED": str(started), "SHIM_TEST_FINISHED": str(finished)}
        handles = ("#!/bin/sh\ntrap 'sleep 0.6; echo done >\"$SHIM_TEST_FINISHED\"; exit 3' INT\n"
                   "echo \"$$\" >\"$SHIM_TEST_STARTED\"\ni=0; while [ $i -lt 300 ]; do sleep 0.1; i=$((i + 1)); done\nexit 9\n")
        dies = "#!/bin/sh\necho \"$$\" >\"$SHIM_TEST_STARTED\"\nexec sleep 30\n"
        for stand_in, want in ((handles, 3), (dies, -signal.SIGINT)):
            self.write(self.pointer, stand_in, 0o755)
            got = {}
            for side, command in (("shim", [sys.executable, str(SHIM), "status"]), ("direct", [str(self.pointer), "status"])):
                for f in (started, finished):
                    f.unlink(missing_ok=True)
                # (A test run started in the background has the interrupt ignored, and what is
                # ignored stays ignored in every program started from it: put back for this one.)
                p = subprocess.Popen(command, env={**self.env, **env}, start_new_session=True, stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, preexec_fn=default_signals)
                try:
                    deadline = time.monotonic() + 30
                    while not (started.exists() and started.read_text().strip()) and time.monotonic() < deadline:
                        time.sleep(0.05)
                    self.assertTrue(started.exists(), f"{side}: the pointer was never started")
                    self.assertEqual(started.read_text().strip(), str(p.pid))   # the process the test started
                    time.sleep(0.2)
                    os.killpg(p.pid, signal.SIGINT)   # the group this test made, by its own id
                    out, err = p.communicate(timeout=30)
                finally:
                    if p.poll() is None:
                        os.killpg(p.pid, signal.SIGKILL)
                        p.communicate()
                got[side] = (p.returncode, out, err, finished.exists())
            self.assertEqual(got["shim"][0], want, got)
            self.assertEqual(got["shim"], (got["direct"][0], got["direct"][1], NOTICE + got["direct"][2], got["direct"][3]))
            self.assertEqual(got["shim"][3], want == 3)

    @unittest.skipUnless(sys.platform.startswith("linux"), "/proc/<pid>/status")
    def test_the_pointer_starts_with_the_signals_it_would_have_had(self) -> None:
        # What is ignored and blocked when the pointer starts is what it would be if the shell
        # had started it: Python ignores SIGPIPE and SIGXFSZ for itself, and those are put back
        # first (as subprocess does for a child); an interrupt ignored by whoever started this
        # stays ignored, and one that was not is not. The stand-in reads its own status with
        # built-ins alone: a shell blocks signals while it starts a program (bash some, dash
        # all), and the program can be reading before they are unblocked.
        told = self.root / "signals"
        self.write(self.pointer, "#!/bin/sh\nwhile read -r name value; do\n"
                                 "  case $name in SigBlk: | SigIgn:) echo \"$name $value\" ;; esac\n"
                                 f"done <\"/proc/$$/status\" >\"{told}\"\n", 0o755)
        for interrupt in (signal.SIG_DFL, signal.SIG_IGN):
            masks = {}
            for side, command in (("shim", [sys.executable, str(SHIM), "status"]), ("direct", [str(self.pointer), "status"])):
                told.unlink(missing_ok=True)
                done = self.run_it(command, preexec_fn=lambda: default_signals(ignored=(signal.SIGINT,) if interrupt == signal.SIG_IGN else ()))
                self.assertEqual(done.returncode, 0, done.stderr)
                masks[side] = told.read_text()
                self.assertRegex(masks[side], r"\ASigBlk: [0-9a-f]{16}\nSigIgn: [0-9a-f]{16}\n\Z", side)   # both were read
            self.assertEqual(masks["shim"], masks["direct"], interrupt)
            found = re.search(r"SigIgn:\s*([0-9a-f]+)", masks["shim"])
            assert found, masks
            ignored = int(found.group(1), 16)
            self.assertEqual(bool(ignored & (1 << (signal.SIGINT - 1))), interrupt == signal.SIG_IGN)
            self.assertFalse(ignored & (1 << (signal.SIGPIPE - 1)))

    def test_it_runs_on_the_pythons_an_old_function_could_find(self) -> None:
        # Python 3.6 syntax and the standard library: the notice runs on whatever python3 the
        # old function found (until stage 2.8a anything older than 3.11 stopped with exit 2,
        # or 0 for `baseline`). The interpreter running this suite, and every older system
        # Python 3 there is here (none is installed for this).
        for python in (sys.executable, *older_pythons()):
            with self.subTest(python=python):
                for argv in (["status", "two words", ""], ["baseline", "snapshot"], ["apply"]):
                    done = self.shim(argv, python=python)
                    self.assertEqual((done.returncode, done.stderr), (5, NOTICE + b"err: the stand-in's own\n"), python)
                    self.assertEqual([call["argv"] for call in self.seen()], [[os.fsencode(a).hex() for a in argv]])

    def test_scratch_sets_up_a_world_closed_off_from_the_machine(self) -> None:
        # A unit test of helpers.Scratch: what a test built on it starts with, and that it is
        # undone afterwards. It does not see a test that builds a child's environment itself
        # (test_hook_tasks.py, ThroughABinary.hands_back_alike, the zsh completion's own PATH):
        # those are read one by one (the phase 2 evidence, stage 2.8a's review).
        # This test's own world: a scratch working directory; PATH the test's directory and the
        # system's; every tool a ws binary may start a stand-in there; XDG_RUNTIME_DIR scratch.
        self.assertEqual(Path(os.getcwd()).resolve(), self.cwd.resolve())
        self.assertEqual(os.environ["PATH"].split(os.pathsep), [str(self.bin), "/usr/bin", "/bin"])
        for tool in TOOLS:
            self.assertEqual(shutil.which(tool), str(self.bin / tool), tool)
            self.assertIn("exit 1", (self.bin / tool).read_text(), tool)
        self.assertEqual([k for k in os.environ if k in UNSET or k.startswith(UNSET_PREFIXES)], [])
        self.assertEqual(os.environ["XDG_RUNTIME_DIR"], str(self.root / "run"))
        self.assertEqual(os.environ["HOME"], str(self.home))
        # A world made under a parent that has every such setting (as a person's shell may:
        # LESSOPEN naming the home's batpipe, a pager, a shell's startup file, Python's paths):
        # none reaches the world, and each is back when the world is undone.
        parent = {name: f"/the machine's/{name}" for name in UNSET}
        parent.update({f"{prefix}SOMETHING": "/the machine's" for prefix in UNSET_PREFIXES},
                      LESSOPEN="|/home of the machine/.local/bin/batpipe %s", LESSCLOSE="x", BAT_PAGER="less",
                      PATH="/the machine's/bin")
        with mock.patch.dict(os.environ, parent):
            was_in = os.getcwd()
            inner = Scratch("real")
            inner.setUp()
            try:
                self.assertEqual([k for k in os.environ if k in parent and k != "PATH"], [])
                self.assertEqual(os.environ["PATH"].split(os.pathsep), [str(inner.bin), "/usr/bin", "/bin"])
                self.assertEqual(Path(os.getcwd()).resolve(), inner.cwd.resolve())
            finally:
                inner.doCleanups()
            self.assertEqual({k: os.environ.get(k) for k in parent}, parent)
            self.assertEqual(os.getcwd(), was_in)
            self.assertFalse(inner.root.exists())

    def test_a_path_of_only_some_programs_holds_nothing_else(self) -> None:
        # A unit test of helpers.Scratch.only: a program not named is absent (no file of that
        # name, not a stand-in that fails), though this world has a stand-in for it and the
        # system's directories may have the program; what is named is this test's own first,
        # else the system's; a name that is nowhere fails, and PATH stays as it was.
        mine = self.fake("mise", "echo mine")
        before = os.environ["PATH"]
        with self.assertRaisesRegex(AssertionError, "no-such-program"):
            self.only("mise", "no-such-program")
        self.assertEqual(os.environ["PATH"], before)
        closed = self.only("mise", "sh")
        self.assertEqual(os.environ["PATH"], str(closed))
        self.assertEqual(sorted(p.name for p in closed.iterdir()), ["mise", "sh"])
        self.assertEqual((closed / "mise").readlink(), mine)
        for tool in TOOLS:
            self.assertEqual(shutil.which(tool), str(closed / "mise") if tool == "mise" else None, tool)
        self.assertTrue((self.bin / "fzf").exists(), "the stand-ins themselves are left where they were")

    def test_a_setup_that_fails_leaves_nothing_to_the_tests_after_it(self) -> None:
        # Scratch registers each undoing as it makes the step, so a setUp that fails after it
        # (a subclass's, here) leaves no patched environment, no working directory and no
        # scratch directory behind.
        made = []

        class Failing(Scratch):
            def setUp(self) -> None:
                super().setUp()
                made.append(self.root)
                raise RuntimeError("this setUp fails after Scratch's")

            def test_nothing(self) -> None:
                pass

        environment, working = dict(os.environ), os.getcwd()
        result = unittest.TestResult()
        Failing("test_nothing").run(result)
        self.assertEqual(len(result.errors), 1, result.errors)
        self.assertIn("this setUp fails", result.errors[0][1])
        self.assertEqual(dict(os.environ), environment)
        self.assertEqual(os.getcwd(), working)
        self.assertEqual(len(made), 1)
        self.assertFalse(made[0].exists())

    def test_the_file_is_python_3_6_and_needs_nothing_of_ours(self) -> None:
        # (scripts/check-invariants.sh, check_ws, holds the same and more of the file.)
        tree = ast.parse(SHIM.read_text(encoding="utf-8"), feature_version=(3, 6))
        imported = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                imported |= {alias.name for alias in node.names}
            elif isinstance(node, ast.ImportFrom):
                self.assertEqual(node.level, 0)
                imported.add(node.module or "")
            self.assertNotIsInstance(node, ast.JoinedStr)   # an f-string's 3.8 form parses as 3.6
        self.assertEqual(imported, {"os", "pathlib", "signal", "subprocess", "sys"})
        self.assertEqual(python_beside_the_notice(REPO), [])

    def test_the_caches_an_update_leaves_behind_are_not_python_beside_the_notice(self) -> None:
        # What the stage 2.8a update left in each host's checkout: `wslib/` and `tests/` holding
        # only `__pycache__` (ignored by git), and the old notice's own cache. Until this was
        # found, the check above asked whether `scripts/ws/wslib` existed, and failed there.
        tree = self.root / "updated"
        self.write(tree / "scripts/ws/ws.py", SHIM.read_bytes())
        for cache in ("wslib/__pycache__/cli.cpython-314.pyc", "wslib/__pycache__/core.cpython-36.pyc",
                      "tests/__pycache__/helpers.cpython-314.pyc", "__pycache__/ws.cpython-314.pyc"):
            self.write(tree / "scripts/ws" / cache, b"\x00")
        self.assertEqual(python_beside_the_notice(tree), [])
        # A module of the Python's, though, is still Python left beside the notice.
        for module in ("wslib/cli.py", "wslib/__init__.py", "helper.py"):
            self.write(tree / "scripts/ws" / module, "")
        self.assertEqual(python_beside_the_notice(tree),
                         sorted(tree / "scripts/ws" / module for module in ("wslib/cli.py", "wslib/__init__.py", "helper.py")))


# What the notice's Windows wait (`run_and_wait`) does, asked of it on this OS in a process of
# its own (the handlers it sets are that process's, never this test run's), with 60 s. The
# notice is loaded as a module from its path (nothing else is imported by it, and its
# `__main__` does not run); `run_and_wait` is plain Python, and Windows' SIGBREAK, which it
# finds by name, is played here by SIGUSR1 through the module's own `signal`. The children are
# stand-ins in the test's scratch directory. Until stage 2.8a the same was asked of
# `core.native` (origin/main's `test_an_interrupt_at_the_moment_the_binary_is_reaped_...` and
# `test_holding_the_interrupt_changes_nothing_...`).
WAIT_PROBE = r"""
import importlib.util, json, os, signal, sys, threading, time, types
spec = importlib.util.spec_from_file_location("ws_notice", sys.argv[1])
notice = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notice)
how, before, program, args = sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5:]
handler = {"default": signal.default_int_handler, "ignored": signal.SIG_IGN}[before]
signal.signal(signal.SIGINT, handler)
# What plays SIGBREAK starts at its default here, whatever this probe was started with.
signal.signal(signal.SIGUSR1, signal.SIG_DFL)
names = {name: getattr(signal, name) for name in dir(signal) if not name.startswith("_")}
names["SIGBREAK"] = signal.SIGUSR1
notice.signal = types.SimpleNamespace(**names)
sent = {"boundary": [signal.SIGINT], "boundary-break": [signal.SIGUSR1],
        "boundary-both": [signal.SIGINT, signal.SIGUSR1]}.get(how, [])
real, reaped = os.waitpid, []
def waitpid(pid, flags):
    got = real(pid, flags)
    if got[0] == pid and not reaped:
        # The child's status has just been handed over and nothing has stored it yet: the
        # interrupt arrives now, and Python runs its handler before the next line.
        reaped.append(os.waitstatus_to_exitcode(got[1]))
        for number in sent:
            os.kill(os.getpid(), number)
        for _ in range(1000):
            pass
    return got
if sent:
    os.waitpid = waitpid
if how == "during":
    # While the child is still running: both, to this process alone.
    def later():
        time.sleep(0.3)
        os.kill(os.getpid(), signal.SIGINT)
        os.kill(os.getpid(), signal.SIGUSR1)
    threading.Thread(target=later, daemon=True).start()
if how == "codes":
    # Windows' exit codes are unsigned 32-bit numbers: a stand-in Popen hands back each of these.
    class Finished:
        def __init__(self, code):
            self.code = code
        def wait(self):
            return self.code
    codes = iter(int(word, 0) for word in args)
    notice.subprocess = types.SimpleNamespace(Popen=lambda argv, env: Finished(next(codes)))
answer = {}
def ask():
    try:
        if how == "codes":
            answer["rc"] = [notice.run_and_wait(program, [], dict(os.environ)) for _ in args]
        else:
            answer["rc"] = notice.run_and_wait(program, args, dict(os.environ))
    except BaseException as error:
        answer["raised"] = type(error).__name__
if how == "thread":
    worker = threading.Thread(target=ask)
    worker.start()
    worker.join()
else:
    ask()
answer["reaped"] = reaped
answer["interrupt put back"] = signal.getsignal(signal.SIGINT) is handler
answer["break put back"] = signal.getsignal(signal.SIGUSR1) == signal.SIG_DFL
print(json.dumps(answer))
"""


class WindowsWait(Scratch):
    """`run_and_wait`, the notice's Windows path, run on this OS with stand-in children."""

    def probe(self, how: str, program: Path | str, *args: str, before: str = "default",
              notice: Path = SHIM) -> dict:
        # `-B`: loading the notice as a module must write no cache into the tree it is in (`-I`
        # ignores PYTHONDONTWRITEBYTECODE, which test-ws.sh sets).
        done = subprocess.run([sys.executable, "-I", "-B", "-c", WAIT_PROBE, str(notice), how, before, str(program), *args],
                              capture_output=True, text=True, timeout=60, preexec_fn=default_signals)
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout.splitlines()[-1])

    def test_the_probe_writes_nothing_beside_the_notice_it_loads(self) -> None:
        notice = self.write(self.root / "tree/scripts/ws/ws.py", SHIM.read_bytes())
        self.assertEqual(self.probe("plain", self.exits(3), notice=notice)["rc"], 3)
        self.assertEqual(sorted(p.name for p in notice.parent.iterdir()), ["ws.py"])

    def exits(self, code: int) -> Path:
        return self.write(self.root / f"exits-{code}", f"#!/bin/sh\nexit {code}\n", 0o755)

    @unittest.skipIf(os.name == "nt", "signals sent to this process")
    def test_an_interrupt_at_the_moment_the_child_is_reaped_does_not_lose_its_status(self) -> None:
        # The failure the hold exists for: an interrupt between the system handing over the
        # child's status and subprocess storing it. With KeyboardInterrupt caught and the wait
        # tried again, the status was gone and 0 came back. Here the moment is made: a real
        # signal is sent as soon as the real waitpid has returned the child's status.
        for code in (3, 0, 130):
            for how in ("boundary", "boundary-break", "boundary-both"):
                with self.subTest(code=code, how=how):
                    got = self.probe(how, self.exits(code))
                    self.assertEqual((got.get("rc"), got["reaped"]), (code, [code]), got)
                    self.assertTrue(got["interrupt put back"] and got["break put back"], got)

    @unittest.skipIf(os.name == "nt", "signals sent to this process")
    def test_an_interrupt_while_the_child_runs_is_left_to_it(self) -> None:
        child = self.write(self.root / "slow", "#!/bin/sh\nsleep 1\nexit 4\n", 0o755)
        got = self.probe("during", child)
        self.assertEqual(got.get("rc"), 4, got)
        self.assertTrue(got["interrupt put back"] and got["break put back"], got)

    def test_a_program_that_cannot_be_started_is_127_and_the_handlers_are_back(self) -> None:
        for program in (self.write(self.root / "not-executable", "#!/bin/sh\nexit 0\n", 0o644), self.root / "absent"):
            with self.subTest(program=program.name):
                got = self.probe("plain", program)
                self.assertEqual(got.get("rc"), 127, got)
                self.assertTrue(got["interrupt put back"] and got["break put back"], got)

    def test_from_a_thread_that_is_not_the_main_one_the_status_still_comes_back(self) -> None:
        # A handler cannot be set from such a thread: nothing is held, and nothing is changed.
        got = self.probe("thread", self.exits(3))
        self.assertEqual(got.get("rc"), 3, got)
        self.assertTrue(got["interrupt put back"] and got["break put back"], got)

    @unittest.skipUnless(sys.platform.startswith("linux"), "/proc/<pid>/status")
    def test_holding_changes_nothing_for_the_child(self) -> None:
        # The child starts with the default for both where this process had a handler (a
        # handler is not inherited), and with the interrupt ignored where this process was
        # started that way (then nothing is held); afterwards each is what it was.
        told = self.root / "signals"
        child = self.write(self.root / "tells", f"#!/bin/sh\ngrep '^SigIgn:' /proc/$$/status >\"{told}\"\n", 0o755)
        for before, ignored in (("default", False), ("ignored", True)):
            with self.subTest(before=before):
                told.unlink(missing_ok=True)
                got = self.probe("plain", child, before=before)
                self.assertEqual(got.get("rc"), 0, got)
                self.assertTrue(got["interrupt put back"] and got["break put back"], got)
                mask = int(told.read_text().split()[1], 16)
                self.assertEqual(bool(mask & (1 << (signal.SIGINT - 1))), ignored)
                self.assertFalse(mask & (1 << (signal.SIGUSR1 - 1)))

    def test_an_exit_code_is_passed_on_signed(self) -> None:
        # Windows' codes reach ExitProcess unchanged when sys.exit is given them signed:
        # 0xC000013A (a console closed by Ctrl-C) and 0xFFFFFFFF as negative numbers.
        got = self.probe("codes", "stand-in", "0", "1", "255", "0x7FFFFFFF", "0x80000000", "0xC000013A", "0xFFFFFFFF")
        self.assertEqual(got.get("rc"), [0, 1, 255, 0x7FFFFFFF, -(1 << 31), 0xC000013A - (1 << 32), -1], got)
        self.assertTrue(got["interrupt put back"] and got["break put back"], got)


def released(variable: str) -> str:
    """The released executable a variable names (a test asks only when it is given), checked
    by SHA-256."""
    path = os.environ[variable]
    digest = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    assert digest == RELEASED[variable], f"{variable}={path} is {digest}, not the release's {RELEASED[variable]}"
    return path


class ThroughABinary(Scratch):
    """The notice with a real ws binary at the pointer (a script that starts it, never a link to
    it: a stand-in later written at that path would go through a link into the binary),
    compared with that binary started directly. Every start is in the test's scratch working
    directory with its closed PATH (Scratch): zoxide, git, mise and the rest are stand-ins, so
    `complete open ''` asks no real zoxide (until the review of stage 2.8a these starts
    inherited the suite's PATH and working directory)."""

    def setUp(self) -> None:
        super().setUp()
        self.pointer = self.home / ".local/bin/ws"
        self.mise_calls = self.root / "mise.calls"
        self.fake("mise", f'''echo "$*" >>"{self.mise_calls}"
case " $* " in
  *" which "*) exit 1 ;;
  *" dot status --json "*) echo '{{"files":[{{"target":"~/.zshrc","mode":"copy","state":"differs"}}]}}' ;;
  *" tasks ls "*) echo '[]' ;;
esac''')
        self.env = {k: v for k, v in os.environ.items() if k not in HANDED}
        # The catalogue the binary reads (beside ws.py: no ws starts it from 0.2.0).
        self.env["WS_FORWARD_SCRIPT"] = str(SHIM)
        self.env.pop("WS_PYTHON", None)

    def at_the_pointer(self, binary: str) -> None:
        self.pointer.unlink(missing_ok=True)
        self.write(self.pointer, f'#!/bin/sh\nexec "{binary}" "$@"\n', 0o755)

    def run_it(self, command: list, env: dict | None = None) -> subprocess.CompletedProcess:
        return subprocess.run(command, capture_output=True, env={**self.env, **(env or {})}, timeout=60,
                              stdin=subprocess.DEVNULL)

    def answers_alike(self, binary: str, forwards: tuple[str, ...] = ()) -> None:
        """Commands that only read, through the notice and started directly: the same status,
        output, hand-back (none) and calls to mise, and mise never asked for an interpreter.
        `forwards`: what this release hands to the Python (left out here)."""
        self.at_the_pointer(binary)
        for argv in (["--version"], ["help"], ["complete", "re"], ["complete", "open", ""], ["actions", "--json", "two words"],
                     ["status", "--json"], ["--help"], ["-h"], ["runs", "--help"], ["resume", "--help"], ["health", "--help"],
                     ["frobnicate", "zz-no-such-word"], ["-x"], ["--", "-dash"], ["café"]):
            if argv[0] in forwards:
                continue
            with self.subTest(binary=binary, argv=argv):
                got = {}
                for side in ("shim", "direct"):
                    out = self.root / f"out.{side}"
                    out.unlink(missing_ok=True)
                    self.mise_calls.unlink(missing_ok=True)
                    command = [sys.executable, str(SHIM), *argv] if side == "shim" else [binary, *argv]
                    done = self.run_it(command, {"WS_OUT": str(out), "WS_SHELL": "bash"})
                    # (Sorted: the palette asks mise for its two task listings at the same time.)
                    calls = sorted(self.mise_calls.read_text().splitlines()) if self.mise_calls.exists() else []
                    got[side] = (done.returncode, done.stdout, done.stderr, out.read_bytes() if out.exists() else None, calls)
                shim, direct = got["shim"], got["direct"]
                self.assertEqual(shim, (direct[0], direct[1], NOTICE + direct[2], direct[3], direct[4]), argv)
                self.assertFalse([call for call in shim[4] if " which " in f" {call} "], shim[4])

    def hands_back_alike(self, binary: str) -> None:
        """`ws open --cd -- <dir>`: the binary hands the shell a `cd` through WS_OUT. Each side
        in a world of its own, closed off from the machine (PATH holds only stand-ins, each
        of which records its call and fails; herdr-core is never asked: WS_MUX=zellij)."""
        self.at_the_pointer(binary)
        got = {}
        for side in ("shim", "direct"):
            world = self.root / f"world.{side}"
            project = world / "projects/app dir"
            (project / ".git").mkdir(parents=True)
            stand_ins = world / "bin"
            for tool in ("mise", "zoxide", "zellij", "hc", "herdr-core", "git", "fzf", "python3", "python"):
                self.write(stand_ins / tool, f'#!/bin/sh\necho "{tool} $*" >>"{world}/calls"\nexit 1\n', 0o755)
            out = world / "out"
            env = {"PATH": str(stand_ins), "WS_STATE_DIR": str(world / "state"), "WS_CONFIG_DIR": str(world / "cfg"),
                   "XDG_RUNTIME_DIR": str(world / "run"), "WS_MUX": "zellij", "WS_OUT": str(out), "WS_SHELL": "zsh"}
            argv = ["open", "--cd", "--", str(project)]
            command = [sys.executable, str(SHIM), *argv] if side == "shim" else [binary, *argv]
            done = self.run_it(command, env)
            calls = (world / "calls").read_text() if (world / "calls").exists() else ""
            got[side] = (done.returncode, done.stdout.replace(str(world).encode(), b"<W>"),
                         done.stderr.replace(str(world).encode(), b"<W>"), out.read_bytes().replace(str(world).encode(), b"<W>"),
                         calls.replace(str(world), "<W>"))
        shim, direct = got["shim"], got["direct"]
        self.assertEqual(shim, (direct[0], direct[1], NOTICE + direct[2], direct[3], direct[4]))
        self.assertEqual(direct[0], 0, direct)
        self.assertEqual(direct[3], b"cd\t<W>/projects/app dir\n")
        self.assertNotIn("python", direct[4])

    @unittest.skipIf(os.name == "nt", "signals to a process group")
    def interrupted_alike(self, binary: str) -> None:
        """Ctrl-C while the binary waits for a program it started (`ws status`, a stand-in
        mise that takes a moment over the interrupt and exits 3): the same status, output and
        outcome through the notice as started directly."""
        self.at_the_pointer(binary)
        started, finished = self.root / "started", self.root / "finished"
        self.write(self.bin / "mise", f"#!/bin/sh\ntrap 'sleep 0.6; echo done >\"{finished}\"; exit 3' INT\n"
                                      f"echo \"$$\" >\"{started}\"\ni=0; while [ $i -lt 300 ]; do sleep 0.1; i=$((i + 1)); done\n"
                                      "exit 9\n", 0o755)
        got = {}
        for side, command in (("shim", [sys.executable, str(SHIM), "status"]), ("direct", [binary, "status"])):
            for f in (started, finished):
                f.unlink(missing_ok=True)
            p = subprocess.Popen(command, env=self.env, start_new_session=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 stdin=subprocess.DEVNULL, preexec_fn=default_signals)
            try:
                deadline = time.monotonic() + 30
                while not started.exists() and time.monotonic() < deadline:
                    time.sleep(0.05)
                self.assertTrue(started.exists(), f"{side}: the binary never started mise")
                time.sleep(0.2)
                os.killpg(p.pid, signal.SIGINT)   # the group this test made, by its own id
                out, err = p.communicate(timeout=30)
            finally:
                if p.poll() is None:
                    os.killpg(p.pid, signal.SIGKILL)
                    p.communicate()
            got[side] = (p.returncode, out, err, finished.exists())
        self.assertEqual(got["shim"], (got["direct"][0], got["direct"][1], NOTICE + got["direct"][2], got["direct"][3]))
        self.assertEqual((got["direct"][0], got["direct"][3]), (3, True), got)

    @unittest.skipUnless(WS_BIN, "needs the ws binary (WS_BIN)")
    def test_this_trees_binary_answers_as_it_does_started_directly(self) -> None:
        assert WS_BIN
        self.answers_alike(WS_BIN)
        self.hands_back_alike(WS_BIN)
        self.interrupted_alike(WS_BIN)

    @unittest.skipUnless(os.environ.get("WS_RELEASED_0200"), "needs the released ws 0.2.0 (WS_RELEASED_0200)")
    def test_the_released_0_2_0_answers_as_it_does_started_directly(self) -> None:
        binary = released("WS_RELEASED_0200")
        self.answers_alike(binary)
        self.hands_back_alike(binary)
        self.interrupted_alike(binary)

    @unittest.skipUnless(os.environ.get("WS_RELEASED_0118"), "needs the released ws 0.1.18 (WS_RELEASED_0118)")
    def test_a_release_that_forwards_to_the_python_is_refused_once(self) -> None:
        # 0.1.18 at the pointer: a stale shell's `ws resume` goes through the notice to it, and
        # it forwards `resume` (the last command a release forwarded) to the Python it is
        # given, with itself as WS_SELF. The notice refuses that start: the chain ends there,
        # once, with 127 and the update named. Nothing goes round: the pointer is started
        # once and the Python once, each counted by a stand-in that refuses its thirteenth
        # start. The same release started directly ends the same way, without the notice.
        binary = released("WS_RELEASED_0118")
        starts = self.root / "starts"
        self.write(self.pointer, f'#!/bin/sh\necho pointer >>"{starts}"\n[ "$(wc -l <"{starts}")" -le 12 ] || exit 99\n'
                                 f'exec "{binary}" "$@"\n', 0o755)
        python = self.write(self.root / "python", f'#!/bin/sh\necho python >>"{starts}"\n[ "$(wc -l <"{starts}")" -le 12 ] || exit 99\n'
                                                  f'exec "{sys.executable}" "$@"\n', 0o755)
        for argv in (["resume", "--json"], ["resume", "--help"], ["resume", "a project", "--cd"]):
            with self.subTest(argv=argv):
                got = {}
                for side, command in (("shim", [sys.executable, str(SHIM), *argv]), ("direct", [str(self.pointer), *argv])):
                    starts.unlink(missing_ok=True)
                    done = self.run_it(command, {"WS_PYTHON": str(python)})
                    got[side] = (done.returncode, done.stdout, done.stderr, starts.read_text().splitlines())
                self.assertEqual(got["shim"], (127, b"", NOTICE + refused(os.path.realpath(binary)), ["pointer", "python"]))
                self.assertEqual(got["direct"], (127, b"", refused(os.path.realpath(binary)), ["pointer", "python"]))
        # What it runs itself comes back as it does started directly.
        self.answers_alike(binary, forwards=("resume",))
