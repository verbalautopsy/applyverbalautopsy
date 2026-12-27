//! What happens before the model: injury deaths get their causes by a fixed rule, impossible
//! causes are found, and the answers become counts by grade.

use std::ops::Range;

use ava_core::Response;
use ava_data::{ALWAYS, Answers, CAUSES as COLUMNS, GRADES, NEVER, Probbase};

use crate::CAUSES;

/// The external causes, by their place among the 61.
pub const EXTERNAL: Range<usize> = 49..60;
/// The causes the model covers.
pub const INTERNAL: usize = CAUSES - (EXTERNAL.end - EXTERNAL.start);
/// The grades, as levels from "never" (0) to "always" (14).
pub const LEVELS: usize = GRADES.len();

/// The questions about injuries.
const INJURY: [&str; 19] = [
    "i077o", "i079o", "i082o", "i083o", "i084o", "i085o", "i086o", "i087o", "i089o", "i090o",
    "i091o", "i092o", "i093o", "i094o", "i095o", "i096o", "i098o", "i099o", "i100o",
];

/// Whose grades of "never" and "always" make a cause impossible: sex, age, and whether the baby
/// was stillborn.
const DECIDING: [&str; 17] = [
    "i019a", "i019b", "i022a", "i022b", "i022c", "i022d", "i022e", "i022f", "i022g", "i022h",
    "i022i", "i022j", "i022k", "i022l", "i022m", "i022n", "i114o",
];

/// The place among the 61 of the model's cause `k`.
pub fn internal(k: usize) -> usize {
    if k < EXTERNAL.start {
        k
    } else {
        k + EXTERNAL.end - EXTERNAL.start
    }
}

