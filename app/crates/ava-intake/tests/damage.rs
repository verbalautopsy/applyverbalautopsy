//! Sound files damaged on purpose, to test the identification and the structure report.
//!
//! Every damage is made many times with different choices. The cut-offs in `identify.rs` and
//! `examine.rs` were set on the odd-numbered files; the even-numbered ones check them. Set
//! `AVA_SHOW=1` to print the counts.

use std::collections::BTreeMap;

use ava_intake::instrument::{self, Kind};
use ava_intake::{Corrections, Level, Report, Sure, examine, read_bytes};

/// Small, fixed and seeded: the same files every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, p: f64) -> bool {
        (self.next() % 1_000_000) as f64 / 1e6 < p
    }
}

#[derive(Clone)]
struct File {
    head: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl File {
    fn text(&self, separator: char) -> String {
        let line = |cells: &[String]| -> String {
            let quoted: Vec<String> = cells
                .iter()
                .map(|c| {
                    if c.contains([separator, '"', '\n']) {
                        format!("\"{}\"", c.replace('"', "\"\""))
                    } else {
                        c.clone()
                    }
                })
                .collect();
            quoted.join(&separator.to_string()) + "\n"
        };
        std::iter::once(&self.head)
            .chain(&self.rows)
            .map(|r| line(r))
            .collect()
    }
}

/// Lengths of time that some versions of WHO 2016 save in months, and others in days.
const LENGTHS: [&str; 5] = ["Id10232", "Id10248", "Id10250", "Id10262", "Id10266"];

/// A plausible file for a version of a questionnaire: sensible answers, some skipped.
fn sound(id: &str, version: &str, n: usize, dice: &mut Dice) -> File {
    let i = instrument::by_id(id).unwrap();
    let v = i.versions.iter().position(|x| *x == version).unwrap();
    let mut fields: Vec<usize> = (0..i.fields.len())
        .filter(|&f| i.fields[f].versions & (1 << v) != 0)
        .collect();
    let prefix = if id.starts_with("who20") && id != "who2012" {
        "consented-g-"
    } else {
        ""
    };
    let mut head: Vec<String> = Vec::new();
    if i.field("id").is_none() {
        head.push(
            if prefix.is_empty() {
                "ID"
            } else {
                "meta-instanceID"
            }
            .to_owned(),
        );
    }
    fields.sort_unstable();
    head.extend(
        fields
            .iter()
            .map(|&f| format!("{prefix}{}", i.fields[f].name)),
    );
    let yes: Vec<f64> = fields
        .iter()
        .map(|_| 0.02 + 0.4 * dice.below(100) as f64 / 100.0)
        .collect();
    let rows = (0..n)
        .map(|r| {
            let mut row = vec![format!("uuid:{r:05}-{:x}", dice.next())];
            let days = dice.below(30000);
            for (k, &f) in fields.iter().enumerate() {
                let field = &i.fields[f];
                let must = i.sex.contains(&f) || i.ages.contains(&f) || i.consent == Some(f);
                let value = if i.consent == Some(f) {
                    "yes".into()
                } else if !must && dice.chance(0.45) {
                    String::new()
                } else if field.name == "ageInDays" {
                    days.to_string()
                } else if field.name == "ageInYears" {
                    (days * 100 / 36525).to_string()
                } else if field.name.starts_with("is") {
                    dice.below(2).to_string()
                } else if field.codes.contains(&"y") {
                    if dice.chance(yes[k]) { "y" } else { "n" }.into()
                } else if field.is_yes_no() {
                    if dice.chance(yes[k]) {
                        "yes"
                    } else if dice.chance(0.9) {
                        "no"
                    } else {
                        "dk"
                    }
                    .into()
                } else if !field.codes.is_empty() {
                    let last = if must { 2 } else { field.codes.len() };
                    field.codes[dice.below(last.min(field.codes.len()))].into()
                } else if LENGTHS.iter().any(|l| field.name.starts_with(l)) {
                    // Whole months in 1.5 and 1.5.1, days in the others. The parts are left out:
                    // drawn apart from the total, they would not agree with it.
                    let months = dice.below(12) + 1;
                    match version {
                        _ if field.name.contains('_') => String::new(),
                        "1.5" | "1.5.1" => months.to_string(),
                        _ => (30 * months).to_string(),
                    }
                } else if field.kind == Kind::Number {
                    dice.below(90).to_string()
                } else {
                    format!("text {}", dice.below(50))
                };
                row.push(value);
            }
            // One sex and one age group, whatever the kind of file.
            for group in &i.one_of {
                let chosen = dice.below(group.len());
                for (k, f) in group.iter().enumerate() {
                    if let Some(at) = fields.iter().position(|x| x == f) {
                        row[at + 1] = i.fields[*f].codes[usize::from(k != chosen)].into();
                    }
                }
            }
            row
        })
        .collect();
    File { head, rows }
}

/// What a damaged file should lead to.
enum Want {
    /// Harmless: the right questionnaire, for sure.
    Sound,
    /// The right questionnaire (or an honest doubt), and this rule raised for the user.
    Raised(&'static [&'static str]),
    /// The questionnaire may be doubted, but no other named for sure.
    NotWrong,
}

