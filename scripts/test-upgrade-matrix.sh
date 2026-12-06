#!/usr/bin/env bash
# test-upgrade-matrix.sh — an update started from an old revision of this checkout reaches
# `mise bootstrap` exactly once, in the tip's own update entry, and dispatches nothing twice.
#
# The one contract across history (design 8.5): an update pulls, then re-runs the *pulled*
# copy of tasks/update, and that copy does the rest. So a host at any earlier revision runs
# its own old update, which hands over to the tip's. This runs the real tasks/update of each
# revision below, in a scratch home, against a scratch origin whose tip is this tree as it
# is now (uncommitted changes included), with the real git and a stand-in mise that records
# what it is asked.
#
# For each start revision:
#   - `mise run update` is dispatched once (the stand-in runs the checkout's tasks/update,
#     as mise would), and `mise bootstrap` is reached exactly once
#   - bootstrap is called by the pulled copy (WORKSTATION_UPDATE_PULLED=1), after the pull:
#     the checkout is at the tip, and the tip's hook tasks are in place
#   - nothing the stand-in was asked was asked twice
#
# Only each revision's tree is needed, so a shallow clone fetches what it lacks. Without
# them (offline) the test is skipped locally and fails in CI.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
pass=0
fail=0

# Full commit ids: a shallow clone can fetch a commit by its whole id and by nothing shorter.
# Where the contract began; the last revision before the ws program; then each revision at
# which the ws program or its pin changed what an update installs or runs.
REVISIONS="
e00d8308c9f8da88b35a99daf0084b3c131290af:the re-run contract's first revision
732c56bca3ef57f59589e6945fc4616392eff474:the last revision before the ws program
8ea1913d8895ef3bf0ef7aa020e66e15eee6c3fe:stage 1, the forwarder
3fef75dc93c626404e20584296253ddd20b19a17:stage 2, update native
acf9f921721cf3583bce9c5b2108b2ae98a8b2da:stage 4, the baseline command
e3fbee7d396543abbe34153138f9e5ec437902c2:stage 6, reconcile native
461701389654b2d334b71a665f8e866ef428ea87:stage 7.1, the gate and the pointer
762ce8b7226b3c4eb8ad2c3a3fdfd3f7ccb41c02:the first production pin (0.1.6)
fa95987bdd86626c814634b716977b555c769d7a:the 0.1.7 pin, hooks still through the Python
"

check() { # check <name> <command...>
  local name="$1"
  shift
  if "$@"; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    echo "FAIL: $name" >&2
  fi
}

git_q() { git -c user.name=matrix -c user.email=matrix@example.invalid -c init.defaultBranch=main -c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"; }

# The stand-in mise: one line a call, and `run update` runs the checkout's task as mise does.
mkdir -p "$T/bin"
cat >"$T/bin/mise" <<'SH'
#!/bin/sh
printf '%s|pulled=%s|head=%s\n' "$*" "${WORKSTATION_UPDATE_PULLED:-}" \
  "$(git -C "$HOME/.config/mise" rev-parse HEAD 2>/dev/null)" >>"$MATRIX_LOG"
if [ "$1 ${2:-}" = "run update" ]; then exec "$HOME/.config/mise/tasks/update"; fi
exit 0
SH
chmod +x "$T/bin/mise"

# This tree as it is now, as a directory.
mkdir -p "$T/tip"
(cd "$ROOT" && git ls-files -z -co --exclude-standard | while IFS= read -r -d '' f; do
  [ -e "$f" ] || continue
  mkdir -p "$T/tip/$(dirname "$f")" && cp -P "$f" "$T/tip/$f"
done)

have() { git -C "$ROOT" cat-file -e "$1^{tree}" 2>/dev/null; }

skipped=""
while IFS=: read -r rev what; do
  [ -n "$rev" ] || continue
  id="$rev"
  rev="${id:0:7}"
  have "$id" || git -C "$ROOT" fetch -q --depth=1 origin "$id" 2>/dev/null || true
  full="$(git -C "$ROOT" rev-parse -q --verify "$id^{commit}" 2>/dev/null)" || full=""
  if [ -z "$full" ] || ! have "$full"; then
    skipped="$skipped $rev"
    continue
  fi
  case="$T/$rev"
  mkdir -p "$case/old" "$case/home/.config"
  git -C "$ROOT" archive "$full" | tar -x -C "$case/old"
  # An origin whose history is two commits: that revision's tree, then this tree.
  git_q init -q "$case/work"
  cp -a "$case/old/." "$case/work/"
  git_q -C "$case/work" add -A -f . >/dev/null 2>&1
  git_q -C "$case/work" commit -q -m "old: $rev"
  old="$(git -C "$case/work" rev-parse HEAD)"
  find "$case/work" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  cp -a "$T/tip/." "$case/work/"
  git_q -C "$case/work" add -A -f . >/dev/null 2>&1
  git_q -C "$case/work" commit -q -m "tip"
  tip="$(git -C "$case/work" rev-parse HEAD)"
  git_q clone -q --bare "$case/work" "$case/origin.git"
  # The host: a checkout still at the old revision, with origin ahead of it.
  git_q clone -q "$case/origin.git" "$case/home/.config/mise"
  git_q -C "$case/home/.config/mise" reset -q --hard "$old"

  log="$case/mise.log"
  : >"$log"
  (cd "$case/home" && env -i HOME="$case/home" PATH="$T/bin:/usr/bin:/bin" MATRIX_LOG="$log" \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null TERM=dumb \
    mise run update) >"$case/out" 2>&1
  rc=$?

  n_boot="$(grep -c '^bootstrap' "$log")"
  n_run="$(grep -c '^run update' "$log")"
  boot="$(grep '^bootstrap' "$log" | head -1)"
  check "$rev ($what): the update succeeds" [ "$rc" -eq 0 ]
  check "$rev: mise run update is dispatched once (got $n_run)" [ "$n_run" -eq 1 ]
  check "$rev: mise bootstrap is reached exactly once (got $n_boot)" [ "$n_boot" -eq 1 ]
  check "$rev: bootstrap is called by the pulled copy" grep -q '|pulled=1|' <<<"$boot"
  check "$rev: bootstrap runs with the checkout at the tip" grep -q "|head=$tip\$" <<<"$boot"
  check "$rev: nothing is asked of mise twice" [ -z "$(cut -d'|' -f1 "$log" | sort | uniq -d)" ]
  check "$rev: the checkout ends at the tip" [ "$(git -C "$case/home/.config/mise" rev-parse HEAD)" = "$tip" ]
  check "$rev: the tip's hook tasks are in place" cmp -s "$ROOT/tasks/dotfiles-snapshot" "$case/home/.config/mise/tasks/dotfiles-snapshot"
  check "$rev: miserc.toml is written for this OS" grep -q '^env = \["linux"\]' "$case/home/.config/mise/miserc.toml"
  if [ "$rc" -ne 0 ] || [ "$n_boot" -ne 1 ]; then
    sed 's/^/    out: /' "$case/out" >&2
    sed 's/^/    log: /' "$log" >&2
  fi
done <<<"$REVISIONS"

if [ -n "$skipped" ]; then
  if [ -n "${CI:-}" ]; then
    echo "FAIL: could not get the tree of:$skipped" >&2
    fail=$((fail + 1))
  else
    echo "skipped (revision not in this clone and could not be fetched):$skipped" >&2
  fi
fi
if [ "$fail" -eq 0 ]; then
  echo "all $pass upgrade-matrix checks passed"
else
  echo "$fail of $((pass + fail)) upgrade-matrix checks failed"
  exit 1
fi
