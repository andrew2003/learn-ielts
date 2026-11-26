//! `GET /api/v1/events`: server-sent events, one stream per open page or app.

use std::convert::Infallible;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use common::auth::AccessClaims;
use futures_util::stream;
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use super::errors::too_many_streams;
use crate::app::AppState;
use crate::domain::sse::HEARTBEAT_FRAME;
use crate::events::{OpenError, Subscription};

const LAST_EVENT_ID: &str = "last-event-id";

pub fn open(state: &AppState, headers: &HeaderMap, claims: &AccessClaims) -> Response {
    let last_id = headers
        .get(LAST_EVENT_ID)
        .and_then(|value| value.to_str().ok());
    let subscription = match state.hub.open(claims.sub, claims.sid, last_id) {
        Ok(subscription) => subscription,
        Err(OpenError::TooManyStreams) => return too_many_streams(),
    };
    let heartbeat = state.config.sse.heartbeat;
    let mut ticker = interval_at(Instant::now() + heartbeat, heartbeat);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let frames = stream::unfold(
        (subscription, ticker),
        |(mut subscription, mut ticker)| async move {
            let frame: Bytes = tokio::select! {
                queued = next_frame(&mut subscription) => Bytes::from(queued?),
                _ = ticker.tick() => Bytes::from_static(HEARTBEAT_FRAME.as_bytes()),
            };
            Some((Ok::<_, Infallible>(frame), (subscription, ticker)))
        },
    );
    let mut response = Response::new(Body::from_stream(frames));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

async fn next_frame(subscription: &mut Subscription) -> Option<String> {
    subscription.frames.recv().await
}
