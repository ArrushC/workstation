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
  echo "no python with tomllib (3.11+): skipped (CI fails without one)"
  [ -z "${CI:-}" ]
  exit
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
attestation) [ -f "$T/attested" ] && echo "$(<"$T/attested")" ;;
esac
SH
chmod +x "$T/bin/curl" "$T/bin/gh"

sum() { sha256sum "$T/archive" | cut -d' ' -f1; }
# attest <asset>: an attestation of the archive under that name, beside another one.
attest() {
  echo "[{\"verificationResult\":{\"statement\":{\"subject\":[{\"name\":\"other.zip\",\"digest\":{\"sha256\":\"0\"}},{\"name\":\"$1\",\"digest\":{\"sha256\":\"$(sum)\"}}]}}}]" >"$T/attested"
}
# fresh <version>: a checkout that pins it as ws-pin.sh writes it, and a release to match.
fresh() {
  rm -rf "$T/tree" "$T/out" "$T/asked" "$T/started" "$T/tmp"
  mkdir "$T/tree" "$T/tmp"
  tar -C "$T/in" -czf "$T/archive" ws
  local asset="ws-$1-x86_64-unknown-linux-musl.tar.gz"
  cat >"$T/tree/config.toml" <<TOML
[tools]
$TOOL = { version = "$1", version_prefix = "ws-v", platforms = { linux-x64 = { asset_pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "ws-{{version}}-x86_64-pc-windows-msvc.zip" } } }
fzf = "0.75.0"
TOML
  cat >"$T/tree/mise.lock" <<TOML
[[tools.$TOOL]]
version = "$1"
backend = "github:ArrushC/workstation"
specifiers = ["$1"]

[tools.$TOOL.options]
asset_pattern = "ws-{{ version }}-x86_64-unknown-linux-musl.tar.gz"
version_prefix = "ws-v"

[tools.$TOOL."platforms.linux-x64"]
checksum = "sha256:$(sum)"
url = "https://github.com/ArrushC/workstation/releases/download/ws-v$1/$asset"
url_api = "https://api.github.com/repos/ArrushC/workstation/releases/assets/12345"
provenance = "github-attestations"

[[tools.$TOOL]]
version = "$1"
backend = "github:ArrushC/workstation"

[tools.$TOOL."platforms.windows-x64"]
checksum = "sha256:$(sum)"
TOML
  echo "{\"ref\":\"refs/tags/ws-v$1\",\"object\":{\"type\":\"commit\",\"sha\":\"$COMMIT\"}}" >"$T/tag"
  attest "$asset"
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
# bad <name> <words of the reason> <command>...: a good checkout and release of 1.2.3, with that done
# to it, are refused for that reason: exit 1 and one line (a second one, out of a pull request's own
# lock, could be a command to the runner), nothing handed over, nothing started, and (but for what is
# asked of GitHub, below) neither curl nor gh so much as asked. A command that did nothing leaves
# them good, and shows.
asked=no
bad() {
  fresh 1.2.3
  "${@:3}"
  run
  check "$1: refused" is "$RC" 1
  check "$1: says why" grep -q "^ws-pinned-release: refused: .*$2" <<<"$OUT"
  check "$1: in one line" is "$(wc -l <<<"$OUT")" 1
  check "$1: hands nothing over" test ! -e "$T/out" -a ! -s "$T/output"
  check "$1: starts nothing" test ! -e "$T/started"
  [ "$asked" = yes ] || check "$1: asks nobody" test ! -e "$T/asked"
}
config() { sed -i "$1" "$T/tree/config.toml"; }
lock() { sed -i "$1" "$T/tree/mise.lock"; }
add() { mkdir -p "$T/tree/conf.d" && printf '%b\n' "$2" >>"$T/tree/$1"; }

# What is pinned is what comes: a version of today's, the next, and one that nobody has made.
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
gh attestation verify $a --repo ArrushC/workstation --cert-identity https://github.com/ArrushC/workstation/.github/workflows/ws-release.yml@refs/heads/main --source-ref refs/heads/main --source-digest $COMMIT --deny-self-hosted-runners --format json"
done
# A lock without the fields that not every mise writes: they are held to the pin where they stand.
fresh 1.2.3
lock '/^specifiers/d; /^url_api/d; /options\]$/,/^version_prefix/d'
run
check "a lock with less in it: taken" is "$RC|$(cat "$T/output")|$(grep -c 'options\|url_api\|specifiers' "$T/tree/mise.lock")" \
  "0|says=ws 1.2.3 (${COMMIT:0:12})|0"

# The pin: missing, malformed, ambiguous.
other="names ArrushC/workstation in another place"
bad "no pin" "config.toml: no pin" config '/workstation/d'
bad "no config" "config.toml: no pin" rm "$T/tree/config.toml"
bad "no lock" "mise.lock: no entries" rm "$T/tree/mise.lock"
for f in config.linux.toml mise.toml .mise.toml conf.d/x.toml conf.d/config.toml mise.linux.lock; do
  bad "a second pin in $f" "$other" add "$f" "[tools]\n$TOOL = \"1.2.4\""
done
moved() { mkdir "$T/tree/conf.d" && mv "$T/tree/config.toml" "$T/tree/conf.d/"; }
bad "the pin in conf.d alone" "$other" moved
bad "another spelling" "$other" add config.toml '"ubi:arrushc/Workstation" = "1.2.3"'
bad "an alias" "$other" add config.toml "ws = \"1.2.4\"\n[tool_alias]\nws = $TOOL"
bad "pinned twice" TOMLDecodeError add config.toml "$TOOL = \"1.2.3\""
bad "a broken lock" TOMLDecodeError add mise.lock '[['
bad "a link to nothing" FileNotFoundError ln -s nowhere "$T/tree/config.local.toml"
for v in latest 1.2 1.2.3-rc1 v1.2.3 1.2.03 '1.2.3\\n' ../1.2.3 '１.2.3' ''; do
  bad "version '$v'" "config.toml: no plain version" config "s|version = \"1.2.3\"|version = \"$v\"|"
done
bad "two versions" "config.toml: no pin" config 's|= { version = "1.2.3".*|= ["1.2.3", "1.2.2"]|'
for s in 's|"ws-v"|"v"|' 's|-linux-musl|-linux-gnu|' 's|windows-x64|linux-arm64|' 's|musl.tar.gz"|&, url = "https://example.org/ws"|' \
  's|version_prefix|url = "https://example.org/ws", &|'; do
  bad "the config: $s" "config.toml: the pin is not as" config "$s"
done

# The lock: not this version, not one Linux entry, not this release.
bad "the config moved on alone" "mise.lock: another version" config 's|"1.2.3"|"1.2.4"|'
bad "the lock's Linux entry is older" "mise.lock: another version" lock '1,/^version/s|1.2.3|1.2.2|'
bad "the lock's Windows entry is older" "mise.lock: another version" lock "/^provenance/,\$s|1.2.3|1.2.2|"
bad "locked for another wish" "mise.lock: another version" lock 's|^specifiers = .*|specifiers = ["latest"]|'
bad "another backend" "mise.lock: another version" lock '1,/^backend/s|^backend = .*|backend = "github:someone/else"|'
bad "another asset" "mise.lock: another tag or asset" lock 's|^asset_pattern = .*|asset_pattern = "other"|'
bad "another tag" "mise.lock: another tag or asset" lock 's|^version_prefix = .*|version_prefix = "v"|'
bad "no Linux entry" "mise.lock: 0 entries" lock 's|"platforms.linux-x64"|"platforms.linux-arm64"|'
bad "two Linux entries" "mise.lock: 2 entries" lock 's|platforms.windows-x64|platforms.linux-x64|'
bad "a second kind of Linux" "mise.lock: 2 entries" lock 's|platforms.windows-x64|platforms.linux-x64-musl|'
for s in 's|com/ArrushC|com/someone|' 's|"https:|"http:|' 's|/ws-v1.2.3/|/ws-v1.2.2/|' 's|"https.*"|"https://example.org/ws"|' 's|gz"|gz?x"|' d; do
  bad "the URL: $s" "mise.lock: the URL is not" lock "/^url = /$s"
done
bad "another repository's asset" "mise.lock: the asset is not" lock 's|repos/ArrushC|repos/someone|'
bad "an asset that is no number" "mise.lock: the asset is not" lock 's|assets/12345|assets/12345/../1|'
bad "an asset with a command to the runner" "mise.lock: the asset is not" lock 's|assets/12345|&\\n::error::x|'
bad "no provenance" "mise.lock: no attestation" lock '/^provenance/d'
bad "another provenance" "mise.lock: no attestation" lock 's|github-attestations|slsa|'
for s in d 's|sha256:|sha512:|' 's|"sha256:..|"sha256:|'; do
  bad "the checksum: $s" "mise.lock: no SHA-256" lock "/^checksum/$s"
done

# What GitHub gives: no such tag, one that names no commit, no archive, another one, not attested.
asked=yes
linux=ws-1.2.3-x86_64-unknown-linux-musl.tar.gz
bad "no such tag" "gh api failed" rm "$T/tag"
bad "a tag of another kind" "the tag ws-v1.2.3 names no commit" sed -i 's|"commit"|"tag"|' "$T/tag"
bad "a tag's commit that is none" "the tag ws-v1.2.3 names no commit" sed -i "s|$COMMIT|main|" "$T/tag"
bad "another tag's answer" "the tag ws-v1.2.3 names no commit" sed -i 's|ws-v1.2.3|ws-v1.2.3-rc1|' "$T/tag"
bad "no answer that is one" JSONDecodeError sed -i 's|^|<|' "$T/tag"
bad "no archive" "curl -fsSL failed" rm "$T/archive"
bad "a wrong checksum" "the archive is sha256:" lock "s|\"sha256:.*|\"sha256:$(printf '%064d' 0)\"|"
bad "an altered archive" "the archive is sha256:" cp "$T/bin/curl" "$T/archive"
bad "not attested" "gh attestation failed" rm "$T/attested"
bad "attested under another version's name" "the attestation is not for" attest ws-1.2.2-x86_64-unknown-linux-musl.tar.gz
bad "attested by name alone" "the attestation is not for" sed -i 's|"sha256":"|&0|g' "$T/attested"
bad "attested, for nothing" "the attestation is not for" sed -i 's|.*|[]|' "$T/attested"
# This checkout's own pin is one that it reads: only the made-up archive is wrong for it.
own() {
  cp "$ROOT"/config*.toml "$ROOT"/mise*.lock "$T/tree/"
  v="$(sed -n "s|^$TOOL = { version = \"\\([^\"]*\\)\".*|\\1|p" "$ROOT/config.toml")"
  sed -i "s|ws-v1.2.3|ws-v$v|" "$T/tag"
}
bad "this checkout's pin, and another archive" "the archive is sha256:" own
# Locked and attested, and it holds something else than one file, ws.
holds() {
  tar -C "$T/in" -czf "$T/archive" "$@"
  agreed
}
agreed() {
  lock "s|^checksum = .*|checksum = \"sha256:$(sum)\"|"
  attest "$linux"
}
torn() {
  "$@"
  agreed
}
echo more >"$T/in/more"
ln -s ws "$T/in/link"
bad "a second file in it" "the archive holds" holds ws more
bad "ws twice in it" "the archive holds" holds ws ws
bad "a link in it" "the archive holds" holds --transform 's|link|ws|' link
bad "a path out of it" "the archive holds" holds -P --transform 's|^ws|../ws|' ws
bad "no archive at all" ReadError torn cp "$T/in/more" "$T/archive"
bad "half an archive" EOFError torn truncate -s 60 "$T/archive"

# A directory that is there already is never added to.
fresh 1.2.3
mkdir "$T/out"
run
check "the directory is there: stops, and leaves it empty" is "$RC|$(ls "$T/out")|$(cat "$T/output")" "1||"

echo "test-ws-pinned-release: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
