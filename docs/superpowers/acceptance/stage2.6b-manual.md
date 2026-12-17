# Stage 2.6b (ws 0.1.19): the owner's manual acceptance

For the owner to perform after deployment, in an ordinary terminal: WSL (bash, in a child
shell) and Windows (PowerShell 7, in a child shell). Nothing here is run by an agent. No real
herdr-core, zellij, git, zoxide, fzf or pueue is started, no workspace session is asked about,
attached to or created, and no terminal or tab is opened: every program `ws` is let start is a
stand-in that this list writes into its own scratch directory, and the projects, notes,
registry and run records are the scratch world's own. Your own `mise` is asked once, at setup
and read only, where the pinned Python is (as in 2.6a); after that no `mise` resolves. Run the
steps once, in order.

**How it is kept safe** (the 2.6a list's design, which you accepted, applied to `resume`)

- **A child shell, its environment cleaned.** WSL: `env -i` starts it with only `HOME`, `USER`,
  `LOGNAME`, `TERM`, `LANG`, `PATH=/usr/bin:/bin` and the list's own `WSM_*` values. Windows:
  setup removes from the child `pwsh` every `RESTIC_*`, `MISE_*`, `PC_*`, `RR_*`, `_RR_*`,
  `PUEUE_*`, `HC_*`, `HERDR*`, `ZELLIJ*`, `_ZO_*`, `FZF_*`, `GIT_*`, `WEZTERM_*` and `WS_*`
  variable and `WT_SESSION`, `PROJECT_ROOT`, `VISUAL` and `EDITOR`. No value is ever shown.
  Leaving the child shell (`exit`, or closing it) restores everything; nothing persistent is set.
- **The released binary, identified before it runs.** Setup compares the active `ws`'s SHA-256
  with the released 0.1.19's (WSL `3156a18b…`, Windows `3cdf4d0f…`) before starting it at all,
  then asks its version. It is always started by its absolute path.
- **Production first, read only, by `ws`'s own rules** (`core/paths.rs`), as in 2.6a: the state
  and configuration directories are worked out before anything changes and fingerprinted
  whole; links and reparse points are recorded and never followed; "unchanged" is said only
  when both fingerprints were collected and are equal.
- **Fail-closed setup in a directory of its own** (`bin`, `state`, `cfg`, `work`, `home`, `tmp`):
  every write, directory and change of directory is checked, and any failure stops setup with
  nothing exported. The identities of the directories it makes, and the identity and SHA-256
  of every stand-in, the helper and `ws`, are recorded.
- **One guard before every step.** `wsm_ready` (Windows: `wsm-ready`) answers exactly one yes or
  no. It is yes only when the scratch directories, the stand-ins, the helper and `ws` are still
  the ones setup recorded; the working directory is the scratch `work`; every override is in
  place; `git`, `zoxide`, `fzf` and `workload` resolve to the stand-ins and `hc`, `herdr-core`,
  `zellij`, `pueue` and `mise` to nothing (on Windows also: nothing of those nine names where
  Windows looks before `PATH`); and no inherited setting is in the environment.
- **Stand-ins that start nothing, and fixed texts.** git answers only `-C DIR status
  --porcelain`, zoxide only `query --list --score`; the workload records itself and ends by
  itself after 15 seconds. They start no program (on WSL, only coreutils by absolute path). Each
  stand-in and the helper is a fixed text written by setup (a quoted heredoc, a single-quoted
  here-string): no value is put into anything that runs; paths reach them as arguments and data
  files.
- **The picker is a stand-in, as in 2.6a.** The accepted 2.6a list started no real fzf (nor any
  real tool besides `ws`), so this one does the same: the stand-in reads the rows `ws` gives it
  and answers one row, or nothing with 130 as Esc does, as `work/fzf-mode` says. It has no
  terminal and reads no keys; you press no key in any picker.
- **Bounded workloads, never signalled.** Only step 10 starts any: `ws runs start` running the
  workload, and the workload alone. The first ends by itself after 15 seconds; the workload
  alone ends when step 11 writes its stop file (WSL) or after 15 seconds (Windows), and in any
  case by itself. Nothing in this list signals or stops a process. A record naming a workload's
  pid is asked about only while that workload cannot have been reaped (WSL: bash still lists it
  as running; Windows: its handle is held), and a workload that ended too early is reported as
  `NOT VERIFIED`, never as passing.
- **Cleanup of what this list made, and of what `ws` is expected to write, nothing else.** It
  works from setup's record, every line checked (a confined relative path, a known kind, no
  conflicting duplicates; a malformed record removes nothing). A recorded file, link or
  junction is removed only while it is still the very one recorded (its identity, and a file's
  content); every directory above it must be one the list made, still as it was, or `ws`'s own
  `notes` (never a link). Of what `ws` writes, only its expected outputs are removed, by name: the
  registry, a note for one of the world's projects, a recorded run's `record.json` and
  `output.log`. Anything else (an unrelated file, a replacement, a link) is kept and named;
  nothing is removed recursively; when anything is kept, the list's record and helper are kept
  too, and "removed everything" is said only when nothing was kept. Cleanup works from the
  directory you started from, and refuses if that is a system directory.

**Covered here:** `--list` and `--json` in a scratch world; the order by activity; a note
written and read back; a damaged registry refused; a linked state directory used and a linked
note refused; the picker's row opened exactly, a cancelled picker, a replaced directory
refused, and the `--cd` hand-back; a supervisor verified while a bounded run lasts, then its
status; older records `unverified` and `unknown`; the records kept; production unchanged. The
rest (every message and argument, the times' edge cases, Windows' path boundary, races) is held
by `resume_reference.rs` and `identity_reference.rs`.

Legend: **(F)** writes files in the scratch directory, **(P)** starts processes (`ws` and the
stand-ins), **(W)** starts the bounded workloads. A step without one only reads.

## WSL

### 0. A child shell, and its helpers

