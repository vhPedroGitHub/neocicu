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
CycloneDX SBOM. They do **not** publish installers or signed/notarized binaries.
The items below marked as targets belong to T-801/T-802/T-804 and must not be
reported as done before their checks exist.

## Flow

1. `release/X.Y.Z` from `develop`; stabilize; bump versions; update `CHANGELOG.md`.
2. PR `release/X.Y.Z` → `main`. CI green.
3. Merge; **tag** `vX.Y.Z` on `main`.
4. `release.yml` runs:
   - cross-platform build (linux/windows/macos arm64+x86);
   - portable archives now; installers/signing/notarization are targets (T-801/T-802);
   - **checksums**; SBOM; **changelog** from merged PRs + `T-XXX` refs;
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

- Published now: per-platform portable `.tar.gz`, per-target `SHA256SUMS`, SBOM.
- Targets, not published yet: Linux `.AppImage`/`.deb`/`.rpm`; Windows `.msi`/`.exe`;
  macOS `.dmg`/`.app` and a universal binary; signatures.
- `neocicu-rust-sbom.tar.gz` contains per-crate CycloneDX JSON from the tagged
  workspace. Publication requires the [supply-chain checks](../SECURITY.md#ci-and-release-inventory)
  to pass.

## Signing (T-802)

Windows Authenticode; macOS notarization; Linux signing. Secrets in GitHub
Secrets; never committed. Verify before publish.

## Auto-update (T-803)

In-app update from GitHub Releases; signed; delta; rollback; opt-in.

## Landing

Release → latest-links + version on landing (T-804). Pages deploy.
