#!/usr/bin/env bash
# test-ws-ported.sh: scripts/lib/ws-ported.sh, the rule check_ws applies to the real files,
# on made-up ones: the lists equal, a command native but still served by the Python (the
# state between a release and the deletion of its Python), and each way of getting it wrong.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
pass=0
fail=0

# files <ported, comma-separated> <native, space-separated> <cli.py branches>
files() {
  printf 'X = 1\nPORTED = frozenset({%s})\nMAX = 8\n' "$(sed 's/[^,]*/"&"/g; s/,/, /g' <<<"$1")" >"$T/core.py"
  {
    echo 'pub const NATIVE: &[&str] = &['
    for name in $2; do printf '    "%s",\n' "$name"; done
    echo '];'
    echo 'pub const FORWARDED: &[&str] = &["help", "open"];'
  } >"$T/cli.rs"
  printf 'COMPLETED = ("edit", "status", "help", "runs",\n             "bench", "actions")\nSUBCOMMANDS = (*COMPLETED, "complete")\n%s\n' "$3" >"$T/cli.py"
  [ -z "${PY_ROUTES-}" ] || printf 'ROUTES = (%s)\n' "$PY_ROUTES" >>"$T/cli.py"
  rm -f "$T"/runs.py "$T"/bench.py
  touch "$T/runs.py" "$T/bench.py"
}
# expect <exit> <text in the output, or empty> <name>
expect() {
  local out rc
  out=$(bash "$ROOT/scripts/lib/ws-ported.sh" "$T/core.py" "$T/cli.rs" "$T/cli.py" 2>&1)
  rc=$?
  if [ "$rc" -eq "$1" ] && { [ -z "$2" ] || [[ "$out" == *"$2"* ]]; } && { [ "$1" -ne 0 ] || [ -z "$out" ]; }; then
    pass=$((pass + 1))
  else
    printf 'FAIL %s: exit %s (want %s)\n%s\n' "$3" "$rc" "$1" "$out"
    fail=$((fail + 1))
  fi
}

BRANCHES='    if cmd == "help":
        pass
    if cmd in ("runs", "bench"):
        from importlib import import_module

        return import_module(f".{cmd}", __package__).main(rest)
    elif cmd == "complete":
        pass'

files "edit,status" "edit status" "$BRANCHES"
expect 0 "" "the two lists equal"
files "edit,status" "edit status complete" "$BRANCHES"
expect 0 "" "native in the binary, its Python still there (between the release and the deletion)"
files "edit,status" "edit status runs bench" "$BRANCHES"
expect 0 "" "...served by a branch that names several commands"
files "edit,status,complete" "edit status complete" "$BRANCHES"
expect 0 "" "...and after the deletion, when it has joined PORTED (a leftover branch is harmless)"
files "edit,status,complete" "edit status" "$BRANCHES"
expect 1 'PORTED names `complete`, which is not in cli.rs NATIVE or ROUTES' "ported before the binary has it"
# The routes that are not command names (plan, section 6b).
THREE='"palette", "_preview", "usage"'
files "edit,status,palette,_preview,usage" "edit status" "$BRANCHES"
expect 1 'PORTED names `_preview`, which is not in cli.rs NATIVE or ROUTES' "a route ported before the binary lists any route"
PY_ROUTES=$THREE files "edit,status,palette,_preview,usage" "edit status" "$BRANCHES"
echo "pub const ROUTES: &[&str] = &[$THREE];" >>"$T/cli.rs"
expect 0 "" "the routes, ported, and the binary's by the same names"
PY_ROUTES=$THREE files "edit,status,palette,_preview,usage" "edit status" "$BRANCHES"
printf 'pub const ROUTES: &[&str] = &[\n    "palette", // the picker\n    "_preview",\n    "usage",\n];\n' >>"$T/cli.rs"
expect 0 "" "...written over several lines, with a comment"
# cli.py's ROUTES right after a one-line SUBCOMMANDS (as it is once nothing stands between
# them): the routes are not read as subcommands.
PY_ROUTES=$THREE files "edit,status,palette,_preview,usage" "edit status" ""
printf 'COMPLETED = ("edit", "status", "help", "runs",\n             "bench", "actions")\nSUBCOMMANDS = (*COMPLETED, "complete")\n\n\n# The routes that are not command names.\nROUTES = (%s)\n%s\n' "$THREE" "$BRANCHES" >"$T/cli.py"
echo "pub const ROUTES: &[&str] = &[$THREE];" >>"$T/cli.rs"
expect 0 "" "...and cli.py's ROUTES directly after its SUBCOMMANDS are not taken for subcommands"
PY_ROUTES='"palette", "_preview"' files "edit,status,palette,_preview,usage" "edit status" "$BRANCHES"
echo 'pub const ROUTES: &[&str] = &["palette", "_preview"];' >>"$T/cli.rs"
expect 1 'PORTED names `usage`' "a route the binary does not list"
PY_ROUTES=$THREE files "edit,status,palette,_preview" "edit status" "$BRANCHES"
echo "pub const ROUTES: &[&str] = &[$THREE];" >>"$T/cli.rs"
expect 1 '`usage` is one of the binary'"'"'s ROUTES and is not in PORTED' "a route the Python has no branch for and does not hand over is served by nobody"
PY_ROUTES=$THREE files "edit,status" "edit status" "$BRANCHES"
printf 'pub const ROUTES: &[&str] = &[\n    "palette",\n    "_preview",\n    "usage",\n];\n' >>"$T/cli.rs"
expect 1 '`palette` is one of the binary'"'"'s ROUTES and is not in PORTED' "...seen when the routes are written over several lines too"
PY_ROUTES='"palette", "help"' files "edit,status,palette,help" "edit status" "$BRANCHES"
echo 'pub const ROUTES: &[&str] = &["palette", "help"];' >>"$T/cli.rs"
expect 1 '`help` is one of the binary'"'"'s ROUTES and one of cli.py'"'"'s SUBCOMMANDS' "a route that is also a command name would stop being a search word"
PY_ROUTES='"palette"' files "edit,status,palette,_preview,usage" "edit status" "$BRANCHES"
echo "pub const ROUTES: &[&str] = &[$THREE];" >>"$T/cli.rs"
expect 1 'and cli.py ROUTES (palette ) are not the same names' "the two programs must name the same routes"
files "edit,status" "edit status" "$BRANCHES"
echo 'pub const ROUTES: &[&str] = &[];' >>"$T/cli.rs"
expect 1 '`pub const ROUTES` is declared and no name could be read from it' "a ROUTES that is declared and cannot be read is a failure, not no routes"
files "edit,status" "edit status actions" "$BRANCHES"
expect 1 '`actions` is NATIVE in cli.rs, is not in PORTED, and cli.py has no branch for it' "native, not ported, and the Python has no branch: served by nobody"
files "edit" "edit status actions" "$BRANCHES"
expect 1 '`status` is NATIVE' "two at once: both are reported"
files "edit,status" "edit status runs" "$BRANCHES"
rm "$T/runs.py"
expect 1 "cli.py's branch for it loads runs.py, which is not there" "a branch that loads the command's module, and the module is gone"
files "edit,status" "edit status frobnicate" "$BRANCHES
    if cmd == \"frobnicate\":
        pass"
