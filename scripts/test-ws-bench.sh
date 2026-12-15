#!/usr/bin/env bash
# test-ws-bench.sh: scripts/ws-bench.sh and scripts/ws-bench-report.py with stand-ins for
# hyperfine, ws, mise and Python: what it refuses, what it measures for a case, that two
# sides printing different things are reported and fail the run, and the table; and that
# nothing it starts can take itself to be at a terminal: every start is told
# WS_NONINTERACTIVE=1 and has no terminal, a start that does not finish is stopped with
# what it started at the deadline and nothing is started after it (whether or not the
# record of it could be written), a program that ends and leaves something running in its
# session has not finished, "stopped" is said only when nothing is left, and a hyperfine
# that cannot give a pipe is refused.
# The stand-ins record how they were started; none opens anything. Nothing outside a
# temporary directory is touched.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)" || exit 1
trap '[ -n "${KEEP_T-}" ] || rm -rf "$T"' EXIT
pass=0
fail=0
ok() { pass=$((pass + 1)); }
no() {
  echo "FAIL $1"
  fail=$((fail + 1))
}
check() { # <name> <command...>
  local name=$1
  shift
  if "$@"; then ok; else no "$name"; fi
}

mkdir -p "$T/bin" "$T/home/.local/bin"
# hyperfine: records the command it was given and writes a result in hyperfine 2's format.
cat >"$T/bin/hyperfine" <<'EOS'
#!/usr/bin/env bash
[ "${1-}" = --version ] && echo "hyperfine 2.0.0" && exit 0
[ "${1-}" = --help ] && [ -n "${HYPERFINE_STALLS_AT_HELP-}" ] && sleep 120
[ "${1-}" = --help ] && [ "${HYPERFINE_OLD-}" = no-input ] && echo "  --output <WHERE>  null, pipe, inherit" && exit 0
[ "${1-}" = --help ] && [ -z "${HYPERFINE_OLD-}" ] && echo "  --output <WHERE>  null, pipe, inherit" && echo "  --input <WHERE>  null" && exit 0
[ "${1-}" = --help ] && exit 0
tty=no && { [ -t 0 ] || [ -t 1 ]; } && tty=yes
echo "noninteractive=[${WS_NONINTERACTIVE-}] tty=$tty pid=$$ args=$*" >>"$HYPERFINE_LOG.seen"
if [ -n "${HYPERFINE_STALLS-}" ]; then
  # Waits on a program of its own, as hyperfine waits on what it times.
  sleep 120 &
  echo "$!" >"$HYPERFINE_LOG.child"
  wait
fi
while [ $# -gt 1 ]; do
  case $1 in
  --export-json) json=$2 && shift ;;
  --command-name) name=$2 && shift ;;
  esac
  shift
done
echo "$name|$1" >>"$HYPERFINE_LOG"
printf '{"results":[{"command":"x","summary":{"time_wall_clock":{"unit":"second","count":3,"mean":0.0125,"stddev":0.0005,"median":0.012,"min":0.012,"max":0.013}}}]}\n' >"$json"
EOS
cat >"$T/home/.local/bin/ws" <<'EOS'
#!/bin/sh
# How it was started, as a program that opens a picker for a person would judge it.
tty=no && { [ -t 0 ] || [ -t 1 ]; } && tty=yes
would=no && [ -t 0 ] && [ -t 1 ] && [ "${WS_NONINTERACTIVE-}" != 1 ] && would=would
echo "noninteractive=[${WS_NONINTERACTIVE-}] tty=$tty picker=$would pid=$$ args=$*" >>"${WS_SEEN:-/dev/null}"
[ -n "${WS_VERSION_STALLS-}" ] && [ "$1" = --version ] && sleep 120
[ "$1" = --version ] && echo "ws 9.9.9 (test)" && exit 0
# What it hands on to (as ws does to its Python) is started the same way.
[ -z "${WS_SEEN-}" ] || sh -c 'echo "noninteractive=[${WS_NONINTERACTIVE-}] tty=$( { [ -t 0 ] || [ -t 1 ]; } && echo yes || echo no)" >>"$WS_SEEN.under"'
[ -n "${WS_SAYS_THEN_STALLS-}" ] && [ "$1" = "$WS_SAYS_THEN_STALLS" ] && echo "said before waiting" && sleep 120
[ -n "${WS_STALLS-}" ] && [ "$1" = "$WS_STALLS" ] && sleep 120
# Ends, leaving something running in its session that holds none of its output.
[ -n "${WS_LEAVES-}" ] && [ "$1" = "$WS_LEAVES" ] && { sleep 120 >/dev/null 2>&1 &
  echo "$!" >"$WS_SEEN.left"; }
