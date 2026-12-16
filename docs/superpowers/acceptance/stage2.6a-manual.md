# Stage 2.6a (ws 0.1.18): the owner's manual acceptance

For the owner to perform after deployment, in an ordinary terminal: WSL (bash, in a child
shell) and Windows (PowerShell 7, in a child shell). Nothing here is run by an agent. No real
restic, process-compose or rr is started, no real repository or service is touched, and no
real trace is made: every tool is a stand-in that this list writes into its own scratch
directory, and every repository value is a fake `sentinel-…` text. Run the steps once, in
order.

**How it is kept safe**

- **A child shell, its environment cleaned.** WSL: `env -i` starts it with only `HOME`, `USER`,
  `LOGNAME`, `TERM`, `LANG`, `PATH=/usr/bin:/bin` and the list's own `WSM_*` values. Windows:
  setup removes from the child `pwsh` every `RESTIC_*`, `MISE_*`, `PC_*`, `RR_*`, `_RR_*`,
  `PUEUE_*` and `WS_*` variable and `VISUAL`/`EDITOR`. No value is ever shown. Leaving the child
  shell (`exit`, or closing it) restores everything, whatever state the list is in; nothing
  persistent is set.
- **Production first, read only, by `ws`'s own rules** (`core/paths.rs`: a variable counts only
  when it is not empty; Windows takes no `XDG_*`). The two directories are worked out before
  anything changes, made absolute from the place the list was started, and fingerprinted
  whole: every entry's relative path, kind and mode or attributes, each file's SHA-256; links
  and reparse points are recorded with their targets and never followed. Only "not there" is
  absent; anything that cannot be read means the fingerprint was not collected, and setup
  stops. "Unchanged" is said only when both fingerprints were collected and are equal.
- **Fail-closed setup in a directory of its own.** One new, empty, plain directory of yours
  and its parts (`bin`, `tools`, `state`, `cfg`, `work`, `home`, `tmp`); every write, `chmod`,
  directory and change of directory is checked, and any failure stops setup with nothing
  exported. Setup records the identity (device or volume, inode or file id, birth or creation
  time) of every directory the list makes, and the identity, size and SHA-256 of every stand-in
  and of the active `ws`.
- **One guard before every step.** `wsm_ready` (Windows: `wsm-ready`) answers with exactly one
  yes or no (bash: its status; PowerShell: one Boolean; the STOP message goes to the screen,
  never into the answer). It is yes only when:
  - the scratch root and its parts are the very directories setup made, none a link or reparse
    point, and the working directory is the scratch `work`;
  - every stand-in, the list's helper and the active `ws` are still the plain files setup
    recorded (identity and SHA-256);
  - every override is in place, `mise` (and on WSL `rr`) resolves to the stand-in, and `restic`
    and `process-compose` resolve to nothing; on Windows also nothing of those names is in
    `ws.exe`'s directory, the system directories, the Windows directory or the working
    directory (where Windows looks before `PATH`);
  - no inherited tool setting is in the environment, and no `mise-env` file is left over.
- **Stand-ins that start only what is allowed.** The stand-in mise starts only the `ws`
  recorded at setup (its path and SHA-256 checked again) or the scratch restic and
  process-compose; anything else is refused. The stand-in restic says whether the repository
  is "the expected fake value", "another value (not shown)" or "unset", never a value.
- **Bounded, harmless workloads.** Only the Ctrl-C step runs one: a stand-in carrying the marker
  `ws-manual-0118` that ends by itself within 20 seconds whatever happens.
- **Cleanup of what this list made, and nothing else.** It works from setup's record: every
  directory above a file is checked to be the one the list made (not a link or junction, not
  replaced) before the file is touched; only the known files are deleted, each deletion
  checked; directories go only once empty. A missing entry is skipped, one that cannot be
  looked at is kept and named, anything unexpected is kept and named, and "removed everything"
  is said only when nothing was kept.

