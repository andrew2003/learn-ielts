//! Shared state of the running service and how it is put together.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use common::auth::InternalKey;
use common::events::{Clock, IdGenerator, Outbox};
use sqlx::PgPool;

use crate::ai_media::AiMedia;
use crate::content::Content;
use crate::identity::Identity;
use crate::lock::ExamLock;
use crate::practice::Practice;
use crate::speller::Speller;

pub struct AppState {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdGenerator>,
    pub internal_key: InternalKey,
    pub outbox: Outbox,
    pub practice: Arc<dyn Practice>,
    pub content: Arc<dyn Content>,
    pub lock: Arc<ExamLock>,
    pub ai_media: Arc<dyn AiMedia>,
    pub identity: Arc<dyn Identity>,
    /// The words spelling suggestions are made from.
    pub speller: Speller,
    /// How long a translation call waits for its job.
    pub translate_wait: Duration,
    /// Sent with the audio pieces of a word (F07-R05).
    pub youglish_allowed: bool,
}

/// The full router: contract routes, `/health`, `/ready`, trace ids and a problem+json 404.
pub fn router(state: Arc<AppState>) -> Router {
    crate::api::router(state)
}
