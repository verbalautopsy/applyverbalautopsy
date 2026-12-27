//! The rules and the indicators, from the shipped tables.

use std::collections::HashMap;
use std::sync::LazyLock;

const RULES: &str = include_str!("../../../data/check/rules.csv");
const PROBBASE: &str = include_str!("../../../data/interva5/probbase_v19.csv");

/// One of the 353 yes-or-no facts.
#[derive(Debug)]
pub struct Indicator {
    pub name: String,
    /// The probbase's own wording of it.
    pub question: String,
    /// About the illness, not about who the person was or how they lived (`samb` M).
    pub medical: bool,
    /// Says who the person was: the sex, or an age group. The conversion writes these; they are
    /// not answers of the interview, and are left out of what the user is told.
    pub identity: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The question is not asked when a trigger has the value.
    DontAsk,
    /// The question is asked only when a trigger has the value.
    AskIf,
}

/// Places are indices into [`indicators`].
#[derive(Debug)]
pub struct Rule {
    pub indicator: usize,
    pub kind: Kind,
    /// More than one only where any of several age groups will do.
    pub triggers: Vec<usize>,
    pub value: bool,
    /// The register entry, where AVA's rule is not the published one.
    pub change: String,
    /// The age groups (0 for 65 and over to 6 for newborns) in which the WHO 2016 questionnaire
    /// rules the answer out too.
    pub backed: [bool; 7],
}

/// The 353 indicators, in the probbase's order.
pub fn indicators() -> &'static [Indicator] {
    static ALL: LazyLock<Vec<Indicator>> = LazyLock::new(|| {
        table(PROBBASE, ["indic", "qdesc", "samb"])
            .into_iter()
            .filter(|[name, ..]| !name.is_empty())
            .map(|[name, question, samb]| Indicator {
                identity: ["i019", "i022"].contains(&&name.to_lowercase()[..4]),
                name: name.to_lowercase(),
                question,
                medical: samb == "M",
            })
            .collect()
    });
    &ALL
}

/// The rules, in the order in which they are named as a reason.
pub fn rules() -> &'static [Rule] {
    static ALL: LazyLock<Vec<Rule>> = LazyLock::new(|| {
        let places: HashMap<&str, usize> = indicators()
            .iter()
            .enumerate()
            .map(|(k, i)| (i.name.as_str(), k))
            .collect();
        let columns = [
            "indicator",
            "kind",
            "trigger",
            "value",
            "change",
            "backed_by_who_2016",
        ];
        table(RULES, columns)
            .into_iter()
            .map(|[indicator, kind, trigger, value, change, backed]| Rule {
                indicator: places[indicator.as_str()],
                kind: match kind.as_str() {
                    "dont_ask" => Kind::DontAsk,
                    "ask_if" | "neonate_only" => Kind::AskIf,
                    _ => panic!("data/check/rules.csv: no kind {kind}"),
                },
                triggers: trigger.split(' ').map(|t| places[t]).collect(),
                value: value == "Y",
                change,
                backed: groups(&backed),
            })
            .collect()
    });
    &ALL
}

/// The age groups named. "d-" and "d+" are the children and the adults among those aged 5 to 14,
/// whom the indicators do not tell apart: a rule that holds for one of them only is not counted
/// as the questionnaire's.
fn groups(backed: &str) -> [bool; 7] {
    let named: Vec<&str> = backed.split(' ').collect();
    ["a", "b", "c", "d", "e", "f", "g"].map(|g| match backed {
        "all" => true,
        "none" => false,
        _ if g == "d" => named.contains(&"d-") && named.contains(&"d+"),
        _ => named.contains(&g),
    })
}

/// The named columns of a shipped table.
fn table<const N: usize>(text: &str, names: [&str; N]) -> Vec<[String; N]> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let head = reader.headers().expect("a shipped table").clone();
    let at = names.map(|n| {
        head.iter()
            .position(|h| h.trim_start_matches('\u{feff}') == n)
            .expect("the table's columns")
    });
    reader
        .records()
        .map(|r| {
            let r = r.expect("a shipped table");
            at.map(|c| r[c].trim().to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Every rule cell of the probbase is in the table, but for the corrections in the register,
    /// and nothing else is.
    #[test]
    fn the_rules_are_the_probbases_and_the_registers() {
        type Cell = (String, String, String, bool);
        let mut published: BTreeSet<Cell> = BTreeSet::new();
        for (columns, kind) in [
            ((1..=8).map(|k| format!("dontask{k}")).collect(), "dont_ask"),
            (vec!["doaskif".to_owned()], "ask_if"),
            (vec!["nnonly".to_owned()], "neonate_only"),
        ] {
            for column in &columns {
                for [name, cell] in table(PROBBASE, ["indic", column.as_str()]) {
                    if !cell.is_empty() {
                        let (trigger, value) = cell.split_at(5);
                        let trigger = trigger.to_lowercase();
                        published.insert((name.to_lowercase(), kind.into(), trigger, value == "Y"));
                    }
                }
            }
        }
        assert_eq!(published.len(), 1317);
        let shipped: BTreeSet<Cell> = table(RULES, ["indicator", "kind", "trigger", "value"])
            .into_iter()
            .map(|[i, k, t, v]| (i, k, t, v == "Y"))
            .collect();
        assert_eq!(shipped.len(), 1316);
        assert_eq!(rules().len(), 1316);

        let text = |set: BTreeSet<&Cell>| -> Vec<String> {
            set.iter()
                .map(|(i, k, t, v)| format!("{i} {k} {t} {}", if *v { "Y" } else { "N" }))
                .collect()
        };
        let dropped = text(published.difference(&shipped).collect());
        let mut want: Vec<String> = [
            // The other four are kept where an abortion is recorded: DR-060.
            "i313o", "i314o", "i315o", "i316o", "i330o",
        ]
        .iter()
        .map(|i| format!("{i} dont_ask i312o N")) // DR-028
        .collect();
        want.push("i329o ask_if i325o Y".into()); // DR-061
        want.push("i336o ask_if i335o Y".into()); // DR-029
        want.sort();
        assert_eq!(dropped, want);
        let added = text(shipped.difference(&published).collect());
        assert_eq!(
            added,
            [
                "i022l ask_if i022c i022d Y", // DR-045
                "i309o dont_ask i310o Y",     // DR-048
                "i310o dont_ask i305o Y",     // DR-045
                "i310o dont_ask i306o Y",     // DR-045
                "i310o dont_ask i309o Y",     // DR-045
                "i336o ask_if i334o Y",       // DR-029
            ]
        );
    }

    #[test]
    fn the_indicators_are_the_conversions() {
        let ours: Vec<&str> = indicators().iter().map(|i| i.name.as_str()).collect();
        let i = ava_intake::instrument::by_id("interva5").unwrap();
        let theirs: Vec<&str> = i.fields.iter().map(|f| f.name).collect();
        assert_eq!(ours, theirs);
        assert_eq!(indicators().iter().filter(|i| i.medical).count(), 308);
        assert!(indicators().iter().all(|i| !i.question.is_empty()));
    }
}
