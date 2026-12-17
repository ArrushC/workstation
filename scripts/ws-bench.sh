#!/usr/bin/env bash
# ws-bench.sh: time ws commands the same way every time (phase 2 plan, section 9).
#
#   scripts/ws-bench.sh --label <name> --out <dir> [--ws <binary>] [--python-ws <ws.py>]
#                       [--runs N] [--warmup N] [--deadline SECONDS] [--stand-ins DIR]
#                       -- 'case-name|ws arguments' ...
#
# For each case it measures, with hyperfine and no shell in between:
#   <label>@<case>@ws       the binary, as a shell's ws function starts it
#   <label>@<case>@python   the Python started directly (only with --python-ws, and only
#                           meaningful for a command the Python still has: none from
#                           stage 2.6c, when ws.py hands every command to the binary)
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
#     slow case). A start has finished when its program has ended and nothing is left in
#     its session. One that has not finished by the deadline is recorded (<name>.timeout:
#     the session's processes and the end of what it had written), its session is stopped
#     (those processes, never a name) and THE WHOLE RUN ENDS THERE, exit 1: nothing more is
#     started, whether or not the record could be written. The session is then looked at
#     again: "stopped" is said only when nothing is left in it, and what is left is named
#     when something is. Interrupting this script stops what it has running too.
# That holds for the starts that only ask a version or a path as well. Time only commands
# that end by themselves; a picker never does.
#
# What this does not reach, and so does not claim: a descendant that makes a session of its
# own (setsid, a daemon) is in none of the above: it is not seen, not waited for and not
# stopped. Nothing ws starts does that but the command of `runs start` and `runs rerun`
# (below). Run anything that could open a picker only in a
# scratch environment (home, checkout, state, configuration, working directory, tools'
# data), never against a live home: these are safeguards, not a licence.
#
# A workspace command (`open`, `resume`) looks for what holds workspaces and asks it, zoxide
# and mise things. A case of one is timed only among stand-ins: --stand-ins names their
# directory, and hc, zellij, zoxide, mise and fzf must each be found there or nowhere. This
# is checked on the PATH the cases would run with, before anything is started; the machine's
# own herdr-core, zoxide or mise must never be what a measurement asks.
#
# A case of `backup`, `services` or `debug` (stage 2.6a) starts restic, process-compose or rr
# through mise or directly. It is timed only among stand-ins (mise, restic, process-compose
# and rr each found there or nowhere), with a scratch state and configuration directory
# (WS_STATE_DIR, WS_CONFIG_DIR set, to directories that are there), and with no setting of
# restic, process-compose, rr or pueue in the environment (RESTIC_*, PC_*, RR_*, _RR_*,
# PUEUE_*): nothing a measurement starts may reach a repository, a service or a trace. A
# case of `backup config` opens an editor and is never timed.
#
# A case of `runs start`, `runs rerun` or `bench run` starts a workload and writes a record:
# it is held to the same rule (stand-ins, named and nowhere else), and also to a scratch
# state directory (WS_STATE_DIR set, to a directory that is there). A command `runs start`
# runs is in a session of its own: if it outlives its deadline, stopping this script's start
# does not reach it, so time only a harmless command that ends by itself (`true`): the
# workload must be bounded by itself. The scratch-state and stand-in checks are safeguards,
# not a sandbox.
#
# The method (hyperfine -N, 5 warm-ups, 40 runs, the output read from a pipe and discarded)
# is otherwise the one the phase 1 measurements used. scripts/ws-bench-report.py turns the
# results into a table.
set -u

