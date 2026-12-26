#' applyverbalautopsy: accuracy measures for verbal autopsy methods
#'
#' AVA ("apply verbal autopsy") assigns causes of death from verbal autopsy (VA) interviews. It is
#' in development at <https://verbalautopsy.org>. This package calls AVA's Rust engine, which does
#' every computation. It provides:
#'
#' - version 1 of AVA's metric set, `ava-metrics/1`, which scores a method's individual and
#'   population accuracy on one scale ([encode()], [score()] and the functions listed with them);
#' - version 2, `ava-metrics/2`, which scores a method on three axes (individual accuracy,
#'   population accuracy at any CSMF, and population accuracy at realistic CSMFs) and contains
#'   version 1 whole ([score_v2()], [summarise()], [graphic()] and the functions listed with
#'   them);
#' - the two accuracy measures in standard use for VA methods (Murray et al. 2011), CSMF accuracy
#'   and chance-corrected concordance. [csmf_accuracy()] and [concordance()], with
#'   [concordance_top_k()] and [csmf()], take causes by name. [ava_standard_csmf_accuracy()] and
#'   [ava_standard_concordance()] take causes by position in a cause list and check their inputs
#'   strictly.
#'
#' @section The metric set:
#' Every score is a gain, `1 - E[error] / E[reference error]`. The reference is the best answer
#' that uses no information about the deaths (for a VA method, the interview's answers). In
#' version 1 that answer is the uniform CSMF over the causes with test deaths, and the expectation
#' is over populations whose CSMFs are all equally likely, that is, drawn from Dirichlet(1). A gain
#' of 1 is perfect, 0 is no better than the reference answer, and below 0 is worse.
#'
#' The joint gain JG(m) is the gain in the CSMF of m deaths, at m = 1, 10, 100, 1,000 and the
#' whole population. Its error is the total variation distance between the method's CSMF and the
#' true CSMF of the m deaths. JG(1) is the individual gain and JG(Inf) the CSMF gain. The main
#' score is the mean of JG(m) over these scales, reported with the lowest of them. SCA_k, RR_3,
#' the information gain, the interval gain and the legacy metrics (mean CCC, CSMF accuracy, and
#' Flaxman et al.'s chance-corrected CSMF accuracy) are reported with it.
#'
#' A death left without a cause, a call of a category that names no cause, and probability given
#' to no cause all count as errors. The argument `rule` says how the method forms its CSMF. With
#' `"counted"` the CSMF is formed by counting each death's top cause, and with `"summed"` it is
#' the mean of the deaths' probabilities. With `"joint"` the method is run on each set of deaths
#' and estimates its CSMF. Pass the method as `csmf_of`, a function that takes the positions of
#' deaths and returns a CSMF.
#'
#' Methods scored with the same seed and split see the same simulated populations, so the
#' differences between their scores carry little simulation error. Results do not depend on the
#' number of threads.
#'
#' @section Version 2: three axes:
#' - I, individual accuracy: the mean of SCA_1 to SCA_3 against the uniform standard
#'   ([individual()]).
#' - P, population accuracy at any CSMF: version 1's JG(Inf).
#' - R, population accuracy at realistic CSMFs: the CSMF gain over populations whose CSMFs are
#'   drawn around pi0, the expected CSMF of the setting (such as WHO's estimates for the
#'   country), with the concentration kappa ([realistic_gain()]). A larger kappa keeps the
#'   populations' CSMFs closer to pi0. R's reference is the best CSMF that can be chosen
#'   knowing only pi0 and kappa, so R measures what the information about the deaths adds to
#'   knowing the setting.
#' - S, the summary: the geometric mean of I, P and R, with each set to 0 when it is 0 or below.
#'
#' Each axis is placed in a band ("none", "some" or "good"), and the three bands give a profile
#' and a grade from 1 to 5 ([band()]). The thresholds of the bands are settings recorded with each
#' result ([thresholds()]). The default thresholds are placeholders until AVA's first full
#' benchmark. The argument `parts` chooses what a result holds ([PARTS]), and each part's values
#' are the same whatever else is chosen. The caller gives pi0 by cause ID, and the result records
#' its label and checksum but never its values.
#'
#' A fixed CSMF can replace R's reference answer (the argument `reference` of [score_v2()], or
#' [reference()]). R then says whether the method beats that CSMF on the same populations. Such
#' scores are flagged, and they are not `ava-metrics/2` scores.
#'
#' @section R's conventions:
#' The functions have the names and arguments of the Python package `applyverbalautopsy`, and
#' give the same values. Where R's conventions differ from Python's, the package follows R's:
#'
#' - positions and cause indices count from 1;
#' - `NA` stands for "no cause";
#' - `Inf` stands for the whole population;
#' - a table is a matrix with one row per death (or per draw), and the axes of several splits or
#'   sites are a matrix with three columns, I, P and R;
#' - pi0 and a given reference are numeric vectors named by cause;
#' - the objects of Python's classes `Deaths`, `Design`, `Thresholds`, `Centre` and `Reference`
#'   are made by [deaths()], [design()], [thresholds()], [centre()] and [reference()];
#' - the metric set's legacy CSMF accuracy of numeric vectors is [ava_metrics_csmf_accuracy()],
#'   because [csmf_accuracy()] is the standard measure;
#' - the functions of the Python module `standard` are [ava_standard_csmf_accuracy()] and
#'   [ava_standard_concordance()], because [csmf_accuracy()] and [concordance()] take causes by
#'   name.
#'
#' The functions that simulate ([score()], [score_v2()], [joint_gain()], [realistic_gain()],
#' [sensitivity()], [relative_error_gain()], [legacy_csmf_accuracy()] and
#' [chance_csmf_accuracy()]) can take a long time. When you press Escape or Ctrl-C, such a call
#' stops within one batch of draws, gives no result, and raises R's usual interrupt.
#'
#' Test deaths, curves, results and summaries hold their data in the engine, so they do not
#' survive being saved to a file and read back. To keep a result, write it with [to_json()].
#'
#' @references
#' Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD (2011). Robust metrics for assessing
#' the performance of different verbal autopsy cause assignment methods in validation studies.
#' Population Health Metrics 9:28. \doi{10.1186/1478-7954-9-28}. Erratum (2014), 12:7.
#'
#' Flaxman AD, Serina PT, Hernandez B, Murray CJL, Riley I, Lopez AD (2015). Measuring causes of
#' death in populations: a new metric that corrects cause-specific mortality fractions for
#' chance. Population Health Metrics 13:28. \doi{10.1186/s12963-015-0061-1}.
#'
#' @keywords internal
"_PACKAGE"

