#!/usr/bin/env python3
"""ws.py: what is left of ws's Python while the ws binary (crates/ws) takes it over.

The binary is `ws`: every shell's wrapper starts it, and it forwards here only the commands
it has not ported (open, runs, bench, resume, backup, services, debug). The palette, the
previews, health, the usage text, help, actions, completion and the dotfile commands are
the binary's; run by itself (a shell opened before the wrappers switched), this program
hands those to the host's active binary (wslib/cli.py, wslib/core.py).

This file stays parseable by the oldest system python3 a host has (EL8's 3.6), so a hook
that reaches it before mise's Python is installed gets a message instead of a SyntaxError.
"""
import os
import sys

if sys.version_info < (3, 11):
    sys.stderr.write(
        "ws: needs Python 3.11 or newer (mise's python, tools.python in config.toml); "
        "this is %s. Run mise install python first.\n" % sys.version.split()[0]
    )
    if sys.argv[1:3] == ["baseline", "snapshot"]:
        sys.stderr.write("ws: no pre-apply backup: the apply goes ahead without one.\n")
    if sys.argv[1:2] == ["apply"]:
        sys.stderr.write("ws: to apply without the local-edit check: mise -C ~ bootstrap --only dotfiles --yes\n")
    # The bootstrap hooks must never stop a bootstrap: before the tools phase has
    # installed mise's Python, they skip with this message.
    sys.exit(0 if sys.argv[1:2] == ["baseline"] else 2)

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from wslib.cli import main  # noqa: E402

sys.exit(main(sys.argv[1:]))
