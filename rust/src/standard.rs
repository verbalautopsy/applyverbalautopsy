//! The two standard measures by cause-list position: CSMF accuracy and chance-corrected
//! concordance (Murray et al. 2011, with the erratum of 2014).
//!
//! These functions take causes as indices into one cause list, as a program that has already
//! coded its data does. They check their inputs strictly, and refuse an input they would
//! otherwise have to guess about.
//!
//! - [`csmf_accuracy`] takes two CSMFs, each a distribution over the same list (summing to 1
//!   within [`SUM_TOLERANCE`]). A CSMF that sums to less leaves a fraction of the deaths
//!   indeterminate, and is refused. Redistribute that fraction, or make it a cause of its own,
//!   first.
//! - [`concordance`] takes each death's true cause and its ranked causes, best first, for any top
//!   k below the list's size. The ranking is empty for a death left without a cause, which is
//!   never concordant. It gives CCC for each cause, their mean, and the pooled value.
//!
//! Sums are exactly rounded, so neither value depends on the order of the causes or the deaths.
//! The functions at the crate's root take causes by name and compute through these.

use serde::{Deserialize, Serialize};

use crate::MetricError;
use crate::sum::{ExactSum, exact_sum};

/// How far a CSMF's total may be from 1, to allow for rounding in its making.
pub const SUM_TOLERANCE: f64 = 1e-9;

/// CSMF accuracy (Murray et al. 2011, p. 7): `1 - sum_j |truth_j - estimate_j| / (2 (1 - min_j
/// truth_j))`, over the whole cause list.
///
/// Both CSMFs use the same cause list, in the same order, with at least two causes. Each value is
/// finite and not negative, and each CSMF sums to 1 within [`SUM_TOLERANCE`]. The minimum runs
/// over the whole list, so a listed cause with no true deaths makes the denominator 2. The sum is
/// exactly rounded, and the result is kept in [0, 1], because inputs that sum to 1 only within
/// the tolerance could otherwise move it a rounding step outside.
pub fn csmf_accuracy(truth: &[f64], estimate: &[f64]) -> Result<f64, MetricError> {
    if truth.len() != estimate.len() {
        return Err(MetricError::CsmfLengths {
            truth: truth.len(),
            estimate: estimate.len(),
        });
    }
    if truth.len() < 2 {
        return Err(MetricError::TooFewCauses {
            causes: truth.len(),
        });
    }
    check_distribution(truth, "truth")?;
    check_distribution(estimate, "estimate")?;
    Ok(accuracy(truth, estimate))
}

fn check_distribution(values: &[f64], input: &'static str) -> Result<(), MetricError> {
    if let Some((j, &value)) = values
        .iter()
        .enumerate()
        .find(|(_, x)| !x.is_finite() || **x < 0.0)
    {
        return Err(MetricError::InvalidValue {
            cause: format!("{j:?}"),
            value,
        });
    }
    let total = exact_sum(values.iter().copied());
    if total < 1.0 - SUM_TOLERANCE {
        return Err(MetricError::IndeterminateShare {
            input,
            share: 1.0 - total,
        });
    }
    if total > 1.0 + SUM_TOLERANCE {
        return Err(MetricError::NotADistribution { input, total });
    }
    Ok(())
}

/// The arithmetic of CSMF accuracy, unchecked: the one implementation in the crate (the checked
/// functions here and at the root, and the metric set's legacy measure, all come here). With one
/// cause the denominator is 0 and the result is NaN.
pub(crate) fn accuracy(truth: &[f64], estimate: &[f64]) -> f64 {
    let error = exact_sum(truth.iter().zip(estimate).map(|(t, p)| (t - p).abs()));
    let min_true = truth.iter().copied().fold(f64::INFINITY, f64::min);
    // With at least two causes summing to 1, min_true <= 1/2 and the denominator is >= 1.
    (1.0 - error / (2.0 * (1.0 - min_true))).clamp(0.0, 1.0)
}

