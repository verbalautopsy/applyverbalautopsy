//! What both methods say of the built-in example, in the tables, the plot and the files.

use std::io::Cursor;
use std::sync::LazyLock;
use std::time::Duration;

use ava_check::{Checked, check};
use ava_core::{
    Assignment, CsmfEstimate, DataChecksum, RecordResult, RecordSet, ReportingRule, VaResult,
};
use ava_intake::{Corrections, OUR_COLUMNS, Report, Sheet, examine, read_bytes};
use ava_interva::Level;
use ava_output::*;
use ava_transform::{Converted, convert};

const EXAMPLE: &[u8] = include_bytes!("../../ava-app/assets/example-who2016.csv");

struct All {
    sheet: Sheet,
    report: Report,
    converted: Converted,
    checked: Checked,
    review: Review,
    runs: [Causes; 2],
}

static ALL: LazyLock<All> = LazyLock::new(|| {
    let sheet = read_bytes("example.csv", EXAMPLE).unwrap();
    let user = Corrections::default();
    let report = examine(&sheet, &user);
    let converted = convert(&sheet, &report, &user).unwrap();
    let checked = check(&converted.records).unwrap();
    let review = Review::new(&sheet, &report, &user, &converted, &checked).unwrap();
    let who = who(&checked.records);
    let data = DataChecksum::new(sheet.sha256.clone()).unwrap();
    let out = |k| checked.why_left_out(k);
    let settings = ava_interva::Settings {
        hiv: Level::Low,
        malaria: Level::Low,
    };
    let interva = ava_interva::run(&checked.records, out, settings, data.clone()).unwrap();
    let settings = ava_insilico::Settings {
        iterations: 1000,
        lengthen: false,
        seed: 1,
    };
    let group = |k: usize| who[k].map_or(0, Who::cell);
    let go_on = |_| true;
    let insilico =
        ava_insilico::run(&checked.records, out, group, CELLS, settings, data, go_on).unwrap();
    let runs = [
        Causes::interva5(interva, &who),
        Causes::insilicova(insilico, &who),
    ];
    All {
        sheet,
        report,
        converted,
        checked,
        review,
        runs,
    }
});

/// InSilicoVA on some of the example's deaths.
fn insilico_on(keep: impl Fn(usize) -> bool) -> Causes {
    let checked = &ALL.checked;
    let who = who(&checked.records);
    let some: Vec<usize> = (0..who.len()).filter(|k| keep(*k)).collect();
    let records = some.iter().map(|k| checked.records.records()[*k].clone());
    let names = checked.records.indicators().to_vec();
    let records = RecordSet::new(names, records.collect()).unwrap();
    let who: Vec<_> = some.iter().map(|k| who[*k]).collect();
    let settings = ava_insilico::Settings {
        iterations: 1000,
        lengthen: false,
        seed: 1,
    };
    let data = DataChecksum::new(ALL.sheet.sha256.clone()).unwrap();
    let out = |k: usize| checked.why_left_out(some[k]);
    let group = |k: usize| who[k].map_or(0, Who::cell);
    let run = ava_insilico::run(&records, out, group, CELLS, settings, data, |_| true);
    Causes::insilicova(run.unwrap(), &who)
}

/// InterVA5's results on the example, with one death's changed.
fn interva_with(record: usize, p: Vec<f64>, top: Assignment) -> Causes {
    let r = &ALL.runs[0].result;
    let mut results = r.records().to_vec();
    results[record] = RecordResult::assigned(r.records()[record].id.clone(), Some(p), top);
    let of = results.iter().filter_map(RecordResult::assignment);
    let csmf = CsmfEstimate::point(ava_core::Csmf::from_assignments(61, of).unwrap());
    let result = VaResult::new(r.metadata().clone(), r.causes().clone(), results, csmf);
    let run = ava_interva::Run {
        result: result.unwrap(),
        details: (0..r.records().len())
            .map(|k| ALL.runs[0].details(k).cloned())
            .collect(),
    };
    Causes::interva5(run, &who(&ALL.checked.records))
}

