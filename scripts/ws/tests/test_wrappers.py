"""The zsh and bash `ws` wrappers (zshrc.tera, bashrc.tera). They start this host's active
ws program by its absolute path (~/.local/bin/ws); here that is a stand-in. They apply a
handed-back `cd` (paths with spaces), put a command on the prompt for the user (zsh's buffer
stack; bash's editable line, under a pty), pass ws's exit status through, hand wsa to `ws
apply`, and with no pointer say how to get one and return 127.

And the wrappers as they were before they switched (old_wrappers/), which a shell opened
before that update still has in memory: they run ws.py on Python, and ws.py (from stage
2.8a the notice) says once, on stderr, that the shell is stale and hands the words, whatever
they are, to the binary, whose output, status and hand-back reach the shell as they would
from the new wrapper. What ws.py does when started directly is test_shim.py's.
Nushell's wrapper is covered by scripts/test-config-nu.sh, PowerShell's by test_commands.py."""

from __future__ import annotations

import os
import pty
import re
import select
import shutil
import signal
import subprocess
import sys
import unittest
from pathlib import Path

from helpers import REPO, WS_BIN, Scratch

# The one line ws.py writes for each command of a stale shell (stage 2.8a).
NOTICE = "ws: this shell's ws is from before an update: open a new shell (or exec $SHELL) to get the current one\n"

STUB = """import os, sys
args = sys.argv[1:]
out = os.environ["WS_OUT"]
with open(out, "a") as fh:
    if args[:1] == ["cd"]:
        fh.write("cd\\t" + args[1] + "\\n")
    elif args[:1] == ["insert"]:
        fh.write("insert\\t" + args[1] + "\\n")
print("shell=" + os.environ.get("WS_SHELL", ""))
if args[:1] == ["apply"]:
    print("apply " + repr(args[1:]))
    sys.exit(7)  # a refusal or mise's own failure: the shell must see it
sys.exit(int(args[1]) if args[:1] == ["exit"] else 0)
"""


def functions(rc: Path, names: tuple[str, ...]) -> str:
    """The named functions' definitions, as written in the rc template."""
    text = rc.read_text(encoding="utf-8")
    out = []
    for n in names:
        m = re.search(rf"^{re.escape(n)}\(\) \{{(?: [^\n]*\}}\n|\n.*?^\}}\n)", text, re.S | re.M)  # one line, or a body
        assert m, f"{n} not in {rc}"
        out.append(m.group(0))
    return "\n".join(out)


