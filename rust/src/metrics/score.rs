//! Scoring a method on one test split by version 1 of AVA's metric set, in one call. The result
//! holds the headline, the curve, the diagnostics and the legacy metrics, with what is needed to
//! reproduce them.

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

use super::deaths::Deaths;
use super::design::{Design, METRIC_SET, Size};
use super::diagnostics::{
    HomeComposition, QuantityAllocation, home_composition, quantity_allocation,
};
use super::error::{MetricsError, Result};
use super::individual::{information_gain, mean_ccc, rr3, sca};
use super::joint::{CsmfOf, Curve, Rule, joint_gain_on, short_of_target_flag};
use super::parallel::{KeepGoing, Workers};
use super::population::{
    Indeterminate, LegacyCsmfAccuracy, legacy_csmf_accuracy_on, relative_error_gain_on,
};
use super::reference::uniform_error;
use super::special::mean;

/// Information gain is flagged when more than this proportion of deaths give their true cause
/// probability 0, since the score then mostly reflects its floor ε.
pub const ZERO_PROBABILITY_FLAG: f64 = 0.05;

/// The package that computed a result, recorded with it.
pub const PACKAGE: &str = "applyverbalautopsy";

/// The package's version, recorded with each result.
pub const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// One cell of a headline row.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cell {
    /// A name or label.
    Text(String),
    /// A whole number.
    Count(u64),
    /// A number (NaN when not available).
    Number(f64),
    /// Yes or no, written `TRUE` or `FALSE` in CSV, which R, pandas and spreadsheets read as
    /// logical.
    Flag(bool),
}

impl From<Size> for Cell {
    fn from(m: Size) -> Cell {
        match m {
            Size::Deaths(m) => Cell::Count(m),
            Size::Whole => Cell::Text("inf".into()),
        }
    }
}

/// Pairs written as a JSON object, in their order.
#[derive(Debug, Clone, PartialEq)]
pub struct Ordered<V>(pub Vec<(String, V)>);

impl<V: Serialize> Serialize for Ordered<V> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// The headline scores.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Headline {
    /// Mean joint gain over the scales: the number by which methods are ranked.
    pub jg_mean: f64,
    /// The lowest joint gain over the scales.
    pub jg_min: f64,
    /// The scale at which it falls.
    pub jg_min_at: Size,
    /// Standardised chance-corrected accuracy, top 1. It equals JG(1).
    pub sca1: f64,
    /// Standardised chance-corrected accuracy, top 2.
    pub sca2: f64,
    /// Standardised chance-corrected accuracy, top 3.
    pub sca3: f64,
    /// Rank-weighted credit.
    pub rr3: f64,
    /// Information gain (NaN without probabilities).
    pub information_gain: f64,
    /// The mean joint gain of the uniform answer over the method's whole cause list: the
    /// handicap from causes with no test deaths (0 when every cause has some).
    pub handicap: f64,
}

/// The indeterminate fraction, measured three ways.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IndeterminateShare {
    /// The proportion of deaths with no top call.
    pub calls: f64,
    /// The mean probability given to no cause (NaN without probabilities).
    pub mass: f64,
    /// The proportion of deaths whose true cause got probability 0 (NaN without probabilities).
    pub true_cause_zero_probability: f64,
}

/// The diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diagnostics {
    /// The split of top-1 errors into quantity and allocation.
    pub quantity_allocation: QuantityAllocation,
    /// The method's home composition under the counted rule, the CSMF at which the method's
    /// errors cancel.
    pub home_composition: HomeComposition,
    /// The handicap at each scale.
    pub handicap_curve: Ordered<f64>,
    /// The counted curve, when the declared rule is not counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counted_curve: Option<Curve>,
    /// The relative-error gain, for per-death rules.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative_error_gain: Option<f64>,
}

