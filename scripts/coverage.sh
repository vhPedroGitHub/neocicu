#!/usr/bin/env bash
# Report-only coverage for the workspace. No Cargo dependencies, no network,
# no deletion: every write goes into a fresh run directory created by mktemp.
# Requires python3 and the `llvm-tools-preview` component of the active
# toolchain (`rustup component add llvm-tools-preview`). The script prints the
# run directory containing report.txt, lcov.info, html/index.html and test.log.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# NEOCICU_COVERAGE_DIR may only name a directory inside this repository. A
# symlink, the repository root, the home directory or an outside path is
# refused before anything is created. No pre-existing path is ever removed.
base="${NEOCICU_COVERAGE_DIR:-target/coverage}"
base_abs="$(python3 - "$base" "$root" <<'PY'
import os
import sys

base, root = sys.argv[1:]
root_real = os.path.realpath(root)
base_abs = os.path.abspath(base)
base_real = os.path.realpath(base_abs)
git_dir = os.path.join(root_real, ".git")

if os.path.islink(base_abs):
    raise SystemExit(f"error: coverage directory must not be a symlink: {base_abs}")
if base_real in (os.sep, root_real, os.path.realpath(os.path.expanduser("~"))):
    raise SystemExit(f"error: unsafe coverage directory: {base_abs} -> {base_real}")
if os.path.commonpath([base_real, root_real]) != root_real:
    raise SystemExit(
        f"error: coverage directory must resolve inside the repository: {base_abs} -> {base_real}"
    )
if os.path.commonpath([base_real, git_dir]) == git_dir:
    raise SystemExit(f"error: coverage directory must not be inside .git: {base_abs}")
print(base_abs)
PY
)"

mkdir -p "$base_abs"
run_dir="$(mktemp -d "$base_abs/run-XXXXXXXX")"
mkdir -p "$run_dir/profiles-compile" "$run_dir/profiles-runtime"

sysroot="$(rustc --print sysroot)"
host="$(rustc -vV | sed -n 's/^host: //p')"
bindir="$sysroot/lib/rustlib/$host/bin"
profdata="$bindir/llvm-profdata"
cov="$bindir/llvm-cov"

if [[ ! -x "$profdata" || ! -x "$cov" ]]; then
  echo "error: LLVM tools for $host not found in $bindir" >&2
  echo "install them with: rustup component add llvm-tools-preview" >&2
  exit 2
fi

export CARGO_INCREMENTAL=0
# A dedicated target dir means the objects and profiles all come from this
# invocation, so incremental builds cannot pair old objects with new profiles.
export CARGO_TARGET_DIR="$run_dir/target"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C instrument-coverage"

# Profiles from compiling proc-macros/build scripts are kept separate and are
# never merged into the report. Test binaries write runtime profiles only.
export LLVM_PROFILE_FILE="$run_dir/profiles-compile/%p-%m.profraw"
cargo test --offline --workspace --all-features --no-run --message-format=json > "$run_dir/test-binaries.json"
python3 - "$run_dir/test-binaries.json" "$run_dir/test-binaries.txt" <<'PY'
import json
import sys

source, destination = sys.argv[1:]
executables = []
seen = set()
with open(source, encoding="utf-8") as stream:
    for line in stream:
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "compiler-artifact":
            continue
        if not message.get("profile", {}).get("test"):
            continue
        executable = message.get("executable")
        if executable and executable not in seen:
            seen.add(executable)
            executables.append(executable)
if not executables:
    raise SystemExit("error: no instrumented test executables found")
with open(destination, "w", encoding="utf-8") as stream:
    stream.write("\n".join(executables) + "\n")
PY

export LLVM_PROFILE_FILE="$run_dir/profiles-runtime/%p-%m.profraw"
cargo test --offline --workspace --all-features 2>&1 | tee "$run_dir/test.log"

shopt -s nullglob
raw=("$run_dir"/profiles-runtime/*.profraw)
if (( ${#raw[@]} == 0 )); then
  echo "error: no runtime LLVM profiles written to $run_dir/profiles-runtime" >&2
  exit 1
fi
"$profdata" merge --sparse -o "$run_dir/default.profdata" "${raw[@]}"

object_args=()
while IFS= read -r object; do
  if [[ -n "$object" ]]; then
    object_args+=(--object "$object")
  fi
done < "$run_dir/test-binaries.txt"
# Keep the report scoped to this workspace, excluding dependencies and std.
ignore='(^|/)(rustc|registry|git|rustlib|rustup|\.cargo)/'

# Keep llvm-cov's stderr (including any mismatch warnings) with the report.
: > "$run_dir/llvm-cov.stderr"
"$cov" report "${object_args[@]}" \
  --instr-profile="$run_dir/default.profdata" \
  --ignore-filename-regex="$ignore" \
  2> >(tee "$run_dir/llvm-cov.stderr" >&2) | tee "$run_dir/report.txt"
"$cov" export "${object_args[@]}" \
  --instr-profile="$run_dir/default.profdata" \
  --format=lcov --ignore-filename-regex="$ignore" \
  2>> "$run_dir/llvm-cov.stderr" > "$run_dir/lcov.info"
"$cov" show "${object_args[@]}" \
  --instr-profile="$run_dir/default.profdata" \
  --format=html --output-dir="$run_dir/html" \
  --ignore-filename-regex="$ignore" \
  2>> "$run_dir/llvm-cov.stderr" > /dev/null

echo "COVERAGE_RUN_DIR=$run_dir"
echo "Coverage report (report-only; no threshold is enforced):"
echo "  $run_dir/report.txt"
echo "  $run_dir/lcov.info"
echo "  $run_dir/html/index.html"
echo "  $run_dir/test.log"
echo "  $run_dir/llvm-cov.stderr"
