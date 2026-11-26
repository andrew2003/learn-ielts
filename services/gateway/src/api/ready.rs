//! `/health` (alive) and `/ready` (everything it needs is there).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use super::errors::not_ready;
use crate::app::AppState;

#[derive(Serialize)]
pub struct Health {
    status: &'static str,
}

/// Depends on nothing, so it answers while identity or the broker is down.
pub async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

#[derive(Serialize)]
struct Ready {
    status: &'static str,
    checks: BTreeMap<&'static str, &'static str>,
}

fn verdict(ok: bool) -> &'static str {
    if ok { "ok" } else { "fail" }
}

pub async fn ready(State(state): State<Arc<AppState>>) -> Response {
    let mut checks = BTreeMap::new();
    checks.insert("identity_keys", verdict(state.auth.has_keys()));
    checks.insert(
        "revocation_list",
        verdict(state.auth.revocation_list_loaded()),
    );
    if state.config.nats_url.is_some() {
        checks.insert("nats", verdict(state.nats_connected()));
    }
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, result)| **result == "fail")
        .map(|(name, _)| *name)
        .collect();
    if failed.is_empty() {
        Json(Ready {
            status: "ok",
            checks,
        })
        .into_response()
    } else {
        not_ready(&failed)
    }
}
