#!/usr/bin/env bash
# bump-versions.sh — propose version-pin bumps across the two layers that
# remain after the tool AND host-pin move to mise:
#
#   (1) mise tool pins in config.toml / config.linux.toml,
#       via `mise outdated --bump --json` + set_pin + `mise lock`.
#   (2) the one host pin config.toml [vars] bumps (vcpkg_version), via
#       scripts/lib/latest-tag.sh (the lookup tasks/check-updates reports) + set_pin.
#       zjstatus_zellij_floor is a coupling floor, never bumped.
#   (3) vendored files: WezTerm's terminfo entry (follows upstream main) and
#       gob's Claude Code skill (follows the gob pin).
#
# Coupled tool pins (go+gopls, the locked LSP bundle, gob's skill) are bumped by
# dedicated code that keeps every paired edit in step. Only the pins in the EXCLUDE list below
# are reported and never edited: those need a coupling floor read from release
# notes, a download check, or a wheel-coverage check the bumper can't do.
#
# Used by .github/workflows/version-bumps.yml (weekly) and runnable locally.
# --dry-run prints what would change without writing config*.toml,
# mise.lock/mise.*.lock, or the generated files — it only produces the
# summary.
# Writes a Markdown summary to $BUMP_SUMMARY_FILE (default /tmp/bump-summary.md)
# for the PR body. Exits 0 normally (report tool; the caller decides if a
# bump changed anything) but exits 1 when `mise outdated` itself fails
# (network, broken mise, malformed config — the mise tool-pin layer is
# skipped in that case, though the config.toml [vars] layer still runs and
# is reported) or a
# post-bump `mise lock` or TOOLS-block regeneration fails, so the weekly workflow fails
# visibly instead of silently reporting "nothing to bump". A lock failure
# that names one bumped tool is NOT fatal: that pin is reverted and reported
# under "Refused by mise lock", and the lock retried (see lock_platform).
# Individual pin-rewrite failures are reported under "Failed to edit
# (manual)" without forcing a nonzero exit on their own.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit

SUMMARY="${BUMP_SUMMARY_FILE:-/tmp/bump-summary.md}"
DRY=false
[ "${1:-}" = "--dry-run" ] && DRY=true

bumped=""        # mise tool pins bumped this run (config*.toml)
manual=""        # pins in the EXCLUDE list — reported, never auto-edited
skipped=""       # a pin check-updates found but couldn't map safely
vars_bumped=""   # config.toml [vars] pins bumped this run
failed=""        # pin rewrites / mise lock calls that failed this run
outdated_fail="" # captured stderr when `mise outdated` itself fails (non-empty => mise half skipped)
exit_code=0

