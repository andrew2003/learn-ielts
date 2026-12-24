//! `snoozeNotification` (F15-R12): the delivered notification counts as opened and a copy of it
//! comes back half an hour later, under the same quiet hours and daily limit.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use time::Duration;

use super::body::{parse_id, read_body};
use super::caller::UserCaller;
use super::cards::write;
use super::error::{ApiError, ApiResult};
use super::errors::store_error;
use super::grammar_sessions::now_of;
use super::reply::Reply;
use crate::app::AppState;
use crate::store::notifications::{self, New};

pub const SNOOZE: Duration = Duration::minutes(30);

pub async fn snooze(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(notification_id): Path<String>,
    headers: HeaderMap,
    request_body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&notification_id)?;
    let user_id = caller.user_id;
    let bytes = read_body(request_body).await?;
    let path = format!("/api/v1/notifications/{id}/snooze");
    write(&state, user_id, "POST", &path, &headers, &bytes, || async {
        let now = now_of(&state);
        let mut tx = state.pool.begin().await?;
        let (group, kind, params, screen, target_id) =
            notifications::open_delivered(&mut tx, user_id, id, now)
                .await
                .map_err(store_error)?
                .ok_or_else(ApiError::not_found)?;
        let copy = New {
            id: state.ids.next_id(),
            user_id,
            group: &group,
            kind: &kind,
            params,
            screen: &screen,
            target_id,
            dedupe_key: format!("snooze:{id}"),
            deliver_at: now + SNOOZE,
        };
        notifications::insert(&mut tx, &copy, now)
            .await
            .map_err(store_error)?;
        tx.commit().await?;
        Ok(Reply::empty(StatusCode::NO_CONTENT))
    })
    .await
}
