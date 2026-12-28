#!/usr/bin/env bash
# test-ws-pinned-release.sh: scripts/ws-pinned-release.py gives a CI job the released ws that a
# checkout pins, or nothing. Checkouts made here, stand-ins for curl and gh that write down what
# they are asked, and a made-up archive whose `ws` leaves a mark when it is started: nothing is
# downloaded, and no case may leave that mark. PATH holds the stand-ins alone.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HELPER="$ROOT/scripts/ws-pinned-release.py"
PY=""
for p in wpy python3; do
  if "$p" -c 'import tomllib' 2>/dev/null; then
    PY="$("$p" -c 'import sys; print(sys.executable)')"
    break
  fi
done
[ -n "$PY" ] || {
  echo "no python with tomllib (3.11+): skipped (CI runs it)"
  exit 0
}
T="$(mktemp -d)" || exit 1
trap 'rm -rf "$T"' EXIT
TOOL='"github:ArrushC/workstation"'
COMMIT=0123456789abcdef0123456789abcdef01234567
pass=0 fail=0

mkdir "$T/bin" "$T/in"
printf '#!/bin/sh\necho started >>"%s/started"\n' "$T" >"$T/in/ws"
chmod +x "$T/in/ws"
# Any other way to a ws, or to a version: started, each leaves the same mark.
for tool in ws mise; do cp "$T/in/ws" "$T/bin/$tool"; done
# curl: the case's archive, at the path after -o. gh: the tag's answer, or the attestation's.
cat >"$T/bin/curl" <<'SH'
#!/bin/bash
echo "curl $*" >>"$T/asked"
while [ "$1" != -o ]; do shift; done
[ -f "$T/archive" ] && /bin/cp "$T/archive" "$2"
SH
cat >"$T/bin/gh" <<'SH'
#!/bin/bash
echo "gh $*" >>"$T/asked"
case "$1" in
api) [ -f "$T/tag" ] && echo "$(<"$T/tag")" ;;
attestation) [ -f "$T/attested" ] ;;
esac
SH
chmod +x "$T/bin/curl" "$T/bin/gh"

# fresh <version>: a checkout that pins it as ws-pin.sh writes it, and a release to match.
fresh() {
  rm -rf "$T/tree" "$T/out" "$T/asked" "$T/started" "$T/tmp"
  mkdir "$T/tree" "$T/tmp"
  tar -C "$T/in" -czf "$T/archive" ws
  local asset="ws-$1-x86_64-unknown-linux-musl.tar.gz" sum
  sum="$(sha256sum "$T/archive" | cut -d' ' -f1)"
  cat >"$T/tree/config.toml" <<TOML
[tools]
$TOOL = { version = "$1", version_prefix = "ws-v", platforms = { linux-x64 = { asset_pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "ws-{{version}}-x86_64-pc-windows-msvc.zip" } } }
fzf = "0.75.0"
TOML
  echo '[tools]' >"$T/tree/config.linux.toml"
  cat >"$T/tree/mise.lock" <<TOML
[[tools.$TOOL]]
version = "$1"
backend = "github:ArrushC/workstation"

[tools.$TOOL."platforms.linux-x64"]
checksum = "sha256:$sum"
url = "https://github.com/ArrushC/workstation/releases/download/ws-v$1/$asset"
url_api = "https://api.github.com/repos/ArrushC/workstation/releases/assets/12345"
provenance = "github-attestations"

[[tools.$TOOL]]
version = "$1"
backend = "github:ArrushC/workstation"

[tools.$TOOL."platforms.windows-x64"]
checksum = "sha256:$sum"
TOML
  echo "{\"ref\":\"refs/tags/ws-v$1\",\"object\":{\"type\":\"commit\",\"sha\":\"$COMMIT\"}}" >"$T/tag"
  touch "$T/attested"
}
run() {
  : >"$T/output"
  OUT="$(env -i PATH="$T/bin" T="$T" TMPDIR="$T/tmp" GITHUB_OUTPUT="$T/output" "$PY" -I "$HELPER" "$T/tree" "$T/out" 2>&1)"
  RC=$?
}
check() { # check <name> <condition...>
  local name="$1"
  shift
  if "$@"; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    echo "FAIL: $name (rc=$RC out=$(tr '\n' ' ' <<<"$OUT"))"
  fi
}
is() { [ "$1" = "$2" ]; }
# refused <name> <words of the reason> [asked]: exit 1 for that reason, nothing handed over, nothing
# started; without `asked`, curl and gh were not even asked.
refused() {
  run
  check "$1: refused" is "$RC" 1
  check "$1: says why" grep -qF -- "refused: $2" <<<"$OUT"
  check "$1: hands nothing over" test ! -e "$T/out" -a ! -s "$T/output"
  check "$1: starts nothing" test ! -e "$T/started"
  [ "${3:-}" = asked ] || check "$1: asks nobody" test ! -e "$T/asked"
}
config() { sed -i "$1" "$T/tree/config.toml"; }
lock() { sed -i "$1" "$T/tree/mise.lock"; }

