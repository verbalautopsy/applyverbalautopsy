//! Scoring a method on one test split by version 2 of AVA's metric set (`ava-metrics/2`), in one
//! call. The result holds version 1's record, unchanged, beside version 2's parts, as the user
//! chooses. The method is described in the README of the Python reference implementation
//! (`reference/ava-metrics` in the source repository).
//!
//! Every part draws from its own random streams, so no value depends on what else was asked for.
//! P computed alone is version 1's JG(∞) bit for bit, and R computed alone is the realistic
//! curve's whole-population entry. The exception is a joint method that keeps state between
//! runs, whose runs then depend on their order.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

use super::axes::{
    Axes, Band, Individual, MonteCarlo, Summary, Thresholds, band, grade, individual, profile,
    summarise,
};
use super::deaths::Deaths;
use super::design::{Design, Size};
use super::error::{MetricsError, Result, value_error};
use super::joint::{CsmfOf, Curve, Rule, Scale, draw_cap, joint_gain_on, short_of_target_flag};
use super::parallel::{KeepGoing, Workers};
use super::realistic::{
    Centre, FLOOR, KAPPA, OwnMix, Reference, SENSITIVITY, Spread, own_mix, realistic_gain_on,
    sensitivity_on,
};
use super::score::{Cell, Ordered, PACKAGE, PACKAGE_VERSION, ScoreResult, csv_of, score_on};

/// The metric set's version 2.
pub const METRIC_SET_2: &str = "ava-metrics/2";

/// π₀ and the realistic design's settings for one test split.
#[derive(Debug, Clone, PartialEq)]
pub struct Realistic {
    /// π₀ by cause ID over the method's cause list: the expected CSMF of the split's setting, as
    /// the caller builds it. Values need not sum to 1.
    pub pi0: Vec<(String, f64)>,
    /// Where π₀ comes from (source, round, year, setting, cause map).
    pub label: String,
    /// The concentration κ of the realistic curve and of R.
    pub kappa: f64,
    /// The other values of κ at which R is also reported, for sensitivity.
    pub sensitivity: Vec<f64>,
    /// The floor φ for the causes with test deaths.
    pub floor: f64,
    /// A fixed CSMF, by cause ID over the method's cause list, against which R is measured in
    /// place of the best answer that uses no information about the deaths ([`Reference`]).
    /// Version 2's R uses `None`. R against any other reference is not an `ava-metrics/2` score.
    pub reference: Option<Vec<(String, f64)>>,
    /// What the reference is, when one is given.
    pub reference_label: String,
}

impl Realistic {
    /// π₀ with version 2's κ ([`KAPPA`]), sensitivity values of κ ([`SENSITIVITY`]) and floor
    /// ([`FLOOR`]).
    pub fn new(pi0: Vec<(String, f64)>, label: impl Into<String>) -> Self {
        Realistic {
            pi0,
            label: label.into(),
            kappa: KAPPA,
            sensitivity: SENSITIVITY.to_vec(),
            floor: FLOOR,
            reference: None,
            reference_label: String::new(),
        }
    }

    /// True when κ, the sensitivity values and the floor are version 2's, and R is measured
    /// against the best answer that uses no information about the deaths.
    pub fn is_standard(&self) -> bool {
        self.kappa == KAPPA
            && self.sensitivity == SENSITIVITY
            && self.floor == FLOOR
            && self.reference.is_none()
    }
}

/// The parts of a result the user chooses. Each is computed only when chosen (or needed by one
/// that is), and its values are the same whatever else is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Parts {
    /// Version 1's record: its headline and diagnostics, as version 1 gives them.
    pub version1: bool,
    /// Version 1's legacy metrics, inside its record (needs `version1`).
    pub legacy: bool,
    /// I, P, R and S, with the bands, the profile and the grade.
    pub axes: bool,
    /// The realistic joint gain JG_R(m) at the design's scales, with its mean and minimum.
    pub realistic_curve: bool,
    /// R at the sensitivity values of κ.
    pub sensitivity: bool,
    /// The errors at the test deaths' own CSMF.
    pub own_mix: bool,
}

impl Default for Parts {
    /// Every part except the legacy metrics: version 1's record, with its diagnostics as version
    /// 1 gives them, and all of version 2's parts.
    fn default() -> Self {
        Parts {
            version1: true,
            legacy: false,
            axes: true,
            realistic_curve: true,
            sensitivity: true,
            own_mix: true,
        }
    }
}

impl Parts {
    /// The parts' names, as [`Parts::from_names`] takes them.
    pub const NAMES: [&'static str; 6] = [
        "version1",
        "legacy",
        "axes",
        "realistic_curve",
        "sensitivity",
        "own_mix",
    ];

    /// The parts named, and no others. The names are those in [`Parts::NAMES`].
    pub fn from_names<S: AsRef<str>>(names: &[S]) -> Result<Parts> {
        let mut p = Parts {
            version1: false,
            legacy: false,
            axes: false,
            realistic_curve: false,
            sensitivity: false,
            own_mix: false,
        };
        for name in names {
            match name.as_ref() {
                "version1" => p.version1 = true,
                "legacy" => p.legacy = true,
                "axes" => p.axes = true,
                "realistic_curve" => p.realistic_curve = true,
                "sensitivity" => p.sensitivity = true,
                "own_mix" => p.own_mix = true,
                other => {
                    return Err(value_error(
                        format!("the part {other:?}"),
                        format!("is not one of {}", Parts::NAMES.join(", ")),
                    ));
                }
            }
        }
        p.validate()?;
        Ok(p)
    }

