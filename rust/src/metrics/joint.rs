//! Joint gain: how close a method's CSMF comes to the true CSMF in populations of m deaths,
//! measured against the best answer that uses no information about the deaths, at every scale
//! from one death to the whole population.
//!
//! One draw at scale m goes as follows. A CSMF π is drawn from Dirichlet(1) over the causes with
//! test deaths. Each of m deaths gets a reference cause drawn from π, and a test death of that
//! cause is drawn with replacement. The method's CSMF for these deaths is formed by its declared
//! rule. The error is the total variation distance (TVD) of that CSMF from the true CSMF of
//! those deaths, over the J causes plus the indeterminate fraction (whose true value is 0).
//!
//! JG(m) = 1 − E\[error\] / E\[reference error\], a ratio of means. The reference error is exact.
//! JG(1) is exact and equals SCA₁. For methods that give each death its own output, the whole
//! population needs drawn CSMFs π but no drawn deaths.
//!
//! The draws of a batch run on the threads the caller asks for (`threads`, with the feature
//! `parallel`). A joint method is the exception: it is run on one population at a time on the
//! calling thread. The caller's check (`keep_going`) is asked before each batch.

use std::fmt;

use serde::{Serialize, Serializer};

use super::deaths::Deaths;
use super::design::{Design, Size};
use super::dist::{categorical_cumulative, dirichlet, flat_dirichlet, position};
use super::error::{MetricsError, Result};
use super::parallel::{KeepGoing, Workers};
use super::realistic::{best_constant_exact, expected_error};
use super::reference::reference_error;
use super::rng::{Purpose, Stream, StreamKey};
use super::special::{fsum, mean};

/// How a method makes its CSMF from a set of deaths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    /// The fraction of deaths whose top cause is each cause.
    Counted,
    /// The mean of the per-death probabilities.
    Summed,
    /// The method estimates the CSMF of the set jointly (it is run on every simulated
    /// population).
    Joint,
}

