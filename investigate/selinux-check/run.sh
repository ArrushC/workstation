#!/usr/bin/bash
# run.sh <directory> <the program's sha256>, in the machine: the acceptance script, as its text has
# it, with its own status in a file. (So that a status of ssh's is never taken for one of it.)
dir=$1 sum=$2
/usr/bin/bash --noprofile --norc "$dir/stage3.1a-selinux-host.sh" "$dir/run" "$dir/ws" "$sum" >"$dir/result" 2>&1 </dev/null
printf '%s\n' "$?" >"$dir/status"
