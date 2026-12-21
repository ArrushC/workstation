#!/usr/bin/env python3
"""ws.py: the notice for a shell that still runs it (phase 2, stage 2.8a).

A shell opened before the wrappers switched to the ws binary (stage 9.1) keeps the `ws`
function it loaded then, and that function runs this file on Python. Every command is the
binary's, and the Python that routed commands to it is gone. So this says, in one line on
stderr, that the shell is stale, then runs this host's ws binary (the pointer: what `ws
activate` keeps at the release the checkout pins) with the same arguments and ends with its
status. It knows no command: whatever the words, they go to the binary as they came.

- The pointer is where every current wrapper starts ws: `~/.local/bin/ws`, or on Windows
  `%LOCALAPPDATA%\\workstation\\bin\\ws.exe` (`~\\AppData\\Local` when LOCALAPPDATA is unset).
  Missing, or not a program that can be started: 127, naming the update that puts it back.
- Started by a ws binary (`WS_SELF` set): an older release forwarded a command here, and
  there is nothing here to run it. Refused with 127, naming that binary, the update and a new
  shell (for a WS_SELF left in an old shell's session); it is never sent anywhere, so nothing
  goes round. `WS_SELF` and `WS_NATIVE` are never passed
  on. `WS_DISPATCH_DEPTH` counts the hand-offs: at 8 it stops with 70 (something at the
  pointer keeps coming back here), otherwise the binary is given one more.
- POSIX: this process becomes the binary (exec), so its exit status, the signals it gets and
  how it ends are the binary's own, as if the shell had started it. The signals Python
  ignores for itself are put back to their defaults first, as subprocess does for a child.
- Windows has no exec: the binary is started and waited for, with Ctrl-C and Ctrl-Break left
  to it (they reach every process at the console; here they do nothing until the binary has
  ended), and its exit code is returned as it is.

Python 3.6 syntax and standard library only, and nothing of ours imported: whatever
python3 the old function finds can run it (scripts/check-invariants.sh, check_ws). Stage
2.8b deletes this file.
"""
import os
import signal
import subprocess
import sys
from pathlib import Path

WINDOWS = os.name == "nt"
# What puts this host's ws binary back, or brings it up to date.
UPDATE = "mise -C ~ run update-windows" if WINDOWS else "mise -C ~ run update"
# `exec $SHELL` is a POSIX shell's way to a new one; PowerShell and Nushell have none.
NOTICE = "this shell's ws is from before an update: open a new shell %sto get the current one" % (
    "" if WINDOWS else "(or exec $SHELL) ")
# One more hand-off than any real chain has.
MAX_DEPTH = 8


def say(text):
    """One line on stderr. A stderr that cannot take it changes nothing that follows."""
    try:
        sys.stderr.write("ws: %s\n" % text)
        sys.stderr.flush()
    except (AttributeError, OSError, ValueError):
        pass


def pointer():
    """This host's active ws, or None when no home can be found to look in."""
    try:
        if WINDOWS:
            local = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
            return str(Path(local) / "workstation" / "bin" / "ws.exe")
        return str(Path.home() / ".local" / "bin" / "ws")
    except (KeyError, OSError, RuntimeError):
        return None


def main(argv):
    if not WINDOWS and signal.getsignal(signal.SIGINT) is signal.default_int_handler:
        # An interrupt before the binary is running ends this process as it ends any program
        # (130 to the shell), not with a traceback. What the binary starts with is the same
        # either way: the default, or "ignored" if this process was started that way.
        signal.signal(signal.SIGINT, signal.SIG_DFL)
    started_by = os.environ.pop("WS_SELF", "")
    os.environ.pop("WS_NATIVE", None)
    try:
        depth = int(os.environ.pop("WS_DISPATCH_DEPTH", "0") or 0)
    except ValueError:
        depth = 0
    if started_by:
        # An update is the way out for an old binary; a new shell, for an old WS_SELF left in
        # this shell's session (then every command would be refused, updated or not).
        say("this command is the ws program's now, and the one that started this (%s) is too old to have it: "
            "%s brings it up to date, or open a new shell" % (started_by, UPDATE))
        return 127
    if depth >= MAX_DEPTH:
        say("refusing to hand a command over again (%d hand-offs already): this is a bug in ws" % depth)
        return 70
    if depth == 0:
        # Once for the shell's command: a hand-off that comes back here is not the shell's.
        say(NOTICE)
    where = pointer()
    if not where or not os.path.isfile(where):
        say("every command is the ws program's now, and %s is missing: %s puts it back"
            % (where or "this host's ws (no home directory to look in)", UPDATE))
        return 127
    env = dict(os.environ)
    env["WS_DISPATCH_DEPTH"] = str(depth + 1)
    if WINDOWS:
        return run_and_wait(where, argv, env)
    restored = []
    for name in ("SIGPIPE", "SIGXFZ", "SIGXFSZ"):
        if hasattr(signal, name):
            number = getattr(signal, name)
            restored.append((number, signal.signal(number, signal.SIG_DFL)))
    try:
        os.execve(where, [where] + argv, env)
    except OSError as error:
        # Still this process: Python's own dispositions back before it says anything.
        for number, previous in restored:
            signal.signal(number, previous)
        say("could not start %s: %s. %s puts it back" % (where, error, UPDATE))
        return 127


def nothing(signum, frame):
    """An interrupt, taken and left: see `run_and_wait`."""


def run_and_wait(program, argv, env):
    """Windows: start the binary, wait for it and return its exit code. From before the
    start until its status is in hand, Ctrl-C and Ctrl-Break do nothing here: the binary
    gets them too and decides what they mean, and an interrupt raised in the middle of the
    wait could lose its status (subprocess would then report 0). A handler that raises
    nothing keeps the wait whole. An interrupt already ignored is left as it is."""
    held = []
    for name in ("SIGINT", "SIGBREAK"):
        number = getattr(signal, name, None)
        if number is None:
            continue
        try:
            previous = signal.getsignal(number)
            if previous is None or previous is signal.SIG_IGN:
                continue
            signal.signal(number, nothing)
            held.append((number, previous))
        except ValueError:  # not the main thread
            pass
    try:
        try:
            child = subprocess.Popen([program] + argv, env=env)
        except OSError as error:
            say("could not start %s: %s. %s puts it back" % (program, error, UPDATE))
            return 127
        while True:
            try:
                status = child.wait()
                break
            except KeyboardInterrupt:
                continue
    finally:
        for number, previous in held:
            signal.signal(number, previous)
    # An exit code is an unsigned 32-bit number there (an NTSTATUS such as 0xC000013A for a
    # console closed by Ctrl-C); as a signed one it reaches ExitProcess unchanged.
    return status - (1 << 32) if status >= (1 << 31) else status


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except KeyboardInterrupt:
        # Windows, before the binary is started (POSIX takes the default above): 130, as a
        # shell reports an interrupted command, and no traceback.
        sys.exit(130)
