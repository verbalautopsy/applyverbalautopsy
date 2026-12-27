//! The reviewed file: what it says, that the user's data come through unchanged, and that AVA
//! reads its own files again as if its columns were not there.

use std::io::Cursor;

use ava_check::check;
use ava_intake::{Corrections, Report, Sheet, examine, read_bytes};
use ava_output::{About, Added, Mark, Review, Status, found, write_csv, write_xlsx};
use ava_transform::convert;

const EXAMPLE: &[u8] = include_bytes!("../../ava-app/assets/example-who2016.csv");

struct Done {
    sheet: Sheet,
    report: Report,
    review: Review,
    csv: Vec<u8>,
    xlsx: Vec<u8>,
}

fn run(sheet: Sheet) -> Done {
    let user = Corrections::default();
    let report = examine(&sheet, &user);
    let converted = convert(&sheet, &report, &user).unwrap();
    let checked = check(&converted.records).unwrap();
    let review = Review::new(&sheet, &report, &user, &converted, &checked).unwrap();
    let (mut csv, mut xlsx) = (Vec::new(), Vec::new());
    let added = Added::new(&sheet, &review, &converted.rows, &[]);
    write_csv(&sheet, &added, &mut csv).unwrap();
    let all = found(&report, &converted, &checked);
    let about = About {
        found: &all,
        ..About::default()
    };
    write_xlsx(&sheet, &review, &added, about, Cursor::new(&mut xlsx)).unwrap();
    // The deaths left out here are those the check leaves out, and those without consent.
    let without = sheet.rows.len() - converted.rows.len();
    let left_out = checked.left_out().len() + without;
    assert_eq!(review.count(Status::LeftOut), left_out);
    Done {
        sheet,
        report,
        review,
        csv,
        xlsx,
    }
}

/// The example with one row's cells changed: (row, column ending, value).
fn changed(changes: &[(usize, &str, &str)]) -> Sheet {
    let mut sheet = read_bytes("example.csv", EXAMPLE).unwrap();
    for (row, name, value) in changes {
        let column = column(&sheet, name);
        let cells = sheet.rows[*row].iter().enumerate();
        sheet.rows[*row] = cells
            .map(|(c, v)| if c == column { *value } else { v })
            .collect();
    }
    sheet
}

fn column(sheet: &Sheet, name: &str) -> usize {
    let mut all = sheet.headers.iter();
    all.position(|h| h.ends_with(name)).unwrap()
}

#[test]
fn the_data_come_back_as_they_were_and_our_columns_are_not_data() {
    let first = run(read_bytes("example.csv", EXAMPLE).unwrap());
    for file in [&first.csv, &first.xlsx] {
        let again = read_bytes("example.csv", file).unwrap();
        assert_eq!(again.headers, first.sheet.headers);
        assert_eq!(again.rows, first.sheet.rows);
        assert_eq!(again.numbers, first.sheet.numbers);
        let again = run(again);
        // The same verdict, and the same notes.
        assert_eq!(again.report.columns, first.report.columns);
        assert_eq!(again.csv, first.csv);
    }
}

#[test]
fn what_is_wrong_is_said_and_marked() {
    let row = 0;
    let before = run(changed(&[]));
    assert_eq!(before.review.rows[row].status, Status::Ok);
    let sheet = &before.sheet;
    let id = before.report.id_column.unwrap();
    let other = sheet.cell(5, id).to_owned();
    let name = sheet.headers[id].clone();

    let done = run(changed(&[
        (row, "Id10147", "maybe"),
        (row, "Id10148_c", "-3"),
        (row, &name, &other),
        (1, "Id10013", "no"),
    ]));
    let r = &done.review.rows[row];
    assert_eq!(r.status, Status::Check);
    let note = r.note(Status::Check);
    for part in [
        "The same ID is in row 7.",
        "Not an answer its question allows, counted as missing: Id10147 = maybe.",
        "below zero, counted as missing: Id10148_c = -3.",
    ] {
        assert!(note.contains(part), "{note}");
    }
    for c in [column(sheet, "Id10147"), column(sheet, "Id10148_c"), id] {
        let mark = Mark {
            column: c,
            status: Status::Check,
        };
        assert!(r.marks.contains(&mark), "{:?}", r.marks);
    }
    assert!(
        done.review.rows[5]
            .note(Status::Check)
            .contains("in row 2.")
    );

    let r = &done.review.rows[1];
    assert_eq!(r.status, Status::LeftOut);
    assert_eq!(
        r.note(Status::Note),
        "Left out: no consent is recorded (Id10013). AVA never uses such an interview."
    );
    assert_eq!(r.marks[0].column, column(sheet, "Id10013"));
}

#[test]
fn a_contradiction_names_the_answer_and_the_reason() {
    // A man who was pregnant.
    let sheet = read_bytes("example.csv", EXAMPLE).unwrap();
    let sex = column(&sheet, "Id10019");
    let done = run(sheet);
    let man = (0..done.sheet.rows.len())
        .find(|&r| done.sheet.cell(r, sex) == "male" && done.review.rows[r].status == Status::Ok)
        .unwrap();
    let done = run(changed(&[(man, "Id10305", "yes")]));
    let r = &done.review.rows[man];
    assert_eq!(r.status, Status::Check);
    let note = r.note(Status::Check);
    assert!(
        note.starts_with("Contradicts the rest of the interview") && note.contains("Id10305 = yes"),
        "{note}"
    );
    assert!(note.contains("not asked of men"), "{note}");
}

