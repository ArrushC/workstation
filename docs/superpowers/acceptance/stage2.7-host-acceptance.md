# Stage 2.7 (ws 0.2.0): the agent-operated host acceptance

The phase 2 plan's note "No Python at run time, shown and not assumed" asks that, after the 2.7
pin, the deployed binary be checked once on each host with the real commands under a `PATH`
stripped of Python. This procedure does that with two scripts, `accept-linux.sh` (WSL and
RHEL 8) and `accept-windows.ps1` (Windows), each run by an agent on the host. Each script works
in a scratch world of its own, starts only stand-ins for the programs `ws` may start, writes
everything to an output directory it makes, and prints a short summary.

## What is checked

- **The binary.** The pointer resolves to a plain file with the released SHA-256 (Linux
  `953a53a4…`, Windows `2bb93577…`), and that file says `ws 0.2.0 (d9348ab14453)`. It is started
  only by its absolute path, and only after both are checked. Every later start is preceded by
  the same identity check.
- **The matrix of `crates/ws/tests/no_python.rs`**, run with the deployed binary: every command
  in `cli::NATIVE` (19), every route in `cli::ROUTES` (the palette with no words, with search
  words and with a person picking; `_preview`; the usage text), every command in `cli::OWN`
  (`--version`, `check-repo` twice, `activate` twice) and the refusal of `ws backup`'s internal
  step `_restic`: 33 cases. Each must end with its documented exit status and output and must
  have started the stand-ins it is documented to start. The case list, with the words, the
  status, the text expected and the programs started, is in each script (`add` / `Add-Case`).
  Deviations from the Rust matrix, all because this is a released binary on a host:
  - the catalogue is the checkout's own `scripts/ws/actions.toml`, not the test fixture, so
    `ws actions --json` is held to `"title": "Dotfile status"` instead of `"id": "status"`;
  - `check-repo` runs on the world's incomplete checkout (exit 1, `cannot operate`, as in the
    Rust case) and also on a plain tree exported from the checkout with `git archive HEAD`
    (`checkx`: exit 0, `can operate`);
  - `activate`: a release build is not refused as a development build; a checkout that pins no
    `ws` is refused (`activ`: exit 1, `this checkout pins no ws`), and one that pins 0.2.0 is
    activated, in the scratch home only (`activ8`: exit 0, `now names ws 0.2.0`, the scratch
    pointer then names the binary);
  - every world holds a stand-in for every program any case may start (not only the ones the
    Rust case needs), so a program started unexpectedly is recorded rather than not found;
  - the person picking (`pick`) needs a real terminal in a release build (`WS_DEBUG_TTY` exists
    only in debug builds): see "Isolation" for how one is given without typing into it.
- **Three passes of the matrix.** `np`: `PATH` holds no interpreter by any of the names
  `python`, `python3`, `py`, `wpy` (checked by listing it before every start), and `WS_PYTHON`
  names a tripwire outside `PATH`. `tw`: a tripwire under each of those four names is on `PATH`.
  `lg`: the tripwires, and `WS_SELF`, `WS_NATIVE` (0.1.19's list) and `WS_DISPATCH_DEPTH=8`
  inherited. In every pass mise's stand-in fails `which py…` and `which wpy` with status 1. For
  every run: no tripwire was started; no stand-in was given a word naming an interpreter; mise
  was asked `which` only for `--tool restic restic`; and no stand-in saw any of `WS_SELF`,
  `WS_NATIVE` or `WS_DISPATCH_DEPTH`. In `lg`, nothing is refused for them.
- **The checks can fail.** Before the matrix, planted faults (an interpreter in a world's
  `bin`, a variable naming a path outside the world, records of a started tripwire, of mise asked
  for an interpreter and of a hand-off variable reaching a child) must each be found. Nothing is
  started for them.
- **The legacy bridge.** A shell from before stage 9.1 runs `ws.py` itself. In a world with a
  scratch pointer to the deployed binary (Linux: a link at `~/.local/bin/ws`; Windows: a copy at
  `%LOCALAPPDATA%\workstation\bin\ws.exe`), the checkout's `ws.py` is run by the given
  interpreter for `--help`, `help`, `actions`, `complete re`, `complete open a`, `--version`,
  `status --json`, `open --names`, `resume --list` and `open --cd -- alpha` (the hand-back through
  `WS_OUT`), and compared with the binary run directly in a twin world: exit status, stdout,
  stderr, the hand-back file and everything the stand-ins were asked, each the same. Then the
  bridge's refusals, with their exact messages, none of them starting the binary: `WS_SELF`
  naming the binary with a `WS_NATIVE` that lacks the route (127), `WS_DISPATCH_DEPTH=8` (70), no
  pointer (127); `WS_SELF` with a `WS_NATIVE` that lists the route hands it back to that binary
  (0); and, where an interpreter older than 3.11 is given, its version refusal (2). This part
  uses Python deliberately: it is the legacy shell's interpreter, started by its absolute path,
  not the binary's.
- **External tasks.** Read only, from the exported tree: `tasks/health` runs `wpy` and
  `python3 scripts/tool-env.py`; `tasks/tool-env` (Windows: `tool-env-win`) runs `tool-env.py`;
  the update task runs `mise bootstrap`, whose `post-tools` hook runs `tool-env`. `ws health` and
  `ws update` reach them only as `mise -C <home> run health` and `run update` (`update-windows`),
  here the stand-in, and start nothing else. The binary's claim excludes these tasks: they are
  programs a person runs through `ws`, with dependencies of their own (the plan's note).
- **Production untouched.** The state directory (`~/.local/state/workstation`;
  `%LOCALAPPDATA%\workstation`), the configuration directory (`~/.config/workstation`;
  `%USERPROFILE%\.config\workstation`) and the pointer are fingerprinted before and after (names,
  kinds, sizes, contents; links and reparse points recorded, never followed). "Unchanged" is said
  only when both fingerprints were collected whole and are equal.

## How isolation is kept

- **A scratch world for every run.** A new directory under `/tmp` (Linux, short enough for a
  socket path) or `%TEMP%` (Windows), made exclusively; inside it one world per case and pass:
  home (the checkout with the copied catalogue, one project), state, configuration, `bin`, the
  stand-ins' records, `out` (`WS_OUT`), temporary and runtime directories (0700), `xdg`.
- **No inherited setting.** Linux: the script refuses to start unless started with `env -i`
  (`HOME` and `PATH=/usr/bin:/bin` only), and every run is `env -i` with the world's own values.
  Windows: every run's environment is an allow-list of system variables (`SystemRoot`, `windir`,
  `SystemDrive`, `OS`, `PROCESSOR_ARCHITECTURE`, `NUMBER_OF_PROCESSORS`, `PATHEXT`, `USERNAME`,
  `USERDOMAIN`, `COMPUTERNAME`) and the world's values; every other variable of the session is
  removed (`Start-Process -Environment`, PowerShell 7.4 or later). `PATH` is the world's `bin`
  alone; the matrix needs nothing of System32 on it.
- **One guard before every start**: the binary is still the identified one; the scratch root is
  the one made; the world's `bin` holds exactly the stand-ins, each the fixed text (Linux) or the
  built program (Windows), and per pass no interpreter name or every tripwire; every variable is
  one of the world's and every path in one is inside the world; the working directory is inside
  the world. On Windows also: no stand-in's name in the directories searched before `PATH`.
- **Stand-ins only.** Every program a case may start (mise, git, zoxide, fzf, hc, herdr-core,
  zellij, pueue, restic, process-compose, rr, the run command, less, glow, bat, the editors and
  the editor `EDITOR` and `VISUAL` name) is a stand-in: Linux, one fixed bash text written with a
  quoted heredoc; Windows, one fixed C# program built by Windows PowerShell 5.1's `Add-Type` (its
  two paths passed as variables, `PSModulePath` reset to the Machine value), copied under each
  name. Each finds its world from where it is, records every call with one append (Windows: an
  exclusive open, tried again for up to 5 s), including the presence (never the value) of the
  three hand-off variables, and answers from fixed files. It starts nothing but, as `mise exec`
  does, the program after `--`. No real mise, hc, herdr-core, zellij, pueue, restic,
  process-compose, rr, editor or terminal is started.
- **The terminal case without typing.** Linux: util-linux `script` gives `ws` a pseudo-terminal;
  its input is a FIFO that nothing writes to, and the command it runs is a fixed runner beside it
  that finds the binary and the directory from files beside itself. Windows: the stand-in
  program, under the name `conpty-run`, makes a pseudoconsole (ConPTY: no window, no terminal
  application) whose input is a pipe it never writes to. The picker is the stand-in, which reads
  its rows from `ws` and answers from a file. If no terminal could be given the case is NOT
  VERIFIED, not passed.
- **Values as data.** Paths reach the stand-ins and the runner from their own location or as
  arguments; no generated text is evaluated or sourced.
- **Bounded processes, ended only through their handles.** Linux: every process is a foreground
  child started through `/usr/bin/timeout` (TERM at 60 s, KILL 5 s later), which signals only its
  own child and the process group it made. Windows: `Start-Process -PassThru`, waited for through
  the handle with a bound, and ended through the same handle if it is still running then.
  Nothing is signalled by name, pattern or recorded number. Afterwards no process may have its
  working directory or program in the scratch root (a read-only look).
- **Cleanup of what was recorded, nothing else.** What the script made and what each case's run
  made in that case's world (recorded right after the run) is removed, each only while it is
  still the very one recorded (kind, identity, content); directories only when empty; nothing
  recursively. Anything else is kept and named in `cleanup.txt`. The output directory stays.
- **The checkout is read only.** Its `scripts/ws` is copied; `git archive HEAD` (with
  `core.autocrlf=false`, `core.eol=lf`) is extracted into the scratch root for `check-repo`, which
  must leave it as extracted. Nothing in the checkout is written or run.

## How to run

Linux (WSL and RHEL 8; bash 4.4 or later), from your own directory:

```sh
env -i HOME="$HOME" PATH=/usr/bin:/bin /usr/bin/bash accept-linux.sh \
  "$HOME/.local/bin/ws" 953a53a4494157f270662e8c32e2e7c3233dd358679229c3f0eb95990fc19d51 \
  "$HOME/.config/mise" <python 3.11+> <new output directory> [<python older than 3.11>] </dev/null
```

The interpreter is mise's Python by its absolute path (`…/installs/python/<version>/bin/python3`,
never a shim: the script refuses anything that is not an ELF program or resolves to mise). The
optional old interpreter: RHEL 8's `/usr/libexec/platform-python` (3.6), WSL's `/usr/bin/python3`.
The output directory must not exist; its parent must. The run takes about half a minute.

Windows (PowerShell 7.4 or later), from your own directory:

```powershell
pwsh -NoProfile -NonInteractive -File accept-windows.ps1 -Pointer "$env:LOCALAPPDATA\workstation\bin\ws.exe" `
  -Sha256 2bb935773e151857ae0d5fb8f521c4e49af728db593e375e1952db4b78a11d74 -Checkout "$env:USERPROFILE\.config\mise" `
  -Python <python.exe 3.11+> -OutDir <new output directory> [-OldPython <python.exe older than 3.11>]
```

## What the results mean

`results.txt` has one line per check: `PASS:`, `FAIL:`, `NOT VERIFIED:` (a check that could not
be made; never an acceptance) and `NOTE:` (a statement, not a check), then
`VERDICT: PASS | FAIL | INCOMPLETE (n passed, n failed, n not verified)`. PASS needs every check
passed and none not verified; any FAIL is FAIL. The summary printed is at most seven short lines:
the binary, cleanup, production, the matrix, the verdict and the output directory. `log.txt` holds
everything; `cases/<pass>-<case>/` holds each run's words, environment, status, output, the
stand-ins' records and what the run wrote; `prod-before.txt` and `prod-after.txt` the production
fingerprints; `made.tsv` and `by-case.tsv` what cleanup works from; `cleanup.txt` what it kept.

A STOP (the pointer, its SHA-256 or its version is not the released one; the environment is not
the documented one; a fixed text could not be written) ends the run before anything else is
started, with what was made cleaned up.

## Expected results

Linux, with an old interpreter given: `VERDICT: PASS (615 passed, 0 failed, 0 not verified)`, as
the validation run on WSL gave (through a scratch pointer to the released binary): 1 identity, 1
version and 3 self-test checks; 537 for the matrix (33 cases in each of three passes, 5 checks
each, 6 in `lg`, one more for `pick`, `opencd` and `activ8`); 60 for the bridge (its
interpreter's version, 4 for each of the ten commands, the hand-back's cd, 5 for what the
stand-ins were asked, 2 for their records, 9 for the three refusals, 2 for the hand-back to
`WS_SELF`) and 3 for the old interpreter; 5 for the external tasks; and 5 afterwards (the exported
tree, no process left, cleanup, no shell error of the script's own, production). Without an old
interpreter: 3 fewer and one NOT VERIFIED, so INCOMPLETE. `ws resume --json` and
`ws resume --list` say on stderr that `hc ls --json` answered with something that is not its JSON
(the stand-in answers nothing): that is their documented handling, and their exit status is 0.

Windows: not yet run. The same checks, except that `debug check` is documented to exit 2 with
`rr requires Linux` and start nothing, the update task is `update-windows`, the bridge runs with
`WS_SHELL=pwsh` (as the PowerShell profile of before stage 9.1 did) and its refusals name
`mise -C ~ run update-windows`, and both sides of the bridge's comparison run a copy of the
binary in their own world (the bridge's pointer is a copy there, as activation makes one).

## Limitations

- **Absolute paths.** The tripwires catch an interpreter started by one of the four names through
  `PATH` or through a mise lookup. One started by an absolute path, by another name, or through a
  shell or a task is not intercepted (the source names no interpreter; the stage 2.7 evidence
  shows the search). A program started with its environment cleared loses `PATH` too; on Linux
  its name is then looked for in the system's default directories, where a real interpreter, not
  a tripwire, is found.
- **Windows' search before `PATH`.** A program named without a path is looked for first in the
  starting program's directory, System32, System and the Windows directory. The script refuses
  to run when a stand-in's name is there, and reports (a `NOTE: LIMITATION` line, never a change)
  any `python.exe`, `python3.exe`, `py.exe` or `wpy*.exe` there: the Python launcher's `py.exe` is
  usually in the Windows directory, and a start of it would not be recorded.
- **External tasks.** `ws health` and `ws update` run mise tasks that use Python themselves; they
  are stand-ins here, and outside the binary's claim.
- **Production fingerprints** change legitimately if your own `ws` writes state while the script
  runs (a `ws open` elsewhere rewrites the registry); a CHANGED result then names nothing this
  script did.
- **The Windows script** has been parsed and reviewed, not run; its stand-in is compiled on the
  host by Windows PowerShell 5.1.

## Appendix: the scripts, byte for byte

Each script is reproduced exactly; save the block's contents (without the fence lines) and
compare its SHA-256 with the one given before running it.

### A. `accept-linux.sh` (WSL and RHEL; SHA-256 `5a1d76ca3715205484d6bb2eb6016603c213501a0392d4985e4d33a9ce445d7c`)

````bash
#!/bin/bash
# accept-linux.sh: the stage 2.7 (ws 0.2.0) host acceptance on Linux (WSL and RHEL 8; bash 4.4
# or later). Started, from any directory, as
#
#   env -i HOME="$HOME" PATH=/usr/bin:/bin /usr/bin/bash accept-linux.sh \
#     POINTER SHA256 CHECKOUT PYTHON OUTDIR [OLD_PYTHON] </dev/null
#
#   POINTER     the deployed ws's pointer (~/.local/bin/ws): resolved and identified, never run
#   SHA256      the released binary's SHA-256
#   CHECKOUT    the live checkout, READ ONLY: its scripts/ws (the catalogue and the bridge) is
#               copied into the scratch world, and `git archive HEAD` of it is extracted there
#               for `ws check-repo`; nothing in it is written or run
#   PYTHON      an absolute path: the interpreter a shell from before stage 9.1 runs ws.py with
#               (the legacy-bridge part only; never looked up through mise or PATH)
#   OUTDIR      a new directory (its parent must exist): everything is written there
#   OLD_PYTHON  optional, an absolute path: an interpreter older than 3.11, for the bridge's
#               version refusal (RHEL 8: /usr/libexec/platform-python; WSL: /usr/bin/python3)
#
# What it shows, with the deployed binary (by its resolved path, after its SHA-256 and version
# are checked) and stand-ins only: every command of cli::NATIVE, every route (cli::ROUTES), every
# command of cli::OWN and the refusal of ws backup's internal step run in scratch worlds whose
# PATH is the world's own bin and nothing else, each as documented (the matrix of
# crates/ws/tests/no_python.rs), three times: with no interpreter on PATH ("np", WS_PYTHON naming
# a tripwire outside PATH), with tripwires python3, python, wpy and py first on PATH ("tw"), and
# with the hand-off variables WS_SELF, WS_NATIVE and WS_DISPATCH_DEPTH=8 inherited ("lg"). mise
# is a stand-in that fails every `which py...` and `which wpy`, and records it. Then the legacy
# bridge: the copied ws.py run by PYTHON (deliberately: the legacy shell's interpreter, not the
# binary's) against a scratch pointer, compared with the binary run directly, and the bridge's
# refusals. Then what external tasks need Python (read only). Production (the state and
# configuration directories, the pointer) is fingerprinted before and after.
#
# How it keeps isolation: no inherited setting reaches anything it starts (every ws run is
# `env -i` with the world's own values); every program a case may start is a stand-in in the
# world's bin, a fixed text that records each call with one append; the only programs started by
# absolute path are coreutils, findutils, util-linux script (one case: a pseudo-terminal whose
# input is a FIFO nothing writes to), git (`archive`, read only) and tar, the binary, and the two
# interpreters of the bridge part. Every process is a foreground child, bounded by
# /usr/bin/timeout (TERM at the deadline, KILL 5 s later: it signals only its own child and the
# process group it made). Nothing is signalled by name, pattern or recorded number. Cleanup
# removes only what was recorded (what the procedure made, and what each case's run made in that
# case's world, recorded right after it), each only while it is still the very one recorded;
# anything else is kept and named; nothing is removed recursively.
#
# Output: OUTDIR/log.txt (everything), OUTDIR/results.txt (PASS/FAIL/NOT VERIFIED per check and
# the verdict), OUTDIR/cases/<pass>-<case>/ (each run: words, environment, status, output, the
# stand-ins' records, what it wrote), the production fingerprints and the cleanup's account. Only
# a short summary is printed.

set -u
umask 077

EXPECTED_VERSION='ws 0.2.0 (d9348ab14453)'
EXPECTED_PIN=0.2.0
DEADLINE=60
# What 0.1.19 and 0.1.20 listed as their own (NATIVE and ROUTES): a realistic stale WS_NATIVE.
LISTED='edit,diff,status,record,update,baseline,apply,reconcile,complete,help,actions,health,open,runs,bench,backup,debug,services,resume,palette,_preview,usage'
# Every program a case may start (the editor is the one EDITOR and VISUAL name), as stand-ins.
STANDINS=(mise git zoxide fzf hc herdr-core zellij pueue restic process-compose rr job less glow bat hx nvim vim vi ws-test-editor)
TRIPWIRES=(python3 python wpy py)

early() {
  printf 'STOP: %s\n' "$1"
  exit 2
}

# --- arguments and the starting environment ------------------------------------------------
[ "$#" -ge 5 ] && [ "$#" -le 6 ] || early "usage: env -i HOME=\"\$HOME\" PATH=/usr/bin:/bin /usr/bin/bash accept-linux.sh POINTER SHA256 CHECKOUT PYTHON OUTDIR [OLD_PYTHON] </dev/null"
POINTER=$1 SHA=$2 SRC=$3 PY=$4 OUT=$5 OLDPY=${6:-}
for n in $(compgen -e); do
  case $n in HOME | PATH | PWD | SHLVL | _ | OLDPWD) ;; *) early "the environment holds $n: start this with env -i as its first lines say" ;; esac