/// The legacy metrics, as published, for comparison with published results only.
#[derive(Debug, Clone, PartialEq)]
pub struct Legacy {
    /// Murray et al.'s mean CCC, top 1.
    pub mean_ccc1: f64,
    /// Murray et al.'s mean CCC, top 3.
    pub mean_ccc3: f64,
    /// The legacy CSMF accuracy, for per-death rules.
    pub csmf_accuracy: Option<LegacyCsmfAccuracy>,
}

/// Written flat, as `mean_ccc1`, `mean_ccc3`, `csmf_accuracy_median`, `csmf_accuracy_mean`,
/// `csmf_accuracy_indeterminate`, `flaxman`, `chance_csmf_accuracy`, `chance_corrected_exact`
/// (the draws are left out).
impl Serialize for Legacy {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;
        map.serialize_entry("mean_ccc1", &self.mean_ccc1)?;
        map.serialize_entry("mean_ccc3", &self.mean_ccc3)?;
        if let Some(a) = &self.csmf_accuracy {
            map.serialize_entry("csmf_accuracy_median", &a.median)?;
            map.serialize_entry("csmf_accuracy_mean", &a.mean)?;
            map.serialize_entry("csmf_accuracy_indeterminate", &a.indeterminate)?;
            map.serialize_entry("flaxman", &a.flaxman)?;
            map.serialize_entry("chance_csmf_accuracy", &a.chance_exact)?;
            map.serialize_entry("chance_corrected_exact", &a.chance_corrected_exact)?;
        }
        map.end()
    }
}

/// Everything one scoring run produced.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreResult {
    /// The method's name.
    pub method: String,
    /// Its declared CSMF rule.
    pub rule: Rule,
    /// The seed.
    pub seed: u64,
    /// The split.
    pub split: u32,
    /// The design.
    pub design: Design,
    /// SHA-256 of the cause list and every input.
    pub checksum: String,
    /// J, the number of causes on the method's list.
    pub causes: usize,
    /// J', the number of causes with test deaths.
    pub causes_in_play: usize,
    /// n, the number of test deaths.
    pub deaths: usize,
    /// The number of test deaths of each cause with test deaths.
    pub deaths_by_cause: Ordered<u64>,
    /// The headline.
    pub headline: Headline,
    /// The curve under the declared rule.
    pub curve: Curve,
    /// The indeterminate fraction.
    pub indeterminate: IndeterminateShare,
    /// The diagnostics.
    pub diagnostics: Diagnostics,
    /// The legacy metrics (`None` when not asked for).
    pub legacy: Option<Legacy>,
}

impl ScoreResult {
    /// Warnings to read beside the scores: causes without test deaths, true causes given
    /// probability 0, a design that is not version 1's, and the scales of the curve whose draws
    /// stopped at the cap short of the precision target
    /// ([`Scale::short_of_target`](super::Scale::short_of_target)).
    pub fn flags(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.causes_in_play < self.causes {
            out.push(format!(
                "only {} of {} causes have test deaths: the uniform answer over all {} scores \
                 {:.3} in mean joint gain (the handicap from absent causes)",
                self.causes_in_play, self.causes, self.causes, self.headline.handicap
            ));
        }
        let zero = self.indeterminate.true_cause_zero_probability;
        if zero > ZERO_PROBABILITY_FLAG {
            out.push(format!(
                "{:.0}% of deaths give their true cause probability 0: information gain mostly \
                 reflects its floor (epsilon = {})",
                100.0 * zero,
                self.design.epsilon
            ));
        }
        if !self.design.is_standard() {
            out.push("the design is not version 1's: these are not ava-metrics/1 scores".into());
        }
        out.extend(short_of_target_flag(
            self.curve
                .scales
                .iter()
                .map(|s| (format!("JG({})", s.m), s)),
            self.rule,
            &self.design,
        ));
        out
    }

