//! Top-cause rules: ranking causes, and reporting up to `m` causes with an indeterminate
//! remainder.
//!
//! Concept note: `docs/concepts/core/top-cause-rules.md`.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::SUM_TOLERANCE;
use crate::error::{Error, Result};
use crate::numeric::exact_sum;

/// Two likelihoods this close to each other, relative to the larger, are equal (DR-015). In
/// InterVA's model exact ties, and causes at exactly half the first, are common; which side of the
/// comparison they fell on would otherwise depend on the last bit of a sum.
pub const TIE_TOLERANCE: f64 = 1e-9;

/// `a >= b`, but for rounding.
fn reaches(a: f64, b: f64) -> bool {
    a >= b * (1.0 - TIE_TOLERANCE)
}

/// One reported cause: its index in the cause list and its likelihood.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ReportedCause {
    pub cause: usize,
    pub likelihood: f64,
}

/// What was reported for one death: causes best first, and the share not attributed to any
/// of them. Invariants: causes distinct; likelihoods in (0, 1] and non-increasing (but for
/// [`TIE_TOLERANCE`]);
/// indeterminate in [0, 1]; likelihoods plus indeterminate sum to 1 (within
/// [`SUM_TOLERANCE`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "AssignmentRaw")]
pub struct Assignment {
    causes: Vec<ReportedCause>,
    indeterminate: f64,
}

#[derive(Deserialize)]
struct AssignmentRaw {
    causes: Vec<ReportedCause>,
    indeterminate: f64,
}

impl TryFrom<AssignmentRaw> for Assignment {
    type Error = Error;
    fn try_from(raw: AssignmentRaw) -> Result<Self> {
        Self::new(raw.causes, raw.indeterminate)
    }
}

impl Assignment {
    /// Builds an assignment, checking the invariants.
    pub fn new(causes: Vec<ReportedCause>, indeterminate: f64) -> Result<Self> {
        let context = "assignment";
        check_unit(context, indeterminate)?;
        let mut seen = HashSet::new();
        for (i, c) in causes.iter().enumerate() {
            if !(c.likelihood.is_finite() && c.likelihood > 0.0 && c.likelihood <= 1.0) {
                return Err(Error::OutOfRange {
                    context: format!("{context}: likelihood of a reported cause (must be > 0)"),
                    value: c.likelihood,
                    min: 0.0,
                    max: 1.0,
                });
            }
            if !seen.insert(c.cause) {
                return Err(Error::RepeatedCause {
                    context: context.into(),
                    index: c.cause,
                });
            }
            if i > 0 && !reaches(causes[i - 1].likelihood, c.likelihood) {
                return Err(Error::Unsorted {
                    context: context.into(),
                });
            }
        }
        let total = exact_sum(causes.iter().map(|c| c.likelihood).chain([indeterminate]));
        if (total - 1.0).abs() > SUM_TOLERANCE {
            return Err(Error::NotNormalised {
                context: context.into(),
                sum: total,
            });
        }
        Ok(Self {
            causes,
            indeterminate,
        })
    }

    /// One cause with likelihood 1 (single-cause methods, such as Tariff).
    pub fn single(cause: usize) -> Self {
        Self {
            causes: vec![ReportedCause {
                cause,
                likelihood: 1.0,
            }],
            indeterminate: 0.0,
        }
    }

    /// No cause: the whole death is indeterminate.
    pub fn indeterminate() -> Self {
        Self {
            causes: Vec::new(),
            indeterminate: 1.0,
        }
    }

    pub fn causes(&self) -> &[ReportedCause] {
        &self.causes
    }

    pub fn indeterminate_share(&self) -> f64 {
        self.indeterminate
    }

    /// The reported causes' indices, best first (a ranking for concordance).
    pub fn ranking(&self) -> Vec<usize> {
        self.causes.iter().map(|c| c.cause).collect()
    }
}

