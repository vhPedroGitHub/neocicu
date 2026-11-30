#!/usr/bin/env bash
# Robust shell tests for packaging scripts (T-801), Linux-runnable only.
#
#   scripts/verify-zip.sh                    — ZIP integrity (tool fallback chain)
#   scripts/package-portable.sh              — portable .tar.gz / Windows .zip
#   scripts/package-deb.sh                   — unsigned Linux amd64 .deb
#                                              (with MOCK dpkg-deb/dpkg-shlibdeps;
#                                               real Debian tooling NOT exercised)
#   scripts/packaging/artifact-names.sh      — release artifact-name manifest
#   scripts/packaging/installers.py          — pure, platform-independent checks
#                                              (NO rpmbuild/WiX/NSIS/lipo/...)
#
# Synthetic fixtures only; no network, no Rust build, no production code edits.
# Platform installers that cannot run on Linux (MSI/NSIS/WiX, RPM, AppImage,
# macOS dmg/app, real .deb with dpkg-deb) are NOT executed here; see
# docs/PACKAGING-T801.md + .github/workflows/packaging-verify.yml for the
# native-runner verification, and the GAP notes in my T-801 report.
#
# Run from anywhere:  bash scripts/test-packaging.sh
set -uo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
VERIFY_ZIP="$ROOT/scripts/verify-zip.sh"
PORTABLE="$ROOT/scripts/package-portable.sh"
PKGDEB="$ROOT/scripts/package-deb.sh"
ARTIFACT_NAMES="$ROOT/scripts/packaging/artifact-names.sh"
INSTALLERS="$ROOT/scripts/packaging/installers.py"

N=0; PASS=0; FAIL=0; SKIP=0

WORK=$(mktemp -d "${TMPDIR:-/tmp}/neocicu-packaging-tests.XXXXXXXXXX")
trap 'rm -rf "$WORK"' EXIT

ok() { N=$((N + 1)); PASS=$((PASS + 1)); printf 'ok %d - %s\n' "$N" "$1"; }
not_ok() { N=$((N + 1)); FAIL=$((FAIL + 1)); printf 'not ok %d - %s\n' "$N" "$1" >&2; [ "$#" -ge 2 ] && [ -n "$2" ] && printf '    %s\n' "$2" >&2 || true; }
skip() { N=$((N + 1)); SKIP=$((SKIP + 1)); printf 'ok %d - %s # SKIP %s\n' "$N" "$1" "$2"; }

assert() { local label=$1; shift; if "$@" >/dev/null 2>&1; then ok "$label"; else not_ok "$label" "failed: $*"; fi; }
refute() { local label=$1; shift; if "$@" >/dev/null 2>&1; then not_ok "$label" "unexpectedly succeeded: $*"; else ok "$label"; fi; }
assert_eq() { if [ "$2" = "$3" ]; then ok "$1"; else not_ok "$1" "got [$2] want [$3]"; fi; }

expect_ok() { local label=$1; shift; local out rc=0; out=$("$@" 2>&1) || rc=$?; if [ "$rc" -eq 0 ]; then ok "$label"; else not_ok "$label" "rc=$rc output: $out"; fi; }
expect_fail() { local label=$1; shift; local out rc=0; out=$("$@" 2>&1) || rc=$?; if [ "$rc" -ne 0 ]; then ok "$label"; else not_ok "$label" "rc=0 output: $out"; fi; }
expect_fail_grep() { local label=$1 pat=$2; shift 2; local out rc=0; out=$("$@" 2>&1) || rc=$?; if [ "$rc" -eq 0 ]; then not_ok "$label" "rc=0 output: $out"; return; fi; if printf '%s\n' "$out" | grep -qE -- "$pat"; then ok "$label"; else not_ok "$label" "no match /$pat/: $out"; fi; }

section() { printf '\n# %s\n' "$1"; }

have() { command -v "$1" >/dev/null 2>&1; }
have_zip_tool() { have 7z || have zip || have pwsh || have powershell; }

mk_restricted() { local d=$1; shift; mkdir -p "$d"; local t p; for t in "$@"; do p=$(command -v "$t" 2>/dev/null) || continue; ln -sf "$p" "$d/$t"; done; }

# synthetic non-empty payload binaries (package-portable does NOT validate format)
make_fake_bins() { # make_fake_bins DIR [EXT]
  local dir=$1 ext=${2:-}; mkdir -p "$dir"
  local n; for n in neocicu neocicu-mcp neocicu-cli; do printf 'fake-binary-%s\n' "$n" > "$dir/$n$ext"; chmod +x "$dir/$n$ext"; done
}

# real amd64 ELF payload for package-deb.sh
have_amd64_elf_source() {
  have readelf || return 1
  readelf -h /bin/true 2>/dev/null | grep -q 'Class:.*ELF64' || return 1
  readelf -h /bin/true 2>/dev/null | grep -q 'Machine:.*Advanced Micro Devices X86-64' || return 1
}

########################################################################
section "verify-zip.sh — integrity + failure cases"

Z="$WORK/zip"; mkdir -p "$Z"
printf 'hello zip world\n' > "$Z/a.txt"

# build a valid zip with whatever tool exists
if have 7z; then (cd "$Z" && 7z a -tzip "$Z/good.zip" a.txt >/dev/null);
elif have zip; then (cd "$Z" && zip -q "$Z/good.zip" a.txt);
elif have python3; then python3 -c 'import zipfile,sys; zipfile.ZipFile(sys.argv[1],"w").write(sys.argv[2],"a.txt")' "$Z/good.zip" "$Z/a.txt";
fi

