"""Exact references and special functions. Expected values of the special functions were taken from
scipy 1.x (stats.t, special.betainc, stats.betabinom) on 2026-12-12; scipy is not a dependency."""

from math import exp, inf

import numpy as np
import pytest

from ava_metrics import (
    chance_csmf_accuracy,
    interval_score,
    reference_error,
    reference_interval,
    reference_interval_score,
    uniform_error,
)
from ava_metrics._math import beta_binomial_pmf, betainc, t_cdf, t_quantile


def test_reference_errors_for_six_causes():
    assert round(reference_error(6, 10), 5) == 0.42857
    assert round(reference_error(6, inf), 5) == 0.33490


@pytest.mark.parametrize("jp", [2, 3, 6, 34])
def test_reference_error_at_one_death(jp):
    assert reference_error(jp, 1) == pytest.approx(1 - 1 / jp, abs=1e-14)


@pytest.mark.parametrize("jp", [2, 6, 34])
def test_reference_error_tends_to_whole_population(jp):
    assert reference_error(jp, 200_000) == pytest.approx(reference_error(jp, inf), abs=1e-3)


def test_whole_population_tends_to_inverse_e():
    assert reference_error(10_000, inf) == pytest.approx(exp(-1), abs=1e-4)


def test_fewer_than_two_causes_is_an_error():
    with pytest.raises(ValueError):
        reference_error(1, 10)


def test_beta_binomial():
    pmf = beta_binomial_pmf(10, 1, 5)
    assert pmf[[0, 3, 10]] == pytest.approx(
        [1 / 3, 0.10989010989010985, 0.0003330003330003327], rel=1e-12
    )
    assert beta_binomial_pmf(5000, 1, 33).sum() == pytest.approx(1.0, abs=1e-12)


def test_special_functions():
    assert betainc(2.5, 0.7, 0.3) == pytest.approx(0.029814024845250458, rel=1e-12)
    assert betainc(10, 3, 0.9) == pytest.approx(0.889130022255, rel=1e-11)
    assert t_cdf(1.3, 7) == pytest.approx(0.8826160823038114, rel=1e-12)
    assert t_cdf(-0.4, 3) == pytest.approx(0.35796757698718507, rel=1e-12)
    expected = {1: 12.706204736174694, 4: 2.7764451051977934, 9: 2.262157162798205,
                19: 2.0930240544083087, 99: 1.9842169515864172}  # fmt: skip
    for df, q in expected.items():
        assert t_quantile(0.975, df) == pytest.approx(q, rel=1e-10)
        assert t_quantile(0.025, df) == pytest.approx(-q, rel=1e-10)


def test_reference_interval_limit():
    lo, hi = reference_interval(2)
    assert (lo, hi) == pytest.approx((0.025, 0.975))
    lo6, hi6 = reference_interval(6)
    assert 1 - (1 - lo6) ** 5 == pytest.approx(0.025) and 1 - (1 - hi6) ** 5 == pytest.approx(0.975)


def test_reference_interval_is_the_best_constant_interval():
    # For n deaths, the expected interval score is exact; no nearby interval does better.
    jp, n = 6, 40
    best = reference_interval_score(jp, n)
    lo, hi = reference_interval(jp, n)
    x = np.arange(n + 1) / n
    pmf = beta_binomial_pmf(n, 1, jp - 1)
    for dlo in (-1, 0, 1):
        for dhi in (-1, 0, 1):
            a, b = lo + dlo / n, hi + dhi / n
            if 0 <= a <= b <= 1:
                other = jp * float(pmf @ interval_score(a, b, x))
                assert other >= best - 1e-12


def test_reference_interval_score_by_simulation():
    rng = np.random.default_rng(1)
    jp = 6
    x = rng.beta(1, jp - 1, size=2_000_000)
    lo, hi = reference_interval(jp)
    assert jp * interval_score(lo, hi, x).mean() == pytest.approx(
        reference_interval_score(jp), rel=2e-3
    )


def test_chance_csmf_accuracy():
    assert chance_csmf_accuracy(6) == pytest.approx(0.657, abs=0.002)
    assert chance_csmf_accuracy(100) == pytest.approx(1 - exp(-1), abs=0.01)


@pytest.mark.parametrize("jp", [2, 6, 34])
@pytest.mark.parametrize("m", [1, 10, 100, inf])
def test_uniform_error_is_the_reference_when_every_cause_is_in_play(jp, m):
    assert uniform_error(jp, jp, m) == pytest.approx(reference_error(jp, m), abs=1e-14)


@pytest.mark.parametrize("J", [3, 5, 34])
def test_uniform_error_at_one_death(J):
    assert uniform_error(2, J, 1) == pytest.approx(1 - 1 / J, abs=1e-14)


def test_uniform_error_by_hand_for_the_whole_population():
    # J' = 2 and J = 4: each share in play is Beta(1, 1), uniform on (0, 1), so
    # E|1/4 - U| = (1/4)^2 / 2 + (3/4)^2 / 2 = 5/16, and the error is (2 * 5/16 + 2 * 1/4) / 2.
    assert uniform_error(2, 4, inf) == pytest.approx(9 / 16, abs=1e-14)


def test_uniform_error_by_simulation():
    rng = np.random.default_rng(3)
    jp, J = 3, 5
    pi = rng.dirichlet(np.ones(jp), size=200_000)
    for m in (10, inf):
        share = pi if m == inf else rng.multinomial(m, pi) / m
        simulated = 0.5 * (np.abs(share - 1 / J).sum(axis=1) + (J - jp) / J)
        assert uniform_error(jp, J, m) == pytest.approx(simulated.mean(), abs=2e-3)


def test_uniform_error_needs_the_whole_list():
    with pytest.raises(ValueError):
        uniform_error(5, 3, 10)
