//! Exactly rounded summation and sample quantiles.
//!
//! Concept notes: `docs/concepts/core/csmf.md` (numerical concerns). Sums over deaths are
//! computed exactly rounded, so a CSMF does not depend on record order or on how work is
//! split across threads.

use crate::error::{Error, Result};

/// An accumulator whose value is the correctly rounded sum of every `f64` added, whatever
/// the order of the additions.
///
/// The method is Shewchuk's (1997, "Adaptive precision floating-point arithmetic and fast
/// robust geometric predicates", *Discrete & Computational Geometry* 18: 305–363): the exact
/// running sum is kept as a short list of non-overlapping partial sums, each step being an
/// error-free two-sum. The final step rounds the partials once, with ties to even, the way
/// Python's `math.fsum` does.
///
/// Precondition: the values are finite and the exact sum of their magnitudes stays well
/// inside the `f64` range. Every use in this crate adds numbers in [0, 1], so a sum of fewer
/// than 2^53 values cannot overflow.
#[derive(Debug, Clone, Default)]
pub struct ExactSum {
    /// Non-overlapping partial sums, in increasing order of magnitude, none zero.
    partials: Vec<f64>,
}

impl ExactSum {
    /// An empty sum (value 0).
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `x` exactly.
    pub fn add(&mut self, x: f64) {
        let mut x = x;
        let mut kept = 0;
        for j in 0..self.partials.len() {
            let mut y = self.partials[j];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            // Two-sum: hi + lo == x + y exactly, |lo| <= ulp(hi) / 2.
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0.0 {
                self.partials[kept] = lo;
                kept += 1;
            }
            x = hi;
        }
        self.partials.truncate(kept);
        if x != 0.0 {
            self.partials.push(x);
        }
    }

    /// The exact sum rounded once to the nearest `f64` (ties to even).
    pub fn value(&self) -> f64 {
        let p = &self.partials;
        let Some(mut n) = p.len().checked_sub(1) else {
            return 0.0;
        };
        let mut hi = p[n];
        let mut lo = 0.0;
        // Add the partials from the largest down until the sum becomes inexact.
        while n > 0 {
            let x = hi;
            n -= 1;
            let y = p[n];
            hi = x + y;
            let y_rounded = hi - x;
            lo = y - y_rounded;
            if lo != 0.0 {
                break;
            }
        }
        // If the remainder is exactly half an ulp and the next partial pushes the same way,
        // round away from the tie: the true sum is beyond the half-way point.
        if n > 0 && ((lo < 0.0 && p[n - 1] < 0.0) || (lo > 0.0 && p[n - 1] > 0.0)) {
            let y = lo * 2.0;
            let x = hi + y;
            let y_rounded = x - hi;
            if y == y_rounded {
                hi = x;
            }
        }
        hi
    }

    /// The exact sum divided by `n`, refined once: `m0 = value() / n`, then
    /// `m0 + (sum - n m0) / n`, where `sum - n m0` is computed exactly (an FMA gives the
    /// rounding error of `n m0`). The result is within one unit in the last place of the true
    /// mean and, unlike `value() / n`, returns `x` exactly when every value added was `x`.
    /// (R's `mean` makes the same second pass.) Returns `None` when `n == 0`.
    pub fn mean(&self, n: usize) -> Option<f64> {
        if n == 0 {
            return None;
        }
        // n is far below 2^53 for anything held in memory, so the conversion is exact.
        let n = n as f64;
        let m0 = self.value() / n;
        let product = n * m0;
        let product_error = n.mul_add(m0, -product);
        let mut residual = self.clone();
        residual.add(-product);
        residual.add(-product_error);
        Some(m0 + residual.value() / n)
    }
}

/// The correctly rounded sum of `values` (see [`ExactSum`]).
pub fn exact_sum<I: IntoIterator<Item = f64>>(values: I) -> f64 {
    let mut sum = ExactSum::new();
    for v in values {
        sum.add(v);
    }
    sum.value()
}

/// Sample quantile by Hyndman and Fan (1996) definition 7, the default of R's `quantile`.
///
/// `sorted` must be in non-decreasing order and non-empty; `p` in [0, 1]. The arithmetic
/// follows R's: the 1-based position is `1 + (n - 1) p`, and the value is
/// `(1 - h) x[lo] + h x[lo + 1]`, interpolating only when the two neighbours differ.
pub fn quantile_type7(sorted: &[f64], p: f64) -> Result<f64> {
    if sorted.is_empty() {
        return Err(Error::Empty {
            context: "quantile".into(),
        });
    }
    if !(0.0..=1.0).contains(&p) {
        return Err(Error::OutOfRange {
            context: "quantile probability".into(),
            value: p,
            min: 0.0,
            max: 1.0,
        });
    }
    let n = sorted.len();
    // usize -> f64 is exact for any slice that fits in memory (n < 2^53).
    let index = 1.0 + (n as f64 - 1.0) * p;
    let lo = index.floor();
    let h = index - lo;
    // `lo` is in [1, n] because p is in [0, 1]; the conversion back is exact.
    let lo_i = lo as usize - 1;
    let x_lo = sorted[lo_i];
    if h == 0.0 || lo_i + 1 >= n {
        return Ok(x_lo);
    }
    let x_hi = sorted[lo_i + 1];
    if x_hi == x_lo {
        return Ok(x_lo);
    }
    Ok((1.0 - h) * x_lo + h * x_hi)
}

