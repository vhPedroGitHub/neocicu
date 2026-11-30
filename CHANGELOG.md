# Changelog

> See [GitHub Releases](https://github.com/vhPedroGitHub/neocicu/releases)
> for published versions and downloadable artifacts.

All notable changes. **Keep a Changelog**. Semver. Tasks referenced as `T-XXX`.

## [0.1.7] - 2026-11-29

### Added
- Unsigned Linux amd64 Debian package with computed runtime dependencies and
  native CI package verification (T-801).
- Interactive schematic canvas with navigation, selection, snap, and editing
  interactions (T-201).
- Additive nonlinear DC adapter slice, plus structural source/device and
  protection descriptors (T-302, T-453, T-455).
- Project documentation published alongside the landing page on GitHub Pages.

### Notes
- T-201 remains in progress: the full-shell callback p95/p99 exceeded the
  16.667 ms frame budget, and no physical scanout test was performed. 60 fps
  performance is not verified.
- T-302's nonlinear DC adapter is a limited slice, not complete nonlinear
  simulation or device-model acceptance. T-453 descriptors do not include the
  pending waveform evaluator/runtime follow-up; T-455 descriptors are
  structural and do not constitute protection behavior models.

## [Unreleased]

### Added
- Deterministic four-state digital simulation with inertial gate delays,
  setup and hold diagnostics, and voltage/logic boundary conversion (T-309).
- Linear transient sources driven by catalog waveform descriptors, seeded
  sampled noise, and versioned CSV assets with SHA-256 pin verification (T-453).

## [0.1.6] - 2026-11-29

### Added
- Independent Norton DC golden and Rust checks on both dense and sparse
  backends, with KCL/KVL, power and residual verification (T-009).
- Read-only Ubuntu CI checks for Python fixture tests and a real divider/RC
  corpus pinned to ngspice 42, plus a separate report-only LLVM code-coverage
  artifact with no threshold (T-009).
- Documentation and landing status reconciled with the merged implementation:
  linear DC, sparse LU, desktop shell, persistence, libraries, history,
  observability and supply-chain checks.
- Portable Windows `.zip` alongside `.tar.gz`, a combined `SHA256SUMS`
  manifest covering the archives and CycloneDX SBOM, and native CI
  verification on Linux, Windows and both macOS architectures (T-801).

### Changed
- Release packaging now verifies per-platform manifests and archive integrity
  after download and checks the SBOM against its upstream digest (T-801).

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
