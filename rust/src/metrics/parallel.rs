//! Simulated draws, run on as many threads as the caller asks for, with the caller's check between
//! batches.
//!
//! Every draw has its own random stream ([`super::rng`]), so a draw's value does not depend on
//! which thread computes it or when. Values come back in draw order, so everything computed from
//! them (means, sums, medians) is the same with any number of threads, or none.
//!
//! The number of threads is an argument of every function that simulates (`threads`), and never
//! a setting of the process.
//!
//! - 0 uses the current rayon pool, which has every core unless the caller runs inside a smaller
//!   pool or sets `RAYON_NUM_THREADS`.
//! - 1 uses the calling thread alone.
//! - n ≥ 2 uses a pool of n threads, made for the call and closed when it returns.
//!
//! Without the feature `parallel`, every call runs on the calling thread, whatever `threads` says.
//!
//! # Stopping
//!
//! Every function that simulates also takes `keep_going`, a check ([`KeepGoing`]) that the crate
//! asks on the calling thread before each batch of draws. For joint gain a batch is the design's
//! `batch`, or `joint_batch` for a joint method. A simulation with a fixed number of draws is
//! checked before each chunk, and a chunk draws at most [`CHECK_WORK`] deaths, or entries of a
//! drawn CSMF. When the check answers `false`, the call returns [`MetricsError::Interrupted`] and
//! no result. A batch already started runs to its end, so a stop takes effect within one batch.
//! Asking changes no value. The draws, and how they are batched within joint gain, are the same
//! with a check or without one, and whatever the check answers.

use std::cell::RefCell;

use super::error::{MetricsError, Result};

/// A caller's check, asked on the calling thread before each batch of draws: `true` to go on,
/// `false` to stop the call, which then returns [`MetricsError::Interrupted`] and no result.
///
/// The Python and R packages answer it from the interpreter, so that Ctrl-C or Escape stops a
/// long call. A Rust caller can answer it from anything, such as a flag set by another thread or
/// a deadline.
///
/// ```
/// use std::sync::atomic::{AtomicBool, Ordering};
/// use applyverbalautopsy::metrics::{KeepGoing, MetricsError, chance_csmf_accuracy};
///
/// let stop = AtomicBool::new(true); // set by another thread, for example
/// let mut keep_going = || !stop.load(Ordering::Relaxed);
/// let check: &mut KeepGoing<'_> = &mut keep_going;
/// let result = chance_csmf_accuracy(3, 1000, 1, 1, Some(check));
/// assert_eq!(result, Err(MetricsError::Interrupted));
/// ```
pub type KeepGoing<'a> = dyn FnMut() -> bool + 'a;

/// The most deaths (or entries of a drawn CSMF) that one chunk of a fixed-count simulation draws
/// between two checks. It is as many deaths as one batch of joint gain draws at 1,000 deaths in
/// the default design (2,000 populations of 1,000 deaths).
pub(crate) const CHECK_WORK: usize = 2_000_000;

/// Draws per chunk, for draws of `per_draw` deaths (or entries) each, and at least one.
pub(crate) fn per_check(per_draw: usize) -> usize {
    (CHECK_WORK / per_draw.max(1)).max(1)
}

/// The threads that simulate the draws of one call, and the caller's check.
pub(crate) struct Workers<'k, 'f> {
    #[cfg(feature = "parallel")]
    mode: Mode,
    /// Asked on the calling thread only, between batches; never shared with the threads.
    keep_going: RefCell<Option<&'k mut KeepGoing<'f>>>,
}

#[cfg(feature = "parallel")]
enum Mode {
    /// The current rayon pool (the global one, unless the caller installed another).
    Current,
    /// The calling thread alone.
    Calling,
    /// A pool of the caller's size, for this call only.
    Own(rayon::ThreadPool),
}

