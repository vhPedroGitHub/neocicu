#!/usr/bin/env bash
# Build an UNSIGNED Linux amd64 Debian package (.deb) for Neocicu from prebuilt
# release binaries. No maintainer scripts. No signing/notarization. No system
# package installation; nothing is installed on the host.
#
# Usage: package-deb.sh TAG BIN_DIR OUT_DIR
#
#   TAG     release tag vX.Y.Z (deb Version = X.Y.Z); or any v-prefixed semver
#   BIN_DIR directory with built `neocicu`, `neocicu-mcp`, `neocicu-cli`
#   OUT_DIR output directory (created); `neocicu_X.Y.Z_amd64.deb` written inside
#
# Runtime dependencies:
#   `Depends` = baseline + `dpkg-shlibdeps`-derived output + known runtime libraries that
#   egui/wgpu/winit need at runtime (`dlopen`'d X11/Wayland/EGL/Vulkan/
#   `libxkbcommon`) and are NOT visible to `dpkg-shlibdeps`. Names are Debian package names and are VALIDATED on a
#   disposable runner (see .github/workflows/packaging-verify.yml: `apt-get
#   install` + `dpkg -V`); this script does not install anything.
#
# Requires Debian packaging tools (`dpkg-deb`, `dpkg-shlibdeps`) on the runner.
# Reusing reviewed ideas from
# `origin/feature/t-801-platform-packaging` `scripts/packaging/package.py`.
set -euo pipefail

tag=${1:?usage: package-deb.sh TAG BIN_DIR OUT_DIR}
bin_dir=${2:?usage: package-deb.sh TAG BIN_DIR OUT_DIR}
out_dir=${3:?usage: package-deb.sh TAG BIN_DIR OUT_DIR}

version=${tag#v}
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "error: tag must be vMAJOR.MINOR.PATCH, got '$tag'" >&2
  exit 1
fi

pkg=neocicu
arch=amd64
script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$script_dir/.." && pwd)
bin_dir=$(cd "$bin_dir" && pwd)
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

binaries=(neocicu neocicu-mcp neocicu-cli)

for tool in dpkg-deb dpkg-shlibdeps readelf; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: required packaging tool not found: $tool" >&2
    exit 1
  fi
done

stage=$(mktemp -d "${TMPDIR:-/tmp}/neocicu-deb.XXXXXXXXXX")
trap 'rm -rf "$stage"' EXIT

sysroot="$stage/root"
mkdir -p "$sysroot/usr/bin" "$sysroot/usr/share/doc/$pkg" "$sysroot/DEBIAN"

for b in "${binaries[@]}"; do
  src="$bin_dir/$b"
  if [ ! -f "$src" ] || [ ! -s "$src" ]; then
    echo "error: required binary missing or empty: $src" >&2
    exit 1
  fi
  cp "$src" "$sysroot/usr/bin/$b"
  chmod 0755 "$sysroot/usr/bin/$b"
  header=$(readelf -h "$sysroot/usr/bin/$b")
  if ! grep -q 'Class:.*ELF64' <<<"$header" ||
     ! grep -q 'Machine:.*Advanced Micro Devices X86-64' <<<"$header"; then
    echo "error: expected amd64 ELF binary: $src" >&2
    exit 1
  fi
done

cp "$root/LICENSE" "$root/README.md" "$sysroot/usr/share/doc/$pkg/"
# Keep docs non-executable.
chmod 0644 "$sysroot/usr/share/doc/$pkg/LICENSE" "$sysroot/usr/share/doc/$pkg/README.md"

# ---- derive runtime dependencies -------------------------------------------
# baseline: always-present ELF runtime (also in `ldd`/`readelf NEEDED` output).
split_deps() {
  printf '%s\n' "$1" | tr ',' '\n' \
    | sed 's/^[[:space:]]*//; s/[[:space:]]*$//' | sed '/^$/d'
}

mkdir -p "$stage/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: %s\n' \
  "$pkg" "$pkg" "$arch" > "$stage/debian/control"
shlibs_out=$(
  cd "$stage" &&
    dpkg-shlibdeps --ignore-missing-info -O -T/dev/null \
      "$sysroot/usr/bin/${binaries[0]}" \
      "$sysroot/usr/bin/${binaries[1]}" \
      "$sysroot/usr/bin/${binaries[2]}"
)
if [[ "$shlibs_out" != shlibs:Depends=* ]] || [[ -z "${shlibs_out#shlibs:Depends=}" ]]; then
  echo "error: dpkg-shlibdeps returned empty or invalid Depends output" >&2
  exit 1
fi
derived=${shlibs_out#shlibs:Depends=}

# known runtime libraries egui/wgpu/winit need at runtime (Debian names);
# not visible to `dpkg-shlibdeps`. Validated on disposable runner in CI.
runtime_extra=(
  libxkbcommon0 libxkbcommon-x11-0
  libx11-6 libx11-xcb1 libxcb1 libxext6 libxi6 libxcursor1 libxrandr2
  libwayland-client0 libwayland-egl1 libegl1 libvulkan1
)

deps=$(
  {
    printf '%s\n' libc6 libgcc-s1
    split_deps "$derived"
    printf '%s\n' "${runtime_extra[@]}"
  } | LC_ALL=C sort -u | LC_ALL=C paste -sd, - | sed 's/,/, /g'
)

# ---- control metadata -------------------------------------------------------
installed_size=$(du -sk "$sysroot" | awk '{print $1}')
{
  echo "Package: $pkg"
  echo "Version: $version"
  echo "Architecture: $arch"
  echo "Maintainer: Neocicu <vhPedroGitHub@users.noreply.github.com>"
  echo "Installed-Size: $installed_size"
  echo "Section: electronics"
  echo "Priority: optional"
  echo "Homepage: https://github.com/vhPedroGitHub/neocicu"
  echo "Depends: $deps"
  echo "Description: Cross-platform electronics design environment"
  echo " Neocicu: pure-Rust electronics design + simulation; ships the"
  echo " desktop app (neocicu), headless CLI (neocicu-cli) and MCP server"
  echo " (neocicu-mcp). Unsigned package; no maintainer scripts."
} > "$sysroot/DEBIAN/control"

# no maintainer scripts (postinst/preinst/postrm/prerm/conffiles) by design.

deb="$out_dir/${pkg}_${version}_${arch}.deb"
rm -f "$deb"

dpkg-deb --root-owner-group --build "$sysroot" "$deb" >/dev/null

test -s "$deb"
echo "built: $deb"
