# Version 2 of the metric set: the axes, their bands, summaries over splits, comparisons and the
# graphic. Every value is the engine's; the functions here check and shape arguments and results.

# Rows of (I, P, R): a matrix or data frame with three columns, or one vector of three.
axes_rows <- function(x, what) {
  if (is.data.frame(x)) {
    x <- as.matrix(x)
  }
  if (!is.numeric(x)) {
    refuse(what, " must be numeric: three values (I, P, R), or a matrix with three columns")
  }
  if (!is.matrix(x)) {
    x <- matrix(x, nrow = 1L)
  }
  if (ncol(x) != 3L) {
    refuse(what, " must have three columns: I, P and R")
  }
  x
}

axis_summary <- function(a) {
  out <- list(value = a$value, interval = a$interval, band = a$band)
  # Only a summary of whole results knows the splits' Monte Carlo precision.
  if (!is.null(a$monte_carlo)) {
    out$monte_carlo <- a$monte_carlo
  }
  out
}

new_summary <- function(ptr) {
  r <- tidy(engine(r_summary_record(ptr)))
  i <- axis_summary(r$i)
  p <- axis_summary(r$p)
  rr <- axis_summary(r$r)
  structure(
    list(
      units = r$units,
      i = i,
      p = p,
      r = rr,
      values = c(I = i$value, P = p$value, R = rr$value),
      s = r$s,
      s_interval = r$s_interval,
      bands = c(i$band, p$band, rr$band),
      profile = r$profile,
      grade = r$grade,
      thresholds = new_thresholds(r$thresholds),
      flags = as.character(unlist(r$flags)),
      ptr = ptr
    ),
    class = "ava_summary"
  )
}

summary_ptr <- function(x) {
  pointer(x, "ava_summary", "a summary made by summarise() or summarise_results() is needed")
}

#' @export
print.ava_summary <- function(x, ...) {
  line <- function(name, a) {
    interval <- if (is.null(a$interval)) "" else {
      paste0(" (", format(a$interval$lo, digits = 3), " to ", format(a$interval$hi, digits = 3),
             ")")
    }
    cat("  ", name, " ", format(a$value, digits = 4), interval, ", ", a$band, "\n", sep = "")
  }
  cat("Three axes over ", x$units, " split", if (x$units == 1L) "" else "s", "\n", sep = "")
  line("I", x$i)
  line("P", x$p)
  line("R", x$r)
  cat("  S ", format(x$s, digits = 4), "; profile ", x$profile, ", grade ", x$grade, "\n",
      sep = "")
  for (flag in x$flags) {
    cat("  flag: ", flag, "\n", sep = "")
  }
  invisible(x)
}

#' The axes' summary, bands, profile and grade
#'
#' - `summary_gain()`: S, the geometric mean of I, P and R, with each set to 0 when it is 0 or
#'   below. S is therefore 0 when any axis is 0 or below.
#' - `round3()`: numbers rounded to three decimals, with ties rounded to the even digit. This is
#'   the precision of the report. Bands compare these rounded values, so a band always agrees with
#'   the number shown.
#' - `band()`: the band of one axis, given thresholds `a` < `b`. It is "none" if the rounded lower
#'   end of the axis's interval is 0 or below, or if its rounded value is below `a`. It is "good"
#'   if its value is `b` or above, and "some" otherwise.
#' - `profile()`: the initials of the bands in the order I, P, R, such as "G-S-N".
#' - `grade()`: the grade, 5 when all three axes are "good", 4 when two are "good" and the third
#'   is "some", and 3 for any other result with no "none". It is 2 when one axis is "none", and 1
#'   when two or three are.
#'
#' @param i,p,r The axes I, P and R (vectors of the same length).
#' @param x Numbers.
#' @param value An axis's value.
#' @param lower_end The lower end of its interval, or `NULL` or `NA` when there is none.
#' @param a,b The thresholds, `a` below `b`.
#' @param bands Three bands, for I, P and R, each "none", "some" or "good".
#' @return `summary_gain()` and `round3()` return numbers, `band()` and `profile()` a string, and
#'   `grade()` a whole number from 1 to 5.
#' @examples
#' summary_gain(0.8, 0.4, 0.2)
#' round3(0.12345)
#' band(0.30, NULL, a = 0.05, b = 0.25)
#' band(0.30, -0.01, a = 0.05, b = 0.25)
#' profile(c("good", "some", "none"))
#' grade(c("good", "good", "some"))
#' @seealso [score_v2()], [summarise()]
#' @name axes
NULL

