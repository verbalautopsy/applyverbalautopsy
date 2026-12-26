//! Comparing methods: paired differences on common draws, the probability of dominance on every
//! axis (version 1's two levels, version 2's three axes), and the corrected resampled t interval
//! for differences over overlapping splits.

use serde::Serialize;

use super::dist::dirichlet;
use super::error::{MetricsError, Result, value_error};
use super::joint::Curve;
use super::rng::{Purpose, StreamKey};
use super::special::{mean, std_dev, t_quantile};

/// A paired difference in mean joint gain.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PairedDifference {
    /// Mean joint gain of A minus B.
    pub difference: f64,
    /// Its Monte Carlo standard error.
    pub se: f64,
    /// The difference at each scale of A's curve.
    pub by_scale: Vec<f64>,
}

/// Mean joint gain of A minus B, on the draws they share (score both with the same seed and
/// split). Each scale's difference is (E e_B − E e_A) / E r over common draws. Exact scales have
/// no simulation error.
pub fn paired_difference(a: &Curve, b: &Curve) -> Result<PairedDifference> {
    let mut rows = Vec::with_capacity(a.scales.len());
    for sa in &a.scales {
        let sb = b.at(sa.m).ok_or_else(|| MetricsError::NotPaired {
            scale: sa.m.to_string(),
        })?;
        if sa.exact && sb.exact {
            rows.push((sa.gain - sb.gain, 0.0));
            continue;
        }
        if sa.errors.is_empty() || sb.errors.is_empty() || sa.reference != sb.reference {
            return Err(MetricsError::NotPaired {
                scale: sa.m.to_string(),
            });
        }
        let k = sa.errors.len().min(sb.errors.len());
        let diff: Vec<f64> = sb.errors[..k]
            .iter()
            .zip(&sa.errors[..k])
            .map(|(eb, ea)| (eb - ea) / sa.reference)
            .collect();
        rows.push((mean(&diff), std_dev(&diff) / (k as f64).sqrt()));
    }
    let by_scale: Vec<f64> = rows.iter().map(|r| r.0).collect();
    Ok(PairedDifference {
        difference: mean(&by_scale),
        se: rows.iter().map(|r| r.1 * r.1).sum::<f64>().sqrt() / rows.len() as f64,
        by_scale,
    })
}

/// The probability that one method beats another on every axis.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dominance {
    /// The proportion of units in which A is better on every axis.
    pub a_dominates: f64,
    /// The proportion in which B is.
    pub b_dominates: f64,
    /// The proportion in which neither is.
    pub neither: f64,
    /// The posterior probability that A dominates in the largest proportion of units.
    pub p_a_most: f64,
    /// The same for B.
    pub p_b_most: f64,
    /// The same for neither.
    pub p_neither_most: f64,
    /// The number of units.
    pub units: usize,
    /// The Dirichlet prior on the three proportions.
    pub prior: [f64; 3],
}

/// The probability that one method beats another on every axis.
///
/// `a` and `b` hold each method's values in the same units (sites or splits). The values are
/// either version 1's two levels (the individual gain SCA₁ and the CSMF gain JG(∞)) or version
/// 2's three axes (I, P, R). A dominates in a unit when it is better on every axis.
///
/// The result gives the proportions of units in which A dominates, B dominates, and neither
/// does. It also gives the probability that each of the three is the largest, under a Dirichlet
/// posterior whose parameters are the counts plus `prior` (Dirichlet(1, 1, 1) by the
/// specification). Use the posterior over independent units, such as sites. Over overlapping
/// splits the proportions are descriptive.
pub fn dominance<const N: usize>(
    a: &[[f64; N]],
    b: &[[f64; N]],
    prior: [f64; 3],
    draws: usize,
    seed: u64,
) -> Result<Dominance> {
    if a.len() != b.len() || a.is_empty() {
        return Err(MetricsError::Shape {
            what: "a and b",
            expected: "the same number of units, at least one".into(),
            got: format!("{} and {}", a.len(), b.len()),
        });
    }
    if prior.iter().any(|p| !(p.is_finite() && *p > 0.0)) || draws == 0 {
        return Err(value_error(
            "the prior and draws",
            "the prior must be finite and > 0, with at least one draw",
        ));
    }
    let mut counts = [0.0f64; 3];
    for (x, y) in a.iter().zip(b) {
        let k = if x.iter().zip(y).all(|(p, q)| p > q) {
            0
        } else if x.iter().zip(y).all(|(p, q)| q > p) {
            1
        } else {
            2
        };
        counts[k] += 1.0;
    }
    let alpha = [
        counts[0] + prior[0],
        counts[1] + prior[1],
        counts[2] + prior[2],
    ];
    let key = StreamKey::new(seed, 0);
    let mut theta = [0.0; 3];
    let mut largest = [0usize; 3];
    for k in 0..draws {
        let mut s = key.stream(0, Purpose::Dominance, k as u64)?;
        dirichlet(&alpha, &mut s, &mut theta);
        let top = (0..3).fold(0, |best, i| if theta[i] > theta[best] { i } else { best });
        largest[top] += 1;
    }
    let units = a.len();
    let share = |c: f64| c / units as f64;
    let p = |c: usize| c as f64 / draws as f64;
    Ok(Dominance {
        a_dominates: share(counts[0]),
        b_dominates: share(counts[1]),
        neither: share(counts[2]),
        p_a_most: p(largest[0]),
        p_b_most: p(largest[1]),
        p_neither_most: p(largest[2]),
        units,
        prior,
    })
}