/// Causes with positive probability, best first; ties keep cause-list order.
///
/// Fails on an empty vector or a negative or non-finite value. All zeros give an empty
/// ranking.
pub fn rank(probabilities: &[f64]) -> Result<Vec<usize>> {
    check_scores(probabilities)?;
    let mut order: Vec<usize> = (0..probabilities.len())
        .filter(|&k| probabilities[k] > 0.0)
        .collect();
    // Stable sort, descending by value: equal values keep their list order.
    order.sort_by(|&a, &b| probabilities[b].total_cmp(&probabilities[a]));
    Ok(order)
}

/// The first `min(k, number of positive causes)` causes of [`rank`]. `k` must be at least 1;
/// a `k` above the number of causes is allowed (it gives every positive cause).
pub fn top_k(probabilities: &[f64], k: usize) -> Result<Vec<usize>> {
    if k == 0 {
        return Err(Error::InvalidK {
            k,
            n_causes: probabilities.len(),
        });
    }
    let mut order = rank(probabilities)?;
    order.truncate(k);
    Ok(order)
}

/// A reporting rule: at most `max_causes` causes; none unless the first reaches
/// `min_first`; a later cause only if it reaches `min_ratio` times the first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReportingRule {
    max_causes: usize,
    min_first: f64,
    min_ratio: f64,
}

impl ReportingRule {
    /// InterVA's rule (Byass et al. 2012): up to three causes; indeterminate unless the
    /// first reaches 0.4; later causes only if at least half the first.
    pub const INTERVA: ReportingRule = ReportingRule {
        max_causes: 3,
        min_first: 0.4,
        min_ratio: 0.5,
    };

    /// The single most likely cause, reported with its probability.
    pub const TOP_CAUSE: ReportingRule = ReportingRule {
        max_causes: 1,
        min_first: 0.0,
        min_ratio: 1.0,
    };

    /// A rule; `max_causes >= 1`, `min_first` and `min_ratio` in [0, 1].
    pub fn new(max_causes: usize, min_first: f64, min_ratio: f64) -> Result<Self> {
        if max_causes == 0 {
            return Err(Error::InvalidRule {
                reason: "max_causes must be at least 1".into(),
            });
        }
        for (name, v) in [("min_first", min_first), ("min_ratio", min_ratio)] {
            if !(0.0..=1.0).contains(&v) {
                return Err(Error::InvalidRule {
                    reason: format!("{name} = {v} is not in [0, 1]"),
                });
            }
        }
        Ok(Self {
            max_causes,
            min_first,
            min_ratio,
        })
    }

    pub fn max_causes(&self) -> usize {
        self.max_causes
    }

    pub fn min_first(&self) -> f64 {
        self.min_first
    }

    pub fn min_ratio(&self) -> f64 {
        self.min_ratio
    }

    /// Applies the rule to a death's distribution over causes (which must sum to 1).
    /// The values are not rounded; those within [`TIE_TOLERANCE`] of each other are equal, and
    /// equal causes go in the order of the cause list.
    pub fn apply(&self, probabilities: &[f64]) -> Result<Assignment> {
        check_scores(probabilities)?;
        let total = exact_sum(probabilities.iter().copied());
        if (total - 1.0).abs() > SUM_TOLERANCE {
            return Err(Error::NotNormalised {
                context: "reporting rule input".into(),
                sum: total,
            });
        }
        let mut left = rank(probabilities)?;
        let Some(&first) = left.first() else {
            return Ok(Assignment::indeterminate());
        };
        let p1 = probabilities[first];
        if !reaches(p1, self.min_first) {
            return Ok(Assignment::indeterminate());
        }
        let mut causes = Vec::with_capacity(self.max_causes.min(left.len()));
        while causes.len() < self.max_causes {
            let Some(&best) = left.first() else { break };
            let best = probabilities[best];
            if !causes.is_empty() && !reaches(best, self.min_ratio * p1) {
                break;
            }
            // The first in the cause list of those that tie with the best left.
            let ties = left
                .iter()
                .take_while(|&&k| reaches(probabilities[k], best));
            let (at, &cause) = ties
                .enumerate()
                .min_by_key(|(_, k)| **k)
                .expect("the best ties with itself");
            left.remove(at);
            causes.push(ReportedCause {
                cause,
                likelihood: probabilities[cause],
            });
        }
        let reported = exact_sum(causes.iter().map(|c| c.likelihood));
        // Clamp only the rounding residue: `reported` exceeds 1 by at most SUM_TOLERANCE.
        let indeterminate = (1.0 - reported).max(0.0);
        Ok(Assignment {
            causes,
            indeterminate,
        })
    }
}

