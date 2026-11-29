# Neocicu — Master plan

**Project name:** Neocicu
**Goal:** A modern, open-source, **agent-native** electronics design app (digital + analog + microcontrollers), **real-time realistic simulation**, **3D**, **pure Rust**, **cross-platform**, **MCP**, **public GitHub repo**, **landing page** (orca.dev style), **CI/CD**, task-based delivery. Divided into tasks for different agents (see `tasks/`).

## The gap we fill

No existing open-source tool is simultaneously: modern · easy + deep · integrated with AI agents · real-time realistic sim · full component + meter coverage · microcontrollers · realistic 3D · pure Rust · cross-platform. Neocicu aims to close that gap; the current build delivers the foundation, not the full vision.

## Non-goals (now)

- Not a full PCB fab service; export Gerber/IPC-2581 for fab houses.
- Not a SPICE fork; we implement our own engine **and** read SPICE netlists.
- Mobile apps are out of scope (desktop first); MCP covers agent automation.

## Architecture (see docs/ARCHITECTURE.md)

Target architecture: a pure-Rust Cargo workspace with `app` (egui+wgpu) on top;
headless `sim-core`, `model`, `schematic`, `persistence`, `mcu`, `d3`; and
`mcp-server` + `cli` exposing the core to AI agents. Deterministic, testable
core; GPU rendering only in `app`/`d3`; real-time scheduling in `sim-core`;
`mcu` plugs emulators (QEMU/simavr/Renode) + HIL. Today only the model, linear
DC core, persistence, shell, history handlers and diagnostics are wired.

## Current scope (v0.1.5)

The completed foundation includes CI, git flow, the public repository, the
release pipeline, the landing page, the component model, units and expressions,
netlist flattening, `.ncic` persistence with explicit recovery, undo/redo,
library import and resolution, workspaces with variants/BOM groups, the egui
desktop shell, local observability, supply-chain checks, docs/examples and a
deterministic **linear DC** solver with dense and sparse LU. See
`docs/index.html` and `tasks/board.md` for the exact feature boundary. The
remaining simulation analyses, schematic editor, MCP transport/tools, microcontrollers
and 3D are goals, not shipped functionality.

## Phases & tasks

77 tasks in `tasks/`. Phases (see `tasks/board.md`):

- **0 Foundations** — done: workspace, CI, git flow, release + task marking, landing, public repo, observability, report-only code-coverage artifact and pinned-ngspice fixture CI; in progress: broader SPICE corpus and formal T-009 acceptance. No coverage of unimplemented analyses is claimed.
- **1 Core model & persistence** — done: component model, units/expressions, netlist, `.ncic`, undo, libraries, multi-sheet/variants.
- **2 Schematic capture** — planned: editor, symbols, wiring/buses, hierarchy, ERC, BOM, exports.
- **3 Real-time simulation & realism** — done: linear MNA DC with sparse LU; planned: nonlinear + adaptive transient + AC + noise + Monte-Carlo + temperature + parasitics + EMI + digital + mixed-signal + real-time + virtual meters + SPICE compat + testbench + GPU + **real-world effects framework**.
- **4 Component library & meters** — full analog + digital catalog, sources, sensors, protection, meters, vendor import.
- **5 3D design** — rendering, PCB, parametric enclosures, export STEP/STL/3MF, 3D printing, mechanical-aware sim.
- **6 Microcontrollers & industry** — MCU abstraction, QEMU/simavr/Renode, peripherals, co-sim, firmware/HIL, protocols + safety, catalog.
- **7 MCP / AI integration** — MCP server, headless CLI, create/edit, complex generation, sim tools, 3D+MCU tools, harness, plugins.
- **8 Polish & release** — packaging, signing, auto-update, landing downloads, i18n/a11y, security/supply-chain, docs, telemetry.

## Critical path (P0)

Done along the first part of the path: T-001 → T-002 → T-101 → T-110/T-112 →
T-113 → T-301 (linear DC and sparse LU). Next: T-302 → T-303 → T-310
→ T-601/T-602/T-603/T-604 → T-401/T-430/T-431/T-432 → T-801.
Detailed deps per task in `tasks.json`.

## "Real-time + every real-life effect" strategy

Target strategy (not shipped): `sim-core` becomes a **mixed-signal real-time
engine** with a pluggable **realism layer (T-314)** so individual effects are
toggleable + parameterized:
tolerances, mismatch, noise (thermal/flicker/shot), drift, temperature +
self-heating + thermal network, parasitics (R/L/C, ESR/ESL, skin effect,
trace, ground bounce), EMI/EMC + crosstalk, power-integrity, convergence
reliability, stress/derating, **failure modes (short/open/drift)**, aging.
The intended result is analog ↔ digital ↔ **MCU** co-simulation,
deterministic and in real time. Honesty rule: state each model's equation and
limits; never fake numbers.

## MCP (see docs/MCP.md)

Target for `neocicu-mcp`: resources + tools so any AI can create projects,
add/edit components, wire, set params, generate complex circuits, run
simulations, measure, place 3D, make enclosures, attach MCUs, flash, run tests
and export. Planned transports: stdio + HTTP with a versioned, tested schema.
Today the binary is a sanitized scaffold with transport-independent history
handlers (T-114); transport and tools require T-401 onward.

## CI/CD & git flow (see docs/GIT-FLOW.md, docs/RELEASING.md)

- `main` (releases) + `develop` + `feature/*` + `release/*` + `hotfix/*`.
- PR-only merges; protected `main`; CI fmt+clippy+test (linux/win/mac)+build+docs.
- `vX.Y.Z` tag → cross-platform build → GitHub Release + portable archives +
  checksums + SBOM + changelog → **mark referenced tasks done** (T-XXX) + landing
  update. Signing/notarization and installers are T-802/T-801 targets; do not
  claim they exist yet.
- Semver; keep-a-changelog; MSRV pinned.

## Repo & landing

- Public GitHub repo `vhPedroGitHub/neocicu`, MIT.
- Landing `landing/`, orca.dev style (dark `#08090a`, Inter + JetBrains Mono),
  downloads per platform → GitHub Releases; GitHub Pages.

## How agents execute

See `AGENTS.md`, `tasks/README.md`. Pick `todo` with `deps` done → branch →
bounded change → verify → PR `Closes T-XXX`. Orca can orchestrate parallel
workers per task (one owner integrates + tests).
