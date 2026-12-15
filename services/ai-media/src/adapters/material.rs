//! The draft material of an import, read from `content` while a job runs, for one purpose: the
//! trap marks (which carry the correct letters) or the proposed answers (which carry no key). It is
//! never stored, logged or put in a job input: the job holds only an import id.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use uuid::Uuid;

use super::AdapterError;
use crate::domain::answer_suggest::{self, AnswerMaterial};
use crate::domain::classify::{self, CompletedTest};
use crate::domain::codes::{JobCode, JobError};
use crate::domain::trap_mark::{self, MAX_MATERIAL_BYTES, Material, SKILL};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(20);
/// The token says who calls; `content` sees the service that asks, not a person.
pub const ISSUER: &str = "ai-media";

/// Which material, for which job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialRequest {
    pub import_id: Uuid,
    pub job_id: Uuid,
    pub trace_id: String,
}

pub trait MaterialSource: Send + Sync {
    /// The checked material. An answer that is not usable is a job error: a missing import or a
    /// refusal is permanent, a server that cannot answer is retryable, a body over a limit is
    /// `INPUT_TOO_LARGE`.
    fn fetch<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<Material, JobError>>;

    /// The checked material of `purpose=answer_suggest`: the transcript and the questions that
    /// have no answer, never a key. Same errors as [`MaterialSource::fetch`].
    fn fetch_unanswered<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<AnswerMaterial, JobError>>;
}

/// Which completed test, for which job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifyRequest {
    pub version_id: Uuid,
    pub job_id: Uuid,
    pub trace_id: String,
}

/// The completed test of a version, read from `content` while a classify job runs. It holds no
/// answer and no key. Kept apart from [`MaterialSource`] so the fakes of the import kinds stay as
/// they are.
pub trait ClassifyMaterial: Send + Sync {
    /// The checked material. A version that does not exist or is refused is a permanent
    /// `INPUT_INVALID`; a server that cannot answer is retryable; a body over 1 MiB is
    /// `INPUT_TOO_LARGE`.
    fn fetch<'a>(
        &'a self,
        request: &'a ClassifyRequest,
    ) -> BoxFuture<'a, Result<CompletedTest, JobError>>;
}

pub struct HttpMaterial {
    http: reqwest::Client,
    base: String,
    key: InternalKey,
    clock: Arc<dyn Clock>,
}

impl HttpMaterial {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, AdapterError> {
        Self::with_timeout(base, key, clock, TOTAL_TIMEOUT)
    }

    /// The same client with its own limit for one call.
    pub fn with_timeout(
        base: &str,
        key: InternalKey,
        clock: Arc<dyn Clock>,
        total: Duration,
    ) -> Result<Self, AdapterError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(total)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| AdapterError::HttpClient)?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            key,
            clock,
        })
    }
}

fn retryable() -> JobError {
    JobError::retryable(JobCode::Internal)
}

/// The body, read up to the limit. One byte over is `INPUT_TOO_LARGE`.
async fn read_capped(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, JobError> {
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| retryable())? {
        if bytes.len() + chunk.len() > limit {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

impl HttpMaterial {
    /// The body of the `material` call of one purpose, read up to the limit.
    async fn body(&self, purpose: &str, request: &MaterialRequest) -> Result<Vec<u8>, JobError> {
        let url = format!(
            "{}/internal/v1/imports/{}/material?purpose={purpose}&skill={SKILL}&job_id={}",
            self.base, request.import_id, request.job_id
        );
        self.get(&url, &request.trace_id, MAX_MATERIAL_BYTES).await
    }

    async fn get(&self, url: &str, trace_id: &str, limit: usize) -> Result<Vec<u8>, JobError> {
        let claims = InternalClaims::for_service(ISSUER, trace_id, self.clock.now());
        let token = self
            .key
            .sign(&claims)
            .map_err(|_| JobError::permanent(JobCode::Internal))?;
        let response = self
            .http
            .get(url)
            .header(INTERNAL_AUTH_HEADER, token)
            .send()
            .await
            .map_err(|_| retryable())?;
        let status = response.status();
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(retryable());
        }
        if !status.is_success() {
            return Err(JobError::permanent(JobCode::InputInvalid));
        }
        read_capped(response, limit).await
    }
}

impl ClassifyMaterial for HttpMaterial {
    fn fetch<'a>(
        &'a self,
        request: &'a ClassifyRequest,
    ) -> BoxFuture<'a, Result<CompletedTest, JobError>> {
        Box::pin(async move {
            let url = format!(
                "{}/internal/v1/versions/{}/material?purpose={}&skill={}&job_id={}",
                self.base,
                request.version_id,
                classify::PURPOSE,
                classify::SKILL,
                request.job_id
            );
            let body = self
                .get(&url, &request.trace_id, classify::MAX_MATERIAL_BYTES)
                .await?;
            CompletedTest::parse(&body)
        })
    }
}

