//! A person's own correction of an answer after the test is finished (F01-R08):
//! `PUT` and `DELETE /api/v1/questions/{question_id}/answer-override` and
//! `GET /api/v1/questions/{question_id}/answer-history`. Only the caller is affected.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::json;
use uuid::Uuid;

use super::body::{parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::{Call, Reply, run};
use super::views::rfc3339;
use crate::app::AppState;
use crate::domain::overrides;
use crate::store::Ctx;
use crate::store::overrides::{self as store, OverrideError, QuestionRef};

impl From<OverrideError> for ApiError {
    fn from(error: OverrideError) -> Self {
        match error {
            OverrideError::NothingToRemove => Self::not_found(),
            OverrideError::Database(error) => Self::from(error),
            OverrideError::Event(error) => Self::from(error),
        }
    }
}

async fn question_of(state: &AppState, caller: Uuid, id: &str) -> ApiResult<QuestionRef> {
    let id = parse_id(id)?;
    store::find_question(&state.pool, caller, id)
        .await?
        .ok_or_else(ApiError::not_found)
}

fn answered(correction_id: Uuid, question: &QuestionRef) -> Reply {
    Reply::json(
        StatusCode::OK,
        json!({"correction_id": correction_id, "version": question.version}),
    )
}

/// `PUT /api/v1/questions/{question_id}/answer-override`
pub async fn put_answer_override(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(question_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let bytes = read_body(body).await?;
    let user = caller.user_id;
    let call = Call {
        scope: user,
        method: "PUT",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        let question = question_of(&state, user, &question_id).await?;
        let map = parse_object(&bytes, &["accepted", "note"])?;
        let change =
            overrides::parse(&map).map_err(|errors| ApiError::from(Problem::validation(errors)))?;
        if question.in_answer_group {
            return Err(ApiError::from(Problem::validation(vec![FieldError::new(
                "accepted",
                "ANSWER_GROUP",
            )])));
        }
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let mut tx = state.pool.begin().await?;
        let id = store::put_override(&mut tx, ctx, &state.outbox, user, &question, &change).await?;
        tx.commit().await?;
        Ok(answered(id, &question))
    })
    .await
}

/// `DELETE /api/v1/questions/{question_id}/answer-override`
pub async fn delete_answer_override(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(question_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = caller.user_id;
    let call = Call {
        scope: user,
        method: "DELETE",
        path: uri.path(),
        headers: &headers,
        body: &[],
    };
    run(&state, call, || async {
        let question = question_of(&state, user, &question_id).await?;
        let ctx = Ctx {
            now: state.clock.now(),
            ids: state.ids.as_ref(),
        };
        let mut tx = state.pool.begin().await?;
        let id = store::remove_override(&mut tx, ctx, &state.outbox, user, &question).await?;
        tx.commit().await?;
        Ok(answered(id, &question))
    })
    .await
}

/// `GET /api/v1/questions/{question_id}/answer-history`
pub async fn get_answer_history(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(question_id): Path<String>,
) -> ApiResult<Response> {
    let question = question_of(&state, caller.user_id, &question_id).await?;
    let rows = store::history(&state.pool, caller.user_id, &question).await?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            let mut item = json!({
                "source": row.source.as_str(),
                "accepted": row.accepted,
                "created_at": rfc3339(row.created_at),
                "mine": row.mine,
            });
            if let Some(map) = item.as_object_mut() {
                if let Some(note) = row.note {
                    map.insert("note".to_owned(), json!(note));
                }
                if let Some(at) = row.superseded_at {
                    map.insert("superseded_at".to_owned(), json!(rfc3339(at)));
                }
            }
            item
        })
        .collect();
    Ok(Reply::json(StatusCode::OK, json!({"items": items})).into_response())
}
