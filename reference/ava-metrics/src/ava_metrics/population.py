"""Other population-level measures: interval gain and coverage, relative-error gain and the tree
error. Also the legacy CSMF accuracy, as published."""

from __future__ import annotations

import numpy as np

from .deaths import Deaths
from .design import Design
from .joint import _LEGACY, _RELATIVE, _resample, outputs, stream, tvd
from .reference import chance_csmf_accuracy, interval_score, reference_interval_score

FLAXMAN_CHANCE = 0.632


def interval_gain(lo, hi, truth, jp: int, n: int | None = None, level: float = 0.95) -> dict:
    """Interval gain and coverage of a method's CSMF intervals.

    ``lo``, ``hi`` and ``truth`` are arrays of shape (draws, J'): the ends of the method's
    intervals and the true CSMFs, for the causes with test deaths. The gain is
    1 - E[sum_j S_j] / E[sum_j S_j(reference)], where S_j is the interval score and the reference
    intervals are the design's quantiles for J' causes, for ``n`` deaths or, when ``n`` is None,
    in the whole-population limit. Coverage is reported for each cause and overall, beside the
    nominal level.
    """
    lo, hi, truth = (np.atleast_2d(np.asarray(v, dtype=float)) for v in (lo, hi, truth))
    if not lo.shape == hi.shape == truth.shape or lo.shape[1] != jp:
        raise ValueError("lo, hi and truth must be (draws, J') arrays of the same shape")
    score = interval_score(lo, hi, truth, level).sum(axis=1).mean()
    inside = (truth >= lo) & (truth <= hi)
    return {
        "gain": float(1.0 - score / reference_interval_score(jp, n, level)),
        "coverage": float(inside.mean()),
        "coverage_by_cause": inside.mean(axis=0).tolist(),
        "level": level,
    }


def srae(truth, estimate, n: int) -> np.ndarray:
    """Smoothed relative absolute error (sRAE), along the last axis, whose entries are the causes
    with test deaths.

    sRAE = (1/J') sum_j |x~_j - t~_j| / t~_j, with x~ = (x + e)/(1 + J' e) and e = 1/(2n), for
    the true CSMF t and the estimate x. It is not symmetric. The truth comes first, as in every
    measure here.
    """
    truth, est = np.asarray(truth, dtype=float), np.asarray(estimate, dtype=float)
    jp, eps = truth.shape[-1], 1.0 / (2 * n)
    est_s, truth_s = (est + eps) / (1.0 + jp * eps), (truth + eps) / (1.0 + jp * eps)
    return (np.abs(est_s - truth_s) / truth_s).mean(axis=-1)


def relative_error_gain(
    d: Deaths, rule: str, seed: int, design: Design | None = None, split: int = 0
) -> float:
    """Relative-error gain for the whole population, for the counted and summed rules:
    1 - E sRAE(method) / E sRAE(uniform)."""
    design = design or Design()
    play = d.in_play
    jp = len(play)
    per_death = outputs(d, rule)
    mbar = np.stack([per_death[d.truth == j].mean(axis=0) for j in play])[:, play]
    rng = stream(seed, _RELATIVE, split, 0, 0)
    pi = rng.dirichlet(np.ones(jp), size=max(design.batch, 20_000))
    method = srae(pi, pi @ mbar, d.n).mean()
    uniform = srae(pi, np.full(jp, 1.0 / jp), d.n).mean()
    return float(1.0 - method / uniform)


def tree_error(truth, estimate, groups) -> np.ndarray:
    """The tree error, (TVD over broad groups + TVD over causes) / 2, along the last axis.

    ``groups`` gives each column's broad group as an integer. The indeterminate fraction, if
    present, should be a group of its own. The tree error is the earth mover's distance on the
    two-level tree with unit branches, divided by 4. The truth comes first.
    """
    truth, est, groups = np.asarray(truth, float), np.asarray(estimate, float), np.asarray(groups)
    labels = np.unique(groups)
    collapse = (groups[:, None] == labels[None, :]).astype(float)
    return 0.5 * (tvd(est @ collapse, truth @ collapse) + tvd(est, truth))


def csmf_accuracy(truth, estimate) -> np.ndarray:
    """Murray et al.'s CSMF accuracy (a legacy metric), along the last axis.

    CSMF accuracy = 1 - sum|est - truth| / (2 (1 - min truth)), where the minimum is taken over the
    whole cause list given, as published. It is not symmetric: the truth comes first."""
    truth, est = np.asarray(truth, float), np.asarray(estimate, float)
    return 1.0 - np.abs(est - truth).sum(axis=-1) / (2.0 * (1.0 - truth.min(axis=-1)))


def legacy_csmf_accuracy(
    d: Deaths,
    rule: str,
    seed: int,
    design: Design | None = None,
    split: int = 0,
    indeterminate: str = "redistribute",
) -> dict:
    """Legacy CSMF accuracy by Murray et al.'s protocol, with Flaxman et al.'s chance correction.

    The test deaths are resampled with replacement, at the split's own size, to CSMFs drawn from
    Dirichlet(1). The method's CSMF, counted or summed, is compared with the resampled true CSMF
    over the J causes. ``indeterminate`` sets how the indeterminate fraction is handled:
    "redistribute" rescales the CSMF over the causes, as published results usually do, and
    "error" leaves it out, so that it counts against the method. The result records which was
    used.

    Returns the median and the mean over draws, the draws themselves, and the median corrected for
    chance in two ways: with Flaxman et al.'s constant 0.632, and with the design's exact chance
    level for J' causes, which is returned as well.
    """
    design = design or Design()
    if indeterminate not in ("redistribute", "error"):
        raise ValueError("indeterminate must be 'redistribute' or 'error'")
    play = d.in_play
    members = [np.flatnonzero(d.truth == j) for j in play]
    sizes = [len(g) for g in members]
    per_death = outputs(d, rule)[:, : d.J]
    B = design.legacy_draws
    rng = stream(seed, _LEGACY, split, d.n, 0)
    counts, picks = _resample(rng, B, d.n, sizes, np.ones(len(sizes)))
    est = np.zeros((B, d.J))
    for jj, g in enumerate(members):
        rows = np.repeat(np.arange(B), counts[:, jj])
        tally = np.bincount(rows * sizes[jj] + picks[jj], minlength=B * sizes[jj])
        est += tally.reshape(B, sizes[jj]) @ per_death[g]
    est /= d.n
    if indeterminate == "redistribute":
        total = est.sum(axis=1, keepdims=True)
        est = np.divide(est, total, out=np.zeros_like(est), where=total > 0)
    truth = np.zeros((B, d.J))
    truth[:, play] = counts / d.n
    acc = csmf_accuracy(truth, est)
    median = float(np.median(acc))
    chance = chance_csmf_accuracy(len(play))
    return {
        "median": median,
        "mean": float(acc.mean()),
        "draws": acc,
        "indeterminate": indeterminate,
        "flaxman": (median - FLAXMAN_CHANCE) / (1.0 - FLAXMAN_CHANCE),
        "chance_exact": chance,
        "chance_corrected_exact": (median - chance) / (1.0 - chance),
    }


__all__ = [
    "FLAXMAN_CHANCE",
    "csmf_accuracy",
    "interval_gain",
    "legacy_csmf_accuracy",
    "relative_error_gain",
    "srae",
    "tree_error",
]
