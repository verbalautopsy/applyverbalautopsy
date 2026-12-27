//! The age at death, as closely as the file gives it.

use ava_intake::answers::Said;
use ava_intake::instrument::Instrument;

use crate::rules::{DAY, MONTH, Range, YEAR};

/// The oldest age AVA believes, in years.
const OLDEST: f64 = 130.0;

/// The age lies from `low` up to, but not including, `high`, in minutes. An age of 3 years is
/// from 3 to 4 years; an age known only as "adult" is from 12 years on. An age in days is taken
/// as exactly that long, so `low` is `high`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Age {
    pub low: f64,
    pub high: f64,
}

impl Age {
    fn whole(n: f64, unit: f64) -> Option<Age> {
        (n >= 0.0 && n * unit <= OLDEST * YEAR).then(|| Age {
            low: n.floor() * unit,
            high: (n.floor() + 1.0) * unit,
        })
    }

    fn days(n: f64) -> Option<Age> {
        (0.0..=OLDEST * YEAR / DAY).contains(&n).then_some(Age {
            low: n * DAY,
            high: n * DAY,
        })
    }

    /// The age from the dates, in days, and the completed years the form made of it. The form's
    /// years stand unless they are plainly of another age: 65 years to the day can be 23,741 or
    /// 23,742 days.
    fn from_dates(days: f64, years: Option<f64>) -> Option<Age> {
        let age = Age::days(days)?;
        if let Some(form) = years
            .filter(|y| *y >= 1.0)
            .and_then(|y| Age::whole(y, YEAR))
            && age.low >= form.low - 40.0 * DAY
            && age.low < form.high + 40.0 * DAY
        {
            return Some(form);
        }
        Some(age)
    }

    /// Whether the age is in a band: yes, no, or not known closely enough.
    pub fn within(&self, band: &Range) -> Option<bool> {
        if self.low == self.high {
            Some(self.low >= band.low && self.low < band.high)
        } else if self.low >= band.low && self.high <= band.high {
            Some(true)
        } else if self.high <= band.low || self.low >= band.high {
            Some(false)
        } else {
            None
        }
    }
}

/// Where the parts of the age are in a questionnaire.
#[allow(clippy::large_enum_variant, reason = "there is one for each file")]
pub enum Source {
    Who2016 {
        days: [Option<usize>; 2],
        years: Option<usize>,
        months: Option<usize>,
        /// Neonate's days and hours; child's days, months and years; adult's years. With the
        /// unit, and the place in `GROUPS`.
        entered: [(Option<usize>, f64, usize); 6],
        group: Option<usize>,
        /// `isNeonatal`, `isChild`, `isAdult`.
        is: [Option<usize>; 3],
    },
    Who2012 {
        years: Option<usize>,
        months: Option<usize>,
        days: Option<usize>,
    },
    None,
}

/// The place of newborns in `GROUPS`.
const NEWBORN: usize = 0;

/// The form's three age groups. A child is from 28 days to 11 years.
const GROUPS: [Age; 3] = [
    Age {
        low: 0.0,
        high: 28.0 * DAY,
    },
    Age {
        low: 28.0 * DAY,
        high: 12.0 * YEAR,
    },
    Age {
        low: 12.0 * YEAR,
        high: f64::INFINITY,
    },
];

/// The age group the respondent chose, or the one the form marked; its place in `GROUPS`.
fn stated(
    i: &Instrument,
    said: impl Fn(usize) -> Said,
    group: Option<usize>,
    is: &[Option<usize>; 3],
) -> Option<usize> {
    if let Some(f) = group
        && let Said::Codes(mask) = said(f)
    {
        let at = ["neonate", "child", "adult"].iter().position(|g| {
            let code = i.fields[f].codes.iter().position(|c| c == g);
            code.is_some_and(|b| mask == 1 << b)
        });
        if at.is_some() {
            return at;
        }
    }
    let marked = |g: &usize| is[*g].is_some_and(|f| matches!(said(f), Said::Number(v) if v == 1.0));
    let mut all = (0..3).filter(marked);
    all.next().filter(|_| all.next().is_none())
}

