#!/usr/bin/env bash
# test-retire-ws-agent.sh: scripts/retire-ws-agent.sh in a scratch HOME with stand-ins for
# systemctl and pueue. Never the real unit, state, settings or pueued.
#   Without --yes it lists and changes nothing; with --yes ws-agent's files go, the unit is
#   disabled before its file goes, the plugin's key leaves settings.json and nothing else
#   in it does, an empty `agents` group is removed and one with tasks is kept; pueued's
#   unit, other ws state and other skills stay; a second run finds nothing. Exit 0.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
script="$root/scripts/retire-ws-agent.sh"
if ! command -v jq >/dev/null 2>&1; then
  echo "test-retire-ws-agent: jq missing, skipped"
  exit 0
fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { printf '  ok    %s\n' "$1"; }
bad() {
  printf '  FAIL  %s\n' "$1" >&2
  fails=$((fails + 1))
}
check() { if "${@:2}"; then ok "$1"; else bad "$1"; fi; }
absent() { [ ! -e "$1" ] && [ ! -L "$1" ]; }

home="$tmp/home"
bin="$tmp/bin"
log="$tmp/calls"
unit="dev.mise.ws-agent-serve.service"
mkdir -p "$bin"
cat >"$bin/systemctl" <<'SH'
#!/usr/bin/env bash
# Records the call, and whether the unit file was still there when it was made.
if [ -e "$HOME/.config/systemd/user/dev.mise.ws-agent-serve.service" ]; then f=present; else f=absent; fi
echo "systemctl $* [unit file $f]" >>"$CALLS"
SH
cat >"$bin/pueue" <<'SH'
#!/usr/bin/env bash
echo "pueue $*" >>"$CALLS"
case "$1 $2" in
"group --json") if [ -e "$PUEUE_GONE" ]; then echo '{"default":{}}'; else echo '{"agents":{},"default":{}}'; fi ;;
"status --json") echo "{\"tasks\":${PUEUE_TASKS:-{\}}}" ;;
"group remove") : >"$PUEUE_GONE" ;;
esac
SH
chmod +x "$bin/systemctl" "$bin/pueue"

# seed: a host as ws-agent left it, beside things that aren't ws-agent's.
seed() {
  rm -rf "$home" "$tmp/gone"
  : >"$log"
  mkdir -p "$home/.config/systemd/user/default.target.wants" "$home/.config/workstation" \
    "$home/.local/bin" "$home/.local/state/workstation/agent-jobs/0a3bd4/result" \
    "$home/.local/state/workstation/agent-serve" "$home/.local/state/workstation/baseline" \
    "$home/.claude/skills/workstation-orchestration/hooks" "$home/.claude/skills/workstation-lsp" \
    "$home/.claude/skills/orchestration" "$home/run/ws-agent"
  : >"$home/.config/systemd/user/$unit"
  ln -s "../$unit" "$home/.config/systemd/user/default.target.wants/$unit"
  : >"$home/.config/systemd/user/dev.mise.pueued.service"
  : >"$home/.config/workstation/agents.toml"
  : >"$home/.config/workstation/projects.toml"
  : >"$home/.local/bin/ws-agent"
  : >"$home/.local/bin/hcs"
  : >"$home/.local/state/workstation/agent-events.jsonl"
  : >"$home/.local/state/workstation/agent-jobs/0a3bd4/result/patch.diff"
  : >"$home/.local/state/workstation/baseline/baseline.json"
  printf '%s\n' '{"model":"x","enabledPlugins":{"workstation-lsp@skills-dir":true,"workstation-orchestration@skills-dir":true}}' \
    >"$home/.claude/settings.json"
}
run() {
  env -u XDG_CONFIG_HOME -u XDG_STATE_HOME HOME="$home" XDG_RUNTIME_DIR="$home/run" CALLS="$log" \
    PUEUE_GONE="$tmp/gone" PUEUE_TASKS="${PUEUE_TASKS:-}" PATH="$bin:$PATH" bash "$script" "$@" >"$tmp/out" 2>&1
}
listing() { (cd "$home" && find . | sort); }

