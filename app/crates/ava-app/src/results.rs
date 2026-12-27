//! The Results page: the causes' shares as a plot and a table, each death's causes, who the deaths
//! were, and how the run went.

use std::path::PathBuf;
use std::sync::Arc;

use ava_intake::{Sheet, plural, thousands};
use ava_output::{
    Age, Causes, Colours, Csmf, Group, Ink, Method, Picture, Sex, Shape, Side, View, Want,
    deaths_csv, in_words, plot, reach, written,
};
use eframe::egui::{
    Align2, Color32, ComboBox, CornerRadius, FontFamily, FontId, Frame, Grid, Margin, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, TextStyle, Ui, pos2, vec2,
};

use crate::answers::Answers;
use crate::guide::help;
use crate::look;
use crate::run::Finished;
use crate::save::What;
use crate::table::TableView;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Causes,
    Deaths,
    People,
    Run,
}

impl Tab {
    pub const ALL: [(Tab, &str); 4] = [
        (Tab::Causes, "Causes"),
        (Tab::Deaths, "Each death"),
        (Tab::People, "Who died"),
        (Tab::Run, "This run"),
    ];
}

/// How the table of who died is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    Counts,
    Row,
    Column,
    Total,
}

impl Of {
    const ALL: [(Of, &str); 4] = [
        (Of::Counts, "Deaths"),
        (Of::Row, "Percent of each sex"),
        (Of::Column, "Percent of each age group"),
        (Of::Total, "Percent of all"),
    ];
}

/// What the user chose to see.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub method: Method,
    pub tab: Tab,
    pub group: Group,
    /// Both sexes together, then the women, then the men. Only while no sex is chosen.
    pub by_sex: bool,
    pub undetermined: bool,
    pub view: View,
    pub want: Want,
    pub of: Of,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            method: Method::InterVa5,
            tab: Tab::Causes,
            group: Group::default(),
            by_sex: true,
            undetermined: true,
            view: View {
                top: 10,
                percent: true,
                colours: Colours::Blue,
            },
            want: Want {
                probabilities: true,
                answers: false,
            },
            of: Of::Counts,
        }
    }
}

impl Look {
    /// The groups to show, one after the other.
    pub fn groups(&self) -> Vec<Group> {
        match self.by_sex && self.group.sex.is_none() {
            true => self.group.by_sex().to_vec(),
            false => vec![self.group],
        }
    }
}

/// The table of each death, made once for a run.
#[derive(Default)]
pub struct Deaths {
    of: Option<Arc<Finished>>,
    sheet: Sheet,
    table: TableView,
}

impl Deaths {
    fn make(&mut self, run: &Arc<Finished>, answers: &Answers) {
        if self.of.as_ref().is_some_and(|r| Arc::ptr_eq(r, run)) {
            return;
        }
        self.sheet = sheet(run, answers).unwrap_or_default();
        self.table = TableView::new(&self.sheet);
        self.of = Some(run.clone());
    }
}

/// The file with each death's causes as a table, without the columns that say where it is from.
fn sheet(run: &Finished, answers: &Answers) -> Result<Sheet, csv::Error> {
    let want = Want {
        probabilities: true,
        answers: false,
    };
    let mut text = Vec::new();
    let made = deaths_csv(
        &run.causes,
        &run.source,
        &answers.review,
        &answers.converted.rows,
        &answers.checked.records,
        want,
        &mut text,
    );
    if made.is_err() {
        return Ok(Sheet::default());
    }
    let mut reader = csv::Reader::from_reader(&text[..]);
    let head = reader.headers()?.clone();
    let last = head.iter().position(|h| h == "why_none");
    let keep = last.map_or(head.len(), |k| k + 1);
    let nice = |cell: &str| match cell.parse::<f64>() {
        Ok(p) if cell.contains('.') => format!("{p:.3}"),
        _ => cell.to_owned(),
    };
    let mut rows: Vec<csv::StringRecord> = Vec::new();
    for r in reader.records() {
        let r = r?;
        let cells = r.iter().take(keep).enumerate();
        // The ID stays as it is.
        rows.push(
            cells
                .map(|(c, v)| if c == 0 { v.to_owned() } else { nice(v) })
                .collect(),
        );
    }
    Ok(Sheet {
        headers: head.iter().take(keep).map(str::to_owned).collect(),
        numbers: (1..=rows.len()).collect(),
        rows,
        ..Sheet::default()
    })
}

