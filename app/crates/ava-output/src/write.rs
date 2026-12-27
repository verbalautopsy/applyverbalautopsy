//! Writes the reviewed file, as an Excel workbook in colour and as CSV for any program.

use std::io::Write;

use ava_intake::{Finding, Level, Sheet, in_words, thousands};
use rust_xlsxwriter::{
    Color, Format, FormatAlign, FormatBorder, FormatUnderline, IgnoreError, Url, Workbook,
    Worksheet, XlsxError,
};

use crate::review::{Review, Row, Status};
use crate::saved::{ABOUT, Added};

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("The file could not be written: {0}")]
    Csv(#[from] csv::Error),
    #[error("The file could not be written: {0}")]
    Io(#[from] std::io::Error),
    #[error("The Excel file could not be written: {}.", why(.0))]
    Excel(#[from] XlsxError),
    #[error(
        "Excel cannot hold a file of {rows} interviews and {columns} columns. Please save it as CSV."
    )]
    TooLarge { rows: usize, columns: usize },
}

/// The big sheet waits in the computer's temporary folder, which may be on another disk than the file.
fn why(e: &XlsxError) -> String {
    match e {
        XlsxError::IoError(e) => {
            format!("in the computer's temporary folder, {}", in_words(e))
        }
        e => e.to_string().trim_end_matches('.').to_owned(),
    }
}

/// Excel's limits.
const MOST_ROWS: usize = 1_048_576;
const MOST_COLUMNS: usize = 16_384;
const LONGEST: usize = 32_767;
/// Excel refuses a sheet with more links than this.
const MOST_LINKS: usize = 65_000;

const RECORDS: &str = "Records";

/// How many cells the widest row has: a row may have more than there are column names.
fn width(sheet: &Sheet) -> usize {
    let rows = sheet.uneven.iter().map(|&r| sheet.rows[r].len());
    rows.max().unwrap_or(0).max(sheet.headers.len())
}

/// The user's file as AVA received it, with AVA's columns in front.
pub fn write_csv(sheet: &Sheet, added: &Added, out: impl Write) -> Result<(), WriteError> {
    let width = width(sheet);
    let mut w = csv::Writer::from_writer(out);
    let header = |c: usize| sheet.headers.get(c).map_or("", String::as_str);
    let ours = added.names.iter().copied();
    w.write_record(ours.chain((0..width).map(header)))?;
    for (r, row) in added.cells.iter().enumerate() {
        w.write_record(
            row.iter()
                .map(String::as_str)
                .chain((0..width).map(|c| sheet.cell(r, c))),
        )?;
    }
    w.flush()?;
    Ok(())
}

/// Each status's colour: strong for AVA's columns, and for the cells the note is about.
fn colour(status: Status) -> Color {
    Color::RGB(match status {
        Status::LeftOut => 0xF4_B6_B6,
        Status::Check => 0xFF_D9_7A,
        Status::Note => 0xD3_DF_F0,
        Status::Ok => 0xD9_EC_D3,
    })
}

/// The status's place in `Looks`.
fn place(status: Status) -> usize {
    status as usize
}

const EVERY: [Status; 4] = [Status::LeftOut, Status::Check, Status::Note, Status::Ok];

struct Looks {
    head: Format,
    ours_head: Format,
    title: Format,
    wrap: Format,
    link: Format,
    /// By status.
    fills: [Format; 4],
    wrapped_fills: [Format; 4],
}

impl Looks {
    fn new() -> Self {
        let line = Color::RGB(0xD0_D0_D0);
        let head = Format::new()
            .set_bold()
            .set_border_bottom(FormatBorder::Thin);
        let fill = |s: Status| {
            Format::new()
                .set_background_color(colour(s))
                .set_border(FormatBorder::Thin)
                .set_border_color(line)
                .set_align(FormatAlign::Top)
        };
        Self {
            ours_head: head
                .clone()
                .set_background_color(Color::RGB(0x0B_2E_83))
                .set_font_color(Color::White),
            head,
            title: Format::new().set_bold().set_font_size(14),
            wrap: Format::new().set_text_wrap().set_align(FormatAlign::Top),
            link: Format::new()
                .set_align(FormatAlign::Top)
                .set_font_color(Color::RGB(0x0B_2E_83))
                .set_underline(FormatUnderline::Single),
            fills: EVERY.map(fill),
            wrapped_fills: EVERY.map(|s| fill(s).set_text_wrap()),
        }
    }
}

