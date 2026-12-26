//! The golden record: what the engine gives for inputs kept as files, which every wrapper must
//! reproduce.
//!
//! `tests/golden/deaths.csv` holds labelled test deaths with every complication the metric set
//! handles (a cause with no test deaths, deaths with no call, a call of a category that names no
//! cause, probability given to no cause, a true cause given probability 0).
//! `tests/golden/score.json` is the engine's result for them, with the settings below.
//!
//! `tests/golden/score2.json` is version 2's record (`ava-metrics/2`) for the same deaths and
//! settings, with the made-up expected mix [`PI0`] (a cause without test deaths, whose share is
//! dropped, and a cause in play below the floor, which is raised): every part, version 1's record
//! with its legacy metrics inside.
//!
//! `tests/golden/standard.json` holds cases of the module `standard` (the measures by cause-list
//! position): the inputs, counted from 0, and the engine's value, or its refusal (the error's
//! variant and message).
//!
//! These tests check that the engine still gives the record; the tests of the R and Python packages
//! read the same files and check that the wrapper gives the same values.
//!
//! To write the record again after a deliberate change to the engine:
//! `AVA_GOLDEN=write cargo test -p applyverbalautopsy --test golden`, and say why in the commit.

use std::path::PathBuf;

use applyverbalautopsy::metrics::{
    Deaths, Design, Parts, ProbTable, Realistic, Rule, Thresholds, encode, score, score_v2,
};
use applyverbalautopsy::{MetricError, standard};
use serde_json::{Value, json};

/// The settings of the golden record. The R and Python tests use the same ones.
const NO_CAUSE: &str = "Undetermined";
const METHOD: &str = "golden";
const SEED: u64 = 20_261_213;
const SPLIT: u32 = 3;

/// Version 2's expected mix for the golden deaths: made up, from no source.
const PI0: [(&str, f64); 5] = [
    ("stroke", 0.30),
    ("malaria", 0.45),
    ("injury", 0.15),
    ("tb", 0.000_03),
    ("cancer", 0.099_97),
];
const PI0_LABEL: &str = "golden: made up, from no source";

/// A fixed number of draws at every scale (the standard error target is never met), so the
/// record does not depend on where the simulation would stop.
fn design() -> Design {
    Design {
        se_target: 1e-9,
        batch: 1000,
        max_draws: 3000,
        legacy_draws: 200,
        ..Design::default()
    }
}

fn golden(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(file)
}

/// The golden deaths.
fn deaths() -> Deaths {
    let text = std::fs::read_to_string(golden("deaths.csv")).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    assert_eq!(&header[..4], ["truth", "call1", "call2", "call3"]);
    let causes: Vec<&str> = header[4..].to_vec();
    let (mut truth, mut calls, mut probs) = (Vec::new(), Vec::new(), Vec::new());
    for line in lines {
        let cells: Vec<&str> = line.split(',').collect();
        assert_eq!(cells.len(), header.len(), "{line}");
        truth.push(cells[0]);
        calls.push(
            cells[1..4]
                .iter()
                .map(|&c| (!c.is_empty()).then_some(c))
                .collect::<Vec<_>>(),
        );
        probs.extend(cells[4..].iter().map(|c| c.parse::<f64>().unwrap()));
    }
    let table = ProbTable {
        values: &probs,
        ids: None,
    };
    encode(&causes, &truth, Some(&calls), Some(table), &[NO_CAUSE]).unwrap()
}

/// The engine's record for the golden deaths, as JSON.
fn scored() -> String {
    let result = score(
        &deaths(),
        Rule::Summed,
        SEED,
        METHOD,
        &design(),
        SPLIT,
        None,
        true,
        0,
        None,
    )
    .unwrap();
    result.to_json().unwrap()
}

/// The engine's version 2 record for the golden deaths, as JSON.
fn scored_v2() -> String {
    let pi0: Vec<(String, f64)> = PI0.iter().map(|(c, v)| ((*c).to_owned(), *v)).collect();
    let result = score_v2(
        &deaths(),
        Rule::Summed,
        SEED,
        METHOD,
        &design(),
        Some(&Realistic::new(pi0, PI0_LABEL)),
        SPLIT,
        None,
        Parts {
            legacy: true,
            ..Parts::default()
        },
        &Thresholds::default(),
        0,
        None,
    )
    .unwrap();
    result.to_json().unwrap()
}

