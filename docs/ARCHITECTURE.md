# Architecture

Pure-Rust Cargo workspace. Dependency direction is acyclic; core has no GUI.
The diagram is the target module layout; the current build wires only the
shell, model, linear DC core, persistence, history handlers and diagnostics.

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
- **neocicu-schematic**: schematic capture over `neocicu-model`. Headless canvas layer (T-201): placement scene, camera, grid/snap, selection, hit-testing, marquee, rubber-band move, copy/paste/duplicate with stable-id remap, align/distribute, cached spatial index, combined undo/redo reusing `neocicu-model` `History`. **No wiring/nets (T-203), no ERC, no symbol library, no hierarchy, no electrical changes.** Wiring, ERC, symbol library, hierarchy and exports remain planned.
- **neocicu-sim-core**: currently deterministic linear DC MNA (dense/sparse LU);
  mixed-signal real-time engine is the target architecture.
- **neocicu-persistence**: versioned `.ncic` v1, explicit backups, workspaces,
  library catalog/import and the undo journal; no published older schema to migrate.
- **neocicu-mcu**: planned MCU backend trait + emulator/HIL adapters + peripherals.
- **neocicu-d3**: planned 3D model, meshes, parametric, PCB 3D and export.
- **neocicu-app**: egui/eframe desktop shell with docking, persisted layout and theme;
  schematic canvas in `Panel::Workspace` (T-201); probes not wired yet.
- **neocicu-mcp-server**: scaffold plus transport-independent history handlers;
  real stdio/HTTP MCP is T-401.
- **neocicu-cli**: scaffold with local diagnostics; real subcommands need T-402.
- **neocicu-observability**: shared stderr-only logging and sanitized panic policy.

## Simulation engine (neocicu-sim-core)

Implemented now: deterministic linear DC operating point using MNA, scaled
partial pivoting and a sparse or dense LU backend. Explicit ground, stable pin
roles, typed parameters, residuals and singular/ill-conditioned diagnostics are
part of the API. See `docs/SIMULATION.md`.

Target architecture (not shipped): nonlinear Newton-Raphson, adaptive transient,
AC, noise and sensitivity; 4-state digital logic; analog↔digital sync; wall-clock
pacing, pause/step, live edits and deterministic replay; a toggleable realism
layer with documented equations; and `neocicu-mcu` lockstep with analog.
Determinism remains a hard rule for all future solvers.

## Rendering (egui + wgpu)

Current: the `neocicu-app` shell uses eframe/egui with native wgpu backends for
windows, panels, persisted layout and theming. `Panel::Workspace` hosts the
schematic canvas (T-201): egui `Painter` rendering with grid, snap,
multi-select, marquee, rubber-band, context menus, keyboard shortcuts,
align/distribute, undo/redo, dark+light, a11y basics; no wiring (T-203).
No waveform view or 3D viewport yet.

Target: CPU layout (egui) plus a GPU (wgpu) 2D schematic canvas and 3D viewport,
with custom pipelines for schematics, waveforms and 3D. The headless core must
never depend on the GPU; rendering stays a thin shell.

## Persistence

`.ncic` v1 = versioned UTF-8 JSON: source sheets, components, wires, nets and
custom classes. Unknown versions are rejected rather than guessed; explicit
`save_backup`/`load_backup` support recovery without automatic overwrite.
Workspaces add variants and BOM groups. See `docs/PERSISTENCE.md`.

## MCP

`neocicu-mcp-server` is a diagnostics scaffold with transport-independent
history handlers. The `rmcp` transport and the rest of the tool surface remain
planned (T-401 onward). See `docs/MCP.md`.

## Cross-platform

No OS-specific code in core. `app` uses platform-native windows; CI builds
Linux, Windows and macOS targets, and releases publish portable archives with
SHA-256 checksums plus an SBOM. Installers, signing and notarization remain
planned (T-801/T-802). MSRV pinned.

## Testing

Current: unit, integration and seeded DC property tests, analytic DC fixtures
for divider and Norton plus a RC contrast fixture, read-only Ubuntu CI checks
against pinned ngspice 42, and a report-only LLVM coverage artifact
(`scripts/coverage.sh`). No coverage threshold gates merges, and the percentage
does not cover unimplemented analyses. Planned: a broader SPICE corpus,
simulation regression and MCP schema tests. See `docs/TESTING.md` and `AGENTS.md`.
