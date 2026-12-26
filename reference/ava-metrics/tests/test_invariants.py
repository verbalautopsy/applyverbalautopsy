"""The invariants of the specification (1.14) and the rules for no cause, on simulated methods."""

from math import inf, log

import numpy as np
import pytest

from ava_metrics import (
    NO_CAUSE,
    Design,
    corrected_interval,
    dominance,
    encode,
    information_gain,
    interval_gain,
    joint_gain,
    legacy_csmf_accuracy,
    mean_ccc,
    paired_difference,
    quantity_allocation,
    reference_error,
    reference_interval,
    rr3,
    sca,
    score,
    uniform_error,
)

SEED = 7
FAST = Design(se_target=0.004, batch=500)
J = 6
CAUSES = [f"c{j}" for j in range(J)]


def simulated(n_per_cause=60, accuracy=0.6, seed=0, causes=CAUSES):
    """A method that puts `accuracy` on the true cause and spreads the rest at random."""
    rng = np.random.default_rng(seed)
    truth = np.repeat(np.arange(len(causes)), n_per_cause)
    noise = rng.dirichlet(np.ones(len(causes)), size=len(truth))
    probs = (1 - accuracy) * noise
    probs[np.arange(len(truth)), truth] += accuracy
    return encode(causes, [causes[j] for j in truth], probs=probs)


@pytest.fixture(scope="module")
def method():
    return simulated(accuracy=0.3)


@pytest.mark.parametrize("k", [1, 2, 3])
def test_sca_is_mean_ccc_when_every_cause_is_in_play(method, k):
    assert sca(method, k) == pytest.approx(mean_ccc(method, k), abs=1e-14)


def test_sca_and_mean_ccc_differ_when_causes_are_missing():
    d = simulated(accuracy=0.2)
    padded = np.hstack(
        [d.probs * 0.9, np.full((d.n, 1), 0.1)]
    )  # a seventh cause, with no test deaths
    wider = encode([*CAUSES, "absent"], [CAUSES[j] for j in d.truth], probs=padded)
    assert wider.J == 7 and len(wider.in_play) == 6
    assert sca(wider, 1) == pytest.approx(sca(d, 1))  # over the causes with test deaths
    assert mean_ccc(wider, 1) > sca(
        wider, 1
    )  # its chance term counts a cause it does not average over


def test_joint_gain_at_one_death_is_sca(method):
    for rule in ("counted", "summed"):
        assert joint_gain(method, rule, SEED, FAST).at(1).gain == pytest.approx(
            sca(method, 1), abs=1e-14
        )


def test_uniform_answer_scores_zero():
    truth = np.repeat(CAUSES, 30)
    d = encode(CAUSES, truth, probs=np.full((len(truth), J), 1 / J))
    curve = joint_gain(d, "summed", SEED, FAST)
    for s in curve.scales[1:]:
        assert s.gain == pytest.approx(0.0, abs=4 * s.se + 1e-12)
    assert information_gain(d)[0] == pytest.approx(0.0, abs=1e-14)


def test_constant_calls_score_zero():
    truth = np.repeat(CAUSES, 30)
    d = encode(CAUSES, truth, calls=[["c0", "c1", "c2"]] * len(truth))
    assert sca(d, 1) == pytest.approx(0.0, abs=1e-14)
    assert sca(d, 3) == pytest.approx(0.0, abs=1e-14)
    assert rr3(d) == pytest.approx(0.0, abs=1e-14)


def test_perfect_method_scores_one():
    truth = np.repeat(CAUSES, 20)
    d = encode(CAUSES, truth, probs=np.eye(J)[np.repeat(np.arange(J), 20)])
    for rule in ("counted", "summed"):
        curve = joint_gain(d, rule, SEED, FAST)
        assert curve.mean == 1.0 and curve.min == 1.0
    # Exactly 1 in exact arithmetic; in floating point a few units in the last place below it on
    # some platforms (numpy's summation differs between x86 and ARM), as elsewhere in this file.
    for value in (sca(d, 1), sca(d, 2), sca(d, 3), rr3(d)):
        assert value == pytest.approx(1.0, abs=1e-14)
    # The floor keeps a perfect method's information gain just below 1:
    # 1 + log(1 - e + e/J) / log J'.
    assert information_gain(d)[0] == pytest.approx(1 + log(0.99 + 0.01 / J) / log(J), abs=1e-14)


