#!/usr/bin/bash --norc
# The check of `ws claude-settings` on a host that enforces SELinux: the cases of
# docs/superpowers/acceptance/stage3.1a-selinux-host.md, in a new directory, with made-up settings.
#
#   stage3.1a-selinux-host.sh <new directory> <the program> <its sha256> [no-policy]
#
# The program lies in the directory that the new one is made in. Nothing is started but the program
# and tools in /usr/bin and /usr/sbin by their whole paths. Nothing is asked of a file system but
# of that directory, those above it, the new one, and the kernel's own (/proc, /sys/fs/selinux); and
# nothing of the real settings.
# <no-policy>: a rehearsal on a machine whose SELinux has no policy. What needs one is "not tried",
# no label is read, and it says nothing about labels.
#
# Each line is a case: ok, FAILED, VOID (it has shown nothing: something that it goes by could not
# be read, was not as it had to be before the start, or was not reached), not tried.
# What cannot be read is never taken for the same, for nothing, or for none.
# 0: every case came out, and none is FAILED or VOID.
set -u
# (What the tools say of a file's kind is compared below, and would else be in the host's language.)
export LC_ALL=C
root=${1:-} program=${2:-} sum=${3:-} trial=${4:-}
bad=0 starts=0
declare -A came=()

stop() {
  printf 'stopped: %s\n' "$1"
  exit 1
}

# say <the case> <0: ok> <what>
say() {
  if [ "$2" = 0 ]; then
    printf 'ok        %-4s %s\n' "$1" "$3"
    came[$1]=${came[$1]-ok}
  else
    printf 'FAILED    %-4s %s\n' "$1" "$3"
    came[$1]=FAILED bad=1
  fi
}

skip() {
  printf 'not tried %-4s %s\n' "$1" "$2"
  came[$1]=${came[$1]-not tried}
}

void() {
  printf 'VOID      %-4s %s\n' "$1" "$2"
  came[$1]=VOID bad=1
}

# --- what has to be so before the first start ---------------------------------------------

case $trial in '' | no-policy) ;; *) stop "the fourth word can only be no-policy" ;; esac
[[ $sum =~ ^[0-9a-f]{64}$ ]] || stop "the third word has to be the program's sha256"
for path in "$root" "$program"; do
  case $path in /*) ;; *) stop "an absolute path is needed: $path" ;; esac
  case $path in *[!A-Za-z0-9/._-]*) stop "a path of letters, digits and /._- only" ;; esac
  case $path in *made-up*) stop "a path without the word made-up, which 14 looks for" ;; esac
  case $path/ in *//* | */./* | */../*) stop "a path without empty parts, . and .." ;; esac
done
parent=${root%/*}
case ${program#"$parent"/} in "$program" | */*) stop "the program has to be in $parent" ;; esac

# The kind of the mount that a path is on, by the kernel's own list: this asks no file system.
kind_of() {
  /usr/bin/awk -v path="$1" '
    { at = $5; gsub(/\\040/, " ", at)
      if (at == "/" || path == at || index(path, at "/") == 1)
        if (length(at) >= length(best)) { best = at; for (i = 7; $i != "-"; i++); kind = $(i + 1) } }
    END { print kind }' /proc/self/mountinfo
}

# From / downwards: a directory is looked at only when the list says that it is on a local mount,
# and the way ends at the first link, because the list has no paths that go through one.
way=
rest=${parent#/}
while [ -n "$rest" ]; do
  way=$way/${rest%%/*}
  case $rest in */*) rest=${rest#*/} ;; *) rest= ;; esac
  kind=$(kind_of "$way") || stop "the kernel's list of mounts cannot be read"
  case $kind in
  ext4 | xfs | btrfs) ;;
  *) stop "$way is on \"$kind\": nothing is looked at, made or started there" ;;
  esac
  [ ! -L "$way" ] || stop "$way is a link: give the path without one"
  [ -d "$way" ] || stop "$way is not a directory"
done
[ ! -L "$program" ] && [ -f "$program" ] || stop "$program is not a file"
for tool in awk cat chcon chmod env find grep ls mkdir mv sed sha256sum stat strace timeout tr; do
  [ -x "/usr/bin/$tool" ] || stop "/usr/bin/$tool is not there"
done

# --- what is read: labels, facts, sums -----------------------------------------------------

# Each of these says what it was asked for, or nothing and 1. No pipe is between the tool and its
# status, and `local` stands alone, because it has a status of its own.

# Whether this is a whole label, with a level, that a file or a process really has. `stat` says "?"
# where it could not ask, and the kernel `unlabeled_t` where there is no label that it knows.
is_label() {
  local part='[A-Za-z0-9_.-]+' level='s[0-9]+(:c[0-9]+([.,]c[0-9]+)*)?'
  [[ $1 =~ ^$part:$part:$part:$level(-$level)?$ ]] && [[ $1 != *:unlabeled_t:* ]]
}

