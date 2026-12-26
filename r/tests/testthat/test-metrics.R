# The R face of the Rust engine: shapes, records, errors and determinism.

test_that("the constants are the engine's", {
  expect_identical(METRIC_SET, "ava-metrics/1")
  expect_identical(SCALES, c(1, 10, 100, 1000, Inf))
  expect_identical(RANKS, 3L)
  expect_identical(design()$scales, SCALES)
  expect_true(FLAXMAN_CHANCE > 0.63 && FLAXMAN_CHANCE < 0.64)
  expect_true(ZERO_PROBABILITY_FLAG > 0 && ZERO_PROBABILITY_FLAG < 1)
})

test_that("deaths keep what they were given, in R's terms", {
  d <- toy()
  expect_s3_class(d, "ava_deaths")
  expect_identical(d$n, 8L)
  expect_identical(d$J, 3L)
  expect_identical(length(d), 8L)
  expect_identical(d$causes, CAUSES)
  expect_identical(d$truth, as.integer(TRUTH))
  expect_identical(d$calls, matrix(as.integer(CALLS), nrow = 8))
  expect_identical(unname(d$probs), PROBS)
  expect_identical(colnames(d$probs), CAUSES)
  expect_identical(d$in_play, 1:3)
  expect_null(deaths(CAUSES, TRUTH, CALLS)$probs)
  expect_output(print(d), "8 deaths, 3 causes on the list \\(3 with deaths\\)")
})

test_that("the hand case", {
  d <- toy()
  # Top calls a b c b b a a none. Hits by cause: a 2/3, b 2/3 (the death with no cause
  # misses), c 1/2; mean 11/18; SCA_1 = (11/18 - 1/3) / (2/3) = 5/12.
  expect_equal(hit_rates(d), c(a = 2 / 3, b = 2 / 3, c = 1 / 2), tolerance = 1e-14)
  expect_equal(sca(d, 1), 5 / 12, tolerance = 1e-14)
  curve <- joint_gain(d, "counted", 1, quick(), threads = THREADS)
  expect_equal(at(curve, 1)$gain, sca(d, 1), tolerance = 1e-14)
  # With every cause in play, the legacy mean CCC is SCA.
  expect_equal(mean_ccc(d, 1), sca(d, 1), tolerance = 1e-14)
})

test_that("tables cross row by row", {
  d <- toy()
  out <- outputs(d, "summed")
  expect_identical(dim(out), c(8L, 4L))
  expect_identical(colnames(out), c(CAUSES, "(no cause)"))
  expect_equal(unname(out[, 1:3]), PROBS)
  expect_equal(unname(out[, 4]), 1 - rowSums(PROBS))
  counted <- outputs(d, "counted")
  expect_identical(unname(counted[1, ]), c(1, 0, 0, 0))
  expect_identical(unname(counted[3, ]), c(0, 0, 1, 0))
  expect_identical(unname(counted[8, ]), c(0, 0, 0, 1))

  # Reference a: called a, b, a. Reference b: called b, b, none. Reference c: called c, a.
  expected <- rbind(a = c(2, 1, 0, 0), b = c(0, 2, 0, 1), c = c(1, 0, 1, 0))
  colnames(expected) <- c(CAUSES, "(no cause)")
  expect_identical(confusion(d), expected)

  # The error of the summed CSMF for deaths 1, 1 and 3, by R's own arithmetic.
  at <- c(1, 1, 3)
  est <- colMeans(out[at, ])
  true <- c(tabulate(TRUTH[at], 3) / 3, 0)
  expect_equal(population_error(d, "summed", at), sum(abs(est - true)) / 2, tolerance = 1e-14)
})

test_that("ranked calls come from the probabilities", {
  expect_identical(ranked_calls(PROBS[1:3, ]), rbind(c(1L, 2L, 3L), c(2L, 1L, 3L), c(3L, 2L, 1L)))
  # A cause with probability 0 is never called; ties go to the first on the list.
  expect_identical(ranked_calls(rbind(c(0, 1, 0), c(0.5, 0.5, 0))), rbind(c(2L, NA, NA), c(1L, 2L, NA)))
  expect_identical(ranked_calls(PROBS[1:2, ], k = 1), cbind(c(1L, 2L)))
  expect_error(ranked_calls(PROBS, k = 4), "k must be 1 to 3")
})

