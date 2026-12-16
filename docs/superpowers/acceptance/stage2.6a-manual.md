# Stage 2.6a (ws 0.1.18): the owner's manual acceptance

For the owner to perform after deployment, in an ordinary terminal: WSL (bash, in a child
shell) and Windows (PowerShell 7, in a child shell). Nothing here is run by an agent. No real
restic, process-compose or rr is started, no real repository or service is touched, and no
real trace is made: every tool is a stand-in that this list writes into its own scratch
directory, and every repository value is a fake `sentinel-…` text.

**How it is kept safe**

- **A child shell with an empty environment.** WSL: `env -i` starts it with only `HOME`,
  `USER`, `LOGNAME`, `TERM`, `LANG` and `PATH=/usr/bin:/bin`, so no `RESTIC_*`, `MISE_*`,
  `PC_PORT_NUM` or other credential or tool setting of yours reaches anything here. Windows:
  the child `pwsh` removes those variables from its own environment. Leaving the child shell
  (`exit`, or closing it) puts everything back; nothing persistent is set.
- **Fail-closed setup in a directory of its own.** Setup makes one new, empty, plain directory
  of yours, its parts (`bin`, `tools`, `state`, `cfg`, `work`, `home`, `tmp`), and the stand-ins
  in it; it checks the active `ws` is 0.1.18; it fingerprints your production state and
  configuration read-only; and only then sets `HOME` (Windows: `USERPROFILE`), `WS_STATE_DIR`,
  `WS_CONFIG_DIR`, `TMPDIR` (Windows: `TEMP`, `TMP`) and `PATH` to scratch. If any check fails,
  nothing is exported or run: `exit` the child shell.
- **One guard before every step.** `wsm_ready` (Windows: `wsm-ready`) answers with exactly one
  yes or no (bash: its status; PowerShell: one Boolean; the STOP message goes to the screen,
  never into the answer). It is yes only when the scratch root and its parts are still the very
  directories setup made (device, inode and birth time; volume, file id and creation time), none
  a link or reparse point; every override above is still in place; `mise` resolves to the
  stand-in (and on WSL `rr` too); `restic` and `process-compose` resolve to nothing outside the
  stand-in mise; and no `RESTIC_*`, `MISE_*` or `PC_PORT_NUM` is in the environment.
- **`ws` is started by its absolute path**, never looked up.
- **Bounded, harmless workloads.** Only the Ctrl-C step runs one: a stand-in carrying the marker
  `ws-manual-0118` that ends by itself within 20 seconds whatever happens.
- **Cleanup confined to what this list made**: the known files by name, then directories only
  once empty; anything unexpected is kept and reported, never deleted recursively.

Legend: **(F)** writes files in the scratch directory, **(P)** starts processes (`ws` and the
stand-ins). A step without one only reads.

## WSL

### 0. A child shell, and its helpers

