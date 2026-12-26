//! The Python extension `applyverbalautopsy._engine`.
//!
//! It only converts arguments and results between Python and the Rust crate `applyverbalautopsy`.
//! Every computation is done in the crate. The Python package re-exports what it needs from here,
//! with its documentation, in `applyverbalautopsy`, `applyverbalautopsy.metrics` and
//! `applyverbalautopsy.standard`.
//!
//! Between batches of draws, a long call asks Python whether a signal (Ctrl-C) is waiting, so that
//! it can stop and raise Python's exception (see `simulate`).

use std::cell::RefCell;
use std::collections::BTreeMap;

use applyverbalautopsy::metrics as m;
use applyverbalautopsy::{self as ava, MetricError, standard};
use pyo3::exceptions::{PyKeyError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use pythonize::pythonize;
use serde::Serialize;

// ---- conversions -------------------------------------------------------------------------

/// Python's index for "no cause" (`NO_CAUSE`), in calls and rankings.
const NO_CAUSE: i64 = -1;

/// A metric-set error as a Python ValueError.
fn value_err(e: m::MetricsError) -> PyErr {
    PyValueError::new_err(e.to_string())
}

/// A Rust value that serialises, as Python objects (dicts, lists and floats, with NaN kept as NaN).
fn to_py<'py, T: Serialize>(py: Python<'py>, value: &T) -> PyResult<Bound<'py, PyAny>> {
    Ok(pythonize(py, value)?)
}

/// A label. `None` and NaN are blank, and anything else is its `str()`.
fn label(obj: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
    if obj.is_none() {
        return Ok(None);
    }
    if obj.cast::<PyFloat>().is_ok_and(|f| f.value().is_nan()) {
        return Ok(None);
    }
    Ok(Some(obj.str()?.to_string()))
}

/// Labels that must be present, such as cause IDs and reference causes, each as its `str()`.
fn labels(obj: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    obj.try_iter()?.map(|x| Ok(x?.str()?.to_string())).collect()
}

/// Whether an object is a sequence of labels (a list, a tuple or an array) or one label.
fn is_row(obj: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(obj.is_instance_of::<PyList>()
        || obj.is_instance_of::<PyTuple>()
        || (!obj.is_instance_of::<PyString>() && obj.hasattr("ndim")? && obj.hasattr("__len__")?))
}

/// Calls: each death's top cause, or its top causes in order.
fn call_rows(obj: &Bound<'_, PyAny>) -> PyResult<Vec<Vec<Option<String>>>> {
    let mut rows = Vec::new();
    for row in obj.try_iter()? {
        let row = row?;
        if is_row(&row)? {
            let mut out = Vec::new();
            for x in row.try_iter()? {
                out.push(label(&x?)?);
            }
            rows.push(out);
        } else {
            rows.push(vec![label(&row)?]);
        }
    }
    Ok(rows)
}

/// A table of numbers (rows of equal length), flattened row by row, with its width.
fn table(obj: &Bound<'_, PyAny>, what: &str) -> PyResult<(Vec<f64>, usize)> {
    let rows: Vec<Vec<f64>> = obj.extract().map_err(|_| {
        PyTypeError::new_err(format!(
            "{what} must be rows of numbers (a 2-D array or a list of lists)"
        ))
    })?;
    let width = rows.first().map_or(0, Vec::len);
    if rows.iter().any(|r| r.len() != width) {
        return Err(PyValueError::new_err(format!(
            "{what} must have rows of equal length"
        )));
    }
    Ok((rows.concat(), width))
}

/// Numbers given as one row or as several rows. Returns the rows, and whether there was only one.
fn rows_or_row(obj: &Bound<'_, PyAny>) -> PyResult<(Vec<Vec<f64>>, bool)> {
    if let Ok(row) = obj.extract::<Vec<f64>>() {
        return Ok((vec![row], true));
    }
    let rows: Vec<Vec<f64>> = obj
        .extract()
        .map_err(|_| PyTypeError::new_err("expected numbers, or rows of numbers"))?;
    Ok((rows, false))
}

/// One value per row: a float for one row, a list for several.
fn one_or_many(py: Python<'_>, values: Vec<f64>, single: bool) -> PyResult<Bound<'_, PyAny>> {
    if single {
        Ok(PyFloat::new(py, values[0]).into_any())
    } else {
        Ok(PyList::new(py, values)?.into_any())
    }
}

fn size(m_: f64) -> PyResult<m::Size> {
    m::Size::from_f64(m_).map_err(value_err)
}

fn rule(name: &str) -> PyResult<m::Rule> {
    m::Rule::from_name(name).map_err(value_err)
}

fn design_or_default(design: Option<&Bound<'_, PyDesign>>) -> m::Design {
    design.map_or_else(m::Design::default, |d| d.get().inner.clone())
}

/// The number of threads that simulate the draws. `None` or 0 means every core.
fn thread_count(threads: Option<usize>) -> usize {
    threads.unwrap_or(0)
}

fn split_number(split: i64) -> PyResult<u32> {
    u32::try_from(split).map_err(|_| {
        PyValueError::new_err(format!("split must be 0 to {} (got {split})", u32::MAX))
    })
}

// ---- the first release's measures ----------------------------------------------------------

/// Codes Python objects as indices in the order first seen, so that any hashable labels work.
struct Codebook<'py> {
    index: Bound<'py, PyDict>,
    keys: Vec<Bound<'py, PyAny>>,
}

impl<'py> Codebook<'py> {
    fn new(py: Python<'py>) -> Self {
        Codebook {
            index: PyDict::new(py),
            keys: Vec::new(),
        }
    }

    fn code(&mut self, obj: &Bound<'py, PyAny>) -> PyResult<usize> {
        if let Some(k) = self.index.get_item(obj)? {
            return k.extract();
        }
        let k = self.keys.len();
        self.index.set_item(obj, k)?;
        self.keys.push(obj.clone());
        Ok(k)
    }

    fn code_all(&mut self, obj: &Bound<'py, PyAny>) -> PyResult<Vec<usize>> {
        obj.try_iter()?.map(|c| self.code(&c?)).collect()
    }

    /// A cause written by the crate as its index, named by its label.
    fn label(&self, debug: &str) -> String {
        debug
            .parse::<usize>()
            .ok()
            .and_then(|k| self.keys.get(k))
            .and_then(|o| o.repr().ok())
            .map_or_else(|| debug.to_owned(), |r| r.to_string())
    }

    /// The crate's error, with causes named by their labels.
    fn error(&self, e: MetricError) -> PyErr {
        let msg = match &e {
            MetricError::InvalidValue { cause, value } => format!(
                "cause {}: {value} is not a non-negative, finite fraction or count",
                self.label(cause)
            ),
            MetricError::UnknownCause { cause } => {
                format!("cause {} is not in the cause list", self.label(cause))
            }
            MetricError::RepeatedCause { death, cause } => format!(
                "the ranking of death {death} (counting from 0) names cause {} more than once",
                self.label(cause)
            ),
            _ => e.to_string(),
        };
        PyValueError::new_err(msg)
    }
}

/// A mapping of causes to fractions or counts, coded. Its values must be numbers other than bools.
fn coded_fractions<'py>(
    book: &mut Codebook<'py>,
    mapping: &Bound<'py, PyAny>,
) -> PyResult<BTreeMap<usize, f64>> {
    let mut out = BTreeMap::new();
    for item in mapping.call_method0("items")?.try_iter()? {
        let (cause, value): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract()?;
        if value.is_instance_of::<PyBool>()
            || !(value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
        {
            return Err(PyTypeError::new_err(format!(
                "cause {}: {} is not a number",
                cause.repr()?,
                value.repr()?
            )));
        }
        let k = book.code(&cause)?;
        out.insert(k, value.extract::<f64>()?);
    }
    Ok(out)
}

/// The fraction of deaths assigned to each cause.
#[pyfunction]
fn csmf<'py>(py: Python<'py>, causes: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    let mut book = Codebook::new(py);
    let codes = book.code_all(causes)?;
    let out = PyDict::new(py);
    for (k, f) in ava::csmf(&codes) {
        out.set_item(&book.keys[k], f)?;
    }
    Ok(out)
}

/// CSMF accuracy (Murray et al. 2011).
#[pyfunction]
#[pyo3(signature = (truth, estimate, causes=None))]
fn csmf_accuracy<'py>(
    py: Python<'py>,
    truth: &Bound<'py, PyAny>,
    estimate: &Bound<'py, PyAny>,
    causes: Option<&Bound<'py, PyAny>>,
) -> PyResult<f64> {
    let mut book = Codebook::new(py);
    let t = coded_fractions(&mut book, truth)?;
    let e = coded_fractions(&mut book, estimate)?;
    let result = match causes {
        None => ava::csmf_accuracy(&t, &e),
        Some(list) => {
            let codes = book.code_all(list)?;
            ava::csmf_accuracy_with_causes(&t, &e, &codes)
        }
    };
    result.map_err(|err| book.error(err))
}

/// Chance-corrected concordance, for each cause and overall.
#[pyclass(frozen, module = "applyverbalautopsy", name = "Concordance")]
struct PyConcordance {
    /// CCC for each cause with at least one true death.
    #[pyo3(get)]
    by_cause: Py<PyDict>,
    /// The mean of `by_cause`, each cause weighted equally.
    #[pyo3(get)]
    mean: f64,
    /// The same formula applied to all deaths at once.
    #[pyo3(get)]
    pooled: f64,
    /// The k of top k (1 for `concordance`).
    #[pyo3(get)]
    k: usize,
    /// J, the number of causes in the cause list.
    #[pyo3(get)]
    causes: usize,
}

#[pymethods]
impl PyConcordance {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "Concordance(by_cause={}, mean={}, pooled={}, k={}, causes={})",
            self.by_cause.bind(py).repr()?,
            PyFloat::new(py, self.mean).repr()?,
            PyFloat::new(py, self.pooled).repr()?,
            self.k,
            self.causes
        ))
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.cast::<PyConcordance>() else {
            return Ok(false);
        };
        let o = other.get();
        Ok(self.mean == o.mean
            && self.pooled == o.pooled
            && self.k == o.k
            && self.causes == o.causes
            && self.by_cause.bind(py).eq(o.by_cause.bind(py))?)
    }
}

/// Chance-corrected concordance (Murray et al. 2011, with the erratum of 2014).
#[pyfunction]
#[pyo3(signature = (truth, assigned, causes=None))]
fn concordance<'py>(
    py: Python<'py>,
    truth: &Bound<'py, PyAny>,
    assigned: &Bound<'py, PyAny>,
    causes: Option<&Bound<'py, PyAny>>,
) -> PyResult<PyConcordance> {
    let mut book = Codebook::new(py);
    let t = book.code_all(truth)?;
    let a = book.code_all(assigned)?;
    let result = match causes {
        None => ava::concordance(&t, &a),
        Some(list) => {
            let codes = book.code_all(list)?;
            ava::concordance_with_causes(&t, &a, &codes)
        }
    };
    let c = result.map_err(|err| book.error(err))?;
    concordance_to_py(py, &book, c)
}

/// Chance-corrected concordance for each death's top k causes.
#[pyfunction]
#[pyo3(signature = (truth, ranked, k, causes=None))]
fn concordance_top_k<'py>(
    py: Python<'py>,
    truth: &Bound<'py, PyAny>,
    ranked: &Bound<'py, PyAny>,
    k: usize,
    causes: Option<&Bound<'py, PyAny>>,
) -> PyResult<PyConcordance> {
    let mut book = Codebook::new(py);
    let t = book.code_all(truth)?;
    let mut r = Vec::new();
    for row in ranked.try_iter()? {
        let row = row?;
        if row.is_instance_of::<PyString>() || row.try_iter().is_err() {
            return Err(PyTypeError::new_err(
                "each death's ranking must be a sequence of causes (a list or a tuple; empty for \
                 no cause)",
            ));
        }
        r.push(book.code_all(&row)?);
    }
    let result = match causes {
        None => ava::concordance_top_k(&t, &r, k),
        Some(list) => {
            let codes = book.code_all(list)?;
            ava::concordance_top_k_with_causes(&t, &r, k, &codes)
        }
    };
    let c = result.map_err(|err| book.error(err))?;
    concordance_to_py(py, &book, c)
}

