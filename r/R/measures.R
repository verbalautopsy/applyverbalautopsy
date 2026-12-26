# Two inputs given as vectors or as the rows of matrices of one shape.
row_pair <- function(a, b, what) {
  a <- as_rows(a, what)
  b <- as_rows(b, what)
  if (a$rows != b$rows || a$width != b$width || length(a$values) != length(b$values)) {
    refuse(what, " must have the same shape")
  }
  list(a = a$values, b = b$values, width = as.numeric(a$width))
}

# ---- individual accuracy -------------------------------------------------------------------------

#' Individual accuracy
#'
#' How well a method names each death's cause, with every cause with test deaths counting
#' equally.
#'
#' - `hit_rates()`: for each cause with test deaths, the proportion of its test deaths whose true
#'   cause is among the method's top `k` calls.
#' - `sca()`: the standardised chance-corrected accuracy (SCA) of the top `k` calls. It is the
#'   mean hit rate over the causes with test deaths, corrected for chance, which is `k / J'` when
#'   `J'` causes have test deaths. `sca(d, 1)` is JG(1), the individual gain. It is `NaN` when
#'   `k` is `J'` or more.
#' - `rr3()`: rank-weighted credit, 1, 1/2 or 1/3 when the true cause is ranked first, second or
#'   third, corrected for the credit earned by ranking the same three causes for every death.
#' - `information_gain()`: 1 minus the ratio of the mean surprise at the true cause,
#'   `-log(probability)`, to its value for the uniform answer. Probabilities are floored by mixing
#'   them with the uniform distribution (`epsilon`). It is `NaN` when the method gives no
#'   probabilities.
#' - `mean_ccc()`: a legacy measure, Murray et al.'s chance-corrected concordance averaged over
#'   the causes with test deaths, with chance set by the size of the whole cause list, as
#'   published.
#' - `individual()`: version 2's axis I, the mean of `sca(d, k)` for k = 1 to min(3, J' - 1).
#'   SCA_k is not defined when k is J' or more.
#'
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param k How many of each death's calls count: 1, 2 or 3.
#' @param standard The standard CSMF over the causes with test deaths, when it is not uniform.
#'   `NULL` gives version 1's, the uniform CSMF.
#' @param epsilon The floor of the information gain.
#' @return `hit_rates()` returns a numeric vector named by the causes with test deaths.
#'   `information_gain()` returns two numbers: `gain`, and `zero_probability`, the proportion of
#'   deaths whose true cause got probability 0. `individual()` returns a list of `value` (I) and
#'   `sca` (the SCA_k that were averaged). The others return one number.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' hit_rates(d)
#' sca(d)
#' rr3(d)
#' mean_ccc(d)
#' individual(d)$value
#'
#' # With probabilities, the information gain.
#' probs <- rbind(c(0.8, 0.1, 0.1), c(0.4, 0.5, 0.1), c(0.1, 0.8, 0.1),
#'                c(0.2, 0.7, 0.1), c(0.1, 0.1, 0.8), c(0.6, 0.1, 0.3))
#' information_gain(encode(causes, truth, calls = calls, probs = probs))
#' @name individual
NULL

#' @rdname individual
#' @export
hit_rates <- function(d, k = 1) {
  ptr <- deaths_ptr(d)
  rates <- engine(r_hit_rates(ptr, as.numeric(k)))
  stats::setNames(rates, engine(r_deaths_field(ptr, "causes"))[engine(r_deaths_field(ptr, "in_play"))])
}

#' @rdname individual
#' @export
sca <- function(d, k = 1, standard = NULL) {
  engine(r_sca(deaths_ptr(d), as.numeric(k), optional_number(standard)))
}

#' @rdname individual
#' @export
rr3 <- function(d) {
  engine(r_rr3(deaths_ptr(d)))
}

#' @rdname individual
#' @export
information_gain <- function(d, epsilon = 0.01) {
  out <- engine(r_information_gain(deaths_ptr(d), as.numeric(epsilon)))
  c(gain = out[1], zero_probability = out[2])
}

#' @rdname individual
#' @export
mean_ccc <- function(d, k = 1) {
  engine(r_mean_ccc(deaths_ptr(d), as.numeric(k)))
}

