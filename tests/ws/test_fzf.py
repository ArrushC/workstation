"""The pickers with the real fzf, driven through a pty as a person would: previews render,
Enter picks, a change asks first (n cancels with nothing run, y runs it), alt-r records
from the reconcile list, and Esc leaves everything as it was. Skipped without fzf.

Keys are only ever sent to a ws (and the fzf it starts) that works on a scratch home,
checkout, state, configuration, working directory and temporary directory, with a PATH
that holds the test's stand-ins, this fzf and the system's own directories (a case that needs a
program to be absent has only the programs it names, Scratch.only): no mise, editor,
multiplexer or other tool of the machine's can be started by a pick. A session is ended by
this process (the pty is closed and the program killed), never by typing into it.
(The owner's rule, 2026-12-08; CLAUDE.md, "Interactive tests never touch a live home".)"""

from __future__ import annotations

import fcntl
import json
import os
import pty
import re
import select
import shutil
import struct
import subprocess
import sys
import termios
import time
import unittest

from helpers import GIT, SYSTEM_PATH, WS_CMD, Scratch, default_signals, needs_binary

ANSI = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]|\x1b[()][A-Z0-9]|\x1b[=>]|\r")


def real_fzf() -> str | None:
    """The fzf program itself. A shim of mise's is not it, and is never run to ask: that would
    start the machine's mise (until stage 2.8a this asked `<shim> which fzf` from the real
    home); with only a shim on PATH, the pickers' tests are skipped and counted."""
    found = shutil.which("fzf")
    if not found:
        return None
    real = os.path.realpath(found)
    return real if os.path.basename(real) in ("fzf", "fzf.exe") else None


FZF = real_fzf()
# Why the pickers' tests are skipped, said as it is: no fzf at all, or only something that is
# not fzf itself (a mise shim, which is never run to find the real one).
NO_FZF = ("fzf not installed" if not shutil.which("fzf") else
          f"no fzf program on PATH, only {shutil.which('fzf')} (not fzf itself: a mise shim is never run to find it)")


class Tty:
    def __init__(self, argv: list[str], cwd: str | None = None) -> None:
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            # As a person's terminal starts a program: every signal at its default, whatever
            # this run was started with (pty.fork, unlike subprocess, puts back nothing).
            default_signals()
            if cwd:
                os.chdir(cwd)
            os.execvp(argv[0], argv)
        self.ended = False
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 140, 0, 0))
        self.buf = b""
        self.pos = 0

    def expect(self, pattern: str, timeout: float = 15) -> str:
        """Wait for `pattern` in the screen text after the previous match."""
        end = time.time() + timeout
        while True:
            text = ANSI.sub(b"", self.buf).decode("utf-8", "replace")
            m = re.compile(pattern).search(text, self.pos)
            if m:
                self.pos = m.end()
                return m.group(0)
            if time.time() > end:
                raise AssertionError(f"timed out waiting for {pattern!r}; screen:\n" + text[self.pos:][-3000:])
            r, _, _ = select.select([self.fd], [], [], 0.2)
            if r:
                try:
                    chunk = os.read(self.fd, 65536)
                except OSError:
                    chunk = b""
                self.buf += chunk

    def send(self, data: bytes) -> None:
        time.sleep(0.3)  # let fzf settle on the latest query
        os.write(self.fd, data)

    def wait(self) -> int:
        end = time.time() + 15
        while time.time() < end:
            pid, status = os.waitpid(self.pid, os.WNOHANG)
            if pid:
                self.ended = True
                return os.waitstatus_to_exitcode(status)
            try:
                select.select([self.fd], [], [], 0.2)
                os.read(self.fd, 65536)
            except OSError:
                pass
        self.close()
        raise AssertionError("still running")

    def close(self) -> None:
        """End the session from here: kill what is still running and close the terminal.
        Nothing is typed to end it."""
        if not self.ended:
            for target in (-self.pid, self.pid):  # its process group (pty.fork made it a session), then it
                try:
                    os.kill(target, 9)
                except OSError:
                    pass
            try:
                os.waitpid(self.pid, 0)
            except OSError:
                pass
            self.ended = True
        try:
            os.close(self.fd)
        except OSError:
            pass


