"""Shared fixtures: a scratch home, checkout, state, configuration and working directory per
test, a PATH closed off from the machine, and fake commands."""

from __future__ import annotations

import json
import os
import re
import shutil
import signal
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

# The system's own directories, the end of the PATH a test starts with (Scratch).
SYSTEM_PATH = ("/usr/bin", "/bin")
TESTS = Path(__file__).resolve().parent
REPO = TESTS.parent.parent
WS = REPO / "scripts" / "ws"
# PATH as the suite was started. Only `Scratch.real` looks in it, for a tool a test runs on
# purpose; every test's own PATH is closed off (Scratch).
MACHINE_PATH = os.environ.get("PATH", "")
# What a ws binary (any release) may start, or what may start one: in every test each is a
# stand-in that records its call and fails, unless the test writes its own (`fake`) or links the
# machine's on purpose (`real`). The rest of PATH is the system's own directories (sh, bash,
# zsh, coreutils, and the pager less, which only shows the text it is given: none of its
# settings, LESSOPEN above all, is inherited), where some of these may also be (git, python3):
# the stand-ins come first. glow and bat are the viewers the binary's docs look for first
# (crates/ws/src/palette/docs.rs); batpipe is what a LESSOPEN may name.
TOOLS = ("mise", "zoxide", "git", "hc", "herdr-core", "zellij", "fzf", "restic", "process-compose", "rr", "pueue",
         "hx", "nvim", "vim", "vi", "python", "python3", "py", "wpy", "pwsh", "nu", "glow", "bat", "batpipe")
# Settings of those tools, of the shells and interpreters a test starts, and of the terminal and
# session the suite is run from, that no program a test starts may inherit (worlds.rs in
# crates/ws/tests/support removes the tools' and the session's too). A pager's or viewer's
# (LESSOPEN, LESSCLOSE, LESS, PAGER, MANPAGER, BATPIPE, BAT_*, GLOW_*), a shell's startup file
# for non-interactive runs (BASH_ENV, ENV), Python's own paths (PYTHONPATH, PYTHONHOME,
# PYTHONSTARTUP) and the loader's (LD_LIBRARY_PATH, LD_PRELOAD) can each start or load a program
# of the live home's.
UNSET = ("WS_OUT", "WS_MUX", "WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH", "WS_COLOR", "WS_DEBUG_TTY",
         "_ZO_DATA_DIR", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME",
         "HC_SESSION", "HC_TERMINAL_ID", "ZELLIJ", "ZELLIJ_SESSION_NAME", "ZELLIJ_SOCKET_DIR", "ZELLIJ_CONFIG_DIR",
         "WEZTERM_PANE", "WT_SESSION", "PROJECT_ROOT", "EDITOR", "VISUAL", "LD_LIBRARY_PATH", "LD_PRELOAD",
         "FZF_DEFAULT_OPTS", "FZF_DEFAULT_OPTS_FILE", "FZF_DEFAULT_COMMAND", "WS_HEALTH_ROWS",
         "PAGER", "MANPAGER", "GIT_PAGER", "SYSTEMD_PAGER", "BATPIPE", "GLAMOUR_STYLE",
         "BASH_ENV", "ENV", "CDPATH", "PYTHONPATH", "PYTHONHOME", "PYTHONSTARTUP")
# Every name beginning with one of these too: LESS covers LESSOPEN, LESSCLOSE, LESS, LESSKEY,
# LESSHISTFILE and the rest of less's own.
UNSET_PREFIXES = ("RESTIC_", "PC_", "RR_", "_RR_", "PUEUE_", "LESS", "BAT_", "GLOW_")
# The machine's git, by its path, for a test that makes a scratch repository itself (the
# programs it tests see the stand-in).
GIT = shutil.which("git", path=MACHINE_PATH) or "git"

# How a test runs ws as a program: the binary WS_BIN names (ws-ci.yml gives it the one it has
# just built, through scripts/ws-suites.sh). Without it every test that runs ws is skipped and
# counted (lint's run): what is left of the Python, the notice (scripts/ws/ws.py, stage
# 2.8a), runs no command itself and hands each to this host's pointer, which a scratch home
# does not have. WS_PYTHON stays set for an older binary a suite may run; no ws reads it from
# 0.2.0 (test_shim.py gives 0.1.18, which forwards `resume`, one of its own).
# WS_FORWARD_SCRIPT is, from 0.2.0, only where the catalogue is (beside ws.py).
WS_BIN = os.environ.get("WS_BIN")
WS_CMD = [WS_BIN] if WS_BIN else []
if WS_BIN:
    os.environ.setdefault("WS_PYTHON", sys.executable)
    os.environ.setdefault("WS_FORWARD_SCRIPT", str(WS / "ws.py"))
