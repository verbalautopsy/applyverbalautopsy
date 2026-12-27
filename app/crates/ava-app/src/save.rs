//! The files the app saves: what each holds, its suggested name, and that none is ever written
//! over the user's own.

use std::io::{Cursor, ErrorKind, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use ava_check::write_changes;
use ava_intake::{Corrections, Sheet, for_excel, in_words};
use ava_output::{
    About, Added, Causes, Method, Picture, Source, Want, compared_csv, csmf_csv, deaths_csv,
    helvetica, log, plot, plot_both, probabilities_csv, reach, reach_of_both, writable, write_xlsx,
};
use ava_transform::write_csv;

use crate::answers::Answers;
use crate::results::Look;
use crate::run::Finished;

/// A file that can be saved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    /// The user's own file with AVA's notes, for Excel.
    Workbook,
    /// The same, for any program.
    Notes,
    Checked,
    Converted,
    Changes,
    /// The table of causes, as shown.
    Csmf,
    /// The plot, as shown.
    Plot,
    /// Each death's causes.
    Deaths(Want),
    Probabilities,
    Log,
    /// Both methods' shares beside each other, and their plot.
    BothCsmf,
    BothPlot,
    /// The data with the user's edits.
    Edited,
    /// What the user corrected about the file, to use again.
    Corrections,
}

impl What {
    /// Results, one method's or both's.
    pub fn is_result(self) -> bool {
        use What::*;
        matches!(
            self,
            Csmf | Plot | Deaths(_) | Probabilities | Log | BothCsmf | BothPlot
        )
    }

    /// The user's own file, which holds each death's causes once a method has run.
    pub fn holds_causes(self) -> bool {
        matches!(self, What::Workbook | What::Notes)
    }

    pub fn ending(self) -> &'static str {
        match self {
            What::Workbook => "xlsx",
            What::Plot | What::BothPlot => "pdf",
            What::Log => "txt",
            _ => "csv",
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            What::Workbook => "Excel",
            What::Plot | What::BothPlot => "PDF",
            What::Log => "Text",
            _ => "CSV",
        }
    }
}

/// Everything a file can be made from.
#[derive(Clone)]
pub struct Work {
    pub sheet: Arc<Sheet>,
    pub answers: Option<Arc<Answers>>,
    /// The runs, InterVA5 first.
    pub runs: Vec<Arc<Finished>>,
    pub look: Look,
    pub corrections: Corrections,
    /// What the user corrected and changed in AVA, in words.
    pub corrected: Vec<String>,
}

impl Work {
    fn shown(&self) -> Option<&Finished> {
        self.run(self.look.method)
    }

    fn run(&self, method: Method) -> Option<&Finished> {
        let mut all = self.runs.iter();
        all.find(|r| r.causes.method == method).map(|r| &**r)
    }

    /// A name for the file that is not the user's own file's.
    pub fn suggested(&self, what: What) -> String {
        let stem = Path::new(&self.sheet.name)
            .file_stem()
            .map_or("data".into(), |s| s.to_string_lossy());
        let method = self.look.method.name();
        let g = self.look.group;
        let sex = match self.look.groups().len() {
            1 => g.sex.map(|s| s.word()),
            _ => Some("by sex"),
        };
        let words = [g.age.map(|a| a.word()), sex].into_iter().flatten();
        let group: String = words.map(|w| format!(" {w}")).collect();
        let kind = match what {
            What::Workbook | What::Notes => "notes".to_owned(),
            What::Checked => "checked".to_owned(),
            What::Converted => "converted".to_owned(),
            What::Changes => "changes".to_owned(),
            What::Csmf => format!("{method} causes{group}"),
            What::Plot => format!("{method} plot{group}"),
            What::Deaths(_) => format!("{method} each death"),
            What::Probabilities => format!("{method} probabilities"),
            What::Log => format!("{method} log"),
            What::BothCsmf => format!("both methods{group}"),
            What::BothPlot => format!("both methods plot{group}"),
            What::Edited => "edited".to_owned(),
            What::Corrections => "corrections".to_owned(),
        };
        format!("{stem} - {kind}.{}", what.ending())
    }