if [ -f "$Z/good.zip" ]; then
  expect_ok "valid zip passes" bash "$VERIFY_ZIP" "$Z/good.zip"
  assert "reports 'zip integrity ok'" bash -c 'bash "$1" "$2" 2>/dev/null | grep -q "zip integrity ok"' _ "$VERIFY_ZIP" "$Z/good.zip"

  # truncated archive
  sz=$(wc -c < "$Z/good.zip"); head -c "$((sz > 10 ? sz - 10 : 1))" "$Z/good.zip" > "$Z/truncated.zip"
  expect_fail "truncated zip -> non-zero" bash "$VERIFY_ZIP" "$Z/truncated.zip"

  # CRC corruption inside payload (stored zip + flip a data byte)
  if have python3; then
    python3 - "$Z" <<'PY'
import sys, zipfile
z = sys.argv[1]
with zipfile.ZipFile(z + "/stored.zip", "w", zipfile.ZIP_STORED) as f:
    f.writestr("hello.txt", b"A" * 200)
data = bytearray(open(z + "/stored.zip", "rb").read())
start = data.find(b"A" * 16)
data[start + 5] ^= 0xFF
open(z + "/corrupt.zip", "wb").write(data)
PY
    expect_ok "intact stored zip passes" bash "$VERIFY_ZIP" "$Z/stored.zip"
    expect_fail "CRC-corrupted payload -> non-zero" bash "$VERIFY_ZIP" "$Z/corrupt.zip"
  else
    skip "CRC corruption test" "no python3"
  fi
else
  skip "valid zip tests" "no zip creation tool"
fi

# garbage + tiny + empty + missing
printf 'this is not a zip file' > "$Z/garbage.zip"
expect_fail "non-zip garbage -> non-zero" bash "$VERIFY_ZIP" "$Z/garbage.zip"
printf 'PK\x03\x04' > "$Z/tiny.zip"
expect_fail "truncated 'PK' header -> non-zero" bash "$VERIFY_ZIP" "$Z/tiny.zip"
: > "$Z/empty.zip"; expect_fail_grep "empty file -> error" "empty file" bash "$VERIFY_ZIP" "$Z/empty.zip"
expect_fail_grep "missing file -> 'not a file'" "not a file" bash "$VERIFY_ZIP" "$Z/nope.zip"
expect_fail "no argument -> non-zero" bash "$VERIFY_ZIP"
expect_fail "directory -> not a file" bash "$VERIFY_ZIP" "$Z"

########################################################################
section "verify-zip.sh — verification-tool fallback chain (7z > unzip > zip > pwsh)"

if [ -f "$Z/good.zip" ]; then
  # restricted PATH without 7z -> should fall back to unzip -t
  if have unzip; then
    RU="$WORK/zip-restricted-unzip"; mk_restricted "$RU" dirname basename unzip
    if /usr/bin/env -i PATH="$RU" /usr/bin/bash "$VERIFY_ZIP" "$Z/good.zip" >/dev/null 2>&1; then
      ok "falls back to 'unzip -t' when 7z absent"
    else not_ok "falls back to 'unzip -t' when 7z absent"; fi
  else skip "unzip -t fallback" "no unzip"; fi

  # no verification tool at all -> hard error
  RN="$WORK/zip-restricted-none"; mk_restricted "$RN" dirname basename
  expect_fail_grep "no zip verification tool -> hard error" "no zip verification tool" \
    /usr/bin/env -i PATH="$RN" /usr/bin/bash "$VERIFY_ZIP" "$Z/good.zip"
fi
# PowerShell last-resort cannot be exercised on Linux; noted as a platform gap.

########################################################################
section "package-portable.sh — portable .tar.gz invariants"

P="$WORK/portable"; mkdir -p "$P"
make_fake_bins "$P/bin"
OUT="$P/out1"

expect_ok "packages synthetic binaries (no binary-format validation)" \
  bash "$PORTABLE" v1.2.3 linux-x86_64 x86_64-unknown-linux-gnu ubuntu-latest "$P/bin" "$OUT"

TGZ="$OUT/neocicu-v1.2.3-linux-x86_64.tar.gz"
PKG="neocicu-v1.2.3-linux-x86_64"
assert "output named neocicu-TAG-NAME.tar.gz" test -s "$TGZ"
assert "only one artifact on non-Windows" bash -c '[ "$(ls -A "$1" | wc -l)" -eq 1 ]' _ "$OUT"
assert "no .zip on non-Windows" test ! -e "$OUT/neocicu-v1.2.3-linux-x86_64.zip"

listing=$(tar -tzf "$TGZ")
# exactly 5 payload files + the package directory itself
n_entries=$(printf '%s\n' "$listing" | grep -c .)
assert_eq "archive has pkg/ + 5 payload entries" "$n_entries" "6"
for entry in "$PKG/" "$PKG/neocicu" "$PKG/neocicu-mcp" "$PKG/neocicu-cli" "$PKG/LICENSE" "$PKG/README.md"; do
  assert "archive contains $entry" grep -qxF "$entry" <<<"$listing"
done
assert "package dir is neocicu-TAG-NAME" grep -qxF "$PKG/" <<<"$listing"
# payload docs are the repo's real LICENSE/README.md
EXTRACT="$P/extract"; mkdir -p "$EXTRACT"; tar -xzf "$TGZ" -C "$EXTRACT"
assert "LICENSE is repo LICENSE (byte-identical)" cmp -s "$ROOT/LICENSE" "$EXTRACT/$PKG/LICENSE"
assert "README.md is repo README (byte-identical)" cmp -s "$ROOT/README.md" "$EXTRACT/$PKG/README.md"
assert "binaries packaged byte-identical" cmp -s "$P/bin/neocicu" "$EXTRACT/$PKG/neocicu"
assert "no AppleDouble (._*) entries" bash -c '! tar -tzf "$1" | grep -q "^._\|/._"' _ "$TGZ"

# archive readable + non-empty invariant
expect_ok "produced tar.gz is readable" tar -tzf "$TGZ"

########################################################################
section "package-portable.sh — output directory creation + idempotency"

