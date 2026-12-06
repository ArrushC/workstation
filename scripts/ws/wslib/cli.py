"""ws's command line: `ws [words]` is the palette, the rest are subcommands."""

from __future__ import annotations

import argparse
import os
import sys
import traceback

COMPLETED = ("reconcile", "open", "apply", "help", "health", "actions", "edit", "diff", "status",
             "record", "update", "runs", "services", "debug", "bench", "resume", "backup")
SUBCOMMANDS = (*COMPLETED, "baseline", "complete")


def _reconcile_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(prog="ws reconcile", description=(
        "Review each managed dotfile that differs from the repo, and record, apply, merge, edit "
        "or skip it. Without options: an fzf picker with a diff preview."))
    p.add_argument("--list", action="store_true", help="print what differs and why, then exit")
    p.add_argument("--json", action="store_true", help="the same as JSON")
    p.add_argument("--record", nargs="+", metavar="PATH", help="copy these live files into the repo (copy entries only)")
    p.add_argument("--apply", nargs="+", metavar="PATH", help="replace these live files with the repo's version")
    p.add_argument("--merge", nargs="+", metavar="PATH", help="three-way merge these (needs a baseline)")
    p.add_argument("--yes", action="store_true", help="don't ask before each change (diffs still print)")
    p.add_argument("--backups", action="store_true", help="list the backups and how to restore each file")
    return p


def _open_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(prog="ws open", description=(
        "Open a project workspace: attach to its herdr-core shell (hc) if it is running, or start one "
        "in the project; it keeps running when you detach (ctrl+\\) or the connection drops. With zellij "
        "instead (projects.toml: mux), a session with the dev layout. Windows: change to the project."))
    p.add_argument("project", nargs="?", help="a name (as listed), a session name or a path; picks when ambiguous")
    p.add_argument("--layout", help="zellij: layout for a new session (default: projects.toml, else dev)")
    p.add_argument("--editor", help="EDITOR/VISUAL inside a new session (default: projects.toml)")
    p.add_argument("--run", metavar="TASK", help="start this mise task in a new session (hc: typed into its shell; zellij: the run pane)")
    p.add_argument("--cd", action="store_true", help="just change this shell to the project")
    p.add_argument("--tab", action="store_true", help="open it in a new WezTerm or Windows Terminal tab")
    p.add_argument("--list", action="store_true", help="list known workspaces and their session state")
    p.add_argument("--names", action="store_true", help=argparse.SUPPRESS)
    p.add_argument("--prefs", action="store_true", help="edit projects.toml (roots, editor, layout, startup)")
    p.add_argument("--preview", action="store_true", help=argparse.SUPPRESS)
    return p


def _apply_parser() -> argparse.ArgumentParser:
    return argparse.ArgumentParser(prog="ws apply", description=(
        "Apply the repo's dotfiles to this home (wsa). A file the apply would overwrite that was "
        "edited here, or that differs with no baseline to tell, is shown with its diff first, and "
        "ws asks (it refuses when it can't ask). Other options go to mise bootstrap."))


USAGE = """\
usage: ws [words...]          the palette (search starts with the words)
       ws reconcile [...]     review dotfiles that differ from the repo (ws reconcile -h)
       ws open [project]      open a project workspace (ws open -h)
       ws apply [...]         apply the repo's dotfiles, asking before a local edit is lost (wsa)
       ws health              run the health report and fix a finding
       ws help                the cheatsheet (wsh)
       ws actions [--json]    list every action and what it runs
       ws edit|diff|status|record [...]   delegate to mise dot (flags pass through)
       ws update [...]       update this host through its mise task
       ws runs [...]         record commands, browse output and rerun a previous run
       ws services [...]     project services through process-compose
       ws debug [...]        record/replay debugging through rr (Linux)
       ws bench [...]        benchmarks with Git and host metadata
       ws resume [...]       recent projects, notes, jobs and failed runs
       ws backup [...]       configured restic backups and restore checks

Use ws <command> --help for details. Legacy wse/wsd/wss/wsr/wsu/wsa/wsh still work.
"""


def main(argv: list[str]) -> int:
    try:
        return _main(argv)
    except KeyboardInterrupt:
        print()
        return 130
    except BrokenPipeError:
        return 0


