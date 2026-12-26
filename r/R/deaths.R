new_deaths <- function(ptr) {
  structure(list(ptr = ptr), class = "ava_deaths")
}

deaths_ptr <- function(d) {
  pointer(d, "ava_deaths", "d must be test deaths made by encode() or deaths()")
}

#' Test deaths, from labelled data
#'
#' Codes one test split against the method's cause list. For each death it records the reference
#' cause, the method's ranked calls and, when the method gives them, its probabilities. [score()]
#' and the other functions of the metric set take the result.
#'
#' A reference cause must be on the cause list. A call that is `NA`, or one of `no_cause`, leaves
#' the death without a cause, which counts as an error. Without `calls`, each death's calls are
#' its three most probable causes.
#'
#' @param causes The method's cause list: every cause it can assign, as a character vector.
#' @param truth The reference cause of each death.
#' @param calls The method's calls: a vector with each death's top cause, or a matrix with one
#'   row per death and its first, second and third causes in the columns. Use `NA` for none.
#' @param probs The method's probabilities: a matrix with one row per death and one column per
#'   cause, in the order of `causes` (or of `prob_ids`). A row may sum to less than 1, and the
#'   remainder is probability given to no cause.
#' @param prob_ids The cause of each column of `probs`, when the columns are not in the order of
#'   `causes`, for example `colnames(probs)`.
#' @param no_cause Labels that name no cause, for example `"Undetermined"`.
#' @return Test deaths (class `ava_deaths`). Their fields are read with `$`: `n` (the number of
#'   deaths), `J` (the number of causes on the list), `causes`, `truth` and `calls` (indices into
#'   the cause list, counted from 1, with `NA` for no cause), `probs`, and `in_play` (the causes
#'   with at least one test death). `length()` gives the number of deaths, `d[i]` and [subset()]
#'   select deaths, and [checksum()] identifies the data.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", NA)
#' d <- encode(causes, truth, calls = calls)
#' d
#' d$truth
#' d$calls
#' @seealso [score()], [deaths()]
#' @export
encode <- function(causes, truth, calls = NULL, probs = NULL, prob_ids = NULL, no_cause = NULL) {
  width <- 1
  if (!is.null(calls)) {
    if (is.data.frame(calls)) {
      calls <- as.matrix(calls)
    }
    if (is.matrix(calls)) {
      width <- ncol(calls)
      calls <- as.character(t(calls))
    } else {
      calls <- as_labels(calls, "calls")
    }
  }
  if (!is.null(probs)) {
    probs <- as.numeric(t(as_table(probs, "probs")))
  }
  if (!is.null(prob_ids)) {
    prob_ids <- as_labels(prob_ids, "prob_ids")
  }
  new_deaths(engine(r_encode(
    as_labels(causes, "causes"),
    as_labels(truth, "truth"),
    calls,
    as.numeric(width),
    probs,
    prob_ids,
    as_labels(no_cause, "no_cause")
  )))
}

#' Test deaths, from indices
#'
#' Makes test deaths from causes already coded as indices into the cause list. For labelled data,
#' which is the usual case, use [encode()].
#'
#' @param causes The method's cause list, a character vector.
#' @param truth Each death's reference cause: an index into `causes`, counted from 1.
#' @param calls Each death's top three calls: a matrix with one row per death and three columns
#'   of indices into `causes`, with `NA` for no cause.
#' @param probs The method's probabilities: a matrix with one row per death and one column per
#'   cause, or `NULL`.
#' @return Test deaths (class `ava_deaths`), as [encode()] returns.
#' @examples
#' calls <- rbind(c(1, 2, 3), c(2, 1, 3), c(2, 3, 1), c(NA, NA, NA))
#' d <- deaths(c("a", "b", "c"), truth = c(1, 1, 2, 3), calls = calls)
#' d$in_play
#' @export
deaths <- function(causes, truth, calls, probs = NULL) {
  if (is.data.frame(calls)) {
    calls <- as.matrix(calls)
  }
  if (!is.matrix(calls) || !is.numeric(calls) && !all(is.na(calls))) {
    refuse("calls must be a matrix of cause indices with one row per death (NA for no cause)")
  }
  if (!is.numeric(truth)) {
    refuse("truth must be indices into the cause list")
  }
  if (!is.null(probs)) {
    probs <- as.numeric(t(as_table(probs, "probs")))
  }
  new_deaths(engine(r_deaths_new(
    as_labels(causes, "causes"),
    as.numeric(truth),
    without_na(t(calls)),
    probs
  )))
}

