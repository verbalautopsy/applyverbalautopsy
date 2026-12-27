//! The files with a method's results. Every row says where its numbers come from.

use std::io::Write;
use std::sync::Arc;

use ava_core::{PROGRAM_VERSION, RecordSet, Response};
use ava_insilico::Held;
use ava_intake::Sheet;

use crate::causes::{Age, Causes, Csmf, Group, Sex};
use crate::review::Review;
use crate::write::WriteError;

/// Where the deaths came from, and what the user accepted or corrected.
#[derive(Clone, Default, Debug)]
pub struct Source {
    pub file: String,
    pub questionnaire: String,
    /// The problems AVA reported and the user went on with.
    pub accepted: Vec<String>,
    /// What the user corrected in AVA.
    pub corrected: Vec<String>,
}

impl Source {
    pub fn accepted(&self) -> String {
        self.accepted.join("; ")
    }
}

/// A share as the user asked to see it.
pub fn written(share: f64, percent: bool) -> String {
    match percent {
        true => format!("{:.1}%", 100.0 * share),
        false => format!("{share:.3}"),
    }
}

/// How long a run took: "0.03 seconds", "12.4 seconds", "245.0 seconds (4 min 5 s)".
pub fn in_words(took: std::time::Duration) -> String {
    let s = took.as_secs_f64();
    match s {
        ..1.0 => format!("{s:.2} seconds"),
        ..60.0 => format!("{s:.1} seconds"),
        _ => format!("{s:.1} seconds ({} min {} s)", s as u64 / 60, s as u64 % 60),
    }
}

/// What the user went on with, and what the method said of its own run.
pub(crate) fn problems(source: &Source, causes: &Causes) -> String {
    let accepted = source.accepted.iter().map(String::as_str);
    accepted
        .chain(causes.unsettled())
        .collect::<Vec<_>>()
        .join("; ")
}

/// The columns that say where a number comes from.
const FROM: [&str; 7] = [
    "method",
    "method_version",
    "settings",
    "program",
    "data_file",
    "data_sha256",
    "accepted_problems",
];

fn from(causes: &Causes, source: &Source) -> [String; 7] {
    let m = causes.result.metadata();
    [
        m.algorithm().to_owned(),
        m.algorithm_version().to_owned(),
        causes.settings(),
        format!("{} {}", m.program(), m.program_version()),
        source.file.clone(),
        m.data_sha256().as_str().to_owned(),
        problems(source, causes),
    ]
}

/// The CSMF of each group in turn: every cause, largest first, and the undetermined share where the
/// method has one.
pub fn csmf_csv(
    groups: &[Arc<Csmf>],
    causes: &Causes,
    source: &Source,
    percent: bool,
    out: impl Write,
) -> Result<(), WriteError> {
    let mut w = csv::Writer::from_writer(out);
    let head = [
        "cause_code",
        "cause",
        "unit",
        "csmf",
        "sd",
        "median",
        "lower_95",
        "upper_95",
        "deaths",
        "sex",
        "age_group",
    ];
    w.write_record(head.iter().chain(&FROM))?;
    let from = from(causes, source);
    let number = |x: f64| (if percent { 100.0 * x } else { x }).to_string();
    let unit = if percent { "percent" } else { "proportion" };
    for csmf in groups {
        let last = [
            csmf.deaths.to_string(),
            csmf.group.sex.map_or("all", Sex::word).to_owned(),
            csmf.group.age.map_or("all", Age::word).to_owned(),
        ];
        let mut row = |code: &str, label: &str, numbers: [String; 5]| {
            let start = [code, label, unit].into_iter();
            let rest = numbers.iter().chain(&last).chain(&from);
            w.write_record(start.chain(rest.map(String::as_str)))
        };
        for s in &csmf.shares {
            let code = causes.result.causes().get(s.cause).map_or("", |c| &c.code);
            let spread = match s.spread {
                Some(i) => [i.sd, i.median, i.lower, i.upper].map(number),
                None => Default::default(),
            };
            let [sd, median, lower, upper] = spread;
            row(code, &s.label, [number(s.share), sd, median, lower, upper])?;
        }
        if let Some(u) = csmf.undetermined {
            let none = String::new;
            row(
                "undetermined",
                "Undetermined",
                [number(u), none(), none(), none(), none()],
            )?;
        }
    }
    w.flush()?;
    Ok(())
}

