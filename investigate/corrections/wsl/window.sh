#!/bin/sh
# window.sh <a directory on the disk of Windows> <the programs> <a directory on the disk of Linux> <2: WSL 2, 1: WSL 1, 0: neither>
# In a WSL distribution of its own on a hosted runner. `omega` is a project that only the registry knows, and `omega-two` one
# that is found without it. While another program is right after its rename of the registry, on a disk of Windows WSL 2
# finds none, and `omega` is a part of the other one's name. Which of the two is opened, recorded or gets a note then, with
# the pull request's program before the correction (`ws-before`) and with the corrected one (`ws`)?
# And with two `ws` that write all the time: what is in the registry after each of them (`pair`)? There `ws-last` is the pull
# request's program that called some writes failures that were none, and `ws-k1` the one that waits for what it cannot
# find, and has nothing beside it meanwhile.
set -u
W=$1 programs=$2 R=$3 version=$4 failed=0 n=0 seen=0
mkdir -p "$R/bin" "$W/fake" "$W/temp" "$W/config" "$W/home/projects/omega-two/.git" "$W/elsewhere/omega/.git" "$W/home/.config/mise"
for one in ws ws-before ws-last ws-k1 ws-0.3.0 holder held pair; do cp "$programs/$one" "$R/bin/$one"; done
cp "$programs/wsfake" "$R/bin/mise"
chmod 755 "$R"/bin/*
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

echo "== two ws at once, both of which write all the time: what is in the registry after each of them"
both() { # <disk> <program> <seconds> <must it be right: 0 or 1>
  at=$W
  [ "$1" = windows ] || at=$R
  echo "     disk of $1, $2, $3 seconds"
  # (The directories that are recorded are on WSL's own disk, and the state directory, the home and the rest on that disk.)
  "$R/bin/pair" both "$R/bin" "$2" "$W" "$at/pair-$2" "$3" "$4" "$R/recorded-$1-$2" 14 || failed=$((failed + 1))
}
if [ "$version" = 2 ]; then
  both windows ws-0.3.0 60 0
  both windows ws-before 60 0
  both windows ws-last 150 0
  both windows ws 300 1
else
  for program in ws-0.3.0 ws-before ws-last; do both windows $program 20 0; done
  both windows ws 40 1
fi
for program in ws-0.3.0 ws-last; do both linux $program 15 0; done
both linux ws 30 1

echo "== one ws writes, and another process has the new file open from before the rename"
grab() { # <disk> <program> <milliseconds> <what is expected>
  n=$((n + 1))
  at=$W
  [ "$1" = windows ] || at=$R
  echo "     disk of $1"
  "$R/bin/pair" grab "$R/bin" "$2" "$W" "$at/grab-$n" "$3" "$4" || failed=$((failed + 1))
}
if [ "$version" = 2 ]; then
  grab windows ws-0.3.0 300 any
  grab windows ws-last 300 failed
  grab windows ws 300 waited
  grab windows ws-last 3000 failed
  grab windows ws 3000 failed
else
  grab windows ws-last 3000 as-ever
  grab windows ws 3000 as-ever
fi
grab linux ws-last 3000 as-ever
grab linux ws 3000 as-ever

echo "== the same with the registry and with the baseline index, and that ws is killed while it waits: what is there then?"
# (For the index: a dotfile directory that mise manages, as in inside.sh.)
mkdir -p "$W/home/d" "$W/home/.config/mise/dotfiles/d"
printf '[dotfiles]\n' >"$W/home/.config/mise/config.toml"
printf '{"files":[{"target":"~/d","source":"%s","mode":"copy","state":"differs","origin":{"config":"%s","config_root":"%s","source":"%s"}}],"edits":[],"history":{}}' \
  "$W/home/.config/mise/dotfiles/d" "$W/home/.config/mise/config.toml" "$W/home" "$W/home/.config/mise/dotfiles/d" >"$W/fake/status.json"
printf 'dot status --json\tstatus.json\t0\n' >"$W/fake/mise.rules"
for disk in windows linux; do
  at=$W
  [ $disk = windows ] || at=$R
  echo "     disk of $disk"
  for what in registry index; do
    for program in ws-0.3.0 ws-last ws-k1 ws; do
      # (Where the file is found all the time there is nothing to wait for, and nothing beside it.)
      case "$version $disk $program $what" in
      "2 windows ws "*) expected=kept ;;
      "2 windows ws-k1 registry") expected=lost ;;
      *" ws "*) expected=found ;;
      *) expected=any ;;
      esac
      "$R/bin/pair" killed "$R/bin" $program "$W" "$at/killed-$what-$program" 4000 $what $expected || failed=$((failed + 1))
    done
  done
done

echo "== one ws writes all the time, and another one is ended at any moment of its work (it only says what it saw)"
for disk in windows linux; do
  at=$W seconds=10
  [ $disk = windows ] || at=$R
  [ "$version $disk" != "2 windows" ] || seconds=90
  echo "     disk of $disk, $seconds seconds each"
  for program in ws-0.3.0 ws-k1 ws; do "$R/bin/pair" ended "$R/bin" $program "$W" "$at/ended-$program" $seconds || failed=$((failed + 1)); done
done

echo "== ws claude-settings with made-up settings, the home on that disk (it only says what it sees)"
for disk in windows linux; do
  for program in ws-0.3.0 ws; do
    H=$W/settings-$program
    [ $disk = windows ] || H=$R/settings-$program
    mkdir -p "$H/home/.claude" "$H/repo/dotfiles/claude" "$H/temp"
    printf '{"model":"one"}\n' >"$H/repo/dotfiles/claude/settings.seed.json"
    printf '{"theme":"of-the-repository"}\n' >"$H/repo/dotfiles/claude/settings.enforced.json"
    printf '{"theme":"of-a-person"}\n' >"$H/home/.claude/settings.json"
    chmod 600 "$H/home/.claude/settings.json"
    said=$(env -i PATH="$R/bin" HOME="$H/home" WS_REPO="$H/repo" WS_STATE_DIR="$R/settings-state-$disk-$program" WS_CONFIG_DIR="$W/config" \
      TMPDIR="$H/temp" WSFAKE_DIR="$W/fake" WS_NONINTERACTIVE=1 "$R/bin/$program" claude-settings 2>&1)
    code=$?
    echo "     disk of $disk, $program: exit $code, the merged settings are there: $(grep -q of-the-repository "$H/home/.claude/settings.json" && echo yes || echo no)"
    printf '%s\n' "$said" | cut -c1-500 | sed 's/^/     | /'
  done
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
