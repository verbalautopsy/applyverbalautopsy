//! Which question each column holds, from its name.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::answers::plain;
use crate::instrument::{Instrument, Kind};

/// What the user has decided about a file. Kept apart from the data, which never change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corrections {
    /// The questionnaire, by its id in `data/instruments`, and its version.
    pub instrument: Option<(String, String)>,
    /// Column (from 0) to the question it holds, or to nothing.
    pub columns: BTreeMap<usize, Option<String>>,
    /// Question and value, both in small letters, to the code the value stands for. The question
    /// `*` means every question that has the code.
    pub answers: BTreeMap<(String, String), String>,
    /// Where the interviews' IDs are, or nowhere: then their row numbers serve. `None` if the user
    /// left it to AVA.
    pub id_column: Option<Option<usize>>,
}

/// The columns of a file of corrections.
const SAVED: [&str; 4] = ["ava_correction", "name", "value", "meaning"];
const NOTHING: &str = "(not a question)";
const ROW_NUMBERS: &str = "(row numbers)";

impl Corrections {
    /// The corrections as a small CSV file, to use again on another file of the same kind.
    /// Columns go by their names.
    pub fn to_csv(&self, headers: &[String]) -> Vec<u8> {
        let mut w = csv::Writer::from_writer(Vec::new());
        let header = |c: usize| headers.get(c).map_or("", String::as_str);
        // Writing to memory cannot fail.
        let mut say = |row: [&str; 4]| drop(w.write_record(row));
        say(SAVED);
        if let Some((id, version)) = &self.instrument {
            say(["questionnaire", id, "", version]);
        }
        for (c, question) in &self.columns {
            let question = question.as_deref().unwrap_or(NOTHING);
            say(["column", header(*c), "", question]);
        }
        for ((question, value), code) in &self.answers {
            say(["answer", question, value, code]);
        }
        if let Some(c) = self.id_column {
            say(["ids", c.map_or(ROW_NUMBERS, header), "", ""]);
        }
        crate::for_excel(w.into_inner().unwrap_or_default())
    }

