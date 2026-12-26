"""Version 2 of the metric set through Python: the axes, the parts, pi0 and the graphic.

The values themselves are the engine's (its own tests check them, and the golden record checks
that Python gives the same record). These tests check what crosses between Python and Rust:
arguments, defaults, results and errors.
"""

import json
import math
import unittest

from applyverbalautopsy import metrics

CAUSES = ["a", "b", "c"]
TRUTH = [0, 1, 2, 0, 1, 2, 0, 1]
CALLS = [[0, 1, 2], [1, 0, 2], [2, 1, 0], [1, 0, 2], [1, 2, 0], [0, 2, 1], [0, 1, 2], [-1, -1, -1]]
PROBS = [
    [0.7, 0.2, 0.1],
    [0.2, 0.7, 0.1],
    [0.1, 0.2, 0.7],
    [0.4, 0.5, 0.1],
    [0.1, 0.6, 0.3],
    [0.5, 0.1, 0.4],
    [0.8, 0.1, 0.1],
    [0.3, 0.3, 0.3],
]
PI0 = {"a": 0.5, "b": 0.3, "c": 0.2}
UNIFORM = {"a": 1.0, "b": 1.0, "c": 1.0}


def deaths():
    return metrics.Deaths(CAUSES, TRUTH, CALLS, PROBS)


def design():
    return metrics.Design(se_target=1e-9, batch=500, max_draws=1000, legacy_draws=100)


def scored(**kw):
    args = {"rule": "summed", "seed": 7, "method": "m", "design": design(), "pi0": PI0}
    args["pi0_label"] = "test"
    args.update(kw)
    return metrics.score_v2(deaths(), **args)