#' @rdname individual
#' @export
individual <- function(d) {
  out <- tidy(engine(r_individual(deaths_ptr(d))))
  list(value = out$value, sca = as.numeric(unlist(out$sca)))
}

# ---- population accuracy -------------------------------------------------------------------------

#' Population accuracy
#'
#' The quantities from which the population scores are computed.
#'
#' - `outputs()`: each death's contribution to the method's CSMF under a per-death rule, which is
#'   its top call (`"counted"`) or its probabilities (`"summed"`), with the part given to no cause
#'   in the last column.
#' - `population_error()`: the error of the method's CSMF for one set of deaths, which is its
#'   total variation distance from their true CSMF.
#' - `tvd()`: the total variation distance between two CSMFs, half the sum of the absolute
#'   differences.
#' - `srae()`: the smoothed relative absolute error over the causes, for `n` deaths. It is not
#'   symmetric. The true CSMF comes first, as in every function here that takes two CSMFs.
#' - `relative_error_gain()`: for per-death rules, 1 minus the ratio of the method's expected
#'   smoothed relative error for the whole population to the uniform answer's.
#' - `tree_error()`: the mean of the distance over broad groups of causes and the distance over
#'   causes, so that an error within a group costs half as much as an error between groups.
#' - `interval_gain()`: the gain of the method's CSMF intervals over the best constant intervals,
#'   by Gneiting and Raftery's interval score, and the intervals' coverage.
#'
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param rule `"counted"` or `"summed"`.
#' @param positions The positions of a set of deaths in `d`, counted from 1. Repeats are allowed.
#' @param a,b,truth,estimate CSMFs: numeric vectors, or matrices with one CSMF in each row, with
#'   the true CSMF first. For `interval_gain()`, `truth` holds the true CSMFs over the causes with
#'   test deaths, one row per draw.
#' @param n The number of deaths. For `interval_gain()`, `NULL` gives the limit for the whole
#'   population.
#' @param seed,design,split,threads As for [score()].
#' @param groups The broad group of each cause (each column), as whole numbers. A column for no
#'   cause, if present, should be a group of its own.
#' @param lo,hi The ends of the method's intervals for the causes with test deaths: matrices with
#'   one row per draw and one column per cause with test deaths.
#' @param jp The number of causes with test deaths, J'.
#' @param level The level of the intervals.
#' @return `outputs()` returns a matrix with one row per death and one column per cause, then a
#'   column `"(no cause)"`. `interval_gain()` returns a list with `gain`, `coverage`,
#'   `coverage_by_cause` and `level`. The others return one number, or one for each row.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' outputs(d, "counted")
#' population_error(d, "counted", positions = c(1, 1, 3, 5))
#' tvd(c(0.5, 0.3, 0.2), c(0.4, 0.4, 0.2))
#' srae(c(0.5, 0.3, 0.2), c(0.4, 0.4, 0.2), n = 100)
#' tree_error(c(0.5, 0.3, 0.2), c(0.4, 0.4, 0.2), groups = c(1, 1, 2))
#' relative_error_gain(d, "counted", seed = 1, threads = 2)
#'
#' # The best constant intervals have no gain.
#' truth_shares <- rbind(c(0.2, 0.3, 0.5), c(0.6, 0.3, 0.1), c(0.1, 0.1, 0.8))
#' ends <- reference_interval(jp = 3)
#' interval_gain(lo = matrix(ends["lo"], 3, 3), hi = matrix(ends["hi"], 3, 3),
#'                truth = truth_shares, jp = 3)$gain
#' @name population
NULL

#' @rdname population
#' @export
outputs <- function(d, rule) {
  ptr <- deaths_ptr(d)
  causes <- engine(r_deaths_field(ptr, "causes"))
  by_row(engine(r_outputs(ptr, rule)), length(causes) + 1L, list(NULL, c(causes, "(no cause)")))
}

#' @rdname population
#' @export
population_error <- function(d, rule, positions) {
  engine(r_population_error(deaths_ptr(d), rule, as.numeric(positions)))
}

#' @rdname population
#' @export
tvd <- function(a, b) {
  x <- row_pair(a, b, "a and b")
  engine(r_tvd(x$a, x$b, x$width))
}

#' @rdname population
#' @export
srae <- function(truth, estimate, n) {
  x <- row_pair(truth, estimate, "truth and estimate")
  engine(r_srae(x$a, x$b, x$width, as.numeric(n)))
}

