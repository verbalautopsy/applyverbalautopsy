//! The Check page: report 1 (plan section 2a), and the user's corrections.

use std::path::PathBuf;

use ava_intake::instrument::{self, Instrument, Kind};
use ava_intake::{Corrections, Finding, Level, Report, Role, Sheet, Sure, plural};
use eframe::egui::{
    Button, CollapsingHeader, Color32, ComboBox, CornerRadius, Frame, Margin, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Ui, vec2,
};

use crate::guide::help;
use crate::look;

/// What the user asked for on this page.
pub enum Wish {
    /// Read another sheet of the workbook.
    Part(String),
    /// Save the corrections, or use some that were saved.
    Save,
    Use,
    /// Examine the file again with the changed corrections.
    Again,
    Continue,
    AnotherFile,
}

/// What the page has to know besides the file and the report.
pub struct Known<'a> {
    pub busy: bool,
    /// There are results, which a correction removes.
    pub results: bool,
    /// AVA knows where the file is, and can read it again.
    pub source: bool,
    /// What came of using saved corrections.
    pub told: Option<&'a str>,
    pub saved: Option<&'a Result<PathBuf, String>>,
}

#[derive(Default)]
pub struct CheckView {
    find_missing: String,
}

pub fn colour(level: Level, dark: bool) -> (Color32, &'static str) {
    let (light, on_dark, word) = match level {
        Level::Stop => (0x00B4_2318, 0x00F9_7066, "Must be put right"),
        Level::Ask => (0x00B5_4708, 0x00FD_B022, "Please look at this"),
        Level::Note => (0x0052_5F7A, 0x009D_AEC9, "Good to know"),
        Level::Good => (0x0006_7647, 0x0047_CD89, "Fine"),
    };
    let c = if dark { on_dark } else { light };
    let [_, r, g, b] = u32::to_be_bytes(c);
    (Color32::from_rgb(r, g, b), word)
}

