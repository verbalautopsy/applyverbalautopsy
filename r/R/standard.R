#' Cause-specific mortality fractions from assigned causes
#'
#' Counts the causes assigned to deaths and gives the fraction of deaths assigned to each.
#'
#' @param causes The cause assigned to each death: a character vector or a factor.
#' @return A named numeric vector: the fraction of deaths assigned to each cause, in the order
#'   the causes first appear.
#' @examples
#' csmf(c("stroke", "malaria", "stroke", "injury"))
#' @seealso [csmf_accuracy()]
#' @export
csmf <- function(causes) {
  out <- engine(r_csmf(as_labels(causes, "causes")))
  stats::setNames(out$values, out$names)
}

# Fractions or counts by cause: a named numeric vector.
as_fractions <- function(x, what) {
  if (!is.numeric(x) || is.null(names(x))) {
    refuse(what, " must be a named numeric vector: fractions or counts by cause")
  }
  list(names = names(x), values = as.numeric(x))
}

#' CSMF accuracy
#'
#' Compares an estimated cause-specific mortality fraction (CSMF) with the true one (Murray et
#' al. 2011). The value is 1 minus the ratio of the sum of absolute differences to its largest
#' possible value, `2 * (1 - min(truth))`. 1 is a perfect estimate, and 0 the worst possible.
#'
#' The measure depends on the cause list as well as on the fractions. By default the cause list
#' is every cause named in either input. Every sum is exactly rounded, so the value does not
#' depend on the order of the causes.
#'
#' @param truth,estimate Named numeric vectors: fractions or counts by cause. Each is divided by
#'   its sum.
#' @param causes The study's cause list, when it has causes that appear in neither input.
#' @return One number.
#' @examples
#' truth <- c(a = 0.5, b = 0.3, c = 0.2)
#' csmf_accuracy(truth, c(a = 0.4, b = 0.4, c = 0.2))
#'
#' # Counts work as well, and csmf() tallies assigned causes.
#' csmf_accuracy(c(a = 50, b = 30, c = 20), csmf(c("a", "a", "b", "b", "c")))
#' @references
#' Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD (2011). Robust metrics for assessing
#' the performance of different verbal autopsy cause assignment methods in validation studies.
#' Population Health Metrics 9:28. \doi{10.1186/1478-7954-9-28}. Erratum (2014), 12:7.
#' @export
csmf_accuracy <- function(truth, estimate, causes = NULL) {
  t <- as_fractions(truth, "truth")
  e <- as_fractions(estimate, "estimate")
  engine(r_csmf_accuracy(t$names, t$values, e$names, e$values, as_cause_list(causes)))
}

new_concordance <- function(out) {
  structure(
    list(
      by_cause = stats::setNames(out$values, out$names),
      mean = out$mean,
      pooled = out$pooled,
      k = out$k,
      causes = out$causes
    ),
    class = "ava_concordance"
  )
}

#' Chance-corrected concordance
#'
#' The chance-corrected concordance (CCC) of the cause assigned to each death with its true
#' cause (Murray et al. 2011, with the erratum of 2014). For cause j it is
#' `(s_j - k / J) / (1 - k / J)`, where `s_j` is the proportion of cause j's deaths whose true
#' cause is among their top `k` assigned causes, and `J` is the number of causes on the list.
#' 1 is perfect, and 0 is no better than chance.
#'
#' `concordance()` takes one assigned cause per death (`k = 1`). `concordance_top_k()` takes each
#' death's ranked causes and counts a hit when the true cause is among the first `k`.
#'
#' The measure depends on the cause list. By default the cause list is every cause in either
#' input. Every sum is exactly rounded, so no value depends on the order of the deaths.
#'
#' @param truth The true cause of each death: a character vector or a factor.
#' @param assigned The cause assigned to each death.
#' @param ranked Each death's causes, most likely first: a list with one character vector per
#'   death (`character()` for a death left without a cause), or a character matrix with one row
#'   per death (`NA` where there is no cause).
#' @param k How many of each death's causes count.
#' @param causes The study's cause list, when it has causes that appear in neither input.
#' @return A list of class `ava_concordance`:
#'   \describe{
#'     \item{`by_cause`}{the CCC of each true cause, a named numeric vector;}
#'     \item{`mean`}{their mean, the measure usually reported;}
#'     \item{`pooled`}{the CCC of all deaths taken together;}
#'     \item{`k`}{the number of causes counted for each death;}
#'     \item{`causes`}{the number of causes on the list.}
#'   }
#' @examples
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' assigned <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' concordance(truth, assigned)$mean
#'
#' ranked <- list(c("a", "b"), c("b", "c"), c("c", "b"), character())
#' concordance_top_k(c("a", "a", "b", "c"), ranked, k = 2, causes = c("a", "b", "c", "d"))
#' @references
#' Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD (2011). Robust metrics for assessing
#' the performance of different verbal autopsy cause assignment methods in validation studies.
#' Population Health Metrics 9:28. \doi{10.1186/1478-7954-9-28}. Erratum (2014), 12:7.
#' @export
concordance <- function(truth, assigned, causes = NULL) {
  new_concordance(engine(r_concordance(
    as_labels(truth, "truth"),
    as_labels(assigned, "assigned"),
    as_cause_list(causes)
  )))
}

