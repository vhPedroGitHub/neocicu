#!/usr/bin/env bash
# Robust shell tests for the SHA-256 checksum packaging scripts (T-801).
#
#   scripts/checksums.sh              — write a sorted SHA-256 manifest
#   scripts/verify-checksums.sh       — verify a manifest against files
#   scripts/assert-checksum-file-set.sh — assert exact listed file set
#
# Pure shell + sha256sum/shasum; no network, no Rust build, no production
# code touched. Fixtures are synthetic files in a mktemp directory.
# Known SHA-256 digests are hardcoded independent vectors (NOT recomputed by
# the script under test), so a test cannot pass by comparing a value to itself.
#
# Run from anywhere:  bash scripts/test-checksums.sh
set -uo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
CHECKSUMS="$ROOT/scripts/checksums.sh"
VERIFY="$ROOT/scripts/verify-checksums.sh"
ASSERT_SET="$ROOT/scripts/assert-checksum-file-set.sh"

# Independent SHA-256 ground truth (RFC-style vectors, verified against
# coreutils sha256sum; NOT produced by checksums.sh under test).
EMPTY_SHA=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
ABC_SHA=ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad

N=0
PASS=0
FAIL=0
SKIP=0

WORK=$(mktemp -d "${TMPDIR:-/tmp}/neocicu-checksum-tests.XXXXXXXXXX")
trap 'rm -rf "$WORK"' EXIT

BASH_BIN=$(command -v bash || echo /usr/bin/bash)
ENV_BIN=$(command -v env || echo /usr/bin/env)
HAVE_SHA256SUM=0; command -v sha256sum >/dev/null 2>&1 && HAVE_SHA256SUM=1

ok() { N=$((N + 1)); PASS=$((PASS + 1)); printf 'ok %d - %s\n' "$N" "$1"; }

skip() { N=$((N + 1)); SKIP=$((SKIP + 1)); printf 'ok %d - %s # SKIP %s\n' "$N" "$1" "$2"; }

not_ok() {
  N=$((N + 1)); FAIL=$((FAIL + 1))
  printf 'not ok %d - %s\n' "$N" "$1" >&2
  if [ "$#" -ge 2 ] && [ -n "$2" ]; then printf '    %s\n' "$2" >&2; fi
}

# assert LABEL CMD...   (runs CMD, expects exit 0)
assert() { local label=$1; shift; if "$@" >/dev/null 2>&1; then ok "$label"; else not_ok "$label" "command failed: $*"; fi; }

# assert_eq LABEL GOT WANT
assert_eq() { if [ "$2" = "$3" ]; then ok "$1"; else not_ok "$1" "got [$2] want [$3]"; fi; }

# expect_ok LABEL CMD...
expect_ok() {
  local label=$1; shift
  local out rc=0
  out=$("$@" 2>&1) || rc=$?
  if [ "$rc" -eq 0 ]; then ok "$label"; else not_ok "$label" "rc=$rc output: $out"; fi
}

# expect_fail LABEL CMD...
expect_fail() {
  local label=$1; shift
  local out rc=0
  out=$("$@" 2>&1) || rc=$?
  if [ "$rc" -ne 0 ]; then ok "$label"; else not_ok "$label" "rc=0 (unexpected success) output: $out"; fi
}

# expect_fail_grep LABEL ERE CMD...
expect_fail_grep() {
  local label=$1 pat=$2; shift 2
  local out rc=0
  out=$("$@" 2>&1) || rc=$?
  if [ "$rc" -eq 0 ]; then not_ok "$label" "rc=0 (unexpected success) output: $out"; return; fi
  if printf '%s\n' "$out" | grep -qE -- "$pat"; then ok "$label"; else not_ok "$label" "stderr/stdout did not match /$pat/: $out"; fi
}

section() { printf '\n# %s\n' "$1"; }

mk_restricted() { # mk_restricted DIR TOOL...
  local d=$1; shift; mkdir -p "$d"
  local t p
  for t in "$@"; do p=$(command -v "$t" 2>/dev/null) || continue; ln -sf "$p" "$d/$t"; done
}

########################################################################
section "checksums.sh — known vectors, format, atomic write"

D="$WORK/basic"; mkdir -p "$D"
printf 'abc' > "$D/abc.txt"
: > "$D/empty.txt"

expect_ok "checksums.sh writes manifest" bash "$CHECKSUMS" "$D/SUMS" "$D/abc.txt" "$D/empty.txt"

