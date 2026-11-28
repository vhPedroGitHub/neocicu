#!/usr/bin/env bash
# Run from the workspace root. Requires cargo-cyclonedx and jq.
set -euo pipefail

destination=$(realpath -m "${1:?usage: generate-sbom.sh OUTPUT_DIRECTORY}")
scratch=$(mktemp -d)
# cargo-cyclonedx writes next to each manifest. Use a unique filename and clean up on exit.
filename="neocicu-sbom-${scratch##*.}"
declare -a generated=()
cleanup() {
  if (( ${#generated[@]} )); then
    rm -f -- "${generated[@]}"
  fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT

cargo metadata --locked --all-features --format-version 1 > "$scratch/metadata.json"
jq -er '
  .workspace_members as $members
  | .packages[] | select(.id as $id | $members | index($id))
  | [.name, .manifest_path] | @tsv
' "$scratch/metadata.json" > "$scratch/workspace.tsv"
while IFS=$'\t' read -r name manifest; do
  generated+=("${manifest%/*}/$filename.json")
done < "$scratch/workspace.tsv"

cp Cargo.lock "$scratch/Cargo.lock"
CARGO_NET_OFFLINE=true cargo cyclonedx --all --all-features --target all \
  --format json --spec-version 1.5 --override-filename "$filename"
cmp Cargo.lock "$scratch/Cargo.lock"

mkdir "$scratch/boms"
while IFS=$'\t' read -r name manifest; do
  bom="${manifest%/*}/$filename.json"
  jq -e --arg name "$name" '
    .bomFormat == "CycloneDX" and .specVersion == "1.5" and .metadata.component.name == $name
  ' "$bom" > /dev/null
  cp "$bom" "$scratch/boms/$name.cdx.json"
done < "$scratch/workspace.tsv"

mkdir -p "$destination"
tar -C "$scratch/boms" -czf "$scratch/neocicu-rust-sbom.tar.gz" .
mv "$scratch/neocicu-rust-sbom.tar.gz" "$destination/"
