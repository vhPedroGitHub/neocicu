# T-801 packaging — original acceptance, what ships now, smallest real unsigned proposal

Bounded note. No signing, no notarization, no auto-update, no landing changes
(T-802/T-803/T-804 out of scope).

## Original T-801 acceptance is retained

`tasks/T-801.md` (not edited here; coordinator owns the queue):

> **Linux AppImage/deb/rpm + portable, Windows MSI/NSIS + portable, macOS dmg +
> app + universal; checksums.**
> - [ ] installers per platform
> - [ ] checksums

**This branch is a hardened portable + integrity slice, not task closure.**
Checksums are done; **one installer is now produced (Linux amd64 unsigned
`.deb`); all other per-platform installer formats remain outstanding.** Nothing
here marks T-801 done. The original acceptance is retained and tracked below.

## Outputs configured in this workflow (not yet published)

Per platform `linux-x86_64`, `windows-x86_64`, `macos-aarch64`, `macos-x86_64`:
portable `.tar.gz`; Windows also `.zip`; `SHA256SUMS-<platform>.txt`;
combined `SHA256SUMS`; `neocicu-rust-sbom.tar.gz` (CycloneDX 1.5); upstream
SBOM `.sha256`. **Checksums requirement satisfied.** Windows `.zip` is a
*portable* archive, **not** an installer. **Linux amd64 unsigned `.deb`
(`scripts/package-deb.sh`, `neocicu_X.Y.Z_amd64.deb`)** is also built, added to
`SHA256SUMS-linux-x86_64.txt` + combined `SHA256SUMS`, with `Depends` derived
via `dpkg-shlibdeps`, no maintainer scripts, verified + install-smoke-tested on
a disposable runner. Non-publishing native verification:
`.github/workflows/packaging-verify.yml`.

## Original-format checklist — every original format still outstanding

| Platform | Portable | Original installer format | Status |
|---|---|---|---|
| Linux x86_64 | `.tar.gz` ✔ shipped | `.AppImage` | **outstanding** |
| Linux amd64 | `.tar.gz` ✔ + **`.deb` ✔ shipped (unsigned, no maintainer scripts)** | `.deb` | **done (slice)** |
| Linux x86_64 | `.tar.gz` ✔ shipped | `.rpm` | **outstanding** |
| Windows x86_64 | `.tar.gz` ✔ + `.zip` ✔ (portable) | `.msi` | **outstanding** |
| Windows x86_64 | `.tar.gz` ✔ + `.zip` ✔ (portable) | `.exe` (NSIS installer) | **outstanding** |
| macOS `.app`/`.dmg` | per-arch `.tar.gz` ✔ | `.app` | **outstanding** |
| macOS `.app`/`.dmg` | per-arch `.tar.gz` ✔ | `.dmg` | **outstanding** |
| macOS universal | per-arch `.tar.gz` ✔ | universal binary (`arm64`+`x86_64`, `lipo`) | **outstanding** |
| all | ✔ | checksums | ✔ shipped (SHA-256 + SBOM) |

Plus implicitly "unsigned" is current; **signing (T-802)** / **notarization
(T-802)** / **auto-update (T-803)** / **landing (T-804)** not in scope.

## Reusable installer work on `origin/feature/t-801-platform-packaging`

Read-only inspection (`git show origin/feature/t-801-platform-packaging:...`);
**not merged, not overriding this branch.** That divergent branch has:

