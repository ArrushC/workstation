"""The run records `ws resume` reads. Writing, finding, showing and rerunning records is the
ws binary's (`ws runs`, `ws bench`, native from 0.1.17: crates/ws/src/records); what is left
here is what the Python's `resume` still reads, until it is native too (stage 2.6). A record
is `<state>/runs/<id>/record.json`, written by either program before 0.1.17 and by the binary
since."""

from __future__ import annotations

import csv
import json
import os
import platform
from pathlib import Path

from . import core

# The largest process id the system can be asked about: a pid_t on Unix, a DWORD on Windows.
MOST_PID = 0xFFFFFFFF if core.IS_WINDOWS else 0x7FFFFFFF


def root(kind: str) -> Path:
    return core.state_dir() / kind


def records(kind: str) -> list[dict]:
    result = []
    for path in sorted(root(kind).glob("*/record.json"), reverse=True):
        try:
            doc = json.loads(path.read_text(encoding="utf-8"))
            if isinstance(doc, dict) and doc.get("id") == path.parent.name:
                result.append(doc)
        except (OSError, ValueError):
            continue
    return result


def pid_of(record: dict) -> int | None:
    """The record's `pid` when the system may be asked about it: a JSON integer (never a
    boolean, text or a fraction, and nothing is converted), above zero, and a process id the
    system can represent. Anything else is None, and nothing is asked (the owner's decision
    on stage 2.5, plan section N.4: zero and negative numbers name process groups to kill)."""
    pid = record.get("pid")
    if type(pid) is not int or not 0 < pid <= MOST_PID:
        return None
    return pid


def running(record: dict) -> bool:
    """Whether the program that wrote a `running` record on this host is still there. The
    system is asked only about a valid pid (`pid_of`); a record of another host, or with no
    valid pid, is not running as far as this host can tell."""
    if record.get("status") != "running" or record.get("host") != platform.node():
        return False
    pid = pid_of(record)
    if pid is None:
        return False
    try:
        # On Windows os.kill(pid, 0) can terminate processes; query tasklist instead.
        if core.IS_WINDOWS:
            result = core.run(["tasklist", "/FI", f"PID eq {pid}", "/FO", "CSV", "/NH"], timeout=5)
            return any(len(row) > 1 and row[1] == str(pid) for row in csv.reader(result.stdout.splitlines()))
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
