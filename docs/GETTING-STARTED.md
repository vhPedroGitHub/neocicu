# Getting started (scaffold build)

This tutorial shows how to verify a linear DC operating point. The desktop
shell is available with `cargo run -p neocicu-app` on a machine with graphics
support. The divider walkthrough uses the checked-in netlist and Python.
See the [docs hub](index.html) for other features and references.

## What you need

- **Python 3** (standard library only) for the runnable example — nothing to install.
- **Rust toolchain** (version pinned in `rust-toolchain.toml`) only if you want
  to run the Rust solver tests.
- **ngspice** *(optional)* only if you want an independent simulator cross-check.

All commands below are run from the repository root.

## 1. Run the checked-in example

```bash
python3 examples/voltage-divider/verify.py
```

The example is an ideal divider: a `10 V` source feeding `R1 = 1 kOhm` in
series with `R2 = 3 kOhm` to ground. `verify.py` reads the netlist, checks the
topology, computes the DC operating point analytically, and compares it with
the repository's independently derived reference:

```
V(out) = V1 * R2 / (R1 + R2) = 10 * 3000 / 4000 = 7.5 V
I(R1)  = I(R2) = V1 / (R1 + R2) = 10 / 4000 = 2.5 mA
P      = V1^2 / (R1 + R2) = 25 mW
```

A successful run ends with:

```
PASS: example matches the independently derived reference.
```

If the netlist or the reference is changed incorrectly, the script fails with
a specific numeric mismatch — it is a real check, not a self-comparison.
The stdlib-only tests confirm both the pass case and the failure cases:

```bash
python3 -m unittest discover -s examples/voltage-divider -v
```

## 2. Read the netlist

[`examples/voltage-divider/divider.cir`](../examples/voltage-divider/divider.cir)
uses a small subset of SPICE syntax:

```spice
V1 in 0 DC 10
R1 in out 1k
R2 out 0 3k
.op
.end
```

SPICE suffixes follow the reference: `k = 1e3`, `meg = 1e6`, `m = 1e-3`
(milli, **not** mega), `u = 1e-6`, `n = 1e-9`. Node `0` is ground.

## 3. (Optional) cross-check with ngspice

If `ngspice` is installed:

```bash
python3 examples/voltage-divider/verify.py --ngspice
```

This runs a real batch simulation and checks `V(in)`, `V(out)` and `I(R1)`
against the analytic values within the tolerances declared in
`tests/fixtures/divider/expected.json` (the `vs_ngspice` set). Without ngspice,
the script reports that the optional check was skipped. No simulator output is
ever substituted for the analytic reference.

## 4. (Optional) run the Rust DC solver test

The same divider topology is solved in Rust using modified nodal analysis. Run
only that test (no full workspace run needed):

```bash
cargo test -p neocicu-sim-core solves_divider_fixture
```

It verifies node voltages, branch currents, KCL/KVL, residual errors and
deterministic ordering against the same fixture. This is the real, checked-in
implementation behind the DC feature — not a planned API.

## 5. Build and test the workspace

```bash
cargo test --workspace
```

See [`docs/TESTING.md`](TESTING.md) for fixture methodology and
[`AGENTS.md`](../AGENTS.md) for contributor rules.

## What is not available yet

Do not expect these to work in this build; they are documented as targets, not
as shipped features:

- Schematic editing and simulation through the desktop shell are roadmap items.
- `cargo run -p neocicu-cli -- <subcommand>` — the CLI has no real subcommands
  yet (`T-402`); running it today prints a scaffold message.
- `cargo run -p neocicu-mcp-server` — MCP tools are planned (`T-401`); see
  [`docs/MCP.md`](MCP.md) for the intended interface.
- Transient, AC, nonlinear, noise, Monte-Carlo, MCU or 3D workflows — described
  in [`docs/SIMULATION.md`](SIMULATION.md),
  [`docs/MICROCONTROLLERS.md`](MICROCONTROLLERS.md) and
  [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) as design targets.
- Installers or release downloads — no artifacts are assumed to be published.

For progress, read [`PLAN.md`](../PLAN.md) and the task board under `tasks/`.
