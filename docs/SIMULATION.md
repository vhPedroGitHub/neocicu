# Simulation

Neocicu's `sim-core` is a **deterministic, real-time, mixed-signal** engine.

## Analyses

- **OP** — DC operating point (with gmin/source stepping, damping, continuation).
- **DC** — sweep, sensitivity, pole-zero.
- **Transient** — adaptive timestep, LTE control, trapezoidal/Gear, event
  breakpoints, discontinuity handling, stiff solvers, real-time pacing.
- **AC** — small-signal sweep, Bode, stability margins.
- **Noise** — thermal + flicker + shot, noise figure, input-referred.
- **Monte-Carlo / tolerance / worst-case corners / mismatch / yield.**
- **Mixed-signal** — 4-state event-driven digital + analog; timing checks.
- **MCU co-sim** — firmware in lockstep; ADC/DAC timing; interrupts.
- **SPICE-compatible** — read `.model`/`.subckt`, SPICE3/XSPICE, ngspice/Xyce.

## Real-time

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

CPU deterministic baseline; optional **wgpu compute** (T-316); sparse solvers;
symbolic reuse; real-time budget reporting. See `docs/ARCHITECTURE.md`.
