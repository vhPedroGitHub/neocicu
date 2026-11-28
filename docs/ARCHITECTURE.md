# Architecture

Pure-Rust Cargo workspace. Dependency direction is acyclic; core has no GUI.

```
                neocicu-app (egui + wgpu GUI)
                        │
        ┌───────────────┼─────────────────────────────┐
        ▼               ▼                              ▼
 neocicu-schematic   neocicu-d3                 neocicu-mcp-server
        │               │                              │
        ▼               │                              ▼
 neocicu-model ◄────────┘               (all core crates exposed to agents)
        │
        ▼
 neocicu-sim-core ◄── neocicu-mcu (QEMU/simavr/Renode/HIL)
        │
 neocicu-persistence (.ncic, libraries, undo)
                                          neocicu-cli (headless)
```

## Crates

- **neocicu-model**: components, pins, nets, params, units, expressions; serde-stable; no I/O.
- **neocicu-schematic**: symbols, wiring, hierarchy, ERC, netlist extraction, exports.
- **neocicu-sim-core**: deterministic mixed-signal real-time engine.
- **neocicu-persistence**: versioned `.ncic`, migrations, libraries, undo journal, atomic I/O.
- **neocicu-mcu**: MCU backend trait + emulator/HIL adapters + peripherals.
- **neocicu-d3**: 3D model, meshes, parametric, PCB 3D, export.
- **neocicu-app**: egui + wgpu app; layout, docking, viewport, probes, theme.
- **neocicu-mcp-server**: MCP (stdio + HTTP) over all core crates.
- **neocicu-cli**: headless operations for CI/agents.

## Simulation engine (neocicu-sim-core)

Mixed-signal real-time. See `docs/SIMULATION.md`.

- **Analog**: Modified Nodal Analysis; sparse LU; **nonlinear Newton-Raphson**
  with convergence aids; adaptive transient (LTE) + event breakpoints + stiff
  solvers; AC; DC; noise; sensitivity.
- **Digital**: 4-state (0/1/X/Z) event-driven; timing checks; compact models.
- **Mixed-signal**: analog↔digital boundary sync; deterministic.
- **Real-time**: wall-clock pacing; pause/step; live edit; deterministic replay.
- **Realism layer (T-314)**: toggleable per-effect; documented equations.
- **MCU**: `neocicu-mcu` drives/reads pins in lockstep with analog; timing-true.
- Determinism: seed all RNG; no time-of-day; reproducible.

## Rendering (egui + wgpu)

CPU layout (egui) + GPU (wgpu) rendering. 2D schematic canvas + 3D viewport.
Custom wgpu pipelines for schematic, waveforms, 3D. Headless core never depends
on GPU; rendering is a thin shell.

## Persistence

`.ncic` = versioned JSON (+ optional binary); `FORMAT_ID`; schema migrations;
atomic writes; backups. Libraries separate. See tasks T-113.

## MCP

`neocicu-mcp-server`; `rmcp`. Everything in core is reachable by agents. See
`docs/MCP.md`.

## Cross-platform

No OS-specific code in core. `app` uses platform-native windows; packaging per
OS in release. Rust → single binary; no runtime. MSRV pinned.

## Testing

Unit + integration + property + golden + **SPICE corpus** + **simulation
regression** + **MCP schema tests**. CI-gated. See `docs/` + `AGENTS.md`.
