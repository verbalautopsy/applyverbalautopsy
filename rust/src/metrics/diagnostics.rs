//! Diagnostics: where a method's errors go, and why its CSMF can look better than its calls.

use serde::Serialize;

use super::deaths::Deaths;
use super::error::{MetricsError, Result};
use super::joint::{Rule, outputs};

/// Counts of top calls by reference cause, row by row. There are J' rows, one for each cause
/// with test deaths, each of J + 1 counts: one for each of the J causes and, last, one for no
/// cause.
pub fn confusion(d: &Deaths) -> Vec<u64> {
    let play = d.in_play();
    let w = d.j() + 1;
    let mut row_of = vec![0usize; d.j()];
    for (r, &j) in play.iter().enumerate() {
        row_of[j] = r;
    }
    let mut table = vec![0u64; play.len() * w];
    for (t, c) in d.truth().iter().zip(d.calls()) {
        table[row_of[*t] * w + c[0].unwrap_or(d.j())] += 1;
    }
    table
}

/// Pontius and Millones's split of the top-1 errors at the test deaths' own CSMF.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuantityAllocation {
    /// The proportion of deaths whose top call is their true cause.
    pub accuracy: f64,
    /// The TVD between the true and counted CSMFs, which is the proportion of deaths whose errors
    /// distort the CSMF.
    pub quantity: f64,
    /// Σ_j min(FN_j, FP_j) / n, the proportion of deaths whose errors cancel.
    pub allocation: f64,
}

/// Pontius and Millones's split of the top-1 errors: 1 − accuracy = quantity + allocation. No
/// cause counts as a category of its own.
pub fn quantity_allocation(d: &Deaths) -> QuantityAllocation {
    let w = d.j() + 1;
    let mut true_n = vec![0i64; w];
    let mut call_n = vec![0i64; w];
    let mut hits = vec![0i64; w];
    for (&t, c) in d.truth().iter().zip(d.calls()) {
        let top = c[0].unwrap_or(d.j());
        true_n[t] += 1;
        call_n[top] += 1;
        if top == t {
            hits[t] += 1;
        }
    }
    let n = d.n() as f64;
    let quantity: i64 = true_n.iter().zip(&call_n).map(|(a, b)| (a - b).abs()).sum();
    let allocation: i64 = (0..w)
        .map(|k| (true_n[k] - hits[k]).min(call_n[k] - hits[k]))
        .sum();
    QuantityAllocation {
        accuracy: hits.iter().sum::<i64>() as f64 / n,
        quantity: 0.5 * quantity as f64 / n,
        allocation: allocation as f64 / n,
    }
}

/// A method's home composition, the CSMF h at which the method's errors cancel
/// ([`home_composition`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HomeComposition {
    /// The causes with test deaths.
    pub causes: Vec<String>,
    /// The CSMF h over them.
    pub home: Vec<f64>,
    /// λ. It is 1 when no output leaves the causes with test deaths; otherwise 1 − λ is the leak.
    pub eigenvalue: f64,
}

/// The method's home composition, the CSMF at which the method's errors cancel: the CSMF h over
/// the causes with test deaths for which h' M̄ = λ h'.
///
/// M̄ is the mean output of each cause's test deaths, restricted to the causes with test deaths.
/// It is not negative, so its largest eigenvalue λ is real, with an eigenvector h ≥ 0 (Perron and
/// Frobenius). When no output leaves the causes with test deaths, λ = 1 and the method's CSMF
/// errors cancel exactly at h. Otherwise 1 − λ is the leak. The result holds h and λ (as
/// `eigenvalue`).
///
/// h is found by power iteration on (I + M̄')/2, which has the same eigenvectors and no other
/// eigenvalue of the same size, starting from the uniform CSMF, and is then refined by inverse
/// iteration. When the largest eigenvalue is repeated (a method whose calls never cross between
/// two groups of causes), h is not unique, and this gives one of them.
pub fn home_composition(d: &Deaths, rule: Rule) -> Result<HomeComposition> {
    let play = d.in_play();
    let jp = play.len();
    if jp < 2 {
        return Err(MetricsError::TooFewCauses { in_play: jp });
    }
    let out = outputs(d, rule)?;
    let w = d.j() + 1;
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
    // h' M̄: the left product.
    let left = |h: &[f64]| -> Vec<f64> {
        (0..jp)
            .map(|c| (0..jp).map(|r| h[r] * mbar[r * jp + c]).sum())
            .collect()
    };
    let normalise = |v: &mut Vec<f64>| {
        let s: f64 = v.iter().map(|x| x.abs()).sum();
        if s > 0.0 {
            v.iter_mut().for_each(|x| *x = x.abs() / s);
        }
    };
    let mut h = vec![1.0 / jp as f64; jp];
    for _ in 0..100_000 {
        let hm = left(&h);
        let mut next: Vec<f64> = h.iter().zip(&hm).map(|(a, b)| 0.5 * (a + b)).collect();
        normalise(&mut next);
        let change = next
            .iter()
            .zip(&h)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        h = next;
        if change < 1e-15 {
            break;
        }
    }
    let rayleigh = |h: &[f64]| -> f64 {
        let hm = left(h);
        let num: f64 = hm.iter().zip(h).map(|(a, b)| a * b).sum();
        let den: f64 = h.iter().map(|x| x * x).sum();
        num / den
    };
    // Inverse iteration: solve (M̄' − μ I) x = h for a shift μ just above λ.
    let lambda = rayleigh(&h);
    let shift = lambda + 1e-10 * lambda.abs().max(1.0);
    for _ in 0..3 {
        let mut a: Vec<f64> = (0..jp * jp)
            .map(|k| {
                let (r, c) = (k / jp, k % jp);
                mbar[c * jp + r] - if r == c { shift } else { 0.0 }
            })
            .collect();
        match solve(&mut a, &h, jp) {
            Some(mut x) => {
                normalise(&mut x);
                if x.iter().all(|v| v.is_finite()) {
                    h = x;
                }
            }
            None => break,
        }
    }
    Ok(HomeComposition {
        causes: play.iter().map(|&j| d.causes()[j].clone()).collect(),
        eigenvalue: rayleigh(&h),
        home: h,
    })
}

