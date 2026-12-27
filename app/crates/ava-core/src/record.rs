//! The VA record: an identifier and one yes / no / missing response per indicator.
//!
//! Concept note: `docs/concepts/core/va-record-and-codings.md`. Text codes are turned into
//! [`Response`]s once, here, at the input boundary; no algorithm sees `"Y"`, `""`, `"."`,
//! `"y"`, `"n"` or `"-"`.

use std::collections::{HashMap, HashSet};

use crate::error::{Error, Result};

/// One answer to one binary indicator.
///
/// How an algorithm reads it is the algorithm's business (InterVA-5 compares it with the
/// indicator's substantive value; InSilicoVA drops `Missing` from the likelihood; InterVA-4,
/// NBC and Tariff use only `Yes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Response {
    Yes,
    No,
    Missing,
}

/// How yes, no and missing are written in a data file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Coding {
    /// WHO 2012 / InterVA-4 format: `Y` or `y` yes, empty no, `.` missing.
    Who2012,
    /// WHO 2016 / InterVA-5 format: `Y` or `y` yes, `N` or `n` no; `-`, `.` or empty missing.
    Who2016,
    /// Codes chosen by the user (for customised data).
    Custom(CustomCoding),
}

impl Coding {
    /// The response a cell stands for, or `None` if the cell is not a code of this coding.
    /// Codes match exactly: case as listed, no white space.
    pub fn decode(&self, cell: &str) -> Option<Response> {
        match self {
            Coding::Who2012 => match cell {
                "Y" | "y" => Some(Response::Yes),
                "" => Some(Response::No),
                "." => Some(Response::Missing),
                _ => None,
            },
            Coding::Who2016 => match cell {
                "Y" | "y" => Some(Response::Yes),
                "N" | "n" => Some(Response::No),
                "-" | "." | "" => Some(Response::Missing),
                _ => None,
            },
            Coding::Custom(c) => c.decode(cell),
        }
    }

    /// The canonical spelling of a response in this coding.
    pub fn encode(&self, response: Response) -> &str {
        match self {
            Coding::Who2012 => match response {
                Response::Yes => "Y",
                Response::No => "",
                Response::Missing => ".",
            },
            Coding::Who2016 => match response {
                Response::Yes => "y",
                Response::No => "n",
                Response::Missing => "-",
            },
            Coding::Custom(c) => c.encode(response),
        }
    }

    /// A short name for messages.
    pub fn name(&self) -> &'static str {
        match self {
            Coding::Who2012 => "WHO 2012",
            Coding::Who2016 => "WHO 2016",
            Coding::Custom(_) => "custom",
        }
    }
}

/// A user-defined coding: three disjoint, non-empty lists of codes. The first code in each
/// list is the canonical spelling used when writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomCoding {
    yes: Vec<String>,
    no: Vec<String>,
    missing: Vec<String>,
}

impl CustomCoding {
    /// Builds a coding; fails if a list is empty or a code is in two lists.
    pub fn new(yes: Vec<String>, no: Vec<String>, missing: Vec<String>) -> Result<Self> {
        for (name, list) in [("yes", &yes), ("no", &no), ("missing", &missing)] {
            if list.is_empty() {
                return Err(Error::InvalidCoding {
                    reason: format!("the {name} list is empty"),
                });
            }
        }
        let mut seen = HashSet::new();
        for code in yes.iter().chain(&no).chain(&missing) {
            if !seen.insert(code.as_str()) {
                return Err(Error::InvalidCoding {
                    reason: format!("`{code}` is listed more than once"),
                });
            }
        }
        Ok(Self { yes, no, missing })
    }

    fn decode(&self, cell: &str) -> Option<Response> {
        if self.yes.iter().any(|c| c == cell) {
            Some(Response::Yes)
        } else if self.no.iter().any(|c| c == cell) {
            Some(Response::No)
        } else if self.missing.iter().any(|c| c == cell) {
            Some(Response::Missing)
        } else {
            None
        }
    }

    fn encode(&self, response: Response) -> &str {
        // The constructor guarantees each list is non-empty.
        match response {
            Response::Yes => &self.yes[0],
            Response::No => &self.no[0],
            Response::Missing => &self.missing[0],
        }
    }
}

/// One death: its identifier and its responses, in the record set's indicator order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaRecord {
    id: String,
    responses: Vec<Response>,
}

