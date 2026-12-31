#!/usr/bin/env bash
# breakages.sh: each patch of breakages/ alone, and the tests that its first lines name: every one of them has to fail.
# Before that, each of these tests has to pass where nothing is broken: one that fails anyway notices nothing.
set -u
cd "$(dirname "$0")/../.." || exit 2
table=() wrong=0

# one <target> <name>: that test alone; what it says is in `said`.
one() {
  case "$1" in
  lib) where=(--lib) ;;
  *) where=(--test "$1") ;;
  esac
  said=$(cargo test -p ws --locked "${where[@]}" -- --exact "$2" --nocapture --test-threads=1 2>&1 </dev/null)
}

while read -r _ target name; do
  one "$target" "$name"
  if ! grep -q '^test result: ok. 1 passed; 0 failed' <<<"$said"; then
    table+=("FAILS ANYWAY $name")
    wrong=1
    printf '%s\n' "$said" | tail -40 | cut -c1-1500
  fi
done < <(cat investigate/corrections/breakages/*.patch | tr -d '\r' | sed -n 's/^# noticed-by: /noticed-by /p' | sort -u)
table+=("(each test that is named was tried without a breakage)")

for patch in investigate/corrections/breakages/*.patch; do
  git apply --check "$patch" && git apply "$patch" || exit 2
  while read -r _ target name; do
    one "$target" "$name"
    if grep -q '^test result: FAILED. 0 passed; 1 failed' <<<"$said"; then
      table+=("noticed      $(basename "$patch"): $name")
    else
      table+=("NOT NOTICED  $(basename "$patch"): $name")
      wrong=1
      printf '%s\n' "$said" | tail -40 | cut -c1-1500
    fi
  done < <(tr -d '\r' <"$patch" | sed -n 's/^# noticed-by: /noticed-by /p')
  git apply -R "$patch" || exit 2
done
git diff --stat --exit-code || exit 2
printf '%s\n' "${table[@]}"
exit "$wrong"