#' @rdname population
#' @export
relative_error_gain <- function(d, rule, seed, design = NULL, split = 0, threads = NULL) {
  engine(r_relative_error_gain(
    deaths_ptr(d), rule, as.numeric(seed), design_fields(design), as.numeric(split),
    optional_number(threads)
  ))
}

#' @rdname population
#' @export
tree_error <- function(truth, estimate, groups) {
  x <- row_pair(truth, estimate, "truth and estimate")
  engine(r_tree_error(x$a, x$b, x$width, as.numeric(groups)))
}

#' @rdname population
#' @export
interval_gain <- function(lo, hi, truth, jp, n = NULL, level = 0.95) {
  flat <- function(x, what) as_rows(x, what)$values
  tidy(engine(r_interval_gain(
    flat(lo, "lo"), flat(hi, "hi"), flat(truth, "truth"),
    as.numeric(jp), optional_number(n), as.numeric(level)
  )))
}

# ---- the reference -------------------------------------------------------------------------------

#' The reference: the best answer that uses no information about the deaths
#'
#' Every gain divides the method's expected error by the expected error of the best answer that
#' uses no information about the deaths (for a VA method, the interview's answers). Under
#' version 1's design, in which every CSMF over the causes with test deaths is equally likely,
#' that answer is the uniform CSMF, and its expected errors are known exactly.
#'
#' - `reference_error()`: the expected total variation distance between the uniform CSMF and the
#'   true CSMF of `m` deaths.
#' - `uniform_error()`: the same for the uniform CSMF over all `J` causes of a method's list when
#'   only `jp` of them have deaths. `1 - uniform_error / reference_error` is the handicap.
#' - `reference_interval()`: the best constant interval for one cause's CSMF.
#' - `reference_interval_score()`: the expected interval score of those intervals, summed over
#'   the causes with test deaths.
#' - `interval_score()`: Gneiting and Raftery's interval score, which is the width of the
#'   interval plus `2 / (1 - level)` times the distance of a true value outside it.
#' - `chance_csmf_accuracy()`: the mean CSMF accuracy of the uniform answer, by simulation. It is
#'   the design's own chance level for the legacy chance-corrected CSMF accuracy, and it tends to
#'   Flaxman et al.'s constant, 0.632, as `jp` grows.
#' - `best_constant()`: the constant CSMF with the smallest expected total variation distance,
#'   given draws of true CSMFs. Version 1 never needs it, because there the answer is uniform. It
#'   is for other designs.
#' - `reference()`: a fixed CSMF, prepared for the test deaths, to replace the reference answer in
#'   version 2's R (see [score_v2()] and [realistic_gain()]). It is normalised over the method's
#'   list. The fraction on causes without test deaths is dropped and recorded, and the CSMF is
#'   normalised again over the causes with test deaths, with no floor. R measured against it says
#'   whether the method beats that CSMF, and it is not an `ava-metrics/2` score.
#'
#' @param jp The number of causes with test deaths, J'. At least 2.
#' @param J The number of causes on the method's list.
#' @param m The number of deaths (`Inf` for the whole population).
#' @param n The number of deaths. `NULL` gives the limit for the whole population.
#' @param level The level of the intervals.
#' @param lo,hi,truth Interval ends and true values, all of the same shape.
#' @param draws The number of simulated CSMFs.
#' @param seed The seed of the simulation.
#' @param threads As for [score()].
#' @param samples Draws of true CSMFs: a matrix with one CSMF in each row.
#' @param iterations The number of bisection steps.
#' @return `reference_interval()` returns the two ends, `lo` and `hi`; `interval_score()`, scores
#'   in the shape of `lo`; and `best_constant()`, a CSMF. `reference()` returns a list of class
#'   `ava_reference` with `label`, `checksum` (of the values as given), `causes` (the causes with
#'   test deaths, by ID), `shares` (the CSMF over them, summing to 1) and `dropped` (the fraction
#'   that was on causes without test deaths). The others return one number.
#' @examples
#' reference_error(jp = 3, m = 1)
#' reference_error(jp = 3, m = Inf)
#' uniform_error(jp = 3, J = 5, m = Inf)
#' reference_interval(jp = 10)
#' reference_interval_score(jp = 10)
#' interval_score(lo = 0.1, hi = 0.3, truth = 0.35)
#' chance_csmf_accuracy(jp = 3, draws = 10000, seed = 1, threads = 2)
#' best_constant(rbind(c(0.2, 0.8), c(0.3, 0.7), c(0.5, 0.5)))
#' d <- encode(c("a", "b", "c"), truth = c("a", "a", "b", "c"), calls = c("a", "b", "b", "c"))
#' reference(d, c(a = 1, b = 1, c = 1), label = "uniform")$shares
#' @references
#' Gneiting T, Raftery AE (2007). Strictly proper scoring rules, prediction, and estimation.
#' Journal of the American Statistical Association 102(477):359-378.
#' \doi{10.1198/016214506000001437}.
#' @name reference
NULL

