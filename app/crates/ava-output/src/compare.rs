//! The two methods beside each other, for the same deaths.

use std::io::Write;

use crate::causes::{Age, Causes, Group, Sex, Spread};
use crate::saved::{Source, problems};
use crate::write::WriteError;

/// A cause's share by each method.
#[derive(Clone, PartialEq, Debug)]
pub struct Pair {
    /// The cause's place in the cause list.
    pub cause: usize,
    pub label: String,
    pub interva: f64,
    pub insilico: f64,
    /// Of InSilicoVA's share. InterVA5 gives none.
    pub spread: Option<Spread>,
}

impl Pair {
    /// How much larger InSilicoVA's share is.
    pub fn difference(&self) -> f64 {
        self.insilico - self.interva
    }
}

/// Both methods' shares in a group, from the cause that is largest on average.
#[derive(Clone, PartialEq, Debug)]
pub struct Compared {
    pub group: Group,
    /// Deaths with a result from InterVA5 and from InSilicoVA.
    pub deaths: [usize; 2],
    pub shares: Vec<Pair>,
    /// InterVA5's share without a cause.
    pub undetermined: f64,
    /// Deaths with a result from both; those of them with the same most probable cause; and those
    /// that InterVA5 leaves undetermined.
    pub both: usize,
    pub same: usize,
    pub open: usize,
}

/// Compares two runs on the same deaths. `None` if a method has no death in the group, or the runs
/// are not of the same deaths.
pub fn compare(
    interva: &Causes,
    insilico: &Causes,
    group: Group,
    undetermined: bool,
) -> Option<Compared> {
    let runs = [interva, insilico];
    let [a, b] = runs.map(|c| c.result.records());
    if a.len() != b.len() || a.iter().zip(b).any(|(a, b)| a.id != b.id) {
        return None;
    }
    let one = interva.csmf(group, undetermined)?;
    let two = insilico.csmf(group, undetermined)?;
    let mut shares: Vec<Pair> = one
        .shares
        .iter()
        .filter_map(|s| {
            let other = two.shares.iter().find(|o| o.cause == s.cause)?;
            Some(Pair {
                cause: s.cause,
                label: s.label.clone(),
                interva: s.share,
                insilico: other.share,
                spread: other.spread,
            })
        })
        .collect();
    let size = |p: &Pair| p.interva + p.insilico;
    shares.sort_by(|a, b| size(b).total_cmp(&size(a)).then(a.cause.cmp(&b.cause)));

    let (mut both, mut same, mut open) = (0, 0, 0);
    for k in 0..a.len() {
        let [Some(x), Some(y)] = runs.map(|c| {
            let inside = c.who(k).is_some_and(|w| group.holds(w));
            c.result.records()[k].assignment().filter(|_| inside)
        }) else {
            continue;
        };
        both += 1;
        match (x.causes().first(), y.causes().first()) {
            (None, _) => open += 1,
            (Some(x), Some(y)) if x.cause == y.cause => same += 1,
            _ => {}
        }
    }
    Some(Compared {
        group,
        deaths: [one.deaths, two.deaths],
        shares,
        undetermined: one.undetermined.unwrap_or(0.0),
        both,
        same,
        open,
    })
}

/// Both methods' shares: every cause, for each of the groups in turn.
pub fn compared_csv(
    groups: &[Compared],
    interva: &Causes,
    insilico: &Causes,
    source: &Source,
    percent: bool,
    out: impl Write,
) -> Result<(), WriteError> {
    let mut w = csv::Writer::from_writer(out);
    w.write_record([
        "cause_code",
        "cause",
        "unit",
        "interva5_csmf",
        "insilicova_csmf",
        "insilicova_lower_95",
        "insilicova_upper_95",
        "insilicova_less_interva5",
        "interva5_deaths",
        "insilicova_deaths",
        "sex",
        "age_group",
        "interva5_version",
        "interva5_settings",
        "insilicova_version",
        "insilicova_settings",
        "program",
        "data_file",
        "data_sha256",
        "accepted_problems",
    ])?;
    let m = interva.result.metadata();
    let last = [
        m.algorithm_version().to_owned(),
        interva.settings(),
        insilico.result.metadata().algorithm_version().to_owned(),
        insilico.settings(),
        format!("{} {}", m.program(), m.program_version()),
        source.file.clone(),
        m.data_sha256().as_str().to_owned(),
        problems(source, insilico),
    ];
    let number = |x: f64| (if percent { 100.0 * x } else { x }).to_string();
    let unit = if percent { "percent" } else { "proportion" };
    for g in groups {
        let who = [
            g.deaths[0].to_string(),
            g.deaths[1].to_string(),
            g.group.sex.map_or("all", Sex::word).to_owned(),
            g.group.age.map_or("all", Age::word).to_owned(),
        ];
        let mut row = |code: &str, label: &str, numbers: [String; 5]| {
            let start = [code, label, unit].map(str::to_owned);
            w.write_record(start.iter().chain(&numbers).chain(&who).chain(&last))
        };
        for p in &g.shares {
            let code = interva.result.causes().get(p.cause).map_or("", |c| &c.code);
            let ends = p.spread.map(|s| [s.lower, s.upper].map(number));
            let [lower, upper] = ends.unwrap_or_default();
            row(
                code,
                &p.label,
                [
                    number(p.interva),
                    number(p.insilico),
                    lower,
                    upper,
                    number(p.difference()),
                ],
            )?;
        }
        let none = String::new;
        row(
            "undetermined",
            "Undetermined",
            [number(g.undetermined), none(), none(), none(), none()],
        )?;
    }
    w.flush()?;
    Ok(())
}
