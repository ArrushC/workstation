#!/usr/bin/env bash
# ws-pin-state.sh — what the release workflow's pin job should do with the pin PR.
#
#   ws-pin-state.sh <wanted version> <version on the pin branch> <PR is a draft: true|false|none> <production: true|false>
#
# Prints one word:
#   none     no release to propose
#   skip     the PR already proposes that release in the right state: leave it alone, so the
#            daily run does not rewrite the branch and restart its checks
#   rewrite  write the branch again, on main as it is now: a new release, no PR yet, a PR
#            that must go back to draft, or the same release with production approved since
#            (the PR is then marked ready and retitled by the same steps)
#
# The PR's state is compared as well as its version: approving production changes no version,
# and must still move the PR. It moves by being written again, never by being marked ready as
# it stands: the first live promotion (2026-12-05) marked ready a branch made before the
# approval had merged, and its checks had run against a main that was no longer main.
set -euo pipefail

[ $# -eq 4 ] || {
  echo "usage: ws-pin-state.sh <want> <have> <draft: true|false|none> <production: true|false>" >&2
  exit 2
}
want="$1" have="$2" draft="$3" production="$4"

if [ -z "$want" ]; then
  echo none
elif [ "$want" != "$have" ] || [ "$draft" = none ]; then
  echo rewrite
elif [ "$production" = true ] && [ "$draft" = true ]; then
  echo rewrite
elif [ "$production" = false ] && [ "$draft" = false ]; then
  echo rewrite
else
  echo skip
fi
