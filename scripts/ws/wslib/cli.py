"""ws's command line: `ws [words]` is the palette, the rest are subcommands."""

from __future__ import annotations

import argparse
import sys

COMPLETED = ("reconcile", "open", "apply", "help", "health", "actions", "edit", "diff", "status",
             "record", "update", "runs", "services", "debug", "bench", "resume", "backup")
SUBCOMMANDS = (*COMPLETED, "baseline", "complete")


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
    # is the one place a command the ws binary owns (crates/ws) is handed to it. This
    # program has no copy of any of them.
    #
    # - The binary started this program: it listed its own commands (BINARY_NATIVE), and
    #   those go back to it. A ported command it did not list is one that binary is too old
    #   to have; sending it there would only bring it back here, so it stops with the way
    #   to a newer one.
    # - No binary started this program: a shell opened before the wrappers switched is still
    #   running ws.py itself. Every ported command goes to this host's active binary, and
    #   with none there it fails with the way to get one.
    from . import core

    if cmd and (cmd in core.PORTED or cmd in core.BINARY_NATIVE):
        if core.BINARY and cmd not in core.BINARY_NATIVE:
            return core.die(f"ws {cmd} is the ws program's now, and the one that started this ({core.BINARY}) is "
                            f"too old to have it: {core.UPDATE} brings it up to date", 127)
        return core.native(argv)
    if cmd in ("services", "debug"):
        from .workflows import main as workflows

        return workflows(rest, command=cmd)
    if cmd in ("runs", "bench", "resume", "backup"):
        from importlib import import_module

        return import_module(f".{cmd}", __package__).main(rest)
    if cmd == "open":
        from .workspace import main as open_main

        return open_main(_open_parser().parse_args(rest))
    if cmd == "help":
        from .catalog import help_text, load

        sys.stdout.write(help_text(load()))
        return 0
    if cmd == "health":
        from .palette import health

        if rest:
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

