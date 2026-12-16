//! The real client of `ai-media`: a signed service token, short timeouts, no redirects, no proxy and
//! a limit on the size of an answer. Neither the sentences nor the translations are logged.

use std::sync::Arc;
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use reqwest::header::RETRY_AFTER;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{AiMedia, AiMediaError, ComposeJob, JobState, LessonState, TranslateJob, Translated};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 2 * 1_048_576;
const SERVICE_NAME: &str = "learning";
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(5);

pub struct HttpAiMedia {
    http: reqwest::Client,
    base: String,
    key: InternalKey,
    clock: Arc<dyn Clock>,
}

impl HttpAiMedia {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, AiMediaError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| AiMediaError::Unavailable)?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            key,
            clock,
        })
    }

    fn token(&self) -> Result<String, AiMediaError> {
        let trace = Uuid::now_v7().to_string();
        let claims = InternalClaims::for_service(SERVICE_NAME, &trace, self.clock.now());
        self.key
            .sign(&claims)
            .map_err(|_| AiMediaError::Unavailable)
    }

    async fn finish(
        mut response: reqwest::Response,
    ) -> Result<(StatusCode, Option<Duration>, Vec<u8>), AiMediaError> {
        let status = response.status();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|text| text.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| AiMediaError::Unavailable)?
        {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(AiMediaError::Unavailable);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((status, retry_after, bytes))
    }
}

#[derive(Deserialize)]
struct Created {
    job_id: Uuid,
}

#[derive(Deserialize)]
struct ResultBody {
    output: Option<Output>,
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    id: Uuid,
    vi: Option<String>,
    en: Option<String>,
}

#[derive(Deserialize)]
struct LessonBody {
    #[serde(default)]
    output: Option<Value>,
}

#[derive(Deserialize)]
struct NotReady {
    state: Option<String>,
}

impl AiMedia for HttpAiMedia {
    fn create_job<'a>(
        &'a self,
        job: &'a TranslateJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            let body = json!({
                "kind": "translate.sentences",
                "priority": "now",
                "dedupe_key": job.dedupe_key,
                "resource": {"type": "section", "id": job.section_id},
                "user_id": job.user_id,
                "input": {
                    "lang": job.lang.as_str(),
                    "sentences": job.sentences.iter()
                        .map(|sentence| json!({"id": sentence.id, "text": sentence.text}))
                        .collect::<Vec<Value>>(),
                },
            });
            let response = self
                .http
                .post(format!("{}/internal/v1/jobs", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token()?)
                .header("Idempotency-Key", job.idempotency_key.to_string())
                .json(&body)
                .send()
                .await
                .map_err(|_| AiMediaError::Unavailable)?;
            let (status, retry_after, bytes) = Self::finish(response).await?;
            match status {
                StatusCode::ACCEPTED | StatusCode::OK => serde_json::from_slice::<Created>(&bytes)
                    .map(|created| created.job_id)
                    .map_err(|_| AiMediaError::Unavailable),
                StatusCode::TOO_MANY_REQUESTS => Err(AiMediaError::QuotaExceeded {
                    retry_after: retry_after.unwrap_or(DEFAULT_RETRY_AFTER),
                }),
                other => {
                    tracing::warn!(status = other.as_u16(), "ai-media did not accept the job");
                    Err(AiMediaError::Unavailable)
                }
            }
        })
    }

    fn job_result<'a>(&'a self, job_id: Uuid) -> BoxFuture<'a, Result<JobState, AiMediaError>> {
        Box::pin(async move {
            let response = self
                .http
                .get(format!("{}/internal/v1/jobs/{job_id}/result", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token()?)
                .send()
                .await
                .map_err(|_| AiMediaError::Unavailable)?;
            let (status, _, bytes) = Self::finish(response).await?;
            match status {
                StatusCode::OK => {
                    let body: ResultBody =
                        serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
                    Ok(JobState::Done(
                        body.output
                            .map(|output| output.items)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|item| Translated {
                                id: item.id,
                                vi: item.vi,
                                en: item.en,
                            })
                            .collect(),
                    ))
                }
                StatusCode::CONFLICT => {
                    let state = serde_json::from_slice::<NotReady>(&bytes)
                        .ok()
                        .and_then(|body| body.state);
                    match state.as_deref() {
                        Some("queued" | "running") => Ok(JobState::Pending),
                        Some("failed" | "cancelled") => Ok(JobState::Failed),
                        _ => Err(AiMediaError::Unavailable),
                    }
                }
                StatusCode::NOT_FOUND => Ok(JobState::Failed),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }

    fn compose<'a>(&'a self, job: &'a ComposeJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            let body = json!({
                "kind": "listening.compose",
                "priority": "minutes",
                "dedupe_key": format!("compose:{}", job.request_id),
                "resource": {"type": "lesson", "id": job.request_id},
                "user_id": job.user_id,
                "input": {
                    "level": job.level,
                    "context": "social_dialogue",
                    "accent": job.accent,
                },
            });
            let response = self
                .http
                .post(format!("{}/internal/v1/jobs", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token()?)
                .header("Idempotency-Key", job.request_id.to_string())
                .json(&body)
                .send()
                .await
                .map_err(|_| AiMediaError::Unavailable)?;
            let (status, retry_after, bytes) = Self::finish(response).await?;
            match status {
                StatusCode::ACCEPTED | StatusCode::OK | StatusCode::CREATED => {
                    serde_json::from_slice::<Created>(&bytes)
                        .map(|created| created.job_id)
                        .map_err(|_| AiMediaError::Unavailable)
                }
                StatusCode::TOO_MANY_REQUESTS => Err(AiMediaError::QuotaExceeded {
                    retry_after: retry_after.unwrap_or(DEFAULT_RETRY_AFTER),
                }),
                other => {
                    tracing::warn!(status = other.as_u16(), "ai-media did not accept the job");
                    Err(AiMediaError::Unavailable)
                }
            }
        })
    }

    fn lesson_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<LessonState, AiMediaError>> {
        Box::pin(async move {
            let response = self
                .http
                .get(format!("{}/internal/v1/jobs/{job_id}/result", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token()?)
                .send()
                .await
                .map_err(|_| AiMediaError::Unavailable)?;
            let (status, _, bytes) = Self::finish(response).await?;
            match status {
                StatusCode::OK => {
                    let body: LessonBody =
                        serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
                    Ok(LessonState::Done(
                        body.output.filter(|output| !output.is_null()),
                    ))
                }
                StatusCode::CONFLICT => {
                    let state = serde_json::from_slice::<NotReady>(&bytes)
                        .ok()
                        .and_then(|body| body.state);
                    match state.as_deref() {
                        Some("queued" | "running") => Ok(LessonState::Pending),
                        Some("failed" | "cancelled") => Ok(LessonState::Failed),
                        _ => Err(AiMediaError::Unavailable),
                    }
                }
                StatusCode::NOT_FOUND => Ok(LessonState::Failed),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }
}
