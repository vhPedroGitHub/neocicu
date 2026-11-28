import csv
from decimal import Decimal, localcontext
import json
import unittest

from verify_ngspice import FIXTURES, check_initial_sample, compare, interpolate, parse_data


class VerificationTests(unittest.TestCase):
    def test_parse_scientific_data(self):
        self.assertEqual(parse_data("0 1e0 0 -1e-3\n1e-3 1 .5 -5e-4\n"),
                         [[0, 1, 0, -0.001], [0.001, 1, 0.5, -0.0005]])

    def test_parse_rejects_bad_data(self):
        for data in ("", "0 1 2", "0 1 nan 3", "header"):
            with self.subTest(data=data), self.assertRaises(ValueError):
                parse_data(data)

    def test_interpolation_and_bounds(self):
        rows = [[0, 1, 0, -1], [2, 1, 1, 0]]
        self.assertEqual(interpolate(rows, 1), [1, 0.5, -0.5])
        self.assertEqual(interpolate(rows, 0), [1, 0, -1])
        with self.assertRaises(ValueError):
            interpolate(rows, 3)
        with self.assertRaises(ValueError):
            interpolate([rows[0], rows[0]], 0)

    def test_comparison_and_failure(self):
        compare("ok", 1.01, 1.0, 0.01, 0.001)
        with self.assertRaisesRegex(ValueError, "error=.*limit="):
            compare("outside", 1.1, 1.0, 0.01, 0.001)
        with self.assertRaises(ValueError):
            compare("nan", float("nan"), 1, 1, 1)

    def test_missing_initial_sample_checks_ramp_and_bound(self):
        rc = json.loads((FIXTURES / "rc" / "expected.json").read_text())
        sample = {"v_in_V": "0", "v_out_V": "0", "i_r1_A": "0"}
        # Real ngspice 47 first UIC sample, not a fabricated t=0 point.
        row = [1e-7, 0.01, 9.999000099990003e-7, -9.999000099990002e-6]
        check_initial_sample([row], sample, rc)
        with self.assertRaisesRegex(ValueError, "V\\(in\\)"):
            check_initial_sample([[1e-7, 1, 0, 0]], sample, rc)
        with self.assertRaisesRegex(ValueError, "outside"):
            check_initial_sample([[2e-5, 1, 0, 0]], sample, rc)
        check_initial_sample([[0, 0, 0, 0]], sample, rc)
        with self.assertRaisesRegex(ValueError, "V\\(in\\)"):
            check_initial_sample([[0, 1, 0, 0]], sample, rc)

    def test_ramp_analytic_continuity_and_csv(self):
        # Independent high-precision evaluation, never derived from simulator data.
        with localcontext() as context:
            context.prec = 40
            d = Decimal
            rise, tau, resistance = d("0.00001"), d("0.001"), d("1000")
            def during(t):
                vin = t / rise
                vout = (t - tau * (1 - (-t / tau).exp())) / rise
                return vin, vout, (vin - vout) / resistance
            at_rise = during(rise)[1]
            def after(t):
                vout = 1 - (1 - at_rise) * (-(t - rise) / tau).exp()
                return d(1), vout, (1 - vout) / resistance
            self.assertEqual(during(d(0)), (d(0), d(0), d(0)))
            self.assertLess(abs(at_rise - d("0.004983374916805357")), d("1e-18"))
            for left, right in zip(during(rise), after(rise)):
                self.assertLess(abs(left - right), d("1e-30"))
            epsilon = d("1e-20")
            for left, right in zip(during(rise - epsilon), after(rise + epsilon)):
                self.assertLess(abs(left - right), d("2e-15"))
            with (FIXTURES / "rc" / "expected.csv").open(newline="") as file:
                for sample in csv.DictReader(file):
                    t = d(sample["time_s"])
                    expected = during(t) if t <= rise else after(t)
                    for field, value in zip(("v_in_V", "v_out_V", "i_r1_A"), expected):
                        self.assertLess(abs(d(sample[field]) - value), d("1e-15"))


if __name__ == "__main__":
    unittest.main()
