//! # applyverbalautopsy
//!
//! AVA ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. It is
//! in development at <https://verbalautopsy.org>. This first, small release provides the two
//! accuracy measures in standard use for VA methods (Murray et al. 2011):
//!
//! - [`csmf_accuracy`] compares an estimated cause-specific mortality fraction (CSMF) with the
//!   true one;
//! - [`concordance`] gives the chance-corrected concordance (CCC) of the cause assigned to each
//!   death with its true cause, for each cause and as their mean;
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
//! Both measures depend on the cause list, not only on the deaths: CSMF accuracy through the
//! smallest true fraction, and concordance through the chance level 1/J for J causes. The plain
//! functions take the cause list to be every cause that appears in either input. When the study's
//! cause list has causes that appear in neither, use [`csmf_accuracy_with_causes`] or
//! [`concordance_with_causes`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Debug};

/// Why a measure could not be computed.
#[derive(Debug, Clone, PartialEq)]
pub enum MetricError {
    /// A fraction or count is negative, infinite or not a number.
    InvalidValue {
        /// The cause, as written by `Debug`.
        cause: String,
        /// The value given for it.
        value: f64,
    },
    /// An input's fractions or counts add up to zero, or to more than a float can hold.
    BadTotal {
        /// Which input: `"truth"` or `"estimate"`.
        input: &'static str,
    },
    /// The measure needs at least two causes in the cause list.
    TooFewCauses {
        /// How many causes the cause list has.
        causes: usize,
    },
    /// The true and the assigned causes are lists of different lengths.
    LengthMismatch {
        /// Number of true causes.
        truth: usize,
        /// Number of assigned causes.
        assigned: usize,
    },
    /// No deaths were given.
    NoDeaths,
    /// A cause in the input is not in the cause list given.
    UnknownCause {
        /// The cause, as written by `Debug`.
        cause: String,
    },
}

impl fmt::Display for MetricError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidValue { cause, value } => write!(
                f,
                "cause {cause}: {value} is not a non-negative, finite fraction or count"
            ),
            Self::BadTotal { input } => write!(
                f,
                "the {input} fractions or counts must add up to a positive, finite total"
            ),
            Self::TooFewCauses { causes } => write!(
                f,
                "the cause list has {causes} cause(s); the measure needs at least two"
            ),
            Self::LengthMismatch { truth, assigned } => write!(
                f,
                "{truth} true causes but {assigned} assigned causes; there must be one of each per death"
            ),
            Self::NoDeaths => write!(f, "no deaths were given"),
            Self::UnknownCause { cause } => write!(f, "cause {cause} is not in the cause list"),
        }
    }
}

impl std::error::Error for MetricError {}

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
/// case) to 1 (a perfect estimate).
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
    let mut error = 0.0;
    let mut smallest = f64::INFINITY;
    for cause in causes {
        let t = truth.get(cause).copied().unwrap_or(0.0);
        let e = estimate.get(cause).copied().unwrap_or(0.0);
        error += (e - t).abs();
        smallest = smallest.min(t);
    }
    // With two or more causes the smallest true fraction is at most 1/2, so the denominator is
    // at least 1.
    Ok(1.0 - error / (2.0 * (1.0 - smallest)))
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
    /// CCC for each cause with at least one true death: `(s_j - 1/J) / (1 - 1/J)`, where `s_j`
    /// is the share of cause `j`'s deaths that were assigned to `j`.
    pub by_cause: BTreeMap<K, f64>,
    /// The mean of `by_cause`, each cause weighted equally (Murray et al. 2011, p. 6).
    pub mean: f64,
    /// J, the number of causes in the cause list. Assigning causes at random scores 1/J.
    pub causes: usize,
}

/// Chance-corrected concordance (Murray et al. 2011, p. 5, as corrected by the erratum of 2014):
/// for each cause `j` with true deaths, `CCC_j = (TP_j / (TP_j + FN_j) - 1/J) / (1 - 1/J)`.
///
/// `truth[i]` and `assigned[i]` are the true and assigned causes of death `i`. CCC is 1 when
/// every death of the cause is assigned correctly, 0 at the level of random assignment, and at
/// least `-1/(J-1)`. The cause list is every cause in either input.
pub fn concordance<K: Ord + Clone + Debug>(
    truth: &[K],
    assigned: &[K],
) -> Result<Concordance<K>, MetricError> {
    let list: BTreeSet<K> = truth.iter().chain(assigned).cloned().collect();
    concordance_over(truth, assigned, list.len())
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
    concordance_over(truth, assigned, list.len())
}

fn concordance_over<K: Ord + Clone>(
    truth: &[K],
    assigned: &[K],
    causes: usize,
) -> Result<Concordance<K>, MetricError> {
    if truth.len() != assigned.len() {
        return Err(MetricError::LengthMismatch {
            truth: truth.len(),
            assigned: assigned.len(),
        });
    }
    if truth.is_empty() {
        return Err(MetricError::NoDeaths);
    }
    if causes < 2 {
        return Err(MetricError::TooFewCauses { causes });
    }
    // For each true cause: (its deaths, those assigned to it).
    let mut tally: BTreeMap<&K, (usize, usize)> = BTreeMap::new();
    for (t, a) in truth.iter().zip(assigned) {
        let entry = tally.entry(t).or_insert((0, 0));
        entry.0 += 1;
        if t == a {
            entry.1 += 1;
        }
    }
    let chance = 1.0 / causes as f64;
    let by_cause: BTreeMap<K, f64> = tally
        .into_iter()
        .map(|(cause, (deaths, correct))| {
            let share = correct as f64 / deaths as f64;
            (cause.clone(), (share - chance) / (1.0 - chance))
        })
        .collect();
    let mean = by_cause.values().sum::<f64>() / by_cause.len() as f64;
    Ok(Concordance {
        by_cause,
        mean,
        causes,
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
