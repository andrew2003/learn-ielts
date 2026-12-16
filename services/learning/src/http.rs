//! The client both ports use: `reqwest` with a signed service token, short timeouts, no
//! redirects, no proxy and a limit on the size of an answer.

use std::sync::Arc;
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use reqwest::StatusCode;
use uuid::Uuid;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 2 * 1_048_576;
const SERVICE_NAME: &str = "learning";

/// The call did not give an answer that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallFailed;

pub struct ServiceClient {
    http: reqwest::Client,
    base: String,
    key: InternalKey,
    clock: Arc<dyn Clock>,
}

impl ServiceClient {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, CallFailed> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| CallFailed)?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            key,
            clock,
        })
    }

    /// `GET <base><path>` with a service token of 60 seconds. The status and the whole body.
    pub async fn get(&self, path: &str) -> Result<(StatusCode, Vec<u8>), CallFailed> {
        let trace = Uuid::now_v7().to_string();
        let claims = InternalClaims::for_service(SERVICE_NAME, &trace, self.clock.now());
        let token = self.key.sign(&claims).map_err(|_| CallFailed)?;
        let mut response = self
            .http
            .get(format!("{}{path}", self.base))
            .header(INTERNAL_AUTH_HEADER, token)
            .send()
            .await
            .map_err(|_| CallFailed)?;
        let status = response.status();
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| CallFailed)? {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(CallFailed);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((status, bytes))
    }

    /// `POST <base><path>` with a JSON body and an `Idempotency-Key`, signed as a service.
    pub async fn post_json(
        &self,
        path: &str,
        body: &serde_json::Value,
        key: Uuid,
    ) -> Result<(StatusCode, Vec<u8>), CallFailed> {
        let trace = Uuid::now_v7().to_string();
        let claims = InternalClaims::for_service(SERVICE_NAME, &trace, self.clock.now());
        let token = self.key.sign(&claims).map_err(|_| CallFailed)?;
        let mut response = self
            .http
            .post(format!("{}{path}", self.base))
            .header(INTERNAL_AUTH_HEADER, token)
            .header("Idempotency-Key", key.to_string())
            .json(body)
            .send()
            .await
            .map_err(|_| CallFailed)?;
        let status = response.status();
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| CallFailed)? {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(CallFailed);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((status, bytes))
    }
}
