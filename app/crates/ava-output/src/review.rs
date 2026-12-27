//! What AVA found in each interview, in words, and in which cells.

use std::collections::{BTreeMap, HashMap};

use ava_check::{Change, Checked, indicators, reason};
use ava_core::VaRecord;
use ava_intake::instrument::Instrument;
use ava_intake::{Corrections, Finding, Report, Sheet, thousands};
use ava_transform::{ConvertError, Converted, Converter, Unread};

/// How an interview stands, or how much a note matters. The order is the order of urgency.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Status {
    /// It cannot be analysed as it is.
    LeftOut,
    /// It is analysed, but something in it looks wrong.
    Check,
    /// For a note or a cell only: AVA set something aside, and there is nothing to put right. An
    /// interview with no more than this is `Ok`.
    Note,
    Ok,
}

impl Status {
    /// What an interview can be.
    pub const ALL: [Status; 3] = [Status::LeftOut, Status::Check, Status::Ok];

    /// The word in the column `ava_status`.
    pub fn word(self) -> &'static str {
        match self {
            Status::LeftOut => "left out",
            Status::Check => "check",
            Status::Note | Status::Ok => "ok",
        }
    }

    pub fn meaning(self) -> &'static str {
        match self {
            Status::LeftOut => "Gets no cause of death as it is. The note says what is missing.",
            Status::Check => {
                "Is analysed, but something looks wrong. Compare it with the interview, and correct it if you can."
            }
            Status::Note | Status::Ok => {
                "Is analysed, and there is nothing to correct. A note may say what AVA did with some answers."
            }
        }
    }
}

/// A cell of the user's file that a note is about.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Mark {
    pub column: usize,
    pub status: Status,
}

/// What AVA says of one row.
#[derive(Clone, Debug)]
pub struct Row {
    /// The ID AVA uses for the death in every file it writes.
    pub id: String,
    pub status: Status,
    /// What is wrong, most urgent first, and how much each note matters.
    pub notes: Vec<(Status, String)>,
    /// By column; each column once.
    pub marks: Vec<Mark>,
}

impl Row {
    /// What is wrong, in one text: the notes that matter at least as much as `least`.
    pub fn note(&self, least: Status) -> String {
        let notes = self.notes.iter().filter(|n| n.0 <= least);
        let notes: Vec<&str> = notes.map(|n| n.1.as_str()).collect();
        notes.join(" ")
    }
}

/// One entry for each row of the user's file, in its order.
#[derive(Clone, Debug)]
pub struct Review {
    pub rows: Vec<Row>,
}

/// At most this many answers are named for one reason, and the rest counted.
const NAMED: usize = 4;

/// The notes on one row while they are collected.
#[derive(Default)]
struct Notes {
    said: Vec<(Status, String)>,
    marks: BTreeMap<usize, Status>,
}

impl Notes {
    fn say(&mut self, status: Status, text: impl Into<String>) {
        self.said.push((status, text.into()));
    }

    fn mark(&mut self, columns: impl IntoIterator<Item = usize>, status: Status) {
        for c in columns {
            let had = self.marks.entry(c).or_insert(status);
            *had = status.min(*had);
        }
    }
}

struct Maker<'a> {
    sheet: &'a Sheet,
    report: &'a Report,
    instrument: &'static Instrument,
    converter: Converter<'a>,
}

impl Review {
    /// `report`, `converted` and `checked` are what AVA said of `sheet` with the corrections
    /// `user`.
    pub fn new(
        sheet: &Sheet,
        report: &Report,
        user: &Corrections,
        converted: &Converted,
        checked: &Checked,
    ) -> Result<Self, ConvertError> {
        let maker = Maker {
            sheet,
            report,
            instrument: report.instrument().ok_or(ConvertError::NoInstrument)?,
            converter: Converter::new(sheet, report, user)?,
        };
        Ok(maker.review(converted, checked))
    }

    pub fn count(&self, status: Status) -> usize {
        self.rows.iter().filter(|r| r.status == status).count()
    }
}

