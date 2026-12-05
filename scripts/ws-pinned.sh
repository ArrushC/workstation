#!/usr/bin/env bash
# ws-pinned.sh — does this tree pin the ws program, in the form the compatibility gate reads?
#
#   ws-pinned.sh [--base-production true|false] [<tree>]
#
# Prints `pinned` or `unpinned` and exits 0, or says why the gate must not be skipped and
# exits 1. The compatibility workflow (ws-compat.yml) asks this before it installs the
# pinned binary and runs its `check-repo` on the tree. "Not pinned, nothing to check" is a
# legitimate answer only until the first production pin; after that a tree with no pin, or
# with the pin written some other way, would switch the gate off without a word.
#
#   the pin line as scripts/ws-pin.sh writes it      -> pinned
#   the tool named in a config, but not on that line -> error (another spelling)
#   no pin, production approved (here or on the base) -> error (the pin was removed)
#   no pin, production not approved                   -> unpinned (before stage 7.2)
#
# `--base-production` is what the branch being merged into says (`ws-pin.sh --production`
# there): a change that removes the pin and the approval together is still caught.
set -u

TOOL="github:ArrushC/workstation"
base=false
tree=.
while [ $# -gt 0 ]; do
  case "$1" in
  --base-production)
    base="${2:-false}"
    shift 2
    ;;
  -h | --help)
    sed -n '2,18p' "$0"
    exit 0
    ;;
  *)
    tree="$1"
    shift
    ;;
  esac
done

fail() {
  echo "::error::$1" >&2
  exit 1
}

[ -f "$tree/config.toml" ] || fail "$tree/config.toml is missing: nothing can say whether ws is pinned."

if grep -q "^\"$TOOL\" = { version = \"" "$tree/config.toml"; then
  echo pinned
  exit 0
fi

# Named anywhere in a config outside a comment: a pin in another spelling (mise reads many),
# which the install checks and this gate would not see.
for f in config.toml config.linux.toml config.windows.toml; do
  [ -f "$tree/$f" ] || continue
  if grep -v '^[[:space:]]*#' "$tree/$f" | grep -qF "$TOOL"; then
    fail "$f names $TOOL, but not on the line scripts/ws-pin.sh writes ('\"$TOOL\" = { version = \"...'). Written any other way, the compatibility gate would not see the pin. Not skipping."
  fi
done

here=false
if [ -f "$tree/scripts/ws-pin.sh" ]; then
  here="$(bash "$tree/scripts/ws-pin.sh" --production 2>/dev/null)" || here=false
fi
if [ "$here" = true ] || [ "$base" = true ]; then
  fail "production pins are approved (PRODUCTION=1 in scripts/ws-pin.sh, here or on the base branch) and this tree pins no $TOOL. Removing the pin would switch the compatibility gate off. Not skipping."
fi

echo unpinned
