//! AVA against R's InterVA5 1.1.4 (`fixtures/interva5`): the same method where nothing is
//! corrected, and every difference a listed correction where something is.

use std::collections::BTreeMap;

use ava_core::{DataChecksum, RecordSet, Response, VaRecord};
use ava_data::{Answers, CAUSES, CIRCUMSTANCES, PREGNANCY, Probbase, names, probbase};
use ava_interva::{Circumstances, Level, Pregnancy, Settings, probabilities, run};

const CHECKED: &str = include_str!("../../../fixtures/interva5/randomva5_checked.csv");
const SUMMARY: &str = include_str!("../../../fixtures/interva5/randomva5_summary.csv");
const WHOLE: &str = include_str!("../../../fixtures/interva5/randomva5_wholeprob.csv");
const V19: &str = include_str!("../../../data/interva5/probbase_v19.csv");

const SAME: f64 = 1e-12;

fn rows(text: &str) -> (Vec<String>, Vec<csv::StringRecord>) {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let head = reader
        .headers()
        .unwrap()
        .iter()
        .map(str::to_owned)
        .collect();
    (head, reader.records().map(Result::unwrap).collect())
}

/// Probbase v19 as published. Its one empty cell counts as "never", as in R.
fn published() -> Probbase {
    let (head, rows) = rows(V19);
    let cause = |k: usize| ["a_", "b_", "c_"].iter().any(|g| head[k].starts_with(g));
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(&head).unwrap();
    for r in rows {
        let cells = r.iter().enumerate();
        w.write_record(cells.map(|(k, v)| if v.is_empty() && cause(k) { "N" } else { v }))
            .unwrap();
    }
    Probbase::parse(&String::from_utf8(w.into_inner().unwrap()).unwrap()).unwrap()
}

/// R's example deaths, after R's own data check.
fn records() -> RecordSet {
    let (head, rows) = rows(CHECKED);
    let of = |v: &str| match v {
        "1" => Response::Yes,
        "0" => Response::No,
        _ => Response::Missing,
    };
    let all = rows
        .iter()
        .map(|r| VaRecord::new(&r[0], r.iter().skip(1).map(of).collect()).unwrap());
    RecordSet::new(head[1..].to_vec(), all.collect()).unwrap()
}

fn level(code: &str) -> Level {
    match code {
        "h" => Level::High,
        "l" => Level::Low,
        _ => Level::VeryLow,
    }
}

fn settings(r: &csv::StringRecord) -> Settings {
    Settings {
        hiv: level(&r[0]),
        malaria: level(&r[1]),
    }
}

fn near(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within * a.abs().max(b.abs())
}

/// Every probability of the published method, in all nine settings.
#[test]
fn uncorrected_the_probabilities_are_rs() {
    let (table, records) = (published(), records());
    let answers = table.answers(&records);
    let (head, whole) = rows(WHOLE);
    assert_eq!(head[3..], table.codes);
    assert_eq!(whole.len(), 9 * 200);
    let mut worst = 0.0_f64;
    for (k, r) in whole.iter().enumerate() {
        assert_eq!(&r[2], records.records()[k % 200].id());
        let ours = probabilities(&table, settings(r), &answers[k % 200]);
        for (c, ours) in ours.iter().enumerate() {
            let theirs: f64 = r[3 + c].parse().unwrap();
            if *ours != theirs {
                worst = worst.max((ours - theirs).abs() / theirs.abs().max(ours.abs()));
            }
        }
    }
    println!("largest relative difference {worst:e}");
    assert!(worst <= SAME, "{worst:e}");
}

