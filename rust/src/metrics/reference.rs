//! The best answers that use no information about the deaths, and their expected errors, exact
//! where possible.
//!
//! Under version 1's design (a uniform standard, and populations drawn from Dirichlet(1) over
//! the J' causes with test deaths) the best constant CSMF is uniform. The true fraction of any one
//! cause in a whole population is then Beta(1, J' − 1), and in a population of m deaths its count
//! is beta-binomial with m trials.

use super::design::Size;
use super::dist::flat_dirichlet;
use super::error::{MetricsError, Result, value_error};
use super::parallel::{KeepGoing, Workers, per_check};
use super::rng::{Purpose, StreamKey};
use super::special::{beta_binomial_pmf, fsum};

fn check(jp: usize) -> Result<()> {
    if jp < 2 {
        return Err(MetricsError::TooFewCauses { in_play: jp });
    }
    Ok(())
}

/// E TVD(uniform, true CSMF) for a population of m deaths, or the whole population.
///
/// For the whole population it is (1 − 1/J')^J'. For m deaths it is
/// (J'/2) Σ_n BB(n; m, 1, J' − 1) |n/m − 1/J'|, which is 1 − 1/J' at m = 1.
pub fn reference_error(jp: usize, m: Size) -> Result<f64> {
    check(jp)?;
    let jpf = jp as f64;
    match m {
        Size::Whole => Ok(libm::pow(1.0 - 1.0 / jpf, jpf)),
        Size::Deaths(0) => Err(value_error("a population", "has at least one death")),
        Size::Deaths(1) => Ok(1.0 - 1.0 / jpf),
        Size::Deaths(m) => {
            let pmf = beta_binomial_pmf(m, 1.0, jpf - 1.0)?;
            let mf = m as f64;
            let share = 1.0 / jpf;
            let total = fsum(
                pmf.iter()
                    .enumerate()
                    .map(|(n, p)| p * (n as f64 / mf - share).abs()),
            );
            Ok(jpf / 2.0 * total)
        }
    }
}

/// E TVD(uniform over all J causes, true CSMF) when only J' causes have deaths.
///
/// This gives the handicap from the causes with no deaths at a site:
/// `1 − uniform_error / reference_error` is the gain of the uniform answer over the method's
/// whole cause list. Each cause with deaths adds E|1/J − s|, where s is its true fraction, and
/// each cause without deaths adds 1/J. For the whole population, with s ~ Beta(1, J' − 1),
/// E|c − s| = c − 1/J' + 2 (1 − c)^J' / J'. The result equals [`reference_error`] when J = J'.
pub fn uniform_error(jp: usize, j: usize, m: Size) -> Result<f64> {
    check(jp)?;
    if j < jp {
        return Err(value_error(
            format!("the cause list (J = {j})"),
            format!("is shorter than the list of causes with test deaths ({jp})"),
        ));
    }
    if j == jp {
        // The same quantity; computed by one route, so the handicap is exactly 0.
        return reference_error(jp, m);
    }
    let jpf = jp as f64;
    let c = 1.0 / j as f64;
    let in_play = match m {
        Size::Whole => c - 1.0 / jpf + 2.0 * libm::pow(1.0 - c, jpf) / jpf,
        Size::Deaths(0) => return Err(value_error("a population", "has at least one death")),
        Size::Deaths(m) => {
            let pmf = beta_binomial_pmf(m, 1.0, jpf - 1.0)?;
            let mf = m as f64;
            fsum(
                pmf.iter()
                    .enumerate()
                    .map(|(n, p)| p * (n as f64 / mf - c).abs()),
            )
        }
    };
    Ok(0.5 * (jpf * in_play + (j - jp) as f64 * c))
}

/// The best constant interval for one cause's fraction: its (1 − level)/2 and (1 + level)/2
/// quantiles.
///
/// `n = None` gives the whole-population limit, Beta(1, J' − 1), with quantiles
/// 1 − (1 − p)^(1/(J' − 1)). Otherwise the fraction is a beta-binomial count over n deaths.
pub fn reference_interval(jp: usize, n: Option<u64>, level: f64) -> Result<(f64, f64)> {
    check(jp)?;
    check_level(level)?;
    let (lo_p, hi_p) = ((1.0 - level) / 2.0, (1.0 + level) / 2.0);
    match n {
        None => {
            let q = |p: f64| 1.0 - libm::pow(1.0 - p, 1.0 / (jp as f64 - 1.0));
            Ok((q(lo_p), q(hi_p)))
        }
        Some(0) => Err(value_error("a population", "has at least one death")),
        Some(n) => {
            let pmf = beta_binomial_pmf(n, 1.0, jp as f64 - 1.0)?;
            let mut cdf = Vec::with_capacity(pmf.len());
            let mut running = 0.0;
            for p in &pmf {
                running += p;
                cdf.push(running);
            }
            let at = |p: f64| {
                let k = cdf.partition_point(|&c| c < p - 1e-12).min(n as usize);
                k as f64 / n as f64
            };
            Ok((at(lo_p), at(hi_p)))
        }
    }
}

