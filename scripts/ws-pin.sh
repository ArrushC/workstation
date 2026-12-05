#!/usr/bin/env bash
# ws-pin.sh — move config.toml's pin of the ws program to the highest published release.
#
# The release workflow (.github/workflows/ws-release.yml) runs this on a fresh checkout of
# main after publishing, and once a day. It always compares "highest published release" with
# "the pin in this tree", so a run that finishes late or twice changes nothing, and the pin
# never moves backwards. Drafts (a release a failed run left behind) and pre-releases are
# not published and are ignored.
#
# When the pin moves it writes the tool line, locks both platforms and regenerates the tool
# list in dotfiles/claude/CLAUDE.md. The lock must come back with a checksum and GitHub
# attestation provenance for each platform, or nothing is kept: every file is put back.
#
#   scripts/ws-pin.sh            # needs GH_TOKEN (gh), mise, jq
#   scripts/ws-pin.sh --dry-run  # report only
#
# Prints production=true|false, changed=true|false and version=<v> (also to $GITHUB_OUTPUT
# when set). `--production` prints only true or false.
set -euo pipefail

# Releases below this are phase 0's placeholders (ws-spike): never proposed, never pinned.
FLOOR="0.1.0"
# 1 since the owner approved the first production pin (phase 1, stage 7.2, 2026-12-05). At 0
# the workflow keeps the pin PR a draft titled "[not for merge]" and ws-compat.yml's
# production-pin check fails on it. Changing it is a reviewed change of its own.
PRODUCTION=1

TOOL="github:ArrushC/workstation"
REPO="ArrushC/workstation"
PLATFORMS="linux:linux-x64 windows:windows-x64"
ROOT="${WS_PIN_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
GEN_TOOL_MEMORY="${WS_PIN_GEN_TOOL_MEMORY:-$ROOT/scripts/gen-tool-memory.sh}"
FILES="config.toml mise.lock dotfiles/claude/CLAUDE.md"

dry=0
case "${1:-}" in
"" | --production) ;;
--dry-run) dry=1 ;;
*)
  echo "usage: ws-pin.sh [--dry-run | --production]" >&2
  exit 2
  ;;
esac

emit() {
  printf '%s\n' "$1"
  [ -z "${GITHUB_OUTPUT:-}" ] || printf '%s\n' "$1" >>"$GITHUB_OUTPUT"
}

die() {
  echo "ws-pin: $*" >&2
  exit 1
}

# The highest published version, or nothing when there is none.
latest_release() {
  gh release list --repo "$REPO" --limit 200 --json tagName,isDraft,isPrerelease |
    jq -r '.[] | select((.isDraft | not) and (.isPrerelease | not)) | .tagName' |
    sed -n 's/^ws-v//p' | { grep -E '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || true; } |
    sort -V | tail -1
}

current_pin() {
  sed -n "s|^\"$TOOL\" = {.*[{ ]version = \"\\([^\"]*\\)\".*|\\1|p" "$ROOT/config.toml" | head -1
}

# The one line that declares the tool. {{version}} is mise's template, not ours.
tool_line() {
  printf '"%s" = { version = "%s", version_prefix = "ws-v", platforms = { linux-x64 = { asset_pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "ws-{{version}}-x86_64-pc-windows-msvc.zip" } } }\n' "$TOOL" "$1"
}

# Replace the tool's line, or add it straight after the [tools] header.
write_pin() {
  local line tmp
  line="$(tool_line "$1")"
  tmp="$(mktemp)"
  LINE="$line" KEY="\"$TOOL\" = " awk '
    index($0, ENVIRON["KEY"]) == 1 { if (!done) print ENVIRON["LINE"]; done = 1; next }
    { print }
    $0 == "[tools]" && !done && !present { print ENVIRON["LINE"]; done = 1 }
  ' present="$(grep -cF "\"$TOOL\" = " "$ROOT/config.toml" || true)" "$ROOT/config.toml" >"$tmp"
  [ "$(grep -cF "\"$TOOL\" = " "$tmp")" = 1 ] || {
    rm -f "$tmp"
    die "could not place the pin in config.toml (no [tools] header?)"
  }
  cat "$tmp" >"$ROOT/config.toml"
  rm -f "$tmp"
}