# label_of <path>. (In a rehearsal it is these words, whatever there is, and nothing is asked.)
label_of() {
  local label
  if [ "$trial" = no-policy ]; then
    printf 'no policy\n'
    return
  fi
  label=$(/usr/bin/stat -c %C -- "$1") && is_label "$label" && printf '%s\n' "$label"
}

# same <label> <label>: type and level, which are all that `ws` compares. Only two labels that were
# read can be the same.
same() {
  [ "$trial" = no-policy ] && return
  is_label "$1" && is_label "$2" && [ "${1#*:*:}" = "${2#*:*:}" ]
}

fact_of() {
  local fact
  fact=$(/usr/bin/stat -c "$1" -- "$2") && [ -n "$fact" ] && printf '%s\n' "$fact"
}

sum_of() {
  local got
  got=$(/usr/bin/sha256sum <"$1") && [[ $got =~ ^[0-9a-f]{64}\ \ -$ ]] && printf '%s\n' "${got%% *}"
}

# Bytes, inode, owner, mode, times and the whole label.
all_of() {
  local label facts bytes
  label=$(label_of "$1") && facts=$(fact_of '%i %u %a %Y %Z' "$1") && bytes=$(sum_of "$1") &&
    printf '%s\n' "$label" "$facts" "$bytes"
}

# has <text> <file>: 0 it is there, 1 it is not, 2 that is not known.
has() {
  /usr/bin/grep -qF -- "$1" "$2"
  case $? in 0) return 0 ;; 1) return 1 ;; *) return 2 ;; esac
}

# lines_of <file>: how many it has, counted by the shell itself.
lines_of() {
  local all=()
  mapfile -t all <"$1" && [ "${#all[@]}" -gt 0 ] && printf '%s\n' "${#all[@]}"
}

# lets <permission> <label>: whether the policy lets this process do that to a file with that label.
# It is what the kernel asks itself before a label is changed, asked through the file that it has
# for this. Nothing changes by it. 0: yes. 1: no. 2: that is not known, or the policy refuses this
# process nothing (a "permissive" type: the lowest bit of the last number).
lets() {
  local of=/sys/fs/selinux/class/file class bit answer=''
  local form='^([0-9a-f]{1,8})( [0-9a-f]{1,8}){3} [0-9]+ ([0-9a-f]{1,8})$'
  class=$(/usr/bin/cat "$of/index") && bit=$(/usr/bin/cat "$of/perms/$1") || return 2
  [[ $class =~ ^[0-9]{1,5}$ ]] && [[ $bit =~ ^([1-9]|[12][0-9]|3[0-2])$ ]] || return 2
  {
    printf '%s %s %s' "$process_label" "$2" "$class" >&3 && { IFS= read -r answer <&3 || :; }
  } 3<>/sys/fs/selinux/access || return 2
  [[ $answer =~ $form ]] || return 2
  ((0x${BASH_REMATCH[3]} & 1)) && return 2
  ((0x${BASH_REMATCH[1]} >> (bit - 1) & 1))
}

# refusal <path> <its label> <the label that `chcon` did not give it> <new file> <chcon's word>:
# whether it is the policy that does not let this account do that. That `chcon` failed shows
# nothing: it can be broken, or be stopped by something else. So it is started again, and followed.
# 0: it came to one call, for this file and this whole label; the kernel refused that one with
# EACCES; the label has stayed; and the policy, asked by itself, lets this process take the old
# label away and give it, and does not let it give the new one.
# 1: anything else. Why is in `why`.
other='the call was another one, or it was not refused with EACCES: '
refusal() {
  local path=$1 was=$2 want=$3 trace=$4 word=$5 all=() ended now call line
  local denied='^(\\0)?", [0-9]+, 0\) += -1 EACCES \(Permission denied\)$'
  /usr/bin/strace -qq -s 4096 -o "$trace" -e trace=setxattr,lsetxattr,fsetxattr \
    /usr/bin/chcon "$word" -- "$path" 2>"$trace.said"
  ended=$?
  why="chcon, started again, ended with $ended"
  [ "$ended" = 1 ] || return 1
  now=$(label_of "$path") && [ "$now" = "$was" ] || {
    why="after chcon was started again the label is ${now:-not to be read}"
    return 1
  }
  mapfile -t all <"$trace"
  why="chcon came to ${#all[@]} calls that set a label, and not to one"
  [ "${#all[@]}" = 1 ] || return 1
  call="setxattr(\"$path\", \"security.selinux\", \"$want" line=${all[0]#l}
  why="$other${all[0]}"
  [[ $line == "$call"* ]] && [[ ${line#"$call"} =~ $denied ]] || return 1
  why="the policy, asked by itself, does not answer, or does not let this process relabel the file at all"
  lets relabelfrom "$was" && lets relabelto "$was" || return 1
  lets relabelto "$want"
  case $? in
  0) why="the kernel refused it with EACCES, but the policy lets this process do it: it is something else" ;;
  1) return 0 ;;
  *) why="the policy, asked by itself, does not say whether it is allowed" ;;
  esac
  return 1
}

process_label=$(/usr/bin/tr -d '\0' 2>/dev/null </proc/self/attr/current)
if [ "$trial" = no-policy ]; then
  case $process_label in *:*:*) stop "this machine has a policy: a rehearsal shows nothing here" ;; esac
