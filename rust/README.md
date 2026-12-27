# applyverbalautopsy (Rust) <img src="https://raw.githubusercontent.com/verbalautopsy/applyverbalautopsy/main/brand/logo.png" align="right" height="139" alt="AVA logo" />

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25070919.svg)](https://doi.org/10.5281/zenodo.25070919)

AVA ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. Its home is [verbalautopsy.org](https://verbalautopsy.org).

This package scores how well a method assigns causes of death, by comparing the causes it gives a set of test deaths with their true causes. It provides AVA's metric set and the two measures in standard use. This crate is AVA's engine, which computes every value; the packages for [Python](https://pypi.org/project/applyverbalautopsy/) and [R](https://github.com/verbalautopsy/applyverbalautopsy/tree/main/r) call it, so the three give the same results under the same names. The package does not assign causes of death yet. AVA's desktop program does, and its source is in the same [repository](https://github.com/verbalautopsy/applyverbalautopsy).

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

## Use (Rust)

```toml
[dependencies]
applyverbalautopsy = "0.0.5"
```

### Scoring a method

```rust
use applyverbalautopsy::metrics::{Design, Parts, Realistic, Rule, Thresholds, encode, score_v2};

let causes = ["stroke", "malaria", "injury"]; // the method's cause list
let truth = ["stroke", "stroke", "malaria", "malaria", "injury", "injury"];
let calls: Vec<Vec<Option<&str>>> = ["stroke", "malaria", "malaria", "malaria", "injury", "stroke"]
    .iter()
    .map(|c| vec![Some(*c)])
    .collect();
let deaths = encode(&causes, &truth, Some(&calls), None, &[])?;

// The expected CSMF of the setting, by cause.
let pi0 = vec![("stroke".into(), 0.3), ("malaria".into(), 0.5), ("injury".into(), 0.2)];
let realistic = Realistic::new(pi0, "made up for this example");
let threads = 0; // every core; 1 runs on the calling thread alone, n on a pool of n
let keep_going = None; // or Some(check): asked before each batch of draws; false stops the call
let result = score_v2(
    &deaths, Rule::Counted, 20261212, "my method", &Design::default(), Some(&realistic), 0,
    None, Parts::default(), &Thresholds::default(), threads, keep_going,
)?;
let axes = result.axes.as_ref().unwrap();
// axes.i.value, axes.p.gain and axes.r.gain are about 0.25, 0.16 and -0.61;
// axes.s is 0, axes.profile is "S-S-N" and axes.grade is 2.
let json = result.to_json()?; // everything, with the design, the seed and a checksum of the data
```

`metrics::score` gives version 1's result alone, and `metrics::summarise_results`, `metrics::method_figure` and `metrics::graphic` summarise the results of several test splits and draw the standard graphic. Methods scored with the same seed and split see the same simulated populations, so the differences between them carry little simulation error.

### The standard measures

```rust
use applyverbalautopsy::{concordance, csmf, csmf_accuracy};

let truth = ["stroke", "stroke", "malaria", "malaria", "injury", "injury"];
let assigned = ["stroke", "malaria", "malaria", "malaria", "injury", "stroke"];

let ccc = concordance(&truth, &assigned)?; // ccc.mean == 0.5
let accuracy = csmf_accuracy(&csmf(&truth), &csmf(&assigned))?; // 0.75
```

`csmf_accuracy_with_causes` and `concordance_with_causes` take an explicit cause list. `concordance_top_k` scores each death's top k causes (an empty ranking for a death left without a cause), and every concordance result carries the pooled value beside the mean. The module `standard` has both measures for causes given as positions in one cause list, with strict checks: each CSMF must sum to 1, so a fraction left without a cause is refused, and no ranking may name a cause twice.

### Errors, threads and interrupting

Errors are returned as typed errors (`MetricError` for the standard measures, `metrics::MetricsError` for the metric set); nothing panics on bad input. The simulations use every core (the feature `parallel`, on by default; turn it off for targets without threads, such as WebAssembly), and their results do not depend on the number of threads. Every function that simulates takes `keep_going`, a check asked before each batch of draws. When it answers `false`, the call stops with `MetricsError::Interrupted` and no result. The Python and R packages use it for Ctrl-C and Escape.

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