In your usual terminal (the production directories are worked out here, by `ws`'s rules, from
your shell's environment, and passed in with the place you start from):

```sh
env -i HOME="$HOME" USER="$USER" LOGNAME="${LOGNAME:-$USER}" TERM="${TERM:-xterm-256color}" LANG=C.UTF-8 PATH=/usr/bin:/bin \
  WSM_START_DIR="$PWD" \
  WSM_PROD_STATE="${WS_STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/workstation}" \
  WSM_PROD_CFG="${WS_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/workstation}" \
  bash --noprofile --norc
```

In that child shell, paste this block (it defines helpers and sets nothing up yet):

```bash
unset HISTFILE                         # this child shell keeps no history file
WSM_OK=0; WSM=; WSM_IDS=; WSM_FILES=; WSM_PY=; WSM_PY_SHA=; WSB=; WSB_SHA=; WSM_RUN_PID=; WSM_BARE_PID=; WSM_RUN_ID=
WSM_RELEASED=3156a18be29a6555cea59d76819e7a477987c6f78dad245ee21475a10ee4922b   # ws 0.1.19 for Linux, as released
wsm_abs() {     # a path as ws takes it: a relative one is under the place this list was started from
  case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s/%s\n' "$WSM_START_DIR" "$1" ;; esac
}
wsm_h() { "$WSM_PY" -I "$WSM/work/wsm.py" "$@"; }   # the list's helper, run by the pinned Python by its path
wsm_ids() { wsm_h ids "$WSM" "$WSM/bin" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp"; }
wsm_fileids() { wsm_h files "$WSM/bin/git" "$WSM/bin/zoxide" "$WSM/bin/fzf" "$WSM/bin/workload" "$WSB"; }
wsm_ready() {   # every step starts with it: its status is the answer; the diagnostic goes to stderr
  local ids files here work t ok=0
  hash -r
  if [ "${WSM_OK-}" = 1 ] && [ -n "${WSM-}" ] && [ -n "${WSM_IDS-}" ] && [ -n "${WSM_FILES-}" ] &&
    [ "$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64)" = "$WSM_PY_SHA" ] &&
    ids=$(wsm_ids) && [ "$ids" = "$WSM_IDS" ] && files=$(wsm_fileids) && [ "$files" = "$WSM_FILES" ] &&
    here=$(wsm_h ids .) && work=$(wsm_h ids "$WSM/work") && [ "$here" = "$work" ] && [ "$(pwd -P)" = "$WSM/work" ] &&
    [ "$HOME" = "$WSM/home" ] && [ "${WS_STATE_DIR-}" = "$WSM/state" ] && [ "${WS_CONFIG_DIR-}" = "$WSM/cfg" ] &&
    [ "${TMPDIR-}" = "$WSM/tmp" ] && [ "$PATH" = "$WSM/bin:/usr/bin:/bin" ] && wsm_h leaks >&2; then
    ok=1
    for t in git zoxide fzf workload; do [ "$(command -v "$t")" = "$WSM/bin/$t" ] || ok=0; done
    for t in hc herdr-core zellij pueue mise; do [ -z "$(command -v "$t")" ] || ok=0; done
  fi
  [ "$ok" = 1 ] && return 0
  echo "STOP: the scratch setup is not in place; exit this shell" >&2; return 1
}
wsm_calls() {   # what the stand-ins were given since last asked, then forget it (F)
  if [ ! -e "$WSM/work/calls" ]; then echo "(no calls)"; return 0; fi
  [ -f "$WSM/work/calls" ] && [ ! -L "$WSM/work/calls" ] && /usr/bin/cat -- "$WSM/work/calls" && : >"$WSM/work/calls" ||
    { echo "NOT READ: $WSM/work/calls"; return 1; }
}
wsm_alive() {   # a job this shell started is still running (bash's own job table; no signal, no /proc):
  local p         # while it is listed, bash has not reaped it, so its number is still that process's
  for p in $(jobs -rp); do [ "$p" = "$1" ] && return 0; done
  return 1
}
wsm_setup() {
  local v
  [ -z "${WSM-}" ] || { echo "STOP: setup has already run in this shell; exit it and start again"; return 1; }
  WSM_OK=0
  case "${WSM_START_DIR-}" in /*) ;; *) echo "STOP: start this child shell with the command in step 0"; return 1 ;; esac
  [ -n "${WSM_PROD_STATE-}" ] && [ -n "${WSM_PROD_CFG-}" ] || { echo "STOP: start this child shell with the command in step 0"; return 1; }
  WSM_PROD_STATE=$(wsm_abs "$WSM_PROD_STATE"); WSM_PROD_CFG=$(wsm_abs "$WSM_PROD_CFG")
  echo "started from: $WSM_START_DIR"
  echo "production state: $WSM_PROD_STATE"; echo "production configuration: $WSM_PROD_CFG"
  WSB=$(/usr/bin/readlink -f -- "$HOME/.local/bin/ws") && [ -f "$WSB" ] && [ ! -L "$WSB" ] || { WSB=; echo "STOP: the active ws cannot be resolved"; return 1; }
  WSB_SHA=$(/usr/bin/sha256sum <"$WSB" | /usr/bin/cut -c1-64) && [ "$WSB_SHA" = "$WSM_RELEASED" ] ||
    { echo "STOP: $WSB is not the released ws 0.1.19 (SHA-256 ${WSB_SHA:-not read}); nothing was started"; return 1; }
  v=$("$WSB" --version </dev/null) && case "$v" in "ws 0.1.19 "*) ;; *) false ;; esac ||
    { echo "STOP: $WSB does not answer as 0.1.19: $v"; return 1; }
  echo "binary: $v, SHA-256 $WSB_SHA, the released one ($WSB)"
  WSM_PY=$("$HOME/.local/bin/mise" -C "$HOME" which python </dev/null) && WSM_PY=$(/usr/bin/readlink -f -- "$WSM_PY") && [ -f "$WSM_PY" ] &&
    "$WSM_PY" -I -c 'import sys; assert sys.version_info >= (3, 12)' || { echo "STOP: the pinned Python is not usable: $WSM_PY"; return 1; }
  WSM=$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/ws-manual-0119.XXXXXX") && [ -n "$WSM" ] || { WSM=; echo "STOP: mktemp failed"; return 1; }
  if [ -L "$WSM" ] || [ ! -d "$WSM" ] || [ ! -O "$WSM" ] || [ -n "$(ls -A -- "$WSM")" ] ||
    [ "$(cd -- "$WSM" && pwd -P)" != "$WSM" ]; then echo "STOP: $WSM is not a new, empty directory of yours"; return 1; fi
  /usr/bin/mkdir -- "$WSM/bin" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp" ||
    { echo "STOP: could not make the scratch directory's parts"; return 1; }                                    # (F)
  cat >"$WSM/work/wsm.py" <<'PY' || { echo "STOP: could not write the helper"; return 1; }                     # (F)
"""The stage 2.6b acceptance list's helper (written into its scratch directory by setup, run by
the pinned Python by its path). It starts no program but coreutils `stat` (Linux, for a birth
time), signals no process, and never prints an environment variable's value. It writes only
inside the scratch directory: `made` (the list's record of what it made), `world`, `legacy`,
`putback`, and `clean` (which removes only what the list made and what ws wrote there).

  ids PATH...                identities of plain directories (not a link or reparse point), or exit 1
  files PATH...              identity, size and SHA-256 of plain files (not a link or reparse point), or exit 1
  fp DIR                     a fingerprint of a whole directory: "absent: DIR" only when it is not there,
                             "NOT COLLECTED: ..." and exit 1 for anything that could not be read
  leaks                      the names of inherited settings (never their values); exit 1 if any
  count DIR                  what DIR holds, by name; exit 1 if it cannot be listed
  only DIR                   the name of the one entry DIR holds; exit 1 unless it holds exactly one
  made ROOT REL...           record that the list made these (plain directories, plain files, links);
                             each REL a confined relative path under the scratch directory's parts
  world ROOT                 make the scratch world: four projects, their stand-in git answers,
                             zoxide's answer, projects.toml, three finished run records
  rows FILE [LABEL...]       the rows `ws resume --json` wrote to FILE; with labels, their order checked
  jobs FILE LABEL RUN UNV    one row's running and unverified ids checked ('-' for none)
  runid FILE                 the id `ws runs start` printed into FILE (waits up to 10 s)
  legacy ROOT RUNID PID      two running records from before identities, with RUNID's host and
                             directory: one naming PID, one naming a number no process can have
  supervisor ROOT RUNID PID [START]   RUNID's supervisor is the process PID (Windows: created at START)
  statuses FILE ID=WORD...   the statuses `ws runs list` wrote to FILE, for these ids
  handback FILE DIR          what ws asked the shell in FILE: exactly one cd to DIR ('-': nothing)
  unchanged ROOT             the run records the list wrote, still as they were written
  putback ROOT REL           the directory the stand-in picker set aside put back in its place
  clean ROOT                 remove what the list made (each recorded entry only while it is still the
                             one recorded) and the outputs ws is expected to write, by their names;
                             anything else is kept and named, and so are the record and this helper
                             whenever anything is kept
"""
import datetime
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import time

REPARSE = 0x400
WINDOWS = os.name == "nt"
KNOWN_FILES = [  # outputs the steps write under fixed names, not recorded: removed by `clean` when plain files
    "work/calls", "work/zoxide-answer", "work/fzf-mode", "work/handback", "work/out.json", "work/out.txt",
    "work/run.out", "work/run.err", "work/note-target.txt", "work/stop", "cfg/projects.toml",
]
LAST = ["work/made", "work/wsm.py"]  # the record, then this helper (kept whenever anything else is kept)
WS_WRITES = ["state", "work/lstate-target"]  # where ws itself is expected to write (recorded directories)
NOTE_NAME = re.compile(r"^(alpha|beta|gamma|delta)-[0-9a-f]{6}\.txt$")  # a note ws writes for a world's project
RUN_FILES = ("record.json", "output.log")  # what ws writes in a run's directory
PARTS = ["bin", "state", "cfg", "work", "home", "tmp"]
REL_PART = re.compile(r"^[A-Za-z0-9._-]+$")
SETTINGS = re.compile(r"^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_|HC_|HERDR|ZELLIJ|_ZO_|FZF_|GIT_|WEZTERM_)", re.I)
NAMED = {"WT_SESSION", "PROJECT_ROOT", "VISUAL", "EDITOR"}
ALLOWED_WS = {"WS_STATE_DIR", "WS_CONFIG_DIR"}
MEMBERS = ["path", "label", "session", "branch", "dirty", "opened", "note", "failed_run", "running", "unverified"]
LIVE_ID, NO_PID_ID = "20261201-000000-000000-0000000000d1", "20261201-000000-000000-0000000000d2"
NO_PID = 4294967296  # beyond any process id on Linux and on Windows: ws asks the system nothing about it
PROJECTS = [  # (directory, what the stand-in git says of it): the roots' three, and zoxide's one
    ("work/projects/alpha", None), ("work/projects/beta", "dirty"), ("work/projects/gamma", "fails"),
    ("work/zox/delta", None),
]
ORDER_RECORDS = [  # (id, project, started, exit code): the times resume orders the rows by
    ("20260301-090000-000000-0000000000a1", "work/projects/alpha", "2026-03-01T09:00:00+00:00", 0),
    ("20260301-090000-000000-0000000000b1", "work/projects/beta", "2026-03-01T10:00:00+01:00", 0),
    ("20260301-093000-000000-0000000000c1", "work/projects/gamma", "2026-03-01T09:30:00+00:00", 3),
]


def show(path):  # a path as text: unprintable characters escaped, nothing else changed
    return "'" + "".join(c if c.isprintable() else c.encode("unicode_escape", "backslashreplace").decode("ascii")
                         for c in str(path)) + "'"


def at(root, rel):
    return os.path.join(root, *rel.split("/")) if rel != "." else root


def kind(st):
    if stat.S_ISLNK(st.st_mode) or getattr(st, "st_file_attributes", 0) & REPARSE:
        return "link"
    if stat.S_ISDIR(st.st_mode):
        return "dir"
    if stat.S_ISREG(st.st_mode):
        return "file"
    return "other"


def ident(path, st):
    birth = getattr(st, "st_birthtime_ns", None)
    if birth is None:  # Linux: Python does not say; coreutils does (statx), to the nanosecond: an inode
        # number freed and given again within the same second is then not taken for the same file
        out = subprocess.run(["/usr/bin/stat", "-c", "%.9W", "--", path], capture_output=True, text=True)
        birth = out.stdout.strip() if out.returncode == 0 else "?"
    return f"{st.st_dev}:{st.st_ino}:{birth}"


def sha256_of(path, st):
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    fd = os.open(path, flags)
    try:
        now = os.fstat(fd)
        if (now.st_dev, now.st_ino) != (st.st_dev, st.st_ino):
            raise OSError(f"{path} changed while it was read")
        h = hashlib.sha256()
        while block := os.read(fd, 1 << 20):
            h.update(block)
        return h.hexdigest()
    finally:
        os.close(fd)


def ids(paths):
    out = []
    for p in paths:
        try:
            st = os.lstat(p)
        except OSError:
            return 1
        if kind(st) != "dir":
            return 1
        out.append(ident(p, st))
    print(" ".join(out))
    return 0


def files(paths):
    out = []
    for p in paths:
        try:
            st = os.lstat(p)
            if kind(st) != "file":
                return 1
            out.append(f"{ident(p, st)}:{st.st_size}:{sha256_of(p, st)}")
        except OSError:
            return 1
    print(" ".join(out))
    return 0


def fp(store):
    if not os.path.isabs(store):
        print(f"NOT COLLECTED: not an absolute path: {show(store)}")
        return 1
    try:
        top = os.lstat(store)
    except FileNotFoundError:
        print(f"absent: {store}")
        return 0
    except OSError as error:
        print(f"NOT COLLECTED: {show(store)} could not be looked at ({error.strerror})")
        return 1
    if kind(top) != "dir":
        print(f"NOT COLLECTED: not a plain directory: {show(store)}")
        return 1
    rows = []

    def walk(rel):
        full = os.path.join(store, rel) if rel else store
        st = os.lstat(full)
        k = kind(st)
        attrs = getattr(st, "st_file_attributes", 0)
        if k == "dir":
            rows.append(("dir", rel, oct(stat.S_IMODE(st.st_mode)), attrs))
            for name in sorted(os.listdir(full)):
                walk(os.path.join(rel, name))
        elif k == "file":
            rows.append(("file", rel, oct(stat.S_IMODE(st.st_mode)), attrs, sha256_of(full, st)))
        elif k == "link":  # recorded, never followed
            try:
                target = os.readlink(full)
            except OSError:
                target = "(a reparse point whose target is not given)"
            rows.append(("link", rel, target, attrs))
        else:
            rows.append(("other", rel, oct(st.st_mode)))

    try:
        walk("")
    except OSError as error:
        print(f"NOT COLLECTED: {show(error.filename)} could not be read ({error.strerror})")
        return 1
    n = {k: sum(1 for row in rows if row[0] == k) for k in ("file", "dir", "link", "other")}
    digest = hashlib.sha256(repr(rows).encode("utf-8", "surrogateescape")).hexdigest()[:24]
    print(f"{digest} ({n['file']} files, {n['dir']} directories, {n['link']} links or reparse points "
          f"recorded and not followed, {n['other']} other) in {store}")
    return 0


def leaks():
    names = sorted(n for n in os.environ if SETTINGS.match(n) or n.upper() in NAMED
                   or (n.upper().startswith("WS_") and n.upper() not in ALLOWED_WS))
    if names:
        print("inherited settings in the environment (names only): " + ", ".join(names))
        return 1
    return 0


def count(path):
    try:
        names = sorted(os.listdir(path))
    except OSError as error:
        print(f"NOT LISTED: {show(path)} ({error.strerror})")
        return 1
    print(f"{path} holds {len(names)}" + (f": {', '.join(map(show, names))}" if names else ""))
    return 0


def only(path):
    try:
        names = os.listdir(path)
    except OSError as error:
        print(f"NOT LISTED: {show(path)} ({error.strerror})", file=sys.stderr)
        return 1
    if len(names) != 1:
        print(f"{show(path)} holds {len(names)} entries, not one", file=sys.stderr)
        return 1
    print(names[0])
    return 0


def confined(rel):  # "." or a relative path under one of the scratch directory's parts: no "..", no oddity
    if rel == ".":
        return True
    parts = rel.split("/")
    return parts[0] in PARTS and all(REL_PART.match(p) and p not in (".", "..") for p in parts)


def record_of(root):  # the list's record, every line checked; ValueError for anything malformed
    record = {}
    with open(at(root, "work/made"), encoding="utf-8") as fh:  # (Windows writes it with \r\n)
        for n, line in enumerate(fh, 1):
            parts = line.rstrip("\n").split("\t")
            if (len(parts) != 4 or not confined(parts[0]) or parts[1] not in ("dir", "file", "link")
                    or not re.fullmatch(r"\d+:\d+:[^\s:]+", parts[2])
                    or not (parts[3] == "-" or re.fullmatch(r"[0-9a-f]{64}", parts[3]))
                    or (parts[1] == "file") != (parts[3] != "-")):
                raise ValueError(f"line {n} of the record is malformed: {show(line.rstrip(chr(10)))}")
            if parts[0] in record and record[parts[0]] != parts[1:]:
                raise ValueError(f"the record names {show(parts[0])} twice, differently")
            record[parts[0]] = parts[1:]
    return record


def made(root, rels):
    lines = []
    for rel in rels:
        if not confined(rel):
            print(f"STOP: {show(rel)} is not a path under the scratch directory's parts")
            return 1
        p = at(root, rel)
        try:
            st = os.lstat(p)
            k = kind(st)
            if k not in ("dir", "file", "link"):
                print(f"STOP: {show(p)} is not a plain directory, a plain file or a link")
                return 1
            lines.append(f"{rel}\t{k}\t{ident(p, st)}\t{sha256_of(p, st) if k == 'file' else '-'}\n")
        except OSError as error:
            print(f"STOP: {show(p)} could not be recorded ({error.strerror})")
            return 1
    with open(at(root, "work/made"), "a", encoding="utf-8") as fh:
        fh.writelines(lines)
    return 0


def write_new(path, text):  # a new file: never one that is there
    with open(path, "x", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def world(root):
    real = os.path.realpath(root)
    dirs = ["work/projects", "work/zox", "state/runs"]
    for project, _ in PROJECTS:
        dirs += [project, project + "/.git"]
    for rid, _, _, _ in ORDER_RECORDS:
        dirs.append("state/runs/" + rid)
    written = []
    try:
        for rel in dirs:
            os.mkdir(at(root, rel))
        for project, status in PROJECTS:
            write_new(at(root, project + "/.git/HEAD"), "ref: refs/heads/main\n")
            written.append(project + "/.git/HEAD")
            if status:
                write_new(at(root, project + "/.git/wsm-status"), status + "\n")
                written.append(project + "/.git/wsm-status")
        write_new(at(root, "cfg/projects.toml"), "roots = [" + json.dumps(at(real, "work/projects")) + "]\n")
        write_new(at(root, "work/zoxide-answer"), "12.5 " + at(real, "work/zox/delta") + "\n")
        write_new(at(root, "work/calls"), "")
        for rid, project, started, code in ORDER_RECORDS:
            record = {"id": rid, "cwd": at(real, project), "host": "wsm-world", "argv": ["make", "test"],
                      "label": "wsm-order", "pid": 4242, "status": "finished", "started": started,
                      "exit_code": code, "duration": 1.0}
            write_new(at(root, f"state/runs/{rid}/record.json"), json.dumps(record, indent=2) + "\n")
            written.append(f"state/runs/{rid}/record.json")
    except OSError as error:
        print(f"STOP: the world could not be made ({error.strerror}: {show(error.filename)})")
        return 1
    if made(root, dirs + written) != 0:
        return 1
    print("world: alpha, beta (git: changes), gamma (git: fails) under work/projects; delta known to the "
          "stand-in zoxide only; projects.toml; three finished run records")
    return 0


def rows(path, labels):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            data = json.load(fh)
    except (OSError, ValueError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    ok = isinstance(data, list) and all(isinstance(r, dict) and list(r) == MEMBERS for r in data)
    print(f"{len(data)} rows, " + ("each with the members of 0.1.19 in order (path, label, session, branch, dirty, "
                                   "opened, note, failed_run, running, unverified)" if ok else "NOT the members of 0.1.19"))
    if not ok:
        return 1
    for r in data:
        print("  " + r["label"] + "".join(f"  {k}={json.dumps(r[k])}" for k in MEMBERS[2:]))
    if labels:
        got = [r["label"] for r in data]
        verdict = "as expected" if got == labels else "NOT as expected: " + ", ".join(labels)
        print(f"order: {', '.join(got)}: {verdict}")
        return 0 if got == labels else 1
    return 0


def jobs(path, label, running, unverified):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            data = [r for r in json.load(fh) if isinstance(r, dict) and r.get("label") == label]
    except (OSError, ValueError, TypeError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    want = ([] if running == "-" else [running], [] if unverified == "-" else [unverified])
    got = (data[0].get("running"), data[0].get("unverified")) if len(data) == 1 else None
    seen = f"running {json.dumps(got[0])}, unverified {json.dumps(got[1])}" if got else f"{len(data)} rows labelled {label}"
    print(f"{label}: {seen}: " + ("as expected" if got == want else
                                   f"NOT as expected (running {json.dumps(want[0])}, unverified {json.dumps(want[1])})"))
    return 0 if got == want else 1


def runid(path):
    for _ in range(50):
        try:
            with open(path, encoding="utf-8", errors="replace") as fh:
                for line in fh:
                    if line.startswith("ws runs: "):
                        print(line[len("ws runs: "):].strip())
                        return 0
        except OSError:
            pass
        time.sleep(0.2)
    print(f"no 'ws runs: <id>' line in {show(path)} within 10 s", file=sys.stderr)
    return 1


def read_record(root, rid):
    with open(at(root, f"state/runs/{rid}/record.json"), encoding="utf-8") as fh:
        record = json.load(fh)
    if not isinstance(record, dict) or record.get("id") != rid:
        raise ValueError(f"the record {rid} is not one")
    return record


def legacy(root, rid, pid):
    if not pid.isdigit() or int(pid) <= 0:
        print(f"STOP: {pid!r} is not a process number")
        return 1
    try:
        theirs = read_record(root, rid)
        host, cwd = theirs["host"], theirs["cwd"]
        if not isinstance(host, str) or not isinstance(cwd, str):
            raise ValueError("its host or directory is not text")
    except (OSError, ValueError, KeyError) as error:
        print(f"STOP: the record {rid} cannot be read ({error})")
        return 1
    now = datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat()
    written = []
    try:
        for lid, number, label in ((LIVE_ID, int(pid), "wsm-legacy-live"), (NO_PID_ID, NO_PID, "wsm-legacy-no-pid")):
            os.mkdir(at(root, "state/runs/" + lid))
            written.append("state/runs/" + lid)
            record = {"id": lid, "cwd": cwd, "host": host, "argv": ["workload"], "label": label,
                      "pid": number, "status": "running", "started": now}
            write_new(at(root, f"state/runs/{lid}/record.json"), json.dumps(record, indent=2) + "\n")
            written.append(f"state/runs/{lid}/record.json")
    except OSError as error:
        print(f"STOP: an older record could not be written ({error.strerror}: {show(error.filename)})")
        made(root, written)
        return 1
    if made(root, written) != 0:
        return 1
    print(f"written, as before 0.1.19 (no supervisor member; host and directory those of {rid}):")
    print(f"  {LIVE_ID}: pid {pid}, the workload this list started; started {now}")
    print(f"  {NO_PID_ID}: pid {NO_PID}, a number no process can have")
    return 0


def supervisor(root, rid, pid, start):
    try:
        record = read_record(root, rid)
        if WINDOWS:
            want = {"system": "windows", "start": int(start)}
        else:
            with open("/proc/sys/kernel/random/boot_id", encoding="ascii") as fh:
                boot = fh.read().strip()
            with open(f"/proc/{int(pid)}/stat", "rb") as fh:
                line = fh.read()
            want = {"system": "linux", "boot": boot, "start": int(line[line.rindex(b")") + 1:].split()[19])}
    except (OSError, ValueError, IndexError, TypeError) as error:
        print(f"NOT CHECKED: {error}")
        return 1
    got = record.get("supervisor")
    good = record.get("pid") == int(pid) and isinstance(got, dict) and list(got.items()) == list(want.items())
    print(f"{rid}: pid {json.dumps(record.get('pid'))}, supervisor {json.dumps(got)}: "
          + ("the ws this list started (its pid, " + ("boot and start" if not WINDOWS else "creation time") + ")"
             if good else f"NOT the ws this list started (pid {pid}, {json.dumps(want)})"))
    return 0 if good else 1


def statuses(path, wanted):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            seen = {}
            for line in fh:
                rid, tab, rest = line.rstrip("\r\n").partition("\t")
                if tab and rest.split():
                    seen[rid] = rest.split()[0]
    except OSError as error:
        print(f"NOT READ: {show(path)} ({error.strerror})")
        return 1
    bad = 0
    for pair in wanted:
        rid, _, word = pair.partition("=")
        good = seen.get(rid) == word
        bad += not good
        print(f"  {rid}: {seen.get(rid, '(not listed)')}" + ("" if good else f": NOT as expected ({word})"))
    print("statuses: as expected" if not bad else "statuses: NOT as expected")
    return 1 if bad else 0


def handback(path, want):
    try:
        with open(path, "rb") as fh:
            text = fh.read().decode("utf-8")
    except (OSError, UnicodeDecodeError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    for line in lines:
        what, tab, value = line.partition("\t")
        print("asked of the shell: " + show(what) + (" <tab> " + show(value) if tab else ""))
    if want == "-":
        print("nothing was asked of the shell" if not lines else "NOT as expected: something was asked")
        return 0 if not lines else 1
    kind_, _, there = lines[0].partition("\t") if len(lines) == 1 else ("", "", "")
    try:
        same = kind_ == "cd" and os.path.isabs(there) and os.path.samefile(there, want)
    except OSError:
        same = False
    print(f"exactly one request, cd to {want}: as expected" if same else f"NOT as expected (one cd to {want})")
    return 0 if same else 1


def unchanged(root):
    try:
        record = record_of(root)
    except (OSError, ValueError) as error:
        print(f"NOT READ: the list's record ({getattr(error, 'strerror', None) or error})")
        return 1
    bad, n = 0, 0
    for rel, (k, _, sha) in record.items():
        if k != "file" or not rel.startswith("state/runs/"):
            continue
        n += 1
        p = at(root, rel)
        try:
            st = os.lstat(p)
            now = sha256_of(p, st) if kind(st) == "file" else "(not a file)"
        except OSError as error:
            now = f"({error.strerror})"
        bad += now != sha
        print(f"  {rel.split('/')[2]}: {sha[:16]} written, {now[:16]} now" + ("" if now == sha else ": CHANGED"))
    print(f"the {n} run records the list wrote: " + ("as they were written" if not bad else "NOT as they were written"))
    return 1 if bad or not n else 0


def putback(root, rel):
    try:
        mine = record_of(root).get(rel)
        p, aside = at(root, rel), at(root, rel) + ".wsm-aside"
        new, old = os.lstat(p), os.lstat(aside)
        if (not mine or mine[0] != "dir" or kind(new) != "dir" or os.listdir(p) or kind(old) != "dir"
                or ident(aside, old) != mine[1]):
            print(f"NOT put back: {show(p)} is not an empty directory beside the one setup made ({show(aside)})")
            return 1
        os.rmdir(p)
        os.rename(aside, p)
        if ident(p, os.lstat(p)) != mine[1]:
            print(f"NOT put back as it was: {show(p)}")
            return 1
    except ValueError as error:
        print(f"NOT put back: {error}")
        return 1
    except OSError as error:
        print(f"NOT put back: {error.strerror} ({show(error.filename)})")
        return 1
    print(f"put back: {rel}, the directory setup made")
    return 0


def clean(root):
    try:
        record = record_of(root)
    except (OSError, ValueError) as error:
        print(f"REFUSED: the list's record of what it made could not be used ({getattr(error, 'strerror', None) or error}); "
              "nothing was removed")
        return 1
    kept = []
    ws_dirs = {top + "/notes" for top in WS_WRITES}  # directories ws makes where it writes: never recorded

    def look(rel):  # (kind, stat or error, path); kind "missing" or "inaccessible" when it cannot be had
        p = at(root, rel)
        try:
            st = os.lstat(p)
            return kind(st), st, p
        except FileNotFoundError:
            return "missing", None, p
        except OSError as error:
            return "inaccessible", error, p

    def same(rel):  # a recorded entry, still the very one recorded: its kind and its identity
        k, st, p = look(rel)
        return rel in record and k == record[rel][0] and k in ("dir", "file", "link") and record[rel][1] == ident(p, st)

    def trusted_dir(rel):  # a recorded directory still the one recorded, or ws's own `notes` there (not a link)
        return same(rel) and record[rel][0] == "dir" if rel in record else rel in ws_dirs and look(rel)[0] == "dir"

    def ancestors_ok(rel):  # every directory above `rel` trusted (none followed); "missing" if one is gone
        parts = rel.split("/")[:-1]
        for i in range(0, len(parts) + 1):
            a = "/".join(parts[:i]) or "."
            k, _, p = look(a)
            if k == "missing":
                return "missing"
            if not trusted_dir(a):
                kept.append(f"kept: {show(p)} is not a directory this list made, or ws's own, as it was (a link, "
                            "or replaced); nothing under it was touched")
                return "no"
        return "yes"

    def names(rel):  # what a trusted directory holds, or None (said)
        try:
            return sorted(os.listdir(at(root, rel)))
        except OSError as error:
            kept.append(f"kept: {show(at(root, rel))} could not be listed ({error.strerror})")
            return None

    def unexpected(rel):
        kept.append(f"kept, unexpected: {show(at(root, rel))} was not made by this list and is not something ws "
                    "is expected to write there; it was not touched")

    if not same(".") or any(not same(part) for part in PARTS if look(part)[0] != "missing"):
        print("REFUSED: the scratch directory or a part of it is not what setup made (or is a link); nothing was removed")
        return 1
    targets = []  # (rel, the kind it must be, whether its identity was recorded)
    # What ws is expected to write, by name, in the recorded places it writes; anything else there is kept.
    for top in WS_WRITES:
        if top not in record or look(top)[0] == "missing" or ancestors_ok(top + "/-") != "yes":
            continue
        for name in names(top) or []:
            rel = top + "/" + name
            if rel in record or rel in ws_dirs:
                continue
            if name == "workspaces.json":
                targets.append((rel, "file", False))
            else:
                unexpected(rel)
        notes = top + "/notes"
        if look(notes)[0] == "dir":
            for name in names(notes) or []:
                rel = notes + "/" + name
                if rel in record:
                    continue
                if NOTE_NAME.match(name):
                    targets.append((rel, "file", False))
                else:
                    unexpected(rel)
        elif look(notes)[0] not in ("missing",):
            unexpected(notes)
    runs = "state/runs"
    if runs in record and look(runs)[0] != "missing" and ancestors_ok(runs + "/-") == "yes":
        for name in names(runs) or []:
            rel = runs + "/" + name
            if not (rel in record and record[rel][0] == "dir"):
                unexpected(rel)
                continue
            if not same(rel):
                continue  # said when its contents are looked at below
            for child in names(rel) or []:
                crel = rel + "/" + child
                if crel in record:
                    continue
                if child in RUN_FILES:
                    targets.append((crel, "file", False))
                else:
                    unexpected(crel)
    # What the list made and recorded (identity checked), then its fixed-name outputs (not recorded).
    targets += [(rel, v[0], True) for rel, v in record.items() if v[0] in ("file", "link") and rel not in LAST]
    targets += [(rel, "file", False) for rel in KNOWN_FILES if rel not in record]

    def remove(rel, want, recorded):
        if ancestors_ok(rel) != "yes":
            return
        k, st, p = look(rel)
        if k == "missing":
            return
        if k == "inaccessible":
            kept.append(f"kept: {show(p)} could not be looked at ({st.strerror})")
            return
        if k != want:
            kept.append(f"kept, unexpected: {show(p)} is a {k}, not a {want}; it was not touched")
            return
        if recorded:
            if record[rel][1] != ident(p, st):
                kept.append(f"kept: {show(p)} is not the {k} this list made (another is in its place); it was not touched")
                return
            if k == "file" and record[rel][2] != sha256_of(p, st):
                kept.append(f"kept: {show(p)} is the file this list made, but its content changed; it was not touched")
                return
        try:
            if k == "link" and WINDOWS and stat.S_ISDIR(st.st_mode):
                os.rmdir(p)  # a junction, removed as itself
            else:
                os.unlink(p)
        except OSError as error:
            kept.append(f"kept: {show(p)} could not be removed ({error.strerror})")

    for rel, want, recorded in targets:
        remove(rel, want, recorded)
    # Directories, deepest first: only empty ones (never a recursive removal), each still the one
    # recorded or ws's own `notes`; the list's own `work` and the scratch directory last.
    dirs = sorted({rel for rel, v in record.items() if v[0] == "dir" and rel not in (".", "work")}
                  | {rel for rel in ws_dirs if look(rel)[0] == "dir"},
                  key=lambda r: (r.count("/"), r), reverse=True)

    def rmdir(rel):
        if rel != "." and ancestors_ok(rel) != "yes":
            return
        k, _, p = look(rel)
        if k == "missing":
            return
        if not trusted_dir(rel):
            kept.append(f"kept: {show(p)} is not the directory this list made, or ws's own, as it was (a link, or "
                        "replaced); it was not touched")
            return
        try:
            os.rmdir(p)
        except OSError as error:
            try:
                left = ", ".join(map(show, sorted(os.listdir(p))))
            except OSError as listing:
                left = f"(could not be listed: {listing.strerror})"
            kept.append(f"kept (not removed: {error.strerror}): {show(p)}: {left}")

    for rel in dirs:
        rmdir(rel)
    if not kept:  # complete so far: the record and this helper go last, then `work` and the scratch directory
        for rel in LAST:
            remove(rel, "file", rel in record)
        for rel in ("work", "."):
            if not kept:
                rmdir(rel)
    for line in dict.fromkeys(kept):
        print(line)
    if kept:
        print("left in place for you to look at: see above; the list's record (work/made) and its helper "
              "(work/wsm.py) are kept with it, unless named above")
        return 1
    print("removed everything this list made")
    return 0


def main(argv):
    cmd, args = argv[1], argv[2:]
    return {"ids": lambda: ids(args), "files": lambda: files(args), "fp": lambda: fp(args[0]), "leaks": leaks,
            "count": lambda: count(args[0]), "only": lambda: only(args[0]), "made": lambda: made(args[0], args[1:]),
            "world": lambda: world(args[0]), "rows": lambda: rows(args[0], args[1:]),
            "jobs": lambda: jobs(*args[:4]), "runid": lambda: runid(args[0]),
            "legacy": lambda: legacy(*args[:3]), "supervisor": lambda: supervisor(args[0], args[1], args[2], args[3] if len(args) > 3 else None),
            "statuses": lambda: statuses(args[0], args[1:]), "handback": lambda: handback(args[0], args[1]),
            "unchanged": lambda: unchanged(args[0]), "putback": lambda: putback(args[0], args[1]),
            "clean": lambda: clean(args[0])}[cmd]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
PY
  WSM_PY_SHA=$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64) && [ "${#WSM_PY_SHA}" = 64 ] || { echo "STOP: the helper could not be read"; return 1; }
  wsm_h made "$WSM" . bin state cfg work home tmp || { echo "STOP: the scratch directories could not be recorded"; return 1; }   # (F)
  WSM_IDS=$(wsm_ids) || { WSM_IDS=; echo "STOP: a part of the scratch directory is not a plain directory"; return 1; }
  WSM_FP_STATE=$(wsm_h fp "$WSM_PROD_STATE") || { echo "$WSM_FP_STATE"; echo "STOP: the production state could not be fingerprinted"; return 1; }
  WSM_FP_CFG=$(wsm_h fp "$WSM_PROD_CFG") || { echo "$WSM_FP_CFG"; echo "STOP: the production configuration could not be fingerprinted"; return 1; }
  echo "production state, before: $WSM_FP_STATE"; echo "production configuration, before: $WSM_FP_CFG"
  # (F) The stand-ins: fixed texts (nothing is put into them); each finds the scratch directory from
  # its own path and records what it was given in work/calls.
  cat >"$WSM/bin/git" <<'SH' || { echo "STOP: could not write the git stand-in"; return 1; }
#!/bin/sh
# The list's stand-in git: it answers only "-C DIR status --porcelain", as DIR/.git/wsm-status says.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
{ printf 'git:'; for a in "$@"; do printf ' [%s]' "$a"; done; printf '\n'; } >>"$root/work/calls" || exit 70
if [ "$#" = 4 ] && [ "$1" = -C ] && [ "$3" = status ] && [ "$4" = --porcelain ]; then
  case "$(/usr/bin/cat -- "$2/.git/wsm-status" 2>/dev/null)" in
    dirty) printf ' M notes.txt\n' ;;
    fails) echo 'fatal: the stand-in git was told to fail here' >&2; exit 128 ;;
  esac
  exit 0
fi
echo 'git (stand-in): only -C DIR status --porcelain is answered' >&2
exit 1
SH
  cat >"$WSM/bin/zoxide" <<'SH' || { echo "STOP: could not write the zoxide stand-in"; return 1; }
#!/bin/sh
# The list's stand-in zoxide: it answers only "query --list --score", with the world's one directory.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
{ printf 'zoxide:'; for a in "$@"; do printf ' [%s]' "$a"; done; printf '\n'; } >>"$root/work/calls" || exit 70
if [ "$#" = 3 ] && [ "$1" = query ] && [ "$2" = --list ] && [ "$3" = --score ]; then
  exec /usr/bin/cat -- "$root/work/zoxide-answer"
fi
exit 1
SH
  cat >"$WSM/bin/fzf" <<'SH' || { echo "STOP: could not write the picker stand-in"; return 1; }
#!/bin/sh
# The list's stand-in picker: no terminal, no keys. It reads the rows it is given and does what
# work/fzf-mode says (line 1: pick, cancel or replace; line 2: a project's label): pick answers that
# project's row; cancel answers nothing, with 130, as Esc does; replace sets that project's directory
# (work/projects/LABEL, under its own scratch directory) aside, makes a new, empty one in its place,
# then answers as pick does.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
tab=$(printf '\t')
{ IFS= read -r mode; IFS= read -r label; } <"$root/work/fzf-mode"
n=0 answer=
while IFS= read -r line; do
  n=$((n + 1))
  if [ -z "$answer" ] && [ -n "$label" ]; then
    case "$line" in *"$tab$label  "*) answer=$line ;; esac
  fi
done
case "$mode" in
  cancel) printf 'fzf: given %s rows; cancelled, as Esc does (exit 130)\n' "$n" >>"$root/work/calls"; exit 130 ;;
  pick | replace) ;;
  *) printf 'fzf: given %s rows; no mode, nothing answered\n' "$n" >>"$root/work/calls"; exit 2 ;;
esac
if [ -z "$answer" ]; then printf 'fzf: given %s rows; none is %s\n' "$n" "$label" >>"$root/work/calls"; exit 1; fi
if [ "$mode" = replace ]; then
  case "$label" in '' | *[!a-z]*) echo 'fzf (stand-in): refused: not a project of the world' >&2; exit 2 ;; esac
  target=$root/work/projects/$label
  /usr/bin/mv -T -- "$target" "$target.wsm-aside" && /usr/bin/mkdir -- "$target" || exit 2
  printf 'fzf: set %s aside and made a new, empty directory in its place\n' "$target" >>"$root/work/calls"
fi
printf 'fzf: given %s rows; answered the row [%s]\n' "$n" "$answer" >>"$root/work/calls"
printf '%s\n' "$answer"
exit 0
SH
  cat >"$WSM/bin/workload" <<'SH' || { echo "STOP: could not write the workload"; return 1; }
#!/bin/sh
# The list's bounded workload: it records that it started, then ends by itself after 15 seconds;
# given a file's path, it ends once that file is there (looked for each second), and in any case
# by itself within 10 minutes.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
if [ "$#" -eq 0 ]; then
  printf 'workload: started, pid %s; it ends by itself in 15 s\n' "$$" >>"$root/work/calls" || exit 70
  exec /usr/bin/sleep 15
fi
printf 'workload: started, pid %s; it ends when step 11 says so, or by itself within 10 minutes\n' "$$" >>"$root/work/calls" || exit 70
i=0
while [ ! -e "$1" ] && [ "$i" -lt 600 ]; do
  /usr/bin/sleep 1
  i=$((i + 1))
done
exit 0
SH
  /usr/bin/chmod 755 -- "$WSM/bin/git" "$WSM/bin/zoxide" "$WSM/bin/fzf" "$WSM/bin/workload" || { echo "STOP: chmod failed"; return 1; }
  wsm_h made "$WSM" bin/git bin/zoxide bin/fzf bin/workload work/wsm.py || { echo "STOP: the stand-ins could not be recorded"; return 1; }   # (F)
  wsm_h world "$WSM" || { echo "STOP: the scratch world could not be made"; return 1; }                                   # (F)
  WSM_FILES=$(wsm_fileids) || { WSM_FILES=; echo "STOP: a stand-in or ws is not a plain file"; return 1; }
  cd -- "$WSM/work" && [ "$(pwd -P)" = "$WSM/work" ] || { echo "STOP: could not change to $WSM/work"; return 1; }
  [ "$(wsm_ids)" = "$WSM_IDS" ] || { echo "STOP: the scratch directory changed during setup"; return 1; }
  export HOME=$WSM/home WS_STATE_DIR=$WSM/state WS_CONFIG_DIR=$WSM/cfg TMPDIR=$WSM/tmp PATH=$WSM/bin:/usr/bin:/bin
  WSM_OK=1
  if wsm_ready; then echo "ready: scratch $WSM"; else WSM_OK=0; echo "STOP: setup did not hold; exit this shell"; return 1; fi
}
```

### 1. Set up (F)

```bash
wsm_setup
```

Expect `started from: …`, the two production directories (absolute), `binary: ws 0.1.19
(7c4966da4756), SHA-256 3156a18b…, the released one (…)`, the two production fingerprints (each
a digest and its counts, or `absent: …` only for a directory that is not there), the `world:`
line, then `ready: …`. Anything else ends with `STOP`: nothing has been changed outside the
scratch directory. If setup had made one (`echo "$WSM"` names it), step 13's cleanup removes
what it made there, or refuses if it cannot tell; then run `exit`.

### 2. `--list` and `--json`, in order of activity (P)

```bash
wsm_ready && { "$WSB" resume --list; echo "exit: $?"; "$WSB" resume --json >"$WSM/work/out.json"; echo "exit: $?"; wsm_h rows "$WSM/work/out.json" gamma alpha beta delta; wsm_calls; }
```

Expect, twice (once a run), ``ws resume: <scratch>/work/projects/gamma: `git status` failed
(exit 128: fatal: the stand-in git was told to fail here), so whether it has changes is not
known (unknown)``. The list is four lines, each the path, a tab, then: `gamma  main?
2026-03-01T09:30:00+00:00  jobs=0  failed=20260301-093000-000000-0000000000c1`, `alpha  main
2026-03-01T09:00:00+00:00  jobs=0  failed=-`, `beta  main*  2026-03-01T10:00:00+01:00  jobs=0
failed=-`, `delta  main  jobs=0  failed=-` (no session column text: nothing holds sessions
here), and `exit: 0` twice. The helper says `4 rows, each with the members of 0.1.19 in order
(…, running, unverified)`, shows gamma's `dirty=null`, beta's `true`, and ends `order: gamma,
alpha, beta, delta: as expected`: newest first, compared as instants (beta's `10:00+01:00` is
the instant of alpha's `09:00+00:00`, and older than gamma's `09:30+00:00` though its text sorts
later); alpha and beta, one instant, in discovery order; delta, with no time, last. The calls are only the stand-ins': `zoxide: [query]
[--list] [--score]` and four `git: [-C] [<project>] [status] [--porcelain]`, for each run.

### 3. A note, written and read back (F)(P)

```bash
wsm_ready && { "$WSB" resume alpha --note 'Next: reproduce the flaky test'; echo "exit: $?"; "$WSB" resume --list; echo "exit: $?"; wsm_h count "$WSM/state/notes"; }
```

Expect `Note saved for alpha` and `exit: 0`; then the list (and gamma's git line) with alpha
first, its time now (the note records the project as opened) and its line ending `Next:
reproduce the flaky test`; `exit: 0`; and `<scratch>/state/notes holds 1: 'alpha-…….txt'`.

### 4. A damaged registry: the note refused, nothing written (F)(P)

```bash
wsm_ready && if /usr/bin/mkdir -- "$WSM/work/dstate" && wsm_h made "$WSM" work/dstate &&
  printf '{"version": 1, "workspaces": {\n' >"$WSM/work/dstate/workspaces.json" && wsm_h made "$WSM" work/dstate/workspaces.json && a=$(wsm_h fp "$WSM/work/dstate")
then
  WS_STATE_DIR="$WSM/work/dstate" "$WSB" resume beta --note 'never written'; echo "exit: $?"
  WS_STATE_DIR="$WSM/work/dstate" "$WSB" resume --list >/dev/null; echo "exit: $?"
  if b=$(wsm_h fp "$WSM/work/dstate") && [ "$b" = "$a" ]; then echo "nothing written: $b"; else echo "NOT shown to be unchanged: $a, then $b"; fi
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect `ws: the workspace registry (<scratch>/work/dstate/workspaces.json) is not one this
program rewrites (…), and a note is recorded there as the project's opening: put it right or
move it away yourself. Nothing was written` and `exit: 1`; then, for the listing, `ws resume:
the workspace registry (…) is not used: …; the projects are listed without the times it
records` (and gamma's git line), `exit: 0`; and `nothing written: <digest> (1 files, 1
directories, …)`: no notes directory, the registry as it was.

### 5. A linked state directory, used where it leads (F)(P)

```bash
wsm_ready && if /usr/bin/mkdir -- "$WSM/work/lstate-target" && wsm_h made "$WSM" work/lstate-target &&
  /usr/bin/ln -sT -- "$WSM/work/lstate-target" "$WSM/work/lstate" && wsm_h made "$WSM" work/lstate && a=$(wsm_h fp "$WSM/state")
then
  WS_STATE_DIR="$WSM/work/lstate" "$WSB" resume gamma --note 'written through a linked state directory'; echo "exit: $?"
  WS_STATE_DIR="$WSM/work/lstate" "$WSB" resume --json >"$WSM/work/out.json"; echo "exit: $?"; wsm_h rows "$WSM/work/out.json"
  if [ -L "$WSM/work/lstate" ]; then echo "still a link, to $(/usr/bin/readlink -- "$WSM/work/lstate")"; else echo "NOT a link any more"; fi
  wsm_h count "$WSM/work/lstate-target"
  if b=$(wsm_h fp "$WSM/state") && [ "$b" = "$a" ]; then echo "the scratch state directory itself: unchanged"; else echo "NOT shown to be unchanged: $WSM/state"; fi
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect `Note saved for gamma`, `exit: 0`; then (gamma's git line) `exit: 0` and four rows with
gamma first, its `opened` now and `note="written through a linked state directory"` (the others
have no time here: this state directory has no run records); `still a link, to
<scratch>/work/lstate-target`; `<scratch>/work/lstate-target holds 2: 'notes',
'workspaces.json'`; and `the scratch state directory itself: unchanged`.

### 6. A note that is a link: refused, nothing written through it (F)(P)

```bash
wsm_ready && if n=$(wsm_h only "$WSM/state/notes") && /usr/bin/mkdir -- "$WSM/work/nstate" && wsm_h made "$WSM" work/nstate &&
  /usr/bin/mkdir -- "$WSM/work/nstate/notes" && wsm_h made "$WSM" work/nstate/notes &&
  printf 'the list wrote this file; ws must not write here\n' >"$WSM/work/note-target.txt" &&
  /usr/bin/ln -sT -- "$WSM/work/note-target.txt" "$WSM/work/nstate/notes/$n" && wsm_h made "$WSM" "work/nstate/notes/$n" &&
  a=$(wsm_h fp "$WSM/work/nstate") && t=$(wsm_h files "$WSM/work/note-target.txt")
then
  echo "alpha's note, in a state directory of its own, is a link: $WSM/work/nstate/notes/$n"
  WS_STATE_DIR="$WSM/work/nstate" "$WSB" resume alpha --note 'not through a link'; echo "exit: $?"
  WS_STATE_DIR="$WSM/work/nstate" "$WSB" resume --json >"$WSM/work/out.json"; echo "exit: $?"
  if b=$(wsm_h fp "$WSM/work/nstate") && [ "$b" = "$a" ] && [ "$(wsm_h files "$WSM/work/note-target.txt")" = "$t" ]; then
    echo "nothing written: the link, the file it leads to and that state directory are as they were"; else echo "NOT shown to be unchanged"; fi
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect the link's path; `ws: the note (<scratch>/work/nstate/notes/alpha-…….txt) is a link, a
junction or another reparse point: it is not written through, replaced or removed. Nothing was
written` and `exit: 1`; then `ws resume: the note for alpha (…) is not shown: it is a link,
which is not followed` (and gamma's git line), `exit: 0`; and `nothing written: …`.

### 7. The picker: exactly the row picked, and the `--cd` hand-back (F)(P)

The stand-in picker answers delta's row. `WS_OUT` names the file `ws` hands the directory back
in, as the shell's `ws` function does; this step reads it as that function would.

```bash
wsm_ready && if printf 'pick\ndelta\n' >"$WSM/work/fzf-mode" && : >"$WSM/work/handback" && wsm_calls >/dev/null
then
  WS_OUT="$WSM/work/handback" "$WSB" resume --cd; echo "exit: $?"; wsm_calls
  if wsm_h handback "$WSM/work/handback" "$WSM/work/zox/delta"; then
    IFS=$'\t' read -r k d <"$WSM/work/handback"
    echo "this shell, before: $(pwd -P)"; cd -- "$d" && echo "this shell, after the hand-back: $(pwd -P)"
    cd -- "$WSM/work" && echo "this shell, back: $(pwd -P)"
  fi
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect gamma's git line, then `delta: <scratch>/work/zox/delta  (--cd; this shell is now in the
project)` and `exit: 0`; the calls: zoxide, four git, then `fzf: given 4 rows; answered the row
[3<tab>delta  main  …]` (the row's number, a tab, the row); `asked of the shell: 'cd' <tab>
'<scratch>/work/zox/delta'` and `exactly one request, cd to <scratch>/work/zox/delta: as
expected`; then this shell's directory: `work`,
then delta, then `work` again. Nothing else was started (no `mise` resolves, so delta lists no
tasks).

### 8. The picker cancelled: nothing opened, nothing recorded (F)(P)

```bash
wsm_ready && if printf 'cancel\n' >"$WSM/work/fzf-mode" && : >"$WSM/work/handback" && wsm_calls >/dev/null && a=$(wsm_h fp "$WSM/state")
then
  WS_OUT="$WSM/work/handback" "$WSB" resume --cd; echo "exit: $?"; wsm_calls; wsm_h handback "$WSM/work/handback" -
  if b=$(wsm_h fp "$WSM/state") && [ "$b" = "$a" ]; then echo "the scratch state: unchanged"; else echo "NOT shown to be unchanged: $WSM/state"; fi
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect gamma's git line, `exit: 0`, the calls ending `fzf: given 4 rows; cancelled, as Esc does
(exit 130)`, `nothing was asked of the shell`, and `the scratch state: unchanged`.

### 9. The picked directory replaced before the answer: refused (F)(P)

The stand-in sets beta's directory aside and makes a new, empty one in its place, then answers
beta's row.

```bash
wsm_ready && if printf 'replace\nbeta\n' >"$WSM/work/fzf-mode" && : >"$WSM/work/handback" && wsm_calls >/dev/null && a=$(wsm_h fp "$WSM/state")
then
  WS_OUT="$WSM/work/handback" "$WSB" resume --cd; echo "exit: $?"; wsm_calls; wsm_h handback "$WSM/work/handback" -
  if b=$(wsm_h fp "$WSM/state") && [ "$b" = "$a" ]; then echo "the scratch state: unchanged"; else echo "NOT shown to be unchanged: $WSM/state"; fi
  wsm_h putback "$WSM" work/projects/beta
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect `ws: <scratch>/work/projects/beta is not the directory that was listed: another directory
(or a link to one) has taken its place since; nothing was opened` and `exit: 1`; the calls
ending `fzf: set <scratch>/work/projects/beta aside and made a new, empty directory in its place`
and `fzf: given 4 rows; answered the row [… beta  main* …]`; `nothing was asked of the shell`;
`the scratch state: unchanged`; and `put back: work/projects/beta, the directory setup made`.

### 10. A verified supervisor while a bounded run lasts; older records (F)(P)(W)

`ws runs start` runs the workload in alpha (it ends by itself after 15 seconds); the workload
is also started alone (it ends when step 11 says so, or by itself within 10 minutes), and the
list writes two records as 0.1.18 and before wrote them: one naming that workload's pid, one
naming a number no process can have. Every question about either workload is asked only while
bash still lists it as running (`wsm_alive`): until bash has reaped a process, its number cannot
be another's.

```bash
wsm_ready && if [ -z "$WSM_RUN_PID" ] && : >"$WSM/work/run.out" && wsm_calls >/dev/null
then
  ( cd -- "$WSM/work/projects/alpha" && exec "$WSB" runs start --label wsm-verified -- workload ) </dev/null >"$WSM/work/run.out" 2>&1 &
  WSM_RUN_PID=$!
  "$WSM/bin/workload" "$WSM/work/stop" </dev/null >/dev/null 2>&1 &
  WSM_BARE_PID=$!
  if WSM_RUN_ID=$(wsm_h runid "$WSM/work/run.out") && wsm_h made "$WSM" "state/runs/$WSM_RUN_ID" &&
    wsm_h legacy "$WSM" "$WSM_RUN_ID" "$WSM_BARE_PID"; then
    if wsm_alive "$WSM_RUN_PID" && wsm_alive "$WSM_BARE_PID"; then
      wsm_h supervisor "$WSM" "$WSM_RUN_ID" "$WSM_RUN_PID"
      "$WSB" resume --json >"$WSM/work/out.json"; echo "exit: $?"; wsm_h jobs "$WSM/work/out.json" alpha "$WSM_RUN_ID" 20261201-000000-000000-0000000000d1
      "$WSB" runs list >"$WSM/work/out.txt"; echo "exit: $?"; /usr/bin/cat -- "$WSM/work/out.txt"
      wsm_h statuses "$WSM/work/out.txt" "$WSM_RUN_ID=running" 20261201-000000-000000-0000000000d1=unverified 20261201-000000-000000-0000000000d2=unknown
      if wsm_alive "$WSM_RUN_PID" && wsm_alive "$WSM_BARE_PID"; then echo "both workloads ran throughout these questions"
      else echo "NOT VERIFIED: a workload ended during these questions; what is above is not an acceptance"; fi
    else echo "NOT VERIFIED: a workload ended before its identity could be observed; nothing was asked about it"; fi
  else echo "STOP: the run's id or the older records could not be had; go on to step 11, which ends the workloads"; fi
else echo "STOP: preparing this step failed (or this step has run already); nothing was started"; fi
```

Expect two job lines from bash (`[1] …`, `[2] …`); `written, as before 0.1.19 …` naming the two
records; `<run id>: pid <n>, supervisor {"system": "linux", "boot": "…", "start": …}: the ws this
list started (its pid, boot and start)`; gamma's git line, `exit: 0` and `alpha: running ["<run
id>"], unverified ["20261201-000000-000000-0000000000d1"]: as expected` (the record with no
process number is in neither list); `exit: 0` and the run list: the new run `running`, `…d2`
`unknown`, `…d1` `unverified`, then the world's three (`3`, `0`, `0`); `statuses: as expected`;
and `both workloads ran throughout these questions`. A `NOT VERIFIED` line means the timing went
wrong (paste the block at once); it is not an acceptance.

