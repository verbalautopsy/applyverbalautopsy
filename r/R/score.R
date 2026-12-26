# Runs an engine call that may call the user's method (`csmf_of`).
#
# The engine calls `method(positions)` and expects `list(value = <CSMF>)`, or
# `list(error = <message>)` when the method fails. The condition the method raised is kept here
# and raised again once the engine has stopped, so the caller sees the method's own error. When
# the method is interrupted (Escape or Ctrl-C while it runs), it answers `list(interrupt = TRUE)`:
# the engine stops as it does when interrupted between batches, and engine() raises R's interrupt.
with_method <- function(csmf_of, run) {
  if (is.null(csmf_of)) {
    return(run(NULL))
  }
  csmf_of <- match.fun(csmf_of)
  raised <- NULL
  method <- function(positions) {
    tryCatch(
      list(value = as.numeric(csmf_of(positions))),
      interrupt = function(e) list(interrupt = TRUE),
      error = function(e) {
        raised <<- e
        list(error = conditionMessage(e))
      }
    )
  }
  tryCatch(
    run(method),
    error = function(e) stop(if (is.null(raised)) e else raised)
  )
}

new_curve <- function(ptr) {
  f <- engine(r_curve_fields(ptr))
  size <- f$size
  size[is.nan(size)] <- NA_real_
  structure(
    list(
      rule = f$rule,
      scales = data.frame(
        m = f$m, gain = f$gain, se = f$se, draws = f$draws,
        short_of_target = f$short_of_target, error = f$error, reference = f$reference,
        exact = f$exact, size = size
      ),
      mean = f$mean,
      min = f$min,
      argmin = f$argmin,
      ptr = ptr
    ),
    class = "ava_curve"
  )
}

curve_ptr <- function(curve) {
  pointer(curve, "ava_curve", "a curve made by joint_gain() or score() is needed")
}

#' Joint gain
#'
#' The joint-gain curve of a method under its declared CSMF rule, JG(m) at each scale of the
#' design. JG(m) is the gain in the CSMF of m deaths: 1 minus the ratio of the method's expected
#' error for m deaths to the expected error of the best answer that uses no information about the
#' deaths. The error is the total variation distance between the method's CSMF and the true CSMF
#' of those deaths, and the expectation is over populations whose CSMFs are all equally likely.
#'
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param rule How the method forms its CSMF: `"counted"` counts each death's top cause,
#'   `"summed"` takes the mean of the deaths' probabilities, and `"joint"` runs the method on each
#'   set of deaths.
#' @param seed The seed of the simulation, a whole number. Methods scored with the same seed and
#'   split see the same simulated populations.
#' @param design The design, from [design()]. `NULL` gives version 1's.
#' @param split The number of the test split, when a study has several. Each split has its own
#'   simulated populations.
#' @param csmf_of For the rule `"joint"`, a function that takes the positions of a set of deaths
#'   in `d` (counted from 1, with repeats) and returns the method's CSMF for them: one fraction
#'   per cause on the list, optionally followed by a fraction for no cause.
#' @param threads How many threads simulate the populations: `NULL` or 0 for every core, 1 for
#'   R's own thread alone, or a whole number n for n threads started for this call. Results do
#'   not depend on it. A joint method's `csmf_of` always runs on R's own thread. The examples use
#'   two threads, the most that CRAN's checks allow.
#' @return A list of class `ava_curve`:
#'   \describe{
#'     \item{`rule`}{the rule;}
#'     \item{`scales`}{a data frame with one row per scale: `m` (the scale), `gain` (JG(m)),
#'       `se` (its Monte Carlo standard error), `draws` (the number of simulated populations),
#'       `short_of_target` (`TRUE` when the draws stopped at the design's cap with `se` still
#'       above `se_target`), `error` and `reference` (the expected errors of the method and of
#'       the reference answer), `exact` (whether the scale needed no simulation) and `size` (the
#'       size of the whole population, for a joint method);}
#'     \item{`mean`, `min`, `argmin`}{the mean joint gain over the scales, the lowest joint
#'       gain, and the scale at which it occurs.}
#'   }
#'   The cap is `max_draws`, or `joint_max_draws` for a joint method; raise it for a more precise
#'   value. [at()] gives one scale with the method's error in each draw.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' curve <- joint_gain(d, rule = "counted", seed = 1, design = design(max_draws = 4000),
#'                      threads = 2)
#' curve$scales[, c("m", "gain", "se")]
#' at(curve, 1)$gain
#' @seealso [score()]
#' @export
joint_gain <- function(d, rule, seed, design = NULL, split = 0, csmf_of = NULL,
                        threads = NULL) {
  ptr <- deaths_ptr(d)
  fields <- design_fields(design)
  curve <- with_method(csmf_of, function(method) {
    engine(r_joint_gain(
      ptr, rule, as.numeric(seed), fields, as.numeric(split), method, optional_number(threads)
    ))
  })
  new_curve(curve)
}

