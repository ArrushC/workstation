"""The bridge to the ws binary: how what is left of ws's Python (ws.py, cli.py) hands every
command and route to the binary that serves it. Standard library only.

From stage 2.6c the Python has no command of its own: the helpers the commands shared
(paths, host state, running programs, the terminal) went with the last of them (`resume`,
`backup`, `services`, `debug`). What stays is the hand-over: which binary started this
program and what it lists as its own, the hand-off count, the active binary's path, waiting
for it with an interrupt left to it, its exit status, and what to say when none can serve."""

from __future__ import annotations

import datetime as _dt
import os
import signal
import subprocess
import sys
from pathlib import Path

IS_WINDOWS = os.name == "nt"
OS = "windows" if IS_WINDOWS else "linux"


# (`read_bytes`, `stamp` and `OS` had no caller before stage 2.6c either: left as they were.)
def read_bytes(path: Path) -> bytes | None:
    try:
        return path.read_bytes()
    except (FileNotFoundError, NotADirectoryError, IsADirectoryError):
        return None


def stamp() -> str:
    return _dt.datetime.now().strftime("%Y%m%d-%H%M%S")


# The ws binary that started this program, and how many hand-offs led here. Taken out of the
# environment at start-up, so an editor, a multiplexer or a shell this program starts does
# not inherit them: a ws.py run from there later was not started by that binary.
BINARY = os.environ.pop("WS_SELF", None) or None
# What that binary serves itself, as it listed it when it started this program: its
# commands, and from 0.1.14 the routes that are not commands (palette, _preview, usage).
# (Taken out of the environment whoever set it; believed only when a binary started this.)
_listed = os.environ.pop("WS_NATIVE", "")
BINARY_NATIVE = frozenset(c for c in _listed.split(",") if c) if BINARY else frozenset()
try:
    DEPTH = int(os.environ.pop("WS_DISPATCH_DEPTH", "0") or 0)
except ValueError:
    DEPTH = 0


# What the ws binary owns and this package has no copy of: commands, and the three routes
# that are not command names (cli.ROUTES). When the binary started this program it says
# which are its own itself (BINARY_NATIVE, whatever its version). This list is for the two
# other cases: a shell opened before the wrappers switched to the binary (stage 9.1) still
# runs ws.py directly, and what is here must reach the binary all the same; and a binary
# too old to have one of these, which is told so. Every name here is in cli.rs's NATIVE or
# ROUTES (scripts/lib/ws-ported.sh): a name joined this list when its Python was deleted,
# after the binary that has it was pinned and deployed (`complete`: 0.1.12; `help`,
# `actions`: 0.1.13; `health` and the routes `palette`, `_preview`, `usage`: 0.1.14;
# `open`: 0.1.16; `runs` and `bench`: 0.1.17; `backup`, `debug` and `services`: 0.1.18, and
# `resume`: 0.1.19, all four at stage 2.6c). It is now every command and every route.
# (One line: scripts/lib/ws-ported.sh and the binary's own check-repo read it as text.)
PORTED = frozenset({"edit", "diff", "status", "record", "update", "baseline", "apply", "reconcile", "complete", "help", "actions", "health", "palette", "_preview", "usage", "open", "runs", "bench", "backup", "debug", "services", "resume"})
# What puts this host's ws binary back, or brings it up to date.
UPDATE = "mise -C ~ run update-windows" if IS_WINDOWS else "mise -C ~ run update"
# One more hand-off than any real chain has (the palette, a native command, fzf's preview).
MAX_DEPTH = 8


def pointer() -> Path:
    """This host's active ws: what `ws activate` keeps at the release the checkout pins."""
    if IS_WINDOWS:
        local = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
        return Path(local) / "workstation" / "bin" / "ws.exe"
    return Path.home() / ".local" / "bin" / "ws"


def owned(cmd: str, argv: list[str], said: str) -> int:
    """Hand a route the ws binary owns (`cmd`: a name in BINARY_NATIVE or PORTED) to the
    binary that serves it, with exactly `argv`, and return its exit status. Who serves it:

    - The binary started this program and lists the route as its own (BINARY_NATIVE): it
      goes back to that binary, which does not forward what it lists.
    - The binary started this program, does not list the route, and this program no
      longer has it (PORTED): that binary is too old to have it. Sending it there would
      only bring it back here, and it is not quietly given to another binary on that
      one's behalf: it stops, with the way to a newer one.
    - No binary started this program (a shell opened before the wrappers switched still
      runs ws.py itself): what this program no longer has goes to this host's active
      binary, and with none there it fails with the way to get one.

    Every hand-over in this program goes through here: the dispatcher's (cli.main). There
    is no Python to fall back to."""
    if BINARY and cmd not in BINARY_NATIVE:
        return die(f"{said} is the ws program's now, and the one that started this ({BINARY}) is "
                   f"too old to have it: {UPDATE} brings it up to date", 127)
    return native(argv, said)


