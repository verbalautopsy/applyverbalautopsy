//! What a method said of the deaths, in one form for both methods, and the shares of the causes in
//! any group of them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use ava_core::numeric::exact_sum;
use ava_core::{CsmfEstimate, Outcome, RecordSet, Response, VaResult};
use ava_data::{CIRCUMSTANCES, PREGNANCY, probbase};
use ava_insilico::{Convergence, GroupDraws, Intervals};
use ava_interva::{Circumstances, Details, Pregnancy};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Method {
    InterVa5,
    InSilicoVa,
}

impl Method {
    pub const ALL: [Method; 2] = [Method::InterVa5, Method::InSilicoVa];

    pub fn name(self) -> &'static str {
        match self {
            Method::InterVa5 => ava_interva::ALGORITHM,
            Method::InSilicoVa => ava_insilico::ALGORITHM,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sex {
    Female,
    Male,
}

impl Sex {
    pub const ALL: [Sex; 2] = [Sex::Female, Sex::Male];

    pub fn word(self) -> &'static str {
        match self {
            Sex::Female => "female",
            Sex::Male => "male",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Age {
    Adult,
    Child,
    Neonate,
}

impl Age {
    pub const ALL: [Age; 3] = [Age::Adult, Age::Child, Age::Neonate];

    pub fn word(self) -> &'static str {
        match self {
            Age::Adult => "adult",
            Age::Child => "child",
            Age::Neonate => "neonate",
        }
    }

    pub fn meaning(self) -> &'static str {
        match self {
            Age::Adult => "15 years and older",
            Age::Child => "28 days to 14 years",
            Age::Neonate => "under 28 days",
        }
    }

    /// The age groups of the indicators that make it up.
    fn indicators(self) -> &'static [&'static str] {
        match self {
            Age::Adult => &["i022a", "i022b", "i022c"],
            Age::Child => &["i022d", "i022e", "i022f"],
            Age::Neonate => &["i022g"],
        }
    }
}

/// Some of the deaths: those of one sex, one age group, both, or all of them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Group {
    pub sex: Option<Sex>,
    pub age: Option<Age>,
}

impl Group {
    /// "All deaths", "All ages, female", "Adults (15 years and older), both sexes" and so on.
    pub fn title(self) -> String {
        let sex = match self.sex {
            None => "both sexes",
            Some(Sex::Female) => "female",
            Some(Sex::Male) => "male",
        };
        match (self.age, self.sex) {
            (None, None) => "All deaths".into(),
            (None, Some(_)) => format!("All ages, {sex}"),
            (Some(age), _) => {
                let name = match age {
                    Age::Adult => "Adults",
                    Age::Child => "Children",
                    Age::Neonate => "Neonates",
                };
                format!("{name} ({}), {sex}", age.meaning())
            }
        }
    }

    /// This group, then its women and its men.
    pub fn by_sex(self) -> [Group; 3] {
        [None, Some(Sex::Female), Some(Sex::Male)].map(|sex| Group { sex, ..self })
    }

    pub fn holds(self, who: Who) -> bool {
        self.sex.is_none_or(|s| s == who.sex) && self.age.is_none_or(|a| a == who.age)
    }
}

/// The sex and age group of a death.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Who {
    pub sex: Sex,
    pub age: Age,
}

/// How many kinds of [`Who`] there are.
pub const CELLS: usize = 6;

impl Who {
    /// Its place among all the kinds.
    pub fn cell(self) -> usize {
        self.sex as usize * Age::ALL.len() + self.age as usize
    }

    pub fn of_cell(cell: usize) -> Self {
        Self {
            sex: Sex::ALL[cell / Age::ALL.len()],
            age: Age::ALL[cell % Age::ALL.len()],
        }
    }
}