#' @rdname reference
#' @export
reference_error <- function(jp, m) {
  engine(r_reference_error(as.numeric(jp), as.numeric(m)))
}

#' @rdname reference
#' @export
uniform_error <- function(jp, J, m) {
  engine(r_uniform_error(as.numeric(jp), as.numeric(J), as.numeric(m)))
}

#' @rdname reference
#' @export
reference_interval <- function(jp, n = NULL, level = 0.95) {
  out <- engine(r_reference_interval(as.numeric(jp), optional_number(n), as.numeric(level)))
  c(lo = out[1], hi = out[2])
}

#' @rdname reference
#' @export
reference_interval_score <- function(jp, n = NULL, level = 0.95) {
  engine(r_reference_interval_score(as.numeric(jp), optional_number(n), as.numeric(level)))
}

#' @rdname reference
#' @export
interval_score <- function(lo, hi, truth, level = 0.95) {
  if (!identical(dim(lo), dim(hi)) || !identical(dim(lo), dim(truth))) {
    refuse("lo, hi and truth must have the same shape")
  }
  out <- engine(r_interval_score(as.numeric(lo), as.numeric(hi), as.numeric(truth), as.numeric(level)))
  dim(out) <- dim(lo)
  out
}

#' @rdname reference
#' @export
chance_csmf_accuracy <- function(jp, draws = 400000, seed = 0, threads = NULL) {
  engine(r_chance_csmf_accuracy(
    as.numeric(jp), as.numeric(draws), as.numeric(seed), optional_number(threads)
  ))
}

#' @rdname reference
#' @export
best_constant <- function(samples, iterations = 60) {
  samples <- as_table(samples, "samples")
  engine(r_best_constant(as.numeric(t(samples)), as.numeric(ncol(samples)), as.numeric(iterations)))
}

# ---- legacy --------------------------------------------------------------------------------------

#' Legacy CSMF accuracy, as published
#'
#' For comparison with published results only.
#'
#' - `ava_metrics_csmf_accuracy()`: Murray et al.'s CSMF accuracy of numeric CSMFs, with the
#'   minimum taken over the whole list given. It does not check its inputs. [csmf_accuracy()],
#'   the measure for CSMFs labelled by cause, does check them. Both take the true CSMF first,
#'   because the measure is not symmetric.
#' - `legacy_csmf_accuracy()`: CSMF accuracy by Murray et al.'s protocol. The test deaths are
#'   resampled, at the split's own size, to CSMFs drawn uniformly from all possible CSMFs, and the
#'   method's CSMF is compared with the true CSMF of the resample. It gives the median and mean
#'   over the draws, and both chance corrections: Flaxman et al.'s 0.632, and the design's own
#'   chance level for the causes with test deaths.
#'
#' @param truth,estimate CSMFs: numeric vectors, or matrices with one CSMF in each row, with the
#'   true CSMF first.
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param rule `"counted"` or `"summed"`.
#' @param seed,design,split,threads As for [score()].
#' @param indeterminate What happens to the fraction given to no cause. `"redistribute"` rescales
#'   the CSMF over the causes, as published studies usually do. `"error"` leaves it out, so that
#'   it counts against the method.
#' @return `ava_metrics_csmf_accuracy()` returns one number, or one for each row.
#'   `legacy_csmf_accuracy()` returns a list with `median`, `mean`, `draws` (each draw's CSMF
#'   accuracy), `indeterminate`, `flaxman`, `chance_exact` and `chance_corrected_exact`.
#' @examples
#' ava_metrics_csmf_accuracy(c(0.5, 0.3, 0.2), c(0.4, 0.4, 0.2))
#'
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' legacy <- legacy_csmf_accuracy(d, "counted", seed = 1, design = design(legacy_draws = 200),
#'                                threads = 2)
#' legacy[c("median", "flaxman", "chance_corrected_exact")]
#' @references
#' Murray CJL, Lozano R, Flaxman AD, Vahdatpour A, Lopez AD (2011). Robust metrics for assessing
#' the performance of different verbal autopsy cause assignment methods in validation studies.
#' Population Health Metrics 9:28. \doi{10.1186/1478-7954-9-28}.
#'
#' Flaxman AD, Serina PT, Hernandez B, Murray CJL, Riley I, Lopez AD (2015). Measuring causes of
#' death in populations: a new metric that corrects cause-specific mortality fractions for
#' chance. Population Health Metrics 13:28. \doi{10.1186/s12963-015-0061-1}.
#' @name legacy
NULL