/// A death with a result from both methods.
fn some_death() -> usize {
    let [a, b] = &ALL.runs;
    let n = ALL.checked.records.len();
    let same = |k: &usize| {
        let top = |c: &Causes| Some(c.result.records()[*k].assignment()?.causes().first()?.cause);
        top(a).is_some() && top(a) == top(b)
    };
    (0..n).find(same).unwrap()
}

#[test]
fn a_deaths_leading_causes_are_those_of_one_percent_or_more() {
    let of = |first: [f64; 4]| {
        let mut p = vec![0.0; 61];
        p[10..14].copy_from_slice(&first);
        let top = ReportingRule::INTERVA.apply(&p).unwrap();
        interva_with(some_death(), p, top).leading(some_death())
    };
    let left = of([0.05, 0.6, 0.345, 0.005]);
    assert_eq!(left, [(11, 0.6), (12, 0.345), (10, 0.05)]);
    assert_eq!(of([0.005, 0.7, 0.295, 0.0]), [(11, 0.7), (12, 0.295)]);
}

#[test]
fn an_undetermined_death_is_called_that_and_agrees_with_no_method() {
    let [a, b] = &ALL.runs;
    let k = some_death();
    let changed = interva_with(k, vec![1.0 / 61.0; 61], Assignment::indeterminate());
    let count = |a: &Causes| {
        let c = compare(a, b, Group::default(), true).unwrap();
        [c.both, c.same, c.open]
    };
    let [both, same, open] = count(a);
    assert_eq!(count(&changed), [both, same - 1, open + 1]);
    let added = Added::new(&ALL.sheet, &ALL.review, &ALL.converted.rows, &[&changed, b]);
    let cells = &added.cells[ALL.converted.rows[k]];
    assert_eq!((cells[3].as_str(), cells[4].as_str()), ("undetermined", ""));
}

/// By the answers themselves, and by what only women can die of.
#[test]
fn women_are_women_and_men_are_men() {
    let records = &ALL.checked.records;
    let at = |name: &str| records.indicators().iter().position(|n| n == name).unwrap();
    let (male, female) = (at("i019a"), at("i019b"));
    let mut seen = [0; 2];
    for (r, w) in records.records().iter().zip(who(records)) {
        let Some(w) = w else { continue };
        let yes = |k: usize| r.responses()[k] == ava_core::Response::Yes;
        assert_eq!(
            [yes(female), yes(male)],
            [w.sex == Sex::Female, w.sex == Sex::Male]
        );
        seen[w.sex as usize] += 1;
    }
    assert!(seen[0] > 0 && seen[1] > 0 && seen[0] != seen[1], "{seen:?}");
}

/// All the deaths have the model's own shares, not the mean of the deaths' probabilities.
#[test]
fn insilicovas_shares_of_all_deaths_are_the_models() {
    let run = &ALL.runs[1];
    let all = run.csmf(Group::default(), true).unwrap();
    for s in &all.shares {
        assert_eq!(s.share, run.result.csmf().csmf().fractions()[s.cause]);
    }
}

