# Stage 2.6d (ws 0.1.20): the owner's manual acceptance

For the owner to perform after deployment, in an ordinary terminal: WSL (bash, in a child
shell) and Windows (PowerShell 7, in a child shell). Nothing here is run by an agent. It holds
the released 0.1.20 to the registry's lock in a scratch world of its own: the read-only commands
before anything is recorded, eight writers at once, notes written at once, the bounded refusal
while something else holds the lock, recovery after a holder that ended by itself and after one
that ended abruptly, the read-only commands again once everything is recorded, and production
untouched. No real herdr-core, zellij, git, zoxide, fzf or pueue is started, no workspace
session is asked about, attached to or created, and no terminal or tab is opened: every program
`ws` is let start is a stand-in that this list writes into its own scratch directory, and the
projects, registry, lock file and notes are the scratch world's own. Your own `mise` is asked
once, at setup and read only, where the pinned Python is (as in 2.6a and 2.6b); after that no
`mise` resolves. Run the steps once, in order. Each takes a few seconds, but step 5 (about 20
seconds: a 10-second refusal, then the holder's own end) and step 7 (about 3 seconds).

**How it is kept safe** (the 2.6b list's design, which you accepted, applied to the lock)

- **A child shell, its environment cleaned.** WSL: `env -i` starts it with only `HOME`, `USER`,
  `LOGNAME`, `TERM`, `LANG`, `TMPDIR`, `PATH=/usr/bin:/bin` and the list's own `WSM_*` values.
  Windows: setup removes from the child `pwsh` every `RESTIC_*`, `MISE_*`, `PC_*`, `RR_*`,
  `_RR_*`, `PUEUE_*`, `HC_*`, `HERDR*`, `ZELLIJ*`, `_ZO_*`, `FZF_*`, `GIT_*`, `WEZTERM_*` and
  `WS_*` variable and `WT_SESSION`, `PROJECT_ROOT`, `VISUAL` and `EDITOR`. No value is ever
  shown. Leaving the child shell (`exit`, or closing it) restores everything; nothing
  persistent is set.
- **The released binary, identified before it runs.** Setup compares the active `ws`'s SHA-256
  with the released 0.1.20's (WSL `dd8cf62b…`, Windows `127361de…`) before starting it at all,
  then asks its version. It is always started by its absolute path. On WSL step 0's command
  names it (`WSM_WS`, the active `~/.local/bin/ws`) and setup resolves that link.
- **Production first, read only, by `ws`'s own rules** (`core/paths.rs`), as in 2.6a and 2.6b:
  the state and configuration directories are worked out before anything changes and
  fingerprinted whole; links and reparse points are recorded and never followed; "unchanged"
  is said only when both fingerprints were collected and are equal. The production
  `workspaces.lock` (your own `ws` 0.1.20 makes it on its first write, and it stays) is recorded
  by its identity and size, never opened, so step 9 can say that this list made or replaced
  none there.
- **Fail-closed setup in a directory of its own** (`bin`, `state`, `cfg`, `work`, `home`, `tmp`):
  every write, directory and change of directory is checked, and any failure stops setup with
  nothing exported. The identities of the directories it makes, and the identity and SHA-256
  of every stand-in, the lock holder, the helper and `ws`, are recorded.
- **One guard before every step.** `wsm_ready` (Windows: `wsm-ready`) answers exactly one yes or
  no. It is yes only when the scratch directories, the stand-ins, the holder, the helper and
  `ws` are still the ones setup recorded (on WSL also `/usr/bin/flock` and `/usr/bin/timeout`);
  the working directory is the scratch `work`; every override is in place; `git`, `zoxide` and
  `fzf` resolve to the stand-ins and `hc`, `herdr-core`, `zellij`, `pueue` and `mise` to nothing
  (on Windows also: nothing of those eight names where Windows looks before `PATH`); no
  inherited setting is in the environment; and no process this list started is still running.
- **Stand-ins that start nothing, and fixed texts.** git answers only `-C DIR status
  --porcelain` (no changes), zoxide only `query --list --score` (it knows no directory). Each
  records what it was given in `work/calls`, one line a call, written so that calls at the same
  moment never mix (WSL: one append; Windows: an exclusive open, tried again for up to 5 s).
  Each stand-in, the holder and the helper is a fixed text written by setup (a quoted heredoc,
  a single-quoted here-string): no value is put into anything that runs; paths reach them as
  arguments, or they find them from where they are.
- **The picker is a stand-in, as in 2.6a and 2.6b.** It reads the rows `ws` gives it and
  answers nothing, with 130, as Esc does. It has no terminal and reads no keys; you press no key
  in any picker. (`ws open` offers a picker only when its input and output are a terminal: the
  step that runs it says `NOT VERIFIED` instead if they are not.)
- **The lock holders: the same lock `ws` takes, held for a bounded time, ending by themselves.**
  `ws` takes the lock with the standard library's `File::try_lock`: `flock(LOCK_EX | LOCK_NB)` on
  Linux, `LockFileEx` with `LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY` over bytes 0 to
  2^64−1 on Windows. WSL's holder is util-linux `flock`, by its absolute path: `/usr/bin/flock -x`
  takes `flock(2)`'s exclusive lock on the scratch lock file (the same kind, on another open of
  the same file, so each excludes the other), then runs the list's holder script, which says
  `held` and sleeps; with `-o` the script has no descriptor for the lock, which `flock` itself
  keeps until the script has ended. Windows' holder is the list's own stand-in program under the
  name `holder.exe`: it opens the scratch lock file shared for reading and writing (as `ws` opens
  it) and locks bytes 0 to 2^63−1 with `FileStream.Lock` (`LockFile`), a range that overlaps
  `ws`'s, so `ws` is told "lock violation", which it waits on. The holder opens only a lock file
  that is there (made by step 3's `ws`); it never makes one. Step 5's holder lets go by itself
  after 20 seconds (on Windows it unlocks and closes first). Step 7's ends abruptly after about 3
  seconds without letting go, so that the system releases the lock: on WSL `/usr/bin/timeout -s
  KILL 3` ends `flock` and what `flock` started (`timeout` signals only its own child and the
  process group it made for that child, never anything of yours); on Windows the holder ends its
  own process with `TerminateProcess` (exit 99), without unlocking or closing. (Not
  `Environment.FailFast`: that hands the end to Windows Error Reporting, which can write a report
  and event-log entries outside the scratch directory and can keep a dead process, and its lock,
  while it does.) Nothing in this list signals or stops a process by its number or its name;
  every process it starts ends by itself within a bound and is waited for in the step that
  started it.
- **Cleanup of what this list made, and of what `ws` is expected to write, nothing else.** As
  in 2.6b: it works from setup's record, every line checked; a recorded file is removed only
  while it is still the very one recorded (its identity and content); every directory above it
  must be one the list made, still as it was, or `ws`'s own `notes` (never a link). Of what `ws`
  writes, only its expected outputs are removed, by name: the registry, the lock file and the
  notes of the world's projects in the scratch state directory. Anything else (an unrelated
  file, a temporary file `ws` left, a replacement, a link) is kept and named; nothing is removed
  recursively; when anything is kept, the list's record and helper are kept too, and "removed
  everything" is said only when nothing was kept. Cleanup works from the directory you started
  from, and refuses if that is a system directory.

**Covered here:** with the released binary and stand-ins only: no lock file and no registry
after the read-only commands (`ws open --list`, `--names`, `ws resume --list`, `--json`, a
cancelled picker); eight `ws open --cd` started at the same moment, every one recorded; four
notes and an open of one project started at the same moment, the registry whole and the note
one writer's text, whole; a refusal after 10 seconds while another holds the lock, with its
exact message and the registry byte for byte as it was; the next open recorded at once after a
holder let go, and within the bound after a holder ended abruptly; the lock file made once,
empty, an ordinary file (0600 on Linux), the same file throughout; the read-only commands
changing nothing once everything is recorded; production unchanged, and no production lock file
made or replaced.

**Not covered here, and why:**

- **Two directories claiming one session name at once** (the plan's forms 2 and 3: a name given
  to another directory, a note left under another directory's name). A name is the project's
  label and 24 bits of a hash of its resolved path, so this needs two projects of one label whose
  hashes collide, or an entry something other than `ws` wrote. The automated tests hold it with
  the debug builds' seam, which a released binary does not have: T2 (a competing claim decided,
  never lost) and T11 (notes and opens for one name from two directories, both orders).
- **A `ws` stopped with Ctrl-Z while it holds the lock.** That needs a stopped process and a
  signal to resume it; the list signals nothing. The refusal's message names the case; holding
  is holding, so step 5's refusal is the same answer a stopped holder gets.
- **Network file systems and `/mnt/c`.** Out of scope (the owner's decision J10: local file
  systems are the supported target, and no network file-system experiment is made). The scratch
  directory is under your temporary directory, a local file system on both systems.
- **Writers of 0.1.19 and 0.1.20 at once.** Outside the lock's guarantee (an older `ws` takes no
  lock); one after the other is T15's (sequential interoperability).
- **A link, a directory or a pipe at the lock's path, a state directory re-pointed during a
  write, a file system that cannot lock, a busy writer's fairness.** `lock.rs`'s tests and T5,
  T6, T7, T8, T12 and T13: each needs a seam or a file system this list does not make.
- **Power loss.** Nothing beyond what the file system provides is claimed (plan G).

Legend: **(F)** writes files in the scratch directory, **(P)** starts processes (`ws` and the
stand-ins), **(H)** starts a bounded lock holder. Every step prints `PASS:` or `FAIL:` for each
check and ends with `step N: PASS` or `step N: FAIL`; `NOT VERIFIED` means a check could not be
made and is not an acceptance.

## WSL

### 0. A child shell, and its helpers

