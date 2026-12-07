#!/usr/bin/env bash
# test-ws-suites.sh: scripts/ws-suites.sh (what ws-ci.yml runs) fails when either suite
# fails, skips anything, or says nothing, and passes only when both ran whole. The suites are
# stand-ins here: one line of shell each, printing what the real ones print.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
printf '#!/bin/sh\nexit 0\n' >"$T/ws"
chmod +x "$T/ws"
pass=0
fail=0

PY_OK='echo "Ran 99 tests (0 skipped)"'
NU_OK='echo "test-config-nu: 38 passed, 0 failed"'

# expect <exit status> <text its output must hold> <name> <python stand-in> <nu stand-in>
expect() {
  local want="$1" text="$2" name="$3" out rc
  out=$(WS_BIN="$T/ws" WS_SUITE_PYTHON="$4" WS_SUITE_NU="$5" bash "$ROOT/scripts/ws-suites.sh" 2>&1)
  rc=$?
  if [ "$rc" -eq "$want" ] && [[ "$out" == *"$text"* ]]; then
    pass=$((pass + 1))
  else
    printf 'FAIL %s: exit %s (want %s), output:\n%s\n' "$name" "$rc" "$want" "$out"
    fail=$((fail + 1))
  fi
}

expect 0 "nothing skipped" "both suites whole" "$PY_OK" "$NU_OK"
expect 1 "the python suite skipped tests" "a skip in the Python suite" \
  'echo "skipped 2: needs the ws binary (WS_BIN)"; echo "Ran 99 tests (2 skipped)"' "$NU_OK"
expect 1 "skipped 8: PowerShell not installed" "...and the skip is shown" \
  'echo "skipped 8: PowerShell not installed"; echo "Ran 99 tests (8 skipped)"' "$NU_OK"
expect 1 "the nushell suite skipped tests" "a skip in the Nushell suite" "$PY_OK" \
  'echo "  (no ws binary (WS_BIN): the 11 checks of the dotfile commands are skipped; CI runs them)"; echo "test-config-nu: 27 passed, 0 failed"'
expect 1 "the nushell suite skipped tests" "Nushell absent (the suite's own skip, exit 0)" "$PY_OK" \
  'echo "nu not installed: skipped (CI installs the pinned nu)"'
expect 1 "the python suite exited 1" "a failing Python suite, piped into tee" \
  'echo "Ran 99 tests (0 skipped)"; echo "FAILED (1 of 17 test classes)"; exit 1' "$NU_OK"
expect 1 "the nushell suite exited 1" "a failing Nushell suite" "$PY_OK" \
  'echo "test-config-nu: 37 passed, 1 failed"; exit 1'
expect 1 "printed no result line" "a suite that says nothing and exits 0" 'true' "$NU_OK"
expect 1 "the python suite exited 3" "a suite that dies before its result" 'exit 3' "$NU_OK"
# Both are reported, not only the first: a skip in each.
expect 1 "the nushell suite skipped tests" "a skip in both: the second is still run and reported" \
  'echo "skipped 1: x"; echo "Ran 9 tests (1 skipped)"' 'echo "skipped"; echo "test-config-nu: 1 passed, 0 failed"'
out=$(WS_BIN="$T/absent" bash "$ROOT/scripts/ws-suites.sh" 2>&1)
if [ $? -eq 1 ] && [[ "$out" == *"WS_BIN must name"* ]]; then pass=$((pass + 1)); else
  echo "FAIL no binary: $out"
  fail=$((fail + 1))
fi
# The workflow runs this script and no skip check of its own (a bare `! grep` does not stop
# a step: errexit ignores a command whose status is inverted).
wf="$ROOT/.github/workflows/ws-ci.yml"
if grep -qE '^\s+bash scripts/ws-suites\.sh$' "$wf" && ! grep -qE '^\s*! ' "$wf"; then pass=$((pass + 1)); else
  echo "FAIL ws-ci.yml: it must run scripts/ws-suites.sh, and hold no '! command' line"
  fail=$((fail + 1))
fi

if [ "$fail" -eq 0 ]; then
  echo "all $pass ws-suites cases passed"
else
  echo "test-ws-suites: $pass passed, $fail failed"
  exit 1
fi