    /// The names of the parts chosen.
    pub fn names(&self) -> Vec<&'static str> {
        let on = [
            self.version1,
            self.legacy,
            self.axes,
            self.realistic_curve,
            self.sensitivity,
            self.own_mix,
        ];
        Parts::NAMES
            .iter()
            .zip(on)
            .filter_map(|(n, o)| o.then_some(*n))
            .collect()
    }

    /// Whether any chosen part needs π₀.
    pub fn needs_pi0(&self) -> bool {
        self.axes || self.realistic_curve || self.sensitivity || self.own_mix
    }

    fn validate(&self) -> Result<()> {
        if self.legacy && !self.version1 {
            return Err(value_error(
                "the part \"legacy\"",
                "is inside version 1's record: choose \"version1\" too",
            ));
        }
        if self.names().is_empty() {
            return Err(value_error("the parts", "name at least one"));
        }
        Ok(())
    }
}

/// One split's three axes, with S, and the bands, profile and grade from its values alone.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitAxes {
    /// I, with the SCA_k it averages (SCA₁ first, shown beside I).
    pub i: Individual,
    /// P: version 1's JG(∞), with its standard error and expected errors.
    pub p: Scale,
    /// R: JG_R(∞) at κ.
    pub r: Scale,
    /// S = (I⁺P⁺R⁺)^(1/3).
    pub s: f64,
    /// The bands in the order I, P, R, from the values alone (one split has no interval).
    pub bands: [Band; 3],
    /// The profile.
    pub profile: String,
    /// The grade.
    pub grade: u8,
}

impl SplitAxes {
    /// The three values.
    pub fn axes(&self) -> Axes {
        Axes {
            i: self.i.value,
            p: self.p.gain,
            r: self.r.gain,
        }
    }
}

/// Everything one version 2 scoring run produced.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreResultV2 {
    /// The method's name.
    pub method: String,
    /// Its declared CSMF rule.
    pub rule: Rule,
    /// The seed.
    pub seed: u64,
    /// The split.
    pub split: u32,
    /// The design (version 1's settings: scales, precision, draws).
    pub design: Design,
    /// SHA-256 of the cause list and every input.
    pub checksum: String,
    /// J, the number of causes on the method's list.
    pub causes: usize,
    /// J', the number of causes with test deaths.
    pub causes_in_play: usize,
    /// n, the number of test deaths.
    pub deaths: usize,
    /// The parts chosen.
    pub parts: Parts,
    /// The thresholds of the bands. They are settings, not part of the metric set's version.
    pub thresholds: Thresholds,
    /// π₀ made ready for the split (when a chosen part needs it). Its record holds the label,
    /// the checksum, the floor, the mass dropped and the causes raised; the values are the
    /// caller's and are not written into results.
    pub centre: Option<Centre>,
    /// κ (when π₀ is used).
    pub kappa: Option<f64>,
    /// The sensitivity values of κ (when π₀ is used).
    pub spreads: Vec<f64>,
    /// The reference R is measured against, when one is given in place of the best answer that
    /// uses no information about the deaths (and π₀ is used). Its record holds the label, the
    /// checksum and the mass dropped; the values are the caller's.
    pub reference: Option<Reference>,
    /// Version 1's record, unchanged.
    pub version1: Option<ScoreResult>,
    /// The three axes.
    pub axes: Option<SplitAxes>,
    /// The realistic curve.
    pub realistic_curve: Option<Curve>,
    /// R at the sensitivity values of κ.
    pub sensitivity: Option<Vec<Spread>>,
    /// The errors at the test deaths' own CSMF.
    pub own_mix: Option<OwnMix>,
}

/// π₀'s record in results: everything but the values.
#[derive(Serialize)]
struct Pi0Record<'a> {
    label: &'a str,
    checksum: &'a str,
    floor: f64,
    dropped: f64,
    raised: &'a [String],
    kappa: Option<f64>,
    sensitivity: &'a [f64],
    is_standard: bool,
}

/// A given reference's record in results: everything but the values.
#[derive(Serialize)]
struct ReferenceRecord<'a> {
    label: &'a str,
    checksum: &'a str,
    dropped: f64,
}

impl ScoreResultV2 {
    /// The three axes, if chosen.
    pub fn axes_values(&self) -> Option<Axes> {
        self.axes.as_ref().map(SplitAxes::axes)
    }

    /// Whether κ, the sensitivity values and the floor are version 2's.
    fn settings_are_standard(&self) -> bool {
        self.centre.as_ref().is_none_or(|c| {
            c.floor == FLOOR && self.kappa == Some(KAPPA) && self.spreads == SENSITIVITY
        })
    }

    fn realistic_is_standard(&self) -> bool {
        self.settings_are_standard() && self.reference.is_none()
    }

    /// Warnings to read beside the scores. Version 1's own are in its record.
    pub fn flags(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.axes.is_some() {
            out.push(
                "the bands, profile and grade of one split use its values alone; summarise \
                 over splits for intervals"
                    .to_owned(),
            );
        }
        if self.axes.is_some() && self.thresholds == Thresholds::default() {
            out.push("the thresholds are placeholders until AVA's first full benchmark".into());
        }
        if let Some(c) = &self.centre {
            if c.dropped > 0.0 {
                out.push(format!(
                    "pi0 gave {:.1}% of its mass to causes without test deaths, which are dropped",
                    100.0 * c.dropped
                ));
            }
            if !c.raised.is_empty() {
                out.push(format!(
                    "{} cause(s) with test deaths raised to the floor {}: {}",
                    c.raised.len(),
                    c.floor,
                    c.raised.join(", ")
                ));
            }
            if !self.settings_are_standard() {
                out.push(
                    "kappa, the sensitivity values of kappa or the floor are not version 2's: these are \
                     not ava-metrics/2 scores"
                        .into(),
                );
            }
        }
        if let Some(r) = &self.reference {
            out.push(format!(
                "R is against the given reference {:?}, not the best answer that uses no information \
                 about the deaths: these are not ava-metrics/2 scores",
                r.label
            ));
            if r.dropped > 0.0 {
                out.push(format!(
                    "the reference gave {:.1}% of its mass to causes without test deaths, which are \
                     dropped",
                    100.0 * r.dropped
                ));
            }
        }
        if self.own_mix.is_some() {
            out.push(
                "the errors at the test deaths' own CSMF describe a real population only where the \
                 test split is one (a site or region left out)"
                    .into(),
            );
        }
        if !self.design.is_standard() {
            out.push("the design is not version 1's: these are not ava-metrics/2 scores".into());
        }
        out.extend(short_of_target_flag(
            self.simulated_scores(),
            self.rule,
            &self.design,
        ));
        out
    }

