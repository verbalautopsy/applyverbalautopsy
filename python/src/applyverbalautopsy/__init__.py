"""AVA ("apply verbal autopsy"): accuracy measures for verbal autopsy (VA) methods.

AVA assigns causes of death from VA interviews. It is in development at
https://verbalautopsy.org. This first, small release provides the two accuracy measures in
standard use for VA methods (Murray et al. 2011, Population Health Metrics 9:28, with the
erratum of 2014, 12:7):

- ``csmf_accuracy`` compares an estimated cause-specific mortality fraction (CSMF) with the
  true one;
- ``concordance`` gives the chance-corrected concordance (CCC) of the cause assigned to each
  death with its true cause, for each cause and as their mean;
- ``csmf`` tallies the causes assigned to deaths into fractions.

Both measures depend on the cause list, not only on the deaths. By default the cause list is
every cause in either input; pass ``causes=[...]`` when the study's list has causes that appear
in neither.
"""

from __future__ import annotations

import math
from collections import Counter
from collections.abc import Hashable, Iterable, Mapping, Sequence
from dataclasses import dataclass

__version__ = "0.0.1"
__all__ = ["Concordance", "__version__", "concordance", "csmf", "csmf_accuracy"]


def csmf(causes: Iterable[Hashable]) -> dict[Hashable, float]:
    """The fraction of deaths assigned to each cause. An empty list gives an empty dict."""
    counts = Counter(causes)
    deaths = sum(counts.values())
    return {cause: n / deaths for cause, n in counts.items()}


def csmf_accuracy(
    truth: Mapping[Hashable, float],
    estimate: Mapping[Hashable, float],
    causes: Iterable[Hashable] | None = None,
) -> float:
    """CSMF accuracy (Murray et al. 2011, p. 7).

    ``1 - sum_j |estimate_j - truth_j| / (2 (1 - min_j truth_j))``, where ``j`` runs over the
    cause list. The denominator is the largest possible error: every death put on the cause with
    the smallest true fraction. The result runs from 0 (that worst case) to 1 (a perfect
    estimate).

    Each input may hold fractions or death counts; each is divided by its own total. A cause
    missing from one input counts as zero there. ``causes``, if given, must contain every cause
    in either input; otherwise the cause list is every cause in either input.
    """
    t = _fractions(truth, "truth")
    e = _fractions(estimate, "estimate")
    cause_list = _cause_list(causes, list(truth) + list(estimate))
    if len(cause_list) < 2:
        raise ValueError(
            f"the cause list has {len(cause_list)} cause(s); CSMF accuracy needs at least two"
        )
    error = sum(abs(e.get(c, 0.0) - t.get(c, 0.0)) for c in cause_list)
    smallest = min(t.get(c, 0.0) for c in cause_list)
    # With two or more causes the smallest true fraction is at most 1/2, so the denominator is
    # at least 1.
    return 1.0 - error / (2.0 * (1.0 - smallest))


@dataclass(frozen=True)
class Concordance:
    """Chance-corrected concordance, for each cause and overall.

    ``by_cause``: CCC for each cause with at least one true death, ``(s_j - 1/J) / (1 - 1/J)``,
    where ``s_j`` is the share of cause ``j``'s deaths that were assigned to ``j``.
    ``mean``: the mean of ``by_cause``, each cause weighted equally (Murray et al. 2011, p. 6).
    ``causes``: J, the number of causes in the cause list; random assignment scores 1/J.
    """

    by_cause: dict[Hashable, float]
    mean: float
    causes: int


def concordance(
    truth: Sequence[Hashable],
    assigned: Sequence[Hashable],
    causes: Iterable[Hashable] | None = None,
) -> Concordance:
    """Chance-corrected concordance (Murray et al. 2011, p. 5, as corrected by the erratum).

    ``truth[i]`` and ``assigned[i]`` are the true and assigned causes of death ``i``. For each
    cause ``j`` with true deaths, ``CCC_j = (TP_j / (TP_j + FN_j) - 1/J) / (1 - 1/J)``. CCC is 1
    when every death of the cause is assigned correctly, 0 at the level of random assignment, and
    at least ``-1/(J-1)``. ``causes``, if given, must contain every cause in either input;
    otherwise the cause list is every cause in either input.
    """
    if len(truth) != len(assigned):
        raise ValueError(
            f"{len(truth)} true causes but {len(assigned)} assigned causes; "
            "there must be one of each per death"
        )
    if len(truth) == 0:
        raise ValueError("no deaths were given")
    cause_list = _cause_list(causes, list(truth) + list(assigned))
    j = len(cause_list)
    if j < 2:
        raise ValueError(f"the cause list has {j} cause(s); concordance needs at least two")
    deaths: Counter[Hashable] = Counter(truth)
    correct: Counter[Hashable] = Counter(t for t, a in zip(truth, assigned) if t == a)
    chance = 1.0 / j
    by_cause = {c: (correct[c] / n - chance) / (1.0 - chance) for c, n in deaths.items()}
    return Concordance(by_cause=by_cause, mean=sum(by_cause.values()) / len(by_cause), causes=j)


def _fractions(values: Mapping[Hashable, float], name: str) -> dict[Hashable, float]:
    total = 0.0
    for cause, value in values.items():
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise TypeError(f"cause {cause!r}: {value!r} is not a number")
        if not math.isfinite(value) or value < 0:
            raise ValueError(
                f"cause {cause!r}: {value!r} is not a non-negative, finite fraction or count"
            )
        total += value
    if not (total > 0 and math.isfinite(total)):
        raise ValueError(f"the {name} fractions or counts must add up to a positive, finite total")
    return {cause: value / total for cause, value in values.items()}


def _cause_list(causes: Iterable[Hashable] | None, seen: list[Hashable]) -> set[Hashable]:
    if causes is None:
        return set(seen)
    cause_list = set(causes)
    for cause in seen:
        if cause not in cause_list:
            raise ValueError(f"cause {cause!r} is not in the cause list")
    return cause_list