impl CheckView {
    /// Draws the page. The corrections are changed in place; the wish says what to do next.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        sheet: &Sheet,
        report: &Report,
        user: &mut Corrections,
        known: Known,
    ) -> Option<Wish> {
        let busy = known.busy;
        let mut wish = None;
        let before = user.clone();
        ui.horizontal(|ui| {
            ui.heading("What is this file?");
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
                verdict(ui, sheet, report);
                if known.source {
                    wish = part(ui, sheet, busy);
                }
                if known.results {
                    ui.label("There are results. A correction here removes them: save them first.");
                }
                ui.add_enabled_ui(!busy, |ui| choices(ui, sheet, report, user));
                for level in [Level::Stop, Level::Ask, Level::Note, Level::Good] {
                    findings(ui, &report.findings, level);
                }
                // While something is being worked out, a change would be lost or remove its result.
                ui.add_enabled_ui(!busy, |ui| {
                    if let Some(i) = report.instrument() {
                        self.columns(ui, sheet, report, i, user);
                        answers(ui, report, i, user);
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if *user != Corrections::default() {
                            let label = "Undo all my corrections";
                            if help(ui.button(label), label).clicked() {
                                *user = Corrections::default();
                            }
                            let label = "Save my corrections…";
                            if help(ui.button(label), label).clicked() {
                                wish = Some(Wish::Save);
                            }
                        }
                        let label = "Use saved corrections…";
                        if help(ui.button(label), label).clicked() {
                            wish = Some(Wish::Use);
                        }
                    });
                    if let Some(told) = known.told {
                        ui.label(told);
                    }
                });
                look::page_keys(ui);
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let label = if report.asks() {
                "Continue anyway"
            } else {
                "Continue"
            };
            let button = Button::new(RichText::new(label).family(look::strong()));
            let button = ui.add_enabled(report.can_go_on() && !busy, button);
            if help(button, label).clicked() {
                wish = Some(Wish::Continue);
            }
            if help(ui.button("Open another file"), "Open another file").clicked() {
                wish = Some(Wish::AnotherFile);
            }
            ui.weak(if !report.can_go_on() {
                "Put right what is in red to go on, or correct the file and open it again."
            } else if report.asks() {
                "You can correct things here, correct the file and open it again, or go on."
            } else {
                "The file is ready for the next step."
            });
        });
        match known.saved {
            Some(Ok(path)) => drop(ui.label(format!("Saved as {}", path.display()))),
            Some(Err(why)) => drop(ui.label(format!("Not saved. {why}"))),
            None => {}
        }
        if before != *user {
            wish = Some(Wish::Again);
        }
        wish
    }

    /// Matching columns to questions.
    fn columns(
        &mut self,
        ui: &mut Ui,
        sheet: &Sheet,
        report: &Report,
        instrument: &'static Instrument,
        user: &mut Corrections,
    ) {
        if report.missing.is_empty() && user.columns.is_empty() {
            return;
        }
        let free: Vec<usize> = report.suggestions.iter().map(|s| s.0).collect();
        let title = format!(
            "Match columns to questions ({} missing)",
            report.missing.len()
        );
        panel("columns", title).show(ui, |ui| {
            if !user.columns.is_empty() {
                let mut undo = None;
                for (&c, name) in &user.columns {
                    ui.horizontal(|ui| {
                        if help(ui.small_button("Undo"), "Undo").clicked() {
                            undo = Some(c);
                        }
                        ui.label(match name {
                            Some(name) => format!("“{}” holds {name}", sheet.headers[c]),
                            None => format!("“{}” is not a question", sheet.headers[c]),
                        });
                    });
                }
                if let Some(c) = undo {
                    user.columns.remove(&c);
                }
            }
            ui.horizontal(|ui| {
                let label = ui.label("Find a question");
                let field = TextEdit::singleline(&mut self.find_missing).desired_width(180.0);
                help(ui.add(field).labelled_by(label.id), "Find a question");
            });
            let find = self.find_missing.trim().to_lowercase();
            let shown: Vec<usize> = report
                .missing
                .iter()
                .copied()
                .filter(|&f| instrument.fields[f].name.to_lowercase().contains(&find))
                .collect();
            for &f in shown.iter().take(25) {
                let name = instrument.fields[f].name;
                let likely = report
                    .suggestions
                    .iter()
                    .find(|s| s.1 == Some(f))
                    .map(|s| s.0);
                ui.horizontal(|ui| {
                    let label = ui.add_sized([130.0, 24.0], eframe::egui::Label::new(name));
                    let text = "Choose the column that holds it";
                    let list = ComboBox::from_id_salt(("column", f))
                        .selected_text(text)
                        .width(320.0)
                        .show_ui(ui, |ui| {
                            for &c in likely
                                .iter()
                                .chain(free.iter().filter(|c| Some(**c) != likely))
                            {
                                if ui.selectable_label(false, named(sheet, c)).clicked() {
                                    user.columns.insert(c, Some(name.to_owned()));
                                }
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    help(list, text);
                    let title = likely.map(|c| (c, format!("Use “{}”", named(sheet, c))));
                    if let Some((c, title)) = title
                        && help(ui.button(&title), &title).clicked()
                    {
                        user.columns.insert(c, Some(name.to_owned()));
                    }
                });
            }
            if shown.len() > 25 {
                ui.weak(format!(
                    "{} more. Type part of a name to find one.",
                    shown.len() - 25
                ));
            }
        });
        let twice: Vec<usize> = (0..report.columns.len())
            .filter(|&c| {
                let Role::Question(f) = report.columns[c].role else {
                    return false;
                };
                report
                    .columns
                    .iter()
                    .filter(|o| o.role == Role::Question(f))
                    .count()
                    > 1
            })
            .collect();
        if !twice.is_empty() {
            ui.collapsing("Columns that hold the same question", |ui| {
                for c in twice {
                    ui.horizontal(|ui| {
                        if help(ui.small_button("Not a question"), "Not a question").clicked() {
                            user.columns.insert(c, None);
                        }
                        ui.label(&sheet.headers[c]);
                    });
                }
            });
        }
    }
}

/// A part that opens and closes, and stays open when the number in its title changes.
fn panel(id: &'static str, title: String) -> CollapsingHeader<'static> {
    CollapsingHeader::new(title).id_salt(id)
}

fn verdict(ui: &mut Ui, sheet: &Sheet, report: &Report) {
    let v = &report.verdict;
    let title = v.candidates.first().map(|c| c.title());
    let (text, level) = match (v.sure, title) {
        (Sure::Sure, Some(t)) if v.told => (format!("{t} (your choice)"), Level::Good),
        (Sure::Sure, Some(t)) => (t, Level::Good),
        (Sure::Unsure, Some(t)) => (format!("Probably {t}"), Level::Ask),
        _ => ("AVA does not recognise this file".to_owned(), Level::Stop),
    };
    let (ink, _) = colour(level, ui.visuals().dark_mode);
    Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(Stroke::new(1.0, ink))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).family(look::strong()).size(18.0));
            ui.label(format!(
                "{}: {}, {}",
                sheet.name,
                plural(sheet.rows.len(), "interview", "interviews"),
                plural(sheet.headers.len(), "column", "columns")
            ));
            for why in &v.reasons {
                ui.weak(why);
            }
        });
    ui.add_space(4.0);
}

