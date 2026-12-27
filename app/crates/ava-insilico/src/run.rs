//! A run: its length, whether it settled, and what it reports.

use ava_core::{
    CauseList, CsmfEstimate, DataChecksum, RecordResult, RecordSet, ReportingRule, RunMetadata,
    VaResult,
};
use ava_data::{GRADES, causes, probbase};
use ava_stats::{Purpose, Seed, Settled, settled};

use crate::chain::Chain;
use crate::prepare::{Data, Death, EXTERNAL, LEVELS, internal, prepare};
use crate::{ALGORITHM, CAUSES, VERSION};

/// Every tenth iteration is kept.
const THIN: usize = 10;
/// The intervals hold this share of the draws.
const LEVEL: f64 = 0.95;
/// Causes with a larger share than this are checked for convergence.
const CHECKED: f64 = 0.02;
/// How far the shares may be from the mean of the deaths' own probabilities: half the sum of the
/// differences. A chain that is stuck with every cause as common as the others is above it, and
/// passes the test of its draws. Sound runs are at 0.03 with R's 200 example deaths, about 0.12 with 100
/// made-up deaths of all ages and 0.31 to 0.45 with 20 (the fewer the deaths, the more room the model
/// leaves for every cause), so with 20 to 30 mixed deaths a sound run can be over it.
const APART: f64 = 0.4;
/// The fewest deaths in the model. With fewer, the published model has no stable answer: it
/// changes with the seed and the length of the run.
pub const FEWEST: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    /// Half of them find the way; every tenth of the other half is kept.
    pub iterations: usize,
    /// Go on, up to four times as long, if the shares have not settled.
    pub lengthen: bool,
    pub seed: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            iterations: 4000,
            lengthen: true,
            seed: 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Progress {
    pub done: usize,
    /// How far this part of the run goes.
    pub of: usize,
    /// How often the run has been lengthened: 0, 1 or 2.
    pub lengthened: usize,
}

/// Whether a cause's share settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Convergence {
    /// The cause's place among the 61.
    pub cause: usize,
    pub share: f64,
    pub test: Settled,
}

#[derive(Debug)]
pub struct Run {
    pub result: VaResult,
    pub groups: GroupDraws,
    /// Every cause but the external ones with a share above 0.02.
    pub convergence: Vec<Convergence>,
    /// All the iterations run.
    pub iterations: usize,
    /// Deaths in the model, and deaths from injury, which are not.
    pub in_model: usize,
    pub injuries: usize,
    /// Whether the shares agree with the deaths' own probabilities ([`APART`]).
    pub agrees: bool,
    /// The grades that were set halfway between their neighbours, not drawn, from the least likely
    /// up (F-164).
    pub held: Vec<Held>,
    pub intervals: Intervals,
}

/// A grade that was set halfway between its neighbours in some of the kept iterations.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub grade: &'static str,
    /// In what share of the kept iterations.
    pub part: f64,
    /// In what share because of the deaths' answers. In the others the prior alone asks for it, and
    /// it says nothing about how well the deaths fit the experts' order.
    pub by_data: f64,
}

/// How sure the deaths' own probabilities are.
#[derive(Clone, Debug, PartialEq)]
pub struct Intervals {
    /// Each death's place in the model, if it is there.
    place: Vec<Option<usize>>,
    /// The place of each of the 61 causes in the model, if some death can have it.
    cause: Vec<Option<usize>>,
    /// The two ends for each death and cause in the model.
    ends: Vec<[f64; 2]>,
}

impl Intervals {
    /// The 95% interval of the probability that death `record` was from the cause at place `cause`
    /// among the 61. `None` where the model draws nothing: a death from injury or without a
    /// result, and the external causes.
    pub fn of(&self, record: usize, cause: usize) -> Option<[f64; 2]> {
        let place = self.place[record].filter(|_| !EXTERNAL.contains(&cause))?;
        let width = self.cause.iter().flatten().count();
        // A cause that no death can have is not in the model.
        Some(self.cause[cause].map_or([0.0; 2], |c| self.ends[place * width + c]))
    }
}

impl Run {
    pub fn converged(&self) -> bool {
        self.agrees && settled_all(&self.convergence)
    }
}