impl<'k, 'f> Workers<'k, 'f> {
    /// The workers for `threads` (0: the current pool; 1: the calling thread; n: a pool of n),
    /// with the caller's check, if any.
    pub(crate) fn new(
        threads: usize,
        keep_going: Option<&'k mut KeepGoing<'f>>,
    ) -> Result<Workers<'k, 'f>> {
        let keep_going = RefCell::new(keep_going);
        #[cfg(feature = "parallel")]
        {
            let mode = match threads {
                0 => Mode::Current,
                1 => Mode::Calling,
                n => Mode::Own(
                    rayon::ThreadPoolBuilder::new()
                        .num_threads(n)
                        .build()
                        .map_err(|e| MetricsError::Threads {
                            threads: n,
                            reason: e.to_string(),
                        })?,
                ),
            };
            Ok(Workers { mode, keep_going })
        }
        #[cfg(not(feature = "parallel"))]
        {
            let _ = threads;
            Ok(Workers { keep_going })
        }
    }

    /// Asks the caller's check whether to go on: `Ok` without a check or while it says so,
    /// [`MetricsError::Interrupted`] once it says stop. Called on the calling thread, before each
    /// batch.
    pub(crate) fn go_on(&self) -> Result<()> {
        let go_on = match self.keep_going.borrow_mut().as_mut() {
            Some(keep_going) => keep_going(),
            None => true,
        };
        if go_on {
            Ok(())
        } else {
            Err(MetricsError::Interrupted)
        }
    }

    /// The values of draws `first`, `first + 1`, …, `first + count − 1`, in that order. `init`
    /// makes one worker's scratch space; `draw` computes one draw with it.
    pub(crate) fn draws<S, T, I, F>(
        &self,
        first: u64,
        count: usize,
        init: I,
        draw: F,
    ) -> Result<Vec<T>>
    where
        T: Send,
        I: Fn() -> S + Sync + Send,
        F: Fn(u64, &mut S) -> Result<T> + Sync + Send,
    {
        #[cfg(feature = "parallel")]
        {
            use rayon::prelude::*;
            let parallel = || {
                (0..count)
                    .into_par_iter()
                    .map_init(&init, |s, i| draw(first + i as u64, s))
                    .collect()
            };
            match &self.mode {
                Mode::Current => parallel(),
                Mode::Own(pool) => pool.install(parallel),
                Mode::Calling => in_order(first, count, &init, &draw),
            }
        }
        #[cfg(not(feature = "parallel"))]
        in_order(first, count, &init, &draw)
    }

    /// Draws 0 to `count − 1`, in chunks of at most `chunk`, asking the caller's check before each
    /// chunk. The values are those of [`Workers::draws`] for the same draws, in the same order,
    /// whatever the chunk.
    pub(crate) fn draws_checked<S, T, I, F>(
        &self,
        count: usize,
        chunk: usize,
        init: I,
        draw: F,
    ) -> Result<Vec<T>>
    where
        T: Send,
        I: Fn() -> S + Sync + Send,
        F: Fn(u64, &mut S) -> Result<T> + Sync + Send,
    {
        let chunk = chunk.max(1);
        let mut out = Vec::with_capacity(count);
        while out.len() < count {
            self.go_on()?;
            let n = chunk.min(count - out.len());
            out.extend(self.draws(out.len() as u64, n, &init, &draw)?);
        }
        Ok(out)
    }
}