test_that("encode codes labels as deaths() takes indices", {
  truth <- CAUSES[TRUTH]
  calls <- matrix(CAUSES[CALLS], nrow = 8)
  coded <- encode(CAUSES, truth, calls = calls, probs = PROBS)
  expect_identical(checksum(coded), checksum(toy()))
  # A factor is its labels; a call of a category that names no cause is no cause.
  calls[8, ] <- "Undetermined"
  again <- encode(CAUSES, factor(truth), calls = calls, probs = PROBS, no_cause = "Undetermined")
  expect_identical(checksum(again), checksum(toy()))
  # One call for each death, as a vector.
  top <- encode(CAUSES, truth, calls = calls[, 1], no_cause = "Undetermined")
  expect_identical(top$calls[, 1], as.integer(CALLS[, 1]))
  expect_true(all(is.na(top$calls[, 2:3])))
  # Columns named by prob_ids, in another order.
  shuffled <- encode(CAUSES, truth, calls = calls, probs = PROBS[, c(3, 1, 2)],
                     prob_ids = CAUSES[c(3, 1, 2)], no_cause = "Undetermined")
  expect_identical(checksum(shuffled), checksum(toy()))
  # Without calls, they come from the probabilities.
  from_probs <- encode(CAUSES, truth, probs = PROBS)
  expect_identical(from_probs$calls[1:7, ], ranked_calls(PROBS[1:7, ]))
})

test_that("deaths are selected by a mask or by positions", {
  d <- toy()
  mask <- rep(c(TRUE, FALSE), 4)
  expect_identical(checksum(subset(d, mask)), checksum(d[c(1, 3, 5, 7)]))
  expect_identical(d[c(2, 2, 8)]$truth, as.integer(TRUTH[c(2, 2, 8)]))
  expect_identical(d[-1]$n, 7L)
  expect_error(d[9], "do not exist")
  expect_error(subset(d, c(TRUE, FALSE)), "one value per death")
  expect_error(population_error(d, "counted", 9), "position 9 is beyond the number of deaths \\(8\\)")
  expect_error(population_error(d, "counted", 0), "count from 1")
})

test_that("a result records what made it", {
  result <- score(toy(), "summed", 1, method = "toy", design = quick(), threads = THREADS)
  expect_s3_class(result, "ava_result")
  version <- as.character(utils::packageVersion("applyverbalautopsy"))
  expect_identical(result$package, "applyverbalautopsy")
  expect_identical(result$package_version, version)
  expect_identical(result$metric_set, METRIC_SET)
  expect_identical(result$method, "toy")
  expect_identical(result$rule, "summed")
  expect_identical(c(result$seed, result$split), c(1, 0))
  expect_identical(result$checksum, checksum(toy()))
  expect_identical(c(result$causes, result$causes_in_play, result$deaths), c(3, 3, 8))
  expect_identical(result$deaths_by_cause, c(a = 3, b = 3, c = 2))
  expect_s3_class(result$design, "ava_design")
  expect_identical(result$design$max_draws, 2000)
  expect_s3_class(result$curve, "ava_curve")
  expect_identical(result$curve$scales$m, SCALES)
  expect_identical(result$headline$jg_mean, result$curve$mean)
  expect_identical(result$headline$sca1, sca(toy(), 1))
  expect_length(result$legacy$csmf_accuracy_draws, 100)
  expect_null(score(toy(), "summed", 1, design = quick(), legacy = FALSE, threads = THREADS)$legacy)
  expect_output(print(result), "Scores of toy")
})

test_that("a score that is not defined is NaN, null in JSON and empty in CSV", {
  # With J' = 3, SCA_3 is undefined.
  result <- score(toy(), "summed", 1, method = "toy", design = quick(), threads = THREADS)
  expect_true(is.nan(result$headline$sca3))
  record <- jsonlite::fromJSON(to_json(result), simplifyVector = FALSE)
  expect_null(record$headline$sca3)
  expect_identical(record$package_version, result$package_version)
  rows <- read.csv(text = rows_to_csv(list(result, result)), check.names = FALSE)
  expect_identical(nrow(rows), 2L)
  expect_true(all(is.na(rows$sca3)))
  expect_identical(names(rows)[1:4], c("method", "rule", "split", "seed"))
  expect_identical(names(headline_row(result)), names(rows))
  expect_identical(rows$jg_mean[1], result$headline$jg_mean)
  expect_identical(rows_to_csv(list()), "")
  expect_match(to_json(result, indent = 2), "^\\{\n  \"metric_set\"")
})