/// What the workbook's last sheet says beside what the colours and the columns mean.
#[derive(Clone, Copy, Default, Debug)]
pub struct About<'a> {
    /// How each method was run.
    pub methods: &'a [String],
    /// What the user corrected and changed in AVA.
    pub corrected: &'a [String],
    /// What AVA found in the whole file.
    pub found: &'a [Finding],
}

/// The same, as a workbook: a sheet with every interview in colour, a short list of those to
/// look at, and what the colours and AVA's columns mean.
pub fn write_xlsx(
    sheet: &Sheet,
    review: &Review,
    added: &Added,
    about: About,
    out: impl Write + std::io::Seek + Send,
) -> Result<(), WriteError> {
    let (rows, columns) = (sheet.rows.len(), width(sheet));
    if rows + 1 > MOST_ROWS || columns + added.names.len() > MOST_COLUMNS {
        return Err(WriteError::TooLarge { rows, columns });
    }
    let looks = Looks::new();
    let mut book = Workbook::new();
    records(
        book.add_worksheet_with_low_memory()?,
        sheet,
        review,
        added,
        columns,
        &looks,
    )?;
    to_look_at(book.add_worksheet(), review, &looks)?;
    key(book.add_worksheet(), sheet, review, added, about, &looks)?;
    book.save_to_writer(out)?;
    Ok(())
}

fn records(
    w: &mut Worksheet,
    sheet: &Sheet,
    review: &Review,
    added: &Added,
    columns: usize,
    looks: &Looks,
) -> Result<(), WriteError> {
    let own = added.names.len() as u16;
    w.set_name(RECORDS)?;
    for (c, wide) in (0u16..).zip([id_width(review), 11.0, 80.0]) {
        w.set_column_width(c, wide)?;
    }
    for c in ABOUT as u16..own {
        // The top cause, its probability, and the leading causes.
        w.set_column_width(c, [34.0, 12.0, 70.0][(c as usize - ABOUT) % 3])?;
    }
    // The ID and the status stay in view.
    w.set_freeze_panes(1, 2)?;
    let last = review.rows.len() as u32;
    w.autofilter(0, 0, last, own + columns as u16 - 1)?;
    // IDs with leading zeros and the like are text on purpose.
    w.ignore_error_range(
        0,
        0,
        last,
        own + columns as u16 - 1,
        IgnoreError::NumberStoredAsText,
    )?;
    for (c, name) in (0u16..).zip(&added.names) {
        w.write_string_with_format(0, c, *name, &looks.ours_head)?;
    }
    for (c, name) in (own..).zip(&sheet.headers) {
        w.write_string_with_format(0, c, clip(name), &looks.head)?;
    }
    for (r, row) in (1u32..).zip(&review.rows) {
        let fill = &looks.fills[place(row.status)];
        for (c, text) in (0u16..).zip(&added.cells[r as usize - 1]) {
            // The ID stays text; a probability is a number.
            match number(text).filter(|_| c as usize >= ABOUT) {
                Some(v) => w.write_number_with_format(r, c, v, fill)?,
                None => w.write_string_with_format(r, c, clip(text), fill)?,
            };
        }
        let mut marks = row.marks.iter().peekable();
        for (c, column) in (own..).zip(0..columns) {
            let value = sheet.cell(r as usize - 1, column);
            let mark = marks.next_if(|m| m.column == column);
            let look = mark.map(|m| &looks.fills[place(m.status)]);
            match (number(value), look) {
                (Some(v), Some(f)) => w.write_number_with_format(r, c, v, f)?,
                (Some(v), None) => w.write_number(r, c, v)?,
                (None, Some(f)) if value.is_empty() => w.write_blank(r, c, f)?,
                (None, Some(f)) => w.write_string_with_format(r, c, clip(value), f)?,
                (None, None) if value.is_empty() => continue,
                (None, None) => w.write_string(r, c, clip(value))?,
            };
        }
    }
    Ok(())
}

/// A number, if writing it as one gives back the same text. "007" and long IDs stay text: Excel
/// would show a whole number of twelve digits or more as `8.00102E+12`.
fn number(text: &str) -> Option<f64> {
    let most = if text.contains('.') { 15 } else { 11 };
    if !text.starts_with(|c: char| c.is_ascii_digit() || c == '-') || text.len() > most {
        return None;
    }
    let v: f64 = text.parse().ok()?;
    // Excel has no -0.
    (v.is_finite() && v.to_string() == text && text != "-0").then_some(v)
}

/// Excel holds this much text in a cell. It counts as Windows does: most letters as one, and those
/// of the rarer scripts and emoji as two.
fn clip(text: &str) -> &str {
    if text.len() <= LONGEST {
        return text;
    }
    let mut long = 0;
    for (at, c) in text.char_indices() {
        long += c.len_utf16();
        if long > LONGEST {
            return &text[..at];
        }
    }
    text
}

