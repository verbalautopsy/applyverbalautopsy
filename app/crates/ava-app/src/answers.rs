//! The Check answers page: report 2 (what the conversion and the data check did), and the files
//! they give.

use std::path::PathBuf;
use std::sync::Arc;

use ava_check::{Checked, check};
use ava_core::{RecordSet, Response};
use ava_intake::{Corrections, Finding, Level, Report, Sheet, plural, thousands};
use ava_output::{Review, Status, found};
use ava_transform::{Converted, convert};
use eframe::egui::{Frame, Grid, Margin, RichText, ScrollArea, Sense, Ui, vec2};

use crate::check::{colour, findings};
use crate::guide::help;
use crate::look;
use crate::save::What;

/// The answers as the methods read them, before and after the data check.
pub struct Answers {
    pub converted: Converted,
    pub checked: Checked,
    /// What AVA says of each row of the user's file.
    pub review: Review,
    /// Everything AVA found, for the file it saves.
    pub found: Vec<Finding>,
    totals: Totals,
}

/// What the page shows of all the deaths together, counted once: a large file has millions of
/// answers.
struct Totals {
    ready: usize,
    /// Of these, the ones InSilicoVA learns from.
    in_model: usize,
    /// Yes, no and missing, before and after the check.
    answers: [[usize; 3]; 2],
    rows: [usize; 3],
}

const STATUSES: [(Status, Level, &str); 3] = [
    (Status::Ok, Level::Good, "in order"),
    (Status::Check, Level::Ask, "to look at"),
    (Status::LeftOut, Level::Stop, "left out"),
];

impl Answers {
    pub fn new(sheet: &Sheet, report: &Report, user: &Corrections) -> Result<Arc<Self>, String> {
        let converted = convert(sheet, report, user).map_err(|e| e.to_string())?;
        let checked = check(&converted.records).map_err(|e| e.to_string())?;
        let review =
            Review::new(sheet, report, user, &converted, &checked).map_err(|e| e.to_string())?;
        let totals = Totals {
            ready: checked.records.len() - checked.left_out().len(),
            in_model: ava_insilico::in_model(&checked.records, |k| checked.why_left_out(k)),
            answers: [counts(&converted.records), counts(&checked.records)],
            rows: STATUSES.map(|s| review.count(s.0)),
        };
        Ok(Arc::new(Self {
            totals,
            found: found(report, &converted, &checked),
            converted,
            checked,
            review,
        }))
    }

    /// Something must be put right before the methods can run.
    pub fn stopped(&self) -> bool {
        let all = self.converted.findings.iter().chain(&self.checked.findings);
        self.ready() == 0 || all.into_iter().any(|f| f.level == Level::Stop)
    }

    /// Deaths the methods can use.
    pub fn ready(&self) -> usize {
        self.totals.ready
    }

    /// Of these, the ones InSilicoVA learns from: not from injury.
    pub fn in_model(&self) -> usize {
        self.totals.in_model
    }
}

/// What the user asked for on this page.
pub enum Wish {
    Save(What),
    Back,
    Run,
}

/// Draws the page.
pub fn show(
    ui: &mut Ui,
    name: &str,
    report: &Report,
    done: &Answers,
    saved: Option<&Result<PathBuf, String>>,
    busy: bool,
) -> Option<Wish> {
    let mut wish = None;
    ui.horizontal(|ui| {
        ui.heading("Are the answers sound?");
        if busy {
            ui.spinner();
        }
    });
    let room = look::room(ui, 78.0);
    ScrollArea::vertical()
        .auto_shrink(false)
        .max_height(room)
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0));
            summary(ui, name, report, done);
            let both = [&done.converted.findings[..], &done.checked.findings].concat();
            for level in [Level::Stop, Level::Ask, Level::Note, Level::Good] {
                findings(ui, &both, level);
            }
            look::page_keys(ui);
        });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let mine = RichText::new("Save your file with notes…");
            let menu = ui.menu_button(mine, |ui| {
                for (what, label) in [
                    (What::Workbook, "For Excel, in colour"),
                    (What::Notes, "For any program (CSV)"),
                ] {
                    if help(ui.button(label), label).clicked() {
                        wish = Some(Wish::Save(what));
                        ui.close();
                    }
                }
            });
            help(menu.response, "Save your file with notes…");
            let menu = ui.menu_button("Save other files…", |ui| {
                for (what, label) in [
                    (What::Checked, "The answers after the check"),
                    (What::Converted, "The answers before the check"),
                    (What::Changes, "The list of changes"),
                ] {
                    if help(ui.button(label), label).clicked() {
                        wish = Some(Wish::Save(what));
                        ui.close();
                    }
                }
            });
            help(menu.response, "Save other files…");
        });
        if help(ui.button("Back to Check file"), "Back to Check file").clicked() {
            wish = Some(Wish::Back);
        }
        if done.stopped() {
            ui.weak("No death can be analysed until this is put right.");
        } else {
            let text = RichText::new("Go on to Run").family(look::strong());
            if help(ui.button(text), "Go on to Run").clicked() {
                wish = Some(Wish::Run);
            }
        }
    });
    match saved {
        Some(Ok(path)) => ui.label(format!("Saved as {}", path.display())),
        Some(Err(why)) => ui.label(format!("Not saved. {why}")),
        None => ui.weak("Your file with notes says what is wrong with each interview, and where. You can correct it and open it again."),
    };
    wish
}

/// How many answers are yes, no and missing.
fn counts(records: &RecordSet) -> [usize; 3] {
    let mut n = [0; 3];
    for a in records.records().iter().flat_map(|r| r.responses()) {
        n[match a {
            Response::Yes => 0,
            Response::No => 1,
            Response::Missing => 2,
        }] += 1;
    }
    n
}

fn summary(ui: &mut Ui, name: &str, report: &Report, done: &Answers) {
    let title = report.verdict.candidates.first().map(|c| c.title());
    let (ready, out) = (done.ready(), done.review.count(Status::LeftOut));
    Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(6)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let ready = plural(ready, "death", "deaths");
            let text = match out {
                0 => format!("{ready} ready to analyse"),
                _ => format!("{ready} ready to analyse, {} left out", thousands(out)),
            };
            ui.label(RichText::new(text).family(look::strong()).size(18.0));
            ui.label(format!("{name}, read as {}", title.unwrap_or_default()));
            ui.horizontal(|ui| {
                for ((_, level, text), n) in STATUSES.into_iter().zip(done.totals.rows) {
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                    let ink = colour(level, ui.visuals().dark_mode).0;
                    ui.painter().circle_filled(dot.center(), 5.0, ink);
                    ui.label(format!("{} {text}", thousands(n)));
                    ui.add_space(8.0);
                }
            });
            ui.add_space(6.0);
            let [before, after] = done.totals.answers;
            Grid::new("counts").spacing([36.0, 4.0]).show(ui, |ui| {
                for head in [
                    "The 353 facts about each death",
                    "Converted",
                    "After the check",
                ] {
                    ui.weak(head);
                }
                ui.end_row();
                for (k, what) in ["Yes", "No", "Missing"].iter().enumerate() {
                    ui.label(*what);
                    ui.label(thousands(before[k]));
                    ui.label(thousands(after[k]));
                    ui.end_row();
                }
            });
            ui.weak(
                "Missing means not asked, not known or not answered. AVA never turns it into “no”.",
            );
        });
    ui.add_space(4.0);
}
