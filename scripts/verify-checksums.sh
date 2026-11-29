#!/usr/bin/env bash
# Verify a SHA-256 manifest (as produced by checksums.sh, and compatible with
# `sha256sum` / `shasum -a 256` output) against files in DIRECTORY.
#
# Usage: verify-checksums.sh DIRECTORY MANIFEST_BASENAME
#
# Self-contained: recomputes digests with sha256sum (or shasum -a 256) and
# compares; does not rely on `sha256sum --check` marker handling. The emitted
# manifest remains `sha256sum --check` / `shasum -a 256 --check` compatible.
# Manifest line format: "DIGEST  NAME" or "DIGEST *NAME" (binary marker).
set -euo pipefail

dir=${1:?usage: verify-checksums.sh DIRECTORY MANIFEST_BASENAME}
manifest=${2:?usage: verify-checksums.sh DIRECTORY MANIFEST_BASENAME}

if command -v sha256sum >/dev/null 2>&1; then
  hasher=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  hasher=(shasum -a 256)
else
  echo "error: need sha256sum or shasum" >&2
  exit 1
fi

cd "$dir"
if [ ! -s "$manifest" ]; then
  echo "error: manifest missing or empty: $manifest" >&2
  exit 1
fi

fail=0
while IFS= read -r line || [ -n "$line" ]; do
  # skip blank lines
  [ -z "${line//[[:space:]]/}" ] && continue
  digest=${line%%[[:space:]]*}
  rest=${line#"$digest"}
  # trim leading whitespace, strip optional binary marker '*', trim trailing CR
  rest="${rest#"${rest%%[![:space:]]*}"}"
  name=${rest#\*}
  name=${name%$'\r'}
  if [ ! -f "$name" ]; then
    echo "missing: $name" >&2
    fail=1
    continue
  fi
  actual=$("${hasher[@]}" "$name")
  actual=${actual%%[[:space:]]*}
  if [ "$actual" != "$digest" ]; then
    echo "FAILED: $name" >&2
    fail=1
  else
    echo "$name: OK"
  fi
done < "$manifest"

if [ "$fail" -ne 0 ]; then
  echo "error: checksum verification failed for manifest $manifest" >&2
  exit 1
fi
