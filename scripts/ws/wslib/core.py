"""Paths, host state, subprocess and terminal helpers shared by every ws command."""

from __future__ import annotations

import datetime as _dt
import os
import shlex
import shutil
import signal
import subprocess
import sys
from pathlib import Path

IS_WINDOWS = os.name == "nt"
OS = "windows" if IS_WINDOWS else "linux"

WS_DIR = Path(__file__).resolve().parent.parent  # scripts/ws
WS_PY = WS_DIR / "ws.py"


def home() -> Path:
    # $HOME on Linux (a scratch HOME in tests), %USERPROFILE% on Windows: the home
    # `mise -C` is pinned to, as every ws* command pins it.
    return Path(os.path.expanduser("~"))


def repo() -> Path:
    """This checkout (mise's global config dir)."""
    env = os.environ.get("WS_REPO")
    return Path(env) if env else WS_DIR.parent.parent


def state_dir() -> Path:
    """Host-specific state, never in the checkout: ~/.local/state/workstation (bootstrap.sh's
    marker dir) or %LOCALAPPDATA%\\workstation."""
    env = os.environ.get("WS_STATE_DIR")
    if env:
        return Path(env)
    if IS_WINDOWS:
        base = os.environ.get("LOCALAPPDATA") or str(home() / "AppData" / "Local")
        return Path(base) / "workstation"
    base = os.environ.get("XDG_STATE_HOME") or str(home() / ".local" / "state")
    return Path(base) / "workstation"


def config_dir() -> Path:
    """Per-host user settings for ws (projects.toml): ~/.config/workstation on both OSes."""
    env = os.environ.get("WS_CONFIG_DIR")
    if env:
        return Path(env)
    base = (not IS_WINDOWS and os.environ.get("XDG_CONFIG_HOME")) or str(home() / ".config")
    return Path(base) / "workstation"


def expand(target: str) -> Path:
    """mise's "~/x" spelling to a real path."""
    if target == "~":
        return home()
    if target.startswith(("~/", "~\\")):
        return home() / target[2:]
    return Path(target)


def tilde(path: Path | str) -> str:
    """A path for display, "~/..." under the home."""
    p = Path(path)
    try:
        rel = p.relative_to(home())
    except ValueError:
        return str(p)
    return "~" if str(rel) == "." else "~/" + rel.as_posix()


def which(name: str) -> str | None:
    return shutil.which(name)


def run(argv: list[str], *, cwd: Path | str | None = None, env: dict[str, str] | None = None,
        capture: bool = True, input: str | None = None, timeout: float | None = None) -> subprocess.CompletedProcess[str]:
    """Run an argv (never a shell string). Captured output is text; a missing program is
    returned as exit code 127 rather than raised."""
    full_env: dict[str, str] | None = None
    if env is not None:
        full_env = dict(os.environ)
        full_env.update(env)
    try:
        return subprocess.run(
            argv, cwd=cwd, env=full_env, input=input, timeout=timeout,
            stdout=subprocess.PIPE if capture else None,
            stderr=subprocess.PIPE if capture else None,
            text=True, encoding="utf-8", errors="replace",
        )
    except FileNotFoundError as e:
        return subprocess.CompletedProcess(argv, 127, "", str(e))
    except subprocess.TimeoutExpired as e:
        return subprocess.CompletedProcess(argv, 124, "", f"timed out after {e.timeout}s")


def mise_argv(*args: str) -> list[str]:
    # Pinned to the home like every ws* alias: mise finds its config root by walking up
    # from the cwd, and a stray .config/mise on the way would be managed instead.
    return ["mise", "-C", str(home()), *args]


def read_bytes(path: Path) -> bytes | None:
    try:
        return path.read_bytes()
    except (FileNotFoundError, NotADirectoryError, IsADirectoryError):
        return None


