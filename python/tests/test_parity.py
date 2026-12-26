"""Parity of the Rust engine with the Python reference (reference/ava-metrics).

Three tiers:

- **Exact.** Everything computed without simulation agrees to 1e-12: reference errors, intervals,
  the individual scores, outputs, diagnostics, the corrected interval and data checksums.
- **Same populations.** The two draw their populations from different random streams (ChaCha20
  in Rust, numpy's PCG64 in the reference), so per-draw parity is checked by replaying the same
  populations through both: ``population_error`` against the reference's own arithmetic.
- **Statistical.** Simulated scores agree within four combined Monte Carlo standard errors.

Skipped when the reference is not installed (it is in the test group of python/pyproject.toml).
"""

from __future__ import annotations

import math

import numpy as np
import pytest

from applyverbalautopsy import metrics as rs

ref = pytest.importorskip("ava_metrics")

EXACT = {"rtol": 1e-12, "atol": 1e-14}
SEED = 20261213


def synthetic(seed: int, n: int = 400, J: int = 7, absent: tuple[int, ...] = (6,)):
    """Deaths with every complication the metrics handle: a cause with no test deaths, deaths
    with no cause, probability given to no cause, true causes given probability 0, and ties."""
    g = np.random.default_rng(seed)
    causes = tuple(f"c{j}" for j in range(J))
    play = [j for j in range(J) if j not in absent]
    truth = g.choice(play, size=n, p=g.dirichlet(np.full(len(play), 2.0)))
    alpha = np.full((n, J), 0.4)
    alpha[np.arange(n), truth] += 1.5
    probs = g.gamma(alpha)
    probs /= probs.sum(axis=1, keepdims=True)
    zero = g.random(n) < 0.04
    probs[zero, truth[zero]] = 0.0
    probs /= probs.sum(axis=1, keepdims=True)
    short = g.random(n) < 0.05
    probs[short] *= 0.8
    tie = g.random(n) < 0.02
    probs[tie, :2] = probs[tie, :2].mean(axis=1, keepdims=True)
    calls = ref.ranked_calls(probs)
    calls[g.random(n) < 0.05] = ref.NO_CAUSE
    return causes, truth, calls, probs


@pytest.fixture(scope="module")
def pair():
    causes, truth, calls, probs = synthetic(SEED)
    return (
        ref.Deaths(causes, truth, calls, probs),
        rs.Deaths(causes, truth.tolist(), calls.tolist(), probs.tolist()),
    )


def close(a, b):
    np.testing.assert_allclose(np.asarray(a, float), np.asarray(b, float), **EXACT)


def within(a: float, se_a: float, b: float, se_b: float, k: float = 4.0):
    bound = k * math.hypot(se_a, se_b)
    assert abs(a - b) <= bound, f"{a} vs {b}: |difference| {abs(a - b):.4g} > {bound:.4g}"


# ---- exact ------------------------------------------------------------------------------------


def test_deaths_and_checksum(pair):
    p, r = pair
    assert r.n == p.n and r.J == p.J
    assert list(r.in_play) == list(p.in_play)
    assert r.checksum() == p.checksum()
    sub = np.arange(p.n) % 3 == 0
    assert r.subset(sub.tolist()).checksum() == p.subset(sub).checksum()
    assert r.subset([5, 1, 9]).checksum() == p.subset([5, 1, 9]).checksum()


def test_encode():
    causes = ["A", "B", "C", "R99"]
    truth = ["A", "B", "C", "A", "B"]
    calls = [["A", "B", None], "R99", ["C", "R99", "A"], None, ["B", "A", "C"]]
    probs = np.array(
        [
            [0.6, 0.2, 0.1, 0.05],
            [0.1, 0.1, 0.1, 0.6],
            [0.1, 0.2, 0.6, 0.0],
            [0.3, 0.3, 0.3, 0.0],
            [0.2, 0.5, 0.2, 0.0],
        ]
    )
    kw = {"calls": calls, "probs": probs, "prob_ids": causes, "no_cause": ["R99"]}
    p = ref.encode(causes[:3], truth, **kw)
    r = rs.encode(causes[:3], truth, **{**kw, "probs": probs.tolist()})
    assert r.checksum() == p.checksum()
    assert [list(c) for c in r.calls] == p.calls.tolist()


def test_ranked_calls():
    _, _, _, probs = synthetic(SEED + 1)
    for k in (1, 2, 3):
        assert np.array_equal(
            np.array(rs.ranked_calls(probs.tolist(), k)), ref.ranked_calls(probs, k)
        )


