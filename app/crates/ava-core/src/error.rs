//! The one error type of `ava-core`.
//!
//! Every variant names what was wrong and where: the record and column for data errors, the
//! value and its context for numeric ones. Nothing in this crate panics on user data.

use thiserror::Error;

/// Errors from building or checking core values.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    // ---- Records and codings --------------------------------------------------------------
    /// A column the caller asked for is not in the input header.
    #[error("column `{column}` is required but is not in the input")]
    MissingColumn { column: String },

    /// Two header names are equal once ASCII case is ignored.
    #[error(
        "column `{column}` appears more than once in the input (names are compared without case)"
    )]
    DuplicateColumn { column: String },

    /// An indicator name is empty.
    #[error("the indicator at position {position} has an empty name")]
    EmptyIndicator { position: usize },

    /// The indicator list names one indicator twice (ignoring ASCII case).
    #[error("indicator `{indicator}` is listed more than once")]
    DuplicateIndicator { indicator: String },

    /// A data row does not have one cell per header column. Rows are counted from 1,
    /// excluding the header.
    #[error("data row {row} has {found} cells but the header has {expected}")]
    RowLength {
        row: usize,
        expected: usize,
        found: usize,
    },

    /// A record's identifier is empty. `context` says where (a data row, counted from 1
    /// excluding the header, or a record built in code).
    #[error("{context}: the identifier is empty")]
    EmptyId { context: String },

    /// Two records share an identifier.
    #[error("identifier `{id}` appears more than once")]
    DuplicateId { id: String },

    /// A cell holds text that is not a code of the coding in use.
    #[error("record `{record}`, column `{column}`: `{value}` is not a {coding} code")]
    UnknownCode {
        record: String,
        column: String,
        value: String,
        coding: String,
    },

    /// A cell holds a valid code with white space around it. Rejected rather than guessed
    /// (see docs/concepts/core/va-record-and-codings.md, decision 4).
    #[error(
        "record `{record}`, column `{column}`: `{value}` has white space around a {coding} code; \
         clean the cell first"
    )]
    PaddedCode {
        record: String,
        column: String,
        value: String,
        coding: String,
    },

    /// A record built in code has the wrong number of responses.
    #[error("record `{record}` has {found} responses for {expected} indicators")]
    ResponseCount {
        record: String,
        expected: usize,
        found: usize,
    },

    /// A custom coding is not usable (an empty code list, or a code in two lists).
    #[error("custom coding: {reason}")]
    InvalidCoding { reason: String },

    // ---- Causes ---------------------------------------------------------------------------
    /// A cause code is empty.
    #[error("the cause at position {position} has an empty code")]
    EmptyCauseCode { position: usize },

    /// Two causes share a code.
    #[error("cause code `{code}` appears more than once")]
    DuplicateCause { code: String },

    /// A cause uses a code reserved by the serialised forms.
    #[error("cause code `{code}` is reserved")]
    ReservedCauseCode { code: String },

    /// A cause index does not point into the cause list.
    #[error("{context}: cause index {index} is outside the cause list of {len}")]
    CauseIndex {
        context: String,
        index: usize,
        len: usize,
    },

    /// A cause appears twice in one ranking or assignment.
    #[error("{context}: cause index {index} appears more than once")]
    RepeatedCause { context: String, index: usize },

    // ---- Numbers --------------------------------------------------------------------------
    /// A value is negative, above its bound, or not finite.
    #[error("{context}: {value} is not a finite number in [{min}, {max}]")]
    OutOfRange {
        context: String,
        value: f64,
        min: f64,
        max: f64,
    },

    /// Values that must sum to 1 do not (beyond `SUM_TOLERANCE`).
    #[error("{context}: values sum to {sum}, not 1")]
    NotNormalised { context: String, sum: f64 },

    /// A vector has the wrong length.
    #[error("{context}: expected {expected} values, found {found}")]
    Length {
        context: String,
        expected: usize,
        found: usize,
    },

    /// Reported causes are not in non-increasing order of likelihood.
    #[error("{context}: reported causes are not in non-increasing order of likelihood")]
    Unsorted { context: String },

    /// An empty input where at least one item is needed.
    #[error("{context}: nothing to compute from")]
    Empty { context: String },

    // ---- CSMF -----------------------------------------------------------------------------
    /// Every death is indeterminate, so the indeterminate share cannot be redistributed.
    #[error("the CSMF is entirely indeterminate; there is nothing to redistribute to")]
    AllIndeterminate,

    /// The k of top k is 0.
    #[error("top k needs k >= 1; got k = {k} with N = {n_causes} causes")]
    InvalidK { k: usize, n_causes: usize },

    /// A posterior summary needs at least two draws.
    #[error("a posterior summary needs at least 2 draws, got {draws}")]
    TooFewDraws { draws: usize },

    /// An interval level outside (0, 1).
    #[error("interval level {level} is not in (0, 1)")]
    InvalidLevel { level: f64 },

    /// A reporting-rule parameter outside its range.
    #[error("reporting rule: {reason}")]
    InvalidRule { reason: String },

    // ---- Results --------------------------------------------------------------------------
    /// The data checksum is not 64 lower-case hexadecimal digits.
    #[error("data checksum `{value}` is not a SHA-256 digest (64 lower-case hex digits)")]
    InvalidChecksum { value: String },

    /// A required metadata field is empty.
    #[error("run metadata: `{field}` is empty")]
    EmptyField { field: String },

    /// A serialised result has a schema version this program does not read.
    #[error("result schema version {found} is not supported (this program reads {supported})")]
    SchemaVersion { found: u32, supported: u32 },

    /// A serialised result could not be read.
    #[error("result JSON: {reason}")]
    Json { reason: String },
}

/// The result type of `ava-core`.
pub type Result<T> = std::result::Result<T, Error>;
