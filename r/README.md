# applyverbalautopsy (R) <img src="https://raw.githubusercontent.com/verbalautopsy/applyverbalautopsy/main/brand/logo.png" align="right" height="139" alt="AVA logo" />

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25070919.svg)](https://doi.org/10.5281/zenodo.25070919)

AVA ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. Its home is [verbalautopsy.org](https://verbalautopsy.org).

This package scores how well a method assigns causes of death, by comparing the causes it gives a set of test deaths with their true causes. It provides AVA's metric set and the two measures in standard use. Every value is computed by AVA's engine, written in Rust; the packages for [Rust](https://crates.io/crates/applyverbalautopsy) and [Python](https://pypi.org/project/applyverbalautopsy/) call the same engine, so the three give the same results under the same names. The package does not assign causes of death yet. AVA's desktop program does, and its source is in the same [repository](https://github.com/verbalautopsy/applyverbalautopsy).

## AVA's metric set

The metric set scores a method by its gain over the best answer that uses no information about the deaths:

    gain = 1 − (expected error of the method) / (expected error of that best answer)

A perfect method has a gain of 1, a method that does no better than that answer has a gain of 0, and a method that does worse has a gain below 0. The expected errors are averages over populations of deaths simulated from the test deaths.

Version 2 (`ava-metrics/2`) scores a method on three axes, I, P and R, and summarises them in a fourth number, S.

- I, individual accuracy: how often the true cause of a death is the method's top cause, or among its top two or top three causes, corrected for chance and averaged over the three.
- P, population accuracy at any CSMF: the gain in the CSMF of a whole population, averaged over populations in which every CSMF is equally likely, as in the design of Murray et al. (2011) and Flaxman et al. (2015). The best answer without information about the deaths is then the uniform CSMF.
- R, population accuracy at realistic CSMFs: the same gain, averaged over populations whose CSMFs are drawn around the expected CSMF of the setting, π₀, such as WHO's estimates for the country. The concentration κ = 30 sets how far they stray from π₀, and R is also reported at κ = 10 and κ = 100. The best answer without information about the deaths is then the best CSMF that can be chosen knowing only π₀ and κ, so R measures what the deaths' data add to knowing the setting.
- S, the summary: the geometric mean of I, P and R, with any of them below 0 counted as 0.

Each axis falls in one of three bands. It is in "none" when its value is below 0.05 or its interval reaches 0, in "good" from 0.40 for I and from 0.25 for P and R, and in "some" in between. These thresholds are placeholders until AVA's first full benchmark, and every result records the ones it used. The profile gives the bands' initials in the order I, P, R, so that G-S-N is good on I, some on P and none on R. The grade turns the profile into a number: 5 is good on all three axes, 4 is good on two and some on the third, 3 is any other profile without "none", 2 has "none" on one axis, and 1 has "none" on two or three. A standard graphic shows up to three methods together (more as small multiples), with their I, P and R in a triangle marked with the bands, their gain by population size, and a table of the numbers.

Version 2 holds version 1 (`ava-metrics/1`) whole. Version 1 measures the joint gain JG(m), the gain in the CSMF of m deaths, for m = 1 (a single death), 10, 100, 1,000 and the whole population. The error at each size is the total variation distance between the method's CSMF and the true CSMF of those deaths. Version 1's main result is the mean of the five, with the lowest beside it; P is its joint gain for the whole population. Both versions also report the chance-corrected accuracy of the top one, two and three causes, a rank-weighted score, information gain (how much probability the true cause received), interval gain, the handicap from causes in the method's list that have no test deaths, the measures in standard use with the chance-corrected CSMF accuracy of Flaxman et al. (2015), and ways to compare methods. A death left without a cause counts as an error.

The simulations take draws until a score's Monte Carlo standard error is below 0.002, up to a limit, and a score that reaches the limit first is flagged. Methods scored with the same seed and test split see the same simulated populations, so the differences between them carry little simulation error. Every result records the design, the seed and a checksum of the data, and no result depends on the number of threads used. The method is described in [the README of the Python reference implementation](https://github.com/verbalautopsy/applyverbalautopsy/blob/main/reference/ava-metrics/README.md).

## The standard measures

CSMF accuracy compares an estimated cause-specific mortality fraction (CSMF) with the true one: $1 - \sum_j |\hat\pi_j - \pi_j| \,/\, \bigl(2(1 - \min_j \pi_j)\bigr)$. It runs from 0 (every death on the rarest true cause) to 1 (a perfect estimate).

Chance-corrected concordance (CCC) compares the cause assigned to each death with its true cause. For cause $j$, with $s_j$ the proportion of its deaths assigned to it and $J$ causes in the list, $\mathrm{CCC}_j = (s_j - 1/J)/(1 - 1/J)$, as corrected by the erratum of 2014. The overall value is the mean over causes, and the pooled value applies the same formula to all deaths at once. CCC is 1 when every death is assigned correctly and 0 at the level of random assignment, and it is never below $-1/(J-1)$. For a method that ranks causes, the top-$k$ version counts a death as concordant when its true cause is among its first $k$, with chance level $k/J$.

Both measures depend on the cause list as well as on the deaths: CSMF accuracy through the smallest true fraction, and CCC through $J$. By default the cause list is every cause that appears in either input; pass the study's cause list when it has causes that appear in neither. Every sum is exactly rounded, so no result depends on the order of the causes or the deaths.

## Use (R)

The R package is built from source, which needs Rust's `cargo` (from <https://rustup.rs>):

```r
# install.packages("remotes")
remotes::install_github("verbalautopsy/applyverbalautopsy", subdir = "r")
```

The package is AVA's Rust engine, compiled when the package is installed, for R 4.2 or later on Windows, macOS and Linux. It needs no other R packages.

### Scoring a method

```r
library(applyverbalautopsy)

causes <- c("stroke", "malaria", "injury") # the method's cause list
truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
pi0 <- c(stroke = 0.3, malaria = 0.5, injury = 0.2) # the expected CSMF of the setting

d <- encode(causes, truth, calls = calls)
result <- score_v2(d, rule = "counted", seed = 20261212, method = "my method",
                   pi0 = pi0, pi0_label = "made up for this example")
result$axes_values # I, P and R: about 0.25, 0.16 and -0.61
result$axes$s; result$axes$profile; result$axes$grade # 0, "S-S-N", 2
result$version1$headline$jg_mean # version 1's mean joint gain, about 0.24
result$flags # what to read beside the scores
to_json(result) # everything, with the design, the seed and a checksum of the data
```

Each death's calls may be its top cause (a vector) or its top causes in order (a matrix with one row per death), and `probs =` adds each death's probabilities (a matrix with one column per cause, named by `prob_ids =`). `no_cause = c("R99", ...)` names the categories that assign no cause. `rule` says how the method's CSMF is formed: `"counted"` counts each death's top cause, `"summed"` takes the mean of the deaths' probabilities, and `"joint"` runs the method on each simulated population (pass `csmf_of`, a function that takes death positions and returns a CSMF). `pi0` is the expected CSMF of the setting, by cause, such as WHO's estimates for the country, and `pi0_label` records where it came from.

One test split gives one value on each axis, so its bands have no interval. Score the method on several splits, and summarise them:

```r
summary <- summarise_results(results, test_fraction = 0.25) # results: a list, one per test split
summary$profile; summary$grade
svg <- graphic(method_figure("my method", results, test_fraction = 0.25))
```

`score()` gives version 1's result alone. Methods scored with the same seed and split see the same simulated populations, so the differences between them carry little simulation error; `paired_difference()`, `corrected_interval()` and `dominance()` compare them.

### The standard measures

```r
truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
assigned <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")

concordance(truth, assigned)$mean # 0.5
csmf_accuracy(csmf(truth), csmf(assigned)) # 0.75
csmf_accuracy(c(a = 50, b = 30, c = 20), c(a = 4, b = 4, c = 2)) # counts work: 0.875
```

`concordance_top_k(truth, ranked, k)` scores each death's top k causes (`ranked` is a list with one character vector per death, empty for a death left without a cause, or a matrix with `NA`), and every concordance result has `pooled` beside `mean`, the same formula applied to all deaths at once. The functions take `causes =` for an explicit cause list, and stop with an error that names the input at fault. `ava_standard_csmf_accuracy(truth, estimate)` and `ava_standard_concordance(n_causes, truth, ranked, k)` give the same two measures for causes given as positions in one cause list (counted from 1), with strict checks: a CSMF must sum to 1, and a ranking may not name a cause twice.

### Names, threads and interrupting

The functions have the names and arguments of the Python package, and give the same values. Where Python's modules share a name, R's name carries the module: `ava_metrics_csmf_accuracy()` and `ava_standard_…`. They follow R's habits where these differ: positions and cause indices count from 1, `NA` stands for no cause, `Inf` for the whole population, and a table is a matrix with one row per death. Every function has a help page (`help(package = "applyverbalautopsy")`).

The simulations use every core of the computer unless `threads =` says how many to use (`threads = 1` keeps them on R's own thread), and the results are the same with any number of threads. Escape (or Ctrl-C in a terminal) stops a long call within a fraction of a second, as it stops any R code.

## Contact

- [help@verbalautopsy.org](mailto:help@verbalautopsy.org): general help with AVA.
- [info@verbalautopsy.org](mailto:info@verbalautopsy.org): general information about AVA and its related projects.
- [issue@verbalautopsy.org](mailto:issue@verbalautopsy.org): to report an issue (a problem, a mistake or a suggestion). Please say what happened and which version of AVA you used.

## How to cite

Clark SJ. AVA (apply verbal autopsy). Zenodo. https://doi.org/10.5281/zenodo.25070919

That DOI covers every version and resolves to the latest. Each version also has a DOI of its own, listed on the Zenodo page; version 0.0.1 is https://doi.org/10.5281/zenodo.25070920.

## References

- Flaxman AD, Serina PT, Hernandez B, Murray CJL, Riley I, Lopez AD. Measuring causes of death in populations: a new metric that corrects cause-specific mortality fractions for chance. *Population Health Metrics* 2015; 13:28. https://doi.org/10.1186/s12963-015-0061-1
- Gneiting T, Raftery AE. Strictly proper scoring rules, prediction, and estimation. *Journal of the American Statistical Association* 2007; 102:359–378. https://doi.org/10.1198/016214506000001437
- Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD. Robust metrics for assessing the performance of different verbal autopsy cause assignment methods in validation studies. *Population Health Metrics* 2011; 9:28. https://doi.org/10.1186/1478-7954-9-28
- Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD. Erratum to: Robust metrics … *Population Health Metrics* 2014; 12:7. https://doi.org/10.1186/1478-7954-12-7

## Authors and contributors

AVA is developed by Samuel J. Clark (The Ohio State University).

| Person | Roles | Details |
|---|---|---|
| Samuel J. Clark | aut, cre, cph | Department of Sociology, The Ohio State University; ORCID [0000-0002-4929-6231](https://orcid.org/0000-0002-4929-6231); work@samclark.net |

The roles are R's (aut, cre, cph).

Developed with the assistance of Claude (Anthropic) as a research assistant; every scientific and software development decision is the author's, and the author reviewed everything it produced.

## Licence

© 2026 Samuel J. Clark. AVA's code is open source: GPL-3.0-or-later; see `LICENSE` and `NOTICE`. The AVA name and logo identify the official project and are not covered by the GPL (`NOTICE`; the logo's terms are in `brand/LICENSE.md` in the source repository).
