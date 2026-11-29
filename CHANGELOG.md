# Changelog

> The 0.1.0 entry documents the workspace scaffold. It does not assert that
> version 0.1.0 has been published.

All notable changes. **Keep a Changelog**. Semver. Tasks referenced as `T-XXX`.

## [Unreleased]

### Added
- Local diagnostic logging for the CLI, desktop app, and MCP server.
  `--verbose` enables DEBUG logging to stderr, and repeating the flag enables
  TRACE. Unexpected panics report a generic message without exposing payloads
  or locations. (T-010)

## [0.1.0] - 2026-11-27

### Added
- Pure-Rust Cargo workspace scaffold: `app`, `model`, `schematic`, `sim-core`, `persistence`, `mcu`, `d3`, `mcp-server`, `cli`; builds with zero external deps; `cargo test` green.
- Master plan (`PLAN.md`) + task queue: 77 tasks in `tasks/tasks.json`, generated cards + `tasks/board.md`, `scripts/sync-tasks.mjs`, `scripts/mark-tasks.mjs`, `tasks/README.md`.
- Architecture + simulation + MCP + microcontrollers + git-flow + releasing docs (`docs/`).
- CI (`ci.yml`): fmt + clippy `-D warnings` + test (linux/win/mac) + cross-platform build + docs + tasks-in-sync.
- Release (`release.yml`): cross-platform artifacts + checksums + GitHub Release + changelog + **mark referenced tasks done** (T-XXX) + PR back. (Signing/notarization T-802; packaging T-801.)
- GitHub Pages (`pages.yml`) for landing.
- **Landing page** (`landing/`, orca.dev-style) with per-platform downloads; `landing/README.md`.
- Repo hygiene: `AGENTS.md`, `CONTRIBUTING`, `CODE_OF_CONDUCT`, `SECURITY`, `CODEOWNERS`, issue/PR templates, `dependabot`, `.gitignore`, `LICENSE` (MIT), `rust-toolchain`, `rustfmt`, `clippy`.
- Git flow documented (`docs/GIT-FLOW.md`); conventional commits; PR-only.

### Notes
- Scaffold crates add no external deps yet; GUI `egui`+`wgpu` (T-101), MCP `rmcp` (T-401), real sim engine (Phase 3), MCU backends (Phase 6), packaging/signing (Phase 8) are planned tasks.
