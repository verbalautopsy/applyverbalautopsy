//! InSilicoVA as it ships against a sampler written apart from it, from the description of the
//! algorithm alone (`fixtures/insilicova/independent.csv`), on R's 200 example deaths.

use ava_check::check;
use ava_core::{DataChecksum, RecordSet, Response, VaRecord};
use ava_insilico::{Run, Settings, run};

const DEATHS: &str = include_str!("../../../fixtures/inputs/randomva5.csv");
const INDEPENDENT: &str = include_str!("../../../fixtures/insilicova/independent.csv");

#[test]
fn the_sampler_agrees_with_an_independent_one() {
    let mut reader = csv::Reader::from_reader(DEATHS.as_bytes());
    let names = reader.headers().unwrap().iter().skip(1).map(str::to_owned);
    let names = names.collect();
    let of = |v: &str| match v {
        "y" => Response::Yes,
        "n" => Response::No,
        _ => Response::Missing,
    };
    let deaths = reader.records().map(|r| {
        let r = r.unwrap();
        VaRecord::new(&r[0], r.iter().skip(1).map(of).collect()).unwrap()
    });
    let checked = check(&RecordSet::new(names, deaths.collect()).unwrap()).unwrap();
    let out = |k| checked.why_left_out(k);
    let data = DataChecksum::new("0".repeat(64)).unwrap();
    let settings = Settings::default();
    let done = run(&checked.records, out, |_| 0, 1, settings, data, |_| true).unwrap();
    // Not `converged`: with so few deaths, one cause of about 2.5% is not known to a tenth of itself.
    assert!(done.agrees);
    // The grade D is set, not drawn, in every iteration, as in R (F-164), because of the answers.
    let held = |done: &Run| -> Vec<(&str, f64, f64)> {
        done.held
            .iter()
            .map(|h| (h.grade, h.part, h.by_data))
            .collect()
    };
    assert_eq!(held(&done), [("D", 1.0, 1.0)]);
    assert_eq!(done.in_model, 188);

    let csmf = done.result.csmf();
    let spread = csmf.summary().unwrap();
    let mut reader = csv::Reader::from_reader(INDEPENDENT.as_bytes());
    let (mut apart, mut causes) = (0.0, 0);
    for row in reader.records() {
        let row = row.unwrap();
        let of = |k: usize| row[k].parse::<f64>().unwrap();
        let c = row[0].parse::<usize>().unwrap();
        apart += (csmf.csmf().fractions()[c] - of(1)).abs() / 2.0;
        // An injury's share has no interval.
        if of(3) > 0.0 {
            for (ours, theirs) in [(spread.lower()[c], of(2)), (spread.upper()[c], of(3))] {
                assert!(
                    (ours - theirs).abs() < 0.03,
                    "cause {c}: {ours}, not {theirs}"
                );
            }
        }
        causes += 1;
    }
    assert_eq!(causes, 61);
    println!("CSMFs {apart:.4} apart");
    assert!(apart < 0.03, "{apart}");
}
