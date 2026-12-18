//! `GET /api/v1/grammar/topics/{topic_code}/lesson`: the published lesson of a topic (F08-R01,
//! F08-R02). The body is built from the stored content with an allow-list, so a field added to
//! the stored content (such as a licence) never leaves by accident. The exercises come with a
//! session, never here.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use common::problem::Problem;
use serde::Deserialize;
use serde_json::{Value, json};

use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::store::grammar;

/// `GR-` and a level of 1 to 4, a dash and two digits.
pub fn is_topic_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    bytes.len() == 7
        && code.starts_with("GR-")
        && matches!(bytes[3], b'1'..=b'4')
        && bytes[4] == b'-'
        && bytes[5].is_ascii_digit()
        && bytes[6].is_ascii_digit()
}

#[derive(Deserialize)]
struct Text {
    vi: String,
    en: String,
}

impl Text {
    fn to_json(&self) -> Value {
        json!({"vi": self.vi, "en": self.en})
    }
}

#[derive(Deserialize)]
struct Example {
    sentence: String,
    #[serde(default)]
    translation_vi: Option<String>,
}

#[derive(Deserialize)]
struct Mistake {
    wrong: String,
    right: String,
    note: Text,
}

#[derive(Deserialize)]
struct Source {
    title: String,
    url: String,
}

#[derive(Deserialize)]
struct Stored {
    title: Text,
    examples: Vec<Example>,
    rule: Text,
    common_mistakes: Vec<Mistake>,
    use_task: Text,
    sources: Vec<Source>,
}

fn corrupt() -> ApiError {
    tracing::error!("a stored grammar lesson does not have the expected shape");
    ApiError::from(Problem::internal())
}

/// The lesson of the contract. `from_your_work` is false: this service holds no sentence of the
/// learner's own work that it may show.
pub fn lesson_json(
    topic_code: &str,
    level: i16,
    version: i32,
    origin: &str,
    content: &Value,
) -> ApiResult<Value> {
    let stored: Stored = serde_json::from_value(content.clone()).map_err(|_| corrupt())?;
    Ok(json!({
        "topic_code": topic_code,
        "version": version,
        "level": level,
        "title": stored.title.to_json(),
        "origin": origin,
        "examples": stored.examples.iter().map(|example| json!({
            "sentence": example.sentence,
            "translation_vi": example.translation_vi,
            "from_your_work": false,
        })).collect::<Vec<_>>(),
        "rule": stored.rule.to_json(),
        "common_mistakes": stored.common_mistakes.iter().map(|mistake| json!({
            "wrong": mistake.wrong,
            "right": mistake.right,
            "note": mistake.note.to_json(),
        })).collect::<Vec<_>>(),
        "use_task": stored.use_task.to_json(),
        "sources": stored.sources.iter().map(|source| json!({
            "title": source.title,
            "url": source.url,
        })).collect::<Vec<_>>(),
    }))
}

pub async fn get_lesson(
    State(state): State<Arc<AppState>>,
    _caller: UserCaller,
    Path(topic_code): Path<String>,
) -> ApiResult<Response> {
    if !is_topic_code(&topic_code) {
        return Err(ApiError::not_found());
    }
    let mut conn = state.pool.acquire().await?;
    let lesson = grammar::published_lesson(&mut conn, &topic_code)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let topic = grammar::topic(&mut conn, &topic_code)
        .await
        .map_err(store_error)?
        .ok_or_else(ApiError::not_found)?;
    let body = lesson_json(
        &topic_code,
        topic.level,
        lesson.version,
        lesson.origin.as_str(),
        &lesson.content,
    )?;
    Ok(Reply::json(StatusCode::OK, body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_r01_topic_codes_have_the_contract_shape() {
        assert!(is_topic_code("GR-2-04"));
        assert!(is_topic_code("GR-4-99"));
        for bad in [
            "GR-5-01", "GR-0-01", "gr-2-04", "GR-2-4", "GR-2-044", "", "GR-2-0é", "GR--2-04",
        ] {
            assert!(!is_topic_code(bad), "{bad}");
        }
    }
}
