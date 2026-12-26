//! Version 2's three axes and what is made of them. The method is described in the README of the
//! Python reference implementation (`reference/ava-metrics` in the source repository).
//!
//! - I, individual accuracy: the mean of SCA₁ to SCA_K against the uniform standard, with
//!   K = min(3, J′ − 1).
//! - P, population accuracy at any CSMF: version 1's JG(∞).
//! - R, population accuracy at realistic CSMFs: JG_R(∞)
//!   ([`realistic_gain`](super::realistic_gain)).
//! - S = (I⁺P⁺R⁺)^(1/3), the summary. It is 0 whenever an axis is at or below 0.
//!
//! Each axis gets a band (none, some or good) from two thresholds. The profile gives the three
//! bands as initials (I-P-R), and the grade runs from 1 to 5. The module also summarises the axes
//! over test splits (means and corrected intervals), reports on sites left out in turn
//! (transport), gives paired differences between methods, and sets the order of a ranking
//! display.

use serde::Serialize;

use super::compare::{CorrectedInterval, corrected_interval};
use super::deaths::Deaths;
use super::error::{Result, value_error};
use super::individual::sca;
use super::joint::Scale;
use super::special::mean;

/// The placeholder thresholds below which an axis has no gain (a), in the order I, P, R.
pub const LOWER: [f64; 3] = [0.05, 0.05, 0.05];

/// The placeholder thresholds at and above which an axis is good (b), in the order I, P, R.
pub const UPPER: [f64; 3] = [0.40, 0.25, 0.25];

/// Where two methods both have S = 0 and the same grade, one is placed above the other only if
/// it is lower on no axis and higher on at least one by more than this.
pub const TIE_MARGIN: f64 = 0.02;

/// The axes' names, in their order.
pub const AXES: [&str; 3] = ["I", "P", "R"];

/// The individual axis I of one test split.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Individual {
    /// I: the mean of `sca`.
    pub value: f64,
    /// SCA₁ to SCA_K against the uniform standard, with K = min(3, J′ − 1). SCA_k is undefined
    /// for k ≥ J′, so with two causes with test deaths I is SCA₁, and with three it is the mean
    /// of SCA₁ and SCA₂.
    pub sca: Vec<f64>,
}

/// I for one test split.
pub fn individual(d: &Deaths) -> Result<Individual> {
    let jp = d.in_play().len();
    if jp < 2 {
        return Err(super::MetricsError::TooFewCauses { in_play: jp });
    }
    let k = 3.min(jp - 1);
    let sca = (1..=k)
        .map(|k| sca(d, k, None))
        .collect::<Result<Vec<_>>>()?;
    Ok(Individual {
        value: mean(&sca),
        sca,
    })
}

/// One method's three axes in one replication unit (a test split, or a site left out).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Axes {
    /// I, individual accuracy.
    pub i: f64,
    /// P, population accuracy at any CSMF.
    pub p: f64,
    /// R, population accuracy at realistic CSMFs.
    pub r: f64,
}

impl Axes {
    /// The three in the order I, P, R.
    pub fn values(&self) -> [f64; 3] {
        [self.i, self.p, self.r]
    }

    /// S = (I⁺P⁺R⁺)^(1/3).
    pub fn s(&self) -> f64 {
        summary_gain(self.i, self.p, self.r)
    }

    fn check(&self) -> Result<()> {
        if let Some(k) = (0..3).find(|&k| !self.values()[k].is_finite()) {
            return Err(value_error(
                format!("{} = {}", AXES[k], self.values()[k]),
                "must be finite",
            ));
        }
        Ok(())
    }
}

/// S = (I⁺P⁺R⁺)^(1/3), where x⁺ = max(x, 0). It is the cube root of the volume of the box a
/// method fills in the three-axis space, and NaN if any axis is NaN.
pub fn summary_gain(i: f64, p: f64, r: f64) -> f64 {
    if i.is_nan() || p.is_nan() || r.is_nan() {
        return f64::NAN;
    }
    (i.max(0.0) * p.max(0.0) * r.max(0.0)).cbrt()
}

