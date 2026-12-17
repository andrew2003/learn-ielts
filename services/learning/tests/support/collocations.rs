// Each test file uses a different part of these helpers.
#![allow(dead_code)]

use serde_json::{Value, json};
use uuid::Uuid;

use super::cards::post;
use super::{Api, Reply};

pub const COLLOCATIONS: &str = "/api/v1/collocations";
pub const SESSIONS: &str = "/api/v1/collocations/sessions";

/// A phrase that did not exist: `201`; the collocation.
pub async fn add(api: &Api, user_id: Uuid, body: Value) -> Value {
    let reply = post(api, user_id, COLLOCATIONS, &body).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

/// A verb and noun phrase with the fields a test does not care about.
pub fn verb_noun(phrase: &str) -> Value {
    json!({"phrase": phrase, "pattern": "verb_noun", "meaning_vi": format!("ý là {phrase}")})
}

pub async fn start(api: &Api, user_id: Uuid) -> Value {
    let reply = post(api, user_id, SESSIONS, &json!({})).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

pub fn items(session: &Value) -> &[Value] {
    session["items"].as_array().unwrap()
}

/// The body that answers the step `item` is at.
pub fn answer_body(item: &Value, value: &str) -> Value {
    json!({
        "op_id": Uuid::now_v7(),
        "collocation_id": item["collocation_id"],
        "step": item["step"],
        "value": value,
        "elapsed_ms": 2000,
    })
}

pub fn answers_of(session: &Value) -> String {
    format!("{SESSIONS}/{}/answers", session["id"].as_str().unwrap())
}

pub async fn send(api: &Api, user_id: Uuid, session: &Value, body: &Value) -> Reply {
    post(api, user_id, &answers_of(session), body).await
}

/// Answers the step of `item`; the result.
pub async fn answer(api: &Api, user_id: Uuid, session: &Value, item: &Value, value: &str) -> Value {
    let reply = send(api, user_id, session, &answer_body(item, value)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// Takes a new phrase through notice, contrast, recall and produce, all answered well.
pub async fn learn(api: &Api, user_id: Uuid, session: &Value, item: &Value, phrase: &str) {
    let mut item = item.clone();
    loop {
        let value = match item["step"].as_str().unwrap() {
            "contrast" | "recall" | "revisit" => phrase.to_owned(),
            "produce" => format!("I {phrase} every day."),
            _ => String::new(),
        };
        let result = answer(api, user_id, session, &item, &value).await;
        assert_eq!(result["correct"], true, "{result}");
        if result["next"].is_null() {
            return;
        }
        item = result["next"].clone();
    }
}