class TestHandValues(unittest.TestCase):
    def test_summary_gain(self):
        self.assertAlmostEqual(metrics.summary_gain(0.5, 0.5, 0.5), 0.5)
        self.assertAlmostEqual(metrics.summary_gain(0.8, 0.4, 0.2), 0.4)
        self.assertEqual(metrics.summary_gain(-0.1, 0.5, 0.5), 0.0)
        self.assertTrue(math.isnan(metrics.summary_gain(math.nan, 0.5, 0.5)))

    def test_bands_profile_grade(self):
        self.assertEqual(metrics.band(0.30, None, 0.05, 0.25), "good")
        self.assertEqual(metrics.band(0.30, -0.01, 0.05, 0.25), "none")
        self.assertEqual(metrics.band(0.04, None, 0.05, 0.25), "none")
        self.assertEqual(metrics.band(0.10, 0.02, 0.05, 0.25), "some")
        # Rounded to three decimals first: 0.0496 is shown as 0.050, so it is not "none".
        self.assertEqual(metrics.band(0.0496, None, 0.05, 0.25), "some")
        self.assertEqual(metrics.round3(0.1234), 0.123)
        self.assertEqual(metrics.profile(["good", "some", "none"]), "G-S-N")
        self.assertEqual(metrics.grade(["good", "good", "good"]), 5)
        self.assertEqual(metrics.grade(["good", "good", "some"]), 4)
        self.assertEqual(metrics.grade(["some", "some", "good"]), 3)
        self.assertEqual(metrics.grade(["none", "good", "good"]), 2)
        self.assertEqual(metrics.grade(["none", "none", "good"]), 1)
        with self.assertRaises(ValueError):
            metrics.grade(["good", "great", "good"])
        with self.assertRaises(ValueError):
            metrics.profile(["good", "good"])

    def test_thresholds(self):
        t = metrics.Thresholds()
        self.assertEqual(tuple(t.lower), metrics.LOWER)
        self.assertEqual(tuple(t.upper), metrics.UPPER)
        self.assertTrue(t.is_default)
        self.assertEqual(t, metrics.Thresholds(metrics.LOWER, metrics.UPPER))
        with self.assertRaises(ValueError):
            metrics.Thresholds(lower=(0.1, 0.1, 0.1), upper=(0.05, 0.3, 0.3))

    def test_summaries_and_ranking(self):
        def one(axes):
            return metrics.summarise([axes], 0.25)

        a, b = one((0.5, 0.5, 0.5)), one((0.6, 0.6, 0.6))
        c, d = one((0.0, 0.3, 0.3)), one((-0.1, 0.1, 0.1))
        self.assertEqual(a.units, 1)
        self.assertAlmostEqual(a.s, 0.5)
        self.assertIsNone(a.s_interval)
        self.assertEqual(a.bands, ["good", "good", "good"])
        self.assertEqual((c.s, c.grade, d.grade), (0.0, 2, 2))
        self.assertTrue(metrics.beats_at_zero(c, d))
        self.assertFalse(metrics.beats_at_zero(d, c))
        self.assertEqual(metrics.display_order([a, b, c, d]), [1, 0, 2, 3])
        self.assertEqual(metrics.display_order([d, c, b, a]), [2, 3, 1, 0])

    def test_over_splits(self):
        splits = [(0.5, 0.4, 0.3), (0.6, 0.5, 0.2), (0.55, 0.45, 0.25)]
        s = metrics.summarise(splits, 0.25)
        self.assertEqual(s.units, 3)
        self.assertAlmostEqual(s.values[0], 0.55)
        self.assertAlmostEqual(s.s, metrics.summary_gain(0.55, 0.45, 0.25))
        self.assertIsNotNone(s.s_interval)
        self.assertIn("interval", s.i)
        other = [(x - 0.1 * k, y, z) for k, (x, y, z) in enumerate(splits, 1)]
        paired = metrics.paired_axes(splits, other, 0.25)
        self.assertAlmostEqual(paired["i"]["mean"], 0.2)
        self.assertAlmostEqual(paired["p"]["mean"], 0.0)

    def test_transport(self):
        out = metrics.transport({"x": (0.5, 0.5, 0.5), "y": (0.2, 0.6, 0.6)})
        self.assertEqual([s["site"] for s in out["sites"]], ["x", "y"])
        self.assertEqual(out["worst"]["s"], "y")
        self.assertEqual(out["worst"]["i"], "y")
        self.assertEqual(out["worst"]["p"], "x")
        pairs = metrics.transport([("x", (0.5, 0.5, 0.5)), ("y", (0.2, 0.6, 0.6))])
        self.assertEqual(pairs, out)

    def test_dominance_on_two_or_three_axes(self):
        a3 = [(0.5, 0.5, 0.5), (0.6, 0.6, 0.6), (0.4, 0.2, 0.4)]
        b3 = [(0.4, 0.4, 0.4), (0.5, 0.5, 0.5), (0.3, 0.3, 0.3)]
        three = metrics.dominance(a3, b3, draws=2000)
        self.assertAlmostEqual(three["a_dominates"], 2 / 3)
        self.assertAlmostEqual(three["neither"], 1 / 3)
        two = metrics.dominance([x[:2] for x in a3], [x[:2] for x in b3], draws=2000)
        self.assertAlmostEqual(two["a_dominates"], 2 / 3)
        with self.assertRaises(TypeError):
            metrics.dominance(a3, [x[:2] for x in b3])

    def test_best_answer_without_the_cod_data(self):
        centre = [0.25, 0.25, 0.25, 0.25]
        best = metrics.best_constant_exact(centre, 100.0, math.inf)
        for x in best["answer"]:
            self.assertAlmostEqual(x, 0.25)
        self.assertAlmostEqual(
            best["error"], metrics.expected_error(best["answer"], centre, 100.0, math.inf)
        )
        with self.assertRaises(ValueError):
            metrics.best_constant_exact(centre, -1.0, 10)

    def test_r_observed(self):
        units = [{"method": 0.1, "centre": 0.3, "best": 0.2}, (0.2, 0.3, 0.2)]
        self.assertAlmostEqual(metrics.r_observed(units), 1 - 0.3 / 0.4)
        with self.assertRaises(ValueError):
            metrics.r_observed([])


