//! The Run page: which method, with which settings; and the run itself, away from the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use ava_core::DataChecksum;
use ava_intake::{Sheet, thousands};
use ava_interva::Level;
use ava_output::{CELLS, Causes, Method, Source, Who, who};
use eframe::egui::{
    Align, Button, ComboBox, DragValue, Frame, Grid, Id, Margin, ProgressBar, RichText, ScrollArea,
    Slider, Ui,
};

use crate::answers::Answers;
use crate::guide::help;
use crate::look;

/// Fewer deaths than this are few for InSilicoVA. pyOpenVA refuses them; AVA warns.
pub const FEW: usize = 100;

/// The settings the user chose, kept when another file is opened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Choice {
    pub method: Method,
    pub interva: ava_interva::Settings,
    pub insilico: ava_insilico::Settings,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            method: Method::InterVa5,
            interva: ava_interva::Settings {
                hiv: Level::Low,
                malaria: Level::Low,
            },
            insilico: ava_insilico::Settings::default(),
        }
    }
}

impl Choice {
    /// Both give the same run. The settings of the other method do not matter.
    pub fn same(&self, other: &Self) -> bool {
        self.method == other.method
            && match self.method {
                Method::InterVa5 => self.interva == other.interva,
                Method::InSilicoVa => self.insilico == other.insilico,
            }
    }
}

/// One finished run.
pub struct Finished {
    pub choice: Choice,
    pub causes: Causes,
    pub source: Source,
    pub took: Duration,
}

/// How far a run is, and the way to stop it.
#[derive(Default)]
pub struct Watch {
    done: AtomicUsize,
    of: AtomicUsize,
    lengthened: AtomicUsize,
    stop: AtomicBool,
    started: Option<Instant>,
}

impl Watch {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Some(Instant::now()),
            ..Self::default()
        })
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    fn heard(&self, p: ava_insilico::Progress) -> bool {
        self.done.store(p.done, Relaxed);
        self.of.store(p.of, Relaxed);
        self.lengthened.store(p.lengthened, Relaxed);
        !self.stop.load(Relaxed)
    }
}

