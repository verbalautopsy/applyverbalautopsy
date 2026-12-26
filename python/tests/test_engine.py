"""The Python face of the Rust engine: versions, records, errors and determinism (no numpy)."""

import ast
import json
import math
import pathlib
import re
import unittest

import applyverbalautopsy as ava
from applyverbalautopsy import metrics

HERE = pathlib.Path(__file__).resolve().parent.parent  # python/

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


def deaths():
    return metrics.Deaths(CAUSES, TRUTH, CALLS, PROBS)


class TestStub(unittest.TestCase):
    def test_stub_matches_engine(self):
        from applyverbalautopsy import _engine

        stub = ast.parse((HERE / "src/applyverbalautopsy/_engine.pyi").read_text(encoding="utf-8"))
        named = set()
        for node in stub.body:
            if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
                named.add(node.name)
            elif isinstance(node, ast.AnnAssign) and not node.target.id.startswith("_"):
                named.add(node.target.id)
        named.add("__version__")
        exported = {n for n in dir(_engine) if not n.startswith("__")} | {"__version__"}
        self.assertEqual(exported, named)


class TestReadme(unittest.TestCase):
    def test_examples_run_and_give_the_stated_values(self):
        text = (HERE / "README.md").read_text(encoding="utf-8")
        blocks = re.findall(r"```python\n(.*?)```", text, re.DOTALL)
        self.assertEqual(len(blocks), 3)
        scope: dict = {}
        # The code run is this package's own README: scoring one split, as the comments state.
        exec(blocks[0], scope)  # noqa: S102
        i, p, r = scope["result"].axes_values
        self.assertAlmostEqual(i, 0.25, places=12)
        self.assertAlmostEqual(p, 0.16, delta=0.005)
        self.assertAlmostEqual(r, -0.61, delta=0.005)
        axes = scope["result"].axes
        self.assertEqual((axes["s"], axes["profile"], axes["grade"]), (0.0, "S-S-N", 2))
        jg_mean = scope["result"].version1.headline["jg_mean"]
        self.assertAlmostEqual(jg_mean, 0.24, delta=0.005)
        # Summarising splits: three splits of the same deaths stand in for real ones.
        metrics, deaths, pi0 = scope["metrics"], scope["deaths"], scope["pi0"]
        scope["results"] = [
            metrics.score_v2(deaths, rule="counted", seed=20261212, pi0=pi0, split=split)
            for split in range(3)
        ]
        exec(blocks[1], scope)  # noqa: S102
        self.assertEqual(scope["summary"].grade, 2)
        self.assertTrue(scope["svg"].startswith("<svg"))
        exec(blocks[2], scope)  # noqa: S102
        self.assertAlmostEqual(
            scope["ava"].concordance(scope["truth"], scope["assigned"]).mean, 0.5
        )


class TestRecords(unittest.TestCase):
    def test_versions_agree(self):
        text = (HERE / "pyproject.toml").read_text(encoding="utf-8")
        version = re.search(r'^version = "([^"]+)"', text, re.MULTILINE).group(1)
        self.assertEqual(ava.__version__, version)
        self.assertEqual(metrics.__version__, version)
        result = metrics.score(deaths(), "summed", 1)
        record = json.loads(result.to_json())
        self.assertEqual(record["package"], "applyverbalautopsy")
        self.assertEqual(record["package_version"], version)
        self.assertEqual(record["metric_set"], metrics.METRIC_SET)

    def test_hand_case(self):
        d = deaths()
        # Top calls 0 1 2 1 1 0 0 none. Hits by cause: a 2/3, b 2/3 (the death with no cause
        # misses), c 1/2; mean 11/18; SCA_1 = (11/18 - 1/3) / (2/3) = 5/12.
        self.assertAlmostEqual(metrics.sca(d, 1), 5 / 12, places=14)
        self.assertAlmostEqual(
            metrics.joint_gain(d, "counted", 1).at(1).gain, metrics.sca(d, 1), places=14
        )

    def test_nan_in_json_and_csv(self):
        # With J' = 3, SCA_3 is undefined: NaN in Python, null in JSON, an empty CSV cell.
        result = metrics.score(deaths(), "summed", 1, method="toy")
        self.assertTrue(math.isnan(result.headline["sca3"]))
        self.assertIsNone(json.loads(result.to_json())["headline"]["sca3"])
        header, row = metrics.rows_to_csv([result]).splitlines()
        cells = dict(zip(header.split(","), row.split(",")))
        self.assertEqual(cells["sca3"], "")
        self.assertEqual(header.split(",")[:4], ["method", "rule", "split", "seed"])
        self.assertEqual(list(result.headline_row())[:4], ["method", "rule", "split", "seed"])

    def test_no_absent_causes_no_handicap(self):
        result = metrics.score(deaths(), "summed", 1)
        self.assertEqual(result.headline["handicap"], 0.0)
        self.assertEqual(result.flags, [])