    /// The file's bytes.
    pub fn bytes(&self, what: What) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        if what == What::Edited {
            return Ok(self.sheet.to_csv());
        }
        if what == What::Corrections {
            return Ok(self.corrections.to_csv(&self.sheet.headers));
        }
        let answers = self.answers.as_ref().ok_or("There are no answers yet.")?;
        let causes: Vec<&Causes> = self.runs.iter().map(|r| &r.causes).collect();
        let rows = &answers.converted.rows;
        let review = &answers.review;
        match what {
            What::Workbook => {
                let added = Added::new(&self.sheet, review, rows, &causes);
                let methods: Vec<String> = causes.iter().map(|c| described(c)).collect();
                write_xlsx(
                    &self.sheet,
                    review,
                    &added,
                    About {
                        methods: &methods,
                        corrected: &self.corrected,
                        found: &answers.found,
                    },
                    Cursor::new(&mut out),
                )
                .map_err(|e| e.to_string())
            }
            What::Notes => {
                let added = Added::new(&self.sheet, review, rows, &causes);
                ava_output::write_csv(&self.sheet, &added, &mut out).map_err(|e| e.to_string())
            }
            What::Checked => {
                write_csv(&answers.checked.records, &mut out).map_err(|e| e.to_string())
            }
            What::Converted => {
                write_csv(&answers.converted.records, &mut out).map_err(|e| e.to_string())
            }
            What::Changes => write_changes(&answers.checked, &mut out).map_err(|e| e.to_string()),
            What::Edited | What::Corrections => Ok(()),
            What::Csmf | What::Plot | What::Deaths(_) | What::Probabilities | What::Log => {
                let run = self.shown().ok_or("Run a method first.")?;
                self.result(what, run, answers, &mut out)
            }
            What::BothCsmf | What::BothPlot => self.both(what, &mut out),
        }?;
        Ok(match what.ending() {
            "csv" => for_excel(out),
            _ => out,
        })
    }

    fn result(
        &self,
        what: What,
        run: &Finished,
        answers: &Answers,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let (causes, source) = (&run.causes, &run.source);
        let view = self.look.view;
        let shown = || {
            let of = self.look.groups().into_iter();
            let of = of.filter_map(|g| causes.csmf(g, self.look.undetermined));
            let all: Vec<_> = of.collect();
            match all.is_empty() {
                true => Err("There is no death in this group."),
                false => Ok(all),
            }
        };
        match what {
            What::Csmf => csmf_csv(&shown()?, causes, source, view.percent, out),
            What::Plot => {
                let groups = shown()?;
                let reach = reach(groups.iter().map(|g| &**g), view, &helvetica);
                let parts = groups.iter().map(|g| {
                    let picture = plot(g, view, 640.0, reach, &helvetica);
                    (crate::results::title(g, view.percent), picture)
                });
                let mut about = Vec::new();
                if causes.sampled().is_some() {
                    about.push(DOTS.to_owned());
                }
                about.push(described(causes));
                *out = Picture::stacked(parts.collect()).pdf(
                    &format!("Causes of death, {}", causes.method.name()),
                    &caption(source, about),
                );
                Ok(())
            }
            What::Deaths(want) => deaths_csv(
                causes,
                source,
                &answers.review,
                &answers.converted.rows,
                &answers.checked.records,
                want,
                out,
            ),
            What::Probabilities => probabilities_csv(causes, out),
            _ => {
                let text = log(causes, source, &answers.review, run.took);
                // Notepad on an older Windows shows lines that end the other way as one line.
                *out = match cfg!(windows) {
                    true => text.replace('\n', "\r\n").into_bytes(),
                    false => text.into_bytes(),
                };
                Ok(())
            }
        }
        .map_err(|e| e.to_string())
    }

    /// The files that compare the methods.
    fn both(&self, what: What, out: &mut Vec<u8>) -> Result<(), String> {
        let [one, two] = [Method::InterVa5, Method::InSilicoVa].map(|m| self.run(m));
        let (one, two) = one.zip(two).ok_or("Run both methods first.")?;
        let view = self.look.view;
        let groups = crate::compare::compared(one, two, &self.look);
        if groups.is_empty() {
            return Err("There is no death in this group.".into());
        }
        if what == What::BothCsmf {
            let (a, b) = (&one.causes, &two.causes);
            let source = crate::compare::source(one, two);
            return compared_csv(&groups, a, b, &source, view.percent, out)
                .map_err(|e| e.to_string());
        }
        let reach = reach_of_both(&groups, view, &helvetica);
        let parts = groups.iter().map(|g| {
            let picture = plot_both(g, view, 640.0, reach, &helvetica);
            (crate::compare::title(g, view.percent), picture)
        });
        let about = vec![
            DOTS.to_owned(),
            described(&one.causes),
            described(&two.causes),
        ];
        *out = Picture::stacked(parts.collect()).pdf(
            "Causes of death, InterVA5 and InSilicoVA",
            &caption(&crate::compare::source(one, two), about),
        );
        Ok(())
    }
}

