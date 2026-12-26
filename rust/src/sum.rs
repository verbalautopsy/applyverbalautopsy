//! Exactly rounded summation for the standard measures, so that a CSMF error or a mean CCC does
//! not depend on the order of the causes.

/// An accumulator whose value is the correctly rounded sum of every `f64` added, whatever the
/// order of the additions.
///
/// The method is Shewchuk's (1997, "Adaptive precision floating-point arithmetic and fast robust
/// geometric predicates", *Discrete & Computational Geometry* 18: 305–363). The exact running
/// sum is kept as a short list of non-overlapping partial sums, and each step is an error-free
/// two-sum. The final step rounds the partials once, with ties to even, as Python's `math.fsum`
/// does.
///
/// The values must be finite, and the exact sum of their magnitudes must stay well inside the
/// `f64` range. Every use here adds numbers of magnitude at most 2 (differences of fractions and
/// chance-corrected proportions), so a sum of fewer than 2^52 values cannot overflow.
#[derive(Debug, Clone, Default)]
pub(crate) struct ExactSum {
    /// Non-overlapping partial sums, in increasing order of magnitude, none zero.
    partials: Vec<f64>,
}

impl ExactSum {
    /// An empty sum (value 0).
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Adds `x` exactly.
    pub(crate) fn add(&mut self, x: f64) {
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
    pub(crate) fn value(&self) -> f64 {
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
        // If the remainder is exactly half an ulp and the next partial pushes the same way, round
        // away from the tie: the true sum is beyond the half-way point.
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
    /// `m0 + (sum - n m0) / n`, where `sum - n m0` is computed exactly (a fused multiply-add gives
    /// the rounding error of `n m0`). Within one unit in the last place of the true mean and,
    /// unlike `value() / n`, exactly `x` when every value added was `x` (R's `mean` makes the same
    /// second pass). `None` when `n == 0`.
    pub(crate) fn mean(&self, n: usize) -> Option<f64> {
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
pub(crate) fn exact_sum<I: IntoIterator<Item = f64>>(values: I) -> f64 {
    let mut sum = ExactSum::new();
    for v in values {
        sum.add(v);
    }
    sum.value()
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
}
