"""Comparing methods. The module gives paired differences on common draws, the probability that
one method dominates another on both levels (individual and population), and the corrected
resampled t interval for differences over overlapping splits."""

from __future__ import annotations

from math import sqrt

import numpy as np

from ._math import t_quantile
from .joint import Curve


def paired_difference(a: Curve, b: Curve) -> dict:
    """The mean joint gain of A minus that of B, on the draws the two share.

    Score both methods with the same seed and split, so that they share their draws. At each scale
    the difference is (E e_B - E e_A) / E r over the common draws. Exact scales have no
    simulation error."""
    rows = []
    for sa in a.scales:
        sb = b.at(sa.m)
        if sa.exact and sb.exact:
            rows.append((sa.gain - sb.gain, 0.0))
            continue
        if sa.errors is None or sb.errors is None or sa.reference != sb.reference:
            raise ValueError(f"scale {sa.m}: the two curves were not drawn on common populations")
        k = min(len(sa.errors), len(sb.errors))
        diff = (sb.errors[:k] - sa.errors[:k]) / sa.reference
        rows.append((float(diff.mean()), float(diff.std(ddof=1) / sqrt(k))))
    est = np.array(rows)
    return {
        "difference": float(est[:, 0].mean()),
        "se": float(sqrt((est[:, 1] ** 2).sum()) / len(est)),
        "by_scale": est[:, 0].tolist(),
    }


def dominance(a, b, prior=(1.0, 1.0, 1.0), draws: int = 100_000, seed: int = 0) -> dict:
    """The probability that one method beats another on both levels, individual and population.

    ``a`` and ``b`` are arrays of shape (units, 2), with one row per unit (a site or a split)
    holding the method's individual gain SCA_1 and its CSMF gain JG(inf). Both arrays cover the
    same units. A dominates in a unit when it is better on both.

    Returns the proportions of units in which A dominates, in which B dominates, and in which
    neither does. It also returns the probability that each of the three proportions is the
    largest, from a Dirichlet posterior whose parameters are the counts plus ``prior`` (a
    provisional choice). The posterior should be used over independent units, such as sites. Over
    overlapping splits the proportions are only descriptive.
    """
    a, b = np.asarray(a, float), np.asarray(b, float)
    if a.shape != b.shape or a.ndim != 2 or a.shape[1] != 2:
        raise ValueError("a and b must be (units, 2) arrays of (SCA_1, JG(inf))")
    a_wins = np.all(a > b, axis=1)
    b_wins = np.all(b > a, axis=1)
    counts = np.array([a_wins.sum(), b_wins.sum(), (~a_wins & ~b_wins).sum()], dtype=float)
    theta = np.random.default_rng(seed).dirichlet(counts + np.asarray(prior, float), size=draws)
    largest = np.bincount(theta.argmax(axis=1), minlength=3) / draws
    shares = counts / counts.sum()
    return {
        "a_dominates": float(shares[0]),
        "b_dominates": float(shares[1]),
        "neither": float(shares[2]),
        "p_a_most": float(largest[0]),
        "p_b_most": float(largest[1]),
        "p_neither_most": float(largest[2]),
        "units": int(counts.sum()),
        "prior": list(prior),
    }


def corrected_interval(diffs, test_fraction: float, level: float = 0.95) -> dict:
    """Interval for the mean of per-split differences, corrected for the overlap between splits.

    This is Nadeau and Bengio's corrected resampled t. The variance of the mean is
    (1/k + n_test/n_train) times the variance of the k differences, and t has k - 1 degrees of
    freedom. Benavoli et al.'s Bayesian correlated t gives the same interval as a posterior.
    """
    d = np.asarray(diffs, float)
    k = len(d)
    if k < 2 or not 0 < test_fraction < 1:
        raise ValueError("need at least two splits and 0 < test_fraction < 1")
    rho = test_fraction / (1.0 - test_fraction)
    se = sqrt((1.0 / k + rho) * d.var(ddof=1))
    half = t_quantile((1 + level) / 2, k - 1) * se
    return {
        "mean": float(d.mean()),
        "se": se,
        "lo": float(d.mean() - half),
        "hi": float(d.mean() + half),
        "level": level,
    }