/// The causes, the pregnancy status and the circumstances. AVA reads the corrected probbase here,
/// and every difference from R has a reason in the register.
#[test]
fn corrected_every_difference_is_listed() {
    let records = records();
    let checked: Vec<Answers> = probbase().answers(&records);
    let raw: Vec<Answers> = published().answers(&records);
    let table = published();
    let (_, summary) = rows(SUMMARY);
    let (_, whole) = rows(WHOLE);
    let mut why: BTreeMap<&str, usize> = BTreeMap::new();
    let position = |n: &str| table.position(n).unwrap();
    let (late, cult) = (position("i368o"), position("i220o"));
    for (setting, (rs, probabilities)) in summary.chunks(200).zip(whole.chunks(200)).enumerate() {
        let data = DataChecksum::new("0".repeat(64)).unwrap();
        let done = run(&records, |_| None, settings(&rs[0]), data).unwrap();
        for (k, r) in rs.iter().enumerate() {
            let at = format!("setting {setting}, death {}", &r[2]);
            let yes = |i: usize| raw[k][i] == Response::Yes;
            let other_evidence = yes(late) || checked[k] != raw[k];
            let details = done.details[k].as_ref().unwrap();
            let p: Vec<f64> = probabilities[k]
                .iter()
                .skip(3)
                .map(|v| v.parse().unwrap())
                .collect();

            let mut ours = Vec::new();
            let reported = done.result.records()[k].assignment().unwrap();
            for c in reported.causes() {
                ours.push(names()[CAUSES][c.cause].label.clone());
                ours.push(percent(c.likelihood));
            }
            ours.resize(6, " ".into());
            let mut theirs: Vec<String> = (7..13).map(|c| r[c].to_owned()).collect();
            // R may leave out the second cause and keep the third at an exact half.
            theirs
                .iter_mut()
                .for_each(|t| *t = if t.is_empty() { " ".into() } else { t.clone() });
            if ours != theirs {
                let reason = if other_evidence {
                    "corrected probbase"
                } else {
                    assert!(on_a_tie(&p[CAUSES]), "{at}: {ours:?}, R {theirs:?}");
                    "tie or exact half (DR-015)"
                };
                *why.entry(reason).or_default() += 1;
            }

            let (state, share) = match details.pregnancy {
                Pregnancy::NotApplicable => ("n/a", " ".into()),
                Pregnancy::Indeterminate => ("indeterminate", " ".into()),
                Pregnancy::State(k, p) => (names()[PREGNANCY][k].label.as_str(), percent(p)),
            };
            if (state, share.as_str()) != (&r[5], &r[6]) {
                let fertile = yes(position("i019b"))
                    && ["i022l", "i022m", "i022n"].iter().any(|n| yes(position(n)));
                assert!(state == "n/a" && !fertile, "{at}: {state}, R {}", &r[5]);
                *why.entry("pregnancy status (DR-016)").or_default() += 1;
            }

            let (what, share) = match details.circumstances {
                Circumstances::Multiple => ("Multiple", " ".into()),
                Circumstances::One(k, p) => (names()[CIRCUMSTANCES][k].label.as_str(), percent(p)),
            };
            if (what, share.as_str()) != (&r[14], &r[15]) {
                assert!(
                    other_evidence || yes(cult) || first_on_a_tie(&p[CIRCUMSTANCES]),
                    "{at}: {what} {share}, R {} {}",
                    &r[14],
                    &r[15]
                );
                *why.entry("circumstances").or_default() += 1;
            }
        }
    }
    println!("{why:?}");
}

fn percent(p: f64) -> String {
    format!("{}", (100.0 * p).round_ties_even())
}

/// The first is level with the second, or at a half.
fn first_on_a_tie(p: &[f64]) -> bool {
    let mut s = p.to_vec();
    s.sort_by(|a, b| b.total_cmp(a));
    s[0] > 0.0 && near(s[0], s[1], 1e-9) || near(s[0], 0.5, 1e-9)
}

/// R's own probabilities put a cause level with another, or at half the first.
fn on_a_tie(p: &[f64]) -> bool {
    let mut s = p.to_vec();
    s.sort_by(|a, b| b.total_cmp(a));
    let near = |a, b| near(a, b, 1e-9);
    near(s[0], s[1])
        || near(s[1], s[2])
        || near(s[2], s[3])
        || near(s[1], s[0] / 2.0)
        || near(s[2], s[0] / 2.0)
}
