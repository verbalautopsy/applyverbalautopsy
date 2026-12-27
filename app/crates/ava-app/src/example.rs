//! The worked examples: a few steps on built-in data, each with the page it shows, what it needs to
//! have run, and a text whose numbers come from that run.

use std::borrow::Cow;

use ava_intake::{Corrections, Level, ReadError, Report, Sheet, plural, read_bytes, thousands};
use ava_output::{Age, Csmf, Group, Method, Sex, Status, written};

use crate::answers::Answers;
use crate::app::Page;
use crate::results::{Look, Tab};
use crate::run::Finished;

/// 111 made-up interviews exported from the WHO 2016 (v1.5.1) form, from pyOpenVA.
const SOUND: &str = include_str!("../assets/example-who2016.csv");

/// The data an example works on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Data {
    Sound,
    /// The same, damaged on purpose.
    Damaged,
}

impl Data {
    pub fn read(self) -> Result<Sheet, ReadError> {
        match self {
            Data::Sound => read_bytes("The built-in example", SOUND.as_bytes()),
            Data::Damaged => read_bytes("The damaged example", damaged().as_bytes()),
        }
    }
}

/// The example with its sex column renamed and recoded, and an interview in it twice.
fn damaged() -> String {
    let sex = "consented-deceased_CRVS-info_on_deceased-Id10019";
    let text = SOUND
        .replacen(sex, "gender", 1)
        .replace(",female,", ",2,")
        .replace(",male,", ",1,");
    let twice = text.lines().nth(5).unwrap_or_default().to_owned();
    text + &twice + "\n"
}

/// How far the work must have gone for a step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    /// The file is checked, with so many of the example's corrections made.
    File(usize),
    /// The answers are checked.
    Answers,
    Run(Method),
    /// Both methods have run.
    Both,
}

/// What a step's text can speak of.
pub struct Facts<'a> {
    pub sheet: &'a Sheet,
    pub report: &'a Report,
    pub answers: Option<&'a Answers>,
    pub interva: Option<&'a Finished>,
    pub insilico: Option<&'a Finished>,
}

pub struct Step {
    pub title: &'static str,
    pub page: Page,
    pub need: Need,
    pub set: fn(&mut Look),
    pub text: fn(&Facts) -> Option<String>,
}

pub struct Example {
    pub title: &'static str,
    pub about: &'static str,
    pub data: Data,
    pub steps: &'static [Step],
}

/// The corrections an example makes to the damaged file, one after the other.
pub fn corrections(sheet: &Sheet, how_many: usize) -> Corrections {
    let mut user = Corrections::default();
    if how_many > 0
        && let Some(c) = sheet.headers.iter().position(|h| h == "gender")
    {
        user.columns.insert(c, Some("Id10019".to_owned()));
    }
    if how_many > 1 {
        for (value, code) in [("1", "male"), ("2", "female")] {
            let key = ("id10019".to_owned(), value.to_owned());
            user.answers.insert(key, code.to_owned());
        }
    }
    user
}

/// The usual view, from which each step starts.
fn fresh(look: &mut Look, method: Method, tab: Tab) {
    *look = Look {
        method,
        tab,
        ..Look::default()
    };
}

fn share(csmf: &Csmf, k: usize) -> Option<(&str, f64)> {
    csmf.shares.get(k).map(|s| (s.label.as_str(), s.share))
}

fn percent(x: f64) -> String {
    written(x, true)
}

