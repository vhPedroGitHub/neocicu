#!/usr/bin/env python3
"""Verify the voltage-divider example from first principles (standard library only).

What this script does:
  1. Parse the SPICE-style netlist next to this file (divider.cir).
  2. Check that it really is the intended divider topology.
  3. Compute the DC operating point analytically (closed form, ideal parts).
  4. Compare the result with the canonical, independently derived reference in
     tests/fixtures/divider/expected.json, using that fixture's own tolerances.
  5. Optionally cross-check with ngspice if it is installed (--ngspice).

Nothing here is fabricated: the analytic values come from Ohm's law and KVL/KCL,
and the comparison can fail if the netlist or the reference no longer agree.

Usage:
    python3 examples/voltage-divider/verify.py
    python3 examples/voltage-divider/verify.py --ngspice
"""

import argparse
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
NETLIST = HERE / "divider.cir"
REFERENCE = HERE.parent.parent / "tests" / "fixtures" / "divider" / "expected.json"

# SPICE magnitude suffixes. "meg" is mega, while plain "m" is milli.
SUFFIXES = {
    "": 1.0,
    "t": 1e12,
    "g": 1e9,
    "meg": 1e6,
    "k": 1e3,
    "m": 1e-3,
    "u": 1e-6,
    "n": 1e-9,
    "p": 1e-12,
    "f": 1e-15,
}


class VerificationError(Exception):
    """Raised when a check fails or an input is malformed."""


def parse_quantity(token):
    """Parse a SPICE numeric literal such as '10', '1k' or '3K' into SI."""
    text = token.strip()
    if not text:
        raise VerificationError("empty numeric token")
    lower = text.lower()
    suffix = ""
    for candidate in sorted(SUFFIXES, key=len, reverse=True):
        if candidate and lower.endswith(candidate):
            suffix = candidate
            break
    number = lower[: len(lower) - len(suffix)] if suffix else lower
    try:
        value = float(number) * SUFFIXES[suffix]
    except (ValueError, KeyError) as error:
        raise VerificationError("cannot parse SPICE value {!r}".format(token)) from error
    if not math.isfinite(value):
        raise VerificationError("non-finite SPICE value {!r}".format(token))
    return value


def parse_netlist(path):
    """Parse the small subset of SPICE used by this example.

    Returns dicts for the voltage source and the two resistors, each with the
    node names and SI value. Comments (*) and control lines are ignored.
    """
    source = resistor_a = resistor_b = None
    for raw in path.read_text(encoding="ascii").splitlines():
        line = raw.split("*", 1)[0].strip()
        if not line or line.startswith("."):
            continue
        parts = line.split()
        name = parts[0].upper()
        if name.startswith("V"):
            if len(parts) != 5 or parts[3].upper() != "DC":
                raise VerificationError("expected 'V<name> <pos> <neg> DC <value>'")
            if source is not None:
                raise VerificationError("unexpected second voltage source in example")
            source = {
                "positive": parts[1],
                "negative": parts[2],
                "voltage": parse_quantity(parts[4]),
            }
        elif name.startswith("R"):
            if len(parts) != 4:
                raise VerificationError("expected 'R<name> <n1> <n2> <value>'")
            entry = {
                "a": parts[1],
                "b": parts[2],
                "resistance": parse_quantity(parts[3]),
            }
            if resistor_a is None:
                resistor_a = entry
            elif resistor_b is None:
                resistor_b = entry
            else:
                raise VerificationError("unexpected third resistor in example")
        else:
            raise VerificationError("unsupported element {}".format(name))
    if source is None or resistor_a is None or resistor_b is None:
        raise VerificationError("divider.cir must contain V1, R1 and R2")
    return source, resistor_a, resistor_b


def check_topology(source, r1, r2):
    """Require V1 -> R1 -> R2 -> ground, otherwise the formula would be wrong."""
    ground = "0"
    a, b = r1["a"], r1["b"]
    c, d = r2["a"], r2["b"]
    # Be explicit rather than clever: R1 must touch V1+, R2 must touch ground,
    # and R1/R2 must share exactly one node (the output).
    r1_nodes, r2_nodes = {a, b}, {c, d}
    shared = r1_nodes & r2_nodes
    ok = (
        source["negative"] == ground
        and source["positive"] in r1_nodes
        and ground in r2_nodes
        and len(shared) == 1
        and ground not in r1_nodes
        and source["positive"] not in r2_nodes
        and a != b
        and c != d
    )
    if not ok:
        raise VerificationError(
            "netlist is not the expected divider: V1+ -> R1 -> out -> R2 -> ground"
        )
    return next(iter(shared))


def compare(label, actual, expected, absolute, relative):
    """Fail when |actual - expected| exceeds abs + rel * max(|a|, |e|)."""
    if not all(math.isfinite(x) for x in (actual, expected, absolute, relative)):
        raise VerificationError("{}: non-finite value or tolerance".format(label))
    if absolute < 0 or relative < 0:
        raise VerificationError("{}: negative tolerance".format(label))
    error = abs(actual - expected)
    limit = absolute + relative * max(abs(actual), abs(expected))
    if error > limit:
        raise VerificationError(
            "{}: computed={:.12g}, reference={:.12g}, error={:.6g}, limit={:.6g}".format(
                label, actual, expected, error, limit
            )
        )
    print("  {:<10} computed={:> .9g}  reference={:> .9g}  OK".format(
        label, actual, expected
    ))


