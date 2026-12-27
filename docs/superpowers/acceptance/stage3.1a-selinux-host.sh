#!/usr/bin/bash --norc
# The check of `ws claude-settings` on a host that enforces SELinux: the cases of
# docs/superpowers/acceptance/stage3.1a-selinux-host.md, in a new directory, with made-up settings.
#
#   stage3.1a-selinux-host.sh <new directory> <the program> <its sha256> [no-policy]
#
# The program lies in the directory that the new one is made in. Nothing is started but the program
# and tools in /usr/bin and /usr/sbin by their whole paths. Nothing is asked of a file system but
# of that directory, those above it, and the new one; and nothing of the real settings.
# <no-policy>: a trial on a machine whose SELinux has no policy. What needs one is "not tried".
#
# Each line is a case: ok, FAILED, VOID (the check did not reach what it is about), not tried.
# 0: nothing FAILED or is VOID.
set -u
root=${1:-} program=${2:-} sum=${3:-} trial=${4:-}
bad=0

stop() {
  printf 'stopped: %s\n' "$1"
  exit 1
}

# say <the case> <0: ok> <what>
say() {
  if [ "$2" = 0 ]; then
    printf 'ok        %-4s %s\n' "$1" "$3"
  else
    printf 'FAILED    %-4s %s\n' "$1" "$3"
    bad=1
  fi
}

skip() { printf 'not tried %-4s %s\n' "$1" "$2"; }

void() {
  printf 'VOID      %-4s %s\n' "$1" "$2"
  bad=1
}

# --- what has to be so before the first start ---------------------------------------------