- `scripts/packaging/package.py` — staging `BINARIES=(neocicu, neocicu-cli,
  neocicu-mcp)` + `DOCS=(LICENSE, README.md)`; SHA-256 `checksums` +
  `SHA256SUMS`; `collect` re-verifying per-platform `SHA256SUMS` then combined;
  `FORMATS` mapping; tag `vMAJOR.MINOR.PATCH` check. Reusable scaffolding.
  - **Linux**: portable `.tar.gz`; `.deb` (`dpkg-deb --root-owner-group
    --build`, `DEBIAN/control`, `dpkg-shlibdeps --ignore-missing-info -O`
    derived `Depends` + `libxkbcommon0`, `Section: electronics`, Homepage);
    `.rpm` (`rpmbuild -bb`, `_topdir`, `_sourcedir`, `release_version`);
    `.AppImage` (`AppRun`, `neocicu.desktop`, icon, `appimagetool`, type2
    `runtime-x86_64`, `--appimage-extract-and-run`, `ARCH=x86_64`,
    **pinned `appimagetool` + runtime SHA-256** verification, download).
  - **Windows**: portable `.zip`; `.msi` (WiX `neocicu.wxs`, `candle`+`light`,
    `WIX` env, `x64`, `Win64`, `UpgradeCode`, `MajorUpgrade`, version-limit
    `(255,255,65535)` check); `-setup.exe` (NSIS `neocicu.nsi`, `makensis`,
    `/DOUTPUT`, `/DVERSION`, `Unicode True`, `ProgramFiles(x86)\NSIS`,
    `$PROGRAMFILES64`, uninstall + HKLM registry key, `CreateShortcut`).
  - **macOS**: `.app` (`Contents/Info.plist` via `plistlib`, `CFBundle*`,
    `NSHighResolutionCapable`, `CFBundlePackageType=APPL`); universal
    (`lipo -create`, `lipo -verify_arch arm64`/`x86_64`); `.dmg`
    (`hdiutil create -format UDZO`, `hdiutil verify`, `ditto -c -k
    --keepParent`, `Applications` symlink, volname); `.app.zip`.
- `scripts/packaging/neocicu.nsi`, `scripts/packaging/neocicu.spec`,
  `scripts/packaging/neocicu.wxs`, `scripts/packaging/AppRun`,
  `scripts/packaging/neocicu.desktop` — templates reusable as-is.

**Caveats (honest):** that branch is divergent (also touches landing, tasks,
removes `scripts/generate-sbom.sh`/`install-supply-chain-tools.sh`, etc.); it
uses **`codesign --force --sign -` (ad-hoc signing)** on macOS — **not**
"unsigned" and not the same as T-802 signing; drop signing for an unsigned
proposal. It needs `rpmbuild`, WiX, `makensis`, network downloads (pinned),
`lipo`, `hdiutil`, `codesign`. None of this is wired here.

## Smallest real **unsigned** installer scope

Aligned with T-801 original acceptance; **no signing**; keep portable + SHA-256
+ SBOM; verify on native runners in `packaging-verify.yml`. Keep everything
else outstanding.

### Phase A — Linux amd64 `.deb` — **NOW BUILT (this slice)**

`scripts/package-deb.sh TAG BIN_DIR OUT_DIR`. Linux amd64, unsigned, no
maintainer scripts. Reuses reviewed ideas from origin
`scripts/packaging/package.py::package_linux` (not merged).

- Staging: `usr/bin/{neocicu,neocicu-mcp,neocicu-cli}` (mode 0755),
  `usr/share/doc/neocicu/{LICENSE,README.md}` (0644). **No `DEBIAN` extras,
  no `preinst`/`postinst`/`prerm`/`postrm`, no `conffiles`, no `triggers`.**
- `DEBIAN/control`: `Package: neocicu`, `Version` (= `TAG` w/o `v`, strict
  `X.Y.Z`), `Architecture: amd64`, `Maintainer`, `Installed-Size`, `Section:
  electronics`, `Priority: optional`, `Homepage`, `Description`.
- **Runtime `Depends`**: baseline `libc6`, `libgcc-s1`; **derived** via
  required `dpkg-shlibdeps --ignore-missing-info -O -T/dev/null` on all three
  amd64 ELF binaries (`ubuntu-latest`); derivation failure/empty output is fatal
  and its libc minimum is retained; **plus** known runtime
  libraries that egui/wgpu/winit need at runtime (`dlopen`'d X11/Wayland/EGL/
  Vulkan/`libxkbcommon`) and are NOT visible to `dpkg-shlibdeps`, as standard
  Debian package names (`libxkbcommon0`,
  `libxkbcommon-x11-0`, `libx11-6`, `libx11-xcb1`, `libxcb1`, `libxext6`,
  `libxi6`, `libxcursor1`, `libxrandr2`, `libwayland-client0`,
  `libwayland-egl1`, `libegl1`, `libvulkan1`);
  comma-joined, `LC_ALL=C` sorted, de-duplicated. `packaging-verify.yml`
  checks package metadata, extraction and CLI startup on Ubuntu; it does not
  install the package or modify the runner. Full apt dependency-resolution/
  installation and GUI/display runtime checks have **not** been run. The listed
  ELF `NEEDED` set of the release binary is
  `libgcc_s`, `libm`, `libc`, `ld-linux`; GUI/wgpu libs are `dlopen`'d, hence the extra `Depends`. eframe
  `accesskit` uses pure-Rust `zbus`/`accesskit_unix`, so no C `libdbus`/
  `libatspi` `Depends` (but a session bus + at-spi daemon is a runtime
  concern). A display server + GL/Vulkan stack is still a runtime requirement
  not fully expressible as `.deb` `Depends`. **No signing.**
