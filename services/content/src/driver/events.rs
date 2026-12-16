//! The end of an ai-media job, as an event. The handler only marks the row of the job in
//! `import_jobs`; it makes no HTTP call and reads no result.

use common::events::{EventHandler, HandlerError, ReceivedEvent};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub const CONSUMER: &str = "content-import-driver";
pub const COMPLETED: &str = "ai-media.job.completed.v1";
pub const FAILED: &str = "ai-media.job.failed.v1";
const OUR_SERVICE: &str = "content";
const MAX_CODE_CHARS: usize = 60;

pub struct JobEvents;

fn uuid_of(value: &Value) -> Option<Uuid> {
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

impl EventHandler for JobEvents {
    async fn handle(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: &ReceivedEvent,
    ) -> Result<(), HandlerError> {
        let payload = &event.payload;
        let done = match event.subject.as_str() {
            COMPLETED => {
                if payload["requested_by"].as_str() != Some(OUR_SERVICE) {
                    return Ok(());
                }
                true
            }
            FAILED => false,
            _ => return Ok(()),
        };
        let Some(job_id) = uuid_of(&payload["job_id"]) else {
            return Ok(());
        };
        let outcome = if done { "done" } else { "failed" };
        let code = payload["code"]
            .as_str()
            .filter(|code| !code.is_empty() && code.chars().count() <= MAX_CODE_CHARS)
            .map(str::to_owned);
        let retryable = payload["retryable"].as_bool();
        let page = payload["page"]
            .as_i64()
            .and_then(|page| i32::try_from(page).ok())
            .filter(|page| *page >= 1);
        let kind = payload["kind"].as_str().unwrap_or_default();
        let marked = sqlx::query(
            "UPDATE import_jobs SET state = $2, code = $3, retryable = $4, finished_at = $5, \
             page = $7 WHERE job_id = $1 AND kind = $6 AND state = 'waiting'",
        )
        .bind(job_id)
        .bind(outcome)
        .bind(&code)
        .bind(retryable)
        .bind(event.occurred_at)
        .bind(kind)
        .bind(page)
        .execute(&mut **transaction)
        .await?;
        if marked.rows_affected() == 1 {
            return Ok(());
        }
        if payload["resource"]["type"].as_str() != Some("import") {
            return Ok(());
        }
        let Some(import_id) = uuid_of(&payload["resource"]["id"]) else {
            return Ok(());
        };
        sqlx::query(
            "INSERT INTO import_job_events (job_id, import_id, kind, outcome, code, retryable, received_at, page) \
             SELECT $1, $2, $3, $4, $5, $6, $7, $8 WHERE EXISTS ( \
                 SELECT 1 FROM import_jobs WHERE import_id = $2 AND kind = $3 \
                   AND job_id IS NULL AND state = 'new') \
             ON CONFLICT DO NOTHING",
        )
        .bind(job_id)
        .bind(import_id)
        .bind(kind)
        .bind(outcome)
        .bind(&code)
        .bind(retryable)
        .bind(event.occurred_at)
        .bind(page)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }
}
