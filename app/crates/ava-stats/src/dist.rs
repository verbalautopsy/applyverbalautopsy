//! Draws from standard distributions. Each reads as many numbers as it needs.

use crate::rng::Stream;

/// A standard normal number, by Marsaglia's polar method.
pub fn normal(s: &mut Stream) -> f64 {
    loop {
        let a = 2.0 * s.uniform() - 1.0;
        let b = 2.0 * s.uniform() - 1.0;
        let r = a * a + b * b;
        if r < 1.0 && r > 0.0 {
            return a * (-2.0 * libm::log(r) / r).sqrt();
        }
    }
}

/// The logarithm of a Gamma(shape, 1) number (Marsaglia and Tsang 2000).
fn log_gamma(shape: f64, s: &mut Stream) -> f64 {
    if shape < 1.0 {
        let above = log_gamma(shape + 1.0, s);
        return above + libm::log(s.uniform()) / shape;
    }
    let d = shape - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let x = normal(s);
        let t = 1.0 + c * x;
        if t <= 0.0 {
            continue;
        }
        let (v, log_v) = (t * t * t, 3.0 * libm::log(t));
        if libm::log(s.uniform()) < 0.5 * x * x + d * (1.0 - v + log_v) {
            return libm::log(d) + log_v;
        }
    }
}

/// A number whose density is proportional to x^(−shape − 1) exp(−scale / x).
pub fn inverse_gamma(shape: f64, scale: f64, s: &mut Stream) -> f64 {
    scale / libm::exp(log_gamma(shape, s))
}

/// The place of one of `weights`, each as likely as its weight. They need not add up to 1, but one
/// must be above 0.
pub fn pick(weights: &[f64], s: &mut Stream) -> usize {
    let total: f64 = weights.iter().sum();
    let mut left = s.uniform() * total;
    let mut last = 0;
    for (k, w) in weights.iter().enumerate().filter(|(_, w)| **w > 0.0) {
        last = k;
        left -= w;
        if left <= 0.0 {
            break;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::{Purpose, Seed};

    const N: usize = 200_000;

    fn moments(mut draw: impl FnMut() -> f64) -> (f64, f64) {
        let x: Vec<f64> = (0..N).map(|_| draw()).collect();
        let mean = x.iter().sum::<f64>() / N as f64;
        let var = x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / N as f64;
        (mean, var)
    }

    #[test]
    fn the_moments_are_right() {
        let mut s = Seed::new(11).at(0, Purpose::Spread, 0);
        let (mean, var) = moments(|| normal(&mut s));
        assert!(
            mean.abs() < 0.01 && (var - 1.0).abs() < 0.015,
            "{mean} {var}"
        );
        for shape in [0.3, 1.0, 24.0] {
            let (mean, var) = moments(|| libm::exp(log_gamma(shape, &mut s)));
            let within = 5.0 * (shape / N as f64).sqrt();
            assert!((mean - shape).abs() < within, "{shape}: {mean}");
            assert!((var / shape - 1.0).abs() < 0.05, "{shape}: {var}");
        }
        // Mean scale / (shape − 1).
        let (mean, _) = moments(|| inverse_gamma(24.0, 46.0, &mut s));
        assert!((mean - 2.0).abs() < 0.01, "{mean}");
    }

    #[test]
    fn it_picks_by_weight_and_never_a_zero() {
        let mut s = Seed::new(12).at(0, Purpose::Cause, 0);
        let weights = [0.0, 3.0, 0.0, 1.0, 0.0];
        let mut n = [0; 5];
        (0..N).for_each(|_| n[pick(&weights, &mut s)] += 1);
        assert_eq!((n[0], n[2], n[4]), (0, 0, 0));
        assert!((n[1] as f64 / N as f64 - 0.75).abs() < 0.005);
    }
}
