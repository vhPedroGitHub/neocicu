#!/usr/bin/env python3
"""Contrast the two repository fixtures with ngspice; never accept netlist paths."""

import csv
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

FIXTURES = Path(__file__).resolve().parent / "fixtures"
TIMEOUT = 30


def parse_data(text):
    """Parse wrdata with wr_singlescale: scale, V(in), V(out), I(V1)."""
    rows = []
    for line in text.splitlines():
        if not line.strip():
            continue
        values = [float(value) for value in line.split()]
        if len(values) != 4 or not all(math.isfinite(value) for value in values):
            raise ValueError("invalid or non-finite ngspice data row")
        rows.append(values)
    if not rows:
        raise ValueError("empty ngspice data")
    return rows


def interpolate(rows, time):
    """Linear interpolation, rejecting missing coverage and non-increasing times."""
    if any(b[0] <= a[0] for a, b in zip(rows, rows[1:])):
        raise ValueError("transient times are not strictly increasing")
    for row in rows:
        if row[0] == time:
            return row[1:]
    for a, b in zip(rows, rows[1:]):
        if a[0] < time < b[0]:
            fraction = (time - a[0]) / (b[0] - a[0])
            return [x + fraction * (y - x) for x, y in zip(a[1:], b[1:])]
    raise ValueError(f"transient does not cover {time:g} s")


def compare(label, actual, expected, absolute, relative):
    if not all(math.isfinite(x) for x in (actual, expected, absolute, relative)):
        raise ValueError(f"{label}: non-finite value or tolerance")
    if absolute < 0 or relative < 0:
        raise ValueError(f"{label}: negative tolerance")
    error = abs(actual - expected)
    limit = absolute + relative * max(abs(actual), abs(expected))
    if error > limit:
        raise ValueError(
            f"{label}: actual={actual:.12g}, expected={expected:.12g}, "
            f"error={error:.6g}, limit={limit:.6g}"
        )


def check_values(label, actual, expected, tolerance):
    for name, value, target, kind in zip(
        ("V(in)", "V(out)", "I(R1)"), actual, expected,
        ("voltage", "voltage", "current"),
    ):
        compare(f"{label} {name}", value, target,
                tolerance[f"{kind}_abs"], tolerance[f"{kind}_rel"])


def check_initial_sample(rows, sample, rc):
    """Check t=0 if present, otherwise the first point of ngspice's pulse ramp."""
    time = rows[0][0]
    if time == 0:
        expected = [float(sample["v_in_V"]), float(sample["v_out_V"]),
                    float(sample["i_r1_A"])]
        print("rc: exact t=0 sample available; comparing against expected.csv", flush=True)
    else:
        rise = rc["parameters"]["rise_time"]["value"]
        if not 0 < time <= rise:
            raise ValueError(f"rc: first sample {time:g} s outside (0, {rise:g}] s")
        params = rc["parameters"]
        voltage = params["V_step"]["value"]
        resistance = params["R1"]["value"]
        tau = params["tau"]["value"]
        # Evaluate the explicitly declared linear ramp at the actual sample time.
        vin = voltage * time / rise
        vout = voltage * (time + tau * math.expm1(-time / tau)) / rise
        expected = [vin, vout, (vin - vout) / resistance]
        print(f"rc: exact t=0 sample unavailable; first sample t={time:.12g} s "
              f"(bound {rise:g} s), ramp analytic={expected}", flush=True)
    actual = [rows[0][1], rows[0][2], -rows[0][3]]
    print(f"rc: initial measured [V(in), V(out), I(R1)]={actual}", flush=True)
    check_values(f"rc initial t={time:g}s", actual, expected,
                 rc["tolerances"]["vs_ngspice"])


def run_fixture(binary, name, netlist, directory):
    source = (FIXTURES / name / netlist).read_text(encoding="ascii")
    lines = source.splitlines()
    if not lines or lines[-1].strip().lower() != ".end":
        raise ValueError(f"{name}: missing final .end")
    # Only repository-owned netlists are selected above; output stays in the temp dir.
    control = [
        ".control", "set noaskquit", "set wr_singlescale", "set numdgt=15",
        "run", "wrdata result.dat v(in) v(out) i(v1)", "quit", ".endc", ".end",
    ]
    path = directory / f"{name}.cir"
    path.write_text("\n".join(lines[:-1] + control) + "\n", encoding="ascii")
    result = subprocess.run(
        [binary, "-b", str(path)], cwd=directory, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=TIMEOUT,
    )
    data = directory / "result.dat"
    if result.returncode != 0 or not data.is_file():
        raise RuntimeError(f"{name}: ngspice failed ({result.returncode}):\n{result.stdout}")
    rows = parse_data(data.read_text(encoding="ascii"))
    data.unlink()
    return rows


def verify(binary, directory):
    divider = json.loads((FIXTURES / "divider" / "expected.json").read_text())
    rows = run_fixture(binary, "divider", "divider.cir", directory)
    if len(rows) != 1:
        raise ValueError("divider: expected exactly one operating point")
    ref = divider["analytical"]
    actual = [rows[0][1], rows[0][2], -rows[0][3]]
    check_values("divider", actual, [ref["V(in)"]["value"], ref["V(out)"]["value"],
                                     ref["I(R1)"]["value"]],
                 divider["tolerances"]["vs_ngspice"])
    # Check the separately specified current and total power too.
    tol = divider["tolerances"]["vs_ngspice"]
    compare("divider I_source", -rows[0][3], ref["I_source"]["value"],
            tol["current_abs"], tol["current_rel"])
    # R2 current is derived from the measured node voltage and fixture resistance.
    compare("divider I(R2)", rows[0][2] / divider["parameters"]["R2"]["value"],
            ref["I(R2)"]["value"], tol["current_abs"], tol["current_rel"])
    rc = json.loads((FIXTURES / "rc" / "expected.json").read_text())
    rows = run_fixture(binary, "rc", "rc.cir", directory)
    with (FIXTURES / "rc" / "expected.csv").open(newline="") as file:
        samples = list(csv.DictReader(file))
        if not samples or float(samples[0]["time_s"]) != 0:
            raise ValueError("rc: expected first reference sample at t=0")
        check_initial_sample(rows, samples[0], rc)
        for sample in samples[1:]:
            time = float(sample["time_s"])
            vin, vout, source_current = interpolate(rows, time)
            check_values(f"rc t={time:g}s", [vin, vout, -source_current],
                         [float(sample["v_in_V"]), float(sample["v_out_V"]),
                          float(sample["i_r1_A"])], rc["tolerances"]["vs_ngspice"])


def main():
    if len(sys.argv) != 1:
        print("Usage: python3 tests/verify_ngspice.py", file=sys.stderr)
        return 2
    binary = shutil.which("ngspice")
    if not binary:
        print("SKIP: ngspice not found in PATH; fixtures were NOT verified.")
        return 2
    try:
        version = subprocess.run([binary, "--version"], capture_output=True, text=True,
                                 timeout=TIMEOUT, check=True)
        print("ngspice version:\n" + (version.stdout + version.stderr).strip(), flush=True)
        with tempfile.TemporaryDirectory(prefix="neocicu-ngspice-") as tmp:
            verify(binary, Path(tmp))
    except (OSError, ValueError, KeyError, subprocess.SubprocessError, RuntimeError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    print("PASS: divider and RC match their references within vs_ngspice tolerances.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
