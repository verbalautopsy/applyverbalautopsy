# Version 2 of the metric set through R: the axes, the parts, pi0 and the graphic. The values
# themselves are the engine's (its own tests check them, and the golden record checks that R gives
# the same record); these tests check what crosses between R and Rust: arguments, defaults,
# results and errors.

PI0_TOY <- c(a = 0.5, b = 0.3, c = 0.2)

scored <- function(...) {
  args <- list(toy(), rule = "summed", seed = 7, method = "m", design = quick(), pi0 = PI0_TOY,
               pi0_label = "test", threads = THREADS)
  extra <- list(...)
  args[names(extra)] <- extra
  do.call(score_v2, args)
}

test_that("summary gain, rounding, bands, profile and grade", {
  expect_equal(summary_gain(0.5, 0.5, 0.5), 0.5)
  expect_equal(summary_gain(c(0.8, -0.1), c(0.4, 0.5), c(0.2, 0.5)), c(0.4, 0))
  expect_true(is.nan(summary_gain(NaN, 0.5, 0.5)))
  expect_identical(band(0.30, NULL, 0.05, 0.25), "good")
  expect_identical(band(0.30, NA, 0.05, 0.25), "good")
  expect_identical(band(0.30, -0.01, 0.05, 0.25), "none")
  expect_identical(band(0.04, NULL, 0.05, 0.25), "none")
  expect_identical(band(0.10, 0.02, 0.05, 0.25), "some")
  # Rounded to three decimals first: 0.0496 is shown as 0.050, so it is not "none".
  expect_identical(band(0.0496, NULL, 0.05, 0.25), "some")
  expect_identical(round3(c(0.1234, 0.9876)), c(0.123, 0.988))
  expect_identical(profile(c("good", "some", "none")), "G-S-N")
  expect_identical(grade(c("good", "good", "good")), 5L)
  expect_identical(grade(c("good", "good", "some")), 4L)
  expect_identical(grade(c("some", "some", "good")), 3L)
  expect_identical(grade(c("none", "good", "good")), 2L)
  expect_identical(grade(c("none", "none", "good")), 1L)
  expect_error(grade(c("good", "great", "good")), "great")
  expect_error(profile(c("good", "good")), "three bands")
})

test_that("thresholds", {
  t <- thresholds()
  expect_identical(t$lower, LOWER)
  expect_identical(t$upper, UPPER)
  expect_s3_class(t, "ava_thresholds")
  expect_error(thresholds(lower = c(0.1, 0.1, 0.1), upper = c(0.05, 0.3, 0.3)), "lower below")
  expect_output(print(t), "good from")
})

test_that("summaries and the ranking display", {
  one <- function(axes) summarise(axes, 0.25)
  a <- one(c(0.5, 0.5, 0.5))
  b <- one(c(0.6, 0.6, 0.6))
  c0 <- one(c(0.0, 0.3, 0.3))
  d0 <- one(c(-0.1, 0.1, 0.1))
  expect_identical(a$units, 1)
  expect_equal(a$s, 0.5)
  expect_null(a$s_interval)
  expect_identical(a$bands, c("good", "good", "good"))
  expect_identical(c(c0$s, c0$grade, d0$grade), c(0, 2, 2))
  expect_identical(a$grade, 5L)
  expect_true(beats_at_zero(c0, d0))
  expect_false(beats_at_zero(d0, c0))
  expect_identical(display_order(list(a, b, c0, d0)), c(2L, 1L, 3L, 4L))
  expect_identical(display_order(list(d0, c0, b, a)), c(3L, 4L, 2L, 1L))
  expect_output(print(a), "profile G-G-G")
})