def analytic(source, r1, r2, out_node):
    """Closed-form DC solution of an ideal divider (no parasitics)."""
    voltage = source["voltage"]
    r1_value, r2_value = r1["resistance"], r2["resistance"]
    total = r1_value + r2_value
    if voltage == 0 or r1_value <= 0 or r2_value <= 0 or total == 0:
        raise VerificationError("need positive resistors and a non-zero source")
    v_in = voltage
    v_out = voltage * r2_value / total
    current = voltage / total
    return {
        "out_node": out_node,
        "V(in)": v_in,
        "V(out)": v_out,
        "I(R1)": current,
        "I(R2)": current,
        "I_source": current,
        "P_total": voltage * voltage / total,
    }


def check_reference(values, reference):
    """Compare computed values to the canonical fixture analytic reference."""
    reference_values = reference["analytical"]
    tolerance = reference["tolerances"]["analytic_vs_numeric"]
    voltage_abs = tolerance["voltage_abs"]
    current_abs = tolerance["current_abs"]
    compare("V(in)", values["V(in)"], reference_values["V(in)"]["value"],
            voltage_abs, tolerance["voltage_rel"])
    compare("V(out)", values["V(out)"], reference_values["V(out)"]["value"],
            voltage_abs, tolerance["voltage_rel"])
    compare("I(R1)", values["I(R1)"], reference_values["I(R1)"]["value"],
            current_abs, tolerance["current_rel"])
    compare("I(R2)", values["I(R2)"], reference_values["I(R2)"]["value"],
            current_abs, tolerance["current_rel"])
    compare("P_total", values["P_total"], reference_values["P_total"]["value"],
            current_abs, 0.0)


def check_ngspice(values, reference):
    """Optional: require ngspice to reproduce the analytic values within tolerance."""
    binary = shutil.which("ngspice")
    if not binary:
        print("ngspice: not installed; optional cross-check skipped")
        return
    source = NETLIST.read_text(encoding="ascii").splitlines()
    if not source or source[-1].strip().lower() != ".end":
        raise VerificationError("divider.cir must end with .end")
    control = [
        ".control", "set noaskquit", "set numdgt=15", "set wr_singlescale", "run",
        "wrdata result.dat v(in) v(out) i(v1)", "quit", ".endc", ".end",
    ]
    with tempfile.TemporaryDirectory(prefix="neocicu-example-") as temporary:
        directory = Path(temporary)
        path = directory / "divider.cir"
        path.write_text("\n".join(source[:-1] + control) + "\n", encoding="ascii")
        result = subprocess.run(
            [binary, "-b", str(path)], cwd=directory, text=True,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30,
        )
        data = directory / "result.dat"
        if result.returncode != 0 or not data.is_file():
            raise VerificationError("ngspice failed: " + result.stdout.strip())
        rows = [line.split() for line in data.read_text(encoding="ascii").splitlines() if line]
        if len(rows) != 1 or len(rows[0]) != 4:
            raise VerificationError("ngspice did not return exactly one operating point")
        # V(in), V(out) and I(V1); ngspice reports source current into the
        # positive terminal, so a supplying source shows a negative branch value.
        measured = [float(x) for x in rows[0][1:]]
        if not all(math.isfinite(x) for x in measured):
            raise VerificationError("ngspice returned non-finite data")
        tolerance = reference["tolerances"]["vs_ngspice"]
        compare("ngspice V(in)", measured[0], values["V(in)"],
                tolerance["voltage_abs"], tolerance["voltage_rel"])
        compare("ngspice V(out)", measured[1], values["V(out)"],
                tolerance["voltage_abs"], tolerance["voltage_rel"])
        compare("ngspice I(R1)", -measured[2], values["I(R1)"],
                tolerance["current_abs"], tolerance["current_rel"])
        print("ngspice: operating point matches the analytic values")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--ngspice", action="store_true",
        help="also cross-check with ngspice if it is installed",
    )
    args = parser.parse_args(argv)

    try:
        reference = json.loads(REFERENCE.read_text(encoding="utf-8"))
        source, r1, r2 = parse_netlist(NETLIST)
        out_node = check_topology(source, r1, r2)
        values = analytic(source, r1, r2, out_node)
        print("divider example: DC operating point of {}".format(NETLIST.name))
        print("  V1 = {} V, R1 = {} Ohm, R2 = {} Ohm, output node = '{}'".format(
            source["voltage"], r1["resistance"], r2["resistance"], out_node
        ))
        print("  formulas: V(out) = V1*R2/(R1+R2), I = V1/(R1+R2), P = V1^2/(R1+R2)")
        print("analytic checks against {}:".format(
            REFERENCE.relative_to(HERE.parent.parent)
        ))
        check_reference(values, reference)
        if args.ngspice:
            check_ngspice(values, reference)
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired, VerificationError) as error:
        print("FAIL: {}".format(error), file=sys.stderr)
        return 1
    print("PASS: example matches the independently derived reference.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