impl Rule {
    /// The rule's name: "counted", "summed" or "joint".
    pub fn name(self) -> &'static str {
        match self {
            Rule::Counted => "counted",
            Rule::Summed => "summed",
            Rule::Joint => "joint",
        }
    }

    /// Reads a rule from its name.
    pub fn from_name(name: &str) -> Result<Rule> {
        match name {
            "counted" => Ok(Rule::Counted),
            "summed" => Ok(Rule::Summed),
            "joint" => Ok(Rule::Joint),
            _ => Err(MetricsError::Rule(format!(
                "rule must be one of (\"counted\", \"summed\", \"joint\") (got {name:?})"
            ))),
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for Rule {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

/// A joint method. Given the positions of a set of deaths, it returns their CSMF over the J
/// causes (the rest being indeterminate), or over the J causes and the indeterminate fraction.
pub type CsmfOf<'a> = dyn FnMut(&[usize]) -> Result<Vec<f64>> + 'a;

/// Each death's contribution to a CSMF, n × (J + 1) row by row: the J causes, then the
/// indeterminate fraction.
///
/// Under the counted rule a death contributes its top cause, or the indeterminate slot when it
/// has none. Under the summed rule it contributes its probabilities, with the rest
/// indeterminate.
pub fn outputs(d: &Deaths, rule: Rule) -> Result<Vec<f64>> {
    let (n, j) = (d.n(), d.j());
    let w = j + 1;
    let mut out = vec![0.0; n * w];
    match rule {
        Rule::Counted => {
            for (i, c) in d.calls().iter().enumerate() {
                out[i * w + c[0].unwrap_or(j)] = 1.0;
            }
        }
        Rule::Summed => {
            let probs = d.probs().ok_or_else(|| {
                MetricsError::Rule("the summed rule needs per-death probabilities".into())
            })?;
            for i in 0..n {
                let row = &probs[i * j..(i + 1) * j];
                out[i * w..i * w + j].copy_from_slice(row);
                out[i * w + j] = (1.0 - row.iter().sum::<f64>()).max(0.0);
            }
        }
        Rule::Joint => {
            return Err(MetricsError::Rule(
                "per-death outputs exist for the counted and summed rules, not \"joint\"".into(),
            ));
        }
    }
    Ok(out)
}

/// Total variation distance between two CSMFs of the same length.
pub fn tvd(a: &[f64], b: &[f64]) -> f64 {
    0.5 * a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>()
}

/// Checks a joint method's CSMF and adds the indeterminate fraction if it was left out.
pub(crate) fn as_csmf(mut v: Vec<f64>, j: usize) -> Result<Vec<f64>> {
    if v.len() == j {
        let rest = (1.0 - v.iter().sum::<f64>()).max(0.0);
        v.push(rest);
    }
    let ok = v.len() == j + 1
        && v.iter().all(|x| x.is_finite() && *x >= 0.0)
        && v.iter().sum::<f64>() <= 1.0 + 1e-9;
    if !ok {
        return Err(MetricsError::Method(format!(
            "a CSMF has J = {j} fractions (or J + 1 with the indeterminate fraction), each >= 0, \
             summing to at most 1"
        )));
    }
    Ok(v)
}

/// Joint gain at one scale.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scale {
    /// The scale.
    pub m: Size,
    /// JG(m).
    pub gain: f64,
    /// Its Monte Carlo standard error (0 when exact).
    pub se: f64,
    /// The number of simulated populations (0 when exact).
    pub draws: usize,
    /// Whether the draws stopped at the cap ([`Design::max_draws`], or
    /// [`Design::joint_max_draws`] for a joint method) with the standard error still above the
    /// design's target ([`Design::se_target`]), so that the value is less precise than the design
    /// asks. Raising the cap gives more draws. Always false when exact.
    pub short_of_target: bool,
    /// The method's expected error.
    pub error: f64,
    /// The reference's expected error (exact).
    pub reference: f64,
    /// Whether the scale is computed exactly.
    pub exact: bool,
    /// The size of the resampled population, for a joint method's whole population.
    pub size: Option<u64>,
    /// The per-draw errors, for paired comparisons (empty when exact).
    #[serde(skip)]
    pub errors: Vec<f64>,
}

/// The setting of `design` that caps the draws of a simulated scale for a method with `rule`
/// (`max_draws`, or `joint_max_draws` for a joint method, which is run on every draw), by name,
/// with its value.
pub(crate) fn draw_cap(rule: Rule, design: &Design) -> (&'static str, usize) {
    match rule {
        Rule::Joint => ("joint_max_draws", design.joint_max_draws),
        Rule::Counted | Rule::Summed => ("max_draws", design.max_draws),
    }
}

/// The warning to read beside simulated scores whose draws stopped at the cap with the standard
/// error above the design's target ([`Scale::short_of_target`]), naming them; `None` when no
/// score in `scores` (name, entry) did. Records carry it among their flags.
pub(crate) fn short_of_target_flag<'a>(
    scores: impl IntoIterator<Item = (String, &'a Scale)>,
    rule: Rule,
    design: &Design,
) -> Option<String> {
    let short: Vec<(String, &Scale)> = scores
        .into_iter()
        .filter(|(_, s)| s.short_of_target)
        .collect();
    if short.is_empty() {
        return None;
    }
    let names: Vec<&str> = short.iter().map(|(n, _)| n.as_str()).collect();
    let largest = short.iter().map(|(_, s)| s.se).fold(f64::NAN, f64::max);
    let (setting, cap) = draw_cap(rule, design);
    Some(format!(
        "{} stopped at the cap of draws ({setting} = {cap}) with the Monte Carlo standard error \
         above its target (se_target = {}; up to {largest:.4}): raise {setting} for more precise \
         scores",
        names.join(", "),
        design.se_target
    ))
}

/// The joint-gain curve under one CSMF rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// The rule.
    pub rule: Rule,
    /// One entry per scale of the design, in its order.
    pub scales: Vec<Scale>,
}

impl Curve {
    /// Mean joint gain over the scales, the number by which methods are ranked.
    pub fn mean(&self) -> f64 {
        mean(&self.scales.iter().map(|s| s.gain).collect::<Vec<_>>())
    }

    /// The lowest joint gain over the scales.
    pub fn min(&self) -> f64 {
        self.scales
            .iter()
            .map(|s| s.gain)
            .fold(f64::INFINITY, f64::min)
    }

    /// The scale at which joint gain is lowest (the first, if several are).
    pub fn argmin(&self) -> Size {
        let lowest = self.min();
        self.scales
            .iter()
            .find(|s| s.gain == lowest)
            .map_or(Size::Whole, |s| s.m)
    }

    /// The entry at one scale.
    pub fn at(&self, m: Size) -> Option<&Scale> {
        self.scales.iter().find(|s| s.m == m)
    }
}

impl Serialize for Curve {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = s.serialize_map(Some(5))?;
        map.serialize_entry("rule", &self.rule)?;
        map.serialize_entry("mean", &self.mean())?;
        map.serialize_entry("min", &self.min())?;
        map.serialize_entry("min_at", &self.argmin())?;
        map.serialize_entry("scales", &self.scales)?;
        map.end()
    }
}

/// How the CSMFs of simulated populations are drawn.
///
/// - `Flat`: Dirichlet(1) over the causes with test deaths (version 1), against the uniform
///   answer.
/// - `Centred`: Dirichlet(κ × centre) (version 2's realistic design), against the best constant
///   answer for that design, computed exactly (`realistic.rs`), or against a given answer
///   (`answer`). The centre and the answer are over the causes with test deaths, in list order.
pub(crate) enum Mix<'a> {
    Flat,
    Centred {
        centre: &'a [f64],
        kappa: f64,
        alpha: Vec<f64>,
        answer: Option<&'a [f64]>,
    },
}

