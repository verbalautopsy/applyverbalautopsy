"""Scoring a method on one test split in one call. The result holds the main scores (``headline``),
the curve, the diagnostics and the legacy metrics, with what is needed to reproduce them."""

from __future__ import annotations

import csv
import io
import json
from dataclasses import dataclass, field
from importlib.metadata import PackageNotFoundError, version
from math import inf

import numpy as np

from .deaths import NO_CAUSE, Deaths
from .design import METRIC_SET, Design
from .diagnostics import home_composition, quantity_allocation
from .individual import information_gain, mean_ccc, rr3, sca
from .joint import CsmfOf, Curve, joint_gain
from .population import legacy_csmf_accuracy, relative_error_gain
from .reference import uniform_error

try:
    __version__ = version("ava-metrics")
except PackageNotFoundError:  # running from a source tree
    __version__ = "0+unknown"

#: Information gain is flagged when more than this proportion of deaths give their true cause
#: probability 0, because the score then mostly reflects its floor, epsilon.
ZERO_PROBABILITY_FLAG = 0.05


@dataclass(frozen=True)
class Result:
    """Everything one scoring run produced. ``to_json`` keeps all of it except the arrays of
    per-draw values, and ``headline_row`` gives one flat row for tables."""

    method: str
    rule: str
    seed: int
    split: int
    design: Design
    checksum: str
    causes: int
    causes_in_play: int
    deaths: int
    deaths_by_cause: dict[str, int]
    headline: dict[str, float]
    curve: Curve
    indeterminate: dict[str, float]
    diagnostics: dict = field(default_factory=dict)
    legacy: dict = field(default_factory=dict)

    @property
    def flags(self) -> list[str]:
        out = []
        if self.causes_in_play < self.causes:
            out.append(
                f"only {self.causes_in_play} of {self.causes} causes have test deaths: the uniform"
                f" answer over all {self.causes} scores {self.headline['handicap']:.3f} in mean"
                " joint gain (the handicap from absent causes)"
            )
        zero = self.indeterminate["true_cause_zero_probability"]
        if zero > ZERO_PROBABILITY_FLAG:  # False for NaN (no probabilities)
            out.append(
                f"{zero:.0%} of deaths give their true cause probability 0: information gain"
                f" mostly reflects its floor (epsilon = {self.design.epsilon})"
            )
        if not self.design.is_standard:
            out.append("the design is not version 1's: these are not ava-metrics/1 scores")
        return out

    def to_dict(self) -> dict:
        legacy = {k: v for k, v in self.legacy.items() if k != "csmf_accuracy_draws"}
        return {
            "metric_set": METRIC_SET,
            "package_version": __version__,
            "method": self.method,
            "rule": self.rule,
            "seed": self.seed,
            "split": self.split,
            "design": self.design.to_dict(),
            "data_checksum": self.checksum,
            "causes": self.causes,
            "causes_in_play": self.causes_in_play,
            "deaths": self.deaths,
            "deaths_by_cause": self.deaths_by_cause,
            "flags": self.flags,
            "headline": self.headline,
            "curve": self.curve.to_dict(),
            "indeterminate": self.indeterminate,
            "diagnostics": self.diagnostics,
            "legacy": legacy,
        }

    def to_json(self, **kwargs) -> str:
        return json.dumps(self.to_dict(), default=_plain, **kwargs)

    def headline_row(self) -> dict:
        """One flat row with the identifiers, the ``headline`` scores, the curve and the legacy
        numbers."""
        row = {"method": self.method, "rule": self.rule, "split": self.split, "seed": self.seed}
        row.update(self.headline)
        for s in self.curve.scales:
            row[f"jg_{'inf' if s.m == inf else int(s.m)}"] = s.gain
        row.update({f"indeterminate_{k}": v for k, v in self.indeterminate.items()})
        row.update({k: v for k, v in self.legacy.items() if np.isscalar(v)})
        row.update(
            {"causes": self.causes, "causes_in_play": self.causes_in_play, "deaths": self.deaths}
        )
        row.update({"metric_set": METRIC_SET, "data_checksum": self.checksum})
        return row


