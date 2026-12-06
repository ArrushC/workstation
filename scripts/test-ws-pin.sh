#!/usr/bin/env bash
# test-ws-pin.sh — scripts/ws-pin.sh moves the ws pin only forwards, only to a published
# release, and keeps nothing when the lock fails or comes back without provenance. Runs the
# real script on a copy of config.toml and mise.lock, with stand-ins for gh and mise.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
TOOL='"github:ArrushC/workstation"'
pass=0
fail=0

mkdir -p "$T/bin"
# gh: the release list the case wrote, as `gh release list --json` prints it.
cat >"$T/bin/gh" <<'SH'
#!/usr/bin/env bash
cat "$WS_PIN_TEST/releases.json"
SH
# mise lock: append the platform's section to the copy's mise.lock, as the case asks.
cat >"$T/bin/mise" <<'SH'
#!/usr/bin/env bash
mode="$(cat "$WS_PIN_TEST/mode")"
[ "$mode" != fail ] || { echo "mise ERROR failed to resolve" >&2; exit 1; }
# A lock that also rewrites another tool's entry (the sidecar-path rewrite seen before).
[ "$mode" != meddle ] || sed -i '0,/^checksum = "sha256:/s//checksum = "sha256:f/' "$WS_PIN_ROOT/mise.lock"
# A lock that keeps pointing at another release.
stale=""
[ "$mode" != stale ] || stale=1
plat=""
while [ $# -gt 0 ]; do
  [ "$1" != --platform ] || plat="$2"
  shift
done
v="$(sed -n 's/.*\[{ \]*version = "\([^"]*\)".*/\1/p; s/^"github:ArrushC\/workstation" = { version = "\([^"]*\)".*/\1/p' "$WS_PIN_ROOT/config.toml" | head -1)"
{
  printf '\n[tools."github:ArrushC/workstation"."platforms.%s"]\n' "$plat"
  printf 'checksum = "sha256:%064d"\n' 0
  [ -z "$stale" ] || v=0.0.0
  printf 'url = "https://github.com/ArrushC/workstation/releases/download/ws-v%s/ws-%s-%s"\n' "$v" "$v" "$plat"
  [ "$mode" = noprov ] || printf 'provenance = "github-attestations"\n'
} >>"$WS_PIN_ROOT/mise.lock"
SH
chmod +x "$T/bin/gh" "$T/bin/mise"

# releases <tag[:draft|:pre]>...
releases() {
  local r tag kind sep="" out="["
  for r in "$@"; do
    tag="${r%%:*}"
    kind=""
    [ "$r" = "$tag" ] || kind="${r##*:}"
    out="$out$sep{\"tagName\":\"$tag\",\"isDraft\":$([ "$kind" = draft ] && echo true || echo false),\"isPrerelease\":$([ "$kind" = pre ] && echo true || echo false)}"
    sep=","
  done
  printf '%s]\n' "$out" >"$T/releases.json"
}

# fresh [pinned version]: a copy of the real config and lock, with or without the tool line.
fresh() {
  rm -rf "$T/root"
  mkdir -p "$T/root/dotfiles/claude"
  # Without the tool's own line and lock entries, so the fixture is the same whether or not
  # the tree under test already pins it (the pin PR's does).
  grep -vF "$TOOL = " "$ROOT/config.toml" >"$T/root/config.toml"
  awk -v tool="$TOOL" '/^\[/ { skip = index($0, tool) > 0 } !skip { print }' "$ROOT/mise.lock" >"$T/root/mise.lock"
  echo tools >"$T/root/dotfiles/claude/CLAUDE.md"
  if [ -n "${1:-}" ]; then
    sed -i "s|^\[tools\]\$|[tools]\n$TOOL = { version = \"$1\", version_prefix = \"ws-v\" }|" "$T/root/config.toml"
  fi
  rm -rf "$T/before"
  cp -r "$T/root" "$T/before"
  echo ok >"$T/mode"
}

# The script with its production flag off and on, whichever the checkout's own says: what it
# does with releases is tested with the flag off, and the flag itself both ways.
sed 's/^PRODUCTION=.*/PRODUCTION=0/' "$ROOT/scripts/ws-pin.sh" >"$T/ws-pin-off.sh"
sed 's/^PRODUCTION=.*/PRODUCTION=1/' "$ROOT/scripts/ws-pin.sh" >"$T/ws-pin-on.sh"
run() {
  OUT="$(PATH="$T/bin:$PATH" WS_PIN_TEST="$T" WS_PIN_ROOT="$T/root" WS_PIN_GEN_TOOL_MEMORY=true \
    GITHUB_OUTPUT="" bash "$T/ws-pin-off.sh" "$@" 2>"$T/err")"
  RC=$?
}

pin_lines() { grep -cF "$TOOL = " "$T/root/config.toml"; }
pinned() { sed -n "s|^$TOOL = { version = \"\\([^\"]*\\)\".*|\\1|p" "$T/root/config.toml"; }
unchanged() { diff -r "$T/before" "$T/root" >/dev/null; }

check() { # check <name> <condition...>
  local name="$1"
  shift
  if "$@"; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    echo "FAIL: $name (rc=$RC out=$(tr '\n' ' ' <<<"$OUT") err=$(tail -1 "$T/err"))"
  fi
}
is() { [ "$1" = "$2" ]; }

# 1. No entry yet: the line goes straight after [tools].
fresh
releases ws-v0.1.1
run
check "1 first pin" is "$RC|$OUT|$(pinned)|$(pin_lines)" "0|production=false
changed=true
version=0.1.1|0.1.1|1"
check "1 placed after [tools]" is "$(grep -n -A1 '^\[tools\]$' "$T/root/config.toml" | sed -n '2s/^[0-9]*-\("[^"]*"\).*/\1/p')" "$TOOL"
check "1 asset patterns keep mise's template" grep -qF 'ws-{{version}}-x86_64-pc-windows-msvc.zip' "$T/root/config.toml"

# 2. An older pin is replaced, not added to.
fresh 0.1.1
releases ws-v0.1.1 ws-v0.1.2
run
check "2 replaced" is "$RC|$(pinned)|$(pin_lines)" "0|0.1.2|1"

# 3. Already at the highest release.
fresh 0.1.2
releases ws-v0.1.1 ws-v0.1.2
run
check "3 nothing to do" is "$RC|$OUT" "0|production=false
changed=false
version=0.1.2"
check "3 untouched" unchanged

# 4. The pin is ahead of what this run sees (a run finishing out of order).
fresh 0.1.3
releases ws-v0.1.2
run
check "4 never backwards" is "$RC|$OUT" "0|production=false
changed=false
version=0.1.3"
check "4 untouched" unchanged

# 5. A draft or pre-release is not published; versions order numerically.
fresh 0.1.2
releases ws-v0.1.11:draft ws-v0.1.10 ws-v0.1.9 ws-v0.2.0:pre v9.9.9
run
check "5 highest published" is "$RC|$(pinned)" "0|0.1.10"

# 6. The lock fails: nothing is kept.
fresh 0.1.1
releases ws-v0.1.2
echo fail >"$T/mode"
run
check "6 lock failure exits 1" is "$RC" 1
check "6 untouched" unchanged

# 7. A lock without provenance is refused: nothing is kept.
fresh 0.1.1
releases ws-v0.1.2
echo noprov >"$T/mode"
run
check "7 no provenance exits 1" is "$RC" 1
check "7 names the tool" grep -q 'github:ArrushC/workstation.*attestation' "$T/err"
check "7 untouched" unchanged

# A lock that touches another tool's entry is refused: nothing is kept.
fresh 0.1.1
releases ws-v0.1.2
echo meddle >"$T/mode"
run
check "other entries changed exits 1" is "$RC" 1
check "other entries changed: says so" grep -q 'changed entries of other tools' "$T/err"
check "other entries changed: untouched" unchanged

# A lock entry that points at another release is refused.
fresh 0.1.1
releases ws-v0.1.2
echo stale >"$T/mode"
run
check "stale lock entry exits 1" is "$RC" 1
check "stale lock entry: untouched" unchanged

# 8. --dry-run reports and writes nothing.
fresh 0.1.1
releases ws-v0.1.2
run --dry-run
check "8 dry run reports" is "$RC|$OUT" "0|production=false
changed=true
version=0.1.2"
check "8 untouched" unchanged

# No release at all (before the first one).
fresh
releases
run
check "no releases" is "$RC|$OUT" "0|production=false
changed=false
version="
check "no releases: untouched" unchanged

# The floor: phase 0's placeholders are never proposed, alone or beside a real release.
fresh
releases ws-v0.0.1 ws-v0.0.2 ws-v0.0.3
run
check "placeholders only: nothing proposed" is "$RC|$OUT" "0|production=false
changed=false
version="
check "placeholders only: untouched" unchanged
check "placeholders only: says why" grep -q 'below the floor' "$T/err"
fresh
releases ws-v0.0.3 ws-v0.1.0
run
check "a real release beside placeholders is proposed" is "$RC|$(pinned)" "0|0.1.0"

# The production flag is the script's own constant, reported whatever the releases are.
run --production
check "production flag is reported" is "$RC|$OUT" "0|false"
check "the flag on is reported" is "$(bash "$T/ws-pin-on.sh" --production)" "true"
check "the checkout's own flag is 0 or 1, once" is "$(grep -cE '^PRODUCTION=[01]$' "$ROOT/scripts/ws-pin.sh")" "1"
fresh
releases ws-v0.0.3
OUT="$(PATH="$T/bin:$PATH" WS_PIN_TEST="$T" WS_PIN_ROOT="$T/root" WS_PIN_GEN_TOOL_MEMORY=true GITHUB_OUTPUT="" bash "$T/ws-pin-on.sh" 2>"$T/err")"
RC=$?
check "floor and production are independent" is "$RC|$OUT" "0|production=true
changed=false
version="

# What the pin job does with the PR: its state counts as well as its version.
state() { bash "$ROOT/scripts/ws-pin-state.sh" "$@"; }
RC=0
OUT=""
check "state: nothing to propose" is "$(state "" "" none false)" none
check "state: no PR yet" is "$(state 0.1.0 "" none false)" rewrite
check "state: a new release" is "$(state 0.1.1 0.1.0 true false)" rewrite
check "state: same release, draft, not approved" is "$(state 0.1.0 0.1.0 true false)" skip
# Approved since the PR was opened: written again on main as it is, not marked ready as it stands.
check "state: same release, approved since" is "$(state 0.1.0 0.1.0 true true)" rewrite
for want in "" 0.1.0 0.1.1; do
  for have in "" 0.1.0; do
    for draft in true false none; do
      for production in true false; do
        check "state: never promote ($want/$have/$draft/$production)" is \
          "$(state "$want" "$have" "$draft" "$production" | grep -c promote)" 0
      done
    done
  done
done
check "state: same release, ready, approved" is "$(state 0.1.0 0.1.0 false true)" skip
check "state: same release, ready, approval withdrawn" is "$(state 0.1.0 0.1.0 false false)" rewrite
check "state: a new release once approved" is "$(state 0.1.1 0.1.0 false true)" rewrite

# The compatibility gate's question (scripts/ws-pinned.sh): is the tree pinned, and if it is
# not, may the gate be skipped?
PIN_LINE='"github:ArrushC/workstation" = { version = "0.1.6", version_prefix = "ws-v", platforms = {} }'
tree() { # tree <name> <production 0|1> <config.toml text> [config.linux.toml text]
  rm -rf "${T:?}/${1:?}"
  mkdir -p "$T/$1/scripts"
  sed "s/^PRODUCTION=.*/PRODUCTION=$2/" "$ROOT/scripts/ws-pin.sh" >"$T/$1/scripts/ws-pin.sh"
  printf '%s\n' "$3" >"$T/$1/config.toml"
  [ $# -lt 4 ] || printf '%s\n' "$4" >"$T/$1/config.linux.toml"
}
pinned_state() { # pinned_state <name> [--base-production true]: "<rc>|<stdout>"
  local name="$1"
  shift
  OUT="$(bash "$ROOT/scripts/ws-pinned.sh" "$@" "$T/$name" 2>"$T/err")"
  RC=$?
  printf '%s|%s' "$RC" "$OUT"
}
tree pinned 0 "[tools]
$PIN_LINE"
check "pinned: the line ws-pin.sh writes" is "$(pinned_state pinned)" "0|pinned"
tree pinned1 1 "[tools]
$PIN_LINE"
check "pinned: the same once production is approved" is "$(pinned_state pinned1)" "0|pinned"
tree unpinned 0 "[tools]
jq = \"1.8.2\"
# \"github:ArrushC/workstation\" = { version = \"0.1.6\" } (not yet)"
check "unpinned: before the first production pin the gate may be skipped" is "$(pinned_state unpinned)" "0|unpinned"
# Once production is approved, a tree without the pin is not "nothing to check".
tree removed 1 "[tools]
jq = \"1.8.2\""
check "removed: the pin gone after approval is an error" is "$(pinned_state removed)" "1|"
check "removed: and it says why" grep -q "pins no github:ArrushC/workstation" "$T/err"
# Removing the pin and the approval in one change: the base branch still says approved.
tree both 0 "[tools]
jq = \"1.8.2\""
check "removed with the approval: caught by the base" is "$(pinned_state both --base-production true)" "1|"
check "removed with the approval: not caught without a base" is "$(pinned_state both --base-production false)" "0|unpinned"
# The pin in other spellings mise reads: never "unpinned", approved or not.
n=0
for spelling in \
  "  $PIN_LINE" \
  "'github:ArrushC/workstation' = { version = \"0.1.6\" }" \
  '"github:ArrushC/workstation"={version="0.1.6"}' \
  '"github:ArrushC/workstation" = "0.1.6"' \
  '"github:ArrushC/workstation" = { min_version = "0.1.0", version = "0.1.6" }'; do
  n=$((n + 1))
  tree "spelt$n" 0 "[tools]
$spelling"
  check "another spelling $n is an error, not a skip" is "$(pinned_state "spelt$n")" "1|"
  check "another spelling $n says so" grep -q "not on the line scripts/ws-pin.sh writes" "$T/err"
done
tree table 0 "[tools]
jq = \"1\"

[tools.\"github:ArrushC/workstation\"]
version = \"0.1.6\""
check "a [tools.<name>] table is an error, not a skip" is "$(pinned_state table)" "1|"
tree elsewhere 0 "[tools]
jq = \"1\"" "[tools]
$PIN_LINE"
check "a pin in another config file is an error, not a skip" is "$(pinned_state elsewhere)" "1|"
rm -rf "${T:?}/none" && mkdir -p "$T/none"
check "no config.toml at all is an error" is "$(pinned_state none)" "1|"
# The same tool under another name or in another file mise loads: an error, approved or not.
tree other-backend 0 "[tools]
\"ubi:ArrushC/workstation\" = \"0.1.6\""
check "another backend is an error, not a skip" is "$(pinned_state other-backend)" "1|"
tree lower 0 "[tools]
\"github:arrushc/workstation\" = { version = \"0.1.6\" }"
check "another case is an error, not a skip" is "$(pinned_state lower)" "1|"
tree confd 0 "[tools]
jq = \"1\""
mkdir -p "$T/confd/conf.d"
printf '[tools]\n%s\n' "$PIN_LINE" >"$T/confd/conf.d/ws.toml"
check "a pin in conf.d is an error, not a skip" is "$(pinned_state confd)" "1|"
# A key spelt with a TOML escape names the tool without the letters being there.
tree escaped 0 "[tools]
\"github:\\u0041rrushC/workstation\" = { version = \"0.1.6\" }"
check "an escaped key is an error, not a skip" is "$(pinned_state escaped)" "1|"
check "an escaped key says so" grep -q "TOML .u escape" "$T/err"
tree escaped-table 0 "[tools.\"github:ArrushC\\U0000002Fworkstation\"]
version = \"0.1.6\""
check "an escaped table name is an error, not a skip" is "$(pinned_state escaped-table)" "1|"
tree escaped-value 0 "[tools]
jq = \"1\"
[vars]
note = \"caf\\u00e9\""
check "an escape in a value is nobody's business" is "$(pinned_state escaped-value)" "0|unpinned"
# Arguments: a value that is missing or is not true/false is an error, not "false".
check "--base-production with no value" is "$(
  timeout 10 bash "$ROOT/scripts/ws-pinned.sh" --base-production 2>/dev/null
  echo "$?"
)" 1
check "--base-production True" is "$(pinned_state unpinned --base-production True)" "1|"
check "--base-production empty" is "$(pinned_state unpinned --base-production "")" "1|"
# --base-commit: what the commit before says, read from the tree's own history.
tree hist 1 "[tools]
$PIN_LINE"
(
  cd "$T/hist" && git init -q . && git add -A &&
    git -c user.name=t -c user.email=t@example.invalid commit -q -m "approved and pinned"
) >/dev/null 2>&1
printf '[tools]\njq = "1"\n' >"$T/hist/config.toml"
sed -i 's/^PRODUCTION=.*/PRODUCTION=0/' "$T/hist/scripts/ws-pin.sh"
check "pin and approval removed since HEAD: caught from history" is "$(pinned_state hist --base-commit HEAD)" "1|"
check "a base commit that cannot be read is an error" is "$(pinned_state hist --base-commit 0000000000000000000000000000000000000000)" "1|"
check "a base commit that cannot be read says so" grep -q "cannot be read" "$T/err"
printf '#!/usr/bin/env bash\necho maybe\n' >"$T/hist/scripts/ws-pin.sh"
check "a pin script that does not answer true or false is an error" is "$(pinned_state hist --base-production false)" "1|"
# The approval transition (stage 7.2): PRODUCTION=1 merges before the first pin.
UNPINNED='[tools]
jq = "1"'
PINNED="[tools]
$PIN_LINE"
history() { # history <name> <base production> <base config> <production now> <config now>
  tree "$1" "$2" "$3"
  (
    cd "$T/$1" && git init -q . && git add -A &&
      git -c user.name=t -c user.email=t@example.invalid commit -q -m base
  ) >/dev/null 2>&1
  sed "s/^PRODUCTION=.*/PRODUCTION=$4/" "$ROOT/scripts/ws-pin.sh" >"$T/$1/scripts/ws-pin.sh"
  printf '%s\n' "$5" >"$T/$1/config.toml"
}
history approve 0 "$UNPINNED" 1 "$UNPINNED"
check "the approval itself: approved here, not on the base, nothing pinned" is "$(pinned_state approve --base-commit HEAD)" "0|unpinned"
check "the approval itself says what it is" grep -q "approves production pins" "$T/err"
check "the approval with the base given as a flag" is "$(pinned_state approve --base-production false)" "0|unpinned"
check "approved and unpinned with no base to ask is an error" is "$(pinned_state approve)" "1|"
history interval 1 "$UNPINNED" 1 "$UNPINNED"
check "after the approval, before the pin: another change fails" is "$(pinned_state interval --base-commit HEAD)" "1|"
check "after the approval, before the pin: it says the pin has not merged" grep -q "first pin has not merged yet" "$T/err"
history firstpin 1 "$UNPINNED" 1 "$PINNED"
check "the first pin, onto an approved base" is "$(pinned_state firstpin --base-commit HEAD)" "0|pinned"
history earlypin 0 "$UNPINNED" 0 "$PINNED"
check "the draft pin PR before approval is pinned (its production-pin check is what fails)" is "$(pinned_state earlypin --base-commit HEAD)" "0|pinned"
# What the transition must not open: removing an established pin, however it is dressed.
history unpin 1 "$PINNED" 1 "$UNPINNED"
check "pin removed, approval kept" is "$(pinned_state unpin --base-commit HEAD)" "1|"
check "pin removed says the base pins it" grep -q "the base pins github:ArrushC/workstation" "$T/err"
history unpin-both 1 "$PINNED" 0 "$UNPINNED"
check "pin and approval removed together" is "$(pinned_state unpin-both --base-commit HEAD)" "1|"
history unpin-reapprove 0 "$PINNED" 1 "$UNPINNED"
check "a pin on an unapproved base removed by a change that approves" is "$(pinned_state unpin-reapprove --base-commit HEAD)" "1|"
history unpin-plain 0 "$PINNED" 0 "$UNPINNED"
check "a pin removed with production never approved is still an error" is "$(pinned_state unpin-plain --base-commit HEAD)" "1|"
history unpin-respelt 1 "[tools]
'github:ArrushC/workstation' = \"0.1.6\"" 1 "$UNPINNED"
check "a base pin in another spelling, removed" is "$(pinned_state unpin-respelt --base-commit HEAD)" "1|"
history disapprove 1 "$UNPINNED" 0 "$UNPINNED"
check "approval withdrawn before any pin: the base still says approved" is "$(pinned_state disapprove --base-commit HEAD)" "1|"
# The production-pin check asks the base, not the tree it runs in (scripts/ws-production-
# approved.sh): the tree can be a merge made before the approval, and a pin PR must not
# approve itself.
approved() { # approved <name> <rev>: "<rc>|<stdout>"
  OUT="$(bash "$ROOT/scripts/ws-production-approved.sh" "$2" "$T/$1" 2>"$T/err")"
  RC=$?
  printf '%s|%s' "$RC" "${OUT%% (*}"
}
history stale 1 "$UNPINNED" 0 "$PINNED"
check "approved on the base, a stale tree that says not: approved" is "$(approved stale HEAD)" "0|production pins are approved"
history selfapprove 0 "$UNPINNED" 1 "$PINNED"
check "not approved on the base, a tree that approves itself: not approved" is "$(approved selfapprove HEAD)" "1|"
check "and it says the base is what counts" grep -q "on the base branch" "$T/err"
check "a base that cannot be read is not approved" is "$(approved stale 0000000000000000000000000000000000000000)" "1|"
check "no base given is not approved" is "$(
  bash "$ROOT/scripts/ws-production-approved.sh" >/dev/null 2>&1
  echo $?
)" "1"
tree nopin 0 "$UNPINNED"
(
  cd "$T/nopin" && rm scripts/ws-pin.sh && git init -q . && git add -A &&
    git -c user.name=t -c user.email=t@example.invalid commit -q -m base
) >/dev/null 2>&1
check "a base with no pin script is not approved" is "$(approved nopin HEAD)" "1|"
history unsure 0 "$UNPINNED" 0 "$UNPINNED"
(
  cd "$T/unsure" && printf '#!/usr/bin/env bash\necho maybe\n' >scripts/ws-pin.sh && git add -A &&
    git -c user.name=t -c user.email=t@example.invalid commit -q -m unsure
) >/dev/null 2>&1
check "a base whose script answers neither way is not approved" is "$(approved unsure HEAD)" "1|"
# This checkout, as it is. Pinned: pinned. Not pinned and not approved: the gate is skipped.
# Approved and not yet pinned (the interval before the first pin): unpinned only for the
# change that approved it, so the base is given as not approved; with no base it is an error.
here_production="$(bash "$ROOT/scripts/ws-pin.sh" --production)"
here_pinned="$(grep -q '^"github:ArrushC/workstation" = ' "$ROOT/config.toml" && echo pinned || echo unpinned)"
here_base=()
if [ "$here_production" = true ] && [ "$here_pinned" = unpinned ]; then
  here_base=(--base-production false)
  check "this checkout: approved, unpinned and no base is an error" is \
    "$(
      OUT="$(bash "$ROOT/scripts/ws-pinned.sh" "$ROOT" 2>"$T/err")"
      echo "$?|$OUT"
    )" "1|"
fi
check "this checkout: $here_production production, $here_pinned" is \
  "$(
    OUT="$(bash "$ROOT/scripts/ws-pinned.sh" "${here_base[@]}" "$ROOT" 2>"$T/err")"
    echo "$?|$OUT"
  )" \
  "0|$here_pinned"
RC=0
OUT=""

if [ "$fail" -eq 0 ]; then
  echo "all $pass ws-pin checks passed"
else
  echo "$fail of $((pass + fail)) ws-pin checks failed"
  exit 1
fi
