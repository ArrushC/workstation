#!/usr/bin/env bash
# run.sh pilot | repeated <runner, from 1> | injected
#
# One runner's work (design.md, sections 4, 6 and 7). The programs are compared with the manifest
# before any is started; a wrong or missing one stops this at once (exit 3). Then each run is a
# test process of its own, started by its absolute path, with a time limit and its output in a
# file of its own: <place>.<version>.<kind>.out.txt, and what the test itself wrote down in
# <place>.<version>.<kind>.evidence.txt. It goes on after a failure. Exit 1 at the end: a control
# does not hold, or a case of E4 to E6 has no result. A natural run that is affected, or that has
# no result, is said here and judged by analyse.py; it makes no job red.
#
# From the environment, all absolute: GAP_PYTHON (the interpreter), GAP_MANIFEST and GAP_PREPARED
# (of manifest.py and prepare.sh), GAP_OUT (a new directory for everything written here).
case "${GAP_PYTHON:-}" in
/* | [A-Za-z]:[/\\]*) ;;
*)
  echo "run.sh: stopped: GAP_PYTHON is not set to an absolute path" >&2
  exit 64
  ;;
esac
set -uo pipefail

stop() {
  echo "run.sh: stopped: $*" >&2
  exit "${code:-64}"
}

[ -x "$GAP_PYTHON" ] || stop "GAP_PYTHON is no program: $GAP_PYTHON"
for name in GAP_MANIFEST GAP_PREPARED GAP_OUT; do
  case "${!name:-}" in
  /* | [A-Za-z]:[/\\]*) ;;
  *) stop "$name is not set to an absolute path" ;;
  esac
done
mode=${1:-} runner=${2:-}
case "$mode $runner" in
"pilot " | "injected ") ;;
"repeated "[1-9] | "repeated "[1-9][0-9]) ;;
*) stop "usage: run.sh pilot | repeated <runner, from 1> | injected" ;;
esac

# No program started from here on gets the kit's own variables.
python=$GAP_PYTHON manifest=$GAP_MANIFEST prepared=$GAP_PREPARED out=$GAP_OUT
for name in "${!GAP_@}" "${!WS_GAP_@}"; do unset "$name"; done
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)" || stop "where is this script?"
mkdir "$out" || stop "$out has to be new"

# The order of a runner's six runs, by (runner - 1) mod 8: section 4's table. n o are the raw
# runs, N O the recorded ones.
ORDER=(
  'now-raw old-raw now old old now' # 0: n o, N O O N
  'old-raw now-raw old now now old' # 1: o n, O N N O
  'now old old now old-raw now-raw' # 2: N O O N, o n
  'old now now old now-raw old-raw' # 3: O N N O, n o
  'now-raw old-raw old now now old' # 4: n o, O N N O
  'old-raw now-raw now old old now' # 5: o n, N O O N
  'now old old now now-raw old-raw' # 6: N O O N, n o
  'old now now old old-raw now-raw' # 7: O N N O, o n
)
# The test in each kind of run, and its time limit in seconds.
declare -A TEST=(
  ['recorded']=recorded_run
  ['raw']=t7_a_busy_writer_that_locks_starves_no_one_and_no_reader_sees_a_torn_file
  ['control_gap']=control_gap
  ['control_quiet']=control_quiet
)
declare -A LIMIT=(['recorded']=300 ['raw']=300 ['control_gap']=180 ['control_quiet']=180)
for case in e0 e1 e2 e3 e4 e5 e6; do
  TEST[$case]=$case
  LIMIT[$case]=120
done

# --- before anything is started -----------------------------------------------------------------

case "$(timeout --version 2>/dev/null)" in
*coreutils*) ;;
*) stop "there is no timeout of coreutils" ;;
esac
"$python" -I -B "$here/manifest.py" check "$manifest" --prepared "$prepared" \
  --patch "$here/recording.patch" --table "$out/programs.tsv" >"$out/manifest-check.txt" 2>&1
checked=$?
cat "$out/manifest-check.txt"
if [ "$checked" != 0 ]; then
  code=3 stop "control 4 or 5 does not hold: nothing was started"
fi
cp "$manifest" "$out/manifest.json" || stop "the manifest cannot be kept with what is written"
cp "$prepared" "$out/prepared.tsv" || stop "the commits and hashes cannot be kept either"
declare -A PROGRAM=() PLACE=()
while IFS=$'\t' read -r version role path cwd; do
  PROGRAM["$version.$role"]=$path
  PLACE["$version"]=$cwd
done <"$out/programs.tsv"

{
  printf 'mode\t%s\n' "$mode"
  printf 'runner\t%s\n' "${runner:-0}"
  printf 'image\t%s %s\n' "${ImageOS:-none}" "${ImageVersion:-none}"
  printf 'system\t%s\n' "$(uname -s)"
  printf 'processors\t%s\n' "$(nproc 2>/dev/null || echo unknown)"
  printf 'began\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
} >"$out/runner.tsv"
printf 'place\tversion\tkind\tstatus\tseconds\n' >"$out/runs.tsv"

bad=()
fails() {
  bad+=("$1")
  echo "  DOES NOT HOLD: $1"
}

# --- one run --------------------------------------------------------------------------------------

# has <file> <text>: a line that begins with the text. (An injected run's lines begin with
# INJECTED, and then with it.)
has() {
  [ -f "$1" ] && grep -q -E "^(INJECTED )?$2" "$1"
}

# one <place> <version> <kind>
one() {
  local place=$1 version=$2 kind=$3
  local program=${PROGRAM["$version.test"]} name=${TEST[$kind]} base="$1.$2.$3"
  local output="$out/$base.out.txt" evidence="$out/$base.evidence.txt" status began
  local -a with=()
  # (The raw program knows nothing of the kit: it is started as cargo would start it.)
  [ "$kind" = raw ] || with=(env "GAP_EVIDENCE=$evidence")
  began=$SECONDS
  (
    cd "${PLACE[$version]}" || exit 125
    "${with[@]}" timeout -k 10 "${LIMIT[$kind]}" \
      "$program" --exact "$name" --nocapture --test-threads=1
  ) >"$output" 2>&1 </dev/null
  status=$?
  printf '%s\t%s\t%s\t%s\t%s\n' "$place" "$version" "$kind" "$status" "$((SECONDS - began))" \
    >>"$out/runs.tsv"
  echo "$base: exit $status, $((SECONDS - began)) s"
  # The program's own frame (libtest's lines) too: every line of a run with an injection in it.
  case "$kind" in
  e[1-6])
    sed -e '/^INJECTED /!s/^/INJECTED /' "$output" >"$output.marked" && mv "$output.marked" "$output"
    ;;
  esac
  # Control 3, of every kind: the world refused to start something.
  if grep -q 'refused: ' "$output" && ! has "$evidence" 'gap-evidence: complete'; then
    fails "control 3: $base: $(grep -m 1 'refused: ' "$output")"
  fi
  if [ "$kind" != raw ] && has "$evidence" 'gap-evidence: complete' &&
    ! has "$evidence" 'gap-evidence: control-3 \{"holds":true'; then
    fails "control 3: $base"
  fi
  case "$kind" in
  recorded | raw) natural "$base" "$kind" "$status" "$output" "$evidence" ;;
  control_gap) held "$base" 1 "$status" "$evidence" ;;
  control_quiet) held "$base" 2 "$status" "$evidence" ;;
  e?) judged "$base" "$kind" "$status" "$evidence" ;;
  esac
}

# What a natural run came to, in a line. analyse.py judges it.
natural() {
  local base=$1 kind=$2 status=$3 output=$4 evidence=$5 said
  if [ "$kind" = raw ]; then
    said="$(grep -m 1 -E '^t-matrix: T7: [0-9]+ reads meanwhile' "$output")"
  else
    said="$(grep -m 1 -E '^gap-evidence: reads ' "$evidence" 2>/dev/null)"
    has "$evidence" 'gap-evidence: complete' || said=
  fi
  if [ -z "$said" ] || { [ "$status" != 0 ] && [ "$status" != 101 ]; }; then
    echo "  NO RESULT: $base (exit $status)"
    [ -z "${GITHUB_ACTIONS:-}" ] || echo "::warning::no result: $base (exit $status)"
  elif [ "$status" = 101 ]; then
    echo "  its own assertions failed: $said"
  else
    echo "  $said"
  fi
}

# held <run> <control's number> <status> <evidence>
held() {
  if [ "$3" != 0 ] || ! has "$4" "gap-evidence: control-$2 \\{\"holds\":true"; then
    fails "control $2: $1 (exit $3)"
  else
    echo "  control $2 holds"
  fi
}

# judged <run> <case> <status> <evidence>: a case of E. E0 to E3 have to hold. Of E4 to E6 only a
# result is asked for, whatever it is.
judged() {
  local name=${2^^} said
  has "$4" 'gap-evidence: control-6 \{"holds":true' || fails "control 6: $1"
  said="$(grep -m 1 -o -E "judgement $name: .*" "$4" 2>/dev/null)"
  echo "  ${said:-judgement $name: NO RESULT: it wrote none}"
  case "$2:$said" in
  e[0-3]:"judgement $name: HOLDS")
    [ "$3" = 0 ] || fails "$1 (exit $3)"
    ;;
  e[0-3]:*) fails "$1: a control of E" ;;
  *:"judgement $name: HOLDS" | *:"judgement $name: DOES NOT HOLD"*)
    [ "$3" = 0 ] || fails "$1: it ended with $3"
    ;;
  *) fails "$1: no result" ;;
  esac
}

# --- what is run ----------------------------------------------------------------------------------

# The first two controls, with both versions, in the order of the row's recorded runs.
controls() {
  local version
  local -a versions=(now old)
  case " $1 " in *' old now now old '*) versions=(old now) ;; esac
  for version in "${versions[@]}"; do
    one control-1 "$version" control_gap
    one control-2 "$version" control_quiet
  done
}

# A row's six runs, in its order.
six() {
  local version place=0
  for version in $1; do
    place=$((place + 1))
    case "$version" in
    *-raw) one "place-$place" "$version" raw ;;
    *) one "place-$place" "$version" recorded ;;
    esac
  done
}

# e <pass> <version> <version>: every case, with both.
e() {
  local pass=$1 case version
  shift
  for case in e0 e1 e2 e3 e4 e5 e6; do
    for version in "$@"; do
      one "e-$pass" "$version" "$case"
    done
  done
}

case "$mode" in
pilot)
  controls "${ORDER[0]}"
  e 1 now old
  six "${ORDER[0]}"
  ;;
repeated)
  row=${ORDER[$(((runner - 1) % 8))]}
  echo "runner $runner: $row"
  controls "$row"
  six "$row"
  ;;
injected)
  e 1 now old
  e 2 old now
  ;;
esac

printf 'ended\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >>"$out/runner.tsv"
printf '%s\n' "${bad[@]:-none}" >"$out/does-not-hold.txt"
echo
if [ ${#bad[@]} != 0 ]; then
  echo "run.sh: ${#bad[@]} that do not hold:"
  printf '  %s\n' "${bad[@]}"
  exit 1
fi
echo "run.sh: every control holds, and every case of E has a result"
