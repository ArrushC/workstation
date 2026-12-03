#!/usr/bin/env bash
# retire-ws-agent.sh: remove what the retired `ws-agent` (queued agent jobs) left on this
# Linux host. The repository no longer declares any of it, and removing a declaration
# doesn't remove what it deployed. Run once per host, by hand; nothing calls it.
#   retire-ws-agent.sh         list what would go, change nothing
#   retire-ws-agent.sh --yes   remove it
# It removes: the dev.mise.ws-agent-serve user unit (stopped and disabled first),
# ~/.local/bin/ws-agent, ~/.claude/skills/workstation-orchestration, the plugin's key in
# ~/.claude/settings.json, ~/.config/workstation/agents.toml, the agent-* state under
# ~/.local/state/workstation (jobs, their patches and logs), the panel's runtime directory,
# and pueue's `agents` group when it has no tasks.
# It leaves: pueue and pueued, bubblewrap, subversion, codex, every other ws state
# (baselines, backups, the workspace registry, projects.toml).
set -euo pipefail
apply=0
case "${1:-}" in
"") ;;
--yes) apply=1 ;;
*)
  echo "usage: retire-ws-agent.sh [--yes]" >&2
  exit 2
  ;;
esac
unit="dev.mise.ws-agent-serve.service"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
state="${XDG_STATE_HOME:-$HOME/.local/state}/workstation"
settings="$HOME/.claude/settings.json"
key="workstation-orchestration@skills-dir"
found=0
note() {
  found=$((found + 1))
  if [ "$apply" = 1 ]; then printf 'removed  %s\n' "$1"; else printf 'would remove  %s\n' "$1"; fi
}
# gone <path>: a file, link or directory of ours.
gone() {
  [ -e "$1" ] || [ -L "$1" ] || return 0
  if [ "$apply" = 1 ]; then rm -rf -- "$1"; fi
  note "$1"
}

unit_file="$config/systemd/user/$unit"
if [ -e "$unit_file" ] || [ -L "$unit_file" ]; then
  if [ "$apply" = 1 ] && command -v systemctl >/dev/null 2>&1; then
    systemctl --user disable --now "$unit" >/dev/null 2>&1 || true
  fi
  gone "$unit_file"
  gone "$config/systemd/user/default.target.wants/$unit"
  if [ "$apply" = 1 ] && command -v systemctl >/dev/null 2>&1; then
    systemctl --user daemon-reload >/dev/null 2>&1 || true
    systemctl --user reset-failed "$unit" >/dev/null 2>&1 || true
  fi
fi

gone "$HOME/.local/bin/ws-agent"
gone "$HOME/.claude/skills/workstation-orchestration"
gone "$config/workstation/agents.toml"
if [ -d "$state" ]; then
  for p in "$state"/agent-*; do
    gone "$p"
  done
fi
if [ -n "${XDG_RUNTIME_DIR:-}" ]; then
  gone "$XDG_RUNTIME_DIR/ws-agent"
fi

if [ -f "$settings" ] && command -v jq >/dev/null 2>&1 &&
  jq -e --arg k "$key" '(.enabledPlugins // {}) | has($k)' "$settings" >/dev/null 2>&1; then
  if [ "$apply" = 1 ]; then
    tmp="$(mktemp "$settings.XXXXXX")"
    if jq --arg k "$key" 'del(.enabledPlugins[$k])' "$settings" >"$tmp"; then
      chmod --reference="$settings" "$tmp" 2>/dev/null || true
      mv -f -- "$tmp" "$settings"
    else
      rm -f -- "$tmp"
      echo "retire-ws-agent: couldn't rewrite $settings; remove \"$key\" by hand" >&2
    fi
  fi
  note "\"$key\" in $settings"
fi

# pueue's group: only when it holds no task (a task there is someone's work to look at).
if command -v pueue >/dev/null 2>&1 && groups="$(pueue group --json 2>/dev/null)" &&
  printf '%s' "$groups" | jq -e 'has("agents")' >/dev/null 2>&1; then
  tasks="$(pueue status --json --group agents 2>/dev/null | jq '.tasks | length' 2>/dev/null || echo unknown)"
  if [ "$tasks" = 0 ]; then
    if [ "$apply" = 1 ]; then pueue group remove agents >/dev/null 2>&1 || true; fi
    note "pueue group agents"
  else
    echo "kept  pueue group agents ($tasks tasks: pueue status -g agents, then pueue group remove agents)"
  fi
fi

if [ "$found" = 0 ]; then
  echo "retire-ws-agent: nothing of ws-agent's is left on this host"
elif [ "$apply" = 0 ]; then
  echo "retire-ws-agent: nothing changed; run it again with --yes to remove these"
fi
exit 0
