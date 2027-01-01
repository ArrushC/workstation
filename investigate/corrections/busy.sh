#!/usr/bin/env bash
# busy.sh <rounds>: T7 of registry_lock.rs, which is the same file in all three, again and again on Windows: with ws
# 0.3.0 as it was released, with the pull request's program before its last corrections, and with the one here, in turn.
# It judges nothing and hides nothing: each count is printed, and each failure as the test put it. Where a program gives
# no count at all it was not measured, and this ends with 1. (A test's world has `scripts/ws` of its checkout in it.)
set -euo pipefail
rounds=$1
here=$PWD
declare -A commits=(
  ["0.3.0"]=e5c6648b390228d28b8bf2ea674ebee241c2aa71
  ["before"]=adaf4e3b57e16accf71d1074594958b49a12d404
)
declare -A trees=(["now"]=$here)
for name in "0.3.0" "before"; do
  commit=${commits[$name]}
  trees[$name]=$RUNNER_TEMP/busy-$name
  git fetch --no-tags --depth 1 origin "$commit"
  mkdir -p "${trees[$name]}"
  git archive "$commit" .cargo Cargo.lock Cargo.toml crates rust-toolchain.toml scripts/ws | (cd "${trees[$name]}" && tar -xf -)
done
names=("0.3.0" "before" "now")
for name in "${names[@]}"; do
  sha256sum "${trees[$name]}/crates/ws/tests/registry_lock.rs"
  (cd "${trees[$name]}" && cargo test --locked -p ws --test registry_lock --no-run 2>&1 | tail -1)
done
declare -A counted=(["0.3.0"]=0 ["before"]=0 ["now"]=0) passed=(["0.3.0"]=0 ["before"]=0 ["now"]=0) reads=(["0.3.0"]=0 ["before"]=0 ["now"]=0) bad=(["0.3.0"]=0 ["before"]=0 ["now"]=0)
for ((round = 0; round < rounds; round++)); do
  for turn in 0 1 2; do
    name=${names[$(((round + turn) % 3))]}
    log=$RUNNER_TEMP/busy.log
    ended=FAILED
    if (cd "${trees[$name]}" && cargo test --locked -p ws --test registry_lock t7_ -- --nocapture) >"$log" 2>&1; then
      ended=passed
      passed[$name]=$((passed[$name] + 1))
    fi
    if line=$(grep -oE '[0-9]+ reads meanwhile: .*' "$log"); then
      counted[$name]=$((counted[$name] + 1))
    else
      line="0 reads meanwhile: 0 whole, no count"
    fi
    read -r all _ _ whole _ <<<"$line"
    reads[$name]=$((reads[$name] + all))
    bad[$name]=$((bad[$name] + all - whole))
    echo "round $round, $name: $ended: $line"
    if [ "$ended" = FAILED ]; then
      grep -E 'T7:|panicked|^assertion|left:|right:|^error' "$log" || tail -20 "$log"
    fi
  done
done
for name in "${names[@]}"; do
  echo "sum, $name: ${passed[$name]} of $rounds passed, ${counted[$name]} counted; ${bad[$name]} of ${reads[$name]} reads did not find a whole registry"
done
for name in "${names[@]}"; do
  if [ "${counted[$name]}" != "$rounds" ]; then
    echo "NOT MEASURED: $name gave a count in ${counted[$name]} of $rounds runs"
    exit 1
  fi
done
