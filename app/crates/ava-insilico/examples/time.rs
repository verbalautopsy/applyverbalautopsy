//! How long a run takes: R's 200 example deaths, repeated to the number asked for.
//!
//! `cargo run --release -p ava-insilico --example time -- [deaths] [iterations]`

use std::time::Instant;

use ava_core::{DataChecksum, RecordSet, Response, VaRecord};
use ava_insilico::{Settings, run};

fn main() {
    let mut given = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("a number"));
    let deaths: usize = given.next().unwrap_or(200);
    let iterations: usize = given.next().unwrap_or(4000);
    let text = include_str!("../../../fixtures/interva5/randomva5_checked.csv");
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let names = reader
        .headers()
        .unwrap()
        .iter()
        .skip(1)
        .map(str::to_owned)
        .collect();
    let rows: Vec<csv::StringRecord> = reader.records().map(Result::unwrap).collect();
    let of = |v: &str| match v {
        "1" => Response::Yes,
        "0" => Response::No,
        _ => Response::Missing,
    };
    let record = |(k, r): (usize, &csv::StringRecord)| {
        VaRecord::new(format!("{k}"), r.iter().skip(1).map(of).collect()).unwrap()
    };
    let all = rows
        .iter()
        .cycle()
        .take(deaths)
        .enumerate()
        .map(record)
        .collect();
    let records = RecordSet::new(names, all).unwrap();
    let settings = Settings {
        iterations,
        lengthen: false,
        seed: 1,
    };
    let start = Instant::now();
    let data = DataChecksum::new("0".repeat(64)).unwrap();
    let done = run(&records, |_| None, |_| 0, 1, settings, data, |_| true).unwrap();
    println!(
        "{deaths} deaths, {} iterations: {:.2} s; {} of {} shares checked have settled",
        done.iterations,
        start.elapsed().as_secs_f64(),
        done.convergence.iter().filter(|c| c.test.passed()).count(),
        done.convergence.len()
    );
}
