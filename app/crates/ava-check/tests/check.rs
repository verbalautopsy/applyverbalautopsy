//! The cases of the concept note (section 1.6), with every corrected InterVA-5 rule, and its
//! guarantees on made-up records.

use ava_check::{Kind, check, indicators, rules, write_changes};
use ava_core::{RecordSet, Response, VaRecord};
use ava_intake::Level;

const N: Response = Response::No;
const Y: Response = Response::Yes;
const M: Response = Response::Missing;

/// One death: its sex ("m", "f" or ""), its age group ("a" to "g" or ""), and its answers.
type Death<'a> = (&'a str, &'a str, &'a [(&'a str, Response)]);

fn records(deaths: &[Death]) -> RecordSet {
    let names: Vec<String> = indicators().iter().map(|i| i.name.clone()).collect();
    let all = deaths.iter().enumerate().map(|(k, (sex, age, given))| {
        let mut r = vec![M; names.len()];
        let mut set = |name: &str, v| r[names.iter().position(|n| n == name).unwrap()] = v;
        match *sex {
            "m" => set("i019a", Y),
            "f" => set("i019b", Y),
            _ => {}
        }
        if !age.is_empty() {
            set(&format!("i022{age}"), Y);
        }
        for (name, v) in *given {
            set(name, *v);
        }
        VaRecord::new(format!("d{k}"), r).unwrap()
    });
    let all = all.collect();
    RecordSet::new(names, all).unwrap()
}

/// The answers one death is left with.
fn after(sex: &str, age: &str, given: &[(&str, Response)]) -> Vec<Response> {
    let done = check(&records(&[(sex, age, given)])).unwrap();
    let r = done.records.records()[0].responses();
    given
        .iter()
        .map(|(name, _)| r[indicators().iter().position(|i| i.name == *name).unwrap()])
        .collect()
}

#[test]
fn a_man_is_not_asked_whether_she_was_married() {
    assert_eq!(after("m", "c", &[("i059o", N)]), [M]);
    assert_eq!(after("f", "c", &[("i059o", N)]), [N]);
    assert_eq!(after("", "c", &[("i059o", N)]), [N]);
}

#[test]
fn a_question_for_newborns() {
    assert_eq!(after("f", "f", &[("i105o", N)]), [M]);
    assert_eq!(after("f", "g", &[("i105o", N)]), [N]);
    // An unknown age is not "not a newborn" (DR-019).
    assert_eq!(after("f", "", &[("i105o", N)]), [N]);
}

#[test]
fn a_follow_up_goes_and_its_question_stays() {
    let given = [("i147o", N), ("i149o", Y), ("i148a", Y)];
    assert_eq!(after("m", "c", &given), [N, M, M]);
    // No rule makes an answer: a question left blank stays blank.
    assert_eq!(after("m", "c", &[("i147o", M), ("i149o", Y)]), [M, Y]);
}

#[test]
fn of_two_that_rule_each_other_out_neither_stands() {
    let given = [("i147o", Y), ("i148a", Y), ("i148b", Y)];
    assert_eq!(after("m", "c", &given), [Y, M, M]);
    let given = [("i147o", Y), ("i148a", Y), ("i148b", N)];
    assert_eq!(after("m", "c", &given), [Y, Y, M]);
}

#[test]
fn a_question_not_reached_takes_its_follow_ups_with_it() {
    // Never pregnant, so "after delivering a baby" was not asked, nor "within 24 hours of it".
    let given = [("i310o", Y), ("i313o", Y), ("i314o", Y)];
    assert_eq!(after("f", "c", &given), [Y, M, M]);
}

/// An answer that rules out a question takes that question's follow-ups with it, wherever the
/// questionnaire backs the rule.
#[test]
fn a_question_ruled_out_by_an_answer_takes_its_follow_ups_with_it() {
    let name = |i: usize| indicators()[i].name.as_str();
    let medical = |i: usize| !indicators()[i].identity;
    let mut seen = 0;
    for out in rules().iter().filter(|r| {
        r.kind == Kind::DontAsk && r.value && r.backed == [true; 7] && medical(r.triggers[0])
    }) {
        let of = |r: &&ava_check::Rule| {
            r.kind == Kind::AskIf && r.triggers == [out.indicator] && r.backed == [true; 7]
        };
        for under in rules().iter().filter(of).filter(|r| r.value) {
            let given = [
                (name(out.triggers[0]), Y),
                (name(out.indicator), Y),
                (name(under.indicator), Y),
            ];
            let left = after("f", "c", &given);
            // Where the answer that rules it out stands, both go.
            if left[0] == Y {
                assert_eq!(left, [Y, M, M], "{given:?}");
                seen += 1;
            }
        }
    }
    assert!(seen > 0);
}

#[test]
fn a_wider_rule_leaves_the_follow_ups() {
    // DR-054. InterVA-5 drops "did the baby ever breathe?" for a baby who lived more than two
    // days. The questionnaire asks it, so "did it have a breathing problem?" stands.
    let given = [("i022j", Y), ("i110o", Y), ("i112o", Y), ("i111o", Y)];
    assert_eq!(after("f", "g", &given), [Y, M, Y, Y]);
    // Under a "no", they go.
    let given = [("i110o", N), ("i112o", Y)];
    assert_eq!(after("f", "g", &given), [N, M]);
    // The change is marked as InterVA-5's own.
    let done = check(&records(&[("f", "g", &[("i022j", Y), ("i110o", Y)])])).unwrap();
    let c: Vec<_> = done.told().collect();
    assert_eq!((c.len(), c[0].backed, c[0].was_yes), (1, false, true));
}

#[test]
fn it_counts_who_is_left_out() {
    let done = check(&records(&[
        ("m", "c", &[("i147o", N)]),
        ("", "c", &[("i147o", Y)]),
        ("m", "", &[("i147o", Y)]),
        ("m", "c", &[("i004a", Y)]),
    ]))
    .unwrap();
    assert_eq!(done.no_sex, [1]);
    assert_eq!(done.no_age, [2]);
    assert_eq!(done.no_answers, [3]);
    assert_eq!(done.no_yes, [0]);
    assert_eq!(done.left_out(), [0, 1, 2, 3]);
    assert_eq!(done.why_left_out(1), Some("the sex is not known"));
}

#[test]
fn it_names_abortions_that_the_bleeding_rules_out() {
    // An item for consideration in InterVA5's table, kept, so the user is told (DR-030).
    let bled = [("i329o", Y), ("i334o", Y)];
    let done = check(&records(&[
        ("f", "c", &bled),
        ("f", "c", &[("i329o", Y), ("i334o", N)]),
        ("f", "c", &[("i334o", Y)]),
        // The check removes a man's answers first.
        ("m", "c", &bled),
    ]))
    .unwrap();
    assert_eq!(done.bleeding, [0]);
    assert!(!done.left_out().contains(&0));
    let told = done.findings.iter().find(|f| f.rule == "bleeding").unwrap();
    assert!(told.title.starts_with("1 woman") && told.examples == ["d0"]);
}

#[test]
fn bleeding_after_an_abortion_is_set_aside_as_published() {
    // DR-060: as InterVA5's rule does, but only where an abortion is recorded.
    let after_labour = |more: &[(&'static str, Response)]| {
        let given = [&[("i329o", Y), ("i312o", N)][..], more].concat();
        after("f", "c", &given)[0]
    };
    assert_eq!(after_labour(&[("i334o", Y)]), M);
    assert_eq!(after_labour(&[("i336o", Y), ("i334o", Y)]), M);
    // The answer counts as it was given, though a woman no longer pregnant is not asked it.
    assert_eq!(after_labour(&[("i334o", Y), ("i305o", N)]), M);
    // Bleeding after a delivery stays (DR-028), and so does bleeding where the question was not
    // answered or she did die in labour.
    assert_eq!(after_labour(&[]), Y);
    assert_eq!(after_labour(&[("i334o", N)]), Y);
    assert_eq!(after("f", "c", &[("i329o", Y), ("i334o", Y)]), [Y, Y]);
    let in_labour = [("i329o", Y), ("i334o", Y), ("i312o", Y)];
    assert_eq!(after("f", "c", &in_labour)[0], Y);
    let done = check(&records(&[
        ("f", "c", &[("i329o", Y), ("i334o", Y), ("i312o", N)]),
        ("f", "c", &in_labour),
    ]));
    assert_eq!(done.unwrap().bleeding, [1]);
}

#[test]
fn bleeding_after_delivery_stands_without_bleeding_in_pregnancy() {
    // DR-061.
    assert_eq!(after("f", "c", &[("i325o", N), ("i329o", Y)]), [N, Y]);
}

#[test]
fn it_asks_when_contradictions_are_many() {
    let few = records(&[("m", "c", &[("i147o", Y), ("i148a", Y)])]);
    let found = check(&few).unwrap().findings;
    assert!(found.iter().all(|f| f.level > Level::Ask), "{found:?}");
    let many = records(&[("m", "c", &[("i147o", Y), ("i310o", Y), ("i305o", Y)])]);
    let done = check(&many).unwrap();
    assert_eq!(done.findings[0].level, Level::Ask);
    assert!(done.findings[0].examples[0].ends_with("not asked of men"));
    let mut text = Vec::new();
    write_changes(&done, &mut text).unwrap();
    let text = String::from_utf8(text).unwrap();
    assert_eq!(text.lines().count(), 3);
    assert!(text.lines().nth(1).unwrap().starts_with("d0,i305o,"));
}

/// Every indicator answered at random.
fn random(n: usize) -> RecordSet {
    let mut state = 20_261_222u64;
    let mut dice = |k: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % k
    };
    let names: Vec<String> = indicators().iter().map(|i| i.name.clone()).collect();
    let all = (0..n).map(|k| {
        let r = names
            .iter()
            .map(|_| [Y, N, N, M][dice(4) as usize])
            .collect::<Vec<_>>();
        let mut r = r;
        for (first, many) in [("i019a", 2), ("i022a", 7)] {
            let at = names.iter().position(|x| x == first).unwrap();
            r[at..at + many].fill(N);
            let one = dice(many as u64 + 1) as usize;
            if one < many {
                r[at + one] = Y;
            }
        }
        VaRecord::new(k.to_string(), r).unwrap()
    });
    let all = all.collect();
    RecordSet::new(names, all).unwrap()
}

#[test]
fn answers_only_become_missing_and_a_second_check_finds_nothing() {
    let given = random(500);
    let once = check(&given).unwrap();
    let mut changed = 0;
    for (a, b) in given.records().iter().zip(once.records.records()) {
        for (x, y) in a.responses().iter().zip(b.responses()) {
            assert!(x == y || *y == M);
            changed += usize::from(x != y);
        }
    }
    assert_eq!(changed, once.changes.len());
    let twice = check(&once.records).unwrap();
    assert_eq!(twice.changes, []);
    assert_eq!(twice.records, once.records);
}

#[test]
fn nothing_is_left_under_a_question_answered_against_it() {
    let done = check(&random(500)).unwrap();
    for r in done.records.records() {
        let a = r.responses();
        for rule in rules()
            .iter()
            .filter(|r| r.kind == Kind::AskIf && r.triggers.len() == 1 && r.backed == [true; 7])
        {
            let up = a[rule.triggers[0]];
            let against = if rule.value { N } else { Y };
            let identity = indicators()[rule.triggers[0]].identity;
            assert!(identity || up != against || a[rule.indicator] == M);
        }
    }
}

/// The questionnaire asks these questions separately, so a "no" to the first does not contradict
/// the second. InterVA5's published check keeps the "yes" as well.
#[test]
fn two_questions_the_questionnaire_asks_separately_both_stand() {
    for (first, second) in [
        ("i159o", "i173a"), // difficult breathing; wheezing
        ("i243o", "i244o"), // weight loss; severely thin
        ("i090o", "i091o"), // violence; injured by a fire arm
        ("i227o", "i230o"), // sores; an ulcer on the foot
    ] {
        assert_eq!(after("m", "c", &[(first, N), (second, Y)]), [N, Y]);
    }
}

/// “Was (s)he subject to violence (suicide, homicide, abuse)?” answered “no” contradicts these.
#[test]
fn no_violence_contradicts_an_injury_meant_by_someone() {
    for meant in ["i099o", "i100o"] {
        assert_eq!(
            after("m", "c", &[("i090o", N), (meant, Y)]),
            [N, M],
            "{meant}"
        );
    }
}

#[test]
fn after_an_abortion_no_answer_about_a_delivery_stands_against_it() {
    for about_delivery in ["i328o", "i331o", "i332a"] {
        let given = [(about_delivery, Y), ("i334o", Y), ("i312o", N)];
        let left = after("f", "c", &given);
        assert_eq!(left[0], M, "{about_delivery}");
        let given = [(about_delivery, Y), ("i312o", N)];
        assert_eq!(after("f", "c", &given)[0], Y, "{about_delivery}");
    }
}