label="" out="" ws="" pyws="" runs=40 warmup=5 deadline=300 standins=""
while [ $# -gt 0 ]; do
  case $1 in
  --label) label=${2-} && shift 2 ;;
  --out) out=${2-} && shift 2 ;;
  --ws) ws=${2-} && shift 2 ;;
  --python-ws) pyws=${2-} && shift 2 ;;
  --runs) runs=${2-} && shift 2 ;;
  --warmup) warmup=${2-} && shift 2 ;;
  --deadline) deadline=${2-} && shift 2 ;;
  --stand-ins) standins=${2-} && shift 2 ;;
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
workspace_case=""
workload_case=""
tool_case=""
for c in "$@"; do
  # The first word as the case will be run with it: split as the run splits it below.
  first=$(
    set -f
    # shellcheck disable=SC2086
    set -- ${c#*|}
    printf '%s' "${1-}"
  )
  second=$(
    set -f
    # shellcheck disable=SC2086
    set -- ${c#*|}
    printf '%s' "${2-}"
  )
  case $first in open | resume) workspace_case=${c%%|*} ;; esac
  case "$first $second" in "runs start" | "runs rerun" | "bench run") workload_case=${c%%|*} ;; esac
  case $first in backup | services | debug) tool_case=${c%%|*} ;; esac
  [ "$first $second" != "backup config" ] || die "case ${c%%|*} opens an editor: it is never timed"
done
if [ -n "$tool_case" ]; then
  [ -n "${WS_STATE_DIR-}" ] && [ -d "$WS_STATE_DIR" ] && [ -n "${WS_CONFIG_DIR-}" ] && [ -d "$WS_CONFIG_DIR" ] ||
    die "case $tool_case starts restic, process-compose or rr: it is timed only with a scratch state and configuration directory (WS_STATE_DIR, WS_CONFIG_DIR) and among stand-ins (--stand-ins <their directory>)"
  while IFS= read -r name; do
    case $name in RESTIC_* | PC_* | RR_* | _RR_* | PUEUE_*)
      die "case $tool_case starts restic, process-compose or rr, and $name is set: no setting of theirs may reach a measurement"
      ;;
    esac
  done < <(compgen -e)
  [ -n "$standins" ] && [ -d "$standins" ] ||
    die "case $tool_case starts restic, process-compose or rr: it is timed only among stand-ins (--stand-ins <their directory>)"
  standins=$(cd "$standins" && pwd -P) || die "cannot enter --stand-ins"
  IFS=: read -r -a path_dirs <<<"$PATH:"
  for tool in mise restic process-compose rr; do
    for dir in "${path_dirs[@]}"; do
      [ -n "$dir" ] || dir=.
      [ -e "$dir/$tool" ] || continue
      [ "$(cd "$dir" 2>/dev/null && pwd -P)" = "$standins" ] ||
        die "case $tool_case starts restic, process-compose or rr, and $tool on PATH is $dir/$tool, not a stand-in in $standins: nothing is timed"
    done
  done
fi
if [ -n "$workload_case" ]; then
  [ -n "${WS_STATE_DIR-}" ] && [ -d "$WS_STATE_DIR" ] ||
    die "case $workload_case starts a workload and writes a record: it is timed only with a scratch state directory (WS_STATE_DIR) and among stand-ins (--stand-ins <their directory>)"
  [ -n "$workspace_case" ] || workspace_case=$workload_case
fi
if [ -n "$workspace_case" ]; then
  [ -n "$standins" ] && [ -d "$standins" ] ||
    die "case $workspace_case is a workspace command: it is timed only among stand-ins (--stand-ins <their directory>)"
  standins=$(cd "$standins" && pwd -P) || die "cannot enter --stand-ins"
  # Every directory on PATH, not only the first that has the tool: nothing of the
  # machine's may be reachable behind a stand-in either.
  # (With a `:` added: `read` drops one empty entry at the end, and an empty entry is the
  # current directory.)
  IFS=: read -r -a path_dirs <<<"$PATH:"
  for tool in hc zellij zoxide mise fzf; do
    for dir in "${path_dirs[@]}"; do
      [ -n "$dir" ] || dir=.
      [ -e "$dir/$tool" ] || continue
      [ "$(cd "$dir" 2>/dev/null && pwd -P)" = "$standins" ] ||
        die "case $workspace_case is a workspace command, and $tool on PATH is $dir/$tool, not a stand-in in $standins: nothing is timed"
    done
  done
