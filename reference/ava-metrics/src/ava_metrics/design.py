"""The design of an evaluation: what version 1 of the metric set fixes, and the settings of the
simulation."""

from __future__ import annotations

from dataclasses import asdict, dataclass
from math import inf

METRIC_SET = "ava-metrics/1"

#: The preset scales, as population sizes in deaths: one death, 10, 100 and 1,000 deaths, and the
#: whole population.
SCALES: tuple[float, ...] = (1, 10, 100, 1000, inf)


@dataclass(frozen=True)
class Design:
    """Version 1's design, with the simulation settings.

    The standard is uniform over the causes with test deaths, and the populations' CSMFs are drawn
    from Dirichlet(1) over the same causes. These two are fixed by version 1 and are not settings.

    - ``scales``: the population sizes at which joint gain is computed, with ``math.inf`` for the
      whole population. The mean and minimum joint gain are taken over these.
    - ``epsilon``: the floor of the information gain.
    - ``level``: the level of the CSMF intervals.
    - ``se_target``: draws are added until the Monte Carlo standard error of every joint gain
      is below this, or until there are ``max_draws`` draws.
    - ``batch``: the number of draws in a batch. Each batch has its own random stream, so two
      methods scored with the same seed see the same populations and the same resampled deaths.
    - ``joint_batch``, ``joint_max_draws``: the batch size and the maximum number of draws for
      methods that estimate the CSMF jointly, where every draw is a run of the method.
    - ``legacy_draws``: the number of Dirichlet(1) draws for the legacy CSMF accuracy. Murray et
      al.'s protocol takes one draw per split; more draws per split give the same distribution.
    """

    scales: tuple[float, ...] = SCALES
    epsilon: float = 0.01
    level: float = 0.95
    se_target: float = 0.002
    batch: int = 2000
    max_draws: int = 400_000
    joint_batch: int = 50
    joint_max_draws: int = 1000
    legacy_draws: int = 1000

    def __post_init__(self) -> None:
        if not self.scales or any(not (m >= 1) for m in self.scales):
            raise ValueError(f"scales must be population sizes of at least 1 (got {self.scales})")
        if not 0 < self.epsilon < 1:
            raise ValueError(f"epsilon must lie in (0, 1) (got {self.epsilon})")
        if not 0 < self.level < 1:
            raise ValueError(f"level must lie in (0, 1) (got {self.level})")
        if self.se_target <= 0 or self.batch < 2 or self.joint_batch < 2:
            raise ValueError("se_target must be positive, and batches hold at least 2 draws")

    @property
    def is_standard(self) -> bool:
        """True when the design is version 1's: its scales, floor and level, and at least its
        precision."""
        v1 = Design()
        return (
            tuple(self.scales) == v1.scales
            and self.epsilon == v1.epsilon
            and self.level == v1.level
            and self.se_target <= v1.se_target
        )

    def to_dict(self) -> dict:
        d = asdict(self)
        d["scales"] = [("inf" if m == inf else int(m)) for m in self.scales]
        d["metric_set"] = METRIC_SET
        d["standard"] = "uniform over the causes with test deaths"
        d["populations"] = "Dirichlet(1) over the causes with test deaths"
        d["is_standard"] = self.is_standard
        return d
