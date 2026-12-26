//! Version 2's realistic design (`ava-metrics/2`). The module makes the expected CSMF π₀ ready
//! for a test split, and computes exactly the best answer that uses no information about the
//! deaths for populations whose CSMFs are drawn from Dirichlet(κπ₀).
//!
//! The expected total variation distance (TVD) of a constant answer q is separable by cause,
//! E TVD(q, π_m) = ½ Σ_j E|q_j − π_m,j|, and each cause's fraction has a known marginal
//! distribution. For m deaths it is n_j/m with n_j ~ BetaBinomial(m, κπ₀_j, κ(1 − π₀_j)), and
//! for the whole population it is Beta(κπ₀_j, κ(1 − π₀_j)).
//!
//! For m deaths, each term is convex and piecewise linear in q_j, with slope 2F_j(k/m) − 1 on
//! [k/m, (k + 1)/m]. Under Σ q_j = 1 the minimum takes the m smallest slopes over all causes,
//! each a step of 1/m, so the best answer is a lattice point c/m. Tied slopes give the same
//! error. They are taken in cause order, so the answer is deterministic.
//!
//! For the whole population, q_j = F_j⁻¹(τ), with one τ for every cause, set so that the q_j sum
//! to 1. For X ~ Beta(a, b) with mean μ, E|q − X| = q(2F(q) − 1) + μ − 2μ I_q(a + 1, b).
//!
//! With a uniform centre and κ = J′ (version 1's Dirichlet(1)), the uniform answer is among the
//! best, and the errors are [`reference_error`](super::reference_error)'s.
//!
//! These best answers are the references for the realistic joint-gain curve JG_R, which is
//! version 1's curve with CSMFs drawn from Dirichlet(κπ₀) on random streams of its own. They are
//! also the references for R = JG_R(∞), for R at the sensitivity values of κ, for the errors at
//! the test deaths' own CSMF, and for R at real CSMFs. The method is described in the README of
//! the Python reference implementation (`reference/ava-metrics` in the source repository).

use std::collections::HashMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::deaths::Deaths;
use super::design::{Design, Size};
use super::error::{MetricsError, Result, value_error};
use super::joint::{CsmfOf, Curve, Mix, Rule, Scale, as_csmf, curve_on, outputs, tvd};
use super::parallel::{KeepGoing, Workers};
use super::rng::StreamKey;
use super::special::{beta_binomial_pmf, betainc, fsum};

/// The floor φ. A cause with test deaths whose fraction in π₀ is below it is raised to it.
pub const FLOOR: f64 = 1e-4;

/// Version 2's concentration κ. CSMFs drawn from Dirichlet(κπ₀) with κ = 30 differ from π₀, in
/// TVD, by about as much as the CSMFs of real test sets of adult deaths differ from WHO's estimates
/// for their settings; estimates of κ from such comparisons ranged from about 17 to 40.
pub const KAPPA: f64 = 30.0;

/// The other values of κ at which R is reported, for sensitivity. They bracket the estimates for
/// adult deaths. The CSMFs of child deaths were found to differ more from WHO's estimates (κ about
/// 3).
pub const SENSITIVITY: [f64; 2] = [10.0, 100.0];

/// The expected CSMF π₀ made ready for one test split.
///
/// π₀ is given over the method's whole cause list, by cause ID, and normalised over that list. A
/// cause with test deaths whose fraction is then below the floor is raised to it. Only the causes
/// with test deaths are kept, and π₀ is normalised over them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Centre {
    /// Where π₀ comes from (source, round, year, setting, cause map), as the caller gives it.
    pub label: String,
    /// SHA-256 of π₀ as given: the cause IDs in the cause list's order, joined by the unit
    /// separator (0x1F), then each one's value as a 64-bit little-endian float.
    pub checksum: String,
    /// The causes with test deaths, by ID, in the cause list's order.
    pub causes: Vec<String>,
    /// π₀ over the causes with test deaths, in the same order. It sums to 1.
    pub shares: Vec<f64>,
    /// The fraction π₀ gave to causes without test deaths, which are dropped.
    pub dropped: f64,
    /// The causes with test deaths raised to the floor, by ID.
    pub raised: Vec<String>,
    /// The floor.
    pub floor: f64,
}

/// A CSMF given by cause ID over the method's whole cause list, in the list's order, after the
/// checks every such CSMF needs: each cause on the list once, each value finite and >= 0, the
/// total above 0, and some fraction on a cause with test deaths. `what` names it in errors.
fn given_over_list<S: AsRef<str>>(
    d: &Deaths,
    ids: &[S],
    values: &[f64],
    what: &'static str,
) -> Result<Vec<f64>> {
    if ids.len() != values.len() {
        return Err(MetricsError::Shape {
            what,
            expected: "one value per cause ID".into(),
            got: format!("{} IDs and {} values", ids.len(), values.len()),
        });
    }
    let list = d.causes();
    let index: HashMap<&str, usize> = list
        .iter()
        .enumerate()
        .map(|(k, c)| (c.as_str(), k))
        .collect();
    let mut given: Vec<Option<f64>> = vec![None; list.len()];
    for (id, &v) in ids.iter().zip(values) {
        let id = id.as_ref();
        let &k = index.get(id).ok_or_else(|| {
            value_error(format!("{what}'s cause {id:?}"), "is not on the cause list")
        })?;
        if given[k].is_some() {
            return Err(value_error(
                format!("{what}'s cause {id:?}"),
                "is given twice",
            ));
        }
        if !(v.is_finite() && v >= 0.0) {
            return Err(value_error(
                format!("{what}'s value for {id:?} ({v})"),
                "must be finite and >= 0",
            ));
        }
        given[k] = Some(v);
    }
    if let Some(k) = given.iter().position(Option::is_none) {
        return Err(value_error(
            format!("{what} for the cause {:?}", list[k]),
            format!("is missing: {what} gives every cause on the list"),
        ));
    }
    let given: Vec<f64> = given.into_iter().flatten().collect();
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    if fsum(given.iter().copied()) <= 0.0 {
        return Err(value_error(what, "sums to 0"));
    }
    if play.iter().all(|&k| given[k] == 0.0) {
        return Err(value_error(what, "is 0 on every cause with test deaths"));
    }
    Ok(given)
}

