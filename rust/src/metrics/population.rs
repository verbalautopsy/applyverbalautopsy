//! Further population measures (interval gain and coverage, relative-error gain and the tree
//! error), and the legacy CSMF accuracy as published.

use serde::Serialize;

use super::deaths::Deaths;
use super::design::Design;
use super::dist::{categorical_cumulative, flat_dirichlet, position};
use super::error::{MetricsError, Result};
use super::joint::{Rule, outputs};
use super::parallel::{KeepGoing, Workers, per_check};
use super::reference::{chance_csmf_accuracy_on, interval_score, reference_interval_score};
use super::rng::{Purpose, StreamKey};
use super::special::{mean, median};

/// Flaxman et al.'s chance level of CSMF accuracy, 1 − 1/e to three places.
pub const FLAXMAN_CHANCE: f64 = 0.632;

/// The number of draws for the design's chance level of CSMF accuracy (drawn with seed 0).
pub const CHANCE_DRAWS: usize = 400_000;

/// Interval gain and coverage of CSMF intervals.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IntervalGain {
    /// 1 − E[Σ_j S_j] / E[Σ_j S_j(reference)].
    pub gain: f64,
    /// The proportion of true fractions that fall inside their intervals.
    pub coverage: f64,
    /// Coverage for each cause with test deaths.
    pub coverage_by_cause: Vec<f64>,
    /// The nominal level.
    pub level: f64,
}

/// Interval gain and coverage of CSMF intervals.
///
/// `lo`, `hi` and `truth` hold draws × J' values, row by row: the method's interval ends and the
/// true fractions for the causes with test deaths. The gain is
/// 1 − E[Σ_j S_j] / E[Σ_j S_j(reference)], with the reference intervals at the design's
/// quantiles for J' causes (`n` deaths, or the limit).
pub fn interval_gain(
    lo: &[f64],
    hi: &[f64],
    truth: &[f64],
    jp: usize,
    n: Option<u64>,
    level: f64,
) -> Result<IntervalGain> {
    if jp == 0
        || lo.is_empty()
        || lo.len() != hi.len()
        || lo.len() != truth.len()
        || lo.len() % jp != 0
    {
        return Err(MetricsError::Shape {
            what: "lo, hi and truth",
            expected: format!("(draws, J' = {jp}) arrays of the same shape"),
            got: format!("{}, {} and {} values", lo.len(), hi.len(), truth.len()),
        });
    }
    let rows = lo.len() / jp;
    let mut total = 0.0;
    let mut inside = vec![0usize; jp];
    for r in 0..rows {
        let mut row_score = 0.0;
        for (c, count) in inside.iter_mut().enumerate() {
            let k = r * jp + c;
            row_score += interval_score(lo[k], hi[k], truth[k], level);
            *count += usize::from(truth[k] >= lo[k] && truth[k] <= hi[k]);
        }
        total += row_score;
    }
    let score = total / rows as f64;
    let by_cause: Vec<f64> = inside.iter().map(|&x| x as f64 / rows as f64).collect();
    Ok(IntervalGain {
        gain: 1.0 - score / reference_interval_score(jp, n, level)?,
        coverage: inside.iter().sum::<usize>() as f64 / (rows * jp) as f64,
        coverage_by_cause: by_cause,
        level,
    })
}

/// Smoothed relative absolute error over the causes with test deaths:
/// (1/J') Σ_j |x̃_j − t̃_j| / t̃_j, with x̃ = (x + e)/(1 + J' e) and e = 1/(2n), for the true
/// CSMF t and the estimate x. It is not symmetric, and the truth comes first, as in every measure
/// here.
pub fn srae(truth: &[f64], estimate: &[f64], n: u64) -> f64 {
    let jp = truth.len() as f64;
    let eps = 1.0 / (2.0 * n as f64);
    let scale = 1.0 + jp * eps;
    truth
        .iter()
        .zip(estimate)
        .map(|(t, x)| {
            let (xs, ts) = ((x + eps) / scale, (t + eps) / scale);
            (xs - ts).abs() / ts
        })
        .sum::<f64>()
        / jp
}