/// The thresholds of the bands, per axis in the order I, P, R. They are recorded settings, not
/// part of the metric set's version.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Thresholds {
    /// a: below it (after rounding), an axis has no gain.
    pub lower: [f64; 3],
    /// b: at or above it (after rounding), an axis is good.
    pub upper: [f64; 3],
}

impl Default for Thresholds {
    /// The placeholders, [`LOWER`] and [`UPPER`], until AVA's first full benchmark sets them.
    fn default() -> Self {
        Thresholds {
            lower: LOWER,
            upper: UPPER,
        }
    }
}

impl Thresholds {
    /// Checks that every threshold is finite and a < b on each axis.
    pub fn validate(&self) -> Result<()> {
        for k in 0..3 {
            let (a, b) = (self.lower[k], self.upper[k]);
            if !(a.is_finite() && b.is_finite() && a < b) {
                return Err(value_error(
                    format!("the thresholds of {} ({a}, {b})", AXES[k]),
                    "must be finite, the lower below the upper",
                ));
            }
        }
        Ok(())
    }
}

/// How much gain an axis shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Band {
    /// Its interval reaches 0, or its value is below a.
    #[serde(rename = "none")]
    NoGain,
    /// Neither none nor good.
    #[serde(rename = "some")]
    SomeGain,
    /// Its value is b or above (and it is not none).
    #[serde(rename = "good")]
    Good,
}

impl Band {
    /// The band's initial in a profile: N, S or G.
    pub fn initial(self) -> char {
        match self {
            Band::NoGain => 'N',
            Band::SomeGain => 'S',
            Band::Good => 'G',
        }
    }

    /// The band's name, as the record writes it: "none", "some" or "good".
    pub fn name(self) -> &'static str {
        match self {
            Band::NoGain => "none",
            Band::SomeGain => "some",
            Band::Good => "good",
        }
    }

    /// The band with that name ("none", "some" or "good").
    pub fn from_name(name: &str) -> Result<Band> {
        match name {
            "none" => Ok(Band::NoGain),
            "some" => Ok(Band::SomeGain),
            "good" => Ok(Band::Good),
            other => Err(value_error(
                format!("the band {other:?}"),
                "is not one of none, some, good",
            )),
        }
    }
}

/// `x` rounded to three decimals, half to even, which is the report's precision. Bands compare
/// these rounded values, so a band always agrees with the number the user sees.
pub fn round3(x: f64) -> f64 {
    (x * 1000.0).round_ties_even() / 1000.0
}

/// The band of one axis with thresholds `a` < `b`, from its value and, where there is one, the
/// lower end of its interval. Both are rounded to three decimals first.
pub fn band(value: f64, lower_end: Option<f64>, a: f64, b: f64) -> Result<Band> {
    if !value.is_finite() || lower_end.is_some_and(|lo| lo.is_nan()) {
        return Err(value_error(
            format!("an axis's value ({value}) or lower end ({lower_end:?})"),
            "must be a number",
        ));
    }
    let v = round3(value);
    Ok(if lower_end.is_some_and(|lo| round3(lo) <= 0.0) || v < a {
        Band::NoGain
    } else if v >= b {
        Band::Good
    } else {
        Band::SomeGain
    })
}

/// The profile: the bands' initials in the order I, P, R (G-S-G).
pub fn profile(bands: [Band; 3]) -> String {
    let [i, p, r] = bands.map(Band::initial);
    format!("{i}-{p}-{r}")
}

