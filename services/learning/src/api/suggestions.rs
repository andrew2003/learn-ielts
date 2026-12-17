//! `GET /api/v1/collocations/suggestions` (F07-R17, F07-R22). It shows meanings, so it is closed
//! while the learner has any exam open. Sentences and phrases are never logged.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use super::caller::UserCaller;
use super::cards::words_open;
use super::error::ApiResult;
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::collocation_source::{ATTRIBUTION, SOURCE};
use crate::store::suggestions::{self as store, Suggestion};

/// Lessons of this many of the latest graded attempts are read.
const RECENT_ATTEMPTS: i64 = 3;
const MAX_ITEMS: i64 = 30;

fn item_json(found: &Suggestion) -> Value {
    json!({
        "phrase": found.phrase,
        "pattern": found.pattern,
        "meaning_vi": found.meaning_vi,
        "l1_match": found.l1_match,
        "evidence": found.evidence,
        "source_ref": {"section_id": found.section_id, "sentence_id": found.sentence_id},
        "flags": found.flags,
    })
}

pub async fn list(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let user_id = caller.user_id;
    words_open(&state, user_id).await?;
    let mut conn = state.pool.acquire().await?;
    // With nothing to check a phrase against, no lesson is read.
    let listed = store::has_source(&mut conn, SOURCE)
        .await
        .map_err(store_error)?;
    if listed {
        store::queue_recent(&mut conn, user_id, RECENT_ATTEMPTS, state.clock.now())
            .await
            .map_err(store_error)?;
    }
    let found = store::latest(&mut conn, user_id, MAX_ITEMS)
        .await
        .map_err(store_error)?;
    let pending = store::any_pending(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let items: Vec<Value> = found.iter().map(item_json).collect();
    let attribution = (!items.is_empty()).then_some(ATTRIBUTION);
    let body = json!({"items": items, "pending": pending, "attribution": attribution});
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
