# Hand-computed cases; the Rust crate's tests and the Python package's use the same ones.

close_to <- function(a, b) expect_equal(a, b, tolerance = 1e-12)

test_that("csmf tallies fractions", {
  expect_identical(csmf(c("a", "b", "a", "c")), c(a = 0.5, b = 0.25, c = 0.25))
  expect_identical(csmf(factor(c("a", "b", "a", "c"))), c(a = 0.5, b = 0.25, c = 0.25))
  expect_length(csmf(character()), 0)
})

test_that("CSMF accuracy by hand", {
  # |0.4-0.5| + |0.4-0.3| + 0 = 0.2; min true 0.2; 1 - 0.2 / 1.6 = 0.875.
  truth <- c(a = 0.5, b = 0.3, c = 0.2)
  close_to(csmf_accuracy(truth, c(a = 0.4, b = 0.4, c = 0.2)), 0.875)
  # Counts are normalised.
  close_to(csmf_accuracy(c(a = 50, b = 30, c = 20), c(a = 4L, b = 4L, c = 2L)), 0.875)
  # The order of the causes does not matter.
  close_to(csmf_accuracy(truth, c(c = 0.2, a = 0.4, b = 0.4)), 0.875)
})

test_that("CSMF accuracy has its bounds", {
  truth <- c(a = 0.9, b = 0.1)
  close_to(csmf_accuracy(truth, truth), 1)
  # Everything on the rarest true cause is the worst case.
  close_to(csmf_accuracy(truth, c(b = 1)), 0)
  # A cause only in the estimate.
  close_to(csmf_accuracy(c(a = 1), c(a = 0.5, b = 0.5)), 0.5)
})

test_that("CSMF accuracy depends on the cause list", {
  truth <- c(a = 0.5, b = 0.5)
  estimate <- c(a = 0.6, b = 0.4)
  close_to(csmf_accuracy(truth, estimate), 0.8)
  close_to(csmf_accuracy(truth, estimate, causes = c("a", "b", "c")), 0.9)
})

test_that("CSMF accuracy refuses what it cannot use", {
  ok <- c(a = 0.5, b = 0.5)
  expect_error(csmf_accuracy(c(a = -0.1, b = 1.1), ok), "cause \"a\": -0.1")
  expect_error(csmf_accuracy(c(a = NaN), ok), "cause \"a\"")
  expect_error(csmf_accuracy(c(a = Inf), ok), "cause \"a\"")
  expect_error(csmf_accuracy(c(a = NA_real_), ok), "cause \"a\"")
  expect_error(csmf_accuracy(c(a = "x"), ok), "named numeric vector")
  expect_error(csmf_accuracy(c(a = TRUE), ok), "named numeric vector")
  expect_error(csmf_accuracy(c(0.5, 0.5), ok), "named numeric vector")
  expect_error(csmf_accuracy(c(a = 0.5, a = 0.5), ok), "more than once")
  expect_error(csmf_accuracy(c(a = 0, b = 0), ok))
  expect_error(csmf_accuracy(c(a = 1), c(a = 1)))
  expect_error(csmf_accuracy(ok, ok, causes = "a"), "cause \"b\" is not in the cause list")
})

test_that("concordance by hand", {
  # J = 3. Shares: a 1/2, b 2/2, c 1/2. CCC: a 0.25, b 1, c 0.25; mean 0.5.
  c1 <- concordance(c("a", "a", "b", "b", "c", "c"), c("a", "b", "b", "b", "c", "a"))
  expect_s3_class(c1, "ava_concordance")
  expect_identical(c1$causes, 3L)
  close_to(c1$by_cause, c(a = 0.25, b = 1, c = 0.25))
  close_to(c1$mean, 0.5)
  # Pooled: 4 of 6 deaths assigned correctly; (2/3 - 1/3) / (1 - 1/3) = 0.5.
  close_to(c1$pooled, 0.5)
  expect_identical(c1$k, 1L)
})

test_that("concordance has its bounds", {
  close_to(concordance(c("a", "b"), c("b", "a"))$mean, -1)
  close_to(concordance(c("a", "a", "b", "b"), c("a", "b", "b", "a"))$mean, 0)
})

test_that("concordance depends on the cause list", {
  c1 <- concordance(c("a", "a", "b", "b"), c("a", "c", "b", "b"))
  expect_identical(c1$causes, 3L)
  expect_named(c1$by_cause, c("a", "b"))
  close_to(c1$mean, (0.25 + 1) / 2)
  c2 <- concordance(c("a", "a"), c("a", "b"), causes = c("a", "b", "c", "d"))
  close_to(c2$mean, 1 / 3)
})

