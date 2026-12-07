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
# - every PORTED command is NATIVE (or ws.py would send it to a binary that has no such
#   command of its own);
# - every NATIVE command that is not PORTED still has its branch in cli.py (or nothing
#   would serve it for a shell running ws.py, or for an older binary that forwards it).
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
native=$(sed -n '/^pub const NATIVE: &\[&str\] = &\[$/,/^\];$/p' "$rust" | grep -oE '"[a-z_-]+"' | tr -d '"' | sort)
[ -n "$ported" ] || bad "$core: no \`PORTED = frozenset({...})\` on one line"
[ -n "$native" ] || bad "$rust: no \`pub const NATIVE: &[&str] = &[ ... ];\`"
[ "$problems" -eq 0 ] || exit 1

while IFS= read -r name; do
  grep -qxF -- "$name" <<<"$native" ||
    bad "PORTED names \`$name\`, which is not in cli.rs NATIVE: a shell still running ws.py would send it to a binary that does not have it"
done <<<"$ported"

# The dispatcher's branches: `if cmd == "name":` and `if cmd in ("a", "b"):`.
served=$(grep -E '^\s*(el)?if cmd (== "|in \()' "$cli" | grep -oE '"[a-z_-]+"' | tr -d '"' | sort -u)
while IFS= read -r name; do
  grep -qxF -- "$name" <<<"$ported" && continue
  grep -qxF -- "$name" <<<"$served" ||
    bad "\`$name\` is NATIVE in cli.rs, is not in PORTED, and cli.py has no branch for it: nothing would run it for a shell still running ws.py"
done <<<"$native"

[ "$problems" -eq 0 ]