#' Constants of the metric set and the standard measures
#'
#' - `METRIC_SET`: the name and version of the metric set, recorded with every result.
#' - `SCALES`: version 1's scales of use, in deaths (`Inf` for the whole population).
#' - `RANKS`: how many ranked calls a death carries.
#' - `ZERO_PROBABILITY_FLAG`: the proportion of deaths whose true cause got probability 0, above
#'   which a result is flagged.
#' - `FLAXMAN_CHANCE`: Flaxman et al.'s chance level for CSMF accuracy.
#' - `SUM_TOLERANCE`: how far a CSMF's total may be from 1 in [ava_standard_csmf_accuracy()], to
#'   allow for rounding when the CSMF was made.
#'
#' Version 2's constants:
#'
#' - `METRIC_SET_2`: the name and version of version 2.
#' - `KAPPA`: the concentration kappa of the realistic populations (30).
#' - `SENSITIVITY`: the other values of kappa at which R is also reported.
#' - `FLOOR`: the floor of pi0 for causes with test deaths.
#' - `LOWER`, `UPPER`: the placeholder thresholds of the bands, for I, P and R.
#' - `TIE_MARGIN`: how much higher an axis must be to separate two methods with S = 0.
#' - `AXES`: the names of the axes.
#' - `PARTS`, `DEFAULT_PARTS`: the parts a result of [score_v2()] can hold, and those it holds by
#'   default.
#' - `MAX_OVERLAY`, `COLOURS`: how many methods [graphic()] draws together, and their colours.
#'
#' The values are the engine's, read when the package loads.
#'
#' @format Strings (`METRIC_SET`, `METRIC_SET_2`), vectors (`SCALES`, `SENSITIVITY`, `LOWER`,
#'   `UPPER`, `AXES`, `PARTS`, `DEFAULT_PARTS`, `COLOURS`), and single numbers.
#' @examples
#' METRIC_SET
#' SCALES
#' SUM_TOLERANCE
#' METRIC_SET_2
#' KAPPA
#' DEFAULT_PARTS
#' @name constants
NULL