/// What the user asked for on this page.
pub enum Wish {
    Save(What),
    Run,
}

/// How many deaths, how long it took, and the settings that matter to a reader. “This run” has
/// them all.
pub fn in_short(run: &Finished) -> String {
    let causes = &run.causes;
    let seed = causes.result.metadata().seed();
    let settings = match (causes.sampled(), seed) {
        (Some(s), Some(seed)) => format!("{} iterations, seed {seed}", thousands(s.iterations)),
        _ => causes.settings(),
    };
    let deaths = plural(causes.deaths(Group::default()), "death", "deaths");
    format!("{deaths} in {} · {settings}", in_words(run.took))
}

/// Draws the page for the runs there are.
pub fn show(
    ui: &mut Ui,
    look: &mut Look,
    runs: &[Arc<Finished>],
    deaths: &mut Deaths,
    answers: &Answers,
    saved: Option<&Result<PathBuf, String>>,
    busy: bool,
) -> Option<Wish> {
    let Some(first) = runs.first() else {
        ui.heading("Results");
        ui.label("No method has been run on these deaths yet.");
        let go = help(ui.button("Go to Run"), "Go to Run").clicked();
        return go.then_some(Wish::Run);
    };
    let found = runs.iter().find(|r| r.causes.method == look.method);
    let run = found.unwrap_or(first);
    look.method = run.causes.method;

    let room = look::room(ui, 78.0);
    if look::low(ui) {
        ScrollArea::vertical()
            .auto_shrink(false)
            .max_height(room)
            .show(ui, |ui| {
                head(ui, look, runs, run, busy);
                match look.tab {
                    Tab::Causes => {
                        choices(ui, look, true, run.causes.method == Method::InterVa5);
                        each_group(ui, look, &run.causes);
                    }
                    Tab::Deaths => {
                        deaths.make(run, answers);
                        // The table scrolls by itself.
                        let size = vec2(ui.available_width(), (room - 20.0).clamp(150.0, 300.0));
                        ui.allocate_ui(size, |ui| each(ui, deaths));
                    }
                    Tab::People => people(ui, look, &run.causes),
                    Tab::Run => this_run(ui, run),
                }
                // The table of each death has its own.
                if look.tab != Tab::Deaths {
                    look::page_keys(ui);
                }
            });
    } else {
        head(ui, look, runs, run, busy);
        let room = look::room(ui, 78.0);
        ui.allocate_ui(vec2(ui.available_width(), room), |ui| {
            ui.set_min_height(room);
            let area = ScrollArea::vertical().auto_shrink(false);
            match look.tab {
                Tab::Causes => {
                    choices(ui, look, true, run.causes.method == Method::InterVa5);
                    area.show(ui, |ui| {
                        each_group(ui, look, &run.causes);
                        look::page_keys(ui);
                    });
                }
                Tab::Deaths => {
                    deaths.make(run, answers);
                    each(ui, deaths);
                }
                Tab::People => people(ui, look, &run.causes),
                Tab::Run => drop(area.show(ui, |ui| {
                    this_run(ui, run);
                    look::page_keys(ui);
                })),
            }
        });
    }
    ui.separator();
    let mut wish = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!busy, |ui| {
            save_menu(ui, look, &mut wish);
        });
        if matches!(look.tab, Tab::Causes | Tab::People) {
            let copy = help(ui.button("Copy the table"), "Copy the table");
            if copy.clicked() && look.tab == Tab::People {
                let lines = people_lines(look.of, &run.causes);
                let name = Of::ALL.iter().find(|(of, _)| *of == look.of);
                let title = format!("Who died: {}", name.map_or("", |(_, n)| n));
                let heads: Vec<&str> = lines[0].iter().map(String::as_str).collect();
                ui.ctx().copy_text(tabbed(&title, &heads, &lines[1..]));
            } else if copy.clicked() {
                let all = look.groups().into_iter();
                let all = all.filter_map(|g| run.causes.csmf(g, look.undetermined));
                let all = all.map(|c| {
                    let title = title(&c, look.view.percent);
                    tabbed(&title, &heads(&c), &lines(&c, look.view))
                });
                ui.ctx().copy_text(all.collect::<Vec<_>>().join("\n"));
            }
        }
        if help(ui.button("Run again…"), "Run again…").clicked() {
            wish = Some(Wish::Run);
        }
    });
    said(
        ui,
        saved,
        "The log says which method, settings and data the results came from. Save it with them.",
    );
    wish
}

