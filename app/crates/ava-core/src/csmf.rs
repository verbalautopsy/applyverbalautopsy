//! Cause-specific mortality fractions.
//!
//! Concept note: `docs/concepts/core/csmf.md`. Every sum over deaths is exactly rounded
//! ([`ExactSum`]), so a CSMF is bit-for-bit independent of record order and thread count.

use serde::{Deserialize, Serialize};

use crate::SUM_TOLERANCE;
use crate::error::{Error, Result};
use crate::numeric::{ExactSum, exact_sum, median_sorted, quantile_type7};
use crate::top::Assignment;

/// A CSMF: one fraction per cause and the indeterminate share, summing to 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "CsmfRaw")]
pub struct Csmf {
    fractions: Vec<f64>,
    indeterminate: f64,
}

#[derive(Deserialize)]
struct CsmfRaw {
    fractions: Vec<f64>,
    indeterminate: f64,
}

impl TryFrom<CsmfRaw> for Csmf {
    type Error = Error;
    fn try_from(raw: CsmfRaw) -> Result<Self> {
        Self::new(raw.fractions, raw.indeterminate)
    }
}

impl Csmf {
    /// A CSMF from given fractions, checked: each in [0, 1], total 1 within
    /// [`SUM_TOLERANCE`].
    pub fn new(fractions: Vec<f64>, indeterminate: f64) -> Result<Self> {
        check_distribution("CSMF", &fractions, indeterminate)?;
        Ok(Self {
            fractions,
            indeterminate,
        })
    }

    /// The mean of the deaths' reported distributions (InterVA, single-cause methods):
    /// \(\pi_k = \frac1N \sum_i q_{ik}\) and \(\pi_\varnothing = \frac1N \sum_i u_i\).
    pub fn from_assignments<'a, I>(n_causes: usize, assignments: I) -> Result<Self>
    where
        I: IntoIterator<Item = &'a Assignment>,
    {
        let mut sums = vec![ExactSum::new(); n_causes];
        let mut indeterminate = ExactSum::new();
        let mut deaths: usize = 0;
        for a in assignments {
            for c in a.causes() {
                let sum = sums.get_mut(c.cause).ok_or_else(|| Error::CauseIndex {
                    context: "CSMF from assignments".into(),
                    index: c.cause,
                    len: n_causes,
                })?;
                sum.add(c.likelihood);
            }
            indeterminate.add(a.indeterminate_share());
            deaths += 1;
        }
        finish("CSMF from assignments", &sums, &indeterminate, deaths)
    }

    /// The mean of the deaths' full probability vectors (NBC; InSilicoVA's individual
    /// probabilities): \(\pi_k = \frac1N \sum_i P_{ik}\), no indeterminate share.
    pub fn from_probabilities<R: AsRef<[f64]>>(n_causes: usize, rows: &[R]) -> Result<Self> {
        let mut sums = vec![ExactSum::new(); n_causes];
        for (i, row) in rows.iter().enumerate() {
            let row = row.as_ref();
            let context = format!("CSMF from probabilities, row {}", i + 1);
            if row.len() != n_causes {
                return Err(Error::Length {
                    context,
                    expected: n_causes,
                    found: row.len(),
                });
            }
            check_distribution(&context, row, 0.0)?;
            for (sum, &p) in sums.iter_mut().zip(row) {
                sum.add(p);
            }
        }
        finish(
            "CSMF from probabilities",
            &sums,
            &ExactSum::new(),
            rows.len(),
        )
    }

    /// The CSMF of known causes (a test set's true CSMF): \(\pi_k = n_k / N\).
    pub fn from_labels(n_causes: usize, labels: &[usize]) -> Result<Self> {
        if labels.is_empty() {
            return Err(Error::Empty {
                context: "CSMF from labels".into(),
            });
        }
        let mut counts = vec![0usize; n_causes];
        for &k in labels {
            *counts.get_mut(k).ok_or_else(|| Error::CauseIndex {
                context: "CSMF from labels".into(),
                index: k,
                len: n_causes,
            })? += 1;
        }
        // Counts and N are exact in f64 below 2^53; each fraction is rounded once.
        let n = labels.len() as f64;
        let fractions = counts.into_iter().map(|c| c as f64 / n).collect();
        Self::new(fractions, 0.0)
    }

    /// One fraction per cause, in cause-list order.
    pub fn fractions(&self) -> &[f64] {
        &self.fractions
    }