done
[ "${PATH-}" = /usr/bin:/bin ] || early "PATH must be /usr/bin:/bin (start this with env -i as its first lines say)"
case ${HOME-} in /?*) ;; *) early "HOME must be an absolute path" ;; esac
LC_ALL=C
export LC_ALL
case $POINTER in /*) ;; *) early "POINTER must be an absolute path" ;; esac
[[ $SHA =~ ^[0-9a-f]{64}$ ]] || early "SHA256 must be 64 lowercase hexadecimal digits"
case $SRC in /*) ;; *) early "CHECKOUT must be an absolute path" ;; esac
for f in actions.toml ws.py wslib/cli.py wslib/core.py; do
  [ -f "$SRC/scripts/ws/$f" ] || early "CHECKOUT has no scripts/ws/$f"
done
case $PY in /*) ;; *) early "PYTHON must be an absolute path" ;; esac
[ -f "$PY" ] && [ -x "$PY" ] || early "PYTHON is not a program: $PY"
elf() { # $1 resolves to an ELF program that is not mise (never a shim, a script or a launcher)
  local real magic=
  real=$(/usr/bin/readlink -f -- "$1") || return 1
  case $real in */mise | */shims/*) return 1 ;; esac
  case $1 in */shims/*) return 1 ;; esac
  IFS= read -r -n 4 magic <"$real"
  [ "$magic" = $'\x7fELF' ]
}
elf "$PY" || early "PYTHON must be an interpreter itself (an ELF program, not mise, a shim or a script): $PY"
if [ -n "$OLDPY" ]; then
  case $OLDPY in /*) ;; *) early "OLD_PYTHON must be an absolute path" ;; esac
  [ -f "$OLDPY" ] && [ -x "$OLDPY" ] || early "OLD_PYTHON is not a program: $OLDPY"
  elf "$OLDPY" || early "OLD_PYTHON must be an interpreter itself (an ELF program, not mise, a shim or a script): $OLDPY"
fi
case $OUT in /?*) ;; *) early "OUTDIR must be an absolute path" ;; esac
while [ "${OUT%/}" != "$OUT" ]; do OUT=${OUT%/}; done
[ -n "${OUT##*/}" ] || early "OUTDIR must name a directory"
PROD_STATE=$HOME/.local/state/workstation
PROD_CFG=$HOME/.config/workstation
parent=$(/usr/bin/readlink -f -- "${OUT%/*}/") || early "OUTDIR's parent cannot be resolved"
[ -d "$parent" ] || early "OUTDIR's parent is not a directory"
for inside in "$SRC" "$PROD_STATE" "$PROD_CFG"; do
  r=$(/usr/bin/readlink -f -- "$inside" 2>/dev/null) || continue
  case "$parent/" in "$r"/*) early "OUTDIR must not be inside $inside" ;; esac
done
/usr/bin/mkdir -- "$OUT" 2>/dev/null || early "could not make $OUT: it must not exist yet, and its parent must"
OUT=$parent/${OUT##*/}
/usr/bin/mkdir -- "$OUT/tmp" "$OUT/cases" || early "could not make $OUT's parts"
LOG=$OUT/log.txt
RES=$OUT/results.txt
: >"$RES" || early "could not write $RES"
exec 4>&1 1>>"$LOG" 2>&1

N_PASS=0 N_FAIL=0 N_NV=0
W='' WS='' WS_ID='' W_ID='' STANDIN_SHA='' TREE_OK=0 VERSION_OK=0 CODE='' R=''
SUMMARY=() XENV=() ENVS=() F=()

log() { printf '%s\n' "$*"; }
both() { # a line in the log and in the results
  printf '%s\n' "$1"
  printf '%s\n' "$1" >>"$RES"
}
check() { # $1: 0 when it holds; $2: what was checked
  if [ "$1" = 0 ]; then
    N_PASS=$((N_PASS + 1))
    both "PASS: $2"
  else
    N_FAIL=$((N_FAIL + 1))
    both "FAIL: $2"
  fi
}
notverified() {
  N_NV=$((N_NV + 1))
  both "NOT VERIFIED: $1"
}
note() { both "NOTE: $1"; }
sha_of() { # the SHA-256 of a regular file's bytes (read through standard input, so no name is parsed)
  local s
  s=$(/usr/bin/timeout 60 /usr/bin/sha256sum <"$1") || return 1
  printf '%s\n' "${s%% *}"
}
put() { printf '%s' "$2" >"$1"; }

finish() { # the verdict and the short summary; $1 the exit status
  local verdict
  if [ "$N_FAIL" -gt 0 ]; then verdict=FAIL
  elif [ "$N_NV" -gt 0 ] || [ "$N_PASS" = 0 ]; then verdict=INCOMPLETE
  else verdict=PASS; fi
  both "VERDICT: $verdict ($N_PASS passed, $N_FAIL failed, $N_NV not verified)"
  {
    printf 's27 accept-linux: %s\n' "${SUMMARY_BIN:-binary not identified}"
    for line in "${SUMMARY[@]}"; do printf '%s\n' "$line"; done
    printf 'verdict: %s (%s passed, %s failed, %s not verified)\n' "$verdict" "$N_PASS" "$N_FAIL" "$N_NV"
    printf 'output: %s\n' "$OUT"
  } >&4
  exit "$1"
}

# --- listings: production fingerprints (read only) and the scratch world's record -----------

# fingerprint DIR: one line per entry (kind, mode, size, SHA-256 of a file's bytes or a link's
# target, name), links never followed, a directory's size left out; "absent: DIR" when there is
# nothing there. Exit 1 when anything could not be read (NOT COLLECTED).
fingerprint() {
  local dir=$1 y m s l p sum rc=0 list=$OUT/tmp/fp.list
  if [ ! -e "$dir" ] && [ ! -L "$dir" ]; then
    printf 'absent: %q\n' "$dir"
    return 0
  fi
  /usr/bin/find "$dir" -printf '%y\0%m\0%s\0%l\0%P\0' >"$list" 2>"$OUT/tmp/fp.err" || rc=1
  while IFS= read -r -d '' y && IFS= read -r -d '' m && IFS= read -r -d '' s && IFS= read -r -d '' l && IFS= read -r -d '' p; do
    case $y in
    f) sum=$(sha_of "$dir${p:+/$p}") || {
      sum=NOT-READ
      rc=1
    } ;;
    l) sum="-> $(printf '%q' "$l")" ;;
    d) s=- sum=- ;;
    *) sum=- ;;
    esac
    printf '%s %s %s %s %q\n' "$y" "$m" "$s" "$sum" "${p:-.}"
  done <"$list"
  [ "$rc" = 0 ] || printf 'NOT COLLECTED: %s\n' "$(/usr/bin/head -c 300 "$OUT/tmp/fp.err")"
  return "$rc"
}

# pointer_fp: the pointer as it is (never followed), and the file it resolves to.
pointer_fp() {
  local kind real
  kind=$(/usr/bin/find "$POINTER" -maxdepth 0 -printf '%y %m %l' 2>/dev/null) || kind='absent'
  printf 'pointer %q: %s\n' "$POINTER" "${kind:-absent}"
  real=$(/usr/bin/readlink -f -- "$POINTER" 2>/dev/null) && [ -f "$real" ] &&
    printf 'resolves to %q: %s\n' "$real" "$(sha_of "$real")"
}

production() { # $1 before|after: the three fingerprints into OUT/prod-$1.txt; status 1 if any was not collected
  local rc=0 f=$OUT/prod-$1.txt
  {
    printf '== state %q\n' "$PROD_STATE"
    fingerprint "$PROD_STATE" || rc=1
    printf '== configuration %q\n' "$PROD_CFG"
    fingerprint "$PROD_CFG" || rc=1
    printf '== pointer\n'
    pointer_fp
  } >"$f"
  return "$rc"
}

# tree_listing DIR: one line per entry under DIR and DIR itself, "kind<TAB>dev:inode<TAB>content
# <TAB>path" (content: a file's SHA-256, a link's target, else -), never following a link. Exit 1
# when a name holds a tab, a line feed or a backslash (it cannot be recorded, so it is kept), or
# anything could not be listed or read.
tree_listing() {
  local dir=$1 rc=0 line y id l p sum sums=$OUT/tmp/sums.$BASHPID list=$OUT/tmp/list.$BASHPID
  declare -A SUMS=()
  if [ -n "$(/usr/bin/find "$dir" \( -name $'*\t*' -o -name $'*\n*' -o -name '*\\*' \) -print -quit 2>/dev/null)" ]; then
    rc=1
  fi
  /usr/bin/find "$dir" -type f -exec /usr/bin/sha256sum -- {} + >"$sums" 2>/dev/null || rc=1
  while IFS= read -r line; do
    case $line in '\'*) continue ;; esac
    SUMS[${line#*  }]=${line%% *}
  done <"$sums"
  /usr/bin/find "$dir" -printf '%y\t%D:%i\t%l\t%p\n' >"$list" 2>/dev/null || rc=1
  while IFS= read -r line; do
    y=${line%%$'\t'*} line=${line#*$'\t'}
    id=${line%%$'\t'*} line=${line#*$'\t'}
    l=${line%%$'\t'*} p=${line#*$'\t'}
    case $y in
    f) sum=${SUMS[$p]-?} ;;
    l) sum=$l ;;
    *) sum=- ;;
    esac
    printf '%s\t%s\t%s\t%s\n' "$y" "$id" "$sum" "$p"
  done <"$list"
  /usr/bin/rm -f -- "$sums" "$list"
  return "$rc"
}

made() { # record (append to made.tsv) everything under $1 as made by this procedure, labelled $2
  local line
  tree_listing "$1" >"$OUT/tmp/made.part" || log "made: some names under $1 could not be recorded"
  while IFS= read -r line; do printf '%s\t%s\n' "$2" "$line"; done <"$OUT/tmp/made.part" >>"$OUT/made.tsv"
}

# --- the stand-in and the terminal case's runner: fixed texts --------------------------------
IFS= read -r -d '' STANDIN <<'SH'
#!/bin/bash
# The stage 2.7 acceptance's stand-in: a fixed text, copied under the name of each program a case
# may start, and of each interpreter tripwire. It finds its world from where it is
# (<world>/bin/<name> or <world>/traps/<name>) and records each call in <world>/fake/<name>.calls
# with ONE append: the number of arguments; the presence, never the value, of WS_SELF, WS_NATIVE
# and WS_DISPATCH_DEPTH; the working directory; the arguments, each escaped (\\ \t \n \r); all
# tab-separated. Then it answers from <world>/fake/<name>.*: .pick (a picker: the line for this
# call names the row to choose; !cancel is 130), .rules (lines TEXT|FILE|EXIT: the first TEXT
# found in the space-joined arguments prints FILE and exits EXIT), .exec-env (as `mise exec`: the
# program after the first -- is run with what follows it), .stdout (printed), .exit (the status,
# 0 when absent). It uses bash builtins only and starts nothing but, for .exec-env, that program.
self=$0
case $self in /*) ;; *) self=$PWD/$self ;; esac
name=${self##*/}
world=${self%/*}
world=${world%/*}
fake=$world/fake
line=$#
for v in WS_SELF WS_NATIVE WS_DISPATCH_DEPTH; do
  if [ -z "${!v+x}" ]; then line+=$'\t'"$v=<unset>"
  elif [ -z "${!v}" ]; then line+=$'\t'"$v=<empty>"
  else line+=$'\t'"$v=<set>"; fi
done
a=$PWD
a=${a//\\/\\\\} a=${a//$'\t'/\\t} a=${a//$'\n'/\\n} a=${a//$'\r'/\\r}
line+=$'\t'"cwd=$a"
for a in "$@"; do
  a=${a//\\/\\\\} a=${a//$'\t'/\\t} a=${a//$'\n'/\\n} a=${a//$'\r'/\\r}
  line+=$'\t'"$a"
done
nth=0
if [ -f "$fake/$name.calls" ]; then
  while IFS= read -r _; do nth=$((nth + 1)); done <"$fake/$name.calls"
fi
printf '%s\n' "$line" >>"$fake/$name.calls" || {
  printf '%s (stand-in): this call could not be recorded\n' "$name" >&2
  exit 70
}
if [ -f "$fake/$name.pick" ]; then
  answer='!cancel' i=0
  while IFS= read -r l || [ -n "$l" ]; do
    if [ "$i" = "$nth" ]; then answer=$l; break; fi
    i=$((i + 1))
  done <"$fake/$name.pick"
  rows=() offered="-- call $((nth + 1))"$'\n'
  while IFS= read -r r || [ -n "$r" ]; do
    rows+=("$r")
    case $r in *$'\t'*) offered+=${r#*$'\t'}$'\n' ;; *) offered+=$'\n' ;; esac
  done
  printf '%s' "$offered" >>"$fake/$name.offered"
  case $answer in '!cancel') exit 130 ;; '!none') exit 1 ;; esac
  for r in "${rows[@]}"; do
    case $r in *$'\t'*) shown=${r#*$'\t'} ;; *) shown= ;; esac
    case $shown in *"$answer"*) printf '%s\n' "$r"; exit 0 ;; esac
  done
  exit 1
fi
if [ -f "$fake/$name.rules" ]; then
  asked="$*"
  while IFS='|' read -r text file code || [ -n "$text" ]; do
    [ -n "$text" ] || continue
    case $asked in
    *"$text"*)
      if [ -n "$file" ] && [ -f "$fake/$file" ]; then
        while IFS= read -r l || [ -n "$l" ]; do printf '%s\n' "$l"; done <"$fake/$file"
      fi
      exit "${code:-0}"
      ;;
    esac
  done <"$fake/$name.rules"
fi
if [ -f "$fake/$name.exec-env" ]; then
  args=("$@") k=0
  while [ "$k" -lt "${#args[@]}" ]; do
    if [ "${args[$k]}" = -- ] && [ $((k + 1)) -lt "${#args[@]}" ]; then
      "${args[@]:$((k + 1))}"
      exit $?
    fi
    k=$((k + 1))
  done
fi
if [ -f "$fake/$name.stdout" ]; then
  while IFS= read -r l || [ -n "$l" ]; do printf '%s\n' "$l"; done <"$fake/$name.stdout"
fi
code=0
if [ -f "$fake/$name.exit" ]; then IFS= read -r code <"$fake/$name.exit"; fi
exit "${code:-0}"
SH

IFS= read -r -d '' PICKRUN <<'SH'
#!/bin/bash
# The stage 2.7 acceptance's terminal case: a fixed text. util-linux script starts it as
# `script -q -e -c ./pick-run /dev/null`, from the directory it is in, in a pseudo-terminal of
# script's own whose input is a FIFO nothing ever writes to: no key is typed. It changes to the
# directory named in the file `cwd` beside it and becomes the program named in `ws-path` beside
# it, with no words (the palette), so that ws sees a person at a terminal.
case $0 in /*) here=${0%/*} ;; *) here=$PWD/${0%/*} ;; esac
IFS= read -r ws <"$here/ws-path" || exit 125
IFS= read -r dir <"$here/cwd" || exit 125
if [ -t 0 ] && [ -t 1 ]; then printf 'a terminal\n' >"$here/tty-seen"; else printf 'no terminal\n' >"$here/tty-seen"; fi
cd -- "$dir" || exit 125
exec "$ws"
SH

# --- the case worlds --------------------------------------------------------------------------

# build_world ROOT SETUP PASS: a new world (as crates/ws/tests/support/worlds.rs builds one, with
# every stand-in): home (the checkout with the copied catalogue, one project), state, cfg, bin,
# fake (the stand-ins' answers and records), out (WS_OUT), tmp, run (XDG_RUNTIME_DIR, 0700), xdg,
# traps, harness. PASS np: no interpreter on PATH, a tripwire for WS_PYTHON outside it; tw and lg:
# the tripwires first (and only) on PATH.
build_world() {
  local R=$1 setup=$2 pass=$3 n f
  /usr/bin/mkdir -m 700 -- "$R" || return 1
  /usr/bin/mkdir -p -- "$R/home/.config/mise/.git" "$R/home/.config/mise/scripts/ws" "$R/home/projects/alpha/.git" \
    "$R/state" "$R/cfg" "$R/bin" "$R/fake" "$R/out" "$R/tmp" "$R/xdg/state" "$R/xdg/config" "$R/xdg/data" \
    "$R/xdg/cache" "$R/traps" "$R/harness" || return 1
  /usr/bin/mkdir -m 700 -- "$R/run" || return 1
  put "$R/home/.config/mise/README.md" $'# checkout\n\n## ws\n\nthe commands\n' || return 1
  put "$R/home/.config/mise/.git/HEAD" $'ref: refs/heads/main\n' || return 1
  put "$R/home/projects/alpha/.git/HEAD" $'ref: refs/heads/main\n' || return 1
  /usr/bin/cp -- "$SRC/scripts/ws/actions.toml" "$R/home/.config/mise/scripts/ws/actions.toml" || return 1
  local exes=()
  for n in "${STANDINS[@]}"; do
    put "$R/bin/$n" "$STANDIN" || return 1
    exes+=("$R/bin/$n")
  done
  if [ "$pass" = np ]; then
    put "$R/traps/python-trap" "$STANDIN" || return 1
    put "$R/fake/python-trap.exit" $'97\n' || return 1
    exes+=("$R/traps/python-trap")
  else
    for n in "${TRIPWIRES[@]}"; do
      put "$R/bin/$n" "$STANDIN" || return 1
      put "$R/fake/$n.exit" $'97\n' || return 1
      exes+=("$R/bin/$n")
    done
  fi
  # mise: a question for an interpreter fails (and is recorded), the pinned restic is the
  # world's, `dot edit` exits 3, `dot diff` prints a diff, no tasks, a status with three targets.
  put "$R/fake/mise.rules" $'which py||1\nwhich wpy||1\nwhich --tool restic restic|restic-path|0\ndot edit||3\ndot diff|diff.txt|0\ntasks ls|tasks.json|0\ndot status --json|status.json|0\n' || return 1
  put "$R/fake/diff.txt" $'a diff from mise\n' || return 1
  put "$R/fake/tasks.json" $'[]\n' || return 1
  put "$R/fake/status.json" '{"files": [{"target": "~/.zshrc"}, {"target": "~/.zshenv"}, {"target": "~/.gitconfig"}]}'$'\n' || return 1
  put "$R/fake/restic-path" "$R/bin/restic"$'\n' || return 1
  put "$R/harness/cwd" "$R/home/.config/mise"$'\n' || return 1
  case $setup in
  base | workspaces) ;;
  no_dotfiles) put "$R/fake/status.json" '{"files": [], "edits": [], "history": {}}'$'\n' || return 1 ;;
  in_project | debug) put "$R/harness/cwd" "$R/home/projects/alpha"$'\n' || return 1 ;;
  services)
    put "$R/harness/cwd" "$R/home/projects/alpha"$'\n' || return 1
    put "$R/fake/mise.exec-env" $'\n' || return 1
    ;;
  backup)
    put "$R/cfg/backup.toml" "repository = '$R/repository'"$'\n' || return 1
    put "$R/fake/mise.exec-env" $'\n' || return 1
    ;;
  previews)
    /usr/bin/mkdir -- "$R/previews" || return 1
    put "$R/previews/0.txt" $'the first row\n' || return 1
    ;;
  picks)
    put "$R/fake/fzf.pick" $'Dotfile status\n' || return 1
    put "$R/harness/pick-run" "$PICKRUN" || return 1
    put "$R/harness/ws-path" "$WS"$'\n' || return 1
    /usr/bin/mkfifo -m 600 -- "$R/harness/no-input" || return 1
    exes+=("$R/harness/pick-run")
    ;;
  pinned)
    put "$R/home/.config/mise/config.toml" $'[tools]\n"github:ArrushC/workstation" = { version = "'"$EXPECTED_PIN"$'" }\n' || return 1
    ;;
  bridge | bridge-nopointer)
    /usr/bin/mkdir -- "$R/home/.config/mise/scripts/ws/wslib" || return 1
    /usr/bin/cp -- "$SRC/scripts/ws/ws.py" "$R/home/.config/mise/scripts/ws/ws.py" || return 1
    for f in "$SRC"/scripts/ws/wslib/*.py; do
      /usr/bin/cp -- "$f" "$R/home/.config/mise/scripts/ws/wslib/${f##*/}" || return 1
    done
    if [ "$setup" = bridge ]; then
      /usr/bin/mkdir -p -- "$R/home/.local/bin" || return 1
      /usr/bin/ln -s -- "$WS" "$R/home/.local/bin/ws" || return 1
    fi
    ;;
  *) return 1 ;;
  esac
  /usr/bin/chmod 755 -- "${exes[@]}" || return 1
}

# The environment of a run in world R: its own values only (env -i), nothing inherited. Sets ENVS.
world_env() { # R pass person
  local R=$1 pass=$2 person=$3
  ENVS=(PATH="$R/bin" HOME="$R/home" WS_REPO="$R/home/.config/mise" WS_STATE_DIR="$R/state"
    WS_CONFIG_DIR="$R/cfg" WS_SHELL=zsh WS_OUT="$R/out/ws-out" TMPDIR="$R/tmp" XDG_RUNTIME_DIR="$R/run"
    XDG_STATE_HOME="$R/xdg/state" XDG_CONFIG_HOME="$R/xdg/config" XDG_DATA_HOME="$R/xdg/data"
    XDG_CACHE_HOME="$R/xdg/cache" EDITOR=ws-test-editor VISUAL=ws-test-editor)
  [ "$person" = 1 ] || ENVS+=(WS_NONINTERACTIVE=1)
  case $pass in
  np) ENVS+=(WS_PYTHON="$R/traps/python-trap") ;;
  lg) ENVS+=(WS_SELF="$R/legacy/ws" WS_NATIVE="$LISTED" WS_DISPATCH_DEPTH=8) ;;
  esac
}