/// The page's title, how the run went in short, and the tabs.
fn head(ui: &mut Ui, look: &mut Look, runs: &[Arc<Finished>], run: &Finished, busy: bool) {
    ui.horizontal(|ui| {
        ui.heading("Results");
        ui.add_space(12.0);
        if runs.len() > 1 {
            for r in runs {
                let m = r.causes.method;
                let text = RichText::new(m.name()).family(look::strong());
                help(ui.selectable_value(&mut look.method, m, text), "Method");
            }
        } else {
            ui.label(RichText::new(look.method.name()).family(look::strong()));
        }
        // In a narrow window the settings are on “This run” only.
        let all = in_short(run);
        let short = all.split(" · ").next().unwrap_or_default();
        let size = TextStyle::Body.resolve(ui.style()).size;
        let room = ui.available_width() - if busy { 30.0 } else { 0.0 };
        ui.weak(if room < measured(ui, &all, size) + 4.0 {
            short
        } else {
            &all
        });
        if busy {
            ui.spinner();
        }
    });
    let n = run.source.accepted.len();
    if n > 0 {
        let s = if n == 1 { "a problem" } else { "problems" };
        ui.label(format!("You went on with {s}: {}.", run.source.accepted()));
    }
    // “This run” says it itself, and what to do.
    if run.causes.unsettled().is_some() && look.tab != Tab::Run {
        ui.label("InSilicoVA's results have not settled. See “This run” before you use them.");
    }
    ui.horizontal(|ui| {
        for (tab, name) in Tab::ALL {
            help(ui.selectable_value(&mut look.tab, tab, name), name);
        }
    });
    ui.separator();
}

/// What came of the last save, or a hint before there is one.
pub fn said(ui: &mut Ui, saved: Option<&Result<PathBuf, String>>, hint: &str) {
    match saved {
        Some(Ok(path)) => ui.label(format!("Saved as {}", path.display())),
        Some(Err(why)) => ui.label(format!("Not saved. {why}")),
        None => ui.weak(hint),
    };
}

fn save_menu(ui: &mut Ui, look: &mut Look, wish: &mut Option<Wish>) {
    let strong = |t: &str| RichText::new(t).family(look::strong());
    let menu = ui.menu_button(strong("Save results…"), |ui| {
        let want = look.want;
        for (what, label) in [
            (What::Csmf, "The table of causes (CSV)"),
            (What::Plot, "The plot (PDF)"),
            (What::Deaths(want), "Each death's causes (CSV)"),
            (
                What::Probabilities,
                "Every probability of every death (CSV)",
            ),
            (What::Log, "The log of the run (text)"),
        ] {
            if help(ui.button(label), label).clicked() {
                *wish = Some(Wish::Save(what));
                ui.close();
            }
            if matches!(what, What::Deaths(_)) {
                ui.indent("want", |ui| {
                    for (on, label) in [
                        (&mut look.want.probabilities, "with their probabilities"),
                        (&mut look.want.answers, "with the answers the method read"),
                    ] {
                        help(ui.checkbox(on, label), label);
                    }
                });
            }
        }
    });
    help(menu.response, "Save results…");
    save_file_menu(ui, wish);
}

/// The menu with the user's own file, which has both methods' causes.
pub fn save_file_menu(ui: &mut Ui, wish: &mut Option<Wish>) {
    let menu = ui.menu_button("Save your file with causes…", |ui| {
        for (what, label) in [
            (What::Workbook, "For Excel, in colour"),
            (What::Notes, "For any program (CSV)"),
        ] {
            if help(ui.button(label), label).clicked() {
                *wish = Some(Wish::Save(what));
                ui.close();
            }
        }
    });
    help(menu.response, "Save your file with causes…");
}