test_that("over splits, paired and by site", {
  splits <- rbind(c(0.5, 0.4, 0.3), c(0.6, 0.5, 0.2), c(0.55, 0.45, 0.25))
  s <- summarise(splits, 0.25)
  expect_identical(s$units, 3)
  expect_equal(s$values[["I"]], 0.55)
  expect_equal(s$s, summary_gain(0.55, 0.45, 0.25))
  expect_false(is.null(s$s_interval))
  expect_named(s$i, c("value", "interval", "band"))
  other <- splits
  other[, 1] <- other[, 1] - c(0.1, 0.2, 0.3)
  paired <- paired_axes(splits, other, 0.25)
  expect_equal(paired$i$mean, 0.2)
  expect_equal(paired$p$mean, 0)
  by_site <- transport(rbind(x = c(0.5, 0.5, 0.5), y = c(0.2, 0.6, 0.6)))
  expect_identical(by_site$sites$site, c("x", "y"))
  expect_identical(by_site$worst$s, "y")
  expect_identical(by_site$worst$i, "y")
  expect_identical(by_site$worst$p, "x")
  expect_identical(transport(list(x = c(0.5, 0.5, 0.5), y = c(0.2, 0.6, 0.6))), by_site)
  expect_error(transport(rbind(c(0.5, 0.5, 0.5))), "named")
  expect_error(summarise(rbind(c(0.5, 0.5)), 0.25), "three columns")
})

test_that("dominance on two or three axes", {
  a3 <- rbind(c(0.5, 0.5, 0.5), c(0.6, 0.6, 0.6), c(0.4, 0.2, 0.4))
  b3 <- rbind(c(0.4, 0.4, 0.4), c(0.5, 0.5, 0.5), c(0.3, 0.3, 0.3))
  three <- dominance(a3, b3, draws = 2000)
  expect_equal(three$a_dominates, 2 / 3)
  expect_equal(three$neither, 1 / 3)
  two <- dominance(a3[, 1:2], b3[, 1:2], draws = 2000)
  expect_equal(two$a_dominates, 2 / 3)
  expect_error(dominance(a3, b3[, 1:2]), "same columns")
})

test_that("the best answer that uses no information about the deaths, and R on real CSMFs", {
  centre_shares <- rep(0.25, 4)
  best <- best_constant_exact(centre_shares, 100, Inf)
  expect_equal(best$answer, centre_shares)
  expect_equal(best$error, expected_error(best$answer, centre_shares, 100, Inf))
  expect_error(best_constant_exact(centre_shares, -1, 10))
  units <- data.frame(method = c(0.1, 0.2), centre = c(0.3, 0.3), best = c(0.2, 0.2))
  expect_equal(r_observed(units), 1 - 0.3 / 0.4)
  as_list <- list(list(method = 0.1, centre = 0.3, best = 0.2),
                  list(method = 0.2, centre = 0.3, best = 0.2))
  expect_equal(r_observed(as_list), r_observed(units))
  expect_error(r_observed(data.frame(method = numeric(), centre = numeric(), best = numeric())),
               "at least one")
})

test_that("score_v2: the default parts and the record", {
  r <- scored()
  expect_identical(r$parts, DEFAULT_PARTS)
  record <- jsonlite::fromJSON(to_json(r), simplifyVector = FALSE)
  expect_identical(record$metric_set, METRIC_SET_2)
  expect_identical(record[["ava-metrics/1"]]$metric_set, METRIC_SET)
  expect_identical(record$pi0$label, "test")
  expect_null(record$pi0$shares)
  expect_identical(r$kappa, KAPPA)
  expect_equal(r$axes$s, summary_gain(r$axes_values[["I"]], r$axes_values[["P"]],
                                       r$axes_values[["R"]]))
  expect_identical(r$axes$profile, profile(r$axes$bands))
  expect_identical(r$axes$grade, grade(r$axes$bands))
  expect_identical(r$axes$p$m, Inf)
  expect_identical(r$sensitivity$kappa, SENSITIVITY)
  expect_named(r$own_mix, c("method", "centre", "best"))
  row <- headline_row(r)
  expect_equal(row$S, r$axes$s)
  expect_identical(row$metric_set, METRIC_SET_2)
  expect_false(any(grepl("not ava-metrics/2|provisional", r$flags)))
  expect_output(print(r), "profile")
  expect_identical(jsonlite::fromJSON(to_json(r, indent = 2), simplifyVector = FALSE), record)
})

test_that("version 1 inside is version 1", {
  r <- scored()
  v1 <- score(toy(), "summed", 7, method = "m", design = quick(), legacy = FALSE,
              threads = THREADS)
  expect_identical(to_json(r$version1), to_json(v1))
})

