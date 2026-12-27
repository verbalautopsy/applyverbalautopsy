//! What is this file, and is it sound? (AVA 0.0.5, plan section 2a.)
//!
//! 1. [`read`] turns the user's file into a [`Sheet`] of text, whatever its encoding, separator
//!    or kind.
//! 2. [`examine`] compares the columns' names and values with every questionnaire AVA knows
//!    ([`instrument`]), and reports what it is, how sure that is, and what is wrong with the
//!    file's structure.
//!
//! The rules are fixed: the same file always gets the same verdict, with its reasons. Nothing
//! here changes the user's data. What the user decides is a [`Corrections`], applied when the
//! file is examined and later when it is converted.

pub mod answers;
mod examine;
mod identify;
pub mod instrument;
mod names;
mod read;

pub use examine::{
    Finding, Level, Report, Strange, consents, examine, good, interviews, plural, thousands,
};
pub use identify::{Candidate, Sure, Verdict};
pub use names::{Column, Corrections, Role};
pub use read::{
    OUR_COLUMNS, OtherSheet, ReadError, Sheet, for_excel, in_words, read, read_bytes, read_part,
};
