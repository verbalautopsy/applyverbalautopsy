//! The sampler: one iteration of the chain (Algorithm 5 of the description).

use ava_core::numeric::quantile_type7;
use ava_data::GRADES;
use ava_stats::{Purpose, RestrictedBeta, Seed, inverse_gamma, normal, pick};
use rayon::prelude::*;

use crate::prepare::{Data, LEVELS};

/// Every grade's probability stays within these.
pub const LOWEST: f64 = 1e-4;
pub const HIGHEST: f64 = 0.9999;
/// The experts' values count for this much of the prior's strength.
pub const SHRINK: f64 = 0.99;
/// Iterations between changes of the step sizes, and how often a step should be taken.
const BATCH: u64 = 50;
const TAKEN: f64 = 0.44;
/// A level is not drawn when less than this share of its distribution lies between its neighbours.
const NOTHING: f64 = 1e-8;
/// Deaths a thread takes at a time.
const CHUNK: usize = 128;

/// The value the experts gave each level; "never" counts as one in a million.
pub fn value(level: usize) -> f64 {
    match level {
        0 => 1e-6,
        l => GRADES[LEVELS - 1 - l].1,
    }
}

/// Deaths by level and answer, and deaths by cause.
#[derive(Clone)]
struct Tally {
    answers: [u64; 2 * LEVELS],
    causes: [u64; 64],
}

/// What a kept iteration used to work out each death's probabilities.
struct Draw {
    logs: [f64; 2 * LEVELS],
    log_share: Vec<f64>,
}

pub struct Chain<'a> {
    data: &'a Data,
    seed: Seed,
    iteration: u64,
    /// log P and log(1 − P) for each level, in the order of [`Data::levels`].
    logs: [f64; 2 * LEVELS],
    /// The causes' effects, and log of each one's share.
    theta: Vec<f64>,
    log_share: Vec<f64>,
    mu: f64,
    sigma2: f64,
    /// Each cause's step size, and how often it was taken in this batch.
    step: Vec<f64>,
    taken: Vec<u32>,
    /// Each death's cause, as a place in [`Data::causes`].
    pub cause: Vec<u8>,
    /// For each death, the sum over the kept iterations of its probabilities.
    pub total: Vec<f64>,
    /// One for each kept iteration.
    draws: Vec<Draw>,
    tally: Tally,
    /// For each level, the kept iterations that set it halfway between its neighbours.
    pub held: [usize; LEVELS],
    /// Those of [`Chain::held`] that the prior alone asks for, whatever the answers are.
    pub expected: [usize; LEVELS],
    /// Draws every level, to measure what that would change (F-164).
    #[cfg(test)]
    pub draw_all: bool,
}

impl<'a> Chain<'a> {
    pub fn new(data: &'a Data, seed: u64) -> Self {
        let n = data.causes.len();
        // The levels start at the experts' values, moved inside the bounds where they are not.
        let mut p = [0.0; LEVELS];
        for l in 0..LEVELS {
            let least = if l == 0 { LOWEST } else { p[l - 1] } * 1.05;
            p[l] = value(l).max(least).min(0.5 * (value(LEVELS - 2) + HIGHEST));
        }
        let mut logs = [0.0; 2 * LEVELS];
        for (l, p) in p.iter().enumerate() {
            (logs[l], logs[l + LEVELS]) = (libm::log(*p), libm::log1p(-p));
        }
        let mut chain = Self {
            data,
            seed: Seed::new(seed),
            iteration: 0,
            logs,
            theta: vec![0.0; n],
            log_share: vec![-libm::log(n as f64); n],
            mu: 0.0,
            sigma2: 1.0,
            step: vec![0.5; n],
            taken: vec![0; n],
            cause: vec![0; data.deaths()],
            total: vec![0.0; n * data.deaths()],
            draws: Vec::new(),
            tally: Tally::empty(),
            held: [0; LEVELS],
            expected: [0; LEVELS],
            #[cfg(test)]
            draw_all: false,
        };
        // The effects start at the causes the deaths get when every cause is as common. Were they all
        // equal, their variance would be drawn next to nothing, and hold them there.
        chain.causes(false);
        let start = chain
            .tally
            .causes
            .iter()
            .map(|k| libm::log(*k as f64 + 0.5));
        chain.theta.iter_mut().zip(start).for_each(|(x, s)| *x = s);
        chain.centre();
        chain.set_shares();
        chain
    }

    /// One iteration. `adapt` while the chain is still finding its step sizes; `keep` to add the
    /// deaths' probabilities to their totals.
    pub fn next(&mut self, adapt: bool, keep: bool) {
        self.iteration += 1;
        self.levels(keep);
        self.causes(keep);
        self.shares();
        self.spread();
        if self.iteration.is_multiple_of(BATCH) {
            if adapt {
                let rate = 2.0 / ((self.iteration / BATCH) as f64).sqrt();
                for (step, taken) in self.step.iter_mut().zip(&self.taken) {
                    let often = f64::from(*taken) / BATCH as f64;
                    *step = (*step * libm::exp((often - TAKEN) * rate)).clamp(1e-4, 10.0);
                }
            }
            self.taken.fill(0);
        }
    }

