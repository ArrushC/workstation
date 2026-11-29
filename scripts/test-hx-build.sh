#!/usr/bin/env bash
# test-hx-build.sh: dotfiles/local/bin/hx-build (helix's `space m m`) against stand-in
# cmake, meson, ninja and make that only print their arguments. Nothing is built.
#   - the build is picked from the directory: a configured build/ (cmake, then meson), else
#     configure and build (CMakeLists.txt, then meson.build), else make; none: said, exit 0;
#   - an argument replaces the detected command;
#   - `file:line:col: ` and `file:line: ` at the start of a line lose the trailing colon
#     (helix's `:open` form), other lines are untouched, meson's `../` is dropped;
#   - the build's status is the last line and hx-build itself exits 0.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
hx_build="$root/dotfiles/local/bin/hx-build"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { printf '  ok    %s\n' "$1"; }
bad() {
  printf '  FAIL  %s\n' "$1" >&2
  fails=$((fails + 1))
}
# is <name> <got> <want>
is() { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1: got [$2], want [$3]"; fi; }

fake="$tmp/fake"
mkdir -p "$fake"
for tool in cmake meson make ninja; do
  cat >"$fake/$tool" <<'SH'
#!/bin/sh
echo "ran ${0##*/} $*"
[ -z "${FAKE_OUT:-}" ] || printf '%s\n' "$FAKE_OUT"
exit "${FAKE_RC:-0}"
SH
  chmod 755 "$fake/$tool"
done
# A tools-only PATH: the stand-ins, plus sh, sed and nproc from the system.
run() { (cd "$1" && shift && PATH="$fake:/usr/bin:/bin" "$hx_build" "$@"); }
first() { sed -n 1p <<<"$1"; }
last() { sed -n '$p' <<<"$1"; }

d="$tmp/empty" && mkdir "$d"
out=$(run "$d") && rc=0 || rc=$?
is "nothing to build: exit 0" "$rc" 0
is "nothing to build: says so" "$out" "hx-build: no build/, CMakeLists.txt, meson.build or Makefile in $d"

d="$tmp/make" && mkdir "$d" && : >"$d/Makefile"
out=$(run "$d")
is "Makefile: make with a job count" "$(sed -n 2p <<<"$out" | sed -E 's/-j[0-9]+/-jN/')" "ran make -jN"
is "the command is the first line" "$(first "$out" | sed -E 's/-j[0-9]+/-jN/')" "\$ make -jN"
is "the status is the last line" "$(last "$out")" "[exit 0]"

d="$tmp/cmake" && mkdir "$d" && : >"$d/CMakeLists.txt" && : >"$d/Makefile"
out=$(run "$d")
is "CMakeLists.txt wins over a Makefile: configure with Ninja, then build" "$(sed -n 2,3p <<<"$out")" \
  "ran cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug -DCMAKE_EXPORT_COMPILE_COMMANDS=ON
ran cmake --build build"
mkdir "$d/build" && : >"$d/build/CMakeCache.txt"
is "a configured cmake build/: build only" "$(sed -n 2p <<<"$(run "$d")")" "ran cmake --build build"

d="$tmp/meson" && mkdir "$d" && : >"$d/meson.build"
is "meson.build: set up, then compile" "$(sed -n 2,3p <<<"$(run "$d")")" \
  "ran meson setup build --buildtype=debug
ran meson compile -C build"
mkdir -p "$d/build/meson-info"
out=$(FAKE_OUT='../src/a.c:3:1: error: x' run "$d")
is "a configured meson build/: compile only" "$(sed -n 2p <<<"$out")" "ran meson compile -C build"
is "meson: ../ dropped from a reference" "$(sed -n 3p <<<"$out")" "src/a.c:3:1 error: x"

d="$tmp/make"
refs='main.c:5:20: error: expected ; before return
util.c:9: undefined reference to `f'"'"'
In file included from util.h:3:
    5 |   printf("%d\n", x)
make: *** [<builtin>: main.o] Error 1'
out=$(FAKE_OUT="$refs" FAKE_RC=2 run "$d") && rc=0 || rc=$?
is "a failing build: hx-build still exits 0" "$rc" 0
is "a failing build: its status on the last line" "$(last "$out")" "[exit 2]"
is "references lose the colon, other lines are untouched" "$(sed -n '3,7p' <<<"$out")" \
  'main.c:5:20 error: expected ; before return
util.c:9 undefined reference to `f'"'"'
In file included from util.h:3:
    5 |   printf("%d\n", x)
make: *** [<builtin>: main.o] Error 1'

out=$(run "$d" echo 'x.c:1:2: warning: w')
is "an argument replaces the detected command" "$out" "\$ echo x.c:1:2: warning: w
x.c:1:2 warning: w
[exit 0]"

if [ "$fails" -gt 0 ]; then
  echo "test-hx-build: $fails failed" >&2
  exit 1
fi
echo "test-hx-build: all passed"