    /// The result as JSON: everything except per-draw values. Values that are not numbers (NaN)
    /// are written as `null`.
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| MetricsError::Value {
            what: "the result".into(),
            reason: e.to_string(),
        })
    }

    /// One flat row of the identifiers, the headline, the curve, the indeterminate fraction, the
    /// legacy numbers, the sizes, the metric set and the checksum.
    pub fn headline_row(&self) -> Vec<(String, Cell)> {
        use Cell::{Count, Number, Text};
        let json = |x: f64| Number(x);
        let mut row: Vec<(String, Cell)> = vec![
            ("method".into(), Text(self.method.clone())),
            ("rule".into(), Text(self.rule.name().into())),
            ("split".into(), Count(u64::from(self.split))),
            ("seed".into(), Count(self.seed)),
        ];
        let mut put = |k: &str, v: Cell| row.push((k.to_owned(), v));
        let h = &self.headline;
        put("jg_mean", json(h.jg_mean));
        put("jg_min", json(h.jg_min));
        put("jg_min_at", Cell::from(h.jg_min_at));
        put("sca1", json(h.sca1));
        put("sca2", json(h.sca2));
        put("sca3", json(h.sca3));
        put("rr3", json(h.rr3));
        put("information_gain", json(h.information_gain));
        put("handicap", json(h.handicap));
        for s in &self.curve.scales {
            put(&format!("jg_{}", s.m), json(s.gain));
        }
        let ind = &self.indeterminate;
        put("indeterminate_calls", json(ind.calls));
        put("indeterminate_mass", json(ind.mass));
        put(
            "indeterminate_true_cause_zero_probability",
            json(ind.true_cause_zero_probability),
        );
        if let Some(l) = &self.legacy {
            put("mean_ccc1", json(l.mean_ccc1));
            put("mean_ccc3", json(l.mean_ccc3));
            if let Some(a) = &l.csmf_accuracy {
                put("csmf_accuracy_median", json(a.median));
                put("csmf_accuracy_mean", json(a.mean));
                put(
                    "csmf_accuracy_indeterminate",
                    Text(match a.indeterminate {
                        Indeterminate::Redistribute => "redistribute".into(),
                        Indeterminate::Error => "error".into(),
                    }),
                );
                put("flaxman", json(a.flaxman));
                put("chance_csmf_accuracy", json(a.chance_exact));
                put("chance_corrected_exact", json(a.chance_corrected_exact));
            }
        }
        row.push(("causes".into(), Count(self.causes as u64)));
        row.push(("causes_in_play".into(), Count(self.causes_in_play as u64)));
        row.push(("deaths".into(), Count(self.deaths as u64)));
        row.push(("metric_set".into(), Text(METRIC_SET.into())));
        row.push(("data_checksum".into(), Text(self.checksum.clone())));
        row
    }
}

impl Serialize for ScoreResult {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;
        map.serialize_entry("metric_set", METRIC_SET)?;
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
        map.serialize_entry("deaths_by_cause", &self.deaths_by_cause)?;
        map.serialize_entry("flags", &self.flags())?;
        map.serialize_entry("headline", &self.headline)?;
        map.serialize_entry("curve", &self.curve)?;
        map.serialize_entry("indeterminate", &self.indeterminate)?;
        map.serialize_entry("diagnostics", &self.diagnostics)?;
        match &self.legacy {
            Some(l) => map.serialize_entry("legacy", l)?,
            None => map.serialize_entry("legacy", &Ordered::<f64>(Vec::new()))?,
        }
        map.end()
    }
}

/// The headline rows of several results as CSV text (RFC 4180 quoting), with the first row's
/// columns.
pub fn rows_to_csv(results: &[ScoreResult]) -> String {
    let rows: Vec<_> = results.iter().map(ScoreResult::headline_row).collect();
    csv_of(&rows)
}

