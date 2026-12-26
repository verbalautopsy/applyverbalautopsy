"""The golden record: scoring through Python gives what the Rust engine gives.

``rust/tests/golden/deaths.csv`` and ``score.json`` are the engine's own files: a test of the Rust
crate checks that the engine gives the record. Here the same deaths go through the Python
functions, with the same settings, and the result must be the same record. The R package's tests
do the same. Skipped outside the source repository (the files are not in the wheel).
"""

import csv
import json
import math
import pathlib
import unittest

from applyverbalautopsy import metrics

GOLDEN = pathlib.Path(__file__).resolve().parents[2] / "rust" / "tests" / "golden"


def same(test, path, got, expected):
    """The same shape, strings and whole numbers; every other number to 1e-9."""
    if isinstance(expected, dict):
        test.assertEqual(list(got), list(expected), path)
        for key in expected:
            same(test, f"{path}.{key}", got[key], expected[key])
    elif isinstance(expected, list):
        test.assertEqual(len(got), len(expected), path)
        for i, (g, e) in enumerate(zip(got, expected)):
            same(test, f"{path}[{i}]", g, e)
    elif isinstance(expected, float) or isinstance(got, float):
        test.assertTrue(math.isclose(got, expected, rel_tol=1e-9, abs_tol=1e-9), path)
    else:
        test.assertEqual(got, expected, path)


# Version 2's record adds a made-up expected mix (from no source), with a cause that has no test
# deaths and one below the floor: the same as the engine's own test.
PI0 = {"stroke": 0.30, "malaria": 0.45, "injury": 0.15, "tb": 0.00003, "cancer": 0.09997}
PI0_LABEL = "golden: made up, from no source"


def golden_deaths():
    with open(GOLDEN / "deaths.csv", newline="", encoding="utf-8") as f:
        header, *rows = list(csv.reader(f))
    causes = header[4:]
    return metrics.encode(
        causes,
        [r[0] for r in rows],
        calls=[[c or None for c in r[1:4]] for r in rows],
        probs=[[float(x) for x in r[4:]] for r in rows],
        no_cause=["Undetermined"],
    )


def golden_design():
    return metrics.Design(se_target=1e-9, batch=1000, max_draws=3000, legacy_draws=200)


@unittest.skipUnless(GOLDEN.is_dir(), "not in the source repository")
class TestGolden(unittest.TestCase):
    def test_scoring_through_python_gives_the_engines_record(self):
        result = metrics.score(
            golden_deaths(),
            rule="summed",
            seed=20261213,
            method="golden",
            design=golden_design(),
            split=3,
        )
        expected = json.loads((GOLDEN / "score.json").read_text(encoding="utf-8"))
        got = json.loads(result.to_json())
        # The package's version is checked against this package's own, not the record's: a
        # release changes it and nothing else, so the record need not be written again for one.
        self.assertEqual(got.pop("package_version"), metrics.__version__)
        expected.pop("package_version")
        same(self, "record", got, expected)
        self.assertEqual(result.checksum, expected["data_checksum"])

    def test_version_2_through_python_gives_the_engines_record(self):
        result = metrics.score_v2(
            golden_deaths(),
            rule="summed",
            seed=20261213,
            method="golden",
            design=golden_design(),
            pi0=PI0,
            pi0_label=PI0_LABEL,
            split=3,
            parts=[*metrics.DEFAULT_PARTS, "legacy"],
        )
        expected = json.loads((GOLDEN / "score2.json").read_text(encoding="utf-8"))
        got = json.loads(result.to_json())
        self.assertEqual(got.pop("package_version"), metrics.__version__)
        self.assertEqual(got["ava-metrics/1"].pop("package_version"), metrics.__version__)
        expected.pop("package_version")
        expected["ava-metrics/1"].pop("package_version")
        same(self, "record", got, expected)
        self.assertEqual(result.checksum, expected["data_checksum"])
        self.assertNotIn("values", got["pi0"])

        # What Python holds of the result is what the record says, the precision marks included:
        # the golden design's target is never met, so every simulated entry stopped at the cap.
        a = expected["axes"]
        for name in ("p", "r"):
            scale = result.axes[name]
            self.assertIs(scale.short_of_target, a[name]["short_of_target"])
            self.assertEqual(scale.draws, a[name]["draws"])
            self.assertTrue(math.isclose(scale.se, a[name]["se"], rel_tol=1e-9))
        self.assertTrue(result.axes["r"].short_of_target)
        self.assertEqual(
            [s.short_of_target for s in result.realistic_curve.scales],
            [s["short_of_target"] for s in expected["realistic_curve"]["scales"]],
        )
        self.assertEqual(
            [x["scale"].short_of_target for x in result.sensitivity],
            [x["scale"]["short_of_target"] for x in expected["sensitivity"]],
        )
        self.assertEqual(
            [s.short_of_target for s in result.version1.curve.scales],
            [s["short_of_target"] for s in expected["ava-metrics/1"]["curve"]["scales"]],
        )
        row = result.headline_row()
        self.assertIs(row["R_short_of_target"], a["r"]["short_of_target"])
        self.assertIs(row["P_short_of_target"], a["p"]["short_of_target"])
        self.assertEqual((row["R_draws"], row["P_draws"]), (a["r"]["draws"], a["p"]["draws"]))
        self.assertEqual(result.flags, expected["flags"])


if __name__ == "__main__":
    unittest.main()
