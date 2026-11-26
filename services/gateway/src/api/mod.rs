//! The HTTP side: the router, the layers around it and the handlers.

use std::sync::Arc;

use axum::Router;
use axum::routing::get;

use crate::app::AppState;

mod errors;
mod events;
mod headers;
mod meta;
mod observe;
mod pipeline;
mod proxy;
mod ready;

pub use observe::guard;

/// Every route of the gateway. `/health` and `/ready` are the gateway's own; everything else
/// goes through the checks of [`pipeline`].
pub fn router(state: Arc<AppState>) -> Router {
    let router = Router::new()
        .route(
            "/health",
            get(ready::health).fallback(errors::method_not_allowed),
        )
        .route(
            "/ready",
            get(ready::ready).fallback(errors::method_not_allowed),
        )
        .fallback(pipeline::handle)
        .with_state(state);
    guard(router)
}