pub const EXAMPLES: [Example; 4] = [
    Example {
        title: "From a file to causes of death with InterVA5",
        about: "The whole way once: open, check, run and read the results.",
        data: Data::Sound,
        steps: &[
            Step {
                title: "What is this file?",
                page: Page::Check,
                need: Need::File(0),
                set: |_| {},
                text: |f| {
                    let title = f.report.verdict.candidates.first()?.title();
                    let ask = f.report.findings.iter().filter(|x| x.level == Level::Ask);
                    Some(format!(
                        "The file has {} and {} columns. AVA found that it comes from {title}, from the names of the columns and the answers in them. The page lists {}. Read what it says, then go on. With your own file this is the moment to correct things.",
                        plural(f.sheet.rows.len(), "interview", "interviews"),
                        thousands(f.sheet.headers.len()),
                        plural(ask.count(), "thing to look at", "things to look at"),
                    ))
                },
            },
            Step {
                title: "Are the answers sound?",
                page: Page::Answers,
                need: Need::Answers,
                set: |_| {},
                text: |f| {
                    let a = f.answers?;
                    Some(format!(
                        "AVA turned the answers into 353 facts about each death and compared them with each other. {} can be analysed. {} left out, for example because no consent was recorded; the page says why. You can save your own file here with a note on every interview that needs a look.",
                        plural(a.ready(), "death", "deaths"),
                        match a.review.count(Status::LeftOut) {
                            1 => "1 interview is".to_owned(),
                            n => format!("{} interviews are", thousands(n)),
                        },
                    ))
                },
            },
            Step {
                title: "The causes of death",
                page: Page::Results,
                need: Need::Run(Method::InterVa5),
                set: |look| fresh(look, Method::InterVa5, Tab::Causes),
                text: |f| {
                    let run = f.interva?;
                    let all = run.causes.csmf(Group::default(), true)?;
                    let (first, second) = (share(&all, 0)?, share(&all, 1)?);
                    Some(format!(
                        "InterVA5 has run, with {}. The most common cause is “{}” with {} of the deaths, then “{}” with {}. {} is undetermined: deaths, or parts of deaths, for which no cause stood out.",
                        run.causes.settings(),
                        first.0,
                        percent(first.1),
                        second.0,
                        percent(second.1),
                        percent(all.undetermined?),
                    ))
                },
            },
            Step {
                title: "Each death",
                page: Page::Results,
                need: Need::Run(Method::InterVa5),
                set: |look| fresh(look, Method::InterVa5, Tab::Deaths),
                text: |f| {
                    let run = f.interva?;
                    let records = run.causes.result.records();
                    let given = records.iter().filter_map(|r| r.assignment());
                    let none = given.filter(|a| a.causes().is_empty()).count();
                    Some(format!(
                        "One row for each interview, with up to three causes and their probabilities. {} The last column says why an interview has no cause. A single death's cause is far less certain than the CSMFs of all the deaths.",
                        match none {
                            0 => "Here one cause stood out in every death.".to_owned(),
                            1 => "1 death is undetermined: no cause stood out.".to_owned(),
                            n => format!(
                                "{} deaths are undetermined: no cause stood out.",
                                thousands(n)
                            ),
                        },
                    ))
                },
            },
            Step {
                title: "Keep the results",
                page: Page::Results,
                need: Need::Run(Method::InterVa5),
                set: |look| fresh(look, Method::InterVa5, Tab::Causes),
                text: |f| {
                    let run = f.interva?;
                    Some(format!(
                        "“Save results…” has the table, the plot, each death's causes and the log. “Save your file with causes…” gives back all {} with their status, notes and causes in front. The log says that they were made by InterVA5 with {}.",
                        plural(f.sheet.rows.len(), "interview", "interviews"),
                        run.causes.settings(),
                    ))
                },
            },
        ],
    },
    Example {
        title: "The same deaths with InSilicoVA",
        about: "Intervals, and whether the results have settled.",
        data: Data::Sound,
        steps: &[
            Step {
                title: "The choices",
                page: Page::Run,
                need: Need::Run(Method::InSilicoVa),
                set: |look| look.method = Method::InSilicoVa,
                text: |f| {
                    let run = f.insilico?;
                    let s = run.causes.sampled()?;
                    // The user may have run it again with others.
                    let how = run.choice.insilico;
                    let usual = if how == ava_insilico::Settings::default() {
                        "the usual settings, "
                    } else {
                        ""
                    };
                    Some(format!(
                        "InSilicoVA needs no level for HIV or malaria: it learns from the deaths how common each cause is. AVA has just run it with {usual}{} iterations and seed {}. It used {} in the model and set {} from injury apart.",
                        thousands(how.iterations),
                        how.seed,
                        plural(s.in_model, "death", "deaths"),
                        plural(s.injuries, "death", "deaths"),
                    ))
                },
            },
            Step {
                title: "Has it settled?",
                page: Page::Results,
                need: Need::Run(Method::InSilicoVa),
                set: |look| fresh(look, Method::InSilicoVa, Tab::Run),
                text: |f| {
                    let s = f.insilico?.causes.sampled()?;
                    let passed = s.convergence.iter().filter(|c| c.test.passed()).count();
                    Some(format!(
                        "Look here first. Of {} with more than 2% of the deaths, {} settled after {} iterations. {}",
                        plural(s.convergence.len(), "cause", "causes"),
                        if passed == s.convergence.len() {
                            "all".to_owned()
                        } else {
                            thousands(passed)
                        },
                        thousands(s.iterations),
                        if s.settled {
                            "So the results can be used."
                        } else {
                            "With your own data you would now run it again with more iterations. With few deaths, as here, some CSMFs can keep drifting."
                        },
                    ))
                },
            },
            Step {
                title: "CSMFs with intervals",
                page: Page::Results,
                need: Need::Run(Method::InSilicoVa),
                set: |look| fresh(look, Method::InSilicoVa, Tab::Causes),
                text: |f| {
                    let all = f.insilico?.causes.csmf(Group::default(), true)?;
                    let s = all.shares.first()?;
                    let i = s.spread?;
                    Some(format!(
                        "“{}” has {} of the deaths. The line runs from {} to {}: if the model is right, the true CSMF lies there with a probability of 95%. With only {} the lines are long. Where two lines overlap a good deal, do not say that one cause is more common.",
                        s.label,
                        percent(s.share),
                        percent(i.lower),
                        percent(i.upper),
                        plural(all.deaths, "death", "deaths"),
                    ))
                },
            },
            Step {
                title: "Beside InterVA5",
                page: Page::Compare,
                need: Need::Both,
                set: |look| fresh(look, Method::InterVa5, Tab::Causes),
                text: |f| {
                    let g = Group::default();
                    let a = f.interva?.causes.csmf(g, true)?;
                    let b = f.insilico?.causes.csmf(g, true)?;
                    let first = share(&b, 0)?;
                    let same = a.shares.iter().find(|s| s.label == first.0)?;
                    Some(format!(
                        "Now both have run, and the Compare page puts them beside each other: for all the deaths, then for women and girls, then for men and boys. InterVA5 gives “{}” {}, where InSilicoVA gave {}. The two methods weigh the same answers differently. Where they agree, both can still be wrong: they read the same answers and the same experts' table.",
                        first.0,
                        percent(same.share),
                        percent(first.1),
                    ))
                },
            },
        ],
    },
    Example {
        title: "A file with problems",
        about: "What AVA finds in a damaged file, and how to put it right without leaving the program.",
        data: Data::Damaged,
        steps: &[
            Step {
                title: "AVA cannot go on",
                page: Page::Check,
                need: Need::File(0),
                set: |_| {},
                text: |f| {
                    let stop = f.report.findings.iter().find(|x| x.level == Level::Stop)?;
                    Some(format!(
                        "This is the built-in example, damaged on purpose. The column with the sex is called “gender”, and holds 1 and 2. One interview is in the file twice. In red AVA says: “{}”. Until that is put right, the button to go on is off.",
                        stop.title,
                    ))
                },
            },
            Step {
                title: "Say which column holds the sex",
                page: Page::Check,
                need: Need::File(1),
                set: |_| {},
                text: |f| {
                    let i = f.report.instrument()?;
                    let sex = |s: &&ava_intake::Strange| i.fields[s.field].name == "Id10019";
                    let all = f.report.strange.iter().filter(sex);
                    let n = all.map(|s| s.count).sum::<usize>();
                    Some(format!(
                        "Under “Match columns to questions”, “gender” is now chosen for the question Id10019. AVA reads the column, and finds {} it does not know: the 1s and 2s.",
                        plural(n, "answer", "answers"),
                    ))
                },
            },
            Step {
                title: "Say what 1 and 2 mean",
                page: Page::Check,
                need: Need::File(2),
                set: |_| {},
                text: |f| {
                    let ask = f.report.findings.iter().filter(|x| x.level == Level::Ask);
                    Some(format!(
                        "Under “Say what unknown answers mean”, 1 now stands for male and 2 for female. The red is gone, and {} in orange. The file on your disk would still be as it was: AVA keeps the corrections, and writes them into the log of every run.",
                        match ask.count() {
                            1 => "1 thing is left".to_owned(),
                            n => format!("{} things are left", thousands(n)),
                        },
                    ))
                },
            },
            Step {
                title: "What is left",
                page: Page::Answers,
                need: Need::Answers,
                set: |_| {},
                text: |f| {
                    let a = f.answers?;
                    let twice = a.review.rows.last()?;
                    Some(format!(
                        "{} can be analysed, and {} should be looked at. The interview that is there twice has this note: “{}” AVA leaves that decision to you.",
                        plural(a.ready(), "death", "deaths"),
                        plural(a.review.count(Status::Check), "interview", "interviews"),
                        twice.note(Status::Check),
                    ))
                },
            },
            Step {
                title: "Correct it in Excel, or here",
                page: Page::Data,
                need: Need::Answers,
                set: |_| {},
                text: |f| {
                    let a = f.answers?;
                    Some(format!(
                        "To correct many interviews, save the file with notes from the Check answers page: in Excel, {} orange and {} red, with the cells coloured, and AVA opens the corrected file again. To change a few cells, click one twice here, and save an edited copy.",
                        match a.review.count(Status::Check) {
                            1 => "1 is".to_owned(),
                            n => format!("{} are", thousands(n)),
                        },
                        thousands(a.review.count(Status::LeftOut)),
                    ))
                },
            },
        ],
    },
    Example {
        title: "Comparing ages and sexes",
        about: "The causes in one group beside another, and what can be said of it.",
        data: Data::Sound,
        steps: &[
            Step {
                title: "Who died",
                page: Page::Results,
                need: Need::Run(Method::InSilicoVa),
                set: |look| fresh(look, Method::InSilicoVa, Tab::People),
                text: |f| {
                    let n = f.insilico?.causes.people();
                    let of = |a: usize| n[0][a] + n[1][a];
                    Some(format!(
                        "Start with the numbers. There are {}, {} and {}. A CSMF of a small group rests on few deaths.",
                        plural(of(0), "adult", "adults"),
                        plural(of(1), "child", "children"),
                        plural(of(2), "neonate", "neonates"),
                    ))
                },
            },
            Step {
                title: "Women",
                page: Page::Results,
                need: Need::Run(Method::InSilicoVa),
                set: |look| group(look, Sex::Female),
                text: |f| sexes(f, Sex::Female),
            },
            Step {
                title: "Men",
                page: Page::Results,
                need: Need::Run(Method::InSilicoVa),
                set: |look| group(look, Sex::Male),
                text: |f| sexes(f, Sex::Male),
            },
            Step {
                title: "Save each group",
                page: Page::Results,
                need: Need::Run(Method::InSilicoVa),
                set: |look| {
                    group(look, Sex::Male);
                    look.view.top = 5;
                },
                text: |f| {
                    let men = Group {
                        sex: Some(Sex::Male),
                        age: Some(Age::Adult),
                    };
                    let all = f.insilico?.causes.csmf(men, true)?;
                    Some(format!(
                        "The plot now shows the 5 most common causes of the {}. “Save results…” saves the plot as you see it, and the table with every cause of this group. For both sexes, women and men in one file, choose “Both, then each”. The names of the files say which group it is.",
                        plural(all.deaths, "man", "men"),
                    ))
                },
            },
        ],
    },
];