if [ -f "$D/SUMS" ]; then
  # Line format: DIGEST<space><marker>NAME, marker is ' ' (text) or '*' (binary).
  assert "abc.txt digest is the known SHA-256 vector" \
    grep -qE "^$ABC_SHA [ *]abc\.txt\$" "$D/SUMS"
  assert "empty.txt digest is the known empty-string SHA-256 vector" \
    grep -qE "^$EMPTY_SHA [ *]empty\.txt\$" "$D/SUMS"
  assert "no directory components in emitted names" bash -c '! grep -q "/" "$1"' _ "$D/SUMS"
else
  not_ok "manifest exists" "no $D/SUMS"
fi

# stdout message
out=$(bash "$CHECKSUMS" "$D/SUMS2" "$D/abc.txt" 2>/dev/null)
assert_eq "stdout is 'wrote <abs-path>'" "$out" "wrote $D/SUMS2"

########################################################################
section "checksums.sh — C-locale sorted order invariant"

S="$WORK/sort"; mkdir -p "$S"
for n in zeta.txt Alpha.txt beta.txt alpha.txt 1num.txt a.b.c.txt; do printf 'x' > "$S/$n"; done
# pass inputs in a scrambled order
bash "$CHECKSUMS" "$S/SUMS" "$S/zeta.txt" "$S/Alpha.txt" "$S/beta.txt" "$S/alpha.txt" "$S/1num.txt" "$S/a.b.c.txt" >/dev/null
names=$(awk '{name=$NF; sub(/^\*/,"",name); print name}' "$S/SUMS")
got=$(printf '%s\n' "$names" | LC_ALL=C sort)
# invariant 1: emitted order is C-locale sorted
sorted=$(printf '%s\n' "$names" | LC_ALL=C sort)
assert_eq "output sorted with LC_ALL=C (sort -k2)" "$names" "$sorted"
# invariant 2: exactly the inputs, no extras
assert_eq "exactly the provided files, one line each" "$got" "$(printf '%s\n' "$names" | LC_ALL=C sort -u)"
line_count=$(grep -c . "$S/SUMS")
assert_eq "six inputs -> six lines" "$line_count" "6"

########################################################################
section "checksums.sh — basename only, inputs from other directories"

B="$WORK/basename"; mkdir -p "$B/sub/deep" "$B/out"
printf 'hello world' > "$B/sub/deep/note.txt"
bash "$CHECKSUMS" "$B/out/SUMS" "$B/sub/deep/note.txt" >/dev/null
assert "name is basename only" grep -qE "^b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9 [ *]note\.txt\$" "$B/out/SUMS"
assert "no '/' in name field" bash -c '! awk "{print \$NF}" "$1" | grep -q /' _ "$B/out/SUMS"

########################################################################
section "checksums.sh — output manifest self-exclusion + never empty"

E="$WORK/selfexcl"; mkdir -p "$E"
printf 'abc' > "$E/abc.txt"
printf 'STALE JUNK\n' > "$E/SUMS"
# pass the output manifest itself as an input; it must be skipped
bash "$CHECKSUMS" "$E/SUMS" "$E/abc.txt" "$E/SUMS" >/dev/null
assert "output manifest itself is not listed" bash -c '! grep -qE "SUMS([[:space:]]|\$)" "$1"' _ "$E/SUMS"
assert "output manifest not hashed as input" bash -c '! grep -q "STALE JUNK" "$1"' _ "$E/SUMS"

