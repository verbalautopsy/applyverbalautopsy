//! The guide: one copy of every text, as data. The app shows it, and points to it where a control is;
//! nothing edits it. Tests fail if a control has no description here.

use eframe::egui::{Button, Response, RichText, ScrollArea, Ui, vec2};

use crate::look;

pub struct Page {
    pub title: &'static str,
    pub about: &'static str,
    pub parts: &'static [(&'static str, &'static str)],
}

/// A control: where it is, its label, and what it does. A label that ends in `*` stands for every
/// label that begins so.
pub struct Control {
    pub place: &'static str,
    pub label: &'static str,
    pub what: &'static str,
}

const fn c(place: &'static str, label: &'static str, what: &'static str) -> Control {
    Control { place, label, what }
}

/// What a control does, by its label: its own description, or that of the labels that begin so.
pub fn control(label: &str) -> Option<&'static Control> {
    let begins = |c: &&Control| {
        let start = c.label.strip_suffix('*');
        start.is_some_and(|s| label.starts_with(s))
    };
    let own = CONTROLS.iter().find(|c| c.label == label);
    own.or_else(|| CONTROLS.iter().find(begins))
}

/// Shows a control's description when it is pointed at.
pub fn help(response: Response, label: &str) -> Response {
    match control(label) {
        Some(c) => response.on_hover_text(c.what),
        None => response,
    }
}

/// The topics of the guide, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Topic {
    First,
    Page(usize),
    Controls,
    Files,
    Examples,
    How,
    About,
}

const PAGES: [&Page; 6] = [&CHECK, &ANSWERS, &DATA, &RUN, &RESULTS, &COMPARE];

pub fn topics() -> impl Iterator<Item = (Topic, &'static str)> {
    let pages = PAGES.iter().enumerate();
    [(Topic::First, FIRST.title)]
        .into_iter()
        .chain([(Topic::Examples, "Worked examples")])
        .chain(pages.map(|(k, p)| (Topic::Page(k), p.title)))
        .chain([
            (Topic::Files, FILES.title),
            (Topic::Controls, "Every control"),
            (Topic::How, HOW.title),
            (Topic::About, "About AVA"),
        ])
}

/// What the user asked for in the guide.
pub enum Wish {
    /// Start a worked example.
    Start(usize),
    /// Open a document that is built into the program.
    Open(Document),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Document {
    /// The full description of the methods.
    Methods,
    Licence,
    /// The licences of the libraries.
    Notices,
}

/// Draws the guide.
pub fn show(ui: &mut Ui, topic: &mut Topic, busy: bool) -> Option<Wish> {
    let mut wish = None;
    ui.horizontal_top(|ui| {
        ui.allocate_ui(vec2(200.0, ui.available_height()), |ui| {
            ui.vertical(|ui| {
                ui.set_width(200.0);
                ui.heading("Guide");
                ui.spacing_mut().item_spacing.y = 4.0;
                for (t, title) in topics() {
                    let button = Button::selectable(*topic == t, title);
                    let button = button.min_size(vec2(200.0, 26.0)).right_text("");
                    if ui.add(button).clicked() {
                        *topic = t;
                    }
                }
            });
        });
        ui.separator();
        ScrollArea::vertical()
            .id_salt(format!("{topic:?}"))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width().min(640.0));
                    match *topic {
                        Topic::First => page(ui, &FIRST),
                        Topic::Page(k) => page(ui, PAGES[k]),
                        Topic::Files => page(ui, &FILES),
                        Topic::Controls => controls(ui),
                        Topic::Examples => wish = examples(ui, busy),
                        Topic::How => {
                            page(ui, &HOW);
                            ui.add_space(8.0);
                            let label = "Open the full description";
                            if help(ui.button(label), label).clicked() {
                                wish = Some(Wish::Open(Document::Methods));
                            }
                        }
                        Topic::About => wish = about(ui),
                    }
                    ui.add_space(24.0);
                });
                look::page_keys(ui);
            });
    });
    wish
}

fn page(ui: &mut Ui, page: &Page) {
    ui.heading(page.title);
    ui.label(page.about);
    for (title, text) in page.parts {
        ui.add_space(6.0);
        ui.label(RichText::new(*title).family(look::strong()));
        ui.label(*text);
    }
}

fn controls(ui: &mut Ui) {
    ui.heading("Every control");
    ui.label("Each button, choice and field, by page. Point at a button, choice or field in the program to see the same text there.");
    let mut place = "";
    for c in CONTROLS {
        if c.place != place {
            place = c.place;
            ui.add_space(10.0);
            ui.label(RichText::new(place).family(look::strong()).size(17.0));
        }
        ui.add_space(4.0);
        let label = c.label.replace(['*'], "…");
        ui.label(RichText::new(label).family(look::strong()));
        ui.label(c.what);
    }
}

fn examples(ui: &mut Ui, busy: bool) -> Option<Wish> {
    let mut wish = None;
    ui.heading("Worked examples");
    ui.label("Each example takes you through the program on built-in data. AVA sets the controls at each step and explains what you see. The numbers come from the run itself. Next and Back move between the steps, and Leave ends the example and brings back your own file.");
    for (k, e) in crate::example::EXAMPLES.iter().enumerate() {
        ui.add_space(10.0);
        ui.label(RichText::new(e.title).family(look::strong()));
        ui.label(e.about);
        let label = format!("Start: {}", e.title);
        if help(ui.add_enabled(!busy, Button::new(&label)), &label).clicked() {
            wish = Some(Wish::Start(k));
        }
    }
    wish
}

