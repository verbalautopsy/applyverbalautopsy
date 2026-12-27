//! AVA against R's InSilicoVA 1.4.2 (`fixtures/insilicova`): the same 200 deaths, 20 seeds of R's.

use ava_core::{RecordSet, Response, VaRecord};
use ava_data::{causes, probbase};
use rayon::prelude::*;

use crate::chain::Chain;
use crate::prepare::{Data, Death, EXTERNAL, LEVELS, internal, prepare};

/// The answers after R's own check, as InSilicoVA calls it.
const CHECKED: &str =
    include_str!("../../../fixtures/datacheck5/randomva5_insilico_check_true_output.csv");
const CSMF: &str = include_str!("../../../fixtures/insilicova/csmf.csv");
const SEEDS: &str = include_str!("../../../fixtures/insilicova/seeds.csv");
const LEVEL_VALUES: &str = include_str!("../../../fixtures/insilicova/levels.csv");
const PEOPLE: &str = include_str!("../../../fixtures/insilicova/individual.csv");
const TOP: &str = include_str!("../../../fixtures/insilicova/top.csv");

fn rows(text: &str) -> Vec<Vec<String>> {
    let mut r = csv::Reader::from_reader(text.as_bytes());
    let of = |r: csv::Result<csv::StringRecord>| r.unwrap().iter().map(str::to_owned).collect();
    r.records().map(of).collect()
}

fn numbers(row: &[String]) -> Vec<f64> {
    row.iter().map(|x| x.parse().unwrap()).collect()
}

fn records() -> RecordSet {
    let mut reader = csv::Reader::from_reader(CHECKED.as_bytes());
    let head = reader.headers().unwrap().clone();
    let of = |v: &str| match v {
        "1" => Response::Yes,
        "0" => Response::No,
        _ => Response::Missing,
    };
    let all = reader.records().map(|r| {
        let r = r.unwrap();
        VaRecord::new(&r[0], r.iter().skip(1).map(of).collect()).unwrap()
    });
    let names = head.iter().skip(1).map(str::to_owned).collect();
    RecordSet::new(names, all.collect()).unwrap()
}

struct Means {
    csmf: Vec<f64>,
    lower: Vec<f64>,
    upper: Vec<f64>,
    levels: Vec<f64>,
    people: Vec<Vec<f64>>,
}

fn sample(deaths: &[Death], data: &Data, seed: u64, draw_all: bool) -> Means {
    const N: usize = 20_000;
    let mut chain = Chain::new(data, seed);
    chain.draw_all = draw_all;
    let mut shares = vec![Vec::new(); data.causes.len()];
    let mut levels = vec![0.0; LEVELS];
    for t in 0..N {
        let keep = t >= N / 2 && t % 10 == 9;
        chain.next(t < N / 2, keep);
        if keep {
            shares
                .iter_mut()
                .zip(chain.share())
                .for_each(|(s, x)| s.push(x));
            let of = levels.iter_mut().zip(chain.level_values());
            of.for_each(|(l, x)| *l += x / 1000.0);
        }
    }
    let part = data.deaths() as f64 / deaths.len() as f64;
    let mut out = Means {
        csmf: vec![0.0; 61],
        lower: vec![0.0; 61],
        upper: vec![0.0; 61],
        levels,
        people: vec![vec![0.0; 61]; deaths.len()],
    };
    for (s, c) in shares.iter_mut().zip(&data.causes) {
        let c = internal(*c);
        out.csmf[c] = part * s.iter().sum::<f64>() / 1000.0;
        s.sort_by(f64::total_cmp);
        out.lower[c] = part * ava_core_quantile(s, 0.025);
        out.upper[c] = part * ava_core_quantile(s, 0.975);
    }
    let width = data.causes.len();
    for (person, death) in out.people.iter_mut().zip(deaths) {
        match death {
            Death::Injury(p) => {
                person[EXTERNAL].copy_from_slice(p);
                for (c, p) in EXTERNAL.zip(p) {
                    out.csmf[c] += p / deaths.len() as f64;
                }
            }
            Death::Model(d) => {
                let own = &chain.total[d * width..(d + 1) * width];
                for (c, t) in data.causes.iter().zip(own) {
                    person[internal(*c)] = t / 1000.0;
                }
            }
            Death::Out(why) => panic!("{why}"),
        }
    }
    out
}

