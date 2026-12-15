//! The real client of `content`.

use std::sync::Arc;

use common::auth::InternalKey;
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use uuid::Uuid;

use super::{Content, ContentError, SectionTranscript};
use crate::http::ServiceClient;

pub struct HttpContent {
    client: ServiceClient,
}

impl HttpContent {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, ContentError> {
        let client = ServiceClient::new(base, key, clock).map_err(|_| ContentError::Unavailable)?;
        Ok(Self { client })
    }
}

/// The `code` member of a problem body.
fn code_of(bytes: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    value.get("code")?.as_str().map(str::to_owned)
}

impl Content for HttpContent {
    fn section_transcript<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
        with_audio: bool,
    ) -> BoxFuture<'a, Result<SectionTranscript, ContentError>> {
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/sections/{section_id}/transcript?user_id={user_id}&audio={with_audio}"
                ))
                .await
                .map_err(|_| ContentError::Unavailable)?;
            match status {
                StatusCode::OK => {
                    serde_json::from_slice(&bytes).map_err(|_| ContentError::Unavailable)
                }
                StatusCode::NOT_FOUND if code_of(&bytes).as_deref() == Some("NO_TRANSCRIPT") => {
                    Err(ContentError::NoTranscript)
                }
                StatusCode::NOT_FOUND | StatusCode::GONE => Err(ContentError::NotFound),
                _ => Err(ContentError::Unavailable),
            }
        })
    }
}
