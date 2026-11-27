//! The real client: `reqwest` over HTTP with a signed service token.

use std::sync::Arc;
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Content, ContentError};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 2 * 1_048_576;
const IDEMPOTENCY_HEADER: &str = "Idempotency-Key";
const SERVICE_NAME: &str = "practice";
const SNAPSHOTS_PATH: &str = "/internal/v1/snapshots";

pub struct HttpContent {
    http: reqwest::Client,
    base: String,
    key: InternalKey,
    clock: Arc<dyn Clock>,
}

impl HttpContent {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, ContentError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| ContentError::Unavailable)?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            key,
            clock,
        })
    }

    fn token(&self, trace: &str) -> Result<String, ContentError> {
        let claims = InternalClaims::for_service(SERVICE_NAME, trace, self.clock.now());
        self.key
            .sign(&claims)
            .map_err(|_| ContentError::Unavailable)
    }
}

async fn read_json(mut response: reqwest::Response) -> Result<Value, ContentError> {
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ContentError::Unavailable)?
    {
        if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(ContentError::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ContentError::Unavailable)
}

/// The reasons of a `422`: the `code` of each entry of `errors[]`.
fn reasons_of(problem: &Value) -> Vec<String> {
    problem["errors"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["code"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

impl Content for HttpContent {
    fn snapshot<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>> {
        Box::pin(async move {
            let trace = Uuid::now_v7().to_string();
            let response = self
                .http
                .post(format!("{}{SNAPSHOTS_PATH}", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token(&trace)?)
                .header(IDEMPOTENCY_HEADER, Uuid::now_v7().to_string())
                .json(&json!({"section_id": section_id, "user_id": user_id}))
                .send()
                .await
                .map_err(|_| ContentError::Unavailable)?;
            match response.status() {
                StatusCode::OK => read_json(response).await,
                StatusCode::NOT_FOUND => Err(ContentError::NotFound),
                StatusCode::GONE => Err(ContentError::Withdrawn),
                StatusCode::UNPROCESSABLE_ENTITY => {
                    let reasons = reasons_of(&read_json(response).await?);
                    if reasons.is_empty() {
                        Err(ContentError::Unavailable)
                    } else {
                        Err(ContentError::NotAllowed(reasons))
                    }
                }
                _ => Err(ContentError::Unavailable),
            }
        })
    }

    fn answers<'a>(
        &'a self,
        user_id: Uuid,
        version_id: Uuid,
    ) -> BoxFuture<'a, Result<Value, ContentError>> {
        Box::pin(async move {
            let trace = Uuid::now_v7().to_string();
            let response = self
                .http
                .get(format!(
                    "{}/internal/v1/versions/{version_id}/answers?user_id={user_id}",
                    self.base
                ))
                .header(INTERNAL_AUTH_HEADER, self.token(&trace)?)
                .send()
                .await
                .map_err(|_| ContentError::Unavailable)?;
            match response.status() {
                StatusCode::OK => read_json(response).await,
                StatusCode::NOT_FOUND => Err(ContentError::NotFound),
                _ => Err(ContentError::Unavailable),
            }
        })
    }
}
