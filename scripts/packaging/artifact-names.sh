#!/usr/bin/env bash
# Populate package_names with the full manifest for one release matrix job.
package_artifact_names() {
  local tag=$1
  local platform=$2
  local base="neocicu-${tag}-${platform}"
  package_names=("${base}.tar.gz")
  case "$platform" in
    linux-x86_64)
      package_names+=("neocicu_${tag#v}_amd64.deb" "${base}.rpm" "${base}.AppImage")
      ;;
    windows-x86_64)
      package_names+=("${base}.zip" "${base}.msi" "${base}-setup.exe")
      ;;
    macos-aarch64)
      package_names+=("neocicu-${tag}-macos-universal.app.zip" "neocicu-${tag}-macos-universal.dmg")
      ;;
    macos-x86_64)
      ;;
    *)
      echo "error: unknown packaging platform: $platform" >&2
      return 1
      ;;
  esac
}
