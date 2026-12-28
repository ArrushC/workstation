#!/usr/bin/env bash
# check.sh <keys> <programs> <record> <name> <program> <its sha256> <the script's sha256>: one run
# of the acceptance script in the machine, in a new directory of its own in the account's home.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/ssh.sh"
keys=$1 programs=$2 record=$3/$4 program=$5 sum=$6 script_sum=$7
mkdir "$record"
guest "$keys" 'exec /usr/bin/cat /proc/self/mountinfo' >"$record/mountinfo"
home=$(guest "$keys" 'exec /usr/bin/readlink /proc/self/cwd')
[[ $home = /home/check ]]
dir=$(guest "$keys" "exec /usr/bin/mktemp -d $home/ws-label-check-XXXXXXXX")
[[ $dir =~ ^/home/check/ws-label-check-[A-Za-z0-9]{8}$ ]]
give "$keys" "$programs/$program" "$dir/ws"
give "$keys" "$programs/stage3.1a-selinux-host.sh" "$dir/stage3.1a-selinux-host.sh"
give "$keys" "$here/run.sh" "$dir/run.sh"
give "$keys" "$here/facts.sh" "$dir/facts.sh"
guest "$keys" "exec /usr/bin/chmod 700 $dir/ws"
guest "$keys" "exec /usr/bin/sha256sum $dir/ws $dir/stage3.1a-selinux-host.sh" | tee "$record/sums.txt"
printf '%s  %s/ws\n%s  %s/stage3.1a-selinux-host.sh\n' "$sum" "$dir" "$script_sum" "$dir" | cmp - "$record/sums.txt"
guest "$keys" "exec $dir/ws --version" | tee "$record/version.txt"
guest "$keys" "exec /usr/bin/bash --noprofile --norc $dir/facts.sh" >"$record/facts-before.tsv"
guest "$keys" "exec /usr/bin/bash --noprofile --norc $dir/run.sh $dir $sum"
guest "$keys" "exec /usr/bin/bash --noprofile --norc $dir/facts.sh" >"$record/facts-after.tsv"
guest "$keys" "exec /usr/bin/cat $dir/result" >"$record/result.txt"
guest "$keys" "exec /usr/bin/cat $dir/status" >"$record/status.txt"
guest "$keys" "exec /usr/bin/ls -lZRa $dir" >"$record/labels.txt"
guest "$keys" "exec /usr/bin/tar -C $dir -cf - run" >"$record/run.tar"
cat "$record/result.txt"
echo "its status: $(cat "$record/status.txt")"
