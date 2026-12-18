//! `GET` and `POST /api/v1/grammar/placement` (F08-R05): a short level check whose result only
//! decides where the next new lesson starts. It never blocks a topic. The questions are stored
//! on the first read; answers are graded and thrown away (only counts are stored, nothing is
//! logged but ids).

use std::collections::HashSet;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::body::{parse_object, read_body};
use super::caller::UserCaller;
use super::cards::{refused, write};
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_sessions::{exercise_json, internal, now_of};
use super::reply::Reply;
use crate::app::AppState;
use crate::grammar::grade;
use crate::grammar::placement::{self, LevelScore, MIN_QUESTIONS};
use crate::store::grammar_placement::{self as store, Placement};

fn not_enough() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "NOT_ENOUGH_EXERCISES",
        "Not enough exercises",
    )
    .with_detail("There are too few exercises for the level check yet.")
}

fn level_json(placement: &Placement) -> Value {
    if placement.state == "done" {
        json!(placement.level)
    } else {
        Value::Null
    }
}

async fn questions_json(
    conn: &mut PgConnection,
    user_id: Uuid,
    ids: &[Uuid],
) -> ApiResult<Vec<Value>> {
    let questions = store::questions(conn, user_id, ids)
        .await
        .map_err(store_error)?;
    questions
        .iter()
        .map(|question| exercise_json(user_id, question))
        .collect()
}

async fn read(state: &AppState, user_id: Uuid) -> ApiResult<Reply> {
    let mut conn = state.pool.acquire().await?;
    let mut found = store::find(&mut conn, user_id).await.map_err(store_error)?;
    if found.is_none() {
        let candidates = store::candidates(&mut conn, user_id)
            .await
            .map_err(store_error)?;
        let picked = placement::pick_questions(&candidates, user_id);
        if picked.len() < MIN_QUESTIONS {
            return Err(not_enough());
        }
        store::insert_if_absent(&mut conn, user_id, "not_done", &picked, now_of(state))
            .await
            .map_err(store_error)?;
        found = store::find(&mut conn, user_id).await.map_err(store_error)?;
    }
    let found = found.ok_or_else(internal)?;
    let questions = if found.state == "not_done" {
        questions_json(&mut conn, user_id, &found.question_ids).await?
    } else {
        Vec::new()
    };
    Ok(Reply::json(
        StatusCode::OK,
        json!({
            "state": found.state,
            "level": level_json(&found),
            "questions": questions,
        }),
    ))
}

/// `GET /api/v1/grammar/placement`.
pub async fn get(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    Ok(read(&state, caller.user_id).await?.into_response())
}

enum Request {
    Skip,
    Answers(Vec<(Uuid, Value)>),
}

fn request(bytes: &[u8]) -> ApiResult<Request> {
    let map = parse_object(bytes, &["skip", "answers"])?;
    match (map.get("skip"), map.get("answers")) {
        (Some(Value::Bool(true)), None) => Ok(Request::Skip),
        (None, Some(Value::Array(items))) => {
            if items.is_empty() || items.len() > 20 {
                return Err(refused("answers", "INVALID"));
            }
            let mut given = Vec::with_capacity(items.len());
            for item in items {
                let Value::Object(entry) = item else {
                    return Err(refused("answers", "INVALID"));
                };
                if entry
                    .keys()
                    .any(|key| key != "exercise_id" && key != "value")
                {
                    return Err(refused("answers", "INVALID"));
                }
                let id = entry
                    .get("exercise_id")
                    .and_then(Value::as_str)
                    .and_then(|text| Uuid::parse_str(text).ok())
                    .ok_or_else(|| refused("answers", "INVALID"))?;
                let value = entry
                    .get("value")
                    .filter(|value| matches!(value, Value::String(_) | Value::Array(_)))
                    .ok_or_else(|| refused("answers", "INVALID"))?;
                given.push((id, value.clone()));
            }
            Ok(Request::Answers(given))
        }
        (Some(_), Some(_)) => Err(refused("body", "INVALID")),
        (Some(_), None) => Err(refused("skip", "INVALID")),
        (None, Some(_)) => Err(refused("answers", "INVALID")),
        (None, None) => Err(refused("body", "EMPTY")),
    }
}