/// The choices of what the plots and tables show. `colour` where the plot has one the user can
/// choose, and `undetermined` where InterVA5's shares are there.
pub fn choices(ui: &mut Ui, look: &mut Look, colour: bool, undetermined: bool) {
    let v = &mut look.view;
    ui.horizontal_wrapped(|ui| {
        let label = ui.label("Causes shown");
        let slider = Slider::new(&mut v.top, 1..=ava_insilico::CAUSES);
        help(ui.add(slider).labelled_by(label.id), "Causes shown");
        help(ui.radio_value(&mut v.percent, true, "Percent"), "Percent");
        help(
            ui.radio_value(&mut v.percent, false, "Proportion"),
            "Proportion",
        );
        if !colour {
            return;
        }
        let label = ui.label("Colour");
        let shown = ComboBox::from_id_salt("colours")
            .width(90.0)
            .selected_text(v.colours.name())
            .show_ui(ui, |ui| {
                for c in Colours::ALL {
                    ui.selectable_value(&mut v.colours, c, c.name());
                }
            });
        help(shown.response.labelled_by(label.id), "Colour");
    });
    ui.horizontal_wrapped(|ui| {
        let label = ui.label("Age");
        let age = |a: Option<Age>| match a {
            None => "All ages".to_owned(),
            Some(a) => format!("{} ({})", capital(a.word()), a.meaning()),
        };
        let shown = ComboBox::from_id_salt("age")
            .width(210.0)
            .selected_text(age(look.group.age))
            .show_ui(ui, |ui| {
                for a in [None].into_iter().chain(Age::ALL.map(Some)) {
                    ui.selectable_value(&mut look.group.age, a, age(a));
                }
            });
        help(shown.response.labelled_by(label.id), "Age");
        let label = ui.label("Sex");
        let name = |(sex, each): (Option<Sex>, bool)| match sex {
            Some(s) => capital(s.word()),
            None if each => "Both, then each".to_owned(),
            None => "Both together".to_owned(),
        };
        let mut now = (look.group.sex, look.by_sex && look.group.sex.is_none());
        let shown = ComboBox::from_id_salt("sex")
            .width(120.0)
            .selected_text(name(now))
            .show_ui(ui, |ui| {
                let each = [(None, true), (None, false)].into_iter();
                for s in each.chain(Sex::ALL.map(|s| (Some(s), false))) {
                    if ui.selectable_value(&mut now, s, name(s)).changed() {
                        (look.group.sex, look.by_sex) = s;
                    }
                }
            });
        help(shown.response.labelled_by(label.id), "Sex");
        if undetermined {
            let label = "Count uncertain deaths as undetermined";
            help(ui.checkbox(&mut look.undetermined, label), label);
        }
    });
}

/// How wide a text is on the screen.
pub fn measured(ui: &Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let laid = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::BLACK);
    laid.size().x
}

/// What stands above a group's plot.
pub fn title(csmf: &Csmf, percent: bool) -> String {
    let n = thousands(csmf.deaths);
    let s = if csmf.deaths == 1 { "" } else { "s" };
    let left = csmf.undetermined.filter(|u| *u > 0.0);
    let left = left.map(|u| format!(", {} undetermined", written(u, percent)));
    let group = csmf.group.title();
    format!("{group}: {n} death{s}{}", left.unwrap_or_default())
}

/// The plot and the table of each group.
fn each_group(ui: &mut Ui, look: &Look, causes: &Causes) {
    let view = look.view;
    let groups: Vec<_> = look.groups();
    let groups = groups
        .into_iter()
        .map(|g| (g, causes.csmf(g, look.undetermined)));
    let groups: Vec<_> = groups.collect();
    if groups.iter().all(|g| g.1.is_none()) {
        ui.add_space(12.0);
        ui.label("There is no death in this group.");
        return;
    }
    // One scale for all of them.
    let measure = |t: &str, size: f32| measured(ui, t, size);
    let reach = reach(groups.iter().filter_map(|g| g.1.as_deref()), view, &measure);
    let width = ui.available_width().min(860.0);
    for (k, (group, csmf)) in groups.iter().enumerate() {
        if k > 0 {
            ui.add_space(22.0);
        }
        let strong = |t: String| RichText::new(t).family(look::strong()).size(16.0);
        let Some(csmf) = csmf else {
            ui.label(strong(format!("{}: no deaths", group.title())));
            continue;
        };
        ui.label(strong(title(csmf, view.percent)));
        let picture = plot(csmf, view, width, reach, &|t, size| measured(ui, t, size));
        draw(ui, &picture, |k| pointed(csmf, k, view.percent));
        ui.add_space(6.0);
        ui.push_id(k, |ui| table(ui, &heads(csmf), &lines(csmf, view)));
    }
    ui.add_space(6.0);
    if causes.sampled().is_some() {
        ui.weak("The CSMF (cause-specific mortality fraction) of a cause is the fraction of the deaths that it caused. The interval holds the true CSMF with a probability of 95%, if the model is right. Deaths from injuries are worked out apart, so their CSMFs have none.");
    } else if look.undetermined {
        ui.weak("The CSMF (cause-specific mortality fraction) of a cause is the fraction of the deaths that it caused.");
    } else {
        ui.weak("The CSMF (cause-specific mortality fraction) of a cause is the fraction of the deaths that it caused. Here it is the mean of all the deaths' probabilities, and not InterVA5's published CSMF.");
    }
}