pub const NAME: &str = "Samuel J. Clark";
pub const AFFILIATION: &str = "Department of Sociology, The Ohio State University";
pub const ORCID: &str = "0000-0002-4929-6231";
pub const EMAIL: &str = "work@samclark.net";
pub const AI: &str = "Developed with the assistance of Claude (Anthropic) as a research assistant; every scientific and software development decision is the author's, and the author reviewed everything it produced.";

/// How AVA was written. The program's README says the same.
pub const WRITTEN: [&str; 3] = [
    "AVA's code is new, written in Rust from the published papers and the WHO questionnaires. No code of the existing software was copied or translated.",
    "InSilicoVA's model was first built from its paper alone, without sight of the existing R and Java code. The existing packages were then run and read, to compare results, to look closely at items for consideration, and to settle rules that the papers do not state.",
    "The experts' table, the check's rules and the conversion tables come from the existing packages, with adjustments. AVA would not exist without them. Their authors are named below.",
];

/// How AVA compares with the existing software on deaths with known causes.
pub const COMPARED: [&str; 2] = [
    "We compared AVA with the existing software on two collections of deaths whose causes are known from hospitals or from physicians. For single deaths AVA was somewhat closer to the hospitals' causes, and there was little difference for the physicians'. For the CSMFs there was little between the two. Almost all of the gain was in deaths from injury, and most of it comes from one rule of the check, about answers on suicide and violence that contradict each other.",
    "We settled that rule, and some other details, after looking at these same deaths. The comparison should be repeated with deaths that played no part in AVA's development, and deaths in another place may give another answer. With either program, many single deaths get another cause than the known one.",
];

/// The work of others that AVA builds on. None of them is involved in AVA.
const BUILDS_ON: [(&str, &str); 6] = [
    (
        "InterVA5",
        "The published method, with the experts' table (the probbase), the cause list and the rules of the check. Peter Byass, Laith Hussain-Alkhateeb, Lucia D'Ambruoso, Samuel Clark, Justine Davies, Edward Fottrell, Jon Bird, Chodziwadziwa Kabudula, Stephen Tollman, Kathleen Kahn, Linus Schiöler and Max Petzold (2019). R package by Zehang Li, Jason Thomas, Peter Byass, Tyler McCormick, Matthew Boyas and Sam Clark. GPL-3.",
    ),
    (
        "InSilicoVA",
        "The published model. Tyler H. McCormick, Zehang Richard Li, Clara Calvert, Amelia C. Crampin, Kathleen Kahn and Samuel J. Clark (2016). R package by Zehang Richard Li, Tyler McCormick and Sam Clark.",
    ),
    (
        "openVA",
        "The R package that brings the open methods for verbal autopsy together. Zehang Richard Li (lead maintainer), Jason Thomas, Tyler H. McCormick and Samuel J. Clark. GPL-2.",
    ),
    (
        "pyCrossVA",
        "The tables that turn the WHO questionnaires into the methods' questions, adjusted in places for AVA. ekarpinskiMITRE, pkmitre, owentrigueros, Peter Choi, Yue Chu and Jason Thomas; maintained by the openVA Team. GPL-3 or later.",
    ),
    (
        "pyOpenVA",
        "The program whose functions AVA 0.0.6 offers, and the source of the built-in example, in which AVA leaves the name fields empty. Jason Thomas, with Sherry Zhao and Eungang (Peter) Choi, for the openVA Team, which Samuel J. Clark leads. GPL-3.",
    ),
    (
        "The WHO verbal autopsy questionnaires",
        "World Health Organization. AVA uses the question numbers and answer codes. The probbase, which comes from InterVA5, repeats the wording of some questions.",
    ),
];

/// What to cite, and its address. `docs/manual/using-ava.qmd` has the same.
const CITE: [(&str, &str, &str); 4] = [
    (
        "AVA",
        concat!(
            "Clark SJ. AVA (apply verbal autopsy), version ",
            env!("CARGO_PKG_VERSION"),
            ". 2026."
        ),
        "10.5281/zenodo.25070919",
    ),
    (
        "InterVA5, if you ran it",
        "Byass P, Hussain-Alkhateeb L, D'Ambruoso L, Clark S, Davies J, Fottrell E, Bird J, Kabudula C, Tollman S, Kahn K, Schiöler L, Petzold M. An integrated approach to processing WHO-2016 verbal autopsy data: the InterVA-5 model. BMC Medicine 2019; 17: 102.",
        "10.1186/s12916-019-1333-6",
    ),
    (
        "InSilicoVA, if you ran it",
        "McCormick TH, Li ZR, Calvert C, Crampin AC, Kahn K, Clark SJ. Probabilistic cause-of-death assignment using verbal autopsies. Journal of the American Statistical Association 2016; 111(515): 1036–1049.",
        "10.1080/01621459.2016.1152191",
    ),
    (
        "openVA, on which AVA builds",
        "Li ZR, Thomas J, Choi E, McCormick TH, Clark SJ. The openVA toolkit for verbal autopsies. The R Journal 2023; 14(4): 316–334.",
        "10.32614/RJ-2023-020",
    ),
];

