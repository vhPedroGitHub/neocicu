# Simulation

Neocicu's `sim-core` currently provides a **deterministic linear DC operating
point** solver. Real-time mixed-signal simulation is a project goal.

## Linear DC operating point (T-301)

Call `neocicu_sim_core::dc::solve(&flat, &terminals)` with a T-112
`FlatNetlist` and a `BTreeMap<ComponentRef, Terminals>` assigning the two
stable pin IDs of every component instance to its positive and negative roles.
The map is keyed by scoped IDs, including for child instances. Pin order,
names, package numbers, and pin kinds do not determine polarity. Both pins
must be connected. A missing mapping is an error, never an implicit ground
or open-circuit approximation. Ground must be declared explicitly through
T-112; labels like `GND` or `0` don't make a net ground.

Supported ideal components and required typed numeric parameters:

- `Resistor`: `resistance` in ohms, strictly positive with finite reciprocal.
- `VoltageSource`: `voltage` in volts; enforces `V(positive) − V(negative)`.
- `CurrentSource`: `current` in amperes; positive means current flows from
  positive to negative (withdrawn at positive, injected at negative).

Sources may be negative or zero. Pass evaluated values in base SI units;
the solver does not parse raw `Component::value`, evaluate expressions or
inspect external models. Unsupported component kinds are rejected. The
returned `OperatingPoint` contains voltages relative to ground, branch
currents positive from `positive` to `negative`, and separate maximum
absolute KCL (A, including ground) and voltage-source constraint (V)
residuals. A voltage source delivering power at positive voltage has
negative branch current. Nets with no component terminal are omitted
except for ground, which is exactly 0 V.

The MNA equations are `G v + B i = j` (KCL) and `Bᵀ v = e` (voltage
constraints). `G` is the resistor conductance matrix, `B` is the signed
voltage-source incidence matrix, `j` is current injected by the current
sources, and `e` is the vector of imposed voltages. Ground is not an
unknown. The solver orders the remaining node voltages by `NetId` and
appends voltage-source currents by `ComponentRef`.

It solves a sparse `f64` matrix with row equilibration and partial pivoting,
taking the first row in the current elimination order on ties. A zero or
tiny pivot (at most
`N * f64::EPSILON` after scaling, where
`N` is the number of unknowns) is reported as singular or numerically
near-singular. No leakage is added to floating circuits and no attempt is
made to resolve redundant or contradictory voltage constraints. Very
poorly conditioned, mathematically solvable circuits may be rejected;
absolute residuals are diagnostics, not an accuracy or condition estimate.

The [T-009 divider fixture](../tests/fixtures/divider/) is checked against
its analytic values, including KCL, KVL, and the source current sign. This
is not a SPICE import or an ngspice comparison.

## Planned analyses

- **Nonlinear OP** — gmin/source stepping, damping, continuation.
- **DC** — sweep, sensitivity, pole-zero.
- **Transient** — adaptive timestep, LTE control, trapezoidal/Gear, event
  breakpoints, discontinuity handling, stiff solvers, real-time pacing.
- **AC** — small-signal sweep, Bode, stability margins.
- **Noise** — thermal + flicker + shot, noise figure, input-referred.
- **Monte-Carlo / tolerance / worst-case corners / mismatch / yield.**
- **Mixed-signal** — 4-state event-driven digital + analog; timing checks.
- **MCU co-sim** — firmware in lockstep; ADC/DAC timing; interrupts.
- **SPICE-compatible** — read `.model`/`.subckt`, SPICE3/XSPICE, ngspice/Xyce.

## Planned real-time capabilities

Wall-clock pacing; pause/step; speed; **live parameter editing**; hot-reload;
deterministic replay; record/restore. Virtual instruments stream.

## Real-world effects ("everything that can happen in real life")

Toggleable per component and globally; documented equations + limits. Honest
about model fidelity. Never invent numbers; cite source.

| Effect | Model |
|---|---|
| Tolerance / spread | distributions; Monte-Carlo; worst-case; corners |
| Parameter drift | temp + time drift; aging; hysteresis |
| Noise | thermal (Johnson), shot, flicker (1/f), quantization, phase noise |
| Temperature | temp coefficients; self-heating; thermal R/C network; corners |
| Parasitics | R/L/C; ESR/ESL; skin effect; trace inductance; mutual coupling |
| Power integrity | ground bounce; supply ripple; IR drop; decoupling; PDN |
| EMI / EMC | crosstalk; coupling; radiated/susceptibility (simplified); shielding |
| Convergence | robust solver aids; report non-convergence honestly |
| Stress / derating | overstress; safe operating area; reliability; lifetime |
| **Failure modes** | short / open / leakage / stuck-at / drift-out; inject + detect |
| Mechanical | thermal-from-3D; stress; optional mechanical coupling |