/// The crate's concordance, with causes named by their labels.
fn concordance_to_py<'py>(
    py: Python<'py>,
    book: &Codebook<'py>,
    c: ava::Concordance<usize>,
) -> PyResult<PyConcordance> {
    let by_cause = PyDict::new(py);
    for (k, v) in &c.by_cause {
        by_cause.set_item(&book.keys[*k], *v)?;
    }
    Ok(PyConcordance {
        by_cause: by_cause.unbind(),
        mean: c.mean,
        pooled: c.pooled,
        k: c.k,
        causes: c.causes,
    })
}

// ---- the standard measures by cause-list position (the crate's module `standard`) ----------

/// The module `standard`'s error as a Python ValueError, with the engine's message. Its deaths and
/// causes count from 0, as Python's do.
fn standard_err(e: MetricError) -> PyErr {
    PyValueError::new_err(e.to_string())
}

/// Cause indices: whole numbers from 0.
fn cause_indices(values: Vec<i64>, what: &str) -> PyResult<Vec<usize>> {
    values
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            usize::try_from(c).map_err(|_| {
                PyValueError::new_err(format!(
                    "{what} of death {i} (counting from 0): {c} is not a cause index (they count \
                     from 0)"
                ))
            })
        })
        .collect()
}

/// One death's ranking: cause indices, best first. `NO_CAUSE` (-1) may only fill its end.
fn ranking(causes: &[i64], death: usize) -> PyResult<Vec<usize>> {
    let named = causes.iter().take_while(|&&c| c != NO_CAUSE).count();
    if causes[named..].iter().any(|&c| c != NO_CAUSE) {
        return Err(PyValueError::new_err(format!(
            "the ranking of death {death} (counting from 0) has a cause after -1 (no cause); -1 \
             may only fill the end of a ranking"
        )));
    }
    causes[..named]
        .iter()
        .map(|&c| {
            usize::try_from(c).map_err(|_| {
                PyValueError::new_err(format!(
                    "death {death} (counting from 0): {c} is not a cause index (they count from 0; \
                     -1 is no cause)"
                ))
            })
        })
        .collect()
}

/// Each death's ranking: a sequence (a list, a tuple or an array) of cause indices, or one index.
fn rankings(ranked: &Bound<'_, PyAny>) -> PyResult<Vec<Vec<usize>>> {
    let mut out = Vec::new();
    for (death, row) in ranked.try_iter()?.enumerate() {
        let row = row?;
        let causes: Vec<i64> = if is_row(&row)? {
            row.extract()?
        } else {
            vec![row.extract()?]
        };
        out.push(ranking(&causes, death)?);
    }
    Ok(out)
}

/// CSMF accuracy of two CSMFs over one cause list, by position, with strict checks.
#[pyfunction]
fn standard_csmf_accuracy(truth: Vec<f64>, estimate: Vec<f64>) -> PyResult<f64> {
    standard::csmf_accuracy(&truth, &estimate).map_err(standard_err)
}

/// Chance-corrected concordance by cause-list position, for the top k causes.
#[pyfunction]
fn standard_concordance(
    n_causes: usize,
    truth: Vec<i64>,
    ranked: &Bound<'_, PyAny>,
    k: usize,
) -> PyResult<PyStandardConcordance> {
    let truth = cause_indices(truth, "the true cause")?;
    let ranked = rankings(ranked)?;
    let c = standard::concordance(n_causes, &truth, &ranked, k).map_err(standard_err)?;
    Ok(PyStandardConcordance {
        k: c.k,
        n_causes: c.n_causes,
        per_cause: c.per_cause,
        mean: c.mean,
        pooled: c.pooled,
    })
}

/// Chance-corrected concordance by cause-list position, for each cause and overall.
#[pyclass(frozen, module = "applyverbalautopsy.standard", name = "Concordance")]
struct PyStandardConcordance {
    /// The k of top k.
    #[pyo3(get)]
    k: usize,
    /// N, the number of causes in the cause list.
    #[pyo3(get)]
    n_causes: usize,
    /// CCC for each cause, in list order, with `None` for a cause with no true deaths.
    #[pyo3(get)]
    per_cause: Vec<Option<f64>>,
    /// The mean of the defined values in `per_cause`, each cause weighted equally.
    #[pyo3(get)]
    mean: f64,
    /// The same formula applied to all deaths at once.
    #[pyo3(get)]
    pooled: f64,
}

#[pymethods]
impl PyStandardConcordance {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let per_cause = self
            .per_cause
            .iter()
            .map(|v| match v {
                Some(x) => Ok(PyFloat::new(py, *x).repr()?.to_string()),
                None => Ok("None".to_owned()),
            })
            .collect::<PyResult<Vec<String>>>()?;
        Ok(format!(
            "Concordance(k={}, n_causes={}, per_cause=[{}], mean={}, pooled={})",
            self.k,
            self.n_causes,
            per_cause.join(", "),
            PyFloat::new(py, self.mean).repr()?,
            PyFloat::new(py, self.pooled).repr()?
        ))
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other.cast::<PyStandardConcordance>().is_ok_and(|o| {
            let o = o.get();
            self.k == o.k
                && self.n_causes == o.n_causes
                && self.per_cause == o.per_cause
                && self.mean == o.mean
                && self.pooled == o.pooled
        })
    }
}

// ---- the metric set: deaths and design ----------------------------------------------------

/// Test deaths, coded against the method's cause list.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Deaths")]
struct PyDeaths {
    inner: m::Deaths,
}

fn calls_from_indices(rows: Vec<Vec<i64>>, j: usize) -> PyResult<Vec<m::Calls>> {
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| {
            if row.len() != m::RANKS {
                return Err(PyValueError::new_err(format!(
                    "calls must be an (n, {}) array of cause indices",
                    m::RANKS
                )));
            }
            let mut c: m::Calls = [None; m::RANKS];
            for (r, &k) in row.iter().enumerate() {
                c[r] = match usize::try_from(k) {
                    Ok(k) if k < j => Some(k),
                    _ if k == -1 => None,
                    _ => {
                        return Err(PyValueError::new_err(format!(
                            "a call of death {i} is not on the cause list"
                        )));
                    }
                };
            }
            Ok(c)
        })
        .collect()
}

#[pymethods]
impl PyDeaths {
    /// Test deaths from indices. Give the cause list, each death's reference cause (an index), its
    /// top three calls (indices, with -1 for no cause) and, if there are any, its probabilities
    /// (n by J).
    #[new]
    #[pyo3(signature = (causes, truth, calls, probs=None))]
    fn new(
        causes: &Bound<'_, PyAny>,
        truth: Vec<i64>,
        calls: Vec<Vec<i64>>,
        probs: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let causes = labels(causes)?;
        let j = causes.len();
        let truth = truth
            .into_iter()
            .map(|t| {
                usize::try_from(t).map_err(|_| {
                    PyValueError::new_err("a reference cause is not on the cause list")
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        let calls = calls_from_indices(calls, j)?;
        let probs = match probs {
            None => None,
            Some(p) => Some(table(p, "probs")?.0),
        };
        Ok(PyDeaths {
            inner: m::Deaths::new(causes, truth, calls, probs).map_err(value_err)?,
        })
    }

    /// The method's cause list.
    #[getter]
    fn causes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.inner.causes())
    }

    /// Each death's reference cause (an index into the cause list).
    #[getter]
    fn truth(&self) -> Vec<usize> {
        self.inner.truth().to_vec()
    }

    /// Each death's top three calls (indices, with -1 for no cause).
    #[getter]
    fn calls(&self) -> Vec<[i64; 3]> {
        self.inner
            .calls()
            .iter()
            .map(|c| c.map(|k| k.map_or(-1, |k| k as i64)))
            .collect()
    }

    /// Each death's probabilities (n by J), or None.
    #[getter]
    fn probs(&self) -> Option<Vec<Vec<f64>>> {
        let j = self.inner.j();
        self.inner
            .probs()
            .map(|p| p.chunks(j.max(1)).map(<[f64]>::to_vec).collect())
    }

    /// The number of deaths.
    #[getter]
    fn n(&self) -> usize {
        self.inner.n()
    }

    /// The number of causes on the method's list.
    #[getter(J)]
    fn j(&self) -> usize {
        self.inner.j()
    }

    /// The causes with at least one test death, as sorted indices.
    #[getter]
    fn in_play(&self) -> Vec<usize> {
        self.inner.in_play()
    }

    /// The deaths selected by a boolean mask or by positions, such as one site or one subgroup.
    fn subset(&self, mask: &Bound<'_, PyAny>) -> PyResult<PyDeaths> {
        let items: Vec<Bound<'_, PyAny>> = mask.try_iter()?.collect::<PyResult<_>>()?;
        let is_bool = |x: &Bound<'_, PyAny>| {
            x.is_instance_of::<PyBool>() || x.get_type().name().is_ok_and(|n| n == "bool")
        };
        let positions: Vec<usize> = if !items.is_empty() && items.iter().all(is_bool) {
            if items.len() != self.inner.n() {
                return Err(PyValueError::new_err("a mask needs one entry per death"));
            }
            let mut out = Vec::new();
            for (i, x) in items.iter().enumerate() {
                if x.is_truthy()? {
                    out.push(i);
                }
            }
            out
        } else {
            items.iter().map(|x| x.extract()).collect::<PyResult<_>>()?
        };
        Ok(PyDeaths {
            inner: self.inner.subset(&positions).map_err(value_err)?,
        })
    }

    /// SHA-256 of the cause list and every input, recorded with each result.
    fn checksum(&self) -> String {
        self.inner.checksum()
    }

    fn __len__(&self) -> usize {
        self.inner.n()
    }

    fn __repr__(&self) -> String {
        format!(
            "Deaths(n={}, J={}, causes with test deaths={}, probabilities={})",
            self.inner.n(),
            self.inner.j(),
            self.inner.in_play().len(),
            if self.inner.probs().is_some() {
                "yes"
            } else {
                "no"
            }
        )
    }
}

/// Codes labelled data against the method's cause list.
#[pyfunction]
#[pyo3(signature = (causes, truth, calls=None, probs=None, prob_ids=None, no_cause=None))]
fn encode(
    causes: &Bound<'_, PyAny>,
    truth: &Bound<'_, PyAny>,
    calls: Option<&Bound<'_, PyAny>>,
    probs: Option<&Bound<'_, PyAny>>,
    prob_ids: Option<&Bound<'_, PyAny>>,
    no_cause: Option<&Bound<'_, PyAny>>,
) -> PyResult<PyDeaths> {
    let causes = labels(causes)?;
    let truth = labels(truth)?;
    let no_cause = match no_cause {
        None => Vec::new(),
        Some(x) => labels(x)?,
    };
    let calls = match calls {
        None => None,
        Some(c) => Some(call_rows(c)?),
    };
    let ids = match prob_ids {
        None => None,
        Some(x) => Some(labels(x)?),
    };
    let values = match probs {
        None => None,
        Some(p) => {
            let (values, width) = table(p, "probs")?;
            let expected = ids.as_ref().map_or(causes.len(), Vec::len);
            if width != expected && !values.is_empty() {
                return Err(PyValueError::new_err(format!(
                    "probs must have one row per death and one column per ID ({} by {expected})",
                    truth.len()
                )));
            }
            Some(values)
        }
    };
    let probs = values.as_deref().map(|v| m::ProbTable {
        values: v,
        ids: ids.as_deref(),
    });
    let deaths =
        m::encode(&causes, &truth, calls.as_deref(), probs, &no_cause).map_err(value_err)?;
    Ok(PyDeaths { inner: deaths })
}

/// Each death's top k causes (k at most 3) from its probabilities, with -1 where there is none.
#[pyfunction]
#[pyo3(signature = (probs, k=3))]
fn ranked_calls(probs: &Bound<'_, PyAny>, k: usize) -> PyResult<Vec<Vec<i64>>> {
    if !(1..=m::RANKS).contains(&k) {
        return Err(PyValueError::new_err(format!(
            "k must be 1 to {}",
            m::RANKS
        )));
    }
    let (values, width) = table(probs, "probs")?;
    Ok(m::ranked_calls(&values, width)
        .iter()
        .map(|c| c[..k].iter().map(|x| x.map_or(-1, |x| x as i64)).collect())
        .collect())
}

/// Version 1's design, with the simulation settings beside it.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Design")]
struct PyDesign {
    inner: m::Design,
}

#[pymethods]
impl PyDesign {
    #[new]
    #[pyo3(signature = (scales=None, epsilon=0.01, level=0.95, se_target=0.002, batch=2000,
        max_draws=400_000, joint_batch=50, joint_max_draws=1000, legacy_draws=1000))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        scales: Option<Vec<f64>>,
        epsilon: f64,
        level: f64,
        se_target: f64,
        batch: usize,
        max_draws: usize,
        joint_batch: usize,
        joint_max_draws: usize,
        legacy_draws: usize,
    ) -> PyResult<Self> {
        let scales = match scales {
            None => m::SCALES.to_vec(),
            Some(s) => s.into_iter().map(size).collect::<PyResult<_>>()?,
        };
        let inner = m::Design {
            scales,
            epsilon,
            level,
            se_target,
            batch,
            max_draws,
            joint_batch,
            joint_max_draws,
            legacy_draws,
        };
        inner.validate().map_err(value_err)?;
        Ok(PyDesign { inner })
    }

    /// The scales, in deaths (inf for the whole population).
    #[getter]
    fn scales<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.inner.scales.iter().map(|s| s.as_f64()))
    }
    /// The floor ε used by the information gain.
    #[getter]
    fn epsilon(&self) -> f64 {
        self.inner.epsilon
    }
    /// The level of CSMF intervals.
    #[getter]
    fn level(&self) -> f64 {
        self.inner.level
    }
    /// The target for the Monte Carlo standard error.
    #[getter]
    fn se_target(&self) -> f64 {
        self.inner.se_target
    }
    /// Draws per batch, for per-death methods.
    #[getter]
    fn batch(&self) -> usize {
        self.inner.batch
    }
    /// The most draws at one scale, for per-death methods. Raise this cap when a scale stops short
    /// of `se_target`.
    #[getter]
    fn max_draws(&self) -> usize {
        self.inner.max_draws
    }
    /// Draws per batch for joint methods.
    #[getter]
    fn joint_batch(&self) -> usize {
        self.inner.joint_batch
    }
    /// The most draws at one scale, for joint methods (1,000 by default). Raise this cap when a
    /// scale stops short of `se_target`.
    #[getter]
    fn joint_max_draws(&self) -> usize {
        self.inner.joint_max_draws
    }
    /// The number of Dirichlet(1) populations for the legacy CSMF accuracy.
    #[getter]
    fn legacy_draws(&self) -> usize {
        self.inner.legacy_draws
    }
    /// True when the scores mean what version 1 defines them to mean.
    #[getter]
    fn is_standard(&self) -> bool {
        self.inner.is_standard()
    }
    /// The design as recorded with each result.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.record())
    }
    fn __repr__(&self) -> String {
        let d = &self.inner;
        let scales: Vec<String> = d.scales.iter().map(ToString::to_string).collect();
        format!(
            "Design(scales=({}), epsilon={}, level={}, se_target={}, batch={}, max_draws={}, \
             joint_batch={}, joint_max_draws={}, legacy_draws={})",
            scales.join(", "),
            d.epsilon,
            d.level,
            d.se_target,
            d.batch,
            d.max_draws,
            d.joint_batch,
            d.joint_max_draws,
            d.legacy_draws
        )
    }
}

