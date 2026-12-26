//! Special functions, written from their definitions: exactly rounded sums, the beta-binomial
//! probabilities, the regularised incomplete beta function, and Student's t.

use super::error::{MetricsError, Result, value_error};

/// The exactly rounded sum of `values` (Shewchuk's algorithm, as Python's `math.fsum`): the
/// partial sums are kept without rounding error and rounded once at the end. Finite inputs only.
pub fn fsum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut partials: Vec<f64> = Vec::new();
    for mut x in values {
        let mut i = 0;
        for j in 0..partials.len() {
            let mut y = partials[j];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0.0 {
                partials[i] = lo;
                i += 1;
            }
            x = hi;
        }
        partials.truncate(i);
        if x != 0.0 {
            partials.push(x);
        }
    }
    // Sum from the top, stopping when the rounding is exact; then correct a half-way case.
    let Some(mut hi) = partials.pop() else {
        return 0.0;
    };
    let mut lo = 0.0;
    while let Some(x) = partials.pop() {
        let y = x;
        let x = hi;
        hi = x + y;
        let yr = hi - x;
        lo = y - yr;
        if lo != 0.0 {
            break;
        }
    }
    let same_sign = |next: &f64| (lo < 0.0 && *next < 0.0) || (lo > 0.0 && *next > 0.0);
    if partials.last().is_some_and(same_sign) {
        let y = lo * 2.0;
        let x = hi + y;
        let yr = x - hi;
        if y == yr {
            hi = x;
        }
    }
    hi
}

/// P(N = n) for n = 0, …, m, where N is beta-binomial with m trials and parameters a, b > 0.
///
/// From P(0) (in logs) and the ratios P(n + 1) / P(n), then normalised, so that the
/// probabilities sum to 1 to rounding error for any m.
pub fn beta_binomial_pmf(m: u64, a: f64, b: f64) -> Result<Vec<f64>> {
    if !(a > 0.0 && b > 0.0 && a.is_finite() && b.is_finite()) {
        return Err(value_error(
            format!("beta-binomial parameters a = {a}, b = {b}"),
            "must be finite and > 0",
        ));
    }
    let mf = m as f64;
    let log_p0 =
        libm::lgamma(mf + b) + libm::lgamma(a + b) - libm::lgamma(mf + a + b) - libm::lgamma(b);
    if m == 0 {
        return Ok(vec![1.0]);
    }
    let p0 = libm::exp(log_p0);
    let mut p = Vec::with_capacity(m as usize + 1);
    p.push(p0);
    let mut running = 1.0;
    for k in 0..m {
        let n = k as f64;
        let ratio = (mf - n) * (n + a) / ((n + 1.0) * (mf - n - 1.0 + b));
        running *= ratio;
        p.push(p0 * running);
    }
    let total = fsum(p.iter().copied());
    for x in &mut p {
        *x /= total;
    }
    Ok(p)
}