class TestScoring(unittest.TestCase):
    def test_default_parts_and_record(self):
        r = scored()
        self.assertEqual(tuple(r.parts), metrics.DEFAULT_PARTS)
        record = json.loads(r.to_json())
        self.assertEqual(record["metric_set"], metrics.METRIC_SET_2)
        self.assertEqual(record["ava-metrics/1"]["metric_set"], metrics.METRIC_SET)
        self.assertEqual(record["pi0"]["label"], "test")
        self.assertNotIn("shares", record["pi0"])
        self.assertEqual(r.kappa, metrics.KAPPA)
        self.assertEqual(r.spreads, list(metrics.SENSITIVITY))
        a = r.axes
        self.assertIsInstance(a["p"], metrics.Scale)
        self.assertAlmostEqual(a["s"], metrics.summary_gain(*r.axes_values))
        self.assertEqual(a["profile"], metrics.profile(a["bands"]))
        self.assertEqual(len(r.sensitivity), 2)
        self.assertIsInstance(r.sensitivity[0]["scale"], metrics.Scale)
        self.assertEqual(set(r.own_mix), {"method", "centre", "best"})
        row = r.headline_row()
        self.assertAlmostEqual(row["S"], a["s"])
        self.assertEqual(row["metric_set"], metrics.METRIC_SET_2)
        self.assertFalse(any("not ava-metrics/2" in f or "provisional" in f for f in r.flags))
        self.assertIn("ResultV2(", repr(r))
        self.assertEqual(json.loads(r.to_json(indent=2)), record)

    def test_version_1_inside_is_version_1(self):
        r = scored()
        v1 = metrics.score(deaths(), "summed", 7, method="m", design=design(), legacy=False)
        self.assertEqual(r.version1.to_json(), v1.to_json())

    def test_parts_do_not_interact(self):
        full = scored()
        alone = scored(parts=["axes"])
        self.assertEqual(alone.parts, ["axes"])
        self.assertIsNone(alone.version1)
        self.assertIsNone(alone.realistic_curve)
        self.assertEqual(alone.axes_values, full.axes_values)
        curve = scored(parts=["realistic_curve"]).realistic_curve
        self.assertEqual(curve.to_dict(), full.realistic_curve.to_dict())
        v1 = scored(parts=["version1"], pi0=None)
        self.assertIsNone(v1.centre)
        self.assertIsNone(v1.kappa)

    def test_standalone_functions_agree(self):
        d = deaths()
        r = scored()
        centre = metrics.Centre(d, PI0, "test")
        self.assertEqual(centre.checksum, r.centre.checksum)
        self.assertAlmostEqual(sum(centre.shares), 1.0)
        curve = metrics.realistic_gain(d, "summed", 7, centre, design=design())
        self.assertEqual(curve.to_dict(), r.realistic_curve.to_dict())
        spreads = metrics.sensitivity(d, "summed", 7, centre, design=design())
        self.assertEqual(
            [(s["kappa"], s["scale"].gain) for s in spreads],
            [(s["kappa"], s["scale"].gain) for s in r.sensitivity],
        )
        self.assertEqual(metrics.own_mix(d, "summed", centre), r.own_mix)
        i = metrics.individual(d)
        self.assertEqual(len(i["sca"]), 2)  # three causes with test deaths: SCA_1 and SCA_2
        self.assertAlmostEqual(i["value"], (metrics.sca(d, 1) + metrics.sca(d, 2)) / 2)
        self.assertAlmostEqual(r.axes["i"]["value"], i["value"])

    def test_pi0_as_mapping_or_pairs(self):
        d = deaths()
        by_map = metrics.Centre(d, PI0)
        by_pairs = metrics.Centre(d, list(PI0.items()))
        self.assertEqual(by_map.checksum, by_pairs.checksum)
        self.assertEqual(by_map.shares, by_pairs.shares)
        with self.assertRaises(ValueError):
            metrics.Centre(d, {"a": 0.5, "b": 0.5})  # c is missing
        with self.assertRaises(ValueError):
            metrics.Centre(d, {**PI0, "z": 0.1})
        with self.assertRaises(ValueError):
            metrics.Centre(d, {"a": -0.1, "b": 0.6, "c": 0.5})

    def test_refusals(self):
        with self.assertRaises(ValueError):
            scored(pi0=None)  # the axes need pi0
        with self.assertRaises(ValueError):
            scored(parts=["legacy"])  # inside version 1's record
        with self.assertRaises(ValueError):
            scored(parts=["everything"])
        with self.assertRaises(ValueError):
            scored(parts=[])
        with self.assertRaises(ValueError):
            scored(kappa=0.0)

    def test_settings_that_are_not_version_2s_are_flagged(self):
        r = scored(kappa=50.0)
        self.assertFalse(json.loads(r.to_json())["pi0"]["is_standard"])
        self.assertTrue(any("not ava-metrics/2 scores" in f for f in r.flags))
        t = metrics.Thresholds(lower=(0.1, 0.1, 0.1), upper=(0.5, 0.3, 0.3))
        r = scored(thresholds=t)
        self.assertEqual(r.thresholds, t)
        self.assertNotIn(
            "the thresholds are placeholders until AVA's first full benchmark", r.flags
        )

    def test_threads_do_not_change_results(self):
        self.assertEqual(scored(threads=1).to_json(), scored(threads=3).to_json())

    def test_joint_method(self):
        rows = metrics.outputs(deaths(), "counted")

        def csmf_of(positions):
            n = len(positions)
            return [sum(rows[i][c] for i in positions) / n for c in range(len(CAUSES) + 1)]

        r = scored(rule="joint", csmf_of=csmf_of, parts=["axes", "own_mix"])
        self.assertEqual(r.rule, "joint")
        self.assertTrue(math.isfinite(r.axes["s"]))

        def broken(positions):
            raise RuntimeError("the method failed")

        with self.assertRaisesRegex(RuntimeError, "the method failed"):
            scored(rule="joint", csmf_of=broken, parts=["axes"])