test_that("parts do not interact", {
  full <- scored()
  alone <- scored(parts = "axes")
  expect_identical(alone$parts, "axes")
  expect_null(alone$version1)
  expect_null(alone$realistic_curve)
  expect_identical(alone$axes_values, full$axes_values)
  curve <- scored(parts = "realistic_curve")$realistic_curve
  expect_identical(curve$scales, full$realistic_curve$scales)
  v1 <- scored(parts = "version1", pi0 = NULL)
  expect_null(v1$centre)
  expect_null(v1$kappa)
})

test_that("the standalone functions agree with score_v2", {
  d <- toy()
  r <- scored()
  pi0 <- centre(d, PI0_TOY, "test")
  expect_identical(pi0$checksum, r$centre$checksum)
  expect_equal(sum(pi0$shares), 1)
  curve <- realistic_gain(d, "summed", 7, pi0, design = quick(), threads = THREADS)
  expect_identical(curve$scales, r$realistic_curve$scales)
  spreads <- sensitivity(d, "summed", 7, pi0, design = quick(), threads = THREADS)
  expect_identical(spreads, r$sensitivity)
  expect_identical(own_mix(d, "summed", pi0), r$own_mix)
  i <- individual(d)
  expect_length(i$sca, 2L) # three causes with test deaths: SCA_1 and SCA_2
  expect_equal(i$value, (sca(d, 1) + sca(d, 2)) / 2)
  expect_equal(r$axes$i$value, i$value)
  expect_output(print(pi0), "pi0 for 3 causes")
})

test_that("pi0 as a named vector or a named list", {
  d <- toy()
  expect_identical(centre(d, PI0_TOY)$checksum, centre(d, as.list(PI0_TOY))$checksum)
  expect_error(centre(d, c(a = 0.5, b = 0.5)), "c")
  expect_error(centre(d, c(PI0_TOY, z = 0.1)), "z")
  expect_error(centre(d, c(a = -0.1, b = 0.6, c = 0.5)), ">= 0")
  expect_error(centre(d, c(0.5, 0.3, 0.2)), "named by cause")
})

test_that("refusals", {
  expect_error(scored(pi0 = NULL), "pi0")
  expect_error(scored(parts = "legacy"), "version1")
  expect_error(scored(parts = "everything"), "everything")
  expect_error(scored(parts = character()), "at least one")
  expect_error(scored(kappa = 0))
  expect_error(scored(thresholds = list(lower = 1)), "thresholds\\(\\)")
})

test_that("settings that are not version 2's are flagged", {
  r <- scored(kappa = 50)
  expect_false(jsonlite::fromJSON(to_json(r))$pi0$is_standard)
  expect_true(any(grepl("not ava-metrics/2 scores", r$flags)))
  t <- thresholds(lower = c(0.1, 0.1, 0.1), upper = c(0.5, 0.3, 0.3))
  r <- scored(thresholds = t)
  expect_identical(r$thresholds, t)
  expect_false("the thresholds are placeholders until AVA's first full benchmark" %in% r$flags)
})

test_that("threads do not change results", {
  expect_identical(to_json(scored(threads = 1)), to_json(scored(threads = 2)))
})

test_that("a joint method", {
  rows <- outputs(toy(), "counted")
  csmf_of <- function(positions) colMeans(rows[positions, , drop = FALSE])
  r <- scored(rule = "joint", csmf_of = csmf_of, parts = c("axes", "own_mix"))
  expect_identical(r$rule, "joint")
  expect_true(is.finite(r$axes$s))
  broken <- function(positions) stop("the method failed")
  expect_error(scored(rule = "joint", csmf_of = broken, parts = "axes"), "the method failed")
})

