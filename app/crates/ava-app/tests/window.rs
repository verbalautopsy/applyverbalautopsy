//! Drives the whole window without a screen, as a user would.
//!
//! `AVA_PICTURES=<folder>` also saves a picture of each page, light and dark.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ava_app::app::{Ava, Page};
use ava_app::example::EXAMPLES;
use ava_app::guide::{CONTROLS, Topic, control, topics};
use ava_app::results::Tab;
use ava_app::save::What;
use ava_intake::{Sure, instrument, read_bytes};
use ava_output::{Age, Group, Method, Sex, Want};
use eframe::egui::{MissingGlyphPolicy, Theme, accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

fn window(theme: Theme) -> Harness<'static, Ava> {
    Harness::builder()
        .with_size(vec2(1100.0, 720.0))
        .with_theme(theme)
        .build_eframe(|cc| Ava::new(&cc.egui_ctx, "a test", None))
}

/// Lets the worker thread finish and the window show its result.
fn wait(h: &mut Harness<'static, Ava>) {
    for _ in 0..6000 {
        h.step();
        if !h.state().busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!h.state().busy());
    h.run();
}

#[test]
fn the_example_opens_and_a_search_narrows_it() {
    let mut h = window(Theme::Light);
    h.run();
    h.get_by_label("Use the built-in example").click();
    wait(&mut h);
    assert_eq!(h.state().page, Page::Check);
    assert_eq!(h.state().report().unwrap().verdict.sure, Sure::Sure);
    h.get_by_label("WHO 2016, version 1.5 or 1.5.1");
    h.state_mut().page = Page::Data;
    h.run();
    h.get_by_label("111 of 111 interviews, 529 of 529 columns");
    h.get_by_role_and_label(Role::TextInput, "Find a column")
        .click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Find a column")
        .type_text("Id10019");
    h.run();
    h.get_by_label("111 of 111 interviews, 1 of 529 columns");
}

#[test]
fn a_missing_file_is_explained_and_the_window_goes_on() {
    let mut h = window(Theme::Light);
    h.run();
    h.get_by_label("If the file window does not open").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "File").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text("/no/such/file.csv");
    h.run();
    h.get_by_role_and_label(Role::Button, "Open this file")
        .click();
    wait(&mut h);
    h.get_by_label("The file was not opened");
}

#[test]
fn every_page_draws_in_light_and_dark() {
    let folder = std::env::var_os("AVA_PICTURES").map(std::path::PathBuf::from);
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let mut h = window(theme);
        for page in [
            Page::Open,
            Page::Check,
            Page::Answers,
            Page::Data,
            Page::Run,
            Page::Results,
            Page::Compare,
            Page::Guide,
        ] {
            if page == Page::Check {
                h.state_mut().take(ava_app::app::example());
            }
            if page == Page::Answers {
                h.run();
                h.get_by_label("Continue anyway").click();
                h.step();
                wait(&mut h);
                assert_eq!(h.state().page, page);
            }
            if page == Page::Results {
                run_method(&mut h, Method::InSilicoVa);
                run_method(&mut h, Method::InterVa5);
            }
            h.state_mut().page = page;
            h.run();
            if let Some(folder) = &folder {
                let picture = h.render().unwrap();
                picture
                    .save(folder.join(format!("{page:?}-{name}.png")))
                    .unwrap();
            }
        }
    }
}

/// Chooses a method on the Run page and runs it.
fn run_method(h: &mut Harness<'static, Ava>, method: Method) {
    h.state_mut().page = Page::Run;
    h.state_mut().choice.method = method;
    h.run();
    h.get_by_label(&format!("Run {}", method.name())).click();
    h.step();
    wait(h);
    assert_eq!(h.state().page, Page::Results);
    assert!(h.state().finished(method).is_some());
}

/// The example, open and checked, on the page of the answers.
fn checked(theme: Theme) -> Harness<'static, Ava> {
    let mut h = window(theme);
    h.state_mut().take(ava_app::app::example());
    h.run();
    h.get_by_label("Continue anyway").click();
    h.step();
    wait(&mut h);
    h
}

fn picture(h: &mut Harness<'static, Ava>, name: &str) {
    if let Some(folder) = std::env::var_os("AVA_PICTURES").map(PathBuf::from) {
        let file = folder.join(format!("{name}.png"));
        h.render().unwrap().save(file).unwrap();
    }
}

#[test]
fn text_in_any_script_never_stops_the_program() {
    let mut h = window(Theme::Light);
    h.ctx.set_missing_glyph_policy(MissingGlyphPolicy::Tofu);
    h.state_mut().take(read_bytes(
        "የሞት ምክንያት",
        "Id10476,ชื่อ,姓名\nትኩሳት,ไข้,发烧\nبخار,🤒,ज्वर\n".as_bytes(),
    ));
    h.run();
    assert_eq!(h.state().page, Page::Check);
    h.state_mut().page = Page::Data;
    h.run();
}

