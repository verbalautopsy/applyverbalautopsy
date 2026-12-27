//! What each kind of answer becomes, worked out by hand from the questionnaires.

use ava_core::Response;
use ava_intake::{Corrections, Level, Report, Sheet, Sure, read_bytes};
use ava_transform::rules::{Atom, rules};
use ava_transform::{ConvertError, Converted, convert, examine, write_csv};

/// Converts a small file: `text` is comma-separated, the first line names the columns.
fn try_file(id: &str, version: &str, text: &str) -> Result<Converted, ConvertError> {
    let sheet = read_bytes("test.csv", text.as_bytes()).unwrap();
    let user = Corrections {
        instrument: Some((id.into(), version.into())),
        ..Corrections::default()
    };
    convert(&sheet, &examine(&sheet, &user), &user)
}

fn file(id: &str, version: &str, text: &str) -> Converted {
    try_file(id, version, text).unwrap()
}

/// One letter a death: the indicator's value, as InterVA5 writes it.
fn letters(done: &Converted, indicator: &str) -> String {
    let i = done
        .records
        .indicators()
        .iter()
        .position(|x| x == indicator)
        .unwrap();
    done.records
        .records()
        .iter()
        .map(|r| match r.responses()[i] {
            Response::Yes => 'y',
            Response::No => 'n',
            Response::Missing => '.',
        })
        .collect()
}

/// One column of answers, each a death. `/` separates the answers.
fn one(id: &str, version: &str, question: &str, answers: &str, indicator: &str) -> String {
    let mut text = format!("ID,{question}\n");
    for (n, a) in answers.split('/').enumerate() {
        text += &format!("d{n},{a}\n");
    }
    letters(&file(id, version, &text), indicator)
}

#[test]
fn yes_is_yes_no_is_no_and_the_rest_is_missing() {
    for (answers, want) in [
        ("yes/no/dk/ref/", "yn..."),
        ("Yes/NO/DK/Ref/NA", "yn..."),
        ("1/0/1.0/0.0/.", "ynyn."),
    ] {
        assert_eq!(
            one("who2016", "1.5.1", "Id10147", answers, "i147o"),
            want,
            "{answers}"
        );
    }
}

#[test]
fn numbers_that_mean_dont_know() {
    // F-087. In 1.5.1, 99 is "don't know" and 88 "refused"; 1.4.1 has 999 for stools and diarrhoea.
    let days = "20/21/99/88/";
    assert_eq!(one("who2016", "1.5.1", "Id10120", days, "i120a"), "yn...");
    for version in ["1.4.1", "1.5.1"] {
        assert_eq!(
            one("who2016", version, "Id10367", "8/9/99/88", "i367a"),
            "ny.."
        );
    }
    assert_eq!(
        one("who2016", "1.4.1", "Id10184", "2/3/99/999", "i184a"),
        "nyy."
    );
}

#[test]
fn a_length_of_time_is_the_sum_of_its_parts() {
    let head = "ID,Id10120,Id10122,Id10121\n";
    // Days, weeks, months. The last three: 3 weeks exactly; a month; one part not known.
    let rows = "a,20,,\nb,6,2,\nc,0,3,0\nd,0,0,1\ne,5,dk,\nf,dk,dk,\n";
    let done = file("who2016", "1.4.1", &format!("{head}{rows}"));
    assert_eq!(letters(&done, "i120a"), "yynny.");
    assert_eq!(letters(&done, "i120b"), "nnyyn.");
}

#[test]
fn a_length_below_zero_is_no_length() {
    assert_eq!(one("who2016", "1.4.1", "Id10154", "-3/3", "i154a"), ".y");
    let done = file("who2016", "1.4.1", "ID,Id10154\na,-3\nb,3\n");
    assert_eq!(done.tally.negative, 1);
    let f = done.findings.iter().find(|f| f.rule == "left-out").unwrap();
    assert!(f.detail.contains("below zero"), "{f:?}");
}

