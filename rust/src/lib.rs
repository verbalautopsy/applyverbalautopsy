//! # applyverbalautopsy
//!
//! AVA ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. It is
//! in development at <https://verbalautopsy.org>. This early release provides AVA's metric set
//! (the module [`metrics`]) and the two accuracy measures in standard use for VA methods (Murray
//! et al. 2011):
//!
//! - [`csmf_accuracy`] compares an estimated cause-specific mortality fraction (CSMF) with the
//!   true one.
//! - [`concordance`] gives the chance-corrected concordance (CCC) of the cause assigned to each
//!   death with its true cause, for each cause, as their mean, and pooled over all deaths.
//!   [`concordance_top_k`] does the same for each death's top k causes.
//! - [`csmf`] tallies the causes assigned to deaths into fractions.
//!
//! ```
//! use std::collections::BTreeMap;
//! use applyverbalautopsy::{concordance, csmf, csmf_accuracy};
//!
//! let truth = ["stroke", "stroke", "malaria", "malaria", "injury", "injury"];
//! let assigned = ["stroke", "malaria", "malaria", "malaria", "injury", "stroke"];
//!
//! let c = concordance(&truth, &assigned).unwrap();
//! assert!((c.mean - 0.5).abs() < 1e-12);
//!
//! let accuracy = csmf_accuracy(&csmf(&truth), &csmf(&assigned)).unwrap();
//! assert!((accuracy - 0.75).abs() < 1e-12);
//!
//! let truth = BTreeMap::from([("stroke", 0.5), ("malaria", 0.3), ("injury", 0.2)]);
//! let estimate = BTreeMap::from([("stroke", 0.4), ("malaria", 0.4), ("injury", 0.2)]);
//! assert!((csmf_accuracy(&truth, &estimate).unwrap() - 0.875).abs() < 1e-12);
//! ```
//!
//! ## The cause list
//!
//! Both measures depend on the cause list as well as on the deaths. CSMF accuracy depends on it
//! through the smallest true fraction, and concordance through the chance level 1/J for J causes.
//! The plain functions take the cause list to be every cause that appears in either input. When
//! the study's cause list has causes that appear in neither, use [`csmf_accuracy_with_causes`] or
//! [`concordance_with_causes`].
//!
//! ## By cause-list position
//!
//! The module [`standard`] has the same two measures for causes given as indices into one cause
//! list, with stricter checks. Each CSMF must be a distribution, so a CSMF that leaves a fraction
//! of the deaths indeterminate is refused, and no ranking may repeat a cause. The functions above
//! compute through it. Every sum is exactly rounded, so no value depends on the order of the
//! causes or the deaths.
//!
//! ## AVA's metric set
//!
//! The module [`metrics`] holds AVA's metric set, versions `ava-metrics/1` and `ava-metrics/2`.
//! Version 1 covers joint gain from one death to the whole population, the individual and
//! population scores beside it, comparisons between methods, and these legacy measures as
//! published. Version 2 adds three axes (individual accuracy, and population accuracy at any CSMF
//! and at realistic CSMFs), a summary, bands, a grade and a standard graphic.

pub mod metrics;
pub mod standard;
mod sum;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