/// Compares a record with its file (or writes the file, with `AVA_GOLDEN=write`), leaving out the
/// package's version, which is checked against this crate's own: a release changes it and
/// nothing else, so the record need not be written again for one.
fn check_record(json: &str, name: &str) -> Value {
    let file = golden(name);
    if std::env::var("AVA_GOLDEN").as_deref() == Ok("write") {
        std::fs::write(&file, format!("{json}\n")).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap();
    let (mut got, mut expected): (Value, Value) = (
        serde_json::from_str(json).unwrap(),
        serde_json::from_str(&expected).unwrap(),
    );
    assert_eq!(got["package_version"], env!("CARGO_PKG_VERSION"));
    for record in [&mut got, &mut expected] {
        let record = record.as_object_mut().unwrap();
        record.remove("package_version");
        if let Some(Value::Object(v1)) = record.get_mut("ava-metrics/1") {
            v1.remove("package_version");
        }
    }
    assert_same("record", &got, &expected);
    got
}

/// Two records agree when they have the same shape, strings and whole numbers, and every other
/// number agrees to 1e-9: closer than any real difference, and loose enough for a maths library
/// whose last digit differs between systems.
fn assert_same(path: &str, got: &Value, expected: &Value) {
    match (got, expected) {
        (Value::Object(a), Value::Object(b)) => {
            let keys = |m: &serde_json::Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
            assert_eq!(keys(a), keys(b), "{path}: fields");
            for (k, v) in a {
                assert_same(&format!("{path}.{k}"), v, &b[k]);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                assert_same(&format!("{path}[{i}]"), x, y);
            }
        }
        (Value::Number(a), Value::Number(b)) if a.is_f64() || b.is_f64() => {
            let (x, y) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!(
                (x - y).abs() <= 1e-9 * (1.0 + y.abs()),
                "{path}: {x} is not {y}"
            );
        }
        _ => assert_eq!(got, expected, "{path}"),
    }
}

#[test]
fn the_engine_gives_the_golden_record() {
    let got = check_record(&scored(), "score.json");
    // The record has the complications the data were built to carry.
    assert_eq!(got["causes"], 5);
    assert_eq!(got["causes_in_play"], 4);
    assert!(got["headline"]["handicap"].as_f64().unwrap() < 0.0);
    assert!(got["indeterminate"]["calls"].as_f64().unwrap() > 0.0);
    assert!(got["indeterminate"]["mass"].as_f64().unwrap() > 0.0);
    assert!(
        got["indeterminate"]["true_cause_zero_probability"]
            .as_f64()
            .unwrap()
            > 0.0
    );
}

#[test]
fn the_engine_gives_the_golden_record_v2() {
    let got = check_record(&scored_v2(), "score2.json");
    assert_eq!(got["metric_set"], "ava-metrics/2");
    // Version 1's record inside is the version 1 golden record.
    let mut v1: Value =
        serde_json::from_str(&std::fs::read_to_string(golden("score.json")).unwrap()).unwrap();
    v1.as_object_mut().unwrap().remove("package_version");
    assert_same("ava-metrics/1", &got["ava-metrics/1"], &v1);
    // pi0's complications: cancer has no test deaths (dropped); tb is raised to the floor.
    let pi0 = &got["pi0"];
    assert_eq!(pi0["label"], PI0_LABEL);
    assert!((pi0["dropped"].as_f64().unwrap() - 0.099_97).abs() < 1e-12);
    assert_eq!(pi0["raised"], serde_json::json!(["tb"]));
    assert_eq!(pi0["is_standard"], true);
    // pi0's values are the caller's and are not written: its record holds these fields only
    // (in the order the JSON reader keeps them).
    let fields: Vec<&str> = pi0
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        [
            "checksum",
            "dropped",
            "floor",
            "is_standard",
            "kappa",
            "label",
            "raised",
            "sensitivity"
        ]
    );
    // JG_R(1) is SCA1 against pi0, exact.
    assert_eq!(got["realistic_curve"]["scales"][0]["exact"], true);
    // The design's target is never met, so every simulated entry stopped at the cap short of it
    // and is marked, R first; the exact entry is not.
    assert_eq!(
        got["realistic_curve"]["scales"][0]["short_of_target"],
        false
    );
    for r in [
        &got["axes"]["r"],
        &got["axes"]["p"],
        &got["realistic_curve"]["scales"][4],
        &got["sensitivity"][0]["scale"],
    ] {
        assert_eq!(r["short_of_target"], true);
        assert_eq!(r["draws"], 3000);
    }
    let flags = got["flags"].as_array().unwrap();
    assert!(flags.iter().any(|f| f.as_str().unwrap().starts_with(
        "R, P, JG_R(10), JG_R(100), JG_R(1000), R at kappa 10, R at kappa 100 stopped at the cap"
    )));
}

