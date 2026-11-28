# Examples

Runnable, checked-in examples for the functionality that **exists today** in
Neocicu. This directory is intentionally small and dependency-free: no build
step, no network access, and no GUI required.

> **Status (v0.1.0 scaffold):** the only simulation implemented so far is the
> deterministic **linear DC operating point** solver in `neocicu-sim-core`.
> CLI subcommands, MCP tools, transient/AC/nonlinear analysis,
> MCU backends and 3D export are **planned, not available**. See the
> [docs hub](../docs/index.html) for the current-status table.

## Available examples

| Example | What it demonstrates | Requirements |
|---|---|---|
| [`voltage-divider/`](voltage-divider/README.md) | Ideal resistive divider DC operating point, analytic verification, optional ngspice cross-check, and the matching Rust solver test | Python 3 (stdlib); optional `ngspice`; optional Rust toolchain |

## Run an example

From the repository root:

```bash
python3 examples/voltage-divider/verify.py
```

Expected (no ngspice installed):

```
PASS: example matches the independently derived reference.
```

With `ngspice` on `PATH`, add `--ngspice` to cross-check the operating point:

```bash
python3 examples/voltage-divider/verify.py --ngspice
```

A stdlib-only unittest locks in both the passing example and the negative cases
(wrong values and wrong topologies are rejected):

```bash
python3 -m unittest discover -s examples/voltage-divider -v
```

If ngspice is absent the optional check is skipped with a clear message; the
analytic verification still runs and still passes or fails on its own merits.

## What is verified, and how

- The example netlist (`divider.cir`) is a teaching copy of the canonical
  fixture at `tests/fixtures/divider/`. Its values are **not** invented here:
  they are the fixture's `V1 = 10 V`, `R1 = 1 kOhm`, `R2 = 3 kOhm`.
- `verify.py` parses that netlist, checks the divider topology, computes the
  closed-form DC solution from Ohm's law and KVL/KCL, and compares it with the
  fixture's independently derived `expected.json` using that fixture's own
  tolerances. A mismatch (wrong netlist or wrong reference) **fails loudly**.
- The same topology is solved by Rust in
  `crates/sim-core/tests/linear_dc.rs::solves_divider_fixture_with_kirchhoff_and_reproducible_order`.
  Run just that test with:
  `cargo test -p neocicu-sim-core solves_divider_fixture`.
- The fixture reference values are analytic, **not** claimed to be simulator
  output. When ngspice is installed, `--ngspice` performs a real comparison
  within the fixture's `vs_ngspice` tolerances; otherwise no simulator is run.

See [`docs/GETTING-STARTED.md`](../docs/GETTING-STARTED.md) for the full
walkthrough and [`docs/TESTING.md`](../docs/TESTING.md) for the fixture and
verification methodology.
