#!/usr/bin/env bash
# Install verified upstream Linux x86-64 release binaries into the given directory.
set -euo pipefail

destination=$(realpath -m "${1:?usage: install-supply-chain-tools.sh BIN_DIRECTORY}")
mkdir -p "$destination"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

install_tool() {
  local binary=$1 release=$2 archive=$3 digest=$4
  local unpack
  unpack=$(mktemp -d "$scratch/unpack.XXXXXX")
  curl --fail --silent --show-error --location --retry 3 \
    "https://github.com/$release/$archive" -o "$scratch/$archive"
  (cd "$scratch" && printf '%s  %s\n' "$digest" "$archive" | sha256sum --check)
  tar -xf "$scratch/$archive" -C "$unpack"
  local executable
  executable=$(find "$unpack" -type f -name "$binary")
  install -m 0755 "$executable" "$destination/$binary"
}

install_tool cargo-audit rustsec/rustsec/releases/download/cargo-audit/v0.23.0 \
  cargo-audit-x86_64-unknown-linux-musl-v0.23.0.tgz \
  4f01c74ed84b2dffd0b1d37012a62cdf2a92c96e25bdf8eec7fcc0d4d3eb7811
install_tool cargo-deny EmbarkStudios/cargo-deny/releases/download/0.22.2 \
  cargo-deny-0.22.2-x86_64-unknown-linux-musl.tar.gz \
  9f831cfb5d03a5093c0810091a7bd3b5e4724a1288cbe5718d8ce8cef2590adf
install_tool cargo-cyclonedx CycloneDX/cyclonedx-rust-cargo/releases/download/cargo-cyclonedx-0.5.10 \
  cargo-cyclonedx-x86_64-unknown-linux-musl.tar.xz \
  528be9dd99ae522c3ee14fb881fd0cbf51767e8f12b74248f437e6a66b1a3c1b
install_tool gitleaks gitleaks/gitleaks/releases/download/v8.30.1 \
  gitleaks_8.30.1_linux_x64.tar.gz \
  551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