/// A cause's numbers, for when it is pointed at.
fn pointed(csmf: &Csmf, k: usize, percent: bool) -> Option<String> {
    let s = csmf.shares.get(k)?;
    let w = |x: f64| written(x, percent);
    let n = thousands(csmf.deaths);
    let mut text = format!("{}: {} of {n} deaths", s.label, w(s.share));
    if let Some(i) = s.spread {
        text += &format!("\n95% interval {} to {}", w(i.lower), w(i.upper));
    }
    Some(text)
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |c| {
        c.to_uppercase().collect::<String>() + letters.as_str()
    })
}

/// The heads of the table's columns, and a cause's cells.
fn heads(csmf: &Csmf) -> Vec<&'static str> {
    if csmf.method == Method::InSilicoVa {
        vec!["Cause", "Mean", "SD", "Lower 95%", "Median", "Upper 95%"]
    } else {
        vec!["Cause", "CSMF"]
    }
}

fn lines(csmf: &Csmf, view: View) -> Vec<Vec<String>> {
    let w = |x: f64| written(x, view.percent);
    let mut all: Vec<Vec<String>> = Vec::new();
    for s in csmf.shares.iter().take(view.top) {
        let mut line = vec![s.label.clone(), w(s.share)];
        if csmf.method == Method::InSilicoVa {
            line.extend(match s.spread {
                Some(i) => [i.sd, i.lower, i.median, i.upper].map(w),
                None => ["–"; 4].map(str::to_owned),
            });
        }
        all.push(line);
    }
    if let Some(u) = csmf.undetermined {
        all.push(vec!["Undetermined".to_owned(), w(u)]);
    }
    all
}

/// A table for the clipboard.
pub fn tabbed(title: &str, heads: &[&str], lines: &[Vec<String>]) -> String {
    let mut out = format!("{title}\n{}\n", heads.join("\t"));
    for l in lines {
        out += &(l.join("\t") + "\n");
    }
    out
}

pub fn table(ui: &mut Ui, heads: &[&str], lines: &[Vec<String>]) {
    let grid = Grid::new("shares").striped(true).spacing([28.0, 4.0]);
    // In a narrow window the table scrolls to the side, and does not widen the page.
    ScrollArea::horizontal().show(ui, |ui| {
        grid.show(ui, |ui| {
            for head in heads {
                ui.label(RichText::new(*head).family(look::strong()));
            }
            ui.end_row();
            for line in lines {
                for cell in line {
                    ui.label(cell);
                }
                ui.end_row();
            }
        })
    });
}