class Isolated(Scratch):
    """A scratch home, checkout, state and configuration (Scratch), and on top of it what a
    session at a terminal can reach: the working directory and the temporary directory are
    scratch too, PATH is the stand-ins, this fzf and the system's directories, fzf's own
    settings are not read, and the editor is a stand-in."""

    def setUp(self) -> None:
        super().setUp()
        os.environ.pop("WS_NONINTERACTIVE")
        os.environ["TERM"] = "xterm-256color"
        self.log = self.root / "mise.log"
        assert FZF
        self.real("fzf", FZF)   # in place of its stand-in; PATH is already closed (Scratch)
        self.tmp = self.root / "tmp dir"   # a space, on purpose: fzf is given this path in a command
        self.tmp.mkdir()
        os.environ["TMPDIR"] = str(self.tmp)
        os.environ["SHELL"] = "/bin/sh"    # what fzf runs a preview command with
        self.edits = self.root / "editor.log"
        os.environ["EDITOR"] = str(self.fake("ws-test-editor", f'printf "%s\\n" "$*" >>"{self.edits}"'))
        for name in ("FZF_DEFAULT_OPTS", "FZF_DEFAULT_OPTS_FILE", "FZF_DEFAULT_COMMAND", "VISUAL", "WS_HEALTH_ROWS"):
            os.environ.pop(name, None)
        self.ttys: list[Tty] = []
        self.addCleanup(lambda: [t.close() for t in self.ttys])

    def tty(self, *args: str) -> Tty:
        t = Tty([*WS_CMD, *args], cwd=str(self.cwd))
        self.ttys.append(t)
        return t

    def ran(self) -> str:
        return self.log.read_text() if self.log.exists() else ""