/// Wide enough for the IDs, within reason.
fn id_width(review: &Review) -> f64 {
    let longest = review.rows.iter().map(|r| r.id.chars().count()).max();
    longest.unwrap_or(0).clamp(12, 42) as f64 + 2.0
}

fn to_look_at(w: &mut Worksheet, review: &Review, looks: &Looks) -> Result<(), WriteError> {
    w.set_name("To look at")?;
    for (c, (name, wide)) in (0u16..).zip([
        ("ava_id", id_width(review)),
        ("ava_status", 11.0),
        ("where", 11.0),
        ("ava_note", 120.0),
    ]) {
        w.set_column_width(c, wide)?;
        w.write_string_with_format(0, c, name, &looks.ours_head)?;
    }
    w.set_freeze_panes(1, 0)?;
    let mut list: Vec<(usize, &Row)> = review.rows.iter().enumerate().collect();
    list.retain(|(_, r)| r.status <= Status::Check);
    list.sort_by_key(|(r, row)| (row.status, *r));
    for (at, (r, row)) in (1u32..).zip(&list) {
        let fill = &looks.wrapped_fills[place(row.status)];
        w.write_string_with_format(at, 0, clip(&row.id), fill)?;
        w.write_string_with_format(at, 1, row.status.word(), fill)?;
        // A click goes to the interview.
        let text = format!("row {}", r + 2);
        if at as usize <= MOST_LINKS {
            let link = Url::new(format!("internal:{RECORDS}!A{}", r + 2)).set_text(text);
            w.write_url_with_format(at, 2, link, &looks.link)?;
        } else {
            w.write_string_with_format(at, 2, text, &looks.wrap)?;
        }
        w.write_string_with_format(at, 3, clip(&row.note(Status::Check)), &looks.wrap)?;
    }
    if list.is_empty() {
        w.write_string(1, 0, "Nothing: every interview can be analysed.")?;
    } else {
        w.autofilter(0, 0, list.len() as u32, 3)?;
    }
    Ok(())
}

fn key(
    w: &mut Worksheet,
    sheet: &Sheet,
    review: &Review,
    added: &Added,
    About {
        methods,
        corrected,
        found,
    }: About,
    looks: &Looks,
) -> Result<(), WriteError> {
    w.set_name("Key")?;
    for (c, wide) in (0u16..).zip([16.0, 14.0, 110.0]) {
        w.set_column_width(c, wide)?;
    }
    w.write_string_with_format(0, 0, clip(&sheet.name), &looks.title)?;
    let about = format!(
        "Your file as AVA {} received it{}. AVA added the columns with dark blue names. Their colours, and those of the cells the notes are about:",
        env!("CARGO_PKG_VERSION"),
        match corrected.is_empty() {
            true => "",
            false => ", with what you corrected in AVA (listed at the end)",
        }
    );
    w.write_string(1, 0, about)?;
    for (c, name) in (0u16..).zip(["ava_status", "interviews", "meaning"]) {
        w.write_string_with_format(3, c, name, &looks.head)?;
    }
    let mut at = 4;
    for status in Status::ALL {
        w.write_string_with_format(at, 0, status.word(), &looks.fills[place(status)])?;
        w.write_string_with_format(at, 1, thousands(review.count(status)), &looks.wrap)?;
        w.write_string_with_format(at, 2, status.meaning(), &looks.wrap)?;
        at += 1;
    }
    w.write_string_with_format(at, 0, "(blue cells)", &looks.fills[place(Status::Note)])?;
    let blue = "Answers InterVA5's own rules set aside, though the questionnaire allows them. There is nothing to correct.";
    w.write_string_with_format(at, 2, blue, &looks.wrap)?;
    at += 2;
    w.write_string_with_format(at, 0, "column", &looks.head)?;
    w.write_string_with_format(at, 1, "", &looks.head)?;
    w.write_string_with_format(at, 2, "meaning", &looks.head)?;
    for (name, meaning) in added.names.iter().zip(MEANINGS) {
        at += 1;
        w.write_string(at, 0, *name)?;
        w.write_string_with_format(at, 2, meaning, &looks.wrap)?;
    }
    at += 1;
    for text in [
        "If you correct this file, you can open it in AVA again. AVA leaves its own columns aside and writes them afresh.",
        "Columns you add are kept as they are, and AVA does not use them.",
        "The row numbers in the notes are those of your own file, as Excel shows them.",
    ] {
        at += 1;
        w.write_string(at, 0, text)?;
    }
    for text in methods {
        at += 1;
        w.write_string(at, 0, text)?;
    }
    at += 1;
    w.write_string(
        at,
        0,
        format!("SHA-256 of {}: {}", clip(&sheet.name), sheet.sha256),
    )?;
    let long = sheet.rows.iter().flatten();
    let long = long.filter(|v| v.len() > LONGEST && clip(v).len() < v.len());
    let long = long.count();
    if long > 0 {
        at += 1;
        let text = format!(
            "Texts cut short here because Excel holds only 32,767 letters in a cell: {}. Do not use this workbook in the place of your file. The CSV file with notes has them whole.",
            thousands(long)
        );
        w.write_string_with_format(at, 0, text, &looks.title)?;
    }
    at += 2;
    w.write_string_with_format(at, 0, "What AVA found in the whole file", &looks.title)?;
    for f in found.iter().filter(|f| f.level != Level::Good) {
        at += 1;
        let (word, status) = match f.level {
            Level::Stop => ("must be corrected", Status::LeftOut),
            Level::Ask => ("please look", Status::Check),
            _ => ("good to know", Status::Note),
        };
        w.write_string_with_format(at, 0, word, &looks.fills[place(status)])?;
        if !f.rows.is_empty() {
            let rows = match f.rows.len() {
                1 => "1 row".to_owned(),
                n => format!("{} rows", thousands(n)),
            };
            w.write_string_with_format(at, 1, rows, &looks.wrap)?;
        }
        let text = [&f.title, ". ", &f.detail].concat();
        w.write_string_with_format(at, 2, clip(text.trim_end()), &looks.wrap)?;
    }
    if !corrected.is_empty() {
        at += 2;
        w.write_string_with_format(at, 0, "What you corrected in AVA", &looks.title)?;
        for text in corrected {
            at += 1;
            w.write_string(at, 0, clip(text))?;
        }
    }
    Ok(())
}

