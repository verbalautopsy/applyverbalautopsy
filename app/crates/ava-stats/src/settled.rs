//! Whether a chain has settled: Heidelberger and Welch's test (1983), as InSilicoVA's authors use
//! it.
//!
//! The draws must look as if they came from one distribution all along (at the 5% level), after
//! leaving out up to four tenths of them; and the 95% half-width of their mean must be within a tenth of
//! the mean. Both need the variance of the mean of draws that follow from each other, which comes
//! from an autoregression whose order Akaike's criterion chooses.

/// The 5% point of the Cramér–von Mises statistic.
const CRITICAL: f64 = 0.461_36;
/// How precise the mean must be, as a share of itself.
const PRECISION: f64 = 0.1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settled {
    pub stationary: bool,
    /// The half-width of the mean's 95% interval, as a share of the mean.
    pub half_width: f64,
}

impl Settled {
    pub fn passed(&self) -> bool {
        self.stationary && self.half_width <= PRECISION
    }
}

pub fn settled(draws: &[f64]) -> Settled {
    let n = draws.len();
    // The second half, with the draw at its edge.
    let long_run = spread_at_zero(&draws[n.div_ceil(2) - 1..]);
    // Leaving out nothing, a tenth, … and four tenths. The R package coda, which this follows, does not
    // try half: the spread comes from those same draws.
    let kept = (0..5)
        .map(|k| &draws[(k * n).div_ceil(10)..])
        .find(|x| drift(x, long_run) < CRITICAL);
    let x = kept.unwrap_or(draws);
    let half = 1.96 * (spread_at_zero(x) / x.len() as f64).sqrt();
    Settled {
        stationary: kept.is_some(),
        half_width: half / mean(x).abs(),
    }
}

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

/// The Cramér–von Mises statistic of how far the running sum strays from a straight line.
fn drift(x: &[f64], long_run: f64) -> f64 {
    let (n, centre) = (x.len() as f64, mean(x));
    let mut sum = 0.0;
    let squares: f64 = x
        .iter()
        .map(|v| {
            sum += v - centre;
            sum * sum
        })
        .sum();
    squares / (n * n * long_run)
}