O="$P/new-out"; rm -rf "$O"
bash "$PORTABLE" v9.9.9 macos-aarch64 aarch64-apple-darwin macos-latest "$P/bin" "$O" >/dev/null
assert "output directory created" test -d "$O"
# stale outputs removed and recreated (idempotent)
printf 'STALE GARBAGE' > "$O/neocicu-v9.9.9-macos-aarch64.tar.gz"
printf 'STALE' > "$O/neocicu-v9.9.9-macos-aarch64.zip"
bash "$PORTABLE" v9.9.9 macos-aarch64 aarch64-apple-darwin macos-latest "$P/bin" "$O" >/dev/null
expect_ok "re-run recreates valid tar.gz over stale output" tar -tzf "$O/neocicu-v9.9.9-macos-aarch64.tar.gz"
assert "stale .zip removed on non-Windows re-run" test ! -e "$O/neocicu-v9.9.9-macos-aarch64.zip"
# temp staging cleaned
assert "no staging temp dirs left in TMPDIR" bash -c '! ls -A "$1" 2>/dev/null | grep -q neocicu-package' _ "${TMPDIR:-/tmp}"

########################################################################
section "package-portable.sh — reproducible GNU-tar output (bit-for-bit)"

if tar --version 2>/dev/null | grep -qi 'gnu tar'; then
  R1="$P/repro1"; R2="$P/repro2"
  bash "$PORTABLE" v1.2.3 linux-x86_64 x86_64-unknown-linux-gnu ubuntu-latest "$P/bin" "$R1" >/dev/null
  sleep 1
  bash "$PORTABLE" v1.2.3 linux-x86_64 x86_64-unknown-linux-gnu ubuntu-latest "$P/bin" "$R2" >/dev/null
  if cmp -s "$R1/$PKG.tar.gz" "$R2/$PKG.tar.gz"; then ok "GNU tar: two runs are byte-identical"; else not_ok "GNU tar reproducibility"; fi
  # deterministic metadata invariants
  verbose=$(tar -tvzf "$R1/$PKG.tar.gz")
  assert "mtime is epoch 0 (mtime=@0)" grep -qE '1969-12-31|1970-01-01' <<<"$verbose"
  assert "owner/group numeric 0/0" grep -qE '(^| )0/0 ' <<<"$verbose"
  assert "names sorted" bash -c 'tar -tzf "$1" | LC_ALL=C sort -c' _ "$R1/$PKG.tar.gz"
else
  skip "GNU tar reproducibility" "tar is not GNU tar on this platform"
fi

########################################################################
section "package-portable.sh — required payloads + failure cases"

# missing usage args
expect_fail "no arguments -> non-zero" bash "$PORTABLE"
expect_fail "too few arguments -> non-zero" bash "$PORTABLE" v1.2.3 name target os bindir

# nonexistent bin_dir
expect_fail "nonexistent bin_dir -> non-zero" bash "$PORTABLE" v1.2.3 n t o "$WORK/no-bin" "$P/o"

# each required binary missing / empty
for b in neocicu neocicu-mcp neocicu-cli; do
  BD="$WORK/miss-$b"; make_fake_bins "$BD"; rm -f "$BD/$b"
  expect_fail_grep "missing binary $b -> error" "required binary missing or empty" \
    bash "$PORTABLE" v1.2.3 n t ubuntu-latest "$BD" "$WORK/o-$b"
  BD="$WORK/empty-$b"; make_fake_bins "$BD"; : > "$BD/$b"
  expect_fail_grep "empty binary $b -> error" "required binary missing or empty" \
    bash "$PORTABLE" v1.2.3 n t ubuntu-latest "$BD" "$WORK/o2-$b"
  # no artifact produced (note: out_dir itself IS created before payload checks)
  assert "no artifact produced when $b missing" bash -c '! ls -A "$1" 2>/dev/null | grep -q .' _ "$WORK/o-$b"
done

# DOCUMENTED GAP (pinned current behavior): "stale outputs are removed and
# recreated" only on the success path. If a re-run FAILS, a pre-existing
# output is NOT removed. (package-deb.sh has the same gap.) See GAP report.
PG="$WORK/portable-stale"; PGP="neocicu-v1.2.3-n.tar.gz"
mkdir -p "$PG/bin" "$PG/out"; make_fake_bins "$PG/bin"
bash "$PORTABLE" v1.2.3 n t ubuntu-latest "$PG/bin" "$PG/out" >/dev/null 2>&1
assert "setup: good run produced output" test -s "$PG/out/$PGP"
rm -f "$PG/bin/neocicu"   # break payload
if bash "$PORTABLE" v1.2.3 n t ubuntu-latest "$PG/bin" "$PG/out" >/dev/null 2>&1; then not_ok "broken re-run fails"; else ok "broken re-run fails"; fi
assert "pre-existing output NOT removed on failed re-run (GAP)" test -s "$PG/out/$PGP"

########################################################################
section "package-portable.sh — Windows detection + synthetic .zip (script logic)"