    /// Version 2's simulated scores, by name: R and P (the axes), the realistic curve's other
    /// scales (JG_R(m); its whole-population entry is R), and R at each sensitivity value.
    /// Version 1's curve is in its own record.
    fn simulated_scores(&self) -> Vec<(String, &Scale)> {
        let mut out: Vec<(String, &Scale)> = Vec::new();
        if let Some(a) = &self.axes {
            out.push(("R".into(), &a.r));
            out.push(("P".into(), &a.p));
        }
        if let Some(c) = &self.realistic_curve {
            for s in &c.scales {
                match s.m {
                    Size::Whole if self.axes.is_some() => {}
                    Size::Whole => out.push(("R".into(), s)),
                    m => out.push((format!("JG_R({m})"), s)),
                }
            }
        }
        if let Some(spreads) = &self.sensitivity {
            for s in spreads {
                out.push((format!("R at kappa {}", s.kappa), &s.scale));
            }
        }
        out
    }

    /// The result as JSON: everything except per-draw values and π₀'s values. Values that are
    /// not numbers (NaN) are written as `null`.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| MetricsError::Value {
            what: "the result".into(),
            reason: e.to_string(),
        })
    }

    /// One flat row. It holds the identifiers, version 2's parts, then version 1's headline row
    /// (without the identifiers it shares), the sizes, the metric set and the checksum. The
    /// errors at the test deaths' own CSMF are in points (TVD × 100). Beside P and R are their
    /// standard errors, their numbers of draws, and whether the draws stopped at the cap short of
    /// the precision target (`P_short_of_target`, `R_short_of_target`).
    pub fn headline_row(&self) -> Vec<(String, Cell)> {
        use Cell::{Count, Flag, Number, Text};
        let mut row: Vec<(String, Cell)> = vec![
            ("method".into(), Text(self.method.clone())),
            ("rule".into(), Text(self.rule.name().into())),
            ("split".into(), Count(u64::from(self.split))),
            ("seed".into(), Count(self.seed)),
        ];
        let mut put = |k: &str, v: Cell| row.push((k.to_owned(), v));
        if let Some(a) = &self.axes {
            put("I", Number(a.i.value));
            put("P", Number(a.p.gain));
            put("R", Number(a.r.gain));
            put("S", Number(a.s));
            put("profile", Text(a.profile.clone()));
            put("grade", Count(u64::from(a.grade)));
            for (k, b) in ["I", "P", "R"].iter().zip(a.bands) {
                put(&format!("band_{k}"), Text(format!("{}", b.initial())));
            }
            for (k, x) in a.i.sca.iter().enumerate() {
                put(&format!("I_sca{}", k + 1), Number(*x));
            }
            put("P_se", Number(a.p.se));
            put("R_se", Number(a.r.se));
            put("P_draws", Count(a.p.draws as u64));
            put("R_draws", Count(a.r.draws as u64));
            put("P_short_of_target", Flag(a.p.short_of_target));
            put("R_short_of_target", Flag(a.r.short_of_target));
        }
        if let Some(o) = &self.own_mix {
            put("own_mix_method", Number(100.0 * o.method));
            put("own_mix_pi0", Number(100.0 * o.centre));
            put("own_mix_best", Number(100.0 * o.best));
            if let Some(x) = o.reference {
                put("own_mix_reference", Number(100.0 * x));
            }
        }
        if let Some(spreads) = &self.sensitivity {
            for s in spreads {
                put(&format!("R_kappa{}", s.kappa), Number(s.scale.gain));
            }
        }
        if let Some(c) = &self.realistic_curve {
            put("jgr_mean", Number(c.mean()));
            put("jgr_min", Number(c.min()));
            put("jgr_min_at", Cell::from(c.argmin()));
            for s in &c.scales {
                put(&format!("jgr_{}", s.m), Number(s.gain));
            }
        }
        if let Some(c) = &self.centre {
            put("pi0_label", Text(c.label.clone()));
            put("pi0_checksum", Text(c.checksum.clone()));
            put("pi0_dropped", Number(c.dropped));
            put("kappa", Number(self.kappa.unwrap_or(f64::NAN)));
            put("floor", Number(c.floor));
        }
        if let Some(r) = &self.reference {
            put("reference_label", Text(r.label.clone()));
            put("reference_checksum", Text(r.checksum.clone()));
            put("reference_dropped", Number(r.dropped));
        }
        if self.axes.is_some() {
            for (k, name) in ["I", "P", "R"].iter().enumerate() {
                put(
                    &format!("threshold_{name}_lower"),
                    Number(self.thresholds.lower[k]),
                );
                put(
                    &format!("threshold_{name}_upper"),
                    Number(self.thresholds.upper[k]),
                );
            }
        }
        if let Some(v1) = &self.version1 {
            let shared = [
                "method",
                "rule",
                "split",
                "seed",
                "causes",
                "causes_in_play",
                "deaths",
                "metric_set",
                "data_checksum",
            ];
            row.extend(
                v1.headline_row()
                    .into_iter()
                    .filter(|(k, _)| !shared.contains(&k.as_str())),
            );
        }
        row.push(("causes".into(), Count(self.causes as u64)));
        row.push(("causes_in_play".into(), Count(self.causes_in_play as u64)));
        row.push(("deaths".into(), Count(self.deaths as u64)));
        row.push(("metric_set".into(), Text(METRIC_SET_2.into())));
        row.push(("data_checksum".into(), Text(self.checksum.clone())));
        row
    }
}

