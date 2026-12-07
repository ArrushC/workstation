#!/usr/bin/env bash
# ws-suites.sh: the Python suite (scripts/ws/tests) and Nushell's ws (scripts/test-config-nu.sh)
# through one ws binary, with nothing skipped. ws-ci.yml runs it with the binary it has just
# built. Lint's own runs of the two suites have no binary and skip, counted, the tests that
# run a dotfile command; here a skip of any kind is a failure, because this is the one place
# those tests run.
#
#   WS_BIN=/path/to/ws scripts/ws-suites.sh
#
# Exit 1 when a suite fails, when it skips anything, or when it prints no result line at all.
# WS_SUITE_PYTHON and WS_SUITE_NU replace the two commands (scripts/test-ws-suites.sh).
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[ -n "${WS_BIN:-}" ] && [ -x "$WS_BIN" ] || {
  echo "ws-suites: WS_BIN must name the ws binary to run the suites through" >&2
  exit 1
}
export WS_BIN PYTHONDONTWRITEBYTECODE=1
OUT="$(mktemp -d)" || exit 1
trap 'rm -rf "$OUT"' EXIT
failed=0

# suite <name> <skip pattern> <result pattern> <command...>: run it, show its output, and
# hold it to: exit 0, no line matching the skip pattern, a line matching the result pattern.
suite() {
  local name="$1" skip="$2" result="$3" rc
  shift 3
  "$@" 2>&1 | tee "$OUT/$name.txt"
  rc=${PIPESTATUS[0]}
  if [ "$rc" -ne 0 ]; then
    echo "ws-suites: FAILED: the $name suite exited $rc" >&2
    failed=1
  fi
  if grep -E -- "$skip" "$OUT/$name.txt" >"$OUT/$name.skips"; then
    echo "ws-suites: FAILED: the $name suite skipped tests, and nothing may be skipped here:" >&2
    sed 's/^/  /' "$OUT/$name.skips" >&2
    failed=1
  fi
  if ! grep -qE -- "$result" "$OUT/$name.txt"; then
    echo "ws-suites: FAILED: the $name suite printed no result line" >&2
    failed=1
  fi
}

python_suite() { (cd "$ROOT/scripts/ws/tests" && python run_parallel.py); }
nu_suite() { bash "$ROOT/scripts/test-config-nu.sh"; }

if [ -n "${WS_SUITE_PYTHON:-}" ]; then
  suite python '^skipped [0-9]+: ' '^Ran [0-9]+ tests \(0 skipped\)$' bash -c "$WS_SUITE_PYTHON"
else
  suite python '^skipped [0-9]+: ' '^Ran [0-9]+ tests \(0 skipped\)$' python_suite
fi
if [ -n "${WS_SUITE_NU:-}" ]; then
  suite nushell 'skipped' '^test-config-nu: [0-9]+ passed, 0 failed$' bash -c "$WS_SUITE_NU"
else
  suite nushell 'skipped' '^test-config-nu: [0-9]+ passed, 0 failed$' nu_suite
fi

[ "$failed" -eq 0 ] || exit 1
echo "ws-suites: both suites passed through $WS_BIN with nothing skipped"