#[test]
fn a_follow_up_never_asked_is_missing_not_no() {
    // F-242: no cough, so nobody asked how long it lasted.
    let done = file(
        "who2016",
        "1.5.1",
        "ID,Id10153,Id10154_a\na,no,\nb,yes,5\nc,dk,\nd,,30\n",
    );
    assert_eq!(letters(&done, "i153o"), "ny..");
    assert_eq!(letters(&done, "i154a"), ".y.n");
}

#[test]
fn where_the_rash_was() {
    // F-174: "everywhere" is every place.
    let q = "face/trunk/extremities/everywhere/dk/";
    assert_eq!(one("who2016", "1.5.1", "Id10235", q, "i235a"), "ynny..");
    assert_eq!(one("who2016", "1.5.1", "Id10235", q, "i235b"), "nyny..");
    assert_eq!(one("who2016", "1.5.1", "Id10235", q, "i235c"), "nnyy..");
}

#[test]
fn many_answers_in_one_cell_or_one_column_each() {
    let cell = file(
        "who2016",
        "1.5.1",
        "ID,Id10235\na,face trunk\nb,extremities\nc,dk\nd,\n",
    );
    let split = file(
        "who2016",
        "1.5.1",
        "ID,Id10235/face,Id10235/trunk,Id10235/extremities,Id10235/everywhere,Id10235/dk\n\
         a,1,1,0,0,0\nb,0,0,1,0,0\nc,0,0,0,0,1\nd,,,,,\n",
    );
    for (i, want) in [("i235a", "yn.."), ("i235b", "yn.."), ("i235c", "ny..")] {
        assert_eq!(letters(&cell, i), want, "{i}");
        assert_eq!(letters(&split, i), want, "{i}, one column each");
    }
}

/// Some programs write the ticks of such columns as 1.0 and 0.0, because of the empty cells between
/// them. What is neither a tick nor its absence is missing, and reported.
#[test]
fn a_choice_with_its_own_column_is_read_like_any_yes_or_no() {
    let ticks = |yes: &str, no: &str| {
        let text = format!(
            "ID,Id10235/face,Id10235/trunk,Id10235/extremities,Id10235/everywhere\n\
             a,{yes},{yes},{no},{no}\nb,{no},{no},{yes},{no}\nc,,,,\n"
        );
        file("who2016", "1.5.1", &text)
    };
    let want = ticks("1", "0");
    for (yes, no) in [("1.0", "0.0"), ("Yes", "No"), ("TRUE", "FALSE"), ("y", "")] {
        let done = ticks(yes, no);
        for i in ["i235a", "i235b", "i235c", "i235d"] {
            assert_eq!(letters(&done, i), letters(&want, i), "{i} {yes}");
        }
        assert!(done.unread.is_empty(), "{yes}");
    }
    assert_eq!(letters(&want, "i235a"), "yn.");
    let done = ticks("X", "0");
    assert_eq!(letters(&done, "i235a"), "...");
    assert_eq!(done.unread.len(), 3);
    assert!(done.findings.iter().any(|f| f.rule == "left-out"));
}

#[test]
fn who_2012_questions_asked_in_the_negative() {
    // F-237: 3D460 asks whether she did NOT get the vaccine; i393o is having had it.
    assert_eq!(one("who2012", "RC1", "3D460", "yes/no/dk", "i393o"), "ny.");
    assert_eq!(one("who2012", "RC1", "3D270", "yes/no/dk", "i408o"), "ny.");
    assert_eq!(one("who2012", "RC1", "3C360", "yes/no/dk", "i330o"), "ny.");
}

#[test]
fn who_2012_fever() {
    // F-236. 3B110: weeks; 3B110A: less than two weeks; 3B110B: two weeks or more.
    let done = file(
        "who2012",
        "RC1",
        "ID,3B110,3B110A,3B110B\na,0,,\nb,1,,\nc,2,,\nd,,yes,\ne,,no,yes\n",
    );
    assert_eq!(letters(&done, "i148c"), "nnyny");
    assert_eq!(letters(&done, "i148a"), "ynn.n");
    assert_eq!(letters(&done, "i148b"), "nyn.n");
}