impl<'a> Mix<'a> {
    pub(crate) fn centred(centre: &'a [f64], kappa: f64, answer: Option<&'a [f64]>) -> Mix<'a> {
        Mix::Centred {
            centre,
            kappa,
            alpha: centre.iter().map(|c| kappa * c).collect(),
            answer,
        }
    }

    /// The expected error of the reference at scale m: the best answer that uses no information
    /// about the deaths, or the given answer.
    fn reference(&self, jp: usize, m: Size) -> Result<f64> {
        match self {
            Mix::Flat => reference_error(jp, m),
            Mix::Centred {
                centre,
                kappa,
                answer: None,
                ..
            } => Ok(best_constant_exact(centre, *kappa, m)?.error),
            Mix::Centred {
                centre,
                kappa,
                answer: Some(q),
                ..
            } => expected_error(q, centre, *kappa, m),
        }
    }

    /// One composition into `pi`.
    fn composition(&self, s: &mut Stream, pi: &mut [f64]) {
        match self {
            Mix::Flat => flat_dirichlet(s, pi),
            Mix::Centred { alpha, .. } => dirichlet(alpha, s, pi),
        }
    }
}

/// The test deaths grouped by cause, for drawing populations.
struct Groups {
    play: Vec<usize>,
    members: Vec<Vec<usize>>,
}

impl Groups {
    fn new(d: &Deaths) -> Result<Groups> {
        let play = d.in_play();
        if play.len() < 2 {
            return Err(MetricsError::TooFewCauses {
                in_play: play.len(),
            });
        }
        Ok(Groups {
            play,
            members: d.members(),
        })
    }

    /// One population of `size` deaths from stream `s`: a CSMF π drawn by `mix` over the causes
    /// with test deaths, then each death's cause from π and its test death within that cause.
    /// Fills `counts` (by cause with test deaths) and `picks` (positions in `d`, grouped by
    /// cause, each group in the order drawn).
    fn draw(&self, size: u64, s: &mut Stream, scratch: &mut Scratch, mix: &Mix<'_>) {
        let jp = self.play.len();
        mix.composition(s, &mut scratch.pi);
        let mut running = 0.0;
        for (c, p) in scratch.cumulative.iter_mut().zip(&scratch.pi) {
            running += p;
            *c = running;
        }
        scratch.counts.iter_mut().for_each(|c| *c = 0);
        scratch.drawn.clear();
        for _ in 0..size {
            let jj = categorical_cumulative(&scratch.cumulative, s);
            let g = &self.members[jj];
            let i = g[position(g.len(), s)];
            scratch.counts[jj] += 1;
            scratch.drawn.push((jj, i));
        }
        // Group by cause in play, keeping the order of the draws within each (a counting sort).
        let mut start = vec![0usize; jp + 1];
        for k in 0..jp {
            start[k + 1] = start[k] + scratch.counts[k] as usize;
        }
        scratch.picks.resize(scratch.drawn.len(), 0);
        let mut next = start;
        for &(jj, i) in &scratch.drawn {
            scratch.picks[next[jj]] = i;
            next[jj] += 1;
        }
    }
}

/// Reusable buffers for drawing populations.
struct Scratch {
    pi: Vec<f64>,
    cumulative: Vec<f64>,
    counts: Vec<u64>,
    drawn: Vec<(usize, usize)>,
    picks: Vec<usize>,
}

impl Scratch {
    fn new(jp: usize) -> Scratch {
        Scratch {
            pi: vec![0.0; jp],
            cumulative: vec![0.0; jp],
            counts: vec![0; jp],
            drawn: Vec::new(),
            picks: Vec::new(),
        }
    }
}

/// The draws of one simulated scale, and how precise they made it.
struct Draws {
    /// The method's error in each draw, in draw order.
    errors: Vec<f64>,
    /// The Monte Carlo standard error of JG.
    se: f64,
    /// The draws stopped at the cap with `se` still above the target.
    short_of_target: bool,
}

/// Adds batches of per-draw errors until the standard error of JG is below the target (and at
/// least two batches are done), or `max_draws` is reached. `batch_of(first, count)` gives the
/// errors of draws `first..first + count`; draw k is the same however the draws are batched.
/// The caller's check is asked before each batch.
///
/// The variance is kept as a running sum of squares, each batch merged in by Chan, Golub and
/// LeVeque's (1983) formula, so each check costs one batch, not every draw so far.
///
/// Stopping at the cap with the standard error above the target (or not a number) is recorded
/// as `short_of_target`; stopping at the cap once the target is met is not.
fn until_precise(
    mut batch_of: impl FnMut(u64, usize) -> Result<Vec<f64>>,
    reference: f64,
    batch: usize,
    max_draws: usize,
    se_target: f64,
    workers: &Workers<'_, '_>,
) -> Result<Draws> {
    let mut errors = Vec::new();
    let (mut mean_so_far, mut squares) = (0.0, 0.0);
    let mut batches = 0;
    loop {
        workers.go_on()?;
        let new = batch_of(errors.len() as u64, batch)?;
        let (na, nb) = (errors.len() as f64, new.len() as f64);
        let mb = new.iter().sum::<f64>() / nb;
        let squares_b: f64 = new.iter().map(|x| (x - mb) * (x - mb)).sum();
        let n = na + nb;
        let delta = mb - mean_so_far;
        mean_so_far += delta * nb / n;
        squares += squares_b + delta * delta * na * nb / n;
        errors.extend(new);
        batches += 1;
        let se = (squares / (n - 1.0)).sqrt() / n.sqrt() / reference;
        if (batches >= 2 && se <= se_target) || errors.len() >= max_draws {
            return Ok(Draws {
                errors,
                se,
                short_of_target: se.is_nan() || se > se_target,
            });
        }
    }
}

