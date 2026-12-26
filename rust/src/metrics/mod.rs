//! AVA's metric set, versions `ava-metrics/1` and `ava-metrics/2`: scores of individual and
//! population accuracy for any method that assigns causes of death, such as a verbal autopsy
//! method. This page describes version 1; version 2, which holds version 1 whole, is described in
//! [`score_v2`].
//!
//! # The method
//!
//! Every score is a gain. It compares the method with the reference answer, the best answer that
//! uses no information about the deaths. The information about a death is what a method assigns
//! its cause from; for a verbal autopsy method, it is the interview's answers.
//!
//! ```text
//! gain = 1 − (expected error of the method) / (expected error of the reference answer)
//! ```
//!
//! A method that learns nothing from the information about the deaths scores 0 or less, and a
//! perfect method scores 1. "Expected" means averaged over many populations of deaths, drawn so
//! that every cause-specific mortality fraction (CSMF) over the causes with test deaths is
//! equally likely (Dirichlet(1), the design of Murray et al. 2011 and Flaxman et al. 2015).
//! Under that design the reference answer is the uniform CSMF. Its expected errors are known
//! exactly, so the zero of every score is exact.
//!
//! ## Joint gain
//!
//! Joint gain JG(m) is the gain in the CSMF of m deaths, from one death to the whole population.
//! For a population of m deaths, the error is the total variation distance (TVD) between the
//! method's CSMF and the true CSMF of those deaths, and JG(m) sets that error against the
//! reference answer's error for the same number of deaths. The mean of JG(m) over 1, 10, 100 and
//! 1,000 deaths and the whole population ranks methods, and the minimum is reported beside it.
//! JG(1) is the individual gain and JG(∞) the CSMF gain. A method whose individual errors cancel
//! in its CSMF only at the test deaths' own CSMF gets no credit for that.
//!
//! ## Individual scores
//!
//! SCA_k is the chance-corrected proportion of each cause's deaths whose true cause is among the
//! method's top k causes, averaged over causes. RR₃ gives credit 1, 1/2 or 1/3 when the true
//! cause is ranked first, second or third. Information gain is the log score with a floor
//! ε = 0.01. It is flagged when more than 5% of deaths give their true cause probability 0.
//!
//! ## Causes with no test deaths
//!
//! Every score runs over the causes with test deaths. Each result also reports the handicap, the
//! gain of the uniform answer over the whole cause list.
//!
//! ## Deaths left without a cause
//!
//! A death left without a cause, a call of a no-cause category (such as ICD-10 R99 or
//! "Undetermined") and probability given to no cause all count as errors at every scale.
//!
//! ## Comparing methods
//!
//! Methods are compared by the paired difference in mean joint gain on common draws, by the
//! corrected interval over overlapping splits, and by the probability that one method beats
//! another at both the individual and the population level across sites.
//!
//! ## Legacy metrics
//!
//! Mean CCC, CSMF accuracy and Flaxman's chance-corrected CSMF accuracy are computed as
//! published, for comparison with published results only.
//!
//! The method is described in the README of the Python reference implementation
//! (`reference/ava-metrics` in the source repository), which the parity tests compare against.
//!
//! # Use
//!
//! ```
//! use applyverbalautopsy::metrics::{Design, Rule, encode, score};
//!
//! let causes = ["stroke", "malaria", "injury"];
//! let truth = ["stroke", "stroke", "malaria", "malaria", "injury", "injury"];
//! let calls: Vec<Vec<Option<&str>>> = ["stroke", "malaria", "malaria", "malaria", "injury", "stroke"]
//!     .iter()
//!     .map(|c| vec![Some(*c)])
//!     .collect();
//! let deaths = encode(&causes, &truth, Some(&calls), None, &[]).unwrap();
//! let design = Design { se_target: 0.01, ..Design::default() };
//! let result = score(&deaths, Rule::Counted, 20261212, "my method", &design, 0, None, true, 0, None)
//!     .unwrap();
//! // Each cause's share of deaths called correctly: 1/2, 2/2, 1/2; their mean 2/3 against
//! // chance 1/3 gives (2/3 − 1/3) / (1 − 1/3) = 1/2.
//! assert!((result.headline.sca1 - 0.5).abs() < 1e-12);
//! let json = result.to_json().unwrap();
//! assert!(json.contains("\"metric_set\":\"ava-metrics/1\""));
//! ```
//!
//! Results do not depend on the number of threads or on the order in which methods are scored,
//! because every simulated population has its own random stream ([`rng`]). Every function that
//! simulates takes `threads`, the number of threads that draw the populations:
//!
//! - 0 uses every core, through rayon's current pool, which `RAYON_NUM_THREADS` or the caller's
//!   own pool can limit.
//! - 1 uses the calling thread alone.
//! - n uses a pool of n threads made for that call.
//!
//! Nothing is set for the process. The feature `parallel` is on by default. Turn it off for
//! targets without threads, such as WebAssembly, and every call runs on the calling thread.
//!
//! Every function that simulates also takes `keep_going`, a check ([`KeepGoing`]) asked on the
//! calling thread before each batch of draws. When it answers `false`, the call stops before its
//! next batch and returns [`MetricsError::Interrupted`], with no result. With `None` the call
//! never stops, and the check's answers never change a value. The Python and R packages answer
//! it from the interpreter, so that Ctrl-C or Escape stops a long call.