def native(argv: list[str], said: str) -> int:
    """Run what the ws binary owns there, with exactly these arguments (none, for the bare
    palette), and return its exit status: in the binary that started this program, or, when
    none did (a shell still running ws.py itself), in this host's active one. `said` names
    it to a person. The one way Python reaches anything ported; `owned` is the only
    caller. There is nothing to fall back to: the Python has no copy of it. The environment
    goes on as it is (WS_OUT and WS_SHELL with it), so what the binary hands back to the
    shell reaches the wrapper that started this program."""
    if DEPTH >= MAX_DEPTH:
        return die(f"refusing to hand a command over again ({DEPTH} hand-offs already): this is a bug in ws", 70)
    binary = BINARY
    if not binary:
        where = pointer()
        if not where.is_file():
            return die(f"{said} is the ws program's now, and {where} is missing: {UPDATE} puts it back", 127)
        binary = str(where)
    env = dict(os.environ)
    env["WS_DISPATCH_DEPTH"] = str(DEPTH + 1)
    # Ctrl-C goes to the binary as well as to this program (one terminal, one process
    # group). What it does about it is its own business (a picker closes, an apply stops
    # where it is safe to): this program only waits for it and returns its status, and
    # never ends it for having been interrupted itself. So from before the binary is
    # started until its status is in hand, an interrupt does nothing here (`_hold_interrupt`).
    held = _hold_interrupt()
    try:
        try:
            child = subprocess.Popen([binary, *argv], env=env)
        except OSError as e:
            return die(f"could not start {binary}: {e}. {UPDATE} puts it back", 127)
        while True:
            try:
                status = child.wait()
                break
            except KeyboardInterrupt:
                # Reached where the interrupt could not be held (below): the wait goes on.
                continue
    finally:
        _release_interrupt(held)
    # An exit code is passed on as it is. A binary ended by a signal has none: Python gives
    # the signal's number negated, which as an exit status would be 256 less it (254 for an
    # interrupt). It is reported as a shell reports it, and as the binary reports its own
    # children (core/process.rs): 128 plus the signal's number.
    return 128 - status if status < 0 else status


_NOT_HELD = object()


def _nothing(signum: int, frame: object) -> None:
    """An interrupt, taken and left: see `_hold_interrupt`."""


def _hold_interrupt() -> object:
    """For as long as the binary is waited for, an interrupt to this program does nothing,
    and what handled it before is returned to be put back.

    Why not simply catch KeyboardInterrupt round the wait and wait again: Python raises it
    wherever the interrupt finds the program, and that can be the instant after the system
    has handed over the binary's exit status and before `subprocess` has stored it. The
    status is then gone (the binary has been reaped), the next wait finds no child, and
    `subprocess` reports 0: a command stopped by Ctrl-C came back as a success. With the
    interrupt taken by a handler that raises nothing, the wait is never broken off (a
    system call cut short by the signal is restarted by Python itself, PEP 475).

    Nothing changes for the binary: a handler in this process is not inherited across exec
    (the binary starts with the default, or with "ignored" if this program was started
    that way, exactly as before). Where the interrupt is ignored already there is nothing
    to hold and nothing is touched. It cannot be held from a thread that is not the main
    one, or put back when what handled it was not set from Python: there the wait is
    protected as it was, by catching the exception, with the same small chance of losing a
    status at that one instant.

    What is still open, and small: an interrupt before this is called (Python starting up)
    ends this program before any binary is started, with 130; one after the status is in
    hand and the handler is back, before this program has exited, ends it (with 130, or
    by the signal itself if it lands while the message is printed: a shell says 130 either
    way) where the binary's own status would have been returned. A program that started
    this one with the system's default for the interrupt (not Python's handler: `ws.py`
    never is) used to be ended by it at once, and now waits for the binary like any other.
    A hang-up or a termination signal to
    this program alone ends it and leaves the binary running, as it always did."""
    try:
        previous = signal.getsignal(signal.SIGINT)
        if previous is None or previous is signal.SIG_IGN:
            return _NOT_HELD
        signal.signal(signal.SIGINT, _nothing)
        return previous
    except ValueError:  # not the main thread
        return _NOT_HELD


def _release_interrupt(held: object) -> None:
    """Put back what handled an interrupt before `_hold_interrupt`."""
    if held is not _NOT_HELD:
        signal.signal(signal.SIGINT, held)  # type: ignore[arg-type]


def die(msg: str, code: int = 1) -> int:
    print(f"ws: {msg}", file=sys.stderr)
    return code
