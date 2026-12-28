#!/usr/bin/env bash
# image.sh <el8|el9> <new directory> <new directory for the record>: the pinned image, and nothing
# else. It counts only if the publisher's manifest is signed by the pinned key, if that manifest
# has the pinned sum for the pinned name, and if the bytes that came have that sum.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/pins.env"
which=$1 into=$2 record=$3
pin() { local name="${which}_$1" && printf '%s' "${!name:?no such pin: $name}"; }
image=$(pin IMAGE) from=$(pin IMAGES) sum=$(pin SHA256) key=$(pin KEY) fingerprint=$(pin FINGERPRINT)
mkdir "$into" "$record"
# (No redirection is followed: the addresses are the pinned ones, or there is nothing.)
fetch() { curl --fail --silent --show-error --proto '=https' --tlsv1.2 --retry 3 --max-time "$3" --output "$2" "$1"; }
fetch "$from/CHECKSUM" "$record/CHECKSUM" 60
fetch "$from/CHECKSUM.asc" "$record/CHECKSUM.asc" 60
fetch "$key" "$record/key.asc" 60

ring=$(mktemp -d)
gpg --homedir "$ring" --batch --quiet --import "$record/key.asc"
status=0
said=$(gpg --homedir "$ring" --batch --status-fd 1 --verify "$record/CHECKSUM.asc" "$record/CHECKSUM" 2>"$record/gpg.txt") || status=$?
printf '%s\n' "$said" >>"$record/gpg.txt"
mapfile -t valid < <(awk '$2 == "VALIDSIG" {print $3, $NF}' <<<"$said")
[[ $status = 0 && ${#valid[@]} = 1 && ${valid[0]} = "$fingerprint $fingerprint" ]] || {
  echo "the manifest is not signed by $fingerprint alone (gpg: $status; ${valid[*]:-no valid signature})"
  exit 1
}
if grep -qE '^\[GNUPG:\] (BADSIG|ERRSIG|EXPSIG|EXPKEYSIG|REVKEYSIG)' <<<"$said"; then
  echo "gpg says something against the signature"
  exit 1
fi
mapfile -t lines < <(awk -v name="$image" '$2 == name || $2 == "*" name {print $1}' "$record/CHECKSUM")
[[ ${#lines[@]} = 1 && ${lines[0]} = "$sum" ]] || {
  echo "the manifest does not have the pinned sum for $image: ${lines[*]:-not there}"
  exit 1
}
fetch "$from/$image" "$into/image.qcow2" 1200
printf '%s  %s\n' "$sum" "$into/image.qcow2" | sha256sum --check --strict -
{
  printf 'image\t%s/%s\n' "$from" "$image"
  printf 'image sha256\t%s\n' "$sum"
  printf 'image bytes\t%s\n' "$(stat -c %s "$into/image.qcow2")"
  printf 'manifest\t%s/CHECKSUM\t%s\n' "$from" "$(sha256sum <"$record/CHECKSUM" | cut -d' ' -f1)"
  printf 'signature\t%s/CHECKSUM.asc\t%s\n' "$from" "$(sha256sum <"$record/CHECKSUM.asc" | cut -d' ' -f1)"
  printf 'key file\t%s\t%s\n' "$key" "$(sha256sum <"$record/key.asc" | cut -d' ' -f1)"
  printf 'signed by\t%s\n' "$fingerprint"
  printf 'signed on\t%s\n' "$(awk '$2 == "VALIDSIG" {print $4}' <<<"$said")"
} | tee "$record/image.tsv"