In your usual terminal (the two production directories are worked out here, by `ws`'s own
rules, from your shell's environment, and passed in; nothing else is):

```sh
env -i HOME="$HOME" USER="$USER" LOGNAME="${LOGNAME:-$USER}" TERM="${TERM:-xterm-256color}" LANG=C.UTF-8 PATH=/usr/bin:/bin \
  WSM_PROD_STATE="${WS_STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/workstation}" \
  WSM_PROD_CFG="${WS_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/workstation}" \
  bash --noprofile --norc
```

In that child shell, paste this block (it defines helpers and sets nothing up yet):

```bash
unset HISTFILE                         # this child shell keeps no history file
WSB=$HOME/.local/bin/ws                # the active ws, by its absolute path
WSM_OK=0; WSM=; WSM_IDS=
wsm_ids() {     # device, inode and birth time of the root and its parts; fails if any is missing, not a directory, or a link
  local p ids=
  for p in "$WSM" "$WSM/bin" "$WSM/tools" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp"; do
    if [ -L "$p" ] || [ ! -d "$p" ]; then return 1; fi
    ids="$ids|$(stat -c '%d:%i:%w' -- "$p")" || return 1
  done
  printf '%s\n' "${ids#|}"
}
wsm_ready() {   # every step starts with it: its status is the answer; the diagnostic goes to stderr
  local now
  if [ "${WSM_OK-}" = 1 ] && [ -n "${WSM-}" ] && [ -n "${WSM_IDS-}" ] && now=$(wsm_ids) && [ "$now" = "$WSM_IDS" ] &&
    [ "$HOME" = "$WSM/home" ] && [ "${WS_STATE_DIR-}" = "$WSM/state" ] && [ "${WS_CONFIG_DIR-}" = "$WSM/cfg" ] &&
    [ "${TMPDIR-}" = "$WSM/tmp" ] && [ "$PATH" = "$WSM/bin:/usr/bin:/bin" ] &&
    [ "$(command -v mise)" = "$WSM/bin/mise" ] && [ "$(command -v rr)" = "$WSM/bin/rr" ] &&
    [ -z "$(command -v restic)" ] && [ -z "$(command -v process-compose)" ] &&
    [ -z "$(env | grep -E '^(RESTIC_|MISE_|PC_PORT_NUM=)')" ]; then return 0; fi
  echo "STOP: the scratch setup is not in place; exit this shell" >&2; return 1
}
wsm_fp() {      # a read-only fingerprint of a production directory: every entry's path, kind and mode, and each file's hash
  if [ ! -e "$1" ] && [ ! -L "$1" ]; then echo "absent: $1"; return 0; fi
  [ -d "$1" ] && [ ! -L "$1" ] || { echo "NOT COLLECTED: not a plain directory: $1"; return 1; }
  ( set -o pipefail; cd -- "$1" || exit 1
    a=$(find . -printf '%y %m %p\n' | LC_ALL=C sort) || exit 1
    b=$(find . -type f -print0 | LC_ALL=C sort -z | xargs -0r sha256sum) || exit 1
    printf '%s\n%s\n' "$a" "$b" | sha256sum | cut -c1-24 ) || { echo "NOT COLLECTED: $1 (something in it could not be read)"; return 1; }
}
wsm_calls() { cat -- "$WSM/work/calls" 2>/dev/null; : >"$WSM/work/calls"; }   # what the stand-ins were given since last asked, then forget it (F)
wsm_setup() {
  local v p
  WSM_OK=0; WSM_IDS=
  v=$("$WSB" --version) || { echo "STOP: $WSB does not answer"; return 1; }
  case "$v" in "ws 0.1.18 "*) echo "binary: $v" ;; *) echo "STOP: the active ws is not 0.1.18: $v"; return 1 ;; esac
  for p in "$WSM_PROD_STATE" "$WSM_PROD_CFG"; do case "$p" in /*) ;; *) echo "STOP: not an absolute path: $p"; return 1 ;; esac; done
  WSM_FP_STATE=$(wsm_fp "$WSM_PROD_STATE") && WSM_FP_CFG=$(wsm_fp "$WSM_PROD_CFG") ||
    { echo "STOP: the production state or configuration could not be fingerprinted"; return 1; }
  echo "production state $WSM_PROD_STATE: $WSM_FP_STATE"; echo "production configuration $WSM_PROD_CFG: $WSM_FP_CFG"
  WSM=$(mktemp -d /tmp/ws-manual-0118.XXXXXX) && [ -n "$WSM" ] || { WSM=; echo "STOP: mktemp failed"; return 1; }
  if [ -L "$WSM" ] || [ ! -d "$WSM" ] || [ ! -O "$WSM" ] || [ -n "$(ls -A -- "$WSM")" ] ||
    [ "$(cd -- "$WSM" && pwd -P)" != "$WSM" ]; then echo "STOP: $WSM is not a new, empty directory of yours"; return 1; fi
  mkdir -- "$WSM/bin" "$WSM/tools" "$WSM/state" "$WSM/cfg" "$WSM/work" "$WSM/home" "$WSM/tmp" || { echo "STOP: could not make its parts"; return 1; }   # (F)
  WSM_IDS=$(wsm_ids) || { WSM_IDS=; echo "STOP: a part is not a plain directory"; return 1; }
  # (F) The stand-ins. Each writes what it was given to $WSM/work/calls and starts nothing but, as
  # mise's exec, what follows `--`. mise: `which` names the scratch restic; `exec` sets the lines of
  # $WSM/work/mise-env over its environment (as a configuration's [env] would), puts $WSM/tools
  # first on PATH and becomes the program. restic: as $WSM/work/restic-mode says (empty: exit 0).
  cat >"$WSM/bin/mise" <<EOF || { echo "STOP: could not write the stand-ins"; return 1; }
#!/bin/sh
{ printf 'mise:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n'; } >>"$WSM/work/calls"
[ "\$1" = -C ] && shift 2
case "\$1" in
  which) echo "$WSM/tools/restic"; exit 0 ;;
  exec) shift 2; [ "\$1" = -- ] && shift
        if [ -f "$WSM/work/mise-env" ]; then while IFS= read -r l; do export "\$l"; done <"$WSM/work/mise-env"; fi
        PATH="$WSM/tools:\$PATH"; export PATH; exec "\$@" ;;
esac
exit 0
EOF
  cat >"$WSM/tools/restic" <<EOF
#!/bin/sh
{ printf 'restic:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n  cwd [%s] RESTIC_REPOSITORY [%s] WS_RESTIC_INTENT %s\n' "\$PWD" "\${RESTIC_REPOSITORY-}" "\${WS_RESTIC_INTENT+present}"; } >>"$WSM/work/calls"
target=; prev=; for a in "\$@"; do [ "\$prev" = --target ] && target=\$a; prev=\$a; done
case "\$(cat "$WSM/work/restic-mode" 2>/dev/null)" in
  tree) mkdir -p "\$target/d/e" && printf x >"\$target/d/f" && chmod 444 "\$target/d/f" && chmod 555 "\$target/d" ;;
  workload) trap 'echo ws-manual-0118: cleaned up; : >"$WSM/work/ctrlc-cleanup"; exit 3' INT
            echo ws-manual-0118: waiting; sleep 20 & wait; exit 0 ;;
esac
exit 0
EOF
  cat >"$WSM/tools/process-compose" <<EOF
#!/bin/sh
{ printf 'process-compose:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n  cwd [%s]\n' "\$PWD"; } >>"$WSM/work/calls"
exit 0
EOF
  cat >"$WSM/bin/rr" <<EOF
#!/bin/sh
{ printf 'rr:'; for a in "\$@"; do printf ' [%s]' "\$a"; done; printf '\n'; [ -n "\${_RR_TRACE_DIR-}" ] && printf '  trace store [%s] mode %s\n' "\$_RR_TRACE_DIR" "\$(stat -c %a "\$_RR_TRACE_DIR")"; } >>"$WSM/work/calls"
trace=; prev=; for a in "\$@"; do [ "\$prev" = -o ] && trace=\$a; prev=\$a; done
[ "\$1" = record ] && [ -n "\$trace" ] && mkdir -p "\$trace" && printf 'a stand-in trace\n' >"\$trace/data"
exit 0
EOF
  chmod 755 "$WSM/bin/mise" "$WSM/tools/restic" "$WSM/tools/process-compose" "$WSM/bin/rr" || { echo "STOP: chmod failed"; return 1; }
  cd -- "$WSM/work" && [ "$(pwd -P)" = "$WSM/work" ] || { echo "STOP: could not change to $WSM/work"; return 1; }
  [ "$(wsm_ids)" = "$WSM_IDS" ] || { echo "STOP: the scratch directory changed during setup"; return 1; }
  export HOME=$WSM/home WS_STATE_DIR=$WSM/state WS_CONFIG_DIR=$WSM/cfg TMPDIR=$WSM/tmp PATH=$WSM/bin:/usr/bin:/bin
  WSM_OK=1
  wsm_ready && echo "ready: scratch $WSM" || { WSM_OK=0; echo "STOP: setup did not hold; exit this shell"; return 1; }
}
```

### 1. Set up (F)

```bash
wsm_setup
```

Expect `binary: ws 0.1.18 (…)`, the two production fingerprints, then `ready: …`. Anything
else ends with `STOP`: run `exit`, and nothing has been changed.

### 2. Backup configuration and arguments (F)(P)

```bash
wsm_ready && { VISUAL=cat "$WSB" backup config; echo "exit: $?"; }
wsm_ready && { mkdir -p -- "$WSM/work/notes dir" "$WSM/work/-dash" && printf '%s\n' "repository = \"$WSM/sentinel-repository\"" "paths = [\"$WSM/work/notes dir\", \"$WSM/work/-dash\"]" 'exclude = ["a b", "--not-an-option"]' >"$WSM/cfg/backup.toml" && "$WSB" backup run --dry-run; echo "exit: $?"; wsm_calls; }
```

Expect: the template shown (it was written into the scratch configuration, which had none),
`exit: 0`; then `exit: 0` and three calls: `mise: [-C] [<scratch>/home] [which] [--tool]
[restic] [restic]`; `mise: … [exec] [restic] [--] [<ws>] [_restic] [<scratch>/tools/restic]
[backup] [--dry-run] …`; and `restic: [backup] [--dry-run] [--exclude] [a b] [--exclude]
[--not-an-option] [--] [<scratch>/work/notes dir] [<scratch>/work/-dash]`, word for word, with
`RESTIC_REPOSITORY [<scratch>/sentinel-repository]` and `WS_RESTIC_INTENT` empty (taken out
before restic). The repository is in no argument.

### 3. Two repository sources refused (P)

```bash
wsm_ready && { RESTIC_REPOSITORY=sentinel-env-repository "$WSB" backup snapshots; echo "exit: $?"; wsm_calls; }
```

Expect `ws: a repository is named in more than one place (repository in … and
RESTIC_REPOSITORY): …`, `exit: 2`, no value shown, and no call at all (nothing was started).

### 4. mise changing the repository refused (F)(P)

```bash
wsm_ready && { printf 'RESTIC_REPOSITORY=sentinel-changed-by-mise\n' >"$WSM/work/mise-env" && "$WSB" backup snapshots; echo "exit: $?"; wsm_calls; rm -- "$WSM/work/mise-env"; }
```

Expect `ws: restic would be given another value of RESTIC_REPOSITORY than ws chose: it was
changed after ws chose it (mise sets its configured environment in between): restic was not
started`, `exit: 2`, and only the two `mise:` calls (no `restic:` line). No value is shown.

### 5. Restore targets (F)(P)

```bash
wsm_ready && { mkdir -p -- "$WSM/work/full" "$WSM/work/empty" && : >"$WSM/work/full/x" && ln -sfn -- "$WSM/work/empty" "$WSM/work/link"; for t in "$WSM/work/link" "$WSM/work/link/" "$WSM/work/full" "$WSM/work/no/such"; do "$WSB" backup restore latest --target "$t"; echo "exit: $?"; done; wsm_calls; }
wsm_ready && { "$WSB" backup restore latest --target "$WSM/work/new"; echo "exit: $?"; stat -c 'made: %n %a' -- "$WSM/work/new"; wsm_calls; }
```

Expect four refusals, each `exit: 2` (a link, with and without the trailing separator; a
directory with something in it; a target whose parent is absent) and no call; then `Restoring
into <scratch>/work/new`, `exit: 0`, `made: … 700`, and `restic: [restore] [--target]
[<scratch>/work/new] [--overwrite] [never] [--verify] [--] [latest]`.

### 6. The verify drill's own directory, filled and removed (F)(P)

```bash
wsm_ready && { printf 'tree\n' >"$WSM/work/restic-mode" && "$WSB" backup verify; echo "exit: $?"; : >"$WSM/work/restic-mode"; wsm_calls; ls -A -- "$WSM/tmp"; echo "(nothing listed above: the drill's directory is gone)"; }
```

Expect `Restore check passed; temporary restored files removed.`, `exit: 0`, a `restic:` call
whose `--target` is a `ws-restore-check-…` directory under `<scratch>/tmp`, and nothing left in
`<scratch>/tmp` (the stand-in left a read-only file in a read-only directory there).

### 7. Ctrl-C during a bounded workload (F)(P)

```bash
wsm_ready && { printf 'workload\n' >"$WSM/work/restic-mode" && "$WSB" backup verify; echo "exit: $?"; : >"$WSM/work/restic-mode"; }
```

When `ws-manual-0118: waiting` appears, press **Ctrl-C** once. Then:

```bash
wsm_ready && { wsm_calls >/dev/null; ls -A -- "$WSM/tmp"; [ -f "$WSM/work/ctrlc-cleanup" ] && echo "the workload's own handler ran" || echo "the workload's handler did not run"; }
```

**Required**: `ws` waits for the workload and is not forced to end it; there is no `Restore
check passed`; nothing is left in `<scratch>/tmp`. **Depends on the workload**: if its handler
ran, `ws-manual-0118: cleaned up` appears and `exit: 3` (its own status, kept); if it did not
run, `exit: 130`. The workload ends by itself within 20 seconds whatever happens.

### 8. Services: identity, socket, log, exact words (F)(P)

```bash
wsm_ready && { mkdir -p -- "$WSM/work/proj" && cd -- "$WSM/work/proj" && echo "expected key: $(printf %s "$PWD" | sha256sum | cut -c1-12)"; "$WSB" services; echo "exit: $?"; "$WSB" services process restart 'a b' -- -x; echo "exit: $?"; wsm_calls; cd -- "$WSM/work"; }
```

Expect the key, then `exit: 0` twice and two `process-compose:` calls, each in
`cwd [<scratch>/work/proj]`: `[--use-uds] [--unix-socket] [<scratch>/state/services/<key>.sock]
[--log-file] [<scratch>/state/services/<key>.log] [up]`, then the same connection and
`[process] [restart] [a b] [--] [-x]`, word for word.

### 9. Debug: record, replay, check (F)(P)

```bash
wsm_ready && { "$WSB" debug record -- prog 'a b' --flag; echo "exit: $?"; "$WSB" debug replay -- -a; echo "exit: $?"; "$WSB" debug check; echo "exit: $?"; wsm_calls; ls -A -- "$WSM/tmp"; echo "(nothing listed above: the check's store is gone)"; }
```

Expect `rr: [record] [prog] [a b] [--flag]`, `rr: [replay] [-a]`, then the check's banner,
`rr: [record] [-o] [<scratch>/tmp/ws-rr-check-…/trace] [/usr/bin/true]` with `trace store [<the
same ws-rr-check-… directory>] mode 700`, and `rr: [replay] [-a] [<the same trace>]`; three
times `exit: 0`; nothing left in `<scratch>/tmp`.

### 10. Production state and configuration are as they were

```bash
wsm_ready && { a=$(wsm_fp "$WSM_PROD_STATE"); b=$(wsm_fp "$WSM_PROD_CFG"); echo "state:  before $WSM_FP_STATE, after $a"; echo "config: before $WSM_FP_CFG, after $b"; if [ "$a" = "$WSM_FP_STATE" ] && [ "$b" = "$WSM_FP_CFG" ]; then echo "production unchanged"; else echo "NOT shown to be unchanged"; fi; }
```

(Anything you ran elsewhere meanwhile with your own `ws` changes them legitimately.)

### 11. Clean up, then leave the child shell

Paste, then run `wsm_cleanup`:

```bash
wsm_cleanup() {
  local now f d kept=0
  cd -- / || return 1
  [ -n "${WSM_IDS-}" ] && now=$(wsm_ids) && [ "$now" = "$WSM_IDS" ] ||
    { echo "REFUSED: the scratch directory is not what setup made (or is a link)"; return 1; }
  if pgrep -f -- "$WSM/" >/dev/null; then echo "a stand-in is still running; wait, then try again:"; pgrep -af -- "$WSM/"; return 1; fi
  for f in bin/mise bin/rr tools/restic tools/process-compose cfg/backup.toml work/calls work/restic-mode work/ctrlc-cleanup work/full/x work/link; do
    [ -e "$WSM/$f" ] || [ -L "$WSM/$f" ] || continue
    if { [ -f "$WSM/$f" ] && [ ! -L "$WSM/$f" ]; } || { [ "$f" = work/link ] && [ -L "$WSM/$f" ]; }; then rm -- "$WSM/$f"; else echo "kept, unexpected: $WSM/$f"; kept=1; fi
  done
  for d in "work/notes dir" work/-dash work/full work/empty work/new work/proj state/services work bin tools state cfg home tmp; do
    [ -e "$WSM/$d" ] || continue
    rmdir -- "$WSM/$d" 2>/dev/null || { echo "kept (not empty): $WSM/$d"; kept=1; }
  done
  rmdir -- "$WSM" 2>/dev/null || { echo "kept (not empty): $WSM"; kept=1; }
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

In that child shell, paste this block (it defines helpers and sets nothing up yet; the C#
source is the stand-in, built in step 1 by Windows PowerShell 5.1, whose `Add-Type` is the one
that writes a console program):

```powershell
Set-PSReadLineOption -HistorySaveStyle SaveNothing      # this child shell keeps no history file (this session only)
$WSB = "$env:LOCALAPPDATA\workstation\bin\ws.exe"       # the active ws, by its absolute path
$wsmOk = $false; $WSM = $null; $wsmIds = $null; $wsmPy = $null
# The production directories, by ws's own rules, before anything is changed.
$wsmProdState = if ($env:WS_STATE_DIR) { $env:WS_STATE_DIR } else { Join-Path $(if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { "$env:USERPROFILE\AppData\Local" }) 'workstation' }
$wsmProdCfg = if ($env:WS_CONFIG_DIR) { $env:WS_CONFIG_DIR } else { "$env:USERPROFILE\.config\workstation" }
$wsmSource = @'
using System; using System.Diagnostics; using System.IO; using System.Text; using System.Threading;
public static class Standin {
  static string Root() { return Path.GetDirectoryName(Path.GetDirectoryName(System.Reflection.Assembly.GetEntryAssembly().Location)); }
  static void Note(string root, string line) { File.AppendAllText(Path.Combine(root, "work", "calls"), line + "\n", new UTF8Encoding(false)); }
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
    if (name == "restic") sb.Append("\n  RESTIC_REPOSITORY [" + Environment.GetEnvironmentVariable("RESTIC_REPOSITORY") + "] WS_RESTIC_INTENT " + (Environment.GetEnvironmentVariable("WS_RESTIC_INTENT") == null ? "" : "present"));
    if (name == "process-compose") sb.Append("\n  cwd [" + Environment.CurrentDirectory + "]");
    Note(root, sb.ToString());
    if (name == "mise") {
      int i = (args.Length > 1 && args[0] == "-C") ? 2 : 0;
      if (i < args.Length && args[i] == "which") { Console.WriteLine(Path.Combine(root, "tools", "restic.exe")); return 0; }
      if (i < args.Length && args[i] == "exec") {
        Console.CancelKeyPress += (s, e) => { e.Cancel = true; };   // as mise does: Ctrl-C is the program's
        int dd = Array.IndexOf(args, "--", i); if (dd < 0 || dd + 1 >= args.Length) return 2;
        var psi = new ProcessStartInfo(); psi.UseShellExecute = false;
        psi.EnvironmentVariables["PATH"] = Path.Combine(root, "tools") + ";" + Environment.GetEnvironmentVariable("PATH");
        string envFile = Path.Combine(root, "work", "mise-env");
        if (File.Exists(envFile)) foreach (var l in File.ReadAllLines(envFile)) { int eq = l.IndexOf('='); if (eq > 0) psi.EnvironmentVariables[l.Substring(0, eq)] = l.Substring(eq + 1); }
        string prog = args[dd + 1];
        if (!Path.IsPathRooted(prog)) prog = Path.Combine(root, "tools", prog + ".exe");
        psi.FileName = prog; var w = new StringBuilder();
        for (int k = dd + 2; k < args.Length; k++) { if (w.Length > 0) w.Append(' '); w.Append(Q(args[k])); }
        psi.Arguments = w.ToString();
        using (var p = Process.Start(psi)) { p.WaitForExit(); return p.ExitCode; }
      }
      return 0;
    }
    if (name == "restic") {
      string mode = File.Exists(Path.Combine(root, "work", "restic-mode")) ? File.ReadAllText(Path.Combine(root, "work", "restic-mode")).Trim() : "";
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
function wsm-ids {   # volume, file id and creation time of the root and its parts (by the pinned Python's lstat), or $null if any is missing, not a directory, or a reparse point
    if (-not $WSM -or -not $wsmPy) { return $null }
    $ids = (& $wsmPy -I -c $wsmIdCode $WSM "$WSM\bin" "$WSM\tools" "$WSM\state" "$WSM\cfg" "$WSM\work" "$WSM\home" "$WSM\tmp" | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $ids) { return $null }
    return $ids
}
function wsm-ready {   # exactly one Boolean; the diagnostic goes to the host, never to the output
    $now = wsm-ids
    $leak = @(Get-ChildItem Env: | Where-Object { $_.Name -match '^(RESTIC_|MISE_)' -or $_.Name -eq 'PC_PORT_NUM' })
    $ok = [bool]($wsmOk -and $WSM -and $wsmIds -and $now -and $now -eq $wsmIds -and
        $env:USERPROFILE -eq "$WSM\home" -and $env:WS_STATE_DIR -eq "$WSM\state" -and $env:WS_CONFIG_DIR -eq "$WSM\cfg" -and
        $env:TEMP -eq "$WSM\tmp" -and $env:TMP -eq "$WSM\tmp" -and $env:PATH -eq "$WSM\bin;$env:SystemRoot\System32" -and
        (Get-Command mise -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source -eq "$WSM\bin\mise.exe" -and
        -not (Get-Command restic, process-compose -CommandType Application -ErrorAction SilentlyContinue) -and $leak.Count -eq 0)
    if (-not $ok) { Write-Host 'STOP: the scratch setup is not in place; exit this shell' }
    return $ok
}
function wsm-fp([string]$dir) {   # a read-only fingerprint: every entry's relative path and attributes, and each file's hash
    if (-not (Test-Path -LiteralPath $dir)) { return "absent: $dir" }
    $i = Get-Item -LiteralPath $dir -Force
    if (-not $i.PSIsContainer -or ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return "NOT COLLECTED: not a plain directory: $dir" }
    try {
        $rows = Get-ChildItem -LiteralPath $dir -Recurse -Force -Attributes !ReparsePoint -ErrorAction Stop | Sort-Object FullName | ForEach-Object {
            $rel = $_.FullName.Substring($dir.Length)
            if ($_.PSIsContainer) { "d $rel $($_.Attributes)" } else { "f $rel $($_.Attributes) $((Get-FileHash -LiteralPath $_.FullName -ErrorAction Stop).Hash)" } }
    } catch { return "NOT COLLECTED: something in $dir could not be read: $_" }
    $hex = -join ([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes(($rows -join "`n"))) | ForEach-Object { $_.ToString('x2') })
    return $hex.Substring(0, 24)
}
function wsm-calls { $f = "$WSM\work\calls"; if (Test-Path -LiteralPath $f) { Get-Content -LiteralPath $f -Encoding utf8; [IO.File]::WriteAllText($f, '') } }   # (F)
function wsm-setup {
    $script:wsmOk = $false; $script:wsmIds = $null
    $v = & $WSB --version
    if ($LASTEXITCODE -ne 0 -or $v -notlike 'ws 0.1.18 *') { "STOP: the active ws is not 0.1.18: $v"; return }
    "binary: $v"
    $script:wsmPy = (mise -C $env:USERPROFILE which python | Out-String).Trim()
    if (-not $wsmPy -or -not (Test-Path -LiteralPath $wsmPy -PathType Leaf)) { "STOP: the pinned Python was not found: $wsmPy"; return }
    & $wsmPy -I -c 'import sys; assert sys.version_info >= (3, 12)'
    if ($LASTEXITCODE -ne 0) { "STOP: the pinned Python does not run: $wsmPy"; return }
    $script:wsmFpState = wsm-fp $wsmProdState; $script:wsmFpCfg = wsm-fp $wsmProdCfg
    if ($wsmFpState -like 'NOT COLLECTED*' -or $wsmFpCfg -like 'NOT COLLECTED*') { "STOP: the production state or configuration could not be fingerprinted"; return }
    "production state $wsmProdState`: $wsmFpState"; "production configuration $wsmProdCfg`: $wsmFpCfg"
    $script:WSM = Join-Path $env:TEMP ('ws-manual-0118-' + [guid]::NewGuid().ToString('N'))
    try {
        $made = New-Item -ItemType Directory -Path $WSM -ErrorAction Stop
        if ($made.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $WSM -Force).Count -ne 0) { "STOP: $WSM is not a new, empty, plain directory"; return }
        New-Item -ItemType Directory -Path "$WSM\bin", "$WSM\tools", "$WSM\state", "$WSM\cfg", "$WSM\work", "$WSM\home", "$WSM\tmp" -ErrorAction Stop | Out-Null   # (F)
        $script:wsmIds = wsm-ids
        if (-not $wsmIds) { 'STOP: a part is not a plain directory'; return }
        [IO.File]::WriteAllText("$WSM\work\standin.cs", $wsmSource)                                                                                          # (F)
        $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $keep = $env:PSModulePath
        try { $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
              $said = & $ps51 -NoProfile -NonInteractive -Command "Add-Type -Path '$WSM\work\standin.cs' -OutputAssembly '$WSM\work\standin.exe' -OutputType ConsoleApplication" 2>&1 }
        finally { $env:PSModulePath = $keep }
        if (-not (Test-Path -LiteralPath "$WSM\work\standin.exe")) { "STOP: the stand-in was not built: $said"; return }
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\bin\mise.exe" -ErrorAction Stop
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\tools\restic.exe" -ErrorAction Stop
        Copy-Item -LiteralPath "$WSM\work\standin.exe" -Destination "$WSM\tools\process-compose.exe" -ErrorAction Stop
        Set-Location -LiteralPath "$WSM\work" -ErrorAction Stop
    } catch { "STOP: $_"; return }
    if ((wsm-ids) -ne $wsmIds) { 'STOP: the scratch directory changed during setup'; return }
    foreach ($n in @(Get-ChildItem Env: | Where-Object { $_.Name -match '^(RESTIC_|MISE_)' -or $_.Name -eq 'PC_PORT_NUM' } | ForEach-Object Name)) { Remove-Item -LiteralPath "Env:\$n" }
    $env:USERPROFILE = "$WSM\home"; $env:WS_STATE_DIR = "$WSM\state"; $env:WS_CONFIG_DIR = "$WSM\cfg"
    $env:TEMP = "$WSM\tmp"; $env:TMP = "$WSM\tmp"; $env:PATH = "$WSM\bin;$env:SystemRoot\System32"
    $script:wsmOk = $true
    if (wsm-ready) { "ready: scratch $WSM" } else { $script:wsmOk = $false; 'STOP: setup did not hold; exit this shell' }
}
```

### 1. Set up (F)

```powershell
wsm-setup
```

Expect the binary, the two production fingerprints, then `ready: …`. Anything else ends with
`STOP`: run `exit`.

### 2. Backup configuration and arguments (F)(P)

```powershell
if (wsm-ready) { $env:VISUAL = "$env:SystemRoot\System32\cmd.exe /d /c type"; & $WSB backup config; "exit: $LASTEXITCODE"; Remove-Item Env:\VISUAL }
if (wsm-ready) { New-Item -ItemType Directory -Force "$WSM\work\notes dir" | Out-Null; [IO.File]::WriteAllText("$WSM\cfg\backup.toml", "repository = '$WSM\sentinel-repository'`npaths = ['$WSM\work\notes dir']`nexclude = ['a b', '--not-an-option']`n"); & $WSB backup run --dry-run; "exit: $LASTEXITCODE"; wsm-calls }
```

Expect the template shown and `exit: 0`; then `exit: 0`, the two `mise:` calls (`which --tool
restic restic`, then `exec restic -- <ws> _restic <scratch>\tools\restic.exe backup …`) and
`restic: [backup] [--dry-run] [--exclude] [a b] [--exclude] [--not-an-option] [--] [<scratch>\work\notes dir]`
word for word, with `RESTIC_REPOSITORY [<scratch>\sentinel-repository]` and `WS_RESTIC_INTENT`
empty. The repository is in no argument.

### 3. Two repository sources refused (P)

```powershell
if (wsm-ready) { $env:RESTIC_REPOSITORY = 'sentinel-env-repository'; & $WSB backup snapshots; "exit: $LASTEXITCODE"; Remove-Item Env:\RESTIC_REPOSITORY; wsm-calls }
```

Expect the refusal naming `repository in …` and `RESTIC_REPOSITORY` (no value), `exit: 2`, no
call. (The variable is removed again at once; `wsm-ready` would refuse every later step if not.)

### 4. mise changing the repository refused (F)(P)

```powershell
if (wsm-ready) { [IO.File]::WriteAllText("$WSM\work\mise-env", "RESTIC_REPOSITORY=sentinel-changed-by-mise`n"); & $WSB backup snapshots; "exit: $LASTEXITCODE"; wsm-calls; [IO.File]::Delete("$WSM\work\mise-env") }
```

Expect `ws: restic would be given another value of RESTIC_REPOSITORY than ws chose: … restic was
not started`, `exit: 2`, only the two `mise:` calls, no value shown.

### 5. Restore targets (F)(P)

```powershell
if (wsm-ready) { New-Item -ItemType Directory -Force "$WSM\work\full", "$WSM\work\empty" | Out-Null; [IO.File]::WriteAllText("$WSM\work\full\x", ''); cmd /d /c mklink /J "$WSM\work\junction" "$WSM\work\empty" | Out-Null; foreach ($t in "$WSM\work\junction", "$WSM\work\junction\", "\\?\$WSM\work\new2", "$WSM\work\full", "$WSM\work\no\such") { & $WSB backup restore latest --target $t; "exit: $LASTEXITCODE" }; wsm-calls }
if (wsm-ready) { & $WSB backup restore latest --target "$WSM\work\new"; "exit: $LASTEXITCODE"; "made: $(Test-Path -LiteralPath "$WSM\work\new" -PathType Container)"; wsm-calls }
```

Expect five refusals, each `exit: 2` (a junction, with and without the trailing separator; an
extended form; a directory with something in it; a target whose parent is absent) and no call;
then `Restoring into …\work\new`, `exit: 0`, `made: True`, and `restic: [restore] [--target]
[…\work\new] [--overwrite] [never] [--verify] [--] [latest]`.

### 6. The verify drill's own directory, filled and removed (F)(P)

```powershell
if (wsm-ready) { [IO.File]::WriteAllText("$WSM\work\restic-mode", 'tree'); & $WSB backup verify; "exit: $LASTEXITCODE"; [IO.File]::WriteAllText("$WSM\work\restic-mode", ''); wsm-calls; "left in tmp: $(@(Get-ChildItem -LiteralPath "$WSM\tmp" -Force).Count)" }
```

Expect `Restore check passed; temporary restored files removed.`, `exit: 0`, a `restic:` call
whose `--target` is a `ws-restore-check-…` directory under `<scratch>\tmp`, and `left in tmp: 0`
(the stand-in left a read-only file there).

### 7. Ctrl-C in your own console (F)(P)

```powershell
if (wsm-ready) { [IO.File]::WriteAllText("$WSM\work\restic-mode", 'workload'); & $WSB backup verify }
```

When `ws-manual-0118: waiting` appears, press **Ctrl-C** once. At the very next prompt:

```powershell
$rc = $LASTEXITCODE; "exit: $rc"; if (wsm-ready) { [IO.File]::WriteAllText("$WSM\work\restic-mode", ''); $null = wsm-calls; "left in tmp: $(@(Get-ChildItem -LiteralPath "$WSM\tmp" -Force).Count)"; if (Test-Path -LiteralPath "$WSM\work\ctrlc-cleanup") { "the workload's own handler ran" } else { "the workload's handler did not run" } }
```

**Required**: `ws` waits for the workload (the stand-in mise, as mise does, leaves Ctrl-C to the
program), there is no `Restore check passed`, and `left in tmp: 0`. **Depends on the workload**:
if its handler ran, `ws-manual-0118: cleaned up` appears and the status is 3 (its own, kept);
otherwise 130. The workload ends by itself within 20 seconds whatever happens.

### 8. Services: identity, port, log, exact words (F)(P)

```powershell
if (wsm-ready) { New-Item -ItemType Directory -Force "$WSM\work\proj" | Out-Null; Set-Location -LiteralPath "$WSM\work\proj"; & $WSB services; "exit: $LASTEXITCODE"; & $WSB services process restart 'a b' -- -x; "exit: $LASTEXITCODE"; wsm-calls; Set-Location -LiteralPath "$WSM\work" }
```

Expect `exit: 0` twice and two `process-compose:` calls in `cwd […\work\proj]`: `[--port] [<the
project's port, 20000 to 49999>] [--log-file] [<scratch>\state\services\<key>.log] [up]`, then
the same port and log and `[process] [restart] [a b] [--] [-x]`, word for word.

### 9. Debug is refused on Windows (P)

```powershell
if (wsm-ready) { & $WSB debug check; "exit: $LASTEXITCODE"; & $WSB debug record -- x; "exit: $LASTEXITCODE"; wsm-calls }
```

Expect `ws: rr requires Linux; run ws debug on a Linux host` and `exit: 2`, twice, and no call.

### 10. Production state and configuration are as they were

```powershell
if (wsm-ready) { $a = wsm-fp $wsmProdState; $b = wsm-fp $wsmProdCfg; "state:  before $wsmFpState, after $a"; "config: before $wsmFpCfg, after $b"; if ($a -eq $wsmFpState -and $b -eq $wsmFpCfg) { 'production unchanged' } else { 'NOT shown to be unchanged' } }
```

### 11. Clean up, then leave the child shell

Paste, then run `wsm-cleanup`:

```powershell
function wsm-cleanup {
    Set-Location -LiteralPath $env:SystemRoot
    if (-not $wsmIds -or (wsm-ids) -ne $wsmIds) { 'REFUSED: the scratch directory is not what setup made (or is a reparse point)'; return }
    $running = @(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($WSM) })
    if ($running) { 'a stand-in is still running; wait, then try again:'; $running | ForEach-Object { "  $($_.ProcessId) $($_.CommandLine)" }; return }
    $kept = $false
    $j = Get-Item -LiteralPath "$WSM\work\junction" -Force -ErrorAction SilentlyContinue
    if ($j) { if ($j.Attributes -band [IO.FileAttributes]::ReparsePoint) { [IO.Directory]::Delete($j.FullName, $false) } else { "kept, unexpected: $($j.FullName)"; $kept = $true } }
    foreach ($f in 'bin\mise.exe', 'tools\restic.exe', 'tools\process-compose.exe', 'work\standin.cs', 'work\standin.exe', 'cfg\backup.toml', 'work\calls', 'work\restic-mode', 'work\ctrlc-cleanup', 'work\full\x') {
        $p = "$WSM\$f"; $i = Get-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
        if (-not $i) { continue }
        if (-not $i.PSIsContainer -and -not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) { [IO.File]::Delete($p) } else { "kept, unexpected: $p"; $kept = $true }
    }
    foreach ($d in 'work\notes dir', 'work\full', 'work\empty', 'work\new', 'work\proj', 'state\services', 'work', 'bin', 'tools', 'state', 'cfg', 'home', 'tmp', '') {
        $p = if ($d) { "$WSM\$d" } else { $WSM }
        if (-not (Test-Path -LiteralPath $p)) { continue }
        try { [IO.Directory]::Delete($p, $false) } catch { "kept (not empty): $p"; $kept = $true }
    }
    if ($kept) { 'left in place for you to look at: see above' } else { 'removed everything this list made' }
}
```

Then:

```powershell
exit
```

Leaving the child shell restores your shell whether or not the cleanup could finish.
