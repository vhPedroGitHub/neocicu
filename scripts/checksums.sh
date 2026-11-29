#!/usr/bin/env bash
# Write a SHA-256 manifest for files: one "DIGEST  BASENAME" line per file,
# sorted by name. Output is compatible with `sha256sum --check` /
# `shasum -a 256 --check` when run from the directory containing the files.
#
# Usage: checksums.sh OUTPUT_MANIFEST FILE...
#
# The manifest itself is written atomically and is never included in the output.
set -euo pipefail

out=${1:?usage: checksums.sh OUTPUT_MANIFEST FILE...}
shift
if [ "$#" -eq 0 ]; then
  echo "error: no input files" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  hasher=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  hasher=(shasum -a 256)
else
  echo "error: need sha256sum or shasum" >&2
  exit 1
fi

out_dir=$(dirname "$out")
mkdir -p "$out_dir"
out_abs_dir=$(cd "$out_dir" && pwd)
out_abs="$out_abs_dir/$(basename "$out")"

tmp=$(mktemp "${TMPDIR:-/tmp}/neocicu-checksums.XXXXXXXXXX")
trap 'rm -f "$tmp"' EXIT

for f in "$@"; do
  if [ ! -f "$f" ]; then
    echo "error: not a file: $f" >&2
    exit 1
  fi
  # Skip the output manifest itself if it happens to match an input glob.
  if [ "$(cd "$(dirname "$f")" && pwd)/$(basename "$f")" = "$out_abs" ]; then
    continue
  fi
  f_dir=$(cd "$(dirname "$f")" && pwd)
  f_base=$(basename "$f")
  # Hash relative to the file's own directory; emit basename only so the
  # manifest is portable. Keep the platform's binary/text marker unchanged so
  # `sha256sum --check` re-checks in the correct mode.
  (cd "$f_dir" && "${hasher[@]}" "$f_base")
done | LC_ALL=C sort -k2 > "$tmp"

# Refuse to write an empty manifest.
test -s "$tmp"

# Atomic publish.
cp "$tmp" "$out_abs.tmp"
mv "$out_abs.tmp" "$out_abs"

echo "wrote $out_abs"