/// The sex may be one question with two answers, or two with yes and no.
#[test]
fn who_2012_women_of_an_age_to_have_children() {
    let one =
        "ID,1A110,1A240\na,female,16\nb,female,25\nc,female,40\nd,male,25\ne,female,60\nf,,25\n";
    let two = "ID,1A110A,1A110B,1A240\na,no,yes,16\nb,no,yes,25\nc,no,yes,40\nd,yes,no,25\ne,no,yes,60\nf,,,25\n";
    for text in [one, two] {
        let done = file("who2012", "RC1", text);
        assert_eq!(letters(&done, "i022l"), "ynnnnn");
        assert_eq!(letters(&done, "i022m"), "nynnn.");
        assert_eq!(letters(&done, "i022n"), "nnynnn");
    }
}

/// 37 weeks is at term. The number counts before the form's own three questions.
#[test]
fn who_2012_weeks_of_pregnancy() {
    let head = "ID,3D210,3D210A,3D210B,3D210C\n";
    let rows = "a,33,,,\nb,34,,,\nc,36,,,\nd,37,no,yes,no\ne,40,,,\nf,,no,yes,no\n";
    let done = file("who2012", "RC1", &format!("{head}{rows}"));
    assert_eq!(letters(&done, "i367a"), "nnnyyn");
    assert_eq!(letters(&done, "i367b"), "nyynny");
    assert_eq!(letters(&done, "i367c"), "ynnnnn");
}

#[test]
fn only_interviews_with_consent() {
    let text = "ID,Id10013,Id10147\na,yes,yes\nb,no,yes\nc,,yes\nd,yes,no\n";
    let done = file("who2016", "1.5.1", text);
    assert_eq!(done.rows, [0, 3]);
    assert_eq!(letters(&done, "i147o"), "yn");
    assert!(matches!(
        try_file("who2016", "1.5.1", "ID,Id10013,Id10147\na,no,yes\n"),
        Err(ConvertError::NoInterviews)
    ));
}

#[test]
fn every_death_has_an_id_of_its_own() {
    let done = file("who2016", "1.5.1", "ID,Id10147\na,yes\na,no\n,yes\nb,no\n");
    let ids: Vec<&str> = done.records.records().iter().map(|r| r.id()).collect();
    assert_eq!(ids, ["a", "a (row 3)", "row 4", "b"]);
}

#[test]
fn it_says_whose_sex_or_age_is_missing() {
    let text = "ID,Id10019,ageInDays\na,male,9000\nb,,9000\nc,female,\n";
    let done = file("who2016", "1.5.1", text);
    let rule = |r: &str| done.findings.iter().find(|f| f.rule == r).unwrap();
    assert_eq!(rule("no-sex").level, Level::Ask);
    assert_eq!(rule("no-sex").examples, ["row 3"]);
    assert_eq!(rule("no-age").examples, ["row 4"]);
}

#[test]
fn what_it_writes_it_reads_back_the_same() {
    let first = file(
        "who2016",
        "1.5.1",
        "ID,Id10019,ageInDays,Id10147,Id10154_a\na,male,9000,yes,5\nb,female,3,no,\n",
    );
    let mut text = Vec::new();
    write_csv(&first.records, &mut text).unwrap();
    let sheet = read_bytes("out.csv", &text).unwrap();
    let user = Corrections::default();
    let report = examine(&sheet, &user);
    assert_eq!(report.instrument().unwrap().id, "interva5");
    let again = convert(&sheet, &report, &user).unwrap();
    assert_eq!(again.records.records(), first.records.records());
}

