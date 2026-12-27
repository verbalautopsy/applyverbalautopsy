//! AVA's desktop program: a data file is opened, identified and checked, its answers converted and
//! checked, a method run, and the causes of death shown and saved.

pub mod answers;
pub mod app;
pub mod check;
pub mod compare;
pub mod example;
pub mod guide;
pub mod look;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod results;
pub mod run;
pub mod save;
pub mod selftest;
pub mod table;
