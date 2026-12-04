#!/usr/bin/env bash
# ws-pin-state.sh — what the release workflow's pin job should do with the pin PR.
#
#   ws-pin-state.sh <wanted version> <version on the pin branch> <PR is a draft: true|false|none> <production: true|false>
#
# Prints one word:
#   none     no release to propose
#   skip     the PR already proposes that release in the right state: leave it alone, so the
#            daily run does not rewrite the branch and restart its checks
#   rewrite  write the branch again (a new release, no PR yet, or a PR that must go back to draft)
#   promote  the same release, and production has been approved since: mark the PR ready and
#            retitle it, without rewriting the branch
#
# The PR's state is compared as well as its version: approving production changes no version,
# and must still move the PR.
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
  echo promote
elif [ "$production" = false ] && [ "$draft" = false ]; then
  echo rewrite
else
  echo skip
fi
