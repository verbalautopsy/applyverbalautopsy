//! Which questionnaire a file came from, from its columns' names.
//!
//! For each version of each questionnaire, three numbers are counted: its questions that the
//! file has (`found`), its questions the file lacks (`absent`), and the file's columns that only
//! another questionnaire or version has (`foreign`). The best questionnaire has the largest
//! `found / (found + absent + foreign)`.
//!
//! Between the versions of one questionnaire, the columns that only some of them have decide. One
//! that is there speaks strongly against the versions that lack it. One that is absent says little
//! in a file from which many were taken out, so it counts by how rarely columns like it are
//! absent; and columns that are all absent together may have been taken out together, so they
//! count as one. Versions that this cannot tell apart are named together.

use std::collections::BTreeMap;

use crate::instrument::{self, Field, Instrument, Kind, Support};
use crate::names::{Column, Corrections, columns};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sure {
    Sure,
    Unsure,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub instrument: &'static Instrument,
    /// The versions that fit equally well, by their place in the questionnaire's list. The first
    /// is the one used.
    pub versions: Vec<usize>,
    /// The versions that every question in the file belongs to.
    pub(crate) possible: Vec<usize>,
    pub found: usize,
    pub absent: usize,
    pub foreign: usize,
    /// Of the questions the conversion reads: how many the file has, and how many there are.
    pub used: (usize, usize),
    pub fit: f64,
}

impl Candidate {
    pub fn title(&self) -> String {
        let names: Vec<&str> = self
            .versions
            .iter()
            .map(|&v| self.instrument.versions[v])
            .collect();
        if self.instrument.versions.len() < 2 {
            self.instrument.title.to_owned()
        } else {
            format!("{}, version {}", self.instrument.title, names.join(" or "))
        }
    }

    pub fn has(&self, field: usize) -> bool {
        self.versions
            .iter()
            .any(|&v| self.instrument.fields[field].versions & (1 << v) != 0)
    }
}

#[derive(Clone, Debug)]
pub struct Verdict {
    pub sure: Sure,
    /// The user named the questionnaire.
    pub told: bool,
    pub reasons: Vec<String>,
    /// Best first; one for each questionnaire with any of its questions in the file.
    pub candidates: Vec<Candidate>,
}

/// The least share of a questionnaire's questions, among those AVA uses, for a sure answer.
const ENOUGH: f64 = 0.8;
/// Fewer questions than this share, and AVA does not know the file at all.
const TOO_FEW: f64 = 0.2;
/// The next questionnaire must fit worse by this much for a sure answer, or lack 10 columns more.
const CLEAR: f64 = 0.15;
/// One version counts as told apart from another at odds of 100 to 1 (its natural logarithm).
const ODDS: f64 = 4.6;
/// The most that the absence of one column can say.
const CERTAIN: f64 = 5.0;
/// The least share of answers that the questions allow, for a sure answer.
const VALID: f64 = 0.9;

/// Ranks the questionnaires. Returns them with the file's columns as each one reads them.
pub fn rank(headers: &[String], user: &Corrections) -> Vec<(Candidate, Vec<Column>)> {
    let read: Vec<(&'static Instrument, Vec<Column>)> = instrument::all()
        .iter()
        .map(|i| (i, columns(headers, i, user)))
        .collect();
    let known: Vec<bool> = (0..headers.len())
        .map(|c| read.iter().any(|(_, cols)| known(&cols[c])))
        .collect();
    let mut ranked: Vec<(Candidate, Vec<Column>)> = read
        .into_iter()
        .filter_map(|(i, cols)| Some((fit(i, &cols, &known, user)?, cols)))
        .collect();
    let told = user.instrument.as_ref().map(|t| t.0.as_str());
    ranked.sort_by(|a, b| {
        let is_told = |c: &Candidate| Some(c.instrument.id) == told;
        is_told(&b.0)
            .cmp(&is_told(&a.0))
            .then(b.0.fit.total_cmp(&a.0.fit))
    });
    // Two questionnaires share most names. One that AVA cannot analyse is named before one that
    // it can only for a column that the other does not have.
    if told.is_none()
        && let [best, rest @ ..] = &ranked[..]
        && best.0.instrument.support != Support::Now
        && let Some(at) = rest.iter().position(|(c, cols)| {
            c.instrument.support == Support::Now
                && best
                    .1
                    .iter()
                    .zip(cols)
                    .all(|(a, b)| !self::known(a) || self::known(b))
        })
    {
        let better = ranked.remove(at + 1);
        ranked.insert(0, better);
    }
    ranked
}

fn known(c: &Column) -> bool {
    use crate::names::Role::{Choice, Question};
    matches!(c.role, Question(_) | Choice(..))
}

fn fit(
    instrument: &'static Instrument,
    cols: &[Column],
    known_anywhere: &[bool],
    user: &Corrections,
) -> Option<Candidate> {
    use crate::names::Role::{Choice, Question};
    let mut present = vec![false; instrument.fields.len()];
    for c in cols {
        if let Question(f) | Choice(f, _) = c.role {
            present[f] = true;
        }
    }
    let others = cols
        .iter()
        .zip(known_anywhere)
        .filter(|(c, k)| **k && !known(c))
        .count();
    let told = user
        .instrument
        .as_ref()
        .filter(|t| t.0 == instrument.id)
        .map(|t| t.1.as_str());
    let scored: Vec<(usize, usize, usize, usize)> = (0..instrument.versions.len())
        .filter(|&v| told.is_none_or(|t| t.is_empty() || instrument.versions[v] == t))
        .map(|v| {
            let of_v = |f: usize| instrument.fields[f].versions & (1 << v) != 0;
            let count = |has: bool, here: bool| {
                (0..present.len())
                    .filter(|&f| of_v(f) == has && present[f] == here)
                    .count()
            };
            (
                v,
                count(true, true),
                count(true, false),
                count(false, true) + others,
            )
        })
        .collect();
    let all = (1_u32 << instrument.versions.len()) - 1;
    // What the absence of one column of a kind says: much where the others are there.
    let weight = [0, 1, 2].map(|kind| {
        let of: Vec<bool> = instrument
            .fields
            .iter()
            .zip(&present)
            .filter(|(f, _)| f.versions == all && class(f) == kind)
            .map(|(_, here)| *here)
            .collect();
        let gone = of.iter().filter(|here| !**here).count() as f64 / of.len().max(1) as f64;
        (-gone.max(1e-9).ln()).min(CERTAIN)
    });
    // The columns that the same versions have: how many are there, and what the others say.
    let mut groups: BTreeMap<u32, (usize, f64)> = BTreeMap::new();
    for (f, here) in instrument.fields.iter().zip(&present) {
        let group = groups.entry(f.versions).or_default();
        if *here {
            group.0 += 1;
        } else {
            group.1 += weight[class(f)];
        }
    }
    groups.remove(&all);
    let against = |v: usize| -> f64 {
        let has = |g: &u32| g & (1 << v) != 0;
        let say = groups.iter().map(|(g, (here, absent))| match here {
            0 if has(g) => absent.min(CERTAIN),
            _ if has(g) => *absent,
            _ => CERTAIN * *here as f64,
        });
        say.sum()
    };
    let share = |s: &(usize, usize, usize, usize)| s.1 as f64 / (s.1 + s.2 + s.3).max(1) as f64;
    let mut close: Vec<((usize, usize, usize, usize), f64)> =
        scored.iter().map(|s| (*s, against(s.0))).collect();
    close.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then(share(&b.0).total_cmp(&share(&a.0)))
    });
    let possible: Vec<usize> = close
        .iter()
        .filter(|c| c.0.3 == others)
        .map(|c| c.0.0)
        .collect();
    let (best, lowest) = *close.first()?;
    close.retain(|c| c.1 - lowest < ODDS);
    let (v, found, absent, foreign) = best;
    if found == 0 && told.is_none() {
        return None;
    }
    let used = (0..present.len())
        .filter(|&f| {
            let field = &instrument.fields[f];
            field.used && field.versions & (1 << v) != 0 && present[f]
        })
        .count();
    let lacking = instrument.lacking(v, |f| present[f]).len();
    Some(Candidate {
        instrument,
        versions: close.iter().map(|c| c.0.0).collect(),
        possible,
        found,
        absent,
        foreign,
        used: (used, used + lacking),
        fit: share(&best),
    })
}