test_that("R short of its precision target is marked wherever it is reported", {
  # This design's target (1e-9) is never met: every simulated score stops at the cap.
  capped <- design(se_target = 1e-9, batch = 500, max_draws = 1000, legacy_draws = 100)
  results <- lapply(0:1, function(k) scored(split = k, design = capped))
  r <- results[[1]]
  for (axis in c("r", "p")) {
    expect_true(r$axes[[axis]]$short_of_target)
    expect_equal(r$axes[[axis]]$draws, 1000)
    expect_gt(r$axes[[axis]]$se, 1e-9)
  }
  expect_identical(r$realistic_curve$scales$short_of_target, c(FALSE, rep(TRUE, 4)))
  expect_true(all(r$sensitivity$short_of_target))
  flag <- grep("stopped at the cap", r$flags, value = TRUE)
  expect_length(flag, 1L)
  expect_true(startsWith(flag, "R, P, JG_R(10)"))
  expect_true(grepl("raise max_draws", flag, fixed = TRUE))
  row <- headline_row(r)
  expect_identical(row$R_short_of_target, TRUE)
  expect_equal(row$R_draws, 1000)
  csv <- read.csv(text = rows_to_csv_v2(results))
  expect_identical(csv$R_short_of_target, c(TRUE, TRUE))
  # Over splits: how many fell short, the largest standard error, the most draws.
  s <- summarise_results(results, 0.25)
  expect_equal(s$r$monte_carlo$short_of_target, 2)
  expect_equal(s$r$monte_carlo$draws_max, 1000)
  expect_equal(s$r$monte_carlo$se_max, max(vapply(results, function(x) x$axes$r$se, 0)))
  expect_equal(s$i$monte_carlo$short_of_target, 0)
  expect_true(any(startsWith(s$flags, "R stopped at the cap") & grepl("2 of 2", s$flags)))
  # From values alone there are no standard errors to summarise.
  bare <- summarise(do.call(rbind, lapply(results, function(x) x$axes_values)), 0.25)
  expect_null(bare$r$monte_carlo)
  expect_false(any(grepl("stopped at the cap", bare$flags)))
})

test_that("R that reaches its target is not marked", {
  r <- scored(design = design(se_target = 0.05, batch = 500, max_draws = 40000))
  expect_false(r$axes$r$short_of_target)
  expect_lte(r$axes$r$se, 0.05)
  expect_false(any(grepl("stopped at the cap", r$flags)))
  expect_identical(headline_row(r)$R_short_of_target, FALSE)
})

test_that("raising the joint cap lets R reach its target", {
  rows <- outputs(toy(), "counted")
  csmf_of <- function(positions) colMeans(rows[positions, , drop = FALSE])
  r_with <- function(cap) {
    scored(rule = "joint", csmf_of = csmf_of, parts = "axes",
           design = design(se_target = 0.02, joint_batch = 50, joint_max_draws = cap))
  }
  # The cap is a setting with version 1's default; raising it keeps a design standard.
  expect_equal(design()$joint_max_draws, 1000)
  expect_true(design(joint_max_draws = 100000)$is_standard)
  short <- r_with(100)
  expect_true(short$axes$r$short_of_target)
  expect_equal(short$axes$r$draws, 100)
  expect_true(any(grepl("raise joint_max_draws", short$flags, fixed = TRUE)))
  precise <- r_with(100000)
  expect_false(precise$axes$r$short_of_target)
  expect_lte(precise$axes$r$se, 0.02)
  expect_gt(precise$axes$r$draws, 100)
})

test_that("over splits and the graphic", {
  results <- lapply(0:2, function(k) scored(split = k))
  s <- summarise_results(results, 0.25)
  by_values <- summarise(do.call(rbind, lapply(results, function(r) r$axes_values)), 0.25)
  expect_identical(s$values, by_values$values)
  expect_identical(s$s, by_values$s)
  expect_identical(s$thresholds, thresholds())
  csv <- read.csv(text = rows_to_csv_v2(results))
  expect_identical(nrow(csv), 3L)
  expect_identical(names(csv)[1:8], c("method", "rule", "split", "seed", "I", "P", "R", "S"))

  points <- summarise_curves(lapply(results, function(r) r$realistic_curve), 0.25)
  expect_identical(points$m, SCALES)
  expect_false(anyNA(points$lo))

  fig <- method_figure("method A", results, 0.25)
  expect_identical(fig$name, "method A")
  expect_length(fig$checksums, 3L)
  expect_identical(fig$pi0_labels, rep("test", 3))
  expect_identical(nrow(fig$any_mix), length(SCALES))
  svg <- graphic(fig, title = "One method")
  expect_true(startsWith(trimws(svg), "<svg"))
  expect_true(grepl("method A", svg, fixed = TRUE))
  expect_true(grepl("One method", svg, fixed = TRUE))
  expect_identical(svg, graphic(list(fig), title = "One method"))
  expect_identical(figure_checksum(fig), figure_checksum(list(fig)))
  four <- lapply(1:4, function(k) method_figure(paste0("m", k), results, 0.25))
  expect_true(grepl("m4", graphic(four), fixed = TRUE)) # small multiples beyond MAX_OVERLAY
  expect_error(graphic(four, layout = "together"))
  expect_error(graphic(fig, layout = "sideways"), "layout")
  expect_error(graphic(list()), "at least one")
  expect_output(print(fig), "method A")
})