/// The grade, from 1 to 5:
///
/// - 5: good on all three axes;
/// - 4: good on two and some on the third;
/// - 3: any other profile with no "none";
/// - 2: "none" on one axis;
/// - 1: "none" on two or three.
pub fn grade(bands: [Band; 3]) -> u8 {
    let none = bands.iter().filter(|b| **b == Band::NoGain).count();
    let good = bands.iter().filter(|b| **b == Band::Good).count();
    match (none, good) {
        (0, 3) => 5,
        (0, 2) => 4,
        (0, _) => 3,
        (1, _) => 2,
        _ => 1,
    }
}

/// How precise one axis's values are over the units, from each unit's simulation. It is the
/// summary's counterpart of [`Scale`]'s `se`, `draws` and `short_of_target`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonteCarlo {
    /// The units whose value's draws stopped at the cap with the Monte Carlo standard error above
    /// the design's target ([`Scale::short_of_target`]).
    pub short_of_target: usize,
    /// The largest Monte Carlo standard error over the units (0 when every value is exact).
    pub se_max: f64,
    /// The most draws behind one unit's value (0 when every value is exact).
    pub draws_max: usize,
}

impl MonteCarlo {
    /// From the units' entries (P's or R's of each split).
    pub fn of<'a>(units: impl IntoIterator<Item = &'a Scale>) -> MonteCarlo {
        let mut out = MonteCarlo {
            short_of_target: 0,
            se_max: 0.0,
            draws_max: 0,
        };
        for s in units {
            out.short_of_target += usize::from(s.short_of_target);
            out.se_max = out.se_max.max(s.se);
            out.draws_max = out.draws_max.max(s.draws);
        }
        out
    }
}

/// One axis summarised: its value, its interval where there is one, and its band.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AxisSummary {
    /// The mean over the units.
    pub value: f64,
    /// The corrected interval over the units (none for a single unit).
    pub interval: Option<CorrectedInterval>,
    /// The band.
    pub band: Band,
    /// How precise the units' values are. Only a summary made from results
    /// ([`summarise_results`](super::summarise_results)) has it, because values alone
    /// ([`summarise`]) carry no standard errors. It is left out of records when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monte_carlo: Option<MonteCarlo>,
}

/// One method's three axes summarised over test splits.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    /// The number of splits.
    pub units: usize,
    /// I.
    pub i: AxisSummary,
    /// P.
    pub p: AxisSummary,
    /// R.
    pub r: AxisSummary,
    /// S, from the means of I, P and R.
    pub s: f64,
    /// S's interval: the corrected interval of the per-split values of S, centred on `s` and
    /// kept between 0 and 1, the values S can take. It is approximate, because the floor at 0
    /// makes S lopsided near 0. `None` for a single split.
    pub s_interval: Option<CorrectedInterval>,
    /// The profile (I-P-R).
    pub profile: String,
    /// The grade.
    pub grade: u8,
    /// The thresholds used.
    pub thresholds: Thresholds,
    /// Notes on how to read the summary.
    pub flags: Vec<String>,
}

impl Summary {
    /// The three means as axes.
    pub fn axes(&self) -> Axes {
        Axes {
            i: self.i.value,
            p: self.p.value,
            r: self.r.value,
        }
    }

    /// The bands in the order I, P, R.
    pub fn bands(&self) -> [Band; 3] {
        [self.i.band, self.p.band, self.r.band]
    }
}

fn check_units(units: &[Axes]) -> Result<()> {
    if units.is_empty() {
        return Err(value_error("the summary", "needs at least one unit"));
    }
    units.iter().try_for_each(Axes::check)
}

