//! The files AVA writes for people (AVA 0.0.5, plan section 2c).
//!
//! [`Review`] says of each row of the user's file whether AVA can use it, what is wrong with it,
//! and in which cells. [`write_xlsx`] and [`write_csv`] write the file as AVA received it, with
//! that in columns of AVA's own in front ([`ava_intake::OUR_COLUMNS`]). When AVA reads such a
//! file again, it leaves those columns aside.
//!
//! [`Causes`] holds what a method said of the deaths, in one form for both methods, with the
//! shares of the causes in any group of them, their plot, and the files made of them.

mod causes;
mod compare;
mod picture;
mod review;
mod saved;
mod write;

pub use causes::{Age, CELLS, Causes, Csmf, Group, Method, Sampled, Sex, Share, Spread, Who, who};
pub use compare::{Compared, Pair, compare, compared_csv};
pub use picture::{
    Colours, Ink, Measure, Picture, Reach, Shape, Side, View, helvetica, plot, plot_both, reach,
    reach_of_both, writable,
};
pub use review::{Mark, Review, Row, Status, found};
pub use saved::{
    Added, Source, Want, csmf_csv, deaths_csv, in_words, log, probabilities_csv, written,
};
pub use write::{About, WriteError, write_csv, write_xlsx};
