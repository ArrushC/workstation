#!/bin/sh
# window.sh <a directory on the disk of Windows> <the programs> <a directory on the disk of Linux> <2: WSL 2, 1: WSL 1, 0: neither>
# In a WSL distribution of its own on a hosted runner. `omega` is a project that only the registry knows, and `omega-two` one
# that is found without it. While another program is right after its rename of the registry, on a disk of Windows WSL 2
# finds none, and `omega` is a part of the other one's name. Which of the two is opened, recorded or gets a note then, with
# the pull request's program before the correction (`ws-before`) and with the corrected one (`ws`)?
set -u
W=$1 programs=$2 R=$3 version=$4 failed=0 n=0 seen=0
mkdir -p "$R/bin" "$W/fake" "$W/temp" "$W/config" "$W/home/projects/omega-two/.git" "$W/elsewhere/omega/.git" "$W/home/.config/mise"
for one in ws ws-before ws-0.3.0 ws-trial holder held; do cp "$programs/$one" "$R/bin/$one"; done
cp "$programs/wsfake" "$R/bin/mise"
chmod 755 "$R"/bin/*
for one in 1 2 3; do mkdir -p "$W/elsewhere/beta-$one/.git"; done
uname -r

run() { # <program> <state directory> <words…>
  program=$1 state=$2
  shift 2
  env -i PATH="$R/bin" HOME="$W/home" WS_REPO="$W/home/.config/mise" WS_STATE_DIR="$state" WS_CONFIG_DIR="$W/config" \
    XDG_STATE_HOME="$W/config" XDG_CONFIG_HOME="$W/config" XDG_DATA_HOME="$W/config" XDG_CACHE_HOME="$W/config" \
    TMPDIR="$W/temp" WSFAKE_DIR="$W/fake" WS_NONINTERACTIVE=1 "$R/bin/$program" "$@" 2>&1
}
now() { # (hundredths of a second)
  read -r up _ </proc/uptime
  echo "${up%.*}${up#*.}"
}
result() { # <good: 0 or 1> <what>
  if [ "$1" = 0 ]; then echo "PASS $2"; else
    echo "FAIL $2"
    failed=$((failed + 1))
  fi
}
is_other() { # <what was said> <state>: whether the other project was opened, recorded, or got the note
  case "$1" in *omega-two*) return 0 ;; esac
  grep -q omega-two "$2/workspaces.json" 2>/dev/null || [ -n "$(find "$2" -name '*omega-two*')" ]
}
fresh() { # <disk>: a state directory in which `omega` is recorded
  n=$((n + 1))
  state=$W/state-$n
  [ "$1" = windows ] || state=$R/state-$n
  said=$(run ws "$state" open --cd -- "$W/elsewhere/omega") || echo "NOT RECORDED: $said"
}

echo "== a writer is at it for 3 seconds: twice as long as was waited for before the correction"
for disk in windows linux; do
  for program in ws-before ws; do
    for words in "open --cd -- omega" "resume --cd -- omega" "resume --note a-note -- omega"; do
      fresh "$disk"
      "$R/bin/holder" "$state" "$state.ready" 3000 >"$W/temp/holder" 2>&1 &
      while [ ! -e "$state.ready" ] && kill -0 $! 2>/dev/null; do sleep 0.05; done
      from=$(now)
      # shellcheck disable=SC2086
      said=$(run $program "$state" $words)
      code=$?
      took=$(($(now) - from))
      wait $!
      if is_other "$said" "$state"; then which=omega-two; elif [ $code = 0 ]; then which=omega; else which=none; fi
      line="disk of $disk, $program $words: $code, $which, after ${took}0 ms ($(cat "$W/temp/holder"))"
      if [ $program = ws ]; then
        result "$([ $which = omega ] && [ $code = 0 ] && echo 0 || echo 1)" "$line"
      else
        echo "     $line"
        [ $which != omega-two ] || seen=$((seen + 1))
      fi
      [ $which = omega ] || printf '%s\n' "$said" | cut -c1-400 | sed 's/^/     | /'
    done
  done
done
[ "$version" != 2 ] || result "$([ $seen -gt 0 ] && echo 0 || echo 1)" "the fault is there before the correction: $seen times the other project"

echo "== a writer is at it for 12 seconds: longer than the lock is waited for"
for words in "open --cd -- omega" "resume --note a-note -- omega"; do
  fresh windows
  "$R/bin/holder" "$state" "$state.ready" 12000 >"$W/temp/holder" 2>&1 &
  while [ ! -e "$state.ready" ] && kill -0 $! 2>/dev/null; do sleep 0.05; done
  # shellcheck disable=SC2086
  said=$(run ws "$state" $words)
  code=$?
  wait $!
  # (Where the registry is found all the time only the note needs the lock.)
  is=1
  if is_other "$said" "$state"; then :; elif [ $code = 0 ]; then is=0; else
    case "$said" in *"it holds the lock file"*) is=0 ;; esac
  fi
  result $is "$words: $code, not the other project"
  printf '%s\n' "$said" | cut -c1-400 | sed 's/^/     | /'
done

echo "== who holds it, when it is not found"
for disk in windows linux; do
  at=$W/held
  [ $disk = windows ] || at=$R/held
  "$R/bin/held" "$at" | sed "s/^/     disk of $disk, /"
done

echo "== two at once, both of them ws: one records three other projects in turn, the other one looks for omega"
length=20
[ "$version" != 2 ] || length=90
for program in ws-0.3.0 ws-before ws ws-trial; do
  fresh windows
  : >"$W/temp/writer"
  (
    i=0
    while [ -e "$W/temp/writer" ]; do
      i=$((i % 3 + 1))
      if run "$program" "$state" open --cd -- "$W/elsewhere/beta-$i" >"$W/temp/said"; then
        echo written >>"$W/temp/written-$program"
      else
        echo "     $program, the one that records was refused: $(cut -c1-700 "$W/temp/said")"
        echo "       then there: $(ls -A "$state" | tr '\n' ' ')"
      fi
    done
  ) &
  all=0 wrong=0 refused=0 until=$(($(now) + length * 100))
  while [ "$(now)" -lt "$until" ]; do
    said=$(run "$program" "$state" open --cd -- omega) || {
      refused=$((refused + 1))
      echo "     $program, the one that looks was refused: $(printf '%s\n' "$said" | cut -c1-700)"
      echo "       then there: $(ls -A "$state" | tr '\n' ' ')"
    }
    all=$((all + 1))
    case "$said" in *omega-two*) wrong=$((wrong + 1)) ;; esac
  done
  mv "$W/temp/writer" "$W/temp/writer-$program"
  wait
  line="$program: $all times looked for in $length seconds, $wrong times the other project, $refused times refused, beside $(wc -l <"$W/temp/written-$program") writes"
  if [ $program = ws ]; then
    result "$([ $wrong = 0 ] && [ $refused = 0 ] && ! grep -q omega-two "$state/workspaces.json" && grep -q /omega\" "$state/workspaces.json" && echo 0 || echo 1)" "$line"
  else echo "     $line"; fi
done

echo "== where there is no registry: 40 lists each"
for disk in windows linux; do
  for case in "never one" "removed, the lock file is there"; do
    for program in ws-before ws ws-before ws; do
      if [ "$case" = "never one" ]; then
        n=$((n + 1))
        state=$W/state-$n
        [ $disk = windows ] || state=$R/state-$n
        mkdir -p "$state"
      else
        fresh $disk
        mv "$state/workspaces.json" "$state.away"
      fi
      from=$(now) i=0
      while [ $i -lt 40 ]; do
        i=$((i + 1))
        said=$(run $program "$state" open --list) || result 1 "a list: $said"
      done
      echo "     disk of $disk, $case, $program: $((($(now) - from) * 10 / 40)) ms each"
    done
  done
done
if [ $failed != 0 ]; then
  echo "$failed FAILED"
  exit 1
fi
echo "all as expected"