#' One scale of a joint-gain curve
#'
#' @param curve A curve, from [joint_gain()] or the `curve` of a result of [score()].
#' @param m The scale, in deaths (`Inf` for the whole population).
#' @return A list with the scale's row of `curve$scales` (`m`, `gain`, `se`, `draws`,
#'   `short_of_target`, `error`, `reference`, `exact`, `size`) and `errors`, the method's error in
#'   each simulated population (`NULL` when the scale is exact).
#' @examples
#' d <- encode(c("a", "b"), truth = c("a", "a", "b", "b"), calls = c("a", "b", "b", "b"))
#' curve <- joint_gain(d, "counted", seed = 1, design = design(max_draws = 4000), threads = 2)
#' at(curve, Inf)$gain
#' @export
at <- function(curve, m) {
  ptr <- curve_ptr(curve)
  errors <- engine(r_curve_errors(ptr, as.numeric(m)))
  row <- curve$scales[curve$scales$m == m, , drop = FALSE]
  c(as.list(row[1, ]), list(errors = errors))
}

#' @export
print.ava_curve <- function(x, ...) {
  cat("Joint gain, rule \"", x$rule, "\": mean ", format(x$mean, digits = 4), ", lowest ",
    format(x$min, digits = 4), " at m = ", x$argmin, "\n",
    sep = ""
  )
  print(x$scales, row.names = FALSE, ...)
  invisible(x)
}

new_result <- function(ptr) {
  record <- tidy(engine(r_result_record(ptr)))
  legacy <- record$legacy
  if (length(legacy) == 0L) {
    legacy <- NULL
  } else {
    draws <- engine(r_result_draws(ptr))
    if (!is.null(draws)) {
      legacy$csmf_accuracy_draws <- draws
    }
  }
  structure(
    list(
      metric_set = record$metric_set,
      package = record$package,
      package_version = record$package_version,
      method = record$method,
      rule = record$rule,
      seed = record$seed,
      split = record$split,
      design = design_from_record(record$design),
      checksum = record$data_checksum,
      causes = record$causes,
      causes_in_play = record$causes_in_play,
      deaths = record$deaths,
      deaths_by_cause = unlist(record$deaths_by_cause),
      flags = as.character(unlist(record$flags)),
      headline = record$headline,
      curve = new_curve(engine(r_result_curve(ptr))),
      indeterminate = record$indeterminate,
      diagnostics = record$diagnostics,
      legacy = legacy,
      ptr = ptr
    ),
    class = "ava_result"
  )
}

result_ptr <- function(result) {
  pointer(result, "ava_result", "a result made by score() is needed")
}

#' Score a method
#'
#' Scores one method on one test split by version 1 of AVA's metric set.
#'
#' @inheritParams joint_gain
#' @param method The method's name, recorded with the result.
#' @param legacy Whether to compute the legacy metrics (mean CCC, CSMF accuracy and Flaxman et
#'   al.'s chance-corrected CSMF accuracy, as published).
#' @return A list of class `ava_result`:
#'   \describe{
#'     \item{`headline`}{the main scores: `jg_mean` (the mean joint gain, by which methods are
#'       ranked), `jg_min` and `jg_min_at` (the lowest joint gain and its scale, `"inf"` for the
#'       whole population), `sca1`, `sca2`, `sca3` (the standardised chance-corrected accuracy of
#'       the top 1, 2 and 3 causes), `rr3` (rank-weighted credit), `information_gain`, and
#'       `handicap` (the gain given up to causes with no test deaths). A score that is not
#'       defined is `NaN`;}
#'     \item{`flags`}{warnings to read with the scores, including the scales whose draws stopped
#'       at the design's cap before reaching its precision target;}
#'     \item{`curve`}{the joint-gain curve, as [joint_gain()] returns it;}
#'     \item{`indeterminate`}{the proportion of deaths left without a cause, measured three
#'       ways;}
#'     \item{`diagnostics`}{the division of errors into quantity and allocation, the method's
#'       home composition (the CSMF at which its errors cancel), the handicap at each scale, and
#'       other diagnostics;}
#'     \item{`legacy`}{the legacy metrics, for comparison with published results (`NULL` without
#'       them);}
#'     \item{`method`, `rule`, `seed`, `split`, `design`}{what was asked for;}
#'     \item{`checksum`, `deaths`, `causes`, `causes_in_play`, `deaths_by_cause`}{a description of
#'       the data;}
#'     \item{`metric_set`, `package`, `package_version`}{what made the result.}
#'   }
#'   [to_json()] writes the result as JSON, and [headline_row()] and [rows_to_csv()] make table
#'   rows.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' result <- score(d, rule = "counted", seed = 20261212, method = "my method",
#'                 design = design(max_draws = 4000), threads = 2)
#' result$headline$jg_mean
#' result$headline$sca1
#' result$flags
#' @export
score <- function(d, rule, seed, method = "", design = NULL, split = 0, csmf_of = NULL,
                  legacy = TRUE, threads = NULL) {
  ptr <- deaths_ptr(d)
  fields <- design_fields(design)
  result <- with_method(csmf_of, function(joint) {
    engine(r_score(
      ptr, rule, as.numeric(seed), as.character(method), fields, as.numeric(split), joint,
      isTRUE(legacy), optional_number(threads)
    ))
  })
  new_result(result)
}