### 11. The bounded run completed (P)

```bash
wsm_ready && if [ -n "$WSM_RUN_PID" ] && [ -n "$WSM_BARE_PID" ]; then
  wait "$WSM_RUN_PID"; echo "ws runs start: exit $?"
  if wsm_alive "$WSM_BARE_PID"; then
    "$WSB" runs list >"$WSM/work/out.txt"; echo "exit: $?"
    wsm_h statuses "$WSM/work/out.txt" "$WSM_RUN_ID=0" 20261201-000000-000000-0000000000d1=unverified 20261201-000000-000000-0000000000d2=unknown
    "$WSB" resume --json >"$WSM/work/out.json"; echo "exit: $?"; wsm_h jobs "$WSM/work/out.json" alpha - 20261201-000000-000000-0000000000d1
    if wsm_alive "$WSM_BARE_PID"; then echo "the workload alone ran throughout these questions"
    else echo "NOT VERIFIED: the workload alone ended during these questions; what is above is not an acceptance"; fi
  else echo "NOT VERIFIED: the workload alone had ended (it was not asked to); no question was asked about its record"; fi
  : >"$WSM/work/stop" && wait "$WSM_BARE_PID"; echo "the workload alone: exit $?"
else echo "STOP: step 10 started nothing to wait for"; fi
```

