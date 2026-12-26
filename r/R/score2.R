# Version 2 of the metric set: scoring, pi0 and the realistic design. Every value is the
# engine's; the functions here check and shape arguments and results.

# A CSMF (pi0 or a reference) as its cause IDs and values: a numeric vector named by cause, or a
# named list of numbers.
mix_parts <- function(mix, what) {
  if (is.list(mix)) {
    mix <- unlist(mix)
  }
  ids <- names(mix)
  if (!is.numeric(mix) || is.null(ids) || anyNA(ids) || !all(nzchar(ids))) {
    refuse(what, " must be a numeric vector named by cause ID (or a named list of numbers)")
  }
  list(ids = ids, values = as.numeric(mix))
}

pi0_parts <- function(pi0) {
  mix_parts(pi0, "pi0")
}

new_thresholds <- function(fields) {
  structure(
    list(lower = as.numeric(unlist(fields$lower)), upper = as.numeric(unlist(fields$upper))),
    class = "ava_thresholds"
  )
}

# The thresholds' lower and upper values for the engine (NULL and NULL: the placeholders).
thresholds_parts <- function(thresholds) {
  if (is.null(thresholds)) {
    return(list(lower = NULL, upper = NULL))
  }
  if (!inherits(thresholds, "ava_thresholds")) {
    refuse("thresholds must be made by thresholds()")
  }
  unclass(thresholds)
}

#' Thresholds of the bands
#'
#' The thresholds that place each of version 2's axes (I, P, R) in a band. An axis is "none"
#' below `lower` or where its interval reaches 0, "good" from `upper`, and "some" between. Values
#' are rounded to three decimals before they are compared. The thresholds are settings recorded
#' with each result, and they are not part of the metric set's version. The defaults ([LOWER],
#' [UPPER]) are placeholders until AVA's first full benchmark.
#'
#' @param lower,upper Three numbers each, for I, P and R, with `lower` below `upper` on each axis.
#' @return A list of class `ava_thresholds` with `lower` and `upper`.
#' @examples
#' thresholds()
#' thresholds(lower = c(0.1, 0.1, 0.1), upper = c(0.5, 0.3, 0.3))
#' @seealso [score_v2()], [band()]
#' @export
thresholds <- function(lower = LOWER, upper = UPPER) {
  new_thresholds(engine(r_thresholds(as.numeric(lower), as.numeric(upper))))
}

#' @export
print.ava_thresholds <- function(x, ...) {
  cat("Thresholds of the bands (I, P, R)\n",
    "  none below: ", paste(format(x$lower), collapse = ", "), "\n",
    "  good from:  ", paste(format(x$upper), collapse = ", "), "\n",
    sep = ""
  )
  invisible(x)
}

new_centre <- function(ptr) {
  r <- tidy(engine(r_centre_record(ptr)))
  structure(
    list(
      label = r$label,
      checksum = r$checksum,
      causes = as.character(unlist(r$causes)),
      shares = as.numeric(unlist(r$shares)),
      dropped = r$dropped,
      raised = as.character(unlist(r$raised)),
      floor = r$floor,
      ptr = ptr
    ),
    class = "ava_centre"
  )
}

centre_ptr <- function(centre) {
  pointer(centre, "ava_centre", "centre must be made by centre()")
}

