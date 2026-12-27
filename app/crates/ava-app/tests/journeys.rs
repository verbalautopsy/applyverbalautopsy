//! Whole journeys, as different people make them: messy files, changed minds, few deaths, no mouse,
//! large letters. Nothing is said that is not so, and no work is lost.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ava_app::app::{Ava, Page};
use ava_app::example::EXAMPLES;
use ava_app::guide::{Topic, topics};
use ava_app::results::Tab;
use ava_app::save::What;
use ava_intake::{Sure, instrument, read_bytes, thousands};
use ava_output::Method;
use eframe::egui::{
    DroppedFile, DroppedFileHandle, Key, Modifiers, Theme, Vec2, ViewportCommand, ViewportEvent,
    ViewportId, accesskit::Role, vec2,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

type Window = Harness<'static, Ava>;

const EXAMPLE: &str = include_str!("../assets/example-who2016.csv");

fn window_of(size: Vec2, zoom: f32) -> Window {
    Harness::builder()
        .with_size(size / zoom)
        .with_pixels_per_point(zoom)
        .with_theme(Theme::Light)
        .build_eframe(|cc| Ava::new(&cc.egui_ctx, "a test", None))
}

fn window() -> Window {
    window_of(vec2(1100.0, 720.0), 1.0)
}

fn wait(h: &mut Window) {
    for _ in 0..24_000 {
        h.step();
        if !h.state().busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!h.state().busy());
    h.run();
}

fn press(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.step();
    wait(h);
}

fn open(text: &[u8], name: &str) -> Window {
    let mut h = window();
    h.state_mut().take(read_bytes(name, text));
    h.run();
    h
}

/// The example, its answers checked.
fn checked() -> Window {
    let mut h = open(EXAMPLE.as_bytes(), "mine.csv");
    press(&mut h, "Continue anyway");
    h
}

fn go(h: &mut Window, page: Page) {
    h.state_mut().page = page;
    h.run();
}

/// Starts a run that takes a while, and leaves it going.
fn long_run(h: &mut Window) {
    h.state_mut().choice.method = Method::InSilicoVa;
    h.state_mut().choice.insilico.iterations = 40_000;
    go(h, Page::Run);
    h.get_by_label("Run InSilicoVA").click();
    h.step();
    h.step();
    assert!(h.state().busy());
}

fn stop(h: &mut Window) {
    h.state_mut().page = Page::Run;
    h.step();
    h.get_by_label("Stop").click();
    h.step();
    wait(h);
}

/// The page moves so that this can be seen above its bottom row.
fn in_sight(h: &mut Window, label: &str) {
    let mut at = eframe::egui::Rect::NOTHING;
    for _ in 0..60 {
        h.step();
        let floor = h.get_by_label_contains("Back to Check answers").rect();
        at = h.get_by_label_contains(label).rect();
        if at.bottom() <= floor.top() {
            return;
        }
    }
    panic!("{label} at {at:?} is out of sight");
}

fn close(h: &mut Window) {
    let views = &mut h.input_mut().viewports;
    let root = views.entry(ViewportId::ROOT).or_default();
    root.events.push(ViewportEvent::Close);
    h.step();
}

/// Whether the window was told to stay open.
fn kept_open(h: &Window) -> bool {
    let all = h.output().viewport_output.values();
    all.flat_map(|v| &v.commands)
        .any(|c| *c == ViewportCommand::CancelClose)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ava-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn picture(h: &mut Window, name: &str) {
    if let Some(folder) = std::env::var_os("AVA_PICTURES").map(PathBuf::from) {
        let file = folder.join(format!("{name}.png"));
        h.render().unwrap().save(file).unwrap();
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("no such file".into())
    }
}

fn drop_files(h: &mut Window, paths: &[&Path]) {
    let all = paths
        .iter()
        .map(|p| Arc::new(Dropped(p.to_path_buf())) as DroppedFileHandle);
    h.input_mut().dropped_files = all.collect();
    h.step();
}

// ---- While AVA works ----

#[test]
fn a_finished_run_leaves_a_reader_where_they_are() {
    let mut h = checked();
    long_run(&mut h);
    h.state_mut().page = Page::Guide;
    wait(&mut h);
    assert!(h.state().finished(Method::InSilicoVa).is_some());
    assert_eq!(h.state().page, Page::Guide);
    go(&mut h, Page::Run);
    h.get_by_label("Go to Results");
}

#[test]
fn the_open_page_does_not_say_reading_while_a_method_runs() {
    let mut h = checked();
    long_run(&mut h);
    h.state_mut().page = Page::Open;
    h.step();
    h.step();
    assert!(h.query_by_label("Reading…").is_none());
    h.get_by_label_contains("A method is running");
    // Nor can a worked example start.
    h.state_mut().page = Page::Guide;
    h.state_mut().topic = Topic::Examples;
    h.step();
    h.step();
    for start in h.get_all_by_label_contains("Start: ") {
        assert!(start.accesskit_node().is_disabled());
    }
    stop(&mut h);
}

#[test]
fn closing_while_a_method_runs_asks_first() {
    let mut h = checked();
    long_run(&mut h);
    close(&mut h);
    assert!(kept_open(&h));
    h.step();
    h.get_by_label("If you close AVA now, you lose the run that is going on.");
    h.get_by_label("Stay here").click();
    h.step();
    assert!(h.state().busy());
    stop(&mut h);
    // With nothing to lose, AVA closes.
    close(&mut h);
    assert!(!kept_open(&h));
}

#[test]
fn a_file_dropped_during_a_run_is_answered() {
    let mut h = checked();
    long_run(&mut h);
    drop_files(&mut h, &[Path::new("/tmp/other.csv")]);
    h.step();
    assert_eq!(h.state().page, Page::Open);
    h.get_by_label_contains("A method is running");
    stop(&mut h);
}

#[test]
fn several_files_dropped_at_once_are_not_one_of_them_in_silence() {
    let mut h = window();
    h.run();
    drop_files(&mut h, &[Path::new("/tmp/a.csv"), Path::new("/tmp/b.csv")]);
    h.run();
    h.get_by_label("The file was not opened");
    h.get_by_label_contains("You dropped 2 files. AVA reads one at a time.");
}

// ---- Work that is not saved ----

/// The example with its sex column under another name.
fn renamed() -> Vec<u8> {
    let sex = "consented-deceased_CRVS-info_on_deceased-Id10019";
    EXAMPLE.replacen(sex, "sex_Id10019x", 1).into_bytes()
}

fn correct(h: &mut Window) {
    for label in ["Match columns to questions (", "Use “sex_"] {
        h.get_by_label_contains(label).scroll_to_me();
        h.run();
        h.get_by_label_contains(label).click();
        h.step();
        wait(h);
    }
}

#[test]
fn corrections_are_not_thrown_away_without_a_question() {
    let mut h = open(&renamed(), "renamed.csv");
    correct(&mut h);
    assert!(h.state().report().unwrap().can_go_on());
    let ctx = h.ctx.clone();
    h.state_mut().use_example(&ctx);
    h.run();
    h.get_by_label("If you go on, you lose your corrections on the Check file page.");
    h.get_by_label("Stay here").click();
    h.run();
    let folder = folder("kept-corrections");
    h.state_mut()
        .save_to(&ctx, What::Corrections, &folder.join("c.csv"));
    wait(&mut h);
    h.state_mut().use_example(&ctx);
    h.step();
    assert!(h.query_by_label("Stay here").is_none());
    wait(&mut h);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_change_after_a_saved_copy_is_not_said_to_be_saved() {
    let mut h = open(EXAMPLE.as_bytes(), "mine.csv");
    h.state_mut().edit(0, 0, "one");
    go(&mut h, Page::Data);
    let folder = folder("stale");
    let ctx = h.ctx.clone();
    h.state_mut()
        .save_to(&ctx, What::Edited, &folder.join("copy.csv"));
    wait(&mut h);
    h.get_by_label_contains("Saved as");
    h.state_mut().edit(1, 0, "two");
    h.run();
    assert!(h.query_by_label_contains("Saved as").is_none());
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A cell changed after a run is in neither the results nor the files, and the pages say so.
#[test]
fn a_change_after_a_run_is_said_not_to_count() {
    let mut h = checked();
    go(&mut h, Page::Run);
    press(&mut h, "Run InterVA5");
    let not = "1 cell changed on the Data page is not in use here";
    assert!(h.query_by_label_contains(not).is_none());
    h.state_mut().edit(0, 0, "x");
    for page in [Page::Results, Page::Answers] {
        go(&mut h, page);
        h.get_by_label_contains(not);
    }
}

#[test]
fn a_double_click_on_a_cell_is_enough_to_type() {
    let mut h = open(b"Id10019,Id10147\n,yes\nmale,no\n", "small.csv");
    go(&mut h, Page::Data);
    h.state_mut().open_cell(0, 0);
    h.run();
    h.event(eframe::egui::Event::Text("female".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.get_by_label("1 cell changed, not in use yet.");
}

// ---- Files that people bring ----

fn records(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut r = csv::Reader::from_reader(text.as_bytes());
    let head = r.headers().unwrap().iter().map(str::to_owned).collect();
    let rows = r.records();
    let rows = rows.map(|x| x.unwrap().iter().map(str::to_owned).collect());
    (head, rows.collect())
}

fn written(delimiter: u8, head: &[String], rows: &[Vec<String>]) -> Vec<u8> {
    let mut w = csv::WriterBuilder::new()
        .delimiter(delimiter)
        .from_writer("\u{feff}".as_bytes().to_vec());
    w.write_record(head).unwrap();
    rows.iter().for_each(|r| w.write_record(r).unwrap());
    w.into_inner().unwrap()
}

/// A district health officer's export from Kobo: groups before a slash, semicolons, a byte mark,
/// “Yes” and “No” with capitals, Kobo's own columns at the end, and an empty line.
#[test]
fn a_kobo_export_goes_from_the_file_to_the_results() {
    let (head, mut rows) = records(EXAMPLE);
    let mut head: Vec<String> = head.iter().map(|h| h.replace('-', "/")).collect();
    head.extend(["_id", "_uuid", "_submission_time", "_validation_status"].map(String::from));
    for (k, row) in rows.iter_mut().enumerate() {
        for cell in row.iter_mut() {
            match cell.as_str() {
                "yes" => *cell = "Yes".into(),
                "no" => *cell = "No".into(),
                _ => {}
            }
        }
        row.extend([
            (1000 + k).to_string(),
            format!("uuid-{k}"),
            "2026-12-01T10:00:00".into(),
            String::new(),
        ]);
    }
    let mut text = written(b';', &head, &rows);
    text.extend(b"\n");
    let mut h = open(&text, "kobo.csv");
    assert_eq!(h.state().report().unwrap().verdict.sure, Sure::Sure);
    press(&mut h, "Continue anyway");
    h.get_by_label("104 deaths ready to analyse, 7 left out");
    press(&mut h, "Go on to Run");
    press(&mut h, "Run InterVA5");
    let run = h.state().finished(Method::InterVa5).unwrap();
    // The same causes as from the file it was made from.
    let mut usual = checked();
    go(&mut usual, Page::Run);
    press(&mut usual, "Run InterVA5");
    let usual = usual.state().finished(Method::InterVa5).unwrap();
    let all = Default::default();
    assert_eq!(run.causes.csmf(all, true), usual.causes.csmf(all, true));
}

/// Yes and no in another language are put right once, for every question.
#[test]
fn answers_in_french_are_explained_once() {
    let text = EXAMPLE.replace(",yes", ",oui").replace(",no,", ",non,");
    let mut h = open(text.as_bytes(), "oui.csv");
    let strange = h.state().report().unwrap().strange.len();
    assert!(strange > 0, "AVA does not know “oui”");
    let title = "Say what unknown answers mean (";
    h.get_by_label_contains(title).scroll_to_me();
    h.run();
    h.get_by_label_contains(title).click();
    h.run();
    for (word, code) in [("“oui”", "yes"), ("“non”", "no")] {
        let list = |h: &Window| -> Option<Vec2> {
            let all = h.query_all_by_role(Role::ComboBox);
            let mut all = all.filter(|n| {
                let by = n.accesskit_node().labelled_by().next();
                by.and_then(|b| b.value()).is_some_and(|v| v.contains(word))
            });
            all.next().map(|n| {
                n.click();
                n.rect().center().to_vec2()
            })
        };
        assert!(list(&h).is_some(), "{word}");
        h.run();
        let choice = h.get_all_by_label(code).last().unwrap();
        choice.click();
        h.step();
        wait(&mut h);
    }
    let left = h.state().report().unwrap();
    assert!(left.can_go_on());
    let words = |s: &&ava_intake::Strange| s.value == "oui" || s.value == "non";
    assert_eq!(left.strange.iter().filter(words).count(), 0);
}

fn who2012() -> Vec<u8> {
    let i = instrument::by_id("who2012").unwrap();
    let mut head = vec!["ID".to_owned()];
    head.extend(
        i.fields
            .iter()
            .filter(|f| f.name != "ID")
            .map(|f| f.name.to_owned()),
    );
    let mut rows = Vec::new();
    for k in 0..30_usize {
        let cell = |name: &String| -> String {
            let f = i.field(&name.to_lowercase()).map(|f| &i.fields[f]);
            match name.as_str() {
                "ID" => format!("d{k}"),
                "1A110" => ["male", "female"][k % 2].into(),
                "1A240" => (20 + k).to_string(),
                _ => match f {
                    Some(f) if f.used && f.is_yes_no() && !name.starts_with("1A") => {
                        // Few answers are yes, as in life.
                        let n = name.bytes().map(usize::from).sum::<usize>();
                        ["yes", "no", "no", "no"][(n + 3 * k) % 4].into()
                    }
                    _ => String::new(),
                },
            }
        };
        rows.push(head.iter().map(cell).collect());
    }
    written(b',', &head, &rows)
}

/// Someone with a file from the older questionnaire.
#[test]
fn a_who_2012_file_goes_to_the_results_and_says_what_it_lacks() {
    let mut h = open(&who2012(), "old.csv");
    let report = h.state().report().unwrap();
    assert!(report.can_go_on(), "{:?}", report.findings);
    assert_eq!(report.instrument().unwrap().id, "who2012");
    let go_on = if report.asks() {
        "Continue anyway"
    } else {
        "Continue"
    };
    press(&mut h, go_on);
    assert_eq!(h.state().page, Page::Answers);
    h.get_by_label_contains("WHO 2012 does not ask about");
    picture(&mut h, "Journey-2012-answers");
    press(&mut h, "Go on to Run");
    press(&mut h, "Run InterVA5");
    assert!(h.state().finished(Method::InterVa5).is_some());
}

/// AVA opens the answers it saved, and gives the same causes.
#[test]
fn a_converted_file_of_avas_own_opens_again() {
    let mut h = checked();
    let ctx = h.ctx.clone();
    let folder = folder("again");
    let path = folder.join("checked.csv");
    h.state_mut().save_to(&ctx, What::Checked, &path);
    wait(&mut h);
    go(&mut h, Page::Run);
    press(&mut h, "Run InterVA5");
    let csmf = |h: &Window| {
        let run = h.state().finished(Method::InterVa5).unwrap();
        run.causes.csmf(Default::default(), true).unwrap()
    };
    let before = csmf(&h);
    let mut h = window();
    h.state_mut().open_file(&ctx, path);
    wait(&mut h);
    let label = if h.state().report().unwrap().asks() {
        "Continue anyway"
    } else {
        "Continue"
    };
    press(&mut h, label);
    go(&mut h, Page::Run);
    press(&mut h, "Run InterVA5");
    assert_eq!(csmf(&h), before);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn files_that_cannot_be_used_are_explained() {
    for (name, text) in [
        ("empty.csv", ""),
        ("one word.csv", "hello"),
        ("a list.csv", "name,phone\nx,1\n"),
        ("only names.csv", EXAMPLE.lines().next().unwrap()),
    ] {
        let h = open(text.as_bytes(), name);
        let told = h.query_by_label("The file was not opened").is_some()
            || !h.state().report().unwrap().can_go_on();
        assert!(told, "{name}");
        if h.state().page == Page::Check {
            let button = h.get_all_by_label_contains("Continue").next().unwrap();
            assert!(button.accesskit_node().is_disabled(), "{name}");
            h.get_by_label_contains("Put right what is in red");
        }
    }
}

#[test]
fn a_file_without_consent_is_never_used() {
    let (head, mut rows) = records(EXAMPLE);
    let at = head.iter().position(|h| h.ends_with("Id10013")).unwrap();
    rows.iter_mut().for_each(|r| r[at] = "no".into());
    let h = open(&written(b',', &head, &rows), "no.csv");
    assert!(!h.state().report().unwrap().can_go_on());
}

// ---- Few deaths ----

fn some_of_the_example(n: usize) -> Window {
    let (head, rows) = records(EXAMPLE);
    let mut h = open(&written(b',', &head, &rows[..n]), "few.csv");
    let label = if h.state().report().unwrap().asks() {
        "Continue anyway"
    } else {
        "Continue"
    };
    press(&mut h, label);
    go(&mut h, Page::Run);
    h
}

#[test]
fn too_few_deaths_for_insilicova_are_told_before_a_run() {
    let mut h = some_of_the_example(12);
    h.state_mut().choice.method = Method::InSilicoVa;
    h.run();
    h.get_by_label("Too few deaths");
    let button = h.get_by_label("Run InSilicoVA");
    assert!(button.accesskit_node().is_disabled());
    h.state_mut().choice.method = Method::InterVa5;
    h.run();
    press(&mut h, "Run InterVA5");
}

#[test]
fn one_death_is_written_as_one() {
    let (_, rows) = records(EXAMPLE);
    let n = (1..rows.len()).find(|n| {
        let h = some_of_the_example(*n);
        h.state().answers().unwrap().ready() == 1
    });
    let mut h = some_of_the_example(n.unwrap());
    h.get_by_label("1 death is ready.");
    press(&mut h, "Run InterVA5");
    h.get_by_label_contains("1 death in ");
    assert!(h.query_by_label_contains("1 deaths").is_none());
    for (tab, _) in Tab::ALL {
        h.state_mut().look.tab = tab;
        h.run();
    }
}

/// Results asked for too early lead to what comes first, at once.
#[test]
fn results_before_the_answers_say_what_comes_first() {
    let mut h = open(EXAMPLE.as_bytes(), "mine.csv");
    h.get_by_label_contains("Results").click();
    h.step();
    h.step();
    h.get_by_label_contains("First look at the report on the Check file page");
}

// ---- Students, and the worked examples ----

fn ready(h: &mut Window) {
    for _ in 0..24_000 {
        h.step();
        if !h.state().busy() && h.state().step_text().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run();
}

#[test]
fn an_example_tells_the_truth_after_the_student_tries_something() {
    let mut h = window();
    h.state_mut().start(1);
    ready(&mut h);
    let usual = h.state().step_text().unwrap();
    assert!(
        usual.contains("the usual settings, 4,000 iterations and seed 1"),
        "{usual}"
    );
    h.state_mut().choice.insilico.iterations = 1000;
    h.state_mut().choice.insilico.seed = 7;
    h.run();
    press(&mut h, "Run InSilicoVA");
    let other = h.state().step_text().unwrap();
    assert!(
        other.contains("with 1,000 iterations and seed 7"),
        "{other}"
    );
    // The next step speaks of the usual run again.
    h.get_by_label("Next").click();
    h.step();
    ready(&mut h);
    let run = h.state().finished(Method::InSilicoVa).unwrap();
    assert_eq!(run.choice.insilico, ava_insilico::Settings::default());
}

#[test]
fn a_stopped_example_stays_stopped_and_can_go_on() {
    let mut h = window();
    h.state_mut().start(1);
    for _ in 0..24_000 {
        h.state_mut().page = Page::Run;
        h.step();
        if h.query_by_label("Stop").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    in_sight(&mut h, "Stop");
    h.get_by_label("Stop").click();
    h.step();
    wait(&mut h);
    let run = h.state().finished(Method::InSilicoVa);
    assert!(run.is_none(), "the run began again by itself");
    h.get_by_label_contains("The example could not go on: You stopped the run.");
    h.state_mut().go_to(0);
    ready(&mut h);
    assert!(h.state().step_text().is_some());
}

/// The messages name the part of the page that helps, and only what is there.
#[test]
fn messages_say_what_is_missing_and_offer_what_there_is() {
    let (head, rows) = records(EXAMPLE);
    let without = |end: &str| {
        let keep: Vec<usize> = (0..head.len())
            .filter(|&c| !head[c].ends_with(end))
            .collect();
        let take =
            |r: &Vec<String>| -> Vec<String> { keep.iter().map(|&c| r[c].clone()).collect() };
        written(
            b',',
            &take(&head),
            &rows.iter().map(take).collect::<Vec<_>>(),
        )
    };
    let h = open(&without("Id10019"), "no sex.csv");
    h.get_by_label("No interview has a sex that AVA can read");
    assert!(h.query_by_label_contains("an age").is_none());

    let spoilt = |end: &str, value: &str| {
        let at = head.iter().position(|h| h.ends_with(end)).unwrap();
        let mut rows = rows.clone();
        rows.iter_mut().for_each(|r| r[at] = value.into());
        let h = open(&written(b',', &head, &rows), "spoilt.csv");
        let list = h
            .query_by_label_contains("Say what unknown answers mean (")
            .is_some();
        let told = h
            .query_by_label_contains("unless you say what they mean")
            .is_some();
        assert_eq!(list, told, "{end}");
        (list, h)
    };
    // A question with fixed answers, and one with a number.
    assert!(spoilt("Id10147", "perhaps").0);
    let (offered, h) = spoilt("Id10148", "a while");
    if !offered {
        h.get_by_label_contains("You can correct them on the Data page");
    }
}

/// The Guide's numbers of rules are those of the check.
#[test]
fn the_guide_counts_the_rules_as_they_are() {
    let table = include_str!("../../../data/check/rules.csv");
    let rules: Vec<Vec<&str>> = table
        .lines()
        .skip(1)
        .map(|r| r.split(',').collect())
        .collect();
    let own = rules
        .iter()
        .filter(|r| r[1] == "dont_ask" && r[5] == "none")
        .count();
    let some = rules
        .iter()
        .filter(|r| !["all", "none"].contains(&r[5]))
        .count();
    let words = format!(
        "The check uses the rules published with InterVA5, {} of them after some adjustments. Most follow the questionnaire, but {own} remove answers it allows, and {some} more match it only at some ages.",
        thousands(rules.len()),
    );
    let mut parts = ava_app::guide::ANSWERS.parts.iter();
    assert!(parts.any(|p| p.1.starts_with(&words)), "{words}");
}

#[test]
fn about_says_how_to_cite() {
    let mut h = window();
    h.state_mut().topic = Topic::About;
    go(&mut h, Page::Guide);
    h.get_by_label("Please cite AVA, and the paper of each method you ran.");
    for doi in [
        "zenodo.25070919",
        "s12916-019-1333-6",
        "01621459.2016.1152191",
    ] {
        h.get_by_label_contains(doi);
    }
}

/// On a small screen the run's progress and “Stop” stand below the settings.
#[test]
fn a_small_window_shows_that_a_run_goes_on() {
    let mut h = window_of(vec2(760.0, 480.0), 1.0);
    h.state_mut()
        .take(read_bytes("mine.csv", EXAMPLE.as_bytes()));
    h.run();
    press(&mut h, "Continue anyway");
    long_run(&mut h);
    in_sight(&mut h, "Stop");
    h.get_by_label("Stop").click();
    h.step();
    wait(&mut h);
    in_sight(&mut h, "You stopped the run.");
}

// ---- No mouse, and large letters ----

/// Tab and the space bar go from the file to the results.
#[test]
fn a_first_session_needs_no_mouse() {
    let mut h = window();
    h.run();
    for label in [
        "Use the built-in example",
        "Continue anyway",
        "Go on to Run",
        "Run InterVA5",
    ] {
        let mut reached = false;
        for _ in 0..80 {
            h.key_press(Key::Tab);
            h.run();
            if h.get_by_label(label).accesskit_node().is_focused() {
                reached = true;
                break;
            }
        }
        assert!(reached, "{label}");
        h.key_press(Key::Space);
        h.step();
        wait(&mut h);
    }
    assert!(h.state().finished(Method::InterVa5).is_some());
}

#[test]
fn page_down_moves_the_page() {
    let mut h = window();
    h.state_mut().page = Page::Guide;
    h.state_mut().topic = Topic::Controls;
    h.run();
    let top = |h: &Window| {
        h.get_by_label("The page where you choose a file.")
            .rect()
            .top()
    };
    let before = top(&h);
    h.key_press(Key::PageDown);
    h.run();
    assert!(top(&h) < before - 300.0);
    h.key_press(Key::PageUp);
    h.run();
    assert!((top(&h) - before).abs() < 1.0);

    let mut h = checked();
    go(&mut h, Page::Check);
    let top = |h: &Window| h.get_by_label("Please look at this").rect().top();
    let before = top(&h);
    h.key_press(Key::PageDown);
    h.run();
    assert!(top(&h) < before);
}

/// With letters half as large again, each page's buttons are still in the window, in the usual
/// window and in one that fills an old laptop's screen.
#[test]
fn large_letters_leave_every_button_in_reach() {
    for (size, zoom) in [
        (vec2(1100.0, 720.0), 1.5),
        (vec2(1366.0, 700.0), 1.5),
        (vec2(1520.0, 960.0), 2.0),
        (vec2(760.0, 480.0), 1.2),
    ] {
        let mut h = window_of(size, zoom);
        let room = size / zoom;
        h.state_mut()
            .take(read_bytes("mine.csv", EXAMPLE.as_bytes()));
        h.run();
        press(&mut h, "Continue anyway");
        h.state_mut().choice.insilico.iterations = 400;
        for method in [Method::InSilicoVa, Method::InterVa5] {
            h.state_mut().choice.method = method;
            go(&mut h, Page::Run);
            press(&mut h, &format!("Run {}", method.name()));
        }
        for (page, last) in [
            (Page::Check, "Open another file"),
            (Page::Answers, "Go on to Run"),
            (Page::Data, "Find in rows"),
            (Page::Run, "Go to Results"),
            (Page::Results, "Run again…"),
            (Page::Compare, "Copy the table"),
        ] {
            go(&mut h, page);
            picture(&mut h, &format!("Zoom-{}-{zoom}-{page:?}", size.x));
            let at = h.get_all_by_label(last).next().unwrap().rect();
            assert!(
                at.right() <= room.x && at.bottom() <= room.y,
                "{size} {zoom} {page:?}: {at:?}"
            );
        }
    }
}

/// Ctrl and + make the letters larger, as the guide says.
#[test]
fn the_keys_for_larger_letters_work() {
    let mut h = window();
    h.run();
    let before = h.ctx.zoom_factor();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
    h.run();
    assert!(h.ctx.zoom_factor() > before);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    assert_eq!(h.ctx.zoom_factor(), before);
}

/// Pictures for a person to look at.
#[test]
fn pages_in_a_large_and_a_small_window() {
    for (size, name) in [
        (vec2(1920.0, 1080.0), "Large"),
        (vec2(760.0, 480.0), "Smallest"),
    ] {
        let mut h = window_of(size, 1.0);
        h.run();
        picture(&mut h, &format!("{name}-Open"));
        h.state_mut()
            .take(read_bytes("mine.csv", EXAMPLE.as_bytes()));
        h.run();
        press(&mut h, "Continue anyway");
        h.state_mut().choice.insilico.iterations = 400;
        for method in Method::ALL {
            h.state_mut().choice.method = method;
            go(&mut h, Page::Run);
            press(&mut h, &format!("Run {}", method.name()));
        }
        for page in [
            Page::Check,
            Page::Answers,
            Page::Data,
            Page::Run,
            Page::Compare,
        ] {
            go(&mut h, page);
            picture(&mut h, &format!("{name}-{page:?}"));
        }
        for (tab, _) in Tab::ALL {
            h.state_mut().look.tab = tab;
            go(&mut h, Page::Results);
            picture(&mut h, &format!("{name}-Results-{tab:?}"));
        }
        for (topic, _) in topics() {
            h.state_mut().topic = topic;
            go(&mut h, Page::Guide);
            picture(&mut h, &format!("{name}-Guide-{topic:?}"));
            for text in h.query_all_by_role(Role::Label) {
                let words = text.accesskit_node().value();
                assert!(text.rect().right() <= size.x, "{name} {topic:?}: {words:?}");
            }
        }
        assert_eq!(EXAMPLES.len(), 4);
    }
}
