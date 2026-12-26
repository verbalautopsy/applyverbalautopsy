## Submission

This is a new submission. The package is written in Rust, with R wrappers, and follows "Using
Rust in CRAN packages".

## Rust

- **Bundled sources.** Every crate the package builds from is in `src/rust/vendor.tar.xz` (xz),
  made with `cargo vendor` and checked against `src/rust/Cargo.lock`. The build is offline
  (`cargo build --offline -j 2`), and nothing is downloaded at installation.
- **Authors and copyright.** The DESCRIPTION's `Copyright` field points to `inst/COPYRIGHTS`,
  which lists every bundled crate with its version, licence, source, copyright notices and authors.
  Every licence is compatible with the GPL (MIT, Apache-2.0, BSD-2-Clause, Unlicense and
  Unicode-3.0, most offered as alternatives).
- **Versions.** `SystemRequirements: Cargo (Rust's package manager), rustc >= 1.85`. The
  installation log reports the versions of `cargo` and `rustc` ("Using cargo …", "Using rustc …").
  Rust 1.85 is the first with the 2024 edition, which the package's crates use.
- **Threads.** The package uses at most two threads in its examples and tests (`threads = 2`).
  Every function that simulates takes `threads`; its results do not depend on it.

## Test environments

- macOS 27.2 (aarch64), R 4.5.3, rustc 1.100.1 and rustc 1.85.0: `R CMD check --as-cran`.

## R CMD check results

0 errors | 0 warnings | 1 note

* checking CRAN incoming feasibility ... NOTE
  Maintainer: 'Samuel J. Clark <work@samclark.net>'

  New submission

  Possibly misspelled words in DESCRIPTION:
    CSMF (17:40, 19:56)
    Flaxman (20:5)
    al (18:42, 20:16)
    et (18:39, 20:13)

  These are spelled correctly: CSMF is the abbreviation of "cause-specific mortality fraction",
  defined where it first appears; Flaxman is an author's name; "et al." is part of two citations.