/// What AVA's columns hold, in their order. The last three are each method's own.
const MEANINGS: [&str; 9] = {
    let cause = "The cause the method gives. “undetermined” is a death it gives no cause for, because none is probable enough. “none” is an interview without a result, and ava_note says why.";
    let probability = "The probability of that cause, from 0 to 1, rounded to four decimals. It is empty without a cause.";
    let causes = "The most probable causes, three at most, each with its probability. Those under 0.01 are left out.";
    [
        "The ID AVA uses for this interview in every file it writes.",
        "How the interview stands: see the colours above.",
        "What is wrong, and what AVA did about it, the most urgent first. It is empty when there is nothing to say.",
        cause,
        probability,
        causes,
        cause,
        probability,
        causes,
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_wrong_is_said_in_words() {
        let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert_eq!(
            WriteError::Excel(XlsxError::IoError(full)).to_string(),
            "The Excel file could not be written: in the computer's temporary folder, the disk is full."
        );
        // With AVA's three columns, two more than Excel has.
        let sheet = Sheet {
            headers: vec!["x".to_owned(); 16_383],
            ..Sheet::default()
        };
        let (review, out) = (
            Review { rows: Vec::new() },
            std::io::Cursor::new(Vec::new()),
        );
        let added = Added::new(&sheet, &review, &[], &[]);
        let done = write_xlsx(&sheet, &review, &added, About::default(), out);
        assert!(done.unwrap_err().to_string().contains("save it as CSV"));
    }

    #[test]
    fn only_what_excel_shows_as_it_is_becomes_a_number() {
        for (text, v) in [
            ("5", 5.0),
            ("-1.2920659", -1.292_065_9),
            ("12345678901", 1.234_567_890_1e10),
        ] {
            assert_eq!(number(text), Some(v));
        }
        for text in [
            "007",
            "8001015009087",
            "1.50",
            "1e5",
            "+3",
            " 5",
            "=1+1",
            "2024-01-02",
            "-0",
            "NaN",
            "inf",
            "",
            "-",
            ".5",
            "1,5",
        ] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn left_out_is_red_and_in_order_is_green() {
        let parts = |s: Status| match colour(s) {
            Color::RGB(c) => [c >> 16, c >> 8 & 255, c & 255],
            other => panic!("{other:?}"),
        };
        let [r, g, b] = parts(Status::LeftOut);
        assert!(r > g + 40 && r > b + 40);
        let [r, g, b] = parts(Status::Ok);
        assert!(g > r && g > b);
        // Yellow: red and green over blue. Grey blue: blue first.
        let [r, g, b] = parts(Status::Check);
        assert!(r > b + 40 && g > b + 40);
        let [r, g, b] = parts(Status::Note);
        assert!(b > g && g > r);
    }
}
