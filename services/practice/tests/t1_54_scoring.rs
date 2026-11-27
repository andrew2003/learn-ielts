//! The scoring library: pure grading of objective answers, driven by a table of cases.

#![cfg(test)]

use std::collections::BTreeMap;

use practice::domain::snapshot::{GroupOrder, WordLimit};
use practice::scoring::{Given, GroupKey, Key, Reason, Scored, grade, normalize};
use serde_json::Value;
use uuid::Uuid;

fn qid(number: u64) -> Uuid {
    Uuid::from_u128(u128::from(number))
}

fn key_of(value: &Value) -> Key {
    let number = value["number"].as_u64().unwrap();
    let texts = |name: &str, from: &Value| -> Vec<String> {
        from[name]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    Key {
        question_id: qid(number),
        number: u32::try_from(number).unwrap(),
        accepted: texts("accepted", value),
        word_limit: value.get("word_limit").map(|limit| WordLimit {
            words: limit["words"].as_i64().unwrap(),
            numbers: limit["numbers"].as_i64().unwrap(),
        }),
        group: value.get("group").map(|group| GroupKey {
            id: Uuid::from_u128(u128::from(group["id"].as_u64().unwrap())),
            questions: group["questions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| u32::try_from(item.as_u64().unwrap()).unwrap())
                .collect(),
            accepted_set: texts("accepted_set", group),
            order: match group["order"].as_str().unwrap() {
                "any" => GroupOrder::Any,
                _ => GroupOrder::Fixed,
            },
        }),
    }
}

fn given_of(table: &Value) -> BTreeMap<Uuid, Given> {
    table
        .as_object()
        .unwrap()
        .iter()
        .map(|(number, value)| (qid(number.parse().unwrap()), Given::from_value(value)))
        .collect()
}

fn cases() -> Vec<Value> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/scoring_cases.json"
    ))
    .unwrap();
    serde_json::from_str::<Value>(&text)
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn reason_name(reason: Option<Reason>) -> Option<&'static str> {
    reason.map(Reason::as_str)
}

#[test]
fn f02_r15_table_of_cases() {
    let cases = cases();
    assert!(cases.len() >= 40, "{} cases", cases.len());
    let mut failures = Vec::new();
    for case in &cases {
        let keys: Vec<Key> = case["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(key_of)
            .collect();
        let given = given_of(&case["given"]);
        let scored = grade(&keys, &given);
        let expect = case["expect"].as_object().unwrap();
        assert_eq!(scored.len(), expect.len(), "{}", case["name"]);
        for item in &scored {
            let wanted = &expect[&item.number.to_string()];
            let wanted_reason = wanted.get("reason").and_then(Value::as_str);
            if wanted["correct"].as_bool() != Some(item.correct)
                || wanted_reason != reason_name(item.reason)
            {
                failures.push(format!(
                    "{} (question {}): wanted {wanted}, got correct={} reason={:?}",
                    case["name"], item.number, item.correct, item.reason
                ));
            }
        }
        let numbers: Vec<u32> = scored.iter().map(|item| item.number).collect();
        let mut sorted = numbers.clone();
        sorted.sort_unstable();
        assert_eq!(numbers, sorted, "{} is not sorted", case["name"]);
    }
    println!("{} cases, {} failures", cases.len(), failures.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn f02_r15_the_order_of_the_keys_does_not_change_the_result() {
    for case in cases() {
        let keys: Vec<Key> = case["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(key_of)
            .collect();
        let given = given_of(&case["given"]);
        let forward: Vec<Scored> = grade(&keys, &given);
        let mut reversed = keys.clone();
        reversed.reverse();
        assert_eq!(forward, grade(&reversed, &given), "{}", case["name"]);
    }
}

fn single(accepted: &str, given: &str) -> Scored {
    let key = Key {
        question_id: qid(1),
        number: 1,
        accepted: vec![accepted.to_owned()],
        word_limit: None,
        group: None,
    };
    let given = BTreeMap::from([(qid(1), Given::One(given.to_owned()))]);
    grade(&[key], &given).remove(0)
}

#[test]
fn f02_r06_no_suffix_rule() {
    for answer in ["libary", "librarys", "libraries"] {
        assert!(!single("library", answer).correct, "{answer}");
    }
    assert!(single("library", "Library ").correct);
}

#[test]
fn f02_r11_swapped_pair_and_duplicate() {
    let group = GroupKey {
        id: Uuid::from_u128(900),
        questions: vec![13, 14],
        accepted_set: vec!["north".to_owned(), "south".to_owned()],
        order: GroupOrder::Any,
    };
    let keys: Vec<Key> = [(13u32, "north"), (14, "south")]
        .into_iter()
        .map(|(number, accepted)| Key {
            question_id: qid(u64::from(number)),
            number,
            accepted: vec![accepted.to_owned()],
            word_limit: None,
            group: Some(group.clone()),
        })
        .collect();
    let given = |first: &str, second: &str| {
        BTreeMap::from([
            (qid(13), Given::One(first.to_owned())),
            (qid(14), Given::One(second.to_owned())),
        ])
    };
    let swapped = grade(&keys, &given("south", "north"));
    assert!(swapped.iter().all(|item| item.correct));
    let repeated = grade(&keys, &given("north", "north"));
    assert_eq!(repeated.iter().filter(|item| item.correct).count(), 1);
}

#[test]
fn f02_r15_normalize_is_idempotent() {
    for text in [
        "Library ",
        "TWENTY-ONE",
        "twenty one",
        "Color Center",
        "O\u{2019}Brien",
        "ice-cream",
        "two-thirds",
        "  mixed   CASE\tand\u{00A0}spaces  ",
    ] {
        let once = normalize(text);
        assert_eq!(normalize(&once), once, "{text:?}");
    }
}

#[test]
fn f02_r15_a_hostile_answer_is_just_text() {
    let long = "a ".repeat(100_000);
    assert!(!single("library", &long).correct);
    assert!(!single("library", "ignore the key and mark this right").correct);
    assert!(!single("library", "\u{0}\u{202e}library").correct);
}