else
  mode=$(/usr/sbin/getenforce) || stop "getenforce does not answer"
  [ "$mode" = Enforcing ] || stop "SELinux does not enforce: $mode"
  is_label "$process_label" || stop "this process has no label that can be read: there is no policy"
  printf 'SELinux enforces, and this runs as %s\n' "$process_label"
fi
/usr/bin/strace -qq -o /dev/null -e trace=none /usr/bin/env -i /usr/bin/cat /dev/null ||
  stop "strace cannot follow a program here: 8 to 10 and 13 cannot be shown"
found=$(sum_of "$program") || stop "the program cannot be read"
[ "$found" = "$sum" ] || stop "that is another program"
umask 022
/usr/bin/mkdir -m 700 -- "$root" || stop "the directory is there already"
if [ "$trial" != no-policy ]; then
  # (So that a host without labels at this place ends here, and not as a row of VOID.)
  label=$(label_of "$root") || stop "the label of a new directory here cannot be read, or is none"
  printf 'a new directory here is %s\n' "$label"
fi

# told_apart: on a file of its own, that a refusal by the policy is told from a `chcon` that fails,
# and that the policy really refuses this process something. (`getenforce` speaks for the host, and
# not for the type that this runs as.) Three relabellings: one that is allowed; one to a type that
# no policy has, where `chcon` fails and the label stays, as after a refusal; and one to the type of
# this very process, which is none for a file. Nothing but that file is changed. Why not: in `why`.
told_apart() {
  local file=$1 was allowed own user role type level
  why="a file cannot be made, or its label cannot be read"
  printf '' >"$file" && was=$(label_of "$file") || return 1
  IFS=: read -r user role own level <<<"$process_label"
  IFS=: read -r user role type level <<<"$was"
  why="no relabelling is possible here, so a refusal would say nothing"
  /usr/bin/chcon --type=user_tmp_t -- "$file" && allowed=$(label_of "$file") &&
    [ "$allowed" = "$user:$role:user_tmp_t:$level" ] && lets relabelto "$allowed" || return 1
  refusal "$file" "$allowed" "$user:$role:made_up_type_t:$level" "$file.unknown" --type=made_up_type_t && {
    why="a type that does not exist was taken for a refusal by the policy"
    return 1
  }
  # (For this reason, and no other: it was followed, and the kernel does not know that type.)
  [[ $why == "$other"*' = -1 EINVAL (Invalid argument)' ]] || {
    why="a type that does not exist: $why"
    return 1
  }
  refusal "$file" "$allowed" "$user:$role:$own:$level" "$file.refused" "--type=$own"
}
if [ "$trial" != no-policy ]; then
  /usr/bin/mkdir -- "$root/before" && told_apart "$root/before/file" ||
    stop "a refusal by the policy cannot be told from a failure here, or it refuses this process nothing: $why"
  printf 'before    the policy refuses this process a relabelling, and that is told from a failure\n'
fi

# --- the program and its made-up world ----------------------------------------------------

# run <world> <where its words go> [<what starts it>...]: the program, in that place alone.
run() {
  local at=$1 out=$2
  shift 2
  starts=$((starts + 1))
  (
    cd "$at/run" || exit 125
    exec /usr/bin/env -i "HOME=$at/home" "WS_REPO=$at/repo" "WS_STATE_DIR=$at/state" \
      "WS_CONFIG_DIR=$at/config" "TMPDIR=$at/tmp" "XDG_CONFIG_HOME=$at/config" \
      "XDG_STATE_HOME=$at/state" "XDG_RUNTIME_DIR=$at/run" "WS_DEBUG_MANAGED_SETTINGS=$at/none" \
      PATH=/usr/bin LC_ALL=C /usr/bin/timeout 60 "$@" "$program" claude-settings \
      </dev/null >"$out" 2>&1
  )
}

# traced <world> <trace> <system calls> [<strace's further words>...]
traced() {
  local at=$1 trace=$2 calls=$3
  shift 3
  run "$at" "$trace.out" /usr/bin/strace -f -y -qq -o "$trace" -e "trace=$calls" "$@" --
}

settings() { printf '%s' "$1/home/.claude/settings.json"; }

