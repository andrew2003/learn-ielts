//! The checks of sentences learners wrote with their phrases. Every query about a learner carries
//! `user_id`. Sentences and comments are never logged.

use sqlx::{PgConnection, PgPool, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;

#[derive(Debug, Clone)]
pub struct NewCheck<'a> {
    pub card_id: Uuid,
    pub op_id: Uuid,
    pub sentence: &'a str,
    pub study_day: Date,
}

/// Queues the check of a sentence. Nothing is added for an answer already queued, or past
/// `per_day` sentences of the study day.
pub async fn add(
    conn: &mut PgConnection,
    user_id: Uuid,
    check: &NewCheck<'_>,
    per_day: i64,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO collocation_sentence_checks \
         (user_id, card_id, op_id, sentence, study_day, next_at, created_at) \
         SELECT $1, $2, $3, $4, $5, $6, $6 WHERE (\
             SELECT count(*) FROM collocation_sentence_checks \
             WHERE user_id = $1 AND study_day = $5) < $7 \
         ON CONFLICT (user_id, op_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(check.card_id)
    .bind(check.op_id)
    .bind(check.sentence)
    .bind(check.study_day)
    .bind(now)
    .bind(per_day)
    .execute(conn)
    .await?;
    Ok(())
}

/// What a model said about a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub verdict: String,
    pub comment_vi: String,
    pub comment_en: String,
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub sentence: String,
    pub state: String,
    pub verdict: Option<Verdict>,
}

/// The check of the last sentence the learner wrote with the phrase.
pub async fn latest(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<Option<Check>, StoreError> {
    let row = sqlx::query(
        "SELECT sentence, state, verdict, comment_vi, comment_en, suggestion \
         FROM collocation_sentence_checks WHERE user_id = $1 AND card_id = $2 \
         ORDER BY created_at DESC, op_id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(card_id)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let verdict: Option<String> = row.try_get("verdict")?;
    let comment_vi: Option<String> = row.try_get("comment_vi")?;
    let comment_en: Option<String> = row.try_get("comment_en")?;
    let suggestion: Option<String> = row.try_get("suggestion")?;
    Ok(Some(Check {
        sentence: row.try_get("sentence")?,
        state: row.try_get("state")?,
        verdict: verdict.map(|verdict| Verdict {
            verdict,
            comment_vi: comment_vi.unwrap_or_default(),
            comment_en: comment_en.unwrap_or_default(),
            suggestion,
        }),
    }))
}

#[derive(Debug, Clone)]
pub struct Claimed {
    pub user_id: Uuid,
    pub card_id: Uuid,
    pub op_id: Uuid,
    pub sentence: String,
    pub job_id: Option<Uuid>,
    /// Failed tries in a row.
    pub tries: i32,
}

/// Checks due, taken for this sweep until the lease ends. The one call about every learner:
/// each row is then worked on with its own `user_id`.
pub async fn claim(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Claimed>, StoreError> {
    let rows = sqlx::query(
        "UPDATE collocation_sentence_checks SET claimed_until = $2 WHERE (user_id, op_id) IN (\
         SELECT user_id, op_id FROM collocation_sentence_checks \
         WHERE state = 'pending' AND next_at <= $1 \
         AND (claimed_until IS NULL OR claimed_until <= $1) \
         ORDER BY next_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         RETURNING user_id, card_id, op_id, sentence, job_id, tries",
    )
    .bind(now)
    .bind(lease)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Claimed {
                user_id: row.try_get("user_id")?,
                card_id: row.try_get("card_id")?,
                op_id: row.try_get("op_id")?,
                sentence: row.try_get("sentence")?,
                job_id: row.try_get("job_id")?,
                tries: row.try_get("tries")?,
            })
        })
        .collect()
}

pub async fn wait(
    pool: &PgPool,
    claimed: &Claimed,
    job_id: Option<Uuid>,
    tries: i32,
    at: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE collocation_sentence_checks SET job_id = $3, tries = $4, next_at = $5, \
         claimed_until = NULL WHERE user_id = $1 AND op_id = $2",
    )
    .bind(claimed.user_id)
    .bind(claimed.op_id)
    .bind(job_id)
    .bind(tries)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}

/// The end of a check: `ready` with what was said, or `failed`.
pub async fn finish(
    pool: &PgPool,
    claimed: &Claimed,
    verdict: Option<&Verdict>,
) -> Result<(), StoreError> {
    let state = if verdict.is_some() { "ready" } else { "failed" };
    sqlx::query(
        "UPDATE collocation_sentence_checks SET state = $3, verdict = $4, comment_vi = $5, \
         comment_en = $6, suggestion = $7, job_id = NULL, claimed_until = NULL \
         WHERE user_id = $1 AND op_id = $2",
    )
    .bind(claimed.user_id)
    .bind(claimed.op_id)
    .bind(state)
    .bind(verdict.map(|said| said.verdict.as_str()))
    .bind(verdict.map(|said| said.comment_vi.as_str()))
    .bind(verdict.map(|said| said.comment_en.as_str()))
    .bind(verdict.and_then(|said| said.suggestion.as_deref()))
    .execute(pool)
    .await?;
    Ok(())
}