/// What the user asked to have in the file with each death's causes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Want {
    pub probabilities: bool,
    /// The answers the method read, after the data check.
    pub answers: bool,
}

/// One row for each interview: who it was and its causes, or why it has none.
///
/// `rows` gives the interview of each record.
pub fn deaths_csv(
    causes: &Causes,
    source: &Source,
    review: &Review,
    rows: &[usize],
    records: &RecordSet,
    want: Want,
    out: impl Write,
) -> Result<(), WriteError> {
    let mut w = csv::Writer::from_writer(out);
    let details = causes.sampled().is_none();
    let mut head = vec!["id", "sex", "age_group", "status"];
    for (cause, p, ends) in [
        ("cause1", "probability1", ["lower1_95", "upper1_95"]),
        ("cause2", "probability2", ["lower2_95", "upper2_95"]),
        ("cause3", "probability3", ["lower3_95", "upper3_95"]),
    ] {
        head.push(cause);
        if want.probabilities {
            head.push(p);
            if !details {
                head.extend(ends);
            }
        }
    }
    if details {
        if want.probabilities {
            head.push("undetermined");
        }
        for (what, p) in [
            ("pregnancy", "pregnancy_probability"),
            ("circumstances", "circumstances_probability"),
        ] {
            head.push(what);
            if want.probabilities {
                head.push(p);
            }
        }
        head.push("tied");
    }
    head.push("why_none");
    head.extend(FROM);
    if want.answers {
        head.extend(records.indicators().iter().map(String::as_str));
    }
    w.write_record(&head)?;

    let from = from(causes, source);
    let mut record_of = vec![None; review.rows.len()];
    for (record, row) in rows.iter().enumerate() {
        record_of[*row] = Some(record);
    }
    for (interview, record) in review.rows.iter().zip(record_of) {
        let who = record.and_then(|r| causes.who(r));
        let verdict = verdict(causes, record);
        let mut row = vec![
            interview.id.clone(),
            who.map_or("", |w| w.sex.word()).to_owned(),
            who.map_or("", |w| w.age.word()).to_owned(),
            verdict.word().to_owned(),
        ];
        let reported = match record.filter(|_| verdict != Verdict::None) {
            // InterVA5 reports up to three causes. InSilicoVA's are its three most probable.
            Some(r) if details => {
                let all = causes.result.records()[r].assignment();
                let all = all.map_or(&[][..], |a| a.causes());
                all.iter().map(|c| (c.cause, c.likelihood)).collect()
            }
            Some(r) => causes.leading(r),
            None => Vec::new(),
        };
        for k in 0..3 {
            let one = reported.get(k);
            row.push(one.map_or(String::new(), |c| causes.label(c.0).to_owned()));
            if want.probabilities {
                row.push(one.map_or(String::new(), |c| c.1.to_string()));
                if !details {
                    let ends = one.and_then(|c| causes.interval(record?, c.0));
                    row.extend(numbers(ends));
                }
            }
        }
        if details {
            let d = record.filter(|_| verdict != Verdict::None);
            if want.probabilities {
                let left = d.and_then(|r| causes.result.records()[r].assignment());
                row.push(left.map_or(String::new(), |a| a.indeterminate_share().to_string()));
            }
            for one in [
                d.and_then(|r| causes.pregnancy(r)),
                d.and_then(|r| causes.circumstances(r)),
            ] {
                row.push(one.map_or(String::new(), |(name, _)| name.to_owned()));
                if want.probabilities {
                    let p = one.and_then(|(_, p)| p);
                    row.push(p.map_or(String::new(), |p| p.to_string()));
                }
            }
            let tied = d.and_then(|r| causes.details(r)).map(|d| d.tied);
            row.push(tied.map_or("", |t| if t { "yes" } else { "no" }).to_owned());
        }
        row.push(why_none(causes, interview, record));
        row.extend(from.iter().cloned());
        if want.answers {
            let answers = record.map(|r| records.records()[r].responses());
            row.extend((0..records.indicators().len()).map(|k| {
                let one = match answers.map(|a| a[k]) {
                    Some(Response::Yes) => "y",
                    Some(Response::No) => "n",
                    Some(Response::Missing) => "-",
                    None => "",
                };
                one.to_owned()
            }));
        }
        w.write_record(&row)?;
    }
    w.flush()?;
    Ok(())
}

/// The two ends of an interval, or two empty cells.
fn numbers(ends: Option<[f64; 2]>) -> [String; 2] {
    ends.map_or_else(Default::default, |e| e.map(|x| x.to_string()))
}

