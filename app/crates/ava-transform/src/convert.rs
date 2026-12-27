//! Applies the rules to a file, and says what happened.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write;

use ava_core::{Coding, RecordSet, Response, VaRecord};
use ava_intake::answers::{Said, Tick, said, tick};
use ava_intake::instrument::{Field, Instrument};
use ava_intake::{
    Corrections, Finding, Level, Report, Role, Sheet, Sure, consents, good, interviews, plural,
    thousands,
};
use rayon::prelude::*;

use crate::age::{Age, Source};
use crate::rules::{Atom, Branch, Code, Rules, Writes, indicators, rules};

#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("AVA does not know which questionnaire this file came from")]
    NoInstrument,
    #[error("AVA cannot convert {0} data")]
    NotSupported(&'static str),
    #[error("no record in the file can be used: none has consent")]
    NoInterviews,
    #[error(transparent)]
    Records(#[from] ava_core::Error),
}

/// What was in the cells the conversion read.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tally {
    /// Answers read as they stand.
    pub answers: usize,
    /// "Don't know" and "refused", in words.
    pub dont_know: usize,
    /// "Don't know" and "refused" written as a number, such as 99.
    pub coded: usize,
    /// Cells that are not an answer to their question.
    pub strange: usize,
    /// Durations below zero.
    pub negative: usize,
}

impl Tally {
    fn add(mut self, o: Tally) -> Tally {
        self.answers += o.answers;
        self.dont_know += o.dont_know;
        self.coded += o.coded;
        self.strange += o.strange;
        self.negative += o.negative;
        self
    }
}

/// A cell that is not an answer to its question.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Unread {
    /// Its row and column in the file (from 0).
    pub row: usize,
    pub column: usize,
    /// A length of time below zero.
    pub negative: bool,
}

/// The converted file.
#[derive(Debug)]
pub struct Converted {
    /// One record for each interview used, with the 353 indicators in the probbase's order.
    pub records: RecordSet,
    /// The row of the original file each record came from (from 0).
    pub rows: Vec<usize>,
    /// Indicators the questionnaire has no question for.
    pub not_asked: Vec<&'static str>,
    pub tally: Tally,
    /// The cells left out as `strange` or `negative`, by row.
    pub unread: Vec<Unread>,
    /// Report 2's part on the conversion.
    pub findings: Vec<Finding>,
}

impl Converted {
    /// How many cells are yes, no and missing.
    pub fn counts(&self) -> [usize; 3] {
        let mut n = [0; 3];
        for r in self.records.records().iter().flat_map(VaRecord::responses) {
            n[match r {
                Response::Yes => 0,
                Response::No => 1,
                Response::Missing => 2,
            }] += 1;
        }
        n
    }
}

/// A cell, once the numbers that are codes are recognised.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cell {
    Blank,
    /// Asked, but not known.
    Unknown,
    Codes(u64),
    Number(f64),
}

/// What a condition says of one death.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Truth {
    Yes,
    No,
    Unknown,
    /// None of its questions was answered.
    Blank,
}

/// The columns that hold one question.
struct Question {
    field: usize,
    columns: Vec<usize>,
    /// One choice each, as some programs export a question with many answers.
    choices: Vec<(usize, u64)>,
}

/// Rows of the file, each with its indicators.
type Rows = Vec<(usize, Vec<Response>)>;

/// Rows read together: enough for the memory of values already seen to pay.
const CHUNK: usize = 512;

/// Reads one file by the rules of its questionnaire.
pub struct Converter<'a> {
    sheet: &'a Sheet,
    user: &'a Corrections,
    instrument: &'static Instrument,
    rules: Rules,
    age: Source,
    questions: Vec<Question>,
    /// Field to its place in `questions`.
    place: Vec<Option<usize>>,
    /// The column that holds the consent answer.
    consent: Option<usize>,
    /// Whether each interview has consent.
    consented: Vec<bool>,
    id_column: Option<usize>,
    version: &'static str,
    /// The same file read as the other versions it fits, where their rules differ.
    others: Vec<Converter<'a>>,
}

