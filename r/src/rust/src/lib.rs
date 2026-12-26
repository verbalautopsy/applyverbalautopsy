//! The R extension of `applyverbalautopsy`.
//!
//! It converts arguments and results between R and the Rust crate `applyverbalautopsy`, and
//! nothing else: every computation is the crate's. The R package's functions (`R/*.R`) check and
//! shape their arguments, call the functions here (all named `r_…`), and shape the results; the
//! documentation is theirs.
//!
//! How values cross between the two sides:
//! - a table crosses as one numeric vector, row by row, with its width;
//! - positions and cause indices count from 1 on the R side and are converted here; 0 stands for
//!   "no cause";
//! - a record of results (a Rust value that serialises) crosses as a nested list;
//! - deaths, curves and results stay in Rust, held by R as external pointers.
//!
//! A long call asks R between batches of draws whether the user has pressed Escape or Ctrl-C
//! (`interrupt`, the one module with `unsafe` code); if so, the engine stops and the call returns
//! the engine's `MetricsError::Interrupted`, which the R side turns into R's own interrupt.

// No `unsafe` but in the module `interrupt`, which allows it item by item, for the reason given
// there.
#![deny(unsafe_code)]

use std::collections::{BTreeMap, HashMap};

use applyverbalautopsy::metrics as m;
use applyverbalautopsy::{self as ava, MetricError, standard};
use extendr_api::prelude::*;
use extendr_api::serializer::to_robj;
use serde::Serialize;

type Res<T> = extendr_api::Result<T>;

// ---- conversions -------------------------------------------------------------------------

/// What went wrong, in words for someone working in R.
trait Problem {
    fn message(&self) -> String;
}

impl Problem for String {
    fn message(&self) -> String {
        self.clone()
    }
}

impl Problem for &str {
    fn message(&self) -> String {
        (*self).to_owned()
    }
}

/// The metric set's errors count deaths and positions from 0; R counts them from 1.
impl Problem for m::MetricsError {
    fn message(&self) -> String {
        use m::MetricsError::{Death, Label, Position};
        match self {
            Death {
                what,
                death,
                reason,
            } => format!("the {what} of death {} {reason}", death + 1),
            Label {
                what,
                death,
                label,
                reason,
            } => format!("the {what} of death {} ({label:?}) {reason}", death + 1),
            Position { position, deaths } => format!(
                "position {} is beyond the number of deaths ({deaths})",
                position + 1
            ),
            _ => self.to_string(),
        }
    }
}

macro_rules! problems_as_written {
    ($($error:ty),*) => {$(
        impl Problem for $error {
            fn message(&self) -> String {
                self.to_string()
            }
        }
    )*};
}
problems_as_written!(
    std::num::TryFromIntError,
    std::string::FromUtf8Error,
    serde_json::Error
);

/// An error for R, with its message.
fn err(e: impl Problem) -> Error {
    Error::Other(e.message())
}

/// A whole number, 0 or more, that R holds exactly (R's numbers are doubles).
fn whole(x: f64, what: &str) -> Res<u64> {
    const LARGEST: f64 = 9_007_199_254_740_992.0; // 2^53
    if x.is_finite() && x >= 0.0 && x.fract() == 0.0 && x <= LARGEST {
        Ok(x as u64)
    } else {
        Err(err(format!(
            "{what} must be a whole number from 0 to 2^53 (got {x})"
        )))
    }
}

fn count(x: f64, what: &str) -> Res<usize> {
    usize::try_from(whole(x, what)?).map_err(err)
}

/// A whole number, or `None` for R's NULL.
fn optional_whole(x: &Robj, what: &str) -> Res<Option<u64>> {
    if x.is_null() {
        return Ok(None);
    }
    let value = x
        .as_real()
        .ok_or_else(|| err(format!("{what} must be one number, or NULL")))?;
    whole(value, what).map(Some)
}

/// The number of threads that simulate the draws: NULL (or 0) for every core.
fn thread_count(x: &Robj) -> Res<usize> {
    match optional_whole(x, "threads")? {
        None => Ok(0),
        Some(n) => usize::try_from(n).map_err(err),
    }
}

fn split_number(x: f64) -> Res<u32> {
    u32::try_from(whole(x, "split")?).map_err(|_| err(format!("split must be 0 to {}", u32::MAX)))
}

fn size(m_: f64) -> Res<m::Size> {
    m::Size::from_f64(m_).map_err(err)
}

fn rule(name: &str) -> Res<m::Rule> {
    m::Rule::from_name(name).map_err(err)
}

/// Positions counted from 1, as positions counted from 0.
fn positions(x: &[f64], what: &str) -> Res<Vec<usize>> {
    x.iter()
        .map(|&p| match count(p, what)? {
            0 => Err(err(format!("{what} count from 1 (got 0)"))),
            p => Ok(p - 1),
        })
        .collect()
}

/// Positions counted from 0, as R's integers counted from 1.
fn from_one(x: impl IntoIterator<Item = usize>) -> Vec<i32> {
    x.into_iter().map(|p| p as i32 + 1).collect()
}

// R's vectors reach Rust through the functions below, and no other way. extendr reads a vector
// as a Rust slice on R's own data, and for an empty vector R gives a placeholder address that a
// slice may not hold (a debug build stops the process there). An empty vector is therefore
// answered here, before extendr looks at its data.

/// A numeric vector (R's doubles).
fn numbers(x: &Robj, what: &str) -> Res<Vec<f64>> {
    if !x.is_real() {
        return Err(err(format!("{what} must be numeric")));
    }
    if x.len() == 0 {
        return Ok(Vec::new());
    }
    x.as_real_vector()
        .ok_or_else(|| err(format!("{what} must be numeric")))
}

/// A character vector, with `None` for NA.
fn optional_labels(x: &Robj, what: &str) -> Res<Vec<Option<String>>> {
    if !x.is_string() {
        return Err(err(format!("{what} must be a character vector")));
    }
    if x.len() == 0 {
        return Ok(Vec::new());
    }
    let strings = Strings::try_from(x.clone())?;
    Ok(strings
        .iter()
        .map(|s| {
            (!s.is_na()).then(|| {
                let s: &str = s;
                s.to_owned()
            })
        })
        .collect())
}

/// A character vector of labels that must all be present.
fn labels(x: &Robj, what: &str) -> Res<Vec<String>> {
    optional_labels(x, what)?
        .into_iter()
        .map(|s| s.ok_or_else(|| err(format!("{what} has a missing value (NA)"))))
        .collect()
}

/// The elements of a list.
fn elements(x: &Robj, what: &str) -> Res<Vec<Robj>> {
    if !x.is_list() {
        return Err(err(format!("{what} must be a list")));
    }
    if x.len() == 0 {
        return Ok(Vec::new());
    }
    Ok(List::try_from(x.clone())?.values().collect())
}

/// A numeric vector, or `None` for R's NULL.
fn optional_numbers(x: &Robj, what: &str) -> Res<Option<Vec<f64>>> {
    if x.is_null() {
        return Ok(None);
    }
    numbers(x, what).map(Some)
}

/// The rows of a table that crossed as one vector.
fn rows(values: &[f64], width: usize) -> std::slice::Chunks<'_, f64> {
    values.chunks(width.max(1))
}

/// Two tables of the same shape, row by row.
fn row_pairs<'a>(
    a: &'a [f64],
    b: &'a [f64],
    width: usize,
    what: &str,
) -> Res<impl Iterator<Item = (&'a [f64], &'a [f64])>> {
    if a.len() != b.len() {
        return Err(err(format!("{what} must have the same shape")));
    }
    Ok(rows(a, width).zip(rows(b, width)))
}

/// A Rust value that serialises, as R lists and vectors (NaN stays NaN; `None` is NULL).
fn record<T: Serialize>(value: &T) -> Res<Robj> {
    to_robj(value)
}

/// The design given as an R list (the fields of `design()`), or version 1's for NULL.
fn design_from(x: &Robj) -> Res<m::Design> {
    if x.is_null() {
        return Ok(m::Design::default());
    }
    let list = List::try_from(x.clone()).map_err(|_| err("design must be made by design()"))?;
    let fields: HashMap<String, Robj> = HashMap::try_from(list)?;
    let number = |name: &str| -> Res<f64> {
        fields
            .get(name)
            .and_then(Robj::as_real)
            .ok_or_else(|| err(format!("the design needs one number for `{name}`")))
    };
    let scales = match fields.get("scales") {
        Some(s) if !s.is_null() => s
            .as_real_vector()
            .ok_or_else(|| err("the design's scales must be numbers"))?
            .into_iter()
            .map(size)
            .collect::<Res<Vec<_>>>()?,
        _ => m::SCALES.to_vec(),
    };
    let design = m::Design {
        scales,
        epsilon: number("epsilon")?,
        level: number("level")?,
        se_target: number("se_target")?,
        batch: count(number("batch")?, "batch")?,
        max_draws: count(number("max_draws")?, "max_draws")?,
        joint_batch: count(number("joint_batch")?, "joint_batch")?,
        joint_max_draws: count(number("joint_max_draws")?, "joint_max_draws")?,
        legacy_draws: count(number("legacy_draws")?, "legacy_draws")?,
    };
    design.validate().map_err(err)?;
    Ok(design)
}

