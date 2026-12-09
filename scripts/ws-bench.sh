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
#   - has its input closed and its output on a pipe or a file, never a terminal (hyperfine
#     --input null --output pipe; a hyperfine without those is refused);
#   - runs in a session of its own under a deadline (--deadline, 300 s by default, for one
#     start by this script: a whole hyperfine run of a case is one start, so raise it for a
#     slow case): one that has not finished by then is recorded (<name>.timeout: the
#     session's processes and the end of what it had written), stopped as a session, never
#     by name, and the run fails. Interrupting this script stops what it has running too.
#     (A descendant that makes a session of its own is beyond this: nothing ws starts does.)
# That holds for the starts that only ask a version or a path as well. Time only commands
# that end by themselves; a picker never does.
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
work=$(mktemp -d) || die "no temporary directory"
diag=$work # where a start that did not finish is written down; the --out directory once it exists
cur=""     # the session this script has running, if any
failed=0

# Stop a session this script started: its process group, and every process still in the
# session (one that made a group of its own is in neither otherwise).
stop_session() { # <leader pid>
  local pids
  pids=$(ps -o pid= -g "$1" 2>/dev/null | tr '\n' ' ')
  kill -TERM -- "-$1" 2>/dev/null
  # shellcheck disable=SC2086
  [ -z "$pids" ] || kill -TERM $pids 2>/dev/null
  sleep 1
  kill -KILL -- "-$1" 2>/dev/null
  # shellcheck disable=SC2086
  [ -z "$pids" ] || kill -KILL $pids 2>/dev/null
}
# Interrupted, hung up on or ended from outside: what is running goes with this script.
# (Each start is in a session of its own, so the terminal's Ctrl-C does not reach it.)
trap '[ -z "$cur" ] || stop_session "$cur"; rm -rf "$work"; exit 130' INT TERM HUP
trap 'rm -rf "$work"' EXIT

# Start a program as this script starts every one: told it has nobody to ask, its input
# closed, its output in files, in a session of its own, and for no longer than the
# deadline. Past it, the session's processes and the end of what it wrote are written down
# and the session is stopped.
supervised() { # <name> <stdout file> <stderr file> <program> [args...]
  local name=$1 so=$2 se=$3 pid waited=0 rc
  shift 3
  WS_NONINTERACTIVE=1 setsid "$@" >"$so" 2>"$se" </dev/null &
  pid=$!
  cur=$pid
  # (jobs -r, not kill -0: once bash has collected the child its number may be another's.)
  while [ -n "$(jobs -rp)" ]; do
    if [ "$waited" -ge $((deadline * 10)) ]; then
      {
        echo "not finished after $deadline s: $*"
        ps -o pid=,ppid=,etimes=,args= -g "$pid" 2>/dev/null
        for f in "$so" "$se"; do
          [ -f "$f" ] && [ -s "$f" ] && echo "-- the end of what it wrote to $(basename "$f"):" && tail -c 2000 "$f"
        done
      } >"$diag/$name.timeout" 2>/dev/null
      stop_session "$pid"
      wait "$pid" 2>/dev/null
      cur=""
      if [ "$diag" = "$work" ]; then
        # Before the --out directory exists the record has nowhere to stay: it is said.
        echo "ws-bench: $name did not finish within $deadline s and was stopped:" >&2
        sed 's/^/  /' "$diag/$name.timeout" >&2
      else
        echo "ws-bench: $name did not finish within $deadline s and was stopped (see $diag/$name.timeout)" >&2
      fi
      return 124
    fi
    sleep 0.1
    waited=$((waited + 1))
  done
  cur="" # it has ended: its number is no longer this script's to signal
  wait "$pid"
  rc=$?
  return "$rc"
}
# The first line a program answers with (its version, a path), started like every other.
# The answer is left in $REPLY, not printed: a command substitution would run the start in
# a subshell, out of reach of the trap above.
answer() { # <name> <program> [args...]
  local name=$1
  shift
  REPLY=""
  if supervised "$name" "$work/answer.out" "$work/answer.err" "$@" || [ ! -e "$diag/$name.timeout" ]; then
    REPLY=$(cat "$work/answer.out" "$work/answer.err" 2>/dev/null | head -1)
  else
    failed=1
    REPLY="(did not answer within $deadline s)"
  fi
}

# A hyperfine that cannot close a program's input and read its output from a pipe would
# give it the null device or the terminal: nothing is timed with one.
supervised hyperfine-help "$work/help" /dev/null "$hf" --help || die "hyperfine did not answer --help: nothing is timed"
hf_help=$(cat "$work/help")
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
  py=${WS_BENCH_PYTHON:-}
  if [ -z "$py" ] && [ -n "$mise" ]; then
    answer which-python "$mise" -C "$HOME" which python3
    py=$REPLY
  fi
  [ -x "$py" ] || py=$(command -v python3 || true)
  [ -n "$py" ] || die "--python-ws given, but no python3 was found (WS_BENCH_PYTHON names one)"
fi
mkdir -p "$out" || die "cannot create $out"
out=$(cd "$out" && pwd) || die "cannot enter $out" # absolute: a child may change directory
diag=$out
rm -f "$out/$label@"*.timeout
# A path as one word of hyperfine's command line, whatever is in it.
q() { printf "'%s'" "${1//\'/\'\\\'\'}"; }

answer "$label@host-ws" "$ws" --version
host="label: $label
ws: $REPLY"
if [ -n "$mise" ]; then
  answer "$label@host-mise" "$mise" --version
  host="$host
mise: $REPLY"
fi
if [ -n "$py" ]; then
  answer "$label@host-python" "$py" --version
  host="$host
python: $REPLY"
fi
answer "$label@host-hyperfine" "$hf" --version
printf '%s\nhyperfine: %s\nkernel: %s  cpus: %s\nruns: %s  warmup: %s  deadline: %s s\n' "$host" "$REPLY" \
  "$(uname -sr | sed 's/-.*//')" "$(nproc 2>/dev/null || echo '?')" "$runs" "$warmup" "$deadline" >"$out/$label@host.txt"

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
  WS_BENCH_MISE_CALLS="$out/$name.mise-calls" PATH="$shim:$PATH" supervised "$name.count" "$work/count.out" "$work/count.err" "$@" || [ ! -e "$out/$name.count.timeout" ] || failed=1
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
  if [ -e "$out/$label@$name@ws.compare.timeout" ]; then
    echo "$name: ws did not finish within $deadline s (not timed)" >>"$out/$label@compare.txt"
    failed=1
    continue
  fi
  line="$name: ws exit=$ws_rc bytes=$(wc -c <"$out/.ws.out" | tr -d ' ')"
  if [ -n "$py" ]; then
    supervised "$label@$name@python.compare" "$out/.py.out" "$out/.py.err" "$py" "$pyws" "$@"
    py_rc=$?
    if [ -e "$out/$label@$name@python.compare.timeout" ]; then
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
