#!/usr/bin/env python3
"""Build an unsigned, per-user Windows NSIS installer from prebuilt x86_64 binaries."""

import argparse
import base64
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PAYLOAD_FILES = ("neocicu.exe", "neocicu-cli.exe", "neocicu-mcp.exe", "LICENSE", "README.md")
HELPER_FILE = "remove-owned-shortcut.ps1"
TAG_PATTERN = re.compile(r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\Z")


def validate_inputs(bin_dir: Path) -> None:
    if not bin_dir.is_dir():
        raise ValueError(f"binary directory does not exist: {bin_dir}")
    for name in PAYLOAD_FILES:
        path = bin_dir / name
        if path.is_symlink() or not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"missing, empty, or non-regular input file: {path}")
    for name in PAYLOAD_FILES[:3]:
        data = (bin_dir / name).read_bytes()
        if len(data) < 64 or data[:2] != b"MZ":
            raise ValueError(f"not a Windows PE executable (missing MZ header): {bin_dir / name}")
        pe_offset = int.from_bytes(data[0x3C:0x40], "little")
        if pe_offset + 6 > len(data) or data[pe_offset:pe_offset + 4] != b"PE\0\0":
            raise ValueError(f"not a Windows PE executable (missing PE signature): {bin_dir / name}")
        machine = int.from_bytes(data[pe_offset + 4:pe_offset + 6], "little")
        if machine != 0x8664:
            raise ValueError(f"executable is not x86_64 (COFF machine 0x{machine:04x}): {bin_dir / name}")


def build(bin_dir: Path, output: Path, tag: str, makensis: str) -> None:
    if not TAG_PATTERN.fullmatch(tag):
        raise ValueError("tag must have the form vMAJOR.MINOR.PATCH")
    validate_inputs(bin_dir)
    output = Path(os.path.abspath(output.expanduser()))
    if output.suffix.lower() != ".exe":
        raise ValueError("output must have an .exe suffix")
    if output.exists() or output.is_symlink():
        raise ValueError(f"refusing to overwrite existing output: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    # Canonicalize only the parent: resolving the final component first would
    # follow a dangling output symlink and could write through it.
    output = output.parent.resolve(strict=True) / output.name
    if output.exists() or output.is_symlink():
        raise ValueError(f"refusing to overwrite existing output: {output}")

    with tempfile.TemporaryDirectory(prefix=".neocicu-nsis-", dir=output.parent) as temporary:
        stage = Path(temporary)
        payload = stage / "payload"
        payload.mkdir()
        for name in PAYLOAD_FILES:
            shutil.copyfile(bin_dir / name, payload / name)
        helper = base64.b64encode((HERE / HELPER_FILE).read_bytes()).decode("ascii")
        helper_include = stage / "helper-embed.nsh"
        with helper_include.open("w", encoding="ascii", newline="\n") as file:
            for offset in range(0, len(helper), 320):
                file.write(f'  FileWriteUTF16LE $9 "{helper[offset:offset + 320]}"\n')
        staged_installer = stage / output.name
        command = [
            makensis,
            f"/DOUTPUT={staged_installer}",
            f"/DPAYLOAD={payload}",
            f"/DVERSION={tag[1:]}",
            f"/DHELPER_EMBED_NSH={helper_include}",
            str(HERE / "neocicu.nsi"),
        ]
        subprocess.run(command, cwd=stage, check=True)
        if not staged_installer.is_file() or staged_installer.stat().st_size == 0:
            raise ValueError(f"makensis did not produce a non-empty installer: {staged_installer}")
        try:
            # Same-volume hard-link creation is atomic and never replaces an
            # output created by another process after the initial preflight.
            os.link(staged_installer, output)
        except FileExistsError as error:
            raise ValueError(f"refusing to overwrite output created during packaging: {output}") from error


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", required=True, type=Path, help="directory containing the three prebuilt .exe files and docs")
    parser.add_argument("--output", required=True, type=Path, help="new installer .exe path; existing files are never overwritten")
    parser.add_argument("--tag", required=True, help="version tag in vMAJOR.MINOR.PATCH form")
    parser.add_argument("--makensis", default="makensis", help="makensis executable (or its explicit path)")
    args = parser.parse_args()
    try:
        build(args.bin_dir, args.output, args.tag, args.makensis)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Windows NSIS packaging failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