#' The expected CSMF of a setting, prepared for the test deaths
#'
#' Version 2's realistic design draws populations around pi0, the expected CSMF of the setting
#' for which the method is scored, such as WHO's estimates for the country. The caller gives pi0
#' over the method's cause list. pi0 is normalised over the list, and a cause with test deaths
#' whose fraction is then below the floor is raised to it. The causes with test deaths are kept,
#' and pi0 is normalised again over them. The fraction that was on causes without test deaths is
#' recorded as dropped.
#'
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param pi0 The expected CSMF: a numeric vector named by cause ID, with one value (0 or more)
#'   for every cause on the method's list, in any order. The values need not sum to 1.
#' @param label Where pi0 comes from (such as its source, round, year, setting and cause map),
#'   recorded with results. pi0's values are never recorded.
#' @param floor The floor for causes with test deaths ([FLOOR] for version 2).
#' @return A list of class `ava_centre` with `label`, `checksum` (of pi0 as given), `causes` (the
#'   causes with test deaths, by ID), `shares` (pi0 over them, summing to 1), `dropped` (the
#'   fraction that was on causes without test deaths), `raised` (the causes raised to the floor)
#'   and `floor`.
#' @examples
#' d <- encode(c("a", "b", "c"), truth = c("a", "a", "b", "c"), calls = c("a", "b", "b", "c"))
#' centre(d, c(a = 0.5, b = 0.3, c = 0.2), label = "made up")$shares
#' @seealso [score_v2()], [realistic_gain()]
#' @export
centre <- function(d, pi0, label = "", floor = FLOOR) {
  p <- pi0_parts(pi0)
  new_centre(engine(r_centre_new(
    deaths_ptr(d), p$ids, p$values, as.character(label), as.numeric(floor)
  )))
}

new_reference <- function(ptr) {
  r <- tidy(engine(r_reference_record(ptr)))
  structure(
    list(
      label = r$label,
      checksum = r$checksum,
      causes = as.character(unlist(r$causes)),
      shares = as.numeric(unlist(r$shares)),
      dropped = r$dropped,
      ptr = ptr
    ),
    class = "ava_reference"
  )
}

# A reference's pointer, or NULL for none.
reference_ptr <- function(reference) {
  if (is.null(reference)) {
    return(NULL)
  }
  pointer(reference, "ava_reference", "reference must be made by reference(), or NULL")
}

#' @rdname reference
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param values A fixed CSMF: a numeric vector named by cause ID, with one value (0 or more) for
#'   every cause on the method's list, in any order (see [centre()]).
#' @param label What the reference is, recorded with results. Its values are never recorded.
#' @export
reference <- function(d, values, label = "") {
  p <- mix_parts(values, "the reference")
  new_reference(engine(r_reference_new(deaths_ptr(d), p$ids, p$values, as.character(label))))
}

#' @export
print.ava_reference <- function(x, ...) {
  cat("A reference for R over ", length(x$causes), " causes with test deaths",
    if (nzchar(x$label)) paste0(" (", x$label, ")") else "", "\n",
    sep = ""
  )
  print(stats::setNames(x$shares, x$causes), ...)
  if (x$dropped > 0) {
    cat("  dropped (causes without test deaths): ", format(x$dropped, digits = 4), "\n", sep = "")
  }
  invisible(x)
}

#' @export
print.ava_centre <- function(x, ...) {
  cat("pi0 for ", length(x$causes), " causes with test deaths",
    if (nzchar(x$label)) paste0(" (", x$label, ")") else "", "\n",
    sep = ""
  )
  print(stats::setNames(x$shares, x$causes), ...)
  if (x$dropped > 0) {
    cat("  dropped (causes without test deaths): ", format(x$dropped, digits = 4), "\n", sep = "")
  }
  if (length(x$raised) > 0L) {
    cat("  raised to the floor ", x$floor, ": ", paste(x$raised, collapse = ", "), "\n", sep = "")
  }
  invisible(x)
}

# One scale of a record, with the whole population as Inf and no size as NA.
scale_entry <- function(s) {
  if (identical(s$m, "inf")) {
    s$m <- Inf
  }
  if (is.null(s$size)) {
    s$size <- NA_real_
  }
  s
}

