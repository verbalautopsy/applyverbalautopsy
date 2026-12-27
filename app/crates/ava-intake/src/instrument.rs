//! The questionnaires AVA knows, from `data/instruments`. A script made
//! `fields.csv` from the published forms.

use std::collections::HashMap;
use std::sync::LazyLock;

const FIELDS: &str = include_str!("../../../data/instruments/fields.csv");
const INSTRUMENTS: &str = include_str!("../../../data/instruments/instruments.csv");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// One answer from a list.
    One,
    /// Any number of answers from a list.
    Many,
    Number,
    /// Text, dates and values the form computes: not checked against a list.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Support {
    Now,
    Later,
    Never,
}

#[derive(Debug)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub codes: Vec<&'static str>,
    /// Bit `i` is set when version `i` of the questionnaire has the field.
    pub versions: u32,
    /// The conversion to the algorithms' inputs reads it.
    pub used: bool,
}

impl Field {
    pub fn is_yes_no(&self) -> bool {
        self.kind == Kind::One && self.codes.contains(&"yes") && self.codes.contains(&"no")
    }
}

#[derive(Debug)]
pub struct Instrument {
    pub id: &'static str,
    pub title: &'static str,
    pub support: Support,
    pub versions: Vec<&'static str>,
    pub fields: Vec<Field>,
    pub sex: Vec<usize>,
    pub ages: Vec<usize>,
    pub consent: Option<usize>,
    /// Names of columns that hold each interview's ID, best first.
    pub ids: Vec<&'static str>,
    /// Groups of yes-or-no questions of which one death can have only one "yes".
    pub one_of: Vec<Vec<usize>>,
    names: HashMap<String, usize>,
    /// The length of the longest name, in bytes.
    pub(crate) longest: usize,
    /// The question a field is a part of: `Id10154_a` is a part of `Id10154`.
    whole: HashMap<usize, usize>,
}

/// The lengths of time that WHO 2016 saves twice: as they were asked, in parts (`Id10154_a` in
/// days, `Id10154_b` in months), and worked out as one number. Either is enough.
pub const LENGTHS: [&str; 20] = [
    "Id10120", "Id10148", "Id10154", "Id10161", "Id10167", "Id10169", "Id10182", "Id10197",
    "Id10201", "Id10205", "Id10209", "Id10211", "Id10213", "Id10216", "Id10232", "Id10248",
    "Id10250", "Id10262", "Id10266", "Id10274",
];

impl Instrument {
    /// The questions that AVA uses from a version and that the file cannot answer: neither they
    /// nor another way the form saves them is among those `present`.
    pub fn lacking(&self, version: usize, present: impl Fn(usize) -> bool) -> Vec<usize> {
        let of_version = |f: usize| self.fields[f].versions & (1 << version) != 0;
        (0..self.fields.len())
            .filter(|&f| self.fields[f].used && of_version(f) && !present(f))
            .filter(|f| match self.whole.get(f) {
                Some(whole) => !present(*whole),
                None => !self.whole.iter().any(|(part, w)| w == f && present(*part)),
            })
            .collect()
    }

    /// The field of this name, whatever its capitals.
    pub fn field(&self, lower: &str) -> Option<usize> {
        self.names.get(lower).copied()
    }
}

static ALL: LazyLock<Vec<Instrument>> = LazyLock::new(load);

pub fn all() -> &'static [Instrument] {
    &ALL
}

pub fn by_id(id: &str) -> Option<&'static Instrument> {
    ALL.iter().find(|i| i.id == id)
}

/// The rows of an embedded table without its header. The tables are the program's own and have
/// no quoted cells (checked by a test).
fn rows(table: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    table.lines().skip(1).map(|l| l.split(',').collect())
}

fn load() -> Vec<Instrument> {
    rows(INSTRUMENTS)
        .map(|r| {
            let mut versions: Vec<&str> = Vec::new();
            let mut fields = Vec::new();
            for f in rows(FIELDS).filter(|f| f[0] == r[0]) {
                let mut mask = 0;
                for v in f[4].split(' ') {
                    let at = versions.iter().position(|x| *x == v).unwrap_or_else(|| {
                        versions.push(v);
                        versions.len() - 1
                    });
                    mask |= 1 << at;
                }
                fields.push(Field {
                    name: f[1],
                    kind: match f[2] {
                        "one" => Kind::One,
                        "many" => Kind::Many,
                        "number" => Kind::Number,
                        // The ages the form works out from the dates.
                        "computed" if f[1].starts_with("age") => Kind::Number,
                        _ => Kind::Other,
                    },
                    codes: f[3].split(' ').filter(|c| !c.is_empty()).collect(),
                    versions: mask,
                    used: f[5] == "yes",
                });
            }
            let names: HashMap<String, usize> = fields
                .iter()
                .enumerate()
                .map(|(i, f)| (f.name.to_lowercase(), i))
                .collect();
            let find = |list: &str| -> Vec<usize> {
                list.split(' ')
                    .filter_map(|n| names.get(&n.to_lowercase()).copied())
                    .collect()
            };
            let parts = |(i, f): (usize, &Field)| {
                let (whole, _) = f.name.split_once('_').filter(|_| f.used)?;
                let whole = LENGTHS
                    .contains(&whole)
                    .then(|| names[&whole.to_lowercase()])?;
                Some((i, whole))
            };
            Instrument {
                whole: match r[0] {
                    "who2016" => fields.iter().enumerate().filter_map(parts).collect(),
                    _ => HashMap::new(),
                },
                id: r[0],
                title: r[1],
                support: match r[2] {
                    "now" => Support::Now,
                    "later" => Support::Later,
                    _ => Support::Never,
                },
                sex: find(r[3]),
                ages: find(r[4]),
                consent: find(r[5]).first().copied(),
                ids: r[6].split(' ').filter(|n| !n.is_empty()).collect(),
                one_of: r[7]
                    .split('|')
                    .filter(|g| !g.is_empty())
                    .map(find)
                    .collect(),
                versions,
                fields,
                longest: names.keys().map(String::len).max().unwrap_or(0),
                names,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_plain() {
        for (table, cells) in [(FIELDS, 6), (INSTRUMENTS, 8)] {
            assert!(!table.contains('"') && !table.contains('\r'));
            assert!(table.lines().all(|l| l.split(',').count() == cells));
        }
    }

    #[test]
    fn every_named_role_is_a_field() {
        for (i, r) in all().iter().zip(rows(INSTRUMENTS)) {
            let count = |s: &str| s.split(' ').filter(|n| !n.is_empty()).count();
            assert_eq!(i.sex.len(), count(r[3]), "{} sex", i.id);
            assert_eq!(i.ages.len(), count(r[4]), "{} ages", i.id);
            assert_eq!(i.consent.is_some(), !r[5].is_empty(), "{} consent", i.id);
            assert_eq!(i.names.len(), i.fields.len(), "{} repeats a name", i.id);
        }
    }
}
