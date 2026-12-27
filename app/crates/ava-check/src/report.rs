//! What the check tells the user, and the list of changes.

use std::collections::HashMap;
use std::io::Write;

use ava_core::{RecordSet, Response};
use ava_intake::{Finding, Level, good, plural, thousands};

use crate::check::{Change, Checked, Why};
use crate::rules::{Kind, indicators};

/// More contradictions than this share of the "yes" answers, and the user is asked to look.
const MANY: f64 = 0.03;
/// More deaths without an answer about the illness than this share, and the user is asked.
const SILENT: f64 = 0.05;

pub fn findings(before: &RecordSet, done: &Checked) -> Vec<Finding> {
    let told: Vec<&Change> = done.told().collect();
    let count = |backed: bool| {
        let same = |c: &&&Change| c.was_yes && c.backed == backed;
        told.iter().filter(same).count()
    };
    let (clash, wider) = (count(true), count(false));
    let no = told.iter().filter(|c| !c.was_yes).count();
    let names = |some: &[usize]| {
        let ids = some.iter().take(8);
        ids.map(|&r| before.records()[r].id().to_owned()).collect()
    };
    let mut out = Vec::new();

    if clash == 0 {
        out.push(good(
            "contradictions",
            "No answer contradicts another".into(),
        ));
    } else {
        let yes = before
            .records()
            .iter()
            .flat_map(|r| r.responses().iter().zip(before.indicators()))
            .filter(|(a, name)| {
                **a == Response::Yes && !name.starts_with("i019") && !name.starts_with("i022")
            })
            .count();
        let share = clash as f64 / yes as f64;
        let many = share > MANY;
        let worry = if many {
            format!(
                " That is {:.0}% of all “yes” answers, which is a lot. The file may have been put together or converted wrongly.",
                share * 100.0
            )
        } else {
            String::new()
        };
        out.push(Finding {
            rule: "contradictions",
            level: if many { Level::Ask } else { Level::Note },
            title: match clash {
                1 => "1 “yes” contradicts the rest of its interview".into(),
                n => format!("{} “yes” answers contradict the rest of their interviews", thousands(n)),
            },
            detail: format!("They answer questions these deaths could not have been asked, and now count as missing.{worry}"),
            examples: commonest(told.iter().filter(|c| c.was_yes && c.backed)), rows: Vec::new(),
        });
    }
    if wider > 0 {
        out.push(Finding {
            rule: "wider",
            level: Level::Note,
            title: format!("InterVA5's own rules remove {} more “yes” {}", thousands(wider), if wider == 1 { "answer" } else { "answers" }),
            detail: "The WHO questionnaire allows these answers, but InterVA5's published rules do not. AVA follows the published rules, and marks each one in the list of changes.".into(),
            examples: commonest(told.iter().filter(|c| c.was_yes && !c.backed)), rows: Vec::new(),
        });
    }
    if no > 0 {
        // The "no" to every other age group and sex, so that the report's counts add up.
        let also = match done.changes.len() - told.len() {
            0 => String::new(),
            n => format!(
                " So do {} about sex and age, which the list of changes leaves out.",
                thousands(n)
            ),
        };
        out.push(Finding {
            rule: "not-applicable",
            level: Level::Note,
            title: format!("{} “no” answers count as not asked", thousands(no)),
            detail: format!("They answer questions that do not apply to the death, or repeat what another answer already says.{also}"),
            examples: Vec::new(), rows: Vec::new(),
        });
    }
    if !done.no_answers.is_empty() {
        let n = done.no_answers.len();
        let many = n as f64 > SILENT * before.records().len() as f64;
        out.push(Finding {
            rule: "no-answers",
            level: if many { Level::Ask } else { Level::Note },
            title: format!(
                "{} no answers about the illness",
                if n == 1 {
                    "1 death has".to_owned()
                } else {
                    format!("{} deaths have", thousands(n))
                }
            ),
            detail:
                "They stay in the results without a cause, and do not count in the cause fractions."
                    .into(),
            examples: names(&done.no_answers),
            rows: Vec::new(),
        });
    }
    if !done.no_yes.is_empty() {
        let n = done.no_yes.len();
        out.push(Finding {
            rule: "no-yes",
            level: Level::Note,
            title: match n {
                1 => "1 death has no “yes” to any question about the illness".into(),
                n => format!(
                    "{} deaths have no “yes” to any question about the illness",
                    thousands(n)
                ),
            },
            detail: "Every answer left after the check is “no” or missing, so there is no sign of illness or injury to go on. The existing InterVA5 and InSilicoVA leave such deaths out, and AVA keeps their rule, although “no” to everything says something too. The deaths stay in the results without a cause, and do not count in the cause fractions.".into(),
            examples: names(&done.no_yes),
            rows: Vec::new(),
        });
    }
    if !done.bleeding.is_empty() {
        out.push(Finding {
            rule: "bleeding",
            level: Level::Note,
            title: match done.bleeding.len() {
                1 => "1 woman had an abortion that neither method can give as the cause".into(),
                n => format!(
                    "{} women had an abortion that neither method can give as the cause",
                    thousands(n)
                ),
            },
            detail: "The interview records an abortion, and heavy bleeding after it. InterVA5's table takes that bleeding for bleeding after a delivery, so it rules out abortion and ectopic pregnancy. Both methods use this table, and AVA keeps it as published, so read the causes of these deaths with care. There is nothing to correct in the file.".into(),
            examples: names(&done.bleeding),
            rows: Vec::new(),
        });
    }
    out.sort_by_key(|f| f.level);
    out
}

