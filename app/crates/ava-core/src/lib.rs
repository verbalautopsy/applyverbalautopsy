//! Records, codings, cause lists, top-cause rules, CSMFs and the result type: the core every
//! algorithm crate builds on.
//!
//! Each module implements one concept note in `docs/concepts/core/`:
//!
//! | Module | Concept note |
//! |---|---|
//! | [`record`] | `va-record-and-codings.md` |
//! | [`cause`], [`result`] | `result-type.md` |
//! | [`csmf`], [`numeric`] | `csmf.md` |
//! | [`top`] | `top-cause-rules.md` |
//!
//! The library has no global state, writes no files and does not panic on user data: every
//! fallible function returns [`Error`], which names the record, column or value at fault.

pub mod cause;
pub mod csmf;
pub mod error;
pub mod numeric;
pub mod record;
pub mod result;
pub mod top;

pub use cause::{Cause, CauseList};
pub use csmf::{Csmf, CsmfEstimate, CsmfSummary};
pub use error::{Error, Result};
pub use record::{Coding, CustomCoding, Decoded, RecordSet, Response, VaRecord};
pub use result::{DataChecksum, Outcome, RecordResult, RunMetadata, VaResult};
pub use top::{Assignment, ReportedCause, ReportingRule, TIE_TOLERANCE, rank, top_k};

/// The program name recorded in every result.
pub const PROGRAM_NAME: &str = "AVA";

/// The program version recorded in every result (the workspace version).
pub const PROGRAM_VERSION: &str = env!("CARGO_PKG_VERSION");

/// How far from 1 a total may be and still count as summing to 1. Probabilities from an
/// algorithm sum to 1 up to a few units in the last place; 1e-9 allows for that and for
/// values read back from text, and still catches real errors (percentages, missing causes).
pub const SUM_TOLERANCE: f64 = 1e-9;