class TestPrecision(unittest.TestCase):
    """The precision target, the cap and the mark, as they cross into Python."""

    def test_short_of_target_wherever_r_is_reported(self):
        # This design's target (1e-9) is never met: every simulated score stops at the cap.
        results = [scored(split=k) for k in range(2)]
        r = results[0]
        for name in ("r", "p"):
            scale = r.axes[name]
            self.assertIs(scale.short_of_target, True)
            self.assertEqual(scale.draws, 1000)
            self.assertGreater(scale.se, r.design.se_target)
        self.assertIs(r.realistic_curve.at(1).short_of_target, False)
        self.assertIs(r.realistic_curve.at(math.inf).short_of_target, True)
        self.assertTrue(all(x["scale"].short_of_target for x in r.sensitivity))
        self.assertIs(r.axes["r"].to_dict()["short_of_target"], True)
        flag = next(f for f in r.flags if "stopped at the cap" in f)
        self.assertTrue(flag.startswith("R, P, JG_R(10)"), flag)
        self.assertIn("raise max_draws", flag)
        row = r.headline_row()
        self.assertIs(row["R_short_of_target"], True)
        self.assertEqual(row["R_draws"], 1000)
        header, line = metrics.rows_to_csv_v2([r]).splitlines()[:2]
        column = header.split(",").index("R_short_of_target")
        self.assertEqual(line.split(",")[column], "TRUE")
        # Over splits: how many fell short, the largest standard error, the most draws.
        s = metrics.summarise_results(results, 0.25)
        mc = s.r["monte_carlo"]
        self.assertEqual((mc["short_of_target"], mc["draws_max"]), (2, 1000))
        self.assertEqual(mc["se_max"], max(x.axes["r"].se for x in results))
        self.assertEqual(s.i["monte_carlo"], {"short_of_target": 0, "se_max": 0.0, "draws_max": 0})
        self.assertTrue(any(f.startswith("R stopped at the cap") and "2 of 2" in f for f in s.flags))

    def test_r_that_reaches_its_target_is_not_marked(self):
        r = scored(design=metrics.Design(se_target=0.05, batch=500, max_draws=40_000))
        self.assertIs(r.axes["r"].short_of_target, False)
        self.assertLessEqual(r.axes["r"].se, 0.05)
        self.assertFalse(any("stopped at the cap" in f for f in r.flags))
        self.assertIs(r.headline_row()["R_short_of_target"], False)

    def test_raising_the_joint_cap(self):
        rows = metrics.outputs(deaths(), "counted")

        def csmf_of(positions):
            n = len(positions)
            return [sum(rows[i][c] for i in positions) / n for c in range(len(CAUSES) + 1)]

        def r_with(cap):
            d = metrics.Design(se_target=0.02, joint_batch=50, joint_max_draws=cap)
            self.assertFalse(d.is_standard)  # se_target 0.02 is looser than version 1's
            return scored(rule="joint", csmf_of=csmf_of, design=d, parts=["axes"])

        # The cap is a setting, same name in every language, with version 1's default; raising it
        # keeps a design standard.
        self.assertEqual(metrics.Design().joint_max_draws, 1000)
        self.assertTrue(metrics.Design(joint_max_draws=100_000).is_standard)
        short, precise = r_with(100), r_with(100_000)
        self.assertIs(short.axes["r"].short_of_target, True)
        self.assertEqual(short.axes["r"].draws, 100)
        self.assertTrue(any("raise joint_max_draws" in f for f in short.flags))
        self.assertIs(precise.axes["r"].short_of_target, False)
        self.assertLessEqual(precise.axes["r"].se, 0.02)
        self.assertGreater(precise.axes["r"].draws, 100)
        self.assertEqual(short.axes["r"].errors, precise.axes["r"].errors[:100])