#' @rdname constants
#' @export
METRIC_SET <- NULL

#' @rdname constants
#' @export
SCALES <- NULL

#' @rdname constants
#' @export
RANKS <- NULL

#' @rdname constants
#' @export
ZERO_PROBABILITY_FLAG <- NULL

#' @rdname constants
#' @export
FLAXMAN_CHANCE <- NULL

#' @rdname constants
#' @export
SUM_TOLERANCE <- NULL

#' @rdname constants
#' @export
METRIC_SET_2 <- NULL

#' @rdname constants
#' @export
KAPPA <- NULL

#' @rdname constants
#' @export
SENSITIVITY <- NULL

#' @rdname constants
#' @export
FLOOR <- NULL

#' @rdname constants
#' @export
LOWER <- NULL

#' @rdname constants
#' @export
UPPER <- NULL

#' @rdname constants
#' @export
TIE_MARGIN <- NULL

#' @rdname constants
#' @export
AXES <- NULL

#' @rdname constants
#' @export
PARTS <- NULL

#' @rdname constants
#' @export
DEFAULT_PARTS <- NULL

#' @rdname constants
#' @export
MAX_OVERLAY <- NULL

#' @rdname constants
#' @export
COLOURS <- NULL

# The engine's message when a call stopped because R was interrupted (see engine()).
interrupted_message <- NULL

.onLoad <- function(libname, pkgname) {
  constants <- engine(r_constants())
  ns <- parent.env(environment())
  assign("METRIC_SET", constants$metric_set, envir = ns)
  assign("SCALES", constants$scales, envir = ns)
  assign("RANKS", constants$ranks, envir = ns)
  assign("ZERO_PROBABILITY_FLAG", constants$zero_probability_flag, envir = ns)
  assign("FLAXMAN_CHANCE", constants$flaxman_chance, envir = ns)
  assign("SUM_TOLERANCE", constants$sum_tolerance, envir = ns)
  assign("interrupted_message", constants$interrupted, envir = ns)
  v2 <- engine(r_constants_v2())
  assign("METRIC_SET_2", v2$metric_set, envir = ns)
  assign("KAPPA", v2$kappa, envir = ns)
  assign("SENSITIVITY", v2$sensitivity, envir = ns)
  assign("FLOOR", v2$floor, envir = ns)
  assign("LOWER", v2$lower, envir = ns)
  assign("UPPER", v2$upper, envir = ns)
  assign("TIE_MARGIN", v2$tie_margin, envir = ns)
  assign("AXES", v2$axes, envir = ns)
  assign("PARTS", v2$parts, envir = ns)
  assign("DEFAULT_PARTS", v2$default_parts, envir = ns)
  assign("MAX_OVERLAY", v2$max_overlay, envir = ns)
  assign("COLOURS", v2$colours, envir = ns)
}

# ---- shaping arguments and results (no computation) ------------------------------------------

refuse <- function(...) stop(..., call. = FALSE)

