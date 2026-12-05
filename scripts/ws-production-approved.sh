#!/usr/bin/env bash
# ws-production-approved.sh — has the branch a pin PR merges into approved production pins?
#
#   ws-production-approved.sh <base-rev> [<tree>]
#
# Exits 0 when scripts/ws-pin.sh at <base-rev> says PRODUCTION is on, 1 with the reason
# otherwise. ws-compat.yml's production-pin job asks this with the base branch's tip, fetched
# when the job runs.
#
# It asks the base, never the tree it is run in. On a pull request that tree is GitHub's
# merge of the PR with the base as GitHub last computed it, which can be older than the
# base: the first live promotion (2026-12-05) marked the pin PR ready a minute after the
# approval merged, and the check read PRODUCTION=0 from a merge made before it. And a pin
# PR must not be able to approve itself, which reading its own tree would allow.
set -u

fail() {
  echo "::error::$1" >&2
  exit 1
}

if [ $# -lt 1 ] || [ -z "$1" ]; then
  fail "ws-production-approved.sh: needs the base commit to ask."
fi
base="$1"
tree="${2:-.}"

git -C "$tree" cat-file -e "$base^{commit}" 2>/dev/null ||
  fail "the base commit '$base' cannot be read, so nothing says whether production is approved."
tmp="$(mktemp)" || fail "no temporary file"
git -C "$tree" show "$base:scripts/ws-pin.sh" >"$tmp" 2>/dev/null || {
  rm -f "$tmp"
  fail "there is no scripts/ws-pin.sh at '$base': production pins are not approved there."
}
said="$(bash "$tmp" --production 2>/dev/null)" || said=""
rm -f "$tmp"
case "$said" in
true) echo "production pins are approved (on the base, $base)" ;;
false) fail "The first production pin is not approved (PRODUCTION=0 in scripts/ws-pin.sh on the base branch). This pin PR is not for merge." ;;
*) fail "scripts/ws-pin.sh at '$base' did not say whether production is approved." ;;
esac
