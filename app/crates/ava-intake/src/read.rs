//! Reading: any CSV-like text, or an Excel workbook, becomes a table of text.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use calamine::{Data, Reader, SheetVisible, Sheets, Xlsx, XlsxError};
use csv::StringRecord;
use sha2::{Digest, Sha256};

use crate::instrument;
use crate::names::{field_inside, field_of};

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("AVA could not open the file: {}.", in_words(.0))]
    Open(#[from] std::io::Error),
    /// A kind of file AVA does not read, with what to do about it.
    #[error("{0}")]
    Kind(&'static str),
    #[error("The file is empty.")]
    Empty,
    #[error("AVA could not read the file as a table: {0}")]
    Table(#[from] csv::Error),
    #[error("AVA could not read the Excel file: {0}")]
    Excel(#[from] calamine::Error),
    #[error(
        "This is a zip file. Please take the data file out of it (usually by double-clicking the zip) and open that."
    )]
    Zip,
    #[error(
        "This workbook is damaged, so its answers cannot be trusted. Get the file again from where it came from, or open it in Excel, look at it closely and save a new copy."
    )]
    Damaged,
    #[error("This does not look like a data file. AVA reads CSV files and Excel workbooks.")]
    NotData,
}

/// Why a file could not be read or written, without the system's own codes.
pub fn in_words(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    let known = match e.kind() {
        K::NotFound => "there is no such file or folder",
        K::PermissionDenied => {
            "this computer does not allow it, or another program has the file open"
        }
        K::StorageFull | K::QuotaExceeded => "the disk is full",
        K::ReadOnlyFilesystem => "the disk can only be read",
        K::InvalidFilename => {
            "its name is too long, or has a letter this computer does not allow in a name"
        }
        K::IsADirectory => "this is a folder, not a file",
        K::ResourceBusy | K::ExecutableFileBusy => "another program has the file open",
        _ => return e.to_string(),
    };
    known.to_owned()
}

/// A CSV text that Excel opens as it is meant. Every CSV file AVA writes goes through this.
///
/// Excel reads accented letters rightly only after a mark at the start of the file, and it takes a
/// file whose first letters are a bare `ID` for one of another kind (SYLK), and warns or refuses. A
/// file with neither stays as it is. Other programs read both forms.
pub fn for_excel(mut csv: Vec<u8>) -> Vec<u8> {
    if csv.starts_with(b"ID") {
        let end = csv.iter().position(|b| matches!(b, b',' | b'\r' | b'\n'));
        csv.insert(end.unwrap_or(csv.len()), b'"');
        csv.insert(0, b'"');
    }
    if !csv.is_ascii() {
        csv.splice(0..0, *b"\xEF\xBB\xBF");
    }
    csv
}

/// Another sheet of the workbook that holds something.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OtherSheet {
    pub name: String,
    pub rows: usize,
    /// Its columns look like a questionnaire's.
    pub interviews: bool,
    pub hidden: bool,
}

/// The columns AVA adds in front of the user's own when it saves a file with its notes: three about
/// the interview, then three for each method that was run.
pub const OUR_COLUMNS: [&str; 9] = [
    "ava_id",
    "ava_status",
    "ava_note",
    "ava_interva5_cause",
    "ava_interva5_probability",
    "ava_interva5_causes",
    "ava_insilicova_cause",
    "ava_insilicova_probability",
    "ava_insilicova_causes",
];

/// A data file as the user gave it: every value is text.
#[derive(Debug, Default)]
pub struct Sheet {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<StringRecord>,
    /// The number Excel shows beside each row of the user's file: the column names are usually in
    /// row 1, so the first interview is in row 2.
    pub numbers: Vec<usize>,
    /// What reading had to work out or leave aside, in plain words.
    pub notes: Vec<String>,
    /// Rows (from 0) whose number of cells differs from the header's.
    pub uneven: Vec<usize>,
    /// The workbook's sheet that was read, if it has more than one with anything in it.
    pub part: Option<String>,
    pub others: Vec<OtherSheet>,
    /// Some rows of the workbook are hidden.
    pub hidden_rows: bool,
    /// The numbers of the rows with a formula whose result the workbook does not hold.
    pub unworked: Vec<usize>,
    /// The SHA-256 of the file as it was, in small hexadecimal letters.
    pub sha256: String,
}

impl Sheet {
    pub fn cell(&self, row: usize, column: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|r| r.get(column))
            .unwrap_or_default()
    }

    /// The first few of these rows, by number.
    pub fn rows_named(&self, rows: &[usize]) -> Vec<String> {
        let first = rows.iter().take(8);
        first.map(|&r| format!("row {}", self.number(r))).collect()
    }

    /// The row's number in the user's file, as Excel shows it.
    pub fn number(&self, row: usize) -> usize {
        self.numbers.get(row).copied().unwrap_or(row + 2)
    }

    /// The table as CSV text.
    pub fn to_csv(&self) -> Vec<u8> {
        let mut w = csv::WriterBuilder::new()
            .flexible(true)
            .from_writer(Vec::new());
        // Writing to memory cannot fail.
        let _ = w.write_record(&self.headers);
        for r in &self.rows {
            let _ = w.write_record(r);
        }
        for_excel(w.into_inner().unwrap_or_default())
    }

    /// The same table with some cells changed, by row and column. Its checksum is that of
    /// [`Self::to_csv`], so a copy the user saves has the checksum the results name.
    pub fn edited(&self, edits: &BTreeMap<(usize, usize), String>) -> Self {
        let mut rows = self.rows.clone();
        for ((r, c), value) in edits {
            let old = &rows[*r];
            let cell = |k: usize| {
                if k == *c {
                    value
                } else {
                    old.get(k).unwrap_or("")
                }
            };
            rows[*r] = (0..old.len().max(c + 1)).map(cell).collect();
        }
        let mut new = Self {
            name: self.name.clone(),
            headers: self.headers.clone(),
            uneven: (0..rows.len())
                .filter(|&r| rows[r].len() != self.headers.len())
                .collect(),
            rows,
            numbers: self.numbers.clone(),
            notes: self.notes.clone(),
            part: self.part.clone(),
            others: self.others.clone(),
            hidden_rows: self.hidden_rows,
            unworked: self.unworked.clone(),
            sha256: String::new(),
        };
        new.sha256 = checksum(&new.to_csv());
        new
    }
}