/// The mean output of each cause with test deaths, restricted to the columns of those causes
/// (J' × J', row by row).
fn mean_outputs_in_play(d: &Deaths, rule: Rule) -> Result<(Vec<usize>, Vec<f64>)> {
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    let out = outputs(d, rule)?;
    let w = d.j() + 1;
    let jp = play.len();
    let mut mbar = vec![0.0; jp * jp];
    for (r, g) in d.members().iter().enumerate() {
        for &i in g {
            for (c, &j) in play.iter().enumerate() {
                mbar[r * jp + c] += out[i * w + j];
            }
        }
        for c in 0..jp {
            mbar[r * jp + c] /= g.len() as f64;
        }
    }
    Ok((play, mbar))
}

/// Relative-error gain for the whole population, for per-death rules:
/// 1 − E sRAE(method) / E sRAE(uniform), over 20,000 CSMFs drawn from Dirichlet(1), or over the
/// design's batch if that is larger.
///
/// `threads` is how many threads simulate the CSMFs: 0 for every core, 1 for the calling thread
/// alone, and n for a pool of n threads. `keep_going` is asked on the calling thread before each
/// chunk of CSMFs. When it answers `false`, the call returns [`MetricsError::Interrupted`]; with
/// `None` it never stops. The value depends on neither.
pub fn relative_error_gain(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<f64> {
    relative_error_gain_on(
        d,
        rule,
        seed,
        design,
        split,
        &Workers::new(threads, keep_going)?,
    )
}

/// [`relative_error_gain`] on workers already made.
pub(crate) fn relative_error_gain_on(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    workers: &Workers<'_, '_>,
) -> Result<f64> {
    let (play, mbar) = mean_outputs_in_play(d, rule)?;
    let jp = play.len();
    let key = StreamKey::new(seed, split);
    let count = design.batch.max(20_000);
    let uniform = vec![1.0 / jp as f64; jp];
    // Each composition costs J'² products: chunks of at most CHECK_WORK of them.
    let pairs = workers.draws_checked(
        count,
        per_check(jp * jp),
        || (vec![0.0; jp], vec![0.0; jp]),
        |k, (pi, est): &mut (Vec<f64>, Vec<f64>)| {
            let mut s = key.stream(0, Purpose::Relative, k)?;
            flat_dirichlet(&mut s, pi);
            for (c, e) in est.iter_mut().enumerate() {
                *e = (0..jp).map(|r| pi[r] * mbar[r * jp + c]).sum();
            }
            Ok((
                srae(pi, est, d.n() as u64),
                srae(pi, &uniform, d.n() as u64),
            ))
        },
    )?;
    let method: f64 = pairs.iter().map(|p| p.0).sum();
    let reference: f64 = pairs.iter().map(|p| p.1).sum();
    Ok(1.0 - method / reference)
}

/// The tree error: (TVD over broad groups + TVD over causes) / 2. `groups` gives each column's
/// broad group. The indeterminate fraction, if present, should be its own group. The tree error is
/// the earth mover's distance on the two-level tree with unit branches, divided by 4. The truth
/// comes first.
pub fn tree_error(truth: &[f64], estimate: &[f64], groups: &[i64]) -> Result<f64> {
    if truth.len() != estimate.len() || truth.len() != groups.len() {
        return Err(MetricsError::Shape {
            what: "truth, estimate and groups",
            expected: "the same length".into(),
            got: format!("{}, {} and {}", truth.len(), estimate.len(), groups.len()),
        });
    }
    let mut labels: Vec<i64> = groups.to_vec();
    labels.sort_unstable();
    labels.dedup();
    let mut ge = vec![0.0; labels.len()];
    let mut gt = vec![0.0; labels.len()];
    for ((t, e), g) in truth.iter().zip(estimate).zip(groups) {
        let k = labels.binary_search(g).unwrap_or(0);
        ge[k] += e;
        gt[k] += t;
    }
    let tvd = |a: &[f64], b: &[f64]| 0.5 * a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>();
    Ok(0.5 * (tvd(&gt, &ge) + tvd(truth, estimate)))
}

/// The legacy measure: Murray et al.'s CSMF accuracy, 1 − Σ|truth − estimate| / (2 (1 − min
/// truth)). The minimum runs over the whole cause list given, as published. The sum is exactly
/// rounded and the result kept in [0, 1], as in [`crate::standard::csmf_accuracy`]. That function
/// takes its arguments in the same order (the truth first, since the measure is not symmetric) and
/// checks them; this one does not check them.
pub fn csmf_accuracy(truth: &[f64], estimate: &[f64]) -> f64 {
    crate::standard::accuracy(truth, estimate)
}

/// What happens to the indeterminate fraction in the legacy CSMF accuracy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Indeterminate {
    /// The usual published handling: the CSMF is rescaled over the causes.
    Redistribute,
    /// Left out, so it counts against the method.
    Error,
}

