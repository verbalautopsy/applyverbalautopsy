//! From a questionnaire's answers to the 353 yes/no indicators InterVA5 and InSilicoVA read
//! (AVA 0.0.5, plan section 3; `docs/concepts/transform/conversion.md`).
//!
//! What each indicator asks of each questionnaire is a table, `data/conversion/rules.csv`,
//! which [`rules`] reads. [`convert`] applies it to a file that `ava-intake` has read and
//! identified, and reports what it did.

mod age;
mod convert;
pub mod rules;

pub use convert::{ConvertError, Converted, Converter, Tally, Unread, convert, examine, write_csv};