#' @rdname legacy
#' @export
ava_metrics_csmf_accuracy <- function(truth, estimate) {
  x <- row_pair(truth, estimate, "truth and estimate")
  engine(r_metrics_csmf_accuracy(x$a, x$b, x$width))
}

#' @rdname legacy
#' @export
legacy_csmf_accuracy <- function(d, rule, seed, design = NULL, split = 0,
                                 indeterminate = c("redistribute", "error"), threads = NULL) {
  indeterminate <- match.arg(indeterminate)
  out <- engine(r_legacy_csmf_accuracy(
    deaths_ptr(d), rule, as.numeric(seed), design_fields(design), as.numeric(split), indeterminate,
    optional_number(threads)
  ))
  record <- tidy(out$record)
  record$draws <- out$draws
  record
}

# ---- diagnostics ---------------------------------------------------------------------------------

#' Diagnostics
#'
#' Diagnostics that help explain a method's scores.
#'
#' - `confusion()`: counts of top calls by reference cause.
#' - `quantity_allocation()`: Pontius and Millones's division of the top-call errors, at the test
#'   deaths' own CSMF, into quantity and allocation, with `1 - accuracy = quantity + allocation`.
#'   Quantity errors distort the CSMF, and allocation errors cancel out in it.
#' - `home_composition()`: the method's home composition, the CSMF at which its CSMF errors
#'   cancel exactly. A method can look accurate for populations near its home composition and be
#'   wrong elsewhere, which is why the joint gain averages over all CSMFs.
#'
#' @param d Test deaths, from [encode()] or [deaths()].
#' @param rule `"counted"` or `"summed"`.
#' @return `confusion()` returns a matrix of counts with one row per cause with test deaths and
#'   one column per cause on the list, then a column `"(no cause)"`. `quantity_allocation()`
#'   returns a list with `accuracy`, `quantity` and `allocation`. `home_composition()` returns a
#'   list with `causes` (the causes with test deaths), `home` (the home composition over them)
#'   and `eigenvalue`. The eigenvalue is 1 when no output leaves the causes with test deaths;
#'   otherwise 1 minus the eigenvalue is the leak, the output that leaves them.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' d <- encode(causes, truth, calls = calls)
#' confusion(d)
#' quantity_allocation(d)
#' home_composition(d)$home
#' @references
#' Pontius RG, Millones M (2011). Death to Kappa: birth of quantity disagreement and allocation
#' disagreement for accuracy assessment. International Journal of Remote Sensing
#' 32(15):4407-4429. \doi{10.1080/01431161.2011.552923}.
#' @name diagnostics
NULL

#' @rdname diagnostics
#' @export
confusion <- function(d) {
  ptr <- deaths_ptr(d)
  causes <- engine(r_deaths_field(ptr, "causes"))
  in_play <- causes[engine(r_deaths_field(ptr, "in_play"))]
  by_row(engine(r_confusion(ptr)), length(causes) + 1L, list(in_play, c(causes, "(no cause)")))
}

#' @rdname diagnostics
#' @export
quantity_allocation <- function(d) {
  tidy(engine(r_quantity_allocation(deaths_ptr(d))))
}

#' @rdname diagnostics
#' @export
home_composition <- function(d, rule = "counted") {
  tidy(engine(r_home_composition(deaths_ptr(d), rule)))
}

