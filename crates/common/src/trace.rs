//! `X-Trace-Id`: one id per request, taken from the caller when it is a UUID.

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

pub const TRACE_HEADER: &str = "X-Trace-Id";

tokio::task_local! {
    static CURRENT: String;
}

/// The trace id stored in the request extensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceId(pub String);

/// Trace id of the request being handled. Outside a request it is a fresh UUIDv7.
pub fn current() -> String {
    CURRENT
        .try_with(Clone::clone)
        .unwrap_or_else(|_| Uuid::now_v7().to_string())
}

/// Runs `future` with `trace_id` as the current trace id.
pub async fn scope<F: Future>(trace_id: String, future: F) -> F::Output {
    CURRENT.scope(trace_id, future).await
}

/// Takes the id from the request when it is a UUID, otherwise makes a UUIDv7. The id goes into
/// the request extensions and is echoed in the response header.
pub async fn middleware(mut request: Request, next: Next) -> Response {
    let incoming = request
        .headers()
        .get(TRACE_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| Uuid::parse_str(text.trim()).ok());
    let id = incoming.unwrap_or_else(Uuid::now_v7).to_string();
    request.extensions_mut().insert(TraceId(id.clone()));
    let mut response = scope(id.clone(), next.run(request)).await;
    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert(TRACE_HEADER, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use axum::routing::get;
    use tower::ServiceExt;

    use super::*;

    async fn show() -> String {
        current()
    }

    fn app() -> Router {
        Router::new()
            .route("/", get(show))
            .layer(axum::middleware::from_fn(middleware))
    }

    async fn call(header: Option<&str>) -> (String, String) {
        let mut builder = Request::builder().uri("/");
        if let Some(value) = header {
            builder = builder.header(TRACE_HEADER, value);
        }
        let response = app()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let echoed = response
            .headers()
            .get(TRACE_HEADER)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        (echoed, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn uuid_from_the_caller_is_kept_and_echoed() {
        let id = "0192f3c0-0000-7000-8000-000000000000";
        let (echoed, seen_by_handler) = call(Some(id)).await;
        assert_eq!(echoed, id);
        assert_eq!(seen_by_handler, id);
    }

    #[tokio::test]
    async fn anything_else_is_replaced_by_a_new_uuid() {
        for header in [None, Some("not-a-uuid"), Some("")] {
            let (echoed, seen_by_handler) = call(header).await;
            assert!(Uuid::parse_str(&echoed).is_ok(), "{echoed}");
            assert_eq!(echoed, seen_by_handler);
        }
    }
}