/// Why a standard measure could not be computed (the functions at the crate's root and in
/// [`standard`]). The metric set has its own error type, [`metrics::MetricsError`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MetricError {
    /// A fraction or count is negative, infinite or not a number.
    #[error("cause {cause}: {value} is not a non-negative, finite fraction or count")]
    InvalidValue {
        /// The cause, as written by `Debug`.
        cause: String,
        /// The value given for it.
        value: f64,
    },
    /// An input's fractions or counts add up to zero, or to more than a float can hold.
    #[error("the {input} fractions or counts must add up to a positive, finite total")]
    BadTotal {
        /// Which input: `"truth"` or `"estimate"`.
        input: &'static str,
    },
    /// The measure needs at least two causes in the cause list.
    #[error("the cause list has {causes} cause(s); the measure needs at least two")]
    TooFewCauses {
        /// How many causes the cause list has.
        causes: usize,
    },
    /// The true and the assigned causes are lists of different lengths.
    #[error(
        "{truth} true causes but {assigned} assigned causes; there must be one of each per death"
    )]
    LengthMismatch {
        /// Number of true causes.
        truth: usize,
        /// Number of assigned causes.
        assigned: usize,
    },
    /// No deaths were given.
    #[error("no deaths were given")]
    NoDeaths,
    /// A cause in the input is not in the cause list given.
    #[error("cause {cause} is not in the cause list")]
    UnknownCause {
        /// The cause, as written by `Debug`.
        cause: String,
    },
    /// A CSMF sums to less than 1 ([`standard::csmf_accuracy`]). The rest is the fraction of
    /// deaths left indeterminate, which must first be redistributed or made a cause of its own.
    #[error(
        "the {input} CSMF has an indeterminate fraction of {share}; redistribute it, or add it to \
         the cause list, first"
    )]
    IndeterminateShare {
        /// Which input: `"truth"` or `"estimate"`.
        input: &'static str,
        /// 1 minus the CSMF's total.
        share: f64,
    },
    /// A CSMF sums to more than 1 ([`standard::csmf_accuracy`]).
    #[error("the {input} CSMF sums to {total}, not 1")]
    NotADistribution {
        /// Which input: `"truth"` or `"estimate"`.
        input: &'static str,
        /// The CSMF's total.
        total: f64,
    },
    /// The true and the estimated CSMFs have different numbers of causes.
    #[error(
        "the true CSMF has {truth} causes but the estimate has {estimate}; both must use the \
         same cause list"
    )]
    CsmfLengths {
        /// Causes in the true CSMF.
        truth: usize,
        /// Causes in the estimated CSMF.
        estimate: usize,
    },
    /// The k of top k is 0, or not below the number of causes in the cause list.
    #[error("top k needs 1 <= k < J; got k = {k} with J = {causes} causes")]
    InvalidK {
        /// The k given.
        k: usize,
        /// J, the number of causes in the cause list.
        causes: usize,
    },
    /// A death's ranking names the same cause twice.
    #[error("the ranking of death {death} (counting from 0) names cause {cause} more than once")]
    RepeatedCause {
        /// The death's position in the input, from 0.
        death: usize,
        /// The cause, as written by `Debug`.
        cause: String,
    },
    /// A cause index is not below the number of causes in the cause list
    /// ([`standard::concordance`]).
    #[error(
        "death {death} (counting from 0): cause index {index} is outside the cause list of \
         {causes}"
    )]
    CauseIndex {
        /// The death's position in the input, from 0.
        death: usize,
        /// The index given.
        index: usize,
        /// J, the number of causes in the cause list.
        causes: usize,
    },
}

/// The fraction of deaths assigned to each cause.
///
/// An empty list gives an empty map.
pub fn csmf<K: Ord + Clone>(causes: &[K]) -> BTreeMap<K, f64> {
    let mut counts: BTreeMap<K, usize> = BTreeMap::new();
    for cause in causes {
        *counts.entry(cause.clone()).or_insert(0) += 1;
    }
    let deaths = causes.len() as f64;
    counts
        .into_iter()
        .map(|(cause, n)| (cause, n as f64 / deaths))
        .collect()
}

/// CSMF accuracy (Murray et al. 2011, p. 7):
///
/// `1 - sum_j |estimate_j - truth_j| / (2 (1 - min_j truth_j))`,
///
/// where `j` runs over the cause list. The denominator is the largest possible error: every
/// death put on the cause with the smallest true fraction. The result runs from 0 (that worst
/// case) to 1 (a perfect estimate). The sum is exactly rounded, and the result is kept in [0, 1].
///
/// Each input may hold fractions or death counts; each is divided by its own total. A cause
/// missing from one input counts as zero there. The cause list is every cause in either input.
pub fn csmf_accuracy<K: Ord + Clone + Debug>(
    truth: &BTreeMap<K, f64>,
    estimate: &BTreeMap<K, f64>,
) -> Result<f64, MetricError> {
    let causes: BTreeSet<K> = truth.keys().chain(estimate.keys()).cloned().collect();
    accuracy_over(truth, estimate, &causes)
}