Legend: **(F)** writes files in the scratch directory, **(P)** starts processes (`ws` and the
stand-ins). A step without one only reads.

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
WSM_OK=0; WSM=; WSM_IDS=; WSM_FILES=; WSM_PY=; WSM_PY_SHA=; WSB=; WSB_SHA=
wsm_abs() {     # a path as ws takes it: a relative one is under the place this list was started from
  case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s/%s\n' "$WSM_START_DIR" "$1" ;; esac
}
wsm_h() { "$WSM_PY" -I "$WSM/work/wsm.py" "$@"; }   # the list's helper, run by the pinned Python by its path
wsm_ids() { wsm_h ids "$WSM" "$WSM/bin" "$WSM/tools" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp"; }
wsm_fileids() { wsm_h files "$WSM/bin/mise" "$WSM/bin/rr" "$WSM/tools/restic" "$WSM/tools/process-compose" "$WSB"; }
wsm_ready() {   # every step starts with it: its status is the answer; the diagnostic goes to stderr
  local ids files here work
  hash -r
  if [ "${WSM_OK-}" = 1 ] && [ -n "${WSM-}" ] && [ -n "${WSM_IDS-}" ] && [ -n "${WSM_FILES-}" ] &&
    [ "$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64)" = "$WSM_PY_SHA" ] &&
    ids=$(wsm_ids) && [ "$ids" = "$WSM_IDS" ] && files=$(wsm_fileids) && [ "$files" = "$WSM_FILES" ] &&
    here=$(wsm_h ids .) && work=$(wsm_h ids "$WSM/work") && [ "$here" = "$work" ] && [ "$(pwd -P)" = "$WSM/work" ] &&
    [ "$HOME" = "$WSM/home" ] && [ "${WS_STATE_DIR-}" = "$WSM/state" ] && [ "${WS_CONFIG_DIR-}" = "$WSM/cfg" ] &&
    [ "${TMPDIR-}" = "$WSM/tmp" ] && [ "$PATH" = "$WSM/bin:/usr/bin:/bin" ] &&
    [ "$(command -v mise)" = "$WSM/bin/mise" ] && [ "$(command -v rr)" = "$WSM/bin/rr" ] &&
    [ -z "$(command -v restic)" ] && [ -z "$(command -v process-compose)" ] &&
    [ ! -e "$WSM/work/mise-env" ] && [ ! -L "$WSM/work/mise-env" ] && wsm_h leaks >&2; then return 0; fi
  echo "STOP: the scratch setup is not in place; exit this shell" >&2; return 1
}
wsm_calls() {   # what the stand-ins were given since last asked, then forget it (F)
  if [ ! -e "$WSM/work/calls" ]; then echo "(no calls)"; return 0; fi
  [ -f "$WSM/work/calls" ] && [ ! -L "$WSM/work/calls" ] && /usr/bin/cat -- "$WSM/work/calls" && : >"$WSM/work/calls" ||
    { echo "NOT READ: $WSM/work/calls"; return 1; }
}
wsm_setup() {
  local v
  [ -z "${WSM-}" ] || { echo "STOP: setup has already run in this shell; exit it and start again"; return 1; }
  WSM_OK=0
  case "${WSM_START_DIR-}" in /*) ;; *) echo "STOP: start this child shell with the command in step 0"; return 1 ;; esac
  [ -n "${WSM_PROD_STATE-}" ] && [ -n "${WSM_PROD_CFG-}" ] || { echo "STOP: start this child shell with the command in step 0"; return 1; }
  WSM_PROD_STATE=$(wsm_abs "$WSM_PROD_STATE"); WSM_PROD_CFG=$(wsm_abs "$WSM_PROD_CFG")
  echo "production state: $WSM_PROD_STATE"; echo "production configuration: $WSM_PROD_CFG"
  WSB=$(readlink -f -- "$HOME/.local/bin/ws") && [ -f "$WSB" ] && [ ! -L "$WSB" ] || { WSB=; echo "STOP: the active ws cannot be resolved"; return 1; }
  v=$("$WSB" --version </dev/null) || { echo "STOP: $WSB does not answer"; return 1; }
  case "$v" in "ws 0.1.18 "*) echo "binary: $v ($WSB)" ;; *) echo "STOP: the active ws is not 0.1.18: $v"; return 1 ;; esac
  WSB_SHA=$(/usr/bin/sha256sum <"$WSB" | /usr/bin/cut -c1-64) && [ "${#WSB_SHA}" = 64 ] || { echo "STOP: $WSB could not be read"; return 1; }
  WSM_PY=$("$HOME/.local/bin/mise" -C "$HOME" which python </dev/null) && WSM_PY=$(readlink -f -- "$WSM_PY") && [ -f "$WSM_PY" ] &&
    "$WSM_PY" -I -c 'import sys; assert sys.version_info >= (3, 11)' || { echo "STOP: the pinned Python is not usable: $WSM_PY"; return 1; }
  WSM=$(/usr/bin/mktemp -d /tmp/ws-manual-0118.XXXXXX) && [ -n "$WSM" ] || { WSM=; echo "STOP: mktemp failed"; return 1; }
  if [ -L "$WSM" ] || [ ! -d "$WSM" ] || [ ! -O "$WSM" ] || [ -n "$(ls -A -- "$WSM")" ] ||
    [ "$(cd -- "$WSM" && pwd -P)" != "$WSM" ]; then echo "STOP: $WSM is not a new, empty directory of yours"; return 1; fi
  /usr/bin/mkdir -- "$WSM/bin" "$WSM/tools" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp" ||
    { echo "STOP: could not make the scratch directory's parts"; return 1; }                                    # (F)
  cat >"$WSM/work/wsm.py" <<'PY' || { echo "STOP: could not write the helper"; return 1; }                     # (F)
"""The stage 2.6a acceptance list's helper (written into its scratch directory by setup, run by
the pinned Python by its path). Everything only reads, except `made` (which appends to the
list's own record of the directories it made) and `clean` (which removes only what the list
made). Nothing prints an environment variable's value.

  ids PATH...       identities of plain directories (not a link or reparse point), or exit 1
  files PATH...     identity, size and SHA-256 of plain files (not a link or reparse point), or exit 1
  fp DIR            a fingerprint of a whole directory: "absent: DIR" only when it is not there,
                    "NOT COLLECTED: ..." and exit 1 for anything that could not be read
  leaks             the names of inherited tool settings (never their values); exit 1 if any
  count DIR         how many entries DIR holds, and their names; exit 1 if it cannot be listed
  key DIR           the services key, the Windows port and the path they are made from
  made ROOT REL...  record that the list made these directories (plain ones only)
  clean ROOT        remove what the list made, and nothing else
"""
import hashlib
import os
import re
import stat
import subprocess
import sys

REPARSE = 0x400
WINDOWS = os.name == "nt"
KNOWN_FILES = [  # (path under the root, what it must be), removed by `clean`
    ("bin/mise", "file"), ("bin/rr", "file"), ("tools/restic", "file"), ("tools/process-compose", "file"),
    ("bin/mise.exe", "file"), ("tools/restic.exe", "file"), ("tools/process-compose.exe", "file"),
    ("work/standin.cs", "file"), ("work/standin.exe", "file"), ("work/allowed-ws", "file"),
    ("work/expected-repository", "file"), ("work/calls", "file"), ("work/restic-mode", "file"),
    ("work/mise-env", "file"), ("work/ctrlc-cleanup", "file"), ("cfg/backup.toml", "file"),
    ("work/full/x", "file"), ("work/link", "link"), ("work/junction", "link"),
]
LAST = [("work/made", "file"), ("work/wsm.py", "file")]   # the record, then this helper
SETTINGS = re.compile(r"^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_)", re.I)
ALLOWED_WS = {"WS_STATE_DIR", "WS_CONFIG_DIR"}


def show(path):  # a path as text: unprintable characters escaped, nothing else changed
    return "'" + "".join(c if c.isprintable() else c.encode("unicode_escape", "backslashreplace").decode("ascii")
                         for c in str(path)) + "'"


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
    if birth is None:  # Linux: Python does not say; coreutils does (statx)
        out = subprocess.run(["/usr/bin/stat", "-c", "%W", "--", path], capture_output=True, text=True)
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
    names = sorted(n for n in os.environ if SETTINGS.match(n)
                   or (n.upper().startswith("WS_") and n.upper() not in ALLOWED_WS)
                   or n.upper() in ("VISUAL", "EDITOR"))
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
    print(f"left in {path}: {len(names)}" + (f" ({', '.join(map(show, names))})" if names else ""))
    return 0


def key(path):
    real = os.path.realpath(path)
    k = hashlib.sha256(real.encode()).hexdigest()[:12]
    print(f"{k} {20000 + int(k, 16) % 30000} {real}")
    return 0


def made(root, rels):
    lines = []
    for rel in rels:
        p = os.path.join(root, *rel.split("/"))
        try:
            st = os.lstat(p)
        except OSError:
            print(f"STOP: {show(p)} is not there")
            return 1
        if kind(st) != "dir":
            print(f"STOP: {show(p)} is not a plain directory")
            return 1
        lines.append(f"{rel}\t{ident(p, st)}\n")
    with open(os.path.join(root, "work", "made"), "a", encoding="utf-8") as fh:
        fh.writelines(lines)
    return 0


def clean(root):
    try:
        with open(os.path.join(root, "work", "made"), encoding="utf-8") as fh:
            record = dict(line.rstrip("\n").split("\t") for line in fh if "\t" in line)
    except OSError as error:
        print(f"REFUSED: the list's record of what it made could not be read ({error.strerror})")
        return 1
    kept = []

    def look(rel):  # (kind, stat) or ("missing", None) or ("inaccessible", error)
        p = os.path.join(root, *rel.split("/")) if rel != "." else root
        try:
            st = os.lstat(p)
            return kind(st), st, p
        except FileNotFoundError:
            return "missing", None, p
        except OSError as error:
            return "inaccessible", error, p

    def same_dir(rel):  # the directory the list made, still there as it was
        k, st, p = look(rel)
        return k == "dir" and record.get(rel) == ident(p, st)

    def ancestors_ok(rel):  # every directory above `rel` is the one the list made; "missing" if one is gone
        parts = rel.split("/")[:-1]
        for i in range(0, len(parts) + 1):
            a = "/".join(parts[:i]) or "."
            k, st, p = look(a)
            if k == "missing":
                return "missing"
            if not same_dir(a):
                kept.append(f"kept: {show(p)} is not the directory this list made (or is a link); nothing under it was touched")
                return "no"
        return "yes"

    if not same_dir(".") or any(not same_dir(part) for part in ("bin", "tools", "state", "cfg", "work", "home", "tmp")
                                if look(part)[0] != "missing"):
        print("REFUSED: the scratch directory or a part of it is not what setup made (or is a link)")
        return 1
    for rel, want in KNOWN_FILES + LAST:
        if ancestors_ok(rel) != "yes":
            continue
        k, st, p = look(rel)
        if k == "missing":
            continue
        if k == "inaccessible":
            kept.append(f"kept: {show(p)} could not be looked at ({st.strerror})")
            continue
        if k != want:
            kept.append(f"kept, unexpected: {show(p)} is a {k}")
            continue
        try:
            if k == "link" and WINDOWS and stat.S_ISDIR(st.st_mode):
                os.rmdir(p)  # a junction, removed as itself
            else:
                os.unlink(p)
        except OSError as error:
            kept.append(f"kept: {show(p)} could not be removed ({error.strerror})")
    dirs = sorted((rel for rel in record if rel != "."), key=lambda r: r.count("/"), reverse=True) + ["."]
    for rel in dirs:
        if rel != "." and ancestors_ok(rel) != "yes":
            continue
        k, st, p = look(rel)
        if k == "missing":
            continue
        if not same_dir(rel):
            kept.append(f"kept: {show(p)} is not the directory this list made (or is a link)")
            continue
        try:
            os.rmdir(p)
        except OSError as error:
            try:
                left = ", ".join(map(show, sorted(os.listdir(p))))
            except OSError as listing:
                left = f"(could not be listed: {listing.strerror})"
            kept.append(f"kept (not removed: {error.strerror}): {show(p)}: {left}")
    for line in kept:
        print(line)
    print("left in place for you to look at: see above" if kept else "removed everything this list made")
    return 1 if kept else 0


def main(argv):
    cmd, args = argv[1], argv[2:]
    return {"ids": lambda: ids(args), "files": lambda: files(args), "fp": lambda: fp(args[0]),
            "leaks": leaks, "count": lambda: count(args[0]), "key": lambda: key(args[0]),
            "made": lambda: made(args[0], args[1:]), "clean": lambda: clean(args[0])}[cmd]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
PY
  WSM_PY_SHA=$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64) && [ "${#WSM_PY_SHA}" = 64 ] || { echo "STOP: the helper could not be read"; return 1; }
  wsm_h made "$WSM" . bin tools state cfg work home tmp || { echo "STOP: the scratch directories could not be recorded"; return 1; }   # (F)
  WSM_IDS=$(wsm_ids) || { WSM_IDS=; echo "STOP: a part of the scratch directory is not a plain directory"; return 1; }
  WSM_FP_STATE=$(wsm_h fp "$WSM_PROD_STATE") || { echo "$WSM_FP_STATE"; echo "STOP: the production state could not be fingerprinted"; return 1; }
  WSM_FP_CFG=$(wsm_h fp "$WSM_PROD_CFG") || { echo "$WSM_FP_CFG"; echo "STOP: the production configuration could not be fingerprinted"; return 1; }
  echo "production state, before: $WSM_FP_STATE"; echo "production configuration, before: $WSM_FP_CFG"
  # (F) The stand-ins. Each writes what it was given to $WSM/work/calls. mise: `which` names the
  # scratch restic; `exec` sets the lines of $WSM/work/mise-env over its environment (as a
  # configuration's [env] would) and starts only the ws recorded here (its SHA-256 checked
  # again) or the scratch restic or process-compose. restic: as $WSM/work/restic-mode says.
  cat >"$WSM/bin/mise" <<EOF || { echo "STOP: could not write the mise stand-in"; return 1; }
#!/bin/sh
{ printf 'mise:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n'; } >>"$WSM/work/calls" || exit 70
[ "\$1" = -C ] && shift 2
case "\$1" in
  which) printf '%s\n' "$WSM/tools/restic"; exit 0 ;;
  exec) shift 2; [ "\$1" = -- ] && shift
        if [ -f "$WSM/work/mise-env" ]; then while IFS= read -r l; do export "\$l"; done <"$WSM/work/mise-env"; fi
        PATH="$WSM/tools:\$PATH"; export PATH
        case "\$1" in
          "$WSB") [ "\$(/usr/bin/sha256sum <"$WSB" | /usr/bin/cut -c1-64)" = "$WSB_SHA" ] ||
                    { echo "mise (stand-in): $WSB is not the ws verified at setup; nothing started" >&2; exit 126; }
                  exec "\$@" ;;
          restic | process-compose) p=\$1; shift; exec "$WSM/tools/\$p" "\$@" ;;
          *) echo "mise (stand-in): it starts only the verified ws, restic or process-compose; nothing started" >&2; exit 127 ;;
        esac ;;
esac
exit 0
EOF
  cat >"$WSM/tools/restic" <<EOF || { echo "STOP: could not write the restic stand-in"; return 1; }
#!/bin/sh
exp=\$(/usr/bin/cat "$WSM/work/expected-repository") || exit 70
if [ -z "\${RESTIC_REPOSITORY+x}" ]; then repo=unset; elif [ "\$RESTIC_REPOSITORY" = "\$exp" ]; then repo="the expected fake value"; else repo="another value (not shown)"; fi
if [ -z "\${RESTIC_REPOSITORY_FILE+x}" ]; then file=unset; else file=set; fi
if [ -z "\${WS_RESTIC_INTENT+x}" ]; then intent=absent; else intent=present; fi
{ printf 'restic:'; for a in "\$@"; do printf ' [%s]' "\$a"; done
  printf '\n  cwd [%s]; RESTIC_REPOSITORY: %s; RESTIC_REPOSITORY_FILE: %s; WS_RESTIC_INTENT: %s\n' "\$PWD" "\$repo" "\$file" "\$intent"; } >>"$WSM/work/calls" || exit 70
target=; prev=; for a in "\$@"; do [ "\$prev" = --target ] && target=\$a; prev=\$a; done
case "\$(/usr/bin/cat "$WSM/work/restic-mode" 2>/dev/null)" in
  tree) [ -n "\$target" ] && /usr/bin/mkdir -p -- "\$target/d/e" && printf x >"\$target/d/f" &&
          /usr/bin/chmod 444 -- "\$target/d/f" && /usr/bin/chmod 555 -- "\$target/d" || exit 1 ;;
  workload) trap 'echo ws-manual-0118: cleaned up; : >"$WSM/work/ctrlc-cleanup"; exit 3' INT
            echo ws-manual-0118: waiting; /usr/bin/sleep 20 & wait; exit 0 ;;
esac
exit 0
EOF
  cat >"$WSM/tools/process-compose" <<EOF || { echo "STOP: could not write the process-compose stand-in"; return 1; }
#!/bin/sh
{ printf 'process-compose:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n  cwd [%s]\n' "\$PWD"; } >>"$WSM/work/calls" || exit 70
exit 0
EOF
  cat >"$WSM/bin/rr" <<EOF || { echo "STOP: could not write the rr stand-in"; return 1; }
#!/bin/sh
{ printf 'rr:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n'
  if [ -n "\${_RR_TRACE_DIR-}" ]; then printf '  trace store [%s] mode %s\n' "\$_RR_TRACE_DIR" "\$(/usr/bin/stat -c %a -- "\$_RR_TRACE_DIR")"; fi; } >>"$WSM/work/calls" || exit 70
trace=; prev=; for a in "\$@"; do [ "\$prev" = -o ] && trace=\$a; prev=\$a; done
if [ "\$1" = record ] && [ -n "\$trace" ]; then /usr/bin/mkdir -p -- "\$trace" && printf 'a stand-in trace\n' >"\$trace/data" || exit 1; fi
exit 0
EOF
  printf '%s' "$WSM/sentinel-repository" >"$WSM/work/expected-repository" || { echo "STOP: could not write the expected fake value"; return 1; }   # (F)
  /usr/bin/chmod 755 -- "$WSM/bin/mise" "$WSM/bin/rr" "$WSM/tools/restic" "$WSM/tools/process-compose" || { echo "STOP: chmod failed"; return 1; }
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

Expect the two production directories (absolute), `binary: ws 0.1.18 (…)`, the two production
fingerprints (each a digest and its counts, or `absent: …` only for a directory that is not
there), then `ready: …`. Anything else ends with `STOP`: run `exit`; nothing has been changed
outside the scratch directory, if one was made.

### 2. Backup configuration and arguments (F)(P)

```bash
wsm_ready && { VISUAL=/usr/bin/cat EDITOR=/usr/bin/cat "$WSB" backup config; echo "exit: $?"; }
wsm_ready && if /usr/bin/mkdir -- "$WSM/work/notes dir" "$WSM/work/-dash" && wsm_h made "$WSM" "work/notes dir" work/-dash &&
  printf '%s\n' "repository = \"$WSM/sentinel-repository\"" "paths = [\"$WSM/work/notes dir\", \"$WSM/work/-dash\"]" 'exclude = ["a b", "--not-an-option"]' >"$WSM/cfg/backup.toml"
then "$WSB" backup run --dry-run; echo "exit: $?"; wsm_calls; else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect: the template shown (written into the scratch configuration, which had none; the editor
is `cat`, given for that one command), `exit: 0`; then `exit: 0` and three calls: `mise: [-C]
[<scratch>/home] [which] [--tool] [restic] [restic]`; `mise: … [exec] [restic] [--] [<ws>]
[_restic] [<scratch>/tools/restic] [backup] [--dry-run] …`; and `restic: [backup] [--dry-run]
[--exclude] [a b] [--exclude] [--not-an-option] [--] [<scratch>/work/notes dir]
[<scratch>/work/-dash]`, word for word, with `RESTIC_REPOSITORY: the expected fake value`,
`RESTIC_REPOSITORY_FILE: unset` and `WS_RESTIC_INTENT: absent` (taken out before restic). The
repository is in no argument.

### 3. Two repository sources refused (P)

```bash
wsm_ready && { RESTIC_REPOSITORY=sentinel-env-repository "$WSB" backup snapshots; echo "exit: $?"; wsm_calls; }
```

Expect `ws: a repository is named in more than one place (repository in … and
RESTIC_REPOSITORY): …`, `exit: 2`, no value shown, and `(no calls)`: nothing was started.

### 4. mise changing the repository refused (F)(P)

```bash
wsm_ready && if printf 'RESTIC_REPOSITORY=sentinel-changed-by-mise\n' >"$WSM/work/mise-env"
then "$WSB" backup snapshots; echo "exit: $?"; wsm_calls; rm -- "$WSM/work/mise-env" || echo "STOP: $WSM/work/mise-env could not be removed; the next steps refuse until it is"
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect `ws: restic would be given another value of RESTIC_REPOSITORY than ws chose: it was
changed after ws chose it (mise sets its configured environment in between): restic was not
started`, `exit: 2`, and only the two `mise:` calls (no `restic:` line). No value is shown.

### 5. Restore targets (F)(P)

```bash
wsm_ready && if /usr/bin/mkdir -- "$WSM/work/full" "$WSM/work/empty" && wsm_h made "$WSM" work/full work/empty &&
  : >"$WSM/work/full/x" && /usr/bin/ln -s -- "$WSM/work/empty" "$WSM/work/link" && [ -L "$WSM/work/link" ]
then for t in "$WSM/work/link" "$WSM/work/link/" "$WSM/work/full" "$WSM/work/no/such"; do "$WSB" backup restore latest --target "$t"; echo "exit: $?"; done; wsm_calls
else echo "STOP: preparing this step failed; nothing was run"; fi
wsm_ready && { "$WSB" backup restore latest --target "$WSM/work/new"; echo "exit: $?"; wsm_calls; if wsm_h made "$WSM" work/new; then /usr/bin/stat -c 'made: %n %a' -- "$WSM/work/new"; else echo "NOT made as a plain directory"; fi; }
```

Expect four refusals, each `exit: 2` (a link, with and without the trailing separator; a
directory with something in it; a target whose parent is absent) and `(no calls)`; then
`Restoring into <scratch>/work/new`, `exit: 0`, `restic: [restore] [--target]
[<scratch>/work/new] [--overwrite] [never] [--verify] [--] [latest]`, and `made: … 700`.

### 6. The verify drill's own directory, filled and removed (F)(P)

```bash
wsm_ready && if printf 'tree\n' >"$WSM/work/restic-mode"
then "$WSB" backup verify; echo "exit: $?"; : >"$WSM/work/restic-mode" || echo "STOP: restic-mode could not be emptied"; wsm_calls; wsm_h count "$WSM/tmp"
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect `Restore check passed; temporary restored files removed.`, `exit: 0`, a `restic:` call
whose `--target` is a `ws-restore-check-…` directory under `<scratch>/tmp`, and `left in
<scratch>/tmp: 0` (the stand-in left a read-only file in a read-only directory there).

### 7. Ctrl-C during a bounded workload (F)(P)

```bash
wsm_ready && if printf 'workload\n' >"$WSM/work/restic-mode"
then "$WSB" backup verify; echo "exit: $?"; : >"$WSM/work/restic-mode" || echo "STOP: restic-mode could not be emptied"
else echo "STOP: preparing this step failed; nothing was run"; fi
```

When `ws-manual-0118: waiting` appears, press **Ctrl-C** once. Then:

```bash
wsm_ready && { wsm_calls >/dev/null; wsm_h count "$WSM/tmp"; if [ -f "$WSM/work/ctrlc-cleanup" ]; then echo "the workload's own handler ran"; else echo "the workload's handler did not run"; fi; }
```

**Required**: `ws` waits for the workload and is not forced to end it; there is no `Restore
check passed`; `left in <scratch>/tmp: 0`. **Depends on the workload**: if its handler ran,
`ws-manual-0118: cleaned up` appears and `exit: 3` (its own status, kept); if it did not run,
`exit: 130`. The workload ends by itself within 20 seconds whatever happens.

### 8. Services: the exact socket, log, directory and words (F)(P)

```bash
wsm_ready && if /usr/bin/mkdir -- "$WSM/work/proj" "$WSM/work/proj/.git" && wsm_h made "$WSM" work/proj work/proj/.git &&
  k=$(wsm_h key "$WSM/work/proj") && read -r WSM_KEY WSM_PORT WSM_REAL <<<"$k" && [ "$WSM_REAL" = "$WSM/work/proj" ]
then
  ( cd -- "$WSM/work/proj" && [ "$(pwd -P)" = "$WSM/work/proj" ] && exec "$WSB" services ); echo "exit: $?"
  ( cd -- "$WSM/work/proj" && [ "$(pwd -P)" = "$WSM/work/proj" ] && exec "$WSB" services process restart 'a b' -- -x ); echo "exit: $?"
  s="$WSM/state/services/$WSM_KEY"
  want=$(printf 'process-compose: [--use-uds] [--unix-socket] [%s.sock] [--log-file] [%s.log] [up]\n  cwd [%s]\nprocess-compose: [--use-uds] [--unix-socket] [%s.sock] [--log-file] [%s.log] [process] [restart] [a b] [--] [-x]\n  cwd [%s]' "$s" "$s" "$WSM/work/proj" "$s" "$s" "$WSM/work/proj")
  got=$(/usr/bin/grep -A1 --no-group-separator -- '^process-compose:' "$WSM/work/calls")
  wsm_calls; echo "key $WSM_KEY (the SHA-256 of $WSM_REAL): $(if [ "$got" = "$want" ]; then echo "the exact socket, log, directory and words"; else echo "NOT as expected"; fi)"
  wsm_h made "$WSM" state/services || echo "NOTE: $WSM/state/services is not a plain directory"
else echo "STOP: preparing this step failed; nothing was run"; fi
```

Expect `exit: 0` twice, the two `process-compose:` calls (and two `mise:` calls), and `key <the
first 12 hex digits of the project path's SHA-256> (…): the exact socket, log, directory and
words`: `<scratch>/state/services/<key>.sock` and `.log`, the project's directory, `up`, then
`process restart 'a b' -- -x`, word for word.

### 9. Debug: record, replay, check (F)(P)

```bash
wsm_ready && { "$WSB" debug record -- prog 'a b' --flag; echo "exit: $?"; "$WSB" debug replay -- -a; echo "exit: $?"; "$WSB" debug check; echo "exit: $?"; wsm_calls; wsm_h count "$WSM/tmp"; }
```

Expect `rr: [record] [prog] [a b] [--flag]`, `rr: [replay] [-a]`, then the check's banner,
`rr: [record] [-o] [<scratch>/tmp/ws-rr-check-…/trace] [/usr/bin/true]` with `trace store [<the
same ws-rr-check-… directory>] mode 700`, and `rr: [replay] [-a] [<the same trace>]`; three
times `exit: 0`; `left in <scratch>/tmp: 0`.

### 10. Production state and configuration are as they were

```bash
wsm_ready && { a=$(wsm_h fp "$WSM_PROD_STATE"); ra=$?; b=$(wsm_h fp "$WSM_PROD_CFG"); rb=$?
  echo "state, before: $WSM_FP_STATE"; echo "state, after:  $a"; echo "configuration, before: $WSM_FP_CFG"; echo "configuration, after:  $b"
  if [ "$ra" = 0 ] && [ "$rb" = 0 ] && [ "$a" = "$WSM_FP_STATE" ] && [ "$b" = "$WSM_FP_CFG" ]; then echo "production unchanged"; else echo "NOT shown to be unchanged"; fi; }
```

(Anything you ran elsewhere meanwhile with your own `ws` changes them legitimately.)

### 11. Clean up, then leave the child shell

Paste, then run `wsm_cleanup`:

```bash
wsm_cleanup() {   # out of the scratch directory first; then the list's own cleanup, which works from setup's record
  [ -n "${WSM-}" ] && [ -n "${WSM_PY-}" ] || { echo "nothing to clean in this shell"; return 1; }
  cd -- / || return 1
  if /usr/bin/pgrep -f -- "$WSM/" >/dev/null; then echo "a stand-in is still running; wait, then try again:"; /usr/bin/pgrep -af -- "$WSM/"; return 1; fi
  [ "$(/usr/bin/sha256sum <"$WSM/work/wsm.py" | /usr/bin/cut -c1-64)" = "$WSM_PY_SHA" ] || { echo "REFUSED: the list's helper is not the one setup wrote"; return 1; }
  "$WSM_PY" -I "$WSM/work/wsm.py" clean "$WSM"
}
```

Expect `removed everything this list made`. Otherwise each line names what was kept and why
(a missing entry is not reported: it was never made or is already gone).

Then:

```bash
exit
```

Leaving the child shell restores your shell whether or not the cleanup could finish.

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
Set-PSReadLineOption -HistorySaveStyle SaveNothing      # this child shell keeps no history file (this session only)
$wsmOk = $false; $WSM = $null; $wsmIds = $null; $wsmFiles = $null; $wsmPy = $null; $wsmPySha = $null; $wsbSha = $null
# By ws's rules (core/paths.rs), now, before anything changes: a variable counts only when it is not
# empty; a relative one is made absolute from this location.
$wsmStart = if ((Get-Location).Provider.Name -eq 'FileSystem') { (Get-Location).ProviderPath } else { $null }
if (-not $wsmStart) { Write-Host 'STOP: start pwsh from a file-system location; setup will refuse' }
function wsm-abs([string]$path) { [IO.Path]::GetFullPath($path, $wsmStart) }
$WSB = "$env:LOCALAPPDATA\workstation\bin\ws.exe"       # the active ws (activation's copy), by its absolute path
$wsmProdState = if (-not $wsmStart) { $null } elseif ($env:WS_STATE_DIR) { wsm-abs $env:WS_STATE_DIR } elseif ($env:LOCALAPPDATA) { wsm-abs (Join-Path $env:LOCALAPPDATA 'workstation') } else { wsm-abs (Join-Path $env:USERPROFILE 'AppData\Local\workstation') }
$wsmProdCfg = if (-not $wsmStart) { $null } elseif ($env:WS_CONFIG_DIR) { wsm-abs $env:WS_CONFIG_DIR } else { wsm-abs (Join-Path $env:USERPROFILE '.config\workstation') }
$wsmHelper = @'
"""The stage 2.6a acceptance list's helper (written into its scratch directory by setup, run by
the pinned Python by its path). Everything only reads, except `made` (which appends to the
list's own record of the directories it made) and `clean` (which removes only what the list
made). Nothing prints an environment variable's value.

  ids PATH...       identities of plain directories (not a link or reparse point), or exit 1
  files PATH...     identity, size and SHA-256 of plain files (not a link or reparse point), or exit 1
  fp DIR            a fingerprint of a whole directory: "absent: DIR" only when it is not there,
                    "NOT COLLECTED: ..." and exit 1 for anything that could not be read
  leaks             the names of inherited tool settings (never their values); exit 1 if any
  count DIR         how many entries DIR holds, and their names; exit 1 if it cannot be listed
  key DIR           the services key, the Windows port and the path they are made from
  made ROOT REL...  record that the list made these directories (plain ones only)
  clean ROOT        remove what the list made, and nothing else
"""
import hashlib
import os
import re
import stat
import subprocess
import sys

REPARSE = 0x400
WINDOWS = os.name == "nt"
KNOWN_FILES = [  # (path under the root, what it must be), removed by `clean`
    ("bin/mise", "file"), ("bin/rr", "file"), ("tools/restic", "file"), ("tools/process-compose", "file"),
    ("bin/mise.exe", "file"), ("tools/restic.exe", "file"), ("tools/process-compose.exe", "file"),
    ("work/standin.cs", "file"), ("work/standin.exe", "file"), ("work/allowed-ws", "file"),
    ("work/expected-repository", "file"), ("work/calls", "file"), ("work/restic-mode", "file"),
    ("work/mise-env", "file"), ("work/ctrlc-cleanup", "file"), ("cfg/backup.toml", "file"),
    ("work/full/x", "file"), ("work/link", "link"), ("work/junction", "link"),
]
LAST = [("work/made", "file"), ("work/wsm.py", "file")]   # the record, then this helper
SETTINGS = re.compile(r"^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_)", re.I)
ALLOWED_WS = {"WS_STATE_DIR", "WS_CONFIG_DIR"}


def show(path):  # a path as text: unprintable characters escaped, nothing else changed
    return "'" + "".join(c if c.isprintable() else c.encode("unicode_escape", "backslashreplace").decode("ascii")
                         for c in str(path)) + "'"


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
    if birth is None:  # Linux: Python does not say; coreutils does (statx)
        out = subprocess.run(["/usr/bin/stat", "-c", "%W", "--", path], capture_output=True, text=True)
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
    names = sorted(n for n in os.environ if SETTINGS.match(n)
                   or (n.upper().startswith("WS_") and n.upper() not in ALLOWED_WS)
                   or n.upper() in ("VISUAL", "EDITOR"))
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
    print(f"left in {path}: {len(names)}" + (f" ({', '.join(map(show, names))})" if names else ""))
    return 0


def key(path):
    real = os.path.realpath(path)
    k = hashlib.sha256(real.encode()).hexdigest()[:12]
    print(f"{k} {20000 + int(k, 16) % 30000} {real}")
    return 0


def made(root, rels):
    lines = []
    for rel in rels:
        p = os.path.join(root, *rel.split("/"))
        try:
            st = os.lstat(p)
        except OSError:
            print(f"STOP: {show(p)} is not there")
            return 1
        if kind(st) != "dir":
            print(f"STOP: {show(p)} is not a plain directory")
            return 1
        lines.append(f"{rel}\t{ident(p, st)}\n")
    with open(os.path.join(root, "work", "made"), "a", encoding="utf-8") as fh:
        fh.writelines(lines)
    return 0


def clean(root):
    try:
        with open(os.path.join(root, "work", "made"), encoding="utf-8") as fh:
            record = dict(line.rstrip("\n").split("\t") for line in fh if "\t" in line)
    except OSError as error:
        print(f"REFUSED: the list's record of what it made could not be read ({error.strerror})")
        return 1
    kept = []

    def look(rel):  # (kind, stat) or ("missing", None) or ("inaccessible", error)
        p = os.path.join(root, *rel.split("/")) if rel != "." else root
        try:
            st = os.lstat(p)
            return kind(st), st, p
        except FileNotFoundError:
            return "missing", None, p
        except OSError as error:
            return "inaccessible", error, p

    def same_dir(rel):  # the directory the list made, still there as it was
        k, st, p = look(rel)
        return k == "dir" and record.get(rel) == ident(p, st)

    def ancestors_ok(rel):  # every directory above `rel` is the one the list made; "missing" if one is gone
        parts = rel.split("/")[:-1]
        for i in range(0, len(parts) + 1):
            a = "/".join(parts[:i]) or "."
            k, st, p = look(a)
            if k == "missing":
                return "missing"
            if not same_dir(a):
                kept.append(f"kept: {show(p)} is not the directory this list made (or is a link); nothing under it was touched")
                return "no"
        return "yes"

    if not same_dir(".") or any(not same_dir(part) for part in ("bin", "tools", "state", "cfg", "work", "home", "tmp")
                                if look(part)[0] != "missing"):
        print("REFUSED: the scratch directory or a part of it is not what setup made (or is a link)")
        return 1
    for rel, want in KNOWN_FILES + LAST:
        if ancestors_ok(rel) != "yes":
            continue
        k, st, p = look(rel)
        if k == "missing":
            continue
        if k == "inaccessible":
            kept.append(f"kept: {show(p)} could not be looked at ({st.strerror})")
            continue
        if k != want:
            kept.append(f"kept, unexpected: {show(p)} is a {k}")
            continue
        try:
            if k == "link" and WINDOWS and stat.S_ISDIR(st.st_mode):
                os.rmdir(p)  # a junction, removed as itself
            else:
                os.unlink(p)
        except OSError as error:
            kept.append(f"kept: {show(p)} could not be removed ({error.strerror})")
    dirs = sorted((rel for rel in record if rel != "."), key=lambda r: r.count("/"), reverse=True) + ["."]
    for rel in dirs:
        if rel != "." and ancestors_ok(rel) != "yes":
            continue
        k, st, p = look(rel)
        if k == "missing":
            continue
        if not same_dir(rel):
            kept.append(f"kept: {show(p)} is not the directory this list made (or is a link)")
            continue
        try:
            os.rmdir(p)
        except OSError as error:
            try:
                left = ", ".join(map(show, sorted(os.listdir(p))))
            except OSError as listing:
                left = f"(could not be listed: {listing.strerror})"
            kept.append(f"kept (not removed: {error.strerror}): {show(p)}: {left}")
    for line in kept:
        print(line)
    print("left in place for you to look at: see above" if kept else "removed everything this list made")
    return 1 if kept else 0


def main(argv):
    cmd, args = argv[1], argv[2:]
    return {"ids": lambda: ids(args), "files": lambda: files(args), "fp": lambda: fp(args[0]),
            "leaks": leaks, "count": lambda: count(args[0]), "key": lambda: key(args[0]),
            "made": lambda: made(args[0], args[1:]), "clean": lambda: clean(args[0])}[cmd]()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
'@
$wsmStandin = @'
using System; using System.Diagnostics; using System.IO; using System.Security.Cryptography; using System.Text; using System.Threading;
public static class Standin {
  static string Root() { return Path.GetDirectoryName(Path.GetDirectoryName(System.Reflection.Assembly.GetEntryAssembly().Location)); }
  static void Note(string root, string line) { File.AppendAllText(Path.Combine(root, "work", "calls"), line + "\n", new UTF8Encoding(false)); }
  static bool PlainFile(string p) { return File.Exists(p) && (File.GetAttributes(p) & FileAttributes.ReparsePoint) == 0; }
  static string Sha(string p) { using (var s = File.OpenRead(p)) using (var h = SHA256.Create()) return BitConverter.ToString(h.ComputeHash(s)).Replace("-", "").ToLowerInvariant(); }
  static string Q(string a) {
    if (a.Length > 0 && a.IndexOfAny(new[] { ' ', '\t', '"' }) < 0) return a;
    var sb = new StringBuilder("\"");
    for (int i = 0; i < a.Length; i++) { int bs = 0; while (i < a.Length && a[i] == '\\') { bs++; i++; }
      if (i == a.Length) { sb.Append('\\', bs * 2); break; }
      if (a[i] == '"') { sb.Append('\\', bs * 2 + 1); sb.Append('"'); } else { sb.Append('\\', bs); sb.Append(a[i]); } }
    return sb.Append('"').ToString();
  }
  public static int Main(string[] args) {
    string root = Root(); string name = Path.GetFileNameWithoutExtension(System.Reflection.Assembly.GetEntryAssembly().Location);
    var sb = new StringBuilder(name + ":"); foreach (var a in args) sb.Append(" [").Append(a).Append("]");
    if (name == "restic") {
      string expected = File.ReadAllText(Path.Combine(root, "work", "expected-repository"));
      string repo = Environment.GetEnvironmentVariable("RESTIC_REPOSITORY");
      sb.Append("\n  cwd [" + Environment.CurrentDirectory + "]; RESTIC_REPOSITORY: " + (repo == null ? "unset" : repo == expected ? "the expected fake value" : "another value (not shown)")
        + "; RESTIC_REPOSITORY_FILE: " + (Environment.GetEnvironmentVariable("RESTIC_REPOSITORY_FILE") == null ? "unset" : "set")
        + "; WS_RESTIC_INTENT: " + (Environment.GetEnvironmentVariable("WS_RESTIC_INTENT") == null ? "absent" : "present"));
    }
    if (name == "process-compose") sb.Append("\n  cwd [" + Environment.CurrentDirectory + "]");
    Note(root, sb.ToString());
    if (name == "mise") {
      int i = (args.Length > 1 && args[0] == "-C") ? 2 : 0;
      if (i < args.Length && args[i] == "which") { Console.WriteLine(Path.Combine(root, "tools", "restic.exe")); return 0; }
      if (i < args.Length && args[i] == "exec") {
        Console.CancelKeyPress += (s, e) => { e.Cancel = true; };   // as mise does: Ctrl-C is the program's
        int dd = Array.IndexOf(args, "--", i); if (dd < 0 || dd + 1 >= args.Length) return 2;
        string prog = args[dd + 1];
        string[] allowed = File.ReadAllLines(Path.Combine(root, "work", "allowed-ws"));   // the ws verified at setup: its path, its SHA-256
        if (Path.IsPathRooted(prog)) {
          if (!string.Equals(Path.GetFullPath(prog), allowed[0], StringComparison.OrdinalIgnoreCase) || !PlainFile(prog) || Sha(prog) != allowed[1]) {
            Console.Error.WriteLine("mise (stand-in): " + prog + " is not the ws verified at setup; nothing started"); return 126; }
        } else if (prog == "restic" || prog == "process-compose") {
          prog = Path.Combine(root, "tools", prog + ".exe");
          if (!PlainFile(prog)) { Console.Error.WriteLine("mise (stand-in): " + prog + " is not there as a plain file; nothing started"); return 127; }
        } else { Console.Error.WriteLine("mise (stand-in): it starts only the verified ws, restic or process-compose; nothing started"); return 127; }
        var psi = new ProcessStartInfo(); psi.UseShellExecute = false; psi.FileName = prog;
        psi.EnvironmentVariables["PATH"] = Path.Combine(root, "tools") + ";" + Environment.GetEnvironmentVariable("PATH");
        string envFile = Path.Combine(root, "work", "mise-env");
        if (File.Exists(envFile)) foreach (var l in File.ReadAllLines(envFile)) { int eq = l.IndexOf('='); if (eq > 0) psi.EnvironmentVariables[l.Substring(0, eq)] = l.Substring(eq + 1); }
        var w = new StringBuilder();
        for (int k = dd + 2; k < args.Length; k++) { if (w.Length > 0) w.Append(' '); w.Append(Q(args[k])); }
        psi.Arguments = w.ToString();
        using (var p = Process.Start(psi)) { p.WaitForExit(); return p.ExitCode; }
      }
      return 0;
    }
    if (name == "restic") {
      string modeFile = Path.Combine(root, "work", "restic-mode");
      string mode = File.Exists(modeFile) ? File.ReadAllText(modeFile).Trim() : "";
      int t = Array.IndexOf(args, "--target"); string target = (t >= 0 && t + 1 < args.Length) ? args[t + 1] : null;
      if (mode == "tree" && target != null) { Directory.CreateDirectory(Path.Combine(target, "d", "e")); string f = Path.Combine(target, "d", "f"); File.WriteAllText(f, "x"); File.SetAttributes(f, FileAttributes.ReadOnly); }
      if (mode == "workload") {
        var done = new ManualResetEvent(false); int code = 0;
        Console.CancelKeyPress += (s, e) => { e.Cancel = true; Console.WriteLine("ws-manual-0118: cleaned up"); File.WriteAllText(Path.Combine(root, "work", "ctrlc-cleanup"), ""); code = 3; done.Set(); };
        Console.WriteLine("ws-manual-0118: waiting"); done.WaitOne(20000); return code;
      }
    }
    return 0;
  }
}
'@
function wsm-h { & $wsmPy -I "$WSM\work\wsm.py" @args }   # the list's helper, run by the pinned Python by its path
function wsm-parts { @($WSM, "$WSM\bin", "$WSM\tools", "$WSM\state", "$WSM\cfg", "$WSM\work", "$WSM\home", "$WSM\tmp") }
function wsm-filelist { @("$WSM\bin\mise.exe", "$WSM\tools\restic.exe", "$WSM\tools\process-compose.exe", "$WSM\work\standin.exe", $WSB) }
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
            $miseOk = (Get-Command mise -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source -eq "$WSM\bin\mise.exe"
            $noneOk = -not (Get-Command restic, process-compose -CommandType Application -ErrorAction SilentlyContinue)
            # Where Windows looks before PATH: the starting program's directory, the system and Windows
            # directories, and (for some callers) the working directory.
            $extra = @(foreach ($d in (Split-Path -Parent $WSB), [Environment]::SystemDirectory, "$env:SystemRoot\System", $env:SystemRoot, $here) {
                foreach ($n in 'mise', 'restic', 'process-compose') { foreach ($e in '.exe', '.com', '.bat', '.cmd', '') {
                    if (Test-Path -LiteralPath (Join-Path $d "$n$e")) { Join-Path $d "$n$e" } } } })
            if ($extra) { Write-Host "found where Windows looks before PATH: $($extra -join ', ')" }
            $miseEnvOk = -not (Test-Path -LiteralPath "$WSM\work\mise-env")
            $ok = [bool]($idsOk -and $filesOk -and $hereOk -and $leaksOk -and $envOk -and $miseOk -and $noneOk -and $extra.Count -eq 0 -and $miseEnvOk)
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
        "production state: $wsmProdState"; "production configuration: $wsmProdCfg"
        $i = Get-Item -LiteralPath $WSB -Force -ErrorAction Stop
        if ($i.PSIsContainer -or ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "the active ws is not a plain file: $WSB" }
        $v = & $WSB --version
        if ($LASTEXITCODE -ne 0 -or $v -notlike 'ws 0.1.18 *') { throw "the active ws is not 0.1.18: $v" }
        "binary: $v ($WSB)"
        $script:wsbSha = (Get-FileHash -LiteralPath $WSB -Algorithm SHA256 -ErrorAction Stop).Hash.ToLower()
        $script:wsmPy = (mise -C $env:USERPROFILE which python | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or -not $wsmPy -or -not (Test-Path -LiteralPath $wsmPy -PathType Leaf)) { throw "the pinned Python was not found: $wsmPy" }
        & $wsmPy -I -c 'import sys; assert sys.version_info >= (3, 12)'
        if ($LASTEXITCODE -ne 0) { throw "the pinned Python does not run: $wsmPy" }
        $script:WSM = Join-Path $env:TEMP ('ws-manual-0118-' + [guid]::NewGuid().ToString('N'))
        $made = New-Item -ItemType Directory -Path $WSM -ErrorAction Stop
        if ($made.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $WSM -Force -ErrorAction Stop).Count -ne 0) { throw "$WSM is not a new, empty, plain directory" }
        foreach ($p in 'bin', 'tools', 'state', 'cfg', 'work', 'home', 'tmp') { $null = New-Item -ItemType Directory -Path "$WSM\$p" -ErrorAction Stop }   # (F)
        [IO.File]::WriteAllText("$WSM\work\wsm.py", $wsmHelper)                                                                                      # (F)
        $script:wsmPySha = (Get-FileHash -LiteralPath "$WSM\work\wsm.py" -Algorithm SHA256 -ErrorAction Stop).Hash
        wsm-h made $WSM . bin tools state cfg work home tmp; if ($LASTEXITCODE -ne 0) { throw 'the scratch directories could not be recorded' }   # (F)
        $script:wsmIds = (wsm-h ids @(wsm-parts) | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $wsmIds) { throw 'a part of the scratch directory is not a plain directory' }
        $script:wsmFpState = (wsm-h fp $wsmProdState | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production state could not be fingerprinted: $wsmFpState" }
        $script:wsmFpCfg = (wsm-h fp $wsmProdCfg | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw "the production configuration could not be fingerprinted: $wsmFpCfg" }
        "production state, before: $wsmFpState"; "production configuration, before: $wsmFpCfg"
        # (F) The stand-in, built by Windows PowerShell 5.1 (the one whose Add-Type writes a console program).
        [IO.File]::WriteAllText("$WSM\work\standin.cs", $wsmStandin)
        $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $keep = $env:PSModulePath
        try { $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
              $said = & $ps51 -NoProfile -NonInteractive -Command "Add-Type -Path '$WSM\work\standin.cs' -OutputAssembly '$WSM\work\standin.exe' -OutputType ConsoleApplication" 2>&1 }
        finally { $env:PSModulePath = $keep }
        if (-not (Test-Path -LiteralPath "$WSM\work\standin.exe" -PathType Leaf)) { throw "the stand-in was not built: $said" }
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\bin\mise.exe" -ErrorAction Stop
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\tools\restic.exe" -ErrorAction Stop
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\tools\process-compose.exe" -ErrorAction Stop
        [IO.File]::WriteAllText("$WSM\work\allowed-ws", "$WSB`n$wsbSha`n")
        [IO.File]::WriteAllText("$WSM\work\expected-repository", "$WSM\sentinel-repository")
        $script:wsmFiles = (wsm-h files @(wsm-filelist) | Out-String).Trim(); if ($LASTEXITCODE -ne 0 -or -not $wsmFiles) { throw 'a stand-in or ws is not a plain file' }
        Set-Location -LiteralPath "$WSM\work" -ErrorAction Stop   # (Windows may spell it differently: long names for short ones)
        $hereId = (wsm-h ids (Get-Location).ProviderPath | Out-String).Trim()
        if (-not $hereId -or $hereId -ne (wsm-h ids "$WSM\work" | Out-String).Trim()) { throw 'the working directory is not the scratch one' }
        if ((wsm-h ids @(wsm-parts) | Out-String).Trim() -ne $wsmIds) { throw 'the scratch directory changed during setup' }
        # Only now, in this child shell: inherited tool settings removed, the overrides set.
        foreach ($n in @(Get-ChildItem Env: | Where-Object { $_.Name -match '^(RESTIC_|MISE_|PC_|RR_|_RR_|PUEUE_|WS_)' -or $_.Name -in 'VISUAL', 'EDITOR' } | ForEach-Object Name)) {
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

Expect the two production directories (absolute), the binary, the two production fingerprints
(each a digest and its counts, or `absent: …` only for a directory that is not there), then
`ready: …`. Anything else ends with `STOP`: run `exit`.

### 2. Backup configuration and arguments (F)(P)

```powershell
if (wsm-ready) { try { $env:VISUAL = "$env:SystemRoot\System32\cmd.exe /d /c type"; $env:EDITOR = $env:VISUAL; & $WSB backup config; "exit: $LASTEXITCODE" } finally { Remove-Item Env:\VISUAL, Env:\EDITOR -ErrorAction SilentlyContinue } }
if (wsm-ready) { $go = $false; try { $null = New-Item -ItemType Directory -Path "$WSM\work\notes dir" -ErrorAction Stop; wsm-h made $WSM 'work/notes dir'; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }; [IO.File]::WriteAllText("$WSM\cfg\backup.toml", "repository = '$WSM\sentinel-repository'`npaths = ['$WSM\work\notes dir']`nexclude = ['a b', '--not-an-option']`n"); $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }; if ($go) { & $WSB backup run --dry-run; "exit: $LASTEXITCODE"; wsm-calls } }
```

Expect the template shown (the editor is `cmd /d /c type`, given for that one command) and
`exit: 0`; then `exit: 0`, the two `mise:` calls (`which --tool restic restic`, then `exec restic
-- <ws> _restic <scratch>\tools\restic.exe backup …`) and `restic: [backup] [--dry-run]
[--exclude] [a b] [--exclude] [--not-an-option] [--] [<scratch>\work\notes dir]` word for word,
with `RESTIC_REPOSITORY: the expected fake value`, `RESTIC_REPOSITORY_FILE: unset` and
`WS_RESTIC_INTENT: absent`. The repository is in no argument.

### 3. Two repository sources refused (P)

```powershell
if (wsm-ready) { try { $env:RESTIC_REPOSITORY = 'sentinel-env-repository'; & $WSB backup snapshots; "exit: $LASTEXITCODE" } finally { Remove-Item Env:\RESTIC_REPOSITORY -ErrorAction SilentlyContinue }; wsm-calls }
```

Expect the refusal naming `repository in …` and `RESTIC_REPOSITORY` (no value), `exit: 2`, and
`(no calls)`. (The variable is removed again at once; `wsm-ready` refuses every later step if
it is not.)

### 4. mise changing the repository refused (F)(P)

```powershell
if (wsm-ready) { try { [IO.File]::WriteAllText("$WSM\work\mise-env", "RESTIC_REPOSITORY=sentinel-changed-by-mise`n"); & $WSB backup snapshots; "exit: $LASTEXITCODE"; wsm-calls } catch { "STOP: preparing this step failed ($_)" } finally { if (Test-Path -LiteralPath "$WSM\work\mise-env") { try { [IO.File]::Delete("$WSM\work\mise-env") } catch { "STOP: $WSM\work\mise-env could not be removed; the next steps refuse until it is" } } } }
```

Expect `ws: restic would be given another value of RESTIC_REPOSITORY than ws chose: … restic was
not started`, `exit: 2`, only the two `mise:` calls, no value shown.

### 5. Restore targets (F)(P)

```powershell
if (wsm-ready) { $go = $false; try { $null = New-Item -ItemType Directory -Path "$WSM\work\full", "$WSM\work\empty" -ErrorAction Stop; wsm-h made $WSM work/full work/empty; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }; [IO.File]::WriteAllText("$WSM\work\full\x", ''); $said = & "$env:SystemRoot\System32\cmd.exe" /d /c mklink /J "$WSM\work\junction" "$WSM\work\empty" 2>&1; $rc = $LASTEXITCODE; $j = Get-Item -LiteralPath "$WSM\work\junction" -Force -ErrorAction Stop; if ($rc -ne 0 -or $j.LinkType -ne 'Junction') { throw "the junction was not made: $said" }; $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }; if ($go) { foreach ($t in "$WSM\work\junction", "$WSM\work\junction\", "\\?\$WSM\work\new2", "$WSM\work\full", "$WSM\work\no\such") { & $WSB backup restore latest --target $t; "exit: $LASTEXITCODE" }; wsm-calls } }
if (wsm-ready) { & $WSB backup restore latest --target "$WSM\work\new"; "exit: $LASTEXITCODE"; wsm-calls; wsm-h made $WSM work/new; if ($LASTEXITCODE -eq 0) { "made: $WSM\work\new" } else { 'NOT made as a plain directory' } }
```

Expect five refusals, each `exit: 2` (a junction, with and without the trailing separator; an
extended form; a directory with something in it; a target whose parent is absent) and `(no
calls)`; then `Restoring into …\work\new`, `exit: 0`, `restic: [restore] [--target] […\work\new]
[--overwrite] [never] [--verify] [--] [latest]`, and `made: …\work\new`.

### 6. The verify drill's own directory, filled and removed (F)(P)

```powershell
if (wsm-ready) { $go = $false; try { [IO.File]::WriteAllText("$WSM\work\restic-mode", 'tree'); $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }; if ($go) { & $WSB backup verify; "exit: $LASTEXITCODE"; [IO.File]::WriteAllText("$WSM\work\restic-mode", ''); wsm-calls; wsm-h count "$WSM\tmp" } }
```

Expect `Restore check passed; temporary restored files removed.`, `exit: 0`, a `restic:` call
whose `--target` is a `ws-restore-check-…` directory under `<scratch>\tmp`, and `left in
…\tmp: 0` (the stand-in left a read-only file there).

### 7. Ctrl-C in your own console (F)(P)

```powershell
if (wsm-ready) { $go = $false; try { [IO.File]::WriteAllText("$WSM\work\restic-mode", 'workload'); $go = $true } catch { "STOP: preparing this step failed ($_); nothing was run" }; if ($go) { & $WSB backup verify } }
```

When `ws-manual-0118: waiting` appears, press **Ctrl-C** once. At the very next prompt:

```powershell
$rc = $LASTEXITCODE; "exit: $rc"; if (wsm-ready) { [IO.File]::WriteAllText("$WSM\work\restic-mode", ''); $null = wsm-calls; wsm-h count "$WSM\tmp"; if (Test-Path -LiteralPath "$WSM\work\ctrlc-cleanup") { "the workload's own handler ran" } else { "the workload's handler did not run" } }
```

**Required**: `ws` waits for the workload (the stand-in mise, as mise does, leaves Ctrl-C to the
program), there is no `Restore check passed`, and `left in …\tmp: 0`. **Depends on the
workload**: if its handler ran, `ws-manual-0118: cleaned up` appears and the status is 3 (its
own, kept); otherwise 130. The workload ends by itself within 20 seconds whatever happens.

### 8. Services: the exact port, log, directory and words, and `PC_PORT_NUM` (F)(P)

```powershell
if (wsm-ready) {
    $go = $false
    try {
        $null = New-Item -ItemType Directory -Path "$WSM\work\proj", "$WSM\work\proj\.git" -ErrorAction Stop
        wsm-h made $WSM work/proj work/proj/.git; if ($LASTEXITCODE -ne 0) { throw 'not recorded' }
        $k = (wsm-h key "$WSM\work\proj" | Out-String).Trim(); if ($LASTEXITCODE -ne 0) { throw 'the key was not worked out' }
        $wsmKey, $wsmPort, $wsmReal = $k -split ' ', 3
        $go = $true
    } catch { "STOP: preparing this step failed ($_); nothing was run" }
    if ($go) {
        "key $wsmKey and port $wsmPort, from the project as Python's realpath writes it: $wsmReal"
        $log = "$WSM\state\services\$wsmKey.log"
        $cases = @(@($null, @(), "[--port] [$wsmPort] [--log-file] [$log] [up]"),
            @('08080', @(), "[--port] [08080] [--log-file] [$log] [up]"),
            @($null, @('process', 'restart', 'a b', '--', '-x'), "[--port] [$wsmPort] [--log-file] [$log] [process] [restart] [a b] [--] [-x]"))
        try {
            Set-Location -LiteralPath "$WSM\work\proj" -ErrorAction Stop
            foreach ($c in $cases) {
                try { if ($c[0]) { $env:PC_PORT_NUM = $c[0] }; & $WSB services @($c[1]); $rc = $LASTEXITCODE } finally { Remove-Item Env:\PC_PORT_NUM -ErrorAction SilentlyContinue }
                $got = @(wsm-calls | Where-Object { $_ -like 'process-compose:*' -or $_ -like '  cwd*' })
                $want = @("process-compose: $($c[2])", "  cwd [$wsmReal]")
                "PC_PORT_NUM $(if ($c[0]) { $c[0] } else { 'unset' }), words [$($c[1] -join ' ')]: exit $rc; $(if (($got -join "`n") -eq ($want -join "`n")) { 'the exact port, log, directory and words' } else { 'NOT as expected: ' + ($got -join ' | ') })"
            }
            try { $env:PC_PORT_NUM = '0'; & $WSB services; $rc = $LASTEXITCODE } finally { Remove-Item Env:\PC_PORT_NUM -ErrorAction SilentlyContinue }
            $got = @(wsm-calls | Where-Object { $_ -like 'process-compose:*' })
            "PC_PORT_NUM 0: exit $rc; $(if ($rc -eq 2 -and $got.Count -eq 0) { 'refused, nothing started' } else { 'NOT refused as expected' })"
        } finally { Set-Location -LiteralPath "$WSM\work" }
        wsm-h made $WSM state/services; if ($LASTEXITCODE -ne 0) { "NOTE: $WSM\state\services is not a plain directory" }
    }
}
```

Expect the key and port (the first 12 hex digits of the SHA-256 of the project's path as
Python's `realpath` writes it, and 20000 plus that number mod 30000), then three lines each
`exit 0; the exact port, log, directory and words` (the project's own port; `PC_PORT_NUM 08080`
passed on as given; `process restart 'a b' -- -x` word for word), then the refusal of
`PC_PORT_NUM` 0 on screen and `PC_PORT_NUM 0: exit 2; refused, nothing started`.

### 9. Debug is refused on Windows (P)

```powershell
if (wsm-ready) { & $WSB debug check; "exit: $LASTEXITCODE"; & $WSB debug record -- x; "exit: $LASTEXITCODE"; wsm-calls }
```

Expect `ws: rr requires Linux; run ws debug on a Linux host` and `exit: 2`, twice, and `(no
calls)`.

### 10. Production state and configuration are as they were

```powershell
if (wsm-ready) { $a = (wsm-h fp $wsmProdState | Out-String).Trim(); $ra = $LASTEXITCODE; $b = (wsm-h fp $wsmProdCfg | Out-String).Trim(); $rb = $LASTEXITCODE; "state, before: $wsmFpState"; "state, after:  $a"; "configuration, before: $wsmFpCfg"; "configuration, after:  $b"; if ($ra -eq 0 -and $rb -eq 0 -and $a -eq $wsmFpState -and $b -eq $wsmFpCfg) { 'production unchanged' } else { 'NOT shown to be unchanged' } }
```

### 11. Clean up, then leave the child shell

Paste, then run `wsm-cleanup`:

```powershell
function wsm-cleanup {   # out of the scratch directory first; then the list's own cleanup, which works from setup's record
    if (-not $WSM -or -not $wsmPy) { 'nothing to clean in this shell'; return }
    Set-Location -LiteralPath $env:SystemRoot
    $running = @(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($WSM) })
    if ($running) { 'a stand-in is still running; wait, then try again:'; $running | ForEach-Object { "  $($_.ProcessId) $($_.Name)" }; return }
    if ((Get-FileHash -LiteralPath "$WSM\work\wsm.py" -Algorithm SHA256).Hash -ne $wsmPySha) { "REFUSED: the list's helper is not the one setup wrote"; return }
    & $wsmPy -I "$WSM\work\wsm.py" clean $WSM
}
```

Expect `removed everything this list made`. Otherwise each line names what was kept and why.

Then:

```powershell
exit
```

Leaving the child shell restores your shell whether or not the cleanup could finish.