/// Whoever is sent a single file must see that the run did not settle.
#[test]
fn every_file_says_whether_a_run_settled() {
    let checked = &ALL.checked;
    let who = who(&checked.records);
    let made = |change: fn(&mut ava_insilico::Run)| {
        let settings = ava_insilico::Settings {
            iterations: 1000,
            lengthen: false,
            seed: 1,
        };
        let data = DataChecksum::new(ALL.sheet.sha256.clone()).unwrap();
        let out = |k| checked.why_left_out(k);
        let group = |k: usize| who[k].map_or(0, Who::cell);
        let run = ava_insilico::run(&checked.records, out, group, CELLS, settings, data, |_| {
            true
        });
        let mut run = run.unwrap();
        for c in &mut run.convergence {
            (c.test.stationary, c.test.half_width) = (true, 0.01);
        }
        run.agrees = true;
        change(&mut run);
        Causes::insilicova(run, &who)
    };
    let told = |c: &Causes| {
        let text = log(c, &source(), &ALL.review, Duration::ZERO);
        let line = text.lines().find(|l| l.contains("have settled")).unwrap();
        // The same in the two tables of shares.
        let mut files = [Vec::new(), Vec::new()];
        let shares = c.csmf(Group::default(), true).unwrap();
        csmf_csv(&[shares], c, &source(), true, &mut files[0]).unwrap();
        let both = compare(&ALL.runs[0], c, Group::default(), true).unwrap();
        compared_csv(&[both], &ALL.runs[0], c, &source(), true, &mut files[1]).unwrap();
        let [one, two] = files.map(|f| {
            let (head, rows) = table(&f);
            let at = head.iter().position(|h| h == "accepted_problems").unwrap();
            rows[0][at].clone()
        });
        assert_eq!(one, two);
        (line.to_owned(), one)
    };
    let (line, problems) = told(&made(|_| ()));
    assert!(line.ends_with("yes"), "{line}");
    assert_eq!(problems, "one, with a comma; two");
    let (line, problems) = told(&made(|r| r.convergence[0].test.stationary = false));
    assert!(line.ends_with("NO"), "{line}");
    assert!(problems.ends_with("; InSilicoVA's results had not settled, see the log"));
    let (_, problems) = told(&made(|r| r.agrees = false));
    assert!(problems.contains("do not use these results"));
    // With few deaths a sound run can look the same (DR-058).
    let (line, problems) = told(&made(|r| (r.agrees, r.in_model) = (false, 30)));
    assert!(line.ends_with("NO"), "{line}");
    assert!(problems.contains("can happen with so few deaths"));
    assert!(!problems.contains("do not use"));
}

#[test]
fn a_group_with_every_death_has_the_shares_of_all_deaths() {
    let who = who(&ALL.checked.records);
    let women = insilico_on(|k| who[k].is_some_and(|w| w.sex == Sex::Female));
    let all = women.csmf(Group::default(), true).unwrap();
    let same = women.csmf(all.group.by_sex()[1], true).unwrap();
    assert_eq!((same.deaths, &same.shares), (all.deaths, &all.shares));
    assert!(women.csmf(all.group.by_sex()[2], true).is_none());
}

#[test]
fn deaths_from_injury_alone_have_nothing_to_settle() {
    let run = &ALL.runs[1];
    let injury = insilico_on(|k| {
        run.result.records()[k].probabilities().is_some()
            && (0..run.result.causes().len()).all(|c| run.interval(k, c).is_none())
    });
    let s = injury.sampled().unwrap();
    assert!(s.in_model == 0 && s.injuries > 0);
    let text = log(&injury, &source(), &ALL.review, Duration::ZERO);
    assert!(text.contains("nothing to settle") && !text.contains("NO\n"));
}

fn groups() -> impl Iterator<Item = Group> {
    let sexes = [None, Some(Sex::Female), Some(Sex::Male)];
    let ages = [None, Some(Age::Adult), Some(Age::Child), Some(Age::Neonate)];
    sexes
        .into_iter()
        .flat_map(move |sex| ages.map(|age| Group { sex, age }))
}

fn source() -> Source {
    Source {
        file: "example.csv".into(),
        questionnaire: ALL.report.verdict.candidates[0].title(),
        accepted: vec!["one, with a comma".into(), "two".into()],
        corrected: vec![],
    }
}

fn table(bytes: &[u8]) -> (Vec<String>, Vec<Vec<String>>) {
    let mut r = csv::Reader::from_reader(bytes);
    let head = r.headers().unwrap().iter().map(str::to_owned).collect();
    let rows = r
        .records()
        .map(|x| x.unwrap().iter().map(str::to_owned).collect());
    (head, rows.collect())
}

