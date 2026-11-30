#!/usr/bin/env python3
"""Build native installers from prebuilt Neocicu release binaries."""

import argparse
import hashlib
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BINARIES = ("neocicu", "neocicu-cli", "neocicu-mcp")
DOCS = ("LICENSE", "README.md")
APPIMAGE_TOOLS = {
    "appimagetool": (
        "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage",
        "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0",
    ),
    "runtime-x86_64": (
        "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
        "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
    ),
}


def run(*command, **kwargs):
    subprocess.run(command, check=True, **kwargs)


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def stage_payload(binaries, docs, bin_dir, extension=""):
    binaries.mkdir(parents=True)
    docs.mkdir(parents=True, exist_ok=True)
    for name in BINARIES:
        filename = name + extension
        source = bin_dir / filename
        if not source.is_file() or source.stat().st_size == 0:
            raise ValueError(f"Missing or empty binary: {source}")
        shutil.copy2(source, binaries / filename)
        (binaries / filename).chmod(0o755)
    for filename in DOCS:
        shutil.copy2(ROOT / filename, docs / filename)


def package_linux(tag, bin_dir, work, output):
    base = f"neocicu-{tag}-linux-x86_64"
    version = tag[1:]

    payload = work / "payload"
    stage_payload(payload / "usr/bin", payload / "usr/share/doc/neocicu", bin_dir)
    desktop = payload / "usr/share/applications/neocicu.desktop"
    icon = payload / "usr/share/icons/hicolor/scalable/apps/neocicu.svg"
    for source, dest in ((HERE / "neocicu.desktop", desktop), (ROOT / "landing/assets/logo.svg", icon)):
        dest.parent.mkdir(parents=True)
        shutil.copy2(source, dest)

    run(
        "rpmbuild", "-bb", "--target", "x86_64",
        "--define", f"_topdir {work / 'rpm'}", "--define", f"_sourcedir {work}",
        "--define", f"release_version {version}", HERE / "neocicu.spec",
    )
    rpm = work / f"rpm/RPMS/x86_64/neocicu-{version}-1.x86_64.rpm"
    run("rpm", "-qpl", rpm)
    shutil.move(rpm, output / f"{base}.rpm")

    appdir = work / "Neocicu.AppDir"
    stage_payload(appdir / "usr/bin", appdir / "usr/share/doc/neocicu", bin_dir)
    shutil.copy2(desktop, appdir / desktop.name)
    shutil.copy2(icon, appdir / icon.name)
    shutil.copy2(HERE / "AppRun", appdir / "AppRun")
    (appdir / "AppRun").chmod(0o755)
    for filename, (url, expected) in APPIMAGE_TOOLS.items():
        dest = work / filename
        with urllib.request.urlopen(url, timeout=60) as source, dest.open("wb") as file:
            shutil.copyfileobj(source, file)
        if digest(dest) != expected:
            raise ValueError(f"Unexpected SHA-256 for {filename}")
    tool = work / "appimagetool"
    tool.chmod(0o755)
    appimage = output / f"{base}.AppImage"
    run(
        tool, "--appimage-extract-and-run", "--runtime-file", work / "runtime-x86_64",
        appdir, appimage, env={**os.environ, "ARCH": "x86_64"},
    )
    appimage.chmod(0o755)
    run(appimage, "--appimage-extract", cwd=work, stdout=subprocess.DEVNULL)
    for path in ("AppRun", *(f"usr/bin/{binary}" for binary in BINARIES)):
        if not os.access(work / "squashfs-root" / path, os.X_OK):
            raise ValueError(f"Missing executable in AppImage: {path}")