class Wrappers(Scratch):
    def setUp(self) -> None:
        super().setUp()
        self.stub = self.write(self.root / "stub.py", STUB)
        # mise is never asked: a call would be recorded here, and the tests look.
        self.fake("mise", f'echo "mise $*" >>"{self.root}/mise.calls"')
        self.pointer = self.home / ".local/bin/ws"
        self.point_at(self.stub)
        self.target = self.root / "a dir with spaces"
        self.target.mkdir()

    def point_at(self, program: Path) -> None:
        """Make the pointer a stand-in that runs `program` on this Python."""
        self.pointer.parent.mkdir(parents=True, exist_ok=True)
        self.pointer.unlink(missing_ok=True)
        self.pointer.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{program}" "$@"\n')
        self.pointer.chmod(0o755)

    def script(self, shell: str) -> Path:
        rc = REPO / "dotfiles" / f"{shell}rc.tera"
        return self.write(self.root / f"funcs.{shell}", functions(rc, ("ws", "wsh", "wsa")))

    def run_shell(self, shell: str, body: str) -> subprocess.CompletedProcess[str]:
        argv = [shell, "-f", "-c"] if shell == "zsh" else [shell, "--norc", "--noprofile", "-c"]
        return subprocess.run([*argv, f"source '{self.script(shell)}'\n{body}"], capture_output=True, text=True)

    @unittest.skipUnless(shutil.which("zsh"), "zsh not installed")
    def test_zsh(self) -> None:
        p = self.run_shell("zsh", f"ws cd '{self.target}'; pwd; ws insert 'wsa --yes'; read -z line; print -r -- \"buffer=$line\"; ws exit 3; echo rc=$?")
        self.assertEqual(p.stdout.splitlines(), ["shell=zsh", str(self.target), "shell=zsh", "buffer=wsa --yes",
                                                 "shell=zsh", "rc=3"], p.stderr)

    def test_wsa_is_ws_apply(self) -> None:
        # One program behind every shell's wsa; its arguments reach it as given.
        for shell in ("zsh", "bash") if shutil.which("zsh") else ("bash",):
            p = self.run_shell(shell, "wsa --force-dotfiles 'two words'; echo rc=$?")
            self.assertEqual(p.stdout.splitlines(), [f"shell={shell}", "apply ['--force-dotfiles', 'two words']", "rc=7"],
                             p.stderr)

    def test_bash_cd_and_status(self) -> None:
        p = self.run_shell("bash", f"ws cd '{self.target}'; pwd; ws exit 4; echo rc=$?")
        self.assertEqual(p.stdout.splitlines(), ["shell=bash", str(self.target), "shell=bash", "rc=4"], p.stderr)

    def test_bash_insert_is_an_editable_line(self) -> None:
        # bash has no print -z: the wrapper offers the command on an editable line, so it
        # runs only when the user presses Enter.
        marker = self.root / "ran"
        pid, fd = pty.fork()
        if pid == 0:
            os.execvp("bash", ["bash", "--norc", "--noprofile", "-c",
                               f"source '{self.script('bash')}'; ws insert \"touch '{marker}'\""])
        out = b""
        while b"$ " not in out:
            r, _, _ = select.select([fd], [], [], 10)
            if not r:
                break
            out += os.read(fd, 1024)
        self.assertFalse(marker.exists())  # offered, not run
        self.assertIn(b"touch", out)
        os.write(fd, b"\r")
        while True:
            r, _, _ = select.select([fd], [], [], 10)
            if not r:
                break
            try:
                if not os.read(fd, 1024):
                    break
            except OSError:
                break
        os.waitpid(pid, 0)
        self.assertTrue(marker.exists())

    def shells(self) -> tuple[str, ...]:
        return ("zsh", "bash") if shutil.which("zsh") else ("bash",)

    def test_the_wrapper_starts_the_pointer_and_asks_mise_nothing(self) -> None:
        # No `mise which`, no PATH lookup: the absolute path, and nothing in between.
        for shell in self.shells():
            with self.subTest(shell):
                p = self.run_shell(shell, "ws exit 0; echo rc=$?")
                self.assertEqual(p.stdout.splitlines(), [f"shell={shell}", "rc=0"], p.stderr)
                self.assertFalse((self.root / "mise.calls").exists(), "the wrapper asked mise something")
                body = functions(REPO / "dotfiles" / f"{shell}rc.tera", ("ws",))
                self.assertIn('"$HOME/.local/bin/ws" "$@"', body)
                for gone in ("python-cli", "ws.py", "mise which", "$(mise", "command -v"):
                    self.assertNotIn(gone, body)
                # mise is named once, in what it says when there is no pointer.
                self.assertEqual([line for line in body.splitlines() if "mise " in line and "puts it back" not in line], [])

    def test_a_missing_pointer_says_the_command_and_returns_127(self) -> None:
        # No falling back to the Python: one line with the way to get it, and 127.
        self.pointer.unlink()
        self.write(self.repo / "scripts/ws/ws.py", "print('the Python ran')\n")
        for shell in self.shells():
            with self.subTest(shell):
                p = self.run_shell(shell, "ws status; echo rc=$?")
                self.assertEqual(p.stdout.splitlines(), ["rc=127"], p.stderr)
                self.assertEqual(len(p.stderr.strip().splitlines()), 1, p.stderr)
                self.assertIn("mise -C ~ run update", p.stderr)
                self.assertIn(".local/bin/ws is missing", p.stderr)
        # A link whose target is gone, and a file that cannot be run, are the same to it.
        self.pointer.symlink_to(self.root / "gone")
        p = self.run_shell("bash", "ws status; echo rc=$?")
        self.assertEqual(p.stdout.splitlines(), ["rc=127"], p.stderr)

    def test_ws_from_a_project_directory_uses_the_pointer(self) -> None:
        # A project with its own mise config and its own `ws` on PATH changes nothing.
        project = self.root / "project"
        self.write(project / "mise.toml", '[tools]\n"github:ArrushC/workstation" = "0.0.1"\n')
        self.write(project / "ws", "#!/bin/sh\necho 'the project ws'\n", 0o755)
        for shell in self.shells():
            with self.subTest(shell):
                p = self.run_shell(shell, f"cd '{project}'; PATH=\"$PWD:$PATH\"; ws exit 5; echo rc=$?")
                self.assertEqual(p.stdout.splitlines(), [f"shell={shell}", "rc=5"], p.stderr)

    def test_a_shell_opened_before_an_upgrade_uses_the_new_binary(self) -> None:
        # The path is read on every call: when the pointer moves, the same shell follows.
        newer = self.write(self.root / "newer.py", "print('the newer release')\n")
        for shell in self.shells():
            with self.subTest(shell):
                self.point_at(self.stub)
                marker = self.root / f"moved.{shell}"
                # The move is made from inside the shell, between its two calls.
                self.write(self.root / "move.sh", f'#!/bin/sh\nprintf \'#!/bin/sh\\nexec "{sys.executable}" "{newer}" "$@"\\n\' >"{self.pointer}.new" && chmod +x "{self.pointer}.new" && mv "{self.pointer}.new" "{self.pointer}" && touch "{marker}"\n', 0o755)
                p = self.run_shell(shell, f"ws exit 0; '{self.root}/move.sh'; ws exit 0")
                self.assertEqual(p.stdout.splitlines(), [f"shell={shell}", "the newer release"], p.stderr)
                self.assertTrue(marker.exists())

    def test_ssh_without_a_login_shell_finds_ws(self) -> None:
        # `ssh host ws ...` runs no rc file, so there is no function: ~/.local/bin is on the
        # PATH there, and `ws` is the pointer itself.
        env = {"HOME": str(self.home), "PATH": f"{self.home}/.local/bin:/usr/bin:/bin", "WS_OUT": os.devnull}
        p = subprocess.run(["sh", "-c", "ws exit 6; echo rc=$?"], env=env, capture_output=True, text=True)
        self.assertEqual(p.stdout.splitlines(), ["shell=", "rc=6"], p.stderr)

    def test_completion_asks_the_pointer(self) -> None:
        self.write(self.root / "complete.py", "import sys\nprint('\\n'.join(['reconcile', 'resume'] if sys.argv[1:] == ['complete', 're'] else sys.argv[1:]))\n")
        self.point_at(self.root / "complete.py")
        completion = self.write(self.root / "completion.bash", (REPO / "dotfiles/config/bash/completions.bash").read_text())
        p = subprocess.run(["bash", "--norc", "--noprofile", "-c",
                            f"source '{completion}'; COMP_WORDS=(ws re); COMP_CWORD=1; _workstation_complete_ws; printf '%s\\n' \"${{COMPREPLY[@]}}\""],
                           capture_output=True, text=True)
        self.assertEqual(p.stdout.split(), ["reconcile", "resume"], p.stderr)
        if shutil.which("zsh"):
            # zsh's _ws, run with a compadd that prints what it is given (its options, then the
            # candidates): the candidates with a pointer, and no compadd at all (so not one
            # empty candidate) without.
            def zsh_ws(words: str, current: int):
                run = ("compadd() { local a=${@[-1]}; print -r -- \"${@[1,-2]} n=${#${(P)a}} ${(P)a}\" }; "
                       f"words=({words}); CURRENT={current}; source '{REPO}/dotfiles/config/zsh/completions/_ws'")
                env = {"HOME": str(self.home), "PATH": "/usr/bin:/bin"}
                return subprocess.run(["zsh", "-f", "-c", run], capture_output=True, text=True, env=env)
            p = zsh_ws("ws re", 2)
            self.assertEqual(p.stdout.strip(), "-a n=2 reconcile resume", p.stderr)
            # The words reach ws as a command would get them, not as written on the line
            # (`\~/.z` is `~/.z`, `'my pro'` is `my pro`); a candidate that is a dotfile target
            # goes on the line as `~/...` (-Q), where plain compadd made it `\~/...`, which the
            # next Tab then failed to match. (complete.py prints the words it was given.)
            p = zsh_ws(r"ws edit '\~/.z'", 3)
            self.assertEqual(p.stdout.splitlines(), ["-a n=2 complete edit", "-Q -a n=1 ~/.z"], p.stderr)
            p = zsh_ws(r"ws open \"'my pro'\"", 3)
            self.assertEqual(p.stdout.splitlines(), ["-a n=3 complete open my pro"], p.stderr)
            self.pointer.unlink()
            p = zsh_ws("ws re", 2)
            self.assertEqual((p.stdout.strip(), p.stderr), ("", ""))
            self.point_at(self.root / "complete.py")
        self.assertNotIn("python-cli", (REPO / "dotfiles/config/zsh/completions/_ws").read_text())
        self.assertIn('"$HOME/.local/bin/ws" complete', (REPO / "dotfiles/config/zsh/completions/_ws").read_text())


