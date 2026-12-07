#!/usr/bin/env bash
# ws-bench.sh: time ws commands the same way every time (phase 2 plan, section 9).
#
#   scripts/ws-bench.sh --label <name> --out <dir> [--ws <binary>] [--python-ws <ws.py>]
#                       [--runs N] [--warmup N] -- 'case-name|ws arguments' ...
#
# For each case it measures, with hyperfine and no shell in between:
#   <label>@<case>@ws       the binary, as a shell's ws function starts it
#   <label>@<case>@python   the Python started directly (only with --python-ws, and only
#                           meaningful for a command the Python still has)
# and once per run the parts a ws command is made of: the binary starting, mise starting,
# mise finding Python, mise's dotfile status, the interpreter starting. It also counts how
# many times each side starts mise, with a logging stand-in ahead of mise on PATH.
#
# It measures; it changes nothing. Everything it writes is under --out. It runs the commands
# it is given against whatever HOME, WS_STATE_DIR and WS_REPO the caller set: on a real
# host give it read-only commands and a copy of the state (WS_STATE_DIR), or a scratch home.
# Before timing a case it runs each side once. If the two exit differently or print
# different bytes (stdout or stderr), the case is not timed at all, <out>/<label>@compare.txt
# says so, and the run fails: two sides that differ are not one workload. A case's
# arguments are plain words (no quotes, globs or backslashes), so that what is checked and
# what is timed are the same command line.
#
# The method (hyperfine -N, 5 warm-ups, 40 runs, output discarded) is the one the phase 1
# measurements used. scripts/ws-bench-report.py turns the results into a table.
set -u

label="" out="" ws="" pyws="" runs=40 warmup=5
while [ $# -gt 0 ]; do
  case $1 in
  --label) label=${2-} && shift 2 ;;
  --out) out=${2-} && shift 2 ;;
  --ws) ws=${2-} && shift 2 ;;
  --python-ws) pyws=${2-} && shift 2 ;;
  --runs) runs=${2-} && shift 2 ;;
  --warmup) warmup=${2-} && shift 2 ;;
  --)
    shift
    break
    ;;
  *)
    echo "ws-bench: unknown option $1" >&2
    exit 2
    ;;
  esac
