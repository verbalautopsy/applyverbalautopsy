"""The test deaths and what a method said about each, checked and coded by cause index."""

from __future__ import annotations

import hashlib
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from math import isnan

import numpy as np

#: The code for "no cause", used for a death left without a cause and for a call of a no-cause
#: category.
NO_CAUSE = -1

#: The number of ranked calls kept per death.
RANKS = 3


@dataclass(frozen=True, eq=False)
class Deaths:
    """Test deaths, coded against the method's cause list.

    - ``causes``: the method's cause list, J cause IDs. No-cause categories are not on it.
    - ``truth``: each death's reference cause, as an index into ``causes``.
    - ``calls``: each death's top three causes, as indices into ``causes``, with ``NO_CAUSE``
      (-1) at any rank where the method gave no cause or called a no-cause category.
    - ``probs``: each death's probabilities for the J causes, or None. Each row sums to at most 1.
      The remaining probability is indeterminate and counts as an error.

    Make one with ``encode``, which takes labels.
    """

    causes: tuple[str, ...]
    truth: np.ndarray
    calls: np.ndarray
    probs: np.ndarray | None = None

    def __post_init__(self) -> None:
        J, n = len(self.causes), len(self.truth)
        if len(set(self.causes)) != J:
            raise ValueError("the cause list repeats an ID")
        if n == 0:
            raise ValueError("there are no test deaths")
        truth = np.asarray(self.truth)
        if truth.ndim != 1 or not np.issubdtype(truth.dtype, np.integer):
            raise ValueError("truth must be a vector of cause indices")
        if truth.min() < 0 or truth.max() >= J:
            raise ValueError("a reference cause is not on the cause list")
        calls = np.asarray(self.calls)
        if calls.shape != (n, RANKS) or not np.issubdtype(calls.dtype, np.integer):
            raise ValueError(f"calls must be an (n, {RANKS}) array of cause indices")
        if calls.min() < NO_CAUSE or calls.max() >= J:
            raise ValueError("a call is not on the cause list")
        if self.probs is not None:
            p = np.asarray(self.probs, dtype=float)
            if p.shape != (n, J):
                raise ValueError(f"probs must be an (n, J) = ({n}, {J}) array")
            if not np.all(np.isfinite(p)) or p.min() < 0:
                raise ValueError("probs must be finite and not negative")
            over = np.flatnonzero(p.sum(axis=1) > 1 + 1e-9)
            if over.size:
                raise ValueError(f"the probabilities of death {over[0]} sum to more than 1")
            object.__setattr__(self, "probs", p)
        object.__setattr__(self, "truth", truth.astype(np.int64))
        object.__setattr__(self, "calls", calls.astype(np.int64))

    @property
    def n(self) -> int:
        return len(self.truth)

    @property
    def J(self) -> int:
        return len(self.causes)

    @property
    def in_play(self) -> np.ndarray:
        """The causes with at least one test death, as sorted indices."""
        return np.unique(self.truth)

    def subset(self, mask: np.ndarray | Sequence[int]) -> Deaths:
        """The deaths selected by a boolean mask or by indices, such as one site or subgroup."""
        idx = np.asarray(mask)
        return Deaths(
            self.causes,
            self.truth[idx],
            self.calls[idx],
            None if self.probs is None else self.probs[idx],
        )

    def checksum(self) -> str:
        """SHA-256 of the cause list and every input, recorded with each result."""
        h = hashlib.sha256()
        h.update("\x1f".join(self.causes).encode())
        for a in (self.truth, self.calls, self.probs):
            if a is not None:
                h.update(np.ascontiguousarray(a).tobytes())
        return h.hexdigest()


def _is_blank(label: object) -> bool:
    return label is None or label == "" or (isinstance(label, float) and isnan(label))