impl Serialize for ScoreResultV2 {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;
        map.serialize_entry("metric_set", METRIC_SET_2)?;
        map.serialize_entry("package", PACKAGE)?;
        map.serialize_entry("package_version", PACKAGE_VERSION)?;
        map.serialize_entry("method", &self.method)?;
        map.serialize_entry("rule", &self.rule)?;
        map.serialize_entry("seed", &self.seed)?;
        map.serialize_entry("split", &self.split)?;
        map.serialize_entry("design", &self.design.record())?;
        map.serialize_entry("data_checksum", &self.checksum)?;
        map.serialize_entry("causes", &self.causes)?;
        map.serialize_entry("causes_in_play", &self.causes_in_play)?;
        map.serialize_entry("deaths", &self.deaths)?;
        map.serialize_entry("parts", &self.parts.names())?;
        map.serialize_entry("flags", &self.flags())?;
        map.serialize_entry("thresholds", &self.thresholds)?;
        if let Some(c) = &self.centre {
            map.serialize_entry(
                "pi0",
                &Pi0Record {
                    label: &c.label,
                    checksum: &c.checksum,
                    floor: c.floor,
                    dropped: c.dropped,
                    raised: &c.raised,
                    kappa: self.kappa,
                    sensitivity: &self.spreads,
                    is_standard: self.realistic_is_standard(),
                },
            )?;
        }
        if let Some(r) = &self.reference {
            map.serialize_entry(
                "reference",
                &ReferenceRecord {
                    label: &r.label,
                    checksum: &r.checksum,
                    dropped: r.dropped,
                },
            )?;
        }
        if let Some(a) = &self.axes {
            map.serialize_entry("axes", a)?;
        }
        if let Some(o) = &self.own_mix {
            map.serialize_entry("own_mix", o)?;
        }
        if let Some(v) = &self.sensitivity {
            map.serialize_entry("sensitivity", v)?;
        }
        if let Some(c) = &self.realistic_curve {
            map.serialize_entry("realistic_curve", c)?;
        }
        match &self.version1 {
            Some(v1) => map.serialize_entry("ava-metrics/1", v1)?,
            None => map.serialize_entry("ava-metrics/1", &Ordered::<f64>(Vec::new()))?,
        }
        map.end()
    }
}

/// The headline rows of several version 2 results as CSV text (RFC 4180 quoting), with the
/// first row's columns.
pub fn rows_to_csv_v2(results: &[ScoreResultV2]) -> String {
    let rows: Vec<_> = results.iter().map(ScoreResultV2::headline_row).collect();
    csv_of(&rows)
}

/// Summarises the three axes of several results, one per split, by [`summarise`] on each
/// result's axes. Every result must hold its axes.
///
/// Summarised from results, each axis also gets its [`MonteCarlo`] precision (I is exact). The
/// summary is flagged when the draws for R or P stopped at the cap short of the precision target
/// in any split, and the flag says in how many.
pub fn summarise_results(
    results: &[ScoreResultV2],
    test_fraction: f64,
    level: f64,
    thresholds: &Thresholds,
) -> Result<Summary> {
    let split_axes = results
        .iter()
        .map(|r| {
            r.axes
                .as_ref()
                .ok_or_else(|| value_error("a result", "has no axes: choose the part \"axes\""))
        })
        .collect::<Result<Vec<&SplitAxes>>>()?;
    let axes: Vec<Axes> = split_axes.iter().map(|a| a.axes()).collect();
    let mut summary = summarise(&axes, test_fraction, level, thresholds)?;
    let p: Vec<&Scale> = split_axes.iter().map(|a| &a.p).collect();
    let r: Vec<&Scale> = split_axes.iter().map(|a| &a.r).collect();
    summary.i.monte_carlo = Some(MonteCarlo::of([]));
    summary.p.monte_carlo = Some(MonteCarlo::of(p.iter().copied()));
    summary.r.monte_carlo = Some(MonteCarlo::of(r.iter().copied()));
    for (name, scales) in [("R", &r), ("P", &p)] {
        let Some(k) = scales.iter().position(|s| s.short_of_target) else {
            continue;
        };
        let mc = MonteCarlo::of(scales.iter().copied());
        let (setting, _) = draw_cap(results[k].rule, &results[k].design);
        summary.flags.push(format!(
            "{name} stopped at the cap of draws with the Monte Carlo standard error above its \
             target in {} of {} splits (up to {:.4}): raise {setting} for more precise scores",
            mc.short_of_target, summary.units, mc.se_max
        ));
    }
    Ok(summary)
}

/// The design with the whole population as its only scale.
fn whole_only(design: &Design) -> Design {
    Design {
        scales: vec![Size::Whole],
        ..design.clone()
    }
}

fn whole_entry(curve: Curve) -> Result<Scale> {
    curve
        .scales
        .into_iter()
        .find(|s| s.m == Size::Whole)
        .ok_or_else(|| MetricsError::Design("the whole population gave no entry".into()))
}