/// Run by hand, optimised: `cargo test --release -p ava-app --test window -- --ignored --nocapture`.
#[test]
#[ignore = "a timing, not a check"]
fn time_to_draw_a_large_file() {
    use std::fmt::Write as _;
    use std::time::Instant;
    let mut text = (0..530)
        .map(|c| format!("group-Id{c:05}"))
        .collect::<Vec<_>>()
        .join(",");
    for r in 0..50_000 {
        text.push('\n');
        for c in 0..530 {
            let _ = write!(
                text,
                "{}{}",
                if c > 0 { "," } else { "" },
                ["yes", "no", "dk"][(r * 7 + c) % 3]
            );
        }
    }
    let start = Instant::now();
    let sheet = read_bytes("large", text.as_bytes()).unwrap();
    println!(
        "read {} MB in {} ms",
        text.len() / 1_000_000,
        start.elapsed().as_millis()
    );
    let mut h = window(Theme::Light);
    let start = Instant::now();
    h.state_mut().take(Ok(sheet));
    println!("examined in {} ms", start.elapsed().as_millis());
    h.state_mut().page = Page::Data;
    h.run();
    h.hover_at(eframe::egui::pos2(700.0, 400.0));
    let start = Instant::now();
    for _ in 0..200 {
        h.event(eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: vec2(-90.0, -400.0),
            phase: eframe::egui::TouchPhase::Move,
            modifiers: Default::default(),
            source: eframe::egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    println!(
        "one frame while scrolling: {:.2} ms",
        start.elapsed().as_secs_f64() * 5.0
    );
}

#[test]
fn the_example_converts_and_saves_but_never_over_the_users_file() {
    let folder = std::env::temp_dir().join(format!("ava-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("mine.csv");
    std::fs::write(&source, include_bytes!("../assets/example-who2016.csv")).unwrap();
    let mut h = window(Theme::Light);
    h.run();
    h.get_by_label("If the file window does not open").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "File").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "File")
        .type_text(source.to_str().unwrap());
    h.run();
    h.get_by_role_and_label(Role::Button, "Open this file")
        .click();
    h.step();
    wait(&mut h);
    h.get_by_label("Continue anyway").click();
    h.step();
    wait(&mut h);
    assert_eq!(h.state().page, Page::Answers);
    h.get_by_label("104 deaths ready to analyse, 7 left out");
    h.get_by_label_contains("3 interviews were left out");

    let ctx = h.ctx.clone();
    h.state_mut().save_to(&ctx, What::Checked, &source);
    wait(&mut h);
    h.get_by_label_contains("AVA never changes");
    assert_eq!(
        std::fs::read(&source).unwrap(),
        include_bytes!("../assets/example-who2016.csv")
    );

    let other = folder.join("out.csv");
    h.state_mut().save_to(&ctx, What::Converted, &other);
    wait(&mut h);
    h.get_by_label_contains("Saved as");
    let text = std::fs::read_to_string(&other).unwrap();
    assert_eq!(text.lines().count(), 109);

    let book = folder.join("notes.xlsx");
    h.state_mut().save_to(&ctx, What::Workbook, &book);
    wait(&mut h);
    h.get_by_label_contains("Saved as");
    assert!(std::fs::read(&book).unwrap().starts_with(b"PK"));

    h.get_by_label("Save your file with notes…").click();
    h.run();
    h.get_by_label("For Excel, in colour");
    h.key_press(eframe::egui::Key::Escape);
    h.run();
    h.get_by_label("Save other files…").click();
    h.run();
    h.get_by_label("The list of changes");
    h.state_mut().save_to(&ctx, What::Changes, &other);
    wait(&mut h);
    let changes = h.state().answers().unwrap().checked.told().count();
    let text = std::fs::read_to_string(&other).unwrap();
    assert_eq!(text.lines().count(), changes + 1);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The example with its sex column renamed and recoded, one column lost and a row repeated.
fn messy() -> Vec<u8> {
    let text = include_str!("../assets/example-who2016.csv")
        .replacen(
            "consented-deceased_CRVS-info_on_deceased-Id10019",
            "gender",
            1,
        )
        .replacen("-Id10077,", "-Id10077_new,", 1);
    let last = text.lines().nth(5).unwrap().to_owned();
    (text.replace(",female,", ",2,").replace(",male,", ",1,") + &last + "\n").into_bytes()
}

#[test]
fn a_messy_file_stops_until_it_is_corrected() {
    let mut h = window(Theme::Light);
    h.state_mut().take(read_bytes("messy.csv", &messy()));
    h.run();
    assert!(!h.state().report().unwrap().can_go_on());
    h.get_by_label("No interview has a sex that AVA can read");
    for label in ["Match columns to questions (", "Use “consented"] {
        h.get_by_label_contains(label).scroll_to_me();
        h.run();
        h.get_by_label_contains(label).click();
        h.step();
        wait(&mut h);
    }
    h.get_by_label_contains("Match columns to questions (")
        .scroll_to_me();
    h.run();
    h.get_by_label_contains("holds Id10077"); // the panel is still open
    let left = &h.state().report().unwrap().missing;
    assert_eq!(left.len(), 1, "only the sex column is still missing");
    if let Some(folder) = std::env::var_os("AVA_PICTURES").map(std::path::PathBuf::from) {
        h.render()
            .unwrap()
            .save(folder.join("Messy-light.png"))
            .unwrap();
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ava-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn both_methods_run_and_every_result_is_shown_and_saved() {
    let mut h = checked(Theme::Light);
    h.get_by_label("Go on to Run").click();
    h.run();
    assert_eq!(h.state().page, Page::Run);
    h.get_by_label("104 deaths are ready.");
    picture(&mut h, "Run-interva");
    run_method(&mut h, Method::InterVa5);
    h.state_mut().page = Page::Run;
    h.state_mut().choice.method = Method::InSilicoVa;
    h.run();
    picture(&mut h, "Run-insilico");
    run_method(&mut h, Method::InSilicoVa);

    let folder = folder("results");
    let ctx = h.ctx.clone();
    for method in Method::ALL {
        h.state_mut().look.method = method;
        for (tab, name) in Tab::ALL {
            h.state_mut().look.tab = tab;
            h.run();
            picture(&mut h, &format!("Results-{}-{name}", method.name()));
        }
        h.state_mut().look.tab = Tab::Causes;
        let all = Want {
            probabilities: true,
            answers: true,
        };
        for (k, what) in [
            What::Workbook,
            What::Notes,
            What::Csmf,
            What::Plot,
            What::Deaths(all),
            What::Probabilities,
            What::Log,
        ]
        .into_iter()
        .enumerate()
        {
            let file = folder.join(format!("{k}.{}", what.ending()));
            h.state_mut().save_to(&ctx, what, &file);
            wait(&mut h);
            h.get_by_label_contains("Saved as");
            assert!(std::fs::metadata(&file).unwrap().len() > 200, "{what:?}");
            // `AVA_SAMPLES=<folder>` keeps them, to look at.
            if let Some(keep) = std::env::var_os("AVA_SAMPLES").map(PathBuf::from) {
                let name = [
                    "file with causes",
                    "file with causes",
                    "causes",
                    "causes",
                    "each death",
                    "probabilities",
                    "this run",
                ][k];
                let name = format!("{} - {name}.{}", method.name(), what.ending());
                std::fs::copy(&file, keep.join(name)).unwrap();
            }
        }
        let log = std::fs::read_to_string(folder.join("6.txt")).unwrap();
        assert!(log.contains(&format!("Method: {}", method.name())), "{log}");
        assert!(log.contains("Problem the user went on with"), "{log}");
    }
    let notes = std::fs::read_to_string(folder.join("1.csv")).unwrap();
    let head = notes.lines().next().unwrap();
    assert!(head.contains("ava_interva5_cause") && head.contains("ava_insilicova_causes"));

    // The comparison, on its page and in its files.
    h.state_mut().page = Page::Compare;
    h.run();
    picture(&mut h, "Compare");
    let agree = "The most probable cause is the same in";
    assert_eq!(h.query_all_by_label_contains(agree).count(), 3);
    let mut groups = Vec::new();
    for what in [What::BothCsmf, What::BothPlot, What::Csmf, What::Plot] {
        let file = folder.join(format!("groups.{}", what.ending()));
        h.state_mut().save_to(&ctx, what, &file);
        wait(&mut h);
        h.get_by_label_contains("Saved as");
        if what.ending() == "csv" {
            let mut r = csv::Reader::from_path(&file).unwrap();
            let at = r.headers().unwrap().iter().position(|n| n == "sex");
            let sexes = r.records().map(|x| x.unwrap()[at.unwrap()].to_owned());
            groups.push(
                sexes
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>(),
            );
        }
        if let Some(keep) = std::env::var_os("AVA_SAMPLES").map(PathBuf::from) {
            std::fs::copy(&file, keep.join(format!("{what:?}.{}", what.ending()))).unwrap();
        }
    }
    assert_eq!(groups, [["all", "female", "male"]; 2]);

    for age in [None, Some(Age::Adult), Some(Age::Child), Some(Age::Neonate)] {
        for sex in [None, Some(Sex::Female), Some(Sex::Male)] {
            h.state_mut().look.group = Group { sex, age };
            for page in [Page::Results, Page::Compare] {
                h.state_mut().page = page;
                h.run();
            }
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_run_can_be_stopped() {
    let mut h = checked(Theme::Light);
    h.state_mut().page = Page::Run;
    h.state_mut().choice.method = Method::InSilicoVa;
    h.state_mut().choice.insilico.iterations = 40_000;
    h.run();
    h.get_by_label("Run InSilicoVA").click();
    h.step();
    h.step();
    h.get_by_label("Stop").click();
    h.step();
    wait(&mut h);
    h.get_by_label("You stopped the run.");
    assert!(h.state().finished(Method::InSilicoVa).is_none());
}

#[test]
fn the_table_of_who_died_can_be_copied() {
    let mut h = checked(Theme::Light);
    h.state_mut().page = Page::Run;
    h.run();
    h.get_by_label("Run InterVA5").click();
    h.step();
    // It is over in no time, so there is nothing to stop.
    assert!(h.query_by_label("Stop").is_none());
    wait(&mut h);
    h.state_mut().look.tab = Tab::People;
    h.run();
    h.get_by_label("Copy the table").click();
    h.step();
    let commands = &h.output().platform_output.commands;
    let copied = commands.iter().find_map(|c| match c {
        eframe::egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    let copied = copied.expect("nothing was copied");
    let lines: Vec<Vec<&str>> = copied.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(lines[0], ["Who died: Deaths"]);
    assert_eq!(lines[1], ["", "Adult", "Child", "Neonate", "All"]);
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[4][0], "Both");
    assert_eq!(lines[4][4], "104");
}

#[test]
fn an_edit_is_saved_as_a_copy_and_can_be_used() {
    let folder = folder("edits");
    let source = folder.join("mine.csv");
    let example = include_bytes!("../assets/example-who2016.csv");
    std::fs::write(&source, example).unwrap();
    let mut h = window(Theme::Light);
    h.state_mut().take(ava_app::app::example());
    let sex = {
        let sheet = ava_app::app::example().unwrap();
        let mut heads = sheet.headers.iter();
        heads.position(|n| n.ends_with("Id10019")).unwrap()
    };
    h.state_mut().page = Page::Data;
    h.state_mut().edit(0, sex, "undetermined");
    h.run();
    h.get_by_label("1 cell changed, not in use yet.");
    picture(&mut h, "Data-edited");
    let copy = folder.join("copy.csv");
    let ctx = h.ctx.clone();
    h.state_mut().save_to(&ctx, What::Edited, &copy);
    wait(&mut h);
    let copy = ava_intake::read(&copy).unwrap();
    assert_eq!(copy.cell(0, sex), "undetermined");
    assert_eq!(std::fs::read(&source).unwrap(), example);

    h.get_by_label("Use the edited data").click();
    h.step();
    wait(&mut h);
    assert_eq!(h.state().page, Page::Check);
    h.get_by_label("Continue anyway").click();
    h.step();
    wait(&mut h);
    h.get_by_label("103 deaths ready to analyse, 8 left out");

    // The workbook says that it is not the file as it was.
    let book = folder.join("notes.xlsx");
    let ctx = h.ctx.clone();
    h.state_mut().save_to(&ctx, What::Workbook, &book);
    wait(&mut h);
    let key = ava_intake::read_part(&book, Some("Key")).unwrap();
    let mut cells = key.rows.iter().flatten();
    assert!(cells.any(|t| t.starts_with("Row 2, ") && t.ends_with("changed to “undetermined”")));
    std::fs::remove_dir_all(&folder).unwrap();
}

fn two_sheets() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.join("../ava-intake/tests/files/two-sheets.xlsx")
}

#[test]
fn a_correction_cannot_be_made_while_a_method_runs() {
    let mut h = checked(Theme::Light);
    h.state_mut().page = Page::Run;
    h.state_mut().choice.method = Method::InSilicoVa;
    h.run();
    let list = |h: &Harness<'static, Ava>| {
        let node = h.get_by_role_and_label(Role::ComboBox, "Questionnaire");
        node.accesskit_node().is_disabled()
    };
    h.get_by_label("Run InSilicoVA").click();
    h.step();
    h.state_mut().page = Page::Check;
    h.step();
    h.step();
    assert!(h.state().busy() && list(&h));
    let ctx = h.ctx.clone();
    h.state_mut().use_example(&ctx); // nor can another file be opened
    wait(&mut h);
    assert!(h.state().finished(Method::InSilicoVa).is_some());
    h.state_mut().page = Page::Check;
    h.run();
    assert!(!list(&h));
    h.get_by_label_contains("A correction here removes them");
}

#[test]
fn edits_are_never_left_out_in_silence() {
    let mut h = checked(Theme::Light);
    h.state_mut().edit(0, 0, "changed-by-hand");
    h.state_mut().page = Page::Run;
    h.run();
    h.get_by_label("You changed cells that are not in use");
    run_method(&mut h, Method::InterVa5);
    let not = "1 cell changed on the Data page is not in this run";
    let accepted = |h: &Harness<'static, Ava>| {
        let run = h.state().finished(Method::InterVa5).unwrap();
        run.source.accepted.iter().any(|a| a == not)
    };
    assert!(accepted(&h));
    h.state_mut().page = Page::Run;
    h.run();
    h.get_by_label("Use the edited data").click();
    h.run();
    h.get_by_label("Go on without saving").click();
    h.step();
    wait(&mut h);
    h.get_by_label("Continue anyway").click();
    h.step();
    wait(&mut h);
    run_method(&mut h, Method::InterVa5);
    assert!(!accepted(&h));
    let folder = folder("applied");
    let log = folder.join("log.txt");
    let ctx = h.ctx.clone();
    h.state_mut().save_to(&ctx, What::Log, &log);
    wait(&mut h);
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(log.contains("Corrected in AVA: Row 2,"), "{log}");
    assert!(log.contains("changed to “changed-by-hand”"), "{log}");
    // The edited data can still be saved.
    h.state_mut().page = Page::Data;
    h.run();
    h.get_by_label("1 cell changed and in use.");
    h.get_by_label("Save an edited copy…");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn unsaved_work_is_never_thrown_away_without_a_question() {
    let mut h = checked(Theme::Light);
    run_method(&mut h, Method::InterVa5);
    let ctx = h.ctx.clone();
    let deaths = |h: &Harness<'static, Ava>| h.state().finished(Method::InterVa5).is_some();
    h.state_mut().use_example(&ctx);
    h.run();
    h.get_by_label("If you go on, you lose the results.");
    picture(&mut h, "Unsaved");
    h.get_by_label("Stay here").click();
    h.run();
    assert!(deaths(&h) && h.query_by_label("Stay here").is_none());
    // Once saved, there is nothing to ask.
    let folder = folder("asked");
    h.state_mut()
        .save_to(&ctx, What::Csmf, &folder.join("causes.csv"));
    wait(&mut h);
    h.state_mut().use_example(&ctx);
    wait(&mut h);
    assert!(!deaths(&h));
    // An edit counts too, until a copy is saved.
    h.state_mut().edit(0, 0, "x");
    h.state_mut().use_example(&ctx);
    h.run();
    h.get_by_label("If you go on, you lose the cells you changed.");
    h.get_by_label("Go on without saving").click();
    h.step();
    wait(&mut h);
    h.state_mut().use_example(&ctx);
    assert!(h.state().busy());
    wait(&mut h);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Going on with the same file asks too, and saving one method's results is not saving the other's.
#[test]
fn results_are_not_lost_by_a_correction_or_an_edit() {
    let mut h = checked(Theme::Light);
    run_method(&mut h, Method::InterVa5);
    run_method(&mut h, Method::InSilicoVa);
    let ctx = h.ctx.clone();
    let folder = folder("each-kept");
    let runs = |h: &Harness<'static, Ava>| {
        Method::ALL
            .iter()
            .filter(|m| h.state().finished(**m).is_some())
            .count()
    };
    let save = |h: &mut Harness<'static, Ava>, what: What| {
        h.state_mut().save_to(&ctx, what, &folder.join("a"));
        wait(h);
    };
    save(&mut h, What::Csmf);
    let text = {
        save(&mut h, What::Corrections);
        std::fs::read(folder.join("a")).unwrap()
    };
    h.state_mut().edit(0, 0, "x");
    h.state_mut().page = Page::Data;
    h.run();
    h.get_by_label("Use the edited data").click();
    h.run();
    h.get_by_label("If you go on, you lose InterVA5's results.");
    h.get_by_label("Stay here").click();
    h.run();
    assert_eq!(runs(&h), 2);
    h.state_mut().use_corrections(&ctx, &text);
    h.run();
    h.get_by_label("If you go on, you lose InterVA5's results.");
    h.get_by_label("Go on without saving").click();
    h.step();
    wait(&mut h);
    assert_eq!(runs(&h), 0);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_file_of_avas_own_results_is_known_as_one() {
    let mut h = checked(Theme::Light);
    run_method(&mut h, Method::InterVa5);
    let ctx = h.ctx.clone();
    let folder = folder("own-results");
    let path = folder.join("results.csv");
    let want = Want {
        probabilities: true,
        answers: false,
    };
    for what in [What::Csmf, What::Deaths(want), What::Probabilities] {
        h.state_mut().save_to(&ctx, what, &path);
        wait(&mut h);
        let sheet = read_bytes("results.csv", &std::fs::read(&path).unwrap()).unwrap();
        let report = ava_intake::examine(&sheet, &ava_intake::Corrections::default());
        let first = &report.findings[0].title;
        assert!(
            first.contains("results that AVA made"),
            "{what:?}: {first} {:?}",
            &sheet.headers[..6]
        );
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_protected_file_is_not_replaced() {
    let mut h = checked(Theme::Light);
    let ctx = h.ctx.clone();
    let folder = folder("protected");
    let path = folder.join("mine.csv");
    std::fs::write(&path, "mine").unwrap();
    let before = std::fs::metadata(&path).unwrap().permissions();
    let mut locked = before.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).unwrap();
    h.state_mut().save_to(&ctx, What::Converted, &path);
    wait(&mut h);
    h.get_by_label_contains("Not saved.");
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
    std::fs::set_permissions(&path, before).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_second_name_of_the_users_file_does_not_let_it_be_changed() {
    let folder = folder("link");
    let (mine, link) = (folder.join("mine.csv"), folder.join("link.csv"));
    let example = include_bytes!("../assets/example-who2016.csv");
    std::fs::write(&mine, example).unwrap();
    std::fs::hard_link(&mine, &link).unwrap();
    let mut h = window(Theme::Light);
    let ctx = h.ctx.clone();
    h.state_mut().open_file(&ctx, mine.clone());
    wait(&mut h);
    h.get_by_label("Continue anyway").click();
    h.step();
    wait(&mut h);
    h.state_mut().save_to(&ctx, What::Converted, &link);
    wait(&mut h);
    h.get_by_label_contains("Saved as");
    assert_eq!(std::fs::read(&mine).unwrap(), example);
    // A place where nothing can be written is explained, and leaves nothing behind.
    h.state_mut().save_to(&ctx, What::Converted, &folder);
    wait(&mut h);
    h.get_by_label_contains("this is a folder, not a file");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn corrections_can_be_saved_and_used_on_another_file() {
    let mut h = window(Theme::Light);
    h.state_mut().take(read_bytes("messy.csv", &messy()));
    h.run();
    for label in ["Match columns to questions (", "Use “consented"] {
        h.get_by_label_contains(label).scroll_to_me();
        h.run();
        h.get_by_label_contains(label).click();
        h.step();
        wait(&mut h);
    }
    let folder = folder("corrections");
    let file = folder.join("corrections.csv");
    let ctx = h.ctx.clone();
    h.state_mut().save_to(&ctx, What::Corrections, &file);
    wait(&mut h);
    let text = std::fs::read(&file).unwrap();
    h.state_mut().take(read_bytes("messy.csv", &messy()));
    assert_eq!(h.state().report().unwrap().missing.len(), 2);
    h.state_mut().use_corrections(&ctx, &text);
    wait(&mut h);
    assert_eq!(h.state().report().unwrap().missing.len(), 1);
    h.state_mut().use_corrections(&ctx, b"a,b\n");
    h.run();
    h.get_by_label_contains("not a file of corrections");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// In the smallest window every page's buttons can be reached.
#[test]
fn a_small_window_shows_every_button() {
    let mut h = Harness::builder()
        .with_size(vec2(760.0, 480.0))
        .with_theme(Theme::Light)
        .build_eframe(|cc| Ava::new(&cc.egui_ctx, "a test", None));
    h.state_mut().take(ava_app::app::example());
    h.run();
    h.get_by_label("Continue anyway").click();
    h.step();
    wait(&mut h);
    run_method(&mut h, Method::InSilicoVa);
    run_method(&mut h, Method::InterVa5);
    h.state_mut().edit(0, 0, "x");
    for (page, last) in [
        (Page::Check, "Open another file"),
        (Page::Answers, "Go on to Run"),
        (Page::Data, "Undo all edits"),
        (Page::Run, "Go to Results"),
        (Page::Results, "Run again…"),
        (Page::Compare, "Copy the table"),
    ] {
        h.state_mut().page = page;
        h.run();
        picture(&mut h, &format!("Small-{page:?}"));
        let at = h.get_by_label(last).rect();
        assert!(
            at.right() <= 760.0 && at.bottom() <= 480.0,
            "{page:?}: {at:?}"
        );
        let guide = h.get_by_label_contains("Guide").rect();
        let light = h.get_by_label("Light").rect();
        assert!(!guide.intersects(light), "{guide:?} {light:?}");
    }
    // The field at the end of the row of buttons, at every width.
    h.state_mut().page = Page::Data;
    for width in (760..=1160).step_by(80).map(|w| w as f32) {
        h.set_size(vec2(width, 480.0));
        h.run();
        let name = h.get_by_role_and_label(Role::TextInput, "Your name").rect();
        assert!(name.right() <= width, "{width}: {name:?}");
    }
}

/// In the smallest window the results can be seen above the buttons, also during an example.
#[test]
fn a_small_window_shows_the_results() {
    for (which, example) in EXAMPLES.iter().enumerate() {
        let mut h = Harness::builder()
            .with_size(vec2(760.0, 480.0))
            .with_theme(Theme::Light)
            .build_eframe(|cc| Ava::new(&cc.egui_ctx, "a test", None));
        h.state_mut().start(which);
        for k in 0..example.steps.len() {
            h.state_mut().go_to(k);
            ready(&mut h);
            h.run();
            picture(&mut h, &format!("Small-example-{}-{}", which + 1, k + 1));
            for run in Method::ALL.iter().filter_map(|m| h.state().finished(*m)) {
                let known: BTreeSet<_> = run.source.accepted.iter().collect();
                assert_eq!(known.len(), run.source.accepted.len(), "{known:?}");
            }
            let (page, tab) = (h.state().page, h.state().look.tab);
            let (seen, button) = match (page, tab) {
                (Page::Results, Tab::Causes) => ("Causes shown", "Save results…"),
                (Page::Results, Tab::Deaths) => ("Find a death", "Save results…"),
                (Page::Results, Tab::People) => ("Percent of all", "Save results…"),
                (Page::Results, Tab::Run) => ("Deaths with a result", "Save results…"),
                (Page::Compare, _) => ("The most probable cause is", "Save the comparison…"),
                _ => continue,
            };
            h.get_all_by_label_contains(seen)
                .next()
                .unwrap()
                .scroll_to_me();
            h.run();
            let at = h.get_all_by_label_contains(seen).next().unwrap().rect();
            let below = h.get_by_label(button).rect();
            assert!(
                at.top() >= 0.0 && at.bottom() <= below.top(),
                "{page:?} {tab:?}: {at:?} {below:?}"
            );
            for label in ["Run again…", "Copy the table"] {
                if let Some(button) = h.query_by_label(label) {
                    let at = button.rect();
                    assert!(at.right() <= 760.0, "{page:?} {tab:?} {label}: {at:?}");
                }
            }
            let next = h.get_by_label("Back").rect();
            assert!(below.bottom() < next.top() && next.bottom() <= 480.0);
        }
    }
}

#[test]
fn every_example_runs_to_its_end_and_gives_the_file_back() {
    for (which, example) in EXAMPLES.iter().enumerate() {
        let mut h = window(Theme::Light);
        h.state_mut().take(read_bytes("my own", b"Id10019\nmale\n"));
        h.state_mut().start(which);
        let mut before = String::new();
        for k in 0..example.steps.len() {
            ready(&mut h);
            let (step, at, of) = h.state().step().unwrap();
            assert_eq!((at, of), (k, example.steps.len()));
            assert_eq!(h.state().page, step.page);
            let text = h.state().step_text();
            let text = text.unwrap_or_else(|| panic!("{}: {}", example.title, step.title));
            assert!(!text.contains("NaN") && !text.contains('{'), "{text}");
            if std::env::var_os("AVA_PICTURES").is_some() {
                println!("{} {}: {text}\n", which + 1, k + 1);
                picture(&mut h, &format!("Example-{}-{}", which + 1, k + 1));
            }
            // Back shows the step before exactly as it was.
            if k > 0 {
                h.get_by_label("Back").click();
                h.step();
                ready(&mut h);
                assert_eq!(h.state().step_text().unwrap(), before);
                h.get_by_label("Next").click();
                h.step();
                ready(&mut h);
                assert_eq!(h.state().step_text().unwrap(), text);
            }
            before = text;
            let last = k + 1 == example.steps.len();
            h.get_by_label(if last { "Finish" } else { "Next" }).click();
            h.step();
        }
        h.run();
        assert!(h.state().step().is_none());
        h.state_mut().page = Page::Check;
        h.run();
        h.get_by_label_contains("my own");
    }
}

/// Lets the example get its step ready.
fn ready(h: &mut Harness<'static, Ava>) {
    for _ in 0..6000 {
        h.step();
        if !h.state().busy() && h.state().step_text().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run();
}

const CHOOSER: &str = "Choose the column that holds it";

/// The labels of everything on the page that a user can press, choose or type in.
fn labels(h: &Harness<'static, Ava>, into: &mut BTreeSet<String>) {
    for role in [
        Role::Button,
        Role::CheckBox,
        Role::RadioButton,
        Role::ComboBox,
        Role::Slider,
        Role::SpinButton,
        Role::TextInput,
        Role::Link,
        Role::DisclosureTriangle,
    ] {
        for node in h.query_all_by_role(role) {
            let node = node.accesskit_node();
            let label = node.label().unwrap_or_else(|| {
                let by = node.labelled_by().next();
                by.and_then(|n| n.value()).unwrap_or_default()
            });
            let label = label.trim();
            // A list for a missing question carries that question's name.
            let question = instrument::all()
                .iter()
                .any(|i| i.fields.iter().any(|f| f.name == label));
            let chooser = role == Role::ComboBox && question;
            let shown = if chooser { CHOOSER } else { label };
            into.insert(shown.to_owned());
        }
    }
}

/// What the guide need not describe: its own topics, and texts that name what they show.
fn explained(label: &str) -> bool {
    control(label).is_some() || topics().any(|t| t.1 == label)
}

#[test]
fn every_control_is_described_and_every_description_has_its_control() {
    let mut seen = BTreeSet::new();
    let mut h = window(Theme::Light);
    h.run();
    labels(&h, &mut seen);
    h.get_by_label("If the file window does not open").click();
    h.run();
    labels(&h, &mut seen);
    for page in [Page::Check, Page::Data, Page::Results, Page::Compare] {
        h.state_mut().page = page;
        h.run();
        labels(&h, &mut seen);
    }

    // A file with every kind of problem, and its corrections.
    h.state_mut().take(read_bytes("messy.csv", &messy()));
    h.run();
    labels(&h, &mut seen);
    h.state_mut().page = Page::Answers;
    h.run();
    labels(&h, &mut seen);
    h.state_mut().page = Page::Check;
    h.run();
    for part in ["Match columns to questions (", "Use “consented"] {
        h.get_by_label_contains(part).scroll_to_me();
        h.run();
        h.get_by_label_contains(part).click();
        h.step();
        wait(&mut h);
        labels(&h, &mut seen);
    }
    let twice = b"Id10019,a-Id10019,Id10147,x\nmale,male,maybe,1\nfemale,male,yes,2\n";
    h.state_mut().take(read_bytes("twice.csv", twice));
    h.run();
    for part in [
        "Columns that hold the same question",
        "Say what unknown answers mean (",
    ] {
        // The last: a message above may name it too.
        if let Some(found) = h.query_all_by_label_contains(part).last() {
            found.scroll_to_me();
            h.run();
            h.get_all_by_label_contains(part).last().unwrap().click();
            h.run();
            labels(&h, &mut seen);
        }
    }

    // A workbook with two sheets, and work that is not saved.
    h.state_mut().edit(0, 0, "x");
    let ctx = h.ctx.clone();
    h.state_mut().open_file(&ctx, two_sheets());
    h.run();
    labels(&h, &mut seen);
    h.get_by_label("Go on without saving").click();
    h.step();
    wait(&mut h);
    labels(&h, &mut seen);

    // A WHO 2012 file with a column lost, and a file with nothing wrong.
    let who2012 = instrument::by_id("who2012").unwrap();
    let names = who2012.fields.iter().map(|f| f.name);
    let used = who2012.fields.iter().find(|f| f.used && f.is_yes_no());
    let head: Vec<_> = names.filter(|n| *n != used.unwrap().name).collect();
    let row = "1,".repeat(head.len() - 1) + "1\n";
    let text = head.join(",") + "\n" + &row;
    h.state_mut().take(read_bytes("2012.csv", text.as_bytes()));
    h.run();
    h.get_by_label_contains("Match columns to questions (")
        .scroll_to_me();
    h.run();
    h.get_by_label_contains("Match columns to questions (")
        .click();
    h.run();
    labels(&h, &mut seen);
    let example = include_str!("../assets/example-who2016.csv");
    let few: Vec<&str> = example.lines().take(21).collect();
    h.state_mut()
        .take(read_bytes("few.csv", few.join("\n").as_bytes()));
    h.run();
    labels(&h, &mut seen);

    let mut h = checked(Theme::Light);
    labels(&h, &mut seen);
    h.state_mut().page = Page::Results;
    h.run();
    labels(&h, &mut seen);
    h.state_mut().page = Page::Answers;
    h.run();
    for menu in ["Save your file with notes…", "Save other files…"] {
        h.get_by_label(menu).click();
        h.run();
        labels(&h, &mut seen);
        h.key_press(eframe::egui::Key::Escape);
        h.run();
    }
    h.state_mut().page = Page::Data;
    h.state_mut().edit(0, 0, "x");
    h.run();
    labels(&h, &mut seen);
    h.state_mut().open_cell(0, 0);
    h.run();
    labels(&h, &mut seen);
    h.get_by_label("Leave it").click();
    h.run();
    for method in [Method::InSilicoVa, Method::InterVa5] {
        h.state_mut().page = Page::Run;
        h.state_mut().choice.method = method;
        h.run();
        labels(&h, &mut seen);
        h.get_by_label(&format!("Run {}", method.name())).click();
        h.step();
        h.step();
        labels(&h, &mut seen);
        wait(&mut h);
        for (tab, _) in Tab::ALL {
            h.state_mut().look.tab = tab;
            h.run();
            labels(&h, &mut seen);
        }
        h.state_mut().look.tab = Tab::Causes;
        h.run();
    }
    for menu in ["Save results…", "Save your file with causes…"] {
        h.get_by_label(menu).click();
        h.run();
        labels(&h, &mut seen);
        h.key_press(eframe::egui::Key::Escape);
        h.run();
    }
    h.state_mut().page = Page::Compare;
    h.run();
    labels(&h, &mut seen);
    h.get_by_label("Save the comparison…").click();
    h.run();
    labels(&h, &mut seen);
    h.key_press(eframe::egui::Key::Escape);
    h.run();
    for (topic, _) in topics() {
        h.state_mut().page = Page::Guide;
        h.state_mut().topic = topic;
        h.run();
        labels(&h, &mut seen);
        for text in h.query_all_by_role(Role::Label) {
            assert!(text.rect().right() < 1100.0, "{topic:?} runs off the page");
        }
        picture(&mut h, &format!("Guide-{topic:?}"));
    }
    h.state_mut().start(0);
    ready(&mut h);
    labels(&h, &mut seen);
    let last = EXAMPLES[0].steps.len() - 1;
    h.state_mut().go_to(last);
    ready(&mut h);
    labels(&h, &mut seen);

    let missing: Vec<_> = seen.iter().filter(|l| !explained(l)).collect();
    assert!(missing.is_empty(), "no description for {missing:#?}");
    let unused: Vec<_> = CONTROLS
        .iter()
        .filter(|c| c.label != "Method") // its buttons carry the methods' names
        .filter(|c| {
            !seen
                .iter()
                .any(|l| control(l).is_some_and(|x| x.label == c.label))
        })
        .map(|c| c.label)
        .collect();
    assert!(unused.is_empty(), "no control for {unused:#?}");
    assert!(topics().any(|t| t.0 == Topic::About));
}
