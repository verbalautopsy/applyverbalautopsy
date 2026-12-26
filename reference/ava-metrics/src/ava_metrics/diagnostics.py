"""Diagnostics: where a method's errors go, and why its CSMF can look better than its calls."""

from __future__ import annotations

import numpy as np

from .deaths import NO_CAUSE, Deaths
from .joint import outputs


def confusion(d: Deaths) -> np.ndarray:
    """Counts of top calls by reference cause. The rows are the causes with test deaths. The
    columns are the J causes and, last, no cause."""
    play = d.in_play
    top = np.where(d.calls[:, 0] == NO_CAUSE, d.J, d.calls[:, 0])
    table = np.zeros((len(play), d.J + 1), dtype=np.int64)
    row = np.searchsorted(play, d.truth)
    np.add.at(table, (row, top), 1)
    return table


def quantity_allocation(d: Deaths) -> dict:
    """Pontius and Millones's decomposition of the top-1 errors, at the test deaths' own CSMF.

    1 - accuracy = quantity + allocation. Quantity is the TVD between the true and counted CSMFs,
    which is the proportion of deaths whose errors change the CSMF. Allocation,
    sum_j min(FN_j, FP_j) / n, is the proportion of deaths whose errors cancel. No cause counts as
    a category of its own.
    """
    top = np.where(d.calls[:, 0] == NO_CAUSE, d.J, d.calls[:, 0])
    true_n = np.bincount(d.truth, minlength=d.J + 1)
    call_n = np.bincount(top, minlength=d.J + 1)
    hits = np.bincount(d.truth[top == d.truth], minlength=d.J + 1)
    fn, fp = true_n - hits, call_n - hits
    return {
        "accuracy": float(hits.sum() / d.n),
        "quantity": float(0.5 * np.abs(true_n - call_n).sum() / d.n),
        "allocation": float(np.minimum(fn, fp).sum() / d.n),
    }


def home_composition(d: Deaths, rule: str = "counted") -> dict:
    """The method's home composition: the CSMF h over the causes with test deaths for which
    h' Mbar = lambda h'.

    Mbar is the mean output of each cause's test deaths, restricted to the causes with test
    deaths. When no output falls outside those causes, lambda = 1, and the method's CSMF errors
    cancel exactly when the true CSMF is h. Otherwise the leak, 1 - lambda, is reported with h.
    """
    play = d.in_play
    per_death = outputs(d, rule)
    mbar = np.stack([per_death[d.truth == j].mean(axis=0) for j in play])[:, play]
    values, vectors = np.linalg.eig(mbar.T)
    k = int(np.argmax(values.real))
    h = np.abs(vectors[:, k].real)
    return {
        "causes": [d.causes[j] for j in play],
        "home": (h / h.sum()).tolist(),
        "eigenvalue": float(values[k].real),
    }