// ---- the metric set: curves and results ---------------------------------------------------

/// Joint gain at one scale.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Scale")]
struct PyScale {
    inner: m::Scale,
}

#[pymethods]
impl PyScale {
    /// The scale, in deaths (inf for the whole population).
    #[getter]
    fn m(&self) -> f64 {
        self.inner.m.as_f64()
    }
    /// JG(m).
    #[getter]
    fn gain(&self) -> f64 {
        self.inner.gain
    }
    /// Its Monte Carlo standard error.
    #[getter]
    fn se(&self) -> f64 {
        self.inner.se
    }
    /// The number of simulated populations.
    #[getter]
    fn draws(&self) -> usize {
        self.inner.draws
    }
    /// Whether the draws stopped at the cap (the design's `max_draws`, or `joint_max_draws` for a
    /// joint method) with the standard error still above the design's `se_target`.
    #[getter]
    fn short_of_target(&self) -> bool {
        self.inner.short_of_target
    }
    /// The method's expected error.
    #[getter]
    fn error(&self) -> f64 {
        self.inner.error
    }
    /// The expected error of the reference answer.
    #[getter]
    fn reference(&self) -> f64 {
        self.inner.reference
    }
    /// Whether the value at this scale is computed exactly.
    #[getter]
    fn exact(&self) -> bool {
        self.inner.exact
    }
    /// A joint method's whole-population size.
    #[getter]
    fn size(&self) -> Option<u64> {
        self.inner.size
    }
    /// The per-draw errors (None when exact).
    #[getter]
    fn errors(&self) -> Option<Vec<f64>> {
        (!self.inner.exact).then(|| self.inner.errors.clone())
    }
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    fn __repr__(&self) -> String {
        format!(
            "Scale(m={}, gain={}, se={}, draws={})",
            self.inner.m, self.inner.gain, self.inner.se, self.inner.draws
        )
    }
}

/// The joint-gain curve under one CSMF rule.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Curve")]
struct PyCurve {
    inner: m::Curve,
}

#[pymethods]
impl PyCurve {
    /// The rule.
    #[getter]
    fn rule(&self) -> &'static str {
        self.inner.rule.name()
    }
    /// One entry per scale.
    #[getter]
    fn scales(&self) -> Vec<PyScale> {
        self.inner
            .scales
            .iter()
            .map(|s| PyScale { inner: s.clone() })
            .collect()
    }
    /// Mean joint gain over the scales.
    #[getter]
    fn mean(&self) -> f64 {
        self.inner.mean()
    }
    /// The lowest joint gain.
    #[getter]
    fn min(&self) -> f64 {
        self.inner.min()
    }
    /// The scale at which the lowest joint gain falls.
    #[getter]
    fn argmin(&self) -> f64 {
        self.inner.argmin().as_f64()
    }
    /// The entry at scale m.
    fn at(&self, m_: f64) -> PyResult<PyScale> {
        let found = size(m_).ok().and_then(|s| self.inner.at(s));
        found
            .map(|s| PyScale { inner: s.clone() })
            .ok_or_else(|| PyKeyError::new_err(format!("no scale {m_}")))
    }
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    fn __repr__(&self) -> String {
        format!(
            "Curve(rule='{}', mean={}, min={} at {})",
            self.inner.rule.name(),
            self.inner.mean(),
            self.inner.min(),
            self.inner.argmin()
        )
    }
}

/// Everything one scoring run produced.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Result")]
struct PyScoreResult {
    inner: m::ScoreResult,
}

#[pymethods]
impl PyScoreResult {
    /// The method's name.
    #[getter]
    fn method(&self) -> &str {
        &self.inner.method
    }
    /// Its declared CSMF rule.
    #[getter]
    fn rule(&self) -> &'static str {
        self.inner.rule.name()
    }
    /// The seed.
    #[getter]
    fn seed(&self) -> u64 {
        self.inner.seed
    }
    /// The split.
    #[getter]
    fn split(&self) -> u32 {
        self.inner.split
    }
    /// The design.
    #[getter]
    fn design(&self) -> PyDesign {
        PyDesign {
            inner: self.inner.design.clone(),
        }
    }
    /// SHA-256 of the cause list and every input.
    #[getter]
    fn checksum(&self) -> &str {
        &self.inner.checksum
    }
    /// J, the number of causes on the method's list.
    #[getter]
    fn causes(&self) -> usize {
        self.inner.causes
    }
    /// J', the number of causes with test deaths.
    #[getter]
    fn causes_in_play(&self) -> usize {
        self.inner.causes_in_play
    }
    /// n, the number of test deaths.
    #[getter]
    fn deaths(&self) -> usize {
        self.inner.deaths
    }
    /// The number of test deaths of each cause with test deaths.
    #[getter]
    fn deaths_by_cause<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.deaths_by_cause)
    }
    /// The main scores (the record's `headline`).
    #[getter]
    fn headline<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.headline)
    }
    /// The curve under the declared rule.
    #[getter]
    fn curve(&self) -> PyCurve {
        PyCurve {
            inner: self.inner.curve.clone(),
        }
    }
    /// How much of the method's output is indeterminate, measured three ways (`calls`, `mass` and
    /// `true_cause_zero_probability`).
    #[getter]
    fn indeterminate<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.indeterminate)
    }
    /// The diagnostics.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.diagnostics)
    }
    /// The legacy metrics, with the CSMF accuracy's draws (`csmf_accuracy_draws`). It is an empty
    /// dict when they were not computed (`legacy=False`), as in the record (`"legacy": {}`).
    #[getter]
    fn legacy<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let Some(l) = &self.inner.legacy else {
            return Ok(PyDict::new(py).into_any());
        };
        let out = to_py(py, l)?;
        if let Some(a) = &l.csmf_accuracy {
            out.set_item("csmf_accuracy_draws", a.draws.clone())?;
        }
        Ok(out)
    }
    /// Warnings to read beside the scores.
    #[getter]
    fn flags(&self) -> Vec<String> {
        self.inner.flags()
    }
    /// Everything but the per-draw values, as Python objects.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    /// Everything but the per-draw values, as JSON (NaN written as null).
    #[pyo3(signature = (indent=None))]
    fn to_json(&self, indent: Option<usize>) -> PyResult<String> {
        let Some(n) = indent else {
            return self.inner.to_json().map_err(value_err);
        };
        let spaces = " ".repeat(n);
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(spaces.as_bytes());
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        self.inner
            .serialize(&mut ser)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        String::from_utf8(buf).map_err(|e| PyValueError::new_err(e.to_string()))
    }
    /// One flat row for tables.
    fn headline_row<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (k, v) in self.inner.headline_row() {
            out.set_item(k, to_py(py, &v)?)?;
        }
        Ok(out)
    }
    fn __repr__(&self) -> String {
        format!(
            "Result(method={:?}, rule='{}', split={}, jg_mean={}, sca1={})",
            self.inner.method,
            self.inner.rule.name(),
            self.inner.split,
            self.inner.headline.jg_mean,
            self.inner.headline.sca1
        )
    }
}

