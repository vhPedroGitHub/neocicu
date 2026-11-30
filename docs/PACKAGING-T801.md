# T-801 cross-platform packages

The release workflow builds the artifacts below from the tagged Cargo binaries.
The non-publishing packaging workflow uses the same build and packaging commands
with a fixture version. Published files depend on the workflow used at each tag.

| Platform | Portable | Native packages |
|---|---|---|
| Linux x86_64 | `.tar.gz` | amd64 `.deb`, `.rpm`, `.AppImage` |
| Windows x86_64 | `.tar.gz`, `.zip` | WiX `.msi`, NSIS `-setup.exe` |
| macOS Apple Silicon and Intel | per-architecture `.tar.gz` | universal `.app.zip`, `.dmg` |

All packages include `neocicu`, `neocicu-cli`, `neocicu-mcp`, the license and
the readme. The platform manifest lists each expected payload by name. The
release job validates the downloaded checksums and expected filename set before
publishing a combined SHA-256 manifest that also covers the SBOM.

## Linux

`scripts/package-deb.sh TAG BIN_DIR OUT_DIR` derives linked-library
dependencies with `dpkg-shlibdeps` and includes dependencies loaded
dynamically by the GUI stack. The package contains no maintainer scripts.
Packaging verification reads the metadata, extracts the files, and invokes the
CLI from the extracted directory.

`scripts/packaging/installers.py` packages an RPM with `rpmbuild` and creates
the AppImage from an AppDir. The AppImage tool and runtime are fetched by
specific release version and verified against pinned SHA-256 digests before
use. Verification extracts the AppImage and checks its entry point and
payload executables. Both formats use the staged Linux binaries and expect
a compatible host C library, graphics stack and dynamically loaded GUI
libraries. The AppImage packages the application binaries and desktop
metadata.

## Windows

The MSI uses WiX 3 from the runner's `WIX` installation, uses a per-machine
installation scope and supports MSI upgrades. NSIS 3.11 builds an unsigned
per-user installer for fresh installations. For installation constraints and
manual verification, see [Windows NSIS smoke testing](../scripts/packaging/WINDOWS-NSIS-SMOKE.md).

## macOS

The Apple Silicon job builds both targets, combines each pair of binaries
with `lipo`, and verifies the resulting architecture slices. The app bundle
uses ad-hoc signatures and is published as a ZIP and inside a UDZO disk
image. The workflow verifies the app signatures and disk image. Developer
ID signatures and notarization are tracked in T-802.

## Verification

`.github/workflows/packaging-verify.yml` runs on native platform runners with
read-only repository permissions. It builds packages, checks archive integrity
and verifies SHA-256 manifests. The workflow does not publish artifacts.