type Damage = (&'static str, fn(&mut File, &mut Dice) -> Option<char>, Want);

fn damages() -> Vec<Damage> {
    use Want::{NotWrong, Raised, Sound};
    fn pick(f: &File, dice: &mut Dice) -> usize {
        1 + dice.below(f.head.len() - 1)
    }
    vec![
        ("nothing", |_, _| None, Sound),
        ("semicolons", |_, _| Some(';'), Sound),
        ("tabs", |_, _| Some('\t'), Sound),
        (
            "no groups",
            |f, _| {
                for h in &mut f.head {
                    *h = h.rsplit('-').next().unwrap().into();
                }
                None
            },
            Sound,
        ),
        (
            "R's dots",
            |f, _| {
                for h in &mut f.head {
                    *h = h.replace('-', ".");
                    if h.starts_with(|c: char| c.is_ascii_digit()) {
                        h.insert(0, 'X');
                    }
                }
                None
            },
            Sound,
        ),
        (
            "capitals",
            |f, _| {
                for h in &mut f.head {
                    *h = h.to_uppercase();
                }
                None
            },
            Sound,
        ),
        (
            "columns reordered",
            |f, d| {
                for i in (2..f.head.len()).rev() {
                    let j = 1 + d.below(i);
                    f.head.swap(i, j);
                    for r in &mut f.rows {
                        r.swap(i, j);
                    }
                }
                None
            },
            Sound,
        ),
        (
            "title rows",
            |f, _| {
                let w = f.head.len();
                let head = std::mem::replace(&mut f.head, vec![String::new(); w]);
                f.head[0] = "Verbal autopsy, all districts".into();
                f.rows.insert(0, head);
                None
            },
            Sound,
        ),
        (
            "Yes and No in capitals",
            |f, _| {
                each(f, |v| match v {
                    "yes" => "Yes".into(),
                    "no" => "No".into(),
                    "dk" => "Doesn't know".into(),
                    _ => v.into(),
                });
                None
            },
            Sound,
        ),
        (
            "1, 0 and 9",
            |f, _| {
                each(f, |v| match v {
                    "yes" => "1".into(),
                    "no" => "0".into(),
                    "dk" => "9".into(),
                    _ => v.into(),
                });
                None
            },
            Sound,
        ),
        (
            "1 and 2",
            |f, _| {
                each(f, |v| match v {
                    "yes" | "y" => "1".into(),
                    "no" | "n" => "2".into(),
                    _ => v.into(),
                });
                None
            },
            Raised(&["strange"]),
        ),
        (
            "six columns renamed",
            |f, d| {
                for _ in 0..6 {
                    let c = pick(f, d);
                    f.head[c] = format!("v{c}");
                }
                None
            },
            NotWrong,
        ),
        (
            "five names with a word added",
            |f, d| {
                for _ in 0..5 {
                    let c = pick(f, d);
                    f.head[c] = format!("{}_new", f.head[c]);
                }
                None
            },
            NotWrong,
        ),
        (
            "a tenth of the columns lost",
            |f, d| {
                lose(f, d, 0.1);
                None
            },
            NotWrong,
        ),
        (
            "half the columns lost",
            |f, d| {
                lose(f, d, 0.5);
                None
            },
            Raised(&["missing"]),
        ),
        (
            "a column name lost",
            |f, d| {
                let c = 2 + d.below(f.head.len() / 2);
                f.head.remove(c);
                f.head.push("extra".into());
                None
            },
            Raised(&["shifted"]),
        ),
        (
            "a column of answers lost",
            |f, d| {
                let c = 2 + d.below(f.head.len() / 2);
                for r in &mut f.rows {
                    r.remove(c);
                    r.push(String::new());
                }
                None
            },
            Raised(&["shifted"]),
        ),
        (
            "some rows out of line",
            |f, d| {
                for r in &mut f.rows {
                    if d.chance(0.1) {
                        let c = 2 + d.below(20);
                        r.insert(c, "x".into());
                        r.pop();
                    }
                }
                f.rows[0].insert(2, "x".into());
                f.rows[0].pop();
                None
            },
            Raised(&["shifted-rows"]),
        ),
        (
            "some rows with a stray comma",
            |f, d| {
                for r in &mut f.rows {
                    if d.chance(0.1) {
                        let c = 2 + d.below(20);
                        r.insert(c, "x".into());
                    }
                }
                f.rows[0].push("x".into());
                None
            },
            Raised(&["uneven"]),
        ),
        (
            "answers scrambled",
            |f, d| {
                for r in &mut f.rows {
                    for c in (2..r.len()).rev() {
                        let j = 1 + d.below(c);
                        r.swap(c, j);
                    }
                }
                None
            },
            Raised(&["strange", "shifted", "sex-age"]),
        ),
        (
            "interviews repeated",
            |f, _| {
                let r = f.rows[3].clone();
                f.rows.push(r);
                None
            },
            Raised(&["id", "repeated-row"]),
        ),
        (
            "interviews without answers",
            |f, _| {
                for r in f.rows.iter_mut().take(12) {
                    for v in r.iter_mut().skip(1) {
                        if ["yes", "no", "y", "n"].contains(&v.as_str()) {
                            v.clear();
                        }
                    }
                }
                None
            },
            Raised(&["unanswered"]),
        ),
        (
            "every answer the same",
            |f, _| {
                each(f, |v| match v {
                    "no" | "dk" => "yes".into(),
                    "n" => "y".into(),
                    _ => v.into(),
                });
                None
            },
            Raised(&["constant"]),
        ),
    ]
}

fn each(f: &mut File, change: impl Fn(&str) -> String) {
    for r in &mut f.rows {
        for v in r.iter_mut().skip(1) {
            *v = change(v);
        }
    }
}

fn lose(f: &mut File, dice: &mut Dice, share: f64) {
    let keep: Vec<bool> = (0..f.head.len())
        .map(|c| c == 0 || !dice.chance(share))
        .collect();
    let cut = |r: &mut Vec<String>| {
        let mut k = keep.iter();
        r.retain(|_| *k.next().unwrap());
    };
    cut(&mut f.head);
    f.rows.iter_mut().for_each(cut);
}

const KINDS: [(&str, &str); 7] = [
    ("who2016", "1.4.1"),
    ("who2016", "1.5.1"),
    ("who2016", "1.5.3"),
    ("who2012", "RC1"),
    ("interva5", "19"),
    ("who2022", "1.1"),
    ("who2014", "2015-02-10"),
];

fn raised(r: &Report, rules: &[&str]) -> bool {
    r.findings
        .iter()
        .any(|f| f.level <= Level::Ask && rules.contains(&f.rule))
}

#[test]
fn damaged_files_are_never_misread_with_confidence() {
    let mut tally: BTreeMap<(&str, &str, bool), [usize; 4]> = BTreeMap::new();
    let mut wrong = Vec::new();
    // `AVA_FIRST=<number>` makes other files, never seen when the rules were written.
    let first = std::env::var("AVA_FIRST").map_or(0, |v| v.parse::<u64>().unwrap());
    for (what, damage, want) in damages() {
        for (id, version) in KINDS {
            for seed in first..first + 6 {
                let mut dice = Dice(seed * 7919 + what.len() as u64 * 104_729 + id.len() as u64);
                let mut file = sound(id, version, 40, &mut dice);
                let separator = damage(&mut file, &mut dice).unwrap_or(',');
                let sheet = read_bytes(what, file.text(separator).as_bytes()).unwrap();
                let r = examine(&sheet, &Corrections::default());
                let best = r.verdict.candidates.first();
                let right = best.is_some_and(|c| {
                    c.instrument.id == id
                        && c.versions
                            .iter()
                            .any(|&v| c.instrument.versions[v] == version)
                });
                let sure = r.verdict.sure == Sure::Sure;
                let row = tally.entry((what, id, seed % 2 == 0)).or_default();
                row[0] += 1;
                row[1] += usize::from(right);
                row[2] += usize::from(sure && !right);
                let ok = match &want {
                    Want::Sound => right && sure,
                    // AVA never analyses WHO 2014, so what is odd in it is not listed. In InterVA5's own
                    // coding every answer is "y" or "n": answers that moved after the age groups
                    // cannot be seen here, only by the data check's logic (step 4).
                    Want::Raised(_)
                        if id == "who2014"
                            || (id == "interva5"
                                && [
                                    "a column name lost",
                                    "a column of answers lost",
                                    "some rows out of line",
                                ]
                                .contains(&what)) =>
                    {
                        right || !sure
                    }
                    Want::Raised(rules) => !(sure && !right) && raised(&r, rules),
                    Want::NotWrong => !(sure && !right),
                };
                row[3] += usize::from(ok);
                if !ok {
                    wrong.push(format!(
                        "{what} | {id} {version} | {seed} | {:?} {} | {:?}",
                        r.verdict.sure,
                        best.map_or("-".into(), |c| format!("{} fit {:.2}", c.title(), c.fit)),
                        r.findings
                            .iter()
                            .filter(|f| f.level <= Level::Ask)
                            .map(|f| f.rule)
                            .collect::<Vec<_>>()
                    ));
                }
            }
        }
    }
    if std::env::var_os("AVA_SHOW").is_some() {
        for held_out in [false, true] {
            let sum =
                tally
                    .iter()
                    .filter(|(k, _)| k.2 == held_out)
                    .fold([0; 4], |mut a, (_, t)| {
                        a.iter_mut().zip(t).for_each(|(a, t)| *a += t);
                        a
                    });
            println!(
                "held out {held_out}: {} files, right {}, wrong and sure {}, as wanted {}",
                sum[0], sum[1], sum[2], sum[3]
            );
        }
    }
    assert!(
        wrong.is_empty(),
        "{} files:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn two_questionnaires_in_one_file_are_noticed() {
    let mut dice = Dice(5);
    let (a, b) = (
        sound("who2016", "1.5.1", 30, &mut dice),
        sound("who2022", "1.1", 20, &mut dice),
    );
    let mut head = a.head.clone();
    head.extend(b.head.iter().filter(|h| !a.head.contains(h)).cloned());
    let place = |f: &File| -> Vec<Vec<String>> {
        f.rows
            .iter()
            .map(|r| {
                head.iter()
                    .map(|h| {
                        f.head
                            .iter()
                            .position(|x| x == h)
                            .map_or(String::new(), |c| r[c].clone())
                    })
                    .collect()
            })
            .collect()
    };
    let rows = [place(&a), place(&b)].concat();
    let text = File {
        head: head.clone(),
        rows,
    }
    .text(',');
    let r = examine(
        &read_bytes("f", text.as_bytes()).unwrap(),
        &Corrections::default(),
    );
    assert!(raised(&r, &["mixed"]), "{:#?}", r.findings);
}

#[test]
fn the_users_corrections_are_followed() {
    let mut dice = Dice(9);
    let mut f = sound("who2016", "1.5.1", 30, &mut dice);
    let sex = f.head.iter().position(|h| h.ends_with("Id10019")).unwrap();
    f.head[sex] = "gender".into();
    for r in &mut f.rows {
        r[sex] = if r[sex] == "female" { "2" } else { "1" }.into();
    }
    let sheet = read_bytes("f", f.text(',').as_bytes()).unwrap();
    let mut user = Corrections::default();
    let stopped = |r: &Report| {
        r.findings
            .iter()
            .any(|f| f.rule == "sex-age" && f.level == Level::Stop)
    };
    assert!(stopped(&examine(&sheet, &user)));
    user.columns.insert(sex, Some("Id10019".into()));
    let r = examine(&sheet, &user);
    assert!(
        stopped(&r) && !r.strange.is_empty(),
        "the values are still to be matched"
    );
    user.answers
        .insert(("id10019".into(), "1".into()), "male".into());
    user.answers
        .insert(("id10019".into(), "2".into()), "female".into());
    let r = examine(&sheet, &user);
    assert!(r.can_go_on() && !r.asks(), "{:#?}", r.findings);
    assert!(r.strange.is_empty(), "{:?}", r.strange);

    // Naming the questionnaire settles which one it is.
    user.instrument = Some(("who2012".into(), String::new()));
    let r = examine(&sheet, &user);
    assert_eq!(r.instrument().unwrap().id, "who2012");
    assert!(!r.can_go_on());
}

/// WHO 2012 asks the sex as two questions, each yes or no. Some files hold it as one, male or female.
#[test]
fn who_2012_gives_the_sex_in_either_form() {
    for (names, man, woman) in [
        ("1A110A,1A110B", "yes,no", "no,yes"),
        ("1A110", "male", "female"),
    ] {
        let mut text = format!("ID,{names},1A260A,1A260B,1A260C,3A100,3B100,3B130,3B180,3B270\n");
        for k in 0..30 {
            let sex = if k % 2 == 0 { man } else { woman };
            text += &format!("d{k},{sex},yes,no,no,no,yes,no,yes,no\n");
        }
        let sheet = read_bytes("f.csv", text.as_bytes()).unwrap();
        let user = Corrections {
            instrument: Some(("who2012".into(), String::new())),
            ..Default::default()
        };
        let r = examine(&sheet, &user);
        assert!(
            !r.findings.iter().any(|f| f.level == Level::Stop),
            "{names}: {:#?}",
            r.findings
        );
    }
}

/// The answers one or two columns off, in files where many columns are empty from top to bottom.
#[test]
fn a_lost_column_name_is_noticed_beside_empty_columns() {
    let mut dice = Dice(20_261_223);
    for lost in [1, 2] {
        for empty in [3, 4] {
            let mut f = sound("who2016", "1.5.1", 60, &mut dice);
            for row in &mut f.rows {
                for (c, cell) in row.iter_mut().enumerate().skip(40) {
                    if (c / 2) % empty == 0 {
                        cell.clear();
                    }
                }
            }
            let shifted = |f: &File| {
                let sheet = read_bytes("f.csv", f.text(',').as_bytes()).unwrap();
                let r = examine(&sheet, &Corrections::default());
                r.findings.iter().any(|f| f.rule == "shifted")
            };
            assert!(!shifted(&f), "nothing is wrong yet");
            for k in 0..lost {
                f.head.remove(30);
                f.head.push(format!("extra {k}"));
            }
            assert!(shifted(&f), "{lost} lost, 1 in {empty} empty");
        }
    }
}

/// WHO 2016 and 2022 share most of their names, and so do the versions. With many columns gone, AVA
/// must not name another one for sure, nor one it has no reason for.
#[test]
fn files_with_few_of_their_columns_are_not_taken_for_another_version() {
    for share in [0.3, 0.5, 0.7, 0.85] {
        for version in ["1.4.1", "1.5.1", "1.5.2", "1.5.3"] {
            for seed in 0..6 {
                let mut dice = Dice(seed * 31 + (share * 100.0) as u64);
                let mut f = sound("who2016", version, 12, &mut dice);
                lose(&mut f, &mut dice, share);
                let sheet = read_bytes("f", f.text(',').as_bytes()).unwrap();
                let r = examine(&sheet, &Corrections::default());
                let best = &r.verdict.candidates[0];
                let about = format!(
                    "{share} of {version} lost, file {seed}: {} {:?}, 2022 {:?}",
                    best.title(),
                    r.verdict.sure,
                    r.verdict.candidates.get(1).map(|c| c.fit)
                );
                assert_eq!(best.instrument.id, "who2016", "{about}");
                let named = best.versions.iter().map(|&v| best.instrument.versions[v]);
                assert!(named.clone().any(|v| v == version), "{about}");
                if share >= 0.5 {
                    assert!(r.verdict.sure != Sure::Sure && r.asks(), "{about}");
                }
            }
        }
    }
}
