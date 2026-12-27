//! Prints the report on each file named. `--counts` leaves out every value and row number, for
//! files whose interviews must not be shown.

use ava_intake::{Corrections, examine, read};

fn main() {
    let mut names: Vec<String> = std::env::args().skip(1).collect();
    let counts = names.first().is_some_and(|n| n == "--counts");
    if counts {
        names.remove(0);
    }
    for name in names {
        let start = std::time::Instant::now();
        let sheet = match read(name.as_ref()) {
            Ok(s) => s,
            Err(e) => {
                println!("== {name}\n{e}");
                continue;
            }
        };
        let read_ms = start.elapsed().as_millis();
        let r = examine(&sheet, &Corrections::default());
        println!(
            "== {} | {} x {} | {:?} | {} | read {read_ms} ms, all {} ms",
            sheet.name,
            sheet.rows.len(),
            sheet.headers.len(),
            r.verdict.sure,
            r.verdict
                .candidates
                .first()
                .map_or("-".into(), |c| c.title()),
            start.elapsed().as_millis()
        );
        for c in r.verdict.candidates.iter().take(2) {
            println!(
                "   {}: fit {:.2}, found {}, absent {}, foreign {}, used {:?}",
                c.title(),
                c.fit,
                c.found,
                c.absent,
                c.foreign,
                c.used
            );
        }
        for why in &r.verdict.reasons {
            println!("   - {why}");
        }
        for f in &r.findings {
            let show = !counts || ["missing", "empty"].contains(&f.rule);
            println!(
                "   {:?} [{}] {} {:?}",
                f.level,
                f.rule,
                f.title,
                if show { &f.examples[..] } else { &[] }
            );
        }
    }
}
