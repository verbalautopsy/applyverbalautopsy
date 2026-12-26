#' The design of the metric set
#'
#' Version 1's design, with the settings of the simulation. The defaults are version 1's, and
#' every function that takes a design uses them when none is given. A result made with other
#' scales, another floor or another level, or with a `se_target` above version 1's, is flagged,
#' because its scores do not mean what version 1 defines.
#'
#' Each simulated scale adds draws until its Monte Carlo standard error is below `se_target`, up
#' to a cap. The cap is `max_draws`, or `joint_max_draws` for a joint method, which is run on
#' every draw. A scale that reaches the cap with its standard error still above the target is
#' marked `short_of_target` and flagged; raise the cap to give it more draws. The caps set how
#' much effort the simulation spends and do not change what is measured, so changing them keeps
#' the design standard.
#'
#' @param scales The scales of use, in deaths (`Inf` for the whole population). `NULL` gives
#'   version 1's, [SCALES].
#' @param epsilon The floor of the information gain.
#' @param level The level of CSMF intervals.
#' @param se_target The Monte Carlo standard error at which the simulation stops.
#' @param batch Draws per batch, for per-death methods.
#' @param max_draws The cap for per-death methods: the most draws at one scale.
#' @param joint_batch Draws per batch, for joint methods.
#' @param joint_max_draws The cap for joint methods: the most draws at one scale.
#' @param legacy_draws The number of Dirichlet(1) populations drawn for the legacy CSMF accuracy.
#' @return A list of class `ava_design` with the settings, and `is_standard`, which is `TRUE` when
#'   the scores mean what version 1 defines.
#' @examples
#' design()
#' design(max_draws = 20000)$is_standard
#' design(joint_max_draws = 20000)$is_standard
#' design(scales = c(1, 100, Inf))$is_standard
#' @export
design <- function(scales = NULL, epsilon = 0.01, level = 0.95, se_target = 0.002,
                   batch = 2000, max_draws = 400000, joint_batch = 50, joint_max_draws = 1000,
                   legacy_draws = 1000) {
  fields <- list(
    scales = if (is.null(scales)) SCALES else as.numeric(scales),
    epsilon = as.numeric(epsilon),
    level = as.numeric(level),
    se_target = as.numeric(se_target),
    batch = as.numeric(batch),
    max_draws = as.numeric(max_draws),
    joint_batch = as.numeric(joint_batch),
    joint_max_draws = as.numeric(joint_max_draws),
    legacy_draws = as.numeric(legacy_draws)
  )
  record <- engine(r_design(fields))
  structure(c(fields, list(is_standard = record$is_standard)), class = "ava_design")
}

# The design as the engine takes it: NULL for version 1's.
design_fields <- function(design) {
  if (is.null(design)) {
    return(NULL)
  }
  if (!inherits(design, "ava_design")) {
    refuse("design must be made by design()")
  }
  unclass(design)
}

# A design recorded with a result, as a design.
design_from_record <- function(record) {
  scales <- vapply(
    record$scales,
    function(m) if (identical(m, "inf")) Inf else as.numeric(m),
    numeric(1)
  )
  design(
    scales = scales, epsilon = record$epsilon, level = record$level,
    se_target = record$se_target, batch = record$batch, max_draws = record$max_draws,
    joint_batch = record$joint_batch, joint_max_draws = record$joint_max_draws,
    legacy_draws = record$legacy_draws
  )
}

#' @export
print.ava_design <- function(x, ...) {
  cat(
    "Design of ", METRIC_SET, if (x$is_standard) "" else " (not version 1's: results are flagged)",
    "\n",
    "  scales ", paste(x$scales, collapse = ", "), "; epsilon ", x$epsilon, "; level ", x$level,
    "\n",
    "  se_target ", x$se_target, "; batch ", x$batch, "; max_draws ", x$max_draws,
    "; joint_batch ", x$joint_batch, "; joint_max_draws ", x$joint_max_draws,
    "; legacy_draws ", x$legacy_draws, "\n",
    sep = ""
  )
  invisible(x)
}