test_that("concordance refuses what it cannot use", {
  expect_error(concordance("a", c("a", "b")))
  expect_error(concordance(character(), character()))
  expect_error(concordance("a", "a"))
  expect_error(concordance(c("a", "z"), c("a", "a"), causes = c("a", "b")), "\"z\"")
  expect_error(concordance(c("a", NA), c("a", "b")), "missing value")
})

test_that("the order of the deaths does not matter", {
  set.seed(20261213)
  causes <- paste0("c", 0:16)
  truth <- sample(causes, 500, replace = TRUE)
  assigned <- ifelse(runif(500) < 0.6, truth, sample(causes, 500, replace = TRUE))
  first <- concordance(truth, assigned)
  for (i in 1:5) {
    at <- sample(500)
    again <- concordance(truth[at], assigned[at])
    expect_identical(again$mean, first$mean)
    expect_identical(again$pooled, first$pooled)
    expect_identical(again$by_cause[names(first$by_cause)], first$by_cause)
  }
})

test_that("top-k concordance by hand", {
  # J = 4, k = 2: chance 1/2. Death 1 (a) hits, death 2 (a) misses, death 3 (b) hits,
  # death 4 (c) has no cause. CCC: a 0, b 1, c -1; mean 0. Pooled: 2 of 4 hit, so 0.
  truth <- c("a", "a", "b", "c")
  ranked <- list(c("a", "b"), c("b", "c"), c("c", "b"), character())
  c1 <- concordance_top_k(truth, ranked, 2, causes = c("a", "b", "c", "d"))
  expect_identical(c(c1$k, c1$causes), c(2L, 4L))
  close_to(c1$by_cause, c(a = 0, b = 1, c = -1))
  close_to(c1$mean, 0)
  close_to(c1$pooled, 0)
  # The same rankings as a matrix, with NA where there is no cause.
  as_matrix <- rbind(c("a", "b"), c("b", "c"), c("c", "b"), c(NA, NA))
  expect_identical(concordance_top_k(truth, as_matrix, 2, causes = c("a", "b", "c", "d")), c1)
})

test_that("top 1 is concordance", {
  truth <- c("a", "a", "b", "b", "c", "c")
  assigned <- c("a", "b", "b", "b", "c", "a")
  expect_identical(concordance_top_k(truth, as.list(assigned), 1), concordance(truth, assigned))
})

test_that("k may go beyond 3", {
  causes <- paste0("c", 0:7)
  truth <- causes[1:4]
  ranked <- list(causes[1:5], causes[2:6], causes[6:8], character()) # hits: yes, yes, no, no
  c1 <- concordance_top_k(truth, ranked, 5)
  chance <- 5 / 8
  close_to(c1$pooled, (0.5 - chance) / (1 - chance))
})

test_that("top-k concordance refuses what it cannot use", {
  both <- list("a", "b")
  expect_error(
    concordance_top_k(c("a", "b"), list(c("a", "a"), "b"), 1),
    "the ranking of death 1 names cause \"a\" more than once"
  )
  expect_error(concordance_top_k(c("a", "b"), both, 0))
  expect_error(concordance_top_k(c("a", "b"), both, 2))
  expect_error(concordance_top_k(c("a", "z"), both, 1, causes = c("a", "b")))
  expect_error(concordance_top_k("a", both, 1))
  expect_error(concordance_top_k(c("a", "b"), c("ab", "ba"), 1), "must be a list")
})

test_that("the README's example gives the stated values", {
  truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
  assigned <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
  close_to(concordance(truth, assigned)$mean, 0.5)
  close_to(csmf_accuracy(csmf(truth), csmf(assigned)), 0.75)
})

# ---- the standard measures by cause-list position (counted from 1) ---------------------------

# The message of the error an expression raises, or NA.
refusal <- function(expr) tryCatch({
  force(expr)
  NA_character_
}, error = conditionMessage)