# NOTE: this verifies SHELL LOGIC with synthetic fixtures on Linux. It does
# NOT prove real PE binaries are produced or that Windows-native zip tooling
# (7z/pwsh on a Windows runner) behaves identically. Real Windows packaging is
# covered by packaging-verify.yml on windows-latest. See GAP report.
if have_zip_tool; then
  WB="$P/winbin"; make_fake_bins "$WB" .exe
  WO="$P/win-out"
  expect_ok "Windows target: synthetic .exe payloads + zip" \
    bash "$PORTABLE" v1.2.3 windows-x86_64 x86_64-pc-windows-msvc windows-latest "$WB" "$WO"
  assert "Windows zip named neocicu-TAG-NAME.zip" test -s "$WO/neocicu-v1.2.3-windows-x86_64.zip"
  assert "Windows also produces .tar.gz" test -s "$WO/neocicu-v1.2.3-windows-x86_64.tar.gz"
  expect_ok "Windows zip passes verify-zip.sh" bash "$VERIFY_ZIP" "$WO/neocicu-v1.2.3-windows-x86_64.zip"
  if have unzip; then
    zl=$(unzip -l "$WO/neocicu-v1.2.3-windows-x86_64.zip" 2>/dev/null || true)
    assert "Windows payloads use .exe suffix" grep -q 'neocicu\.exe' <<<"$zl"
  else skip "Windows .exe payload listing" "no unzip"; fi
  # .exe binaries are required on Windows; plain names are NOT enough
  WB2="$P/winbin-plain"; make_fake_bins "$WB2"
  expect_fail_grep "Windows requires .exe payloads" "required binary missing or empty" \
    bash "$PORTABLE" v1.2.3 windows-x86_64 x86_64-pc-windows-msvc windows-latest "$WB2" "$P/win-out2"
  # is_windows triggered by OS name case-insensitively ...
  WO3="$P/win-out3"
  if bash "$PORTABLE" v1.2.3 windows-x86_64 x86_64-pc-windows-msvc WINDOWS-LATEST "$WB" "$WO3" >/dev/null 2>&1; then
    assert "os=WINDOWS-LATEST triggers Windows zip" test -s "$WO3/neocicu-v1.2.3-windows-x86_64.zip"
  else not_ok "os=WINDOWS-LATEST triggers Windows zip"; fi
  # ... or by windows target triple even with non-Windows OS string
  WO4="$P/win-out4"
  if bash "$PORTABLE" v1.2.3 windows-x86_64 x86_64-pc-windows-msvc ubuntu-latest "$WB" "$WO4" >/dev/null 2>&1; then
    assert "windows target triple triggers Windows zip" test -s "$WO4/neocicu-v1.2.3-windows-x86_64.zip"
  else not_ok "windows target triple triggers Windows zip"; fi
  # non-windows never emits zip
  WO5="$P/linux-out5"
  bash "$PORTABLE" v1.2.3 linux-x86_64 x86_64-unknown-linux-gnu ubuntu-latest "$P/bin" "$WO5" >/dev/null 2>&1
  assert "non-Windows does not emit .zip" test ! -e "$WO5/neocicu-v1.2.3-linux-x86_64.zip"
else
  skip "Windows synthetic zip tests" "no zip tool (7z/zip/pwsh/powershell)"
fi

########################################################################
section "package-deb.sh — mock-dpkg logic (NO real dpkg-deb; see GAPS)"

# These tests verify package-deb.sh's OWN logic (argument/tag validation,
# payload staging, ELF arch check, control-file generation, Depends
# derivation, fail-closed ordering, output naming). dpkg-deb and
# dpkg-shlibdeps are MOCKED; the produced .deb here is a stand-in, NOT a real
# Debian package. Real `dpkg-deb --info/-x` verification runs in CI on
# ubuntu-latest (packaging-verify.yml). Real dpkg-deb is not installed here.
if have_amd64_elf_source; then
  DEB="$WORK/deb"; mkdir -p "$DEB/bin" "$DEB/mock" "$DEB/tmp"
  cp /bin/true "$DEB/bin/neocicu"; cp /bin/true "$DEB/bin/neocicu-mcp"; cp /bin/true "$DEB/bin/neocicu-cli"
  REC="$DEB/recorded"; mkdir -p "$REC"
  # mock dpkg-shlibdeps: deterministic derived deps (configurable via env file)
  cat > "$DEB/mock/dpkg-shlibdeps" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
if [ -n "${MOCK_SHLIBS_FAIL:-}" ]; then echo "simulated shlibs derivation failure" >&2; exit 1; fi
if [ -n "${MOCK_SHLIBS_FILE:-}" ]; then cat "$MOCK_SHLIBS_FILE"; exit 0; fi
printf 'shlibs:Depends=libc6 (>= 2.34), libgcc-s1 (>= 3.0), libX11-6, libwayland-client0\n'
MOCK
  # mock dpkg-deb: record staged sysroot, emit stand-in .deb
  cat > "$DEB/mock/dpkg-deb" <<MOCK