/// A run with no cause to test has not shown that it settled.
fn settled_all(all: &[Convergence]) -> bool {
    !all.is_empty() && all.iter().all(|c| c.test.passed())
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("no death can be analysed")]
    NoDeaths,
    #[error("stopped")]
    Stopped,
    #[error(
        "InSilicoVA needs at least {FEWEST} deaths that are not from injury, because it learns from the deaths together. This file has {0}. InterVA5 works with any number."
    )]
    Few(usize),
    #[error("the number of iterations must be a multiple of 100, from 1,000 to 100,000")]
    Iterations,
    #[error(transparent)]
    Core(#[from] ava_core::Error),
}

/// The causes sampled for the deaths of each group in each kept iteration, each death with a random
/// weight (the Bayesian bootstrap): the spread is that of the population the deaths come from, as
/// it is for all the deaths together, and not only of these deaths.
#[derive(Clone, Debug)]
pub struct GroupDraws {
    /// Deaths with a result in each group.
    sizes: Vec<usize>,
    /// Those of them in the model.
    modelled: Vec<usize>,
    /// For each draw, the weight of the deaths from each cause: 61 numbers for each group.
    draws: Vec<Vec<f32>>,
    /// What the injury deaths add, the same in every draw.
    fixed: Vec<f64>,
    /// The sum of the deaths' own probabilities.
    sums: Vec<f64>,
}

impl GroupDraws {
    fn new(groups: usize) -> Self {
        Self {
            sizes: vec![0; groups],
            modelled: vec![0; groups],
            draws: Vec::new(),
            fixed: vec![0.0; groups * CAUSES],
            sums: vec![0.0; groups * CAUSES],
        }
    }

    pub fn deaths(&self, chosen: impl Fn(usize) -> bool) -> usize {
        let of = self.sizes.iter().enumerate().filter(|(g, _)| chosen(*g));
        of.map(|(_, n)| n).sum()
    }

    /// The share of each cause in some of the groups together: the mean of the deaths' own
    /// probabilities, and the draws' spread. `None` if they hold no death.
    pub fn csmf(
        &self,
        chosen: impl Fn(usize) -> bool,
    ) -> Result<Option<(Vec<f64>, CsmfEstimate)>, ava_core::Error> {
        let n = self.deaths(&chosen) as f64;
        if n == 0.0 {
            return Ok(None);
        }
        let groups: Vec<usize> = (0..self.sizes.len()).filter(|g| chosen(*g)).collect();
        let add = |from: &dyn Fn(usize) -> f64| -> Vec<f64> {
            let of = |c| groups.iter().map(|g| from(g * CAUSES + c)).sum::<f64>();
            (0..CAUSES).map(of).collect()
        };
        let part = |of: Vec<f64>| -> Vec<f64> { of.iter().map(|x| x / n).collect() };
        let mean = part(add(&|k| self.sums[k]));
        let fixed = part(add(&|k| self.fixed[k]));
        let modelled = groups.iter().map(|g| self.modelled[*g]).sum::<usize>() as f64;
        let draws: Vec<Vec<f64>> = if modelled == 0.0 {
            vec![fixed; 2]
        } else {
            let of = |d: &Vec<f32>| {
                let weights = add(&|k| f64::from(d[k]));
                let scale = modelled / n / weights.iter().sum::<f64>();
                let both = weights.iter().zip(&fixed);
                both.map(|(w, f)| scale * w + f).collect()
            };
            self.draws.iter().map(of).collect()
        };
        Ok(Some((mean, CsmfEstimate::from_draws(&draws, LEVEL)?)))
    }
}

/// How many deaths the model would learn from: those with a possible cause and not from injury.
pub fn in_model(records: &RecordSet, left_out: impl Fn(usize) -> Option<&'static str>) -> usize {
    let table = probbase();
    let (_, model) = prepare(table, &table.answers(records), left_out);
    model.as_ref().map_or(0, Data::deaths)
}

