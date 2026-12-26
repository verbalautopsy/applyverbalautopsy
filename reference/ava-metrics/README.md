# ava-metrics

`ava-metrics` scores how well a verbal autopsy (VA) method assigns causes of death, for individual
deaths and for populations of deaths, with every score on the same scale. It is the Python
reference implementation of AVA's metric set `ava-metrics/1`. AVA's own implementation is written
in Rust (the crate `applyverbalautopsy`, module `metrics`) and is called from Python and from R
through the packages of the same name (in Python, `from applyverbalautopsy import metrics`). That
is the version to use. This package is not published to PyPI; it is the reference against which
the Rust version is tested.

## What the scores mean

Every score is a gain: 1 minus the method's expected error divided by the expected error of the
best answer that uses no information about the deaths. For a VA method, that information is the
interview's answers. A perfect method scores 1, and a method that learns nothing from the
information about the deaths scores 0 or less. The expected errors are averages over simulated
populations of deaths in which every CSMF is equally likely (Murray et al. 2011).

Joint gain, JG(m), measures how close the method's cause-specific mortality fraction (CSMF) is to
the true CSMF for populations of m deaths, with m equal to 1, 10, 100 and 1,000 deaths and the
whole population. JG(1) is the accuracy of the cause assigned to each death, and JG(∞) is the
accuracy of the CSMF. The mean of the five, `jg_mean`, ranks methods. It is reported with the
lowest of the five, `jg_min`, and the population size at which that lowest value occurs,
`jg_min_at`.

`sca1`, `sca2` and `sca3` are the chance-corrected accuracy with which the true cause appears among
the method's top one, two or three causes. `rr3` gives credit of 1, 1/2 or 1/3 when the true cause
is ranked first, second or third, and `information_gain` scores the probability that the method
gave to the true cause. A death left without a cause counts as an error in every score. `handicap`
is the mean joint gain of the uniform answer over the whole cause list. It falls below 0 when
some causes on the list have no test deaths, which lowers every method's scores.
`result.flags` lists this and anything else that should be read beside the scores. Methods should
be compared using the same seed, because they are then scored on the same simulated populations.
`result.legacy` contains mean chance-corrected concordance and CSMF accuracy (Murray et al. 2011)
and chance-corrected CSMF accuracy (Flaxman et al. 2015), computed as published, for comparison
with published results.

## Use

```python
from ava_metrics import encode, score

deaths = encode(causes, truth, calls=calls, probs=probs, no_cause=["R99", "Undetermined"])
result = score(deaths, rule="summed", seed=20261212, method="my method")
result.headline   # jg_mean, jg_min, jg_min_at, sca1, sca2, sca3, rr3, information_gain, handicap
result.flags      # what to read beside the scores
result.to_json()  # everything, with the design, the seed and a checksum of the data
```

`causes` is the method's cause list and `truth` is the reference cause of each death. The method's
output is given as `calls` (the top cause of each death, or up to three in order), as `probs` (one
row per death and one column per cause), or as both, and `no_cause` names the categories that
identify no cause. `rule` says how the method produces its CSMF: `"counted"` tabulates the top
causes, `"summed"` averages the probabilities, and `"joint"` runs the method on each simulated
population (pass it as `csmf_of`). The package requires Python 3.10 or later and numpy.

## Version 2's realistic design

The package also holds the realistic design of version 2 of the metric set (`ava-metrics/2`), for
the same parity check. R, the population accuracy at realistic CSMFs, is computed on populations
whose CSMFs are drawn from Dirichlet(kappa pi0). Here pi0 is the expected CSMF of the setting, such
as WHO's estimates for the country, and kappa is the concentration: a larger kappa keeps the
populations' CSMFs closer to pi0. The method is measured against the best answer that uses no
information about the deaths for such populations, which is computed exactly. A fixed CSMF can
take that answer's place (`given`).

```python
from ava_metrics import Centre, Reference, realistic_gain

pi0 = Centre.new(deaths, {"stroke": 0.3, "malaria": 0.5, "injury": 0.2}, label="made up")
curve = realistic_gain(deaths, "summed", seed=20261217, c=pi0, kappa=30)
curve.at(float("inf")).gain   # R
```

The module `realistic` also has the exact best answer (`best_constant_exact`), the expected
error of any fixed answer (`expected_error`), R at other values of kappa (`sensitivity`), the
distances from the test deaths' own CSMF (`own_mix`), R on real CSMFs (`r_observed`), individual
accuracy I (`individual`) and the summary S (`summary_gain`). The bands, profiles, grades and
summaries over splits are in the engine only.

## References

- Flaxman AD, Serina PT, Hernandez B, Murray CJL, Riley I, Lopez AD (2015). Measuring causes of
  death in populations: a new metric that corrects cause-specific mortality fractions for chance.
  *Population Health Metrics* 13:28. https://doi.org/10.1186/s12963-015-0061-1
- Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD (2011). Robust metrics for assessing the
  performance of different verbal autopsy cause assignment methods in validation studies.
  *Population Health Metrics* 9:28. https://doi.org/10.1186/1478-7954-9-28

## Authors and contributors

| Person | Roles | Details |
|---|---|---|
| Samuel J. Clark | aut, cre, cph | Department of Sociology, The Ohio State University; ORCID 0000-0002-4929-6231; work@samclark.net |

The roles are R's (aut, cre, cph).

Developed with the assistance of Claude (Anthropic) as a research assistant; every scientific and
software development decision is the author's, and the author reviewed everything it produced.

## Licence

GPL-3.0-or-later. See `LICENSE`.