/// The median as R computes it: the middle value, or the mean of the two middle values.
/// `sorted` must be non-empty and in non-decreasing order.
pub fn median_sorted(sorted: &[f64]) -> Result<f64> {
    let n = sorted.len();
    if n == 0 {
        return Err(Error::Empty {
            context: "median".into(),
        });
    }
    if n % 2 == 1 {
        Ok(sorted[n / 2])
    } else {
        Ok((sorted[n / 2 - 1] + sorted[n / 2]) / 2.0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small deterministic generator for invariant tests (xorshift64*). Not for modelling.
    pub(crate) struct TestRng(u64);

    impl TestRng {
        pub(crate) fn new(seed: u64) -> Self {
            Self(seed.max(1))
        }
        pub(crate) fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        /// Uniform on [0, 1) with 53 random bits.
        pub(crate) fn unit(&mut self) -> f64 {
            (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
        }
        pub(crate) fn below(&mut self, n: usize) -> usize {
            (self.next_u64() % n as u64) as usize
        }
        pub(crate) fn shuffle<T>(&mut self, v: &mut [T]) {
            for i in (1..v.len()).rev() {
                let j = self.below(i + 1);
                v.swap(i, j);
            }
        }
        /// A random probability vector of length n (normalised uniforms).
        pub(crate) fn distribution(&mut self, n: usize) -> Vec<f64> {
            let raw: Vec<f64> = (0..n).map(|_| self.unit() + 1e-3).collect();
            let total = exact_sum(raw.iter().copied());
            raw.into_iter().map(|x| x / total).collect()
        }
    }

    #[test]
    fn empty_and_single() {
        assert_eq!(exact_sum([]), 0.0);
        assert_eq!(exact_sum([0.3]), 0.3);
        assert_eq!(exact_sum([0.0, -0.0]), 0.0);
    }

    #[test]
    fn tenths_sum_exactly_to_one() {
        // Ten copies of 0.1 sum to 1.0 when rounded once; a running sum gives 0.9999999999999999.
        let naive: f64 = [0.1; 10].iter().sum();
        assert_ne!(naive, 1.0);
        assert_eq!(exact_sum([0.1; 10]), 1.0);
    }

    #[test]
    fn cancellation_is_exact() {
        assert_eq!(
            exact_sum([1e100, 1.0, -1e100, 1e-100, 1e50, -1.0, -1e50]),
            1e-100
        );
        assert_eq!(exact_sum([2.0_f64.powi(53), 1.0, -(2.0_f64.powi(53))]), 1.0);
    }

    #[test]
    fn ties_round_to_even_across_partials() {
        // 1 + 2^-53 is exactly half an ulp above 1: ties to even gives 1.
        assert_eq!(exact_sum([1.0, 2.0_f64.powi(-53)]), 1.0);
        // A further tiny positive amount pushes it past the half-way point: round up.
        assert_eq!(
            exact_sum([1.0, 2.0_f64.powi(-53), 2.0_f64.powi(-100)]),
            1.0 + f64::EPSILON
        );
        // From Python's fsum tests: [1e-16, 1, 1e16] rounds the last digit up.
        assert_eq!(exact_sum([1e-16, 1.0, 1e16]), 10000000000000002.0);
    }

    #[test]
    fn order_does_not_matter() {
        let mut rng = TestRng::new(7);
        let mut values: Vec<f64> = (0..2000).map(|_| rng.unit() * 1e-3).collect();
        values.extend((0..50).map(|_| rng.unit()));
        let reference = exact_sum(values.iter().copied());
        for _ in 0..20 {
            rng.shuffle(&mut values);
            assert_eq!(
                exact_sum(values.iter().copied()).to_bits(),
                reference.to_bits()
            );
        }
    }

    #[test]
    fn mean_of_equal_values_is_the_value() {
        let mut rng = TestRng::new(13);
        for _ in 0..2000 {
            let x = rng.unit();
            let n = 1 + rng.below(50);
            let mut s = ExactSum::new();
            for _ in 0..n {
                s.add(x);
            }
            assert_eq!(s.mean(n), Some(x), "{x} x {n}");
        }
        // The plain quotient is not always exact: three 0.2s.
        assert_ne!(exact_sum([0.2; 3]) / 3.0, 0.2);
        assert_eq!(ExactSum::new().mean(0), None);
        let mut s = ExactSum::new();
        for x in [0.1, 0.2, 0.3, 0.4] {
            s.add(x);
        }
        assert!((s.mean(4).unwrap() - 0.25).abs() <= f64::EPSILON / 4.0);
    }

    #[test]
    fn quantile_hand_cases() {
        let x = [0.1, 0.2, 0.3, 0.4];
        assert_eq!(quantile_type7(&x, 0.0).unwrap(), 0.1);
        assert_eq!(quantile_type7(&x, 1.0).unwrap(), 0.4);
        // Position 1 + 3 * 0.5 = 2.5: halfway between 0.2 and 0.3.
        assert!((quantile_type7(&x, 0.5).unwrap() - 0.25).abs() < 1e-15);
        // Position 1 + 3 * 0.025 = 1.075: 0.1 + 0.075 * 0.1.
        assert!((quantile_type7(&x, 0.025).unwrap() - 0.1075).abs() < 1e-15);
        assert_eq!(quantile_type7(&[5.0], 0.3).unwrap(), 5.0);
        assert_eq!(quantile_type7(&[2.0, 2.0, 2.0], 0.4).unwrap(), 2.0);
        assert!(quantile_type7(&[], 0.5).is_err());
        assert!(quantile_type7(&x, 1.5).is_err());
    }

    #[test]
    fn median_hand_cases() {
        assert_eq!(median_sorted(&[1.0, 2.0, 9.0]).unwrap(), 2.0);
        assert_eq!(median_sorted(&[1.0, 2.0, 3.0, 9.0]).unwrap(), 2.5);
        assert!(median_sorted(&[]).is_err());
    }
}