deaths_fields <- c("n", "J", "causes", "truth", "calls", "probs", "in_play")

#' @export
`$.ava_deaths` <- function(x, name) {
  ptr <- .subset2(x, "ptr")
  if (!name %in% deaths_fields) {
    return(NULL)
  }
  value <- engine(r_deaths_field(ptr, name))
  switch(name,
    calls = by_row(with_na(value), RANKS),
    probs = if (is.null(value)) {
      NULL
    } else {
      causes <- engine(r_deaths_field(ptr, "causes"))
      by_row(value, length(causes), list(NULL, causes))
    },
    value
  )
}

#' @export
`[[.ava_deaths` <- function(x, i, ...) {
  `$.ava_deaths`(x, i)
}

#' @export
names.ava_deaths <- function(x) deaths_fields

#' @export
length.ava_deaths <- function(x) engine(r_deaths_field(.subset2(x, "ptr"), "n"))

#' @export
print.ava_deaths <- function(x, ...) {
  ptr <- .subset2(x, "ptr")
  cat(
    "Test deaths: ", engine(r_deaths_field(ptr, "n")), " deaths, ",
    engine(r_deaths_field(ptr, "J")), " causes on the list (",
    length(engine(r_deaths_field(ptr, "in_play"))), " with deaths), ",
    if (is.null(engine(r_deaths_field(ptr, "probs")))) "no probabilities" else "with probabilities",
    "\n",
    sep = ""
  )
  invisible(x)
}

#' Select test deaths
#'
#' Selects the deaths at the given positions, such as a site, a subgroup or a resample.
#'
#' @param x Test deaths, from [encode()] or [deaths()].
#' @param subset,i Which deaths: a logical vector with one value per death, or positions counted
#'   from 1. Positions may repeat.
#' @param ... Not used.
#' @return Test deaths.
#' @examples
#' d <- encode(c("a", "b"), truth = c("a", "b", "a", "b"), calls = c("a", "a", "b", "b"))
#' subset(d, c(TRUE, TRUE, FALSE, TRUE))
#' d[1:2]$truth
#' @export
subset.ava_deaths <- function(x, subset, ...) {
  n <- length(x)
  if (is.logical(subset) && length(subset) != n) {
    refuse("a logical subset must have one value per death (", n, ")")
  }
  at <- seq_len(n)[subset]
  if (anyNA(at)) {
    refuse("subset names deaths that do not exist")
  }
  new_deaths(engine(r_deaths_subset(.subset2(x, "ptr"), as.numeric(at))))
}

#' @rdname subset.ava_deaths
#' @export
`[.ava_deaths` <- function(x, i) {
  subset.ava_deaths(x, i)
}

#' The checksum of test deaths
#'
#' The SHA-256 checksum of the cause list and every input, recorded with each result. Two results
#' with the same checksum were scored on the same data.
#'
#' @param d Test deaths, from [encode()] or [deaths()].
#' @return A string of 64 hexadecimal digits.
#' @examples
#' d <- encode(c("a", "b"), truth = c("a", "b"), calls = c("a", "a"))
#' checksum(d)
#' @export
checksum <- function(d) {
  engine(r_deaths_checksum(deaths_ptr(d)))
}

#' Ranked calls from probabilities
#'
#' Each death's most probable causes, most probable first. A cause with probability 0 is never
#' called.
#'
#' @param probs A matrix with one row per death and one column per cause.
#' @param k How many calls for each death: 1, 2 or 3.
#' @return An integer matrix with one row per death and `k` columns, holding the columns of
#'   `probs` called, counted from 1, with `NA` where there is none.
#' @examples
#' probs <- rbind(c(0.7, 0.2, 0.1), c(0, 1, 0))
#' ranked_calls(probs)
#' @export
ranked_calls <- function(probs, k = 3) {
  probs <- as_table(probs, "probs")
  out <- engine(r_ranked_calls(as.numeric(t(probs)), as.numeric(ncol(probs)), as.numeric(k)))
  by_row(with_na(out), k)
}
