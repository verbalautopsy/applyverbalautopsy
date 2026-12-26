//! The test deaths and what a method said about each, checked and coded by cause index.

use std::collections::{HashMap, HashSet};

use sha2::{Digest, Sha256};

use super::error::{MetricsError, Result, value_error};

/// The number of ranked calls kept per death.
pub const RANKS: usize = 3;

/// A death's top three causes, as indices into the cause list. An entry is `None` where the
/// method gave no cause, or a no-cause category, at that rank.
pub type Calls = [Option<usize>; RANKS];

/// Test deaths, coded against the method's cause list. Make one with [`encode`], which takes
/// labels, or [`Deaths::new`], which takes indices.
#[derive(Debug, Clone, PartialEq)]
pub struct Deaths {
    causes: Vec<String>,
    truth: Vec<usize>,
    calls: Vec<Calls>,
    probs: Option<Vec<f64>>,
}

impl Deaths {
    /// Test deaths from indices.
    ///
    /// - `causes`: the method's cause list, J IDs. No-cause categories are not on it.
    /// - `truth`: each death's reference cause, an index into `causes`.
    /// - `calls`: each death's top three causes.
    /// - `probs`: each death's probabilities for the J causes, row by row (n × J), or `None`.
    ///   Each row sums to at most 1. The rest is the indeterminate fraction, which counts as
    ///   error.
    pub fn new(
        causes: Vec<String>,
        truth: Vec<usize>,
        calls: Vec<Calls>,
        probs: Option<Vec<f64>>,
    ) -> Result<Deaths> {
        let j = causes.len();
        let n = truth.len();
        let mut seen = HashSet::with_capacity(j);
        if let Some(c) = causes.iter().find(|c| !seen.insert(c.as_str())) {
            return Err(MetricsError::CauseList {
                reason: format!("repeats an ID ({c:?})"),
            });
        }
        if n == 0 {
            return Err(MetricsError::NoDeaths);
        }
        if let Some(i) = truth.iter().position(|&t| t >= j) {
            return Err(MetricsError::Death {
                what: "reference cause",
                death: i,
                reason: "is not on the cause list",
            });
        }
        if calls.len() != n {
            return Err(MetricsError::Shape {
                what: "calls",
                expected: format!("one row per death ({n})"),
                got: calls.len().to_string(),
            });
        }
        if let Some(i) = calls
            .iter()
            .position(|c| c.iter().flatten().any(|&k| k >= j))
        {
            return Err(MetricsError::Death {
                what: "call",
                death: i,
                reason: "is not on the cause list",
            });
        }
        if let Some(p) = &probs {
            if p.len() != n * j {
                return Err(MetricsError::Shape {
                    what: "probs",
                    expected: format!("n × J = {n} × {j} = {} values", n * j),
                    got: p.len().to_string(),
                });
            }
            if p.iter().any(|x| !x.is_finite() || *x < 0.0) {
                return Err(value_error("probs", "must be finite and not negative"));
            }
            if let Some(i) = p
                .chunks(j.max(1))
                .position(|row| row.iter().sum::<f64>() > 1.0 + 1e-9)
            {
                return Err(MetricsError::Death {
                    what: "probabilities",
                    death: i,
                    reason: "sum to more than 1",
                });
            }
        }
        Ok(Deaths {
            causes,
            truth,
            calls,
            probs,
        })
    }

    /// The number of deaths, n.
    pub fn n(&self) -> usize {
        self.truth.len()
    }

    /// The number of causes on the method's list, J.
    pub fn j(&self) -> usize {
        self.causes.len()
    }

    /// The method's cause list.
    pub fn causes(&self) -> &[String] {
        &self.causes
    }

    /// Each death's reference cause.
    pub fn truth(&self) -> &[usize] {
        &self.truth
    }

    /// Each death's top three calls.
    pub fn calls(&self) -> &[Calls] {
        &self.calls
    }

    /// The probabilities, n × J row by row, if the method gives them.
    pub fn probs(&self) -> Option<&[f64]> {
        self.probs.as_deref()
    }

    /// Death i's probabilities, if the method gives them.
    pub fn probs_of(&self, i: usize) -> Option<&[f64]> {
        let j = self.j();
        self.probs.as_deref().map(|p| &p[i * j..(i + 1) * j])
    }

    /// The causes with test deaths (at least one each), in list order.
    pub fn in_play(&self) -> Vec<usize> {
        let mut has = vec![false; self.j()];
        for &t in &self.truth {
            has[t] = true;
        }
        (0..self.j()).filter(|&k| has[k]).collect()
    }

