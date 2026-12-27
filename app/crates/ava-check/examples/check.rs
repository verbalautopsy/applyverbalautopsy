//! Converts a file, checks it, and prints what the check says. `--counts` prints no IDs (for real
//! data). OUT gets the checked answers, REASONS one line for each cell removed: row, indicator, rule.
//!
//! `cargo run --release -p ava-check --example check -- FILE [OUT.csv REASONS.csv] [--counts]`

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use ava_check::{Kind, Why, check, indicators, write_changes};
use ava_intake::{Corrections, read};
use ava_transform::{convert, examine, write_csv};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (flags, files): (Vec<String>, Vec<String>) =
        std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let sheet = read(Path::new(files.first().ok_or("which file?")?))?;
    let user = Corrections::default();
    let converted = convert(&sheet, &examine(&sheet, &user), &user)?;
    let start = Instant::now();
    let done = check(&converted.records)?;
    let time = start.elapsed();
    println!(
        "{} deaths, {} changes ({} yes), {} left out, {:.1} ms",
        done.records.len(),
        done.changes.len(),
        done.changes.iter().filter(|c| c.was_yes).count(),
        done.left_out().len(),
        time.as_secs_f64() * 1e3
    );
    for f in &done.findings {
        println!("{:?} {}: {} | {}", f.level, f.rule, f.title, f.detail);
        if !flags.contains(&"--counts".to_owned()) {
            for e in &f.examples {
                println!("    {e}");
            }
        }
    }
    if let [_, out, reasons] = &files[..] {
        write_csv(&done.records, File::create(out)?)?;
        let mut w = std::io::BufWriter::new(File::create(reasons)?);
        for c in &done.changes {
            let r = c.why.rule();
            writeln!(
                w,
                "{},{},{} {} {},{}",
                c.record,
                indicators()[c.indicator].name,
                if r.kind == Kind::AskIf {
                    "ask_if"
                } else {
                    "dont_ask"
                },
                indicators()[r.triggers[0]].name,
                if r.value { "Y" } else { "N" },
                if matches!(c.why, Why::NotReached(_)) {
                    "not reached"
                } else {
                    ""
                }
            )?;
        }
    }
    if flags.contains(&"--list".to_owned()) {
        write_changes(&done, std::io::stdout())?;
    }
    Ok(())
}
