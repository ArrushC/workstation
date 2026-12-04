#!/usr/bin/env bash
# mise-install.sh — install every tool this host's config set (miserc.toml) declares.
# It first checks there is room for them (check_disk below). With room it never
# prunes; short of room it removes superseded versions of ordinary tools first
# (free_superseded), never the runtimes: the published Python/LSP environments
# still run on the old ones until the post-tools hook moves them, so their cleanup
# is `mise run tool-env --clean`.
set -euo pipefail
repo="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../.." && pwd)"
export MISE_YES=1

# Room for the tools before installing any: a disk that fills mid-install leaves
# tools half-extracted that mise still counts as installed (a go without its std
# sources). The budget is what a fresh install writes on Linux, as
# measured by .github/workflows/disk-budget.yml into disk-budget.toml; less the
# installed versions the config still asks for, plus 1 GB of headroom. A
# superseded version doesn't count: an update installs its replacement beside it,
# and counting it let a pin bump of the large tools (zig, pwndbg) pass with 1.8 GB
# free and fill the disk. Without jq or a readable `mise ls`, everything under
# `installs` counts, as before. Nothing to install needs no room: the budget
# also counts the caches, which `installs` doesn't, so a host with every tool
# already installed would otherwise still need about 2 GB free for an update that
# writes nothing. When every missing tool has an earlier install on this host (a pin
# bump, or a mise that renamed its install directory), the need is twice what those
# held (the download beside the unpacked copy) plus the 1 GB, if that is less: the
# budget figure asks a host short of four small tools for several GB.
# WORKSTATION_SKIP_DISK_CHECK=1 goes ahead anyway; a missing budget or an unreadable
# df skips the check.
gb() { awk -v mb="$1" 'BEGIN { printf "%.1f GB", mb / 1024 }'; }
# KB held by the installed versions the config asks for (mise's `active`); fails
# when that can't be told.
current_kb() {
  local paths path kb total=0
  command -v jq >/dev/null 2>&1 || return 1
  paths="$(mise ls --installed --json 2>/dev/null |
    jq -r '.[][] | select(.installed and .active) | .install_path' 2>/dev/null)" || return 1
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    kb="$(du -sk "$path/" 2>/dev/null | cut -f1)" || true
    total=$((total + ${kb:-0}))
  done <<<"$paths"
  printf '%s\n' "$total"
}
# KB the missing tools held in their largest earlier install; fails when nothing is
# listed as missing or one of them has no earlier install to measure.
missing_kb() {
  local paths path dir v kb biggest total=0 n=0
  command -v jq >/dev/null 2>&1 || return 1
  paths="$(mise ls --missing --json 2>/dev/null | jq -r '.[][] | .install_path // empty' 2>/dev/null)" || return 1
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    dir="$(dirname "$path")"
    biggest=0
    for v in "$dir"/*/; do
      v="${v%/}"
      [ -d "$v" ] && [ ! -L "$v" ] || continue
      kb="$(du -sk "$v/" 2>/dev/null | cut -f1)" || true
      [ "${kb:-0}" -gt "$biggest" ] && biggest="$kb"
    done
    [ "$biggest" -gt 0 ] || return 1
    total=$((total + biggest))
    n=$((n + 1))
  done <<<"$paths"
  [ "$n" -gt 0 ] || return 1
  printf '%s\n' "$total"
}
# Short of room: remove the superseded versions of every tool except the runtimes
# the published environments run on (and uv, which builds them). Fails when there
# is nothing it can remove.
free_superseded() {
  local tools=()
  command -v jq >/dev/null 2>&1 || return 1
  mapfile -t tools < <(mise ls --prunable --json 2>/dev/null |
    jq -r 'keys[] | select(. != "node" and . != "python" and . != "uv")' 2>/dev/null)
  [ "${#tools[@]}" -gt 0 ] || return 1
  printf '  ! short of disk space for the mise tools: removing the superseded versions of %s tool(s) first\n' \
    "${#tools[@]}" >&2
  printf '    (a shell already open may still point at a removed version: restart it)\n' >&2
  mise prune --yes "${tools[@]}" >&2 || return 1
}
# Sets need and have (MB); have is empty when df can't say.
measure_disk() {
  local used=0 kb probe known
  if [ -d "$data/installs" ]; then
    kb="$(current_kb)" || kb=""
    if [ -z "$kb" ]; then kb="$(du -sk "$data/installs" 2>/dev/null | cut -f1)" || true; fi
    used=$((${kb:-0} / 1024))
  fi
  need=$((budget > used ? budget - used + 1024 : 1024))
  if known="$(missing_kb)"; then
    known=$((known * 2 / 1024 + 1024))
    if [ "$known" -lt "$need" ]; then need="$known"; fi
  fi
  probe="$data"
  until [ -e "$probe" ]; do probe="$(dirname "$probe")"; done
  have="$(df -Pk "$probe" 2>/dev/null | awk 'NR == 2 { print int($4 / 1024) }')" || true
}
check_disk() {
  local data budget need have
  # Exit 1 when something would install (or mise fails), which keeps the check.
  if mise install --dry-run-code >/dev/null 2>&1; then return 0; fi
  data="${MISE_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mise}"
  budget="$(tr -d '\r' <"$repo/disk-budget.toml" 2>/dev/null | sed -n 's/^linux *= *\([0-9][0-9]*\) *$/\1/p' || true)"
  if [ -z "$budget" ]; then
    printf '  ! disk check skipped: no linux figure in %s\n' "$repo/disk-budget.toml" >&2
    return 0
  fi
  measure_disk
  if [ -z "$have" ] || [ "$have" -ge "$need" ]; then return 0; fi
  if [ "${WORKSTATION_SKIP_DISK_CHECK:-}" != 1 ] && free_superseded; then
    measure_disk
    if [ -z "$have" ] || [ "$have" -ge "$need" ]; then return 0; fi
  fi
  if [ "${WORKSTATION_SKIP_DISK_CHECK:-}" = 1 ]; then
    printf '  ! %s free for the mise tools, about %s needed; WORKSTATION_SKIP_DISK_CHECK=1, so going ahead\n' \
      "$(gb "$have")" "$(gb "$need")" >&2
    return 0
  fi
  {
    printf '  ✗ Not enough disk space for the mise tools: %s free on the filesystem holding %s, about %s needed.\n' \
      "$(gb "$have")" "$data" "$(gb "$need")"
    printf '    Nothing was installed. Free some space (the largest folders in %s are below), then re-run.\n' "$HOME"
    printf '    WORKSTATION_SKIP_DISK_CHECK=1 skips this check.\n'
    du -xh --max-depth=1 "$HOME" 2>/dev/null | sort -rh | sed -n '2,6p' | sed 's/^/      /' || true
    # Caches their tools rebuild on demand: safe to clear, and often all an update is short of.
    printf '    Caches that are safe to clear (they are rebuilt on demand):\n'
    printf '      mise cache clear\n'
    if command -v uv >/dev/null 2>&1; then printf '      uv cache clean\n'; fi
    if command -v go >/dev/null 2>&1; then printf '      go clean -cache\n'; fi
    printf '    After a successful update, this removes the old tool versions it leaves behind:\n'
    printf '      mise run tool-env --clean\n'
  } >&2
  exit 1
}
check_disk

mise install
mise reshim
printf '  ✓ mise tools installed\n'