/// One method's axes summarised over test splits.
///
/// Each axis's value is the mean of its per-split values, with the corrected resampled t
/// interval (Nadeau and Bengio, [`corrected_interval`]) for splits that hold out `test_fraction`
/// of the deaths, at `level`. S is computed from the means of I, P and R, so it is the same
/// function of the axes that the report shows. The bands use the means and the lower ends of the
/// intervals. With a single split there is no interval, so the bands use the values alone and
/// the summary is flagged.
pub fn summarise(
    splits: &[Axes],
    test_fraction: f64,
    level: f64,
    thresholds: &Thresholds,
) -> Result<Summary> {
    check_units(splits)?;
    thresholds.validate()?;
    let k = splits.len();
    let per_axis: Vec<Vec<f64>> = (0..3)
        .map(|a| splits.iter().map(|u| u.values()[a]).collect())
        .collect();
    let intervals: Vec<Option<CorrectedInterval>> = per_axis
        .iter()
        .map(|v| {
            (k > 1)
                .then(|| corrected_interval(v, test_fraction, level))
                .transpose()
        })
        .collect::<Result<_>>()?;
    let mut axes = Vec::with_capacity(3);
    for a in 0..3 {
        let value = mean(&per_axis[a]);
        let interval = intervals[a].clone();
        let band = band(
            value,
            interval.as_ref().map(|c| c.lo),
            thresholds.lower[a],
            thresholds.upper[a],
        )?;
        axes.push(AxisSummary {
            value,
            interval,
            band,
            monte_carlo: None,
        });
    }
    let r = axes.pop().expect("three axes");
    let p = axes.pop().expect("three axes");
    let i = axes.pop().expect("three axes");
    let s = summary_gain(i.value, p.value, r.value);
    let s_interval = if k > 1 {
        let per_split: Vec<f64> = splits.iter().map(Axes::s).collect();
        let c = corrected_interval(&per_split, test_fraction, level)?;
        let half = c.hi - c.mean;
        Some(CorrectedInterval {
            mean: s,
            se: c.se,
            lo: (s - half).max(0.0),
            hi: (s + half).min(1.0),
            level,
        })
    } else {
        None
    };
    let bands = [i.band, p.band, r.band];
    let mut flags = Vec::new();
    if k == 1 {
        flags.push("one split: no intervals; the bands use the values alone".to_owned());
    }
    if s == 0.0 {
        flags.push(
            "S is 0: an axis is at or below 0; the grade and the axes separate methods".into(),
        );
    }
    Ok(Summary {
        units: k,
        i,
        p,
        r,
        s,
        s_interval,
        profile: profile(bands),
        grade: grade(bands),
        thresholds: thresholds.clone(),
        flags,
    })
}

/// One site's axes when it is left out, with its S, bands, profile and grade (from the values
/// alone).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Site {
    /// The site.
    pub site: String,
    /// Its axes.
    pub axes: Axes,
    /// S.
    pub s: f64,
    /// The bands in the order I, P, R.
    pub bands: [Band; 3],
    /// The profile.
    pub profile: String,
    /// The grade.
    pub grade: u8,
}

/// The sites with the lowest S and the lowest value on each axis (the first, if several are).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Worst {
    /// By S.
    pub s: String,
    /// By I.
    pub i: String,
    /// By P.
    pub p: String,
    /// By R.
    pub r: String,
}

/// One method's report over sites, each left out in turn.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transport {
    /// Every site, in the order given.
    pub sites: Vec<Site>,
    /// The worst site, by S and by each axis.
    pub worst: Worst,
}

/// Every site's I, P, R, S, profile and grade, and the worst site by S and by each axis.
pub fn transport(sites: &[(String, Axes)], thresholds: &Thresholds) -> Result<Transport> {
    let axes: Vec<Axes> = sites.iter().map(|(_, a)| *a).collect();
    check_units(&axes)?;
    thresholds.validate()?;
    let mut out = Vec::with_capacity(sites.len());
    for (name, a) in sites {
        let mut bands = [Band::NoGain; 3];
        for k in 0..3 {
            bands[k] = band(
                a.values()[k],
                None,
                thresholds.lower[k],
                thresholds.upper[k],
            )?;
        }
        out.push(Site {
            site: name.clone(),
            axes: *a,
            s: a.s(),
            bands,
            profile: profile(bands),
            grade: grade(bands),
        });
    }
    let lowest = |value: &dyn Fn(&Site) -> f64| {
        out.iter()
            .fold(None::<&Site>, |w, x| match w {
                Some(w) if value(w) <= value(x) => Some(w),
                _ => Some(x),
            })
            .map(|w| w.site.clone())
            .expect("at least one site")
    };
    let worst = Worst {
        s: lowest(&|x| x.s),
        i: lowest(&|x| x.axes.i),
        p: lowest(&|x| x.axes.p),
        r: lowest(&|x| x.axes.r),
    };
    Ok(Transport { sites: out, worst })
}