/// Chance-corrected concordance for the top k causes, for each cause and overall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Concordance {
    /// The k of top k (1 for the top cause).
    pub k: usize,
    /// N, the number of causes in the cause list.
    pub n_causes: usize,
    /// `CCC_j(k) = (s_j(k) - k/N) / (1 - k/N)` for each cause, in list order, where `s_j(k)` is
    /// the proportion of cause j's deaths whose true cause is in their top k. It is `None` for a
    /// cause with no true deaths, for which it is undefined and left out of the mean.
    pub per_cause: Vec<Option<f64>>,
    /// The mean of the defined per-cause values, each cause weighted equally (Murray et al.'s
    /// summary).
    pub mean: f64,
    /// The pooled value, `(C - k/N) / (1 - k/N)`, where C is the proportion of all deaths whose
    /// true cause is in their top k. It is the paper's formula applied to all deaths at once
    /// (nbc4va's PCCC).
    pub pooled: f64,
}

/// Chance-corrected concordance (Murray et al. 2011, p. 5, with the erratum of 2014) for the top
/// `k` causes.
///
/// `truth[i]` is death i's true cause and `ranked[i]` its ranked causes, best first. A ranking
/// may have any length; it is empty for a death left without a cause, which is never concordant.
/// Deaths are matched by position. N is `n_causes`, the size of the cause list, which may be
/// larger than the number of causes seen. The function needs `n_causes >= 2`, `1 <= k < n_causes`
/// and at least one death. Every cause is an index below `n_causes`, and no ranking repeats a
/// cause.
pub fn concordance<R: AsRef<[usize]>>(
    n_causes: usize,
    truth: &[usize],
    ranked: &[R],
    k: usize,
) -> Result<Concordance, MetricError> {
    if n_causes < 2 {
        return Err(MetricError::TooFewCauses { causes: n_causes });
    }
    if k == 0 || k >= n_causes {
        return Err(MetricError::InvalidK {
            k,
            causes: n_causes,
        });
    }
    if truth.is_empty() {
        return Err(MetricError::NoDeaths);
    }
    if ranked.len() != truth.len() {
        return Err(MetricError::LengthMismatch {
            truth: truth.len(),
            assigned: ranked.len(),
        });
    }
    let mut deaths = vec![0usize; n_causes];
    let mut hits = vec![0usize; n_causes];
    // seen[c] == i + 1 when death i's ranking has already named cause c.
    let mut seen = vec![0usize; n_causes];
    for (i, (&y, r)) in truth.iter().zip(ranked).enumerate() {
        let r = r.as_ref();
        if y >= n_causes {
            return Err(MetricError::CauseIndex {
                death: i,
                index: y,
                causes: n_causes,
            });
        }
        for &c in r {
            if c >= n_causes {
                return Err(MetricError::CauseIndex {
                    death: i,
                    index: c,
                    causes: n_causes,
                });
            }
            if seen[c] == i + 1 {
                return Err(MetricError::RepeatedCause {
                    death: i,
                    cause: format!("{c:?}"),
                });
            }
            seen[c] = i + 1;
        }
        deaths[y] += 1;
        if r.iter().take(k).any(|&c| c == y) {
            hits[y] += 1;
        }
    }
    Ok(from_counts(n_causes, k, &deaths, &hits))
}