In your usual terminal (the production directories are worked out here, by `ws`'s rules, from
your shell's environment, and passed in with the place you start from and the active `ws`):

```sh
env -i HOME="$HOME" USER="$USER" LOGNAME="${LOGNAME:-$USER}" TERM="${TERM:-xterm-256color}" LANG=C.UTF-8 PATH=/usr/bin:/bin \
  TMPDIR="${TMPDIR:-/tmp}" WSM_START_DIR="$PWD" WSM_WS="$HOME/.local/bin/ws" \
  WSM_PROD_STATE="${WS_STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/workstation}" \
  WSM_PROD_CFG="${WS_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/workstation}" \
  bash --noprofile --norc
```

In that child shell, paste this block (it defines helpers and sets nothing up yet):

```bash
unset HISTFILE                         # this child shell keeps no history file
WSM_OK=0; WSM=; WSM_IDS=; WSM_FILES=; WSM_PY=; WSM_PY_SHA=; WSB=; WSB_SHA=; WSM_LOCK=; WSM_N=0; WSM_F=0; WSM_U=0
WSM_RELEASED=dd8cf62b601f28973f46e461324a1e1db12376a639e33fb404c06cb19c1f9c6f   # ws 0.1.20 for Linux, as released
WSM_LABELS='alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu'   # the world's twelve projects
wsm_abs() {     # a path as ws takes it: a relative one is under the place this list was started from
  case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s/%s\n' "$WSM_START_DIR" "$1" ;; esac
}
wsm_h() { "$WSM_PY" -I "$WSM/work/wsm.py" "$@"; }   # the list's helper, run by the pinned Python by its path
wsm_ids() { wsm_h ids "$WSM" "$WSM/bin" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp"; }
wsm_fileids() { wsm_h files "$WSM/bin/git" "$WSM/bin/zoxide" "$WSM/bin/fzf" "$WSM/work/holder" "$WSB" /usr/bin/flock /usr/bin/timeout; }
wsm_ready() {   # every step starts with it: its status is the answer; the diagnostic goes to stderr
  local ids files here work t ok=0
  hash -r
  if [ "${WSM_OK-}" = 1 ] && [ -n "${WSM-}" ] && [ -n "${WSM_IDS-}" ] && [ -n "${WSM_FILES-}" ] && [ -z "$(jobs -rp)" ] &&
    [ "$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64)" = "$WSM_PY_SHA" ] &&
    ids=$(wsm_ids) && [ "$ids" = "$WSM_IDS" ] && files=$(wsm_fileids) && [ "$files" = "$WSM_FILES" ] &&
    here=$(wsm_h ids .) && work=$(wsm_h ids "$WSM/work") && [ "$here" = "$work" ] && [ "$(pwd -P)" = "$WSM/work" ] &&
    [ "$HOME" = "$WSM/home" ] && [ "${WS_STATE_DIR-}" = "$WSM/state" ] && [ "${WS_CONFIG_DIR-}" = "$WSM/cfg" ] &&
    [ "${TMPDIR-}" = "$WSM/tmp" ] && [ "$PATH" = "$WSM/bin:/usr/bin:/bin" ] && wsm_h leaks >&2; then
    ok=1
    for t in git zoxide fzf; do [ "$(command -v "$t")" = "$WSM/bin/$t" ] || ok=0; done
    for t in hc herdr-core zellij pueue mise; do [ -z "$(command -v "$t")" ] || ok=0; done
  fi
  [ "$ok" = 1 ] && return 0
  echo "STOP: the scratch setup is not in place; exit this shell" >&2; return 1
}
wsm_pass() {    # one check: PASS when the status given is 0, else FAIL; counted for the step's verdict
  WSM_N=$((WSM_N + 1))
  if [ "$1" = 0 ]; then echo "PASS: $2"; else WSM_F=$((WSM_F + 1)); echo "FAIL: $2"; fi
}
wsm_verdict() {  # the step's verdict, from its checks; anything not verified is said with it
  local u=
  [ "$WSM_U" = 0 ] || u="; NOT VERIFIED: $WSM_U (see above)"
  if [ "$WSM_N" -gt 0 ] && [ "$WSM_F" = 0 ]; then echo "step $1: PASS (all $WSM_N checks)$u"
  else echo "step $1: FAIL ($WSM_F of $WSM_N checks failed)$u"; fi
}
wsm_us() { local t=${EPOCHREALTIME-}; t=${t//[.,]/}; printf '%s\n' "${t:-0}"; }   # now, in microseconds: bash's own clock, no program started
wsm_s() { printf '%d.%02d s' "$(($1 / 1000000))" "$(($1 % 1000000 / 10000))"; }      # microseconds, as seconds
wsm_alive() {   # a job of this (sub)shell is still running: bash's own job table, no signal, no /proc
  local p
  for p in $(jobs -rp); do [ "$p" = "$1" ] && return 0; done
  return 1
}
wsm_run() {     # ws with these arguments, its input empty, its output in work/out-NAME.txt and .err: says and returns its exit status
  local name=$1 c
  shift
  "$WSB" "$@" </dev/null >"$WSM/work/out-$name.txt" 2>"$WSM/work/out-$name.err"; c=$?
  echo "ws $*: exit $c"; return "$c"
}
wsm_readonly() {   # the read-only commands, each checked (P); $1: how many writers' note texts there may be
  local c fzf=0
  wsm_run list open --list; wsm_pass $? "ws open --list exits 0"
  wsm_run names open --names; wsm_pass $? "ws open --names exits 0"
  wsm_h names "$WSM/work/out-names.txt"; wsm_pass $? "ws open --names names the world's twelve projects"
  wsm_run rlist resume --list; wsm_pass $? "ws resume --list exits 0"
  wsm_run rjson resume --json; wsm_pass $? "ws resume --json exits 0"
  wsm_h rows "$WSM/work/out-rjson.txt" "$1"; wsm_pass $? "ws resume --json has one row for each project, and each note as it is"
  if [ -t 0 ] && [ -t 1 ]; then
    "$WSB" open; c=$?; echo "ws open (the stand-in picker answered as Esc does): exit $c"
    [ "$c" = 0 ]; wsm_pass $? "ws open with the picker cancelled exits 0"; fzf=1
  else
    WSM_U=$((WSM_U + 1))
    echo "NOT VERIFIED: this shell's input or output is not a terminal, so ws open offers no picker; the cancelled picker was not run"
  fi
  wsm_h calls "$WSM" "$fzf"; wsm_pass $? "the stand-ins were asked only what ws is expected to ask"
}
wsm_setup() {
  local v fv tv
  [ -z "${WSM-}" ] || { echo "STOP: setup has already run in this shell; exit it and start again"; return 1; }
  WSM_OK=0
  case "${WSM_START_DIR-}" in /*) ;; *) echo "STOP: start this child shell with the command in step 0"; return 1 ;; esac
  case "${WSM_WS-}" in /*) ;; *) echo "STOP: start this child shell with the command in step 0 (WSM_WS)"; return 1 ;; esac
  [ -n "${WSM_PROD_STATE-}" ] && [ -n "${WSM_PROD_CFG-}" ] || { echo "STOP: start this child shell with the command in step 0"; return 1; }
  [ -n "${EPOCHREALTIME-}" ] || { echo "STOP: this bash has no EPOCHREALTIME (bash 5 or later), which times the waits"; return 1; }
  WSM_PROD_STATE=$(wsm_abs "$WSM_PROD_STATE"); WSM_PROD_CFG=$(wsm_abs "$WSM_PROD_CFG")
  echo "started from: $WSM_START_DIR"
  echo "production state: $WSM_PROD_STATE"; echo "production configuration: $WSM_PROD_CFG"
  WSB=$(/usr/bin/readlink -f -- "$WSM_WS") && [ -f "$WSB" ] && [ ! -L "$WSB" ] || { WSB=; echo "STOP: the active ws ($WSM_WS) cannot be resolved"; return 1; }
  WSB_SHA=$(/usr/bin/sha256sum <"$WSB" | /usr/bin/cut -c1-64) && [ "$WSB_SHA" = "$WSM_RELEASED" ] ||
    { echo "STOP: $WSB is not the released ws 0.1.20 (SHA-256 ${WSB_SHA:-not read}); nothing was started"; return 1; }
  v=$("$WSB" --version </dev/null) && case "$v" in "ws 0.1.20 "*) ;; *) false ;; esac ||
    { echo "STOP: $WSB does not answer as 0.1.20: $v"; return 1; }
  echo "binary: $v, SHA-256 $WSB_SHA, the released one ($WSB)"
  fv=$(/usr/bin/flock --version </dev/null) && case "$fv" in *util-linux*) ;; *) false ;; esac ||
    { echo "STOP: /usr/bin/flock is not util-linux's flock: $fv"; return 1; }
  tv=$(/usr/bin/timeout --version </dev/null) && case "$tv" in *coreutils*) ;; *) false ;; esac ||
    { echo "STOP: /usr/bin/timeout is not coreutils' timeout"; return 1; }
  echo "lock holders: $fv; ${tv%%$'\n'*}"
  WSM_PY=$("$HOME/.local/bin/mise" -C "$HOME" which python </dev/null) && WSM_PY=$(/usr/bin/readlink -f -- "$WSM_PY") && [ -f "$WSM_PY" ] &&
    "$WSM_PY" -I -c 'import sys; assert sys.version_info >= (3, 12)' || { echo "STOP: the pinned Python is not usable: $WSM_PY"; return 1; }
  WSM=$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/ws-manual-0120.XXXXXX") && [ -n "$WSM" ] || { WSM=; echo "STOP: mktemp failed"; return 1; }
  if [ -L "$WSM" ] || [ ! -d "$WSM" ] || [ ! -O "$WSM" ] || [ -n "$(ls -A -- "$WSM")" ] ||
    [ "$(cd -- "$WSM" && pwd -P)" != "$WSM" ]; then echo "STOP: $WSM is not a new, empty directory of yours"; return 1; fi
  /usr/bin/mkdir -- "$WSM/bin" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp" ||
    { echo "STOP: could not make the scratch directory's parts"; return 1; }                                    # (F)
  cat >"$WSM/work/wsm.py" <<'PY' || { echo "STOP: could not write the helper"; return 1; }                     # (F)
"""The stage 2.6d acceptance list's helper (written into its scratch directory by setup, run by
the pinned Python by its path). It starts no program but coreutils `stat` (Linux, for a birth
time), signals no process, and never prints an environment variable's value. It writes only
inside the scratch directory: `made` (the list's record of what it made), `world`, `calls`
(which empties the stand-ins' log once it is read) and `clean` (which removes only what the
list made and what ws is expected to write there).

  ids PATH...              identities of plain directories (not a link or reparse point), or exit 1
  files PATH...            identity, size and SHA-256 of plain files (not a link or reparse point), or exit 1
  fp DIR                   a fingerprint of a whole directory (names, kinds, modes, contents; links and
                           reparse points recorded, never followed): "absent: DIR" only when it is not
                           there, "NOT COLLECTED: ..." and exit 1 for anything that could not be read
  stamp DIR                fp, with every entry's identity, size and modification time as well
  lockid DIR               DIR's workspaces.lock as it is, never followed or opened: absent, or its
                           kind, identity and size
  leaks                    the names of inherited settings (never their values); exit 1 if any
  count DIR                what DIR holds, by name; exit 1 if it cannot be listed
  made ROOT REL...         record that the list made these (plain directories, plain files, links);
                           each REL a confined relative path under the scratch directory's parts
  world ROOT               make the scratch world: twelve projects under work/projects, projects.toml
                           naming that root, and the stand-ins' empty log
  calls ROOT [FZF]         what the stand-ins were asked since last asked, summed up; exit 1 if anything
                           else was asked (or the picker not exactly FZF times); then their log is emptied
  waitfor FILE SECONDS     wait (every 20 ms) for FILE to be there, at most SECONDS
  notetext N               the text writer N leaves as iota's note (letters, digits and hyphens only)
  names FILE               FILE (ws open --names) names exactly the world's twelve projects
  rows FILE N              FILE (ws resume --json) has one row for each of the world's projects; a note
                           only for iota, and then exactly one of the texts of writers 1..N
  registry ROOT LABEL...   the scratch registry, read whole by a JSON parser: exactly these projects
                           recorded, each under a name of its own label
  note ROOT LABEL N        LABEL's one note is exactly one of the texts of writers 1..N, whole, under
                           the name the registry records for LABEL (0600 on Linux)
  tidy ROOT                the scratch state holds only what ws writes there: no temporary file
  lockfile ROOT [FILES]    the scratch lock file is an ordinary file, empty (0600 on Linux); with FILES
                           (what `files` said of it once), still that very file
  refusal FILE ROOT        FILE holds exactly ws's refusal after 10 s of waiting for the scratch lock
  clean ROOT [dry]         remove what the list made (each recorded entry only while it is still the
                           one recorded) and the outputs ws is expected to write, by their names;
                           anything else is kept and named, and so are the record and this helper
                           whenever anything is kept; with dry, nothing is removed: what would be is said
"""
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
LABELS = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu"]
PARTS = ["bin", "state", "cfg", "work", "home", "tmp"]
REL_PART = re.compile(r"^[A-Za-z0-9._-]+$")
LAST = ["work/made", "work/wsm.py"]  # the record, then this helper (kept whenever anything else is kept)
STATE_FILES = ("workspaces.json", "workspaces.lock")  # what ws writes in the state directory, by name
NOTE_NAME = re.compile(r"^(" + "|".join(LABELS) + r")-[0-9a-f]{6}\.txt$")  # a note ws writes for a world's project
WORK_OUTPUT = re.compile(r"^(calls|(out|held)-[a-z0-9-]+(\.(txt|err))?)$")  # the steps' outputs in work, by name
SETTINGS = re.compile(r"^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_|HC_|HERDR|ZELLIJ|_ZO_|FZF_|GIT_|WEZTERM_)", re.I)
NAMED = {"WT_SESSION", "PROJECT_ROOT", "VISUAL", "EDITOR"}
ALLOWED_WS = {"WS_STATE_DIR", "WS_CONFIG_DIR"}
EMPTY = hashlib.sha256(b"").hexdigest()
REFUSAL = ("ws: another ws has been updating the workspace registry for 10 s: it holds the lock file {}. "
           "Nothing was changed; try again. A ws that was stopped (Ctrl-Z) holds it until it is resumed or ended")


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
    if stat.S_ISREG(st.st_mode) and st.st_size == 0:
        return EMPTY  # never opened: on Windows a held lock file's bytes cannot be read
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


def same_dir(a, b):
    try:
        return os.path.samefile(a, b)
    except OSError:
        return False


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


def tree(store, strict):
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
        more = (ident(full, st), st.st_size, st.st_mtime_ns) if strict else ()
        if k == "dir":
            rows.append(("dir", rel, oct(stat.S_IMODE(st.st_mode)), attrs) + more)
            for name in sorted(os.listdir(full)):
                walk(os.path.join(rel, name))
        elif k == "file":
            rows.append(("file", rel, oct(stat.S_IMODE(st.st_mode)), attrs, sha256_of(full, st)) + more)
        elif k == "link":  # recorded, never followed
            try:
                target = os.readlink(full)
            except OSError:
                target = "(a reparse point whose target is not given)"
            rows.append(("link", rel, target, attrs) + more)
        else:
            rows.append(("other", rel, oct(st.st_mode)) + more)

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


def lockid(store):
    p = os.path.join(store, "workspaces.lock")
    try:
        st = os.lstat(p)
    except FileNotFoundError:
        print(f"absent: {p}")
        return 0
    except OSError as error:
        print(f"NOT COLLECTED: {show(p)} could not be looked at ({error.strerror})")
        return 1
    print(f"{kind(st)}, identity {ident(p, st)}, {st.st_size} bytes: {p}")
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
    dirs = ["work/projects"] + [f"work/projects/{label}" for label in LABELS]
    dirs += [f"work/projects/{label}/.git" for label in LABELS]
    written = []
    try:
        for rel in dirs:
            os.mkdir(at(root, rel))
        for label in LABELS:
            write_new(at(root, f"work/projects/{label}/.git/HEAD"), "ref: refs/heads/main\n")
            written.append(f"work/projects/{label}/.git/HEAD")
        write_new(at(root, "cfg/projects.toml"), "roots = [" + json.dumps(at(real, "work/projects")) + "]\n")
        written.append("cfg/projects.toml")
        write_new(at(root, "work/calls"), "")
    except OSError as error:
        print(f"STOP: the world could not be made ({error.strerror}: {show(error.filename)})")
        return 1
    if made(root, dirs + written) != 0:
        return 1
    print("world: twelve projects (" + ", ".join(LABELS) + ") under work/projects, each a git worktree "
          "to ws; projects.toml naming that root; the stand-ins' empty log")
    return 0


def calls(root, fzf):
    p = at(root, "work/calls")
    try:
        if kind(os.lstat(p)) != "file":
            print(f"NOT READ: {show(p)} is not a plain file")
            return 1
        with open(p, encoding="utf-8", errors="replace") as fh:
            lines = fh.read().splitlines()
    except OSError as error:
        print(f"NOT READ: {show(p)} ({error.strerror})")
        return 1
    projects = at(os.path.realpath(root), "work/projects")
    tally, odd = {}, []
    for line in lines:
        git = re.fullmatch(r"git: \[-C\] \[(.+)\] \[status\] \[--porcelain\]", line)
        if line == "zoxide: [query] [--list] [--score]":
            key = "zoxide query --list --score"
        elif (git and os.path.basename(git.group(1).rstrip("/\\")) in LABELS
              and same_dir(os.path.dirname(git.group(1).rstrip("/\\")), projects)):
            key = "git -C <a project of the world> status --porcelain"
        elif re.fullmatch(r"fzf: given \d+ rows; cancelled, as Esc does \(exit 130\)", line):
            key = line
        else:
            odd.append(line)
            continue
        tally[key] = tally.get(key, 0) + 1
    print("asked of the stand-ins since last asked: " + ("; ".join(f"{k} (x{n})" for k, n in tally.items()) or "nothing"))
    for line in odd:
        print(f"  ALSO ASKED, not expected: {show(line)}")
    picked = sum(n for k, n in tally.items() if k.startswith("fzf:"))
    bad = bool(odd) or (fzf is not None and picked != int(fzf))
    if fzf is not None and picked != int(fzf):
        print(f"  the picker was asked {picked} times, NOT {fzf} as expected")
    with open(p, "w", encoding="utf-8"):
        pass  # emptied: the next question starts afresh
    return 1 if bad else 0


def waitfor(path, seconds):
    until = time.monotonic() + seconds
    while not os.path.lexists(path):
        if time.monotonic() >= until:
            print(f"{show(path)} is not there after {seconds} s")
            return 1
        time.sleep(0.02)
    return 0


def note_text(n):
    return f"wsm-note-{n}-" + str(n) * 2000


def names(path):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            got = [line.strip() for line in fh if line.strip()]
    except OSError as error:
        print(f"NOT READ: {show(path)} ({error.strerror})")
        return 1
    ok = sorted(got) == sorted(LABELS)
    print(f"{len(got)} names: " + ("the world's twelve projects, each once" if ok else
                                    "NOT the world's twelve projects: " + ", ".join(map(show, got))))
    return 0 if ok else 1


def rows(path, n):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            data = json.load(fh)
    except (OSError, ValueError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    if not (isinstance(data, list) and all(isinstance(r, dict) and isinstance(r.get("label"), str)
                                           and isinstance(r.get("note"), str) for r in data)):
        print("NOT the rows of ws resume --json")
        return 1
    got = sorted(r["label"] for r in data)
    ok = got == sorted(LABELS)
    print(f"{len(data)} rows: " + ("one for each of the world's twelve projects" if ok else
                                   "NOT one for each of the world's twelve projects: " + ", ".join(got)))
    texts = [note_text(i) for i in range(1, n + 1)]
    for r in data:
        if r["note"]:
            k = texts.index(r["note"]) + 1 if r["note"] in texts else 0
            print(f"  {r['label']}'s note: " + (f"writer {k}'s text, whole ({len(r['note'])} characters)" if k
                                                 else f"NOT one writer's text ({len(r['note'])} characters)"))
            ok = ok and bool(k) and r["label"] == "iota"
    noted = [r for r in data if r["label"] == "iota" and r["note"]]
    if n and not noted:
        print("  iota has no note: NOT as expected")
        ok = False
    if not n and not any(r["note"] for r in data):
        print("  no project has a note")
    return 0 if ok else 1


def load_registry(root):  # the scratch registry, read whole and held to its shape, or ValueError
    p = at(root, "state/workspaces.json")
    if kind(os.lstat(p)) != "file":
        raise ValueError("not a plain file")
    with open(p, "rb") as fh:
        raw = fh.read()

    def pairs(items):
        keys = [k for k, _ in items]
        if len(set(keys)) != len(keys):
            raise ValueError("a name written twice")
        return dict(items)

    doc = json.loads(raw.decode("utf-8"), object_pairs_hook=pairs)
    if not (isinstance(doc, dict) and list(doc) == ["version", "workspaces"] and doc["version"] == 1
            and isinstance(doc["workspaces"], dict)):
        raise ValueError("not the registry's shape (version 1, workspaces)")
    for name, entry in doc["workspaces"].items():
        if not (isinstance(entry, dict) and isinstance(entry.get("path"), str) and isinstance(entry.get("opened"), str)):
            raise ValueError(f"the entry {name} is not a path and a time")
    if not raw.endswith(b"\n"):
        raise ValueError("it does not end with a line break")
    return doc


def labelled(root, doc):  # {label: name} for the world's projects, and the names of any other entry
    projects = at(os.path.realpath(root), "work/projects")
    found, other = {}, []
    for name, entry in doc["workspaces"].items():
        path = entry["path"].rstrip("/\\")
        base = os.path.basename(path)
        if (base in LABELS and base not in found and same_dir(os.path.dirname(path), projects)
                and re.fullmatch(re.escape(base) + r"-[0-9a-f]{6}", name)):
            found[base] = name
        else:
            other.append(name)
    return found, other


def registry(root, labels):
    try:
        doc = load_registry(root)
    except (OSError, ValueError) as error:
        print(f"NOT READ WHOLE: the scratch registry ({getattr(error, 'strerror', None) or error})")
        return 1
    found, other = labelled(root, doc)
    label_of = {name: label for label, name in found.items()}
    print(f"the registry reads whole (JSON, version 1), {len(doc['workspaces'])} entries, in the file's order "
          "(the order they were first recorded): " + ", ".join(label_of.get(name, show(name)) for name in doc["workspaces"]))
    missing = [label for label in labels if label not in found]
    extra = [label for label in found if label not in labels] + other
    ok = not missing and not extra
    print("  exactly the projects expected, each under a name of its own label" if ok else
          f"  NOT as expected: missing {', '.join(missing) or 'none'}; not expected {', '.join(extra) or 'none'}")
    return 0 if ok else 1


def note(root, label, n):
    try:
        found, _ = labelled(root, load_registry(root))
    except (OSError, ValueError) as error:
        print(f"NOT READ WHOLE: the scratch registry ({getattr(error, 'strerror', None) or error})")
        return 1
    if label not in found:
        print(f"NOT CHECKED: the registry records no {label}")
        return 1
    want = found[label] + ".txt"
    notes = at(root, "state/notes")
    try:
        mine = sorted(x for x in os.listdir(notes) if x.startswith(label + "-"))
        p = os.path.join(notes, want)
        st = os.lstat(p) if mine == [want] else None
        if st is not None and kind(st) != "file":
            st = None
        data = b""
        if st is not None:
            with open(p, "rb") as fh:
                data = fh.read()
    except OSError as error:
        print(f"NOT READ: {label}'s note ({error.strerror})")
        return 1
    if st is None:
        print(f"NOT as expected: {label}'s notes are {', '.join(map(show, mine)) or 'none'}, not one plain file {want}")
        return 1
    texts = [note_text(i).encode() for i in range(1, n + 1)]
    k = texts.index(data) + 1 if data in texts else 0
    mode = stat.S_IMODE(st.st_mode)
    private = WINDOWS or mode == 0o600
    said = f"{label}'s note ({want}, under the name the registry records{'' if WINDOWS else f', mode {mode:04o}'}): "
    if k:
        print(said + f"writer {k}'s text, whole ({len(data)} bytes), and nothing else")
    else:
        digits = sorted(set(data.decode("utf-8", "replace")) & set("123456789"))
        print(said + f"NOT one writer's text ({len(data)} bytes; the digits of writers {', '.join(digits) or 'none'} in it)")
    if not private:
        print(f"  NOT private: mode {mode:04o}")
    return 0 if k and private else 1


def tidy(root):
    state = at(root, "state")
    seen, odd = [], []
    try:
        for name in sorted(os.listdir(state)):
            k = kind(os.lstat(os.path.join(state, name)))
            if name in STATE_FILES and k == "file":
                seen.append(name)
            elif name == "notes" and k == "dir":
                for item in sorted(os.listdir(os.path.join(state, "notes"))):
                    good = NOTE_NAME.match(item) and kind(os.lstat(os.path.join(state, "notes", item))) == "file"
                    (seen if good else odd).append("notes/" + item)
            else:
                odd.append(name)
    except OSError as error:
        print(f"NOT LISTED: the scratch state ({error.strerror})")
        return 1
    print("the scratch state holds " + (", ".join(seen) or "nothing") + (": nothing else (no temporary file)" if not odd else ""))
    for x in odd:
        print(f"  ALSO THERE, not expected: {show(x)}")
    return 1 if odd else 0


def lockfile(root, before):
    p = at(root, "state/workspaces.lock")
    try:
        st = os.lstat(p)
    except OSError as error:
        print(f"NOT THERE: {show(p)} ({error.strerror})")
        return 1
    k, mode = kind(st), stat.S_IMODE(st.st_mode)
    good = k == "file" and st.st_size == 0 and (WINDOWS or mode == 0o600)
    said = (f"{p}: " + ("an ordinary file" if k == "file" else f"a {k}, NOT an ordinary file")
            + (", empty" if st.st_size == 0 else f", NOT empty ({st.st_size} bytes)")
            + ("" if WINDOWS else f", mode {mode:04o}"))
    if before is not None:
        same = f"{ident(p, st)}:{st.st_size}:{EMPTY}" == before
        said += ", the very file it was" if same else ", NOT the file it was"
        good = good and same
    print(said)
    return 0 if good else 1


def refusal(path, root):
    try:
        with open(path, "rb") as fh:
            text = fh.read().decode("utf-8-sig")
    except (OSError, UnicodeDecodeError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    lines = text.replace("\r\n", "\n").rstrip("\n").split("\n")
    want = REFUSAL.format(os.path.join(root, "state", "workspaces.lock"))
    for line in lines:
        print(f"ws said: {line}")
    ok = lines == [want]
    print("  exactly the refusal expected" if ok else f"  NOT the refusal expected, which is: {want}")
    return 0 if ok else 1


def clean(root, dry):
    try:
        record = record_of(root)
    except (OSError, ValueError) as error:
        print(f"REFUSED: the list's record of what it made could not be used ({getattr(error, 'strerror', None) or error}); "
              "nothing was removed")
        return 1
    kept, gone, done = [], set(), []
    ws_dirs = {"state/notes"}  # the directory ws makes where it writes notes: never recorded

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

    def listed(rel):  # what a trusted directory holds, or None (said)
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
    # What ws is expected to write in the scratch state directory, by name; anything else there is kept.
    if "state" in record and look("state")[0] != "missing" and ancestors_ok("state/-") == "yes":
        for name in listed("state") or []:
            rel = "state/" + name
            if rel in record or rel in ws_dirs:
                continue
            if name in STATE_FILES:
                targets.append((rel, "file", False))
            else:
                unexpected(rel)
        k = look("state/notes")[0]
        if k == "dir":
            for name in listed("state/notes") or []:
                rel = "state/notes/" + name
                if NOTE_NAME.match(name):
                    targets.append((rel, "file", False))
                else:
                    unexpected(rel)
        elif k != "missing":
            unexpected("state/notes")
    # The steps' outputs in work, by name; anything else there that the list did not record is kept.
    if "work" in record and same("work"):
        for name in listed("work") or []:
            rel = "work/" + name
            if rel in record or rel in LAST:
                continue
            if WORK_OUTPUT.match(name):
                targets.append((rel, "file", False))
            else:
                unexpected(rel)
    targets += [(rel, v[0], True) for rel, v in record.items() if v[0] in ("file", "link") and rel not in LAST]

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
        if dry:
            gone.add(rel)
            done.append(rel)
            return
        try:
            if k == "link" and WINDOWS and stat.S_ISDIR(st.st_mode):
                os.rmdir(p)  # a junction, removed as itself
            else:
                os.unlink(p)
            done.append(rel)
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
        if dry:
            left = [n for n in (listed(rel) or []) if (n if rel == "." else rel + "/" + n) not in gone]
            if left:
                kept.append(f"kept (it would not be empty): {show(p)}: {', '.join(map(show, left))}")
            else:
                gone.add(rel)
                done.append(rel + "/")
            return
        try:
            os.rmdir(p)
            done.append(rel + "/")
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
    n_files = sum(1 for r in done if not r.endswith("/"))
    of_ws = [r for r in done if r.startswith("state/") and not r.endswith("/")]
    print(f"{'would remove' if dry else 'removed'}: {n_files} files and {len(done) - n_files} directories; of what ws "
          f"wrote: {', '.join(of_ws) or 'nothing'}")
    if kept:
        print("left in place for you to look at: see above; the list's record (work/made) and its helper "
              "(work/wsm.py) are kept with it, unless named above")
        return 1
    print("DRY RUN: nothing was removed; a cleanup would remove everything this list made" if dry
          else "removed everything this list made")
    return 0


def main(argv):
    cmd, args = argv[1], argv[2:]
    return {"ids": lambda: ids(args), "files": lambda: files(args), "fp": lambda: tree(args[0], False),
            "stamp": lambda: tree(args[0], True), "lockid": lambda: lockid(args[0]), "leaks": leaks,
            "count": lambda: count(args[0]), "made": lambda: made(args[0], args[1:]), "world": lambda: world(args[0]),
            "calls": lambda: calls(args[0], args[1] if len(args) > 1 else None),
            "waitfor": lambda: waitfor(args[0], float(args[1])), "notetext": lambda: print(note_text(int(args[0]))),
            "names": lambda: names(args[0]), "rows": lambda: rows(args[0], int(args[1])),
            "registry": lambda: registry(args[0], args[1:]), "note": lambda: note(args[0], args[1], int(args[2])),
            "tidy": lambda: tidy(args[0]), "lockfile": lambda: lockfile(args[0], args[1] if len(args) > 1 else None),
            "refusal": lambda: refusal(args[0], args[1]), "clean": lambda: clean(args[0], args[1:] == ["dry"])}[cmd]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
PY
  WSM_PY_SHA=$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64) && [ "${#WSM_PY_SHA}" = 64 ] || { echo "STOP: the helper could not be read"; return 1; }
  wsm_h made "$WSM" . bin state cfg work home tmp || { echo "STOP: the scratch directories could not be recorded"; return 1; }   # (F)
  WSM_IDS=$(wsm_ids) || { WSM_IDS=; echo "STOP: a part of the scratch directory is not a plain directory"; return 1; }
  WSM_FP_STATE=$(wsm_h fp "$WSM_PROD_STATE") || { echo "$WSM_FP_STATE"; echo "STOP: the production state could not be fingerprinted"; return 1; }
  WSM_FP_CFG=$(wsm_h fp "$WSM_PROD_CFG") || { echo "$WSM_FP_CFG"; echo "STOP: the production configuration could not be fingerprinted"; return 1; }
  WSM_LOCK_PROD=$(wsm_h lockid "$WSM_PROD_STATE") || { echo "$WSM_LOCK_PROD"; echo "STOP: the production lock file could not be looked at"; return 1; }
  echo "production state, before: $WSM_FP_STATE"; echo "production configuration, before: $WSM_FP_CFG"
  echo "production lock file, before: $WSM_LOCK_PROD"
  # (F) The stand-ins and the holder: fixed texts (nothing is put into them); each stand-in finds the
  # scratch directory from its own path and records what it was given in work/calls.
  cat >"$WSM/bin/git" <<'SH' || { echo "STOP: could not write the git stand-in"; return 1; }
#!/bin/sh
# The list's stand-in git: it answers only "-C DIR status --porcelain", with no changes. Each call
# is recorded in work/calls as one line written by one append, so that calls at the same moment
# never mix. It starts nothing but coreutils' dirname, by its absolute path.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
line=git:
for a in "$@"; do line="$line [$a]"; done
printf '%s\n' "$line" >>"$root/work/calls" || exit 70
if [ "$#" = 4 ] && [ "$1" = -C ] && [ "$3" = status ] && [ "$4" = --porcelain ]; then exit 0; fi
echo 'git (stand-in): only -C DIR status --porcelain is answered' >&2
exit 1
SH
  cat >"$WSM/bin/zoxide" <<'SH' || { echo "STOP: could not write the zoxide stand-in"; return 1; }
#!/bin/sh
# The list's stand-in zoxide: it answers only "query --list --score", with nothing (it knows no
# directory). Each call is recorded in work/calls as one line written by one append.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
line=zoxide:
for a in "$@"; do line="$line [$a]"; done
printf '%s\n' "$line" >>"$root/work/calls" || exit 70
if [ "$#" = 3 ] && [ "$1" = query ] && [ "$2" = --list ] && [ "$3" = --score ]; then exit 0; fi
exit 1
SH
  cat >"$WSM/bin/fzf" <<'SH' || { echo "STOP: could not write the picker stand-in"; return 1; }
#!/bin/sh
# The list's stand-in picker: no terminal, no keys. It reads the rows it is given, records how
# many, and answers nothing, with 130, as Esc does.
root=$(/usr/bin/dirname -- "$(/usr/bin/dirname -- "$0")")
n=0
while IFS= read -r row || [ -n "$row" ]; do n=$((n + 1)); done
printf 'fzf: given %s rows; cancelled, as Esc does (exit 130)\n' "$n" >>"$root/work/calls" || exit 70
exit 130
SH
  cat >"$WSM/work/holder" <<'SH' || { echo "STOP: could not write the lock holder"; return 1; }
#!/bin/sh
# The list's lock holder. /usr/bin/flock starts it once flock holds the scratch lock file locked;
# with flock's -o this script has no descriptor for the lock, which flock keeps until this script
# has ended. It says so in the file named by $1, then ends by itself after $2 seconds. It starts
# nothing but coreutils' sleep, by its absolute path.
printf 'held\n' >"$1" || exit 70
exec /usr/bin/sleep "$2"
SH
  /usr/bin/chmod 755 -- "$WSM/bin/git" "$WSM/bin/zoxide" "$WSM/bin/fzf" "$WSM/work/holder" || { echo "STOP: chmod failed"; return 1; }
  wsm_h made "$WSM" bin/git bin/zoxide bin/fzf work/holder work/wsm.py || { echo "STOP: the stand-ins could not be recorded"; return 1; }   # (F)
  wsm_h world "$WSM" || { echo "STOP: the scratch world could not be made"; return 1; }                                   # (F)
  WSM_FILES=$(wsm_fileids) || { WSM_FILES=; echo "STOP: a stand-in, the holder, ws, flock or timeout is not a plain file"; return 1; }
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

Expect `started from: …`, the two production directories (absolute), `binary: ws 0.1.20
(f427c9b1e6c1), SHA-256 dd8cf62b…, the released one (…)`, `lock holders: flock from util-linux
…; timeout (GNU coreutils) …`, the two production fingerprints (each a digest and its counts, or
`absent: …` only for a directory that is not there), the production lock file (`file, identity
…, 0 bytes: …/workspaces.lock` once your own 0.1.20 has written the registry, else `absent:
…`), the `world:` line naming the twelve projects, then `ready: …`. Anything else ends with
`STOP`: nothing has been changed outside the scratch directory. If setup had made one (`echo
"$WSM"` names it), step 10's cleanup removes what it made there, or refuses if it cannot tell;
then run `exit`.

### 2. Read-only, before anything is recorded (P)

The scratch state directory is empty. `ws open --list`, `ws open --names`, `ws resume --list`,
`ws resume --json` and `ws open` with the stand-in picker cancelling: none of them may take the
lock or make the lock file, or write anything at all.

```bash
wsm_ready && ( WSM_N=0 WSM_F=0 WSM_U=0
  a=$(wsm_h stamp "$WSM/state"); wsm_pass $? "the scratch state, stamped: $a"
  wsm_readonly 0
  b=$(wsm_h stamp "$WSM/state") && [ "$b" = "$a" ]; wsm_pass $? "the scratch state is as it was (every entry's identity, size, time and content): $b"
  [ ! -e "$WSM/state/workspaces.lock" ] && [ ! -L "$WSM/state/workspaces.lock" ]; wsm_pass $? "no workspaces.lock was made"
  [ ! -e "$WSM/state/workspaces.json" ] && [ ! -L "$WSM/state/workspaces.json" ]; wsm_pass $? "no registry was made"
  wsm_verdict 2 )
```

Expect a `PASS:` line for each check: the stamp (`… (0 files, 1 directories, …) in …/state`);
`ws open --list: exit 0`; `ws open --names: exit 0` and `12 names: the world's twelve projects,
each once`; `ws resume --list: exit 0`; `ws resume --json: exit 0`, `12 rows: one for each of
the world's twelve projects` and `no project has a note`; `ws open (the stand-in picker answered
as Esc does): exit 0` (the picker draws nothing); `asked of the stand-ins since last asked:
zoxide query --list --score (x5); git -C <a project of the world> status --porcelain (x24); fzf:
given 12 rows; cancelled, as Esc does (exit 130) (x1)` (each `ws` asks zoxide once, the two `ws
resume` ask git about each project, the picker is asked once); the same stamp afterwards; `no
workspaces.lock was made`, `no registry was made`; and `step 2: PASS (all 12 checks)`. What each
command printed is in `$WSM/work/out-*.txt` and `.err`.

### 3. Simultaneous registry writers (F)(P)

Eight `ws open --cd`, one for each of eight projects, started together as background jobs of a
subshell, which waits for all of them.

```bash
wsm_ready && { ( WSM_N=0 WSM_F=0 WSM_U=0
  set -- alpha beta gamma delta epsilon zeta eta theta; pids=()
  for l; do "$WSB" open --cd -- "$l" </dev/null >"$WSM/work/out-open-$l.txt" 2>"$WSM/work/out-open-$l.err" & pids+=("$!"); done
  echo "started together: ws open --cd -- <project>, for $*"
  i=0; for l; do wait "${pids[$i]}"; c=$?; i=$((i + 1)); [ "$c" = 0 ]; wsm_pass $? "ws open --cd -- $l: exit $c"; done
  wsm_h registry "$WSM" "$@"; wsm_pass $? "the registry, read whole by a JSON parser, holds all eight"
  wsm_h lockfile "$WSM"; wsm_pass $? "the lock file was made: an ordinary file, empty, 0600"
  wsm_h tidy "$WSM"; wsm_pass $? "no temporary file was left"
  wsm_h calls "$WSM"; wsm_pass $? "the stand-ins were asked only what ws is expected to ask"
  wsm_verdict 3 )
  WSM_LOCK=$(wsm_h files "$WSM/state/workspaces.lock") && echo "the lock file, as later steps hold it: $WSM_LOCK" || WSM_LOCK=; }
