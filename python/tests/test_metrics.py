"""Hand-computed cases; the Rust crate's tests use the same ones."""

import math
import unittest

import applyverbalautopsy as ava


def close(a, b):
    return math.isclose(a, b, rel_tol=0, abs_tol=1e-12)


class TestCsmf(unittest.TestCase):
    def test_tallies_fractions(self):
        self.assertEqual(ava.csmf(["a", "b", "a", "c"]), {"a": 0.5, "b": 0.25, "c": 0.25})
        self.assertEqual(ava.csmf([]), {})


class TestCsmfAccuracy(unittest.TestCase):
    def test_by_hand(self):
        # |0.4-0.5| + |0.4-0.3| + 0 = 0.2; min true 0.2; 1 - 0.2 / 1.6 = 0.875.
        truth = {"a": 0.5, "b": 0.3, "c": 0.2}
        self.assertTrue(close(ava.csmf_accuracy(truth, {"a": 0.4, "b": 0.4, "c": 0.2}), 0.875))

    def test_counts_are_normalised(self):
        acc = ava.csmf_accuracy({"a": 50, "b": 30, "c": 20}, {"a": 4, "b": 4, "c": 2})
        self.assertTrue(close(acc, 0.875))

    def test_bounds(self):
        truth = {"a": 0.9, "b": 0.1}
        self.assertTrue(close(ava.csmf_accuracy(truth, truth), 1.0))
        # Everything on the rarest true cause is the worst case.
        self.assertTrue(close(ava.csmf_accuracy(truth, {"b": 1.0}), 0.0))

    def test_cause_only_in_estimate(self):
        self.assertTrue(close(ava.csmf_accuracy({"a": 1.0}, {"a": 0.5, "b": 0.5}), 0.5))

    def test_depends_on_cause_list(self):
        truth, estimate = {"a": 0.5, "b": 0.5}, {"a": 0.6, "b": 0.4}
        self.assertTrue(close(ava.csmf_accuracy(truth, estimate), 0.8))
        self.assertTrue(close(ava.csmf_accuracy(truth, estimate, causes=["a", "b", "c"]), 0.9))

    def test_errors(self):
        ok = {"a": 0.5, "b": 0.5}
        for bad in ({"a": -0.1, "b": 1.1}, {"a": math.nan}, {"a": math.inf}):
            with self.assertRaises(ValueError):
                ava.csmf_accuracy(bad, ok)
        for bad in ({"a": "x"}, {"a": True}):
            with self.assertRaises(TypeError):
                ava.csmf_accuracy(bad, ok)
        with self.assertRaises(ValueError):
            ava.csmf_accuracy({"a": 0, "b": 0}, ok)
        with self.assertRaises(ValueError):
            ava.csmf_accuracy({"a": 1}, {"a": 1})
        with self.assertRaises(ValueError):
            ava.csmf_accuracy(ok, ok, causes=["a"])


class TestConcordance(unittest.TestCase):
    def test_by_hand(self):
        # J = 3. Shares: a 1/2, b 2/2, c 1/2. CCC: a 0.25, b 1, c 0.25; mean 0.5.
        c = ava.concordance(["a", "a", "b", "b", "c", "c"], ["a", "b", "b", "b", "c", "a"])
        self.assertEqual(c.causes, 3)
        self.assertTrue(close(c.by_cause["a"], 0.25))
        self.assertTrue(close(c.by_cause["b"], 1.0))
        self.assertTrue(close(c.by_cause["c"], 0.25))
        self.assertTrue(close(c.mean, 0.5))

    def test_bounds(self):
        self.assertTrue(close(ava.concordance(["a", "b"], ["b", "a"]).mean, -1.0))
        self.assertTrue(
            close(ava.concordance(["a", "a", "b", "b"], ["a", "b", "b", "a"]).mean, 0.0)
        )

    def test_cause_list(self):
        c = ava.concordance(["a", "a", "b", "b"], ["a", "c", "b", "b"])
        self.assertEqual(c.causes, 3)
        self.assertNotIn("c", c.by_cause)
        self.assertTrue(close(c.mean, (0.25 + 1.0) / 2))
        c = ava.concordance(["a", "a"], ["a", "b"], causes=["a", "b", "c", "d"])
        self.assertTrue(close(c.mean, 1 / 3))

    def test_errors(self):
        with self.assertRaises(ValueError):
            ava.concordance(["a"], ["a", "b"])
        with self.assertRaises(ValueError):
            ava.concordance([], [])
        with self.assertRaises(ValueError):
            ava.concordance(["a"], ["a"])
        with self.assertRaises(ValueError):
            ava.concordance(["a", "z"], ["a", "a"], causes=["a", "b"])

    def test_readme_example(self):
        truth = ["stroke", "stroke", "malaria", "malaria", "injury", "injury"]
        assigned = ["stroke", "malaria", "malaria", "malaria", "injury", "stroke"]
        self.assertTrue(close(ava.concordance(truth, assigned).mean, 0.5))
        self.assertTrue(close(ava.csmf_accuracy(ava.csmf(truth), ava.csmf(assigned)), 0.75))


if __name__ == "__main__":
    unittest.main()
