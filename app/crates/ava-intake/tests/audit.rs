//! What the audit of 22 December 2026 found wrong with reading and identifying files.

use ava_intake::{Corrections, Finding, Level, Report, Sheet, examine, read_bytes};

const EXAMPLE: &str = include_str!("../../ava-app/assets/example-who2016.csv");

fn look(sheet: &Sheet) -> Report {
    examine(sheet, &Corrections::default())
}

fn found<'a>(report: &'a Report, rule: &str) -> Option<&'a Finding> {
    report.findings.iter().find(|f| f.rule == rule)
}

#[test]
fn a_quotation_mark_that_is_never_closed_is_noticed() {
    let mut lines: Vec<String> = EXAMPLE.lines().map(str::to_owned).collect();
    let whole = look(&read_bytes("f", EXAMPLE.as_bytes()).unwrap());
    assert!(found(&whole, "swallowed").is_none());
    // The last cell of row 11 opens a quotation mark, which row 21 closes.
    for line in &mut lines[10..21] {
        *line = line.replace('"', "");
    }
    let cut = lines[10].rfind(',').unwrap() + 1;
    lines[10].truncate(cut);
    lines[10] += "\"she said";
    lines[20] += "\"";
    let sheet = read_bytes("f", lines.join("\n").as_bytes()).unwrap();
    assert_eq!(sheet.rows.len(), 101);
    let report = look(&sheet);
    let f = found(&report, "swallowed").unwrap();
    assert_eq!((f.level, f.rows.as_slice()), (Level::Ask, &[9][..]));
    assert!(f.title.contains("10 interviews"), "{}", f.title);
}

#[test]
fn a_guessed_column_of_ids_is_said_to_be_a_guess_and_never_holds_names() {
    let file = |first: &str| {
        let mut n = 0;
        let text: Vec<String> = EXAMPLE
            .lines()
            .map(|l| {
                n += 1;
                let l = l.replace("instanceID", "x1").replace("KEY", "x2");
                let own = if n == 1 {
                    first.to_owned()
                } else {
                    format!("p{n}")
                };
                format!("{own},{l}")
            })
            .collect();
        read_bytes("f", text.join("\n").as_bytes()).unwrap()
    };
    for (head, taken) in [("Folio", true), ("Full name of deceased", false)] {
        let sheet = file(head);
        let report = look(&sheet);
        if report.id_column == Some(0) {
            assert!(taken, "{head}");
            assert_eq!(found(&report, "id").unwrap().level, Level::Ask);
        } else {
            assert!(!taken, "{head}: {:?}", report.id_column);
        }
        let user = Corrections {
            id_column: Some(None),
            ..Corrections::default()
        };
        assert_eq!(examine(&sheet, &user).id_column, None);
    }
}

#[test]
fn corrections_are_saved_and_used_again() {
    let headers: Vec<String> = ["Folio", "sexo", "x", "x"].map(String::from).to_vec();
    let user = Corrections {
        instrument: Some(("who2016".into(), "1.5.1".into())),
        columns: [(1, Some("Id10019".into())), (2, None), (3, None)].into(),
        answers: [(("*".into(), "sí, claro".into()), "yes".into())].into(),
        id_column: Some(Some(0)),
    };
    let text = user.to_csv(&headers);
    let (again, unused) = Corrections::from_csv(&text, &headers).unwrap();
    assert_eq!(again, user);
    assert!(unused.is_empty());
    let other = ["sexo".to_owned(), "y".to_owned()];
    let (again, unused) = Corrections::from_csv(&text, &other).unwrap();
    assert_eq!(again.columns, [(0, Some("Id10019".to_owned()))].into());
    assert_eq!(unused, ["x", "x", "Folio"]);
    assert!(Corrections::from_csv(b"a,b\n1,2\n", &headers).is_err());
}

#[test]
fn interviews_on_another_sheet_are_noticed() {
    let mut sheet = read_bytes("f", EXAMPLE.as_bytes()).unwrap();
    sheet.part = Some("Site A".into());
    let other = |interviews| ava_intake::OtherSheet {
        name: "Site B".into(),
        rows: 40,
        interviews,
        hidden: false,
    };
    for (interviews, level) in [(true, Level::Ask), (false, Level::Note)] {
        sheet.others = vec![other(interviews)];
        let report = look(&sheet);
        assert_eq!(found(&report, "sheets").unwrap().level, level);
    }
}

#[test]
fn a_file_of_another_kind_is_not_named_as_a_questionnaire() {
    let shop = b"date,item,price,paid\n2026-01-02,bread,2.50,yes\n2026-01-03,milk,1.10,no\n";
    let report = look(&read_bytes("f", shop).unwrap());
    let all = report.findings.iter();
    let stops: Vec<&Finding> = all.filter(|f| f.level == Level::Stop).collect();
    assert_eq!(stops.len(), 1, "{stops:?}");
    assert_eq!(stops[0].title, "AVA does not know this file");
}

