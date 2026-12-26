"""AVA's metric sets, which score a VA method's individual and population accuracy.

Version 1, ``ava-metrics/1``, measures both on one scale, joint gain.

    from applyverbalautopsy import metrics
    deaths = metrics.encode(causes, truth, calls=calls, probs=probs, no_cause=["R99"])
    result = metrics.score(deaths, rule="summed", seed=20261212, method="my method")
    result.headline["jg_mean"]   # mean joint gain, the headline
    result.flags                 # warnings to read beside the scores
    result.to_json()             # everything, with the design, seed and a checksum of the data

Every score is a gain, ``1 - E[error] / E[reference error]``. The reference is the best answer
that uses no information about the deaths (for a VA method, none of the interviews' answers): the
uniform CSMF over the causes with test deaths. The expectation is over populations whose CSMFs
are all equally likely (Dirichlet(1)). A gain of 1 is perfect, 0 is no better than the reference
answer, and below 0 is worse.

Joint gain JG(m) is the gain in the CSMF of m deaths. Its error is the total variation distance
(TVD) between the method's CSMF and the true CSMF of the m deaths. The result's ``headline`` gives
the mean of JG(m) over m = 1, 10, 100, 1,000 and the whole population (``jg_mean``), with the
minimum beside it. JG(1) is the individual gain and JG(inf) the CSMF gain. SCA_k, RR_3,
information gain, interval gain and the legacy metrics (mean CCC, CSMF accuracy, and Flaxman
et al.'s chance-corrected CSMF accuracy) are reported beside it.

Version 2, ``ava-metrics/2``, has three axes and includes version 1 whole.

    result = metrics.score_v2(deaths, rule="summed", seed=20261212, method="my method",
                              pi0=expected_mix, pi0_label="source, round, year, setting")
    result.axes["s"], result.axes["profile"]    # S and the bands' profile, such as "G-S-N"
    summary = metrics.summarise_results(results_over_splits, test_fraction=0.25)
    svg = metrics.graphic([metrics.method_figure("my method", results_over_splits, 0.25)])

- I, individual accuracy: the mean of SCA_1 to SCA_3 against the uniform standard.
- P, population accuracy at any CSMF: version 1's JG(inf).
- R, population accuracy at realistic CSMFs: the CSMF gain over populations whose CSMFs are drawn
  around pi0, the expected CSMF of the setting, with concentration kappa. Its reference is the
  best answer that uses no information about the deaths for such populations, so R measures what
  the information about the deaths adds to knowing the setting.
- S, the summary: the geometric mean of I, P and R, with each set to 0 when it is 0 or below.

Each axis falls in a band ("none", "some" or "good"), and the three bands give a profile and a
grade from 1 to 5. The bands' thresholds are settings that the result records (``Thresholds``).
The default thresholds are placeholders until AVA's first full benchmark. ``parts`` chooses what a
result holds, from ``PARTS`` (``DEFAULT_PARTS`` by default), and each part's values are the same
whatever else is chosen. The caller gives pi0 by cause ID, and the record keeps its label and
checksum but not its values.

``reference`` replaces R's reference with a fixed CSMF given by cause ID, such as the uniform
CSMF, an earlier survey's CSMF or the training deaths' CSMF. R then says whether the method does
better than that CSMF on the same populations. The record keeps the reference's label and
checksum, and such scores are flagged as not ``ava-metrics/2`` scores.

A death left without a cause, a call of a category that names no cause, and probability given to
no cause all count as errors. ``rule`` says how the method's CSMF is formed: ``"counted"`` counts
each death's top cause, ``"summed"`` takes the mean of the deaths' probabilities, and ``"joint"``
runs the method on each set of deaths to estimate its CSMF. For ``"joint"``, pass ``csmf_of``, a
function that takes death positions and returns a CSMF.

A simulated score adds draws until its Monte Carlo standard error is below the design's
``se_target`` (0.002), up to a cap. The cap is ``Design.max_draws``, or ``Design.joint_max_draws``
(1,000) for a joint method, which is run on every draw. A score that reaches the cap with its
standard error still above the target is flagged. It is also marked in ``Scale.short_of_target``,
in the headline row's ``P_short_of_target`` and ``R_short_of_target``, and in ``monte_carlo`` in a
summary's axes. Raising the cap gives such a score more draws, and the design stays standard.

Methods scored with the same seed and split see the same simulated populations, so the
differences between their scores carry little simulation error. Every function that simulates
takes ``threads``, the number of threads that draw the populations. ``None`` (the default) or 0
uses every core, 1 uses the calling thread alone, and n uses n threads. Results do not depend on
it. Such a call checks for Ctrl-C between batches of draws. After Ctrl-C it stops within one
batch, returns no result, and lets the signal's exception (``KeyboardInterrupt``) propagate.
Python handles signals on its main thread only, so a call made from another thread runs to its
end.

The computations are those of the Rust crate ``applyverbalautopsy`` (module ``metrics``). The
method is described in the README of the Python reference implementation,
``reference/ava-metrics`` in the source repository.
"""

