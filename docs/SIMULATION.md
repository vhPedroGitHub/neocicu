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

### Experimental nonlinear DC slice

`neocicu_sim_core::nonlinear::solve` is an additive, experimental API for
explicitly bound ideal resistors, independent voltage and current sources,
zero-series-resistance Shockley diodes, NPN/PNP DC Ebers–Moll BJTs, Level 1
NMOS/PMOS channel models, and classic NJF/PJF models. It does not change or
replace linear `dc::solve`; it accepts either a caller-assembled device list
or `FlatNetlist` plus an explicit role-binding map. Nonzero diode `Rs` is
rejected with a field-specific error.

`adapt_flatnetlist` requires exactly one typed `FlatDeviceBinding` for every
flattened instance. Terminal roles refer to stable pin IDs, never pin ordering
or display names; every declared component pin must be role-bound and connected.
Canonical flattened `ComponentRef` and `NetId` values (including hierarchy
paths and `NetId::Ground`) are copied directly into the solver devices.
Unsupported kinds, unknown/missing/duplicate role pins, unconnected pins,
extra bindings, and kind mismatches are errors rather than guessed mappings.
JFETs use the explicit typed binding while the model schema has no JFET kind;
no model-schema mutation or implicit defaults are introduced.

Resistors, voltage sources, and current sources require one numeric typed SI
parameter named `resistance`/Ohm, `voltage`/Volt, or `current`/Ampere,
respectively. `Component::value` strings are not parsed and never serve as a
fallback. Nonlinear model cards are supplied as explicit typed SI structs in
the binding; non-empty component parameter lists for those devices are rejected
to avoid silently ignoring model metadata.

Diode parameters `Is` and `N`, plus nonnegative series resistance `Rs`, and
BJT parameters (`Is`, `Bf`, `Br`, `Nf`, `Nr`) are required explicit
inputs. A diode with nonzero `Rs` solves the internal junction voltage by a
bracketed scalar solve and stamps the resulting differential conductance.
BJT currents are positive into collector, base,
and emitter terminals; the PNP implementation transforms `Veb`/`Vcb` and
inverts the NPN transport currents per T-302 Rev2.

MOSFET inputs require explicit signed `Vto`, positive `Kp`, `W`, and `L`, and
nonnegative `Lambda` (in SI units); this slice requires `Vto > 0` for NMOS and
`Vto < 0` for PMOS, matching the SPICE signed-threshold convention. Evaluation normalizes polarities
and reverses drain/source roles when normalized `Vds < 0`. The four-terminal
binding requires D/G/S/B, but this slice models only the channel: gate current
is zero, body current and body effect are absent, and B does not alter channel
current. A floating body net can therefore make a circuit singular; connect B
explicitly to a determined net. Capacitances, subthreshold conduction,
mobility degradation, and other higher-order effects are not modeled.
With `beta_m = Kp*W/L`, normalized overdrive `u = Vgs - Vto`, and
`v = |Vds|`, the channel uses `Id = beta_m*(u*v - v^2/2)*(1+Lambda*v)` in
triode (`0 < v < u`) and
`Id = beta_m*u^2/2*(1+Lambda*v)` in saturation (`v >= u > 0`); it is zero in
cutoff (`u <= 0`). Reversing normalized D/S reverses the drain-current sign.

NJF/PJF models require explicit finite signed `Vto` (strictly negative for NJF,
strictly positive for PJF), positive canonical SPICE `Beta` in A/V², nonnegative
`Lambda` in 1/V, positive gate-junction `Is` in A, and positive emission
coefficient `N`. The API excludes Parker–Skellern `B` and supports its classic
`B=1` behavior only.

The solver uses the fixed T-302 Rev2 nominal thermal voltage and deterministic
dense scaled-pivot Newton iterations. Bounded residual backtracking damps
Newton updates against the staged equations. Residual tests use `abstol + reltol *
max(|Iin|, |Iout|)` for KCL and the corresponding voltage scaling for source
constraints; voltage and current updates must also satisfy their respective
absolute-plus-relative criteria. PN-junction-aware step limits control diode
and BJT trial voltage changes; gate and channel-control changes are limited for
MOSFET/JFET control changes. Each next iteration and accepted result evaluate the unclipped
physical device equations. The report includes explicit ground KCL, source
constraints, signed branch currents, and separate multi-terminal currents.