@pytest.mark.parametrize("jp", [2, 3, 5, 10, 34])
def test_reference_errors(jp):
    for m in (1, 2, 10, 100, 1000, 12345, math.inf):
        close(rs.reference_error(jp, m), ref.reference_error(jp, m))
        close(rs.uniform_error(jp, jp + 3, m), ref.uniform_error(jp, jp + 3, m))
    for n in (None, 50, 1000):
        for level in (0.8, 0.95):
            close(rs.reference_interval(jp, n, level), ref.reference_interval(jp, n, level))
            close(
                rs.reference_interval_score(jp, n, level),
                ref.reference_interval_score(jp, n, level),
            )


def test_individual_scores(pair):
    p, r = pair
    for k in (1, 2, 3):
        close(rs.hit_rates(r, k), ref.hit_rates(p, k))
        close(rs.sca(r, k), ref.sca(p, k))
        close(rs.mean_ccc(r, k), ref.mean_ccc(p, k))
    standard = np.linspace(0.1, 0.3, len(p.in_play))
    standard /= standard.sum()
    close(rs.sca(r, 1, standard.tolist()), ref.sca(p, 1, standard))
    close(rs.rr3(r), ref.rr3(p))
    for eps in (0.01, 0.001):
        close(rs.information_gain(r, eps), ref.information_gain(p, eps))


def test_outputs_and_tvd(pair):
    p, r = pair
    for rule in ("counted", "summed"):
        close(rs.outputs(r, rule), ref.outputs(p, rule))
    a = np.random.default_rng(1).dirichlet(np.ones(8), size=5)
    b = np.random.default_rng(2).dirichlet(np.ones(8), size=5)
    close(rs.tvd(a.tolist(), b.tolist()), ref.tvd(a, b))
    close(rs.tvd(a[0].tolist(), b[0].tolist()), ref.tvd(a[0], b[0]))


def test_population_measures():
    g = np.random.default_rng(3)
    truth = g.dirichlet(np.ones(6), size=4)
    est = g.dirichlet(np.ones(6), size=4)
    close(rs.csmf_accuracy(truth.tolist(), est.tolist()), ref.csmf_accuracy(truth, est))
    close(rs.srae(truth.tolist(), est.tolist(), 200), ref.srae(truth, est, 200))
    groups = [0, 0, 1, 1, 1, 2]
    close(rs.tree_error(truth.tolist(), est.tolist(), groups), ref.tree_error(truth, est, groups))
    lo, hi = np.clip(est - 0.05, 0, 1), np.clip(est + 0.05, 0, 1)
    close(
        rs.interval_score(lo.tolist(), hi.tolist(), truth.tolist()),
        ref.interval_score(lo, hi, truth),
    )
    a = rs.interval_gain(lo.tolist(), hi.tolist(), truth.tolist(), 6, 300)
    b = ref.interval_gain(lo, hi, truth, 6, 300)
    assert a.keys() == b.keys()
    for key in a:
        close(a[key], b[key])


def test_diagnostics(pair):
    p, r = pair
    assert np.array_equal(np.array(rs.confusion(r)), ref.confusion(p))
    a, b = rs.quantity_allocation(r), ref.quantity_allocation(p)
    assert a.keys() == b.keys()
    for key in a:
        close(a[key], b[key])
    for rule in ("counted", "summed"):
        a, b = rs.home_composition(r, rule), ref.home_composition(p, rule)
        assert a.keys() == b.keys()
        assert list(a["causes"]) == list(b["causes"])
        close(a["home"], b["home"])
        close(a["eigenvalue"], b["eigenvalue"])


def test_corrected_interval():
    diffs = np.random.default_rng(4).normal(0.02, 0.01, size=20)
    for level in (0.9, 0.95):
        a = rs.corrected_interval(diffs.tolist(), 0.25, level)
        b = ref.corrected_interval(diffs, 0.25, level)
        assert a.keys() == b.keys()
        for key in a:
            close(a[key], b[key])


def test_best_constant():
    samples = np.random.default_rng(5).dirichlet(np.ones(5), size=3000)
    close(rs.best_constant(samples.tolist()), ref.best_constant(samples))


def test_exact_scales(pair):
    p, r = pair
    for rule in ("counted", "summed"):
        a = rs.joint_gain(r, rule, SEED).at(1)
        b = ref.joint_gain(p, rule, SEED).at(1)
        assert a.exact and b.exact
        close([a.gain, a.error, a.reference], [b.gain, b.error, b.reference])


# ---- the same populations -------------------------------------------------------------------


@pytest.mark.parametrize("rule", ["counted", "summed"])
def test_replayed_populations(pair, rule):
    p, r = pair
    g = np.random.default_rng(6)
    out = ref.outputs(p, rule)
    for m in (1, 10, 100, 1000):
        for _ in range(25):
            pos = g.integers(0, p.n, size=m)
            truth = np.bincount(p.truth[pos], minlength=p.J + 1) / m
            expected = float(ref.tvd(out[pos].mean(axis=0), truth))
            close(rs.population_error(r, rule, pos.tolist()), expected)