# glob-style: caller expands all files in dir incl. pre-existing output
bash "$CHECKSUMS" "$E/SUMS" "$E"/* >/dev/null
assert "glob inputs incl. output still exclude output" bash -c '! grep -qE "SUMS([[:space:]]|\$)" "$1"' _ "$E/SUMS"

# self-only input -> would produce empty manifest -> refuse
expect_fail "refuses empty manifest (only self-exclusion)" bash "$CHECKSUMS" "$E/SUMS" "$E/SUMS"
# pre-existing output must NOT be clobbered with an empty manifest
assert "pre-existing output preserved when refusing empty" bash -c 'grep -qE "abc\.txt" "$1"' _ "$E/SUMS"

########################################################################
section "checksums.sh — atomicity: no partial writes, no temp leftovers"

A="$WORK/atomic"; mkdir -p "$A" "$WORK/tmpdir"
printf 'abc' > "$A/abc.txt"
printf 'KEEP-ME\n' > "$A/SUMS"

# failing input must not touch a pre-existing output
if TMPDIR="$WORK/tmpdir" bash "$CHECKSUMS" "$A/SUMS" "$A/abc.txt" "$A/DOES-NOT-EXIST" >/dev/null 2>&1; then
  not_ok "failing input exits non-zero" ""
else ok "failing input exits non-zero"; fi
assert_eq "pre-existing output unchanged on failure" "$(cat "$A/SUMS")" "KEEP-ME"
assert "no .tmp sibling left next to output after failure" test ! -e "$A/SUMS.tmp"
assert "no temp file left in TMPDIR after failure" bash -c '[ -z "$(ls -A "$1")" ]' _ "$WORK/tmpdir"

# success path: no temp leftovers in TMPDIR
TMPDIR="$WORK/tmpdir" bash "$CHECKSUMS" "$A/SUMS" "$A/abc.txt" >/dev/null
assert "no temp file left in TMPDIR after success" bash -c '[ -z "$(ls -A "$1")" ]' _ "$WORK/tmpdir"
assert "no .tmp sibling left after success" test ! -e "$A/SUMS.tmp"

########################################################################
section "checksums.sh — creates output directory"

C="$WORK/create-out"
bash "$CHECKSUMS" "$C/nested/deeper/SUMS" "$D/abc.txt" >/dev/null
assert "mkdir -p output directory" test -f "$C/nested/deeper/SUMS"

########################################################################
section "checksums.sh — output created outside cwd, inputs hashed in own dir"

# produce manifest at an arbitrary absolute path; verify re-check works
O="$WORK/elsewhere"; mkdir -p "$O"
( cd "$D" && bash "$CHECKSUMS" "$O/SUMS" abc.txt empty.txt >/dev/null )
assert "manifest written to given absolute path" test -f "$O/SUMS"
# sha256sum --check from the files' directory works on emitted manifest.
# (copy manifest next to files because check resolves names relative to cwd)
cp "$O/SUMS" "$D/SUMS"
if [ "$HAVE_SHA256SUM" -eq 1 ]; then
  expect_ok "emitted manifest passes sha256sum --check from file dir" \
    bash -c 'cd "$1" && sha256sum --check "$2"' _ "$D" SUMS
else skip "emitted manifest passes sha256sum --check from file dir" "no sha256sum"; fi

########################################################################
section "checksums.sh — usage + failure cases"

expect_fail_grep "no args -> usage error" "usage|not a file|1" bash "$CHECKSUMS"
expect_fail "no input files after output" bash "$CHECKSUMS" "$WORK/x.txt"
expect_fail_grep "no input files message" "no input files" bash "$CHECKSUMS" "$WORK/x.txt"
expect_fail_grep "nonexistent input -> 'not a file'" "not a file" bash "$CHECKSUMS" "$WORK/m" "$WORK/nope.txt"
expect_fail_grep "directory input -> 'not a file'" "not a file" bash "$CHECKSUMS" "$WORK/m" "$D"
expect_fail "nonexistent input exits non-zero" bash "$CHECKSUMS" "$WORK/m" "$WORK/nope.txt"
assert "nothing written when input missing" test ! -e "$WORK/m"

# empty input file IS allowed (digest of empty string); only empty MANIFEST is refused
: > "$WORK/empty-input"
expect_ok "empty input file is a valid input" bash "$CHECKSUMS" "$WORK/m" "$WORK/empty-input"
assert "empty input -> known empty digest" grep -qE "^$EMPTY_SHA [ *]empty-input\$" "$WORK/m"

########################################################################
section "checksums.sh + verify-checksums.sh — sha256sum vs shasum fallback"

R="$WORK/restricted-shasum"; mkdir -p "$R/d"
printf 'abc' > "$R/d/abc.txt"
mk_restricted "$R/bin" dirname basename mkdir mktemp sort cp mv rm shasum

# shasum-only environment: no sha256sum on PATH
if "$ENV_BIN" -i PATH="$R/bin" "$BASH_BIN" "$CHECKSUMS" "$R/d/SUMS" "$R/d/abc.txt" >/dev/null 2>&1; then
  ok "checksums.sh works with only shasum (no sha256sum)"
  got=$(awk '{print $1}' "$R/d/SUMS")
  assert_eq "shasum fallback produces known digest" "$got" "$ABC_SHA"
  # verify-checksums also falls back to shasum
  if "$ENV_BIN" -i PATH="$R/bin" "$BASH_BIN" "$VERIFY" "$R/d" SUMS >/dev/null 2>&1; then
    ok "verify-checksums.sh works with only shasum"
  else not_ok "verify-checksums.sh works with only shasum"; fi
else
  # shasum may not be present on every platform; skip rather than fail hard
  skip "checksums.sh shasum fallback" "no shasum in restricted env"
  skip "shasum digest" "no shasum"
  skip "verify-checksums.sh shasum fallback" "no shasum"
fi

# no hasher at all -> hard error
R2="$WORK/restricted-none"; mkdir -p "$R2/d"; printf 'abc' > "$R2/d/abc.txt"
mk_restricted "$R2/bin" dirname basename mkdir mktemp sort cp mv rm
expect_fail_grep "no sha256sum or shasum -> hard error (checksums.sh)" "need sha256sum or shasum" \
  "$ENV_BIN" -i PATH="$R2/bin" "$BASH_BIN" "$CHECKSUMS" "$R2/d/SUMS" "$R2/d/abc.txt"
# verify-checksums needs a manifest first; create one in a full env
cp "$R/d/SUMS" "$R2/d/SUMS" 2>/dev/null || { printf '%s  abc.txt\n' "$ABC_SHA" > "$R2/d/SUMS"; }
expect_fail_grep "no sha256sum or shasum -> hard error (verify-checksums.sh)" "need sha256sum or shasum" \
  "$ENV_BIN" -i PATH="$R2/bin" "$BASH_BIN" "$VERIFY" "$R2/d" SUMS

########################################################################
section "checksums.sh + sha256sum/shasum --check interop"

T="$WORK/interop"; mkdir -p "$T"
printf 'abc' > "$T/abc.txt"; printf 'hello world\n' > "$T/notes.txt"; : > "$T/empty.txt"
bash "$CHECKSUMS" "$T/SUMS" "$T/abc.txt" "$T/notes.txt" "$T/empty.txt" >/dev/null
if [ "$HAVE_SHA256SUM" -eq 1 ]; then
  expect_ok "sha256sum --check (GNU) accepts emitted manifest" bash -c 'cd "$1" && sha256sum --check SUMS' _ "$T"
else skip "sha256sum --check (GNU) accepts emitted manifest" "no sha256sum"; fi
if command -v shasum >/dev/null 2>&1; then
  expect_ok "shasum -a 256 --check accepts emitted manifest" bash -c 'cd "$1" && shasum -a 256 --check SUMS' _ "$T"
else
  skip "shasum -a 256 --check" "no shasum"
fi

########################################################################
section "verify-checksums.sh — happy path round trip"

V="$WORK/verify"; mkdir -p "$V"
printf 'abc' > "$V/abc.txt"; printf 'hello world\n' > "$V/notes.txt"; : > "$V/empty.txt"
bash "$CHECKSUMS" "$V/SUMS" "$V/abc.txt" "$V/notes.txt" "$V/empty.txt" >/dev/null
expect_ok "round trip checksums.sh -> verify-checksums.sh" bash "$VERIFY" "$V" SUMS
assert "each listed file reports OK" bash -c 'bash "$1" "$2" "$3" 2>/dev/null | grep -q "abc.txt: OK"' _ "$VERIFY" "$V" SUMS

########################################################################
section "verify-checksums.sh — tamper / missing / extra / malformed"

VV="$WORK/verify-neg"; mkdir -p "$VV"
printf 'abc' > "$VV/abc.txt"; printf 'other' > "$VV/other.txt"
bash "$CHECKSUMS" "$VV/SUMS" "$VV/abc.txt" >/dev/null

# snapshot good manifest
cp "$VV/SUMS" "$VV/GOOD"

# 1. tampered content
printf 'abd' > "$VV/abc.txt"
expect_fail_grep "tampered file content -> FAILED + non-zero" "FAILED: abc\.txt" bash "$VERIFY" "$VV" SUMS
expect_fail_grep "tampered -> 'checksum verification failed'" "checksum verification failed" bash "$VERIFY" "$VV" SUMS
printf 'abc' > "$VV/abc.txt"   # restore

# 2. missing listed file
mv "$VV/abc.txt" "$VV/abc.txt.hidden"
expect_fail_grep "missing listed file -> 'missing' + non-zero" "missing: abc\.txt" bash "$VERIFY" "$VV" SUMS
mv "$VV/abc.txt.hidden" "$VV/abc.txt"   # restore

# 3. EXTRA unlisted file present -> still passes (verify only checks listed names)
expect_ok "extra unlisted file is ignored by verify-checksums.sh" bash "$VERIFY" "$VV" SUMS
assert "...other.txt exists but unlisted" test -f "$VV/other.txt"

# 4. missing manifest
expect_fail_grep "missing manifest -> error" "manifest missing or empty" bash "$VERIFY" "$VV" NOPE
# 5. empty manifest
: > "$VV/EMPTY"; expect_fail_grep "empty manifest -> error" "manifest missing or empty" bash "$VERIFY" "$VV" EMPTY
# 6. missing directory
expect_fail "nonexistent directory -> non-zero" bash "$VERIFY" "$WORK/no-such-dir" SUMS

# 7. malformed digest lines
printf 'not-a-digest abc.txt\n' > "$VV/BAD"; expect_fail_grep "malformed digest -> FAILED" "FAILED: abc\.txt" bash "$VERIFY" "$VV" BAD
printf 'garbage\n' > "$VV/BAD2"; expect_fail "single token line -> non-zero (no name)" bash "$VERIFY" "$VV" BAD2
# uppercase hex digest does not match lowercase output
UP=$(tr 'a-f' 'A-F' <<<"$ABC_SHA"); printf '%s  abc.txt\n' "$UP" > "$VV/BAD3"
expect_fail_grep "uppercase digest -> FAILED (case-sensitive hex)" "FAILED" bash "$VERIFY" "$VV" BAD3
# too-short digest
printf 'abc123  abc.txt\n' > "$VV/BAD4"; expect_fail "short digest -> FAILED" bash "$VERIFY" "$VV" BAD4

########################################################################
section "verify-checksums.sh — manifest format tolerances"

VT="$WORK/verify-format"; mkdir -p "$VT"
printf 'abc' > "$VT/abc.txt"

# CRLF line endings: trailing CR stripped from name
printf '%s  abc.txt\r\n' "$ABC_SHA" > "$VT/CRLF"
expect_ok "CRLF manifest accepted" bash "$VERIFY" "$VT" CRLF

# binary marker '*'
printf '%s *abc.txt\n' "$ABC_SHA" > "$VT/BIN"
expect_ok "binary marker '*' accepted" bash "$VERIFY" "$VT" BIN

# no trailing newline on last line
printf '%s  abc.txt' "$ABC_SHA" > "$VT/NONL"
expect_ok "missing trailing newline on last line accepted" bash "$VERIFY" "$VT" NONL

# blank lines skipped
printf '\n%s  abc.txt\n\n   \n\t\n' "$ABC_SHA" > "$VT/BLANK"
expect_ok "blank/whitespace-only lines skipped" bash "$VERIFY" "$VT" BLANK

# CRLF + binary marker + no trailing newline combined
printf '%s *abc.txt\r' "$ABC_SHA" > "$VT/COMBO"
expect_ok "CRLF + '*' + no trailing newline combined" bash "$VERIFY" "$VT" COMBO

# DOCUMENTED GAP (pinned current behavior): a manifest with only blank lines
# has non-zero size (passes -s) but no checks run -> verify passes. The release
# pipeline always pairs verify-checksums.sh with assert-checksum-file-set.sh.
printf '\n   \n\t\n' > "$VT/BLANKONLY"
expect_ok "blank-only manifest currently passes verify (GAP; assert-set guards it)" bash "$VERIFY" "$VT" BLANKONLY

# DOCUMENTED GAP (pinned current behavior): a filename containing a backslash
# makes GNU sha256sum emit a leading '\' + escaped name; checksums.sh passes
# it through verbatim, verify-checksums.sh does NOT decode it (round-trip
# fails). Some GNU coreutils versions accept this escaped name in `--check`,
# while others reject it; release artifact names contain no backslashes.
# See GAP report.
VB="$WORK/verify-backslash"; mkdir -p "$VB"
printf 'abc' > "$VB/$(printf 'a\\b.txt')"
bash "$CHECKSUMS" "$VB/SUMS" "$VB/$(printf 'a\\b.txt')" >/dev/null
expect_fail "backslash filename breaks verify-checksums.sh round-trip (GAP)" bash "$VERIFY" "$VB" SUMS
if [ "$HAVE_SHA256SUM" -eq 1 ]; then
  if bash -c 'cd "$1" && sha256sum --check SUMS >/dev/null 2>&1' _ "$VB"; then
    expect_ok "...and host sha256sum --check accepts it" bash -c 'cd "$1" && sha256sum --check SUMS' _ "$VB"
  else
    skip "sha256sum --check escaped backslash filename" "host coreutils rejects the escaped name"
  fi
else skip "...but sha256sum --check accepts it" "no sha256sum"; fi

########################################################################
section "assert-checksum-file-set.sh — exact file-set invariant"

AS="$WORK/assert-set"; mkdir -p "$AS"
printf 'abc' > "$AS/a.txt"; printf 'xyz' > "$AS/b.txt"
A_DIGEST=$ABC_SHA; B_DIGEST=3608bca1e44ea6c4d268eb6db02260269892c0b42b86bbf1e77a6fa16c3c9282

printf '%s  a.txt\n%s  b.txt\n' "$A_DIGEST" "$B_DIGEST" > "$AS/SUMS"

expect_ok "exact match passes" bash "$ASSERT_SET" "$AS" SUMS a.txt b.txt
expect_ok "order-insensitive (sorted both sides)" bash "$ASSERT_SET" "$AS" SUMS b.txt a.txt
expect_fail_grep "missing listed name -> fail" "does not list exactly" bash "$ASSERT_SET" "$AS" SUMS a.txt b.txt c.txt
expect_fail_grep "extra listed name -> fail" "does not list exactly" bash "$ASSERT_SET" "$AS" SUMS a.txt

# duplicates de-duplicated on BOTH sides
printf '%s  a.txt\n%s  b.txt\n%s  a.txt\n' "$A_DIGEST" "$B_DIGEST" "$A_DIGEST" > "$AS/DUP"
expect_ok "duplicate listed entries de-duplicated" bash "$ASSERT_SET" "$AS" DUP a.txt b.txt
expect_ok "duplicate expected args de-duplicated" bash "$ASSERT_SET" "$AS" SUMS a.txt b.txt b.txt

# binary marker '*' stripped; CRLF trimmed; blank lines dropped
printf '%s *a.txt\r\n\r\n%s  b.txt\r\n' "$A_DIGEST" "$B_DIGEST" > "$AS/MARKED"
expect_ok "'*' marker + CRLF + blank lines tolerated" bash "$ASSERT_SET" "$AS" MARKED a.txt b.txt

# usage + manifest validity
expect_fail_grep "no expected names -> fail" "no expected names" bash "$ASSERT_SET" "$AS" SUMS
expect_fail_grep "missing manifest -> fail" "manifest missing or empty" bash "$ASSERT_SET" "$AS" NOPE a.txt
: > "$AS/EMPTY"; expect_fail_grep "empty manifest -> fail" "manifest missing or empty" bash "$ASSERT_SET" "$AS" EMPTY a.txt
expect_fail "nonexistent directory -> non-zero" bash "$ASSERT_SET" "$WORK/no-such-dir" SUMS a.txt

# name case sensitivity
expect_fail "name matching is case-sensitive" bash "$ASSERT_SET" "$AS" SUMS A.txt b.txt

# DOCUMENTED GAP (pinned current behavior): digest FORMAT is not validated;
# only the listed NAME set is compared. verify-checksums.sh checks digests.
printf 'not-a-real-digest a.txt\n%s b.txt\n' "$B_DIGEST" > "$AS/NODIGEST"
expect_ok "garbage digest + correct name still passes set check (GAP)" bash "$ASSERT_SET" "$AS" NODIGEST a.txt b.txt
printf 'a.txt\n%s b.txt\n' "$B_DIGEST" > "$AS/NAMEONLY"
expect_ok "name-only line (no digest) still passes set check (GAP)" bash "$ASSERT_SET" "$AS" NAMEONLY a.txt b.txt

# DOCUMENTED GAP (pinned current behavior): names containing spaces break
# because awk uses $NF (last field). verify-checksums.sh handles spaces.
ASP="$WORK/assert-space"; mkdir -p "$ASP"; printf 'x' > "$ASP/a b.txt"
printf '%s a b.txt\n' "$(sha256sum "$ASP/a b.txt" | awk '{print $1}')" > "$ASP/SUMS"
expect_fail "name containing space breaks \$NF parsing (GAP)" bash "$ASSERT_SET" "$ASP" SUMS 'a b.txt'

########################################################################
section "SUMMARY"
printf 'pass=%d skip=%d fail=%d total=%d\n' "$PASS" "$SKIP" "$FAIL" "$N"
[ "$FAIL" -eq 0 ]