/// m = 1: the death's top cause. Flat: E[error] = 1 − mean_j s_j(1), E[reference] = 1 − 1/J'.
/// Centred: E[error] = 1 − Σ_j c_j s_j(1), E[reference] = 1 − max_j c_j, so JG(1) = SCA₁(c).
fn exact_one(d: &Deaths, groups: &Groups, mix: &Mix<'_>) -> Result<Scale> {
    let rates: Vec<f64> = groups
        .members
        .iter()
        .zip(&groups.play)
        .map(|(g, &j)| {
            let hits = g.iter().filter(|&&i| d.calls()[i][0] == Some(j)).count();
            hits as f64 / g.len() as f64
        })
        .collect();
    let (error, reference) = match mix {
        Mix::Flat => (
            1.0 - mean(&rates),
            reference_error(groups.play.len(), Size::Deaths(1))?,
        ),
        // One death's cause is drawn from the centre: an answer q errs with probability
        // 1 − Σ c_j q_j, which the commonest cause minimises.
        Mix::Centred { centre, answer, .. } => (
            1.0 - fsum(centre.iter().zip(&rates).map(|(c, r)| c * r)),
            match answer {
                None => 1.0 - centre.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                Some(q) => 1.0 - fsum(centre.iter().zip(*q).map(|(c, q)| c * q)),
            },
        ),
    };
    Ok(Scale {
        m: Size::Deaths(1),
        gain: 1.0 - error / reference,
        se: 0.0,
        draws: 0,
        short_of_target: false,
        error,
        reference,
        exact: true,
        size: None,
        errors: Vec::new(),
    })
}

/// The joint-gain curve of a method under its declared CSMF rule.
///
/// - `rule`: counted, summed or joint. A joint method gives `csmf_of`, which takes the positions
///   of a set of deaths in `d` and returns their CSMF.
/// - `seed` and `split`: every (split, scale, draw) has its own random stream, so methods scored
///   with the same seed and split are paired on common draws.
/// - `threads`: how many threads simulate the draws. 0 uses every core, 1 the calling thread
///   alone, and n a pool of n threads for this call. The curve does not depend on it. A joint
///   method is always run on the calling thread.
/// - `keep_going`: asked on the calling thread before each batch of draws. When it answers
///   `false`, the call returns [`MetricsError::Interrupted`]. With `None` the call never stops.
///   The curve does not depend on it.
///
/// For a joint method the whole population is the test split resampled to π at its own size,
/// and that size is reported.
#[allow(clippy::too_many_arguments)]
pub fn joint_gain(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    csmf_of: Option<&mut CsmfOf<'_>>,
    threads: usize,
    keep_going: Option<&mut KeepGoing<'_>>,
) -> Result<Curve> {
    joint_gain_on(
        d,
        rule,
        seed,
        design,
        split,
        csmf_of,
        &Workers::new(threads, keep_going)?,
    )
}

/// [`joint_gain`] on workers already made.
pub(crate) fn joint_gain_on(
    d: &Deaths,
    rule: Rule,
    seed: u64,
    design: &Design,
    split: u32,
    csmf_of: Option<&mut CsmfOf<'_>>,
    workers: &Workers<'_, '_>,
) -> Result<Curve> {
    let key = StreamKey::new(seed, split);
    curve_on(d, rule, &key, &Mix::Flat, design, csmf_of, workers)
}

