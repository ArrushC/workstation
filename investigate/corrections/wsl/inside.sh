#!/bin/sh
# inside.sh <the world, as Linux sees it> <the programs, as Linux sees them>: in a WSL distribution of its own on a
# hosted runner, with a home on a disk of Windows. The state directory is put into a directory that mise manages, by
# way of each kind of link and in other letters: ws has to know it, and to put no copy there. Then two places where
# copies may be kept, where all has to go as ever.
set -u
W=$1 programs=$2 failed=0 n=0
mkdir -p /root/bin "$W/home/d" "$W/home/.config/mise/dotfiles/d" "$W/fake" "$W/temp" "$W/config"
cp "$programs/ws" /root/ws
cp "$programs/wsfake" /root/bin/mise
chmod 755 /root/ws /root/bin/mise
uname -r
grep " $(echo "$W" | cut -d/ -f1-3) " /proc/mounts
case_is=ignored
[ -d "$W/HOME/D" ] || case_is=told
echo "case on this disk: $case_is"
/root/ws --version
source=$W/home/.config/mise/dotfiles/d
differ() { # (a live file and the checkout's that are not the same, whatever was done before)
  printf 'live\n' >"$W/home/d/a"
  printf 'repo\n' >"$source/a"
}
printf '[dotfiles]\n' >"$W/home/.config/mise/config.toml"
printf '{"files":[{"target":"~/d","source":"%s","mode":"copy","state":"differs","origin":{"config":"%s","config_root":"%s","source":"%s"}}],"edits":[],"history":{}}' \
  "$source" "$W/home/.config/mise/config.toml" "$W/home" "$source" >"$W/fake/status.json"
printf 'dot status --json\tstatus.json\t0\n' >"$W/fake/mise.rules"

run() { # <state directory> <words…>
  state=$1
  shift
  env -i PATH=/root/bin HOME="$W/home" WS_REPO="$W/home/.config/mise" WS_STATE_DIR="$state" WS_CONFIG_DIR="$W/config" \
    XDG_STATE_HOME="$W/config" XDG_CONFIG_HOME="$W/config" XDG_DATA_HOME="$W/config" XDG_CACHE_HOME="$W/config" \
    TMPDIR="$W/temp" WSFAKE_DIR="$W/fake" WS_NONINTERACTIVE=1 /root/ws "$@" 2>&1
}
there() { find "$W" ! -path "$W/fake*" | sort; }
result() { # <good: 0 or 1> <what>
  if [ "$1" = 0 ]; then echo "PASS $2"; else
    echo "FAIL $2"
    failed=$((failed + 1))
  fi
}
refused() { # <name> <the directory, as it is written: it leads to ~/d>
  for is_there in no yes; do
    n=$((n + 1))
    [ "$is_there" = no ] || mkdir -p "$W/home/d/ws-$n/dotfiles"
    differ
    before=$(there)
    for words in "3 baseline snapshot" "0 baseline record" "1 reconcile --record ~/d/a --yes" "1 reconcile --apply ~/d/a --yes"; do
      said=$(run "$2/ws-$n" ${words#* })
      code=$?
      ok=1
      case "$said" in *"would keep copies of private files"*) [ "$code" = "${words%% *}" ] && [ "$(there)" = "$before" ] && ok=0 ;; esac
      result $ok "$1, there: $is_there: ${words#* }: $code"
      [ $ok = 0 ] || printf '%s\n' "$said" | cut -c1-400
    done
  done
}
for link in junction dirlink filelink; do echo "$link -> $(readlink "$W/$link")"; done
refused "as it is" "$W/home/d"
refused "in other letters" "$W/home/D"
refused "a directory above in other letters" "$W/HOME/d"
for kind in junction dirlink filelink; do
  if [ -d "$W/$kind" ]; then
    refused "a link that Windows made ($kind)" "$W/$kind"
    [ $case_is = told ] || refused "the same in other letters" "$W/$(echo $kind | tr '[:lower:]' '[:upper:]')"
  else
    echo "a link that Windows made ($kind) leads nowhere from here: $(ls -ld "$W/$kind" 2>&1)"
    refused "a link that Windows made ($kind)" "$W/$kind"
  fi
done
ln -s "$W/home/d" "$W/lnk" && refused "a link that Linux made on that disk" "$W/lnk"
ln -s "$W/home/d" /root/lnk && refused "a link on the disk of Linux" /root/lnk
[ $case_is = told ] || { ln -s "$W/HOME/D" /root/other && refused "a link on the disk of Linux, in other letters" /root/other; }
# (The checkout's side of the entry: the names are those of its own directory.)
for path in "$source" "$W/home/.config/MISE/Dotfiles/d"; do
  differ
  before=$(there)
  said=$(run "$path/state" baseline snapshot)
  code=$?
  ok=1
  case "$said" in *"would keep copies of private files"*) [ $code = 3 ] && [ "$(there)" = "$before" ] && ok=0 ;; esac
  result $ok "in the checkout: $code"
  [ $ok = 0 ] || printf '%s\n' "$said" | cut -c1-400
done
for state in "$W/elsewhere/ws" /root/state/ws; do
  differ
  said=$(run "$state" baseline snapshot)
  code=$?
  copies=$(cat "$state"/dotfiles/backups/*/home/d/a 2>/dev/null)
  result "$([ $code = 0 ] && [ "$copies" = live ] && echo 0 || echo 1)" "where copies may be kept: a copy is made: $code"
  said="$said $(run "$state" reconcile --record '~/d/a' --yes)"
  result "$([ "$(cat "$source/a")" = live ] && [ -s "$state/dotfiles/baseline.json" ] && echo 0 || echo 1)" "and a dotfile recorded"
  # (The registry of the workspaces is a file of the same kind, and there are two entries in turn: a first write, and one
  # that replaces it.)
  for project in one two; do
    mkdir -p "$W/projects/$project/.git"
    said="$said $(run "$state" open --cd -- "$W/projects/$project")"
  done
  result "$(grep -q '/projects/one"' "$state/workspaces.json" && grep -q '/projects/two"' "$state/workspaces.json" && echo 0 || echo 1)" "and two projects are in the registry"
  left=$(find "$W" "$state" -name '*.ws-tmp-*' | wc -l)
  result "$([ "$left" = 0 ] && echo 0 || echo 1)" "and no temporary file is left"
  # (To put one back takes a hard link: on a disk of Windows that is asked of its driver.)
  sum=$(sha256sum "$state/dotfiles/baseline.json" | cut -d' ' -f1)
  mv "$state/dotfiles/baseline.json" "$state/dotfiles/.baseline.json.ws-tmp-1"
  back=$(run "$state" baseline put-back "$sum")
  code=$?
  left=$(sha256sum "$state/dotfiles/.baseline.json.ws-tmp-1" | cut -d' ' -f1)
  is=$(sha256sum "$state/dotfiles/baseline.json" 2>/dev/null | cut -d' ' -f1)
  echo "put back: $code, at its place: $([ "$is" = "$sum" ] && echo yes || echo no), kept: $([ "$left" = "$sum" ] && echo yes || echo no): $back" | cut -c1-500
  result "$([ "$left" = "$sum" ] && { [ $code = 0 ] && [ "$is" = "$sum" ] || [ $code != 0 ]; } && echo 0 || echo 1)" "one is put back, or it is said that it was not, and what there was is kept"
  [ $failed = 0 ] || printf '%s\n' "$said" | cut -c1-600
  mv "$state/dotfiles/.baseline.json.ws-tmp-1" /root/bin/candidate
done
if [ $failed != 0 ]; then
  echo "$failed FAILED"
  exit 1
fi
echo "all as expected"