/// n times the variance of the mean: the spectral density at frequency zero of an autoregression
/// fitted by Yule and Walker's equations.
fn spread_at_zero(x: &[f64]) -> f64 {
    let n = x.len();
    let centre = mean(x);
    // Two draws more than the order, so that something is left to estimate the variance from.
    let most = n
        .saturating_sub(2)
        .min((10.0 * libm::log10(n as f64)) as usize);
    let c: Vec<f64> = (0..=most)
        .map(|lag| {
            let pairs = x[lag..].iter().zip(x);
            pairs.map(|(a, b)| (a - centre) * (b - centre)).sum::<f64>() / n as f64
        })
        .collect();
    if c[0] <= 0.0 {
        return 0.0;
    }
    // Levinson and Durbin's recursion, one order at a time.
    let (mut ar, mut variance) = (Vec::<f64>::new(), c[0]);
    let criterion =
        |variance: f64, order: usize| n as f64 * libm::log(variance) + 2.0 * order as f64;
    let mut best = (criterion(variance, 0), variance, 0.0, 0);
    for order in 1..=most {
        let known: f64 = ar
            .iter()
            .enumerate()
            .map(|(k, a)| a * c[order - 1 - k])
            .sum();
        let next = (c[order] - known) / variance;
        let before = ar.clone();
        for (k, a) in ar.iter_mut().enumerate() {
            *a -= next * before[order - 2 - k];
        }
        ar.push(next);
        variance *= 1.0 - next * next;
        if variance <= 0.0 {
            break;
        }
        let value = criterion(variance, order);
        if value < best.0 {
            best = (value, variance, ar.iter().sum(), order);
        }
    }
    let (_, variance, sum, order) = best;
    // The innovations' variance, allowing for what was estimated.
    let variance = variance * n as f64 / (n - order - 1) as f64;
    variance / (1.0 - sum).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dist::normal;
    use crate::rng::{Purpose, Seed};

    fn chain(seed: u64, n: usize, pull: f64, start: f64, centre: f64) -> Vec<f64> {
        let mut s = Seed::new(seed).at(0, Purpose::Share, 0);
        let mut x = start;
        let next = |_| {
            x = pull * x + normal(&mut s);
            centre + x
        };
        (0..n).map(next).collect()
    }

    #[test]
    fn the_spread_is_that_of_the_autoregression() {
        for pull in [0.0, 0.5, 0.9] {
            let x = chain(5, 50_000, pull, 0.0, 0.0);
            let want = 1.0 / (1.0 - pull).powi(2);
            let got = spread_at_zero(&x);
            assert!((got / want - 1.0).abs() < 0.12, "{pull}: {got}, not {want}");
        }
    }

    #[test]
    fn about_one_settled_chain_in_twenty_fails() {
        // Fewer than 1 in 20, because it may leave out draws; many fewer would be a fault.
        let failed = (0..1000)
            .filter(|&k| {
                let x = chain(k, 400, 0.3, 0.0, 10.0);
                !settled(&x).stationary
            })
            .count();
        assert!((2..=50).contains(&failed), "{failed}");
        let alone = (0..1000)
            .filter(|&k| {
                let x = chain(k, 400, 0.0, 0.0, 10.0);
                drift(&x, 1.0) >= CRITICAL
            })
            .count();
        assert!((25..=80).contains(&alone), "{alone}");
    }

    fn sloping(seed: u64, n: usize, pull: f64, slope: f64) -> Vec<f64> {
        let mut x = chain(seed, n, pull, 0.0, 10.0);
        for (k, v) in x.iter_mut().enumerate() {
            *v += slope * k as f64 / n as f64;
        }
        x
    }

    /// Against `heidel.diag` of the R package coda (0.19-4.1), the test the existing software uses, on
    /// chains it passes at once, after leaving some draws out, and not at all. 55 is a number of
    /// kept draws whose tenths are not whole.
    #[test]
    fn it_is_codas_test() {
        for (seed, n, pull, slope, half_width) in [
            (6, 50, 0.0, 1.0, Some(0.026_999_152_6)),
            (12, 50, 0.0, 1.0, Some(0.032_465_527_7)),
            (4, 50, 0.5, 1.0, None),
            (5, 55, 0.0, 1.0, Some(0.021_637_160_4)),
            (4, 55, 0.5, 1.0, None),
            (4, 55, 0.9, 1.0, Some(0.160_667_785_6)),
            (5, 55, 0.9, 1.0, None),
            (1, 200, 0.0, 1.0, Some(0.017_913_378_6)),
            (9, 200, 0.5, 1.0, Some(0.025_779_761_0)),
            (2, 200, 0.0, 1.0, None),
            (8, 200, 0.0, 1.0, None),
            (11, 200, 0.0, 1.0, None),
        ] {
            let done = settled(&sloping(seed, n, pull, slope));
            assert_eq!(done.stationary, half_width.is_some(), "{seed} {n} {pull}");
            if let Some(want) = half_width {
                assert!((done.half_width - want).abs() < 1e-9, "{seed} {n} {pull}");
            }
        }
    }

    #[test]
    fn a_chain_still_on_its_way_fails() {
        let mut x = chain(7, 400, 0.3, 0.0, 10.0);
        for (k, v) in x.iter_mut().enumerate() {
            *v += 0.02 * k as f64;
        }
        assert!(!settled(&x).passed());
        assert!(settled(&chain(7, 400, 0.3, 0.0, 10.0)).passed());
        // Settled, but the mean is not known to a tenth of itself.
        let vague = settled(&chain(8, 400, 0.3, 0.0, 0.2));
        assert!(vague.half_width > 0.1 && !vague.passed());
    }
}