/// Paired differences between two methods (A − B) on the same splits and draws.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PairedAxes {
    /// On I.
    pub i: CorrectedInterval,
    /// On P.
    pub p: CorrectedInterval,
    /// On R.
    pub r: CorrectedInterval,
    /// On S: S(A) − S(B) from the means of the axes, with the half-width of the corrected
    /// interval of the per-split differences in S.
    pub s: CorrectedInterval,
}

/// A − B on I, P, R and S, each with its corrected interval (at least two splits).
pub fn paired_axes(a: &[Axes], b: &[Axes], test_fraction: f64, level: f64) -> Result<PairedAxes> {
    if a.len() != b.len() || a.len() < 2 {
        return Err(super::MetricsError::Shape {
            what: "a and b",
            expected: "the same splits, at least two".into(),
            got: format!("{} and {}", a.len(), b.len()),
        });
    }
    check_units(a)?;
    check_units(b)?;
    let diff = |f: &dyn Fn(&Axes) -> f64| -> Result<CorrectedInterval> {
        let d: Vec<f64> = a.iter().zip(b).map(|(x, y)| f(x) - f(y)).collect();
        corrected_interval(&d, test_fraction, level)
    };
    let means = |u: &[Axes]| Axes {
        i: mean(&u.iter().map(|x| x.i).collect::<Vec<_>>()),
        p: mean(&u.iter().map(|x| x.p).collect::<Vec<_>>()),
        r: mean(&u.iter().map(|x| x.r).collect::<Vec<_>>()),
    };
    let ds = means(a).s() - means(b).s();
    let per_split = diff(&|x| x.s())?;
    let half = per_split.hi - per_split.mean;
    Ok(PairedAxes {
        i: diff(&|x| x.i)?,
        p: diff(&|x| x.p)?,
        r: diff(&|x| x.r)?,
        s: CorrectedInterval {
            mean: ds,
            se: per_split.se,
            lo: ds - half,
            hi: ds + half,
            level,
        },
    })
}

/// Whether `a` is placed above `b` when both have S = 0. It is if `a` has the higher grade, or if
/// both have the same grade and `a` is lower on no axis and higher on at least one by more than
/// `margin` ([`TIE_MARGIN`]).
pub fn beats_at_zero(a: &Summary, b: &Summary, margin: f64) -> bool {
    if a.grade != b.grade {
        return a.grade > b.grade;
    }
    let (x, y) = (a.axes().values(), b.axes().values());
    x.iter().zip(&y).all(|(p, q)| p >= q) && x.iter().zip(&y).any(|(p, q)| p > &(q + margin))
}

/// The order of a ranking display, as positions in `methods`, best first.
///
/// Methods are ordered by S, highest first. Methods with S = 0 come after every method with
/// S > 0, and among them one is placed above another that it beats by [`beats_at_zero`] (with
/// [`TIE_MARGIN`]). That relation never contradicts itself, and methods it cannot separate keep
/// the order they were given in.
pub fn display_order(methods: &[Summary]) -> Vec<usize> {
    let mut above: Vec<usize> = (0..methods.len()).filter(|&k| methods[k].s > 0.0).collect();
    above.sort_by(|&x, &y| methods[y].s.total_cmp(&methods[x].s));
    let mut zero: Vec<usize> = (0..methods.len())
        .filter(|&k| methods[k].s <= 0.0)
        .collect();
    // Repeatedly take the first (in the order given) that no remaining method beats.
    while !zero.is_empty() {
        let next = zero
            .iter()
            .position(|&k| {
                !zero
                    .iter()
                    .any(|&o| o != k && beats_at_zero(&methods[o], &methods[k], TIE_MARGIN))
            })
            .unwrap_or(0);
        above.push(zero.remove(next));
    }
    above
}