/// The legacy CSMF accuracy by Murray et al.'s protocol, with the chance corrections.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LegacyCsmfAccuracy {
    /// The median over draws.
    pub median: f64,
    /// The mean over draws.
    pub mean: f64,
    /// Each draw's CSMF accuracy.
    pub draws: Vec<f64>,
    /// How the indeterminate fraction was handled.
    pub indeterminate: Indeterminate,
    /// Flaxman et al.'s chance-corrected CSMF accuracy: (median − 0.632) / (1 − 0.632).
    pub flaxman: f64,
    /// The design's chance level for J' causes.
    pub chance_exact: f64,
    /// The median corrected by the design's chance level.
    pub chance_corrected_exact: f64,
}

/// Legacy CSMF accuracy by Murray et al.'s protocol, with Flaxman et al.'s chance correction.
///
/// The test deaths are resampled with replacement, at the split's own size, to CSMFs drawn from
/// Dirichlet(1). The method's CSMF (counted or summed) is compared with the resampled truth over
/// the J causes. The report says how the indeterminate fraction was handled, and gives both
/// chance corrections: Flaxman's 0.632 and the design's chance level for J' causes.
///
/// `threads` is how many threads simulate the draws: 0 for every core, 1 for the calling thread
/// alone, and n for a pool of n threads. `keep_going` is asked on the calling thread before each
/// chunk of draws. When it answers `false`, the call returns [`MetricsError::Interrupted`]; with
/// `None` it never stops. The values depend on neither.
#[allow(clippy::too_many_arguments)]
pub fn legacy_csmf_accuracy(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    indeterminate: Indeterminate,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<LegacyCsmfAccuracy> {
    legacy_csmf_accuracy_on(
        d,
        rule,
        seed,
        design,
        split,
        indeterminate,
        &Workers::new(threads, keep_going)?,
    )
}

/// [`legacy_csmf_accuracy`] on workers already made.
pub(crate) fn legacy_csmf_accuracy_on(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    indeterminate: Indeterminate,
    workers: &Workers<'_, '_>,
) -> Result<LegacyCsmfAccuracy> {
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    let members = d.members();
    let out = outputs(d, rule)?;
    let (n, j) = (d.n(), d.j());
    let w = j + 1;
    let key = StreamKey::new(seed, split);
    let jp = play.len();
    type Buffers = (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>);
    // Each draw resamples n deaths: chunks of at most CHECK_WORK deaths.
    let acc = workers.draws_checked(
        design.legacy_draws,
        per_check(n),
        || (vec![0.0; jp], vec![0.0; jp], vec![0.0; j], vec![0.0; j]),
        |k, (pi, cumulative, est, truth): &mut Buffers| {
            let mut s = key.stream(n as u64, Purpose::Legacy, k)?;
            flat_dirichlet(&mut s, pi);
            let mut running = 0.0;
            for (c, p) in cumulative.iter_mut().zip(pi.iter()) {
                running += p;
                *c = running;
            }
            est.iter_mut().for_each(|e| *e = 0.0);
            truth.iter_mut().for_each(|t| *t = 0.0);
            for _ in 0..n {
                let jj = categorical_cumulative(cumulative, &mut s);
                let g = &members[jj];
                let i = g[position(g.len(), &mut s)];
                for (e, x) in est.iter_mut().zip(&out[i * w..i * w + j]) {
                    *e += x;
                }
                truth[play[jj]] += 1.0;
            }
            est.iter_mut().for_each(|e| *e /= n as f64);
            truth.iter_mut().for_each(|t| *t /= n as f64);
            if indeterminate == Indeterminate::Redistribute {
                let total: f64 = est.iter().sum();
                if total > 0.0 {
                    est.iter_mut().for_each(|e| *e /= total);
                }
            }
            Ok(csmf_accuracy(truth, est))
        },
    )?;
    let med = median(&acc);
    let chance = chance_csmf_accuracy_on(jp, CHANCE_DRAWS, 0, workers)?;
    Ok(LegacyCsmfAccuracy {
        median: med,
        mean: mean(&acc),
        draws: acc,
        indeterminate,
        flaxman: (med - FLAXMAN_CHANCE) / (1.0 - FLAXMAN_CHANCE),
        chance_exact: chance,
        chance_corrected_exact: (med - chance) / (1.0 - chance),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csmf_accuracy_by_hand() {
        let truth = [0.5, 0.3, 0.2];
        assert!((csmf_accuracy(&truth, &[0.4, 0.4, 0.2]) - 0.875).abs() < 1e-15);
        assert!((csmf_accuracy(&truth, &truth) - 1.0).abs() < 1e-15);
        // Not symmetric, so the order shows: 1 - 0.4 / (2 * 0.8) = 0.75, but swapped (the
        // minimum of (0.6, 0.4, 0) is 0) 1 - 0.4 / 2 = 0.8.
        let estimate = [0.6, 0.4, 0.0];
        assert!((csmf_accuracy(&truth, &estimate) - 0.75).abs() < 1e-15);
        assert!((csmf_accuracy(&estimate, &truth) - 0.8).abs() < 1e-15);
    }

    #[test]
    fn srae_by_hand() {
        // n = 1: e = 1/2, J' = 2: x̃ = (x + 1/2) / 2. Truth (0.5, 0.5), estimate (1, 0).
        let v = srae(&[0.5, 0.5], &[1.0, 0.0], 1);
        let (a, b, t) = (0.75, 0.25, 0.5);
        assert!((v - ((a - t) / t + (t - b) / t) / 2.0).abs() < 1e-15);
        // Not symmetric: swapped, it divides by (0.75, 0.25) instead: (1/3 + 1) / 2.
        let swapped = srae(&[1.0, 0.0], &[0.5, 0.5], 1);
        assert!((swapped - 2.0 / 3.0).abs() < 1e-15);
    }

    #[test]
    fn tree_error_by_hand() {
        // Groups {0, 1} and {2}: the causes' TVD is 0.2; the groups' TVD is 0.
        let e = tree_error(&[0.6, 0.2, 0.2], &[0.4, 0.4, 0.2], &[0, 0, 1]).unwrap();
        assert!((e - 0.1).abs() < 1e-15);
        assert!(tree_error(&[0.6, 0.4], &[0.4], &[0]).is_err());
    }

    #[test]
    fn interval_gain_of_the_reference_is_near_zero() {
        // J' = 2 in the limit: the reference intervals (0.025, 0.975) for each cause, against
        // shares spread evenly over (0, 1), score 0 in expectation.
        let rows = 10_000;
        let (lo, hi) = (vec![0.025; 2 * rows], vec![0.975; 2 * rows]);
        let truth: Vec<f64> = (0..rows)
            .flat_map(|r| {
                let x = (r as f64 + 0.5) / rows as f64;
                [x, 1.0 - x]
            })
            .collect();
        let s = interval_gain(&lo, &hi, &truth, 2, None, 0.95).unwrap();
        assert!(s.gain.abs() < 1e-3, "{}", s.gain);
        assert!((s.coverage - 0.95).abs() < 1e-3);
    }
}