# A call into the engine. Its error is raised again without the name of the internal function
# that made the call, so the message reads as the engine wrote it.
#
# A call that simulates asks R between batches of draws whether the user has pressed Escape or
# Ctrl-C. The glue's check takes the interrupt (it cannot let R jump out of Rust), the engine
# stops, and the call fails with the engine's message for that; it is raised here again as R's
# own interrupt.
engine <- function(call) {
  tryCatch(call, error = function(e) {
    message <- conditionMessage(e)
    if (identical(message, interrupted_message)) {
      signal_interrupt()
    }
    stop(message, call. = FALSE)
  })
}

# R's interrupt, as R raises it after Escape or Ctrl-C: the condition of class "interrupt" goes to
# the handlers established for it (tryCatch(interrupt = ), withCallingHandlers()), and, if none
# exits, the evaluation ends and R returns to its prompt (a script stops).
signal_interrupt <- function() {
  signalCondition(structure(list(), class = c("interrupt", "condition")))
  invokeRestart("abort")
}

# Labels as character: a character vector, a factor, or numbers.
as_labels <- function(x, what) {
  if (is.factor(x)) {
    return(as.character(x))
  }
  if (is.null(x)) {
    return(character())
  }
  if (!is.atomic(x) || !is.null(dim(x))) {
    refuse(what, " must be a vector of labels")
  }
  as.character(x)
}

# A cause list given by the caller, or NULL.
as_cause_list <- function(causes) {
  if (is.null(causes)) NULL else as_labels(causes, "causes")
}

# A numeric matrix; a data frame of numbers is taken as one.
as_table <- function(x, what) {
  if (is.data.frame(x)) {
    x <- as.matrix(x)
  }
  if (!is.matrix(x) || !is.numeric(x)) {
    refuse(what, " must be a numeric matrix with one row per death or draw")
  }
  x
}

# Numbers given as one vector or as the rows of a matrix: the values row by row, the width, and
# whether there was a matrix.
as_rows <- function(x, what) {
  if (is.data.frame(x)) {
    x <- as.matrix(x)
  }
  if (!is.numeric(x)) {
    refuse(what, " must be numeric: a vector, or a matrix with one row for each")
  }
  if (is.matrix(x)) {
    list(values = as.numeric(t(x)), width = ncol(x), rows = TRUE)
  } else {
    list(values = as.numeric(x), width = length(x), rows = FALSE)
  }
}

# Values that crossed row by row, as a matrix.
by_row <- function(values, width, dimnames = NULL) {
  matrix(values, ncol = width, byrow = TRUE, dimnames = dimnames)
}

# Indices from 1 where 0 stands for none, with NA for none.
with_na <- function(x) {
  x[x == 0L] <- NA_integer_
  x
}

# Indices from 1 where NA stands for none, with 0 for none.
without_na <- function(x) {
  x <- as.numeric(x)
  x[is.na(x)] <- 0
  x
}

# An optional whole number: NULL stays NULL.
optional_number <- function(x) {
  if (is.null(x)) NULL else as.numeric(x)
}

# A record from the engine: lists of single numbers, strings or logicals become vectors. Small
# whole numbers (such as a grade) arrive as raw bytes, and become integers.
tidy <- function(x) {
  if (is.raw(x)) {
    return(as.integer(x))
  }
  if (!is.list(x)) {
    return(x)
  }
  x <- lapply(x, tidy)
  single <- vapply(x, function(e) is.atomic(e) && length(e) == 1L, logical(1))
  if (length(x) > 0L && is.null(names(x)) && all(single)) {
    kinds <- unique(vapply(x, typeof, character(1)))
    if (length(kinds) == 1L || all(kinds %in% c("double", "integer"))) {
      return(unlist(x))
    }
  }
  x
}

# The engine's pointer inside an object of this package.
pointer <- function(x, class, what) {
  if (!inherits(x, class)) {
    refuse(what)
  }
  .subset2(x, "ptr")
}
