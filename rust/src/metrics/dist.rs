//! The draws the metric set needs from a [`Stream`]: normals, gammas, Dirichlet vectors,
//! categorical causes and uniform positions. The conversions are the ones AVA uses throughout
//! (Marsaglia's polar method, and Marsaglia and Tsang's method for gammas), with `libm` for the
//! mathematics, so a stream gives the same draws on every platform.
//!
//! Two kinds of draw are made the cheap way, because the simulations make them millions of
//! times. Dirichlet(1) is drawn from exponentials, which is exact because Gamma(1) is Exp(1).
//! Each simulated death's cause and position are drawn from one word each.

use super::rng::Stream;

/// A standard normal by the Marsaglia polar method, keeping the first of each pair.
pub fn normal(stream: &mut Stream) -> f64 {
    loop {
        let v1 = 2.0 * stream.uniform() - 1.0;
        let v2 = 2.0 * stream.uniform() - 1.0;
        let s = v1 * v1 + v2 * v2;
        if s < 1.0 && s > 0.0 {
            return v1 * libm::sqrt(-2.0 * libm::log(s) / s);
        }
    }
}

/// ln G for G ~ Gamma(shape, 1). The caller must give a finite shape > 0.
///
/// The draw uses Marsaglia and Tsang's (2000) method for shape ≥ 1, and Gamma(κ + 1) × U^(1/κ),
/// in logs, for shape κ < 1.
pub fn log_gamma_variate(shape: f64, stream: &mut Stream) -> f64 {
    if shape < 1.0 {
        let g = log_gamma_variate(shape + 1.0, stream);
        let u = stream.uniform();
        return g + libm::log(u) / shape;
    }
    let d = shape - 1.0 / 3.0;
    let c = 1.0 / libm::sqrt(9.0 * d);
    loop {
        let x = normal(stream);
        let t = 1.0 + c * x;
        if t <= 0.0 {
            continue;
        }
        let v = t * t * t;
        let u = stream.uniform();
        let x2 = x * x;
        let ln_v = 3.0 * libm::log(t);
        if u < 1.0 - 0.0331 * x2 * x2 || libm::log(u) < 0.5 * x2 + d * (1.0 - v + ln_v) {
            return libm::log(d) + ln_v;
        }
    }
}

/// A Dirichlet(alpha) vector written into `out`, from gammas drawn in index order and normalised
/// in logs. The caller must give `out` the length of `alpha`, and every entry of `alpha` must be
/// finite and > 0.
pub fn dirichlet(alpha: &[f64], stream: &mut Stream, out: &mut [f64]) {
    let mut largest = f64::NEG_INFINITY;
    for (o, &a) in out.iter_mut().zip(alpha) {
        *o = log_gamma_variate(a, stream);
        largest = largest.max(*o);
    }
    let mut total = 0.0;
    for o in out.iter_mut() {
        *o = libm::exp(*o - largest);
        total += *o;
    }
    for o in out.iter_mut() {
        *o /= total;
    }
}

/// Dirichlet(1, …, 1) over `out.len()` causes, under which every CSMF is equally likely.
///
/// The draw is a set of normalised exponentials, −ln U for each cause in index order, with U made
/// from two words. Gamma(1) is Exp(1), so the result is exactly Dirichlet(1). Each exponential
/// lies between 1.1e-16 and 37, so no normalisation in logs is needed.
pub fn flat_dirichlet(stream: &mut Stream, out: &mut [f64]) {
    let mut total = 0.0;
    for o in out.iter_mut() {
        *o = -libm::log(stream.uniform());
        total += *o;
    }
    for o in out.iter_mut() {
        *o /= total;
    }
}

/// The first index whose cumulative weight reaches U times the total, given the cumulative
/// weights (non-decreasing, last entry the total > 0). An index of weight 0 is never drawn.
///
/// U comes from one word ([`Stream::uniform32`]), so each index's chance is right to within
/// 2⁻³².
pub fn categorical_cumulative(cumulative: &[f64], stream: &mut Stream) -> usize {
    let total = cumulative[cumulative.len() - 1];
    let target = stream.uniform32() * total;
    let k = cumulative.partition_point(|&c| c < target);
    if k < cumulative.len() {
        return k;
    }
    // Only if rounding left every cumulative weight below the target: the last index of
    // positive weight is the one exact arithmetic would give.
    let mut last = cumulative.len() - 1;
    while last > 0 && cumulative[last] == cumulative[last - 1] {
        last -= 1;
    }
    last
}