test_that("no absent causes, no handicap, no flags", {
  # The standard design: the quick one stops at its cap of draws short of the target, which is
  # flagged.
  result <- score(toy(), "summed", 1, threads = THREADS)
  expect_identical(result$headline$handicap, 0)
  expect_identical(result$flags, character())
  expect_false(any(result$curve$scales$short_of_target))
  # Another set of scales is not version 1's, and is flagged.
  other <- score(toy(), "summed", 1, design = design(scales = c(1, Inf)), threads = THREADS)
  expect_false(other$design$is_standard)
  expect_length(other$flags, 1)
  expect_match(other$flags, "not version 1's", fixed = TRUE)
  expect_match(score(toy(), "summed", 1, design = quick(), threads = THREADS)$flags,
               "stopped at the cap of draws (max_draws = 2000)", fixed = TRUE)
  expect_identical(other$headline$jg_min_at %in% list(1, "inf"), TRUE)
})

test_that("the same seed gives the same result", {
  a <- score(toy(), "summed", 7, split = 2, design = quick(), threads = THREADS)
  b <- score(toy(), "summed", 7, split = 2, design = quick(), threads = THREADS)
  expect_identical(to_json(a), to_json(b))
  c <- score(toy(), "summed", 8, split = 2, design = quick(), threads = THREADS)
  expect_false(identical(a$headline$jg_mean, c$headline$jg_mean))
})

test_that("the number of threads does not change the result", {
  # The engine's own tests compare more counts; CRAN's checks allow at most two cores, so these
  # use one and two, and the rest only outside CRAN.
  json <- function(threads) {
    to_json(score(toy(), "summed", 7, split = 2, design = quick(), threads = threads))
  }
  one <- json(1)
  expect_identical(json(2), one)
  expect_false(grepl("thread", one))
  expect_identical(chance_csmf_accuracy(3, draws = 2000, seed = 1, threads = 1),
                   chance_csmf_accuracy(3, draws = 2000, seed = 1, threads = 2))
  expect_identical(relative_error_gain(toy(), "summed", 1, quick(), threads = 1),
                   relative_error_gain(toy(), "summed", 1, quick(), threads = 2))
  expect_identical(legacy_csmf_accuracy(toy(), "counted", 1, quick(), threads = 1),
                   legacy_csmf_accuracy(toy(), "counted", 1, quick(), threads = 2))
  expect_error(json(-1), "threads must be a whole number")
  expect_error(json(1.5), "threads must be a whole number")
  expect_error(json(c(1, 2)), "threads must be one number")
  skip_on_cran()
  expect_identical(json(3), one)
  expect_identical(json(NULL), one)
  expect_identical(json(0), one)
})

test_that("the batch size does not change the draws", {
  # Each draw has its own stream, so batching changes when the simulation stops checking, not
  # the populations drawn: with the cap fixed, the curves agree.
  small <- design(batch = 100, max_draws = 2000, se_target = 1e-9)
  large <- design(batch = 1000, max_draws = 2000, se_target = 1e-9)
  a <- joint_gain(toy(), "summed", 3, small, threads = THREADS)
  b <- joint_gain(toy(), "summed", 3, large, threads = THREADS)
  expect_identical(a$scales$draws, b$scales$draws)
  expect_identical(a$scales$gain, b$scales$gain)
  expect_identical(at(a, 10)$errors, at(b, 10)$errors)
  expect_length(at(a, 10)$errors, 2000)
  expect_null(at(a, 1)$errors)
  expect_error(at(a, 7), "no scale 7")
})

test_that("methods scored on the same draws are compared without simulation error", {
  d <- toy()
  a <- joint_gain(d, "summed", 5, quick(), threads = THREADS)
  b <- joint_gain(d, "counted", 5, quick(), threads = THREADS)
  diff <- paired_difference(a, b)
  expect_equal(diff$difference, a$mean - b$mean, tolerance = 1e-12)
  expect_length(diff$by_scale, 5)
  expect_identical(paired_difference(a, a)$difference, 0)
  other_scales <- joint_gain(d, "counted", 5, quick(scales = c(1, 10)), threads = THREADS)
  expect_error(paired_difference(a, other_scales), "common populations")
  expect_error(paired_difference(a, 1), "a curve")
})