This waits for the run (at most 15 seconds after step 10), asks while the workload alone is
still running, then tells that workload to end and waits for it (about a second). Expect `ws
runs start: exit 0`; `exit: 0`; the run `0` (its own exit code), `…d1` still `unverified` (its
process is still running), `…d2` `unknown`, and `statuses: as expected`; then gamma's git line,
`exit: 0` and `alpha: running [], unverified ["20261201-000000-000000-0000000000d1"]: as
expected`; `the workload alone ran throughout these questions`; and `the workload alone: exit 0`
(bash may also print `Done` for the two jobs). Once bash has reaped that workload its number
may be another process's, so on WSL no question is asked about its record afterwards: that the
record then reads `interrupted` is held by the automated checks (a zombie and a held identity),
not by this list.

### 12. Records kept; production state and configuration as they were

```bash
wsm_ready && { wsm_h unchanged "$WSM"; a=$(wsm_h fp "$WSM_PROD_STATE"); ra=$?; b=$(wsm_h fp "$WSM_PROD_CFG"); rb=$?
  echo "state, before: $WSM_FP_STATE"; echo "state, after:  $a"; echo "configuration, before: $WSM_FP_CFG"; echo "configuration, after:  $b"
  if [ "$ra" = 0 ] && [ "$rb" = 0 ] && [ "$a" = "$WSM_FP_STATE" ] && [ "$b" = "$WSM_FP_CFG" ]; then echo "production unchanged"; else echo "NOT shown to be unchanged"; fi; }
```

