//! The conversion rules, and the small language they are written in.
//!
//! ```text
//! Id10077=yes                              the answer is "yes"
//! Id10199=upper_abdomen|upper_lower_abdomen  the answer is one of these
//! Id10178 minutes + Id10179 hours >= 30 minutes   amounts, added up in their own units
//! Id10148 days from 7 days to 14 days      at least 7, and less than 14
//! Id10319 >= 4                             a count
//! age from 28 days to 1 year               the age at death
//! A and B,  A or B                         "and" binds tighter
//! A ; B                                    B when A was not answered, or not all it needs
//! yes if A                                 only a "yes" is written, never a "no"
//! no if A                                  "no" when A holds; otherwise nothing
//! ```
//!
//! An empty rule means that the questionnaire has no such question.

use std::collections::HashMap;
use std::sync::LazyLock;

use ava_intake::instrument::{Instrument, by_id};

const RULES: &str = include_str!("../../../data/conversion/rules.csv");
const CODES: &str = include_str!("../../../data/conversion/codes.csv");

/// Amounts and ages are compared in minutes, which every unit is a whole number of
/// (a year is 365.25 days, a month a twelfth of a year), so no comparison is rounded.
pub const DAY: f64 = 1440.0;
pub const MONTH: f64 = 43_830.0;
pub const YEAR: f64 = 525_960.0;

/// A stretch of numbers, with or without its ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Range {
    pub low: f64,
    pub low_in: bool,
    pub high: f64,
    pub high_in: bool,
}

impl Range {
    pub fn holds(&self, v: f64) -> bool {
        (v > self.low || (v == self.low && self.low_in))
            && (v < self.high || (v == self.high && self.high_in))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Atom {
    /// The question's answer is one of these codes (a bit for each).
    Answer {
        field: usize,
        codes: u64,
    },
    /// The questions' amounts, each with its unit in minutes, or 1 for a count.
    Amount {
        parts: Vec<(usize, f64)>,
        range: Range,
    },
    Age(Range),
}

/// What a branch may write.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Writes {
    YesOrNo,
    OnlyYes,
    /// "No" when the condition holds.
    OnlyNo,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Branch {
    pub writes: Writes,
    /// "Or" of "and"s.
    pub any: Vec<Vec<Atom>>,
}

/// An indicator's rule, for one version of one questionnaire.
#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub indicator: &'static str,
    /// Empty when the questionnaire does not ask.
    pub branches: Vec<Branch>,
}

/// What a number stands for when it is a code, not an amount.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    DontKnow,
    Refused,
    /// It never happened: the number says nothing about when.
    Never,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    pub rules: Vec<Rule>,
    /// Question and number.
    pub codes: HashMap<usize, Vec<(f64, Code)>>,
}

impl Rules {
    pub fn code(&self, field: usize, value: f64) -> Option<Code> {
        self.codes
            .get(&field)?
            .iter()
            .find(|(v, _)| *v == value)
            .map(|(_, c)| *c)
    }
}

/// The table's rows, without the header. The tables are the program's own and have no quoted
/// cells (checked by a test).
fn rows(table: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    table.lines().skip(1).map(|l| l.split(',').collect())
}

fn is_for(row: &[&str], form: &str, version: &str) -> bool {
    row[0] == form && (row[1] == "all" || row[1].split(' ').any(|v| v == version))
}

/// The indicators, in the probbase's order.
pub fn indicators() -> &'static [&'static str] {
    static ALL: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
        let i = by_id("interva5").expect("the InterVA5 indicators are a known file");
        i.fields.iter().map(|f| f.name).collect()
    });
    &ALL
}

/// The rules for one version of a questionnaire, or nothing if AVA has none.
pub fn rules(instrument: &'static Instrument, version: &str) -> Option<Rules> {
    if instrument.id == "interva5" {
        // Already converted: each column is an indicator.
        let rules = indicators()
            .iter()
            .map(|i| Rule {
                indicator: i,
                branches: parse(&format!("{i}=y"), instrument)
                    .unwrap_or_else(|e| panic!("{i}: {e}")),
            })
            .collect();
        return Some(Rules {
            rules,
            codes: HashMap::new(),
        });
    }
    let rules: Vec<Rule> = rows(RULES)
        .filter(|r| is_for(r, instrument.id, version))
        .map(|r| Rule {
            indicator: r[2],
            // Every row is parsed by a test, so a user never meets this.
            branches: parse(r[3], instrument)
                .unwrap_or_else(|e| panic!("data/conversion/rules.csv, {}: {e}", r[2])),
        })
        .collect();
    if rules.is_empty() {
        return None;
    }
    let mut codes: HashMap<usize, Vec<(f64, Code)>> = HashMap::new();
    for r in rows(CODES).filter(|r| is_for(r, instrument.id, version)) {
        let field = instrument
            .field(&r[2].to_lowercase())
            .unwrap_or_else(|| panic!("data/conversion/codes.csv: no question {}", r[2]));
        let value = r[3].parse().expect("a number in data/conversion/codes.csv");
        let code = match r[4] {
            "dk" => Code::DontKnow,
            "ref" => Code::Refused,
            _ => Code::Never,
        };
        codes.entry(field).or_default().push((value, code));
    }
    Some(Rules { rules, codes })
}

fn parse(text: &str, i: &Instrument) -> Result<Vec<Branch>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    text.split(';')
        .map(|branch| {
            let branch = branch.trim();
            let (writes, rest) = if let Some(rest) = branch.strip_prefix("yes if ") {
                (Writes::OnlyYes, rest)
            } else if let Some(rest) = branch.strip_prefix("no if ") {
                (Writes::OnlyNo, rest)
            } else {
                (Writes::YesOrNo, branch)
            };
            let any = rest
                .split(" or ")
                .map(|all| all.split(" and ").map(|a| atom(a.trim(), i)).collect())
                .collect::<Result<_, _>>()?;
            Ok(Branch { writes, any })
        })
        .collect()
}