fn check_level(level: f64) -> Result<()> {
    if !(level > 0.0 && level < 1.0) {
        return Err(value_error(format!("level {level}"), "must lie in (0, 1)"));
    }
    Ok(())
}

/// Gneiting and Raftery's interval score: the width, plus 2/α times the distance of a truth
/// outside the interval.
pub fn interval_score(lo: f64, hi: f64, truth: f64, level: f64) -> f64 {
    let alpha = 1.0 - level;
    let below = (lo - truth).max(0.0);
    let above = (truth - hi).max(0.0);
    (hi - lo) + 2.0 / alpha * (below + above)
}

/// Expected interval score of the reference intervals, summed over the J' causes with test
/// deaths. For J' = 2 in the limit it is 0.975 per cause.
pub fn reference_interval_score(jp: usize, n: Option<u64>, level: f64) -> Result<f64> {
    let (lo, hi) = reference_interval(jp, n, level)?;
    let alpha = 1.0 - level;
    let per_cause = match n {
        None => {
            let b = jp as f64 - 1.0;
            // X ~ Beta(1, b): E(l − X)+ = l − (1 − (1 − l)^(b+1))/(b+1);
            // E(X − u)+ = (1 − u)^(b+1)/(b+1).
            let below = lo - (1.0 - libm::pow(1.0 - lo, b + 1.0)) / (b + 1.0);
            let above = libm::pow(1.0 - hi, b + 1.0) / (b + 1.0);
            (hi - lo) + 2.0 / alpha * (below + above)
        }
        Some(n) => {
            let pmf = beta_binomial_pmf(n, 1.0, jp as f64 - 1.0)?;
            fsum(
                pmf.iter()
                    .enumerate()
                    .map(|(k, p)| p * interval_score(lo, hi, k as f64 / n as f64, level)),
            )
        }
    };
    Ok(jp as f64 * per_cause)
}

