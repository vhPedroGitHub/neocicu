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

The default solver factors a sparse `f64` matrix into lower and upper
triangular factors with scaled partial row pivoting. It takes the first
remaining row on ties. A zero or tiny pivot (at most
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

The dense reference DC matrix uses `O(N²)` memory and Gaussian elimination takes
`O(N³)` worst-case time for `N` unknowns. The implementation skips row
updates when the elimination factor is zero; timings for a resistor
ladder are not representative of heavily coupled matrices.

Compare sparse LU against the dense reference in release mode:

```sh
cargo test --release -p neocicu-sim-core --test sparse_dc benchmark_dense_before_sparse_after -- --ignored --nocapture
```

The workload uses resistor ladders and grids at three sizes. It checks
agreement between both solutions before timing and reports median times
including adaptation, matrix assembly, solving, and residuals. Netlist
flattening is performed once outside the timed solves. Ladders exercise
limited fill, while grids exercise additional nonzeros created during
factorization. The sparse implementation bounds dimensions and allocated
coordinates and reports `DcError::MatrixTooLarge` on reaching those limits.

Complex AC and reuse of symbolic factorization remain pending. GPU compute
(T-316) and real-time budget reporting are also planned. See
[architecture](ARCHITECTURE.md).
