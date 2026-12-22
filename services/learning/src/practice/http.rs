//! The real client of `practice`.

use std::sync::Arc;

use common::auth::InternalKey;
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::{ActiveExam, AttemptDetail, AttemptSummary, DetailError, Practice, PracticeError};
use crate::http::ServiceClient;

pub struct HttpPractice {
    client: ServiceClient,
}

impl HttpPractice {
    pub fn new(base: &str, key: InternalKey, clock: Arc<dyn Clock>) -> Result<Self, PracticeError> {
        let client =
            ServiceClient::new(base, key, clock).map_err(|_| PracticeError::Unavailable)?;
        Ok(Self { client })
    }
}

#[derive(Deserialize)]
struct Reply {
    attempt_id: Option<Uuid>,
    section_ids: Vec<Uuid>,
}

impl Practice for HttpPractice {
    fn active_exam<'a>(
        &'a self,
        user_id: Uuid,
    ) -> BoxFuture<'a, Result<ActiveExam, PracticeError>> {
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!("/internal/v1/users/{user_id}/active-exam"))
                .await
                .map_err(|_| PracticeError::Unavailable)?;
            if status != StatusCode::OK {
                return Err(PracticeError::Unavailable);
            }
            let reply: Reply =
                serde_json::from_slice(&bytes).map_err(|_| PracticeError::Unavailable)?;
            Ok(ActiveExam {
                attempt_id: reply.attempt_id,
                section_ids: reply.section_ids,
            })
        })
    }

    fn attempt_detail<'a>(
        &'a self,
        user_id: Uuid,
        attempt_id: Uuid,
        grade_version: Option<i32>,
    ) -> BoxFuture<'a, Result<AttemptDetail, DetailError>> {
        Box::pin(async move {
            let version = grade_version.map_or_else(String::new, |v| format!("&grade_version={v}"));
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/attempts/{attempt_id}/detail?user_id={user_id}{version}"
                ))
                .await
                .map_err(|_| DetailError::Unavailable)?;
            match status {
                StatusCode::OK => {
                    serde_json::from_slice(&bytes).map_err(|_| DetailError::Unavailable)
                }
                StatusCode::NOT_FOUND => Err(DetailError::NotFound),
                StatusCode::CONFLICT => Err(DetailError::NotGraded),
                _ => Err(DetailError::Unavailable),
            }
        })
    }

    fn attempt_summary<'a>(
        &'a self,
        user_id: Uuid,
        attempt_id: Uuid,
    ) -> BoxFuture<'a, Result<AttemptSummary, DetailError>> {
        Box::pin(async move {
            let (status, bytes) = self
                .client
                .get(&format!(
                    "/internal/v1/attempts/{attempt_id}?user_id={user_id}"
                ))
                .await
                .map_err(|_| DetailError::Unavailable)?;
            match status {
                StatusCode::OK => {
                    serde_json::from_slice(&bytes).map_err(|_| DetailError::Unavailable)
                }
                StatusCode::NOT_FOUND => Err(DetailError::NotFound),
                _ => Err(DetailError::Unavailable),
            }
        })
    }
}