/// Two columns with a question's name do not make a questionnaire of another table.
#[test]
fn a_table_with_a_question_or_two_is_not_known_first_of_all() {
    let report = |text: &str| look(&read_bytes("f", text.as_bytes()).unwrap());
    let other = report("name,Id10019,Id10147\nx,male,yes\ny,female,no\n");
    assert_eq!(other.findings[0].title, "AVA does not know this file");
    assert_eq!(other.findings[0].level, Level::Stop);
    let ours = report("cause_code,cause,unit,share,age_adult\nx,y,z,0.5,3\n");
    assert!(ours.findings[0].title.contains("results that AVA made"));
    assert!(!ours.can_go_on());
}

/// The built-in example with some cells changed, by the last part of the column's name.
fn changed(change: impl Fn(&str, &str) -> Option<String>) -> Vec<Vec<String>> {
    let sheet = read_bytes("f", EXAMPLE.as_bytes()).unwrap();
    let names: Vec<&str> = sheet
        .headers
        .iter()
        .map(|h| h.rsplit('-').next().unwrap())
        .collect();
    let mut rows = vec![sheet.headers.clone()];
    for r in &sheet.rows {
        let cells = r.iter().zip(&names);
        let new = cells.map(|(v, n)| change(n, v).unwrap_or_else(|| v.to_owned()));
        rows.push(new.collect());
    }
    rows
}

fn opened(rows: &[Vec<String>]) -> Sheet {
    let mut w = csv::Writer::from_writer(Vec::new());
    rows.iter().for_each(|r| w.write_record(r).unwrap());
    read_bytes("f", &w.into_inner().unwrap()).unwrap()
}

/// KoboToolbox can write the questions' texts over the columns.
#[test]
fn a_file_with_the_questions_texts_as_names_is_known() {
    let mut rows = changed(|_, _| None);
    for h in &mut rows[0] {
        let name = h.rsplit('-').next().unwrap().to_owned();
        *h = match name.as_str() {
            "age_adult" => "Section/[Enter adult's age in years:]".into(),
            n if n.starts_with("Id100") => format!("Section/({n}) What was it?"),
            n if n.starts_with("Id1") => format!("Section/({n}) Did (s)he, or her/his mother?"),
            _ => name,
        };
    }
    let r = look(&opened(&rows));
    assert_eq!(r.verdict.sure, ava_intake::Sure::Sure);
    assert_eq!(r.instrument().unwrap().id, "who2016");
    assert!(r.missing.is_empty(), "{}", r.missing.len());
    assert!(found(&r, "inside").is_some());
    assert!(r.can_go_on(), "{:#?}", r.findings);
}

#[test]
fn m_is_not_taken_for_a_man_where_it_may_be_a_woman() {
    let coded = |male: &'static str, female: &'static str| {
        changed(move |n, v| match (n, v) {
            ("Id10019", "male") => Some(male.into()),
            ("Id10019", "female") => Some(female.into()),
            _ => None,
        })
    };
    let sure = |rows: &[Vec<String>]| found(&look(&opened(rows)), "sex-letters").is_none();
    assert!(sure(&coded("M", "F")) && sure(&coded("H", "F")));
    assert!(!sure(&coded("H", "M")) && !sure(&coded("v", "m")));
    assert!(!sure(&coded("M", "M")), "it may be a file of women");

    let sheet = opened(&coded("H", "M"));
    let mut user = Corrections::default();
    let r = look(&sheet);
    let sex = r.instrument().unwrap().field("id10019").unwrap();
    let asked = r.strange.iter().filter(|s| s.field == sex).count();
    assert_eq!(asked, 2, "both letters are asked");
    for (letter, code) in [("h", "male"), ("m", "female")] {
        assert!(!examine(&sheet, &user).can_go_on());
        let key = ("id10019".to_owned(), letter.to_owned());
        user.answers.insert(key, code.into());
    }
    assert!(examine(&sheet, &user).can_go_on());
    let field = &r.instrument().unwrap().fields[sex];
    let female = field.codes.iter().position(|c| *c == "female").unwrap();
    let said = ava_intake::answers::said("M", field, &user);
    assert_eq!(said, ava_intake::answers::Said::Codes(1 << female));
}

#[test]
fn ages_that_do_not_agree_are_noticed() {
    assert!(found(&look(&opened(&changed(|_, _| None))), "ages").is_none());
    // 8,241 days, saved where a point stands between the thousands.
    let rows = changed(|n, v| {
        let days = v.strip_suffix(".0").filter(|d| d.len() > 3)?;
        let (a, b) = days.split_at(days.len() - 3);
        (n == "ageInDays").then(|| format!("{a}.{b}"))
    });
    let r = look(&opened(&rows));
    let f = found(&r, "ages").unwrap();
    assert_eq!(f.level, Level::Ask);
    assert!(
        f.detail.contains("8.241 days and 22.0 years"),
        "{}",
        f.detail
    );
}

