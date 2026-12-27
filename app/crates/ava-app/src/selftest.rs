//! The check that a copy of AVA works on a computer, without a window: both methods on the built-in
//! example. The numbers must be the same on every system.

use std::sync::Arc;

use ava_intake::Corrections;
use ava_output::{Group, Method, Source};
use ava_transform::examine;

use crate::answers::Answers;
use crate::app::example;
use crate::run::{Choice, Finished, Watch, run};

/// Each method's leading cause on the example, with its share.
const EXPECTED: [(Method, &str, f64); 2] = [
    (
        Method::InterVa5,
        "Acute resp infect incl pneumonia",
        0.17185712691161117,
    ),
    (
        Method::InSilicoVa,
        "Acute resp infect incl pneumonia",
        0.16341717304763992,
    ),
];

fn leading(method: Method) -> Result<(String, f64), String> {
    let sheet = example().map_err(|e| e.to_string())?;
    let user = Corrections::default();
    let answers: Arc<Answers> = Answers::new(&sheet, &examine(&sheet, &user), &user)?;
    let source = Source {
        file: sheet.name.clone(),
        questionnaire: String::new(),
        accepted: Vec::new(),
        corrected: Vec::new(),
    };
    let choice = Choice {
        method,
        ..Choice::default()
    };
    let done: Option<Finished> = run(choice, &sheet, &answers, source, &Watch::default())?;
    let causes = done.ok_or("stopped")?.causes;
    let csmf = causes.csmf(Group::default(), true).ok_or("no deaths")?;
    let first = csmf.shares.first().ok_or("no causes")?;
    Ok((first.label.clone(), first.share))
}

/// What to print; an error if a number is not the expected one.
pub fn check() -> Result<String, String> {
    let mut text = format!("AVA {}\n", env!("CARGO_PKG_VERSION"));
    for (method, cause, share) in EXPECTED {
        let (found, got) = leading(method)?;
        text += &format!("{}: {found} {got:?}\n", method.name());
        if found != cause || (got - share).abs() > 1e-12 {
            return Err(format!("{text}Expected: {cause} {share:?}"));
        }
    }
    Ok(text + "This copy of AVA works on this computer.")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_self_test_passes() {
        super::check().unwrap();
    }
}
