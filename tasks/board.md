# Neocicu — Task board

Generated from `tasks.json`. 77 tasks.

## Summary

- ✅ done: 22
- 🟦 in_progress: 5
- ⬜ todo: 43
- 🟨 in_review: 7

## By phase

### Phase 0 — Foundations

- ✅ done **T-001** Bootstrap Rust workspace + scaffold — _architect_ `P0`
- ✅ done **T-002** CI pipeline (fmt, clippy, test matrix, build, docs) — _ci_ `P0` (deps: T-001)
- ✅ done **T-003** Git flow + branch protection + PR/issue templates — _ci_ `P0` (deps: T-002)
- ✅ done **T-004** Release pipeline + mark tasks — _release_ `P0` (deps: T-002, T-003)
- ✅ done **T-005** Landing page (orca.dev style) + downloads — _landing_ `P1` (deps: T-004)
- ✅ done **T-006** GitHub Pages deploy for landing — _ci_ `P1` (deps: T-005)
- ✅ done **T-007** Public repo + README + CONTRIBUTING + CoC + SECURITY — _docs_ `P0` (deps: T-001)
- ✅ done **T-008** rustfmt + clippy config + MSRV — _ci_ `P1` (deps: T-001)
- ✅ done **T-009** Testing infrastructure — _qa_ `P1` (deps: T-001)
- ✅ done **T-010** Observability + versioning + semver — _ci_ `P2` (deps: T-001)

### Phase 1 — Core model & persistence

- ✅ done **T-101** egui + wgpu app shell — _gui_ `P0` (deps: T-001)
- ✅ done **T-110** Component model + catalog schema — _core-sim_ `P0` (deps: T-001)
- ✅ done **T-111** Units + SI + expression engine — _core-sim_ `P0` (deps: T-110)
- ✅ done **T-112** Netlist + nets + pins model — _core-sim_ `P0` (deps: T-110)
- ✅ done **T-113** Persistence: .ncic format — _persistence_ `P0` (deps: T-110, T-112)
- ✅ done **T-114** Undo/redo + transactions — _gui_ `P1` (deps: T-110)
- ✅ done **T-115** Library manager + vendor import — _library_ `P1` (deps: T-110, T-113)
- ✅ done **T-116** Project structure + multi-sheet + variants — _persistence_ `P1` (deps: T-113, T-112)

### Phase 2 — Schematic capture

- 🟦 in_progress **T-201** Schematic editor canvas — _schematic_ `P0` (deps: T-101, T-110)
- ⬜ todo **T-202** Symbol library + custom symbols — _schematic_ `P0` (deps: T-201, T-115)
- 🟨 in_review **T-203** Wiring + net labels + buses + junctions — _schematic_ `P0` (deps: T-201, T-112)
- ⬜ todo **T-204** Hierarchical sheets + reuse — _schematic_ `P1` (deps: T-203, T-116)
- ⬜ todo **T-205** ERC engine — _schematic_ `P1` (deps: T-203, T-112)
- ⬜ todo **T-206** Annotations + fields + BOM — _schematic_ `P1` (deps: T-201, T-110)
- ⬜ todo **T-207** Exports (SPICE netlist, KiCad, SVG/PNG/PDF) — _schematic_ `P1` (deps: T-203)

### Phase 3 — Real-time simulation & realism

- ✅ done **T-301** MNA linear solver + sparse + LU — _core-sim_ `P0` (deps: T-112)
- 🟦 in_progress **T-302** Nonlinear Newton-Raphson + device models — _core-sim_ `P0` (deps: T-301)
- ⬜ todo **T-303** Adaptive transient + event detection + stiff — _core-sim_ `P0` (deps: T-302)
- ⬜ todo **T-304** AC analysis + sweep + Bode — _core-sim_ `P1` (deps: T-302)
- ⬜ todo **T-305** DC op + sweep + sensitivity — _core-sim_ `P1` (deps: T-302)
- ⬜ todo **T-306** Noise + Monte-Carlo + tolerance + worst-case — _core-sim_ `P1` (deps: T-302, T-304)
- ⬜ todo **T-307** Temperature + thermal coupling + drift + aging — _core-sim_ `P1` (deps: T-302)
- 🟨 in_review **T-308** Parasitics + ESR/ESL + PCB extract + EMI — _core-sim_ `P1` (deps: T-301, T-112)
- 🟦 in_progress **T-309** Digital event-driven + timing + X/Z — _core-sim_ `P0` (deps: T-301)
- ⬜ todo **T-310** Mixed-signal co-sim + real-time — _core-sim_ `P0` (deps: T-303, T-309)
- ⬜ todo **T-311** Virtual meters + scopes + analyzers — _gui_ `P0` (deps: T-310, T-101)
- ⬜ todo **T-312** SPICE compatibility — _core-sim_ `P1` (deps: T-301, T-302)
- ⬜ todo **T-313** Real-time UI + live probing + interactive editing — _gui_ `P0` (deps: T-310, T-311)
- ⬜ todo **T-314** Real-world effects framework — _core-sim_ `P1` (deps: T-306, T-307, T-308)
- ⬜ todo **T-315** Testbench + assertions + regression — _qa_ `P1` (deps: T-310)
- 🟨 in_review **T-316** GPU-accelerated simulation — _core-sim_ `P2` (deps: T-301, T-101)