# mise.lock without the tool's own entries (and without blank lines): what a lock of this one
# tool must leave exactly as it was.
lock_without_tool() {
  awk -v tool="\"$TOOL\"" '
    /^\[/ { skip = index($0, tool) > 0 }
    !skip && NF { print }
  ' "$1"
}

# One platform's lock section for the tool, as text.
lock_section() {
  awk -v want="[tools.\"$TOOL\".\"platforms.$1\"]" '
    $0 == want { on = 1; next }
    on && /^\[/ { exit }
    on { print }
  ' "$ROOT/mise.lock"
}

if [ "${1:-}" = --production ]; then
  [ "$PRODUCTION" = 1 ] && echo true || echo false
  exit 0
fi

latest="$(latest_release)" || die "could not list releases (is GH_TOKEN set?)"
current="$(current_pin)"
emit "production=$([ "$PRODUCTION" = 1 ] && echo true || echo false)"
# A placeholder is not a release as far as the pin is concerned.
if [ -n "$latest" ] && [ "$(printf '%s\n%s\n' "$FLOOR" "$latest" | sort -V | head -1)" != "$FLOOR" ]; then
  echo "ws-pin: the highest release $latest is below the floor $FLOOR (a placeholder): not proposed" >&2
  latest=""
fi
if [ -z "$latest" ]; then
  echo "ws-pin: no published ws-v* release" >&2
  emit "changed=false"
  emit "version=$current"
  exit 0
fi
if [ -n "$current" ] && [ "$(printf '%s\n%s\n' "$current" "$latest" | sort -V | tail -1)" = "$current" ]; then
  echo "ws-pin: pin $current is not below the highest release $latest" >&2
  emit "changed=false"
  emit "version=$current"
  exit 0
fi

echo "ws-pin: ${current:-no pin} -> $latest" >&2
if [ "$dry" -eq 1 ]; then
  emit "changed=true"
  emit "version=$latest"
  exit 0
fi

# Keep the files so a failure leaves the tree as it was found.
keep="$(mktemp -d)"
linkdir="$(mktemp -d)"
done_ok=0
restore() {
  local f
  if [ "$done_ok" -eq 0 ]; then
    for f in $FILES; do
      [ ! -f "$keep/$f" ] || cat "$keep/$f" >"$ROOT/$f"
    done
  fi
  rm -rf "$keep" "$linkdir"
}
trap restore EXIT
for f in $FILES; do
  mkdir -p "$keep/$(dirname "$f")"
  [ ! -f "$ROOT/$f" ] || cp "$ROOT/$f" "$keep/$f"
done

write_pin "$latest"

# mise reads this checkout as its global config through a throwaway XDG_CONFIG_HOME link,
# from outside the checkout: the form docs/claude/verification.md records for `mise lock`.
ln -s "$ROOT" "$linkdir/mise"
for pair in $PLATFORMS; do
  (cd /tmp && env -u MISE_CONFIG_DIR XDG_CONFIG_HOME="$linkdir" MISE_ENV="${pair%%:*}" MISE_LOCKED=0 \
    mise lock --global --platform "${pair##*:}" "$TOOL") ||
    die "mise lock failed for ${pair##*:}"
done

# mise has rewritten other entries' sidecar paths on a lock before (bump-versions.sh's
# normalize_lock_sidecars). Nothing but this tool's entries may differ.
diff <(lock_without_tool "$keep/mise.lock") <(lock_without_tool "$ROOT/mise.lock") >/dev/null ||
  die "mise lock changed entries of other tools in mise.lock; refusing to keep it"
[ ! -e "$ROOT/.mise" ] || die "mise lock wrote under .mise/ in the checkout; refusing to keep it"

for pair in $PLATFORMS; do
  section="$(lock_section "${pair##*:}")"
  grep -qF "/ws-v$latest/" <<<"$section" ||
    die "$TOOL: mise.lock's ${pair##*:} entry does not point at release ws-v$latest"
  grep -q '^checksum = "sha256:' <<<"$section" ||
    die "$TOOL: mise.lock has no sha256 checksum for ${pair##*:}"
  grep -qx 'provenance = "github-attestations"' <<<"$section" ||
    die "$TOOL: mise.lock records no GitHub attestation for ${pair##*:} (the release must be attested)"
done
"$GEN_TOOL_MEMORY" >/dev/null || die "gen-tool-memory.sh failed"

done_ok=1
emit "changed=true"
emit "version=$latest"