/// The second questionnaire fits almost as well as the first, or better, and few columns of the
/// file speak against it.
pub fn close(best: &Candidate, next: &Candidate) -> bool {
    best.fit - next.fit < CLEAR && next.foreign < best.foreign + 10
}

/// Kinds of columns that are taken out of a file together: those AVA uses, texts such as names,
/// and the rest.
fn class(field: &Field) -> usize {
    match (field.used, field.kind) {
        (true, _) => 0,
        (_, Kind::Other) => 1,
        _ => 2,
    }
}

/// Weighs the evidence. `valid` is the share of answers that the best questionnaire allows.
pub fn verdict(candidates: Vec<Candidate>, valid: Option<f64>, told: bool) -> Verdict {
    let Some(best) = candidates.first() else {
        return Verdict {
            sure: Sure::Unknown,
            told,
            reasons: vec!["None of the column names belong to a questionnaire AVA knows.".into()],
            candidates,
        };
    };
    let share = best.used.0 as f64 / best.used.1.max(1) as f64;
    let mut reasons = vec![format!(
        "{} of the {} questions AVA uses from {} {} in the file.",
        best.used.0,
        best.used.1,
        best.title(),
        if best.used.0 == 1 { "is" } else { "are" }
    )];
    let mut doubts = 0;
    // A questionnaire AVA cannot analyse need only be recognised, not complete.
    let only_recognise = best.instrument.support == Support::Never && best.found >= 50;
    if share < ENOUGH && !only_recognise {
        doubts += 1;
        reasons.push("Many of the questions it should have are missing.".into());
    }
    if best.foreign > 10 {
        reasons.push(format!(
            "{} {} only to another questionnaire or version.",
            best.foreign,
            if best.foreign == 1 {
                "column belongs"
            } else {
                "columns belong"
            }
        ));
    }
    if let Some(next) = candidates.get(1)
        && close(best, next)
    {
        doubts += 1;
        reasons.push(format!("{} fits almost as well.", next.title()));
    }
    match valid {
        Some(v) => {
            reasons.push(format!(
                "Of its answers, {} are ones the questions allow.",
                percent(v)
            ));
            if v < VALID {
                doubts += 1;
            }
        }
        None if best.instrument.fields.iter().any(|f| !f.codes.is_empty()) => {
            doubts += 1;
            reasons.push("There are no answers to compare with its questions.".into());
        }
        None => {}
    }
    let sure = if told {
        Sure::Sure
    } else if share < TOO_FEW && !only_recognise {
        Sure::Unknown
    } else if doubts > 0 {
        Sure::Unsure
    } else {
        Sure::Sure
    };
    Verdict {
        sure,
        told,
        reasons,
        candidates,
    }
}

/// A share as a whole percentage that never rounds up to "100%" or down to "0%".
pub fn percent(share: f64) -> String {
    let p = 100.0 * share;
    if p > 99.0 && p < 100.0 {
        "more than 99%".into()
    } else if p > 0.0 && p < 1.0 {
        "less than 1%".into()
    } else {
        format!("{p:.0}%")
    }
}