fn about(ui: &mut Ui) -> Option<Wish> {
    let mut wish = None;
    ui.heading(concat!("AVA ", env!("CARGO_PKG_VERSION")));
    ui.label("Apply verbal autopsy: from verbal autopsy (VA) data to causes of death.");
    ui.hyperlink_to("verbalautopsy.org", "https://verbalautopsy.org");
    ui.add_space(8.0);
    ui.label(RichText::new(NAME).family(look::strong()));
    ui.label("Author, maintainer and copyright holder");
    ui.label(AFFILIATION);
    ui.label(format!("ORCID {ORCID}"));
    ui.label(EMAIL);
    ui.add_space(8.0);
    ui.label(AI);
    ui.add_space(8.0);
    ui.label(RichText::new("How to cite").family(look::strong()));
    ui.label("Please cite AVA, and the paper of each method you ran.");
    for (name, text, doi) in CITE {
        ui.label(RichText::new(name).family(look::strong()));
        ui.label(text);
        ui.hyperlink_to(format!("doi.org/{doi}"), format!("https://doi.org/{doi}"));
    }
    ui.add_space(8.0);
    ui.label(RichText::new("How AVA was written").family(look::strong()));
    for text in WRITTEN {
        ui.label(text);
    }
    ui.add_space(8.0);
    ui.label(RichText::new("How AVA compares").family(look::strong()));
    for text in COMPARED {
        ui.label(text);
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Licence").family(look::strong()));
    ui.hyperlink_to(
        "AVA's source code",
        "https://github.com/verbalautopsy/applyverbalautopsy",
    );
    ui.label("GNU General Public License. AVA's own code is under version 3 or later. The tables from InterVA5 are under version 3, so the program as a whole can be passed on under version 3. AVA comes with no warranty. Causes of death from verbal autopsy are estimates for populations, and should not be used as a diagnosis of one person.");
    ui.horizontal_wrapped(|ui| {
        for (label, document) in [
            ("Open the licence", Document::Licence),
            ("Open the libraries' licences", Document::Notices),
        ] {
            if help(ui.button(label), label).clicked() {
                wish = Some(Wish::Open(document));
            }
        }
    });
    ui.add_space(8.0);
    ui.label(RichText::new("What AVA builds on").family(look::strong()));
    ui.label("These people and packages gave verbal autopsy open, free and reproducible methods. AVA is built on what they made, with thanks.");
    for (name, text) in BUILDS_ON {
        ui.label(RichText::new(name).family(look::strong()));
        ui.label(text);
    }
    ui.weak("Apart from Samuel J. Clark, none of these authors is involved in AVA.");
    ui.add_space(8.0);
    ui.label(RichText::new("Your data").family(look::strong()));
    ui.label(
        "AVA works on this computer only. It sends nothing anywhere, and it needs no connection.",
    );
    wish
}

pub const FIRST: Page = Page {
    title: "Your first session",
    about: "AVA takes a file of verbal autopsy (VA) data and gives the causes of death, in five steps. The pages on the left are in that order.",
    parts: &[
        (
            "1. Open",
            "Choose your data file, or the built-in example, made-up VA data with 111 records.",
        ),
        (
            "2. Check file",
            "AVA says which questionnaire the file came from and whether it is sound. Correct what it finds, or go on.",
        ),
        (
            "3. Check answers",
            "AVA turns the answers into the questions the methods use, and removes answers that contradict each other. It says which records are left out, and why.",
        ),
        ("4. Run", "Choose InterVA5 or InSilicoVA, and run it."),
        (
            "5. Results",
            "See the causes of death as a plot and a table, for everyone or by age and sex. Save what you need.",
        ),
        (
            "The quickest way to learn it",
            "Take the first worked example. It goes through all five steps on the built-in data.",
        ),
        (
            "Larger letters, and keys",
            "Press Ctrl and + to make everything larger, Ctrl and - to make it smaller, and Ctrl and 0 for the usual size. On a Mac, use the Cmd key. Without a mouse, Tab goes to the next button or choice, the space bar presses it, and Page Up and Page Down move the page. If a button goes out of sight, make the window larger.",
        ),
        (
            "Which method?",
            "If you are not sure, run both and compare. InterVA5 looks at each death on its own and gives the same causes whatever other deaths are in the file. InSilicoVA learns from all the deaths together, and gives intervals that say how sure it is; it is at its best with some hundreds of deaths or more. Where they disagree, treat the result with care.",
        ),
    ],
};

pub const RUN: Page = Page {
    title: "Running a method",
    about: "Both methods read the same checked answers, and the same table of experts' judgements: how often each symptom goes with each cause.",
    parts: &[
        (
            "InterVA5",
            "Starts from how common each cause is thought to be, and changes that with every “yes” in the VA data. For 22 questions, such as “Did the baby ever cry?”, it is the “no” that counts. InterVA5 reports up to three causes for a death, or “undetermined” if none reaches 40%.",
        ),
        (
            "HIV and malaria",
            "InterVA5 needs to know how common these are where the deaths happened. Take it from what is known of the area, not from this file. The choice can change the results a good deal.",
        ),
        (
            "InSilicoVA",
            "Learns how common each cause is from the deaths themselves. It also learns the numbers behind the experts' grades, and keeps only their order. A “no” counts as evidence too. It draws possible answers again and again, and reports their mean and how much they vary.",
        ),
        (
            "Iterations",
            "How often InSilicoVA draws. The first half finds the way and is not used. 4,000 is usual.",
        ),
        (
            "Has it settled?",
            "If the CSMFs still drift at the end, the run is not long enough. AVA then goes on by itself, up to four times as long, unless you turn that off. The Results page says whether it settled.",
        ),
        (
            "The order of the grades",
            "InSilicoVA learns how often each grade means “yes”, but holds the grades in the experts' order. Real answers often do not follow that order, above all among the low grades. When a grade's probability cannot be drawn between its neighbours, InSilicoVA sets it halfway. AVA does the same, and says so on the Results page and in the log. For the lowest grade, N, this usually happens in files of several hundred deaths, whether or not the answers follow the order, and it has almost no effect on the results. For the other grades it seems to serve the model well: when we tested drawing it anyway, on real deaths with known causes, the CSMFs came out less close, because the low grades then run together.",
        ),
        (
            "Results can differ from R's",
            "AVA finds the CSMFs in another way than InSilicoVA in R, for the same model. Mostly the two agree. With some data the R program can leave a cause near zero although the deaths' answers seem to support more. This happens most often to the possible cause that comes first in the list, whichever it is, because the R program uses that cause as its fixed reference. For example, in 4,100 real deaths the first cause was sepsis: the R program gave it at most 0.03%, though its own probabilities for those deaths support 0.7% of the deaths not from injury.",
        ),
        (
            "The seed",
            "InSilicoVA uses random numbers. The seed fixes them: the same file, settings and seed give the same results on any computer. To see how much chance matters, run it again with another seed.",
        ),
        (
            "Few deaths",
            "With fewer than 100 deaths InSilicoVA warns you, and runs. Its intervals are then wide, and causes that hardly occur take up more of the deaths. With fewer than 20 deaths that are not from injury it does not run: its answer would depend on chance. Use InterVA5.",
        ),
        (
            "Deaths from injury",
            "In InSilicoVA, a “yes” to any question about an injury puts the death among the injuries. The answers about the injury alone decide which. So a death from illness after an earlier fall counts as an injury.",
        ),
    ],
};

pub const RESULTS: Page = Page {
    title: "Reading the results",
    about: "The cause-specific mortality fraction (CSMF) of a cause is the fraction of the deaths that it caused.",
    parts: &[
        (
            "InterVA5's CSMFs",
            "Each death counts for the causes it is reported to have died of, by their probabilities. What is left over is “undetermined”. Turn off “Count uncertain deaths as undetermined” to divide every death by all its probabilities; these are not InterVA5's published CSMFs.",
        ),
        (
            "InSilicoVA's CSMFs and intervals",
            "The dot is the mean. The line holds the true CSMF with a probability of 95%, if the model is right. If the lines of two causes overlap a good deal, do not say that one is more common. A very rare cause can have a CSMF just above its own line: the CSMF is the mean of many draws, and nearly all of them were zero.",
        ),
        (
            "What the intervals leave out",
            "They do not cover wrong answers, deaths that were never recorded, or experts who were wrong. The true uncertainty is larger.",
        ),
        (
            "By age and sex",
            "The page shows all the deaths, then women and girls, then men and boys, on one scale. Each has its own order of causes. Under “Sex” you can choose only one of them, and under “Age” an age group. Files, plots and copied tables hold what you see. Groups with few deaths give CSMFs that jump about; InSilicoVA's intervals show it. A group's CSMFs are the means of its own deaths' probabilities. For all deaths together InSilicoVA gives its own estimate, which leaves a little room for causes that hardly occur, so the two differ slightly. A group that holds every death shows the estimate for all deaths.",
        ),
        (
            "Each death",
            "The causes of a single death are uncertain, much more so than the CSMFs. Do not use them as a diagnosis. InSilicoVA gives a 95% interval with each probability (lower_95 and upper_95). It shows how far the probability moves with what the model learned from the deaths together. It does not cover wrong answers or wrong grades. When a cause is unlikely in nearly all the draws, the mean can lie just outside the interval. Deaths from injury have no interval, because a fixed rule sets their probabilities. InterVA5 has none, because nothing in it is left to chance.",
        ),
        (
            "Tied causes",
            "Two causes can have exactly the same probability, because the experts' grades are round numbers. They then follow the order of the cause list, and the column “tied” says so.",
        ),
        (
            "This run",
            "Shows the settings, how many deaths were used, how long it took, and for InSilicoVA whether each large CSMF settled.",
        ),
    ],
};

pub const COMPARE: Page = Page {
    title: "Comparing the methods",
    about: "When both InterVA5 and InSilicoVA have run on your deaths, this page puts their results beside each other.",
    parts: &[
        (
            "The plot",
            "Each cause has a bar for InterVA5, and below it a dot with its 95% interval for InSilicoVA. The causes stand in the order of the two CSMFs together.",
        ),
        (
            "The table",
            "The same CSMFs, and the difference: InSilicoVA's CSMF less InterVA5's. InterVA5's “undetermined” has no partner, because InSilicoVA always names a cause. So InterVA5's CSMFs are smaller overall. Turn off “Count uncertain deaths as undetermined” to divide InterVA5's undetermined deaths too.",
        ),
        (
            "The same cause",
            "AVA counts the deaths for which both methods find the same cause most probable. A death that InterVA5 leaves undetermined does not count as the same.",
        ),
        (
            "What it means",
            "The methods weigh the same answers and the same experts' grades differently, so they can differ a good deal. The page cannot say which is right. Where they agree, both can still be wrong.",
        ),
        (
            "Each death",
            "“Save your file with causes…” gives your own file with each death's cause, probability and leading causes by both methods.",
        ),
    ],
};

pub const FILES: Page = Page {
    title: "The files AVA saves",
    about: "AVA never writes over the file your data came from. The table of causes and each death's causes say in every row which method, settings and data they came from, and what you went on with. The log says all of it once, for the other files.",
    parts: &[
        (
            "Your file with notes and causes",
            "The answers of your own file, with AVA's columns in front: ID, status and note, and for each method you ran the top cause, its probability and the three leading causes. A death without a cause has “none”, and the note says why. As a coloured Excel workbook, or as CSV. The workbook's last sheet, “Key”, explains the colours and the columns.",
        ),
        (
            "The table of causes",
            "The CSMF of every cause in the groups you are looking at (all, women and girls, men and boys), with the standard deviation, median and 95% interval for InSilicoVA. The columns sex and age_group say which group a row is for. CSV.",
        ),
        (
            "The plot",
            "As on the screen, one group under the other. PDF, sharp at any size.",
        ),
        (
            "The table and the plot of both methods",
            "From the Compare page: each cause's CSMF by InterVA5 and by InSilicoVA, with InSilicoVA's interval and the difference. CSV and PDF.",
        ),
        (
            "Each death's causes",
            "One row for each record: sex, age group, up to three causes, and for InterVA5 the pregnancy status and the circumstances. You choose whether to add the probabilities (with InSilicoVA's 95% intervals, in the columns lower1_95 and upper1_95 for cause1, and so on), and the answers the method read. CSV.",
        ),
        (
            "Every probability of every death",
            "One row for each death and one column for each of the 61 causes. For InSilicoVA two more columns follow each cause, with the ends of its 95% interval (lower_95 and upper_95). CSV.",
        ),
        (
            "The log",
            "What was run, on what, with which settings; how many deaths, and how long it took; whether it settled; what you corrected in AVA; and every record that was left out or has every cause ruled out, with the reason. Text.",
        ),
        (
            "The answers and the list of changes",
            "From the Check answers page: the 353 answers for each death before and after the check, and one row for each answer the check removed. What it did with sex and age is not in that list.",
        ),
        (
            "An edited copy",
            "From the Data page: your data with the changes you made in AVA. The suggested name has yours, the date and the time in it. The time is Greenwich time (Z).",
        ),
        (
            "CSV files in Excel",
            "Where numbers are written with a decimal comma, Excel may show a CSV file in one column. Then start Excel first, choose Data, From Text/CSV, and choose the comma as the delimiter. Excel also shortens long numbers and drops zeros at the start, such as in 007. The workbook keeps them.",
        ),
    ],
};

pub const HOW: Page = Page {
    title: "How AVA works",
    about: "The methods in short. The full description has the equations, the algorithms step by step, the places where AVA differs from the existing software, and the references. It is inside the program and opens in your browser without a connection.",
    parts: &[
        (
            "1. Identify",
            "AVA compares the names of the columns and the answers in them with every questionnaire it knows. It takes the best match. If many questions are missing or another questionnaire fits almost as well, it says “Probably”, and you decide.",
        ),
        (
            "2. Convert",
            "Each record becomes 353 facts, each yes, no or missing. Durations and ages are cut into the bands the methods use. Missing stays missing.",
        ),
        (
            "3. Check",
            "An answer that does not fit the sex, the age or a leading question is removed. The check never makes an answer.",
        ),
        (
            "4. InterVA5",
            "For each death, the probability of a cause is its starting value times the experts' value for each “yes” (for 22 questions, each “no”), made to add up to 1 over the causes (Bayes' theorem). The largest is reported if it reaches 0.4, and up to two more if they reach half of it.",
        ),
        (
            "5. InSilicoVA",
            "One model of all the deaths. It finds the CSMFs, the cause of each death, and the 15 values behind the experts' grades, which must keep their order. A Markov chain draws each in turn, given the others.",
        ),
        (
            "Where AVA differs",
            "AVA follows the published methods, and builds on the existing tables and programs. In some places it does things in another way: some cells of the table, some conversions, some rules of the check and some steps of the calculation. The full description lists each kind.",
        ),
    ],
};

pub const CONTROLS: &[Control] = &[
    c("Every page", "Open", "The page where you choose a file."),
    c(
        "Every page",
        "Check file",
        "The page that says what your file is and whether it is sound.",
    ),
    c(
        "Every page",
        "Check answers",
        "The page that says what the conversion and the check did.",
    ),
    c(
        "Every page",
        "Data",
        "The page with the file as a table, to look at and to edit.",
    ),
    c(
        "Every page",
        "Run",
        "The page where you choose a method and its settings, and run it.",
    ),
    c(
        "Every page",
        "Results",
        "The page with the causes of death.",
    ),
    c(
        "Every page",
        "Compare",
        "The page with both methods' results beside each other.",
    ),
    c("Every page", "Guide", "This guide."),
    c(
        "Every page",
        "Auto",
        "Light or dark, as your computer is set.",
    ),
    c("Every page", "Light", "Dark letters on white."),
    c("Every page", "Dark", "Light letters on black."),
    c(
        "Open",
        "Choose a file…",
        "Opens a data file: CSV or other text with columns, or an Excel workbook.",
    ),
    c(
        "Open",
        "Use the built-in example",
        "Opens made-up VA data, 111 records, from the WHO 2016 questionnaire.",
    ),
    c(
        "Open",
        "If the file window does not open",
        "Lets you type or paste where the file is.",
    ),
    c(
        "Open",
        "File",
        "Where the file is, for example /Users/me/deaths.csv.",
    ),
    c("Open", "Open this file", "Opens the file you typed."),
    c(
        "Open",
        "Change the working folder…",
        "The folder where AVA starts when you open or save a file. You can always choose another in the window that opens.",
    ),
    c(
        "Open",
        "Go to Open",
        "Goes to the page where you choose a file.",
    ),
    c(
        "Every page",
        "Stay here",
        "Goes back to where you were, so that you can save first.",
    ),
    c(
        "Every page",
        "Go on without saving",
        "Does what you asked for. What the window names is lost.",
    ),
    c(
        "Check file",
        "Sheet",
        "Which sheet of the workbook AVA reads. It reads one at a time.",
    ),
    c(
        "Check file",
        "Questionnaire",
        "The questionnaire the file came from. Choose another if AVA has it wrong.",
    ),
    c(
        "Check file",
        "Version",
        "The version of the questionnaire, where it changes how an answer is read.",
    ),
    c(
        "Check file",
        "Record IDs",
        "The column that names each record. The IDs appear in every file AVA saves, so do not choose people's names. Without a column, AVA uses the row numbers.",
    ),
    c(
        "Check file",
        "Match columns to questions*",
        "Opens the list of questions the methods need that AVA did not find. Choose the column that holds each.",
    ),
    c(
        "Check file",
        "Find a question",
        "Type part of a question's name to shorten the list.",
    ),
    c(
        "Check file",
        "Choose the column that holds it",
        "The column of your file that holds the question named beside the list.",
    ),
    c(
        "Check file",
        "Use “*",
        "Takes the column whose name looks most like this question's.",
    ),
    c(
        "Check file",
        "Columns that hold the same question",
        "Opens the list of columns that seem to hold one question. Say which do not.",
    ),
    c("Check file", "Not a question", "Leaves this column out."),
    c(
        "Check file",
        "Say what unknown answers mean*",
        "Opens the list of answers the questionnaire does not have. Choose what each means.",
    ),
    c("Check file", "“*", "What this answer means."),
    c("Check file", "Undo", "Takes back this correction."),
    c(
        "Check file",
        "Undo all my corrections",
        "Takes back everything you corrected on this page.",
    ),
    c(
        "Check file",
        "Save my corrections…",
        "Saves them as a small file, to use again on another file of the same kind.",
    ),
    c(
        "Check file",
        "Use saved corrections…",
        "Reads corrections you saved before. They take the place of those on this page.",
    ),
    c("Check file", "Continue", "Goes on to the answers."),
    c(
        "Check file",
        "Continue anyway",
        "Goes on although something looks wrong. Every result says what it was.",
    ),
    c(
        "Check file",
        "Open another file",
        "Goes back to the Open page.",
    ),
    c(
        "Check answers",
        "Save your file with notes…",
        "Saves your own file with the status of each record and what is wrong with it.",
    ),
    c(
        "Check answers",
        "For Excel, in colour",
        "A workbook with red, orange and green records, a list of those to look at, and a key.",
    ),
    c(
        "Check answers",
        "For any program (CSV)",
        "The same columns without the colours.",
    ),
    c(
        "Check answers",
        "Save other files…",
        "The answers as the methods read them, and what was changed.",
    ),
    c(
        "Check answers",
        "The answers after the check",
        "For each death, y, n or - for the 353 facts, as the methods read them. AVA can open this file.",
    ),
    c(
        "Check answers",
        "The answers before the check",
        "The same, before contradicting answers were removed.",
    ),
    c(
        "Check answers",
        "The list of changes",
        "One row for each answer the check removed, with the reason.",
    ),
    c(
        "Check answers",
        "Back to Check file",
        "Goes back one page, to correct something.",
    ),
    c(
        "Check answers",
        "Go to Check file",
        "The report on the file comes first.",
    ),
    c(
        "Check answers",
        "Go on to Run",
        "Goes on to choose a method.",
    ),
    c(
        "Data",
        "Find a column",
        "Shows only the columns whose name contains this text.",
    ),
    c(
        "Data",
        "Find in rows",
        "Shows only the records with this text in some answer. It finds the cells as you changed them.",
    ),
    c(
        "Data",
        "Your name",
        "Goes into the name of the edited copy, so that others see who changed it.",
    ),
    c(
        "Data",
        "Save an edited copy…",
        "Saves the data with all your changes under a new name. Your own file stays as it is.",
    ),
    c(
        "Data",
        "Use the edited data",
        "Checks the file again with your changes. Results made before are cleared: save them first.",
    ),
    c(
        "Data",
        "Undo all edits",
        "Forgets the changes that are not in use yet.",
    ),
    c(
        "Data",
        "New value",
        "What the cell should say. Leave it empty to make the answer missing.",
    ),
    c(
        "Data",
        "Change it",
        "Keeps the new value. The cell turns yellow.",
    ),
    c("Data", "Leave it", "Closes the window and changes nothing."),
    c(
        "Run",
        "InterVA5",
        "Works out each death on its own. Quick, and the same every time.",
    ),
    c(
        "Run",
        "InSilicoVA",
        "Works out all the deaths together, with intervals.",
    ),
    c(
        "Run",
        "HIV",
        "How common deaths from HIV/AIDS are where these deaths happened. InterVA5 starts from 1 death in 20 for high, 1 in 200 for low and 1 in 100,000 for very low, before it reads the answers.",
    ),
    c(
        "Run",
        "Malaria",
        "How common deaths from malaria are where these deaths happened. InterVA5 starts from the same fractions of deaths as for HIV. It also sets sickle cell disease.",
    ),
    c(
        "Run",
        "Iterations",
        "How often InSilicoVA draws. More takes longer and gives steadier results. 4,000 is usual.",
    ),
    c(
        "Run",
        "Go on longer if the results have not settled",
        "Adds iterations, up to four times as many, until the large CSMFs no longer drift.",
    ),
    c(
        "Run",
        "Seed",
        "Fixes the random numbers. The same seed gives the same results again.",
    ),
    c(
        "Run",
        "Back to the usual settings",
        "4,000 iterations, going on if needed, and seed 1.",
    ),
    c("Run", "Run *", "Starts the method with these settings."),
    c(
        "Run",
        "Stop",
        "Ends a run of InSilicoVA. There are then no results from it.",
    ),
    c("Run", "Back to Check answers", "Goes back one page."),
    c("Run", "Go to Results", "Shows the results there are."),
    c(
        "Results",
        "Method",
        "Which method's results to show, when you have run both.",
    ),
    c("Results", "Causes", "The CSMFs, as a plot and a table."),
    c(
        "Results",
        "Each death",
        "Every record with its causes, or why it has none.",
    ),
    c("Results", "Who died", "The deaths by sex and age group."),
    c(
        "Results",
        "This run",
        "The settings, the deaths used, and whether InSilicoVA settled.",
    ),
    c(
        "Results",
        "Causes shown",
        "How many causes to show, from the most common down.",
    ),
    c("Results", "Percent", "CSMFs as percentages."),
    c("Results", "Proportion", "CSMFs as numbers from 0 to 1."),
    c(
        "Results",
        "Colour",
        "The plot's colour. Viridis, Plasma and Inferno run along the size of the CSMF, and stay clear for colour-blind readers and in grey print.",
    ),
    c("Results", "Age", "Only the deaths of this age group."),
    c(
        "Results",
        "Sex",
        "“Both, then each” shows all the deaths, then women and girls, then men and boys. Or choose one of them.",
    ),
    c(
        "Results",
        "Count uncertain deaths as undetermined",
        "On: InterVA5's published CSMFs. Off: the mean of all the deaths' probabilities, with nearly nothing left over.",
    ),
    c(
        "Results",
        "Copy the table",
        "Puts the table on the clipboard, ready for a spreadsheet or a document.",
    ),
    c(
        "Results",
        "Find a death",
        "Shows only the records with this text, such as an ID or a cause.",
    ),
    c("Results", "Deaths", "How many deaths are in each cell."),
    c(
        "Results",
        "Percent of each sex",
        "Each row adds up to 100%.",
    ),
    c(
        "Results",
        "Percent of each age group",
        "Each column adds up to 100%.",
    ),
    c(
        "Results",
        "Percent of all",
        "All the cells together add up to 100%.",
    ),
    c(
        "Results",
        "Save results…",
        "The files with this method's results.",
    ),
    c(
        "Results",
        "The table of causes (CSV)",
        "The CSMF of every cause in the groups you are looking at.",
    ),
    c("Results", "The plot (PDF)", "The plot as you see it."),
    c(
        "Results",
        "Each death's causes (CSV)",
        "One row for each record, with its causes or why it has none.",
    ),
    c(
        "Results",
        "with their probabilities",
        "Adds the probability of each cause to that file, with InSilicoVA's 95% intervals.",
    ),
    c(
        "Results",
        "with the answers the method read",
        "Adds the 353 answers after the check to that file.",
    ),
    c(
        "Results",
        "Every probability of every death (CSV)",
        "One column for each of the 61 causes, and for InSilicoVA the 95% interval of each.",
    ),
    c(
        "Results",
        "The log of the run (text)",
        "Deaths, time, settings, what you corrected and accepted, and every record without a result.",
    ),
    c(
        "Results",
        "Save your file with causes…",
        "Your own file with the status, notes and causes of each record in front.",
    ),
    c(
        "Results",
        "Run again…",
        "Goes to the Run page, to change the settings or the method.",
    ),
    c("Results", "Go to Run", "Goes to the Run page."),
    c(
        "Compare",
        "Save the comparison…",
        "The files with both methods' CSMFs. The other choices on this page are as on Results.",
    ),
    c(
        "Compare",
        "The table of both methods (CSV)",
        "Every cause's CSMF by each method, with InSilicoVA's interval and the difference.",
    ),
    c(
        "Compare",
        "The plot of both methods (PDF)",
        "The plot as you see it.",
    ),
    c("Guide", "Start: *", "Starts this worked example."),
    c("Guide", "Next", "Goes to the next step."),
    c("Guide", "Back", "Goes to the step before."),
    c(
        "Guide",
        "Leave",
        "Ends the example and brings back your own file.",
    ),
    c(
        "Guide",
        "Finish",
        "Ends the example and brings back your own file.",
    ),
    c(
        "Guide",
        "Open the full description",
        "Opens the page with the equations and algorithms in your browser. It is inside AVA, so no connection is needed.",
    ),
    c(
        "Guide",
        "Open the licence",
        "Opens AVA's licence, the GNU General Public License.",
    ),
    c(
        "Guide",
        "Open the libraries' licences",
        "Opens the licences of the open-source libraries inside AVA.",
    ),
    c(
        "Guide",
        "verbalautopsy.org",
        "AVA's web site. It opens in your browser.",
    ),
    c(
        "Guide",
        "AVA's source code",
        "The page with AVA's source and downloads. It opens in your browser.",
    ),
    c(
        "Guide",
        "doi.org/*",
        "The permanent address of AVA or of a paper. It opens in your browser.",
    ),
];

pub const CHECK: Page = Page {
    title: "Checking your file",
    about: "When you open a file, AVA works out which questionnaire it came from and whether it is sound. Nothing is analysed until you have seen this report.",
    parts: &[
        (
            "What AVA recognises",
            "WHO 2016 (all versions), WHO 2012, and files already converted to InterVA5's indicators can be analysed. WHO 2022 can be recognised now and analysed in a later version. WHO 2014, PHMRC and InterVA4 files are recognised but not analysed. Files can be CSV or Excel.",
        ),
        (
            "The colours",
            "Red: AVA cannot go on until this is put right. Orange: please look and decide. Grey: good to know. Green: fine.",
        ),
        (
            "Questionnaire",
            "If AVA has it wrong, choose the right one.",
        ),
        (
            "Match columns to questions",
            "If a column holds a question under another name, choose it here. AVA offers names that look alike first.",
        ),
        (
            "Say what unknown answers mean",
            "If your file writes 2 for no, for example, say so once. For yes and no, your choice applies to every question.",
        ),
        (
            "Correct the file, or correct it here",
            "Your file is never changed. What you correct here counts until you open another file, and every run's log lists it. “Save my corrections…” keeps it as a small file, which you can use again on the next file of the same kind. For bigger problems, correct the file itself and open it again.",
        ),
        (
            "Workbooks with several sheets",
            "AVA reads one sheet, the one that looks most like VA data, and tells you if another holds VA data too. To analyse them together, copy them into one sheet, below one row of column names.",
        ),
        (
            "What this check cannot see",
            "If the names of two yes-or-no questions were swapped, their answers look the same, so AVA cannot notice here.",
        ),
    ],
};

pub const DATA: Page = Page {
    title: "Looking at your data",
    about: "The Data page shows the file as you gave it. You can change cells here. The file itself never changes.",
    parts: &[
        (
            "Find a column",
            "Type part of a question's name, such as Id10019. Only the columns whose names contain it stay.",
        ),
        (
            "Find in rows",
            "Type any text. Only the records with that text in at least one answer stay. Capital letters do not matter.",
        ),
        (
            "The table",
            "Each row is one record and each column one question. The row numbers and the headings stay in place as you scroll. Point at a heading or a cell to see all of it. Click a heading to sort: smallest first, largest first, then as in the file.",
        ),
        (
            "Changing a cell",
            "Click a cell twice, type the new value, and press “Change it”. The cell turns yellow. The changes are only in AVA, and do not count until you press “Use the edited data”: AVA then checks the file again with them. Every run's log lists them. “Save an edited copy…” keeps them in a file.",
        ),
    ],
};

pub const ANSWERS: Page = Page {
    title: "Checking the answers",
    about: "InterVA5 and InSilicoVA read 353 yes-or-no facts about each death, not the questionnaire's own answers. AVA works them out, then checks them against each other. For example, a cough of 5 days is “yes” to a cough of less than 3 weeks.",
    parts: &[
        (
            "Yes, no and missing",
            "A question that was not asked, or was answered “don't know”, is missing. AVA never turns it into “no”. It is normal for more than half to be missing: men are not asked about pregnancy, and adults are not asked about birth.",
        ),
        (
            "Who is left out",
            "Where the file has the consent question, only records with a recorded “yes” are used. If the question is missing, AVA says so and leaves the decision to you. A death also needs a sex, an age and at least one “yes” about the illness. AVA works out one age for each death: from the dates if they are there, else from the age the respondent gave, else from the age group.",
        ),
        (
            "Numbers that mean “don't know”",
            "In some questions the questionnaires write “don't know” or “refused” as a number: 99, 88 or 999. AVA knows which, and does not read them as days or months.",
        ),
        (
            "Which version",
            "Two versions of a questionnaire can have the same columns but measure a duration in days in one and months in the other. If AVA asks, choose the version on the Check file page.",
        ),
        (
            "Answers that contradict each other",
            "A man cannot have been pregnant, and a cough he did not have cannot have lasted a week. AVA removes such answers. It never adds one: if someone had no fever but a fever of 3 days, the 3 days go and “no fever” stays. If two answers rule each other out, both go. A few of these are normal. If there are many, look at how the file was made: zeros in questions that were not asked are a common cause.",
        ),
        (
            "InterVA5's own rules",
            "The check uses the rules published with InterVA5, 1,316 of them after some adjustments. Most follow the questionnaire, but 256 remove answers it allows, and 25 more match it only at some ages. For example, they set aside the length of a newborn's illness. AVA applies them so that its results compare with the published method, and marks every answer they remove.",
        ),
        (
            "Two rules AVA keeps as published",
            "This version keeps two rules of the published methods that may deserve another look, and tells you when one affects a death. First, a death whose answers about the illness are all “no” or missing gets no cause from either method, though “no” to everything says something too. Second, InterVA5's table lets heavy bleeding after an abortion rule out the abortion as the cause, unless the VA data say that she did not die during labour or delivery. InSilicoVA reads the same table. The deaths are listed on this page and in the file with notes.",
        ),
        (
            "Your file with notes",
            "AVA can save your own file with columns added in front: the ID, a status and a note, and after a run each death's causes. Red, “left out”: the record gets no cause, and the note says why. Orange, “check”: it is analysed, but something looks wrong. Green, “ok”: nothing to correct. The Excel file has these colours, and also colours the cells each note is about. A blue cell is an answer that InterVA5's own rules set aside, with nothing to correct. Its sheet “To look at” lists the red and orange records, and a click goes to each. The CSV file has the same columns for any other program, without the colours. Excel holds 32,767 letters in a cell; the sheet “Key” says if a longer text was cut, and the CSV file has it whole.",
        ),
        (
            "Correcting and starting again",
            "Correct the file with notes, or your own, and open it in AVA. AVA leaves its columns aside and writes them afresh. The row numbers in the notes are those Excel shows for your own file.",
        ),
        (
            "The other files",
            "The answers are saved with one row for each death: its ID, then y, n or - for each of the 353. AVA can open the file again. The list of changes has one row for each answer removed, with the reason.",
        ),
    ],
};