#[test]
fn answers_in_another_language_are_asked_about_and_then_understood() {
    let rows = changed(|_, v| match v {
        "yes" => Some("Oui".into()),
        "no" => Some("Non".into()),
        _ => None,
    });
    let sheet = opened(&rows);
    let r = look(&sheet);
    let f = found(&r, "consent").unwrap();
    assert_eq!(f.level, Level::Stop);
    assert!(f.detail.contains("“Oui”"), "{}", f.detail);
    assert!(found(&r, "shifted-rows").is_none());
    let any = |v: &str| ("*".to_owned(), v.to_owned());
    let user = Corrections {
        answers: [(any("oui"), "yes".into()), (any("non"), "no".into())].into(),
        ..Corrections::default()
    };
    let r = examine(&sheet, &user);
    assert!(r.can_go_on(), "{:#?}", r.findings);
    // The six that have no answer in the example itself.
    assert_eq!(found(&r, "unanswered").unwrap().rows.len(), 6);
}

#[test]
fn consent_is_looked_for_in_every_column_that_holds_it() {
    let mut rows = changed(|_, _| None);
    let at = rows[0].iter().position(|h| h.ends_with("Id10013")).unwrap();
    for (k, r) in rows.iter_mut().enumerate() {
        let first = match k {
            0 => "intro/Id10013",
            1 => "no",
            _ => "",
        };
        r.insert(at, first.into());
    }
    let r = look(&opened(&rows));
    assert!(r.can_go_on(), "{:#?}", r.findings);
    // Three have none in the example, and one says no in one column and yes in the other.
    assert_eq!(r.no_consent, 4);
}

#[test]
fn an_interview_sent_twice_is_noticed() {
    let mut rows = changed(|_, _| None);
    let ids = ["instanceID", "KEY", "SubmissionDate"];
    let mut copy = rows[1].clone();
    for (h, v) in rows[0].iter().zip(&mut copy) {
        if ids.iter().any(|n| h.ends_with(n)) {
            v.push('x');
        }
    }
    assert!(found(&look(&opened(&rows)), "sent-twice").is_none());
    rows.push(copy);
    let r = look(&opened(&rows));
    assert_eq!(found(&r, "sent-twice").unwrap().rows, [111]);
    assert!(found(&r, "repeated-row").is_none());
}

#[test]
fn names_that_were_cut_off_are_noticed() {
    let mut rows = changed(|_, _| None);
    for h in &mut rows[0] {
        *h = h.replace('-', "_").chars().take(32).collect();
    }
    let r = look(&opened(&rows));
    let f = found(&r, "cut").unwrap();
    assert!(f.title.contains("after 32 letters"), "{}", f.title);
}

#[test]
fn a_question_no_answer_of_which_is_known_is_not_passed_over() {
    // One question among hundreds is less than one answer in a hundred.
    let rows = changed(|n, v| (n == "Id10147" && !v.is_empty()).then(|| format!("{v}!")));
    let r = look(&opened(&rows));
    let f = found(&r, "strange").unwrap();
    assert_eq!(f.level, Level::Ask);
    assert!(f.detail.contains("Id10147"), "{}", f.detail);
}

#[test]
fn a_file_without_interviews_is_not_praised() {
    let rows = changed(|_, _| None);
    let r = look(&opened(&rows[..1]));
    let says: Vec<&str> = r.findings.iter().map(|f| f.rule).collect();
    assert!(
        !says.contains(&"consent") && !says.contains(&"id"),
        "{says:?}"
    );
}

#[test]
fn a_column_of_interviewers_is_not_taken_for_the_interviews_ids() {
    let mut rows = changed(|_, _| None);
    for h in &mut rows[0] {
        *h = h.replace("instanceID", "x1").replace("KEY", "x2");
    }
    for (k, r) in rows.iter_mut().enumerate() {
        let (first, last) = match k {
            0 => ("interviewer id".into(), "_uuid".into()),
            _ => ((k % 5).to_string(), format!("u{k}")),
        };
        r.insert(0, first);
        r.push(last);
    }
    let sheet = opened(&rows);
    assert_eq!(look(&sheet).id_column, Some(sheet.headers.len() - 1));
}

/// The lengths of time that versions 1.5 and 1.5.1 save in months.
const IN_MONTHS: [&str; 5] = ["Id10232", "Id10248", "Id10250", "Id10262", "Id10266"];