fi
ws=${ws:-$HOME/.local/bin/ws}
[ -x "$ws" ] || die "no ws binary at $ws (--ws names one)"
[ -z "$pyws" ] || [ -f "$pyws" ] || die "no ws.py at $pyws"
hf=${WS_BENCH_HYPERFINE:-$(command -v hyperfine || true)}
[ -n "$hf" ] || die "hyperfine is not on PATH"
command -v setsid >/dev/null || die "setsid is needed to supervise what is timed, and is not on PATH"
# What is left of a start is read from ps, by session: a ps that cannot list this script's
# own session would call every session empty, and "stopped" would mean nothing.
ps -o pid=,stat= -g "$(ps -o sid= -p $$ 2>/dev/null | tr -d ' ')" 2>/dev/null | grep -q '[0-9]' ||
  die "ps cannot list a session's processes (ps -o pid=,stat= -g <session>): what is timed could not be supervised"
work=$(mktemp -d) || die "no temporary directory"
diag=$work # where a start that did not finish is written down; the --out directory once it exists
cur=""     # the session this script has running, if any
failed=0

# The processes in a session this script started that are still running (an ended one not
# yet collected by its parent is not running).
members() { # <leader pid>
  ps -o pid=,stat= -g "$1" 2>/dev/null | awk '$2 !~ /^Z/ { printf "%s ", $1 }'
}
# Stop a session this script started: its process group, and every process still in the
# session (one that made a group of its own is in neither otherwise). Signalling is an
# attempt: the answer is whether anything is left afterwards, looked for up to 3 s.
stop_session() { # <leader pid>; 0 only when nothing of the session is left running
  local pids n=0
  pids=$(members "$1")
  kill -TERM -- "-$1" 2>/dev/null
  # shellcheck disable=SC2086
  [ -z "$pids" ] || kill -TERM $pids 2>/dev/null
  sleep 1
  pids=$(members "$1") # as it is now: a number listed a second ago may be another's
  kill -KILL -- "-$1" 2>/dev/null
  # shellcheck disable=SC2086
  [ -z "$pids" ] || kill -KILL $pids 2>/dev/null
  while [ -n "$(members "$1")" ]; do
    [ "$n" -lt 30 ] || return 1
    sleep 0.1
    n=$((n + 1))
  done
  return 0
}
# What a run leaves in --out besides its results.
tidy() { [ -z "${out-}" ] || rm -rf "$out/.shim" "$out/.ws.out" "$out/.ws.err" "$out/.py.out" "$out/.py.err"; }
# Interrupted, hung up on or ended from outside: what is running goes with this script.
# (Each start is in a session of its own, so the terminal's Ctrl-C does not reach it.)
trap '[ -z "$cur" ] || stop_session "$cur" || echo "ws-bench: interrupted, and not all of what was running could be stopped: $(members "$cur")" >&2; rm -rf "$work"; exit 130' INT TERM HUP
trap 'rm -rf "$work"' EXIT

