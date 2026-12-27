//! A whole run, as the program makes it, on R's 200 example deaths.

use ava_core::{DataChecksum, RecordSet, Response, VaRecord};
use ava_insilico::{Run, RunError, Settings, run};

const CHECKED: &str = include_str!("../../../fixtures/interva5/randomva5_checked.csv");

fn records(n: usize) -> RecordSet {
    let mut reader = csv::Reader::from_reader(CHECKED.as_bytes());
    let head = reader.headers().unwrap().clone();
    let of = |v: &str| match v {
        "1" => Response::Yes,
        "0" => Response::No,
        _ => Response::Missing,
    };
    let all = reader.records().take(n).map(|r| {
        let r = r.unwrap();
        VaRecord::new(&r[0], r.iter().skip(1).map(of).collect()).unwrap()
    });
    let names = head.iter().skip(1).map(str::to_owned).collect();
    RecordSet::new(names, all.collect()).unwrap()
}

fn data() -> DataChecksum {
    DataChecksum::new("0".repeat(64)).unwrap()
}

const SHORT: Settings = Settings {
    iterations: 1000,
    lengthen: false,
    seed: 1,
};

/// Deaths in three groups by their place; the last is left out.
fn go(records: &RecordSet, settings: Settings) -> Run {
    let last = records.len() - 1;
    let out = |k: usize| (k == last).then_some("test");
    run(records, out, |k| k % 3, 3, settings, data(), |_| true).unwrap()
}

fn on(threads: usize, settings: Settings) -> Run {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
    let pool = pool.build().unwrap();
    pool.install(|| go(&records(200), settings))
}

#[test]
fn a_seed_fixes_the_run_whatever_the_threads() {
    let one = on(1, SHORT);
    for threads in [3, 8] {
        let other = on(threads, SHORT);
        assert_eq!(one.result, other.result);
        let (a, b) = (one.groups.csmf(|g| g == 1), other.groups.csmf(|g| g == 1));
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(one.intervals, other.intervals);
    }
    let two = on(3, Settings { seed: 2, ..SHORT });
    assert_ne!(one.result.csmf(), two.result.csmf());
}

#[test]
fn the_result_adds_up() {
    let records = records(200);
    let done = go(&records, SHORT);
    assert_eq!(
        (done.in_model + done.injuries, done.iterations),
        (199, 1000)
    );
    assert!(done.result.records()[199].assignment().is_none());
    let csmf = done.result.csmf();
    assert!((csmf.csmf().fractions().iter().sum::<f64>() - 1.0).abs() < 1e-9);
    for r in &done.result.records()[..199] {
        let sum: f64 = r.probabilities().unwrap().iter().sum();
        assert!((sum - 1.0).abs() < 1e-9);
    }
    // A death in the model has an interval for each of the model's causes; no other death has one.
    let mut with = 0;
    for (r, death) in done.result.records().iter().enumerate() {
        let ends: Vec<_> = (0..61).map(|c| done.intervals.of(r, c)).collect();
        let some = ends.iter().flatten().count();
        assert!(some == 0 || some == 50, "{some}");
        with += usize::from(some > 0);
        for (c, ends) in ends.iter().enumerate() {
            let Some([lower, upper]) = ends else { continue };
            assert!((0.0..=1.0).contains(lower) && lower <= upper && *upper <= 1.0);
            // The mean of a skewed distribution can lie outside, but only where little is at stake.
            let p = death.probabilities().unwrap()[c];
            assert!(lower - 0.03 < p && p < upper + 0.03, "{lower} {p} {upper}");
        }
    }
    assert_eq!(with, done.in_model);
    let summary = csmf.summary().unwrap();
    // Every tenth of the second half of 1,000 iterations, and 95% of them between the ends.
    assert_eq!((summary.draws(), summary.level()), (50, 0.95));
    for (k, share) in csmf.csmf().fractions().iter().enumerate() {
        assert!(summary.lower()[k] <= share + 1e-12 && *share <= summary.upper()[k] + 1e-12);
    }
    // All the groups together, and one alone, against the deaths' own probabilities.
    for (chosen, deaths) in [(vec![0, 1, 2], 199), (vec![1], 66)] {
        let some = |g| chosen.contains(&g);
        let (mean, spread) = done.groups.csmf(some).unwrap().unwrap();
        assert_eq!(done.groups.deaths(some), deaths);
        let of = done.result.records()[..199].iter().enumerate();
        let of = of.filter(|(k, _)| chosen.contains(&(k % 3)));
        let mut by_hand = vec![0.0; 61];
        for (_, r) in of {
            let p = r.probabilities().unwrap().iter();
            let add = by_hand.iter_mut().zip(p);
            add.for_each(|(b, p)| *b += p / deaths as f64);
        }
        let near = |a: &[f64], b: &[f64], by: f64| a.iter().zip(b).all(|(a, b)| (a - b).abs() < by);
        assert!(near(&mean, &by_hand, 1e-12));
        // The sampled causes have the same mean, but for chance.
        assert!(near(&mean, spread.csmf().fractions(), 0.03));
    }
    assert!(done.groups.csmf(|_| false).unwrap().is_none());
}