// ---- stopping a long call (Escape or Ctrl-C) -----------------------------------------------

/// Whether the user has asked R to stop, by Escape or Ctrl-C (or by anything else that makes R
/// raise an interrupt).
///
/// The only `unsafe` code in the glue, allowed item by item, as the package's author decided on 14
/// December 2026.
/// Why: R's way to ask is `R_CheckUserInterrupt`, which does not return when an interrupt is
/// pending: it long-jumps to R's top level. A long jump across Rust frames that have something to
/// drop is undefined behaviour, and extendr has no safe wrapper for it. So it is called inside
/// `R_ToplevelExec`, which catches the jump and returns `FALSE` instead. The only Rust frame the
/// jump crosses is `check`, which holds nothing to drop. R's API may be called from R's own thread
/// only: the engine asks on the calling thread, which is R's.
mod interrupt {
    use std::ffi::{c_int, c_void};

    // Two functions of R's API (R_ext/Utils.h and Rinternals.h) that extendr-ffi does not declare.
    // `R_ToplevelExec` returns R's `Rboolean`, an `int`.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        fn R_CheckUserInterrupt();
        fn R_ToplevelExec(fun: Option<extern "C" fn(*mut c_void)>, data: *mut c_void) -> c_int;
    }

    /// Run by `R_ToplevelExec`: returns if no interrupt is pending, and long-jumps back to
    /// `R_ToplevelExec` if one is. It holds nothing that needs dropping.
    #[allow(unsafe_code)]
    extern "C" fn check(_: *mut c_void) {
        // SAFETY: called by R on R's thread, inside R_ToplevelExec, which catches the jump.
        unsafe { R_CheckUserInterrupt() }
    }

    /// True when an interrupt was pending. R has then dealt with it (it is no longer pending),
    /// and the caller must stop and let the R side raise it again.
    #[allow(unsafe_code)]
    pub(super) fn pending() -> bool {
        // SAFETY: called on R's thread (the engine asks on the calling thread); `check` takes no
        // data, and R_ToplevelExec returns normally whether or not `check` jumps.
        let completed = unsafe { R_ToplevelExec(Some(check), std::ptr::null_mut()) };
        completed == 0
    }
}

/// Runs a call of the engine that simulates, with an R function as `csmf_of` when one is given,
/// and R's check for Escape or Ctrl-C asked before each batch of draws.
///
/// The R side wraps the user's function so that it returns `list(value = <numeric>)`, or
/// `list(error = <message>)` when it fails, or `list(interrupt = TRUE)` when it was interrupted.
/// A message becomes the error of the whole call; an interrupt stops the engine as Escape between
/// batches does. When the engine stops on an interrupt, the call's error is the engine's
/// `MetricsError::Interrupted` text, which the R side (`engine()`) raises as R's own interrupt.
/// The engine calls a method, and asks its check, on the calling thread only, which is the thread
/// R runs on.
fn simulate<T>(
    csmf_of: &Robj,
    run: impl FnOnce(Option<&mut m::CsmfOf<'_>>, &mut m::KeepGoing<'_>) -> m::Result<T>,
) -> Res<T> {
    let mut keep_going = || !interrupt::pending();
    if csmf_of.is_null() {
        return run(None, &mut keep_going).map_err(err);
    }
    let function = csmf_of
        .as_function()
        .ok_or_else(|| err("csmf_of must be a function"))?;
    let failed = |message: String| m::MetricsError::Method(message);
    let mut method = |idx: &[usize]| -> m::Result<Vec<f64>> {
        let out = function
            .call(pairlist!(from_one(idx.iter().copied())))
            .map_err(|e| failed(e.to_string()))?;
        let list = List::try_from(out).map_err(|e| failed(e.to_string()))?;
        let fields: HashMap<String, Robj> =
            HashMap::try_from(list).map_err(|e: Error| failed(e.to_string()))?;
        if fields.contains_key("interrupt") {
            return Err(m::MetricsError::Interrupted);
        }
        if let Some(message) = fields.get("error").and_then(Robj::as_str) {
            return Err(failed(message.to_owned()));
        }
        fields
            .get("value")
            .and_then(Robj::as_real_vector)
            .ok_or_else(|| failed("csmf_of must return a numeric vector".to_owned()))
    };
    run(Some(&mut method), &mut keep_going).map_err(err)
}

