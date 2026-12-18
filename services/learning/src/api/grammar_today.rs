//! `GET /api/v1/grammar/today` (F08-R03): what to study in grammar today, with a reason for
//! each item. Every query carries the caller's `user_id`; no error code or count is logged.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use super::caller::UserCaller;
use super::error::ApiResult;
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::grammar_topics::{layout, title_json};
use super::reply::Reply;
use crate::app::AppState;
use crate::grammar::today::{self, Input, Item};
use crate::store::grammar::MapEntry;
use crate::store::grammar_placement;
use crate::store::grammar_sessions as sessions;

/// The items of today for the learner, built from the records.
pub(super) async fn items_of(
    state: &AppState,
    user_id: uuid::Uuid,
    now: time::OffsetDateTime,
) -> ApiResult<(
    Vec<Item>,
    Vec<MapEntry>,
    crate::identity::profile::LearnerProfile,
)> {
    let found = layout(state, user_id, now, true, None).await?;
    let mut conn = state.pool.acquire().await?;
    let placed = grammar_placement::effective_level(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let items = today::build(&Input {
        topics: &found.topics,
        repeated: &found.repeated,
        placed_level: i16::from(placed),
        now,
    });
    Ok((items, found.topics, found.profile))
}

pub async fn get(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let now = now_of(&state);
    let user_id = caller.user_id;
    let (items, topics, _) = items_of(&state, user_id, now).await?;
    let mut conn = state.pool.acquire().await?;
    let resume = sessions::resume(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let body_items: Vec<Value> = items
        .iter()
        .filter_map(|item| {
            let topic = topics.iter().find(|topic| topic.code == item.topic_code)?;
            Some(json!({
                "kind": item.kind.as_str(),
                "topic_code": item.topic_code,
                "title": title_json(topic),
                "mastery": item.mastery.map_or("not_started", |level| level.as_str()),
                "minutes": item.minutes,
                "reason": item.reason.to_json(),
            }))
        })
        .collect();
    let resume = match resume {
        Some(found) => json!({
            "session_id": found.session_id,
            "topic_code": found.topic_code,
            "step": found.step.as_str(),
        }),
        None => Value::Null,
    };
    Ok(Reply::json(
        StatusCode::OK,
        json!({"items": body_items, "resume": resume}),
    )
    .into_response())
}
