"""AVA ("apply verbal autopsy"): accuracy measures for verbal autopsy (VA) methods.

AVA assigns causes of death from VA interviews; its home is https://verbalautopsy.org. This
package scores how well a method assigns causes. It calls AVA's Rust engine, which does every
computation.

The package's root has the two accuracy measures in standard use for VA methods (Murray et al.
2011, Population Health Metrics 9:28, with the erratum of 2014, 12:7):

- ``csmf_accuracy`` compares an estimated cause-specific mortality fraction (CSMF) with the true
  one.
- ``concordance`` gives the chance-corrected concordance (CCC) between the cause assigned to each
  death and its true cause in three forms: for each cause, as the mean over causes, and pooled
  over all deaths. ``concordance_top_k`` does the same for each death's top k causes. A death left
  without a cause has an empty ranking.
- ``csmf`` tallies the causes assigned to deaths into fractions.

Both measures depend on the cause list as well as on the deaths. By default the cause list is
every cause in either input. Pass ``causes=[...]`` when the study's list has causes that appear in
neither. Every sum is exactly rounded, so no value depends on the order of the causes or the
deaths.

Two modules hold the rest:

- ``metrics`` is AVA's metric set, versions ``ava-metrics/1`` and ``ava-metrics/2``, which scores
  a VA method's individual and population accuracy (``from applyverbalautopsy import metrics``).
- ``standard`` has the same two measures for causes given as indices into one cause list, with
  strict checks (``from applyverbalautopsy import standard``).

A long call (one that simulates) stops within one batch of draws when you press Ctrl-C, and
raises ``KeyboardInterrupt``.
"""

from . import metrics, standard
from ._engine import (
    Concordance,
    __version__,
    concordance,
    concordance_top_k,
    csmf,
    csmf_accuracy,
)

__all__ = [
    "Concordance",
    "__version__",
    "concordance",
    "concordance_top_k",
    "csmf",
    "csmf_accuracy",
    "metrics",
    "standard",
]