#' @rdname concordance
#' @export
concordance_top_k <- function(truth, ranked, k, causes = NULL) {
  if (is.data.frame(ranked)) {
    ranked <- as.matrix(ranked)
  }
  if (is.matrix(ranked)) {
    ranked <- lapply(seq_len(nrow(ranked)), function(i) {
      row <- as.character(ranked[i, ])
      row[!is.na(row)]
    })
  } else if (is.list(ranked)) {
    ranked <- lapply(ranked, as_labels, what = "each death's ranking")
  } else {
    refuse("ranked must be a list with each death's ranking, or a matrix with one row per death")
  }
  new_concordance(engine(r_concordance_top_k(
    as_labels(truth, "truth"),
    ranked,
    as.numeric(k),
    as_cause_list(causes)
  )))
}

#' @export
print.ava_concordance <- function(x, ...) {
  cat(
    "Chance-corrected concordance, top ", x$k, " of ", x$causes, " causes\n",
    "  mean ", format(x$mean, digits = 4), ", pooled ", format(x$pooled, digits = 4), "\n",
    sep = ""
  )
  print(x$by_cause, ...)
  invisible(x)
}

# ---- the standard measures by cause-list position --------------------------------------------

# A CSMF by cause-list position: a numeric vector (its names, if any, are not used).
as_positional_csmf <- function(x, what) {
  if (!is.numeric(x) || !is.null(dim(x))) {
    refuse(what, " must be a numeric vector: the CSMF by position in the cause list")
  }
  as.numeric(x)
}

# Cause indices counted from 1: a numeric vector (NA where there is no cause).
as_indices <- function(x, what) {
  if (is.logical(x) && all(is.na(x))) {
    return(as.numeric(x))
  }
  if (!is.numeric(x) || !is.null(dim(x))) {
    refuse(what, " must be a numeric vector of cause indices, counted from 1")
  }
  as.numeric(x)
}

# Each death's ranking, as a list of numeric vectors (NA fills the end of a ranking).
as_rankings <- function(ranked) {
  if (is.data.frame(ranked)) {
    ranked <- as.matrix(ranked)
  }
  if (is.matrix(ranked)) {
    if (!is.numeric(ranked) && !all(is.na(ranked))) {
      refuse("ranked must be numeric: cause indices counted from 1")
    }
    return(lapply(seq_len(nrow(ranked)), function(i) as.numeric(ranked[i, ])))
  }
  if (is.list(ranked)) {
    return(lapply(ranked, function(r) {
      if (is.null(r)) numeric() else as_indices(r, "each death's ranking")
    }))
  }
  if (is.atomic(ranked)) {
    # One cause per death.
    return(as.list(as_indices(ranked, "ranked")))
  }
  refuse("ranked must be a vector with one cause per death, a matrix with one row per death, ",
         "or a list with each death's ranking")
}

