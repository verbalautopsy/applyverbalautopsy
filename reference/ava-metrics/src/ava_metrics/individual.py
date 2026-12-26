"""Scores of individual calls: standardised chance-corrected accuracy, rank-weighted credit,
information gain, and the legacy mean chance-corrected concordance."""

from __future__ import annotations

from math import log

import numpy as np

from .deaths import RANKS, Deaths


def _in_play(d: Deaths) -> np.ndarray:
    jp = d.in_play
    if len(jp) < 2:
        raise ValueError(f"every score needs at least two causes with test deaths (got {len(jp)})")
    return jp


def hit_rates(d: Deaths, k: int = 1) -> np.ndarray:
    """s_j(k) for each cause with test deaths: the proportion of its test deaths whose true cause
    is among the method's top k causes."""
    if not 1 <= k <= RANKS:
        raise ValueError(f"k must be 1 to {RANKS} (got {k})")
    hit = (d.calls[:, :k] == d.truth[:, None]).any(axis=1)
    return np.array([hit[d.truth == j].mean() for j in _in_play(d)])


def sca(d: Deaths, k: int = 1, standard: np.ndarray | None = None) -> float:
    """Standardised chance-corrected accuracy for the top k causes, SCA_k.

    SCA_k = (sum_j pi0_j s_j(k) - c_k) / (1 - c_k), where pi0 is the standard and c_k is the sum
    of its k largest values. With version 1's uniform standard, c_k = k/J'. SCA_k is undefined
    (NaN) when k >= J'.
    """
    s = hit_rates(d, k)
    w = np.full(len(s), 1.0 / len(s)) if standard is None else np.asarray(standard, dtype=float)
    if w.shape != s.shape or not np.isclose(w.sum(), 1.0):
        raise ValueError("the standard needs one value per cause with test deaths, summing to 1")
    c = np.sort(w)[::-1][:k].sum()
    if c >= 1.0 - 1e-12:
        return float("nan")
    return float((w @ s - c) / (1.0 - c))


def rr3(d: Deaths) -> float:
    """Rank-weighted credit: a death earns 1, 1/2 or 1/3 when its true cause is ranked first,
    second or third.

    The score is (mean_j wbar_j - c3) / (1 - c3), where wbar_j is the mean credit of cause j's
    test deaths and c3 = (1/J') sum_{r <= min(3, J')} 1/r is the credit earned by ranking the same
    three causes for every death.
    """
    jp = _in_play(d)
    rank = np.argmax(d.calls == d.truth[:, None], axis=1)
    found = (d.calls == d.truth[:, None]).any(axis=1)
    credit = np.where(found, 1.0 / (rank + 1), 0.0)
    wbar = np.array([credit[d.truth == j].mean() for j in jp])
    c3 = sum(1.0 / r for r in range(1, min(RANKS, len(jp)) + 1)) / len(jp)
    return float((wbar.mean() - c3) / (1.0 - c3))


def information_gain(d: Deaths, epsilon: float = 0.01) -> tuple[float, float]:
    """Information gain, and the proportion of deaths whose true cause was given probability 0.

    The gain is 1 - (1/J') sum_j mean_{i: y_i = j}[-log q~_i(j)] / log J', with
    q~ = (1 - eps) q + eps/J. Indeterminate probability lies on no cause, so it lowers q_i(y_i).
    Both values are NaN when the method gives no probabilities.
    """
    jp = _in_play(d)
    if d.probs is None:
        return float("nan"), float("nan")
    q = d.probs[np.arange(d.n), d.truth]
    loss = -np.log((1.0 - epsilon) * q + epsilon / d.J)
    per_cause = np.array([loss[d.truth == j].mean() for j in jp])
    return float(1.0 - per_cause.mean() / log(len(jp))), float((q == 0).mean())


def mean_ccc(d: Deaths, k: int = 1) -> float:
    """Murray et al.'s mean chance-corrected concordance, CCC(k) averaged over causes (a legacy
    metric).

    CCC_j(k) = (s_j(k) - k/N) / (1 - k/N), where N is the size of the cause list, as published.
    The mean is taken over the causes with test deaths. It equals SCA_k when every cause on the
    list has test deaths.
    """
    s = hit_rates(d, k)
    chance = k / d.J
    return float(((s - chance) / (1.0 - chance)).mean())
