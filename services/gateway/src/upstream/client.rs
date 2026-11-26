//! One streaming HTTP client for the private network: plain HTTP, short connect timeout, a
//! total deadline, and a response that is passed on as it arrives.

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{Request, Response};
use futures_util::stream;
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ForwardError {
    #[error("the service cannot be reached")]
    Unreachable,
    #[error("the service did not answer in time")]
    Timeout,
}

#[derive(Clone)]
pub struct UpstreamClient {
    client: Client<HttpConnector, Full<Bytes>>,
    total: Duration,
}

impl UpstreamClient {
    pub fn new(connect: Duration, total: Duration) -> Self {
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(connect));
        connector.enforce_http(true);
        let client = Client::builder(TokioExecutor::new()).build(connector);
        Self { client, total }
    }

    /// Sends the request and returns as soon as the answer starts. The rest of the answer is
    /// streamed and cut when the total time is used up.
    pub async fn send(
        &self,
        request: Request<Full<Bytes>>,
    ) -> Result<Response<Body>, ForwardError> {
        let deadline = Instant::now() + self.total;
        let response = tokio::time::timeout_at(deadline, self.client.request(request))
            .await
            .map_err(|_| ForwardError::Timeout)?
            .map_err(|_| ForwardError::Unreachable)?;
        let (parts, incoming) = response.into_parts();
        Ok(Response::from_parts(
            parts,
            deadline_body(incoming, deadline),
        ))
    }
}

/// The body as a stream of data frames that fails when `deadline` passes.
fn deadline_body<B>(body: B, deadline: Instant) -> Body
where
    B: axum::body::HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: std::error::Error + Send + Sync + 'static,
{
    let frames = stream::unfold(Some(body), move |state| async move {
        let mut body = state?;
        loop {
            match tokio::time::timeout_at(deadline, body.frame()).await {
                Err(_) => return Some((Err(std::io::Error::other("upstream deadline")), None)),
                Ok(None) => return None,
                Ok(Some(Err(error))) => {
                    return Some((Err(std::io::Error::other(error)), None));
                }
                Ok(Some(Ok(frame))) => {
                    if let Ok(data) = frame.into_data() {
                        return Some((Ok(data), Some(body)));
                    }
                }
            }
        }
    });
    Body::from_stream(frames)
}
