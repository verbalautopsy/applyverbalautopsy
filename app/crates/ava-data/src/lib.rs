//! The probbase: InterVA5's table of experts' judgements, as AVA corrects it.
//!
//! `data/interva5/probbase_ava.csv` is probbase v19 with the corrections of the divergence register
//! (DR-010, DR-042); `probbase_ava_changes.csv` lists each cell. Both InterVA5 and
//! InSilicoVA read it here. Concept note: `docs/concepts/interva/interva5.md`.

use std::ops::Range;
use std::sync::LazyLock;

use ava_core::{Cause, CauseList, RecordSet, Response};

const PROBBASE: &str = include_str!("../../../data/interva5/probbase_ava.csv");
const NAMES: &str = include_str!("../../../data/interva5/causetext.csv");

/// The facts about each death.
pub const INDICATORS: usize = 353;
/// The columns: three pregnancy states, 61 causes, six circumstances of death.
pub const COLUMNS: usize = 70;
pub const PREGNANCY: Range<usize> = 0..3;
pub const CAUSES: Range<usize> = 3..64;
pub const CIRCUMSTANCES: Range<usize> = 64..70;

/// The experts' grades, from certain to impossible, and InterVA's probability for each.
pub const GRADES: [(&str, f64); 15] = [
    ("I", 1.0),
    ("A+", 0.8),
    ("A", 0.5),
    ("A-", 0.2),
    ("B+", 0.1),
    ("B", 0.05),
    ("B-", 0.02),
    ("C+", 0.01),
    ("C", 0.005),
    ("C-", 0.002),
    ("D+", 0.001),
    ("D", 5e-4),
    ("D-", 1e-4),
    ("E", 1e-5),
    ("N", 0.0),
];
/// Never: the last grade.
pub const NEVER: u8 = 14;
/// Always: the first.
pub const ALWAYS: u8 = 0;

/// One row of the probbase.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    /// The answer the grades are about: "yes" for 331 indicators, "no" for 22.
    pub about: Response,
    /// About the illness, not about who died.
    pub medical: bool,
    pub grades: [u8; COLUMNS],
}

#[derive(Clone, Debug)]
pub struct Probbase {
    pub items: Vec<Item>,
    /// How likely each column is before anything is known.
    pub prior: [u8; COLUMNS],
    /// The columns' codes, such as `b_0101`.
    pub codes: Vec<String>,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum ProbbaseError {
    #[error("the probbase cannot be read: {0}")]
    Csv(String),
    #[error("the probbase has no column `{0}`")]
    NoColumn(&'static str),
    #[error("the probbase should have {expected} {what}, and has {found}")]
    Size {
        what: &'static str,
        expected: usize,
        found: usize,
    },
    #[error("`{value}` in row `{row}` of the probbase is not {what}")]
    Cell {
        row: String,
        value: String,
        what: &'static str,
    },
}

/// The answers of one death, in the probbase's order.
pub type Answers = [Response; INDICATORS];

impl Probbase {
    /// Reads a table with the columns `indic`, `subst`, `samb` and one for each cause. The
    /// first row holds the prior.
    pub fn parse(text: &str) -> Result<Self, ProbbaseError> {
        use ProbbaseError as E;
        let mut reader = csv::Reader::from_reader(text.as_bytes());
        let bad = |e: csv::Error| E::Csv(e.to_string());
        let head = reader.headers().map_err(bad)?.clone();
        let need = |name: &'static str| {
            let at = head.iter().position(|h| h == name);
            at.ok_or(E::NoColumn(name))
        };
        let (indic, subst, samb) = (need("indic")?, need("subst")?, need("samb")?);
        let grade = |h: &str| ["a_", "b_", "c_"].iter().any(|g| h.starts_with(g));
        let columns: Vec<usize> = (0..head.len()).filter(|&k| grade(&head[k])).collect();
        size("causes", COLUMNS, columns.len())?;

        let rows: Vec<csv::StringRecord> =
            reader.records().collect::<Result<_, _>>().map_err(bad)?;
        size("rows", INDICATORS + 1, rows.len())?;
        let names: Vec<String> = rows[1..].iter().map(|r| r[indic].to_lowercase()).collect();
        let grades = |r: &csv::StringRecord| -> Result<[u8; COLUMNS], E> {
            let mut out = [NEVER; COLUMNS];
            for (g, &c) in out.iter_mut().zip(&columns) {
                let known = GRADES.iter().position(|(name, _)| *name == &r[c]);
                *g = known.ok_or_else(|| E::Cell {
                    row: r[indic].into(),
                    value: r[c].into(),
                    what: "a grade",
                })? as u8;
            }
            Ok(out)
        };
        let items = rows[1..].iter().zip(&names).map(|(r, name)| {
            let cell = |value: &str, what| E::Cell {
                row: name.clone(),
                value: value.into(),
                what,
            };
            Ok(Item {
                name: name.clone(),
                about: match &r[subst] {
                    "Y" => Response::Yes,
                    "N" => Response::No,
                    other => return Err(cell(other, "Y or N")),
                },
                medical: &r[samb] == "M",
                grades: grades(r)?,
            })
        });
        Ok(Self {
            items: items.collect::<Result<_, _>>()?,
            prior: grades(&rows[0])?,
            codes: columns.iter().map(|&c| head[c].to_owned()).collect(),
        })
    }

    pub fn position(&self, indicator: &str) -> Option<usize> {
        self.items.iter().position(|i| i.name == indicator)
    }

    /// Each death's answers in the probbase's order. An indicator the records lack is missing.
    pub fn answers(&self, records: &RecordSet) -> Vec<Answers> {
        let names = records.indicators();
        let at: Vec<Option<usize>> = self
            .items
            .iter()
            .map(|i| names.iter().position(|n| n.eq_ignore_ascii_case(&i.name)))
            .collect();
        let of = |given: &[Response]| {
            std::array::from_fn(|i| at[i].map_or(Response::Missing, |c| given[c]))
        };
        records
            .records()
            .iter()
            .map(|r| of(r.responses()))
            .collect()
    }
}

fn size(what: &'static str, expected: usize, found: usize) -> Result<(), ProbbaseError> {
    match found == expected {
        true => Ok(()),
        false => Err(ProbbaseError::Size {
            what,
            expected,
            found,
        }),
    }
}

/// The corrected probbase.
pub fn probbase() -> &'static Probbase {
    static TABLE: LazyLock<Probbase> =
        LazyLock::new(|| Probbase::parse(PROBBASE).expect("the shipped probbase"));
    &TABLE
}

