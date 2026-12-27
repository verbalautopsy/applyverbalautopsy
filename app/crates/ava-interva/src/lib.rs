//! InterVA5: Bayes' theorem for each death on its own, with the experts' judgements of the
//! probbase, and the rule that turns probabilities into reported causes.
//!
//! Concept note: `docs/concepts/interva/interva5.md`.

use std::ops::Range;

use ava_core::{
    Assignment, Csmf, CsmfEstimate, DataChecksum, RecordResult, RecordSet, ReportingRule, Response,
    RunMetadata, TIE_TOLERANCE, VaResult,
};
use ava_data::{
    Answers, CAUSES, CIRCUMSTANCES, COLUMNS, GRADES, PREGNANCY, Probbase, causes, probbase,
};
use rayon::prelude::*;

pub const ALGORITHM: &str = "InterVA5";
/// The probbase and AVA's corrections to it.
pub const VERSION: &str = "probbase v19, adjusted for AVA";

/// How common a disease is where the deaths happened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    High,
    Low,
    VeryLow,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::High, Level::Low, Level::VeryLow];

    pub fn word(self) -> &'static str {
        match self {
            Level::High => "high",
            Level::Low => "low",
            Level::VeryLow => "very low",
        }
    }

    /// The prior probability of HIV/AIDS, and of malaria.
    fn prior(self) -> f64 {
        match self {
            Level::High => 0.05,
            Level::Low => 0.005,
            Level::VeryLow => 1e-5,
        }
    }

    /// The prior probability of sickle cell disease, by the level of malaria.
    fn sickle_cell(self) -> f64 {
        match self {
            Level::High => 0.05,
            Level::Low | Level::VeryLow => 1e-5,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub hiv: Level,
    pub malaria: Level,
}

/// What InterVA5 says of a pregnancy.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pregnancy {
    /// Not a woman of 12 to 49.
    NotApplicable,
    /// No state has a probability of 0.1 or more.
    Indeterminate,
    /// The most probable state, and its probability.
    State(usize, f64),
}

/// The circumstances of a death.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Circumstances {
    /// None has a probability of one half or more.
    Multiple,
    /// The most probable, and its probability.
    One(usize, f64),
}

/// What InterVA5 says of a death besides its cause.
#[derive(Clone, PartialEq, Debug)]
pub struct Details {
    pub pregnancy: Pregnancy,
    pub circumstances: Circumstances,
    /// The answers left no cause possible.
    pub ruled_out: bool,
    /// A cause reported ties with another, so the order is the cause list's.
    pub tied: bool,
}

/// A run: the shared result, and the details of each death with a result.
#[derive(Debug)]
pub struct Run {
    pub result: VaResult,
    pub details: Vec<Option<Details>>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("no death can be analysed")]
    NoDeaths,
    #[error(transparent)]
    Core(#[from] ava_core::Error),
}

/// The probabilities of the 70 columns, each group adding up to 1, or to 0 where the answers rule
/// out all of it.
pub fn probabilities(table: &Probbase, settings: Settings, answers: &Answers) -> [f64; COLUMNS] {
    let logs = GRADES.map(|(_, p)| p.ln());
    score(table, &prior(table, settings), &logs, answers)
}

/// The logarithms of the prior.
fn prior(table: &Probbase, settings: Settings) -> [f64; COLUMNS] {
    let mut p = table.prior.map(|g| GRADES[usize::from(g)].1);
    for (code, value) in [
        ("b_0103", settings.hiv.prior()),
        ("b_0105", settings.malaria.prior()),
        ("b_0403", settings.malaria.sickle_cell()),
    ] {
        let at = table.codes.iter().position(|c| c == code);
        p[at.expect("a cause of the probbase")] = value;
    }
    p.map(f64::ln)
}

fn score(
    table: &Probbase,
    prior: &[f64; COLUMNS],
    logs: &[f64; GRADES.len()],
    answers: &Answers,
) -> [f64; COLUMNS] {
    let mut p = *prior;
    for (item, answer) in table.items.iter().zip(answers) {
        if *answer == item.about {
            for (p, g) in p.iter_mut().zip(&item.grades) {
                *p += logs[usize::from(*g)];
            }
        }
    }
    for group in [PREGNANCY, CAUSES, CIRCUMSTANCES] {
        let group = &mut p[group];
        let top = group.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if top == f64::NEG_INFINITY {
            group.fill(0.0);
            continue;
        }
        group.iter_mut().for_each(|x| *x = (*x - top).exp());
        let total: f64 = group.iter().sum();
        group.iter_mut().for_each(|x| *x /= total);
    }
    p
}

