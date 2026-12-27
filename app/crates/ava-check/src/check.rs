//! Applies the rules (concept note, section 1.5).

use std::collections::HashMap;
use std::sync::LazyLock;

use ava_core::{RecordSet, Response, VaRecord};
use ava_intake::Finding;
use rayon::prelude::*;

use crate::report;
use crate::rules::{Kind, Rule, indicators, rules};

#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error(transparent)]
    Records(#[from] ava_core::Error),
}

/// Why a question could not have been asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// The rule (its place in [`rules`]) fired.
    Rule(u16),
    /// The question that leads to this one was itself not asked.
    NotReached(u16),
}

impl Why {
    pub fn rule(self) -> &'static Rule {
        let (Why::Rule(r) | Why::NotReached(r)) = self;
        &rules()[usize::from(r)]
    }
}

/// An answer that became missing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Change {
    /// The death's place in the records.
    pub record: usize,
    /// The indicator's place in [`indicators`].
    pub indicator: usize,
    /// The answer it had: yes or no.
    pub was_yes: bool,
    pub why: Why,
    /// The WHO 2016 questionnaire rules the answer out too; if not, only InterVA-5 does.
    pub backed: bool,
}

/// The answers after the check.
#[derive(Debug)]
pub struct Checked {
    pub records: RecordSet,
    /// Every answer removed, by death and then by indicator.
    pub changes: Vec<Change>,
    /// Deaths no method can use, by their place in the records.
    pub no_sex: Vec<usize>,
    pub no_age: Vec<usize>,
    /// Not one answer about the illness.
    pub no_answers: Vec<usize>,
    /// Answers about the illness, but not one "yes" (DR-055).
    pub no_yes: Vec<usize>,
    /// Women with an abortion recorded and heavy bleeding, which in InterVA5's probbase rules
    /// abortion out as the cause. An item for consideration, kept as published, so the user is told (DR-030).
    pub bleeding: Vec<usize>,
    /// Report 2's part on the check.
    pub findings: Vec<Finding>,
}

impl Checked {
    /// The deaths left out, each once.
    pub fn left_out(&self) -> Vec<usize> {
        let mut all = [
            &self.no_sex[..],
            &self.no_age,
            &self.no_answers,
            &self.no_yes,
        ]
        .concat();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Why no method can use a death, if none can.
    pub fn why_left_out(&self, record: usize) -> Option<&'static str> {
        [
            (&self.no_sex, "the sex is not known"),
            (&self.no_age, "the age is not known"),
            (&self.no_answers, "no answer about the illness"),
            (&self.no_yes, "no “yes” to any question about the illness"),
        ]
        .into_iter()
        .find_map(|(list, why)| list.binary_search(&record).ok().map(|_| why))
    }
}

/// The rules, sorted into the steps that use them.
struct Steps {
    /// On the death's own sex or age group.
    facts: Vec<u16>,
    /// Follow-ups of an answer, each after the question that leads to it.
    follow_ups: Vec<u16>,
    /// On another answer.
    answers: Vec<u16>,
    male: usize,
    female: usize,
    /// The seven age groups, oldest first.
    ages: [usize; 7],
    /// Heavy bleeding after a delivery or an abortion, and the two answers that record an abortion.
    bleeding: usize,
    abortion: [usize; 2],
    /// Published for every woman, but used only where an abortion is recorded (DR-060, DR-062): “no”
    /// to dying during labour or delivery sets aside what is asked about a delivery.
    after_abortion: Vec<u16>,
    in_labour: usize,
}

