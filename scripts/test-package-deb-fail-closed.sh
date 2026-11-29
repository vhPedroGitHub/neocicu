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
exit 0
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
