import unittest
import json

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
        sample = {"v_in_V": "1", "v_out_V": "0", "i_r1_A": ".001"}
        # Real ngspice 47 first UIC sample, not a fabricated t=0 point.
        row = [1e-7, 0.01, 9.999000099990003e-7, -9.999000099990002e-6]
        check_initial_sample([row], sample, rc)
        with self.assertRaisesRegex(ValueError, "V\\(in\\)"):
            check_initial_sample([[1e-7, 1, 0, 0]], sample, rc)
        with self.assertRaisesRegex(ValueError, "outside"):
            check_initial_sample([[2e-5, 1, 0, 0]], sample, rc)
        with self.assertRaisesRegex(ValueError, "V\\(in\\)"):
            check_initial_sample([[0, 0, 0, 0]], sample, rc)


if __name__ == "__main__":
    unittest.main()