#[test]
fn the_shares_of_every_group_add_up_and_the_groups_are_all_the_deaths() {
    for c in &ALL.runs {
        let all = c.deaths(Group::default());
        assert_eq!(
            all,
            ALL.checked.records.len() - ALL.checked.left_out().len()
        );
        assert_eq!(c.people().iter().flatten().sum::<usize>(), all);
        for g in groups() {
            for undetermined in [true, false] {
                let Some(t) = c.csmf(g, undetermined) else {
                    assert_eq!(c.deaths(g), 0);
                    continue;
                };
                assert_eq!(t.shares.len(), 61);
                let sum: f64 = t.shares.iter().map(|s| s.share).sum();
                let sum = sum + t.undetermined.unwrap_or(0.0);
                assert!((sum - 1.0).abs() < 1e-9, "{:?} {g:?}: {sum}", c.method);
                assert!(t.shares.windows(2).all(|w| w[0].share >= w[1].share));
                for s in &t.shares {
                    if let Some(i) = s.spread {
                        assert!(i.lower <= i.median && i.median <= i.upper);
                    }
                }
            }
        }
    }
}

/// The groups' shares, weighted by their deaths, are the shares of all the deaths.
#[test]
fn the_groups_make_the_whole() {
    let c = &ALL.runs[0];
    let whole = c.csmf(Group::default(), true).unwrap();
    for s in &whole.shares {
        let of = |age| {
            let t = c.csmf(
                Group {
                    sex: None,
                    age: Some(age),
                },
                true,
            )?;
            let one = t.shares.iter().find(|x| x.cause == s.cause)?;
            Some(one.share * t.deaths as f64)
        };
        let sum: f64 = Age::ALL.into_iter().filter_map(of).sum();
        assert!((sum / whole.deaths as f64 - s.share).abs() < 1e-12);
    }
    // InterVA5's published shares are those of its own result.
    let own = c.result.csmf().csmf();
    for s in &whole.shares {
        assert!((own.fractions()[s.cause] - s.share).abs() < 1e-12);
    }
}

#[test]
fn only_insilicova_has_intervals_and_only_interva_an_undetermined_share() {
    let [a, b] = ALL
        .runs
        .each_ref()
        .map(|c| c.csmf(Group::default(), true).unwrap());
    assert!(a.undetermined.is_some() && a.shares.iter().all(|s| s.spread.is_none()));
    assert!(b.undetermined.is_none());
    let with = b.shares.iter().filter(|s| s.spread.is_some()).count();
    assert_eq!(with, 50, "all but the eleven external causes");
}