test_that("CSMF accuracy by position, by hand", {
  # |0.4-0.5| + |0.4-0.3| + 0 = 0.2; min true 0.2; 1 - 0.2 / 1.6 = 0.875.
  close_to(ava_standard_csmf_accuracy(c(0.5, 0.3, 0.2), c(0.4, 0.4, 0.2)), 0.875)
  # Names are not used: causes are matched by position.
  close_to(ava_standard_csmf_accuracy(c(a = 0.5, b = 0.3, c = 0.2), c(c = 0.4, b = 0.4, a = 0.2)),
           0.875)
  # A listed cause with no true deaths makes the denominator 2.
  close_to(ava_standard_csmf_accuracy(c(0.5, 0.5, 0), c(0.25, 0.25, 0.5)), 0.5)
  expect_identical(ava_standard_csmf_accuracy(c(0.9, 0.1), c(0.9, 0.1)), 1)
  # The labelled measure gives the same value on the same CSMFs.
  close_to(csmf_accuracy(c(a = 0.5, b = 0.3, c = 0.2), c(a = 0.4, b = 0.4, c = 0.2)), 0.875)
})

test_that("CSMF accuracy by position refuses what it cannot use", {
  expect_identical(refusal(ava_standard_csmf_accuracy(c(0.5, 0.5), c(0.7, 0.7))),
                   "the estimate CSMF sums to 1.4, not 1")
  expect_match(refusal(ava_standard_csmf_accuracy(c(0.4, 0.4), c(0.5, 0.5))),
               "^the truth CSMF has an indeterminate fraction of 0\\.1999")
  expect_identical(refusal(ava_standard_csmf_accuracy(1, 1)),
                   "the cause list has 1 cause(s); the measure needs at least two")
  expect_identical(refusal(ava_standard_csmf_accuracy(c(0.5, 0.5), c(0.2, 0.3, 0.5))),
                   paste("the true CSMF has 2 causes but the estimate has 3; both must use the",
                         "same cause list"))
  # Causes count from 1 in the message.
  expect_identical(refusal(ava_standard_csmf_accuracy(c(0.5, 0.5), c(1.5, -0.5))),
                   "cause 2: -0.5 is not a non-negative, finite fraction or count")
  expect_identical(refusal(ava_standard_csmf_accuracy(c(0.5, NA), c(0.5, 0.5))),
                   "cause 2: NaN is not a non-negative, finite fraction or count")
  expect_match(refusal(ava_standard_csmf_accuracy(c("a", "b"), c(0.5, 0.5))), "numeric vector")
  expect_match(refusal(ava_standard_csmf_accuracy(diag(2), c(0.5, 0.5))), "numeric vector")
})

test_that("concordance by position, by hand", {
  # Three causes, one top cause per death. Cause 1: 1 of 2 right, (1/2 - 1/3) / (2/3) = 0.25;
  # cause 2: 2 of 2, 1; cause 3: 0 of 1, -0.5. Mean 0.25. Pooled: 3 of 5, (3/5 - 1/3) / (2/3)
  # = 0.4.
  truth <- c(1, 1, 2, 2, 3)
  ccc <- ava_standard_concordance(3, truth, c(1, 2, 2, 2, 1), k = 1)
  expect_s3_class(ccc, "ava_standard_concordance")
  expect_named(ccc, c("k", "n_causes", "per_cause", "mean", "pooled"))
  expect_identical(c(ccc$k, ccc$n_causes), c(1L, 3L))
  close_to(ccc$per_cause, c(0.25, 1, -0.5))
  close_to(ccc$mean, 0.25)
  close_to(ccc$pooled, 0.4)
  # The same rankings as a one-column matrix, a list and integers.
  expect_identical(ava_standard_concordance(3, truth, cbind(c(1, 2, 2, 2, 1)), 1), ccc)
  expect_identical(ava_standard_concordance(3, truth, list(1, 2, 2, 2, 1), 1), ccc)
  expect_identical(ava_standard_concordance(3L, as.integer(truth), c(1L, 2L, 2L, 2L, 1L), 1L),
                   ccc)
  # The labelled measure gives the same values on the same deaths.
  labelled <- concordance(c("a", "a", "b", "b", "c"), c("a", "b", "b", "b", "a"))
  expect_equal(unname(labelled$by_cause), ccc$per_cause)
  expect_identical(labelled$mean, ccc$mean)
  expect_identical(labelled$pooled, ccc$pooled)
})

