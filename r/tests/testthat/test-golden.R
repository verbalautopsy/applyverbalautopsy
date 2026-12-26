# The golden record: scoring through R gives what the Rust engine gives.
#
# `golden/deaths.csv`, `golden/score.json`, `golden/score2.json` and `golden/standard.json` are
# copies of the engine's own files (`rust/tests/golden/` in the source repository), where a test of
# the Rust crate checks that the engine gives the record. Here the same deaths go through the R
# functions, with the same settings, and the result must be the same record. `score2.json` is
# version 2's, with a made-up expected mix (`PI0`, from no source). `standard.json` holds cases of
# the standard measures by position, counted from 0 as the engine counts; R counts from 1.

golden <- function(file) test_path("golden", file)

golden_deaths <- function() {
  data <- read.csv(golden("deaths.csv"), na.strings = "", check.names = FALSE,
                   colClasses = c(rep("character", 4), rep("numeric", 5)))
  causes <- names(data)[-(1:4)]
  list(
    causes = causes,
    truth = data$truth,
    calls = as.matrix(data[, c("call1", "call2", "call3")]),
    probs = as.matrix(data[, causes])
  )
}

golden_score <- function(d) {
  score(d,
    rule = "summed", seed = 20261213, method = "golden", split = 3,
    design = design(se_target = 1e-9, batch = 1000, max_draws = 3000, legacy_draws = 200),
    threads = THREADS
  )
}

test_that("the copies of the golden files are the engine's", {
  root <- repository_root()
  skip_if(is.null(root), "not in the source repository")
  for (file in c("deaths.csv", "score.json", "score2.json", "standard.json")) {
    expect_identical(
      readLines(golden(file)),
      readLines(file.path(root, "rust", "tests", "golden", file)),
      info = file
    )
  }
})

test_that("scoring through R gives the engine's record", {
  g <- golden_deaths()
  d <- encode(g$causes, g$truth, calls = g$calls, probs = g$probs, no_cause = "Undetermined")
  expect_identical(c(d$n, d$J, length(d$in_play)), c(60L, 5L, 4L))
  got <- jsonlite::fromJSON(to_json(golden_score(d)), simplifyVector = FALSE)
  expected <- jsonlite::fromJSON(golden("score.json"), simplifyVector = FALSE)
  # The package's version is checked against this package's own, not the record's: a release
  # changes it and nothing else, so the record need not be written again for one.
  expect_identical(got$package_version, as.character(utils::packageVersion("applyverbalautopsy")))
  got$package_version <- NULL
  expected$package_version <- NULL
  expect_identical(names(got), names(expected))
  expect_identical(got$data_checksum, expected$data_checksum)
  expect_identical(got$flags, expected$flags)
  expect_equal(got, expected, tolerance = 1e-9)
})

PI0 <- c(stroke = 0.30, malaria = 0.45, injury = 0.15, tb = 0.00003, cancer = 0.09997)

test_that("version 2 through R gives the engine's record", {
  g <- golden_deaths()
  d <- encode(g$causes, g$truth, calls = g$calls, probs = g$probs, no_cause = "Undetermined")
  result <- score_v2(d,
    rule = "summed", seed = 20261213, method = "golden", split = 3,
    design = design(se_target = 1e-9, batch = 1000, max_draws = 3000, legacy_draws = 200),
    pi0 = PI0, pi0_label = "golden: made up, from no source",
    parts = c(DEFAULT_PARTS, "legacy"), threads = THREADS
  )
  got <- jsonlite::fromJSON(to_json(result), simplifyVector = FALSE)
  expected <- jsonlite::fromJSON(golden("score2.json"), simplifyVector = FALSE)
  version <- as.character(utils::packageVersion("applyverbalautopsy"))
  expect_identical(got$package_version, version)
  expect_identical(got[["ava-metrics/1"]]$package_version, version)
  without_version <- function(x) {
    x$package_version <- NULL
    x[["ava-metrics/1"]]$package_version <- NULL
    x
  }
  got <- without_version(got)
  expected <- without_version(expected)
  expect_identical(names(got), names(expected))
  expect_identical(got$data_checksum, expected$data_checksum)
  expect_identical(got$flags, expected$flags)
  expect_identical(got$pi0$checksum, expected$pi0$checksum)
  expect_equal(got, expected, tolerance = 1e-9)

  # What R holds of the result is what the record says.
  a <- expected$axes
  expect_equal(unname(result$axes_values), c(a$i$value, a$p$gain, a$r$gain), tolerance = 1e-9)
  expect_identical(result$axes$profile, a$profile)
  expect_identical(result$axes$bands, unlist(a$bands))
  expect_equal(result$realistic_curve$scales$gain,
               vapply(expected$realistic_curve$scales, function(s) s$gain, numeric(1)),
               tolerance = 1e-9)
  expect_equal(result$sensitivity$gain,
               vapply(expected$sensitivity, function(s) s$scale$gain, numeric(1)),
               tolerance = 1e-9)
  expect_equal(result$version1$headline$jg_mean, expected[["ava-metrics/1"]]$headline$jg_mean,
               tolerance = 1e-9)

  # The precision marks: the golden design's target is never met, so every simulated entry
  # stopped at the cap short of it, and R holds what the record says.
  marks <- function(scales) vapply(scales, function(s) s$short_of_target, logical(1))
  for (axis in c("p", "r")) {
    expect_identical(result$axes[[axis]]$short_of_target, a[[axis]]$short_of_target)
    expect_equal(result$axes[[axis]]$draws, a[[axis]]$draws)
    expect_equal(result$axes[[axis]]$se, a[[axis]]$se, tolerance = 1e-9)
  }
  expect_true(result$axes$r$short_of_target)
  expect_identical(result$realistic_curve$scales$short_of_target,
                   marks(expected$realistic_curve$scales))
  expect_identical(result$sensitivity$short_of_target,
                   marks(lapply(expected$sensitivity, function(s) s$scale)))
  expect_identical(result$version1$curve$scales$short_of_target,
                   marks(expected[["ava-metrics/1"]]$curve$scales))
  row <- headline_row(result)
  expect_identical(row$R_short_of_target, a$r$short_of_target)
  expect_identical(row$P_short_of_target, a$p$short_of_target)
  expect_equal(c(row$R_draws, row$P_draws), c(a$r$draws, a$p$draws))
  expect_identical(result$flags, unlist(expected$flags))
})

