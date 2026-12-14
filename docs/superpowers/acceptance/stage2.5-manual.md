# Stage 2.5 (ws 0.1.17): the owner's manual acceptance

For the owner to perform after deployment, in an ordinary terminal: WSL (zsh or bash) and
Windows (PowerShell 7). Nothing here is run by an agent.

Everything uses a **scratch record store** of its own (`WS_STATE_DIR`), made at the start and
removed at the end. Any `WS_STATE_DIR` you had is saved first and put back after. Every
workload is harmless, carries the marker `ws-manual-0117`, and **ends by itself within
20 seconds** even if `ws` fails to stop it: a `sleep 20` (WSL) or a 20-second wait in the
pinned Python (Windows). Hyperfine benchmarks `sleep 0.01` (WSL) or `cmd /d /c exit 0`
(Windows), 3 runs. Closing a terminal (SIGHUP) is not needed: the isolated tests cover it.

Legend: **(R)** makes a record in the scratch store, **(P)** starts processes, **(F)** writes
other files. A step without one only reads.

## WSL

### 0. Set up (once)

```sh
_wsm_saved=${WS_STATE_DIR-__unset__}                 # remember your value (or that it was unset)
WSM=$(mktemp -d /tmp/ws-manual-0117.XXXXXX)          # (F) one new directory, mode 0700
mkdir "$WSM/state" "$WSM/work"                       # (F) two directories inside it
export WS_STATE_DIR=$WSM/state
cd "$WSM/work"
# The production store, fingerprinted (read only):
( cd ~/.local/state/workstation && find runs bench -type f 2>/dev/null | sort | xargs -r sha256sum ) | sha256sum > "$WSM/prod-before"
```

### 1. Record a harmless command, its output and status

```sh
ws runs start --label ws-manual-record -- sh -c 'echo ws-manual-0117: hello; echo ws-manual-0117: to stderr >&2; exit 3'   # (R)(P)
echo "exit: $?"
```

Expect `ws runs: <id>`, both lines, and `exit: 3`.

### 2. List, show, search

```sh
ws runs list
ws runs show latest
ws runs search ws-manual-0117
```

Expect: one row with exit code 3 and the label; `show` prints the head line (`exit=3`), the
command, and both lines in the order written; `search` prints both lines with their numbers.

### 3. Argument boundaries, recorded and rerun

```sh
ws runs start --label ws-manual-args -- printf '[%s]\n' 'two words' '' '-- x' 'é'   # (R)(P)
ws runs rerun latest                                                                # (R)(P)
```

Expect `[two words]`, `[]`, `[-- x]`, `[é]` both times, each on its own line.

### 4. Refusal of `latest` when the newest record is incomplete

```sh
mkdir "$WS_STATE_DIR/runs/20991231-235959-999999-000000000000"   # (F) an empty directory with a record's name
ws runs rerun latest; echo "exit: $?"
rmdir "$WS_STATE_DIR/runs/20991231-235959-999999-000000000000"   # removes only that empty directory
```

Expect: refused, "... is incomplete: it has no record.json ...; nothing was started", `exit: 1`.
Nothing runs. `ws runs list` still shows only your records.

### 5. Ctrl-C during a workload, and what was kept

```sh
ws runs start --label ws-manual-ctrlc -- sh -c 'trap "echo ws-manual-0117: cleaned up; exit 3" INT; echo ws-manual-0117: waiting; sleep 20 & wait'   # (R)(P)
```

When `ws-manual-0117: waiting` appears, press **Ctrl-C** once. Then:

```sh
echo "exit: $?"
ws runs show latest
```

Expect: `ws` ends within about 5 seconds; `exit: 130`; `show` says `exit=130`, and the log
holds `waiting` **and** `cleaned up` (written after Ctrl-C, logged and not shown). The
backgrounded `sleep 20` ends with the grace or by itself within 20 seconds.

### 6. The picker: preview, Enter, cancel, Ctrl-R

```sh
ws runs     # (P) opens the picker over the scratch store only
```

- Move over the rows: the preview shows each record.
- **Esc**: the picker closes; nothing is shown or run.
- Open it again, choose the `ws-manual-record` row, **Enter**: that record is shown.
- Open it again, choose the **`ws-manual-args`** row (and only that one), **Ctrl-R** **(R)(P)**:
  it is rerun and prints the four bracketed words again.

### 7. Benchmarks with hyperfine 2.0

```sh
ws bench run --label ws-manual-a --runs 3 --warmup 0 'sleep 0.01'   # (R)(P) hyperfine through mise, 3 runs
ws bench run --label ws-manual-b --runs 3 --warmup 0 'sleep 0.01'   # (R)(P)
ws bench list
ws bench compare "$(ls "$WS_STATE_DIR/bench" | sort | head -1)"
```

Expect: both runs end with `ws bench: <id>`; `list` shows two times in seconds (no
`exit=0 (no usable result)`); `compare` shows both means and a percentage, and says to compare
the spread as well.

### 8. The production store is as it was