# guard R PASS CWD: before every start, the one yes or no. The binary is still the identified
# one; the scratch root is the one made; the world's bin holds exactly the stand-ins (each the
# fixed text) and, per PASS, no interpreter name (np) or every tripwire (tw, lg); every variable
# of the run is one of the world's, every path in it inside the world (WS_SELF may name the
# binary, for the bridge's refusal); the working directory is inside the world.
guard() {
  local R=$1 pass=$2 cwd=$3 bad=() e n v want got line y p s stem
  [ "$(sha_of "$WS")" = "$SHA" ] && [ "$(/usr/bin/stat -c '%d:%i' -- "$WS")" = "$WS_ID" ] || bad+=("the binary is not the identified one")
  [ "$(/usr/bin/stat -c '%d:%i:%a:%u' -- "$W")" = "$W_ID" ] || bad+=("the scratch root changed")
  local names=("${STANDINS[@]}")
  [ "$pass" = np ] || names+=("${TRIPWIRES[@]}")
  want=$(printf '%s\n' "${names[@]}" | /usr/bin/sort)
  got=$(/usr/bin/find "$R/bin" -mindepth 1 -printf '%f\n' | /usr/bin/sort)
  [ "$got" = "$want" ] || bad+=("the world's bin is not exactly the stand-ins")
  while IFS= read -r line; do
    y=${line%% *} p=${line#* }
    [ "$y" = f ] || bad+=("$p is not a plain file")
  done < <(/usr/bin/find "$R/bin" -mindepth 1 -printf '%y %p\n')
  while IFS= read -r line; do
    [ "${line%% *}" = "$STANDIN_SHA" ] || bad+=("${line#*  } is not the stand-in")
  done < <(/usr/bin/find "$R/bin" -mindepth 1 -type f -exec /usr/bin/sha256sum -- {} +)
  if [ "$pass" = np ]; then
    while IFS= read -r n; do
      stem=${n,,} stem=${stem%.*}
      case $stem in python | python3 | py | wpy) bad+=("an interpreter is on PATH: $n") ;; esac
    done <<<"$got"
  fi
  for e in "${ENVS[@]}"; do
    n=${e%%=*} v=${e#*=}
    case $n in
    PATH | HOME | WS_REPO | WS_STATE_DIR | WS_CONFIG_DIR | WS_OUT | TMPDIR | XDG_RUNTIME_DIR | XDG_STATE_HOME | XDG_CONFIG_HOME | XDG_DATA_HOME | XDG_CACHE_HOME | WS_PYTHON)
      case $v in "$R"/*) ;; *) bad+=("$n is outside the world") ;; esac
      case $v in *'/../'* | *'/..') bad+=("$n climbs out") ;; esac
      ;;
    WS_SELF) case $v in "$R"/* | "$WS") ;; *) bad+=("WS_SELF names something else") ;; esac ;;
    WS_SHELL | EDITOR | VISUAL | WS_NONINTERACTIVE | WS_NATIVE | WS_DISPATCH_DEPTH | PYTHONDONTWRITEBYTECODE | PYTHONUTF8) ;;
    *) bad+=("$n is not one of the world's variables") ;;
    esac
  done
  [ "${ENVS[0]}" = "PATH=$R/bin" ] || bad+=("PATH is not the world's bin alone")
  case $cwd in "$R"/*) [ -d "$cwd" ] || bad+=("the working directory is not there") ;; *) bad+=("the working directory is outside the world") ;; esac
  if [ "${#bad[@]}" -gt 0 ]; then
    printf 'guard: %s\n' "${bad[@]}"
    return 1
  fi
  return 0
}

# run LABEL R PASS MODE ARGS...: one start in world R (MODE ws: the binary; person: the binary at
# a pseudo-terminal; bridge: PYTHON running the world's ws.py; oldbridge: OLD_PYTHON running it),
# with ENVS (and XENV), its input empty, its output in OUT/cases/LABEL. Sets CODE.
run() {
  local label=$1 R=$2 pass=$3 mode=$4 cwd d
  shift 4
  d=$OUT/cases/$label
  /usr/bin/mkdir -p -- "$d" || return 1
  IFS= read -r cwd <"$R/harness/cwd"
  world_env "$R" "$pass" "$([ "$mode" = person ] && echo 1 || echo 0)"
  case $mode in bridge | oldbridge) ENVS+=(WS_SHELL=bash PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1) ;; esac
  [ "${#XENV[@]}" = 0 ] || ENVS+=("${XENV[@]}")
  printf '%s\n' "$@" >"$d/args"
  printf '%s\n' "${ENVS[@]}" >"$d/env"
  if ! guard "$R" "$pass" "$cwd" >"$d/guard" 2>&1; then
    CODE=guard
    return 1
  fi
  case $mode in
  ws) (cd -- "$cwd" && exec /usr/bin/env -i "${ENVS[@]}" /usr/bin/timeout -k 5 "$DEADLINE" "$WS" "$@") </dev/null >"$d/stdout" 2>"$d/stderr" ;;
  person) (exec 7<>"$R/harness/no-input" && cd -- "$R/harness" &&
    exec /usr/bin/env -i "${ENVS[@]}" /usr/bin/timeout -k 5 "$DEADLINE" /usr/bin/script -q -e -c ./pick-run /dev/null <&7 7<&-) </dev/null >"$d/stdout" 2>"$d/stderr" ;;
  bridge) (cd -- "$cwd" && exec /usr/bin/env -i "${ENVS[@]}" /usr/bin/timeout -k 5 "$DEADLINE" "$PY" "$R/home/.config/mise/scripts/ws/ws.py" "$@") </dev/null >"$d/stdout" 2>"$d/stderr" ;;
  oldbridge) (cd -- "$cwd" && exec /usr/bin/env -i "${ENVS[@]}" /usr/bin/timeout -k 5 "$DEADLINE" "$OLDPY" "$R/home/.config/mise/scripts/ws/ws.py" "$@") </dev/null >"$d/stdout" 2>"$d/stderr" ;;
  esac
  CODE=$?
  printf '%s\n' "$CODE" >"$d/code"
  [ -f "$R/out/ws-out" ] && /usr/bin/cp -- "$R/out/ws-out" "$d/handback"
  return 0
}

# text FILE R: the file's bytes as text, carriage returns dropped, the world's path made <ROOT>.
text() {
  local t=
  [ -f "$1" ] && IFS= read -r -d '' t <"$1"
  t=${t//$'\r'/}
  t=${t//"$2"/<ROOT>}
  printf '%s' "$t"
}

split_tabs() { # $1 → the array F, split exactly at each tab (empty fields kept)
  local s=$1
  F=()
  while :; do
    case $s in
    *$'\t'*) F+=("${s%%$'\t'*}") s=${s#*$'\t'} ;;
    *) F+=("$s"); break ;;
    esac
  done
}

is_python_word() { # a word naming an interpreter (no_python.rs names_a_python)
  local w=${1,,} b
  b=${w##*/}
  case ${b%.*} in python | python3 | py | wpy) return 0 ;; esac
  case $w in python | python3 | py | wpy | python*) return 0 ;; esac
  return 1
}