# ---- statistical ------------------------------------------------------------------------------


@pytest.mark.parametrize("rule", ["counted", "summed"])
def test_joint_gain(pair, rule):
    p, r = pair
    a, b = rs.joint_gain(r, rule, SEED), ref.joint_gain(p, rule, SEED)
    for sa in a.scales:
        sb = b.at(sa.m)
        close(sa.reference, sb.reference)
        within(sa.gain, sa.se, sb.gain, sb.se)
    se = math.hypot(*(s.se for s in a.scales)) / len(a.scales)
    se_ref = math.hypot(*(s.se for s in b.scales)) / len(b.scales)
    within(a.mean, se, b.mean, se_ref)


def test_joint_method(pair):
    """A joint method passed from Python: here the summed CSMF, so its curve matches the summed
    rule's statistically, and an exception it raises reaches the caller unchanged."""
    p, r = pair
    probs = np.asarray(r.probs)

    def summed(positions):
        return probs[np.asarray(positions)].mean(axis=0)

    design = rs.Design(joint_max_draws=200)
    a = rs.joint_gain(r, "joint", SEED, design, csmf_of=summed)
    b = ref.joint_gain(p, "joint", SEED, ref.Design(joint_max_draws=200), csmf_of=summed)
    for sa in a.scales:
        sb = b.at(sa.m)
        within(sa.gain, sa.se, sb.gain, sb.se)

    def broken(positions):
        raise KeyError("from the method")

    with pytest.raises(KeyError, match="from the method"):
        rs.joint_gain(r, "joint", SEED, design, csmf_of=broken)


def test_score(pair):
    p, r = pair
    a = rs.score(r, "summed", SEED, method="synthetic")
    b = ref.score(p, "summed", SEED, method="synthetic")
    for key in ("sca1", "sca2", "sca3", "rr3", "information_gain", "handicap"):
        close(a.headline[key], b.headline[key])
    assert sorted(a.flags) == sorted(b.flags)
    assert a.checksum == b.checksum
    close(a.legacy["mean_ccc1"], b.legacy["mean_ccc1"])
    close(a.legacy["mean_ccc3"], b.legacy["mean_ccc3"])
    da = np.asarray(a.legacy["csmf_accuracy_draws"])
    db = np.asarray(b.legacy["csmf_accuracy_draws"])
    within(da.mean(), da.std() / math.sqrt(len(da)), db.mean(), db.std() / math.sqrt(len(db)))


def test_chance_csmf_accuracy():
    for jp in (3, 10, 34):
        a = rs.chance_csmf_accuracy(jp, 200_000, 1)
        b = ref.chance_csmf_accuracy(jp, 200_000, 1)
        # CSMF accuracy of uniform against Dirichlet(1) has a standard deviation below 0.2.
        within(a, 0.2 / math.sqrt(200_000), b, 0.2 / math.sqrt(200_000))


def test_dominance():
    g = np.random.default_rng(7)
    a = g.normal(0.3, 0.05, size=(12, 2))
    b = g.normal(0.28, 0.05, size=(12, 2))
    x = rs.dominance(a.tolist(), b.tolist(), draws=100_000, seed=1)
    y = ref.dominance(a, b, draws=100_000, seed=1)
    for key in ("a_dominates", "b_dominates", "neither", "units"):
        close(x[key], y[key])
    for key in ("p_a_most", "p_b_most", "p_neither_most"):
        se = math.sqrt(0.25 / 100_000)
        within(x[key], se, y[key], se)


# ---- version 2: the realistic design ------------------------------------------------------------

PI0 = {"c0": 0.3, "c1": 0.25, "c2": 0.2, "c3": 0.15, "c4": 0.00002, "c5": 0.09998, "c6": 0.05}
GIVEN = {"c0": 1.0, "c1": 1.0, "c2": 1.0, "c3": 1.0, "c4": 1.0, "c5": 0.0, "c6": 1.0}


@pytest.fixture(scope="module")
def centres(pair):
    p, r = pair
    return (
        ref.Centre.new(p, PI0, "parity"),
        rs.Centre(r, PI0, "parity"),
        ref.Reference.new(p, GIVEN, "given"),
        rs.Reference(r, GIVEN, "given"),
    )


def test_centre_and_reference(centres):
    pc, rc, pq, rq = centres
    assert rc.causes == list(pc.causes)
    close(rc.shares, pc.shares)
    close(rc.dropped, pc.dropped)
    assert rc.raised == list(pc.raised) == ["c4"]
    assert rc.checksum == pc.checksum
    assert rq.causes == list(pq.causes)
    close(rq.shares, pq.shares)
    close(rq.dropped, pq.dropped)
    assert rq.checksum == pq.checksum