    /// The share of deaths not attributed to any cause.
    pub fn indeterminate(&self) -> f64 {
        self.indeterminate
    }

    /// Removes the indeterminate share by proportional redistribution:
    /// \(\pi'_k = \pi_k / \sum_j \pi_j\). Fails if every death is indeterminate.
    pub fn without_indeterminate(&self) -> Result<Csmf> {
        if self.indeterminate == 0.0 {
            return Ok(self.clone());
        }
        let total = exact_sum(self.fractions.iter().copied());
        if total == 0.0 {
            return Err(Error::AllIndeterminate);
        }
        let fractions = self.fractions.iter().map(|&p| p / total).collect();
        Self::new(fractions, 0.0)
    }
}

/// A posterior summary of the CSMF from MCMC draws (InSilicoVA): per cause, the posterior
/// standard deviation, median and equal-tailed interval at `level`. The posterior mean is the
/// point CSMF of the [`CsmfEstimate`] that holds this summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CsmfSummary {
    draws: usize,
    level: f64,
    sd: Vec<f64>,
    median: Vec<f64>,
    lower: Vec<f64>,
    upper: Vec<f64>,
}

impl CsmfSummary {
    pub fn draws(&self) -> usize {
        self.draws
    }
    pub fn level(&self) -> f64 {
        self.level
    }
    pub fn sd(&self) -> &[f64] {
        &self.sd
    }
    pub fn median(&self) -> &[f64] {
        &self.median
    }
    pub fn lower(&self) -> &[f64] {
        &self.lower
    }
    pub fn upper(&self) -> &[f64] {
        &self.upper
    }
}

/// The CSMF a run reports: a point estimate, and a posterior summary when the algorithm has
/// one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "CsmfEstimateRaw")]
pub struct CsmfEstimate {
    point: Csmf,
    summary: Option<CsmfSummary>,
}

#[derive(Deserialize)]
struct CsmfEstimateRaw {
    point: Csmf,
    summary: Option<CsmfSummary>,
}

impl TryFrom<CsmfEstimateRaw> for CsmfEstimate {
    type Error = Error;
    fn try_from(raw: CsmfEstimateRaw) -> Result<Self> {
        if let Some(s) = &raw.summary {
            let n = raw.point.fractions.len();
            for (name, v) in [
                ("sd", &s.sd),
                ("median", &s.median),
                ("lower", &s.lower),
                ("upper", &s.upper),
            ] {
                if v.len() != n {
                    return Err(Error::Length {
                        context: format!("CSMF summary {name}"),
                        expected: n,
                        found: v.len(),
                    });
                }
            }
            if s.draws < 2 {
                return Err(Error::TooFewDraws { draws: s.draws });
            }
            if !(s.level > 0.0 && s.level < 1.0) {
                return Err(Error::InvalidLevel { level: s.level });
            }
        }
        Ok(Self {
            point: raw.point,
            summary: raw.summary,
        })
    }
}

impl CsmfEstimate {
    /// A point estimate with no uncertainty summary.
    pub fn point(csmf: Csmf) -> Self {
        Self {
            point: csmf,
            summary: None,
        }
    }

    /// The posterior mean as the point CSMF, with sd, median and the equal-tailed interval
    /// at `level` (quantiles by Hyndman–Fan definition 7). Each draw is a distribution over
    /// the causes (no indeterminate share).
    pub fn from_draws<R: AsRef<[f64]>>(draws: &[R], level: f64) -> Result<Self> {
        if !(level > 0.0 && level < 1.0) {
            return Err(Error::InvalidLevel { level });
        }
        if draws.len() < 2 {
            return Err(Error::TooFewDraws { draws: draws.len() });
        }
        let n_causes = draws[0].as_ref().len();
        for (s, d) in draws.iter().enumerate() {
            let d = d.as_ref();
            let context = format!("CSMF draw {}", s + 1);
            if d.len() != n_causes {
                return Err(Error::Length {
                    context,
                    expected: n_causes,
                    found: d.len(),
                });
            }
            check_distribution(&context, d, 0.0)?;
        }
        let s = draws.len();
        let (p_low, p_high) = ((1.0 - level) / 2.0, 1.0 - (1.0 - level) / 2.0);
        let mut mean = Vec::with_capacity(n_causes);
        let mut sd = Vec::with_capacity(n_causes);
        let mut median = Vec::with_capacity(n_causes);
        let mut lower = Vec::with_capacity(n_causes);
        let mut upper = Vec::with_capacity(n_causes);
        let mut column = Vec::with_capacity(draws.len());
        for k in 0..n_causes {
            column.clear();
            column.extend(draws.iter().map(|d| d.as_ref()[k]));
            let mut sum = ExactSum::new();
            column.iter().for_each(|&x| sum.add(x));
            // `s >= 2` was checked above, so the mean exists.
            let m = sum.mean(s).ok_or(Error::TooFewDraws { draws: s })?;
            // Two-pass sample variance with the n - 1 denominator (as R's `sd`).
            let ss = exact_sum(column.iter().map(|&x| (x - m) * (x - m)));
            column.sort_by(f64::total_cmp);
            mean.push(m);
            sd.push((ss / (s as f64 - 1.0)).sqrt());
            median.push(median_sorted(&column)?);
            lower.push(quantile_type7(&column, p_low)?);
            upper.push(quantile_type7(&column, p_high)?);
        }
        Ok(Self {
            point: Csmf::new(mean, 0.0)?,
            summary: Some(CsmfSummary {
                draws: draws.len(),
                level,
                sd,
                median,
                lower,
                upper,
            }),
        })
    }