/// The joint-gain curve for CSMFs drawn by `mix`, on the streams of `key`.
pub(crate) fn curve_on(
    d: &Deaths,
    rule: Rule,
    key: &StreamKey,
    mix: &Mix<'_>,
    design: &Design,
    mut csmf_of: Option<&mut CsmfOf<'_>>,
    workers: &Workers<'_, '_>,
) -> Result<Curve> {
    design.validate()?;
    if rule == Rule::Joint && csmf_of.is_none() {
        return Err(MetricsError::Rule(
            "the joint rule needs csmf_of, which runs the method on a set of deaths".into(),
        ));
    }
    let groups = Groups::new(d)?;
    let jp = groups.play.len();
    if let Mix::Centred { centre, answer, .. } = mix {
        if centre.len() != jp || answer.is_some_and(|q| q.len() != jp) {
            return Err(MetricsError::Shape {
                what: "the centre and the reference",
                expected: format!("{jp} values, one per cause with test deaths"),
                got: format!(
                    "{} and {} values",
                    centre.len(),
                    answer.map_or(jp, <[f64]>::len)
                ),
            });
        }
    }
    let w = d.j() + 1;
    let per_death = match rule {
        Rule::Joint => None,
        _ => Some(outputs(d, rule)?),
    };

    let mut scales = Vec::with_capacity(design.scales.len());
    for &m in &design.scales {
        if m == Size::Deaths(1) {
            scales.push(exact_one(d, &groups, mix)?);
            continue;
        }
        if let (Size::Whole, Some(out)) = (m, &per_death) {
            // Each cause in play's mean output: the whole population's CSMF is π' Mbar.
            let mbar: Vec<Vec<f64>> = groups
                .members
                .iter()
                .map(|g| {
                    let mut row = vec![0.0; w];
                    for &i in g {
                        for (r, x) in row.iter_mut().zip(&out[i * w..(i + 1) * w]) {
                            *r += x;
                        }
                    }
                    row.iter_mut().for_each(|r| *r /= g.len() as f64);
                    row
                })
                .collect();
            let reference = mix.reference(jp, Size::Whole)?;
            let init = || (vec![0.0; jp], vec![0.0; w], vec![0.0; w]);
            let draw = |k: u64, (pi, est, truth): &mut (Vec<f64>, Vec<f64>, Vec<f64>)| {
                let mut s = key.stream(0, Purpose::JointGain, k)?;
                mix.composition(&mut s, pi);
                est.iter_mut().for_each(|e| *e = 0.0);
                truth.iter_mut().for_each(|t| *t = 0.0);
                for ((row, &p), &j) in mbar.iter().zip(pi.iter()).zip(&groups.play) {
                    for (e, x) in est.iter_mut().zip(row) {
                        *e += p * x;
                    }
                    truth[j] = p;
                }
                Ok(tvd(est, truth))
            };
            let draws = until_precise(
                |first, count| workers.draws(first, count, init, draw),
                reference,
                design.batch,
                design.max_draws,
                design.se_target,
                workers,
            )?;
            scales.push(simulated(m, draws, reference, None));
            continue;
        }

        let size = match m {
            Size::Deaths(m) => m,
            Size::Whole => d.n() as u64,
        };
        let purpose = match m {
            Size::Whole => Purpose::JointWhole,
            Size::Deaths(_) => Purpose::JointGain,
        };
        let reference = mix.reference(jp, Size::Deaths(size))?;
        let sf = size as f64;
        let draws = match (&per_death, csmf_of.as_deref_mut()) {
            (Some(out), _) => {
                let init = || (Scratch::new(jp), vec![0.0; w], vec![0.0; w]);
                let draw = |k: u64, (scratch, est, truth): &mut (Scratch, Vec<f64>, Vec<f64>)| {
                    let mut s = key.stream(m.key(), purpose, k)?;
                    groups.draw(size, &mut s, scratch, mix);
                    est.iter_mut().for_each(|e| *e = 0.0);
                    for &i in &scratch.picks {
                        for (e, x) in est.iter_mut().zip(&out[i * w..(i + 1) * w]) {
                            *e += x;
                        }
                    }
                    fill_truth(truth, &groups.play, &scratch.counts);
                    est.iter_mut().for_each(|e| *e /= sf);
                    truth.iter_mut().for_each(|t| *t /= sf);
                    Ok(tvd(est, truth))
                };
                until_precise(
                    |first, count| workers.draws(first, count, init, draw),
                    reference,
                    design.batch,
                    design.max_draws,
                    design.se_target,
                    workers,
                )?
            }
            (None, Some(method)) => {
                // One population at a time: the method may not be safe to run in parallel (a
                // Python function, for one).
                let mut scratch = Scratch::new(jp);
                let mut truth = vec![0.0; w];
                let mut draw = |k: u64| -> Result<f64> {
                    let mut s = key.stream(m.key(), purpose, k)?;
                    groups.draw(size, &mut s, &mut scratch, mix);
                    let est = as_csmf(method(&scratch.picks)?, d.j())?;
                    fill_truth(&mut truth, &groups.play, &scratch.counts);
                    truth.iter_mut().for_each(|t| *t /= sf);
                    Ok(tvd(&est, &truth))
                };
                until_precise(
                    |first, count| (first..first + count as u64).map(&mut draw).collect(),
                    reference,
                    design.joint_batch,
                    design.joint_max_draws,
                    design.se_target,
                    workers,
                )?
            }
            (None, None) => unreachable!("checked above: the joint rule has csmf_of"),
        };
        let reported = (m == Size::Whole).then_some(size);
        scales.push(simulated(m, draws, reference, reported));
    }
    Ok(Curve { rule, scales })
}