#[cfg(test)]
mod tests {
    use super::super::deaths::Calls;
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn rounding_decides_the_band() {
        // The hand case's I is 0.3999999999999999 in binary floating point: good at b = 0.40.
        assert_eq!(
            band(0.399_999_999_999_999_9, None, 0.05, 0.40).unwrap(),
            Band::Good
        );
        assert_eq!(band(0.3994, None, 0.05, 0.40).unwrap(), Band::SomeGain);
        assert_eq!(band(0.0496, None, 0.05, 0.40).unwrap(), Band::SomeGain);
        assert_eq!(band(0.0494, None, 0.05, 0.40).unwrap(), Band::NoGain);
        // The interval reaches 0 (as shown): none, however high the value.
        assert_eq!(band(0.9, Some(-0.0004), 0.05, 0.40).unwrap(), Band::NoGain);
        assert_eq!(band(0.9, Some(0.0004), 0.05, 0.40).unwrap(), Band::NoGain);
        assert_eq!(band(0.9, Some(0.0006), 0.05, 0.40).unwrap(), Band::Good);
        assert!(band(f64::NAN, None, 0.05, 0.40).is_err());
        assert!(band(0.5, Some(f64::NAN), 0.05, 0.40).is_err());
    }

    /// Every one of the 27 profiles gets the grade that the rule gives.
    #[test]
    fn every_profile_grade() {
        let all = [Band::NoGain, Band::SomeGain, Band::Good];
        let mut seen = std::collections::HashSet::new();
        for x in all {
            for y in all {
                for z in all {
                    let b = [x, y, z];
                    let none = b.iter().filter(|b| **b == Band::NoGain).count();
                    let good = b.iter().filter(|b| **b == Band::Good).count();
                    let some = 3 - none - good;
                    let want = if good == 3 {
                        5
                    } else if good == 2 && some == 1 {
                        4
                    } else if none == 0 {
                        3
                    } else if none == 1 {
                        2
                    } else {
                        1
                    };
                    assert_eq!(grade(b), want, "{}", profile(b));
                    assert!(seen.insert(profile(b)));
                }
            }
        }
        assert_eq!(seen.len(), 27);
        assert_eq!(profile([Band::Good, Band::SomeGain, Band::NoGain]), "G-S-N");
        for b in all {
            assert_eq!(Band::from_name(b.name()).unwrap(), b);
        }
        assert_eq!(Band::Good.name(), "good");
        assert!(Band::from_name("great").is_err());
    }

    #[test]
    fn s_is_zero_when_an_axis_is() {
        assert_eq!(summary_gain(0.5, 0.0, 0.5), 0.0);
        assert_eq!(summary_gain(0.5, 0.5, -0.1), 0.0);
        assert!(summary_gain(0.5, f64::NAN, 0.5).is_nan());
        // Rescaling an axis by c rescales S by c^(1/3).
        let s = summary_gain(0.2, 0.3, 0.4);
        assert!(close(summary_gain(0.4, 0.3, 0.4), s * 2f64.cbrt(), 1e-15));
        assert!(close(summary_gain(1.0, 1.0, 1.0), 1.0, 0.0));
    }