needs_binary = unittest.skipUnless(WS_BIN, "needs the ws binary (WS_BIN)")


def rust_list(path: str, name: str) -> list[str]:
    """The quoted names in `const <name>: &[&str] = &[ ... ];` of a Rust source of the
    checkout (`path`, from its root), in order, comments left out: the binary's own lists."""
    found = re.search(rf"const {name}: &\[&str\] = &\[(.*?)\];", (REPO / path).read_text(encoding="utf-8"), re.S)
    assert found, f"{path}: no `const {name}`"
    return re.findall(r'"([^"]+)"', re.sub(r"//[^\n]*", "", found.group(1)))


def binary_names() -> list[str]:
    """Every word the binary takes as a command or a route (crates/ws/src/cli.rs `NATIVE`,
    `OWN` and `ROUTES`)."""
    return [word for const in ("NATIVE", "OWN", "ROUTES") for word in rust_list("crates/ws/src/cli.rs", const)]


# The signals a test may send, or whose handling it asserts, by name (some are not on every OS).
SIGNALS = tuple(getattr(signal, name) for name in ("SIGINT", "SIGQUIT", "SIGTERM", "SIGHUP", "SIGPIPE", "SIGXFSZ",
                                                   "SIGUSR1", "SIGUSR2", "SIGALRM", "SIGTSTP", "SIGTTIN", "SIGTTOU")
                if hasattr(signal, name))


def default_signals(ignored: tuple[int, ...] = ()) -> None:
    """In a child about to exec (a `preexec_fn`, or after `pty.fork`): every signal in SIGNALS
    at its default, as a person's terminal gives a program, whatever the suite was started with
    (a run started in the background, as CI's lint job is, has SIGINT ignored, and Python ignores
    SIGPIPE for itself), then `ignored` ignored, for a case that asks for it. What is ignored at
    exec stays ignored in the program; a handler does not."""
    for number in SIGNALS:
        signal.signal(number, signal.SIG_DFL)
    for number in ignored:
        signal.signal(number, signal.SIG_IGN)