# From its Nth start with these arguments on (a program that the comparison finds well
# and the timing does not).
[ -n "${WS_STALLS_FROM-}" ] && [ "$(grep -c " args=$*\$" "$WS_SEEN")" -ge "$WS_STALLS_FROM" ] && sleep 120
echo "ws ran: $*"
mise -C "$HOME" dot status --json >/dev/null
exit 0
EOS
printf '#!/bin/sh\necho "noninteractive=[${WS_NONINTERACTIVE-}] tty=$( { [ -t 0 ] || [ -t 1 ]; } && echo yes || echo no) args=$*" >>"${WS_SEEN:-/dev/null}.mise"\ncase "$*" in *"which python3"*) echo "%s/bin/python3";; --version) echo "2026.12.0 test";; esac\nexit 0\n' "$T" >"$T/bin/mise"
printf '#!/bin/sh\necho "noninteractive=[${WS_NONINTERACTIVE-}] tty=$( { [ -t 0 ] || [ -t 1 ]; } && echo yes || echo no) args=$*" >>"${WS_SEEN:-/dev/null}.python"\n[ "$1" = --version ] && echo "Python 3.14.0" && exit 0\n[ "$1" = -c ] && exit 0\nshift\necho "ws ran: $*"\nexit 0\n' >"$T/bin/python3"
printf 'print("the python")\n' >"$T/ws.py"
# ps, which can be made to go on showing one process (a number no process can have) in
# whatever it is asked about: something that could not be stopped.
printf '#!/bin/sh\n[ -z "${PS_FAILS-}" ] || exit 1\n/usr/bin/ps "$@"\n[ -z "${PS_SHOWS_ONE_LEFT-}" ] || echo "4999999 S"\nexit 0\n' >"$T/bin/ps"
chmod +x "$T/bin/"* "$T/home/.local/bin/ws"
bench() { HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" "$@"; }

# What it refuses, each with exit 2 and nothing measured.
for args in "--out $T/o -- a|help" "--label x -- a|help" "--label x --out $T/o" "--label x/y --out $T/o -- a|help" \
  "--label x --out $T/o -- no-bar-here" "--label x --out $T/o --runs 1 -- a|help" "--label x --out $T/o --frobnicate -- a|help"; do
  # shellcheck disable=SC2086
  bench $args >/dev/null 2>&1
  [ $? -eq 2 ] && [ ! -e "$T/hf.log" ] && ok || no "refuses: $args"
done
bench --label x --out "$T/o" --ws "$T/absent" -- 'a|help' >/dev/null 2>&1
check "refuses a binary that is not there" [ $? -eq 2 ]

# A workspace command is timed only among stand-ins: refused before anything is started.
: >"$T/ws.seen"
out=$(bench --label x --out "$T/ws-case" --runs 3 -- 'list|open --list' 2>&1)
check "a workspace case with no stand-ins named is refused" [ $? -eq 2 ]
check "...saying so" grep -q "is a workspace command: it is timed only among stand-ins" <<<"$out"
for odd in 'x| open --list' "x|open$(printf '\t')--list" 'x|  resume'; do
  bench --label x --out "$T/ws-case" --runs 3 -- "$odd" >/dev/null 2>&1
  check "...however the words are spaced ($odd)" [ $? -eq 2 ]
done
bench --label x --out "$T/not-ws-case" --runs 3 -- 'c|complete open' 'o|opener' >/dev/null 2>&1
check "a case whose first word is another command is not a workspace case" [ $? -eq 0 ]
# A case that starts a workload and writes a record: a scratch state directory, and stand-ins.
: >"$T/ws.seen"
for workload in 'w|runs start -- true' 'w|runs rerun latest' 'w|bench run true'; do
  out=$(env -u WS_STATE_DIR HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" \
    --label x --out "$T/workload-case" --runs 3 --stand-ins "$T/bin" -- "$workload" 2>&1)
  check "a workload case with no scratch state directory is refused ($workload)" [ $? -eq 2 ] && grep -q "starts a workload and writes a record" <<<"$out"
  out=$(WS_STATE_DIR="$T" HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" \
    --label x --out "$T/workload-case" --runs 3 -- "$workload" 2>&1)
  check "...and one with no stand-ins named ($workload)" [ $? -eq 2 ] && grep -q "timed only among stand-ins" <<<"$out"
done
check "...and nothing was started or written" [ ! -s "$T/ws.seen" ] && [ ! -e "$T/workload-case" ]
bench --label x --out "$T/not-workload" --runs 3 -- 'l|runs list' 'b|bench list' >/dev/null 2>&1
check "a runs or bench case that starts nothing is not a workload case" [ $? -eq 0 ]
# A case of backup, services or debug: stand-ins, a scratch state and configuration
# directory, and no restic, process-compose, rr or pueue setting; backup config never.
: >"$T/ws.seen"
mkdir -p "$T/scratch-state" "$T/scratch-cfg"
tools() { # <PATH> <env assignments...> -- <case>: the script's status and what it said
  local path=$1
  shift
  local -a vars=()
  while [ "$1" != -- ]; do
    vars+=("$1")
    shift
  done
  shift
  env -u WS_STATE_DIR -u WS_CONFIG_DIR HOME="$T/home" PATH="$path" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" "${vars[@]}" \
    bash "$ROOT/scripts/ws-bench.sh" --label x --out "$T/tool-case" --runs 3 --stand-ins "$T/bin" -- "$@" 2>&1
}
for tool_case in 'b|backup snapshots' 's|services' 'd|debug record -- true'; do
  out=$(tools "$T/bin:/usr/bin:/bin" -- "$tool_case")
  check "a tool case with no scratch state or configuration directory is refused ($tool_case)" [ $? -eq 2 ] && grep -q "starts restic, process-compose or rr: it is timed only with a scratch state and configuration directory" <<<"$out"
  out=$(tools "$T/bin:/usr/bin:/bin" WS_STATE_DIR="$T/scratch-state" -- "$tool_case")
  check "...or with a state directory alone ($tool_case)" [ $? -eq 2 ]
  out=$(tools "$T/bin:/usr/bin:/bin" WS_STATE_DIR="$T/scratch-state" WS_CONFIG_DIR="$T/scratch-cfg" RESTIC_PASSWORD=x -- "$tool_case")
  check "...and with a restic setting in the environment ($tool_case)" [ $? -eq 2 ] && grep -q "and RESTIC_PASSWORD is set: no setting of theirs may reach a measurement" <<<"$out"
  out=$(tools "$T/bin:/usr/bin:/bin" WS_STATE_DIR="$T/scratch-state" WS_CONFIG_DIR="$T/scratch-cfg" _RR_TRACE_DIR=/x -- "$tool_case")
  check "...or an rr one ($tool_case)" [ $? -eq 2 ] && grep -q "_RR_TRACE_DIR is set" <<<"$out"
done
mkdir -p "$T/tools-elsewhere" && printf '#!/bin/sh\nexit 0\n' >"$T/tools-elsewhere/restic" && chmod +x "$T/tools-elsewhere/restic"
out=$(tools "$T/bin:$T/tools-elsewhere:/usr/bin:/bin" WS_STATE_DIR="$T/scratch-state" WS_CONFIG_DIR="$T/scratch-cfg" -- 'b|backup snapshots')
check "a tool case with restic outside the stand-ins is refused" [ $? -eq 2 ] && grep -q "restic on PATH is $T/tools-elsewhere/restic, not a stand-in" <<<"$out"
out=$(env WS_STATE_DIR="$T/scratch-state" WS_CONFIG_DIR="$T/scratch-cfg" HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" \
  bash "$ROOT/scripts/ws-bench.sh" --label x --out "$T/tool-case" --runs 3 -- 's|services' 2>&1)
check "...and one with no stand-ins named" [ $? -eq 2 ] && grep -q "timed only among stand-ins" <<<"$out"
out=$(tools "$T/bin:/usr/bin:/bin" WS_STATE_DIR="$T/scratch-state" WS_CONFIG_DIR="$T/scratch-cfg" -- 'c|backup config')
check "a case of backup config is never timed" [ $? -eq 2 ] && grep -q "opens an editor: it is never timed" <<<"$out"
check "...and nothing was started or written" [ ! -s "$T/ws.seen" ] && [ ! -e "$T/tool-case" ]
system_tool=""
for f in /usr/bin/mise /usr/bin/restic /usr/bin/process-compose /usr/bin/rr /bin/mise /bin/restic /bin/process-compose /bin/rr; do
  [ ! -e "$f" ] || system_tool=$f
done
if [ -n "$system_tool" ]; then
  echo "  --  a tool case among stand-ins: not shown here ($system_tool is a system program, and rightly refused)"
else
  tools "$T/bin:/usr/bin:/bin" WS_STATE_DIR="$T/scratch-state" WS_CONFIG_DIR="$T/scratch-cfg" -- 'b|backup snapshots' >/dev/null
  check "a tool case among stand-ins, with scratch directories, is timed" [ $? -eq 0 ]
fi
rm -rf "$T/tool-case"
: >"$T/ws.seen"
rm -f "$T/hf.log"
mkdir -p "$T/standins-first" && cp "$T/bin/mise" "$T/standins-first/hc"
out=$(HOME="$T/home" PATH="$T/standins-first:$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" \
  --label x --out "$T/ws-case" --runs 3 --stand-ins "$T/standins-first" -- 'list|open --list' 2>&1)
check "a tool behind the stand-ins on PATH is refused too" [ $? -eq 2 ] && grep -q "mise on PATH is $T/bin/mise" <<<"$out"
mkdir -p "$T/here" && cp "$T/bin/mise" "$T/here/hc"
out=$(cd "$T/here" && HOME="$T/home" PATH="$T/standins-first:$T/bin-no-mise:/usr/bin:/bin:" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" \
  --label x --out "$T/ws-case" --runs 3 --stand-ins "$T/standins-first" -- 'list|open --list' 2>&1)
check "...and one in the current directory, when PATH ends with an empty entry" [ $? -eq 2 ] && grep -q "hc on PATH is ./hc" <<<"$out"
mkdir -p "$T/standins" "$T/elsewhere"
printf '#!/bin/sh\nexit 0\n' >"$T/elsewhere/hc"
chmod +x "$T/elsewhere/hc"
out=$(HOME="$T/home" PATH="$T/bin:$T/elsewhere:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" \
  --label x --out "$T/ws-case" --runs 3 --stand-ins "$T/standins" -- 'r|resume --list' 2>&1)
check "a workspace case with a tool outside the stand-ins is refused" [ $? -eq 2 ]
check "...naming the tool and where it is" grep -q "hc on PATH is $T/elsewhere/hc, not a stand-in" <<<"$out"
check "...and nothing was started or written" [ ! -s "$T/ws.seen" ] && [ ! -e "$T/ws-case" ] && [ ! -e "$T/hf.log" ]
# Among stand-ins (mise and hyperfine's stand-ins here are in the one directory) it runs.
out=$(HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" bash "$ROOT/scripts/ws-bench.sh" \
  --label x --out "$T/ws-case" --runs 3 --stand-ins "$T/bin" -- 'list|open --list' 2>&1)
among_rc=$?
# (Where the system's own directories hold one of the tools, that is a refusal too, and
# rightly: then this has nothing to show.)
if ls /usr/bin/hc /usr/bin/zellij /usr/bin/zoxide /usr/bin/mise /usr/bin/fzf /bin/hc /bin/zellij /bin/zoxide /bin/mise /bin/fzf >/dev/null 2>&1; then
  echo "  --  a workspace case among stand-ins: not shown here (a tool is in /usr/bin or /bin)"
else
  check "a workspace case among stand-ins is timed" [ "$among_rc" -eq 0 ]
fi
rm -f "$T/hf.log"

# One side only: the binary, the parts, and how often mise was started.
out=$(bench --label before --out "$T/one" --runs 3 --warmup 0 -- 'help|help' 'complete-op|complete op' 2>&1)
check "a run with the binary alone succeeds" [ $? -eq 0 ]
check "...and says where it wrote" grep -q "before written to $T/one" <<<"$out"
for f in before@help@ws before@complete-op@ws before@part@ws-starts before@part@mise-starts before@part@mise-finds-python before@part@mise-dot-status; do
  check "writes $f.json" [ -s "$T/one/$f.json" ]
done
check "no Python result without --python-ws" [ ! -e "$T/one/before@help@python.json" ]
check "the binary is timed with the case's arguments" grep -qxF "before@complete-op@ws|'$T/home/.local/bin/ws' complete op" "$T/hf.log"
check "counts the binary's mise starts" grep -qx -- "-C $T/home dot status --json" "$T/one/before@help@ws.mise-calls"
check "records the host" grep -q '^ws: ws 9.9.9 (test)$' "$T/one/before@host.txt"
check "records what each case printed" grep -q '^help: ws exit=0 bytes=13$' "$T/one/before@compare.txt"
check "leaves nothing else behind" [ -z "$(find "$T/one" -name '.*' -mindepth 1)" ]

# Both sides, printing the same: timed, compared, counted.
: >"$T/hf.log"
bench --label b --out "$T/two" --python-ws "$T/ws.py" --runs 3 -- 'help|help' >/dev/null 2>&1
check "a run with both sides succeeds when they agree" [ $? -eq 0 ]
check "...and says they agree" grep -q 'output and status: same$' "$T/two/b@compare.txt"
check "the Python is timed directly" grep -qxF "b@help@python|'$T/bin/python3' '$T/ws.py' help" "$T/hf.log"
check "the Python's mise starts are counted too (none)" [ -e "$T/two/b@help@python.mise-calls" ] && [ ! -s "$T/two/b@help@python.mise-calls" ]

# Both sides, printing different things: said, and the run fails.
printf '#!/bin/sh\n[ "$1" = --version ] && echo "Python 3.14.0" && exit 0\n[ "$1" = -c ] && exit 0\necho "something else"\nexit 0\n' >"$T/bin/python3"
out=$(bench --label c --out "$T/three" --python-ws "$T/ws.py" --runs 3 -- 'help|help' 2>&1)
check "two sides that differ fail the run" [ $? -eq 1 ]
check "...and it says why" grep -q "two sides differ" <<<"$out"
check "...and where" grep -q 'output and status: DIFFERENT (not timed)$' "$T/three/c@compare.txt"
check "...and neither side of that case is timed" [ ! -e "$T/three/c@help@ws.json" ] && [ ! -e "$T/three/c@help@python.json" ]

# A space in a path is one word to hyperfine, and a label with hyphens stays one label.
mkdir -p "$T/sp ace/home/.local/bin"
cp "$T/home/.local/bin/ws" "$T/sp ace/home/.local/bin/ws"
printf '#!/bin/sh\necho "noninteractive=[${WS_NONINTERACTIVE-}] tty=$( { [ -t 0 ] || [ -t 1 ]; } && echo yes || echo no) args=$*" >>"${WS_SEEN:-/dev/null}.python"\n[ "$1" = --version ] && echo "Python 3.14.0" && exit 0\n[ "$1" = -c ] && exit 0\nshift\necho "ws ran: $*"\nexit 0\n' >"$T/bin/python3"
: >"$T/hf.log"
HOME="$T/sp ace/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" bash "$ROOT/scripts/ws-bench.sh" \
  --label pr-before --out "$T/four" --runs 3 -- 'help|help' >/dev/null 2>&1
check "a home with a space in it" [ $? -eq 0 ]
check "...is quoted as one word for hyperfine" grep -qxF "pr-before@help@ws|'$T/sp ace/home/.local/bin/ws' help" "$T/hf.log"
(cd "$T" && bench --label rel --out relative-out --runs 3 -- 'help|help' >/dev/null 2>&1)
check "a relative --out is made absolute (a child that changes directory still finds the stand-in)" \
  grep -q "dot status --json" "$T/relative-out/rel@help@ws.mise-calls"
for args in 'a|open "two words"' 'a|open *' 'a|open a\b' "a|open 'x'"; do
  bench --label x --out "$T/o2" -- "$args" >/dev/null 2>&1
  check "refuses arguments that are not plain words: $args" [ $? -eq 2 ]
done
printf '#!/usr/bin/env bash\n[ "${1-}" = --version ] && echo "hyperfine 2.0.0" && exit 0\n[ "${1-}" = --help ] && echo "--output pipe --input null" && exit 0\nexit 1\n' >"$T/bin/hyperfine-fails"
chmod +x "$T/bin/hyperfine-fails"
WS_BENCH_HYPERFINE="$T/bin/hyperfine-fails" bench --label x --out "$T/five" --runs 3 -- 'help|help' >/dev/null 2>&1
check "a hyperfine that fails makes the run fail" [ $? -eq 1 ]

# Nothing started can take itself to be at a terminal.
rm -f "$T"/ws.seen* "$T/hf.log.seen"
unset WS_NONINTERACTIVE
# Under a terminal of its own where there is the means (script(1)): then "no terminal" is
# something the script did, not something the test's own surroundings happened to give.
run_six="HOME='$T/home' PATH='$T/bin:/usr/bin:/bin' HYPERFINE_LOG='$T/hf.log' WS_SEEN='$T/ws.seen' bash '$ROOT/scripts/ws-bench.sh' --label n --out '$T/six' --python-ws '$T/ws.py' --runs 3 -- 'help|help'"
if command -v script >/dev/null && script -qec true /dev/null >/dev/null 2>&1; then
  script -qec "$run_six" /dev/null >/dev/null 2>&1
  check "a run on a terminal succeeds" [ $? -eq 0 ]
else
  echo "  --  no script(1): the run below has no terminal to keep from its programs"
  bash -c "$run_six" >/dev/null 2>&1
  check "a run for the checks below succeeds" [ $? -eq 0 ]
fi
all_told() { [ -s "$1" ] && [ -z "$(grep -Ev '^noninteractive=\[1\] tty=no( |$)' "$1")" ]; }
check "the binary was started for its version, the comparison and the count" [ "$(wc -l <"$T/ws.seen")" -ge 3 ]
check "every start of the binary, its version included, was told it has nobody to ask and had no terminal" all_told "$T/ws.seen"
check "...and would not have opened a picker" [ -z "$(grep -v 'picker=no' "$T/ws.seen")" ]
check "every start of the Python, its version included" all_told "$T/ws.seen.python"
check "every start of mise (its version, the interpreter's path, what a program asks of it)" all_told "$T/ws.seen.mise"
check "what a started program starts in turn (a forwarded command's Python)" all_told "$T/ws.seen.under"
check "every start of hyperfine" all_told "$T/hf.log.seen"
check "hyperfine is told to close the input and read the output from a pipe, every time it times" \
  [ "$(grep -c -- '--input null --output pipe' "$T/hf.log.seen")" -eq "$(grep -c -- '--command-name' "$T/hf.log.seen")" ]

out=$(HYPERFINE_OLD=1 bench --label x --out "$T/seven" --runs 3 -- 'help|help' 2>&1)
check "a hyperfine that cannot give a program a pipe is refused" [ $? -eq 2 ]
check "...and it says so" grep -q "cannot send a program's output to a pipe" <<<"$out"
check "...before anything is written" [ ! -e "$T/seven" ]
out=$(HYPERFINE_OLD=no-input bench --label x --out "$T/seven" --runs 3 -- 'help|help' 2>&1)
check "a hyperfine that cannot close a program's input is refused" [ $? -eq 2 ]
check "...and it says so" grep -q "cannot close a program's input" <<<"$out"
start=$SECONDS
out=$(HYPERFINE_STALLS_AT_HELP=1 bench --label x --out "$T/seven" --runs 3 --deadline 2 -- 'help|help' 2>&1)
check "a hyperfine that never answers --help is stopped and the run ends" [ $? -eq 1 ] && [ $((SECONDS - start)) -lt 25 ]
check "...and what it had running is said, there being nowhere yet to keep it" grep -q 'not finished after 2 s' <<<"$out"
check "...and nothing was written" [ ! -e "$T/seven" ]

# A program that does not finish (it waits, as a picker would): stopped at the deadline.
: >"$T/ws.seen"
start=$SECONDS
out=$(WS_STALLS=help bench --label s --out "$T/eight" --runs 3 --deadline 2 -- 'help|help' 'other|complete op' 2>&1)
check "a case that does not finish fails the run" [ $? -eq 1 ]
check "...within the deadline, not after two minutes" [ $((SECONDS - start)) -lt 25 ]
check "...and says which" grep -q 's@help@ws.compare: not finished within 2 s' <<<"$out"
check "...and that it was stopped, having looked" grep -q 'every process of its session was stopped' <<<"$out"
check "...in the compare file too" grep -q '^help@ws.compare: not finished within 2 s; the run ended there$' "$T/eight/s@compare.txt"
check "...with the processes it stopped written down" grep -q 'not finished after 2 s' "$T/eight/s@help@ws.compare.timeout"
check "...and it was not timed" [ ! -e "$T/eight/s@help@ws.json" ]
check "the run ended there: the case after it was neither compared nor timed" [ ! -e "$T/eight/s@other@ws.json" ] && ! grep -q '^other' "$T/eight/s@compare.txt"
check "...the start that waited is the last start of the binary" [ "$(tail -1 "$T/ws.seen" | sed 's/.* args=//')" = help ]
check "...and nothing it leaves in the directory is left" [ -z "$(find "$T/eight" -name '.*' -mindepth 1)" ]
stalled=$(sed -n 's/.* pid=\([0-9]*\) args=help$/\1/p' "$T/ws.seen" | head -1)
check "the program that waited is no longer running" sh -c "[ -n '$stalled' ] && ! kill -0 '$stalled' 2>/dev/null"
# The run ends at the deadline whether or not the record could be written (here its name
# is taken by a directory).
: >"$T/ws.seen"
: >"$T/hf.log"
mkdir -p "$T/norecord/s@help@ws.compare.timeout"
out=$(WS_STALLS=help bench --label s --out "$T/norecord" --runs 3 --deadline 2 -- 'help|help' 'other|complete op' 2>&1)
check "a start whose record cannot be written still fails the run" [ $? -eq 1 ]
check "...the record is said instead" grep -q '^  not finished after 2 s' <<<"$out"
check "...and nothing is started after it" [ "$(tail -1 "$T/ws.seen" | sed 's/.* args=//')" = help ] && ! grep -q '@help@ws|\|@other@' "$T/hf.log"
# A program that ends and leaves something running in its session has not finished.
: >"$T/ws.seen"
start=$SECONDS
out=$(WS_LEAVES=help bench --label l --out "$T/leaves" --runs 3 --deadline 2 -- 'help|help' 'other|complete op' 2>&1)
check "a program that ends leaving a process in its session fails the run" [ $? -eq 1 ] && [ $((SECONDS - start)) -lt 25 ]
check "...and says that is why" grep -q 'l@help@ws.compare: ended, but left processes running in its session within 2 s' <<<"$out"
left=$(cat "$T/ws.seen.left" 2>/dev/null)
check "...what it left is stopped" sh -c "[ -n '$left' ] && ! kill -0 '$left' 2>/dev/null"
check "...and named in the record" grep -q "^ *$left .*sleep 120" "$T/leaves/l@help@ws.compare.timeout"
check "...and nothing is started after it" [ "$(tail -1 "$T/ws.seen" | sed 's/.* args=//')" = help ]
# A ps that cannot list a session would make every session look empty: refused.
: >"$T/ws.seen"
out=$(PS_FAILS=1 bench --label p --out "$T/nops" --runs 3 -- 'help|help' 2>&1)
check "a ps that cannot list a session's processes is refused" [ $? -eq 2 ]
check "...saying so, before anything is started or written" grep -q "ps cannot list a session's processes" <<<"$out" && [ ! -s "$T/ws.seen" ] && [ ! -e "$T/nops" ]
# Something that is still there after TERM and KILL: said, not passed over.
out=$(PS_SHOWS_ONE_LEFT=1 bench --label u --out "$T/unstopped" --runs 3 --deadline 1 -- 'help|help' 2>&1)
check "a session that cannot be emptied fails the run" [ $? -eq 1 ]
check "...and it does not say it was stopped" [ -z "$(grep 'was stopped' <<<"$out")" ]
check "...it says that not all of it could be" grep -q "NOT ALL OF IT COULD BE STOPPED" <<<"$out"
check "...and names what is left" grep -q '^  4999999 S$' <<<"$out"
start=$SECONDS
out=$(HYPERFINE_STALLS=1 bench --label h --out "$T/nine" --runs 3 --deadline 2 -- 'help|help' 2>&1)
check "a hyperfine that does not finish fails the run" [ $? -eq 1 ]
check "...within the deadline" [ $((SECONDS - start)) -lt 25 ]
waited=$(sed -n 's/.* pid=\([0-9]*\) args=-N .*/\1/p' "$T/hf.log.seen" | tail -1)
check "...and it is no longer running" sh -c "[ -n '$waited' ] && ! kill -0 '$waited' 2>/dev/null"
under=$(cat "$T/hf.log.child" 2>/dev/null)
check "...nor is the program it was waiting on" sh -c "[ -n '$under' ] && ! kill -0 '$under' 2>/dev/null"

# What a stopped program had written is kept with the record of it.
out=$(WS_SAYS_THEN_STALLS=help bench --label w --out "$T/twelve" --runs 3 --deadline 2 -- 'help|help' 2>&1)
check "a program that wrote and then waited fails the run" [ $? -eq 1 ]
check "...and what it had written is in the record" grep -q 'said before waiting' "$T/twelve/w@help@ws.compare.timeout"
bench --label w --out "$T/twelve" --runs 3 --deadline 2 -- 'help|help' >/dev/null 2>&1
check "a later run into the same directory that finishes leaves no record of a stall" [ -z "$(find "$T/twelve" -name 'w@*.timeout')" ]

# A version that is never answered is a failure too, not an empty line.
start=$SECONDS
WS_VERSION_STALLS=1 bench --label v --out "$T/thirteen" --runs 3 --deadline 2 -- 'help|help' >/dev/null 2>&1
check "a version that is never answered fails the run" [ $? -eq 1 ]
check "...there, before anything is timed" [ ! -e "$T/thirteen/v@host.txt" ] && [ -z "$(find "$T/thirteen" -name '*.json')" ]
check "...with the record of it" grep -q 'not finished after 2 s' "$T/thirteen/v@host-ws.timeout"

# Interrupted from outside (a person's Ctrl-C reaches only this script: what it started is
# in sessions of its own), it takes what it has running with it.
: >"$T/ws.seen"
WS_STALLS=help HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" HYPERFINE_LOG="$T/hf.log" WS_SEEN="$T/ws.seen" \
  bash "$ROOT/scripts/ws-bench.sh" --label i --out "$T/fourteen" --runs 3 --deadline 60 -- 'help|help' >/dev/null 2>&1 &
bench_pid=$!
for _ in $(seq 100); do grep -q 'args=help$' "$T/ws.seen" && break || sleep 0.1; done
stalled=$(sed -n 's/.* pid=\([0-9]*\) args=help$/\1/p' "$T/ws.seen" | head -1)
check "(the program is waiting)" sh -c "[ -n '$stalled' ] && kill -0 '$stalled' 2>/dev/null"
kill -TERM "$bench_pid"
wait "$bench_pid"
check "an interrupted run ends as interrupted" [ $? -eq 130 ]
sleep 0.3
check "...and what it had running is stopped with it" sh -c "[ -n '$stalled' ] && ! kill -0 '$stalled' 2>/dev/null"

# With the real hyperfine, where there is one: the timed starts themselves.
real=$(PATH="${WS_TEST_REAL_PATH:-$PATH}" command -v hyperfine || true)
if [ -n "$real" ] && "$real" --help 2>/dev/null | grep -q -- '--output'; then
  : >"$T/ws.seen"
  WS_BENCH_HYPERFINE="$real" bench --label r --out "$T/ten" --runs 3 --warmup 1 -- 'help|help' >/dev/null 2>&1
  check "a run with the real hyperfine succeeds" [ $? -eq 0 ]
  check "...which started the program at least five times" [ "$(wc -l <"$T/ws.seen")" -ge 5 ]
  check "...each told it has nobody to ask, with no terminal" [ -z "$(grep -v '^noninteractive=\[1\] tty=no picker=no ' "$T/ws.seen")" ]
  : >"$T/ws.seen"
  start=$SECONDS
  # The comparison (the stand-in's first start with the case's words) passes; hyperfine's own starts of it wait.
  out=$(WS_STALLS_FROM=2 WS_BENCH_HYPERFINE="$real" bench --label t --out "$T/eleven" --runs 3 --warmup 0 --deadline 3 -- 'help|help' 2>&1)
  check "with the real hyperfine, a timed program that does not finish fails the run" [ $? -eq 1 ]
  check "...within the deadline" [ $((SECONDS - start)) -lt 90 ]
  check "...after the comparison had passed" grep -q '^help: ws exit=0' "$T/eleven/t@compare.txt"
  check "...and says it was hyperfine's run that was stopped" grep -q 't@help@ws: not finished within 3 s' <<<"$out"
  check "...with hyperfine and the program under it written down" grep -q 'ws help' "$T/eleven/t@help@ws.timeout"
  sleep 1
  left=0
  for p in $(sed -n 's/.* pid=\([0-9]*\) args=help$/\1/p' "$T/ws.seen"); do kill -0 "$p" 2>/dev/null && left=$((left + 1)); done
  check "...and neither hyperfine's child nor any other start of it is left running" [ "$left" -eq 0 ]
else
  echo "  --  with the real hyperfine: not run (none on PATH)"
fi

# The report.
report=$(python3 "$ROOT/scripts/ws-bench-report.py" "$T/one" "$T/two" 2>&1)
check "the report runs" [ $? -eq 0 ]
check "a row per case, a column per label and side" grep -qF '| `help` | b python | b ws | before ws |' <<<"$(sed -n 's/^| Case | \(.*\) | first.*/| `help` | \1 |/p' <<<"$report")"
check "cells are mean and deviation in milliseconds" grep -qF '12.5 ± 0.5' <<<"$report"
check "a ratio where a case has exactly two columns" grep -qE '^\| `complete-op` \|.*\| +\|$' <<<"$report"
check "the parts are listed" grep -q 'before mise-dot-status | 12.5' <<<"$report"
check "mise starts are listed" grep -qF '| before help ws | 1 | dot status --json |' <<<"$report"
report=$(python3 "$ROOT/scripts/ws-bench-report.py" "$T/one" "$T/four" 2>&1)
check "a label with a hyphen is one column, beside the other label's" grep -qF '| `help` | 12.5 ± 0.5 | 12.5 ± 0.5 | 1.00x |' <<<"$report"
check "...named whole" grep -qF '| before ws | pr-before ws |' <<<"$report"
mkdir -p "$T/dup" && cp "$T/one/before@help@ws.json" "$T/dup/"
python3 "$ROOT/scripts/ws-bench-report.py" "$T/one" "$T/dup" >/dev/null 2>&1
check "the same label, case and side from two directories is refused, not overwritten" [ $? -eq 2 ]
python3 "$ROOT/scripts/ws-bench-report.py" "$T/absent" >/dev/null 2>&1
check "the report refuses a directory that is not there" [ $? -eq 2 ]

if [ "$fail" -eq 0 ]; then
  echo "all $pass ws-bench cases passed"
else
  echo "test-ws-bench: $pass passed, $fail failed"
  exit 1
fi
