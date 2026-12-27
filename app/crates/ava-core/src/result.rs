//! The result type every algorithm returns, and its JSON and CSV forms.
//!
//! Concept note: `docs/concepts/core/result-type.md`. The library never opens a file: the
//! CSV writers take any `std::io::Write` the caller supplies, and JSON is returned as a
//! string.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, Write};

use serde::{Deserialize, Serialize};

use crate::cause::{CauseList, INDETERMINATE_CODE};
use crate::csmf::CsmfEstimate;
use crate::error::{Error, Result};
use crate::numeric::exact_sum;
use crate::top::Assignment;
use crate::{PROGRAM_NAME, PROGRAM_VERSION, SUM_TOLERANCE};

/// The version of the serialised result this program writes and reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The SHA-256 digest of the input data, as 64 lower-case hexadecimal digits. It is computed
/// where the input is read (over the exact bytes read), not in this crate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DataChecksum(String);

impl DataChecksum {
    pub fn new(hex: impl Into<String>) -> Result<Self> {
        let hex = hex.into();
        if hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(Self(hex))
        } else {
            Err(Error::InvalidChecksum { value: hex })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DataChecksum {
    type Error = Error;
    fn try_from(s: String) -> Result<Self> {
        Self::new(s)
    }
}

impl From<DataChecksum> for String {
    fn from(c: DataChecksum) -> Self {
        c.0
    }
}

/// How a run was made: enough to say exactly what produced the numbers and to rerun it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RunMetadataRaw")]
pub struct RunMetadata {
    schema_version: u32,
    program: String,
    program_version: String,
    algorithm: String,
    algorithm_version: String,
    data_sha256: DataChecksum,
    seed: Option<u64>,
    settings: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RunMetadataRaw {
    schema_version: u32,
    program: String,
    program_version: String,
    algorithm: String,
    algorithm_version: String,
    data_sha256: DataChecksum,
    seed: Option<u64>,
    settings: BTreeMap<String, String>,
}

impl TryFrom<RunMetadataRaw> for RunMetadata {
    type Error = Error;
    fn try_from(raw: RunMetadataRaw) -> Result<Self> {
        if raw.schema_version != SCHEMA_VERSION {
            return Err(Error::SchemaVersion {
                found: raw.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        for (field, value) in [
            ("program", &raw.program),
            ("program_version", &raw.program_version),
        ] {
            if value.is_empty() {
                return Err(Error::EmptyField {
                    field: field.into(),
                });
            }
        }
        let mut m = RunMetadata::new(
            raw.algorithm,
            raw.algorithm_version,
            raw.data_sha256,
            raw.seed,
        )?;
        // A result read back keeps the program that wrote it.
        m.program = raw.program;
        m.program_version = raw.program_version;
        for (name, value) in raw.settings {
            m = m.with_setting(name, value)?;
        }
        Ok(m)
    }
}

impl RunMetadata {
    /// Metadata for a run of this program. `seed` is `None` for deterministic algorithms.
    pub fn new(
        algorithm: impl Into<String>,
        algorithm_version: impl Into<String>,
        data_sha256: DataChecksum,
        seed: Option<u64>,
    ) -> Result<Self> {
        let algorithm = algorithm.into();
        let algorithm_version = algorithm_version.into();
        for (field, value) in [
            ("algorithm", &algorithm),
            ("algorithm_version", &algorithm_version),
        ] {
            if value.is_empty() {
                return Err(Error::EmptyField {
                    field: field.into(),
                });
            }
        }
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            program: PROGRAM_NAME.into(),
            program_version: PROGRAM_VERSION.into(),
            algorithm,
            algorithm_version,
            data_sha256,
            seed,
            settings: BTreeMap::new(),
        })
    }

    /// Adds a setting that changes results (for example InterVA-5's HIV level).
    pub fn with_setting(
        mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<Self> {
        let name = name.into();
        if name.is_empty() {
            return Err(Error::EmptyField {
                field: "setting name".into(),
            });
        }
        self.settings.insert(name, value.into());
        Ok(self)
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }
    pub fn program(&self) -> &str {
        &self.program
    }
    pub fn program_version(&self) -> &str {
        &self.program_version
    }
    pub fn algorithm(&self) -> &str {
        &self.algorithm
    }
    pub fn algorithm_version(&self) -> &str {
        &self.algorithm_version
    }
    pub fn data_sha256(&self) -> &DataChecksum {
        &self.data_sha256
    }
    pub fn seed(&self) -> Option<u64> {
        self.seed
    }
    pub fn settings(&self) -> &BTreeMap<String, String> {
        &self.settings
    }
}

/// What happened to one record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// The algorithm assigned the record. `probabilities` is its full distribution over the
    /// cause list, when it has one; `assignment` is what it reports.
    Assigned {
        probabilities: Option<Vec<f64>>,
        assignment: Assignment,
    },
    /// The algorithm could not assign the record (for example: no valid age or sex). These
    /// records are not counted in the CSMF.
    NotAssigned { reason: String },
}

/// One record's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordResult {
    pub id: String,
    pub outcome: Outcome,
}

impl RecordResult {
    pub fn assigned(
        id: impl Into<String>,
        probabilities: Option<Vec<f64>>,
        assignment: Assignment,
    ) -> Self {
        Self {
            id: id.into(),
            outcome: Outcome::Assigned {
                probabilities,
                assignment,
            },
        }
    }

    pub fn not_assigned(id: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            outcome: Outcome::NotAssigned {
                reason: reason.into(),
            },
        }
    }

    /// The assignment, if the record was assigned.
    pub fn assignment(&self) -> Option<&Assignment> {
        match &self.outcome {
            Outcome::Assigned { assignment, .. } => Some(assignment),
            Outcome::NotAssigned { .. } => None,
        }
    }

    /// The full probability vector, if the algorithm gave one.
    pub fn probabilities(&self) -> Option<&[f64]> {
        match &self.outcome {
            Outcome::Assigned {
                probabilities: Some(p),
                ..
            } => Some(p),
            _ => None,
        }
    }
}

/// The result of one run of one algorithm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "VaResultRaw")]
pub struct VaResult {
    metadata: RunMetadata,
    causes: CauseList,
    records: Vec<RecordResult>,
    csmf: CsmfEstimate,
}

#[derive(Deserialize)]
struct VaResultRaw {
    metadata: RunMetadata,
    causes: CauseList,
    records: Vec<RecordResult>,
    csmf: CsmfEstimate,
}

impl TryFrom<VaResultRaw> for VaResult {
    type Error = Error;
    fn try_from(raw: VaResultRaw) -> Result<Self> {
        Self::new(raw.metadata, raw.causes, raw.records, raw.csmf)
    }
}

impl VaResult {
    /// Builds a result, checking that every record and the CSMF fit the cause list and that
    /// identifiers are unique. (The CSMF is not recomputed from the records: for InSilicoVA it
    /// is a model parameter, not their mean.)
    pub fn new(
        metadata: RunMetadata,
        causes: CauseList,
        records: Vec<RecordResult>,
        csmf: CsmfEstimate,
    ) -> Result<Self> {
        let n = causes.len();
        let mut ids = HashSet::with_capacity(records.len());
        for r in &records {
            if r.id.is_empty() {
                return Err(Error::EmptyId {
                    context: "result record".into(),
                });
            }
            if !ids.insert(r.id.as_str()) {
                return Err(Error::DuplicateId { id: r.id.clone() });
            }
            if let Outcome::Assigned {
                probabilities,
                assignment,
            } = &r.outcome
            {
                let context = format!("record `{}`", r.id);
                for c in assignment.causes() {
                    if c.cause >= n {
                        return Err(Error::CauseIndex {
                            context,
                            index: c.cause,
                            len: n,
                        });
                    }
                }
                if let Some(p) = probabilities {
                    check_probabilities(&context, p, n)?;
                }
            }
        }
        let fractions = csmf.csmf().fractions().len();
        if fractions != n {
            return Err(Error::Length {
                context: "CSMF".into(),
                expected: n,
                found: fractions,
            });
        }
        Ok(Self {
            metadata,
            causes,
            records,
            csmf,
        })
    }

    pub fn metadata(&self) -> &RunMetadata {
        &self.metadata
    }
    pub fn causes(&self) -> &CauseList {
        &self.causes
    }
    pub fn records(&self) -> &[RecordResult] {
        &self.records
    }
    pub fn csmf(&self) -> &CsmfEstimate {
        &self.csmf
    }

    /// The result as one JSON object (numbers in shortest round-trip form).
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| Error::Json {
            reason: e.to_string(),
        })
    }