/// The draws one after another, on the calling thread.
fn in_order<S, T>(
    first: u64,
    count: usize,
    init: &impl Fn() -> S,
    draw: &impl Fn(u64, &mut S) -> Result<T>,
) -> Result<Vec<T>> {
    let mut s = init();
    (0..count).map(|i| draw(first + i as u64, &mut s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back_in_draw_order() {
        for threads in [0, 1, 2, 3] {
            let v = Workers::new(threads, None)
                .unwrap()
                .draws(
                    10,
                    1000,
                    || 0u64,
                    |k, calls| {
                        *calls += 1;
                        Ok(k)
                    },
                )
                .unwrap();
            assert_eq!(v, (10..1010).collect::<Vec<u64>>(), "threads = {threads}");
        }
    }

    #[test]
    fn an_error_stops_the_batch() {
        for threads in [0, 1, 2] {
            let r: Result<Vec<u64>> = Workers::new(threads, None).unwrap().draws(
                0,
                100,
                || (),
                |k, _| {
                    if k == 57 {
                        Err(super::super::error::value_error("draw 57", "failed"))
                    } else {
                        Ok(k)
                    }
                },
            );
            assert!(r.is_err(), "threads = {threads}");
        }
    }

    /// The draws run where `threads` says: on the calling thread for 1, and in a pool of exactly
    /// n threads for n ≥ 2, whatever the machine's number of cores.
    #[cfg(feature = "parallel")]
    #[test]
    fn draws_run_on_the_threads_asked_for() {
        let calling = std::thread::current().id();
        let one = Workers::new(1, None)
            .unwrap()
            .draws(0, 64, || (), |_, _| Ok(std::thread::current().id()))
            .unwrap();
        assert!(one.iter().all(|&id| id == calling));

        for n in [2, 3] {
            let seen = Workers::new(n, None)
                .unwrap()
                .draws(
                    0,
                    2000,
                    || (),
                    |_, _| {
                        Ok((
                            rayon::current_num_threads(),
                            rayon::current_thread_index(),
                            std::thread::current().id(),
                        ))
                    },
                )
                .unwrap();
            // Every draw ran in a pool of n threads, none of them the calling thread.
            assert!(seen.iter().all(|&(size, index, id)| size == n
                && index.is_some_and(|i| i < n)
                && id != calling));
        }
    }

    /// Chunking changes no value: the draws of `draws_checked` are those of `draws`, in order,
    /// for every chunk size and number of threads, with a check that always says go on.
    #[test]
    fn chunks_give_the_same_draws() {
        let draw = |k: u64, _: &mut ()| Ok(k.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 7);
        let whole = Workers::new(1, None)
            .unwrap()
            .draws(0, 1000, || (), draw)
            .unwrap();
        for threads in [0, 1, 2, 3] {
            for chunk in [0, 1, 7, 999, 1000, 5000] {
                let mut asked = 0;
                let mut keep_going = || {
                    asked += 1;
                    true
                };
                let got = Workers::new(threads, Some(&mut keep_going))
                    .unwrap()
                    .draws_checked(1000, chunk, || (), draw)
                    .unwrap();
                assert_eq!(got, whole, "threads = {threads}, chunk = {chunk}");
                assert_eq!(asked, 1000usize.div_ceil(chunk.max(1)));
            }
        }
    }

    /// A stop takes effect before the next chunk: the chunks already drawn are the only draws
    /// made, nothing is returned, and the check is not asked again.
    #[test]
    fn a_stop_takes_effect_before_the_next_chunk() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        for threads in [0, 1, 2] {
            let drawn = AtomicUsize::new(0);
            let mut asked = 0;
            let mut keep_going = || {
                asked += 1;
                asked < 4
            };
            let r = Workers::new(threads, Some(&mut keep_going))
                .unwrap()
                .draws_checked(
                    10_000,
                    1000,
                    || (),
                    |k, _| {
                        drawn.fetch_add(1, Ordering::Relaxed);
                        Ok(k)
                    },
                );
            assert_eq!(r, Err(MetricsError::Interrupted), "threads = {threads}");
            assert_eq!(drawn.load(Ordering::Relaxed), 3000, "threads = {threads}");
            assert_eq!(asked, 4);
        }
    }

    #[test]
    fn chunks_hold_at_most_the_work_of_one_batch() {
        assert_eq!(per_check(1000), 2000);
        assert_eq!(per_check(3), 666_666);
        assert_eq!(per_check(0), CHECK_WORK);
        assert_eq!(per_check(usize::MAX), 1);
    }
}
