#!/usr/bin/env bash
# Validate ZIP archive integrity (not just existence/non-empty).
#
# Usage: verify-zip.sh ARCHIVE.zip
#
# Prefers 7-Zip (`7z t`), then Info-ZIP `unzip -t`, then `zip -T`, then a
# PowerShell System.IO.Compression fallback. 7-Zip / unzip verify CRCs;
# the PowerShell last resort only confirms the archive can be opened.
set -euo pipefail

file=${1:?usage: verify-zip.sh ARCHIVE.zip}

if [ ! -f "$file" ]; then
  echo "error: not a file: $file" >&2
  exit 1
fi
if [ ! -s "$file" ]; then
  echo "error: empty file: $file" >&2
  exit 1
fi

abs_dir=$(cd "$(dirname "$file")" && pwd)
abs="$abs_dir/$(basename "$file")"

if command -v 7z >/dev/null 2>&1; then
  7z t "$abs" >/dev/null
elif command -v unzip >/dev/null 2>&1; then
  unzip -t "$abs" >/dev/null
elif command -v zip >/dev/null 2>&1; then
  zip -T "$abs" >/dev/null
elif command -v pwsh >/dev/null 2>&1 || command -v powershell >/dev/null 2>&1; then
  win=$abs
  if command -v cygpath >/dev/null 2>&1; then win=$(cygpath -w "$abs"); fi
  if command -v pwsh >/dev/null 2>&1; then psh=pwsh; else psh=powershell; fi
  "$psh" -NoProfile -Command \
    "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::OpenRead('$win').Dispose()"
else
  echo "error: no zip verification tool (need 7z, unzip, zip, pwsh, or powershell)" >&2
  exit 1
fi

echo "zip integrity ok: $abs"