done
die() {
  echo "ws-bench: $1" >&2
  exit 2
}
[ -n "$label" ] && [[ "$label" =~ ^[A-Za-z0-9._-]+$ ]] || die "--label is needed (letters, digits, . _ -)"
[ -n "$out" ] || die "--out <dir> is needed"
[ $# -gt 0 ] || die "no cases: give them after --, each as 'name|ws arguments'"
[[ "$runs" =~ ^[0-9]+$ ]] && [ "$runs" -ge 2 ] || die "--runs must be a number, at least 2"
[[ "$warmup" =~ ^[0-9]+$ ]] || die "--warmup must be a number"
for c in "$@"; do
  [[ "$c" =~ ^[A-Za-z0-9._-]+\|[A-Za-z0-9\ ._~/=:+,-]*$ ]] ||
    die "not a case ('name|ws arguments', the arguments plain words): $c"
done
ws=${ws:-$HOME/.local/bin/ws}
[ -x "$ws" ] || die "no ws binary at $ws (--ws names one)"
[ -z "$pyws" ] || [ -f "$pyws" ] || die "no ws.py at $pyws"
hf=${WS_BENCH_HYPERFINE:-$(command -v hyperfine || true)}
[ -n "$hf" ] || die "hyperfine is not on PATH"
mise=$(command -v mise || true)
py=""
if [ -n "$pyws" ]; then
  py=${WS_BENCH_PYTHON:-$([ -n "$mise" ] && "$mise" -C "$HOME" which python3 2>/dev/null || command -v python3 || true)}
  [ -n "$py" ] || die "--python-ws given, but no python3 was found (WS_BENCH_PYTHON names one)"
fi
mkdir -p "$out" || die "cannot create $out"
out=$(cd "$out" && pwd) || die "cannot enter $out" # absolute: a child may change directory
failed=0
# A path as one word of hyperfine's command line, whatever is in it.
q() { printf "'%s'" "${1//\'/\'\\\'\'}"; }

{
  echo "label: $label"
  echo "ws: $("$ws" --version 2>&1 | head -1)"
  [ -z "$mise" ] || echo "mise: $("$mise" --version 2>/dev/null | head -1)"
  [ -z "$py" ] || echo "python: $("$py" --version 2>&1)"
  echo "hyperfine: $("$hf" --version 2>&1 | head -1)"
  echo "kernel: $(uname -sr | sed 's/-.*//')  cpus: $(nproc 2>/dev/null || echo '?')"
  echo "runs: $runs  warmup: $warmup"
} >"$out/$label@host.txt"

time_it() { # <name> <command line>
  "$hf" -N --warmup "$warmup" --runs "$runs" --ignore-failure --export-json "$out/$1.json" \
    --command-name "$1" "$2" >/dev/null 2>"$out/$1.err" || {
    echo "ws-bench: hyperfine failed for $1 (see $out/$1.err)" >&2
    failed=1
  }
}

time_it "$label@part@ws-starts" "$(q "$ws") --version"
if [ -n "$mise" ]; then
  time_it "$label@part@mise-starts" "$(q "$mise") --version"
  time_it "$label@part@mise-finds-python" "$(q "$mise") -C $(q "$HOME") which python3"
  time_it "$label@part@mise-dot-status" "$(q "$mise") -C $(q "$HOME") dot status --json"
fi
[ -z "$py" ] || time_it "$label@part@python-starts" "$(q "$py") -c pass"

# How often a side starts mise, and for what.
shim=$out/.shim
if [ -n "$mise" ]; then
  mkdir -p "$shim"
  printf '#!/bin/sh\nprintf "%%s\\n" "$*" >>"$WS_BENCH_MISE_CALLS"\nexec "%s" "$@"\n' "$mise" >"$shim/mise"
  chmod +x "$shim/mise"
fi
count() { # <name> <program> [args...]
  [ -n "$mise" ] || return 0
  local name=$1
  shift
  : >"$out/$name.mise-calls"
  WS_BENCH_MISE_CALLS="$out/$name.mise-calls" PATH="$shim:$PATH" "$@" >/dev/null 2>&1 </dev/null
}

: >"$out/$label@compare.txt"
for c in "$@"; do
  name=${c%%|*}
  args=${c#*|}
  # The arguments are words, as a shell would split them: these are ws subcommands and flags.
  # shellcheck disable=SC2086
  set -f && set -- $args && set +f
  "$ws" "$@" >"$out/.ws.out" 2>"$out/.ws.err" </dev/null
  ws_rc=$?
  line="$name: ws exit=$ws_rc bytes=$(wc -c <"$out/.ws.out" | tr -d ' ')"
  if [ -n "$py" ]; then
    "$py" "$pyws" "$@" >"$out/.py.out" 2>"$out/.py.err" </dev/null
    py_rc=$?
    same=DIFFERENT
    [ "$ws_rc" -eq "$py_rc" ] && cmp -s "$out/.ws.out" "$out/.py.out" && cmp -s "$out/.ws.err" "$out/.py.err" && same=same
    line="$line; python exit=$py_rc bytes=$(wc -c <"$out/.py.out" | tr -d ' '); output and status: $same"
    if [ "$same" = DIFFERENT ]; then
      echo "$line (not timed)" >>"$out/$label@compare.txt"
      continue
    fi
  fi
  echo "$line" >>"$out/$label@compare.txt"
  time_it "$label@$name@ws" "$(q "$ws") $args"
  count "$label@$name@ws" "$ws" "$@"
  if [ -n "$py" ]; then
    time_it "$label@$name@python" "$(q "$py") $(q "$pyws") $args"
    count "$label@$name@python" "$py" "$pyws" "$@"
  fi
done
rm -rf "$shim" "$out/.ws.out" "$out/.ws.err" "$out/.py.out" "$out/.py.err"
if grep -q DIFFERENT "$out/$label@compare.txt"; then
  echo "ws-bench: a case's two sides differ (see $out/$label@compare.txt): it was not timed" >&2
  exit 1
fi
[ "$failed" -eq 0 ] || exit 1
echo "ws-bench: $label written to $out"