def test_relabelling_changes_nothing(method):
    perm = np.random.default_rng(3).permutation(J)
    names = [f"x{p}" for p in perm]
    relabelled = encode(
        names, [names[j] for j in method.truth], probs=method.probs
    )  # cause j is now called names[j], in the same column
    for k in (1, 2, 3):
        assert sca(relabelled, k) == pytest.approx(sca(method, k), abs=1e-14)
    assert information_gain(relabelled)[0] == pytest.approx(
        information_gain(method)[0], abs=1e-14
    )
    shuffled = encode(
        [CAUSES[p] for p in perm],
        [CAUSES[j] for j in method.truth],
        probs=method.probs[:, perm],
    )  # the same labels, in another column order
    a, b = joint_gain(method, "summed", SEED, FAST), joint_gain(shuffled, "summed", SEED, FAST)
    for sa, sb in zip(a.scales, b.scales, strict=True):
        assert sa.gain == pytest.approx(sb.gain, abs=4 * np.hypot(sa.se, sb.se) + 1e-12)


def test_results_are_reproducible_and_order_free(method):
    other = simulated(accuracy=0.15, seed=1)
    a1 = score(method, "summed", SEED, design=FAST).to_json()
    score(other, "summed", SEED, design=FAST)
    a2 = score(method, "summed", SEED, design=FAST).to_json()
    assert a1 == a2


def test_paired_difference_on_common_draws(method):
    a = joint_gain(method, "summed", SEED, FAST)
    same = paired_difference(a, joint_gain(method, "summed", SEED, FAST))
    assert same["difference"] == 0.0 and same["se"] == 0.0
    worse = joint_gain(simulated(accuracy=0.15, seed=0), "summed", SEED, FAST)
    diff = paired_difference(a, worse)
    assert diff["difference"] == pytest.approx(a.mean - worse.mean, abs=0.02)
    assert diff["difference"] > 0


def test_joint_rule_matches_summed_on_the_same_draws(method):
    design = Design(
        se_target=0.004,
        batch=50,
        joint_batch=50,
        max_draws=2000,
        joint_max_draws=2000,
        scales=(1, 10, 100),
    )
    summed = joint_gain(method, "summed", SEED, design)

    def csmf_of(idx):
        return method.probs[idx].mean(axis=0)

    joint = joint_gain(method, "joint", SEED, design, csmf_of=csmf_of)
    for sa, sb in zip(summed.scales, joint.scales, strict=True):
        assert sa.draws == sb.draws
        assert sa.gain == pytest.approx(sb.gain, abs=1e-12)


def test_no_cause_is_an_error():
    truth = ["c0", "c1", "c2", "c0"]
    missing = encode(CAUSES, truth, calls=["c0", None, "R99", "c0"], no_cause=["R99"])
    wrong = encode(CAUSES, truth, calls=["c0", "c2", "c1", "c0"])
    assert list(missing.calls[:, 0]) == [0, NO_CAUSE, NO_CAUSE, 0]
    assert sca(missing, 1) == sca(wrong, 1)
    curve = joint_gain(missing, "counted", SEED, FAST)
    assert curve.at(inf).gain < 1


def test_probability_on_a_no_cause_category_is_indeterminate():
    truth = ["c0", "c1"]
    d = encode(CAUSES, truth, probs=[[0.5, 0, 0, 0, 0, 0, 0.5], [0, 1, 0, 0, 0, 0, 0]],
               prob_ids=[*CAUSES, "Undetermined"], no_cause=["Undetermined"])  # fmt: skip
    assert d.probs[0].sum() == pytest.approx(0.5)


def test_unknown_labels_are_refused():
    with pytest.raises(ValueError, match="not on the cause list"):
        encode(CAUSES, ["c0", "c9"], calls=["c0", "c0"])
    with pytest.raises(ValueError, match="no-cause category"):
        encode(CAUSES, ["c0", "R99"], calls=["c0", "c0"], no_cause=["R99"])
    with pytest.raises(ValueError, match="not on the cause list"):
        encode(CAUSES, ["c0", "c1"], calls=["c0", "zz"])


def test_edge_cases_of_few_causes():
    with pytest.raises(ValueError, match="two causes"):
        sca(encode(CAUSES, ["c0", "c0"], calls=["c0", "c1"]), 1)
    two = encode(CAUSES, ["c0", "c1"], calls=[["c0", "c1"], ["c1", "c0"]])
    assert np.isnan(sca(two, 2)) and np.isnan(sca(two, 3))
    assert rr3(two) == 1.0


