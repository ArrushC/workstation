# Stage 2.5 (ws 0.1.17): the owner's manual acceptance

For the owner to perform after deployment, in an ordinary terminal: WSL (bash, in a child
shell) and Windows (PowerShell 7, in a child shell). Nothing here is run by an agent.

**How it is kept safe**

- **A child shell of its own.** Everything runs in a dedicated child shell that keeps no
  history file. Leaving it (`exit`, or closing it) at any point puts everything back: your own
  shell's environment, including whether `WS_STATE_DIR` was set and to what, is never changed,
  and nothing persistent is set.
- **A scratch store, set up fail-closed.** Setup makes one new directory of its own,
  checks it (a new, empty, plain directory of yours; files can be made there; the working
  directory moves there; its store holds no records), checks that the active `ws` is 0.1.17
  (and on Windows that the pinned Python exists and runs), and only then points
  `WS_STATE_DIR` at it. If any check fails, nothing is exported or run: `exit` the child shell.
  Every later step, and the cleanup, first checks that this setup is still in place: the scratch
  root, its `state` and its `work` are each the very directory setup made (by device, inode and
  birth time, or volume, file id and creation time), none a link or reparse point. Each guard answers with one yes or no
  (bash: its status; PowerShell: exactly one Boolean), its STOP message going to the screen,
  never into the answer.
- **The production store** is found by the binary's own rules (`core/paths.rs`), made absolute
  before anything changes directory, before the override is set, and fingerprinted read-only: every entry under `runs` and `bench` with its
  relative path, and each file's content hash. Only "not there" counts as absent; any other
  error means the fingerprint was not collected. "Unchanged" is said only when both
  fingerprints were collected whole and are equal.
- **Harmless, bounded workloads.** Every workload carries the marker `ws-manual-0117` and
  ends by itself within 20 seconds even if `ws` fails to stop it (`sleep 20`, or a 20-second
  wait in the pinned Python). Benchmarks time `sleep 0.01` (WSL) or `cmd /d /c exit 0`
  (Windows), 3 runs. Every record is selected by the exact id it printed; only the refusal
  test uses `latest`, on a store shown to hold only this list's records.
- **Cleanup confined to what this list made.** It checks the scratch directory is the very one
  setup made, that no workload is still running, then deletes only the known files by name
  inside the known record directories and removes the directories once empty. Anything
  unexpected (another name, a link, a reparse point) is kept and reported, never deleted
  recursively.

Legend: **(R)** makes a record in the scratch store, **(P)** starts processes, **(F)** writes
other files. A step without one only reads. Closing a terminal (SIGHUP) is not needed: the
isolated tests cover it.

## WSL

### 0. A child shell, and its helpers

In your usual terminal:

```sh
bash --noprofile --norc
```

In that child shell, paste this block (it defines helpers and sets nothing up yet):