/// Runs a call of the engine that simulates, with a Python method as `csmf_of` when one is given,
/// and asks Python's check for signals before each batch of draws.
///
/// When a signal (Ctrl-C) is waiting, Python runs its handler. If the handler raises an exception
/// (KeyboardInterrupt by default), the engine stops and the exception propagates unchanged. An
/// exception raised by the Python method also propagates unchanged. Without a method, `run` runs
/// with the interpreter released, and the check takes it back for a moment. Python runs signal
/// handlers on its main thread only, so Ctrl-C does not stop a call made from another thread.
fn simulate<'py, T: Send>(
    py: Python<'py>,
    csmf_of: Option<&Bound<'py, PyAny>>,
    run: impl FnOnce(Option<&mut m::CsmfOf<'_>>, &mut m::KeepGoing<'_>) -> m::Result<T> + Send,
) -> PyResult<T> {
    let Some(f) = csmf_of else {
        let mut raised: Option<PyErr> = None;
        let result = py.detach(|| {
            let mut keep_going = || match Python::attach(|py| py.check_signals()) {
                Ok(()) => true,
                Err(e) => {
                    raised = Some(e);
                    false
                }
            };
            run(None, &mut keep_going)
        });
        return match (result, raised) {
            (Ok(v), _) => Ok(v),
            (Err(_), Some(e)) => Err(e),
            (Err(e), None) => Err(value_err(e)),
        };
    };
    let numpy = py.import("numpy").ok();
    let failure: RefCell<Option<PyErr>> = RefCell::new(None);
    let mut keep_going = || match py.check_signals() {
        Ok(()) => true,
        Err(e) => {
            *failure.borrow_mut() = Some(e);
            false
        }
    };
    let mut method = |idx: &[usize]| -> m::Result<Vec<f64>> {
        let call = || -> PyResult<Vec<f64>> {
            let arg = match &numpy {
                Some(np) => np.call_method1("asarray", (idx.to_vec(),))?,
                None => PyList::new(py, idx)?.into_any(),
            };
            let out = f.call1((arg,))?;
            match out.extract::<Vec<f64>>() {
                Ok(v) => Ok(v),
                Err(_) => Ok(out.extract::<Vec<Vec<f64>>>()?.concat()),
            }
        };
        call().map_err(|e| {
            let msg = e.to_string();
            *failure.borrow_mut() = Some(e);
            m::MetricsError::Method(msg)
        })
    };
    let result = run(Some(&mut method), &mut keep_going);
    match (result, failure.into_inner()) {
        (Ok(v), _) => Ok(v),
        (Err(_), Some(e)) => Err(e),
        (Err(e), None) => Err(value_err(e)),
    }
}

/// The joint-gain curve of a method under its declared CSMF rule.
#[pyfunction]
#[pyo3(signature = (d, rule, seed, design=None, split=0, csmf_of=None, threads=None))]
#[allow(clippy::too_many_arguments)]
fn joint_gain<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    seed: u64,
    design: Option<&Bound<'py, PyDesign>>,
    split: i64,
    csmf_of: Option<&Bound<'py, PyAny>>,
    threads: Option<usize>,
) -> PyResult<PyCurve> {
    let r = self::rule(rule)?;
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let deaths = &d.get().inner;
    let curve = simulate(py, csmf_of, |method, keep_going| {
        m::joint_gain(
            deaths,
            r,
            seed,
            &design,
            split,
            method,
            threads,
            Some(keep_going),
        )
    })?;
    Ok(PyCurve { inner: curve })
}

/// Scores one method on one test split by version 1 of AVA's metric set.
#[pyfunction]
#[pyo3(signature = (d, rule, seed, method="", design=None, split=0, csmf_of=None, legacy=true, threads=None))]
#[allow(clippy::too_many_arguments)]
fn score<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    seed: u64,
    method: &str,
    design: Option<&Bound<'py, PyDesign>>,
    split: i64,
    csmf_of: Option<&Bound<'py, PyAny>>,
    legacy: bool,
    threads: Option<usize>,
) -> PyResult<PyScoreResult> {
    let r = self::rule(rule)?;
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let deaths = &d.get().inner;
    let result = simulate(py, csmf_of, |joint, keep_going| {
        m::score(
            deaths,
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
    })?;
    Ok(PyScoreResult { inner: result })
}

/// The rows of several results (each one's `headline_row`) as CSV text.
#[pyfunction]
fn rows_to_csv(results: Vec<Bound<'_, PyScoreResult>>) -> String {
    let inner: Vec<m::ScoreResult> = results.iter().map(|r| r.get().inner.clone()).collect();
    m::rows_to_csv(&inner)
}

/// Each death's contribution to a CSMF, as n rows of J + 1 values: the causes, then the
/// indeterminate fraction.
#[pyfunction]
fn outputs(d: &Bound<'_, PyDeaths>, rule: &str) -> PyResult<Vec<Vec<f64>>> {
    let inner = &d.get().inner;
    let out = m::outputs(inner, self::rule(rule)?).map_err(value_err)?;
    Ok(out.chunks(inner.j() + 1).map(<[f64]>::to_vec).collect())
}

/// The error of a method's CSMF for one set of deaths, given as positions in `d` (repeats
/// allowed).
#[pyfunction]
fn population_error(d: &Bound<'_, PyDeaths>, rule: &str, positions: Vec<usize>) -> PyResult<f64> {
    m::population_error(&d.get().inner, self::rule(rule)?, &positions).map_err(value_err)
}

/// Total variation distance between CSMFs (one pair, or row by row).
#[pyfunction]
fn tvd<'py>(
    py: Python<'py>,
    a: &Bound<'py, PyAny>,
    b: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let (ra, single) = rows_or_row(a)?;
    let (rb, _) = rows_or_row(b)?;
    if ra.len() != rb.len() || ra.iter().zip(&rb).any(|(x, y)| x.len() != y.len()) {
        return Err(PyValueError::new_err("a and b must have the same shape"));
    }
    let v = ra.iter().zip(&rb).map(|(x, y)| m::tvd(x, y)).collect();
    one_or_many(py, v, single)
}

// ---- the metric set: reference, individual, population, diagnostics, comparison -----------

/// The expected TVD between the uniform CSMF and the true CSMF of m deaths (inf for the whole
/// population).
#[pyfunction]
fn reference_error(jp: usize, m: f64) -> PyResult<f64> {
    m::reference_error(jp, size(m)?).map_err(value_err)
}

/// The expected TVD between the uniform CSMF over all J causes and the true CSMF, when only J'
/// causes have deaths.
#[pyfunction]
#[pyo3(signature = (jp, J, m))]
#[allow(non_snake_case)]
fn uniform_error(jp: usize, J: usize, m: f64) -> PyResult<f64> {
    m::uniform_error(jp, J, size(m)?).map_err(value_err)
}

/// The best constant interval for the CSMF of one cause.
#[pyfunction]
#[pyo3(signature = (jp, n=None, level=0.95))]
fn reference_interval(jp: usize, n: Option<u64>, level: f64) -> PyResult<(f64, f64)> {
    m::reference_interval(jp, n, level).map_err(value_err)
}

/// The expected interval score of the reference intervals, summed over the causes with test
/// deaths.
#[pyfunction]
#[pyo3(signature = (jp, n=None, level=0.95))]
fn reference_interval_score(jp: usize, n: Option<u64>, level: f64) -> PyResult<f64> {
    m::reference_interval_score(jp, n, level).map_err(value_err)
}

/// Gneiting and Raftery's interval score, element by element. The inputs are numbers, sequences of
/// equal length, or rows of them, and the result has the same shape.
#[pyfunction]
#[pyo3(signature = (lo, hi, truth, level=0.95))]
fn interval_score<'py>(
    py: Python<'py>,
    lo: &Bound<'py, PyAny>,
    hi: &Bound<'py, PyAny>,
    truth: &Bound<'py, PyAny>,
    level: f64,
) -> PyResult<Bound<'py, PyAny>> {
    if let (Ok(l), Ok(h), Ok(t)) = (
        lo.extract::<f64>(),
        hi.extract::<f64>(),
        truth.extract::<f64>(),
    ) {
        return Ok(PyFloat::new(py, m::interval_score(l, h, t, level)).into_any());
    }
    let ((l, single), (h, _), (t, _)) = (rows_or_row(lo)?, rows_or_row(hi)?, rows_or_row(truth)?);
    let same = |a: &[Vec<f64>], b: &[Vec<f64>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len())
    };
    if !same(&l, &h) || !same(&l, &t) {
        return Err(PyValueError::new_err(
            "lo, hi and truth must have the same shape",
        ));
    }
    let rows: Vec<Vec<f64>> = (0..l.len())
        .map(|r| {
            (0..l[r].len())
                .map(|k| m::interval_score(l[r][k], h[r][k], t[r][k], level))
                .collect()
        })
        .collect();
    if single {
        Ok(PyList::new(py, &rows[0])?.into_any())
    } else {
        Ok(PyList::new(py, rows)?.into_any())
    }
}

/// The mean CSMF accuracy of the uniform CSMF over populations drawn from Dirichlet(1) on J'
/// causes, by simulation.
#[pyfunction]
#[pyo3(signature = (jp, draws=400_000, seed=0, threads=None))]
fn chance_csmf_accuracy(
    py: Python<'_>,
    jp: usize,
    draws: usize,
    seed: u64,
    threads: Option<usize>,
) -> PyResult<f64> {
    let threads = thread_count(threads);
    simulate(py, None, |_, keep_going| {
        m::chance_csmf_accuracy(jp, draws, seed, threads, Some(keep_going))
    })
}

/// The best constant CSMF for expected TVD, given draws of true CSMFs as rows.
#[pyfunction]
#[pyo3(signature = (samples, iterations=60))]
fn best_constant(samples: &Bound<'_, PyAny>, iterations: usize) -> PyResult<Vec<f64>> {
    let (values, width) = table(samples, "samples")?;
    m::best_constant(&values, width, iterations).map_err(value_err)
}

/// s_j(k) for each cause with test deaths: the proportion of its test deaths whose true cause is
/// in the top k.
#[pyfunction]
#[pyo3(signature = (d, k=1))]
fn hit_rates(d: &Bound<'_, PyDeaths>, k: usize) -> PyResult<Vec<f64>> {
    m::hit_rates(&d.get().inner, k).map_err(value_err)
}

/// Standardised chance-corrected accuracy of the top k causes, SCA_k.
#[pyfunction]
#[pyo3(signature = (d, k=1, standard=None))]
fn sca(d: &Bound<'_, PyDeaths>, k: usize, standard: Option<Vec<f64>>) -> PyResult<f64> {
    m::sca(&d.get().inner, k, standard.as_deref()).map_err(value_err)
}

/// Rank-weighted credit, RR_3.
#[pyfunction]
fn rr3(d: &Bound<'_, PyDeaths>) -> PyResult<f64> {
    m::rr3(&d.get().inner).map_err(value_err)
}

/// Information gain, and the proportion of deaths whose true cause got probability 0.
#[pyfunction]
#[pyo3(signature = (d, epsilon=0.01))]
fn information_gain(d: &Bound<'_, PyDeaths>, epsilon: f64) -> PyResult<(f64, f64)> {
    m::information_gain(&d.get().inner, epsilon).map_err(value_err)
}

/// Murray et al.'s mean chance-corrected concordance, a legacy metric.
#[pyfunction]
#[pyo3(signature = (d, k=1))]
fn mean_ccc(d: &Bound<'_, PyDeaths>, k: usize) -> PyResult<f64> {
    m::mean_ccc(&d.get().inner, k).map_err(value_err)
}

/// Interval gain and coverage of CSMF intervals (arrays of draws by causes with test deaths).
#[pyfunction]
#[pyo3(signature = (lo, hi, truth, jp, n=None, level=0.95))]
fn interval_gain<'py>(
    py: Python<'py>,
    lo: &Bound<'py, PyAny>,
    hi: &Bound<'py, PyAny>,
    truth: &Bound<'py, PyAny>,
    jp: usize,
    n: Option<u64>,
    level: f64,
) -> PyResult<Bound<'py, PyAny>> {
    let (l, _) = rows_or_row(lo)?;
    let (h, _) = rows_or_row(hi)?;
    let (t, _) = rows_or_row(truth)?;
    let out =
        m::interval_gain(&l.concat(), &h.concat(), &t.concat(), jp, n, level).map_err(value_err)?;
    to_py(py, &out)
}

