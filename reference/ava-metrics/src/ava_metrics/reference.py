"""The best answers that use no information about the deaths, and their expected errors, computed
exactly where possible.

Under version 1's design, the standard is uniform and the populations' CSMFs are drawn from
Dirichlet(1) over the J' causes with test deaths. The best constant CSMF is then uniform. The true
fraction of any one cause in a whole population is Beta(1, J' - 1), and in a population of m
deaths its count is beta-binomial with m trials.
"""

from __future__ import annotations

from functools import lru_cache
from math import fsum, inf

import numpy as np

from ._math import beta_binomial_pmf


def _check(jp: int) -> None:
    if jp < 2:
        raise ValueError(f"every score needs at least two causes with test deaths (got {jp})")


def reference_error(jp: int, m: float) -> float:
    """E TVD(uniform, true CSMF) for a population of m deaths, with ``inf`` for the whole
    population.

    For the whole population it is (1 - 1/J')^J'. For m deaths it is
    (J'/2) sum_n BB(n; m, 1, J'-1) |n/m - 1/J'|, which is 1 - 1/J' at m = 1.
    """
    _check(jp)
    if m == inf:
        return (1.0 - 1.0 / jp) ** jp
    m = int(m)
    if m < 1:
        raise ValueError(f"a population has at least one death (got {m})")
    if m == 1:
        return 1.0 - 1.0 / jp
    pmf = beta_binomial_pmf(m, 1.0, jp - 1.0)
    n = np.arange(m + 1)
    return jp / 2.0 * fsum(pmf * np.abs(n / m - 1.0 / jp))


def uniform_error(jp: int, J: int, m: float) -> float:
    """E TVD(uniform over all J causes, true CSMF) when only J' causes have test deaths.

    It gives the handicap that comes from a site's absent causes:
    ``1 - uniform_error / reference_error`` is the gain of the uniform answer over the method's
    whole cause list. Each cause with test deaths adds E|1/J - x|, where x is its true fraction,
    and each absent cause adds 1/J. For the whole population, with x ~ Beta(1, J'-1) and c = 1/J,
    E|c - x| = c - 1/J' + 2 (1 - c)^J' / J'. It equals ``reference_error`` when J = J'.
    """
    _check(jp)
    if J < jp:
        raise ValueError(
            f"the cause list (J = {J}) is shorter than the list of causes with test deaths ({jp})"
        )
    if J == jp:
        # The same quantity; computed by one route, so the handicap is exactly 0.
        return reference_error(jp, m)
    c = 1.0 / J
    if m == inf:
        in_play = c - 1.0 / jp + 2.0 * (1.0 - c) ** jp / jp
    else:
        m = int(m)
        if m < 1:
            raise ValueError(f"a population has at least one death (got {m})")
        pmf = beta_binomial_pmf(m, 1.0, jp - 1.0)
        in_play = fsum(pmf * np.abs(np.arange(m + 1) / m - c))
    return 0.5 * (jp * in_play + (J - jp) * c)


def _share_cdf(jp: int, n: int | None):
    """The support and probability mass function of one cause's true fraction among n deaths (its
    count over n, from Beta(1, J'-1)), or None for the whole population (n is None)."""
    if n is None:
        return None
    pmf = beta_binomial_pmf(n, 1.0, jp - 1.0)
    return np.arange(n + 1) / n, pmf


def reference_interval(jp: int, n: int | None = None, level: float = 0.95) -> tuple[float, float]:
    """The best constant interval for one cause's fraction: its (1-level)/2 and (1+level)/2
    quantiles.

    When ``n`` is None, the fraction is the whole-population limit, Beta(1, J'-1), whose p
    quantile is 1 - (1-p)^(1/(J'-1)). Otherwise the fraction is a count over n deaths, which is
    beta-binomial.
    """
    _check(jp)
    lo_p, hi_p = (1 - level) / 2, (1 + level) / 2
    if n is None:
        return tuple(1.0 - (1.0 - p) ** (1.0 / (jp - 1)) for p in (lo_p, hi_p))
    x, pmf = _share_cdf(jp, n)
    cdf = np.cumsum(pmf)
    return float(x[np.searchsorted(cdf, lo_p - 1e-12)]), float(
        x[np.searchsorted(cdf, hi_p - 1e-12)]
    )


def interval_score(lo, hi, truth, level: float = 0.95) -> np.ndarray:
    """Gneiting and Raftery's interval score, element by element: the width plus 2/alpha times
    the distance by which the truth falls outside the interval."""
    alpha = 1.0 - level
    lo, hi, truth = (np.asarray(v, dtype=float) for v in (lo, hi, truth))
    below = np.clip(lo - truth, 0.0, None)
    above = np.clip(truth - hi, 0.0, None)
    return (hi - lo) + 2.0 / alpha * (below + above)


def reference_interval_score(jp: int, n: int | None = None, level: float = 0.95) -> float:
    """Expected interval score of the reference intervals, summed over the J' causes with test
    deaths.

    For J' = 2, in the whole-population limit, it is 0.975 per cause.
    """
    lo, hi = reference_interval(jp, n, level)
    alpha = 1.0 - level
    if n is None:
        b = jp - 1.0
        # X ~ Beta(1, b): E(l - X)+ = l - (1 - (1-l)^(b+1))/(b+1); E(X - u)+ = (1-u)^(b+1)/(b+1).
        below = lo - (1.0 - (1.0 - lo) ** (b + 1)) / (b + 1)
        above = (1.0 - hi) ** (b + 1) / (b + 1)
        per_cause = (hi - lo) + 2.0 / alpha * (below + above)
    else:
        x, pmf = _share_cdf(jp, n)
        per_cause = fsum(pmf * interval_score(lo, hi, x, level))
    return jp * per_cause


@lru_cache(maxsize=256)
def chance_csmf_accuracy(jp: int, draws: int = 400_000, seed: int = 0) -> float:
    """Mean CSMF accuracy of the uniform answer when CSMFs are drawn from Dirichlet(1) over J'
    causes, by simulation.

    This is the design's exact chance level, used in the legacy chance-corrected CSMF accuracy. As
    J' grows it tends to 1 - 1/e, about 0.632, which is Flaxman et al.'s constant.
    """
    _check(jp)
    rng = np.random.default_rng(np.random.SeedSequence(seed, spawn_key=(jp,)))
    total = []
    for start in range(0, draws, 50_000):
        pi = rng.dirichlet(np.ones(jp), size=min(50_000, draws - start))
        tvd = 0.5 * np.abs(pi - 1.0 / jp).sum(axis=1)
        total.append(1.0 - tvd / (1.0 - pi.min(axis=1)))
    return float(np.concatenate(total).mean())


def best_constant(samples: np.ndarray, iterations: int = 60) -> np.ndarray:
    """The constant CSMF with the smallest expected TVD, given draws of true CSMFs, one per row.

    It takes the same quantile tau of every cause's distribution, with tau set so that the values
    sum to 1. Version 1 never needs it, because its best answer is uniform. It is here for other
    designs and for broad groups, where the standard is not uniform.
    """
    p = np.asarray(samples, dtype=float)
    lo, hi = 0.0, 1.0
    for _ in range(iterations):
        mid = 0.5 * (lo + hi)
        lo, hi = (mid, hi) if np.quantile(p, mid, axis=0).sum() < 1.0 else (lo, mid)
    q = np.quantile(p, 0.5 * (lo + hi), axis=0)
    return q / q.sum()
