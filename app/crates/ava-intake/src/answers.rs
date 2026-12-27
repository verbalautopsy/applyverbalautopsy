//! Reading one answer: the questionnaire's own code, or a common way of writing it.

use crate::instrument::{Field, Kind};
use crate::names::Corrections;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Blank,
    /// The questionnaire's own code.
    Code,
    /// Another way of writing the code it names: "Yes", "1", "Does not know".
    Meant(&'static str),
    /// Not an answer this question has.
    Unknown,
}

/// Cells that mean "nothing here" in files that other programs wrote: `#NULL!` is SPSS's, `\N` is
/// that of databases.
pub fn is_blank(value: &str) -> bool {
    let v = value.trim();
    v.is_empty()
        || [
            "nan", "na", "n/a", "null", "none", "-", "#n/a", "#null!", "\\n",
        ]
        .iter()
        .any(|b| v.eq_ignore_ascii_case(b))
}

/// Compares a value with the answers a question has. A question with no list accepts anything.
pub fn judge(value: &str, field: &Field) -> Answer {
    if is_blank(value) {
        return Answer::Blank;
    }
    let value = value.trim();
    // SAS and Stata write "." for a missing value. In InterVA5's own coding it is an answer.
    if value == "." && !field.codes.contains(&".") {
        return Answer::Blank;
    }
    match field.kind {
        Kind::Other => Answer::Code,
        Kind::Number => {
            if number(value).is_some() || code_of(value, &["dk", "ref"]).is_some() {
                Answer::Code
            } else {
                Answer::Unknown
            }
        }
        Kind::One => one(value, field),
        Kind::Many => {
            if field.codes.is_empty() {
                return Answer::Code;
            }
            // One answer of several words, "Do not know", before several answers.
            match one(value, field) {
                Answer::Unknown if answers(value).all(|p| one(p, field) != Answer::Unknown) => {
                    Answer::Code
                }
                whole => whole,
            }
        }
    }
}

/// The answers in a cell that can hold several.
fn answers(value: &str) -> impl Iterator<Item = &str> {
    value.split([' ', ',', ';']).filter(|p| !p.is_empty())
}

/// The number a cell holds. In many countries a comma stands before the decimals, "65,0", and a
/// narrow space between the thousands, "23 741". "23,741" could be either, so AVA asks.
pub(crate) fn number(value: &str) -> Option<f64> {
    if let Ok(v) = value.parse::<f64>() {
        return Some(v).filter(|v| v.is_finite());
    }
    let figure = |t: &str| t.strip_prefix('-').is_some_and(digits) || digits(t);
    if let Some((whole, part)) = value.split_once(',') {
        return (figure(whole) && digits(part) && (part.len() != 3 || whole.len() > 3))
            .then(|| format!("{whole}.{part}").parse().ok())?;
    }
    let mut groups = value.split([' ', '\u{a0}', '\u{202f}']);
    let first = groups.next().filter(|g| figure(g) && g.len() <= 4)?;
    let rest: Vec<&str> = groups.collect();
    let thousands = !rest.is_empty() && rest.iter().all(|g| digits(g) && g.len() == 3);
    thousands.then(|| (first.to_owned() + &rest.concat()).parse().ok())?
}

fn one(value: &str, field: &Field) -> Answer {
    if field.codes.is_empty() || field.codes.contains(&value) {
        return Answer::Code;
    }
    code_of(value, &field.codes).map_or(Answer::Unknown, Answer::Meant)
}

/// The code a value stands for, among those a question has. "2" for "no" and other numbers that
/// differ between countries are never guessed: the user is asked.
fn code_of(value: &str, codes: &[&'static str]) -> Option<&'static str> {
    let plain = plain(value);
    if let Some(code) = codes.iter().find(|c| self::plain(c) == plain) {
        return Some(code);
    }
    let meant: &[&str] = match plain.as_str() {
        "y" | "1" | "true" => &["yes", "y"],
        "yes" => &["yes", "y"],
        "n" | "0" | "false" => &["no", "n"],
        "no" => &["no", "n"],
        "dk" | "9" | "99" | "dontknow" | "doesnotknow" | "doesntknow" | "donotknow" | "unknown"
        | "dnk" => &["dk", "."],
        "ref" | "refused" | "refusedtoanswer" | "refuse" => &["ref", "."],
        "m" | "man" | "male" => &["male"],
        "f" | "woman" | "female" => &["female"],
        _ => &[],
    };
    codes
        .iter()
        .find(|c| meant.contains(*c))
        .copied()
        // "Don't know" is understood even where the form does not offer it.
        .or(match meant {
            ["dk", ..] => Some("dk"),
            ["ref", ..] => Some("ref"),
            _ => None,
        })
}

/// The code the user matched a value to, if any.
pub(crate) fn matched(user: &Corrections, value: &str, asked: &Field) -> Option<&'static str> {
    if user.answers.is_empty() {
        return None;
    }
    let value = value.trim().to_lowercase();
    let code = user
        .answers
        .get(&(asked.name.to_lowercase(), value.clone()))
        .or_else(|| user.answers.get(&("*".to_owned(), value)))?;
    asked.codes.iter().find(|c| *c == code).copied()
}

/// What a cell says, for the conversion.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Said {
    Blank,
    /// "Don't know" or "refused", in words.
    DontKnow,
    /// The answers chosen: bit `i` stands for the question's code `i`.
    Codes(u64),
    Number(f64),
    /// Something AVA cannot read as an answer to the question.
    Strange,
}

