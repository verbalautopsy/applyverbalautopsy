# Escape or Ctrl-C stops a long call: the engine asks R between batches of draws whether an
# interrupt is pending, stops, and R's own interrupt is raised, with no result.

# What happened to an expression: "interrupted" (R's interrupt reached the caller), or
# "finished".
outcome <- function(expr) {
  tryCatch({
    force(expr)
    "finished"
  }, interrupt = function(e) "interrupted")
}

# An interrupt, as R signals one: what a method sees when the user presses Escape while it runs.
interrupt_condition <- function() structure(list(), class = c("interrupt", "condition"))

test_that("the engine's stop is raised as R's interrupt", {
  # The glue's error when the engine stopped (MetricsError::Interrupted), as engine() receives it.
  expect_identical(interrupted_message, r_constants()$interrupted)
  expect_identical(outcome(engine(stop(interrupted_message))), "interrupted")
  # Any other error stays an error.
  expect_error(engine(stop("something else")), "^something else$")
})

test_that("an interrupt while the method runs stops the engine, and is raised in R", {
  d <- toy()
  calls <- 0
  method <- function(positions) {
    calls <<- calls + 1
    if (calls == 3) {
      signalCondition(interrupt_condition())
    }
    rep(1 / 3, 3)
  }
  joint <- design(joint_batch = 2, joint_max_draws = 50)
  expect_identical(
    outcome(joint_gain(d, "joint", 1, joint, csmf_of = method, threads = THREADS)),
    "interrupted"
  )
  # The engine stopped at once: the method was not called again.
  expect_identical(calls, 3)
  # Nothing is left pending: the same call runs to its end.
  calls <- -Inf
  curve <- joint_gain(d, "joint", 1, joint, csmf_of = method, threads = THREADS)
  expect_s3_class(curve, "ava_curve")
})

# A real Ctrl-C: SIGINT, sent to this R process by another process after `after` seconds. R
# marks an interrupt as pending, which the engine's check finds between batches of draws.
# Returns what happened, whether the call ended before the interrupt, and the seconds taken.
interrupt_after <- function(after, call) {
  system2("sh", c("-c", shQuote(sprintf("sleep %s; kill -INT %d", after, Sys.getpid()))),
          wait = FALSE)
  ended <- FALSE
  started <- proc.time()[["elapsed"]]
  got <- outcome({
    force(call)
    ended <- TRUE
    Sys.sleep(60) # if the call ended first, the interrupt arrives here
  })
  list(got = got, ended = ended, seconds = proc.time()[["elapsed"]] - started)
}

test_that("Ctrl-C stops a long simulation within a batch of draws", {
  skip_on_cran()
  skip_on_os("windows") # no SIGINT from another process
  # 20 million draws: minutes on one thread. Each chunk between checks is 40,000 draws.
  run <- interrupt_after(1, chance_csmf_accuracy(50, draws = 2e7, seed = 1, threads = 1))
  expect_identical(run$got, "interrupted")
  expect_false(run$ended)
  expect_lt(run$seconds, 1 + 10)
  # On several threads, the same.
  run <- interrupt_after(1, chance_csmf_accuracy(50, draws = 2e7, seed = 1, threads = THREADS))
  expect_identical(run$got, "interrupted")
  expect_false(run$ended)
  expect_lt(run$seconds, 1 + 10)
})

test_that("Ctrl-C stops a joint method that runs in R", {
  skip_on_cran()
  skip_on_os("windows")
  slow <- function(positions) {
    Sys.sleep(0.01)
    rep(1 / 3, 3)
  }
  long <- design(se_target = 1e-9) # 1,000 draws at each scale: 40 s of sleeping
  run <- interrupt_after(1, joint_gain(toy(), "joint", 1, long, csmf_of = slow, threads = 1))
  expect_identical(run$got, "interrupted")
  expect_false(run$ended)
  expect_lt(run$seconds, 1 + 10)
})