/// Smoothed relative absolute error (one pair, or row by row), the truth first.
#[pyfunction]
fn srae<'py>(
    py: Python<'py>,
    truth: &Bound<'py, PyAny>,
    estimate: &Bound<'py, PyAny>,
    n: u64,
) -> PyResult<Bound<'py, PyAny>> {
    let (rt, single) = rows_or_row(truth)?;
    let (re, _) = rows_or_row(estimate)?;
    if rt.len() != re.len() {
        return Err(PyValueError::new_err(
            "truth and estimate must have the same shape",
        ));
    }
    let v = rt.iter().zip(&re).map(|(t, e)| m::srae(t, e, n)).collect();
    one_or_many(py, v, single)
}

/// Relative-error gain for the whole population, for per-death rules.
#[pyfunction]
#[pyo3(signature = (d, rule, seed, design=None, split=0, threads=None))]
fn relative_error_gain(
    py: Python<'_>,
    d: &Bound<'_, PyDeaths>,
    rule: &str,
    seed: u64,
    design: Option<&Bound<'_, PyDesign>>,
    split: i64,
    threads: Option<usize>,
) -> PyResult<f64> {
    let r = self::rule(rule)?;
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let deaths = &d.get().inner;
    simulate(py, None, |_, keep_going| {
        m::relative_error_gain(deaths, r, seed, &design, split, threads, Some(keep_going))
    })
}

/// The tree error (one pair, or row by row), the truth first.
#[pyfunction]
fn tree_error<'py>(
    py: Python<'py>,
    truth: &Bound<'py, PyAny>,
    estimate: &Bound<'py, PyAny>,
    groups: Vec<i64>,
) -> PyResult<Bound<'py, PyAny>> {
    let (rt, single) = rows_or_row(truth)?;
    let (re, _) = rows_or_row(estimate)?;
    if rt.len() != re.len() {
        return Err(PyValueError::new_err(
            "truth and estimate must have the same shape",
        ));
    }
    let v = rt
        .iter()
        .zip(&re)
        .map(|(t, e)| m::tree_error(t, e, &groups))
        .collect::<m::Result<Vec<f64>>>()
        .map_err(value_err)?;
    one_or_many(py, v, single)
}

/// Murray et al.'s CSMF accuracy, a legacy metric, over the whole list given, as in
/// `standard.csmf_accuracy` (one pair, or row by row), the truth first.
#[pyfunction]
fn metrics_csmf_accuracy<'py>(
    py: Python<'py>,
    truth: &Bound<'py, PyAny>,
    estimate: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let (rt, single) = rows_or_row(truth)?;
    let (re, _) = rows_or_row(estimate)?;
    if rt.len() != re.len() {
        return Err(PyValueError::new_err(
            "truth and estimate must have the same shape",
        ));
    }
    let v = rt
        .iter()
        .zip(&re)
        .map(|(t, e)| m::csmf_accuracy(t, e))
        .collect();
    one_or_many(py, v, single)
}

/// Legacy CSMF accuracy by Murray et al.'s protocol, with the chance corrections.
#[pyfunction]
#[pyo3(signature = (d, rule, seed, design=None, split=0, indeterminate="redistribute", threads=None))]
#[allow(clippy::too_many_arguments)]
fn legacy_csmf_accuracy<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    seed: u64,
    design: Option<&Bound<'py, PyDesign>>,
    split: i64,
    indeterminate: &str,
    threads: Option<usize>,
) -> PyResult<Bound<'py, PyAny>> {
    let r = self::rule(rule)?;
    let how = match indeterminate {
        "redistribute" => m::Indeterminate::Redistribute,
        "error" => m::Indeterminate::Error,
        _ => {
            return Err(PyValueError::new_err(
                "indeterminate must be 'redistribute' or 'error'",
            ));
        }
    };
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let deaths = &d.get().inner;
    let out = simulate(py, None, |_, keep_going| {
        m::legacy_csmf_accuracy(
            deaths,
            r,
            seed,
            &design,
            split,
            how,
            threads,
            Some(keep_going),
        )
    })?;
    to_py(py, &out)
}

/// Counts of top calls by reference cause, with a row for each cause with test deaths and a column
/// for each of the J causes, then one for no cause.
#[pyfunction]
fn confusion(d: &Bound<'_, PyDeaths>) -> Vec<Vec<u64>> {
    let inner = &d.get().inner;
    m::confusion(inner)
        .chunks(inner.j() + 1)
        .map(<[u64]>::to_vec)
        .collect()
}

/// Pontius and Millones's split of the top-1 errors.
#[pyfunction]
fn quantity_allocation<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
) -> PyResult<Bound<'py, PyAny>> {
    to_py(py, &m::quantity_allocation(&d.get().inner))
}

/// The method's home composition over the causes with test deaths.
#[pyfunction]
#[pyo3(signature = (d, rule="counted"))]
fn home_composition<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
) -> PyResult<Bound<'py, PyAny>> {
    let out = m::home_composition(&d.get().inner, self::rule(rule)?).map_err(value_err)?;
    to_py(py, &out)
}

/// The mean joint gain of A minus that of B, on the draws they share.
#[pyfunction]
fn paired_difference<'py>(
    py: Python<'py>,
    a: &Bound<'py, PyCurve>,
    b: &Bound<'py, PyCurve>,
) -> PyResult<Bound<'py, PyAny>> {
    let out = m::paired_difference(&a.get().inner, &b.get().inner).map_err(value_err)?;
    to_py(py, &out)
}

/// The probability that one method beats another on every axis. `a` and `b` are rows of two
/// values (version 1's levels) or of three (version 2's axes I, P and R), the same for both.
#[pyfunction]
#[pyo3(signature = (a, b, prior=(1.0, 1.0, 1.0), draws=100_000, seed=0))]
fn dominance<'py>(
    py: Python<'py>,
    a: &Bound<'py, PyAny>,
    b: &Bound<'py, PyAny>,
    prior: (f64, f64, f64),
    draws: usize,
    seed: u64,
) -> PyResult<Bound<'py, PyAny>> {
    let p = [prior.0, prior.1, prior.2];
    let two = (a.extract::<Vec<[f64; 2]>>(), b.extract::<Vec<[f64; 2]>>());
    let three = (a.extract::<Vec<[f64; 3]>>(), b.extract::<Vec<[f64; 3]>>());
    let out = match (two, three) {
        ((Ok(a), Ok(b)), _) => py.detach(|| m::dominance(&a, &b, p, draws, seed)),
        (_, (Ok(a), Ok(b))) => py.detach(|| m::dominance(&a, &b, p, draws, seed)),
        _ => {
            return Err(PyTypeError::new_err(
                "a and b must be rows of two values (two levels) or of three (I, P, R), the \
                 same for both",
            ));
        }
    }
    .map_err(value_err)?;
    to_py(py, &out)
}

/// Interval for the mean of per-split differences, corrected for the overlap between splits.
#[pyfunction]
#[pyo3(signature = (diffs, test_fraction, level=0.95))]
fn corrected_interval(
    py: Python<'_>,
    diffs: Vec<f64>,
    test_fraction: f64,
    level: f64,
) -> PyResult<Bound<'_, PyAny>> {
    let out = m::corrected_interval(&diffs, test_fraction, level).map_err(value_err)?;
    to_py(py, &out)
}

// ---- the metric set's version 2: three axes ----------------------------------------------------

/// Pairs keyed by label, from a mapping or a sequence of (key, value) pairs. A mapping is a dict or
/// anything with `items()`, such as a pandas Series. Each key is its `str()`.
fn keyed<'py>(obj: &Bound<'py, PyAny>, what: &str) -> PyResult<Vec<(String, Bound<'py, PyAny>)>> {
    let items = if !obj.is_instance_of::<PyString>() && obj.hasattr("items")? {
        obj.call_method0("items")?
    } else {
        obj.clone()
    };
    let mut out = Vec::new();
    for item in items.try_iter()? {
        let (k, v): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item?.extract().map_err(|_| {
            PyTypeError::new_err(format!("{what} must be a mapping, or (key, value) pairs"))
        })?;
        out.push((k.str()?.to_string(), v));
    }
    Ok(out)
}

/// A CSMF by cause ID (π₀ or a reference), as a mapping or (cause, value) pairs.
fn mix_of(obj: &Bound<'_, PyAny>, what: &str) -> PyResult<Vec<(String, f64)>> {
    keyed(obj, what)?
        .into_iter()
        .map(|(k, v)| {
            let x: f64 = v.extract().map_err(|_| {
                PyTypeError::new_err(format!("{what}'s value for {k:?} must be a number"))
            })?;
            Ok((k, x))
        })
        .collect()
}

/// π₀ by cause ID, as a mapping or (cause, value) pairs.
fn pi0_of(obj: &Bound<'_, PyAny>) -> PyResult<Vec<(String, f64)>> {
    mix_of(obj, "pi0")
}

/// Three bands by name ("none", "some" or "good"), in the order I, P, R.
fn bands_of(names: Vec<String>) -> PyResult<[m::Band; 3]> {
    let bands = names
        .iter()
        .map(|n| m::Band::from_name(n).map_err(value_err))
        .collect::<PyResult<Vec<_>>>()?;
    bands.try_into().map_err(|b: Vec<m::Band>| {
        PyValueError::new_err(format!(
            "give three bands, for I, P and R (got {})",
            b.len()
        ))
    })
}

fn axes_of(v: [f64; 3]) -> m::Axes {
    m::Axes {
        i: v[0],
        p: v[1],
        r: v[2],
    }
}

fn thresholds_or_default(t: Option<&Bound<'_, PyThresholds>>) -> m::Thresholds {
    t.map_or_else(m::Thresholds::default, |t| t.get().inner.clone())
}

fn layout_of(name: &str) -> PyResult<m::Layout> {
    match name {
        "auto" => Ok(m::Layout::Auto),
        "together" => Ok(m::Layout::Together),
        "small_multiples" => Ok(m::Layout::SmallMultiples),
        other => Err(PyValueError::new_err(format!(
            "layout must be \"auto\", \"together\" or \"small_multiples\" (got {other:?})"
        ))),
    }
}

/// A curve's points as dicts, each with the scale (inf for the whole population), the mean over
/// splits, and the interval's ends (None for one split).
fn points_to_py<'py>(py: Python<'py>, points: &[m::CurvePoint]) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for p in points {
        let d = PyDict::new(py);
        d.set_item("m", p.m.as_f64())?;
        d.set_item("value", p.value)?;
        d.set_item("interval", p.interval)?;
        out.append(d)?;
    }
    Ok(out)
}

/// The thresholds of the bands, per axis in the order I, P, R.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Thresholds")]
struct PyThresholds {
    inner: m::Thresholds,
}

#[pymethods]
impl PyThresholds {
    #[new]
    #[pyo3(signature = (lower=m::LOWER, upper=m::UPPER))]
    fn new(lower: [f64; 3], upper: [f64; 3]) -> PyResult<Self> {
        let inner = m::Thresholds { lower, upper };
        inner.validate().map_err(value_err)?;
        Ok(PyThresholds { inner })
    }
    /// a, for each axis. An axis whose value, after rounding, is below a has no gain.
    #[getter]
    fn lower(&self) -> [f64; 3] {
        self.inner.lower
    }
    /// b, for each axis. An axis whose value, after rounding, is b or above is good.
    #[getter]
    fn upper(&self) -> [f64; 3] {
        self.inner.upper
    }
    /// Whether these are the placeholder defaults, `LOWER` and `UPPER`.
    #[getter]
    fn is_default(&self) -> bool {
        self.inner == m::Thresholds::default()
    }
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .cast::<PyThresholds>()
            .is_ok_and(|o| o.get().inner == self.inner)
    }
    fn __repr__(&self) -> String {
        format!(
            "Thresholds(lower={:?}, upper={:?})",
            self.inner.lower, self.inner.upper
        )
    }
}