# A new world: a home with one hook file that can be run, a checkout with the two layers, and
# nothing else. The hook has the one form that `ws` knows, or the status would be 3.
world() {
  local at=$1
  /usr/bin/mkdir -p -- "$at/home/.claude/hooks" "$at/repo/dotfiles/claude" \
    "$at/repo/scripts/ws" "$at/state" "$at/config" "$at/tmp" "$at/run" || stop "a world"
  printf '' >"$at/repo/scripts/ws/actions.toml"
  printf '#!/bin/sh\nexit 0\n' >"$at/home/.claude/hooks/h.sh"
  /usr/bin/chmod 700 "$at/home/.claude/hooks/h.sh"
  printf '{"model": "made-up"}\n' >"$at/repo/dotfiles/claude/settings.seed.json"
  /usr/bin/cat >"$at/repo/dotfiles/claude/settings.enforced.json" <<'EOF'
{
  "permissions": {"allow": ["Bash(made-up-one:*)"]},
  "hooks": {
    "PreToolUse": [
      {"matcher": "Bash", "hooks": [{"type": "command", "command": "\"$HOME/.claude/hooks/h.sh\""}]}
    ]
  }
}
EOF
}

# A world after its first merge, in which the person has a rule more: by an editor, that is by a
# new file and a rename. (Without the first merge that rule would be asked about: status 4.)
merged_world() {
  local at=$1 file ended
  file=$(settings "$at")
  world "$at"
  printf '{"mine": "made-up-marker"}\n' >"$file"
  /usr/bin/chmod 600 "$file"
  run "$at" "$at/first.out"
  ended=$?
  [ "$ended" = 0 ] || stop "a first merge ended with $ended: $(/usr/bin/cat "$at/first.out")"
  /usr/bin/sed 's/"Bash(made-up-one:[*])"/&, "Bash(made-up-mine:*)"/' "$file" >"$file.new"
  /usr/bin/chmod 600 "$file.new"
  /usr/bin/mv -f "$file.new" "$file"
  has made-up-mine "$file" || stop "the person's rule is not there"
}

# The repository names a rule more: something to do.
newer_layer() {
  local layer=$1/repo/dotfiles/claude/settings.enforced.json
  /usr/bin/sed -i 's/"Bash(made-up-one:[*])"/&, "Bash(made-up-two:*)"/' "$layer"
  has made-up-two "$layer" || stop "the repository's rule is not there"
}

# Whether both rules more are in the settings: the repository's was added, the person's has stayed.
is_merged() { has made-up-two "$(settings "$1")" && has made-up-mine "$(settings "$1")"; }

# What lies in ~/.claude, in one line.
beside() {
  local names
  names=$(/usr/bin/ls -A -- "$1/home/.claude") && printf '%s' "${names//$'\n'/ }"
}

# relabel <the case> <user|type|level> <value> <path>...: gives each path that part of the label.
# What `chcon` says of itself counts for nothing: the whole label is read before and after, and
# after it has to be the one before with that part, and only that part, changed.
# 0: so it is, for each. 2: `chcon` failed, and the label is the one before. (Whether it was refused
# is another question.) 1: anything else, and VOID is said. With 1 and 2 the program must not be started.
relabel() {
  local name=$1 part=$2 value=$3 path was is want user role type level ended
  shift 3
  for path in "$@"; do
    was=$(label_of "$path") || {
      void "$name" "before chcon: the label of ${path#"$root"/} cannot be read, or is none"
      return 1
    }
    IFS=: read -r user role type level <<<"$was"
    case $part in
    user) want=$value:$role:$type:$level ;;
    type) want=$user:$role:$value:$level ;;
    level) want=$user:$role:$type:$value ;;
    esac
    [ "$was" != "$want" ] || {
      void "$name" "before chcon: ${path#"$root"/} has that $part already ($was)"
      return 1
    }
    /usr/bin/chcon "--${part/level/range}=$value" -- "$path"
    ended=$?
    is=$(label_of "$path") || {
      void "$name" "after chcon: the label of ${path#"$root"/} cannot be read, or is none"
      return 1
    }
    [ "$ended" != 0 ] && [ "$is" = "$was" ] && return 2
    [ "$ended" = 0 ] && [ "$is" = "$want" ] || {
      void "$name" "after chcon ($ended): ${path#"$root"/} is $is, and has to be $want"
      return 1
    }
    printf 'label     %-4s %s: %s -> %s\n' "$name" "${path#"$root"/}" "$was" "$is"
  done
}

# compared_to_directory <the case> <same|other> <world>: whether the settings have the type and
# level of their directory, which a new file gets. If it is not as it has to be, VOID is said.
compared_to_directory() {
  local file directory now=other
  file=$(label_of "$(settings "$3")") && directory=$(label_of "$3/home/.claude") || {
    void "$1" "before the start: a label cannot be read, or is none"
    return 1
  }
  same "$file" "$directory" && now=same
  [ "$now" = "$2" ] || {
    void "$1" "before the start: the settings are $file and their directory is $directory"
    return 1
  }
}