class TestDeterminism(unittest.TestCase):
    def test_same_seed_same_result(self):
        a = metrics.score(deaths(), "summed", 7, split=2)
        b = metrics.score(deaths(), "summed", 7, split=2)
        self.assertEqual(a.to_json(), b.to_json())
        c = metrics.score(deaths(), "summed", 8, split=2)
        self.assertNotEqual(a.headline["jg_mean"], c.headline["jg_mean"])

    def test_batch_size_does_not_change_draws(self):
        # Each draw has its own stream, so batching changes when the simulation stops checking,
        # not the populations drawn: with the cap fixed, the curves agree.
        small = metrics.Design(batch=100, max_draws=2000, se_target=1e-9)
        large = metrics.Design(batch=1000, max_draws=2000, se_target=1e-9)
        a = metrics.joint_gain(deaths(), "summed", 3, small)
        b = metrics.joint_gain(deaths(), "summed", 3, large)
        for sa, sb in zip(a.scales, b.scales):
            self.assertEqual(sa.draws, sb.draws)
            self.assertEqual(sa.gain, sb.gain)

    def test_threads_do_not_change_results(self):
        # The calling thread alone, a pool of 2 or 3, and every core give the same record.
        design = metrics.Design(max_draws=2000, batch=1000, legacy_draws=100)
        records = {
            threads: metrics.score(deaths(), "summed", 7, design=design, threads=threads).to_json()
            for threads in (1, 2, 3, 0, None)
        }
        self.assertEqual(len(set(records.values())), 1)
        self.assertNotIn("thread", records[1])

        def legacy(threads):
            out = metrics.legacy_csmf_accuracy(deaths(), "counted", 1, design, threads=threads)
            return json.dumps(out, sort_keys=True)

        for threads in (2, None):
            self.assertEqual(
                metrics.chance_csmf_accuracy(3, 2000, 1, threads=threads),
                metrics.chance_csmf_accuracy(3, 2000, 1, threads=1),
            )
            self.assertEqual(
                metrics.relative_error_gain(deaths(), "summed", 1, design, threads=threads),
                metrics.relative_error_gain(deaths(), "summed", 1, design, threads=1),
            )
            self.assertEqual(legacy(threads), legacy(1))
        with self.assertRaises(OverflowError):
            metrics.score(deaths(), "summed", 7, design=design, threads=-1)

    def test_subset_by_mask_or_positions(self):
        d = deaths()
        mask = [i % 2 == 0 for i in range(d.n)]
        self.assertEqual(d.subset(mask).checksum(), d.subset([0, 2, 4, 6]).checksum())


class TestTruthFirst(unittest.TestCase):
    """Every measure of two CSMFs takes the truth first, as ``standard.csmf_accuracy``; the
    measures are not symmetric, so cases worked by hand show a swap."""

    def test_csmf_accuracy(self):
        truth, estimate = [0.5, 0.3, 0.2], [0.6, 0.4, 0.0]
        # 1 - 0.4 / (2 * 0.8) = 0.75; swapped, the minimum is 0: 1 - 0.4 / 2 = 0.8.
        self.assertAlmostEqual(metrics.csmf_accuracy(truth, estimate), 0.75, places=14)
        self.assertAlmostEqual(metrics.csmf_accuracy(estimate, truth), 0.8, places=14)
        self.assertAlmostEqual(ava.standard.csmf_accuracy(truth, estimate), 0.75, places=14)
        by_name = metrics.csmf_accuracy(truth=truth, estimate=estimate)
        self.assertAlmostEqual(by_name, 0.75, places=14)

    def test_srae(self):
        # n = 1: smoothed, the estimate (1, 0) is (0.75, 0.25) against the truth (0.5, 0.5).
        self.assertAlmostEqual(metrics.srae([0.5, 0.5], [1.0, 0.0], 1), 0.5, places=14)
        self.assertAlmostEqual(metrics.srae([1.0, 0.0], [0.5, 0.5], 1), 2 / 3, places=14)

    def test_tree_error_names(self):
        e = metrics.tree_error(truth=[0.6, 0.2, 0.2], estimate=[0.4, 0.4, 0.2], groups=[0, 0, 1])
        self.assertAlmostEqual(e, 0.1, places=14)


class TestErrors(unittest.TestCase):
    def test_bad_inputs(self):
        with self.assertRaises(ValueError):
            metrics.Deaths(CAUSES, [0, 3], [[0, 1, 2]] * 2)
        with self.assertRaises(ValueError):
            metrics.Deaths(CAUSES, [0], [[0, 1, 5]])
        with self.assertRaises(ValueError):
            metrics.Deaths(CAUSES, [0], [[0, 1, 2]], [[0.5, 0.5]])
        with self.assertRaises(ValueError):
            metrics.Deaths(CAUSES, [], [])
        with self.assertRaises(ValueError):
            metrics.score(deaths(), "bogus", 1)
        with self.assertRaises(ValueError):
            metrics.score(deaths(), "summed", 1, split=-1)
        with self.assertRaises(ValueError):
            metrics.Design(scales=(0,))
        with self.assertRaises(ValueError):
            metrics.reference_error(1, 10)

    def test_joint_method_errors(self):
        design = metrics.Design(joint_max_draws=50)
        with self.assertRaises(ValueError):
            metrics.joint_gain(deaths(), "joint", 1, design)  # no csmf_of
        with self.assertRaises(ValueError):
            metrics.joint_gain(deaths(), "joint", 1, design, csmf_of=lambda pos: [0.5, 0.5])

        def fails(positions):
            raise ZeroDivisionError("inside the method")

        with self.assertRaises(ZeroDivisionError):
            metrics.joint_gain(deaths(), "joint", 1, design, csmf_of=fails)


if __name__ == "__main__":
    unittest.main()
