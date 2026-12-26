# The measures beside the headline: shapes and hand-computed values.

test_that("the reference errors by hand", {
  # One death, J' causes: the uniform answer is wrong by 1 - 1/J'.
  expect_equal(reference_error(3, 1), 2 / 3, tolerance = 1e-14)
  # The whole population: (1 - 1/J')^J'.
  expect_equal(reference_error(3, Inf), (2 / 3)^3, tolerance = 1e-14)
  expect_equal(reference_error(4, Inf), (3 / 4)^4, tolerance = 1e-14)
  # With every cause in play the uniform answer over the list is the reference.
  expect_identical(uniform_error(3, 3, Inf), reference_error(3, Inf))
  expect_true(uniform_error(3, 5, Inf) > reference_error(3, Inf))
  expect_error(uniform_error(5, 3, Inf), "shorter than the list of causes with test deaths")
})

test_that("intervals by hand", {
  # The limit for J' = 2 is the uniform distribution: its 2.5% and 97.5% points.
  expect_equal(reference_interval(2), c(lo = 0.025, hi = 0.975), tolerance = 1e-12)
  expect_equal(reference_interval_score(2), 2 * 0.975, tolerance = 1e-12)
  expect_named(reference_interval(5, n = 100), c("lo", "hi"))
  # The width, plus 2/alpha times the distance outside: 0.2 + 40 * 0.05.
  expect_equal(interval_score(0.1, 0.3, 0.35), 0.2 + 40 * 0.05, tolerance = 1e-12)
  expect_equal(interval_score(0.1, 0.3, 0.2), 0.2, tolerance = 1e-12)
  lo <- matrix(c(0.1, 0.2, 0.1, 0.2), 2)
  scores <- interval_score(lo, lo + 0.2, lo + 0.1, level = 0.9)
  expect_identical(dim(scores), c(2L, 2L))
  expect_equal(scores, matrix(0.2, 2, 2), tolerance = 1e-12)
  expect_error(interval_score(lo, 1, 1), "same shape")
})

test_that("distances between CSMFs, one pair or row by row", {
  a <- c(0.5, 0.3, 0.2)
  b <- c(0.4, 0.4, 0.2)
  expect_equal(tvd(a, b), 0.1, tolerance = 1e-14)
  expect_equal(tvd(rbind(a, b), rbind(b, b)), c(0.1, 0), tolerance = 1e-14)
  expect_error(tvd(a, b[1:2]), "same shape")
  expect_error(tvd(a, rbind(a, b)), "same shape")
  # Murray et al.: 1 - 0.2 / (2 * 0.8) = 0.875.
  expect_equal(ava_metrics_csmf_accuracy(a, b), 0.875, tolerance = 1e-14)
  expect_equal(ava_metrics_csmf_accuracy(rbind(a, a), rbind(b, a)), c(0.875, 1), tolerance = 1e-14)
  # Not symmetric, so the order shows: the truth first, 1 - 0.4 / (2 * 0.8) = 0.75; swapped, the
  # minimum of (0.6, 0.4, 0) is 0, and 1 - 0.4 / 2 = 0.8.
  expect_equal(ava_metrics_csmf_accuracy(a, c(0.6, 0.4, 0)), 0.75, tolerance = 1e-14)
  expect_equal(ava_metrics_csmf_accuracy(c(0.6, 0.4, 0), a), 0.8, tolerance = 1e-14)
  # Groups {1, 2} and {3}: nothing moves between groups, so half the distance over causes.
  expect_equal(tree_error(a, b, groups = c(1, 1, 2)), 0.05, tolerance = 1e-14)
  expect_equal(tree_error(a, b, groups = c(1, 2, 3)), 0.1, tolerance = 1e-14)
  # A perfect estimate has no relative error.
  expect_identical(srae(a, a, n = 100), 0)
  # Truth (0.5, 0.5), estimate (1, 0), n = 1: smoothed, (0.75, 0.25) against (0.5, 0.5), so
  # (0.5 + 0.5) / 2; swapped, it divides by (0.75, 0.25) instead: (1/3 + 1) / 2.
  expect_equal(srae(c(0.5, 0.5), c(1, 0), n = 1), 0.5, tolerance = 1e-14)
  expect_equal(srae(c(1, 0), c(0.5, 0.5), n = 1), 2 / 3, tolerance = 1e-14)
  expect_length(srae(rbind(a, b), rbind(b, b), n = 100), 2)
})

test_that("individual measures have their shapes", {
  d <- toy()
  expect_equal(sca(d, 2), (mean(hit_rates(d, 2)) - 2 / 3) / (1 / 3), tolerance = 1e-12)
  expect_true(is.nan(sca(d, 3)))
  expect_equal(sca(d, 1, standard = c(1, 1, 1) / 3), sca(d, 1), tolerance = 1e-14)
  info <- information_gain(d)
  expect_named(info, c("gain", "zero_probability"))
  expect_identical(unname(info["zero_probability"]), 0)
  expect_true(all(is.nan(information_gain(deaths(CAUSES, TRUTH, CALLS)))))
  expect_true(rr3(d) > 0 && rr3(d) < 1)
  expect_error(sca(d, 4), "must be 1 to 3")
})