new_result_v2 <- function(ptr) {
  record <- tidy(engine(r_result_v2_record(ptr)))
  version1 <- engine(r_result_v2_version1(ptr))
  curve <- engine(r_result_v2_curve(ptr))
  centre <- engine(r_result_v2_centre(ptr))
  reference <- engine(r_result_v2_reference(ptr))
  sensitivity <- engine(r_result_v2_sensitivity(ptr))
  axes <- record$axes
  if (!is.null(axes)) {
    axes$i$sca <- as.numeric(unlist(axes$i$sca))
    axes$p <- scale_entry(axes$p)
    axes$r <- scale_entry(axes$r)
    axes$bands <- as.character(unlist(axes$bands))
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
      parts = as.character(unlist(record$parts)),
      flags = as.character(unlist(record$flags)),
      thresholds = new_thresholds(record$thresholds),
      pi0 = record$pi0,
      centre = if (is.null(centre)) NULL else new_centre(centre),
      kappa = record$pi0$kappa,
      reference = if (is.null(reference)) NULL else new_reference(reference),
      axes = axes,
      axes_values = if (is.null(axes)) NULL else c(I = axes$i$value, P = axes$p$gain,
                                                    R = axes$r$gain),
      realistic_curve = if (is.null(curve)) NULL else new_curve(curve),
      sensitivity = if (is.null(sensitivity)) NULL else as.data.frame(sensitivity),
      own_mix = record$own_mix,
      version1 = if (is.null(version1)) NULL else new_result(version1),
      ptr = ptr
    ),
    class = "ava_result_v2"
  )
}

result_v2_ptr <- function(result) {
  pointer(result, "ava_result_v2", "a result made by score_v2() is needed")
}

