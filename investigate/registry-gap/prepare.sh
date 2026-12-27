#!/usr/bin/env bash
# prepare.sh [--exported] <now> <now-raw> <old> <old-raw> <out>
#
# The four source trees made ready, both versions by the same steps: the commit of each is
# compared with the one that the design names; `now` and `old` get the recording patch
# (`git apply --check` first) and the test file; `now-raw` and `old-raw` stay as they are. What
# was copied and the patched core/fs.rs have to be the same in both versions, or this stops.
# <out> (new) gets the commits and the hashes, for the manifest: a name, a tab, a value.
#
# --exported: the trees are plain directories and no checkouts, so no commit can be compared.
# That is said in <out>. Only for trying the kit; the workflow never uses it.
set -euo pipefail

stop() {
  echo "prepare.sh: stopped: $*" >&2
  exit 1
}

exported=no
if [ "${1:-}" = --exported ]; then
  exported=yes
  shift
fi
[ $# = 5 ] || stop "it needs four trees and a file to write"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
patch="$here/recording.patch"
test_file="$here/registry_gap.rs"
fs=crates/ws/src/core/fs.rs
copied=crates/ws/tests/registry_gap.rs
now_commit=e2d75b67895f964b0c58ce52ab12a7d099749102
old_commit=d9348ab144532484695a46a911ee9ff29d48eb6d
now=$1 now_raw=$2 old=$3 old_raw=$4 out=$5
[ ! -e "$out" ] || stop "$out is there already"

# (From its input, so that no name is in what it prints.)
sha256() {
  local sum
  sum="$(sha256sum <"$1")"
  echo "${sum%% *}"
}

note() {
  printf '%s\t%s\n' "$1" "$2" | tee -a "$out"
}

# <name> <tree> <commit>: the tree is exactly that commit, and nothing in it was changed.
is_commit() {
  local head changed
  [ -f "$2/$fs" ] || stop "$1: there is no $fs in $2"
  if [ "$exported" = yes ]; then
    note "commit.$1" "$3 (exported: not compared)"
    return
  fi
  head="$(git -C "$2" rev-parse HEAD)"
  [ "$head" = "$3" ] || stop "$1 is at $head, not at $3"
  changed="$(git -C "$2" status --porcelain --untracked-files=all)"
  [ -z "$changed" ] || stop "$1 is not as it was committed: $changed"
  note "commit.$1" "$head"
}

# <name> <tree>: the patch and the test file, into a tree that is as it was committed.
is_recorded() {
  local changed
  [ ! -e "$2/$copied" ] || stop "$1: $copied is there already"
  git -C "$2" apply --check "$patch" || stop "$1: the patch does not apply"
  git -C "$2" apply "$patch"
  cp "$test_file" "$2/$copied"
  if [ "$exported" = no ]; then
    changed="$(git -C "$2" status --porcelain --untracked-files=all)"
    [ "$changed" = " M $fs"$'\n'"?? $copied" ] || stop "$1: more was changed than the kit changes: $changed"
  fi
}

# <what> <a> <b>: the same in both.
same() {
  [ "$2" = "$3" ] || stop "$1 is not the same in both versions: $2, $3"
}

: >"$out"
is_commit now "$now" "$now_commit"
is_commit now-raw "$now_raw" "$now_commit"
is_commit old "$old" "$old_commit"
is_commit old-raw "$old_raw" "$old_commit"
is_recorded now "$now"
is_recorded old "$old"

same "the patched $fs" "$(sha256 "$now/$fs")" "$(sha256 "$old/$fs")"
same "the unchanged $fs" "$(sha256 "$now_raw/$fs")" "$(sha256 "$old_raw/$fs")"
same "the test file" "$(sha256 "$now/$copied")" "$(sha256 "$old/$copied")"
same "the test file and its copy" "$(sha256 "$test_file")" "$(sha256 "$now/$copied")"
[ "$(sha256 "$now/$fs")" != "$(sha256 "$now_raw/$fs")" ] || stop "the patch changed nothing"
# What the comparison takes for given: the raw test, and the code that writes and reads the file.
for file in crates/ws/tests/registry_lock.rs crates/ws/src/workspace/registry.rs; do
  same "$file" "$(sha256 "$now_raw/$file")" "$(sha256 "$old_raw/$file")"
  note "sha256.$(basename "$file")" "$(sha256 "$now_raw/$file")"
done
note sha256.recording.patch "$(sha256 "$patch")"
note sha256.registry_gap.rs "$(sha256 "$test_file")"
note sha256.fs.rs.patched "$(sha256 "$now/$fs")"
note sha256.fs.rs.raw "$(sha256 "$now_raw/$fs")"
echo "prepare.sh: both versions are ready, by the same patch and the same test file"