/// Solves a x = b (a: n × n, row by row; overwritten) by Gaussian elimination with partial
/// pivoting. `None` if a is singular to working precision.
fn solve(a: &mut [f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut x = b.to_vec();
    for col in 0..n {
        let pivot =
            (col..n).max_by(|&r, &s| a[r * n + col].abs().total_cmp(&a[s * n + col].abs()))?;
        if a[pivot * n + col] == 0.0 {
            return None;
        }
        if pivot != col {
            for k in 0..n {
                a.swap(col * n + k, pivot * n + k);
            }
            x.swap(col, pivot);
        }
        for r in col + 1..n {
            let f = a[r * n + col] / a[col * n + col];
            if f != 0.0 {
                for k in col..n {
                    a[r * n + k] -= f * a[col * n + k];
                }
                x[r] -= f * x[col];
            }
        }
    }
    for col in (0..n).rev() {
        let s: f64 = (col + 1..n).map(|k| a[col * n + k] * x[k]).sum();
        x[col] = (x[col] - s) / a[col * n + col];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::super::deaths::Calls;
    use super::*;

    fn deaths(calls: &[usize]) -> Deaths {
        let causes: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let truth = vec![0, 0, 1, 1, 2, 2];
        let calls: Vec<Calls> = calls.iter().map(|&c| [Some(c), None, None]).collect();
        Deaths::new(causes, truth, calls, None).unwrap()
    }

    #[test]
    fn quantity_and_allocation() {
        // Calls a b | b a | c c: two errors that swap a and b cancel (allocation 2/6), and the
        // CSMF is exact (quantity 0).
        let d = deaths(&[0, 1, 1, 0, 2, 2]);
        let qa = quantity_allocation(&d);
        assert!((qa.accuracy - 4.0 / 6.0).abs() < 1e-15);
        assert_eq!(qa.quantity, 0.0);
        assert!((qa.allocation - 2.0 / 6.0).abs() < 1e-15);
        assert_eq!(confusion(&d), vec![1, 1, 0, 0, 1, 1, 0, 0, 0, 0, 2, 0]);
    }

    #[test]
    fn home_of_a_mixing_method() {
        // M̄ rows: a → (1/2, 1/2, 0), b → (1/2, 1/2, 0), c → (0, 1/2, 1/2). The home is where
        // h' M̄ = h': h = (1/2, 1/2, 0), λ = 1.
        let d = deaths(&[0, 1, 0, 1, 1, 2]);
        let h = home_composition(&d, Rule::Counted).unwrap();
        assert!((h.eigenvalue - 1.0).abs() < 1e-12, "{}", h.eigenvalue);
        for (x, e) in h.home.iter().zip([0.5, 0.5, 0.0]) {
            assert!((x - e).abs() < 1e-10, "{:?}", h.home);
        }
    }

    #[test]
    fn solves_by_hand() {
        let mut a = vec![2.0, 1.0, 1.0, 3.0];
        let x = solve(&mut a, &[3.0, 5.0], 2).unwrap();
        assert!((x[0] - 0.8).abs() < 1e-15 && (x[1] - 1.4).abs() < 1e-15);
        assert!(solve(&mut [1.0, 2.0, 2.0, 4.0], &[1.0, 1.0], 2).is_none());
    }
}