/// The example with only the columns AVA uses, and these lengths of time in `Id10232`.
fn cut_down(lengths: &[&str], keep: &[&str]) -> Sheet {
    let i = ava_intake::instrument::by_id("who2016").unwrap();
    let mut rows = changed(|n, _| IN_MONTHS.iter().any(|l| n.starts_with(l)).then(String::new));
    let last = |h: &str| h.rsplit('-').next().unwrap().to_owned();
    let names: Vec<String> = rows[0].iter().map(|h| last(h)).collect();
    let at = |name: &str| names.iter().position(|n| n == name).unwrap();
    for (row, value) in rows[1..].iter_mut().zip(lengths) {
        row[at("Id10232")] = (*value).into();
        if keep.contains(&"Id10232_a") {
            row[at("Id10232_a")] = "20".into();
        }
    }
    let kept = |n: &String| {
        let f = i.field(&n.to_lowercase());
        // Not the lengths' parts, which any version can hold.
        if IN_MONTHS.iter().any(|l| n.starts_with(l) && n != l) {
            return keep.contains(&n.as_str());
        }
        n == "Id10013" || keep.contains(&n.as_str()) || f.is_some_and(|f| i.fields[f].used)
    };
    for row in &mut rows {
        let mut n = names.iter();
        row.retain(|_| kept(n.next().unwrap()));
    }
    opened(&rows)
}

fn versions(r: &Report) -> Vec<&'static str> {
    let best = &r.verdict.candidates[0];
    best.versions
        .iter()
        .map(|&v| best.instrument.versions[v])
        .collect()
}

/// Versions 1.5 and 1.5.1 save five lengths of time in months, and 1.5.2 and 1.5.3 in days. In a
/// file with only the columns AVA uses, no column tells them apart.
#[test]
fn the_version_is_told_by_the_values() {
    let all = ["1.5", "1.5.1", "1.5.2", "1.5.3"];
    for (lengths, keep, want) in [
        (&["3", "0.67", "5"][..], &[][..], &all[..2]),
        (&["3", "45"], &[], &all[..2]),
        (&["3", "90"], &[], &all[2..]),
        // 20 days, saved as 20 days.
        (&["20"], &["Id10232_a"], &all[2..]),
        (&["0.67"], &["Id10232_a"], &all[..2]),
        // It cannot be told, so every version is named (and `ava-transform` asks).
        (&["3", "5", "30", "99"], &[], &all[..]),
        (&["0.67", "90"], &[], &all[..]),
        // It makes no difference.
        (&[], &[], &all[..]),
    ] {
        let r = look(&cut_down(lengths, keep));
        assert_eq!(versions(&r), want, "{lengths:?}");
    }
    // The user's word stands.
    let user = Corrections {
        instrument: Some(("who2016".into(), "1.5.3".into())),
        ..Corrections::default()
    };
    let r = examine(&cut_down(&["3"], &[]), &user);
    assert_eq!(versions(&r), ["1.5.3"]);
}

/// A length of time that WHO 2016 saves in parts and as one number needs only one of the two.
#[test]
fn a_length_of_time_is_missing_only_if_all_its_columns_are() {
    let without = |lost: &'static [&str]| {
        let mut rows = changed(|_, _| None);
        let last = |h: &str| h.rsplit('-').next().unwrap().to_owned();
        let kept: Vec<bool> = rows[0].iter().map(|h| !lost.contains(&&*last(h))).collect();
        for row in &mut rows {
            let mut k = kept.iter();
            row.retain(|_| *k.next().unwrap());
        }
        let r = look(&opened(&rows));
        let i = r.instrument().unwrap();
        let names = r.missing.iter().map(|&f| i.fields[f].name);
        names.collect::<Vec<_>>()
    };
    assert!(without(&["Id10154"]).is_empty());
    assert!(without(&["Id10154_a", "Id10154_b"]).is_empty());
    assert_eq!(without(&["Id10154", "Id10154_b"]), ["Id10154_b"]);
    assert_eq!(
        without(&["Id10154", "Id10154_a", "Id10154_b"]),
        ["Id10154", "Id10154_a", "Id10154_b"]
    );
}

/// KoboToolbox names the interview in `_uuid` and `_id`, after a column with the time it began.
#[test]
fn the_ids_of_kobotoolbox_are_known() {
    let mut n = 0;
    let text: Vec<String> = EXAMPLE
        .lines()
        .map(|l| {
            n += 1;
            let l = l.replace("instanceID", "x1").replace("KEY", "x2");
            match n {
                1 => format!("start,{l},_id,_uuid"),
                n => format!("2026-01-05T08:00:{n},{l},{},a1b2-{n}", 9000 + n),
            }
        })
        .collect();
    let sheet = read_bytes("f", text.join("\n").as_bytes()).unwrap();
    let report = look(&sheet);
    assert_eq!(sheet.headers[report.id_column.unwrap()], "_uuid");
    assert_eq!(found(&report, "id").unwrap().level, Level::Good);
}
