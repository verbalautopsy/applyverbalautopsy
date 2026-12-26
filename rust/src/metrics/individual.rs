//! Scores of individual calls: standardised chance-corrected accuracy, rank-weighted credit,
//! information gain, and the legacy mean chance-corrected concordance.

use super::deaths::{Deaths, RANKS};
use super::error::{MetricsError, Result, value_error};
use super::special::mean;

fn in_play(d: &Deaths) -> Result<Vec<usize>> {
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    Ok(play)
}

/// For each cause with test deaths, the mean of a per-death value over its test deaths.
fn by_cause(d: &Deaths, value: impl Fn(usize) -> f64) -> Result<Vec<f64>> {
    in_play(d)?;
    Ok(d.members()
        .iter()
        .map(|g| g.iter().map(|&i| value(i)).sum::<f64>() / g.len() as f64)
        .collect())
}

/// s_j(k): for each cause with test deaths, the proportion of its test deaths whose true cause is
/// in the top k (k = 1, 2 or 3).
pub fn hit_rates(d: &Deaths, k: usize) -> Result<Vec<f64>> {
    if !(1..=RANKS).contains(&k) {
        return Err(value_error(
            format!("k = {k}"),
            format!("must be 1 to {RANKS}"),
        ));
    }
    by_cause(d, |i| {
        let t = d.truth()[i];
        f64::from(u8::from(d.calls()[i][..k].contains(&Some(t))))
    })
}

/// Standardised chance-corrected accuracy, top k.
///
/// (Σ_j π0_j s_j(k) − c_k) / (1 − c_k), where c_k is the sum of the k largest fractions of the
/// standard. With the uniform standard (version 1, `standard = None`), c_k = k/J'. The result is
/// NaN when k ≥ J'.
pub fn sca(d: &Deaths, k: usize, standard: Option<&[f64]>) -> Result<f64> {
    let s = hit_rates(d, k)?;
    let w: Vec<f64> = match standard {
        None => vec![1.0 / s.len() as f64; s.len()],
        Some(w) => w.to_vec(),
    };
    let total: f64 = w.iter().sum();
    if w.len() != s.len() || (total - 1.0).abs() > 1e-8 + 1e-5 {
        return Err(value_error(
            "the standard",
            "needs one value per cause with test deaths, summing to 1",
        ));
    }
    let mut sorted = w.clone();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let c: f64 = sorted.iter().take(k).sum();
    if c >= 1.0 - 1e-12 {
        return Ok(f64::NAN);
    }
    let hit: f64 = w.iter().zip(&s).map(|(a, b)| a * b).sum();
    Ok((hit - c) / (1.0 - c))
}

/// Rank-weighted credit: 1, 1/2 or 1/3 when the true cause is ranked first, second or third.
///
/// (mean_j w̄_j − c₃) / (1 − c₃), with c₃ = (1/J') Σ_{r ≤ min(3, J')} 1/r, the credit of
/// ranking the same three causes for every death.
pub fn rr3(d: &Deaths) -> Result<f64> {
    let play = in_play(d)?;
    let wbar = by_cause(d, |i| {
        let t = d.truth()[i];
        d.calls()[i]
            .iter()
            .position(|&c| c == Some(t))
            .map_or(0.0, |r| 1.0 / (r + 1) as f64)
    })?;
    let jp = play.len();
    let c3 = (1..=RANKS.min(jp)).map(|r| 1.0 / r as f64).sum::<f64>() / jp as f64;
    Ok((mean(&wbar) - c3) / (1.0 - c3))
}

/// Information gain, and the proportion of deaths whose true cause got probability 0.
///
/// 1 − (1/J') Σ_j mean_{i: y_i = j}[−ln q̃_i(j)] / ln J', with q̃ = (1 − ε) q + ε/J.
/// Indeterminate mass lies on no cause, so it lowers q_i(y_i). Both values are NaN when the
/// method gives no probabilities.
pub fn information_gain(d: &Deaths, epsilon: f64) -> Result<(f64, f64)> {
    let play = in_play(d)?;
    if d.probs().is_none() {
        return Ok((f64::NAN, f64::NAN));
    }
    if !(epsilon > 0.0 && epsilon < 1.0) {
        return Err(value_error(
            format!("epsilon {epsilon}"),
            "must lie in (0, 1)",
        ));
    }
    let j = d.j() as f64;
    let q = |i: usize| d.probs_of(i).map_or(0.0, |p| p[d.truth()[i]]);
    let loss = by_cause(d, |i| -libm::log((1.0 - epsilon) * q(i) + epsilon / j))?;
    let zero = (0..d.n()).filter(|&i| q(i) == 0.0).count() as f64 / d.n() as f64;
    Ok((1.0 - mean(&loss) / libm::log(play.len() as f64), zero))
}

