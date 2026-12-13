"""Project workspaces, as the commands that are still Python need them: discovery, a
project's description and identity, resolving a word to a project, the registry, and what
is live. `ws open` itself is the ws binary's, whole, from 0.1.16 (crates/ws/src/workspace/):
this module no longer opens, creates, attaches to or previews anything, and has no layout,
startup-command, picker or preferences-editing code. `ws resume` uses what is here to list
and to keep notes, and hands every opening to the binary (resume.py); `ws services` and
`ws debug` use `toplevel`.

Discovery is cheap: zoxide's history, two levels under the configured roots, the
workspaces opened before, and each repo's linked worktrees read from .git/worktrees (no
git process, no scan of the home). Each worktree is its own workspace: the session name
is a readable label plus a hash of the worktree's resolved path, stable across runs and
distinct for two checkouts with the same name. The binary computes the same names
(crates/ws/tests hold the two equal) and reads and writes the same registry.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from . import core

MARKERS = ("mise.toml", ".mise.toml", "package.json", "Cargo.toml", "go.mod", "pyproject.toml",
           "CMakeLists.txt", "meson.build", "Makefile")


@dataclass
class Project:
    path: Path
    main: Path | None = None   # the main worktree when this is a linked one
    branch: str = ""
    sources: set[str] = field(default_factory=set)
    score: float = 0.0

    @property
    def linked(self) -> bool:
        return self.main is not None and self.main != self.path

    @property
    def label(self) -> str:
        if self.linked and self.main is not None and self.main.name != self.path.name:
            return f"{self.main.name}-{self.path.name}"
        return self.path.name or "root"

    @property
    def session(self) -> str:
        return session_name(self.path, self.label)


def session_name(path: Path, label: str | None = None) -> str:
    """<label>-<6 hex of sha256(resolved path)>: readable, stable, and two worktrees (or
    two clones) with the same directory name never share a session."""
    real = os.path.realpath(path)
    digest = hashlib.sha256(real.encode("utf-8", "surrogateescape")).hexdigest()[:6]
    clean = re.sub(r"[^A-Za-z0-9._-]+", "-", label or Path(real).name).strip("-.") or "project"
    return f"{clean[:24]}-{digest}"


def toplevel(path: Path) -> Path | None:
    """The worktree containing `path` (the directory holding .git, a dir or a file)."""
    try:
        p = path.resolve()
    except OSError:
        return None
    for d in [p, *p.parents]:
        if (d / ".git").exists():
            return d
    return None


def _gitdir(top: Path) -> Path | None:
    g = top / ".git"
    if g.is_dir():
        return g
    try:
        line = g.read_text(encoding="utf-8").strip()
    except OSError:
        return None
    if line.startswith("gitdir:"):
        p = Path(line[7:].strip())
        return p if p.is_absolute() else (top / p).resolve()
    return None


def describe(top: Path) -> Project:
    """Branch and main worktree from the git files themselves (no git process)."""
    proj = Project(path=top)
    gd = _gitdir(top)
    if gd is None:
        return proj
    if gd.parent.name == "worktrees" and gd.parent.parent.name == ".git":
        proj.main = gd.parent.parent.parent
    try:
        head = (gd / "HEAD").read_text(encoding="utf-8").strip()
        proj.branch = head.removeprefix("ref: refs/heads/") if head.startswith("ref:") else head[:10]
    except OSError:
        pass
    return proj


def linked_worktrees(top: Path) -> list[Path]:
    wt = top / ".git" / "worktrees"
    out = []
    if wt.is_dir():
        for d in sorted(wt.iterdir()):
            try:
                p = Path((d / "gitdir").read_text(encoding="utf-8").strip()).parent
            except OSError:
                continue
            if p.is_dir():
                out.append(p)
    return out


# --- preferences and the registry -------------------------------------------------

def prefs_path() -> Path:
    return core.config_dir() / "projects.toml"


def load_prefs() -> dict[str, object]:
    try:
        with open(prefs_path(), "rb") as fh:
            return tomllib.load(fh)
    except FileNotFoundError:
        return {}
    except tomllib.TOMLDecodeError as e:
        print(f"ws: {core.tilde(prefs_path())}: {e} (ignored)", file=sys.stderr)
        return {}


def roots(prefs: dict[str, object]) -> list[Path]:
    rs = prefs.get("roots")
    if isinstance(rs, list) and rs:
        return [core.expand(str(r)) for r in rs]
    return [Path(os.environ.get("PROJECT_ROOT") or core.home() / "projects")]


def registry_path() -> Path:
    return core.state_dir() / "workspaces.json"


def load_registry() -> dict[str, dict[str, str]]:
    try:
        data = json.loads(registry_path().read_text(encoding="utf-8"))
        return dict(data.get("workspaces", {}))
    except (FileNotFoundError, ValueError):
        return {}


def remember(proj: Project) -> None:
    reg = load_registry()
    reg[proj.session] = {"path": str(proj.path), "opened": core.now_iso()}
    doc = {"version": 1, "workspaces": reg}
    core.atomic_write(registry_path(), (json.dumps(doc, indent=1) + "\n").encode())


# --- discovery ----------------------------------------------------------------------

def zoxide_dirs() -> list[tuple[float, Path]]:
    if not core.which("zoxide"):
        return []
    proc = core.run(["zoxide", "query", "--list", "--score"], timeout=5)
    out = []
    for line in proc.stdout.splitlines():
        score, _, path = line.strip().partition(" ")
        try:
            out.append((float(score), Path(path.strip())))
        except ValueError:
            continue
    return out


def _project_root(d: Path) -> Path | None:
    top = toplevel(d)
    if top is not None:
        return top
    if any((d / m).exists() for m in MARKERS):
        return d
    return None


def discover(prefs: dict[str, object] | None = None) -> list[Project]:
    prefs = load_prefs() if prefs is None else prefs
    found: dict[str, Project] = {}
    home, repo = core.home().resolve(), core.repo().resolve()

    def add(path: Path, source: str, score: float = 0.0) -> None:
        try:
            real = path.resolve()
        except OSError:
            return
        if real in (home, Path(real.anchor)) or not real.is_dir():
            return
        key = str(real)
        if key not in found:
            found[key] = describe(real)
        found[key].sources.add(source)
        found[key].score = max(found[key].score, score)

    for score, d in zoxide_dirs():
        if d.is_dir():
            top = _project_root(d)
            if top is not None:
                add(top, "zoxide", score)
    for r in roots(prefs):
        if not r.is_dir():
            continue
        for child in _children(r):
            if (child / ".git").exists():
                add(child, "root")
            else:
                for grand in _children(child):
                    if (grand / ".git").exists():
                        add(grand, "root")
    for info in load_registry().values():
        p = Path(info.get("path", ""))
        if p.is_dir():
            add(p, "opened")
    for proj in list(found.values()):
        if (proj.path / ".git").is_dir():
            for wt in linked_worktrees(proj.path):
                add(wt, "worktree")
    for proj in found.values():
        if proj.path == repo:
            proj.sources.add("workstation")
    return list(found.values())


def _children(d: Path) -> list[Path]:
    try:
        return sorted(p for p in d.iterdir() if p.is_dir() and not p.name.startswith("."))
    except OSError:
        return []


def hc_name(session: str) -> str:
    """A session name as herdr-core takes one: 1-32 of a-z 0-9 - _."""
    return re.sub(r"[^a-z0-9_-]+", "-", session.lower()).strip("-")[:32] or "project"


def mux(prefs: dict[str, object] | None = None) -> str:
    """What holds workspaces here: "hc", "zellij" or "" (none: `ws open` changes directory).
    WS_MUX, then projects.toml's `mux`, name one; one that isn't installed is "". Otherwise
    herdr-core where it is installed, else zellij."""
    if core.IS_WINDOWS:
        return ""
    have = {"hc": bool(core.which("hc")), "zellij": bool(core.which("zellij"))}
    want = os.environ.get("WS_MUX") or str((load_prefs() if prefs is None else prefs).get("mux") or "")
    if want in have:
        return want if have[want] else ""
    return "hc" if have["hc"] else "zellij" if have["zellij"] else ""


def sessions() -> dict[str, str]:
    """The live workspaces: name -> running | exited | current. zellij's sessions, or
    herdr-core's named terminals (never exited: a finished one is gone)."""
    kind = mux()
    if kind == "hc":
        proc = core.run(["hc", "ls", "--json"], timeout=5)
        try:
            terms = json.loads(proc.stdout).get("terminals", []) if proc.returncode == 0 else []
        except (ValueError, AttributeError):
            terms = []
        here = os.environ.get("HC_TERMINAL_ID", "")
        return {str(t["name"]): ("current" if here and t.get("address") == here else "running")
                for t in terms if isinstance(t, dict) and t.get("name")}
    if kind != "zellij":
        return {}
    proc = core.run(["zellij", "list-sessions", "--no-formatting"], timeout=5)
    out = {}
    for line in proc.stdout.splitlines():
        if not line.strip():
            continue
        name = line.split()[0]
        out[name] = "exited" if "EXITED" in line else ("current" if "(current)" in line else "running")
    return out