/// The continued fraction of the incomplete beta function, by the modified Lentz method.
fn beta_continued_fraction(a: f64, b: f64, x: f64) -> Result<f64> {
    const TINY: f64 = 1e-300;
    let guard = |v: f64| if v.abs() > TINY { v } else { TINY };
    let mut c = 1.0;
    let mut d = 1.0 / guard(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for k in 1..1000 {
        let k = f64::from(k);
        for numerator in [
            k * (b - k) * x / ((a + 2.0 * k - 1.0) * (a + 2.0 * k)),
            -(a + k) * (a + b + k) * x / ((a + 2.0 * k) * (a + 2.0 * k + 1.0)),
        ] {
            d = 1.0 / guard(1.0 + numerator * d);
            c = guard(1.0 + numerator / c);
            h *= d * c;
        }
        if (d * c - 1.0).abs() < 1e-15 {
            return Ok(h);
        }
    }
    Err(MetricsError::Convergence(format!(
        "the incomplete beta function (a = {a}, b = {b}, x = {x})"
    )))
}

/// The regularised incomplete beta function I_x(a, b), for 0 ≤ x ≤ 1 and a, b > 0.
pub fn betainc(a: f64, b: f64, x: f64) -> Result<f64> {
    if !(0.0..=1.0).contains(&x) {
        return Err(value_error(format!("x = {x}"), "must lie in [0, 1]"));
    }
    if x == 0.0 || x == 1.0 {
        return Ok(x);
    }
    let front = libm::exp(
        libm::lgamma(a + b) - libm::lgamma(a) - libm::lgamma(b)
            + a * libm::log(x)
            + b * libm::log(1.0 - x),
    );
    if x < (a + 1.0) / (a + b + 2.0) {
        Ok(front * beta_continued_fraction(a, b, x)? / a)
    } else {
        Ok(1.0 - front * beta_continued_fraction(b, a, 1.0 - x)? / b)
    }
}

/// P(T ≤ t) for Student's t with `df` degrees of freedom.
pub fn t_cdf(t: f64, df: f64) -> Result<f64> {
    let tail = 0.5 * betainc(df / 2.0, 0.5, df / (df + t * t))?;
    Ok(if t > 0.0 { 1.0 - tail } else { tail })
}

/// The p quantile of Student's t with `df` degrees of freedom, by bisection on [`t_cdf`].
pub fn t_quantile(p: f64, df: f64) -> Result<f64> {
    if !(p > 0.0 && p < 1.0) {
        return Err(value_error(format!("p = {p}"), "must lie in (0, 1)"));
    }
    if !(df > 0.0 && df.is_finite()) {
        return Err(value_error(format!("df = {df}"), "must be finite and > 0"));
    }
    if p < 0.5 {
        return Ok(-t_quantile(1.0 - p, df)?);
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    while t_cdf(hi, df)? < p {
        lo = hi;
        hi *= 2.0;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if t_cdf(mid, df)? < p {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo < 1e-13 * hi.max(1.0) {
            break;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// The mean of `values`, or NaN when there are none.
pub(crate) fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// The sample standard deviation, with n − 1 in the denominator, or NaN for fewer than two
/// values.
pub(crate) fn std_dev(values: &[f64]) -> f64 {
    let m = mean(values);
    let ss: f64 = values.iter().map(|x| (x - m) * (x - m)).sum();
    (ss / (values.len() as f64 - 1.0)).sqrt()
}

/// The median, or NaN when there are no values.
pub(crate) fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return f64::NAN;
    }
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1.0)
    }

    #[test]
    fn fsum_is_exact() {
        assert_eq!(fsum([0.1; 10]), 1.0);
        assert_eq!(
            fsum([1e100, 1.0, -1e100, 1e-100, 1e50, -1.0, -1e50]),
            1e-100
        );
        assert_eq!(fsum([]), 0.0);
        assert_eq!(fsum([2.0f64.powi(53), 1.0, 1e-16]), 9_007_199_254_740_994.0);
    }

    #[test]
    fn beta_binomial_by_hand() {
        // a = 1, b = 1 is uniform on 0..=m.
        let p = beta_binomial_pmf(4, 1.0, 1.0).unwrap();
        for x in &p {
            assert!(close(*x, 0.2, 1e-14));
        }
        // m = 1: Bernoulli(a / (a + b)).
        let p = beta_binomial_pmf(1, 1.0, 3.0).unwrap();
        assert!(close(p[1], 0.25, 1e-14));
        assert_eq!(beta_binomial_pmf(0, 1.0, 3.0).unwrap(), vec![1.0]);
        assert!(beta_binomial_pmf(3, 0.0, 1.0).is_err());
    }

    #[test]
    fn betainc_by_hand() {
        // I_x(1, 1) = x; I_x(a, 1) = x^a; I_{1/2}(a, a) = 1/2.
        assert!(close(betainc(1.0, 1.0, 0.3).unwrap(), 0.3, 1e-14));
        assert!(close(
            betainc(2.5, 1.0, 0.4).unwrap(),
            0.4f64.powf(2.5),
            1e-13
        ));
        assert!(close(betainc(3.7, 3.7, 0.5).unwrap(), 0.5, 1e-13));
        assert!(betainc(1.0, 1.0, 1.5).is_err());
    }

    #[test]
    fn t_by_hand() {
        // t with 1 df is Cauchy: P(T <= 1) = 3/4. With 2 df, the 0.975 quantile is 4.302653.
        assert!(close(t_cdf(1.0, 1.0).unwrap(), 0.75, 1e-13));
        assert!(close(
            t_quantile(0.975, 2.0).unwrap(),
            4.302_652_729_696_142,
            1e-10
        ));
        assert!(close(
            t_quantile(0.025, 19.0).unwrap(),
            -2.093_024_054_408_263,
            1e-10
        ));
        assert!(t_quantile(1.0, 3.0).is_err());
    }

    #[test]
    fn summaries() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert!(close(
            std_dev(&[1.0, 2.0, 3.0, 4.0]),
            1.290_994_448_735_805_6,
            1e-14
        ));
    }
}