    /// Forgets what was kept.
    pub fn clear(&mut self) {
        self.total.fill(0.0);
        self.held.fill(0);
        self.expected.fill(0);
        self.draws.clear();
    }

    /// Where the middle `level` of the kept iterations puts each death's probabilities: the lower
    /// and the upper end for each cause, in the order of [`Chain::total`].
    ///
    /// They are worked out again from the draws, because keeping them all would take gigabytes.
    pub fn intervals(&self, level: f64) -> Vec<[f64; 2]> {
        let (n, kept) = (self.data.causes.len(), self.draws.len());
        let ends = [0.5 * (1.0 - level), 0.5 * (1.0 + level)];
        let mut out = vec![[0.0; 2]; self.total.len()];
        let room = || (vec![0.0; n], vec![0.0; n * kept]);
        out.par_chunks_mut(n)
            .enumerate()
            .for_each_init(room, |(p, all), (i, out)| {
                for (t, draw) in self.draws.iter().enumerate() {
                    probabilities(self.data, i, &draw.logs, &draw.log_share, p);
                    for (c, p) in p.iter().enumerate() {
                        all[c * kept + t] = *p;
                    }
                }
                for (out, of) in out.iter_mut().zip(all.chunks_mut(kept)) {
                    of.sort_unstable_by(f64::total_cmp);
                    *out = ends.map(|e| quantile_type7(of, e).expect("draws were kept"));
                }
            });
        out
    }

    /// The share of each of [`Data::causes`].
    pub fn share(&self) -> impl Iterator<Item = f64> {
        self.log_share.iter().map(|x| libm::exp(*x))
    }

    /// The probability of each level, from "never" to "always".
    #[cfg(test)]
    pub fn level_values(&self) -> [f64; LEVELS] {
        std::array::from_fn(|l| libm::exp(self.logs[l]))
    }