#' The standard measures by cause-list position
#'
#' CSMF accuracy and chance-corrected concordance (Murray et al. 2011, with the erratum of 2014),
#' for causes given as their positions in one cause list, as a program that has already coded its
#' data gives them. They are the functions of the engine's module `standard`
#' (`applyverbalautopsy.standard` in Python). They check their inputs strictly, and refuse inputs
#' that [csmf_accuracy()] and [concordance()], which take causes by name, would normalise or
#' complete.
#'
#' `ava_standard_csmf_accuracy()` takes two CSMFs over the same cause list, in the same order,
#' with at least two causes. Each value is finite and not negative, and each CSMF sums to 1 within
#' `SUM_TOLERANCE`. A CSMF that sums to less has an indeterminate fraction left in it, and is
#' refused. Redistribute that fraction, or make it a cause of its own, first. The value is
#' `1 - sum(abs(truth - estimate)) / (2 * (1 - min(truth)))`, with the minimum over the whole
#' list.
#'
#' `ava_standard_concordance()` takes each death's true cause and its ranked causes, best first,
#' and gives the chance-corrected concordance of the top `k` for each cause, their mean and the
#' pooled value. For cause j it is `(s_j - k / N) / (1 - k / N)`, where `s_j` is the proportion
#' of cause j's deaths whose true cause is among their top `k`, and `N` is `n_causes`, the size of
#' the whole cause list, including causes that appear nowhere in the data. A death left without a
#' cause is never concordant.
#'
#' Every sum is exactly rounded, so no value depends on the order of the causes or the deaths.
#' The engine counts deaths and causes from 0; here they count from 1, in the arguments and in
#' the messages of refusals.
#'
#' @param truth For `ava_standard_csmf_accuracy()`: the true CSMF, a numeric vector by position
#'   in the cause list. For `ava_standard_concordance()`: the true cause of each death, as its
#'   position in the cause list, counted from 1.
#' @param estimate The estimated CSMF, a numeric vector by position in the same cause list.
#' @param n_causes The number of causes in the cause list (2 or more).
#' @param ranked Each death's causes, best first, as positions counted from 1: a numeric vector
#'   with one cause per death (`NA` for a death left without a cause), a numeric matrix with one
#'   row per death (`NA` fills the end of a row), or a list with one numeric vector per death
#'   (`numeric()` or `NA` for a death left without a cause). No ranking names a cause twice.
#' @param k How many of each death's causes count: from 1 to `n_causes - 1`.
#' @return `ava_standard_csmf_accuracy()`: one number, from 0 to 1.
#'
#'   `ava_standard_concordance()`: a list of class `ava_standard_concordance`:
#'   \describe{
#'     \item{`k`}{the number of causes counted for each death;}
#'     \item{`n_causes`}{the number of causes in the cause list;}
#'     \item{`per_cause`}{the CCC of each cause, in list order: `NA` for a cause with no true
#'       deaths (undefined, and left out of the mean);}
#'     \item{`mean`}{the mean of the defined values, each cause weighted equally;}
#'     \item{`pooled`}{the CCC of all deaths taken together.}
#'   }
#' @examples
#' ava_standard_csmf_accuracy(c(0.5, 0.3, 0.2), c(0.4, 0.4, 0.2))
#'
#' # Three causes; the third death's true cause is 2, and its top cause is 2.
#' ccc <- ava_standard_concordance(3, truth = c(1, 1, 2, 2, 3), ranked = c(1, 2, 2, 2, 1), k = 1)
#' ccc$mean
#'
#' # Top 2 of 4 causes, with rankings of any length.
#' ava_standard_concordance(4, c(1, 2), list(c(2, 1), c(3, 4)), k = 2)
#' @references
#' Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD (2011). Robust metrics for assessing
#' the performance of different verbal autopsy cause assignment methods in validation studies.
#' Population Health Metrics 9:28. \doi{10.1186/1478-7954-9-28}. Erratum (2014), 12:7.
#' @seealso [csmf_accuracy()] and [concordance()], which take causes by name.
#' @export
ava_standard_csmf_accuracy <- function(truth, estimate) {
  engine(r_standard_csmf_accuracy(
    as_positional_csmf(truth, "truth"),
    as_positional_csmf(estimate, "estimate")
  ))
}

#' @rdname ava_standard_csmf_accuracy
#' @export
ava_standard_concordance <- function(n_causes, truth, ranked, k) {
  out <- engine(r_standard_concordance(
    as.numeric(n_causes),
    as_indices(truth, "truth"),
    as_rankings(ranked),
    as.numeric(k)
  ))
  out$per_cause[is.nan(out$per_cause)] <- NA_real_
  structure(out, class = "ava_standard_concordance")
}

#' @export
print.ava_standard_concordance <- function(x, ...) {
  cat(
    "Chance-corrected concordance, top ", x$k, " of ", x$n_causes, " causes (by position)\n",
    "  mean ", format(x$mean, digits = 4), ", pooled ", format(x$pooled, digits = 4), "\n",
    sep = ""
  )
  print(x$per_cause, ...)
  invisible(x)
}