test_that("top-k concordance by position, with deaths left without a cause", {
  # Top 2 of 4: death 1 (cause 1) hits, death 2 (cause 2) misses; causes 3 and 4 have no true
  # deaths, so their CCC is NA, and left out of the mean.
  top2 <- ava_standard_concordance(4, c(1, 2), rbind(c(2, 1), c(3, 4)), k = 2)
  expect_identical(top2$per_cause, c(1, -1, NA, NA))
  expect_identical(c(top2$mean, top2$pooled), c(0, 0))
  # A death left without a cause is never concordant, whichever way it is written.
  none <- ava_standard_concordance(3, c(1, 1), c(1, NA), 1)
  close_to(none$per_cause[1], (0.5 - 1 / 3) / (2 / 3))
  expect_identical(ava_standard_concordance(3, c(1, 1), list(1, numeric()), 1), none)
  expect_identical(ava_standard_concordance(3, c(1, 1), list(1, NULL), 1), none)
  expect_identical(ava_standard_concordance(3, c(1, 1), list(1, NA), 1), none)
  expect_identical(ava_standard_concordance(3, c(1, 1), rbind(c(1, 2), c(NA, NA)), 1), none)
  # NA fills the end of a ranking; rankings of any length.
  ranked <- rbind(c(6, 5, 4, 1), c(2, 3, NA, NA), c(NA, NA, NA, NA))
  c1 <- ava_standard_concordance(6, c(1, 1, 1), ranked, k = 4)
  expect_identical(ava_standard_concordance(6, c(1, 1, 1), list(c(6, 5, 4, 1), 2:3, NULL), 4),
                   c1)
  close_to(c1$mean, (1 / 3 - 4 / 6) / (1 - 4 / 6))
  expect_output(print(c1), "top 4 of 6 causes")
})

test_that("concordance by position refuses what it cannot use", {
  # Deaths and causes count from 1 in the messages.
  expect_identical(refusal(ava_standard_concordance(3, c(1, 6), c(1, 2), 1)),
                   "death 2: cause index 6 is outside the cause list of 3")
  expect_identical(refusal(ava_standard_concordance(3, 1, list(c(1, 8)), 1)),
                   "death 1: cause index 8 is outside the cause list of 3")
  expect_identical(refusal(ava_standard_concordance(3, c(1, 2), list(1, c(2, 3, 2)), 1)),
                   "the ranking of death 2 names cause 2 more than once")
  expect_identical(refusal(ava_standard_concordance(1, 1, 1, 1)),
                   "the cause list has 1 cause(s); the measure needs at least two")
  expect_identical(refusal(ava_standard_concordance(3, 1, 1, 0)),
                   "top k needs 1 <= k < J; got k = 0 with J = 3 causes")
  expect_identical(refusal(ava_standard_concordance(3, 1, 1, 3)),
                   "top k needs 1 <= k < J; got k = 3 with J = 3 causes")
  expect_identical(refusal(ava_standard_concordance(3, numeric(), list(), 1)),
                   "no deaths were given")
  expect_identical(refusal(ava_standard_concordance(3, c(1, 2), 1, 1)),
                   "2 true causes but 1 assigned causes; there must be one of each per death")
  # Indices from 1, whole, and present.
  expect_identical(refusal(ava_standard_concordance(3, 0, 1, 1)),
                   "truth must hold cause indices, whole numbers counted from 1 (got 0)")
  expect_identical(refusal(ava_standard_concordance(3, 1.5, 1, 1)),
                   "truth must hold cause indices, whole numbers counted from 1 (got 1.5)")
  expect_identical(refusal(ava_standard_concordance(3, c(1, NA), c(1, 1), 1)),
                   "truth has a missing value (NA)")
  expect_identical(
    refusal(ava_standard_concordance(3, 1, list(c(0, 1)), 1)),
    "the ranking of death 1 must hold cause indices, whole numbers counted from 1 (got 0)"
  )
  expect_match(refusal(ava_standard_concordance(3, 1, rbind(c(NA, 1)), 1)),
               "^the ranking of death 1 has a cause after NA")
  expect_match(refusal(ava_standard_concordance(3, c("a", "b"), c(1, 2), 1)), "numeric vector")
  expect_match(refusal(ava_standard_concordance(3, factor(1:2), c(1, 2), 1)), "numeric vector")
  expect_match(refusal(ava_standard_concordance(3, 1, list("a"), 1)), "numeric vector")
  expect_match(refusal(ava_standard_concordance(3, 1, rbind("a"), 1)), "must be numeric")
})

test_that("SUM_TOLERANCE is the engine's", {
  expect_identical(SUM_TOLERANCE, 1e-9)
  # Within the tolerance: accepted as it stands (an error of SUM_TOLERANCE / 2, over 1).
  expect_equal(ava_standard_csmf_accuracy(c(0.5, 0.5 + SUM_TOLERANCE / 2), c(0.5, 0.5)),
               1 - SUM_TOLERANCE / 2, tolerance = 1e-12)
  expect_match(refusal(ava_standard_csmf_accuracy(c(0.5, 0.5 + 2 * SUM_TOLERANCE), c(0.5, 0.5))),
               "^the truth CSMF sums to")
})
