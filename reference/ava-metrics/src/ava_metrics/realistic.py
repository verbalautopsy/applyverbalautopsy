"""Version 2's realistic design (ava-metrics/2).

The module makes the expected CSMF pi0 ready for a test split, as the centre c. For populations
whose CSMFs are drawn from Dirichlet(kappa c), it computes exactly the best answer that uses no
information about the deaths. On those populations it computes the realistic joint-gain curve
JG_R, whose whole-population value is R, the population accuracy at realistic CSMFs.

The expected total variation distance (TVD) of a constant answer q separates by cause,
E TVD(q, pi) = 1/2 sum_j E|q_j - pi_j|, and each cause's fraction has a known marginal
distribution: BetaBinomial(m, kappa c_j, kappa (1 - c_j)) / m for m deaths, and
Beta(kappa c_j, kappa (1 - c_j)) for the whole population.

For m deaths, each term is convex and piecewise linear in q_j, with slope 2 F_j(k/m) - 1 on
[k/m, (k + 1)/m]. Under sum q_j = 1, the minimum takes the m smallest slopes over all causes, each
a step of 1/m, so the best answer is a lattice point. Tied slopes are taken in cause order, then
in step order.

For the whole population, q_j = F_j^-1(tau), with one tau for every cause, set so that the q_j
sum to 1. For X ~ Beta(a, b) with mean mu, E|q - X| = q (2 F(q) - 1) + mu - 2 mu I_q(a + 1, b).

A fixed CSMF may take the best answer's place as R's reference (``given`` here, ``reference`` in
the packages). R measured against it is not an ava-metrics/2 score. The populations are drawn
from numpy's random streams, not the engine's, so simulated values agree with the engine only
statistically. The exact parts agree to rounding error.
"""

from __future__ import annotations

import dataclasses
import hashlib
import struct
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from math import fsum, inf

import numpy as np

from ._math import beta_binomial_pmf, betainc
from .deaths import Deaths
from .design import Design
from .individual import hit_rates, sca
from .joint import (
    _REALISTIC,
    _REALISTIC_WHOLE,
    CsmfOf,
    Curve,
    Scale,
    _as_csmf,
    _curve,
    _Mix,
    outputs,
    tvd,
)

METRIC_SET_2 = "ava-metrics/2"

#: The floor: a cause with test deaths whose value in pi0 is below it is raised to it.
FLOOR = 1e-4

#: Version 2's concentration kappa. With kappa = 30, CSMFs drawn from Dirichlet(kappa pi0) differ
#: from pi0, in TVD, by about as much as the CSMFs of real test sets of adult deaths differ from
#: WHO's estimates for their settings. Estimates of kappa ranged from about 17 to 40.
KAPPA = 30.0

#: The other values of kappa at which R is reported, for sensitivity. They bracket the estimates
#: for adult deaths.
SENSITIVITY: tuple[float, ...] = (10.0, 100.0)


def _given(d: Deaths, mix: Mapping[str, float], what: str) -> np.ndarray:
    """Values given by cause ID for every cause on the method's list (pi0 or a reference), as an
    array in the list's order, after the checks that all such values need."""
    index = {c: k for k, c in enumerate(d.causes)}
    given = np.full(d.J, np.nan)
    for cause, value in dict(mix).items():
        if cause not in index:
            raise ValueError(f"{what}'s cause {cause!r} is not on the cause list")
        v = float(value)
        if not (np.isfinite(v) and v >= 0.0):
            raise ValueError(f"{what}'s value for {cause!r} ({v}) must be finite and >= 0")
        given[index[cause]] = v
    missing = np.flatnonzero(np.isnan(given))
    if missing.size:
        raise ValueError(
            f"{what} for the cause {d.causes[missing[0]]!r} is missing: "
            f"{what} gives every cause on the list"
        )
    if len(d.in_play) < 2:
        raise ValueError(
            f"every score needs at least two causes with test deaths (got {len(d.in_play)})"
        )
    if fsum(given) <= 0.0:
        raise ValueError(f"{what} sums to 0")
    if np.all(given[d.in_play] == 0.0):
        raise ValueError(f"{what} is 0 on every cause with test deaths")
    return given


