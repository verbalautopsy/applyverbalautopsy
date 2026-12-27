//! Converts a file and prints what the conversion says of it. With `--counts` it prints no row
//! numbers (for real data).
//!
//! `cargo run --release -p ava-transform --example convert -- FILE [OUT.csv] [--counts]`

use std::path::Path;
use std::time::Instant;

use ava_intake::{Corrections, read};
use ava_transform::{convert, examine, write_csv};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (flags, files): (Vec<String>, Vec<String>) =
        std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let sheet = read(Path::new(files.first().ok_or("which file?")?))?;
    let user = Corrections::default();
    let report = examine(&sheet, &user);
    let start = Instant::now();
    let done = convert(&sheet, &report, &user)?;
    let time = start.elapsed();
    println!(
        "{} | {} of {} interviews | {:.1} ms",
        report.verdict.candidates[0].title(),
        done.records.len(),
        sheet.rows.len(),
        time.as_secs_f64() * 1e3
    );
    println!("{:?}", done.tally);
    for f in &done.findings {
        println!("{:?} {}: {} | {}", f.level, f.rule, f.title, f.detail);
        if !flags.contains(&"--counts".to_owned()) && !f.examples.is_empty() {
            println!("    {}", f.examples.join(", "));
        }
    }
    let counts = done.counts();
    println!("yes {} no {} missing {}", counts[0], counts[1], counts[2]);
    if let Some(out) = files.get(1) {
        write_csv(&done.records, std::fs::File::create(out)?)?;
    }
    Ok(())
}