/// A group's spread is that of a sample of its deaths: at least the binomial one, and close to the
/// spread the model itself gives for all the deaths.
#[test]
fn a_groups_spread_counts_how_many_deaths_it_has() {
    let done = go(&records(200), Settings::default());
    let all = done.result.csmf().summary().unwrap();
    let mut seen = 0;
    for (chosen, near_all) in [(vec![0, 1, 2], true), (vec![0], false), (vec![1], false)] {
        let some = |g| chosen.contains(&g);
        let (mean, spread) = done.groups.csmf(some).unwrap().unwrap();
        let n = done.groups.deaths(some) as f64;
        let spread = spread.summary().unwrap();
        for (k, p) in mean
            .iter()
            .enumerate()
            .filter(|(k, p)| **p > 0.05 && spread.sd()[*k] > 0.0)
        {
            let least = (p * (1.0 - p) / (n + 1.0)).sqrt();
            let sd = spread.sd()[k];
            assert!((0.85..2.0).contains(&(sd / least)), "{k}: {sd} {least}");
            assert!(spread.lower()[k] < *p && *p < spread.upper()[k]);
            if near_all {
                let ratio = sd / all.sd()[k];
                assert!((0.7..1.4).contains(&ratio), "{k}: {ratio}");
            }
            seen += 1;
        }
    }
    assert!(seen > 10);
}

#[test]
fn it_lengthens_a_run_that_has_not_settled() {
    let mut last = None;
    let settings = Settings {
        iterations: 1000,
        lengthen: true,
        seed: 3,
    };
    let hear = |p| {
        last = Some(p);
        true
    };
    let all = records(200);
    let done = run(&all, |_| None, |_| 0, 1, settings, data(), hear).unwrap();
    let last = last.unwrap();
    assert_eq!(last.done, done.iterations);
    assert_eq!(done.iterations, [1000, 2000, 4000][last.lengthened]);
    assert!(done.converged() || last.lengthened == 2);
    assert!(!done.convergence.is_empty());
}

#[test]
fn it_stops_when_told() {
    let early = |p: ava_insilico::Progress| p.done < 100;
    let stopped = run(&records(50), |_| None, |_| 0, 1, SHORT, data(), early);
    assert!(matches!(stopped, Err(RunError::Stopped)));
}

#[test]
fn it_refuses_what_it_cannot_run() {
    let few = records(5);
    let none = run(&few, |_| Some("no"), |_| 0, 1, SHORT, data(), |_| true);
    assert!(matches!(none, Err(RunError::NoDeaths)));
    let bad = Settings {
        iterations: 450,
        ..SHORT
    };
    let bad = run(&few, |_| None, |_| 0, 1, bad, data(), |_| true);
    assert!(matches!(bad, Err(RunError::Iterations)));
}

/// Too few deaths are refused, the fewest allowed and only injuries run, and the shares add up.
#[test]
fn very_small_files() {
    let all = records(200);
    let some = |n: usize| {
        let out = move |k: usize| (k >= n).then_some("test");
        run(&all, out, |_| 0, 1, SHORT, data(), |_| true)
    };
    assert!(matches!(some(5), Err(RunError::Few(1..=5))));
    let done = some(30).unwrap();
    let sum: f64 = done.result.csmf().csmf().fractions().iter().sum();
    assert!((sum - 1.0).abs() < 1e-9);
    let names = ["i019a", "i022c", "i077o", "i079o"];
    let hurt = VaRecord::new("d", vec![Response::Yes; 4]).unwrap();
    let hurt = RecordSet::new(names.map(String::from).to_vec(), vec![hurt]).unwrap();
    let done = run(&hurt, |_| None, |_| 0, 1, SHORT, data(), |_| true).unwrap();
    assert_eq!((done.injuries, done.in_model), (1, 0));
    let own = done.result.records()[0].probabilities().unwrap();
    assert_eq!(done.result.csmf().csmf().fractions()[0], own[0]);
}

/// A chain that starts with every cause as common as the others can stay there, with draws so
/// steady that they pass the test. About one seed in 35 did (43, 83, 115, 119 and 179 of the first
/// 200), until 22 December 2026.
#[test]
fn no_seed_gets_stuck() {
    let all = records(200);
    let of = |seed| {
        run(
            &all,
            |_| None,
            |_| 0,
            1,
            Settings { seed, ..SHORT },
            data(),
            |_| true,
        )
    };
    let usual = of(1).unwrap().result;
    for seed in (40..60).chain([83, 115, 119, 135, 156, 179]) {
        let done = of(seed).unwrap();
        assert!(done.agrees, "{seed}");
        let pairs = done.result.csmf().csmf().fractions().iter();
        let pairs = pairs.zip(usual.csmf().csmf().fractions());
        let apart = pairs.map(|(a, b)| (a - b).abs()).sum::<f64>() / 2.0;
        assert!(apart < 0.08, "{seed}: {apart}");
    }
}
