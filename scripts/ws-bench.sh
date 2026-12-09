#!/usr/bin/env bash
# ws-bench.sh: time ws commands the same way every time (phase 2 plan, section 9).
#
#   scripts/ws-bench.sh --label <name> --out <dir> [--ws <binary>] [--python-ws <ws.py>]
#                       [--runs N] [--warmup N] [--deadline SECONDS] -- 'case-name|ws arguments' ...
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
# Nothing it starts may take itself to be at a terminal (2026-12-09: a timed Python palette
# on Windows did, and opened its picker on a live home). It does not rely on how a program
# detects one. Every program it starts, for the comparison, the count and the timing alike:
#   - has WS_NONINTERACTIVE=1 in its own environment (never in the caller's), which ws and
#     its Python both obey whatever their output is;
#   - has its input closed and its output on a pipe or a file, never a terminal or the null
#     device (hyperfine --input null --output pipe; a hyperfine without those is refused);
#   - runs in a session of its own under a deadline (--deadline, 300 s by default): one that
#     has not finished by then is recorded (<name>.timeout: the processes of that session),
#     stopped as a session, never by name, and the run fails.
# Time only commands that end by themselves; a picker never does.
#
# The method (hyperfine -N, 5 warm-ups, 40 runs, the output read from a pipe and discarded)
# is otherwise the one the phase 1 measurements used. scripts/ws-bench-report.py turns the
# results into a table.
set -u

label="" out="" ws="" pyws="" runs=40 warmup=5 deadline=300
while [ $# -gt 0 ]; do
  case $1 in
  --label) label=${2-} && shift 2 ;;
  --out) out=${2-} && shift 2 ;;
  --ws) ws=${2-} && shift 2 ;;
  --python-ws) pyws=${2-} && shift 2 ;;
  --runs) runs=${2-} && shift 2 ;;
  --warmup) warmup=${2-} && shift 2 ;;
  --deadline) deadline=${2-} && shift 2 ;;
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
[[ "$deadline" =~ ^[0-9]+$ ]] && [ "$deadline" -ge 1 ] || die "--deadline must be a number of seconds, at least 1"
for c in "$@"; do
  [[ "$c" =~ ^[A-Za-z0-9._-]+\|[A-Za-z0-9\ ._~/=:+,-]*$ ]] ||
    die "not a case ('name|ws arguments', the arguments plain words): $c"
done
ws=${ws:-$HOME/.local/bin/ws}
[ -x "$ws" ] || die "no ws binary at $ws (--ws names one)"
[ -z "$pyws" ] || [ -f "$pyws" ] || die "no ws.py at $pyws"
hf=${WS_BENCH_HYPERFINE:-$(command -v hyperfine || true)}
[ -n "$hf" ] || die "hyperfine is not on PATH"
command -v setsid >/dev/null || die "setsid is needed to supervise what is timed, and is not on PATH"
# A hyperfine that cannot close a program's input and read its output from a pipe would
# give it the null device or the terminal: nothing is timed with one.
hf_help=$("$hf" --help 2>&1 </dev/null) || true
case $hf_help in
*--output*pipe*) ;;
*) die "this hyperfine cannot send a program's output to a pipe (--output pipe): nothing is timed" ;;
esac
case $hf_help in
*--input*) ;;
*) die "this hyperfine cannot close a program's input (--input null): nothing is timed" ;;
esac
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

# Start a program as this script starts every one: told it has nobody to ask, its input
# closed, its output in files, in a session of its own, and for no longer than the
# deadline. Past it, the session's processes are written down and the session is stopped.
supervised() { # <name> <stdout file> <stderr file> <program> [args...]
  local name=$1 so=$2 se=$3 pid waited=0
  shift 3
  WS_NONINTERACTIVE=1 setsid "$@" >"$so" 2>"$se" </dev/null &
  pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$waited" -ge $((deadline * 10)) ]; then
      {
        echo "not finished after $deadline s: $*"
        ps -o pid=,ppid=,etimes=,args= -g "$pid" 2>/dev/null
      } >"$out/$name.timeout"
      kill -TERM -- "-$pid" 2>/dev/null
      sleep 1
      kill -KILL -- "-$pid" 2>/dev/null
      wait "$pid" 2>/dev/null
      echo "ws-bench: $name did not finish within $deadline s and was stopped (see $out/$name.timeout)" >&2
      return 124
    fi
    sleep 0.1
    waited=$((waited + 1))
  done
  wait "$pid"
}

time_it() { # <name> <command line>
  supervised "$1" /dev/null "$out/$1.err" "$hf" -N --warmup "$warmup" --runs "$runs" --ignore-failure \
    --input null --output pipe --export-json "$out/$1.json" --command-name "$1" "$2" || {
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
  WS_BENCH_MISE_CALLS="$out/$name.mise-calls" PATH="$shim:$PATH" supervised "$name.count" /dev/null /dev/null "$@" || [ $? -ne 124 ] || failed=1
}

: >"$out/$label@compare.txt"
for c in "$@"; do
  name=${c%%|*}
  args=${c#*|}
  # The arguments are words, as a shell would split them: these are ws subcommands and flags.
  # shellcheck disable=SC2086
  set -f && set -- $args && set +f
  supervised "$label@$name@ws.compare" "$out/.ws.out" "$out/.ws.err" "$ws" "$@"
  ws_rc=$?
  if [ "$ws_rc" -eq 124 ] && [ -e "$out/$label@$name@ws.compare.timeout" ]; then
    echo "$name: ws did not finish within $deadline s (not timed)" >>"$out/$label@compare.txt"
    failed=1
    continue
  fi
  line="$name: ws exit=$ws_rc bytes=$(wc -c <"$out/.ws.out" | tr -d ' ')"
  if [ -n "$py" ]; then
    supervised "$label@$name@python.compare" "$out/.py.out" "$out/.py.err" "$py" "$pyws" "$@"
    py_rc=$?
    if [ "$py_rc" -eq 124 ] && [ -e "$out/$label@$name@python.compare.timeout" ]; then
      echo "$line; python did not finish within $deadline s (not timed)" >>"$out/$label@compare.txt"
      failed=1
      continue
    fi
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
