#!/usr/bin/env bash
# shown.sh: each test of tests.txt by itself, with all that it says. Fails if one of them fails, or did not run.
set -u
cd "$(dirname "$0")/../.." || exit 2
cargo test -p ws --locked --no-run --lib --test apply --test baseline --test interrupted --test interrupted_index --test replacement || exit 2
table=() failed=0
while read -r target name; do
  case "$target" in
  lib) where=(--lib) ;;
  *) where=(--test "$target") ;;
  esac
  echo "::group::$name"
  said=$(cargo test -p ws --locked "${where[@]}" -- --exact "$name" --nocapture --test-threads=1 2>&1)
  ended=$?
  printf '%s\n' "$said" | cut -c1-1500
  echo "::endgroup::"
  if ! grep -q '^running 1 test' <<<"$said"; then
    table+=("NOT RUN  $name")
    failed=1
  elif [ "$ended" -eq 0 ]; then
    table+=("passed   $name")
  else
    table+=("FAILED   $name")
    failed=1
  fi
done < <(tr -d '\r' <investigate/corrections/tests.txt)
printf '%s\n' "== $(cat investigate/corrections/stage)" "${table[@]}"
exit "$failed"
