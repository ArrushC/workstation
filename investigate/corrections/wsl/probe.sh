#!/bin/sh
# probe.sh <a directory on the disk of Windows> <the programs>: in a WSL distribution of its own on a hosted runner. How a
# file gets its name there, for each way of holding it meanwhile; and what three builds of ws do in a home on that disk.
# It says what it sees and ends with 0: what is expected of ws stands in inside.sh.
set -u
W=$1 programs=$2
mkdir -p /root/bin /root/probe "$W/files"
for one in probe wsfake ws-0.3.0 ws ws-held-as-a-path; do cp "$programs/$one" "/root/bin/$one"; done
cp "$programs/wsfake" /root/bin/mise
chmod 755 /root/bin/*
uname -r
grep " $(echo "$W" | cut -d/ -f1-3) " /proc/mounts
echo "== the disk of Linux"
/root/bin/probe /root/probe
echo "== the disk of Windows"
/root/bin/probe "$W/files"
echo "== as another process sees it"
for dir in "$W"/files/*; do echo "$(basename "$dir"): $(ls -A "$dir" | tr '\n' ' ')$(cat "$dir/a" 2>&1)"; done
echo "== and once nothing is remembered"
sync
echo 3 >/proc/sys/vm/drop_caches
for dir in "$W"/files/*; do echo "$(basename "$dir"): $(ls -A "$dir" | tr '\n' ' ')$(cat "$dir/a" 2>&1)"; done
for program in ws-0.3.0 ws ws-held-as-a-path; do
  for disk in windows linux; do
    H=$W/$program-$disk/home
    state=$W/$program-$disk/state
    [ $disk = windows ] || state=/root/state-$program
    source=$H/.config/mise/dotfiles/d
    mkdir -p "$H/d" "$source" "$W/$program-$disk/fake" "$W/$program-$disk/temp" "$W/$program-$disk/config"
    printf '[dotfiles]\n' >"$H/.config/mise/config.toml"
    printf '{"files":[{"target":"~/d","source":"%s","mode":"copy","state":"differs","origin":{"config":"%s","config_root":"%s","source":"%s"}}],"edits":[],"history":{}}' \
      "$source" "$H/.config/mise/config.toml" "$H" "$source" >"$W/$program-$disk/fake/status.json"
    printf 'dot status --json\tstatus.json\t0\n' >"$W/$program-$disk/fake/mise.rules"
    printf 'live\n' >"$H/d/a"
    printf 'repo\n' >"$source/a"
    echo "== $program, its state directory on the disk of $disk"
    for words in "baseline snapshot" "reconcile --record ~/d/a --yes"; do
      said=$(env -i PATH=/root/bin HOME="$H" WS_REPO="$H/.config/mise" WS_STATE_DIR="$state" WS_CONFIG_DIR="$W/$program-$disk/config" \
        TMPDIR="$W/$program-$disk/temp" WSFAKE_DIR="$W/$program-$disk/fake" WS_NONINTERACTIVE=1 "/root/bin/$program" $words 2>&1)
      echo "$words: $?"
      printf '%s\n' "$said" | cut -c1-300 | sed 's/^/  | /'
    done
    echo "the source holds: $(cat "$source/a" 2>&1)"
    find "$state" "$source" -type f | sed "s|^$W||" | sort
  done
done
exit 0