/// π₀ made ready for one test split's deaths.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Centre")]
struct PyCentre {
    inner: m::Centre,
}

#[pymethods]
impl PyCentre {
    #[new]
    #[pyo3(signature = (d, pi0, label="", floor=m::FLOOR))]
    fn new(
        d: &Bound<'_, PyDeaths>,
        pi0: &Bound<'_, PyAny>,
        label: &str,
        floor: f64,
    ) -> PyResult<Self> {
        let pairs = pi0_of(pi0)?;
        let ids: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
        let values: Vec<f64> = pairs.iter().map(|(_, v)| *v).collect();
        let inner =
            m::Centre::new(&d.get().inner, &ids, &values, label, floor).map_err(value_err)?;
        Ok(PyCentre { inner })
    }
    /// Where π₀ comes from.
    #[getter]
    fn label(&self) -> &str {
        &self.inner.label
    }
    /// SHA-256 of π₀ as given.
    #[getter]
    fn checksum(&self) -> &str {
        &self.inner.checksum
    }
    /// The causes with test deaths, by ID.
    #[getter]
    fn causes(&self) -> Vec<String> {
        self.inner.causes.clone()
    }
    /// π₀ over the causes with test deaths, in the same order. It sums to 1.
    #[getter]
    fn shares(&self) -> Vec<f64> {
        self.inner.shares.clone()
    }
    /// The fraction π₀ gave to causes without test deaths, which are dropped.
    #[getter]
    fn dropped(&self) -> f64 {
        self.inner.dropped
    }
    /// The causes with test deaths whose value in π₀ was raised to the floor.
    #[getter]
    fn raised(&self) -> Vec<String> {
        self.inner.raised.clone()
    }
    /// The floor. A cause with test deaths whose value in π₀ is below it is raised to it.
    #[getter]
    fn floor(&self) -> f64 {
        self.inner.floor
    }
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    fn __repr__(&self) -> String {
        format!(
            "Centre(label={:?}, causes={}, dropped={}, raised={:?})",
            self.inner.label,
            self.inner.causes.len(),
            self.inner.dropped,
            self.inner.raised
        )
    }
}

/// A fixed CSMF for R to be measured against in place of the best answer that uses no information
/// about the deaths, made ready for one test split's deaths. R measured against it is not an
/// `ava-metrics/2` score.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Reference")]
struct PyReference {
    inner: m::Reference,
}

#[pymethods]
impl PyReference {
    #[new]
    #[pyo3(signature = (d, values, label=""))]
    fn new(d: &Bound<'_, PyDeaths>, values: &Bound<'_, PyAny>, label: &str) -> PyResult<Self> {
        let pairs = mix_of(values, "the reference")?;
        let ids: Vec<&str> = pairs.iter().map(|(k, _)| k.as_str()).collect();
        let values: Vec<f64> = pairs.iter().map(|(_, v)| *v).collect();
        let inner = m::Reference::new(&d.get().inner, &ids, &values, label).map_err(value_err)?;
        Ok(PyReference { inner })
    }
    /// What the reference is.
    #[getter]
    fn label(&self) -> &str {
        &self.inner.label
    }
    /// SHA-256 of the reference as given.
    #[getter]
    fn checksum(&self) -> &str {
        &self.inner.checksum
    }
    /// The causes with test deaths, by ID.
    #[getter]
    fn causes(&self) -> Vec<String> {
        self.inner.causes.clone()
    }
    /// The reference over the causes with test deaths, in the same order. It sums to 1.
    #[getter]
    fn shares(&self) -> Vec<f64> {
        self.inner.shares.clone()
    }
    /// The fraction the reference gave to causes without test deaths, which are dropped.
    #[getter]
    fn dropped(&self) -> f64 {
        self.inner.dropped
    }
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    fn __repr__(&self) -> String {
        format!(
            "Reference(label={:?}, causes={}, dropped={})",
            self.inner.label,
            self.inner.causes.len(),
            self.inner.dropped
        )
    }
}

/// One method's three axes summarised over its splits.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "Summary")]
struct PySummary {
    inner: m::Summary,
}

#[pymethods]
impl PySummary {
    /// The number of splits.
    #[getter]
    fn units(&self) -> usize {
        self.inner.units
    }
    /// I: its value, interval and band.
    #[getter]
    fn i<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.i)
    }
    /// P: its value, interval and band.
    #[getter]
    fn p<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.p)
    }
    /// R: its value, interval and band.
    #[getter]
    fn r<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.r)
    }
    /// The values (I, P, R).
    #[getter]
    fn values(&self) -> [f64; 3] {
        self.inner.axes().values()
    }
    /// S, from the means of I, P and R.
    #[getter]
    fn s(&self) -> f64 {
        self.inner.s
    }
    /// S's interval (None for one split).
    #[getter]
    fn s_interval<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner.s_interval)
    }
    /// The bands of I, P and R.
    #[getter]
    fn bands(&self) -> Vec<&'static str> {
        self.inner.bands().map(m::Band::name).to_vec()
    }
    /// The profile, such as "G-S-N".
    #[getter]
    fn profile(&self) -> &str {
        &self.inner.profile
    }
    /// The grade, 1 to 5.
    #[getter]
    fn grade(&self) -> u8 {
        self.inner.grade
    }
    /// The thresholds the bands used.
    #[getter]
    fn thresholds(&self) -> PyThresholds {
        PyThresholds {
            inner: self.inner.thresholds.clone(),
        }
    }
    /// Warnings to read beside the summary.
    #[getter]
    fn flags(&self) -> Vec<String> {
        self.inner.flags.clone()
    }
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    fn __repr__(&self) -> String {
        let [i, p, r] = self.inner.axes().values();
        format!(
            "Summary(I={i}, P={p}, R={r}, S={}, profile='{}', grade={}, units={})",
            self.inner.s, self.inner.profile, self.inner.grade, self.inner.units
        )
    }
}

/// Everything one scoring run by version 2 produced.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "ResultV2")]
struct PyResultV2 {
    inner: m::ScoreResultV2,
}

#[pymethods]
impl PyResultV2 {
    /// The method's name.
    #[getter]
    fn method(&self) -> &str {
        &self.inner.method
    }
    /// Its declared CSMF rule.
    #[getter]
    fn rule(&self) -> &'static str {
        self.inner.rule.name()
    }
    /// The seed.
    #[getter]
    fn seed(&self) -> u64 {
        self.inner.seed
    }
    /// The split.
    #[getter]
    fn split(&self) -> u32 {
        self.inner.split
    }
    /// The design.
    #[getter]
    fn design(&self) -> PyDesign {
        PyDesign {
            inner: self.inner.design.clone(),
        }
    }
    /// SHA-256 of the cause list and every input.
    #[getter]
    fn checksum(&self) -> &str {
        &self.inner.checksum
    }
    /// J, the number of causes on the method's list.
    #[getter]
    fn causes(&self) -> usize {
        self.inner.causes
    }
    /// J', the number of causes with test deaths.
    #[getter]
    fn causes_in_play(&self) -> usize {
        self.inner.causes_in_play
    }
    /// n, the number of test deaths.
    #[getter]
    fn deaths(&self) -> usize {
        self.inner.deaths
    }
    /// The parts computed, by name.
    #[getter]
    fn parts(&self) -> Vec<&'static str> {
        self.inner.parts.names()
    }
    /// The thresholds of the bands.
    #[getter]
    fn thresholds(&self) -> PyThresholds {
        PyThresholds {
            inner: self.inner.thresholds.clone(),
        }
    }
    /// π₀ as the design used it (None when no part needed it).
    #[getter]
    fn centre(&self) -> Option<PyCentre> {
        self.inner
            .centre
            .as_ref()
            .map(|c| PyCentre { inner: c.clone() })
    }
    /// The concentration κ (None when no part needed π₀).
    #[getter]
    fn kappa(&self) -> Option<f64> {
        self.inner.kappa
    }
    /// The fixed CSMF R was measured against, when one was given. It is None when R has version
    /// 2's own reference.
    #[getter]
    fn reference(&self) -> Option<PyReference> {
        self.inner
            .reference
            .as_ref()
            .map(|r| PyReference { inner: r.clone() })
    }
    /// The values of κ used for sensitivity.
    #[getter]
    fn spreads(&self) -> Vec<f64> {
        self.inner.spreads.clone()
    }
    /// Version 1's result (None when that part was not chosen).
    #[getter]
    fn version1(&self) -> Option<PyScoreResult> {
        self.inner
            .version1
            .as_ref()
            .map(|v| PyScoreResult { inner: v.clone() })
    }
    /// I, P (a Scale), R (a Scale), S, the bands, the profile and the grade (None when not
    /// chosen).
    #[getter]
    fn axes<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let Some(a) = &self.inner.axes else {
            return Ok(None);
        };
        let out = to_py(py, a)?;
        out.set_item("p", Bound::new(py, PyScale { inner: a.p.clone() })?)?;
        out.set_item("r", Bound::new(py, PyScale { inner: a.r.clone() })?)?;
        Ok(Some(out))
    }
    /// The values (I, P, R), when the axes were chosen.
    #[getter]
    fn axes_values(&self) -> Option<[f64; 3]> {
        self.inner.axes_values().map(|a| a.values())
    }
    /// The realistic joint-gain curve JG_R (None when not chosen).
    #[getter]
    fn realistic_curve(&self) -> Option<PyCurve> {
        self.inner
            .realistic_curve
            .as_ref()
            .map(|c| PyCurve { inner: c.clone() })
    }
    /// R at each value of κ used for sensitivity, as dicts of `kappa` and `scale` (None when not
    /// chosen).
    #[getter]
    fn sensitivity<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyList>>> {
        let Some(spreads) = &self.inner.sensitivity else {
            return Ok(None);
        };
        Ok(Some(spreads_to_py(py, spreads)?))
    }
    /// The errors against the test deaths' own CSMF, as TVDs from 0 to 1 (None when not chosen).
    #[getter]
    fn own_mix<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        self.inner
            .own_mix
            .as_ref()
            .map(|o| to_py(py, o))
            .transpose()
    }
    /// Warnings to read beside the scores. Version 1's warnings are in its own result.
    #[getter]
    fn flags(&self) -> Vec<String> {
        self.inner.flags()
    }
    /// Everything but the per-draw values and π₀'s values, as Python objects.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &self.inner)
    }
    /// Everything but the per-draw values and π₀'s values, as JSON (NaN written as null).
    #[pyo3(signature = (indent=None))]
    fn to_json(&self, indent: Option<usize>) -> PyResult<String> {
        let Some(n) = indent else {
            return self.inner.to_json().map_err(value_err);
        };
        let spaces = " ".repeat(n);
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(spaces.as_bytes());
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        self.inner
            .serialize(&mut ser)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        String::from_utf8(buf).map_err(|e| PyValueError::new_err(e.to_string()))
    }
    /// One flat row for tables.
    fn headline_row<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (k, v) in self.inner.headline_row() {
            out.set_item(k, to_py(py, &v)?)?;
        }
        Ok(out)
    }
    fn __repr__(&self) -> String {
        match &self.inner.axes {
            Some(a) => format!(
                "ResultV2(method={:?}, rule='{}', split={}, I={}, P={}, R={}, S={}, profile='{}')",
                self.inner.method,
                self.inner.rule.name(),
                self.inner.split,
                a.i.value,
                a.p.gain,
                a.r.gain,
                a.s,
                a.profile
            ),
            None => format!(
                "ResultV2(method={:?}, rule='{}', split={}, parts={:?})",
                self.inner.method,
                self.inner.rule.name(),
                self.inner.split,
                self.inner.parts.names()
            ),
        }
    }
}

