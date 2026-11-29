# Changelog

> Status: latest published release `v0.1.5`. Publication is complete only
> after the GitHub Release and GitHub Pages workflows finish successfully.

All notable changes. **Keep a Changelog**. Semver. Tasks referenced as `T-XXX`.

## [Unreleased]

### Added
- Deterministic seeded DC property tests for 128 series/parallel networks,
  including analytic solutions, Kirchhoff, permutations, signs and scaling (T-009).
- Independent Norton DC golden and Rust checks on both dense and sparse
  backends, with KCL/KVL, power and residual verification (T-009).
- Read-only Ubuntu CI checks for Python fixture tests and a real divider/RC
  corpus pinned to ngspice 42, plus a separate report-only LLVM code-coverage
  artifact with no threshold (T-009).
- Documentation and landing status reconciled with the merged implementation:
  linear DC, sparse LU, desktop shell, persistence, libraries, history,
  observability and supply-chain checks.
- Cross-platform packaging hardening (T-801): `scripts/package-portable.sh`,
  `scripts/checksums.sh`, `scripts/verify-checksums.sh`,
  `scripts/assert-checksum-file-set.sh`, `scripts/verify-zip.sh`,
  `scripts/package-deb.sh`; portable Windows `.zip` in addition to `.tar.gz`;
  **unsigned Linux amd64 `.deb`** (no maintainer scripts; `dpkg-shlibdeps`
  runtime `Depends`; added to checksums + release assets; metadata/extraction/
  install smoke on disposable runner); combined `SHA256SUMS` manifest;
  SHA-256 for every release artifact incl. the CycloneDX SBOM; SBOM verified
  against an upstream checksum generated before artifact upload; exact
  expected-file-set check per downloaded platform manifest before regenerating
  checksums; ZIP integrity validation; reproducible tar metadata where GNU tar
  is available; artifacts verified before upload and release; non-publishing
  native `packaging-verify.yml`. `docs/PACKAGING-T801.md`: original installer
  acceptance retained + smallest real unsigned installer proposal + reusable
  work on `origin/feature/t-801-platform-packaging`.

### Changed
- Release packaging steps moved out of `.github/workflows/release.yml` inline
  shell into tested `scripts/` (T-801); checksum verification now covers every
  artifact and re-verifies after download; original installer acceptance
  retained, not claimed done. No signing, notarization, auto-update or per-OS
  installers are claimed as shipped.
- Task board updated: T-010, T-101, T-301 and T-811 are done; T-009 remains
  in progress in the queue pending coordinator acceptance of the re-scoped
  report-only criteria.

### Notes
- No installers, signatures, MCP tools, nonlinear/transient/AC simulation,
  MCU backends or 3D export are claimed as shipped by this update.

## [0.1.5] - 2026-11-29

### Added
- Stable component categories, case-insensitive deterministic search and a
  versioned `Bundle` grouping symbol, footprint, 3D, SPICE and documentation (T-450).
- `ComponentLibrary` counts/lists by category and persistence `resolve_bundle`,
  which reuses `Catalog::resolve` and pins bundle versions atomically (T-450).
- `docs/LIBRARIES.md` documents categories, search and bundle resolution.

### Notes
- Bundles are structural only: no document downloads, SPICE interpretation or
  invented electrical parameters.

## [0.1.4] - 2026-11-29

### Added
- Stable serde JSON shape for edit `Command`/`CoalesceKey` and `History::limit()` (T-114).
- egui File/Edit/View/Help menu with enabled/disabled Undo/Redo, accessible
  reasons and Cmd/Ctrl shortcuts suppressed while the Organizer modal is open (T-114).
- Transport-independent MCP history handlers: `edit`, `batch_edit`, `undo`,
  `redo` and `history_state`, with typed errors and per-tool validation
  descriptions (T-114).

### Notes
- The app still has no real document editor, so undo/redo is exercised in
  headless tests; registering MCP tools over stdio/HTTP belongs to T-401.

## [0.1.3] - 2026-11-29

### Added
- `project.ncic-workspace` (`neocicu-workspace/1`) manifests with assembly
  variants, BOM groups and atomic, directory-synced saves (T-116).
- Reused multi-sheet instance paths identify assembly occurrences. Invalid or
  duplicate metadata is rejected without overwriting a valid workspace.
- Standalone `.ncic` v1 projects can be imported as workspaces.

## [0.1.2] - 2026-11-28

### Added
- Versioned, project/global scoped library catalog with exact version pinning;
  ambiguous or duplicate entries are rejected (T-115).
- Bounded, syntax-only KiCad `.kicad_sym`/`.kicad_mod` and SPICE `.lib`
  importers. No parameter invention or simulation claims; unsupported
  directives fail with byte-precise errors (T-115).
- `docs/LIBRARIES.md` documents the supported subset and limitations.

### Changed
- Model symbol/footprint/3D/SPICE references are now catalog selections.
  `.ncic` v1 remains unchanged.

## [0.1.1] - 2026-11-28

### Added
- Supply-chain workflow: cargo-audit, cargo-deny, CycloneDX SBOM, secret
  scanning and CodeQL; release builds use `--locked` and attach the SBOM (T-811).
- `deny.toml`, `SECURITY.md` and reproducible tool-install scripts with pinned
  SHA256 digests.

### Changed
- All GitHub Actions in CI, Pages and release workflows are pinned to commit
  SHAs with version comments (T-811).

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust Cargo workspace scaffold: `app`, `model`, `schematic`, `sim-core`, `persistence`, `mcu`, `d3`, `mcp-server`, `cli`; builds with zero external deps; `cargo test` green.
- Master plan (`PLAN.md`) + task queue: 77 tasks in `tasks/tasks.json`, generated cards + `tasks/board.md`, `scripts/sync-tasks.mjs`, `scripts/mark-tasks.mjs`, `tasks/README.md`.
- Architecture + simulation + MCP + microcontrollers + git-flow + releasing docs (`docs/`).
- CI (`ci.yml`): fmt + clippy `-D warnings` + test (linux/win/mac) + cross-platform build + docs + tasks-in-sync.
- Release (`release.yml`): cross-platform artifacts + checksums + GitHub Release + changelog + **mark referenced tasks done** (T-XXX) + PR back. (Signing/notarization T-802; packaging T-801.)
- GitHub Pages (`pages.yml`) for landing.
- **Landing page** (`landing/`, orca.dev-style) with per-platform downloads; `landing/README.md`.
- Landing **Roadmap** section (`#roadmap`) with honest done/in-progress/planned milestones linked to `tasks/board.md`, `tasks.json`, `PLAN.md`, and GitHub Releases.
- Repo hygiene: `AGENTS.md`, `CONTRIBUTING`, `CODE_OF_CONDUCT`, `SECURITY`, `CODEOWNERS`, issue/PR templates, `dependabot`, `.gitignore`, `LICENSE` (MIT), `rust-toolchain`, `rustfmt`, `clippy`.
- Git flow documented (`docs/GIT-FLOW.md`); conventional commits; PR-only.

### Notes
- Scaffold crates add no external deps yet; GUI `egui`+`wgpu` (T-101), MCP `rmcp` (T-401), real sim engine (Phase 3), MCU backends (Phase 6), packaging/signing (Phase 8) are planned tasks.
