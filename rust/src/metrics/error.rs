//! The errors of the metric set. Every one names what was wrong and where. Nothing panics on
//! user data.

use thiserror::Error;

/// Why a score could not be computed.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum MetricsError {
    /// The method's cause list is not usable: an ID repeats, or a no-cause category is on it.
    #[error("the cause list {reason}")]
    CauseList {
        /// What is wrong with it.
        reason: String,
    },
    /// There are no test deaths.
    #[error("there are no test deaths")]
    NoDeaths,
    /// A label is neither a cause on the list nor a no-cause category, or a reference cause is a
    /// no-cause category.
    #[error("the {what} of death {death} ({label:?}) {reason}")]
    Label {
        /// "reference cause" or "call".
        what: &'static str,
        /// The death's position, counting from 0.
        death: usize,
        /// The label given.
        label: String,
        /// Why it cannot be coded.
        reason: &'static str,
    },
    /// A value of one death is out of range: its reference cause, a call, or its probabilities.
    #[error("the {what} of death {death} {reason}")]
    Death {
        /// "reference cause", "call" or "probabilities".
        what: &'static str,
        /// The death's position, counting from 0.
        death: usize,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// A position names no death.
    #[error("position {position} is not below the number of deaths ({deaths})")]
    Position {
        /// The position, counting from 0.
        position: usize,
        /// The number of deaths.
        deaths: usize,
    },
    /// A probability column is neither a cause nor a no-cause category.
    #[error("probability column {id:?} is neither a cause nor a no-cause category")]
    ProbabilityColumn {
        /// The column's ID.
        id: String,
    },
    /// An input has the wrong shape.
    #[error("{what} must be {expected} (got {got})")]
    Shape {
        /// The input.
        what: &'static str,
        /// The shape it must have.
        expected: String,
        /// The shape it has.
        got: String,
    },
    /// A value is out of range: an index, a probability, a parameter.
    #[error("{what}: {reason}")]
    Value {
        /// The value, and where it is.
        what: String,
        /// What it must be.
        reason: String,
    },
    /// Every score needs at least two causes with test deaths.
    #[error("every score needs at least two causes with test deaths (got {in_play})")]
    TooFewCauses {
        /// The number of causes with test deaths.
        in_play: usize,
    },
    /// The rule cannot be used here.
    #[error("{0}")]
    Rule(String),
    /// A design setting is out of range.
    #[error("{0}")]
    Design(String),
    /// A joint method failed on a set of deaths, or returned something that is not a CSMF.
    #[error("the method failed on a set of deaths: {0}")]
    Method(String),
    /// Two curves were not drawn on common populations, so they cannot be paired.
    #[error("scale {scale}: the two curves were not drawn on common populations")]
    NotPaired {
        /// The scale, as written in results.
        scale: String,
    },
    /// An iteration did not converge.
    #[error("{0} did not converge")]
    Convergence(String),
    /// The caller's check ([`KeepGoing`](super::KeepGoing)) answered that the call should stop.
    /// It stopped before its next batch of draws, and there is no result.
    #[error("stopped before the end, as asked; there is no result")]
    Interrupted,
    /// The threads asked for could not be started.
    #[error("could not start {threads} threads to simulate the draws: {reason}")]
    Threads {
        /// The number of threads asked for.
        threads: usize,
        /// Why the system refused.
        reason: String,
    },
}

/// Shorthand for results of the metric set.
pub type Result<T> = std::result::Result<T, MetricsError>;

/// A [`MetricsError::Value`].
pub(crate) fn value_error(what: impl Into<String>, reason: impl Into<String>) -> MetricsError {
    MetricsError::Value {
        what: what.into(),
        reason: reason.into(),
    }
}