// ---- the standard measures by cause-list position ------------------------------------------

/// SplitMix64: a fixed sequence of numbers for the larger cases, so that the file can be written
/// again from this source alone.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// A CSMF of n causes, each share a multiple of 1/1024, so that it sums to 1 exactly.
    fn csmf(&mut self, n: usize) -> Vec<f64> {
        let mut units = vec![0u32; n];
        for _ in 0..1024 {
            units[self.below(n)] += 1;
        }
        units.iter().map(|&u| f64::from(u) / 1024.0).collect()
    }
}

/// The name of an error's variant, which the wrappers' tests use to know which refusal it is.
fn kind(e: &MetricError) -> &'static str {
    match e {
        MetricError::InvalidValue { .. } => "InvalidValue",
        MetricError::BadTotal { .. } => "BadTotal",
        MetricError::TooFewCauses { .. } => "TooFewCauses",
        MetricError::LengthMismatch { .. } => "LengthMismatch",
        MetricError::NoDeaths => "NoDeaths",
        MetricError::UnknownCause { .. } => "UnknownCause",
        MetricError::IndeterminateShare { .. } => "IndeterminateShare",
        MetricError::NotADistribution { .. } => "NotADistribution",
        MetricError::CsmfLengths { .. } => "CsmfLengths",
        MetricError::InvalidK { .. } => "InvalidK",
        MetricError::RepeatedCause { .. } => "RepeatedCause",
        MetricError::CauseIndex { .. } => "CauseIndex",
    }
}

fn outcome<T: serde::Serialize>(result: Result<T, MetricError>) -> (&'static str, Value) {
    match result {
        Ok(value) => ("value", serde_json::to_value(value).unwrap()),
        Err(e) => (
            "error",
            json!({ "kind": kind(&e), "message": e.to_string() }),
        ),
    }
}