/// The arithmetic of CCC from counts, unchecked: the one implementation in the crate.
/// `deaths[j]` is cause j's number of true deaths and `hits[j]` how many of them have j in their
/// top k. When `k >= n_causes` the chance level is 1 and the values are not finite (the metric
/// set's `mean_ccc` reports that; [`concordance`] refuses such a k).
pub(crate) fn from_counts(
    n_causes: usize,
    k: usize,
    deaths: &[usize],
    hits: &[usize],
) -> Concordance {
    // Counts below 2^53 are exact in f64. The arithmetic follows the formula's order: the share
    // first, then the correction.
    let chance = k as f64 / n_causes as f64;
    let correct = |c: f64| (c - chance) / (1.0 - chance);
    let per_cause: Vec<Option<f64>> = deaths
        .iter()
        .zip(hits)
        .map(|(&n, &h)| (n > 0).then(|| correct(h as f64 / n as f64)))
        .collect();
    let defined: Vec<f64> = per_cause.iter().flatten().copied().collect();
    let mean = if defined.iter().all(|v| v.is_finite()) {
        let mut sum = ExactSum::new();
        defined.iter().for_each(|&v| sum.add(v));
        sum.mean(defined.len()).unwrap_or(f64::NAN)
    } else {
        // Not finite (k >= N): the plain mean carries the infinity or NaN through.
        defined.iter().sum::<f64>() / defined.len() as f64
    };
    let total_deaths: usize = deaths.iter().sum();
    let total_hits: usize = hits.iter().sum();
    let pooled = correct(total_hits as f64 / total_deaths as f64);
    Concordance {
        k,
        n_causes,
        per_cause,
        mean,
        pooled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sum::tests::TestRng;

    #[test]
    fn accuracy_worked_cases() {
        let a = csmf_accuracy(&[0.5, 0.3, 0.2], &[0.4, 0.4, 0.2]).unwrap();
        assert!((a - 0.875).abs() < 1e-15);
        let a = csmf_accuracy(&[0.5, 0.5, 0.0], &[0.25, 0.25, 0.5]).unwrap();
        assert!((a - 0.5).abs() < 1e-15);
        // All of the estimate on the cause with the smallest true fraction: 0.
        let a = csmf_accuracy(&[0.5, 0.3, 0.2], &[0.0, 0.0, 1.0]).unwrap();
        assert_eq!(a, 0.0);
    }

    #[test]
    fn accuracy_invariants_on_random_csmfs() {
        let mut rng = TestRng::new(19);
        for _ in 0..1000 {
            let n = 2 + rng.below(20);
            let t = rng.distribution(n);
            let p = rng.distribution(n);
            let a = csmf_accuracy(&t, &p).unwrap();
            assert!((0.0..=1.0).contains(&a));
            assert_eq!(csmf_accuracy(&t, &t).unwrap(), 1.0);
            // The same permutation of causes in both leaves the value unchanged, bit for bit.
            let mut idx: Vec<usize> = (0..n).collect();
            rng.shuffle(&mut idx);
            let tp: Vec<f64> = idx.iter().map(|&i| t[i]).collect();
            let pp: Vec<f64> = idx.iter().map(|&i| p[i]).collect();
            assert_eq!(csmf_accuracy(&tp, &pp).unwrap().to_bits(), a.to_bits());
            // The worst estimate scores 0, never a rounding step below.
            let worst = t
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0;
            let mut w = vec![0.0; n];
            w[worst] = 1.0;
            let a = csmf_accuracy(&t, &w).unwrap();
            assert!((0.0..1e-12).contains(&a), "{a}");
        }
    }

    #[test]
    fn accuracy_one_only_when_identical() {
        let t = [0.5, 0.3, 0.2];
        let near = [0.5, 0.3 + 1e-12, 0.2 - 1e-12];
        assert!(csmf_accuracy(&t, &near).unwrap() < 1.0);
    }

    #[test]
    fn accuracy_refuses_indeterminate_and_bad_inputs() {
        // An estimate summing to 0.8 has an indeterminate share of 0.2.
        assert!(matches!(
            csmf_accuracy(&[0.5, 0.5], &[0.4, 0.4]),
            Err(MetricError::IndeterminateShare { input: "estimate", share }) if (share - 0.2).abs() < 1e-12
        ));
        assert!(matches!(
            csmf_accuracy(&[0.4, 0.4], &[0.5, 0.5]),
            Err(MetricError::IndeterminateShare { input: "truth", .. })
        ));
        // Redistributed first, it is usable.
        assert_eq!(csmf_accuracy(&[0.5, 0.5], &[0.5, 0.5]).unwrap(), 1.0);
        assert!(matches!(
            csmf_accuracy(&[0.5, 0.5], &[0.7, 0.7]),
            Err(MetricError::NotADistribution { .. })
        ));
        assert!(matches!(
            csmf_accuracy(&[0.5, 0.5], &[0.2, 0.3, 0.5]),
            Err(MetricError::CsmfLengths { .. })
        ));
        assert!(matches!(
            csmf_accuracy(&[1.0], &[1.0]),
            Err(MetricError::TooFewCauses { causes: 1 })
        ));
        assert!(matches!(
            csmf_accuracy(&[0.5, 0.5], &[1.5, -0.5]),
            Err(MetricError::InvalidValue { .. })
        ));
        assert!(csmf_accuracy(&[0.5, 0.5], &[f64::NAN, 0.5]).is_err());
        // Rounding within the tolerance is accepted.
        assert!(csmf_accuracy(&[0.5, 0.5 + 1e-12], &[0.5, 0.5]).is_ok());
    }

    #[test]
    fn concordance_worked_case_top1() {
        // Causes A, B, C; true (A, A, B, B, C); assigned (A, B, B, B, A).
        let truth = [0, 0, 1, 1, 2];
        let ranked = [vec![0], vec![1], vec![1], vec![1], vec![0]];
        let c = concordance(3, &truth, &ranked, 1).unwrap();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-15;
        assert!(close(c.per_cause[0].unwrap(), 0.25));
        assert!(close(c.per_cause[1].unwrap(), 1.0));
        assert!(close(c.per_cause[2].unwrap(), -0.5));
        assert!(close(c.mean, 0.25));
        assert!(close(c.pooled, 0.4));
        assert_eq!((c.k, c.n_causes), (1, 3));
    }

    #[test]
    fn concordance_worked_case_top2() {
        // N = 4; true (A, B); rankings (B, A) and (C, D).
        let c = concordance(4, &[0, 1], &[vec![1, 0], vec![2, 3]], 2).unwrap();
        assert_eq!(c.per_cause, vec![Some(1.0), Some(-1.0), None, None]);
        assert_eq!(c.mean, 0.0);
        assert_eq!(c.pooled, 0.0);
    }

    #[test]
    fn top_k_beyond_three_and_deaths_without_a_cause() {
        // N = 6, k = 4: the true cause fourth in one ranking, absent from another, and one death
        // left without a cause.
        let truth = [0, 0, 0];
        let ranked = [vec![5, 4, 3, 0], vec![1, 2], vec![]];
        let c = concordance(6, &truth, &ranked, 4).unwrap();
        let chance = 4.0 / 6.0;
        let want = (1.0 / 3.0 - chance) / (1.0 - chance);
        assert!((c.per_cause[0].unwrap() - want).abs() < 1e-15);
        assert!((c.pooled - want).abs() < 1e-15);
    }

    #[test]
    fn one_cause_with_deaths_has_a_mean() {
        let c = concordance(5, &[2, 2], &[vec![2], vec![0]], 1).unwrap();
        let want = (0.5 - 0.2) / 0.8;
        assert!((c.mean - want).abs() < 1e-15);
        assert_eq!(c.per_cause.iter().flatten().count(), 1);
    }

    #[test]
    fn perfect_method_scores_one() {
        let mut rng = TestRng::new(23);
        let n = 8;
        let truth: Vec<usize> = (0..200).map(|_| rng.below(n)).collect();
        let ranked: Vec<Vec<usize>> = truth.iter().map(|&y| vec![y]).collect();
        let c = concordance(n, &truth, &ranked, 1).unwrap();
        assert!(c.per_cause.iter().flatten().all(|&v| v == 1.0));
        assert_eq!(c.mean, 1.0);
        assert_eq!(c.pooled, 1.0);
    }

    #[test]
    fn bounds_order_and_monotone_hits() {
        let mut rng = TestRng::new(29);
        for _ in 0..200 {
            let n = 2 + rng.below(10);
            let m = 1 + rng.below(60);
            let truth: Vec<usize> = (0..m).map(|_| rng.below(n)).collect();
            let mut ranked: Vec<Vec<usize>> = (0..m)
                .map(|_| {
                    let mut r: Vec<usize> = (0..n).collect();
                    rng.shuffle(&mut r);
                    r.truncate(rng.below(n + 1)); // some deaths without a cause, or short
                    r
                })
                .collect();
            let mut previous_pooled_hits = 0.0;
            for k in 1..n {
                let c = concordance(n, &truth, &ranked, k).unwrap();
                let lo = -(k as f64) / (n - k) as f64;
                for v in c.per_cause.iter().flatten() {
                    assert!(*v >= lo - 1e-12 && *v <= 1.0 + 1e-12);
                }
                // Hits never fall as k grows: recover C from the pooled value.
                let chance = k as f64 / n as f64;
                let hits = c.pooled * (1.0 - chance) + chance;
                assert!(hits >= previous_pooled_hits - 1e-12);
                previous_pooled_hits = hits;
            }
            // Shuffling deaths (keeping pairs together) changes nothing, bit for bit.
            let reference = concordance(n, &truth, &ranked, 1).unwrap();
            let mut pairs: Vec<(usize, Vec<usize>)> =
                truth.iter().copied().zip(ranked.drain(..)).collect();
            rng.shuffle(&mut pairs);
            let (t2, r2): (Vec<usize>, Vec<Vec<usize>>) = pairs.into_iter().unzip();
            assert_eq!(concordance(n, &t2, &r2, 1).unwrap(), reference);
        }
    }

    #[test]
    fn relabelling_causes_permutes_per_cause_values() {
        let truth = [0, 0, 1, 2, 2, 2];
        let ranked = [vec![0], vec![2], vec![1], vec![2], vec![0], vec![2]];
        let a = concordance(3, &truth, &ranked, 1).unwrap();
        let relabel = [2, 0, 1]; // old cause i becomes relabel[i]
        let t2: Vec<usize> = truth.iter().map(|&y| relabel[y]).collect();
        let r2: Vec<Vec<usize>> = ranked
            .iter()
            .map(|r| r.iter().map(|&c| relabel[c]).collect())
            .collect();
        let b = concordance(3, &t2, &r2, 1).unwrap();
        for old in 0..3 {
            assert_eq!(a.per_cause[old], b.per_cause[relabel[old]]);
        }
        assert_eq!(a.pooled, b.pooled);
    }

    #[test]
    fn not_finite_when_k_reaches_n() {
        // Only through the unchecked arithmetic (the metric set's mean_ccc); concordance refuses.
        let c = from_counts(3, 3, &[2, 1, 0], &[2, 0, 0]);
        assert!(c.per_cause[0].unwrap().is_nan());
        assert_eq!(c.per_cause[1], Some(f64::NEG_INFINITY));
        assert!(c.mean.is_nan());
    }

    #[test]
    fn concordance_errors() {
        let r = [vec![0]];
        assert!(matches!(
            concordance(1, &[0], &r, 1),
            Err(MetricError::TooFewCauses { .. })
        ));
        assert!(matches!(
            concordance(3, &[0], &r, 0),
            Err(MetricError::InvalidK { .. })
        ));
        assert!(matches!(
            concordance(3, &[0], &r, 3),
            Err(MetricError::InvalidK { .. })
        ));
        let none: [Vec<usize>; 0] = [];
        assert!(matches!(
            concordance(3, &[], &none, 1),
            Err(MetricError::NoDeaths)
        ));
        assert!(matches!(
            concordance(3, &[5], &r, 1),
            Err(MetricError::CauseIndex { index: 5, .. })
        ));
        assert!(matches!(
            concordance(3, &[0], &[vec![0, 7]], 1),
            Err(MetricError::CauseIndex { index: 7, .. })
        ));
        assert!(matches!(
            concordance(3, &[0], &[vec![1, 1]], 1),
            Err(MetricError::RepeatedCause { death: 0, .. })
        ));
        // A cause may appear in different deaths' rankings.
        assert!(concordance(3, &[0, 1], &[vec![1, 0], vec![1, 0]], 1).is_ok());
        assert!(matches!(
            concordance(3, &[0, 1], &r, 1),
            Err(MetricError::LengthMismatch { .. })
        ));
    }
}