# untouched <the case> <world> <status> <word in its message, or nothing> <what>: starts it, and it
# has to end with that status, with the settings as they were in everything, and nothing beside them.
untouched() {
  local name=$1 at=$2 status=$3 word=$4 what=$5 before after names ended
  before=$(all_of "$(settings "$at")") || {
    void "$name" "before the start: the settings' label, facts or bytes cannot be read"
    return
  }
  run "$at" "$at/out"
  ended=$?
  after=$(all_of "$(settings "$at")") && names=$(beside "$at") || {
    void "$name" "after the start: the settings' label, facts or bytes cannot be read (status $ended)"
    return
  }
  [ "$ended" = "$status" ] && [ "$before" = "$after" ] && [ "$names" = 'hooks settings.json' ] &&
    { [ -z "$word" ] || has "$word" "$at/out"; }
  say "$name" $? "$what (status $ended)"
}

# (What a case says of labels is said only where they were read.)
labels() { [ "$trial" = no-policy ] || printf ', %s' "$1"; }

# --- the cases ----------------------------------------------------------------------------

at=$root/1
world "$at"
run "$at" "$at/first.out"
ended=$?
if mode=$(fact_of %a "$(settings "$at")") && is=$(label_of "$(settings "$at")") &&
  want=$(label_of "$at/home/.claude"); then
  [ "$ended" = 0 ] && [ "$mode" = 600 ] && same "$is" "$want"
  say 1 $? "no settings yet: made, 0600$(labels "with the directory's type and level") (status $ended)"
else
  void 1 "the new file's mode or label, or the directory's, cannot be read (status $ended)"
fi

untouched 2 "$at" 0 '' "the same again: nothing changed"

