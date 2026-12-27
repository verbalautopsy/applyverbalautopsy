//! Random numbers that do not depend on the order of work, the distributions InSilicoVA draws
//! from, and the test of whether a chain has settled.
//!
//! Logarithms and exponentials come from the `libm` crate,
//! so a seed gives the same results on every system.

mod dist;
mod restricted_beta;
mod rng;
mod settled;

pub use dist::{inverse_gamma, normal, pick};
pub use restricted_beta::RestrictedBeta;
pub use rng::{Purpose, Seed, Stream};
pub use settled::{Settled, settled};
