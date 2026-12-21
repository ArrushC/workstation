#!/usr/bin/env bash
# test-config-nu.sh: the Windows Nushell config's own behaviour, run on Linux with the
# pinned nu and stubs on PATH: an alias completes as its whole expansion, Tab's menu grows
# to the terminal's width, wse/wsd/wss are defs (tracked-target completion, wss as a table,
# arguments passed through), wsa is ws apply, fssh follows ~/.ssh/config's Include lines
# (in zsh and bash too), the command-not-found hook asks mise, no transient prompt, and the
# history and timestamp settings.
# shellcheck disable=SC2016,SC2088  # nu code in single quotes; ~/... are mise target strings
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# Nothing of the caller's may lead nu, the stand-ins or the binary out of the scratch directory
# below, or into a session of the caller's: where ws keeps its state and reads its preferences
# (WS_*, XDG_*: unset, both are under the scratch home), where nu keeps its own files, the
# multiplexer, terminal or editor the caller is in, a pager, a startup file. The same names as the
# Python suite's (tests/ws/helpers.py UNSET and UNSET_PREFIXES). WS_BIN, the binary to test, is
# this script's input.
while IFS= read -r v; do
  case $v in
  WS_BIN) ;;
  WS_* | XDG_* | HC_* | ZELLIJ* | RESTIC_* | PC_* | RR_* | _RR_* | PUEUE_* | LESS* | BAT_* | GLOW_*) unset "$v" ;;
  esac
done < <(compgen -e)
unset _ZO_DATA_DIR WEZTERM_PANE WT_SESSION PROJECT_ROOT EDITOR VISUAL LD_LIBRARY_PATH LD_PRELOAD \
  FZF_DEFAULT_OPTS FZF_DEFAULT_OPTS_FILE FZF_DEFAULT_COMMAND PAGER MANPAGER GIT_PAGER SYSTEMD_PAGER \
  BATPIPE GLAMOUR_STYLE BASH_ENV ENV CDPATH PYTHONPATH PYTHONHOME PYTHONSTARTUP
if ! command -v nu >/dev/null 2>&1; then
  echo "nu not installed: skipped (CI's templates job installs the pinned nu)"
  exit 0
fi
NU="$(command -v nu)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
BIN="$T/bin"
HOMEDIR="$T/home"
CFG="$T/config.nu"
LOG="$T/calls.log"
mkdir -p "$BIN" "$HOMEDIR/.ssh"
pass=0
fail=0

# The template's only tera tags are in its header comment.
sed 's/{{[^}]*}}//g' "$ROOT/dotfiles/windows/AppData/Roaming/nushell/config.nu.tera" >"$CFG"

# mise: `dot status --json` prints the fixture; `which` answers from MISE_WHICH_*;
# anything else echoes its arguments. The fixture is a status the ws binary can read (each
# entry has its source, and the sources exist): one file in step, one the repo has and this
# home does not yet, which an apply writes without asking.
mkdir -p "$T/src"
printf 'one\n' >"$T/src/gitconfig"
printf 'one\n' >"$HOMEDIR/.gitconfig"
printf 'two\n' >"$T/src/zshrc"
cat >"$T/status.json" <<JSON
{
  "files": [
    { "target": "~/.gitconfig", "source": "$T/src/gitconfig", "mode": "copy", "state": "applied", "origin": { "config_root": "/h" } },
    { "target": "~/.zshrc", "source": "$T/src/zshrc", "mode": "copy", "state": "differs", "origin": { "config_root": "/h" } }
  ],
  "edits": [],
  "history": []
}
JSON
cat >"$BIN/mise" <<EOF
#!/usr/bin/env bash
echo "mise \$*" >>"$LOG"
case " \$* " in
  *" dot status --json "*) cat "$T/status.json" ;;
  *" which "*) printf '%s' "\${MISE_WHICH_OUT:-}"; printf '%s' "\${MISE_WHICH_ERR:-}" >&2; exit "\${MISE_WHICH_RC:-0}" ;;
  *" bootstrap "*) echo "mise \$*"; exit "\${MISE_BOOTSTRAP_RC:-0}" ;;
  *) echo "mise \$*" ;;