/// The 2.5% point as R's `quantile` gives it.
fn ava_core_quantile(sorted: &[f64], p: f64) -> f64 {
    let h = (sorted.len() - 1) as f64 * p;
    let k = h.floor() as usize;
    sorted[k] + (h - k as f64) * (sorted[(k + 1).min(sorted.len() - 1)] - sorted[k])
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f64>() / 2.0
}

fn top(p: &[f64]) -> usize {
    (0..p.len()).fold(0, |best, k| if p[k] > p[best] { k } else { best })
}

/// The sampler gives R's answers.
#[test]
fn the_sampler_gives_rs_answers() {
    let records = records();
    let answers = probbase().answers(&records);
    let (deaths, data) = prepare(probbase(), &answers, |_| None);
    let data = data.unwrap();
    // Read from R's fit: 12 injury deaths, and a prior strength of 68,808.
    assert_eq!((deaths.len(), data.deaths()), (200, 188));
    assert_eq!(data.strength, 68_808.0);

    let ours: Vec<Means> = (1..=8)
        .into_par_iter()
        .map(|seed| sample(&deaths, &data, seed, false))
        .collect();
    let n = ours.len() as f64;
    let mean = |of: &dyn Fn(&Means) -> f64| ours.iter().map(of).sum::<f64>() / n;

    // The CSMFs, all seeds together, against how far R's seeds are from each other.
    let theirs: Vec<Vec<f64>> = rows(SEEDS).iter().map(|r| numbers(&r[1..])).collect();
    let (mut apart, mut pairs) = (0.0, 0.0);
    for (k, a) in theirs.iter().enumerate() {
        for b in &theirs[k + 1..] {
            apart += distance(a, b);
            pairs += 1.0;
        }
    }
    let pooled: Vec<f64> = (0..61)
        .map(|c| theirs.iter().map(|t| t[c]).sum::<f64>() / theirs.len() as f64)
        .collect();
    let mine: Vec<f64> = (0..61).map(|c| mean(&|m| m.csmf[c])).collect();
    let (far, spread) = (distance(&mine, &pooled), apart / pairs);
    println!("CSMFs: {far:.4} from R's; R's seeds are {spread:.4} from each other");
    assert!(far < spread / 2.0);

    // Each cause's mean and interval ends lie in the range of R's seeds, widened by a little.
    let mut outside = Vec::new();
    for (c, r) in rows(CSMF).iter().enumerate() {
        assert_eq!(r[0], causes().get(c).unwrap().label);
        let v = numbers(&r[1..]);
        for (what, x, least, most) in [
            ("mean", mine[c], v[1], v[2]),
            ("lower", mean(&|m| m.lower[c]), v[7], v[8]),
            ("upper", mean(&|m| m.upper[c]), v[13], v[14]),
        ] {
            if !EXTERNAL.contains(&c) && (x < least - 0.004 || x > most + 0.004) {
                outside.push(format!(
                    "{} {what}: {x:.4}, R {least:.4} to {most:.4}",
                    r[0]
                ));
            }
        }
        if EXTERNAL.contains(&c) {
            assert!(
                (mine[c] - v[0]).abs() < 1e-9,
                "{}: {} {}",
                r[0],
                mine[c],
                v[0]
            );
        }
    }
    println!("outside: {outside:#?}");
    assert!(outside.len() <= 2, "{outside:#?}");

    // The grades' probabilities.
    for r in rows(LEVEL_VALUES) {
        let level = ava_data::GRADES
            .iter()
            .rev()
            .position(|(g, _)| *g == r[0])
            .unwrap();
        let v = numbers(&r[1..]);
        let x = mean(&|m| m.levels[level]);
        println!(
            "{:3} {x:.6} R {:.6} ({:.6} to {:.6})",
            r[0], v[0], v[1], v[2]
        );
        assert!((x / v[0] - 1.0).abs() < 0.03, "{}: {x}, R {}", r[0], v[0]);
    }

    // The deaths' top causes, against how often R's seeds agree with each other.
    // R puts the deaths from injury last.
    let place = |id: &str| records.records().iter().position(|r| r.id() == id).unwrap();
    let tops: Vec<Vec<String>> = rows(TOP);
    let name = |c: usize| causes().get(c).unwrap().label.as_str();
    let (mut agree, mut among) = (0.0, 0.0);
    for r in &tops {
        for m in &ours {
            let ours = name(top(&m.people[place(&r[0])]));
            agree += r[1..].iter().filter(|t| *t == ours).count() as f64;
        }
        for (a, x) in r[1..].iter().enumerate() {
            among += r[a + 2..].iter().filter(|y| *y == x).count() as f64;
        }
    }
    let (agree, among) = (agree / (200.0 * 20.0 * n), among / (200.0 * 190.0));
    println!("top causes: {agree:.4} with R; R's seeds {among:.4} with each other");
    assert!(agree > among - 0.01);
    let people = rows(PEOPLE);
    let far: f64 = people
        .iter()
        .map(|r| {
            let k = place(&r[0]);
            let of = |c| mean(&|m: &Means| m.people[k][c]);
            distance(&(0..61).map(of).collect::<Vec<_>>(), &numbers(&r[1..]))
        })
        .sum::<f64>()
        / 200.0;
    println!("each death's probabilities: {far:.4} from R's, on average");
    assert!(far < 0.03);
}