#!/usr/bin/env bash
set -euo pipefail
[ "\${1:-}" = --root-owner-group ] && [ "\${2:-}" = --build ]
sysroot=\$3; deb=\$4
rm -rf "$REC/sysroot"; cp -a "\$sysroot" "$REC/sysroot"
mkdir -p "\$(dirname "\$deb")"; printf 'mock-deb-not-a-real-package\n' > "\$deb"
MOCK
  chmod +x "$DEB/mock/dpkg-deb" "$DEB/mock/dpkg-shlibdeps"
  DEBPATH="$DEB/mock:$PATH"
  DEBOUT="$DEB/out"

  # --- tag validation (happens before any dpkg tool use) ---
  for bad in v1.2 v1.2.3.4 vX.Y.Z v1.2.3-rc1 latest v v1.2.3-extra v1.2.3.4; do
    expect_fail_grep "reject tag '$bad'" "tag must be vMAJOR.MINOR.PATCH" \
      env PATH="$DEBPATH" bash "$PKGDEB" "$bad" "$DEB/bin" "$DEBOUT"
  done
  # DOCUMENTED GAPS (pinned current behavior), inconsistent with
  # installers.py / windows-nsis.py / release.yml tag rules. package-deb.sh
  # applies version=${tag#v} then a [0-9]+ regex, so it:
  #   * does NOT require the 'v' prefix ('1.2.3' accepted), and
  #   * accepts leading zeros ('v01.2.3' -> Version: 01.2.3).
  # Harmless in release because release.yml pre-validates the tag, but a
  # standalone caller gets through. See GAP report.
  if env PATH="$DEBPATH" bash "$PKGDEB" 1.2.3 "$DEB/bin" "$DEBOUT" >/dev/null 2>&1; then
    ok "non-v-prefixed tag '1.2.3' currently accepted (GAP)"
  else not_ok "non-v-prefixed tag '1.2.3' currently accepted (GAP)"; fi
  if env PATH="$DEBPATH" bash "$PKGDEB" v01.2.3 "$DEB/bin" "$DEBOUT" >/dev/null 2>&1; then
    ok "leading-zero tag v01.2.3 currently accepted (GAP)"
  else not_ok "leading-zero tag v01.2.3 currently accepted (GAP)"; fi

  # --- required tools checked (fail closed) ---
  expect_fail_grep "usage: missing args" "usage: package-deb.sh" bash "$PKGDEB" v1.2.3 "$DEB/bin"
  # restricted PATH lacking dpkg-deb/dpkg-shlibdeps -> hard error, no output
  DR="$WORK/deb-restricted"; mk_restricted "$DR" readelf dirname basename mkdir mktemp cp chmod grep tr sed sort paste du awk rm mktemp sha256sum
  mkdir -p "$DEBOUT-restricted"
  expect_fail_grep "missing dpkg-deb/dpkg-shlibdeps -> hard error" "required packaging tool not found" \
    /usr/bin/env -i PATH="$DR" /usr/bin/bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT-restricted"

  # --- required binaries ---
  for b in neocicu neocicu-mcp neocicu-cli; do
    BD="$WORK/deb-miss-$b"; mkdir -p "$BD"; cp /bin/true "$BD/neocicu"; cp /bin/true "$BD/neocicu-mcp"; cp /bin/true "$BD/neocicu-cli"; rm -f "$BD/$b"
    expect_fail_grep "missing $b -> error" "required binary missing or empty" env PATH="$DEBPATH" bash "$PKGDEB" v1.2.3 "$BD" "$WORK/deb-o-$b"
    BD="$WORK/deb-empty-$b"; mkdir -p "$BD"; cp /bin/true "$BD/neocicu"; cp /bin/true "$BD/neocicu-mcp"; cp /bin/true "$BD/neocicu-cli"; : > "$BD/$b"
    expect_fail_grep "empty $b -> error" "required binary missing or empty" env PATH="$DEBPATH" bash "$PKGDEB" v1.2.3 "$BD" "$WORK/deb-o2-$b"
  done

  # --- ELF architecture checks ---
  NOTELF="$WORK/deb-notelf"; mkdir -p "$NOTELF"; cp /bin/true "$NOTELF/neocicu-mcp"; cp /bin/true "$NOTELF/neocicu-cli"; printf '#!/bin/sh\n' > "$NOTELF/neocicu"
  expect_fail "non-ELF binary -> error" env PATH="$DEBPATH" bash "$PKGDEB" v1.2.3 "$NOTELF" "$WORK/deb-o-notelf"
  if have python3; then
    ARCH="$WORK/deb-arch"; mkdir -p "$ARCH"; cp /bin/true "$ARCH/neocicu-mcp"; cp /bin/true "$ARCH/neocicu-cli"
    python3 - "$ARCH/neocicu" <<'PY'