RECORDER = """import json, os, sys
args = sys.argv[1:]
with open(os.environ["BINARY_CALLS"], "a") as fh:
    fh.write(" ".join(args) + "|depth=" + os.environ.get("WS_DISPATCH_DEPTH", "") + "\\n")
# The arguments one by one (their boundaries), and the shell the wrapper named.
with open(os.environ["BINARY_CALLS"] + ".argv", "a") as fh:
    fh.write(json.dumps([args, os.environ.get("WS_SHELL", "")]) + "\\n")
out = os.environ.get("WS_OUT")
# What a pick can ask the shell to do: `reconcile`, or the palette given the word hand-back.
if out and (args[:1] == ["reconcile"] or "hand-back" in args):
    with open(out, "a") as fh:
        fh.write("cd\\t" + os.environ["BINARY_CD"] + "\\n")
print("the binary ran: " + " ".join(args))
sys.exit(4 if args[:1] == ["apply"] else 9 if "exit-nine" in args else 0)
"""


class OldWrappers(Scratch):
    """A shell opened before stage 9.1 keeps the `ws` function it loaded, which runs ws.py on
    Python. Those functions, exactly as they were (old_wrappers/), against this tree's real
    ws.py: from stage 2.8a the notice, so every command lands in the binary as typed, after
    one line on stderr that says the shell is stale (until stage 2.6c the four the binary had
    forwarded stayed in Python; until 2.8a the Python routed each word itself)."""

    def setUp(self) -> None:
        super().setUp()
        # The real program of this tree, where the old wrapper looks for it.
        (self.repo / "scripts").mkdir(parents=True, exist_ok=True)
        (self.repo / "scripts/ws").symlink_to(REPO / "scripts/ws")
        self.fake("mise", f'[ "$3" = which ] && echo "{sys.executable}"')
        self.calls = self.root / "binary.calls"
        self.target = self.root / "a dir with spaces"
        self.target.mkdir()
        self.pointer = self.home / ".local/bin/ws"
        self.pointer.parent.mkdir(parents=True)
        recorder = self.write(self.root / "recorder.py", RECORDER)
        self.pointer.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{recorder}" "$@"\n')
        self.pointer.chmod(0o755)
        self.env = {k: v for k, v in os.environ.items() if k not in ("WS_SELF", "WS_NATIVE")}
        self.env.update(BINARY_CALLS=str(self.calls), BINARY_CD=str(self.target))

    def run_old(self, shell: str, body: str) -> subprocess.CompletedProcess[str]:
        old = Path(__file__).parent / "old_wrappers" / shell
        argv = [shell, "-f", "-c"] if shell == "zsh" else [shell, "--norc", "--noprofile", "-c"]
        return subprocess.run([*argv, f"source '{old}'\n{body}"], capture_output=True, text=True, env=self.env)

    def shells(self) -> tuple[str, ...]:
        return ("zsh", "bash") if shutil.which("zsh") else ("bash",)

    def binary_calls(self) -> list[str]:
        return self.calls.read_text().splitlines() if self.calls.exists() else []

    def binary_argv(self) -> list[list]:
        import json

        argv = Path(f"{self.calls}.argv")
        return [json.loads(line) for line in argv.read_text().splitlines()] if argv.exists() else []

    def forget(self) -> None:
        self.calls.unlink(missing_ok=True)
        Path(f"{self.calls}.argv").unlink(missing_ok=True)

    def test_the_fixtures_are_the_wrappers_that_run_the_python(self) -> None:
        for shell in ("zsh", "bash"):
            text = (Path(__file__).parent / "old_wrappers" / shell).read_text()
            self.assertIn('python-cli "$HOME/.config/mise/scripts/ws/ws.py" "$@"', text)

    def test_an_old_wrapper_runs_a_ported_command_in_the_binary(self) -> None:
        for shell in self.shells():
            with self.subTest(shell):
                self.forget()
                p = self.run_old(shell, "ws status --json; echo rc=$?; ws apply --yes; echo rc=$?; ws reconcile --list; echo rc=$?; pwd")
                self.assertEqual(p.stdout.splitlines(), [
                    "the binary ran: status --json", "rc=0",
                    "the binary ran: apply --yes", "rc=4",          # its exit status, through Python, unchanged
                    "the binary ran: reconcile --list", "rc=0",
                    str(self.target),                                 # and what it asked the shell to do
                ], p.stderr)
                self.assertEqual(p.stderr, NOTICE * 3)                # one line a command, nothing else
                self.assertEqual(self.binary_calls(), ["status --json|depth=1", "apply --yes|depth=1", "reconcile --list|depth=1"])

    def test_every_command_and_route_of_the_binary_goes_to_it_as_typed(self) -> None:
        # Every word the binary takes as a command or a route (crates/ws/src/cli.rs NATIVE,
        # OWN and ROUTES), typed after an old `ws`, reaches the binary whole: until stage 2.8a
        # the Python decided by its own list (`core.PORTED`) which went where; the notice has
        # no list and decides nothing (test_shim.py holds the same of ws.py started directly).
        rust = (REPO / "crates/ws/src/cli.rs").read_text()
        names = [name for const in ("NATIVE", "OWN", "ROUTES") for name in re.findall(
            r'"([^"]+)"', re.search(rf"pub const {const}: &\[&str\] = &\[(.*?)\];", rust, re.S).group(1))]
        self.assertGreaterEqual(len(names), 25)
        self.assertTrue({"open", "runs", "bench", "backup", "debug", "services", "resume", "check-repo", "palette"} <= set(names))
        for shell in self.shells():
            with self.subTest(shell):
                self.forget()
                p = self.run_old(shell, "\n".join(f"ws {name} --probe 'two words'; echo rc=$?" for name in names))
                # (The stand-in exits 4 for `apply`: its status comes back as it is.)
                self.assertEqual([line for line in p.stdout.splitlines() if line.startswith("rc=")],
                                 ["rc=4" if name == "apply" else "rc=0" for name in names], p.stderr)
                self.assertEqual(p.stderr, NOTICE * len(names))
                self.assertEqual(self.binary_argv(), [[[name, "--probe", "two words"], shell] for name in names])
                self.assertEqual(self.binary_calls(), [f"{name} --probe two words|depth=1" for name in names])

    def test_an_old_wrapper_sends_the_palette_the_usage_text_previews_and_health_to_the_binary(self) -> None:
        # Stage 2.3's routes (plan, section 6b), their Python deleted: a shell still running
        # ws.py reaches the active binary for each, with the words exactly as typed (none,
        # an empty one, one with spaces, a word that is a route's name), the binary's exit
        # status, the shell's name, and what the binary asks the shell to do.
        asked = [
            ("ws", []),
            ("ws rebuild python", ["rebuild", "python"]),
            ("ws 'two words' '' x", ["two words", "", "x"]),
            ("ws palette", ["palette"]),
            ("ws usage", ["usage"]),
            ("ws frobnicate health --report", ["frobnicate", "health", "--report"]),
            ("ws --help", ["--help"]),
            ("ws -h", ["-h"]),
            ("ws _preview '/a dir/p' 17", ["_preview", "/a dir/p", "17"]),
            ("ws _preview '/a dir/p' --safe 'a b'", ["_preview", "/a dir/p", "--safe", "a b"]),
            ("ws health", ["health"]),
            ("ws health --report", ["health", "--report"]),
            ("ws health --help", ["health", "--help"]),
        ]
        for shell in self.shells():
            with self.subTest(shell):
                self.forget()
                p = self.run_old(shell, "\n".join(f"{line}; echo rc=$?" for line, _ in asked))
                self.assertEqual(p.stderr, NOTICE * len(asked))
                self.assertEqual([line for line in p.stdout.splitlines() if line.startswith("rc=")], ["rc=0"] * len(asked))
                self.assertEqual(self.binary_argv(), [[argv, shell] for _, argv in asked])
                self.assertEqual(self.binary_calls(), [" ".join(argv) + "|depth=1" for _, argv in asked])
                # The exit status of what the palette ran, and the directory it handed back.
                self.forget()
                p = self.run_old(shell, "ws exit-nine; echo rc=$?; ws hand-back; echo rc=$?; pwd")
                self.assertEqual(p.stdout.splitlines(), ["the binary ran: exit-nine", "rc=9", "the binary ran: hand-back", "rc=0", str(self.target)], p.stderr)

    def test_an_old_wrapper_sends_resume_backup_services_and_debug_to_the_binary(self) -> None:
        # The binary's from 0.1.18 and 0.1.19, their Python deleted at stage 2.6c (until then
        # a shell still running ws.py ran them here): that shell reaches the active binary for
        # each, their help included, with the words exactly as typed, the binary's exit status,
        # the shell's name, and what the binary asks the shell to do.
        asked = [
            ("ws resume --help", ["resume", "--help"]),
            ("ws resume 'a project' --cd", ["resume", "a project", "--cd"]),
            ("ws resume --note '' -- -dash", ["resume", "--note", "", "--", "-dash"]),
            ("ws backup --help", ["backup", "--help"]),
            ("ws backup restore latest --target 'a dir'", ["backup", "restore", "latest", "--target", "a dir"]),
            ("ws services --help", ["services", "--help"]),
            ("ws services up -- 'two words'", ["services", "up", "--", "two words"]),
            ("ws debug --help", ["debug", "--help"]),
            ("ws debug record -- './a b' -x", ["debug", "record", "--", "./a b", "-x"]),
        ]
        for shell in self.shells():
            with self.subTest(shell):
                self.forget()
                p = self.run_old(shell, "\n".join(f"{line}; echo rc=$?" for line, _ in asked))
                self.assertEqual(p.stderr, NOTICE * len(asked))
                self.assertEqual(p.stdout.splitlines(),
                                 [line for _, argv in asked for line in ("the binary ran: " + " ".join(argv), "rc=0")])
                self.assertEqual(self.binary_argv(), [[argv, shell] for _, argv in asked])
                self.assertEqual(self.binary_calls(), [" ".join(argv) + "|depth=1" for _, argv in asked])
                # Its exit status, and the directory it hands back (`resume --cd`'s).
                self.forget()
                p = self.run_old(shell, "ws resume exit-nine; echo rc=$?; ws resume hand-back --cd; echo rc=$?; pwd")
                self.assertEqual(p.stdout.splitlines(), ["the binary ran: resume exit-nine", "rc=9",
                                                         "the binary ran: resume hand-back --cd", "rc=0", str(self.target)], p.stderr)

    def test_an_old_wrapper_sends_help_and_actions_to_the_binary(self) -> None:
        # The binary's since 0.1.13, their Python deleted: a shell still running ws.py
        # reaches the active binary, with its arguments and its exit status.
        for shell in self.shells():
            with self.subTest(shell):
                self.forget()
                p = self.run_old(shell, "ws help; echo rc=$?; ws actions --json 'two words'")
                self.assertEqual(p.stdout.splitlines(), [
                    "the binary ran: help", "rc=0",
                    "the binary ran: actions --json two words",
                ], p.stderr)
                self.assertEqual(self.binary_calls(), ["help|depth=1", "actions --json two words|depth=1"])

    def test_an_old_wrapper_sends_completion_to_the_binary(self) -> None:
        # Completion is the binary's alone since 0.1.12 was pinned and its Python deleted: a
        # shell still running ws.py reaches the active binary for it, with the words as given
        # (an empty last word and a `~` word among them), and gets its answer and its status.
        for shell in self.shells():
            with self.subTest(shell):
                self.forget()
                p = self.run_old(shell, "ws complete re; echo rc=$?; ws complete open ''; ws complete edit '~/.g'")
                self.assertEqual(p.stdout.splitlines(), [
                    "the binary ran: complete re", "rc=0",
                    "the binary ran: complete open ",
                    "the binary ran: complete edit ~/.g",
                ], p.stderr)
                self.assertEqual(self.binary_calls(), ["complete re|depth=1", "complete open |depth=1", "complete edit ~/.g|depth=1"])

    def test_an_old_wrapper_with_no_binary_says_the_command(self) -> None:
        # With no binary every command is the same: the notice, then one line naming the
        # missing pointer and the update that puts it back, 127, and nothing on stdout (a
        # completer shows nothing). Until stage 2.8a the line named the command or route
        # ("ws health is the ws program's now, ..."); the notice decides nothing by the words,
        # so it says it of every command. The commands below are those the Python once
        # answered itself, each stage's, and the routes that are not commands.
        self.pointer.unlink()
        missing = (f"ws: every command is the ws program's now, and {self.pointer} is missing: "
                   "mise -C ~ run update puts it back\n")
        typed = ("status", "reconcile --list", "complete re", "help", "actions --json", "", "rebuild python", "--help",
                 "_preview /d 1", "health", "health --report", "runs --help", "bench 'two words'", "resume --help",
                 "resume 'two words'", "backup --help", "services --help", "debug 'two words'")
        for shell in self.shells():
            with self.subTest(shell):
                p = self.run_old(shell, "\n".join(f"ws {command}; echo rc=$?" for command in typed))
                self.assertEqual(p.stdout.splitlines(), ["rc=127"] * len(typed), p.stderr)
                self.assertEqual(p.stderr, (NOTICE + missing) * len(typed))
        self.assertEqual(self.binary_calls(), [])

    def test_an_old_completion_function_still_completes(self) -> None:
        old = Path(__file__).parent / "old_wrappers"
        p = subprocess.run(["bash", "--norc", "--noprofile", "-c",
                            f"source '{old}/bash'; source '{old}/bash-completion'; COMP_WORDS=(ws re); COMP_CWORD=1; "
                            "_workstation_complete_ws; printf '%s\\n' \"${COMPREPLY[@]}\""],
                           capture_output=True, text=True, env=self.env)
        # The old completion function asks ws.py, which hands the words to the active binary:
        # what the binary prints is what is offered. (The notice goes where the function
        # sends ws.py's stderr: nowhere, so nothing is printed into the prompt.)
        self.assertEqual(p.stdout.splitlines(), ["the binary ran: complete re"], p.stderr)
        self.assertEqual(p.stderr, "")
        self.assertEqual(self.binary_calls(), ["complete re|depth=1"])
        # With no binary the old function offers nothing and prints nothing into the prompt.
        self.pointer.unlink()
        p = subprocess.run(["bash", "--norc", "--noprofile", "-c",
                            f"source '{old}/bash'; source '{old}/bash-completion'; COMP_WORDS=(ws re); COMP_CWORD=1; "
                            "_workstation_complete_ws; echo \"n=${#COMPREPLY[@]}\""],
                           capture_output=True, text=True, env=self.env)
        self.assertEqual(p.stdout.split(), ["n=0"], p.stderr)

    def test_an_old_zsh_completion_function_reaches_the_binary(self) -> None:
        if not shutil.which("zsh"):
            self.skipTest("zsh not installed")
        old = Path(__file__).parent / "old_wrappers"
        # The old _ws, with a compadd that prints what it is given and the old python-cli.
        run = (f"source '{old}/zsh'; compadd() {{ shift; print -r -- \"${{(P)1}}\" }}; "
               f"words=(ws re); CURRENT=2; source '{old}/zsh-completion'")
        p = subprocess.run(["zsh", "-f", "-c", run], capture_output=True, text=True, env=self.env)
        self.assertEqual(p.stdout.strip(), "the binary ran: complete re", p.stderr)
        self.assertEqual(p.stderr, "")
        self.assertEqual(self.binary_calls(), ["complete re|depth=1"])

    def test_a_pointer_that_comes_back_to_the_python_is_stopped(self) -> None:
        # Something at the pointer that is not the binary (an old script that runs ws.py): the
        # hand-off is counted, and it stops instead of going round for ever.
        # The stand-in has a bound of its own (it refuses its thirteenth start), so that a
        # hand-off count that stopped counting ends as a failed test and not as a chain of
        # processes with no end; and the chain is a session of this test's making, ended as
        # one if it outlives the wait.
        self.pointer.write_text(f'''#!/bin/sh
echo round >>"{self.calls}"
[ "$(wc -l <"{self.calls}")" -le 12 ] || exit 99
exec "{sys.executable}" "{REPO}/scripts/ws/ws.py" "$@"
''')
        for argv in (["status"], [], ["--help"], ["health"]):
            with self.subTest(argv=argv):
                self.forget()
                p = subprocess.Popen([sys.executable, str(REPO / "scripts/ws/ws.py"), *argv], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                     text=True, env=self.env, start_new_session=True)
                try:
                    _, err = p.communicate(timeout=120)
                except subprocess.TimeoutExpired:
                    os.killpg(p.pid, signal.SIGKILL)   # this test's own session, by its id
                    _, err = p.communicate()
                    self.fail(f"the chain did not end: {err}")
                self.assertEqual(p.returncode, 70, err)
                # One notice (the shell's command), none for the hand-offs that came back.
                self.assertEqual(err, NOTICE + "ws: refusing to hand a command over again (8 hand-offs already): this is a bug in ws\n")
                self.assertEqual(len(self.binary_calls()), 8)

    def test_an_older_binary_at_the_pointer_is_told_so_and_nothing_goes_round(self) -> None:
        # The whole chain of the plan's last row, from a shell that runs ws.py itself: ws.py
        # hands the palette to the pointer; the pointer is a binary too old to have it, which
        # forwards it to ws.py with itself as the caller and its own list; ws.py refuses.
        # One start of the pointer, 127, the update named, and nothing printed. (A real
        # forwarding release at the pointer, 0.1.18: test_shim.py, ReleasedBinaries.)
        listed = "edit,diff,status,record,update,baseline,apply,reconcile,complete,help,actions"
        self.pointer.write_text(f'''#!/bin/sh
echo "$*|depth=$WS_DISPATCH_DEPTH" >>"{self.calls}"
[ "$(wc -l <"{self.calls}")" -le 12 ] || exit 99
WS_SELF="$0" WS_NATIVE="{listed}" exec "{sys.executable}" "{REPO}/scripts/ws/ws.py" "$@"
''')
        for shell in self.shells():
            for command, argv in (("ws", ""), ("ws rebuild python", "rebuild python"), ("ws --help", "--help"), ("ws health", "health")):
                with self.subTest(shell, command=command):
                    self.forget()
                    p = self.run_old(shell, f"{command}; echo rc=$?")
                    self.assertEqual(p.stdout.splitlines(), ["rc=127"], p.stderr)
                    self.assertEqual(p.stderr, NOTICE + f"ws: this command is the ws program's now, and the one that started this "
                                     f"({self.pointer}) is too old to have it: mise -C ~ run update brings it up to date\n")
                    self.assertEqual(self.binary_calls(), [f"{argv}|depth=1"])

    def test_a_binary_that_started_the_python_gets_nothing_back(self) -> None:
        # Started by a binary (WS_SELF): an older release forwarded a command, and the notice
        # has nothing to run it with. Until stage 2.8a a command that binary listed as its own
        # (WS_NATIVE) went back to it; no release ever forwarded one it listed, and from 2.8a
        # every start by a binary is refused the same way, whatever it listed and whatever the
        # count: 127, the binary and the update named, nothing sent to it or to the pointer,
        # and no notice (the binary is stale here, not the shell).
        refused = (f"ws: this command is the ws program's now, and the one that started this ({self.pointer}) is too old "
                   "to have it: mise -C ~ run update brings it up to date\n")
        everything = "edit,diff,status,record,update,baseline,apply,reconcile,complete,help,actions,health,palette,_preview,usage"
        for listed in ("status", "edit,diff,status,record,update,baseline,apply,reconcile,complete,help,actions", everything, ""):
            for depth in (None, "1", "7"):
                started = dict(self.env, WS_SELF=str(self.pointer), WS_NATIVE=listed)
                if depth:
                    started["WS_DISPATCH_DEPTH"] = depth
                for argv in (["status", "--json"], ["baseline", "nonsense"], [], ["rebuild", "python"], ["--help"],
                             ["_preview", "/d", "1"], ["health", "--report"], ["update"], ["resume", "--json"]):
                    with self.subTest(listed=listed, depth=depth, argv=argv):
                        p = subprocess.run([sys.executable, str(REPO / "scripts/ws/ws.py"), *argv], capture_output=True, text=True,
                                           env=started, timeout=60)
                        self.assertEqual((p.returncode, p.stdout, p.stderr), (127, "", refused))
        self.assertEqual(self.binary_calls(), [])