fn field(name: &str, i: &Instrument) -> Result<usize, String> {
    i.field(&name.to_lowercase())
        .ok_or_else(|| format!("{} has no question {name}", i.id))
}

fn atom(text: &str, i: &Instrument) -> Result<Atom, String> {
    if let Some(range) = text.strip_prefix("age ") {
        return Ok(Atom::Age(range_of(range)?));
    }
    // "Id10077=yes" has no space; a comparison has one on each side.
    if let Some((name, answers)) = text.split_once('=')
        && !text.contains(' ')
    {
        let field = field(name, i)?;
        let mut codes = 0;
        for a in answers.split('|') {
            let at = i.fields[field]
                .codes
                .iter()
                .position(|c| *c == a)
                .ok_or_else(|| format!("{name} has no answer {a}"))?;
            codes |= 1 << at;
        }
        return Ok(Atom::Answer { field, codes });
    }
    let at = [" from ", " < ", " <= ", " > ", " >= ", " = "]
        .iter()
        .filter_map(|op| text.find(op))
        .min()
        .ok_or_else(|| format!("no comparison in “{text}”"))?;
    let parts = text[..at]
        .split(" + ")
        .map(|p| match p.trim().split_once(' ') {
            Some((name, u)) => Ok((field(name, i)?, unit(u)?)),
            None => Ok((field(p.trim(), i)?, 1.0)),
        })
        .collect::<Result<_, String>>()?;
    Ok(Atom::Amount {
        parts,
        range: range_of(text[at..].trim())?,
    })
}

fn unit(name: &str) -> Result<f64, String> {
    Ok(match name.trim_end_matches('s') {
        "minute" => 1.0,
        "hour" => 60.0,
        "day" => DAY,
        "week" => 7.0 * DAY,
        "month" => MONTH,
        "year" => YEAR,
        _ => return Err(format!("no unit {name}")),
    })
}

fn quantity(text: &str) -> Result<f64, String> {
    let (n, u) = match text.trim().split_once(' ') {
        Some((n, u)) => (n, unit(u)?),
        None => (text.trim(), 1.0),
    };
    n.parse::<f64>()
        .map(|n| n * u)
        .map_err(|_| format!("no number in “{text}”"))
}

fn range_of(text: &str) -> Result<Range, String> {
    let all = Range {
        low: f64::NEG_INFINITY,
        low_in: true,
        high: f64::INFINITY,
        high_in: true,
    };
    let (op, rest) = text
        .split_once(' ')
        .ok_or_else(|| format!("no amount in “{text}”"))?;
    Ok(match op {
        "from" => match rest.split_once(" to ") {
            Some((low, high)) => Range {
                low: quantity(low)?,
                high: quantity(high)?,
                high_in: false,
                ..all
            },
            None => Range {
                low: quantity(rest)?,
                ..all
            },
        },
        "<" | "<=" => Range {
            high: quantity(rest)?,
            high_in: op == "<=",
            ..all
        },
        ">" | ">=" => Range {
            low: quantity(rest)?,
            low_in: op == ">=",
            ..all
        },
        "=" => {
            let v = quantity(rest)?;
            Range {
                low: v,
                high: v,
                ..all
            }
        }
        _ => return Err(format!("no comparison “{op}”")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_version_has_one_good_rule_for_every_indicator() {
        for table in [RULES, CODES] {
            assert!(!table.contains('"') && !table.contains('\r'));
            assert!(table.lines().all(|l| l.split(',').count() == 5));
        }
        for form in ["who2016", "who2012", "interva5"] {
            let i = by_id(form).unwrap();
            for v in &i.versions {
                let r = rules(i, v).unwrap();
                let names: Vec<&str> = r.rules.iter().map(|r| r.indicator).collect();
                assert_eq!(names, indicators(), "{form} {v}");
            }
        }
        assert_eq!(indicators().len(), 353);
        assert!(rules(by_id("who2022").unwrap(), "1.1").is_none());
    }

    #[test]
    fn rows_name_versions_and_questions_that_exist() {
        for r in rows(RULES).chain(rows(CODES)) {
            let i = by_id(r[0]).unwrap();
            let named: Vec<&str> = r[1].split(' ').collect();
            assert!(
                r[1] == "all" || named.iter().all(|v| i.versions.contains(v)),
                "{r:?}"
            );
        }
        // A rule for named versions uses questions those versions have.
        for v in &by_id("who2016").unwrap().versions {
            let i = by_id("who2016").unwrap();
            let at = i.versions.iter().position(|x| x == v).unwrap();
            for r in &rules(i, v).unwrap().rules {
                for a in r.branches.iter().flat_map(|b| b.any.iter().flatten()) {
                    let fields: Vec<usize> = match a {
                        Atom::Answer { field, .. } => vec![*field],
                        Atom::Amount { parts, .. } => parts.iter().map(|p| p.0).collect(),
                        Atom::Age(_) => Vec::new(),
                    };
                    for f in fields {
                        assert!(
                            i.fields[f].versions & (1 << at) != 0,
                            "{v} {}: {}",
                            r.indicator,
                            i.fields[f].name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn units_agree() {
        assert_eq!(unit("weeks").unwrap(), 7.0 * unit("day").unwrap());
        assert_eq!(12.0 * MONTH, YEAR);
        assert_eq!(365.25 * DAY, YEAR);
        assert!(unit("fortnight").is_err());
    }
}