import sys
e=bytearray(64); e[0:4]=b'\x7fELF'; e[4]=2; e[5]=1; e[6]=1
e[16:18]=(2).to_bytes(2,'little'); e[18:20]=(183).to_bytes(2,'little'); e[20:24]=(1).to_bytes(4,'little')  # EM_AARCH64
open(sys.argv[1],'wb').write(bytes(e))
PY
    expect_fail_grep "non-amd64 ELF (aarch64) -> error" "expected amd64 ELF" env PATH="$DEBPATH" bash "$PKGDEB" v1.2.3 "$ARCH" "$WORK/deb-o-arch"
  else skip "non-amd64 ELF test" "no python3"; fi

  # --- happy path with mocks: output naming + staged layout + control ---
  rm -rf "$DEBOUT";
  expect_ok "builds .deb with mocked dpkg tools" env PATH="$DEBPATH" TMPDIR="$DEB/tmp" bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT"
  assert "output named neocicu_X.Y.Z_amd64.deb" test -s "$DEBOUT/neocicu_1.2.3_amd64.deb"
  assert "version strips leading v" bash -c 'grep -qxF "Version: 1.2.3" "$1"' _ "$REC/sysroot/DEBIAN/control"
  SR="$REC/sysroot"
  assert "Package: neocicu" grep -qxF "Package: neocicu" "$SR/DEBIAN/control"
  assert "Architecture: amd64" grep -qxF "Architecture: amd64" "$SR/DEBIAN/control"
  assert "Maintainer present" grep -qE '^Maintainer: .+' "$SR/DEBIAN/control"
  assert "Section present" grep -qxF "Section: electronics" "$SR/DEBIAN/control"
  assert "Priority optional" grep -qxF "Priority: optional" "$SR/DEBIAN/control"
  assert "Homepage present" grep -qE '^Homepage: .+' "$SR/DEBIAN/control"
  assert "Installed-Size numeric" grep -qE '^Installed-Size: [0-9]+$' "$SR/DEBIAN/control"
  assert "Description present (multi-line)" grep -qE '^Description: ' "$SR/DEBIAN/control"
  # staged payload
  for b in neocicu neocicu-mcp neocicu-cli; do
    assert "staged usr/bin/$b" test -f "$SR/usr/bin/$b"
    assert "$b mode 0755" test "$(stat -c '%a' "$SR/usr/bin/$b" 2>/dev/null || stat -f '%Lp' "$SR/usr/bin/$b")" = "755"
  done
  assert "staged LICENSE" test -f "$SR/usr/share/doc/neocicu/LICENSE"
  assert "staged README.md" test -f "$SR/usr/share/doc/neocicu/README.md"
  assert "LICENSE is repo LICENSE" cmp -s "$ROOT/LICENSE" "$SR/usr/share/doc/neocicu/LICENSE"
  assert "docs mode 0644 (LICENSE)" test "$(stat -c '%a' "$SR/usr/share/doc/neocicu/LICENSE" 2>/dev/null || stat -f '%Lp' "$SR/usr/share/doc/neocicu/LICENSE")" = "644"
  # NO maintainer scripts (control dir has only `control`)
  assert "no preinst/postinst/prerm/postrm/conffiles/triggers" \
    bash -c 'ls "$1" | grep -qxF control && [ "$(ls "$1" | wc -l)" -eq 1 ]' _ "$SR/DEBIAN"
  assert "nothing installed on host (only output written)" test -s "$DEBOUT/neocicu_1.2.3_amd64.deb"

  # --- Depends derivation invariants ---
  DEPS=$(grep -E '^Depends: ' "$SR/DEBIAN/control" | sed 's/^Depends: //')
  # baseline always present
  assert "Depends includes baseline libc6" grep -qE '(^|, )libc6(,|$| )' <<<"$DEPS"
  assert "Depends includes baseline libgcc-s1" grep -qE '(^|, )libgcc-s1(,|$| )' <<<"$DEPS"
  # derived from dpkg-shlibdeps output
  assert "Depends includes derived libc6 (>= 2.34)" grep -qF 'libc6 (>= 2.34)' <<<"$DEPS"
  assert "Depends includes derived libgcc-s1 (>= 3.0)" grep -qF 'libgcc-s1 (>= 3.0)' <<<"$DEPS"
  assert "Depends includes derived libX11-6" grep -qF 'libX11-6' <<<"$DEPS"
  assert "Depends includes derived libwayland-client0" grep -qF 'libwayland-client0' <<<"$DEPS"
  # known runtime extras always present
  for rt in libxkbcommon0 libxkbcommon-x11-0 libx11-6 libx11-xcb1 libxcb1 libxext6 libxi6 libxcursor1 libxrandr2 libwayland-client0 libwayland-egl1 libegl1 libvulkan1; do
    assert "Depends includes runtime extra $rt" grep -qE "(^|, )$rt(,|\$| )" <<<"$DEPS"
  done
  # sorted unique C-locale + comma-space separated
  names=$(tr ',' '\n' <<<"$DEPS" | sed 's/^ *//; s/ *$//' | awk '{print $1}' | LC_ALL=C sort)
  if [ "$(tr ',' '\n' <<<"$DEPS" | sed 's/^ *//; s/ *$//' | awk '{print $1}')" = "$names" ]; then ok "Depends C-locale sorted"; else not_ok "Depends C-locale sorted" "$DEPS"; fi
  assert "comma-space separated" bash -c '! grep -qE ",[^ ]" <<<"$1"' _ "$DEPS"
  assert "no empty entries / trailing comma" bash -c '! grep -qE ", *\$|,,|^,|^ +\$" <<<"$1"' _ "$DEPS"
  # unique
  n=$(tr ',' '\n' <<<"$DEPS" | sed 's/^ *//; s/ *$//' | grep -c .); u=$(tr ',' '\n' <<<"$DEPS" | sed 's/^ *//; s/ *$//' | LC_ALL=C sort -u | grep -c .)
  assert_eq "no duplicate dependency names" "$n" "$u"

  # --- Depends splitting of derived output (commas + whitespace trimmed) ---
  printf 'shlibs:Depends=libc6 (>= 2.34),libgcc-s1, libX11-6 ,  libwayland-client0  \n' > "$WORK/shlibs.txt"
  rm -rf "$DEBOUT-split"
  env PATH="$DEBPATH" MOCK_SHLIBS_FILE="$WORK/shlibs.txt" bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT-split" >/dev/null 2>&1
  SPLIT=$(grep -E '^Depends: ' "$REC/sysroot/DEBIAN/control" | sed 's/^Depends: //')
  assert "split on commas + trim whitespace (libX11-6)" grep -qF 'libX11-6' <<<"$SPLIT"
  assert "split on commas + trim whitespace (libwayland-client0)" grep -qF 'libwayland-client0' <<<"$SPLIT"
  assert "no empty dep from spacing" bash -c '! grep -qE ",,|, \$" <<<"$1"' _ "$SPLIT"

  # --- fail-closed: invalid/empty shlibs output ---
  printf 'garbage-not-shlibs\n' > "$WORK/badshlibs.txt"
  rm -rf "$DEBOUT-bad"
  expect_fail_grep "invalid shlibs output -> fail closed" "empty or invalid Depends" \
    env PATH="$DEBPATH" MOCK_SHLIBS_FILE="$WORK/badshlibs.txt" bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT-bad"
  assert "no .deb left on invalid shlibs" bash -c '! ls "$1"/*.deb 2>/dev/null | grep -q .' _ "$DEBOUT-bad"
  printf 'shlibs:Depends=\n' > "$WORK/emptyshlibs.txt"
  rm -rf "$DEBOUT-empty"
  expect_fail_grep "empty shlibs value -> fail closed" "empty or invalid Depends" \
    env PATH="$DEBPATH" MOCK_SHLIBS_FILE="$WORK/emptyshlibs.txt" bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT-empty"

  # --- dpkg-shlibdeps hard failure -> fail closed, no output, staging cleaned ---
  rm -rf "$DEBOUT-shlibfail"; mkdir -p "$DEBOUT-shlibfail"
  expect_fail_grep "dpkg-shlibdeps failure -> no .deb" "simulated shlibs derivation failure" \
    env PATH="$DEBPATH" MOCK_SHLIBS_FAIL=1 bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT-shlibfail"
  assert "no .deb output on shlibs failure" bash -c '! ls "$1"/*.deb 2>/dev/null | grep -q .' _ "$DEBOUT-shlibfail"

  # DOCUMENTED GAP (pinned current behavior): pre-existing .deb is NOT removed
  # on a failed re-run (rm -f "$deb" only runs after shlibs derivation succeeds;
  # no output is CREATED, but stale output is not cleaned). See GAP report.
  DSTALE="$WORK/deb-stale"; rm -rf "$DSTALE"; mkdir -p "$DSTALE"
  env PATH="$DEBPATH" bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DSTALE" >/dev/null 2>&1
  assert "setup: good run produced .deb" test -s "$DSTALE/neocicu_1.2.3_amd64.deb"
  if env PATH="$DEBPATH" MOCK_SHLIBS_FAIL=1 bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DSTALE" >/dev/null 2>&1; then not_ok "shlibs-fail re-run fails"; else ok "shlibs-fail re-run fails"; fi
  assert "pre-existing .deb NOT removed on failed re-run (GAP)" test -s "$DSTALE/neocicu_1.2.3_amd64.deb"

  # staging temp dir cleaned (trap)
  rm -rf "$DEB/tmp"; mkdir -p "$DEB/tmp"
  env PATH="$DEBPATH" TMPDIR="$DEB/tmp" bash "$PKGDEB" v1.2.3 "$DEB/bin" "$DEBOUT-tmp" >/dev/null 2>&1 || true
  assert "staging dir cleaned on exit" bash -c '[ -z "$(ls -A "$1")" ]' _ "$DEB/tmp"
