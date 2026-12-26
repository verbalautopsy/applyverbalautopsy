"""The standard measures by cause-list position (``applyverbalautopsy.standard``): hand-computed
cases, plain sequences and numpy arrays, every refusal, and the engine's golden cases."""

import json
import math
import pathlib
import unittest

import applyverbalautopsy as ava
from applyverbalautopsy import metrics, standard

try:
    import numpy as np
except ImportError:  # numpy is optional
    np = None

GOLDEN = pathlib.Path(__file__).resolve().parents[2] / "rust" / "tests" / "golden"

# Three causes, one top cause per death (counted from 0).
TRUTH = [0, 0, 1, 1, 2]
TOP = [0, 1, 1, 1, 0]


def message(test, call, *args, error=ValueError):
    """The message of the error a call raises."""
    with test.assertRaises(error) as caught:
        call(*args)
    return str(caught.exception)


class TestCsmfAccuracy(unittest.TestCase):
    def test_by_hand(self):
        # |0.4-0.5| + |0.4-0.3| + 0 = 0.2; min true 0.2; 1 - 0.2 / 1.6 = 0.875.
        self.assertAlmostEqual(standard.csmf_accuracy([0.5, 0.3, 0.2], [0.4, 0.4, 0.2]), 0.875)
        # A listed cause with no true deaths makes the denominator 2.
        self.assertAlmostEqual(standard.csmf_accuracy((0.5, 0.5, 0.0), (0.25, 0.25, 0.5)), 0.5)
        self.assertEqual(standard.csmf_accuracy([0.9, 0.1], [0.9, 0.1]), 1.0)
        # The measure by name gives the same value on the same CSMFs.
        by_name = ava.csmf_accuracy({"a": 0.5, "b": 0.3, "c": 0.2}, {"a": 0.4, "b": 0.4, "c": 0.2})
        self.assertAlmostEqual(by_name, 0.875)

    def test_refusals(self):
        call = standard.csmf_accuracy
        self.assertEqual(
            message(self, call, [0.5, 0.5], [0.7, 0.7]), "the estimate CSMF sums to 1.4, not 1"
        )
        self.assertRegex(
            message(self, call, [0.4, 0.4], [0.5, 0.5]),
            r"^the truth CSMF has an indeterminate fraction of 0\.1999",
        )
        self.assertEqual(
            message(self, call, [1.0], [1.0]),
            "the cause list has 1 cause(s); the measure needs at least two",
        )
        self.assertEqual(
            message(self, call, [0.5, 0.5], [0.2, 0.3, 0.5]),
            "the true CSMF has 2 causes but the estimate has 3; both must use the same cause list",
        )
        self.assertEqual(
            message(self, call, [0.5, 0.5], [1.5, -0.5]),
            "cause 1: -0.5 is not a non-negative, finite fraction or count",
        )
        self.assertEqual(
            message(self, call, [0.5, math.nan], [0.5, 0.5]),
            "cause 1: NaN is not a non-negative, finite fraction or count",
        )
        message(self, call, "ab", [0.5, 0.5], error=TypeError)

    def test_sum_tolerance(self):
        self.assertEqual(standard.SUM_TOLERANCE, 1e-9)
        tol = standard.SUM_TOLERANCE
        # Within the tolerance: accepted as it stands (an error of tol / 2, over 1).
        got = standard.csmf_accuracy([0.5, 0.5 + tol / 2], [0.5, 0.5])
        self.assertTrue(math.isclose(got, 1 - tol / 2, rel_tol=1e-12))
        self.assertRegex(
            message(self, standard.csmf_accuracy, [0.5, 0.5 + 2 * tol], [0.5, 0.5]),
            r"^the truth CSMF sums to",
        )


