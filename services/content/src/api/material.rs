//! What a job of ai-media reads while it runs (`GET /internal/v1/imports/{import_id}/material`).
//! Only `ai-media` may ask. The owner of the import is read from the import row, never from a
//! parameter. The body holds transcript text and questions: never cached, never logged.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use common::problem::{FieldError, Problem};
use uuid::Uuid;

use super::body::{parse_id, query_pairs};
use super::caller::ServiceCaller;
use super::error::{ApiError, ApiResult};
use super::idempotent::Reply;
use crate::app::AppState;
use crate::domain::answer_suggest::{PURPOSE, SKILL};
use crate::driver::db;
use crate::store::suggest;

const SERVICE: &str = "ai-media";

fn invalid(field: &str, code: &str) -> ApiError {
    ApiError::from(Problem::validation(vec![FieldError::new(field, code)]))
}

struct Query {
    only: Vec<i32>,
}

fn read_query(uri: &Uri) -> ApiResult<Query> {
    let pairs = query_pairs(uri);
    let once = |name: &str| -> ApiResult<Option<&str>> {
        let mut found = pairs.iter().filter(|(key, _)| key == name);
        match (found.next(), found.next()) {
            (None, _) => Ok(None),
            (Some((_, value)), None) => Ok(Some(value.as_str())),
            (Some(_), Some(_)) => Err(invalid(name, "INVALID")),
        }
    };
    if once("purpose")? != Some(PURPOSE) {
        return Err(invalid("purpose", "INVALID"));
    }
    if once("skill")? != Some(SKILL) {
        return Err(invalid("skill", "INVALID"));
    }
    match once("job_id")? {
        None => return Err(invalid("job_id", "REQUIRED")),
        Some(text) => {
            Uuid::parse_str(text).map_err(|_| invalid("job_id", "INVALID"))?;
        }
    }
    let only = match once("only_numbers")? {
        None | Some("") => Vec::new(),
        Some(list) => list
            .split(',')
            .map(|item| item.parse::<i32>().ok().filter(|n| (1..=40).contains(n)))
            .collect::<Option<Vec<i32>>>()
            .ok_or_else(|| invalid("only_numbers", "INVALID"))?,
    };
    Ok(Query { only })
}

/// `GET /internal/v1/imports/{import_id}/material`
pub async fn get_material(
    State(state): State<Arc<AppState>>,
    caller: ServiceCaller,
    Path(import_id): Path<String>,
    uri: Uri,
) -> ApiResult<Response> {
    if caller.service != SERVICE {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "This service may not read the material.",
        ));
    }
    let import_id = parse_id(&import_id)?;
    let query = read_query(&uri)?;
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT owner_id FROM imports WHERE id = $1 AND deleted_at IS NULL AND state <> 'completed'",
    )
    .bind(import_id)
    .fetch_optional(&state.pool)
    .await?;
    let owner = owner.ok_or_else(ApiError::not_found)?;
    let (_, version_id, _) = db::listening_draft(&state.pool, owner, import_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let mut conn = state.pool.acquire().await?;
    let revision: i32 = sqlx::query_scalar("SELECT revision FROM section_versions WHERE id = $1")
        .bind(version_id)
        .fetch_one(&mut *conn)
        .await?;
    let body = suggest::material(&mut conn, version_id, revision, &query.only).await?;
    let mut response = Reply::json(StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
