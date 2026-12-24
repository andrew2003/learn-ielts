//! Passing a checked request to the service that owns the path.

use std::error::Error;

use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, Uri, header};
use axum::response::{IntoResponse, Response};
use common::auth::{AccessClaims, INTERNAL_AUTH_HEADER, InternalClaims};
use common::problem::Problem;
use common::trace;
use http_body_util::{Full, LengthLimitError};

use super::errors::{payload_too_large, upstream_timeout, upstream_unavailable};
use super::headers::{STEP_UP_HEADER, strip_hop_by_hop, strip_internal_response_headers};
use crate::app::AppState;
use crate::config::MAX_BODY_BYTES;
use crate::domain::routes::Upstream;
use crate::upstream::ForwardError;

/// Sends `request` to `upstream`. `identity` is who the gateway found in the token (none on a
/// public route), `confirmed` whether that person also sent a valid step-up token. The service
/// gets the gateway's own signed claim of both and nothing the client said about itself.
pub async fn forward(
    state: &AppState,
    upstream: Upstream,
    request: Request,
    identity: Option<&AccessClaims>,
    confirmed: bool,
) -> Response {
    let Some(base) = state.config.url_of(upstream) else {
        return upstream_unavailable();
    };
    let (mut parts, body) = request.into_parts();
    let declared = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.parse::<usize>().ok());
    if declared.is_some_and(|length| length > MAX_BODY_BYTES) {
        return payload_too_large();
    }
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) if caused_by_limit(&error) => return payload_too_large(),
        Err(_) => {
            return Problem::bad_request("The request body could not be read.").into_response();
        }
    };
    let path_and_query = parts
        .uri
        .path_and_query()
        .map_or("/", |value| value.as_str());
    let Ok(uri) = format!("{base}{path_and_query}").parse::<Uri>() else {
        return upstream_unavailable();
    };

    strip_hop_by_hop(&mut parts.headers);
    parts.headers.remove(header::HOST);
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.remove(STEP_UP_HEADER);
    let trace_id = trace::current();
    if let Ok(value) = HeaderValue::from_str(&trace_id) {
        parts
            .headers
            .insert(HeaderName::from_static("x-trace-id"), value);
    }
    if let Some(claims) = identity {
        let mut internal = InternalClaims::for_service("gateway", &trace_id, state.clock.now())
            .with_user(
                claims.sub,
                claims.sid,
                claims.did,
                claims.roles.clone(),
                claims.groups.clone(),
            );
        if confirmed {
            internal = internal.with_step_up();
        }
        let Ok(token) = state.config.internal_key.sign(&internal) else {
            return Problem::internal().into_response();
        };
        let Ok(value) = HeaderValue::from_str(&token) else {
            return Problem::internal().into_response();
        };
        if let Ok(name) = HeaderName::from_bytes(INTERNAL_AUTH_HEADER.as_bytes()) {
            parts.headers.insert(name, value);
        }
    }

    let mut outgoing = axum::http::Request::new(Full::new(bytes));
    *outgoing.method_mut() = parts.method;
    *outgoing.uri_mut() = uri;
    *outgoing.headers_mut() = parts.headers;

    match state.upstream.send(outgoing).await {
        Ok(response) => {
            let (mut head, body) = response.into_parts();
            strip_hop_by_hop(&mut head.headers);
            strip_internal_response_headers(&mut head.headers);
            Response::from_parts(head, body)
        }
        Err(ForwardError::Timeout) => upstream_timeout(),
        Err(ForwardError::Unreachable) => upstream_unavailable(),
    }
}

fn caused_by_limit(error: &axum::Error) -> bool {
    let mut source: Option<&(dyn Error + 'static)> = Some(error);
    while let Some(current) = source {
        if current.is::<LengthLimitError>() {
            return true;
        }
        source = current.source();
    }
    false
}
