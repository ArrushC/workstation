#!/usr/bin/env bash
# test-ws-bench.sh: scripts/ws-bench.sh and scripts/ws-bench-report.py with stand-ins for
# hyperfine, ws, mise and Python: what it refuses, what it measures for a case, that two
# sides printing different things are reported and fail the run, and the table; and that
# nothing it starts can take itself to be at a terminal: every start is told
# WS_NONINTERACTIVE=1 and has no terminal, a start that does not finish is stopped with
# what it started at the deadline, and a hyperfine that cannot give a pipe is refused.
# The stand-ins record how they were started; none opens anything. Nothing outside a
# temporary directory is touched.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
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
[ "${1-}" = --help ] && [ -z "${HYPERFINE_OLD-}" ] && echo "  --output <WHERE>  null, pipe, inherit" && echo "  --input <WHERE>  null" && exit 0
[ "${1-}" = --help ] && exit 0
tty=no && { [ -t 0 ] || [ -t 1 ]; } && tty=yes
echo "noninteractive=[${WS_NONINTERACTIVE-}] tty=$tty pid=$$ args=$*" >>"$HYPERFINE_LOG.seen"
[ -n "${HYPERFINE_STALLS-}" ] && sleep 120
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
[ "$1" = --version ] && echo "ws 9.9.9 (test)" && exit 0
# How it was started, as a program that opens a picker for a person would judge it.
tty=no && { [ -t 0 ] || [ -t 1 ]; } && tty=yes
would=no && [ -t 0 ] && [ -t 1 ] && [ "${WS_NONINTERACTIVE-}" != 1 ] && would=would
echo "noninteractive=[${WS_NONINTERACTIVE-}] tty=$tty picker=$would pid=$$ args=$*" >>"${WS_SEEN:-/dev/null}"
[ -n "${WS_STALLS-}" ] && [ "$1" = "$WS_STALLS" ] && sleep 120
# From its Nth start on (a program that the comparison finds well and the timing does not).
[ -n "${WS_STALLS_FROM-}" ] && [ "$(wc -l <"$WS_SEEN")" -ge "$WS_STALLS_FROM" ] && sleep 120
echo "ws ran: $*"
mise -C "$HOME" dot status --json >/dev/null
exit 0
EOS
printf '#!/bin/sh\ncase "$*" in *"which python3"*) echo "%s/bin/python3";; --version) echo "2026.12.0 test";; esac\nexit 0\n' "$T" >"$T/bin/mise"
printf '#!/bin/sh\n[ "$1" = --version ] && echo "Python 3.14.0" && exit 0\n[ "$1" = -c ] && exit 0\nshift\necho "ws ran: $*"\nexit 0\n' >"$T/bin/python3"
printf 'print("the python")\n' >"$T/ws.py"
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
printf '#!/bin/sh\n[ "$1" = --version ] && echo "Python 3.14.0" && exit 0\n[ "$1" = -c ] && exit 0\nshift\necho "ws ran: $*"\nexit 0\n' >"$T/bin/python3"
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
: >"$T/ws.seen"
: >"$T/hf.log.seen"
unset WS_NONINTERACTIVE
bench --label n --out "$T/six" --python-ws "$T/ws.py" --runs 3 -- 'help|help' >/dev/null 2>&1
check "a run for the checks below succeeds" [ $? -eq 0 ]
check "the binary was started for the comparison and the count" [ "$(wc -l <"$T/ws.seen")" -ge 2 ]
check "every start of it was told it has nobody to ask, and had no terminal" [ -z "$(grep -v '^noninteractive=\[1\] tty=no picker=no ' "$T/ws.seen")" ]
check "hyperfine was started with nobody to ask and no terminal" [ -z "$(grep -v '^noninteractive=\[1\] tty=no ' "$T/hf.log.seen")" ]
check "hyperfine is told to close the input and read the output from a pipe, every time" \
  [ "$(grep -c -- '--input null --output pipe' "$T/hf.log.seen")" -eq "$(wc -l <"$T/hf.log.seen")" ]
check "the caller's environment is not changed" [ -z "${WS_NONINTERACTIVE-}" ]
check "the script exports nothing of it" [ -z "$(grep -n 'export.*WS_NONINTERACTIVE' "$ROOT/scripts/ws-bench.sh")" ]

out=$(HYPERFINE_OLD=1 bench --label x --out "$T/seven" --runs 3 -- 'help|help' 2>&1)
check "a hyperfine that cannot give a program a pipe is refused" [ $? -eq 2 ]
check "...and it says so" grep -q "cannot send a program's output to a pipe" <<<"$out"
check "...before anything is written" [ ! -e "$T/seven" ]

# A program that does not finish (it waits, as a picker would): stopped at the deadline.
: >"$T/ws.seen"
start=$SECONDS
out=$(WS_STALLS=help bench --label s --out "$T/eight" --runs 3 --deadline 2 -- 'help|help' 'other|complete op' 2>&1)
check "a case that does not finish fails the run" [ $? -eq 1 ]
check "...within the deadline, not after two minutes" [ $((SECONDS - start)) -lt 60 ]
check "...and says which" grep -q 's@help@ws.compare did not finish within 2 s and was stopped' <<<"$out"
check "...in the compare file too" grep -q '^help: ws did not finish within 2 s (not timed)$' "$T/eight/s@compare.txt"
check "...with the processes it stopped written down" grep -q 'not finished after 2 s' "$T/eight/s@help@ws.compare.timeout"
check "...and it was not timed" [ ! -e "$T/eight/s@help@ws.json" ]
check "...while the case after it was" [ -s "$T/eight/s@other@ws.json" ]
stalled=$(sed -n 's/.* pid=\([0-9]*\) args=help$/\1/p' "$T/ws.seen" | head -1)
check "the program that waited is no longer running" sh -c "[ -n '$stalled' ] && ! kill -0 '$stalled' 2>/dev/null"
start=$SECONDS
out=$(HYPERFINE_STALLS=1 bench --label h --out "$T/nine" --runs 3 --deadline 2 -- 'help|help' 2>&1)
check "a hyperfine that does not finish fails the run" [ $? -eq 1 ]
check "...within the deadline" [ $((SECONDS - start)) -lt 90 ]
waited=$(sed -n 's/.* pid=\([0-9]*\) args=-N .*/\1/p' "$T/hf.log.seen" | tail -1)
check "...and it is no longer running" sh -c "[ -n '$waited' ] && ! kill -0 '$waited' 2>/dev/null"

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
  # The comparison (the stand-in's first start) passes; hyperfine's own starts wait.
  out=$(WS_STALLS_FROM=2 WS_BENCH_HYPERFINE="$real" bench --label t --out "$T/eleven" --runs 3 --warmup 0 --deadline 3 -- 'help|help' 2>&1)
  check "with the real hyperfine, a timed program that does not finish fails the run" [ $? -eq 1 ]
  check "...within the deadline" [ $((SECONDS - start)) -lt 90 ]
  check "...after the comparison had passed" grep -q '^help: ws exit=0' "$T/eleven/t@compare.txt"
  check "...and says it was hyperfine's run that was stopped" grep -q 't@help@ws did not finish within 3 s and was stopped' <<<"$out"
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