/// CSMF accuracy over a given cause list, which must contain every cause in either input.
/// Causes in the list but in neither input count as zero in both.
pub fn csmf_accuracy_with_causes<K: Ord + Clone + Debug>(
    truth: &BTreeMap<K, f64>,
    estimate: &BTreeMap<K, f64>,
    causes: &[K],
) -> Result<f64, MetricError> {
    let list: BTreeSet<K> = causes.iter().cloned().collect();
    if let Some(cause) = truth
        .keys()
        .chain(estimate.keys())
        .find(|c| !list.contains(*c))
    {
        return Err(MetricError::UnknownCause {
            cause: format!("{cause:?}"),
        });
    }
    accuracy_over(truth, estimate, &list)
}

fn accuracy_over<K: Ord + Clone + Debug>(
    truth: &BTreeMap<K, f64>,
    estimate: &BTreeMap<K, f64>,
    causes: &BTreeSet<K>,
) -> Result<f64, MetricError> {
    let truth = fractions(truth, "truth")?;
    let estimate = fractions(estimate, "estimate")?;
    if causes.len() < 2 {
        return Err(MetricError::TooFewCauses {
            causes: causes.len(),
        });
    }
    let over = |m: &BTreeMap<K, f64>| -> Vec<f64> {
        causes
            .iter()
            .map(|c| m.get(c).copied().unwrap_or(0.0))
            .collect()
    };
    Ok(standard::accuracy(&over(&truth), &over(&estimate)))
}

fn fractions<K: Ord + Clone + Debug>(
    values: &BTreeMap<K, f64>,
    input: &'static str,
) -> Result<BTreeMap<K, f64>, MetricError> {
    let mut total = 0.0;
    for (cause, &value) in values {
        if !value.is_finite() || value < 0.0 {
            return Err(MetricError::InvalidValue {
                cause: format!("{cause:?}"),
                value,
            });
        }
        total += value;
    }
    if !(total > 0.0 && total.is_finite()) {
        return Err(MetricError::BadTotal { input });
    }
    Ok(values
        .iter()
        .map(|(cause, &value)| (cause.clone(), value / total))
        .collect())
}

/// Chance-corrected concordance, for each cause and overall.
#[derive(Debug, Clone, PartialEq)]
pub struct Concordance<K> {
    /// CCC for each cause with at least one true death: `(s_j - k/J) / (1 - k/J)`, where `s_j`
    /// is the proportion of cause `j`'s deaths whose true cause is in their top k (for
    /// [`concordance`], the proportion assigned to `j`).
    pub by_cause: BTreeMap<K, f64>,
    /// The mean of `by_cause`, each cause weighted equally (Murray et al. 2011, p. 6).
    pub mean: f64,
    /// The pooled value, `(C - k/J) / (1 - k/J)`, where C is the proportion of all deaths whose
    /// true cause is in their top k. It is the same formula applied to all deaths at once.
    pub pooled: f64,
    /// The k of top k (1 for [`concordance`]).
    pub k: usize,
    /// J, the number of causes in the cause list. Causes assigned at random put the true cause
    /// in the top k for a proportion k/J of deaths.
    pub causes: usize,
}

/// Chance-corrected concordance (Murray et al. 2011, p. 5, as corrected by the erratum of 2014):
/// for each cause `j` with true deaths, `CCC_j = (TP_j / (TP_j + FN_j) - 1/J) / (1 - 1/J)`.
///
/// `truth[i]` and `assigned[i]` are the true and assigned causes of death `i`. CCC is 1 when
/// every death of the cause is assigned correctly, 0 at the level of random assignment, and at
/// least `-1/(J-1)`. The cause list is every cause in either input. For deaths left without a
/// cause, or for the top k causes, use [`concordance_top_k`].
pub fn concordance<K: Ord + Clone + Debug>(
    truth: &[K],
    assigned: &[K],
) -> Result<Concordance<K>, MetricError> {
    let list: BTreeSet<K> = truth.iter().chain(assigned).cloned().collect();
    concordance_over(truth, &one_each(assigned), 1, &list)
}

