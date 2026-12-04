#!/usr/bin/env bash
# ws-install-check.sh — can a fresh machine get the pinned ws program through mise alone?
#
# Run by .github/workflows/ws-compat.yml inside throwaway EL8 and EL9 containers, on a tree whose
# config.toml pins the tool and whose mise.lock locks it. It writes under $HOME (the checkout
# becomes ~/.config/mise, mise goes to ~/.local/bin), so it refuses to run unless
# WS_INSTALL_CHECK_DISPOSABLE=1 says the home is disposable. Never run it on a workstation.
#
#   WS_INSTALL_CHECK_DISPOSABLE=1 scripts/ws-install-check.sh <case>...
#
# Cases (run them in this order; later ones build on `cold`):
#   no-runtimes     cargo, rustc, node and pwsh are absent (python3 is reported: EL9's own dnf
#                   runs on /usr/bin/python3, so its presence there says nothing)
#   cold            the launcher's mise install, then `mise install` of the one tool, under
#                   locked = true, before miserc.toml exists, with an empty environment whose
#                   PATH holds mise and nothing else: no other program can have helped
#   tamper          a changed checksum in the lock makes the install fail and leave nothing
#   scratch-config  installing from a copy of the config in another directory still lands in
#                   the normal install directory (how an update installs before it activates)
#   prune           a version no config selects is prunable, is kept when the tool is excluded
#                   from prune, and goes with `mise uninstall`
#
# Each case prints `ok <case>: ...`, `skip <case>: ...` or `FAIL <case>: ...`; exit 1 on a FAIL.
set -uo pipefail

TOOL="github:ArrushC/workstation"
FLOOR="0.1.0" # releases below it are phase 0's placeholders (scripts/ws-pin.sh)
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONFIG="$HOME/.config/mise"
INSTALLS="$HOME/.local/share/mise/installs"
fails=0

[ "${WS_INSTALL_CHECK_DISPOSABLE:-}" = 1 ] || {
  echo "ws-install-check: refusing to run: it rewrites ~/.config/mise and installs into \$HOME." >&2
  echo "It is for throwaway containers; set WS_INSTALL_CHECK_DISPOSABLE=1 there." >&2
  exit 2
}
[ $# -gt 0 ] || {
  echo "usage: ws-install-check.sh <no-runtimes|cold|tamper|scratch-config|prune>..." >&2
  exit 2
}

ok() { echo "ok $1: $2"; }
skip() { echo "skip $1: $2"; }
bad() {
  echo "FAIL $1: $2"
  fails=$((fails + 1))
}

pinned() {
  sed -n "s|^\"$TOOL\" = {.*[{ ]version = \"\\([^\"]*\\)\".*|\\1|p" "$1/config.toml" | head -1
}