/// Scores one method on one test split by version 2 of AVA's metric set.
///
/// - `realistic`: π₀ and the realistic settings. It is needed when a chosen part uses π₀, as
///   every part but version 1's record does. A reference given there replaces the best answer
///   that uses no information about the deaths in R, the realistic curve, R at the sensitivity
///   values of κ, and the errors at the test deaths' own CSMF.
/// - `parts`: what to compute and return. [`Parts::default`] gives every part except the legacy
///   metrics.
/// - `thresholds`: the bands' thresholds, recorded with the result.
///
/// The other arguments are [`score`](fn@super::score)'s. Version 1's record, when chosen, is
/// what [`score`](fn@super::score) returns for the same arguments.
#[allow(clippy::too_many_arguments)]
pub fn score_v2(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    method: &str,
    design: &Design,
    realistic: Option<&Realistic>,
    split: u32,
    mut csmf_of: Option<&mut CsmfOf<'_>>,
    parts: Parts,
    thresholds: &Thresholds,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<ScoreResultV2> {
    parts.validate()?;
    thresholds.validate()?;
    design.validate()?;
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    let workers = Workers::new(threads, keep_going)?;
    let centre = if parts.needs_pi0() {
        let r = realistic.ok_or_else(|| {
            value_error(
                "pi0",
                format!(
                    "is needed for the parts chosen ({}): give the realistic settings",
                    parts.names().join(", ")
                ),
            )
        })?;
        let ids: Vec<&str> = r.pi0.iter().map(|(id, _)| id.as_str()).collect();
        let values: Vec<f64> = r.pi0.iter().map(|(_, v)| *v).collect();
        Some(Centre::new(d, &ids, &values, &r.label, r.floor)?)
    } else {
        None
    };
    let kappa = centre.as_ref().and(realistic.map(|r| r.kappa));
    let reference = match (&centre, realistic) {
        (Some(_), Some(r)) => match &r.reference {
            Some(mix) => {
                let ids: Vec<&str> = mix.iter().map(|(id, _)| id.as_str()).collect();
                let values: Vec<f64> = mix.iter().map(|(_, v)| *v).collect();
                Some(Reference::new(d, &ids, &values, &r.reference_label)?)
            }
            None => None,
        },
        _ => None,
    };

    let version1 = if parts.version1 {
        Some(score_on(
            d,
            rule,
            seed,
            method,
            design,
            split,
            csmf_of.as_deref_mut(),
            parts.legacy,
            &workers,
        )?)
    } else {
        None
    };

    let realistic_curve = match (&centre, kappa, parts.realistic_curve) {
        (Some(c), Some(k), true) => Some(realistic_gain_on(
            d,
            rule,
            seed,
            design,
            split,
            c,
            k,
            reference.as_ref(),
            csmf_of.as_deref_mut(),
            &workers,
        )?),
        _ => None,
    };

    let axes = match (&centre, kappa, parts.axes) {
        (Some(c), Some(k), true) => {
            let p = match version1.as_ref().and_then(|v| v.curve.at(Size::Whole)) {
                Some(s) => s.clone(),
                None => whole_entry(joint_gain_on(
                    d,
                    rule,
                    seed,
                    &whole_only(design),
                    split,
                    csmf_of.as_deref_mut(),
                    &workers,
                )?)?,
            };
            let r = match realistic_curve.as_ref().and_then(|v| v.at(Size::Whole)) {
                Some(s) => s.clone(),
                None => whole_entry(realistic_gain_on(
                    d,
                    rule,
                    seed,
                    &whole_only(design),
                    split,
                    c,
                    k,
                    reference.as_ref(),
                    csmf_of.as_deref_mut(),
                    &workers,
                )?)?,
            };
            let i = individual(d)?;
            let values = Axes {
                i: i.value,
                p: p.gain,
                r: r.gain,
            };
            let mut bands = [Band::NoGain; 3];
            for (k, b) in bands.iter_mut().enumerate() {
                *b = band(
                    values.values()[k],
                    None,
                    thresholds.lower[k],
                    thresholds.upper[k],
                )?;
            }
            Some(SplitAxes {
                s: values.s(),
                i,
                p,
                r,
                bands,
                profile: profile(bands),
                grade: grade(bands),
            })
        }
        _ => None,
    };

    let sensitivity = match (&centre, realistic, parts.sensitivity) {
        (Some(c), Some(r), true) => Some(sensitivity_on(
            d,
            rule,
            seed,
            design,
            split,
            c,
            &r.sensitivity,
            reference.as_ref(),
            csmf_of.as_deref_mut(),
            &workers,
        )?),
        _ => None,
    };

    let own = match (&centre, kappa, parts.own_mix) {
        (Some(c), Some(k), true) => Some(own_mix(d, rule, c, k, reference.as_ref(), csmf_of)?),
        _ => None,
    };

    Ok(ScoreResultV2 {
        method: method.to_owned(),
        rule,
        seed,
        split,
        design: design.clone(),
        checksum: d.checksum(),
        causes: d.j(),
        causes_in_play: play.len(),
        deaths: d.n(),
        parts,
        thresholds: thresholds.clone(),
        spreads: if centre.is_some() {
            realistic.map(|r| r.sensitivity.clone()).unwrap_or_default()
        } else {
            Vec::new()
        },
        centre,
        kappa,
        reference,
        version1,
        axes,
        realistic_curve,
        sensitivity,
        own_mix: own,
    })
}

#[cfg(test)]
mod tests {
    use super::super::deaths::Calls;
    use super::super::realistic::expected_error;
    use super::super::score::score;
    use super::*;

    /// The hand case's method on 20 deaths of each cause.
    fn hand() -> Deaths {
        let mut truth = Vec::new();
        let mut calls: Vec<Calls> = Vec::new();
        for i in 0..20 {
            truth.push(0);
            calls.push([
                Some(usize::from(i % 5 == 4)),
                Some(usize::from(i % 5 != 4)),
                None,
            ]);
            truth.push(1);
            calls.push([
                Some(usize::from(i % 5 >= 2)),
                Some(usize::from(i % 5 < 2)),
                None,
            ]);
        }
        Deaths::new(vec!["a".into(), "b".into()], truth, calls, None).unwrap()
    }

    fn quick() -> Design {
        Design {
            se_target: 0.01,
            batch: 500,
            max_draws: 40_000,
            legacy_draws: 50,
            ..Design::default()
        }
    }

    fn realistic() -> Realistic {
        Realistic {
            kappa: 10.0,
            ..Realistic::new(vec![("a".into(), 0.7), ("b".into(), 0.3)], "hand")
        }
    }

    fn run(parts: Parts, threads: usize) -> ScoreResultV2 {
        score_v2(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &quick(),
            Some(&realistic()),
            1,
            None,
            parts,
            &Thresholds::default(),
            threads,
            None,
        )
        .unwrap()
    }

    /// Version 1's record inside a version 2 result is a version 1 run's, bit for bit
    ///.
    #[test]
    fn version1_unchanged() {
        let v2 = run(
            Parts {
                legacy: true,
                ..Parts::default()
            },
            0,
        );
        let v1 = score(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &quick(),
            1,
            None,
            true,
            0,
            None,
        )
        .unwrap();
        // Debug text: equal exactly when every number has the same bits (NaN, which version 1
        // gives for undefined scores, never equals itself).
        assert_eq!(
            format!("{:?}", v2.version1.as_ref().unwrap()),
            format!("{v1:?}")
        );
        let json: serde_json::Value = serde_json::from_str(&v2.to_json().unwrap()).unwrap();
        let json1: serde_json::Value = serde_json::from_str(&v1.to_json().unwrap()).unwrap();
        assert_eq!(json["ava-metrics/1"], json1);
        assert_eq!(json["metric_set"], "ava-metrics/2");
    }

    /// No value depends on what else was asked for, or on the thread count.
    #[test]
    fn parts_do_not_interact() {
        let all = run(Parts::default(), 0);
        let axes_only = run(Parts::from_names(&["axes"]).unwrap(), 1);
        assert!(axes_only.version1.is_none() && axes_only.realistic_curve.is_none());
        assert_eq!(all.axes, axes_only.axes);
        let own_only = run(Parts::from_names(&["own_mix", "sensitivity"]).unwrap(), 3);
        assert_eq!(all.own_mix, own_only.own_mix);
        assert_eq!(all.sensitivity, own_only.sensitivity);
        // P is version 1's JG(∞); R is the realistic curve's whole-population entry.
        let a = all.axes.as_ref().unwrap();
        let v1 = all.version1.as_ref().unwrap();
        assert_eq!(&a.p, v1.curve.at(Size::Whole).unwrap());
        assert_eq!(
            &a.r,
            all.realistic_curve
                .as_ref()
                .unwrap()
                .at(Size::Whole)
                .unwrap()
        );
    }

    /// The hand case through the whole call: I = 0.4, P near 1/3, R near 0.368, G-G-G.
    #[test]
    fn hand_case() {
        let r = run(Parts::default(), 0);
        let a = r.axes.as_ref().unwrap();
        assert!((a.i.value - 0.4).abs() < 1e-15);
        assert!(
            (a.p.gain - 1.0 / 3.0).abs() < 4.0 * a.p.se,
            "{} ± {}",
            a.p.gain,
            a.p.se
        );
        let exact_r = 1.0 - 0.070_463_852_055_072_88 / 0.111_554_211_978_063_3;
        assert!((a.r.gain - exact_r).abs() < 4.0 * a.r.se);
        assert_eq!(a.profile, "G-G-G");
        assert_eq!(a.grade, 5);
        let curve = r.realistic_curve.as_ref().unwrap();
        assert!((curve.scales[0].gain - 0.04 / 0.3).abs() < 1e-12);
        let own = r.own_mix.as_ref().unwrap();
        assert!((own.method - 0.1).abs() < 1e-14);
        assert_eq!(r.sensitivity.as_ref().unwrap().len(), 2);
        // The record: π₀'s label and checksum but not its values; the flags.
        let json: serde_json::Value = serde_json::from_str(&r.to_json().unwrap()).unwrap();
        assert_eq!(json["pi0"]["label"], "hand");
        assert_eq!(json["pi0"]["kappa"], 10.0);
        assert_eq!(json["pi0"]["is_standard"], false);
        assert!(json["pi0"].get("shares").is_none());
        assert!(!r.to_json().unwrap().contains("shares"));
        assert_eq!(
            json["parts"],
            serde_json::json!([
                "version1",
                "axes",
                "realistic_curve",
                "sensitivity",
                "own_mix"
            ])
        );
        assert!(r.flags().iter().any(|f| f.contains("not ava-metrics/2")));
        // The row: version 2's columns first, version 1's after, identifiers once.
        let row = r.headline_row();
        let keys: Vec<&str> = row.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(&keys[..6], &["method", "rule", "split", "seed", "I", "P"]);
        assert!(keys.contains(&"jg_mean") && keys.contains(&"jgr_inf"));
        assert_eq!(keys.iter().filter(|k| **k == "method").count(), 1);
        assert_eq!(keys.last(), Some(&"data_checksum"));
        let csv = rows_to_csv_v2(&[r.clone(), r.clone()]);
        assert_eq!(csv.lines().count(), 3);
        assert!(csv.contains("ava-metrics/2"));
    }

    #[test]
    fn version1_alone_needs_no_pi0() {
        let r = score_v2(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &quick(),
            None,
            1,
            None,
            Parts::from_names(&["version1"]).unwrap(),
            &Thresholds::default(),
            0,
            None,
        )
        .unwrap();
        assert!(r.centre.is_none() && r.axes.is_none());
        let json: serde_json::Value = serde_json::from_str(&r.to_json().unwrap()).unwrap();
        assert!(json.get("pi0").is_none());
    }

    #[test]
    fn refusals() {
        assert!(Parts::from_names(&["legacy"]).is_err());
        assert!(Parts::from_names(&["axes", "everything"]).is_err());
        assert!(Parts::from_names::<&str>(&[]).is_err());
        let no_pi0 = score_v2(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &quick(),
            None,
            1,
            None,
            Parts::default(),
            &Thresholds::default(),
            0,
            None,
        );
        assert!(no_pi0.is_err());
        let missing = Realistic::new(vec![("a".into(), 1.0)], "");
        let r = score_v2(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &quick(),
            Some(&missing),
            1,
            None,
            Parts::default(),
            &Thresholds::default(),
            0,
            None,
        );
        assert!(r.is_err());
    }

    /// Results summarised over splits: the summary of their axes.
    #[test]
    fn summary_of_results() {
        let results: Vec<ScoreResultV2> = (0..3)
            .map(|split| {
                score_v2(
                    &hand(),
                    Rule::Counted,
                    7,
                    "hand",
                    &quick(),
                    Some(&realistic()),
                    split,
                    None,
                    Parts::from_names(&["axes"]).unwrap(),
                    &Thresholds::default(),
                    0,
                    None,
                )
                .unwrap()
            })
            .collect();
        let s = summarise_results(&results, 0.25, 0.95, &Thresholds::default()).unwrap();
        assert_eq!(s.units, 3);
        assert!((s.i.value - 0.4).abs() < 1e-15);
        let v1_only = run(Parts::from_names(&["version1"]).unwrap(), 0);
        assert!(summarise_results(&[v1_only], 0.25, 0.95, &Thresholds::default()).is_err());
    }

    /// R against a given reference: the same method errors over the same populations, the
    /// reference's own denominators; recorded by label and checksum, never by value; flagged as
    /// not version 2's scores. P, I and version 1's record do not change.
    #[test]
    fn against_a_reference() {
        let standard = run(Parts::default(), 0);
        let given = Realistic {
            reference: Some(vec![("b".into(), 1.0), ("a".into(), 1.0)]),
            reference_label: "uniform".into(),
            ..realistic()
        };
        let r = score_v2(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &quick(),
            Some(&given),
            1,
            None,
            Parts::default(),
            &Thresholds::default(),
            0,
            None,
        )
        .unwrap();
        assert!(!given.is_standard() && realistic().reference.is_none());
        let (a, s) = (r.axes.as_ref().unwrap(), standard.axes.as_ref().unwrap());
        assert_eq!((&a.i, &a.p), (&s.i, &s.p));
        // The same populations, draw for draw; how many are drawn follows the precision target.
        let k = a.r.errors.len().min(s.r.errors.len());
        assert!(k > 0);
        assert_eq!(a.r.errors[..k], s.r.errors[..k]);
        let c = r.centre.as_ref().unwrap();
        let reference = r.reference.as_ref().unwrap();
        assert_eq!(reference.shares, [0.5, 0.5]);
        let exact = expected_error(&reference.shares, &c.shares, 10.0, Size::Whole).unwrap();
        assert!((a.r.reference - exact).abs() < 1e-15);
        assert!((a.r.gain - (1.0 - a.r.error / exact)).abs() < 1e-14);
        let one = &r.realistic_curve.as_ref().unwrap().scales[0];
        assert!((one.reference - 0.5).abs() < 1e-15);
        assert_eq!(
            format!("{:?}", r.version1),
            format!("{:?}", standard.version1)
        );
        let own = r.own_mix.as_ref().unwrap();
        assert!(own.reference.unwrap().abs() < 1e-15, "π_own is uniform");
        let json: serde_json::Value = serde_json::from_str(&r.to_json().unwrap()).unwrap();
        assert_eq!(json["reference"]["label"], "uniform");
        assert_eq!(json["reference"]["checksum"].as_str().unwrap().len(), 64);
        assert_eq!(json["pi0"]["is_standard"], false);
        assert!(!r.to_json().unwrap().contains("shares"));
        assert!(
            r.flags()
                .iter()
                .any(|f| f.contains("\"uniform\"") && f.contains("not ava-metrics/2"))
        );
        let row = r.headline_row();
        let keys: Vec<&str> = row.iter().map(|(k, _)| k.as_str()).collect();
        assert!(keys.contains(&"reference_label") && keys.contains(&"own_mix_reference"));
        // A standard result has none of it.
        let json: serde_json::Value = serde_json::from_str(&standard.to_json().unwrap()).unwrap();
        assert!(json.get("reference").is_none());
        assert!(!standard.to_json().unwrap().contains("\"reference\":{"));
        let keys: Vec<String> = standard
            .headline_row()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert!(!keys.iter().any(|k| k.contains("reference")));
        // A reference that misses a cause is refused.
        let bad = Realistic {
            reference: Some(vec![("a".into(), 1.0)]),
            ..realistic()
        };
        assert!(
            score_v2(
                &hand(),
                Rule::Counted,
                7,
                "hand",
                &quick(),
                Some(&bad),
                1,
                None,
                Parts::default(),
                &Thresholds::default(),
                0,
                None,
            )
            .is_err()
        );
    }

    /// The hand case with a design whose target the cap cannot reach.
    fn capped(split: u32) -> ScoreResultV2 {
        let design = Design {
            se_target: 1e-9,
            batch: 500,
            max_draws: 1000,
            legacy_draws: 50,
            ..Design::default()
        };
        score_v2(
            &hand(),
            Rule::Counted,
            7,
            "hand",
            &design,
            Some(&realistic()),
            split,
            None,
            Parts::default(),
            &Thresholds::default(),
            0,
            None,
        )
        .unwrap()
    }

    /// R stopped at the cap short of its precision target is marked wherever R is reported: its
    /// entry, the realistic curve and the spreads, the flags, the row, the JSON, and the summary
    /// over splits. P and version 1's curve, simulated the same way, are marked too.
    #[test]
    fn r_short_of_its_target_is_marked_everywhere() {
        let r = capped(1);
        let a = r.axes.as_ref().unwrap();
        for s in [&a.r, &a.p] {
            assert!(s.short_of_target && s.draws == 1000 && s.se > 1e-9);
        }
        let curve = r.realistic_curve.as_ref().unwrap();
        assert!(!curve.scales[0].short_of_target, "JG_R(1) is exact");
        assert!(curve.scales[1..].iter().all(|s| s.short_of_target));
        assert!(
            r.sensitivity
                .as_ref()
                .unwrap()
                .iter()
                .all(|s| s.scale.short_of_target)
        );
        let flags = r.flags();
        let flag = flags
            .iter()
            .find(|f| f.contains("stopped at the cap"))
            .unwrap();
        assert!(
            flag.starts_with(
                "R, P, JG_R(10), JG_R(100), JG_R(1000), R at kappa 10, R at kappa 100 stopped at \
                 the cap of draws (max_draws = 1000)"
            ),
            "{flag}"
        );
        let largest = [&a.r, &a.p]
            .into_iter()
            .chain(&curve.scales)
            .chain(r.sensitivity.as_ref().unwrap().iter().map(|s| &s.scale))
            .map(|s| s.se)
            .fold(0.0, f64::max);
        assert!(flag.contains(&format!("up to {largest:.4}")), "{flag}");
        let v1 = r.version1.as_ref().unwrap().flags();
        assert!(
            v1.iter()
                .any(|f| f.starts_with("JG(10), JG(100), JG(1000), JG(inf) stopped at the cap"))
        );
        // The row and the record.
        let row = r.headline_row();
        let cell = |k: &str| row.iter().find(|(c, _)| c == k).map(|(_, v)| v.clone());
        assert_eq!(cell("R_draws"), Some(Cell::Count(1000)));
        assert_eq!(cell("P_draws"), Some(Cell::Count(1000)));
        assert_eq!(cell("R_short_of_target"), Some(Cell::Flag(true)));
        assert_eq!(cell("P_short_of_target"), Some(Cell::Flag(true)));
        let csv = rows_to_csv_v2(std::slice::from_ref(&r));
        let header: Vec<&str> = csv.lines().next().unwrap().split(',').collect();
        let k = header
            .iter()
            .position(|h| *h == "R_short_of_target")
            .unwrap();
        assert_eq!(csv.lines().nth(1).unwrap().split(',').nth(k), Some("TRUE"));
        let json: serde_json::Value = serde_json::from_str(&r.to_json().unwrap()).unwrap();
        assert_eq!(json["axes"]["r"]["short_of_target"], true);
        assert_eq!(json["axes"]["r"]["draws"], 1000);
        assert_eq!(json["sensitivity"][0]["scale"]["short_of_target"], true);
        // Across splits: how many splits fell short, the largest standard error, the draws.
        let results: Vec<ScoreResultV2> = (0..3).map(capped).collect();
        let s = summarise_results(&results, 0.25, 0.95, &Thresholds::default()).unwrap();
        let mc = s.r.monte_carlo.as_ref().unwrap();
        assert_eq!((mc.short_of_target, mc.draws_max), (3, 1000));
        let se_max = results
            .iter()
            .map(|x| x.axes.as_ref().unwrap().r.se)
            .fold(0.0, f64::max);
        assert_eq!(mc.se_max, se_max);
        assert_eq!(s.p.monte_carlo.as_ref().unwrap().short_of_target, 3);
        assert_eq!(
            s.i.monte_carlo,
            Some(MonteCarlo {
                short_of_target: 0,
                se_max: 0.0,
                draws_max: 0
            })
        );
        assert!(s.flags.contains(&format!(
            "R stopped at the cap of draws with the Monte Carlo standard error above its target \
             in 3 of 3 splits (up to {se_max:.4}): raise max_draws for more precise scores"
        )));
        assert!(
            s.flags
                .iter()
                .any(|f| f.starts_with("P stopped at the cap"))
        );
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["r"]["monte_carlo"]["short_of_target"], 3);
        // A summary of values alone has no standard errors to report.
        let axes: Vec<Axes> = results.iter().map(|x| x.axes_values().unwrap()).collect();
        let bare = summarise(&axes, 0.25, 0.95, &Thresholds::default()).unwrap();
        assert!(bare.r.monte_carlo.is_none() && !bare.flags.iter().any(|f| f.contains("cap")));
        assert!(
            serde_json::to_value(&bare).unwrap()["r"]
                .get("monte_carlo")
                .is_none()
        );
        assert_eq!((bare.r.value, bare.s), (s.r.value, s.s));
    }

    /// R that reaches its target is not marked, and no flag is raised.
    #[test]
    fn r_that_reaches_its_target_is_not_marked() {
        let r = run(Parts::default(), 0);
        let a = r.axes.as_ref().unwrap();
        assert!(!a.r.short_of_target && a.r.se <= quick().se_target);
        assert!(!r.flags().iter().any(|f| f.contains("stopped at the cap")));
        let row = r.headline_row();
        assert!(row.contains(&("R_short_of_target".into(), Cell::Flag(false))));
        let s = summarise_results(&[r.clone(), r], 0.25, 0.95, &Thresholds::default()).unwrap();
        assert_eq!(s.r.monte_carlo.as_ref().unwrap().short_of_target, 0);
        assert!(!s.flags.iter().any(|f| f.contains("stopped at the cap")));
    }

    /// A joint method at version 2's precision target (0.002): with the default cap of 1,000 runs
    /// R stops short of the target and is marked; with `joint_max_draws` raised, the same draws
    /// continue until the target is met. Both designs are version 1's, so both are standard.
    #[test]
    fn raising_the_cap_lets_r_reach_its_target() {
        let d = hand();
        let calls = d.calls().to_vec();
        let mut method = |idx: &[usize]| -> Result<Vec<f64>> {
            let mut csmf = vec![0.0; 2];
            for &i in idx {
                if let Some(c) = calls[i][0] {
                    csmf[c] += 1.0 / idx.len() as f64;
                }
            }
            Ok(csmf)
        };
        let mut r_with = |design: &Design| {
            let result = score_v2(
                &d,
                Rule::Joint,
                7,
                "hand",
                design,
                Some(&realistic()),
                1,
                Some(&mut method),
                Parts::from_names(&["axes"]).unwrap(),
                &Thresholds::default(),
                0,
                None,
            )
            .unwrap();
            (result.axes.clone().unwrap().r, result.flags())
        };
        let default = Design::default();
        let raised = Design {
            joint_max_draws: 400_000,
            ..Design::default()
        };
        assert!(default.is_standard() && raised.is_standard());
        let (short, short_flags) = r_with(&default);
        assert!(short.short_of_target && short.draws == 1000 && short.se > 0.002);
        assert!(short_flags.iter().any(|f| {
            f.starts_with("R, P stopped at the cap of draws (joint_max_draws = 1000)")
                && f.ends_with("raise joint_max_draws for more precise scores")
        }));
        let (precise, precise_flags) = r_with(&raised);
        assert!(!precise.short_of_target && precise.se <= 0.002);
        assert!(
            precise.draws > 1000 && precise.draws < 400_000,
            "{}",
            precise.draws
        );
        assert_eq!(short.errors[..], precise.errors[..1000]);
        assert!(!precise_flags.iter().any(|f| f.starts_with("R")));
    }
}
