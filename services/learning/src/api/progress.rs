//! `GET /api/v1/progress/vocab` (F07-R13). Counts and rates of the learner's own word cards: no
//! word and no meaning, so it stays open during an exam.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use time::Duration;

use super::caller::UserCaller;
use super::error::ApiResult;
use super::errors::store_error;
use super::reply::Reply;
use crate::app::AppState;
use crate::store::progress as store;
use crate::vocab::progress::{RETENTION_DAYS, statistics};
use crate::vocab::schedule::local_date;

pub async fn vocab(State(state): State<Arc<AppState>>, caller: UserCaller) -> ApiResult<Response> {
    let user_id = caller.user_id;
    let now = state.clock.now();
    let since = local_date(now) - Duration::days(RETENTION_DAYS - 1);
    let mut conn = state.pool.acquire().await?;
    let words = store::words(&mut conn, user_id)
        .await
        .map_err(store_error)?;
    let counted = store::counted(&mut conn, user_id, since)
        .await
        .map_err(store_error)?;
    let body = statistics(&words, &counted, now);
    Ok(Reply::json(StatusCode::OK, body).into_response())
}