# ---- comparing methods ---------------------------------------------------------------------------

#' Compare two methods
#'
#' - `paired_difference()`: the mean joint gain of method A minus that of method B, on the
#'   simulated populations they share. Score both with the same seed and split, so that the
#'   difference carries little simulation error.
#' - `dominance()`: how often one method beats the other on every axis, over units such as
#'   sites. The axes are version 1's two levels (individual and population) or version 2's three
#'   axes (I, P, R). With a Dirichlet prior on the three proportions (A dominates, B dominates,
#'   neither), it gives the probability that each proportion is the largest. Use these
#'   probabilities only over independent units. Over overlapping splits, the proportions only
#'   describe the splits.
#' - `corrected_interval()`: an interval for the mean of the differences in each split, corrected
#'   for the overlap between splits by Nadeau and Bengio's corrected resampled t.
#'
#' @param a,b For `paired_difference()`, the two methods' curves, from [joint_gain()] or the
#'   `curve` of a result. For `dominance()`, matrices with one row per unit and either two
#'   columns, the method's individual gain (`sca1`) and its CSMF gain (JG at `Inf`), or three
#'   columns, its axes I, P and R.
#' @param prior The Dirichlet prior on the three proportions.
#' @param draws The number of draws from the posterior.
#' @param seed The seed of the simulation.
#' @param diffs The difference in each split.
#' @param test_fraction The proportion of a study's deaths that are in each test split, between
#'   0 and 1.
#' @param level The level of the interval.
#' @return `paired_difference()` returns a list with `difference`, `se` (its Monte Carlo standard
#'   error) and `by_scale`. `dominance()` returns a list with `a_dominates`, `b_dominates`,
#'   `neither`, `p_a_most`, `p_b_most`, `p_neither_most`, `units` and `prior`.
#'   `corrected_interval()` returns a list with `mean`, `se`, `lo`, `hi` and `level`.
#' @examples
#' causes <- c("stroke", "malaria", "injury")
#' truth <- c("stroke", "stroke", "malaria", "malaria", "injury", "injury")
#' calls_a <- c("stroke", "malaria", "malaria", "malaria", "injury", "stroke")
#' calls_b <- c("stroke", "stroke", "stroke", "malaria", "injury", "stroke")
#' few <- design(max_draws = 4000)
#' a <- joint_gain(encode(causes, truth, calls = calls_a), "counted", seed = 1, design = few,
#'                  threads = 2)
#' b <- joint_gain(encode(causes, truth, calls = calls_b), "counted", seed = 1, design = few,
#'                  threads = 2)
#' paired_difference(a, b)$difference
#'
#' corrected_interval(c(0.02, 0.05, 0.01, 0.04, 0.03), test_fraction = 0.25)
#'
#' a <- rbind(c(0.60, 0.80), c(0.55, 0.70), c(0.50, 0.75))
#' b <- rbind(c(0.50, 0.70), c(0.60, 0.60), c(0.40, 0.70))
#' dominance(a, b, draws = 10000, seed = 1)$a_dominates
#' @references
#' Nadeau C, Bengio Y (2003). Inference for the generalization error. Machine Learning
#' 52:239-281. \doi{10.1023/A:1024068626366}.
#' @name compare
NULL

#' @rdname compare
#' @export
paired_difference <- function(a, b) {
  tidy(engine(r_paired_difference(curve_ptr(a), curve_ptr(b))))
}

#' @rdname compare
#' @export
dominance <- function(a, b, prior = c(1, 1, 1), draws = 100000, seed = 0) {
  a <- as_table(a, "a")
  b <- as_table(b, "b")
  if (!ncol(a) %in% c(2L, 3L) || ncol(b) != ncol(a)) {
    refuse("a and b must have the same columns: two (individual gain, CSMF gain) or three ",
           "(I, P, R)")
  }
  tidy(engine(r_dominance(
    as.numeric(t(a)), as.numeric(t(b)), as.numeric(ncol(a)), as.numeric(prior),
    as.numeric(draws), as.numeric(seed)
  )))
}

#' @rdname compare
#' @export
corrected_interval <- function(diffs, test_fraction, level = 0.95) {
  tidy(engine(r_corrected_interval(as.numeric(diffs), as.numeric(test_fraction), as.numeric(level))))
}