/// One method made ready for the graphic.
#[pyclass(frozen, module = "applyverbalautopsy.metrics", name = "MethodFigure")]
struct PyMethodFigure {
    inner: m::MethodFigure,
}

#[pymethods]
impl PyMethodFigure {
    /// The method's name.
    #[getter]
    fn name(&self) -> &str {
        &self.inner.name
    }
    /// Its axes summarised over splits.
    #[getter]
    fn summary(&self) -> PySummary {
        PySummary {
            inner: self.inner.summary.clone(),
        }
    }
    /// The joint-gain curve JG(m) at any CSMF, over splits, as dicts of `m`, `value` and
    /// `interval`.
    #[getter]
    fn any_mix<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        points_to_py(py, &self.inner.any_mix)
    }
    /// The realistic joint-gain curve JG_R(m), over splits, as dicts of `m`, `value` and
    /// `interval`.
    #[getter]
    fn realistic<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        points_to_py(py, &self.inner.realistic)
    }
    /// π₀'s labels, one per split.
    #[getter]
    fn pi0_labels(&self) -> Vec<String> {
        self.inner.pi0_labels.clone()
    }
    /// The labels of the fixed CSMFs R was measured against, one per split. It is empty when R has
    /// version 2's own reference.
    #[getter]
    fn reference_labels(&self) -> Vec<String> {
        self.inner.reference_labels.clone()
    }
    /// The concentration κ.
    #[getter]
    fn kappa(&self) -> Option<f64> {
        self.inner.kappa
    }
    /// The data checksum of each split.
    #[getter]
    fn checksums(&self) -> Vec<String> {
        self.inner.checksums.clone()
    }
    fn __repr__(&self) -> String {
        format!(
            "MethodFigure(name={:?}, S={}, profile='{}', splits={})",
            self.inner.name,
            self.inner.summary.s,
            self.inner.summary.profile,
            self.inner.checksums.len()
        )
    }
}

fn spreads_to_py<'py>(py: Python<'py>, spreads: &[m::Spread]) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for s in spreads {
        let d = PyDict::new(py);
        d.set_item("kappa", s.kappa)?;
        d.set_item(
            "scale",
            Bound::new(
                py,
                PyScale {
                    inner: s.scale.clone(),
                },
            )?,
        )?;
        out.append(d)?;
    }
    Ok(out)
}

/// Scores one method on one test split by version 2 of AVA's metric set.
#[pyfunction]
#[pyo3(signature = (
    d, rule, seed, method="", design=None, pi0=None, pi0_label="", kappa=m::KAPPA,
    sensitivity=m::SENSITIVITY.to_vec(), floor=m::FLOOR, reference=None, reference_label="",
    split=0, csmf_of=None, parts=None, thresholds=None, threads=None
))]
#[allow(clippy::too_many_arguments)]
fn score_v2<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    seed: u64,
    method: &str,
    design: Option<&Bound<'py, PyDesign>>,
    pi0: Option<&Bound<'py, PyAny>>,
    pi0_label: &str,
    kappa: f64,
    sensitivity: Vec<f64>,
    floor: f64,
    reference: Option<&Bound<'py, PyAny>>,
    reference_label: &str,
    split: i64,
    csmf_of: Option<&Bound<'py, PyAny>>,
    parts: Option<Vec<String>>,
    thresholds: Option<&Bound<'py, PyThresholds>>,
    threads: Option<usize>,
) -> PyResult<PyResultV2> {
    let r = self::rule(rule)?;
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let parts = match parts {
        Some(names) => m::Parts::from_names(&names).map_err(value_err)?,
        None => m::Parts::default(),
    };
    let thresholds = thresholds_or_default(thresholds);
    let realistic = match pi0 {
        Some(p) => Some(m::Realistic {
            pi0: pi0_of(p)?,
            label: pi0_label.to_owned(),
            kappa,
            sensitivity,
            floor,
            reference: reference.map(|x| mix_of(x, "the reference")).transpose()?,
            reference_label: reference_label.to_owned(),
        }),
        None => None,
    };
    let deaths = &d.get().inner;
    let result = simulate(py, csmf_of, |joint, keep_going| {
        m::score_v2(
            deaths,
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
    })?;
    Ok(PyResultV2 { inner: result })
}

/// The realistic joint-gain curve JG_R, over populations drawn around π₀ with concentration κ.
#[pyfunction]
#[pyo3(signature = (d, rule, seed, centre, kappa=m::KAPPA, reference=None, design=None, split=0, csmf_of=None, threads=None))]
#[allow(clippy::too_many_arguments)]
fn realistic_gain<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    seed: u64,
    centre: &Bound<'py, PyCentre>,
    kappa: f64,
    reference: Option<&Bound<'py, PyReference>>,
    design: Option<&Bound<'py, PyDesign>>,
    split: i64,
    csmf_of: Option<&Bound<'py, PyAny>>,
    threads: Option<usize>,
) -> PyResult<PyCurve> {
    let r = self::rule(rule)?;
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let deaths = &d.get().inner;
    let centre = &centre.get().inner;
    let reference = reference.map(|r| &r.get().inner);
    let curve = simulate(py, csmf_of, |method, keep_going| {
        m::realistic_gain(
            deaths,
            r,
            seed,
            &design,
            split,
            centre,
            kappa,
            reference,
            method,
            threads,
            Some(keep_going),
        )
    })?;
    Ok(PyCurve { inner: curve })
}

/// R at each concentration in `kappas`, for the whole population only, as dicts of `kappa` and
/// `scale`.
#[pyfunction]
#[pyo3(signature = (d, rule, seed, centre, kappas=m::SENSITIVITY.to_vec(), reference=None, design=None, split=0, csmf_of=None, threads=None))]
#[allow(clippy::too_many_arguments)]
fn sensitivity<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    seed: u64,
    centre: &Bound<'py, PyCentre>,
    kappas: Vec<f64>,
    reference: Option<&Bound<'py, PyReference>>,
    design: Option<&Bound<'py, PyDesign>>,
    split: i64,
    csmf_of: Option<&Bound<'py, PyAny>>,
    threads: Option<usize>,
) -> PyResult<Bound<'py, PyList>> {
    let r = self::rule(rule)?;
    let design = design_or_default(design);
    let split = split_number(split)?;
    let threads = thread_count(threads);
    let deaths = &d.get().inner;
    let centre = &centre.get().inner;
    let reference = reference.map(|r| &r.get().inner);
    let spreads = simulate(py, csmf_of, |method, keep_going| {
        m::sensitivity(
            deaths,
            r,
            seed,
            &design,
            split,
            centre,
            &kappas,
            reference,
            method,
            threads,
            Some(keep_going),
        )
    })?;
    spreads_to_py(py, &spreads)
}

/// The errors against the test deaths' own CSMF, for one split: the TVDs between that CSMF and the
/// method's CSMF (`method`), π₀ (`centre`), the best answer that uses no information about the
/// deaths (`best`), and a given reference (`reference`).
#[pyfunction]
#[pyo3(signature = (d, rule, centre, kappa=m::KAPPA, reference=None, csmf_of=None))]
fn own_mix<'py>(
    py: Python<'py>,
    d: &Bound<'py, PyDeaths>,
    rule: &str,
    centre: &Bound<'py, PyCentre>,
    kappa: f64,
    reference: Option<&Bound<'py, PyReference>>,
    csmf_of: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let r = self::rule(rule)?;
    let deaths = &d.get().inner;
    let centre = &centre.get().inner;
    let reference = reference.map(|r| &r.get().inner);
    let out = simulate(py, csmf_of, |method, _| {
        m::own_mix(deaths, r, centre, kappa, reference, method)
    })?;
    to_py(py, &out)
}

/// R on real CSMFs, from each unit's errors against its own CSMF. Each unit is a dict with
/// `method`, `centre`, `best` and, optionally, `reference` (as `own_mix` gives them), or a tuple
/// in that order.
#[pyfunction]
fn r_observed(units: &Bound<'_, PyAny>) -> PyResult<f64> {
    let mut out = Vec::new();
    for u in units.try_iter()? {
        let u = u?;
        let (method, centre, best, reference) = if u.is_instance_of::<PyDict>() {
            let get = |k: &str| -> PyResult<f64> {
                u.get_item(k)
                    .map_err(|_| PyKeyError::new_err(format!("an own_mix unit has no {k:?}")))?
                    .extract()
            };
            let reference: Option<f64> = match u.get_item("reference") {
                Ok(x) => x.extract()?,
                Err(_) => None,
            };
            (get("method")?, get("centre")?, get("best")?, reference)
        } else if let Ok((method, centre, best)) = u.extract::<(f64, f64, f64)>() {
            (method, centre, best, None)
        } else {
            u.extract::<(f64, f64, f64, Option<f64>)>()?
        };
        out.push(m::OwnMix {
            method,
            centre,
            best,
            reference,
        });
    }
    m::r_observed(&out).map_err(value_err)
}

/// The best answer that uses no information about the deaths, at m deaths, for populations drawn
/// around `centre` with concentration κ. It is a dict of `answer` and `error`.
#[pyfunction]
fn best_constant_exact(
    py: Python<'_>,
    centre: Vec<f64>,
    kappa: f64,
    m: f64,
) -> PyResult<Bound<'_, PyAny>> {
    let out = m::best_constant_exact(&centre, kappa, size(m)?).map_err(value_err)?;
    to_py(py, &out)
}

/// The expected error of a fixed answer at m deaths, for populations drawn around `centre` with
/// concentration κ.
#[pyfunction]
fn expected_error(answer: Vec<f64>, centre: Vec<f64>, kappa: f64, m: f64) -> PyResult<f64> {
    m::expected_error(&answer, &centre, kappa, size(m)?).map_err(value_err)
}

/// I for one test split: a dict of `value` and `sca`.
#[pyfunction]
fn individual<'py>(py: Python<'py>, d: &Bound<'py, PyDeaths>) -> PyResult<Bound<'py, PyAny>> {
    let out = m::individual(&d.get().inner).map_err(value_err)?;
    to_py(py, &out)
}

/// S, the geometric mean of I, P and R, with each set to 0 when it is 0 or below.
#[pyfunction]
fn summary_gain(i: f64, p: f64, r: f64) -> f64 {
    m::summary_gain(i, p, r)
}

/// A number rounded to three decimals, half to even.
#[pyfunction]
fn round3(x: f64) -> f64 {
    m::round3(x)
}

/// The band of one axis: "none", "some" or "good".
#[pyfunction]
#[pyo3(signature = (value, lower_end, a, b))]
fn band(value: f64, lower_end: Option<f64>, a: f64, b: f64) -> PyResult<&'static str> {
    Ok(m::band(value, lower_end, a, b).map_err(value_err)?.name())
}

/// The profile of three bands (I, P, R), such as "G-S-N".
#[pyfunction]
fn profile(bands: Vec<String>) -> PyResult<String> {
    Ok(m::profile(bands_of(bands)?))
}

/// The grade of three bands (I, P, R), 1 to 5.
#[pyfunction]
fn grade(bands: Vec<String>) -> PyResult<u8> {
    Ok(m::grade(bands_of(bands)?))
}

/// I, P and R summarised over splits, given as rows of (I, P, R).
#[pyfunction]
#[pyo3(signature = (splits, test_fraction, level=0.95, thresholds=None))]
fn summarise(
    splits: Vec<[f64; 3]>,
    test_fraction: f64,
    level: f64,
    thresholds: Option<&Bound<'_, PyThresholds>>,
) -> PyResult<PySummary> {
    let axes: Vec<m::Axes> = splits.into_iter().map(axes_of).collect();
    let t = thresholds_or_default(thresholds);
    let inner = m::summarise(&axes, test_fraction, level, &t).map_err(value_err)?;
    Ok(PySummary { inner })
}

