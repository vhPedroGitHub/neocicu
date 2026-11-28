#!/usr/bin/env python3
"""Stdlib-only tests for the voltage-divider example verifier.

Run with: python3 -m unittest discover -s examples/voltage-divider -v

These tests check that the verifier accepts the correct example and rejects
wrong values and wrong topologies, so it stays a real check rather than a
self-comparison. No simulator or third-party package is required.
"""

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("divider_verify", HERE / "verify.py")
verify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verify)


class DividerVerifierTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.reference = json.loads(verify.REFERENCE.read_text(encoding="utf-8"))
        cls.source, cls.r1, cls.r2 = verify.parse_netlist(verify.NETLIST)

    def test_checked_in_example_passes(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = verify.main([])
        self.assertEqual(code, 0)
        self.assertIn("PASS", output.getvalue())

    def test_parse_spice_suffixes(self):
        self.assertEqual(verify.parse_quantity("10"), 10.0)
        self.assertEqual(verify.parse_quantity("1k"), 1000.0)
        self.assertEqual(verify.parse_quantity("3K"), 3000.0)
        self.assertEqual(verify.parse_quantity("1meg"), 1e6)
        self.assertEqual(verify.parse_quantity("1m"), 1e-3)
        self.assertEqual(verify.parse_quantity("1u"), 1e-6)

    def test_analytic_closed_form(self):
        out_node = verify.check_topology(self.source, self.r1, self.r2)
        values = verify.analytic(self.source, self.r1, self.r2, out_node)
        self.assertEqual(out_node, "out")
        self.assertAlmostEqual(values["V(in)"], 10.0)
        self.assertAlmostEqual(values["V(out)"], 7.5)
        self.assertAlmostEqual(values["I(R1)"], 0.0025)
        self.assertAlmostEqual(values["P_total"], 0.025)

    def test_rejects_wrong_reference_value(self):
        out_node = verify.check_topology(self.source, self.r1, self.r2)
        values = verify.analytic(self.source, self.r1, self.r2, out_node)
        wrong = dict(values)
        wrong["V(out)"] = 7.6
        with self.assertRaises(verify.VerificationError):
            verify.check_reference(wrong, self.reference)

    def test_rejects_wrong_topology(self):
        wrong_r1 = {"a": "in", "b": "0", "resistance": 1000.0}
        with self.assertRaises(verify.VerificationError):
            verify.check_topology(self.source, wrong_r1, self.r2)


if __name__ == "__main__":
    unittest.main()
