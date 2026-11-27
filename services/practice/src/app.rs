//! Shared state of the running service and how it is put together.

use std::sync::Arc;

use axum::Router;
use common::auth::InternalKey;
use common::events::{Clock, IdGenerator, Outbox};
use sqlx::PgPool;

use crate::content::Content;

pub struct AppState {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
    pub internal_key: InternalKey,
    pub content: Arc<dyn Content>,
    pub outbox: Outbox,
}

/// The full router: contract routes, `/health`, `/ready`, trace ids and a problem+json 404.
pub fn router(state: Arc<AppState>) -> Router {
    crate::api::router(state)
}