Expect the five records the list wrote (the world's three, the two older ones), each `<hash>
written, <the same hash> now`, and `the 5 run records the list wrote: as they were written`
(listing and classifying them rewrote nothing); then the fingerprints and `production
unchanged`. (Anything you ran elsewhere meanwhile with your own `ws` changes them legitimately.)

### 13. Clean up, then leave the child shell

Paste, then run `wsm_cleanup`:

```bash
wsm_cleanup() {   # out of the scratch directory first, to where you started; then the list's own cleanup
  local here
  [ -n "${WSM-}" ] && [ -n "${WSM_PY-}" ] || { echo "nothing to clean in this shell"; return 1; }
  if [ -n "$(jobs -rp)" ]; then echo "a workload of step 10 is still running: run step 11 (it ends it), then try again"; return 1; fi
  # Where you started, if it is a directory outside the scratch directory and not a system one:
  # otherwise nothing is removed, and the scratch directory stays for you to look at.
  case "${WSM_START_DIR-}" in /*) ;; *) echo "REFUSED: no place to clean up from (the start directory is not known); nothing was removed"; return 1 ;; esac
  here=$(/usr/bin/realpath -e -- "$WSM_START_DIR" 2>/dev/null) && [ -d "$here" ] ||   # resolved without entering it
    { echo "REFUSED: $WSM_START_DIR cannot be entered; nothing was removed"; return 1; }
  case "$here/" in
    "$WSM"/* | // | /tmp/* | /var/tmp/* | /bin/* | /boot/* | /dev/* | /etc/* | /lib/* | /lib32/* | /lib64/* | /libx32/* | /proc/* | /run/* | /sbin/* | /sys/* | /usr/* | /var/*)
      echo "REFUSED: $here is inside the scratch directory or a system directory; start the child shell from your own directory; nothing was removed"; return 1 ;;
  esac
  [ -n "${WSM_PY_SHA-}" ] && [ "$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64)" = "$WSM_PY_SHA" ] ||
    { echo "REFUSED: the list's helper is not the one setup wrote; nothing was removed"; return 1; }
  cd -- "$here" && [ "$(pwd -P)" = "$here" ] || { echo "REFUSED: could not change to $here; nothing was removed"; return 1; }
  "$WSM_PY" -I "$WSM/work/wsm.py" clean "$WSM"
}
```

Expect `removed everything this list made`. Otherwise each line names what was kept and why, and
the list's record and helper are kept with it for you to look at: nothing the list did not make,
nothing in another's place and nothing it cannot name is removed, and nothing is removed
recursively. Cleanup works from the directory you started from; it refuses (removing nothing)
if that is inside the scratch directory or a system directory. Then:

```bash
exit
```

Back in your usual terminal, `pwd` is the `started from:` directory, and nothing there changed:
the child shell's environment and directories went with it.

## Windows (PowerShell 7)

### 0. A child shell, and its helpers

In your usual terminal, from a file-system location (a relative `WS_STATE_DIR` or
`WS_CONFIG_DIR` is taken from it, as `ws` would take it from there):

```powershell
pwsh -NoProfile
```

In that child shell, paste this block (it works out the production directories, defines
helpers, and sets nothing up yet):

```powershell
if (Get-Command Set-PSReadLineOption -ErrorAction SilentlyContinue) { Set-PSReadLineOption -HistorySaveStyle SaveNothing }   # no history file (this session)
$wsmOk = $false; $WSM = $null; $wsmIds = $null; $wsmFiles = $null; $wsmPy = $null; $wsmPySha = $null; $wsbSha = $null; $wsmRun = $null; $wsmBare = $null; $wsmRunId = $null
$wsmReleased = '3cdf4d0fa6a49b26136d00982117d4cd8d3584b7a4861692594fce995c2bc1ff'   # ws 0.1.19 for Windows, as released
# By ws's rules (core/paths.rs), now, before anything changes: a variable counts only when it is not
# empty; a relative one is made absolute from this location.
$wsmStart = if ((Get-Location).Provider.Name -eq 'FileSystem') { (Get-Location).ProviderPath } else { $null }
if (-not $wsmStart) { Write-Host 'STOP: start pwsh from a file-system location; setup will refuse' }
function wsm-abs([string]$path) { [IO.Path]::GetFullPath($path, $wsmStart) }
$WSB = "$env:LOCALAPPDATA\workstation\bin\ws.exe"       # the active ws (activation's copy), by its absolute path
$wsmProdState = if (-not $wsmStart) { $null } elseif ($env:WS_STATE_DIR) { wsm-abs $env:WS_STATE_DIR } elseif ($env:LOCALAPPDATA) { wsm-abs (Join-Path $env:LOCALAPPDATA 'workstation') } else { wsm-abs (Join-Path $env:USERPROFILE 'AppData\Local\workstation') }
$wsmProdCfg = if (-not $wsmStart) { $null } elseif ($env:WS_CONFIG_DIR) { wsm-abs $env:WS_CONFIG_DIR } else { wsm-abs (Join-Path $env:USERPROFILE '.config\workstation') }
$wsmHelper = @'
"""The stage 2.6b acceptance list's helper (written into its scratch directory by setup, run by
the pinned Python by its path). It starts no program but coreutils `stat` (Linux, for a birth
time), signals no process, and never prints an environment variable's value. It writes only
inside the scratch directory: `made` (the list's record of what it made), `world`, `legacy`,
`putback`, and `clean` (which removes only what the list made and what ws wrote there).

  ids PATH...                identities of plain directories (not a link or reparse point), or exit 1
  files PATH...              identity, size and SHA-256 of plain files (not a link or reparse point), or exit 1
  fp DIR                     a fingerprint of a whole directory: "absent: DIR" only when it is not there,
                             "NOT COLLECTED: ..." and exit 1 for anything that could not be read
  leaks                      the names of inherited settings (never their values); exit 1 if any
  count DIR                  what DIR holds, by name; exit 1 if it cannot be listed
  only DIR                   the name of the one entry DIR holds; exit 1 unless it holds exactly one
  made ROOT REL...           record that the list made these (plain directories, plain files, links);
                             each REL a confined relative path under the scratch directory's parts
  world ROOT                 make the scratch world: four projects, their stand-in git answers,
                             zoxide's answer, projects.toml, three finished run records
  rows FILE [LABEL...]       the rows `ws resume --json` wrote to FILE; with labels, their order checked
  jobs FILE LABEL RUN UNV    one row's running and unverified ids checked ('-' for none)
  runid FILE                 the id `ws runs start` printed into FILE (waits up to 10 s)
  legacy ROOT RUNID PID      two running records from before identities, with RUNID's host and
                             directory: one naming PID, one naming a number no process can have
  supervisor ROOT RUNID PID [START]   RUNID's supervisor is the process PID (Windows: created at START)
  statuses FILE ID=WORD...   the statuses `ws runs list` wrote to FILE, for these ids
  handback FILE DIR          what ws asked the shell in FILE: exactly one cd to DIR ('-': nothing)
  unchanged ROOT             the run records the list wrote, still as they were written
  putback ROOT REL           the directory the stand-in picker set aside put back in its place
  clean ROOT                 remove what the list made (each recorded entry only while it is still the
                             one recorded) and the outputs ws is expected to write, by their names;
                             anything else is kept and named, and so are the record and this helper
                             whenever anything is kept
"""
import datetime
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import time

REPARSE = 0x400
WINDOWS = os.name == "nt"
KNOWN_FILES = [  # outputs the steps write under fixed names, not recorded: removed by `clean` when plain files
    "work/calls", "work/zoxide-answer", "work/fzf-mode", "work/handback", "work/out.json", "work/out.txt",
    "work/run.out", "work/run.err", "work/note-target.txt", "work/stop", "cfg/projects.toml",
]
LAST = ["work/made", "work/wsm.py"]  # the record, then this helper (kept whenever anything else is kept)
WS_WRITES = ["state", "work/lstate-target"]  # where ws itself is expected to write (recorded directories)
NOTE_NAME = re.compile(r"^(alpha|beta|gamma|delta)-[0-9a-f]{6}\.txt$")  # a note ws writes for a world's project
RUN_FILES = ("record.json", "output.log")  # what ws writes in a run's directory
PARTS = ["bin", "state", "cfg", "work", "home", "tmp"]
REL_PART = re.compile(r"^[A-Za-z0-9._-]+$")
SETTINGS = re.compile(r"^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_|HC_|HERDR|ZELLIJ|_ZO_|FZF_|GIT_|WEZTERM_)", re.I)
NAMED = {"WT_SESSION", "PROJECT_ROOT", "VISUAL", "EDITOR"}
ALLOWED_WS = {"WS_STATE_DIR", "WS_CONFIG_DIR"}
MEMBERS = ["path", "label", "session", "branch", "dirty", "opened", "note", "failed_run", "running", "unverified"]
LIVE_ID, NO_PID_ID = "20261201-000000-000000-0000000000d1", "20261201-000000-000000-0000000000d2"
NO_PID = 4294967296  # beyond any process id on Linux and on Windows: ws asks the system nothing about it
PROJECTS = [  # (directory, what the stand-in git says of it): the roots' three, and zoxide's one
    ("work/projects/alpha", None), ("work/projects/beta", "dirty"), ("work/projects/gamma", "fails"),
    ("work/zox/delta", None),
]
ORDER_RECORDS = [  # (id, project, started, exit code): the times resume orders the rows by
    ("20260301-090000-000000-0000000000a1", "work/projects/alpha", "2026-03-01T09:00:00+00:00", 0),
    ("20260301-090000-000000-0000000000b1", "work/projects/beta", "2026-03-01T10:00:00+01:00", 0),
    ("20260301-093000-000000-0000000000c1", "work/projects/gamma", "2026-03-01T09:30:00+00:00", 3),
]


def show(path):  # a path as text: unprintable characters escaped, nothing else changed
    return "'" + "".join(c if c.isprintable() else c.encode("unicode_escape", "backslashreplace").decode("ascii")
                         for c in str(path)) + "'"


def at(root, rel):
    return os.path.join(root, *rel.split("/")) if rel != "." else root


def kind(st):
    if stat.S_ISLNK(st.st_mode) or getattr(st, "st_file_attributes", 0) & REPARSE:
        return "link"
    if stat.S_ISDIR(st.st_mode):
        return "dir"
    if stat.S_ISREG(st.st_mode):
        return "file"
    return "other"


def ident(path, st):
    birth = getattr(st, "st_birthtime_ns", None)
    if birth is None:  # Linux: Python does not say; coreutils does (statx), to the nanosecond: an inode
        # number freed and given again within the same second is then not taken for the same file
        out = subprocess.run(["/usr/bin/stat", "-c", "%.9W", "--", path], capture_output=True, text=True)
        birth = out.stdout.strip() if out.returncode == 0 else "?"
    return f"{st.st_dev}:{st.st_ino}:{birth}"


def sha256_of(path, st):
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    fd = os.open(path, flags)
    try:
        now = os.fstat(fd)
        if (now.st_dev, now.st_ino) != (st.st_dev, st.st_ino):
            raise OSError(f"{path} changed while it was read")
        h = hashlib.sha256()
        while block := os.read(fd, 1 << 20):
            h.update(block)
        return h.hexdigest()
    finally:
        os.close(fd)


def ids(paths):
    out = []
    for p in paths:
        try:
            st = os.lstat(p)
        except OSError:
            return 1
        if kind(st) != "dir":
            return 1
        out.append(ident(p, st))
    print(" ".join(out))
    return 0


def files(paths):
    out = []
    for p in paths:
        try:
            st = os.lstat(p)
            if kind(st) != "file":
                return 1
            out.append(f"{ident(p, st)}:{st.st_size}:{sha256_of(p, st)}")
        except OSError:
            return 1
    print(" ".join(out))
    return 0


def fp(store):
    if not os.path.isabs(store):
        print(f"NOT COLLECTED: not an absolute path: {show(store)}")
        return 1
    try:
        top = os.lstat(store)
    except FileNotFoundError:
        print(f"absent: {store}")
        return 0
    except OSError as error:
        print(f"NOT COLLECTED: {show(store)} could not be looked at ({error.strerror})")
        return 1
    if kind(top) != "dir":
        print(f"NOT COLLECTED: not a plain directory: {show(store)}")
        return 1
    rows = []

    def walk(rel):
        full = os.path.join(store, rel) if rel else store
        st = os.lstat(full)
        k = kind(st)
        attrs = getattr(st, "st_file_attributes", 0)
        if k == "dir":
            rows.append(("dir", rel, oct(stat.S_IMODE(st.st_mode)), attrs))
            for name in sorted(os.listdir(full)):
                walk(os.path.join(rel, name))
        elif k == "file":
            rows.append(("file", rel, oct(stat.S_IMODE(st.st_mode)), attrs, sha256_of(full, st)))
        elif k == "link":  # recorded, never followed
            try:
                target = os.readlink(full)
            except OSError:
                target = "(a reparse point whose target is not given)"
            rows.append(("link", rel, target, attrs))
        else:
            rows.append(("other", rel, oct(st.st_mode)))

    try:
        walk("")
    except OSError as error:
        print(f"NOT COLLECTED: {show(error.filename)} could not be read ({error.strerror})")
        return 1
    n = {k: sum(1 for row in rows if row[0] == k) for k in ("file", "dir", "link", "other")}
    digest = hashlib.sha256(repr(rows).encode("utf-8", "surrogateescape")).hexdigest()[:24]
    print(f"{digest} ({n['file']} files, {n['dir']} directories, {n['link']} links or reparse points "
          f"recorded and not followed, {n['other']} other) in {store}")
    return 0


def leaks():
    names = sorted(n for n in os.environ if SETTINGS.match(n) or n.upper() in NAMED
                   or (n.upper().startswith("WS_") and n.upper() not in ALLOWED_WS))
    if names:
        print("inherited settings in the environment (names only): " + ", ".join(names))
        return 1
    return 0


def count(path):
    try:
        names = sorted(os.listdir(path))
    except OSError as error:
        print(f"NOT LISTED: {show(path)} ({error.strerror})")
        return 1
    print(f"{path} holds {len(names)}" + (f": {', '.join(map(show, names))}" if names else ""))
    return 0


def only(path):
    try:
        names = os.listdir(path)
    except OSError as error:
        print(f"NOT LISTED: {show(path)} ({error.strerror})", file=sys.stderr)
        return 1
    if len(names) != 1:
        print(f"{show(path)} holds {len(names)} entries, not one", file=sys.stderr)
        return 1
    print(names[0])
    return 0


def confined(rel):  # "." or a relative path under one of the scratch directory's parts: no "..", no oddity
    if rel == ".":
        return True
    parts = rel.split("/")
    return parts[0] in PARTS and all(REL_PART.match(p) and p not in (".", "..") for p in parts)


def record_of(root):  # the list's record, every line checked; ValueError for anything malformed
    record = {}
    with open(at(root, "work/made"), encoding="utf-8") as fh:  # (Windows writes it with \r\n)
        for n, line in enumerate(fh, 1):
            parts = line.rstrip("\n").split("\t")
            if (len(parts) != 4 or not confined(parts[0]) or parts[1] not in ("dir", "file", "link")
                    or not re.fullmatch(r"\d+:\d+:[^\s:]+", parts[2])
                    or not (parts[3] == "-" or re.fullmatch(r"[0-9a-f]{64}", parts[3]))
                    or (parts[1] == "file") != (parts[3] != "-")):
                raise ValueError(f"line {n} of the record is malformed: {show(line.rstrip(chr(10)))}")
            if parts[0] in record and record[parts[0]] != parts[1:]:
                raise ValueError(f"the record names {show(parts[0])} twice, differently")
            record[parts[0]] = parts[1:]
    return record


def made(root, rels):
    lines = []
    for rel in rels:
        if not confined(rel):
            print(f"STOP: {show(rel)} is not a path under the scratch directory's parts")
            return 1
        p = at(root, rel)
        try:
            st = os.lstat(p)
            k = kind(st)
            if k not in ("dir", "file", "link"):
                print(f"STOP: {show(p)} is not a plain directory, a plain file or a link")
                return 1
            lines.append(f"{rel}\t{k}\t{ident(p, st)}\t{sha256_of(p, st) if k == 'file' else '-'}\n")
        except OSError as error:
            print(f"STOP: {show(p)} could not be recorded ({error.strerror})")
            return 1
    with open(at(root, "work/made"), "a", encoding="utf-8") as fh:
        fh.writelines(lines)
    return 0


def write_new(path, text):  # a new file: never one that is there
    with open(path, "x", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def world(root):
    real = os.path.realpath(root)
    dirs = ["work/projects", "work/zox", "state/runs"]
    for project, _ in PROJECTS:
        dirs += [project, project + "/.git"]
    for rid, _, _, _ in ORDER_RECORDS:
        dirs.append("state/runs/" + rid)
    written = []
    try:
        for rel in dirs:
            os.mkdir(at(root, rel))
        for project, status in PROJECTS:
            write_new(at(root, project + "/.git/HEAD"), "ref: refs/heads/main\n")
            written.append(project + "/.git/HEAD")
            if status:
                write_new(at(root, project + "/.git/wsm-status"), status + "\n")
                written.append(project + "/.git/wsm-status")
        write_new(at(root, "cfg/projects.toml"), "roots = [" + json.dumps(at(real, "work/projects")) + "]\n")
        write_new(at(root, "work/zoxide-answer"), "12.5 " + at(real, "work/zox/delta") + "\n")
        write_new(at(root, "work/calls"), "")
        for rid, project, started, code in ORDER_RECORDS:
            record = {"id": rid, "cwd": at(real, project), "host": "wsm-world", "argv": ["make", "test"],
                      "label": "wsm-order", "pid": 4242, "status": "finished", "started": started,
                      "exit_code": code, "duration": 1.0}
            write_new(at(root, f"state/runs/{rid}/record.json"), json.dumps(record, indent=2) + "\n")
            written.append(f"state/runs/{rid}/record.json")
    except OSError as error:
        print(f"STOP: the world could not be made ({error.strerror}: {show(error.filename)})")
        return 1
    if made(root, dirs + written) != 0:
        return 1
    print("world: alpha, beta (git: changes), gamma (git: fails) under work/projects; delta known to the "
          "stand-in zoxide only; projects.toml; three finished run records")
    return 0


def rows(path, labels):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            data = json.load(fh)
    except (OSError, ValueError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    ok = isinstance(data, list) and all(isinstance(r, dict) and list(r) == MEMBERS for r in data)
    print(f"{len(data)} rows, " + ("each with the members of 0.1.19 in order (path, label, session, branch, dirty, "
                                   "opened, note, failed_run, running, unverified)" if ok else "NOT the members of 0.1.19"))
    if not ok:
        return 1
    for r in data:
        print("  " + r["label"] + "".join(f"  {k}={json.dumps(r[k])}" for k in MEMBERS[2:]))
    if labels:
        got = [r["label"] for r in data]
        verdict = "as expected" if got == labels else "NOT as expected: " + ", ".join(labels)
        print(f"order: {', '.join(got)}: {verdict}")
        return 0 if got == labels else 1
    return 0


def jobs(path, label, running, unverified):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            data = [r for r in json.load(fh) if isinstance(r, dict) and r.get("label") == label]
    except (OSError, ValueError, TypeError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    want = ([] if running == "-" else [running], [] if unverified == "-" else [unverified])
    got = (data[0].get("running"), data[0].get("unverified")) if len(data) == 1 else None
    seen = f"running {json.dumps(got[0])}, unverified {json.dumps(got[1])}" if got else f"{len(data)} rows labelled {label}"
    print(f"{label}: {seen}: " + ("as expected" if got == want else
                                   f"NOT as expected (running {json.dumps(want[0])}, unverified {json.dumps(want[1])})"))
    return 0 if got == want else 1


def runid(path):
    for _ in range(50):
        try:
            with open(path, encoding="utf-8", errors="replace") as fh:
                for line in fh:
                    if line.startswith("ws runs: "):
                        print(line[len("ws runs: "):].strip())
                        return 0
        except OSError:
            pass
        time.sleep(0.2)
    print(f"no 'ws runs: <id>' line in {show(path)} within 10 s", file=sys.stderr)
    return 1


def read_record(root, rid):
    with open(at(root, f"state/runs/{rid}/record.json"), encoding="utf-8") as fh:
        record = json.load(fh)
    if not isinstance(record, dict) or record.get("id") != rid:
        raise ValueError(f"the record {rid} is not one")
    return record


def legacy(root, rid, pid):
    if not pid.isdigit() or int(pid) <= 0:
        print(f"STOP: {pid!r} is not a process number")
        return 1
    try:
        theirs = read_record(root, rid)
        host, cwd = theirs["host"], theirs["cwd"]
        if not isinstance(host, str) or not isinstance(cwd, str):
            raise ValueError("its host or directory is not text")
    except (OSError, ValueError, KeyError) as error:
        print(f"STOP: the record {rid} cannot be read ({error})")
        return 1
    now = datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat()
    written = []
    try:
        for lid, number, label in ((LIVE_ID, int(pid), "wsm-legacy-live"), (NO_PID_ID, NO_PID, "wsm-legacy-no-pid")):
            os.mkdir(at(root, "state/runs/" + lid))
            written.append("state/runs/" + lid)
            record = {"id": lid, "cwd": cwd, "host": host, "argv": ["workload"], "label": label,
                      "pid": number, "status": "running", "started": now}
            write_new(at(root, f"state/runs/{lid}/record.json"), json.dumps(record, indent=2) + "\n")
            written.append(f"state/runs/{lid}/record.json")
    except OSError as error:
        print(f"STOP: an older record could not be written ({error.strerror}: {show(error.filename)})")
        made(root, written)
        return 1
    if made(root, written) != 0:
        return 1
    print(f"written, as before 0.1.19 (no supervisor member; host and directory those of {rid}):")
    print(f"  {LIVE_ID}: pid {pid}, the workload this list started; started {now}")
    print(f"  {NO_PID_ID}: pid {NO_PID}, a number no process can have")
    return 0


def supervisor(root, rid, pid, start):
    try:
        record = read_record(root, rid)
        if WINDOWS:
            want = {"system": "windows", "start": int(start)}
        else:
            with open("/proc/sys/kernel/random/boot_id", encoding="ascii") as fh:
                boot = fh.read().strip()
            with open(f"/proc/{int(pid)}/stat", "rb") as fh:
                line = fh.read()
            want = {"system": "linux", "boot": boot, "start": int(line[line.rindex(b")") + 1:].split()[19])}
    except (OSError, ValueError, IndexError, TypeError) as error:
        print(f"NOT CHECKED: {error}")
        return 1
    got = record.get("supervisor")
    good = record.get("pid") == int(pid) and isinstance(got, dict) and list(got.items()) == list(want.items())
    print(f"{rid}: pid {json.dumps(record.get('pid'))}, supervisor {json.dumps(got)}: "
          + ("the ws this list started (its pid, " + ("boot and start" if not WINDOWS else "creation time") + ")"
             if good else f"NOT the ws this list started (pid {pid}, {json.dumps(want)})"))
    return 0 if good else 1


def statuses(path, wanted):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            seen = {}
            for line in fh:
                rid, tab, rest = line.rstrip("\r\n").partition("\t")
                if tab and rest.split():
                    seen[rid] = rest.split()[0]
    except OSError as error:
        print(f"NOT READ: {show(path)} ({error.strerror})")
        return 1
    bad = 0
    for pair in wanted:
        rid, _, word = pair.partition("=")
        good = seen.get(rid) == word
        bad += not good
        print(f"  {rid}: {seen.get(rid, '(not listed)')}" + ("" if good else f": NOT as expected ({word})"))
    print("statuses: as expected" if not bad else "statuses: NOT as expected")
    return 1 if bad else 0


def handback(path, want):
    try:
        with open(path, "rb") as fh:
            text = fh.read().decode("utf-8")
    except (OSError, UnicodeDecodeError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    for line in lines:
        what, tab, value = line.partition("\t")
        print("asked of the shell: " + show(what) + (" <tab> " + show(value) if tab else ""))
    if want == "-":
        print("nothing was asked of the shell" if not lines else "NOT as expected: something was asked")
        return 0 if not lines else 1
    kind_, _, there = lines[0].partition("\t") if len(lines) == 1 else ("", "", "")
    try:
        same = kind_ == "cd" and os.path.isabs(there) and os.path.samefile(there, want)
    except OSError:
        same = False
    print(f"exactly one request, cd to {want}: as expected" if same else f"NOT as expected (one cd to {want})")
    return 0 if same else 1


def unchanged(root):
    try:
        record = record_of(root)
    except (OSError, ValueError) as error:
        print(f"NOT READ: the list's record ({getattr(error, 'strerror', None) or error})")
        return 1
    bad, n = 0, 0
    for rel, (k, _, sha) in record.items():
        if k != "file" or not rel.startswith("state/runs/"):
            continue
        n += 1
        p = at(root, rel)
        try:
            st = os.lstat(p)
            now = sha256_of(p, st) if kind(st) == "file" else "(not a file)"
        except OSError as error:
            now = f"({error.strerror})"
        bad += now != sha
        print(f"  {rel.split('/')[2]}: {sha[:16]} written, {now[:16]} now" + ("" if now == sha else ": CHANGED"))
    print(f"the {n} run records the list wrote: " + ("as they were written" if not bad else "NOT as they were written"))
    return 1 if bad or not n else 0


def putback(root, rel):
    try:
        mine = record_of(root).get(rel)
        p, aside = at(root, rel), at(root, rel) + ".wsm-aside"
        new, old = os.lstat(p), os.lstat(aside)
        if (not mine or mine[0] != "dir" or kind(new) != "dir" or os.listdir(p) or kind(old) != "dir"
                or ident(aside, old) != mine[1]):
            print(f"NOT put back: {show(p)} is not an empty directory beside the one setup made ({show(aside)})")
            return 1
        os.rmdir(p)
        os.rename(aside, p)
        if ident(p, os.lstat(p)) != mine[1]:
            print(f"NOT put back as it was: {show(p)}")
            return 1
    except ValueError as error:
        print(f"NOT put back: {error}")
        return 1
    except OSError as error:
        print(f"NOT put back: {error.strerror} ({show(error.filename)})")
        return 1
    print(f"put back: {rel}, the directory setup made")
    return 0


def clean(root):
    try:
        record = record_of(root)
    except (OSError, ValueError) as error:
        print(f"REFUSED: the list's record of what it made could not be used ({getattr(error, 'strerror', None) or error}); "
              "nothing was removed")
        return 1
    kept = []
    ws_dirs = {top + "/notes" for top in WS_WRITES}  # directories ws makes where it writes: never recorded

    def look(rel):  # (kind, stat or error, path); kind "missing" or "inaccessible" when it cannot be had
        p = at(root, rel)
        try:
            st = os.lstat(p)
            return kind(st), st, p
        except FileNotFoundError:
            return "missing", None, p
        except OSError as error:
            return "inaccessible", error, p

    def same(rel):  # a recorded entry, still the very one recorded: its kind and its identity
        k, st, p = look(rel)
        return rel in record and k == record[rel][0] and k in ("dir", "file", "link") and record[rel][1] == ident(p, st)

    def trusted_dir(rel):  # a recorded directory still the one recorded, or ws's own `notes` there (not a link)
        return same(rel) and record[rel][0] == "dir" if rel in record else rel in ws_dirs and look(rel)[0] == "dir"

    def ancestors_ok(rel):  # every directory above `rel` trusted (none followed); "missing" if one is gone
        parts = rel.split("/")[:-1]
        for i in range(0, len(parts) + 1):
            a = "/".join(parts[:i]) or "."
            k, _, p = look(a)
            if k == "missing":
                return "missing"
            if not trusted_dir(a):
                kept.append(f"kept: {show(p)} is not a directory this list made, or ws's own, as it was (a link, "
                            "or replaced); nothing under it was touched")
                return "no"
        return "yes"

    def names(rel):  # what a trusted directory holds, or None (said)
        try:
            return sorted(os.listdir(at(root, rel)))
        except OSError as error:
            kept.append(f"kept: {show(at(root, rel))} could not be listed ({error.strerror})")
            return None

    def unexpected(rel):
        kept.append(f"kept, unexpected: {show(at(root, rel))} was not made by this list and is not something ws "
                    "is expected to write there; it was not touched")

    if not same(".") or any(not same(part) for part in PARTS if look(part)[0] != "missing"):
        print("REFUSED: the scratch directory or a part of it is not what setup made (or is a link); nothing was removed")
        return 1
    targets = []  # (rel, the kind it must be, whether its identity was recorded)
    # What ws is expected to write, by name, in the recorded places it writes; anything else there is kept.
    for top in WS_WRITES:
        if top not in record or look(top)[0] == "missing" or ancestors_ok(top + "/-") != "yes":
            continue
        for name in names(top) or []:
            rel = top + "/" + name
            if rel in record or rel in ws_dirs:
                continue
            if name == "workspaces.json":
                targets.append((rel, "file", False))
            else:
                unexpected(rel)
        notes = top + "/notes"
        if look(notes)[0] == "dir":
            for name in names(notes) or []:
                rel = notes + "/" + name
                if rel in record:
                    continue
                if NOTE_NAME.match(name):
                    targets.append((rel, "file", False))
                else:
                    unexpected(rel)
        elif look(notes)[0] not in ("missing",):
            unexpected(notes)
    runs = "state/runs"
    if runs in record and look(runs)[0] != "missing" and ancestors_ok(runs + "/-") == "yes":
        for name in names(runs) or []:
            rel = runs + "/" + name
            if not (rel in record and record[rel][0] == "dir"):
                unexpected(rel)
                continue
            if not same(rel):
                continue  # said when its contents are looked at below
            for child in names(rel) or []:
                crel = rel + "/" + child
                if crel in record:
                    continue
                if child in RUN_FILES:
                    targets.append((crel, "file", False))
                else:
                    unexpected(crel)
    # What the list made and recorded (identity checked), then its fixed-name outputs (not recorded).
    targets += [(rel, v[0], True) for rel, v in record.items() if v[0] in ("file", "link") and rel not in LAST]
    targets += [(rel, "file", False) for rel in KNOWN_FILES if rel not in record]

    def remove(rel, want, recorded):
        if ancestors_ok(rel) != "yes":
            return
        k, st, p = look(rel)
        if k == "missing":
            return
        if k == "inaccessible":
            kept.append(f"kept: {show(p)} could not be looked at ({st.strerror})")
            return
        if k != want:
            kept.append(f"kept, unexpected: {show(p)} is a {k}, not a {want}; it was not touched")
            return
        if recorded:
            if record[rel][1] != ident(p, st):
                kept.append(f"kept: {show(p)} is not the {k} this list made (another is in its place); it was not touched")
                return
            if k == "file" and record[rel][2] != sha256_of(p, st):
                kept.append(f"kept: {show(p)} is the file this list made, but its content changed; it was not touched")
                return
        try:
            if k == "link" and WINDOWS and stat.S_ISDIR(st.st_mode):
                os.rmdir(p)  # a junction, removed as itself
            else:
                os.unlink(p)
        except OSError as error:
            kept.append(f"kept: {show(p)} could not be removed ({error.strerror})")

    for rel, want, recorded in targets:
        remove(rel, want, recorded)
    # Directories, deepest first: only empty ones (never a recursive removal), each still the one
    # recorded or ws's own `notes`; the list's own `work` and the scratch directory last.
    dirs = sorted({rel for rel, v in record.items() if v[0] == "dir" and rel not in (".", "work")}
                  | {rel for rel in ws_dirs if look(rel)[0] == "dir"},
                  key=lambda r: (r.count("/"), r), reverse=True)

    def rmdir(rel):
        if rel != "." and ancestors_ok(rel) != "yes":
            return
        k, _, p = look(rel)
        if k == "missing":
            return
        if not trusted_dir(rel):
            kept.append(f"kept: {show(p)} is not the directory this list made, or ws's own, as it was (a link, or "
                        "replaced); it was not touched")
            return
        try:
            os.rmdir(p)
        except OSError as error:
            try:
                left = ", ".join(map(show, sorted(os.listdir(p))))
            except OSError as listing:
                left = f"(could not be listed: {listing.strerror})"
            kept.append(f"kept (not removed: {error.strerror}): {show(p)}: {left}")

    for rel in dirs:
        rmdir(rel)
    if not kept:  # complete so far: the record and this helper go last, then `work` and the scratch directory
        for rel in LAST:
            remove(rel, "file", rel in record)
        for rel in ("work", "."):
            if not kept:
                rmdir(rel)
    for line in dict.fromkeys(kept):
        print(line)
    if kept:
        print("left in place for you to look at: see above; the list's record (work/made) and its helper "
              "(work/wsm.py) are kept with it, unless named above")
        return 1
    print("removed everything this list made")
    return 0


def main(argv):
    cmd, args = argv[1], argv[2:]
    return {"ids": lambda: ids(args), "files": lambda: files(args), "fp": lambda: fp(args[0]), "leaks": leaks,
            "count": lambda: count(args[0]), "only": lambda: only(args[0]), "made": lambda: made(args[0], args[1:]),
            "world": lambda: world(args[0]), "rows": lambda: rows(args[0], args[1:]),
            "jobs": lambda: jobs(*args[:4]), "runid": lambda: runid(args[0]),
            "legacy": lambda: legacy(*args[:3]), "supervisor": lambda: supervisor(args[0], args[1], args[2], args[3] if len(args) > 3 else None),
            "statuses": lambda: statuses(args[0], args[1:]), "handback": lambda: handback(args[0], args[1]),
            "unchanged": lambda: unchanged(args[0]), "putback": lambda: putback(args[0], args[1]),
            "clean": lambda: clean(args[0])}[cmd]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
'@
$wsmStandin = @'
using System; using System.Diagnostics; using System.IO; using System.Text; using System.Threading;
// The list's stand-ins, one program under four names (bin\git.exe, zoxide.exe, fzf.exe, workload.exe).
// Each finds the scratch directory from where it is, records what it was given in work\calls, and
// starts nothing. fzf has no terminal and reads no keys: work\fzf-mode says what it answers (line 1:
// pick, cancel or replace; line 2: a project's label), as the Linux stand-in does.
public static class Standin {
  static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);
  static string Self() { return System.Reflection.Assembly.GetEntryAssembly().Location; }
  static void Note(string root, string line) { File.AppendAllText(Path.Combine(root, "work", "calls"), line + "\n", Utf8); }
  static void Out(string text) { byte[] b = Utf8.GetBytes(text); using (Stream o = Console.OpenStandardOutput()) { o.Write(b, 0, b.Length); o.Flush(); } }
  public static int Main(string[] args) {
    string root = Path.GetDirectoryName(Path.GetDirectoryName(Self()));
    string name = Path.GetFileNameWithoutExtension(Self()).ToLowerInvariant();
    StringBuilder said = new StringBuilder(name + ":"); foreach (string a in args) said.Append(" [").Append(a).Append("]");
    if (name == "git") {
      Note(root, said.ToString());
      if (args.Length == 4 && args[0] == "-C" && args[2] == "status" && args[3] == "--porcelain") {
        string f = Path.Combine(args[1], ".git", "wsm-status");
        string s = File.Exists(f) ? File.ReadAllText(f, Utf8).Trim() : "";
        if (s == "dirty") Out(" M notes.txt\n");
        if (s == "fails") { Console.Error.WriteLine("fatal: the stand-in git was told to fail here"); return 128; }
        return 0;
      }
      Console.Error.WriteLine("git (stand-in): only -C DIR status --porcelain is answered"); return 1;
    }
    if (name == "zoxide") {
      Note(root, said.ToString());
      if (args.Length == 3 && args[0] == "query" && args[1] == "--list" && args[2] == "--score") { Out(File.ReadAllText(Path.Combine(root, "work", "zoxide-answer"), Utf8)); return 0; }
      return 1;
    }
    if (name == "fzf") {
      string[] mode = File.ReadAllLines(Path.Combine(root, "work", "fzf-mode"), Utf8);
      string how = mode.Length > 0 ? mode[0] : "", label = mode.Length > 1 ? mode[1] : "";
      string input; using (StreamReader r = new StreamReader(Console.OpenStandardInput(), Utf8)) input = r.ReadToEnd();
      int n = 0; string answer = null;
      foreach (string raw in input.Split('\n')) {
        if (raw.Length == 0) continue;
        n++; string line = raw.TrimEnd('\r');
        if (answer == null && label.Length > 0 && line.Contains("\t" + label + "  ")) answer = line;
      }
      if (how == "cancel") { Note(root, "fzf: given " + n + " rows; cancelled, as Esc does (exit 130)"); return 130; }
      if (how != "pick" && how != "replace") { Note(root, "fzf: given " + n + " rows; no mode, nothing answered"); return 2; }
      if (answer == null) { Note(root, "fzf: given " + n + " rows; none is " + label); return 1; }
      if (how == "replace") {   // that project's directory under this stand-in's own scratch directory
        bool plain = label.Length > 0; foreach (char c in label) { if (c < 'a' || c > 'z') plain = false; }
        if (!plain) { Console.Error.WriteLine("fzf (stand-in): refused: not a project of the world"); return 2; }
        string target = Path.Combine(root, "work", "projects", label);
        Directory.Move(target, target + ".wsm-aside"); Directory.CreateDirectory(target);
        Note(root, "fzf: set " + target + " aside and made a new, empty directory in its place");
      }
      Note(root, "fzf: given " + n + " rows; answered the row [" + answer + "]");
      Out(answer + "\n"); return 0;
    }
    if (name == "workload") {
      Note(root, "workload: started, pid " + Process.GetCurrentProcess().Id + "; it ends by itself in 15 s");
      Thread.Sleep(15000); return 0;
    }
    Note(root, said + " (not a name this stand-in answers to; nothing done)"); return 2;
  }
}
'@
function wsm-h { & $wsmPy -I "$WSM\work\wsm.py" @args }   # the list's helper, run by the pinned Python by its path
function wsm-parts { @($WSM, "$WSM\bin", "$WSM\state", "$WSM\cfg", "$WSM\work", "$WSM\home", "$WSM\tmp") }
function wsm-filelist { @("$WSM\bin\git.exe", "$WSM\bin\zoxide.exe", "$WSM\bin\fzf.exe", "$WSM\bin\workload.exe", "$WSM\work\standin.exe", $WSB) }
function wsm-ready {   # exactly one Boolean; the diagnostic goes to the host, never to the output
    $ok = $false
    try {
        if ($wsmOk -and $WSM -and $wsmIds -and $wsmFiles -and $wsmPy -and
            (Get-FileHash -LiteralPath "$WSM\work\wsm.py" -Algorithm SHA256 -ErrorAction Stop).Hash -eq $wsmPySha) {
            $ids = (wsm-h ids @(wsm-parts) | Out-String).Trim(); $idsOk = $LASTEXITCODE -eq 0 -and $ids -eq $wsmIds
            $files = (wsm-h files @(wsm-filelist) | Out-String).Trim(); $filesOk = $LASTEXITCODE -eq 0 -and $files -eq $wsmFiles
            $here = (Get-Location).ProviderPath
            $hereId = (wsm-h ids $here | Out-String).Trim(); $workId = (wsm-h ids "$WSM\work" | Out-String).Trim()
            $hereOk = $hereId -and $hereId -eq $workId   # the same directory, however Windows spells it
            $leaks = (wsm-h leaks | Out-String).Trim(); $leaksOk = $LASTEXITCODE -eq 0
            if (-not $leaksOk) { Write-Host $leaks }
            $envOk = $env:USERPROFILE -eq "$WSM\home" -and $env:WS_STATE_DIR -eq "$WSM\state" -and $env:WS_CONFIG_DIR -eq "$WSM\cfg" -and
                $env:TEMP -eq "$WSM\tmp" -and $env:TMP -eq "$WSM\tmp" -and $env:PATH -eq "$WSM\bin;$env:SystemRoot\System32"
            $standinsOk = $true
            foreach ($n in 'git', 'zoxide', 'fzf', 'workload') {
                if ((Get-Command $n -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source -ne "$WSM\bin\$n.exe") { $standinsOk = $false } }
            $noneOk = -not (Get-Command hc, herdr-core, zellij, pueue, mise -CommandType Application -ErrorAction SilentlyContinue)
            # Where Windows looks before PATH: the starting program's directory, the system and Windows
            # directories, and (for some callers) the working directory.
            $extra = @(foreach ($d in (Split-Path -Parent $WSB), [Environment]::SystemDirectory, "$env:SystemRoot\System", $env:SystemRoot, $here) {
                foreach ($n in 'git', 'zoxide', 'fzf', 'workload', 'hc', 'herdr-core', 'zellij', 'pueue', 'mise') { foreach ($e in '.exe', '.com', '.bat', '.cmd', '') {
                    if (Test-Path -LiteralPath (Join-Path $d "$n$e")) { Join-Path $d "$n$e" } } } })
            if ($extra) { Write-Host "found where Windows looks before PATH: $($extra -join ', ')" }
            $ok = [bool]($idsOk -and $filesOk -and $hereOk -and $leaksOk -and $envOk -and $standinsOk -and $noneOk -and $extra.Count -eq 0)
        }
    } catch { $ok = $false }
    if (-not $ok) { Write-Host 'STOP: the scratch setup is not in place; exit this shell' }
    return $ok
}
function wsm-calls {   # what the stand-ins were given since last asked, then forget it (F)
    $f = "$WSM\work\calls"
    if (-not (Test-Path -LiteralPath $f)) { return '(no calls)' }
    try { Get-Content -LiteralPath $f -Encoding utf8 -ErrorAction Stop; [IO.File]::WriteAllText($f, '') } catch { "NOT READ: $f" }
}
function wsm-setup {
    if ($WSM) { 'STOP: setup has already run in this shell; exit it and start again'; return }
    $script:wsmOk = $false
    try {
        if (-not $wsmStart -or -not $wsmProdState -or -not $wsmProdCfg) { throw 'the production directories were not worked out: start pwsh from a file-system location' }
        "started from: $wsmStart"
        "production state: $wsmProdState"; "production configuration: $wsmProdCfg"
        $i = Get-Item -LiteralPath $WSB -Force -ErrorAction Stop
        if ($i.PSIsContainer -or ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "the active ws is not a plain file: $WSB" }
        $script:wsbSha = (Get-FileHash -LiteralPath $WSB -Algorithm SHA256 -ErrorAction Stop).Hash.ToLower()
        if ($wsbSha -ne $wsmReleased) { throw "$WSB is not the released ws 0.1.19 (SHA-256 $wsbSha); nothing was started" }
        $v = & $WSB --version
        if ($LASTEXITCODE -ne 0 -or $v -notlike 'ws 0.1.19 *') { throw "$WSB does not answer as 0.1.19: $v" }
        "binary: $v, SHA-256 $wsbSha, the released one ($WSB)"
        $script:wsmPy = (mise -C $env:USERPROFILE which python | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or -not $wsmPy -or -not (Test-Path -LiteralPath $wsmPy -PathType Leaf)) { throw "the pinned Python was not found: $wsmPy" }
        & $wsmPy -I -c 'import sys; assert sys.version_info >= (3, 12)'
        if ($LASTEXITCODE -ne 0) { throw "the pinned Python does not run: $wsmPy" }
        $script:WSM = Join-Path $env:TEMP ('ws-manual-0119-' + [guid]::NewGuid().ToString('N'))
        $made = New-Item -ItemType Directory -Path $WSM -ErrorAction Stop
        if ($made.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $WSM -Force -ErrorAction Stop).Count -ne 0) { throw "$WSM is not a new, empty, plain directory" }
        foreach ($p in 'bin', 'state', 'cfg', 'work', 'home', 'tmp') { $null = New-Item -ItemType Directory -Path "$WSM\$p" -ErrorAction Stop }   # (F)
        [IO.File]::WriteAllText("$WSM\work\wsm.py", $wsmHelper)                                                                    # (F)
        $script:wsmPySha = (Get-FileHash -LiteralPath "$WSM\work\wsm.py" -Algorithm SHA256 -ErrorAction Stop).Hash
        wsm-h made $WSM . bin state cfg work home tmp; if ($LASTEXITCODE -ne 0) { throw 'the scratch directories could not be recorded' }   # (F)
        $script:wsmIds = (wsm-h ids @(wsm-parts) | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $wsmIds) { throw 'a part of the scratch directory is not a plain directory' }
        $script:wsmFpState = (wsm-h fp $wsmProdState | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production state could not be fingerprinted: $wsmFpState" }
        $script:wsmFpCfg = (wsm-h fp $wsmProdCfg | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production configuration could not be fingerprinted: $wsmFpCfg" }
        "production state, before: $wsmFpState"; "production configuration, before: $wsmFpCfg"
        # (F) The stand-in, a fixed text, built by Windows PowerShell 5.1 (whose Add-Type writes a console
        # program); its two paths reach that shell as variables, never inside its command.
        [IO.File]::WriteAllText("$WSM\work\standin.cs", $wsmStandin)
        $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $keep = $env:PSModulePath
        try {
            $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
            $env:WSM_CS_SOURCE = "$WSM\work\standin.cs"; $env:WSM_CS_OUTPUT = "$WSM\work\standin.exe"
            $said = & $ps51 -NoProfile -NonInteractive -Command 'Add-Type -Path $env:WSM_CS_SOURCE -OutputAssembly $env:WSM_CS_OUTPUT -OutputType ConsoleApplication' 2>&1
        } finally { $env:PSModulePath = $keep; Remove-Item Env:\WSM_CS_SOURCE, Env:\WSM_CS_OUTPUT -ErrorAction SilentlyContinue }
        if (-not (Test-Path -LiteralPath "$WSM\work\standin.exe" -PathType Leaf)) { throw "the stand-in was not built: $said" }
        foreach ($n in 'git', 'zoxide', 'fzf', 'workload') { Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\bin\$n.exe" -ErrorAction Stop }
        wsm-h made $WSM bin/git.exe bin/zoxide.exe bin/fzf.exe bin/workload.exe work/standin.cs work/standin.exe work/wsm.py; if ($LASTEXITCODE -ne 0) { throw 'the stand-ins could not be recorded' }   # (F)
        wsm-h world $WSM; if ($LASTEXITCODE -ne 0) { throw 'the scratch world could not be made' }   # (F)
        $script:wsmFiles = (wsm-h files @(wsm-filelist) | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $wsmFiles) { throw 'a stand-in or ws is not a plain file' }
        Set-Location -LiteralPath "$WSM\work" -ErrorAction Stop   # (Windows may spell it differently: long names for short ones)
        $hereId = (wsm-h ids (Get-Location).ProviderPath | Out-String).Trim()
        if (-not $hereId -or $hereId -ne (wsm-h ids "$WSM\work" | Out-String).Trim()) { throw 'the working directory is not the scratch one' }
        if ((wsm-h ids @(wsm-parts) | Out-String).Trim() -ne $wsmIds) { throw 'the scratch directory changed during setup' }
        # Only now, in this child shell: inherited settings removed, the overrides set.
        foreach ($n in @(Get-ChildItem Env: | Where-Object { $_.Name -match '^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_|HC_|HERDR|ZELLIJ|_ZO_|FZF_|GIT_|WEZTERM_|WS_)' -or $_.Name -in 'WT_SESSION', 'PROJECT_ROOT', 'VISUAL', 'EDITOR' } | ForEach-Object Name)) {
            Remove-Item -LiteralPath "Env:\$n" -ErrorAction Stop }
        $env:USERPROFILE = "$WSM\home"; $env:WS_STATE_DIR = "$WSM\state"; $env:WS_CONFIG_DIR = "$WSM\cfg"
        $env:TEMP = "$WSM\tmp"; $env:TMP = "$WSM\tmp"; $env:PATH = "$WSM\bin;$env:SystemRoot\System32"
        $script:wsmOk = $true
    } catch { "STOP: $_"; return }
    if (wsm-ready) { "ready: scratch $WSM" } else { $script:wsmOk = $false; 'STOP: setup did not hold; exit this shell' }
}
```

### 1. Set up (F)

```powershell
wsm-setup
```

Expect `started from: …`, the two production directories (absolute), `binary: ws 0.1.19
(7c4966da4756), SHA-256 3cdf4d0f…, the released one (…)`, the two production fingerprints, the
`world:` line, then `ready: …`. Anything else ends with `STOP`: nothing has been changed
outside the scratch directory. If setup had made one (`$WSM` names it), step 13's cleanup
removes what it made there, or refuses if it cannot tell; then run `exit`.

### 2. `--list` and `--json`, in order of activity (P)

```powershell
if (wsm-ready) { & $WSB resume --list; "exit: $LASTEXITCODE"; & $WSB resume --json > "$WSM\work\out.json"; "exit: $LASTEXITCODE"; wsm-h rows "$WSM\work\out.json" gamma alpha beta delta; wsm-calls }
```

As on WSL: gamma's git line (twice), the four lines in the order gamma, alpha, beta, delta
(`main?`, `main`, `main*`, `main`; gamma's failed run), `exit: 0` twice, the members of 0.1.19,
`order: gamma, alpha, beta, delta: as expected`, and only the stand-ins' calls (`zoxide` and
four `git`, for each run).

### 3. A note, written and read back (F)(P)

```powershell
if (wsm-ready) { & $WSB resume alpha --note 'Next: reproduce the flaky test'; "exit: $LASTEXITCODE"; & $WSB resume --list; "exit: $LASTEXITCODE"; wsm-h count "$WSM\state\notes" }
```

Expect `Note saved for alpha`, `exit: 0`, the list with alpha first and its line ending `Next:
reproduce the flaky test`, `exit: 0`, and `…\state\notes holds 1: 'alpha-…….txt'`.

### 4. A damaged registry: the note refused, nothing written (F)(P)

```powershell
if (wsm-ready) {
    $go = $false
    try {
        $null = New-Item -ItemType Directory -Path "$WSM\work\dstate" -ErrorAction Stop
        wsm-h made $WSM work/dstate; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        [IO.File]::WriteAllText("$WSM\work\dstate\workspaces.json", '{"version": 1, "workspaces": {' + "`n")
        wsm-h made $WSM work/dstate/workspaces.json; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        $a = (wsm-h fp "$WSM\work\dstate" | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw $a }
        $go = $true
    } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        try { $env:WS_STATE_DIR = "$WSM\work\dstate"
              & $WSB resume beta --note 'never written'; "exit: $LASTEXITCODE"
              $null = & $WSB resume --list; "exit: $LASTEXITCODE" } finally { $env:WS_STATE_DIR = "$WSM\state" }
        $b = (wsm-h fp "$WSM\work\dstate" | Out-String).Trim()
        if ($LASTEXITCODE -eq 0 -and $b -eq $a) { "nothing written: $b" } else { "NOT shown to be unchanged: $a, then $b" }
    }
}
```

Expect the refusal naming `…\work\dstate\workspaces.json` (`is not one this program rewrites
(…) … Nothing was written`), `exit: 1`; the listing's `the workspace registry (…) is not used`,
`exit: 0`; and `nothing written: …`.

### 5. A state directory that is a junction, used where it leads (F)(P)

```powershell
if (wsm-ready) {
    $go = $false
    try {
        $null = New-Item -ItemType Directory -Path "$WSM\work\lstate-target" -ErrorAction Stop
        wsm-h made $WSM work/lstate-target; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        $j = New-Item -ItemType Junction -Path "$WSM\work\lstate" -Target "$WSM\work\lstate-target" -ErrorAction Stop
        if ($j.LinkType -ne 'Junction') { throw 'the junction was not made' }
        wsm-h made $WSM work/lstate; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        $a = (wsm-h fp "$WSM\state" | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw $a }
        $go = $true
    } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        try { $env:WS_STATE_DIR = "$WSM\work\lstate"
              & $WSB resume gamma --note 'written through a junction'; "exit: $LASTEXITCODE"
              & $WSB resume --json > "$WSM\work\out.json"; "exit: $LASTEXITCODE" } finally { $env:WS_STATE_DIR = "$WSM\state" }
        wsm-h rows "$WSM\work\out.json"
        $l = Get-Item -LiteralPath "$WSM\work\lstate" -Force; "still a $($l.LinkType), to $($l.Target)"
        wsm-h count "$WSM\work\lstate-target"
        $b = (wsm-h fp "$WSM\state" | Out-String).Trim()
        if ($b -eq $a) { 'the scratch state directory itself: unchanged' } else { "NOT shown to be unchanged: $WSM\state" }
    }
}
```

Expect `Note saved for gamma`, `exit: 0`, then `exit: 0` and four rows with gamma first, its
`opened` now and `note="written through a junction"`; `still a Junction, to
…\work\lstate-target`; `…\work\lstate-target holds 2: 'notes', 'workspaces.json'`; and `the
scratch state directory itself: unchanged`.

### 6. A notes directory that is a junction: refused, nothing written through it (F)(P)

```powershell
if (wsm-ready) {
    $go = $false
    try {
        $null = New-Item -ItemType Directory -Path "$WSM\work\nstate", "$WSM\work\notes-target" -ErrorAction Stop
        wsm-h made $WSM work/nstate work/notes-target; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        $j = New-Item -ItemType Junction -Path "$WSM\work\nstate\notes" -Target "$WSM\work\notes-target" -ErrorAction Stop
        if ($j.LinkType -ne 'Junction') { throw 'the junction was not made' }
        wsm-h made $WSM work/nstate/notes; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        $a = (wsm-h fp "$WSM\work\nstate" | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw $a }
        $go = $true
    } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        try { $env:WS_STATE_DIR = "$WSM\work\nstate"
              & $WSB resume alpha --note 'not through a junction'; "exit: $LASTEXITCODE"
              & $WSB resume --json > "$WSM\work\out.json"; "exit: $LASTEXITCODE" } finally { $env:WS_STATE_DIR = "$WSM\state" }
        $b = (wsm-h fp "$WSM\work\nstate" | Out-String).Trim(); $t = (wsm-h count "$WSM\work\notes-target" | Out-String).Trim()
        if ($b -eq $a -and $t -like '* holds 0') { 'nothing written: the junction, the directory it leads to (empty) and that state directory are as they were' } else { "NOT shown to be unchanged: $t" }
    }
}
```

Expect `ws: the notes directory (…\work\nstate\notes) is a link, a junction or another reparse
point: a note is not written through one. Nothing was written`, `exit: 1`; then `ws resume: the
notes directory (…) is not read: it is a link, a junction or another reparse point, which is not
followed; the projects are listed without their notes`, `exit: 0`; and `nothing written: …`.

### 7. The picker: exactly the row picked, and the `--cd` hand-back (F)(P)

The stand-in picker answers delta's row. `WS_OUT` names the file `ws` hands the directory back
in, as the shell's `ws` function does; this step reads it as that function would.

```powershell
if (wsm-ready) {
    $go = $false
    try { [IO.File]::WriteAllText("$WSM\work\fzf-mode", "pick`ndelta`n"); [IO.File]::WriteAllText("$WSM\work\handback", ''); $null = wsm-calls; $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        try { $env:WS_OUT = "$WSM\work\handback"; & $WSB resume --cd; "exit: $LASTEXITCODE" } finally { Remove-Item Env:\WS_OUT -ErrorAction SilentlyContinue }
        wsm-calls
        wsm-h handback "$WSM\work\handback" "$WSM\work\zox\delta"
        if ($LASTEXITCODE -eq 0) {
            $k, $d = [IO.File]::ReadAllText("$WSM\work\handback").TrimEnd("`n") -split "`t", 2
            "this shell, before: $((Get-Location).ProviderPath)"
            Set-Location -LiteralPath $d; "this shell, after the hand-back: $((Get-Location).ProviderPath)"
            Set-Location -LiteralPath "$WSM\work"; "this shell, back: $((Get-Location).ProviderPath)"
        }
    }
}
```

Expect `delta: …\work\zox\delta  (no kept sessions on Windows; this shell is now in the
project)` and `exit: 0`; the calls: zoxide, four git, then `fzf: given 4 rows; answered the row
[3<tab>delta  main  …]` (the console shows the tab as spaces); one `cd` asked and `exactly one
request, cd to …\work\zox\delta: as expected`; then this shell's directory: `work`, then delta,
then `work` again. (`ws` names the projects by their long path, even where your `TEMP` is
spelled with a short (8.3) name such as `NAME~1.ABC`; the checks compare directories, not
spellings.)

### 8. The picker cancelled: nothing opened, nothing recorded (F)(P)

```powershell
if (wsm-ready) {
    $go = $false
    try { [IO.File]::WriteAllText("$WSM\work\fzf-mode", "cancel`n"); [IO.File]::WriteAllText("$WSM\work\handback", ''); $null = wsm-calls; $a = (wsm-h fp "$WSM\state" | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw $a }; $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        try { $env:WS_OUT = "$WSM\work\handback"; & $WSB resume --cd; "exit: $LASTEXITCODE" } finally { Remove-Item Env:\WS_OUT -ErrorAction SilentlyContinue }
        wsm-calls; wsm-h handback "$WSM\work\handback" -
        $b = (wsm-h fp "$WSM\state" | Out-String).Trim(); if ($b -eq $a) { 'the scratch state: unchanged' } else { "NOT shown to be unchanged: $WSM\state" }
    }
}
```

Expect `exit: 0`, the calls ending `fzf: given 4 rows; cancelled, as Esc does (exit 130)`,
`nothing was asked of the shell`, and `the scratch state: unchanged`.

### 9. The picked directory replaced before the answer: refused (F)(P)

```powershell
if (wsm-ready) {
    $go = $false
    try { [IO.File]::WriteAllText("$WSM\work\fzf-mode", "replace`nbeta`n"); [IO.File]::WriteAllText("$WSM\work\handback", ''); $null = wsm-calls; $a = (wsm-h fp "$WSM\state" | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw $a }; $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        try { $env:WS_OUT = "$WSM\work\handback"; & $WSB resume --cd; "exit: $LASTEXITCODE" } finally { Remove-Item Env:\WS_OUT -ErrorAction SilentlyContinue }
        wsm-calls; wsm-h handback "$WSM\work\handback" -
        $b = (wsm-h fp "$WSM\state" | Out-String).Trim(); if ($b -eq $a) { 'the scratch state: unchanged' } else { "NOT shown to be unchanged: $WSM\state" }
        wsm-h putback $WSM work/projects/beta
    }
}
```

Expect `ws: …\work\projects\beta is not the directory that was listed: another directory (or a
link to one) has taken its place since; nothing was opened` and `exit: 1`; the calls ending
`fzf: set …\work\projects\beta aside and made a new, empty directory in its place` and the
answered row; `nothing was asked of the shell`; `the scratch state: unchanged`; and `put back:
work/projects/beta, the directory setup made`.

### 10. A verified supervisor while a bounded run lasts; older records (F)(P)(W)

`ws runs start` runs the workload in alpha (it ends by itself after 15 seconds); the workload
is also started alone, and the list writes two records as 0.1.18 and before wrote them.

```powershell
if (wsm-ready) {
    $go = $false
    try { if ($wsmRun) { throw 'this step has run already' }; [IO.File]::WriteAllText("$WSM\work\run.out", ''); [IO.File]::WriteAllText("$WSM\work\run.err", ''); $null = wsm-calls; $go = $true } catch { "STOP: preparing this step failed ($_); nothing was started" }
    if ($go) {
        $wsmRun = Start-Process -FilePath $WSB -ArgumentList 'runs start --label wsm-verified -- workload' -WorkingDirectory "$WSM\work\projects\alpha" -NoNewWindow -PassThru -RedirectStandardOutput "$WSM\work\run.out" -RedirectStandardError "$WSM\work\run.err"
        $null = $wsmRun.Handle   # held from here on: its status is read through it, and its number cannot be reused meanwhile
        $wsmBare = Start-Process -FilePath "$WSM\bin\workload.exe" -NoNewWindow -PassThru
        $null = $wsmBare.Handle
        $wsmRunId = (wsm-h runid "$WSM\work\run.out" | Out-String).Trim()
        if ($LASTEXITCODE -eq 0) { wsm-h made $WSM "state/runs/$wsmRunId" }
        if ($LASTEXITCODE -eq 0) { wsm-h legacy $WSM $wsmRunId $wsmBare.Id }
        if ($wsmRunId -and $LASTEXITCODE -eq 0) {
            if ($wsmRun.HasExited -or $wsmBare.HasExited) { 'NOT VERIFIED: a workload ended before its identity could be observed; nothing was asked about it' }
            else {
                $started = $wsmRun.StartTime.ToFileTimeUtc()
                wsm-h supervisor $WSM $wsmRunId $wsmRun.Id $started
                & $WSB resume --json > "$WSM\work\out.json"; "exit: $LASTEXITCODE"; wsm-h jobs "$WSM\work\out.json" alpha $wsmRunId 20261201-000000-000000-0000000000d1
                & $WSB runs list > "$WSM\work\out.txt"; "exit: $LASTEXITCODE"; Get-Content -LiteralPath "$WSM\work\out.txt"
                wsm-h statuses "$WSM\work\out.txt" "$wsmRunId=running" 20261201-000000-000000-0000000000d1=unverified 20261201-000000-000000-0000000000d2=unknown
                if ($wsmRun.HasExited -or $wsmBare.HasExited) { 'NOT VERIFIED: a workload ended during these questions; what is above is not an acceptance' }
                else { 'both workloads ran throughout these questions' }
            }
        } else { "STOP: the run's id or the older records could not be had; the workloads end by themselves in 15 s; then go on to step 11" }
    }
}
```

Expect `written, as before 0.1.19 …` naming the two records; `<run id>: pid <n>, supervisor
{"system": "windows", "start": …}: the ws this list started (its pid, creation time)`; `exit:
0` and `alpha: running ["<run id>"], unverified ["20261201-000000-000000-0000000000d1"]: as
expected`; `exit: 0` and the run list: the new run `running`, `…d2` `unknown`, `…d1`
`unverified`, then the world's three; `statuses: as expected`; and `both workloads ran
throughout these questions`. A `NOT VERIFIED` line means the timing went wrong (paste the block
at once); it is not an acceptance.

### 11. The bounded run completed (P)

```powershell
if (wsm-ready) {
    if (-not $wsmRun -or -not $wsmBare) { 'STOP: step 10 started nothing to wait for' }
    elseif (-not $wsmRun.WaitForExit(30000) -or -not $wsmBare.WaitForExit(30000)) { 'still running: wait a little, then run this step again' }
    else {
        "ws runs start: exit $($wsmRun.ExitCode)"; "the workload alone: exit $($wsmBare.ExitCode)"
        & $WSB runs list > "$WSM\work\out.txt"; "exit: $LASTEXITCODE"
        wsm-h statuses "$WSM\work\out.txt" "$wsmRunId=0" 20261201-000000-000000-0000000000d1=interrupted 20261201-000000-000000-0000000000d2=unknown
        & $WSB resume --json > "$WSM\work\out.json"; "exit: $LASTEXITCODE"; wsm-h jobs "$WSM\work\out.json" alpha - -
    }
}
```

This waits until both have ended (at most 15 seconds after step 10). Expect `ws runs start:
exit 0` and `the workload alone: exit 0`; `exit: 0`; the run `0`, `…d1` `interrupted`, `…d2`
`unknown`, and `statuses: as expected`; then `exit: 0` and `alpha: running [], unverified []:
as expected`.

### 12. Records kept; production state and configuration as they were

```powershell
if (wsm-ready) { wsm-h unchanged $WSM; $a = (wsm-h fp $wsmProdState | Out-String).Trim(); $ra = $LASTEXITCODE; $b = (wsm-h fp $wsmProdCfg | Out-String).Trim(); $rb = $LASTEXITCODE; "state, before: $wsmFpState"; "state, after:  $a"; "configuration, before: $wsmFpCfg"; "configuration, after:  $b"; if ($ra -eq 0 -and $rb -eq 0 -and $a -eq $wsmFpState -and $b -eq $wsmFpCfg) { 'production unchanged' } else { 'NOT shown to be unchanged' } }
```

Expect `the 5 run records the list wrote: as they were written`, then the fingerprints and
`production unchanged`.

### 13. Clean up, then leave the child shell

Paste, then run `wsm-cleanup`:

```powershell
function wsm-cleanup {   # out of the scratch directory first, to where you started; then the list's own cleanup
    if (-not $WSM -or -not $wsmPy) { 'nothing to clean in this shell'; return }
    foreach ($p in $wsmRun, $wsmBare) { if ($p -and -not $p.HasExited) { 'a workload of step 10 is still running; it ends by itself within 15 s: wait, then try again'; return } }
    # Where you started pwsh, if it is a directory outside the scratch directory and not a system one:
    # otherwise nothing is removed, and the scratch directory stays for you to look at.
    $here = try { if ($wsmStart) { Get-Item -LiteralPath $wsmStart -Force -ErrorAction Stop } } catch { $null }
    if (-not $here -or -not $here.PSIsContainer) { "REFUSED: no place to clean up from ($wsmStart); nothing was removed"; return }
    $full = [IO.Path]::GetFullPath($here.FullName).TrimEnd('\') + '\'
    $system = @($env:SystemRoot, $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:ProgramData, $WSM) | Where-Object { $_ } | ForEach-Object { [IO.Path]::GetFullPath($_).TrimEnd('\') + '\' }
    if ($full -eq [IO.Path]::GetPathRoot($full) -or @($system | Where-Object { $full.StartsWith($_, [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) {
        "REFUSED: $($here.FullName) is a drive's root, inside the scratch directory or a system directory; start pwsh from your own directory; nothing was removed"; return
    }
    $sha = try { (Get-FileHash -LiteralPath "$WSM\work\wsm.py" -Algorithm SHA256 -ErrorAction Stop).Hash } catch { $null }
    if (-not $wsmPySha -or $sha -ne $wsmPySha) { "REFUSED: the list's helper is not the one setup wrote; nothing was removed"; return }
    Set-Location -LiteralPath $here.FullName -ErrorAction Stop
    & $wsmPy -I "$WSM\work\wsm.py" clean $WSM
}
```

Expect `removed everything this list made`. Otherwise each line names what was kept and why, and
the list's record and helper are kept with it for you to look at: nothing the list did not make,
nothing in another's place and nothing it cannot name is removed, and nothing is removed
recursively. Cleanup works from the directory you started from; it refuses (removing nothing)
if that is inside the scratch directory or a system directory. Then:

```powershell
exit
```

Back in your usual terminal, `Get-Location` is where you started `pwsh`, and nothing there
changed: the child shell's environment and directories went with it.
