//! Shared state of the running service.

use std::sync::Arc;

use axum::Router;
use common::auth::InternalKey;
use common::events::{Clock, IdGenerator, Outbox};
use sqlx::PgPool;
use tokio::sync::Notify;

use crate::adapters::ProviderStatus;
use crate::adapters::object_store::ObjectStore;

pub struct AppState {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
    pub internal_key: InternalKey,
    pub outbox: Arc<Outbox>,
    /// The shared file store, when it is configured.
    pub store: Option<Arc<dyn ObjectStore>>,
    /// Told when a job is created, so an idle worker does not wait for its next poll.
    pub wake: Arc<Notify>,
    /// What the administrator sees of the providers, worked out once at start.
    pub providers: Vec<ProviderStatus>,
}

/// The full router: contract routes, `/health`, `/ready`, trace ids and a problem+json 404.
pub fn router(state: Arc<AppState>) -> Router {
    crate::api::router(state)
}
