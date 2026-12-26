"""Joint gain JG(m): how close a method's CSMF comes to the true CSMF in populations of m deaths,
measured against the best answer that uses no information about the deaths, at every scale
(population size) from one death to the whole population.

One draw at scale m is made as follows. A CSMF pi is drawn from Dirichlet(1) over the causes with
test deaths, and the reference causes of m deaths are drawn from pi. For each cause, that many of
its test deaths are resampled with replacement. The method's CSMF for these deaths is formed by its
declared rule, and its error is the total variation distance (TVD) from the true CSMF n/m, over
the J causes and the indeterminate fraction, whose true value is 0.

JG(m) = 1 - E[error] / E[reference error], a ratio of means. The reference error is exact
(``reference_error``). JG(1) is exact and equals SCA_1. For methods that give each death its own
output, the whole population needs no resampled deaths: only pi is drawn there.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, field
from math import inf, sqrt

import numpy as np

from .deaths import NO_CAUSE, Deaths
from .design import Design
from .reference import reference_error

RULES = ("counted", "summed", "joint")

#: The purposes that keep random streams apart. Each is part of its stream's key. Version 2's
#: realistic curve has purposes of its own, used in ``realistic.py``.
_JOINT_GAIN, _LEGACY, _JOINT_WHOLE, _RELATIVE = 0, 1, 2, 3
_REALISTIC, _REALISTIC_WHOLE = 4, 5

CsmfOf = Callable[[np.ndarray], np.ndarray]


def stream(seed: int, *key: int) -> np.random.Generator:
    """The random stream for one purpose, split, scale and batch. It does not depend on the number
    of threads or on the order in which methods are scored, so methods scored with the same seed
    share their draws."""
    return np.random.default_rng(np.random.SeedSequence(seed, spawn_key=key))


def scale_key(m: float) -> int:
    return 0 if m == inf else int(m)


def outputs(d: Deaths, rule: str) -> np.ndarray:
    """Each death's contribution to a CSMF, over the J causes and, in the last column, the
    indeterminate fraction.

    Under the counted rule a death contributes 1 to its top cause, or to the indeterminate column
    when it has no top cause. Under the summed rule it contributes its probabilities, and the rest
    of its probability is indeterminate.
    """
    out = np.zeros((d.n, d.J + 1))
    if rule == "counted":
        top = np.where(d.calls[:, 0] == NO_CAUSE, d.J, d.calls[:, 0])
        out[np.arange(d.n), top] = 1.0
    elif rule == "summed":
        if d.probs is None:
            raise ValueError("the summed rule needs per-death probabilities")
        out[:, : d.J] = d.probs
        out[:, d.J] = np.clip(1.0 - d.probs.sum(axis=1), 0.0, None)
    else:
        raise ValueError(f"per-death outputs exist for the counted and summed rules, not {rule!r}")
    return out


def tvd(a: np.ndarray, b: np.ndarray) -> np.ndarray:
    """Total variation distance between CSMFs, along the last axis."""
    return 0.5 * np.abs(np.asarray(a) - np.asarray(b)).sum(axis=-1)


def _as_csmf(v: np.ndarray, J: int) -> np.ndarray:
    v = np.asarray(v, dtype=float).ravel()
    if v.size == J:
        v = np.append(v, max(0.0, 1.0 - v.sum()))
    if v.size != J + 1 or not np.all(np.isfinite(v)) or v.min() < 0 or v.sum() > 1 + 1e-9:
        raise ValueError(
            f"a CSMF has J = {J} fractions (or J + 1 with the indeterminate fraction), each >= 0, "
            "summing to at most 1"
        )
    return v


@dataclass(frozen=True)
class Scale:
    """Joint gain at one scale. ``errors`` holds the error of each draw, for paired comparisons."""

    m: float
    gain: float
    se: float
    draws: int
    error: float
    reference: float
    exact: bool
    size: int | None = None
    errors: np.ndarray | None = field(default=None, repr=False, compare=False)

    def to_dict(self) -> dict:
        return {
            "m": "inf" if self.m == inf else int(self.m),
            "gain": self.gain,
            "se": self.se,
            "draws": self.draws,
            "error": self.error,
            "reference": self.reference,
            "exact": self.exact,
            "size": self.size,
        }


@dataclass(frozen=True)
class Curve:
    """The joint-gain curve under one CSMF rule."""

    rule: str
    scales: tuple[Scale, ...]

    @property
    def mean(self) -> float:
        """The mean joint gain over the scales, by which methods are ranked."""
        return float(np.mean([s.gain for s in self.scales]))

    @property
    def min(self) -> float:
        return float(min(s.gain for s in self.scales))

    @property
    def argmin(self) -> float:
        return min(self.scales, key=lambda s: s.gain).m

    def at(self, m: float) -> Scale:
        for s in self.scales:
            if s.m == m:
                return s
        raise KeyError(f"no scale {m}")

    def to_dict(self) -> dict:
        return {
            "rule": self.rule,
            "mean": self.mean,
            "min": self.min,
            "min_at": "inf" if self.argmin == inf else int(self.argmin),
            "scales": [s.to_dict() for s in self.scales],
        }


def _resample(rng: np.random.Generator, B: int, m: int, sizes: list[int], alpha: np.ndarray):
    """B populations of m deaths. Returns the deaths' counts by cause, from CSMFs drawn from
    Dirichlet(alpha), and for each cause the positions of the resampled deaths among its test
    deaths, in population order."""
    pi = rng.dirichlet(alpha, size=B)
    counts = rng.multinomial(m, pi)
    picks = [rng.integers(0, nj, size=int(counts[:, jj].sum())) for jj, nj in enumerate(sizes)]
    return counts, picks


def _until_precise(draw_batch, reference: float, design: Design, max_draws: int):
    """Add batches of per-draw errors until the standard error of JG is below the target."""
    batches: list[np.ndarray] = []
    b = 0
    while True:
        batches.append(draw_batch(b))
        b += 1
        e = np.concatenate(batches)
        se = float(e.std(ddof=1) / sqrt(len(e)) / reference)
        if (len(batches) >= 2 and se <= design.se_target) or len(e) >= max_draws:
            return e, se


def _exact_one(d: Deaths, play: np.ndarray) -> Scale:
    """The exact scale m = 1, where the CSMF of the one death is its top cause:
    E[error] = 1 - mean_j s_j(1) and E[reference] = 1 - 1/J'."""
    hit = d.calls[:, 0] == d.truth
    error = 1.0 - float(np.mean([hit[d.truth == j].mean() for j in play]))
    ref = reference_error(len(play), 1)
    return Scale(1, 1.0 - error / ref, 0.0, 0, error, ref, exact=True)


