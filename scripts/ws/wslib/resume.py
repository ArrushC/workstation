"""Recent workspace context: what was opened, unfinished work, notes and failed runs, from
the workspace discovery and registry this package keeps. Opening a workspace is the ws
binary's (`ws open`, native from 0.1.16): both ways this command opens one hand it over
(`_open`), and nothing here creates, attaches to or changes directory itself."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path

from . import core, history, ui, workspace


def note_path(project: workspace.Project) -> Path:
    return core.state_dir() / "notes" / (project.session + ".txt")


def rows() -> list[dict]:
    registry = workspace.load_registry()
    live = workspace.sessions()
    runs = history.records("runs")
    projects = {str(p.path): p for p in workspace.discover()}
    for r in runs:
        path = Path(r["cwd"])
        if path.is_dir():
            top = workspace.toplevel(path) or path
            projects.setdefault(str(top), workspace.describe(top))
    result = []
    for p in projects.values():
        related = [r for r in runs if Path(r["cwd"]).is_relative_to(p.path)]
        recent = registry.get(p.session, {}).get("opened", "")
        if related:
            recent = max(recent, related[0]["started"])
        try:
            note = note_path(p).read_text(encoding="utf-8")
        except FileNotFoundError:
            note = ""
        status = core.run(["git", "-C", str(p.path), "status", "--porcelain"], timeout=3)
        failed = next((r for r in related if r.get("exit_code") not in (None, 0)), None)
        result.append({"path": str(p.path), "label": p.label, "session": live.get(p.session, ""),
                       "branch": p.branch, "dirty": bool(status.stdout.strip()), "opened": recent,
                       "note": note, "failed_run": failed["id"] if failed else "",
                       "running": [r["id"] for r in related if history.running(r)]})
    return sorted(result, key=lambda r: r["opened"], reverse=True)


def _open(words: list[str]) -> int:
    """`ws open <words>` in the ws binary, through the one hand-over there is (`core.owned`):
    the binary that started this program when it has `open`, a refusal naming the update
    when it is too old to, this host's active binary for a shell that still runs ws.py
    itself. The environment goes on as it is, so the `cd` the binary hands back reaches the
    shell function that started `ws resume`; the exit status is the binary's."""
    return core.owned("open", ["open", *words], "ws open")


def _word_for(path: Path) -> str | None:
    """The word that makes `ws open` open exactly the directory `path`, or None when there is
    none. A path names a directory's enclosing worktree, so it is that word only when the
    directory is its own (a worktree's top, or a directory in no repository). A directory
    recorded as a workspace of its own inside another worktree (an entry older than the
    repository around it, say) is reached by its session name, and only when that name
    resolves to it and to nothing else. Resolved here as the binary resolves it (the tests
    in crates/ws hold the two resolvers equal), so that what is opened is what was picked."""
    real = os.path.realpath(path)
    by_path, _ = workspace.resolve(str(path), [])
    if by_path is not None and os.path.realpath(by_path.path) == real:
        return str(path)
    name = workspace.describe(path).session
    by_name, _ = workspace.resolve(name, workspace.discover())
    if by_name is not None and os.path.realpath(by_name.path) == real:
        return name
    return None


def _open_picked(chosen: list[str], offered: list[str], flags: list[str]) -> int:
    """Open the row a person picked: one of the rows that were offered, and exactly the
    directory it names. What the picker answers is never taken for a search word or for a
    path nobody was shown: an answer that is no offered row, a directory that has gone
    since the list was made, and a directory `ws open` cannot be told exactly, are each
    said and nothing is opened."""
    if len(chosen) != 1 or chosen[0] not in offered:
        return core.die("the picker answered with something that is not one of the rows it was given; "
                        "nothing was opened")
    path = Path(chosen[0])
    if not path.is_dir():
        return core.die(f"{path} is no longer a directory; nothing was opened")
    word = _word_for(path)
    if word is None:
        return core.die(f"ws open has no word that names exactly {path} (it lies inside another worktree and "
                        "its own name does not resolve to it alone); nothing was opened")
    return _open([*flags, "--", word])


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(prog="ws resume", description="Recent projects, unfinished work, notes and failed runs.")
    p.add_argument("project", nargs="?")
    p.add_argument("--list", action="store_true")
    p.add_argument("--json", action="store_true")
    p.add_argument("--note", metavar="TEXT", help="leave a note for this directory or the named project (empty clears it)")
    p.add_argument("--cd", action="store_true")
    p.add_argument("--tab", action="store_true")
    a = p.parse_args(argv)
    if a.note is not None:
        project, _ = workspace.resolve(a.project or str(workspace.toplevel(Path.cwd()) or Path.cwd()), workspace.discover())
        if project is None:
            return core.die("project not found or ambiguous; give its path", 2)
        path = note_path(project)
        core.private_dir(path.parent)
        core.atomic_write(path, a.note.encode(), 0o600)
        workspace.remember(project)
        print(f"Note saved for {project.label}")
        return 0
    flags = [*(["--cd"] if a.cd else []), *(["--tab"] if a.tab else [])]
    if a.project:
        # The word as it was given, whole and after `--`: `ws open` resolves it (a name, a
        # session name, a path), and a word beginning with `-` is still the project.
        return _open([*flags, "--", a.project])
    items = rows()
    if a.json:
        print(json.dumps(items, indent=2))
        return 0
    lines = [f"{r['path']}\t{r['label']}  {r['branch']}{'*' if r['dirty'] else ''}  "
             f"{r['session']}  {r['opened']}  jobs={len(r['running'])}  "
             f"failed={r['failed_run'] or '-'}  {r['note'].replace(chr(10), ' ')}" for r in items]
    if not a.list and core.interactive() and core.which("fzf"):
        pick = ui.fzf(lines, prompt="resume>", header="Enter: reopen workspace; notes: ws resume <project> --note TEXT")
        if pick:
            return _open_picked(pick.ids, [r["path"] for r in items], flags)
    else:
        print("\n".join(lines) or "No recent projects. Open one with ws open <path>.")
        if core.which("pueue"):
            print("\nQueued jobs (pueue):", flush=True)
            core.run(["pueue", "status"], capture=False, timeout=5)
    return 0