# --- resolving an argument ------------------------------------------------------------

def resolve(arg: str, projects: list[Project]) -> tuple[Project | None, list[Project]]:
    """One project for `arg`, or (None, the candidates to pick from)."""
    p = core.expand(arg) if arg.startswith("~") else Path(arg)
    if ("/" in arg or "\\" in arg or arg in (".", "..") or arg.startswith("~")) and p.is_dir():
        top = _project_root(p.resolve()) or p.resolve()
        return describe(top), []
    low = arg.lower()
    exact = [x for x in projects if low in (x.label.lower(), x.path.name.lower(), x.session.lower())]
    if len(exact) == 1:
        return exact[0], []
    if exact:
        return None, exact
    partial = [x for x in projects if low in x.label.lower() or low in str(x.path).lower()]
    if len(partial) == 1:
        return partial[0], []
    if partial:
        return None, partial
    if p.is_dir():
        top = _project_root(p.resolve()) or p.resolve()
        return describe(top), []
    if core.which("zoxide"):
        proc = core.run(["zoxide", "query", "--", arg], timeout=5)
        hit = proc.stdout.strip()
        if proc.returncode == 0 and hit and Path(hit).is_dir():
            top = _project_root(Path(hit)) or Path(hit)
            return describe(top), []
    return None, []