/// Who each death was, from the checked answers. `None` if they do not say.
pub fn who(records: &RecordSet) -> Vec<Option<Who>> {
    let table = probbase();
    let at = |name: &str| table.position(name).expect("an indicator of the probbase");
    let sexes = Sex::ALL.map(|s| {
        let name = match s {
            Sex::Female => "i019b",
            Sex::Male => "i019a",
        };
        (s, at(name))
    });
    let ages = Age::ALL.map(|a| {
        let places: Vec<usize> = a.indicators().iter().map(|n| at(n)).collect();
        (a, places)
    });
    let of = |answers: &ava_data::Answers| {
        let yes = |k: &usize| answers[*k] == Response::Yes;
        let sex = sexes.iter().find(|(_, k)| yes(k))?.0;
        let age = ages.iter().find(|(_, all)| all.iter().any(yes))?.0;
        Some(Who { sex, age })
    };
    table.answers(records).iter().map(of).collect()
}

/// What only InSilicoVA has to say.
#[derive(Clone, Debug)]
pub struct Sampled {
    pub groups: GroupDraws,
    pub convergence: Vec<Convergence>,
    pub iterations: usize,
    pub in_model: usize,
    pub injuries: usize,
    /// Whether the results can be used, as far as the run can tell.
    pub settled: bool,
    /// Whether the shares agree with the deaths' own causes.
    pub agrees: bool,
    /// The grades set halfway between their neighbours, and in what share of the kept iterations.
    pub held: Vec<(&'static str, f64)>,
    intervals: Intervals,
}

impl Sampled {
    /// With fewer deaths than this the shares can be far from the deaths' own causes in a sound run
    /// too: in 2 of 5 made-up files of 20 deaths, and in none of 100 (DR-058).
    pub fn few(&self) -> bool {
        self.in_model < 50
    }
}

impl Sampled {
    /// The grades that were set, not drawn, in most of the kept iterations: `E, D and C`.
    pub fn mostly_held(&self) -> Option<String> {
        let most = self.held.iter().filter(|h| h.1 > 0.5);
        let names: Vec<&str> = most.map(|h| h.0).collect();
        let (last, first) = names.split_last()?;
        Some(match first.is_empty() {
            true => (*last).to_owned(),
            false => format!("{} and {last}", first.join(", ")),
        })
    }
}

/// A group's shares, once asked for. `None` if it holds no death.
type Asked = Option<Arc<Csmf>>;

/// One method's results.
#[derive(Debug)]
pub struct Causes {
    pub method: Method,
    pub result: VaResult,
    /// Who each death with a result was.
    who: Vec<Option<Who>>,
    details: Vec<Option<Details>>,
    sampled: Option<Sampled>,
    /// The shares of the groups asked for so far. The window asks each time it draws.
    known: Mutex<HashMap<(Group, bool), Asked>>,
}

/// How sure a share is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spread {
    pub sd: f64,
    pub median: f64,
    pub lower: f64,
    pub upper: f64,
}

/// A cause's share of the deaths of a group.
#[derive(Clone, PartialEq, Debug)]
pub struct Share {
    /// The cause's place in the cause list.
    pub cause: usize,
    pub label: String,
    pub share: f64,
    pub spread: Option<Spread>,
}

/// The shares of the causes in a group, largest first.
#[derive(Clone, PartialEq, Debug)]
pub struct Csmf {
    pub method: Method,
    pub group: Group,
    pub deaths: usize,
    pub shares: Vec<Share>,
    /// `None` for a method that always names a cause.
    pub undetermined: Option<f64>,
}

impl Causes {
    /// `who` says who each of the records was.
    pub fn interva5(run: ava_interva::Run, who: &[Option<Who>]) -> Self {
        Self {
            method: Method::InterVa5,
            who: analysed(&run.result, who),
            result: run.result,
            details: run.details,
            sampled: None,
            known: Mutex::default(),
        }
    }

    pub fn insilicova(run: ava_insilico::Run, who: &[Option<Who>]) -> Self {
        let settled = run.converged();
        Self {
            method: Method::InSilicoVa,
            who: analysed(&run.result, who),
            details: vec![None; who.len()],
            result: run.result,
            sampled: Some(Sampled {
                settled,
                agrees: run.agrees,
                groups: run.groups,
                convergence: run.convergence,
                iterations: run.iterations,
                in_model: run.in_model,
                injuries: run.injuries,
                held: run.held,
                intervals: run.intervals,
            }),
            known: Mutex::default(),
        }
    }