test_that("a given reference for R", {
  uniform <- c(a = 1, b = 1, c = 1)
  r <- reference(toy(), list(c = 2, a = 1, b = 1), label = "made up")
  expect_s3_class(r, "ava_reference")
  expect_identical(r$label, "made up")
  expect_identical(r$causes, c("a", "b", "c"))
  expect_equal(r$shares, c(0.25, 0.25, 0.5))
  expect_identical(r$dropped, 0)
  expect_identical(nchar(r$checksum), 64L)
  expect_output(print(r), "made up")
  expect_error(reference(toy(), c(a = 1, b = 1)), "reference")
  expect_error(reference(toy(), c(1, 1, 1)), "the reference must be a numeric vector named")

  standard <- scored()
  given <- scored(reference = uniform, reference_label = "uniform")
  expect_null(standard$reference)
  expect_identical(given$reference$label, "uniform")
  expect_identical(given$axes$i, standard$axes$i)
  expect_identical(given$axes$p$gain, standard$axes$p$gain)
  exact <- expected_error(rep(1 / 3, 3), given$centre$shares, KAPPA, Inf)
  expect_equal(given$axes$r$reference, exact, tolerance = 1e-14)
  expect_false(is.null(given$own_mix$reference))
  expect_null(standard$own_mix$reference)
  expect_true(grepl("\"reference\":{\"label\":\"uniform\"", to_json(given), fixed = TRUE))
  expect_false(grepl("\"reference\":{", to_json(standard), fixed = TRUE))
  expect_identical(given$pi0$is_standard, FALSE)
  expect_true(any(grepl("\"uniform\"", given$flags) & grepl("not ava-metrics/2", given$flags)))
  row <- headline_row(given)
  expect_identical(row$reference_label, "uniform")
  expect_true("own_mix_reference" %in% names(row))
  expect_false("reference_label" %in% names(headline_row(standard)))
  expect_output(print(given), "R against the reference: uniform")

  d <- toy()
  c0 <- centre(d, PI0_TOY, "test")
  u <- reference(d, uniform, "uniform")
  curve <- realistic_gain(d, "summed", 7, c0, reference = u, design = quick(),
                           threads = THREADS)
  expect_identical(at(curve, Inf)$gain, given$axes$r$gain)
  expect_equal(curve$scales$reference[1], 1 - sum(c0$shares / 3), tolerance = 1e-15)
  spreads <- sensitivity(d, "summed", 7, c0, kappas = 30, reference = u, design = quick(),
                         threads = THREADS)
  expect_identical(spreads$kappa, 30)
  own <- own_mix(d, "summed", c0, reference = u)
  expect_equal(r_observed(list(own, own)), 1 - own$method / own$reference, tolerance = 1e-14)
  frame <- data.frame(method = own$method, centre = own$centre, best = own$best,
                      reference = own$reference)
  expect_identical(r_observed(frame), r_observed(list(own)))
  expect_error(r_observed(list(own, own_mix(d, "summed", c0))), "same reference")
  expect_error(realistic_gain(d, "summed", 7, c0, reference = uniform), "reference\\(\\)")

  results <- lapply(0:2, function(k) scored(split = k, reference = uniform,
                                            reference_label = "uniform"))
  fig <- method_figure("A", results, 0.25)
  expect_identical(fig$reference_labels, rep("uniform", 3))
  expect_true(grepl("R against the reference uniform", graphic(fig), fixed = TRUE))
  expect_error(method_figure("A", c(results[1:2], list(scored(split = 2))), 0.25),
               "same kind of reference")
})