@pytest.mark.parametrize("kappa", [3.0, 30.0, 100.0, 300.0])
def test_best_answer_exact(kappa):
    g = np.random.default_rng(8)
    tiny = np.array([0.6, 0.25, 0.1, 0.0499, 0.0001])
    for c in (np.array([0.5, 0.3, 0.2]), g.dirichlet(np.full(6, 2.0)), tiny):
        for m in (1, 2, 10, 100, 1000, math.inf):
            a = rs.best_constant_exact(c.tolist(), kappa, m)
            q, err = ref.best_constant_exact(c, kappa, m)
            answer = g.dirichlet(np.ones(len(c)))
            e_rs = rs.expected_error(answer.tolist(), c.tolist(), kappa, m)
            e_ref = ref.expected_error(answer, c, kappa, m)
            if m == math.inf:
                # E|q - X| = q (2F(q) - 1) + mu - 2 mu I_q(a + 1, b) cancels terms near 0.25 to
                # leave about 0.03, and the incomplete beta's prefix comes from differences of
                # log-gammas near 1400 at kappa = 300: both sides are accurate to a few 1e-12
                # (against scipy: the engine 4e-12, the reference 8e-13 at kappa = 300).
                np.testing.assert_allclose(a["answer"], q, rtol=1e-10, atol=1e-13)
                np.testing.assert_allclose([a["error"], e_rs], [err, e_ref], rtol=1e-10)
            else:
                assert np.array_equal(np.asarray(a["answer"]), q), (c, kappa, m)
                close([a["error"], e_rs], [err, e_ref])


def test_axis_i_and_s(pair):
    p, r = pair
    close(rs.individual(r)["value"], ref.individual(p))
    for v in ((0.5, 0.4, 0.3), (0.2, -0.1, 0.4), (0.9, 0.8, 0.0)):
        close(rs.summary_gain(*v), ref.summary_gain(*v))


@pytest.mark.parametrize("rule", ["counted", "summed"])
def test_own_mix(pair, centres, rule):
    p, r = pair
    pc, rc, pq, rq = centres
    a = rs.own_mix(r, rule, rc, reference=rq)
    b = ref.own_mix(p, rule, pc, given=pq)
    assert a.keys() == b.keys()
    for key in a:
        close(a[key], b[key])
    close(rs.r_observed([a, a]), ref.r_observed([b, b]))


def realistic_design():
    return rs.Design(se_target=0.004), ref.Design(se_target=0.004)


@pytest.mark.parametrize("rule", ["counted", "summed"])
@pytest.mark.parametrize("given", [False, True])
def test_realistic_gain(pair, centres, rule, given):
    p, r = pair
    pc, rc, pq, rq = centres
    rd, pd = realistic_design()
    a = rs.realistic_gain(r, rule, SEED, rc, reference=rq if given else None, design=rd)
    b = ref.realistic_gain(p, rule, SEED, pc, design=pd, given=pq if given else None)
    for sa in a.scales:
        sb = b.at(sa.m)
        close(sa.reference, sb.reference)
        if sa.exact:
            close([sa.gain, sa.error], [sb.gain, sb.error])
        within(sa.gain, sa.se, sb.gain, sb.se)


def test_sensitivity(pair, centres):
    p, r = pair
    pc, rc, _, _ = centres
    rd, pd = realistic_design()
    a = rs.sensitivity(r, "summed", SEED, rc, kappas=[30.0, 300.0], design=rd)
    b = ref.sensitivity(p, "summed", SEED, pc, (30.0, 300.0), pd)
    for x, (kappa, sb) in zip(a, b, strict=True):
        assert x["kappa"] == kappa
        close(x["scale"].reference, sb.reference)
        within(x["scale"].gain, x["scale"].se, sb.gain, sb.se)


def test_realistic_joint_method(pair, centres):
    """A joint method (here the summed CSMF) on the realistic design matches the summed rule's
    reference statistically."""
    p, r = pair
    pc, rc, _, _ = centres
    probs = np.asarray(r.probs)

    def summed(positions):
        return probs[np.asarray(positions)].mean(axis=0)

    a = rs.realistic_gain(
        r, "joint", SEED, rc, design=rs.Design(joint_max_draws=200), csmf_of=summed
    )
    b = ref.realistic_gain(
        p, "joint", SEED, pc, design=ref.Design(joint_max_draws=200), csmf_of=summed
    )
    for sa in a.scales:
        sb = b.at(sa.m)
        close(sa.reference, sb.reference)
        within(sa.gain, sa.se, sb.gain, sb.se)