# The tool's directory under installs/ (mise derives its name from the backend and repo).
tool_dir() {
  local d
  for d in "$INSTALLS"/*/; do
    [ -d "$d" ] || continue
    printf '%s\n' "${d%/}"
    return 0
  done
  return 1
}

# runs <version>: the installed binary of that version prints that version's line.
runs() {
  local dir bin line
  dir="$(tool_dir)" || return 1
  bin="$(find "$dir/$1/" -type f -name ws 2>/dev/null | head -1)"
  [ -n "$bin" ] && [ -x "$bin" ] || return 1
  line="$("$bin" --version)" || return 1
  case "$line" in "ws $1 ("*")") return 0 ;; esac
  echo "unexpected version line: $line" >&2
  return 1
}

case_no_runtimes() {
  local c found="" py="absent"
  for c in cargo rustc node pwsh; do
    ! command -v "$c" >/dev/null 2>&1 || found="$found $c"
  done
  ! command -v python3 >/dev/null 2>&1 || py="$(command -v python3) (the OS's own)"
  if [ -z "$found" ]; then
    ok no-runtimes "cargo, rustc, node and pwsh are absent; python3: $py"
  else
    bad no-runtimes "present on this host:$found"
  fi
}

case_cold() {
  local v n bin
  [ ! -e "$CONFIG" ] || {
    bad cold "$CONFIG already exists: this home is not fresh"
    return
  }
  mkdir -p "$HOME/.config" "$HOME/.local/bin"
  cp -a "$SRC" "$CONFIG"
  rm -rf "$CONFIG/target" "$CONFIG/miserc.toml" "$CONFIG/config.local.toml"
  v="$(pinned "$CONFIG")"
  [ -n "$v" ] || {
    bad cold "config.toml does not pin $TOOL"
    return
  }
  [ "$(printf '%s\n%s\n' "$FLOOR" "$v" | sort -V | head -1)" = "$FLOOR" ] || {
    bad cold "this tree pins $v, a placeholder below $FLOOR: it must never be installed on a host"
    return
  }
  # The launcher's own function: the pinned mise, checked against the pinned sha256.
  # shellcheck source=/dev/null
  (WORKSTATION_BOOTSTRAP_LIB=1 source "$CONFIG/bootstrap.sh" && install_mise) || {
    bad cold "bootstrap.sh's install_mise failed"
    return
  }
  export PATH="$HOME/.local/bin:$PATH"
  [ ! -e "$CONFIG/miserc.toml" ] || {
    bad cold "miserc.toml exists before the install"
    return
  }
  mkdir -p "$HOME/.only-mise"
  ln -sf "$HOME/.local/bin/mise" "$HOME/.only-mise/mise"
  # No token, so GitHub's anonymous rate limit applies: on that one cause, wait and try once
  # more, and say so. Any other failure is a failure.
  if ! env -i HOME="$HOME" PATH="$HOME/.only-mise" mise -C "$HOME" install "$TOOL" 2>"$HOME/.install.err"; then
    cat "$HOME/.install.err" >&2
    if grep -qiE 'rate limit|HTTP status client error \((403|429)' "$HOME/.install.err"; then
      echo "note cold: GitHub's anonymous rate limit; retrying once in 60 s" >&2
      sleep 60
      env -i HOME="$HOME" PATH="$HOME/.only-mise" mise -C "$HOME" install "$TOOL" || {
        bad cold "mise install $TOOL failed again after a rate-limit wait"
        return
      }
    else
      bad cold "mise install $TOOL failed (locked = true, no miserc.toml, only mise on PATH)"
      return
    fi
  fi
  n="$(find "$INSTALLS" -mindepth 1 -maxdepth 1 -type d | wc -l)"
  [ "$n" = 1 ] || {
    bad cold "expected one tool under installs/, found $n: $(ls "$INSTALLS" | tr '\n' ' ')"
    return
  }
  runs "$v" || {
    bad cold "the installed ws $v did not run"
    return
  }
  if find "$INSTALLS" -name 'ws-spike*' | grep -q .; then
    bad cold "the phase 0 placeholder (ws-spike) was installed"
    return
  fi
  bin="$(find "$(tool_dir)/$v/" -type f -name ws | head -1)"
  "$bin" check-repo "$CONFIG" || {
    bad cold "the pinned ws does not accept the tree that pins it (ws check-repo)"
    return
  }
  ok cold "mise $(mise --version | awk '{print $1}') alone installed only $TOOL $v, which runs"
}

case_tamper() {
  local t v rc
  t="$(mktemp -d)"
  mkdir -p "$t/xdg"
  cp -a "$CONFIG" "$t/xdg/mise"
  v="$(pinned "$CONFIG")"
  # Change the first hex digit of the linux-x64 checksum in the copy's lock.
  awk -v want="[tools.\"$TOOL\".\"platforms.linux-x64\"]" '
    $0 == want { on = 1 }
    on && /^checksum = "sha256:/ {
      c = substr($0, 20, 1)
      $0 = substr($0, 1, 19) (c == "0" ? "1" : "0") substr($0, 21)
      on = 0; changed = 1
    }
    { print }
    END { exit changed ? 0 : 1 }
  ' "$CONFIG/mise.lock" >"$t/xdg/mise/mise.lock" || {
    bad tamper "could not find the tool's linux-x64 checksum in mise.lock"
    rm -rf "$t"
    return
  }
  (cd /tmp && XDG_CONFIG_HOME="$t/xdg" MISE_DATA_DIR="$t/data" MISE_CACHE_DIR="$t/cache" \
    mise install "$TOOL" >"$t/out" 2>&1)
  rc=$?
  if [ "$rc" -eq 0 ]; then
    bad tamper "the install succeeded against a wrong checksum"
  elif find "$t/data/installs" -type f -name ws 2>/dev/null | grep -q .; then
    bad tamper "the install failed but left the binary behind"
  elif ! grep -qiE 'checksum|mismatch' "$t/out"; then
    bad tamper "the install failed, but not over the checksum: $(tail -3 "$t/out" | tr '\n' ' ' | cut -c1-300)"
  else
    ok tamper "refused (exit $rc): $(grep -iE 'checksum|mismatch|sha256' "$t/out" | tail -1 | cut -c1-160)"
  fi
  rm -rf "$t"
}

case_scratch_config() {
  local t v
  v="$(pinned "$CONFIG")"
  mise -C "$HOME" uninstall "$TOOL@$v" >/dev/null 2>&1
  if runs "$v" 2>/dev/null; then
    bad scratch-config "could not uninstall $v first"
    return
  fi
  t="$(mktemp -d)"
  mkdir -p "$t/xdg"
  cp -a "$CONFIG" "$t/xdg/mise"
  (cd /tmp && XDG_CONFIG_HOME="$t/xdg" mise install "$TOOL") || {
    bad scratch-config "install from the copied config failed"
    rm -rf "$t"
    return
  }
  if runs "$v"; then
    ok scratch-config "installed from $t/xdg/mise into $(tool_dir)/$v"
  else
    bad scratch-config "not found in the normal install directory afterwards"
  fi
  rm -rf "$t"
}

case_prune() {
  local v older dry dir
  v="$(pinned "$CONFIG")"
  # The release just below the pinned one, by version order.
  older="$(git ls-remote --tags https://github.com/ArrushC/workstation.git 'ws-v*' |
    sed -n 's|.*refs/tags/ws-v\([0-9.]*\)$|\1|p' | {
    cat
    echo "$v"
  } | sort -Vu | awk -v pin="$v" '$0 == pin { print prev; exit } { prev = $0 }')"
  # A placeholder below the floor is not a release to install, here or anywhere.
  if [ -n "$older" ] && [ "$(printf '%s\n%s\n' "$FLOOR" "$older" | sort -V | head -1)" != "$FLOOR" ]; then
    older=""
  fi
  [ -n "$older" ] || {
    skip prune "no release older than the pinned $v (and not a placeholder) exists yet"
    return
  }
  MISE_LOCKED=0 mise -C "$HOME" install "$TOOL@$older" || {
    bad prune "could not install the older $older"
    return
  }
  dir="$(tool_dir)"
  dry="$(mise -C "$HOME" prune --dry-run --tools 2>&1)"
  grep -qF "$older" <<<"$dry" || {
    bad prune "$older is not selected by any config, yet prune --dry-run does not list it: $dry"
    return
  }
  dry="$(MISE_PRUNE_EXCLUDE="$TOOL" mise -C "$HOME" prune --dry-run --tools 2>&1)"
  if grep -qF "$older" <<<"$dry"; then
    bad prune "prune.exclude did not protect $older: $dry"
    return
  fi
  MISE_PRUNE_EXCLUDE="$TOOL" mise -C "$HOME" prune --yes --tools >/dev/null 2>&1
  runs "$older" || {
    bad prune "a real prune with the exclusion removed $older"
    return
  }
  mise -C "$HOME" uninstall "$TOOL@$older" >/dev/null 2>&1
  [ ! -e "$dir/$older" ] || {
    bad prune "mise uninstall left $older behind"
    return
  }
  runs "$v" || {
    bad prune "the pinned $v no longer runs after the cleanup"
    return
  }
  ok prune "$older: prunable, kept with prune.exclude, removed by uninstall; $v still runs"
}

for c in "$@"; do
  case "$c" in
  no-runtimes) case_no_runtimes ;;
  cold) case_cold ;;
  tamper) case_tamper ;;
  scratch-config) case_scratch_config ;;
  prune) case_prune ;;
  *) bad "$c" "unknown case" ;;
  esac
done
[ "$fails" -eq 0 ]
