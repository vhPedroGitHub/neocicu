#!/usr/bin/env bash
# Require that a SHA-256 manifest lists EXACTLY the expected set of file names:
# no missing and no extra entries. Run before regenerating aggregate checksums.
#
# Usage: assert-checksum-file-set.sh DIRECTORY MANIFEST_BASENAME EXPECTED_NAME...
#
# Manifest line format (sha256sum/shasum): "DIGEST  NAME" or "DIGEST *NAME".
set -euo pipefail

dir=${1:?usage: assert-checksum-file-set.sh DIRECTORY MANIFEST_BASENAME EXPECTED_NAME...}
manifest=${2:?usage: assert-checksum-file-set.sh DIRECTORY MANIFEST_BASENAME EXPECTED_NAME...}
shift 2
if [ "$#" -eq 0 ]; then
  echo "error: no expected names given" >&2
  exit 1
fi

mf="$dir/$manifest"
if [ ! -s "$mf" ]; then
  echo "error: manifest missing or empty: $mf" >&2
  exit 1
fi

tmp_listed=$(mktemp "${TMPDIR:-/tmp}/neocicu-set-listed.XXXXXXXXXX")
tmp_want=$(mktemp "${TMPDIR:-/tmp}/neocicu-set-want.XXXXXXXXXX")
trap 'rm -f "$tmp_listed" "$tmp_want"' EXIT

# listed names: last field, strip leading '*' binary marker, trim trailing CR,
# drop blanks, de-duplicate, sort.
awk '{ name=$NF; sub(/^\*/,"",name); sub(/\r$/,"",name); if (name != "") print name }' \
  "$mf" | LC_ALL=C sort -u > "$tmp_listed"

printf '%s\n' "$@" | LC_ALL=C sort -u > "$tmp_want"

if ! diff -u "$tmp_want" "$tmp_listed"; then
  echo "error: $mf does not list exactly the expected file set" >&2
  echo "expected:" >&2
  sed 's/^/  /' "$tmp_want" >&2
  echo "listed:" >&2
  sed 's/^/  /' "$tmp_listed" >&2
  exit 1
fi

echo "exact file set ok: $mf"
