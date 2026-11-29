# Neocicu

**The open-source, agent-native electronics design environment.**
Digital · analog · microcontrollers — **real-time realistic simulation** + **3D design**, **native MCP** for AI agents. Cross-platform, **pure Rust**.

[![CI](https://github.com/vhPedroGitHub/neocicu/actions/workflows/ci.yml/badge.svg)](https://github.com/vhPedroGitHub/neocicu/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

> Status: **early scaffold (v0.1.4)**. See [`PLAN.md`](PLAN.md) and [`tasks/board.md`](tasks/board.md) for the roadmap. Not yet feature-complete.

## Why Neocicu

There is no modern open-source electronics tool that is **easy *and* deep**, integrated with **AI agents**, with **real-time realistic simulation** and **3D**, in **Rust**. Neocicu is.

- **Analog + digital + mixed-signal**, **real-time** simulation with real-world effects (tolerances, noise, temperature, parasitics, EMI, power integrity, aging, Monte-Carlo, worst-case, thermal…).
- **Every** circuit element + **every** meter (multimeter, scope, spectrum, logic, network analyzer, power, LCR…).
- **Microcontrollers**: QEMU/simavr/Renode backends, full peripherals, firmware co-simulation, HIL, industry protocols.
- **3D**: realistic PCB + parametric enclosures, export STEP/STL/3MF, 3D printing, mechanical-aware sim.
- **MCP** server: AIs natively **create, edit, simulate**, build complex projects.
- **Cross-platform**: Linux · Windows · macOS. **Pure Rust**. **MIT**.

## Architecture

Pure-Rust Cargo workspace. See the [architecture](docs/ARCHITECTURE.md), [getting started guide](docs/GETTING-STARTED.md), and [runnable examples](examples/README.md).

| Crate | Role |
|---|---|
| `neocicu-app` | egui + wgpu desktop app |
| `neocicu-model` | core design model |
| `neocicu-schematic` | schematic capture |
| `neocicu-sim-core` | real-time mixed-signal engine |
| `neocicu-persistence` | `.ncic` format + libraries |
| `neocicu-mcu` | microcontroller backends |
| `neocicu-d3` | 3D modeling + export |
| `neocicu-mcp-server` | MCP server for AI agents |
| `neocicu-cli` | headless CLI for CI/agents |

## Quickstart

```bash
# build + test
cargo test --workspace
cargo run -p neocicu-app          # GUI (added in task T-101)
cargo run -p neocicu-mcp-server   # MCP server (added in task T-401)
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