# -----------------------------------------------------------------------------
# Layer 1: mise tool pins (config.toml / config.linux.toml)
# -----------------------------------------------------------------------------
#
# Pins that need more than a one-line edit are bumped by dedicated code
# below, not skipped (user decision 2026-09-23: "always bump those packages").
#  - go + go:golang.org/x/tools/gopls are a COUPLED PAIR: gopls declares a
#    hard toolchain floor in its own go.mod (0.23.0 needs go 1.26.0), and
#    mise's go: backend builds it with the PINNED go. go bumps freely. gopls
#    bumps only when its floor is at or below the go pin this run leaves.
#    Otherwise it is reported as manual.
#  - environments/lsp/package.json pins the language servers and TypeScript.
#    Update within each current major and regenerate package-lock.json. Node
#    stays independently pinned; a server update never reinstalls the runtime.
#    TypeScript stays on 5.x: 7.x drops lib/tsserver.js (typescript-language-server
#    needs it), and 7's own `tsc --lsp` server never pushes diagnostics
#    (microsoft/typescript-go#4297 was closed unmerged), so Claude Code and
#    helix 25.07 would show none. Tried 2026-11-28; Neovim 0.12 alone would cope.
#  - github:juanibiapina/gob bumps freely; its Claude Code skill
#    (dotfiles/claude/skills/gob, vendored at the pin's tag) is re-vendored at
#    the new tag in layer 3, after mise lock has had its say on the pin.
# Still EXCLUDED (reported, never auto-edited):
#  - github:dj95/zjstatus is ABI-coupled to zellij: every zjstatus release
#    states its zellij floor, recorded as vars.zjstatus_zellij_floor in
#    config.toml and asserted against tools.zellij by check-invariants.sh. A
#    blind bump would raise the floor silently; bump the pin AND the floor
#    together, by hand, from the release notes.
#  - http:ncdu — its linux-x86_64 binary is published at dev.yorhel.nl for
#    only SOME releases (2.9.1 has one; 2.9.2 returns 404), so a bump must
#    be verified by hand against the download URL before landing or it
#    404s the install.
#  - python needs a wheel-coverage check before bumping — the
#    dependency-locked pypi: tools (basedpyright, glances, asciinema,
#    harlequin) and python-env's libraries (built on it on both OSes) can lag
#    a brand-new CPython release (duckdb/pydantic-core wheels in particular).
#    3.15 (tried 2026-11-28): python-env builds with duckdb 2.x, but harlequin
#    needs tree-sitter<0.27, which has no 3.15 wheel, and mise installs pypi:
#    tools with --no-build, so its install fails (tconbeer/harlequin#1119).
#  - github:ArrushC/workstation is this repository's own ws program. Its pin moves
#    only through the pin PR that ws-release.yml opens (scripts/ws-pin.sh): to a
#    release that is immutable and attested, locked for both platforms, and only
#    after the pinned binary's `check-repo` has accepted the tree. The weekly
#    bumper would move it without that gate.
EXCLUDE="github:dj95/zjstatus http:ncdu python github:ArrushC/workstation"
# Why a held pin is held, for the PR body; anything else gets the generic line.
declare -A HOLD_REASON=(
  ["github:ArrushC/workstation"]="held: this repository's own ws program moves only through its own pin PR (ws-release.yml), behind the compatibility gate"
  ["python"]="held: check that every pypi: tool and python-env library has a wheel for it first (3.15: harlequin has none for its tree-sitter<0.27; tconbeer/harlequin#1119)"
)
# Coupled pins bumped by dedicated code instead of EXCLUDE. check_pins
# requires every dual-edit/coupled pin to be in EXCLUDE or this list.
# shellcheck disable=SC2034  # read by check-invariants.sh, not here
COUPLED_AUTO="go go:golang.org/x/tools/gopls github:juanibiapina/gob"
# Tools that publish no provenance but whose releases carry a file mise mistakes for SLSA
# provenance: jcode's release-provenance.json is its own record of the build, not in-toto.
# mise's lock-time check then fails on every new version, so each weekly bump would be
# refused. lock_platform locks such a tool alone first with the SLSA check off (GitHub
# attestations stay on), which gives it what every release without provenance gets (nnd,
# gob): a pinned checksum. The full lock then keeps that entry. This is not the ouch case
# below: there is no real provenance here to downgrade. A tool that starts publishing real
# provenance leaves the list. check_pins requires each name to be pinned.
NO_SLSA="github:1jehuang/jcode"

# Run a mise subcommand against this checkout as mise's GLOBAL config dir,
# from OUTSIDE the checkout, via a throwaway XDG_CONFIG_HOME symlink dir.
# Verified on-host: this is the only invocation form that
# reliably merges the MISE_ENV-selected config files under `--global`
# — running with MISE_CONFIG_DIR pointing straight at the checkout (the old
# form here), or from inside the checkout with neither override set, both
# leave which config root gets read/written ambiguous. One throwaway
# symlink dir is created for the whole script run and cleaned up on exit.
MISE_GLOBAL_LINKDIR="$(mktemp -d)"
ln -s "$ROOT" "$MISE_GLOBAL_LINKDIR/mise"
trap 'rm -rf "$MISE_GLOBAL_LINKDIR"' EXIT

mise_global() {
  local mise_env="$1"
  shift
  (cd /tmp && env -u MISE_CONFIG_DIR XDG_CONFIG_HOME="$MISE_GLOBAL_LINKDIR" MISE_ENV="$mise_env" "$@")
}

# mise 2026.9.9 quirk, verified on-host: `mise lock`, including via
# --global in every invocation form tried (MISE_CONFIG_DIR, an
# XDG_CONFIG_HOME symlink, or no override at all), always (re)serializes the
# pypi:/npm: dependency-locked sidecar refs under the stale `.mise/locks/**`
# layout and writes fresh sidecar content there — never the tracked
# `locks/**` layout. mise's `install` command CAN write `locks/**` instead,
# but only when its config root is literally $HOME/.config/mise — the
# on-host layout; MISE_CONFIG_DIR, the XDG_CONFIG_HOME-symlink form this
# script uses, and any other directory all get `.mise/locks/**` instead, so
# this isn't something this script (or an arbitrarily-named CI checkout,
# without touching the workflow — see lint.yml's MISE_LOCKFILE=false) can
# arrange. So compensate mechanically instead of chasing that: fold any
# freshly written `.mise/locks/**` content into `locks/**` and repoint the
# lock files' path refs. Pure filesystem ops, no extra mise invocation, no
# dependence on checkout naming. See CLAUDE.md and
# check-invariants.sh's check_mise_config_files.
normalize_lock_sidecars() {
  if [ -d "$ROOT/.mise/locks" ]; then
    mkdir -p "$ROOT/locks" &&
      cp -a "$ROOT/.mise/locks/." "$ROOT/locks/" &&
      rm -rf "${ROOT:?}/.mise" &&
      sed -i 's#path = "\.mise/locks/#path = "locks/#g' \
        "$ROOT/mise.lock" "$ROOT/mise.linux.lock" || {
      echo "ERROR: normalize_lock_sidecars failed" >&2
      return 1
    }
  fi
  # A bump writes the new version's sidecar and leaves the old one behind.
  local d
  while IFS= read -r d; do
    [ -n "$d" ] && rm -rf "${ROOT:?}/$d"
  done < <(bash "$ROOT/scripts/lib/lock-sidecar-orphans.sh" "$ROOT")
  find "$ROOT/locks" -mindepth 1 -type d -empty -delete 2>/dev/null || true
}