    /// The hand case: I = 0.4, P = 1/3, R = 0.368344; S = 0.366211, G-G-G,
    /// grade 5.
    #[test]
    fn hand_case() {
        let mut truth = Vec::new();
        let mut calls: Vec<Calls> = Vec::new();
        for i in 0..10 {
            truth.push(0);
            calls.push([Some(usize::from(i % 5 == 4)), None, None]);
            truth.push(1);
            calls.push([Some(usize::from(i % 5 >= 2)), None, None]);
        }
        let d = Deaths::new(vec!["a".into(), "b".into()], truth, calls, None).unwrap();
        let ind = individual(&d).unwrap();
        assert_eq!(ind.sca.len(), 1);
        assert!(close(ind.value, 0.4, 1e-15));
        let r = 1.0 - 0.070_463_852_055_072_88 / 0.111_554_211_978_063_3;
        let a = Axes {
            i: ind.value,
            p: 1.0 / 3.0,
            r,
        };
        assert!(close(a.s(), 0.366_211, 5e-7), "{}", a.s());
        let s = summarise(&[a], 0.25, 0.95, &Thresholds::default()).unwrap();
        assert_eq!(s.profile, "G-G-G");
        assert_eq!(s.grade, 5);
        assert!(s.i.interval.is_none() && s.s_interval.is_none());
        assert_eq!(s.flags.len(), 1);
    }

    #[test]
    fn individual_uses_the_defined_ks() {
        // J' = 4: SCA1 to SCA3; J' = 3: SCA1 and SCA2.
        let calls = |c: &[usize]| -> Vec<Calls> {
            c.iter()
                .map(|&k| [Some(k), Some((k + 1) % 4), Some((k + 2) % 4)])
                .collect()
        };
        let causes: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let d4 = Deaths::new(
            causes.clone(),
            vec![0, 1, 2, 3, 0, 1],
            calls(&[0, 1, 3, 2, 1, 1]),
            None,
        )
        .unwrap();
        let i4 = individual(&d4).unwrap();
        assert_eq!(i4.sca.len(), 3);
        let want: Vec<f64> = (1..=3).map(|k| sca(&d4, k, None).unwrap()).collect();
        assert_eq!(i4.sca, want);
        assert!(close(i4.value, mean(&want), 1e-15));
        let d3 = Deaths::new(causes, vec![0, 1, 2, 0], calls(&[0, 1, 0, 2]), None).unwrap();
        assert_eq!(individual(&d3).unwrap().sca.len(), 2);
    }

    #[test]
    fn summary_over_splits() {
        let splits = [
            Axes {
                i: 0.5,
                p: 0.3,
                r: 0.2,
            },
            Axes {
                i: 0.6,
                p: 0.2,
                r: 0.1,
            },
            Axes {
                i: 0.4,
                p: 0.4,
                r: 0.0,
            },
        ];
        let s = summarise(&splits, 0.25, 0.95, &Thresholds::default()).unwrap();
        assert_eq!(s.units, 3);
        assert!(close(s.i.value, 0.5, 1e-15) && close(s.p.value, 0.3, 1e-15));
        assert!(close(s.r.value, 0.1, 1e-15));
        // Each axis's interval is the corrected one over the splits.
        let ci = corrected_interval(&[0.5, 0.6, 0.4], 0.25, 0.95).unwrap();
        assert_eq!(s.i.interval.as_ref().unwrap(), &ci);
        // S from the means, not the mean of the per-split S.
        assert!(close(s.s, (0.5f64 * 0.3 * 0.1).cbrt(), 1e-15));
        let si = s.s_interval.as_ref().unwrap();
        assert_eq!(si.mean, s.s);
        assert!(si.lo >= 0.0 && si.hi > s.s);
        // R's interval reaches 0: none. I's: 0.5 with a wide interval above 0 is good.
        assert_eq!(s.r.band, Band::NoGain);
        assert_eq!(s.profile.chars().last(), Some('N'));
        assert!(summarise(&[], 0.25, 0.95, &Thresholds::default()).is_err());
        let bad = Thresholds {
            lower: [0.3, 0.05, 0.05],
            upper: [0.2, 0.25, 0.25],
        };
        assert!(summarise(&splits, 0.25, 0.95, &bad).is_err());
        let nan = [Axes {
            i: f64::NAN,
            p: 0.1,
            r: 0.1,
        }];
        assert!(summarise(&nan, 0.25, 0.95, &Thresholds::default()).is_err());
    }