/// Rows as CSV text (RFC 4180 quoting), with the first row's columns.
pub(crate) fn csv_of(rows: &[Vec<(String, Cell)>]) -> String {
    let Some(first) = rows.first() else {
        return String::new();
    };
    let quote = |s: &str| {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_owned()
        }
    };
    let cell = |v: Option<&Cell>| match v {
        None => String::new(),
        Some(Cell::Text(s)) => quote(s),
        Some(Cell::Count(n)) => n.to_string(),
        // A value that is not a number is left empty (NA in R, NaN in pandas).
        Some(Cell::Number(x)) if x.is_nan() => String::new(),
        Some(Cell::Number(x)) => format!("{x:?}"),
        Some(Cell::Flag(b)) => (if *b { "TRUE" } else { "FALSE" }).to_owned(),
    };
    let mut out = String::new();
    let header: Vec<String> = first.iter().map(|(k, _)| quote(k)).collect();
    out.push_str(&header.join(","));
    out.push_str("\r\n");
    for row in rows {
        let cells: Vec<String> = first
            .iter()
            .map(|(k, _)| cell(row.iter().find(|(rk, _)| rk == k).map(|(_, v)| v)))
            .collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Scores one method on one test split by version 1 of AVA's metric set.
///
/// `rule` is the method's declared CSMF rule; a joint method also gives `csmf_of`. Methods scored
/// with the same `seed` and `split` share their simulated populations, so their differences
/// carry little simulation noise. With `legacy` true, the legacy metrics are computed too.
///
/// `threads` is how many threads simulate the draws: 0 for every core, 1 for the calling thread
/// alone, and n for a pool of n threads made once for the whole call. The result does not depend
/// on it and does not record it. A joint method is always run on the calling thread.
///
/// `keep_going` is asked on the calling thread before each batch of draws, in every part of the
/// call. When it answers `false`, the call returns [`MetricsError::Interrupted`] and no result.
/// With `None` the call never stops. The result does not depend on it.
#[allow(clippy::too_many_arguments)]
pub fn score(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    method: &str,
    design: &Design,
    split: u32,
    csmf_of: Option<&mut CsmfOf<'_>>,
    legacy: bool,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<ScoreResult> {
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    let workers = Workers::new(threads, keep_going)?;
    score_on(
        d, rule, seed, method, design, split, csmf_of, legacy, &workers,
    )
}

/// [`score`] on workers already made.
#[allow(clippy::too_many_arguments)]
pub(crate) fn score_on(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    method: &str,
    design: &Design,
    split: u32,
    csmf_of: Option<&mut CsmfOf<'_>>,
    legacy: bool,
    workers: &Workers<'_, '_>,
) -> Result<ScoreResult> {
    let play = d.in_play();
    if play.len() < 2 {
        return Err(MetricsError::TooFewCauses {
            in_play: play.len(),
        });
    }
    let curve = joint_gain_on(d, rule, seed, design, split, csmf_of, workers)?;
    // The uniform answer over the method's whole cause list, scored at the curve's scales
    // against the same reference. 0 when every cause has test deaths.
    let mut handicap = Vec::with_capacity(curve.scales.len());
    for s in &curve.scales {
        let size = match (s.size, s.m) {
            (Some(n), _) => Size::Deaths(n),
            (None, m) => m,
        };
        let u = uniform_error(play.len(), d.j(), size)?;
        handicap.push((s.m.to_string(), 1.0 - u / s.reference));
    }
    let handicap_mean = mean(&handicap.iter().map(|h| h.1).collect::<Vec<_>>());
    let (is, zero) = information_gain(d, design.epsilon)?;
    let headline = Headline {
        jg_mean: curve.mean(),
        jg_min: curve.min(),
        jg_min_at: curve.argmin(),
        sca1: sca(d, 1, None)?,
        sca2: sca(d, 2, None)?,
        sca3: sca(d, 3, None)?,
        rr3: rr3(d)?,
        information_gain: is,
        handicap: handicap_mean,
    };
    let n = d.n() as f64;
    let indeterminate = IndeterminateShare {
        calls: d.calls().iter().filter(|c| c[0].is_none()).count() as f64 / n,
        mass: match d.probs() {
            None => f64::NAN,
            Some(p) => {
                p.chunks(d.j())
                    .map(|row| (1.0 - row.iter().sum::<f64>()).max(0.0))
                    .sum::<f64>()
                    / n
            }
        },
        true_cause_zero_probability: zero,
    };
    let diagnostics = Diagnostics {
        quantity_allocation: quantity_allocation(d),
        home_composition: home_composition(d, Rule::Counted)?,
        handicap_curve: Ordered(handicap),
        counted_curve: if rule == Rule::Counted {
            None
        } else {
            Some(joint_gain_on(
                d,
                Rule::Counted,
                seed,
                design,
                split,
                None,
                workers,
            )?)
        },
        relative_error_gain: if rule == Rule::Joint {
            None
        } else {
            Some(relative_error_gain_on(
                d, rule, seed, design, split, workers,
            )?)
        },
    };
    let legacy = if legacy {
        Some(Legacy {
            mean_ccc1: mean_ccc(d, 1)?,
            mean_ccc3: mean_ccc(d, 3)?,
            csmf_accuracy: if rule == Rule::Joint {
                None
            } else {
                Some(legacy_csmf_accuracy_on(
                    d,
                    rule,
                    seed,
                    design,
                    split,
                    Indeterminate::Redistribute,
                    workers,
                )?)
            },
        })
    } else {
        None
    };
    let mut counts = vec![0u64; d.j()];
    for &t in d.truth() {
        counts[t] += 1;
    }
    Ok(ScoreResult {
        method: method.to_owned(),
        rule,
        seed,
        split,
        design: design.clone(),
        checksum: d.checksum(),
        causes: d.j(),
        causes_in_play: play.len(),
        deaths: d.n(),
        deaths_by_cause: Ordered(
            play.iter()
                .map(|&j| (d.causes()[j].clone(), counts[j]))
                .collect(),
        ),
        headline,
        curve,
        indeterminate,
        diagnostics,
        legacy,
    })
}

#[cfg(test)]
mod tests {
    use super::super::deaths::Calls;
    use super::*;

    fn deaths(j: usize) -> Deaths {
        let causes: Vec<String> = (0..j).map(|k| format!("c{k}")).collect();
        let truth: Vec<usize> = (0..60).map(|i| i % 3).collect();
        let calls: Vec<Calls> = (0..60)
            .map(|i| {
                [
                    Some(if i % 5 == 0 { (i + 1) % 3 } else { i % 3 }),
                    None,
                    None,
                ]
            })
            .collect();
        Deaths::new(causes, truth, calls, None).unwrap()
    }

    fn quick() -> Design {
        Design {
            se_target: 0.02,
            batch: 200,
            max_draws: 2000,
            legacy_draws: 50,
            ..Design::default()
        }
    }

    #[test]
    fn scores_and_records() {
        let d = deaths(3);
        let r = score(
            &d,
            Rule::Counted,
            1,
            "test",
            &quick(),
            0,
            None,
            true,
            0,
            None,
        )
        .unwrap();
        assert!((r.headline.sca1 - r.curve.at(Size::Deaths(1)).unwrap().gain).abs() < 1e-15);
        assert!(r.headline.handicap.abs() < 1e-12);
        assert!(r.headline.information_gain.is_nan());
        let json = r.to_json().unwrap();
        for key in [
            "\"metric_set\":\"ava-metrics/1\"",
            "\"package\":\"applyverbalautopsy\"",
            "\"jg_min_at\":",
            "\"handicap_curve\":{\"1\":",
            "\"csmf_accuracy_indeterminate\":\"redistribute\"",
            "\"information_gain\":null",
        ] {
            assert!(json.contains(key), "{key} not in {json}");
        }
        // The design here is not version 1's (its Monte Carlo target is coarser).
        assert_eq!(r.flags().len(), 1);
        let csv = rows_to_csv(&[r.clone(), r]);
        assert_eq!(csv.lines().count(), 3);
        assert!(csv.starts_with("method,rule,split,seed,jg_mean,"));
    }

    #[test]
    fn absent_causes_are_flagged_with_the_handicap() {
        let d = deaths(5);
        let r = score(
            &d,
            Rule::Counted,
            1,
            "test",
            &quick(),
            0,
            None,
            false,
            0,
            None,
        )
        .unwrap();
        assert!(r.headline.handicap < 0.0);
        assert!(r.flags()[0].starts_with("only 3 of 5 causes have test deaths"));
        assert!(r.legacy.is_none());
    }

    /// A whole result, legacy metrics included, is the same byte for byte with every number of
    /// threads, and records none of them.
    #[test]
    fn results_do_not_depend_on_threads() {
        let d = deaths(4);
        let json = |threads| {
            score(
                &d,
                Rule::Counted,
                7,
                "t",
                &quick(),
                3,
                None,
                true,
                threads,
                None,
            )
            .unwrap()
            .to_json()
            .unwrap()
        };
        let one = json(1);
        for threads in [2, 3, 0] {
            assert_eq!(json(threads), one, "threads = {threads}");
        }
        assert!(!one.contains("thread"));

        let design = quick();
        let relative = |threads| {
            super::super::population::relative_error_gain(
                &d,
                Rule::Counted,
                7,
                &design,
                3,
                threads,
                None,
            )
            .unwrap()
        };
        let legacy = |threads| {
            super::super::population::legacy_csmf_accuracy(
                &d,
                Rule::Counted,
                7,
                &design,
                3,
                Indeterminate::Error,
                threads,
                None,
            )
            .unwrap()
        };
        let chance = |threads| {
            super::super::reference::chance_csmf_accuracy(3, 5000, 7, threads, None).unwrap()
        };
        for threads in [2, 3, 0] {
            assert_eq!(relative(threads).to_bits(), relative(1).to_bits());
            assert_eq!(legacy(threads), legacy(1));
            assert_eq!(chance(threads).to_bits(), chance(1).to_bits());
        }
    }

    /// A check that always says go on changes no result, byte for byte, with any number of
    /// threads. A stop at any one of a call's checks ends it with `Interrupted` and no result.
    #[test]
    fn a_check_changes_no_result_and_a_stop_ends_the_call() {
        let d = deaths(4);
        let run = |threads, keep_going: Option<&mut KeepGoing<'_>>| {
            score(
                &d,
                Rule::Counted,
                7,
                "t",
                &quick(),
                3,
                None,
                false,
                threads,
                keep_going,
            )
        };
        let plain = run(1, None).unwrap().to_json().unwrap();
        let mut asks = 0usize;
        for threads in [1, 2, 0] {
            asks = 0;
            let mut keep_going = || {
                asks += 1;
                true
            };
            let checked = run(threads, Some(&mut keep_going)).unwrap();
            assert_eq!(checked.to_json().unwrap(), plain, "threads = {threads}");
        }
        assert!(asks > 4, "asked {asks} times");
        // Stopping at the k-th ask, for every k the call has: no result. One more is never asked.
        for stop_at in 1..=asks + 1 {
            let mut asked = 0usize;
            let mut keep_going = || {
                asked += 1;
                asked < stop_at
            };
            let r = run(3, Some(&mut keep_going));
            if stop_at <= asks {
                assert_eq!(
                    r.err(),
                    Some(MetricsError::Interrupted),
                    "stop at {stop_at}"
                );
                assert_eq!(asked, stop_at);
            } else {
                assert!(r.is_ok());
                assert_eq!(asked, asks);
            }
        }
    }

    /// The fixed-count simulations ask between chunks: the same values with a check, and no
    /// result once it says stop, whatever the number of threads.
    #[test]
    fn the_fixed_count_simulations_stop_between_chunks() {
        use super::super::population::{legacy_csmf_accuracy, relative_error_gain};
        use super::super::reference::chance_csmf_accuracy;
        // Twelve causes in play: J'^2 = 144 products a composition, so relative-error gain's
        // 20,000 compositions come in two chunks. The chance level of 1,000 causes: 3,000
        // compositions in chunks of 2,000.
        let causes: Vec<String> = (0..12).map(|k| format!("c{k}")).collect();
        let truth: Vec<usize> = (0..120).map(|i| i % 12).collect();
        let calls: Vec<Calls> = (0..120)
            .map(|i| {
                [
                    Some(if i % 4 == 0 { (i + 1) % 12 } else { i % 12 }),
                    None,
                    None,
                ]
            })
            .collect();
        let d = Deaths::new(causes, truth, calls, None).unwrap();
        let design = quick();
        for threads in [1, 3, 0] {
            let counting = |asked: &mut usize, stop_at: usize| {
                *asked += 1;
                *asked < stop_at
            };

            let relative = |keep_going: Option<&mut KeepGoing<'_>>| {
                relative_error_gain(&d, Rule::Counted, 7, &design, 3, threads, keep_going)
            };
            let mut asked = 0;
            let mut go = || counting(&mut asked, usize::MAX);
            let checked = relative(Some(&mut go)).unwrap();
            assert_eq!(checked.to_bits(), relative(None).unwrap().to_bits());
            assert_eq!(asked, 2);
            let mut asked = 0;
            let mut stop = || counting(&mut asked, 2);
            assert_eq!(relative(Some(&mut stop)), Err(MetricsError::Interrupted));

            let chance = |keep_going: Option<&mut KeepGoing<'_>>| {
                chance_csmf_accuracy(1000, 3000, 7, threads, keep_going)
            };
            let mut asked = 0;
            let mut go = || counting(&mut asked, usize::MAX);
            let checked = chance(Some(&mut go)).unwrap();
            assert_eq!(checked.to_bits(), chance(None).unwrap().to_bits());
            assert_eq!(asked, 2);
            let mut asked = 0;
            let mut stop = || counting(&mut asked, 2);
            assert_eq!(chance(Some(&mut stop)), Err(MetricsError::Interrupted));

            let legacy = |keep_going: Option<&mut KeepGoing<'_>>| {
                legacy_csmf_accuracy(
                    &d,
                    Rule::Counted,
                    7,
                    &design,
                    3,
                    Indeterminate::Error,
                    threads,
                    keep_going,
                )
            };
            let mut go = || true;
            assert_eq!(legacy(Some(&mut go)).unwrap(), legacy(None).unwrap());
            let mut stop = || false;
            assert_eq!(legacy(Some(&mut stop)), Err(MetricsError::Interrupted));
        }
    }

    /// A joint method runs on the calling thread, however many threads simulate the rest.
    #[test]
    fn a_joint_method_runs_on_the_calling_thread() {
        let d = deaths(3);
        let truth = d.truth().to_vec();
        let calling = std::thread::current().id();
        let mut elsewhere = 0usize;
        let mut method = |idx: &[usize]| -> Result<Vec<f64>> {
            if std::thread::current().id() != calling {
                elsewhere += 1;
            }
            let mut csmf = vec![0.0; 3];
            for &i in idx {
                csmf[truth[i]] += 1.0 / idx.len() as f64;
            }
            Ok(csmf)
        };
        let design = Design {
            joint_batch: 10,
            joint_max_draws: 20,
            ..quick()
        };
        score(
            &d,
            Rule::Joint,
            1,
            "joint",
            &design,
            0,
            Some(&mut method),
            false,
            3,
            None,
        )
        .unwrap();
        assert_eq!(elsewhere, 0);
    }
}