#' Score a method by version 2
#'
#' Scores one method on one test split by version 2 of AVA's metric set, `ava-metrics/2`, which
#' has three axes and a summary and contains version 1 whole.
#'
#' - I, individual accuracy: the mean of SCA_1 to SCA_3 against the uniform standard.
#' - P, population accuracy at any CSMF: version 1's joint gain at the whole population, JG(Inf).
#' - R, population accuracy at realistic CSMFs: the CSMF gain over populations whose CSMFs are
#'   drawn around `pi0` with the concentration `kappa`. A larger `kappa` keeps their CSMFs closer
#'   to `pi0`. R's reference is the best CSMF that can be chosen knowing only `pi0` and `kappa`,
#'   so R measures what the information about the deaths adds to knowing the setting.
#' - S, the summary: the geometric mean of I, P and R, with each set to 0 when it is 0 or below.
#'
#' A fixed CSMF given as `reference` can replace R's reference answer. R then says whether the
#' method beats that CSMF on the same populations. Such scores are flagged, and they are not
#' `ava-metrics/2` scores.
#'
#' Each axis is placed in a band ("none", "some" or "good"), and the bands give a profile (such
#' as "G-S-N") and a grade from 1 to 5. Over several splits, [summarise_results()] gives the
#' means with their intervals, and the bands that follow from them.
#'
#' @inheritParams score
#' @param pi0 The expected CSMF of the setting: a numeric vector named by cause ID, with one value
#'   for every cause on the method's list (see [centre()]). Every part except `"version1"` needs
#'   it.
#' @param pi0_label Where pi0 comes from, recorded with the result. pi0's values are never
#'   recorded.
#' @param kappa The concentration of the realistic populations ([KAPPA] for version 2).
#' @param sensitivity The other values of kappa at which R is also reported ([SENSITIVITY] for
#'   version 2).
#' @param floor The floor of pi0 for causes with test deaths ([FLOOR] for version 2).
#' @param reference A fixed CSMF to replace R's reference answer, such as the uniform CSMF, an
#'   earlier survey's CSMF or the CSMF of the training deaths: a numeric vector named by cause
#'   ID, with one value for every cause on the method's list (see [reference()]). `NULL` gives
#'   version 2's R.
#' @param reference_label What the reference is, recorded with the result. Its values are never
#'   recorded.
#' @param parts What to compute, by name (from [PARTS]): `"version1"` (version 1's result),
#'   `"legacy"` (the legacy metrics, inside version 1's result), `"axes"`, `"realistic_curve"`,
#'   `"sensitivity"` and `"own_mix"`. `NULL` gives [DEFAULT_PARTS]. A part's values are the same
#'   whatever else is chosen.
#' @param thresholds The thresholds of the bands, from [thresholds()]. `NULL` gives the
#'   placeholder defaults.
#' @return A list of class `ava_result_v2`:
#'   \describe{
#'     \item{`axes`}{(part `"axes"`) `i`, a list of `value` and `sca`; `p` and `r`, each the
#'       entry of its curve at the whole population (`gain`, `se`, `draws`, `short_of_target`,
#'       `error`, `reference` and the rest); and `s`, `bands`, `profile` and `grade`. The field
#'       `axes_values` holds I, P and R. `short_of_target` is `TRUE` when the draws stopped at
#'       the design's cap (`max_draws`, or `joint_max_draws` for a joint method) with `se` still
#'       above `se_target`. The result is then flagged, and a higher cap gives a more precise
#'       value;}
#'     \item{`realistic_curve`}{(part `"realistic_curve"`) the realistic joint-gain curve
#'       JG_R(m), as [realistic_gain()] returns it;}
#'     \item{`sensitivity`}{(part `"sensitivity"`) a data frame of R at each value of kappa in
#'       `sensitivity`, with the columns of [sensitivity()];}
#'     \item{`own_mix`}{(part `"own_mix"`) the errors against the test deaths' own CSMF, as
#'       [own_mix()] returns them;}
#'     \item{`version1`}{(part `"version1"`) version 1's result, as [score()] returns it;}
#'     \item{`centre`, `pi0`, `kappa`}{pi0 as the design used it, its record, and the
#'       concentration;}
#'     \item{`reference`}{the reference against which R is measured, as [reference()] returns it
#'       (`NULL` for version 2's R);}
#'     \item{`flags`, `parts`, `thresholds`}{warnings, the parts computed and the thresholds;}
#'     \item{`method`, `rule`, `seed`, `split`, `design`, `checksum`, `deaths`, `causes`,
#'       `causes_in_play`, `metric_set`, `package`, `package_version`}{as in [score()].}
#'   }
#'   [to_json()] writes the result as JSON, and [headline_row()] and [rows_to_csv_v2()] make
#'   table rows.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' pi0 <- c(stroke = 0.3, malaria = 0.5, injury = 0.2)
#' result <- score_v2(d, rule = "counted", seed = 20261212, method = "my method",
#'                    design = design(max_draws = 4000), pi0 = pi0, pi0_label = "made up",
#'                    threads = 2)
#' result$axes_values
#' result$axes$profile
#' @seealso [summarise_results()], [graphic()]
#' @export
score_v2 <- function(d, rule, seed, method = "", design = NULL, pi0 = NULL, pi0_label = "",
                     kappa = KAPPA, sensitivity = SENSITIVITY, floor = FLOOR, reference = NULL,
                     reference_label = "", split = 0, csmf_of = NULL, parts = NULL,
                     thresholds = NULL, threads = NULL) {
  ptr <- deaths_ptr(d)
  fields <- design_fields(design)
  p <- if (is.null(pi0)) list(ids = NULL, values = NULL) else pi0_parts(pi0)
  q <- if (is.null(reference)) {
    list(ids = NULL, values = NULL)
  } else {
    mix_parts(reference, "the reference")
  }
  th <- thresholds_parts(thresholds)
  if (!is.null(parts)) {
    parts <- as.character(parts)
  }
  result <- with_method(csmf_of, function(joint) {
    engine(r_score_v2(
      ptr, rule, as.numeric(seed), as.character(method), fields, p$ids, p$values,
      as.character(pi0_label), as.numeric(kappa), as.numeric(sensitivity), as.numeric(floor),
      q$ids, q$values, as.character(reference_label), as.numeric(split), joint, parts,
      optional_numbers(th$lower), optional_numbers(th$upper), optional_number(threads)
    ))
  })
  new_result_v2(result)
}

# Numbers, or NULL.
optional_numbers <- function(x) {
  if (is.null(x)) NULL else as.numeric(x)
}