/// What drawing every level (F-164) would do to the answers on R's own example deaths. For the notes, not a check:
/// `cargo test -p ava-insilico --lib -- --ignored --nocapture what_drawing`.
#[test]
#[ignore = "a measurement, not a check"]
fn what_drawing_every_level_changes() {
    let answers = probbase().answers(&records());
    let (deaths, data) = prepare(probbase(), &answers, |_| None);
    let data = data.unwrap();
    let runs = |draw_all| -> Vec<Means> {
        let seeds = (1..=8).into_par_iter();
        seeds.map(|s| sample(&deaths, &data, s, draw_all)).collect()
    };
    let (with, without) = (runs(false), runs(true));
    let mean = |r: &[Means], of: &dyn Fn(&Means) -> f64| r.iter().map(of).sum::<f64>() / 8.0;
    let csmf = |r: &[Means]| (0..61).map(|c| mean(r, &|m| m.csmf[c])).collect::<Vec<_>>();
    let (a, b) = (csmf(&with), csmf(&without));
    println!("CSMFs {:.4} apart", distance(&a, &b));
    let mut order: Vec<usize> = (0..61).collect();
    order.sort_by(|&x, &y| (b[y] - a[y]).abs().total_cmp(&(b[x] - a[x]).abs()));
    for c in &order[..6] {
        let name = &causes().get(*c).unwrap().label;
        println!(
            "{name}: {:.3} as shipped, {:.3} with every level drawn",
            a[*c], b[*c]
        );
    }
    let first = |r: &[Means], k: usize| {
        let p: Vec<f64> = (0..61).map(|c| mean(r, &|m| m.people[k][c])).collect();
        top(&p)
    };
    let moved = (0..200).filter(|&k| first(&with, k) != first(&without, k));
    println!("top causes changed: {} of 200", moved.count());
    for l in 0..LEVELS {
        let (x, y) = (
            mean(&with, &|m| m.levels[l]),
            mean(&without, &|m| m.levels[l]),
        );
        println!("level {l}: {x:.6} {y:.6}");
    }
}

/// The intervals are the 2.5% and 97.5% points of the probabilities the kept iterations used,
/// taken here from how each iteration changed the totals.
#[test]
fn the_deaths_intervals_are_those_of_the_kept_iterations() {
    let records = records();
    let answers = probbase().answers(&records);
    let (_, data) = prepare(probbase(), &answers, |_| None);
    let data = data.unwrap();
    let mut chain = Chain::new(&data, 1);
    let mut seen: Vec<Vec<f64>> = vec![Vec::new(); chain.total.len()];
    for t in 0..1000 {
        let before = chain.total.clone();
        let keep = t >= 500 && t % 10 == 9;
        chain.next(t < 500, keep);
        if keep {
            let now = chain.total.iter().zip(&before).map(|(a, b)| a - b);
            seen.iter_mut().zip(now).for_each(|(s, p)| s.push(p));
        }
    }
    let ends = chain.intervals(0.95);
    assert_eq!(ends.len(), seen.len());
    let mut wide = 0;
    for ([lower, upper], mut p) in ends.into_iter().zip(seen) {
        assert_eq!(p.len(), 50);
        p.sort_by(f64::total_cmp);
        assert!((lower - ava_core_quantile(&p, 0.025)).abs() < 1e-9);
        assert!((upper - ava_core_quantile(&p, 0.975)).abs() < 1e-9);
        wide += usize::from(upper - lower > 0.05);
    }
    assert!(wide > 100, "{wide}");
}