esac
EOF
# carapace: one completion whose value is the argument list it was given.
cat >"$BIN/carapace" <<'EOF'
#!/usr/bin/env bash
printf '[{"value":"%s"}]\n' "$*"
EOF
# fzf: "picks" every candidate, sorted and comma-joined; ssh prints what it was asked to reach.
cat >"$BIN/fzf" <<'EOF'
#!/usr/bin/env bash
sort | paste -sd, -
EOF
cat >"$BIN/ssh" <<'EOF'
#!/usr/bin/env bash
echo "ssh:$*"
EOF
chmod +x "$BIN"/*

write_ssh_config() {
  cat >"$HOMEDIR/.ssh/config" <<'EOF'
Include config.local
Host *
  User someone
Host zeta
  HostName zeta.example
Host sp?am
EOF
  cat >"$HOMEDIR/.ssh/config.local" <<'EOF'
Host alpha beta
  HostName alpha.example
Host !neg
EOF
}
write_ssh_config

# run_nu <nu code>: sources the rendered config.nu, then runs the code.
# NU_PRELUDE, when set, runs first (a def there shadows a builtin the config calls).
# LOCALAPPDATA is where config.nu looks for this PC's active ws (workstation\bin\ws.exe).
export LOCALAPPDATA="$T/local app data"
run_nu() {
  OUT="$(cd "$T" && PATH="$BIN:/usr/bin:/bin" HOME="$HOMEDIR" USERPROFILE="$HOMEDIR" \
    "$NU" --no-config-file --commands "${NU_PRELUDE:-}source '$CFG'; $1" 2>&1)"
  RC=$?
}
check() {
  local name="$1"
  shift
  if "$@"; then
    printf '  \033[0;32mPASS\033[0m %s\n' "$name"
    pass=$((pass + 1))
  else
    printf '  \033[0;31mFAIL\033[0m %s\n' "$name"
    printf '%s\n' "$OUT" | sed 's/^/      /'
    fail=$((fail + 1))
  fi
}
has() { [ "$RC" -eq 0 ] && [[ "$OUT" == *"$1"* ]]; }
said() { [[ "$OUT" == *"$1"* ]]; } # whatever the exit status
is_rc() { [ "$RC" -eq "$1" ]; }
is() { [ "$RC" -eq 0 ] && [ "$OUT" = "$1" ]; }

echo "test-config-nu: $CFG"

echo "-- isolation"
run_nu '$env | columns | where {|c| ($c | str starts-with "XDG_") or ($c | str starts-with "HC_") or ($c | str starts-with "ZELLIJ") or (($c | str starts-with "WS_") and $c != "WS_BIN") } | str join ","'
check "nothing of the caller's that could lead out of the scratch directory reaches nu" is ""

echo "-- completion"
run_nu 'do $env.config.completions.external.completer ["gco" "ma"] | get value.0'
check "an alias completes as its whole expansion (gco ma -> git checkout ma)" is "git nushell git checkout ma"
run_nu 'alias gx = git.exe log; do $env.config.completions.external.completer ["gx" ""] | get value.0'
check "the expansion's first word loses its .exe" is "git nushell git log "
run_nu 'do $env.config.completions.external.completer ["git" "sta"] | get value.0'
check "a plain command is passed as typed" is "git nushell git sta"
# The menu-width hook, picked out by its source; it reports the menu's limit after it runs.
MENU_HOOK='do --env ($env.config.hooks.pre_prompt | where {|h| view source $h | str contains max_completion_width } | first); $env.config.menus | where name == ide_completion_menu | get 0.type.max_completion_width'
NU_PRELUDE='def "term size" [] { {columns: 140, rows: 40} }; ' run_nu "$MENU_HOOK"
check "Tab's menu may grow to the terminal's width less a description's (140 -> 124)" is "124"
NU_PRELUDE='def "term size" [] { {columns: 30, rows: 40} }; ' run_nu "$MENU_HOOK"
check "...but never below 20 columns" is "20"

: >"$LOG"
run_nu 'wsh'
check "with no active ws, wsh says what is missing and how to get it" said "ws.exe is missing: mise -C ~ run update-windows puts it back"
check "...and returns 127" is_rc 127
run_nu 'wsa; print "not reached"'
check "...and so does wsa, stopping there" bash -c '[ "$1" -eq 127 ] && [[ "$2" == *"is missing"* ]] && [[ "$2" != *"not reached"* ]]' _ "$RC" "$OUT"
run_nu "ws-complete [ws re] | length"
check "...and completion offers nothing, quietly" is "0"
check "...and mise was asked for no interpreter" bash -c '! grep -q "which python" "$1"' _ "$LOG"

echo "-- ws (this PC's active ws: the ws binary when WS_BIN names one, else a stand-in)"
WSPY=""
for p in wpy python3; do
  if command -v "$p" >/dev/null 2>&1 && "$p" -c 'import tomllib' 2>/dev/null; then
    WSPY="$(command -v "$p")"
    break
  fi
done
if [ -n "$WSPY" ]; then
  mkdir -p "$HOMEDIR/.config" "$T/proj dir/.git"
  ln -sfn "$ROOT" "$HOMEDIR/.config/mise" # WORKSTATION_REPO, as on Windows
  # The active copy, where config.nu looks for it. With WS_BIN, a script that starts that
  # binary (never a link to it: nothing here may write through to the binary), with
  # WS_FORWARD_SCRIPT (from 0.2.0 only where the catalogue is, beside ws.py) and WS_PYTHON
  # (which no ws reads from 0.2.0; it stays set for an older binary). Without, a stand-in:
  # `open <words> <dir>` (the binary's own since 0.1.16, its Python gone) hands back a `cd`
  # to its last word the way the binary does (one line, `cd<TAB><dir>`, in the file WS_OUT
  # names), which is all the shell's own part of it needs; everything else is refused with
  # 127 (until stage 2.8a by this tree's ws.py, which served no command itself; nothing here
  # needs the Python now). The checks of what only the binary has (the dotfile commands,
  # completion, the cheatsheet, an open that is refused) are skipped and counted.
  mkdir -p "$LOCALAPPDATA/workstation/bin"
  # Either way it first records the arguments it was started with, each as [argument], when
  # WS_ARGS names a file: what Nushell's completion hands it is checked below.
  RECORD='if [ -n "${WS_ARGS:-}" ]; then for a in "$@"; do printf "[%s]" "$a" >>"$WS_ARGS"; done; echo >>"$WS_ARGS"; fi'
  if [ -n "${WS_BIN:-}" ]; then
    printf '#!/bin/sh\n%s\nWS_PYTHON="%s" WS_FORWARD_SCRIPT="%s/scripts/ws/ws.py" exec "%s" "$@"\n' "$RECORD" "$WSPY" "$ROOT" "$WS_BIN" >"$LOCALAPPDATA/workstation/bin/ws.exe"
  else
    printf '#!/bin/sh\n%s\nif [ "${1:-}" = open ]; then for last in "$@"; do :; done; printf "cd\\t%%s\\n" "$last" >"$WS_OUT"; exit 0; fi\necho "ws: no ws binary in this test (WS_BIN)" >&2\nexit 127\n' "$RECORD" >"$LOCALAPPDATA/workstation/bin/ws.exe"
  fi
  chmod +x "$LOCALAPPDATA/workstation/bin/ws.exe"
  : >"$LOG"

  echo "-- ws* commands"
  # `ws help` is the binary's alone since 0.1.13 (its Python was deleted): the stand-in
  # cannot print the cheatsheet, so these two need WS_BIN.
  if [ -n "${WS_BIN:-}" ]; then
    run_nu 'wsh'
    check "wsh prints the catalogue for Nushell (its per-machine override dir)" has 'nushell\autoload'
    check "...and no other shell's" bash -c '[[ "$1" != *".zshrc.local"* ]]' _ "$OUT"
  fi
  run_nu "ws open --cd '$T/proj dir'; pwd"
  check "ws open --cd changes Nushell's directory (def --env)" has "$T/proj dir"
  # An open that is refused leaves Nushell where it was (the real binary only: the
  # stand-in does not have these refusals).
  if [ -n "${WS_BIN:-}" ]; then
    run_nu "cd '$T/proj dir'; try { ws open no-such-project-anywhere --cd } catch { }; pwd"
    check "an open that matches nothing leaves Nushell where it was" has "$T/proj dir"
    check "...and says so" has "no project matches"
  fi
  # Completion is answered by the binary alone (its Python was deleted after 0.1.12): the
  # stand-in cannot answer it, so the checks of what is OFFERED
  # need WS_BIN (answered()). The checks of what ws is ASKED hold either way.
  answered() {
    if [ -n "${WS_BIN:-}" ]; then check "$@"; fi
  }
  run_nu "ws-complete [ws re]"
  answered "ws completes its subcommands" has "reconcile"

  echo "-- ws completion through Nushell's completion engine (nu --ide-complete)"
  # complete_at <line> [how many characters before its end the cursor is]: what the engine
  # offers for the line, after the rendered config, in OUT; what ws was started with in ASKED.
  complete_at() {
    printf "source '%s'\n%s" "$CFG" "$1" >"$T/ide.nu"
    : >"$T/ws.args"
    OUT="$(cd "$T" && WS_ARGS="$T/ws.args" PATH="$BIN:/usr/bin:/bin" HOME="$HOMEDIR" USERPROFILE="$HOMEDIR" \
      "$NU" --no-config-file --ide-complete "$(($(wc -c <"$T/ide.nu") - ${2:-0}))" "$T/ide.nu" 2>&1)"
    RC=$?
    ASKED="$(cat "$T/ws.args")"
  }
  asked() { [ "$ASKED" = "$1" ]; }
  complete_at 'ws re'
  check "a prefix reaches ws" asked '[complete][re]'
  answered "...and what ws prints is what is offered" has '["reconcile", "record", "resume"]'
  complete_at 'ws reconcile --'
  check "a flag is completed: ws is asked about a word beginning --" asked '[complete][reconcile][--]'
  answered "...and its flags are offered" has '"--list"'
  complete_at 'ws reconcile --l'
  check "...and a flag's prefix" asked '[complete][reconcile][--l]'
  complete_at 'ws open '
  check "after a space the last word is empty, and it is given" asked '[complete][open][]'
  complete_at 'ws open "proj dir" --'
  check "a quoted word reaches ws without its quotes" asked '[complete][open][proj dir][--]'
  complete_at "ws open 'proj dir' --"
  check "...single-quoted too" asked '[complete][open][proj dir][--]'
  complete_at 'ws edit ~/.g'
  check "a word beginning ~ reaches ws as typed" asked '[complete][edit][~/.g]'
  complete_at 'ws re --list' 7
  check "only what is before the cursor is given" asked '[complete][re]'
  complete_at 'ws  --list' 7
  check "...an empty word in a gap before a later word" asked '[complete][]'
  # Nushell hands a parenthesised argument over as three words. ws decides by the command
  # and by the word being completed, not by how many lie between, so what is offered is
  # what it would be for one word there.
  complete_at 'ws open (echo a) --'
  check "after a parenthesised argument ws gets it as three words" asked '[complete][open][(][echo][a][)][--]'
  PAREN="$OUT"
  complete_at 'ws open one --'
  answered "...and offers what it offers after a plain one" bash -c '[ -n "$1" ] && [ "$1" = "$2" ] && [[ "$1" == *"--"* ]]' _ "$PAREN" "$OUT"
  complete_at 'ws open (echo a) '
  PAREN="$OUT"
  complete_at 'ws open one '
  answered "...for an empty word too" bash -c '[ -n "$1" ] && [ "$1" = "$2" ]' _ "$PAREN" "$OUT"
  complete_at 'ws edit zz-no-such'
  answered "no candidate is an empty list, not an empty candidate" has '{"completions": []}'
  check "the config keeps no list of ws commands" bash -c '! sed -n "/^def ws-complete/,/^}/p" "$1" | grep -q -E "reconcile|resume|--backups"' _ "$CFG"
  if [ -n "${WS_BIN:-}" ]; then
    run_nu 'ws-targets | str join ","'
    check "ws-targets lists the tracked targets" is "~/.gitconfig,~/.zshrc"
    run_nu 'ws status | columns | str join ","'
    check "wss is a table of target, mode and state" is "target,mode,state"
    run_nu 'wss | where state == differs | get target.0'
    check "wss can be filtered by state" is "~/.zshrc"
    run_nu 'wss --foo'
    check "an argument to wss passes through to mise" has "dot status --foo"
    run_nu 'wse ~/.zshrc --apply'
    check "wse passes its arguments through" has "dot edit"
    check "wse passes mise's flags through" bash -c '[[ "$1" =~ dot\ edit\ .*\.zshrc\ --apply ]]' _ "$OUT"
    run_nu 'wsd'
    check "wsd with no argument diffs everything" has "dot diff"

    run_nu 'wsa --force-dotfiles'
    check "wsa is ws apply, which refuses a config root other than this home (exit 1)" \
      bash -c '[ "$1" -eq 1 ] && [[ "$2" == *"would apply the wrong checkout"* ]]' _ "$RC" "$OUT"
    sed "s|\"/h\"|\"$HOMEDIR\"|" "$T/status.json" >"$T/status.home.json" && mv "$T/status.json" "$T/status.h.json"
    cp "$T/status.home.json" "$T/status.json"
    : >"$LOG"
    run_nu 'wsa --force-dotfiles'
    check "...and otherwise applies, with wsa's flags" grep -q -- "bootstrap --only dotfiles --yes --force-dotfiles" "$LOG"
    ls "${TMPDIR:-/tmp}"/ws-out.* >"$T/ws-out.before" 2>/dev/null
    MISE_BOOTSTRAP_RC=4 run_nu 'wsa; print "not reached"'
    check "...exiting with mise's status when the apply fails, and stopping there" \
      bash -c '[ "$1" -eq 4 ] && [[ "$2" != *"not reached"* ]]' _ "$RC" "$OUT"
    ls "${TMPDIR:-/tmp}"/ws-out.* >"$T/ws-out.after" 2>/dev/null
    check "...and ws removes its WS_OUT file even then" cmp -s "$T/ws-out.before" "$T/ws-out.after"
    mv "$T/status.h.json" "$T/status.json"
  else
    echo "  (no ws binary (WS_BIN): the 11 checks of the dotfile commands, the 6 of what completion offers and the 2 of the cheatsheet are skipped; CI's ws-ci job runs them)"
  fi
  check "none of it asked mise for an interpreter (the copy is started by its path)" bash -c '! grep -q "which python" "$1"' _ "$LOG"
  check "the wrapper names the copy by its path" grep -qF '$env.LOCALAPPDATA | path join workstation bin ws.exe' "$ROOT/dotfiles/windows/AppData/Roaming/nushell/config.nu.tera"
  rm -rf "$LOCALAPPDATA/workstation"
else
  echo "  (no python with tomllib: skipped)"
fi

echo "-- fssh"
run_nu 'fssh'
check "fssh offers the hosts of ~/.ssh/config and the files it Includes, no patterns" is "ssh:alpha,beta,zeta"
rm "$HOMEDIR/.ssh/config"
run_nu 'fssh'
check "fssh without a config does nothing" is ""
write_ssh_config

# zsh's and bash's fssh: the function alone, from the rc templates.
rc_fssh() { awk '/^fssh\(\) \{/{f=1} f{print} f&&/^\}/{exit}' "$ROOT/dotfiles/$1"; }
if command -v zsh >/dev/null 2>&1; then
  OUT="$(cd "$T" && PATH="$BIN:/usr/bin:/bin" HOME="$HOMEDIR" zsh -c "$(rc_fssh zshrc.tera); fssh" 2>&1)"
  RC=$?
  check "zsh's fssh follows Include and drops patterns" is "ssh:alpha,beta,zeta"
else
  echo "  SKIP zsh's fssh (zsh not installed)"
fi
OUT="$(cd "$T" && PATH="$BIN:/usr/bin:/bin" HOME="$HOMEDIR" bash -c "$(rc_fssh bashrc.tera); fssh" 2>&1)"
RC=$?
check "bash's fssh follows Include and drops patterns" is "ssh:alpha,beta,zeta"

echo "-- command not found"
MISE_WHICH_RC=0 MISE_WHICH_OUT='/tools/jq' run_nu 'do $env.config.hooks.command_not_found "jq"'
check "a mise-installed tool that isn't on PATH is named" has "mise installs jq"
check "...with the way out" has "mise reshim"
MISE_WHICH_RC=1 MISE_WHICH_ERR='mise ERROR nope is not a mise bin' run_nu 'do $env.config.hooks.command_not_found "nope" | describe'
check "an unknown command adds nothing" is "nothing"
MISE_WHICH_RC=1 MISE_WHICH_ERR='mise ERROR mise 2026.9.9 is older than min_version 2026.10.1' run_nu 'do $env.config.hooks.command_not_found "jq"'
check "a mise older than min_version points at bootstrap.ps1" has "bootstrap.ps1"

echo "-- prompt and settings"
# #84 added a transient prompt; the user dropped it as not worth having. Every prompt stays whole.
run_nu '$env.TRANSIENT_PROMPT_COMMAND? | describe'
check "no transient prompt: an entered line keeps its full prompt" is "nothing"
run_nu '$env.config.history.file_format'
check "history is kept in SQLite" is "sqlite"
run_nu '$env.config.datetime_format.table'
check "tables show absolute timestamps, as ll does" is "%Y-%m-%d %H:%M"

echo
echo "test-config-nu: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