/// The three most frequent reasons, in words.
fn commonest<'a>(changes: impl Iterator<Item = &'a &'a Change>) -> Vec<String> {
    let mut n: HashMap<(usize, String), usize> = HashMap::new();
    for c in changes {
        *n.entry((c.indicator, reason(c.why))).or_default() += 1;
    }
    let mut all: Vec<_> = n.into_iter().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all.into_iter()
        .take(3)
        .map(|((i, why), n)| {
            format!(
                "“{}” ({}): {why}",
                indicators()[i].question,
                plural(n, "time", "times")
            )
        })
        .collect()
}

/// Why the question could not have been asked, in words.
pub fn reason(why: Why) -> String {
    let r = why.rule();
    let on = &indicators()[r.triggers[0]];
    let answer = if r.value { "yes" } else { "no" };
    let who = match on.name.as_str() {
        "i019a" => "men",
        "i019b" => "women",
        "i022a" => "people aged 65 and over",
        "i022b" => "people aged 50 to 64",
        "i022c" if r.triggers.len() > 1 => "women aged 12 to 19",
        "i022c" => "people aged 15 to 49",
        "i022d" => "children aged 5 to 14",
        "i022e" => "children aged 1 to 4",
        "i022f" => "infants aged 1 to 11 months",
        "i022g" => "babies under 28 days",
        _ => "",
    };
    match (why, r.kind) {
        (Why::NotReached(_), _) => format!("follows “{}”, which was not asked", on.question),
        (_, Kind::DontAsk) if !who.is_empty() => format!("not asked of {who}"),
        (_, Kind::AskIf) if !who.is_empty() => format!("asked only of {who}"),
        (_, Kind::DontAsk) => format!("not asked after “{answer}” to “{}”", on.question),
        (_, Kind::AskIf) => format!("asked only after “{answer}” to “{}”", on.question),
    }
}

impl Checked {
    /// The changes to answers of the interview; those to the sex and the age groups are left out.
    pub fn told(&self) -> impl Iterator<Item = &Change> {
        self.changes
            .iter()
            .filter(|c| !indicators()[c.indicator].identity)
    }
}

/// Writes the list of changes: one row for each answer removed.
pub fn write_changes(done: &Checked, out: impl Write) -> csv::Result<()> {
    let mut w = csv::Writer::from_writer(out);
    w.write_record([
        "ID",
        "indicator",
        "question",
        "answer removed",
        "why",
        "the questionnaire rules it out too",
    ])?;
    let yes_no = |yes: bool| if yes { "yes" } else { "no" };
    for c in done.told() {
        let i = &indicators()[c.indicator];
        w.write_record([
            done.records.records()[c.record].id(),
            &i.name,
            &i.question,
            yes_no(c.was_yes),
            &reason(c.why),
            yes_no(c.backed),
        ])?;
    }
    w.flush()?;
    Ok(())
}