    #[test]
    fn transport_names_the_worst() {
        let sites = vec![
            (
                "x".to_owned(),
                Axes {
                    i: 0.5,
                    p: 0.3,
                    r: 0.3,
                },
            ),
            (
                "y".to_owned(),
                Axes {
                    i: 0.2,
                    p: 0.4,
                    r: 0.3,
                },
            ),
            (
                "z".to_owned(),
                Axes {
                    i: 0.6,
                    p: 0.1,
                    r: -0.1,
                },
            ),
        ];
        let t = transport(&sites, &Thresholds::default()).unwrap();
        assert_eq!(t.worst.s, "z");
        assert_eq!(t.worst.i, "y");
        assert_eq!(t.worst.p, "z");
        assert_eq!(t.worst.r, "z");
        assert_eq!(t.sites[0].profile, "G-G-G");
        assert_eq!(t.sites[2].profile, "G-S-N");
        assert_eq!(t.sites[2].grade, 2);
    }

    #[test]
    fn paired() {
        let a = [
            Axes {
                i: 0.5,
                p: 0.3,
                r: 0.2,
            },
            Axes {
                i: 0.6,
                p: 0.2,
                r: 0.1,
            },
            Axes {
                i: 0.4,
                p: 0.4,
                r: 0.3,
            },
        ];
        let b = [
            Axes {
                i: 0.4,
                p: 0.3,
                r: 0.1,
            },
            Axes {
                i: 0.5,
                p: 0.1,
                r: 0.1,
            },
            Axes {
                i: 0.4,
                p: 0.3,
                r: 0.1,
            },
        ];
        let d = paired_axes(&a, &b, 0.25, 0.95).unwrap();
        assert!(close(d.i.mean, 0.2 / 3.0, 1e-15));
        assert!(close(
            d.s.mean,
            Axes {
                i: 0.5,
                p: 0.3,
                r: 0.2
            }
            .s() - Axes {
                i: 13.0 / 30.0,
                p: 0.7 / 3.0,
                r: 0.1
            }
            .s(),
            1e-12
        ));
        assert!(d.s.lo < d.s.mean && d.s.mean < d.s.hi);
        assert!(paired_axes(&a, &b[..2], 0.25, 0.95).is_err());
    }

    fn rated(i: f64, p: f64, r: f64) -> Summary {
        summarise(&[Axes { i, p, r }], 0.25, 0.95, &Thresholds::default()).unwrap()
    }

    #[test]
    fn display_order_by_s_then_grade_then_axes() {
        let methods = [
            rated(0.5, 0.2, -0.1),  // S = 0, G-S-N, grade 2
            rated(0.3, 0.2, 0.1),   // S > 0
            rated(0.5, 0.3, -0.1),  // S = 0, G-G-N, grade 2: beats 0 (P higher by 0.1)
            rated(0.6, 0.1, -0.2),  // S = 0, G-S-N, grade 2; 2 neither beats it nor is beaten
            rated(0.6, 0.3, 0.2),   // highest S
            rated(0.1, -0.1, -0.1), // S = 0, S-N-N, grade 1
        ];
        assert!(beats_at_zero(&methods[2], &methods[0], TIE_MARGIN));
        assert!(!beats_at_zero(&methods[0], &methods[2], TIE_MARGIN));
        assert!(!beats_at_zero(&methods[2], &methods[3], TIE_MARGIN));
        assert!(!beats_at_zero(&methods[3], &methods[2], TIE_MARGIN));
        assert_eq!(display_order(&methods), vec![4, 1, 2, 0, 3, 5]);
        // Within the margin: not placed above.
        assert!(!beats_at_zero(
            &rated(0.51, 0.2, -0.1),
            &rated(0.5, 0.2, -0.1),
            TIE_MARGIN
        ));
    }
}