impl VaRecord {
    /// A record; the identifier must not be empty.
    pub fn new(id: impl Into<String>, responses: Vec<Response>) -> Result<Self> {
        let id = id.into();
        if id.is_empty() {
            return Err(Error::EmptyId {
                context: "record built in code".into(),
            });
        }
        Ok(Self { id, responses })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn responses(&self) -> &[Response] {
        &self.responses
    }
}

/// Records sharing one ordered list of indicator names.
///
/// Invariants: indicator names are non-empty and unique ignoring ASCII case; record
/// identifiers are unique; every record has one response per indicator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSet {
    indicators: Vec<String>,
    records: Vec<VaRecord>,
}

/// A decoded table: the records, and the input columns that were neither the identifier
/// nor an indicator (so the caller can report them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub records: RecordSet,
    pub ignored_columns: Vec<String>,
}

impl RecordSet {
    /// Builds a record set from records made in code, checking the invariants.
    pub fn new(indicators: Vec<String>, records: Vec<VaRecord>) -> Result<Self> {
        check_indicators(&indicators)?;
        let mut ids = HashSet::new();
        for r in &records {
            if r.responses.len() != indicators.len() {
                return Err(Error::ResponseCount {
                    record: r.id.clone(),
                    expected: indicators.len(),
                    found: r.responses.len(),
                });
            }
            if !ids.insert(r.id.as_str()) {
                return Err(Error::DuplicateId { id: r.id.clone() });
            }
        }
        Ok(Self {
            indicators,
            records,
        })
    }

    /// Decodes a table of text cells.
    ///
    /// Columns are matched to `indicators` and `id_column` by name, ignoring ASCII case, so
    /// the input's column order does not matter. Every indicator must be present. Cells must
    /// be exact codes of `coding`; anything else is an error naming the record and column.
    pub fn decode<H, C, R, I>(
        header: &[H],
        rows: &[R],
        id_column: &str,
        indicators: &[I],
        coding: &Coding,
    ) -> Result<Decoded>
    where
        H: AsRef<str>,
        C: AsRef<str>,
        R: AsRef<[C]>,
        I: AsRef<str>,
    {
        let indicators: Vec<String> = indicators.iter().map(|s| s.as_ref().to_owned()).collect();
        check_indicators(&indicators)?;

        // Header positions by case-folded name.
        let mut position: HashMap<String, usize> = HashMap::new();
        for (j, name) in header.iter().enumerate() {
            let name = name.as_ref();
            if position.insert(name.to_ascii_lowercase(), j).is_some() {
                return Err(Error::DuplicateColumn {
                    column: name.to_owned(),
                });
            }
        }
        let find = |name: &str| -> Result<usize> {
            position
                .get(&name.to_ascii_lowercase())
                .copied()
                .ok_or_else(|| Error::MissingColumn {
                    column: name.to_owned(),
                })
        };
        let id_at = find(id_column)?;
        let columns: Vec<usize> = indicators
            .iter()
            .map(|name| find(name))
            .collect::<Result<_>>()?;

        let used: HashSet<usize> = columns.iter().copied().chain([id_at]).collect();
        let ignored_columns = header
            .iter()
            .enumerate()
            .filter(|(j, _)| !used.contains(j))
            .map(|(_, h)| h.as_ref().to_owned())
            .collect();

        let mut records = Vec::with_capacity(rows.len());
        let mut ids = HashSet::new();
        for (r, row) in rows.iter().enumerate() {
            let row = row.as_ref();
            let row_number = r + 1;
            if row.len() != header.len() {
                return Err(Error::RowLength {
                    row: row_number,
                    expected: header.len(),
                    found: row.len(),
                });
            }
            let id = row[id_at].as_ref();
            if id.is_empty() {
                return Err(Error::EmptyId {
                    context: format!("data row {row_number}"),
                });
            }
            if !ids.insert(id.to_owned()) {
                return Err(Error::DuplicateId { id: id.to_owned() });
            }
            let mut responses = Vec::with_capacity(columns.len());
            for (k, &j) in columns.iter().enumerate() {
                let cell = row[j].as_ref();
                match coding.decode(cell) {
                    Some(response) => responses.push(response),
                    None => {
                        let padded = cell.trim() != cell && coding.decode(cell.trim()).is_some();
                        let (record, column, value, coding) = (
                            id.to_owned(),
                            indicators[k].clone(),
                            cell.to_owned(),
                            coding.name().to_owned(),
                        );
                        return Err(if padded {
                            Error::PaddedCode {
                                record,
                                column,
                                value,
                                coding,
                            }
                        } else {
                            Error::UnknownCode {
                                record,
                                column,
                                value,
                                coding,
                            }
                        });
                    }
                }
            }
            records.push(VaRecord {
                id: id.to_owned(),
                responses,
            });
        }
        Ok(Decoded {
            records: RecordSet {
                indicators,
                records,
            },
            ignored_columns,
        })
    }