/// Which sheet of the workbook to read.
fn part(ui: &mut Ui, sheet: &Sheet, busy: bool) -> Option<Wish> {
    let now = sheet.part.as_ref()?;
    let mut chosen = now.clone();
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label("Sheet");
            let list = ComboBox::from_id_salt("sheet")
                .selected_text(now)
                .width(190.0)
                .show_ui(ui, |ui| {
                    for name in [now]
                        .into_iter()
                        .chain(sheet.others.iter().map(|o| &o.name))
                    {
                        ui.selectable_value(&mut chosen, name.clone(), name);
                    }
                });
            help(list.response.labelled_by(label.id), "Sheet");
        });
    });
    (chosen != *now).then_some(Wish::Part(chosen))
}

fn choices(ui: &mut Ui, sheet: &Sheet, report: &Report, user: &mut Corrections) {
    ui.horizontal_wrapped(|ui| {
        let label = ui.label("Questionnaire");
        let mut chosen = user.instrument.as_ref().map(|i| i.0.clone());
        let shown = |id: &Option<String>| {
            id.as_deref()
                .and_then(instrument::by_id)
                .map_or("As AVA found it", |i| i.title)
        };
        let list = ComboBox::from_id_salt("questionnaire")
            .selected_text(shown(&chosen))
            .width(160.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, "As AVA found it");
                for i in instrument::all() {
                    ui.selectable_value(&mut chosen, Some(i.id.to_owned()), i.title);
                }
            })
            .response
            .labelled_by(label.id);
        help(list, "Questionnaire");
        if chosen.as_deref() != user.instrument.as_ref().map(|i| i.0.as_str()) {
            user.instrument = chosen.map(|id| (id, String::new()));
        }
        ui.add_space(12.0);
        versions(ui, report, user);
        let label = ui.label("Interview IDs");
        let name = |c: Option<usize>| c.map_or("Row numbers".into(), |c| named(sheet, c));
        let list = ComboBox::from_id_salt("ids")
            .selected_text(name(user.id_column.unwrap_or(report.id_column)))
            .width(190.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut user.id_column, None, "As AVA found it");
                ui.selectable_value(&mut user.id_column, Some(None), "Row numbers");
                for c in report.suggestions.iter().map(|s| s.0).take(200) {
                    ui.selectable_value(&mut user.id_column, Some(Some(c)), named(sheet, c));
                }
            })
            .response
            .labelled_by(label.id);
        help(list, "Interview IDs");
    });
    ui.add_space(4.0);
}

