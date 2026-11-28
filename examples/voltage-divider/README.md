# Example: ideal resistive voltage divider (DC)

A tiny, fully checked-in example of the one simulation Neocicu can run today:
a **linear DC operating point**. It needs no build step, no GUI and no
simulator. Python 3 (standard library only) is enough.

> This example reuses the values of the canonical fixture
> `tests/fixtures/divider/`. It does not invent component values or imply that
> CLI, MCP, transient or nonlinear features exist. See the
> [docs hub](../../docs/index.html) for status.

## Circuit

```spice
* V1 (DC 10 V) -- in -- R1 (1 kOhm) -- out -- R2 (3 kOhm) -- ground (node 0)
V1 in 0 DC 10
R1 in out 1k
R2 out 0 3k
.op
.end
```

The full commented netlist is [`divider.cir`](divider.cir). Node `0` is ground;
`k = 1e3`. The topology and values are copied from
`tests/fixtures/divider/divider.cir` so the example can be checked against the
fixture's independently derived reference.

## Run it

From the repository root:

```bash
python3 examples/voltage-divider/verify.py
```

Sample output:

```
divider example: DC operating point of divider.cir
  V1 = 10.0 V, R1 = 1000.0 Ohm, R2 = 3000.0 Ohm, output node = 'out'
  formulas: V(out) = V1*R2/(R1+R2), I = V1/(R1+R2), P = V1^2/(R1+R2)
analytic checks against tests/fixtures/divider/expected.json:
  V(in)      computed= 10  reference= 10  OK
  V(out)     computed= 7.5  reference= 7.5  OK
  I(R1)      computed= 0.0025  reference= 0.0025  OK
  I(R2)      computed= 0.0025  reference= 0.0025  OK
  P_total    computed= 0.025  reference= 0.025  OK
PASS: example matches the independently derived reference.
```

A non-zero exit code with a `FAIL:` line means a real mismatch (for example,
edited netlist values or a changed reference). It is not a self-comparison.

## How the answer is obtained

For ideal elements, the closed-form DC solution is:

- `V(in) = V1 = 10 V`
- `V(out) = V1 * R2 / (R1 + R2) = 10 * 3000 / 4000 = 7.5 V`
- `I(R1) = I(R2) = V1 / (R1 + R2) = 10 / 4000 = 2.5 mA`
- `P_total = V1^2 / (R1 + R2) = 25 mW`

`verify.py` parses the netlist, checks that it is really the intended divider
topology, computes these values, and compares them with
`tests/fixtures/divider/expected.json` using that fixture's `analytic_vs_numeric`
tolerances. Branch-current sign conventions and tolerances are documented in
that reference file; no simulator output is substituted for the analytic values.

## Optional checks

With `ngspice` installed, compare the operating point against a real batch
simulation using the fixture's `vs_ngspice` tolerances:

```bash
python3 examples/voltage-divider/verify.py --ngspice
```

With a Rust toolchain, run the solver test that uses this same topology:

```bash
cargo test -p neocicu-sim-core solves_divider_fixture
```

The verifier's own stdlib-only tests (including negative cases) run with:

```bash
python3 -m unittest discover -s examples/voltage-divider -v
```

All of the above are optional. Without them the analytic verification still runs, passes
or fails, and requires only the Python standard library.

See [`docs/GETTING-STARTED.md`](../../docs/GETTING-STARTED.md) for the full
tutorial and [`docs/TESTING.md`](../../docs/TESTING.md) for fixture methodology.
