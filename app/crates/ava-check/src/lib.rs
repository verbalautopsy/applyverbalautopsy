//! The consistency rules: which questions a death could not have been asked, given its sex, its
//! age and its other answers. An answer to such a question becomes missing. No answer is made.
//!
//! Concept note: `docs/concepts/check/consistency-rules.md`. The rules are InterVA-5's (probbase
//! v19), corrected; each knows whether the WHO 2016 questionnaire rules the answer out too.

mod check;
mod report;
mod rules;

pub use check::{Change, CheckError, Checked, Why, check};
pub use report::{reason, write_changes};
pub use rules::{Indicator, Kind, Rule, indicators, rules};