/// The version, where it can matter.
fn versions(ui: &mut Ui, report: &Report, user: &mut Corrections) {
    let Some(best) = report.verdict.candidates.first() else {
        return;
    };
    let i = best.instrument;
    if i.versions.len() < 2 {
        return;
    }
    let label = ui.label("Version");
    let mut chosen = user
        .instrument
        .as_ref()
        .map_or("", |i| i.1.as_str())
        .to_owned();
    let before = chosen.clone();
    let list = ComboBox::from_id_salt("version")
        .selected_text(if chosen.is_empty() {
            "As AVA found it"
        } else {
            &chosen
        })
        .width(120.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, String::new(), "As AVA found it");
            for v in &i.versions {
                ui.selectable_value(&mut chosen, (*v).to_owned(), *v);
            }
        })
        .response
        .labelled_by(label.id);
    help(list, "Version");
    if chosen != before {
        user.instrument = match (&user.instrument, chosen.is_empty()) {
            (None, true) => None,
            _ => Some((i.id.to_owned(), chosen)),
        };
    }
    ui.add_space(12.0);
}

/// The findings of one level, under its heading.
pub fn findings(ui: &mut Ui, all: &[Finding], level: Level) {
    let list: Vec<&Finding> = all.iter().filter(|f| f.level == level).collect();
    if list.is_empty() {
        return;
    }
    let (ink, word) = colour(level, ui.visuals().dark_mode);
    ui.add_space(6.0);
    ui.label(RichText::new(word).family(look::strong()).color(ink));
    for f in list {
        ui.horizontal_top(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, ink);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                if f.detail.is_empty() {
                    ui.label(&f.title);
                } else {
                    ui.label(RichText::new(&f.title).family(look::strong()));
                    ui.label(&f.detail);
                }
                if !f.examples.is_empty() {
                    ui.weak(format!("For example: {}", f.examples.join("; ")));
                }
            });
        });
    }
}

/// Saying what unknown values mean.
fn answers(ui: &mut Ui, report: &Report, instrument: &'static Instrument, user: &mut Corrections) {
    let list: Vec<_> = report
        .strange
        .iter()
        .filter(|s| instrument.fields[s.field].kind == Kind::One)
        .collect();
    if list.is_empty() && user.answers.is_empty() {
        return;
    }
    panel(
        "answers",
        format!("Say what unknown answers mean ({})", list.len()),
    )
    .show(ui, |ui| {
        let mut undo = None;
        for (key, code) in &user.answers {
            ui.horizontal(|ui| {
                if help(ui.small_button("Undo"), "Undo").clicked() {
                    undo = Some(key.clone());
                }
                let field = instrument.field(&key.0).map(|f| instrument.fields[f].name);
                let place = field.map_or("every question".to_owned(), |f| format!("question {f}"));
                ui.label(format!("“{}” means {code} in {place}", key.1));
            });
        }
        if let Some(key) = undo {
            user.answers.remove(&key);
        }
        for s in list.iter().take(25) {
            let field = &instrument.fields[s.field];
            let value = s.value.trim().to_lowercase();
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 24.0], eframe::egui::Label::new(field.name));
                let seen: String = s.value.chars().take(30).collect();
                let text = format!("“{seen}” ({}) means", plural(s.count, "time", "times"));
                let label = ui.label(&text);
                let list = ComboBox::from_id_salt(("answer", s.field, &s.value))
                    .selected_text("Choose")
                    .show_ui(ui, |ui| {
                        for code in &field.codes {
                            if ui.selectable_label(false, *code).clicked() {
                                // Yes and no mean the same in every question.
                                let place = if field.is_yes_no() { "*" } else { field.name };
                                user.answers.insert(
                                    (place.to_lowercase(), value.clone()),
                                    (*code).to_owned(),
                                );
                            }
                        }
                    })
                    .response
                    .labelled_by(label.id);
                help(list, &text);
            });
        }
        if list.len() > 25 {
            ui.weak(format!("{} more, less frequent.", list.len() - 25));
        }
    });
}

/// A column's name, or its place if it has none.
fn named(sheet: &Sheet, column: usize) -> String {
    match sheet.headers[column].trim() {
        "" => format!("Column {} (no name)", column + 1),
        name => name.to_owned(),
    }
}