```

Expect `started together: …`; eight `PASS: ws open --cd -- <project>: exit 0`; `the registry
reads whole (JSON, version 1), 8 entries, in the file's order (the order they were first
recorded): …` and `exactly the projects expected, each under a name of its own label` (an order
other than alpha to theta, as the two validation runs saw, `beta, zeta, gamma, …` and `gamma,
alpha, zeta, …`, shows that they ran at the same moment and took the lock in turns; the start
order is no failure);
`…/state/workspaces.lock: an ordinary file, empty, mode 0600`; `the scratch state holds
workspaces.json, workspaces.lock: nothing else (no temporary file)`; `zoxide query --list
--score (x8)`; `step 3: PASS (all 12 checks)`; and `the lock file, as later steps hold it:
<identity>:0:e3b0c442…` (its device, inode and birth time, its size, and the SHA-256 of
nothing).

### 4. Note contention (F)(P)

Four `ws resume iota --note <text>`, each with its own text (2,011 characters: its number
repeated), and a `ws open --cd -- iota`, started together.

```bash
wsm_ready && if [ -n "$WSM_LOCK" ]; then ( WSM_N=0 WSM_F=0 WSM_U=0
  texts=(); for n in 1 2 3 4; do texts+=("$(wsm_h notetext "$n")"); done; pids=()
  for n in 1 2 3 4; do "$WSB" resume iota --note "${texts[$((n - 1))]}" </dev/null >"$WSM/work/out-note-$n.txt" 2>"$WSM/work/out-note-$n.err" & pids+=("$!"); done
  "$WSB" open --cd -- iota </dev/null >"$WSM/work/out-open-iota.txt" 2>"$WSM/work/out-open-iota.err" & pids+=("$!")
  echo "started together: four ws resume iota --note <writer's text>, and ws open --cd -- iota"
  for n in 1 2 3 4; do wait "${pids[$((n - 1))]}"; c=$?; [ "$c" = 0 ] && [ "$(<"$WSM/work/out-note-$n.txt")" = "Note saved for iota" ]; wsm_pass $? "note $n: exit $c, $(<"$WSM/work/out-note-$n.txt")"; done
  wait "${pids[4]}"; c=$?; [ "$c" = 0 ]; wsm_pass $? "ws open --cd -- iota: exit $c"
  wsm_h registry "$WSM" alpha beta gamma delta epsilon zeta eta theta iota; wsm_pass $? "the registry, read whole, holds the eight and iota"
  wsm_h note "$WSM" iota 4; wsm_pass $? "iota's note is exactly one writer's text, under iota's recorded name"
  wsm_h tidy "$WSM"; wsm_pass $? "no temporary file was left"
  wsm_h lockfile "$WSM" "$WSM_LOCK"; wsm_pass $? "the lock file is the very file step 3 made, still empty"
  wsm_h calls "$WSM"; wsm_pass $? "the stand-ins were asked only what ws is expected to ask"
  wsm_verdict 4 ); else echo "STOP: no lock file was recorded in step 3: run step 3 first"; fi