fn steps() -> &'static Steps {
    static STEPS: LazyLock<Steps> = LazyLock::new(|| {
        let at = |name: &str| {
            let found = indicators().iter().position(|i| i.name == name);
            found.expect("an indicator")
        };
        let (male, female) = (at("i019a"), at("i019b"));
        let ages = ["a", "b", "c", "d", "e", "f", "g"].map(|g| at(&format!("i022{g}")));
        let mut steps = Steps {
            facts: Vec::new(),
            follow_ups: Vec::new(),
            answers: Vec::new(),
            male,
            female,
            ages,
            bleeding: at("i329o"),
            abortion: [at("i334o"), at("i336o")],
            after_abortion: Vec::new(),
            in_labour: at("i312o"),
        };
        let mut leads: HashMap<usize, usize> = HashMap::new();
        for (k, r) in rules().iter().enumerate() {
            let k = u16::try_from(k).expect("fewer rules than that");
            let on = r.triggers[0];
            if on == steps.in_labour && r.kind == Kind::DontAsk && !r.value {
                steps.after_abortion.push(k);
            } else if on == male || on == female || ages.contains(&on) {
                steps.facts.push(k);
            } else if r.kind == Kind::AskIf {
                steps.follow_ups.push(k);
                leads.insert(r.indicator, on);
            } else {
                steps.answers.push(k);
            }
        }
        let depth = |mut i: usize| {
            let mut n = 0;
            while let Some(&up) = leads.get(&i) {
                (i, n) = (up, n + 1);
            }
            n
        };
        steps
            .follow_ups
            .sort_by_key(|&k| depth(rules()[usize::from(k)].indicator));
        steps
    });
    &STEPS
}

const N: usize = 353;

/// What is known of one death while the rules run.
struct Death {
    answers: [Response; N],
    /// Its age group's place among the seven.
    group: Option<usize>,
    not_asked: [Option<Reason>; N],
}

#[derive(Clone, Copy)]
struct Reason {
    why: Why,
    /// The WHO 2016 questionnaire says so too.
    backed: bool,
}

impl Death {
    /// The reason is the first rule the questionnaire backs, or else the first rule.
    fn mark(&mut self, indicator: usize, why: Why) {
        let by_age = why.rule().backed;
        let backed = self.group.map_or(by_age == [true; 7], |g| by_age[g]);
        let had = &mut self.not_asked[indicator];
        if had.is_none_or(|h| backed && !h.backed) {
            *had = Some(Reason { why, backed });
        }
    }

    /// The answers that still stand.
    fn standing(&self) -> [Response; N] {
        std::array::from_fn(|i| match self.not_asked[i] {
            Some(_) => Response::Missing,
            None => self.answers[i],
        })
    }

    fn follow_ups(&mut self, answers: &[Response; N]) {
        for &k in &steps().follow_ups {
            let r = &rules()[usize::from(k)];
            let up = r.triggers[0];
            // Where the questionnaire asks the two questions separately, both answers stand (DR-063).
            if !self.group.map_or(r.backed == [true; 7], |g| r.backed[g]) {
                continue;
            }
            if answers[up] != Response::Missing && (answers[up] == Response::Yes) != r.value {
                self.mark(r.indicator, Why::Rule(k));
            }
            // InterVA-5's wider rules set an answer aside, but do not say its follow-ups were
            // never reached: "did the baby ever breathe?" is dropped for a baby who lived two
            // days, and "did it have a breathing problem?" stands.
            if self.not_asked[up].is_some_and(|x| x.backed) {
                self.mark(r.indicator, Why::NotReached(k));
            }
        }
    }
}

/// The one of `places` answered yes, if it is one.
fn the_one(answers: &[Response; N], places: &[usize]) -> Option<usize> {
    let mut yes = places
        .iter()
        .copied()
        .filter(|&p| answers[p] == Response::Yes);
    match (yes.next(), yes.next()) {
        (Some(p), None) => Some(p),
        _ => None,
    }
}

