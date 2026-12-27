//! The sampler against answers it did not make: a problem small enough to work out exactly, and
//! Geweke's joint distribution test (2004) on a larger one.
//!
//! Integrating the mean and the variance out of the model leaves, for the effects θ of C causes, the
//! density S^(−(C − 3) / 2), where S is the sum of their squared distances from their mean. The
//! levels are drawn everywhere here (`draw_all`), because the halfway rule is not part of the model.

use ava_stats::{Purpose, Seed, Stream};

use crate::chain::{Chain, HIGHEST, LOWEST, SHRINK, value};
use crate::prepare::{Data, LEVELS};

/// Which level each question has for each cause.
type Table = Vec<Vec<usize>>;

/// Deaths from their answers (`None`: not asked) and the causes each may have.
fn data(table: &Table, causes: usize, strength: f64, deaths: &[(u64, Vec<Option<bool>>)]) -> Data {
    let mut data = Data {
        causes: (0..causes).collect(),
        open: deaths.iter().map(|d| d.0).collect(),
        parts: Vec::new(),
        levels: Vec::new(),
        counts: vec![0; deaths.len() * 2 * LEVELS * causes],
        strength,
    };
    for (d, (_, answers)) in deaths.iter().enumerate() {
        let from = data.levels.len();
        data.levels.extend(0..2 * LEVELS as u8);
        data.parts.push(from..data.levels.len());
        for (levels, answer) in table.iter().zip(answers) {
            let Some(yes) = answer else { continue };
            for (c, l) in levels.iter().enumerate() {
                let row = d * 2 * LEVELS + l + if *yes { 0 } else { LEVELS };
                data.counts[row * causes + c] += 1;
            }
        }
    }
    data
}

/// The ordered levels, given how many answers are for and against each: log of the integral of
/// their density (but for a constant), and the mean of each.
fn ordered(strength: f64, answers: &[f64; 2 * LEVELS]) -> (f64, [f64; LEVELS]) {
    const N: usize = 4000;
    // Even steps of log p / (1 − p), which take the density p^a (1 − p)^b.
    let logit = |p: f64| (p / (1.0 - p)).ln();
    let (lo, hi) = (logit(LOWEST), logit(HIGHEST));
    let step = (hi - lo) / N as f64;
    let p: Vec<f64> = (0..=N)
        .map(|k| 1.0 / (1.0 + (-(lo + k as f64 * step)).exp()))
        .collect();
    let mut log = 0.0;
    let density: Vec<Vec<f64>> = (0..LEVELS)
        .map(|l| {
            let first = SHRINK * strength * value(l);
            let (a, b) = (first + answers[l], strength - first + answers[l + LEVELS]);
            let h: Vec<f64> = p.iter().map(|p| a * p.ln() + b * (-p).ln_1p()).collect();
            let top = h.iter().copied().fold(f64::MIN, f64::max);
            log += top;
            h.iter().map(|h| (h - top).exp()).collect()
        })
        .collect();
    // The integral up to each point, and from it, of a density times what the levels on that side add.
    let up = |f: &[f64], side: &[f64]| {
        let mut sum = 0.0;
        let mut out = vec![0.0; N + 1];
        for k in 0..N {
            sum += 0.5 * step * (f[k] * side[k] + f[k + 1] * side[k + 1]);
            out[k + 1] = sum;
        }
        out
    };
    let mut below = vec![vec![1.0; N + 1]];
    for f in &density {
        below.push(up(f, below.last().unwrap()));
    }
    let mut above = vec![1.0; N + 1];
    let mut means = [0.0; LEVELS];
    for l in (0..LEVELS).rev() {
        let mass = (0..=N).map(|k| density[l][k] * below[l][k] * above[k]);
        let (mut all, mut mean) = (0.0, 0.0);
        for (k, m) in mass.enumerate() {
            all += m;
            mean += m * p[k];
        }
        means[l] = mean / all;
        let back = |v: &[f64]| v.iter().rev().copied().collect::<Vec<_>>();
        above = back(&up(&back(&density[l]), &back(&above)));
    }
    (log + below[LEVELS][N].ln(), means)
}

/// The causes' effects, given how many deaths are certain to be from each, integrated out.
///
/// The mean of the effects can be fixed at 0, because only their differences count. Then, with N
/// deaths, (Σ exp θ)^−N is the integral over r of r^(N − 1) exp(−r Σ exp θ) / Γ(N), and for a given r and σ
/// the causes are independent. That leaves an integral over one effect, for each number of deaths,
/// and one over r and σ.
struct Effects {
    /// Of each point of the grid over r and σ: the log of its weight, and of the integral over one
    /// effect for 1, 2, … deaths.
    points: Vec<(f64, Vec<f64>)>,
}