/// Every case of `standard.json`, computed by the engine.
fn standard_cases() -> Value {
    let accuracy: Vec<(&str, Vec<f64>, Vec<f64>)> = {
        let mut n = Numbers(20_261_214);
        let (t, e) = (n.csmf(17), n.csmf(17));
        vec![
            // |0.4-0.5| + |0.4-0.3| + 0 = 0.2; min true 0.2; 1 - 0.2 / 1.6 = 0.875.
            ("by hand", vec![0.5, 0.3, 0.2], vec![0.4, 0.4, 0.2]),
            // A listed cause with no true deaths: min 0, so 1 - 1 / 2 = 0.5.
            (
                "a cause with no true deaths",
                vec![0.5, 0.5, 0.0],
                vec![0.25, 0.25, 0.5],
            ),
            (
                "the worst estimate",
                vec![0.5, 0.3, 0.2],
                vec![0.0, 0.0, 1.0],
            ),
            (
                "a perfect estimate",
                vec![0.1, 0.2, 0.3, 0.4],
                vec![0.1, 0.2, 0.3, 0.4],
            ),
            ("17 causes", t, e),
            (
                "refused: an indeterminate fraction",
                vec![0.5, 0.5],
                vec![0.4, 0.4],
            ),
            (
                "refused: the truth has an indeterminate fraction",
                vec![0.4, 0.4],
                vec![0.5, 0.5],
            ),
            (
                "refused: not a distribution",
                vec![0.5, 0.5],
                vec![0.7, 0.7],
            ),
            (
                "refused: different cause lists",
                vec![0.5, 0.5],
                vec![0.2, 0.3, 0.5],
            ),
            ("refused: too few causes", vec![1.0], vec![1.0]),
            ("refused: a negative share", vec![0.5, 0.5], vec![1.5, -0.5]),
        ]
    };
    type Ranked = Vec<Vec<usize>>;
    let concordance: Vec<(&str, usize, Vec<usize>, Ranked, usize)> = {
        let mut n = Numbers(20_261_215);
        let truth: Vec<usize> = (0..40).map(|_| n.below(8)).collect();
        let ranked: Ranked = (0..40)
            .map(|_| {
                let mut causes: Vec<usize> = (0..8).collect();
                for i in (1..8).rev() {
                    causes.swap(i, n.below(i + 1));
                }
                causes.truncate(n.below(5));
                causes
            })
            .collect();
        vec![
            // Causes A, B, C; true (A, A, B, B, C); assigned (A, B, B, B, A). Shares 1/2, 2/2,
            // 0/1; CCC (s - 1/3) / (2/3): 0.25, 1, -0.5; mean 0.25; pooled (3/5 - 1/3) / (2/3) = 0.4.
            (
                "by hand, top 1",
                3,
                vec![0, 0, 1, 1, 2],
                vec![vec![0], vec![1], vec![1], vec![1], vec![0]],
                1,
            ),
            // N = 4, k = 2: chance 1/2. A hit, B missed; C and D have no true deaths.
            (
                "by hand, top 2",
                4,
                vec![0, 1],
                vec![vec![1, 0], vec![2, 3]],
                2,
            ),
            (
                "top 4 of 6, with a death left without a cause",
                6,
                vec![0, 0, 0],
                vec![vec![5, 4, 3, 0], vec![1, 2], vec![]],
                4,
            ),
            (
                "one cause with true deaths",
                5,
                vec![2, 2],
                vec![vec![2], vec![0]],
                1,
            ),
            ("40 deaths, 8 causes, top 2", 8, truth, ranked, 2),
            ("refused: too few causes", 1, vec![0], vec![vec![0]], 1),
            ("refused: k of 0", 3, vec![0], vec![vec![0]], 0),
            (
                "refused: k as large as the list",
                3,
                vec![0],
                vec![vec![0]],
                3,
            ),
            ("refused: no deaths", 3, vec![], vec![], 1),
            (
                "refused: different numbers of deaths",
                3,
                vec![0, 1],
                vec![vec![0]],
                1,
            ),
            (
                "refused: a true cause outside the list",
                3,
                vec![0, 5],
                vec![vec![0], vec![1]],
                1,
            ),
            (
                "refused: a ranked cause outside the list",
                3,
                vec![0],
                vec![vec![0, 7]],
                1,
            ),
            (
                "refused: a ranking that repeats a cause",
                3,
                vec![0, 1],
                vec![vec![0], vec![1, 2, 1]],
                1,
            ),
        ]
    };
    let accuracy: Vec<Value> = accuracy
        .into_iter()
        .map(|(name, truth, estimate)| {
            let (key, out) = outcome(standard::csmf_accuracy(&truth, &estimate));
            json!({ "name": name, "truth": truth, "estimate": estimate, key: out })
        })
        .collect();
    let concordance: Vec<Value> = concordance
        .into_iter()
        .map(|(name, n_causes, truth, ranked, k)| {
            let (key, out) = outcome(standard::concordance(n_causes, &truth, &ranked, k));
            json!({
                "name": name, "n_causes": n_causes, "truth": truth, "ranked": ranked, "k": k,
                key: out
            })
        })
        .collect();
    json!({
        "about": "Cases of the module `standard` (causes as positions in one cause list, counted \
                  from 0), with the engine's value or refusal. Written by \
                  `AVA_GOLDEN=write cargo test -p applyverbalautopsy --test golden`.",
        "sum_tolerance": standard::SUM_TOLERANCE,
        "csmf_accuracy": accuracy,
        "concordance": concordance,
    })
}

#[test]
fn the_engine_gives_the_standard_cases() {
    let got = standard_cases();
    let file = golden("standard.json");
    if std::env::var("AVA_GOLDEN").as_deref() == Ok("write") {
        let text = serde_json::to_string_pretty(&got).unwrap();
        std::fs::write(&file, format!("{text}\n")).unwrap();
    }
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // Only exactly rounded sums and the four operations: the same bits on every platform.
    assert_eq!(got, expected);
    // The file has every refusal the wrappers must show.
    let kinds: Vec<&str> = ["csmf_accuracy", "concordance"]
        .iter()
        .flat_map(|f| got[f].as_array().unwrap())
        .filter_map(|case| case["error"]["kind"].as_str())
        .collect();
    for kind in [
        "IndeterminateShare",
        "NotADistribution",
        "CsmfLengths",
        "TooFewCauses",
        "InvalidValue",
        "InvalidK",
        "NoDeaths",
        "LengthMismatch",
        "CauseIndex",
        "RepeatedCause",
    ] {
        assert!(kinds.contains(&kind), "{kind}");
    }
    assert_eq!(got["concordance"][0]["value"]["mean"], 0.25);
    assert_eq!(got["csmf_accuracy"][0]["value"], 0.875);
}