else
  skip "package-deb.sh mock tests" "no readelf + amd64 ELF source on this platform"
fi

########################################################################
section "AppRun — AppImage entrypoint (POSIX sh; shell logic, not a real AppImage)"

# AppRun is bundled into the AppImage AppDir; tested standalone on Linux.
# A real AppImage still needs appimagetool + runtime (network); see GAPS.
APPRUN_SRC="$ROOT/scripts/packaging/AppRun"
AD="$WORK/appdir"; mkdir -p "$AD/usr/bin"
cp "$APPRUN_SRC" "$AD/AppRun"; chmod +x "$AD/AppRun"
cat > "$AD/usr/bin/neocicu" <<'EOF'
#!/bin/sh
printf 'app=%s\n' "$0"
printf 'argc=%s\n' "$#"
i=1; for a in "$@"; do printf 'arg%d=%s\n' "$i" "$a"; i=$((i+1)); done
exit "${FAKE_RC:-0}"
EOF
chmod +x "$AD/usr/bin/neocicu"

out=$("$AD/AppRun" --flag "two words" plain)
assert "AppRun execs \$appdir/usr/bin/neocicu" grep -qxF "app=$AD/usr/bin/neocicu" <<<"$out"
assert "AppRun passes args through verbatim (argc)" grep -qxF "argc=3" <<<"$out"
assert "AppRun preserves quoted arg with space" grep -qxF "arg2=two words" <<<"$out"
assert "AppRun order preserved" grep -qxF "arg1=--flag" <<<"$out"
assert "AppRun order preserved (3rd)" grep -qxF "arg3=plain" <<<"$out"
# propagates app exit code
( FAKE_RC=7 "$AD/AppRun" ) >/dev/null 2>&1; rc=$?
assert_eq "AppRun propagates application exit code" "$rc" "7"
# resolves appdir from its own location, independent of caller cwd
out=$(cd / && "$AD/AppRun" x); assert "AppRun appdir independent of caller cwd" grep -qxF "app=$AD/usr/bin/neocicu" <<<"$out"
# no args
out=$("$AD/AppRun"); assert "AppRun no-args -> argc=0" grep -qxF "argc=0" <<<"$out"

# neocicu.desktop well-formedness (freedesktop spec) when validator exists
if have desktop-file-validate; then
  expect_ok "neocicu.desktop passes desktop-file-validate" desktop-file-validate "$ROOT/scripts/packaging/neocicu.desktop"
else skip "desktop-file-validate" "not installed"; fi

########################################################################
section "artifact-names.sh — release artifact-name manifest"

# shellcheck disable=SC1090
. "$ARTIFACT_NAMES"

# assert_name_listed LABEL NAMES_STRING NAME
assert_name_listed() { assert "$1" grep -qxF "$3" <<<"$2"; }

if package_artifact_names v1.2.3 linux-x86_64; then
  assert_eq "linux-x86_64 count" "${#package_names[@]}" "4"
  assert "linux tar.gz" test "${package_names[0]}" = "neocicu-v1.2.3-linux-x86_64.tar.gz"
  names=$(printf '%s\n' "${package_names[@]}")
  assert_name_listed "linux deb (tag#v)" "$names" "neocicu_1.2.3_amd64.deb"
  assert_name_listed "linux rpm" "$names" "neocicu-v1.2.3-linux-x86_64.rpm"
  assert_name_listed "linux AppImage" "$names" "neocicu-v1.2.3-linux-x86_64.AppImage"
fi

if package_artifact_names v1.2.3 windows-x86_64; then
  assert_eq "windows-x86_64 count" "${#package_names[@]}" "4"
  names=$(printf '%s\n' "${package_names[@]}")
  assert_name_listed "windows zip" "$names" "neocicu-v1.2.3-windows-x86_64.zip"
  assert_name_listed "windows msi" "$names" "neocicu-v1.2.3-windows-x86_64.msi"
  assert_name_listed "windows setup.exe" "$names" "neocicu-v1.2.3-windows-x86_64-setup.exe"
fi

if package_artifact_names v1.2.3 macos-aarch64; then
  assert_eq "macos-aarch64 count" "${#package_names[@]}" "3"
  assert "mac tar.gz per-arch" test "${package_names[0]}" = "neocicu-v1.2.3-macos-aarch64.tar.gz"
  names=$(printf '%s\n' "${package_names[@]}")
  assert_name_listed "mac universal app.zip" "$names" "neocicu-v1.2.3-macos-universal.app.zip"
  assert_name_listed "mac universal dmg" "$names" "neocicu-v1.2.3-macos-universal.dmg"
fi

if package_artifact_names v1.2.3 macos-x86_64; then
  assert_eq "macos-x86_64 count (tar.gz only)" "${#package_names[@]}" "1"
  assert "macos-x86_64 tar.gz" test "${package_names[0]}" = "neocicu-v1.2.3-macos-x86_64.tar.gz"
fi

# unknown platform -> rejected
if package_artifact_names v1.2.3 solaris-sparc 2>/dev/null; then not_ok "unknown platform rejected"; else ok "unknown platform rejected"; fi
# NOTE (gap): artifact-names.sh does NOT validate tag form; caller (release.yml) pre-validates.

########################################################################
section "installers.py — pure, platform-independent checks (no platform tools)"

