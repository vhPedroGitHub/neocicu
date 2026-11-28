# Releasing

Semver. `vMAJOR.MINOR.PATCH`. Keep-a-changelog. Tag cut from `main`.

## Flow

1. `release/X.Y.Z` from `develop`; stabilize; bump versions; update `CHANGELOG.md`.
2. PR `release/X.Y.Z` → `main`. CI green.
3. Merge; **tag** `vX.Y.Z` on `main`.
4. `release.yml` runs:
   - cross-platform build (linux/windows/macos arm64+x86);
   - package (see T-801); **sign + notarize** (T-802);
   - **checksums**; SBOM; **changelog** from merged PRs + `T-XXX` refs;
   - **GitHub Release** + artifacts;
   - **mark tasks done**: `node scripts/mark-tasks.mjs` scans merged commits/PRs
     for `Closes T-XXX`, sets `status: done`, regenerates cards/board, opens a
     PR back to `develop`. ("release marcando tasks".)
   - landing download links refresh (T-804); Pages redeploy.
5. Back-merge `main` → `develop`.
6. `hotfix/*` for urgent patches → `main` + `vX.Y.Z+1` + back-merge.

## Versioning

- **Crate versions** mirror app version; `workspace.package.version`.
- **File format** `.ncic` `FORMAT_ID` versioned independently + migrations.
- **MCP schema** versioned independently.
- **MSRV** pinned in `rust-toolchain.toml` + `rust-version`.

## Artifacts (T-801)

- Linux: `.AppImage`, `.deb`, `.rpm`, portable `.tar.gz`.
- Windows: `.msi`, `.exe`, portable `.zip`.
- macOS: `.dmg`, `.app`, universal (arm64+x86_64).
- `SHA256SUMS`; signatures; `SBOM` (CycloneDX).

## Signing (T-802)

Windows Authenticode; macOS notarization; Linux signing. Secrets in GitHub
Secrets; never committed. Verify before publish.

## Auto-update (T-803)

In-app update from GitHub Releases; signed; delta; rollback; opt-in.

## Landing

Release → latest-links + version on landing (T-804). Pages deploy.
