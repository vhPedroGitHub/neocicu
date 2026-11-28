import unittest

from verify_ngspice import compare, interpolate, parse_data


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


if __name__ == "__main__":
    unittest.main()
