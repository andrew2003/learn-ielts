//! The AI-written Listening Test of `tests/fixtures/ielts-ai-test-1`, as a model would read it
//! from its pages.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

pub fn fixture_file(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ielts-ai-test-1")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

/// The raw answers of the fixture with the variants the fixture says they split into.
pub fn fixture_answers() -> Vec<(i64, String, Vec<String>)> {
    fixture_file("answers.json")["answers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["number"].as_i64().unwrap(),
                a["raw"].as_str().unwrap().to_owned(),
                a["variants"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect(),
            )
        })
        .collect()
}

/// What a perfect reading of the fixture pages looks like in the model's shape.
pub fn fixture_reply() -> Value {
    let test = fixture_file("test.json");
    let answers = fixture_file("answers.json");
    let items = test["items"].as_array().unwrap();
    let groups: Vec<Value> = test["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let (first, last) = (
                g["first_question"].as_i64().unwrap(),
                g["last_question"].as_i64().unwrap(),
            );
            let questions: Vec<Value> = items
                .iter()
                .filter(|i| (first..=last).contains(&i["number"].as_i64().unwrap()))
                .map(|i| {
                    json!({"number": i["number"], "prompt": i["prompt"],
                        "options": i.get("options").cloned().unwrap_or(Value::Null)})
                })
                .collect();
            json!({"type": g["type"], "first_question": first, "last_question": last,
                "instruction": g["instruction"],
                "shared_text": g.get("shared_text").cloned().unwrap_or(Value::Null),
                "options": g["options"], "questions": questions})
        })
        .collect();
    let mut either: Map<String, Value> = Map::new();
    let mut rows = Vec::new();
    for a in answers["answers"].as_array().unwrap() {
        rows.push(json!({"number": a["number"], "raw": a["raw"]}));
        if let Some(id) = a["either_order_group"].as_str() {
            either
                .entry(id.to_owned())
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .unwrap()
                .push(a["number"].clone());
        }
    }
    json!({"groups": groups, "answers": rows, "either_order": either.into_values().collect::<Vec<_>>()})
}
