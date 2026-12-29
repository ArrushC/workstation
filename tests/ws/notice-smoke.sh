#!/usr/bin/env bash
# notice-smoke.sh: the notice that is left of ws's Python (scripts/ws/ws.py, stage 2.8a) on a
# given Python (ws-ci.yml: EL8's /usr/libexec/platform-python, 3.6, in an almalinux:8
# container), in front of a given ws binary (there: the release that the checkout pins, verified
# by scripts/ws-pinned-release.py) and of a stand-in. Everything runs in a scratch directory, from
# a scratch working directory, with `env -i`, a scratch HOME and a PATH of stand-ins and the
# system's own directories. Checked: the notice's line and the binary's own answer, as the binary
# gives it started directly; the words passed whole (spaces, an empty one, a dash, `--`, non-ASCII);
# WS_OUT and WS_SHELL passed on, WS_SELF and WS_NATIVE not; the refusals (no pointer,
# WS_SELF, the hand-off count).
#
#   bash tests/ws/notice-smoke.sh <python> <ws binary> [<ws.py>]
#
# One line per check; exit 1 when any fails. (tests/ws/test_shim.py holds all of this and more
# on the suite's own Python; this is for the oldest one an old shell function may find.)
set -u

PY=${1:?usage: notice-smoke.sh <python> <ws binary> [<ws.py>]}
BIN=${2:?usage: notice-smoke.sh <python> <ws binary> [<ws.py>]}
SHIM=${3:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/scripts/ws/ws.py}
CHECKOUT=$(cd "$(dirname "$SHIM")/../.." && pwd)
T=$(mktemp -d) || exit 1
trap 'rm -rf "$T"' EXIT
pass=0
fail=0

check() {
  local name=$1
  shift
  if "$@"; then
    pass=$((pass + 1))
    echo "PASS $name"
  else
    fail=$((fail + 1))
    echo "FAIL $name"
  fi
}
is() { [ "$1" = "$2" ] || {
  printf '  got:  %q\n  want: %q\n' "$1" "$2"
  return 1
}; }

mkdir -p "$T/home/.local/bin" "$T/cwd" "$T/bin"
POINTER="$T/home/.local/bin/ws"
for tool in mise zoxide git hc herdr-core zellij fzf python python3; do
  printf '#!/bin/sh\necho "%s $*" >>"%s/tools.calls"\nexit 1\n' "$tool" "$T" >"$T/bin/$tool"
  chmod +x "$T/bin/$tool"
done

# run <NAME=value>... -- <command>...: in the scratch world; its stdout, stderr and status
# in $T/out, $T/err and RC.
run() {
  local -a env=()
  while [ "$1" != -- ]; do
    env+=("$1")
    shift
  done
  shift
  (cd "$T/cwd" && env -i HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" LANG=C WS_NONINTERACTIVE=1 WS_SHELL=bash \
    "${env[@]}" "$@" >"$T/out" 2>"$T/err")
  RC=$?
}

NOTICE="ws: this shell's ws is from before an update: open a new shell (or exec \$SHELL) to get the current one"
UPDATE="mise -C ~ run update"
echo "python: $("$PY" -c 'import sys; print(sys.version.split()[0])')"

# A stand-in at the pointer: it shows what it was given, hands a `cd` back, says something of
# its own on stderr, and exits 7.
cat >"$POINTER" <<'EOF'
#!/bin/sh
for a in "$@"; do printf '[%s]' "$a"; done
echo
echo "depth=${WS_DISPATCH_DEPTH-unset} self=${WS_SELF-unset} native=${WS_NATIVE-unset} shell=${WS_SHELL-unset}"
printf 'cd\t/a dir\n' >"$WS_OUT"
echo "its own stderr" >&2
exit 7
EOF
chmod +x "$POINTER"
run WS_OUT="$T/handed" WS_NATIVE=stale -- "$PY" "$SHIM" 'two words' '' -x 'caf'$'\xc3\xa9' --
check "the stand-in's status" is "$RC" 7
check "the words, whole, and one hand-off" is "$(cat "$T/out")" "[two words][][-x][caf"$'\xc3\xa9'"][--]
depth=1 self=unset native=unset shell=bash"
check "the notice, then the stand-in's stderr" is "$(cat "$T/err")" "$NOTICE
its own stderr"
check "WS_OUT reached it" is "$(cat "$T/handed")" "$(printf 'cd\t/a dir')"

run WS_SELF=/an/older/ws -- "$PY" "$SHIM" resume --json
check "a start by an older binary is refused" is "$RC:$(cat "$T/out"):$(cat "$T/err")" \
  "127::ws: this command is the ws program's now, and the one that started this (/an/older/ws) is too old to have it: $UPDATE brings it up to date, or open a new shell"
run WS_DISPATCH_DEPTH=8 -- "$PY" "$SHIM" status
check "the hand-off count stops it" is "$RC:$(cat "$T/err")" \
  "70:ws: refusing to hand a command over again (8 hand-offs already): this is a bug in ws"

# The binary at the pointer (a script that starts it, never a link to it).
printf '#!/bin/sh\nexec "%s" "$@"\n' "$BIN" >"$POINTER"
for words in --version help; do
  run WS_REPO="$CHECKOUT" -- "$BIN" "$words"
  d_rc=$RC
  d_out=$(cat "$T/out")
  d_err=$(cat "$T/err")
  check "ws $words started directly answers (0, and something on stdout)" test "$d_rc:${d_out:+yes}" = "0:yes"
  run WS_REPO="$CHECKOUT" -- "$PY" "$SHIM" "$words"
  want_err=$NOTICE
  [ -z "$d_err" ] || want_err="$NOTICE
$d_err"
  check "ws $words through the notice: the same status" is "$RC" "$d_rc"
  check "ws $words through the notice: the binary's own stdout" is "$(cat "$T/out")" "$d_out"
  check "ws $words through the notice: the notice, then the binary's stderr" is "$(cat "$T/err")" "$want_err"
done

rm "$POINTER"
run -- "$PY" "$SHIM" status
check "no pointer: 127, the notice and the way back" is "$RC:$(cat "$T/out"):$(cat "$T/err")" \
  "127::$NOTICE
ws: every command is the ws program's now, and $POINTER is missing: $UPDATE puts it back"

echo "notice-smoke: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