/// An exactly uniform position in 0..n. The caller must give n > 0.
///
/// The draw uses Lemire's (2019) method on one word: the high half of word × n, with the word
/// redrawn in the rare case (chance below n / 2³²) where the low half falls below 2³² mod n. For
/// n above 2³² − 1 it uses a 53-bit uniform.
pub fn position(n: usize, stream: &mut Stream) -> usize {
    let Ok(n32) = u32::try_from(n) else {
        let k = (stream.uniform() * n as f64) as usize;
        return k.min(n - 1);
    };
    let wide = u64::from(n32);
    let mut m = u64::from(stream.next_u32()) * wide;
    if (m as u32) < n32 {
        let threshold = n32.wrapping_neg() % n32;
        while (m as u32) < threshold {
            m = u64::from(stream.next_u32()) * wide;
        }
    }
    (m >> 32) as usize
}

#[cfg(test)]
mod tests {
    use super::super::rng::{Purpose, StreamKey};
    use super::*;

    fn stream(draw: u64) -> Stream {
        StreamKey::new(7, 0)
            .stream(0, Purpose::JointGain, draw)
            .unwrap()
    }

    #[test]
    fn gamma_moments() {
        // Gamma(k, 1) has mean k and variance k.
        for &k in &[0.3, 1.0, 4.5] {
            let mut s = stream(0);
            let n = 200_000;
            let xs: Vec<f64> = (0..n)
                .map(|_| libm::exp(log_gamma_variate(k, &mut s)))
                .collect();
            let mean = xs.iter().sum::<f64>() / n as f64;
            let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
            let se = (k / n as f64).sqrt();
            assert!((mean - k).abs() < 5.0 * se, "k={k}: mean {mean}");
            assert!((var - k).abs() < 0.05 * k, "k={k}: var {var}");
        }
    }

    #[test]
    fn flat_dirichlet_shares() {
        // Each share of Dirichlet(1) over J causes is Beta(1, J - 1): mean 1/J, and
        // P(share > 1/2) = (1/2)^(J-1).
        let j = 4;
        let mut s = stream(1);
        let mut out = vec![0.0; j];
        let n = 100_000;
        let mut mean = 0.0;
        let mut over_half = 0usize;
        for _ in 0..n {
            flat_dirichlet(&mut s, &mut out);
            assert!((out.iter().sum::<f64>() - 1.0).abs() < 1e-12);
            mean += out[0];
            over_half += usize::from(out[2] > 0.5);
        }
        mean /= n as f64;
        assert!((mean - 0.25).abs() < 0.003, "mean {mean}");
        let p = over_half as f64 / n as f64;
        assert!((p - 0.125).abs() < 0.005, "p {p}");
    }

    #[test]
    fn categorical_draws() {
        let cumulative = [0.2, 0.2, 0.7, 1.0];
        let mut s = stream(2);
        let mut counts = [0usize; 4];
        let n = 100_000;
        for _ in 0..n {
            counts[categorical_cumulative(&cumulative, &mut s)] += 1;
        }
        assert_eq!(counts[1], 0);
        for (k, &p) in [0.2, 0.0, 0.5, 0.3].iter().enumerate() {
            let share = counts[k] as f64 / n as f64;
            assert!((share - p).abs() < 0.006, "cause {k}: {share}");
        }
    }

    #[test]
    fn positions_are_uniform() {
        let mut s = stream(3);
        for n in [1usize, 3, 5, 1000] {
            let draws = 300_000;
            let mut counts = vec![0usize; n];
            for _ in 0..draws {
                counts[position(n, &mut s)] += 1;
            }
            // Each count is Binomial(draws, 1/n): within 5 standard deviations.
            let p = 1.0 / n as f64;
            let sd = (draws as f64 * p * (1.0 - p)).sqrt();
            for (k, &c) in counts.iter().enumerate() {
                let z = (c as f64 - draws as f64 * p).abs() / sd.max(1e-300);
                assert!(n == 1 || z < 5.0, "n={n}, position {k}: {c}");
            }
        }
        // Lemire's redraw: with n = 2³¹ + 1 nearly half of all words are redrawn, and every
        // position must still be below n.
        let n = (1usize << 31) + 1;
        for _ in 0..1000 {
            assert!(position(n, &mut s) < n);
        }
    }
}