/// Codes that mean the question was asked and not answered.
fn no_answer(code: &str) -> bool {
    ["dk", "ref", "undetermined"]
        .iter()
        .any(|c| code.eq_ignore_ascii_case(c))
}

/// Reads one cell as an answer to its question, with what the user said values mean.
pub fn said(value: &str, field: &Field, user: &Corrections) -> Said {
    let value = value.trim();
    let bit = |code: &str| field.codes.iter().position(|c| *c == code);
    let code = match judge(value, field) {
        Answer::Blank => return Said::Blank,
        Answer::Meant(code) => matched(user, value, field).unwrap_or(code),
        Answer::Unknown => match matched(user, value, field) {
            Some(code) => code,
            None => return Said::Strange,
        },
        Answer::Code => value,
    };
    if code == "." {
        return Said::Blank;
    }
    if no_answer(code) {
        return Said::DontKnow;
    }
    if field.codes.is_empty() {
        return match number(code) {
            Some(v) => Said::Number(v),
            _ if code_of(code, &["dk", "ref"]).is_some() => Said::DontKnow,
            _ => Said::Strange,
        };
    }
    let mut chosen = 0;
    let mut unknown = false;
    for part in answers(code) {
        let part = match one(part, field) {
            Answer::Meant(code) => code,
            _ => part,
        };
        match bit(part) {
            _ if no_answer(part) => unknown = true,
            Some(i) => chosen |= 1 << i,
            None => return Said::Strange,
        }
    }
    match (chosen, unknown) {
        (0, true) => Said::DontKnow,
        (0, false) => Said::Strange,
        _ => Said::Codes(chosen),
    }
}

/// What a cell says in a column that holds one choice of a question with many answers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tick {
    Blank,
    Yes,
    No,
    /// Something AVA cannot read as "chosen" or "not chosen".
    Strange,
}

