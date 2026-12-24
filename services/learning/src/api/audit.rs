//! The read side of the audit log of this service.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, Uri};
use axum::response::Response;

use crate::app::AppState;

/// `GET /api/v1/admin/audit/learning`
pub async fn list(State(state): State<Arc<AppState>>, headers: HeaderMap, uri: Uri) -> Response {
    common::audit::serve(
        &state.pool,
        &state.internal_key,
        state.clock.now(),
        &headers,
        &uri,
    )
    .await
}