The JFET slice uses the classic SPICE square-law equations and canonical SPICE
`Beta` convention (no one-half factor in saturation, factor two in the linear
region). It is equivalent to ngspice's active Parker–Skellern channel equations
only at `B = 1`, where `Bfac = 0`; the Parker–Skellern `B` parameter is not
implemented. Both gate-source and gate-drain junctions use explicit Shockley
`Is` and `N`; no physical `gmin` is added, and the equations are not clamped.
Native ngspice reverse-gate comparisons therefore need care: ngspice applies a
low-voltage junction limiting expression and adds circuit `gmin`, while this
slice evaluates the unclipped Shockley law with no solver-aid conductance.
Strongly forward-biased gate junctions can make the system ill-conditioned and
may be reported as singular rather than silently regularized.

`solve_with_aids` optionally applies bounded, deterministic geometric gmin
stages, linear scaling of both independent voltage and current sources, and a separate
pseudo-transient continuation based on temporary conductance to the previous
iterate. The latter is a numerical continuation aid, not physical capacitance
or transient integration. `AidedReport::attempts` records each parameter,
success/failure, and per-attempt residual/update/iteration diagnostics (those
metrics include that stage's aid terms); the final verification metrics are
for the original equations. `AidFailure` retains the terminal solver error and
trace. A continuation-stage result is never returned as an operating point:
all aids are removed, sources restored to full value, and the original
residual and update tolerances are rechecked.
Schedules are capped at 128 stages. These techniques improve the search but do
not guarantee a root or select a unique branch. The asymmetric cross-coupled
BJT test compares no-aid Newton, each aid independently, and all aids combined
with a common 60-iteration per-solve cap and fixed schedules. For its explicit
asymmetry, direct Newton exhausts the cap while each aided strategy reaches the
same selected collector branch and passes physical verification. The simpler
diode-clamp cases exercise aid stages only; they do not claim convergence
improvement.

An initial pinned ngspice-42 reference capture is recorded at
`crates/sim-core/tests/fixtures/ngspice42-op.txt` (Debian Ubuntu Noble package
`42+ds-3build1`, ngspice-42, 2024-03-31 build). It includes D1 diode clamp,
M1/M2 MOS1, J1/J2 JFET, native Q1/Q2 BJT diagnostic cases, and both L1 latch
states. The log's printed values are tool captures, not values inferred from
Neocicu. This is a captured reference record with a **partial automated
comparison harness**, not complete SPICE coverage. Automated comparisons cover
D1 `v(out)`, MOS1 NMOS `v(d)`, and MOS1 PMOS `v(d)` with
`max(5e-5 V, 2e-5 * |reference|)` tolerances (the absolute floor allows for
the capture's printed precision); independent diode/load-line and MOSFET
analytic checks remain in the unit tests. Both latch-state tests also check
captured `c1/c2` values at `5e-5 V` absolute tolerance and retain independent
Ebers–Moll KCL checks. These are bounded observation comparisons, not full
SPICE compatibility tests. J1/J2 remain diagnostic-only: ngspice-42 printed
that model parameter `N` is unrecognized/ignored and its gate junction
limiting/current conventions are not yet mapped defensibly, so their values
are deliberately not counted as passes. BJT captures similarly remain
diagnostic only. D1's ngspice `v(out)` is
0.6928910 V (`@D1[id]` 4.307675 mA), while Neocicu uses its pinned
300.15 K thermal voltage and Shockley law; observed difference is retained,
not silently normalized. MOS1/MOS2 and NJF/PJF mappings are documented in the
capture. MOS1 uses body tied to source (the Neocicu model has no body effect).
JFET comparison is restricted to B=1; ngspice emitted an ignored-`N` warning,
and its reverse-junction `ig` includes implementation behavior not equivalent
to Neocicu's unclamped Shockley junctions/no physical gmin. The BJT capture is
native Gummel–Poon and is diagnostic only: it is not a validated Ebers–Moll
reference. Latch node voltages capture both stable branches, but native BJT
mapping remains a caveat and is not proof of transistor-level equivalence.
No uniform numerical tolerance is claimed for these captured values; the
remaining diagnostic-only values have no cross-simulator tolerance. The
existing solver's default residual/update tolerances are not cross-simulator
acceptance tolerances. Capture regeneration used ngspice-42 batch mode via
the checked-in `.cir` inputs; fixture provenance and SHA-256 checksums are
recorded in `crates/sim-core/tests/fixtures/SHA256SUMS` (verify with
`sha256sum -c SHA256SUMS` from that directory). A future comparison matrix
must explicitly classify JFET gmin/limiting and BJT mapping differences.

This remains an experimental diode/BJT/MOSFET/JFET foundation without a full
automated ngspice reference comparison harness. The adapter only supports its documented bounded
device kinds; it does not extend the source schema or the linear solver.
Pseudo-transient continuation is not a transient-analysis claim. It is not
T-302-complete.

### Bounded linear transient slice (T-303, incomplete)

`neocicu_sim_core::transient::solve` is an additive caller-driven linear R/C/L
integrator. The caller supplies a node-indexed network (node 0 is explicit
ground), positive finite element values, initial conditions, source callback,
breakpoints and hard work limits. It does not adapt `FlatNetlist`, infer
terminals, parse source descriptions, or evaluate waveforms. Current-source
callbacks return amperes and voltage-source callbacks return volts.

At `start`, capacitor voltages and inductor currents are hard MNA constraints
solved jointly with KCL and ideal voltage-source constraints. Missing ICs are
invalid input; inconsistent constraints produce `InitialInconsistent` and
non-unique constraints produce `InitialNonUnique`. No IC is relaxed or
overridden. Ideal impulses are not modeled. Subsequent integration uses
backward Euler only. A step-doubling estimate (one full step versus two half
steps) controls the timestep over node voltages, capacitor voltages, and
inductor currents. `abs_tol` is the absolute voltage-state tolerance (V),
`abs_current_tol` is the absolute inductor-current tolerance (A), and
`rel_tol` is a shared dimensionless relative tolerance; each state uses
`abs_tol + rel_tol * max(abs(coarse), abs(fine))` in its own units. Rejected
trials do not commit any state. Breakpoints
must be strictly increasing, inside the requested interval, and are landed on
exactly. The source callback is sampled at each step's right endpoint, so an
event value is the post-event/right-continuous value. Duplicate-time PWL knots
must be collapsed by the caller to their final knot value (last duplicate wins).

The implementation is a bounded reference slice, not a real-time guarantee:
reports attempted/accepted/rejected steps and linear solve counts, with caller
caps on steps and rejections (and fixed maximum dimensions of 256 nodes and
512 elements). The 1 kOhm/1 uF, 1 V/10 us ramp through 3 ms with a 2 us
maximum step used 1,540 attempts (1,539 accepted, 1 rejected) and 4,621
linear solves. These deterministic operation counters bound algorithmic work,
not elapsed time. The dense solve row/column-equilibrates the matrix before
scaled partial pivoting and uses a relative rank threshold of
`16 * dimension * f64::EPSILON`; zero rows are handled as inconsistent or
rank-deficient during constrained initialization, not regularized. Its dense
solve is cubic in the MNA
dimension; no wall-clock deadline, scalability threshold, nonlinear device,
trapezoidal/Gear method, or stiff-solver claim is made. T-303 remains open,
including the acceptance criterion “real-time feasible.”

- **Nonlinear OP** — damping, full model-card and reference-matrix validation.
- **DC** — sweep, sensitivity, pole-zero.
- **Transient** — adaptive timestep, LTE control, trapezoidal/Gear, event
  breakpoints, discontinuity handling, stiff solvers, real-time pacing.
- **AC** — small-signal sweep, Bode, stability margins.
- **Noise** — thermal + flicker + shot, noise figure, input-referred.
- **Monte-Carlo / tolerance / worst-case corners / mismatch / yield.**
- **Mixed-signal** — digital/analog coupling.
- **MCU co-sim** — firmware in lockstep; ADC/DAC timing; interrupts.
- **SPICE-compatible** — read `.model`/`.subckt`, SPICE3/XSPICE, ngspice/Xyce.

## Digital simulation

The event kernel resolves multiple drivers on a net by strength while
preserving the four logic states. Conflicting active drivers of equal
strength produce `X`, and an undriven net resolves to `Z`.

Configure a gate's propagation delay with `set_gate_delay` before the first
run. A zero delay updates the output in the next delta at the same physical
time. A positive delay is inertial: if the gate's candidate output changes
before the pending event becomes due, the pending transition is replaced or
cancelled. A pulse exactly as wide as the delay propagates. Due gate events
and external stimuli at the same time are resolved as one batch.

The four-state event kernel can report setup and hold violations for a pair
of resolved nets. Register a `TimingCheck` before the first run. The check
uses integer picoseconds, and a zero window disables its constraint. Only
a resolved `0` to `1` transition triggers a clock edge. Any change in the
resolved data value is a transition, including transitions to or from `X`
and `Z`.

A transition exactly one setup or hold window away passes. Data changed in
the same batch as a rising edge violates both positive windows. For separate
batches, hold is measured from the most recent rising edge that precedes the
data batch, including earlier deltas at the same physical time. Violations
identify the data and clock nets and leave their values intact. History is
retained between calls to `run_until`.

`digital_bridge::InputThresholds` converts sampled voltages to logic values
for digital stimuli. Voltages between the configured thresholds and invalid
samples become `X`. `digital_bridge::OutputLevels` converts a resolved net
value to a configured voltage, an unknown output, or a high-impedance
output. An external scheduler supplies sampling times, output impedance, and
analog solver integration. Coordinated analog and digital stepping is tracked
in T-310.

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