PIN = '"github:ArrushC/workstation" = {{ version = "{version}", version_prefix = "ws-v", platforms = {{ linux-x64 = {{ asset_pattern = "ws-{{{{version}}}}-x86_64-unknown-linux-musl.tar.gz" }}, windows-x64 = {{ asset_pattern = "ws-{{{{version}}}}-x86_64-pc-windows-msvc.zip" }} }} }}'


@unittest.skipUnless(WS_BIN, "needs the ws binary (WS_BIN)")
class RealBinary(Scratch):
    """The wrappers, new and old, with the real ws binary as this host's pointer: a native
    command, one whose Python is gone, and a pointer older than the checkout it is asked
    about. (Nothing is forwarded to the Python from 0.1.19, and it has no command of its own
    from stage 2.6c; from 2.8a an old wrapper's answer is the new one's, with the notice's
    one line on stderr before it.)"""

    def setUp(self) -> None:
        super().setUp()
        (self.repo / "scripts").mkdir(parents=True, exist_ok=True)
        (self.repo / "scripts/ws").symlink_to(REPO / "scripts/ws")
        self.pointer = self.home / ".local/bin/ws"
        self.pointer.parent.mkdir(parents=True)
        self.pointer.symlink_to(WS_BIN)
        self.log = self.root / "mise.calls"
        self.fake("mise", f'''echo "$*" >>"{self.log}"
case " $* " in
  *" which python"*) echo "{sys.executable}" ;;
  *" dot status --json "*) echo '{{"files":[]}}' ;;
esac''')
        self.env = {k: v for k, v in os.environ.items() if k not in ("WS_SELF", "WS_NATIVE", "WS_FORWARD_SCRIPT")}

    def shell(self, shell: str, source: Path, body: str, **env: str) -> subprocess.CompletedProcess[str]:
        argv = [shell, "-f", "-c"] if shell == "zsh" else [shell, "--norc", "--noprofile", "-c"]
        return subprocess.run([*argv, f"source '{source}'\n{body}"], capture_output=True, text=True, env={**self.env, **env})

    def new(self, shell: str) -> Path:
        return self.write(self.root / f"new.{shell}", functions(REPO / "dotfiles" / f"{shell}rc.tera", ("ws", "wsa")))

    def old(self, shell: str) -> Path:
        return Path(__file__).parent / "old_wrappers" / shell

    def calls(self) -> list[str]:
        return self.log.read_text().splitlines() if self.log.exists() else []

    def test_new_and_old_wrappers_reach_the_binary_for_a_native_command(self) -> None:
        for shell in ("zsh", "bash") if shutil.which("zsh") else ("bash",):
            for age, source in (("new", self.new(shell)), ("old", self.old(shell))):
                with self.subTest(shell=shell, wrapper=age):
                    self.log.unlink(missing_ok=True)
                    p = self.shell(shell, source, "ws status --json; echo rc=$?")
                    self.assertEqual(p.stdout.split(), ['{"files":[]}', "rc=0"], p.stderr)
                    self.assertEqual(p.stderr, "" if age == "new" else NOTICE)
                    native = [c for c in self.calls() if "dot status --json" in c]
                    self.assertEqual(len(native), 1, self.calls())   # run once, by the binary
                    if age == "new":
                        # Nothing was asked of mise but the command itself: no interpreter.
                        self.assertEqual([c for c in self.calls() if "which" in c], [])

    def test_new_and_old_wrappers_complete_through_the_binary(self) -> None:
        for shell in ("zsh", "bash") if shutil.which("zsh") else ("bash",):
            for age, source in (("new", self.new(shell)), ("old", self.old(shell))):
                with self.subTest(shell=shell, wrapper=age):
                    p = self.shell(shell, source, "ws complete re; echo rc=$?")
                    self.assertIn("reconcile", p.stdout.split(), p.stderr)
                    self.assertIn("rc=0", p.stdout.split(), p.stderr)

    def test_new_and_old_wrappers_reach_the_binary_for_a_command_whose_python_is_gone(self) -> None:
        # A command whose Python is gone (`runs`, stage 2.5c), through the real binary and each
        # wrapper: the new one starts the binary, which answers it itself; the old one runs
        # ws.py, which hands it to the same binary. (This test was written for a command the
        # binary forwarded to the Python; from 0.1.19 there is none, and from stage 2.6c the
        # Python has no command of its own.)
        for shell in ("zsh", "bash") if shutil.which("zsh") else ("bash",):
            for age, source in (("new", self.new(shell)), ("old", self.old(shell))):
                with self.subTest(shell=shell, wrapper=age):
                    p = self.shell(shell, source, "ws runs --help | head -n 1; echo rc=$?")
                    self.assertIn("usage: ws runs", p.stdout, p.stderr)

    def test_the_palette_usage_health_and_previews_are_served_whichever_wrapper_asks(self) -> None:
        # Stage 2.3's routes (plan, section 6b), their Python deleted. Through the new
        # wrapper the binary answers each itself and starts no Python; through an old one
        # ws.py hands each to the pointer, the same binary. The answers are the same, word
        # for word, and neither way starts a Python for the route itself.
        # (That WS_OUT and WS_SHELL reach what a pick runs needs a terminal: crates/ws/tests
        # phase2.rs's palette-pick cases and palette.rs hold it.)
        trap = self.fake("python-trap", f'echo "started: $*" >>"{self.root}/python.calls"; exit 97')
        previews = self.root / "previews"
        self.write(previews / "0.txt", "the first row\n")
        self.write(previews / "a_b.txt", "the python's own file\n")
        routes = {
            "usage": "ws --help",
            "usage (short)": "ws -h",
            "health": "ws health --help",
            "palette (words)": "ws rebuild python",
            "palette (no words)": "ws",
            "_preview": f"ws _preview '{previews}' 0",
            "_preview (the python's form)": f"ws _preview '{previews}' --safe 'a b'",
            "_preview (nothing there)": f"ws _preview '{previews}' 7",
        }
        for shell in ("zsh", "bash") if shutil.which("zsh") else ("bash",):
            for route, command in routes.items():
                with self.subTest(shell=shell, route=route):
                    answers = {}
                    for age, source in (("new", self.new(shell)), ("old", self.old(shell))):
                        # The only interpreter the binary could start records being started
                        # and fails; the old wrapper finds its own, through mise, as it did.
                        env = {"WS_PYTHON": str(trap)} if age == "new" else {}
                        p = self.shell(shell, source, f"{command}; echo rc=$?", **env)
                        self.assertEqual(p.stdout.splitlines()[-1], "rc=0", p.stderr)
                        self.assertEqual(p.stderr, "" if age == "new" else NOTICE)
                        answers[age] = p.stdout
                    self.assertFalse((self.root / "python.calls").exists(), "the binary started a Python")
                    self.assertEqual(answers["new"], answers["old"])
                    self.assertGreater(len(answers["new"].splitlines()), 1)

    def test_an_unknown_first_word_is_the_palettes_search_never_a_command(self) -> None:
        # Words that begin with no command are search words for both implementations: none is
        # run, forwarded or handed on as a command (`palette`, `usage` and `_preview` are the
        # names the binary gives its routes when it tells the Python what it serves).
        for word in ("palette", "usage", "frobnicate", "Health"):
            for age, source in (("new", self.new("bash")), ("old", self.old("bash"))):
                with self.subTest(word=word, wrapper=age):
                    self.log.unlink(missing_ok=True)
                    p = self.shell("bash", source, f"ws {word} zzz-no-such-word; echo rc=$?")
                    self.assertEqual((p.stdout, p.stderr), ("rc=0\n", "" if age == "new" else NOTICE))
                    self.assertEqual([c for c in self.calls() if "tasks ls" not in c and "which" not in c], [])

    def test_a_pointer_older_than_the_checkout_refuses_and_update_still_runs(self) -> None:
        # The checkout pins a newer release than the pointer is: the pointer must not read
        # this checkout's data, says how to get the pinned one, and `ws update` (which is how)
        # still runs.
        self.config.write_text("[tools]\n" + PIN.format(version="99.0.0") + "\n\n[dotfiles]\n", encoding="utf-8")
        for age, source in (("new", self.new("bash")), ("old", self.old("bash"))):
            with self.subTest(wrapper=age):
                self.log.unlink(missing_ok=True)
                p = self.shell("bash", source, "ws reconcile --list; echo rc=$?; ws update; echo rc=$?", WS_ASSUME_RELEASE="1")
                lines = p.stdout.split()
                self.assertEqual([line for line in lines if line.startswith("rc=")], ["rc=1", "rc=0"], p.stderr)
                self.assertIn("mise -C ~ run update", p.stderr)
                self.assertIn("99.0.0", p.stderr)
                self.assertTrue(any(c.endswith("run update") for c in self.calls()), self.calls())
                self.assertFalse(any("dot status" in c for c in self.calls()), "the older pointer read the checkout")


if __name__ == "__main__":
    unittest.main()