async fn place(state: &AppState, user_id: Uuid, bytes: &[u8]) -> ApiResult<Reply> {
    let request = request(bytes)?;
    let now = now_of(state);
    let mut tx = state.pool.begin().await?;
    if matches!(request, Request::Skip) {
        store::insert_if_absent(&mut tx, user_id, "skipped", &[], now)
            .await
            .map_err(store_error)?;
    }
    let found = store::lock(&mut tx, user_id).await.map_err(store_error)?;
    let Some(found) = found else {
        return Err(refused("answers", "NOT_IN_PLACEMENT"));
    };
    if found.state != "not_done" {
        return Ok(Reply::json(
            StatusCode::OK,
            json!({"state": found.state, "level": level_json(&found)}),
        ));
    }
    let result = match request {
        Request::Skip => {
            store::finish(&mut tx, user_id, "skipped", None, (0, 0), now)
                .await
                .map_err(store_error)?;
            json!({"state": "skipped", "level": null})
        }
        Request::Answers(given) => {
            let shown = store::graded_questions(&mut tx, user_id, &found.question_ids)
                .await
                .map_err(store_error)?;
            let mut seen = HashSet::new();
            let mut right_ids = HashSet::new();
            for (exercise_id, value) in &given {
                if !found.question_ids.contains(exercise_id) {
                    return Err(refused("answers", "NOT_IN_PLACEMENT"));
                }
                if !seen.insert(*exercise_id) {
                    return Err(refused("answers", "DUPLICATE"));
                }
                let Some(question) = shown
                    .iter()
                    .find(|question| question.keyed.exercise_id == *exercise_id)
                else {
                    continue;
                };
                let read = grade::read_value(question.keyed.kind, value)
                    .map_err(|error| refused("answers", error.code()))?;
                if grade::is_correct(&read, &question.keyed.pieces, &question.keyed.accepted) {
                    right_ids.insert(*exercise_id);
                }
            }
            let scores: Vec<LevelScore> = (1..=placement::TOP_LEVEL)
                .map(|level| {
                    let here = shown.iter().filter(|question| question.level == level);
                    let asked = here.clone().count();
                    let right = here
                        .filter(|question| right_ids.contains(&question.keyed.exercise_id))
                        .count();
                    (level, asked, right)
                })
                .collect();
            let level = placement::level_of(&scores);
            let asked = i16::try_from(shown.len()).map_err(|_| internal())?;
            let correct = i16::try_from(right_ids.len()).map_err(|_| internal())?;
            store::finish(
                &mut tx,
                user_id,
                "done",
                Some(i16::from(level)),
                (asked, correct),
                now,
            )
            .await
            .map_err(store_error)?;
            json!({"state": "done", "level": level})
        }
    };
    tx.commit().await?;
    tracing::info!(
        placement_state = result["state"].as_str().unwrap_or(""),
        "grammar placement saved"
    );
    Ok(Reply::json(StatusCode::OK, result))
}

/// `POST /api/v1/grammar/placement`.
pub async fn post(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
    uri: Uri,
    body: Body,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let bytes = read_body(body).await?;
    let action = || async { place(&state, user_id, &bytes).await };
    write(
        &state,
        user_id,
        "POST",
        uri.path(),
        &headers,
        &bytes,
        action,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f08_r05_a_placement_request_is_skip_or_answers() {
        let id = Uuid::now_v7();
        assert!(matches!(request(br#"{"skip":true}"#), Ok(Request::Skip)));
        let good = format!(r#"{{"answers":[{{"exercise_id":"{id}","value":"a"}}]}}"#);
        assert!(matches!(request(good.as_bytes()), Ok(Request::Answers(_))));
        for bad in [
            "{}",
            r#"{"skip":false}"#,
            r#"{"skip":true,"answers":[]}"#,
            r#"{"answers":[]}"#,
            r#"{"answers":[{"exercise_id":"x","value":"a"}]}"#,
            r#"{"other":1}"#,
        ] {
            assert_eq!(
                request(bad.as_bytes()).err().map(|e| e.status()),
                Some(422),
                "{bad}"
            );
        }
    }
}