impl Source {
    pub fn of(i: &Instrument) -> Source {
        let f = |name: &str| i.field(name);
        match i.id {
            "who2016" => Source::Who2016 {
                days: [f("ageindays"), f("ageindaysneonate")],
                years: f("ageinyears"),
                months: f("ageinmonths"),
                entered: [
                    (f("age_neonate_days"), DAY, NEWBORN),
                    (f("age_neonate_hours"), 60.0, NEWBORN),
                    (f("age_child_days"), DAY, 1),
                    (f("age_child_months"), MONTH, 1),
                    (f("age_child_years"), YEAR, 1),
                    (f("age_adult"), YEAR, 2),
                ],
                group: f("age_group"),
                is: [f("isneonatal"), f("ischild"), f("isadult")],
            },
            "who2012" => Source::Who2012 {
                years: f("1a240"),
                months: f("1a250"),
                days: f("1a260"),
            },
            _ => Source::None,
        }
    }

    /// The questions it reads.
    pub fn fields(&self) -> Vec<usize> {
        match self {
            Source::Who2016 {
                days,
                years,
                months,
                entered,
                group,
                is,
            } => days
                .iter()
                .chain(is)
                .chain(entered.iter().map(|(f, _, _)| f))
                .chain([years, months, group])
                .flatten()
                .copied()
                .collect(),
            Source::Who2012 {
                years,
                months,
                days,
            } => [years, months, days]
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            Source::None => Vec::new(),
        }
    }