class TestConcordance(unittest.TestCase):
    def test_by_hand(self):
        # Cause 0: 1 of 2 right, (1/2 - 1/3) / (2/3) = 0.25; cause 1: 2 of 2, 1; cause 2: 0 of 1,
        # -0.5. Mean 0.25. Pooled: 3 of 5, (3/5 - 1/3) / (2/3) = 0.4.
        c = standard.concordance(3, TRUTH, TOP, k=1)
        self.assertIsInstance(c, standard.Concordance)
        self.assertEqual((c.k, c.n_causes), (1, 3))
        for got, expected in zip(c.per_cause, [0.25, 1.0, -0.5], strict=True):
            self.assertAlmostEqual(got, expected)
        self.assertAlmostEqual(c.mean, 0.25)
        self.assertAlmostEqual(c.pooled, 0.4)
        self.assertIn("n_causes=3", repr(c))
        # The same rankings as lists and as tuples.
        self.assertEqual(standard.concordance(3, TRUTH, [[x] for x in TOP], 1), c)
        self.assertEqual(standard.concordance(3, tuple(TRUTH), tuple((x,) for x in TOP), 1), c)
        # The measure by name gives the same values on the same deaths.
        by_name = ava.concordance(list("aabbc"), list("abbba"))
        self.assertEqual([by_name.by_cause[x] for x in "abc"], c.per_cause)
        self.assertEqual((by_name.mean, by_name.pooled), (c.mean, c.pooled))

    def test_top_k_and_deaths_left_without_a_cause(self):
        # Top 2 of 4: death 0 (cause 0) hits, death 1 (cause 1) misses; causes 2 and 3 have no
        # true deaths, so their CCC is None, and left out of the mean.
        top2 = standard.concordance(4, [0, 1], [[1, 0], [2, 3]], k=2)
        self.assertEqual(top2.per_cause, [1.0, -1.0, None, None])
        self.assertEqual((top2.mean, top2.pooled), (0.0, 0.0))
        # A death left without a cause is never concordant, whichever way it is written.
        none = standard.concordance(3, [0, 0], [[0], []], 1)
        self.assertAlmostEqual(none.per_cause[0], 0.25)
        no_cause = metrics.NO_CAUSE
        self.assertEqual(standard.concordance(3, [0, 0], [0, no_cause], 1), none)
        self.assertEqual(standard.concordance(3, [0, 0], [[0, 1], [no_cause, no_cause]], 1), none)
        # Rankings of any length.
        c = standard.concordance(6, [0, 0, 0], [[5, 4, 3, 0], [1, 2, -1, -1], []], k=4)
        self.assertAlmostEqual(c.mean, (1 / 3 - 4 / 6) / (1 - 4 / 6))

    @unittest.skipIf(np is None, "numpy is not installed")
    def test_numpy_arrays(self):
        self.assertEqual(
            standard.csmf_accuracy(np.array([0.5, 0.3, 0.2]), np.array([0.4, 0.4, 0.2])),
            standard.csmf_accuracy([0.5, 0.3, 0.2], [0.4, 0.4, 0.2]),
        )
        c = standard.concordance(3, TRUTH, TOP, 1)
        self.assertEqual(standard.concordance(3, np.array(TRUTH), np.array(TOP), 1), c)
        # A 2-D array, one row per death, with -1 filling the end of a ranking.
        rows = np.array([[0, 1], [1, 0], [1, 2], [1, 0], [0, -1]])
        self.assertEqual(standard.concordance(3, np.array(TRUTH), rows, 1), c)
        self.assertEqual(standard.concordance(3, TRUTH, list(rows), 1), c)

    def test_refusals(self):
        call = standard.concordance
        # The engine's messages, counting deaths and causes from 0 as Python does.
        self.assertEqual(
            message(self, call, 3, [0, 5], [[0], [1]], 1),
            "death 1 (counting from 0): cause index 5 is outside the cause list of 3",
        )
        self.assertEqual(
            message(self, call, 3, [0], [[0, 7]], 1),
            "death 0 (counting from 0): cause index 7 is outside the cause list of 3",
        )
        self.assertEqual(
            message(self, call, 3, [0, 1], [[0], [1, 2, 1]], 1),
            "the ranking of death 1 (counting from 0) names cause 1 more than once",
        )
        self.assertEqual(
            message(self, call, 1, [0], [[0]], 1),
            "the cause list has 1 cause(s); the measure needs at least two",
        )
        self.assertEqual(
            message(self, call, 3, [0], [[0]], 0),
            "top k needs 1 <= k < J; got k = 0 with J = 3 causes",
        )
        self.assertEqual(
            message(self, call, 3, [0], [[0]], 3),
            "top k needs 1 <= k < J; got k = 3 with J = 3 causes",
        )
        self.assertEqual(message(self, call, 3, [], [], 1), "no deaths were given")
        self.assertEqual(
            message(self, call, 3, [0, 1], [[0]], 1),
            "2 true causes but 1 assigned causes; there must be one of each per death",
        )
        # Indices are whole numbers from 0; -1 only fills the end of a ranking.
        self.assertEqual(
            message(self, call, 3, [0, -1], [[0], [1]], 1),
            "the true cause of death 1 (counting from 0): -1 is not a cause index (they count "
            "from 0)",
        )
        self.assertEqual(
            message(self, call, 3, [0], [[-2]], 1),
            "death 0 (counting from 0): -2 is not a cause index (they count from 0; -1 is no "
            "cause)",
        )
        self.assertRegex(
            message(self, call, 3, [0], [[-1, 0]], 1),
            r"^the ranking of death 0 \(counting from 0\) has a cause after -1",
        )
        message(self, call, 3, [0], [["a"]], 1, error=TypeError)
        message(self, call, 3, [0], ["a"], 1, error=TypeError)
        message(self, call, 3, [0.5], [[0]], 1, error=TypeError)


@unittest.skipUnless(GOLDEN.is_dir(), "not in the source repository")
class TestGolden(unittest.TestCase):
    """The engine's own cases (``rust/tests/golden/standard.json``): the same values, and the
    same refusals with the same messages."""

    def test_the_engines_cases(self):
        cases = json.loads((GOLDEN / "standard.json").read_text(encoding="utf-8"))
        self.assertEqual(standard.SUM_TOLERANCE, cases["sum_tolerance"])
        for case in cases["csmf_accuracy"]:
            with self.subTest(case["name"]):
                args = (case["truth"], case["estimate"])
                if "error" in case:
                    got = message(self, standard.csmf_accuracy, *args)
                    self.assertEqual(got, case["error"]["message"])
                else:
                    self.assertEqual(standard.csmf_accuracy(*args), case["value"])
        for case in cases["concordance"]:
            with self.subTest(case["name"]):
                args = (case["n_causes"], case["truth"], case["ranked"], case["k"])
                if "error" in case:
                    got = message(self, standard.concordance, *args)
                    self.assertEqual(got, case["error"]["message"])
                else:
                    c = standard.concordance(*args)
                    got = {
                        "k": c.k,
                        "n_causes": c.n_causes,
                        "per_cause": c.per_cause,
                        "mean": c.mean,
                        "pooled": c.pooled,
                    }
                    self.assertEqual(got, case["value"])


if __name__ == "__main__":
    unittest.main()