class Scratch(unittest.TestCase):
    """HOME, the checkout (WS_REPO), the state and config dirs and the working directory, all
    under one temp dir, and the process's own working directory there for the test's length:
    the real home, its state and the checkout the suite is run from are never read or written,
    whatever the test starts. PATH is this test's programs (`bin`: the stand-ins for TOOLS and
    the test's own fakes) and the system's directories; none of the tools' or the session's
    settings (UNSET) is inherited, and XDG_RUNTIME_DIR is scratch."""

    def setUp(self) -> None:
        # Each step that must be undone registers its undoing as soon as it is made, so a
        # failure later in a setUp (this one or a subclass's) leaves no patch, no working
        # directory and no scratch directory to the tests after it (cleanups run last in, first
        # out, and even when setUp fails).
        self._tmp = tempfile.TemporaryDirectory(prefix="ws-test-")
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)
        self.home = self.root / "home dir"   # a space, on purpose
        self.repo = self.home / ".config" / "mise"
        self.state = self.root / "state"
        self.bin = self.root / "bin"
        self.cwd = self.root / "cwd"
        for d in (self.repo / "dotfiles", self.state, self.bin, self.cwd):
            d.mkdir(parents=True)
        (self.root / "run").mkdir(mode=0o700)
        env = {"HOME": str(self.home), "WS_REPO": str(self.repo), "WS_STATE_DIR": str(self.state),
               "WS_CONFIG_DIR": str(self.root / "cfg"), "NO_COLOR": "1", "WS_NONINTERACTIVE": "1",
               "PATH": os.pathsep.join((str(self.bin), *SYSTEM_PATH)), "WS_SHELL": "zsh",
               "XDG_RUNTIME_DIR": str(self.root / "run")}
        self._env = mock.patch.dict(os.environ, env)
        self._env.start()
        self.addCleanup(self._env.stop)
        for k in [*UNSET, *(k for k in os.environ if k.startswith(UNSET_PREFIXES))]:
            os.environ.pop(k, None)
        for tool in TOOLS:
            self.write(self.bin / tool, f'#!/bin/sh\necho "{tool} $*" >>"{self.root}/tools.calls"\nexit 1\n', 0o755)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(self.cwd)
        self.config = self.repo / "config.toml"
        self.config.write_text("[dotfiles]\n", encoding="utf-8")

    def real(self, name: str, found: str | None = None) -> Path:
        """Put the machine's `name` (or `found`) on this test's PATH in place of its stand-in,
        for a test that runs that tool on purpose (a shell under test, fzf, mise end to end).
        Never one of mise's shims, which would start the machine's mise."""
        found = found or shutil.which(name, path=MACHINE_PATH)
        assert found, f"{name} is not installed"
        target = os.path.realpath(found)
        assert os.path.basename(target) in (name, f"{name}.exe"), f"{found} is not {name} itself (a shim?): {target}"
        link = self.bin / name
        link.unlink(missing_ok=True)
        link.symlink_to(target)
        return link

    def only(self, *names: str) -> Path:
        """From here on, PATH is one new directory that holds these programs and nothing else,
        for a case that needs a program to be absent: a host may have it in the system's
        directories (fzf, glow and bat are distribution packages), and a stand-in that fails is
        a program that is there. Each name is this test's own from `bin` (a fake, a stand-in or
        one linked by `real`), else the system's; one that is nowhere fails the test."""
        links = [(name, shutil.which(name, path=os.pathsep.join((str(self.bin), *SYSTEM_PATH)))) for name in names]
        missing = [name for name, found in links if not found]
        assert not missing, f"not installed, and this case needs them: {missing}"
        closed = Path(tempfile.mkdtemp(prefix="only-", dir=self.root))
        for name, found in links:
            (closed / name).symlink_to(str(found))
        os.environ["PATH"] = str(closed)
        return closed

    # --- files -------------------------------------------------------------------

    def write(self, path: Path, text: str | bytes, mode: int | None = None) -> Path:
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(text, str):
            path.write_text(text, encoding="utf-8")
        else:
            path.write_bytes(text)
        if mode is not None:
            os.chmod(path, mode)
        return path

    def fake(self, name: str, body: str) -> Path:
        """A command on PATH: a bash script."""
        p = self.bin / name
        p.write_text("#!/usr/bin/env bash\n" + body + "\n", encoding="utf-8")
        p.chmod(p.stat().st_mode | stat.S_IXUSR)
        return p

    # --- a status document like `mise dot status --json` ---------------------------

    def entries(self, *specs: dict[str, object]) -> dict[str, object]:
        """specs: target ("~/x"), source (repo-relative), mode, state, exclude."""
        lines = ["[dotfiles]"]
        files = []
        for s in specs:
            src = self.repo / str(s["source"])
            ex = s.get("exclude")
            spec = f'source = "{s["source"]}", mode = "{s.get("mode", "copy")}"'
            if ex:
                spec += ", exclude = [" + ", ".join(f'"{e}"' for e in ex) + "]"  # type: ignore[union-attr]
            lines.append(f'"{s["target"]}" = {{ {spec} }}')
            files.append({"target": s["target"], "source": str(src), "mode": s.get("mode", "copy"),
                          "state": s.get("state", "differs"),
                          "origin": {"config": str(self.config), "config_root": str(self.home), "source": str(src)}})
        self.config.write_text("\n".join(lines) + "\n", encoding="utf-8")
        return {"files": files, "edits": [], "history": {}}

    def fake_mise(self, status: dict[str, object] | None = None, diff: str = "", log: Path | None = None) -> Path:
        """mise: `dot status --json` prints `status`, `dot diff` prints `diff`, the rest logs."""
        st = self.root / "status.json"
        st.write_text(json.dumps(status or {"files": [], "edits": []}), encoding="utf-8")
        df = self.root / "diff.txt"
        df.write_text(diff, encoding="utf-8")
        lg = log or self.root / "mise.log"
        return self.fake("mise", f"""printf '%s\\n' "$*" >>"{lg}"
case " $* " in
  *" bootstrap "*) echo "WS_BACKED_UP=${{WS_BACKED_UP:-}}" >>"{lg}.env" ;;
  *" dot status --json"*) cat "{st}" ;;
  *" dot diff "*) cat "{df}" ;;
  *" tasks ls "*) echo '[]' ;;
esac""")