    /// The positions of the deaths of each cause with test deaths, in the order of
    /// [`Deaths::in_play`].
    pub fn members(&self) -> Vec<Vec<usize>> {
        let mut by_cause = vec![Vec::new(); self.j()];
        for (i, &t) in self.truth.iter().enumerate() {
            by_cause[t].push(i);
        }
        by_cause.into_iter().filter(|g| !g.is_empty()).collect()
    }

    /// The deaths at the given positions, such as a site or a subgroup.
    pub fn subset(&self, positions: &[usize]) -> Result<Deaths> {
        if let Some(&i) = positions.iter().find(|&&i| i >= self.n()) {
            return Err(MetricsError::Position {
                position: i,
                deaths: self.n(),
            });
        }
        let j = self.j();
        Deaths::new(
            self.causes.clone(),
            positions.iter().map(|&i| self.truth[i]).collect(),
            positions.iter().map(|&i| self.calls[i]).collect(),
            self.probs.as_ref().map(|p| {
                positions
                    .iter()
                    .flat_map(|&i| p[i * j..(i + 1) * j].iter().copied())
                    .collect()
            }),
        )
    }

    /// SHA-256 of the cause list and every input, recorded with each result: the cause IDs
    /// joined by the unit separator (0x1F), then the reference causes and the calls as 64-bit
    /// little-endian integers (−1 for no cause), then the probabilities as 64-bit little-endian
    /// floats. The Python reference computes the same bytes.
    pub fn checksum(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.causes.join("\u{1f}").as_bytes());
        for &t in &self.truth {
            h.update((t as i64).to_le_bytes());
        }
        for c in &self.calls {
            for k in c {
                h.update(k.map_or(-1, |k| k as i64).to_le_bytes());
            }
        }
        if let Some(p) = &self.probs {
            for x in p {
                h.update(x.to_le_bytes());
            }
        }
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Each death's top three causes from its probabilities (n × J, row by row).
///
/// Ties go to the cause listed first, and only causes with positive probability are called: a
/// death with fewer than three such causes gets `None` at the remaining ranks.
pub fn ranked_calls(probs: &[f64], j: usize) -> Vec<Calls> {
    if j == 0 {
        return Vec::new();
    }
    probs
        .chunks(j)
        .map(|row| {
            let mut top: Calls = [None; RANKS];
            for (k, &p) in row.iter().enumerate() {
                if p.is_nan() || p <= 0.0 {
                    continue;
                }
                // Insert k before the first entry it strictly beats (earlier causes win ties).
                if let Some(r) = (0..RANKS).find(|&r| top[r].is_none_or(|t| p > row[t])) {
                    for s in (r + 1..RANKS).rev() {
                        top[s] = top[s - 1];
                    }
                    top[r] = Some(k);
                }
            }
            top
        })
        .collect()
}

/// A death's probabilities, labelled by column.
#[derive(Debug, Clone, Copy)]
pub struct ProbTable<'a, S> {
    /// The probabilities, n × (number of IDs), row by row.
    pub values: &'a [f64],
    /// Each column's ID. `None` means the columns are the cause list, in order.
    pub ids: Option<&'a [S]>,
}