/// Runs InSilicoVA on checked records.
///
/// `left_out` says why a death cannot be used, if it cannot. `group` puts each death in one of
/// `groups` groups, for which the run keeps what it needs to give their shares. `go_on` hears of
/// the progress, and stops the run by answering no.
pub fn run(
    records: &RecordSet,
    left_out: impl Fn(usize) -> Option<&'static str>,
    group: impl Fn(usize) -> usize,
    groups: usize,
    settings: Settings,
    data: DataChecksum,
    mut go_on: impl FnMut(Progress) -> bool,
) -> Result<Run, RunError> {
    let k = settings.iterations;
    if !(1000..=100_000).contains(&k) || !k.is_multiple_of(100) {
        return Err(RunError::Iterations);
    }
    let table = probbase();
    let answers = table.answers(records);
    let (deaths, model) = prepare(table, &answers, left_out);
    let injuries = deaths
        .iter()
        .filter(|d| matches!(d, Death::Injury(_)))
        .count();
    let in_model = model.as_ref().map_or(0, Data::deaths);
    let n = in_model + injuries;
    if n == 0 {
        return Err(RunError::NoDeaths);
    }
    if (1..FEWEST).contains(&in_model) {
        return Err(RunError::Few(in_model));
    }

    let mut kept = Kept::new(&deaths, &group, groups);
    let mut convergence = Vec::new();
    let mut iterations = 0;
    let mut own = vec![0.0; 0];
    let mut intervals = Vec::new();
    let mut held = Vec::new();
    if let Some(model) = &model {
        let mut chain = Chain::new(model, settings.seed);
        let seed = Seed::new(settings.seed);
        // Each part goes on where the last stopped. Its first half finds the way (all of the
        // earlier parts, once there are any), and only its second half counts.
        for (lengthened, (from, to)) in [(k / 2, k), (k, 2 * k), (2 * k, 4 * k)]
            .into_iter()
            .enumerate()
        {
            kept.clear();
            chain.clear();
            while iterations < to {
                let keep = iterations >= from && (iterations + 1).is_multiple_of(THIN);
                chain.next(iterations < k / 2, keep);
                iterations += 1;
                if keep {
                    let part = in_model as f64 / n as f64;
                    let weight = |d| {
                        let mut at = seed.at(iterations as u64, Purpose::Weight, d as u64);
                        -libm::log(at.uniform()) as f32
                    };
                    kept.add(model, &chain, &deaths, &group, part, weight);
                }
                let progress = Progress {
                    done: iterations,
                    of: to,
                    lengthened,
                };
                if iterations.is_multiple_of(THIN) && !go_on(progress) {
                    return Err(RunError::Stopped);
                }
            }
            convergence = kept.convergence(model);
            if !settings.lengthen || settled_all(&convergence) {
                break;
            }
        }
        let kept_iterations = kept.shares.len() as f64;
        held = (0..LEVELS)
            .filter(|l| chain.held[*l] > 0)
            .map(|l| Held {
                grade: GRADES[LEVELS - 1 - l].0,
                part: chain.held[l] as f64 / kept_iterations,
                by_data: (chain.held[l] - chain.expected[l]) as f64 / kept_iterations,
            })
            .collect();
        intervals = chain.intervals(LEVEL);
        own = chain.total;
        own.iter_mut().for_each(|t| *t /= kept.shares.len() as f64);
    }

    // The deaths' own probabilities, and the sums for the groups.
    let mut results = Vec::with_capacity(deaths.len());
    let mut all = vec![0.0; CAUSES];
    for (i, (death, record)) in deaths.iter().zip(records.records()).enumerate() {
        all.fill(0.0);
        match death {
            Death::Out(why) => {
                results.push(RecordResult::not_assigned(record.id(), *why));
                continue;
            }
            Death::Injury(p) => all[EXTERNAL].copy_from_slice(p),
            Death::Model(d) => {
                let model = model.as_ref().expect("a death in the model");
                let width = model.causes.len();
                let own = &own[d * width..(d + 1) * width];
                for (c, p) in model.causes.iter().zip(own) {
                    all[internal(*c)] = *p;
                }
            }
        }
        let sums = &mut kept.groups.sums[group(i) * CAUSES..][..CAUSES];
        sums.iter_mut().zip(&all).for_each(|(s, p)| *s += p);
        let top = ReportingRule::TOP_CAUSE.apply(&all)?;
        results.push(RecordResult::assigned(record.id(), Some(all.clone()), top));
    }

    let mut external = [0.0; CAUSES];
    for death in &deaths {
        if let Death::Injury(p) = death {
            let of = external[EXTERNAL].iter_mut().zip(p);
            of.for_each(|(e, p)| *e += p / n as f64);
        }
    }
    let draws: Vec<Vec<f64>> = match kept.shares.is_empty() {
        true => vec![external.to_vec(); 2],
        false => {
            let of = |d: &Vec<f64>| {
                let mut out = external.to_vec();
                let model = model.as_ref().expect("draws come from the model");
                for (c, share) in model.causes.iter().zip(d) {
                    out[internal(*c)] = *share;
                }
                out
            };
            kept.shares.iter().map(of).collect()
        }
    };
    let intervals = Intervals {
        place: deaths
            .iter()
            .map(|d| match d {
                Death::Model(d) => Some(*d),
                _ => None,
            })
            .collect(),
        cause: (0..CAUSES)
            .map(|c| {
                let causes = &model.as_ref()?.causes;
                causes.iter().position(|k| internal(*k) == c)
            })
            .collect(),
        ends: intervals,
    };
    let list: &CauseList = causes();
    let metadata = RunMetadata::new(ALGORITHM, VERSION, data, Some(settings.seed))?
        .with_setting("iterations", k.to_string())?
        .with_setting("lengthen", if settings.lengthen { "yes" } else { "no" })?
        .with_setting("iterations run", iterations.to_string())?;
    let csmf = CsmfEstimate::from_draws(&draws, LEVEL)?;
    let own = (0..CAUSES).map(|c| {
        let of = kept.groups.sums.iter().skip(c).step_by(CAUSES);
        of.sum::<f64>() / n as f64
    });
    let agrees = agree(csmf.csmf().fractions(), own);
    Ok(Run {
        result: VaResult::new(metadata, list.clone(), results, csmf)?,
        groups: kept.groups,
        convergence,
        iterations,
        in_model,
        injuries,
        agrees,
        held,
        intervals,
    })
}

