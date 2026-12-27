# applyverbalautopsy <img src="brand/logo.png" align="right" height="139" alt="AVA logo" />

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25070919.svg)](https://doi.org/10.5281/zenodo.25070919)

AVA ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) data. Its home is [verbalautopsy.org](https://verbalautopsy.org).

This repository holds two parts of AVA. The desktop program, in `app/`, assigns causes of death. The packages `applyverbalautopsy` for Rust, Python and R score how well a method assigns causes of death. The program is at version 0.0.6 and the packages are at 0.0.5.

AVA is a pre-release, for testing and refinement on the way to version 1.0.0. We'd be glad if you tried it and told us what you find, as an [issue here](https://github.com/verbalautopsy/applyverbalautopsy/issues) or by email to [issue@verbalautopsy.org](mailto:issue@verbalautopsy.org). Please don't put real VA data in an issue or an email. Until version 1.0.0, please don't rely on AVA alone for results you will publish or act on.

## The desktop program

AVA 0.0.6 runs InterVA5 and InSilicoVA on WHO 2016 and WHO 2012 data, on Windows, macOS and Linux. It checks your file, explains what it finds, and shows and saves the causes of death. It installs once, works offline, and needs no R, Java or Python. Your data stay on your computer. The Windows version has passed automatic tests, but nobody has tried it by hand yet. The code is new, written in Rust from the published papers and the WHO questionnaires. No code of the existing software was copied or translated. The existing packages were read and run for comparison, and the experts' table, the check's rules and the conversion tables come from them, with adjustments.

**[Download AVA](https://github.com/verbalautopsy/applyverbalautopsy/releases)**. The source and more about it are in [`app/`](app/README.md).

- [How AVA works](docs/how-ava-works.md) describes the algorithms, with their equations and steps, and each place where AVA does something else than the existing software.
- [Items for consideration in the openVA software](docs/items-for-consideration.md) lists what came up in the existing packages while AVA was written, which results it can affect, and what can be done. Each item will be offered to the package's own repository for discussion.

## Packages for Rust, Python and R

The package `applyverbalautopsy` 0.0.5 scores how well a method assigns causes of death, by comparing the causes it gives a set of test deaths with their true causes. It provides AVA's metric set and the two measures in standard use. The computations are written once, in Rust. The Python and R packages call the same compiled engine, so the three give the same results under the same names.

| Language | Package | Folder |
|---|---|---|
| Rust | [`applyverbalautopsy` on crates.io](https://crates.io/crates/applyverbalautopsy) | [`rust/`](rust/README.md) |
| Python | [`applyverbalautopsy` on PyPI](https://pypi.org/project/applyverbalautopsy/) | [`python/`](python/README.md) |
| R | `applyverbalautopsy`, installed from this repository | [`r/`](r/README.md) |

Each folder's README shows how to install the package and use it. The folder `reference/` holds a second implementation of the metric set, in Python, which the tests compare the engine with; it is not published as a package. The packages do not assign causes of death yet.

### AVA's metric set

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

The simulations take draws until a score's Monte Carlo standard error is below 0.002, up to a limit, and a score that reaches the limit first is flagged. Methods scored with the same seed and test split see the same simulated populations, so the differences between them carry little simulation error. Every result records the design, the seed and a checksum of the data, and no result depends on the number of threads used. The method is described in [the README of the Python reference implementation](reference/ava-metrics/README.md).

### The standard measures

CSMF accuracy compares an estimated cause-specific mortality fraction (CSMF) with the true one: $1 - \sum_j |\hat\pi_j - \pi_j| \,/\, \bigl(2(1 - \min_j \pi_j)\bigr)$. It runs from 0 (every death on the rarest true cause) to 1 (a perfect estimate).

Chance-corrected concordance (CCC) compares the cause assigned to each death with its true cause. For cause $j$, with $s_j$ the proportion of its deaths assigned to it and $J$ causes in the list, $\mathrm{CCC}_j = (s_j - 1/J)/(1 - 1/J)$, as corrected by the erratum of 2014. The overall value is the mean over causes, and the pooled value applies the same formula to all deaths at once. CCC is 1 when every death is assigned correctly and 0 at the level of random assignment, and it is never below $-1/(J-1)$. For a method that ranks causes, the top-$k$ version counts a death as concordant when its true cause is among its first $k$, with chance level $k/J$.

Both measures depend on the cause list as well as on the deaths: CSMF accuracy through the smallest true fraction, and CCC through $J$. By default the cause list is every cause that appears in either input; pass the study's cause list when it has causes that appear in neither. Every sum is exactly rounded, so no result depends on the order of the causes or the deaths.

## What comes next

In their next release, the packages will run InterVA5 and InSilicoVA, so that analysts who work in code can assign causes of death from Rust, Python or R, with the same results as the desktop program.

After that:

- WHO 2022 data.
- Software for doing the interviews, which checks the answers while the interview is going on.
- The other established methods, and calibration of the results.
- Open, versioned data for every method (the instruments, the mappings between them, and the symptom–cause information), with a way for experts to propose and review corrections.

## Contact

- [help@verbalautopsy.org](mailto:help@verbalautopsy.org): general help with AVA.
- [info@verbalautopsy.org](mailto:info@verbalautopsy.org): general information about AVA and its related projects.
- [issue@verbalautopsy.org](mailto:issue@verbalautopsy.org): to report an issue (a problem, a mistake or a suggestion). Please say what happened and which version of AVA you used, and leave out anything about real people.

## How to cite

Clark SJ. AVA (apply verbal autopsy). Zenodo. https://doi.org/10.5281/zenodo.25070919

That DOI covers every version and resolves to the latest. The versions on Zenodo also have a DOI each, listed there; version 0.0.1 is https://doi.org/10.5281/zenodo.25070920. `CITATION.cff` gives the same in machine-readable form (GitHub's "Cite this repository" button).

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

© 2026 Samuel J. Clark. AVA's code is open source: GPL-3.0-or-later; see `LICENSE` and `NOTICE`. The AVA name and logo identify the official project and are not covered by the GPL (`NOTICE`; the logo's terms are in [`brand/LICENSE.md`](brand/LICENSE.md)).
