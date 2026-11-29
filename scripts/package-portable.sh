#!/usr/bin/env bash
# Build portable release archive(s) for one platform from prebuilt binaries.
#
# Usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR
#
#   TAG     release tag, e.g. v0.1.5
#   NAME    platform key, e.g. linux-x86_64
#   TARGET  rust target triple, e.g. x86_64-unknown-linux-gnu
#   OS      runner OS, e.g. ubuntu-latest / windows-latest / macos-latest
#   BIN_DIR directory containing built binaries (neocicu, neocicu-mcp, neocicu-cli)
#   OUT_DIR output directory (created); archives are written inside it
#
# Outputs (OUT_DIR), payload dir name is "neocicu-TAG-NAME":
#   neocicu-TAG-NAME.tar.gz   portable archive (all platforms)
#   neocicu-TAG-NAME.zip      portable zip (Windows only)
#
# Archive contents: neocicu[.exe], neocicu-mcp[.exe], neocicu-cli[.exe],
# LICENSE, README.md. No signing; packaging only.
#
# Re-running is idempotent: stale outputs are removed and recreated.
set -euo pipefail

tag=${1:?usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR}
name=${2:?usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR}
target=${3:?usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR}
os=${4:?usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR}
bin_dir=${5:?usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR}
out_dir=${6:?usage: package-portable.sh TAG NAME TARGET OS BIN_DIR OUT_DIR}

# Script lives in scripts/; repo root is its parent.
script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$script_dir/.." && pwd)

is_windows=0
case "$os" in *windows* | *Windows* | *WINDOWS*) is_windows=1 ;; esac
case "$target" in *windows*) is_windows=1 ;; esac

ext=""
if [ "$is_windows" -eq 1 ]; then ext=".exe"; fi

# Canonicalize paths to absolute so subshell `cd` operations stay correct.
bin_dir=$(cd "$bin_dir" && pwd)
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

pkg="neocicu-${tag}-${name}"
stage=$(mktemp -d "${TMPDIR:-/tmp}/neocicu-package.XXXXXXXXXX")
cleanup() { rm -rf "$stage"; }
trap cleanup EXIT

dest="$stage/$pkg"
mkdir -p "$dest"

# Required payloads; fail hard if a binary is missing or empty.
binaries=(neocicu neocicu-mcp neocicu-cli)
for b in "${binaries[@]}"; do
  src="$bin_dir/$b$ext"
  if [ ! -f "$src" ] || [ ! -s "$src" ]; then
    echo "error: required binary missing or empty: $src" >&2
    exit 1
  fi
  cp "$src" "$dest/"
done

cp "$root/LICENSE" "$root/README.md" "$dest/"

tar_out="$out_dir/$pkg.tar.gz"
zip_out="$out_dir/$pkg.zip"

# Idempotent: drop any stale outputs before rebuilding.
rm -f "$tar_out" "$zip_out"

# macOS: don't emit AppleDouble (._*) companion files in archives.
export COPYFILE_DISABLE=1

if tar --version 2>/dev/null | grep -qi 'gnu tar'; then
  # Reproducible metadata where GNU tar is available.
  tar -C "$stage" --sort=name --mtime='@0' --owner=0 --group=0 --numeric-owner \
    --format=gnu -czf "$tar_out" "$pkg"
else
  tar -C "$stage" -czf "$tar_out" "$pkg"
fi

# Verify the archive is readable and non-empty.
test -s "$tar_out"
tar -tzf "$tar_out" >/dev/null

if [ "$is_windows" -eq 1 ]; then
  # Portable zip for Windows. Prefer 7-Zip, then Info-ZIP, then PowerShell.
  # PowerShell needs native Windows paths, so convert via cygpath when present.
  win_dest=$dest
  win_out=$zip_out
  if command -v cygpath >/dev/null 2>&1; then
    win_dest=$(cygpath -w "$dest")
    win_out=$(cygpath -w "$zip_out")
  fi
  if command -v 7z >/dev/null 2>&1; then
    (cd "$stage" && 7z a -tzip -mx=5 "$zip_out" "$pkg" >/dev/null)
  elif command -v zip >/dev/null 2>&1; then
    (cd "$stage" && zip -q -r "$zip_out" "$pkg")
  elif command -v pwsh >/dev/null 2>&1; then
    pwsh -NoProfile -Command \
      "Compress-Archive -Path '$win_dest' -DestinationPath '$win_out' -Force"
  elif command -v powershell >/dev/null 2>&1; then
    powershell -NoProfile -Command \
      "Compress-Archive -Path '$win_dest' -DestinationPath '$win_out' -Force"
  else
    echo "error: no zip tool found (need 7z, zip, pwsh, or powershell)" >&2
    exit 1
  fi
  test -s "$zip_out"
  # Validate ZIP integrity, not just existence.
  "$script_dir/verify-zip.sh" "$zip_out"
fi

echo "packaged: $tar_out"
if [ "$is_windows" -eq 1 ]; then echo "packaged: $zip_out"; fi
