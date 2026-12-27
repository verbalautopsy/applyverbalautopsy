//! InSilicoVA: a Bayesian model of all the deaths together, which estimates the share of each
//! cause, how likely each grade of the experts' judgements makes an answer, and each death's
//! causes.
//!
//! The model as published and as its software runs it.
//! Concept note: `docs/concepts/insilico/insilicova.md`; equations and pseudo-code:
//! `docs/releases/algorithms/ava-algorithms.qmd`.

mod chain;
#[cfg(test)]
mod exact;
mod prepare;
#[cfg(test)]
mod r;
mod run;

pub use prepare::EXTERNAL;
pub use run::{
    Convergence, FEWEST, GroupDraws, Held, Intervals, Progress, Run, RunError, Settings, in_model,
    run,
};

pub const ALGORITHM: &str = "InSilicoVA";
/// The probbase and AVA's corrections to it.
pub const VERSION: &str = "2016 model, probbase v19, adjusted for AVA";

/// The causes the model covers: the first 49 and the last of the 61. The eleven between are
/// external.
pub const CAUSES: usize = 61;
