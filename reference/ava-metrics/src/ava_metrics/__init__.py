"""AVA's performance metrics for verbal autopsy methods, written in Python as the reference for the
parity check of AVA's engine. It holds metric set ava-metrics/1 and the realistic design of
ava-metrics/2.

    from ava_metrics import encode, score
    deaths = encode(causes, truth, calls=calls, probs=probs, no_cause=["R99"])
    result = score(deaths, rule="summed", seed=20261212, method="my method")
    print(result.headline["jg_mean"])

See the README for the method.
"""

from .compare import corrected_interval, dominance, paired_difference
from .deaths import NO_CAUSE, Deaths, encode, ranked_calls
from .design import METRIC_SET, SCALES, Design
from .diagnostics import confusion, home_composition, quantity_allocation
from .individual import hit_rates, information_gain, mean_ccc, rr3, sca
from .joint import Curve, Scale, joint_gain, outputs, tvd
from .population import (
    csmf_accuracy,
    interval_gain,
    legacy_csmf_accuracy,
    relative_error_gain,
    srae,
    tree_error,
)
from .realistic import (
    FLOOR,
    KAPPA,
    METRIC_SET_2,
    SENSITIVITY,
    Centre,
    Reference,
    best_constant_exact,
    expected_error,
    individual,
    own_mix,
    r_observed,
    realistic_gain,
    sensitivity,
    summary_gain,
)
from .reference import (
    best_constant,
    chance_csmf_accuracy,
    interval_score,
    reference_error,
    reference_interval,
    reference_interval_score,
    uniform_error,
)
from .score import ZERO_PROBABILITY_FLAG, Result, __version__, rows_to_csv, score

__all__ = [
    "FLOOR",
    "KAPPA",
    "METRIC_SET",
    "METRIC_SET_2",
    "NO_CAUSE",
    "SCALES",
    "SENSITIVITY",
    "ZERO_PROBABILITY_FLAG",
    "Centre",
    "Curve",
    "Deaths",
    "Design",
    "Reference",
    "Result",
    "Scale",
    "__version__",
    "best_constant",
    "best_constant_exact",
    "chance_csmf_accuracy",
    "confusion",
    "corrected_interval",
    "csmf_accuracy",
    "dominance",
    "encode",
    "expected_error",
    "hit_rates",
    "home_composition",
    "individual",
    "information_gain",
    "interval_gain",
    "interval_score",
    "joint_gain",
    "legacy_csmf_accuracy",
    "mean_ccc",
    "outputs",
    "own_mix",
    "paired_difference",
    "quantity_allocation",
    "r_observed",
    "ranked_calls",
    "realistic_gain",
    "reference_error",
    "reference_interval",
    "reference_interval_score",
    "relative_error_gain",
    "rows_to_csv",
    "rr3",
    "sca",
    "score",
    "sensitivity",
    "srae",
    "summary_gain",
    "tree_error",
    "tvd",
    "uniform_error",
]