seed
listing >"$tmp/before"
cp "$home/.claude/settings.json" "$tmp/settings.before"
check "no argument: exit 0" run
listing >"$tmp/after"
check "no argument: no file added or removed" cmp -s "$tmp/before" "$tmp/after"
check "no argument: settings.json untouched" cmp -s "$tmp/settings.before" "$home/.claude/settings.json"
check "no argument: nothing asked of systemctl" sh -c "! grep -q '^systemctl' '$log'"
check "no argument: the group isn't removed" sh -c "! grep -q 'group remove' '$log'"
check "no argument: it lists the unit" grep -q "would remove  .*$unit" "$tmp/out"
check "no argument: it lists the state" grep -q "would remove  .*agent-jobs" "$tmp/out"
check "no argument: it says how to remove" grep -q -- "--yes" "$tmp/out"

check "an unknown argument: exit 2" sh -c "! HOME='$home' bash '$script' --all >/dev/null 2>&1"

check "--yes: exit 0" run --yes
check "--yes: the unit file is gone" absent "$home/.config/systemd/user/$unit"
check "--yes: its enable link is gone" absent "$home/.config/systemd/user/default.target.wants/$unit"
check "--yes: the unit was disabled while its file was there" \
  grep -q "^systemctl --user disable --now $unit \[unit file present\]" "$log"
check "--yes: daemon-reload after the file went" grep -q "daemon-reload \[unit file absent\]" "$log"
check "--yes: the launcher is gone" absent "$home/.local/bin/ws-agent"
check "--yes: the plugin is gone" absent "$home/.claude/skills/workstation-orchestration"
check "--yes: the registry is gone" absent "$home/.config/workstation/agents.toml"
check "--yes: no agent-* state is left" sh -c "! ls '$home/.local/state/workstation' | grep -q '^agent-'"
check "--yes: the panel's runtime directory is gone" absent "$home/run/ws-agent"
printf '%s\n' '{"model":"x","enabledPlugins":{"workstation-lsp@skills-dir":true}}' | jq -S . >"$tmp/want"
jq -S . "$home/.claude/settings.json" >"$tmp/got"
check "--yes: the plugin's key is gone, the rest of settings.json isn't" cmp -s "$tmp/want" "$tmp/got"
check "--yes: the empty agents group is removed" grep -q "^pueue group remove agents" "$log"
check "--yes: pueued's unit stays" test -e "$home/.config/systemd/user/dev.mise.pueued.service"
check "--yes: nothing is asked of pueued's unit" sh -c "! grep -q 'pueued' '$log'"
check "--yes: other ws state stays" test -e "$home/.local/state/workstation/baseline/baseline.json"
check "--yes: projects.toml stays" test -e "$home/.config/workstation/projects.toml"
check "--yes: other skills stay" test -d "$home/.claude/skills/workstation-lsp" -a -d "$home/.claude/skills/orchestration"
check "--yes: other launchers stay" test -e "$home/.local/bin/hcs"

: >"$log"
check "a second run: exit 0" run --yes
check "a second run: nothing left to remove" grep -q "nothing of ws-agent's is left" "$tmp/out"
check "a second run: nothing asked of systemctl" sh -c "! grep -q '^systemctl' '$log'"

seed
PUEUE_TASKS='{"3":{}}'
check "a group with tasks: exit 0" run --yes
PUEUE_TASKS=""
check "a group with tasks: kept" sh -c "! grep -q 'group remove' '$log'"
check "a group with tasks: it says so" grep -q "^kept  pueue group agents (1 tasks" "$tmp/out"

if [ "$fails" -gt 0 ]; then
  echo "test-retire-ws-agent: $fails failed" >&2
  exit 1
fi
echo "test-retire-ws-agent: all passed"