fn check_unit(context: &str, value: f64) -> Result<()> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(Error::OutOfRange {
            context: context.into(),
            value,
            min: 0.0,
            max: 1.0,
        })
    }
}

fn check_scores(values: &[f64]) -> Result<()> {
    if values.is_empty() {
        return Err(Error::Empty {
            context: "cause probabilities".into(),
        });
    }
    for &v in values {
        if !(v.is_finite() && v >= 0.0) {
            return Err(Error::OutOfRange {
                context: "cause probabilities".into(),
                value: v,
                min: 0.0,
                max: f64::INFINITY,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numeric::tests::TestRng;

    fn causes_of(a: &Assignment) -> Vec<(usize, f64)> {
        a.causes().iter().map(|c| (c.cause, c.likelihood)).collect()
    }

    #[test]
    fn ranking_breaks_ties_by_list_order() {
        // (0.3, 0.4, 0.3) ranks causes 2, 1, 3 (1-based).
        assert_eq!(rank(&[0.3, 0.4, 0.3]).unwrap(), vec![1, 0, 2]);
        assert_eq!(rank(&[0.0, 0.5, 0.0, 0.5]).unwrap(), vec![1, 3]);
        assert_eq!(rank(&[0.0, 0.0]).unwrap(), Vec::<usize>::new());
        assert_eq!(top_k(&[0.1, 0.6, 0.3], 2).unwrap(), vec![1, 2]);
        assert_eq!(top_k(&[0.0, 1.0, 0.0], 3).unwrap(), vec![1]);
        // More than there are causes: every positive cause.
        assert_eq!(top_k(&[0.2, 0.8], 5).unwrap(), vec![1, 0]);
        assert_eq!(
            top_k(&[0.2, 0.8], 0).unwrap_err(),
            Error::InvalidK { k: 0, n_causes: 2 }
        );
    }

    #[test]
    fn ranking_rejects_bad_input() {
        assert!(rank(&[]).is_err());
        assert!(rank(&[0.5, -0.1]).is_err());
        assert!(rank(&[f64::NAN]).is_err());
        assert!(rank(&[f64::INFINITY]).is_err());
    }

    #[test]
    fn ranking_invariants_on_random_vectors() {
        let mut rng = TestRng::new(11);
        for _ in 0..500 {
            let n = 1 + rng.below(12);
            // Draw values from a small set so that ties are common.
            let p: Vec<f64> = (0..n).map(|_| [0.0, 0.1, 0.2, 0.3][rng.below(4)]).collect();
            let r = rank(&p).unwrap();
            assert_eq!(r.len(), p.iter().filter(|&&x| x > 0.0).count());
            for w in r.windows(2) {
                assert!(p[w[0]] > p[w[1]] || (p[w[0]] == p[w[1]] && w[0] < w[1]));
            }
        }
    }

    #[test]
    fn interva_rule_worked_cases() {
        let rule = ReportingRule::INTERVA;
        // Second cause reaches half the first; the third does not.
        let a = rule.apply(&[0.50, 0.30, 0.15, 0.05]).unwrap();
        assert_eq!(causes_of(&a), vec![(0, 0.50), (1, 0.30)]);
        assert!((a.indeterminate_share() - 0.20).abs() < 1e-15);
        // First cause below 0.4: indeterminate.
        let a = rule.apply(&[0.39, 0.35, 0.26]).unwrap();
        assert!(a.causes().is_empty());
        assert_eq!(a.indeterminate_share(), 1.0);
        // Ties at the ratio are reported; at most three causes, ties by list order.
        let a = rule.apply(&[0.2, 0.4, 0.2, 0.2]).unwrap();
        assert_eq!(causes_of(&a), vec![(1, 0.4), (0, 0.2), (2, 0.2)]);
        assert!((a.indeterminate_share() - 0.2).abs() < 1e-15);
        // Exactly at the 0.4 threshold: reported (the paper's "at least 0.4").
        let a = rule.apply(&[0.4, 0.6 - 0.35, 0.35]).unwrap();
        assert_eq!(a.causes()[0].likelihood, 0.4);
    }

    #[test]
    fn top_cause_rule() {
        let a = ReportingRule::TOP_CAUSE.apply(&[0.2, 0.5, 0.3]).unwrap();
        assert_eq!(causes_of(&a), vec![(1, 0.5)]);
        assert_eq!(a.indeterminate_share(), 0.5);
        let a = ReportingRule::TOP_CAUSE.apply(&[0.0, 1.0]).unwrap();
        assert_eq!(a.indeterminate_share(), 0.0);
    }

    #[test]
    fn rule_invariants_on_random_vectors() {
        let mut rng = TestRng::new(5);
        for _ in 0..500 {
            let n = 1 + rng.below(20);
            let p = rng.distribution(n);
            let a = ReportingRule::INTERVA.apply(&p).unwrap();
            let r = rank(&p).unwrap();
            // Reported causes are a prefix of the ranking, at most three.
            assert!(a.causes().len() <= 3);
            assert_eq!(a.ranking(), r[..a.causes().len()].to_vec());
            assert!((0.0..=1.0).contains(&a.indeterminate_share()));
            // The checked constructor accepts what the rule produced.
            assert!(Assignment::new(a.causes().to_vec(), a.indeterminate_share()).is_ok());
        }
    }

    #[test]
    fn near_ties_and_near_halves_are_exact_ones() {
        let e = 1e-13;
        // 0.4 but for rounding is 0.4; the later cause that is a hair larger does not go first.
        let a = ReportingRule::INTERVA
            .apply(&[0.4 - e, 0.2 - e, 0.4, 0.2 * e, 2.0 * e - 0.2 * e, 0.0])
            .unwrap();
        assert_eq!(a.ranking(), [0, 2, 1]);
        // Not a tie: one part in a million.
        let a = ReportingRule::INTERVA
            .apply(&[0.45, 0.450001, 0.099999])
            .unwrap();
        assert_eq!(a.ranking(), [1, 0]);
    }

    #[test]
    fn rule_rejects_bad_input_and_parameters() {
        assert!(ReportingRule::INTERVA.apply(&[0.5, 0.4]).is_err()); // sums to 0.9
        assert!(ReportingRule::new(0, 0.4, 0.5).is_err());
        assert!(ReportingRule::new(3, 1.5, 0.5).is_err());
        assert!(ReportingRule::new(3, 0.4, -0.1).is_err());
        assert_eq!(
            ReportingRule::new(3, 0.4, 0.5).unwrap(),
            ReportingRule::INTERVA
        );
    }

    #[test]
    fn assignment_checks() {
        let rc = |cause, likelihood| ReportedCause { cause, likelihood };
        assert!(Assignment::new(vec![rc(0, 0.6), rc(1, 0.3)], 0.1).is_ok());
        assert!(Assignment::new(vec![rc(0, 0.3), rc(1, 0.6)], 0.1).is_err()); // unsorted
        assert!(Assignment::new(vec![rc(0, 0.6), rc(0, 0.3)], 0.1).is_err()); // repeated
        assert!(Assignment::new(vec![rc(0, 0.6)], 0.1).is_err()); // sums to 0.7
        assert!(Assignment::new(vec![rc(0, 0.0)], 1.0).is_err()); // zero likelihood
        assert!(Assignment::new(vec![], 1.0).is_ok());
        assert_eq!(Assignment::single(4).ranking(), vec![4]);
    }
}