case $trial in '' | no-policy) ;; *) stop "the fourth word can only be no-policy" ;; esac
for path in "$root" "$program"; do
  case $path in /*) ;; *) stop "an absolute path is needed: $path" ;; esac
  case $path in *[!A-Za-z0-9/._-]*) stop "a path of letters, digits and /._- only" ;; esac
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
  kind=$(kind_of "$way")
  case $kind in
  ext4 | xfs | btrfs) ;;
  *) stop "$way is on \"$kind\": nothing is looked at, made or started there" ;;
  esac
  [ ! -L "$way" ] || stop "$way is a link: give the path without one"
  [ -d "$way" ] || stop "$way is not a directory"
done
[ ! -L "$program" ] && [ -f "$program" ] || stop "$program is not a file"

if [ "$trial" != no-policy ]; then
  [ "$(/usr/sbin/getenforce)" = Enforcing ] || stop "SELinux does not enforce"
  case $(/usr/bin/tr -d '\0' </proc/self/attr/current) in
  *:*:*) ;;
  *) stop "this process has no label: there is no policy" ;;
  esac
fi
for tool in awk cat chcon chmod env find grep ls mkdir mv sed sha256sum sort stat strace timeout tr; do
  [ -x "/usr/bin/$tool" ] || stop "/usr/bin/$tool is not there"
done
/usr/bin/strace -qq -o /dev/null -e trace=none /usr/bin/env -i /usr/bin/cat /dev/null ||
  stop "strace cannot follow a program here: 8 to 10 and 13 cannot be shown"
[ "$(/usr/bin/sha256sum <"$program")" = "$sum  -" ] || stop "that is another program"
umask 022
# (Where no file has a label, `stat` says so each time.)
exec 3>&2
[ "$trial" = no-policy ] && exec 3>/dev/null
/usr/bin/mkdir -m 700 -- "$root" || stop "the directory is there already"

# --- the program and its made-up world ----------------------------------------------------

# run <world> <where its words go> [<what starts it>...]: the program, in that place alone.
run() {
  local at=$1 out=$2
  shift 2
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
  /usr/bin/grep -q made-up-mine "$file" || stop "the person's rule is not there"
}

# The repository names a rule more: something to do.
newer_layer() {
  local layer=$1/repo/dotfiles/claude/settings.enforced.json
  /usr/bin/sed -i 's/"Bash(made-up-one:[*])"/&, "Bash(made-up-two:*)"/' "$layer"
  /usr/bin/grep -q made-up-two "$layer" || stop "the repository's rule is not there"
}

# Whether both rules more are in the settings: the repository's was added, the person's has stayed.
is_merged() {
  /usr/bin/grep -q made-up-two "$(settings "$1")" && /usr/bin/grep -q made-up-mine "$(settings "$1")"
}

# Bytes, inode, owner, mode, times and label of a file; and only what is compared of a label.
all_of() { /usr/bin/stat -c '%i %U %a %Y %Z %C' "$1" 2>&3 && /usr/bin/sha256sum <"$1"; }
label_of() { /usr/bin/stat -c %C "$1" 2>&3 | /usr/bin/sed 's/^[^:]*:[^:]*://'; }

# refused <the case> <world> <word in its message> <what>: 1, and the settings are as they were.
refused() {
  local at=$2 before ended
  before=$(all_of "$(settings "$at")")
  run "$at" "$at/out"
  ended=$?
  [ "$ended" = 1 ] && [ "$before" = "$(all_of "$(settings "$at")")" ] &&
    /usr/bin/grep -q -- "$3" "$at/out" && [ "$(beside "$at")" = 'hooks settings.json ' ]
  say "$1" $? "$4 (status $ended)"
}

beside() { /usr/bin/ls -A "$1/home/.claude" | /usr/bin/tr '\n' ' '; }

# --- the cases ----------------------------------------------------------------------------

at=$root/1
world "$at"
run "$at" "$at/out"
ended=$?
[ "$ended" = 0 ] && [ "$(/usr/bin/stat -c %a "$(settings "$at")")" = 600 ] &&
  [ "$(label_of "$(settings "$at")")" = "$(label_of "$at/home/.claude")" ]
say 1 $? "no settings yet: made, 0600, with the directory's type (status $ended)"

before=$(all_of "$(settings "$at")")
run "$at" "$at/out2"
ended=$?
[ "$ended" = 0 ] && [ "$before" = "$(all_of "$(settings "$at")")" ]
say 2 $? "the same again: nothing changed (status $ended)"

at=$root/3
merged_world "$at"
newer_layer "$at"
was=$(label_of "$(settings "$at")") old=$(/usr/bin/sha256sum <"$(settings "$at")")
inode=$(/usr/bin/stat -c %i "$(settings "$at")")
traced "$at" "$at/trace" fgetxattr,rename,renameat,renameat2
ended=$?
[ "$ended" = 0 ] && [ "$was" = "$(label_of "$(settings "$at")")" ] &&
  [ "$inode" != "$(/usr/bin/stat -c %i "$(settings "$at")")" ] &&
  is_merged "$at"
say 3 $? "an ordinary replacement: type and level are the old ones (status $ended)"
copies=0
for copy in "$at"/state/claude-settings/copies/*; do
  [ "$(/usr/bin/sha256sum <"$copy")" = "$old" ] && copies=$((copies + 1))
done
[ "$copies" = 1 ]
say 3b $? "one copy of the bytes that were replaced"

# The label was asked of the old and of the new file, and answered, before the step. (After it the
# program looks at the settings again.)
/usr/bin/awk -v no_policy="$trial" '
  !step && / fgetxattr[(].*"security[.]selinux"/ {
    if (no_policy == "" && $0 !~ /[)] = [1-9][0-9]*$/) next
    if ($0 ~ /\/home\/[.]claude\/settings[.]json>/) old = NR
    if ($0 ~ /\/home\/[.]claude\/[.]settings[.]json[.]ws-[0-9a-f]+>/) new = NR }
  / rename(at2?)?[(].*"settings[.]json"/ { step = NR }
  END { exit !(old && new && step) }' "$at/trace"
say 10 $? "both labels were asked for before the step"

kept=$(/usr/bin/find "$at/state" -mindepth 1 -print | /usr/bin/grep -c .)
loose=$(/usr/bin/find "$at/state" -mindepth 1 '(' -type d ! -perm 700 -o -type f ! -perm 600 ')')
others=$(
  want=$(label_of "$at/state")
  /usr/bin/find "$at/state" -mindepth 1 -print | while IFS= read -r path; do
    [ "$(label_of "$path")" = "$want" ] || printf '%s ' "$path"
  done
)
# (The lock, two directories, the record, the question, and at least the copy of 3.)
[ "$kept" -ge 6 ] && [ -z "$loose" ] && [ -z "$others" ]
say 11 $? "what ws keeps ($kept) is 0700 and 0600, with its directory's type"

if [ "$trial" = no-policy ]; then
  for n in 4 5 6 7 12; do skip "$n" "it needs a policy"; done
else
  at=$root/4
  merged_world "$at"
  newer_layer "$at"
  if /usr/bin/chcon -u system_u "$(settings "$at")" 2>/dev/null; then
    run "$at" "$at/out"
    ended=$?
    [ "$ended" = 0 ] && is_merged "$at"
    say 4 $? "another user in the label is no reason (status $ended)"
  else
    skip 4 "the policy does not let this account set that user"
  fi

  at=$root/5
  merged_world "$at"
  newer_layer "$at"
  /usr/bin/chcon -t user_tmp_t "$(settings "$at")" || stop "chcon -t"
  refused 5 "$at" 'has another SELinux label' "another type: refused, nothing touched"

  at=$root/6
  merged_world "$at"
  newer_layer "$at"
  /usr/bin/chcon -l s0:c1 "$(settings "$at")" || stop "chcon -l"
  refused 6 "$at" 'has another SELinux label' "another level: refused, nothing touched"

  at=$root/7
  merged_world "$at"
  /usr/bin/chcon -t user_tmp_t "$(settings "$at")" || stop "chcon -t"
  before=$(all_of "$(settings "$at")")
  run "$at" "$at/out"
  ended=$?
  [ "$ended" = 0 ] && [ "$before" = "$(all_of "$(settings "$at")")" ]
  say 7 $? "another type and nothing to change: nothing touched (status $ended)"

  at=$root/12
  merged_world "$at"
  newer_layer "$at"
  /usr/bin/chcon -t user_tmp_t "$at/home/.claude" "$(settings "$at")" || stop "chcon -t"
  run "$at" "$at/out"
  ended=$?
  [ "$ended" = 0 ] && is_merged "$at" &&
    [ "$(label_of "$(settings "$at")")" = "$(label_of "$at/home/.claude")" ]
  say 12 $? "directory and file with the same other type: replaced (status $ended)"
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
  local name=$1 error=$2 which=$3 shift_by=$4 what=$5 at=$root/$1 file wanted n k hit before ended
  local words=()
  case $which in
  settings) file='/home/[.]claude/settings[.]json>' ;;
  new) file='/home/[.]claude/[.]settings[.]json[.]ws-[0-9a-f]+>' ;;
  esac
  wanted="fgetxattr[(][0-9]+<[^>]*$file, \"security[.]selinux\""
  /usr/bin/mkdir -- "$at" || stop "$name"
  merged_world "$at/look"
  newer_layer "$at/look"
  traced "$at/look" "$at/look.trace" fgetxattr,openat
  ended=$?
  [ "$ended" = 0 ] || stop "$name: without an error it ended with $ended"
  n=$(place "$at/look.trace" "$wanted")
  [ -n "$n" ] || stop "$name: the program does not ask for this label"
  words=(-e "inject=fgetxattr:error=$error:when=$((n + shift_by))")
  if [ "$trial" = no-policy ]; then
    # Here the program would find that nothing goes by labels. That question fails too, which
    # counts as "it does": the first one behind this label's.
    k=$(/usr/bin/awk -v wanted="$wanted" '
      / fgetxattr[(]/ && $0 ~ wanted { asked = 1 }
      / openat[(]/ { n++; if (asked && /"\/proc\/self\/attr\/current"/) { print n; exit } }' \
      "$at/look.trace")
    [ -n "$k" ] && [ "$shift_by" = 0 ] && words+=(-e "inject=openat:error=EACCES:when=$k")
  fi
  merged_world "$at/put"
  newer_layer "$at/put"
  before=$(all_of "$(settings "$at/put")")
  traced "$at/put" "$at/put.trace" fgetxattr,openat "${words[@]}"
  ended=$?
  hit=$(/usr/bin/grep -F '(INJECTED)' "$at/put.trace" | /usr/bin/grep -F ' fgetxattr(')
  # One question was answered so, whichever: without that, neither this check nor its test (the
  # shift) has shown anything.
  if [ "$(/usr/bin/grep -c . <<<"$hit")" != 1 ] ||
    ! /usr/bin/grep -Eq "fgetxattr[(].* = -1 $error " <<<"$hit"; then
    void "$name" "$what: no single question was answered with $error"
    return
  fi
  if /usr/bin/grep -Eq "$wanted.* = -1 $error " <<<"$hit"; then
    if [ "$shift_by" != 0 ]; then
      say "$name" 1 "$what: not noticed"
      return
    fi
  elif [ "$shift_by" != 0 ]; then
    [ "$ended" = 1 ]
    say "$name" $? "$what (status $ended, answered: $(/usr/bin/sed 's/.*, "\([a-z_.0-9]*\)",.*/\1/' <<<"$hit"))"
    return
  else
    void "$name" "$what: the error reached another question"
    return
  fi
  [ "$ended" = 1 ] && [ "$before" = "$(all_of "$(settings "$at/put")")" ] &&
    [ "$(beside "$at/put")" = 'hooks settings.json ' ] &&
    /usr/bin/grep -q 'SELinux label cannot be read' "$at/put.trace.out"
  say "$name" $? "$what (status $ended)"
}