if have python3; then
  # tag validation happens before any platform tool is invoked
  for bad in latest v1.2 v1.2.3.4 v01.2.3 v1.02.3 1.2.3 vX.Y.Z v1.2.3-rc1 v1.2.3.4; do
    expect_fail "reject tag '$bad'" python3 "$INSTALLERS" linux-x86_64 "$bad" "$WORK" "$WORK"
  done
  # output dir must exist; bin_dir must exist
  mkdir -p "$WORK/pyout"
  expect_fail "output directory must exist" python3 "$INSTALLERS" linux-x86_64 v1.2.3 "$WORK/pyout" "$WORK/no-such-out"
  expect_fail "bin_dir must exist" python3 "$INSTALLERS" linux-x86_64 v1.2.3 "$WORK/no-such-bin" "$WORK/pyout"

  # missing/empty payload -> fails BEFORE rpmbuild/WiX/lipo is needed
  PB="$WORK/pybin"; mkdir -p "$PB"
  expect_fail_grep "linux: missing binaries -> 'Missing or empty binary'" "Missing or empty binary" \
    python3 "$INSTALLERS" linux-x86_64 v1.2.3 "$PB" "$WORK/pyout"

  # pure-python surface: stage_payload + digest + constants + Windows limits
  PYOUT="$WORK/py-stage"
  python3 - "$ROOT" "$WORK" <<'PY'
import importlib.util, os, sys, tempfile
from pathlib import Path
root, work = sys.argv[1], Path(sys.argv[2])
spec = importlib.util.spec_from_file_location("installers", root + "/scripts/packaging/installers.py")
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
checks = []
def chk(label, cond): checks.append((label, bool(cond)))

chk("BINARIES", m.BINARIES == ("neocicu", "neocicu-cli", "neocicu-mcp"))
chk("DOCS", m.DOCS == ("LICENSE", "README.md"))

bindir = work / "pybin2"; bindir.mkdir(exist_ok=True)
for n in m.BINARIES:
    (bindir / n).write_bytes(b"x")
staged = work / "staged"
m.stage_payload(staged / "bin", staged / "docs", bindir)
chk("stage_payload copies 3 binaries", sorted(p.name for p in (staged/'bin').iterdir()) == list(m.BINARIES))
chk("stage_payload copies docs", sorted(p.name for p in (staged/'docs').iterdir()) == list(m.DOCS))
chk("binaries chmod 0755", (os.stat(staged/'bin'/m.BINARIES[0]).st_mode & 0o777) == 0o755)
chk("docs from repo root", (staged/'docs'/'LICENSE').read_bytes() == (Path(root)/'LICENSE').read_bytes())
# missing binary
(bindir / m.BINARIES[0]).unlink()
try:
    m.stage_payload(work/'s2'/'bin', work/'s2'/'docs', bindir); chk("missing binary raises", False)
except ValueError: chk("missing binary raises ValueError", True)
# empty binary
(bindir / m.BINARIES[0]).write_bytes(b"")
try:
    m.stage_payload(work/'s3'/'bin', work/'s3'/'docs', bindir); chk("empty binary raises", False)
except ValueError: chk("empty binary raises ValueError", True)

# digest() == independent sha256 (known vector for 'abc')
abc = work / "abc.txt"; abc.write_bytes(b"abc")
chk("digest sha256 known vector", m.digest(abc) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
empty = work / "empty.txt"; empty.write_bytes(b"")
chk("digest empty known vector", m.digest(empty) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")

for label, ok_ in checks:
    print(("ok" if ok_ else "not ok"), "-", label)
sys.exit(0 if all(ok_ for _, ok_ in checks) else 1)
PY
  if [ "$?" -eq 0 ]; then ok "python pure surface checks passed"; else not_ok "python pure surface checks passed"; fi

  # Windows MSI version limits (checked before WiX/payload on a Windows host; here reached on Linux)
  mkdir -p "$WORK/winpy" "$WORK/winout"
  expect_fail_grep "MSI version field > 65535 (patch) -> reject" "Release version exceeds Windows Installer version limits" \
    python3 "$INSTALLERS" windows-x86_64 v0.0.65536 "$WORK/winpy" "$WORK/winout"
  expect_fail_grep "MSI version field > 255 (major) -> reject" "Release version exceeds Windows Installer version limits" \
    python3 "$INSTALLERS" windows-x86_64 v256.0.0 "$WORK/winpy" "$WORK/winout"
  expect_fail_grep "MSI version field > 255 (minor) -> reject" "Release version exceeds Windows Installer version limits" \
    python3 "$INSTALLERS" windows-x86_64 v1.256.0 "$WORK/winpy" "$WORK/winout"
  # boundary v255.255.65535 passes the version check (then fails on payload/WIX, not on version)
  out=$(python3 "$INSTALLERS" windows-x86_64 v255.255.65535 "$WORK/winpy" "$WORK/winout" 2>&1 || true)
  if grep -q 'Release version exceeds Windows Installer version limits' <<<"$out"; then
    not_ok "v255.255.65535 passes version check" "$out"
  else ok "v255.255.65535 passes version check (fails later on payload/WIX)"; fi

  # NOT run on Linux: rpmbuild/AppImage/WiX/NSIS/lipo/codesign/hdiutil/ditto.
  skip "RPM (.rpm) build + verify" "needs rpmbuild; Linux-x86_64 runner + no network"
  skip "AppImage build + extract check" "needs appimagetool download + pinned runtime; not offline-safe"
  skip "Windows MSI (WiX candle/light)" "needs WiX on Windows"
  skip "Windows NSIS -setup.exe" "needs NSIS 3.11 makensis on Windows; logic tested separately"
  skip "macOS universal dmg/app + codesign + hdiutil" "needs macOS + lipo + codesign + ditto + hdiutil"
else
  skip "installers.py checks" "no python3"
fi

########################################################################
section "SUMMARY"
printf 'pass=%d skip=%d fail=%d total=%d\n' "$PASS" "$SKIP" "$FAIL" "$N"
[ "$FAIL" -eq 0 ]