```

Expect four `PASS: note N: exit 0, Note saved for iota` and `PASS: ws open --cd -- iota: exit
0`; nine entries, iota last, and `exactly the projects expected, …`; `iota's note
(iota-<6 hex>.txt, under the name the registry records, mode 0600): writer N's text, whole (2011
bytes), and nothing else`, where N is whichever writer took the lock last (both validation
runs saw 4); `the scratch state holds notes/iota-…….txt, workspaces.json, workspaces.lock: nothing
else (no temporary file)`; `…/workspaces.lock: an ordinary file, empty, mode 0600, the very file
it was`; `zoxide query --list --score (x5)`; and `step 4: PASS (all 10 checks)`.

### 5. Bounded lock refusal (F)(P)(H)

`/usr/bin/flock` holds the scratch lock file for 20 seconds; meanwhile `ws open --cd -- kappa`
waits its 10 seconds and refuses. Then the step waits for the holder to end by itself.

```bash
wsm_ready && if [ -n "$WSM_LOCK" ] && [ ! -e "$WSM/work/held-5" ] && wsm_h lockfile "$WSM" "$WSM_LOCK" >/dev/null &&
  r=$(wsm_h files "$WSM/state/workspaces.json"); then ( WSM_N=0 WSM_F=0 WSM_U=0
  /usr/bin/flock -x -w 5 -o "$WSM/state/workspaces.lock" "$WSM/work/holder" "$WSM/work/held-5" 20 </dev/null >"$WSM/work/out-holder-5.txt" 2>&1 &
  h=$!
  if wsm_h waitfor "$WSM/work/held-5" 10; then
    echo "the holder holds the scratch lock file; it lets go by itself 20 s after it took it"
    t=$(wsm_us); "$WSB" open --cd -- kappa </dev/null >"$WSM/work/out-refused.txt" 2>"$WSM/work/out-refused.err"; c=$?; e=$(( $(wsm_us) - t ))
    wsm_alive "$h"; wsm_pass $? "the holder still held the lock when ws had answered"
    [ "$c" = 1 ]; wsm_pass $? "ws open --cd -- kappa was refused: exit $c"
    [ "$e" -ge 10000000 ] && [ "$e" -lt 12500000 ]; wsm_pass $? "it waited $(wsm_s "$e") before refusing (the bound is 10 s; expected 10.00 to 12.50 s)"
    wsm_h refusal "$WSM/work/out-refused.err" "$WSM"; wsm_pass $? "the refusal is the one expected, word for word"
    [ ! -s "$WSM/work/out-refused.txt" ]; wsm_pass $? "nothing was printed on standard output (no cd)"
    [ "$(wsm_h files "$WSM/state/workspaces.json")" = "$r" ]; wsm_pass $? "the registry is byte for byte as it was, the same file"
    wsm_h registry "$WSM" alpha beta gamma delta epsilon zeta eta theta iota; wsm_pass $? "kappa is not recorded"
    wsm_h lockfile "$WSM" "$WSM_LOCK"; wsm_pass $? "the lock file is the very file, still empty"
    wsm_h tidy "$WSM"; wsm_pass $? "no temporary file was left"
  else wsm_pass 1 "the holder said it held the lock within 10 s (see $WSM/work/out-holder-5.txt)"; fi
  wait "$h"; c=$?; [ "$c" = 0 ]; wsm_pass $? "the holder ended by itself and let go: exit $c"
  wsm_h calls "$WSM"; wsm_pass $? "the stand-ins were asked only what ws is expected to ask"
  wsm_verdict 5 ); else echo "STOP: run step 3 first, and this step only once (the lock file and the registry must be as step 3 and 4 left them)"; fi
```

Expect `the holder holds the scratch lock file; …`, then, about 10 seconds later: `PASS: the
holder still held the lock when ws had answered`; `PASS: ws open --cd -- kappa was refused:
exit 1`; `PASS: it waited 10.0… s before refusing (…)` (the validation runs: 10.01 s and 10.00 s); `ws said:
ws: another ws has been updating the workspace registry for 10 s: it holds the lock file
<scratch>/state/workspaces.lock. Nothing was changed; try again. A ws that was stopped (Ctrl-Z)
holds it until it is resumed or ended` and `exactly the refusal expected`; `nothing was printed
on standard output (no cd)`; `the registry is byte for byte as it was, the same file`; nine
entries and no kappa; the lock file the very file; no temporary file. Then, about 10 seconds
later again: `PASS: the holder ended by itself and let go: exit 0`, `zoxide query --list --score
(x1)` (the refused `ws` had asked it before it waited) and `step 5: PASS (all 11 checks)`.

### 6. Recovery after a holder that ended by itself (F)(P)

The holder of step 5 has let go: the next `ws open --cd -- kappa` records at once.

```bash
wsm_ready && if [ -n "$WSM_LOCK" ] && [ -e "$WSM/work/held-5" ]; then ( WSM_N=0 WSM_F=0 WSM_U=0
  t=$(wsm_us); "$WSB" open --cd -- kappa </dev/null >"$WSM/work/out-open-kappa.txt" 2>"$WSM/work/out-open-kappa.err"; c=$?; e=$(( $(wsm_us) - t ))
  [ "$c" = 0 ]; wsm_pass $? "ws open --cd -- kappa: exit $c"
  [ "$e" -lt 2000000 ]; wsm_pass $? "at once: $(wsm_s "$e") (expected under 2 s)"
  wsm_h registry "$WSM" alpha beta gamma delta epsilon zeta eta theta iota kappa; wsm_pass $? "the registry, read whole, holds kappa too"
  wsm_h lockfile "$WSM" "$WSM_LOCK"; wsm_pass $? "the lock file is the very file, still empty"
  wsm_h tidy "$WSM"; wsm_pass $? "no temporary file was left"
  wsm_h calls "$WSM"; wsm_pass $? "the stand-ins were asked only what ws is expected to ask"
  wsm_verdict 6 ); else echo "STOP: run step 5 first: its holder must have come and gone"; fi
