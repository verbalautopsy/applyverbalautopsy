//! Report 1: what the file is, and what is right and wrong with its structure.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use rayon::prelude::*;

use crate::answers::{Answer, Said, is_blank, judge, matched, number, said};
use crate::identify::{Candidate, Sure, Verdict, close, percent, rank, verdict};
use crate::instrument::{Field, Instrument, Kind, Support};
use crate::names::{Column, Corrections, Role, field_inside, field_of};
use crate::read::Sheet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    /// AVA cannot go on until this is put right.
    Stop,
    /// The user should look at this and decide.
    Ask,
    /// Worth knowing; nothing to do.
    Note,
    Good,
}

#[derive(Clone, Debug)]
pub struct Finding {
    /// A stable name for the rule that made it.
    pub rule: &'static str,
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// Columns or values concerned, the first few.
    pub examples: Vec<String>,
    /// Every row of the file it concerns (from 0), if it is about rows.
    pub rows: Vec<usize>,
}

/// A value AVA cannot read as an answer to its question.
#[derive(Clone, Debug)]
pub struct Strange {
    pub field: usize,
    pub value: String,
    pub count: usize,
}

#[derive(Debug)]
pub struct Report {
    pub verdict: Verdict,
    /// What each column holds, as the best questionnaire reads it.
    pub columns: Vec<Column>,
    pub findings: Vec<Finding>,
    pub deaths: usize,
    /// Interviews whose consent answer is there and is not "yes". They are never used.
    pub no_consent: usize,
    pub id_column: Option<usize>,
    /// Values to match, most frequent first.
    pub strange: Vec<Strange>,
    /// Questions AVA uses that no column holds.
    pub missing: Vec<usize>,
    /// Columns with a name AVA does not know, and the missing question each may be.
    pub suggestions: Vec<(usize, Option<usize>)>,
}

impl Report {
    pub fn instrument(&self) -> Option<&'static Instrument> {
        self.verdict.candidates.first().map(|c| c.instrument)
    }

    pub fn can_go_on(&self) -> bool {
        self.findings.iter().all(|f| f.level != Level::Stop)
    }

    /// Something needs the user's decision before AVA goes on.
    pub fn asks(&self) -> bool {
        self.findings.iter().any(|f| f.level <= Level::Ask)
    }
}

/// What one column's cells are.
#[derive(Default)]
struct Cells {
    blank: usize,
    code: usize,
    meant: usize,
    unknown: HashMap<String, usize>,
    unknown_total: usize,
    other_spelling: BTreeMap<String, &'static str>,
    first: Option<String>,
    varies: bool,
    /// Rows with a value the question does not allow.
    bad_rows: Vec<u32>,
    /// Rows with a "yes" or "no".
    yes_no_rows: Vec<u32>,
    /// The column may use M for a woman: what it has for a man, or nothing.
    beside_m: Option<String>,
}

/// Where "M" may stand for a woman, what else the column has: in Spanish and Portuguese H (hombre,
/// homem) or V (varón) is a man, and M (mujer, mulher) a woman. Nothing but M, in ten interviews or
/// more, may be a file of women.
fn letter_beside_m(sheet: &Sheet, column: usize, field: &Field) -> Option<String> {
    if !field.codes.contains(&"male") {
        return None;
    }
    let all: HashSet<&str> = (0..sheet.rows.len())
        .map(|r| sheet.cell(r, column).trim())
        .collect();
    let man = |v: &&&str| v.starts_with(['h', 'H', 'v', 'V']);
    let m = all.iter().any(|v| v.eq_ignore_ascii_case("m"));
    if !m {
        return None;
    }
    let only = sheet.rows.len() >= 10
        && all
            .iter()
            .all(|v| is_blank(v) || v.eq_ignore_ascii_case("m"));
    let other = all.iter().filter(man).min().copied();
    other.or(only.then_some("")).map(str::to_owned)
}

fn cells(sheet: &Sheet, column: usize, field: &Field, user: &Corrections) -> Cells {
    let mut out = Cells {
        beside_m: letter_beside_m(sheet, column, field),
        ..Cells::default()
    };
    let yes_no = field.is_yes_no() || field.codes.contains(&"y");
    let mut seen: HashMap<&str, (Answer, &str)> = HashMap::new();
    for row in 0..sheet.rows.len() {
        let value = sheet.cell(row, column);
        // The answer, and the code it stands for.
        let (answer, code) = *seen.entry(value).or_insert_with(|| {
            let answer = judge(value, field);
            match (answer, matched(user, value, field)) {
                (Answer::Meant(_) | Answer::Unknown, Some(code)) => (Answer::Code, code),
                (Answer::Meant("male"), _)
                    if out.beside_m.is_some() && value.trim().eq_ignore_ascii_case("m") =>
                {
                    (Answer::Unknown, value.trim())
                }
                (Answer::Meant(code), _) => (answer, code),
                _ => (answer, value.trim()),
            }
        });
        match answer {
            Answer::Blank => out.blank += 1,
            Answer::Code => out.code += 1,
            Answer::Meant(code) => {
                out.meant += 1;
                if out.other_spelling.len() < 4 && !out.other_spelling.contains_key(value) {
                    out.other_spelling.insert(value.to_owned(), code);
                }
            }
            Answer::Unknown => {
                out.unknown_total += 1;
                out.bad_rows.push(row as u32);
                if let Some(n) = out.unknown.get_mut(value) {
                    *n += 1;
                } else if out.unknown.len() < 200 {
                    out.unknown.insert(value.to_owned(), 1);
                }
            }
        }
        if answer != Answer::Blank {
            match &out.first {
                None => out.first = Some(value.to_owned()),
                Some(f) => out.varies |= f != value,
            }
            if yes_no && ["yes", "no", "y", "n"].contains(&code) {
                out.yes_no_rows.push(row as u32);
            }
        }
    }
    out
}

/// Whether the file is one that AVA saves its results in.
fn is_ours(headers: &[String]) -> bool {
    // Two columns of each kind.
    const OURS: [[&str; 2]; 4] = [
        ["cause_code", "unit"],
        ["cause1", "why_none"],
        ["answer removed", "why"],
        ["Diarrhoeal diseases", "Acute cardiac disease"],
    ];
    OURS.iter().any(|pair| {
        let has = |name: &&str| headers.iter().any(|h| h == name);
        pair.iter().all(has)
    })
}

/// What to say of a file that holds no questionnaire's questions, or next to none.
fn not_known(headers: &[String]) -> Finding {
    let (title, detail) = if is_ours(headers) {
        (
            "This file holds results that AVA made, not interviews",
            "Open the file with the interviews themselves.",
        )
    } else {
        (
            "AVA does not know this file",
            "Check that this is the file you meant, and that the column names are the questionnaire's own, such as Id10019. If the columns carry the full text of the questions, export the data again with the short names (in KoboToolbox: “XML values and headers”). If you know which questionnaire it is, choose it above and match its columns.",
        )
    };
    Finding {
        rule: "unknown",
        level: Level::Stop,
        title: title.into(),
        detail: detail.into(),
        examples: headers.iter().take(5).cloned().collect(),
        rows: Vec::new(),
    }
}