/// An interval for the mean of per-split differences.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CorrectedInterval {
    /// The mean difference.
    pub mean: f64,
    /// Its corrected standard error.
    pub se: f64,
    /// The lower end.
    pub lo: f64,
    /// The upper end.
    pub hi: f64,
    /// The level.
    pub level: f64,
}

/// Interval for the mean of per-split differences, corrected for the overlap between splits.
///
/// Nadeau and Bengio's corrected resampled t: the variance of the mean is
/// (1/k + n_test/n_train) times the variance of the k differences, with t on k − 1 degrees of
/// freedom. Benavoli et al.'s Bayesian correlated t gives the same interval as a posterior.
pub fn corrected_interval(
    diffs: &[f64],
    test_fraction: f64,
    level: f64,
) -> Result<CorrectedInterval> {
    let k = diffs.len();
    if k < 2 || !(test_fraction > 0.0 && test_fraction < 1.0) {
        return Err(value_error(
            "the differences and test fraction",
            "need at least two splits and 0 < test_fraction < 1",
        ));
    }
    if !(level > 0.0 && level < 1.0) {
        return Err(value_error(format!("level {level}"), "must lie in (0, 1)"));
    }
    let rho = test_fraction / (1.0 - test_fraction);
    let sd = std_dev(diffs);
    let se = ((1.0 / k as f64 + rho) * sd * sd).sqrt();
    let half = t_quantile((1.0 + level) / 2.0, (k - 1) as f64)? * se;
    let m = mean(diffs);
    Ok(CorrectedInterval {
        mean: m,
        se,
        lo: m - half,
        hi: m + half,
        level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrected_interval_by_hand() {
        // Differences 1, 2, 3: mean 2, variance 1; a quarter for testing: rho = 1/3;
        // se = sqrt(1/3 + 1/3); t(0.975, 2) = 4.302653.
        let c = corrected_interval(&[1.0, 2.0, 3.0], 0.25, 0.95).unwrap();
        let se = (2.0f64 / 3.0).sqrt();
        assert!((c.se - se).abs() < 1e-15);
        assert!((c.hi - (2.0 + 4.302_652_729_696_142 * se)).abs() < 1e-9);
        assert!(corrected_interval(&[1.0], 0.25, 0.95).is_err());
    }

    #[test]
    fn dominance_counts() {
        let a = [[0.5, 0.5], [0.4, 0.6], [0.3, 0.1]];
        let b = [[0.4, 0.4], [0.5, 0.5], [0.4, 0.2]];
        let d = dominance(&a, &b, [1.0, 1.0, 1.0], 20_000, 0).unwrap();
        assert!((d.a_dominates - 1.0 / 3.0).abs() < 1e-15);
        assert!((d.b_dominates - 1.0 / 3.0).abs() < 1e-15);
        assert!((d.neither - 1.0 / 3.0).abs() < 1e-15);
        // Symmetric counts: each share is largest about a third of the time.
        for p in [d.p_a_most, d.p_b_most, d.p_neither_most] {
            assert!((p - 1.0 / 3.0).abs() < 0.02, "{p}");
        }
        assert!(dominance(&a, &b[..2], [1.0; 3], 10, 0).is_err());
    }

    #[test]
    fn dominance_on_three_axes() {
        // A better on all three in the first unit only; B in the second; mixed in the third
        // and fourth (a tie on one axis is not dominance).
        let a = [
            [0.5, 0.5, 0.5],
            [0.1, 0.1, 0.1],
            [0.5, 0.1, 0.5],
            [0.5, 0.5, 0.4],
        ];
        let b = [
            [0.4, 0.4, 0.4],
            [0.2, 0.2, 0.2],
            [0.4, 0.2, 0.4],
            [0.4, 0.4, 0.4],
        ];
        let d = dominance(&a, &b, [1.0, 1.0, 1.0], 1000, 0).unwrap();
        assert_eq!((d.a_dominates, d.b_dominates, d.neither), (0.25, 0.25, 0.5));
        // The posterior draws depend only on the counts, the prior and the seed: the same
        // counts on two axes give the same probabilities.
        let a2 = [[0.5, 0.5], [0.1, 0.1], [0.5, 0.1], [0.5, 0.4]];
        let b2 = [[0.4, 0.4], [0.2, 0.2], [0.4, 0.2], [0.4, 0.4]];
        assert_eq!(dominance(&a2, &b2, [1.0; 3], 1000, 0).unwrap(), d);
    }
}