/// The first of the most probable, and its probability.
fn most_probable(p: &[f64]) -> (usize, f64) {
    let top = p.iter().copied().fold(0.0, f64::max);
    let first = p.iter().position(|x| *x >= top * (1.0 - TIE_TOLERANCE));
    first.map_or((0, 0.0), |k| (k, p[k]))
}

/// A "yes" says that this was a woman of reproductive age.
fn fertile(table: &Probbase, answers: &Answers) -> bool {
    let yes = |name| {
        let at = table.position(name);
        at.is_some_and(|k| answers[k] == Response::Yes)
    };
    yes("i019b") && ["i022l", "i022m", "i022n"].into_iter().any(yes)
}

fn details(
    table: &Probbase,
    answers: &Answers,
    p: &[f64; COLUMNS],
    reported: &Assignment,
) -> Details {
    let near = |a: f64, b: f64| a > 0.0 && (a - b).abs() <= TIE_TOLERANCE * a.max(b);
    let of = |group: Range<usize>| most_probable(&p[group]);
    let causes = &p[CAUSES];
    Details {
        pregnancy: match (fertile(table, answers), of(PREGNANCY)) {
            (false, _) => Pregnancy::NotApplicable,
            (true, (k, p)) if p >= 0.1 * (1.0 - TIE_TOLERANCE) => Pregnancy::State(k, p),
            _ => Pregnancy::Indeterminate,
        },
        circumstances: match of(CIRCUMSTANCES) {
            (k, p) if p >= 0.5 * (1.0 - TIE_TOLERANCE) => Circumstances::One(k, p),
            _ => Circumstances::Multiple,
        },
        ruled_out: causes.iter().all(|x| *x == 0.0),
        tied: reported.causes().iter().any(|r| {
            let same = |k: usize| k != r.cause && near(causes[k], causes[r.cause]);
            (0..causes.len()).any(same)
        }),
    }
}

/// Runs InterVA5 on checked records. `left_out` says why a death cannot be used, if it cannot.
pub fn run(
    records: &RecordSet,
    left_out: impl Fn(usize) -> Option<&'static str> + Sync,
    settings: Settings,
    data: DataChecksum,
) -> Result<Run, RunError> {
    let table = probbase();
    let (prior, logs) = (prior(table, settings), GRADES.map(|(_, p)| p.ln()));
    let answers = table.answers(records);
    let done: Vec<(RecordResult, Option<Details>)> = records
        .records()
        .par_iter()
        .zip(&answers)
        .enumerate()
        .map(|(k, (record, answers))| {
            if let Some(why) = left_out(k) {
                return Ok((RecordResult::not_assigned(record.id(), why), None));
            }
            let p = score(table, &prior, &logs, answers);
            let causes = &p[CAUSES];
            let reported = match causes.iter().any(|x| *x > 0.0) {
                true => ReportingRule::INTERVA.apply(causes)?,
                false => Assignment::indeterminate(),
            };
            let details = details(table, answers, &p, &reported);
            let all = (!details.ruled_out).then(|| causes.to_vec());
            let result = RecordResult::assigned(record.id(), all, reported);
            Ok((result, Some(details)))
        })
        .collect::<Result<_, ava_core::Error>>()?;
    let (results, details): (Vec<_>, Vec<_>) = done.into_iter().unzip();
    if details.iter().all(Option::is_none) {
        return Err(RunError::NoDeaths);
    }
    let csmf = Csmf::from_assignments(
        CAUSES.len(),
        results.iter().filter_map(RecordResult::assignment),
    )?;
    let metadata = RunMetadata::new(ALGORITHM, VERSION, data, None)?
        .with_setting("HIV", settings.hiv.word())?
        .with_setting("malaria", settings.malaria.word())?;
    Ok(Run {
        result: VaResult::new(
            metadata,
            causes().clone(),
            results,
            CsmfEstimate::point(csmf),
        )?,
        details,
    })
}