/// Mean CSMF accuracy of the uniform answer under Dirichlet(1) over J' causes, simulated from
/// `draws` CSMFs with the given seed.
///
/// This is the design's exact chance level, for the legacy chance-corrected CSMF accuracy. As J'
/// grows it tends to 1 − 1/e = 0.632, Flaxman et al.'s constant.
///
/// `threads` is how many threads simulate the CSMFs: 0 for every core, 1 for the calling thread
/// alone, and n for a pool of n threads. `keep_going` is asked on the calling thread before each
/// chunk of CSMFs. When it answers `false`, the call returns [`MetricsError::Interrupted`]; with
/// `None` it never stops. The value depends on neither.
pub fn chance_csmf_accuracy(
    jp: usize,
    draws: usize,
    seed: u64,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<f64> {
    chance_csmf_accuracy_on(jp, draws, seed, &Workers::new(threads, keep_going)?)
}

/// [`chance_csmf_accuracy`] on workers already made.
pub(crate) fn chance_csmf_accuracy_on(
    jp: usize,
    draws: usize,
    seed: u64,
    workers: &Workers<'_, '_>,
) -> Result<f64> {
    check(jp)?;
    if draws == 0 {
        return Err(value_error("draws", "must be at least 1"));
    }
    let key = StreamKey::new(seed, 0);
    let share = 1.0 / jp as f64;
    // Each composition has J' shares: chunks of at most CHECK_WORK shares.
    let accuracy = workers.draws_checked(
        draws,
        per_check(jp),
        || vec![0.0; jp],
        |k, pi: &mut Vec<f64>| {
            let mut s = key.stream(jp as u64, Purpose::Chance, k)?;
            flat_dirichlet(&mut s, pi);
            let tvd = 0.5 * pi.iter().map(|x| (x - share).abs()).sum::<f64>();
            let smallest = pi.iter().copied().fold(f64::INFINITY, f64::min);
            Ok(1.0 - tvd / (1.0 - smallest))
        },
    )?;
    Ok(accuracy.iter().sum::<f64>() / draws as f64)
}

/// The best constant CSMF for expected TVD, given draws of true CSMFs (`samples`, row by row,
/// `k` fractions each).
///
/// It takes the same quantile τ of every cause's distribution, with τ set by bisection so the
/// fractions sum to 1. Version 1 never needs it, because its answer is uniform. It is here for
/// other designs and for broad groups, where the standard is not uniform.
pub fn best_constant(samples: &[f64], k: usize, iterations: usize) -> Result<Vec<f64>> {
    if k == 0 || samples.is_empty() || samples.len() % k != 0 {
        return Err(MetricsError::Shape {
            what: "samples",
            expected: format!("rows of {k} values"),
            got: format!("{} values", samples.len()),
        });
    }
    let rows = samples.len() / k;
    let columns: Vec<Vec<f64>> = (0..k)
        .map(|j| {
            let mut c: Vec<f64> = (0..rows).map(|r| samples[r * k + j]).collect();
            c.sort_by(f64::total_cmp);
            c
        })
        .collect();
    let total_at = |tau: f64| -> f64 { columns.iter().map(|c| quantile(c, tau)).sum() };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..iterations {
        let mid = 0.5 * (lo + hi);
        if total_at(mid) < 1.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let tau = 0.5 * (lo + hi);
    let q: Vec<f64> = columns.iter().map(|c| quantile(c, tau)).collect();
    let sum: f64 = q.iter().sum();
    Ok(q.iter().map(|x| x / sum).collect())
}

/// The q quantile of sorted values, by linear interpolation between order statistics, computed
/// as numpy's default method does.
pub(crate) fn quantile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    let v = (n as f64 - 1.0) * q;
    if v >= (n - 1) as f64 {
        return sorted[n - 1];
    }
    if v < 0.0 {
        return sorted[0];
    }
    let below = v.floor();
    let i = below as usize;
    let (a, b) = (sorted[i], sorted[i + 1]);
    let t = v - below;
    let diff = b - a;
    if t >= 0.5 {
        b - diff * (1.0 - t)
    } else {
        a + diff * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1.0)
    }

    #[test]
    fn reference_error_by_hand() {
        // J' = 2, one death: 1/2. Whole population: (1/2)^2 = 1/4.
        assert!(close(
            reference_error(2, Size::Deaths(1)).unwrap(),
            0.5,
            1e-15
        ));
        assert!(close(reference_error(2, Size::Whole).unwrap(), 0.25, 1e-15));
        // J' = 2, two deaths: counts 0, 1, 2 equally likely; errors 1/2, 0, 1/2 for one cause;
        // TVD = (2/2) × mean = 1/3.
        assert!(close(
            reference_error(2, Size::Deaths(2)).unwrap(),
            1.0 / 3.0,
            1e-14
        ));
        assert!(reference_error(1, Size::Whole).is_err());
        // Many deaths approach the whole population.
        let big = reference_error(5, Size::Deaths(100_000)).unwrap();
        assert!(close(big, reference_error(5, Size::Whole).unwrap(), 1e-4));
    }

    #[test]
    fn uniform_error_by_hand() {
        // With no absent causes the two are the same quantity, exactly (handicap 0).
        for m in [Size::Deaths(1), Size::Deaths(7), Size::Whole] {
            assert_eq!(
                uniform_error(6, 6, m).unwrap(),
                reference_error(6, m).unwrap()
            );
        }
        // J' = 2, J = 4, whole population: 9/16.
        assert!(close(
            uniform_error(2, 4, Size::Whole).unwrap(),
            9.0 / 16.0,
            1e-14
        ));
        // One death: 1 − 1/J.
        assert!(close(
            uniform_error(3, 5, Size::Deaths(1)).unwrap(),
            0.8,
            1e-14
        ));
        assert!(uniform_error(4, 3, Size::Whole).is_err());
    }

    #[test]
    fn reference_intervals() {
        // J' = 2 in the limit: Uniform(0, 1), so the interval is (0.025, 0.975) and the
        // expected score per cause is 0.975 (check 12c of the specification).
        let (lo, hi) = reference_interval(2, None, 0.95).unwrap();
        assert!(close(lo, 0.025, 1e-14) && close(hi, 0.975, 1e-14));
        let s = reference_interval_score(2, None, 0.95).unwrap();
        assert!(close(s, 2.0 * 0.975, 1e-13));
        // Finite n approaches the limit.
        let s_n = reference_interval_score(3, Some(20_000), 0.95).unwrap();
        assert!(close(
            s_n,
            reference_interval_score(3, None, 0.95).unwrap(),
            1e-3
        ));
    }

    #[test]
    fn interval_score_by_hand() {
        assert!(close(interval_score(0.2, 0.4, 0.3, 0.9), 0.2, 1e-15));
        assert!(close(
            interval_score(0.2, 0.4, 0.5, 0.9),
            0.2 + 20.0 * 0.1,
            1e-13
        ));
    }

    #[test]
    fn chance_level() {
        // Tends to 1 − 1/e; at J' = 34 it is about 0.636 (Flaxman et al.'s Figure 1).
        let c = chance_csmf_accuracy(34, 40_000, 0, 0, None).unwrap();
        assert!(c > 0.62 && c < 0.65, "{c}");
    }

    #[test]
    fn best_constant_is_uniform_for_exchangeable_causes() {
        let key = StreamKey::new(3, 0);
        let k = 4;
        let mut samples = vec![0.0; 4000 * k];
        for (r, row) in samples.chunks_mut(k).enumerate() {
            let mut s = key.stream(0, Purpose::Relative, r as u64).unwrap();
            flat_dirichlet(&mut s, row);
        }
        let b = best_constant(&samples, k, 60).unwrap();
        for x in b {
            assert!((x - 0.25).abs() < 0.02, "{x}");
        }
    }

    #[test]
    fn quantiles_as_numpy() {
        let v = [1.0, 2.0, 4.0, 8.0];
        assert_eq!(quantile(&v, 0.0), 1.0);
        assert_eq!(quantile(&v, 1.0), 8.0);
        assert!(close(quantile(&v, 0.5), 3.0, 1e-15));
        assert!(close(quantile(&v, 0.9), 6.8, 1e-14));
    }
}