```

Expect `PASS: ws open --cd -- kappa: exit 0`, `PASS: at once: 0.0… s (expected under 2 s)` (the
validation runs: 0.07 s and 0.02 s), ten entries, kappa last, the lock file the very file, no temporary
file, `zoxide query --list --score (x1)`, and `step 6: PASS (all 6 checks)`.

### 7. Recovery after a holder that ended abruptly (F)(P)(H)

`/usr/bin/timeout -s KILL 3` runs `/usr/bin/flock`, which holds the lock (its holder would sleep
60 seconds); `ws open --cd -- lambda` is started while it holds. At 3 seconds `timeout` ends
`flock` and what it started, its own child and that child's process group, with `SIGKILL`: no
one lets go, the system releases the lock, and `ws`, waiting, records.

```bash
wsm_ready && if [ -n "$WSM_LOCK" ] && [ ! -e "$WSM/work/held-7" ] && wsm_h lockfile "$WSM" "$WSM_LOCK" >/dev/null; then ( WSM_N=0 WSM_F=0 WSM_U=0
  /usr/bin/timeout -s KILL 3 /usr/bin/flock -x -w 2 -o "$WSM/state/workspaces.lock" "$WSM/work/holder" "$WSM/work/held-7" 60 </dev/null >"$WSM/work/out-holder-7.txt" 2>&1 &
  h=$!
  if wsm_h waitfor "$WSM/work/held-7" 2.5; then
    echo "the holder holds the scratch lock file; timeout ends it 3 s after it started"
    t=$(wsm_us); "$WSB" open --cd -- lambda </dev/null >"$WSM/work/out-open-lambda.txt" 2>"$WSM/work/out-open-lambda.err"; c=$?; e=$(( $(wsm_us) - t ))
    wait "$h"; k=$?; [ "$k" = 137 ] || [ "$k" = 124 ]; wsm_pass $? "the holder was ended abruptly by timeout, holding the lock: exit $k"
    [ "$c" = 0 ]; wsm_pass $? "ws open --cd -- lambda: exit $c"
    [ "$e" -ge 1000000 ] && [ "$e" -lt 10000000 ]; wsm_pass $? "it waited for the holder, then recorded within the bound: $(wsm_s "$e") (expected 1.00 to 10.00 s)"
    wsm_h registry "$WSM" alpha beta gamma delta epsilon zeta eta theta iota kappa lambda; wsm_pass $? "the registry, read whole, holds lambda too"
    wsm_h lockfile "$WSM" "$WSM_LOCK"; wsm_pass $? "the lock file is the very file, still empty"
    wsm_h tidy "$WSM"; wsm_pass $? "no temporary file was left"
  else wait "$h"; wsm_pass 1 "the holder said it held the lock within 2.5 s (see $WSM/work/out-holder-7.txt)"; fi
  wsm_h calls "$WSM"; wsm_pass $? "the stand-ins were asked only what ws is expected to ask"
  wsm_verdict 7 ); else echo "STOP: run step 3 first, and this step only once"; fi
```

Expect `the holder holds the scratch lock file; …`; then, about 3 seconds later, bash's own line
for the holder's job (`… Killed  /usr/bin/timeout -s KILL 3 /usr/bin/flock …`); `PASS: the
holder was ended abruptly by timeout, holding the lock: exit 137` (128 + 9, `SIGKILL`; 124 only
if `timeout` outlived it); `PASS: ws open --cd -- lambda: exit 0`; `PASS: it waited for the
holder, then recorded within the bound: about 3 s` (the validation runs: 3.56 s and 2.98 s); eleven entries,
lambda last; the lock file the very file (the system let go of it; nothing removed or replaced
it); no temporary file; `zoxide query --list --score (x1)`; and `step 7: PASS (all 7 checks)`.

### 8. Read-only again, with everything recorded (P)

The same read-only commands as step 2: the registry, iota's note and the lock file must stay
exactly as they are: each file's identity, size, modification time and content.

```bash
wsm_ready && if [ -n "$WSM_LOCK" ]; then ( WSM_N=0 WSM_F=0 WSM_U=0
  a=$(wsm_h stamp "$WSM/state"); wsm_pass $? "the scratch state, stamped: $a"
  wsm_readonly 4
  b=$(wsm_h stamp "$WSM/state") && [ "$b" = "$a" ]; wsm_pass $? "the registry, the note and the lock file are as they were (identity, size, time, content): $b"
  wsm_h lockfile "$WSM" "$WSM_LOCK"; wsm_pass $? "the lock file is the very file step 3 made, still empty"
  wsm_verdict 8 ); else echo "STOP: run step 3 first"; fi
```

Expect what step 2 showed, but for `12 rows: one for each of the world's twelve projects`
followed by `iota's note: writer N's text, whole (2011 characters)` (the same N as step 4); the
stamp the same before and after (`… (3 files, 2 directories, …) in …/state`); `…, the very file
it was`; and `step 8: PASS (all 11 checks)`.

### 9. Production as it was

```bash
wsm_ready && ( WSM_N=0 WSM_F=0 WSM_U=0
  a=$(wsm_h fp "$WSM_PROD_STATE"); ra=$?; b=$(wsm_h fp "$WSM_PROD_CFG"); rb=$?; l=$(wsm_h lockid "$WSM_PROD_STATE"); rl=$?
  echo "state, before: $WSM_FP_STATE"; echo "state, after:  $a"
  echo "configuration, before: $WSM_FP_CFG"; echo "configuration, after:  $b"
  echo "lock file, before: $WSM_LOCK_PROD"; echo "lock file, after:  $l"
  [ "$ra" = 0 ] && [ "$a" = "$WSM_FP_STATE" ]; wsm_pass $? "the production state is unchanged"
  [ "$rb" = 0 ] && [ "$b" = "$WSM_FP_CFG" ]; wsm_pass $? "the production configuration is unchanged"
  [ "$rl" = 0 ] && [ "$l" = "$WSM_LOCK_PROD" ]; wsm_pass $? "no workspaces.lock was made or replaced in production"
  wsm_verdict 9 )
```

Expect the fingerprints before and after equal, and `step 9: PASS (all 3 checks)`. (Anything you
ran elsewhere meanwhile with your own `ws` changes them legitimately: a `ws open` of yours
rewrites the production registry, and the first one with 0.1.20 makes its lock file.)

### 10. Clean up, then leave the child shell

Paste this, then run `wsm_cleanup`, then `exit`:

