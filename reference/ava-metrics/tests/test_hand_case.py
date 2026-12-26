"""The hand case of the specification (1.14): two causes, Mbar = [[0.8, 0.2], [0.4, 0.6]],
counted calls, Dirichlet(1, 1). Ten test deaths per cause reproduce Mbar exactly, and resampling
them with replacement gives independent calls with those probabilities."""

from math import inf, log

import numpy as np
import pytest

from ava_metrics import (
    Design,
    encode,
    hit_rates,
    home_composition,
    information_gain,
    joint_gain,
    mean_ccc,
    reference_interval_score,
    sca,
)

SEED = 20261212
CAUSES = ["a", "b"]
TRUTH = ["a"] * 10 + ["b"] * 10
CALLS = ["a"] * 8 + ["b"] * 2 + ["a"] * 4 + ["b"] * 6
PROBS = np.array([[0.8, 0.2]] * 10 + [[0.4, 0.6]] * 10)

# Exact values from the specification (check 12d).
CURVE = {1: 0.4, 10: 0.250616, 100: 0.322556, 1000: 0.332226, inf: 1 / 3}


@pytest.fixture(scope="module")
def deaths():
    return encode(CAUSES, TRUTH, calls=CALLS)


@pytest.fixture(scope="module")
def curve(deaths):
    return joint_gain(deaths, "counted", SEED, Design(se_target=0.001))


def test_individual_scores(deaths):
    assert hit_rates(deaths, 1) == pytest.approx([0.8, 0.6])
    assert sca(deaths, 1) == pytest.approx(0.4, abs=1e-15)
    assert mean_ccc(deaths, 1) == pytest.approx(0.4, abs=1e-15)  # CCC_1 = 0.6, CCC_2 = 0.2


def test_joint_gain_at_one_death_is_exact(curve):
    one = curve.at(1)
    assert one.exact and one.gain == pytest.approx(0.4, abs=1e-15)
    assert one.error == pytest.approx(0.3) and one.reference == pytest.approx(0.5)


@pytest.mark.parametrize("m", [10, 100, 1000, inf])
def test_curve_matches_exact_values(curve, m):
    s = curve.at(m)
    assert s.se <= 0.001
    assert s.gain == pytest.approx(CURVE[m], abs=4 * s.se)


def test_dip_at_two_deaths(deaths):
    s = joint_gain(deaths, "counted", SEED, Design(scales=(2,), se_target=0.001)).at(2)
    assert s.gain == pytest.approx(0.18, abs=4 * s.se)


def test_mean_and_minimum(curve):
    se = np.sqrt(sum(s.se**2 for s in curve.scales)) / len(curve.scales)
    assert curve.mean == pytest.approx(0.327746, abs=4 * se)
    assert curve.argmin == 10
    assert curve.min == pytest.approx(0.250616, abs=0.004)


def test_home_composition(deaths):
    home = home_composition(deaths)
    assert home["home"] == pytest.approx([2 / 3, 1 / 3])
    assert home["eigenvalue"] == pytest.approx(1.0)


def test_information_gain():
    d = encode(CAUSES, TRUTH, probs=PROBS)
    no_floor, zero = information_gain(d, epsilon=1e-15)
    floor, _ = information_gain(d, epsilon=0.01)
    assert no_floor == pytest.approx(1 - (0.5 * -log(0.8) + 0.5 * -log(0.6)) / log(2))
    assert round(no_floor, 6) == 0.470553
    assert round(floor, 6) == 0.466640
    assert zero == 0.0


def test_reference_interval_score():
    assert reference_interval_score(2) / 2 == pytest.approx(0.975, abs=1e-12)