#[test]
fn an_abortion_the_bleeding_rules_out_is_marked() {
    let done = run(read_bytes("example.csv", EXAMPLE).unwrap());
    let sex = column(&done.sheet, "Id10019");
    let bled = |r| {
        [
            (r, "Id10310", "no"),
            (r, "Id10329", "yes"),
            (r, "Id10334", "yes"),
        ]
    };
    // The first woman whose other answers allow it: the check keeps both.
    let (r, done) = (0..done.sheet.rows.len())
        .filter(|&r| done.sheet.cell(r, sex) == "female")
        .map(|r| (r, run(changed(&bled(r)))))
        .find(|(r, d)| {
            d.review.rows[*r]
                .note(Status::Check)
                .contains("neither method")
        })
        .expect("a woman of an age to be pregnant");
    let row = &done.review.rows[r];
    assert_eq!(row.status, Status::Check);
    let note = row.note(Status::Check);
    assert!(
        note.contains("Id10329 = yes") && note.contains("AVA keeps the table as published"),
        "{note}"
    );
    let column = column(&done.sheet, "Id10329");
    assert!(row.marks.iter().any(|m| m.column == column));
}

#[test]
fn the_sex_is_not_the_answer_in_question() {
    let done = run(read_bytes("example.csv", EXAMPLE).unwrap());
    let sex = column(&done.sheet, "Id10019");
    let married = "Was she married";
    let of: Vec<_> = done
        .review
        .rows
        .iter()
        .filter(|r| r.note(Status::Note).contains(married))
        .collect();
    assert!(!of.is_empty());
    for r in of {
        assert!(r.marks.iter().all(|m| m.column != sex));
        assert!(!r.note(Status::Note).contains("Id10019"));
    }
}

#[test]
fn text_that_looks_like_a_number_stays_text() {
    let id = "00123456789012345678";
    let done = run(changed(&[
        (0, "Id10010", "007"),
        (0, "Id10017", id),
        (0, "Id10476", "=1+1"),
    ]));
    let again = read_bytes("x", &done.xlsx).unwrap();
    for (name, value) in [("Id10010", "007"), ("Id10017", id), ("Id10476", "=1+1")] {
        assert_eq!(again.cell(0, column(&again, name)), value);
    }
}

/// The texts of a workbook's sheet, by cell.
fn texts(book: &[u8], sheet: &str) -> Vec<Vec<String>> {
    use calamine::Reader;
    let mut book: calamine::Xlsx<_> = calamine::open_workbook_from_rs(Cursor::new(book)).unwrap();
    let range = book.worksheet_range(sheet).unwrap();
    let rows = range.rows();
    rows.map(|r| r.iter().map(ToString::to_string).collect())
        .collect()
}

/// Excel counts an emoji, and a letter of some scripts, as two.
#[test]
fn a_long_text_of_emoji_is_cut_and_the_workbook_says_so() {
    let long = "🤒".repeat(20_000);
    let done = run(changed(&[(0, "Id10476", &long)]));
    let again = read_bytes("x", &done.xlsx).unwrap();
    let kept = again.cell(0, column(&again, "Id10476"));
    assert_eq!(kept.chars().count(), 32_767 / 2);
    let key = texts(&done.xlsx, "Key");
    assert!(key.iter().any(|r| r[0].starts_with("Texts cut short here")));
    let whole = read_bytes("x", &done.csv).unwrap();
    assert_eq!(whole.cell(0, column(&whole, "Id10476")), long);
}

#[test]
fn the_key_explains_each_column_and_lists_what_was_corrected() {
    let done = run(changed(&[]));
    let key = texts(&done.xlsx, "Key");
    let meaning = |name: &str| {
        let row = key.iter().rfind(|r| r[0] == name);
        row.map(|r| r[2].clone()).unwrap_or_default()
    };
    for name in &ava_intake::OUR_COLUMNS[..3] {
        assert!(meaning(name).ends_with('.'), "{name}");
    }
    assert!(!key.iter().flatten().any(|t| t.contains("corrected in AVA")));

    let rows: Vec<usize> = (0..done.sheet.rows.len()).collect();
    let added = Added::new(&done.sheet, &done.review, &rows, &[]);
    let corrected = ["Row 2, “Id10019”: “male” changed to “female”".to_owned()];
    let about = About {
        corrected: &corrected,
        ..About::default()
    };
    let mut book = Vec::new();
    let out = Cursor::new(&mut book);
    write_xlsx(&done.sheet, &done.review, &added, about, out).unwrap();
    let key = texts(&book, "Key");
    assert!(key[1][0].contains("with what you corrected in AVA"));
    assert_eq!(key.last().unwrap()[0], corrected[0]);
}