```bash
wsm_cleanup() {   # out of the scratch directory first, to where you started; then the list's own cleanup
  local here
  [ -n "${WSM-}" ] && [ -n "${WSM_PY-}" ] || { echo "nothing to clean in this shell"; return 1; }
  if [ -n "$(jobs -rp)" ]; then echo "a process this list started is still running: wait for it to end, then try again"; return 1; fi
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

Expect `removed: 67 files and 33 directories; of what ws wrote: state/workspaces.json,
state/workspaces.lock, state/notes/iota-…….txt` and `removed everything this list made` (the
validation run, which removed nothing, checked this with the helper's dry run: `would remove: 67
files and 33 directories; …`, `DRY RUN: nothing was removed; …`). Otherwise
each line names what was kept and why, and the list's record and helper are kept with it for
you to look at: nothing the list did not make, nothing in another's place and nothing it cannot
name is removed, and nothing is removed recursively. A temporary file `ws` left in the scratch
state directory (`.workspaces.json.ws-tmp-…`) would be kept and named: steps 3 to 7 would have
failed on it already. Cleanup works from the directory you started from; it refuses (removing
nothing) if that is inside the scratch directory or a system directory. After `exit`, back in
your usual terminal, `pwd` is the `started from:` directory, and nothing there changed: the
child shell's environment and directories went with it.

## Windows (PowerShell 7)

The same steps, the same helper, the same checks. What differs: the stand-ins and the lock
holder are one small program that setup builds (Windows PowerShell 5.1's `Add-Type`, as in
2.6b) and copies under four names; the processes are started with `Start-Process` and waited
for through their handles, each with a bound; the times are a `Stopwatch`'s; and a lock file
has no mode to check. This part has not been run by anyone yet: it mirrors the WSL part, which
was run in a scratch world before it was given to you (step 1 to 9, and the cleanup as a dry
run), and 2.6b's Windows part, which you ran.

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
$wsmOk = $false; $WSM = $null; $wsmIds = $null; $wsmFiles = $null; $wsmPy = $null; $wsmPySha = $null; $wsbSha = $null; $wsmLock = $null; $wsmLockProd = $null
$wsmProcs = @(); $wsmN = 0; $wsmF = 0; $wsmU = 0
$wsmReleased = '127361de0b8d7942d1b8e0b2a7781d8183a93b4e73377f2ccff5b3870480d11c'   # ws 0.1.20 for Windows, as released
# By ws's rules (core/paths.rs), now, before anything changes: a variable counts only when it is not
# empty; a relative one is made absolute from this location.
$wsmStart = if ((Get-Location).Provider.Name -eq 'FileSystem') { (Get-Location).ProviderPath } else { $null }
if (-not $wsmStart) { Write-Host 'STOP: start pwsh from a file-system location; setup will refuse' }
function wsm-abs([string]$path) { [IO.Path]::GetFullPath($path, $wsmStart) }
$WSB = "$env:LOCALAPPDATA\workstation\bin\ws.exe"       # the active ws (activation's copy), by its absolute path
$wsmProdState = if (-not $wsmStart) { $null } elseif ($env:WS_STATE_DIR) { wsm-abs $env:WS_STATE_DIR } elseif ($env:LOCALAPPDATA) { wsm-abs (Join-Path $env:LOCALAPPDATA 'workstation') } else { wsm-abs (Join-Path $env:USERPROFILE 'AppData\Local\workstation') }
$wsmProdCfg = if (-not $wsmStart) { $null } elseif ($env:WS_CONFIG_DIR) { wsm-abs $env:WS_CONFIG_DIR } else { wsm-abs (Join-Path $env:USERPROFILE '.config\workstation') }
$wsmHelper = @'
"""The stage 2.6d acceptance list's helper (written into its scratch directory by setup, run by
the pinned Python by its path). It starts no program but coreutils `stat` (Linux, for a birth
time), signals no process, and never prints an environment variable's value. It writes only
inside the scratch directory: `made` (the list's record of what it made), `world`, `calls`
(which empties the stand-ins' log once it is read) and `clean` (which removes only what the
list made and what ws is expected to write there).

  ids PATH...              identities of plain directories (not a link or reparse point), or exit 1
  files PATH...            identity, size and SHA-256 of plain files (not a link or reparse point), or exit 1
  fp DIR                   a fingerprint of a whole directory (names, kinds, modes, contents; links and
                           reparse points recorded, never followed): "absent: DIR" only when it is not
                           there, "NOT COLLECTED: ..." and exit 1 for anything that could not be read
  stamp DIR                fp, with every entry's identity, size and modification time as well
  lockid DIR               DIR's workspaces.lock as it is, never followed or opened: absent, or its
                           kind, identity and size
  leaks                    the names of inherited settings (never their values); exit 1 if any
  count DIR                what DIR holds, by name; exit 1 if it cannot be listed
  made ROOT REL...         record that the list made these (plain directories, plain files, links);
                           each REL a confined relative path under the scratch directory's parts
  world ROOT               make the scratch world: twelve projects under work/projects, projects.toml
                           naming that root, and the stand-ins' empty log
  calls ROOT [FZF]         what the stand-ins were asked since last asked, summed up; exit 1 if anything
                           else was asked (or the picker not exactly FZF times); then their log is emptied
  waitfor FILE SECONDS     wait (every 20 ms) for FILE to be there, at most SECONDS
  notetext N               the text writer N leaves as iota's note (letters, digits and hyphens only)
  names FILE               FILE (ws open --names) names exactly the world's twelve projects
  rows FILE N              FILE (ws resume --json) has one row for each of the world's projects; a note
                           only for iota, and then exactly one of the texts of writers 1..N
  registry ROOT LABEL...   the scratch registry, read whole by a JSON parser: exactly these projects
                           recorded, each under a name of its own label
  note ROOT LABEL N        LABEL's one note is exactly one of the texts of writers 1..N, whole, under
                           the name the registry records for LABEL (0600 on Linux)
  tidy ROOT                the scratch state holds only what ws writes there: no temporary file
  lockfile ROOT [FILES]    the scratch lock file is an ordinary file, empty (0600 on Linux); with FILES
                           (what `files` said of it once), still that very file
  refusal FILE ROOT        FILE holds exactly ws's refusal after 10 s of waiting for the scratch lock
  clean ROOT [dry]         remove what the list made (each recorded entry only while it is still the
                           one recorded) and the outputs ws is expected to write, by their names;
                           anything else is kept and named, and so are the record and this helper
                           whenever anything is kept; with dry, nothing is removed: what would be is said
"""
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
LABELS = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu"]
PARTS = ["bin", "state", "cfg", "work", "home", "tmp"]
REL_PART = re.compile(r"^[A-Za-z0-9._-]+$")
LAST = ["work/made", "work/wsm.py"]  # the record, then this helper (kept whenever anything else is kept)
STATE_FILES = ("workspaces.json", "workspaces.lock")  # what ws writes in the state directory, by name
NOTE_NAME = re.compile(r"^(" + "|".join(LABELS) + r")-[0-9a-f]{6}\.txt$")  # a note ws writes for a world's project
WORK_OUTPUT = re.compile(r"^(calls|(out|held)-[a-z0-9-]+(\.(txt|err))?)$")  # the steps' outputs in work, by name
SETTINGS = re.compile(r"^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_|HC_|HERDR|ZELLIJ|_ZO_|FZF_|GIT_|WEZTERM_)", re.I)
NAMED = {"WT_SESSION", "PROJECT_ROOT", "VISUAL", "EDITOR"}
ALLOWED_WS = {"WS_STATE_DIR", "WS_CONFIG_DIR"}
EMPTY = hashlib.sha256(b"").hexdigest()
REFUSAL = ("ws: another ws has been updating the workspace registry for 10 s: it holds the lock file {}. "
           "Nothing was changed; try again. A ws that was stopped (Ctrl-Z) holds it until it is resumed or ended")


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
    if stat.S_ISREG(st.st_mode) and st.st_size == 0:
        return EMPTY  # never opened: on Windows a held lock file's bytes cannot be read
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


def same_dir(a, b):
    try:
        return os.path.samefile(a, b)
    except OSError:
        return False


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


def tree(store, strict):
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
        more = (ident(full, st), st.st_size, st.st_mtime_ns) if strict else ()
        if k == "dir":
            rows.append(("dir", rel, oct(stat.S_IMODE(st.st_mode)), attrs) + more)
            for name in sorted(os.listdir(full)):
                walk(os.path.join(rel, name))
        elif k == "file":
            rows.append(("file", rel, oct(stat.S_IMODE(st.st_mode)), attrs, sha256_of(full, st)) + more)
        elif k == "link":  # recorded, never followed
            try:
                target = os.readlink(full)
            except OSError:
                target = "(a reparse point whose target is not given)"
            rows.append(("link", rel, target, attrs) + more)
        else:
            rows.append(("other", rel, oct(st.st_mode)) + more)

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


def lockid(store):
    p = os.path.join(store, "workspaces.lock")
    try:
        st = os.lstat(p)
    except FileNotFoundError:
        print(f"absent: {p}")
        return 0
    except OSError as error:
        print(f"NOT COLLECTED: {show(p)} could not be looked at ({error.strerror})")
        return 1
    print(f"{kind(st)}, identity {ident(p, st)}, {st.st_size} bytes: {p}")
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
    dirs = ["work/projects"] + [f"work/projects/{label}" for label in LABELS]
    dirs += [f"work/projects/{label}/.git" for label in LABELS]
    written = []
    try:
        for rel in dirs:
            os.mkdir(at(root, rel))
        for label in LABELS:
            write_new(at(root, f"work/projects/{label}/.git/HEAD"), "ref: refs/heads/main\n")
            written.append(f"work/projects/{label}/.git/HEAD")
        write_new(at(root, "cfg/projects.toml"), "roots = [" + json.dumps(at(real, "work/projects")) + "]\n")
        written.append("cfg/projects.toml")
        write_new(at(root, "work/calls"), "")
    except OSError as error:
        print(f"STOP: the world could not be made ({error.strerror}: {show(error.filename)})")
        return 1
    if made(root, dirs + written) != 0:
        return 1
    print("world: twelve projects (" + ", ".join(LABELS) + ") under work/projects, each a git worktree "
          "to ws; projects.toml naming that root; the stand-ins' empty log")
    return 0


def calls(root, fzf):
    p = at(root, "work/calls")
    try:
        if kind(os.lstat(p)) != "file":
            print(f"NOT READ: {show(p)} is not a plain file")
            return 1
        with open(p, encoding="utf-8", errors="replace") as fh:
            lines = fh.read().splitlines()
    except OSError as error:
        print(f"NOT READ: {show(p)} ({error.strerror})")
        return 1
    projects = at(os.path.realpath(root), "work/projects")
    tally, odd = {}, []
    for line in lines:
        git = re.fullmatch(r"git: \[-C\] \[(.+)\] \[status\] \[--porcelain\]", line)
        if line == "zoxide: [query] [--list] [--score]":
            key = "zoxide query --list --score"
        elif (git and os.path.basename(git.group(1).rstrip("/\\")) in LABELS
              and same_dir(os.path.dirname(git.group(1).rstrip("/\\")), projects)):
            key = "git -C <a project of the world> status --porcelain"
        elif re.fullmatch(r"fzf: given \d+ rows; cancelled, as Esc does \(exit 130\)", line):
            key = line
        else:
            odd.append(line)
            continue
        tally[key] = tally.get(key, 0) + 1
    print("asked of the stand-ins since last asked: " + ("; ".join(f"{k} (x{n})" for k, n in tally.items()) or "nothing"))
    for line in odd:
        print(f"  ALSO ASKED, not expected: {show(line)}")
    picked = sum(n for k, n in tally.items() if k.startswith("fzf:"))
    bad = bool(odd) or (fzf is not None and picked != int(fzf))
    if fzf is not None and picked != int(fzf):
        print(f"  the picker was asked {picked} times, NOT {fzf} as expected")
    with open(p, "w", encoding="utf-8"):
        pass  # emptied: the next question starts afresh
    return 1 if bad else 0


def waitfor(path, seconds):
    until = time.monotonic() + seconds
    while not os.path.lexists(path):
        if time.monotonic() >= until:
            print(f"{show(path)} is not there after {seconds} s")
            return 1
        time.sleep(0.02)
    return 0


def note_text(n):
    return f"wsm-note-{n}-" + str(n) * 2000


def names(path):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            got = [line.strip() for line in fh if line.strip()]
    except OSError as error:
        print(f"NOT READ: {show(path)} ({error.strerror})")
        return 1
    ok = sorted(got) == sorted(LABELS)
    print(f"{len(got)} names: " + ("the world's twelve projects, each once" if ok else
                                    "NOT the world's twelve projects: " + ", ".join(map(show, got))))
    return 0 if ok else 1


def rows(path, n):
    try:
        with open(path, encoding="utf-8-sig") as fh:
            data = json.load(fh)
    except (OSError, ValueError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    if not (isinstance(data, list) and all(isinstance(r, dict) and isinstance(r.get("label"), str)
                                           and isinstance(r.get("note"), str) for r in data)):
        print("NOT the rows of ws resume --json")
        return 1
    got = sorted(r["label"] for r in data)
    ok = got == sorted(LABELS)
    print(f"{len(data)} rows: " + ("one for each of the world's twelve projects" if ok else
                                   "NOT one for each of the world's twelve projects: " + ", ".join(got)))
    texts = [note_text(i) for i in range(1, n + 1)]
    for r in data:
        if r["note"]:
            k = texts.index(r["note"]) + 1 if r["note"] in texts else 0
            print(f"  {r['label']}'s note: " + (f"writer {k}'s text, whole ({len(r['note'])} characters)" if k
                                                 else f"NOT one writer's text ({len(r['note'])} characters)"))
            ok = ok and bool(k) and r["label"] == "iota"
    noted = [r for r in data if r["label"] == "iota" and r["note"]]
    if n and not noted:
        print("  iota has no note: NOT as expected")
        ok = False
    if not n and not any(r["note"] for r in data):
        print("  no project has a note")
    return 0 if ok else 1


def load_registry(root):  # the scratch registry, read whole and held to its shape, or ValueError
    p = at(root, "state/workspaces.json")
    if kind(os.lstat(p)) != "file":
        raise ValueError("not a plain file")
    with open(p, "rb") as fh:
        raw = fh.read()

    def pairs(items):
        keys = [k for k, _ in items]
        if len(set(keys)) != len(keys):
            raise ValueError("a name written twice")
        return dict(items)

    doc = json.loads(raw.decode("utf-8"), object_pairs_hook=pairs)
    if not (isinstance(doc, dict) and list(doc) == ["version", "workspaces"] and doc["version"] == 1
            and isinstance(doc["workspaces"], dict)):
        raise ValueError("not the registry's shape (version 1, workspaces)")
    for name, entry in doc["workspaces"].items():
        if not (isinstance(entry, dict) and isinstance(entry.get("path"), str) and isinstance(entry.get("opened"), str)):
            raise ValueError(f"the entry {name} is not a path and a time")
    if not raw.endswith(b"\n"):
        raise ValueError("it does not end with a line break")
    return doc


def labelled(root, doc):  # {label: name} for the world's projects, and the names of any other entry
    projects = at(os.path.realpath(root), "work/projects")
    found, other = {}, []
    for name, entry in doc["workspaces"].items():
        path = entry["path"].rstrip("/\\")
        base = os.path.basename(path)
        if (base in LABELS and base not in found and same_dir(os.path.dirname(path), projects)
                and re.fullmatch(re.escape(base) + r"-[0-9a-f]{6}", name)):
            found[base] = name
        else:
            other.append(name)
    return found, other


def registry(root, labels):
    try:
        doc = load_registry(root)
    except (OSError, ValueError) as error:
        print(f"NOT READ WHOLE: the scratch registry ({getattr(error, 'strerror', None) or error})")
        return 1
    found, other = labelled(root, doc)
    label_of = {name: label for label, name in found.items()}
    print(f"the registry reads whole (JSON, version 1), {len(doc['workspaces'])} entries, in the file's order "
          "(the order they were first recorded): " + ", ".join(label_of.get(name, show(name)) for name in doc["workspaces"]))
    missing = [label for label in labels if label not in found]
    extra = [label for label in found if label not in labels] + other
    ok = not missing and not extra
    print("  exactly the projects expected, each under a name of its own label" if ok else
          f"  NOT as expected: missing {', '.join(missing) or 'none'}; not expected {', '.join(extra) or 'none'}")
    return 0 if ok else 1


def note(root, label, n):
    try:
        found, _ = labelled(root, load_registry(root))
    except (OSError, ValueError) as error:
        print(f"NOT READ WHOLE: the scratch registry ({getattr(error, 'strerror', None) or error})")
        return 1
    if label not in found:
        print(f"NOT CHECKED: the registry records no {label}")
        return 1
    want = found[label] + ".txt"
    notes = at(root, "state/notes")
    try:
        mine = sorted(x for x in os.listdir(notes) if x.startswith(label + "-"))
        p = os.path.join(notes, want)
        st = os.lstat(p) if mine == [want] else None
        if st is not None and kind(st) != "file":
            st = None
        data = b""
        if st is not None:
            with open(p, "rb") as fh:
                data = fh.read()
    except OSError as error:
        print(f"NOT READ: {label}'s note ({error.strerror})")
        return 1
    if st is None:
        print(f"NOT as expected: {label}'s notes are {', '.join(map(show, mine)) or 'none'}, not one plain file {want}")
        return 1
    texts = [note_text(i).encode() for i in range(1, n + 1)]
    k = texts.index(data) + 1 if data in texts else 0
    mode = stat.S_IMODE(st.st_mode)
    private = WINDOWS or mode == 0o600
    said = f"{label}'s note ({want}, under the name the registry records{'' if WINDOWS else f', mode {mode:04o}'}): "
    if k:
        print(said + f"writer {k}'s text, whole ({len(data)} bytes), and nothing else")
    else:
        digits = sorted(set(data.decode("utf-8", "replace")) & set("123456789"))
        print(said + f"NOT one writer's text ({len(data)} bytes; the digits of writers {', '.join(digits) or 'none'} in it)")
    if not private:
        print(f"  NOT private: mode {mode:04o}")
    return 0 if k and private else 1


def tidy(root):
    state = at(root, "state")
    seen, odd = [], []
    try:
        for name in sorted(os.listdir(state)):
            k = kind(os.lstat(os.path.join(state, name)))
            if name in STATE_FILES and k == "file":
                seen.append(name)
            elif name == "notes" and k == "dir":
                for item in sorted(os.listdir(os.path.join(state, "notes"))):
                    good = NOTE_NAME.match(item) and kind(os.lstat(os.path.join(state, "notes", item))) == "file"
                    (seen if good else odd).append("notes/" + item)
            else:
                odd.append(name)
    except OSError as error:
        print(f"NOT LISTED: the scratch state ({error.strerror})")
        return 1
    print("the scratch state holds " + (", ".join(seen) or "nothing") + (": nothing else (no temporary file)" if not odd else ""))
    for x in odd:
        print(f"  ALSO THERE, not expected: {show(x)}")
    return 1 if odd else 0


def lockfile(root, before):
    p = at(root, "state/workspaces.lock")
    try:
        st = os.lstat(p)
    except OSError as error:
        print(f"NOT THERE: {show(p)} ({error.strerror})")
        return 1
    k, mode = kind(st), stat.S_IMODE(st.st_mode)
    good = k == "file" and st.st_size == 0 and (WINDOWS or mode == 0o600)
    said = (f"{p}: " + ("an ordinary file" if k == "file" else f"a {k}, NOT an ordinary file")
            + (", empty" if st.st_size == 0 else f", NOT empty ({st.st_size} bytes)")
            + ("" if WINDOWS else f", mode {mode:04o}"))
    if before is not None:
        same = f"{ident(p, st)}:{st.st_size}:{EMPTY}" == before
        said += ", the very file it was" if same else ", NOT the file it was"
        good = good and same
    print(said)
    return 0 if good else 1


def refusal(path, root):
    try:
        with open(path, "rb") as fh:
            text = fh.read().decode("utf-8-sig")
    except (OSError, UnicodeDecodeError) as error:
        print(f"NOT READ: {show(path)} ({error})")
        return 1
    lines = text.replace("\r\n", "\n").rstrip("\n").split("\n")
    want = REFUSAL.format(os.path.join(root, "state", "workspaces.lock"))
    for line in lines:
        print(f"ws said: {line}")
    ok = lines == [want]
    print("  exactly the refusal expected" if ok else f"  NOT the refusal expected, which is: {want}")
    return 0 if ok else 1


def clean(root, dry):
    try:
        record = record_of(root)
    except (OSError, ValueError) as error:
        print(f"REFUSED: the list's record of what it made could not be used ({getattr(error, 'strerror', None) or error}); "
              "nothing was removed")
        return 1
    kept, gone, done = [], set(), []
    ws_dirs = {"state/notes"}  # the directory ws makes where it writes notes: never recorded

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

    def listed(rel):  # what a trusted directory holds, or None (said)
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
    # What ws is expected to write in the scratch state directory, by name; anything else there is kept.
    if "state" in record and look("state")[0] != "missing" and ancestors_ok("state/-") == "yes":
        for name in listed("state") or []:
            rel = "state/" + name
            if rel in record or rel in ws_dirs:
                continue
            if name in STATE_FILES:
                targets.append((rel, "file", False))
            else:
                unexpected(rel)
        k = look("state/notes")[0]
        if k == "dir":
            for name in listed("state/notes") or []:
                rel = "state/notes/" + name
                if NOTE_NAME.match(name):
                    targets.append((rel, "file", False))
                else:
                    unexpected(rel)
        elif k != "missing":
            unexpected("state/notes")
    # The steps' outputs in work, by name; anything else there that the list did not record is kept.
    if "work" in record and same("work"):
        for name in listed("work") or []:
            rel = "work/" + name
            if rel in record or rel in LAST:
                continue
            if WORK_OUTPUT.match(name):
                targets.append((rel, "file", False))
            else:
                unexpected(rel)
    targets += [(rel, v[0], True) for rel, v in record.items() if v[0] in ("file", "link") and rel not in LAST]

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
        if dry:
            gone.add(rel)
            done.append(rel)
            return
        try:
            if k == "link" and WINDOWS and stat.S_ISDIR(st.st_mode):
                os.rmdir(p)  # a junction, removed as itself
            else:
                os.unlink(p)
            done.append(rel)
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
        if dry:
            left = [n for n in (listed(rel) or []) if (n if rel == "." else rel + "/" + n) not in gone]
            if left:
                kept.append(f"kept (it would not be empty): {show(p)}: {', '.join(map(show, left))}")
            else:
                gone.add(rel)
                done.append(rel + "/")
            return
        try:
            os.rmdir(p)
            done.append(rel + "/")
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
    n_files = sum(1 for r in done if not r.endswith("/"))
    of_ws = [r for r in done if r.startswith("state/") and not r.endswith("/")]
    print(f"{'would remove' if dry else 'removed'}: {n_files} files and {len(done) - n_files} directories; of what ws "
          f"wrote: {', '.join(of_ws) or 'nothing'}")
    if kept:
        print("left in place for you to look at: see above; the list's record (work/made) and its helper "
              "(work/wsm.py) are kept with it, unless named above")
        return 1
    print("DRY RUN: nothing was removed; a cleanup would remove everything this list made" if dry
          else "removed everything this list made")
    return 0


def main(argv):
    cmd, args = argv[1], argv[2:]
    return {"ids": lambda: ids(args), "files": lambda: files(args), "fp": lambda: tree(args[0], False),
            "stamp": lambda: tree(args[0], True), "lockid": lambda: lockid(args[0]), "leaks": leaks,
            "count": lambda: count(args[0]), "made": lambda: made(args[0], args[1:]), "world": lambda: world(args[0]),
            "calls": lambda: calls(args[0], args[1] if len(args) > 1 else None),
            "waitfor": lambda: waitfor(args[0], float(args[1])), "notetext": lambda: print(note_text(int(args[0]))),
            "names": lambda: names(args[0]), "rows": lambda: rows(args[0], int(args[1])),
            "registry": lambda: registry(args[0], args[1:]), "note": lambda: note(args[0], args[1], int(args[2])),
            "tidy": lambda: tidy(args[0]), "lockfile": lambda: lockfile(args[0], args[1] if len(args) > 1 else None),
            "refusal": lambda: refusal(args[0], args[1]), "clean": lambda: clean(args[0], args[1:] == ["dry"])}[cmd]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
'@
$wsmStandin = @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Text; using System.Threading;
// The list's stand-ins and its lock holder, one program under four names: bin\git.exe,
// bin\zoxide.exe, bin\fzf.exe and work\holder.exe. Each finds the scratch directory from where it
// is, and starts nothing. git, zoxide and fzf record what they were given in work\calls, a call a
// line, each written under an exclusive open (tried again for up to 5 s), so that calls at the same
// moment never mix: git answers only -C DIR status --porcelain (no changes), zoxide only query
// --list --score (nothing), and fzf, which has no terminal and reads no keys, reads the rows it is
// given and answers nothing, with 130, as Esc does. holder TAG SECONDS release|abrupt opens the
// scratch lock file that is there (it never makes one), shared for reading and writing as ws opens
// it, locks bytes 0 to 2^63-1 (FileStream.Lock, which is LockFile: the range overlaps the one ws's
// LockFileEx asks for), says so in work\held-TAG and keeps it SECONDS seconds. Then release unlocks
// and closes it, and ends; abrupt ends this process at once without either (TerminateProcess on
// its own process, exit 99), so that the system lets go of the lock.
public static class Standin {
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr process, uint code);
  static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);
  static string Self() { return System.Reflection.Assembly.GetEntryAssembly().Location; }
  static void Note(string root, string line) {
    byte[] b = Utf8.GetBytes(line + "\n"); string f = Path.Combine(root, "work", "calls");
    for (int i = 0; ; i++) {
      try { using (FileStream s = new FileStream(f, FileMode.Append, FileAccess.Write, FileShare.None)) { s.Write(b, 0, b.Length); } return; }
      catch (IOException) { if (i >= 500) throw; Thread.Sleep(10); }
    }
  }
  static bool Tag(string s) {
    if (s.Length == 0 || s.Length > 8) return false;
    foreach (char c in s) { if ((c < 'a' || c > 'z') && (c < '0' || c > '9')) return false; }
    return true;
  }
  public static int Main(string[] args) {
    try { return Run(args); } catch (Exception e) { Console.Error.WriteLine("stand-in: " + e.Message); return 70; }
  }
  static int Run(string[] args) {
    string root = Path.GetDirectoryName(Path.GetDirectoryName(Self()));
    string name = Path.GetFileNameWithoutExtension(Self()).ToLowerInvariant();
    StringBuilder said = new StringBuilder(name + ":"); foreach (string a in args) said.Append(" [").Append(a).Append("]");
    if (name == "git") {
      Note(root, said.ToString());
      if (args.Length == 4 && args[0] == "-C" && args[2] == "status" && args[3] == "--porcelain") return 0;
      Console.Error.WriteLine("git (stand-in): only -C DIR status --porcelain is answered"); return 1;
    }
    if (name == "zoxide") {
      Note(root, said.ToString());
      return args.Length == 3 && args[0] == "query" && args[1] == "--list" && args[2] == "--score" ? 0 : 1;
    }
    if (name == "fzf") {
      string input; using (StreamReader r = new StreamReader(Console.OpenStandardInput(), Utf8)) input = r.ReadToEnd();
      int n = 0; foreach (string raw in input.Split('\n')) { if (raw.TrimEnd('\r').Length > 0) n++; }
      Note(root, "fzf: given " + n + " rows; cancelled, as Esc does (exit 130)"); return 130;
    }
    if (name == "holder") {
      int seconds;
      if (args.Length != 3 || !Tag(args[0]) || !int.TryParse(args[1], out seconds) || seconds < 1 || seconds > 60 || (args[2] != "release" && args[2] != "abrupt")) {
        Console.Error.WriteLine("holder: TAG SECONDS release|abrupt"); return 2;
      }
      FileStream held = new FileStream(Path.Combine(root, "state", "workspaces.lock"), FileMode.Open, FileAccess.ReadWrite, FileShare.ReadWrite);
      held.Lock(0, long.MaxValue);
      File.WriteAllText(Path.Combine(root, "work", "held-" + args[0]), "held\n", Utf8);
      Thread.Sleep(seconds * 1000);
      if (args[2] == "abrupt") TerminateProcess(GetCurrentProcess(), 99);
      held.Unlock(0, long.MaxValue); held.Close(); return 0;
    }
    Note(root, said + " (not a name this stand-in answers to; nothing done)"); return 2;
  }
}
'@
function wsm-h { & $wsmPy -I "$WSM\work\wsm.py" @args }   # the list's helper, run by the pinned Python by its path
function wsm-parts { @($WSM, "$WSM\bin", "$WSM\state", "$WSM\cfg", "$WSM\work", "$WSM\home", "$WSM\tmp") }
function wsm-filelist { @("$WSM\bin\git.exe", "$WSM\bin\zoxide.exe", "$WSM\bin\fzf.exe", "$WSM\work\holder.exe", "$WSM\work\standin.exe", $WSB) }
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
            foreach ($n in 'git', 'zoxide', 'fzf') {
                if ((Get-Command $n -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source -ne "$WSM\bin\$n.exe") { $standinsOk = $false } }
            $noneOk = -not (Get-Command hc, herdr-core, zellij, pueue, mise -CommandType Application -ErrorAction SilentlyContinue)
            # Where Windows looks before PATH: the starting program's directory, the system and Windows
            # directories, and (for some callers) the working directory.
            $extra = @(foreach ($d in (Split-Path -Parent $WSB), [Environment]::SystemDirectory, "$env:SystemRoot\System", $env:SystemRoot, $here) {
                foreach ($n in 'git', 'zoxide', 'fzf', 'hc', 'herdr-core', 'zellij', 'pueue', 'mise') { foreach ($e in '.exe', '.com', '.bat', '.cmd', '') {
                    if (Test-Path -LiteralPath (Join-Path $d "$n$e")) { Join-Path $d "$n$e" } } } })
            if ($extra) { Write-Host "found where Windows looks before PATH: $($extra -join ', ')" }
            $running = @($wsmProcs | Where-Object { -not $_.HasExited })
            if ($running) { Write-Host "a process this list started is still running ($($running.Count)): wait for it to end" }
            $ok = [bool]($idsOk -and $filesOk -and $hereOk -and $leaksOk -and $envOk -and $standinsOk -and $noneOk -and $extra.Count -eq 0 -and $running.Count -eq 0)
        }
    } catch { $ok = $false }
    if (-not $ok) { Write-Host 'STOP: the scratch setup is not in place; exit this shell' }
    return $ok
}
function wsm-begin { $script:wsmN = 0; $script:wsmF = 0; $script:wsmU = 0 }   # a step's checks start afresh
function wsm-pass([bool]$ok, [string]$what) {   # one check: PASS or FAIL, counted for the step's verdict
    $script:wsmN++
    if ($ok) { "PASS: $what" } else { $script:wsmF++; "FAIL: $what" }
}
function wsm-verdict([string]$step) {   # the step's verdict, from its checks; anything not verified is said with it
    $u = if ($wsmU) { "; NOT VERIFIED: $wsmU (see above)" } else { '' }
    if ($wsmN -gt 0 -and $wsmF -eq 0) { "step ${step}: PASS (all $wsmN checks)$u" } else { "step ${step}: FAIL ($wsmF of $wsmN checks failed)$u" }
}
function wsm-start([string]$name, [string]$arguments, [string]$program = $WSB) {
    # A program of the list's (ws unless named) with these arguments (words only: no path, no space
    # in one), its output in work\out-NAME.txt and .err; the process, its handle held from here on
    # (its status is read through it, and its number cannot be given to another meanwhile).
    $p = Start-Process -FilePath $program -ArgumentList $arguments -WorkingDirectory "$WSM\work" -NoNewWindow -PassThru -RedirectStandardOutput "$WSM\work\out-$name.txt" -RedirectStandardError "$WSM\work\out-$name.err" -ErrorAction Stop
    $null = $p.Handle
    $script:wsmProcs += $p
    $p
}
function wsm-exit($p, [int]$seconds) {   # its exit status once it has ended (waited for at most SECONDS), else $null
    if ($p -and $p.WaitForExit($seconds * 1000)) { $p.WaitForExit(); $p.ExitCode } else { $null }
}
function wsm-readonly([int]$notes) {   # the read-only commands but the picker, each checked (P); NOTES: how many writers' texts there may be
    foreach ($c in @(@('list', 'open --list'), @('names', 'open --names'), @('rlist', 'resume --list'), @('rjson', 'resume --json'))) {
        $code = wsm-exit (wsm-start $c[0] $c[1]) 60
        "ws $($c[1]): exit $code"; wsm-pass ($code -eq 0) "ws $($c[1]) exits 0"
        if ($c[0] -eq 'names') { wsm-h names "$WSM\work\out-names.txt"; wsm-pass ($LASTEXITCODE -eq 0) "ws open --names names the world's twelve projects" }
        if ($c[0] -eq 'rjson') { wsm-h rows "$WSM\work\out-rjson.txt" $notes; wsm-pass ($LASTEXITCODE -eq 0) 'ws resume --json has one row for each project, and each note as it is' }
    }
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
        if ($wsbSha -ne $wsmReleased) { throw "$WSB is not the released ws 0.1.20 (SHA-256 $wsbSha); nothing was started" }
        $v = & $WSB --version
        if ($LASTEXITCODE -ne 0 -or $v -notlike 'ws 0.1.20 *') { throw "$WSB does not answer as 0.1.20: $v" }
        "binary: $v, SHA-256 $wsbSha, the released one ($WSB)"
        $script:wsmPy = (mise -C $env:USERPROFILE which python | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or -not $wsmPy -or -not (Test-Path -LiteralPath $wsmPy -PathType Leaf)) { throw "the pinned Python was not found: $wsmPy" }
        & $wsmPy -I -c 'import sys; assert sys.version_info >= (3, 12)'
        if ($LASTEXITCODE -ne 0) { throw "the pinned Python does not run: $wsmPy" }
        $script:WSM = Join-Path $env:TEMP ('ws-manual-0120-' + [guid]::NewGuid().ToString('N'))
        $made = New-Item -ItemType Directory -Path $WSM -ErrorAction Stop
        if ($made.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $WSM -Force -ErrorAction Stop).Count -ne 0) { throw "$WSM is not a new, empty, plain directory" }
        foreach ($p in 'bin', 'state', 'cfg', 'work', 'home', 'tmp') { $null = New-Item -ItemType Directory -Path "$WSM\$p" -ErrorAction Stop }   # (F)
        [IO.File]::WriteAllText("$WSM\work\wsm.py", $wsmHelper)                                                                    # (F)
        $script:wsmPySha = (Get-FileHash -LiteralPath "$WSM\work\wsm.py" -Algorithm SHA256 -ErrorAction Stop).Hash
        wsm-h made $WSM . bin state cfg work home tmp; if ($LASTEXITCODE -ne 0) { throw 'the scratch directories could not be recorded' }   # (F)
        $script:wsmIds = (wsm-h ids @(wsm-parts) | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $wsmIds) { throw 'a part of the scratch directory is not a plain directory' }
        $script:wsmFpState = (wsm-h fp $wsmProdState | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production state could not be fingerprinted: $wsmFpState" }
        $script:wsmFpCfg = (wsm-h fp $wsmProdCfg | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production configuration could not be fingerprinted: $wsmFpCfg" }
        $script:wsmLockProd = (wsm-h lockid $wsmProdState | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production lock file could not be looked at: $wsmLockProd" }
        "production state, before: $wsmFpState"; "production configuration, before: $wsmFpCfg"; "production lock file, before: $wsmLockProd"
        # (F) The stand-ins and the holder: one fixed text, built by Windows PowerShell 5.1 (whose
        # Add-Type writes a console program); its two paths reach that shell as variables, never
        # inside its command.
        [IO.File]::WriteAllText("$WSM\work\standin.cs", $wsmStandin)
        $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $keep = $env:PSModulePath
        try {
            $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
            $env:WSM_CS_SOURCE = "$WSM\work\standin.cs"; $env:WSM_CS_OUTPUT = "$WSM\work\standin.exe"
            $said = & $ps51 -NoProfile -NonInteractive -Command 'Add-Type -Path $env:WSM_CS_SOURCE -OutputAssembly $env:WSM_CS_OUTPUT -OutputType ConsoleApplication' 2>&1
        } finally { $env:PSModulePath = $keep; Remove-Item Env:\WSM_CS_SOURCE, Env:\WSM_CS_OUTPUT -ErrorAction SilentlyContinue }
        if (-not (Test-Path -LiteralPath "$WSM\work\standin.exe" -PathType Leaf)) { throw "the stand-in was not built: $said" }
        foreach ($n in 'git', 'zoxide', 'fzf') { Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\bin\$n.exe" -ErrorAction Stop }
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\work\holder.exe" -ErrorAction Stop
        "lock holder: $WSM\work\holder.exe (the stand-in program, under that name)"
        wsm-h made $WSM bin/git.exe bin/zoxide.exe bin/fzf.exe work/holder.exe work/standin.cs work/standin.exe work/wsm.py; if ($LASTEXITCODE -ne 0) { throw 'the stand-ins could not be recorded' }   # (F)
        wsm-h world $WSM; if ($LASTEXITCODE -ne 0) { throw 'the scratch world could not be made' }   # (F)
        $script:wsmFiles = (wsm-h files @(wsm-filelist) | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $wsmFiles) { throw 'a stand-in, the holder or ws is not a plain file' }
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

Expect `started from: …`, the two production directories (absolute), `binary: ws 0.1.20 (…),
SHA-256 127361de…, the released one (…)`, the two production fingerprints and the production
lock file (as on WSL), `lock holder: …\work\holder.exe (…)`, the `world:` line, then `ready: …`.
Anything else ends with `STOP`: nothing has been changed outside the scratch directory. If setup
had made one (`$WSM` names it), step 10's cleanup removes what it made there, or refuses if it
cannot tell; then run `exit`.

### 2. Read-only, before anything is recorded (P)

```powershell
if (wsm-ready) {
    wsm-begin
    $a = (wsm-h stamp "$WSM\state" | Out-String).Trim(); wsm-pass ($LASTEXITCODE -eq 0) "the scratch state, stamped: $a"
    wsm-readonly 0
    $fzf = 0
    if (-not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected) {
        & $WSB open; $code = $LASTEXITCODE; "ws open (the stand-in picker answered as Esc does): exit $code"
        wsm-pass ($code -eq 0) 'ws open with the picker cancelled exits 0'; $fzf = 1
    } else { $wsmU++; 'NOT VERIFIED: this console''s input or output is redirected, so ws open offers no picker; the cancelled picker was not run' }
    wsm-h calls $WSM $fzf; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
    $b = (wsm-h stamp "$WSM\state" | Out-String).Trim(); wsm-pass ($LASTEXITCODE -eq 0 -and $b -eq $a) "the scratch state is as it was (every entry's identity, size, time and content): $b"
    wsm-pass (-not (Get-Item -LiteralPath "$WSM\state\workspaces.lock" -Force -ErrorAction SilentlyContinue)) 'no workspaces.lock was made'
    wsm-pass (-not (Get-Item -LiteralPath "$WSM\state\workspaces.json" -Force -ErrorAction SilentlyContinue)) 'no registry was made'
    wsm-verdict 2
}
```

As on WSL: `ws … : exit 0` for the four commands, `12 names: …`, `12 rows: …` and `no project
has a note`, `ws open (the stand-in picker answered as Esc does): exit 0`, the stand-ins' calls
(`zoxide … (x5)`, `git … (x24)`, `fzf: given 12 rows; cancelled, … (x1)`), the same stamp
afterwards, no lock file, no registry, and `step 2: PASS (all 12 checks)`.

### 3. Simultaneous registry writers (F)(P)

Eight `ws open --cd`, started one after the other as fast as `Start-Process` starts them (each
is a separate process, running while the next starts), then waited for through their handles.

```powershell
if (wsm-ready) {
    wsm-begin
    $labels = 'alpha', 'beta', 'gamma', 'delta', 'epsilon', 'zeta', 'eta', 'theta'
    $started = @(foreach ($l in $labels) { wsm-start "open-$l" "open --cd -- $l" })
    "started together: ws open --cd -- <project>, for $($labels -join ' ')"
    for ($i = 0; $i -lt $labels.Count; $i++) { $code = wsm-exit $started[$i] 60; wsm-pass ($code -eq 0) "ws open --cd -- $($labels[$i]): exit $code" }
    wsm-h registry $WSM @labels; wsm-pass ($LASTEXITCODE -eq 0) 'the registry, read whole by a JSON parser, holds all eight'
    wsm-h lockfile $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the lock file was made: an ordinary file, empty'
    wsm-h tidy $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'no temporary file was left'
    wsm-h calls $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
    wsm-verdict 3
    $wsmLock = (wsm-h files "$WSM\state\workspaces.lock" | Out-String).Trim()
    if ($LASTEXITCODE -eq 0 -and $wsmLock) { "the lock file, as later steps hold it: $wsmLock" } else { $wsmLock = $null }
}
```

As on WSL (no mode is said: Windows has none to check), and `step 3: PASS (all 12 checks)`.

### 4. Note contention (F)(P)

```powershell
if (wsm-ready) {
    wsm-begin
    $texts = @(foreach ($n in 1..4) { (wsm-h notetext $n | Out-String).Trim() })
    if (-not $wsmLock) { 'STOP: no lock file was recorded in step 3: run step 3 first' }
    elseif (@($texts | Where-Object { $_ -notmatch '^[a-z0-9-]{2000,}$' }).Count -ne 0) { 'STOP: the note texts could not be made; nothing was started' }
    else {
        $started = @(foreach ($n in 1..4) { wsm-start "note-$n" "resume iota --note $($texts[$n - 1])" }) + @(wsm-start 'open-iota' 'open --cd -- iota')
        'started together: four ws resume iota --note <writer''s text>, and ws open --cd -- iota'
        for ($n = 1; $n -le 4; $n++) {
            $code = wsm-exit $started[$n - 1] 60; $said = "$(Get-Content -LiteralPath "$WSM\work\out-note-$n.txt" -Raw -ErrorAction SilentlyContinue)".Trim()
            wsm-pass ($code -eq 0 -and $said -eq 'Note saved for iota') "note ${n}: exit $code, $said" }
        $code = wsm-exit $started[4] 60; wsm-pass ($code -eq 0) "ws open --cd -- iota: exit $code"
        wsm-h registry $WSM alpha beta gamma delta epsilon zeta eta theta iota; wsm-pass ($LASTEXITCODE -eq 0) 'the registry, read whole, holds the eight and iota'
        wsm-h note $WSM iota 4; wsm-pass ($LASTEXITCODE -eq 0) 'iota''s note is exactly one writer''s text, under iota''s recorded name'
        wsm-h tidy $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'no temporary file was left'
        wsm-h lockfile $WSM $wsmLock; wsm-pass ($LASTEXITCODE -eq 0) 'the lock file is the very file step 3 made, still empty'
        wsm-h calls $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
        wsm-verdict 4
    }
}
```

As on WSL, and `step 4: PASS (all 10 checks)`.

### 5. Bounded lock refusal (F)(P)(H)

`holder.exe` holds the scratch lock file for 20 seconds; meanwhile `ws open --cd -- kappa` waits
its 10 seconds and refuses. Then the step waits for the holder to end by itself.

```powershell
if (wsm-ready) {
    wsm-begin; $go = $false
    try {
        if (-not $wsmLock) { throw 'no lock file was recorded in step 3: run step 3 first' }
        if (Test-Path -LiteralPath "$WSM\work\held-5") { throw 'this step has run already' }
        $null = wsm-h lockfile $WSM $wsmLock; if ($LASTEXITCODE -ne 0) { throw 'the lock file is not the one step 3 made' }
        $r = (wsm-h files "$WSM\state\workspaces.json" | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $r) { throw 'the registry is not a plain file' }
        $go = $true
    } catch { "STOP: $_; nothing was started" }
    if ($go) {
        $h = wsm-start 'holder-5' '5 20 release' "$WSM\work\holder.exe"
        wsm-h waitfor "$WSM\work\held-5" 10
        if ($LASTEXITCODE -eq 0) {
            'the holder holds the scratch lock file; it lets go by itself 20 s after it took it'
            $sw = [Diagnostics.Stopwatch]::StartNew(); $code = wsm-exit (wsm-start 'refused' 'open --cd -- kappa') 30; $sw.Stop(); $e = $sw.Elapsed.TotalSeconds
            wsm-pass (-not $h.HasExited) 'the holder still held the lock when ws had answered'
            wsm-pass ($code -eq 1) "ws open --cd -- kappa was refused: exit $code"
            wsm-pass ($e -ge 10 -and $e -lt 12.5) ('it waited {0:N2} s before refusing (the bound is 10 s; expected 10.00 to 12.50 s)' -f $e)
            wsm-h refusal "$WSM\work\out-refused.err" $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the refusal is the one expected, word for word'
            wsm-pass ((Get-Item -LiteralPath "$WSM\work\out-refused.txt").Length -eq 0) 'nothing was printed on standard output (no cd)'
            $now = (wsm-h files "$WSM\state\workspaces.json" | Out-String).Trim(); wsm-pass ($now -eq $r) 'the registry is byte for byte as it was, the same file'
            wsm-h registry $WSM alpha beta gamma delta epsilon zeta eta theta iota; wsm-pass ($LASTEXITCODE -eq 0) 'kappa is not recorded'
            wsm-h lockfile $WSM $wsmLock; wsm-pass ($LASTEXITCODE -eq 0) 'the lock file is the very file, still empty'
            wsm-h tidy $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'no temporary file was left'
        } else { wsm-pass $false "the holder said it held the lock within 10 s (see $WSM\work\out-holder-5.err)" }
        $k = wsm-exit $h 40; wsm-pass ($k -eq 0) "the holder ended by itself and let go: exit $k"
        wsm-h calls $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
        wsm-verdict 5
    }
}
```

As on WSL: the refusal after about 10 seconds with the same words (the path in them
`…\state\workspaces.lock`), the registry byte for byte as it was, then `the holder ended by
itself and let go: exit 0` and `step 5: PASS (all 11 checks)`.

### 6. Recovery after a holder that ended by itself (F)(P)

```powershell
if (wsm-ready) {
    wsm-begin
    if (-not $wsmLock -or -not (Test-Path -LiteralPath "$WSM\work\held-5")) { 'STOP: run step 5 first: its holder must have come and gone' }
    else {
        $sw = [Diagnostics.Stopwatch]::StartNew(); $code = wsm-exit (wsm-start 'open-kappa' 'open --cd -- kappa') 30; $sw.Stop(); $e = $sw.Elapsed.TotalSeconds
        wsm-pass ($code -eq 0) "ws open --cd -- kappa: exit $code"
        wsm-pass ($e -lt 3) ('at once: {0:N2} s (expected under 3 s)' -f $e)
        wsm-h registry $WSM alpha beta gamma delta epsilon zeta eta theta iota kappa; wsm-pass ($LASTEXITCODE -eq 0) 'the registry, read whole, holds kappa too'
        wsm-h lockfile $WSM $wsmLock; wsm-pass ($LASTEXITCODE -eq 0) 'the lock file is the very file, still empty'
        wsm-h tidy $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'no temporary file was left'
        wsm-h calls $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
        wsm-verdict 6
    }
}
```

As on WSL (the bound here is 3 seconds, for a slower first start of a program on Windows), and
`step 6: PASS (all 6 checks)`.

### 7. Recovery after a holder that ended abruptly (F)(P)(H)

`holder.exe` holds the lock and, 3 seconds after taking it, ends its own process without
unlocking or closing (`TerminateProcess`, exit 99); `ws open --cd -- lambda` is started while it
holds. The system lets go of a dead process's lock, "the time it takes … depends upon available
system resources" (Microsoft's `LockFileEx` page): `ws`, waiting, records within its bound.

```powershell
if (wsm-ready) {
    wsm-begin; $go = $false
    try {
        if (-not $wsmLock) { throw 'no lock file was recorded in step 3: run step 3 first' }
        if (Test-Path -LiteralPath "$WSM\work\held-7") { throw 'this step has run already' }
        $null = wsm-h lockfile $WSM $wsmLock; if ($LASTEXITCODE -ne 0) { throw 'the lock file is not the one step 3 made' }
        $go = $true
    } catch { "STOP: $_; nothing was started" }
    if ($go) {
        $h = wsm-start 'holder-7' '7 3 abrupt' "$WSM\work\holder.exe"
        wsm-h waitfor "$WSM\work\held-7" 10
        if ($LASTEXITCODE -eq 0) {
            'the holder holds the scratch lock file; it ends its own process 3 s after it took it, without letting go'
            $sw = [Diagnostics.Stopwatch]::StartNew(); $code = wsm-exit (wsm-start 'open-lambda' 'open --cd -- lambda') 30; $sw.Stop(); $e = $sw.Elapsed.TotalSeconds
            $k = wsm-exit $h 30; wsm-pass ($k -eq 99) "the holder ended its own process abruptly, holding the lock: exit $k"
            wsm-pass ($code -eq 0) "ws open --cd -- lambda: exit $code"
            wsm-pass ($e -ge 1 -and $e -lt 10) ('it waited for the holder, then recorded within the bound: {0:N2} s (expected 1.00 to 10.00 s)' -f $e)
            wsm-h registry $WSM alpha beta gamma delta epsilon zeta eta theta iota kappa lambda; wsm-pass ($LASTEXITCODE -eq 0) 'the registry, read whole, holds lambda too'
            wsm-h lockfile $WSM $wsmLock; wsm-pass ($LASTEXITCODE -eq 0) 'the lock file is the very file, still empty'
            wsm-h tidy $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'no temporary file was left'
        } else { $null = wsm-exit $h 30; wsm-pass $false "the holder said it held the lock within 10 s (see $WSM\work\out-holder-7.err)" }
        wsm-h calls $WSM; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
        wsm-verdict 7
    }
}
```

Expect `the holder ended its own process abruptly, holding the lock: exit 99`, `ws open --cd --
lambda: exit 0`, a wait of about 3 seconds (more if the system takes a moment to let go), eleven
entries, lambda last, the lock file the very file, and `step 7: PASS (all 7 checks)`. A wait
past 10 seconds is a refusal (`exit 1`, `FAIL`): the system had not let go within the bound.

### 8. Read-only again, with everything recorded (P)

```powershell
if (wsm-ready) {
    wsm-begin
    if (-not $wsmLock) { 'STOP: run step 3 first' }
    else {
        $a = (wsm-h stamp "$WSM\state" | Out-String).Trim(); wsm-pass ($LASTEXITCODE -eq 0) "the scratch state, stamped: $a"
        wsm-readonly 4
        $fzf = 0
        if (-not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected) {
            & $WSB open; $code = $LASTEXITCODE; "ws open (the stand-in picker answered as Esc does): exit $code"
            wsm-pass ($code -eq 0) 'ws open with the picker cancelled exits 0'; $fzf = 1
        } else { $wsmU++; 'NOT VERIFIED: this console''s input or output is redirected, so ws open offers no picker; the cancelled picker was not run' }
        wsm-h calls $WSM $fzf; wsm-pass ($LASTEXITCODE -eq 0) 'the stand-ins were asked only what ws is expected to ask'
        $b = (wsm-h stamp "$WSM\state" | Out-String).Trim(); wsm-pass ($LASTEXITCODE -eq 0 -and $b -eq $a) "the registry, the note and the lock file are as they were (identity, size, time, content): $b"
        wsm-h lockfile $WSM $wsmLock; wsm-pass ($LASTEXITCODE -eq 0) 'the lock file is the very file step 3 made, still empty'
        wsm-verdict 8
    }
}
```

As on WSL, and `step 8: PASS (all 11 checks)`.

### 9. Production as it was

```powershell
if (wsm-ready) {
    wsm-begin
    $a = (wsm-h fp $wsmProdState | Out-String).Trim(); $ra = $LASTEXITCODE; $b = (wsm-h fp $wsmProdCfg | Out-String).Trim(); $rb = $LASTEXITCODE
    $l = (wsm-h lockid $wsmProdState | Out-String).Trim(); $rl = $LASTEXITCODE
    "state, before: $wsmFpState"; "state, after:  $a"; "configuration, before: $wsmFpCfg"; "configuration, after:  $b"
    "lock file, before: $wsmLockProd"; "lock file, after:  $l"
    wsm-pass ($ra -eq 0 -and $a -eq $wsmFpState) 'the production state is unchanged'
    wsm-pass ($rb -eq 0 -and $b -eq $wsmFpCfg) 'the production configuration is unchanged'
    wsm-pass ($rl -eq 0 -and $l -eq $wsmLockProd) 'no workspaces.lock was made or replaced in production'
    wsm-verdict 9
}
```

Expect the fingerprints before and after equal and `step 9: PASS (all 3 checks)` (anything you
ran elsewhere meanwhile with your own `ws` changes them legitimately).

### 10. Clean up, then leave the child shell

Paste this, then run `wsm-cleanup`, then `exit`:

```powershell
function wsm-cleanup {   # out of the scratch directory first, to where you started; then the list's own cleanup
    if (-not $WSM -or -not $wsmPy) { 'nothing to clean in this shell'; return }
    foreach ($p in $wsmProcs) { if (-not $p.HasExited) { 'a process this list started is still running; it ends by itself within its bound: wait, then try again'; return } }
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

Expect `removed: 71 files and 33 directories; of what ws wrote: state/workspaces.json,
state/workspaces.lock, state/notes/iota-…….txt` and `removed everything this list made` (four
files more than on WSL: the stand-in's source and program beside the holder, and each holder's
output in two files rather than one). Otherwise each line names what was kept and why, as on
WSL, and nothing is removed recursively. After `exit`, back in your usual terminal, `Get-Location` is where you
started `pwsh`, and nothing there changed: the child shell's environment and directories went
with it.