## Honesty

Simulation is only as good as the model. Neocicu reports **which** effects are
on, **which** model + parameters, and **where** fidelity is approximate. A
green test means a check that could have failed passed; nothing is faked.

## Performance

The solver stores sorted sparse rows and a column-to-row index, so pivot
search and elimination visit only rows with an entry in that column.
Absent coefficients are implicit zeros. Elimination creates entries as
needed; there is no fill-reducing reordering. The old dense solver remains
as a test-only reference, not as a fallback. Keeping the original column
order preserves the interpretation of singular pivot diagnostics, but an
unfortunate ordering can turn sparse input into a large factor.

The sparse matrix workspace is `O(N + S)`, where `S` counts the distinct
coordinates created by assembly and fill combined (including coordinates
later eliminated or canceled). `dc::solve` rejects more than 250,000
unknowns or 2,000,000 such coordinates with `MatrixTooLarge`. The RHS
and permutations are linear in `N`. Failed reservations for matrix
storage also return `MatrixTooLarge`; these limits are not a hard
process-memory ceiling and do not cover the input netlist, its adaptation,
output maps, allocator overhead, or temporary reallocation. Both storage
and elapsed time can grow substantially with fill; no real-time bound is
implied.

Run the deterministic workload in release mode:

```sh
cargo test --release -p neocicu-sim-core --lib compare_sparse_dc -- --ignored --nocapture
```

The benchmark uses resistor ladders and grounded square meshes, each
with one ideal voltage source. It reports median dense and sparse
wall-clock time including input adaptation, stamping, elimination,
back-substitution and residuals but excluding flattening and output
deallocation. It checks the analytic node voltages, compares all voltages
and currents to the dense reference, and reports residuals and matrix
coordinate counts.

Example release run on Linux x86-64 (AMD Ryzen 5 5500U, Rust 1.97.0).
Times are medians in milliseconds; the dense matrix allocates
`(nodes + 1) × (nodes + 2)` `f64` slots, while the sparse count below
is structural and not a byte or RSS measurement.

| Circuit | Nodes | Samples | Dense (ms) | Sparse (ms) | Sparse coordinates incl. fill |
|---|---:|---:|---:|---:|---:|
| Ladder | 64 | 31 | 0.117 | 0.108 | 254 |
| Ladder | 256 | 21 | 0.942 | 0.595 | 1,022 |
| Ladder | 1,024 | 11 | 10.163 | 2.790 | 4,094 |
| Mesh | 64 | 31 | 0.380 | 0.415 | 1,011 |
| Mesh | 256 | 21 | 2.755 | 2.690 | 8,163 |
| Mesh | 1,024 | 11 | 32.525 | 21.869 | 65,475 |

The measured differences from dense were 0 V and 0 A across the
benchmark cases; the largest analytical node-voltage error was
`1.71e-13 V`, largest KCL residual `2.11e-16 A`, and KVL residuals
were zero. The sparse path beat dense on the 1,024-node workloads, but
was slower on the 64-node mesh in this run. These are local measurements,
not an accuracy bound or a real-time guarantee.

### Repeated topology experiment

Separate topology-dependent indexing and stamp locations from numerical
values, row scaling, pivoting and fill. The test-only prototype keeps the
pre-pivot row structure and column incidence, clones and reloads it with
new resistor/source values, then runs elimination from scratch. The
benchmark times prototype setup separately and compares fresh assembly +
solve against clone + reload + solve, both after adaptation and indexing
and before physical residual evaluation.

In the same run, for the 1,024-node ladder, pattern setup took 0.459 ms,
and fresh vs. reloaded solves took 0.546 vs. 0.540 ms. For the 1,024-node
mesh, setup took 1.590 ms and fresh vs. reloaded took 12.451 vs. 12.527 ms.
The reloaded solutions matched fresh solves for every sample, but this
experiment did not establish a speedup from pattern reuse.

Any production cache would need to bind its pattern and stamp slots to
component kinds, scoped terminals and connectivity including ground, and
invalidate on changes to any of those. Pivot choices and factor fill can
change even when the topology doesn't. Neither a factor pattern nor
numeric factors are cached in `dc::solve`; the prototype is not a
production caching API. Complex AC, GPU compute (T-316), and real-time
budget reporting remain planned. See [architecture](ARCHITECTURE.md).