#[cfg(test)]
mod tests {
    use ava_core::VaRecord;

    use super::*;

    const LOW: Settings = Settings {
        hiv: Level::Low,
        malaria: Level::Low,
    };

    /// Deaths that answer yes to `yes` and no to `no`.
    fn deaths(of: &[(&[&str], &[&str])]) -> RecordSet {
        let names: Vec<String> = probbase().items.iter().map(|i| i.name.clone()).collect();
        let death = |(k, (yes, no)): (usize, &(&[&str], &[&str]))| {
            let answer = |n: &String| match () {
                () if yes.contains(&n.as_str()) => Response::Yes,
                () if no.contains(&n.as_str()) => Response::No,
                () => Response::Missing,
            };
            VaRecord::new(format!("d{k}"), names.iter().map(answer).collect()).unwrap()
        };
        RecordSet::new(names.clone(), of.iter().enumerate().map(death).collect()).unwrap()
    }

    fn go(of: &[(&[&str], &[&str])]) -> Run {
        let data = DataChecksum::new("0".repeat(64)).unwrap();
        run(&deaths(of), |_| None, LOW, data).unwrap()
    }

    /// Bayes' theorem by hand, multiplying plain numbers.
    #[test]
    fn the_probabilities_are_bayes_theorem() {
        let table = probbase();
        let answers = table.answers(&deaths(&[(&["i019b", "i022b", "i147o"], &["i098o"])]));
        let p = probabilities(table, LOW, &answers[0]);
        let grade = |g: u8| GRADES[usize::from(g)].1;
        for group in [PREGNANCY, CAUSES, CIRCUMSTANCES] {
            let mut by_hand: Vec<f64> = group
                .clone()
                .map(|c| {
                    let prior = match table.codes[c].as_str() {
                        "b_0103" | "b_0105" => 0.005,
                        "b_0403" => 1e-5,
                        _ => grade(table.prior[c]),
                    };
                    ["i019b", "i022b", "i147o"].iter().fold(prior, |p, name| {
                        p * grade(table.items[table.position(name).unwrap()].grades[c])
                    })
                })
                .collect();
            let total: f64 = by_hand.iter().sum();
            if total > 0.0 {
                by_hand.iter_mut().for_each(|x| *x /= total);
            }
            for (a, b) in p[group].iter().zip(&by_hand) {
                assert!((a - b).abs() < 1e-15, "{a} {b}");
            }
        }
    }

    /// A "no" says nothing, except where the probbase is about "no".
    #[test]
    fn a_no_counts_only_where_the_probbase_is_about_no() {
        let table = probbase();
        let about_no = table.items.iter().find(|i| i.about == Response::No);
        let about_no = about_no.unwrap().name.as_str();
        let all = table.answers(&deaths(&[
            (&["i019a", "i022a", "i147o"], &[]),
            (&["i019a", "i022a", "i147o"], &["i153o"]),
            (&["i019a", "i022a", "i147o", about_no], &[]),
            (&["i019a", "i022a", "i147o"], &[about_no]),
        ]));
        let p: Vec<_> = all.iter().map(|a| probabilities(table, LOW, a)).collect();
        assert_eq!(p[0], p[1]);
        assert_eq!(p[0], p[2]);
        assert_ne!(p[0], p[3]);
    }

    #[test]
    fn only_women_of_12_to_49_get_a_pregnancy_status() {
        let done = go(&[
            (&["i019a", "i022c", "i147o"], &["i019b", "i022m"]),
            (&["i019b", "i022a", "i147o"], &["i022l", "i022m", "i022n"]),
            (&["i019b", "i022c", "i022m", "i147o"], &[]),
        ]);
        let of = |k: usize| done.details[k].as_ref().unwrap().pregnancy;
        assert_eq!(of(0), Pregnancy::NotApplicable);
        assert_eq!(of(1), Pregnancy::NotApplicable);
        assert!(matches!(of(2), Pregnancy::State(0, p) if p > 0.5));
    }