/// SHA-256 of a CSMF as given: the cause IDs in the cause list's order, joined by the unit
/// separator (0x1F), then each one's value as a 64-bit little-endian float.
fn mix_checksum(list: &[String], given: &[f64]) -> String {
    let mut h = Sha256::new();
    h.update(list.join("\u{1f}").as_bytes());
    for v in given {
        h.update(v.to_le_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The fraction of a CSMF (normalised over the whole list) on causes without test deaths.
fn share_out_of_play(d: &Deaths, full: &[f64]) -> f64 {
    let mut in_play = vec![false; full.len()];
    d.in_play().iter().for_each(|&k| in_play[k] = true);
    fsum((0..full.len()).filter(|&k| !in_play[k]).map(|k| full[k]))
}

impl Centre {
    /// π₀ for the deaths `d`: `ids` and `values` give every cause on the method's list once, in
    /// any order. `floor` is [`FLOOR`] for version 2.
    pub fn new<S: AsRef<str>>(
        d: &Deaths,
        ids: &[S],
        values: &[f64],
        label: &str,
        floor: f64,
    ) -> Result<Centre> {
        let given = given_over_list(d, ids, values, "π₀")?;
        let list = d.causes();
        let play = d.in_play();
        if !(floor > 0.0 && floor * (play.len() as f64) < 1.0) {
            return Err(value_error(
                format!("the floor {floor}"),
                format!("must be > 0 and below 1/J' (J' = {})", play.len()),
            ));
        }
        let total = fsum(given.iter().copied());
        let full: Vec<f64> = given.iter().map(|v| v / total).collect();
        let mut raised = Vec::new();
        let kept: Vec<f64> = play
            .iter()
            .map(|&k| {
                if full[k] < floor {
                    raised.push(list[k].clone());
                    floor
                } else {
                    full[k]
                }
            })
            .collect();
        let kept_total = fsum(kept.iter().copied());
        Ok(Centre {
            label: label.to_owned(),
            checksum: mix_checksum(list, &given),
            causes: play.iter().map(|&k| list[k].clone()).collect(),
            shares: kept.iter().map(|v| v / kept_total).collect(),
            dropped: share_out_of_play(d, &full),
            raised,
            floor,
        })
    }
}

/// A reference for R other than the best answer that uses no information about the deaths. It
/// is a fixed CSMF the method must beat, such as the uniform CSMF, an earlier survey's CSMF or a
/// training set's.
///
/// It is given and made ready as π₀ is ([`Centre`]), but without a floor. It is normalised over
/// the method's cause list, the fraction on causes without test deaths is dropped (and
/// recorded), and it is normalised over the causes with test deaths, as version 1's uniform
/// reference spans only those causes. R against it, 1 − E TVD(π̂, π) / E TVD(reference, π), says
/// whether the method beats that answer at realistic CSMFs. Version 2's R is measured against
/// q*, the best answer without that information. R against any other reference is not an
/// `ava-metrics/2` score.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reference {
    /// What the reference is (source, round, year, setting, cause map), as the caller gives it.
    pub label: String,
    /// SHA-256 of the reference as given, as [`Centre::checksum`].
    pub checksum: String,
    /// The causes with test deaths, by ID, in the cause list's order.
    pub causes: Vec<String>,
    /// The reference over the causes with test deaths, in the same order. It sums to 1.
    pub shares: Vec<f64>,
    /// The fraction it gave to causes without test deaths, which are dropped.
    pub dropped: f64,
}

impl Reference {
    /// The reference for the deaths `d`: `ids` and `values` give every cause on the method's list
    /// once, in any order.
    pub fn new<S: AsRef<str>>(
        d: &Deaths,
        ids: &[S],
        values: &[f64],
        label: &str,
    ) -> Result<Reference> {
        let given = given_over_list(d, ids, values, "the reference")?;
        let list = d.causes();
        let play = d.in_play();
        let total = fsum(given.iter().copied());
        let full: Vec<f64> = given.iter().map(|v| v / total).collect();
        let kept_total = fsum(play.iter().map(|&k| full[k]));
        Ok(Reference {
            label: label.to_owned(),
            checksum: mix_checksum(list, &given),
            causes: play.iter().map(|&k| list[k].clone()).collect(),
            shares: play.iter().map(|&k| full[k] / kept_total).collect(),
            dropped: share_out_of_play(d, &full),
        })
    }
}

/// The best constant answer for a design, and its expected TVD from the true CSMF.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BestConstant {
    /// The answer, over the causes with test deaths, in the centre's order.
    pub answer: Vec<f64>,
    /// Its expected TVD from the true CSMF.
    pub error: f64,
}

fn check_design(centre: &[f64], kappa: f64, m: Size) -> Result<()> {
    if centre.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: centre.len(),
        });
    }
    if !(kappa.is_finite() && kappa > 0.0) {
        return Err(value_error(
            format!("κ = {kappa}"),
            "must be finite and > 0",
        ));
    }
    if let Some(c) = centre
        .iter()
        .find(|c| !(c.is_finite() && **c > 0.0 && **c < 1.0))
    {
        return Err(value_error(
            format!("a value of the centre ({c})"),
            "must lie strictly between 0 and 1",
        ));
    }
    if (fsum(centre.iter().copied()) - 1.0).abs() > 1e-9 {
        return Err(value_error("the centre", "must sum to 1"));
    }
    if m == Size::Deaths(0) {
        return Err(value_error("a population", "has at least one death"));
    }
    Ok(())
}

/// The best constant answer for populations of size `m` whose CSMFs are drawn from
/// Dirichlet(κ × `centre`), and its expected TVD, both exact.
///
/// `centre` is over the causes with test deaths. Each fraction lies strictly between 0 and 1,
/// and they sum to 1.
pub fn best_constant_exact(centre: &[f64], kappa: f64, m: Size) -> Result<BestConstant> {
    check_design(centre, kappa, m)?;
    let answer = match m {
        Size::Deaths(m) => lattice_answer(centre, kappa, m)?,
        Size::Whole => quantile_answer(centre, kappa)?,
    };
    let error = expected_error(&answer, centre, kappa, m)?;
    Ok(BestConstant { answer, error })
}

/// The expected TVD of the constant answer `answer` from the true CSMF of populations of size
/// `m` whose CSMFs are drawn from Dirichlet(κ × `centre`), computed exactly. With `answer` =
/// `centre`, this is the error of reporting π₀ itself.
pub fn expected_error(answer: &[f64], centre: &[f64], kappa: f64, m: Size) -> Result<f64> {
    check_design(centre, kappa, m)?;
    if answer.len() != centre.len() {
        return Err(MetricsError::Shape {
            what: "the answer",
            expected: format!("{} values, one per cause with test deaths", centre.len()),
            got: format!("{} values", answer.len()),
        });
    }
    let mut terms = Vec::with_capacity(centre.len());
    for (&q, &c) in answer.iter().zip(centre) {
        let (a, b) = (kappa * c, kappa * (1.0 - c));
        terms.push(match m {
            Size::Deaths(m) => {
                let pmf = beta_binomial_pmf(m, a, b)?;
                let mf = m as f64;
                fsum(
                    pmf.iter()
                        .enumerate()
                        .map(|(n, p)| p * (q - n as f64 / mf).abs()),
                )
            }
            Size::Whole => beta_abs_deviation(q, a, b)?,
        });
    }
    Ok(0.5 * fsum(terms))
}