impl Effects {
    /// For causes with up to `most` deaths, two more than any has.
    fn new(most: usize) -> Self {
        const FINE: usize = 400;
        let mut points = Vec::new();
        for i in 0..=100 {
            let sigma = (-7.0 + 0.21 * f64::from(i)).exp();
            let wide = (1.0 + sigma * sigma).sqrt();
            for j in -60..=60 {
                let log_r = 0.15 * f64::from(j) * wide;
                // x = θ + log r, over all that matters.
                let (lo, hi) = (
                    (log_r - 9.0 * sigma).max(-40.0),
                    (log_r + 9.0 * sigma).min(5.0),
                );
                if lo >= hi {
                    continue;
                }
                let step = (hi - lo) / FINE as f64;
                let mut sums = vec![0.0; most];
                for k in 0..=FINE {
                    let x = lo + k as f64 * step;
                    let z = (x - log_r) / sigma;
                    let mut mass = step * (-0.5 * z * z - x.exp()).exp() / sigma;
                    for s in &mut sums {
                        mass *= x.exp();
                        *s += mass;
                    }
                }
                // dσ² is σ² d(log σ), and dr / r is d(log r), but for constants.
                points.push((
                    (sigma * sigma * wide).ln(),
                    sums.iter().map(|s| s.ln()).collect(),
                ));
            }
        }
        Self { points }
    }

    /// Log of the integral, but for a constant.
    fn whole(&self, deaths: &[usize]) -> f64 {
        let logs = self.points.iter().map(|(w, logs)| {
            let of = deaths.iter().map(|n| logs[n - 1]);
            w + of.sum::<f64>()
        });
        let logs: Vec<f64> = logs.collect();
        let top = logs.iter().copied().fold(f64::MIN, f64::max);
        let sum: f64 = logs.iter().map(|l| (l - top).exp()).sum();
        top + sum.ln() - libm::lgamma(deaths.iter().sum::<usize>() as f64)
    }

    /// The same, and the mean of each share and of its square: a share is one more death.
    fn shares(&self, deaths: &[usize]) -> (f64, Vec<[f64; 2]>) {
        let whole = self.whole(deaths);
        let with = |c: usize, more: usize| {
            let mut deaths = deaths.to_vec();
            deaths[c] += more;
            (self.whole(&deaths) - whole).exp()
        };
        let of = (0..deaths.len()).map(|c| [with(c, 1), with(c, 2)]);
        (whole, of.collect())
    }
}

/// The mean of draws that follow from each other, and its standard error from 50 parts of them.
fn estimate(x: &[f64]) -> (f64, f64) {
    let part = x.len() / 50;
    let means: Vec<f64> = x
        .chunks_exact(part)
        .map(|c| c.iter().sum::<f64>() / part as f64)
        .collect();
    let mean = means.iter().sum::<f64>() / 50.0;
    let var = means.iter().map(|m| (m - mean).powi(2)).sum::<f64>() / 49.0;
    (mean, (var / 50.0).sqrt())
}

/// What the chain gives for each named quantity, against what it should be.
fn compare(all: &[(String, Vec<f64>, f64)]) {
    let (mut squares, mut far) = (0.0, 0);
    for (name, draws, want) in all {
        let (mean, error) = estimate(draws);
        let z = (mean - want) / error;
        println!("{name:22} {mean:.5} want {want:.5} error {error:.5} z {z:.2}");
        squares += z * z;
        far += usize::from(z.abs() > 4.5);
    }
    assert_eq!(far, 0);
    // They depend on each other, so this is a wide bound.
    assert!(squares / (all.len() as f64) < 2.5, "{squares}");
}

fn bits(cause: usize) -> u64 {
    1 << cause
}

/// One way to give the deaths their causes: the causes, the shares and their squares, the levels.
type Term = ([usize; 9], Vec<[f64; 2]>, [f64; LEVELS]);