@unittest.skipUnless(FZF, NO_FZF)
class Pickers(Isolated):

    @needs_binary
    def test_palette_asks_before_a_change(self) -> None:
        self.fake_mise(log=self.log)
        t = self.tty("rebuild", "python")
        t.expect(r"Rebuild the Python env")
        t.expect(r"kind:\s+change")           # the preview says what kind of action it is
        t.send(b"\r")
        t.expect(r"run python-env --rebuild[\s\S]*Run it\? \[y/N\]")
        t.send(b"n\r")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        self.assertNotIn("python-env", self.log.read_text() if self.log.exists() else "")
        t = self.tty("rebuild", "python")
        t.expect(r"Rebuild the Python env")
        t.send(b"\r")
        t.expect(r"Run it\?")
        t.send(b"y\r")
        self.assertEqual(t.wait(), 0)
        self.assertIn(f"-C {self.home} run python-env --rebuild", self.log.read_text())

    @needs_binary
    def test_palette_escape(self) -> None:
        self.fake_mise(log=self.log)
        t = self.tty()
        t.expect(r"Reconcile dotfiles")
        t.send(b"\x1b")
        self.assertEqual(t.wait(), 0)
        self.assertNotRegex(self.log.read_text() if self.log.exists() else "", r"dot (apply|add|diff)|run ")

    @needs_binary
    def test_reconcile_records_from_the_list(self) -> None:
        st = self.entries({"target": "~/.rc file", "source": "dotfiles/rc file"})
        src, live = self.repo / "dotfiles/rc file", self.home / ".rc file"
        self.write(src, "one\n")
        self.write(live, "one\n")
        self.fake_mise(st, log=self.log)
        recorded = subprocess.run([*WS_CMD, "baseline", "record"], capture_output=True, text=True)
        self.assertEqual((recorded.returncode, recorded.stderr), (0, ""))
        self.write(live, "one\nlive edit\n")
        t = self.tty("reconcile")
        t.expect(r"local\s+~/\.rc file")
        t.expect(r"baseline: yes")            # the preview, with the local change below it
        t.expect(r"\+live edit")
        t.send(b"\x1br")                      # alt-r: record
        t.expect(r"record ~/\.rc file\? \[y/N\]")
        t.send(b"y\r")
        t.expect(r"done: record")
        t.expect(r"Press Enter")
        t.send(b"\r")
        t.expect(r"Nothing to reconcile")
        self.assertEqual(t.wait(), 0)
        self.assertEqual(src.read_text(), "one\nlive edit\n")

    @needs_binary
    def test_reconcile_escape_changes_nothing(self) -> None:
        st = self.entries({"target": "~/.rc", "source": "dotfiles/rc"})
        self.write(self.repo / "dotfiles/rc", "repo\n")
        self.write(self.home / ".rc", "live\n")
        self.fake_mise(st, log=self.log)
        t = self.tty("reconcile")
        t.expect(r"\?\s+~/\.rc")
        t.expect(r"no baseline")
        t.send(b"\r")                          # into the action menu
        t.expect(r"edit: open the live file")
        t.send(b"\x1b")                        # back out of it
        t.expect(r"\?\s+~/\.rc")
        t.send(b"\x1b")                        # and out of the list
        self.assertEqual(t.wait(), 0)
        self.assertEqual(((self.home / ".rc").read_text(), (self.repo / "dotfiles/rc").read_text()), ("live\n", "repo\n"))

    @needs_binary
    def test_open_picks_a_project(self) -> None:
        # `ws open` is the binary's (0.1.16): its own picker, with real fzf at a terminal
        # of the test's, in the scratch home. (Until stage 2.4c this ran the Python's.)
        proj = self.home / "projects/my app"
        proj.mkdir(parents=True)
        subprocess.run([GIT, "init", "-q", str(proj)], check=True, capture_output=True)   # the machine's, by its path
        self.write(self.root / "cfg/projects.toml", f'roots = ["{proj.parent}"]\n')
        zlog = self.root / "zellij.log"
        self.fake("zellij", f'[ "$1" = list-sessions ] || printf "%s|%s\\n" "$PWD" "$*" >>"{zlog}"')
        self.fake_mise(log=self.log)
        os.environ["WS_NO_EXEC"] = "1"
        os.environ["WS_MUX"] = "zellij"  # the fake above; a host's own hc must not take over
        t = self.tty("open")
        t.expect(r"my app")
        t.expect(r"session: my-app-[0-9a-f]{6} \(none yet: create\)")
        t.send(b"\r")
        self.assertEqual(t.wait(), 0)
        cwd, args = zlog.read_text().strip().split("|")
        self.assertEqual(cwd, str(proj.resolve()))
        self.assertRegex(args, r"^--session my-app-[0-9a-f]{6} --new-session-with-layout dev$")


CATALOGUE = """\
[groups]
order = ["main"]
main = "Main"

[[action]]
id = "about"
title = "What this is"
group = "main"
kind = "info"
text = ["one line", "another line"]

[[action]]
id = "status"
title = "Dotfile status"
group = "main"
kind = "read"
run = ["mise", "-C", "{home}", "dot", "status"]

[[action]]
id = "record"
title = "Record local edits"
group = "main"
kind = "change"
run = ["mise", "-C", "{home}", "dot", "add", "--changed", "two words"]

[[action]]
id = "rebuild"
title = "Rebuild the Python env"
group = "main"
kind = "change"
fixes = ["python-env"]
task = "python-env"
task_args = ["--rebuild"]

[[action]]
id = "edit-one"
title = "Edit a managed file"
group = "main"
kind = "open"
run = ["mise", "-C", "{home}", "dot", "edit", "{arg}"]
pick = "dotfile-targets"

[[action]]
id = "zs"
title = "A session here"
group = "main"
kind = "open"
insert = "zs"

[[action]]
id = "checkout"
title = "Go to the checkout"
group = "main"
kind = "open"
cd = "{repo}"

[[action]]
id = "overrides"
title = "Edit this host's overrides"
group = "main"
kind = "open"
edit = "{repo}/config.local.toml"

[[action]]
id = "readme"
title = "Read the commands"
group = "main"
kind = "open"
doc = "README.md#ws"

[[action]]
id = "fails"
title = "A command that fails"
group = "main"
kind = "read"
run = ["mise", "-C", "{home}", "doctor"]

[[action]]
id = "update"
title = "Update through a ws command"
group = "main"
kind = "change"
ws = ["update", "--skip", "packages"]

[[action]]
id = "broken"
title = "Malformed on purpose"
group = "main"
kind = "change"
run = ["mise", "{nothing}"]
"""