    /// Reads such a file for a file with these columns. Also says what it could not use: columns
    /// the file does not have, questions and codes the questionnaire does not have.
    pub fn from_csv(text: &[u8], headers: &[String]) -> Result<(Self, Vec<String>), String> {
        let mut rows = csv::Reader::from_reader(text);
        let ours = rows.headers().is_ok_and(|h| h.iter().eq(SAVED));
        if !ours {
            return Err("This is not a file of corrections that AVA saved.".into());
        }
        let (mut out, mut unused) = (Self::default(), Vec::new());
        for row in rows.records() {
            let row = row.map_err(|_| "The file of corrections is damaged.".to_owned())?;
            let [kind, name, value, meaning] =
                std::array::from_fn(|k| row.get(k).unwrap_or("").to_owned());
            let taken = &out.columns;
            let column = || {
                let mut all = (0..headers.len()).filter(|&c| headers[c] == name);
                all.find(|c| !taken.contains_key(c))
            };
            let has = |question: &str| {
                let all = crate::instrument::all().iter();
                all.into_iter()
                    .any(|i| i.field(&question.to_lowercase()).is_some())
            };
            match kind.as_str() {
                "questionnaire" if crate::instrument::by_id(&name).is_some() => {
                    out.instrument = Some((name, meaning));
                }
                "column" => match (column(), meaning.as_str()) {
                    (Some(c), NOTHING) => drop(out.columns.insert(c, None)),
                    (Some(c), q) if has(q) => drop(out.columns.insert(c, Some(meaning))),
                    _ => unused.push(name),
                },
                "answer" if name == "*" || has(&name) => {
                    out.answers.insert((name, value), meaning);
                }
                "ids" if name == ROW_NUMBERS => out.id_column = Some(None),
                "ids" => match headers.iter().position(|h| *h == name) {
                    Some(c) => out.id_column = Some(Some(c)),
                    None => unused.push(name),
                },
                _ => unused.push(name),
            }
        }
        Ok((out, unused))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// Holds the answers to a question (its place in the questionnaire's fields).
    Question(usize),
    /// Holds one choice of a question with many answers, as some programs export them.
    Choice(usize, &'static str),
    /// The user said it holds no question.
    Ignored,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Column {
    pub role: Role,
    /// The user chose it.
    pub chosen: bool,
}

impl Column {
    pub fn question(&self) -> Option<usize> {
        match self.role {
            Role::Question(f) => Some(f),
            _ => None,
        }
    }
}

/// The question a column's name points to. ODK writes the question's groups before its name
/// (`consented-illness-Id10120`), R turns the separators into dots and puts an X before a digit
/// (`X3B110`), and people add a word before an underscore (`q_Id10120`).
pub fn field_of(header: &str, instrument: &Instrument) -> Option<usize> {
    let name = header.trim().to_lowercase();
    if let Some(f) = instrument.field(&name) {
        return Some(f);
    }
    let bytes = name.as_bytes();
    // Only the end of a long text can be a name, so a narrative costs no more than its length.
    let near = name.len().saturating_sub(instrument.longest + 1);
    for (i, _) in name.match_indices(['-', ':', '/', '.', ' ', '_']) {
        if i < near {
            continue;
        }
        let rest = &name[i + 1..];
        // After an underscore only a name with a number counts, or one of the ages: "my_comment"
        // is not "comment". Nor is `note_Id10058`, text the form showed the interviewer.
        let sure = rest.bytes().any(|b| b.is_ascii_digit())
            || ["age", "isneonatal", "ischild", "isadult"]
                .iter()
                .any(|n| rest.starts_with(n));
        if bytes[i] == b'_' && (name[..i].ends_with("note") || !sure) {
            continue;
        }
        if let Some(f) = instrument.field(rest) {
            return Some(f);
        }
    }
    name.strip_prefix('x')
        .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
        .and_then(|r| instrument.field(r))
}

/// What the form asks, without a number in it, where it asks for the age.
const AGES: [(&str, &str); 5] = [
    ("adult's age in years", "age_adult"),
    ("child's age in years", "age_child_years"),
    ("child's age in months", "age_child_months"),
    ("child's age in days", "age_child_days"),
    ("neonate's age in days", "age_neonate_days"),
];

/// The question whose name stands inside a longer text: KoboToolbox can put the questions' full
/// texts over the columns, "(Id10019) What was the sex of the deceased?", and people write the
/// text after the name. `id_10019` and "Id 10019" are read as `Id10019`.
pub(crate) fn field_inside(header: &str, instrument: &Instrument) -> Option<usize> {
    if !header.bytes().any(|b| b.is_ascii_digit()) && !header.contains("age") {
        return None;
    }
    let header = header.to_lowercase();
    let words: Vec<&str> = header
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .collect();
    let number = |w: &str| {
        let first = w.starts_with(|c: char| c.is_ascii_digit());
        first.then(|| instrument.field(&format!("id{w}")))?
    };
    let numbered = words.iter().enumerate().find_map(|(k, w)| {
        // A name without a number is a word like any other, except "age_adult" at the start.
        let name = w.bytes().any(|b| b.is_ascii_digit()) || k == 0 && w.starts_with("age");
        name.then(|| instrument.field(w))
            .flatten()
            .or_else(|| number(w.strip_prefix("id_")?))
            .or_else(|| number(words.get(k + 1).filter(|_| *w == "id")?))
    });
    numbered.or_else(|| {
        let header = header.replace('’', "'");
        let (_, name) = AGES.iter().find(|(text, _)| header.contains(text))?;
        instrument.field(name)
    })
}

/// The question and choice of a column that holds one choice of a question with many:
/// `Id10235/face`, `Id10235_face`, "(Id10235) Where was the rash?/Face".
fn choice_of(header: &str, instrument: &Instrument) -> Option<Role> {
    let header = header.trim();
    let marks = ['/', '.', ':', '-', '_'];
    header
        .match_indices(marks)
        .rev()
        .take(8)
        .find_map(|(at, _)| {
            let (question, choice) = (&header[..at], &header[at + 1..]);
            let f =
                field_of(question, instrument).or_else(|| field_inside(question, instrument))?;
            let field = &instrument.fields[f];
            if field.kind != Kind::Many {
                return None;
            }
            let code = field.codes.iter().find(|c| plain(c) == plain(choice))?;
            Some(Role::Choice(f, code))
        })
}

fn role_of(header: &str, instrument: &Instrument) -> Role {
    if let Some(f) = field_of(header, instrument) {
        return Role::Question(f);
    }
    choice_of(header, instrument).unwrap_or(Role::Unknown)
}

pub fn columns(headers: &[String], instrument: &Instrument, user: &Corrections) -> Vec<Column> {
    let mut all: Vec<Column> = headers
        .iter()
        .enumerate()
        .map(|(c, h)| match user.columns.get(&c) {
            Some(chosen) => Column {
                role: match chosen {
                    None => Role::Ignored,
                    Some(name) => instrument
                        .field(&name.to_lowercase())
                        .map_or(Role::Unknown, Role::Question),
                },
                chosen: true,
            },
            None => Column {
                role: role_of(h, instrument),
                chosen: false,
            },
        })
        .collect();
    // A name inside a longer text counts only where no column goes by the name itself: beside
    // `Id10120`, "Id10120 (corrected)" is something else.
    let mut held = vec![false; instrument.fields.len()];
    for f in all.iter().filter_map(Column::question) {
        held[f] = true;
    }
    let inside: Vec<(usize, usize)> = (0..all.len())
        .filter(|&c| all[c].role == Role::Unknown && !all[c].chosen)
        .filter_map(|c| {
            let f = field_inside(&headers[c], instrument).filter(|f| !held[*f])?;
            Some((c, f))
        })
        .collect();
    // "(Id10433) Which one?/Healer" beside "(Id10433) Which one?" or "(Id10433) Which one?/Nurse"
    // holds one choice of the question, not its answer.
    let stem = |h: &str| h.rfind(['/', '.', ':']).map(|at| h[..at].to_owned());
    let mut stems: HashMap<(usize, String), HashSet<&str>> = HashMap::new();
    for &(c, f) in &inside {
        let h = headers[c].as_str();
        for s in [Some(h.to_owned()), stem(h)].into_iter().flatten() {
            stems.entry((f, s)).or_default().insert(h);
        }
    }
    for (c, f) in inside {
        if stem(&headers[c]).is_none_or(|s| stems[&(f, s)].len() < 2) {
            all[c].role = Role::Question(f);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instrument::by_id;

    #[test]
    fn names_are_found_however_they_were_exported() {
        let i = by_id("who2016").unwrap();
        let expected = i.field("id10120");
        assert!(expected.is_some());
        for h in [
            "Id10120",
            "ID10120",
            "consented-illhistory-illdur-Id10120",
            "consented.illhistory.illdur.Id10120",
            "a:b:Id10120",
            "group_Id10120",
        ] {
            assert_eq!(field_of(h, i), expected, "{h}");
        }
        assert_eq!(field_of("group-age_group", i), i.field("age_group"));
        assert_eq!(field_of("my_comment", i), None);
        assert_eq!(field_of("a_b_ageInDays", i), i.field("ageindays"));
        assert_eq!(field_of("Id101200", i), None);
        let old = by_id("who2012").unwrap();
        assert!(field_of("X3B110A", old).is_some());
    }

    /// The audit of 23 December 2026: KoboToolbox puts the questions' texts over the columns.
    #[test]
    fn names_are_found_inside_the_questions_text() {
        let i = by_id("who2016").unwrap();
        let sex = i.field("id10019");
        for h in [
            "(Id10019) What was the sex of the deceased?",
            "CONSENT/(Id10019) What was the sex of the deceased?",
            "Id10019\n(Id10019) What was the sex?",
            "Id10019 - What was the sex?",
            "id_10019",
            "Id 10019",
            "ID-10019: sex",
            "Id10019*",
        ] {
            assert_eq!(field_inside(h, i), sex, "{h}");
        }
        assert_eq!(
            field_inside("age_adult [Enter adult's age in years:]", i),
            i.field("age_adult")
        );
        for (h, name) in [
            ("G/[Enter adult’s age in years:]", "age_adult"),
            ("id_10184_a", "id10184_a"),
        ] {
            assert_eq!(field_inside(h, i), i.field(name), "{h}");
        }
        for h in [
            "note_Id10019 text",
            "Id100199",
            "the comment",
            "10019",
            "Id10019_new",
            "valid 10019",
        ] {
            assert_eq!(field_inside(h, i), None, "{h}");
        }
        let read = |headers: &[&str]| -> Vec<Role> {
            let headers: Vec<String> = headers.iter().map(|h| (*h).to_owned()).collect();
            let all = columns(&headers, i, &Corrections::default());
            all.iter().map(|c| c.role).collect()
        };
        let question = Role::Question(sex.unwrap());
        assert_eq!(read(&["g/Id10019 (sex)", "x"]), [question, Role::Unknown]);
        // One choice of a question is not its answer; one question asked in two places is.
        let which = Role::Question(i.field("id10433").unwrap());
        assert_eq!(
            read(&[
                "(Id10433) Which?",
                "(Id10433) Which?/A",
                "(Id10433) Which?/B"
            ]),
            [which, Role::Unknown, Role::Unknown]
        );
        assert_eq!(read(&["Id10433.a", "Id10433.b"]), [Role::Unknown; 2]);
        let last = "(Id10315) Her/his mother";
        assert!(!read(&[last, last]).contains(&Role::Unknown));
        // Beside the question's own column it is something else.
        assert_eq!(
            read(&["Id10019 (sex)", "Id10019"]),
            [Role::Unknown, question]
        );
    }

    #[test]
    fn a_long_text_takes_no_longer_than_its_length() {
        let i = by_id("who2016").unwrap();
        let text = "she was ill, then better. ".repeat(20_000);
        let start = std::time::Instant::now();
        assert_eq!(field_of(&text, i), None);
        assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
        assert_eq!(field_of(&(text + "Id10019"), i), i.field("id10019"));
    }

    #[test]
    fn a_choice_split_into_its_own_column_is_recognised() {
        let i = by_id("who2016").unwrap();
        let (at, f) = i
            .fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.kind == Kind::Many && !f.codes.is_empty())
            .unwrap();
        let header = format!("g-{}/{}", f.name, f.codes[0]);
        assert_eq!(role_of(&header, i), Role::Choice(at, f.codes[0]));
        let at = i.field("id10260").unwrap();
        for header in [
            "g_Id10260_right_side",
            "Id10260.right_side",
            "(Id10260) Which side?/Right side",
        ] {
            assert_eq!(
                role_of(header, i),
                Role::Choice(at, "right_side"),
                "{header}"
            );
        }
    }
}