def _scale_name(m: float) -> str:
    return "inf" if m == inf else str(int(m))


def _plain(x):
    if isinstance(x, np.ndarray):
        return x.tolist()
    if isinstance(x, np.generic):
        return x.item()
    raise TypeError(f"cannot serialise {type(x).__name__}")


def rows_to_csv(results: list[Result]) -> str:
    """The rows from ``headline_row`` for several results, as CSV text."""
    rows = [r.headline_row() for r in results]
    buf = io.StringIO()
    writer = csv.DictWriter(buf, fieldnames=list(rows[0]))
    writer.writeheader()
    writer.writerows(rows)
    return buf.getvalue()


def score(
    d: Deaths,
    rule: str,
    seed: int,
    method: str = "",
    design: Design | None = None,
    split: int = 0,
    csmf_of: CsmfOf | None = None,
    legacy: bool = True,
) -> Result:
    """Score one method on one test split by version 1 of AVA's metric set.

    ``rule`` is the method's declared CSMF rule: "counted", "summed" or "joint". The joint rule
    also needs ``csmf_of``. Methods scored with the same ``seed`` and ``split`` share their
    simulated populations, so the differences between them carry little simulation noise.
    """
    design = design or Design()
    play = d.in_play
    if len(play) < 2:
        raise ValueError(
            f"every score needs at least two causes with test deaths (got {len(play)})"
        )
    curve = joint_gain(d, rule, seed, design, split, csmf_of)
    # The uniform answer over the method's whole cause list, scored at the
    # curve's scales against the same reference. 0 when every cause has test deaths.
    handicap = {
        _scale_name(s.m): 1.0 - uniform_error(len(play), d.J, s.size or s.m) / s.reference
        for s in curve.scales
    }
    is_, zero_share = information_gain(d, design.epsilon)
    headline = {
        "jg_mean": curve.mean,
        "jg_min": curve.min,
        "jg_min_at": "inf" if curve.argmin == inf else int(curve.argmin),
        "sca1": sca(d, 1),
        "sca2": sca(d, 2),
        "sca3": sca(d, 3),
        "rr3": rr3(d),
        "information_gain": is_,
        "handicap": float(np.mean(list(handicap.values()))),
    }
    indeterminate = {
        "calls": float((d.calls[:, 0] == NO_CAUSE).mean()),
        "mass": float(
            np.nan if d.probs is None else np.clip(1 - d.probs.sum(axis=1), 0, None).mean()
        ),
        "true_cause_zero_probability": zero_share,
    }
    diagnostics = {
        "quantity_allocation": quantity_allocation(d),
        "home_composition": home_composition(d, "counted"),
        "handicap_curve": handicap,
    }
    if rule != "counted":
        diagnostics["counted_curve"] = joint_gain(d, "counted", seed, design, split).to_dict()
    if rule != "joint":
        diagnostics["relative_error_gain"] = relative_error_gain(d, rule, seed, design, split)
    legacy_out = {}
    if legacy:
        legacy_out = {"mean_ccc1": mean_ccc(d, 1), "mean_ccc3": mean_ccc(d, 3)}
        if rule != "joint":
            acc = legacy_csmf_accuracy(d, rule, seed, design, split)
            legacy_out.update(
                {
                    "csmf_accuracy_median": acc["median"],
                    "csmf_accuracy_mean": acc["mean"],
                    "csmf_accuracy_indeterminate": acc["indeterminate"],
                    "flaxman": acc["flaxman"],
                    "chance_csmf_accuracy": acc["chance_exact"],
                    "chance_corrected_exact": acc["chance_corrected_exact"],
                    "csmf_accuracy_draws": acc["draws"],
                }
            )
    counts = np.bincount(d.truth, minlength=d.J)
    return Result(
        method=method,
        rule=rule,
        seed=seed,
        split=split,
        design=design,
        checksum=d.checksum(),
        causes=d.J,
        causes_in_play=len(play),
        deaths=d.n,
        deaths_by_cause={d.causes[j]: int(counts[j]) for j in play},
        headline=headline,
        curve=curve,
        indeterminate=indeterminate,
        diagnostics=diagnostics,
        legacy=legacy_out,
    )
