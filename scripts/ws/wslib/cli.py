"""What is left of the Python's command line: it names the route of an invocation, hands
what the ws binary owns to it, and runs the commands the binary still forwards here."""

from __future__ import annotations

# The subcommands, in the order completion offered them when this program answered it. The
# two tuples keep their names and shape: the ws binary's gate (`ws check-repo`, in every
# release that forwards anything) reads SUBCOMMANDS, `*COMPLETED` included, to see that this
# program knows each command it is handed. Completion, `help` and `actions` are the
# binary's (crates/ws/src/complete.rs, palette/catalog.rs); their names stay here so that
# each is a command, not the palette's search words, and core.PORTED sends it on. `health`
# is the binary's too (0.1.14), `open` (0.1.16), and `runs` and `bench` (0.1.17). No name is
# ever added or removed here while ws.py exists:
# both programs must agree on which first words are commands.
COMPLETED = ("reconcile", "open", "apply", "help", "health", "actions", "edit", "diff", "status",
             "record", "update", "runs", "services", "debug", "bench", "resume", "backup")
SUBCOMMANDS = (*COMPLETED, "baseline", "complete")


# The invocations that are not a command name, by the names the binary uses for them
# (cli.rs ROUTES; it lists them in WS_NATIVE from 0.1.14): the palette (no words, or words
# that begin with no command), fzf's preview callback ("_preview"), and `-h`/`--help`.
# None of these is ever in SUBCOMMANDS: as a first word each is the palette's search.
ROUTES = ("palette", "_preview", "usage")


def _said(cmd: str, argv: list[str]) -> str:
    """A route as a person asked for it."""
    if cmd == "palette":
        # Words that begin with no command of this program's: the palette's search, or one
        # of the binary's own commands (`ws --version`, `ws activate`).
        return f"ws {argv[0]}" if argv and argv[0].strip() else "the ws palette"
    return {"_preview": "ws _preview", "usage": "ws --help"}.get(cmd, f"ws {cmd}")


def route(argv: list[str]) -> str:
    """Which route an invocation takes (phase 2 plan, section 6b). Decided first, from the
    first word alone, and every later decision is made on the route:

        ws                         palette
        ws _preview ...            _preview
        ws -h | --help             usage
        ws <subcommand> ...        that subcommand
        ws <anything else> ...     palette (the words are its search, never a command)
    """
    if not argv:
        return "palette"
    first = argv[0]
    if first == "_preview":
        return "_preview"
    if first in ("-h", "--help"):
        return "usage"
    if first in SUBCOMMANDS:
        return first
    return "palette"


def main(argv: list[str]) -> int:
    try:
        return _main(argv)
    except KeyboardInterrupt:
        print()
        return 130
    except BrokenPipeError:
        return 0


def _main(argv: list[str]) -> int:
    from . import core

    cmd = route(argv)
    said = _said(cmd, argv)
    # What the ws binary owns (crates/ws) is handed to it: this program has no copy of any
    # of it. `core.owned` decides which binary serves it, or says that none can. The
    # arguments go on exactly as they came, the palette's search words included.
    if cmd in core.BINARY_NATIVE or cmd in core.PORTED:
        return core.owned(cmd, argv, said)
    # What is left is a command this program still has: the ones the binary forwards.
    rest = argv[1:]
    if cmd in ("services", "debug"):
        from .workflows import main as workflows

        return workflows(rest, command=cmd)
    if cmd in ("resume", "backup"):
        from importlib import import_module

        return import_module(f".{cmd}", __package__).main(rest)
    # A command name with no branch and not in PORTED: nothing serves it.
    return core.die(f"{said}: neither this program nor the ws program is set to serve it: this is a bug in ws", 70)