- **Build**: requires `dpkg-deb`, `dpkg-shlibdeps` and `readelf` on
  `ubuntu-latest`; `dpkg-deb --root-owner-group --build`; no unvalidated
  archive fallback and no host package installation.
- **Output**: `neocicu_X.Y.Z_amd64.deb`. Added to Linux checksums
  (`SHA256SUMS-linux-x86_64.txt`), combined `SHA256SUMS`, exact-file-set,
  release assets; `.deb` integrity re-checked (`dpkg-deb` + extract smoke).
- **Verify** (`packaging-verify.yml` + `release.yml`, disposable runner):
  `dpkg-deb --info/--field/--contents`, no-maintainer-script scan,
  `Package`/`Version`/`Architecture`, `dpkg-deb -x` extract + `test -x` +
  run `neocicu-cli`, SHA-256. This is read-only with respect to system
  packages; it does not claim a full apt install/GUI runtime test.
- **Keep portable `.tar.gz`.** **No signing/notarization, no `apt` repo.**

### Phase B — one unsigned installer per platform (fuller "installers per platform")

- **Linux**: `.deb` (done); `.rpm` (`rpmbuild` + `neocicu.spec`, verify
  `rpmbuild`, no signing); `.AppImage` (`AppRun` + `neocicu.desktop` +
  `appimagetool`, **pinned** tool SHA-256, `--appimage-extract-and-run`, no
   signing).
- **Windows x86_64 `.exe` (NSIS)**: reuse `neocicu.nsi`, `makensis`
  `/DOUTPUT` `/DVERSION`, `Unicode True`, uninstall + registry; **unsigned**;
  verify `makensis` availability; **no Authenticode** (T-802).
  (`.msi` (WiX `neocicu.wxs`, `candle`/`light`) alternative; pick one; WiX
  licensing + `WIX` env noted.)
- **macOS**: `.app` bundle (`Contents/Info.plist`, `CFBundle*`; **no
  `codesign`**; **no notarization**) + `.dmg` (`hdiutil` UDZO + `hdiutil
  verify`); per-arch keep; **universal** (`lipo`, both arches) as a separate
  later step.

### Smallest-scope decision needed from coordinator
Which of: (1) Phase A only; (2) Phase B minimal-per-OS; (3) reuse origin
`package.py`. And Windows `.exe`-NSIS vs `.msi`, macOS `.app`-only vs `.dmg`,
universal macOS yes/no. **No installer format is claimed produced unless
`release.yml` actually builds + verifies it.**

## Review fixes applied this pass
- Require exact expected file set per downloaded per-platform manifest before
  regenerating combined checksums (`scripts/assert-checksum-file-set.sh`).
- Verify downloaded SBOM against upstream checksum generated before artifact
  upload (`supply-chain.yml` `SBOM checksum` → `neocicu-rust-sbom.tar.gz.sha256`;
  `release.yml` verifies).
- Validate ZIP integrity (`scripts/verify-zip.sh`; `7z t`/`unzip -t`/`zip -T`/
  PowerShell; not just `test -s`) on Windows packaging + re-check after
  download.
- Remove duplicate `### Changed` in `CHANGELOG.md` `[Unreleased]`.
- Preserve existing CI permissions (no `ci.yml` change; `contents: read`;
  `packaging-verify.yml` non-publishing, no `contents: write`, no secrets, no
  release/tag; SHA-pinned actions kept).

## Non-publishing verification workflow
`.github/workflows/packaging-verify.yml` (`workflow_dispatch` + path-filtered
PR): native `ubuntu-latest`/`windows-latest`/`macos-latest`, `permissions:
contents: read`, builds real binaries, runs `package-portable.sh`,
`checksums.sh`, `verify-checksums.sh`, `verify-zip.sh`,
`assert-checksum-file-set.sh`, `tar -tzf`. **No** `gh release`, **no** tag,
**no** `contents: write`, **no** `secrets`, **no** artifact upload. Not part of
normal CI.
