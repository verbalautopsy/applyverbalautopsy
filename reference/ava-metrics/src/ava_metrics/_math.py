"""Special functions, written from their definitions so that numpy is the only dependency:

- the beta-binomial probabilities, used for the reference errors and intervals;
- the regularised incomplete beta function, by its continued fraction (DLMF 8.17.22);
- Student's t distribution and its quantiles, used for the interval for a difference between
  methods.
"""

from __future__ import annotations

from math import exp, fsum, lgamma, log

import numpy as np


def beta_binomial_pmf(m: int, a: float, b: float) -> np.ndarray:
    """P(N = n) for n = 0, ..., m, where N is beta-binomial with m trials and parameters a, b.

    P(0) is computed in logs, and each later probability from the ratio P(n + 1) / P(n). The
    result is normalised, so the probabilities sum to 1, to rounding error, for any m.
    """
    if m < 0 or a <= 0 or b <= 0:
        raise ValueError(f"beta-binomial needs m >= 0 and a, b > 0 (got m={m}, a={a}, b={b})")
    log_p0 = lgamma(m + b) + lgamma(a + b) - lgamma(m + a + b) - lgamma(b)
    if m == 0:
        return np.array([1.0])
    n = np.arange(m, dtype=float)
    ratio = (m - n) * (n + a) / ((n + 1) * (m - n - 1 + b))
    p = exp(log_p0) * np.concatenate(([1.0], np.cumprod(ratio)))
    return p / fsum(p)


def _beta_continued_fraction(a: float, b: float, x: float) -> float:
    """The continued fraction of the incomplete beta function, by the modified Lentz method."""
    tiny = 1e-300
    c, d = 1.0, 1.0 - (a + b) * x / (a + 1.0)
    d = 1.0 / (d if abs(d) > tiny else tiny)
    h = d
    for k in range(1, 1000):
        for numerator in (
            k * (b - k) * x / ((a + 2 * k - 1) * (a + 2 * k)),
            -(a + k) * (a + b + k) * x / ((a + 2 * k) * (a + 2 * k + 1)),
        ):
            d = 1.0 + numerator * d
            d = 1.0 / (d if abs(d) > tiny else tiny)
            c = 1.0 + numerator / c
            c = c if abs(c) > tiny else tiny
            h *= d * c
        if abs(d * c - 1.0) < 1e-15:
            return h
    raise ArithmeticError(f"incomplete beta did not converge (a={a}, b={b}, x={x})")


def betainc(a: float, b: float, x: float) -> float:
    """The regularised incomplete beta function I_x(a, b)."""
    if not 0.0 <= x <= 1.0:
        raise ValueError(f"betainc needs 0 <= x <= 1 (got {x})")
    if x in (0.0, 1.0):
        return x
    front = exp(lgamma(a + b) - lgamma(a) - lgamma(b) + a * log(x) + b * log(1.0 - x))
    if x < (a + 1.0) / (a + b + 2.0):
        return front * _beta_continued_fraction(a, b, x) / a
    return 1.0 - front * _beta_continued_fraction(b, a, 1.0 - x) / b


def t_cdf(t: float, df: float) -> float:
    """P(T <= t) for Student's t with df degrees of freedom."""
    tail = 0.5 * betainc(df / 2.0, 0.5, df / (df + t * t))
    return 1.0 - tail if t > 0 else tail


def t_quantile(p: float, df: float) -> float:
    """The p quantile of Student's t with df degrees of freedom, by bisection on t_cdf."""
    if not 0.0 < p < 1.0:
        raise ValueError(f"t_quantile needs 0 < p < 1 (got {p})")
    if p < 0.5:
        return -t_quantile(1.0 - p, df)
    lo, hi = 0.0, 1.0
    while t_cdf(hi, df) < p:
        lo, hi = hi, 2.0 * hi
    for _ in range(200):
        mid = 0.5 * (lo + hi)
        lo, hi = (mid, hi) if t_cdf(mid, df) < p else (lo, mid)
        if hi - lo < 1e-13 * max(1.0, hi):
            break
    return 0.5 * (lo + hi)