pub mod axes;
pub mod compare;
pub mod deaths;
pub mod design;
pub mod diagnostics;
pub mod dist;
pub mod error;
pub mod graphic;
pub mod individual;
pub mod joint;
mod parallel;
pub mod population;
pub mod realistic;
pub mod reference;
pub mod rng;
pub mod score;
pub mod score2;
pub mod special;

pub use axes::{
    AXES, Axes, AxisSummary, Band, Individual, LOWER, MonteCarlo, PairedAxes, Site, Summary,
    TIE_MARGIN, Thresholds, Transport, UPPER, Worst, band, beats_at_zero, display_order, grade,
    individual, paired_axes, profile, round3, summarise, summary_gain, transport,
};
pub use compare::{
    CorrectedInterval, Dominance, PairedDifference, corrected_interval, dominance,
    paired_difference,
};
pub use deaths::{Calls, Deaths, ProbTable, RANKS, encode, ranked_calls};
pub use design::{Design, METRIC_SET, SCALES, Size};
pub use diagnostics::{
    HomeComposition, QuantityAllocation, confusion, home_composition, quantity_allocation,
};
pub use error::{MetricsError, Result};
pub use graphic::{
    COLOURS, CurvePoint, GraphicOptions, Layout, MAX_OVERLAY, MethodFigure, figure_checksum,
    graphic, method_figure, summarise_curves,
};
pub use individual::{hit_rates, information_gain, mean_ccc, rr3, sca};
pub use joint::{CsmfOf, Curve, Rule, Scale, joint_gain, outputs, population_error, tvd};
pub use parallel::KeepGoing;
pub use population::{
    FLAXMAN_CHANCE, Indeterminate, IntervalGain, LegacyCsmfAccuracy, csmf_accuracy, interval_gain,
    legacy_csmf_accuracy, relative_error_gain, srae, tree_error,
};
pub use realistic::{
    BestConstant, Centre, FLOOR, KAPPA, OwnMix, Reference, SENSITIVITY, Spread,
    best_constant_exact, expected_error, own_mix, r_observed, realistic_gain, sensitivity,
};
pub use reference::{
    best_constant, chance_csmf_accuracy, interval_score, reference_error, reference_interval,
    reference_interval_score, uniform_error,
};
pub use score::{
    Cell, Diagnostics, Headline, IndeterminateShare, Legacy, Ordered, ScoreResult,
    ZERO_PROBABILITY_FLAG, rows_to_csv, score,
};
pub use score2::{
    METRIC_SET_2, Parts, Realistic, ScoreResultV2, SplitAxes, rows_to_csv_v2, score_v2,
    summarise_results,
};