    /// Reads a result written by [`VaResult::to_json`], checking every invariant again.
    pub fn from_json(json: &str) -> Result<Self> {
        serde_json::from_str(json).map_err(|e| Error::Json {
            reason: e.to_string(),
        })
    }

    /// Writes the assignments table: `id, cause1, likelihood1, …, causeK, likelihoodK,
    /// indeterminate, status, reason`, one row per record in input order. K is the most
    /// causes any record reports.
    pub fn write_assignments_csv<W: Write>(&self, w: &mut W) -> io::Result<()> {
        let k = self
            .records
            .iter()
            .filter_map(|r| r.assignment())
            .map(|a| a.causes().len())
            .max()
            .unwrap_or(0);
        let mut header = vec!["id".to_owned()];
        for j in 1..=k {
            header.push(format!("cause{j}"));
            header.push(format!("likelihood{j}"));
        }
        header.extend(["indeterminate", "status", "reason"].map(String::from));
        write_row(w, &header)?;
        for r in &self.records {
            let mut row = vec![r.id.clone()];
            match &r.outcome {
                Outcome::Assigned { assignment, .. } => {
                    for j in 0..k {
                        match assignment.causes().get(j) {
                            Some(c) => {
                                row.push(self.code(c.cause));
                                row.push(number(c.likelihood));
                            }
                            None => row.extend([String::new(), String::new()]),
                        }
                    }
                    row.push(number(assignment.indeterminate_share()));
                    row.extend(["assigned".to_owned(), String::new()]);
                }
                Outcome::NotAssigned { reason } => {
                    row.extend(std::iter::repeat_n(String::new(), 2 * k + 1));
                    row.extend(["not_assigned".to_owned(), reason.clone()]);
                }
            }
            write_row(w, &row)?;
        }
        Ok(())
    }