# Rewrite one pin's version string in place and leave the rest of the file
# byte-for-byte alone. Don't use `mise config set` here: in mise 2026.9.9 it
# re-serializes the key it edits and drops the comments around it — the
# comment lines above a plain `name = "ver"` entry and its trailing `# ...`.
# The 2026-09-23 run lost uv's 6-line note about its version floor, the aqua
# registry section header, and two inline notes that way. set_pin matches
# `name = "cur"` or `name = { ... version = "cur" ... }` at the start of a
# line (name optionally quoted, matched literally). Anything other than
# exactly one match fails without writing, so the caller reports the pin as
# manual instead of guessing.
set_pin() {
  local file="$1" name="$2" cur="$3" new="$4" n
  n="$(PIN_NAME="$name" PIN_CUR="$cur" PIN_NEW="$new" perl -e '
    my ($f) = @ARGV;
    open(my $in, "<", $f) or die "$f: $!";
    my @lines = <$in>;
    close $in;
    my $n = 0;
    for (@lines) {
      $n++ if s/^("?\Q$ENV{PIN_NAME}\E"?\s*=\s*(?:\{[^#]*?\bversion\s*=\s*)?)"\Q$ENV{PIN_CUR}\E"/$1"$ENV{PIN_NEW}"/;
    }
    if ($n == 1) {
      open(my $out, ">", $f) or die "$f: $!";
      print $out @lines;
      close $out;
    }
    print $n;
  ' "$file")" || return 1
  [ "$n" = 1 ]
}

# version_gt A B — true when A is strictly newer than B (sort -V). mise
# outdated --bump can offer an OLDER version: it offered DevToys 1.0.13.0
# for the pinned 2.0.9.0, because upstream flags every release prerelease.
version_gt() {
  [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" = "$1" ]
}

# gopls_floor VERSION — the go toolchain floor gopls VERSION declares in its
# own go.mod (empty when offline or the tag is missing).
gopls_floor() {
  curl -fsSL --max-time 15 \
    "https://raw.githubusercontent.com/golang/tools/gopls/v$1/gopls/go.mod" 2>/dev/null |
    awk '/^go /{print $2; exit}'
}

# npm_latest_in_major PKG MAJOR — newest stable PKG release with that major,
# from the npm registry's abbreviated metadata (no npm needed on the runner).
npm_latest_in_major() {
  curl -fsSL --max-time 60 -H 'Accept: application/vnd.npm.install-v1+json' \
    "https://registry.npmjs.org/$1" 2>/dev/null |
    jq -r '.versions | keys[]' | grep -E "^$2\.[0-9]+\.[0-9]+$" | sort -V | tail -n1
}

# npm_latest PKG — the registry's `latest` dist-tag for PKG.
npm_latest() {
  curl -fsSL --max-time 30 "https://registry.npmjs.org/$1/latest" 2>/dev/null | jq -r '.version // empty'
}

# Per-tool record of every pin this run bumped, so lock_platform can put one
# back. Keys are mise tool names (may contain `:`/`/`), always quoted.
declare -A bump_file bump_cur bump_new had relock
refused="" # bumps reverted because `mise lock` refused the new version

# `mise lock` one platform. `mise lock` is all-or-nothing: if it refuses ONE
# tool's new version it writes nothing and exits 1, which used to fail the
# whole weekly run and open no PR. It names the refused tool ("failed to
# resolve <tool>@<ver> for <platform>; refusing to replace locked version(s)
# ..."), so revert just that pin, record mise's reason, and retry until the
# lock succeeds. Two real causes so far:
#  - 2026-09-21, difftastic@0.71.0: upstream renamed its assets and the aqua
#    registry had not caught up.
#  - 2026-09-23, ouch@0.8.3: releases moved from GitHub attestations to
#    cosign bundles. mise treats that as a provenance downgrade and refuses
#    by design; it has no flag to override this, and there should not be one.
#    Verify such a release by hand (e.g. `cosign verify-blob`) before
#    bumping it.
# Returns 1 only when the failure doesn't name a tool this run bumped (a
# genuine lock error), leaving the old hard-fail behaviour for those.
# MISE_LOCKED=0: a pypi: tool's dependency lock runs uv through its shim, and in
# locked mode (config.toml) that shim refuses a just-bumped uv the lock doesn't list
# yet ("No version is set for shim: uv"; both platforms failed on 2026-10-05).
# What a failed download looks like in mise's stderr, as opposed to a refusal: a 5xx, a
# request mise itself marks transient, or a body cut short. On 2026-11-28 codex's release
# list (100 releases of 194 assets each) came back truncated ("error decoding response
# body") and a good 0.172.0 was reported as refused without one retry.
TRANSIENT='HTTP status server error|\(transient\)|error decoding response body'
lock_platform() {
  local mise_env="$1" platform="$2" err tool reason tries=0 waits=0 server_error
  err="$(mktemp)"
  for tool in $NO_SLSA; do
    [ -n "${bump_cur["$tool"]+x}" ] || [ -n "${relock["$tool"]+x}" ] || continue
    # A tool that doesn't install on this platform makes mise say so; the full lock decides.
    mise_global "$mise_env" env MISE_LOCKED=0 MISE_GITHUB_SLSA=false \
      mise lock --global --platform "$platform" "$tool" || true
  done
  while :; do
    if mise_global "$mise_env" env MISE_LOCKED=0 mise lock --global --platform "$platform" 2>"$err"; then
      rm -f "$err"
      return 0
    fi
    cat "$err" >&2
    sed -i 's/\x1b\[[0-9;]*m//g' "$err"
    # A server error isn't a refusal: on 2026-11-16 GitHub's release list for
    # openai/codex returned 504 through mise's own three quick retries, and a
    # good codex bump was dropped for the week. Wait and lock again, twice,
    # before treating the failure as the tool's.
    if [ "$waits" -lt 2 ] && grep -Eq "$TRANSIENT" "$err"; then
      waits=$((waits + 1))
      printf '  ! mise lock hit a server error on %s — waiting %ss, then retrying (%s of 2)\n' \
        "$platform" "${BUMP_LOCK_RETRY_WAIT:-60}" "$waits" >&2
      sleep "${BUMP_LOCK_RETRY_WAIT:-60}"
      continue
    fi
    server_error=""
    grep -Eq "$TRANSIENT" "$err" && server_error=1
    tool="$(sed -n 's/.*failed to resolve \([^ ]*\)@[^ ]* for .*/\1/p' "$err" | head -n1)"
    if [ -z "$tool" ] || [ -z "${bump_cur["$tool"]+x}" ] || [ "$tries" -ge 20 ]; then
      rm -f "$err"
      return 1
    fi
    # Non-verbose mise gives only the refusal line. The cause (for example a
    # provenance downgrade, or an asset it cannot find) appears only with -v,
    # so point the reader there.
    reason="$(sed -n 's/.*failed to resolve [^ ]* for [^;]*; \(.*\)/\1/p' "$err" | head -n1)"
    reason="${reason:-could not resolve it} on $platform; \`mise -v lock\` shows why"
    [ -n "$server_error" ] &&
      reason="a server error while resolving it on $platform, after two waits (the release may be fine: lock it by hand)"
    waits=0
    if ! set_pin "${bump_file["$tool"]}" "$tool" "${bump_new["$tool"]}" "${bump_cur["$tool"]}"; then
      rm -f "$err"
      return 1
    fi
    printf '  ! mise lock refused %s@%s on %s — reverted to %s, retrying\n' \
      "$tool" "${bump_new["$tool"]}" "$platform" "${bump_cur["$tool"]}" >&2
    bumped="${bumped/"- \`$tool\` (${bump_file["$tool"]}): ${bump_cur["$tool"]} → ${bump_new["$tool"]}\n"/}"
    refused="${refused}- \`$tool\`: ${bump_cur["$tool"]} → ${bump_new["$tool"]} — ${reason}\n"
    unset 'bump_cur["$tool"]'
    tries=$((tries + 1))
  done
}

# lock_has <tool> <platform>: a lock file holds that platform's entry for the tool
# (`[tools.bat."platforms.linux-x64"]`, the name quoted when it isn't a bare key).
lock_has() {
  grep -qF -e "[tools.\"$1\".\"platforms.$2\"]" -e "[tools.$1.\"platforms.$2\"]" \
    mise.lock mise.linux.lock 2>/dev/null
}

# A release can ship without one platform's build: jcode v1.1.1 and v1.1.2 (2026-11-23)
# had only the Linux asset. mise locks what exists and says nothing, so the bump went
# through, the lock lost its windows-x64 entry, check-invariants.sh failed and the week's
# other bumps never reached a PR. note_locked records which platforms each bumped tool
# has before the lock; drop_incomplete_bumps, after it, reverts a pin whose lock lost
# one and reports it under "refused". Returns 0 when it reverted something: the caller
# locks again, which brings the old version's entries back (relock: a NO_SLSA tool is
# still locked alone then).
note_locked() {
  local tool plat
  for tool in "${!bump_cur[@]}"; do
    for plat in linux-x64 windows-x64; do
      if lock_has "$tool" "$plat"; then had["$tool $plat"]=1; fi
    done
  done
}

drop_incomplete_bumps() {
  local tool plat lost reverted=1
  for tool in "${!bump_cur[@]}"; do
    lost=""
    for plat in linux-x64 windows-x64; do
      [ -n "${had["$tool $plat"]+x}" ] || continue
      lock_has "$tool" "$plat" || lost="${lost:+$lost, }$plat"
    done
    [ -n "$lost" ] || continue
    if ! set_pin "${bump_file["$tool"]}" "$tool" "${bump_new["$tool"]}" "${bump_cur["$tool"]}"; then
      failed="${failed}- \`$tool\`: ${bump_new["$tool"]} has no $lost build and its pin could not be put back (manual)\n"
      continue
    fi
    printf '  ! %s@%s has no %s build: reverted to %s\n' \
      "$tool" "${bump_new["$tool"]}" "$lost" "${bump_cur["$tool"]}" >&2
    bumped="${bumped/"- \`$tool\` (${bump_file["$tool"]}): ${bump_cur["$tool"]} → ${bump_new["$tool"]}\n"/}"
    refused="${refused}- \`$tool\`: ${bump_cur["$tool"]} → ${bump_new["$tool"]}: the release has no $lost build (the pinned one does)\n"
    relock["$tool"]=1
    unset 'bump_cur["$tool"]'
    reverted=0
  done
  return "$reverted"
}

mise_err_file="$(mktemp)"
if ! outdated="$(mise_global linux mise outdated --bump --json 2>"$mise_err_file")"; then
  outdated_fail="$(cat "$mise_err_file")"
  printf 'bump-versions.sh: mise outdated failed:\n%s\n' "$outdated_fail" >&2
  exit_code=1
fi
rm -f "$mise_err_file"

if [ -z "$outdated_fail" ]; then
  while IFS=$'\t' read -r name cur new path; do
    [ -n "$name" ] || continue
    case " $EXCLUDE " in
    *" $name "*)
      manual="${manual}- \`$name\`: $cur → $new — ${HOLD_REASON["$name"]:-coupled/dual-edit pin (manual)}\n"
      continue
      ;;
    esac
    if ! version_gt "$new" "$cur"; then
      skipped="${skipped}- \`$name\`: mise offered $new, which is not newer than the pinned $cur — left alone\n"
      continue
    fi
    # `source.path` comes back through the symlinked config root (mise
    # doesn't canonicalize it), e.g. /tmp/xxx/mise/config.toml rather than
    # $ROOT/config.toml — basename it instead of stripping a $ROOT prefix.
    # The config files sit flat at the repo root, so this is exact.
    file="${path##*/}"
    # gopls waits until go's final pin is known (below the loop).
    if [ "$name" = "go:golang.org/x/tools/gopls" ]; then
      gopls_cur="$cur" gopls_new="$new" gopls_file="$file"
      continue
    fi
    if $DRY; then
      bumped="${bumped}- \`$name\` ($file): $cur → $new\n"
      continue
    fi
    if set_pin "$file" "$name" "$cur" "$new"; then
      bumped="${bumped}- \`$name\` ($file): $cur → $new\n"
      bump_file["$name"]="$file"
      bump_cur["$name"]="$cur"
      bump_new["$name"]="$new"
    else
      printf '  ! could not rewrite %s = "%s" in %s\n' "$name" "$cur" "$file" >&2
      failed="${failed}- \`$name\` ($file): could not rewrite its pin in place (manual)\n"
    fi
  done < <(printf '%s' "$outdated" | jq -r 'to_entries[] | select(.value.bump != null and .value.bump != .value.requested) | [.key, .value.requested, .value.bump, .value.source.path] | @tsv')

  # gopls: bump only when the floor its go.mod declares is at or below the
  # go pin this run leaves (go may have just moved).
  if [ -n "${gopls_new:-}" ]; then
    go_pin="${bump_new[go]:-$(grep -m1 -E '^go = "' config.toml | sed -E 's/^go = "([^"]*)".*/\1/')}"
    floor="$(gopls_floor "$gopls_new")"
    if [ -z "$floor" ]; then
      manual="${manual}- \`go:golang.org/x/tools/gopls\`: $gopls_cur → $gopls_new — could not read its go.mod floor (offline?) (manual)\n"
    elif ! version_gt "$floor" "$go_pin"; then
      if $DRY; then
        bumped="${bumped}- \`go:golang.org/x/tools/gopls\` ($gopls_file): $gopls_cur → $gopls_new (needs go >= $floor)\n"
      elif set_pin "$gopls_file" "go:golang.org/x/tools/gopls" "$gopls_cur" "$gopls_new"; then
        bumped="${bumped}- \`go:golang.org/x/tools/gopls\` ($gopls_file): $gopls_cur → $gopls_new (needs go >= $floor)\n"
        bump_file["go:golang.org/x/tools/gopls"]="$gopls_file"
        bump_cur["go:golang.org/x/tools/gopls"]="$gopls_cur"
        bump_new["go:golang.org/x/tools/gopls"]="$gopls_new"
      else
        failed="${failed}- \`go:golang.org/x/tools/gopls\` ($gopls_file): could not rewrite its pin in place (manual)\n"
      fi
    else
      manual="${manual}- \`go:golang.org/x/tools/gopls\`: $gopls_cur → $gopls_new — needs go >= $floor, pinned go is $go_pin (waits for a go bump)\n"
    fi
  fi

  # the locked LSP bundle: newest release within each package's
  # CURRENT major (typescript: the 5.x line, see the header). A new major is
  # reported, not taken.
  lsp_specs="$(jq -r '.dependencies | to_entries[] | "\(.key)@\(.value)"' environments/lsp/package.json)"
  lsp_bumped=false
  for spec in $(grep -oE '[a-z@/.-]+@[0-9]+\.[0-9]+\.[0-9]+' <<<"$lsp_specs"); do
    pkg="${spec%@*}" pcur="${spec##*@}" major="${pcur%%.*}"
    pnew="$(npm_latest_in_major "$pkg" "$major")"
    platest="$(npm_latest "$pkg")"
    if [ -n "$platest" ] && [ "${platest%%.*}" != "$major" ] && version_gt "$platest" "$pcur"; then
      if [ "$pkg" = typescript ]; then
        manual="${manual}- \`typescript\` (LSP bundle): held on ${major}.x — $platest has no lib/tsserver.js, which typescript-language-server needs, and its own server (\`tsc --lsp\`) only answers pull diagnostics, which Claude Code and helix don't request (anthropics/claude-code#101041)\n"
      else
        manual="${manual}- \`$pkg\` (LSP bundle): $pcur → $platest is a new major — take it by hand once its compatibility is checked\n"
      fi
    fi
    [ -n "$pnew" ] && version_gt "$pnew" "$pcur" || continue
    if $DRY; then
      bumped="${bumped}- \`$pkg\` (environments/lsp/package.json): $pcur → $pnew\n"
    elif jq --arg pkg "$pkg" --arg version "$pnew" '.dependencies[$pkg] = $version' environments/lsp/package.json >"$MISE_GLOBAL_LINKDIR/lsp-package.json" &&
      cp "$MISE_GLOBAL_LINKDIR/lsp-package.json" environments/lsp/package.json; then
      lsp_bumped=true
      bumped="${bumped}- \`$pkg\` (environments/lsp/package.json): $pcur → $pnew\n"
    else
      failed="${failed}- \`$pkg\` (LSP bundle): could not rewrite $spec (manual)\n"
    fi
  done

  # The lock follows package.json; hosts pick both up through tool-env (post-tools).
  if $lsp_bumped; then
    if ! npm install --prefix environments/lsp --package-lock-only --ignore-scripts --no-audit --no-fund; then
      failed="${failed}- LSP dependency lock failed; review environments/lsp before merging\n"
      exit_code=1
    fi
  fi

  if [ -n "$bumped" ] && ! $DRY; then
    # mise lock writes a pypi: tool's dependency lock (its `uv = { path =
    # "locks/..." }` sidecar) only when uv >= 0.12.10 is installed. Without
    # uv it warns and skips, and the CI runner has none (mise-action runs
    # with install: false). That shipped basedpyright@1.40.1 without its
    # lock in #152; the first `wsu` on a host then generated the lock
    # inside the tracked checkout, and tasks/update's `git pull --ff-only`
    # refused the dirty tree. Install the pinned uv first. MISE_LOCKFILE=false
    # stops this install rewriting the lock files itself; locked mode (config.toml)
    # refuses a lock-file-off install, so MISE_LOCKED=0 lifts it for this one call.
    if ! mise_global linux env MISE_LOCKFILE=false MISE_LOCKED=0 mise install uv; then
      printf 'bump-versions.sh: mise install uv failed; pypi: dependency locks will be skipped\n' >&2
      failed="${failed}- \`mise install uv\` failed — pypi: dependency locks not regenerated (manual)\n"
      exit_code=1
    fi
    note_locked
    # A second pass only when the first reverted a release that lacks a platform.
    for pass in 1 2; do
      if ! lock_platform linux linux-x64; then
        printf 'bump-versions.sh: mise lock --platform linux-x64 failed\n' >&2
        failed="${failed}- \`mise lock --platform linux-x64\` failed (manual)\n"
        exit_code=1
      fi
      if ! lock_platform windows windows-x64; then
        printf 'bump-versions.sh: mise lock --platform windows-x64 failed\n' >&2
        failed="${failed}- \`mise lock --platform windows-x64\` failed (manual)\n"
        exit_code=1
      fi
      [ "$pass" = 1 ] && drop_incomplete_bumps || break
    done
    # Both `mise lock` calls above just reset the pypi:/npm: sidecar path
    # refs back to the stale .mise/locks/** layout (see
    # normalize_lock_sidecars above) — normalize them back to locks/** in
    # one pass now that both platforms are locked.
    if ! normalize_lock_sidecars; then
      printf 'bump-versions.sh: normalize_lock_sidecars failed\n' >&2
      failed="${failed}- \`normalize_lock_sidecars\` (locks/** sidecar normalization) failed (manual)\n"
      exit_code=1
    fi
  fi
fi

# -----------------------------------------------------------------------------
# Layer 2: config.toml [vars] vcpkg_version, to the newest upstream release tag
# (scripts/lib/latest-tag.sh, the lookup tasks/check-updates reports).
# zjstatus_zellij_floor is a coupling floor, not a pin, so it is never bumped.
# -----------------------------------------------------------------------------
vcpkg_cur="$(grep -m1 -E '^vcpkg_version = ' config.toml | sed -E 's/^[^"]*"([^"]*)".*/\1/')"
vcpkg_new="$(scripts/lib/latest-tag.sh microsoft/vcpkg)"
if [ -n "$vcpkg_new" ] && version_gt "$vcpkg_new" "$vcpkg_cur"; then
  if $DRY || set_pin config.toml vcpkg_version "$vcpkg_cur" "$vcpkg_new"; then
    vars_bumped="- \`vcpkg_version\` (vcpkg): $vcpkg_cur → $vcpkg_new\n"
  else
    printf '  ! could not rewrite vcpkg_version = "%s" in config.toml\n' "$vcpkg_cur" >&2
    failed="${failed}- \`vcpkg_version\` (vcpkg): could not rewrite its pin in place (manual)\n"
  fi
fi

# -----------------------------------------------------------------------------
# Layer 3: vendored files. WezTerm's terminfo entry follows upstream main, not a
# release (gob's skill, below, follows its pin). Every nightly builds from wezterm's main and scripts/wezterm-nightly.ps1
# installs the latest, so the entry follows main's copy. When that differs, it is
# re-vendored at main's commit, if it still compiles with tic -x, and its .vendor
# records the commit and date; hosts re-compile it on their next full bootstrap
# (tasks/wezterm-terminfo). git ls-remote and the raw file: no API, so no rate limit.
# Offline, it is left alone.
# -----------------------------------------------------------------------------
revendored=""
ti=dotfiles/config/wezterm/wezterm.terminfo
ti_vendor=dotfiles/config/wezterm/.vendor
ti_main="$(GIT_TERMINAL_PROMPT=0 timeout 30 git ls-remote https://github.com/wezterm/wezterm.git refs/heads/main 2>/dev/null | cut -f1)"
ti_tmp="$(mktemp -d)"
if [[ $ti_main =~ ^[0-9a-f]{40}$ ]] &&
  curl -fsSL --retry 3 "https://raw.githubusercontent.com/wezterm/wezterm/$ti_main/termwiz/data/wezterm.terminfo" -o "$ti_tmp/new" 2>/dev/null &&
  ! cmp -s "$ti_tmp/new" "$ti"; then
  if command -v tic >/dev/null 2>&1 && ! tic -x -o "$ti_tmp" "$ti_tmp/new" >/dev/null 2>&1; then
    failed="${failed}- \`$ti\`: upstream main's copy (wezterm/wezterm@${ti_main:0:12}) does not compile with tic -x; left as is (manual)\n"
  elif $DRY || { cp "$ti_tmp/new" "$ti" &&
    sed -i -E "s/^(commit: +)[0-9a-f]{40}$/\1$ti_main/; s/^(vendored: +).*/\1$(date -u +%F)/" "$ti_vendor"; }; then
    revendored="- \`$ti\`: re-vendored at wezterm/wezterm@${ti_main:0:12} (upstream changed it); hosts re-compile it on their next full bootstrap\n"
  else
    failed="${failed}- \`$ti\`: could not re-vendor it at ${ti_main:0:12} (manual)\n"
  fi
fi
rm -rf "$ti_tmp"

# gob's Claude Code skill follows the gob pin, not main: it is vendored at the pin's tag
# so it describes the installed CLI (check_pins holds the two equal). When layer 1 moved
# the pin (and mise lock kept it), SKILL.md and its LICENSE.md are re-vendored at the new
# tag. If upstream drops or moves the skill, the old copy stays and check_pins fails the
# weekly run (version-bumps.yml checks invariants before it opens the PR).
gob_dir=dotfiles/claude/skills/gob
gob_pin="$(sed -nE 's#^"github:juanibiapina/gob" = \{ version = "([^"]+)".*#\1#p' config.linux.toml)"
gob_tag="$(sed -nE 's/^tag: +v([^ ]+)$/\1/p' "$gob_dir/.vendor")"
if [ -n "$gob_pin" ] && [ "$gob_pin" != "$gob_tag" ]; then
  gob_raw="https://raw.githubusercontent.com/juanibiapina/gob/v$gob_pin"
  gob_tmp="$(mktemp -d)"
  if $DRY || { curl -fsSL --retry 3 "$gob_raw/skills/gob/SKILL.md" -o "$gob_tmp/SKILL.md" &&
    curl -fsSL --retry 3 "$gob_raw/LICENSE.md" -o "$gob_tmp/LICENSE.md" &&
    cp "$gob_tmp/SKILL.md" "$gob_tmp/LICENSE.md" "$gob_dir/" &&
    sed -i -E "s/^(tag: +)v[^ ]+$/\1v$gob_pin/; s/^(vendored: +).*/\1$(date -u +%F)/" "$gob_dir/.vendor"; }; then
    revendored="${revendored}- \`$gob_dir\`: re-vendored at juanibiapina/gob@v$gob_pin (it follows the gob pin); hosts get it on their next \`wsu\`\n"
  else
    failed="${failed}- \`$gob_dir\`: could not re-vendor it at v$gob_pin; check_pins fails until it matches the pin (manual)\n"
  fi
  rm -rf "$gob_tmp"
fi

# Keep the generated machine-memory TOOLS block (dotfiles/claude/CLAUDE.md)
# in sync with the pins we just bumped, in either layer. This
# script runs in CI (and locally) where the Claude Code sync-tool-memory.sh
# hook never fires, so regenerate here — otherwise the bumped pins and the
# generated file drift, and check-invariants.sh ("TOOLS block in sync")
# fails on merge. config*.toml is the single source of the tool list, so this is
# the only generated file to refresh.
# It needs a python with tomllib (3.11+); its stderr says why it failed.
if [ -n "$bumped$vars_bumped" ] && ! $DRY; then
  if ! scripts/gen-tool-memory.sh >/dev/null; then
    printf 'bump-versions.sh: scripts/gen-tool-memory.sh failed\n' >&2
    failed="${failed}- \`scripts/gen-tool-memory.sh\` failed — the TOOLS block in dotfiles/claude/CLAUDE.md is stale (manual)\n"
    exit_code=1
  fi
fi

{
  echo "## Automated version-pin bumps"
  echo
  if [ -n "$outdated_fail" ]; then
    echo "### mise outdated FAILED"
    echo
    echo '```'
    printf '%s\n' "$outdated_fail"
    echo '```'
    echo
    echo "_The mise tool-pin layer was skipped this run — see stderr above/in the workflow log. The config.toml [vars] layer below, if any, still ran._"
    echo
  fi
  $DRY && echo "_dry run — nothing was written._" && echo
  if [ -n "$bumped" ]; then
    echo "### Bumped mise tool pins (config*.toml)"
    echo
    printf '%b' "$bumped"
    echo
  fi
  if [ -n "$vars_bumped" ]; then
    echo "### Bumped in \`config.toml\` [vars]"
    echo
    printf '%b' "$vars_bumped"
    echo
  fi
  if [ -n "$revendored" ]; then
    echo "### Re-vendored from upstream"
    echo
    printf '%b' "$revendored"
    echo
  fi
  if [ -n "$manual" ]; then
    echo "### Manual bump available (not auto-edited)"
    echo
    printf '%b' "$manual"
    echo
  fi
  if [ -n "$refused" ]; then
    echo "### Refused by \`mise lock\` (reverted, manual)"
    echo
    echo "_mise would not lock these new versions, or the release lacks a platform the pin has, so they were left at the current pin. Check the reason, verify the release by hand, then bump it deliberately._"
    echo
    printf '%b' "$refused"
    echo
  fi
  if [ -n "$failed" ]; then
    echo "### Failed to edit (manual)"
    echo
    printf '%b' "$failed"
    echo
  fi
  if [ -n "$skipped" ]; then
    echo "### Skipped (could not map safely)"
    echo
    printf '%b' "$skipped"
    echo
  fi
  [ -n "$outdated_fail$bumped$vars_bumped$revendored$manual$refused$failed$skipped" ] || echo "All pins up to date — nothing to bump."
  echo
  echo "_Generated by \`scripts/bump-versions.sh\`. Each bumped pin installs on the next \`./bootstrap.sh\` (\`mise install\`); mise.lock updated. Review before merge._"
  # GitHub holds workflow runs on a PR opened by github-actions[bot] for approval.
  echo
  echo "_Lint doesn't start by itself on a PR opened by github-actions[bot]: click **Approve workflows to run** on this PR, and merge once it passes._"
} | tee "$SUMMARY"

exit "$exit_code"