/// Draws a plot, with what `of` says of a row when it is pointed at.
pub fn draw(ui: &mut Ui, picture: &Picture, of: impl Fn(usize) -> Option<String>) {
    let size = vec2(picture.width, picture.height);
    let (area, response) = ui.allocate_exact_size(size, Sense::hover());
    let at = |x: f32, y: f32| pos2(area.left() + x, area.top() + y);
    let here = response.hover_pos().map(|p| p.y - area.top());
    let row = here.and_then(|y| {
        let mut rows = picture.rows.iter();
        rows.position(|(top, bottom)| (*top..*bottom).contains(&y))
    });
    if let Some(k) = row {
        let (top, bottom) = picture.rows[k];
        let band = Rect::from_min_max(at(0.0, top), at(picture.width, bottom));
        let faint = ui.visuals().faint_bg_color;
        ui.painter().rect_filled(band, 4.0, faint);
    }
    let ink = |ink: Ink| match ink {
        Ink::Text => ui.visuals().text_color(),
        Ink::Soft => ui.visuals().weak_text_color(),
        Ink::Line => ui.visuals().widgets.noninteractive.bg_stroke.color,
        Ink::Data([r, g, b]) => Color32::from_rgb(r, g, b),
    };
    let p = ui.painter();
    for s in &picture.shapes {
        match s {
            Shape::Bar {
                x,
                y,
                width,
                height,
                ink: i,
            } => {
                let bar = Rect::from_min_size(at(*x, *y), vec2(*width, *height));
                let ends = CornerRadius {
                    ne: 4,
                    se: 4,
                    ..CornerRadius::ZERO
                };
                p.rect_filled(bar, ends, ink(*i));
            }
            Shape::Line {
                from,
                to,
                width,
                ink: i,
            } => {
                let ends = [at(from.0, from.1), at(to.0, to.1)];
                p.line_segment(ends, Stroke::new(width.max(1.0), ink(*i)));
            }
            Shape::Dot {
                at: c,
                radius,
                ink: i,
            } => {
                p.circle_filled(at(c.0, c.1), *radius, ink(*i));
            }
            Shape::Text {
                x,
                y,
                side,
                size,
                strong,
                ink: i,
                text,
            } => {
                let family = match strong {
                    true => look::strong(),
                    false => FontFamily::Proportional,
                };
                let anchor = match side {
                    Side::Left => Align2::LEFT_CENTER,
                    Side::Middle => Align2::CENTER_CENTER,
                    Side::Right => Align2::RIGHT_CENTER,
                };
                p.text(
                    at(*x, *y),
                    anchor,
                    text,
                    FontId::new(*size, family),
                    ink(*i),
                );
            }
        }
    }
    if let Some(text) = row.and_then(of) {
        response.on_hover_text_at_pointer(text);
    }
}

fn each(ui: &mut Ui, deaths: &mut Deaths) {
    ui.horizontal(|ui| {
        let view = &mut deaths.table;
        let label = ui.label("Find a death");
        let edit = TextEdit::singleline(&mut view.find_row).desired_width(180.0);
        let edit = ui.add(edit).labelled_by(label.id);
        if help(edit, "Find a death").changed() {
            view.refresh(&deaths.sheet);
        }
        ui.weak(format!(
            "{} of {} interviews",
            thousands(view.shown().0),
            thousands(deaths.sheet.rows.len())
        ));
    });
    deaths.table.show(ui, &deaths.sheet);
}

/// The table of who died, its headings first: a row for each sex and one for both.
fn people_lines(of: Of, causes: &Causes) -> Vec<Vec<String>> {
    let n = causes.people();
    let down = |a: usize| n[0][a] + n[1][a];
    let all: usize = n.iter().flatten().sum();
    let cell = |x: usize, row: usize, column: usize| {
        let of = match of {
            Of::Counts => return thousands(x),
            Of::Row => row,
            Of::Column => column,
            Of::Total => all,
        };
        match of {
            0 => "–".to_owned(),
            of => format!("{:.1}%", 100.0 * x as f64 / of as f64),
        }
    };
    let line = |name: String, row: [usize; 3]| {
        let total = row.iter().sum();
        let ages = (0..3).map(|a| cell(row[a], total, down(a)));
        let ages: Vec<String> = ages.collect();
        [vec![name], ages, vec![cell(total, total, all)]].concat()
    };
    let ages = Age::ALL.map(|a| capital(a.word())).to_vec();
    let mut lines = vec![[vec![String::new()], ages, vec!["All".into()]].concat()];
    for (s, row) in Sex::ALL.iter().zip(&n) {
        lines.push(line(capital(s.word()), *row));
    }
    lines.push(line("Both".into(), [down(0), down(1), down(2)]));
    lines
}