    /// Deaths with a result.
    pub fn deaths(&self, group: Group) -> usize {
        let all = self.who.iter().flatten();
        all.filter(|w| group.holds(**w)).count()
    }

    pub fn who(&self, record: usize) -> Option<Who> {
        self.who[record]
    }

    pub fn details(&self, record: usize) -> Option<&Details> {
        self.details[record].as_ref()
    }

    pub fn sampled(&self) -> Option<&Sampled> {
        self.sampled.as_ref()
    }

    /// The 95% interval of a death's probability of a cause. `None` where the method works the
    /// probability out instead of sampling it: in InterVA5, for deaths from injury, and for
    /// external causes.
    pub fn interval(&self, record: usize, cause: usize) -> Option<[f64; 2]> {
        self.sampled.as_ref()?.intervals.of(record, cause)
    }

    /// What a reader must know of the run before they use its numbers.
    pub fn unsettled(&self) -> Option<&'static str> {
        let s = self.sampled.as_ref().filter(|s| s.in_model > 0)?;
        match (s.agrees, s.settled) {
            (false, _) if s.few() => Some(
                "InSilicoVA's CSMFs are far from the deaths' own causes, which can happen with so few deaths, see the log",
            ),
            (false, _) => Some(
                "InSilicoVA's CSMFs do not agree with the deaths' own causes, do not use these results",
            ),
            (true, false) => Some("InSilicoVA's results had not settled, see the log"),
            (true, true) => None,
        }
    }

    /// The label of a cause, by its place.
    pub fn label(&self, cause: usize) -> &str {
        self.result.causes().get(cause).map_or("", |c| &c.label)
    }

    /// The settings of the run, in words: "HIV low, malaria low".
    pub fn settings(&self) -> String {
        let m = self.result.metadata();
        let all = m.settings().iter().map(|(k, v)| format!("{k} {v}"));
        let seed = m.seed().map(|s| format!("seed {s}"));
        all.chain(seed).collect::<Vec<_>>().join(", ")
    }

    /// The share of each cause among the deaths of a group. `None` if it holds none.
    ///
    /// With `undetermined`, InterVA5's shares are its published ones: a death counts for the causes
    /// it is reported to have died of, and what is left over is undetermined. Without, they are the
    /// means of all the deaths' probabilities. InSilicoVA has only the second kind, with the
    /// model's own estimate for all the deaths together.
    pub fn csmf(&self, group: Group, undetermined: bool) -> Option<Arc<Csmf>> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let of = known.entry((group, undetermined));
        let make = || self.shares(group, undetermined).map(Arc::new);
        of.or_insert_with(make).clone()
    }

    fn shares(&self, group: Group, undetermined: bool) -> Option<Csmf> {
        let deaths = self.deaths(group);
        if deaths == 0 {
            return None;
        }
        let k = self.result.causes().len();
        let (shares, estimate) = match &self.sampled {
            // A group with every death in it is all the deaths, whatever its name.
            Some(_) if deaths == self.deaths(Group::default()) => {
                let all = self.result.csmf();
                (all.csmf().fractions().to_vec(), Some(all.clone()))
            }
            Some(s) => {
                let chosen = |cell| group.holds(Who::of_cell(cell));
                let (mean, all) = s.groups.csmf(chosen).ok()??;
                (mean, Some(all))
            }
            None => {
                let mut parts = vec![Vec::with_capacity(deaths); k];
                for (r, who) in self.result.records().iter().zip(&self.who) {
                    if !who.is_some_and(|w| group.holds(w)) {
                        continue;
                    }
                    if undetermined {
                        for c in r.assignment().into_iter().flat_map(|a| a.causes()) {
                            parts[c.cause].push(c.likelihood);
                        }
                    } else {
                        for (part, p) in parts.iter_mut().zip(r.probabilities().unwrap_or(&[])) {
                            part.push(*p);
                        }
                    }
                }
                let mean = |p: Vec<f64>| exact_sum(p) / deaths as f64;
                (parts.into_iter().map(mean).collect(), None)
            }
        };
        let left = (1.0 - exact_sum(shares.iter().copied())).max(0.0);
        let mut all: Vec<Share> = shares
            .iter()
            .enumerate()
            .map(|(cause, share)| Share {
                cause,
                label: self.label(cause).to_owned(),
                share: *share,
                spread: estimate.as_ref().and_then(|e| spread(e, cause)),
            })
            .collect();
        all.sort_by(|a, b| b.share.total_cmp(&a.share));
        Some(Csmf {
            method: self.method,
            group,
            deaths,
            shares: all,
            undetermined: self
                .sampled
                .is_none()
                .then_some(if left < 1e-12 { 0.0 } else { left }),
        })
    }

    /// The most probable causes of a death, at most three, with those under 1 percent left out.
    pub fn leading(&self, record: usize) -> Vec<(usize, f64)> {
        let result = &self.result.records()[record];
        let Some(p) = result.probabilities() else {
            return Vec::new();
        };
        let mut all: Vec<(usize, f64)> = p.iter().copied().enumerate().collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        // Where two causes tie, the one the method reports comes first.
        let top = result.assignment().and_then(|a| a.causes().first());
        if let Some(k) = top.and_then(|t| all.iter().position(|c| c.0 == t.cause)) {
            all[..=k].rotate_right(1);
        }
        all.truncate(3);
        all.retain(|c| c.1 >= 0.01);
        all
    }

    /// Why a death has no result.
    pub fn why_none(&self, record: usize) -> Option<&str> {
        match &self.result.records()[record].outcome {
            Outcome::NotAssigned { reason } => Some(reason),
            Outcome::Assigned { .. } => None,
        }
    }

    /// The pregnancy status InterVA5 gives, in words, and its probability.
    pub fn pregnancy(&self, record: usize) -> Option<(&str, Option<f64>)> {
        Some(match self.details(record)?.pregnancy {
            Pregnancy::NotApplicable => ("not applicable", None),
            Pregnancy::Indeterminate => ("indeterminate", None),
            Pregnancy::State(k, p) => (name(PREGNANCY.start + k), Some(p)),
        })
    }

    /// The circumstances InterVA5 gives, in words, and their probability.
    pub fn circumstances(&self, record: usize) -> Option<(&str, Option<f64>)> {
        Some(match self.details(record)?.circumstances {
            Circumstances::Multiple => ("multiple", None),
            Circumstances::One(k, p) => (name(CIRCUMSTANCES.start + k), Some(p)),
        })
    }

    /// The deaths with a result, by sex (rows: female, male) and age group (columns: adult, child,
    /// neonate).
    pub fn people(&self) -> [[usize; 3]; 2] {
        let mut n = [[0; 3]; 2];
        for w in self.who.iter().flatten() {
            n[w.sex as usize][w.age as usize] += 1;
        }
        n
    }
}

fn name(column: usize) -> &'static str {
    &ava_data::names()[column].label
}

fn analysed(result: &VaResult, who: &[Option<Who>]) -> Vec<Option<Who>> {
    let of = |(r, w): (&ava_core::RecordResult, &Option<Who>)| r.assignment().and(*w);
    result.records().iter().zip(who).map(of).collect()
}

/// Shares that no draw changes are worked out, not estimated: those of the external causes.
fn spread(e: &CsmfEstimate, cause: usize) -> Option<Spread> {
    if ava_insilico::EXTERNAL.contains(&cause) {
        return None;
    }
    let s = e.summary()?;
    Some(Spread {
        sd: s.sd()[cause],
        median: s.median()[cause],
        lower: s.lower()[cause],
        upper: s.upper()[cause],
    })
}