/// Every death's probability of every cause, each with its 95% interval if the method has them.
pub fn probabilities_csv(causes: &Causes, out: impl Write) -> Result<(), WriteError> {
    let mut w = csv::Writer::from_writer(out);
    let intervals = causes.sampled().is_some();
    let mut head = vec!["id".to_owned()];
    for c in causes.result.causes().iter() {
        head.push(c.label.clone());
        if intervals {
            head.extend(["lower_95", "upper_95"].map(|end| format!("{} {end}", c.label)));
        }
    }
    w.write_record(&head)?;
    for (k, r) in causes.result.records().iter().enumerate() {
        let mut row = vec![r.id.as_str().to_owned()];
        for (c, p) in r.probabilities().into_iter().flatten().enumerate() {
            row.push(p.to_string());
            if intervals {
                row.extend(numbers(causes.interval(k, c)));
            }
        }
        // A death without a result has empty cells.
        row.resize(head.len(), String::new());
        w.write_record(&row)?;
    }
    w.flush()?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Verdict {
    /// The interview was left out, or the method gives it no cause.
    None,
    Undetermined,
    Cause,
}

impl Verdict {
    fn word(self) -> &'static str {
        match self {
            Verdict::None => "no cause",
            Verdict::Undetermined => "undetermined",
            Verdict::Cause => "cause",
        }
    }
}

pub(crate) fn verdict(causes: &Causes, record: Option<usize>) -> Verdict {
    let of = record.and_then(|r| causes.result.records()[r].assignment());
    match of {
        None => Verdict::None,
        Some(a) if a.causes().is_empty() => Verdict::Undetermined,
        Some(_) => Verdict::Cause,
    }
}

/// Why an interview has no cause: what AVA said when it left it out, or what the method says.
fn why_none(causes: &Causes, interview: &crate::Row, record: Option<usize>) -> String {
    if verdict(causes, record) != Verdict::None {
        return String::new();
    }
    if interview.status == crate::Status::LeftOut {
        return interview.note(crate::Status::LeftOut);
    }
    let why = record.and_then(|r| causes.why_none(r));
    why.unwrap_or_default().to_owned()
}

/// The columns AVA adds to the user's file: the ID, status and note of each interview, and what
/// each method that was run says of it.
#[derive(Debug)]
pub struct Added {
    pub names: Vec<&'static str>,
    /// By interview.
    pub cells: Vec<Vec<String>>,
}

/// The first three of AVA's columns.
pub const ABOUT: usize = 3;

impl Added {
    /// `rows` gives the interview of each record.
    pub fn new(sheet: &Sheet, review: &Review, rows: &[usize], runs: &[&Causes]) -> Self {
        let mut names = ava_intake::OUR_COLUMNS[..ABOUT].to_vec();
        for c in runs {
            let at = ABOUT + 3 * c.method as usize;
            names.extend(&ava_intake::OUR_COLUMNS[at..at + 3]);
        }
        let mut record_of = vec![None; sheet.rows.len()];
        for (record, row) in rows.iter().enumerate() {
            record_of[*row] = Some(record);
        }
        let of = |(interview, record): (&crate::Row, Option<usize>)| {
            let mut note = interview.note(crate::Status::Note);
            let mut cells = Vec::new();
            for c in runs {
                let verdict = verdict(c, record);
                if verdict == Verdict::None && interview.status != crate::Status::LeftOut {
                    let why = why_none(c, interview, record);
                    let space = if note.is_empty() { "" } else { " " };
                    note += &format!("{space}{} gives no cause: {why}.", c.method.name());
                }
                let result = record.map(|r| &c.result.records()[r]);
                let top = result.and_then(|r| r.assignment()?.causes().first());
                cells.push(match (verdict, top) {
                    (Verdict::Cause, Some(t)) => c.label(t.cause).to_owned(),
                    (Verdict::Undetermined, _) => "undetermined".to_owned(),
                    _ => "none".to_owned(),
                });
                cells.push(top.map_or(String::new(), |t| {
                    ((1e4 * t.likelihood).round() / 1e4).to_string()
                }));
                let leading = record.map_or_else(Vec::new, |r| c.leading(r));
                let list = leading.iter();
                let list = list.map(|(k, p)| format!("{} {}", c.label(*k), short(*p)));
                cells.push(list.collect::<Vec<_>>().join("; "));
            }
            let mut all = vec![
                interview.id.clone(),
                interview.status.word().to_owned(),
                note,
            ];
            all.extend(cells);
            all
        };
        Self {
            names,
            cells: review.rows.iter().zip(record_of).map(of).collect(),
        }
    }
}

