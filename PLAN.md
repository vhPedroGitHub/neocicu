# Neocicu — Master plan

**Project name:** Neocicu
**Goal:** A modern, open-source, **agent-native** electronics design app (digital + analog + microcontrollers), **real-time realistic simulation**, **3D**, **pure Rust**, **cross-platform**, **MCP**, **public GitHub repo**, **landing page** (orca.dev style), **CI/CD**, task-based delivery. Divided into tasks for different agents (see `tasks/`).

## The gap we fill

No existing open-source tool is simultaneously: modern · easy + deep · integrated with AI agents · real-time realistic sim · full component + meter coverage · microcontrollers · realistic 3D · pure Rust · cross-platform. Neocicu is.

## Non-goals (now)

- Not a full PCB fab service; export Gerber/IPC-2581 for fab houses.
- Not a SPICE fork; we implement our own engine **and** read SPICE netlists.
- Mobile apps are out of scope (desktop first); MCP covers agent automation.

## Architecture (see docs/ARCHITECTURE.md)

Pure-Rust Cargo workspace. `app` (egui+wgpu) on top; headless `sim-core`,
`model`, `schematic`, `persistence`, `mcu`, `d3`; `mcp-server` + `cli` expose
everything to AI agents. Deterministic, testable core; GPU rendering only in
`app`/`d3`; real-time scheduling in `sim-core`; `mcu` plugs emulators
(QEMU/simavr/Renode) + HIL.

## Phases & tasks

77 tasks in `tasks/`. Phases (see `tasks/board.md`):

- **0 Foundations** — workspace, CI, git flow, release + task marking, landing, public repo, testing, observability.
- **1 Core model & persistence** — component model, units/expressions, netlist, `.ncic`, undo, libraries, multi-sheet/variants.
- **2 Schematic capture** — editor, symbols, wiring/buses, hierarchy, ERC, BOM, exports.
- **3 Real-time simulation & realism** — MNA + nonlinear + adaptive transient + AC + DC + noise + Monte-Carlo + temperature + parasitics + EMI + digital + mixed-signal + real-time + virtual meters + SPICE compat + testbench + GPU + **real-world effects framework**.
- **4 Component library & meters** — full analog + digital catalog, sources, sensors, protection, meters, vendor import.
- **5 3D design** — rendering, PCB, parametric enclosures, export STEP/STL/3MF, 3D printing, mechanical-aware sim.
- **6 Microcontrollers & industry** — MCU abstraction, QEMU/simavr/Renode, peripherals, co-sim, firmware/HIL, protocols + safety, catalog.
- **7 MCP / AI integration** — MCP server, headless CLI, create/edit, complex generation, sim tools, 3D+MCU tools, harness, plugins.
- **8 Polish & release** — packaging, signing, auto-update, landing downloads, i18n/a11y, security/supply-chain, docs, telemetry.

## Critical path (P0)

T-001 → T-002 → T-101 → T-110/T-112 → T-113 → T-301 → T-302 → T-303 → T-310
→ T-601/T-602/T-603/T-604 → T-401/T-430/T-431/T-432 → T-801.
Detailed deps per task in `tasks.json`.

## "Real-time + every real-life effect" strategy

`sim-core` is a **mixed-signal real-time engine** with a pluggable **realism
layer (T-314)** so individual effects are toggleable + parameterized:
tolerances, mismatch, noise (thermal/flicker/shot), drift, temperature +
self-heating + thermal network, parasitics (R/L/C, ESR/ESL, skin effect,
trace, ground bounce), EMI/EMC + crosstalk, power-integrity, convergence
reliability, stress/derating, **failure modes (short/open/drift)**, aging.
Analog ↔ digital ↔ **MCU** co-simulated deterministically in real time.
Honesty rule: we state each model's equation + limits; we never fake numbers.

## MCP (see docs/MCP.md)

`neocicu-mcp` exposes resources + tools so any AI can create projects, add/edit
components, wire, set params, generate complex circuits, run simulations,
measure, place 3D, make enclosures, attach MCUs, flash, run tests, export.
Transports: stdio + HTTP. Schema versioned + tested.

## CI/CD & git flow (see docs/GIT-FLOW.md, docs/RELEASING.md)

- `main` (releases) + `develop` + `feature/*` + `release/*` + `hotfix/*`.
- PR-only merges; protected `main`; CI fmt+clippy+test (linux/win/mac)+build+docs.
- `vX.Y.Z` tag → cross-platform build → GitHub Release + signed artifacts +
  checksums + changelog → **mark referenced tasks done** (T-XXX) + landing update.
- Semver; keep-a-changelog; MSRV pinned.

## Repo & landing

- Public GitHub repo `vhPedroGitHub/neocicu`, MIT.
- Landing `landing/`, orca.dev style (dark `#08090a`, Inter + JetBrains Mono),
  downloads per platform → GitHub Releases; GitHub Pages.

## How agents execute

See `AGENTS.md`, `tasks/README.md`. Pick `todo` with `deps` done → branch →
bounded change → verify → PR `Closes T-XXX`. Orca can orchestrate parallel
workers per task (one owner integrates + tests).