def atomic_write(path: Path, data: bytes, mode: int | None = None) -> None:
    """Write via a sibling temp file and a rename, so a crash never leaves half a file. The
    temp file is created with `mode`, so a private file is never readable on the way."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.ws-tmp-{os.getpid()}")
    flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC | getattr(os, "O_BINARY", 0)
    with os.fdopen(os.open(tmp, flags, 0o666 if mode is None else mode), "wb") as fh:
        fh.write(data)
    if mode is not None and not IS_WINDOWS:
        os.chmod(tmp, mode)  # noqa
    os.replace(tmp, path)


def private_dir(path: Path) -> Path:
    """`path` as a directory only its owner can enter (0700): created so, or tightened."""
    path.mkdir(mode=0o700, parents=True, exist_ok=True)
    if not IS_WINDOWS and path.stat().st_mode & 0o077:
        os.chmod(path, 0o700)
    return path


def stamp() -> str:
    return _dt.datetime.now().strftime("%Y%m%d-%H%M%S")


def now_iso() -> str:
    return _dt.datetime.now(_dt.timezone.utc).replace(microsecond=0).isoformat()


# --- terminal -------------------------------------------------------------------

def color_on(stream: object = None) -> bool:
    stream = stream or sys.stdout
    if os.environ.get("NO_COLOR"):
        return False
    if os.environ.get("WS_COLOR") == "1":
        return True
    isatty = getattr(stream, "isatty", None)
    return bool(isatty and isatty())


_CODES = {"red": "31", "green": "32", "yellow": "33", "blue": "34", "mauve": "35", "cyan": "36",
          "dim": "2", "bold": "1"}


def paint(text: str, *styles: str, on: bool | None = None) -> str:
    if on is None:
        on = color_on()
    if not on or not styles:
        return text
    codes = ";".join(_CODES[s] for s in styles)
    return f"\033[{codes}m{text}\033[0m"


def interactive() -> bool:
    return sys.stdin.isatty() and sys.stdout.isatty() and os.environ.get("WS_NONINTERACTIVE") != "1"


def shell_join(argv: list[str]) -> str:
    """An argv as the user would type it (for display, and for fzf's preview commands)."""
    if IS_WINDOWS:
        return subprocess.list2cmdline(argv)
    return shlex.join(argv)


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


def self_argv(*args: str) -> list[str]:
    """This program, as the caller started it (fzf previews call back in): the ws binary when
    it handed this command to Python (it sets WS_SELF), else this interpreter and ws.py."""
    if BINARY:
        return [BINARY, *args]
    return [sys.executable, str(WS_PY), *args]


# What the ws binary owns and this package has no copy of: commands, and the three routes
# that are not command names (cli.ROUTES). When the binary started this program it says
# which are its own itself (BINARY_NATIVE, whatever its version). This list is for the two
# other cases: a shell opened before the wrappers switched to the binary (stage 9.1) still
# runs ws.py directly, and what is here must reach the binary all the same; and a binary
# too old to have one of these, which is told so. Every name here is in cli.rs's NATIVE or
# ROUTES (scripts/lib/ws-ported.sh): a name joins this list when its Python is deleted,
# after the binary that has it is pinned and deployed (`complete`: 0.1.12; `help`,
# `actions`: 0.1.13; `health` and the routes `palette`, `_preview`, `usage`: 0.1.14;
# `open`: 0.1.16, which `ws resume` hands its openings to through `owned`).
# (One line: scripts/lib/ws-ported.sh and the binary's own check-repo read it as text.)
PORTED = frozenset({"edit", "diff", "status", "record", "update", "baseline", "apply", "reconcile", "complete", "help", "actions", "health", "palette", "_preview", "usage", "open"})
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

    Every hand-over in this program goes through here: the dispatcher's (cli.main) and
    `ws resume`'s openings of a workspace. There is no Python to fall back to."""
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


def emit(kind: str, value: str) -> bool:
    """Ask the calling shell's `ws` wrapper to do what a child process can't: `cd` (change
    the shell's directory) or `insert` (put a command on the prompt for the user to run).
    The wrapper passes a file in WS_OUT and reads it back; without one, say what to do."""
    out = os.environ.get("WS_OUT")
    if not out:
        return False
    with open(out, "a", encoding="utf-8") as fh:
        fh.write(f"{kind}\t{value}\n")
    return True


def die(msg: str, code: int = 1) -> int:
    print(f"ws: {msg}", file=sys.stderr)
    return code
