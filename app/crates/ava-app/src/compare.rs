//! The Compare page: InterVA5's and InSilicoVA's results on the same deaths beside each other.

use std::path::PathBuf;
use std::sync::Arc;

use ava_intake::{plural, thousands};
use ava_output::{
    Compared, Group, Method, Pair, Source, View, compare, plot_both, reach_of_both, written,
};
use eframe::egui::{RichText, ScrollArea, Ui};

use crate::guide::help;
use crate::look;
use crate::results::{self, Look, Wish};
use crate::run::Finished;
use crate::save::What;

/// The comparison shown last, made again only when what it is made from changes.
#[derive(Default)]
pub struct Both {
    runs: Option<[Arc<Finished>; 2]>,
    asked: (Vec<Group>, bool),
    groups: Vec<Compared>,
}

impl Both {
    fn make(&mut self, one: &Arc<Finished>, two: &Arc<Finished>, look: &Look) {
        let asked = (look.groups(), look.undetermined);
        let runs = self.runs.as_ref();
        let same = runs.is_some_and(|[a, b]| Arc::ptr_eq(a, one) && Arc::ptr_eq(b, two));
        if !same || self.asked != asked {
            self.groups = compared(one, two, look);
            self.runs = Some([one.clone(), two.clone()]);
            self.asked = asked;
        }
    }
}

/// The groups the user chose, each with both methods' shares. A group with no deaths is left out.
pub fn compared(one: &Finished, two: &Finished, look: &Look) -> Vec<Compared> {
    let groups = look.groups().into_iter();
    let of = |g| compare(&one.causes, &two.causes, g, look.undetermined);
    groups.filter_map(of).collect()
}

/// Where both runs' data came from, with every problem that either was made with.
pub fn source(one: &Finished, two: &Finished) -> Source {
    let mut all = one.source.clone();
    for (into, from) in [
        (&mut all.accepted, &two.source.accepted),
        (&mut all.corrected, &two.source.corrected),
    ] {
        for x in from {
            if !into.contains(x) {
                into.push(x.clone());
            }
        }
    }
    all
}

/// What stands above a group's plot.
pub fn title(both: &Compared, percent: bool) -> String {
    let group = both.group.title();
    let n = match both.deaths {
        [a, b] if a == b => plural(a, "death", "deaths"),
        [a, b] => format!(
            "{} deaths with InterVA5, {} with InSilicoVA",
            thousands(a),
            thousands(b)
        ),
    };
    let left = match both.undetermined {
        u if u > 0.0 => format!(", {} undetermined with InterVA5", written(u, percent)),
        _ => String::new(),
    };
    format!("{group}: {n}{left}")
}

/// In how many deaths the methods agree.
fn agreement(both: &Compared) -> String {
    let part = |n: usize| written(n as f64 / both.both.max(1) as f64, true);
    let mut text = format!(
        "The most probable cause is the same in {} of {} ({}).",
        thousands(both.same),
        plural(both.both, "death", "deaths"),
        part(both.same)
    );
    if both.open > 0 {
        text += &format!(
            " InterVA5 names no cause in {} ({}).",
            thousands(both.open),
            part(both.open)
        );
    }
    text
}

const HEADS: [&str; 6] = [
    "Cause",
    "InterVA5",
    "InSilicoVA",
    "Lower 95%",
    "Upper 95%",
    "Difference",
];

fn lines(both: &Compared, view: View) -> Vec<Vec<String>> {
    let w = |x: f64| written(x, view.percent);
    let none = || "–".to_owned();
    let shown = both.shares.iter().take(view.top);
    let line = |p: &Pair| {
        let [lower, upper] = match p.spread {
            Some(s) => [w(s.lower), w(s.upper)],
            None => [none(), none()],
        };
        let more = signed(p.difference(), view.percent);
        vec![
            p.label.clone(),
            w(p.interva),
            w(p.insilico),
            lower,
            upper,
            more,
        ]
    };
    let mut all: Vec<_> = shown.map(line).collect();
    let left = w(both.undetermined);
    all.push(vec![
        "Undetermined".into(),
        left,
        none(),
        none(),
        none(),
        none(),
    ]);
    all
}

/// A difference with its sign. One that rounds to nothing has none.
fn signed(x: f64, percent: bool) -> String {
    let size = written(x.abs(), percent);
    match x {
        _ if size == written(0.0, percent) => size,
        x if x > 0.0 => format!("+{size}"),
        _ => format!("−{size}"),
    }
}

fn pointed(both: &Compared, k: usize, percent: bool) -> Option<String> {
    let p = both.shares.get(k)?;
    let w = |x: f64| written(x, percent);
    let ends = p.spread.map_or(String::new(), |s| {
        format!(", 95% interval {} to {}", w(s.lower), w(s.upper))
    });
    Some(format!(
        "{}\nInterVA5: {}\nInSilicoVA: {}{ends}",
        p.label,
        w(p.interva),
        w(p.insilico)
    ))
}