/// Runs a method. `Ok(None)` if the user stopped it.
pub fn run(
    choice: Choice,
    sheet: &Sheet,
    answers: &Answers,
    source: Source,
    watch: &Watch,
) -> Result<Option<Finished>, String> {
    let start = Instant::now();
    let records = &answers.checked.records;
    let who = who(records);
    let out = |k| answers.checked.why_left_out(k);
    let data = DataChecksum::new(sheet.sha256.clone()).map_err(|e| e.to_string())?;
    let work = || match choice.method {
        Method::InterVa5 => ava_interva::run(records, out, choice.interva, data)
            .map(|r| Some(Causes::interva5(r, &who)))
            .map_err(|e| e.to_string()),
        Method::InSilicoVa => {
            let group = |k: usize| who[k].map_or(0, Who::cell);
            let done = ava_insilico::run(records, out, group, CELLS, choice.insilico, data, |p| {
                watch.heard(p)
            });
            match done {
                Ok(r) => Ok(Some(Causes::insilicova(r, &who))),
                Err(ava_insilico::RunError::Stopped) => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    // One processor stays free, so that the window and the rest of the computer go on.
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads((cores - 1).max(1))
        .build()
        .map_err(|e| e.to_string())?;
    let causes = pool.install(work)?;
    Ok(causes.map(|causes| Finished {
        choice,
        causes,
        source,
        took: start.elapsed(),
    }))
}

/// What the user asked for on this page.
pub enum Wish {
    Run,
    Stop,
    Back,
    Results,
    /// Check the file again with the cells changed on the Data page.
    Use,
}

/// Draws the page. `watch` is there while a run goes on.
pub fn show(
    ui: &mut Ui,
    choice: &mut Choice,
    (ready, in_model): (usize, usize),
    watch: Option<&Watch>,
    problem: Option<&str>,
    done: bool,
    edits: usize,
) -> Option<Wish> {
    let mut wish = None;
    ui.heading("Run a method");
    let room = look::room(ui, 52.0);
    ScrollArea::vertical()
        .auto_shrink(false)
        .max_height(room)
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(760.0));
            ui.label(match ready {
                0 => "No death can be analysed until something is put right. The Check answers page says what.".to_owned(),
                1 => "1 death is ready.".to_owned(),
                n => format!("{} deaths are ready.", thousands(n)),
            });
            if edits > 0 && watch.is_none() {
                ui.label(
                    RichText::new("You changed cells that are not in use").family(look::strong()),
                );
                ui.horizontal_wrapped(|ui| {
                    let cells = if edits == 1 {
                        "1 cell".to_owned()
                    } else {
                        format!("{} cells", thousands(edits))
                    };
                    ui.label(format!(
                        "{cells} changed on the Data page would not count in this run."
                    ));
                    let label = "Use the edited data";
                    if help(ui.button(label), label).clicked() {
                        wish = Some(Wish::Use);
                    }
                });
            }
            ui.add_enabled_ui(watch.is_none(), |ui| settings(ui, choice, in_model));
            if let Some(watch) = watch {
                ui.add_space(8.0);
                progress(ui, watch);
                // InterVA5 takes a second or less, even with 50,000 deaths.
                let long = choice.method == Method::InSilicoVa;
                if long && help(ui.button("Stop"), "Stop").clicked() {
                    wish = Some(Wish::Stop);
                }
            }
            if let Some(problem) = problem {
                ui.add_space(8.0);
                ui.label(RichText::new("No result").family(look::strong()));
                ui.label(problem);
            }
            // It stands below the settings, out of sight in a low window: it is shown as it comes.
            let news = match (watch, problem) {
                (Some(w), _) => 1 + u8::from(w.of.load(Relaxed) > 0) + lengthened(w),
                (None, Some(_)) => 4,
                (None, None) => 0,
            };
            let last = Id::unique("what the run page last showed");
            let before: u8 = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(last), news));
            if news != before && news > 0 {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
            look::page_keys(ui);
        });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        let label = format!("Run {}", choice.method.name());
        let text = Button::new(RichText::new(&label).family(look::strong()));
        let few = choice.method == Method::InSilicoVa && too_few(in_model);
        let button = ui.add_enabled(watch.is_none() && ready > 0 && !few, text);
        if help(button, &label).clicked() {
            wish = Some(Wish::Run);
        }
        if help(ui.button("Back to Check answers"), "Back to Check answers").clicked() {
            wish = Some(Wish::Back);
        }
        if done && help(ui.button("Go to Results"), "Go to Results").clicked() {
            wish = Some(Wish::Results);
        }
    });
    wish
}

fn settings(ui: &mut Ui, choice: &mut Choice, in_model: usize) {
    ui.add_space(4.0);
    for (method, about) in [
        (
            Method::InterVa5,
            "Works out each death on its own, with experts' judgements of how often each symptom goes with each cause. Quick, and the same every time.",
        ),
        (
            Method::InSilicoVa,
            "Works out all the deaths together. It learns from your deaths how common each cause is, and says how sure it is. It takes longer.",
        ),
    ] {
        let label = RichText::new(method.name()).family(look::strong());
        help(
            ui.radio_value(&mut choice.method, method, label),
            method.name(),
        );
        ui.indent(method.name(), |ui| ui.label(about));
    }
    ui.add_space(8.0);
    Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(6)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            match choice.method {
                Method::InterVa5 => interva(ui, &mut choice.interva),
                Method::InSilicoVa => insilico(ui, &mut choice.insilico, in_model),
            }
        });
}

