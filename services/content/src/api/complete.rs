//! `completeImport`: finish the test the owner is looking at.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use serde_json::{Value, json};

use super::body::{FieldReader, parse_id, parse_object, read_body};
use super::caller::UserCaller;
use super::error::{ApiError, ApiResult, problems};
use super::idempotent::{Call, Reply, run};
use crate::app::AppState;
use crate::domain::review::Visibility;
use crate::store::Ctx;
use crate::store::complete::{self, CompleteError};
use crate::store::imports::ImportEnv;

impl From<CompleteError> for ApiError {
    fn from(error: CompleteError) -> Self {
        match error {
            CompleteError::NotFound => Self::not_found(),
            CompleteError::NotReady => problems::not_ready(),
            CompleteError::WarningsNotConfirmed => problems::warnings_not_confirmed(),
            CompleteError::CopyrightBlocked => problems::copyright_blocked(),
            CompleteError::Database(error) => Self::from(error),
            CompleteError::Event(error) => Self::from(error),
        }
    }
}

struct Request {
    visibility: Visibility,
    confirm_warnings: bool,
}

fn parse_request(bytes: &[u8]) -> ApiResult<Request> {
    let map = parse_object(bytes, &["visibility", "confirm_warnings"])?;
    let mut reader = FieldReader::new();
    let visibility = reader.string(&map, "visibility").map(str::to_owned);
    let confirm = match map.get("confirm_warnings") {
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => {
            reader.invalid("confirm_warnings");
            None
        }
        None => {
            reader.extend(vec![FieldError::new("confirm_warnings", "REQUIRED")]);
            None
        }
    };
    let visibility = visibility.and_then(|text| {
        let parsed = Visibility::parse(&text);
        if parsed.is_none() {
            reader.invalid("visibility");
        }
        parsed
    });
    reader.finish()?;
    match (visibility, confirm) {
        (Some(visibility), Some(confirm_warnings)) => Ok(Request {
            visibility,
            confirm_warnings,
        }),
        _ => Err(ApiError::from(Problem::bad_request(
            "The body is not valid.",
        ))),
    }
}

pub async fn complete_import(
    State(state): State<Arc<AppState>>,
    caller: UserCaller,
    Path(import_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<Response> {
    let id = parse_id(&import_id)?;
    let bytes = read_body(body).await?;
    let owner = caller.user_id;
    let call = Call {
        scope: owner,
        method: "POST",
        path: uri.path(),
        headers: &headers,
        body: &bytes,
    };
    run(&state, call, || async {
        complete::ensure_owned(&state.pool, owner, id).await?;
        let request = parse_request(&bytes)?;
        let env = ImportEnv {
            ctx: Ctx {
                now: state.clock.now(),
                ids: state.ids.as_ref(),
            },
            outbox: &state.outbox,
        };
        let mut tx = state.pool.begin().await?;
        let test_ids = complete::complete(
            &mut tx,
            &state.pool,
            env,
            owner,
            id,
            request.visibility,
            request.confirm_warnings,
        )
        .await?;
        tx.commit().await?;
        Ok(Reply::json(StatusCode::OK, json!({"test_ids": test_ids})))
    })
    .await
}