/// Reads the whole file and reports on it.
pub fn examine(sheet: &Sheet, user: &Corrections) -> Report {
    let ranked = rank(&sheet.headers, user);
    if ranked.is_empty() {
        let v = verdict(Vec::new(), None, false);
        let findings = vec![not_known(&sheet.headers)];
        return Report {
            verdict: v,
            columns: vec![
                Column {
                    role: Role::Unknown,
                    chosen: false
                };
                sheet.headers.len()
            ],
            findings,
            deaths: sheet.rows.len(),
            no_consent: 0,
            id_column: None,
            strange: Vec::new(),
            missing: Vec::new(),
            suggestions: Vec::new(),
        };
    }
    let (mut candidates, mut readings): (Vec<Candidate>, Vec<Vec<Column>>) =
        ranked.into_iter().unzip();
    let columns = readings.remove(0);
    let version = lengths(sheet, &columns, &mut candidates[0], user);
    let look = Look {
        sheet,
        user,
        version,
        best: candidates[0].clone(),
        stats: columns
            .par_iter()
            .enumerate()
            .map(|(c, col)| {
                col.question()
                    .map(|f| cells(sheet, c, &candidates[0].instrument.fields[f], user))
            })
            .collect(),
        columns,
    };
    look.report(candidates, &readings)
}

/// Five lengths of time that versions 1.5 and 1.5.1 of WHO 2016 save in months, and the others in
/// days. The first two save 20 days as 0.67, and the later two 2 months as 60.
const IN_MONTHS: [&str; 5] = ["id10232", "id10248", "id10250", "id10262", "id10266"];