/// The best lattice answer c/m: the m smallest slopes 2F_j(k/m) − 1 over all causes.
fn lattice_answer(centre: &[f64], kappa: f64, m: u64) -> Result<Vec<f64>> {
    let mut steps: Vec<(f64, usize, u64)> = Vec::with_capacity(centre.len() * m as usize);
    for (j, &c) in centre.iter().enumerate() {
        let pmf = beta_binomial_pmf(m, kappa * c, kappa * (1.0 - c))?;
        let mut cdf = 0.0;
        for (k, p) in pmf.iter().take(m as usize).enumerate() {
            cdf += p;
            steps.push((2.0 * cdf - 1.0, j, k as u64));
        }
    }
    steps.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
    let mut counts = vec![0u64; centre.len()];
    for &(_, j, _) in steps.iter().take(m as usize) {
        counts[j] += 1;
    }
    let mf = m as f64;
    Ok(counts.iter().map(|&c| c as f64 / mf).collect())
}

/// The whole population's best answer: the same quantile τ of every cause's Beta marginal, with
/// τ set by bisection so that the fractions sum to 1, then scaled to sum to 1 exactly.
fn quantile_answer(centre: &[f64], kappa: f64) -> Result<Vec<f64>> {
    let total_at = |tau: f64| -> Result<f64> {
        let mut s = 0.0;
        for &c in centre {
            s += beta_quantile(tau, kappa * c, kappa * (1.0 - c))?;
        }
        Ok(s)
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if total_at(mid)? < 1.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let tau = 0.5 * (lo + hi);
    let q = centre
        .iter()
        .map(|&c| beta_quantile(tau, kappa * c, kappa * (1.0 - c)))
        .collect::<Result<Vec<f64>>>()?;
    let sum = fsum(q.iter().copied());
    Ok(q.iter().map(|x| x / sum).collect())
}

/// The p quantile of Beta(a, b), by bisection on the regularised incomplete beta function. Its
/// absolute error is below 2⁻²⁰⁰, so even the tiny quantiles of a fraction near the floor are
/// resolved.
fn beta_quantile(p: f64, a: f64, b: f64) -> Result<f64> {
    if p <= 0.0 {
        return Ok(0.0);
    }
    if p >= 1.0 {
        return Ok(1.0);
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if betainc(a, b, mid)? < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// E|q − X| for X ~ Beta(a, b): q(2F(q) − 1) + μ − 2μ I_q(a + 1, b).
fn beta_abs_deviation(q: f64, a: f64, b: f64) -> Result<f64> {
    let mu = a / (a + b);
    let below = if q <= 0.0 {
        0.0
    } else if q >= 1.0 {
        1.0
    } else {
        betainc(a, b, q)?
    };
    let partial = if q <= 0.0 {
        0.0
    } else if q >= 1.0 {
        1.0
    } else {
        betainc(a + 1.0, b, q)?
    };
    Ok(q * (2.0 * below - 1.0) + mu - 2.0 * mu * partial)
}

/// Checks that `centre` was made ready for these test deaths: the same causes with test deaths,
/// in the same order.
fn check_centre(d: &Deaths, centre: &Centre) -> Result<()> {
    let play = d.in_play();
    let same = play.len() == centre.causes.len()
        && play
            .iter()
            .zip(&centre.causes)
            .all(|(&j, id)| d.causes()[j] == *id);
    if !same {
        return Err(value_error(
            "π₀",
            "was made ready for other test deaths: its causes with test deaths are not these deaths'",
        ));
    }
    Ok(())
}

/// Checks that `reference` was made ready for these test deaths, as [`check_centre`].
fn check_reference(d: &Deaths, reference: Option<&Reference>) -> Result<()> {
    let Some(reference) = reference else {
        return Ok(());
    };
    let play = d.in_play();
    let same = play.len() == reference.causes.len()
        && play
            .iter()
            .zip(&reference.causes)
            .all(|(&j, id)| d.causes()[j] == *id);
    if !same {
        return Err(value_error(
            "the reference",
            "was made ready for other test deaths: its causes with test deaths are not these deaths'",
        ));
    }
    Ok(())
}

fn check_kappa(kappa: f64) -> Result<()> {
    if !(kappa.is_finite() && kappa > 0.0) {
        return Err(value_error(
            format!("κ = {kappa}"),
            "must be finite and > 0",
        ));
    }
    Ok(())
}

/// The realistic joint-gain curve JG_R at the design's scales. It is version 1's curve with each
/// population's CSMF drawn from Dirichlet(κπ₀), measured against the exact best answer that uses
/// no information about the deaths ([`best_constant_exact`]). R is its whole-population entry.
/// JG_R(1) is exact: it is SCA₁ against π₀.
///
/// - `centre`: π₀ made ready for these deaths ([`Centre::new`]).
/// - `seed`, `split` and `kappa`: they key the random streams ([`StreamKey::realistic`]).
///   Methods scored with the same three see the same populations, and version 1's streams are
///   untouched.
/// - `reference`: `None` for version 2's R. A given [`Reference`] replaces the best answer
///   without that information in every scale's denominator, which becomes E TVD(reference, π),
///   computed exactly. The populations come from the same streams, draw for draw, but the number
///   drawn may differ, because it follows the precision target on the gain. Such a curve is not
///   an `ava-metrics/2` score.
///
/// `rule`, `csmf_of`, `threads` and `keep_going` are as in [`joint_gain`](super::joint_gain).
#[allow(clippy::too_many_arguments)]
pub fn realistic_gain(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    centre: &Centre,
    kappa: f64,
    reference: Option<&Reference>,
    csmf_of: Option<&mut CsmfOf<'_>>,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<Curve> {
    realistic_gain_on(
        d,
        rule,
        seed,
        design,
        split,
        centre,
        kappa,
        reference,
        csmf_of,
        &Workers::new(threads, keep_going)?,
    )
}

/// [`realistic_gain`] on workers already made.
#[allow(clippy::too_many_arguments)]
pub(crate) fn realistic_gain_on(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    centre: &Centre,
    kappa: f64,
    reference: Option<&Reference>,
    csmf_of: Option<&mut CsmfOf<'_>>,
    workers: &Workers<'_, '_>,
) -> Result<Curve> {
    check_centre(d, centre)?;
    check_reference(d, reference)?;
    check_kappa(kappa)?;
    let key = StreamKey::realistic(seed, split, kappa);
    curve_on(
        d,
        rule,
        &key,
        &Mix::centred(
            &centre.shares,
            kappa,
            reference.map(|r| r.shares.as_slice()),
        ),
        design,
        csmf_of,
        workers,
    )
}

/// R at one value of the concentration κ: the realistic joint gain at the whole population.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spread {
    /// The concentration κ.
    pub kappa: f64,
    /// JG_R(∞) at that κ, with its standard error and expected errors.
    pub scale: Scale,
}

/// R at each value of κ in `kappas`, at the whole population only, each on its own random
/// streams. The sensitivity values, [`SENSITIVITY`], are the default. `reference` is as in
/// [`realistic_gain`].
#[allow(clippy::too_many_arguments)]
pub fn sensitivity(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    centre: &Centre,
    kappas: &[f64],
    reference: Option<&Reference>,
    csmf_of: Option<&mut CsmfOf<'_>>,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<Vec<Spread>> {
    sensitivity_on(
        d,
        rule,
        seed,
        design,
        split,
        centre,
        kappas,
        reference,
        csmf_of,
        &Workers::new(threads, keep_going)?,
    )
}

/// [`sensitivity`] on workers already made.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sensitivity_on(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    centre: &Centre,
    kappas: &[f64],
    reference: Option<&Reference>,
    mut csmf_of: Option<&mut CsmfOf<'_>>,
    workers: &Workers<'_, '_>,
) -> Result<Vec<Spread>> {
    let whole = Design {
        scales: vec![Size::Whole],
        ..design.clone()
    };
    let mut out = Vec::with_capacity(kappas.len());
    for &kappa in kappas {
        let curve = realistic_gain_on(
            d,
            rule,
            seed,
            &whole,
            split,
            centre,
            kappa,
            reference,
            csmf_of.as_deref_mut(),
            workers,
        )?;
        let scale = curve
            .scales
            .into_iter()
            .next()
            .ok_or_else(|| MetricsError::Design("the whole population gave no entry".into()))?;
        out.push(Spread { kappa, scale });
    }
    Ok(out)
}

/// The errors at the test deaths' own CSMF: TVDs from π_own, the true CSMF of the test split as
/// it is, over the J causes and the indeterminate fraction (which is 0). The report shows them in
/// points (× 100).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OwnMix {
    /// The method's error: its CSMF for the split as it is, by its declared rule (a joint method
    /// is run once on all the test deaths).
    pub method: f64,
    /// π₀'s error, with π₀ as the design uses it (over the causes with test deaths).
    pub centre: f64,
    /// The error of the whole population's best answer that uses no information about the
    /// deaths, q*_∞.
    pub best: f64,
    /// A given reference's error (over the causes with test deaths), when R is measured against
    /// one ([`realistic_gain`]). [`r_observed`] then uses it in place of `best`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<f64>,
}