def ranked_calls(probs: np.ndarray, k: int = RANKS) -> np.ndarray:
    """Each death's top k causes from its probabilities.

    Ties go to the cause listed first. Only causes with positive probability are called, so a
    death with fewer than k such causes gets NO_CAUSE at the remaining ranks.
    """
    p = np.asarray(probs, dtype=float)
    order = np.argsort(-p, axis=1, kind="stable")[:, :k]
    top = np.take_along_axis(p, order, axis=1)
    calls = np.where(top > 0, order, NO_CAUSE)
    if calls.shape[1] < k:
        pad = np.full((len(calls), k - calls.shape[1]), NO_CAUSE)
        calls = np.hstack([calls, pad])
    return calls


def encode(
    causes: Sequence[str],
    truth: Iterable[str],
    calls: Iterable[str | None] | Iterable[Sequence[str | None]] | None = None,
    probs: np.ndarray | None = None,
    prob_ids: Sequence[str] | None = None,
    no_cause: Iterable[str] = (),
) -> Deaths:
    """Code labelled data against the method's cause list.

    - ``causes``: the method's cause list, as IDs.
    - ``truth``: each death's reference cause ID.
    - ``calls``: each death's top cause, or its top causes in order, of which up to three are
      kept. A missing call (None, an empty string or NaN) or a no-cause category means no cause at
      that rank. When ``calls`` is None, the calls are taken from ``probs``.
    - ``probs``: each death's probabilities, one column per ID in ``prob_ids``.
    - ``prob_ids``: the IDs of the columns of ``probs``, by default the cause list. Columns of
      no-cause categories are dropped, so their probability is indeterminate.
    - ``no_cause``: the IDs of categories that name no cause, for example ICD-10 R99,
      "Undetermined" or "Indeterminate". They are not causes. A call of one counts as an error,
      and probability given to one is indeterminate.

    An ID that is neither a cause nor a no-cause category raises an error, and so does a reference
    cause that is not on the cause list, because the method and the data must be coded the same
    way.
    """
    causes = tuple(str(c) for c in causes)
    index = {c: i for i, c in enumerate(causes)}
    blank = {str(c) for c in no_cause}
    if blank & set(index):
        raise ValueError(f"no-cause categories on the cause list: {sorted(blank & set(index))}")

    y = []
    for i, label in enumerate(truth):
        key = str(label)
        if key not in index:
            what = "is a no-cause category" if key in blank else "is not on the cause list"
            raise ValueError(f"the reference cause of death {i} ({key!r}) {what}")
        y.append(index[key])
    n = len(y)

    def code(i: int, label: object) -> int:
        if _is_blank(label) or str(label) in blank:
            return NO_CAUSE
        key = str(label)
        if key not in index:
            raise ValueError(f"the call of death {i} ({key!r}) is not on the cause list")
        return index[key]

    p = None
    if probs is not None:
        raw = np.asarray(probs, dtype=float)
        ids = causes if prob_ids is None else tuple(str(c) for c in prob_ids)
        if raw.ndim != 2 or raw.shape != (n, len(ids)):
            raise ValueError(
                f"probs must have one row per death and one column per ID ({n} by {len(ids)})"
            )
        p = np.zeros((n, len(causes)))
        for col, key in enumerate(ids):
            if key in index:
                p[:, index[key]] += raw[:, col]
            elif key not in blank:
                raise ValueError(
                    f"probability column {key!r} is neither a cause nor a no-cause category"
                )

    if calls is None:
        if p is None:
            raise ValueError("give calls, probabilities, or both")
        c = ranked_calls(p)
    else:
        c = np.full((n, RANKS), NO_CAUSE, dtype=np.int64)
        count = 0
        for i, row in enumerate(calls):
            if count >= n:
                raise ValueError("there are more calls than deaths")
            labels = list(row) if isinstance(row, list | tuple | np.ndarray) else [row]
            for r, label in enumerate(labels[:RANKS]):
                c[i, r] = code(i, label)
            count += 1
        if count != n:
            raise ValueError(f"there are {count} calls for {n} deaths")

    return Deaths(causes, np.asarray(y, dtype=np.int64), c, p)