/// What becomes of a death.
#[derive(Clone, Debug, PartialEq)]
pub enum Death {
    /// It cannot be used, and why.
    Out(&'static str),
    /// Shared among the external causes, once and for all.
    Injury(Vec<f64>),
    /// Its place in the model.
    Model(usize),
}

/// The deaths in the model.
pub struct Data {
    /// The causes that are possible for some death, as places among the model's 50.
    pub causes: Vec<usize>,
    /// For each death, which of `causes` are possible.
    pub open: Vec<u64>,
    /// For each death, its part of `levels` (and of `counts`, one row of causes for each).
    pub parts: Vec<Range<usize>>,
    /// A level, plus [`LEVELS`] where the count is of answers against the grade.
    pub levels: Vec<u8>,
    pub counts: Vec<u16>,
    /// The prior's strength.
    pub strength: f64,
}

impl Data {
    pub fn deaths(&self) -> usize {
        self.open.len()
    }
}

/// Sorts the deaths, and prepares those in the model.
pub fn prepare(
    table: &Probbase,
    answers: &[Answers],
    left_out: impl Fn(usize) -> Option<&'static str>,
) -> (Vec<Death>, Option<Data>) {
    let at = |name: &str| table.position(name).expect("a question of the probbase");
    let injury = INJURY.map(at);
    let rules = Impossible::new(table);
    let mut open = Vec::new();
    let mut inside: Vec<&Answers> = Vec::new();
    let deaths: Vec<Death> = answers
        .iter()
        .enumerate()
        .map(|(k, a)| {
            if let Some(why) = left_out(k) {
                return Death::Out(why);
            }
            if injury.iter().any(|&i| a[i] == Response::Yes) {
                let shares = split(table, &injury, a);
                return shares.map_or(Death::Out(RULED_OUT), Death::Injury);
            }
            let possible = rules.open(table, a);
            if possible == 0 {
                return Death::Out(RULED_OUT);
            }
            open.push(possible);
            inside.push(a);
            Death::Model(open.len() - 1)
        })
        .collect();
    if inside.is_empty() {
        return (deaths, None);
    }

    let used: Vec<usize> = (0..table.items.len())
        .filter(|i| !injury.contains(i))
        .filter(|&i| inside.iter().any(|a| a[i] != Response::Missing))
        .collect();
    let any = open.iter().fold(0, |all, o| all | o);
    let causes: Vec<usize> = (0..INTERNAL).filter(|k| any >> k & 1 == 1).collect();
    let level = |item: usize, cause: usize| {
        usize::from(NEVER - table.items[item].grades[COLUMNS.start + internal(cause)])
    };
    let mut data = Data {
        // Bit by bit in the order of `causes`.
        open: open
            .iter()
            .map(|o| {
                let bits = causes.iter().enumerate();
                bits.fold(0, |all, (b, k)| all | (o >> k & 1) << b)
            })
            .collect(),
        parts: Vec::with_capacity(inside.len()),
        levels: Vec::new(),
        counts: Vec::new(),
        strength: strength(inside.len(), &used, &level),
        causes,
    };
    let n = data.causes.len();
    let mut all = vec![0_u16; 2 * LEVELS * n];
    for a in inside {
        all.fill(0);
        for &i in used.iter().filter(|&&i| a[i] != Response::Missing) {
            let against = if a[i] == table.items[i].about {
                0
            } else {
                LEVELS
            };
            for (b, &k) in data.causes.iter().enumerate() {
                all[(level(i, k) + against) * n + b] += 1;
            }
        }
        let from = data.levels.len();
        for (l, row) in all.chunks(n).enumerate() {
            if row.iter().any(|c| *c > 0) {
                data.levels.push(l as u8);
                data.counts.extend_from_slice(row);
            }
        }
        data.parts.push(from..data.levels.len());
    }
    (deaths, Some(data))
}

pub const RULED_OUT: &str = "the answers rule out every cause";

/// How much the experts' values weigh against the data: 1.5 for each death, times the median over
/// the grades of how many judgements about the model's causes have each.
fn strength(deaths: usize, used: &[usize], level: &impl Fn(usize, usize) -> usize) -> f64 {
    let mut cells = [0_usize; LEVELS];
    for &i in used {
        (0..INTERNAL).for_each(|k| cells[level(i, k)] += 1);
    }
    cells.sort_unstable();
    let m = (3 * deaths / 2) * cells[LEVELS / 2];
    // Below 2 the prior would have no shape; no real file comes near it.
    m.max(2) as f64
}

/// InterVA's formula over the external causes, from the answers about injuries alone.
fn split(table: &Probbase, injury: &[usize], a: &Answers) -> Option<Vec<f64>> {
    let value = |g: u8| GRADES[usize::from(g)].1;
    let mut shares: Vec<f64> = EXTERNAL
        .map(|c| COLUMNS.start + c)
        .map(|c| {
            let said = injury.iter().filter(|&&i| a[i] == Response::Yes);
            said.fold(value(table.prior[c]), |p, &i| {
                p * value(table.items[i].grades[c])
            })
        })
        .collect();
    let total: f64 = shares.iter().sum();
    shares.iter_mut().for_each(|x| *x /= total);
    (total > 0.0).then_some(shares)
}

/// Which causes the person's sex, age and birth make impossible.
struct Impossible {
    /// (question, answer, causes it rules out)
    rules: Vec<(usize, Response, u64)>,
}

impl Impossible {
    fn new(table: &Probbase) -> Self {
        let at = |name: &str| table.position(name).expect("a question of the probbase");
        let which = |chosen: &dyn Fn(usize) -> bool| {
            (0..INTERNAL)
                .filter(|k| chosen(*k))
                .fold(0, |all, k| all | 1 << k)
        };
        let mut rules = Vec::new();
        for i in DECIDING.map(at) {
            let grade = |k| table.items[i].grades[COLUMNS.start + internal(k)];
            rules.push((i, Response::Yes, which(&|k| grade(k) == NEVER)));
            rules.push((i, Response::No, which(&|k| grade(k) == ALWAYS)));
        }
        let code = |k| table.codes[COLUMNS.start + internal(k)].as_str();
        for (question, answer, causes) in [
            // Neither pregnant nor recently pregnant.
            ("i310o", Response::Yes, "b_09"),
            // Born after at least 37 weeks: not prematurity; born earlier: not birth asphyxia.
            ("i367a", Response::Yes, "b_1001"),
            ("i367a", Response::No, "b_1002"),
        ] {
            rules.push((
                at(question),
                answer,
                which(&|k| code(k).starts_with(causes)),
            ));
        }
        Self { rules }
    }

    fn open(&self, table: &Probbase, a: &Answers) -> u64 {
        debug_assert!(
            DECIDING
                .iter()
                .all(|n| { table.items[table.position(n).unwrap()].about == Response::Yes })
        );
        let all = (1 << INTERNAL) - 1;
        let said = self.rules.iter().filter(|(i, answer, _)| a[*i] == *answer);
        said.fold(all, |open, (_, _, out)| open & !out)
    }
}

#[cfg(test)]
mod tests {
    use ava_core::Response::{Missing, No, Yes};
    use ava_data::{names, probbase};

    use super::*;

