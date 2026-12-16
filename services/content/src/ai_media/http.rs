//! The real client: `reqwest` over HTTP with a signed service token.

use std::sync::Arc;
use std::time::Duration;

use common::auth::{INTERNAL_AUTH_HEADER, InternalClaims, InternalKey};
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{AiMedia, ClientError, JobResult, NewJob, ResultWarning};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RESPONSE_BYTES: usize = 8 * 1_048_576;
const IDEMPOTENCY_HEADER: &str = "Idempotency-Key";
const SERVICE_NAME: &str = "content";
const JOBS_PATH: &str = "/internal/v1/jobs";

pub struct HttpAiMedia {
    http: reqwest::Client,
    base: String,
    key: InternalKey,
    clock: Arc<dyn Clock>,
}

impl HttpAiMedia {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, ClientError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|_| ClientError::Permanent)?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            key,
            clock,
        })
    }

    fn token(&self, trace: &str) -> Result<String, ClientError> {
        let claims = InternalClaims::for_service(SERVICE_NAME, trace, self.clock.now());
        self.key.sign(&claims).map_err(|_| ClientError::Permanent)
    }
}

fn classify(status: StatusCode) -> ClientError {
    if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        ClientError::Retryable
    } else {
        ClientError::Permanent
    }
}

async fn read_json(mut response: reqwest::Response) -> Result<Value, ClientError> {
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ClientError::Retryable)? {
        if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(ClientError::Permanent);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ClientError::Permanent)
}

impl AiMedia for HttpAiMedia {
    fn create_job<'a>(&'a self, job: &'a NewJob) -> BoxFuture<'a, Result<Uuid, ClientError>> {
        Box::pin(async move {
            let trace = Uuid::now_v7().to_string();
            let body = json!({
                "kind": job.kind,
                "priority": job.priority(),
                "dedupe_key": job.dedupe_key,
                "resource": {"type": job.resource_type, "id": job.resource_id},
                "user_id": job.user_id,
                "input": job.input,
            });
            let response = self
                .http
                .post(format!("{}{JOBS_PATH}", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token(&trace)?)
                .header(IDEMPOTENCY_HEADER, job.idempotency_key.to_string())
                .json(&body)
                .send()
                .await
                .map_err(|_| ClientError::Retryable)?;
            if !response.status().is_success() {
                return Err(classify(response.status()));
            }
            let value = read_json(response).await?;
            value["job_id"]
                .as_str()
                .and_then(|text| Uuid::parse_str(text).ok())
                .ok_or(ClientError::Permanent)
        })
    }

    fn result<'a>(
        &'a self,
        job_id: Uuid,
        _import_id: Uuid,
    ) -> BoxFuture<'a, Result<JobResult, ClientError>> {
        Box::pin(async move {
            let trace = Uuid::now_v7().to_string();
            let response = self
                .http
                .get(format!("{}{JOBS_PATH}/{job_id}/result", self.base))
                .header(INTERNAL_AUTH_HEADER, self.token(&trace)?)
                .send()
                .await
                .map_err(|_| ClientError::Retryable)?;
            if response.status() == StatusCode::CONFLICT {
                return Err(ClientError::Retryable);
            }
            if !response.status().is_success() {
                return Err(classify(response.status()));
            }
            let value = read_json(response).await?;
            let warnings = value["warnings"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            Some(ResultWarning {
                                path: item["path"].as_str()?.to_owned(),
                                code: item["code"].as_str()?.to_owned(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(JobResult {
                schema: value["schema"].as_str().unwrap_or_default().to_owned(),
                output: match &value["output"] {
                    Value::Null => None,
                    other => Some(other.clone()),
                },
                warnings,
            })
        })
    }
}