/// Whether the shares are close enough to those the deaths' own probabilities make ([`APART`]).
fn agree(shares: &[f64], own: impl Iterator<Item = f64>) -> bool {
    let apart = shares.iter().zip(own).map(|(a, b)| (a - b).abs());
    apart.sum::<f64>() / 2.0 <= APART
}

/// What is kept from every tenth iteration of the part that counts.
struct Kept {
    /// The shares of the model's causes among all the deaths analysed.
    shares: Vec<Vec<f64>>,
    groups: GroupDraws,
}

impl Kept {
    fn new(deaths: &[Death], group: &impl Fn(usize) -> usize, groups: usize) -> Self {
        let mut all = GroupDraws::new(groups);
        for (i, death) in deaths.iter().enumerate() {
            match death {
                Death::Out(_) => continue,
                Death::Injury(p) => {
                    let fixed = &mut all.fixed[group(i) * CAUSES..][..CAUSES][EXTERNAL];
                    fixed.iter_mut().zip(p).for_each(|(f, p)| *f += p);
                }
                Death::Model(_) => all.modelled[group(i)] += 1,
            }
            all.sizes[group(i)] += 1;
        }
        Self {
            shares: Vec::new(),
            groups: all,
        }
    }

    fn clear(&mut self) {
        self.shares.clear();
        self.groups.draws.clear();
    }

    fn add(
        &mut self,
        model: &Data,
        chain: &Chain,
        deaths: &[Death],
        group: &impl Fn(usize) -> usize,
        part: f64,
        weight: impl Fn(usize) -> f32,
    ) {
        self.shares.push(chain.share().map(|x| part * x).collect());
        let mut weights = vec![0.0; self.groups.fixed.len()];
        for (i, death) in deaths.iter().enumerate() {
            if let Death::Model(d) = death {
                let cause = model.causes[usize::from(chain.cause[*d])];
                weights[group(i) * CAUSES + internal(cause)] += weight(*d);
            }
        }
        self.groups.draws.push(weights);
    }

    fn convergence(&self, model: &Data) -> Vec<Convergence> {
        let n = self.shares.len() as f64;
        let of = |(k, c): (usize, &usize)| {
            let draws: Vec<f64> = self.shares.iter().map(|d| d[k]).collect();
            let share = draws.iter().sum::<f64>() / n;
            (share > CHECKED).then(|| Convergence {
                cause: internal(*c),
                share,
                test: settled(&draws),
            })
        };
        model.causes.iter().enumerate().filter_map(of).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_far_from_the_deaths_own_are_not_to_be_used() {
        let shares = [0.7, 0.2, 0.1];
        let with = |own: [f64; 3]| agree(&shares, own.into_iter());
        assert!(with(shares));
        assert!(with([0.35, 0.2, 0.45]));
        assert!(!with([0.25, 0.2, 0.55]));
    }
}
