"""The observation seam of tests/resume_reference.rs (stage 2.6b, step 0).

The ws binary starts this in place of `ws.py` (`WS_FORWARD_SCRIPT`) for the cases that need
one of the three things below; it then runs the Python's own entry point (`wslib.cli.main`)
with the arguments the binary gave, exactly as `ws.py` does. Nothing of the implementation
is replaced but these three points, each only when the world asks for it (a file at the
world's root):

- `tty`: the Python is told a person is at a terminal (`core.interactive`), which a test
  cannot otherwise give it. Everything after "is a person there?" is its own code.
- `liveness`: the Python's question "is this pid alive?" is watched, and DEFAULT-DENY: on
  Unix its `os.kill(pid, 0)`, on Windows its `tasklist /FI "PID eq <pid>"` (which the
  system's own `tasklist` would answer: CreateProcess looks in the system directory before
  PATH, so a stand-in on PATH is never reached). Every question is written to
  `fake/liveness.asked`; a pid listed `real` (a process of the test's own) is put to the
  system (signal 0 only; the system's `tasklist`); a pid listed with an answer
  (`no-such-process`, `not-permitted`, `invalid`; on Windows `no-such-process` only) gets
  that answer without the system being asked (simulated); any other pid, or another signal,
  is refused without the system being asked: `work/seam-refused` is written and the call
  raises, so the test fails. No unrelated process is ever asked about.
- `between`: once the picker (`ui.fzf`) has answered and before its answer is used, the
  steps listed are made to the world (a directory moved away, made, replaced by a file or
  by a link, closed, or its parent made unsearchable): what happens to a directory between
  the list and the pick. Each step is confined to the world, and what was done is written to
  `fake/between.done`; a mode changed is written to `work/restore` (path and old mode), which
  the test gives back as soon as `ws` has returned.

And always, when this seam is used: every hand-over of a route to the ws binary
(`core.owned`, which is how `resume` asks for `ws open`) is written to `fake/owned.asked`: the
route in brackets, then the arguments one a line (escaped), before it is made. That is what
`ws open` was asked.
"""
import errno
import os
import subprocess
import sys

WORK = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(WORK)
SCRIPTS = os.path.join(ROOT, "home", ".config", "mise", "scripts", "ws")
sys.path.insert(0, SCRIPTS)
sys.argv[0] = os.path.join(SCRIPTS, "ws.py")

from wslib import cli, core, ui  # noqa: E402


def at(*parts):
    return os.path.join(ROOT, *parts)


def inside(relative):
    """A path under the world, never outside it, by its text and with links followed."""
    path = os.path.normpath(at(*relative.split("/")))
    real_root = os.path.realpath(ROOT)
    if (os.path.commonpath([path, ROOT]) != ROOT or path == ROOT
            or os.path.commonpath([os.path.realpath(path), real_root]) != real_root):
        raise SystemExit(f"resume_seam: {relative!r} is not inside the world")
    return path


if os.path.exists(at("tty")):
    core.interactive = lambda: True

if os.path.exists(at("liveness")):
    REAL, ANSWERS = set(), {}
    with open(at("liveness"), encoding="utf-8") as listed:
        for line in listed:
            if line.strip():
                pid, answer = line.split()
                if answer == "real":
                    REAL.add(pid)
                else:
                    ANSWERS[pid] = answer

    def watched(asked, key, allowed=True):
        """How a question about `key` is answered; refused ones are written down and raise."""
        if allowed and key in REAL:
            how = "asked of the system (a process of the test's own)"
        elif allowed and key in ANSWERS:
            how = f"answered by the test, simulated: {ANSWERS[key]}"
        else:
            how = "refused by the seam: the system was not asked"
        with open(at("fake", "liveness.asked"), "a", encoding="utf-8", newline="\n") as said:
            said.write(f"{asked}: {how}\n")
        if how.startswith("refused"):
            with open(at("work", "seam-refused"), "a", encoding="utf-8", newline="\n") as refused:
                refused.write(f"{asked}\n")
            raise RuntimeError("resume_seam: a liveness question about a process that is not the test's")
        return key in REAL

    if core.IS_WINDOWS:
        SYSTEM_RUN = core.run

        def run(argv, *args, **kwargs):
            if not argv or argv[0] != "tasklist":
                return SYSTEM_RUN(argv, *args, **kwargs)
            asked = " ".join(argv)
            found = argv[2][len("PID eq "):] if len(argv) > 2 and argv[2].startswith("PID eq ") else ""
            if watched(asked, found, found.isdigit()):
                return SYSTEM_RUN(argv, *args, **kwargs)
            if ANSWERS[found] != "no-such-process":
                raise SystemExit(f"resume_seam: {ANSWERS[found]!r} cannot be given as tasklist's answer")
            return subprocess.CompletedProcess(
                argv, 0, "INFO: No tasks are running which match the specified criteria.\n", "")

        core.run = run
    else:
        SYSTEM_KILL = os.kill

        def kill(pid, sig):
            key, signal_number = str(pid), int(sig)
            if watched(f"os.kill({pid!r}, {signal_number!r})", key, signal_number == 0):
                return SYSTEM_KILL(pid, 0)
            answer = ANSWERS[key]
            if answer == "no-such-process":
                raise ProcessLookupError(errno.ESRCH, os.strerror(errno.ESRCH))
            if answer == "not-permitted":
                raise PermissionError(errno.EPERM, os.strerror(errno.EPERM))
            if answer == "invalid":
                raise OSError(errno.EINVAL, os.strerror(errno.EINVAL))
            return None

        os.kill = kill

if os.path.exists(at("between")):
    with open(at("between"), encoding="utf-8") as listed:
        STEPS = [line.rstrip("\n").split("\t") for line in listed if line.strip()]
    PICKER = ui.fzf

    def fzf(*args, **kwargs):
        pick = PICKER(*args, **kwargs)
        done = []
        for step in STEPS:
            what, path = step[0], inside(step[1])
            if what == "move-away":
                os.rename(path, inside(step[2]))
            elif what == "make-dir":
                os.makedirs(path)
            elif what == "make-file":
                with open(path, "x", encoding="utf-8") as made:
                    made.write("a file\n")
            elif what == "make-link":
                os.symlink(inside(step[2]), path, target_is_directory=True)
            elif what in ("close", "unsearchable"):
                # (A mode is changed only on what is there itself, never through a link.)
                if os.path.islink(path):
                    raise SystemExit(f"resume_seam: {step[1]!r} is a link")
                old = os.stat(path).st_mode & 0o7777
                with open(at("work", "restore"), "a", encoding="utf-8", newline="\n") as restore:
                    restore.write(f"{step[1]}\t{old:o}\n")
                os.chmod(path, 0o000 if what == "close" else 0o600)
            else:
                raise SystemExit(f"resume_seam: no step {what!r}")
            done.append("\t".join(step))
        with open(at("fake", "between.done"), "a", encoding="utf-8", newline="\n") as said:
            said.write("".join(line + "\n" for line in done))
        return pick

    ui.fzf = fzf

HAND_OVER = core.owned


def owned(cmd, argv, said):
    with open(at("fake", "owned.asked"), "a", encoding="utf-8", newline="\n") as asked:
        asked.write(f"[{cmd}]\n" + "".join(word.encode("unicode_escape").decode("ascii") + "\n" for word in argv))
    return HAND_OVER(cmd, argv, said)


core.owned = owned

sys.exit(cli.main(sys.argv[1:]))
