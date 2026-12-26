# The package's records agree with one another.

test_that("the versions agree", {
  version <- as.character(utils::packageVersion("applyverbalautopsy"))
  # The R glue is built at the package's version.
  # (The tests run inside the package's namespace, which holds the glue's functions.)
  expect_identical(r_constants()$version, version)
  # The engine it was built with records the same version in every result.
  result <- score(toy(), "counted", 1, design = quick(), legacy = FALSE, threads = THREADS)
  expect_identical(result$package_version, version)

  root <- package_root()
  manifest <- file.path(root, "src", "rust", "Cargo.toml")
  skip_if_not(file.exists(manifest), "not in the package's source")
  lines <- readLines(manifest)
  expect_true(sprintf("version = \"%s\"", version) %in% lines)
  expect_true(sprintf("applyverbalautopsy = \"=%s\"", version) %in% lines)
  # R reads NEWS.md's versions from its headings; the first names this version.
  expect_identical(readLines(file.path(root, "NEWS.md"), n = 1L),
                   paste("# applyverbalautopsy", version))
})

test_that("every function of the Python package is here", {
  # The names of the Python package `applyverbalautopsy` and its modules `metrics` and
  # `standard`. Classes are made by functions (Deaths: deaths(); Design: design(); Thresholds:
  # thresholds(); Centre: centre(); Reference: reference()); a Curve's `at` and a Result's (or
  # ResultV2's) `to_json` and `headline_row` are functions; `metrics.csmf_accuracy` is
  # ava_metrics_csmf_accuracy();
  # `standard.csmf_accuracy` and `standard.concordance` are ava_standard_csmf_accuracy() and
  # ava_standard_concordance(); `Deaths.checksum` is checksum().
  python <- c(
    "csmf", "csmf_accuracy", "concordance", "concordance_top_k",
    "ava_standard_csmf_accuracy", "ava_standard_concordance", "SUM_TOLERANCE",
    "FLAXMAN_CHANCE", "METRIC_SET", "RANKS", "SCALES", "ZERO_PROBABILITY_FLAG",
    "deaths", "design", "at", "to_json", "headline_row", "checksum", "ava_metrics_csmf_accuracy",
    "best_constant", "chance_csmf_accuracy", "confusion", "corrected_interval", "dominance",
    "encode", "hit_rates", "home_composition", "information_gain", "interval_score",
    "interval_gain", "joint_gain", "legacy_csmf_accuracy", "mean_ccc", "outputs",
    "paired_difference", "population_error", "quantity_allocation", "ranked_calls",
    "reference_error", "reference_interval", "reference_interval_score",
    "relative_error_gain", "rows_to_csv", "rr3", "sca", "score", "srae", "tree_error", "tvd",
    "uniform_error",
    # Version 2.
    "METRIC_SET_2", "KAPPA", "FLOOR", "SENSITIVITY", "LOWER", "UPPER", "TIE_MARGIN", "AXES",
    "PARTS", "DEFAULT_PARTS", "MAX_OVERLAY", "COLOURS", "thresholds", "centre", "reference",
    "score_v2",    "realistic_gain", "sensitivity", "own_mix", "r_observed", "best_constant_exact",
    "expected_error", "individual", "summary_gain", "round3", "band", "profile", "grade",
    "summarise", "summarise_results", "transport", "paired_axes", "beats_at_zero",
    "display_order", "rows_to_csv_v2", "summarise_curves", "method_figure", "figure_checksum",
    "graphic"
  )
  expect_setequal(getNamespaceExports("applyverbalautopsy"), python)
})