/// Codes labelled data against the method's cause list.
///
/// - `causes`: the method's cause list (IDs).
/// - `no_cause`: IDs of categories that name no cause, such as ICD-10 R99, "Undetermined" or
///   "Indeterminate". These are not causes. A call of one counts as an error, and probability
///   given to one is part of the indeterminate fraction.
/// - `truth`: each death's reference cause ID.
/// - `calls`: each death's top cause, or its top causes in order (up to three are kept). A
///   missing call (`None` or an empty label) or a no-cause category means no cause at that
///   rank. When `calls` is `None` they come from the probabilities.
/// - `probs`: each death's probabilities, one column per ID. Columns of no-cause categories are
///   dropped, so their mass is indeterminate.
///
/// An ID that is neither a cause nor a no-cause category is an error, as is a reference cause
/// that is not on the cause list, because the method and the data must be coded the same way.
pub fn encode<S: AsRef<str>>(
    causes: &[S],
    truth: &[S],
    calls: Option<&[Vec<Option<S>>]>,
    probs: Option<ProbTable<'_, S>>,
    no_cause: &[S],
) -> Result<Deaths> {
    let causes: Vec<String> = causes.iter().map(|c| c.as_ref().to_owned()).collect();
    let index: HashMap<&str, usize> = causes
        .iter()
        .enumerate()
        .map(|(k, c)| (c.as_str(), k))
        .collect();
    let blank: HashSet<&str> = no_cause.iter().map(AsRef::as_ref).collect();
    let mut clash: Vec<&str> = blank
        .iter()
        .copied()
        .filter(|b| index.contains_key(b))
        .collect();
    if !clash.is_empty() {
        clash.sort_unstable();
        return Err(MetricsError::CauseList {
            reason: format!("holds no-cause categories: {clash:?}"),
        });
    }

    let mut y = Vec::with_capacity(truth.len());
    for (i, label) in truth.iter().enumerate() {
        let key = label.as_ref();
        match index.get(key) {
            Some(&k) => y.push(k),
            None => {
                return Err(MetricsError::Label {
                    what: "reference cause",
                    death: i,
                    label: key.to_owned(),
                    reason: if blank.contains(key) {
                        "is a no-cause category"
                    } else {
                        "is not on the cause list"
                    },
                });
            }
        }
    }
    let n = y.len();
    let j = causes.len();

    let p = match probs {
        None => None,
        Some(table) => {
            let ids: Vec<&str> = match table.ids {
                Some(ids) => ids.iter().map(AsRef::as_ref).collect(),
                None => causes.iter().map(String::as_str).collect(),
            };
            let width = ids.len();
            if table.values.len() != n * width {
                return Err(MetricsError::Shape {
                    what: "probs",
                    expected: format!("one row per death and one column per ID ({n} by {width})"),
                    got: format!("{} values", table.values.len()),
                });
            }
            let mut target = Vec::with_capacity(width);
            for key in &ids {
                match index.get(key) {
                    Some(&k) => target.push(Some(k)),
                    None if blank.contains(key) => target.push(None),
                    None => {
                        return Err(MetricsError::ProbabilityColumn {
                            id: (*key).to_owned(),
                        });
                    }
                }
            }
            let mut p = vec![0.0; n * j];
            if width > 0 {
                for (i, row) in table.values.chunks(width).enumerate() {
                    for (col, &x) in row.iter().enumerate() {
                        if let Some(k) = target[col] {
                            p[i * j + k] += x;
                        }
                    }
                }
            }
            Some(p)
        }
    };

    let c = match calls {
        None => match &p {
            Some(p) => ranked_calls(p, j),
            None => {
                return Err(MetricsError::Rule(
                    "give calls, probabilities, or both".into(),
                ));
            }
        },
        Some(rows) => {
            if rows.len() != n {
                return Err(MetricsError::Shape {
                    what: "calls",
                    expected: format!("one per death ({n})"),
                    got: rows.len().to_string(),
                });
            }
            let mut out = Vec::with_capacity(n);
            for (i, row) in rows.iter().enumerate() {
                let mut coded: Calls = [None; RANKS];
                for (r, label) in row.iter().take(RANKS).enumerate() {
                    let key = label.as_ref().map(AsRef::as_ref).unwrap_or("");
                    if key.is_empty() || blank.contains(key) {
                        continue;
                    }
                    match index.get(key) {
                        Some(&k) => coded[r] = Some(k),
                        None => {
                            return Err(MetricsError::Label {
                                what: "call",
                                death: i,
                                label: key.to_owned(),
                                reason: "is not on the cause list",
                            });
                        }
                    }
                }
                out.push(coded);
            }
            out
        }
    };

    Deaths::new(causes, y, c, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: &str) -> Option<&str> {
        Some(x)
    }

    #[test]
    fn ranks_break_ties_by_list_order() {
        let p = [0.2, 0.5, 0.2, 0.0, 0.1, 0.0, 0.0, 0.0];
        let calls = ranked_calls(&p, 4);
        assert_eq!(calls[0], [Some(1), Some(0), Some(2)]);
        assert_eq!(calls[1], [Some(0), None, None]);
    }

    #[test]
    fn encode_labels() {
        let causes = ["a", "b", "c"];
        let truth = ["a", "b", "c", "a"];
        let calls = vec![
            vec![s("a")],
            vec![s("R99"), s("b")],
            vec![None],
            vec![s(""), s("c"), s("a"), s("b")],
        ];
        let d = encode(&causes, &truth, Some(&calls), None, &["R99"]).unwrap();
        assert_eq!(d.truth(), &[0, 1, 2, 0]);
        assert_eq!(d.calls()[1], [None, Some(1), None]);
        assert_eq!(d.calls()[3], [None, Some(2), Some(0)]);
        assert_eq!(d.in_play(), vec![0, 1, 2]);
    }

    #[test]
    fn encode_probabilities_by_id() {
        let causes = ["a", "b"];
        let truth = ["a", "b"];
        let values = [0.1, 0.6, 0.3, 0.5, 0.2, 0.3];
        let ids = ["b", "a", "Undetermined"];
        let table = ProbTable {
            values: &values,
            ids: Some(&ids[..]),
        };
        let d = encode(&causes, &truth, None, Some(table), &["Undetermined"]).unwrap();
        assert_eq!(d.probs_of(0).unwrap(), &[0.6, 0.1]);
        assert_eq!(d.calls()[1], [Some(1), Some(0), None]);
    }

    #[test]
    fn encode_refuses_what_it_cannot_code() {
        let causes = ["a", "b"];
        assert!(matches!(
            encode(
                &causes,
                &["a", "z"],
                Some(&[vec![s("a")], vec![s("a")]]),
                None,
                &[]
            ),
            Err(MetricsError::Label { death: 1, .. })
        ));
        assert!(matches!(
            encode(
                &causes,
                &["a", "R99"],
                Some(&[vec![s("a")], vec![s("a")]]),
                None,
                &["R99"]
            ),
            Err(MetricsError::Label {
                reason: "is a no-cause category",
                ..
            })
        ));
        assert!(matches!(
            encode(&causes, &["a"], Some(&[vec![s("x")]]), None, &[]),
            Err(MetricsError::Label { what: "call", .. })
        ));
        assert!(matches!(
            encode(&causes, &["a"], None, None, &[]),
            Err(MetricsError::Rule(_))
        ));
        assert!(matches!(
            encode(&causes, &["a"], Some(&[vec![s("a")]]), None, &["a"]),
            Err(MetricsError::CauseList { .. })
        ));
        let values = [0.5, 0.5];
        let ids = ["a", "q"];
        let table = ProbTable {
            values: &values,
            ids: Some(&ids[..]),
        };
        assert!(matches!(
            encode(&causes, &["a"], None, Some(table), &[]),
            Err(MetricsError::ProbabilityColumn { .. })
        ));
    }

    #[test]
    fn checks_on_indices() {
        let c = vec!["a".to_string(), "b".to_string()];
        assert!(Deaths::new(c.clone(), vec![], vec![], None).is_err());
        assert!(Deaths::new(c.clone(), vec![2], vec![[None; 3]], None).is_err());
        assert!(Deaths::new(c.clone(), vec![0], vec![[Some(5), None, None]], None).is_err());
        assert!(Deaths::new(c.clone(), vec![0], vec![[None; 3]], Some(vec![0.7, 0.7])).is_err());
        assert!(Deaths::new(c.clone(), vec![0], vec![[None; 3]], Some(vec![-0.1, 0.5])).is_err());
        assert!(Deaths::new(vec!["a".into(), "a".into()], vec![0], vec![[None; 3]], None).is_err());
        let d = Deaths::new(c, vec![0, 1, 1], vec![[Some(0), None, None]; 3], None).unwrap();
        let sub = d.subset(&[2, 0]).unwrap();
        assert_eq!(sub.truth(), &[1, 0]);
        assert!(d.subset(&[3]).is_err());
        assert_eq!(d.members(), vec![vec![0], vec![1, 2]]);
        assert_eq!(d.checksum().len(), 64);
    }

    /// An error about one death carries the death's position, so that a caller who counts from 1
    /// (R) can say it in its own terms.
    #[test]
    fn errors_carry_the_position() {
        let c = vec!["a".to_string(), "b".to_string()];
        let none = [None; 3];
        let e = Deaths::new(c.clone(), vec![0, 2], vec![none; 2], None).unwrap_err();
        assert!(matches!(
            e,
            MetricsError::Death {
                what: "reference cause",
                death: 1,
                ..
            }
        ));
        assert_eq!(
            e.to_string(),
            "the reference cause of death 1 is not on the cause list"
        );
        let calls = vec![none, none, [Some(0), Some(5), None]];
        let e = Deaths::new(c.clone(), vec![0, 1, 1], calls, None).unwrap_err();
        assert!(matches!(
            e,
            MetricsError::Death {
                what: "call",
                death: 2,
                ..
            }
        ));
        let probs = Some(vec![0.5, 0.5, 0.7, 0.7]);
        let e = Deaths::new(c.clone(), vec![0, 1], vec![none; 2], probs).unwrap_err();
        assert!(matches!(
            e,
            MetricsError::Death {
                what: "probabilities",
                death: 1,
                ..
            }
        ));
        let d = Deaths::new(c, vec![0, 1], vec![none; 2], None).unwrap();
        let e = d.subset(&[0, 4]).unwrap_err();
        assert_eq!(
            e,
            MetricsError::Position {
                position: 4,
                deaths: 2
            }
        );
        assert_eq!(
            e.to_string(),
            "position 4 is not below the number of deaths (2)"
        );
    }
}