/// The errors at the test deaths' own CSMF for one split at the concentration `kappa` (which
/// fixes q*_∞), and of `reference` when one is given.
///
/// They describe a real population only where the test split is one, such as a site or region
/// left out. The CSMF of a stratified random split is that of the whole data.
pub fn own_mix(
    d: &Deaths,
    rule: Rule,
    centre: &Centre,
    kappa: f64,
    reference: Option<&Reference>,
    csmf_of: Option<&mut CsmfOf<'_>>,
) -> Result<OwnMix> {
    check_centre(d, centre)?;
    check_reference(d, reference)?;
    let (n, j) = (d.n(), d.j());
    let w = j + 1;
    let mut own = vec![0.0; w];
    for &t in d.truth() {
        own[t] += 1.0;
    }
    own.iter_mut().for_each(|x| *x /= n as f64);
    let estimate = match (rule, csmf_of) {
        (Rule::Joint, Some(method)) => {
            let all: Vec<usize> = (0..n).collect();
            as_csmf(method(&all)?, j)?
        }
        (Rule::Joint, None) => {
            return Err(MetricsError::Rule(
                "the joint rule needs csmf_of, which runs the method on a set of deaths".into(),
            ));
        }
        _ => {
            let out = outputs(d, rule)?;
            (0..w)
                .map(|c| fsum((0..n).map(|i| out[i * w + c])) / n as f64)
                .collect()
        }
    };
    let play = d.in_play();
    let embed = |shares: &[f64]| {
        let mut v = vec![0.0; w];
        for (&k, &x) in play.iter().zip(shares) {
            v[k] = x;
        }
        v
    };
    let best = best_constant_exact(&centre.shares, kappa, Size::Whole)?;
    Ok(OwnMix {
        method: tvd(&estimate, &own),
        centre: tvd(&embed(&centre.shares), &own),
        best: tvd(&embed(&best.answer), &own),
        reference: reference.map(|r| tvd(&embed(&r.shares), &own)),
    })
}