#' @rdname axes
#' @export
summary_gain <- function(i, p, r) {
  engine(r_summary_gain(as.numeric(i), as.numeric(p), as.numeric(r)))
}

#' @rdname axes
#' @export
round3 <- function(x) {
  engine(r_round3(as.numeric(x)))
}

#' @rdname axes
#' @export
band <- function(value, lower_end, a, b) {
  engine(r_band(as.numeric(value), optional_numbers(lower_end), as.numeric(a), as.numeric(b)))
}

#' @rdname axes
#' @export
profile <- function(bands) {
  engine(r_profile(as.character(bands)))
}

#' @rdname axes
#' @export
grade <- function(bands) {
  engine(r_grade(as.character(bands)))
}

#' Version 2's axes over splits and sites
#'
#' - `summarise()`: I, P and R over test splits. Each is the mean of its values in the splits,
#'   with Nadeau and Bengio's corrected resampled t interval for splits that each hold out
#'   `test_fraction` of the deaths. S is computed from the means, with an interval floored at 0
#'   and capped at 1. The bands come from the means and the lower ends of the intervals, and the
#'   profile and grade from the bands. With one split there is no interval, and the summary is
#'   flagged.
#' - `summarise_results()`: the same, from results of [score_v2()], one per split, each with the
#'   part `"axes"`.
#' - `transport()`: each site's I, P, R, S, profile and grade, and the worst site by S and by
#'   each axis.
#' - `paired_axes()`: the differences of method A minus method B on I, P, R and S over the same
#'   splits, with corrected intervals.
#' - `beats_at_zero()`: whether method A is placed above method B when both have S = 0. A is
#'   placed above B if it has a higher grade, or if it has the same grade, no axis lower, and one
#'   axis higher by more than `margin`.
#' - `display_order()`: the order in which to display a ranking of methods. Methods are ordered
#'   by S, highest first. Those with S = 0 come after the rest, ordered among themselves by
#'   `beats_at_zero()` and otherwise in the order given.
#'
#' @param splits The axes of each split: a matrix or data frame with three columns (I, P and R)
#'   and one row per split, or three numbers for one split.
#' @param results A list of results of [score_v2()], one per split.
#' @param test_fraction The proportion of a study's deaths in each test split, between 0 and 1.
#' @param level The level of the intervals.
#' @param thresholds The thresholds of the bands, from [thresholds()]. `NULL` gives the
#'   placeholder defaults.
#' @param sites The axes of each site: a matrix with three columns (I, P, R), one row per site and
#'   the sites' names as row names, or a named list with three numbers for each site.
#' @param a,b For `paired_axes()`, matrices of the two methods' axes, with one row per split in
#'   the same order. For `beats_at_zero()`, two summaries.
#' @param margin How much higher one axis must be ([TIE_MARGIN]).
#' @param methods A list of summaries.
#' @return `summarise()` and `summarise_results()` return a list of class `ava_summary` with
#'   `units` (the number of splits), `i`, `p` and `r` (each a list of `value`, `interval`, `band`
#'   and, from `summarise_results()`, `monte_carlo`), `values`, `s`, `s_interval`, `bands`,
#'   `profile`, `grade`, `thresholds` and `flags`.
#'
#'   `monte_carlo` says how precise the splits' values are. Its `short_of_target` is the number of
#'   splits whose draws stopped at the design's cap with the standard error still above its
#'   target, in which case the summary is flagged. Its `se_max` is the largest Monte Carlo
#'   standard error, and `draws_max` the most draws behind one split's value. I is computed
#'   exactly, so for I these are 0.
#'
#'   `transport()` returns a list of `sites`, a data frame, and `worst`, the worst site by S and
#'   by each axis. `paired_axes()` returns a list of `i`, `p`, `r` and `s`, each with `mean`,
#'   `se`, `lo` and `hi`. `beats_at_zero()` returns `TRUE` or `FALSE`, and `display_order()` the
#'   positions in `methods`, best first.
#' @examples
#' splits <- rbind(c(0.50, 0.40, 0.30), c(0.60, 0.50, 0.20), c(0.55, 0.45, 0.25))
#' s <- summarise(splits, test_fraction = 0.25)
#' s
#' other <- splits - 0.05
#' paired_axes(splits, other, test_fraction = 0.25)$s$mean
#' transport(rbind(north = c(0.5, 0.5, 0.5), south = c(0.2, 0.6, 0.6)))$worst
#' display_order(list(summarise(c(0.4, 0.4, 0.4), 0.25), s))
#' @references
#' Nadeau C, Bengio Y (2003). Inference for the generalization error. Machine Learning
#' 52:239-281. \doi{10.1023/A:1024068626366}.
#' @name summarise
NULL

