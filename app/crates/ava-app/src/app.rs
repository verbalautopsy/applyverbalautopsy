//! The window: the pages on the left, the chosen page on the right.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use ava_intake::{
    Corrections, Level, ReadError, Report, Sheet, in_words, plural, read, read_part, thousands,
};
use ava_output::{Method, Source};
use ava_transform::examine;
use eframe::egui::{
    self, Button, CentralPanel, Context, Frame, Id, Label, Modal, OpenUrl, Panel, RichText,
    ScrollArea, TextEdit, ThemePreference, Ui, ViewportCommand,
};

use crate::answers::{self, Answers};
use crate::check::{CheckView, Known, Wish};
use crate::compare::{self, Both};
use crate::example::{self, Data, EXAMPLES, Facts, Need, Step};
use crate::guide::{self, Document, Topic, help};
use crate::look;
use crate::results::{self, Deaths, Look};
use crate::run::{self, Choice, Finished, Watch};
use crate::save::{self, What, Work};
use crate::table::TableView;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Open,
    Check,
    Answers,
    Data,
    Run,
    Results,
    Compare,
    Guide,
}

pub const PAGES: [(Page, &str); 8] = [
    (Page::Open, "Open"),
    (Page::Check, "Check file"),
    (Page::Answers, "Check answers"),
    (Page::Data, "Data"),
    (Page::Run, "Run"),
    (Page::Results, "Results"),
    (Page::Compare, "Compare"),
    (Page::Guide, "Guide"),
];

/// A document built into the program, opened in the browser or a text program. It needs nothing from
/// the internet.
fn document(which: Document) -> (&'static str, &'static [u8]) {
    match which {
        Document::Methods => (
            "how-ava-works.html",
            include_bytes!("../assets/how-ava-works.html"),
        ),
        Document::Licence => ("AVA-licence.txt", include_bytes!("../../../LICENSE")),
        Document::Notices => (
            "AVA-third-party-notices.txt",
            include_bytes!("../assets/third-party-notices.txt"),
        ),
    }
}

pub fn example() -> Result<Sheet, ReadError> {
    Data::Sound.read()
}

type Loaded = Result<Sheet, ReadError>;

/// What goes on away from the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Job {
    Read,
    Answers,
    Run,
    Save,
    /// Looking at the file again, or a choice in a window.
    Other,
}

/// A job that goes on: where the user was when it began, and where its result comes from.
struct Going {
    job: Job,
    from: Page,
    result: Receiver<Option<Done>>,
}

/// An open file, with what the user has decided about it and what came of it.
struct Open {
    sheet: Arc<Sheet>,
    table: TableView,
    check: CheckView,
    corrections: Corrections,
    report: Arc<Report>,
    /// Where the file is, so that nothing is ever saved over it.
    source: Option<PathBuf>,
    answers: Option<Result<Arc<Answers>, String>>,
    /// The last run of each method.
    runs: Vec<Arc<Finished>>,
    deaths: Deaths,
    both: Both,
    /// Why the last run gave nothing.
    trouble: Option<String>,
    saved: Option<Result<PathBuf, String>>,
    /// The edits that are in the data already, in words.
    applied: Vec<String>,
    /// The edits in the table when a copy was last saved.
    copied: Option<Edits>,
    /// The methods whose results are in no file yet.
    unkept: Vec<Method>,
    /// What to say of corrections that were read from a file.
    told: Option<String>,
    /// The corrections as a file holds them.
    kept: Corrections,
}

/// Changed cells, by row and column.
type Edits = BTreeMap<(usize, usize), String>;

impl Open {
    fn new(read: Read) -> Self {
        Self {
            table: TableView::new(&read.sheet),
            sheet: Arc::new(read.sheet),
            check: CheckView::default(),
            corrections: read.corrections,
            report: Arc::new(read.report),
            source: read.source,
            answers: None,
            runs: Vec::new(),
            deaths: Deaths::default(),
            both: Both::default(),
            trouble: None,
            saved: None,
            applied: read.applied,
            copied: None,
            unkept: Vec::new(),
            told: None,
            kept: Corrections::default(),
        }
    }

    /// The results that no file holds yet, in words.
    fn unsaved_results(&self) -> Option<String> {
        match self.unkept[..] {
            [] => None,
            [one] if self.runs.len() > 1 => Some(format!("{}'s results", one.name())),
            _ => Some("the results".to_owned()),
        }
    }

    /// What would be lost with this file, in words.
    fn unsaved(&self) -> Vec<String> {
        let edited = !(self.table.edits.is_empty() && self.applied.is_empty())
            && self.copied.as_ref() != Some(&self.table.edits);
        let corrected = self.corrections != Corrections::default() && self.corrections != self.kept;
        let cells = edited.then(|| "the cells you changed".to_owned());
        let corrections = corrected.then(|| "your corrections on the Check file page".to_owned());
        let all = [self.unsaved_results(), cells, corrections];
        all.into_iter().flatten().collect()
    }

    /// The edits in the table that are not in the data yet, in words.
    fn waiting(&self) -> Vec<String> {
        let all = self.table.edits.iter();
        all.map(|((r, c), new)| {
            let header = self.sheet.headers.get(*c).map_or("", String::as_str);
            format!(
                "Row {}, “{header}”: “{}” changed to “{new}”",
                self.sheet.number(*r),
                self.sheet.cell(*r, *c)
            )
        })
        .collect()
    }

    /// Says that cells the user changed are in neither the results nor the files saved from them,
    /// unless the results on the page say so themselves.
    fn waiting_note(&self, runs: &[&Finished]) -> Option<String> {
        let n = self.table.edits.len();
        let known = runs.iter().any(|r| {
            let mut all = r.source.accepted.iter();
            all.any(|a| *a == not_in_run(n))
        });
        (n > 0 && !known).then(|| {
            let cells = plural(n, "cell", "cells");
            format!(
                "{cells} changed on the Data page {} not in use here, nor in the files saved here.",
                if n == 1 { "is" } else { "are" }
            )
        })
    }

    fn ready(&self) -> Option<&Arc<Answers>> {
        self.answers.as_ref()?.as_ref().ok()
    }

    fn run(&self, method: Method) -> Option<&Arc<Finished>> {
        self.runs.iter().find(|r| r.causes.method == method)
    }