fn group(look: &mut Look, sex: Sex) {
    fresh(look, Method::InSilicoVa, Tab::Causes);
    look.group = Group {
        sex: Some(sex),
        age: Some(Age::Adult),
    };
}

/// The commonest cause of the adults of one sex, beside the other's.
fn sexes(f: &Facts, sex: Sex) -> Option<String> {
    let of = |sex| {
        let g = Group {
            sex: Some(sex),
            age: Some(Age::Adult),
        };
        f.insilico?.causes.csmf(g, true)
    };
    let (here, there) = match sex {
        Sex::Female => (of(Sex::Female)?, of(Sex::Male)?),
        Sex::Male => (of(Sex::Male)?, of(Sex::Female)?),
    };
    let (ours, theirs) = match sex {
        Sex::Female => ("women", "men"),
        Sex::Male => ("men", "women"),
    };
    let top = here.shares.iter().find(|s| s.spread.is_some())?;
    let same = there.shares.iter().find(|s| s.cause == top.cause)?;
    let (a, b) = (top.spread?, same.spread?);
    let apart = a.lower > b.upper || b.lower > a.upper;
    let says: Cow<str> = match apart {
        true => {
            "The two intervals do not overlap, so the difference is hard to put down to chance."
                .into()
        }
        false => "The two intervals overlap, so this file does not show that they differ.".into(),
    };
    Some(format!(
        "Age and Sex now show the {} adult {ours}. Of the causes the model covers, “{}” is the most common, with {} ({} to {}). Among the {theirs} it has {} ({} to {}). {says}",
        thousands(here.deaths),
        top.label,
        percent(top.share),
        percent(a.lower),
        percent(a.upper),
        percent(same.share),
        percent(b.lower),
        percent(b.upper),
    ))
}