/// A probability to two decimals. One just under 1 stays under it.
fn short(p: f64) -> String {
    match p {
        p if (0.995..1.0).contains(&p) => ">0.99".to_owned(),
        p => format!("{p:.2}"),
    }
}

/// What happened in a run, for people and for the record.
pub fn log(causes: &Causes, source: &Source, review: &Review, took: std::time::Duration) -> String {
    let m = causes.result.metadata();
    let mut out = Vec::new();
    let mut say = |what: &str, value: String| {
        if !value.is_empty() {
            out.push(format!("{what}: {value}"));
        }
    };
    say("Program", format!("AVA {PROGRAM_VERSION}"));
    say("Data file", source.file.clone());
    say("SHA-256 of the data file", m.data_sha256().as_str().into());
    say("Read as", source.questionnaire.clone());
    say(
        "Method",
        format!("{} ({})", m.algorithm(), m.algorithm_version()),
    );
    say("Settings", causes.settings());
    say("Time", in_words(took));
    say("Records in the file", review.rows.len().to_string());
    say(
        "Deaths with a result",
        causes.deaths(Group::default()).to_string(),
    );
    if let Some(s) = causes.sampled() {
        say("Deaths in the model", s.in_model.to_string());
        say(
            "Deaths from injury, worked out apart",
            s.injuries.to_string(),
        );
        say("Iterations run", s.iterations.to_string());
        let word = match (s.in_model, s.settled) {
            (0, _) => "nothing to settle: a fixed rule gives the causes of deaths from injury",
            (_, true) => "yes",
            (_, false) => "NO",
        };
        say("The results have settled", word.into());
        if !s.agrees {
            say(
                "Problem",
                if s.few() {
                    "the CSMFs are far from the deaths' own causes, which can happen with so few deaths. Run again with two other seeds. If the CSMFs stay much the same, use them with care."
                } else {
                    "the CSMFs do not agree with the deaths' own causes. Do not use them."
                }
                .into(),
            );
        }
        let named = |part: &dyn Fn(&Held) -> f64| {
            let some = s.held.iter().filter(|h| part(h) > 0.0);
            let each = some.map(|h| {
                let percent = (100.0 * part(h)).round().max(1.0);
                format!("{} (in {percent}% of the iterations kept)", h.grade)
            });
            each.collect::<Vec<_>>().join(", ")
        };
        let by_data = named(&|h| h.by_data);
        if !by_data.is_empty() {
            say(
                "Grades set halfway between their neighbours, not drawn from the data",
                format!(
                    "{by_data}. The data do not fit the experts' order here, and AVA does what InSilicoVA does"
                ),
            );
        }
        let expected = named(&|h| h.part - h.by_data);
        if !expected.is_empty() {
            say(
                "Grades set halfway between their neighbours whatever the data are",
                format!(
                    "{expected}. This is usual with several hundred deaths or more, because InSilicoVA's lower limit, 0.0001, leaves almost no room for the lowest grades. It hardly changes the results"
                ),
            );
        }
        for c in &s.convergence {
            let word = match c.test.passed() {
                true => "settled",
                false => "NOT settled",
            };
            let share = written(c.share, true);
            say(word, format!("{} ({share})", causes.label(c.cause)));
        }
    }
    for (what, list) in [
        ("Corrected in AVA", &source.corrected),
        ("Problem the user went on with", &source.accepted),
    ] {
        list.iter().for_each(|l| say(what, l.clone()));
    }
    out.push(String::new());
    out.push("Records left out, or with every cause ruled out:".to_owned());
    let start = out.len();
    let by_id = causes.result.records().iter();
    let mut why: std::collections::HashMap<&str, &str> = by_id
        .enumerate()
        .filter_map(|(k, r)| Some((r.id.as_str(), causes.why_none(k)?)))
        .collect();
    for i in &review.rows {
        let own = why.remove(i.id.as_str());
        if i.status == crate::Status::LeftOut {
            out.push(format!("{}: {}", i.id, i.note(crate::Status::LeftOut)));
        } else if let Some(own) = own {
            out.push(format!("{}: {own}", i.id));
        }
    }
    if out.len() == start {
        out.push("none".to_owned());
    }
    out.join("\n") + "\n"
}