```bash
unset HISTFILE                                     # this child shell keeps no history file
WSB=$HOME/.local/bin/ws                            # the active ws (the pointer)
WSM_RE='^[0-9]{8}-[0-9]{6}-[0-9]{6}-[0-9a-f]{12}$'
WSM_OK=0
wsm_abs() {     # a path as ws would take it from here: a relative one is under this shell's directory
  case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s/%s\n' "$PWD" "$1" ;; esac
}
wsm_ids() {     # device, inode and birth time of the scratch root, state and work; fails if any is missing,
  local p ids=  # not a directory, or a link (an inode can be reused at once; its birth time cannot)
  for p in "$WSM" "$WSM/state" "$WSM/work"; do
    if [ -L "$p" ] || [ ! -d "$p" ]; then return 1; fi
    ids="$ids|$(stat -c '%d:%i:%w' -- "$p")" || return 1
  done
  printf '%s\n' "${ids#|}"
}
wsm_ready() {   # every step starts with it: the status is the answer; the diagnostic goes to stderr
  local now
  if [ "${WSM_OK-}" = 1 ] && [ -n "${WSM-}" ] && [ -n "${WSM_IDS-}" ] && [ "${WS_STATE_DIR-}" = "$WSM/state" ] &&
    now=$(wsm_ids) && [ "$now" = "$WSM_IDS" ]; then return 0; fi
  echo "STOP: the scratch setup is not in place; exit this shell" >&2; return 1
}
wsm_list() {    # what the scratch store holds, as kind/name lines
  local k e
  for k in runs bench; do
    for e in "$WS_STATE_DIR/$k"/* "$WS_STATE_DIR/$k"/.[!.]*; do
      if [ -e "$e" ] || [ -L "$e" ]; then printf '%s/%s\n' "$k" "${e##*/}"; fi
    done
  done | sort
}
wsm_note() {    # $1: wsm_list from before a step; notes what the step made, in WSM_KNOWN and WSM_LAST
  WSM_LAST=$(comm -13 <(printf '%s\n' "$1") <(wsm_list) | sed '/^$/d')
  [ -n "$WSM_LAST" ] && WSM_KNOWN=$(printf '%s\n%s\n' "$WSM_KNOWN" "$WSM_LAST" | sed '/^$/d' | sort)
  echo "made: ${WSM_LAST:-nothing}"
}
wsm_fingerprint() { "$WSM_PY" -I "$WSM/work/fp.py" "$1"; }   # read only; status 1 if not collected whole
wsm_setup() {
  local v default
  WSM_OK=0; WSM_IDS=
  v=$("$WSB" --version) || { echo "STOP: $WSB does not answer"; return 1; }
  case "$v" in "ws 0.1.17 "*) echo "binary: $v" ;; *) echo "STOP: the active ws is not 0.1.17: $v"; return 1 ;; esac
  WSM_PY=$(mise -C ~ which python) && [ -x "$WSM_PY" ] && "$WSM_PY" -I -c 'import sys; assert sys.version_info >= (3, 11)' ||
    { echo "STOP: the pinned Python is not usable: $WSM_PY"; return 1; }
  # The production store, by core/paths.rs: a non-empty WS_STATE_DIR, else XDG_STATE_HOME, else ~/.local/state;
  # made absolute here, before anything changes directory (ws would take a relative one from here).
  default=$(wsm_abs "${XDG_STATE_HOME:-$HOME/.local/state}/workstation")
  if [ -n "${WS_STATE_DIR-}" ]; then WSM_PROD=$(wsm_abs "$WS_STATE_DIR"); WSM_PROD_RULE="WS_STATE_DIR, set before this list"
  else WSM_PROD=$default; WSM_PROD_RULE=${XDG_STATE_HOME:+XDG_STATE_HOME}; WSM_PROD_RULE=${WSM_PROD_RULE:-the default under HOME}; fi
  echo "production store: $WSM_PROD (by $WSM_PROD_RULE)"
  [ "$WSM_PROD" != "$default" ] && echo "  (the default store, $default, is not the one ws uses here: it is not fingerprinted)"
  # One new, empty, plain directory of yours.
  WSM=$(mktemp -d /tmp/ws-manual-0117.XXXXXX) && [ -n "$WSM" ] || { WSM=; echo "STOP: mktemp failed"; return 1; }
  if [ -L "$WSM" ] || [ ! -d "$WSM" ] || [ ! -O "$WSM" ] || [ -n "$(ls -A -- "$WSM")" ] ||
    [ "$(cd -- "$WSM" && pwd -P)" != "$WSM" ]; then echo "STOP: $WSM is not a new, empty directory of yours"; return 1; fi
  mkdir -- "$WSM/state" "$WSM/work" || { echo "STOP: could not make state and work"; return 1; }   # (F)
  WSM_IDS=$(wsm_ids) || { WSM_IDS=; echo "STOP: the scratch root, state or work is not a plain directory"; return 1; }
  cat > "$WSM/work/fp.py" <<'PY' || { echo "STOP: could not write a file"; return 1; }                # (F)
import hashlib, os, stat, sys
store = sys.argv[1]
if not os.path.isabs(store):
    print("NOT COLLECTED: not an absolute path: " + store)
    sys.exit(1)
try:
    top = os.lstat(store)
except FileNotFoundError:
    print("absent: " + store)
    sys.exit(0)
except OSError as error:
    print(f"NOT COLLECTED: {error}")
    sys.exit(1)
if not stat.S_ISDIR(top.st_mode):
    print("NOT COLLECTED: not a plain directory: " + store)
    sys.exit(1)
rows = []
def walk(rel):
    full = os.path.join(store, rel)
    mode = os.lstat(full).st_mode
    if stat.S_ISDIR(mode):
        rows.append(("dir", rel, ""))
        for name in sorted(os.listdir(full)):
            walk(os.path.join(rel, name))
    elif stat.S_ISREG(mode):
        digest = hashlib.sha256()
        with open(full, "rb") as fh:
            for block in iter(lambda: fh.read(1 << 20), b""):
                digest.update(block)
        rows.append(("file", rel, digest.hexdigest()))
    else:
        rows.append(("other", rel, oct(mode)))
try:
    for kind in ("runs", "bench"):
        try:
            os.lstat(os.path.join(store, kind))
        except FileNotFoundError:
            continue  # only "not there" is absence; any other error is not collected
        walk(kind)
except OSError as error:
    print(f"NOT COLLECTED: {error}")
    sys.exit(1)
files = sum(1 for row in rows if row[0] == "file")
print(f"{hashlib.sha256(repr(rows).encode()).hexdigest()[:24]} ({files} files under runs and bench) in {store}")
PY
  WSM_PROD_BEFORE=$(wsm_fingerprint "$WSM_PROD") || { echo "$WSM_PROD_BEFORE"; echo "STOP: the production store could not be fingerprinted"; return 1; }
  echo "production, before: $WSM_PROD_BEFORE"
  cd -- "$WSM/work" && [ "$(pwd -P)" = "$WSM/work" ] || { echo "STOP: could not change to $WSM/work"; return 1; }
  [ "$(WS_STATE_DIR=$WSM/state "$WSB" runs list 2>&1)" = "No recorded runs. Start one with: ws runs start -- mise run <task>" ] &&
    [ -z "$(WS_STATE_DIR=$WSM/state "$WSB" bench list 2>&1)" ] || { echo "STOP: the scratch store is not empty"; return 1; }
  [ "$(wsm_ids)" = "$WSM_IDS" ] || { echo "STOP: the scratch root, state or work changed during setup"; return 1; }
  export WS_STATE_DIR=$WSM/state
  WSM_KNOWN=; WSM_OK=1
  echo "ready: scratch $WSM, store $WS_STATE_DIR"
}
```