/// A call of the engine that simulates without a method: R's check for Escape or Ctrl-C is asked
/// before each batch of draws.
fn interruptible<T>(run: impl FnOnce(&mut m::KeepGoing<'_>) -> m::Result<T>) -> Res<T> {
    simulate(&r!(NULL), |_, keep_going| run(keep_going))
}

// ---- the standard measures ---------------------------------------------------------------

/// Codes labels as indices in the order first seen, so that results keep the order of the data.
#[derive(Default)]
struct Codebook {
    index: HashMap<String, usize>,
    keys: Vec<String>,
}

impl Codebook {
    fn code(&mut self, label: &str) -> usize {
        if let Some(&k) = self.index.get(label) {
            return k;
        }
        let k = self.keys.len();
        self.index.insert(label.to_owned(), k);
        self.keys.push(label.to_owned());
        k
    }

    fn code_all(&mut self, x: &Robj, what: &str) -> Res<Vec<usize>> {
        Ok(labels(x, what)?.iter().map(|s| self.code(s)).collect())
    }

    /// A cause written by the crate as its index, named by its label.
    fn label(&self, debug: &str) -> String {
        debug
            .parse::<usize>()
            .ok()
            .and_then(|k| self.keys.get(k))
            .map_or_else(|| debug.to_owned(), |key| format!("{key:?}"))
    }

    /// The crate's error, with causes named by their labels.
    fn error(&self, e: MetricError) -> Error {
        err(match &e {
            MetricError::InvalidValue { cause, value } => format!(
                "cause {}: {value} is not a non-negative, finite fraction or count",
                self.label(cause)
            ),
            MetricError::UnknownCause { cause } => {
                format!("cause {} is not in the cause list", self.label(cause))
            }
            MetricError::RepeatedCause { death, cause } => format!(
                "the ranking of death {} names cause {} more than once",
                death + 1,
                self.label(cause)
            ),
            _ => e.to_string(),
        })
    }

    /// A cause list given by the caller, or `None` for R's NULL.
    fn list(&mut self, causes: &Robj) -> Res<Option<Vec<usize>>> {
        if causes.is_null() {
            return Ok(None);
        }
        self.code_all(causes, "causes").map(Some)
    }

    /// Fractions or counts by cause, coded.
    fn fractions(&mut self, names: &Robj, values: &[f64], what: &str) -> Res<BTreeMap<usize, f64>> {
        let names = labels(names, what)?;
        if names.len() != values.len() {
            return Err(err(format!("{what} must be a named numeric vector")));
        }
        let mut out = BTreeMap::new();
        for (name, &value) in names.iter().zip(values) {
            if out.insert(self.code(name), value).is_some() {
                return Err(err(format!("{what} names cause {name:?} more than once")));
            }
        }
        Ok(out)
    }

    /// The crate's concordance as a list, with causes named by their labels.
    fn concordance(&self, c: &ava::Concordance<usize>) -> List {
        let names: Vec<String> = c.by_cause.keys().map(|&k| self.keys[k].clone()).collect();
        let values: Vec<f64> = c.by_cause.values().copied().collect();
        list!(
            names = names,
            values = values,
            mean = c.mean,
            pooled = c.pooled,
            k = c.k as i32,
            causes = c.causes as i32
        )
    }
}

/// The fraction of deaths assigned to each cause: the causes, and their fractions.
/// @noRd
#[extendr]
fn r_csmf(causes: Robj) -> Res<List> {
    let mut book = Codebook::default();
    let codes = book.code_all(&causes, "causes")?;
    let out = ava::csmf(&codes);
    let names: Vec<String> = out.keys().map(|&k| book.keys[k].clone()).collect();
    let values: Vec<f64> = out.values().copied().collect();
    Ok(list!(names = names, values = values))
}

/// CSMF accuracy from two named vectors, given as their names and values.
/// @noRd
#[extendr]
fn r_csmf_accuracy(
    truth_names: Robj,
    truth: Robj,
    estimate_names: Robj,
    estimate: Robj,
    causes: Robj,
) -> Res<f64> {
    let truth = numbers(&truth, "truth")?;
    let estimate = numbers(&estimate, "estimate")?;
    let mut book = Codebook::default();
    let t = book.fractions(&truth_names, &truth, "truth")?;
    let e = book.fractions(&estimate_names, &estimate, "estimate")?;
    let result = match book.list(&causes)? {
        None => ava::csmf_accuracy(&t, &e),
        Some(list) => ava::csmf_accuracy_with_causes(&t, &e, &list),
    };
    result.map_err(|e| book.error(e))
}

/// Chance-corrected concordance of one assigned cause per death.
/// @noRd
#[extendr]
fn r_concordance(truth: Robj, assigned: Robj, causes: Robj) -> Res<List> {
    let mut book = Codebook::default();
    let t = book.code_all(&truth, "truth")?;
    let a = book.code_all(&assigned, "assigned")?;
    let result = match book.list(&causes)? {
        None => ava::concordance(&t, &a),
        Some(list) => ava::concordance_with_causes(&t, &a, &list),
    };
    let c = result.map_err(|e| book.error(e))?;
    Ok(book.concordance(&c))
}

/// Chance-corrected concordance of each death's top k causes (`ranked`: a list of rankings).
/// @noRd
#[extendr]
fn r_concordance_top_k(truth: Robj, ranked: Robj, k: f64, causes: Robj) -> Res<List> {
    let mut book = Codebook::default();
    let t = book.code_all(&truth, "truth")?;
    let mut r = Vec::with_capacity(ranked.len());
    for ranking in elements(&ranked, "ranked")? {
        r.push(book.code_all(&ranking, "each death's ranking")?);
    }
    let k = count(k, "k")?;
    let result = match book.list(&causes)? {
        None => ava::concordance_top_k(&t, &r, k),
        Some(list) => ava::concordance_top_k_with_causes(&t, &r, k, &list),
    };
    let c = result.map_err(|e| book.error(e))?;
    Ok(book.concordance(&c))
}

// ---- the standard measures by cause-list position (the crate's module `standard`) ----------

/// The module `standard`'s error, with deaths and causes counted from 1.
fn positional(e: MetricError) -> Error {
    let from_one = |cause: &str| {
        cause
            .parse::<usize>()
            .map_or_else(|_| cause.to_owned(), |k| (k + 1).to_string())
    };
    err(match &e {
        MetricError::InvalidValue { cause, value } => format!(
            "cause {}: {value} is not a non-negative, finite fraction or count",
            from_one(cause)
        ),
        MetricError::CauseIndex {
            death,
            index,
            causes,
        } => format!(
            "death {}: cause index {} is outside the cause list of {causes}",
            death + 1,
            index + 1
        ),
        MetricError::RepeatedCause { death, cause } => format!(
            "the ranking of death {} names cause {} more than once",
            death + 1,
            from_one(cause)
        ),
        _ => e.to_string(),
    })
}

/// A cause index counted from 1 (R's NA is NaN here), as one counted from 0.
fn cause_from_one(x: f64, what: &str) -> Res<usize> {
    const LARGEST: f64 = 9_007_199_254_740_992.0; // 2^53
    if x.is_nan() {
        return Err(err(format!("{what} has a missing value (NA)")));
    }
    if !((1.0..=LARGEST).contains(&x) && x.fract() == 0.0) {
        return Err(err(format!(
            "{what} must hold cause indices, whole numbers counted from 1 (got {x})"
        )));
    }
    Ok(x as usize - 1)
}

/// One death's ranking, counted from 1, as indices counted from 0. NA stands for no cause, and
/// may only fill the end of the ranking.
fn ranking_from_one(x: &[f64], death: usize) -> Res<Vec<usize>> {
    let causes = x.iter().take_while(|v| !v.is_nan()).count();
    if x[causes..].iter().any(|v| !v.is_nan()) {
        return Err(err(format!(
            "the ranking of death {} has a cause after NA; NA (no cause) may only fill the end of \
             a ranking",
            death + 1
        )));
    }
    let what = format!("the ranking of death {}", death + 1);
    x[..causes]
        .iter()
        .map(|&v| cause_from_one(v, &what))
        .collect()
}

/// CSMF accuracy of two CSMFs over one cause list, by position, with strict checks.
/// @noRd
#[extendr]
fn r_standard_csmf_accuracy(truth: Robj, estimate: Robj) -> Res<f64> {
    let truth = numbers(&truth, "truth")?;
    let estimate = numbers(&estimate, "estimate")?;
    standard::csmf_accuracy(&truth, &estimate).map_err(positional)
}

/// Chance-corrected concordance by position: `truth` and `ranked` (a list of numeric vectors, one
/// per death) count causes from 1; NA is no cause. `per_cause` is NaN where undefined.
/// @noRd
#[extendr]
fn r_standard_concordance(n_causes: f64, truth: Robj, ranked: Robj, k: f64) -> Res<List> {
    let n_causes = count(n_causes, "n_causes")?;
    let truth = numbers(&truth, "truth")?
        .iter()
        .map(|&x| cause_from_one(x, "truth"))
        .collect::<Res<Vec<usize>>>()?;
    let ranked = elements(&ranked, "ranked")?
        .iter()
        .enumerate()
        .map(|(i, r)| ranking_from_one(&numbers(r, "each death's ranking")?, i))
        .collect::<Res<Vec<Vec<usize>>>>()?;
    let k = count(k, "k")?;
    let c = standard::concordance(n_causes, &truth, &ranked, k).map_err(positional)?;
    let per_cause: Vec<f64> = c.per_cause.iter().map(|v| v.unwrap_or(f64::NAN)).collect();
    Ok(list!(
        k = c.k as i32,
        n_causes = c.n_causes as i32,
        per_cause = per_cause,
        mean = c.mean,
        pooled = c.pooled
    ))
}

// ---- the metric set: deaths and design ----------------------------------------------------

/// The engine's constants.
/// @noRd
#[extendr]
fn r_constants() -> List {
    let scales: Vec<f64> = m::SCALES.iter().map(|s| s.as_f64()).collect();
    list!(
        metric_set = m::METRIC_SET,
        scales = scales,
        ranks = m::RANKS as i32,
        zero_probability_flag = m::ZERO_PROBABILITY_FLAG,
        flaxman_chance = m::FLAXMAN_CHANCE,
        sum_tolerance = standard::SUM_TOLERANCE,
        interrupted = m::MetricsError::Interrupted.to_string(),
        version = env!("CARGO_PKG_VERSION")
    )
}

/// Test deaths from indices (from 1; a call of 0 is no cause); `calls` is n rows of three.
/// @noRd
#[extendr]
fn r_deaths_new(
    causes: Robj,
    truth: Robj,
    calls: Robj,
    probs: Robj,
) -> Res<ExternalPtr<m::Deaths>> {
    let truth = numbers(&truth, "truth")?;
    let calls = numbers(&calls, "calls")?;
    let causes = labels(&causes, "causes")?;
    let truth = positions(&truth, "reference causes")?;
    if calls.len() != truth.len() * m::RANKS {
        return Err(err(format!(
            "calls must have one row per death and {} columns of cause indices",
            m::RANKS
        )));
    }
    let calls = calls
        .chunks(m::RANKS)
        .map(|row| {
            let mut c: m::Calls = [None; m::RANKS];
            for (r, &k) in row.iter().enumerate() {
                c[r] = count(k, "a call")?.checked_sub(1);
            }
            Ok(c)
        })
        .collect::<Res<Vec<_>>>()?;
    let probs = optional_numbers(&probs, "probs")?;
    m::Deaths::new(causes, truth, calls, probs)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// Codes labelled data against the method's cause list. `calls` holds each death's calls row by
/// row (`width` to a row; NA for none), `probs` its probabilities row by row.
/// @noRd
#[extendr]
fn r_encode(
    causes: Robj,
    truth: Robj,
    calls: Robj,
    width: f64,
    probs: Robj,
    prob_ids: Robj,
    no_cause: Robj,
) -> Res<ExternalPtr<m::Deaths>> {
    let causes = labels(&causes, "causes")?;
    let truth = labels(&truth, "truth")?;
    let no_cause = labels(&no_cause, "no_cause")?;
    let calls = if calls.is_null() {
        None
    } else {
        let flat = optional_labels(&calls, "calls")?;
        let width = count(width, "the width of calls")?.max(1);
        Some(flat.chunks(width).map(<[_]>::to_vec).collect::<Vec<_>>())
    };
    let ids = if prob_ids.is_null() {
        None
    } else {
        Some(labels(&prob_ids, "prob_ids")?)
    };
    let values = optional_numbers(&probs, "probs")?;
    if let Some(v) = &values {
        let expected = ids.as_ref().map_or(causes.len(), Vec::len);
        if !v.is_empty() && v.len() != truth.len() * expected {
            return Err(err(format!(
                "probs must have one row per death and one column per ID ({} by {expected})",
                truth.len()
            )));
        }
    }
    let table = values.as_deref().map(|v| m::ProbTable {
        values: v,
        ids: ids.as_deref(),
    });
    m::encode(&causes, &truth, calls.as_deref(), table, &no_cause)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// One field of the deaths (indices from 1; a call of 0 is no cause; tables row by row).
/// @noRd
#[extendr]
fn r_deaths_field(d: ExternalPtr<m::Deaths>, name: &str) -> Res<Robj> {
    Ok(match name {
        "n" => r!(d.n() as i32),
        "J" => r!(d.j() as i32),
        "causes" => r!(d.causes().to_vec()),
        "truth" => r!(from_one(d.truth().iter().copied())),
        "calls" => {
            let flat: Vec<i32> = d
                .calls()
                .iter()
                .flat_map(|c| c.iter().map(|k| k.map_or(0, |k| k as i32 + 1)))
                .collect();
            r!(flat)
        }
        "probs" => d.probs().map_or(r!(NULL), |p| r!(p.to_vec())),
        "in_play" => r!(from_one(d.in_play())),
        _ => return Err(err(format!("deaths have no field `{name}`"))),
    })
}

/// The deaths at the given positions (from 1).
/// @noRd
#[extendr]
fn r_deaths_subset(d: ExternalPtr<m::Deaths>, at: Robj) -> Res<ExternalPtr<m::Deaths>> {
    let at = numbers(&at, "at")?;
    d.subset(&positions(&at, "positions")?)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// SHA-256 of the cause list and every input.
/// @noRd
#[extendr]
fn r_deaths_checksum(d: ExternalPtr<m::Deaths>) -> String {
    d.checksum()
}

/// Each death's top k causes from its probabilities, row by row (from 1; 0 where none).
/// @noRd
#[extendr]
fn r_ranked_calls(probs: Robj, width: f64, k: f64) -> Res<Vec<i32>> {
    let probs = numbers(&probs, "probs")?;
    let k = count(k, "k")?;
    if !(1..=m::RANKS).contains(&k) {
        return Err(err(format!("k must be 1 to {}", m::RANKS)));
    }
    Ok(m::ranked_calls(&probs, count(width, "the width of probs")?)
        .iter()
        .flat_map(|c| c[..k].iter().map(|x| x.map_or(0, |x| x as i32 + 1)))
        .collect())
}

/// Checks a design and returns it as recorded with each result.
/// @noRd
#[extendr]
fn r_design(fields: Robj) -> Res<Robj> {
    record(&design_from(&fields)?.record())
}

// ---- the metric set: curves and results ---------------------------------------------------

/// The joint-gain curve of a method under its declared CSMF rule.
/// @noRd
#[extendr]
fn r_joint_gain(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    design: Robj,
    split: f64,
    csmf_of: Robj,
    threads: Robj,
) -> Res<ExternalPtr<m::Curve>> {
    let r = rule(rule_name)?;
    let seed = whole(seed, "seed")?;
    let design = design_from(&design)?;
    let split = split_number(split)?;
    let threads = thread_count(&threads)?;
    simulate(&csmf_of, |method, keep_going| {
        m::joint_gain(
            &d,
            r,
            seed,
            &design,
            split,
            method,
            threads,
            Some(keep_going),
        )
    })
    .map(ExternalPtr::new)
}

/// A curve's rule, its scales column by column, and its summaries.
/// @noRd
#[extendr]
fn r_curve_fields(c: ExternalPtr<m::Curve>) -> List {
    let s = &c.scales;
    let column = |f: fn(&m::Scale) -> f64| -> Vec<f64> { s.iter().map(f).collect() };
    let exact: Vec<bool> = s.iter().map(|x| x.exact).collect();
    let short: Vec<bool> = s.iter().map(|x| x.short_of_target).collect();
    list!(
        rule = c.rule.name(),
        m = column(|x| x.m.as_f64()),
        gain = column(|x| x.gain),
        se = column(|x| x.se),
        draws = column(|x| x.draws as f64),
        short_of_target = short,
        error = column(|x| x.error),
        reference = column(|x| x.reference),
        exact = exact,
        size = column(|x| x.size.map_or(f64::NAN, |n| n as f64)),
        mean = c.mean(),
        min = c.min(),
        argmin = c.argmin().as_f64()
    )
}

/// The per-draw errors at scale m (NULL when the scale is exact).
/// @noRd
#[extendr]
fn r_curve_errors(c: ExternalPtr<m::Curve>, m_: f64) -> Res<Robj> {
    let scale = size(m_)
        .ok()
        .and_then(|s| c.at(s))
        .ok_or_else(|| err(format!("no scale {m_}")))?;
    Ok(if scale.exact {
        r!(NULL)
    } else {
        r!(scale.errors.clone())
    })
}

/// Scores one method on one test split by version 1 of AVA's metric set.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn r_score(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    method: &str,
    design: Robj,
    split: f64,
    csmf_of: Robj,
    legacy: bool,
    threads: Robj,
) -> Res<ExternalPtr<m::ScoreResult>> {
    let r = rule(rule_name)?;
    let seed = whole(seed, "seed")?;
    let design = design_from(&design)?;
    let split = split_number(split)?;
    let threads = thread_count(&threads)?;
    simulate(&csmf_of, |joint, keep_going| {
        m::score(
            &d,
            r,
            seed,
            method,
            &design,
            split,
            joint,
            legacy,
            threads,
            Some(keep_going),
        )
    })
    .map(ExternalPtr::new)
}

/// Everything but the per-draw values, as a nested list.
/// @noRd
#[extendr]
fn r_result_record(result: ExternalPtr<m::ScoreResult>) -> Res<Robj> {
    record(&*result)
}

/// The result's curve under the declared rule.
/// @noRd
#[extendr]
fn r_result_curve(result: ExternalPtr<m::ScoreResult>) -> ExternalPtr<m::Curve> {
    ExternalPtr::new(result.curve.clone())
}

/// The draws of the legacy CSMF accuracy (NULL without the legacy metrics).
/// @noRd
#[extendr]
fn r_result_draws(result: ExternalPtr<m::ScoreResult>) -> Robj {
    result
        .legacy
        .as_ref()
        .and_then(|l| l.csmf_accuracy.as_ref())
        .map_or(r!(NULL), |a| r!(a.draws.clone()))
}

/// The warnings to read beside the scores.
/// @noRd
#[extendr]
fn r_result_flags(result: ExternalPtr<m::ScoreResult>) -> Vec<String> {
    result.flags()
}

/// Everything but the per-draw values, as JSON (NaN written as null).
/// @noRd
#[extendr]
fn r_result_json(result: ExternalPtr<m::ScoreResult>, indent: Robj) -> Res<String> {
    let Some(n) = optional_whole(&indent, "indent")? else {
        return result.to_json().map_err(err);
    };
    let spaces = " ".repeat(usize::try_from(n).map_err(err)?);
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(spaces.as_bytes());
    let mut serializer = serde_json::Serializer::with_formatter(&mut buf, formatter);
    result.serialize(&mut serializer).map_err(err)?;
    String::from_utf8(buf).map_err(err)
}

/// One flat row for tables: its names, and its values.
/// @noRd
#[extendr]
fn r_result_row(result: ExternalPtr<m::ScoreResult>) -> Res<List> {
    let row = result.headline_row();
    let names: Vec<String> = row.iter().map(|(k, _)| k.clone()).collect();
    let values = row
        .iter()
        .map(|(_, v)| record(v))
        .collect::<Res<Vec<Robj>>>()?;
    Ok(list!(names = names, values = List::from_values(values)))
}

/// The headline rows of several results as CSV text.
/// @noRd
#[extendr]
fn r_rows_to_csv(results: Robj) -> Res<String> {
    let inner = elements(&results, "results")?
        .into_iter()
        .map(|r| {
            ExternalPtr::<m::ScoreResult>::try_from(r)
                .map(|p| (*p).clone())
                .map_err(|_| err("rows_to_csv needs results made by score()"))
        })
        .collect::<Res<Vec<m::ScoreResult>>>()?;
    Ok(m::rows_to_csv(&inner))
}

/// Each death's contribution to a CSMF: n rows of J + 1, row by row.
/// @noRd
#[extendr]
fn r_outputs(d: ExternalPtr<m::Deaths>, rule_name: &str) -> Res<Vec<f64>> {
    m::outputs(&d, rule(rule_name)?).map_err(err)
}

/// The error of a method's CSMF for one set of deaths (positions from 1, repeats allowed).
/// @noRd
#[extendr]
fn r_population_error(d: ExternalPtr<m::Deaths>, rule_name: &str, at: Robj) -> Res<f64> {
    let at = numbers(&at, "at")?;
    m::population_error(&d, rule(rule_name)?, &positions(&at, "positions")?).map_err(err)
}

/// Total variation distance between CSMFs, row by row.
/// @noRd
#[extendr]
fn r_tvd(a: Robj, b: Robj, width: f64) -> Res<Vec<f64>> {
    let a = numbers(&a, "a")?;
    let b = numbers(&b, "b")?;
    let width = count(width, "the width")?;
    Ok(row_pairs(&a, &b, width, "a and b")?
        .map(|(x, y)| m::tvd(x, y))
        .collect())
}

// ---- the metric set: reference, individual, population, diagnostics, comparison -----------

/// E TVD(uniform, true CSMF) for m deaths (Inf: the whole population).
/// @noRd
#[extendr]
fn r_reference_error(jp: f64, m_: f64) -> Res<f64> {
    m::reference_error(count(jp, "jp")?, size(m_)?).map_err(err)
}

/// E TVD(uniform over all J causes, true CSMF) when only J' causes have deaths.
/// @noRd
#[extendr]
fn r_uniform_error(jp: f64, j: f64, m_: f64) -> Res<f64> {
    m::uniform_error(count(jp, "jp")?, count(j, "J")?, size(m_)?).map_err(err)
}

/// The best constant interval for one cause's fraction: its two ends.
/// @noRd
#[extendr]
fn r_reference_interval(jp: f64, n: Robj, level: f64) -> Res<Vec<f64>> {
    let (lo, hi) =
        m::reference_interval(count(jp, "jp")?, optional_whole(&n, "n")?, level).map_err(err)?;
    Ok(vec![lo, hi])
}

/// Expected interval score of the reference intervals, summed over the causes with test deaths.
/// @noRd
#[extendr]
fn r_reference_interval_score(jp: f64, n: Robj, level: f64) -> Res<f64> {
    m::reference_interval_score(count(jp, "jp")?, optional_whole(&n, "n")?, level).map_err(err)
}

/// Gneiting and Raftery's interval score, element by element.
/// @noRd
#[extendr]
fn r_interval_score(lo: Robj, hi: Robj, truth: Robj, level: f64) -> Res<Vec<f64>> {
    let lo = numbers(&lo, "lo")?;
    let hi = numbers(&hi, "hi")?;
    let truth = numbers(&truth, "truth")?;
    if lo.len() != hi.len() || lo.len() != truth.len() {
        return Err(err("lo, hi and truth must have the same shape"));
    }
    Ok((0..lo.len())
        .map(|i| m::interval_score(lo[i], hi[i], truth[i], level))
        .collect())
}

/// Mean CSMF accuracy of the uniform answer under Dirichlet(1) over J' causes (simulated).
/// @noRd
#[extendr]
fn r_chance_csmf_accuracy(jp: f64, draws: f64, seed: f64, threads: Robj) -> Res<f64> {
    let (jp, draws) = (count(jp, "jp")?, count(draws, "draws")?);
    let (seed, threads) = (whole(seed, "seed")?, thread_count(&threads)?);
    interruptible(|keep_going| m::chance_csmf_accuracy(jp, draws, seed, threads, Some(keep_going)))
}

/// The best constant CSMF for expected TVD, given draws of true CSMFs (row by row).
/// @noRd
#[extendr]
fn r_best_constant(samples: Robj, width: f64, iterations: f64) -> Res<Vec<f64>> {
    let samples = numbers(&samples, "samples")?;
    m::best_constant(
        &samples,
        count(width, "the width of samples")?,
        count(iterations, "iterations")?,
    )
    .map_err(err)
}

/// s_j(k) for each cause with test deaths.
/// @noRd
#[extendr]
fn r_hit_rates(d: ExternalPtr<m::Deaths>, k: f64) -> Res<Vec<f64>> {
    m::hit_rates(&d, count(k, "k")?).map_err(err)
}

/// Standardised chance-corrected accuracy, top k.
/// @noRd
#[extendr]
fn r_sca(d: ExternalPtr<m::Deaths>, k: f64, standard: Robj) -> Res<f64> {
    let standard = optional_numbers(&standard, "standard")?;
    m::sca(&d, count(k, "k")?, standard.as_deref()).map_err(err)
}

/// Rank-weighted credit.
/// @noRd
#[extendr]
fn r_rr3(d: ExternalPtr<m::Deaths>) -> Res<f64> {
    m::rr3(&d).map_err(err)
}

/// Information gain, and the proportion of deaths whose true cause got probability 0.
/// @noRd
#[extendr]
fn r_information_gain(d: ExternalPtr<m::Deaths>, epsilon: f64) -> Res<Vec<f64>> {
    let (gain, zero) = m::information_gain(&d, epsilon).map_err(err)?;
    Ok(vec![gain, zero])
}

/// Legacy: Murray et al.'s mean chance-corrected concordance.
/// @noRd
#[extendr]
fn r_mean_ccc(d: ExternalPtr<m::Deaths>, k: f64) -> Res<f64> {
    m::mean_ccc(&d, count(k, "k")?).map_err(err)
}

/// Interval gain and coverage of CSMF intervals (draws by causes with test deaths, row by row).
/// @noRd
#[extendr]
fn r_interval_gain(lo: Robj, hi: Robj, truth: Robj, jp: f64, n: Robj, level: f64) -> Res<Robj> {
    let lo = numbers(&lo, "lo")?;
    let hi = numbers(&hi, "hi")?;
    let truth = numbers(&truth, "truth")?;
    let out = m::interval_gain(
        &lo,
        &hi,
        &truth,
        count(jp, "jp")?,
        optional_whole(&n, "n")?,
        level,
    )
    .map_err(err)?;
    record(&out)
}

/// Smoothed relative absolute error, row by row, the truth first.
/// @noRd
#[extendr]
fn r_srae(truth: Robj, estimate: Robj, width: f64, n: f64) -> Res<Vec<f64>> {
    let truth = numbers(&truth, "truth")?;
    let estimate = numbers(&estimate, "estimate")?;
    let n = whole(n, "n")?;
    let width = count(width, "the width")?;
    Ok(row_pairs(&truth, &estimate, width, "truth and estimate")?
        .map(|(t, e)| m::srae(t, e, n))
        .collect())
}

/// Relative-error gain for the whole population, for per-death rules.
/// @noRd
#[extendr]
fn r_relative_error_gain(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    design: Robj,
    split: f64,
    threads: Robj,
) -> Res<f64> {
    let (r, seed) = (rule(rule_name)?, whole(seed, "seed")?);
    let (design, split) = (design_from(&design)?, split_number(split)?);
    let threads = thread_count(&threads)?;
    interruptible(|keep_going| {
        m::relative_error_gain(&d, r, seed, &design, split, threads, Some(keep_going))
    })
}

/// The tree error, row by row, the truth first.
/// @noRd
#[extendr]
fn r_tree_error(truth: Robj, estimate: Robj, width: f64, groups: Robj) -> Res<Vec<f64>> {
    let truth = numbers(&truth, "truth")?;
    let estimate = numbers(&estimate, "estimate")?;
    let groups = numbers(&groups, "groups")?;
    let groups = groups
        .iter()
        .map(|&g| {
            if g.is_finite() && g.fract() == 0.0 {
                Ok(g as i64)
            } else {
                Err(err("groups must be whole numbers"))
            }
        })
        .collect::<Res<Vec<i64>>>()?;
    let width = count(width, "the width")?;
    row_pairs(&truth, &estimate, width, "truth and estimate")?
        .map(|(t, e)| m::tree_error(t, e, &groups).map_err(err))
        .collect()
}

/// Legacy: Murray et al.'s CSMF accuracy over the whole list given, row by row, the truth first.
/// @noRd
#[extendr]
fn r_metrics_csmf_accuracy(truth: Robj, estimate: Robj, width: f64) -> Res<Vec<f64>> {
    let truth = numbers(&truth, "truth")?;
    let estimate = numbers(&estimate, "estimate")?;
    let width = count(width, "the width")?;
    Ok(row_pairs(&truth, &estimate, width, "truth and estimate")?
        .map(|(t, e)| m::csmf_accuracy(t, e))
        .collect())
}

/// Legacy CSMF accuracy by Murray et al.'s protocol, with the chance corrections.
/// @noRd
#[extendr]
fn r_legacy_csmf_accuracy(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    design: Robj,
    split: f64,
    indeterminate: &str,
    threads: Robj,
) -> Res<List> {
    let how = match indeterminate {
        "redistribute" => m::Indeterminate::Redistribute,
        "error" => m::Indeterminate::Error,
        _ => return Err(err("indeterminate must be 'redistribute' or 'error'")),
    };
    let (r, seed) = (rule(rule_name)?, whole(seed, "seed")?);
    let (design, split) = (design_from(&design)?, split_number(split)?);
    let threads = thread_count(&threads)?;
    let out = interruptible(|keep_going| {
        m::legacy_csmf_accuracy(&d, r, seed, &design, split, how, threads, Some(keep_going))
    })?;
    Ok(list!(record = record(&out)?, draws = out.draws.clone()))
}

/// Counts of top calls by reference cause, row by row (causes with test deaths by J + 1).
/// @noRd
#[extendr]
fn r_confusion(d: ExternalPtr<m::Deaths>) -> Vec<f64> {
    m::confusion(&d).iter().map(|&x| x as f64).collect()
}

/// Pontius and Millones's split of the top-1 errors.
/// @noRd
#[extendr]
fn r_quantity_allocation(d: ExternalPtr<m::Deaths>) -> Res<Robj> {
    record(&m::quantity_allocation(&d))
}

/// The method's home composition over the causes with test deaths.
/// @noRd
#[extendr]
fn r_home_composition(d: ExternalPtr<m::Deaths>, rule_name: &str) -> Res<Robj> {
    record(&m::home_composition(&d, rule(rule_name)?).map_err(err)?)
}

/// Mean joint gain of A minus B, on their common draws.
/// @noRd
#[extendr]
fn r_paired_difference(a: ExternalPtr<m::Curve>, b: ExternalPtr<m::Curve>) -> Res<Robj> {
    record(&m::paired_difference(&a, &b).map_err(err)?)
}

/// The probability that one method beats another on every axis (`a`, `b`: rows of `width`, two
/// for version 1's levels or three for version 2's axes, row by row).
/// @noRd
#[extendr]
fn r_dominance(a: Robj, b: Robj, width: f64, prior: Robj, draws: f64, seed: f64) -> Res<Robj> {
    let a = numbers(&a, "a")?;
    let b = numbers(&b, "b")?;
    let prior = numbers(&prior, "prior")?;
    let prior: [f64; 3] = prior
        .try_into()
        .map_err(|_| err("prior must be three numbers"))?;
    let (draws, seed) = (count(draws, "draws")?, whole(seed, "seed")?);
    let out = match count(width, "width")? {
        2 => {
            let rows =
                |x: &[f64]| -> Vec<[f64; 2]> { x.chunks_exact(2).map(|p| [p[0], p[1]]).collect() };
            m::dominance(&rows(&a), &rows(&b), prior, draws, seed)
        }
        3 => {
            let rows = |x: &[f64]| -> Vec<[f64; 3]> {
                x.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect()
            };
            m::dominance(&rows(&a), &rows(&b), prior, draws, seed)
        }
        _ => return Err(err("a and b must have two columns or three")),
    }
    .map_err(err)?;
    record(&out)
}

/// Interval for the mean of per-split differences, corrected for the overlap between splits.
/// @noRd
#[extendr]
fn r_corrected_interval(diffs: Robj, test_fraction: f64, level: f64) -> Res<Robj> {
    let diffs = numbers(&diffs, "diffs")?;
    record(&m::corrected_interval(&diffs, test_fraction, level).map_err(err)?)
}

// ---- the metric set's version 2: three axes ----------------------------------------------------

/// The thresholds from their lower and upper values (I, P, R), or the placeholders for NULL.
fn thresholds_from(lower: &Robj, upper: &Robj) -> Res<m::Thresholds> {
    let three = |x: &Robj, what: &str, default: [f64; 3]| -> Res<[f64; 3]> {
        match optional_numbers(x, what)? {
            None => Ok(default),
            Some(v) => v
                .try_into()
                .map_err(|_| err(format!("{what} must be three numbers, for I, P and R"))),
        }
    };
    let t = m::Thresholds {
        lower: three(lower, "lower", m::LOWER)?,
        upper: three(upper, "upper", m::UPPER)?,
    };
    t.validate().map_err(err)?;
    Ok(t)
}

/// Three bands by name ("none", "some" or "good"), in the order I, P, R.
fn bands_from(x: &Robj) -> Res<[m::Band; 3]> {
    let bands = labels(x, "bands")?
        .iter()
        .map(|b| m::Band::from_name(b).map_err(err))
        .collect::<Res<Vec<_>>>()?;
    bands
        .try_into()
        .map_err(|_| err("give three bands, for I, P and R"))
}

/// Rows of (I, P, R) that crossed as one vector, row by row.
fn axes_rows(values: &Robj, what: &str) -> Res<Vec<m::Axes>> {
    let v = numbers(values, what)?;
    if v.len() % 3 != 0 {
        return Err(err(format!("{what} must have three columns: I, P and R")));
    }
    Ok(v.chunks_exact(3)
        .map(|r| m::Axes {
            i: r[0],
            p: r[1],
            r: r[2],
        })
        .collect())
}

/// The engine's values held by R in a list, each by its pointer.
fn held<T: Clone + 'static>(x: &Robj, what: &str, made_by: &str) -> Res<Vec<T>> {
    elements(x, what)?
        .into_iter()
        .map(|r| {
            ExternalPtr::<T>::try_from(r)
                .map(|p| (*p).clone())
                .map_err(|_| err(format!("{what} must be made by {made_by}")))
        })
        .collect()
}

/// An optional value of the engine, as its pointer or NULL.
fn pointer_or_null<T: 'static>(x: Option<T>) -> Robj {
    x.map_or(r!(NULL), |v| ExternalPtr::new(v).into())
}

/// A reference made by `reference()`, or NULL for none.
fn optional_reference(x: &Robj) -> Res<Option<m::Reference>> {
    if x.is_null() {
        return Ok(None);
    }
    ExternalPtr::<m::Reference>::try_from(x.clone())
        .map(|p| Some((*p).clone()))
        .map_err(|_| err("reference must be made by reference(), or NULL"))
}

/// A curve's points summarised over splits, column by column (NA where there is no interval).
fn points_fields(points: &[m::CurvePoint]) -> List {
    let column = |f: fn(&m::CurvePoint) -> f64| -> Vec<f64> { points.iter().map(f).collect() };
    list!(
        m = column(|p| p.m.as_f64()),
        value = column(|p| p.value),
        lo = column(|p| p.interval.map_or(f64::NAN, |i| i.0)),
        hi = column(|p| p.interval.map_or(f64::NAN, |i| i.1))
    )
}

/// R at each value of κ, column by column.
fn spreads_fields(spreads: &[m::Spread]) -> List {
    let column = |f: fn(&m::Spread) -> f64| -> Vec<f64> { spreads.iter().map(f).collect() };
    let short: Vec<bool> = spreads.iter().map(|s| s.scale.short_of_target).collect();
    list!(
        kappa = column(|s| s.kappa),
        gain = column(|s| s.scale.gain),
        se = column(|s| s.scale.se),
        draws = column(|s| s.scale.draws as f64),
        short_of_target = short,
        error = column(|s| s.scale.error),
        reference = column(|s| s.scale.reference)
    )
}

/// The constants of version 2.
/// @noRd
#[extendr]
fn r_constants_v2() -> List {
    list!(
        metric_set = m::METRIC_SET_2,
        kappa = m::KAPPA,
        floor = m::FLOOR,
        sensitivity = m::SENSITIVITY.to_vec(),
        lower = m::LOWER.to_vec(),
        upper = m::UPPER.to_vec(),
        tie_margin = m::TIE_MARGIN,
        axes = m::AXES.to_vec(),
        parts = m::Parts::NAMES.to_vec(),
        default_parts = m::Parts::default().names(),
        max_overlay = m::MAX_OVERLAY as i32,
        colours = m::COLOURS.to_vec()
    )
}

/// The thresholds, checked: `list(lower, upper)`.
/// @noRd
#[extendr]
fn r_thresholds(lower: Robj, upper: Robj) -> Res<List> {
    let t = thresholds_from(&lower, &upper)?;
    Ok(list!(lower = t.lower.to_vec(), upper = t.upper.to_vec()))
}

/// π₀ made ready for the deaths `d`, from its cause IDs and values.
/// @noRd
#[extendr]
fn r_centre_new(
    d: ExternalPtr<m::Deaths>,
    ids: Robj,
    values: Robj,
    label: &str,
    floor: f64,
) -> Res<ExternalPtr<m::Centre>> {
    let ids = labels(&ids, "pi0's names")?;
    let values = numbers(&values, "pi0")?;
    m::Centre::new(&d, &ids, &values, label, floor)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// A centre's fields, as a nested list.
/// @noRd
#[extendr]
fn r_centre_record(c: ExternalPtr<m::Centre>) -> Res<Robj> {
    record(&*c)
}

/// A reference for R made ready for the deaths `d`, from its cause IDs and values.
/// @noRd
#[extendr]
fn r_reference_new(
    d: ExternalPtr<m::Deaths>,
    ids: Robj,
    values: Robj,
    label: &str,
) -> Res<ExternalPtr<m::Reference>> {
    let ids = labels(&ids, "the reference's names")?;
    let values = numbers(&values, "the reference")?;
    m::Reference::new(&d, &ids, &values, label)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// A reference's fields, as a nested list.
/// @noRd
#[extendr]
fn r_reference_record(r: ExternalPtr<m::Reference>) -> Res<Robj> {
    record(&*r)
}

/// Scores one method on one test split by version 2 of AVA's metric set. `ids` and `values` give
/// π₀ (NULL without it); `ref_ids` and `ref_values` a reference for R (NULL for version 2's R);
/// `parts` names the parts (NULL for the default).
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn r_score_v2(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    method: &str,
    design: Robj,
    ids: Robj,
    values: Robj,
    pi0_label: &str,
    kappa: f64,
    sensitivity: Robj,
    floor: f64,
    ref_ids: Robj,
    ref_values: Robj,
    reference_label: &str,
    split: f64,
    csmf_of: Robj,
    parts: Robj,
    lower: Robj,
    upper: Robj,
    threads: Robj,
) -> Res<ExternalPtr<m::ScoreResultV2>> {
    let r = rule(rule_name)?;
    let seed = whole(seed, "seed")?;
    let design = design_from(&design)?;
    let split = split_number(split)?;
    let threads = thread_count(&threads)?;
    let parts = if parts.is_null() {
        m::Parts::default()
    } else {
        m::Parts::from_names(&labels(&parts, "parts")?).map_err(err)?
    };
    let thresholds = thresholds_from(&lower, &upper)?;
    let reference = if ref_ids.is_null() {
        None
    } else {
        let ids = labels(&ref_ids, "the reference's names")?;
        let values = numbers(&ref_values, "the reference")?;
        Some(ids.into_iter().zip(values).collect())
    };
    let realistic = if ids.is_null() {
        None
    } else {
        let ids = labels(&ids, "pi0's names")?;
        let values = numbers(&values, "pi0")?;
        Some(m::Realistic {
            pi0: ids.into_iter().zip(values).collect(),
            label: pi0_label.to_owned(),
            kappa,
            sensitivity: numbers(&sensitivity, "sensitivity")?,
            floor,
            reference,
            reference_label: reference_label.to_owned(),
        })
    };
    simulate(&csmf_of, |joint, keep_going| {
        m::score_v2(
            &d,
            r,
            seed,
            method,
            &design,
            realistic.as_ref(),
            split,
            joint,
            parts,
            &thresholds,
            threads,
            Some(keep_going),
        )
    })
    .map(ExternalPtr::new)
}

/// Everything but the per-draw values and π₀'s values, as a nested list.
/// @noRd
#[extendr]
fn r_result_v2_record(result: ExternalPtr<m::ScoreResultV2>) -> Res<Robj> {
    record(&*result)
}

/// Version 1's result inside (NULL when not chosen).
/// @noRd
#[extendr]
fn r_result_v2_version1(result: ExternalPtr<m::ScoreResultV2>) -> Robj {
    pointer_or_null(result.version1.clone())
}

/// The realistic curve (NULL when not chosen).
/// @noRd
#[extendr]
fn r_result_v2_curve(result: ExternalPtr<m::ScoreResultV2>) -> Robj {
    pointer_or_null(result.realistic_curve.clone())
}

/// π₀ as the design used it (NULL when no part needed it).
/// @noRd
#[extendr]
fn r_result_v2_centre(result: ExternalPtr<m::ScoreResultV2>) -> Robj {
    pointer_or_null(result.centre.clone())
}

/// The reference R is against (NULL for version 2's R).
/// @noRd
#[extendr]
fn r_result_v2_reference(result: ExternalPtr<m::ScoreResultV2>) -> Robj {
    pointer_or_null(result.reference.clone())
}

/// R at each sensitivity value of κ, column by column (NULL when not chosen).
/// @noRd
#[extendr]
fn r_result_v2_sensitivity(result: ExternalPtr<m::ScoreResultV2>) -> Robj {
    result
        .sensitivity
        .as_ref()
        .map_or(r!(NULL), |s| spreads_fields(s).into())
}

/// Everything but the per-draw values and π₀'s values, as JSON (NaN written as null).
/// @noRd
#[extendr]
fn r_result_v2_json(result: ExternalPtr<m::ScoreResultV2>, indent: Robj) -> Res<String> {
    let Some(n) = optional_whole(&indent, "indent")? else {
        return result.to_json().map_err(err);
    };
    let spaces = " ".repeat(usize::try_from(n).map_err(err)?);
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(spaces.as_bytes());
    let mut serializer = serde_json::Serializer::with_formatter(&mut buf, formatter);
    result.serialize(&mut serializer).map_err(err)?;
    String::from_utf8(buf).map_err(err)
}

/// One flat row for tables: its names, and its values.
/// @noRd
#[extendr]
fn r_result_v2_row(result: ExternalPtr<m::ScoreResultV2>) -> Res<List> {
    let row = result.headline_row();
    let names: Vec<String> = row.iter().map(|(k, _)| k.clone()).collect();
    let values = row
        .iter()
        .map(|(_, v)| record(v))
        .collect::<Res<Vec<Robj>>>()?;
    Ok(list!(names = names, values = List::from_values(values)))
}

/// The headline rows of several version 2 results as CSV text.
/// @noRd
#[extendr]
fn r_rows_to_csv_v2(results: Robj) -> Res<String> {
    let inner: Vec<m::ScoreResultV2> = held(&results, "results", "score_v2()")?;
    Ok(m::rows_to_csv_v2(&inner))
}

/// The realistic joint-gain curve JG_R.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn r_realistic_gain(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    centre: ExternalPtr<m::Centre>,
    kappa: f64,
    reference: Robj,
    design: Robj,
    split: f64,
    csmf_of: Robj,
    threads: Robj,
) -> Res<ExternalPtr<m::Curve>> {
    let r = rule(rule_name)?;
    let reference = optional_reference(&reference)?;
    let seed = whole(seed, "seed")?;
    let design = design_from(&design)?;
    let split = split_number(split)?;
    let threads = thread_count(&threads)?;
    simulate(&csmf_of, |method, keep_going| {
        m::realistic_gain(
            &d,
            r,
            seed,
            &design,
            split,
            &centre,
            kappa,
            reference.as_ref(),
            method,
            threads,
            Some(keep_going),
        )
    })
    .map(ExternalPtr::new)
}

/// R at each value of κ in `kappas`, column by column.
/// @noRd
#[extendr]
#[allow(clippy::too_many_arguments)]
fn r_sensitivity(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    seed: f64,
    centre: ExternalPtr<m::Centre>,
    kappas: Robj,
    reference: Robj,
    design: Robj,
    split: f64,
    csmf_of: Robj,
    threads: Robj,
) -> Res<List> {
    let r = rule(rule_name)?;
    let reference = optional_reference(&reference)?;
    let seed = whole(seed, "seed")?;
    let kappas = numbers(&kappas, "kappas")?;
    let design = design_from(&design)?;
    let split = split_number(split)?;
    let threads = thread_count(&threads)?;
    let spreads = simulate(&csmf_of, |method, keep_going| {
        m::sensitivity(
            &d,
            r,
            seed,
            &design,
            split,
            &centre,
            &kappas,
            reference.as_ref(),
            method,
            threads,
            Some(keep_going),
        )
    })?;
    Ok(spreads_fields(&spreads))
}

/// The errors at the test deaths' own CSMF, for one split.
/// @noRd
#[extendr]
fn r_own_mix(
    d: ExternalPtr<m::Deaths>,
    rule_name: &str,
    centre: ExternalPtr<m::Centre>,
    kappa: f64,
    reference: Robj,
    csmf_of: Robj,
) -> Res<Robj> {
    let r = rule(rule_name)?;
    let reference = optional_reference(&reference)?;
    let out = simulate(&csmf_of, |method, _| {
        m::own_mix(&d, r, &centre, kappa, reference.as_ref(), method)
    })?;
    record(&out)
}

/// R on real CSMFs, from each unit's errors at its own CSMF, given column by column. `reference` is
/// NULL, or a given reference's errors (NA for a unit without one).
/// @noRd
#[extendr]
fn r_r_observed(method: Robj, centre: Robj, best: Robj, reference: Robj) -> Res<f64> {
    let (a, b, c) = (
        numbers(&method, "method")?,
        numbers(&centre, "centre")?,
        numbers(&best, "best")?,
    );
    let given = if reference.is_null() {
        vec![None; a.len()]
    } else {
        numbers(&reference, "reference")?
            .into_iter()
            .map(|x| (!x.is_nan()).then_some(x))
            .collect()
    };
    if a.len() != b.len() || a.len() != c.len() || a.len() != given.len() {
        return Err(err(
            "method, centre, best and reference must have one value per unit",
        ));
    }
    let units: Vec<m::OwnMix> = (0..a.len())
        .map(|k| m::OwnMix {
            method: a[k],
            centre: b[k],
            best: c[k],
            reference: given[k],
        })
        .collect();
    m::r_observed(&units).map_err(err)
}

/// The best answer that uses no information about the deaths, at m deaths, around `centre` with
/// concentration κ.
/// @noRd
#[extendr]
fn r_best_constant_exact(centre: Robj, kappa: f64, m_: f64) -> Res<Robj> {
    let centre = numbers(&centre, "centre")?;
    record(&m::best_constant_exact(&centre, kappa, size(m_)?).map_err(err)?)
}

/// The expected error of a fixed answer at m deaths, around `centre` with concentration κ.
/// @noRd
#[extendr]
fn r_expected_error(answer: Robj, centre: Robj, kappa: f64, m_: f64) -> Res<f64> {
    let answer = numbers(&answer, "answer")?;
    let centre = numbers(&centre, "centre")?;
    m::expected_error(&answer, &centre, kappa, size(m_)?).map_err(err)
}

/// I for one test split.
/// @noRd
#[extendr]
fn r_individual(d: ExternalPtr<m::Deaths>) -> Res<Robj> {
    record(&m::individual(&d).map_err(err)?)
}

/// S of each (I, P, R), given column by column.
/// @noRd
#[extendr]
fn r_summary_gain(i: Robj, p: Robj, r: Robj) -> Res<Vec<f64>> {
    let (i, p, r) = (numbers(&i, "i")?, numbers(&p, "p")?, numbers(&r, "r")?);
    if i.len() != p.len() || i.len() != r.len() {
        return Err(err("i, p and r must have the same length"));
    }
    Ok((0..i.len())
        .map(|k| m::summary_gain(i[k], p[k], r[k]))
        .collect())
}

/// Numbers rounded to three decimals, half to even.
/// @noRd
#[extendr]
fn r_round3(x: Robj) -> Res<Vec<f64>> {
    Ok(numbers(&x, "x")?.into_iter().map(m::round3).collect())
}

/// The band of one axis (`lower_end`: NULL or NA for none).
/// @noRd
#[extendr]
fn r_band(value: f64, lower_end: Robj, a: f64, b: f64) -> Res<String> {
    let lower_end = optional_numbers(&lower_end, "lower_end")?
        .and_then(|v| v.first().copied())
        .filter(|x| !x.is_nan());
    Ok(m::band(value, lower_end, a, b)
        .map_err(err)?
        .name()
        .to_owned())
}

/// The profile of three bands.
/// @noRd
#[extendr]
fn r_profile(bands: Robj) -> Res<String> {
    Ok(m::profile(bands_from(&bands)?))
}

/// The grade of three bands.
/// @noRd
#[extendr]
fn r_grade(bands: Robj) -> Res<i32> {
    Ok(i32::from(m::grade(bands_from(&bands)?)))
}

/// I, P and R over splits (rows of three, row by row) summarised.
/// @noRd
#[extendr]
fn r_summarise(
    values: Robj,
    test_fraction: f64,
    level: f64,
    lower: Robj,
    upper: Robj,
) -> Res<ExternalPtr<m::Summary>> {
    let axes = axes_rows(&values, "splits")?;
    let t = thresholds_from(&lower, &upper)?;
    m::summarise(&axes, test_fraction, level, &t)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// The axes of several version 2 results summarised.
/// @noRd
#[extendr]
fn r_summarise_results(
    results: Robj,
    test_fraction: f64,
    level: f64,
    lower: Robj,
    upper: Robj,
) -> Res<ExternalPtr<m::Summary>> {
    let inner: Vec<m::ScoreResultV2> = held(&results, "results", "score_v2()")?;
    let t = thresholds_from(&lower, &upper)?;
    m::summarise_results(&inner, test_fraction, level, &t)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// A summary's fields, as a nested list.
/// @noRd
#[extendr]
fn r_summary_record(s: ExternalPtr<m::Summary>) -> Res<Robj> {
    record(&*s)
}

/// Every site's axes, S, profile and grade, and the worst sites (`values`: rows of three).
/// @noRd
#[extendr]
fn r_transport(names: Robj, values: Robj, lower: Robj, upper: Robj) -> Res<Robj> {
    let names = labels(&names, "the sites' names")?;
    let axes = axes_rows(&values, "sites")?;
    if names.len() != axes.len() {
        return Err(err("give one name per site"));
    }
    let t = thresholds_from(&lower, &upper)?;
    let sites: Vec<(String, m::Axes)> = names.into_iter().zip(axes).collect();
    record(&m::transport(&sites, &t).map_err(err)?)
}

/// The paired differences of A minus B on I, P, R and S (rows of three, row by row).
/// @noRd
#[extendr]
fn r_paired_axes(a: Robj, b: Robj, test_fraction: f64, level: f64) -> Res<Robj> {
    let a = axes_rows(&a, "a")?;
    let b = axes_rows(&b, "b")?;
    record(&m::paired_axes(&a, &b, test_fraction, level).map_err(err)?)
}

/// Whether A is placed above B when both have S = 0.
/// @noRd
#[extendr]
fn r_beats_at_zero(a: ExternalPtr<m::Summary>, b: ExternalPtr<m::Summary>, margin: f64) -> bool {
    m::beats_at_zero(&a, &b, margin)
}

/// The order of a ranking display: positions from 1, best first.
/// @noRd
#[extendr]
fn r_display_order(summaries: Robj) -> Res<Vec<i32>> {
    let inner: Vec<m::Summary> = held(&summaries, "methods", "summarise()")?;
    Ok(from_one(m::display_order(&inner)))
}

/// Curves (one per split) summarised scale by scale, column by column.
/// @noRd
#[extendr]
fn r_summarise_curves(curves: Robj, test_fraction: f64, level: f64) -> Res<List> {
    let inner: Vec<m::Curve> = held(&curves, "curves", "joint_gain() or realistic_gain()")?;
    let refs: Vec<&m::Curve> = inner.iter().collect();
    let points = m::summarise_curves(&refs, test_fraction, level).map_err(err)?;
    Ok(points_fields(&points))
}

/// One method's results over splits made ready for the graphic.
/// @noRd
#[extendr]
fn r_method_figure(
    name: &str,
    results: Robj,
    test_fraction: f64,
    level: f64,
    lower: Robj,
    upper: Robj,
) -> Res<ExternalPtr<m::MethodFigure>> {
    let inner: Vec<m::ScoreResultV2> = held(&results, "results", "score_v2()")?;
    let t = thresholds_from(&lower, &upper)?;
    m::method_figure(name, &inner, test_fraction, level, &t)
        .map(ExternalPtr::new)
        .map_err(err)
}

/// A method figure's fields; its summary by pointer.
/// @noRd
#[extendr]
fn r_figure_fields(f: ExternalPtr<m::MethodFigure>) -> List {
    list!(
        name = f.name.clone(),
        summary = ExternalPtr::new(f.summary.clone()),
        any_mix = points_fields(&f.any_mix),
        realistic = points_fields(&f.realistic),
        pi0_labels = f.pi0_labels.clone(),
        reference_labels = f.reference_labels.clone(),
        kappa = f.kappa.map_or(r!(NULL), |k| r!(k)),
        checksums = f.checksums.clone()
    )
}

/// SHA-256 over every method's name and per-split data checksums.
/// @noRd
#[extendr]
fn r_figure_checksum(figures: Robj) -> Res<String> {
    let inner: Vec<m::MethodFigure> = held(&figures, "figures", "method_figure()")?;
    Ok(m::figure_checksum(&inner))
}

/// The standard graphic, as SVG text.
/// @noRd
#[extendr]
fn r_graphic(figures: Robj, layout: &str, title: Robj) -> Res<String> {
    let inner: Vec<m::MethodFigure> = held(&figures, "figures", "method_figure()")?;
    let layout = match layout {
        "auto" => m::Layout::Auto,
        "together" => m::Layout::Together,
        "small_multiples" => m::Layout::SmallMultiples,
        other => {
            return Err(err(format!(
                "layout must be \"auto\", \"together\" or \"small_multiples\" (got {other:?})"
            )));
        }
    };
    let title = if title.is_null() {
        None
    } else {
        Some(
            title
                .as_str()
                .ok_or_else(|| err("title must be one string, or NULL"))?
                .to_owned(),
        )
    };
    m::graphic(&inner, &m::GraphicOptions { layout, title }).map_err(err)
}

// ---- the module ------------------------------------------------------------------------------

extendr_module! {
    mod applyverbalautopsy;
    fn r_csmf;
    fn r_csmf_accuracy;
    fn r_concordance;
    fn r_concordance_top_k;
    fn r_standard_csmf_accuracy;
    fn r_standard_concordance;
    fn r_constants;
    fn r_deaths_new;
    fn r_encode;
    fn r_deaths_field;
    fn r_deaths_subset;
    fn r_deaths_checksum;
    fn r_ranked_calls;
    fn r_design;
    fn r_joint_gain;
    fn r_curve_fields;
    fn r_curve_errors;
    fn r_score;
    fn r_result_record;
    fn r_result_curve;
    fn r_result_draws;
    fn r_result_flags;
    fn r_result_json;
    fn r_result_row;
    fn r_rows_to_csv;
    fn r_outputs;
    fn r_population_error;
    fn r_tvd;
    fn r_reference_error;
    fn r_uniform_error;
    fn r_reference_interval;
    fn r_reference_interval_score;
    fn r_interval_score;
    fn r_chance_csmf_accuracy;
    fn r_best_constant;
    fn r_hit_rates;
    fn r_sca;
    fn r_rr3;
    fn r_information_gain;
    fn r_mean_ccc;
    fn r_interval_gain;
    fn r_srae;
    fn r_relative_error_gain;
    fn r_tree_error;
    fn r_metrics_csmf_accuracy;
    fn r_legacy_csmf_accuracy;
    fn r_confusion;
    fn r_quantity_allocation;
    fn r_home_composition;
    fn r_paired_difference;
    fn r_dominance;
    fn r_corrected_interval;
    fn r_constants_v2;
    fn r_thresholds;
    fn r_centre_new;
    fn r_centre_record;
    fn r_reference_new;
    fn r_reference_record;
    fn r_score_v2;
    fn r_result_v2_record;
    fn r_result_v2_version1;
    fn r_result_v2_curve;
    fn r_result_v2_centre;
    fn r_result_v2_reference;
    fn r_result_v2_sensitivity;
    fn r_result_v2_json;
    fn r_result_v2_row;
    fn r_rows_to_csv_v2;
    fn r_realistic_gain;
    fn r_sensitivity;
    fn r_own_mix;
    fn r_r_observed;
    fn r_best_constant_exact;
    fn r_expected_error;
    fn r_individual;
    fn r_summary_gain;
    fn r_round3;
    fn r_band;
    fn r_profile;
    fn r_grade;
    fn r_summarise;
    fn r_summarise_results;
    fn r_summary_record;
    fn r_transport;
    fn r_paired_axes;
    fn r_beats_at_zero;
    fn r_display_order;
    fn r_summarise_curves;
    fn r_method_figure;
    fn r_figure_fields;
    fn r_figure_checksum;
    fn r_graphic;
}