/// F-266: from 1.5.2 on the form asks adults only yes or no, and `Id10173` holds that answer.
#[test]
fn an_adults_wheezing_may_be_a_plain_yes() {
    let text = "ID,ageInDays,isAdult,Id10173_a,Id10173_nc,Id10173\n\
        a,16436,1,yes,,yes\nb,16436,1,no,,no\nc,16436,1,dk,,dk\n\
        d,900,0,,stridor wheezing,stridor wheezing\ne,900,0,,stridor,stridor\n";
    for version in ["1.5.2", "1.5.3"] {
        assert_eq!(letters(&file("who2016", version, text), "i173a"), "yn.yn");
    }
    for version in ["1.4.1", "1.5", "1.5.1"] {
        let answers = "wheezing/no/dk";
        assert_eq!(one("who2016", version, "Id10173", answers, "i173a"), "yn.");
    }
}

/// F-269: version 1.4.1 takes a child's age up to 132 months or 4,017 days.
#[test]
fn a_childs_age_in_many_months_or_days() {
    let text = "ID,age_group,age_child_months,age_child_days\n\
        a,child,72,\nb,child,132,\nc,child,59,\nd,child,,400\ne,child,,4017\nf,child,,300\n";
    let done = file("who2016", "1.4.1", text);
    assert_eq!(letters(&done, "i022d"), "yynnyn");
    assert_eq!(letters(&done, "i022e"), "nnyynn");
    assert_eq!(letters(&done, "i022f"), "nnnnny");
}

/// F-270: WHO's 2012 standard writes yes, no and don't know as 1, 0 and 9. The file is known for
/// what it is without being told, and says the same as one in words.
#[test]
fn who_2012_answers_as_1_0_and_9() {
    let i = ava_intake::instrument::by_id("who2012").unwrap();
    let in_codes = |yes: &str, no: &str, dk: &str| {
        let used: Vec<_> = i.fields.iter().filter(|f| f.used).collect();
        let mut text = String::from("ID");
        for f in &used {
            text += &format!(",{}", f.name);
        }
        for row in 0..30 {
            text += &format!("\nd{row}");
            for (n, f) in used.iter().enumerate() {
                let answer = if f.codes.is_empty() {
                    "3"
                } else {
                    [yes, no, dk][(row + n) % 3]
                };
                text += &format!(",{answer}");
            }
        }
        let sheet = read_bytes("test.csv", text.as_bytes()).unwrap();
        let user = Corrections::default();
        let report = examine(&sheet, &user);
        assert_eq!(report.verdict.candidates[0].instrument.id, "who2012");
        assert_eq!(report.verdict.sure, ava_intake::Sure::Sure);
        convert(&sheet, &report, &user).unwrap()
    };
    let numbers = in_codes("1", "0", "9");
    let words = in_codes("yes", "no", "dk");
    assert_eq!(numbers.counts(), words.counts());
    assert_eq!(numbers.tally.strange, 0);
    for indicator in words.records.indicators() {
        assert_eq!(
            letters(&numbers, indicator),
            letters(&words, indicator),
            "{indicator}"
        );
    }
    let answers = "1/0/9/1.0/";
    assert_eq!(one("who2012", "RC1", "3B100", answers, "i147o"), "yn.y.");
}

/// Every question the rules read counts as one AVA uses, so AVA says when a file lacks it; and the
/// lengths of time saved twice are the ones the rules read from either place.
#[test]
fn the_questions_ava_uses_are_the_ones_the_rules_read() {
    let i = ava_intake::instrument::by_id("who2016").unwrap();
    let mut twice = std::collections::BTreeSet::new();
    for v in &i.versions {
        for rule in rules(i, v).unwrap().rules {
            for b in &rule.branches {
                for a in b.any.iter().flatten() {
                    let fields: Vec<usize> = match a {
                        Atom::Answer { field, .. } => vec![*field],
                        Atom::Amount { parts, .. } => parts.iter().map(|p| p.0).collect(),
                        Atom::Age(_) => Vec::new(),
                    };
                    for &f in &fields {
                        assert!(i.fields[f].used, "{}", i.fields[f].name);
                    }
                    if rule.branches.len() > 1 && b == rule.branches.last().unwrap() {
                        twice.extend(fields.iter().map(|&f| i.fields[f].name));
                    }
                }
            }
        }
    }
    let known = ava_intake::instrument::LENGTHS;
    assert!(twice.iter().eq(known.iter()), "{twice:?}");
}

