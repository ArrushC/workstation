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
import signal
import subprocess
import sys
import time
import unittest
from pathlib import Path

from helpers import REPO, WS_BIN, Scratch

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


def missing(pointer: object) -> bytes:
    return f"ws: every command is the ws program's now, and {pointer} is missing: {UPDATE} puts it back\n".encode()


def refused(binary: object) -> bytes:
    return (f"ws: this command is the ws program's now, and the one that started this ({binary}) is too old to have it: "
            f"{UPDATE} brings it up to date\n").encode()


def names_of_the_binary() -> list[str]:
    """Every word the binary takes as a command or a route (crates/ws/src/cli.rs)."""
    rust = (REPO / "crates/ws/src/cli.rs").read_text(encoding="utf-8")
    names = []
    for const in ("NATIVE", "OWN", "ROUTES"):
        found = re.search(rf"pub const {const}: &\[&str\] = &\[(.*?)\];", rust, re.S)
        assert found, const
        names += re.findall(r'"([^"]+)"', re.sub(r"//[^\n]*", "", found.group(1)))
    return names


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
        names = names_of_the_binary()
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
        # stage 2.8a the Python outlived the binary and exited with 128 plus the number.
        for name in ("TERM", "KILL", "HUP", "INT", "PIPE"):
            self.write(self.pointer, f"#!/bin/sh\nkill -{name} $$\nexit 9\n", 0o755)
            shim, direct = self.shim(["status"]), self.run_it([str(self.pointer), "status"])
            number = getattr(signal, f"SIG{name}")
            self.assertEqual((shim.returncode, shim.stdout, shim.stderr), (-number, b"", NOTICE), name)
            self.assertEqual((direct.returncode, direct.stdout, direct.stderr), (-number, b"", b""), name)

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
                                     stderr=subprocess.PIPE, preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL))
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
        # stays ignored, and one that was not is not.
        told = self.root / "signals"
        self.write(self.pointer, f"#!/bin/sh\ngrep -E '^Sig(Ign|Blk):' /proc/$$/status >\"{told}\"\n", 0o755)
        for interrupt in (signal.SIG_DFL, signal.SIG_IGN):
            masks = {}
            for side, command in (("shim", [sys.executable, str(SHIM), "status"]), ("direct", [str(self.pointer), "status"])):
                told.unlink(missing_ok=True)
                done = self.run_it(command, preexec_fn=lambda: signal.signal(signal.SIGINT, interrupt))
                self.assertEqual(done.returncode, 0, done.stderr)
                masks[side] = told.read_text()
            self.assertEqual(masks["shim"], masks["direct"], interrupt)
            ignored = int(re.search(r"SigIgn:\s*([0-9a-f]+)", masks["shim"]).group(1), 16)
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
        self.assertFalse((REPO / "scripts/ws/wslib").exists())


def released(variable: str) -> str | None:
    """The released executable a variable names, checked by SHA-256 (None: not given)."""
    path = os.environ.get(variable)
    if not path:
        return None
    digest = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    assert digest == RELEASED[variable], f"{variable}={path} is {digest}, not the release's {RELEASED[variable]}"
    return path


class ThroughABinary(Scratch):
    """The notice with a real ws binary at the pointer (a link to it, never written through:
    nothing here writes at the pointer), compared with that binary started directly."""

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
        self.pointer.parent.mkdir(parents=True, exist_ok=True)
        self.pointer.unlink(missing_ok=True)
        self.pointer.symlink_to(binary)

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
                                 stdin=subprocess.DEVNULL, preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL))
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