def _checksum(causes: Sequence[str], given: np.ndarray) -> str:
    """SHA-256 of the values as given: the cause IDs in the list's order joined by the unit
    separator (0x1F), then each value as a 64-bit little-endian float."""
    h = hashlib.sha256("\x1f".join(causes).encode())
    for v in given:
        h.update(struct.pack("<d", float(v)))
    return h.hexdigest()


def _out_of_play(d: Deaths, full: np.ndarray) -> float:
    keep = np.zeros(d.J, dtype=bool)
    keep[d.in_play] = True
    return fsum(full[~keep])


@dataclass(frozen=True)
class Centre:
    """pi0 made ready for one test split. The values are normalised over the cause list, and
    those of the causes with test deaths are raised to the floor where they fall below it. Only
    the causes with test deaths are kept, and they are normalised again."""

    label: str
    checksum: str
    causes: tuple[str, ...]
    shares: np.ndarray
    dropped: float
    raised: tuple[str, ...]
    floor: float

    @classmethod
    def new(
        cls, d: Deaths, pi0: Mapping[str, float], label: str = "", floor: float = FLOOR
    ) -> Centre:
        """pi0 for the deaths ``d``. ``pi0`` gives a value, by cause ID, for every cause on the
        method's list."""
        given = _given(d, pi0, "pi0")
        play = d.in_play
        if not (floor > 0.0 and floor * len(play) < 1.0):
            raise ValueError(f"the floor {floor} must be > 0 and below 1/J' (J' = {len(play)})")
        full = given / fsum(given)
        kept = np.maximum(full[play], floor)
        return cls(
            label=label,
            checksum=_checksum(d.causes, given),
            causes=tuple(d.causes[k] for k in play),
            shares=kept / fsum(kept),
            dropped=_out_of_play(d, full),
            raised=tuple(d.causes[k] for k in play if full[k] < floor),
            floor=floor,
        )


@dataclass(frozen=True)
class Reference:
    """A fixed CSMF to use as R's reference, in place of the best answer that uses no information
    about the deaths. It is made ready as pi0 is, but without a floor."""

    label: str
    checksum: str
    causes: tuple[str, ...]
    shares: np.ndarray
    dropped: float

    @classmethod
    def new(cls, d: Deaths, values: Mapping[str, float], label: str = "") -> Reference:
        """The reference for the deaths ``d``. ``values`` gives a value, by cause ID, for every
        cause on the list."""
        given = _given(d, values, "the reference")
        play = d.in_play
        full = given / fsum(given)
        return cls(
            label=label,
            checksum=_checksum(d.causes, given),
            causes=tuple(d.causes[k] for k in play),
            shares=full[play] / fsum(full[play]),
            dropped=_out_of_play(d, full),
        )


def _check(c: np.ndarray, kappa: float, m: float) -> None:
    if len(c) < 2:
        raise ValueError(f"every score needs at least two causes with test deaths (got {len(c)})")
    if not (np.isfinite(kappa) and kappa > 0.0):
        raise ValueError(f"kappa = {kappa} must be finite and > 0")
    if np.any(~np.isfinite(c) | (c <= 0.0) | (c >= 1.0)):
        raise ValueError("every share of the centre must lie strictly between 0 and 1")
    if abs(fsum(c) - 1.0) > 1e-9:
        raise ValueError("the centre must sum to 1")
    if not m >= 1:
        raise ValueError("a population has at least one death")


def _beta_quantile(p: float, a: float, b: float) -> float:
    """The p quantile of Beta(a, b), by bisection on the regularised incomplete beta function."""
    if p <= 0.0:
        return 0.0
    if p >= 1.0:
        return 1.0
    lo, hi = 0.0, 1.0
    for _ in range(200):
        mid = 0.5 * (lo + hi)
        if mid <= lo or mid >= hi:
            break
        if betainc(a, b, mid) < p:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


def _beta_abs_deviation(q: float, a: float, b: float) -> float:
    """E|q - X| for X ~ Beta(a, b)."""
    mu = a / (a + b)
    below = 0.0 if q <= 0.0 else 1.0 if q >= 1.0 else betainc(a, b, q)
    partial = 0.0 if q <= 0.0 else 1.0 if q >= 1.0 else betainc(a + 1.0, b, q)
    return q * (2.0 * below - 1.0) + mu - 2.0 * mu * partial