    /// The same chain on other data, with the same deaths and causes.
    #[cfg(test)]
    pub fn on(self, data: &Data) -> Chain<'_> {
        let n = data.causes.len();
        let mut tally = Tally::empty();
        for (i, part) in data.parts.iter().enumerate() {
            let y = usize::from(self.cause[i]);
            tally.causes[y] += 1;
            for k in part.clone() {
                tally.answers[usize::from(data.levels[k])] += u64::from(data.counts[k * n + y]);
            }
        }
        Chain {
            data,
            tally,
            seed: self.seed,
            iteration: self.iteration,
            logs: self.logs,
            theta: self.theta,
            log_share: self.log_share,
            mu: self.mu,
            sigma2: self.sigma2,
            step: self.step,
            taken: self.taken,
            cause: self.cause,
            total: self.total,
            draws: self.draws,
            held: self.held,
            expected: self.expected,
            draw_all: self.draw_all,
        }
    }

    /// Draws each level between its neighbours. Where the data want it far beyond one of them, it is
    /// set halfway instead. This is the existing software's rule. AVA keeps it, because on real deaths
    /// drawing gives worse shares (DR-056), and counts how often it happens.
    ///
    /// It is a sign that the experts' order does not fit the data only where the prior alone would
    /// have left room to draw. For "never" it does not from a few hundred deaths up: [`LOWEST`] lies
    /// above the experts' value, and the prior is stronger the more deaths there are.
    fn levels(&mut self, keep: bool) {
        let m = self.data.strength;
        for l in 0..LEVELS {
            let first = SHRINK * m * value(l);
            let bound = |l: usize| libm::exp(self.logs[l]);
            let t = RestrictedBeta {
                a: first + self.tally.answers[l] as f64,
                b: m - first + self.tally.answers[l + LEVELS] as f64,
                lo: if l == 0 { LOWEST } else { bound(l - 1) },
                hi: if l + 1 == LEVELS {
                    HIGHEST
                } else {
                    bound(l + 1)
                },
            };
            let halfway = t.holds_less_than(NOTHING);
            #[cfg(test)]
            let halfway = halfway && !self.draw_all;
            if halfway {
                let p = 0.5 * (t.lo + t.hi);
                (self.logs[l], self.logs[l + LEVELS]) = (libm::log(p), libm::log1p(-p));
                if keep {
                    let prior = RestrictedBeta {
                        a: first,
                        b: m - first,
                        ..t
                    };
                    self.held[l] += 1;
                    self.expected[l] += usize::from(prior.holds_less_than(NOTHING));
                }
                continue;
            }
            let mut s = self.seed.at(self.iteration, Purpose::Level, l as u64);
            // Where nothing can be drawn, the level stays as it is.
            if let Some(logs) = t.draw(&mut s) {
                (self.logs[l], self.logs[l + LEVELS]) = logs;
            }
        }
    }

    fn causes(&mut self, keep: bool) {
        if keep {
            self.draws.push(Draw {
                logs: self.logs,
                log_share: self.log_share.clone(),
            });
        }
        let n = self.data.causes.len();
        let (data, seed, t) = (self.data, self.seed, self.iteration);
        let (logs, log_share) = (&self.logs, &self.log_share);
        self.tally = self
            .cause
            .par_chunks_mut(CHUNK)
            .zip(self.total.par_chunks_mut(CHUNK * n))
            .enumerate()
            .map(|(chunk, (causes, totals))| {
                let mut tally = Tally::empty();
                let mut p = [0.0; 64];
                let p = &mut p[..n];
                let of = causes.iter_mut().zip(totals.chunks_mut(n)).enumerate();
                for (k, (cause, total)) in of {
                    let i = chunk * CHUNK + k;
                    probabilities(data, i, logs, log_share, p);
                    let mut s = seed.at(t, Purpose::Cause, i as u64);
                    let y = pick(p, &mut s);
                    *cause = y as u8;
                    tally.causes[y] += 1;
                    for part in data.parts[i].clone() {
                        tally.answers[usize::from(data.levels[part])] +=
                            u64::from(data.counts[part * n + y]);
                    }
                    if keep {
                        total.iter_mut().zip(&*p).for_each(|(t, p)| *t += p);
                    }
                }
                tally
            })
            .reduce(Tally::empty, Tally::add);
    }

    /// Moving every effect by the same amount changes no share. This keeps them about 0.
    fn centre(&mut self) {
        let mean = self.theta.iter().sum::<f64>() / self.theta.len() as f64;
        self.theta.iter_mut().for_each(|x| *x -= mean);
    }

    fn spread(&mut self) {
        let n = self.theta.len() as f64;
        self.centre();
        let mut s = self.seed.at(self.iteration, Purpose::Spread, 0);
        self.mu = (self.sigma2 / n).sqrt() * normal(&mut s);
        let squares: f64 = self.theta.iter().map(|x| (x - self.mu).powi(2)).sum();
        // With one or two causes the shape would not be positive. No real file has so few.
        let shape = (0.5 * n - 1.0).max(0.5);
        self.sigma2 = inverse_gamma(shape, 0.5 * squares.max(1e-9), &mut s).clamp(1e-9, 1e9);
    }

    fn shares(&mut self) {
        let n = self.data.deaths() as f64;
        // Exponentials are taken of the distance from the largest effect, so that none overflows.
        let top = self.top();
        let exp = |x: f64| libm::exp(x - top);
        let mut sum: f64 = self.theta.iter().map(|x| exp(*x)).sum();
        for c in 0..self.theta.len() {
            let mut s = self.seed.at(self.iteration, Purpose::Share, c as u64);
            let old = self.theta[c];
            let new = old + self.step[c] * normal(&mut s);
            let new_sum = (sum + (exp(new) - exp(old))).max(f64::MIN_POSITIVE);
            let dead = self.tally.causes[c] as f64;
            let ratio = dead * (new - old) - n * libm::log(new_sum / sum)
                + ((old - self.mu).powi(2) - (new - self.mu).powi(2)) / (2.0 * self.sigma2);
            if libm::log(s.uniform()) < ratio {
                self.theta[c] = new;
                sum = new_sum;
                self.taken[c] += 1;
            }
        }
        self.set_shares();
    }

    fn top(&self) -> f64 {
        self.theta.iter().copied().fold(f64::NEG_INFINITY, f64::max)
    }

    /// The shares that belong to the effects, added up afresh so that rounding never builds up.
    fn set_shares(&mut self) {
        let top = self.top();
        let sum: f64 = self.theta.iter().map(|x| libm::exp(x - top)).sum();
        for (share, x) in self.log_share.iter_mut().zip(&self.theta) {
            *share = x - top - libm::log(sum);
        }
    }
}

/// The probability of each cause for death `i`, given everything else.
fn probabilities(
    data: &Data,
    i: usize,
    logs: &[f64; 2 * LEVELS],
    log_share: &[f64],
    p: &mut [f64],
) {
    let n = p.len();
    p.copy_from_slice(log_share);
    for part in data.parts[i].clone() {
        let weight = logs[usize::from(data.levels[part])];
        let counts = &data.counts[part * n..(part + 1) * n];
        for (p, c) in p.iter_mut().zip(counts) {
            *p += weight * f64::from(*c);
        }
    }
    let open = data.open[i];
    for (c, p) in p.iter_mut().enumerate() {
        if open >> c & 1 == 0 {
            *p = f64::NEG_INFINITY;
        }
    }
    let top = p.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut sum = 0.0;
    for p in &mut *p {
        // Below this a cause adds nothing to the sum in double precision.
        *p = if *p - top < -40.0 {
            0.0
        } else {
            libm::exp(*p - top)
        };
        sum += *p;
    }
    p.iter_mut().for_each(|p| *p /= sum);
}

impl Tally {
    fn empty() -> Self {
        Self {
            answers: [0; 2 * LEVELS],
            causes: [0; 64],
        }
    }

    fn add(mut self, other: Self) -> Self {
        let of = |a: &mut [u64], b: &[u64]| a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        of(&mut self.answers, &other.answers);
        of(&mut self.causes, &other.causes);
        self
    }
}