    /// The age from the dates if the form worked it out, else the age the respondent gave (the
    /// one for the stated age group first), else the age group.
    pub fn age(&self, i: &Instrument, said: impl Fn(usize) -> Said) -> Option<Age> {
        let number = |f: Option<usize>| match said(f?) {
            Said::Number(v) if v >= 0.0 => Some(v),
            _ => None,
        };
        match self {
            Source::Who2016 {
                days,
                years,
                months,
                entered,
                group,
                is,
            } => {
                let stated = stated(i, &said, *group, is);
                // Only a newborn's age can be 0. Elsewhere a zero fills a question not asked.
                let zero = stated.is_none_or(|g| g == NEWBORN);
                let above = |f: Option<usize>| number(f).filter(|n| *n > 0.0);

                if let Some(age) = days.iter().find_map(|d| {
                    let days = number(*d).filter(|n| *n > 0.0 || zero)?;
                    Age::from_dates(days, number(*years))
                }) {
                    return Some(age);
                }
                let given = |group: Option<usize>| {
                    entered.iter().find_map(|&(f, unit, g)| {
                        let n = above(f).filter(|_| group.is_none_or(|group| group == g))?;
                        if unit == DAY {
                            Age::days(n)
                        } else {
                            Age::whole(n, unit)
                        }
                    })
                };
                let is_zero = |f: Option<usize>| number(f) == Some(0.0);
                let zero_given = || {
                    if is_zero(entered[0].0) {
                        Age::days(0.0)
                    } else if is_zero(entered[1].0) {
                        Age::whole(0.0, 60.0)
                    } else {
                        None
                    }
                };
                // The answer for the stated group, then any other. Under a year, the form's own
                // months say more than its years.
                stated
                    .and_then(|g| given(Some(g)))
                    .or_else(|| zero_given().filter(|_| stated == Some(NEWBORN)))
                    .or_else(|| given(None))
                    .or_else(|| Age::whole(above(*years)?, YEAR))
                    .or_else(|| {
                        let months = above(*months).filter(|_| is_zero(*years))?;
                        Age::whole(months, MONTH)
                    })
                    .or_else(|| zero_given().filter(|_| zero))
                    .or_else(|| {
                        let unit = if is_zero(*months) { MONTH } else { YEAR };
                        Age::whole(0.0, unit).filter(|_| zero && is_zero(*years))
                    })
                    .or_else(|| stated.map(|g| GROUPS[g]))
            }
            Source::Who2012 {
                years,
                months,
                days,
            } => {
                // One age in three parts: years, then months, then days.
                let (y, m, d) = (number(*years), number(*months), number(*days));
                if let Some(y) = y.filter(|y| *y > 0.0) {
                    Age::whole(y, YEAR)
                } else if let Some(m) = m.filter(|m| *m > 0.0) {
                    Age::whole(m, MONTH)
                } else if let Some(d) = d {
                    Age::days(d)
                } else if m.is_some() {
                    Age::whole(0.0, MONTH)
                } else {
                    y.and_then(|y| Age::whole(y, YEAR))
                }
            }
            Source::None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;
    use crate::rules::{Atom, indicators, rules};
    use ava_intake::instrument::by_id;

    /// The age groups a death falls in, from the answers to some questions.
    fn groups(form: &str, answers: &[(&str, f64)]) -> String {
        let i = by_id(form).unwrap();
        let age = Source::of(i).age(i, |f| {
            answers
                .iter()
                .find(|(n, _)| i.field(n) == Some(f))
                .map_or(Said::Blank, |(_, v)| Said::Number(*v))
        });
        let mut out = String::new();
        for (group, band) in bands(form) {
            match age.map(|a| a.within(band)) {
                Some(Some(true)) => out.push_str(group),
                Some(Some(false)) => {}
                _ => out.push('?'),
            }
        }
        out
    }

    /// The questions about the age when the dates are not known.
    const ENTERED: [&str; 6] = [
        "age_neonate_days",
        "age_neonate_hours",
        "age_child_days",
        "age_child_months",
        "age_child_years",
        "age_adult",
    ];

    type Bands = Vec<(&'static str, Range)>;

    /// The age groups' bands, from the rules; read once for each questionnaire.
    fn bands(form: &str) -> &'static Bands {
        static READ: LazyLock<[Bands; 2]> =
            LazyLock::new(|| [read("who2016", "1.5.1"), read("who2012", "RC1")]);
        fn read(form: &str, version: &str) -> Bands {
            let r = rules(by_id(form).unwrap(), version).unwrap();
            let groups = indicators().iter().zip(&r.rules);
            groups
                .filter(|(name, _)| name.starts_with("i022") && **name <= "i022k")
                .map(
                    |(name, rule)| match rule.branches.last().unwrap().any[0][0] {
                        Atom::Age(band) => (&name[4..], band),
                        _ => panic!("{name}"),
                    },
                )
                .collect()
        }
        &READ[usize::from(form == "who2012")]
    }

    #[test]
    fn every_age_falls_in_one_group_and_newborns_in_one_more() {
        let days = |d: f64| groups("who2016", &[("ageindays", d)]);
        for (d, g) in [
            (0.0, "gh"),
            (1.0, "gi"),
            (2.0, "gj"),
            (6.0, "gj"),
            (7.0, "gk"),
            (27.0, "gk"),
            (28.0, "f"),
            (365.0, "f"),
            (366.0, "e"),
            (1826.0, "e"),
            (1827.0, "d"),
            (5478.0, "d"),
            (5479.0, "c"),
            (18262.0, "c"),
            (18263.0, "b"),
            (23741.0, "b"),
            (23742.0, "a"),
        ] {
            assert_eq!(days(d), g, "{d} days");
        }
        for d in 0..40_000 {
            let g = days(f64::from(d));
            assert_eq!(g.len(), if d < 28 { 2 } else { 1 }, "{d} days: {g}");
        }
    }

    #[test]
    fn the_age_entered_is_used_when_the_dates_are_not_known() {
        let a = |answers: &[(&str, f64)]| groups("who2016", answers);
        // F-160: 49 to 59 months are ages 1 to 4 years too.
        for (months, g) in [
            (1.0, "f"),
            (11.0, "f"),
            (12.0, "e"),
            (48.0, "e"),
            (49.0, "e"),
            (59.0, "e"),
            (60.0, "d"),
        ] {
            assert_eq!(a(&[("age_child_months", months)]), g, "{months} months");
        }
        assert_eq!(a(&[("age_child_years", 1.0)]), "e");
        assert_eq!(a(&[("age_child_days", 40.0)]), "f");
        assert_eq!(a(&[("age_neonate_days", 0.0)]), "gh");
        assert_eq!(a(&[("age_neonate_hours", 30.0)]), "gi");
        assert_eq!(a(&[("age_adult", 64.0)]), "b");
        assert_eq!(a(&[("age_adult", 65.0)]), "a");
        // The dates come first; an impossible age is not one.
        assert_eq!(a(&[("ageindays", 9000.0), ("age_adult", 70.0)]), "c");
        assert_eq!(a(&[("ageindays", -3.0), ("age_adult", 70.0)]), "a");
        assert_eq!(a(&[("age_adult", 700.0)]), "???????????");
        // On the birthday itself the form's completed years count.
        assert_eq!(a(&[("ageindays", 23741.0), ("ageinyears", 65.0)]), "a");
        assert_eq!(a(&[("ageindays", 9000.0), ("ageinyears", 65.0)]), "c");
        // The form's years stand only when the dates are within some weeks of them.
        assert_eq!(a(&[("ageindays", 330.0), ("ageinyears", 1.0)]), "e");
        assert_eq!(a(&[("ageindays", 200.0), ("ageinyears", 1.0)]), "f");
        // An adult of unknown age is not a child.
        assert_eq!(a(&[("isadult", 1.0)]), "????");
        assert_eq!(a(&[("isneonatal", 1.0)]), "g????");
    }

    #[test]
    fn a_zero_in_an_age_that_was_not_asked_is_no_age() {
        let a = |answers: &[(&str, f64)]| groups("who2016", answers);
        // Some files fill the ages of the other age groups with zeros.
        let zeros = |given: &str, value: f64, group: &str| {
            let mut all = vec![(group, 1.0)];
            for q in ENTERED {
                all.push((q, if q == given { value } else { 0.0 }));
            }
            a(&all)
        };
        assert_eq!(zeros("age_adult", 45.0, "isadult"), "c");
        assert_eq!(zeros("age_child_years", 3.0, "ischild"), "e");
        assert_eq!(zeros("age_child_months", 5.0, "ischild"), "f");
        assert_eq!(zeros("age_neonate_days", 9.0, "isneonatal"), "gk");
        // A newborn can be 0 days old; an adult whose age is not known cannot.
        assert_eq!(zeros("", 0.0, "isneonatal"), "gh");
        assert_eq!(zeros("", 0.0, "isadult"), "????");
        // Without the age group, an age above zero says which.
        assert_eq!(a(&[("age_neonate_days", 0.0), ("age_adult", 45.0)]), "c");
        assert_eq!(a(&[("age_neonate_days", 0.0), ("ageinyears", 45.0)]), "c");
        // The newborn's hours say more than 0 days.
        let hours = [("age_neonate_days", 0.0), ("age_neonate_hours", 5.0)];
        assert_eq!(a(&hours), "gh");
        // Nor do zeros from the dates make a newborn of an adult.
        assert_eq!(a(&[("ageindays", 0.0), ("isadult", 1.0)]), "????");
        assert_eq!(a(&[("ageindays", 0.0), ("isneonatal", 1.0)]), "gh");
        let old = [("ageinyears", 131.0), ("ageinmonths", 5.0)];
        assert_eq!(a(&old), "???????????");
        // The answer for the stated age group counts first.
        let two = [("age_child_years", 3.0), ("age_adult", 45.0)];
        assert_eq!(a(&[two[0], two[1], ("isadult", 1.0)]), "c");
        assert_eq!(a(&[two[0], two[1], ("ischild", 1.0)]), "e");
        let born = [("isneonatal", 1.0), ("age_neonate_days", 0.0)];
        assert_eq!(a(&[born[0], born[1], ("ageinyears", 45.0)]), "gh");
    }

    #[test]
    fn who_2012_gives_an_age_in_three_parts() {
        let a =
            |y: f64, m: f64, d: f64| groups("who2012", &[("1a240", y), ("1a250", m), ("1a260", d)]);
        assert_eq!(a(70.0, 3.0, 2.0), "a");
        assert_eq!(a(0.0, 3.0, 2.0), "f");
        assert_eq!(a(0.0, 0.0, 9.0), "gk");
        assert_eq!(groups("who2012", &[("1a240", 4.0)]), "e");
    }
}