def expected_error(answer: Sequence[float], c: Sequence[float], kappa: float, m: float) -> float:
    """The exact expected TVD between the constant ``answer`` and the true CSMF, for populations
    of m deaths whose CSMFs are drawn from Dirichlet(kappa c). ``inf`` stands for the whole
    population."""
    c = np.asarray(c, dtype=float)
    q = np.asarray(answer, dtype=float)
    _check(c, kappa, m)
    if q.shape != c.shape:
        raise ValueError(f"the answer needs {len(c)} values, one per cause with test deaths")
    terms = []
    for qj, cj in zip(q, c, strict=True):
        a, b = kappa * cj, kappa * (1.0 - cj)
        if m == inf:
            terms.append(_beta_abs_deviation(float(qj), a, b))
        else:
            m = int(m)
            pmf = beta_binomial_pmf(m, a, b)
            terms.append(fsum(pmf * np.abs(qj - np.arange(m + 1) / m)))
    return 0.5 * fsum(terms)


def best_constant_exact(c: Sequence[float], kappa: float, m: float) -> tuple[np.ndarray, float]:
    """The best constant answer, and its expected TVD, for populations of m deaths whose CSMFs are
    drawn from Dirichlet(kappa c). Both are exact. ``inf`` stands for the whole population."""
    c = np.asarray(c, dtype=float)
    _check(c, kappa, m)
    if m == inf:

        def quantiles(tau: float) -> list[float]:
            return [_beta_quantile(tau, kappa * x, kappa * (1 - x)) for x in c]

        lo, hi = 0.0, 1.0
        for _ in range(100):
            mid = 0.5 * (lo + hi)
            if sum(quantiles(mid)) < 1.0:
                lo = mid
            else:
                hi = mid
        q = np.array(quantiles(0.5 * (lo + hi)))
        q /= q.sum()
    else:
        m = int(m)
        steps = []
        for j, x in enumerate(c):
            cdf = np.cumsum(beta_binomial_pmf(m, kappa * x, kappa * (1 - x)))[:m]
            steps += [(2.0 * f - 1.0, j, k) for k, f in enumerate(cdf)]
        steps.sort()
        counts = np.zeros(len(c))
        for _, j, _ in steps[:m]:
            counts[j] += 1
        q = counts / m
    return q, expected_error(q, c, kappa, m)


def _kappa_key(kappa: float) -> int:
    """The bits of kappa, used as part of a stream's key, so each value of kappa has its own
    streams."""
    return struct.unpack("<Q", struct.pack("<d", float(kappa)))[0]


def _same_causes(d: Deaths, made: Centre | Reference, what: str) -> None:
    if made.causes != tuple(d.causes[k] for k in d.in_play):
        raise ValueError(
            f"{what} was made ready for other test deaths: its causes with test deaths are not "
            "these deaths'"
        )


def realistic_gain(
    d: Deaths,
    rule: str,
    seed: int,
    c: Centre,
    kappa: float = KAPPA,
    design: Design | None = None,
    split: int = 0,
    given: Reference | None = None,
    csmf_of: CsmfOf | None = None,
) -> Curve:
    """The realistic joint-gain curve JG_R. It is version 1's curve with each population's CSMF
    drawn from Dirichlet(kappa c), measured against the exact best answer that uses no information
    about the deaths, or against the reference ``given``. JG_R(1) is exact; without ``given`` it
    equals SCA_1 with c as the standard."""
    _same_causes(d, c, "pi0")
    if given is not None:
        _same_causes(d, given, "the reference")
    if not (np.isfinite(kappa) and kappa > 0.0):
        raise ValueError(f"kappa = {kappa} must be finite and > 0")
    shares = c.shares
    cache: dict[float, float] = {}

    def reference_of(m: float) -> float:
        if m not in cache:
            if given is None:
                cache[m] = best_constant_exact(shares, kappa, m)[1]
            else:
                cache[m] = expected_error(given.shares, shares, kappa, m)
        return cache[m]

    def exact_one(d: Deaths, play: np.ndarray) -> Scale:
        # One death's cause is drawn from c: an answer q errs with probability 1 - sum c_j q_j.
        error = 1.0 - fsum(shares * hit_rates(d, 1))
        if given is None:
            ref = 1.0 - float(shares.max())
        else:
            ref = 1.0 - fsum(shares * given.shares)
        return Scale(1, 1.0 - error / ref, 0.0, 0, error, ref, exact=True)

    mix = _Mix(
        kappa * shares,
        reference_of,
        exact_one,
        purposes=(_REALISTIC, _REALISTIC_WHOLE),
        extra=(_kappa_key(kappa),),
    )
    return _curve(d, rule, seed, design or Design(), split, csmf_of, mix)


