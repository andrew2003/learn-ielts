//! The real client of `practice`.

use std::sync::Arc;

use common::auth::InternalKey;
use common::events::Clock;
use futures_util::future::BoxFuture;
use reqwest::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::{ActiveExam, Practice, PracticeError};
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
}
