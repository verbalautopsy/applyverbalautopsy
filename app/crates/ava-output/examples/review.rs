//! Reviews a file and prints how many rows have each status (counts only). OUT.xlsx and OUT.csv
//! get the reviewed file.
//!
//! `cargo run --release -p ava-output --example review -- FILE [OUT]`

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::time::Instant;

use ava_check::check;
use ava_intake::{Corrections, read};
use ava_output::{About, Added, Review, Status, found, write_csv, write_xlsx};
use ava_transform::{convert, examine};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sheet = read(Path::new(args.first().ok_or("which file?")?))?;
    let user = Corrections::default();
    let report = examine(&sheet, &user);
    let converted = convert(&sheet, &report, &user)?;
    let checked = check(&converted.records)?;
    let start = Instant::now();
    let review = Review::new(&sheet, &report, &user, &converted, &checked)?;
    let ms = |t: Instant| t.elapsed().as_millis();
    print!(
        "{} rows, {} columns:",
        sheet.rows.len(),
        sheet.headers.len()
    );
    for s in Status::ALL {
        print!(" {} {};", s.word(), review.count(s));
    }
    let longest = review
        .rows
        .iter()
        .map(|r| r.note(Status::Note).chars().count())
        .max();
    print!(
        " longest note {}; reviewed in {} ms",
        longest.unwrap_or(0),
        ms(start)
    );
    if let Some(out) = args.get(1) {
        let found = found(&report, &converted, &checked);
        let added = Added::new(&sheet, &review, &converted.rows, &[]);
        let start = Instant::now();
        write_xlsx(
            &sheet,
            &review,
            &added,
            About {
                found: &found,
                ..About::default()
            },
            BufWriter::new(File::create(format!("{out}.xlsx"))?),
        )?;
        print!(", Excel in {} ms", ms(start));
        let start = Instant::now();
        write_csv(
            &sheet,
            &added,
            BufWriter::new(File::create(format!("{out}.csv"))?),
        )?;
        print!(", CSV in {} ms", ms(start));
    }
    println!();
    Ok(())
}