def sensitivity(
    d: Deaths,
    rule: str,
    seed: int,
    c: Centre,
    kappas: Sequence[float] = SENSITIVITY,
    design: Design | None = None,
    split: int = 0,
    given: Reference | None = None,
    csmf_of: CsmfOf | None = None,
) -> list[tuple[float, Scale]]:
    """R at each value of kappa in ``kappas``. Only the whole population is computed."""
    whole = dataclasses.replace(design or Design(), scales=(inf,))
    return [
        (k, realistic_gain(d, rule, seed, c, k, whole, split, given, csmf_of).at(inf))
        for k in kappas
    ]


def own_mix(
    d: Deaths,
    rule: str,
    c: Centre,
    kappa: float = KAPPA,
    given: Reference | None = None,
    csmf_of: CsmfOf | None = None,
) -> dict[str, float]:
    """The TVD between the test deaths' own CSMF and each of these: the method's CSMF, pi0, the
    best answer for the whole population that uses no information about the deaths, and the
    reference ``given`` when there is one."""
    _same_causes(d, c, "pi0")
    if given is not None:
        _same_causes(d, given, "the reference")
    own = np.bincount(d.truth, minlength=d.J + 1) / d.n
    if rule == "joint":
        if csmf_of is None:
            raise ValueError(
                "the joint rule needs csmf_of, which runs the method on a set of deaths"
            )
        estimate = _as_csmf(csmf_of(np.arange(d.n)), d.J)
    else:
        estimate = outputs(d, rule).mean(axis=0)

    def embed(shares: np.ndarray) -> np.ndarray:
        v = np.zeros(d.J + 1)
        v[d.in_play] = shares
        return v

    best, _ = best_constant_exact(c.shares, kappa, inf)
    out = {
        "method": float(tvd(estimate, own)),
        "centre": float(tvd(embed(c.shares), own)),
        "best": float(tvd(embed(best), own)),
    }
    if given is not None:
        out["reference"] = float(tvd(embed(given.shares), own))
    return out


def r_observed(units: Sequence[Mapping[str, float]]) -> float:
    """R on real CSMFs: 1 - sum_u method_u / sum_u best_u, over units u that each hold the TVDs
    from ``own_mix``. When every unit carries the given reference's TVD, it takes the place of
    best_u."""
    if not units:
        raise ValueError("R on real CSMFs needs at least one unit")
    given = [u.get("reference") is not None for u in units]
    if any(given) and not all(given):
        raise ValueError("R on real CSMFs needs the same reference in every unit")
    key = "reference" if all(given) else "best"
    against = fsum(u[key] for u in units)
    if against <= 0.0:
        raise ValueError("R on real CSMFs is undefined: the reference is exact in every unit")
    return 1.0 - fsum(u["method"] for u in units) / against


def individual(d: Deaths) -> float:
    """I, individual accuracy: the mean of SCA_k with the uniform standard, for k = 1 to
    min(3, J' - 1)."""
    jp = len(d.in_play)
    if jp < 2:
        raise ValueError(f"every score needs at least two causes with test deaths (got {jp})")
    return float(np.mean([sca(d, k) for k in range(1, min(3, jp - 1) + 1)]))


def summary_gain(i: float, p: float, r: float) -> float:
    """S, the summary: the geometric mean of I, P and R, with each set to 0 when it is 0 or below.
    S is NaN when any of the three is NaN."""
    if any(np.isnan(x) for x in (i, p, r)):
        return float("nan")
    return (max(i, 0.0) * max(p, 0.0) * max(r, 0.0)) ** (1.0 / 3.0)


__all__ = [
    "FLOOR",
    "KAPPA",
    "METRIC_SET_2",
    "SENSITIVITY",
    "Centre",
    "Reference",
    "best_constant_exact",
    "expected_error",
    "individual",
    "own_mix",
    "r_observed",
    "realistic_gain",
    "sensitivity",
    "summary_gain",
]