/// Looks at a file as [`ava_intake::examine`] does. Where the file fits several versions of its
/// questionnaire, and they would give other indicators, the report asks which version it is.
pub fn examine(sheet: &Sheet, user: &Corrections) -> Report {
    let mut report = ava_intake::examine(sheet, user);
    if !report.can_go_on() {
        // Something else comes first.
        return report;
    }
    let converter = Converter::new(sheet, &report, user);
    if let Some(finding) = converter.ok().and_then(|c| c.which_version()) {
        let verdict = &mut report.verdict;
        if verdict.sure == Sure::Sure && !verdict.told {
            verdict.sure = Sure::Unsure;
        }
        report.findings.push(finding);
        report.findings.sort_by_key(|f| f.level);
    }
    report
}

/// Converts the interviews that have consent. `report` is what [`examine`] said of
/// the same file with the same corrections.
pub fn convert(
    sheet: &Sheet,
    report: &Report,
    user: &Corrections,
) -> Result<Converted, ConvertError> {
    Converter::new(sheet, report, user)?.convert()
}

impl<'a> Converter<'a> {
    pub fn new(
        sheet: &'a Sheet,
        report: &Report,
        user: &'a Corrections,
    ) -> Result<Self, ConvertError> {
        let best = report
            .verdict
            .candidates
            .first()
            .ok_or(ConvertError::NoInstrument)?;
        let versions = best.versions.iter().map(|&v| best.instrument.versions[v]);
        let mut read = Vec::new();
        for v in versions {
            let one = Self::of_version(sheet, report, user, best.instrument, v)?;
            if read.iter().all(|r: &Self| r.rules != one.rules) {
                read.push(one);
            }
        }
        let mut read = read.into_iter();
        let mut first = read.next().ok_or(ConvertError::NoInstrument)?;
        first.others = read.collect();
        Ok(first)
    }

    fn of_version(
        sheet: &'a Sheet,
        report: &Report,
        user: &'a Corrections,
        instrument: &'static Instrument,
        version: &'static str,
    ) -> Result<Self, ConvertError> {
        let rules =
            rules(instrument, version).ok_or(ConvertError::NotSupported(instrument.title))?;
        let age = Source::of(instrument);

        // The questions the rules read, and the columns that hold them.
        let mut fields: Vec<usize> = age.fields();
        for a in rules.rules.iter().flat_map(|r| atoms(&r.branches)) {
            match a {
                Atom::Answer { field, .. } => fields.push(*field),
                Atom::Amount { parts, .. } => fields.extend(parts.iter().map(|p| p.0)),
                Atom::Age(_) => {}
            }
        }
        fields.sort_unstable();
        fields.dedup();
        let mut place = vec![None; instrument.fields.len()];
        let mut questions = Vec::new();
        for field in fields {
            let mut q = Question {
                field,
                columns: Vec::new(),
                choices: Vec::new(),
            };
            for (c, column) in report.columns.iter().enumerate() {
                match column.role {
                    Role::Question(f) if f == field => q.columns.push(c),
                    Role::Choice(f, code) if f == field => {
                        let at = instrument.fields[f].codes.iter().position(|x| *x == code);
                        q.choices.extend(at.map(|at| (c, 1 << at)));
                    }
                    _ => {}
                }
            }
            if !q.columns.is_empty() || !q.choices.is_empty() {
                place[field] = Some(questions.len());
                questions.push(q);
            }
        }
        let consent: Vec<usize> = (0..report.columns.len())
            .filter(|&c| {
                let f = report.columns[c].question();
                f.is_some() && f == instrument.consent
            })
            .collect();
        let consented = match (instrument.consent, &consent[..]) {
            (Some(f), [_, ..]) => consents(sheet, &consent, &instrument.fields[f], user),
            _ => vec![true; sheet.rows.len()],
        };

        Ok(Converter {
            sheet,
            user,
            instrument,
            rules,
            age,
            questions,
            place,
            consent: consent.first().copied(),
            consented,
            id_column: report.id_column,
            version,
            others: Vec::new(),
        })
    }