# Start a program as this script starts every one: told it has nobody to ask, its input
# closed, its output in files, in a session of its own, and for no longer than the
# deadline to end and to leave nothing running in that session. Past it the run is over:
# see overdue.
supervised() { # <name> <stdout file> <stderr file> <program> [args...]
  local name=$1 so=$2 se=$3 pid waited=0 rc
  shift 3
  WS_NONINTERACTIVE=1 setsid "$@" >"$so" 2>"$se" </dev/null &
  pid=$!
  cur=$pid
  # (jobs -r, not kill -0: once bash has collected the child its number may be another's.)
  while [ -n "$(jobs -rp)" ]; do
    [ "$waited" -lt $((deadline * 10)) ] || overdue "$name" "$pid" "$so" "$se" "not finished" "$@"
    sleep 0.1
    waited=$((waited + 1))
  done
  wait "$pid"
  rc=$?
  # The program ending is not the start ending: what it left in its session is part of it.
  # (The session keeps the number while anything is in it, so it is still this start's.)
  while [ -n "$(members "$pid")" ]; do
    [ "$waited" -lt $((deadline * 10)) ] || overdue "$name" "$pid" "$so" "$se" "ended, but left processes running in its session" "$@"
    sleep 0.1
    waited=$((waited + 1))
  done
  cur="" # nothing of it is left: its number is no longer this script's to signal
  return "$rc"
}
# A start that passed its deadline ends the run, here: what the session has running and the
# end of what it wrote are written down where that can be done, the session is stopped, and
# the script exits 1 so that nothing else is started. That it is overdue is known from the
# clock alone; the record is for a person and nothing depends on it having been written.
overdue() { # <name> <leader pid> <stdout file> <stderr file> <why> <program> [args...]
  local name=$1 pid=$2 so=$3 se=$4 why=$5 f record left
  shift 5
  record=$({
    echo "$why after $deadline s: $*"
    ps -o pid=,ppid=,stat=,etimes=,args= -g "$pid" 2>/dev/null
    for f in "$so" "$se"; do
      [ -f "$f" ] && [ -s "$f" ] && echo "-- the end of what it wrote to $(basename "$f"):" && tail -c 2000 "$f"
    done
  } 2>/dev/null)
  if stop_session "$pid"; then
    left=""
  else
    left=$(ps -o pid=,ppid=,stat=,args= -g "$pid" 2>/dev/null)
    record="$record
-- STILL RUNNING after TERM and KILL:
$left"
  fi
  wait "$pid" 2>/dev/null
  cur=""
  if [ "$diag" != "$work" ] && printf '%s\n' "$record" >"$diag/$name.timeout" 2>/dev/null; then
    echo "ws-bench: $name: $why within $deadline s (see $diag/$name.timeout)" >&2
  else
    # No --out directory yet, or the record could not be written there: it is said.
    echo "ws-bench: $name: $why within $deadline s:" >&2
    printf '%s\n' "$record" | sed 's/^/  /' >&2
  fi
  [ ! -e "$diag/$label@compare.txt" ] || echo "${name#"$label@"}: $why within $deadline s; the run ended there" >>"$diag/$label@compare.txt" 2>/dev/null
  if [ -z "$left" ]; then
    echo "ws-bench: every process of its session was stopped. The run ends here: nothing else is started." >&2
  else
    echo "ws-bench: NOT ALL OF IT COULD BE STOPPED; still running (stop them yourself):" >&2
    printf '%s\n' "$left" | sed 's/^/  /' >&2
    echo "ws-bench: the run ends here: nothing else is started." >&2
  fi
  echo "ws-bench: (a process that had made a session of its own is not seen by this)" >&2
  tidy
  exit 1
}
# The first line a program answers with (its version, a path), started like every other.
# The answer is left in $REPLY, not printed: a command substitution would run the start in
# a subshell, out of reach of the trap above (and of overdue's exit).
answer() { # <name> <program> [args...]
  local name=$1
  shift
  supervised "$name" "$work/answer.out" "$work/answer.err" "$@"
  REPLY=$(cat "$work/answer.out" "$work/answer.err" 2>/dev/null | head -1)
}

# A hyperfine that cannot close a program's input and read its output from a pipe would
# give it the null device or the terminal: nothing is timed with one.
supervised hyperfine-help "$work/help" /dev/null "$hf" --help || die "hyperfine --help failed: nothing is timed"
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
  WS_BENCH_MISE_CALLS="$out/$name.mise-calls" PATH="$shim:$PATH" supervised "$name.count" "$work/count.out" "$work/count.err" "$@" || true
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
  line="$name: ws exit=$ws_rc bytes=$(wc -c <"$out/.ws.out" | tr -d ' ')"
  if [ -n "$py" ]; then
    supervised "$label@$name@python.compare" "$out/.py.out" "$out/.py.err" "$py" "$pyws" "$@"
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
tidy
if grep -q DIFFERENT "$out/$label@compare.txt"; then
  echo "ws-bench: a case's two sides differ (see $out/$label@compare.txt): it was not timed" >&2
  exit 1
fi
[ "$failed" -eq 0 ] || exit 1
echo "ws-bench: $label written to $out"