#' @export
print.ava_result_v2 <- function(x, ...) {
  cat(
    "Scores of ", if (nzchar(x$method)) x$method else "a method", " (", x$metric_set, ", rule \"",
    x$rule, "\", split ", x$split, ", ", x$deaths, " deaths, ", x$causes_in_play, " of ",
    x$causes, " causes with deaths)\n",
    sep = ""
  )
  if (!is.null(x$axes)) {
    v <- x$axes_values
    cat("  I ", format(v[["I"]], digits = 4), ", P ", format(v[["P"]], digits = 4), ", R ",
      format(v[["R"]], digits = 4), "; S ", format(x$axes$s, digits = 4), "; profile ",
      x$axes$profile, ", grade ", x$axes$grade, "\n",
      sep = ""
    )
  }
  if (!is.null(x$reference)) {
    cat("  R against the reference: ", x$reference$label, "\n", sep = "")
  }
  cat("  parts: ", paste(x$parts, collapse = ", "), "\n", sep = "")
  for (flag in x$flags) {
    cat("  flag: ", flag, "\n", sep = "")
  }
  invisible(x)
}

#' @rdname headline_row
#' @export
rows_to_csv_v2 <- function(results) {
  if (inherits(results, "ava_result_v2")) {
    results <- list(results)
  }
  engine(r_rows_to_csv_v2(lapply(results, result_v2_ptr)))
}

#' The realistic design
#'
#' Version 2's population accuracy at realistic CSMFs, R, and the functions that go with it.
#'
#' - `realistic_gain()`: the realistic joint-gain curve JG_R(m) at each scale of the design. The
#'   populations' CSMFs are drawn from a Dirichlet distribution around pi0 with the concentration
#'   `kappa`. The reference is the best answer that uses no information about the deaths, whose
#'   expected error for these populations is computed exactly, or a fixed CSMF given as
#'   `reference`. JG_R(1) is SCA_1 against pi0, and JG_R(Inf) is R.
#' - `sensitivity()`: R at other values of kappa, for the whole population only.
#' - `own_mix()`: the total variation distances from the test deaths' own CSMF to the method's
#'   CSMF, to pi0, to the best answer that uses no information about the deaths, and to a given
#'   reference. They describe a real population only where the test split is one, such as a site
#'   or region left out.
#' - `r_observed()`: R at real CSMFs, over test splits that are real populations. It is
#'   1 - sum(method) / sum(best), where the sums are over the units' errors against their own
#'   CSMFs. `sum(reference)` takes the place of `sum(best)` when the units carry a given
#'   reference's errors.
#' - `best_constant_exact()`: the best answer that uses no information about the deaths, at m
#'   deaths, and its expected error.
#' - `expected_error()`: the expected error of any fixed answer.
#'
#' @inheritParams joint_gain
#' @param centre For `realistic_gain()`, `sensitivity()` and `own_mix()`, pi0 as prepared by
#'   [centre()]. For `best_constant_exact()` and `expected_error()`, pi0's values over the causes
#'   with test deaths, summing to 1.
#' @param kappa The concentration ([KAPPA] for version 2).
#' @param kappas The values of the concentration ([SENSITIVITY] for version 2).
#' @param reference A fixed CSMF prepared by [reference()], to replace the reference answer.
#'   `NULL` gives version 2's R. R measured against a fixed CSMF is not an `ava-metrics/2` score.
#' @param units The errors of each unit against its own CSMF: a data frame with columns `method`,
#'   `centre` and `best` (and `reference`, when every unit has one), or a list of results of
#'   `own_mix()`.
#' @param answer A fixed answer: one value per cause with test deaths.
#' @param m The number of deaths (`Inf` for the whole population).
#' @return `realistic_gain()` returns a curve, as [joint_gain()] does. `sensitivity()` returns a
#'   data frame with one row per value of kappa and the columns `kappa`, `gain` (R), `se`,
#'   `draws`, `short_of_target` (`TRUE` when the draws stopped at the design's cap with `se` above
#'   `se_target`), `error` and `reference`. `own_mix()` returns a list of `method`, `centre`,
#'   `best` and, with a reference, `reference`, each from 0 to 1. `r_observed()` and
#'   `expected_error()` return a number, and `best_constant_exact()` a list of `answer` and
#'   `error`.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' pi0 <- centre(d, c(stroke = 0.3, malaria = 0.5, injury = 0.2), label = "made up")
#' few <- design(max_draws = 4000)
#' realistic_gain(d, "counted", seed = 1, centre = pi0, design = few, threads = 2)$scales
#' sensitivity(d, "counted", seed = 1, centre = pi0, design = few, threads = 2)
#' own_mix(d, "counted", pi0)
#' best_constant_exact(pi0$shares, kappa = KAPPA, m = 10)
#' @name realistic
NULL