/// How the methods were run, and the choices of what to show.
fn about(ui: &mut Ui, look: &mut Look, one: &Finished, two: &Finished) {
    for r in [one, two] {
        ui.weak(format!(
            "{}: {}",
            r.causes.method.name(),
            results::in_short(r)
        ));
    }
    if two
        .causes
        .sampled()
        .is_some_and(|s| !s.settled && s.in_model > 0)
    {
        ui.label("InSilicoVA's results had not settled. See “This run” on the Results page.");
    }
    let accepted = source(one, two).accepted;
    if !accepted.is_empty() {
        let s = if accepted.len() == 1 {
            "a problem"
        } else {
            "problems"
        };
        ui.label(format!("You went on with {s}: {}.", accepted.join("; ")));
    }
    results::choices(ui, look, false, true);
}

/// Draws the page.
pub fn show(
    ui: &mut Ui,
    look: &mut Look,
    runs: &[Arc<Finished>],
    both: &mut Both,
    saved: Option<&Result<PathBuf, String>>,
    busy: bool,
) -> Option<Wish> {
    let low = look::low(ui);
    let title_of_page = |ui: &mut Ui| drop(ui.heading("Compare the methods"));
    if !low {
        title_of_page(ui);
    }
    let [one, two] = Method::ALL.map(|m| runs.iter().find(|r| r.causes.method == m));
    let (Some(one), Some(two)) = (one, two) else {
        if low {
            title_of_page(ui);
        }
        ui.label(match one.or(two) {
            None => "This page puts InterVA5's and InSilicoVA's results beside each other. Neither has been run on these deaths yet.".to_owned(),
            Some(r) => {
                let has = r.causes.method;
                let not = Method::ALL.into_iter().find(|m| *m != has);
                format!(
                    "This page puts both methods' results beside each other. {} has been run on these deaths, but {} has not yet.",
                    has.name(),
                    not.map_or("", Method::name)
                )
            }
        });
        let go = help(ui.button("Go to Run"), "Go to Run").clicked();
        return go.then_some(Wish::Run);
    };
    if !low {
        about(ui, look, one, two);
        ui.separator();
    }
    let view = look.view;
    let room = look::room(ui, 78.0);
    ui.allocate_ui(eframe::egui::vec2(ui.available_width(), room), |ui| {
        ui.set_min_height(room);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if low {
                title_of_page(ui);
                about(ui, look, one, two);
                ui.add_space(6.0);
            }
            both.make(one, two, look);
            groups(ui, &both.groups, look.view);
            look::page_keys(ui);
        });
    });
    ui.separator();
    let mut wish = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!busy && !both.groups.is_empty(), |ui| {
            let strong = RichText::new("Save the comparison…").family(look::strong());
            let menu = ui.menu_button(strong, |ui| {
                for (what, label) in [
                    (What::BothCsmf, "The table of both methods (CSV)"),
                    (What::BothPlot, "The plot of both methods (PDF)"),
                ] {
                    if help(ui.button(label), label).clicked() {
                        wish = Some(Wish::Save(what));
                        ui.close();
                    }
                }
            });
            help(menu.response, "Save the comparison…");
            results::save_file_menu(ui, &mut wish);
        });
        if help(ui.button("Copy the table"), "Copy the table").clicked() {
            let all = both.groups.iter();
            let all =
                all.map(|g| results::tabbed(&title(g, view.percent), &HEADS, &lines(g, view)));
            ui.ctx().copy_text(all.collect::<Vec<_>>().join("\n"));
        }
    });
    results::said(
        ui,
        saved,
        "“Save your file with causes…” gives each death's causes by both methods.",
    );
    wish
}

fn groups(ui: &mut Ui, all: &[Compared], view: View) {
    if all.is_empty() {
        ui.label("There is no death in this group.");
        return;
    }
    let reach = reach_of_both(all, view, &|t, size| results::measured(ui, t, size));
    let width = ui.available_width().min(860.0);
    for (k, g) in all.iter().enumerate() {
        if k > 0 {
            ui.add_space(22.0);
        }
        let title = RichText::new(title(g, view.percent)).family(look::strong());
        ui.label(title.size(16.0));
        ui.label(agreement(g));
        let measure = |t: &str, size: f32| results::measured(ui, t, size);
        let picture = plot_both(g, view, width, reach, &measure);
        results::draw(ui, &picture, |k| pointed(g, k, view.percent));
        ui.add_space(6.0);
        ui.push_id(k, |ui| results::table(ui, &HEADS, &lines(g, view)));
    }
    ui.add_space(6.0);
    ui.weak("The difference is InSilicoVA's CSMF less InterVA5's. Causes stand in the order of the two CSMFs together. Agreement does not show that both are right: they use the same experts' grades and the same answers.");
}
