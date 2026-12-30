#!/usr/bin/env bash
# breakages.sh: each patch of breakages/ alone, and the tests that its first lines name: every one of them has to fail.
set -u
cd "$(dirname "$0")/../.." || exit 2
table=() wrong=0
for patch in investigate/corrections/breakages/*.patch; do
  git apply --check "$patch" && git apply "$patch" || exit 2
  while read -r _ target name; do
    case "$target" in
    lib) where=(--lib) ;;
    *) where=(--test "$target") ;;
    esac
    said=$(cargo test -p ws --locked "${where[@]}" -- --exact "$name" --nocapture --test-threads=1 2>&1)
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
