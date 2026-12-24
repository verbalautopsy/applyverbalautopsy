# applyverbalautopsy <img src="brand/logo.png" align="right" height="139" alt="AVA logo" />

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25070919.svg)](https://doi.org/10.5281/zenodo.25070919)

**AVA** ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. It
installs once and works offline. Its home is **[verbalautopsy.org](https://verbalautopsy.org)**.

## The desktop program

AVA 0.0.0 runs InterVA5 and InSilicoVA on WHO 2016 and WHO 2012 interviews, on Windows, macOS and Linux. It
checks your file, explains what it finds, and shows and saves the causes of death. It needs no R, Java
or Python, and your data stay on your computer. Its code is new, written in Rust from the published papers and
the WHO questionnaires; none of the existing software's code was copied or translated.

**[Download AVA](https://github.com/verbalautopsy/applyverbalautopsy/releases)**. The source and more about it are in
[`app/`](app/README.md).

## Coming in 2027

- **The whole verbal autopsy workflow** in the program: the WHO 2022 instrument too, the other
  established methods, and calibration of the results.
- **Packages for Python, R and Rust**, for analysts who work in code.
- **Open, versioned data** behind every method (the instruments, the mappings between them, and the
  symptom–cause information), with a way for experts to propose and review corrections.

## Packages for Rust and Python

The package `applyverbalautopsy` 0.0.1 provides the two
standard measures of how well a VA method performs, from Murray et al. (2011):

- **CSMF accuracy** compares an estimated cause-specific mortality fraction (CSMF) with the true
  one: $1 - \sum_j |\hat\pi_j - \pi_j| \,/\, \bigl(2(1 - \min_j \pi_j)\bigr)$. It runs from 0 (every death
  on the rarest true cause) to 1 (a perfect estimate).
- **Chance-corrected concordance (CCC)** compares the cause assigned to each death with its true
  cause. For cause $j$, with $s_j$ the share of its deaths assigned to it and $J$ causes in the
  list, $\mathrm{CCC}_j = (s_j - 1/J)/(1 - 1/J)$ (as corrected by the erratum of 2014); the overall
  value is the mean over causes. It is 1 when every death is assigned correctly, 0 at the level of
  random assignment, and at least $-1/(J-1)$.

Both depend on the **cause list**, not only on the deaths: CSMF accuracy through the smallest true
fraction, CCC through $J$. By default the cause list is every cause that appears in either input;
pass the study's cause list when it has causes that appear in neither.

The same measures, with the same names and results, are in two packages:

| Language | Package | Folder |
|---|---|---|
| Rust | [`applyverbalautopsy` on crates.io](https://crates.io/crates/applyverbalautopsy) | `rust/` |
| Python | [`applyverbalautopsy` on PyPI](https://pypi.org/project/applyverbalautopsy/) | `python/` |

## Contact

- [help@verbalautopsy.org](mailto:help@verbalautopsy.org): general help with AVA.
- [info@verbalautopsy.org](mailto:info@verbalautopsy.org): general information about AVA and its
  related projects.
- [issue@verbalautopsy.org](mailto:issue@verbalautopsy.org): to report an issue (a problem, a
  mistake or a suggestion). Please say what happened and which version of AVA you used.

## How to cite

Clark SJ. AVA (apply verbal autopsy). Zenodo. https://doi.org/10.5281/zenodo.25070919

That DOI covers every version and resolves to the latest. Each version also has a DOI of its own,
listed on the Zenodo page; version 0.0.1 is https://doi.org/10.5281/zenodo.25070920. `CITATION.cff` gives the same
in machine-readable form (GitHub's "Cite this repository" button).

## References

- Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD. Robust metrics for assessing the
  performance of different verbal autopsy cause assignment methods in validation studies.
  *Population Health Metrics* 2011; 9:28. https://doi.org/10.1186/1478-7954-9-28
- Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD. Erratum to: Robust metrics …
  *Population Health Metrics* 2014; 12:7. https://doi.org/10.1186/1478-7954-12-7

## Authors and contributors

AVA is developed by Samuel J. Clark (The Ohio State University), leader of the
[openVA Team](https://openva.net).

| Person | Roles | Details |
|---|---|---|
| Samuel J. Clark | aut, cre, cph | Department of Sociology, The Ohio State University; ORCID [0000-0002-4929-6231](https://orcid.org/0000-0002-4929-6231); work@samclark.net |

The roles are R's (aut, cre, cph).

Developed with the assistance of Claude (Anthropic) as a research assistant; every scientific and
software development decision is the author's, and the author reviewed everything it produced.

## Licence

© 2026 Samuel J. Clark. AVA's code is open source: GPL-3.0-or-later; see `LICENSE` and `NOTICE`.
The AVA name and logo identify the official project and are not covered by the GPL (`NOTICE`;
the logo's terms are in `brand/LICENSE.md` in the source repository).
