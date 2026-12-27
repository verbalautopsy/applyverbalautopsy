# applyverbalautopsy 0.0.5

The same functions and results as in 0.0.3, with a new version number, so that the packages and the desktop program are released together from the same source.

# applyverbalautopsy 0.0.3

The first version of the R package. (The package's versions count with the Rust crate's and the Python package's, which had versions 0.0.1 and 0.0.2 before it.)

- AVA's metric set, versions 1 and 2 (`ava-metrics/1` and `ava-metrics/2`), and the two standard measures, CSMF accuracy and chance-corrected concordance (Murray et al. 2011). Every value is computed by AVA's compiled Rust engine, the same engine as in the Python package and the Rust crate, so the three give the same values.
- Version 2 scores a method on three axes: I, individual accuracy; P, population accuracy at any CSMF; and R, population accuracy at realistic CSMFs drawn around an expected CSMF that the user gives. Their geometric mean is the summary S, and each axis is put in a band, which gives a profile and a grade. `score_v2()` returns version 1's result inside its own, and `graphic()` draws the standard graphic as SVG.
- The same names and arguments as the Python package, with R's habits where they differ: positions and cause indices count from 1, `NA` stands for no cause, `Inf` for the whole population, and a table is a matrix with one row per death. Where two of Python's modules use one name, R's name carries the module: the metric set's CSMF accuracy of numeric CSMFs is `ava_metrics_csmf_accuracy()`, and the module `standard`'s functions are `ava_standard_csmf_accuracy()` and `ava_standard_concordance()`.
- Every function that takes two CSMFs (`csmf_accuracy()`, `ava_standard_csmf_accuracy()`, `ava_metrics_csmf_accuracy()`, `srae()`, `tree_error()`) takes the true CSMF first and the estimate second. CSMF accuracy and `srae()` are not symmetric, so the order matters.
- `ava_standard_csmf_accuracy()` and `ava_standard_concordance()` give the standard measures for causes given as positions in one cause list, counted from 1, with strict checks; `NA` is no cause, and `SUM_TOLERANCE` is how far a CSMF's sum may be from 1.
- Escape or Ctrl-C stops a long call that simulates within one batch of draws, with no result, and raises R's usual interrupt.
- Every function that simulates takes `threads`, the number of threads to simulate on. `NULL` (the default) uses every core, and `1` keeps the work on R's own thread. The results are the same with any number of threads.
- The package is built from source, with Rust's `cargo` and `rustc` 1.85 or later. The source package made for CRAN carries every Rust crate it needs (`src/rust/vendor.tar.xz`), so it builds offline, and `inst/COPYRIGHTS` lists each crate with its authors and licence.
