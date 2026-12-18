//! The real client of `ai-media`: a signed service token, short timeouts, no redirects, no proxy and
//! a limit on the size of an answer. Neither the sentences nor the translations are logged.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use reqwest::header::RETRY_AFTER;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{
    AiMedia, AiMediaError, CheckState, Checked, CollocationJob, ComposeJob, FeedbackState, FillJob,
    FillState, Filled, FoundPhrase, GrammarFeedbackJob, JobState, LessonState, PhraseState,
    SentenceCheckJob, Speech, SpeechJob, TranslateJob, Translated,
};
use crate::grammar::feedback::Output as FeedbackOutput;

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
struct SpeechBody {
    audio_id: Uuid,
    #[serde(default)]
    fallback: bool,
}

#[derive(Deserialize)]
struct LinksBody {
    items: Vec<LinkBody>,
}

#[derive(Deserialize)]
struct LinkBody {
    audio_id: Uuid,
    url: String,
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
struct FillBody {
    #[serde(default)]
    output: Option<FillOutput>,
}

#[derive(Deserialize)]
struct FillOutput {
    known: bool,
    #[serde(default)]
    fields: Map<String, Value>,
}

#[derive(Deserialize)]
struct PhraseBody {
    #[serde(default)]
    output: Option<PhraseOutput>,
}

#[derive(Deserialize)]
struct PhraseOutput {
    #[serde(default)]
    items: Vec<FoundPhrase>,
}

#[derive(Deserialize)]
struct CheckBody {
    #[serde(default)]
    output: Option<Checked>,
}

#[derive(Deserialize)]
struct FeedbackBody {
    #[serde(default)]
    output: Option<FeedbackOut>,
}

#[derive(Deserialize)]
struct FeedbackOut {
    #[serde(default)]
    needs_check: bool,
    #[serde(default)]
    issues: Vec<Value>,
}

#[derive(Deserialize)]
struct NotReady {
    state: Option<String>,
}

impl HttpAiMedia {
    /// `POST /internal/v1/jobs`; the id of the job made or found.
    async fn post(
        &self,
        path: &str,
        body: &Value,
        idempotency_key: Uuid,
    ) -> Result<(StatusCode, Option<Duration>, Vec<u8>), AiMediaError> {
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .header(INTERNAL_AUTH_HEADER, self.token()?)
            .header("Idempotency-Key", idempotency_key.to_string())
            .json(body)
            .send()
            .await
            .map_err(|_| AiMediaError::Unavailable)?;
        Self::finish(response).await
    }

    async fn submit(&self, body: &Value, idempotency_key: Uuid) -> Result<Uuid, AiMediaError> {
        let (status, retry_after, bytes) = self
            .post("/internal/v1/jobs", body, idempotency_key)
            .await?;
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
    }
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
            self.submit(&body, job.idempotency_key).await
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
            self.submit(&body, job.request_id).await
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

