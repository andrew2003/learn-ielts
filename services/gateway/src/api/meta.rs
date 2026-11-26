//! `GET /api/v1/meta`: what the app needs to know before it signs in.

use axum::Json;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use time::format_description::well_known::Rfc3339;

use crate::app::AppState;

pub fn answer(state: &AppState) -> Response {
    let server_time = state.clock.now().format(&Rfc3339).unwrap_or_default();
    Json(json!({
        "server_time": server_time,
        "min_app_version": state.config.min_app_version.to_string(),
        "maintenance": {"enabled": state.config.maintenance_enabled},
        "flags": {},
    }))
    .into_response()
}