def _main(argv: list[str]) -> int:
    if argv[:1] == ["_preview"]:  # fzf's preview: _preview <dir> [--safe] <id>
        from .palette import preview_file

        rest = [a for a in argv[2:] if a != "--safe"]
        return preview_file(argv[1] if len(argv) > 1 else "", rest[0] if rest else "", "--safe" in argv[2:])
    if argv[:1] in (["-h"], ["--help"]):
        sys.stdout.write(USAGE)
        return 0
    cmd = argv[0] if argv and argv[0] in SUBCOMMANDS else ""
    rest = argv[1:] if cmd else argv
    # Every dispatch in this program ends here, the palette's `ws` actions included, so this
    # is the one place a ported command is handed to the ws binary (crates/ws).
    #
    # - The binary started this program: it listed its own commands (BINARY_NATIVE), and
    #   exactly those go back to it. A command it did not list is one that binary does not
    #   have (it is older than this checkout), so it cannot be sent there; the copy below
    #   serves it, as it always has.
    # - No binary started this program: a shell opened before the wrappers switched is still
    #   running ws.py itself. Every ported command goes to this host's active binary, and
    #   with none there it fails with the way to get one. It never runs the copy below.
    from . import core

    if cmd and core.BINARY and cmd in core.BINARY_NATIVE:
        return core.native(argv)
    if cmd in core.PORTED and not core.BINARY and not core.PYTHON_COPY:
        return core.native(argv)
    if cmd == "baseline":
        return baseline(rest)
    if cmd in ("edit", "diff", "status", "record", "update"):
        from .commands import delegated

        return delegated(cmd, rest)
    if cmd in ("services", "debug"):
        from .workflows import main as workflows

        return workflows(rest, command=cmd)
    if cmd in ("runs", "bench", "resume", "backup"):
        from importlib import import_module

        return import_module(f".{cmd}", __package__).main(rest)
    if cmd == "reconcile":
        from .reconcile import main as reconcile

        return reconcile(_reconcile_parser().parse_args(rest))
    if cmd == "open":
        from .workspace import main as open_main

        return open_main(_open_parser().parse_args(rest))
    if cmd == "apply":
        from .apply import main as apply_main

        return apply_main(_apply_parser().parse_known_args(rest)[1])
    if cmd == "help":
        from .catalog import help_text, load

        sys.stdout.write(help_text(load()))
        return 0
    if cmd == "health":
        from .palette import health

        if rest:
            from . import core

            if rest == ["--help"] or rest == ["-h"]:
                print("usage: ws health [--report]\nInteractive health findings and repairs; --report runs the mise health task only.")
                return 0
            if rest != ["--report"]:
                return core.die("usage: ws health [--report]", 2)
            return core.mise("run", "health", capture=False).returncode
        return health()
    if cmd == "actions":
        from .palette import main as palette

        return palette([a for a in rest if not a.startswith("--")], list_only=True, as_json="--json" in rest)
    if cmd == "complete":
        return complete(rest)
    from .palette import main as palette

    return palette(rest)


# `ws baseline snapshot`'s exit status when a file the apply would overwrite couldn't be
# backed up. The pre-dotfiles tasks pass this one status through, and mise then stops the
# bootstrap before the dotfiles phase (and everything after it); every other outcome is 0.
STOP_APPLY = 3


def baseline(args: list[str]) -> int:
    """The bootstrap hooks: `record` after every dotfiles apply (post-dotfiles), `snapshot`
    before it (pre-dotfiles). `record` never fails a bootstrap. `snapshot` fails it (STOP_APPLY)
    only when a file the apply would overwrite couldn't be backed up; a check that couldn't run
    says so and lets the apply go ahead, since no file is then known to need a backup."""
    from . import core
    from .baseline import Store
    from .dotfiles import load, record_agreed, snapshot, wrong_kind

    what = args[0] if args else "status"
    try:
        store = Store()
        if what == "status":
            print(f"{store.index_path}: {len(store.files)} file(s) recorded"
                  + (f" ({store.problem}: read-only here)" if store.read_only else "")
                  + (f" (damaged: {store.problem})" if store.problem and not store.read_only else ""))
            return 0
        if what == "snapshot" and os.environ.get("WS_BACKED_UP") == "1":
            return 0  # wsa or ws reconcile backed up what this apply overwrites, and stops if it can't
        model = load(store, render_templates=False)
        if model.errors:
            if what == "snapshot":
                _no_snapshot(f"the check couldn't run: {model.errors[0]}")
            else:
                print(f"ws baseline: not recorded ({model.errors[0]})", file=sys.stderr)
            return 0
        if what == "record":
            n = record_agreed(model, store, "apply")
            if n:
                print(f"ws: dotfile baselines updated ({n})")
        elif what == "snapshot":
            wrong = wrong_kind(model)
            if wrong:
                # Not "the check couldn't run, go ahead": mise, forced, replaces these whole.
                print(core.paint(
                    "ws: PRE-APPLY CHECK FAILED: " + "; ".join(wrong) + ". The apply is stopped, so nothing "
                    "there is replaced without a backup. Move it aside, then run it again; to let mise "
                    "replace it without one, set WS_BACKED_UP=1 for that run.", "red", on=core.color_on(sys.stderr)),
                    file=sys.stderr)
                return STOP_APPLY
            b, failed = snapshot(model, store)
            if b.saved:
                print(f"ws: backed up {snapshot_words(b.counts())} the apply may overwrite: {b.dir}")
                print("    (ws reconcile --backups lists them with restore commands)")
            if failed:
                print(core.paint(
                    "ws: PRE-APPLY BACKUP FAILED: couldn't copy "
                    + "; ".join(f"{core.tilde(f)} ({why})" for f, why in failed)
                    + ". The apply is stopped, so they aren't overwritten without a backup. Keep them with "
                    "ws reconcile (record or merge), or fix what stopped the backup, then run it again; to "
                    "overwrite them without one, set WS_BACKED_UP=1 for that run.", "red", on=core.color_on(sys.stderr)),
                    file=sys.stderr)
                return STOP_APPLY
            if not b.saved:
                print(f"ws: pre-apply backup: nothing to back up ({len(model.items)} managed file(s) checked, "
                      "no local edit the apply could overwrite)")
        else:
            print(f"ws baseline: unknown action {what!r} (record, snapshot, status)", file=sys.stderr)
            return 2
    except Exception as e:  # noqa: BLE001 (before any file is known to need a backup)
        if what == "snapshot":
            _no_snapshot(f"{type(e).__name__}: {e}")
        else:
            print("ws baseline: failed (the bootstrap carries on):", file=sys.stderr)
        traceback.print_exc(limit=3)
    return 0