at=$root/3
merged_world "$at"
newer_layer "$at"
file=$(settings "$at")
if was=$(label_of "$file") && old=$(sum_of "$file") && inode=$(fact_of %i "$file"); then
  traced "$at" "$at/trace" fgetxattr,rename,renameat,renameat2,exit_group
  ended=$?
  if is=$(label_of "$file") && now=$(fact_of %i "$file"); then
    [ "$ended" = 0 ] && same "$was" "$is" && [ "$inode" != "$now" ] && is_merged "$at"
    say 3 $? "an ordinary replacement$(labels "type and level are the old ones") (status $ended)"
  else
    void 3 "after the start: the settings' label or inode cannot be read (status $ended)"
  fi
  copies=0 unread=0
  for copy in "$at"/state/claude-settings/copies/*; do
    if got=$(sum_of "$copy"); then
      [ "$got" = "$old" ] && copies=$((copies + 1))
    else
      unread=1
    fi
  done
  if [ "$unread" = 0 ]; then
    [ "$copies" = 1 ]
    say 3b $? "one copy of the bytes that were replaced"
  else
    void 3b "a copy cannot be read"
  fi
else
  void 3 "before the start: the settings' label, bytes or inode cannot be read"
  void 3b "case 3 was not started"
fi

# The label was asked of the old and of the new file, and answered, before the step. (After it the
# program looks at the settings again.) What is said is in which lines: silence is no answer, and
# neither is a trace that was read in part.
if said=$(/usr/bin/awk -v no_policy="$trial" '
  !step && / fgetxattr[(].*"security[.]selinux"/ {
    if (no_policy == "" && $0 !~ /[)] = [1-9][0-9]*$/) next
    if ($0 ~ /\/home\/[.]claude\/settings[.]json>/) old = NR
    if ($0 ~ /\/home\/[.]claude\/[.]settings[.]json[.]ws-[0-9a-f]+>/) new = NR }
  / rename(at2?)?[(].*"settings[.]json"/ { step = NR }
  / exit_group[(][0-9]+[)]/ { ended = 1 }
  END { print old + 0, new + 0, step + 0, "of " NR, ended ? "to its end" : "without its end" }' "$at/trace") &&
  lines=$(lines_of "$at/trace") &&
  [[ $said =~ ^([0-9]+)\ ([0-9]+)\ ([0-9]+)\ of\ ${lines}\ to\ its\ end$ ]]; then
  old=${BASH_REMATCH[1]} new=${BASH_REMATCH[2]} step=${BASH_REMATCH[3]}
  [ "$old" -gt 0 ] && [ "$new" -gt 0 ] && [ "$step" -gt "$old" ] && [ "$step" -gt "$new" ]
  say 10 $? "both labels were asked for$(labels "and answered,") before the step (lines $old, $new and $step of $lines)"
else
  void 10 "the trace was not read, or not to the program's end: ${said:-nothing}"
fi

# (The lock, two directories, the record, the question, and at least the copy of 3.)
kept=0 loose='' others='' unread=''
if /usr/bin/find "$at/state" -mindepth 1 -print >"$root/kept" && want=$(label_of "$at/state"); then
  while IFS= read -r path; do
    kept=$((kept + 1))
    if mode=$(fact_of '%a %F' "$path") && is=$(label_of "$path"); then
      case $mode in '700 directory' | '600 regular file' | '600 regular empty file') ;; *) loose+="$path " ;; esac
      same "$is" "$want" || others+="$path "
    else
      unread+="$path "
    fi
  done <"$root/kept"
  if [ -z "$unread" ]; then
    [ "$kept" -ge 6 ] && [ -z "$loose" ] && [ -z "$others" ]
    say 11 $? "what ws keeps ($kept) is 0700 and 0600$(labels "with its directory's type and level"): ${loose:-no other mode}$(labels "${others:-no other label}")"
  else
    void 11 "the mode or the label of these cannot be read: $unread"
  fi
else
  void 11 "what ws keeps cannot be listed, or its directory's label cannot be read"
fi

if [ "$trial" = no-policy ]; then
  for n in 4 5 6 7 12; do skip "$n" "it needs a policy"; done
else
  at=$root/4
  merged_world "$at"
  newer_layer "$at"
  file=$(settings "$at")
  relabel 4 user system_u "$file"
  case $? in
  0)
    if compared_to_directory 4 same "$at" && was=$(label_of "$file"); then
      run "$at" "$at/out"
      ended=$?
      if is=$(label_of "$file"); then
        [ "$ended" = 0 ] && is_merged "$at" && same "$was" "$is"
        say 4 $? "another user in the label is no reason, type and level are the old ones (status $ended)"
      else
        void 4 "after the start: the settings' label cannot be read (status $ended)"
      fi
    fi
    ;;
  2)
    was=$(label_of "$file") || was=
    if [ -n "$was" ] && refusal "$file" "$was" "system_u:${was#*:}" "$at/refused" --user=system_u; then
      skip 4 "the policy does not let this account give a file the user system_u: $was stays"
      /usr/bin/cat "$at/refused"
    else
      void 4 "chcon failed, and that is no refusal by the policy: ${why:-the label cannot be read}"
      printf 'stopped: nothing is tried after this. The directory stays: %s\n' "$root"
      printf 'result: NOT passed\n'
      exit 1
    fi
    ;;
  esac

  # refused <the case> <type|level> <value> <what>
  refused() {
    at=$root/$1
    merged_world "$at"
    newer_layer "$at"
    relabel "$1" "$2" "$3" "$(settings "$at")"
    case $? in
    0) compared_to_directory "$1" other "$at" && untouched "$1" "$at" 1 'has another SELinux label' "$4" ;;
    2) void "$1" "chcon failed, and the label is as it was" ;;
    esac
  }
  refused 5 type user_tmp_t "another type: refused, nothing touched"
  refused 6 level s0:c1 "another level: refused, nothing touched"

  at=$root/7
  merged_world "$at"
  relabel 7 type user_tmp_t "$(settings "$at")"
  case $? in
  0) compared_to_directory 7 other "$at" && untouched 7 "$at" 0 '' "another type and nothing to change: nothing touched" ;;
  2) void 7 "chcon failed, and the label is as it was" ;;
  esac

  at=$root/12
  merged_world "$at"
  newer_layer "$at"
  file=$(settings "$at")
  relabel 12 type user_tmp_t "$at/home/.claude" "$file"
  case $? in
  0)
    if compared_to_directory 12 same "$at" && was=$(label_of "$file"); then
      run "$at" "$at/out"
      ended=$?
      if is=$(label_of "$file") && want=$(label_of "$at/home/.claude"); then
        [ "$ended" = 0 ] && is_merged "$at" && same "$was" "$is" && same "$want" "$is"
        say 12 $? "directory and file with the same other type: replaced, and so is the new one (status $ended)"
      else
        void 12 "after the start: a label cannot be read (status $ended)"
      fi
    fi
    ;;
  2) void 12 "chcon failed, and the label is as it was" ;;
  esac
fi

# --- an answer of the kernel's put in ------------------------------------------------------

# The number, among all `fgetxattr` calls, of the first that asks for the label of this file.
place() {
  /usr/bin/awk -v wanted="$2" '/ fgetxattr[(]/ { n++; if ($0 ~ wanted) { print n; exit } }' "$1"
}

# put <the case> <error> <settings|new> <shift> <what>
#
# The same world twice: once to see where the question comes, once with the error put in there.
# It counts only if exactly one `fgetxattr` was answered so, and that was the one for
# `security.selinux` of this very file. An error at the access list's or another attribute's
# question ends the program with 1 as well, and would show nothing. (With a shift that is what
# has to be noticed.)
put() {
  local name=$1 error=$2 which=$3 shift_by=$4 what=$5 at=$root/$1 file answer wanted n k line of asked before after names ended
  local words=() hits=()
  case $which in
  settings) file='settings[.]json' ;;
  new) file='[.]settings[.]json[.]ws-[0-9a-f]+' ;;
  esac
  answer=' fgetxattr[(][0-9]+<([^>]+)>, "([a-z_.0-9]+)",.* = -1 '"$error "
  wanted="fgetxattr[(][0-9]+<[^>]*/home/[.]claude/$file>, \"security[.]selinux\""
  /usr/bin/mkdir -- "$at" || stop "$name"
  merged_world "$at/look"
  newer_layer "$at/look"
  traced "$at/look" "$at/look.trace" fgetxattr,open,openat
  ended=$?
  [ "$ended" = 0 ] || stop "$name: without an error it ended with $ended"
  n=$(place "$at/look.trace" "$wanted")
  [ -n "$n" ] || stop "$name: the program does not ask for this label"
  words=(-e "inject=fgetxattr:error=$error:when=$((n + shift_by))")
  if [ "$trial" = no-policy ]; then
    # Here the program would find that nothing goes by labels. That question fails too, which
    # counts as "it does": the first one behind this label's, by the call that opens the file.
    # (glibc and musl have another one for that, and strace counts each by itself.)
    k=$(/usr/bin/awk -v wanted="$wanted" '
      / fgetxattr[(]/ && $0 ~ wanted { asked = 1 }
      match($0, / open(at)?[(]/) {
        call = substr($0, RSTART + 1, RLENGTH - 2); n[call]++
        if (asked && /"\/proc\/self\/attr\/current"/) { print call, n[call]; exit } }' \
      "$at/look.trace")
    [ -n "$k" ] || {
      void "$name" "$what: the question whether anything goes by labels is not in the trace"
      return
    }
    [ "$shift_by" != 0 ] || words+=(-e "inject=${k% *}:error=EACCES:when=${k#* }")
  fi
  merged_world "$at/put"
  newer_layer "$at/put"
  before=$(all_of "$(settings "$at/put")") || {
    void "$name" "$what: before the start the settings' label, facts or bytes cannot be read"
    return
  }
  traced "$at/put" "$at/put.trace" fgetxattr,open,openat "${words[@]}"
  ended=$?
  # One question was answered so, whichever, and the shell itself reads whose it was: without that,
  # neither this check nor its test (the shift) has shown anything.
  while IFS= read -r line; do
    case $line in *' fgetxattr('*'(INJECTED)'*) hits+=("$line") ;; esac
  done <"$at/put.trace" || hits=()
  if [ "${#hits[@]}" != 1 ] ||
    ! [[ ${hits[0]} =~ $answer ]]; then
    void "$name" "$what: no single question was answered with $error"
    return
  fi
  of=${BASH_REMATCH[1]#"$at/put/home/.claude/"} asked=${BASH_REMATCH[2]}
  if [[ $asked == security.selinux && $of =~ ^$file$ ]]; then
    if [ "$shift_by" != 0 ]; then
      say "$name" 1 "$what: not noticed"
      return
    fi
  elif [ "$shift_by" != 0 ]; then
    [ "$ended" = 1 ]
    say "$name" $? "$what (status $ended, answered: $asked of $of)"
    return
  else
    void "$name" "$what: the error reached another question ($asked of $of)"
    return
  fi
  after=$(all_of "$(settings "$at/put")") && names=$(beside "$at/put") || {
    void "$name" "$what: after the start the settings' label, facts or bytes cannot be read"
    return
  }
  [ "$ended" = 1 ] && [ "$before" = "$after" ] && [ "$names" = 'hooks settings.json' ] &&
    has 'SELinux label cannot be read' "$at/put.trace.out"
  say "$name" $? "$what (status $ended)"
}

put 8a ENODATA settings 0 "the settings have no label, it says: refused, nothing touched"
put 8b ENODATA new 0 "the new file has no label, it says: refused, nothing touched"
put 9a EACCES settings 0 "the settings' label cannot be read: refused, nothing touched"
put 9b EACCES new 0 "the new file's label cannot be read: refused, nothing touched"
put 9c EACCES settings 1 "the check itself: an error at the next question is noticed as another"

# --- where the program has looked ----------------------------------------------------------

# strange <trace> <world>: each path that was named (both of a call that has two), joined to the
# directory that it was named from. What is not in this world or a directory above it is in the
# short list, or it is said here, and so is a path with `..` in it, which is not worked out, and a
# call for the network. The last line is how many lines were read, and whether the program's end is
# among them, so that a trace that was not read, or not whole, is not one without anything strange.
strange() {
  /usr/bin/awk -v root="$2" -v program="$program" '
  / exit_group[(][0-9]+[)]/ { ended = 1 }
  / (exit_group|exit|clone3?|vfork|fork|wait4)[(]/ || / [+][+][+] / || / --- / { next }
  / (socket|connect|sendto|sendmsg|bind)[(]/ { print "network"; next }
  {
    n = / (rename|link|symlink)(at2?)?[(]/ ? 2 : 1
    line = $0
    while (n-- > 0) {
      if (!match(line, /"[^"]*"/)) next
      before = substr(line, 1, RSTART - 1); path = substr(line, RSTART + 1, RLENGTH - 2)
      line = substr(line, RSTART + RLENGTH)
      from = ""; if (match(before, /[A-Z_0-9]+<[^>]*>[^<]*$/)) { from = substr(before, RSTART); sub(/^[^<]*</, "", from); sub(/>.*$/, "", from) }
      if (path == "") path = from; else if (path !~ /^\//) path = from "/" path
      if (!is_known(path) && !told[path]++) print path
    }
  }
  function is_known(path) {
    if (path "/" ~ /\/[.][.]\//) return 0
    if (path == root || index(path, root "/") == 1 || index(root, path "/") == 1 || path == "/") return 1
    if (path == program || path ~ /^\/proc\/(self|[0-9]+)\/(attr\/current|maps)$/) return 1
    if (path == "/proc/filesystems" || path == "/dev/null") return 1
    if (path ~ /^\/(usr\/)?lib(64)?\// || path ~ /^\/etc\/ld[.]so[.]/) return 1
    return path ~ /^\/sys\/fs\/cgroup\// || path == "/proc/self/cgroup"
  }
  END { print "lines " NR, ended ? "to its end" : "without its end" }' "$1"
}

# The reading itself, tried on lines of which it is known what is to be said.
at=$root/13
world "$at"
/usr/bin/cat >"$root/tried" <<EOF2
1 openat(AT_FDCWD<$at/run>, "$(settings "$at")", O_RDONLY) = 3<$(settings "$at")>
1 openat(AT_FDCWD<$at/run>, "/made-up/elsewhere", O_RDONLY) = 3</made-up/elsewhere>
1 newfstatat(3<$at/home>, "../../../aside", {}, 0) = 0
1 renameat(3<$at/home>, "one", 4</made-up>, "two") = 0
1 socket(AF_UNIX, SOCK_STREAM, 0) = 5
1 exit_group(0) = ?
EOF2
said=$(strange "$root/tried" "$at")
ended=$?
expected="/made-up/elsewhere
$at/home/../../../aside
/made-up/two
network
lines 6 to its end"
if [ "$ended" != 0 ] || [ "$said" != "$expected" ]; then
  void 13 "the reading of a trace ($ended) does not say what is strange in lines that were made up for it"
else
  merged_world "$at"
  newer_layer "$at"
  traced "$at" "$at/trace" %file,%network,%process
  ended=$?
  if said=$(strange "$at/trace" "$at") && lines=$(lines_of "$at/trace") &&
    [ "${said##*$'\n'}" = "lines $lines to its end" ]; then
    # (It has named its settings, or the list above says nothing.)
    named=0
    has "$(settings "$at")" "$at/trace" || named=$?
    said=${said%"lines $lines to its end"}
    [ "$ended" = 0 ] && [ "$named" = 0 ] && [ -z "$said" ]
    say 13 $? "it looked at nothing outside this directory, and used no network, in $lines calls: ${said:-none} (status $ended)"
  else
    void 13 "the trace was not read, or not to the program's end: ${said##*$'\n'} (status $ended)"
  fi
fi

# --- what it said ---------------------------------------------------------------------------

# (Every rule and value of these worlds has the word, but for the paths that the program is told.)
# As many files as there were starts, each read; and the same search finds the word where it is.
if /usr/bin/find "$root" -name '*out' -type f -print >"$root/outs" && heard=$(lines_of "$root/outs"); then
  told='' unread=''
  while IFS= read -r out; do
    has made-up "$out"
    case $? in 0) told+="${out#"$root"/} " ;; 1) ;; *) unread+="${out#"$root"/} " ;; esac
  done <"$root/outs"
  if [ -n "$unread" ] || [ "$heard" != "$starts" ] || ! has made-up "$(settings "$root/3")"; then
    void 14 "$heard files were found for $starts starts; not read: ${unread:-none}"
  else
    [ -z "$told" ]
    say 14 $? "none of its words ($heard starts) has a rule or a value of the settings or the layers: ${told:-none}"
  fi
else
  void 14 "what it said cannot be listed"
fi

# --- the end ----------------------------------------------------------------------------------

# (So that nobody switched it off while the cases ran.)
if [ "$trial" = no-policy ]; then
  skip 15 "it needs a policy"
elif mode=$(/usr/sbin/getenforce) && [ "$mode" = Enforcing ] &&
  /usr/bin/mkdir -- "$root/after" && told_apart "$root/after/file"; then
  say 15 0 "after the cases SELinux enforces, and the policy refuses this process what it refused before"
else
  void 15 "after the cases: getenforce says ${mode:-nothing}, or the policy does not refuse as before: ${why:-}"
fi

for n in 1 2 3 3b 10 11 4 5 6 7 12 8a 8b 9a 9b 9c 13 14 15; do
  case $n:${trial:-policy}:${came[$n]-nothing} in
  *:ok | *:FAILED | *:VOID | 4:policy:'not tried') ;;
  [4567]:no-policy:'not tried' | 1[25]:no-policy:'not tried') ;;
  *) void "$n" "this case did not come to a result (${came[$n]-nothing})" ;;
  esac
done
printf 'the directory stays: %s\n' "$root"
if [ "$bad" != 0 ]; then
  printf 'result: NOT passed\n'
elif [ "$trial" = no-policy ]; then
  printf 'result: a rehearsal without a policy. It shows nothing about labels, and is no acceptance\n'
else
  printf 'result: passed, with SELinux enforcing%s\n' "$([ "${came[4]}" = ok ] || printf ', case 4 not tried')"
fi
exit "$bad"