impl Maker<'_> {
    fn review(&self, converted: &Converted, checked: &Checked) -> Review {
        let mut notes: Vec<Notes> = Vec::new();
        notes.resize_with(self.sheet.rows.len(), Notes::default);
        let mut ids: Vec<Option<&str>> = vec![None; notes.len()];
        for (r, record) in converted.rows.iter().zip(converted.records.records()) {
            ids[*r] = Some(VaRecord::id(record));
        }

        self.left_out(&mut notes, &ids, converted, checked);
        for f in &self.report.findings {
            self.about_rows(&mut notes, f);
        }
        self.same_id(&mut notes);
        for &k in &checked.bleeding {
            self.bleeding(&mut notes[converted.rows[k]], converted.rows[k]);
        }
        for cells in converted.unread.chunk_by(|a, b| a.row == b.row) {
            self.unread(&mut notes[cells[0].row], cells);
        }
        let told: Vec<&Change> = checked.told().filter(|c| c.was_yes).collect();
        for changes in told.chunk_by(|a, b| a.record == b.record) {
            let row = converted.rows[changes[0].record];
            self.removed(&mut notes[row], row, changes);
        }

        let rows = notes.into_iter().zip(ids).enumerate().map(|(r, (n, id))| {
            let mut said = n.said;
            said.sort_by_key(|s| s.0);
            // What was set aside does not matter where nothing is analysed.
            if said.first().is_some_and(|s| s.0 == Status::LeftOut) {
                said.retain(|s| s.0 < Status::Note);
            }
            Row {
                id: id.map_or_else(|| self.own_id(r), str::to_owned),
                status: match said.first() {
                    Some((s, _)) if *s <= Status::Check => *s,
                    _ => Status::Ok,
                },
                notes: said,
                marks: n
                    .marks
                    .into_iter()
                    .map(|(column, status)| Mark { column, status })
                    .collect(),
            }
        });
        Review {
            rows: rows.collect(),
        }
    }

    /// The file's own ID, or the row, for an interview that was not converted.
    fn own_id(&self, row: usize) -> String {
        let id = self
            .report
            .id_column
            .map_or("", |c| self.sheet.cell(row, c));
        match id.trim() {
            "" => format!("row {}", self.sheet.number(row)),
            id => id.to_owned(),
        }
    }

    /// The columns that hold any of these questions.
    fn columns(&self, fields: &[usize]) -> Vec<usize> {
        let all = self.report.columns.iter().enumerate();
        all.filter(|(_, c)| c.question().is_some_and(|f| fields.contains(&f)))
            .map(|(c, _)| c)
            .collect()
    }

    /// A column's name for the note: the question's own, without the groups ODK writes before it.
    fn name(&self, column: usize) -> &str {
        let header = self.sheet.headers.get(column).map_or("", String::as_str);
        let field = self.report.columns[column].question();
        field
            .map(|f| self.instrument.fields[f].name)
            .and_then(|n| header.get(header.len().checked_sub(n.len())?..))
            .filter(|tail| {
                let f = field.map_or("", |f| self.instrument.fields[f].name);
                tail.eq_ignore_ascii_case(f)
            })
            .unwrap_or(header)
    }

    fn names(&self, columns: &[usize]) -> String {
        let mut out: Vec<&str> = columns.iter().take(NAMED).map(|&c| self.name(c)).collect();
        if columns.len() > NAMED {
            out.push("and others");
        }
        out.join(", ")
    }

    fn left_out(
        &self,
        notes: &mut [Notes],
        ids: &[Option<&str>],
        converted: &Converted,
        checked: &Checked,
    ) {
        for (n, _) in notes.iter_mut().zip(ids).filter(|(_, id)| id.is_none()) {
            let column = self.converter.consent_column();
            let place = column.map_or_else(String::new, |c| format!(" ({})", self.name(c)));
            n.say(
                Status::LeftOut,
                format!(
                    "Left out: no consent is recorded{place}. AVA never uses such an interview."
                ),
            );
            n.mark(column, Status::LeftOut);
        }
        let (sex, age) = (&self.instrument.sex, &self.instrument.ages);
        for (list, what, fields) in [(&checked.no_sex, "sex", sex), (&checked.no_age, "age", age)] {
            let columns = self.columns(fields);
            let place = match columns.is_empty() {
                true => String::new(),
                false => format!(" Look at {}.", self.names(&columns)),
            };
            for &k in list {
                let n = &mut notes[converted.rows[k]];
                n.say(
                    Status::LeftOut,
                    format!("Left out: AVA cannot tell the {what}.{place}"),
                );
                n.mark(columns.iter().copied(), Status::LeftOut);
            }
        }
        for (list, text) in [
            (
                &checked.no_answers,
                "Left out: no question about the illness has an answer AVA can use.",
            ),
            (
                &checked.no_yes,
                "Left out: no question about the illness was answered yes. AVA keeps the existing software's rule, which gives such a death no cause.",
            ),
        ] {
            for &k in list {
                notes[converted.rows[k]].say(Status::LeftOut, text);
            }
        }
    }

    /// What the report on the file said of single rows.
    fn about_rows(&self, notes: &mut [Notes], f: &Finding) {
        let text = match f.rule {
            "uneven" => {
                "This row has more or fewer cells than there are columns, so answers may sit under the wrong questions."
            }
            "repeated-row" => {
                "This row is an exact copy of an earlier one, and counts as another death."
            }
            "shifted-rows" => {
                "Many answers are not ones their questions allow. They may have moved under the wrong questions."
            }
            "clash" => "Two sexes or two age groups are marked.",
            "mixed" => "This row seems to come from another questionnaire.",
            _ => return,
        };
        for &r in &f.rows {
            notes[r].say(Status::Check, text);
            if f.rule == "clash" {
                let fields = [&self.instrument.sex[..], &self.instrument.ages].concat();
                let said = |c: &usize| {
                    let v = self.sheet.cell(r, *c).trim();
                    v.eq_ignore_ascii_case("y") || v.eq_ignore_ascii_case("yes")
                };
                notes[r].mark(
                    self.columns(&fields).into_iter().filter(said),
                    Status::Check,
                );
            }
        }
    }

    fn same_id(&self, notes: &mut [Notes]) {
        let Some(c) = self.report.id_column else {
            return;
        };
        let mut rows: HashMap<&str, Vec<usize>> = HashMap::new();
        for (r, n) in notes.iter_mut().enumerate() {
            match self.sheet.cell(r, c).trim() {
                "" => {
                    n.say(Status::Note, "It has no ID, so AVA uses the row number.");
                }
                id => rows.entry(id).or_default().push(r),
            }
        }
        for same in rows.values().filter(|s| s.len() > 1) {
            for &r in same {
                let others: Vec<String> = same
                    .iter()
                    .filter(|o| **o != r)
                    .take(NAMED)
                    .map(|o| format!("row {}", self.sheet.number(*o)))
                    .collect();
                let more = if same.len() - 1 > NAMED {
                    " and others"
                } else {
                    ""
                };
                notes[r].say(
                    Status::Check,
                    format!(
                        "The same ID is in {}{more}. If it is one death, it counts more than once.",
                        others.join(", ")
                    ),
                );
                notes[r].mark([c], Status::Check);
            }
        }
    }

    /// An abortion with heavy bleeding, which InterVA5's table does not allow (DR-030).
    fn bleeding(&self, n: &mut Notes, row: usize) {
        let all = indicators().iter().enumerate();
        let from: Vec<usize> = all
            .filter(|(_, i)| i.name == "i329o")
            .flat_map(|(k, _)| self.answers(row, k))
            .collect();
        n.say(
            Status::Check,
            format!(
                "An abortion is recorded, but neither method can give it as the cause: in InterVA5's table the heavy bleeding ({}) rules it out. AVA keeps the table as published. Read this death's cause with care; there is nothing to correct in the interview.",
                self.values(row, &from)
            ),
        );
        n.mark(from, Status::Check);
    }

    fn unread(&self, n: &mut Notes, cells: &[Unread]) {
        for negative in [false, true] {
            let these: Vec<usize> = cells
                .iter()
                .filter(|u| u.negative == negative)
                .map(|u| u.column)
                .collect();
            if these.is_empty() {
                continue;
            }
            let list = self.values(cells[0].row, &these);
            n.say(
                Status::Check,
                if negative {
                    format!("A length of time below zero, counted as missing: {list}.")
                } else {
                    format!("Not an answer its question allows, counted as missing: {list}.")
                },
            );
            n.mark(these, Status::Check);
        }
    }

    /// `Id10120 = 5, Id10121 = 12`.
    fn values(&self, row: usize, columns: &[usize]) -> String {
        let mut out: Vec<String> = columns
            .iter()
            .take(NAMED)
            .map(|&c| {
                format!(
                    "{} = {}",
                    self.name(c),
                    short(self.sheet.cell(row, c).trim())
                )
            })
            .collect();
        if columns.len() > NAMED {
            out.push(format!("and {} more", thousands(columns.len() - NAMED)));
        }
        out.join(", ")
    }

    /// The cells that made an indicator "yes". Some indicators ask for the sex as well, such as
    /// "was she married?"; it is not the answer in question.
    fn answers(&self, row: usize, indicator: usize) -> Vec<usize> {
        let mut from = self.converter.sources(row, indicator);
        let sex = self.columns(&self.instrument.sex);
        if from.iter().any(|c| !sex.contains(c)) {
            from.retain(|c| !sex.contains(c));
        }
        from
    }

    /// The "yes" answers the data check removed, together where the reason is the same.
    fn removed(&self, n: &mut Notes, row: usize, changes: &[&Change]) {
        let mut groups: Vec<(bool, String, Vec<&Change>)> = Vec::new();
        for c in changes {
            let why = reason(c.why);
            match groups.iter_mut().find(|g| (g.0, &g.1) == (c.backed, &why)) {
                Some(g) => g.2.push(c),
                None => groups.push((c.backed, why, vec![c])),
            }
        }
        for backed in [true, false] {
            let status = if backed { Status::Check } else { Status::Note };
            let mut parts = Vec::new();
            for (_, why, changes) in groups.iter().filter(|g| g.0 == backed) {
                let mut said = Vec::new();
                for c in changes {
                    let from = self.answers(row, c.indicator);
                    if said.len() < NAMED {
                        let question = &indicators()[c.indicator].question;
                        said.push(format!("“{question}” ({})", self.values(row, &from)));
                    }
                    n.mark(from, status);
                }
                if changes.len() > NAMED {
                    said.push(format!("and {} more", changes.len() - NAMED));
                }
                parts.push(format!("{}: {why}", said.join(", ")));
            }
            if !parts.is_empty() {
                let what = if backed {
                    "Contradicts the rest of the interview, counted as missing"
                } else {
                    "Set aside by InterVA5's own rules, nothing to correct"
                };
                n.say(status, format!("{what}: {}.", parts.join("; ")));
            }
        }
    }
}

/// Everything AVA found, worst first. The later reports say more of the interviews left out than
/// the first, so what the first said of them goes.
pub fn found(report: &Report, converted: &Converted, checked: &Checked) -> Vec<Finding> {
    let again = ["consent", "sex-age", "unanswered"];
    let first = report.findings.iter();
    let mut all: Vec<Finding> = first
        .filter(|f| f.rows.is_empty() || !again.contains(&f.rule))
        .chain(&converted.findings)
        .chain(&checked.findings)
        .cloned()
        .collect();
    all.sort_by_key(|f| f.level);
    all
}

fn short(value: &str) -> String {
    let mut out: String = value.chars().take(30).collect();
    if out.len() < value.len() {
        out.push('…');
    }
    out
}