/// Chance-corrected concordance over a given cause list, which must contain every cause in
/// either input.
pub fn concordance_with_causes<K: Ord + Clone + Debug>(
    truth: &[K],
    assigned: &[K],
    causes: &[K],
) -> Result<Concordance<K>, MetricError> {
    let list: BTreeSet<K> = causes.iter().cloned().collect();
    if let Some(cause) = truth.iter().chain(assigned).find(|c| !list.contains(*c)) {
        return Err(MetricError::UnknownCause {
            cause: format!("{cause:?}"),
        });
    }
    concordance_over(truth, &one_each(assigned), 1, &list)
}

/// Chance-corrected concordance for each death's top `k` causes: `CCC_j(k) = (s_j(k) - k/J) /
/// (1 - k/J)`, where `s_j(k)` is the proportion of cause `j`'s deaths whose true cause is among
/// their first `k` ranked causes.
///
/// `ranked[i]` lists death `i`'s causes, most likely first. A ranking may have any length; it is
/// empty for a death left without a cause, which is never concordant. No ranking may name a
/// cause twice, and k must satisfy `1 <= k < J`. The cause list is every cause in either input.
pub fn concordance_top_k<K: Ord + Clone + Debug, R: AsRef<[K]>>(
    truth: &[K],
    ranked: &[R],
    k: usize,
) -> Result<Concordance<K>, MetricError> {
    let list: BTreeSet<K> = truth
        .iter()
        .chain(ranked.iter().flat_map(|r| r.as_ref()))
        .cloned()
        .collect();
    concordance_over(truth, ranked, k, &list)
}

/// [`concordance_top_k`] over a given cause list, which must contain every cause in either
/// input.
pub fn concordance_top_k_with_causes<K: Ord + Clone + Debug, R: AsRef<[K]>>(
    truth: &[K],
    ranked: &[R],
    k: usize,
    causes: &[K],
) -> Result<Concordance<K>, MetricError> {
    let list: BTreeSet<K> = causes.iter().cloned().collect();
    if let Some(cause) = truth
        .iter()
        .chain(ranked.iter().flat_map(|r| r.as_ref()))
        .find(|c| !list.contains(*c))
    {
        return Err(MetricError::UnknownCause {
            cause: format!("{cause:?}"),
        });
    }
    concordance_over(truth, ranked, k, &list)
}

/// Each assigned cause as a ranking of one.
fn one_each<K>(assigned: &[K]) -> Vec<&[K]> {
    assigned.iter().map(std::slice::from_ref).collect()
}