test_that("diagnostics have their shapes", {
  d <- toy()
  qa <- quantity_allocation(d)
  expect_named(qa, c("accuracy", "quantity", "allocation"))
  expect_equal(qa$accuracy, 5 / 8, tolerance = 1e-14)
  expect_equal(1 - qa$accuracy, qa$quantity + qa$allocation, tolerance = 1e-14)
  home <- home_composition(d, "summed")
  expect_identical(home$causes, CAUSES)
  expect_equal(sum(home$home), 1, tolerance = 1e-10)
  expect_true(home$eigenvalue <= 1)
})

test_that("population measures run through the design", {
  d <- toy()
  gain <- relative_error_gain(d, "summed", 1, quick(), threads = THREADS)
  expect_true(is.finite(gain))
  expect_identical(gain, relative_error_gain(d, "summed", 1, quick(), threads = THREADS))
  legacy <- legacy_csmf_accuracy(d, "counted", 1, quick(), threads = THREADS)
  expect_length(legacy$draws, 100)
  expect_equal(legacy$median, stats::median(legacy$draws), tolerance = 1e-12)
  expect_identical(legacy$indeterminate, "redistribute")
  expect_equal(legacy$flaxman, (legacy$median - FLAXMAN_CHANCE) / (1 - FLAXMAN_CHANCE),
               tolerance = 1e-12)
  error <- legacy_csmf_accuracy(d, "counted", 1, quick(), indeterminate = "error",
                                threads = THREADS)
  expect_identical(error$indeterminate, "error")
  expect_error(legacy_csmf_accuracy(d, "counted", 1, indeterminate = "other", threads = THREADS))
  chance <- chance_csmf_accuracy(3, draws = 2000, seed = 1, threads = THREADS)
  expect_identical(chance, chance_csmf_accuracy(3, draws = 2000, seed = 1, threads = THREADS))
  expect_true(chance > 0.6 && chance < 0.75)
})

test_that("interval gain of the reference intervals is 0", {
  # Three causes in play and four draws of true shares; the method gives the best constant
  # intervals, so it has no gain, and its intervals are those of reference_interval().
  truth <- rbind(c(0.2, 0.3, 0.5), c(0.6, 0.3, 0.1), c(0.1, 0.1, 0.8), c(0.3, 0.3, 0.4))
  ends <- reference_interval(3)
  lo <- matrix(ends["lo"], 4, 3)
  hi <- matrix(ends["hi"], 4, 3)
  out <- interval_gain(lo, hi, truth, jp = 3)
  expect_named(out, c("gain", "coverage", "coverage_by_cause", "level"))
  expect_length(out$coverage_by_cause, 3)
  expect_equal(out$coverage, mean(truth >= ends["lo"] & truth <= ends["hi"]), tolerance = 1e-12)
  width <- unname(ends["hi"] - ends["lo"])
  outside <- pmax(ends["lo"] - truth, 0) + pmax(truth - ends["hi"], 0)
  mine <- mean(rowSums(width + 40 * outside))
  expect_equal(out$gain, 1 - mine / reference_interval_score(3), tolerance = 1e-12)
})

test_that("comparisons by hand", {
  # Nadeau and Bengio: se^2 = (1/k + n_test/n_train) var; here 1/5 + 0.25/0.75.
  diffs <- c(0.02, 0.05, 0.01, 0.04, 0.03)
  out <- corrected_interval(diffs, test_fraction = 0.25)
  se <- sqrt((1 / 5 + 1 / 3) * stats::var(diffs))
  half <- stats::qt(0.975, 4) * se
  expect_equal(out$mean, 0.03, tolerance = 1e-14)
  expect_equal(out$se, se, tolerance = 1e-12)
  expect_equal(c(out$lo, out$hi), 0.03 + c(-half, half), tolerance = 1e-9)

  a <- rbind(c(0.60, 0.80), c(0.55, 0.70), c(0.50, 0.75))
  b <- rbind(c(0.50, 0.70), c(0.60, 0.60), c(0.40, 0.70))
  dom <- dominance(a, b, draws = 5000, seed = 1)
  expect_equal(c(dom$a_dominates, dom$b_dominates, dom$neither), c(2, 0, 1) / 3, tolerance = 1e-14)
  expect_identical(dom$units, 3)
  expect_identical(dom$prior, c(1, 1, 1))
  expect_equal(dom$p_a_most + dom$p_b_most + dom$p_neither_most, 1, tolerance = 1e-12)
  expect_error(dominance(a[, 1, drop = FALSE], b), "same columns")

  # The best constant for draws of one CSMF is that CSMF.
  expect_equal(best_constant(rbind(c(0.2, 0.8), c(0.2, 0.8))), c(0.2, 0.8), tolerance = 1e-6)
})