    fn death(yes: &[&str], no: &[&str]) -> Answers {
        let mut a = [Missing; 353];
        for (list, answer) in [(yes, Yes), (no, No)] {
            list.iter()
                .for_each(|n| a[probbase().position(n).unwrap()] = answer);
        }
        a
    }

    fn open(a: &Answers) -> Vec<&'static str> {
        let bits = Impossible::new(probbase()).open(probbase(), a);
        (0..INTERNAL)
            .filter(|k| bits >> k & 1 == 1)
            .map(|k| probbase().codes[COLUMNS.start + internal(k)].as_str())
            .collect()
    }

    #[test]
    fn the_external_causes_are_the_eleven() {
        let codes = &probbase().codes[COLUMNS];
        for (k, code) in codes.iter().enumerate() {
            assert_eq!(EXTERNAL.contains(&k), code.starts_with("b_12"), "{code}");
        }
        assert_eq!(INTERNAL, 50);
        assert_eq!(internal(49), 60);
        let table = probbase();
        for name in INJURY {
            assert_eq!(table.items[table.position(name).unwrap()].about, Yes);
        }
        for code in ["b_1001", "b_1002"] {
            let name = &names().iter().find(|c| c.code == code).unwrap().label;
            assert_eq!(
                name,
                if code == "b_1001" {
                    "Prematurity"
                } else {
                    "Birth asphyxia"
                }
            );
        }
        assert!(table.items[table.position("i310o").unwrap()].medical);
    }

    #[test]
    fn sex_age_and_birth_rule_causes_out() {
        let man = open(&death(&["i019a", "i022a"], &[]));
        assert!(
            man.iter()
                .all(|c| !c.starts_with("b_09") && !c.starts_with("b_10"))
        );
        assert!(man.contains(&"b_0101"));
        let woman = death(&["i019b", "i022c", "i022m"], &[]);
        assert!(open(&woman).contains(&"b_0904"));
        let not_pregnant = death(&["i019b", "i022c", "i022m", "i310o"], &[]);
        assert!(open(&not_pregnant).iter().all(|c| !c.starts_with("b_09")));
        let term = open(&death(&["i019b", "i022g", "i367a"], &[]));
        assert!(!term.contains(&"b_1001") && term.contains(&"b_1002"));
        let early = open(&death(&["i019b", "i022g"], &["i367a"]));
        assert!(early.contains(&"b_1001") && !early.contains(&"b_1002"));
    }

    #[test]
    fn an_injury_is_split_by_its_own_answers() {
        let table = probbase();
        let a = death(&["i019a", "i022b", "i077o", "i079o"], &["i083o"]);
        let b = death(&["i019b", "i022d", "i147o", "i077o", "i079o"], &[]);
        let (deaths, data) = prepare(table, &[a, b], |_| None);
        assert!(data.is_none());
        let [Death::Injury(p), Death::Injury(q)] = &deaths[..] else {
            panic!("{deaths:?}")
        };
        assert_eq!(p, q);
        assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        // By hand for a road traffic accident against an assault.
        let v = |name: &str, code: &str| {
            let c = table.codes.iter().position(|x| x == code).unwrap();
            let g = match name {
                "" => table.prior[c],
                _ => table.items[table.position(name).unwrap()].grades[c],
            };
            GRADES[usize::from(g)].1
        };
        let w = |code| v("", code) * v("i077o", code) * v("i079o", code);
        if w("b_1209") > 0.0 {
            assert!((p[0] / p[8] - w("b_1201") / w("b_1209")).abs() < 1e-9);
        }
        assert!(p[0] > 0.5);
    }

    /// The counts put together again give the answers.
    #[test]
    fn the_counts_are_the_answers() {
        let table = probbase();
        let a = death(&["i019a", "i022b", "i147o"], &["i153o", "i077o"]);
        let b = death(&["i019b", "i022g"], &["i147o", "i153o"]);
        let (deaths, data) = prepare(table, &[a, b, a], |k| (k == 2).then_some("test"));
        assert_eq!(deaths[2], Death::Out("test"));
        let data = data.unwrap();
        let n = data.causes.len();
        for (d, answers) in [(0, 4), (1, 4)] {
            let part = data.parts[d].clone();
            for c in 0..n {
                let total: u16 = part.clone().map(|k| data.counts[k * n + c]).sum();
                assert_eq!(total, answers);
            }
        }
        assert!(data.open.iter().all(|o| *o > 0 && *o < 1 << n));
    }
}