/// The built-in example with only these columns, and these lengths of time in `Id10232`.
fn cut_down(keep: impl Fn(&str) -> bool, lengths: &[&str]) -> Sheet {
    let example = include_str!("../../ava-app/assets/example-who2016.csv");
    let all = read_bytes("f", example.as_bytes()).unwrap();
    let last = |c: usize| all.headers[c].rsplit('-').next().unwrap();
    let kept: Vec<usize> = (0..all.headers.len()).filter(|&c| keep(last(c))).collect();
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(kept.iter().map(|&c| &all.headers[c]))
        .unwrap();
    for row in 0..all.rows.len() {
        let cells = kept.iter().map(|&c| {
            if IN_MONTHS.iter().any(|l| last(c).starts_with(l)) {
                let value = lengths.get(row).filter(|_| last(c) == "Id10232");
                return value.copied().unwrap_or("");
            }
            all.cell(row, c)
        });
        w.write_record(cells).unwrap();
    }
    read_bytes("f", &w.into_inner().unwrap()).unwrap()
}

/// The lengths of time that versions 1.5 and 1.5.1 save in months, and the others in days.
const IN_MONTHS: [&str; 5] = ["Id10232", "Id10248", "Id10250", "Id10262", "Id10266"];

fn asks_version(r: &Report) -> bool {
    r.findings.iter().any(|f| f.rule == "version")
}

/// Where a file fits several versions, AVA asks which it is only if that changes an indicator.
#[test]
fn the_version_is_asked_for_where_it_matters() {
    let i = ava_intake::instrument::by_id("who2016").unwrap();
    let field = |n: &str| i.field(&n.to_lowercase()).map(|f| &i.fields[f]);
    let used = |n: &str| {
        let part = IN_MONTHS.iter().any(|l| n.starts_with(l) && n != *l);
        n == "Id10013" || !part && field(n).is_some_and(|f| f.used)
    };
    for (lengths, asks) in [
        // 3 months, or 3 days.
        (&["3"][..], true),
        (&["0.67", "90"], true),
        // 14 or more, whichever it is; the values that settle it are ava-intake's to read.
        (&["30"], false),
        (&["3", "0.67"], false),
        (&["3", "90"], false),
        (&[], false),
    ] {
        let sheet = cut_down(used, lengths);
        let r = examine(&sheet, &Corrections::default());
        assert_eq!(asks_version(&r), asks, "{lengths:?} {:#?}", r.findings);
        assert_eq!(r.verdict.sure == Sure::Unsure, asks, "{lengths:?}");
    }
    let sheet = cut_down(used, &["3"]);
    for (version, want) in [("1.5.1", 'y'), ("1.5.3", 'n'), ("1.4.1", 'n')] {
        let user = Corrections {
            instrument: Some(("who2016".into(), version.into())),
            ..Corrections::default()
        };
        let r = examine(&sheet, &user);
        assert!(!asks_version(&r));
        let done = convert(&sheet, &r, &user).unwrap();
        assert_eq!(letters(&done, "i232a").chars().next(), Some(want));
    }
}

/// A 1.5.1 file whose lengths of time have lost their parts, as the tables of the earlier version
/// would have it, holds no column that only one version has.
#[test]
fn a_file_with_only_the_columns_all_versions_have_is_asked_about() {
    let i = ava_intake::instrument::by_id("who2016").unwrap();
    let all = (1 << i.versions.len()) - 1;
    let common = |n: &str| {
        let f = i.field(&n.to_lowercase()).map(|f| &i.fields[f]);
        f.is_some_and(|f| f.versions == all && (f.used || n == "Id10013"))
    };
    let r = examine(&cut_down(common, &["3"]), &Corrections::default());
    let best = &r.verdict.candidates[0];
    assert_eq!(best.instrument.id, "who2016");
    assert_eq!(best.versions.len(), 5, "{}", best.title());
    assert!(asks_version(&r) && r.verdict.sure == Sure::Unsure);
}