    pub fn convert(&self) -> Result<Converted, ConvertError> {
        let sheet = self.sheet;
        let chunks: Vec<(Rows, Tally, Vec<Unread>)> = (0..sheet.rows.len())
            .step_by(CHUNK)
            .collect::<Vec<_>>()
            .par_iter()
            .map(|&start| self.chunk(start, (start + CHUNK).min(sheet.rows.len())))
            .collect();
        let tally = chunks.iter().fold(Tally::default(), |t, c| t.add(c.1));

        let mut unread: Vec<Unread> = chunks.iter().flat_map(|c| c.2.iter().copied()).collect();
        unread.sort_unstable();

        let mut rows = Vec::new();
        let mut records = Vec::new();
        let mut ids = Ids::default();
        for (row, responses) in chunks.into_iter().flat_map(|c| c.0) {
            let id = self.id_column.map_or("", |c| sheet.cell(row, c)).trim();
            records.push(VaRecord::new(ids.unique(id, sheet.number(row)), responses)?);
            rows.push(row);
        }
        if records.is_empty() {
            return Err(ConvertError::NoInterviews);
        }
        let records = RecordSet::new(
            indicators().iter().map(|s| (*s).to_owned()).collect(),
            records,
        )?;
        let not_asked: Vec<&'static str> = self
            .rules
            .rules
            .iter()
            .filter(|r| r.branches.is_empty())
            .map(|r| r.indicator)
            .collect();
        let mut out = Converted {
            records,
            rows,
            not_asked,
            tally,
            unread,
            findings: Vec::new(),
        };
        out.findings = self.findings(&out);
        Ok(out)
    }

