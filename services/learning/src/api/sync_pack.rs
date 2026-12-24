//! `GET /api/v1/sync/pack`: what a device needs to study without a network (F13-R02, F13-R03,
//! F13-R11): the cards due soonest, the grammar the learner is on with its answers, and the
//! errors that matter most. Closed during an exam. Nothing of it is logged.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::caller::UserCaller;
use super::cards::words_open;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar::lesson_json;
use super::grammar_sessions::{exercise_json, internal};
use super::patterns;
use super::reply::Reply;
use super::sync_changes::cards_with_sound;
use crate::app::AppState;
use crate::grammar::ExerciseKind;
use crate::store::card_audio as sounds;
use crate::store::grammar;
use crate::store::grammar_sessions::SessionExercise;
use crate::store::sync::{self, PackExercise};
use crate::sync::encode_cursor;

const CARDS: i64 = 200;
const TOPICS: i64 = 10;
const EXERCISES: i64 = 40;
const ERRORS: usize = 20;

/// The `OfflineExercise` of an exercise. The learner's id seeds the order of its choices, so a
/// pack that is asked for again has the same order.
fn offline_json(user_id: Uuid, found: PackExercise) -> ApiResult<Value> {
    let part = |key: &str| found.content.get(key).cloned().unwrap_or(Value::Null);
    let accepted = part("accepted");
    let explanation = part("explanation");
    let order_keys = match found.kind {
        ExerciseKind::Reorder => accepted
            .as_array()
            .map(|sentences| {
                sentences
                    .iter()
                    .filter_map(|sentence| sentence.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let shown = SessionExercise {
        exercise_id: found.exercise_id,
        kind: found.kind,
        origin: found.origin,
        content: found.content,
        order_keys,
    };
    let mut exercise = exercise_json(user_id, &shown)?;
    exercise["accepted"] = if accepted.is_null() {
        json!([])
    } else {
        accepted
    };
    exercise["explanation"] = explanation;
    Ok(exercise)
}

/// The topics to study, each with its lesson and exercises.
async fn grammar_of(conn: &mut PgConnection, user_id: Uuid) -> ApiResult<Vec<Value>> {
    let codes = sync::topics_to_study(conn, user_id, TOPICS)
        .await
        .map_err(store_error)?;
    let mut topics = Vec::with_capacity(codes.len());
    for code in codes {
        let lesson = grammar::published_lesson(conn, &code)
            .await
            .map_err(store_error)?
            .ok_or_else(internal)?;
        let topic = grammar::topic(conn, &code)
            .await
            .map_err(store_error)?
            .ok_or_else(internal)?;
        let exercises = sync::pack_exercises(conn, user_id, &code, EXERCISES)
            .await
            .map_err(store_error)?
            .into_iter()
            .map(|found| offline_json(user_id, found))
            .collect::<ApiResult<Vec<_>>>()?;
        topics.push(json!({
            "topic_code": code,
            "lesson": lesson_json(
                &code,
                topic.level,
                lesson.version,
                lesson.origin.as_str(),
                &lesson.content,
            )?,
            "exercises": exercises,
        }));
    }
    Ok(topics)
}

/// Names the contents of a pack. Left out is what changes by itself: when it was made, the
/// cursor, the signed links (the sounds that have one are named instead) and the priority of an
/// error pattern, which fades with time.
fn etag_of(pack: &Value, audio_ids: &[Uuid]) -> ApiResult<String> {
    let mut named = pack.clone();
    if let Some(object) = named.as_object_mut() {
        object.remove("generated_at");
        object.remove("cursor");
        object.insert("sounds".to_owned(), json!(audio_ids));
    }
    for card in named["cards"].as_array_mut().into_iter().flatten() {
        card["audio_uk_url"] = Value::Null;
        card["audio_us_url"] = Value::Null;
    }
    for detail in named["errors"].as_array_mut().into_iter().flatten() {
        if let Some(pattern) = detail["pattern"].as_object_mut() {
            pattern.remove("priority");
        }
    }
    let bytes = serde_json::to_vec(&named).map_err(|_| internal())?;
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("\"{hash}\""))
}

/// Whether `If-None-Match` names this pack.
fn has_it(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|list| {
            list.split(',')
                .any(|tag| tag.trim().trim_start_matches("W/") == etag)
        })
}

/// `GET /api/v1/sync/pack`.
pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    // Read before the cards: what changes while the pack is made comes again in the feed.
    let cursor = sync::head(&mut conn, user_id).await.map_err(store_error)?;
    let card_ids = sync::nearest_due(&mut conn, user_id, CARDS)
        .await
        .map_err(store_error)?;
    sounds::request(&mut conn, user_id, &card_ids, now)
        .await
        .map_err(store_error)?;
    let topics = grammar_of(&mut conn, user_id).await?;
    let mut sounded = cards_with_sound(&state, user_id, conn, &card_ids).await?;
    let cards: Vec<Value> = card_ids
        .iter()
        .filter_map(|card_id| sounded.cards.remove(card_id))
        .collect();
    let errors = patterns::open_details(&state, user_id, ERRORS).await?;
    let pack = json!({
        "generated_at": now.format(&Rfc3339).map_err(|_| internal())?,
        "cursor": encode_cursor(cursor),
        "cards": cards,
        "grammar": topics,
        "errors": errors,
    });
    let etag = etag_of(&pack, &sounded.audio_ids)?;
    let reply = if has_it(&headers, &etag) {
        Reply::empty(StatusCode::NOT_MODIFIED)
    } else {
        Reply::json(StatusCode::OK, pack)
    };
    Ok::<_, ApiError>(reply.with_header(header::ETAG, &etag).into_response())
}