ROWS = "ok\\tdisk\\tplenty\\nbad\\tpython-env\\twpy reports 3.9\\nwarn\\tnot a row we fix\\tsee the docs\\n"


@needs_binary
@unittest.skipUnless(FZF, NO_FZF)
class NativePalette(Isolated):
    """Stage 2.3: the ws binary's own palette, previews, dispatch and health picker, with the
    real fzf, over a fixture catalogue whose every action runs a stand-in."""

    def setUp(self) -> None:
        super().setUp()
        self.write(self.repo / "scripts/ws/actions.toml", CATALOGUE)
        self.write(self.repo / "README.md", "# checkout\n\n## ws\n\nthe commands\n\n## after\n\nnot shown\n")
        # The catalogue is read beside the script the binary would forward to: this one,
        # which is not there. Nothing here is forwarded.
        os.environ["WS_FORWARD_SCRIPT"] = str(self.repo / "scripts/ws/ws.py")
        os.environ.pop("WS_PYTHON", None)
        self.out = self.root / "ws-out"
        os.environ["WS_OUT"] = str(self.out)
        status = {"files": [{"target": "~/.zshrc", "mode": "copy", "state": "ok"},
                            {"target": "~/.zshenv", "mode": "copy", "state": "differs"}]}
        self.write(self.root / "status.json", json.dumps(status))
        self.fake("mise", f'''printf '%s\\n' "$*" >>"{self.log}"
[ -z "${{WS_HEALTH_ROWS:-}}" ] || printf '{ROWS}' >"$WS_HEALTH_ROWS"
case " $* " in
  *" dot status --json"*) cat "{self.root}/status.json" ;;
  *" tasks ls "*) echo '[]' ;;
  *" doctor "*) exit 7 ;;
  *" run health "*) echo "== the report =="; exit 3 ;;
esac''')

    def pick(self, query: str, ident: str, *args: str) -> Tty:
        """Start the palette, search, and wait until the row under the cursor is the one
        meant (its preview names its id) before anything else is pressed."""
        t = self.tty(*args)
        t.expect(r"ws> ")
        t.send(query.encode())
        at = t.pos
        t.expect(rf"from:\s+scripts/ws/actions\.toml \({ident}\)")
        t.pos = at   # what else that preview says is looked for from here
        return t

    def nothing_left_behind(self) -> None:
        self.assertEqual(sorted(p.name for p in self.tmp.iterdir()), [], "a scratch directory was left")

    def test_a_read_runs_at_once_and_its_status_is_the_commands(self) -> None:
        t = self.pick("status", "status")
        t.send(b"\r")
        t.expect(r"\$ mise -C .* dot status")
        self.assertEqual(t.wait(), 0)
        self.assertIn(f"-C {self.home} dot status\n", self.ran())
        t = self.pick("fails", "fails")
        t.send(b"\r")
        self.assertEqual(t.wait(), 7)
        self.nothing_left_behind()

    def test_a_change_asks_and_only_yes_runs_it(self) -> None:
        for answer, runs in ((b"n\r", False), (b"\r", False), (b"y\r", True)):
            with self.subTest(answer=answer):
                self.log.unlink(missing_ok=True)
                t = self.pick("record", "record")
                t.expect(r"kind:\s+change")
                t.send(b"\r")
                t.expect(r"\$ mise -C .* dot add --changed 'two words'[\s\S]*Run it\? \[y/N\]")
                t.send(answer)
                if not runs:
                    t.expect(r"cancelled: nothing ran")
                self.assertEqual(t.wait(), 0)
                self.assertEqual("dot add --changed two words" in self.ran(), runs, self.ran())
        self.nothing_left_behind()

    def test_a_change_through_a_ws_command_asks_too(self) -> None:
        t = self.pick("update through", "update")
        t.send(b"\r")
        t.expect(r"\$ ws update --skip packages[\s\S]*Run it\? \[y/N\]")
        t.send(b"n\r")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        self.assertNotIn("run update", self.ran())
        t = self.pick("update through", "update")
        t.send(b"\r")
        t.expect(r"Run it\?")
        t.send(b"y\r")
        self.assertEqual(t.wait(), 0)
        self.assertIn(f"-C {self.home} run update --skip packages\n", self.ran())

    def test_escape_and_ctrl_c_run_nothing(self) -> None:
        for key in (b"\x1b", b"\x03"):
            with self.subTest(key=key):
                t = self.pick("record", "record")
                t.send(key)
                self.assertEqual(t.wait(), 0)
                self.assertNotIn("dot add", self.ran())
                self.assertFalse(self.out.exists())
        # And at the question: Ctrl-D is no.
        t = self.pick("record", "record")
        t.send(b"\r")
        t.expect(r"Run it\?")
        t.send(b"\x04")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        self.assertNotIn("dot add", self.ran())
        self.nothing_left_behind()

    def test_the_preview_follows_the_cursor(self) -> None:
        # No search: the first row is under the cursor, and each move down asks ws for the
        # next row's preview, by its number, from a directory whose path has a space in it.
        t = self.tty()
        t.expect(r"from:\s+scripts/ws/actions\.toml \(about\)")
        t.send(b"\x1b[B")
        t.expect(r"from:\s+scripts/ws/actions\.toml \(status\)")
        t.send(b"\x1b[B")
        t.expect(r"from:\s+scripts/ws/actions\.toml \(record\)")
        t.send(b"\x1b")
        self.assertEqual(t.wait(), 0)
        self.assertEqual(self.ran().count("tasks ls"), 1, "the tasks were listed once, not at each preview")
        self.nothing_left_behind()

    def test_a_malformed_action_is_shown_as_not_run_and_is_not_run(self) -> None:
        t = self.pick("malformed", "broken")
        t.expect(r"not run: \{nothing\} is not something ws fills in")
        t.send(b"\r")
        t.expect(r"broken: not run: \{nothing\} is not something ws fills in")
        self.assertEqual(t.wait(), 1)
        self.assertEqual([line for line in self.ran().splitlines() if "tasks ls" not in line], [])

    def test_text_insert_cd_edit_and_doc(self) -> None:
        t = self.pick("what this", "about")
        t.send(b"\r")
        t.expect(r"one line\s+another line")
        self.assertEqual(t.wait(), 0)
        t = self.pick("session", "zs")
        t.expect(r"put on your prompt")
        t.send(b"\r")
        self.assertEqual(t.wait(), 0)
        t = self.pick("checkout", "checkout")
        t.send(b"\r")
        self.assertEqual(t.wait(), 0)
        self.assertEqual(self.out.read_text().splitlines(), ["insert\tzs", f"cd\t{self.repo}"])
        t = self.pick("overrides", "overrides")
        t.send(b"\r")
        self.assertEqual(t.wait(), 0)
        self.assertEqual(self.edits.read_text().splitlines(), [str(self.repo / "config.local.toml")])
        self.a_document_is_shown_by_the_pager()

    def a_document_is_shown_by_the_pager(self) -> None:
        # The document is shown by the first viewer found (glow, bat), else by the pager, less.
        # This is the pager's case: PATH holds the pager, the picker and what the mise stand-in
        # needs, so neither viewer is on it, whatever the host has installed (none of less's
        # settings is inherited: helpers.UNSET).
        self.only("mise", "bash", "fzf", "less")
        listings = self.ran().count("tasks ls")
        self.assertEqual([shutil.which(viewer) for viewer in ("glow", "bat")], [None, None],
                         "a viewer of the machine's would show the document")
        t = self.pick("read the", "readme")
        t.send(b"\r")
        t.expect(r"## ws\s+the commands")
        self.assertEqual(t.wait(), 0)
        self.assertGreater(self.ran().count("tasks ls"), listings, "the mise stand-in could not start on this PATH")
        self.assertNotIn("not shown", re.sub(r"\s+", " ", t.buf.decode("utf-8", "replace")[-400:]))
        self.assertEqual([line for line in self.ran().splitlines() if "tasks ls" not in line], [])
        self.nothing_left_behind()

    def test_a_dotfile_target_is_picked_before_the_command(self) -> None:
        t = self.pick("managed", "edit-one")
        t.expect(r"asks:\s+dotfile-targets first")
        t.send(b"\r")
        t.expect(r"dotfile> ")
        t.send(b"zshenv")
        t.send(b"\r")
        t.expect(r"\$ mise -C .* dot edit '?~/\.zshenv'?")
        self.assertEqual(t.wait(), 0)
        self.assertIn(f"-C {self.home} dot edit ~/.zshenv\n", self.ran())
        # Esc at the second picker: nothing ran.
        self.log.unlink()
        t = self.pick("managed", "edit-one")
        t.send(b"\r")
        t.expect(r"dotfile> ")
        t.send(b"\x1b")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        self.assertNotIn("dot edit", self.ran())

    def test_a_persons_own_fzf_options_cannot_change_what_is_run(self) -> None:
        # Options a person may have set for every fzf: the search typed is printed before
        # the row, and several rows may be marked. ws ends its own options with ones that
        # make fzf print the one row accepted and nothing else, and acts only on exactly
        # that; here the search is "1", which is also the number of another row (Dotfile
        # status). (An option that accepts a row
        # without showing the picker, such as --select-1, is the person's own choice of how
        # their fzf answers: the row is still one that was sent, and a change still asks.)
        os.environ["FZF_DEFAULT_OPTS"] = "--print-query --multi --bind tab:toggle+down"
        t = self.tty()
        t.expect(r"ws> ")
        t.send(b"1")
        t.send(b"\x15")                       # ctrl-u: the search is emptied again, "1" was typed
        t.send(b"local edits")
        t.expect(r"from:\s+scripts/ws/actions\.toml \(record\)")
        t.send(b"\r")
        t.expect(r"\$ mise -C .* dot add --changed 'two words'[\s\S]*Run it\? \[y/N\]")
        t.send(b"n\r")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        # A search that is exactly another row's number: the row under the cursor is what
        # is asked about, not row 1.
        self.write(self.repo / "scripts/ws/actions.toml", CATALOGUE.replace('title = "Record local edits"', 'title = "Record local edits 1"'))
        t = self.tty()
        t.expect(r"ws> ")
        t.send(b"1")
        t.expect(r"from:\s+scripts/ws/actions\.toml \(record\)")
        t.send(b"\r")
        t.expect(r"\$ mise -C .* dot add --changed[\s\S]*Run it\? \[y/N\]")
        t.send(b"n\r")
        self.assertEqual(t.wait(), 0)
        # Marking rows: ws tells fzf, after the person's options, to print one row, so Tab
        # marks nothing and Enter answers with the row under the cursor (two down from the
        # first: Record local edits), which is asked about as ever.
        t = self.tty()
        t.expect(r"from:\s+scripts/ws/actions\.toml \(about\)")
        t.send(b"\t")
        t.send(b"\t")
        t.expect(r"from:\s+scripts/ws/actions\.toml \(record\)")
        t.send(b"\r")
        t.expect(r"\$ mise -C .* dot add --changed[\s\S]*Run it\? \[y/N\]")
        t.send(b"n\r")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        self.assertEqual([line for line in self.ran().splitlines() if "tasks ls" not in line], [])

    def test_no_fzf_or_no_terminal_lists_instead(self) -> None:
        listed = subprocess.run([*WS_CMD, "local", "edits"], capture_output=True, text=True, cwd=self.cwd)
        self.assertEqual((listed.returncode, listed.stderr), (0, ""))
        self.assertRegex(listed.stdout, r"^change  Record local edits +mise -C .* dot add --changed 'two words'\n$")
        self.without_fzf_the_actions_are_listed()

    def without_fzf_the_actions_are_listed(self) -> None:
        # At a terminal, with no fzf on PATH whatever the host has installed: only the mise
        # stand-in and the shell it is written in.
        self.only("mise", "bash")
        listings = self.ran().count("tasks ls")
        self.assertIsNone(shutil.which("fzf"), "the machine's fzf would open the picker")
        t = self.tty("local", "edits")
        t.expect(r"change  Record local edits")
        self.assertEqual(t.wait(), 0)
        self.assertGreater(self.ran().count("tasks ls"), listings, "the mise stand-in could not start on this PATH")
        self.assertNotIn("dot add", self.ran())

    def test_a_program_the_host_has_installed_cannot_reach_the_cases_that_need_it_absent(self) -> None:
        # A host with fzf, glow and bat in its system directories (RHEL 8 with those packages,
        # 2026-12-21: both cases failed there), made here as one more directory on PATH whose
        # programs record a start. Taking away the stand-ins alone leaves the host's to be found;
        # the two cases find none and start none.
        host, started = self.root / "host", self.root / "host.calls"
        for name in ("fzf", "glow", "bat"):
            self.write(host / name, f'#!/bin/sh\necho "{name} $*" >>"{started}"\nexit 0\n', 0o755)
        beside = os.pathsep.join((str(self.bin), str(host), *SYSTEM_PATH))
        for case, needed_absent in ((self.a_document_is_shown_by_the_pager, ("glow", "bat")),
                                    (self.without_fzf_the_actions_are_listed, ("fzf",))):
            with self.subTest(case=case.__name__):
                os.environ["PATH"] = beside
                started.unlink(missing_ok=True)
                for name in needed_absent:
                    (self.bin / name).unlink()
                    self.assertEqual(shutil.which(name), str(host / name), "the host's program is in reach")
                case()
                self.assertFalse(started.exists(), started.read_text() if started.exists() else "")

    def test_health_offers_the_repair_of_a_row_and_asks(self) -> None:
        t = self.tty("health")
        t.expect(r"== the report ==")
        t.expect(r"fix> ")
        t.expect(r"python-env: -> Rebuild the Python env")
        t.expect(r"not a row we fix: \(no repair action")
        t.send(b"python-env")
        t.expect(r"python-env: wpy reports 3\.9[\s\S]*repairs: health rows python-env")
        t.send(b"\r")
        t.expect(r"\$ mise -C .* run python-env --rebuild[\s\S]*Run it\? \[y/N\]")
        t.send(b"n\r")
        t.expect(r"cancelled: nothing ran")
        self.assertEqual(t.wait(), 0)
        self.assertNotIn("run python-env", self.ran())
        t = self.tty("health")
        t.expect(r"fix> ")
        t.send(b"python-env")
        t.expect(r"repairs: health rows python-env")
        t.send(b"\r")
        t.expect(r"Run it\?")
        t.send(b"y\r")
        self.assertEqual(t.wait(), 0)
        self.assertIn(f"-C {self.home} run python-env --rebuild\n", self.ran())
        # Esc: the report's own status, and nothing repaired.
        self.log.unlink()
        t = self.tty("health")
        t.expect(r"fix> ")
        t.send(b"\x1b")
        self.assertEqual(t.wait(), 3)
        self.assertNotIn("run python-env", self.ran())
        self.nothing_left_behind()


if __name__ == "__main__":
    unittest.main()