/// Reads one cell of a column that holds one choice, `code`. "Yes" and "no" can be written in every
/// way they can be elsewhere, "1.0" included; some programs write the choice itself.
pub fn tick(value: &str, code: &str) -> Tick {
    let value = value.trim();
    if is_blank(value) || value == "." {
        return Tick::Blank;
    }
    if plain(value) == plain(code) {
        return Tick::Yes;
    }
    match code_of(value, &["yes", "no"]) {
        Some("yes") => Tick::Yes,
        Some("no") => Tick::No,
        // "Don't know" and "refused" say nothing about this choice.
        Some(_) => Tick::Blank,
        None => Tick::Strange,
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// The value in small letters, without what only separates words: "Family member" and
/// "family_member" agree. Programs that take a column of codes for numbers write 1 as "1.0". Every
/// other mark stays, because it can change what is meant: "-1" is not 1, and "yes?" is not yes.
pub(crate) fn plain(value: &str) -> String {
    let whole = value.strip_suffix(".0");
    let value = whole.filter(|v| digits(v)).unwrap_or(value);
    let number = value.contains(|c: char| c.is_numeric());
    let between = |c: char| c.is_whitespace() || c == '_';
    let in_words = |c: char| matches!(c, '-' | '.' | '\'' | '’' | '/');
    value
        .chars()
        .filter(|c| !between(*c) && (number || !in_words(*c)))
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instrument::by_id;

    fn judged(name: &str, value: &str) -> Answer {
        let i = by_id("who2016").unwrap();
        judge(value, &i.fields[i.field(name).unwrap()])
    }

    #[test]
    fn codes_and_other_spellings() {
        assert_eq!(judged("id10019", "female"), Answer::Code);
        assert_eq!(judged("id10019", "Female"), Answer::Meant("female"));
        assert_eq!(judged("id10019", "M"), Answer::Meant("male"));
        assert_eq!(judged("id10077", "1"), Answer::Meant("yes"));
        assert_eq!(judged("id10077", "Doesn't know"), Answer::Meant("dk"));
        assert_eq!(judged("id10077", "1.0"), Answer::Meant("yes"));
        assert_eq!(judged("id10077", "2"), Answer::Unknown);
        assert_eq!(judged("id10019", "dk"), Answer::Meant("dk"));
        for nothing in ["NaN", ".", "#NULL!", "\\N"] {
            assert_eq!(judged("id10077", nothing), Answer::Blank, "{nothing}");
        }
        // A sign or a mark can change what is meant, so AVA asks.
        for value in ["-1", "+1", "-1.0", "(1)", "1?", "yes?", "-0", "!no", "1-1"] {
            assert_eq!(judged("id10077", value), Answer::Unknown, "{value}");
        }
        assert_eq!(
            judged("id10008", "Family member"),
            Answer::Meant("family_member")
        );
    }

    #[test]
    fn a_choice_with_its_own_column() {
        for yes in ["1", "1.0", "Yes", "TRUE", " y ", "face", "Face"] {
            assert_eq!(tick(yes, "face"), Tick::Yes, "{yes}");
        }
        for no in ["0", "0.0", "no", "False"] {
            assert_eq!(tick(no, "face"), Tick::No, "{no}");
        }
        for nothing in ["", "NaN", ".", "dk"] {
            assert_eq!(tick(nothing, "face"), Tick::Blank, "{nothing}");
        }
        for value in ["X", "2", "trunk", "-1"] {
            assert_eq!(tick(value, "face"), Tick::Strange, "{value}");
        }
        assert_eq!(tick("dk", "dk"), Tick::Yes);
    }

    #[test]
    fn what_a_cell_says() {
        let i = by_id("who2016").unwrap();
        let say = |name: &str, value: &str| {
            let f = &i.fields[i.field(name).unwrap()];
            match said(value, f, &Corrections::default()) {
                Said::Codes(m) => (0..f.codes.len())
                    .filter(|b| m & (1 << b) != 0)
                    .map(|b| f.codes[b])
                    .collect::<Vec<_>>()
                    .join("+"),
                other => format!("{other:?}"),
            }
        };
        assert_eq!(say("id10077", " YES "), "yes");
        assert_eq!(say("id10077", "Refused"), "DontKnow");
        assert_eq!(say("id10077", "perhaps"), "Strange");
        assert_eq!(say("id10019", "undetermined"), "DontKnow");
        // In a converted file "." is how "missing" is written, not an answer.
        let five = by_id("interva5").unwrap();
        assert_eq!(
            said(".", &five.fields[0], &Corrections::default()),
            Said::Blank
        );
        assert_eq!(say("id10235", "face trunk"), "face+trunk");
        // Each answer is matched as one alone would be, whatever its capitals.
        assert_eq!(say("id10235", "Face Trunk"), "face+trunk");
        assert_eq!(say("id10235", "FACE, trunk;"), "face+trunk");
        assert_eq!(say("id10235", "Face elbow"), "Strange");
        assert_eq!(say("id10173", "Stridor GRUNTING"), "stridor+grunting");
        assert_eq!(say("id10235", "DK"), "DontKnow");
        assert_eq!(say("id10235", "Don't know"), "DontKnow");
        assert_eq!(say("id10120", "14.0"), "Number(14.0)");
        assert_eq!(say("ageindays", "NaN"), "Blank");
        assert_eq!(say("ageindays", "soon"), "Strange");
    }

    #[test]
    fn numbers() {
        assert_eq!(judged("age_adult", "63"), Answer::Code);
        assert_eq!(judged("age_adult", "yes"), Answer::Unknown);
        for (text, v) in [
            ("65,0", 65.0),
            ("0,25", 0.25),
            ("-3,5", -3.5),
            ("23741,000", 23_741.0),
            ("23 741", 23_741.0),
            ("1\u{202f}023\u{a0}741", 1_023_741.0),
        ] {
            assert_eq!(number(text), Some(v), "{text}");
        }
        for text in [
            "23,741",
            "1,2,3",
            "2 3",
            "12345 678",
            "inf",
            "1,x",
            ",5",
            "",
        ] {
            assert_eq!(number(text), None, "{text}");
        }
        // The ages the form works out are numbers too.
        assert_eq!(judged("ageindays", "#REF!"), Answer::Unknown);
    }
}
