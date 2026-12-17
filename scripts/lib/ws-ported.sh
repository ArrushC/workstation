#!/usr/bin/env bash
# ws-ported.sh: who serves each ws command while the Python and the binary both exist.
#
#   ws-ported.sh <wslib/core.py> <crates/ws/src/cli.rs> <wslib/cli.py>
#
# core.py's PORTED is what the Python no longer has: a shell still running ws.py sends those
# to this host's active binary. cli.rs's NATIVE is what the binary runs itself. A command
# moves in steps (phase 2 plan, section 5): the binary gets it first, with the Python left
# as it is; its Python is deleted only after that binary is pinned. So the two lists need
# not be equal, but:
#
# - every PORTED name is NATIVE, or one of the binary's ROUTES (what it serves that is not
#   a command name: the palette, `_preview`, the usage text), or ws.py would send it to a
#   binary that has no such thing of its own;
# - every route is PORTED: cli.py has no branch for a route (they are not command names),
#   so one that is not handed to the binary would be served by nobody;
# - no route is one of cli.py's SUBCOMMANDS: a route's name is a search word like any other
#   (`ws palette` searches for "palette"), and as a subcommand it would stop being one;
# - every NATIVE command that is not PORTED still has its branch in cli.py (or nothing
#   would serve it for a shell running ws.py, or for an older binary that forwards it), and
#   where that branch loads a module named after the command, the module is there;
# - every command in either list is one of cli.py's SUBCOMMANDS (or the Python would take
#   it for the palette's search words).
#
# From stage 2.6c the Python has no command of its own: PORTED is every NATIVE command and
# every route, and cli.py has no branch, so a NATIVE command left out of PORTED would be
# served by nobody (the fourth rule). The rules about a command between its release and the
# deletion of its Python stay, true of the tree as it is.
#
# This is a necessary condition, read from text. It does not show that a branch's code
# works: a deletion is justified by the deployed pin, the dependency audit and the suites
# (phase 2 plan, section 6a). That each route reaches the binary, with its arguments, is
# held by the Python suite (test_commands.py, test_wrappers.py).
#
# Prints one line per problem and exits 1; nothing and 0 when the lists agree.
set -u

core=$1 rust=$2 cli=$3
problems=0
bad() {
  printf '%s\n' "$1"
  problems=$((problems + 1))
}

ported=$(sed -n 's/^PORTED = frozenset({\(.*\)})$/\1/p' "$core" | tr -d '" ' | tr ',' '\n' | sed '/^$/d' | sort)
# COMPLETED and SUBCOMMANDS, each `NAME = ( … )` over one or more lines, taken together.
# A declaration ends on the line that ends with `)`, its first line included: read past
# that, a one-line SUBCOMMANDS would take in whatever follows it (cli.py's ROUTES, say).
subcommands=$(awk '/^(COMPLETED|SUBCOMMANDS) = \(/ { on = 1 } on { print } on && /\)$/ { on = 0 }' "$cli" | grep -oE '"[A-Za-z0-9_-]+"' | tr -d '"' | sort -u)
native=$(sed -n '/^pub const NATIVE: &\[&str\] = &\[$/,/^\];$/p' "$rust" | grep -vE '^\s*//' | grep -oE '"[A-Za-z0-9_-]+"' | tr -d '"' | sort)
# `pub const ROUTES: &[&str] = &[ ... ];`, on one line or several (a binary before 0.1.14
# has none). A declaration that is there and gives no name is a failure, not "no routes".
routes_text=$(awk '/^pub const ROUTES: &\[&str\] = &\[/ { on = 1 } on { print } on && /\];/ { exit }' "$rust" | sed 's|//.*||')
routes=$(grep -oE '"[A-Za-z0-9_-]+"' <<<"$routes_text" | tr -d '"' | sort)
# cli.py's own list of them, `ROUTES = ( ... )` on one line.
py_routes=$(sed -n 's/^ROUTES = (\(.*\))$/\1/p' "$cli" | grep -oE '"[A-Za-z0-9_-]+"' | tr -d '"' | sort)
[ -n "$ported" ] || bad "$core: no \`PORTED = frozenset({...})\` on one line"
[ -n "$native" ] || bad "$rust: no \`pub const NATIVE: &[&str] = &[ ... ];\`"
[ -z "$routes_text" ] || [ -n "$routes" ] || bad "$rust: \`pub const ROUTES\` is declared and no name could be read from it"
[ "$routes" = "$py_routes" ] || bad "cli.rs ROUTES ($(tr '\n' ' ' <<<"$routes")) and cli.py ROUTES ($(tr '\n' ' ' <<<"$py_routes")) are not the same names"
[ "$problems" -eq 0 ] || exit 1

while IFS= read -r name; do
  grep -qxF -- "$name" <<<"$native" || grep -qxF -- "$name" <<<"$routes" ||
    bad "PORTED names \`$name\`, which is not in cli.rs NATIVE or ROUTES: a shell still running ws.py would send it to a binary that does not have it"
done <<<"$ported"
while IFS= read -r name; do
  [ -n "$name" ] || continue
  grep -qxF -- "$name" <<<"$ported" ||
    bad "\`$name\` is one of the binary's ROUTES and is not in PORTED: cli.py has no branch for a route, so nothing would serve it"
  ! grep -qxF -- "$name" <<<"$subcommands" ||
    bad "\`$name\` is one of the binary's ROUTES and one of cli.py's SUBCOMMANDS: as a command name it would no longer be a search word"
done <<<"$routes"

# The dispatcher's branches: `if cmd == "name":` and `if cmd in ("a", "b"):`.
served=$(grep -E '^\s*(el)?if cmd (== "|in \()' "$cli" | grep -oE '"[A-Za-z0-9_-]+"' | tr -d '"' | sort -u)
# The branch that loads a module named after the command (`import_module(f".{cmd}", …)`):
# the commands it names are served only while that module's file exists.
by_module=$(grep -B3 -E 'import_module\(f"\.\{cmd\}"' "$cli" | grep -E '^\s*(el)?if cmd in \(' | grep -oE '"[A-Za-z0-9_-]+"' | tr -d '"' | sort -u)
while IFS= read -r name; do
  grep -qxF -- "$name" <<<"$subcommands" ||
    bad "\`$name\` is NATIVE in cli.rs but is not one of cli.py's SUBCOMMANDS: the Python would take it for the palette's search words"
  grep -qxF -- "$name" <<<"$ported" && continue
  if ! grep -qxF -- "$name" <<<"$served"; then
    bad "\`$name\` is NATIVE in cli.rs, is not in PORTED, and cli.py has no branch for it: nothing would run it for a shell still running ws.py"
  elif grep -qxF -- "$name" <<<"$by_module" && [ ! -f "$(dirname "$cli")/$name.py" ]; then
    bad "\`$name\` is NATIVE in cli.rs, is not in PORTED, and cli.py's branch for it loads $name.py, which is not there"
  fi
done <<<"$native"

[ "$problems" -eq 0 ]