expect 1 '`frobnicate` is NATIVE in cli.rs but is not one of cli.py'"'"'s SUBCOMMANDS' "a native command the Python would take for search words"
files "edit,status" "edit status runs2" "$BRANCHES"
expect 1 '`runs2` is NATIVE' "a name with a digit in it is read, not dropped"
files "edit,status" "edit status" "$BRANCHES"
sed -i 's|^    "edit",$|    // "zzz" comes later\n    "edit",|' "$T/cli.rs"
expect 0 "" "a comment inside NATIVE that quotes a word is not an entry"
printf 'PORTED = set()\n' >"$T/core.py"
expect 1 'no `PORTED = frozenset' "a PORTED that cannot be read is a failure, not an empty list"
files "edit" "edit" "$BRANCHES"
printf 'pub const OTHER: &[&str] = &[];\n' >"$T/cli.rs"
expect 1 'no `pub const NATIVE' "a NATIVE that cannot be read is a failure too"
# The tree from stage 2.6c on: every command and every route handed over, and cli.py with no
# branch at all (the Python serves nothing). Then a native command left out of PORTED is
# served by nobody.
PY_ROUTES=$THREE files "edit,status,complete,runs,bench,palette,_preview,usage" "edit status complete runs bench" ""
echo "pub const ROUTES: &[&str] = &[$THREE];" >>"$T/cli.rs"
expect 0 "" "everything ported, the routes too, and cli.py with no branch (stage 2.6c on)"
PY_ROUTES=$THREE files "edit,status,complete,bench,palette,_preview,usage" "edit status complete runs bench" ""
echo "pub const ROUTES: &[&str] = &[$THREE];" >>"$T/cli.rs"
expect 1 '`runs` is NATIVE in cli.rs, is not in PORTED, and cli.py has no branch for it' "...and with no branch left, a native command out of PORTED is served by nobody"

# And the real files pass, which is what lint asserts.
out=$(bash "$ROOT/scripts/lib/ws-ported.sh" "$ROOT/scripts/ws/wslib/core.py" "$ROOT/crates/ws/src/cli.rs" "$ROOT/scripts/ws/wslib/cli.py" 2>&1)
if [ $? -eq 0 ] && [ -z "$out" ]; then pass=$((pass + 1)); else
  echo "FAIL the real files: $out"
  fail=$((fail + 1))
fi

if [ "$fail" -eq 0 ]; then
  echo "all $pass ws-ported cases passed"
else
  echo "test-ws-ported: $pass passed, $fail failed"
  exit 1
fi