class TestOverSplitsAndGraphic(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.results = [scored(split=k) for k in range(3)]

    def test_summarise_results(self):
        s = metrics.summarise_results(self.results, 0.25)
        t = metrics.summarise([r.axes_values for r in self.results], 0.25)
        # From results, each axis also says how precise its splits' values are, and the summary is
        # flagged where they stopped at the cap short of the target (this design's never met);
        # values alone carry no standard errors. Everything else is the same.
        got, bare = s.to_dict(), t.to_dict()
        for axis in ("i", "p", "r"):
            self.assertNotIn("monte_carlo", bare[axis])
            got[axis].pop("monte_carlo")
        precision = [f for f in got["flags"] if "stopped at the cap" in f]
        self.assertEqual([f[:2] for f in precision], ["R ", "P "])
        got["flags"] = [f for f in got["flags"] if f not in precision]
        self.assertEqual(got, bare)
        self.assertEqual(s.thresholds, metrics.Thresholds())
        csv = metrics.rows_to_csv_v2(self.results)
        self.assertEqual(len(csv.strip().splitlines()), 4)
        self.assertTrue(csv.startswith("method,rule,split,seed,I,P,R,S,"))

    def test_curves_over_splits(self):
        points = metrics.summarise_curves([r.realistic_curve for r in self.results], 0.25)
        self.assertEqual([p["m"] for p in points], list(metrics.SCALES))
        self.assertEqual(len(points[0]["interval"]), 2)

    def test_graphic(self):
        fig = metrics.method_figure("method A", self.results, 0.25)
        self.assertEqual(fig.name, "method A")
        self.assertEqual(len(fig.checksums), 3)
        self.assertEqual(fig.pi0_labels, ["test"] * 3)
        self.assertEqual(len(fig.any_mix), len(metrics.SCALES))
        svg = metrics.graphic([fig], title="One method")
        self.assertTrue(svg.lstrip().startswith("<svg"))
        self.assertIn("method A", svg)
        self.assertIn("One method", svg)
        self.assertEqual(svg, metrics.graphic([fig], title="One method"))
        self.assertEqual(metrics.figure_checksum([fig]), metrics.figure_checksum([fig]))
        four = [metrics.method_figure(f"m{k}", self.results, 0.25) for k in range(4)]
        self.assertIn("m3", metrics.graphic(four))  # small multiples beyond MAX_OVERLAY
        with self.assertRaises(ValueError):
            metrics.graphic(four, layout="together")
        with self.assertRaises(ValueError):
            metrics.graphic([fig], layout="sideways")
        with self.assertRaises(ValueError):
            metrics.graphic([])


class TestGivenReference(unittest.TestCase):
    """R against a fixed CSMF, in place of the best answer that uses no information about the
    deaths."""

    def test_reference_made_ready(self):
        r = metrics.Reference(deaths(), [("c", 2.0), ("a", 1.0), ("b", 1.0)], "made up")
        self.assertEqual(r.label, "made up")
        self.assertEqual(r.causes, CAUSES)
        self.assertEqual(r.shares, [0.25, 0.25, 0.5])
        self.assertEqual(r.dropped, 0.0)
        self.assertEqual(len(r.checksum), 64)
        self.assertEqual(r.to_dict()["label"], "made up")
        self.assertIn("made up", repr(r))
        with self.assertRaises(ValueError):
            metrics.Reference(deaths(), {"a": 1.0, "b": 1.0})
        with self.assertRaises(TypeError):
            metrics.Reference(deaths(), {"a": 1.0, "b": 1.0, "c": "x"})

    def test_score_v2_against_a_reference(self):
        standard = scored()
        given = scored(reference=UNIFORM, reference_label="uniform")
        self.assertIsNone(standard.reference)
        self.assertEqual(given.reference.label, "uniform")
        self.assertEqual(given.axes["i"], standard.axes["i"])
        self.assertEqual(given.axes["p"].gain, standard.axes["p"].gain)
        centre = given.centre.shares
        exact = metrics.expected_error([1 / 3] * 3, centre, metrics.KAPPA, math.inf)
        self.assertAlmostEqual(given.axes["r"].reference, exact, places=14)
        self.assertEqual(given.own_mix["reference"] is None, False)
        self.assertNotIn("reference", standard.own_mix)
        record = json.loads(given.to_json())
        self.assertEqual(record["reference"]["label"], "uniform")
        self.assertFalse(record["pi0"]["is_standard"])
        self.assertNotIn("reference", json.loads(standard.to_json()))
        self.assertTrue(any("uniform" in f and "not ava-metrics/2" in f for f in given.flags))
        row = given.headline_row()
        self.assertEqual(row["reference_label"], "uniform")
        self.assertIn("own_mix_reference", row)
        self.assertNotIn("reference_label", standard.headline_row())

    def test_standalone_functions_take_the_reference(self):
        d = deaths()
        c = metrics.Centre(d, PI0, "test")
        r = metrics.Reference(d, UNIFORM, "uniform")
        kw = {"design": design(), "split": 0}
        curve = metrics.realistic_gain(d, "summed", 7, c, reference=r, **kw)
        whole = scored(reference=UNIFORM, reference_label="uniform").axes["r"]
        self.assertEqual(curve.at(math.inf).gain, whole.gain)
        one = curve.scales[0]
        self.assertAlmostEqual(one.reference, 1 - sum(x / 3 for x in c.shares), places=15)
        spreads = metrics.sensitivity(d, "summed", 7, c, kappas=[30.0], reference=r, **kw)
        self.assertEqual(spreads[0]["kappa"], 30.0)
        own = metrics.own_mix(d, "summed", c, reference=r)
        self.assertIsNotNone(own["reference"])
        self.assertIsNone(metrics.own_mix(d, "summed", c).get("reference"))
        value = metrics.r_observed([own, own])
        self.assertAlmostEqual(value, 1 - own["method"] / own["reference"], places=14)
        as_tuple = (own["method"], own["centre"], own["best"], own["reference"])
        self.assertEqual(metrics.r_observed([as_tuple]), value)
        plain = metrics.own_mix(d, "summed", c)
        with self.assertRaises(ValueError):
            metrics.r_observed([own, plain])

    def test_graphic_names_the_reference(self):
        results = [scored(split=k, reference=UNIFORM, reference_label="uniform") for k in range(3)]
        fig = metrics.method_figure("A", results, 0.25)
        self.assertEqual(fig.reference_labels, ["uniform"] * 3)
        self.assertIn("R against the reference uniform", metrics.graphic([fig]))
        mixed = [*results[:2], scored(split=2)]
        with self.assertRaises(ValueError):
            metrics.method_figure("A", mixed, 0.25)


if __name__ == "__main__":
    unittest.main()