/// The names of the 70 columns, in the probbase's order.
pub fn names() -> &'static [Cause] {
    static ALL: LazyLock<Vec<Cause>> = LazyLock::new(|| {
        let mut reader = csv::Reader::from_reader(NAMES.as_bytes());
        let rows = reader.records().map(|r| r.expect("the shipped names"));
        let all: Vec<Cause> = rows.map(|r| Cause::new(&r[0], &r[1])).collect();
        let codes: Vec<&str> = all.iter().map(|c| c.code.as_str()).collect();
        assert_eq!(codes, probbase().codes, "names for the probbase's columns");
        all
    });
    &ALL
}

/// The 61 causes of death.
pub fn causes() -> &'static CauseList {
    static LIST: LazyLock<CauseList> =
        LazyLock::new(|| CauseList::new(names()[CAUSES].to_vec()).expect("61 causes"));
    &LIST
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERBATIM: &str = include_str!("../../../data/interva5/probbase_v19.csv");
    const CHANGES: &str = include_str!("../../../data/interva5/probbase_ava_changes.csv");

    fn cells(text: &str) -> std::collections::BTreeMap<(String, String), String> {
        let mut reader = csv::Reader::from_reader(text.as_bytes());
        let head = reader.headers().unwrap().clone();
        let mut out = std::collections::BTreeMap::new();
        for r in reader.records().map(Result::unwrap) {
            for (h, v) in head.iter().zip(&r) {
                out.insert((r[0].to_owned(), h.to_owned()), v.to_owned());
            }
        }
        out
    }

    /// The shipped table is probbase v19 but for the cells in the list of changes.
    #[test]
    fn every_change_is_listed() {
        let (old, new) = (cells(VERBATIM), cells(PROBBASE));
        let mut listed = std::collections::BTreeSet::new();
        let mut reader = csv::Reader::from_reader(CHANGES.as_bytes());
        for r in reader.records().map(Result::unwrap) {
            let at = (r[0].to_owned(), r[1].to_owned());
            assert_eq!(old.get(&at).map_or("", |v| v), &r[3]);
            assert_eq!(new[&at], r[4]);
            listed.insert(at);
        }
        assert_eq!(listed.len(), 38);
        for (at, v) in &new {
            let was = old.get(at).map_or("", |v| v);
            assert_eq!(v != was, listed.contains(at), "{at:?}: {was} -> {v}");
        }
    }

    #[test]
    fn the_table_is_whole() {
        let p = probbase();
        let no = p.items.iter().filter(|i| i.about == Response::No).count();
        assert_eq!(no, 22);
        assert_eq!(p.items.iter().filter(|i| i.medical).count(), 308);
        assert_eq!(causes().len(), 61);
        assert_eq!(causes().index_of("b_0103"), Some(2));
        assert_eq!(names()[0].label, "Not pregnant or recently delivered");
        // Infants of 1 to 11 months who answer yes to i368o keep every cause open to them (DR-042).
        let (age, late) = (p.position("i022f").unwrap(), p.position("i368o").unwrap());
        for c in CAUSES {
            if p.items[age].grades[c] != NEVER {
                assert_ne!(p.items[late].grades[c], NEVER, "{}", p.codes[c]);
            }
        }
    }

    #[test]
    fn bleeding_rules_out_abortion() {
        // An item for consideration in the published table, kept (DR-030). If a later table changes it, what
        // the check says of these deaths goes too (`Checked::bleeding`).
        let p = probbase();
        let bleeding = &p.items[p.position("i329o").unwrap()];
        let grade = |code: &str| bleeding.grades[p.codes.iter().position(|c| c == code).unwrap()];
        assert_eq!([grade("b_0901"), grade("b_0902")], [NEVER; 2]);
    }

    #[test]
    fn a_damaged_table_is_refused() {
        let bad = PROBBASE.replacen(",A,", ",A?,", 1);
        assert!(matches!(
            Probbase::parse(&bad),
            Err(ProbbaseError::Cell {
                what: "a grade",
                ..
            })
        ));
        assert!(matches!(
            Probbase::parse("indic,subst\n"),
            Err(ProbbaseError::NoColumn("samb"))
        ));
    }
}