from ._engine import (
    AXES,
    COLOURS,
    DEFAULT_PARTS,
    FLAXMAN_CHANCE,
    FLOOR,
    KAPPA,
    LOWER,
    MAX_OVERLAY,
    METRIC_SET,
    METRIC_SET_2,
    NO_CAUSE,
    PARTS,
    RANKS,
    SCALES,
    SENSITIVITY,
    TIE_MARGIN,
    UPPER,
    ZERO_PROBABILITY_FLAG,
    Centre,
    Curve,
    Deaths,
    Design,
    MethodFigure,
    Reference,
    Result,
    ResultV2,
    Scale,
    Summary,
    Thresholds,
    __version__,
    band,
    beats_at_zero,
    best_constant,
    best_constant_exact,
    chance_csmf_accuracy,
    confusion,
    corrected_interval,
    display_order,
    dominance,
    encode,
    expected_error,
    figure_checksum,
    grade,
    graphic,
    hit_rates,
    home_composition,
    individual,
    information_gain,
    interval_gain,
    interval_score,
    joint_gain,
    legacy_csmf_accuracy,
    mean_ccc,
    method_figure,
    outputs,
    own_mix,
    paired_axes,
    paired_difference,
    population_error,
    profile,
    quantity_allocation,
    r_observed,
    ranked_calls,
    realistic_gain,
    reference_error,
    reference_interval,
    reference_interval_score,
    relative_error_gain,
    round3,
    rows_to_csv,
    rows_to_csv_v2,
    rr3,
    sca,
    score,
    score_v2,
    sensitivity,
    srae,
    summarise,
    summarise_curves,
    summarise_results,
    summary_gain,
    transport,
    tree_error,
    tvd,
    uniform_error,
)
from ._engine import metrics_csmf_accuracy as csmf_accuracy

__all__ = [
    "AXES",
    "COLOURS",
    "DEFAULT_PARTS",
    "FLAXMAN_CHANCE",
    "FLOOR",
    "KAPPA",
    "LOWER",
    "MAX_OVERLAY",
    "METRIC_SET",
    "METRIC_SET_2",
    "NO_CAUSE",
    "PARTS",
    "RANKS",
    "SCALES",
    "SENSITIVITY",
    "TIE_MARGIN",
    "UPPER",
    "ZERO_PROBABILITY_FLAG",
    "Centre",
    "Curve",
    "Deaths",
    "Design",
    "MethodFigure",
    "Reference",
    "Result",
    "ResultV2",
    "Scale",
    "Summary",
    "Thresholds",
    "__version__",
    "band",
    "beats_at_zero",
    "best_constant",
    "best_constant_exact",
    "chance_csmf_accuracy",
    "confusion",
    "corrected_interval",
    "csmf_accuracy",
    "display_order",
    "dominance",
    "encode",
    "expected_error",
    "figure_checksum",
    "grade",
    "graphic",
    "hit_rates",
    "home_composition",
    "individual",
    "information_gain",
    "interval_gain",
    "interval_score",
    "joint_gain",
    "legacy_csmf_accuracy",
    "mean_ccc",
    "method_figure",
    "outputs",
    "own_mix",
    "paired_axes",
    "paired_difference",
    "population_error",
    "profile",
    "quantity_allocation",
    "r_observed",
    "ranked_calls",
    "realistic_gain",
    "reference_error",
    "reference_interval",
    "reference_interval_score",
    "relative_error_gain",
    "round3",
    "rows_to_csv",
    "rows_to_csv_v2",
    "rr3",
    "sca",
    "score",
    "score_v2",
    "sensitivity",
    "srae",
    "summarise",
    "summarise_curves",
    "summarise_results",
    "summary_gain",
    "transport",
    "tree_error",
    "tvd",
    "uniform_error",
]
