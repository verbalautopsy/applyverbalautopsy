# applyverbalautopsy (Python) <img src="https://raw.githubusercontent.com/verbalautopsy/applyverbalautopsy/main/brand/logo.png" align="right" height="139" alt="AVA logo" />

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25070919.svg)](https://doi.org/10.5281/zenodo.25070919)

**AVA** ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. It
is in development and coming in 2027: one program for the whole VA workflow, which installs once
and works offline. Its home is **[verbalautopsy.org](https://verbalautopsy.org)**.

## Coming in 2027

- **One program** for the work now done with the [openVA](https://openva.net) software: reading VA
  data from the WHO 2012, 2016 and 2022 instruments, checking it, assigning causes with InterVA,
  InSilicoVA and the other established methods, calibrating the results, and summarising them in
  tables and graphs.
- **A desktop app** for Windows, macOS and Linux, with nothing else to install: no R, Java or
  Python.
- **Packages for Python, R and Rust**, for analysts who work in code.
- **Open, versioned data** behind every method (the instruments, the mappings between them, and the
  symptom–cause information), with a way for experts to propose and review corrections.

## Available now

AVA 0.0.1, a first release that sets up AVA's code and package repositories, provides the two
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

## Use (Python)

```sh
pip install applyverbalautopsy
```

```python
import applyverbalautopsy as ava

truth = ["stroke", "stroke", "malaria", "malaria", "injury", "injury"]
assigned = ["stroke", "malaria", "malaria", "malaria", "injury", "stroke"]

ava.concordance(truth, assigned).mean  # 0.5
ava.csmf_accuracy(ava.csmf(truth), ava.csmf(assigned))  # 0.75
ava.csmf_accuracy({"a": 50, "b": 30, "c": 20}, {"a": 4, "b": 4, "c": 2})  # counts work: 0.875
```

Both functions take `causes=[...]` for an explicit cause list, and raise `ValueError` (or
`TypeError` for a value that is not a number) on bad input. Pure Python, no dependencies, Python 3.10 or later.

## Contact

- [help@verbalautopsy.org](mailto:help@verbalautopsy.org): general help with AVA.
- [info@verbalautopsy.org](mailto:info@verbalautopsy.org): general information about AVA and its
  related projects.
- [issue@verbalautopsy.org](mailto:issue@verbalautopsy.org): to report an issue (a problem, a
  mistake or a suggestion). Please say what happened and which version of AVA you used.

## How to cite

Clark SJ. AVA (apply verbal autopsy). Zenodo. https://doi.org/10.5281/zenodo.25070919

That DOI covers every version and resolves to the latest. Each version also has a DOI of its own,
listed on the Zenodo page; version 0.0.1 is https://doi.org/10.5281/zenodo.25070920.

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