# What is pinned is what comes: a version of today's, and one that nobody has made.
for v in 0.2.0 0.3.0 12.34.56; do
  fresh "$v"
  run
  check "$v: taken" is "$RC|$(cat "$T/output")" "0|says=ws $v (${COMMIT:0:12})"
  check "$v: the archive's own ws, and nothing beside it" is "$(ls "$T/out")|$(sha256sum <"$T/out/ws")" "ws|$(sha256sum <"$T/in/ws")"
  check "$v: executable" test -x "$T/out/ws"
  check "$v: started by nobody here" test ! -e "$T/started"
  a="ws-$v-x86_64-unknown-linux-musl.tar.gz"
  check "$v: asked for that version, of this repository, by its own workflow, from the tag's commit" is \
    "$(sed "s|$T/tmp/[^/]*/||" "$T/asked")" "gh api repos/ArrushC/workstation/git/ref/tags/ws-v$v
curl -fsSL --proto =https --max-time 300 -o $a https://github.com/ArrushC/workstation/releases/download/ws-v$v/$a
gh attestation verify $a --repo ArrushC/workstation --signer-workflow ArrushC/workstation/.github/workflows/ws-release.yml --source-ref refs/heads/main --source-digest $COMMIT --deny-self-hosted-runners"
done
# This checkout's own pin is one it reads: only the made-up archive is wrong for it.
fresh 0.2.0
cp "$ROOT"/config*.toml "$ROOT"/mise*.lock "$T/tree/"
v="$(sed -n "s|^$TOOL = { version = \"\\([^\"]*\\)\".*|\\1|p" "$ROOT/config.toml")"
echo "{\"ref\":\"refs/tags/ws-v$v\",\"object\":{\"type\":\"commit\",\"sha\":\"$COMMIT\"}}" >"$T/tag"
refused "this checkout's pin, and another archive" "the archive is sha256:" asked

# The pin: missing, malformed, ambiguous.
fresh 1.2.3 && config "/^$(sed 's|/|\\/|' <<<"$TOOL")/d" && refused "no pin" "the pin has to be"
fresh 1.2.3 && rm "$T/tree/mise.lock" && refused "no lock" "the pin has to be"
fresh 1.2.3 && echo "$TOOL = \"1.2.4\"" >>"$T/tree/config.linux.toml" && refused "a second pin" "the pin has to be"
fresh 1.2.3 && echo '"ubi:arrushc/Workstation" = "1.2.3"' >>"$T/tree/config.toml" && refused "another spelling" "the pin has to be"
fresh 1.2.3 && echo "$TOOL = \"1.2.3\"" >>"$T/tree/config.toml" && refused "pinned twice" "config.toml is not TOML"
fresh 1.2.3 && echo '[[' >>"$T/tree/mise.lock" && refused "a broken lock" "mise.lock is not TOML"
for bad in latest 1.2 1.2.3-rc1 v1.2.3 1.2.03 '1.2.3\\n' '../1.2.3' '１.2.3' ''; do
  fresh 1.2.3 && config "s|version = \"1.2.3\"|version = \"$bad\"|" && refused "version '$bad'" "config.toml: no plain version"
done
fresh 1.2.3 && config 's|= { version = "1.2.3".*|= ["1.2.3", "1.2.2"]|' && refused "two versions" "config.toml: no plain version"
fresh 1.2.3 && config 's|version_prefix = "ws-v"|version_prefix = "v"|' && refused "another tag" "config.toml: another"
fresh 1.2.3 && config 's|-unknown-linux-musl|-unknown-linux-gnu|' && refused "another asset" "config.toml: another"

