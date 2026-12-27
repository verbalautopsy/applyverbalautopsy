//! Cause lists.
//!
//! Concept note: `docs/concepts/core/result-type.md`. A cause list is ordered: the order is
//! the algorithm's, and it breaks ties in rankings (`top-cause-rules.md`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The code the serialised CSMF uses for the indeterminate share; no cause may use it.
pub const INDETERMINATE_CODE: &str = "indeterminate";

/// One cause: a stable code (for files and joins) and a label (for people).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub code: String,
    pub label: String,
}

impl Cause {
    pub fn new(code: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            label: label.into(),
        }
    }
}

/// An ordered list of causes with unique, non-empty codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Cause>", into = "Vec<Cause>")]
pub struct CauseList {
    causes: Vec<Cause>,
}

impl CauseList {
    /// Builds a cause list; codes must be non-empty, unique and not reserved.
    pub fn new(causes: Vec<Cause>) -> Result<Self> {
        let mut seen = HashSet::new();
        for (position, cause) in causes.iter().enumerate() {
            if cause.code.is_empty() {
                return Err(Error::EmptyCauseCode { position });
            }
            if cause.code == INDETERMINATE_CODE {
                return Err(Error::ReservedCauseCode {
                    code: cause.code.clone(),
                });
            }
            if !seen.insert(cause.code.as_str()) {
                return Err(Error::DuplicateCause {
                    code: cause.code.clone(),
                });
            }
        }
        Ok(Self { causes })
    }

    /// A cause list whose labels are the codes.
    pub fn from_codes<S: AsRef<str>>(codes: &[S]) -> Result<Self> {
        Self::new(
            codes
                .iter()
                .map(|c| Cause::new(c.as_ref(), c.as_ref()))
                .collect(),
        )
    }

    pub fn len(&self) -> usize {
        self.causes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.causes.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Cause> {
        self.causes.get(index)
    }

    /// The position of a cause by its code.
    pub fn index_of(&self, code: &str) -> Option<usize> {
        self.causes.iter().position(|c| c.code == code)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Cause> {
        self.causes.iter()
    }
}

impl TryFrom<Vec<Cause>> for CauseList {
    type Error = Error;
    fn try_from(causes: Vec<Cause>) -> Result<Self> {
        Self::new(causes)
    }
}

impl From<CauseList> for Vec<Cause> {
    fn from(list: CauseList) -> Self {
        list.causes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_checked() {
        assert!(CauseList::from_codes(&["A", "B"]).is_ok());
        assert_eq!(
            CauseList::from_codes(&["A", "A"]).unwrap_err(),
            Error::DuplicateCause { code: "A".into() }
        );
        assert_eq!(
            CauseList::from_codes(&["A", ""]).unwrap_err(),
            Error::EmptyCauseCode { position: 1 }
        );
        assert!(matches!(
            CauseList::from_codes(&[INDETERMINATE_CODE]),
            Err(Error::ReservedCauseCode { .. })
        ));
    }

    #[test]
    fn lookup() {
        let list = CauseList::new(vec![
            Cause::new("01.01", "Sepsis"),
            Cause::new("01.02", "ARI"),
        ])
        .unwrap();
        assert_eq!(list.index_of("01.02"), Some(1));
        assert_eq!(list.index_of("99"), None);
        assert_eq!(list.get(0).unwrap().label, "Sepsis");
        assert_eq!(list.len(), 2);
    }
}
