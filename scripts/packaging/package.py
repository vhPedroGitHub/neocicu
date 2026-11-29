#!/usr/bin/env python3
"""Build release packages from Cargo binaries and verify release asset manifests."""

import argparse
import hashlib
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
import urllib.request

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BINARIES = ("neocicu", "neocicu-cli", "neocicu-mcp")
DOCS = ("LICENSE", "README.md")
FORMATS = {
    "linux-x86_64": (".AppImage", ".deb", ".rpm", ".tar.gz"),
    "windows-x86_64": (".msi", "-setup.exe", ".zip"),
    "macos-universal": (".dmg", ".app.zip"),
}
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


def checksums(directory, names):
    lines = []
    for name in sorted(names):
        path = directory / name
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing or empty release asset: {path}")
        lines.append(f"{digest(path)}  {name}\n")
    return "".join(lines).encode("ascii")


def stage_payload(binaries, docs, bin_dir, extension=""):
    binaries.mkdir(parents=True)
    docs.mkdir(parents=True, exist_ok=True)
    for name in BINARIES:
        filename = name + extension
        shutil.copy2(bin_dir / filename, binaries / filename)
        (binaries / filename).chmod(0o755)
    for filename in DOCS:
        shutil.copy2(ROOT / filename, docs / filename)


def package_linux(tag, bin_dir, work, output):
    base = f"neocicu-{tag}-linux-x86_64"
    version = tag[1:]

    portable = work / base
    stage_payload(portable, portable, bin_dir)
    run("tar", "-czf", output / f"{base}.tar.gz", "-C", work, base)

    payload = work / "payload"
    stage_payload(payload / "usr/bin", payload / "usr/share/doc/neocicu", bin_dir)
    desktop = payload / "usr/share/applications/neocicu.desktop"
    icon = payload / "usr/share/icons/hicolor/scalable/apps/neocicu.svg"
    for source, dest in ((HERE / "neocicu.desktop", desktop), (ROOT / "landing/assets/logo.svg", icon)):
        dest.parent.mkdir(parents=True)
        shutil.copy2(source, dest)

    # Build the RPM before adding Debian-specific metadata to the shared payload.
    run(
        "rpmbuild", "-bb", "--target", "x86_64",
        "--define", f"_topdir {work / 'rpm'}", "--define", f"_sourcedir {work}",
        "--define", f"release_version {version}", HERE / "neocicu.spec",
    )
    shutil.move(work / f"rpm/RPMS/x86_64/neocicu-{version}-1.x86_64.rpm", output / f"{base}.rpm")

    debian = payload / "DEBIAN"
    debian.mkdir()
    # Derive minimum versions for linked libraries from the build host's package metadata.
    source_control = work / "debian/control"
    source_control.parent.mkdir()
    source_control.write_text("Source: neocicu\n\nPackage: neocicu\n", encoding="utf-8")
    linked = subprocess.check_output(
        ["dpkg-shlibdeps", "--ignore-missing-info", "-O", "-T/dev/null",
         *(payload / "usr/bin" / name for name in BINARIES)],
        cwd=work,
        text=True,
    ).strip().removeprefix("shlibs:Depends=")
    if not linked.startswith("libc6 ") and ", libc6 " not in linked:
        raise ValueError(f"Could not determine Debian shared library dependencies: {linked}")
    (debian / "control").write_text(
        f"Package: neocicu\nVersion: {version}\nArchitecture: amd64\n"
        "Maintainer: Neocicu <vhPedroGitHub@users.noreply.github.com>\n"
        "Homepage: https://github.com/vhPedroGitHub/neocicu\n"
        "Section: electronics\nPriority: optional\n"
        f"Depends: {linked}, libxkbcommon0\n"
        "Description: Electronics design and simulation\n"
        " Neocicu desktop application, command-line interface, and MCP server.\n",
        encoding="utf-8",
    )
    run("dpkg-deb", "--root-owner-group", "--build", payload, output / f"{base}.deb")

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
    run(
        tool, "--appimage-extract-and-run", "--runtime-file", work / "runtime-x86_64",
        appdir, output / f"{base}.AppImage", env={**os.environ, "ARCH": "x86_64"},
    )


