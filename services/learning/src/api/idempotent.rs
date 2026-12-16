//! A write that is kept by its `Idempotency-Key`: a repeat is answered from the stored result.
//! Only a success is remembered; any other answer forgets the key, so the person can fix the
//! request and send it again with the same key.

use std::future::Future;

use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use common::problem::{Problem, code};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::error::{ApiError, ApiResult};
use super::reply::{Reply, require_key};
use crate::app::AppState;
use crate::store::idempotency::{self, Begin, Slot};

pub const REPLAYED_HEADER: &str = "Idempotent-Replayed";

/// What identifies one call for the key: who, which route, the raw body.
pub struct Call<'a> {
    pub scope: Uuid,
    pub method: &'static str,
    pub path: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a [u8],
}

pub async fn run<F, Fut>(state: &AppState, call: Call<'_>, action: F) -> ApiResult<Response>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ApiResult<Reply>>,
{
    let key = require_key(call.headers)?;
    let slot = Slot {
        scope: call.scope,
        method: call.method.to_owned(),
        path: call.path.to_owned(),
        key,
    };
    let request_hash = Sha256::digest(call.body).to_vec();
    match idempotency::begin(&state.pool, &slot, &request_hash, state.clock.now()).await? {
        Begin::Mismatch => Err(ApiError::from(Problem::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            code::IDEMPOTENCY_MISMATCH,
            "This key was used with another body.",
        ))),
        Begin::InProgress => Err(ApiError::from(Problem::new(
            StatusCode::CONFLICT,
            code::IDEMPOTENCY_IN_PROGRESS,
            "This request is still being handled.",
        ))),
        Begin::Replay { status, body } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            let mut response = Reply {
                status,
                body,
                headers: Vec::new(),
            }
            .into_response();
            response
                .headers_mut()
                .insert(REPLAYED_HEADER, HeaderValue::from_static("true"));
            Ok(response)
        }
        Begin::Fresh => match action().await {
            Ok(reply) if reply.status.is_success() => {
                idempotency::complete(
                    &state.pool,
                    &slot,
                    reply.status.as_u16(),
                    reply.body.as_ref(),
                )
                .await?;
                Ok(reply.into_response())
            }
            Ok(reply) => {
                idempotency::abandon(&state.pool, &slot).await?;
                Ok(reply.into_response())
            }
            Err(error) => {
                if let Err(abandon_error) = idempotency::abandon(&state.pool, &slot).await {
                    tracing::error!(error = %abandon_error, "cannot release an idempotency key");
                }
                Err(error)
            }
        },
    }
}