def test_quantity_plus_allocation_is_the_error(method):
    qa = quantity_allocation(method)
    assert qa["quantity"] + qa["allocation"] == pytest.approx(1 - qa["accuracy"], abs=1e-14)


def test_legacy_csmf_accuracy():
    truth = np.repeat(CAUSES, 20)
    perfect = encode(CAUSES, truth, calls=list(truth))
    acc = legacy_csmf_accuracy(perfect, "counted", SEED)
    assert acc["median"] == 1.0
    uniform = encode(CAUSES, truth, probs=np.full((len(truth), J), 1 / J))
    acc = legacy_csmf_accuracy(uniform, "summed", SEED, Design(legacy_draws=20_000))
    assert acc["mean"] == pytest.approx(acc["chance_exact"], abs=0.02)


def test_reference_intervals_have_zero_interval_gain():
    rng = np.random.default_rng(5)
    truth = rng.dirichlet(np.ones(J), size=200_000)
    lo, hi = reference_interval(J)
    out = interval_gain(np.full_like(truth, lo), np.full_like(truth, hi), truth, J)
    assert out["gain"] == pytest.approx(0.0, abs=0.005)
    assert out["coverage"] == pytest.approx(0.95, abs=0.002)


def test_dominance_and_corrected_interval():
    a = np.array([[0.6, 0.7], [0.5, 0.6], [0.4, 0.9], [0.7, 0.1]])
    b = np.array([[0.5, 0.6], [0.4, 0.5], [0.5, 0.8], [0.6, 0.2]])
    out = dominance(a, b)
    assert (out["a_dominates"], out["b_dominates"], out["neither"]) == (0.5, 0.0, 0.5)
    ci = corrected_interval([0.02, 0.03, 0.01, 0.04, 0.02], test_fraction=0.25)
    assert ci["lo"] < ci["mean"] < ci["hi"]
    assert ci["se"] == pytest.approx(
        np.sqrt((1 / 5 + 1 / 3) * np.var([0.02, 0.03, 0.01, 0.04, 0.02], ddof=1))
    )


def test_score_report(method):
    r = score(method, "summed", SEED, method="simulated", design=FAST)
    assert r.headline["sca1"] == pytest.approx(r.curve.at(1).gain, abs=1e-14)
    assert r.causes_in_play == r.causes == J
    assert "design is not version 1" in " ".join(r.flags)
    assert '"metric_set": "ava-metrics/1"' in r.to_json()
    assert "counted_curve" in r.diagnostics


def test_handicap_is_zero_when_every_cause_has_deaths(method):
    r = score(method, "summed", SEED, design=FAST)
    assert r.headline["handicap"] == pytest.approx(0.0, abs=1e-12)
    assert not any("handicap" in f for f in r.flags)


def test_handicap_with_absent_causes():
    """C4 (c): two causes on the list have no test deaths. The handicap is exact, and it is the
    gain that a method answering uniform over all J causes gets on the simulated scales."""
    d = simulated()
    causes = [*CAUSES, "x0", "x1"]
    truth = [CAUSES[j] for j in d.truth]
    probs = np.hstack([0.9 * d.probs, np.full((d.n, 2), 0.05)])
    r = score(encode(causes, truth, probs=probs), "summed", SEED, design=FAST)
    jp, jj = J, len(causes)
    exact = {
        m: 1 - uniform_error(jp, jj, m) / reference_error(jp, m) for m in (1, 10, 100, 1000, inf)
    }
    assert r.headline["handicap"] == pytest.approx(np.mean(list(exact.values())), abs=1e-12)
    assert r.headline["handicap"] < 0
    assert "the handicap from absent causes" in " ".join(r.flags)
    uniform = encode(causes, truth, probs=np.full((d.n, jj), 1 / jj))
    u = score(uniform, "summed", SEED, design=FAST)
    for m in (10, 100, 1000, inf):
        scale = u.curve.at(m)
        assert scale.gain == pytest.approx(exact[m], abs=4 * scale.se + 1e-3)


def test_zero_probability_flag():
    """C5: flagged when more than 5% of deaths give their true cause probability 0."""
    d = simulated()
    truth = [CAUSES[j] for j in d.truth]
    assert not any("probability 0" in f for f in score(d, "summed", SEED, design=FAST).flags)
    probs = d.probs.copy()
    hit = np.arange(d.n) % 10 == 0
    probs[hit, d.truth[hit]] = 0.0
    r = score(encode(CAUSES, truth, probs=probs), "summed", SEED, design=FAST)
    assert "10% of deaths give their true cause probability 0" in " ".join(r.flags)