fn fill_truth(truth: &mut [f64], play: &[usize], counts: &[u64]) {
    truth.iter_mut().for_each(|t| *t = 0.0);
    for (&j, &c) in play.iter().zip(counts) {
        truth[j] = c as f64;
    }
}

fn simulated(m: Size, draws: Draws, reference: f64, size: Option<u64>) -> Scale {
    let Draws {
        errors,
        se,
        short_of_target,
    } = draws;
    let error = mean(&errors);
    Scale {
        m,
        gain: 1.0 - error / reference,
        se,
        draws: errors.len(),
        short_of_target,
        error,
        reference,
        exact: false,
        size,
        errors,
    }
}

/// The error of a method's CSMF for one set of deaths (positions in `d`, repeats allowed): the
/// TVD between the CSMF its per-death outputs give them and their true CSMF. This is the
/// arithmetic of one simulated draw, for checking against other implementations on the same
/// populations.
pub fn population_error(d: &Deaths, rule: Rule, positions: &[usize]) -> Result<f64> {
    if positions.is_empty() {
        return Err(MetricsError::NoDeaths);
    }
    if let Some(&i) = positions.iter().find(|&&i| i >= d.n()) {
        return Err(MetricsError::Position {
            position: i,
            deaths: d.n(),
        });
    }
    let out = outputs(d, rule)?;
    let w = d.j() + 1;
    let mut est = vec![0.0; w];
    let mut truth = vec![0.0; w];
    for &i in positions {
        for (e, x) in est.iter_mut().zip(&out[i * w..(i + 1) * w]) {
            *e += x;
        }
        truth[d.truth()[i]] += 1.0;
    }
    let size = positions.len() as f64;
    est.iter_mut().for_each(|e| *e /= size);
    truth.iter_mut().for_each(|t| *t /= size);
    Ok(tvd(&est, &truth))
}

#[cfg(test)]
mod tests {
    use super::super::deaths::Calls;
    use super::*;

    /// A method that calls every death's true cause, and one that calls the first cause for all.
    fn deaths(perfect: bool) -> Deaths {
        let causes: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let truth = vec![0, 0, 1, 1, 1, 2];
        let calls: Vec<Calls> = truth
            .iter()
            .map(|&t| [Some(if perfect { t } else { 0 }), None, None])
            .collect();
        Deaths::new(causes, truth, calls, None).unwrap()
    }

    fn quick() -> Design {
        Design {
            se_target: 0.01,
            batch: 500,
            max_draws: 20_000,
            ..Design::default()
        }
    }

