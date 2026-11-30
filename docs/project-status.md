# Project Status

> Persistent shared context for Neocicu orchestration. Updated by coordinator/agents; reflects actual repo state.

## Current snapshot (2026-11-28, coordinator initial assessment)

- **Branch**: `develop` (`4361aa5`, clean at inspection)
- **Latest release**: `v0.1.5` (2026-11-29)
- **Tests**: `cargo test --workspace` green at inspection (local)
- **Task queue**: 21 done, 1 in_progress, 55 todo, 0 blocked (`tasks/tasks.json`)
- **Active orchestration run**: `run_824fa64d3019`
- **Release v0.1.6**: [published](https://github.com/vhPedroGitHub/neocicu/releases/tag/v0.1.6) from `main` (`f09f060`), after [PR #46](https://github.com/vhPedroGitHub/neocicu/pull/46). Pages succeeded and all six downloaded payloads matched `SHA256SUMS`. The release job failed only at opening its task PR (Actions policy); manual [PR #47](https://github.com/vhPedroGitHub/neocicu/pull/47) merged. The release back-merge [PR #49](https://github.com/vhPedroGitHub/neocicu/pull/49) is open.

## Completed (high level)

- Phase 0 foundations: workspace scaffold, CI, git flow, release/pages workflows, docs baseline, fmt/clippy/MSRV, semver/changelog/observability, supply-chain hardening.
- Phase 1 model/persistence: component model, units/expressions, netlist, `.ncic` v1, undo/redo, library manager/import, workspaces/variants.
- Phase 3 sim: linear DC MNA with dense/sparse LU (T-301).
- Phase 4 library: component library structure/bundles (T-450).
- Phase 8: supply-chain/security baseline (T-811), docs site/examples baseline (T-812).

## Wave 1 — implementation reported, not merged

- **T-009 Testing infrastructure** — implementation [PR #43](https://github.com/vhPedroGitHub/neocicu/pull/43) passed review and CI, shipped in v0.1.6, and the queue now records `done` via [PR #47](https://github.com/vhPedroGitHub/neocicu/pull/47).
- **T-201 Schematic editor canvas** — [draft PR #44](https://github.com/vhPedroGitHub/neocicu/pull/44) includes keyboard, clipboard and point-fit fixes. Full shell and blank control measured similar callback timing, but neither proves presentation. No spare connected output is available on this host; hardware-completed 60 Hz validation remains open.
- **T-801 Cross-platform packaging** — portable integrity shipped in v0.1.6 via [PR #42](https://github.com/vhPedroGitHub/neocicu/pull/42). The unsigned Debian installer [PR #45](https://github.com/vhPedroGitHub/neocicu/pull/45) merged into `develop` (`ea2cc3c`) after native package generation, metadata, extraction, CLI and checksum checks; it is not released yet. NSIS is in development; installer acceptance stays open.

## Remaining P0 work with dependencies satisfied

| Task | Pri | Phase | Agent | Title | Deps |
|------|-----|-------|-------|-------|------|
| T-302 | P0 | 3 | core-sim | Nonlinear Newton-Raphson + device models | T-301 |
| T-309 | P0 | 3 | core-sim | Digital event-driven + timing + X/Z | T-301 |

## Blocked / waiting on dependencies

- All other todo tasks have unmet deps; see `tasks/tasks.json` / `tasks/board.md`.

## Known issues / constraints

- No `docs/project-status.md` existed before this file; created as orchestration baseline.
- Open PRs are Dependabot bumps targeting `main` (#1-#9), unrelated to feature queue.
- Release reality: portable archives + SHA256 + SBOM only; no installers/signing/notarization/auto-update shipped.
- MCP server/CLI are scaffolds; schematic/3D/MCU/nonlinear/transient/AC are not shipped.
- Scientific/engineering claims must be independently validated; do not invent parameters.

## Active agents / worktrees

- Coordinator: this session (Orca run `run_824fa64d3019`).
- Persistent agents: planner `ctx_4344b8c9cc9f` (done), domain expert `ctx_c8b87931ab84` (done, T-302 contract `/tmp/opencode/neocicu-t302-contract-spec.md`), docs officer `ctx_d373b8e569b7` (done).
- Task worktrees: `t-009-testing-infra`, `t-201-schematic-canvas`, `t-801-platform-packaging` under `/home/pedro/orca/workspaces/neocicu/`.

## Decisions / conventions

- Follow `AGENTS.md`, `docs/GIT-FLOW.md`, `tasks/README.md`. No push/merge/publish without explicit authorization.
- One dev agent + one feature worktree per independent task; max ~3 implementation workers in parallel.
- Queue/status updates and `node scripts/sync-tasks.mjs` owned by coordinator only.
- Domain-specific features require electronics-domain-expert analysis before implementation and validation after.
- **T-302/T-309**: do not implement in parallel on shared `sim-core` files without signed contract and strict module/file ownership; serialize merges. T-302 contract draft: `/tmp/opencode/neocicu-t302-contract-spec.md` (needs human/product decisions before implementation).
- **T-801**: reconciled scope — portable archives + SHA256 + SBOM baseline; installer formats only if actually built and honestly documented; no signing/notarization/auto-update (T-802/T-803).

## Upcoming milestones

1. Review and validate Wave 1 worktrees; keep tasks open until their acceptance criteria are met and their changes merge.
2. Complete T-302 convergence evidence, adapter and pinned reference work. T-309 plan `ctx_5dd3d9dca1ae` stages the event kernel, delays, timing checks and mixed-signal hooks after T-302 integration. Correct the inertial-delay fixture discrepancy before the delay slice.
3. [T-453 structural PR #50](https://github.com/vhPedroGitHub/neocicu/pull/50) has the polarity and legacy JSON tests; runtime acceptance remains open. T-455 protection domain review `ctx_b5d93d896a1e` is underway.