    /// Writes the probabilities table: `id` then one column per cause code. Records without
    /// a probability vector have empty cells.
    pub fn write_probabilities_csv<W: Write>(&self, w: &mut W) -> io::Result<()> {
        let mut header = vec!["id".to_owned()];
        header.extend(self.causes.iter().map(|c| c.code.clone()));
        write_row(w, &header)?;
        for r in &self.records {
            let mut row = vec![r.id.clone()];
            match r.probabilities() {
                Some(p) => row.extend(p.iter().map(|&x| number(x))),
                None => row.extend(std::iter::repeat_n(String::new(), self.causes.len())),
            }
            write_row(w, &row)?;
        }
        Ok(())
    }

    /// Writes the CSMF table: `cause, label, csmf`, plus `sd, median, lower, upper, level`
    /// when there is a posterior summary. The last row is always the indeterminate share
    /// (cause code `indeterminate`), 0 when there is none.
    pub fn write_csmf_csv<W: Write>(&self, w: &mut W) -> io::Result<()> {
        let summary = self.csmf.summary();
        let mut header: Vec<String> = ["cause", "label", "csmf"].map(String::from).to_vec();
        if summary.is_some() {
            header.extend(["sd", "median", "lower", "upper", "level"].map(String::from));
        }
        write_row(w, &header)?;
        let point = self.csmf.csmf();
        for (k, cause) in self.causes.iter().enumerate() {
            let mut row = vec![
                cause.code.clone(),
                cause.label.clone(),
                number(point.fractions()[k]),
            ];
            if let Some(s) = summary {
                row.extend([
                    number(s.sd()[k]),
                    number(s.median()[k]),
                    number(s.lower()[k]),
                    number(s.upper()[k]),
                    number(s.level()),
                ]);
            }
            write_row(w, &row)?;
        }
        let mut row = vec![
            INDETERMINATE_CODE.to_owned(),
            "Indeterminate".to_owned(),
            number(point.indeterminate()),
        ];
        if summary.is_some() {
            row.extend(std::iter::repeat_n(String::new(), 5));
        }
        write_row(w, &row)
    }

    /// Writes the metadata table: `field, value`. Settings appear as `setting.<name>`.
    pub fn write_metadata_csv<W: Write>(&self, w: &mut W) -> io::Result<()> {
        let m = &self.metadata;
        write_row(w, &["field", "value"])?;
        let rows = [
            ("schema_version", m.schema_version.to_string()),
            ("program", m.program.clone()),
            ("program_version", m.program_version.clone()),
            ("algorithm", m.algorithm.clone()),
            ("algorithm_version", m.algorithm_version.clone()),
            ("data_sha256", m.data_sha256.as_str().to_owned()),
            ("seed", m.seed.map(|s| s.to_string()).unwrap_or_default()),
        ];
        for (field, value) in rows {
            write_row(w, &[field.to_owned(), value])?;
        }
        for (name, value) in &m.settings {
            write_row(w, &[format!("setting.{name}"), value.clone()])?;
        }
        Ok(())
    }

