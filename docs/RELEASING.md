# Releasing

## Version policy

The application follows Semantic Versioning (`MAJOR.MINOR.PATCH`), with
release tags named `vMAJOR.MINOR.PATCH`. While the project is pre-1.0, the
`0.MINOR.PATCH` version communicates that the public API and behavior may
still change; breaking changes should still be called out explicitly.

Keep the three compatibility surfaces independent:

- **Application version** identifies a Neocicu application release. Workspace
  crate versions mirror this version unless a crate is intentionally published
  and given its own policy.
- **`.ncic` format version** identifies the persisted document format. It is
  independent of the application version; incompatible format changes require
  a format-version change and a migration or a clearly documented reason that
  migration is unavailable.
- **MCP schema version** identifies the MCP contract exposed by the server.
  It is independent of both the application and file-format versions. Breaking
  contract changes require an appropriate schema/version change and migration
  or compatibility plan.

Do not infer compatibility between these numbers: changing one does not
automatically require changing the others. Record user-visible changes in the
changelog and document compatibility or migration implications.

`CHANGELOG.md` records the published **0.1.0 scaffold**, **0.1.1 supply-chain
hardening**, **0.1.2 library resolution**, **0.1.3 workspace variants** and
**0.1.4 undo/redo integration** and **0.1.5 component library** releases.
Keep an `[Unreleased]` section for unreleased work and follow
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); only move entries
into a dated version section when preparing that release.

Tag releases from `main` only after the release PR is accepted and CI passes.
See [Observability policy](OBSERVABILITY.md) for the implemented local logging,
error and privacy rules.

## Current release reality