fn people(ui: &mut Ui, look: &mut Look, causes: &Causes) {
    ui.horizontal(|ui| {
        for (of, name) in Of::ALL {
            help(ui.radio_value(&mut look.of, of, name), name);
        }
    });
    ui.add_space(6.0);
    let grid = Grid::new("people").striped(true).spacing([36.0, 6.0]);
    grid.show(ui, |ui| {
        for (i, line) in people_lines(look.of, causes).iter().enumerate() {
            for (j, cell) in line.iter().enumerate() {
                if i > 0 && j > 0 {
                    ui.label(cell);
                    continue;
                }
                let head = ui.label(RichText::new(cell).family(look::strong()));
                if let Some(age) = j.checked_sub(1).and_then(|a| Age::ALL.get(a)) {
                    head.on_hover_text(age.meaning());
                }
            }
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    let ages = Age::ALL.map(|a| format!("{}: {}", capital(a.word()), a.meaning()));
    ui.weak(format!("{}. Only deaths with a result.", ages.join(". ")));
}

fn this_run(ui: &mut Ui, run: &Finished) {
    let causes = &run.causes;
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(760.0));
        let m = causes.result.metadata();
        let mut facts = vec![
            ("Data", format!("{}, read as {}", run.source.file, run.source.questionnaire)),
            ("Method", format!("{} ({})", m.algorithm(), m.algorithm_version())),
            ("Settings", causes.settings()),
            ("Deaths with a result", thousands(causes.deaths(Group::default()))),
            ("Time", in_words(run.took)),
        ];
        if let Some(s) = causes.sampled() {
            facts.push(("Deaths in the model", thousands(s.in_model)));
            facts.push(("Deaths from injury, worked out apart", thousands(s.injuries)));
        }
        Grid::new("facts").spacing([24.0, 4.0]).show(ui, |ui| {
            for (what, value) in facts {
                ui.weak(what);
                ui.label(value);
                ui.end_row();
            }
        });
        let Some(s) = causes.sampled() else {
            ui.add_space(8.0);
            ui.label("InterVA5 has no chance in it: the same file and settings always give the same causes.");
            return;
        };
        ui.add_space(10.0);
        if s.in_model == 0 {
            ui.label("Every death here is from an injury. A fixed rule gives their causes, so there is nothing to draw and nothing to settle.");
            return;
        }
        let fine = s.settled;
        Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(6)
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let title = if fine { "The results have settled" } else { "The results have not settled" };
                ui.label(RichText::new(title).family(look::strong()));
                ui.label(if fine {
                    "InSilicoVA draws the CSMFs again and again. Their means no longer drift, so they can be used."
                } else if !s.agrees && s.few() {
                    "The CSMFs are far from the causes of the deaths themselves. This can happen with so few deaths. Run again with two other seeds. If the CSMFs stay much the same, use them with care."
                } else if !s.agrees {
                    "The CSMFs do not agree with the causes of the deaths themselves. Do not use these results. Run again with another seed."
                } else {
                    "Some CSMFs still drift. Run again with more iterations before you use these results. If that does not help, the deaths may be too few or too alike to tell the causes apart."
                });
            });
        if let Some(grades) = s.mostly_held() {
            ui.add_space(6.0);
            ui.label(format!(
                "These deaths do not fit the order of the experts' grades. InSilicoVA could not draw the probability behind {grades} from the data, and set it halfway between its neighbours. AVA does the same as InSilicoVA here. The log has the details."
            ));
        }
        ui.add_space(6.0);
        ui.label(format!(
            "Causes with more than 2% of the deaths are checked, with the test of Heidelberger and Welch ({} iterations run):",
            thousands(s.iterations)
        ));
        Grid::new("settled")
            .striped(true)
            .spacing([28.0, 4.0])
            .show(ui, |ui| {
                for head in ["Cause", "CSMF", "Steady", "Precise"] {
                    ui.label(RichText::new(head).family(look::strong()));
                }
                ui.end_row();
                let word = |yes| if yes { "yes" } else { "no" };
                for c in &s.convergence {
                    ui.label(causes.label(c.cause));
                    ui.label(written(c.share, true));
                    ui.label(word(c.test.stationary));
                    ui.label(word(c.test.passed()));
                    ui.end_row();
                }
            });
        ui.weak("Steady: the draws do not drift. Precise: the mean is known to within a tenth of itself.");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_begin_with_a_capital() {
        assert_eq!(capital("adult"), "Adult");
        assert_eq!(capital(""), "");
    }
}