test_that("the Python package has the same names", {
  root <- repository_root()
  skip_if(is.null(root), "not in the source repository")
  stub <- readLines(file.path(root, "python", "src", "applyverbalautopsy", "_engine.pyi"))
  functions <- sub("^def ([a-z_0-9]+)\\(.*", "\\1", grep("^def ", stub, value = TRUE))
  constants <- sub("^([A-Z_]+): Final.*", "\\1", grep("^[A-Z_]+: Final", stub, value = TRUE))
  ours <- getNamespaceExports("applyverbalautopsy")
  # The engine's `metrics_csmf_accuracy` (Python's `metrics.csmf_accuracy`) is R's
  # ava_metrics_csmf_accuracy(); its `standard_csmf_accuracy` and
  # `standard_concordance` (Python's module `standard`) are R's ava_standard_csmf_accuracy() and
  # ava_standard_concordance().
  functions[functions == "metrics_csmf_accuracy"] <- "ava_metrics_csmf_accuracy"
  standard <- startsWith(functions, "standard_")
  functions[standard] <- paste0("ava_", functions[standard])
  expect_identical(setdiff(functions, ours), character())
  # NO_CAUSE is Python's -1 for "no cause"; R has NA.
  expect_identical(setdiff(constants, ours), "NO_CAUSE")
})

test_that("the author's name, ORCID and contact agree everywhere they are stated", {
  root <- package_root()
  skip_if_not(file.exists(file.path(root, "inst", "NOTICE")), "not in the package's source")
  name <- "Samuel J. Clark"
  orcid <- "0000-0002-4929-6231"
  email <- "work@samclark.net"
  description <- paste(readLines(file.path(root, "DESCRIPTION")), collapse = "\n")
  expect_match(description, "person\\(\"Samuel J.\", \"Clark\"")
  expect_match(description, orcid, fixed = TRUE)
  expect_match(description, email, fixed = TRUE)
  for (file in c("README.md", file.path("inst", "NOTICE"))) {
    text <- paste(readLines(file.path(root, file)), collapse = "\n")
    expect_match(text, name, fixed = TRUE, info = file)
    expect_match(text, orcid, fixed = TRUE, info = file)
    expect_match(text, email, fixed = TRUE, info = file)
  }
  private <- paste0("sam", "@samclark.net")
  for (file in c("DESCRIPTION", "README.md", file.path("inst", "NOTICE"))) {
    text <- paste(readLines(file.path(root, file)), collapse = "\n")
    expect_false(grepl(private, text, fixed = TRUE), info = file)
  }
})

test_that("the README's examples run and give the stated values", {
  readme <- file.path(package_root(), "README.md")
  skip_if_not(file.exists(readme), "not in the package's source")
  text <- paste(readLines(readme), collapse = "\n")
  blocks <- regmatches(text, gregexpr("(?s)```r\n.*?```", text, perl = TRUE))[[1]]
  blocks <- sub("^```r\n", "", sub("```$", "", blocks))
  # The first block installs the package; the others use it.
  expect_length(blocks, 4)
  expect_match(blocks[1], "install_github")
  scope <- new.env(parent = asNamespace("applyverbalautopsy"))
  eval(parse(text = sub("library(applyverbalautopsy)", "", blocks[2], fixed = TRUE)), scope)
  # Scoring one split, as the comments state.
  values <- scope$result$axes_values
  expect_equal(values[[1]], 0.25, tolerance = 1e-12)
  expect_lt(abs(values[[2]] - 0.16), 0.005)
  expect_lt(abs(values[[3]] + 0.61), 0.005)
  expect_identical(scope$result$axes$profile, "S-S-N")
  expect_identical(scope$result$axes$grade, 2L)
  expect_equal(scope$result$axes$s, 0)
  expect_lt(abs(scope$result$version1$headline$jg_mean - 0.24), 0.005)
  # Summarising splits: three splits of the same deaths stand in for real ones.
  scope$results <- lapply(0:2, function(split) {
    score_v2(scope$d, rule = "counted", seed = 20261212, pi0 = scope$pi0, split = split,
             threads = 2)
  })
  eval(parse(text = blocks[3]), scope)
  expect_identical(scope$summary$grade, 2L)
  expect_match(scope$svg, "^<svg")
  eval(parse(text = blocks[4]), scope)
  expect_equal(concordance(scope$truth, scope$assigned)$mean, 0.5, tolerance = 1e-12)
  expect_equal(csmf_accuracy(csmf(scope$truth), csmf(scope$assigned)), 0.75, tolerance = 1e-12)
})