#[test]
fn the_files_say_what_the_tables_say() {
    for c in &ALL.runs {
        let t = c.csmf(Group::default(), true).unwrap();
        for percent in [true, false] {
            let mut out = Vec::new();
            csmf_csv(std::slice::from_ref(&t), c, &source(), percent, &mut out).unwrap();
            let (head, rows) = table(&out);
            let at = |n: &str| head.iter().position(|h| h == n).unwrap();
            assert_eq!(rows.len(), 61 + usize::from(t.undetermined.is_some()));
            for (row, s) in rows.iter().zip(&t.shares) {
                let v: f64 = row[at("csmf")].parse().unwrap();
                let v = if percent { v / 100.0 } else { v };
                assert!((v - s.share).abs() < 1e-12);
                assert_eq!(row[at("cause")], s.label);
                assert_eq!(row[at("lower_95")].is_empty(), s.spread.is_none());
                assert!(row[at("accepted_problems")].starts_with("one, with a comma; two"));
                assert_eq!(row[at("data_sha256")], ALL.sheet.sha256);
            }
        }

        let want = Want {
            probabilities: true,
            answers: true,
        };
        let mut out = Vec::new();
        let records = &ALL.checked.records;
        let rows_of = &ALL.converted.rows;
        deaths_csv(c, &source(), &ALL.review, rows_of, records, want, &mut out).unwrap();
        let (head, rows) = table(&out);
        let at = |n: &str| head.iter().position(|h| h == n).unwrap();
        assert_eq!(rows.len(), ALL.sheet.rows.len());
        assert_eq!(head.last().unwrap(), records.indicators().last().unwrap());
        let (mut with, mut sure, mut injuries) = (0, 0, Vec::new());
        for row in &rows {
            let status = row[at("status")].as_str();
            assert_eq!(
                status == "no cause",
                !row[at("why_none")].is_empty(),
                "{row:?}"
            );
            assert_eq!(status == "cause", !row[at("cause1")].is_empty());
            with += usize::from(status != "no cause");
            // InSilicoVA says how sure each probability is, but for injuries.
            for k in 1..=3 {
                let cell = |n: String| row[at(&n)].parse::<f64>().ok();
                if c.sampled().is_none() {
                    assert!(!head.contains(&format!("lower{k}_95")));
                    continue;
                }
                let ends = ["lower", "upper"].map(|e| cell(format!("{e}{k}_95")));
                match (cell(format!("probability{k}")), ends) {
                    (Some(p), [Some(lower), Some(upper)]) => {
                        assert!(lower <= upper && lower - 0.05 < p && p < upper + 0.05);
                        sure += 1;
                    }
                    (Some(_), [None, None]) => injuries.push(row[0].clone()),
                    (None, [None, None]) => {}
                    other => panic!("{other:?}"),
                }
            }
        }
        injuries.dedup();
        match c.sampled() {
            Some(s) => assert!(injuries.len() == s.injuries && sure >= s.in_model),
            None => assert_eq!((injuries.len(), sure), (0, 0)),
        }
        assert_eq!(with, c.deaths(Group::default()));

        let fewer = Want {
            probabilities: false,
            answers: false,
        };
        let mut out = Vec::new();
        deaths_csv(c, &source(), &ALL.review, rows_of, records, fewer, &mut out).unwrap();
        let (head, _) = table(&out);
        let sure = |h: &String| h.starts_with("probability") || h.ends_with("_95");
        assert!(!head.iter().any(sure));

        let mut out = Vec::new();
        probabilities_csv(c, &mut out).unwrap();
        let (head, rows) = table(&out);
        let each = if c.sampled().is_some() { 3 } else { 1 };
        assert_eq!((head.len(), rows.len()), (1 + 61 * each, records.len()));
        for (k, row) in rows.iter().enumerate() {
            let p = c.result.records()[k].probabilities();
            for cause in 0..61 {
                let cells = &row[1 + each * cause..][..each];
                let read: Vec<Option<f64>> = cells.iter().map(|x| x.parse().ok()).collect();
                assert_eq!(read[0], p.map(|p| p[cause]));
                assert_eq!(head[1 + each * cause], c.label(cause));
                if each == 3 {
                    let named = ["lower_95", "upper_95"].map(|n| format!("{} {n}", c.label(cause)));
                    assert_eq!(head[2 + each * cause..][..2], named);
                }
                if each == 3 {
                    let ends = c.interval(k, cause);
                    assert_eq!(read[1..], [ends.map(|e| e[0]), ends.map(|e| e[1])]);
                }
            }
        }
        let text = log(c, &source(), &ALL.review, Duration::from_secs(245));
        assert!(text.contains("Time: 245.0 seconds (4 min 5 s)"));
        assert!(text.contains(&format!(
            "Deaths with a result: {}",
            c.deaths(Group::default())
        )));
        assert!(text.contains("Problem the user went on with: two"));
    }
}

#[test]
fn the_file_with_notes_carries_each_methods_cause() {
    let runs: Vec<&Causes> = ALL.runs.iter().collect();
    let added = Added::new(&ALL.sheet, &ALL.review, &ALL.converted.rows, &runs);
    assert_eq!(added.names, OUR_COLUMNS);
    for (row, cells) in ALL.review.rows.iter().zip(&added.cells) {
        let left_out = row.status == Status::LeftOut;
        for method in 0..2 {
            let [cause, p, all] = &cells[3 + 3 * method..][..3] else {
                unreachable!()
            };
            assert!(!cause.is_empty());
            assert_eq!(
                cause == "none",
                left_out || p.is_empty() && cause != "undetermined"
            );
            if left_out {
                assert!(p.is_empty() && all.is_empty());
                assert!(cells[2].starts_with("Left out:"), "{}", cells[2]);
            }
            if cause != "none" && cause != "undetermined" {
                assert!(all.starts_with(cause.as_str()), "{cause}: {all}");
            }
        }
    }
    // Both forms open again as the user's own data.
    let (mut text, mut book) = (Vec::new(), Vec::new());
    write_csv(&ALL.sheet, &added, &mut text).unwrap();
    let methods = ["InterVA5".to_owned()];
    let out = Cursor::new(&mut book);
    let about = About {
        methods: &methods,
        ..About::default()
    };
    write_xlsx(&ALL.sheet, &ALL.review, &added, about, out).unwrap();
    for file in [text, book] {
        let again = read_bytes("example.csv", &file).unwrap();
        assert_eq!(again.headers, ALL.sheet.headers);
        assert_eq!(again.rows, ALL.sheet.rows);
    }
}