/// Codes the causes by their place in `list` (which holds every one of them) and computes through
/// [`standard::concordance`].
fn concordance_over<K: Ord + Clone + Debug, R: AsRef<[K]>>(
    truth: &[K],
    ranked: &[R],
    k: usize,
    list: &BTreeSet<K>,
) -> Result<Concordance<K>, MetricError> {
    if truth.len() != ranked.len() {
        return Err(MetricError::LengthMismatch {
            truth: truth.len(),
            assigned: ranked.len(),
        });
    }
    if truth.is_empty() {
        return Err(MetricError::NoDeaths);
    }
    let causes: Vec<&K> = list.iter().collect();
    let index: BTreeMap<&K, usize> = causes.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    let t: Vec<usize> = truth.iter().map(|c| index[c]).collect();
    let r: Vec<Vec<usize>> = ranked
        .iter()
        .map(|r| r.as_ref().iter().map(|c| index[c]).collect())
        .collect();
    let c = standard::concordance(causes.len(), &t, &r, k).map_err(|e| match e {
        // Name the cause, not its index.
        MetricError::RepeatedCause { death, cause } => MetricError::RepeatedCause {
            death,
            cause: cause
                .parse::<usize>()
                .ok()
                .and_then(|i| causes.get(i))
                .map_or(cause, |c| format!("{c:?}")),
        },
        other => other,
    })?;
    let by_cause = c
        .per_cause
        .iter()
        .zip(&causes)
        .filter_map(|(v, cause)| v.map(|v| ((*cause).clone(), v)))
        .collect();
    Ok(Concordance {
        by_cause,
        mean: c.mean,
        pooled: c.pooled,
        k,
        causes: causes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    fn map(pairs: &[(&'static str, f64)]) -> BTreeMap<&'static str, f64> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn csmf_tallies_fractions() {
        let f = csmf(&["a", "b", "a", "c"]);
        assert_eq!(f, map(&[("a", 0.5), ("b", 0.25), ("c", 0.25)]));
        assert!(csmf::<&str>(&[]).is_empty());
    }

    #[test]
    fn accuracy_by_hand() {
        // |0.4-0.5| + |0.4-0.3| + 0 = 0.2; min true 0.2; 1 - 0.2 / 1.6 = 0.875.
        let truth = map(&[("a", 0.5), ("b", 0.3), ("c", 0.2)]);
        let estimate = map(&[("a", 0.4), ("b", 0.4), ("c", 0.2)]);
        assert!(close(csmf_accuracy(&truth, &estimate).unwrap(), 0.875));
    }

    #[test]
    fn accuracy_counts_are_normalised() {
        let truth = map(&[("a", 50.0), ("b", 30.0), ("c", 20.0)]);
        let estimate = map(&[("a", 4.0), ("b", 4.0), ("c", 2.0)]);
        assert!(close(csmf_accuracy(&truth, &estimate).unwrap(), 0.875));
    }

    #[test]
    fn accuracy_bounds() {
        let truth = map(&[("a", 0.9), ("b", 0.1)]);
        assert!(close(csmf_accuracy(&truth, &truth).unwrap(), 1.0));
        // Everything on the rarest true cause is the worst case.
        let worst = map(&[("b", 1.0)]);
        assert!(close(csmf_accuracy(&truth, &worst).unwrap(), 0.0));
    }

    #[test]
    fn accuracy_cause_only_in_estimate() {
        // Cause list {a, b}; true b = 0, so min = 0: 1 - (0.5 + 0.5) / 2 = 0.5.
        let truth = map(&[("a", 1.0)]);
        let estimate = map(&[("a", 0.5), ("b", 0.5)]);
        assert!(close(csmf_accuracy(&truth, &estimate).unwrap(), 0.5));
    }

    #[test]
    fn accuracy_depends_on_cause_list() {
        // Over {a, b}: min 0.5, denominator 1: 1 - 0.2 = 0.8.
        // Over {a, b, c}: min 0, denominator 2: 1 - 0.1 = 0.9.
        let truth = map(&[("a", 0.5), ("b", 0.5)]);
        let estimate = map(&[("a", 0.6), ("b", 0.4)]);
        assert!(close(csmf_accuracy(&truth, &estimate).unwrap(), 0.8));
        let with_c = csmf_accuracy_with_causes(&truth, &estimate, &["a", "b", "c"]).unwrap();
        assert!(close(with_c, 0.9));
    }

    #[test]
    fn accuracy_errors() {
        let ok = map(&[("a", 0.5), ("b", 0.5)]);
        assert!(matches!(
            csmf_accuracy(&map(&[("a", -0.1), ("b", 1.1)]), &ok),
            Err(MetricError::InvalidValue { .. })
        ));
        assert!(matches!(
            csmf_accuracy(&ok, &map(&[("a", f64::NAN)])),
            Err(MetricError::InvalidValue { .. })
        ));
        assert_eq!(
            csmf_accuracy(&map(&[("a", 0.0), ("b", 0.0)]), &ok),
            Err(MetricError::BadTotal { input: "truth" })
        );
        assert_eq!(
            csmf_accuracy(&map(&[("a", 1.0)]), &map(&[("a", 1.0)])),
            Err(MetricError::TooFewCauses { causes: 1 })
        );
        assert!(matches!(
            csmf_accuracy_with_causes(&ok, &ok, &["a"]),
            Err(MetricError::UnknownCause { .. })
        ));
    }

    #[test]
    fn concordance_by_hand() {
        // J = 3. Shares: a 1/2, b 2/2, c 1/2. CCC: a 0.25, b 1, c 0.25; mean 0.5.
        let truth = ["a", "a", "b", "b", "c", "c"];
        let assigned = ["a", "b", "b", "b", "c", "a"];
        let c = concordance(&truth, &assigned).unwrap();
        assert_eq!(c.causes, 3);
        assert!(close(c.by_cause["a"], 0.25));
        assert!(close(c.by_cause["b"], 1.0));
        assert!(close(c.by_cause["c"], 0.25));
        assert!(close(c.mean, 0.5));
    }

    #[test]
    fn concordance_bounds() {
        // All wrong with J = 2 reaches the lower bound -1/(J-1) = -1.
        let c = concordance(&["a", "b"], &["b", "a"]).unwrap();
        assert!(close(c.mean, -1.0));
        // A share of exactly 1/J scores 0.
        let c = concordance(&["a", "a", "b", "b"], &["a", "b", "b", "a"]).unwrap();
        assert!(close(c.mean, 0.0));
    }

    #[test]
    fn concordance_cause_list() {
        // An assigned cause with no true deaths enlarges the list (J = 3) but has no CCC.
        let c = concordance(&["a", "a", "b", "b"], &["a", "c", "b", "b"]).unwrap();
        assert_eq!(c.causes, 3);
        assert!(!c.by_cause.contains_key("c"));
        assert!(close(c.mean, (0.25 + 1.0) / 2.0));
        // A longer list lowers the chance level: J = 4 gives (1/2 - 1/4) / (3/4) = 1/3.
        let c = concordance_with_causes(&["a", "a"], &["a", "b"], &["a", "b", "c", "d"]).unwrap();
        assert!(close(c.mean, 1.0 / 3.0));
    }

    #[test]
    fn concordance_pooled_and_k() {
        // Shares: a 1/2, b 2/2, c 1/2; C = 4/6 of all deaths correct; J = 3.
        let c = concordance(
            &["a", "a", "b", "b", "c", "c"],
            &["a", "b", "b", "b", "c", "a"],
        )
        .unwrap();
        assert_eq!(c.k, 1);
        assert!(close(c.pooled, (4.0 / 6.0 - 1.0 / 3.0) / (2.0 / 3.0)));
    }

    #[test]
    fn top_k_by_hand() {
        // J = 4 (a, b, c, d), k = 2. a's deaths: hit, miss (no cause); b's: hit.
        let truth = ["a", "a", "b"];
        let ranked: [&[&str]; 3] = [&["b", "a", "c"], &[], &["b", "d"]];
        let c = concordance_top_k(&truth, &ranked, 2).unwrap();
        assert_eq!((c.k, c.causes), (2, 4));
        assert!(close(c.by_cause["a"], (0.5 - 0.5) / 0.5));
        assert!(close(c.by_cause["b"], 1.0));
        assert!(close(c.mean, 0.5));
        assert!(close(c.pooled, (2.0 / 3.0 - 0.5) / 0.5));
        // Top 1 equals concordance where every death has a cause.
        let one: [&[&str]; 2] = [&["a"], &["b"]];
        assert_eq!(
            concordance_top_k(&["a", "a"], &one, 1).unwrap(),
            concordance(&["a", "a"], &["a", "b"]).unwrap()
        );
        // k beyond 3, over a longer list.
        let long: [&[&str]; 1] = [&["e", "d", "c", "b", "a"]];
        let c = concordance_top_k_with_causes(&["a"], &long, 5, &["a", "b", "c", "d", "e", "f"])
            .unwrap();
        assert!(close(c.mean, 1.0));
    }

    #[test]
    fn top_k_errors() {
        let ranked: [&[&str]; 1] = [&["a", "a"]];
        assert_eq!(
            concordance_top_k(&["a"], &ranked, 1),
            Err(MetricError::TooFewCauses { causes: 1 })
        );
        let ranked: [&[&str]; 1] = [&["b", "b"]];
        assert_eq!(
            concordance_top_k(&["a"], &ranked, 1),
            Err(MetricError::RepeatedCause {
                death: 0,
                cause: "\"b\"".into()
            })
        );
        let ranked: [&[&str]; 1] = [&["b"]];
        assert_eq!(
            concordance_top_k(&["a"], &ranked, 2),
            Err(MetricError::InvalidK { k: 2, causes: 2 })
        );
        assert!(matches!(
            concordance_top_k_with_causes(&["a"], &ranked, 1, &["a", "c"]),
            Err(MetricError::UnknownCause { .. })
        ));
    }

    #[test]
    fn accuracy_is_exact_and_clamped() {
        // The worst estimate is exactly 0, never a rounding step below.
        let truth = map(&[("a", 0.7), ("b", 0.2), ("c", 0.1)]);
        assert_eq!(csmf_accuracy(&truth, &map(&[("c", 1.0)])).unwrap(), 0.0);
        // Cause order (here, the keys' names) does not change the bits.
        let t2 = map(&[("z", 0.7), ("b", 0.2), ("c", 0.1)]);
        let e1 = map(&[("a", 0.3), ("b", 0.3), ("c", 0.4)]);
        let e2 = map(&[("z", 0.3), ("b", 0.3), ("c", 0.4)]);
        assert_eq!(
            csmf_accuracy(&truth, &e1).unwrap().to_bits(),
            csmf_accuracy(&t2, &e2).unwrap().to_bits()
        );
    }

    /// Every message, word for word: the Python and R packages show them as they are, and their
    /// tests compare some of them exactly.
    #[test]
    fn every_message_word_for_word() {
        let cases = [
            (
                MetricError::InvalidValue {
                    cause: "\"a\"".into(),
                    value: -0.5,
                },
                "cause \"a\": -0.5 is not a non-negative, finite fraction or count",
            ),
            (
                MetricError::BadTotal { input: "truth" },
                "the truth fractions or counts must add up to a positive, finite total",
            ),
            (
                MetricError::TooFewCauses { causes: 1 },
                "the cause list has 1 cause(s); the measure needs at least two",
            ),
            (
                MetricError::LengthMismatch {
                    truth: 2,
                    assigned: 3,
                },
                "2 true causes but 3 assigned causes; there must be one of each per death",
            ),
            (MetricError::NoDeaths, "no deaths were given"),
            (
                MetricError::UnknownCause {
                    cause: "\"z\"".into(),
                },
                "cause \"z\" is not in the cause list",
            ),
            (
                MetricError::IndeterminateShare {
                    input: "estimate",
                    share: 0.25,
                },
                "the estimate CSMF has an indeterminate fraction of 0.25; redistribute it, or add \
                 it to the cause list, first",
            ),
            (
                MetricError::NotADistribution {
                    input: "truth",
                    total: 1.5,
                },
                "the truth CSMF sums to 1.5, not 1",
            ),
            (
                MetricError::CsmfLengths {
                    truth: 2,
                    estimate: 3,
                },
                "the true CSMF has 2 causes but the estimate has 3; both must use the same cause \
                 list",
            ),
            (
                MetricError::InvalidK { k: 3, causes: 3 },
                "top k needs 1 <= k < J; got k = 3 with J = 3 causes",
            ),
            (
                MetricError::RepeatedCause {
                    death: 4,
                    cause: "\"b\"".into(),
                },
                "the ranking of death 4 (counting from 0) names cause \"b\" more than once",
            ),
            (
                MetricError::CauseIndex {
                    death: 1,
                    index: 7,
                    causes: 3,
                },
                "death 1 (counting from 0): cause index 7 is outside the cause list of 3",
            ),
        ];
        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
            let _: &dyn std::error::Error = &error;
        }
    }

    #[test]
    fn concordance_errors() {
        assert_eq!(
            concordance(&["a"], &["a", "b"]),
            Err(MetricError::LengthMismatch {
                truth: 1,
                assigned: 2
            })
        );
        assert_eq!(concordance::<&str>(&[], &[]), Err(MetricError::NoDeaths));
        assert_eq!(
            concordance(&["a"], &["a"]),
            Err(MetricError::TooFewCauses { causes: 1 })
        );
        assert!(matches!(
            concordance_with_causes(&["a", "z"], &["a", "a"], &["a", "b"]),
            Err(MetricError::UnknownCause { .. })
        ));
    }
}