```sh
( cd ~/.local/state/workstation && find runs bench -type f 2>/dev/null | sort | xargs -r sha256sum ) | sha256sum | diff - "$WSM/prod-before" && echo "production store unchanged"
```

### 9. Clean up (only what this list made)

```sh
cd ~
case "$WSM" in /tmp/ws-manual-0117.??????) ls -A "$WSM"; rm -r -- "$WSM" ;; *) echo "not the scratch directory: $WSM" ;; esac
if [ "$_wsm_saved" = __unset__ ]; then unset WS_STATE_DIR; else export WS_STATE_DIR=$_wsm_saved; fi
unset _wsm_saved WSM
```

`ls -A` should list only `prod-before`, `state` and `work`.

## Windows (PowerShell 7)

### 0. Set up (once)

```powershell
$wsmSaved = $env:WS_STATE_DIR                                                  # remember yours ($null if unset)
$WSM = Join-Path $env:TEMP ("ws-manual-0117-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory "$WSM\state", "$WSM\work" | Out-Null              # (F)
$env:WS_STATE_DIR = "$WSM\state"; Set-Location "$WSM\work"
$py = (mise -C $env:USERPROFILE which python).Trim()                           # the pinned Python, by path
Set-Content -LiteralPath "$WSM\work\wait.py" -Value @'
import sys, time
print("ws-manual-0117: waiting", flush=True)
try:
    time.sleep(20)
except KeyboardInterrupt:
    print("ws-manual-0117: cleaned up", flush=True)
    sys.exit(3)
'@                                                                             # (F) the time-limited workload
$prod = "$env:LOCALAPPDATA\workstation"
$prodBefore = (Get-ChildItem "$prod\runs", "$prod\bench" -Recurse -File -ErrorAction SilentlyContinue | Sort-Object FullName | Get-FileHash | ForEach-Object Hash) -join ','
```

### 1–3. Record, list, show, search, argument boundaries

```powershell
ws runs start --label ws-manual-record -- $py -c "import sys; print('ws-manual-0117: hello'); print('ws-manual-0117: to stderr', file=sys.stderr); sys.exit(3)"   # (R)(P)
"exit: $LASTEXITCODE"
ws runs list; ws runs show latest; ws runs search ws-manual-0117
ws runs start --label ws-manual-args -- $py -c "import sys; [print(f'[{a}]') for a in sys.argv[1:]]" 'two words' '' 'quote"inside' 'é'   # (R)(P)
ws runs rerun latest                                                                                                                       # (R)(P)
```

Expect `exit: 3`, then as on WSL; the brackets show `[two words]`, `[]`, `[quote"inside]`, `[é]`
both times.

### 4. Refusal of `latest` when the newest record is incomplete

```powershell
New-Item -ItemType Directory "$env:WS_STATE_DIR\runs\20991231-235959-999999-000000000000" | Out-Null   # (F)
ws runs rerun latest; "exit: $LASTEXITCODE"
Remove-Item -LiteralPath "$env:WS_STATE_DIR\runs\20991231-235959-999999-000000000000"                  # that one empty directory
```

Expect the refusal ("... is incomplete ...; nothing was started"), `exit: 1`.

### 5. Ctrl-C in your own console

```powershell
ws runs start --label ws-manual-ctrlc -- $py "$WSM\work\wait.py"   # (R)(P)
```

When `ws-manual-0117: waiting` appears, press **Ctrl-C** once. Then `"exit: $LASTEXITCODE"` and
`ws runs show latest`. Expect `exit: 130`; `show` says `exit=130`; the log holds `waiting` and
(when Python got its KeyboardInterrupt in time) `cleaned up`. The workload ends by itself
within 20 seconds whatever happens.

### 6. The picker

`ws runs` **(P)**: preview, **Esc**, **Enter** on `ws-manual-record`, and **Ctrl-R** only on the
`ws-manual-args` row **(R)(P)**, as on WSL.

### 7. Benchmarks

```powershell
ws bench run --label ws-manual-a --runs 3 --warmup 0 'cmd /d /c exit 0'   # (R)(P)
ws bench run --label ws-manual-b --runs 3 --warmup 0 'cmd /d /c exit 0'   # (R)(P)
ws bench list
ws bench compare ((Get-ChildItem "$env:WS_STATE_DIR\bench" -Directory | Sort-Object Name | Select-Object -First 1).Name)
```

### 8–9. The production store, then clean up

```powershell
$prodAfter = (Get-ChildItem "$prod\runs", "$prod\bench" -Recurse -File -ErrorAction SilentlyContinue | Sort-Object FullName | Get-FileHash | ForEach-Object Hash) -join ','
"production store unchanged: $($prodBefore -eq $prodAfter)"
Set-Location $env:USERPROFILE
if ($WSM -like "$env:TEMP\ws-manual-0117-*") { Get-ChildItem -Force $WSM | Select-Object Name; Remove-Item -LiteralPath $WSM -Recurse -Force }
$env:WS_STATE_DIR = $wsmSaved
Remove-Variable wsmSaved, WSM, py, prod, prodBefore, prodAfter
```

The listing before removal should show only `state` and `work`.