#[test]
fn the_plot_fits_its_page_and_opens_as_a_pdf() {
    for c in &ALL.runs {
        let t = c.csmf(Group::default(), true).unwrap();
        for top in [1, 5, 61, 500] {
            let view = View {
                top,
                percent: true,
                colours: Colours::Viridis,
            };
            let p = plot(&t, view, 640.0, reach([&*t], view, &helvetica), &helvetica);
            assert_eq!(p.rows.len(), top.min(61));
            fits(&p);
            let pdf = p.pdf("Causes of death", &["All deaths".into()]);
            assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
            if let (Some(folder), 5) = (std::env::var_os("AVA_PICTURES"), top) {
                let name = format!("plot-{}.pdf", c.method.name());
                std::fs::write(std::path::Path::new(&folder).join(name), pdf).unwrap();
            }
        }
    }
}

/// A death that InterVA5 leaves undetermined, alone in its group: every share is nothing.
#[test]
fn a_group_without_a_cause_has_a_plain_scale() {
    let mut t = (*ALL.runs[0].csmf(Group::default(), true).unwrap()).clone();
    for s in &mut t.shares {
        s.share = 0.0;
    }
    let view = View {
        top: 3,
        percent: true,
        colours: Colours::Blue,
    };
    let reach = reach([&t], view, &helvetica);
    let p = plot(&t, view, 640.0, reach, &helvetica);
    fits(&p);
    let marks = p.shapes.iter().filter_map(|s| match s {
        Shape::Text {
            side: Side::Middle,
            text,
            ..
        } => Some(text.as_str()),
        _ => None,
    });
    let marks: Vec<&str> = marks.collect();
    assert_eq!(marks, ["0.0%", "0.1%", "0.2%", "0.3%", "0.4%", "0.5%"]);
}

fn fits(p: &Picture) {
    for s in &p.shapes {
        let (left, right) = match s {
            Shape::Bar { x, width, .. } => (*x, x + width),
            Shape::Line { from, to, .. } => (from.0, to.0),
            Shape::Dot { at, radius, .. } => (at.0 - radius, at.0 + radius),
            Shape::Text {
                x,
                side,
                size,
                text,
                ..
            } => {
                let w = helvetica(text, *size);
                match side {
                    Side::Left => (*x, x + w),
                    Side::Middle => (x - w / 2.0, x + w / 2.0),
                    Side::Right => (x - w, *x),
                }
            }
        };
        assert!(left > -1.0 && right < 641.0, "{s:?}");
    }
}

