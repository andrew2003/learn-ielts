// Each test file uses a different part of these helpers.
#![allow(dead_code)]

use learning::practice::ActiveExam;
use serde_json::{Value, json};
use uuid::Uuid;

use super::dictionary::load_fixtures;
use super::{Api, Reply};

pub const CARDS: &str = "/api/v1/cards";

/// An API with the sample dictionary and no exam open.
pub async fn api() -> Api {
    let api = Api::new().await;
    api.practice.answer(Ok(ActiveExam::default()));
    load_fixtures(&api.db.pool, api.now()).await;
    api
}

pub fn key() -> String {
    Uuid::now_v7().to_string()
}

/// `POST path` with a fresh `Idempotency-Key`.
pub async fn post(api: &Api, user_id: Uuid, path: &str, body: &Value) -> Reply {
    api.post_as(user_id, path, body, Some(&key())).await
}

pub async fn patch(api: &Api, user_id: Uuid, path: &str, body: &Value) -> Reply {
    api.patch_as(user_id, path, body, Some(&key())).await
}

pub async fn delete(api: &Api, user_id: Uuid, path: &str) -> Reply {
    api.delete_as(user_id, path, Some(&key())).await
}

/// A card that did not exist: `201`; the card.
pub async fn make(api: &Api, user_id: Uuid, body: Value) -> Value {
    let reply = post(api, user_id, CARDS, &body).await;
    assert_eq!(reply.status, 201, "{}", reply.text());
    reply.json()
}

pub async fn word(api: &Api, user_id: Uuid, headword: &str) -> Value {
    make(api, user_id, json!({"headword": headword})).await
}

pub fn path(card: &Value) -> String {
    format!("{CARDS}/{}", card["id"].as_str().unwrap())
}

pub async fn read(api: &Api, user_id: Uuid, card: &Value) -> Value {
    let reply = api.get_as(user_id, &path(card)).await;
    assert_eq!(reply.status, 200, "{}", reply.text());
    reply.json()
}

/// The entry of `field` in `fields`, when the card has one.
pub fn field<'a>(card: &'a Value, name: &str) -> Option<&'a Value> {
    card["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["field"] == name)
}

/// The codes of a `422`, as `(field, code)`.
pub fn errors(reply: &Reply) -> Vec<(String, String)> {
    assert_eq!(reply.status, 422, "{}", reply.text());
    reply.json()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| {
            (
                error["field"].as_str().unwrap().to_owned(),
                error["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

pub fn refused(reply: &Reply, field: &str, code: &str) {
    assert_eq!(errors(reply), [(field.to_owned(), code.to_owned())]);
}

/// A deck written straight into the table; `None` as owner is a system deck.
pub async fn deck(api: &Api, owner: Option<Uuid>) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO decks (id, user_id, kind, title, created_at, updated_at) \
         VALUES ($1, $2, $3, 'List', $4, $4)",
    )
    .bind(id)
    .bind(owner)
    .bind(if owner.is_some() { "user" } else { "system" })
    .bind(api.now())
    .execute(&api.db.pool)
    .await
    .unwrap();
    id
}