def _no_snapshot(why: str) -> None:
    """The pre-apply check didn't get as far as knowing what the apply overwrites, so nothing
    was backed up and the apply goes ahead: say so, distinct from "nothing to back up"."""
    from . import core

    print(core.paint(f"ws: no pre-apply backup: {why}. The apply goes ahead without one, so a local edit it "
                     "overwrites may not be recoverable.", "yellow", on=core.color_on(sys.stderr)), file=sys.stderr)


def snapshot_words(counts: dict[str, int]) -> str:
    """What a pre-apply snapshot kept, without calling a file a local edit when there was no
    baseline to say so: "2 local edit(s)", "4 file(s) with no baseline", or both."""
    from .baseline import LOCAL_EDIT, NO_BASELINE

    local, unknown = counts.get(LOCAL_EDIT, 0), counts.get(NO_BASELINE, 0) + counts.get("", 0)
    parts = []
    if local:
        parts.append(f"{local} local edit(s)")
    if unknown:
        parts.append(f"{unknown} file(s) that differed from the repo with no baseline to tell whether they were edits")
    return " and ".join(parts) or "0 files"


def complete(words: list[str]) -> int:
    """Candidates for the word being completed, for the zsh, bash and Nushell completers."""
    if len(words) <= 1:
        cur = words[0] if words else ""
        print("\n".join(s for s in COMPLETED if s.startswith(cur)))
        return 0
    sub, cur = words[0], words[-1]
    if sub in ("open", "resume") and not cur.startswith("-"):
        from .workspace import discover

        names = sorted({p.label for p in discover()})
        print("\n".join(n for n in names if n.startswith(cur)))
    elif sub == "open":
        print("\n".join(f for f in ["--layout", "--editor", "--run", "--cd", "--tab", "--list", "--prefs"] if f.startswith(cur)))
    elif sub == "reconcile":
        print("\n".join(f for f in ["--list", "--json", "--record", "--apply", "--merge", "--yes", "--backups"]
                        if f.startswith(cur)))
    elif sub in ("edit", "diff") and not cur.startswith("-"):
        import json
        from . import core

        result = core.mise("dot", "status", "--json")
        try:
            targets = [f["target"] for f in json.loads(result.stdout)["files"]]
            print("\n".join(t for t in targets if t.startswith(cur)))
        except (ValueError, KeyError, TypeError):
            pass
    else:
        choices = {
            "runs": ("start", "list", "search", "show", "rerun", "--help"),
            "bench": ("run", "list", "compare", "--help"),
            "backup": ("config", "init", "run", "snapshots", "ls", "restore", "check", "verify", "--help"),
            "debug": ("check", "record", "replay", "--help"),
            "services": ("up", "down", "list", "attach", "process", "graph", "--help"),
            "resume": ("--list", "--json", "--note", "--cd", "--tab", "--help"),
            "health": ("--report", "--help"),
        }
        print("\n".join(s for s in choices.get(sub, ("--help",)) if s.startswith(cur)))
    return 0

