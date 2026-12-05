#!/usr/bin/env bash
# ws-pinned.sh — does this tree pin the ws program, in the form the compatibility gate reads?
#
#   ws-pinned.sh [--base-production true|false | --base-commit <rev>] [<tree>]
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
# `--base-commit <rev>` reads that from the tree's own git history (the workflow passes the
# base branch's commit, or HEAD^ on a push); a commit that cannot be read is an error, not
# "not approved".
#
# What this cannot cover: on a pull request, the workflow runs the pull request's own copy
# of this script and of the install checks. A change to scripts/ws-* or to
# .github/workflows/ws-* is for review to catch.
set -u

TOOL="github:ArrushC/workstation"
base=false
base_commit=""
tree=.
while [ $# -gt 0 ]; do
  case "$1" in
  --base-production | --base-commit)
    [ $# -ge 2 ] || {
      echo "::error::ws-pinned.sh: $1 needs a value" >&2
      exit 1
    }
    if [ "$1" = --base-commit ]; then base_commit="$2"; else base="$2"; fi
    shift 2
    ;;
  -h | --help)
    sed -n '2,26p' "$0"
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

case "$base" in
true | false) ;;
*) fail "ws-pinned.sh: --base-production must be true or false, not '$base'." ;;
esac
if [ -n "$base_commit" ]; then
  git -C "$tree" cat-file -e "$base_commit^{commit}" 2>/dev/null ||
    fail "the base commit '$base_commit' cannot be read, so nothing says whether production was approved there. Not skipping."
  tmp="$(mktemp)" || fail "no temporary file"
  if git -C "$tree" show "$base_commit:scripts/ws-pin.sh" >"$tmp" 2>/dev/null; then
    there="$(bash "$tmp" --production 2>/dev/null)" || there=""
    rm -f "$tmp"
    case "$there" in
    true) base=true ;;
    false) ;;
    *) fail "scripts/ws-pin.sh at '$base_commit' did not say whether production is approved. Not skipping." ;;
    esac
  else
    rm -f "$tmp" # no pin script there yet: before any of this existed
  fi
fi

[ -f "$tree/config.toml" ] || fail "$tree/config.toml is missing: nothing can say whether ws is pinned."

if grep -q "^\"$TOOL\" = { version = \"" "$tree/config.toml"; then
  echo pinned
  exit 0
fi

# Named anywhere in a config mise would load, outside a comment: a pin in another spelling
# (mise reads many), under another backend, or in another file, which the install checks and
# this gate would not see. Never "unpinned", whether production is approved or not.
for f in "$tree"/config*.toml "$tree"/conf.d/*.toml "$tree"/mise*.toml "$tree"/.mise*.toml; do
  [ -f "$f" ] || continue
  if grep -v '^[[:space:]]*#' "$f" | grep -qiF "ArrushC/workstation"; then
    fail "${f#"$tree"/} names ArrushC/workstation, but not on the line scripts/ws-pin.sh writes in config.toml ('\"$TOOL\" = { version = \"...'). Written any other way, or anywhere else, the compatibility gate would not see the pin. Not skipping."
  fi
  # A quoted TOML key can spell any letter as an escape ("github:\u0041rrushC/..."), which
  # the search above does not read. No config here needs one in a key or a table name.
  if grep -v '^[[:space:]]*#' "$f" | grep -qE '^[[:space:]]*(\[+[[:space:]]*)?[^=#]*\\[uU][0-9A-Fa-f]{4}[^=]*(=|\])'; then
    fail "${f#"$tree"/} has a key or table name written with a TOML \\u escape, which could name ArrushC/workstation unseen. Not skipping."
  fi
done

here=false
if [ -f "$tree/scripts/ws-pin.sh" ]; then
  here="$(bash "$tree/scripts/ws-pin.sh" --production 2>/dev/null)" || here=""
  case "$here" in
  true | false) ;;
  *) fail "scripts/ws-pin.sh did not say whether production is approved. Not skipping." ;;
  esac
fi
if [ "$here" = true ] || [ "$base" = true ]; then
  fail "production pins are approved (PRODUCTION=1 in scripts/ws-pin.sh, here or on the base branch) and this tree pins no $TOOL. Removing the pin would switch the compatibility gate off. Not skipping."
fi

echo unpinned