def package_windows(tag, bin_dir, work, output):
    base = f"neocicu-{tag}-windows-x86_64"
    version = tag[1:]
    if any(int(part) > limit for part, limit in zip(version.split("."), (255, 255, 65535))):
        raise ValueError("Release version exceeds Windows Installer version limits")
    payload = work / "payload"
    stage_payload(payload, payload, bin_dir, ".exe")
    shutil.make_archive(str(output / base), "zip", payload)

    wix = Path(os.environ["WIX"]) / "bin"
    run(
        wix / "candle.exe", "-arch", "x64", f"-dReleaseVersion={version}",
        "-out", "neocicu.wixobj", HERE / "neocicu.wxs", cwd=work,
    )
    run(wix / "light.exe", "-out", output / f"{base}.msi", "neocicu.wixobj", cwd=work)

    # Keep payload paths relative to the staged script for makensis.
    shutil.copy2(HERE / "neocicu.nsi", work / "neocicu.nsi")
    makensis = Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
    run(makensis, f"/DOUTPUT={output / (base + '-setup.exe')}", f"/DVERSION={version}",
        "neocicu.nsi", cwd=work)


def package_macos(tag, arm_dir, intel_dir, work, output):
    base = f"neocicu-{tag}-macos-universal"
    volume = work / "dmg"
    app = volume / "Neocicu.app"
    binaries = app / "Contents/MacOS"
    binaries.mkdir(parents=True)
    resources = app / "Contents/Resources"
    resources.mkdir()
    for name in BINARIES:
        run("lipo", "-verify_arch", "arm64", arm_dir / name)
        run("lipo", "-verify_arch", "x86_64", intel_dir / name)
        binary = binaries / name
        run("lipo", "-create", arm_dir / name, intel_dir / name, "-output", binary)
        run("lipo", "-verify_arch", "arm64", "x86_64", binary)
        binary.chmod(0o755)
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


def asset_names(tag, platform):
    return [f"neocicu-{tag}-{platform}{suffix}" for suffix in FORMATS[platform]]


def build(args):
    with tempfile.TemporaryDirectory(prefix="neocicu-package-") as directory:
        work = Path(directory)
        output = work / "output"
        output.mkdir()
        if args.platform == "linux-x86_64":
            package_linux(args.tag, args.bin_dir, work, output)
        elif args.platform == "windows-x86_64":
            package_windows(args.tag, args.bin_dir, work, output)
        else:
            if args.intel_bin_dir is None:
                raise ValueError("--intel-bin-dir is required to build the universal app")
            package_macos(args.tag, args.bin_dir, args.intel_bin_dir, work, output)
        names = asset_names(args.tag, args.platform)
        (output / "SHA256SUMS").write_bytes(checksums(output, names))
        # Copy only the public assets, omitting native tool logs and intermediates.
        args.output.mkdir()
        for name in [*names, "SHA256SUMS"]:
            shutil.copy2(output / name, args.output / name)


def collect(args):
    assets = []
    for platform in FORMATS:
        source = args.artifacts / f"neocicu-{platform}"
        names = asset_names(args.tag, platform)
        if (source / "SHA256SUMS").read_bytes() != checksums(source, names):
            raise ValueError(f"Invalid SHA256SUMS for {platform}")
        assets.extend(source / name for name in names)
    args.output.mkdir(exist_ok=True)
    for path in assets:
        shutil.copy2(path, args.output / path.name)
    (args.output / "SHA256SUMS").write_bytes(checksums(args.output, [path.name for path in assets]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    package = commands.add_parser("build")
    package.add_argument("platform", choices=FORMATS)
    package.add_argument("bin_dir", type=Path)
    package.add_argument("--intel-bin-dir", type=Path)
    package.set_defaults(action=build)
    gather = commands.add_parser("collect")
    gather.add_argument("artifacts", type=Path)
    gather.set_defaults(action=collect)
    for command in (package, gather):
        command.add_argument("--tag", required=True)
        command.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.tag):
        parser.error("tag must have the form vMAJOR.MINOR.PATCH")
    try:
        args.action(args)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Packaging failed: {error}\n")


if __name__ == "__main__":
    main()