# The lock: not this version, not one Linux entry, not this release.
fresh 1.2.3 && config 's|version = "1.2.3"|version = "1.2.4"|' && refused "the config moved on alone" "mise.lock: another version"
fresh 1.2.3 && lock '1,/^version/s|1.2.3|1.2.2|' && refused "the lock's Linux entry is older" "mise.lock: another version"
fresh 1.2.3 && lock '/^\[\[/,$s|^backend = .*|backend = "github:someone/else"|' && refused "another backend" "mise.lock: another version"
fresh 1.2.3 && lock 's|"platforms.linux-x64"|"platforms.linux-arm64"|' && refused "no Linux entry" "mise.lock: 0 entries"
fresh 1.2.3 && sed -n '1,/^provenance/p' "$T/tree/mise.lock" >"$T/twice" && cat "$T/twice" >>"$T/tree/mise.lock" && refused "two Linux entries" "mise.lock: 2 entries"
fresh 1.2.3 && lock 's|"platforms.windows-x64"|"platforms.linux-x64-musl"|' && refused "a second kind of Linux" "mise.lock: 2 entries"
for bad in 's|github.com/ArrushC/workstation/releases/download|github.com/someone/else/releases/download|' 's|^url = "https:|url = "http:|' \
  's|/ws-v1.2.3/|/ws-v1.2.2/|' 's|^url = .*|url = "https://example.org/ws"|' '/^url = /d' 's|musl.tar.gz"|musl.tar.gz?x"|'; do
  fresh 1.2.3 && lock "$bad" && refused "the URL: $bad" "mise.lock: the URL"
done
fresh 1.2.3 && lock 's|repos/ArrushC|repos/someone|' && refused "the asset is elsewhere" "mise.lock: the URL"
fresh 1.2.3 && lock '/^provenance/d' && refused "no provenance" "mise.lock: no attestation"
fresh 1.2.3 && lock 's|github-attestations|slsa|' && refused "another provenance" "mise.lock: no attestation"
for bad in '/^checksum/d' 's|sha256:|sha512:|' 's|^checksum = "sha256:..|checksum = "sha256:|'; do
  fresh 1.2.3 && lock "$bad" && refused "the checksum: $bad" "mise.lock: no SHA-256"
done

# What GitHub gives: no such tag, a tag of another kind, no archive, another one, not attested.
fresh 1.2.3 && rm "$T/tag" && refused "no such tag" "gh api failed" asked
fresh 1.2.3 && sed -i 's|"commit"|"tag"|' "$T/tag" && refused "a tag that names no commit" "the tag" asked
fresh 1.2.3 && sed -i 's|ws-v1.2.3|ws-v1.2.3-rc1|' "$T/tag" && refused "another tag's answer" "the tag" asked
fresh 1.2.3 && rm "$T/archive" && refused "no archive" "curl -fsSL failed" asked
fresh 1.2.3 && lock 's|^checksum = "sha256:....|checksum = "sha256:0000|' && refused "a wrong checksum" "the archive is sha256:" asked
fresh 1.2.3 && echo x >>"$T/archive" && refused "an altered archive" "the archive is sha256:" asked
fresh 1.2.3 && rm "$T/attested" && refused "no attestation" "gh attestation failed" asked
# An archive that is locked and attested, and holds something else.
packed() { # packed <name> <tar argument>...
  fresh 1.2.3
  tar -C "$T/in" -czf "$T/archive" "${@:2}"
  lock "s|^checksum = .*|checksum = \"sha256:$(sha256sum "$T/archive" | cut -d' ' -f1)\"|"
  refused "$1" "the archive holds" asked
}
echo more >"$T/in/more"
ln -s ws "$T/in/link"
packed "a second file in it" ws more
packed "ws twice in it" ws ws
packed "a link in it" --transform 's|link|ws|' link
packed "a path out of it" -P --transform 's|^ws|../ws|' ws

# A directory that is there already is never added to.
fresh 1.2.3 && mkdir "$T/out" && run
check "the directory is there: stops, and leaves it empty" is "$RC|$(ls "$T/out")|$(cat "$T/output")" "1||"

echo "test-ws-pinned-release: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