fn checksum(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn read(path: &Path) -> Result<Sheet, ReadError> {
    read_part(path, None)
}

/// Reads one sheet of a workbook, by name; without a name, the one that looks most like
/// interviews.
pub fn read_part(path: &Path, part: Option<&str>) -> Result<Sheet, ReadError> {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    of_bytes(&name, &std::fs::read(path)?, part)
}

pub fn read_bytes(name: &str, bytes: &[u8]) -> Result<Sheet, ReadError> {
    of_bytes(name, bytes, None)
}

fn of_bytes(name: &str, bytes: &[u8], part: Option<&str>) -> Result<Sheet, ReadError> {
    if let Some(why) = foreign(bytes) {
        return Err(ReadError::Kind(why));
    }
    let mut notes = Vec::new();
    let mut book = Book::default();
    let is_excel = bytes.starts_with(b"\xD0\xCF\x11\xE0")
        || (bytes.starts_with(b"PK") && contains(bytes, b"xl/workbook"));
    let table = if is_excel {
        excel(bytes, part, &mut book)?
    } else if bytes.starts_with(b"PK") {
        return Err(ReadError::Zip);
    } else {
        let text = decode(bytes, &mut notes)?;
        split(&text, &mut notes)?
    };
    let table = unpack(table, &mut notes)?;
    let mut sheet = assemble(name, table, notes)?;
    sheet.sha256 = checksum(bytes);
    (sheet.part, sheet.others, sheet.unworked) = (book.part, book.others, book.unworked);
    sheet.hidden_rows = book.hidden_rows;
    Ok(sheet)
}

const SPSS: &str = "This is an SPSS file. Open it in SPSS, save the data as an Excel workbook (.xlsx) or as CSV, and open that.";
const STATA: &str = "This is a Stata file. Open it in Stata, export the data as an Excel workbook (.xlsx) or as CSV, and open that.";
const JSON: &str =
    "This is a JSON file. Export the data again as CSV or as an Excel workbook, and open that.";
const PACKED: &str =
    "This is a compressed file. Please take the data file out of it, and open that.";

/// Files that look like data and are not, and what to do with them.
fn foreign(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"PK") {
        let start = &bytes[..bytes.len().min(4096)];
        if contains(start, b"opendocument.spreadsheet") {
            return Some(
                "This is an OpenDocument spreadsheet. Open it in your spreadsheet program, save it as an Excel workbook (.xlsx) or as CSV, and open that.",
            );
        }
        if contains(start, b"opendocument") || contains(bytes, b"word/document") {
            return Some(
                "This is a text document, not a table. AVA reads CSV files and Excel workbooks.",
            );
        }
    }
    if bytes.starts_with(b"\xD0\xCF\x11\xE0") {
        let name: Vec<u8> = "EncryptedPackage".bytes().flat_map(|b| [b, 0]).collect();
        if contains(bytes, &name) {
            return Some(
                "This workbook is protected with a password. Open it in Excel, save a copy without the password, and open that.",
            );
        }
    }
    let saved_by: [(&[u8], &str); 13] = [
        (b"[{", JSON),
        (b"{\"", JSON),
        (b"$FL", SPSS),
        (b"<stata_dta>", STATA),
        // Older versions of Stata: the version's number, the order of bytes, and two marks.
        (b"\x71\x02\x01\0", STATA),
        (b"\x71\x01\x01\0", STATA),
        (b"\x72\x02\x01\0", STATA),
        (b"\x72\x01\x01\0", STATA),
        (b"\x73\x02\x01\0", STATA),
        (b"\x1F\x8B", PACKED),
        (b"7z\xBC\xAF\x27\x1C", PACKED),
        (b"Rar!\x1A\x07", PACKED),
        (
            b"%PDF",
            "This is a PDF document, not a table. AVA reads CSV files and Excel workbooks.",
        ),
    ];
    if let Some((_, why)) = saved_by.iter().find(|(mark, _)| bytes.starts_with(mark)) {
        return Some(why);
    }
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_lowercase();
    let start = start.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let marks = ["<!doctype", "<html", "<table", "<?xml", "<meta", "<head"];
    marks.iter().any(|m| start.starts_with(m)).then_some(
        "This is a web page or an XML file, whatever its name says. Open it in Excel, save it as an Excel workbook (.xlsx) or as CSV, and open that.",
    )
}

/// What there is to say of a workbook besides its table.
#[derive(Default)]
struct Book {
    part: Option<String>,
    others: Vec<OtherSheet>,
    unworked: Vec<usize>,
    hidden_rows: bool,
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

fn decode<'a>(bytes: &'a [u8], notes: &mut Vec<String>) -> Result<Cow<'a, str>, ReadError> {
    if let Some((encoding, mark)) = encoding_rs::Encoding::for_bom(bytes) {
        if encoding != encoding_rs::UTF_8 {
            notes.push(format!("The text is in {}.", encoding.name()));
        }
        return Ok(encoding.decode_without_bom_handling(&bytes[mark..]).0);
    }
    if let Some(encoding) = wide(bytes) {
        notes.push(format!("The text is in {}.", encoding.name()));
        return Ok(encoding.decode_without_bom_handling(bytes).0);
    }
    // A failing disk or program can leave a few empty bytes. Many of them, or other bytes that no
    // text has, are no text at all.
    let empty = bytes.iter().filter(|b| **b == 0).count();
    let other = |b: &u8| matches!(b, 1..=8 | 14..=31);
    if empty > 100 || empty * 100 > bytes.len() || empty > 0 && bytes.iter().any(other) {
        return Err(ReadError::NotData);
    }
    let clean: Cow<'a, [u8]> = match empty {
        0 => Cow::Borrowed(bytes),
        _ => {
            notes.push(format!(
                "The file held {empty} empty {} that no text has. AVA left them out; the file may be damaged.",
                if empty == 1 { "character" } else { "characters" }
            ));
            Cow::Owned(bytes.iter().copied().filter(|b| *b != 0).collect())
        }
    };
    let clean = match clean {
        Cow::Borrowed(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => return Ok(Cow::Borrowed(text)),
            Err(_) => Cow::Borrowed(bytes),
        },
        Cow::Owned(bytes) => match String::from_utf8(bytes) {
            Ok(text) => return Ok(Cow::Owned(text)),
            Err(e) => Cow::Owned(e.into_bytes()),
        },
    };
    notes.push(
        "The text is not in the usual encoding (UTF-8). AVA read it as Windows Western European, so some accented letters in names or narratives may look wrong. Coded answers are not affected."
            .to_owned(),
    );
    let text = encoding_rs::WINDOWS_1252.decode(&clean).0;
    Ok(Cow::Owned(text.into_owned()))
}

