#!/usr/bin/env bash
# judge.sh <record of one run> <ordinary|no-comparison> <el8_RELEASE or el9_RELEASE>: whether it came
# out as was fixed beforehand (README.md). 0: yes. 1: no, and each thing that is not is said.
set -uo pipefail
record=$1 kind=$2 release=$3 wrong=0
no() { printf 'NOT AS IT HAS TO BE: %s\n' "$1" && wrong=1; }
fact() { awk -F'\t' -v name="$1" '$2 == name {print $3}' "$record/facts-$2.tsv"; }
readonly all='1 2 3 3b 10 11 4 5 6 7 12 8a 8b 9a 9b 9c 13 14 15'

# The machine, before and after.
for at in before after; do
  [ "$(fact getenforce "$at")" = Enforcing ] || no "getenforce $at: $(fact getenforce "$at")"
  [ "$(fact /sys/fs/selinux/enforce "$at")" = 1 ] || no "the kernel's own word on enforcing, $at: $(fact /sys/fs/selinux/enforce "$at")"
  [[ $(fact release "$at") == "$release"* ]] || no "another release: $(fact release "$at")"
  [[ $(fact process "$at") =~ ^[a-z_]+:[a-z_]+:[a-z_]+:s0 ]] || no "the process has no label, $at"
done
cmp -s <(grep '^keep' "$record/facts-before.tsv") <(grep '^keep' "$record/facts-after.tsv") ||
  no "something of the machine changed between before and after: $(diff "$record/facts-before.tsv" "$record/facts-after.tsv")"

# The script's own words. Each case has to be there once, with one result.
status=$(cat "$record/status.txt") last=$(tail -n 1 "$record/result.txt")
declare -A came=()
while IFS= read -r line; do
  [[ $line =~ ^(ok|FAILED|VOID|not\ tried)\ +([0-9]+[abc]?)\ + ]] || continue
  n=${BASH_REMATCH[2]}
  [ -z "${came[$n]:-}" ] || no "case $n is there twice"
  came[$n]=${BASH_REMATCH[1]}
done <"$record/result.txt"
[ "${#came[@]}" = 19 ] || no "${#came[@]} cases came to a result, and not 19"
grep -q '^before    the policy refuses this process a relabelling' "$record/result.txt" || no "no proof of enforcement before the first case"
if grep -q '^stopped' "$record/result.txt"; then no "it stopped: $(grep '^stopped' "$record/result.txt")"; fi
rest=
if [ "${came[4]:-}" = 'not tried' ]; then rest=', case 4 not tried' came[4]=ok; fi
for n in $all; do
  want=ok
  case $kind:$n in no-comparison:[56]) want=FAILED ;; esac
  [ "${came[$n]:-nothing}" = "$want" ] || no "case $n came out as ${came[$n]:-nothing}, and has to be $want"
done

run=$(mktemp -d)
tar -C "$run" -xf "$record/run.tar" || no "the made-up worlds cannot be read"
if [ -n "$rest" ]; then
  grep -q -- '-1 EACCES (Permission denied)$' "$run/run/4/refused" || no "case 4 was not tried, without the kernel's refusal"
fi
case $kind in
ordinary)
  [ "$status" = 0 ] || no "status $status, and it has to be 0"
  [ "$last" = "result: passed, with SELinux enforcing$rest" ] || no "its last line: $last"
  for n in 5 6; do
    grep -q 'has another SELinux label' "$run/run/$n/out" || no "case $n: the program does not say why it refused"
    if grep -q made-up-two "$run/run/$n/home/.claude/settings.json"; then no "case $n: the settings were replaced"; fi
  done
  ;;
no-comparison)
  # It has to fail, by its own word (1, and nothing of ssh's or bash's), and for the one reason that
  # it was broken for: the label was another one, and it replaced the settings all the same.
  [ "$status" = 1 ] || no "status $status, and it has to be 1"
  [ "$last" = 'result: NOT passed' ] || no "its last line: $last"
  for n in 5 6; do
    grep -qE "^label     $n +$n/home/.claude/settings.json: .* -> " "$record/result.txt" || no "case $n: the label was not changed before the start"
    grep -qE "^FAILED    $n +another (type|level): refused, nothing touched \(status 0\)$" "$record/result.txt" || no "case $n did not fail by going on"
    grep -q made-up-two "$run/run/$n/home/.claude/settings.json" || no "case $n: the settings were not replaced, so it failed for something else"
    if grep -q 'SELinux label' "$run/run/$n/out"; then no "case $n: the broken program speaks of a label"; fi
  done
  ;;
*) no "no such kind" ;;
esac
if [ "$wrong" = 0 ]; then echo "$kind: as it has to be (status $status, \"$last\")"; else echo "$kind: NOT as it has to be"; fi | tee "$record/judged.txt"
exit "$wrong"