Tags through `v0.1.5` publish portable `.tar.gz` archives for Linux x86_64,
Windows x86_64 and macOS x86_64/aarch64, per-target `SHA256SUMS` files and a
CycloneDX SBOM; they do **not** contain the T-801 additions below.
**Newly tagged releases built by this `release.yml`** additionally produce a
Windows portable `.zip` and a combined `SHA256SUMS` manifest covering the
archives and SBOM, not the checksum manifests themselves. They also verify
outputs before publication and use reproducible archive metadata where GNU tar
is available (T-801; see
[Artifacts](#artifacts-t-801)).
**Original T-801 installer acceptance is retained** (per-platform installers +
checksums; see `tasks/T-801.md`); the hardened portable slice above is a
slice, **not task closure**. No tag yet publishes per-OS installers or
signed/notarized binaries; those remain outstanding, not shipped.
The items below marked as targets are **not shipped** and must not be reported
as done before their checks exist: **per-OS installers remain outstanding
T-801 work** (see [PACKAGING-T801](PACKAGING-T801.md)); signing / notarization
belong to T-802; auto-update belongs to T-803; landing-download wiring belongs
to T-804.

## Flow

1. `release/X.Y.Z` from `develop`; stabilize; bump versions; update `CHANGELOG.md`.
2. PR `release/X.Y.Z` → `main`. CI green.
3. Merge; **tag** `vX.Y.Z` on `main`.
4. `release.yml` runs:
   - cross-platform build (linux/windows/macos arm64+x86);
   - portable archives (`scripts/package-portable.sh`); no installers
     produced by this workflow yet (original T-801 installer acceptance
     retained + proposed in `docs/PACKAGING-T801.md`);
     signing/notarization are targets (T-802);
   - **checksums** (`scripts/checksums.sh` + `scripts/verify-checksums.sh`);
     SBOM; **changelog** from merged PRs + `T-XXX` refs;
   - **GitHub Release** + artifacts;
   - **mark tasks done**: `node scripts/mark-tasks.mjs` scans merged commits/PRs
     for `Closes T-XXX`, sets `status: done`, regenerates cards/board, opens a
     PR back to `develop`. ("release marcando tasks".)
   - landing download links resolve dynamically from GitHub Releases; Pages
     redeploys from `main`. Checksum display polish remains a T-804 target.
5. Back-merge `main` → `develop`.
6. `hotfix/*` for urgent patches → `main` + `vX.Y.Z+1` + back-merge.

## Versioning

- Application/crate versions, `.ncic` format version, and MCP schema version
  follow the independent policies above.
- **MSRV** pinned in `rust-toolchain.toml` + `rust-version`.

## Artifacts (T-801)

This `release.yml` builds portable archives, checksums and the SBOM (no
signing). The artifact list applies to tags built with this workflow version;
see [GitHub Releases](https://github.com/vhPedroGitHub/neocicu/releases) for
published downloads. **No per-OS
installer is produced yet**; original T-801 installer acceptance is retained
and a smallest-slice proposal is in [PACKAGING-T801](PACKAGING-T801.md).
Packaging logic lives in `scripts/package-portable.sh`, `scripts/checksums.sh`,
`scripts/verify-checksums.sh` and is verified before artifacts are uploaded
and before the GitHub Release is created. `scripts/mark-tasks.mjs` still marks
`Closes T-XXX` tasks done.

**Shipped per platform** (`linux-x86_64`, `windows-x86_64`, `macos-aarch64`,
`macos-x86_64`), archives named `neocicu-<tag>-<platform>.tar.gz` (and
`.zip` on Windows), each containing
`neocicu`, `neocicu-mcp`, `neocicu-cli`, `LICENSE`, `README.md`
(`.exe` suffixes on Windows):

| Artifact | Platforms | Notes |
|---|---|---|
| `neocicu-<tag>-<platform>.tar.gz` | all four | portable archive |
| `neocicu-<tag>-<platform>.zip` | `windows-x86_64` | portable Windows zip |
| `neocicu_X.Y.Z_amd64.deb` | `linux-x86_64` | **unsigned** Linux amd64 `.deb`, no maintainer scripts; runtime `Depends` derived via `dpkg-shlibdeps`; see `docs/PACKAGING-T801.md` |
| `SHA256SUMS-<platform>.txt` | all four | per-platform SHA-256 manifest; one line per artifact on that platform (`.tar.gz`, `.zip`, `.deb`) |
| `SHA256SUMS` | release-wide | combined SHA-256 manifest over all payload artifacts, incl. SBOM |
| `neocicu-rust-sbom.tar.gz` | release-wide | CycloneDX 1.5 SBOM, one JSON per workspace crate; see below |

`.tar.gz` output uses deterministic metadata (sorted names, `mtime=@0`, owner
`0`) when GNU tar is available; not guaranteed bit-for-bit on bsdtar platforms.

`neocicu-rust-sbom.tar.gz` contains per-crate CycloneDX JSON from the tagged
workspace. Publication requires the [supply-chain checks](../SECURITY.md#ci-and-release-inventory)
to pass. The released SBOM's SHA-256 is in the combined `SHA256SUMS`. The
supply-chain job additionally generates `neocicu-rust-sbom.tar.gz.sha256`
**before** artifact upload; `release.yml` verifies the downloaded SBOM against
it before publication.

**Verifying downloads.** Download release assets into one directory, then:

```bash
sha256sum -c SHA256SUMS                  # combined manifest (all payloads)
sha256sum -c SHA256SUMS-<platform>.txt   # one platform
# macOS: shasum -a 256 -c ...
```

Checksums detect corruption/modification in transit; they are **not** signatures
and do not authenticate the publisher (that is T-802).

**Original T-801 installer acceptance retained; one installer now produced:**
Linux amd64 unsigned `.deb` (above). **Outstanding:** Linux `.AppImage`/`.rpm`;
Windows `.msi`/`.exe`(NSIS); macOS `.dmg`/`.app`/universal binary.
(Windows `.zip` above is a portable archive, not an installer.) Reuse +
remaining smallest-scope notes: [PACKAGING-T801](PACKAGING-T801.md).
**Deferred to other tasks:** signed artifacts (T-802); notarization (T-802);
package-manager repositories; auto-update (T-803); landing-download changes
(T-804).

## Signing (T-802)

Windows Authenticode; macOS notarization; Linux signing. Secrets in GitHub
Secrets; never committed. Verify before publish.

## Auto-update (T-803)

In-app update from GitHub Releases; signed; delta; rollback; opt-in.

## Landing

Release → latest-links + version on landing (T-804). Pages deploy.