@dataclass(frozen=True)
class _Mix:
    """How a curve draws its populations' CSMFs, and the reference it is measured against.

    - ``alpha``: the Dirichlet parameters over the causes with test deaths.
    - ``reference_of(m)``: the reference answer's exact expected error at m deaths, with ``inf``
      for the whole population.
    - ``exact_one(d, play)``: the exact scale at one death.
    - ``purposes``: the stream purposes of the finite scales and of a joint method's whole
      population.
    - ``extra``: further parts of each stream's key (none for version 1).
    """

    alpha: np.ndarray
    reference_of: Callable[[float], float]
    exact_one: Callable[[Deaths, np.ndarray], Scale]
    purposes: tuple[int, int] = (_JOINT_GAIN, _JOINT_WHOLE)
    extra: tuple[int, ...] = ()


def joint_gain(
    d: Deaths,
    rule: str,
    seed: int,
    design: Design | None = None,
    split: int = 0,
    csmf_of: CsmfOf | None = None,
) -> Curve:
    """The joint-gain curve of a method under its declared CSMF rule.

    - ``rule``: "counted" tabulates each death's top cause, "summed" averages the deaths'
      probabilities, and "joint" means that the method estimates the CSMF of a set of deaths. The
      joint rule needs ``csmf_of``, which takes the positions of the deaths in ``d`` and returns
      their CSMF over the J causes, with the rest indeterminate.
    - ``seed`` and ``split``: each combination of split, scale and batch has its own random
      stream, so methods scored with the same seed and split are paired on common draws.

    For a joint method, the whole population is the test split resampled to the CSMF pi at the
    split's own size. This choice is provisional, and the size is reported.
    """
    jp = len(d.in_play)
    if jp < 2:
        raise ValueError(f"every score needs at least two causes with test deaths (got {jp})")
    mix = _Mix(np.ones(jp), lambda m: reference_error(jp, m), _exact_one)
    return _curve(d, rule, seed, design or Design(), split, csmf_of, mix)