/// The axes of several results, one per split, summarised.
#[pyfunction]
#[pyo3(signature = (results, test_fraction, level=0.95, thresholds=None))]
fn summarise_results(
    results: Vec<Bound<'_, PyResultV2>>,
    test_fraction: f64,
    level: f64,
    thresholds: Option<&Bound<'_, PyThresholds>>,
) -> PyResult<PySummary> {
    let inner: Vec<m::ScoreResultV2> = results.iter().map(|r| r.get().inner.clone()).collect();
    let t = thresholds_or_default(thresholds);
    let inner = m::summarise_results(&inner, test_fraction, level, &t).map_err(value_err)?;
    Ok(PySummary { inner })
}

/// Every site's I, P, R, S, profile and grade, and the worst site by S and by each axis. `sites`
/// gives each site's (I, P, R), as a mapping or as pairs.
#[pyfunction]
#[pyo3(signature = (sites, thresholds=None))]
fn transport<'py>(
    py: Python<'py>,
    sites: &Bound<'py, PyAny>,
    thresholds: Option<&Bound<'py, PyThresholds>>,
) -> PyResult<Bound<'py, PyAny>> {
    let sites: Vec<(String, m::Axes)> = keyed(sites, "sites")?
        .into_iter()
        .map(|(k, v)| Ok((k, axes_of(v.extract()?))))
        .collect::<PyResult<_>>()?;
    let t = thresholds_or_default(thresholds);
    let out = m::transport(&sites, &t).map_err(value_err)?;
    to_py(py, &out)
}

/// The paired differences, A minus B, in I, P, R and S over the same splits, with corrected
/// intervals. `a` and `b` are rows of (I, P, R).
#[pyfunction]
#[pyo3(signature = (a, b, test_fraction, level=0.95))]
fn paired_axes(
    py: Python<'_>,
    a: Vec<[f64; 3]>,
    b: Vec<[f64; 3]>,
    test_fraction: f64,
    level: f64,
) -> PyResult<Bound<'_, PyAny>> {
    let a: Vec<m::Axes> = a.into_iter().map(axes_of).collect();
    let b: Vec<m::Axes> = b.into_iter().map(axes_of).collect();
    let out = m::paired_axes(&a, &b, test_fraction, level).map_err(value_err)?;
    to_py(py, &out)
}

/// Whether method A is placed above method B when both have S = 0.
#[pyfunction]
#[pyo3(signature = (a, b, margin=m::TIE_MARGIN))]
fn beats_at_zero(a: &Bound<'_, PySummary>, b: &Bound<'_, PySummary>, margin: f64) -> bool {
    m::beats_at_zero(&a.get().inner, &b.get().inner, margin)
}

/// The order of a ranking display: positions in `methods`, best first.
#[pyfunction]
fn display_order(methods: Vec<Bound<'_, PySummary>>) -> Vec<usize> {
    let inner: Vec<m::Summary> = methods.iter().map(|s| s.get().inner.clone()).collect();
    m::display_order(&inner)
}

/// The rows of several version 2 results (each one's `headline_row`) as CSV text.
#[pyfunction]
fn rows_to_csv_v2(results: Vec<Bound<'_, PyResultV2>>) -> String {
    let inner: Vec<m::ScoreResultV2> = results.iter().map(|r| r.get().inner.clone()).collect();
    m::rows_to_csv_v2(&inner)
}

/// Curves, one per split, summarised scale by scale as dicts of `m`, `value` and `interval`.
#[pyfunction]
#[pyo3(signature = (curves, test_fraction, level=0.95))]
fn summarise_curves<'py>(
    py: Python<'py>,
    curves: Vec<Bound<'py, PyCurve>>,
    test_fraction: f64,
    level: f64,
) -> PyResult<Bound<'py, PyList>> {
    let inner: Vec<&m::Curve> = curves.iter().map(|c| &c.get().inner).collect();
    let out = m::summarise_curves(&inner, test_fraction, level).map_err(value_err)?;
    points_to_py(py, &out)
}

/// One method's results over splits made ready for the graphic.
#[pyfunction]
#[pyo3(signature = (name, results, test_fraction, level=0.95, thresholds=None))]
fn method_figure(
    name: &str,
    results: Vec<Bound<'_, PyResultV2>>,
    test_fraction: f64,
    level: f64,
    thresholds: Option<&Bound<'_, PyThresholds>>,
) -> PyResult<PyMethodFigure> {
    let inner: Vec<m::ScoreResultV2> = results.iter().map(|r| r.get().inner.clone()).collect();
    let t = thresholds_or_default(thresholds);
    let inner = m::method_figure(name, &inner, test_fraction, level, &t).map_err(value_err)?;
    Ok(PyMethodFigure { inner })
}

/// SHA-256 over every method's name and per-split data checksums.
#[pyfunction]
fn figure_checksum(figures: Vec<Bound<'_, PyMethodFigure>>) -> String {
    let inner: Vec<m::MethodFigure> = figures.iter().map(|f| f.get().inner.clone()).collect();
    m::figure_checksum(&inner)
}

/// The standard graphic of one or more methods, as SVG text.
#[pyfunction]
#[pyo3(signature = (figures, layout="auto", title=None))]
fn graphic(
    figures: Vec<Bound<'_, PyMethodFigure>>,
    layout: &str,
    title: Option<String>,
) -> PyResult<String> {
    let inner: Vec<m::MethodFigure> = figures.iter().map(|f| f.get().inner.clone()).collect();
    let options = m::GraphicOptions {
        layout: layout_of(layout)?,
        title,
    };
    m::graphic(&inner, &options).map_err(value_err)
}

// ---- the module ------------------------------------------------------------------------------

/// The Rust engine of `applyverbalautopsy`.
#[pymodule]
fn _engine(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add_function(wrap_pyfunction!(csmf, module)?)?;
    module.add_function(wrap_pyfunction!(csmf_accuracy, module)?)?;
    module.add_function(wrap_pyfunction!(concordance, module)?)?;
    module.add_function(wrap_pyfunction!(concordance_top_k, module)?)?;
    module.add_class::<PyConcordance>()?;
    module.add_function(wrap_pyfunction!(standard_csmf_accuracy, module)?)?;
    module.add_function(wrap_pyfunction!(standard_concordance, module)?)?;
    // Python's `applyverbalautopsy.standard.Concordance` (the name `Concordance` is the first
    // release's class).
    module.add(
        "StandardConcordance",
        py.get_type::<PyStandardConcordance>(),
    )?;
    module.add("SUM_TOLERANCE", standard::SUM_TOLERANCE)?;

    module.add("METRIC_SET", m::METRIC_SET)?;
    module.add(
        "SCALES",
        PyTuple::new(py, m::SCALES.iter().map(|s| s.as_f64()))?,
    )?;
    module.add("NO_CAUSE", NO_CAUSE)?;
    module.add("RANKS", m::RANKS)?;
    module.add("ZERO_PROBABILITY_FLAG", m::ZERO_PROBABILITY_FLAG)?;
    module.add("FLAXMAN_CHANCE", m::FLAXMAN_CHANCE)?;
    module.add_class::<PyDeaths>()?;
    module.add_class::<PyDesign>()?;
    module.add_class::<PyScale>()?;
    module.add_class::<PyCurve>()?;
    module.add_class::<PyScoreResult>()?;
    for f in [
        wrap_pyfunction!(encode, module)?,
        wrap_pyfunction!(ranked_calls, module)?,
        wrap_pyfunction!(joint_gain, module)?,
        wrap_pyfunction!(score, module)?,
        wrap_pyfunction!(rows_to_csv, module)?,
        wrap_pyfunction!(outputs, module)?,
        wrap_pyfunction!(population_error, module)?,
        wrap_pyfunction!(tvd, module)?,
        wrap_pyfunction!(reference_error, module)?,
        wrap_pyfunction!(uniform_error, module)?,
        wrap_pyfunction!(reference_interval, module)?,
        wrap_pyfunction!(reference_interval_score, module)?,
        wrap_pyfunction!(interval_score, module)?,
        wrap_pyfunction!(chance_csmf_accuracy, module)?,
        wrap_pyfunction!(best_constant, module)?,
        wrap_pyfunction!(hit_rates, module)?,
        wrap_pyfunction!(sca, module)?,
        wrap_pyfunction!(rr3, module)?,
        wrap_pyfunction!(information_gain, module)?,
        wrap_pyfunction!(mean_ccc, module)?,
        wrap_pyfunction!(interval_gain, module)?,
        wrap_pyfunction!(srae, module)?,
        wrap_pyfunction!(relative_error_gain, module)?,
        wrap_pyfunction!(tree_error, module)?,
        wrap_pyfunction!(metrics_csmf_accuracy, module)?,
        wrap_pyfunction!(legacy_csmf_accuracy, module)?,
        wrap_pyfunction!(confusion, module)?,
        wrap_pyfunction!(quantity_allocation, module)?,
        wrap_pyfunction!(home_composition, module)?,
        wrap_pyfunction!(paired_difference, module)?,
        wrap_pyfunction!(dominance, module)?,
        wrap_pyfunction!(corrected_interval, module)?,
    ] {
        module.add_function(f)?;
    }

    // Version 2: three axes.
    module.add("METRIC_SET_2", m::METRIC_SET_2)?;
    module.add("KAPPA", m::KAPPA)?;
    module.add("FLOOR", m::FLOOR)?;
    module.add("SENSITIVITY", PyTuple::new(py, m::SENSITIVITY)?)?;
    module.add("LOWER", PyTuple::new(py, m::LOWER)?)?;
    module.add("UPPER", PyTuple::new(py, m::UPPER)?)?;
    module.add("TIE_MARGIN", m::TIE_MARGIN)?;
    module.add("AXES", PyTuple::new(py, m::AXES)?)?;
    module.add("PARTS", PyTuple::new(py, m::Parts::NAMES)?)?;
    module.add(
        "DEFAULT_PARTS",
        PyTuple::new(py, m::Parts::default().names())?,
    )?;
    module.add("MAX_OVERLAY", m::MAX_OVERLAY)?;
    module.add("COLOURS", PyTuple::new(py, m::COLOURS)?)?;
    module.add_class::<PyThresholds>()?;
    module.add_class::<PyCentre>()?;
    module.add_class::<PyReference>()?;
    module.add_class::<PySummary>()?;
    module.add_class::<PyResultV2>()?;
    module.add_class::<PyMethodFigure>()?;
    for f in [
        wrap_pyfunction!(score_v2, module)?,
        wrap_pyfunction!(realistic_gain, module)?,
        wrap_pyfunction!(sensitivity, module)?,
        wrap_pyfunction!(own_mix, module)?,
        wrap_pyfunction!(r_observed, module)?,
        wrap_pyfunction!(best_constant_exact, module)?,
        wrap_pyfunction!(expected_error, module)?,
        wrap_pyfunction!(individual, module)?,
        wrap_pyfunction!(summary_gain, module)?,
        wrap_pyfunction!(round3, module)?,
        wrap_pyfunction!(band, module)?,
        wrap_pyfunction!(profile, module)?,
        wrap_pyfunction!(grade, module)?,
        wrap_pyfunction!(summarise, module)?,
        wrap_pyfunction!(summarise_results, module)?,
        wrap_pyfunction!(transport, module)?,
        wrap_pyfunction!(paired_axes, module)?,
        wrap_pyfunction!(beats_at_zero, module)?,
        wrap_pyfunction!(display_order, module)?,
        wrap_pyfunction!(rows_to_csv_v2, module)?,
        wrap_pyfunction!(summarise_curves, module)?,
        wrap_pyfunction!(method_figure, module)?,
        wrap_pyfunction!(figure_checksum, module)?,
        wrap_pyfunction!(graphic, module)?,
    ] {
        module.add_function(f)?;
    }
    Ok(())
}