    /// Where the results come from, for every file with them.
    fn origin(&self, answers: &Answers) -> Source {
        let titles = |all: &[ava_intake::Finding]| -> Vec<String> {
            let ask = all.iter().filter(|f| f.level == Level::Ask);
            ask.map(|f| f.title.clone()).collect()
        };
        let title = self.report.verdict.candidates.first();
        let mut accepted = titles(&self.report.findings);
        for title in titles(&answers.found) {
            if !accepted.contains(&title) {
                accepted.push(title);
            }
        }
        let edits = self.table.edits.len();
        accepted.extend((edits > 0).then(|| not_in_run(edits)));
        Source {
            file: self.sheet.name.clone(),
            questionnaire: title.map_or(String::new(), |c| c.title()),
            accepted,
            corrected: self.corrected(),
        }
    }

    /// What the user corrected about the file, and the cells they changed.
    fn corrected(&self) -> Vec<String> {
        [said(&self.corrections, &self.sheet), self.applied.clone()].concat()
    }
}

/// That cells the user changed did not count in a run.
fn not_in_run(cells: usize) -> String {
    match cells {
        1 => "1 cell changed on the Data page is not in this run".to_owned(),
        n => format!(
            "{} cells changed on the Data page are not in this run",
            thousands(n)
        ),
    }
}

/// The user's corrections, in words.
fn said(user: &Corrections, sheet: &Sheet) -> Vec<String> {
    let mut out = Vec::new();
    if let Some((id, version)) = &user.instrument {
        let i = ava_intake::instrument::by_id(id);
        let title = i.map_or(id.as_str(), |i| i.title);
        out.push(
            format!("The questionnaire is {title} {version}")
                .trim()
                .to_owned(),
        );
    }
    for (c, name) in &user.columns {
        let header = sheet.headers.get(*c).map_or("", String::as_str);
        out.push(match name {
            Some(name) => format!("The column “{header}” holds {name}"),
            None => format!("The column “{header}” is not a question"),
        });
    }
    for ((question, value), code) in &user.answers {
        let place = match question.as_str() {
            "*" => "every question",
            q => q,
        };
        out.push(format!("“{value}” means {code} in {place}"));
    }
    match user.id_column {
        Some(Some(c)) => {
            let header = sheet.headers.get(c).map_or("", String::as_str);
            out.push(format!("The IDs are in the column “{header}”"));
        }
        Some(None) => out.push("The IDs are the row numbers".to_owned()),
        None => {}
    }
    out
}

/// A file that was read, and what AVA makes of it.
struct Read {
    sheet: Sheet,
    report: Report,
    corrections: Corrections,
    source: Option<PathBuf>,
    applied: Vec<String>,
}

/// What the user wants to do that would discard their work.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Then {
    Choose,
    Example,
    Read(PathBuf),
    /// Another sheet of the same workbook.
    Part(PathBuf, String),
    Close,
    /// Put the edited cells in the data, which starts it anew.
    Edits,
    /// Look at the file again with other corrections, and what in a file of them did not fit.
    Correct(Corrections, Option<Vec<String>>),
}

impl Then {
    /// The user goes on with the same file, and loses no more than the results.
    fn same_file(&self) -> bool {
        matches!(self, Then::Edits | Then::Correct(..))
    }
}

/// What the worker thread sends back.
enum Done {
    Read(Box<Result<Read, ReadError>>),
    /// The data with the user's edits, and whether a copy with them was saved.
    Edited(Box<Read>, bool),
    /// Corrections from a file, and what in it does not fit.
    Corrections(Result<(Corrections, Vec<String>), String>),
    /// What AVA makes of the file now, and what in a file of corrections did not fit.
    Examined(Box<Report>, Option<Vec<String>>),
    Answers(Result<Arc<Answers>, String>),
    Ran(Box<Result<Option<Finished>, String>>),
    /// What was saved, the methods whose results it holds, and the edits in the table then.
    Saved(What, Vec<Method>, Edits, Result<PathBuf, String>),
    Folder(PathBuf),
}

/// A worked example that is going on.
struct Tour {
    which: usize,
    step: usize,
    /// The step's page and view are set, and its text can be shown.
    there: bool,
    /// Something went wrong on the way.
    failed: Option<String>,
    /// What the user had before.
    kept: Option<Box<Open>>,
    look: Look,
    choice: Choice,
}

pub struct Ava {
    pub page: Page,
    data: Option<Open>,
    loading: Option<Going>,
    problem: Option<String>,
    path: String,
    /// Where the windows for opening and saving start.
    folder: Option<PathBuf>,
    /// The user's name, for the name of an edited copy.
    name: String,
    pub choice: Choice,
    pub look: Look,
    watch: Option<Arc<Watch>>,
    /// Waits for the user to say whether their unsaved work may go.
    asking: Option<Then>,
    leaving: bool,
    pub topic: Topic,
    going: Option<Tour>,
    graphics: &'static str,
    started: Option<Instant>,
}

impl Ava {
    pub fn new(ctx: &Context, graphics: &'static str, started: Option<Instant>) -> Self {
        look::apply(ctx);
        Self {
            page: Page::Open,
            data: None,
            loading: None,
            problem: None,
            path: String::new(),
            folder: None,
            name: String::new(),
            choice: Choice::default(),
            look: Look::default(),
            watch: None,
            asking: None,
            leaving: false,
            topic: Topic::First,
            going: None,
            graphics,
            started,
        }
    }

    pub fn use_example(&mut self, ctx: &Context) {
        self.go(ctx, Then::Example);
    }

    /// Opens a file, as when it is dropped on the window.
    pub fn open_file(&mut self, ctx: &Context, path: PathBuf) {
        self.go(ctx, Then::Read(path));
    }

    /// Opens a sheet that is already read.
    pub fn take(&mut self, loaded: Loaded) {
        let Done::Read(done) = read_and_examine(loaded, None) else {
            return;
        };
        self.opened(*done);
    }

    pub fn busy(&self) -> bool {
        self.loading.is_some()
    }

    pub fn report(&self) -> Option<&Report> {
        self.data.as_ref().map(|d| &*d.report)
    }

    pub fn answers(&self) -> Option<&Answers> {
        self.data.as_ref()?.ready().map(|a| &**a)
    }

    /// The last run of a method on the open file.
    pub fn finished(&self, method: Method) -> Option<&Finished> {
        self.data.as_ref()?.run(method).map(|r| &**r)
    }

    fn opened(&mut self, done: Result<Read, ReadError>) {
        match done {
            Ok(read) => {
                self.problem = None;
                if let Some(folder) = read.source.as_deref().and_then(Path::parent)
                    && self.folder.is_none()
                {
                    self.folder = Some(folder.to_owned());
                }
                self.data = Some(Open::new(read));
                self.page = Page::Check;
            }
            Err(e) => {
                self.problem = Some(e.to_string());
                self.page = Page::Open;
            }
        }
    }

