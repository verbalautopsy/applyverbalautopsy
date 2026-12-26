# The toy deaths of the Python package's tests, with R's indices (from 1; NA for no cause).
CAUSES <- c("a", "b", "c")
TRUTH <- c(1, 2, 3, 1, 2, 3, 1, 2)
CALLS <- rbind(
  c(1, 2, 3), c(2, 1, 3), c(3, 2, 1), c(2, 1, 3),
  c(2, 3, 1), c(1, 3, 2), c(1, 2, 3), c(NA, NA, NA)
)
PROBS <- rbind(
  c(0.7, 0.2, 0.1), c(0.2, 0.7, 0.1), c(0.1, 0.2, 0.7), c(0.4, 0.5, 0.1),
  c(0.1, 0.6, 0.3), c(0.5, 0.1, 0.4), c(0.8, 0.1, 0.1), c(0.3, 0.3, 0.3)
)

toy <- function() deaths(CAUSES, TRUTH, CALLS, PROBS)

# Threads for every call that simulates: CRAN's checks allow at most two cores ("If running a
# package uses multiple threads/cores it must never use more than two simultaneously"). The
# engine's default (NULL) is every core.
THREADS <- 2

# A design that simulates little, for tests of everything but the simulated values.
quick <- function(...) design(max_draws = 2000, batch = 1000, legacy_draws = 100, ...)

# Where the package's source is, when the tests run from the source repository.
package_root <- function() normalizePath(test_path("..", ".."), mustWork = FALSE)

# The source repository's root (the folder that holds `rust/` and `r/`), or NULL when the tests
# run from a built package.
repository_root <- function() {
  root <- normalizePath(file.path(package_root(), ".."), mustWork = FALSE)
  if (file.exists(file.path(root, "rust", "Cargo.toml")) &&
        file.exists(file.path(root, "r", "DESCRIPTION"))) {
    root
  } else {
    NULL
  }
}