put 8a ENODATA settings 0 "the settings have no label, it says: refused, nothing touched"
put 8b ENODATA new 0 "the new file has no label, it says: refused, nothing touched"
put 9a EACCES settings 0 "the settings' label cannot be read: refused, nothing touched"
put 9b EACCES new 0 "the new file's label cannot be read: refused, nothing touched"
put 9c EACCES settings 1 "the check itself: an error at the next question is noticed as another"

# --- where the program has looked ----------------------------------------------------------

at=$root/13
merged_world "$at"
newer_layer "$at"
traced "$at" "$at/trace" %file,%network,%process
ended=$?
# Each path that it named (both of a call that has two), joined to the directory that it was named
# from. What is not in this world or a directory above it is in the short list, or the case has
# failed; so has a path with `..` in it, which is not worked out here.
strange=$(/usr/bin/awk -v root="$at" -v program="$program" '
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
      if (!is_known(path)) print path
    }
  }
  function is_known(path) {
    if (path "/" ~ /\/[.][.]\//) return 0
    if (path == root || index(path, root "/") == 1 || index(root, path "/") == 1 || path == "/") return 1
    if (path == program || path ~ /^\/proc\/(self|[0-9]+)\/(attr\/current|maps)$/) return 1
    if (path == "/proc/filesystems" || path == "/dev/null") return 1
    if (path ~ /^\/(usr\/)?lib(64)?\// || path ~ /^\/etc\/ld[.]so[.]/) return 1
    return path ~ /^\/sys\/fs\/cgroup\// || path == "/proc/self/cgroup"
  }' "$at/trace" | /usr/bin/sort -u | /usr/bin/tr '\n' ' ')
# (It has named its settings, or the list above says nothing.)
[ "$ended" = 0 ] && [ -z "$strange" ] && /usr/bin/grep -q 'settings[.]json' "$at/trace"
say 13 $? "it looked at nothing outside this directory, and used no network: ${strange:-none} (status $ended)"

# --- what it said ---------------------------------------------------------------------------

# (Every rule and value of these worlds has the word, but for the paths that the program is told.)
/usr/bin/find "$root" -name '*out*' -type f -print >"$root/outs"
heard=$(/usr/bin/grep -c . "$root/outs")
while IFS= read -r out; do /usr/bin/grep -l made-up "$out"; done <"$root/outs" >"$root/said"
[ "$heard" -ge 10 ] && [ ! -s "$root/said" ]
say 14 $? "none of its words ($heard starts) has a rule or a value of the settings or the layers"

printf 'the directory stays: %s\n' "$root"
exit "$bad"