# calls_problems R: one line for each thing wrong in the stand-ins' records: a tripwire started,
# a word naming an interpreter, mise asked `which` for anything but the pinned restic, one of the
# hand-off variables reaching a child, a record that is not whole.
calls_problems() {
  local R=$1 f name line k
  for f in "$R"/fake/*.calls; do
    [ -e "$f" ] || continue
    name=${f##*/} name=${name%.calls}
    if is_python_word "$name"; then
      printf 'the %s tripwire was started (%s call(s))\n' "$name" "$(/usr/bin/wc -l <"$f")"
      continue
    fi
    while IFS= read -r line || [ -n "$line" ]; do
      split_tabs "$line"
      if [ "${#F[@]}" -lt 5 ] || [ "${F[0]}" != $((${#F[@]} - 5)) ]; then
        printf '%s: a record that is not whole: %s\n' "$name" "$line"
        continue
      fi
      [ "${F[1]}" = 'WS_SELF=<unset>' ] || printf '%s: WS_SELF reached it (%s)\n' "$name" "${F[1]}"
      [ "${F[2]}" = 'WS_NATIVE=<unset>' ] || printf '%s: WS_NATIVE reached it (%s)\n' "$name" "${F[2]}"
      [ "${F[3]}" = 'WS_DISPATCH_DEPTH=<unset>' ] || printf '%s: WS_DISPATCH_DEPTH reached it (%s)\n' "$name" "${F[3]}"
      for ((k = 5; k < ${#F[@]}; k++)); do
        if is_python_word "${F[k]}"; then printf '%s was asked for an interpreter: %s\n' "$name" "${line//"$R"/<ROOT>}"; fi
      done
      if [ "$name" = mise ]; then
        for ((k = 5; k < ${#F[@]}; k++)); do
          if [ "${F[k]}" = which ]; then
            [ "${F[k + 1]-}|${F[k + 2]-}|${F[k + 3]-}" = '--tool|restic|restic' ] ||
              printf 'mise was asked `which` for something else: %s\n' "${line//"$R"/<ROOT>}"
            break
          fi
        done
      fi
    done <"$f"
  done
}

# after LABEL R: what the run made in its world (each new entry recorded, for the cleanup, as
# made by that case), what it changed or removed of what was made for it, and the records kept.
after() {
  local label=$1 R=$2 line path rest d=$OUT/cases/$1
  declare -A BEFORE=()
  /usr/bin/mkdir -p -- "$d"
  while IFS= read -r line; do
    path=${line#*$'\t'*$'\t'*$'\t'} rest=${line%$'\t'*}
    BEFORE[$path]=$rest
  done <"$OUT/tmp/before.$label"
  tree_listing "$R" >"$OUT/tmp/after" || printf 'some names under the world could not be recorded (kept at cleanup)\n' >>"$d/wrote"
  while IFS= read -r line; do
    path=${line#*$'\t'*$'\t'*$'\t'} rest=${line%$'\t'*}
    if [ -z "${BEFORE[$path]+x}" ]; then
      printf '%s\t%s\n' "$label" "$line" >>"$OUT/by-case.tsv"
      case $path in "$R"/fake/*) ;; *) printf 'made: %s %s\n' "${line%%$'\t'*}" "${path#"$R"/}" >>"$d/wrote" ;; esac
    elif [ "${BEFORE[$path]}" != "$rest" ]; then
      printf 'changed: %s\n' "${path#"$R"/}" >>"$d/wrote"
    fi
    unset 'BEFORE[$path]'
  done <"$OUT/tmp/after"
  for path in "${!BEFORE[@]}"; do printf 'removed: %s\n' "${path#"$R"/}" >>"$d/wrote"; done
  for f in "$R"/fake/*.calls "$R"/fake/*.offered; do
    [ -e "$f" ] && /usr/bin/cp -- "$f" "$d/${f##*/}"
  done
}

new_world() { # LABEL SETUP PASS: build it and record it as made; sets R
  R=$W/$1
  if ! build_world "$R" "$2" "$3"; then
    [ -e "$R" ] && made "$R" "$1"
    check 1 "$1: its world was built"
    return 1
  fi
  made "$R" "$1"
  /usr/bin/cp -- "$OUT/tmp/made.part" "$OUT/tmp/before.$1"
}

# --- 1. identity of what runs ------------------------------------------------------------------
log "stage 2.7 (ws 0.2.0) host acceptance, Linux: started $(/usr/bin/date -u '+%Y-%m-%dT%H:%M:%SZ')"
log "bash ${BASH_VERSION}; $(/usr/bin/uname -sr)"
stop() {
  check 1 "$1"
  SUMMARY+=("STOP: $1")
  [ -n "$W" ] && cleanup
  finish 1
}
for t in env timeout script find sha256sum readlink mktemp mkdir rmdir rm chmod cp ln mkfifo sort grep xargs stat head wc date uname tr cat; do
  [ -x "/usr/bin/$t" ] || early "/usr/bin/$t is missing"
done
v=$(/usr/bin/timeout --version </dev/null | /usr/bin/head -1)
case $v in *coreutils*) log "deadlines: $v" ;; *) stop "/usr/bin/timeout is not coreutils' timeout: nothing was started" ;; esac
v=$(/usr/bin/script --version </dev/null)
case $v in *util-linux*) log "terminal case: $v" ;; *) stop "/usr/bin/script is not util-linux's script: nothing was started" ;; esac

WS=$(/usr/bin/readlink -f -- "$POINTER") && [ -f "$WS" ] && [ ! -L "$WS" ] || {
  WS=''
  stop "the pointer $POINTER does not resolve to a plain file: nothing was started"
}
got=$(sha_of "$WS")
[ "$got" = "$SHA" ] || {
  WS=''
  stop "the binary $POINTER resolves to does not have the expected SHA-256 (it has ${got:-none}): nothing was started"
}
WS_ID=$(/usr/bin/stat -c '%d:%i' -- "$WS")
check 0 "the pointer resolves to a plain file with the expected SHA-256 ($SHA): $WS"
SUMMARY_BIN="sha256 ${SHA:0:12}..."

# --- 2. production, before ---------------------------------------------------------------------
production before
PROD_BEFORE=$?
if [ "$PROD_BEFORE" = 0 ]; then log "production fingerprint, before: $OUT/prod-before.txt"; else notverified "the production fingerprint before could not be collected whole ($OUT/prod-before.txt)"; fi

cleanup() {
  local line label path rest kind cur files=() dirs=() kept=0 gone=0 removed_f=0 removed_d=0 n
  declare -A NOW=()
  log "== cleanup of $W"
  [ -d "$W" ] || {
    log "nothing to clean: $W is not there"
    return
  }
  /usr/bin/cat -- "$OUT/made.tsv" "$OUT/by-case.tsv" 2>/dev/null | while IFS= read -r line; do printf '%s\n' "${line#*$'\t'}"; done >"$OUT/tmp/recorded"
  tree_listing "$W" >"$OUT/tmp/now" || log "cleanup: some names under $W cannot be recorded; they are kept"
  while IFS= read -r line; do
    path=${line#*$'\t'*$'\t'*$'\t'}
    NOW[$path]=${line%$'\t'*}
  done <"$OUT/tmp/now"
  : >"$OUT/cleanup.txt"
  while IFS= read -r line; do
    path=${line#*$'\t'*$'\t'*$'\t'} rest=${line%$'\t'*} kind=${line%%$'\t'*}
    case $path in "$W" | "$W"/*) ;; *)
      printf 'kept (outside the scratch root, never touched): %s\n' "$path" >>"$OUT/cleanup.txt"
      continue
      ;;
    esac
    cur=${NOW[$path]-}
    if [ -z "$cur" ]; then
      gone=$((gone + 1))
    elif [ "$cur" != "$rest" ]; then
      printf 'kept (changed since it was recorded): %s\n' "$path" >>"$OUT/cleanup.txt"
    elif [ "$kind" = d ]; then
      dirs+=("$path")
    else
      files+=("$path")
    fi
  done < <(/usr/bin/sort -t $'\t' -k4,4 -r "$OUT/tmp/recorded")
  if [ "${#files[@]}" -gt 0 ]; then
    printf '%s\0' "${files[@]}" | /usr/bin/xargs -0 /usr/bin/rm -f -- || log "cleanup: rm reported a failure"
  fi
  if [ "${#dirs[@]}" -gt 0 ]; then
    printf '%s\0' "${dirs[@]}" | /usr/bin/xargs -0 /usr/bin/rmdir -- 2>>"$OUT/cleanup.txt" || log "cleanup: some directories were not empty (kept)"
  fi
  for path in "${files[@]}"; do [ -e "$path" ] || [ -L "$path" ] || removed_f=$((removed_f + 1)); done
  for path in "${dirs[@]}"; do [ -e "$path" ] || removed_d=$((removed_d + 1)); done
  if [ -e "$W" ]; then
    /usr/bin/find "$W" -printf 'kept (left in the scratch root): %y %p\n' >>"$OUT/cleanup.txt" 2>&1
    kept=$(/usr/bin/grep -c '^kept' "$OUT/cleanup.txt")
  else
    kept=$(/usr/bin/grep -c '^kept' "$OUT/cleanup.txt")
  fi
  n="removed $removed_f files, links and FIFOs and $removed_d directories of what was recorded"
  [ "$gone" = 0 ] || n+="; $gone recorded entries were already gone"
  log "cleanup: $n"
  if [ -e "$W" ]; then
    check 1 "cleanup removed everything this procedure made, and only that: $kept entries kept and named in $OUT/cleanup.txt ($n)"
    SUMMARY+=("cleanup: $kept entries kept (see cleanup.txt); $n")
  else
    check 0 "cleanup removed everything this procedure made, and only that ($n; $W is gone)"
    SUMMARY+=("cleanup: everything it made removed")
  fi
}

# --- 3. the scratch root ----------------------------------------------------------------------
W=$(/usr/bin/mktemp -d /tmp/s27w.XXXXXXXX) || {
  W=''
  stop "mktemp could not make a scratch directory under /tmp: nothing was started"
}
if [ -L "$W" ] || [ ! -d "$W" ] || [ ! -O "$W" ] || [ -n "$(/usr/bin/find "$W" -mindepth 1 -print -quit)" ] || [ "$(cd -- "$W" && pwd -P)" != "$W" ]; then
  W=''
  stop "the scratch directory is not new, empty, a plain directory and this user's: nothing was started"
fi
W_ID=$(/usr/bin/stat -c '%d:%i:%a:%u' -- "$W")
log "scratch root: $W ($W_ID)"
made "$W" harness
/usr/bin/mkdir -- "$W/lib" && put "$W/lib/standin" "$STANDIN" && put "$W/lib/pick-run" "$PICKRUN" || stop "the fixed texts could not be written: nothing was started"
STANDIN_SHA=$(sha_of "$W/lib/standin")
log "stand-in: $W/lib/standin, SHA-256 $STANDIN_SHA; terminal runner: $W/lib/pick-run, SHA-256 $(sha_of "$W/lib/pick-run")"
made "$W/lib" harness


# --- 4. the exported tree and the copies ----------------------------------------------------------
HEAD_REV=''
[ -x /usr/bin/git ] && HEAD_REV=$(/usr/bin/git -C "$SRC" rev-parse HEAD 2>/dev/null)
if [ -x /usr/bin/tar ] && [ -n "$HEAD_REV" ] && /usr/bin/mkdir -- "$W/tree"; then
  /usr/bin/git -C "$SRC" -c core.autocrlf=false -c core.eol=lf archive --format=tar HEAD | /usr/bin/tar -x -p -f - -C "$W/tree"
  st=("${PIPESTATUS[@]}")
  if [ "${st[0]}" = 0 ] && [ "${st[1]}" = 0 ]; then
    TREE_OK=1
    log "exported tree: git archive of $SRC at $HEAD_REV, into $W/tree"
  else
    log "the export failed: git ${st[0]}, tar ${st[1]}"
  fi
  made "$W/tree" harness
  /usr/bin/cp -- "$OUT/tmp/made.part" "$OUT/tmp/tree-made"
fi
if [ "$TREE_OK" = 1 ]; then
  same=0
  for f in actions.toml ws.py wslib/cli.py wslib/core.py wslib/__init__.py; do
    [ -f "$SRC/scripts/ws/$f" ] || continue
    if [ "$(sha_of "$SRC/scripts/ws/$f")" != "$(sha_of "$W/tree/scripts/ws/$f" 2>/dev/null)" ]; then
      same=1
      log "the checkout's scripts/ws/$f differs from HEAD's"
    fi
  done
  [ "$same" = 0 ] && log "the checkout's scripts/ws (catalogue and bridge) is HEAD's ($HEAD_REV)"
else
  notverified "the checkout could not be exported (git archive HEAD): check-repo on an exported tree is not run"
fi

# --- 5. the version, in a world of its own --------------------------------------------------------
vout=''
if new_world v0-version base np; then
  XENV=()
  run v0-version "$R" np ws --version
  vout=$(text "$OUT/cases/v0-version/stdout" "$R")
  after v0-version "$R"
  if [ "$CODE" = 0 ] && [ "$vout" = "$EXPECTED_VERSION" ]; then
    check 0 "the binary says $EXPECTED_VERSION"
    SUMMARY_BIN="$EXPECTED_VERSION, sha256 ${SHA:0:12}..."
    VERSION_OK=1
  fi
fi
# (A gate of its own, outside the block above: a shell error inside it must not let anything on.)
[ "$VERSION_OK" = 1 ] || stop "the binary does not say $EXPECTED_VERSION (it said ${vout:-nothing}, exit ${CODE:-none}): nothing else was started"

# --- 5b. the checks can fail: each shown on a planted fault, nothing started ------------------------
if new_world st-guard base np; then
  put "$R/bin/python3" "$STANDIN" && /usr/bin/chmod 755 -- "$R/bin/python3"
  world_env "$R" np 0
  guard "$R" np "$R/home/.config/mise" >"$OUT/tmp/st-guard" 2>&1
  rc=$?
  [ "$rc" != 0 ] && /usr/bin/grep -q -F 'an interpreter is on PATH: python3' "$OUT/tmp/st-guard"
  check $? "self-test: the guard refuses a world whose PATH holds an interpreter (planted bin/python3; nothing started)"
  world_env "$R" np 0
  ENVS+=(HOME=/tmp/outside-the-world)
  guard "$R" np "$R/home/.config/mise" >"$OUT/tmp/st-guard2" 2>&1
  rc=$?
  [ "$rc" != 0 ] && /usr/bin/grep -q -F 'HOME is outside the world' "$OUT/tmp/st-guard2"
  check $? "self-test: the guard refuses a run whose environment names a path outside the world (nothing started)"
  after st-guard "$R"
fi
if new_world st-calls base np; then
  put "$R/fake/python3.calls" $'0\tWS_SELF=<unset>\tWS_NATIVE=<unset>\tWS_DISPATCH_DEPTH=<unset>\tcwd=/x\n'
  put "$R/fake/mise.calls" $'4\tWS_SELF=<unset>\tWS_NATIVE=<unset>\tWS_DISPATCH_DEPTH=<unset>\tcwd=/x\t-C\t/h\twhich\tpython3\n'
  put "$R/fake/git.calls" $'1\tWS_SELF=<set>\tWS_NATIVE=<unset>\tWS_DISPATCH_DEPTH=<set>\tcwd=/x\tstatus\n'
  problems=$(calls_problems "$R")
  n=0
  for want in 'the python3 tripwire was started' 'mise was asked for an interpreter' 'mise was asked `which` for something else' 'git: WS_SELF reached it' 'git: WS_DISPATCH_DEPTH reached it'; do
    case $problems in *"$want"*) n=$((n + 1)) ;; esac
  done
  [ "$n" = 5 ] && [ "$(printf '%s\n' "$problems" | /usr/bin/wc -l)" = 5 ]
  check $? "self-test: the record check finds a started tripwire, mise asked for an interpreter, and a hand-off variable reaching a child (planted records; $n of 5 found)"
  after st-calls "$R"
fi

# --- 6. the matrix (crates/ws/tests/no_python.rs) ------------------------------------------------
C_NAME=() C_SETUP=() C_CODE=() C_OUT=() C_ERR=() C_START=() C_PERSON=() C_ARGS=()
add() { # NAME SETUP CODE OUT ERR STARTED PERSON WORDS...
  C_NAME+=("$1") C_SETUP+=("$2") C_CODE+=("$3") C_OUT+=("$4") C_ERR+=("$5") C_START+=("$6") C_PERSON+=("$7")
  shift 7
  local IFS=$'\037'
  C_ARGS+=("$*")
}
# cli::NATIVE
add edit base 3 '' '' mise 0 edit '~/.zshrc'
add diff base 0 $'a diff from mise\n' '' mise 0 diff
add status base 0 '{"files": [' '' mise 0 status --json
add record base 0 '' '' mise 0 record
add update base 0 '' '' mise 0 update
add baseline base 0 '0 file(s) recorded' '' '' 0 baseline status
add apply no_dotfiles 0 'no local edit would be overwritten' '' mise 0 apply
add reconc no_dotfiles 0 'Nothing to reconcile' '' mise 0 reconcile --list
add compl base 0 $'reconcile\nrecord\nresume\n' '' '' 0 complete re
add complop base 0 '' '' zoxide 0 complete open a
add help base 0 'ws status' '' '' 0 help
add actions base 0 '"title": "Dotfile status"' '' mise 0 actions --json
add health base 0 '' '' mise 0 health --report
add openls workspaces 0 alpha '' zoxide 0 open --list
add opencd workspaces 0 alpha '' '' 0 open --cd alpha
add runsls base 0 'No recorded runs.' '' '' 0 runs list
add runs in_project 0 'ws runs: ' '' 'job git' 0 runs start -- job 'an argument'
add bench base 0 '' '' '' 0 bench list
add backup backup 0 '' '' 'mise restic' 0 backup snapshots
add debug debug 0 'Recording and replaying' '' rr 0 debug check
add svc services 0 '' '' 'mise process-compose' 0 services
add resume in_project 0 '' '' '' 0 resume --json
# cli::ROUTES: the palette with no words, with search words, a person picking; fzf's preview; usage
add palette base 0 'Dotfile status' '' mise 0
add search base 0 'Dotfile status' '' '' 0 dotfile status
add pick picks 0 '' '' 'fzf mise' 1
add preview previews 0 $'the first row\n' '' '' 0 _preview '<ROOT>/previews' 0
add usage base 0 'usage: ws [words...]' '' '' 0 --help
# cli::OWN
add version base 0 "$EXPECTED_VERSION" '' '' 0 --version
add checkrp base 1 '' 'cannot operate' '' 0 check-repo '<ROOT>/home/.config/mise'
[ "$TREE_OK" = 1 ] && add checkx base 0 'can operate' '' '' 0 check-repo '<TREE>'
add activ base 1 '' 'this checkout pins no ws' '' 0 activate
add activ8 pinned 0 "now names ws $EXPECTED_PIN" '' '' 0 activate
# ws backup's internal step, by itself: refused, nothing started
add guard base 2 '' "is ws backup's own step" '' 0 _restic
log "the matrix: ${#C_NAME[@]} cases: ${C_NAME[*]}"

for pass in np tw lg; do
  for i in "${!C_NAME[@]}"; do
    label=$pass-${C_NAME[i]}
    new_world "$label" "${C_SETUP[i]}" "$pass" || continue
    IFS=$'\037' read -r -a words <<<"${C_ARGS[i]}"
    for k in "${!words[@]}"; do
      words[k]=${words[k]//<ROOT>/$R}
      words[k]=${words[k]//<TREE>/$W/tree}
    done
    XENV=()
    mode=ws
    [ "${C_PERSON[i]}" = 1 ] && mode=person
    log "== $label: ws ${words[*]}"
    run "$label" "$R" "$pass" "$mode" "${words[@]}"
    if [ "$CODE" = guard ]; then
      check 1 "$label: the guard held before the start ($(/usr/bin/head -3 "$OUT/cases/$label/guard" | /usr/bin/tr '\n' ' '))"
      after "$label" "$R"
      continue
    fi
    out=$(text "$OUT/cases/$label/stdout" "$R"; printf x) out=${out%x}
    err=$(text "$OUT/cases/$label/stderr" "$R"; printf x) err=${err%x}
    [ "$CODE" = "${C_CODE[i]}" ]
    check $? "$label: exit $CODE (documented: ${C_CODE[i]})$([ "$CODE" = 124 ] || [ "$CODE" = 137 ] && echo ', ended at its deadline')"
    case $out in *"${C_OUT[i]}"*) ok=0 ;; *) ok=1 ;; esac
    check $ok "$label: stdout holds $(printf '%q' "${C_OUT[i]}")"
    case $err in *"${C_ERR[i]}"*) ok=0 ;; *) ok=1 ;; esac
    check $ok "$label: stderr holds $(printf '%q' "${C_ERR[i]}")"
    missing=()
    for n in ${C_START[i]}; do [ -s "$R/fake/$n.calls" ] || missing+=("$n"); done
    started=$(cd -- "$R/fake" && for f in *.calls; do [ -e "$f" ] && printf '%s ' "${f%.calls}"; done)
    [ "${#missing[@]}" = 0 ]
    check $? "$label: started ${C_START[i]:-(nothing required)}${missing:+; not started: ${missing[*]}} (recorded: ${started:-none})"
    problems=$(calls_problems "$R")
    [ -z "$problems" ]
    check $? "$label: no interpreter started or asked for, mise asked \`which\` only for the pinned restic, no hand-off variable reached a child${problems:+: ${problems//$'\n'/; }}"
    case $out$err in *'this call could not be recorded'*) check 1 "$label: every stand-in call was recorded" ;; esac
    if [ "$pass" = lg ]; then
      case $err in *'hand a command over'* | *'this is a bug in ws'*) ok=1 ;; *) ok=0 ;; esac
      check $ok "$label: not refused for the inherited WS_SELF, WS_NATIVE, WS_DISPATCH_DEPTH=8"
    fi
    case ${C_NAME[i]} in
    pick)
      seen=''
      [ -f "$R/harness/tty-seen" ] && IFS= read -r seen <"$R/harness/tty-seen"
      if [ "$seen" = 'a terminal' ]; then
        check 0 "$label: ws's input and output were a terminal (util-linux script's; its input a FIFO nothing wrote to)"
      else
        notverified "$label: util-linux script gave no terminal (${seen:-nothing said}): a person picking is not shown on this host"
      fi
      ;;
    opencd)
      hb=$(text "$R/out/ws-out" "$R")
      case $hb in *$'cd\t<ROOT>/home/projects/alpha'*) ok=0 ;; *) ok=1 ;; esac
      check $ok "$label: the hand-back (WS_OUT) is a cd to the project: $(printf '%q' "$hb")"
      ;;
    activ8)
      t=$(/usr/bin/find "$R/home/.local/bin/ws" -maxdepth 0 -printf '%y %l' 2>/dev/null)
      [ "$t" = "l $WS" ]
      check $? "$label: the scratch pointer $R/home/.local/bin/ws is a link to the binary ($t)"
      ;;
    esac
    after "$label" "$R"
  done
done

# --- 7. the legacy bridge (a shell from before stage 9.1) ------------------------------------------
note "the legacy-bridge part uses Python deliberately: $PY, the interpreter a shell from before stage 9.1 runs ws.py with, started by its absolute path from outside the world's PATH. It is the legacy shell's interpreter, not the binary's: the binary runs every command itself (the matrix above, with no interpreter on its PATH)."
pyver=''
if new_world br-pyver bridge tw; then
  /usr/bin/mkdir -p -- "$OUT/cases/br-pyver"
  # (the interpreter's own version, asked of it directly, in the world)
  (cd -- "$R/home/.config/mise" && exec /usr/bin/env -i PATH="$R/bin" HOME="$R/home" /usr/bin/timeout -k 5 30 "$PY" -I -S -c 'import sys; print("%d.%d.%d" % sys.version_info[:3])') </dev/null >"$OUT/cases/br-pyver/python-version" 2>&1
  IFS= read -r pyver <"$OUT/cases/br-pyver/python-version"
  after br-pyver "$R"
fi
log "bridge interpreter: $PY ($pyver)"
case $pyver in 3.1[1-9].* | 3.[2-9][0-9].*) bridge_ok=1 ;; *) bridge_ok=0 ;; esac
[ "$bridge_ok" = 1 ]
check $? "the bridge's interpreter is Python 3.11 or newer ($PY: ${pyver:-not known})"

BR_CMDS=('--help' 'help' 'actions' 'complete re' 'complete open a' '--version' 'status --json' 'open --names' 'resume --list' 'open --cd -- alpha')
if [ "$bridge_ok" = 1 ] && new_world br-py bridge tw && RP=$R && new_world br-ws bridge tw && RD=$R; then
  k=0
  for c in "${BR_CMDS[@]}"; do
    k=$((k + 1))
    read -r -a words <<<"$c"
    XENV=(WS_OUT="$RP/out/ws-out-$k")
    run "br-py/$k" "$RP" tw bridge "${words[@]}"
    cp_=$CODE
    # (the variables the bridge's run gets, so that the two differ only in how ws is started)
    XENV=(WS_OUT="$RD/out/ws-out-$k" WS_SHELL=bash PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1)
    run "br-ws/$k" "$RD" tw ws "${words[@]}"
    cd_=$CODE
    for s in stdout stderr; do
      a=$(text "$OUT/cases/br-py/$k/$s" "$RP"; printf x)
      b=$(text "$OUT/cases/br-ws/$k/$s" "$RD"; printf x)
      [ "$a" = "$b" ]
      check $? "bridge: ws.py $c: $s the same as the binary's ($(( ${#b} - 1 )) bytes)"
    done
    [ "$cp_" = "$cd_" ] && [ "$cp_" = 0 ]
    check $? "bridge: ws.py $c: exit $cp_, the binary's $cd_ (documented: 0)"
    a=$(text "$RP/out/ws-out-$k" "$RP"; printf x)
    b=$(text "$RD/out/ws-out-$k" "$RD"; printf x)
    [ "$a" = "$b" ]
    check $? "bridge: ws.py $c: the hand-back (WS_OUT, WS_SHELL=bash) the same: $(printf '%q' "${b%x}")"
  done
  b=$(text "$RD/out/ws-out-$k" "$RD")
  case $b in *$'cd\t<ROOT>/home/projects/alpha'*) ok=0 ;; *) ok=1 ;; esac
  check $ok "bridge: ws.py open --cd -- alpha handed back a cd to the project"
  declare -A SEEN=()
  for f in "$RD"/fake/*.calls "$RP"/fake/*.calls; do
    n=${f##*/}
    [ -e "$f" ] || continue
    [ -z "${SEEN[$n]+x}" ] || continue
    SEEN[$n]=1
    a=$(text "$RP/fake/$n" "$RP"; printf x)
    b=$(text "$RD/fake/$n" "$RD"; printf x)
    [ "$a" = "$b" ]
    check $? "bridge: what ${n%.calls} was asked is the same through the bridge as from the binary"
  done
  for R in "$RP" "$RD"; do
    problems=$(calls_problems "$R")
    [ -z "$problems" ]
    check $? "bridge (${R##*/}): no interpreter started by name or asked for, no hand-off variable reached a child${problems:+: ${problems//$'\n'/; }}"
  done
  after br-py "$RP"
  after br-ws "$RD"
fi

# The bridge's refusals: none starts the binary (mise, which `status --json` asks, is never called).
refusal() { # LABEL SETUP MODE CODE MESSAGE(exact, <ROOT> for the world; empty: see PATTERN) PATTERN XENV...
  local label=$1 setup=$2 mode=$3 code=$4 msg=$5 pattern=$6 e o
  shift 6
  new_world "$label" "$setup" tw || return
  XENV=("$@")
  run "$label" "$R" tw "$mode" status --json
  e=$(text "$OUT/cases/$label/stderr" "$R"; printf x) e=${e%x}
  o=$(text "$OUT/cases/$label/stdout" "$R"; printf x) o=${o%x}
  [ "$CODE" = "$code" ]
  check $? "bridge refusal ($label): exit $CODE (documented: $code)"
  if [ -n "$msg" ]; then
    [ "$e" = "$msg" ]
    check $? "bridge refusal ($label): the message, exactly: $(printf '%q' "$e")"
  else
    [[ $e =~ $pattern ]]
    check $? "bridge refusal ($label): the message: $(printf '%q' "$e")"
  fi
  [ -z "$o" ] && [ ! -e "$R/fake/mise.calls" ]
  check $? "bridge refusal ($label): nothing on stdout, and the binary was not started (mise never asked)"
  after "$label" "$R"
}
if [ "$bridge_ok" = 1 ]; then
  refusal br-old bridge bridge 127 "ws: ws status is the ws program's now, and the one that started this ($WS) is too old to have it: mise -C ~ run update brings it up to date"$'\n' '' WS_SELF="$WS" WS_NATIVE=edit,diff
  refusal br-depth bridge bridge 70 $'ws: refusing to hand a command over again (8 hand-offs already): this is a bug in ws\n' '' WS_DISPATCH_DEPTH=8
  refusal br-nopt bridge-nopointer bridge 127 $'ws: ws status is the ws program\'s now, and <ROOT>/home/.local/bin/ws is missing: mise -C ~ run update puts it back\n' ''
  # The binary that started it listing the route: it goes back to that binary (WS_SELF), which runs it.
  if new_world br-self bridge tw; then
    XENV=(WS_SELF="$WS" WS_NATIVE=status)
    run br-self "$R" tw bridge status --json
    o=$(text "$OUT/cases/br-self/stdout" "$R")
    [ "$CODE" = 0 ] && [ "$o" = '{"files": [{"target": "~/.zshrc"}, {"target": "~/.zshenv"}, {"target": "~/.gitconfig"}]}' ]
    check $? "bridge: started with WS_SELF naming the binary and listing the route, ws.py hands it back to that binary: exit $CODE, mise's answer printed"
    problems=$(calls_problems "$R")
    [ -s "$R/fake/mise.calls" ] && [ -z "$problems" ]
    check $? "bridge (br-self): the binary asked mise once, and neither WS_SELF, WS_NATIVE nor WS_DISPATCH_DEPTH reached it${problems:+: ${problems//$'\n'/; }}"
    after br-self "$R"
  fi
fi
if [ -n "$OLDPY" ]; then
  refusal br-oldpy bridge oldbridge 2 '' "^ws: needs Python 3\\.11 or newer \\(mise's python, tools\\.python in config\\.toml\\); this is [0-9][0-9.]*[^ ]*\\. Run mise install python first\\."$'\n''$'
  note "the old interpreter's refusal was asked of $OLDPY"
else
  notverified "no OLD_PYTHON was given: the bridge's refusal of an interpreter older than 3.11 was not run"
fi

# --- 8. external tasks that need Python (read only) ----------------------------------------------
TASKS=$W/tree
[ "$TREE_OK" = 1 ] || TASKS=$SRC
{
  printf '== tasks/health\n'
  /usr/bin/grep -n -E 'wpy|python3|tool-env' "$TASKS/tasks/health"
  printf '== tasks/tool-env\n'
  /usr/bin/grep -n -E 'python3|tool-env' "$TASKS/tasks/tool-env"
  printf '== tasks/update\n'
  /usr/bin/grep -n -E 'mise bootstrap' "$TASKS/tasks/update"
  printf '== config.linux.toml\n'
  /usr/bin/grep -n -E '^"post-tools"' "$TASKS/config.linux.toml"
} >"$OUT/external-tasks.txt" 2>&1
/usr/bin/grep -q -E 'wpy' "$TASKS/tasks/health" && /usr/bin/grep -q -E 'python3 .*tool-env\.py' "$TASKS/tasks/health"
check $? "external: tasks/health runs wpy and python3 scripts/tool-env.py itself (read from ${TASKS#"$W"/})"
/usr/bin/grep -q -E 'python3 .*tool-env\.py' "$TASKS/tasks/tool-env"
check $? "external: tasks/tool-env runs python3 scripts/tool-env.py"
/usr/bin/grep -q -E '^mise bootstrap' "$TASKS/tasks/update" && /usr/bin/grep -q -E '^"post-tools" = .*tool-env' "$TASKS/config.linux.toml"
check $? "external: tasks/update runs mise bootstrap, whose post-tools hook runs tool-env"
for c in health update; do
  f=$OUT/cases/np-$c/mise.calls
  others=$(cd -- "$OUT/cases/np-$c" && for g in *.calls; do [ "$g" = mise.calls ] || [ ! -e "$g" ] || printf '%s ' "${g%.calls}"; done)
  if [ -f "$f" ] && /usr/bin/grep -q -F -- $'\t-C\t'"$W/np-$c/home"$'\trun\t'"$c" "$f" && [ -z "$others" ]; then ok=0; else ok=1; fi
  check $ok "external: ws $c reaches the $c task only as \`mise -C <home> run $c\` (here the stand-in), and starts nothing else${others:+ (also: $others)}"
done
note "the binary's claim (no Python at run time) excludes these: they are mise tasks a person runs through ws (ws health, ws update), with dependencies of their own (the phase 2 plan's note); here they were stand-ins and never ran"

# --- 9. afterwards: the exported tree untouched, nothing still running ---------------------------
if [ "$TREE_OK" = 1 ]; then
  tree_listing "$W/tree" | /usr/bin/sort >"$OUT/tmp/tree-now"
  /usr/bin/sort -- "$OUT/tmp/tree-made" >"$OUT/tmp/tree-then"
  [ "$(sha_of "$OUT/tmp/tree-now")" = "$(sha_of "$OUT/tmp/tree-then")" ]
  check $? "the exported tree is as extracted (check-repo read it and wrote nothing)"
fi
left=$(/usr/bin/find /proc -mindepth 2 -maxdepth 2 \( -name cwd -o -name exe \) -lname "$W/*" -printf '%h\n' 2>/dev/null | /usr/bin/sort -u | /usr/bin/tr '\n' ' ')
[ -z "$left" ]
check $? "no process is left with its working directory or program in the scratch world${left:+ (left: $left)}"

# --- 10. cleanup, then production after ---------------------------------------------------------
cleanup
# The procedure's own shell errors (an unbound variable, a failed expansion) abort the compound
# command they are in without stopping the script: one in the log means a step may not have run.
errs=$(/usr/bin/grep -c -F -- "$0: line " "$LOG")
[ "$errs" = 0 ]
check $? "the procedure ran without a shell error of its own ($errs in the log)"
production after
PROD_AFTER=$?
if [ "$PROD_BEFORE" = 0 ] && [ "$PROD_AFTER" = 0 ]; then
  [ "$(sha_of "$OUT/prod-before.txt")" = "$(sha_of "$OUT/prod-after.txt")" ]
  ok=$?
  check $ok "production unchanged: $PROD_STATE, $PROD_CFG and the pointer, before and after (names, kinds, modes, sizes, contents; links never followed)"
  if [ "$ok" = 0 ]; then SUMMARY+=("production: unchanged (state, configuration, pointer)"); else SUMMARY+=("production: CHANGED (compare prod-before.txt and prod-after.txt)"); fi
else
  notverified "production unchanged: a fingerprint could not be collected whole, so nothing is said"
  SUMMARY+=("production: NOT VERIFIED (a fingerprint was not collected whole)")
fi
SUMMARY+=("matrix: ${#C_NAME[@]} cases x 3 passes (np, tw, lg); bridge and external tasks: see results.txt")
log "finished $(/usr/bin/date -u '+%Y-%m-%dT%H:%M:%SZ')"
finish 0
````

### B. `accept-windows.ps1` (Windows; SHA-256 `2e3459e5ae262744a10a550c2d6138d725c3fcb533d557461d57b45738d981a0`)

This is the script of the second Windows run. The first Windows run used a script that differed
only in one comparison (SHA-256 `58d5268dc1e75c6cf82bee5cfc243ca39ca5d2d348c2a45c5b54bc13a40a4bbf`): its check of the external-task calls looked for the
home directory with single backslashes, while the stand-in records each backslash doubled (see
its source), so that check failed on Windows alone although the calls were the expected ones.
The difference:

````diff
--- accept-windows.ps1 (first Windows run)
+++ accept-windows.ps1 (second Windows run)
@@ -993,3 +993,6 @@
         $calls = if (Test-Path -LiteralPath "$dir\mise.calls") { [IO.File]::ReadAllText("$dir\mise.calls") } else { '' }
-        Add-Check ($calls.Contains("`t-C`t$W\np-$($pair[0])\home`trun`t$($pair[1])") -and $others.Count -eq 0) "external: ws $($pair[0]) reaches the $($pair[1]) task only as ``mise -C <home> run $($pair[1])`` (here the stand-in), and starts nothing else$(if ($others.Count) { " (also: $($others -join ' '))" })"
+        # The stand-in records each argument escaped (a backslash as two: see its source), so the
+        # expected home is escaped the same way before it is looked for.
+        $home_ = ("$W\np-$($pair[0])\home").Replace('\', '\\')
+        Add-Check ($calls.Contains("`t-C`t$home_`trun`t$($pair[1])") -and $others.Count -eq 0) "external: ws $($pair[0]) reaches the $($pair[1]) task only as ``mise -C <home> run $($pair[1])`` (here the stand-in), and starts nothing else$(if ($others.Count) { " (also: $($others -join ' '))" })"
     }
````

````powershell
#Requires -Version 7.0
<#
accept-windows.ps1: the stage 2.7 (ws 0.2.0) host acceptance on Windows (PowerShell 7; Windows
PowerShell 5.1 only builds the stand-in). Run from a new pwsh started from a directory of your own
(not a system directory, not the checkout):

  pwsh -NoProfile -NonInteractive -File accept-windows.ps1 `
    -Pointer "$env:LOCALAPPDATA\workstation\bin\ws.exe" `
    -Sha256 2bb935773e151857ae0d5fb8f521c4e49af728db593e375e1952db4b78a11d74 `
    -Checkout "$env:USERPROFILE\.config\mise" `
    -Python <the absolute path of an interpreter 3.11 or newer> `
    -OutDir <a new directory> [-OldPython <an absolute path of an interpreter older than 3.11>]

  -Pointer    the deployed ws.exe (activation's copy): identified by its SHA-256, never changed
  -Sha256     the released Windows binary's SHA-256
  -Checkout   the live checkout, READ ONLY: its scripts\ws (the catalogue and the bridge) is copied
              into the scratch world and `git archive HEAD` of it is extracted there for
              `ws check-repo`; nothing in it is written or run
  -Python     the interpreter a shell from before stage 9.1 runs ws.py with (the legacy-bridge part
              only; never looked up through mise or PATH; never a shim)
  -OutDir     a new directory (its parent must exist): everything is written there
  -OldPython  optional: an interpreter older than 3.11, for the bridge's version refusal

The same procedure as accept-linux.sh (read its header), with what Windows changes: the scratch
world is under $env:TEMP; every program it starts gets an environment built from an allow-list
(the system's own SystemRoot, windir, SystemDrive, OS, PROCESSOR_ARCHITECTURE, NUMBER_OF_PROCESSORS,
PATHEXT, USERNAME, USERDOMAIN, COMPUTERNAME, and the world's values: USERPROFILE, HOME, LOCALAPPDATA,
APPDATA, TEMP, TMP, WS_STATE_DIR, WS_CONFIG_DIR, ...; every other variable of this session removed,
through Start-Process -Environment); PATH is the world's bin alone (the matrix needs nothing of
System32 on it, as the Rust test's Windows worlds have none); the stand-ins are one fixed C# program
built by Windows PowerShell 5.1's Add-Type (its two paths reach it as variables, PSModulePath reset
to the Machine value), copied under each name as .exe; the terminal case runs ws in a pseudoconsole
(ConPTY) the same program makes, which has no window and no terminal application, and whose input
is a pipe nothing writes to; ws debug says "rr requires Linux"; and Windows looks for a program
named without a path in the starting program's directory, System32, System and the Windows
directory before PATH: that is checked for every stand-in name (a refusal) and reported for the
interpreter names (a limitation this procedure reports and does not change). Every process is
started with Start-Process -PassThru and waited for through its handle with a bound; one still
running at its bound is ended through that handle. Nothing is ended by name, pattern or number.
Only a short summary is printed; everything else is in -OutDir.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Pointer,
    [Parameter(Mandatory)] [string] $Sha256,
    [Parameter(Mandatory)] [string] $Checkout,
    [Parameter(Mandatory)] [string] $Python,
    [Parameter(Mandatory)] [string] $OutDir,
    [string] $OldPython = ''
)
Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

$ExpectedVersion = 'ws 0.2.0 (d9348ab14453)'
$ExpectedPin = '0.2.0'
$DeadlineSeconds = 60
$Listed = 'edit,diff,status,record,update,baseline,apply,reconcile,complete,help,actions,health,open,runs,bench,backup,debug,services,resume,palette,_preview,usage'
$Standins = @('mise', 'git', 'zoxide', 'fzf', 'hc', 'herdr-core', 'zellij', 'pueue', 'restic', 'process-compose', 'rr', 'job', 'less', 'glow', 'bat', 'hx', 'nvim', 'vim', 'vi', 'ws-test-editor')
$Tripwires = @('python3', 'python', 'wpy', 'py')
$KeepSystem = @('SystemRoot', 'windir', 'SystemDrive', 'OS', 'PROCESSOR_ARCHITECTURE', 'NUMBER_OF_PROCESSORS', 'PATHEXT', 'USERNAME', 'USERDOMAIN', 'COMPUTERNAME')
$Utf8 = [Text.UTF8Encoding]::new($false)

function Stop-Early([string]$why) { Write-Output "STOP: $why"; exit 2 }

# --- arguments ---------------------------------------------------------------------------------
if (-not $IsWindows) { Stop-Early 'this is the Windows procedure (accept-linux.sh is the Linux one)' }
if ($PSVersionTable.PSVersion -lt [version]'7.4') { Stop-Early 'this needs PowerShell 7.4 or later (Start-Process -Environment)' }
if ($Sha256 -cnotmatch '^[0-9a-f]{64}$') { Stop-Early '-Sha256 must be 64 lowercase hexadecimal digits' }
foreach ($p in @($Pointer, $Checkout, $Python, $OutDir) + @($OldPython | Where-Object { $_ })) {
    if (-not [IO.Path]::IsPathFullyQualified($p)) { Stop-Early "not an absolute path: $p" }
}
foreach ($f in 'actions.toml', 'ws.py', 'wslib\cli.py', 'wslib\core.py') {
    if (-not (Test-Path -LiteralPath (Join-Path $Checkout "scripts\ws\$f") -PathType Leaf)) { Stop-Early "-Checkout has no scripts\ws\$f" }
}
function Test-Interpreter([string]$path) {   # a program itself (PE), never mise, a shim or a script
    if ($path -match '\\shims\\' -or (Split-Path -Leaf $path) -match '^mise') { return $false }
    $i = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if (-not $i -or $i.PSIsContainer -or ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $false }
    $s = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
    try { $b = [byte[]]::new(2); $null = $s.Read($b, 0, 2) } finally { $s.Dispose() }
    return ($b[0] -eq 0x4d -and $b[1] -eq 0x5a)
}
if (-not (Test-Interpreter $Python)) { Stop-Early "-Python must be an interpreter itself (a program, not mise, a shim or a script): $Python" }
if ($OldPython -and -not (Test-Interpreter $OldPython)) { Stop-Early "-OldPython must be an interpreter itself: $OldPython" }
$ProdState = if ($env:WS_STATE_DIR) { [IO.Path]::GetFullPath($env:WS_STATE_DIR) } else { Join-Path $env:LOCALAPPDATA 'workstation' }
$ProdCfg = if ($env:WS_CONFIG_DIR) { [IO.Path]::GetFullPath($env:WS_CONFIG_DIR) } else { Join-Path $env:USERPROFILE '.config\workstation' }
$OutDir = [IO.Path]::GetFullPath($OutDir).TrimEnd('\')
foreach ($inside in $Checkout, $ProdState, $ProdCfg) {
    $r = [IO.Path]::GetFullPath($inside).TrimEnd('\') + '\'
    if (($OutDir + '\').StartsWith($r, [StringComparison]::OrdinalIgnoreCase)) { Stop-Early "-OutDir must not be inside $inside" }
}
if (Test-Path -LiteralPath $OutDir) { Stop-Early "-OutDir must not exist yet: $OutDir" }
if (-not (Test-Path -LiteralPath (Split-Path -Parent $OutDir) -PathType Container)) { Stop-Early "-OutDir's parent must exist: $OutDir" }
try { $null = New-Item -ItemType Directory -Path $OutDir; $null = New-Item -ItemType Directory -Path "$OutDir\tmp", "$OutDir\cases" }
catch { Stop-Early "could not make $OutDir ($_)" }
$LogFile = "$OutDir\log.txt"; $ResFile = "$OutDir\results.txt"
[IO.File]::WriteAllText($ResFile, '', $Utf8)

$script:NPass = 0; $script:NFail = 0; $script:NNv = 0
$script:W = $null; $script:WS = $null; $script:WsId = $null; $script:WId = $null; $script:StandinSha = $null
$script:TreeOk = $false; $script:VersionOk = $false; $script:Summary = [Collections.Generic.List[string]]::new()
$script:SummaryBin = 'binary not identified'
$script:Made = [Collections.Generic.List[string]]::new()      # kind`tid`tcontent`tpath, made by this procedure
$script:ByCase = [Collections.Generic.List[string]]::new()    # the same, made by a case's run
$script:Built = @{}                                            # a world's listing when it was built, by label
# (PowerShell's names are case-insensitive: $W is $w, $Made is $made. No local name repeats a
# script-wide one.)

function Write-Log([string]$s) { [IO.File]::AppendAllText($LogFile, $s + "`n", $Utf8) }
function Write-Both([string]$s) { Write-Log $s; [IO.File]::AppendAllText($ResFile, $s + "`n", $Utf8) }
function Add-Check([bool]$ok, [string]$what) {
    if ($ok) { $script:NPass++; Write-Both "PASS: $what" } else { $script:NFail++; Write-Both "FAIL: $what" }
}
function Show([string]$s) { $s.Replace("`r", '\r').Replace("`n", '\n').Replace("`t", '\t') }   # one line, whatever it holds
function Add-NotVerified([string]$what) { $script:NNv++; Write-Both "NOT VERIFIED: $what" }
function Add-Note([string]$what) { Write-Both "NOTE: $what" }
function Complete-Run([int]$code) {
    $verdict = if ($NFail -gt 0) { 'FAIL' } elseif ($NNv -gt 0 -or $NPass -eq 0) { 'INCOMPLETE' } else { 'PASS' }
    Write-Both "VERDICT: $verdict ($NPass passed, $NFail failed, $NNv not verified)"
    Write-Output "s27 accept-windows: $SummaryBin"
    foreach ($l in $Summary) { Write-Output $l }
    Write-Output "verdict: $verdict ($NPass passed, $NFail failed, $NNv not verified)"
    Write-Output "output: $OutDir"
    exit $code
}

# --- listings -------------------------------------------------------------------------------------
function Get-Sha([string]$path) {   # the SHA-256 of a plain file's bytes (an empty one is never opened)
    if ((Get-Item -LiteralPath $path -Force).Length -eq 0) { return 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855' }
    $s = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite, Delete')
    try { $h = [Security.Cryptography.SHA256]::Create(); try { ([BitConverter]::ToString($h.ComputeHash($s))).Replace('-', '').ToLowerInvariant() } finally { $h.Dispose() } }
    finally { $s.Dispose() }
}
# Every entry at and under $root, never following a reparse point (a link, a junction, a placeholder:
# recorded as 'l' with its target, never entered or read). Each: Kind, Id (creation time, and a
# file's size), Content (a file's SHA-256, a link's target, else -), Path. Throws when anything
# cannot be listed or read.
function Get-Entries([string]$root) {
    $out = [Collections.Generic.List[object]]::new()
    $todo = [Collections.Generic.Stack[IO.FileSystemInfo]]::new()
    $first = Get-Item -LiteralPath $root -Force
    $todo.Push($first)
    while ($todo.Count -gt 0) {
        $i = $todo.Pop()
        $attr = $i.Attributes
        if ($attr -band [IO.FileAttributes]::ReparsePoint) {
            $t = $i.LinkTarget; if (-not $t) { $t = '(a reparse point that is not a link)' }
            $out.Add([pscustomobject]@{ Kind = 'l'; Id = "$($i.CreationTimeUtc.Ticks)"; Content = $t; Path = $i.FullName })
        } elseif ($attr -band [IO.FileAttributes]::Directory) {
            $out.Add([pscustomobject]@{ Kind = 'd'; Id = "$($i.CreationTimeUtc.Ticks)"; Content = '-'; Path = $i.FullName })
            foreach ($c in ([IO.DirectoryInfo]$i).EnumerateFileSystemInfos()) { $todo.Push($c) }
        } else {
            $out.Add([pscustomobject]@{ Kind = 'f'; Id = "$($i.CreationTimeUtc.Ticks):$($i.Length)"; Content = (Get-Sha $i.FullName); Path = $i.FullName })
        }
    }
    return $out
}
function Format-Entry($e) { "$($e.Kind)`t$($e.Id)`t$($e.Content)`t$($e.Path)" }
function Get-Fingerprint([string]$dir) {   # names, kinds, sizes, contents (links recorded, never followed); "absent" when nothing is there
    if (-not (Test-Path -LiteralPath $dir)) { return "absent: $dir" }
    $lines = foreach ($e in (Get-Entries $dir)) {
        $rel = if ($e.Path.Length -gt $dir.Length) { $e.Path.Substring($dir.Length).TrimStart('\') } else { '.' }
        $size = if ($e.Kind -eq 'f') { $e.Id.Split(':')[1] } else { '-' }
        "$($e.Kind) $size $($e.Content) $rel"
    }
    return (@($lines) | Sort-Object -CaseSensitive) -join "`n"
}
function Get-PointerPrint {
    $i = Get-Item -LiteralPath $Pointer -Force -ErrorAction SilentlyContinue
    if (-not $i) { return "pointer ${Pointer}: absent" }
    $kind = if ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) { "reparse point -> $($i.LinkTarget)" } elseif ($i.PSIsContainer) { 'directory' } else { "file $($i.Length) $(Get-Sha $Pointer)" }
    return "pointer ${Pointer}: $kind"
}
function Save-Production([string]$when) {   # true when all three were collected
    $ok = $true
    $text = foreach ($pair in @(@('state', $ProdState), @('configuration', $ProdCfg))) {
        "== $($pair[0]) $($pair[1])"
        try { Get-Fingerprint $pair[1] } catch { $ok = $false; "NOT COLLECTED: $_" }
    }
    $text = @($text) + @('== pointer')
    try { $text += Get-PointerPrint } catch { $ok = $false; $text += "NOT COLLECTED: $_" }
    [IO.File]::WriteAllText("$OutDir\prod-$when.txt", (($text -join "`n") + "`n"), $Utf8)
    return $ok
}
function Add-Made([string]$root, [string]$label) {   # record what is at and under $root as made by this procedure; returns its lines
    $lines = @(foreach ($e in (Get-Entries $root)) { Format-Entry $e })
    foreach ($l in $lines) { $script:Made.Add($l) }
    [IO.File]::AppendAllText("$OutDir\made.tsv", (@($lines | ForEach-Object { "$label`t$_" }) -join "`n") + "`n", $Utf8)
    return $lines
}

# --- the stand-in, one fixed C# program (C# 5: Windows PowerShell 5.1's Add-Type compiles it) ------
$StandinSource = @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

// The stage 2.7 acceptance's stand-in (Windows): one fixed program, copied under the name of each
// program a case may start (bin\<name>.exe), of each interpreter tripwire (bin\python.exe and the
// others, traps\python-trap.exe) and of the terminal case's runner (harness\conpty-run.exe). It
// finds its world from where it is (<world>\<dir>\<name>.exe) and records each call in
// <world>\fake\<name>.calls as one line written under an exclusive open (tried again for up to
// 5 s), so that calls at the same moment never mix: the number of arguments; the presence, never
// the value, of WS_SELF, WS_NATIVE and WS_DISPATCH_DEPTH; the working directory; the arguments,
// each escaped (\\ \t \n \r); all tab-separated. Then it answers from <world>\fake\<name>.*:
// .pick (a picker: the line for this call names the row to choose; !cancel is 130), .rules (lines
// TEXT|FILE|EXIT: the first TEXT found in the space-joined arguments prints FILE and exits EXIT),
// .exec-env (as `mise exec`: the program after the first -- is run with what follows it),
// .stdout (printed), .exit (the status; 0 when absent). It starts nothing but, for .exec-env,
// that program. Under the name conpty-run it is the terminal case's runner instead (ConPty.Run).
public static class Standin {
  static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);

  public static int Main(string[] args) {
    try { return Run(args); } catch (Exception e) { Console.Error.WriteLine("stand-in: " + e.Message); return 70; }
  }

  static string Esc(string s) {
    return s.Replace("\\", "\\\\").Replace("\t", "\\t").Replace("\n", "\\n").Replace("\r", "\\r");
  }

  static string Presence(string name) {
    string v = Environment.GetEnvironmentVariable(name);
    if (v == null) return name + "=<unset>";
    if (v.Length == 0) return name + "=<empty>";
    return name + "=<set>";
  }

  // A command-line word as the C runtime reads it back (CommandLineToArgvW's rules).
  public static string Quote(string a) {
    if (a.Length > 0 && a.IndexOfAny(new char[] { ' ', '\t', '"' }) < 0) return a;
    StringBuilder q = new StringBuilder("\"");
    int slashes = 0;
    foreach (char c in a) {
      if (c == '\\') { slashes++; continue; }
      if (c == '"') { q.Append('\\', slashes * 2 + 1); q.Append('"'); slashes = 0; continue; }
      q.Append('\\', slashes); slashes = 0; q.Append(c);
    }
    q.Append('\\', slashes * 2); q.Append('"');
    return q.ToString();
  }

  // One line appended under an exclusive open; how many lines the file held before it.
  static int Record(string file, string line) {
    byte[] b = Utf8.GetBytes(line);
    for (int i = 0; ; i++) {
      try {
        using (FileStream s = new FileStream(file, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None)) {
          int lines = 0;
          byte[] buf = new byte[4096];
          int got;
          while ((got = s.Read(buf, 0, buf.Length)) > 0) {
            for (int k = 0; k < got; k++) { if (buf[k] == (byte)'\n') lines++; }
          }
          s.Seek(0, SeekOrigin.End);
          s.Write(b, 0, b.Length);
          return lines;
        }
      } catch (IOException) {
        if (i >= 500) throw;
        Thread.Sleep(10);
      }
    }
  }

  static void Out(byte[] bytes) {
    using (Stream o = Console.OpenStandardOutput()) { o.Write(bytes, 0, bytes.Length); o.Flush(); }
  }

  static int Run(string[] args) {
    string self = System.Reflection.Assembly.GetEntryAssembly().Location;
    string name = Path.GetFileNameWithoutExtension(self).ToLowerInvariant();
    string world = Path.GetDirectoryName(Path.GetDirectoryName(self));
    string fake = Path.Combine(world, "fake");
    if (name == "conpty-run") return ConPty.Run(world, args);
    StringBuilder line = new StringBuilder();
    line.Append(args.Length);
    foreach (string v in new string[] { "WS_SELF", "WS_NATIVE", "WS_DISPATCH_DEPTH" }) line.Append('\t').Append(Presence(v));
    line.Append("\tcwd=").Append(Esc(Environment.CurrentDirectory));
    foreach (string a in args) line.Append('\t').Append(Esc(a));
    line.Append('\n');
    int nth;
    try { nth = Record(Path.Combine(fake, name + ".calls"), line.ToString()); }
    catch (Exception e) { Console.Error.WriteLine(name + " (stand-in): this call could not be recorded: " + e.Message); return 70; }

    string pickFile = Path.Combine(fake, name + ".pick");
    if (File.Exists(pickFile)) {
      string[] picks = File.ReadAllLines(pickFile);
      string answer = nth < picks.Length ? picks[nth] : "!cancel";
      string input;
      using (StreamReader r = new StreamReader(Console.OpenStandardInput(), Utf8)) input = r.ReadToEnd();
      List<string> rows = new List<string>();
      StringBuilder offered = new StringBuilder("-- call " + (nth + 1) + "\n");
      foreach (string raw in input.Split('\n')) {
        string row = raw.TrimEnd('\r');
        if (row.Length == 0) continue;
        rows.Add(row);
        int tab = row.IndexOf('\t');
        offered.Append(tab >= 0 ? row.Substring(tab + 1) : "").Append('\n');
      }
      File.AppendAllText(Path.Combine(fake, name + ".offered"), offered.ToString(), Utf8);
      if (answer == "!cancel") return 130;
      if (answer == "!none") return 1;
      foreach (string row in rows) {
        int tab = row.IndexOf('\t');
        string shown = tab >= 0 ? row.Substring(tab + 1) : "";
        if (shown.Contains(answer)) { Out(Utf8.GetBytes(row + "\n")); return 0; }
      }
      return 1;
    }

    string rules = Path.Combine(fake, name + ".rules");
    if (File.Exists(rules)) {
      string asked = string.Join(" ", args);
      foreach (string rule in File.ReadAllLines(rules)) {
        string[] f = rule.Split('|');
        if (f.Length < 3 || f[0].Length == 0) continue;
        if (asked.Contains(f[0])) {
          string answerFile = Path.Combine(fake, f[1]);
          if (f[1].Length > 0 && File.Exists(answerFile)) Out(File.ReadAllBytes(answerFile));
          int code;
          return int.TryParse(f[2].Trim(), out code) ? code : 0;
        }
      }
    }

    if (File.Exists(Path.Combine(fake, name + ".exec-env"))) {
      int at = Array.IndexOf(args, "--");
      if (at >= 0 && at + 1 < args.Length) {
        ProcessStartInfo psi = new ProcessStartInfo(args[at + 1]);
        StringBuilder rest = new StringBuilder();
        for (int k = at + 2; k < args.Length; k++) { if (rest.Length > 0) rest.Append(' '); rest.Append(Quote(args[k])); }
        psi.Arguments = rest.ToString();
        psi.UseShellExecute = false;
        using (Process p = Process.Start(psi)) { p.WaitForExit(); return p.ExitCode; }
      }
    }

    string stdout = Path.Combine(fake, name + ".stdout");
    if (File.Exists(stdout)) Out(File.ReadAllBytes(stdout));
    string exit = Path.Combine(fake, name + ".exit");
    int status = 0;
    if (File.Exists(exit)) int.TryParse(File.ReadAllText(exit).Trim(), out status);
    return status;
  }
}

// conpty-run CWD PROGRAM: PROGRAM started in CWD, with no words, in a pseudoconsole of this
// runner's own (CreatePseudoConsole: no window, no terminal application), so that its input and
// output are a console. Its input is a pipe this runner never writes to: no key is typed. What it
// draws is copied to <world>\harness\conpty.out. The runner ends with PROGRAM's exit status; 98
// when no pseudoconsole could be made or PROGRAM not started there; 99 when PROGRAM was still
// running after 60 s and was ended through the handle it was started with.
public static class ConPty {
  [StructLayout(LayoutKind.Sequential)]
  public struct Coord { public short X; public short Y; }

  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct StartupInfo {
    public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
    public int dwX; public int dwY; public int dwXSize; public int dwYSize; public int dwXCountChars; public int dwYCountChars;
    public int dwFillAttribute; public int dwFlags; public short wShowWindow; public short cbReserved2; public IntPtr lpReserved2;
    public IntPtr hStdInput; public IntPtr hStdOutput; public IntPtr hStdError;
  }

  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct StartupInfoEx { public StartupInfo StartupInfo; public IntPtr lpAttributeList; }

  [StructLayout(LayoutKind.Sequential)]
  public struct ProcessInformation { public IntPtr hProcess; public IntPtr hThread; public int dwProcessId; public int dwThreadId; }

  [DllImport("kernel32.dll", SetLastError = true)]
  static extern int CreatePseudoConsole(Coord size, SafeFileHandle hInput, SafeFileHandle hOutput, uint dwFlags, out IntPtr phPC);
  [DllImport("kernel32.dll")]
  static extern void ClosePseudoConsole(IntPtr hPC);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool CreatePipe(out SafeFileHandle hReadPipe, out SafeFileHandle hWritePipe, IntPtr lpPipeAttributes, int nSize);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool InitializeProcThreadAttributeList(IntPtr lpAttributeList, int dwAttributeCount, int dwFlags, ref IntPtr lpSize);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool UpdateProcThreadAttribute(IntPtr lpAttributeList, uint dwFlags, IntPtr attribute, IntPtr lpValue, IntPtr cbSize, IntPtr lpPreviousValue, IntPtr lpReturnSize);
  [DllImport("kernel32.dll")]
  static extern void DeleteProcThreadAttributeList(IntPtr lpAttributeList);
  [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
  static extern bool CreateProcessW(string lpApplicationName, StringBuilder lpCommandLine, IntPtr lpProcessAttributes, IntPtr lpThreadAttributes, bool bInheritHandles, uint dwCreationFlags, IntPtr lpEnvironment, string lpCurrentDirectory, ref StartupInfoEx lpStartupInfo, out ProcessInformation lpProcessInformation);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern uint WaitForSingleObject(IntPtr hHandle, uint dwMilliseconds);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool GetExitCodeProcess(IntPtr hProcess, out uint lpExitCode);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool TerminateProcess(IntPtr hProcess, uint uExitCode);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool CloseHandle(IntPtr hObject);

  const uint ExtendedStartupInfoPresent = 0x00080000;
  const int StartfUseStdHandles = 0x00000100;

  static void Copy(Stream source, Stream sink) {
    byte[] b = new byte[4096];
    try {
      int n;
      while ((n = source.Read(b, 0, b.Length)) > 0) { sink.Write(b, 0, n); sink.Flush(); }
    } catch (Exception) { }
  }

  public static int Run(string world, string[] args) {
    if (args.Length != 2) { Console.Error.WriteLine("usage: conpty-run CWD PROGRAM"); return 2; }
    SafeFileHandle inRead, inWrite, outRead, outWrite;
    if (!CreatePipe(out inRead, out inWrite, IntPtr.Zero, 0)) { Console.Error.WriteLine("conpty-run: no pipe: " + Marshal.GetLastWin32Error()); return 98; }
    if (!CreatePipe(out outRead, out outWrite, IntPtr.Zero, 0)) { Console.Error.WriteLine("conpty-run: no pipe: " + Marshal.GetLastWin32Error()); return 98; }
    Coord size = new Coord();
    size.X = 120; size.Y = 40;
    IntPtr pc;
    int hr = CreatePseudoConsole(size, inRead, outWrite, 0, out pc);
    if (hr != 0) { Console.Error.WriteLine("conpty-run: CreatePseudoConsole failed: 0x" + hr.ToString("x8")); return 98; }
    // The pseudoconsole holds its own copies of these two ends.
    inRead.Dispose();
    outWrite.Dispose();
    FileStream sink = new FileStream(Path.Combine(Path.Combine(world, "harness"), "conpty.out"), FileMode.Create, FileAccess.Write, FileShare.Read);
    FileStream source = new FileStream(outRead, FileAccess.Read, 4096, false);
    Thread copier = new Thread(() => Copy(source, sink));
    copier.IsBackground = true;
    copier.Start();
    IntPtr listSize = IntPtr.Zero;
    InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref listSize);
    IntPtr list = Marshal.AllocHGlobal(listSize);
    bool initialised = false;
    int code = 98;
    try {
      if (!InitializeProcThreadAttributeList(list, 1, 0, ref listSize)) { Console.Error.WriteLine("conpty-run: no attribute list: " + Marshal.GetLastWin32Error()); return 98; }
      initialised = true;
      if (!UpdateProcThreadAttribute(list, 0, (IntPtr)0x00020016, pc, (IntPtr)IntPtr.Size, IntPtr.Zero, IntPtr.Zero)) {
        Console.Error.WriteLine("conpty-run: no pseudoconsole attribute: " + Marshal.GetLastWin32Error()); return 98;
      }
      StartupInfoEx si = new StartupInfoEx();
      si.StartupInfo.cb = Marshal.SizeOf(typeof(StartupInfoEx));
      // No handles given: the pseudoconsole's own are filled in (GetStdHandle's remarks), whatever
      // this runner's are (they are files).
      si.StartupInfo.dwFlags = StartfUseStdHandles;
      si.lpAttributeList = list;
      ProcessInformation pi;
      StringBuilder command = new StringBuilder(Standin.Quote(args[1]));
      if (!CreateProcessW(args[1], command, IntPtr.Zero, IntPtr.Zero, false, ExtendedStartupInfoPresent, IntPtr.Zero, args[0], ref si, out pi)) {
        Console.Error.WriteLine("conpty-run: " + args[1] + " was not started: " + Marshal.GetLastWin32Error()); return 98;
      }
      if (WaitForSingleObject(pi.hProcess, 60000) == 0) {
        uint exit;
        GetExitCodeProcess(pi.hProcess, out exit);
        code = unchecked((int)exit);
      } else {
        TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, 10000);
        code = 99;
      }
      CloseHandle(pi.hThread);
      CloseHandle(pi.hProcess);
    } finally {
      ClosePseudoConsole(pc);
      copier.Join(5000);
      inWrite.Dispose();
      sink.Close();
      if (initialised) DeleteProcThreadAttributeList(list);
      Marshal.FreeHGlobal(list);
    }
    return code;
  }
}
'@

# --- processes: started with Start-Process -PassThru, waited for through their handles -----------
function Join-Argv([string[]]$words) {   # one command line, each word as CommandLineToArgvW reads it back
    $parts = foreach ($a in $words) {
        if ($a.Length -gt 0 -and $a.IndexOfAny([char[]]@(' ', "`t", '"')) -lt 0) { $a; continue }
        $q = [Text.StringBuilder]::new('"'); $slashes = 0
        foreach ($c in $a.ToCharArray()) {
            if ($c -eq '\') { $slashes++; continue }
            if ($c -eq '"') { $null = $q.Append('\', $slashes * 2 + 1).Append('"'); $slashes = 0; continue }
            $null = $q.Append('\', $slashes).Append($c); $slashes = 0
        }
        $null = $q.Append('\', $slashes * 2).Append('"'); $q.ToString()
    }
    return (@($parts) -join ' ')
}
# Start $file with $words in $cwd, input the empty file, output in $dir (stdout, stderr), the
# environment exactly $envTable over nothing (every variable of this session removed unless the
# table sets it); wait at most $seconds through the handle, then end it through the same handle.
# Returns the exit status, or 'timeout'.
function Invoke-Bounded([string]$file, [string[]]$words, [string]$cwd, [hashtable]$envTable, [string]$dir, [int]$seconds = $DeadlineSeconds) {
    $environment = @{}
    foreach ($n in [Environment]::GetEnvironmentVariables().Keys) { $environment[[string]$n] = $null }
    foreach ($k in $envTable.Keys) { $environment[$k] = $envTable[$k] }
    $how = @{ FilePath = $file; WorkingDirectory = $cwd; NoNewWindow = $true; PassThru = $true; Environment = $environment
        RedirectStandardInput = "$W\lib\empty.txt"; RedirectStandardOutput = "$dir\stdout"; RedirectStandardError = "$dir\stderr" }
    if ($words.Count -gt 0) { $how.ArgumentList = (Join-Argv $words) }
    $p = Start-Process @how
    $null = $p.Handle   # held from here on: its status is read through it, and its number is not given to another meanwhile
    if (-not $p.WaitForExit($seconds * 1000)) {
        try { $p.Kill() } catch { Write-Log "could not end $file through its handle: $_" }
        $null = $p.WaitForExit(10000)
        return 'timeout'
    }
    $p.WaitForExit()
    return $p.ExitCode
}

# --- the case worlds --------------------------------------------------------------------------------
function Write-Text([string]$path, [string]$text) { [IO.File]::WriteAllText($path, $text, $Utf8) }
function New-World([string]$label, [string]$setup, [string]$pass) {
    $R = "$W\$label"
    $null = New-Item -ItemType Directory -Path $R
    foreach ($d in 'home\.config\mise\.git', 'home\.config\mise\scripts\ws', 'home\projects\alpha\.git', 'state', 'cfg', 'bin', 'fake', 'out', 'tmp', 'local', 'roaming', 'traps', 'harness') {
        $null = New-Item -ItemType Directory -Path "$R\$d" -Force
    }
    Write-Text "$R\home\.config\mise\README.md" "# checkout`n`n## ws`n`nthe commands`n"
    Write-Text "$R\home\.config\mise\.git\HEAD" "ref: refs/heads/main`n"
    Write-Text "$R\home\projects\alpha\.git\HEAD" "ref: refs/heads/main`n"
    Copy-Item -LiteralPath "$Checkout\scripts\ws\actions.toml" -Destination "$R\home\.config\mise\scripts\ws\actions.toml"
    foreach ($n in $Standins) { Copy-Item -LiteralPath "$W\lib\standin.exe" -Destination "$R\bin\$n.exe" }
    if ($pass -eq 'np') {
        Copy-Item -LiteralPath "$W\lib\standin.exe" -Destination "$R\traps\python-trap.exe"
        Write-Text "$R\fake\python-trap.exit" "97`n"
    } else {
        foreach ($n in $Tripwires) { Copy-Item -LiteralPath "$W\lib\standin.exe" -Destination "$R\bin\$n.exe"; Write-Text "$R\fake\$n.exit" "97`n" }
    }
    # mise: a question for an interpreter fails (and is recorded), the pinned restic is the world's,
    # `dot edit` exits 3, `dot diff` prints a diff, no tasks, a status with three targets.
    Write-Text "$R\fake\mise.rules" "which py||1`nwhich wpy||1`nwhich --tool restic restic|restic-path|0`ndot edit||3`ndot diff|diff.txt|0`ntasks ls|tasks.json|0`ndot status --json|status.json|0`n"
    Write-Text "$R\fake\diff.txt" "a diff from mise`n"
    Write-Text "$R\fake\tasks.json" "[]`n"
    Write-Text "$R\fake\status.json" "{`"files`": [{`"target`": `"~/.zshrc`"}, {`"target`": `"~/.zshenv`"}, {`"target`": `"~/.gitconfig`"}]}`n"
    Write-Text "$R\fake\restic-path" "$R\bin\restic.exe`n"
    $cwd = "$R\home\.config\mise"
    switch ($setup) {
        'base' {} 'workspaces' {}
        'no_dotfiles' { Write-Text "$R\fake\status.json" "{`"files`": [], `"edits`": [], `"history`": {}}`n" }
        { $_ -in 'in_project', 'debug' } { $cwd = "$R\home\projects\alpha" }
        'services' { $cwd = "$R\home\projects\alpha"; Write-Text "$R\fake\mise.exec-env" "`n" }
        'backup' { Write-Text "$R\cfg\backup.toml" "repository = '$R\repository'`n"; Write-Text "$R\fake\mise.exec-env" "`n" }
        'previews' { $null = New-Item -ItemType Directory -Path "$R\previews"; Write-Text "$R\previews\0.txt" "the first row`n" }
        'picks' { Write-Text "$R\fake\fzf.pick" "Dotfile status`n"; Copy-Item -LiteralPath "$W\lib\standin.exe" -Destination "$R\harness\conpty-run.exe" }
        'pinned' { Write-Text "$R\home\.config\mise\config.toml" "[tools]`n`"github:ArrushC/workstation`" = { version = `"$ExpectedPin`" }`n" }
        { $_ -in 'bridge', 'bridge-nopointer' } {
            $null = New-Item -ItemType Directory -Path "$R\home\.config\mise\scripts\ws\wslib"
            Copy-Item -LiteralPath "$Checkout\scripts\ws\ws.py" -Destination "$R\home\.config\mise\scripts\ws\ws.py"
            foreach ($f in (Get-ChildItem -LiteralPath "$Checkout\scripts\ws\wslib" -Filter '*.py' -File)) { Copy-Item -LiteralPath $f.FullName -Destination "$R\home\.config\mise\scripts\ws\wslib\$($f.Name)" }
            if ($setup -eq 'bridge') {   # the world's pointer: a copy, as activation makes one
                $null = New-Item -ItemType Directory -Path "$R\local\workstation\bin"
                Copy-Item -LiteralPath $WS -Destination "$R\local\workstation\bin\ws.exe"
                if ((Get-Sha "$R\local\workstation\bin\ws.exe") -ne $Sha256) { throw 'the copy of the binary is not the binary' }
            }
        }
        default { throw "no setup $setup" }
    }
    Write-Text "$R\harness\cwd" $cwd
    $script:Built[$label] = Add-Made $R $label
    return $R
}

function New-WorldEnv([string]$R, [string]$pass, [bool]$person) {
    $h = @{}
    foreach ($n in $KeepSystem) { $v = [Environment]::GetEnvironmentVariable($n); if ($v) { $h[$n] = $v } }
    $h.Path = "$R\bin"; $h.HOME = "$R\home"; $h.USERPROFILE = "$R\home"; $h.LOCALAPPDATA = "$R\local"; $h.APPDATA = "$R\roaming"
    $h.WS_REPO = "$R\home\.config\mise"; $h.WS_STATE_DIR = "$R\state"; $h.WS_CONFIG_DIR = "$R\cfg"; $h.WS_SHELL = 'zsh'
    $h.WS_OUT = "$R\out\ws-out"; $h.TEMP = "$R\tmp"; $h.TMP = "$R\tmp"; $h.EDITOR = 'ws-test-editor'; $h.VISUAL = 'ws-test-editor'
    if (-not $person) { $h.WS_NONINTERACTIVE = '1' }
    if ($pass -eq 'np') { $h.WS_PYTHON = "$R\traps\python-trap.exe" }
    if ($pass -eq 'lg') { $h.WS_SELF = "$R\legacy\ws.exe"; $h.WS_NATIVE = $Listed; $h.WS_DISPATCH_DEPTH = '8' }
    return $h
}

# Where Windows looks for a program named without a path before PATH: the starting program's
# directory, System32, System and the Windows directory.
function Get-BeforePath([string]$program) {
    @((Split-Path -Parent $program), [Environment]::SystemDirectory, "$env:SystemRoot\System", $env:SystemRoot) | Where-Object { $_ }
}

# The one yes or no before every start: problems, or nothing.
function Test-Guard([string]$R, [string]$pass, [string]$cwd, [hashtable]$h, [string]$program) {
    $bad = [Collections.Generic.List[string]]::new()
    if ((Get-Sha $WS) -ne $Sha256 -or (Get-Item -LiteralPath $WS -Force).CreationTimeUtc.Ticks -ne $WsId) { $bad.Add('the binary is not the identified one') }
    $wi = Get-Item -LiteralPath $W -Force
    if ("$($wi.CreationTimeUtc.Ticks):$([int]$wi.Attributes)" -ne $WId) { $bad.Add('the scratch root changed') }
    $want = @($Standins) + @(if ($pass -ne 'np') { $Tripwires }) | ForEach-Object { "$_.exe" } | Sort-Object
    $got = @(Get-ChildItem -LiteralPath "$R\bin" -Force | ForEach-Object Name | Sort-Object)
    if (($want -join '|') -ne ($got -join '|')) { $bad.Add("the world's bin is not exactly the stand-ins") }
    foreach ($f in (Get-ChildItem -LiteralPath "$R\bin" -Force)) {
        if ($f.PSIsContainer -or ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)) { $bad.Add("$($f.Name) is not a plain file"); continue }
        if ((Get-Sha $f.FullName) -ne $StandinSha) { $bad.Add("$($f.Name) is not the stand-in") }
        if ($pass -eq 'np' -and $f.BaseName.ToLowerInvariant() -in $Tripwires) { $bad.Add("an interpreter is on PATH: $($f.Name)") }
    }
    foreach ($k in @($h.Keys)) {
        $v = [string]$h[$k]
        if ($k -in 'Path', 'HOME', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'WS_REPO', 'WS_STATE_DIR', 'WS_CONFIG_DIR', 'WS_OUT', 'TEMP', 'TMP', 'WS_PYTHON') {
            if (-not $v.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase) -or $v.Contains('\..')) { $bad.Add("$k is outside the world") }
        } elseif ($k -eq 'WS_SELF') {
            if (-not ($v.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase) -or $v -eq $WS)) { $bad.Add('WS_SELF names something else') }
        } elseif ($k -notin @($KeepSystem) + @('WS_SHELL', 'EDITOR', 'VISUAL', 'WS_NONINTERACTIVE', 'WS_NATIVE', 'WS_DISPATCH_DEPTH', 'PYTHONDONTWRITEBYTECODE', 'PYTHONUTF8')) {
            $bad.Add("$k is not one of the world's variables")
        }
    }
    if ($h.Path -ne "$R\bin") { $bad.Add("PATH is not the world's bin alone") }
    if (-not $cwd.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase) -or -not (Test-Path -LiteralPath $cwd -PathType Container)) { $bad.Add('the working directory is not inside the world') }
    # A stand-in's name where Windows looks first would be the machine's program, not the world's.
    foreach ($d in (Get-BeforePath $program)) {
        if ($d.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase)) { continue }
        foreach ($n in $Standins) { foreach ($e in '.exe', '.com') { if (Test-Path -LiteralPath (Join-Path $d "$n$e") -PathType Leaf) { $bad.Add("$n would be $(Join-Path $d "$n$e")") } } }
    }
    return $bad
}

function Get-CaseText([string]$path, [string]$R) {   # text: line endings made LF, the world's path (as written three ways) made <ROOT>
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return '' }
    $t = [IO.File]::ReadAllText($path, $Utf8).Replace("`r`n", "`n")
    foreach ($s in @($R.Replace('\', '\\'), $R.Replace('\', '/'), $R)) { $t = $t.Replace($s, '<ROOT>') }
    return $t
}

function Test-PythonWord([string]$word) {   # a word naming an interpreter (no_python.rs names_a_python)
    $lower = $word.ToLowerInvariant(); $leaf = ($lower -split '[\\/]')[-1]
    $stem = if ($leaf.Contains('.')) { $leaf.Substring(0, $leaf.LastIndexOf('.')) } else { $leaf }
    return ($stem -in $Tripwires -or $lower -in $Tripwires -or $lower.StartsWith('python'))
}
function Get-CallsProblems([string]$R) {
    foreach ($f in @(Get-ChildItem -LiteralPath "$R\fake" -Filter '*.calls' -File -ErrorAction SilentlyContinue)) {
        $name = $f.BaseName
        if (Test-PythonWord $name) { "the $name tripwire was started"; continue }
        foreach ($line in [IO.File]::ReadAllLines($f.FullName)) {
            $fields = $line.Split("`t")
            if ($fields.Count -lt 5 -or $fields[0] -ne [string]($fields.Count - 5)) { "${name}: a record that is not whole: $line"; continue }
            if ($fields[1] -ne 'WS_SELF=<unset>') { "${name}: WS_SELF reached it ($($fields[1]))" }
            if ($fields[2] -ne 'WS_NATIVE=<unset>') { "${name}: WS_NATIVE reached it ($($fields[2]))" }
            if ($fields[3] -ne 'WS_DISPATCH_DEPTH=<unset>') { "${name}: WS_DISPATCH_DEPTH reached it ($($fields[3]))" }
            for ($k = 5; $k -lt $fields.Count; $k++) { if (Test-PythonWord $fields[$k]) { "$name was asked for an interpreter: $($line.Replace($R, '<ROOT>'))" } }
            if ($name -eq 'mise') {
                for ($k = 5; $k -lt $fields.Count; $k++) {
                    if ($fields[$k] -eq 'which') {
                        $next = if ($k + 1 -lt $fields.Count) { $fields[($k + 1)..([Math]::Min($k + 3, $fields.Count - 1))] -join '|' } else { '' }
                        if ($next -ne '--tool|restic|restic') { "mise was asked ``which`` for something else: $($line.Replace($R, '<ROOT>'))" }
                        break
                    }
                }
            }
        }
    }
}

# What a run made in its world (recorded, for the cleanup, as made by that case), changed or
# removed of what was made for it, and the stand-ins' records kept with the case's output.
function Complete-Case([string]$label, [string]$R) {
    $dir = "$OutDir\cases\$label"; $null = New-Item -ItemType Directory -Path $dir -Force
    $then = @{}
    foreach ($l in $Built[$label]) { $then[$l.Split("`t")[3]] = $l }
    $wrote = [Collections.Generic.List[string]]::new()
    foreach ($e in (Get-Entries $R)) {
        $l = Format-Entry $e
        if (-not $then.ContainsKey($e.Path)) {
            $script:ByCase.Add($l); [IO.File]::AppendAllText("$OutDir\by-case.tsv", "$label`t$l`n", $Utf8)
            if (-not $e.Path.StartsWith("$R\fake\", [StringComparison]::OrdinalIgnoreCase)) { $wrote.Add("made: $($e.Kind) $($e.Path.Substring($R.Length + 1))") }
        } elseif ($then[$e.Path] -ne $l) { $wrote.Add("changed: $($e.Path.Substring($R.Length + 1))") }
        $then.Remove($e.Path)
    }
    foreach ($gone in @($then.Keys)) { $wrote.Add("removed: $($gone.Substring($R.Length + 1))") }
    if ($wrote.Count) { [IO.File]::WriteAllText("$dir\wrote", ($wrote -join "`n") + "`n", $Utf8) }
    foreach ($f in @(Get-ChildItem -LiteralPath "$R\fake" -File | Where-Object { $_.Extension -in '.calls', '.offered' })) { Copy-Item -LiteralPath $f.FullName -Destination "$dir\$($f.Name)" }
}

# One run in world $R: MODE ws (the binary), person (the binary in a pseudoconsole), bridge
# (-Python running the world's ws.py), oldbridge (-OldPython running it). $extra: variables over
# the world's. Returns the exit status, 'guard' when the guard refused (nothing started), or
# 'timeout'.
function Invoke-Case([string]$label, [string]$R, [string]$pass, [string]$mode, [string[]]$words, [hashtable]$extra = @{}, [string]$program = $WS) {
    $dir = "$OutDir\cases\$label"; $null = New-Item -ItemType Directory -Path $dir -Force
    $cwd = [IO.File]::ReadAllText("$R\harness\cwd", $Utf8)
    $h = New-WorldEnv $R $pass ($mode -eq 'person')
    if ($mode -in 'bridge', 'oldbridge') { $h.WS_SHELL = 'pwsh'; $h.PYTHONDONTWRITEBYTECODE = '1'; $h.PYTHONUTF8 = '1' }
    foreach ($k in $extra.Keys) { $h[$k] = $extra[$k] }
    [IO.File]::WriteAllText("$dir\args", ($words -join "`n") + "`n", $Utf8)
    [IO.File]::WriteAllText("$dir\env", (@($h.Keys | Sort-Object | ForEach-Object { "$_=$($h[$_])" }) -join "`n") + "`n", $Utf8)
    $bad = @(Test-Guard $R $pass $cwd $h $program)
    if ($bad.Count) { [IO.File]::WriteAllText("$dir\guard", ($bad -join "`n") + "`n", $Utf8); return 'guard' }
    $code = switch ($mode) {
        'ws' { Invoke-Bounded $program $words $cwd $h $dir }
        'person' { Invoke-Bounded "$R\harness\conpty-run.exe" @($cwd, $program) $cwd $h $dir }
        'bridge' { Invoke-Bounded $Python (@("$R\home\.config\mise\scripts\ws\ws.py") + $words) $cwd $h $dir }
        'oldbridge' { Invoke-Bounded $OldPython (@("$R\home\.config\mise\scripts\ws\ws.py") + $words) $cwd $h $dir }
    }
    [IO.File]::WriteAllText("$dir\code", "$code`n", $Utf8)
    if (Test-Path -LiteralPath "$R\out\ws-out") { Copy-Item -LiteralPath "$R\out\ws-out" -Destination "$dir\handback" }
    return $code
}

function Invoke-Cleanup {
    Write-Log "== cleanup of $W"
    if (-not $W -or -not (Test-Path -LiteralPath $W)) { Write-Log 'nothing to clean'; return }
    $now = @{}
    try { foreach ($e in (Get-Entries $W)) { $now[$e.Path] = Format-Entry $e } } catch { Write-Log "cleanup: the scratch root could not be listed whole ($_): what is not listed is kept" }
    # Longest path first: whatever is under a directory comes before it.
    $recorded = @($Made) + @($ByCase) | Sort-Object { $_.Split("`t")[3].Length } -Descending
    $report = [Collections.Generic.List[string]]::new(); $removedF = 0; $removedD = 0; $gone = 0
    foreach ($l in $recorded) {
        $kind, $id, $content, $path = $l.Split("`t", 4)
        if (-not $path.StartsWith("$W\", [StringComparison]::OrdinalIgnoreCase) -and $path -ne $W) { $report.Add("kept (outside the scratch root, never touched): $path"); continue }
        if (-not $now.ContainsKey($path)) { $gone++; continue }
        if ($now[$path] -ne $l) { $report.Add("kept (changed since it was recorded): $path"); continue }
        try {
            if ($kind -eq 'd') { [IO.Directory]::Delete($path, $false); $removedD++ }
            elseif ($kind -eq 'f') { [IO.File]::Delete($path); $removedF++ }
            else { $report.Add("kept (a reparse point; this procedure makes none): $path") }
        } catch { $report.Add("kept ($($_.Exception.Message)): $path") }
    }
    if (Test-Path -LiteralPath $W) {
        try { foreach ($e in (Get-Entries $W)) { $report.Add("kept (left in the scratch root): $($e.Kind) $($e.Path)") } } catch { $report.Add("kept: the scratch root could not be listed ($_)") }
    }
    [IO.File]::WriteAllText("$OutDir\cleanup.txt", ($report -join "`n") + "`n", $Utf8)
    $n = "removed $removedF files and $removedD directories of what was recorded"
    if ($gone) { $n += "; $gone recorded entries were already gone" }
    Write-Log "cleanup: $n"
    if (Test-Path -LiteralPath $W) {
        Add-Check $false "cleanup removed everything this procedure made, and only that: kept entries are named in $OutDir\cleanup.txt ($n)"
        $script:Summary.Add('cleanup: entries kept (see cleanup.txt)')
    } else {
        Add-Check $true "cleanup removed everything this procedure made, and only that ($n; $W is gone)"
        $script:Summary.Add('cleanup: everything it made removed')
    }
}

function Stop-Run([string]$why) {
    Add-Check $false $why
    $script:Summary.Add("STOP: $why")
    if ($W) { Invoke-Cleanup }
    Complete-Run 1
}

# ================================================================================================
Write-Log "stage 2.7 (ws 0.2.0) host acceptance, Windows: started $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))"
Write-Log "PowerShell $($PSVersionTable.PSVersion); $([Environment]::OSVersion.VersionString)"
$prodBefore = $false
try {
    # --- 1. identity -----------------------------------------------------------------------------
    $pi = Get-Item -LiteralPath $Pointer -Force -ErrorAction SilentlyContinue
    if (-not $pi -or $pi.PSIsContainer -or ($pi.Attributes -band [IO.FileAttributes]::ReparsePoint)) { Stop-Run "the pointer $Pointer is not a plain file: nothing was started" }
    $script:WS = $pi.FullName
    $got = Get-Sha $WS
    if ($got -ne $Sha256) { Stop-Run "the binary $WS does not have the expected SHA-256 (it has $got): nothing was started" }
    $script:WsId = $pi.CreationTimeUtc.Ticks
    Add-Check $true "the pointer is a plain file with the expected SHA-256 ($Sha256): $WS"
    $script:SummaryBin = "sha256 $($Sha256.Substring(0, 12))..."
    $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $tar = Join-Path $env:SystemRoot 'System32\tar.exe'
    $git = (Get-Command git -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
    Write-Log "Windows PowerShell 5.1: $ps51; tar: $tar; git: $git"

    # --- 2. production, before ---------------------------------------------------------------------
    $prodBefore = Save-Production 'before'
    if (-not $prodBefore) { Add-NotVerified "the production fingerprint before could not be collected whole ($OutDir\prod-before.txt)" }

    # --- 3. the scratch root, the stand-in -----------------------------------------------------------
    $base = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\')
    if ($base.Contains('~')) {
        Add-Type -Namespace S27 -Name Native -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern uint GetLongPathNameW(string shortPath, System.Text.StringBuilder longPath, uint size);'
        $sb = [Text.StringBuilder]::new(1024); $null = [S27.Native]::GetLongPathNameW($base, $sb, 1024); if ($sb.Length) { $base = $sb.ToString() }
    }
    $name = 's27w-' + [guid]::NewGuid().ToString('N').Substring(0, 8)
    $rootItem = New-Item -ItemType Directory -Path (Join-Path $base $name)
    if ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $rootItem.FullName -Force).Count) { Stop-Run "the scratch directory is not new, empty and plain: nothing was started" }
    $script:W = $rootItem.FullName
    $script:WId = "$($rootItem.CreationTimeUtc.Ticks):$([int]$rootItem.Attributes)"
    $null = Add-Made $W harness
    Write-Log "scratch root: $W"
    $null = New-Item -ItemType Directory -Path "$W\lib"
    Write-Text "$W\lib\standin.cs" $StandinSource
    Write-Text "$W\lib\empty.txt" ''
    $build = "$OutDir\cases\build"; $null = New-Item -ItemType Directory -Path $build
    $cmd = 'Add-Type -Path $env:S27_CS_SOURCE -OutputAssembly $env:S27_CS_OUTPUT -OutputType ConsoleApplication'
    $b64 = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))
    # Windows PowerShell 5.1, a fixed command (encoded), its two paths as variables, the Machine's PSModulePath.
    $sessionEnv = @{}; foreach ($n in [Environment]::GetEnvironmentVariables().Keys) { $sessionEnv[[string]$n] = [Environment]::GetEnvironmentVariable([string]$n) }
    $buildEnv = $sessionEnv.Clone()
    $buildEnv.PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine'); $buildEnv.S27_CS_SOURCE = "$W\lib\standin.cs"; $buildEnv.S27_CS_OUTPUT = "$W\lib\standin.exe"
    $bc = Invoke-Bounded $ps51 @('-NoProfile', '-NonInteractive', '-EncodedCommand', $b64) "$W\lib" $buildEnv $build 180
    Write-Log "stand-in build: exit $bc"
    if (-not (Test-Path -LiteralPath "$W\lib\standin.exe" -PathType Leaf)) { $null = Add-Made "$W\lib" harness; Stop-Run "the stand-in was not built (see $build): nothing was started" }
    $script:StandinSha = Get-Sha "$W\lib\standin.exe"
    $null = Add-Made "$W\lib" harness
    Write-Log "stand-in: $W\lib\standin.exe, SHA-256 $StandinSha (from $W\lib\standin.cs, SHA-256 $(Get-Sha "$W\lib\standin.cs"))"

    # --- 4. the exported tree --------------------------------------------------------------------------
    if ($git -and (Test-Path -LiteralPath $tar -PathType Leaf)) {
        # git with this session's environment but any GIT_* setting (read only: `archive` of HEAD);
        # then Windows' own tar, by its path.
        $gitEnv = $sessionEnv.Clone(); foreach ($n in @($gitEnv.Keys)) { if ($n -like 'GIT_*') { $gitEnv.Remove($n) } }
        $null = New-Item -ItemType Directory -Path "$OutDir\cases\export-git", "$OutDir\cases\export-tar"
        $gc = Invoke-Bounded $git @('-C', $Checkout, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf', 'archive', '--format=tar', '-o', "$W\tree.tar", 'HEAD') $OutDir $gitEnv "$OutDir\cases\export-git" 120
        if (Test-Path -LiteralPath "$W\tree.tar") { $null = Add-Made "$W\tree.tar" harness }
        if ("$gc" -eq '0') {
            $null = New-Item -ItemType Directory -Path "$W\tree"
            $tc = Invoke-Bounded $tar @('-x', '-f', "$W\tree.tar", '-C', "$W\tree") $OutDir $sessionEnv "$OutDir\cases\export-tar" 120
            $script:TreeOk = "$tc" -eq '0'
            $script:TreeMade = Add-Made "$W\tree" harness
        }
    }
    if ($TreeOk) { Write-Log "exported tree: git archive HEAD of $Checkout into $W\tree" } else { Add-NotVerified 'the checkout could not be exported (git archive HEAD): check-repo on an exported tree is not run' }

    # --- 5. the version ---------------------------------------------------------------------------------
    $R = New-World 'v0-version' 'base' 'np'
    $code = Invoke-Case 'v0-version' $R 'np' 'ws' @('--version')
    $vout = (Get-CaseText "$OutDir\cases\v0-version\stdout" $R).TrimEnd("`n")
    Complete-Case 'v0-version' $R
    if ("$code" -eq '0' -and $vout -eq $ExpectedVersion) {
        Add-Check $true "the binary says $ExpectedVersion"; $script:SummaryBin = "$ExpectedVersion, sha256 $($Sha256.Substring(0, 12))..."; $script:VersionOk = $true
    }
    if (-not $VersionOk) { Stop-Run "the binary does not say $ExpectedVersion (it said '$vout', exit $code): nothing else was started" }

    # --- 5b. the checks can fail: planted faults, nothing started ----------------------------------------
    $R = New-World 'st-guard' 'base' 'np'
    Copy-Item -LiteralPath "$W\lib\standin.exe" -Destination "$R\bin\python3.exe"
    $bad = @(Test-Guard $R 'np' "$R\home\.config\mise" (New-WorldEnv $R 'np' $false) $WS)
    Add-Check ([bool]($bad -match 'an interpreter is on PATH: python3.exe')) 'self-test: the guard refuses a world whose PATH holds an interpreter (planted bin\python3.exe; nothing started)'
    $h = New-WorldEnv $R 'np' $false; $h.HOME = "$env:SystemDrive\outside-the-world"
    $bad = @(Test-Guard $R 'np' "$R\home\.config\mise" $h $WS)
    Add-Check ([bool]($bad -match 'HOME is outside the world')) 'self-test: the guard refuses a run whose environment names a path outside the world (nothing started)'
    Complete-Case 'st-guard' $R
    $R = New-World 'st-calls' 'base' 'np'
    Write-Text "$R\fake\python3.calls" "0`tWS_SELF=<unset>`tWS_NATIVE=<unset>`tWS_DISPATCH_DEPTH=<unset>`tcwd=C:\x`n"
    Write-Text "$R\fake\mise.calls" "4`tWS_SELF=<unset>`tWS_NATIVE=<unset>`tWS_DISPATCH_DEPTH=<unset>`tcwd=C:\x`t-C`tC:\h`twhich`tpython3`n"
    Write-Text "$R\fake\git.calls" "1`tWS_SELF=<set>`tWS_NATIVE=<unset>`tWS_DISPATCH_DEPTH=<set>`tcwd=C:\x`tstatus`n"
    $problems = @(Get-CallsProblems $R)
    $found = @(foreach ($wanted in 'the python3 tripwire was started', 'mise was asked for an interpreter', 'mise was asked `which` for something else', 'git: WS_SELF reached it', 'git: WS_DISPATCH_DEPTH reached it') {
            if (@(foreach ($pr in $problems) { if ($pr.Contains($wanted)) { $pr } }).Count) { $wanted } })
    Add-Check ($found.Count -eq 5 -and $problems.Count -eq 5) "self-test: the record check finds a started tripwire, mise asked for an interpreter, and a hand-off variable reaching a child (planted records; $($found.Count) of 5 found)"
    Complete-Case 'st-calls' $R

    # --- 6. the matrix (crates/ws/tests/no_python.rs) --------------------------------------------------
    $cases = [Collections.Generic.List[object]]::new()
    function Add-Case($name, $setup, $code, $out, $err, $started, $person, [string[]]$words) {
        $cases.Add([pscustomobject]@{ Name = $name; Setup = $setup; Code = $code; Out = $out; Err = $err; Started = @($started -split ' ' | Where-Object { $_ }); Person = $person; Words = @($words) })
    }
    # cli::NATIVE
    Add-Case 'edit' 'base' 3 '' '' 'mise' $false @('edit', '~/.zshrc')
    Add-Case 'diff' 'base' 0 "a diff from mise`n" '' 'mise' $false @('diff')
    Add-Case 'status' 'base' 0 '{"files": [' '' 'mise' $false @('status', '--json')
    Add-Case 'record' 'base' 0 '' '' 'mise' $false @('record')
    Add-Case 'update' 'base' 0 '' '' 'mise' $false @('update')
    Add-Case 'baseline' 'base' 0 '0 file(s) recorded' '' '' $false @('baseline', 'status')
    Add-Case 'apply' 'no_dotfiles' 0 'no local edit would be overwritten' '' 'mise' $false @('apply')
    Add-Case 'reconc' 'no_dotfiles' 0 'Nothing to reconcile' '' 'mise' $false @('reconcile', '--list')
    Add-Case 'compl' 'base' 0 "reconcile`nrecord`nresume`n" '' '' $false @('complete', 're')
    Add-Case 'complop' 'base' 0 '' '' 'zoxide' $false @('complete', 'open', 'a')
    Add-Case 'help' 'base' 0 'ws status' '' '' $false @('help')
    Add-Case 'actions' 'base' 0 '"title": "Dotfile status"' '' 'mise' $false @('actions', '--json')
    Add-Case 'health' 'base' 0 '' '' 'mise' $false @('health', '--report')
    Add-Case 'openls' 'workspaces' 0 'alpha' '' 'zoxide' $false @('open', '--list')
    Add-Case 'opencd' 'workspaces' 0 'alpha' '' '' $false @('open', '--cd', 'alpha')
    Add-Case 'runsls' 'base' 0 'No recorded runs.' '' '' $false @('runs', 'list')
    Add-Case 'runs' 'in_project' 0 'ws runs: ' '' 'job git' $false @('runs', 'start', '--', 'job', 'an argument')
    Add-Case 'bench' 'base' 0 '' '' '' $false @('bench', 'list')
    Add-Case 'backup' 'backup' 0 '' '' 'mise restic' $false @('backup', 'snapshots')
    Add-Case 'debug' 'debug' 2 '' 'rr requires Linux' '' $false @('debug', 'check')      # Windows: says so, exits 2, starts nothing
    Add-Case 'svc' 'services' 0 '' '' 'mise process-compose' $false @('services')
    Add-Case 'resume' 'in_project' 0 '' '' '' $false @('resume', '--json')
    # cli::ROUTES
    Add-Case 'palette' 'base' 0 'Dotfile status' '' 'mise' $false @()
    Add-Case 'search' 'base' 0 'Dotfile status' '' '' $false @('dotfile', 'status')
    Add-Case 'pick' 'picks' 0 '' '' 'fzf mise' $true @()
    Add-Case 'preview' 'previews' 0 "the first row`n" '' '' $false @('_preview', '<ROOT>\previews', '0')
    Add-Case 'usage' 'base' 0 'usage: ws [words...]' '' '' $false @('--help')
    # cli::OWN
    Add-Case 'version' 'base' 0 $ExpectedVersion '' '' $false @('--version')
    Add-Case 'checkrp' 'base' 1 '' 'cannot operate' '' $false @('check-repo', '<ROOT>\home\.config\mise')
    if ($TreeOk) { Add-Case 'checkx' 'base' 0 'can operate' '' '' $false @('check-repo', '<TREE>') }
    Add-Case 'activ' 'base' 1 '' 'this checkout pins no ws' '' $false @('activate')
    Add-Case 'activ8' 'pinned' 0 "now names ws $ExpectedPin" '' '' $false @('activate')
    Add-Case 'guard' 'base' 2 '' "is ws backup's own step" '' $false @('_restic')
    Write-Log "the matrix: $($cases.Count) cases: $(($cases | ForEach-Object Name) -join ' ')"

    foreach ($pass in 'np', 'tw', 'lg') {
        foreach ($c in $cases) {
            $label = "$pass-$($c.Name)"
            try { $R = New-World $label $c.Setup $pass } catch { Add-Check $false "${label}: its world was built ($_)"; continue }
            $words = @($c.Words | ForEach-Object { $_.Replace('<ROOT>', $R).Replace('<TREE>', "$W\tree") })
            Write-Log "== ${label}: ws $($words -join ' ')"
            $code = Invoke-Case $label $R $pass $(if ($c.Person) { 'person' } else { 'ws' }) $words
            if ("$code" -eq 'guard') { Add-Check $false "${label}: the guard held before the start ($((Get-Content -LiteralPath "$OutDir\cases\$label\guard") -join '; '))"; Complete-Case $label $R; continue }
            $outFile = if ($c.Person) { "$R\harness\conpty.out" } else { "$OutDir\cases\$label\stdout" }
            $out = Get-CaseText $outFile $R
            $err = Get-CaseText "$OutDir\cases\$label\stderr" $R
            if ($c.Person -and "$code" -eq '98') {
                Add-NotVerified "${label}: no pseudoconsole could be made, or ws not started in one (see $OutDir\cases\$label\stderr): a person picking is not shown on this host"
                Complete-Case $label $R; continue
            }
            Add-Check ("$code" -eq "$($c.Code)") "${label}: exit $code (documented: $($c.Code))$(if ("$code" -eq 'timeout') { ', ended at its deadline' })"
            Add-Check ($out.Contains($c.Out)) "${label}: stdout holds '$(Show $c.Out)'"
            Add-Check ($err.Contains($c.Err)) "${label}: stderr holds '$(Show $c.Err)'"
            $missing = @($c.Started | Where-Object { -not ((Test-Path -LiteralPath "$R\fake\$_.calls") -and (Get-Item -LiteralPath "$R\fake\$_.calls").Length -gt 0) })
            $startedNames = @(Get-ChildItem -LiteralPath "$R\fake" -Filter '*.calls' -File | ForEach-Object BaseName) -join ' '
            Add-Check ($missing.Count -eq 0) "${label}: started $(if ($c.Started.Count) { $c.Started -join ' ' } else { '(nothing required)' })$(if ($missing.Count) { "; not started: $($missing -join ' ')" }) (recorded: $(if ($startedNames) { $startedNames } else { 'none' }))"
            $problems = @(Get-CallsProblems $R)
            Add-Check ($problems.Count -eq 0) "${label}: no interpreter started or asked for, mise asked ``which`` only for the pinned restic, no hand-off variable reached a child$(if ($problems.Count) { ': ' + ($problems -join '; ') })"
            if (($out + $err).Contains('this call could not be recorded')) { Add-Check $false "${label}: every stand-in call was recorded" }
            if ($pass -eq 'lg') { Add-Check (-not ($err.Contains('hand a command over') -or $err.Contains('this is a bug in ws'))) "${label}: not refused for the inherited WS_SELF, WS_NATIVE, WS_DISPATCH_DEPTH=8" }
            if ($c.Name -eq 'pick') { Add-Check $true "${label}: ws ran in a pseudoconsole of the runner's own (no window, no terminal application; its input a pipe nothing wrote to)" }
            if ($c.Name -eq 'opencd') {
                $hb = Get-CaseText "$R\out\ws-out" $R
                Add-Check (($hb.Replace('/', '\')).Contains("cd`t<ROOT>\home\projects\alpha")) "${label}: the hand-back (WS_OUT) is a cd to the project: '$(Show $hb)'"
            }
            if ($c.Name -eq 'activ8') {
                $copy = "$R\local\workstation\bin\ws.exe"
                Add-Check ((Test-Path -LiteralPath $copy -PathType Leaf) -and (Get-Sha $copy) -eq $Sha256) "${label}: the scratch pointer $copy is a copy of the binary"
            }
            Complete-Case $label $R
        }
    }

    # --- 7. the legacy bridge -----------------------------------------------------------------------
    Add-Note "the legacy-bridge part uses Python deliberately: $Python, the interpreter a shell from before stage 9.1 runs ws.py with, started by its absolute path from outside the world's PATH. It is the legacy shell's interpreter, not the binary's: the binary runs every command itself (the matrix above, with no interpreter on its PATH)."
    $R = New-World 'br-pyver' 'bridge' 'tw'
    $null = New-Item -ItemType Directory -Path "$OutDir\cases\br-pyver" -Force
    $pyver = ''
    $vc = Invoke-Bounded $Python @('-I', '-S', '-c', "import sys; print('%d.%d.%d' % sys.version_info[:3])") "$R\home\.config\mise" @{ Path = "$R\bin"; SystemRoot = $env:SystemRoot; USERPROFILE = "$R\home"; TEMP = "$R\tmp"; TMP = "$R\tmp" } "$OutDir\cases\br-pyver" 30
    if ("$vc" -eq '0') { $pyver = (Get-Content -LiteralPath "$OutDir\cases\br-pyver\stdout" -TotalCount 1) }
    Complete-Case 'br-pyver' $R
    $bridgeOk = $pyver -match '^3\.(1[1-9]|[2-9][0-9])\.'
    Add-Check $bridgeOk "the bridge's interpreter is Python 3.11 or newer ($Python`: $pyver)"
    if ($bridgeOk) {
        $RP = New-World 'br-py' 'bridge' 'tw'
        $RD = New-World 'br-ws' 'bridge' 'tw'
        $wsD = "$RD\local\workstation\bin\ws.exe"   # the direct side runs its own world's copy: the same bytes, a path that differs only in its world
        $cmds = @('--help', 'help', 'actions', 'complete re', 'complete open a', '--version', 'status --json', 'open --names', 'resume --list', 'open --cd -- alpha')
        $k = 0
        foreach ($cmdText in $cmds) {
            $k++
            $words = @($cmdText -split ' ')
            $cp = Invoke-Case "br-py\$k" $RP 'tw' 'bridge' $words @{ WS_OUT = "$RP\out\ws-out-$k" }
            $cd = Invoke-Case "br-ws\$k" $RD 'tw' 'ws' $words @{ WS_OUT = "$RD\out\ws-out-$k"; WS_SHELL = 'pwsh'; PYTHONDONTWRITEBYTECODE = '1'; PYTHONUTF8 = '1' } $wsD
            foreach ($s in 'stdout', 'stderr') {
                $a = Get-CaseText "$OutDir\cases\br-py\$k\$s" $RP; $b = Get-CaseText "$OutDir\cases\br-ws\$k\$s" $RD
                Add-Check ($a -ceq $b) "bridge: ws.py ${cmdText}: $s the same as the binary's ($($b.Length) characters)"
            }
            Add-Check ("$cp" -eq "$cd" -and "$cp" -eq '0') "bridge: ws.py ${cmdText}: exit $cp, the binary's $cd (documented: 0)"
            $a = Get-CaseText "$RP\out\ws-out-$k" $RP; $b = Get-CaseText "$RD\out\ws-out-$k" $RD
            Add-Check ($a -ceq $b) "bridge: ws.py ${cmdText}: the hand-back (WS_OUT, WS_SHELL=pwsh) the same: '$(Show $b)'"
        }
        Add-Check ((Get-CaseText "$RD\out\ws-out-$k" $RD).Replace('/', '\').Contains("cd`t<ROOT>\home\projects\alpha")) 'bridge: ws.py open --cd -- alpha handed back a cd to the project'
        $names = @(@(Get-ChildItem -LiteralPath "$RP\fake", "$RD\fake" -Filter '*.calls' -File) | ForEach-Object Name | Sort-Object -Unique)
        foreach ($n in $names) {
            Add-Check ((Get-CaseText "$RP\fake\$n" $RP) -ceq (Get-CaseText "$RD\fake\$n" $RD)) "bridge: what $($n -replace '\.calls$') was asked is the same through the bridge as from the binary"
        }
        foreach ($R in $RP, $RD) {
            $problems = @(Get-CallsProblems $R)
            Add-Check ($problems.Count -eq 0) "bridge ($(Split-Path -Leaf $R)): no interpreter started by name or asked for, no hand-off variable reached a child$(if ($problems.Count) { ': ' + ($problems -join '; ') })"
        }
        Complete-Case 'br-py' $RP; Complete-Case 'br-ws' $RD
        # The bridge's refusals: none starts the binary (mise, which `status --json` asks, is never called).
        function Test-Refusal($label, $setup, $mode, $code, $message, $pattern, [hashtable]$extra) {
            $R = New-World $label $setup 'tw'
            $c = Invoke-Case $label $R 'tw' $mode @('status', '--json') $extra
            $e = Get-CaseText "$OutDir\cases\$label\stderr" $R; $o = Get-CaseText "$OutDir\cases\$label\stdout" $R
            Add-Check ("$c" -eq "$code") "bridge refusal (${label}): exit $c (documented: $code)"
            if ($message) { Add-Check ($e -ceq $message) "bridge refusal (${label}): the message, exactly: '$(Show $e)'" }
            else { Add-Check ($e -cmatch $pattern) "bridge refusal (${label}): the message: '$(Show $e)'" }
            Add-Check ($o -eq '' -and -not (Test-Path -LiteralPath "$R\fake\mise.calls")) "bridge refusal (${label}): nothing on stdout, and the binary was not started (mise never asked)"
            Complete-Case $label $R
        }
        Test-Refusal 'br-old' 'bridge' 'bridge' 127 "ws: ws status is the ws program's now, and the one that started this ($WS) is too old to have it: mise -C ~ run update-windows brings it up to date`n" '' @{ WS_SELF = $WS; WS_NATIVE = 'edit,diff' }
        Test-Refusal 'br-depth' 'bridge' 'bridge' 70 "ws: refusing to hand a command over again (8 hand-offs already): this is a bug in ws`n" '' @{ WS_DISPATCH_DEPTH = '8' }
        Test-Refusal 'br-nopt' 'bridge-nopointer' 'bridge' 127 "ws: ws status is the ws program's now, and <ROOT>\local\workstation\bin\ws.exe is missing: mise -C ~ run update-windows puts it back`n" '' @{}
        $R = New-World 'br-self' 'bridge' 'tw'
        $c = Invoke-Case 'br-self' $R 'tw' 'bridge' @('status', '--json') @{ WS_SELF = $WS; WS_NATIVE = 'status' }
        $o = (Get-CaseText "$OutDir\cases\br-self\stdout" $R).TrimEnd("`n")
        Add-Check ("$c" -eq '0' -and $o -eq '{"files": [{"target": "~/.zshrc"}, {"target": "~/.zshenv"}, {"target": "~/.gitconfig"}]}') "bridge: started with WS_SELF naming the binary and listing the route, ws.py hands it back to that binary: exit $c, mise's answer printed"
        $problems = @(Get-CallsProblems $R)
        Add-Check ((Test-Path -LiteralPath "$R\fake\mise.calls") -and $problems.Count -eq 0) "bridge (br-self): the binary asked mise, and neither WS_SELF, WS_NATIVE nor WS_DISPATCH_DEPTH reached it$(if ($problems.Count) { ': ' + ($problems -join '; ') })"
        Complete-Case 'br-self' $R
        if ($OldPython) {
            Test-Refusal 'br-oldpy' 'bridge' 'oldbridge' 2 '' "^ws: needs Python 3\.11 or newer \(mise's python, tools\.python in config\.toml\); this is [0-9][0-9.]*[^ ]*\. Run mise install python first\.\n$" @{}
        } else { Add-NotVerified 'no -OldPython was given: the bridge''s refusal of an interpreter older than 3.11 was not run' }
    }

    # --- 8. external tasks that need Python (read only) ------------------------------------------------
    $tasks = if ($TreeOk) { "$W\tree" } else { $Checkout }
    $winCfg = [IO.File]::ReadAllText("$tasks\config.windows.toml"); $health = [IO.File]::ReadAllText("$tasks\tasks\health"); $upd = [IO.File]::ReadAllText("$tasks\scripts\update.ps1")
    Add-Check ($health.Contains('wpy') -and $health -match 'python3 .*tool-env\.py') 'external: tasks/health runs wpy and python3 scripts/tool-env.py itself'
    Add-Check ($winCfg -match '(?m)^run_windows = .python .*tool-env\.py') 'external: config.windows.toml''s tool-env-win runs python scripts/tool-env.py'
    Add-Check ($winCfg -match '(?m)^post-tools = "mise run tool-env-win' -and $upd -match 'bootstrap --only') 'external: update-windows (scripts/update.ps1) runs mise bootstrap, whose post-tools hook runs tool-env-win'
    foreach ($pair in @(@('health', 'health'), @('update', 'update-windows'))) {
        $dir = "$OutDir\cases\np-$($pair[0])"
        $others = @(Get-ChildItem -LiteralPath $dir -Filter '*.calls' -File -ErrorAction SilentlyContinue | Where-Object Name -ne 'mise.calls' | ForEach-Object BaseName)
        $calls = if (Test-Path -LiteralPath "$dir\mise.calls") { [IO.File]::ReadAllText("$dir\mise.calls") } else { '' }
        # The stand-in records each argument escaped (a backslash as two: see its source), so the
        # expected home is escaped the same way before it is looked for.
        $home_ = ("$W\np-$($pair[0])\home").Replace('\', '\\')
        Add-Check ($calls.Contains("`t-C`t$home_`trun`t$($pair[1])") -and $others.Count -eq 0) "external: ws $($pair[0]) reaches the $($pair[1]) task only as ``mise -C <home> run $($pair[1])`` (here the stand-in), and starts nothing else$(if ($others.Count) { " (also: $($others -join ' '))" })"
    }
    Add-Note "the binary's claim (no Python at run time) excludes these: they are mise tasks a person runs through ws (ws health, ws update), with dependencies of their own (the phase 2 plan's note); here they were stand-ins and never ran"

    # --- 9. Windows' search before PATH: a limitation, reported, never changed --------------------------
    $seen = foreach ($d in (Get-BeforePath $WS)) {
        foreach ($f in @(Get-ChildItem -LiteralPath $d -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(python|python3|py|wpy[^\\]*)\.(exe|com)$' })) { $f.FullName }
    }
    if (@($seen).Count) { Add-Note "LIMITATION: found where Windows looks before PATH (not intercepted by the tripwires, and left as it is): $(@($seen) -join ', ')" }
    else { Add-Note "where Windows looks before PATH ($((Get-BeforePath $WS) -join ', ')) holds no python.exe, python3.exe, py.exe or wpy*.exe" }

    # --- 10. afterwards ------------------------------------------------------------------------------
    if ($TreeOk) {
        $now = @(foreach ($e in (Get-Entries "$W\tree")) { Format-Entry $e }) | Sort-Object
        Add-Check ((($now) -join "`n") -ceq ((@($TreeMade) | Sort-Object) -join "`n")) 'the exported tree is as extracted (check-repo read it and wrote nothing)'
    }
    $left = @(Get-Process | Where-Object { try { $_.Path -and $_.Path.StartsWith("$W\", [StringComparison]::OrdinalIgnoreCase) } catch { $false } })
    Add-Check ($left.Count -eq 0) "no process is left whose program is in the scratch world$(if ($left.Count) { " (left: $(($left | ForEach-Object { "$($_.Id) $($_.Path)" }) -join ', '))" })"
} catch {
    Add-Check $false "the procedure ran without an error of its own: $($_.Exception.Message) (at $($_.InvocationInfo.ScriptLineNumber))"
}

Invoke-Cleanup
$prodAfter = Save-Production 'after'
if ($prodBefore -and $prodAfter) {
    $same = [IO.File]::ReadAllText("$OutDir\prod-before.txt") -ceq [IO.File]::ReadAllText("$OutDir\prod-after.txt")
    Add-Check $same "production unchanged: $ProdState, $ProdCfg and the pointer, before and after (names, kinds, sizes, contents; reparse points never followed)"
    $script:Summary.Add($(if ($same) { 'production: unchanged (state, configuration, pointer)' } else { 'production: CHANGED (compare prod-before.txt and prod-after.txt)' }))
} else {
    Add-NotVerified 'production unchanged: a fingerprint could not be collected whole, so nothing is said'
    $script:Summary.Add('production: NOT VERIFIED')
}
$script:Summary.Add('matrix: 3 passes (np, tw, lg); bridge and external tasks: see results.txt')
Write-Log "finished $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))"
Complete-Run 0
````