#' @rdname summarise
#' @export
summarise <- function(splits, test_fraction, level = 0.95, thresholds = NULL) {
  x <- axes_rows(splits, "splits")
  th <- thresholds_parts(thresholds)
  new_summary(engine(r_summarise(
    as.numeric(t(x)), as.numeric(test_fraction), as.numeric(level), optional_numbers(th$lower),
    optional_numbers(th$upper)
  )))
}

#' @rdname summarise
#' @export
summarise_results <- function(results, test_fraction, level = 0.95, thresholds = NULL) {
  if (inherits(results, "ava_result_v2")) {
    results <- list(results)
  }
  th <- thresholds_parts(thresholds)
  new_summary(engine(r_summarise_results(
    lapply(results, result_v2_ptr), as.numeric(test_fraction), as.numeric(level),
    optional_numbers(th$lower), optional_numbers(th$upper)
  )))
}

#' @rdname summarise
#' @export
transport <- function(sites, thresholds = NULL) {
  if (is.list(sites) && !is.data.frame(sites)) {
    site_names <- names(sites)
    sites <- do.call(rbind, lapply(sites, as.numeric))
  } else {
    sites <- axes_rows(sites, "sites")
    site_names <- rownames(sites)
  }
  if (is.null(site_names) || anyNA(site_names) || !all(nzchar(site_names))) {
    refuse("sites must be named: row names of a matrix, or the names of a list")
  }
  sites <- axes_rows(sites, "sites")
  th <- thresholds_parts(thresholds)
  out <- tidy(engine(r_transport(
    as.character(site_names), as.numeric(t(sites)), optional_numbers(th$lower),
    optional_numbers(th$upper)
  )))
  text <- function(f) vapply(out$sites, f, character(1))
  number <- function(f) vapply(out$sites, function(s) as.numeric(f(s)), numeric(1))
  table <- data.frame(
    site = text(function(s) s$site),
    I = number(function(s) s$axes$i),
    P = number(function(s) s$axes$p),
    R = number(function(s) s$axes$r),
    S = number(function(s) s$s),
    band_I = text(function(s) s$bands[[1]]),
    band_P = text(function(s) s$bands[[2]]),
    band_R = text(function(s) s$bands[[3]]),
    profile = text(function(s) s$profile),
    grade = number(function(s) s$grade)
  )
  list(sites = table, worst = out$worst)
}

#' @rdname summarise
#' @export
paired_axes <- function(a, b, test_fraction, level = 0.95) {
  a <- axes_rows(a, "a")
  b <- axes_rows(b, "b")
  tidy(engine(r_paired_axes(
    as.numeric(t(a)), as.numeric(t(b)), as.numeric(test_fraction), as.numeric(level)
  )))
}

#' @rdname summarise
#' @export
beats_at_zero <- function(a, b, margin = TIE_MARGIN) {
  engine(r_beats_at_zero(summary_ptr(a), summary_ptr(b), as.numeric(margin)))
}

#' @rdname summarise
#' @export
display_order <- function(methods) {
  engine(r_display_order(lapply(methods, summary_ptr)))
}

points_frame <- function(f) {
  data.frame(m = f$m, value = f$value, lo = f$lo, hi = f$hi)
}

new_figure <- function(ptr) {
  f <- engine(r_figure_fields(ptr))
  structure(
    list(
      name = f$name,
      summary = new_summary(f$summary),
      any_mix = points_frame(f$any_mix),
      realistic = points_frame(f$realistic),
      pi0_labels = f$pi0_labels,
      reference_labels = f$reference_labels,
      kappa = f$kappa,
      checksums = f$checksums,
      ptr = ptr
    ),
    class = "ava_method_figure"
  )
}