def _curve(
    d: Deaths,
    rule: str,
    seed: int,
    design: Design,
    split: int,
    csmf_of: CsmfOf | None,
    mix: _Mix,
) -> Curve:
    """The joint-gain curve for populations whose CSMFs are drawn by ``mix``."""
    if rule not in RULES:
        raise ValueError(f"rule must be one of {RULES} (got {rule!r})")
    if rule == "joint" and csmf_of is None:
        raise ValueError("the joint rule needs csmf_of, which runs the method on a set of deaths")
    play = d.in_play
    jp = len(play)
    if jp < 2:
        raise ValueError(f"every score needs at least two causes with test deaths (got {jp})")
    gain_purpose, whole_purpose = mix.purposes
    members = [np.flatnonzero(d.truth == j) for j in play]
    sizes = [len(g) for g in members]
    per_death = None if rule == "joint" else outputs(d, rule)

    scales = []
    for m in design.scales:
        if m == 1:
            scales.append(mix.exact_one(d, play))
            continue
        if m == inf and per_death is not None:
            mbar = np.stack([per_death[g].mean(axis=0) for g in members])  # (J', J + 1)

            def batch(b, mbar=mbar):
                rng = stream(seed, gain_purpose, split, 0, b, *mix.extra)
                pi = rng.dirichlet(mix.alpha, size=design.batch)
                truth = np.zeros((design.batch, d.J + 1))
                truth[:, play] = pi
                return tvd(pi @ mbar, truth)

            ref = mix.reference_of(inf)
            e, se = _until_precise(batch, ref, design, design.max_draws)
            scales.append(Scale(m, 1 - e.mean() / ref, se, len(e), e.mean(), ref, False, None, e))
            continue

        size = d.n if m == inf else int(m)
        purpose = whole_purpose if m == inf else gain_purpose
        ref = mix.reference_of(size)
        if per_death is not None:

            def batch(b, size=size, purpose=purpose, m=m):
                rng = stream(seed, purpose, split, scale_key(m), b, *mix.extra)
                counts, picks = _resample(rng, design.batch, size, sizes, mix.alpha)
                est = np.zeros((design.batch, d.J + 1))
                for jj, g in enumerate(members):
                    rows = np.repeat(np.arange(design.batch), counts[:, jj])
                    tally = np.bincount(
                        rows * sizes[jj] + picks[jj], minlength=design.batch * sizes[jj]
                    )
                    est += tally.reshape(design.batch, sizes[jj]) @ per_death[g]
                truth = np.zeros((design.batch, d.J + 1))
                truth[:, play] = counts
                return tvd(est / size, truth / size)

            e, se = _until_precise(batch, ref, design, design.max_draws)
        else:

            def batch(b, size=size, purpose=purpose, m=m):
                rng = stream(seed, purpose, split, scale_key(m), b, *mix.extra)
                counts, picks = _resample(rng, design.joint_batch, size, sizes, mix.alpha)
                bounds = [np.concatenate(([0], np.cumsum(counts[:, jj]))) for jj in range(jp)]
                errs = np.empty(design.joint_batch)
                for r in range(design.joint_batch):
                    idx = np.concatenate(
                        [
                            members[jj][picks[jj][bounds[jj][r] : bounds[jj][r + 1]]]
                            for jj in range(jp)
                        ]
                    )
                    truth = np.zeros(d.J + 1)
                    truth[play] = counts[r] / size
                    errs[r] = tvd(_as_csmf(csmf_of(idx), d.J), truth)
                return errs

            e, se = _until_precise(batch, ref, design, design.joint_max_draws)
        scales.append(
            Scale(
                m,
                1 - e.mean() / ref,
                se,
                len(e),
                e.mean(),
                ref,
                False,
                size if m == inf else None,
                e,
            )
        )
    return Curve(rule, tuple(scales))