const DOTS: &str =
    "Dots are the means, and lines the 95% intervals. Causes from injuries have no interval.";

/// The lines under a plot's title in its file.
fn caption(source: &Source, about: Vec<String>) -> Vec<String> {
    let mut lines = vec![format!(
        "Data: {}. AVA {}",
        if writable(&source.file) {
            source.file.as_str()
        } else {
            // The plot's file has Western European letters only.
            "the file that the log names"
        },
        env!("CARGO_PKG_VERSION")
    )];
    lines.extend(about);
    let n = source.accepted.len();
    if n > 0 {
        let s = if n == 1 { "problem" } else { "problems" };
        lines.push(format!("Made with {n} known {s} in the data: see the log."));
    }
    lines
}

/// How a method was run.
fn described(causes: &Causes) -> String {
    let m = causes.result.metadata();
    let how = format!(
        "{} ({}): {}",
        m.algorithm(),
        m.algorithm_version(),
        causes.settings()
    );
    match causes.unsettled() {
        Some(but) => format!("{how}. {but}."),
        None => how,
    }
}

/// Writes a file, never over the file the data came from.
pub fn write(work: &Work, what: What, source: Option<&Path>, path: &Path) -> Result<(), String> {
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    if source.is_some_and(|s| same(s, path)) {
        return Err("That is your own file, which AVA never changes. Choose another name.".into());
    }
    let bytes = work.bytes(what)?;
    replace(path, &bytes).map_err(|e| format!("The file could not be written: {}.", in_words(&e)))
}

/// Writes the file beside where it goes, then puts it there in one step. So a full disk never
/// leaves half a file in the place of a good one, and nothing is written through a second name of
/// the user's own file.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if path.is_dir() {
        return Err(std::io::ErrorKind::IsADirectory.into());
    }
    // A new file in its place would not have what protects this one.
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    // A short name, because the file's own may be as long as the computer allows.
    static SAVES: AtomicU32 = AtomicU32::new(0);
    let (program, save) = (std::process::id(), SAVES.fetch_add(1, Relaxed));
    let beside = path.with_file_name(format!(".ava-{program}-{save}.tmp"));
    let whole = || {
        let mut file = std::fs::File::create(&beside)?;
        file.write_all(bytes)?;
        // A folder on another computer may say only now that it is full. Not every disk can do this.
        match file.sync_all() {
            Err(e) if matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => {
                Err(e)
            }
            _ => Ok(()),
        }
    };
    let done = whole().and_then(|()| std::fs::rename(&beside, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    done
}

/// The date and time now, for a file's name: `2026-12-22_2130Z`. The Z says it is the time in
/// Greenwich, not here.
pub fn now() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let seconds = since.map_or(0, |d| d.as_secs());
    let (y, m, d) = date(seconds / 86_400);
    let minutes = seconds / 60 % 1440;
    format!(
        "{y:04}-{m:02}-{d:02}_{:02}{:02}Z",
        minutes / 60,
        minutes % 60
    )
}

/// The date so many days after 1 January 1970 (Howard Hinnant's method).
fn date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    (yoe + era * 400 + u64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_as_long_as_the_computer_allows_can_be_saved() {
        let folder = std::env::temp_dir().join(format!("ava-long-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Three bytes a letter: 251, and the ending.
        let path = folder.join("ሀ".repeat(83) + "ab.csv");
        for bytes in [b"first", b"again"] {
            replace(&path, bytes).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        let longer = folder.join("x".repeat(300) + ".csv");
        let why = in_words(&replace(&longer, b"x").unwrap_err());
        assert!(
            why.contains("too long") && !why.contains("os error"),
            "{why}"
        );
        let gone = folder.join("gone").join("a.csv");
        assert_eq!(
            replace(&gone, b"x").unwrap_err().kind(),
            ErrorKind::NotFound
        );
        // Nothing is left beside the file.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(11_016), (2000, 2, 29));
        assert_eq!(date(20_809), (2026, 12, 22));
        assert_eq!(date(47_540), (2100, 2, 28));
        assert_eq!(date(47_541), (2100, 3, 1));
    }
}