### 1. Set up

```bash
wsm_setup
```

Expect `binary: ws 0.1.17 (…)`, the production store and its fingerprint, then `ready: …`.
Anything else ends with `STOP`: run `exit`, and nothing has been changed.

### 2. Record a harmless command, its output and status (R)(P)

```bash
wsm_ready && { s=$(wsm_list); out=$("$WSB" runs start --label ws-manual-record -- sh -c 'echo ws-manual-0117: hello; echo ws-manual-0117: to stderr >&2; exit 3'); rc=$?; printf '%s\n' "$out"; echo "exit: $rc"; wsm_note "$s"; REC_ID=$(printf '%s\n' "$out" | sed -n '1s/^ws runs: //p'); [[ $REC_ID =~ $WSM_RE ]] && echo "id: $REC_ID" || echo "STOP: no id"; }
```

Expect `ws runs: <id>`, `hello`, `to stderr` (in that order: stderr is captured with stdout),
`exit: 3`, and `made: runs/<the same id>`.

### 3. List, show, search

```bash
wsm_ready && { "$WSB" runs list; "$WSB" runs show "$REC_ID"; "$WSB" runs search ws-manual-0117; }
```

Expect one row with exit code 3 and the label; `show` prints `<id>  exit=3`, the command, and
both lines; `search` prints both lines with their line numbers.

### 4. Argument boundaries, recorded, then rerun by that exact id (R)(P)

```bash
wsm_ready && { s=$(wsm_list); out=$("$WSB" runs start --label ws-manual-args -- printf '[%s]\n' 'two words' '' '-- x' 'é'); rc=$?; printf '%s\n' "$out"; echo "exit: $rc"; wsm_note "$s"; ARGS_ID=$(printf '%s\n' "$out" | sed -n '1s/^ws runs: //p'); [[ $ARGS_ID =~ $WSM_RE ]] && echo "id: $ARGS_ID" || echo "STOP: no id"; }
wsm_ready && [[ $ARGS_ID =~ $WSM_RE ]] && { s=$(wsm_list); "$WSB" runs rerun "$ARGS_ID"; rc=$?; echo "exit: $rc"; wsm_note "$s"; }
```

Expect `[two words]`, `[]`, `[-- x]`, `[é]` each time, `exit: 0` each time, and one new record
each time.

### 5. `latest` refused when the newest record is incomplete

```bash
wsm_ready && { wsm_list; [ "$(wsm_list)" = "$WSM_KNOWN" ] && echo "the store holds only this list's records" || echo "STOP: the store holds something else"; }
INC=$WS_STATE_DIR/runs/20991231-235959-999999-000000000000
wsm_ready && [ "$(wsm_list)" = "$WSM_KNOWN" ] && mkdir -- "$INC" && { s=$(wsm_list); "$WSB" runs rerun latest; rc=$?; echo "exit: $rc"; wsm_note "$s"; rmdir -- "$INC"; }   # (F) one empty directory, made and removed
```

Expect the refusal "… is incomplete: it has no record.json …; nothing was started", `exit: 1`,
`made: nothing`. (If `mkdir` fails, nothing else on that line runs.)

### 6. Ctrl-C during a workload, and what was kept (R)(P)(F)

```bash
wsm_ready && { s=$(wsm_list); "$WSB" runs start --label ws-manual-ctrlc -- sh -c 'trap "echo ws-manual-0117: cleaned up; : > \"\$1\"; exit 3" INT; echo ws-manual-0117: waiting; sleep 20 & wait' sh "$WSM/work/ctrlc-cleanup"; rc=$?; echo "exit: $rc"; wsm_note "$s"; CTRLC_ID=${WSM_LAST#runs/}; }
```