figure_ptrs <- function(figures) {
  if (inherits(figures, "ava_method_figure")) {
    figures <- list(figures)
  }
  lapply(figures, function(f) {
    pointer(f, "ava_method_figure", "figures must be made by method_figure()")
  })
}

#' @export
print.ava_method_figure <- function(x, ...) {
  cat("Method \"", x$name, "\" for the graphic, over ", length(x$checksums), " split",
      if (length(x$checksums) == 1L) "" else "s", ": S ", format(x$summary$s, digits = 4),
      ", profile ", x$summary$profile, "\n", sep = "")
  invisible(x)
}

#' The standard graphic of version 2
#'
#' The engine draws the graphic as SVG text. It shows a triangle of the three axes, with I at the
#' top, P at the lower left and R at the lower right, each with its interval and band. It also
#' shows the curves at any CSMF and at realistic CSMFs by population size, a table of the values
#' that also serves as the legend, and the provenance: the metric set, pi0's label, kappa, the
#' thresholds and a checksum of the data. Up to [MAX_OVERLAY] methods are drawn together, in the
#' colours [COLOURS], and more are drawn as small multiples.
#'
#' - `summarise_curves()`: curves, one per split, summarised scale by scale by their mean and
#'   corrected interval.
#' - `method_figure()`: one method's results over the splits, prepared for the graphic.
#' - `figure_checksum()`: the SHA-256 checksum of every method's name and the data checksums of
#'   its splits, in order, as the graphic prints it.
#' - `graphic()`: the graphic of one or more methods.
#'
#' @param curves A list of curves, one per split, with the same scales.
#' @param name The method's name, as the graphic shows it.
#' @param results A list of results of [score_v2()], one per split, each with the part `"axes"`.
#'   Each curve must be in every split or in none.
#' @param figures A list of results of `method_figure()`, or one such result.
#' @param layout `"auto"` (methods drawn together up to [MAX_OVERLAY], and as small multiples
#'   beyond that), `"together"` or `"small_multiples"`.
#' @param title A title. `NULL` gives "Gain on three axes".
#' @inheritParams summarise
#' @return `summarise_curves()` returns a data frame with one row per scale and the columns `m`,
#'   `value`, `lo` and `hi` (`NA` when there is one split). `method_figure()` returns a list of
#'   class `ava_method_figure` with `name`, `summary`, `any_mix` and `realistic` (as
#'   `summarise_curves()` gives them), `pi0_labels`, `reference_labels` (one per split when R is
#'   measured against a given reference), `kappa` and `checksums`. `figure_checksum()` and
#'   `graphic()` return a string. Write the graphic to a file with [writeLines()].
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' pi0 <- c(stroke = 0.3, malaria = 0.5, injury = 0.2)
#' results <- lapply(0:1, function(k) {
#'   score_v2(d, "counted", seed = 1, method = "my method", design = design(max_draws = 4000),
#'            pi0 = pi0, pi0_label = "made up", split = k, threads = 2)
#' })
#' figure <- method_figure("my method", results, test_fraction = 0.25)
#' svg <- graphic(figure)
#' substr(svg, 1, 40)
#' \dontrun{
#' writeLines(svg, "gain.svg")
#' }
#' @name graphic
NULL

#' @rdname graphic
#' @export
summarise_curves <- function(curves, test_fraction, level = 0.95) {
  if (inherits(curves, "ava_curve")) {
    curves <- list(curves)
  }
  points_frame(engine(r_summarise_curves(
    lapply(curves, curve_ptr), as.numeric(test_fraction), as.numeric(level)
  )))
}

#' @rdname graphic
#' @export
method_figure <- function(name, results, test_fraction, level = 0.95, thresholds = NULL) {
  if (inherits(results, "ava_result_v2")) {
    results <- list(results)
  }
  th <- thresholds_parts(thresholds)
  new_figure(engine(r_method_figure(
    as.character(name), lapply(results, result_v2_ptr), as.numeric(test_fraction),
    as.numeric(level), optional_numbers(th$lower), optional_numbers(th$upper)
  )))
}

#' @rdname graphic
#' @export
figure_checksum <- function(figures) {
  engine(r_figure_checksum(figure_ptrs(figures)))
}

#' @rdname graphic
#' @export
graphic <- function(figures, layout = "auto", title = NULL) {
  engine(r_graphic(
    figure_ptrs(figures), as.character(layout), if (is.null(title)) NULL else as.character(title)
  ))
}
