# Neocicu

**An open-source, agent-native electronics design environment in progress.**
The goal is digital, analog and microcontroller design with real-time realistic
simulation, 3D and MCP tools, built in pure Rust. This preview ships only the
foundation described below.

[![CI](https://github.com/vhPedroGitHub/neocicu/actions/workflows/ci.yml/badge.svg)](https://github.com/vhPedroGitHub/neocicu/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

> Status: **early preview**. See [GitHub Releases](https://github.com/vhPedroGitHub/neocicu/releases)
> for published builds, and [`PLAN.md`](PLAN.md) and
> [`tasks/board.md`](tasks/board.md) for scope and roadmap. It is not a complete
> electronics-design application yet.

## What works in this build

- **Core model**: versioned components, pins, typed SI parameters, expressions,
  hierarchical netlist flattening and deterministic IDs.
- **Linear DC**: modified nodal analysis with dense and sparse LU backends,
  explicit ground and pin roles, residuals and checked diagnostics.
- **Desktop shell**: egui/eframe window, dockable panels, light/dark themes,
  keyboard organizer and persisted layout.
- **Persistence**: versioned `.ncic`, explicit backup/recovery, `.ncic` workspaces
  with variants, BOM groups and an atomic replacement path.
- **Libraries and history**: syntax-only KiCad/SPICE import, versioned catalog
  resolution, component bundles and headless/GUI/MCP undo-redo handlers.
- **Verification**: analytic DC fixtures (divider and Norton), seeded DC property
  tests, read-only Ubuntu CI with a pinned ngspice corpus check, a report-only
  code-coverage artifact (no gate) and sanitized local observability.

## Roadmap

Analog nonlinear/transient/AC and mixed-signal simulation, the full component and
instrument catalogs, schematic editing, 3D, microcontroller backends and working
MCP tools are planned, not shipped. The non-goal is to claim otherwise.

## Architecture

Pure-Rust Cargo workspace. See the [architecture](docs/ARCHITECTURE.md), [getting started guide](docs/GETTING-STARTED.md), and [runnable examples](examples/README.md).

| Crate | Role |
|---|---|
| `neocicu-app` | desktop shell: docking, themes, persisted layout |
| `neocicu-model` | core design model and netlist flattening |
| `neocicu-schematic` | planned schematic capture |
| `neocicu-sim-core` | linear DC solver; mixed-signal engine is the goal |
| `neocicu-persistence` | `.ncic` v1, backups, libraries, workspaces, undo |
| `neocicu-mcu` | planned microcontroller backends |
| `neocicu-d3` | planned 3D modeling and export |
| `neocicu-mcp-server` | diagnostics scaffold plus history handlers |
| `neocicu-cli` | scaffold with local diagnostics |
| `neocicu-observability` | shared local logging and sanitized panic policy |

## Quickstart

```bash
# build + test
cargo test --workspace
cargo run -p neocicu-app          # desktop shell (T-101)
cargo run -p neocicu-mcp-server   # scaffold only; tools need T-401
cargo run -p neocicu-cli -- --help
```

## For AI agents

Read [`AGENTS.md`](AGENTS.md). **MCP**: see [`docs/MCP.md`](docs/MCP.md).
Pick tasks from [`tasks/board.md`](tasks/board.md); queue source `tasks/tasks.json`.

## Contributing & workflow

[`CONTRIBUTING.md`](CONTRIBUTING.md) · [`docs/GIT-FLOW.md`](docs/GIT-FLOW.md) ·
main + develop + `feature/*`, merge via PR, releases `vX.Y.Z`, tasks marked done on release.

## Landing page

Static site in [`landing/`](landing/) (orca.dev-style). Deployed via GitHub Pages.

## License

MIT — see [`LICENSE`](LICENSE).