When `ws-manual-0117: waiting` appears, press **Ctrl-C** once. Then:

```bash
wsm_ready && { "$WSB" runs show "$CTRLC_ID"; [ -f "$WSM/work/ctrlc-cleanup" ] && echo "the workload's own handler ran" || echo "the workload's handler did not run"; }
```

**Required**: `ws` ends within about 5 seconds of Ctrl-C; `exit: 130`; `show` says `exit=130`
and its log holds `ws-manual-0117: waiting`. **Depends on the workload**: if its handler ran
(the line above says so), the log also holds `ws-manual-0117: cleaned up`, written after
Ctrl-C and logged, not shown. If the handler did not run, a missing `cleaned up` says nothing
about `ws`. The backgrounded `sleep 20` ends with the grace or by itself.

### 7. The picker: preview, cancel, Enter, Ctrl-R (P)

```bash
wsm_ready && echo "Enter on: $REC_ID (ws-manual-record); Ctrl-R only on: $ARGS_ID (ws-manual-args)"
wsm_ready && { s=$(wsm_list); "$WSB" runs; rc=$?; echo "exit: $rc"; wsm_note "$s"; }
```

Run the second line three times:

- move over the rows (the preview shows each record), then **Esc**: `made: nothing`;
- choose the row whose id is `$REC_ID`, **Enter**: that record is shown, `made: nothing`;
- choose the row whose id is **`$ARGS_ID`** (two rows carry its label: go by the id),
  **Ctrl-R** **(R)**: it is rerun, prints the four bracketed words, `made: runs/<a new id>`.

### 8. Benchmarks with hyperfine 2.0 (R)(P)

```bash
wsm_ready && { s=$(wsm_list); out=$("$WSB" bench run --label ws-manual-a --runs 3 --warmup 0 'sleep 0.01'); rc=$?; printf '%s\n' "$out"; echo "exit: $rc"; wsm_note "$s"; BA=$(printf '%s\n' "$out" | sed -n 's/^ws bench: //p'); }
wsm_ready && { s=$(wsm_list); out=$("$WSB" bench run --label ws-manual-b --runs 3 --warmup 0 'sleep 0.01'); rc=$?; printf '%s\n' "$out"; echo "exit: $rc"; wsm_note "$s"; BB=$(printf '%s\n' "$out" | sed -n 's/^ws bench: //p'); }
wsm_ready && { "$WSB" bench list; "$WSB" bench compare "$BA" "$BB"; }
```

Expect hyperfine's report and `ws bench: <id>` each time, `exit: 0`; `list` shows two times in
seconds (no `exit=0 (no usable result)`); `compare` shows both means, a percentage, and the
note to compare the spread as well.

### 9. The production store is as it was

```bash
wsm_ready && { WSM_PROD_AFTER=$(wsm_fingerprint "$WSM_PROD"); rc=$?; echo "before: $WSM_PROD_BEFORE"; echo "after:  $WSM_PROD_AFTER"; }
wsm_ready && { if [ "$rc" = 0 ] && [ "$WSM_PROD_BEFORE" = "$WSM_PROD_AFTER" ]; then echo "production store unchanged"; else echo "NOT shown to be unchanged"; fi; }
```

(Anything `ws` you ran elsewhere meanwhile, against the production store, changes it
legitimately.)

### 10. Clean up, then leave the child shell

Paste, then run `wsm_cleanup`:

```bash
wsm_cleanup() {
  local k d r f name kept=0
  cd -- "$HOME" || return 1
  local now
  [ -n "${WSM_IDS-}" ] && now=$(wsm_ids) && [ "$now" = "$WSM_IDS" ] ||
    { echo "REFUSED: the scratch root, state or work is not what setup made (or is a link)"; return 1; }
  if pgrep -f ws-manual-0117 >/dev/null; then echo "a workload is still running; wait, then try again:"; pgrep -af ws-manual-0117; return 1; fi
  for k in runs bench; do
    d=$WSM/state/$k
    [ -e "$d" ] || [ -L "$d" ] || continue
    if [ -L "$d" ] || [ ! -d "$d" ]; then echo "kept, unexpected: $d"; kept=1; continue; fi
    for r in "$d"/* "$d"/.[!.]*; do
      [ -e "$r" ] || [ -L "$r" ] || continue
      name=${r##*/}
      if [ -L "$r" ] || [ ! -d "$r" ] || ! printf '%s\n' "$WSM_KNOWN" | grep -qxF "$k/$name"; then echo "kept, unexpected: $r"; kept=1; continue; fi
      for f in "$r"/* "$r"/.[!.]*; do
        [ -e "$f" ] || [ -L "$f" ] || continue
        case "${f##*/}" in record.json | output.log | hyperfine.json) ;; *) echo "kept, unexpected: $f"; kept=1; continue ;; esac
        if [ -f "$f" ] && [ ! -L "$f" ]; then rm -- "$f"; else echo "kept, unexpected: $f"; kept=1; fi
      done
      rmdir -- "$r" 2>/dev/null || { echo "kept (not empty): $r"; kept=1; }
    done
    rmdir -- "$d" 2>/dev/null || { echo "kept (not empty): $d"; kept=1; }
  done
  for f in "$WSM/work/fp.py" "$WSM/work/ctrlc-cleanup"; do
    [ -e "$f" ] || [ -L "$f" ] || continue
    if [ -f "$f" ] && [ ! -L "$f" ]; then rm -- "$f"; else echo "kept, unexpected: $f"; kept=1; fi
  done
  for d in "$WSM/work" "$WSM/state" "$WSM"; do rmdir -- "$d" 2>/dev/null || { echo "kept (not empty): $d"; kept=1; }; done
  [ "$kept" = 0 ] && echo "removed everything this list made" || echo "left in place for you to look at: see above"
}
```