/// Leaves out the versions that would not have saved the lengths of time in the file. Returns the
/// value that shows it, and its question.
fn lengths(
    sheet: &Sheet,
    columns: &[Column],
    best: &mut Candidate,
    user: &Corrections,
) -> Option<(String, &'static str)> {
    let i = best.instrument;
    let told = user.instrument.as_ref().is_some_and(|t| !t.1.is_empty());
    if i.id != "who2016" || told {
        return None;
    }
    let in_months = |v: &usize| ["1.5", "1.5.1"].contains(&i.versions[*v]);
    let old = best.versions.iter().any(|&v| i.versions[v] == "1.4.1");
    let at = |name: &str| {
        let f = i.field(name)?;
        columns.iter().position(|c| c.question() == Some(f))
    };
    // A value that only months, or only days, can have.
    let mut seen: [Option<(String, &'static str)>; 2] = [None, None];
    for name in IN_MONTHS {
        let Some(total) = at(name) else { continue };
        let parts = [at(&format!("{name}_a")), at(&format!("{name}_b"))];
        let title = i.fields[i.field(name).expect("a question of WHO 2016")].name;
        let read = |r: usize, c: usize| number(sheet.cell(r, c).trim());
        for r in 0..sheet.rows.len() {
            // 88 and 99 may stand for "refused" and "don't know".
            let Some(t) = read(r, total).filter(|t| *t > 0.0 && ![88.0, 99.0].contains(t)) else {
                continue;
            };
            let [days, months] = parts.map(|c| c.and_then(|c| read(r, c)).filter(|v| *v > 0.0));
            let is_months = t.fract() != 0.0
                || !old && t > 30.0 && t < 60.0
                || months == Some(t)
                || days.is_some_and(|d| (t - d / 30.0).abs() < 0.01);
            let is_days = t > 60.0 || days == Some(t) || months.is_some_and(|m| t == 30.0 * m);
            if is_months != is_days {
                let which = &mut seen[usize::from(is_days)];
                which.get_or_insert_with(|| (sheet.cell(r, total).trim().to_owned(), title));
            }
        }
    }
    let [months, days] = seen;
    let (kept, said) = match (months, days) {
        (Some(m), None) => (true, m),
        (None, Some(d)) => (false, d),
        _ => return None,
    };
    let fits = |v: &usize| in_months(v) == kept;
    if best.versions.iter().all(fits) {
        return None;
    }
    if best.versions.iter().any(fits) {
        best.versions.retain(fits);
    } else if best.possible.iter().any(fits) {
        // The columns alone pointed to the wrong versions.
        best.versions = best.possible.iter().copied().filter(fits).collect();
    } else {
        // The columns say one thing and the values another.
        best.versions.extend((0..i.versions.len()).filter(fits));
        return None;
    }
    Some(said)
}

struct Look<'a> {
    sheet: &'a Sheet,
    user: &'a Corrections,
    /// The value that showed the version, and its question.
    version: Option<(String, &'static str)>,
    best: Candidate,
    columns: Vec<Column>,
    stats: Vec<Option<Cells>>,
}

impl Look<'_> {
    fn field(&self, f: usize) -> &'static Field {
        &self.best.instrument.fields[f]
    }

    fn yes_no(&self, f: usize) -> bool {
        self.field(f).is_yes_no() || self.field(f).codes.contains(&"y")
    }

    /// The columns that hold a question, with what is in them.
    fn held(&self) -> impl Iterator<Item = (usize, usize, &Cells)> {
        self.columns
            .iter()
            .zip(&self.stats)
            .enumerate()
            .filter_map(|(c, (col, s))| Some((c, col.question()?, s.as_ref()?)))
    }

    fn report(&self, candidates: Vec<Candidate>, others: &[Vec<Column>]) -> Report {
        let checked =
            |f: usize| !self.field(f).codes.is_empty() || self.field(f).kind == Kind::Number;
        let (good, bad) = self
            .held()
            .filter(|(_, f, _)| checked(*f))
            .fold((0, 0), |(g, b), (_, _, s)| {
                (g + s.code + s.meant, b + s.unknown_total)
            });
        let valid = (good + bad > 0).then(|| good as f64 / (good + bad) as f64);
        let told = self.user.instrument.is_some();
        let mut verdict = verdict(candidates, valid, told);
        if let Some((value, title)) = &self.version {
            verdict.reasons.push(format!(
                "The value {value} in {title} shows the version: the versions save this length of time differently."
            ));
        }

        let mut out = Vec::new();
        let only = self.support(&verdict, &mut out);
        self.reading(&mut out);
        if only {
            return Report {
                verdict,
                columns: self.columns.clone(),
                findings: out,
                deaths: self.sheet.rows.len(),
                no_consent: 0,
                id_column: None,
                strange: Vec::new(),
                missing: Vec::new(),
                suggestions: Vec::new(),
            };
        }
        self.unsure(&verdict, &mut out);
        self.inside(&mut out);
        self.cut(&mut out);
        let missing = self.missing(&mut out);
        self.sex_and_age(&mut out);
        self.ages_agree(&mut out);
        let no_consent = self.consent(&mut out);
        let id_column = self.ids(&mut out);
        self.repeated(&mut out);
        self.sent_twice(&mut out);
        self.unanswered(&mut out);
        self.sameness(&mut out);
        self.spelling(&mut out);
        let strange = self.strange(&mut out, valid);
        self.shifted(&mut out, valid);
        self.clash(&mut out);
        self.mixed(&mut out, others);
        self.order(&mut out);
        let suggestions = self.unknown(&mut out, &missing);
        // Where nothing can be done with a file AVA does not know, that comes first.
        if out.iter().any(|f| f.level == Level::Stop)
            && let Some(f) = out.iter_mut().find(|f| f.rule == "unknown")
        {
            f.level = Level::Stop;
        }
        out.sort_by_key(|f| f.level);
        Report {
            verdict,
            columns: self.columns.clone(),
            findings: out,
            deaths: self.sheet.rows.len(),
            no_consent,
            id_column,
            strange,
            missing,
            suggestions,
        }
    }

    /// Whether there is nothing more to say of the file, because AVA does not know it or never
    /// analyses its kind.
    fn support(&self, verdict: &Verdict, out: &mut Vec<Finding>) -> bool {
        let title = self.best.instrument.title;
        let support = self.best.instrument.support;
        if verdict.sure == Sure::Unknown {
            let mut finding = not_known(&self.sheet.headers);
            // Too few questions, but perhaps enough: the user decides.
            let may_be = support == Support::Now && !is_ours(&self.sheet.headers);
            if may_be {
                finding.level = Level::Ask;
            }
            out.push(finding);
            return !may_be;
        }
        let detail = match support {
            Support::Now => return false,
            Support::Later => {
                "AVA recognises this questionnaire. It will be able to analyse it in a later version."
            }
            Support::Never => {
                "AVA recognises this file, but cannot convert it to what the methods need."
            }
        };
        out.push(Finding {
            rule: "support",
            level: Level::Stop,
            title: format!("AVA cannot analyse {title} data"),
            detail: detail.into(),
            examples: Vec::new(),
            rows: Vec::new(),
        });
        support == Support::Never
    }

    /// Another questionnaire fits as well.
    fn unsure(&self, verdict: &Verdict, out: &mut Vec<Finding>) {
        let i = self.best.instrument;
        if verdict.sure == Sure::Unsure
            && let Some(next) = verdict.candidates.get(1)
            && close(&self.best, next)
        {
            out.push(Finding {
                rule: "unsure",
                level: Level::Ask,
                title: format!("The file could also come from {}", next.instrument.title),
                detail: format!(
                    "Too few of its columns belong to one questionnaire only. AVA reads it as {}. If that is not right, choose the questionnaire above.",
                    i.title
                ),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        }
    }

    /// Columns recognised by a question's number inside a longer name.
    fn inside(&self, out: &mut Vec<Finding>) {
        let i = self.best.instrument;
        let list: Vec<String> = (0..self.columns.len())
            .filter_map(|c| {
                let header = &self.sheet.headers[c];
                let f = self.columns[c]
                    .question()
                    .filter(|_| !self.columns[c].chosen)?;
                (field_of(header, i).is_none() && field_inside(header, i) == Some(f))
                    .then(|| format!("“{}” as {}", short(header), i.fields[f].name))
            })
            .collect();
        if !list.is_empty() {
            out.push(Finding {
                rule: "inside",
                level: Level::Note,
                title: format!(
                    "{} by the question's name inside a longer text",
                    plural(list.len(), "column is known", "columns are known")
                ),
                detail: "Please check that this is right.".into(),
                examples: list.into_iter().take(8).collect(),
                rows: Vec::new(),
            });
        }
    }

    /// Some programs cut long column names, and the question's name stands at the end.
    fn cut(&self, out: &mut Vec<Finding>) {
        let long = |h: &String| h.chars().count();
        let most = self.sheet.headers.iter().map(long).max().unwrap_or(0);
        let full: Vec<&String> = (0..self.columns.len())
            .filter(|&c| self.columns[c].role == Role::Unknown)
            .map(|c| &self.sheet.headers[c])
            .filter(|h| long(h) == most)
            .collect();
        if most >= 8 && full.len() >= 20 {
            out.push(Finding {
                rule: "cut",
                level: Level::Ask,
                title: format!(
                    "{} seem to have been cut off after {most} letters",
                    plural(full.len(), "column name", "column names")
                ),
                detail: "AVA cannot tell which questions they were. Some programs, such as Stata and older versions of SPSS, shorten long names. Export the data again without the groups in front of the names, or shorten the names yourself before you use such a program.".into(),
                examples: full.into_iter().take(4).cloned().collect(),
                rows: Vec::new(),
            });
        }
    }

    fn reading(&self, out: &mut Vec<Finding>) {
        let s = self.sheet;
        if !s.notes.is_empty() {
            out.push(Finding {
                rule: "reading",
                level: Level::Note,
                title: "How the file was read".into(),
                detail: s.notes.join(" "),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        }
        if !s.uneven.is_empty() {
            out.push(Finding {
                rule: "uneven",
                level: Level::Ask,
                title: format!(
                    "{} more or fewer cells than there are columns", interviews(s.uneven.len(), "has", "have")
                ),
                detail: "Their answers may sit under the wrong questions. This often comes from a comma or a line break inside an answer.".into(),
                examples: self.sheet.rows_named(&s.uneven), rows: s.uneven.to_vec(),
            });
        }
        self.sheets(out);
        if s.hidden_rows {
            out.push(Finding {
                rule: "hidden-rows",
                level: Level::Ask,
                title: "This workbook has hidden rows".into(),
                detail: "A filter hides rows, and so does the menu of the spreadsheet program. AVA reads them like all others. If they should not be analysed, delete them in a copy of the file and open that.".into(),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        }
        self.swallowed(out);
        if !s.unworked.is_empty() {
            let rows: Vec<usize> = (0..s.rows.len())
                .filter(|&r| s.unworked.binary_search(&s.number(r)).is_ok())
                .collect();
            if !rows.is_empty() {
                out.push(Finding {
                    rule: "formula",
                    level: Level::Ask,
                    title: format!("{} a formula without its result", interviews(rows.len(), "has", "have")),
                    detail: "AVA reads such a cell as empty. Open the workbook in Excel, save it, and open it here again.".into(),
                    examples: s.rows_named(&rows),
                    rows,
                });
            }
        }
        if s.rows.is_empty() {
            out.push(Finding {
                rule: "no-rows",
                level: Level::Stop,
                title: "The file has column names but no interviews".into(),
                detail: String::new(),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        }
    }

    fn missing(&self, out: &mut Vec<Finding>) -> Vec<usize> {
        let mut present = HashSet::new();
        for c in &self.columns {
            if let Role::Question(f) | Role::Choice(f, _) = c.role {
                present.insert(f);
            }
        }
        let missing = self
            .best
            .instrument
            .lacking(self.best.versions[0], |f| present.contains(&f));
        let here = present
            .iter()
            .filter(|&&f| self.field(f).used && self.best.has(f));
        let used = here.count() + missing.len();
        if missing.is_empty() {
            out.push(good(
                "missing",
                format!("All {} questions AVA uses are in the file", used),
            ));
        } else {
            let share = missing.len() as f64 / used.max(1) as f64;
            out.push(Finding {
                rule: "missing",
                level: if share > 0.05 { Level::Ask } else { Level::Note },
                title: format!(
                    "{} of the {} questions AVA uses {} not in the file",
                    missing.len(),
                    used,
                    if missing.len() == 1 { "is" } else { "are" }
                ),
                detail: "AVA treats what is not in the file as not asked, so the causes it points to will be harder to find. If a column holds such a question under another name, match it under “Match columns to questions”.".into(),
                examples: self.names(&missing), rows: Vec::new(),
            });
        }
        missing
    }

    fn names(&self, fields: &[usize]) -> Vec<String> {
        fields
            .iter()
            .take(8)
            .map(|&f| self.field(f).name.to_owned())
            .collect()
    }

    /// Whether a cell says something about the death's sex or age.
    fn says(&self, row: usize, column: usize, f: usize) -> bool {
        let field = self.field(f);
        let value = self.sheet.cell(row, column).trim();
        let code = match (judge(value, field), matched(self.user, value, field)) {
            (Answer::Blank, _) | (Answer::Unknown, None) => return false,
            (Answer::Meant(_) | Answer::Unknown, Some(code)) => code,
            (Answer::Meant(_), None)
                if value.eq_ignore_ascii_case("m") && self.beside_m(column).is_some() =>
            {
                return false;
            }
            (Answer::Meant(code), None) => code,
            (Answer::Code, _) => value,
        };
        if field.is_yes_no() || field.codes.contains(&"y") {
            code == "yes" || code == "y"
        } else if field.kind == Kind::One {
            !["dk", "ref", "undetermined"].contains(&code)
        } else if field.name.starts_with("is") {
            number(code) == Some(1.0)
        } else {
            number(code).is_some()
        }
    }

    fn beside_m(&self, column: usize) -> Option<&str> {
        self.stats[column].as_ref()?.beside_m.as_deref()
    }

    /// A value AVA cannot read in the columns that hold one of these questions.
    fn unread(&self, fields: &[usize]) -> Option<String> {
        self.held()
            .filter(|(_, f, _)| fields.contains(f))
            .filter_map(|(_, _, s)| s.unknown.iter().max_by_key(|(v, n)| (**n, *v)))
            .max_by_key(|(v, n)| (**n, *v))
            .map(|(v, _)| short(v))
    }

    /// Why there is no sex, or no age, and what to do.
    fn why_none(&self, what: &str, fields: &[usize]) -> String {
        if let Some(value) = self.unread(fields) {
            if fields.iter().any(|&f| self.field(f).kind == Kind::One) {
                format!(
                    "AVA does not know the answer “{value}” to the question of the {what}. Under “Say what unknown answers mean”, say what each such answer stands for."
                )
            } else {
                format!(
                    "AVA cannot read “{value}” as an {what}. It needs plain numbers, such as 65. Please correct the file and open it again."
                )
            }
        } else if self.held().any(|(_, f, _)| fields.contains(&f)) {
            format!("The columns for the {what} are empty.")
        } else {
            format!(
                "AVA found no column for the {what}. If the file has it under another name, match that column under “Match columns to questions”."
            )
        }
    }

    /// In Spanish and Portuguese M is a woman. Nothing goes on until the user has said it.
    fn letters(&self, out: &mut Vec<Finding>) {
        for (c, f, s) in self.held() {
            let Some(other) = &s.beside_m else { continue };
            let said = matched(self.user, "m", self.field(f)).is_some();
            if !said {
                out.push(Finding {
                    rule: "sex-letters",
                    level: Level::Stop,
                    title: "“M” can mean a man or a woman".into(),
                    detail: format!(
                        "The column “{}” has {}. In English M is male. In Spanish and Portuguese M is a woman (mujer, mulher). Under “Say what unknown answers mean”, say what each stands for.",
                        self.sheet.headers[c],
                        match other.as_str() {
                            "" => "“M” in every interview".to_owned(),
                            other => format!("both “M” and “{}”", short(other)),
                        },
                    ),
                    examples: Vec::new(),
                    rows: Vec::new(),
                });
                return;
            }
        }
    }

    /// The age in days and the age in years, both worked out by the form from the same dates.
    fn ages_agree(&self, out: &mut Vec<Finding>) {
        let i = self.best.instrument;
        let column = |name: &str| {
            let f = i.field(name)?;
            Some(self.held().find(|(_, g, _)| *g == f)?.0)
        };
        let (Some(days), Some(years)) = (column("ageindays"), column("ageinyears")) else {
            return;
        };
        let at = |r: usize, c: usize| number(self.sheet.cell(r, c).trim()).filter(|v| *v >= 0.0);
        let apart: Vec<usize> = (0..self.sheet.rows.len())
            .filter(|&r| {
                let (Some(d), Some(y)) = (at(r, days), at(r, years)) else {
                    return false;
                };
                // As the conversion compares them: a birthday can fall some days to the side.
                d < y.floor() * 365.25 - 40.0 || d >= (y.floor() + 1.0) * 365.25 + 40.0
            })
            .collect();
        if !apart.is_empty() {
            let first = apart[0];
            out.push(Finding {
                rule: "ages",
                level: Level::Ask,
                title: format!(
                    "{} an age in days and an age in years that do not agree",
                    interviews(apart.len(), "has", "have")
                ),
                detail: format!(
                    "In row {} the age is {} days and {} years. AVA uses the days. Compare a few with the original interviews: a point or comma between the thousands, or a date that was changed, may be the reason.",
                    self.sheet.number(first),
                    self.sheet.cell(first, days).trim(),
                    self.sheet.cell(first, years).trim(),
                ),
                examples: self.sheet.rows_named(&apart),
                rows: apart,
            });
        }
    }

    fn sex_and_age(&self, out: &mut Vec<Finding>) {
        let i = self.best.instrument;
        if self.sheet.rows.is_empty() {
            return;
        }
        let columns = |fields: &[usize]| -> Vec<(usize, usize)> {
            self.held()
                .filter(|(_, f, _)| fields.contains(f))
                .map(|(c, f, _)| (c, f))
                .collect()
        };
        self.letters(out);
        let (sex, age) = (columns(&i.sex), columns(&i.ages));
        let n = self.sheet.rows.len();
        let mut without = [Vec::new(), Vec::new()];
        let mut both = 0;
        for r in 0..n {
            let has = [&sex, &age].map(|cs| cs.iter().any(|&(c, f)| self.says(r, c, f)));
            both += usize::from(has == [true, true]);
            for (list, has) in without.iter_mut().zip(has) {
                if !has {
                    list.push(r);
                }
            }
        }
        if both == 0 {
            let first = |fields: &[usize]| self.names(&fields[..1.min(fields.len())]);
            let (title, examples) = match without.each_ref().map(|list| list.len() == n) {
                [true, false] => ("No interview has a sex that AVA can read", first(&i.sex)),
                [false, true] => ("No interview has an age that AVA can read", first(&i.ages)),
                _ => (
                    "No interview has both a sex and an age",
                    [first(&i.sex), first(&i.ages)].concat(),
                ),
            };
            out.push(Finding {
                rule: "sex-age",
                level: Level::Stop,
                title: title.into(),
                detail: [("sex", &i.sex, 0), ("age", &i.ages, 1)]
                    .iter()
                    .filter(|(_, _, k)| without[*k].len() == n)
                    .fold(
                        "The methods need both.".to_owned(),
                        |all, (what, fields, _)| all + " " + &self.why_none(what, fields),
                    ),
                examples,
                rows: Vec::new(),
            });
            return;
        }
        for (list, what) in without.iter().zip(["sex", "age"]) {
            if list.is_empty() {
                out.push(good(
                    "sex-age",
                    format!("Every interview has the {what} of the person who died"),
                ));
            } else {
                out.push(Finding {
                    rule: "sex-age",
                    level: if list.len() * 20 > n {
                        Level::Ask
                    } else {
                        Level::Note
                    },
                    title: format!(
                        "{} no {what} that AVA can read",
                        interviews(list.len(), "has", "have")
                    ),
                    detail: "They cannot be given a cause of death, and will be left out.".into(),
                    examples: self.sheet.rows_named(list),
                    rows: list.to_vec(),
                });
            }
        }
    }

    fn consent(&self, out: &mut Vec<Finding>) -> usize {
        let Some(asked) = self.best.instrument.consent else {
            out.push(Finding {
                rule: "consent",
                level: Level::Note,
                title: "This kind of file does not record consent".into(),
                detail: "Please be sure that consent was given for every interview in it.".into(),
                examples: Vec::new(),
                rows: Vec::new(),
            });
            return 0;
        };
        let columns: Vec<usize> = self
            .held()
            .filter(|(_, f, _)| *f == asked)
            .map(|h| h.0)
            .collect();
        if columns.is_empty() {
            out.push(Finding {
                rule: "consent",
                level: Level::Ask,
                title: "The consent question is not in the file".into(),
                detail: "AVA uses only interviews with consent, and cannot check it here. Go on only if you know that consent was given for every interview.".into(),
                examples: self.names(&[asked]), rows: Vec::new(),
            });
            return 0;
        }
        if self.sheet.rows.is_empty() {
            return 0;
        }
        let given = consents(self.sheet, &columns, self.field(asked), self.user);
        let none: Vec<usize> = (0..given.len()).filter(|&r| !given[r]).collect();
        let unread = self.unread(&[asked]);
        if none.is_empty() {
            out.push(good("consent", "Every interview has consent".into()));
        } else {
            out.push(Finding {
                rule: "consent",
                level: if none.len() == self.sheet.rows.len() {
                    Level::Stop
                } else if unread.is_some() {
                    Level::Ask
                } else {
                    Level::Note
                },
                title: format!(
                    "{} no consent recorded",
                    interviews(none.len(), "has", "have")
                ),
                detail: "AVA never uses an interview without consent.".to_owned()
                    + &unread.map_or(String::new(), |value| {
                        format!(" It does not know the answer “{value}”. If that means yes, say so under “Say what unknown answers mean”.")
                    }),
                examples: self.sheet.rows_named(&none),
                rows: none.to_vec(),
            });
        }
        none.len()
    }

    fn ids(&self, out: &mut Vec<Finding>) -> Option<usize> {
        let s = self.sheet;
        if s.rows.is_empty() {
            return None;
        }
        let filled = |c: usize| (0..s.rows.len()).any(|r| !is_blank(s.cell(r, c)));
        // "interviewer id" is no interview's ID: most of an interview's own are different.
        let differ = |c: usize| {
            let all: Vec<&str> = (0..s.rows.len())
                .map(|r| s.cell(r, c).trim())
                .filter(|v| !is_blank(v))
                .collect();
            all.iter().collect::<HashSet<_>>().len() * 2 >= all.len()
        };
        let named = |name: &str| {
            (0..s.headers.len()).find(|&c| {
                let h = s.headers[c].to_lowercase();
                let last = h.rsplit(['-', ':', '/', '.', ' ']).next() == Some(name);
                filled(c) && (h == name || last && (name != "id" || differ(c)))
            })
        };
        let known = self.best.instrument.ids.iter().map(|n| n.to_lowercase());
        if self.user.id_column == Some(None) {
            out.push(good(
                "id",
                "Every interview goes by its row number, as you chose".into(),
            ));
            return None;
        }
        let sure = self.user.id_column.flatten().or_else(|| {
            known
                .chain(
                    [
                        "instanceid",
                        "key",
                        "id",
                        "newid",
                        "caseid",
                        "death_id",
                        "_uuid",
                        "_id",
                    ]
                    .map(String::from),
                )
                .find_map(|n| named(&n))
        });
        let Some(c) = sure.or_else(|| self.distinct()) else {
            out.push(Finding {
                rule: "id",
                level: Level::Note,
                title: "AVA found no column of interview IDs".into(),
                detail: "It will use the row numbers. If a column holds the IDs, choose it beside “Interview IDs”."
                    .into(),
                examples: Vec::new(),
                rows: Vec::new(),
            });
            return None;
        };
        let mut seen: HashMap<&str, usize> = HashMap::new();
        let (mut twice, mut blank) = (Vec::new(), Vec::new());
        for r in 0..s.rows.len() {
            let id = s.cell(r, c).trim();
            if id.is_empty() {
                blank.push(r);
            } else if seen.insert(id, r).is_some() {
                twice.push(r);
            }
        }
        if sure.is_none() {
            out.push(Finding {
                rule: "id",
                level: Level::Ask,
                title: format!("AVA takes the interview IDs from “{}”", s.headers[c]),
                detail: "This is a guess: every value in it is different. The IDs appear in every file AVA saves. If they are not IDs, or could tell who somebody is, choose another column or “Row numbers” above.".into(),
                examples: Vec::new(),
                rows: Vec::new(),
            });
        } else if twice.is_empty() && blank.is_empty() {
            out.push(good(
                "id",
                format!("Every interview has its own ID, in “{}”", s.headers[c]),
            ));
        }
        if !twice.is_empty() {
            out.push(Finding {
                rule: "id",
                level: Level::Ask,
                title: format!("{} an ID that another interview has", interviews(twice.len(), "repeats", "repeat")),
                detail: format!("The IDs are in “{}”. The same death may be in the file twice, and would be counted twice. If these are not the interviews' own IDs, choose another column above.", s.headers[c]),
                examples: self.sheet.rows_named(&twice), rows: twice.to_vec(),
            });
        }
        if !blank.is_empty() {
            out.push(Finding {
                rule: "id",
                level: Level::Note,
                title: format!("{} no ID", interviews(blank.len(), "has", "have")),
                detail: "AVA will use their row numbers.".into(),
                examples: self.sheet.rows_named(&blank),
                rows: blank.to_vec(),
            });
        }
        Some(c)
    }

    /// The other sheets of a workbook.
    fn sheets(&self, out: &mut Vec<Finding>) {
        let s = self.sheet;
        let Some(part) = &s.part else { return };
        let alike = s.others.iter().any(|o| o.interviews);
        let named = |o: &crate::OtherSheet| {
            let hidden = if o.hidden { ", hidden" } else { "" };
            format!("“{}” ({}{hidden})", o.name, plural(o.rows, "row", "rows"))
        };
        out.push(Finding {
            rule: "sheets",
            level: if alike { Level::Ask } else { Level::Note },
            title: format!("AVA reads only the sheet “{part}” of this workbook"),
            detail: if alike {
                "Another sheet holds interviews too. They are not in the results. To analyse them together, copy them into one sheet, below one row of column names. To read another sheet, choose it beside “Sheet”."
            } else {
                "The others do not look like interviews."
            }
            .into(),
            examples: s.others.iter().take(8).map(named).collect(),
            rows: Vec::new(),
        });
    }

    /// A quotation mark that is never closed makes the interviews after it part of one answer.
    fn swallowed(&self, out: &mut Vec<Finding>) {
        let s = self.sheet;
        let least = s.headers.len() / 2;
        if least < 2 {
            return;
        }
        let mut lost = 0;
        let whole = |cell: &str| -> usize {
            let marks = |l: &str| {
                [',', ';', '\t', '|']
                    .iter()
                    .map(|m| l.matches(*m).count())
                    .max()
            };
            cell.lines()
                .skip(1)
                .filter(|l| marks(l) >= Some(least))
                .count()
        };
        let rows: Vec<usize> = (0..s.rows.len())
            .filter(|&r| {
                if !s.rows[r].as_slice().contains('\n') {
                    return false;
                }
                let n: usize = s.rows[r].iter().map(whole).sum();
                lost += n;
                n > 0
            })
            .collect();
        if !rows.is_empty() {
            out.push(Finding {
                rule: "swallowed",
                level: Level::Ask,
                title: format!("About {} lost inside other answers", interviews(lost, "is", "are")),
                detail: "One answer holds whole rows of the file. This comes from a quotation mark that is opened and never closed. Correct the file at the rows named here, and open it again.".into(),
                examples: s.rows_named(&rows),
                rows,
            });
        }
    }

    /// The first column AVA does not know whose every value is there and different.
    fn distinct(&self) -> Option<usize> {
        let s = self.sheet;
        (0..s.headers.len()).find(|&c| {
            let mut seen = HashSet::new();
            let head = s.headers[c].to_lowercase();
            // Never people's names, nor what else could tell who they are.
            let private = [
                "name", "nom", "phone", "tel", "gps", "address", "narrat", "comment",
            ];
            self.columns[c].role == Role::Unknown
                && !private.iter().any(|p| head.contains(p))
                && s.rows.len() > 1
                && (0..s.rows.len()).all(|r| {
                    let v = s.cell(r, c).trim();
                    !is_blank(v) && seen.insert(v)
                })
        })
    }

    /// Two columns for one question, and rows that are the same throughout.
    fn repeated(&self, out: &mut Vec<Finding>) {
        let mut by_field: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (c, f, s) in self.held() {
            if s.first.is_some() {
                by_field.entry(f).or_default().push(c);
            }
        }
        let twice: Vec<String> = by_field
            .iter()
            .filter(|(_, cs)| cs.len() > 1)
            .map(|(&f, cs)| {
                let names: Vec<&str> = cs.iter().map(|&c| self.sheet.headers[c].as_str()).collect();
                format!("{}: {}", self.field(f).name, names.join(", "))
            })
            .collect();
        if !twice.is_empty() {
            out.push(Finding {
                rule: "repeated-question",
                level: Level::Ask,
                title: format!(
                    "{} {} in more than one column",
                    twice.len(),
                    if twice.len() == 1 { "question is" } else { "questions are" }
                ),
                detail: "AVA will use the first column with an answer. If only one of them is right, click “Not a question” beside the others, under “Columns that hold the same question”.".into(),
                examples: twice.into_iter().take(8).collect(), rows: Vec::new(),
            });
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        let same: Vec<usize> = (0..self.sheet.rows.len())
            .filter(|&r| {
                let row = &self.sheet.rows[r];
                let first = *seen.entry(row.as_slice()).or_insert(r);
                first != r && self.sheet.rows[first] == *row
            })
            .collect();
        if !same.is_empty() && self.sheet.headers.len() > 1 {
            out.push(Finding {
                rule: "repeated-row",
                level: Level::Ask,
                title: format!(
                    "{} of another",
                    interviews(same.len(), "is an exact copy", "are exact copies")
                ),
                detail: "Each copy would be counted as another death.".into(),
                examples: self.sheet.rows_named(&same),
                rows: same.to_vec(),
            });
        }
    }

    /// The same interview sent twice gets two IDs, and is no exact copy.
    fn sent_twice(&self, out: &mut Vec<Finding>) {
        let i = self.best.instrument;
        let dates: Vec<usize> = ["id10021", "id10023", "1a210", "1a230"]
            .iter()
            .filter_map(|n| i.field(n))
            .collect();
        let columns = |which: &dyn Fn(usize) -> bool| -> Vec<usize> {
            let held = self.held().filter(|(_, f, _)| which(*f));
            held.map(|h| h.0).collect()
        };
        let dated = columns(&|f| dates.contains(&f));
        let all = columns(&|f| self.field(f).used || dates.contains(&f));
        let s = self.sheet;
        let answers = |r: usize| all.iter().map(move |&c| s.cell(r, c));
        // Few answers, or no date, can be the same for two deaths.
        let keys: Vec<Option<u64>> = (0..s.rows.len())
            .into_par_iter()
            .map(|r| {
                let enough = answers(r).filter(|v| !is_blank(v)).take(20).count() == 20;
                let day = dated.iter().any(|&c| !is_blank(s.cell(r, c)));
                (enough && day).then(|| {
                    let mut key = DefaultHasher::new();
                    answers(r).for_each(|v| v.hash(&mut key));
                    key.finish()
                })
            })
            .collect();
        let mut seen: HashMap<u64, usize> = HashMap::new();
        let twice: Vec<usize> = (0..keys.len())
            .filter(|&r| {
                let Some(key) = keys[r] else { return false };
                let first = *seen.entry(key).or_insert(r);
                first != r && s.rows[first] != s.rows[r] && answers(first).eq(answers(r))
            })
            .collect();
        if !twice.is_empty() {
            out.push(Finding {
                rule: "sent-twice",
                level: Level::Ask,
                title: format!(
                    "{} the same dates and the same answers as another",
                    interviews(twice.len(), "has", "have")
                ),
                detail: "The IDs or other columns differ, but the same interview may have been sent twice. Each would be counted as a death. If they are the same, delete one of them in a copy of the file and open that.".into(),
                examples: s.rows_named(&twice),
                rows: twice,
            });
        }
    }

    fn unanswered(&self, out: &mut Vec<Finding>) {
        let mut answered = vec![false; self.sheet.rows.len()];
        let mut any_question = false;
        for (_, f, s) in self.held() {
            if self.field(f).used
                && (self.field(f).is_yes_no() || self.field(f).codes.contains(&"y"))
            {
                any_question = true;
                for &r in &s.yes_no_rows {
                    answered[r as usize] = true;
                }
            }
        }
        if !any_question {
            return;
        }
        let none: Vec<usize> = (0..answered.len()).filter(|&r| !answered[r]).collect();
        if !none.is_empty() {
            out.push(Finding {
                rule: "unanswered",
                level: if none.len() * 20 > answered.len() {
                    Level::Ask
                } else {
                    Level::Note
                },
                title: format!(
                    "{} no “yes” or “no” to any question AVA uses",
                    interviews(none.len(), "has", "have")
                ),
                detail: "They cannot be given a cause of death, and will be left out and counted."
                    .into(),
                examples: self.sheet.rows_named(&none),
                rows: none.to_vec(),
            });
        }
    }

    fn sameness(&self, out: &mut Vec<Finding>) {
        let used: Vec<(usize, &Cells)> = self
            .held()
            .filter(|(_, f, _)| self.field(*f).used)
            .map(|(_, f, s)| (f, s))
            .collect();
        let empty: Vec<usize> = used
            .iter()
            .filter(|(_, s)| s.first.is_none())
            .map(|u| u.0)
            .collect();
        if !empty.is_empty() && !self.sheet.rows.is_empty() {
            out.push(Finding {
                rule: "empty",
                level: if empty.len() * 2 > used.len() { Level::Ask } else { Level::Note },
                title: format!("{} of the questions AVA uses have no answers at all", empty.len()),
                detail: "This is normal for questions about groups the file does not have, such as babies.".into(),
                examples: self.names(&empty), rows: Vec::new(),
            });
        }
        let filled: Vec<&(usize, &Cells)> = used
            .iter()
            .filter(|(f, s)| self.yes_no(*f) && s.blank * 2 < self.sheet.rows.len())
            .collect();
        let constant = filled.iter().filter(|(_, s)| !s.varies).count();
        if self.sheet.rows.len() >= 10 && filled.len() >= 10 && constant * 2 > filled.len() {
            out.push(Finding {
                rule: "constant",
                level: Level::Ask,
                title: format!(
                    "{constant} of {} questions have the same answer in every interview",
                    filled.len()
                ),
                detail: "Real interviews differ. The file may be a test file, or may have been filled in by a program.".into(),
                examples: Vec::new(), rows: Vec::new(),
            });
        }
    }

    fn spelling(&self, out: &mut Vec<Finding>) {
        let mut ways: BTreeMap<String, &str> = BTreeMap::new();
        let mut count = 0;
        for (_, _, s) in self.held() {
            count += s.meant;
            ways.extend(s.other_spelling.iter().map(|(v, c)| (v.clone(), *c)));
        }
        if count > 0 {
            out.push(Finding {
                rule: "spelling",
                level: Level::Note,
                title: format!(
                    "{} written in another way than the questionnaire's",
                    plural(count, "answer is", "answers are")
                ),
                detail: "AVA reads them as shown. Please check that this is right.".into(),
                examples: ways
                    .iter()
                    .take(8)
                    .map(|(v, c)| format!("“{v}” as {}", if *c == "." { "don't know" } else { c }))
                    .collect(),
                rows: Vec::new(),
            });
        }
    }

    fn strange(&self, out: &mut Vec<Finding>, valid: Option<f64>) -> Vec<Strange> {
        let mut list: Vec<Strange> = self
            .held()
            .flat_map(|(_, f, s)| {
                s.unknown.iter().map(move |(value, &count)| Strange {
                    field: f,
                    value: value.clone(),
                    count,
                })
            })
            .collect();
        list.sort_by(|a, b| (b.count, a.field, &a.value).cmp(&(a.count, b.field, &b.value)));
        let total: usize = self.held().map(|(_, _, s)| s.unknown_total).sum();
        match valid {
            Some(_) if total == 0 => out.push(good(
                "strange",
                "Every answer is one its question allows".into(),
            )),
            Some(v) => {
                let columns = self.held().filter(|(_, _, s)| s.unknown_total > 0).count();
                // Only an answer to a question with fixed answers can be given a meaning.
                let words = |s: &&Strange| self.field(s.field).kind == Kind::One;
                let what = match list.iter().filter(words).count() {
                    0 => ". You can correct them on the Data page, or in the file.",
                    k if k == list.len() => {
                        ", unless you say what they mean under “Say what unknown answers mean”."
                    }
                    _ => {
                        ", unless you say what they mean under “Say what unknown answers mean”. You can correct numbers and dates on the Data page, or in the file."
                    }
                };
                // One question AVA cannot read at all is lost, however few answers it has.
                let n = self.sheet.rows.len();
                let most = |s: &Cells| s.unknown_total >= 3 && s.unknown_total * 2 > n - s.blank;
                let lost: Vec<usize> = self
                    .held()
                    .filter(|(_, f, s)| self.field(*f).used && most(s))
                    .map(|h| h.1)
                    .collect();
                let lost_names = match lost.len() {
                    0 => String::new(),
                    _ => format!(
                        " Most answers are unknown in {}.",
                        self.names(&lost).join(", ")
                    ),
                };
                out.push(Finding {
                    rule: "strange",
                    level: if v < 0.99 || !lost.is_empty() { Level::Ask } else { Level::Note },
                    title: format!(
                        "{} ({}) {}",
                        plural(total, "answer", "answers"),
                        percent(1.0 - v),
                        if total == 1 {
                            "is not one its question allows"
                        } else {
                            "are not ones their questions allow"
                        }
                    ),
                    detail: format!(
                        "They are in {columns} {}. AVA treats them as not answered{what}{lost_names}",
                        if columns == 1 { "column" } else { "columns" }
                    ),
                    examples: list
                        .iter()
                        .take(6)
                        .map(|s| format!("{}: “{}”", self.field(s.field).name, short(&s.value)))
                        .collect(),
                    rows: Vec::new(),
                });
            }
            None => {}
        }
        list
    }

    /// Answers one or two columns away from their questions, in the whole file or in some rows.
    fn shifted(&self, out: &mut Vec<Finding>, valid: Option<f64>) {
        let n = self.sheet.rows.len();
        let bad: Vec<(usize, usize)> = self
            .held()
            .filter(|(_, f, s)| {
                self.field(*f).kind == Kind::One
                    && s.unknown_total * 2 > n - s.blank
                    && s.unknown_total >= 3
            })
            .map(|(c, f, _)| (c, f))
            .collect();
        if bad.len() >= 3 {
            let step = n.div_ceil(200).max(1);
            // How many of them would be right with the answers of the column `by` places away. An
            // empty column there says nothing either way.
            let tried = [-1_isize, 1, -2, 2].map(|by| {
                let (mut healed, mut tested) = (0, 0);
                for &(c, f) in &bad {
                    let Some(from) = c.checked_add_signed(by) else {
                        continue;
                    };
                    let answers: Vec<Answer> = (0..n)
                        .step_by(step)
                        .map(|r| judge(self.sheet.cell(r, from), self.field(f)))
                        .filter(|a| *a != Answer::Blank)
                        .collect();
                    let right = answers.iter().filter(|a| **a != Answer::Unknown).count();
                    tested += usize::from(!answers.is_empty());
                    healed += usize::from(!answers.is_empty() && right * 10 >= answers.len() * 9);
                }
                (by, healed, tested)
            });
            let best = tried
                .into_iter()
                .filter(|&(_, healed, tested)| healed >= 3 && healed * 10 >= tested * 6)
                .max_by_key(|&(by, healed, _)| (healed, -by.abs()));
            if let Some((by, _, _)) = best {
                let first = &self.sheet.headers[bad[0].0];
                out.push(Finding {
                    rule: "shifted",
                    level: Level::Stop,
                    title: "The answers do not line up with the questions".into(),
                    detail: format!(
                        "From about “{first}” on, the answers sit {} {} to the {} of their questions. A column name or a column of answers was probably added or lost. Please correct the file and open it again.",
                        by.unsigned_abs(),
                        if by.abs() == 1 { "column" } else { "columns" },
                        if by > 0 { "right" } else { "left" }
                    ),
                    examples: Vec::new(), rows: Vec::new(),
                });
                return;
            }
        }
        // Where a tenth of all answers are unknown, they are most likely in another language or
        // coding. The rows with the most answers would then seem out of line.
        if valid.is_some_and(|v| v < 0.9) {
            return;
        }
        let mut wrong = vec![0_u32; n];
        for (_, _, s) in self.held() {
            for &r in &s.bad_rows {
                wrong[r as usize] += 1;
            }
        }
        // A sound row has almost none; a row out of line has them in most questions with a list.
        let mut sorted = wrong.clone();
        sorted.sort_unstable();
        let usual = sorted.get(n / 2).copied().unwrap_or(0);
        let out_of_line: Vec<usize> = (0..n).filter(|&r| wrong[r] >= usual + 8).collect();
        if !out_of_line.is_empty() && out_of_line.len() * 2 < n {
            out.push(Finding {
                rule: "shifted-rows",
                level: Level::Ask,
                title: format!("{} many answers their questions do not allow", interviews(out_of_line.len(), "has", "have")),
                detail: "In these rows the answers may have moved under the wrong questions. Compare them with the original interviews.".into(),
                examples: self.sheet.rows_named(&out_of_line), rows: out_of_line.to_vec(),
            });
        }
    }

    /// Two sexes or two age groups for one death. In a file of nothing but yes and no, this is what
    /// shows that the answers have moved.
    fn clash(&self, out: &mut Vec<Finding>) {
        let groups: Vec<Vec<(usize, usize)>> = self
            .best
            .instrument
            .one_of
            .iter()
            .map(|g| {
                self.held()
                    .filter(|(_, f, _)| g.contains(f))
                    .map(|(c, f, _)| (c, f))
                    .collect()
            })
            .collect();
        let n = self.sheet.rows.len();
        let clash: Vec<usize> = (0..n)
            .filter(|&r| {
                groups
                    .iter()
                    .any(|g| g.iter().filter(|&&(c, f)| self.says(r, c, f)).count() > 1)
            })
            .collect();
        if clash.is_empty() {
            return;
        }
        let many = clash.len() * 5 > n;
        out.push(Finding {
            rule: "clash",
            level: Level::Ask,
            title: format!("{} two sexes or two age groups", interviews(clash.len(), "has", "have")),
            detail: if many {
                "So many of them suggest that the answers have moved under the wrong questions. Compare a few with the original interviews."
            } else {
                "Please correct them if you can."
            }
            .into(),
            examples: self.sheet.rows_named(&clash), rows: clash.to_vec(),
        });
    }

    /// Interviews from two questionnaires put together in one file.
    fn mixed(&self, out: &mut Vec<Finding>, others: &[Vec<Column>]) {
        let n = self.sheet.rows.len();
        let known = |c: &Column| c.question().is_some();
        let filled = |r: usize, cs: &[usize]| {
            cs.iter()
                .filter(|&&c| !is_blank(self.sheet.cell(r, c)))
                .count()
        };
        for other in others {
            let only = |a: &[Column], b: &[Column]| -> Vec<usize> {
                (0..a.len())
                    .filter(|&c| known(&a[c]) && !known(&b[c]))
                    .collect()
            };
            let (ours, theirs) = (only(&self.columns, other), only(other, &self.columns));
            if theirs.len() < 10 {
                continue;
            }
            let from_other: Vec<usize> = (0..n)
                .filter(|&r| {
                    filled(r, &theirs) > 2
                        && filled(r, &theirs) * ours.len() > 4 * filled(r, &ours) * theirs.len()
                })
                .collect();
            if !from_other.is_empty() && from_other.len() < n {
                out.push(Finding {
                    rule: "mixed",
                    level: Level::Ask,
                    title: format!("{} to come from another questionnaire", interviews(from_other.len(), "seems", "seem")),
                    detail: "Two questionnaires may have been put together in one file. AVA reads every row as the questionnaire named above. It is better to open each part as a file of its own.".into(),
                    examples: self.sheet.rows_named(&from_other), rows: from_other.to_vec(),
                });
                return;
            }
        }
    }

    /// Whether the columns still follow the questionnaire's order.
    fn order(&self, out: &mut Vec<Finding>) {
        let fields: Vec<usize> = self.held().map(|(_, f, _)| f).collect();
        let mut ends: Vec<usize> = Vec::new();
        for &f in &fields {
            let at = ends.partition_point(|&e| e < f);
            if at == ends.len() {
                ends.push(f);
            } else {
                ends[at] = f;
            }
        }
        if fields.len() >= 30 && ends.len() * 10 < fields.len() * 6 {
            out.push(Finding {
                rule: "order",
                level: Level::Note,
                title: "The columns are in another order than the questionnaire's".into(),
                detail: "That is harmless if each name still stands over its own answers. If the names were moved by hand, check a few interviews: AVA cannot tell one yes-or-no question from another by its answers.".into(),
                examples: Vec::new(), rows: Vec::new(),
            });
        }
    }

    fn unknown(&self, out: &mut Vec<Finding>, missing: &[usize]) -> Vec<(usize, Option<usize>)> {
        let list: Vec<(usize, Option<usize>)> = (0..self.columns.len())
            .filter(|&c| self.columns[c].role == Role::Unknown)
            .map(|c| (c, self.suggest(&self.sheet.headers[c], missing)))
            .collect();
        let likely: Vec<String> = list
            .iter()
            .filter_map(|&(c, f)| {
                Some(format!(
                    "{}: {}?",
                    self.sheet.headers[c],
                    self.field(f?).name
                ))
            })
            .collect();
        if !likely.is_empty() {
            out.push(Finding {
                rule: "renamed",
                level: Level::Ask,
                title: format!(
                    "{} {} a question whose own column is missing",
                    likely.len(),
                    if likely.len() == 1 {
                        "column looks like"
                    } else {
                        "columns look like"
                    }
                ),
                detail: "If they are the same, match them under “Match columns to questions”."
                    .into(),
                examples: likely.into_iter().take(8).collect(),
                rows: Vec::new(),
            });
        }
        list
    }

    /// A missing question whose name is inside the column's name, or one letter away from it.
    fn suggest(&self, header: &str, missing: &[usize]) -> Option<usize> {
        let header = header.to_lowercase();
        let last = header.rsplit(['-', ':', '/', '.', ' ']).next()?;
        let inside = |name: &str| {
            header
                .match_indices(name)
                .any(|(at, _)| !header[at + name.len()..].starts_with(|c: char| c.is_ascii_digit()))
        };
        missing
            .iter()
            .copied()
            .find(|&f| {
                let name = self.field(f).name.to_lowercase();
                name.len() >= 5 && (inside(&name) || one_letter_away(&name, last))
            })
            // A question the file already has elsewhere is no suggestion.
            .filter(|_| field_of(&header, self.best.instrument).is_none())
    }
}

/// One letter lost, added or replaced by a non-digit. `Id10120` and `Id10121` are different
/// questions, not a slip.
fn one_letter_away(name: &str, other: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (name.chars().collect(), other.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (x, y) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    match (x.len(), y.len()) {
        (1, 1) => !(x[0].is_ascii_digit() && y[0].is_ascii_digit()),
        (0, 1) => !y[0].is_ascii_digit(),
        (1, 0) => !x[0].is_ascii_digit(),
        _ => false,
    }
}

/// Which interviews have consent: one or more columns hold the answer, and every one that is
/// answered says yes.
pub fn consents(sheet: &Sheet, columns: &[usize], field: &Field, user: &Corrections) -> Vec<bool> {
    let yes = field.codes.iter().position(|c| *c == "yes");
    (0..sheet.rows.len())
        .map(|r| {
            let mut given = false;
            for &c in columns {
                match said(sheet.cell(r, c), field, user) {
                    Said::Blank => {}
                    Said::Codes(m) if yes.is_some_and(|y| m == 1 << y) => given = true,
                    _ => return false,
                }
            }
            given
        })
        .collect()
}

/// Something that is as it should be.
pub fn good(rule: &'static str, title: String) -> Finding {
    Finding {
        rule,
        level: Level::Good,
        title,
        detail: String::new(),
        examples: Vec::new(),
        rows: Vec::new(),
    }
}

/// "1 cell", "1,234 cells".
pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

/// "1 interview has", "12 interviews have".
pub fn interviews(n: usize, one: &str, many: &str) -> String {
    let (one, many) = (format!("interview {one}"), format!("interviews {many}"));
    plural(n, &one, &many)
}

/// 1,234.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

fn short(value: &str) -> String {
    let mut out: String = value.chars().take(30).collect();
    if out.len() < value.len() {
        out.push('…');
    }
    out
}