    #[test]
    fn perfect_method_scores_one() {
        let c = joint_gain(&deaths(true), Rule::Counted, 1, &quick(), 0, None, 0, None).unwrap();
        for s in &c.scales {
            assert!((s.gain - 1.0).abs() < 1e-12, "{:?}", s.m);
        }
        assert!((c.mean() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn constant_method_scores_zero_on_individuals() {
        // Calling one cause for everyone: JG(1) = SCA1 = 0; the whole population's CSMF is that
        // cause alone, error 1 − π_a, expected (J' − 1)/J' = 2/3 against (2/3)^3 = 8/27.
        let c = joint_gain(&deaths(false), Rule::Counted, 1, &quick(), 0, None, 0, None).unwrap();
        assert!(c.at(Size::Deaths(1)).unwrap().gain.abs() < 1e-12);
        let whole = c.at(Size::Whole).unwrap();
        let expected = 1.0 - (2.0 / 3.0) / (8.0 / 27.0);
        assert!(
            (whole.gain - expected).abs() < 4.0 * whole.se,
            "{} vs {expected}",
            whole.gain
        );
    }

    #[test]
    fn draws_do_not_depend_on_batching() {
        let d = deaths(false);
        let a = joint_gain(&d, Rule::Counted, 9, &quick(), 2, None, 0, None).unwrap();
        let b_design = Design {
            batch: 250,
            ..quick()
        };
        let b = joint_gain(&d, Rule::Counted, 9, &b_design, 2, None, 0, None).unwrap();
        let ea = &a.at(Size::Deaths(10)).unwrap().errors;
        let eb = &b.at(Size::Deaths(10)).unwrap().errors;
        let k = ea.len().min(eb.len());
        assert_eq!(ea[..k], eb[..k]);
    }

    /// The same curve, bit for bit, with every number of threads: the calling thread alone, a pool
    /// of 2 or 3 made for the call, every core, and every core inside a pool the caller installed.
    #[test]
    fn results_do_not_depend_on_threads() {
        let d = deaths(false);
        let run =
            |threads| joint_gain(&d, Rule::Counted, 9, &quick(), 2, None, threads, None).unwrap();
        let first = run(1);
        #[cfg_attr(not(feature = "parallel"), allow(unused_mut))]
        let mut others = vec![run(2), run(3), run(0)];
        #[cfg(feature = "parallel")]
        for n in [1, 3] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()
                .unwrap();
            others.push(pool.install(|| run(0)));
        }
        for other in &others {
            for (x, y) in first.scales.iter().zip(&other.scales) {
                assert_eq!(x.draws, y.draws);
                assert!(
                    x.errors
                        .iter()
                        .zip(&y.errors)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                assert_eq!(x.gain.to_bits(), y.gain.to_bits());
                assert_eq!(x.se.to_bits(), y.se.to_bits());
            }
        }
    }

    #[test]
    fn joint_rule_runs_the_method() {
        let d = deaths(true);
        let truth = d.truth().to_vec();
        let mut calls = 0usize;
        let mut method = |idx: &[usize]| -> Result<Vec<f64>> {
            calls += 1;
            let mut csmf = vec![0.0; 3];
            for &i in idx {
                csmf[truth[i]] += 1.0 / idx.len() as f64;
            }
            Ok(csmf)
        };
        let design = Design {
            joint_batch: 20,
            joint_max_draws: 40,
            ..quick()
        };
        let c = joint_gain(&d, Rule::Joint, 1, &design, 0, Some(&mut method), 0, None).unwrap();
        assert!(calls > 0);
        let whole = c.at(Size::Whole).unwrap();
        assert_eq!(whole.size, Some(6));
        assert!((whole.gain - 1.0).abs() < 1e-12);
        assert!(joint_gain(&d, Rule::Joint, 1, &design, 0, None, 0, None).is_err());
    }

    /// A check that always says go on changes nothing, bit for bit, with every number of threads,
    /// and it is asked before every batch.
    #[test]
    fn a_check_changes_nothing() {
        let d = deaths(false);
        for threads in [1, 2, 0] {
            let plain = joint_gain(&d, Rule::Counted, 9, &quick(), 2, None, threads, None).unwrap();
            let mut asked = 0usize;
            let mut keep_going = || {
                asked += 1;
                true
            };
            let checked = joint_gain(
                &d,
                Rule::Counted,
                9,
                &quick(),
                2,
                None,
                threads,
                Some(&mut keep_going),
            )
            .unwrap();
            assert_eq!(plain, checked, "threads = {threads}");
            assert!(
                plain
                    .scales
                    .iter()
                    .zip(&checked.scales)
                    .all(|(a, b)| a.gain.to_bits() == b.gain.to_bits()
                        && a.se.to_bits() == b.se.to_bits())
            );
            // One ask before each batch of each simulated scale (m = 1 is exact).
            let batches: usize = plain
                .scales
                .iter()
                .map(|s| s.draws.div_ceil(quick().batch))
                .sum();
            assert_eq!(asked, batches, "threads = {threads}");
        }
    }

    /// Asked to stop, a per-death curve stops before its next batch, with no result, whatever the
    /// number of threads.
    #[test]
    fn a_stop_ends_the_curve() {
        let d = deaths(false);
        for threads in [1, 3, 0] {
            for stop_at in [1, 2, 5] {
                let mut asked = 0usize;
                let mut keep_going = || {
                    asked += 1;
                    asked < stop_at
                };
                let r = joint_gain(
                    &d,
                    Rule::Counted,
                    9,
                    &quick(),
                    2,
                    None,
                    threads,
                    Some(&mut keep_going),
                );
                assert_eq!(r, Err(MetricsError::Interrupted));
                assert_eq!(asked, stop_at, "the check is not asked after it said stop");
            }
        }
    }

    /// A joint method is not run again once the check has said stop: with batches of 10, a stop
    /// at the third ask leaves exactly two batches run.
    #[test]
    fn a_stop_ends_a_joint_method() {
        let d = deaths(true);
        let truth = d.truth().to_vec();
        let mut calls = 0usize;
        let mut method = |idx: &[usize]| -> Result<Vec<f64>> {
            calls += 1;
            let mut csmf = vec![0.0; 3];
            for &i in idx {
                csmf[truth[i]] += 1.0 / idx.len() as f64;
            }
            Ok(csmf)
        };
        let design = Design {
            joint_batch: 10,
            joint_max_draws: 1000,
            se_target: 1e-9,
            ..quick()
        };
        let mut asked = 0usize;
        let mut keep_going = || {
            asked += 1;
            asked < 3
        };
        let r = joint_gain(
            &d,
            Rule::Joint,
            1,
            &design,
            0,
            Some(&mut method),
            0,
            Some(&mut keep_going),
        );
        assert_eq!(r, Err(MetricsError::Interrupted));
        assert_eq!(calls, 20);
    }

    #[test]
    fn population_error_by_hand() {
        // Deaths 0 (a, called a) and 2 (b, called a): estimate (1, 0, 0), truth (1/2, 1/2, 0).
        let d = deaths(false);
        let e = population_error(&d, Rule::Counted, &[0, 2]).unwrap();
        assert!((e - 0.5).abs() < 1e-15);
    }

    /// A scale whose standard error reaches the target stops there, and is not short of it; the
    /// exact scale never is.
    #[test]
    fn a_scale_that_reaches_its_target_is_not_short() {
        let design = quick();
        let c = joint_gain(&deaths(false), Rule::Counted, 1, &design, 0, None, 0, None).unwrap();
        for s in &c.scales {
            assert!(!s.short_of_target, "{:?}", s.m);
            if !s.exact {
                assert!(s.se <= design.se_target, "{:?}: {}", s.m, s.se);
                assert!(s.draws < design.max_draws, "{:?}: {} draws", s.m, s.draws);
            }
        }
        assert!(short_of_target_flag(names(&c), Rule::Counted, &design).is_none());
    }

    /// A target the cap cannot reach: every simulated scale stops at the cap with its standard
    /// error above the target, and is short of it; the flag names each scale and the setting.
    #[test]
    fn a_scale_stopped_at_the_cap_above_its_target_is_short() {
        let design = Design {
            se_target: 1e-9,
            batch: 500,
            max_draws: 1000,
            ..Design::default()
        };
        let c = joint_gain(&deaths(false), Rule::Counted, 1, &design, 0, None, 0, None).unwrap();
        let exact = c.at(Size::Deaths(1)).unwrap();
        assert!(exact.exact && !exact.short_of_target);
        for s in c.scales.iter().filter(|s| !s.exact) {
            assert!(s.short_of_target, "{:?}", s.m);
            assert_eq!(s.draws, 1000);
            assert!(s.se > design.se_target);
        }
        let flag = short_of_target_flag(names(&c), Rule::Counted, &design).unwrap();
        assert!(
            flag.starts_with("JG(10), JG(100), JG(1000), JG(inf) stopped at the cap of draws"),
            "{flag}"
        );
        assert!(flag.contains("(max_draws = 1000)") && flag.contains("se_target = 0.000000001"));
        let largest = c.scales.iter().map(|s| s.se).fold(0.0, f64::max);
        assert!(flag.contains(&format!("up to {largest:.4}")), "{flag}");
        // The record carries the flag beside the standard error and the draws.
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!(json["scales"][0]["short_of_target"], false);
        assert_eq!(json["scales"][4]["short_of_target"], true);
    }

    /// Stopping at the cap with the target met is not short of it: here one batch fills the cap,
    /// and its standard error is already below a loose target.
    #[test]
    fn stopping_at_the_cap_with_the_target_met_is_not_short() {
        let design = Design {
            se_target: 1.0,
            batch: 500,
            max_draws: 500,
            ..Design::default()
        };
        let c = joint_gain(&deaths(false), Rule::Counted, 1, &design, 0, None, 0, None).unwrap();
        for s in c.scales.iter().filter(|s| !s.exact) {
            assert_eq!(s.draws, 500);
            assert!(s.se <= 1.0 && !s.short_of_target, "{:?}", s.m);
        }
    }

    /// For a joint method the cap is `joint_max_draws`: at 100 draws the target is out of reach;
    /// raised, the same draws continue until it is met. The first 100 draws are the same.
    #[test]
    fn raising_the_cap_reaches_the_target() {
        let d = deaths(false);
        let calls: Vec<Calls> = d.calls().to_vec();
        let mut method = |idx: &[usize]| -> Result<Vec<f64>> {
            let mut csmf = vec![0.0; 3];
            for &i in idx {
                if let Some(c) = calls[i][0] {
                    csmf[c] += 1.0 / idx.len() as f64;
                }
            }
            Ok(csmf)
        };
        let design = |cap| Design {
            scales: vec![Size::Whole],
            se_target: 0.02,
            joint_batch: 50,
            joint_max_draws: cap,
            ..Design::default()
        };
        let mut run = |cap| {
            joint_gain(
                &d,
                Rule::Joint,
                3,
                &design(cap),
                0,
                Some(&mut method),
                0,
                None,
            )
            .unwrap()
            .scales
            .remove(0)
        };
        let (capped, raised) = (run(100), run(100_000));
        assert!(capped.short_of_target && capped.draws == 100 && capped.se > 0.02);
        assert!(!raised.short_of_target && raised.se <= 0.02);
        assert!(
            raised.draws > 100 && raised.draws < 100_000,
            "{}",
            raised.draws
        );
        assert_eq!(capped.errors[..], raised.errors[..100]);
        let curve = Curve {
            rule: Rule::Joint,
            scales: vec![capped],
        };
        let flag = short_of_target_flag(names(&curve), Rule::Joint, &design(100)).unwrap();
        assert!(flag.contains("raise joint_max_draws"), "{flag}");
    }

    fn names(c: &Curve) -> Vec<(String, &Scale)> {
        c.scales
            .iter()
            .map(|s| (format!("JG({})", s.m), s))
            .collect()
    }
}
