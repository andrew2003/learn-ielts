//! The draft material of an import, read from `content` while a job runs. It carries the correct
//! letters, so it is never stored, logged or put in a job input: the job holds only an import id.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use uuid::Uuid;

use super::AdapterError;
use crate::domain::codes::{JobCode, JobError};
use crate::domain::trap_mark::{MAX_MATERIAL_BYTES, Material, PURPOSE, SKILL};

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
async fn read_capped(mut response: reqwest::Response) -> Result<Vec<u8>, JobError> {
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| retryable())? {
        if bytes.len() + chunk.len() > MAX_MATERIAL_BYTES {
            return Err(JobError::permanent(JobCode::InputTooLarge));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

impl MaterialSource for HttpMaterial {
    fn fetch<'a>(
        &'a self,
        request: &'a MaterialRequest,
    ) -> BoxFuture<'a, Result<Material, JobError>> {
        Box::pin(async move {
            let claims = InternalClaims::for_service(ISSUER, &request.trace_id, self.clock.now());
            let token = self
                .key
                .sign(&claims)
                .map_err(|_| JobError::permanent(JobCode::Internal))?;
            let url = format!(
                "{}/internal/v1/imports/{}/material?purpose={PURPOSE}&skill={SKILL}&job_id={}",
                self.base, request.import_id, request.job_id
            );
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
            Material::parse(&read_capped(response).await?)
        })
    }
}

/// Serves a fixed answer and remembers what was asked, for tests.
pub struct FakeMaterial {
    answer: Mutex<Result<Material, JobError>>,
    asked: Mutex<Vec<MaterialRequest>>,
}

impl FakeMaterial {
    pub fn new(answer: Result<Material, JobError>) -> Self {
        Self {
            answer: Mutex::new(answer),
            asked: Mutex::new(Vec::new()),
        }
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
}