#' @export
print.ava_result <- function(x, ...) {
  h <- x$headline
  cat(
    "Scores of ", if (nzchar(x$method)) x$method else "a method", " (", x$metric_set, ", rule \"",
    x$rule, "\", split ", x$split, ", ", x$deaths, " deaths, ", x$causes_in_play, " of ",
    x$causes, " causes with deaths)\n",
    "  joint gain: mean ", format(h$jg_mean, digits = 4), ", lowest ",
    format(h$jg_min, digits = 4), " at m = ", h$jg_min_at, "\n",
    "  SCA 1, 2, 3: ", paste(format(c(h$sca1, h$sca2, h$sca3), digits = 4), collapse = ", "),
    "; RR3 ", format(h$rr3, digits = 4),
    "; information gain ", format(h$information_gain, digits = 4), "\n",
    sep = ""
  )
  for (flag in x$flags) {
    cat("  flag: ", flag, "\n", sep = "")
  }
  invisible(x)
}

#' Write a result as JSON
#'
#' Writes everything in a result except the values for each draw, including the design, the seed
#' and the checksum of the data. This is the record to keep. A value that is not a number is
#' written as `null`. A result of [score_v2()] holds version 1's record, when that part was
#' chosen, under the key `"ava-metrics/1"`. It also holds pi0's label and checksum, but never its
#' values.
#'
#' @param result A result of [score()] or [score_v2()].
#' @param indent Spaces of indentation; `NULL` writes one line.
#' @return A string.
#' @examples
#' d <- encode(c("a", "b"), truth = c("a", "a", "b", "b"), calls = c("a", "b", "b", "b"))
#' result <- score(d, "counted", seed = 1, design = design(max_draws = 4000), threads = 2)
#' substr(to_json(result), 1, 60)
#' @export
to_json <- function(result, indent = NULL) {
  if (inherits(result, "ava_result_v2")) {
    return(engine(r_result_v2_json(result_v2_ptr(result), optional_number(indent))))
  }
  engine(r_result_json(result_ptr(result), optional_number(indent)))
}

#' Table rows from results
#'
#' `headline_row()` gives one result as a flat row: the method, rule, split and seed, the scores
#' in `headline`, the joint gain at each scale, the sizes, the metric set and the checksum.
#'
#' For a result of [score_v2()], the row holds version 2's parts first, then version 1's row.
#' Version 2's columns are:
#'
#' - I, P, R and S, the bands, the profile and the grade;
#' - the standard errors and draws of P and R, and whether their draws stopped at the cap short
#'   of the precision target (`P_short_of_target` and `R_short_of_target`, `TRUE` or `FALSE`);
#' - the errors against the test deaths' own CSMF (the part `"own_mix"`), in points (TVD x 100);
#' - R at each value of kappa in the sensitivity analysis;
#' - the realistic curve;
#' - pi0's label and checksum, and the thresholds.
#'
#' `rows_to_csv()` and `rows_to_csv_v2()` write the rows of several results as CSV text.
#'
#' @param result A result of [score()] or [score_v2()].
#' @param results A list of results (of [score()] for `rows_to_csv()`, of [score_v2()] for
#'   `rows_to_csv_v2()`).
#' @return `headline_row()` returns a named list, in which a missing value is `NULL` and the
#'   scale of the whole population is `"inf"`. `rows_to_csv()` and `rows_to_csv_v2()` return a
#'   string with the columns of the first result, in which a value that is not a number is left
#'   empty.
#' @examples
#' d <- encode(c("a", "b"), truth = c("a", "a", "b", "b"), calls = c("a", "b", "b", "b"))
#' result <- score(d, "counted", seed = 1, method = "toy", design = design(max_draws = 4000),
#'                 threads = 2)
#' names(headline_row(result))
#' read.csv(text = rows_to_csv(list(result)))[, 1:6]
#' @export
headline_row <- function(result) {
  row <- if (inherits(result, "ava_result_v2")) {
    engine(r_result_v2_row(result_v2_ptr(result)))
  } else {
    engine(r_result_row(result_ptr(result)))
  }
  stats::setNames(row$values, row$names)
}

#' @rdname headline_row
#' @export
rows_to_csv <- function(results) {
  if (inherits(results, "ava_result")) {
    results <- list(results)
  }
  engine(r_rows_to_csv(lapply(results, result_ptr)))
}
