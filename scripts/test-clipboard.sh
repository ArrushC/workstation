#!/usr/bin/env bash
# test-clipboard.sh: tasks/clipboard against fakes (sudo, rpm) and fixtures (os-release, a
# /usr/share tree with or without session files, a stub bootstrap-fn.sh). sudo only logs
# its arguments and, for `dnf install`, marks the names in FAKE_DNF_INSTALLS as installed:
# nothing is installed, no display is needed.
#   - WSL and a headless host: nothing runs (WSL silently);
#   - a Wayland session installed: wl-clipboard; an X11 one: xclip; both: both; decided from
#     the session files alone (provisioned over SSH, no XDG_SESSION_TYPE, DISPLAY ignored);
#   - a live XDG_SESSION_TYPE counts where no session file is found;
#   - clipboard = "yes" installs both anywhere (WSL too), "no" nothing;
#   - already installed: no sudo;
#   - EL8: wl-clipboard is skipped without sudo, xclip still installs; Fedora has both;
#   - a package dnf can't find, dnf failing, sudo = "no", another distribution: said, exit 0;
#   exit 0 every time.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
task="$root/tasks/clipboard"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { printf '  ok    %s\n' "$1"; }
bad() {
  printf '  FAIL  %s\n' "$1" >&2
  fails=$((fails + 1))
}
check() { if "${@:2}"; then ok "$1"; else bad "$1"; fi; }

fake="$tmp/fake"
mkdir -p "$fake"
log="$tmp/log"
mk() {
  cat >"$fake/$1"
  chmod 755 "$fake/$1"
}
mk sudo <<'SH'
#!/bin/sh
echo "sudo $*" >>"$FAKE_LOG"
[ "${FAKE_SUDO_FAIL:-}" = "$1" ] && exit 1
[ "$1" = dnf ] && for p in ${FAKE_DNF_INSTALLS:-}; do echo "$p" >>"$FAKE_INSTALLED"; done
exit 0
SH
mk rpm <<'SH'
#!/bin/sh
# rpm -q <name>: present when the name is in FAKE_RPM_HAS or the fake dnf installed it.
case " ${FAKE_RPM_HAS:-} " in *" $2 "*) exit 0 ;; esac
grep -qx "$2" "$FAKE_INSTALLED" 2>/dev/null
SH
stub="$tmp/bootstrap-fn"
cat >"$stub" <<'SH'
#!/bin/sh
case "$1" in
is_wsl) [ "${FAKE_WSL:-0}" = 1 ] ;;
config_get)
  case "$3" in
  sudo) echo "${FAKE_SUDO:-}" ;;
  clipboard) echo "${FAKE_CLIPBOARD:-}" ;;
  esac
  ;;
esac
SH
chmod 755 "$stub"
printf 'ID="almalinux"\nID_LIKE="rhel centos fedora"\nVERSION_ID="9.6"\nPRETTY_NAME="Alma 9.6"\n' >"$tmp/os-alma9"
printf 'ID="rocky"\nID_LIKE="rhel centos fedora"\nVERSION_ID="8.10"\nPRETTY_NAME="Rocky 8.10"\n' >"$tmp/os-rocky8"
printf 'ID="rhel"\nID_LIKE="fedora"\nVERSION_ID="8.10"\nPRETTY_NAME="RHEL 8.10"\n' >"$tmp/os-rhel8"
printf 'ID=fedora\nVERSION_ID=43\nPRETTY_NAME="Fedora Linux 43 (KDE Plasma)"\n' >"$tmp/os-fedora"
printf 'ID=ubuntu\nID_LIKE=debian\nVERSION_ID="24.04"\n' >"$tmp/os-ubuntu"
mkdir -p "$tmp/headless" "$tmp/wayland/wayland-sessions" "$tmp/x11/xsessions" "$tmp/both/wayland-sessions" "$tmp/both/xsessions" "$tmp/emptydirs/wayland-sessions" "$tmp/emptydirs/xsessions"
: >"$tmp/wayland/wayland-sessions/plasma.desktop"
: >"$tmp/x11/xsessions/xfce.desktop"
: >"$tmp/both/wayland-sessions/gnome.desktop"
: >"$tmp/both/xsessions/gnome-xorg.desktop"
dnf='sudo dnf install -y --setopt=strict=0'

# run <share fixture> [VAR=value...]: the task on the fakes, as a session with no display
# (an SSH login): the session variables of whoever runs the tests are dropped.
run() {
  : >"$log"
  rm -f "$tmp/installed"
  out="$(env -u XDG_SESSION_TYPE -u WAYLAND_DISPLAY -u DISPLAY PATH="$fake:$PATH" FAKE_LOG="$log" FAKE_INSTALLED="$tmp/installed" \
    WORKSTATION_BOOTSTRAP_FN="$stub" WORKSTATION_SHARE="$tmp/$1" WORKSTATION_OS_RELEASE="$tmp/os-alma9" "${@:2}" bash "$task" 2>&1)" && rc=0 || rc=$?
}
quiet() { [ "$rc" = 0 ] && [ ! -s "$log" ]; }
logged() { [ "$rc" = 0 ] && [ "$(cat "$log")" = "$1" ]; }

