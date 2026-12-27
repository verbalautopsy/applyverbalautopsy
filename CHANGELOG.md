# Changes in the packages applyverbalautopsy

## 0.0.5 (2026-12-27)

The same functions and results as in 0.0.3, with a new version number, so that the packages and the desktop program are released together from the same source. There was no version 0.0.4 of the packages.

## 0.0.3 (2026-12-26)

This version follows 0.0.1. Version 0.0.2 was withdrawn the day after its release, so everything it held is described here again, with what has changed since. The changes for code written for 0.0.2 are at the end.

### AVA's metric set

- Version 1 (`ava-metrics/1`) and version 2 (`ava-metrics/2`) of the metric set, in Rust, Python and R.
- Version 2 scores a method on three axes. I is individual accuracy, the mean of the chance-corrected accuracies of the top one, two and three causes. P is population accuracy at any CSMF. R is population accuracy at realistic CSMFs, drawn around an expected CSMF π₀ that the user gives, with concentration κ = 30, and with κ = 10 and κ = 100 reported beside it. The geometric mean of the three is the summary S. Each axis is put in a band, which gives a profile and a grade from 1 to 5.
- Version 2 holds version 1, whose main result is the joint gain in the CSMF of one death, 10, 100 and 1,000 deaths and the whole population, against the best answer that uses no information about the deaths.
- `score_v2` returns any combination of version 2's parts (`parts`), with version 1's result inside it. Other functions summarise results over test splits and sites, compare methods, and draw a standard graphic as SVG.
- R's reference may be a fixed CSMF that the user gives (`reference`), in place of the best answer made from π₀. Such scores record the reference's label and checksum, and are flagged as not `ava-metrics/2` scores.
- Beside the main scores are the chance-corrected accuracy of the top one, two and three causes, a rank-weighted score, information gain, interval gain, relative-error gain, the tree error, and the handicap from causes with no test deaths. There are diagnostics (the confusion matrix, quantity and allocation, and the method's home composition, the CSMF at which its errors cancel), and ways to compare methods (the paired difference on common populations, the corrected interval over overlapping train–test splits, and the probability that one method beats another on both levels). The measures are also given as published: mean chance-corrected concordance, CSMF accuracy by Murray et al.'s protocol, and Flaxman et al.'s chance-corrected CSMF accuracy.
- Every result is a record. The metric set's name, the package and its version, the design, the seed and a checksum of the data travel with the scores, as JSON or as a row of a CSV table.
- Each simulated score takes draws until its Monte Carlo standard error is at most 0.002 (`se_target`), up to a limit: 400,000 draws (`max_draws`) for a method scored death by death, and 1,000 (`joint_max_draws`) for a method that estimates the CSMF of each population itself. A score that reaches the limit first is marked (`short_of_target`) and flagged, and the flag names the setting to raise.
- Every simulated population has its own random stream (ChaCha20, keyed by the seed and the test split), so methods scored with the same seed see the same populations. Results are the same, bit for bit, with any number of threads; across platforms they can differ by rounding in the last digits.
- The engine is checked against a second implementation, in Python (`reference/ava-metrics`). Everything computed without simulation agrees to 1e-12, the simulated errors agree population by population when both are given the same populations, and the simulated scores agree within their simulation error.

### The packages

- The R package, in `r/`, offers everything the Python package does, with the same function names and arguments. It follows R's habits where they differ from Python's: positions and cause indices count from 1, `NA` stands for no cause, `Inf` for the whole population, and a table is a matrix with one row per death. Every function has a help page. It is built from source, which needs Rust's `cargo`, for R 4.2 or later.
- The Python package is now AVA's compiled Rust engine, with wheels for Windows, macOS and Linux, for Python 3.10 or later. It needs no other packages. `csmf`, `csmf_accuracy` and `concordance` give the same results as in 0.0.1.
- Every function that simulates takes `threads`, the number of threads to use. `0` in Rust, and `None` or `NULL` (the default) in Python and R, mean every core; `1` keeps the work on the calling thread. The results do not depend on it. In Rust, the feature `parallel` (on by default) can be turned off for targets without threads, such as WebAssembly.
- A long call can be stopped. Ctrl-C in Python, and Escape or Ctrl-C in R, stop a call that simulates within one batch of draws, with no result.
- One scored data set, in `rust/tests/golden/`, must be reproduced by the Rust crate's tests and by the tests of the Python and R packages.
- The R package names the authors of the Rust crates it carries for CRAN, in `inst/COPYRIGHTS`. Its `NEWS.md` is its own record of changes.
- The minimum Rust version is 1.85.

### The standard measures

- `concordance_top_k` gives the chance-corrected concordance of each death's top k causes, for any k below the number of causes. A death left without a cause is never concordant, and a ranking that names a cause twice is refused.
- Every concordance result also carries `pooled`, the same formula applied to all deaths at once, and `k`.
- CSMF accuracy and the mean concordance are computed with exactly rounded sums, so no result depends on the order of the causes or the deaths. Values can differ from 0.0.1's by a few units in the last place, and CSMF accuracy stays within [0, 1].
- The module `standard` gives both measures for causes given as positions in one cause list, with strict checks. Each CSMF must sum to 1 (within `SUM_TOLERANCE`, 1e-9), so a fraction of deaths with no cause must be redistributed, or made a cause of its own, first, and no ranking may name a cause twice. It is `standard` in Rust and `applyverbalautopsy.standard` in Python, with positions from 0, and `ava_standard_csmf_accuracy()` and `ava_standard_concordance()` in R, with positions from 1.

### For code written for 0.0.2

- "Skill" is now called "gain", in names and in text. `joint_skill`, `information_skill`, `relative_error_skill` and `interval_skill` are `joint_gain`, `information_gain`, `relative_error_gain` and `interval_gain`; `JointSkill` and `IntervalSkill` are `JointGain` and `IntervalGain`; the field `skill` of a scale is `gain`; JS(m) is JG(m), and the records' keys that began `js_` begin `jg_`. The metric set keeps its name, `ava-metrics/1`, and no value changes.
- The graphic's subtitle said "with 95% intervals" even when every method had one test split, and so no interval was drawn. It now says "one split, without intervals", and gives the range when methods have different numbers of splits.
- Messages, flags and the labels recorded with the design are worded more plainly. For example, the design's `standard` is now "uniform over the causes with test deaths" (it was "uniform over the causes in play"). Code that matches these texts needs the new wording.
- The metric set's measures of two CSMFs, `csmf_accuracy`, `srae` and `tree_error`, take the true CSMF first and the estimate second, `(truth, estimate)`, as the standard `csmf_accuracy` always has. In 0.0.2 they took the estimate first. CSMF accuracy and `srae` are not symmetric, so code that passes them by position would give wrong values with no error: swap the arguments, or name them. The arguments are `truth` and `estimate` in every language (they were `est` and `truth`).
- In Rust, `score`, `joint_gain`, `relative_error_gain`, `legacy_csmf_accuracy` and `chance_csmf_accuracy` take two new last arguments: `threads`, and `keep_going: Option<&mut KeepGoing>`, a check asked on the calling thread before each batch of draws (`None` keeps the behaviour of 0.0.2). `Scale` and `Concordance` have new fields, `Cell` has the variant `Flag`, and `MetricsError` and `MetricError` have new variants. An error about one death carries the death's position (`MetricsError::Death`, `MetricsError::Position`). `MetricError` is built with `thiserror`; its messages are unchanged.

## 0.0.2 (2026-12-13, withdrawn)

Version 1 of AVA's metric set, in Rust and Python. Withdrawn the next day; everything it held is in 0.0.3.

## 0.0.1 (2026-12-10)

The first release: CSMF accuracy and chance-corrected concordance (Murray et al. 2011, with the
erratum of 2014), in Rust and in Python.