    /// DR-042: an infant whose mother had complications late in the pregnancy, and with an answer
    /// that rules out malformation, still has causes open.
    #[test]
    fn an_infant_keeps_its_causes() {
        let table = probbase();
        let malformation = table.codes.iter().position(|c| c == "b_1006").unwrap();
        let (age, late) = ("i022f", "i368o");
        let open = |name: &str, c: usize| {
            table.items[table.position(name).unwrap()].grades[c] != ava_data::NEVER
        };
        let against = table.items.iter().find(|i| {
            i.about == Response::Yes
                && i.medical
                && !open(&i.name, malformation)
                && CAUSES.into_iter().any(|c| open(&i.name, c) && open(age, c))
        });
        let against = against.unwrap().name.as_str();
        let done = go(&[(&["i019a", age, late, against], &[])]);
        let details = done.details[0].as_ref().unwrap();
        assert!(!details.ruled_out);
        let p = done.result.records()[0].probabilities().unwrap();
        assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_death_with_every_cause_ruled_out_says_so() {
        // A newborn who died of a road accident, in an abortion: no cause is open to all three.
        let done = go(&[(&["i019b", "i022g", "i310o", "i335o", "i098o"], &[])]);
        let details = done.details[0].as_ref().unwrap();
        assert!(details.ruled_out);
        let r = &done.result.records()[0];
        assert!(r.probabilities().is_none());
        assert_eq!(r.assignment().unwrap().indeterminate_share(), 1.0);
        assert_eq!(done.result.csmf().csmf().indeterminate(), 1.0);
    }

    #[test]
    fn deaths_left_out_keep_their_place_and_do_not_count() {
        let data = DataChecksum::new("0".repeat(64)).unwrap();
        let records = deaths(&[(&["i019a", "i022a", "i147o"], &[]), (&["i019a"], &[])]);
        let out = |k: usize| (k == 1).then_some("no age");
        let done = run(&records, out, LOW, data.clone()).unwrap();
        assert_eq!(done.result.records().len(), 2);
        assert!(done.result.records()[1].assignment().is_none());
        let alone = go(&[(&["i019a", "i022a", "i147o"], &[])]);
        assert_eq!(done.result.csmf(), alone.result.csmf());
        assert!(matches!(
            run(&records, |_| Some("no"), LOW, data),
            Err(RunError::NoDeaths)
        ));
    }

    /// A woman of each age group: only those of 12 to 49 years get a pregnancy status.
    #[test]
    fn each_age_of_a_woman_who_could_have_been_pregnant_counts() {
        for (age, could) in [
            ("i022a", false),
            ("i022b", false),
            ("i022d", false),
            ("i022l", true),
            ("i022m", true),
            ("i022n", true),
        ] {
            let done = go(&[(&["i019b", age, "i147o"], &[])]);
            let status = done.details[0].as_ref().unwrap().pregnancy;
            assert_eq!(status != Pregnancy::NotApplicable, could, "{age}");
        }
    }

    /// The details of a death with these probabilities.
    fn details_of(causes: &[f64], circumstances: &[f64]) -> Details {
        let table = probbase();
        let mut p = [0.0; COLUMNS];
        p[CAUSES][..causes.len()].copy_from_slice(causes);
        p[CIRCUMSTANCES][..circumstances.len()].copy_from_slice(circumstances);
        let reported = ReportingRule::INTERVA.apply(&p[CAUSES]).unwrap();
        let answers = table.answers(&deaths(&[(&["i019a"], &[])]));
        details(table, &answers[0], &p, &reported)
    }

    #[test]
    fn a_circumstance_needs_half_the_probability() {
        let of = |p: &[f64]| details_of(&[1.0], p).circumstances;
        assert_eq!(of(&[0.2, 0.45, 0.35]), Circumstances::Multiple);
        assert_eq!(of(&[0.2, 0.5, 0.3]), Circumstances::One(1, 0.5));
    }

    #[test]
    fn a_tie_is_told_only_for_a_cause_that_is_reported() {
        assert!(details_of(&[0.45, 0.45, 0.1], &[]).tied);
        assert!(!details_of(&[0.5, 0.4, 0.1], &[]).tied);
        // The two that tie are too small to be reported.
        assert!(!details_of(&[0.8, 0.1, 0.1], &[]).tied);
    }
}