/// Which questions a death was not asked.
fn not_asked(answers: [Response; N]) -> Death {
    let s = steps();
    let sex = the_one(&answers, &[s.male, s.female]);
    let age = the_one(&answers, &s.ages);
    let mut death = Death {
        answers,
        group: age.and_then(|a| s.ages.iter().position(|x| *x == a)),
        not_asked: [None; N],
    };
    // 1. Who the person was. A rule on a sex or an age that is not known says nothing.
    for &k in &s.facts {
        let r = &rules()[usize::from(k)];
        let known = if s.ages.contains(&r.triggers[0]) {
            age
        } else {
            sex
        };
        if let Some(known) = known {
            let holds = r.triggers.contains(&known) == r.value;
            if holds == (r.kind == Kind::DontAsk) {
                death.mark(r.indicator, Why::Rule(k));
            }
        }
    }
    // 2. Follow-ups of a question answered the other way, or not asked.
    let standing = death.standing();
    death.follow_ups(&standing);
    // 3. Answers that rule out others, all read at once: of two that rule each other out, neither
    // stands. Then the follow-ups of what they ruled out.
    let standing = death.standing();
    for &k in &s.answers {
        let r = &rules()[usize::from(k)];
        let is = standing[r.triggers[0]];
        if is != Response::Missing && (is == Response::Yes) == r.value {
            death.mark(r.indicator, Why::Rule(k));
        }
    }
    // As published, on the answer as it was given: whether she died during labour or delivery is
    // itself not asked of a woman who was no longer pregnant.
    let abortion = s.abortion.iter().any(|&i| standing[i] == Response::Yes);
    if abortion && answers[s.in_labour] == Response::No {
        for &k in &s.after_abortion {
            death.mark(rules()[usize::from(k)].indicator, Why::Rule(k));
        }
    }
    death.follow_ups(&standing);
    death
}

/// Checks converted records. An indicator the records lack counts as missing.
pub fn check(records: &RecordSet) -> Result<Checked, CheckError> {
    let column: Vec<Option<usize>> = indicators()
        .iter()
        .map(|i| {
            let mut all = records.indicators().iter();
            all.position(|name| name.eq_ignore_ascii_case(&i.name))
        })
        .collect();
    let done: Vec<(Vec<Response>, Vec<Change>, [bool; 5])> = records
        .records()
        .par_iter()
        .enumerate()
        .map(|(record, r)| {
            let given = r.responses();
            let death = not_asked(std::array::from_fn(|i| {
                column[i].map_or(Response::Missing, |c| given[c])
            }));
            let mut out = given.to_vec();
            let mut changes = Vec::new();
            for (i, reason) in death.not_asked.iter().enumerate() {
                let (Some(Reason { why, backed }), Some(c)) = (*reason, column[i]) else {
                    continue;
                };
                if given[c] != Response::Missing {
                    out[c] = Response::Missing;
                    changes.push(Change {
                        record,
                        indicator: i,
                        was_yes: given[c] == Response::Yes,
                        why,
                        backed,
                    });
                }
            }
            let standing = death.standing();
            let illness = || {
                let all = indicators().iter().zip(&standing);
                all.filter(|(i, _)| i.medical).map(|(_, a)| *a)
            };
            let silent = illness().all(|a| a == Response::Missing);
            let no_yes = !silent && illness().all(|a| a != Response::Yes);
            let s = steps();
            let yes = |i: usize| standing[i] == Response::Yes;
            let bleeding = yes(s.bleeding) && s.abortion.into_iter().any(yes);
            let no_sex = the_one(&death.answers, &[s.male, s.female]).is_none();
            (
                out,
                changes,
                [no_sex, death.group.is_none(), silent, no_yes, bleeding],
            )
        })
        .collect();

    let mut lists: [Vec<usize>; 5] = Default::default();
    let mut out = Vec::with_capacity(done.len());
    let mut changes = Vec::new();
    for (k, ((responses, changed, flags), r)) in done.into_iter().zip(records.records()).enumerate()
    {
        for (list, flag) in lists.iter_mut().zip(flags) {
            if flag {
                list.push(k);
            }
        }
        out.push(VaRecord::new(r.id(), responses)?);
        changes.extend(changed);
    }
    let [no_sex, no_age, no_answers, no_yes, bleeding] = lists;
    let mut checked = Checked {
        records: RecordSet::new(records.indicators().to_vec(), out)?,
        changes,
        no_sex,
        no_age,
        no_answers,
        no_yes,
        bleeding,
        findings: Vec::new(),
    };
    checked.findings = report::findings(records, &checked);
    Ok(checked)
}