    /// Works away from the window, so the window never freezes.
    fn work(
        &mut self,
        ctx: &Context,
        job: Job,
        does: impl FnOnce() -> Option<Done> + Send + 'static,
    ) {
        // One thing at a time: a second would lose the first one's result.
        if self.busy() {
            return;
        }
        let (send, result) = channel();
        let ctx = ctx.clone();
        self.problem = None;
        self.loading = Some(Going {
            job,
            from: self.page,
            result,
        });
        std::thread::spawn(move || {
            // The window may have closed meanwhile; then nobody wants the result.
            let _ = send.send(does());
            ctx.request_repaint();
        });
    }

    fn read(&mut self, ctx: &Context, find: impl FnOnce() -> Option<PathBuf> + Send + 'static) {
        self.work(ctx, Job::Read, move || {
            find().map(|p| read_and_examine(read(&p), Some(p)))
        });
    }

    fn dialog(&self, title: &str) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new().set_title(title);
        match &self.folder {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    /// Does what the user asked for, or first asks whether their unsaved work may go.
    fn go(&mut self, ctx: &Context, then: Then) {
        if self.busy() && then != Then::Close {
            return;
        }
        if then != Then::Close && !then.same_file() {
            self.end();
        }
        match self.lost(&then) {
            Some(_) => self.asking = Some(then),
            None => self.go_now(ctx, then),
        }
    }

    /// What the user would lose, in words.
    fn lost(&self, then: &Then) -> Option<String> {
        if then.same_file() {
            return self.data.as_ref()?.unsaved_results();
        }
        // What an example does is not the user's work, but a file that is being saved is.
        let own = match &self.going {
            Some(going) => going.kept.as_deref(),
            None => self.data.as_ref(),
        };
        let goes_on = match self.job() {
            Some(Job::Run) if self.going.is_none() => Some("the run that is going on"),
            Some(Job::Save) => Some("the file that is being saved"),
            _ => None,
        };
        let goes_on = goes_on.map(str::to_owned).into_iter();
        let all: Vec<String> = goes_on
            .chain(own.map_or(Vec::new(), Open::unsaved))
            .collect();
        let (last, first) = all.split_last()?;
        Some(match first.is_empty() {
            true => last.clone(),
            false => format!("{}, and {last}", first.join(", ")),
        })
    }

    fn job(&self) -> Option<Job> {
        self.loading.as_ref().map(|l| l.job)
    }

    fn go_now(&mut self, ctx: &Context, then: Then) {
        match then {
            Then::Choose => self.choose_file(ctx),
            Then::Example => self.work(ctx, Job::Read, || Some(read_and_examine(example(), None))),
            Then::Read(path) => self.read(ctx, move || Some(path)),
            Then::Part(path, part) => self.work(ctx, Job::Read, move || {
                Some(read_and_examine(read_part(&path, Some(&part)), Some(path)))
            }),
            Then::Close => {
                self.leaving = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Then::Edits => self.use_edits(ctx),
            Then::Correct(corrections, unused) => {
                let Some(open) = &mut self.data else { return };
                if unused.is_some() {
                    open.kept = corrections.clone();
                }
                open.corrections = corrections;
                self.examine(ctx, unused);
            }
        }
    }

    /// The question about unsaved work.
    fn ask(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.leaving
            && self.lost(&Then::Close).is_some()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking = Some(Then::Close);
        }
        let Some(then) = self.asking.clone() else {
            return;
        };
        let Some(what) = self.lost(&then) else {
            // What was going on is over, and nothing is lost any more.
            self.asking = None;
            self.go_now(ctx, then);
            return;
        };
        let (mut go, mut stay) = (false, false);
        let shown = Modal::new(Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("This is not saved").family(look::strong()));
            ui.label(match then {
                Then::Close => format!("If you close AVA now, you lose {what}."),
                _ => format!("If you go on, you lose {what}."),
            });
            ui.horizontal(|ui| {
                stay = help(ui.button("Stay here"), "Stay here").clicked();
                let label = "Go on without saving";
                go = help(ui.button(label), label).clicked();
            });
        });
        if go {
            self.asking = None;
            self.go_now(ctx, then);
        } else if stay || shown.should_close() {
            self.asking = None;
        }
    }

    fn choose_file(&mut self, ctx: &Context) {
        let dialog = self
            .dialog("Choose a data file")
            .add_filter("Data files", &["csv", "txt", "tsv", "xlsx", "xls"])
            .add_filter("All files", &["*"]);
        if cfg!(target_os = "macos") {
            // macOS allows its file dialog only on the window's own thread.
            if let Some(path) = dialog.pick_file() {
                self.read(ctx, move || Some(path));
            }
        } else {
            self.read(ctx, move || dialog.pick_file());
        }
    }

    fn choose_folder(&mut self, ctx: &Context) {
        let dialog = self.dialog("Choose the working folder");
        if cfg!(target_os = "macos") {
            if let Some(folder) = dialog.pick_folder() {
                self.folder = Some(folder);
            }
        } else {
            self.work(ctx, Job::Other, move || {
                dialog.pick_folder().map(Done::Folder)
            });
        }
    }

    fn open_page(&mut self, ui: &mut Ui) {
        ui.heading("Open your data");
        ui.label("AVA reads a file of verbal autopsy interviews. The file stays on this computer and is never changed.");
        ui.add_space(8.0);
        let busy = self.loading.is_some();
        ui.horizontal(|ui| {
            let button = ui.add_enabled(!busy, Button::new("Choose a file…"));
            if help(button, "Choose a file…").clicked() {
                self.go(&ui.ctx().clone(), Then::Choose);
            }
            let button = ui.add_enabled(!busy, Button::new("Use the built-in example"));
            if help(button, "Use the built-in example").clicked() {
                self.go(&ui.ctx().clone(), Then::Example);
            }
            if busy {
                ui.spinner();
                ui.label(match self.job() {
                    Some(Job::Read) => "Reading…",
                    Some(Job::Run) => {
                        "A method is running. Wait for it, or stop it on the Run page."
                    }
                    Some(Job::Save) => "Saving…",
                    _ => "Working…",
                });
            }
        });
        ui.label("You can also drop a file on this window.");
        if let Some(problem) = &self.problem {
            ui.add_space(8.0);
            ui.label(RichText::new("The file was not opened").family(look::strong()));
            ui.label(problem);
        }
        ui.add_space(8.0);
        ui.collapsing("If the file window does not open", |ui| {
            ui.label("Type or paste where the file is, then press Open this file.");
            ui.horizontal(|ui| {
                let label = ui.label("File");
                let field = TextEdit::singleline(&mut self.path).desired_width(420.0);
                help(ui.add(field).labelled_by(label.id), "File");
                let path = PathBuf::from(self.path.trim());
                let ready = !busy && !self.path.trim().is_empty();
                let button = ui.add_enabled(ready, Button::new("Open this file"));
                if help(button, "Open this file").clicked() {
                    self.go(&ui.ctx().clone(), Then::Read(path));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let folder = self.folder.as_ref();
            ui.label(match folder {
                Some(f) => format!("Files are saved in: {}", f.display()),
                None => "Files are saved in the folder of the first file you open.".to_owned(),
            });
            let button = ui.add_enabled(!busy, Button::new("Change the working folder…"));
            if help(button, "Change the working folder…").clicked() {
                self.choose_folder(&ui.ctx().clone());
            }
        });
        ui.add_space(20.0);
        ui.label(RichText::new("New here?").family(look::strong()));
        ui.label("A worked example shows you the whole way on built-in data.");
        let label = format!("Start: {}", EXAMPLES[0].title);
        let button = ui.add_enabled(!busy, Button::new(&label));
        if help(button, &label).clicked() {
            self.start(0);
        }
    }

    fn nothing_open(&mut self, ui: &mut Ui, title: &str) {
        ui.heading(title);
        ui.label("No file is open yet.");
        if help(ui.button("Go to Open"), "Go to Open").clicked() {
            self.page = Page::Open;
        }
    }

    fn check_page(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let Some(open) = &mut self.data else {
            self.nothing_open(ui, "Check file");
            return;
        };
        let known = Known {
            busy,
            results: !open.runs.is_empty(),
            source: open.source.is_some(),
            told: open.told.as_deref(),
            saved: open.saved.as_ref(),
        };
        let mut user = open.corrections.clone();
        let wish = open
            .check
            .show(ui, &open.sheet, &open.report, &mut user, known);
        match wish {
            Some(Wish::Part(part)) => {
                if let Some(path) = open.source.clone() {
                    self.go(&ui.ctx().clone(), Then::Part(path, part));
                }
            }
            Some(Wish::Save) => {
                self.choose_where_to_save(&ui.ctx().clone(), What::Corrections);
            }
            Some(Wish::Use) => self.choose_corrections(&ui.ctx().clone()),
            Some(Wish::Again) => self.go(&ui.ctx().clone(), Then::Correct(user, None)),
            Some(Wish::Continue) => self.prepare(&ui.ctx().clone()),
            Some(Wish::AnotherFile) => self.page = Page::Open,
            None => {}
        }
    }

    fn choose_corrections(&mut self, ctx: &Context) {
        let Some(open) = &self.data else { return };
        let headers = open.sheet.headers.clone();
        let dialog = self
            .dialog("Choose saved corrections")
            .add_filter("CSV", &["csv"]);
        let read = move |path: PathBuf| {
            let text = std::fs::read(path).map_err(|e| in_words(&e));
            Done::Corrections(text.and_then(|t| Corrections::from_csv(&t, &headers)))
        };
        if cfg!(target_os = "macos") {
            if let Some(path) = dialog.pick_file() {
                self.work(ctx, Job::Other, move || Some(read(path)));
            }
        } else {
            self.work(ctx, Job::Other, move || dialog.pick_file().map(read));
        }
    }

    /// Uses corrections that were saved before.
    pub fn use_corrections(&mut self, ctx: &Context, text: &[u8]) {
        let Some(open) = &self.data else { return };
        let done = Corrections::from_csv(text, &open.sheet.headers);
        self.take_done(ctx, Done::Corrections(done), false);
    }

    /// Looks at the file again with the corrections as they are now. `unused` is what did not fit
    /// in a file of them.
    fn examine(&mut self, ctx: &Context, unused: Option<Vec<String>>) {
        let Some(open) = &self.data else { return };
        let (sheet, user) = (open.sheet.clone(), open.corrections.clone());
        self.work(ctx, Job::Other, move || {
            Some(Done::Examined(Box::new(examine(&sheet, &user)), unused))
        });
    }

    fn prepare(&mut self, ctx: &Context) {
        let Some(open) = &self.data else { return };
        if open.answers.is_some() {
            self.page = Page::Answers;
            return;
        }
        let (sheet, report) = (open.sheet.clone(), open.report.clone());
        let user = open.corrections.clone();
        self.work(ctx, Job::Answers, move || {
            Some(Done::Answers(Answers::new(&sheet, &report, &user)))
        });
    }

    fn answers_page(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let Some(open) = &self.data else {
            self.nothing_open(ui, "Check answers");
            return;
        };
        if let Some(note) = open.waiting_note(&[]) {
            ui.label(note);
        }
        let wish = match &open.answers {
            Some(Ok(done)) => {
                let name = &open.sheet.name;
                answers::show(ui, name, &open.report, done, open.saved.as_ref(), busy)
            }
            other => {
                ui.heading("Check answers");
                ui.label(match other {
                    Some(Err(why)) => {
                        format!(
                            "The answers could not be read: {}.",
                            why.trim_end_matches('.')
                        )
                    }
                    _ => "First look at the report on the Check file page, then press Continue."
                        .into(),
                });
                help(ui.button("Go to Check file"), "Go to Check file")
                    .clicked()
                    .then_some(answers::Wish::Back)
            }
        };
        match wish {
            Some(answers::Wish::Save(what)) => self.choose_where_to_save(&ui.ctx().clone(), what),
            Some(answers::Wish::Back) => self.page = Page::Check,
            Some(answers::Wish::Run) => self.page = Page::Run,
            None => {}
        }
    }

    /// Everything a file can be made from, as things stand.
    fn material(&self) -> Option<Work> {
        let open = self.data.as_ref()?;
        Some(Work {
            sheet: open.sheet.clone(),
            answers: open.ready().cloned(),
            runs: open.runs.clone(),
            look: self.look,
            corrections: open.corrections.clone(),
            corrected: open.corrected(),
        })
    }

    fn choose_where_to_save(&mut self, ctx: &Context, what: What) {
        let Some(work) = self.material() else { return };
        let name = match what {
            What::Edited => self.edited_name(&work.sheet.name),
            _ => work.suggested(what),
        };
        let dialog = self
            .dialog("Save")
            .set_file_name(name)
            .add_filter(what.kind(), &[what.ending()]);
        if cfg!(target_os = "macos") {
            if let Some(path) = dialog.save_file() {
                self.save(ctx, what, move || Some(path));
            }
        } else {
            self.save(ctx, what, move || dialog.save_file());
        }
    }

    /// The name pyOpenVA gives an edited copy: whose edits, and when.
    fn edited_name(&self, file: &str) -> String {
        let stem = Path::new(file)
            .file_stem()
            .map_or("data".into(), |s| s.to_string_lossy());
        let safe = |c: char| if c.is_alphanumeric() { c } else { '-' };
        let who: String = self.name.trim().chars().map(safe).collect();
        let by = match who.as_str() {
            "" => String::new(),
            who => format!("-by_{who}"),
        };
        format!("{stem}_edited{by}_{}.csv", save::now())
    }

    fn save(
        &mut self,
        ctx: &Context,
        what: What,
        find: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        let Some(mut work) = self.material() else {
            return;
        };
        let Some(open) = &self.data else { return };
        let (source, edits) = (open.source.clone(), open.table.edits.clone());
        let holds = match what {
            What::BothCsmf | What::BothPlot => Method::ALL.to_vec(),
            w if w.holds_causes() => Method::ALL.to_vec(),
            w if w.is_result() => vec![self.look.method],
            _ => Vec::new(),
        };
        self.work(ctx, Job::Save, move || {
            let path = find()?;
            if what == What::Edited {
                work.sheet = Arc::new(work.sheet.edited(&edits));
            }
            let done = save::write(&work, what, source.as_deref(), &path);
            Some(Done::Saved(what, holds, edits, done.map(|()| path)))
        });
    }

    /// Saves a file here, without asking where.
    pub fn save_to(&mut self, ctx: &Context, what: What, path: &Path) {
        let path = path.to_owned();
        self.save(ctx, what, move || Some(path));
    }

    fn data_page(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let Some(open) = &mut self.data else {
            self.nothing_open(ui, "Data");
            return;
        };
        let (sheet, view) = (&open.sheet, &mut open.table);
        ui.heading(&sheet.name);
        ui.horizontal_wrapped(|ui| {
            for (label, text) in [
                ("Find a column", &mut view.find_column),
                ("Find in rows", &mut view.find_row),
            ] {
                // A narrow window puts the two on the next line, whole.
                let room = egui::vec2(260.0, ui.spacing().interact_size.y);
                let row = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(room, row, |ui| {
                    let named = ui.label(label);
                    let edit = TextEdit::singleline(text).desired_width(140.0);
                    let edit = ui.add(edit).labelled_by(named.id);
                    if help(edit, label).changed() {
                        view.refresh_needed = true;
                    }
                });
            }
            if std::mem::take(&mut view.refresh_needed) {
                view.refresh(sheet);
            }
            let (rows, columns) = view.shown();
            let counts = format!(
                "{} of {} interviews, {columns} of {} columns",
                thousands(rows),
                thousands(sheet.rows.len()),
                sheet.headers.len()
            );
            // In a narrow window it goes to the next line whole.
            ui.add(Label::new(RichText::new(counts).weak()).extend());
        });
        let edits = view.edits.len();
        let mut wish = None;
        if edits == 0 && open.applied.is_empty() {
            ui.weak("Click a heading to sort. Click a cell twice to change it. Your own file never changes.");
        } else {
            ui.horizontal_wrapped(|ui| {
                let cells = |n| match n {
                    1 => "1 cell".to_owned(),
                    n => format!("{} cells", thousands(n)),
                };
                if !open.applied.is_empty() {
                    ui.label(format!("{} changed and in use.", cells(open.applied.len())));
                }
                if edits > 0 {
                    ui.label(format!("{} changed, not in use yet.", cells(edits)));
                }
                for (label, on) in [
                    ("Use the edited data", edits > 0),
                    ("Save an edited copy…", true),
                    ("Undo all edits", edits > 0),
                ] {
                    if on && help(ui.add_enabled(!busy, Button::new(label)), label).clicked() {
                        wish = Some(label);
                    }
                }
                // The label and its field go to the next line together when they do not fit.
                ui.allocate_ui(egui::vec2(210.0, 30.0), |ui| {
                    ui.horizontal(|ui| {
                        let label = ui.label("Your name");
                        let field = TextEdit::singleline(&mut self.name).desired_width(120.0);
                        help(ui.add(field).labelled_by(label.id), "Your name");
                    });
                });
            });
        }
        match &open.saved {
            Some(Ok(path)) => drop(ui.label(format!("Saved as {}", path.display()))),
            Some(Err(why)) => drop(ui.label(format!("Not saved. {why}"))),
            None => {}
        }
        view.show_and_edit(ui, sheet);
        let mut changed = std::mem::take(&mut view.changed);
        match wish {
            Some("Use the edited data") => self.go(&ui.ctx().clone(), Then::Edits),
            Some("Undo all edits") => {
                view.edits.clear();
                view.refresh(sheet);
                changed = true;
            }
            Some(_) => self.choose_where_to_save(&ui.ctx().clone(), What::Edited),
            None => {}
        }
        // “Saved as” would now speak of a copy without the last change.
        if changed && let Some(open) = &mut self.data {
            open.saved = None;
            ui.ctx().request_repaint();
        }
    }

    /// Changes a cell of the open file, as the user would in the table.
    pub fn edit(&mut self, row: usize, column: usize, value: &str) {
        if let Some(open) = &mut self.data {
            open.table.edit(row, column, value, &open.sheet);
        }
    }

    /// Opens a cell of the table for a change, as a double click does.
    pub fn open_cell(&mut self, row: usize, column: usize) {
        if let Some(open) = &mut self.data {
            open.table.open(row, column, &open.sheet);
        }
    }

    /// Checks the file again with the edits in it.
    fn use_edits(&mut self, ctx: &Context) {
        let Some(open) = &self.data else { return };
        let (sheet, user) = (open.sheet.clone(), open.corrections.clone());
        let (edits, source) = (open.table.edits.clone(), open.source.clone());
        let applied = [open.applied.clone(), open.waiting()].concat();
        let copied = open.copied.as_ref() == Some(&edits);
        self.work(ctx, Job::Other, move || {
            let mut sheet = sheet.edited(&edits);
            if !sheet.name.ends_with(EDITED) {
                sheet.name += EDITED;
            }
            let read = Read {
                report: examine(&sheet, &user),
                sheet,
                corrections: user,
                source,
                applied,
            };
            Some(Done::Edited(Box::new(read), copied))
        });
    }

    fn run_page(&mut self, ui: &mut Ui) {
        let Some(open) = &self.data else {
            self.nothing_open(ui, "Run a method");
            return;
        };
        let Some(answers) = open.ready() else {
            ui.heading("Run a method");
            ui.label("First look at the report on the Check file page, then press Continue.");
            if help(ui.button("Go to Check file"), "Go to Check file").clicked() {
                self.page = Page::Check;
            }
            return;
        };
        let ready = if answers.stopped() {
            (0, 0)
        } else {
            (answers.ready(), answers.in_model())
        };
        let wish = run::show(
            ui,
            &mut self.choice,
            ready,
            self.watch.as_deref(),
            open.trouble.as_deref(),
            !open.runs.is_empty(),
            open.table.edits.len(),
        );
        match wish {
            Some(run::Wish::Use) => self.go(&ui.ctx().clone(), Then::Edits),
            Some(run::Wish::Run) if !self.busy() => self.run(&ui.ctx().clone(), self.choice),
            Some(run::Wish::Stop) => {
                if let Some(watch) = &self.watch {
                    watch.stop();
                }
            }
            Some(run::Wish::Back) => self.page = Page::Answers,
            Some(run::Wish::Results) => self.page = Page::Results,
            _ => {}
        }
        if self.watch.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    fn run(&mut self, ctx: &Context, choice: Choice) {
        if self.busy() {
            return;
        }
        let Some(open) = &mut self.data else { return };
        let Some(answers) = open.ready().cloned() else {
            return;
        };
        open.trouble = None;
        let (source, sheet) = (open.origin(&answers), open.sheet.clone());
        let watch = Watch::new();
        self.watch = Some(watch.clone());
        self.work(ctx, Job::Run, move || {
            let done = run::run(choice, &sheet, &answers, source, &watch);
            Some(Done::Ran(Box::new(done)))
        });
    }

    fn ran(&mut self, done: Result<Option<Finished>, String>, moved: bool) {
        self.watch = None;
        let Some(open) = &mut self.data else { return };
        match done {
            Ok(Some(done)) => {
                let method = done.causes.method;
                open.runs.retain(|r| r.causes.method != method);
                open.runs.push(Arc::new(done));
                open.runs.sort_by_key(|r| r.causes.method);
                open.saved = None;
                open.unkept.retain(|m| *m != method);
                // The example's results are not the user's work.
                if self.going.is_none() {
                    open.unkept.push(method);
                }
                self.look.method = method;
                // Someone who went on reading or looking stays there.
                if !moved {
                    self.page = Page::Results;
                }
            }
            Ok(None) => {
                let stopped = "You stopped the run.";
                if let Some(going) = &mut self.going {
                    going.failed = Some(stopped.to_owned());
                }
                open.trouble = Some(stopped.to_owned());
            }
            Err(why) => {
                if let Some(going) = &mut self.going {
                    going.failed = Some(why.clone());
                }
                open.trouble = Some(why);
            }
        }
    }

    fn results_page(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let Some(open) = &mut self.data else {
            self.nothing_open(ui, "Results");
            return;
        };
        let Some(Ok(answers)) = &open.answers else {
            // It says what comes first.
            self.page = Page::Run;
            self.run_page(ui);
            return;
        };
        let shown = open.runs.iter().map(|r| &**r);
        let shown = shown.filter(|r| r.causes.method == self.look.method);
        let note = open.waiting_note(&shown.collect::<Vec<_>>());
        if let Some(note) = note.filter(|_| !open.runs.is_empty()) {
            ui.label(note);
        }
        let wish = results::show(
            ui,
            &mut self.look,
            &open.runs,
            &mut open.deaths,
            answers,
            open.saved.as_ref(),
            busy,
        );
        match wish {
            Some(results::Wish::Save(what)) => self.choose_where_to_save(&ui.ctx().clone(), what),
            Some(results::Wish::Run) => self.page = Page::Run,
            None => {}
        }
    }

    fn compare_page(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let Some(open) = &mut self.data else {
            self.nothing_open(ui, "Compare");
            return;
        };
        let shown: Vec<&Finished> = open.runs.iter().map(|r| &**r).collect();
        if let Some(note) = open.waiting_note(&shown).filter(|_| shown.len() > 1) {
            ui.label(note);
        }
        let saved = open.saved.as_ref();
        match compare::show(ui, &mut self.look, &open.runs, &mut open.both, saved, busy) {
            Some(results::Wish::Save(what)) => self.choose_where_to_save(&ui.ctx().clone(), what),
            Some(results::Wish::Run) => self.page = Page::Run,
            None => {}
        }
    }

    fn guide_page(&mut self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            ui.label(problem);
        }
        let busy = self.busy();
        match guide::show(ui, &mut self.topic, busy) {
            Some(guide::Wish::Start(k)) if !self.busy() => self.start(k),
            Some(guide::Wish::Open(which)) => {
                let (name, bytes) = document(which);
                let linux = cfg!(target_os = "linux");
                let home = linux.then(std::env::home_dir).flatten();
                let folder = for_browser(home.as_deref());
                let path = folder.join(name);
                match std::fs::write(&path, bytes) {
                    Ok(()) => {
                        self.problem = None;
                        ui.ctx().open_url(OpenUrl::new_tab(address(&path)));
                    }
                    Err(e) => {
                        self.problem = Some(format!(
                            "{name} could not be opened. AVA has to put a copy in {} first: {}.",
                            folder.display(),
                            in_words(&e)
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    /// Starts a worked example. The user's own work comes back when it ends.
    pub fn start(&mut self, which: usize) {
        if self.busy() {
            return;
        }
        self.end();
        self.going = Some(Tour {
            which,
            step: 0,
            there: false,
            failed: None,
            kept: self.data.take().map(Box::new),
            look: self.look,
            choice: self.choice,
        });
    }

    /// Ends the example.
    pub fn end(&mut self) {
        let Some(going) = self.going.take() else {
            return;
        };
        if let Some(watch) = &self.watch {
            watch.stop();
        }
        // Whatever still runs was the example's.
        self.loading = None;
        self.watch = None;
        self.problem = None;
        self.data = going.kept.map(|k| *k);
        self.look = going.look;
        self.choice = going.choice;
        self.page = match &self.data {
            Some(open) if !open.runs.is_empty() => Page::Results,
            Some(_) => Page::Check,
            None => Page::Open,
        };
    }

    /// The example's step, its number and how many there are.
    pub fn step(&self) -> Option<(&'static Step, usize, usize)> {
        let going = self.going.as_ref()?;
        let steps = EXAMPLES[going.which].steps;
        Some((&steps[going.step], going.step, steps.len()))
    }

    /// The step's text, once what it speaks of is there.
    pub fn step_text(&self) -> Option<String> {
        let (step, _, _) = self.step()?;
        let open = self.data.as_ref()?;
        if !self.going.as_ref()?.there {
            return None;
        }
        (step.text)(&Facts {
            sheet: &open.sheet,
            report: &open.report,
            answers: open.ready().map(|a| &**a),
            interva: open.run(Method::InterVa5).map(|r| &**r),
            insilico: open.run(Method::InSilicoVa).map(|r| &**r),
        })
    }

    /// Goes to a step of the example.
    pub fn go_to(&mut self, step: usize) {
        if let Some(going) = &mut self.going {
            going.step = step;
            going.there = false;
            going.failed = None;
        }
    }

    /// Does the next thing the example's step needs, if nothing is being done.
    fn advance(&mut self, ctx: &Context) {
        let Some((step, _, _)) = self.step() else {
            return;
        };
        let Some(going) = &self.going else { return };
        if self.busy() || going.there || going.failed.is_some() {
            return;
        }
        let data = EXAMPLES[going.which].data;
        let Some(open) = &mut self.data else {
            self.work(ctx, Job::Read, move || {
                Some(read_and_examine(data.read(), None))
            });
            return;
        };
        let fixes = match step.need {
            Need::File(n) => n,
            _ => usize::MAX,
        };
        let wanted = match data {
            Data::Sound => Corrections::default(),
            Data::Damaged => example::corrections(&open.sheet, fixes),
        };
        if open.corrections != wanted {
            open.corrections = wanted;
            self.examine(ctx, None);
            return;
        }
        let methods: &[Method] = match step.need {
            Need::File(_) => return self.arrive(step),
            Need::Answers => &[],
            Need::Run(Method::InterVa5) => &[Method::InterVa5],
            Need::Run(Method::InSilicoVa) => &[Method::InSilicoVa],
            Need::Both => &Method::ALL,
        };
        match &open.answers {
            None => return self.prepare(ctx),
            Some(Err(why)) => {
                let why = why.clone();
                if let Some(going) = &mut self.going {
                    going.failed = Some(why);
                }
                return;
            }
            Some(Ok(_)) => {}
        }
        // A run the user made on the way, with other settings, is not what the step speaks of.
        let usual = |method: Method| Choice {
            method,
            ..Choice::default()
        };
        let lacks = |m: &&Method| open.run(**m).is_none_or(|r| !r.choice.same(&usual(**m)));
        if let Some(method) = methods.iter().find(lacks) {
            let choice = usual(*method);
            self.choice = choice;
            self.run(ctx, choice);
            return;
        }
        self.arrive(step);
    }

    fn arrive(&mut self, step: &Step) {
        (step.set)(&mut self.look);
        self.page = step.page;
        if let Some(going) = &mut self.going {
            going.there = true;
        }
    }

    fn example_panel(&mut self, ui: &mut Ui) {
        let Some((step, k, of)) = self.step() else {
            return;
        };
        let text = self.step_text();
        let failed = self.going.as_ref().and_then(|g| g.failed.clone());
        let window = ui.ctx().content_rect().height();
        let mut wish = None;
        ui.horizontal(|ui| {
            let title = format!("Step {} of {of}: {}", k + 1, step.title);
            ui.label(RichText::new(title).family(look::strong()).size(16.0));
            if text.is_none() && failed.is_none() {
                ui.spinner();
            }
        });
        match (&text, &failed) {
            // In a low window the text scrolls, so that the page above it can be seen.
            (Some(text), _) => {
                let area = ScrollArea::vertical().max_height((window * 0.16).max(48.0));
                area.show(ui, |ui| ui.label(text)).inner
            }
            (None, Some(why)) => ui.label(format!("The example could not go on: {why}")),
            (None, None) => ui.weak("AVA is getting this step ready…"),
        };
        ui.horizontal(|ui| {
            let back = ui.add_enabled(k > 0, Button::new("Back"));
            if help(back, "Back").clicked() {
                wish = Some(Some(k - 1));
            }
            let label = if k + 1 < of { "Next" } else { "Finish" };
            let next = Button::new(RichText::new(label).family(look::strong()));
            if help(ui.add_enabled(text.is_some(), next), label).clicked() {
                wish = Some((k + 1 < of).then_some(k + 1));
            }
            if k + 1 < of && help(ui.button("Leave"), "Leave").clicked() {
                wish = Some(None);
            }
        });
        match wish {
            Some(Some(step)) => self.go_to(step),
            Some(None) => self.end(),
            None => {}
        }
    }

    /// `moved` if the user has gone to another page since the work began.
    fn take_done(&mut self, ctx: &Context, done: Done, moved: bool) {
        match done {
            Done::Read(done) => self.opened(*done),
            Done::Edited(read, copied) => {
                let mut open = Open::new(*read);
                open.copied = copied.then(Edits::new);
                if let Some(before) = self.data.take() {
                    open.kept = before.kept;
                }
                self.data = Some(open);
                self.page = Page::Check;
            }
            Done::Corrections(Err(why)) => {
                if let Some(open) = &mut self.data {
                    open.told = Some(format!("The corrections were not used. {why}"));
                }
            }
            Done::Corrections(Ok((corrections, unused))) => {
                self.go(ctx, Then::Correct(corrections, Some(unused)));
            }
            Done::Examined(report, unused) => {
                if let Some(open) = &mut self.data {
                    open.report = Arc::new(*report);
                    open.told = unused.map(|unused| match unused.len() {
                        0 => "The saved corrections are in use.".to_owned(),
                        _ => format!(
                            "The saved corrections are in use, but for those that do not fit this file: {}.",
                            unused.join(", ")
                        ),
                    });
                    open.answers = None;
                    open.runs.clear();
                    open.unkept.clear();
                    open.saved = None;
                    open.trouble = None;
                }
            }
            Done::Answers(done) => {
                if let Some(open) = &mut self.data {
                    open.answers = Some(done);
                    if !moved {
                        self.page = Page::Answers;
                    }
                }
            }
            Done::Ran(done) => self.ran(*done, moved),
            Done::Saved(what, holds, edits, done) => {
                if let Some(open) = &mut self.data {
                    if done.is_ok() {
                        open.unkept.retain(|m| !holds.contains(m));
                        match what {
                            What::Edited => open.copied = Some(edits),
                            What::Corrections => open.kept = open.corrections.clone(),
                            _ => {}
                        }
                    }
                    open.saved = Some(done);
                }
            }
            Done::Folder(folder) => self.folder = Some(folder),
        }
    }

    /// Says that a job ended in a fault of AVA's own, on the page where its result would be.
    fn broke(&mut self, job: Job) {
        self.watch = None;
        let broken = || BROKEN.to_owned();
        if let Some(going) = &mut self.going {
            going.failed = Some(broken());
        }
        match (&mut self.data, job) {
            (Some(open), Job::Run) => {
                open.trouble = Some(broken());
                self.page = Page::Run;
            }
            (Some(open), Job::Save) => open.saved = Some(Err(broken())),
            (Some(open), Job::Answers) => {
                open.answers = Some(Err(broken()));
                self.page = Page::Answers;
            }
            _ => {
                self.problem = Some(broken());
                self.page = Page::Open;
            }
        }
    }

    fn side(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("AVA").family(look::strong()).size(28.0));
        ui.weak("apply verbal autopsy");
        ui.add_space(12.0);
        // The pages leave room for what is below them, and scroll in a low window.
        let room = ui.available_height() - 92.0;
        let tall = (room / PAGES.len() as f32 - 3.0).clamp(22.0, 32.0);
        ScrollArea::vertical()
            .max_height(room.max(60.0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for (page, name) in PAGES {
                    let chosen = self.page == page;
                    let width = ui.available_width();
                    let button = Button::selectable(chosen, name).min_size(egui::vec2(width, tall));
                    if help(ui.add(button.right_text("")), name).clicked() {
                        self.page = page;
                    }
                }
            });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            ui.weak(format!("Drawn with {}", self.graphics));
            ui.weak(concat!("Version ", env!("CARGO_PKG_VERSION")));
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = 6.0;
                let mut theme = ui.options(|o| o.theme_preference);
                for (choice, name) in [
                    (ThemePreference::System, "Auto"),
                    (ThemePreference::Light, "Light"),
                    (ThemePreference::Dark, "Dark"),
                ] {
                    if help(ui.selectable_value(&mut theme, choice, name), name).changed() {
                        ui.ctx().set_theme(choice);
                    }
                }
            });
        });
    }
}

/// Follows the name of a file whose data were edited in AVA.
const EDITED: &str = " (edited)";

/// Where a document goes for the browser to read it. On Linux that is a folder of the user's, given
/// their home: Ubuntu's Firefox and others like it run apart from the system, and see an empty
/// temporary folder of their own.
fn for_browser(home: Option<&Path>) -> PathBuf {
    let Some(home) = home.filter(|h| h.is_dir()) else {
        return std::env::temp_dir();
    };
    let downloads = home.join("Downloads");
    if downloads.is_dir() {
        downloads
    } else {
        home.to_owned()
    }
}

/// A file's address for the browser.
fn address(path: &Path) -> String {
    let mut out = String::from("file://");
    let text = path.to_string_lossy().replace('\\', "/");
    if !text.starts_with('/') {
        out.push('/');
    }
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => {
                out.push(char::from(b));
            }
            b => out += &format!("%{b:02X}"),
        }
    }
    out
}

fn read_and_examine(loaded: Loaded, source: Option<PathBuf>) -> Done {
    Done::Read(Box::new(loaded.map(|sheet| {
        let corrections = Corrections::default();
        Read {
            report: examine(&sheet, &corrections),
            sheet,
            corrections,
            source,
            applied: Vec::new(),
        }
    })))
}

impl eframe::App for Ava {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if let Some(started) = self.started.take() {
            eprintln!("first frame after {} ms", started.elapsed().as_millis());
        }
        if let Some(going) = &self.loading {
            let (job, moved) = (going.job, going.from != self.page);
            match going.result.try_recv() {
                Ok(done) => {
                    self.loading = None;
                    if let Some(done) = done {
                        self.take_done(&ui.ctx().clone(), done, moved);
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.broke(job);
                }
            }
        }
        self.advance(&ui.ctx().clone());
        self.ask(&ui.ctx().clone());
        let dropped: Vec<PathBuf> = ui.input(|i| {
            let all = i.raw.dropped_files.iter();
            all.map(|f| f.path().to_owned()).collect()
        });
        match &dropped[..] {
            [] => {}
            // The Open page says what AVA is doing.
            _ if self.busy() => self.page = Page::Open,
            [path] => self.go(&ui.ctx().clone(), Then::Read(path.clone())),
            several => {
                self.problem = Some(format!(
                    "You dropped {} files. AVA reads one at a time. To analyse them together, copy the interviews into one file first.",
                    several.len()
                ));
                self.page = Page::Open;
            }
        }
        let side = Frame::side_top_panel(ui.style()).inner_margin(12.0);
        Panel::left("pages")
            .exact_size(190.0)
            .frame(side)
            .show(ui, |ui| self.side(ui));
        if self.going.is_some() {
            let frame = Frame::side_top_panel(ui.style())
                .fill(look::note(ui.visuals().dark_mode))
                .inner_margin(14.0);
            Panel::bottom("example")
                .frame(frame)
                .show(ui, |ui| self.example_panel(ui));
        }
        let margin = if look::low(ui) { 12.0 } else { 20.0 };
        let frame = Frame::central_panel(ui.style()).inner_margin(margin);
        CentralPanel::default()
            .frame(frame)
            .show(ui, |ui| match self.page {
                Page::Open => self.open_page(ui),
                Page::Check => self.check_page(ui),
                Page::Answers => self.answers_page(ui),
                Page::Data => self.data_page(ui),
                Page::Run => self.run_page(ui),
                Page::Results => self.results_page(ui),
                Page::Compare => self.compare_page(ui),
                Page::Guide => self.guide_page(ui),
            });
    }
}

const BROKEN: &str = "Something went wrong inside AVA. Please report it, with what you did last. Your file is as it was.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_becomes_an_address() {
        assert_eq!(
            address(Path::new("/a b/é.html")),
            "file:///a%20b/%C3%A9.html"
        );
        assert_eq!(address(Path::new("C:\\x\\y.html")), "file:///C:/x/y.html");
    }

    /// A fault in the work is told where its result would be, and AVA can go on.
    #[test]
    fn a_fault_during_work_is_told_and_frees_the_window() {
        let mut h = egui_kittest::Harness::new_eframe(|cc| Ava::new(&cc.egui_ctx, "a test", None));
        let ctx = h.ctx.clone();
        for (job, page) in [(Job::Read, Page::Open), (Job::Run, Page::Run)] {
            if job == Job::Run {
                h.state_mut().use_example(&ctx);
                while h.state().busy() {
                    h.step();
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(h.state().data.is_some());
            }
            h.state_mut()
                .work(&ctx, job, || panic!("a fault, for the test"));
            while h.state().busy() {
                h.step();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(h.state().page, page);
            let open = h.state().data.as_ref();
            let told = match job {
                Job::Run => open.and_then(|o| o.trouble.as_deref()),
                _ => h.state().problem.as_deref(),
            };
            assert_eq!(told, Some(BROKEN));
        }
    }

    #[test]
    fn on_linux_a_document_goes_where_the_browser_can_read_it() {
        assert_eq!(for_browser(None), std::env::temp_dir());
        assert_eq!(for_browser(Some(Path::new("/none"))), std::env::temp_dir());
        let home = std::env::temp_dir().join(format!("ava-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(for_browser(Some(&home)), home);
        std::fs::create_dir(home.join("Downloads")).unwrap();
        assert_eq!(for_browser(Some(&home)), home.join("Downloads"));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