    pub fn indicators(&self) -> &[String] {
        &self.indicators
    }

    pub fn records(&self) -> &[VaRecord] {
        &self.records
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

fn check_indicators(indicators: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    for (position, name) in indicators.iter().enumerate() {
        if name.is_empty() {
            return Err(Error::EmptyIndicator { position });
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(Error::DuplicateIndicator {
                indicator: name.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Response::{Missing, No, Yes};

    #[test]
    fn who2012_codes() {
        let c = Coding::Who2012;
        assert_eq!(c.decode("Y"), Some(Yes));
        assert_eq!(c.decode("y"), Some(Yes));
        assert_eq!(c.decode(""), Some(No));
        assert_eq!(c.decode("."), Some(Missing));
        // Not WHO 2012 codes.
        for cell in ["n", "N", "-", "1", "0", "yes", " Y", "Y "] {
            assert_eq!(c.decode(cell), None, "{cell:?}");
        }
    }

    #[test]
    fn who2016_codes() {
        let c = Coding::Who2016;
        assert_eq!(c.decode("y"), Some(Yes));
        assert_eq!(c.decode("Y"), Some(Yes));
        assert_eq!(c.decode("n"), Some(No));
        assert_eq!(c.decode("N"), Some(No));
        assert_eq!(c.decode("-"), Some(Missing));
        assert_eq!(c.decode("."), Some(Missing));
        // An empty cell is missing in WHO 2016 data, not "no".
        assert_eq!(c.decode(""), Some(Missing));
        for cell in ["1", "0", "DK", " y"] {
            assert_eq!(c.decode(cell), None, "{cell:?}");
        }
    }

    #[test]
    fn encode_then_decode_round_trips() {
        let custom = Coding::Custom(
            CustomCoding::new(
                vec!["1".into(), "Yes".into()],
                vec!["0".into()],
                vec!["99".into(), "DK".into()],
            )
            .unwrap(),
        );
        for coding in [Coding::Who2012, Coding::Who2016, custom] {
            for r in [Yes, No, Missing] {
                assert_eq!(coding.decode(coding.encode(r)), Some(r), "{coding:?} {r:?}");
            }
        }
        assert_eq!(Coding::Who2012.encode(No), "");
        assert_eq!(Coding::Who2016.encode(Missing), "-");
    }

    #[test]
    fn custom_coding_is_checked() {
        assert!(CustomCoding::new(vec![], vec!["0".into()], vec![".".into()]).is_err());
        assert!(CustomCoding::new(vec!["1".into()], vec!["1".into()], vec![".".into()]).is_err());
    }

    #[test]
    fn worked_case_who2016() {
        let header = ["ID", "a", "b", "c", "d", "e"];
        let rows = [vec!["r1", "y", "n", "-", "", "Y"]];
        let d = RecordSet::decode(
            &header,
            &rows,
            "ID",
            &["a", "b", "c", "d", "e"],
            &Coding::Who2016,
        )
        .unwrap();
        assert_eq!(
            d.records.records()[0].responses(),
            &[Yes, No, Missing, Missing, Yes]
        );
        // The same cells are not WHO 2012 data.
        let err = RecordSet::decode(
            &header,
            &rows,
            "ID",
            &["a", "b", "c", "d", "e"],
            &Coding::Who2012,
        )
        .unwrap_err();
        assert_eq!(
            err,
            Error::UnknownCode {
                record: "r1".into(),
                column: "b".into(),
                value: "n".into(),
                coding: "WHO 2012".into()
            }
        );
    }

    #[test]
    fn columns_are_matched_by_name_in_any_order() {
        let a = RecordSet::decode(
            &["id", "s1", "s2", "s3"],
            &[vec!["d1", "Y", "", "."], vec!["d2", "", "Y", "Y"]],
            "id",
            &["s1", "s2", "s3"],
            &Coding::Who2012,
        )
        .unwrap();
        // Columns permuted (with their names), header in another case, an extra column.
        let b = RecordSet::decode(
            &["S3", "extra", "S1", "ID", "S2"],
            &[vec![".", "x", "Y", "d1", ""], vec!["Y", "x", "", "d2", "Y"]],
            "id",
            &["s1", "s2", "s3"],
            &Coding::Who2012,
        )
        .unwrap();
        assert_eq!(a.records, b.records);
        assert_eq!(b.ignored_columns, vec!["extra".to_owned()]);
    }

    #[test]
    fn padded_and_unknown_cells_name_record_and_column() {
        let err = RecordSet::decode(
            &["id", "s1"],
            &[vec!["d1", " y"]],
            "id",
            &["s1"],
            &Coding::Who2016,
        )
        .unwrap_err();
        assert!(
            matches!(err, Error::PaddedCode { ref record, ref column, .. } if record == "d1" && column == "s1")
        );
        let err = RecordSet::decode(
            &["id", "s1"],
            &[vec!["d1", "DK"]],
            "id",
            &["s1"],
            &Coding::Who2016,
        )
        .unwrap_err();
        assert!(matches!(err, Error::UnknownCode { .. }));
    }

    #[test]
    fn structural_errors() {
        let ind = ["s1"];
        let c = Coding::Who2012;
        // Missing indicator column.
        assert_eq!(
            RecordSet::decode(&["id"], &[vec!["d1"]], "id", &ind, &c).unwrap_err(),
            Error::MissingColumn {
                column: "s1".into()
            }
        );
        // Duplicate column, ignoring case.
        assert!(matches!(
            RecordSet::decode(&["id", "s1", "S1"], &[vec!["d1", "", ""]], "id", &ind, &c),
            Err(Error::DuplicateColumn { .. })
        ));
        // Duplicate identifier.
        assert_eq!(
            RecordSet::decode(
                &["id", "s1"],
                &[vec!["d1", ""], vec!["d1", "Y"]],
                "id",
                &ind,
                &c
            )
            .unwrap_err(),
            Error::DuplicateId { id: "d1".into() }
        );
        // Empty identifier, short row.
        assert_eq!(
            RecordSet::decode(&["id", "s1"], &[vec!["", ""]], "id", &ind, &c).unwrap_err(),
            Error::EmptyId {
                context: "data row 1".into()
            }
        );
        assert!(matches!(
            RecordSet::decode(&["id", "s1"], &[vec!["d1"]], "id", &ind, &c),
            Err(Error::RowLength {
                row: 1,
                expected: 2,
                found: 1
            })
        ));
        // Duplicate indicator.
        assert!(matches!(
            RecordSet::decode(&["id", "s1"], &[vec!["d1", ""]], "id", &["s1", "S1"], &c),
            Err(Error::DuplicateIndicator { .. })
        ));
    }

    #[test]
    fn empty_and_all_missing_are_valid() {
        let empty: [Vec<&str>; 0] = [];
        let d = RecordSet::decode(&["id", "s1"], &empty, "id", &["s1"], &Coding::Who2012).unwrap();
        assert!(d.records.is_empty());
        let d = RecordSet::decode(
            &["id", "s1", "s2"],
            &[vec!["d1", "-", ""]],
            "id",
            &["s1", "s2"],
            &Coding::Who2016,
        )
        .unwrap();
        assert_eq!(d.records.records()[0].responses(), &[Missing, Missing]);
    }

    #[test]
    fn records_built_in_code_are_checked() {
        let r1 = VaRecord::new("a", vec![Yes, No]).unwrap();
        let r2 = VaRecord::new("a", vec![No, No]).unwrap();
        assert!(matches!(
            RecordSet::new(vec!["s1".into(), "s2".into()], vec![r1.clone(), r2]),
            Err(Error::DuplicateId { .. })
        ));
        assert!(matches!(
            RecordSet::new(vec!["s1".into()], vec![r1]),
            Err(Error::ResponseCount { .. })
        ));
        assert!(VaRecord::new("", vec![]).is_err());
    }
}