run both FAKE_WSL=1
check "WSL: exit 0, nothing run" quiet && check "WSL: silent" [ -z "$out" ]
run headless
check "headless: nothing run" quiet && check "headless: says why and names the option" grep -q 'no desktop session installed.*clipboard = "yes"' <<<"$out"
run emptydirs
check "session directories with nothing in them: headless" quiet
run headless DISPLAY=localhost:10.0 WAYLAND_DISPLAY=wayland-0
check "headless with ssh -X's DISPLAY: still nothing" quiet

run wayland FAKE_DNF_INSTALLS=wl-clipboard
check "Wayland desktop over SSH: wl-clipboard only" logged "$dnf wl-clipboard"
check "Wayland desktop: no warning" [ "$(grep -c '!' <<<"$out")" = 0 ]
run x11 FAKE_DNF_INSTALLS=xclip
check "X11 desktop over SSH: xclip only" logged "$dnf xclip"
run both FAKE_DNF_INSTALLS="wl-clipboard xclip"
check "both sessions installed: both, one dnf call" logged "$dnf wl-clipboard xclip"
run headless XDG_SESSION_TYPE=wayland FAKE_DNF_INSTALLS=wl-clipboard
check "a live Wayland session, no session file: wl-clipboard" logged "$dnf wl-clipboard"
run headless XDG_SESSION_TYPE=x11 FAKE_DNF_INSTALLS=xclip
check "a live X11 session, no session file: xclip" logged "$dnf xclip"
run headless XDG_SESSION_TYPE=tty
check "an SSH/tty session type: headless" quiet

run headless FAKE_CLIPBOARD=yes FAKE_DNF_INSTALLS="wl-clipboard xclip"
check 'clipboard = "yes" on a headless host: both' logged "$dnf wl-clipboard xclip"
run headless FAKE_CLIPBOARD=yes FAKE_WSL=1 FAKE_DNF_INSTALLS="wl-clipboard xclip"
check 'clipboard = "yes" on WSL: both' logged "$dnf wl-clipboard xclip"
run both FAKE_CLIPBOARD=no
check 'clipboard = "no" on a desktop: nothing run' quiet && check 'clipboard = "no": says so' grep -q 'clipboard = "no"' <<<"$out"

run both FAKE_RPM_HAS="wl-clipboard xclip"
check "already installed: no sudo" quiet
check "already installed: one line" [ "$out" = '  clipboard: present: wl-clipboard xclip' ]
run both FAKE_RPM_HAS=xclip FAKE_DNF_INSTALLS=wl-clipboard
check "one installed: only the other" logged "$dnf wl-clipboard"

run wayland WORKSTATION_OS_RELEASE="$tmp/os-rocky8"
check "EL8, Wayland only: no sudo" quiet
check "EL8: says wl-clipboard isn't packaged" grep -q "wl-clipboard isn't packaged before EL9; skipped on Rocky 8.10" <<<"$out"
run both WORKSTATION_OS_RELEASE="$tmp/os-rhel8" FAKE_DNF_INSTALLS=xclip
check "RHEL 8 with both sessions: xclip only" logged "$dnf xclip"
run both WORKSTATION_OS_RELEASE="$tmp/os-fedora" FAKE_DNF_INSTALLS="wl-clipboard xclip"
check "Fedora: both" logged "$dnf wl-clipboard xclip"
run both WORKSTATION_OS_RELEASE="$tmp/os-ubuntu"
check "another distribution: nothing run" quiet && check "another distribution: says so" grep -q 'not a Fedora or RHEL-family release (ubuntu)' <<<"$out"

run both FAKE_DNF_INSTALLS=xclip
check "a package dnf can't find: exit 0" [ "$rc" = 0 ]
check "a package dnf can't find: names it" grep -q "! clipboard: wl-clipboard isn't installed" <<<"$out"
check "a package dnf can't find: the other one isn't blamed" [ "$(grep -c "isn't installed" <<<"$out")" = 1 ]
run both FAKE_SUDO_FAIL=dnf
check "dnf fails: exit 0" [ "$rc" = 0 ] && check "dnf fails: says the bootstrap continues" grep -q 'the bootstrap continues' <<<"$out"
run both FAKE_SUDO=no
check 'sudo = "no": nothing run' quiet && check 'sudo = "no": names the command for an administrator' grep -q 'sudo dnf install wl-clipboard xclip' <<<"$out"
run both FAKE_SUDO=no FAKE_RPM_HAS="wl-clipboard xclip"
check 'sudo = "no" but installed: reported present' grep -q 'present: wl-clipboard xclip' <<<"$out"

if [ "$fails" -gt 0 ]; then
  echo "test-clipboard: $fails failed" >&2
  exit 1
fi
echo "test-clipboard: all passed"
