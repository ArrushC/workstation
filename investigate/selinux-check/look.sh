#!/usr/bin/env bash
# look.sh <record>: only files that are known by their names, none of them a key, an image or large.
# Then their sums.
set -euo pipefail
cd "$1"
bad=0
while IFS= read -r -d '' file; do
  case ${file#./} in
  sums.txt | rustc.txt | runner.tsv | vm.tsv | cloud-init.txt | cleanup.txt | image/CHECKSUM | image/CHECKSUM.asc | image/key.asc | image/gpg.txt | image/image.tsv) ;;
  ordinary/* | no-comparison/*)
    case ${file##*/} in
    mountinfo | sums.txt | version.txt | facts-before.tsv | facts-after.tsv | result.txt | status.txt | labels.txt | run.tar | judged.txt) ;;
    *) echo "not a name that is known: $file" && bad=1 ;;
    esac
    ;;
  *) echo "not a name that is known: $file" && bad=1 ;;
  esac
  if grep -aqE 'PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{20}|github_pat_|AUTHORIZATION: ' "$file"; then echo "a key or a token: $file" && bad=1; fi
  [ "$(stat -c %s "$file")" -lt 20000000 ] || { echo "too large: $file" && bad=1; }
done < <(find . -type f -print0)
[ -z "$(find . ! -type f ! -type d -print)" ] || { echo "not a plain file" && bad=1; }
[ "$bad" = 0 ] || exit 1
find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum >SHA256SUMS
cat SHA256SUMS