/// The comparison holds what each method says alone, and counts the agreement death by death.
#[test]
fn the_comparison_is_the_two_methods_side_by_side() {
    let [a, b] = &ALL.runs;
    let view = View {
        top: 10,
        percent: true,
        colours: Colours::Blue,
    };
    let mut all = Vec::new();
    for undetermined in [true, false] {
        for g in groups() {
            let Some(both) = compare(a, b, g, undetermined) else {
                assert!(a.deaths(g) == 0 || b.deaths(g) == 0);
                continue;
            };
            let (one, two) = (a.csmf(g, undetermined), b.csmf(g, undetermined));
            let (one, two) = (one.unwrap(), two.unwrap());
            assert_eq!(both.shares.len(), 61);
            for p in &both.shares {
                let of = |t: &Csmf| t.shares.iter().find(|s| s.cause == p.cause).cloned();
                let (x, y) = (of(&one).unwrap(), of(&two).unwrap());
                assert_eq!((p.interva, p.insilico), (x.share, y.share));
                assert_eq!((&p.label, p.spread), (&y.label, y.spread));
            }
            assert!(
                both.shares
                    .windows(2)
                    .all(|w| w[0].interva + w[0].insilico >= w[1].interva + w[1].insilico)
            );
            assert_eq!(both.deaths, [a.deaths(g), b.deaths(g)]);
            assert_eq!(Some(both.undetermined), one.undetermined);
            // The same count from the files' words.
            let mut counts = [0; 3];
            for k in 0..ALL.checked.records.len() {
                if !a.who(k).is_some_and(|w| g.holds(w)) || b.who(k).is_none() {
                    continue;
                }
                let first = |c: &Causes| {
                    let top = c.result.records()[k].assignment().unwrap().causes().first();
                    top.map(|t| c.label(t.cause).to_owned())
                };
                counts[0] += 1;
                counts[1] += usize::from(first(a) == first(b));
                counts[2] += usize::from(first(a).is_none());
            }
            assert_eq!([both.both, both.same, both.open], counts, "{g:?}");
            let p = plot_both(
                &both,
                view,
                640.0,
                reach_of_both([&both], view, &helvetica),
                &helvetica,
            );
            assert_eq!(p.rows.len(), 10);
            fits(&p);
            if undetermined {
                all.push(both);
            }
        }
    }
    let mut out = Vec::new();
    compared_csv(&all, a, b, &source(), true, &mut out).unwrap();
    let (head, rows) = table(&out);
    let at = |n: &str| head.iter().position(|h| h == n).unwrap();
    assert_eq!(rows.len(), 62 * all.len());
    let read = |r: &[String], n: &str| r[at(n)].parse::<f64>().unwrap();
    for (g, rows) in all.iter().zip(rows.chunks(62)) {
        for (p, r) in g.shares.iter().zip(rows) {
            assert_eq!(r[at("cause")], p.label);
            assert!((read(r, "interva5_csmf") - 100.0 * p.interva).abs() < 1e-9);
            assert!((read(r, "insilicova_csmf") - 100.0 * p.insilico).abs() < 1e-9);
            assert_eq!(r[at("insilicova_lower_95")].is_empty(), p.spread.is_none());
            if let Some(s) = p.spread {
                assert!((read(r, "insilicova_lower_95") - 100.0 * s.lower).abs() < 1e-9);
                assert!((read(r, "insilicova_upper_95") - 100.0 * s.upper).abs() < 1e-9);
                assert!(s.lower <= s.upper);
            }
            // How much more InSilicoVA gives.
            let more = 100.0 * (p.insilico - p.interva);
            assert!((read(r, "insilicova_less_interva5") - more).abs() < 1e-9);
        }
        let sum = |n: &str| {
            rows.iter()
                .filter_map(|r| r[at(n)].parse::<f64>().ok())
                .sum::<f64>()
        };
        for n in ["interva5_csmf", "insilicova_csmf"] {
            assert!((sum(n) - 100.0).abs() < 1e-6);
        }
    }

    // Several plots under each other keep their order and stay on the page.
    let reach = reach_of_both(&all[..3], view, &helvetica);
    let parts: Vec<(String, Picture)> = all[..3]
        .iter()
        .map(|g| {
            let picture = plot_both(g, view, 640.0, reach, &helvetica);
            (g.group.title(), picture)
        })
        .collect();
    // A bar of the same length is the same share in each: their scales have the same places.
    let marks = parts.iter().map(|(_, p)| {
        let up = |s: &Shape| match s {
            Shape::Line { from, to, .. } if from.0 == to.0 && to.1 - from.1 > 100.0 => Some(from.0),
            _ => None,
        };
        p.shapes.iter().filter_map(up).collect::<Vec<f32>>()
    });
    let marks: Vec<_> = marks.collect();
    assert!(marks[0].len() > 1 && marks.iter().all(|m| *m == marks[0]));
    let tall: f32 = parts.iter().map(|p| p.1.height).sum();
    let one = Picture::stacked(parts);
    fits(&one);
    assert!(one.height > tall && one.rows.len() == 30);
    assert!(one.rows.windows(2).all(|w| w[0].1 <= w[1].0 + 0.01));
}
