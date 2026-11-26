//! What the gateway asks identity for: the public keys and the recently revoked sessions.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{Method, Request, StatusCode, header};
use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey, Jwks};
use common::events::Clock;
use common::trace;
use http_body_util::{BodyExt, Full, Limited};
use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::client::UpstreamClient;

/// Both answers are small; anything bigger is not identity.
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
const ISSUER: &str = "gateway";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    #[error("identity is not configured")]
    NotConfigured,
    #[error("identity cannot be reached")]
    Unreachable,
    #[error("identity answered with an unexpected result")]
    Unexpected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokedItem {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub revoked_at_ms: u64,
}

#[derive(Deserialize)]
struct RevokedAnswer {
    items: Vec<RevokedRow>,
}

#[derive(Deserialize)]
struct RevokedRow {
    session_id: Uuid,
    user_id: Uuid,
    revoked_at: String,
}

#[derive(Clone)]
pub struct IdentityClient {
    base: Option<String>,
    client: UpstreamClient,
    key: InternalKey,
    clock: Arc<dyn Clock>,
    timeout: Duration,
}

impl IdentityClient {
    pub fn new(
        base: Option<String>,
        client: UpstreamClient,
        key: InternalKey,
        clock: Arc<dyn Clock>,
        timeout: Duration,
    ) -> Self {
        Self {
            base,
            client,
            key,
            clock,
            timeout,
        }
    }

    async fn get(&self, path_and_query: &str) -> Result<Bytes, IdentityError> {
        let base = self.base.as_deref().ok_or(IdentityError::NotConfigured)?;
        let claims = InternalClaims::for_service(ISSUER, &trace::current(), self.clock.now());
        let token = self
            .key
            .sign(&claims)
            .map_err(|_| IdentityError::Unexpected)?;
        let request = Request::builder()
            .method(Method::GET)
            .uri(format!("{base}{path_and_query}"))
            .header(INTERNAL_AUTH_HEADER, token)
            .header(header::ACCEPT, "application/json")
            .body(Full::new(Bytes::new()))
            .map_err(|_| IdentityError::Unexpected)?;
        let work = async {
            let response = self
                .client
                .send(request)
                .await
                .map_err(|_| IdentityError::Unreachable)?;
            if response.status() != StatusCode::OK {
                return Err(IdentityError::Unexpected);
            }
            let collected = Limited::new(response.into_body(), MAX_ANSWER_BYTES)
                .collect()
                .await
                .map_err(|_| IdentityError::Unreachable)?;
            Ok(collected.to_bytes())
        };
        tokio::time::timeout(self.timeout, work)
            .await
            .map_err(|_| IdentityError::Unreachable)?
    }

    pub async fn jwks(&self) -> Result<Jwks, IdentityError> {
        let bytes = self.get("/internal/v1/jwks").await?;
        serde_json::from_slice(&bytes).map_err(|_| IdentityError::Unexpected)
    }

    pub async fn revoked_since(&self, minutes: u32) -> Result<Vec<RevokedItem>, IdentityError> {
        let bytes = self
            .get(&format!(
                "/internal/v1/sessions/revoked?since_minutes={minutes}"
            ))
            .await?;
        let answer: RevokedAnswer =
            serde_json::from_slice(&bytes).map_err(|_| IdentityError::Unexpected)?;
        answer
            .items
            .into_iter()
            .map(|row| {
                let at = OffsetDateTime::parse(&row.revoked_at, &Rfc3339)
                    .map_err(|_| IdentityError::Unexpected)?;
                let millis = u64::try_from(at.unix_timestamp_nanos() / 1_000_000)
                    .map_err(|_| IdentityError::Unexpected)?;
                Ok(RevokedItem {
                    session_id: row.session_id,
                    user_id: row.user_id,
                    revoked_at_ms: millis,
                })
            })
            .collect()
    }
}