    pub fn csmf(&self) -> &Csmf {
        &self.point
    }

    pub fn summary(&self) -> Option<&CsmfSummary> {
        self.summary.as_ref()
    }
}

/// Means over `deaths` of exactly summed columns. Each mean depends only on the exact sum,
/// so the CSMF does not depend on record order.
fn finish(
    context: &str,
    sums: &[ExactSum],
    indeterminate: &ExactSum,
    deaths: usize,
) -> Result<Csmf> {
    let empty = || Error::Empty {
        context: context.into(),
    };
    let fractions = sums
        .iter()
        .map(|s| s.mean(deaths).ok_or_else(empty))
        .collect::<Result<Vec<f64>>>()?;
    let indeterminate = indeterminate.mean(deaths).ok_or_else(empty)?;
    Csmf::new(fractions, indeterminate)
}

fn check_distribution(context: &str, values: &[f64], extra: f64) -> Result<()> {
    for &v in values.iter().chain([&extra]) {
        if !(v.is_finite() && (0.0..=1.0).contains(&v)) {
            return Err(Error::OutOfRange {
                context: context.into(),
                value: v,
                min: 0.0,
                max: 1.0,
            });
        }
    }
    let total = exact_sum(values.iter().copied().chain([extra]));
    if (total - 1.0).abs() > SUM_TOLERANCE {
        return Err(Error::NotNormalised {
            context: context.into(),
            sum: total,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numeric::tests::TestRng;
    use crate::top::{ReportedCause, ReportingRule};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-15
    }

    #[test]
    fn worked_case_from_assignments() {
        let rc = |cause, likelihood| ReportedCause { cause, likelihood };
        let deaths = [
            Assignment::new(vec![rc(0, 0.6), rc(1, 0.3)], 0.1).unwrap(),
            Assignment::single(2),
            Assignment::single(0),
            Assignment::indeterminate(),
        ];
        let c = Csmf::from_assignments(3, &deaths).unwrap();
        let expected = [0.4, 0.075, 0.25];
        for (got, want) in c.fractions().iter().zip(expected) {
            assert!(close(*got, want), "{got} vs {want}");
        }
        assert!(close(c.indeterminate(), 0.275));
        let r = c.without_indeterminate().unwrap();
        assert_eq!(r.indeterminate(), 0.0);
        for (got, want) in r.fractions().iter().zip(expected) {
            assert!(close(*got, want / 0.725), "{got}");
        }
    }

    #[test]
    fn sums_to_one_and_is_order_independent() {
        let mut rng = TestRng::new(3);
        let n_causes = 15;
        let mut deaths: Vec<Assignment> = (0..3000)
            .map(|_| {
                let p = rng.distribution(n_causes);
                ReportingRule::INTERVA.apply(&p).unwrap()
            })
            .collect();
        let reference = Csmf::from_assignments(n_causes, &deaths).unwrap();
        let total = exact_sum(
            reference
                .fractions()
                .iter()
                .copied()
                .chain([reference.indeterminate()]),
        );
        assert!((total - 1.0).abs() < 1e-14);
        assert!(reference.fractions().iter().all(|&p| p >= 0.0));
        for _ in 0..5 {
            rng.shuffle(&mut deaths);
            let again = Csmf::from_assignments(n_causes, &deaths).unwrap();
            assert_eq!(again, reference); // bit-for-bit
        }
    }

    #[test]
    fn redistribution_keeps_ratios() {
        let c = Csmf::new(vec![0.2, 0.1, 0.3], 0.4).unwrap();
        let r = c.without_indeterminate().unwrap();
        assert!(close(r.fractions()[0] / r.fractions()[1], 2.0));
        assert!(close(r.fractions()[2] / r.fractions()[1], 3.0));
        assert!(matches!(
            Csmf::new(vec![0.0, 0.0], 1.0)
                .unwrap()
                .without_indeterminate(),
            Err(Error::AllIndeterminate)
        ));
    }

    #[test]
    fn from_labels_and_probabilities() {
        let c = Csmf::from_labels(3, &[0, 0, 1, 2, 2, 2, 0, 1]).unwrap();
        assert_eq!(c.fractions(), &[3.0 / 8.0, 2.0 / 8.0, 3.0 / 8.0]);
        // A cause with no deaths stays in the list with fraction 0.
        let c = Csmf::from_labels(4, &[1, 1]).unwrap();
        assert_eq!(c.fractions(), &[0.0, 1.0, 0.0, 0.0]);
        assert!(Csmf::from_labels(2, &[2]).is_err());
        assert!(Csmf::from_labels(2, &[]).is_err());

        let c = Csmf::from_probabilities(2, &[[0.25, 0.75], [0.75, 0.25], [1.0, 0.0]]).unwrap();
        assert!(close(c.fractions()[0], 2.0 / 3.0));
        assert!(Csmf::from_probabilities(2, &[[0.5, 0.4]]).is_err());
        assert!(Csmf::from_probabilities(2, &[[1.0]]).is_err());
        let none: [[f64; 2]; 0] = [];
        assert!(Csmf::from_probabilities(2, &none).is_err());
    }

    #[test]
    fn checks_on_construction() {
        assert!(Csmf::new(vec![0.5, 0.4], 0.0).is_err());
        assert!(Csmf::new(vec![1.2, -0.2], 0.0).is_err());
        assert!(Csmf::new(vec![f64::NAN, 1.0], 0.0).is_err());
        let empty: [Assignment; 0] = [];
        assert!(Csmf::from_assignments(2, &empty).is_err());
        assert!(Csmf::from_assignments(1, &[Assignment::single(3)]).is_err());
    }

    #[test]
    fn draws_summary_worked_case() {
        // One cause's draws 0.1, 0.2, 0.4, 0.3 (the other cause takes the rest).
        let draws = [[0.1, 0.9], [0.2, 0.8], [0.4, 0.6], [0.3, 0.7]];
        let e = CsmfEstimate::from_draws(&draws, 0.95).unwrap();
        let s = e.summary().unwrap();
        assert!(close(e.csmf().fractions()[0], 0.25));
        assert!(close(s.median()[0], 0.25));
        assert!(close(s.lower()[0], 0.1075));
        assert!(close(s.upper()[0], 0.3925));
        // sd of 0.1, 0.2, 0.3, 0.4 with n - 1: sqrt(0.05 / 3).
        assert!((s.sd()[0] - (0.05f64 / 3.0).sqrt()).abs() < 1e-15);
        assert_eq!(s.draws(), 4);
    }

    #[test]
    fn identical_draws_collapse() {
        let d = [0.2, 0.3, 0.5];
        let e = CsmfEstimate::from_draws(&[d, d, d], 0.9).unwrap();
        let s = e.summary().unwrap();
        assert_eq!(e.csmf().fractions(), &d);
        assert_eq!(s.median(), &d);
        assert_eq!(s.lower(), &d);
        assert_eq!(s.upper(), &d);
        assert_eq!(s.sd(), &[0.0, 0.0, 0.0]);
    }

    #[test]
    fn draws_are_checked() {
        assert!(CsmfEstimate::from_draws(&[[0.5, 0.5]], 0.95).is_err());
        assert!(CsmfEstimate::from_draws(&[[0.5, 0.5], [0.5, 0.5]], 1.0).is_err());
        assert!(CsmfEstimate::from_draws(&[[0.5, 0.5], [0.6, 0.5]], 0.95).is_err());
        assert!(CsmfEstimate::from_draws(&[vec![0.5, 0.5], vec![1.0]], 0.95).is_err());
    }
}
