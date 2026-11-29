#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/mock"
readelf_path=$(command -v readelf)
ln -s "$readelf_path" "$tmp/mock/readelf"
cat > "$tmp/mock/dpkg-deb" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
[[ "$1" == --root-owner-group && "$2" == --build ]]
control="$3/DEBIAN/control"
grep -Fq 'libc6 (>= 2.34)' "$control" || { echo "libc bound missing" >&2; exit 1; }
grep -Fq 'libgcc-s1 (>= 3.0)' "$control" || { echo "libgcc bound missing" >&2; exit 1; }
grep -Fq 'libgcc-s1 (>= 3.0), libvulkan1' "$control" || { echo "comma separator missing" >&2; exit 1; }
if grep -Fq 'libgcc-s1 (>= 3.0)libvulkan1' "$control"; then
  echo "error: dependency records were concatenated" >&2
  exit 1
fi
printf 'mock package\n' > "$4"
EOF
cat > "$tmp/mock/dpkg-shlibdeps" <<'EOF'
#!/usr/bin/env bash
echo "simulated shlibs derivation failure" >&2
exit 1
EOF
chmod +x "$tmp/mock/dpkg-deb" "$tmp/mock/dpkg-shlibdeps"
for name in neocicu neocicu-mcp neocicu-cli; do
  cp /bin/true "$tmp/bin/$name"
done

if PATH="$tmp/mock:$PATH" bash "$root/scripts/package-deb.sh" \
  v1.2.3 "$tmp/bin" "$tmp/out" >"$tmp/stdout" 2>"$tmp/stderr"; then
  echo "error: packaging succeeded despite dpkg-shlibdeps failure" >&2
  exit 1
fi
grep -q 'simulated shlibs derivation failure' "$tmp/stderr"
if compgen -G "$tmp/out/*.deb" >/dev/null; then
  echo "error: failed derivation left a .deb output" >&2
  exit 1
fi

cat > "$tmp/mock/dpkg-shlibdeps" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' 'shlibs:Depends=libc6 (>= 2.34), libgcc-s1 (>= 3.0)'
EOF
if ! PATH="$tmp/mock:$PATH" bash "$root/scripts/package-deb.sh" \
  v1.2.3 "$tmp/bin" "$tmp/out" >"$tmp/success.stdout" 2>"$tmp/success.stderr"; then
  cat "$tmp/success.stderr" >&2
  echo "error: packaging failed with realistic shlibs output" >&2
  exit 1
fi
test -s "$tmp/out/neocicu_1.2.3_amd64.deb"