    /// The columns whose answers in this row made an indicator "yes".
    pub fn sources(&self, row: usize, indicator: usize) -> Vec<usize> {
        let cell = |field: usize| {
            self.place[field].map_or(Cell::Blank, |p| {
                self.question(&self.questions[p], row, row + 1, &mut Default::default())[0]
            })
        };
        let mut out = Vec::new();
        // The first branch that says "yes", and the answers it needed.
        for b in &self.rules.rules[indicator].branches {
            for all in &b.any {
                let answers = || all.iter().filter(|a| !matches!(a, Atom::Age(_)));
                if b.writes == Writes::OnlyNo
                    || !answers().all(|a| truth(a, &cell, None) == Truth::Yes)
                {
                    continue;
                }
                for a in answers() {
                    let fields: Vec<usize> = match a {
                        Atom::Answer { field, .. } => vec![*field],
                        Atom::Amount { parts, .. } => parts.iter().map(|p| p.0).collect(),
                        Atom::Age(_) => Vec::new(),
                    };
                    let held = fields.iter().filter_map(|&f| self.place[f]);
                    out.extend(held.flat_map(|p| self.answered(&self.questions[p], row)));
                }
            }
            if !out.is_empty() {
                break;
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The columns that hold a question's answer in this row.
    fn answered(&self, q: &Question, row: usize) -> Vec<usize> {
        let field = &self.instrument.fields[q.field];
        let read = |c: &usize| {
            !matches!(
                said(self.sheet.cell(row, *c), field, self.user),
                Said::Blank
            )
        };
        let mut out: Vec<usize> = q.columns.iter().copied().filter(read).take(1).collect();
        out.extend(
            q.choices
                .iter()
                .filter(|&&(c, bit)| tick(self.sheet.cell(row, c), code(field, bit)) == Tick::Yes)
                .map(|c| c.0),
        );
        out
    }

    /// The column that holds the consent answer.
    pub fn consent_column(&self) -> Option<usize> {
        self.consent
    }
}

/// The choice that `bit` stands for.
fn code(field: &Field, bit: u64) -> &'static str {
    field.codes[bit.trailing_zeros() as usize]
}

fn atoms(branches: &[Branch]) -> impl Iterator<Item = &Atom> {
    branches.iter().flat_map(|b| b.any.iter().flatten())
}

/// Every record gets its own ID, so that no two results can be confused.
#[derive(Default)]
struct Ids {
    seen: HashSet<String>,
}

impl Ids {
    /// The file's own ID; with its row when it is blank or already taken.
    fn unique(&mut self, id: &str, row: usize) -> String {
        let mut out = match id {
            "" => format!("row {row}"),
            _ => id.to_owned(),
        };
        while !self.seen.insert(out.clone()) {
            out = format!("{out} (row {row})");
        }
        out
    }
}

impl Converter<'_> {
    fn chunk(&self, start: usize, end: usize) -> (Rows, Tally, Vec<Unread>) {
        let mut tally = (Tally::default(), Vec::new());
        // Each question's cells, for the chunk's rows.
        let cells: Vec<Vec<Cell>> = self
            .questions
            .iter()
            .map(|q| self.question(q, start, end, &mut tally))
            .collect();
        let mut out = Vec::with_capacity(end - start);
        for row in start..end {
            if !self.consented(row) {
                continue;
            }
            let cell =
                |field: usize| self.place[field].map_or(Cell::Blank, |p| cells[p][row - start]);
            let age = self.age.age(self.instrument, |f| match cell(f) {
                Cell::Number(v) => Said::Number(v),
                Cell::Codes(c) => Said::Codes(c),
                _ => Said::Blank,
            });
            let responses = self
                .rules
                .rules
                .iter()
                .map(|r| response(&r.branches, &cell, age))
                .collect();
            out.push((row, responses));
        }
        (out, tally.0, tally.1)
    }

    fn consented(&self, row: usize) -> bool {
        self.consented[row]
    }

    fn question(
        &self,
        q: &Question,
        start: usize,
        end: usize,
        (tally, unread): &mut (Tally, Vec<Unread>),
    ) -> Vec<Cell> {
        let field = &self.instrument.fields[q.field];
        let mut out = vec![Cell::Blank; end - start];
        for &c in &q.columns {
            let mut seen: HashMap<&str, Said> = HashMap::new();
            for row in start..end {
                let value = self.sheet.cell(row, c);
                if value.is_empty() || !self.consented(row) {
                    continue;
                }
                let read = *seen
                    .entry(value)
                    .or_insert_with(|| said(value, field, self.user));
                let cell = match read {
                    Said::Blank => continue,
                    Said::DontKnow => {
                        tally.dont_know += 1;
                        Cell::Unknown
                    }
                    Said::Strange => {
                        tally.strange += 1;
                        unread.push(Unread {
                            row,
                            column: c,
                            negative: false,
                        });
                        Cell::Unknown
                    }
                    Said::Codes(m) => {
                        tally.answers += 1;
                        Cell::Codes(m)
                    }
                    Said::Number(v) => match self.rules.code(q.field, v) {
                        Some(Code::DontKnow | Code::Refused) => {
                            tally.coded += 1;
                            Cell::Unknown
                        }
                        Some(Code::Never) => {
                            tally.answers += 1;
                            Cell::Unknown
                        }
                        None if v < 0.0 => {
                            tally.negative += 1;
                            unread.push(Unread {
                                row,
                                column: c,
                                negative: true,
                            });
                            Cell::Unknown
                        }
                        None => {
                            tally.answers += 1;
                            Cell::Number(v)
                        }
                    },
                };
                // Where two columns hold the question, the first with an answer counts.
                if out[row - start] == Cell::Blank {
                    out[row - start] = cell;
                }
            }
        }
        for &(c, bit) in &q.choices {
            for row in start..end {
                if !self.consented(row) {
                    continue;
                }
                match tick(self.sheet.cell(row, c), code(field, bit)) {
                    Tick::Blank | Tick::No => {}
                    Tick::Yes => {
                        tally.answers += 1;
                        let had = match out[row - start] {
                            Cell::Codes(m) => m,
                            _ => 0,
                        };
                        out[row - start] = Cell::Codes(had | bit);
                    }
                    Tick::Strange => {
                        tally.strange += 1;
                        unread.push(Unread {
                            row,
                            column: c,
                            negative: false,
                        });
                    }
                }
            }
        }
        // "Don't know" is one of the choices such a question has: alone, it is no answer.
        if !q.choices.is_empty() {
            let known = field
                .codes
                .iter()
                .enumerate()
                .filter(|(_, c)| !["dk", "ref"].iter().any(|n| c.eq_ignore_ascii_case(n)))
                .fold(0u64, |m, (i, _)| m | 1 << i);
            for cell in &mut out {
                if let Cell::Codes(m) = cell {
                    *cell = if *m & known == 0 {
                        Cell::Unknown
                    } else {
                        Cell::Codes(*m & known)
                    };
                }
            }
        }
        out
    }

    fn findings(&self, done: &Converted) -> Vec<Finding> {
        let n = done.records.len();
        let names = indicators();
        let has = |name: &str| names.iter().position(|i| *i == name).expect("an indicator");
        let sex = [has("i019a"), has("i019b")];
        let ages: Vec<usize> = ["a", "b", "c", "d", "e", "f", "g"]
            .iter()
            .map(|g| has(&format!("i022{g}")))
            .collect();
        let without = |which: &[usize]| {
            done.records
                .records()
                .iter()
                .zip(&done.rows)
                .filter(|(r, _)| which.iter().all(|&i| r.responses()[i] != Response::Yes))
                .map(|(_, row)| *row)
                .collect::<Vec<_>>()
        };
        let mut out = vec![good(
            "converted",
            format!(
                "{} converted to the 353 indicators",
                interviews(n, "was", "were")
            ),
        )];

        let without_consent = self.sheet.rows.len() - n;
        if without_consent > 0 {
            out.push(Finding {
                rule: "consent",
                level: Level::Note,
                title: format!(
                    "{} left out, because no consent is recorded",
                    interviews(without_consent, "was", "were")
                ),
                detail: String::new(),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        }

        for (what, rule, rows) in [
            ("sex", "no-sex", without(&sex)),
            ("age", "no-age", without(&ages)),
        ] {
            if rows.is_empty() {
                out.push(good(rule, format!("AVA knows every death's {what}")));
            } else {
                out.push(Finding {
                    rule,
                    level: if rows.len() == n {
                        Level::Stop
                    } else {
                        Level::Ask
                    },
                    title: format!(
                        "AVA cannot tell the {what} of {}",
                        if rows.len() == 1 {
                            "1 death".to_owned()
                        } else {
                            format!("{} deaths", thousands(rows.len()))
                        }
                    ),
                    detail: format!(
                        "The methods need it. Without the {what}, a death gets no cause."
                    ),
                    examples: self.sheet.rows_named(&rows),
                    rows: rows.to_vec(),
                });
            }
        }

        let t = done.tally;
        let unknown = t.dont_know + t.coded;
        if unknown > 0 {
            let coded = if t.coded > 0 {
                format!(
                    " {} of them {} written as a number the questionnaire keeps for this, such as 99.",
                    thousands(t.coded),
                    if t.coded == 1 { "was" } else { "were" }
                )
            } else {
                String::new()
            };
            out.push(Finding {
                rule: "dont-know",
                level: Level::Note,
                title: format!(
                    "{} answers were “don't know” or “refused”",
                    thousands(unknown)
                ),
                detail: format!("They count as missing, neither yes nor no.{coded}"),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        }
        if t.strange + t.negative > 0 {
            let read = (t.answers + t.dont_know + t.coded + t.strange + t.negative) as f64;
            let share = (t.strange + t.negative) as f64 / read;
            let negative = if t.negative > 0 {
                format!(
                    " {} were lengths of time below zero.",
                    thousands(t.negative)
                )
            } else {
                String::new()
            };
            out.push(Finding {
                rule: "left-out",
                level: if share > 0.01 { Level::Ask } else { Level::Note },
                title: format!(
                    "{} could not be read as {}",
                    plural(t.strange + t.negative, "cell", "cells"),
                    if t.strange + t.negative == 1 { "an answer" } else { "answers" }
                ),
                detail: format!("AVA counts this as missing.{negative} You can correct the answers on the Data page, or in the file. If they are words, you can say on the Check file page what they mean."),
                examples: Vec::new(), rows: Vec::new(),
            });
        }
        if !done.not_asked.is_empty() {
            out.push(Finding {
                rule: "not-asked",
                level: Level::Note,
                title: format!(
                    "{} does not ask about {} of the 353 indicators",
                    self.instrument.title,
                    done.not_asked.len()
                ),
                detail: "They are missing for every death. The causes they point to are harder to find with this questionnaire.".into(),
                examples: Vec::new(), rows: Vec::new(),
            });
        }
        out.extend(self.which_version());
        out.sort_by_key(|f| f.level);
        out
    }

    /// Asks for the version, if the interviews would get other indicators under another version
    /// that the file fits.
    fn which_version(&self) -> Option<Finding> {
        if self.others.is_empty() {
            return None;
        }
        // The rows that differ, and the indicators, by the other version's place.
        let starts: Vec<usize> = (0..self.sheet.rows.len()).step_by(CHUNK).collect();
        let differ: Vec<(usize, usize, usize)> = starts
            .into_par_iter()
            .flat_map_iter(|start| {
                let end = (start + CHUNK).min(self.sheet.rows.len());
                let mine = self.chunk(start, end).0;
                let mut out = Vec::new();
                for (o, other) in self.others.iter().enumerate() {
                    for ((row, a), (_, b)) in mine.iter().zip(other.chunk(start, end).0) {
                        let cells = a.iter().zip(&b).enumerate();
                        out.extend(
                            cells
                                .filter(|(_, (a, b))| a != b)
                                .map(|(i, _)| (o, i, *row)),
                        );
                    }
                }
                out
            })
            .collect();
        let rows: BTreeSet<usize> = differ.iter().map(|d| d.2).collect();
        if rows.is_empty() {
            return None;
        }
        let mut names: Vec<String> = Vec::new();
        for (o, i) in differ.iter().map(|d| (d.0, d.1)).collect::<BTreeSet<_>>() {
            for c in [self, &self.others[o]] {
                for a in atoms(&c.rules.rules[i].branches) {
                    let fields: Vec<usize> = match a {
                        Atom::Answer { field, .. } => vec![*field],
                        Atom::Amount { parts, .. } => parts.iter().map(|p| p.0).collect(),
                        Atom::Age(_) => Vec::new(),
                    };
                    for f in fields.into_iter().filter(|&f| c.place[f].is_some()) {
                        let name = self.instrument.fields[f].name;
                        if !names.iter().any(|n| n == name) {
                            names.push(name.to_owned());
                        }
                    }
                }
            }
        }
        names.truncate(8);
        let versions: Vec<&str> = [self]
            .into_iter()
            .chain(&self.others)
            .map(|c| c.version)
            .collect();
        Some(Finding {
            rule: "version",
            level: Level::Ask,
            title: "The questionnaire's version matters here".into(),
            detail: format!(
                "The file could come from version {}, and it matters: the versions do not save every answer the same way. For example, one saves a length of time in days and another in months. AVA reads the file as version {}. In another version, {} would be read differently. If you know the version, choose it on the Check file page.",
                versions.join(" or "),
                self.version,
                interviews(rows.len(), "", "").trim_end(),
            ),
            examples: names,
            rows: rows.into_iter().collect(),
        })
    }
}

fn truth(atom: &Atom, cell: &impl Fn(usize) -> Cell, age: Option<Age>) -> Truth {
    match atom {
        Atom::Answer { field, codes } => match cell(*field) {
            Cell::Blank => Truth::Blank,
            Cell::Codes(m) if m & codes != 0 => Truth::Yes,
            Cell::Codes(_) => Truth::No,
            _ => Truth::Unknown,
        },
        Atom::Amount { parts, range } => amount(parts, range, cell),
        Atom::Age(band) => match age.map(|a| a.within(band)) {
            None => Truth::Blank,
            Some(None) => Truth::Unknown,
            Some(Some(true)) => Truth::Yes,
            Some(Some(false)) => Truth::No,
        },
    }
}

/// The first branch with an answer decides.
fn response(branches: &[Branch], cell: &impl Fn(usize) -> Cell, age: Option<Age>) -> Response {
    for b in branches {
        let truth = any(b
            .any
            .iter()
            .map(|all| all_of(all.iter().map(|a| truth(a, cell, age)))));
        match (truth, b.writes) {
            (Truth::Blank, _) => {}
            (Truth::Yes, Writes::YesOrNo | Writes::OnlyYes) => return Response::Yes,
            (Truth::No, Writes::YesOrNo) | (Truth::Yes, Writes::OnlyNo) => return Response::No,
            _ => return Response::Missing,
        }
    }
    Response::Missing
}

/// Adds up the parts that were given. "Don't know" in every part given is not an amount.
fn amount(
    parts: &[(usize, f64)],
    range: &crate::rules::Range,
    cell: &impl Fn(usize) -> Cell,
) -> Truth {
    let mut sum = None;
    let mut unknown = false;
    for (field, unit) in parts {
        match cell(*field) {
            Cell::Blank => {}
            Cell::Number(v) => sum = Some(sum.unwrap_or(0.0) + v * unit),
            _ => unknown = true,
        }
    }
    match sum {
        Some(sum) if range.holds(sum) => Truth::Yes,
        Some(_) => Truth::No,
        None if unknown => Truth::Unknown,
        None => Truth::Blank,
    }
}

fn all_of(truths: impl Iterator<Item = Truth>) -> Truth {
    combine(truths, Truth::No, Truth::Yes)
}

fn any(truths: impl Iterator<Item = Truth>) -> Truth {
    combine(truths, Truth::Yes, Truth::No)
}

/// `decides` settles it; `rest` needs every part to agree. It is blank where a part that could
/// still settle it was not answered, so that the next way of asking gets its turn; an answer such
/// as "don't know" leaves it unknown.
fn combine(truths: impl Iterator<Item = Truth>, decides: Truth, rest: Truth) -> Truth {
    let (mut all_rest, mut unknown) = (true, false);
    for t in truths {
        if t == decides {
            return decides;
        }
        all_rest &= t == rest;
        unknown |= t == Truth::Unknown;
    }
    match (all_rest, unknown) {
        (true, _) => rest,
        (_, true) => Truth::Unknown,
        _ => Truth::Blank,
    }
}

/// Writes the converted file as InterVA5 and InSilicoVA read it: an ID, then `y`, `n` or `-`
/// for each indicator.
pub fn write_csv(records: &RecordSet, out: impl Write) -> csv::Result<()> {
    let mut w = csv::Writer::from_writer(out);
    w.write_field("ID")?;
    w.write_record(records.indicators())?;
    for r in records.records() {
        w.write_field(r.id())?;
        w.write_record(r.responses().iter().map(|x| Coding::Who2016.encode(*x)))?;
    }
    w.flush()?;
    Ok(())
}