/// Four causes, a death or two that can only be from each, three deaths that may be from any and one
/// that may be from two. The posterior is a sum over every way to give those four their causes, and
/// each term is worked out by adding up over a grid.
#[test]
fn the_sampler_finds_the_exact_posterior() {
    let strength = 40.0;
    let table: Table = vec![
        vec![0, 5, 9, 14],
        vec![12, 3, 7, 7],
        vec![9, 9, 11, 2],
        vec![6, 13, 1, 10],
        vec![10, 8, 12, 4],
    ];
    let (y, n) = (Some(true), Some(false));
    let deaths = vec![
        (bits(0), vec![n, y, y, None, n]),
        (bits(1), vec![n, n, None, y, y]),
        (bits(2), vec![y, n, y, n, y]),
        (bits(3), vec![y, None, n, y, n]),
        (bits(3), vec![y, y, n, y, n]),
        (0b1111, vec![n, y, y, n, None]),
        (0b1111, vec![None, y, n, y, y]),
        (0b1111, vec![y, n, None, n, n]),
        (0b0110, vec![n, n, y, y, n]),
    ];
    let data = data(&table, 4, strength, &deaths);

    let effects = Effects::new(10);
    let mut shares = std::collections::HashMap::new();
    let mut terms = Vec::new();
    'every: for code in 0..256_usize {
        let mut cause = [0, 1, 2, 3, 3, 0, 0, 0, 0];
        for (d, y) in cause[5..].iter_mut().enumerate() {
            *y = code >> (2 * d) & 3;
        }
        let mut answers = [0.0; 2 * LEVELS];
        let mut dead = [0; 4];
        for (d, &y) in cause.iter().enumerate() {
            if deaths[d].0 >> y & 1 == 0 {
                continue 'every;
            }
            dead[y] += 1;
            for (levels, a) in table.iter().zip(&deaths[d].1) {
                if let Some(yes) = a {
                    answers[levels[y] + if *yes { 0 } else { LEVELS }] += 1.0;
                }
            }
        }
        let new = || effects.shares(&dead);
        let (whole, share) = shares.entry(dead).or_insert_with(new).clone();
        let (log, levels) = ordered(strength, &answers);
        terms.push((log + whole, (cause, share, levels)));
    }
    let top = terms.iter().map(|t| t.0).fold(f64::MIN, f64::max);
    let total: f64 = terms.iter().map(|t| (t.0 - top).exp()).sum();
    let mean = |of: &dyn Fn(&Term) -> f64| -> f64 {
        let each = terms.iter().map(|t| (t.0 - top).exp() * of(&t.1));
        each.sum::<f64>() / total
    };

    let mut chain = Chain::new(&data, 5);
    chain.draw_all = true;
    let mut all = Vec::new();
    for c in 0..4 {
        all.push((format!("share {c}"), Vec::new(), mean(&|t| t.1[c][0])));
        all.push((
            format!("share {c} squared"),
            Vec::new(),
            mean(&|t| t.1[c][1]),
        ));
        for d in 5..9 {
            let want = mean(&|t| f64::from(t.0[d] == c));
            all.push((format!("death {d} from {c}"), Vec::new(), want));
        }
    }
    for l in 0..LEVELS {
        all.push((format!("level {l}"), Vec::new(), mean(&|t| t.2[l])));
    }
    // What hardly ever happens has no useful standard error.
    all.retain(|(name, _, want)| *want > 5e-4 || !name.starts_with("death"));
    for t in 0..101_000 {
        chain.next(t < 1000, false);
        if t < 1000 {
            continue;
        }
        let share: Vec<f64> = chain.share().collect();
        let level = chain.level_values();
        for (name, draws, _) in &mut all {
            let word: Vec<&str> = name.split(' ').collect();
            let k: usize = word[1].parse().unwrap();
            draws.push(match word[..] {
                ["share", _] => share[k],
                ["share", ..] => share[k] * share[k],
                ["level", _] => level[k],
                _ => f64::from(usize::from(chain.cause[k]).to_string() == word[3]),
            });
        }
    }
    compare(&all);
}