impl MaterialSource for HttpMaterial {
    fn fetch<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<Material, JobError>> {
        Box::pin(async move { Material::parse(&self.body(trap_mark::PURPOSE, request).await?) })
    }

    fn fetch_unanswered<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<AnswerMaterial, JobError>> {
        Box::pin(async move {
            AnswerMaterial::parse(&self.body(answer_suggest::PURPOSE, request).await?)
        })
    }
}

/// Serves a fixed completed test and remembers what was asked, for tests.
pub struct FakeClassifyMaterial {
    answer: Mutex<Result<CompletedTest, JobError>>,
    asked: Mutex<Vec<ClassifyRequest>>,
}

impl FakeClassifyMaterial {
    pub fn new(answer: Result<CompletedTest, JobError>) -> Self {
        Self {
            answer: Mutex::new(answer),
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn requests(&self) -> Vec<ClassifyRequest> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl ClassifyMaterial for FakeClassifyMaterial {
    fn fetch<'a>(
        &'a self,
        request: &'a ClassifyRequest,
    ) -> BoxFuture<'a, Result<CompletedTest, JobError>> {
        Box::pin(async move {
            self.asked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(request.clone());
            self.answer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        })
    }
}

/// Serves a fixed answer and remembers what was asked, for tests.
pub struct FakeMaterial {
    answer: Mutex<Result<Material, JobError>>,
    unanswered: Mutex<Result<AnswerMaterial, JobError>>,
    asked: Mutex<Vec<MaterialRequest>>,
    asked_unanswered: Mutex<Vec<MaterialRequest>>,
}

impl FakeMaterial {
    pub fn new(answer: Result<Material, JobError>) -> Self {
        Self {
            answer: Mutex::new(answer),
            unanswered: Mutex::new(Err(JobError::permanent(JobCode::InputInvalid))),
            asked: Mutex::new(Vec::new()),
            asked_unanswered: Mutex::new(Vec::new()),
        }
    }

    /// A fake that serves `answer` for the proposed-answers purpose (and nothing for the other).
    pub fn for_unanswered(answer: Result<AnswerMaterial, JobError>) -> Self {
        let fake = Self::new(Err(JobError::permanent(JobCode::InputInvalid)));
        fake.set_unanswered(answer);
        fake
    }

    pub fn set_unanswered(&self, answer: Result<AnswerMaterial, JobError>) {
        *self
            .unanswered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = answer;
    }

    /// The requests made for the proposed-answers purpose.
    pub fn unanswered_requests(&self) -> Vec<MaterialRequest> {
        self.asked_unanswered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn set(&self, answer: Result<Material, JobError>) {
        *self
            .answer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = answer;
    }

    pub fn requests(&self) -> Vec<MaterialRequest> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl MaterialSource for FakeMaterial {
    fn fetch<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<Material, JobError>> {
        Box::pin(async move {
            self.asked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(request.clone());
            self.answer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        })
    }

    fn fetch_unanswered<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<AnswerMaterial, JobError>> {
        Box::pin(async move {
            self.asked_unanswered
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(request.clone());
            self.unanswered
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        })
    }
}