def package_windows(tag, bin_dir, work, output):
    base = f"neocicu-{tag}-windows-x86_64"
    version = tag[1:]
    if any(int(part) > limit for part, limit in zip(version.split("."), (255, 255, 65535))):
        raise ValueError("Release version exceeds Windows Installer version limits")
    payload = work / "payload"
    stage_payload(payload, payload, bin_dir, ".exe")

    wix = Path(os.environ["WIX"]) / "bin"
    run(
        wix / "candle.exe", "-arch", "x64", f"-dReleaseVersion={version}",
        "-out", "neocicu.wixobj", HERE / "neocicu.wxs", cwd=work,
    )
    run(wix / "light.exe", "-out", output / f"{base}.msi", "neocicu.wixobj", cwd=work)

    makensis = Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
    version_output = subprocess.check_output([makensis, "/VERSION"], text=True).strip()
    if not re.fullmatch(r"v?3\.11(?:\.0)?", version_output):
        raise ValueError(f"Expected NSIS 3.11; got {version_output!r}")
    run(
        sys.executable, HERE / "windows-nsis.py", "--bin-dir", payload,
        "--output", output / f"{base}-setup.exe", "--tag", tag,
        "--makensis", makensis,
    )


def package_macos(tag, arm_dir, intel_dir, work, output):
    base = f"neocicu-{tag}-macos-universal"
    volume = work / "dmg"
    app = volume / "Neocicu.app"
    binaries = app / "Contents/MacOS"
    binaries.mkdir(parents=True)
    resources = app / "Contents/Resources"
    resources.mkdir()
    for name in BINARIES:
        run("lipo", arm_dir / name, "-verify_arch", "arm64")
        run("lipo", intel_dir / name, "-verify_arch", "x86_64")
        binary = binaries / name
        run("lipo", "-create", arm_dir / name, intel_dir / name, "-output", binary)
        run("lipo", binary, "-verify_arch", "arm64", "x86_64")
        binary.chmod(0o755)
        # Ad-hoc signatures support local execution of rebuilt ARM Mach-O files.
        run("codesign", "--force", "--sign", "-", binary)
    for name in DOCS:
        shutil.copy2(ROOT / name, resources / name)
    with (app / "Contents/Info.plist").open("wb") as file:
        plistlib.dump({
            "CFBundleDisplayName": "Neocicu",
            "CFBundleName": "Neocicu",
            "CFBundleIdentifier": "io.github.vhpedrogithub.neocicu",
            "CFBundleExecutable": "neocicu",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": tag[1:],
            "CFBundleVersion": tag[1:],
            "NSHighResolutionCapable": True,
        }, file)
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--deep", "--strict", app)
    run("ditto", "-c", "-k", "--keepParent", app, output / f"{base}.app.zip")
    (volume / "Applications").symlink_to("/Applications")
    run("hdiutil", "create", "-volname", "Neocicu", "-srcfolder", volume,
        "-format", "UDZO", output / f"{base}.dmg")
    run("hdiutil", "verify", output / f"{base}.dmg")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=("linux-x86_64", "windows-x86_64", "macos-aarch64"))
    parser.add_argument("tag")
    parser.add_argument("bin_dir", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--intel-bin-dir", type=Path)
    args = parser.parse_args()
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.tag):
        parser.error("tag must have the form vMAJOR.MINOR.PATCH")
    try:
        output = args.output.resolve(strict=True)
        binaries = args.bin_dir.resolve(strict=True)
        with tempfile.TemporaryDirectory(prefix=".neocicu-installers-", dir=output) as stage:
            work = Path(stage)
            staged_output = work / "output"
            staged_output.mkdir()
            if args.platform == "linux-x86_64":
                package_linux(args.tag, binaries, work, staged_output)
            elif args.platform == "windows-x86_64":
                package_windows(args.tag, binaries, work, staged_output)
            else:
                if args.intel_bin_dir is None:
                    parser.error("--intel-bin-dir is required for the universal macOS installer")
                intel = args.intel_bin_dir.resolve(strict=True)
                package_macos(args.tag, binaries, intel, work, staged_output)
            for artifact in staged_output.iterdir():
                artifact.replace(output / artifact.name)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Packaging failed: {error}\n")


if __name__ == "__main__":
    main()
