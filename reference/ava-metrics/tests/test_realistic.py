"""Version 2's realistic design in the reference: the exact parts against values computed
independently with scipy, and the simulated curve against the exact hand case."""

import itertools
from math import inf

import numpy as np
import pytest

from ava_metrics import (
    Centre,
    Design,
    Reference,
    best_constant_exact,
    encode,
    expected_error,
    individual,
    own_mix,
    r_observed,
    realistic_gain,
    reference_error,
    sensitivity,
    summary_gain,
)

SEED = 20261217
CAUSES = ["a", "b"]
TRUTH = ["a"] * 10 + ["b"] * 10
CALLS = ["a"] * 8 + ["b"] * 2 + ["a"] * 4 + ["b"] * 6
PI0 = {"a": 0.7, "b": 0.3}
KAPPA = 10.0

# The independent check: (scale, q*'s exact error, the method's exact error).
HAND = [
    (10, 0.15603715170278643, 0.13960547372561263),
    (100, 0.11701506256970215, 0.08065395400340628),
    (1000, 0.11211029836876493, 0.07154826811913854),
    (inf, 0.1115542119780633, 0.07046385205507288),
]


def hand():
    return encode(CAUSES, TRUTH, calls=CALLS)


def test_centre_and_reference():
    d = encode(["a", "b", "c", "d"], ["a", "a", "b", "c"], calls=["a", "b", "b", "c"])
    c = Centre.new(d, {"d": 0.1, "c": 0.00001, "b": 0.3, "a": 0.6}, "made up")
    assert c.causes == ("a", "b", "c")
    assert c.raised == ("c",)
    assert c.dropped == pytest.approx(0.1 / 1.00001, rel=1e-14)
    assert c.shares.sum() == pytest.approx(1.0, abs=1e-15)
    assert c.shares[2] == pytest.approx(1e-4 / (0.6 / 1.00001 + 0.3 / 1.00001 + 1e-4), rel=1e-12)
    r = Reference.new(d, {"a": 1, "b": 1, "c": 0, "d": 2}, "uniform-ish")
    assert list(r.shares) == [0.5, 0.5, 0.0]
    assert r.dropped == pytest.approx(0.5)
    with pytest.raises(ValueError, match="missing"):
        Centre.new(d, {"a": 1, "b": 1, "c": 1})
    with pytest.raises(ValueError, match="every cause with test deaths"):
        Reference.new(d, {"a": 0, "b": 0, "c": 0, "d": 1})


def test_uniform_centre_gives_version_1s_references():
    """Check 1: a uniform centre with kappa = J' is version 1's design."""
    for jp in (2, 6, 34):
        u = np.full(jp, 1 / jp)
        for m in (10, 100, inf):
            q, err = best_constant_exact(u, jp, m)
            assert err == pytest.approx(reference_error(jp, m), rel=1e-10)
        q, _ = best_constant_exact(u, jp, inf)
        np.testing.assert_allclose(q, u, rtol=1e-10)
    q, err = best_constant_exact([0.5, 0.3, 0.2], 100, 1)
    assert list(q) == [1.0, 0.0, 0.0]
    assert err == pytest.approx(0.5, rel=1e-14)


def test_exact_answer_against_brute_force():
    """Check 2: every lattice point at m = 10 for three causes."""
    c = np.array([0.5, 0.3, 0.2])
    _, err = best_constant_exact(c, 10, 10)
    brute = min(
        expected_error(np.array(k) / 10, c, 10, 10)
        for k in itertools.product(range(11), repeat=3)
        if sum(k) == 10
    )
    assert err == pytest.approx(brute, rel=1e-14)
    # The whole population: the quantile rule is no worse than nearby answers.
    qw, ew = best_constant_exact(c, 10, inf)
    g = np.random.default_rng(SEED)
    for _ in range(50):
        other = np.clip(qw + g.normal(0, 0.01, 3), 1e-9, None)
        assert ew <= expected_error(other / other.sum(), c, 10, inf) + 1e-15


def test_hand_case_exact():
    """Check 3: the references exactly, and JG_R(1) = SCA_1 against pi0."""
    c = Centre.new(hand(), PI0)
    for m, ref_error, _ in HAND:
        assert best_constant_exact(c.shares, KAPPA, m)[1] == pytest.approx(ref_error, rel=1e-12)
    curve = realistic_gain(hand(), "counted", SEED, c, KAPPA, Design(scales=(1,)))
    assert curve.at(1).exact
    assert curve.at(1).gain == pytest.approx(0.04 / 0.3, rel=1e-12)


def test_hand_case_simulated():
    """Check 4: the simulated curve within Monte Carlo error of the exact one."""
    c = Centre.new(hand(), PI0)
    design = Design(scales=(10, 100, 1000, inf), se_target=0.004, batch=2000)
    curve = realistic_gain(hand(), "counted", SEED, c, KAPPA, design)
    for m, ref_error, method_error in HAND:
        s = curve.at(m)
        assert s.reference == pytest.approx(ref_error, rel=1e-12)
        assert abs(s.gain - (1 - method_error / ref_error)) < 4 * s.se


def test_against_a_reference():
    d = hand()
    c = Centre.new(d, PI0)
    uniform = Reference.new(d, {"a": 1, "b": 1}, "uniform")
    design = Design(scales=(1, 10, inf), se_target=1e-9, max_draws=4000)
    plain = realistic_gain(d, "counted", SEED, c, KAPPA, design)
    given = realistic_gain(d, "counted", SEED, c, KAPPA, design, given=uniform)
    assert given.at(1).reference == pytest.approx(0.5)
    for a, b in zip(given.scales[1:], plain.scales[1:], strict=True):
        np.testing.assert_array_equal(a.errors, b.errors)
        assert a.reference == pytest.approx(expected_error([0.5, 0.5], c.shares, KAPPA, a.m))
    spreads = sensitivity(d, "counted", SEED, c, (KAPPA,), design, given=uniform)
    assert spreads[0][1].gain == given.at(inf).gain


def test_own_mix_and_r_observed():
    d = hand()
    c = Centre.new(d, PI0)
    o = own_mix(d, "counted", c, KAPPA)
    assert o["method"] == pytest.approx(0.1, abs=1e-15)
    assert o["centre"] == pytest.approx(0.2, abs=1e-15)
    assert o["best"] == pytest.approx(0.7137633319772172 - 0.5, abs=1e-9)
    assert r_observed([o, o]) == pytest.approx(1 - 0.1 / o["best"])
    g = own_mix(d, "counted", c, KAPPA, Reference.new(d, {"a": 0.8, "b": 0.2}))
    assert g["reference"] == pytest.approx(0.3)
    assert r_observed([g]) == pytest.approx(1 - 0.1 / 0.3)
    with pytest.raises(ValueError, match="same reference"):
        r_observed([o, g])


def test_individual_and_summary():
    assert individual(hand()) == pytest.approx(0.4)
    assert summary_gain(0.5, 0.5, 0.5) == pytest.approx(0.5)
    assert summary_gain(-0.1, 0.5, 0.5) == 0.0