/// The legacy measure: Murray et al.'s mean chance-corrected concordance, CCC(k) averaged over
/// causes.
///
/// CCC_j(k) = (s_j(k) − k/N) / (1 − k/N), with N the size of the cause list (as published), and
/// the mean is taken over the causes with test deaths. It equals SCA_k when every cause on the
/// list has test deaths. The arithmetic is [`crate::standard::concordance`]'s, with the mean
/// exactly rounded. The checks are the metric set's: k is 1 to 3, at least two causes have test
/// deaths, and k ≥ N gives a value that is not finite rather than an error.
pub fn mean_ccc(d: &Deaths, k: usize) -> Result<f64> {
    if !(1..=RANKS).contains(&k) {
        return Err(value_error(
            format!("k = {k}"),
            format!("must be 1 to {RANKS}"),
        ));
    }
    in_play(d)?;
    let mut deaths = vec![0usize; d.j()];
    let mut hits = vec![0usize; d.j()];
    for (&t, calls) in d.truth().iter().zip(d.calls()) {
        deaths[t] += 1;
        if calls[..k].contains(&Some(t)) {
            hits[t] += 1;
        }
    }
    Ok(crate::standard::from_counts(d.j(), k, &deaths, &hits).mean)
}

#[cfg(test)]
mod tests {
    use super::super::deaths::Calls;
    use super::*;

    /// Three causes; truth a a b b c c; top calls a b b b c a, seconds where given.
    fn deaths() -> Deaths {
        let causes: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let truth = vec![0, 0, 1, 1, 2, 2];
        let calls: Vec<Calls> = vec![
            [Some(0), Some(1), None],
            [Some(1), Some(0), None],
            [Some(1), None, None],
            [Some(1), None, None],
            [Some(2), None, None],
            [Some(0), Some(1), Some(2)],
        ];
        let probs = vec![
            0.6, 0.4, 0.0, //
            0.3, 0.7, 0.0, //
            0.0, 1.0, 0.0, //
            0.1, 0.9, 0.0, //
            0.0, 0.0, 0.5, //
            0.5, 0.3, 0.2, //
        ];
        Deaths::new(causes, truth, calls, Some(probs)).unwrap()
    }

    #[test]
    fn sca_by_hand() {
        // s(1) = (1/2, 1, 1/2): mean 2/3; SCA1 = (2/3 − 1/3) / (2/3) = 1/2.
        let d = deaths();
        assert!((sca(&d, 1, None).unwrap() - 0.5).abs() < 1e-15);
        // s(2) = (1, 1, 1/2): mean 5/6; SCA2 = (5/6 − 2/3) / (1/3) = 1/2.
        assert!((sca(&d, 2, None).unwrap() - 0.5).abs() < 1e-14);
        // k = J' is undefined.
        assert!(sca(&d, 3, None).unwrap().is_nan());
        // Mean CCC equals SCA when every cause is in play.
        assert!((mean_ccc(&d, 1).unwrap() - 0.5).abs() < 1e-15);
    }

    #[test]
    fn rr3_by_hand() {
        // Credits: a: 1, 1/2; b: 1, 1; c: 1, 1/3. Means 3/4, 1, 2/3; overall 29/36.
        // c3 = (1 + 1/2 + 1/3) / 3 = 11/18. RR3 = (29/36 − 22/36) / (14/36) = 1/2.
        let d = deaths();
        assert!((rr3(&d).unwrap() - 0.5).abs() < 1e-14);
    }

    #[test]
    fn information_gain_by_hand() {
        let d = deaths();
        let eps = 0.01;
        let q = [0.6, 0.3, 1.0, 0.9, 0.5, 0.2];
        let l = |x: f64| -((1.0 - eps) * x + eps / 3.0).ln();
        let per = [
            (l(q[0]) + l(q[1])) / 2.0,
            (l(q[2]) + l(q[3])) / 2.0,
            (l(q[4]) + l(q[5])) / 2.0,
        ];
        let expected = 1.0 - (per.iter().sum::<f64>() / 3.0) / 3f64.ln();
        let (is, zero) = information_gain(&d, eps).unwrap();
        assert!((is - expected).abs() < 1e-14);
        assert_eq!(zero, 0.0);
    }

    #[test]
    fn errors() {
        let d = deaths();
        assert!(hit_rates(&d, 0).is_err());
        assert!(sca(&d, 1, Some(&[0.5, 0.5])).is_err());
        let one = d.subset(&[0, 1]).unwrap();
        assert!(matches!(
            sca(&one, 1, None),
            Err(MetricsError::TooFewCauses { in_play: 1 })
        ));
    }
}