#' @rdname realistic
#' @export
realistic_gain <- function(d, rule, seed, centre, kappa = KAPPA, reference = NULL,
                            design = NULL, split = 0, csmf_of = NULL, threads = NULL) {
  ptr <- deaths_ptr(d)
  c_ptr <- centre_ptr(centre)
  q_ptr <- reference_ptr(reference)
  fields <- design_fields(design)
  curve <- with_method(csmf_of, function(method) {
    engine(r_realistic_gain(
      ptr, rule, as.numeric(seed), c_ptr, as.numeric(kappa), q_ptr, fields, as.numeric(split),
      method, optional_number(threads)
    ))
  })
  new_curve(curve)
}

#' @rdname realistic
#' @export
sensitivity <- function(d, rule, seed, centre, kappas = SENSITIVITY, reference = NULL,
                        design = NULL, split = 0, csmf_of = NULL, threads = NULL) {
  ptr <- deaths_ptr(d)
  c_ptr <- centre_ptr(centre)
  q_ptr <- reference_ptr(reference)
  fields <- design_fields(design)
  out <- with_method(csmf_of, function(method) {
    engine(r_sensitivity(
      ptr, rule, as.numeric(seed), c_ptr, as.numeric(kappas), q_ptr, fields, as.numeric(split),
      method, optional_number(threads)
    ))
  })
  as.data.frame(out)
}

#' @rdname realistic
#' @export
own_mix <- function(d, rule, centre, kappa = KAPPA, reference = NULL, csmf_of = NULL) {
  ptr <- deaths_ptr(d)
  c_ptr <- centre_ptr(centre)
  q_ptr <- reference_ptr(reference)
  tidy(with_method(csmf_of, function(method) {
    engine(r_own_mix(ptr, rule, c_ptr, as.numeric(kappa), q_ptr, method))
  }))
}

#' @rdname realistic
#' @export
r_observed <- function(units) {
  if (!is.data.frame(units)) {
    if (!is.list(units)) {
      refuse("units must be a data frame, or a list of results of own_mix()")
    }
    column <- function(name) {
      vapply(units, function(u) {
        x <- u[[name]]
        if (is.null(x)) NA_real_ else as.numeric(x)
      }, numeric(1))
    }
    units <- list(
      method = column("method"), centre = column("centre"), best = column("best"),
      reference = column("reference")
    )
  }
  given <- units$reference
  if (!is.null(given) && all(is.na(given))) {
    given <- NULL
  }
  engine(r_r_observed(
    as.numeric(units$method), as.numeric(units$centre), as.numeric(units$best),
    optional_numbers(given)
  ))
}

#' @rdname realistic
#' @export
best_constant_exact <- function(centre, kappa, m) {
  tidy(engine(r_best_constant_exact(as.numeric(centre), as.numeric(kappa), as.numeric(m))))
}

#' @rdname realistic
#' @export
expected_error <- function(answer, centre, kappa, m) {
  engine(r_expected_error(
    as.numeric(answer), as.numeric(centre), as.numeric(kappa), as.numeric(m)
  ))
}