    fn create_fill<'a>(&'a self, job: &'a FillJob) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            let mut input = Map::new();
            input.insert("word".to_owned(), json!(job.word));
            input.insert("want".to_owned(), json!(job.want));
            for (name, value) in [
                ("pos", &job.pos),
                ("context", &job.context),
                ("meaning_en", &job.meaning_en),
                ("meaning_vi", &job.meaning_vi),
            ] {
                if let Some(value) = value {
                    input.insert(name.to_owned(), json!(value));
                }
            }
            let body = json!({
                "kind": "vocab.autofill",
                "priority": "minutes",
                "dedupe_key": job.dedupe_key,
                "resource": {"type": "card", "id": job.card_id},
                "user_id": job.user_id,
                "input": input,
            });
            self.submit(&body, job.idempotency_key).await
        })
    }

    fn fill_result<'a>(&'a self, job_id: Uuid) -> BoxFuture<'a, Result<FillState, AiMediaError>> {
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
                    let body: FillBody =
                        serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
                    Ok(FillState::Done(body.output.map(|output| Filled {
                        known: output.known,
                        fields: output.fields,
                    })))
                }
                StatusCode::CONFLICT => {
                    let state = serde_json::from_slice::<NotReady>(&bytes)
                        .ok()
                        .and_then(|body| body.state);
                    match state.as_deref() {
                        Some("queued" | "running") => Ok(FillState::Pending),
                        Some("failed" | "cancelled") => Ok(FillState::Failed),
                        _ => Err(AiMediaError::Unavailable),
                    }
                }
                StatusCode::NOT_FOUND => Ok(FillState::Failed),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }

    fn create_collocations<'a>(
        &'a self,
        job: &'a CollocationJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            let body = json!({
                "kind": "vocab.collocations",
                "priority": "minutes",
                "dedupe_key": job.dedupe_key,
                "resource": {"type": "section", "id": job.section_id},
                "user_id": job.user_id,
                "input": {
                    "sentences": job.sentences.iter()
                        .map(|sentence| json!({"id": sentence.id, "text": sentence.text}))
                        .collect::<Vec<Value>>(),
                },
            });
            self.submit(&body, job.idempotency_key).await
        })
    }

    fn collocations_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<PhraseState, AiMediaError>> {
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
                    let body: PhraseBody =
                        serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
                    Ok(PhraseState::Done(
                        body.output.map(|output| output.items).unwrap_or_default(),
                    ))
                }
                StatusCode::CONFLICT => {
                    let state = serde_json::from_slice::<NotReady>(&bytes)
                        .ok()
                        .and_then(|body| body.state);
                    match state.as_deref() {
                        Some("queued" | "running") => Ok(PhraseState::Pending),
                        Some("failed" | "cancelled") => Ok(PhraseState::Failed),
                        _ => Err(AiMediaError::Unavailable),
                    }
                }
                StatusCode::NOT_FOUND => Ok(PhraseState::Failed),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }

    fn create_sentence_check<'a>(
        &'a self,
        job: &'a SentenceCheckJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            let body = json!({
                "kind": "vocab.sentence_check",
                "priority": "minutes",
                "dedupe_key": job.dedupe_key,
                "resource": {"type": "card", "id": job.card_id},
                "user_id": job.user_id,
                "input": {"phrase": job.phrase, "sentence": job.sentence},
            });
            self.submit(&body, job.idempotency_key).await
        })
    }

    fn sentence_check_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<CheckState, AiMediaError>> {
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
                    let body: CheckBody =
                        serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
                    Ok(CheckState::Done(body.output))
                }
                StatusCode::CONFLICT => {
                    let state = serde_json::from_slice::<NotReady>(&bytes)
                        .ok()
                        .and_then(|body| body.state);
                    match state.as_deref() {
                        Some("queued" | "running") => Ok(CheckState::Pending),
                        Some("failed" | "cancelled") => Ok(CheckState::Failed),
                        _ => Err(AiMediaError::Unavailable),
                    }
                }
                StatusCode::NOT_FOUND => Ok(CheckState::Failed),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }

    fn create_grammar_feedback<'a>(
        &'a self,
        job: &'a GrammarFeedbackJob,
    ) -> BoxFuture<'a, Result<Uuid, AiMediaError>> {
        Box::pin(async move {
            let body = json!({
                "kind": "grammar.feedback",
                "priority": "now",
                "dedupe_key": format!("grammar-feedback:{}", job.answer_id),
                "resource": {"type": "grammar_answer", "id": job.answer_id},
                "user_id": job.user_id,
                "input": {
                    "topic_code": job.topic_code,
                    "error_codes": job.error_codes,
                    "task_en": job.task_en,
                    "sentence": job.sentence,
                },
            });
            self.submit(&body, job.answer_id).await
        })
    }

    fn grammar_feedback_result<'a>(
        &'a self,
        job_id: Uuid,
    ) -> BoxFuture<'a, Result<FeedbackState, AiMediaError>> {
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
                    let body: FeedbackBody =
                        serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
                    Ok(FeedbackState::Done(body.output.map(|output| {
                        FeedbackOutput {
                            needs_check: output.needs_check,
                            issues: output.issues,
                        }
                    })))
                }
                StatusCode::CONFLICT => {
                    let state = serde_json::from_slice::<NotReady>(&bytes)
                        .ok()
                        .and_then(|body| body.state);
                    match state.as_deref() {
                        Some("queued" | "running") => Ok(FeedbackState::Pending),
                        Some("failed" | "cancelled") => Ok(FeedbackState::Failed),
                        _ => Err(AiMediaError::Unavailable),
                    }
                }
                StatusCode::NOT_FOUND => Ok(FeedbackState::Failed),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }

    fn speak<'a>(&'a self, job: &'a SpeechJob) -> BoxFuture<'a, Result<Speech, AiMediaError>> {
        Box::pin(async move {
            let body = json!({
                "unit": job.unit,
                "text": job.text,
                "accent": job.accent.as_str(),
                "owner": "user",
                "user_id": job.user_id,
                "priority": "minutes",
            });
            let (status, retry_after, bytes) = self
                .post("/internal/v1/tts", &body, job.idempotency_key)
                .await?;
            let unreadable = |_| AiMediaError::Unavailable;
            match status {
                StatusCode::OK => {
                    let body: SpeechBody = serde_json::from_slice(&bytes).map_err(unreadable)?;
                    Ok(Speech::Ready {
                        audio_id: body.audio_id,
                        fallback: body.fallback,
                    })
                }
                StatusCode::ACCEPTED => {
                    let body: Created = serde_json::from_slice(&bytes).map_err(unreadable)?;
                    Ok(Speech::Pending {
                        job_id: body.job_id,
                    })
                }
                StatusCode::UNPROCESSABLE_ENTITY => Ok(Speech::Unusable),
                StatusCode::TOO_MANY_REQUESTS => Err(AiMediaError::QuotaExceeded {
                    retry_after: retry_after.unwrap_or(DEFAULT_RETRY_AFTER),
                }),
                _ => Err(AiMediaError::Unavailable),
            }
        })
    }

    fn audio_links<'a>(
        &'a self,
        user_id: Uuid,
        audio_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>, AiMediaError>> {
        Box::pin(async move {
            let body = json!({"user_id": user_id, "audio_ids": audio_ids});
            let (status, _, bytes) = self
                .post("/internal/v1/tts/links", &body, Uuid::now_v7())
                .await?;
            if status != StatusCode::OK {
                return Err(AiMediaError::Unavailable);
            }
            let body: LinksBody =
                serde_json::from_slice(&bytes).map_err(|_| AiMediaError::Unavailable)?;
            Ok(body
                .items
                .into_iter()
                .map(|item| (item.audio_id, item.url))
                .collect())
        })
    }
}