### Phase 4 — Component library & meters

- ✅ done **T-450** Component library structure — _library_ `P0` (deps: T-110, T-115)
- ⬜ todo **T-451** Full analog catalog — _library_ `P0` (deps: T-450, T-302)
- ⬜ todo **T-452** Full digital/logic catalog — _library_ `P1` (deps: T-450, T-309)
- 🟦 in_progress **T-453** Sources + signals + stimuli — _library_ `P1` (deps: T-450)
- ⬜ todo **T-454** Sensors + actuators — _library_ `P1` (deps: T-450, T-307)
- 🟦 in_progress **T-455** Connectors + switches + relays + protection — _library_ `P1` (deps: T-450)
- ⬜ todo **T-456** Meters + virtual instruments catalog — _library_ `P1` (deps: T-450, T-311)
- ⬜ todo **T-457** Vendor model import — _library_ `P1` (deps: T-450, T-312)

### Phase 5 — 3D design

- 🟨 in_review **T-501** 3D view + rendering — _d3_ `P1` (deps: T-101, T-450)
- ⬜ todo **T-502** PCB layout integration — _d3_ `P1` (deps: T-112, T-501)
- ⬜ todo **T-503** Parametric mechanical + enclosures — _d3_ `P1` (deps: T-501)
- ⬜ todo **T-504** 3D export + 3D printing — _d3_ `P1` (deps: T-503)
- ⬜ todo **T-505** Mechanical-aware simulation — _d3_ `P2` (deps: T-502, T-308)

### Phase 6 — Microcontrollers & industry

- ⬜ todo **T-601** MCU abstraction + backend trait — _mcu_ `P0` (deps: T-310)
- ⬜ todo **T-602** MCU backends: QEMU + simavr + Renode — _mcu_ `P0` (deps: T-601)
- ⬜ todo **T-603** Peripheral models — _mcu_ `P0` (deps: T-601)
- ⬜ todo **T-604** MCU<->analog co-simulation — _mcu_ `P0` (deps: T-602, T-310)
- ⬜ todo **T-605** Firmware build + flash + HIL — _firmware_ `P1` (deps: T-602)
- ⬜ todo **T-606** Industry protocols + safety — _mcu_ `P1` (deps: T-603)
- ⬜ todo **T-607** MCU library + firmware projects — _mcu_ `P1` (deps: T-601)

### Phase 7 — MCP / AI integration

- ⬜ todo **T-401** MCP server (rmcp) core — _mcp_ `P0` (deps: T-113, T-310)
- ⬜ todo **T-402** Headless CLI — _mcp_ `P1` (deps: T-113, T-310)
- ⬜ todo **T-430** MCP: create + edit projects — _mcp_ `P0` (deps: T-401)
- ⬜ todo **T-431** MCP: complex creation — _mcp_ `P0` (deps: T-430)
- ⬜ todo **T-432** MCP: simulation tools — _mcp_ `P1` (deps: T-401, T-315)
- ⬜ todo **T-433** MCP: 3D + library + MCU tools — _mcp_ `P1` (deps: T-401, T-501, T-601)
- ⬜ todo **T-434** MCP: agent test harness + docs + examples — _mcp_ `P1` (deps: T-432, T-433)
- ⬜ todo **T-435** Plugin system — _mcp_ `P2` (deps: T-401)

### Phase 8 — Polish & release

- 🟨 in_review **T-801** Cross-platform packaging — _release_ `P0` (deps: T-004, T-101)
- ⬜ todo **T-802** Code signing + notarization — _release_ `P1` (deps: T-801)
- ⬜ todo **T-803** Auto-update — _release_ `P1` (deps: T-801)
- ⬜ todo **T-804** Landing downloads wired + versioning — _landing_ `P1` (deps: T-005, T-801)
- 🟨 in_review **T-810** i18n + accessibility + theming — _gui_ `P2` (deps: T-101)
- ✅ done **T-811** Security review + supply chain — _security_ `P1` (deps: T-002)
- ✅ done **T-812** Docs site + examples + tutorials — _docs_ `P1` (deps: T-007)
- 🟨 in_review **T-813** Opt-in telemetry + crash reports — _gui_ `P2` (deps: T-811)