/// R at real CSMFs, over test splits that are real populations, each with its own π₀:
/// 1 − Σ_u TVD(π̂_u, π_u) / Σ_u TVD(q*_∞,u, π_u). Where the units carry a given reference's
/// errors, they replace those of q*, and every unit must then carry one.
pub fn r_observed(units: &[OwnMix]) -> Result<f64> {
    if units.is_empty() {
        return Err(value_error("R on real CSMFs", "needs at least one unit"));
    }
    let given = units.iter().filter(|u| u.reference.is_some()).count();
    if given != 0 && given != units.len() {
        return Err(value_error(
            "R on real CSMFs",
            "needs the same reference in every unit: some units carry a given reference's error \
             and some do not",
        ));
    }
    let against = fsum(units.iter().map(|u| u.reference.unwrap_or(u.best)));
    if against <= 0.0 {
        return Err(value_error(
            "R on real CSMFs",
            if given == 0 {
                "is undefined: the best answer that uses no information about the deaths is exact in every \
                 unit"
            } else {
                "is undefined: the reference is exact in every unit"
            },
        ));
    }
    Ok(1.0 - fsum(units.iter().map(|u| u.method)) / against)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::deaths::Calls;
    use crate::metrics::reference::reference_error;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-300)
    }

    /// Version 1's design is the special case c uniform, κ = J': the exact errors are its
    /// reference errors.
    #[test]
    fn uniform_centre_gives_version_1_references() {
        for jp in 2..=8usize {
            let u = vec![1.0 / jp as f64; jp];
            for m in [
                Size::Deaths(1),
                Size::Deaths(2),
                Size::Deaths(10),
                Size::Deaths(100),
                Size::Whole,
            ] {
                let best = best_constant_exact(&u, jp as f64, m).unwrap();
                let v1 = reference_error(jp, m).unwrap();
                assert!(
                    close(best.error, v1, 1e-12),
                    "J' = {jp}, {m:?}: {} against {v1}",
                    best.error
                );
            }
            let whole = best_constant_exact(&u, jp as f64, Size::Whole).unwrap();
            assert!(
                whole
                    .answer
                    .iter()
                    .all(|q| close(*q, 1.0 / jp as f64, 1e-12))
            );
        }
    }

    /// At one death the best answer names the centre's commonest cause, with error 1 − max.
    #[test]
    fn one_death_names_the_commonest_cause() {
        let best = best_constant_exact(&[0.3, 0.5, 0.2], 100.0, Size::Deaths(1)).unwrap();
        assert_eq!(best.answer, vec![0.0, 1.0, 0.0]);
        assert!(close(best.error, 0.5, 1e-15));
        // A tie goes to the cause listed first.
        let tie = best_constant_exact(&[0.4, 0.4, 0.2], 10.0, Size::Deaths(1)).unwrap();
        assert_eq!(tie.answer, vec![1.0, 0.0, 0.0]);
    }

    /// The greedy lattice point is no worse than any other lattice point.
    #[test]
    fn lattice_answer_beats_every_lattice_point() {
        let centre = [0.5, 0.3, 0.2];
        for m in [3u64, 7, 10] {
            let best = best_constant_exact(&centre, 10.0, Size::Deaths(m)).unwrap();
            for a in 0..=m {
                for b in 0..=(m - a) {
                    let c = m - a - b;
                    let q = [
                        a as f64 / m as f64,
                        b as f64 / m as f64,
                        c as f64 / m as f64,
                    ];
                    let e = expected_error(&q, &centre, 10.0, Size::Deaths(m)).unwrap();
                    assert!(
                        best.error <= e + 1e-15,
                        "m = {m}, {q:?}: {e} < {}",
                        best.error
                    );
                }
            }
        }
    }

    /// The whole population's answer is a minimum: no feasible move between two causes helps.
    #[test]
    fn quantile_answer_is_a_minimum() {
        let centre = [0.5, 0.3, 0.2];
        let best = best_constant_exact(&centre, 10.0, Size::Whole).unwrap();
        for (i, j) in [(0, 1), (1, 2), (0, 2)] {
            for d in [1e-3, -1e-3] {
                let mut q = best.answer.clone();
                q[i] += d;
                q[j] -= d;
                let e = expected_error(&q, &centre, 10.0, Size::Whole).unwrap();
                assert!(e >= best.error - 1e-14);
            }
        }
    }

    /// Values computed independently with scipy, to the digits given.
    #[test]
    fn against_the_checks() {
        let c = [0.7, 0.3];
        let cases = [
            (
                Size::Deaths(1),
                [1.0, 0.0],
                0.30000000000000004,
                0.42000000000000015,
            ),
            (
                Size::Deaths(2),
                [1.0, 0.0],
                0.30000000000000004,
                0.30545454545454553,
            ),
            (
                Size::Deaths(10),
                [0.7, 0.3],
                0.15603715170278643,
                0.15603715170278643,
            ),
            (
                Size::Deaths(100),
                [0.71, 0.29],
                0.11701506256970215,
                0.11750413888573086,
            ),
            (
                Size::Deaths(1000),
                [0.714, 0.286],
                0.11211029836876493,
                0.11262632663243179,
            ),
        ];
        for (m, answer, error, centre_error) in cases {
            let best = best_constant_exact(&c, 10.0, m).unwrap();
            for (x, y) in best.answer.iter().zip(answer) {
                assert!(close(*x, y, 1e-12), "{m:?}: {:?}", best.answer);
            }
            assert!(close(best.error, error, 1e-10), "{m:?}: {}", best.error);
            let e0 = expected_error(&c, &c, 10.0, m).unwrap();
            assert!(close(e0, centre_error, 1e-10), "{m:?}: {e0}");
        }
        let whole = best_constant_exact(&c, 10.0, Size::Whole).unwrap();
        assert!(close(whole.answer[0], 0.7137633319772172, 1e-9));
        assert!(close(whole.error, 0.1115542119780633, 1e-10));
        let e0 = expected_error(&c, &c, 10.0, Size::Whole).unwrap();
        assert!(close(e0, 0.11206773144000001, 1e-10));

        let p3 = [0.5, 0.3, 0.2];
        let b50 = best_constant_exact(&p3, 10.0, Size::Deaths(50)).unwrap();
        assert_eq!(b50.answer, vec![0.52, 0.3, 0.18]);
        assert!(close(b50.error, 0.18123532998735833, 1e-10));
        let bw = best_constant_exact(&p3, 10.0, Size::Whole).unwrap();
        assert!(close(bw.error, 0.16549755282570214, 1e-10));
        for (x, y) in
            bw.answer
                .iter()
                .zip([0.5127372642256962, 0.2978119578412674, 0.1894507779330363])
        {
            assert!(close(*x, y, 1e-9));
        }
    }

    /// A cause near the floor: its Beta shape is 0.01 at κ = 100, and its quantile is tiny.
    #[test]
    fn tiny_shares() {
        let c = [0.6, 0.3, 0.0999, 1e-4];
        let whole = best_constant_exact(&c, 100.0, Size::Whole).unwrap();
        assert!(
            close(whole.error, 0.0495914448318958, 1e-9),
            "{}",
            whole.error
        );
        assert!(whole.answer[3] < 1e-20);
        let b = best_constant_exact(&c, 100.0, Size::Deaths(1000)).unwrap();
        assert_eq!(b.answer, vec![0.602, 0.3, 0.098, 0.0]);
        assert!(close(b.error, 0.05200744616948461, 1e-10));
    }

    #[test]
    fn bad_designs() {
        assert!(best_constant_exact(&[1.0], 10.0, Size::Whole).is_err());
        assert!(best_constant_exact(&[0.5, 0.5], 0.0, Size::Whole).is_err());
        assert!(best_constant_exact(&[0.5, 0.5], f64::NAN, Size::Whole).is_err());
        assert!(best_constant_exact(&[0.6, 0.6], 10.0, Size::Whole).is_err());
        assert!(best_constant_exact(&[1.0, 0.0], 10.0, Size::Whole).is_err());
        assert!(best_constant_exact(&[0.5, 0.5], 10.0, Size::Deaths(0)).is_err());
        assert!(expected_error(&[1.0], &[0.5, 0.5], 10.0, Size::Whole).is_err());
    }

    fn deaths(truth: Vec<usize>) -> Deaths {
        let calls: Vec<Calls> = truth.iter().map(|&t| [Some(t), None, None]).collect();
        let causes = ["a", "b", "c", "d"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        Deaths::new(causes, truth, calls, None).unwrap()
    }

    /// π₀ is normalised over the list, raised to the floor in play, kept in play and normalised
    /// (in that order); what was dropped and raised is reported.
    #[test]
    fn centre_from_pi0() {
        // Causes a, b and d have deaths; c has none.
        let d = deaths(vec![0, 1, 1, 3]);
        let c = Centre::new(
            &d,
            &["d", "c", "b", "a"],
            &[0.00002, 0.2, 0.3, 0.5],
            "test",
            FLOOR,
        )
        .unwrap();
        assert_eq!(c.causes, vec!["a", "b", "d"]);
        // Normalised over the list (sum 1.00002), d is below the floor and raised to it.
        let (a, b) = (0.5 / 1.00002, 0.3 / 1.00002);
        let total = a + b + FLOOR;
        let want = [a / total, b / total, FLOOR / total];
        for (x, y) in c.shares.iter().zip(want) {
            assert!(close(*x, y, 1e-15));
        }
        assert!(close(c.dropped, 0.2 / 1.00002, 1e-15));
        assert_eq!(c.raised, vec!["d"]);
        // Unnormalised input gives the same shares; the checksum is of the values as given.
        let c2 = Centre::new(
            &d,
            &["a", "b", "c", "d"],
            &[5.0, 3.0, 2.0, 0.0002],
            "test",
            FLOOR,
        )
        .unwrap();
        for (x, y) in c.shares.iter().zip(&c2.shares) {
            assert!(close(*x, *y, 1e-15));
        }
        assert_ne!(c.checksum, c2.checksum);
        // The order of the IDs does not matter.
        let c3 = Centre::new(
            &d,
            &["a", "b", "c", "d"],
            &[0.5, 0.3, 0.2, 0.00002],
            "test",
            FLOOR,
        )
        .unwrap();
        assert_eq!(c.checksum, c3.checksum);
        assert_eq!(c.shares, c3.shares);
    }

    #[test]
    fn bad_pi0() {
        let d = deaths(vec![0, 1, 1, 3]);
        let ids = ["a", "b", "c", "d"];
        assert!(Centre::new(&d, &ids, &[0.5, 0.3, 0.2], "", FLOOR).is_err());
        assert!(Centre::new(&d, &["a", "b", "c", "x"], &[0.4, 0.3, 0.2, 0.1], "", FLOOR).is_err());
        assert!(Centre::new(&d, &["a", "b", "c", "c"], &[0.4, 0.3, 0.2, 0.1], "", FLOOR).is_err());
        assert!(Centre::new(&d, &ids, &[0.4, -0.3, 0.2, 0.1], "", FLOOR).is_err());
        assert!(Centre::new(&d, &ids, &[0.4, f64::NAN, 0.2, 0.1], "", FLOOR).is_err());
        assert!(Centre::new(&d, &ids, &[0.0, 0.0, 1.0, 0.0], "", FLOOR).is_err());
        assert!(Centre::new(&d, &ids, &[0.0; 4], "", FLOOR).is_err());
        assert!(Centre::new(&d, &ids, &[0.4, 0.3, 0.2, 0.1], "", 0.0).is_err());
        assert!(Centre::new(&d, &ids, &[0.4, 0.3, 0.2, 0.1], "", 0.5).is_err());
    }

    /// The hand case's method: counted calls with Mbar = ((0.8, 0.2),
    /// (0.4, 0.6)), from `na` deaths of cause a and `nb` of cause b (multiples of 5).
    fn hand(na: usize, nb: usize) -> Deaths {
        let mut truth = Vec::new();
        let mut calls: Vec<Calls> = Vec::new();
        for i in 0..na {
            truth.push(0);
            calls.push([Some(usize::from(i % 5 == 4)), None, None]);
        }
        for i in 0..nb {
            truth.push(1);
            calls.push([Some(usize::from(i % 5 >= 2)), None, None]);
        }
        Deaths::new(vec!["a".into(), "b".into()], truth, calls, None).unwrap()
    }

    fn precise() -> Design {
        Design {
            se_target: 0.004,
            batch: 1000,
            max_draws: 200_000,
            ..Design::default()
        }
    }

    /// The realistic curve of the hand case: exact at one death, exact references, and simulated
    /// gains within Monte Carlo error of the exact values (v2 check 3).
    #[test]
    fn hand_case_curve() {
        let d = hand(10, 10);
        let c = Centre::new(&d, &["a", "b"], &[0.7, 0.3], "hand", FLOOR).unwrap();
        let curve = realistic_gain(
            &d,
            Rule::Counted,
            1,
            &precise(),
            0,
            &c,
            10.0,
            None,
            None,
            0,
            None,
        )
        .unwrap();
        let one = &curve.scales[0];
        assert!(one.exact && one.m == Size::Deaths(1));
        assert!(close(one.gain, 0.04 / 0.3, 1e-12));
        assert!(close(
            one.gain,
            crate::metrics::sca(&d, 1, Some(&c.shares)).unwrap(),
            1e-12
        ));
        // (scale, q*'s exact error, the method's exact error)
        let exact = [
            (
                Size::Deaths(10),
                0.156_037_151_702_786_43,
                0.139_605_473_725_612_63,
            ),
            (
                Size::Deaths(100),
                0.117_015_062_569_702_15,
                0.080_653_954_003_406_28,
            ),
            (
                Size::Deaths(1000),
                0.112_110_298_368_764_93,
                0.071_548_268_119_138_54,
            ),
            (
                Size::Whole,
                0.111_554_211_978_063_3,
                0.070_463_852_055_072_88,
            ),
        ];
        for (m, reference, error) in exact {
            let s = curve.at(m).unwrap();
            assert!(
                close(s.reference, reference, 1e-12),
                "{m:?}: {}",
                s.reference
            );
            let gain = 1.0 - error / reference;
            assert!(
                (s.gain - gain).abs() < 4.0 * s.se,
                "{m:?}: {} ± {} against {gain}",
                s.gain,
                s.se
            );
        }
    }

    /// A perfect method scores 1 at every scale and spread, and its own-mix error is 0.
    #[test]
    fn perfect_method() {
        let d = deaths(vec![0, 0, 1, 1, 1, 2, 3, 3]);
        let c = Centre::new(&d, &["a", "b", "c", "d"], &[0.4, 0.3, 0.2, 0.1], "", FLOOR).unwrap();
        let curve = realistic_gain(
            &d,
            Rule::Counted,
            3,
            &precise(),
            0,
            &c,
            KAPPA,
            None,
            None,
            0,
            None,
        )
        .unwrap();
        for s in &curve.scales {
            assert!((s.gain - 1.0).abs() < 1e-12, "{:?}", s.m);
        }
        let spreads = sensitivity(
            &d,
            Rule::Counted,
            3,
            &precise(),
            0,
            &c,
            &SENSITIVITY,
            None,
            None,
            0,
            None,
        )
        .unwrap();
        assert_eq!(spreads.len(), 2);
        for s in &spreads {
            assert_eq!(s.scale.m, Size::Whole);
            assert!((s.scale.gain - 1.0).abs() < 1e-12);
        }
        let own = own_mix(&d, Rule::Counted, &c, KAPPA, None, None).unwrap();
        assert!(own.method.abs() < 1e-15);
        // A joint method that returns the true CSMF of the deaths it is given.
        let truth = d.truth().to_vec();
        let mut method = |picks: &[usize]| -> Result<Vec<f64>> {
            let mut v = vec![0.0; 4];
            for &i in picks {
                v[truth[i]] += 1.0 / picks.len() as f64;
            }
            Ok(v)
        };
        let joint = realistic_gain(
            &d,
            Rule::Joint,
            3,
            &Design {
                scales: vec![Size::Deaths(10), Size::Whole],
                ..precise()
            },
            0,
            &c,
            KAPPA,
            None,
            Some(&mut method),
            0,
            None,
        )
        .unwrap();
        for s in &joint.scales {
            assert!((s.gain - 1.0).abs() < 1e-12, "{:?}", s.m);
        }
        let own = own_mix(&d, Rule::Joint, &c, KAPPA, None, Some(&mut method)).unwrap();
        assert!(own.method.abs() < 1e-15);
        assert!(own_mix(&d, Rule::Joint, &c, KAPPA, None, None).is_err());
    }

    /// With a uniform centre and κ = J', the realistic curve is version 1's within Monte Carlo
    /// error, against the same references, on different streams.
    #[test]
    fn uniform_centre_is_version_1() {
        let truth = vec![0, 0, 0, 0, 1, 1, 1, 2, 2, 2];
        let calls: Vec<Calls> = [0, 1, 0, 0, 1, 2, 1, 2, 0, 2]
            .iter()
            .map(|&k| [Some(k), None, None])
            .collect();
        let d = Deaths::new(vec!["a".into(), "b".into(), "c".into()], truth, calls, None).unwrap();
        let c = Centre::new(&d, &["a", "b", "c"], &[1.0, 1.0, 1.0], "", FLOOR).unwrap();
        let design = precise();
        let v2 = realistic_gain(
            &d,
            Rule::Counted,
            5,
            &design,
            0,
            &c,
            3.0,
            None,
            None,
            0,
            None,
        )
        .unwrap();
        let v1 =
            crate::metrics::joint_gain(&d, Rule::Counted, 5, &design, 0, None, 0, None).unwrap();
        for (a, b) in v2.scales.iter().zip(&v1.scales) {
            assert_eq!(a.m, b.m);
            assert!(close(a.reference, b.reference, 1e-12), "{:?}", a.m);
            let se = (a.se * a.se + b.se * b.se).sqrt();
            assert!(
                (a.gain - b.gain).abs() <= 4.0 * se + 1e-12,
                "{:?}: {} against {}",
                a.m,
                a.gain,
                b.gain
            );
            if !a.exact {
                assert_ne!(a.errors, b.errors, "{:?}: version 1's streams", a.m);
            }
        }
    }

    /// The curve does not depend on the thread count, and each κ has its own streams.
    #[test]
    fn threads_and_streams() {
        let d = hand(10, 10);
        let c = Centre::new(&d, &["a", "b"], &[0.7, 0.3], "", FLOOR).unwrap();
        let design = Design {
            se_target: 0.02,
            ..precise()
        };
        let run = |threads, kappa| {
            realistic_gain(
                &d,
                Rule::Counted,
                9,
                &design,
                4,
                &c,
                kappa,
                None,
                None,
                threads,
                None,
            )
            .unwrap()
        };
        let one = run(1, 10.0);
        assert_eq!(one, run(3, 10.0));
        assert_eq!(one, run(0, 10.0));
        let other = run(1, 10.000_000_000_000_002);
        assert_ne!(
            one.at(Size::Whole).unwrap().errors,
            other.at(Size::Whole).unwrap().errors
        );
    }

    /// Answers that use no information about the deaths score about 0 (q*) or below (π₀) on R.
    #[test]
    fn uninformed_answers() {
        let d = hand(10, 10);
        let c = Centre::new(&d, &["a", "b"], &[0.7, 0.3], "", FLOOR).unwrap();
        let q = best_constant_exact(&c.shares, 10.0, Size::Whole).unwrap();
        let whole = Design {
            scales: vec![Size::Whole],
            ..precise()
        };
        let constant = |answer: &[f64]| {
            let probs: Vec<f64> = (0..d.n()).flat_map(|_| answer.to_vec()).collect();
            Deaths::new(
                d.causes().to_vec(),
                d.truth().to_vec(),
                d.calls().to_vec(),
                Some(probs),
            )
            .unwrap()
        };
        let gain = |dd: &Deaths| {
            realistic_gain(
                dd,
                Rule::Summed,
                2,
                &whole,
                0,
                &c,
                10.0,
                None,
                None,
                0,
                None,
            )
            .unwrap()
            .scales
            .remove(0)
        };
        let s = gain(&constant(&q.answer));
        assert!(s.gain.abs() < 4.0 * s.se, "{} ± {}", s.gain, s.se);
        let s = gain(&constant(&c.shares));
        assert!(s.gain < 4.0 * s.se, "{} ± {}", s.gain, s.se);
    }

    /// The own-mix errors by hand, the home composition, and R on real mixes.
    #[test]
    fn own_mix_by_hand() {
        let d = hand(10, 10);
        let c = Centre::new(&d, &["a", "b"], &[0.7, 0.3], "", FLOOR).unwrap();
        // π_own = (0.5, 0.5); the counted CSMF is (0.6, 0.4).
        let own = own_mix(&d, Rule::Counted, &c, 10.0, None, None).unwrap();
        assert!(close(own.method, 0.1, 1e-14));
        assert!(close(own.centre, 0.2, 1e-14));
        assert!(close(own.best, 0.713_763_331_977_217_2 - 0.5, 1e-9));
        // At its home composition (2/3, 1/3) the method's counted error is 0.
        let home = hand(20, 10);
        let ch = Centre::new(&home, &["a", "b"], &[0.7, 0.3], "", FLOOR).unwrap();
        assert!(
            own_mix(&home, Rule::Counted, &ch, 10.0, None, None)
                .unwrap()
                .method
                < 1e-15
        );
        let r = r_observed(&[own.clone(), own.clone()]).unwrap();
        assert!(close(r, 1.0 - 0.1 / own.best, 1e-14));
        assert!(r_observed(&[]).is_err());
        // π₀ made ready for other deaths is refused.
        let other = deaths(vec![0, 1, 2]);
        let co = Centre::new(
            &other,
            &["a", "b", "c", "d"],
            &[0.4, 0.3, 0.2, 0.1],
            "",
            FLOOR,
        )
        .unwrap();
        assert!(own_mix(&d, Rule::Counted, &co, 10.0, None, None).is_err());
        assert!(
            realistic_gain(
                &d,
                Rule::Counted,
                1,
                &precise(),
                0,
                &co,
                10.0,
                None,
                None,
                0,
                None
            )
            .is_err()
        );
        assert!(
            realistic_gain(
                &d,
                Rule::Counted,
                1,
                &precise(),
                0,
                &c,
                0.0,
                None,
                None,
                0,
                None
            )
            .is_err()
        );
    }

    /// A reference is made ready as π₀ is, without a floor: normalised over the list, the share
    /// out of play dropped and reported, the causes in play normalised over.
    #[test]
    fn reference_from_mix() {
        let d = deaths(vec![0, 0, 1, 2]);
        let r =
            Reference::new(&d, &["d", "c", "b", "a"], &[2.0, 0.0, 3.0, 5.0], "made up").unwrap();
        assert_eq!(r.label, "made up");
        assert_eq!(r.causes, ["a", "b", "c"]);
        assert!(close(r.shares[0], 0.625, 1e-15));
        assert!(close(r.shares[1], 0.375, 1e-15));
        assert_eq!(r.shares[2], 0.0, "no floor");
        assert!(close(r.dropped, 0.2, 1e-15));
        // The same mix gives π₀'s checksum.
        let c = Centre::new(&d, &["d", "c", "b", "a"], &[2.0, 0.0, 3.0, 5.0], "", FLOOR).unwrap();
        assert_eq!(r.checksum, c.checksum);
        assert!(Reference::new(&d, &["a", "b", "c", "d"], &[0.0, 0.0, 0.0, 1.0], "").is_err());
        assert!(Reference::new(&d, &["a", "b", "c"], &[1.0, 1.0, 1.0], "").is_err());
        let e = Reference::new(&d, &["a", "b", "c", "e"], &[1.0; 4], "").unwrap_err();
        assert!(e.to_string().contains("the reference's cause"), "{e}");
    }

    /// R against a given reference: the same populations and method errors as version 2's R,
    /// with each scale's denominator the reference's exact expected error (1 − Σ c q at one
    /// death). Against q*'s own whole-population answer, R is version 2's.
    #[test]
    fn against_a_reference() {
        let d = hand(10, 10);
        let c = Centre::new(&d, &["a", "b"], &[0.7, 0.3], "", FLOOR).unwrap();
        let design = Design {
            se_target: 1e-9,
            max_draws: 4000,
            ..precise()
        };
        let curve = |r: Option<&Reference>| {
            realistic_gain(&d, Rule::Counted, 4, &design, 0, &c, 10.0, r, None, 0, None).unwrap()
        };
        let standard = curve(None);
        let uniform = Reference::new(&d, &["a", "b"], &[1.0, 1.0], "uniform").unwrap();
        let against = curve(Some(&uniform));
        let one = &against.scales[0];
        assert!(one.exact);
        assert!(close(one.reference, 0.5, 1e-15));
        assert!(close(one.error, 0.26, 1e-14));
        assert!(close(one.gain, 1.0 - 0.26 / 0.5, 1e-14));
        for (a, s) in against.scales.iter().zip(&standard.scales) {
            assert_eq!(a.m, s.m);
            assert_eq!(a.errors, s.errors, "{:?}: the same populations", a.m);
            assert_eq!(a.error, s.error, "{:?}", a.m);
            if a.m != Size::Deaths(1) {
                let exact = expected_error(&uniform.shares, &c.shares, 10.0, a.m).unwrap();
                assert!(close(a.reference, exact, 1e-15), "{:?}", a.m);
                assert!(close(a.gain, 1.0 - a.error / exact, 1e-14), "{:?}", a.m);
            }
        }
        let q = best_constant_exact(&c.shares, 10.0, Size::Whole).unwrap();
        let star = Reference::new(&d, &["a", "b"], &q.answer, "q*").unwrap();
        let w = curve(Some(&star));
        let (a, s) = (
            w.at(Size::Whole).unwrap(),
            standard.at(Size::Whole).unwrap(),
        );
        assert!(close(a.reference, s.reference, 1e-13));
        assert!(close(a.gain, s.gain, 1e-12));
        let spreads = sensitivity(
            &d,
            Rule::Counted,
            4,
            &design,
            0,
            &c,
            &[10.0],
            Some(&uniform),
            None,
            0,
            None,
        )
        .unwrap();
        assert_eq!(spreads[0].scale, *against.at(Size::Whole).unwrap());
        // A reference made ready for other deaths is refused.
        let other = deaths(vec![0, 1, 2]);
        let ro = Reference::new(&other, &["a", "b", "c", "d"], &[1.0; 4], "").unwrap();
        let e = realistic_gain(
            &d,
            Rule::Counted,
            4,
            &design,
            0,
            &c,
            10.0,
            Some(&ro),
            None,
            0,
            None,
        )
        .unwrap_err();
        assert!(e.to_string().contains("the reference"), "{e}");
        assert!(own_mix(&d, Rule::Counted, &c, 10.0, Some(&ro), None).is_err());
    }

    /// The own-mix error of a given reference, and R on real mixes against it.
    #[test]
    fn own_mix_against_a_reference() {
        let d = hand(10, 10);
        let c = Centre::new(&d, &["a", "b"], &[0.7, 0.3], "", FLOOR).unwrap();
        let r = Reference::new(&d, &["a", "b"], &[0.8, 0.2], "").unwrap();
        // π_own = (0.5, 0.5): the method's error is 0.1, the reference's 0.3.
        let own = own_mix(&d, Rule::Counted, &c, 10.0, Some(&r), None).unwrap();
        assert!(close(own.reference.unwrap(), 0.3, 1e-14));
        let plain = own_mix(&d, Rule::Counted, &c, 10.0, None, None).unwrap();
        assert_eq!(plain.reference, None);
        assert_eq!(
            (own.method, own.centre, own.best),
            (plain.method, plain.centre, plain.best)
        );
        let rr = r_observed(&[own.clone(), own.clone()]).unwrap();
        assert!(close(rr, 1.0 - 0.1 / 0.3, 1e-14));
        assert!(r_observed(&[own.clone(), plain.clone()]).is_err());
        // Serialised, a unit without a reference has no such field.
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("reference"), "{text}");
        assert!(
            serde_json::to_string(&own)
                .unwrap()
                .contains("\"reference\"")
        );
        // A reference exact in every unit leaves R undefined.
        let exact = Reference::new(&d, &["a", "b"], &[1.0, 1.0], "").unwrap();
        let unit = own_mix(&d, Rule::Counted, &c, 10.0, Some(&exact), None).unwrap();
        let e = r_observed(&[unit]).unwrap_err();
        assert!(e.to_string().contains("the reference is exact"), "{e}");
    }
}