    fn code(&self, index: usize) -> String {
        // The constructor checked every index against the cause list.
        self.causes
            .get(index)
            .map(|c| c.code.clone())
            .unwrap_or_default()
    }
}

fn check_probabilities(context: &str, p: &[f64], n: usize) -> Result<()> {
    if p.len() != n {
        return Err(Error::Length {
            context: format!("{context} probabilities"),
            expected: n,
            found: p.len(),
        });
    }
    for &v in p {
        if !(v.is_finite() && (0.0..=1.0).contains(&v)) {
            return Err(Error::OutOfRange {
                context: format!("{context} probabilities"),
                value: v,
                min: 0.0,
                max: 1.0,
            });
        }
    }
    let total = exact_sum(p.iter().copied());
    if (total - 1.0).abs() > SUM_TOLERANCE {
        return Err(Error::NotNormalised {
            context: format!("{context} probabilities"),
            sum: total,
        });
    }
    Ok(())
}

/// Shortest decimal that reads back to the same `f64` (Rust's `Display` for `f64`).
fn number(x: f64) -> String {
    format!("{x}")
}

/// One CSV row (RFC 4180): fields quoted only when they contain a comma, a double quote, CR
/// or LF; quotes inside are doubled; rows end with CRLF.
fn write_row<W: Write, S: AsRef<str>>(w: &mut W, fields: &[S]) -> io::Result<()> {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            w.write_all(b",")?;
        }
        let f = field.as_ref();
        if f.contains([',', '"', '\r', '\n']) {
            w.write_all(b"\"")?;
            w.write_all(f.replace('"', "\"\"").as_bytes())?;
            w.write_all(b"\"")?;
        } else {
            w.write_all(f.as_bytes())?;
        }
    }
    w.write_all(b"\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cause::Cause;
    use crate::csmf::Csmf;
    use crate::top::ReportedCause;

    fn checksum() -> DataChecksum {
        DataChecksum::new("0".repeat(63) + "a").unwrap()
    }

    fn worked_result() -> VaResult {
        let causes = CauseList::new(vec![
            Cause::new("A", "Cause A"),
            Cause::new("B", "Cause \"B\", the second"),
            Cause::new("C", "Cause C"),
        ])
        .unwrap();
        let rc = |cause, likelihood| ReportedCause { cause, likelihood };
        let a1 = Assignment::new(vec![rc(0, 0.6), rc(1, 0.3)], 0.1).unwrap();
        let records = vec![
            RecordResult::assigned("r1", Some(vec![0.6, 0.3, 0.1]), a1.clone()),
            RecordResult::not_assigned("r2", "no symptoms"),
        ];
        let csmf = CsmfEstimate::point(Csmf::from_assignments(3, [&a1]).unwrap());
        let metadata = RunMetadata::new("InterVA5", "5.1", checksum(), None)
            .unwrap()
            .with_setting("HIV", "h")
            .unwrap();
        VaResult::new(metadata, causes, records, csmf).unwrap()
    }

    fn csv<F: Fn(&VaResult, &mut Vec<u8>) -> io::Result<()>>(r: &VaResult, f: F) -> String {
        let mut buf = Vec::new();
        f(r, &mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn assignments_csv_worked_case() {
        let r = worked_result();
        let text = csv(&r, |r, w| r.write_assignments_csv(w));
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(
            lines[0],
            "id,cause1,likelihood1,cause2,likelihood2,indeterminate,status,reason"
        );
        assert_eq!(lines[1], "r1,A,0.6,B,0.3,0.1,assigned,");
        assert_eq!(lines[2], "r2,,,,,,not_assigned,no symptoms");
        assert_eq!(lines.len(), 4); // header, two rows, and the empty string after the last CRLF
    }

    #[test]
    fn csmf_and_probabilities_csv() {
        let r = worked_result();
        let text = csv(&r, |r, w| r.write_csmf_csv(w));
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(lines[0], "cause,label,csmf");
        assert_eq!(lines[2], "B,\"Cause \"\"B\"\", the second\",0.3");
        assert_eq!(lines[4], "indeterminate,Indeterminate,0.1");
        let text = csv(&r, |r, w| r.write_probabilities_csv(w));
        assert_eq!(text, "id,A,B,C\r\nr1,0.6,0.3,0.1\r\nr2,,,\r\n");
        let text = csv(&r, |r, w| r.write_metadata_csv(w));
        assert!(text.contains("algorithm,InterVA5\r\n"));
        assert!(text.contains("seed,\r\n"));
        assert!(text.contains("setting.HIV,h\r\n"));
        assert!(text.contains(&format!("program_version,{PROGRAM_VERSION}\r\n")));
    }

    #[test]
    fn json_round_trip_is_exact() {
        let r = worked_result();
        let back = VaResult::from_json(&r.to_json().unwrap()).unwrap();
        assert_eq!(back, r);
        // With a posterior summary and awkward numbers.
        let draws = [
            [0.1 + 0.2, 1.0 - (0.1 + 0.2)],
            [1.0 / 3.0, 2.0 / 3.0],
            [0.7, 0.3],
        ];
        let causes = CauseList::from_codes(&["x", "y"]).unwrap();
        let metadata = RunMetadata::new("InSilicoVA", "1.4.2", checksum(), Some(42)).unwrap();
        let r = VaResult::new(
            metadata,
            causes,
            vec![RecordResult::assigned(
                "d",
                Some(vec![1.0 / 3.0, 2.0 / 3.0]),
                Assignment::single(1),
            )],
            CsmfEstimate::from_draws(&draws, 0.95).unwrap(),
        )
        .unwrap();
        let back = VaResult::from_json(&r.to_json().unwrap()).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn json_is_validated_on_reading() {
        let json = worked_result().to_json().unwrap();
        // Changing one probability breaks its row's sum to 1.
        let bad = json.replacen("0.6,", "0.05,", 1);
        assert!(VaResult::from_json(&bad).is_err());
        let bad = json.replace("\"schema_version\": 1", "\"schema_version\": 2");
        assert!(matches!(VaResult::from_json(&bad), Err(Error::Json { .. })));
        assert!(VaResult::from_json("{}").is_err());
    }

    #[test]
    fn construction_checks() {
        let r = worked_result();
        let a = Assignment::single(0);
        let dup = vec![
            RecordResult::assigned("x", None, a.clone()),
            RecordResult::assigned("x", None, a.clone()),
        ];
        assert!(matches!(
            VaResult::new(r.metadata.clone(), r.causes.clone(), dup, r.csmf.clone()),
            Err(Error::DuplicateId { .. })
        ));
        let out_of_list = vec![RecordResult::assigned("x", None, Assignment::single(7))];
        assert!(matches!(
            VaResult::new(
                r.metadata.clone(),
                r.causes.clone(),
                out_of_list,
                r.csmf.clone()
            ),
            Err(Error::CauseIndex { .. })
        ));
        let bad_probs = vec![RecordResult::assigned("x", Some(vec![0.5, 0.5]), a.clone())];
        assert!(matches!(
            VaResult::new(
                r.metadata.clone(),
                r.causes.clone(),
                bad_probs,
                r.csmf.clone()
            ),
            Err(Error::Length { .. })
        ));
        let not_normalised = vec![RecordResult::assigned("x", Some(vec![0.5, 0.4, 0.0]), a)];
        assert!(matches!(
            VaResult::new(
                r.metadata.clone(),
                r.causes.clone(),
                not_normalised,
                r.csmf.clone()
            ),
            Err(Error::NotNormalised { .. })
        ));
        let short_csmf = CsmfEstimate::point(Csmf::new(vec![0.5, 0.5], 0.0).unwrap());
        assert!(VaResult::new(r.metadata.clone(), r.causes.clone(), vec![], short_csmf).is_err());
    }

    #[test]
    fn checksum_and_metadata_checks() {
        assert!(DataChecksum::new("abc").is_err());
        assert!(DataChecksum::new("A".repeat(64)).is_err()); // upper case
        assert!(DataChecksum::new("f".repeat(64)).is_ok());
        assert!(RunMetadata::new("", "1", checksum(), None).is_err());
        let m = RunMetadata::new("NBC", "1.2", checksum(), None).unwrap();
        assert_eq!(m.program(), PROGRAM_NAME);
        assert_eq!(m.schema_version(), SCHEMA_VERSION);
        assert!(m.with_setting("", "x").is_err());
    }
}