test_that("bad inputs are refused, with deaths counted from 1", {
  expect_error(deaths(CAUSES, c(1, 4), CALLS[1:2, ]), "the reference cause of death 2 is not")
  expect_error(deaths(CAUSES, c(1, 0), CALLS[1:2, ]), "count from 1")
  expect_error(deaths(CAUSES, 1, rbind(c(1, 2, 6))), "the call of death 1 is not on the cause")
  expect_error(deaths(CAUSES, 1, rbind(c(1, 2))), "one row per death and 3 columns")
  expect_error(deaths(CAUSES, 1, rbind(c(1, 2, 3)), rbind(c(0.5, 0.5))), "probs must be")
  expect_error(
    deaths(CAUSES, c(1, 2), CALLS[1:2, ], rbind(c(0.5, 0.2, 0.1), c(0.9, 0.2, 0.1))),
    "the probabilities of death 2 sum to more than 1"
  )
  expect_error(deaths(CAUSES, numeric(), matrix(numeric(), 0, 3)), "no test deaths")
  expect_error(encode(CAUSES, c("a", "z")), "the reference cause of death 2 \\(\"z\"\\)")
  expect_error(encode(CAUSES, c("a", "b"), calls = c("a", "q")), "the call of death 2 \\(\"q\"\\)")
  expect_error(encode(CAUSES, c("a", NA)), "missing value")
  expect_error(score(toy(), "bogus", 1, threads = THREADS), "rule must be one of")
  expect_error(score(toy(), "summed", 1, split = -1, threads = THREADS), "split")
  expect_error(score(toy(), "summed", 1.5, threads = THREADS), "seed must be a whole number")
  expect_error(score(toy(), "summed", NA, threads = THREADS))
  expect_error(score(1, "summed", 1, threads = THREADS), "test deaths made by encode")
  expect_error(score(toy(), "summed", 1, design = list(), threads = THREADS), "made by design")
  expect_error(design(scales = 0), "a scale is a whole number of deaths")
  expect_error(design(level = 2))
  expect_error(reference_error(1, 10), "at least two causes with test deaths")
})

test_that("a joint method is an R function", {
  d <- toy()
  few <- design(joint_max_draws = 50)
  expect_error(joint_gain(d, "joint", 1, few, threads = THREADS), "needs csmf_of")
  expect_error(
    joint_gain(d, "joint", 1, few, csmf_of = function(at) c(0.5, 0.5), threads = THREADS),
    "3 fractions"
  )
  # The method's own error reaches the caller, with its class.
  fails <- function(at) stop(structure(
    class = c("my_error", "error", "condition"),
    list(message = "inside the method", call = NULL)
  ))
  expect_error(joint_gain(d, "joint", 1, few, csmf_of = fails, threads = THREADS),
               class = "my_error")
  expect_error(score(d, "joint", 1, design = few, csmf_of = fails, threads = THREADS),
               "inside the method")

  # A method that knows the truth: its positions are R's, counted from 1.
  seen <- integer()
  oracle <- function(at) {
    seen <<- c(seen, at)
    tabulate(d$truth[at], 3) / length(at)
  }
  curve <- joint_gain(d, "joint", 1, few, csmf_of = oracle, threads = THREADS)
  expect_identical(range(seen), c(1L, 8L))
  expect_equal(curve$scales$gain[-1], rep(1, 4), tolerance = 1e-12)
  expect_identical(curve$scales$size[5], 8)
  result <- score(d, "joint", 1, design = few, csmf_of = oracle, threads = THREADS)
  expect_identical(result$rule, "joint")
})

test_that("an empty input is an answer or an error, never a crash", {
  d <- toy()
  expect_error(population_error(d, "counted", numeric()), "no test deaths")
  expect_error(d[integer()], "no test deaths")
  expect_error(encode("a", character(), calls = character()), "no test deaths")
  expect_error(encode(character(), character()))
  expect_error(concordance_top_k(character(), list(), 1))
  expect_error(corrected_interval(numeric(), 0.2), "at least two splits")
  expect_error(best_constant(matrix(numeric(), 0, 3)))
  expect_length(tvd(numeric(), numeric()), 0)
  expect_identical(tvd(matrix(numeric(), 0, 3), matrix(numeric(), 0, 3)), numeric())
  expect_identical(interval_score(numeric(), numeric(), numeric()), numeric())
  # One value is wanted, and none or several are given.
  expect_error(score(d, "summed", numeric(), threads = THREADS))
  expect_error(score(d, character(), 1, threads = THREADS))
  expect_error(score(d, "summed", c(1, 2), threads = THREADS))
  expect_error(sca(d, integer()))
  expect_error(design(scales = numeric()), "scales")
  expect_error(design(level = numeric()), "level")
  expect_error(reference_interval(3, n = numeric()), "one number, or NULL")
  none <- function(at) numeric()
  expect_error(
    joint_gain(d, "joint", 1, design(joint_max_draws = 50), csmf_of = none, threads = THREADS),
    "fractions"
  )
})

test_that("an object read back from a file says what happened", {
  d <- toy()
  file <- tempfile(fileext = ".rds")
  on.exit(unlink(file))
  saveRDS(d, file)
  expect_error(sca(readRDS(file), 1))
})
