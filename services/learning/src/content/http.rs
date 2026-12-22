//! The real client of `content`.

use std::sync::Arc;

use common::auth::InternalKey;
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use uuid::Uuid;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Candidate, Clip, Content, ContentError, KeywordSource, ListeningPart, SectionTranscript,
};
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

/// `text` as the value of a query parameter.
fn query_value(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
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

    fn candidates<'a>(
        &'a self,
        user_id: Uuid,
        level: u8,
        limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Candidate>, ContentError>> {
        #[derive(Deserialize)]
        struct Reply {
            items: Vec<Candidate>,
        }
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/sections/candidates?user_id={user_id}&skill=listening\
                     &level={level}&limit={limit}"
                ))
                .await
                .map_err(|_| ContentError::Unavailable)?;
            if status != StatusCode::OK {
                return Err(ContentError::Unavailable);
            }
            serde_json::from_slice::<Reply>(&bytes)
                .map(|reply| reply.items)
                .map_err(|_| ContentError::Unavailable)
        })
    }

    fn create_ai_section<'a>(
        &'a self,
        user_id: Uuid,
        job_id: Uuid,
        lesson: Value,
    ) -> BoxFuture<'a, Result<(), ContentError>> {
        Box::pin(async move {
            let body = json!({"user_id": user_id, "job_id": job_id, "lesson": lesson});
            let (status, _) = self
                .client
                .post_json("/internal/v1/ai-sections", &body, job_id)
                .await
                .map_err(|_| ContentError::Unavailable)?;
            match status {
                StatusCode::OK | StatusCode::CREATED => Ok(()),
                _ => Err(ContentError::Unavailable),
            }
        })
    }

    fn word_clips<'a>(
        &'a self,
        user_id: Uuid,
        word: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, Result<Vec<Clip>, ContentError>> {
        #[derive(Deserialize)]
        struct Reply {
            items: Vec<Clip>,
        }
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/transcripts/search?user_id={user_id}&word={}&limit={limit}",
                    query_value(word)
                ))
                .await
                .map_err(|_| ContentError::Unavailable)?;
            if status != StatusCode::OK {
                return Err(ContentError::Unavailable);
            }
            serde_json::from_slice::<Reply>(&bytes)
                .map(|reply| reply.items)
                .map_err(|_| ContentError::Unavailable)
        })
    }

    fn listening_parts<'a>(
        &'a self,
        user_id: Uuid,
        part: i32,
    ) -> BoxFuture<'a, Result<Vec<ListeningPart>, ContentError>> {
        #[derive(Deserialize)]
        struct Reply {
            items: Vec<ListeningPart>,
        }
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/listening/parts?user_id={user_id}&part={part}"
                ))
                .await
                .map_err(|_| ContentError::Unavailable)?;
            if status != StatusCode::OK {
                return Err(ContentError::Unavailable);
            }
            serde_json::from_slice::<Reply>(&bytes)
                .map(|reply| reply.items)
                .map_err(|_| ContentError::Unavailable)
        })
    }

    fn keyword_source<'a>(
        &'a self,
        user_id: Uuid,
        section_id: Uuid,
        part: i32,
    ) -> BoxFuture<'a, Result<KeywordSource, ContentError>> {
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/sections/{section_id}/keyword-source?user_id={user_id}&part={part}"
                ))
                .await
                .map_err(|_| ContentError::Unavailable)?;
            match status {
                StatusCode::OK => {
                    serde_json::from_slice(&bytes).map_err(|_| ContentError::Unavailable)
                }
                StatusCode::NOT_FOUND => Err(ContentError::NotFound),
                _ => Err(ContentError::Unavailable),
            }
        })
    }
}
