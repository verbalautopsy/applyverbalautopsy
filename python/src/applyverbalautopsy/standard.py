"""The two standard measures by cause-list position: CSMF accuracy and chance-corrected concordance.

    from applyverbalautopsy import standard
    standard.csmf_accuracy([0.5, 0.3, 0.2], [0.4, 0.4, 0.2])  # 0.875
    c = standard.concordance(3, truth=[0, 0, 1, 1, 2], ranked=[0, 1, 1, 1, 0], k=1)
    c.per_cause, c.mean, c.pooled  # about [0.25, 1.0, -0.5], 0.25, 0.4

These are Murray et al.'s measures (2011, Population Health Metrics 9:28, with the erratum of 2014,
12:7) for causes given as indices into one cause list, counted from 0, in the form a program that
has already coded its data gives them. The functions at the package's root take causes by name and
normalise or complete what they are given. The functions here do neither. They check their inputs
strictly and raise ``ValueError``, with the engine's message, when a check fails.

- ``csmf_accuracy(truth, estimate)`` takes two CSMFs over the same cause list, in the same order,
  with at least two causes. Each value must be finite and not negative, and each CSMF must sum to
  1 within ``SUM_TOLERANCE``. A CSMF that sums to less has an indeterminate fraction left in it
  and is refused. Redistribute that fraction, or make it a cause of its own, first. The value is
  ``1 - sum(|truth - estimate|) / (2 (1 - min(truth)))``, with the minimum over the whole list.
- ``concordance(n_causes, truth, ranked, k)`` takes each death's true cause and its ranked causes,
  best first, and returns a ``Concordance``. It holds the chance-corrected concordance of the top
  ``k`` causes for each cause (``per_cause``, in list order, with ``None`` for a cause with no true
  deaths), their mean, and the pooled value over all deaths. N is ``n_causes``, the number of
  causes on the list, whether or not any death has them, and ``k`` runs from 1 to N - 1. Each
  death's ranking is one index or a sequence of any length (a list, a tuple or an array). A death
  left without a cause has an empty ranking and is never concordant. ``-1`` (``metrics.NO_CAUSE``)
  may fill the end of a ranking, as in the rows of a 2-D array. No ranking may name a cause twice.

Plain sequences and numpy arrays work alike. Every sum is exactly rounded, so no value depends on
the order of the causes or the deaths. The computations are those of the Rust crate
``applyverbalautopsy`` (module ``standard``).
"""

from ._engine import SUM_TOLERANCE
from ._engine import StandardConcordance as Concordance
from ._engine import standard_concordance as concordance
from ._engine import standard_csmf_accuracy as csmf_accuracy

__all__ = ["SUM_TOLERANCE", "Concordance", "concordance", "csmf_accuracy"]