/// Geweke's test: twelve causes, sixty questions of every level, eighty deaths. The chain takes
/// turns with new answers drawn from its own parameters and causes. If each step is right, the
/// parameters then keep the distribution they have before any answer is seen, which is known: the
/// ordered levels', and that of the shares given the deaths whose cause is certain.
///
/// `cargo test --release -p ava-insilico --lib -- --ignored --nocapture new_answers`.
#[test]
#[ignore = "slow; run it when the sampler changes"]
fn new_answers_and_the_chain_keep_the_prior() {
    const C: usize = 12;
    let strength = 100.0;
    let mut s = Seed::new(77).at(0, Purpose::Weight, 0);
    let below = |n: usize, s: &mut Stream| (s.uniform() * n as f64) as usize;
    let table: Table = (0..60)
        .map(|_| (0..C).map(|_| below(LEVELS, &mut s)).collect())
        .collect();
    let certain: [usize; C] = [1, 2, 3, 4, 1, 2, 3, 5, 8, 1, 2, 6];
    let mut deaths: Vec<(u64, Vec<Option<bool>>)> = Vec::new();
    for (c, n) in certain.iter().enumerate() {
        deaths.extend((0..*n).map(|_| (bits(c), Vec::new())));
    }
    deaths.extend((0..42).map(|_| (bits(C) - 1, Vec::new())));
    // One question in ten was answered.
    let asked: Vec<Vec<bool>> = deaths
        .iter()
        .map(|_| table.iter().map(|_| s.uniform() < 0.1).collect())
        .collect();
    let mut answer = |cause: &[u8], level: &[f64; LEVELS]| {
        for ((death, asked), y) in deaths.iter_mut().zip(&asked).zip(cause) {
            let of = asked.iter().zip(&table);
            let of = of.map(|(asked, l)| asked.then(|| s.uniform() < level[l[usize::from(*y)]]));
            death.1 = of.collect();
        }
        data(&table, C, strength, &deaths)
    };

    let (_, shares) = Effects::new(10).shares(&certain);
    let (_, levels) = ordered(strength, &[0.0; 2 * LEVELS]);

    let mut cause: Vec<u8> = Vec::new();
    for (c, n) in certain.iter().enumerate() {
        cause.extend((0..*n).map(|_| c as u8));
    }
    cause.extend((0..42).map(|d| (d % C) as u8));
    let mut now = answer(
        &cause,
        &std::array::from_fn(|l| value(l).clamp(LOWEST, HIGHEST)),
    );
    // Between two iterations the chain rests on no data.
    static NONE: Data = Data {
        causes: Vec::new(),
        open: Vec::new(),
        parts: Vec::new(),
        levels: Vec::new(),
        counts: Vec::new(),
        strength: 0.0,
    };
    let mut state = Chain::new(&now, 9).on(&NONE);
    state.draw_all = true;
    let mut all: Vec<(String, Vec<f64>, f64)> = Vec::new();
    for (c, [share, square]) in shares.into_iter().enumerate() {
        all.push((format!("share {c}"), Vec::new(), share));
        all.push((format!("share {c} squared"), Vec::new(), square));
    }
    for (l, want) in levels.iter().enumerate() {
        all.push((format!("level {l}"), Vec::new(), *want));
    }
    for t in 0..61_000 {
        let mut chain = state.on(&now);
        chain.next(t < 1000, false);
        let (p, level) = (chain.share().collect::<Vec<_>>(), chain.level_values());
        if t >= 1000 {
            for c in 0..C {
                all[2 * c].1.push(p[c]);
                all[2 * c + 1].1.push(p[c] * p[c]);
            }
            for l in 0..LEVELS {
                all[2 * C + l].1.push(level[l]);
            }
        }
        let next = answer(&chain.cause, &level);
        state = chain.on(&NONE);
        now = next;
    }
    compare(&all);
}

/// Which levels are set halfway, and whether the answers or the prior alone ask for it.
#[test]
fn a_level_set_halfway_by_the_prior_alone_is_not_put_down_to_the_answers() {
    // Every question has the level D for every cause; no death was asked anything, or all said yes.
    let deep = (0..LEVELS).find(|l| value(*l) == 5e-4).unwrap();
    let table = vec![vec![deep; 3]; 40];
    let held = |answer: Option<bool>, strength: f64| {
        let deaths = vec![(0b111, vec![answer; 40]); 50];
        let data = data(&table, 3, strength, &deaths);
        let mut chain = Chain::new(&data, 1);
        for _ in 0..200 {
            chain.next(false, true);
        }
        (chain.held, chain.expected)
    };
    // A weak prior leaves room for every level. A strong one leaves none for "never", because the
    // experts' value lies below the lowest a level can be.
    assert_eq!(held(None, 50.0), ([0; LEVELS], [0; LEVELS]));
    let (all, expected) = held(None, 1e6);
    assert_eq!(all[0], 200);
    assert_eq!(all, expected);
    // The same prior as the first, and answers that a level so low cannot explain.
    let (all, expected) = held(Some(true), 50.0);
    assert!(all[deep] > 150, "{all:?}");
    assert_eq!(expected, [0; LEVELS]);
}