fn interva(ui: &mut Ui, settings: &mut ava_interva::Settings) {
    ui.label("How common are these where the deaths happened?");
    Grid::new("levels").spacing([16.0, 8.0]).show(ui, |ui| {
        for (name, level) in [
            ("HIV", &mut settings.hiv),
            ("Malaria", &mut settings.malaria),
        ] {
            let label = ui.label(name);
            let shown = ComboBox::from_id_salt(name)
                .width(300.0)
                .selected_text(meaning(*level))
                .show_ui(ui, |ui| {
                    for l in Level::ALL {
                        ui.selectable_value(level, l, meaning(l));
                    }
                });
            help(shown.response.labelled_by(label.id), name);
            ui.end_row();
        }
    });
    ui.weak("This changes how likely InterVA5 finds these causes from the start. Choose it from what is known of the area, not from this file.");
}

fn meaning(level: Level) -> &'static str {
    match level {
        Level::High => "High: more than 1 death in 100",
        Level::Low => "Low: about 1 death in 1,000",
        Level::VeryLow => "Very low: under 1 death in 10,000",
    }
}

/// With injuries only there is nothing to learn, and InSilicoVA runs.
fn too_few(in_model: usize) -> bool {
    (1..ava_insilico::FEWEST).contains(&in_model)
}

fn insilico(ui: &mut Ui, settings: &mut ava_insilico::Settings, deaths: usize) {
    if too_few(deaths) {
        ui.label(RichText::new("Too few deaths").family(look::strong()));
        ui.label(ava_insilico::RunError::Few(deaths).to_string());
        ui.add_space(6.0);
    } else if (1..FEW).contains(&deaths) {
        ui.label(RichText::new("These are few deaths").family(look::strong()));
        ui.label(format!(
            "InSilicoVA learns from the deaths together, and works best with {FEW} or more that are not from injury. This file has {deaths}. With fewer it runs, but its intervals are wide, and the causes that hardly occur take up more of the deaths. InterVA5 does not depend on the number of deaths."
        ));
        ui.add_space(6.0);
    }
    ui.horizontal(|ui| {
        let label = ui.label("Iterations");
        let slider = Slider::new(&mut settings.iterations, 1000..=40_000).step_by(100.0);
        help(ui.add(slider).labelled_by(label.id), "Iterations");
    });
    help(
        ui.checkbox(
            &mut settings.lengthen,
            "Go on longer if the results have not settled",
        ),
        "Go on longer if the results have not settled",
    );
    ui.horizontal(|ui| {
        let label = ui.label("Seed");
        let seed = DragValue::new(&mut settings.seed).range(0..=999_999_999u64);
        help(ui.add(seed).labelled_by(label.id), "Seed");
        ui.weak("The same seed gives the same results again, on any computer.");
    });
    let usual = ava_insilico::Settings::default();
    ui.add_enabled_ui(*settings != usual, |ui| {
        if help(
            ui.button("Back to the usual settings"),
            "Back to the usual settings",
        )
        .clicked()
        {
            *settings = usual;
        }
    });
}

/// 1 once InSilicoVA goes on longer.
fn lengthened(watch: &Watch) -> u8 {
    u8::from(watch.lengthened.load(Relaxed) > 0)
}

fn progress(ui: &mut Ui, watch: &Watch) {
    let (done, of) = (watch.done.load(Relaxed), watch.of.load(Relaxed));
    if of == 0 {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Working…");
        });
        return;
    }
    let part = done as f32 / of as f32;
    let time = watch.started.map_or(0.0, |s| s.elapsed().as_secs_f32());
    let left = time * (1.0 - part) / part.max(1e-6);
    ui.add(ProgressBar::new(part).text(format!(
        "{} of {} iterations, {} so far, {}",
        thousands(done),
        thousands(of),
        match time as u64 {
            s if s < 60 => format!("{s} s"),
            s => format!("{} min {} s", s / 60, s % 60),
        },
        match left {
            l if l < 1.5 => "nearly done".to_owned(),
            l if l < 90.0 => format!("about {l:.0} seconds left"),
            l => format!("about {:.0} minutes left", l / 60.0),
        }
    )));
    if lengthened(watch) > 0 {
        ui.weak("The results had not settled, so InSilicoVA goes on longer.");
    }
}