/// UTF-16 without its mark: of each two bytes one is empty, always the same one.
fn wide(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let start = &bytes[..bytes.len().min(4096) & !1];
    let empty = |at: usize| {
        let of = start.iter().skip(at).step_by(2).filter(|b| **b == 0);
        of.count() * 20
    };
    let (pairs, first, second) = (start.len() / 2, empty(0), empty(1));
    if pairs < 4 {
        None
    } else if second > pairs * 16 && first < pairs {
        Some(encoding_rs::UTF_16LE)
    } else if first > pairs * 16 && second < pairs {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// A table's rows, each with its number.
type Table = Vec<(usize, StringRecord)>;

fn records(text: &str, separator: u8) -> Result<Vec<StringRecord>, csv::Error> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(separator)
        .from_reader(text.as_bytes())
        .records()
        .collect()
}

/// Splits the text at the separator that gives the most columns that agree between rows.
fn split(text: &str, notes: &mut Vec<String>) -> Result<Table, ReadError> {
    // Excel writes a first line such as "sep=;" in some countries.
    let (told, text) = match text.split_once('\n') {
        Some((first, rest)) => match first.trim_end_matches('\r').trim_matches('"').as_bytes() {
            [b's', b'e', b'p', b'=', mark] => (Some(*mark), rest),
            _ => (None, text),
        },
        _ => (None, text),
    };
    let sample: String = text.split_inclusive('\n').take(60).collect();
    let width = |separator: u8| -> usize {
        let Ok(rows) = records(&sample, separator) else {
            return 0;
        };
        let mut widths: Vec<usize> = rows.iter().map(StringRecord::len).collect();
        widths.sort_unstable();
        widths.get(widths.len() / 2).copied().unwrap_or(0)
    };
    let separator = told.unwrap_or_else(|| {
        // The first of equals wins, so a one-column file stays comma-separated.
        b",;\t|"
            .iter()
            .copied()
            .rev()
            .max_by_key(|&s| width(s))
            .unwrap_or(b',')
    });
    match separator {
        b';' => notes.push("The columns are separated by semicolons.".to_owned()),
        b'\t' => notes.push("The columns are separated by tabs.".to_owned()),
        b'|' => notes.push("The columns are separated by vertical bars.".to_owned()),
        _ => {}
    }
    // Lines with nothing in them are not in the records, but Excel counts them.
    let mut number = 0;
    let rows = records(text, separator)?.into_iter().map(|r| {
        let at = r.position().map_or(0, |p| p.byte() as usize);
        let empty = text[at..].bytes().take_while(|b| b"\r\n".contains(b));
        // A record starts between the two marks that end the line before it in Windows files.
        let within = at > 0 && text.as_bytes()[at - 1..].starts_with(b"\r\n");
        number += 1 + empty.filter(|b| *b == b'\n').count() - usize::from(within);
        (number, r)
    });
    Ok(rows.collect())
}

/// A CSV file opened in Excel where another separator is usual comes out with every row in its
/// first cell. This splits the rows again.
fn unpack(table: Table, notes: &mut Vec<String>) -> Result<Table, ReadError> {
    let filled = |r: &StringRecord| r.iter().filter(|c| !c.trim().is_empty()).count();
    let Some(head) = table.iter().map(|r| &r.1).find(|r| filled(r) > 0) else {
        return Ok(table);
    };
    let first = head.get(0).unwrap_or("");
    let count = |mark: char| first.matches(mark).count();
    let marks = [(',', "commas"), (';', "semicolons"), ('\t', "tabs")];
    let Some((mark, called)) = marks.into_iter().rev().max_by_key(|m| count(m.0)) else {
        return Ok(table);
    };
    if filled(head) > 2 || count(mark) < 10 {
        return Ok(table);
    }
    // What stood behind the other separator went into the next cells.
    let other = if mark == ',' { ";" } else { "," };
    let lines: Vec<String> = table
        .iter()
        .map(|(_, r)| {
            let cells: Vec<&str> = r.iter().collect();
            let line = cells.join(other);
            line.trim_end_matches(other).to_owned()
        })
        .collect();
    let rows = records(&lines.join("\n"), mark as u8)?;
    notes.push(format!(
        "Every row stood in one cell. AVA split the rows at the {called}."
    ));
    let number = |k: usize| table.get(k).map_or(k + 1, |r| r.0);
    Ok(rows
        .into_iter()
        .enumerate()
        .map(|(k, r)| (number(k), r))
        .collect())
}

/// Reads the parts of a workbook only to find a hidden row in them.
#[derive(Default)]
struct HiddenRows {
    /// How much of `<row ` has just gone by.
    at: usize,
    /// The rest of that tag.
    tag: Vec<u8>,
    found: bool,
}

impl std::io::Write for HiddenRows {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        const ROW: &[u8] = b"<row ";
        for &b in bytes {
            if self.found {
                break;
            } else if self.at < ROW.len() {
                self.at = match b {
                    b if b == ROW[self.at] => self.at + 1,
                    b'<' => 1,
                    _ => 0,
                };
            } else if b == b'>' {
                self.found = contains(&self.tag, b" hidden=\"1\"")
                    || contains(&self.tag, b" hidden=\"true\"");
                self.tag.clear();
                self.at = 0;
            } else {
                if self.tag.is_empty() {
                    self.tag.push(b' ');
                }
                self.tag.push(b);
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Whether every part of the workbook is as it was written, and if so whether it has hidden rows.
/// Each part carries a checksum, which the reader of the cells does not look at.
fn whole(bytes: &[u8]) -> Option<bool> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut hidden = false;
    for k in 0..zip.len() {
        let mut part = zip.by_index(k).ok()?;
        // Reading to the end compares the checksum.
        if part.name().is_ok_and(|n| n.starts_with("xl/worksheets/")) {
            let mut rows = HiddenRows::default();
            std::io::copy(&mut part, &mut rows).ok()?;
            hidden |= rows.found;
        } else {
            std::io::copy(&mut part, &mut std::io::sink()).ok()?;
        }
    }
    Some(hidden)
}

/// One sheet's rows, and the rows where a formula was never worked out.
type Cells = (Table, Vec<usize>);

fn excel(bytes: &[u8], part: Option<&str>, say: &mut Book) -> Result<Table, ReadError> {
    if bytes.starts_with(b"PK") {
        say.hidden_rows = whole(bytes).ok_or(ReadError::Damaged)?;
    }
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))?;
    let sheets: Vec<(String, bool)> = book
        .sheets_metadata()
        .iter()
        .map(|s| (s.name.clone(), s.visible != SheetVisible::Visible))
        .collect();
    let mut found: Vec<(usize, OtherSheet, Cells)> = Vec::new();
    let mut damaged = false;
    for (name, hidden) in sheets {
        let cells = match &mut book {
            Sheets::Xlsx(book) => cells_of(book, &name),
            _ => range_of(&mut book, &name),
        };
        // A chart has no cells.
        let cells = match cells {
            Ok(cells) => cells,
            Err(calamine::Error::Xlsx(XlsxError::Xml(_) | XlsxError::XmlEof(_))) => {
                damaged = true;
                continue;
            }
            Err(_) => continue,
        };
        if cells.0.is_empty() {
            continue;
        }
        let known = cells.0.iter().take(20).map(|r| most_names(&r.1)).max();
        let known = known.unwrap_or(0);
        let rows = cells.0.len();
        let about = OtherSheet {
            name,
            rows,
            interviews: known >= 10,
            hidden,
        };
        found.push((known * 1_000_000 + rows.min(999_999), about, cells));
    }
    let at = match part {
        Some(name) => found.iter().position(|f| f.1.name == name),
        // The first of equals.
        None => (0..found.len()).rev().max_by_key(|&k| found[k].0),
    };
    let none = if damaged {
        ReadError::Damaged
    } else {
        ReadError::Empty
    };
    let (_, about, (rows, unworked)) = found.remove(at.ok_or(none)?);
    say.unworked = unworked;
    if !found.is_empty() {
        say.part = Some(about.name);
        say.others = found.into_iter().map(|f| f.1).collect();
    }
    Ok(rows)
}

/// A sheet of the usual kind of workbook, cell by cell. One cell far below or beside the others
/// takes no more room than it needs.
fn cells_of<R: Read + Seek>(book: &mut Xlsx<R>, name: &str) -> Result<Cells, calamine::Error> {
    let mut reader = book.worksheet_cells_reader(name)?;
    let mut all: BTreeMap<u32, Vec<(u32, String)>> = BTreeMap::new();
    let mut unworked = Vec::new();
    while let Some(cell) = reader.next_cell_with_formula()? {
        let value = Data::from(cell.value);
        let (row, column) = cell.pos;
        if value != Data::Empty {
            let row = all.entry(row).or_default();
            row.push((column, excel_cell(&value)));
        } else if cell.formula.is_some_and(|f| !f.is_empty()) {
            unworked.push(row as usize + 1);
        }
    }
    unworked.sort_unstable();
    unworked.dedup();
    let filled = |row: &&(u32, String)| !row.1.trim().is_empty();
    let of = |row: &Vec<(u32, String)>| row.iter().filter(filled).map(|c| c.0).max();
    let first = all.values().flatten().map(|c| c.0).min().unwrap_or(0);
    let mut widths: Vec<usize> = all
        .values()
        .filter_map(of)
        .map(|last| (last - first) as usize + 1)
        .collect();
    widths.sort_unstable();
    let mut width = widths.last().copied().unwrap_or(1);
    if width * widths.len() > MOST {
        // Something stands far out on the right. Its row stays longer than the others.
        width = widths[widths.len() / 2];
    }
    let mut rows = Vec::with_capacity(all.len());
    for (row, mut cells) in all {
        cells.sort_by_key(|c| c.0);
        let last = cells.iter().filter(filled).map(|c| c.0).max();
        let last = last.map_or(0, |l| (l - first) as usize + 1);
        let mut record = StringRecord::new();
        for (column, text) in cells {
            let at = (column - first) as usize;
            // Only blank cells stand beyond the last one that is filled.
            if at >= width.max(last) {
                break;
            }
            while record.len() < at {
                record.push_field("");
            }
            record.push_field(&text);
        }
        while record.len() < width {
            record.push_field("");
        }
        rows.push((row as usize + 1, record));
    }
    Ok((rows, unworked))
}

/// The most cells for which every row is as wide as the widest.
const MOST: usize = 100_000_000;

/// A sheet of one of the older kinds of workbook.
fn range_of<R: Read + Seek + Clone>(
    book: &mut Sheets<R>,
    name: &str,
) -> Result<Cells, calamine::Error> {
    let range = book.worksheet_range(name)?;
    let first = range.start().map_or(0, |s| s.0 as usize);
    let rows: Table = (first + 1..)
        .zip(range.rows())
        .map(|(n, r)| (n, r.iter().map(excel_cell).collect()))
        .collect();
    // A formula whose result was never worked out reads as an empty cell.
    let mut unworked = Vec::new();
    if let Ok(formulas) = book.worksheet_formula(name)
        && let Some((top, left)) = formulas.start()
    {
        for (r, c, _) in formulas.used_cells().filter(|f| !f.2.is_empty()) {
            let row = top + r as u32;
            let value = range.get_value((row, left + c as u32));
            let number = row as usize + 1;
            if value.is_none_or(|v| *v == Data::Empty) && unworked.last() != Some(&number) {
                unworked.push(number);
            }
        }
    }
    Ok((rows, unworked))
}

fn excel_cell(cell: &Data) -> String {
    match cell {
        Data::Bool(true) => "TRUE".to_owned(),
        Data::Bool(false) => "FALSE".to_owned(),
        // A time of day, or a length of time, belongs to no date.
        Data::DateTime(d) if d.is_duration() || (0.0..1.0).contains(&d.as_f64()) => {
            let seconds = (d.as_f64() * 86_400.0).round() as i64;
            let sign = if seconds < 0 { "-" } else { "" };
            let s = seconds.unsigned_abs();
            format!("{sign}{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        }
        Data::DateTime(d) => {
            let (year, month, day, h, m, s, _) = d.to_ymd_hms_milli();
            let date = format!("{year:04}-{month:02}-{day:02}");
            if (h, m, s) == (0, 0, 0) {
                date
            } else {
                format!("{date} {h:02}:{m:02}:{s:02}")
            }
        }
        Data::Empty => String::new(),
        _ => cell.to_string(),
    }
}

/// How many cells of a row are the names of columns some questionnaire has.
fn known_names(row: &StringRecord) -> usize {
    row.iter()
        .filter(|c| instrument::all().iter().any(|i| field_of(c, i).is_some()))
        .count()
}

/// The same, with the names inside a longer text.
fn most_names(row: &StringRecord) -> usize {
    let all = || instrument::all().iter();
    let count = |i| row.iter().filter(|c| field_inside(c, i).is_some()).count();
    known_names(row).max(all().map(count).max().unwrap_or(0))
}

/// Whether a row says the column names again, as when files are put one below the other.
fn repeats(row: &StringRecord, headers: &[String]) -> bool {
    let pairs = || {
        let cells = row.iter().map(str::trim).zip(headers);
        cells.filter(|(cell, _)| !cell.is_empty())
    };
    let same = |(cell, header): &(&str, &String)| cell == header;
    pairs().next().is_some_and(|p| same(&p))
        && pairs().filter(same).count() * 2 > pairs().count()
        && pairs().filter(same).count() >= 3
}

fn assemble(name: &str, mut table: Table, mut notes: Vec<String>) -> Result<Sheet, ReadError> {
    let filled = |r: &(usize, StringRecord)| r.1.iter().any(|c| !c.trim().is_empty());
    // The header is the first row, unless a later one near the top has clearly more known names.
    let scores: Vec<usize> = table.iter().take(20).map(|r| known_names(&r.1)).collect();
    let top = scores.iter().copied().max().unwrap_or(0);
    let at = if top >= 10 && scores[0] * 2 < top {
        scores.iter().position(|&s| s == top).unwrap_or(0)
    } else {
        table.iter().position(filled).ok_or(ReadError::Empty)?
    };
    if at > 0 {
        notes.push(format!(
            "The column names are in row {}. AVA left out the {} above.",
            table[at].0,
            if at == 1 { "row" } else { "rows" }
        ));
    }
    let mut rows = table.split_off(at + 1);
    let mut headers: Vec<String> = table[at].1.iter().map(|h| h.trim().to_owned()).collect();
    // The questions' texts below their names, and the names again further down.
    let second = rows.iter().take(3).filter(|r| most_names(&r.1) >= 10);
    let second: Vec<usize> = second.map(|r| r.0).collect();
    let mut again = Vec::new();
    rows.retain(|(n, r)| {
        let out = second.contains(n) || repeats(r, &headers);
        if out {
            again.push(format!("row {n}"));
        }
        !out
    });
    if !again.is_empty() {
        let shown = again[..again.len().min(8)].join(", ");
        let more = if again.len() > 8 { ", and others" } else { "" };
        notes.push(format!(
            "Some rows hold column names or the questions' texts, not interviews. AVA left them out: {shown}{more}."
        ));
    }
    let wide = headers.len();
    let mut full = rows.iter().filter(|r| filled(r)).peekable();
    if full.peek().is_some() && full.clone().all(|r| r.1.len() > wide) {
        if full
            .clone()
            .all(|r| r.1.iter().skip(wide).all(|c| c.trim().is_empty()))
        {
            // Every line ends with a separator, and the first does not.
            rows.iter_mut().for_each(|r| r.1.truncate(wide));
        } else if full.enumerate().all(|(k, r)| {
            r.1.len() == wide + 1 && r.1.get(0).is_some_and(|c| c == (k + 1).to_string())
        }) {
            // R's `write.table` numbers the rows, and gives that column no name.
            headers.insert(0, String::new());
            notes.push("The first column has no name, and holds the rows' numbers.".to_owned());
        }
    }
    // A file AVA saved with its notes: they are not data, and are written afresh.
    let ours: Vec<bool> = headers
        .iter()
        .map(|h| OUR_COLUMNS.iter().any(|o| h.eq_ignore_ascii_case(o)))
        .collect();
    if ours.contains(&true) {
        let kept = |r: &StringRecord| -> StringRecord {
            let cells = r.iter().enumerate();
            cells
                .filter(|(c, _)| !ours.get(*c).is_some_and(|o| *o))
                .map(|(_, v)| v)
                .collect()
        };
        for r in &mut rows {
            r.1 = kept(&r.1);
        }
        headers = kept(&headers.iter().collect())
            .iter()
            .map(str::to_owned)
            .collect();
        notes.push(
            "AVA wrote some of the columns itself. It leaves them aside, and writes them afresh."
                .to_owned(),
        );
    }
    let before = rows.len();
    rows.retain(filled);
    if rows.len() < before {
        notes.push(format!("Empty rows left out: {}.", before - rows.len()));
    }
    let (numbers, rows): (Vec<usize>, Vec<StringRecord>) = rows.into_iter().unzip();
    let uneven = (0..rows.len())
        .filter(|&r| rows[r].len() != headers.len())
        .collect();
    Ok(Sheet {
        name: name.to_owned(),
        headers,
        rows,
        numbers,
        notes,
        uneven,
        ..Sheet::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_separator_is_worked_out() {
        for s in [",", ";", "\t", "|"] {
            let text = format!("a{s}b{s}c\n1{s}\"x, y\"{s}3\n4{s}5{s}6\n");
            let t = read_bytes("f", text.as_bytes()).unwrap();
            assert_eq!(t.headers, ["a", "b", "c"], "{s:?}");
            assert_eq!(t.cell(0, 1), "x, y");
        }
        assert_eq!(
            read_bytes("f", b"sep=;\r\na;b\r\n1;2\r\n")
                .unwrap()
                .cell(0, 1),
            "2"
        );
    }

    #[test]
    fn an_edit_changes_one_cell_and_the_copy_has_the_checksum_named() {
        let sheet = read_bytes("f", b"id,a,b\n1,\"x, y\",3\n2,,\n").unwrap();
        let new = sheet.edited(&[((1, 2), "a \"b\"".to_owned())].into());
        assert_eq!((new.cell(0, 1), new.cell(1, 2)), ("x, y", "a \"b\""));
        assert_eq!(new.cell(1, 1), "");
        let again = read_bytes("f", &new.to_csv()).unwrap();
        assert_eq!((again.headers, again.rows), (new.headers, new.rows));
        assert_eq!(again.sha256, new.sha256);
        assert_ne!(new.sha256, sheet.sha256);
    }

    #[test]
    fn a_csv_file_starts_as_excel_needs_it() {
        for (text, want) in [
            ("ID,a\n1,2\n", "\"ID\",a\n1,2\n"),
            ("ID\n1\n", "\"ID\"\n1\n"),
            ("ID", "\"ID\""),
            ("ID,a\né,2\n", "\u{feff}\"ID\",a\né,2\n"),
            ("id,a\né,2\n", "\u{feff}id,a\né,2\n"),
            // Nothing to mend.
            ("id,a\n1,2\n", "id,a\n1,2\n"),
            ("\"ID, x\",a\n1,2\n", "\"ID, x\",a\n1,2\n"),
        ] {
            let made = for_excel(text.into());
            assert_eq!(made, want.as_bytes(), "{text}");
            let [a, b] = [text.as_bytes(), &made].map(|t| read_bytes("f", t));
            let Ok(a) = a else { continue };
            let b = b.unwrap();
            assert_eq!((a.headers, a.rows), (b.headers, b.rows));
        }
        let accents = read_bytes("f", "ID,a\né,2\n".as_bytes()).unwrap();
        let copy = accents.edited(&[((0, 1), "3".to_owned())].into());
        let again = read_bytes("f", &copy.to_csv()).unwrap();
        assert_eq!((again.cell(0, 0), &again.sha256), ("é", &copy.sha256));
    }

    #[test]
    fn encodings_are_worked_out() {
        assert_eq!(read_bytes("f", b"a,b\n\xE9,1\n").unwrap().cell(0, 0), "é");
        let wide: Vec<u8> = "\u{feff}a,b\né,1\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(read_bytes("f", &wide).unwrap().cell(0, 0), "é");
        assert_eq!(
            read_bytes("f", b"\xEF\xBB\xBFa,b\n1,2\n").unwrap().headers,
            ["a", "b"]
        );
    }

    #[test]
    fn wide_text_without_its_mark_is_read() {
        let text = "Id10019;Id10077\nmale;yes\nf\u{e9}minin;no\n";
        let little: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for bytes in [little, big] {
            let t = read_bytes("f", &bytes).unwrap();
            assert_eq!((t.cell(0, 1), t.cell(1, 0)), ("yes", "f\u{e9}minin"));
        }
    }

    #[test]
    fn a_few_empty_bytes_are_left_out_and_said() {
        let mut text = b"Id10019,Id10077\nma\0le,no\n".to_vec();
        text.extend(b"female,yes\n".repeat(20));
        let t = read_bytes("f", &text).unwrap();
        assert_eq!((t.cell(0, 0), t.rows.len()), ("male", 21));
        assert!(t.notes[0].contains("1 empty character"), "{:?}", t.notes);
        // The same in a file that is not UTF-8.
        text.extend(b"\xE9,no\n");
        assert_eq!(read_bytes("f", &text).unwrap().cell(21, 0), "é");
        let many = b"a\0b\0,\0c\0\n".repeat(50);
        assert!(matches!(read_bytes("f", &many), Err(ReadError::NotData)));
        let text = b"Id10019\nma\0le\n\x03\x04\n".repeat(20);
        assert!(matches!(read_bytes("f", &text), Err(ReadError::NotData)));
    }

    /// A workbook with one sheet, whose rows are given as they stand in the file.
    fn workbook(rows: &str) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let how = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let doc = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let rel = "http://schemas.openxmlformats.org/package/2006/relationships";
        for (name, text) in [
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_owned()),
            ("_rels/.rels", format!(r#"<Relationships xmlns="{rel}"><Relationship Id="r1" Type="{doc}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
            ("xl/workbook.xml", format!(r#"<workbook xmlns="{main}" xmlns:r="{doc}"><sheets><sheet name="S" sheetId="1" r:id="r1"/></sheets></workbook>"#)),
            ("xl/_rels/workbook.xml.rels", format!(r#"<Relationships xmlns="{rel}"><Relationship Id="r1" Type="{doc}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#)),
            ("xl/worksheets/sheet1.xml", format!(r#"<worksheet xmlns="{main}"><sheetData>{rows}</sheetData></worksheet>"#)),
        ] {
            zip.start_file(name, how).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn cell(at: &str, text: &str) -> String {
        format!(r#"<c r="{at}" t="inlineStr"><is><t>{text}</t></is></c>"#)
    }

    #[test]
    fn a_damaged_workbook_is_refused_and_not_read_with_other_answers() {
        let row = |n: u32, a: &str| {
            let cells = cell(&format!("B{n}"), a) + &cell(&format!("C{n}"), "no");
            format!(r#"<row r="{n}">{cells}</row>"#)
        };
        let sound = workbook(&(row(2, "Id10077") + &row(3, "yes") + &row(4, "no")));
        let t = read_bytes("f.xlsx", &sound).unwrap();
        assert_eq!((&t.headers[0][..], t.rows.len()), ("Id10077", 2));
        assert_eq!((t.cell(0, 0), &t.numbers[..]), ("yes", &[3, 4][..]));
        // One letter of an answer is another.
        let at = sound.windows(5).position(|w| w == b">yes<").unwrap();
        let mut bad = sound.clone();
        bad[at + 1] = b'n';
        let read = |bytes: &[u8]| read_bytes("f.xlsx", bytes);
        assert!(matches!(read(&bad), Err(ReadError::Damaged)));
        // The end of the file is missing.
        let short = &sound[..sound.len() / 2];
        assert!(matches!(read(short), Err(ReadError::Damaged)));
    }

    #[test]
    fn a_cell_far_from_the_others_takes_little_room() {
        let mut rows = String::new();
        for n in 1..=3 {
            let cells = cell(&format!("A{n}"), "Id10019") + &cell(&format!("B{n}"), "no");
            rows += &format!(r#"<row r="{n}">{cells}</row>"#);
        }
        rows += &format!(r#"<row r="1048576">{}</row>"#, cell("XFD1048576", "x"));
        let t = read_bytes("f.xlsx", &workbook(&rows)).unwrap();
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.numbers[2], 1_048_576);
        assert_eq!(t.cell(2, 16_383), "x");
        // A formula without a value is found, and one with a value is not.
        let rows = format!(
            r#"<row r="1">{}{}</row><row r="2"><c r="A2"><f>1+1</f></c><c r="B2"><f>1+1</f><v>2</v></c></row>"#,
            cell("A1", "Id10019"),
            cell("B1", "Id10077")
        );
        let t = read_bytes("f.xlsx", &workbook(&rows)).unwrap();
        assert_eq!((t.cell(0, 0), t.cell(0, 1)), ("", "2"));
        assert_eq!(t.unworked, [2]);
    }

    #[test]
    fn avas_own_columns_are_left_aside() {
        let t = read_bytes(
            "f",
            b"AVA_id,ava_status,a,ava_note,b\n1,ok,x,,y\n2,check,z\n",
        )
        .unwrap();
        assert_eq!(t.headers, ["a", "b"]);
        assert_eq!((t.cell(0, 0), t.cell(0, 1), t.cell(1, 0)), ("x", "y", "z"));
        assert_eq!(t.uneven, [1]);
        assert_eq!(t.notes.len(), 1);
    }

    /// The names of 20 questions, and as many answers.
    fn wide_row(sep: &str) -> (String, String) {
        let names: Vec<String> = (10077..10097).map(|i| format!("Id{i}")).collect();
        (names.join(sep), vec!["yes"; 20].join(sep))
    }

    #[test]
    fn rows_that_stand_in_one_cell_are_split_again() {
        let (names, answers) = wide_row(",");
        // As Excel saves it with semicolons: a semicolon in a narrative began another cell.
        let text =
            format!("\"{names},x\";\n\"{answers},\"\"ill, then\"\"\";\n\"{answers},one\";two\n");
        let t = read_bytes("f", text.as_bytes()).unwrap();
        assert_eq!((t.headers.len(), t.rows.len()), (21, 2));
        assert_eq!((t.cell(0, 20), t.cell(1, 20)), ("ill, then", "one;two"));
        assert_eq!(t.numbers, [2, 3]);
        assert!(
            t.notes.iter().any(|n| n.contains("commas")),
            "{:?}",
            t.notes
        );
        // The same in a workbook.
        let rows: String = [&names, &answers, &answers]
            .iter()
            .enumerate()
            .map(|(k, line)| {
                let n = k + 1;
                format!(r#"<row r="{n}">{}</row>"#, cell(&format!("A{n}"), line))
            })
            .collect();
        let t = read_bytes("f.xlsx", &workbook(&rows)).unwrap();
        assert_eq!(
            (t.headers.len(), t.rows.len(), t.cell(1, 19)),
            (20, 2, "yes")
        );
    }

    #[test]
    fn rows_of_names_among_the_interviews_are_left_out() {
        let (names, answers) = wide_row(",");
        let texts: Vec<String> = (10077..10097)
            .map(|i| format!("(Id{i}) Was she?"))
            .collect();
        let texts = texts.join(",");
        for (text, numbers) in [
            // Two files, one below the other.
            (format!("{names}\n{answers}\n{names}\n{answers}\n"), [2, 4]),
            (format!("{names}\n{texts}\n{answers}\n{answers}\n"), [3, 4]),
            (format!("{texts}\n{names}\n{answers}\n{answers}\n"), [3, 4]),
        ] {
            let t = read_bytes("f", text.as_bytes()).unwrap();
            assert_eq!(t.numbers, numbers);
            assert_eq!(t.headers[0], "Id10077");
            assert_eq!(t.notes.len(), 1, "{:?}", t.notes);
        }
    }

    #[test]
    fn a_first_line_one_cell_short_is_understood() {
        let (names, answers) = wide_row(",");
        // R's `write.table` numbers the rows.
        let text = format!("{names}\n1,{answers}\n2,{answers}\n");
        let t = read_bytes("f", text.as_bytes()).unwrap();
        assert_eq!((&t.headers[0][..], &t.headers[1][..]), ("", "Id10077"));
        assert_eq!((t.cell(1, 0), t.cell(1, 1)), ("2", "yes"));
        assert!(t.uneven.is_empty());
        // Every line but the first ends with a comma.
        let text = format!("{names}\n{answers},\n{answers},\n");
        let t = read_bytes("f", text.as_bytes()).unwrap();
        assert_eq!((t.headers.len(), t.uneven.len()), (20, 0));
        // Anything else may be a fault, and is reported.
        let text = format!("{names}\n7,{answers}\n2,{answers}\n");
        assert_eq!(read_bytes("f", text.as_bytes()).unwrap().uneven.len(), 2);
    }

    #[test]
    fn hidden_rows_are_noticed() {
        let row = |n: u32, how: &str| {
            let cells = cell(&format!("A{n}"), "Id10019") + &cell(&format!("B{n}"), "hidden=");
            format!(r#"<row r="{n}"{how}>{cells}</row>"#)
        };
        let of = |how| {
            let book = workbook(&(row(1, "") + &row(2, how) + &row(3, "")));
            read_bytes("f.xlsx", &book).unwrap().hidden_rows
        };
        assert!(of(r#" ht="0" hidden="1""#) && of(r#" hidden="true" ht="0""#));
        assert!(!of("") && !of(r#" hidden="0""#));
    }

    #[test]
    fn title_rows_and_empty_rows_are_left_out_and_uneven_rows_kept() {
        let names: Vec<String> = (10019..10100).map(|i| format!("Id{i}")).collect();
        let text = format!("My study,,\n\n{}\nfemale,yes\n,,\n", names.join(","));
        let t = read_bytes("f", text.as_bytes()).unwrap();
        assert_eq!((t.headers.len(), t.rows.len(), t.uneven.len()), (81, 1, 1));
        assert_eq!(t.notes.len(), 2, "{:?}", t.notes);
        // As Excel numbers them, with the empty line and the empty row.
        assert!(t.notes[0].contains("row 3"), "{:?}", t.notes);
        assert_eq!(t.numbers, [4]);
        for end in ["\n", "\r\n"] {
            let text = ["a,b", "1,2", "", "", ",", "3,\"4\n5\"", "6,7", ""].join(end);
            assert_eq!(read_bytes("f", text.as_bytes()).unwrap().numbers, [2, 6, 7]);
        }
    }

    #[test]
    fn excel_files_are_read_from_the_sheet_with_the_data() {
        let t = read_bytes("f", include_bytes!("../tests/files/two-sheets.xlsx")).unwrap();
        assert_eq!(t.headers[..2], ["Id10019", "Id10021"]);
        let row = |r| (0..5).map(|c| t.cell(r, c)).collect::<Vec<_>>();
        assert_eq!(row(0), ["female", "1950-03-02", "TRUE", "yes", "63"]);
        assert_eq!(row(1), ["male", "", "no", "yes", "40.5"]);
        assert_eq!(t.part.as_deref(), Some("Data"));
        assert_eq!(t.others.len(), 1);
        let bytes = include_bytes!("../tests/files/two-sheets.xlsx");
        let other = of_bytes("f", bytes, Some(&t.others[0].name)).unwrap();
        assert_eq!(other.part.as_ref(), Some(&t.others[0].name));
        assert_eq!(other.others[0].name, "Data");
    }

    #[test]
    fn times_and_lengths_of_time_have_no_date() {
        use calamine::{ExcelDateTime, ExcelDateTimeType as T};
        let of = |v, t| excel_cell(&Data::DateTime(ExcelDateTime::new(v, t, false)));
        assert_eq!(of(0.430_555_555_6, T::DateTime), "10:20:00");
        assert_eq!(of(1.5, T::TimeDelta), "36:00:00");
        assert_eq!(of(45_000.0, T::DateTime), "2023-03-15");
        assert_eq!(of(45_000.25, T::DateTime), "2023-03-15 06:00:00");
    }

    #[test]
    fn what_is_not_a_table_is_explained() {
        assert!(matches!(read_bytes("f", b""), Err(ReadError::Empty)));
        assert!(matches!(
            read_bytes("f", b"PK\x03\x04zz"),
            Err(ReadError::Zip)
        ));
        for (text, word) in [
            (&b"\n<html><table>"[..], "web page"),
            (
                b"PK\x03\x04 mimetypeapplication/vnd.oasis.opendocument.spreadsheet",
                "OpenDocument",
            ),
            (b"PK\x03\x04 word/document.xml", "text document"),
            (
                b"\xD0\xCF\x11\xE0 E\0n\0c\0r\0y\0p\0t\0e\0d\0P\0a\0c\0k\0a\0g\0e\0",
                "password",
            ),
        ] {
            let why = read_bytes("f", text).unwrap_err().to_string();
            assert!(why.contains(word), "{why}");
        }
        for (bytes, word) in [
            (&b"$FL2@(#) IBM SPSS STATISTICS"[..], "SPSS"),
            (b"<stata_dta><header>", "Stata"),
            (b"\x72\x02\x01\0abc", "Stata"),
            (b"\x1F\x8B\x08", "compressed"),
            (b"[{\"Id10019\":\"male\"}]", "JSON"),
            (b"%PDF-1.4", "PDF"),
        ] {
            let why = read_bytes("f", bytes).unwrap_err().to_string();
            assert!(why.contains(word), "{why}");
        }
        let gone = read(Path::new("/no/such/file.csv"))
            .unwrap_err()
            .to_string();
        assert!(
            gone.contains("no such file") && !gone.contains("os error"),
            "{gone}"
        );
        assert!(matches!(
            read_bytes("f", b"\x89\xFF\0\0"),
            Err(ReadError::NotData)
        ));
    }
}