Then:

```bash
exit
```

Leaving the child shell restores your shell whether or not the cleanup could finish.

## Windows (PowerShell 7)

### 0. A child shell, and its helpers

In your usual terminal:

```powershell
pwsh -NoProfile
```

In that child shell, paste this block (it defines helpers and sets nothing up yet):

```powershell
Set-PSReadLineOption -HistorySaveStyle SaveNothing     # this child shell keeps no history file (this session only)
$WSB = "$env:LOCALAPPDATA\workstation\bin\ws.exe"      # the active ws
$wsmIdRe = '^\d{8}-\d{6}-\d{6}-[0-9a-f]{12}$'
$wsmOk = $false; $wsmIds = $null
$wsmIdCode = @'
import os, stat, sys
def one(path):
    try:
        st = os.lstat(path)
    except OSError:
        return None
    if not stat.S_ISDIR(st.st_mode) or (getattr(st, "st_file_attributes", 0) & 0x400):
        return None
    return f"{st.st_dev}:{st.st_ino}:{getattr(st, 'st_birthtime_ns', '')}"
ids = [one(path) for path in sys.argv[1:]]
if None in ids:
    sys.exit(1)
print(" ".join(ids))
'@
function wsm-abs([string]$path) {   # a path as ws would take it from here: a relative one is under this shell's location
    [IO.Path]::GetFullPath($path, (Get-Location).ProviderPath)
}
function wsm-ids {   # volume, file id and creation time of the scratch root, state and work, or $null if any is missing, not a directory, or a reparse point
    if (-not $WSM -or -not $wsmPy) { return $null }
    $ids = (& $wsmPy -I -c $wsmIdCode $WSM "$WSM\state" "$WSM\work" | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $ids) { return $null }
    return $ids
}
function wsm-same {    # exactly one Boolean: the root, state and work are the very directories setup made
    $now = wsm-ids
    return [bool]($wsmIds -and $now -and $now -eq $wsmIds)
}
function wsm-ready {   # exactly one Boolean; the diagnostic goes to the host, never to the output
    $ok = [bool]($wsmOk -and $WSM -and $env:WS_STATE_DIR -eq "$WSM\state" -and (wsm-same))
    if (-not $ok) { Write-Host 'STOP: the scratch setup is not in place; exit this shell' }
    return $ok
}
function wsm-list {
    @(foreach ($k in 'runs', 'bench') {
        Get-ChildItem -LiteralPath (Join-Path $env:WS_STATE_DIR $k) -Force -ErrorAction SilentlyContinue | ForEach-Object { "$k/$($_.Name)" }
    }) | Sort-Object
}
function wsm-note($before) {
    $script:wsmLast = @(wsm-list | Where-Object { $_ -notin $before })
    $script:wsmKnown = @($wsmKnown + $wsmLast | Sort-Object -Unique)
    "made: $(if ($wsmLast) { $wsmLast -join ', ' } else { 'nothing' })"
}
function wsm-fingerprint($store) { & $wsmPy -I "$WSM\work\fp.py" $store }   # read only; exit 1 if not collected whole
function wsm-setup {
    $script:wsmOk = $false; $script:wsmIds = $null
    $v = & $WSB --version
    if ($LASTEXITCODE -ne 0 -or $v -notlike 'ws 0.1.17 *') { "STOP: the active ws is not 0.1.17: $v"; return }
    "binary: $v"
    $script:wsmPy = (mise -C $env:USERPROFILE which python | Out-String).Trim()
    if (-not $wsmPy -or -not (Test-Path -LiteralPath $wsmPy -PathType Leaf)) { "STOP: the pinned Python was not found: $wsmPy"; return }
    & $wsmPy -I -c 'import sys; assert sys.version_info >= (3, 11)'
    if ($LASTEXITCODE -ne 0) { "STOP: the pinned Python does not run: $wsmPy"; return }
    # The production store, by core/paths.rs: a non-empty WS_STATE_DIR, else LOCALAPPDATA, else USERPROFILE\AppData\Local;
    # made absolute here, before anything changes location (ws would take a relative one from here).
    if ((Get-Location).Provider.Name -ne 'FileSystem') { 'STOP: start this from a file-system location'; return }
    $default = wsm-abs (Join-Path $(if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { "$env:USERPROFILE\AppData\Local" }) 'workstation')
    if ($env:WS_STATE_DIR) { $script:wsmProd = wsm-abs $env:WS_STATE_DIR; $rule = 'WS_STATE_DIR, set before this list' }
    else { $script:wsmProd = $default; $rule = $(if ($env:LOCALAPPDATA) { 'LOCALAPPDATA' } else { 'the fallback under USERPROFILE' }) }
    "production store: $wsmProd (by $rule)"
    if ($wsmProd -ne $default) { "  (the default store, $default, is not the one ws uses here: it is not fingerprinted)" }
    # One new, empty, plain directory.
    $script:WSM = Join-Path $env:TEMP ('ws-manual-0117-' + [guid]::NewGuid().ToString('N'))
    try { $made = New-Item -ItemType Directory -Path $WSM -ErrorAction Stop } catch { "STOP: could not make $WSM`: $_"; $script:WSM = $null; return }
    if ($made.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $WSM -Force).Count -ne 0) { "STOP: $WSM is not a new, empty, plain directory"; return }
    try {
        New-Item -ItemType Directory -Path "$WSM\state", "$WSM\work" -ErrorAction Stop | Out-Null                       # (F)
        $script:wsmIds = wsm-ids
        if (-not $wsmIds) { 'STOP: the scratch root, state or work is not a plain directory'; return }
        # (F) the fingerprint script, then the time-limited workload
        Set-Content -LiteralPath "$WSM\work\fp.py" -ErrorAction Stop -Value @'
import hashlib, os, stat, sys
store = sys.argv[1]
if not os.path.isabs(store):
    print("NOT COLLECTED: not an absolute path: " + store)
    sys.exit(1)
try:
    top = os.lstat(store)
except FileNotFoundError:
    print("absent: " + store)
    sys.exit(0)
except OSError as error:
    print(f"NOT COLLECTED: {error}")
    sys.exit(1)
if not stat.S_ISDIR(top.st_mode) or (getattr(top, "st_file_attributes", 0) & 0x400):
    print("NOT COLLECTED: not a plain directory: " + store)
    sys.exit(1)
rows = []
def walk(rel):
    full = os.path.join(store, rel)
    st = os.lstat(full)
    if getattr(st, "st_file_attributes", 0) & 0x400:
        rows.append(("reparse point", rel, ""))
    elif stat.S_ISDIR(st.st_mode):
        rows.append(("dir", rel, ""))
        for name in sorted(os.listdir(full)):
            walk(os.path.join(rel, name))
    elif stat.S_ISREG(st.st_mode):
        digest = hashlib.sha256()
        with open(full, "rb") as fh:
            for block in iter(lambda: fh.read(1 << 20), b""):
                digest.update(block)
        rows.append(("file", rel, digest.hexdigest()))
    else:
        rows.append(("other", rel, oct(st.st_mode)))
try:
    for kind in ("runs", "bench"):
        try:
            os.lstat(os.path.join(store, kind))
        except FileNotFoundError:
            continue  # only "not there" is absence; any other error is not collected
        walk(kind)
except OSError as error:
    print(f"NOT COLLECTED: {error}")
    sys.exit(1)
files = sum(1 for row in rows if row[0] == "file")
print(f"{hashlib.sha256(repr(rows).encode()).hexdigest()[:24]} ({files} files under runs and bench) in {store}")
'@
        Set-Content -LiteralPath "$WSM\work\wait.py" -ErrorAction Stop -Value @'
import sys, time
print("ws-manual-0117: waiting", flush=True)
try:
    time.sleep(20)
except KeyboardInterrupt:
    open(sys.argv[1], "w").close()
    print("ws-manual-0117: cleaned up", flush=True)
    sys.exit(3)
'@
        Set-Location -LiteralPath "$WSM\work" -ErrorAction Stop
    } catch { "STOP: $_"; return }
    if ((Get-Location).Path -ne "$WSM\work") { 'STOP: the working directory is not the scratch one'; return }
    $script:wsmProdBefore = wsm-fingerprint $wsmProd
    if ($LASTEXITCODE -ne 0) { $wsmProdBefore; 'STOP: the production store could not be fingerprinted'; return }
    "production, before: $wsmProdBefore"
    $env:WS_STATE_DIR = "$WSM\state"
    $runs = (& $WSB runs list 2>&1 | Out-String).Trim(); $bench = (& $WSB bench list 2>&1 | Out-String).Trim()
    if ($runs -ne 'No recorded runs. Start one with: ws runs start -- mise run <task>' -or $bench) { 'STOP: the scratch store is not empty; exit this shell'; return }
    if (-not (wsm-same)) { 'STOP: the scratch root, state or work changed during setup; exit this shell'; return }
    $script:wsmKnown = @(); $script:wsmOk = $true
    "ready: scratch $WSM, store $env:WS_STATE_DIR"
}
```

### 1. Set up

```powershell
wsm-setup
```

Expect the binary, the pinned Python found, the production store and its fingerprint, then
`ready: …`. Anything else ends with `STOP`: run `exit` (the child shell's `WS_STATE_DIR` goes
with it).

### 2–4. Record, list, show, search; argument boundaries, rerun by id (R)(P)

```powershell
if (wsm-ready) { $s = wsm-list; $out = & $WSB runs start --label ws-manual-record -- $wsmPy -u -c "import sys; print('ws-manual-0117: hello'); print('ws-manual-0117: to stderr', file=sys.stderr); sys.exit(3)"; $rc = $LASTEXITCODE; $out; "exit: $rc"; wsm-note $s; $recId = ($out | Select-Object -First 1) -replace '^ws runs: ', ''; if ($recId -match $wsmIdRe) { "id: $recId" } else { 'STOP: no id' } }
if (wsm-ready) { & $WSB runs list; & $WSB runs show $recId; & $WSB runs search ws-manual-0117 }
if (wsm-ready) { $s = wsm-list; $out = & $WSB runs start --label ws-manual-args -- $wsmPy -u -c "import sys; [print(f'[{a}]') for a in sys.argv[1:]]" 'two words' '' 'quote"inside' 'é'; $rc = $LASTEXITCODE; $out; "exit: $rc"; wsm-note $s; $argsId = ($out | Select-Object -First 1) -replace '^ws runs: ', ''; if ($argsId -match $wsmIdRe) { "id: $argsId" } else { 'STOP: no id' } }
if ((wsm-ready) -and $argsId -match $wsmIdRe) { $s = wsm-list; & $WSB runs rerun $argsId; $rc = $LASTEXITCODE; "exit: $rc"; wsm-note $s }
```

Expect: `hello` then `to stderr` (unbuffered, so in that order), `exit: 3`; the listing, the
record and both search hits; then `[two words]`, `[]`, `[quote"inside]`, `[é]` twice, `exit: 0`
each time, one new record each time.

### 5. `latest` refused when the newest record is incomplete

```powershell
if (wsm-ready) { wsm-list; if (((wsm-list) -join ',') -eq ($wsmKnown -join ',')) { "the store holds only this list's records" } else { 'STOP: the store holds something else' } }
$inc = "$env:WS_STATE_DIR\runs\20991231-235959-999999-000000000000"
if ((wsm-ready) -and ((wsm-list) -join ',') -eq ($wsmKnown -join ',')) { try { New-Item -ItemType Directory -Path $inc -ErrorAction Stop | Out-Null; $s = wsm-list; & $WSB runs rerun latest; $rc = $LASTEXITCODE; "exit: $rc"; wsm-note $s; [IO.Directory]::Delete($inc, $false) } catch { "STOP: $_" } }   # (F) one empty directory, made and removed
```

Expect the refusal ("… is incomplete …; nothing was started"), `exit: 1`, `made: nothing`.

### 6. Ctrl-C in your own console (R)(P)(F)

```powershell
if (wsm-ready) { $s = wsm-list; & $WSB runs start --label ws-manual-ctrlc -- $wsmPy -u "$WSM\work\wait.py" "$WSM\work\ctrlc-cleanup" }
```

When `ws-manual-0117: waiting` appears, press **Ctrl-C** once. At the very next prompt:

```powershell
$rc = $LASTEXITCODE; "exit: $rc"; if (wsm-ready) { wsm-note $s; $ctrlcId = ($wsmLast | Select-Object -First 1) -replace '^runs/', ''; & $WSB runs show $ctrlcId; if (Test-Path -LiteralPath "$WSM\work\ctrlc-cleanup") { "the workload's own handler ran" } else { "the workload's handler did not run" } }
```

**Required**: `ws` ends within about 5 seconds; `show` says `exit=130` and its log holds
`ws-manual-0117: waiting` (the record's exit code is what `ws` returned, if `$rc` was not kept by
the console's Ctrl-C). **Depends on the workload**: if its handler ran, the log also holds
`ws-manual-0117: cleaned up` (written after Ctrl-C; it may or may not have been shown, as the
console delivers Ctrl-C to both at once). If the handler did not run, a missing `cleaned up`
says nothing about `ws`. The workload ends by itself within 20 seconds whatever happens.

### 7. The picker (P)

```powershell
if (wsm-ready) { "Enter on: $recId (ws-manual-record); Ctrl-R only on: $argsId (ws-manual-args)" }
if (wsm-ready) { $s = wsm-list; & $WSB runs; $rc = $LASTEXITCODE; "exit: $rc"; wsm-note $s }
```

Run the second line three times: preview and **Esc** (`made: nothing`); **Enter** on the row
whose id is `$recId` (`made: nothing`); **Ctrl-R** on the row whose id is **`$argsId`** (two rows
carry its label: go by the id) **(R)**, which prints the four bracketed words and
`made: runs/<a new id>`.

### 8. Benchmarks (R)(P)

```powershell
if (wsm-ready) { $s = wsm-list; $out = & $WSB bench run --label ws-manual-a --runs 3 --warmup 0 'cmd /d /c exit 0'; $rc = $LASTEXITCODE; $out; "exit: $rc"; wsm-note $s; $ba = ($out | Select-String '^ws bench: (.+)$').Matches[-1].Groups[1].Value }
if (wsm-ready) { $s = wsm-list; $out = & $WSB bench run --label ws-manual-b --runs 3 --warmup 0 'cmd /d /c exit 0'; $rc = $LASTEXITCODE; $out; "exit: $rc"; wsm-note $s; $bb = ($out | Select-String '^ws bench: (.+)$').Matches[-1].Groups[1].Value }
if (wsm-ready) { & $WSB bench list; & $WSB bench compare $ba $bb }
```

Expect two runs with `exit: 0`, two times in `list`, and a comparison with a percentage.

### 9. The production store is as it was

```powershell
if (wsm-ready) { $wsmProdAfter = wsm-fingerprint $wsmProd; $rc = $LASTEXITCODE; "before: $wsmProdBefore"; "after:  $wsmProdAfter" }
if (wsm-ready) { if ($rc -eq 0 -and $wsmProdBefore -eq $wsmProdAfter) { 'production store unchanged' } else { 'NOT shown to be unchanged' } }
```

### 10. Clean up, then leave the child shell

Paste, then run `wsm-cleanup`:

```powershell
function wsm-cleanup {
    Set-Location -LiteralPath $env:USERPROFILE
    if (-not (wsm-same)) { "REFUSED: the scratch root, state or work is not what setup made (or is a reparse point)"; return }
    $running = @(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and ($_.CommandLine.Contains('ws-manual-0117') -or $_.CommandLine.Contains($WSM)) })
    if ($running) { 'a workload is still running; wait, then try again:'; $running | ForEach-Object { "  $($_.ProcessId) $($_.CommandLine)" }; return }
    $kept = $false
    $plainFile = { param($i) -not $i.PSIsContainer -and -not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) }
    $plainDir = { param($i) $i.PSIsContainer -and -not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) }
    foreach ($k in 'runs', 'bench') {
        $d = "$WSM\state\$k"
        if (-not (Test-Path -LiteralPath $d)) { continue }
        if (-not (& $plainDir (Get-Item -LiteralPath $d -Force))) { "kept, unexpected: $d"; $kept = $true; continue }
        foreach ($r in Get-ChildItem -LiteralPath $d -Force) {
            if (-not (& $plainDir $r) -or "$k/$($r.Name)" -notin $wsmKnown) { "kept, unexpected: $($r.FullName)"; $kept = $true; continue }
            foreach ($f in Get-ChildItem -LiteralPath $r.FullName -Force) {
                if ($f.Name -in 'record.json', 'output.log', 'hyperfine.json' -and (& $plainFile $f)) { [IO.File]::Delete($f.FullName) }
                else { "kept, unexpected: $($f.FullName)"; $kept = $true }
            }
            try { [IO.Directory]::Delete($r.FullName, $false) } catch { "kept (not empty): $($r.FullName)"; $kept = $true }
        }
        try { [IO.Directory]::Delete($d, $false) } catch { "kept (not empty): $d"; $kept = $true }
    }
    foreach ($name in 'fp.py', 'wait.py', 'ctrlc-cleanup') {
        $p = "$WSM\work\$name"
        if (-not (Test-Path -LiteralPath $p)) { continue }
        if (& $plainFile (Get-Item -LiteralPath $p -Force)) { [IO.File]::Delete($p) } else { "kept, unexpected: $p"; $kept = $true }
    }
    foreach ($d in "$WSM\work", "$WSM\state", $WSM) { try { [IO.Directory]::Delete($d, $false) } catch { "kept (not empty): $d"; $kept = $true } }
    if ($kept) { 'left in place for you to look at: see above' } else { 'removed everything this list made' }
}
```

Then:

```powershell
exit
```

Leaving the child shell restores your shell whether or not the cleanup could finish.