test_that("the same deaths from indices give the same record", {
  g <- golden_deaths()
  labelled <- encode(g$causes, g$truth, calls = g$calls, probs = g$probs,
                     no_cause = "Undetermined")
  # R's own coding of the labels: positions in the cause list, NA for no cause.
  from_indices <- deaths(
    g$causes,
    truth = match(g$truth, g$causes),
    calls = labelled$calls,
    probs = g$probs
  )
  expect_identical(from_indices$truth, match(g$truth, g$causes))
  expect_identical(checksum(from_indices), checksum(labelled))
  expected <- jsonlite::fromJSON(golden("score.json"), simplifyVector = FALSE)
  expect_identical(checksum(from_indices), expected$data_checksum)

  # What R holds of the result is what the record says.
  result <- golden_score(from_indices)
  expect_equal(result$headline$jg_mean, expected$headline$jg_mean, tolerance = 1e-9)
  expect_equal(result$curve$scales$gain,
               vapply(expected$curve$scales, function(s) s$gain, numeric(1)),
               tolerance = 1e-9)
  expect_identical(result$flags, unlist(expected$flags))
  expect_identical(as.list(result$deaths_by_cause), lapply(expected$deaths_by_cause, as.numeric))
})

# The engine's message, with deaths and causes counted from 1 as R counts them.
from_one <- function(kind, message) {
  numbers <- function(pattern) {
    as.numeric(regmatches(message, regexec(pattern, message))[[1]][-1])
  }
  switch(kind,
    CauseIndex = {
      n <- numbers("^death (\\d+) \\(counting from 0\\): cause index (\\d+) .* of (\\d+)$")
      sprintf("death %d: cause index %d is outside the cause list of %d", n[1] + 1, n[2] + 1, n[3])
    },
    RepeatedCause = {
      n <- numbers("^the ranking of death (\\d+) \\(counting from 0\\) names cause (\\d+) ")
      sprintf("the ranking of death %d names cause %d more than once", n[1] + 1, n[2] + 1)
    },
    InvalidValue = {
      n <- numbers("^cause (\\d+):")
      sub("^cause \\d+:", sprintf("cause %d:", n[1] + 1), message)
    },
    message
  )
}

test_that("the standard measures by position give the engine's cases", {
  cases <- jsonlite::fromJSON(golden("standard.json"), simplifyVector = FALSE)
  expect_identical(SUM_TOLERANCE, cases$sum_tolerance)
  numbers <- function(x) as.numeric(unlist(x))
  # The values crossed as JSON text, which R reads to within a rounding step.
  same <- function(got, expected, name) expect_equal(got, expected, tolerance = 1e-15, info = name)
  refused <- function(expr) tryCatch({
    force(expr)
    NA_character_
  }, error = conditionMessage)

  for (case in cases$csmf_accuracy) {
    run <- function() ava_standard_csmf_accuracy(numbers(case$truth), numbers(case$estimate))
    if (is.null(case$error)) {
      same(run(), case$value, case$name)
    } else {
      expect_identical(refused(run()), from_one(case$error$kind, case$error$message),
                       info = case$name)
    }
  }
  for (case in cases$concordance) {
    run <- function() {
      ava_standard_concordance(
        case$n_causes,
        numbers(case$truth) + 1,
        lapply(case$ranked, function(r) numbers(r) + 1),
        case$k
      )
    }
    if (is.null(case$error)) {
      got <- run()
      v <- case$value
      expect_identical(c(got$k, got$n_causes), as.integer(c(v$k, v$n_causes)), info = case$name)
      per_cause <- vapply(v$per_cause, function(x) if (is.null(x)) NA_real_ else x, numeric(1))
      expect_identical(is.na(got$per_cause), is.na(per_cause), info = case$name)
      same(got$per_cause, per_cause, case$name)
      same(got$mean, v$mean, case$name)
      same(got$pooled, v$pooled, case$name)
    } else {
      expect_identical(refused(run()), from_one(case$error$kind, case$error$message),
                       info = case$name)
    }
  }
})
