//! Suggested phrases: the reference list, the lessons being read and what was found. Every query
//! about a learner carries `user_id`. Phrases and sentences are never logged.

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::collocation_source::Keys;
use crate::vocab::listed::ListKey;

/// Rows written by one statement of an import.
const INSERT_CHUNK: usize = 5_000;

/// Replaces every row of the source with these keys, or changes nothing.
pub async fn replace_source(
    pool: &PgPool,
    source: &str,
    licence: &str,
    keys: &Keys,
) -> Result<(), StoreError> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM collocation_source_keys WHERE source = $1")
        .bind(source)
        .execute(&mut *tx)
        .await?;
    let rows: Vec<(&String, &bool)> = keys.iter().collect();
    for chunk in rows.chunks(INSERT_CHUNK) {
        let texts: Vec<&str> = chunk.iter().map(|(key, _)| key.as_str()).collect();
        let turns: Vec<bool> = chunk.iter().map(|(_, any_order)| **any_order).collect();
        sqlx::query(
            "INSERT INTO collocation_source_keys (source, key, licence, words, any_order) \
             SELECT $1, t.key, $2, string_to_array(t.key, ' '), t.any_order \
             FROM unnest($3::text[], $4::boolean[]) AS t (key, any_order)",
        )
        .bind(source)
        .bind(licence)
        .bind(texts)
        .bind(turns)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn has_source(conn: &mut PgConnection, source: &str) -> Result<bool, StoreError> {
    let row = sqlx::query(
        "SELECT EXISTS (SELECT 1 FROM collocation_source_keys WHERE source = $1) AS found",
    )
    .bind(source)
    .fetch_one(conn)
    .await?;
    Ok(row.try_get("found")?)
}

/// The entries of the source that hold any of these words.
pub async fn keys_with(
    conn: &mut PgConnection,
    source: &str,
    words: &[String],
) -> Result<Vec<ListKey>, StoreError> {
    let rows = sqlx::query(
        "SELECT words, any_order FROM collocation_source_keys \
         WHERE source = $1 AND words && $2::text[]",
    )
    .bind(source)
    .bind(words)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(ListKey {
                words: row.try_get("words")?,
                any_order: row.try_get("any_order")?,
            })
        })
        .collect()
}

/// Queues a reading of each section of the learner's latest graded listening attempts that was
/// never queued.
pub async fn queue_recent(
    conn: &mut PgConnection,
    user_id: Uuid,
    attempts: i64,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO collocation_scans (user_id, section_id, next_at, created_at) \
         SELECT DISTINCT $1::uuid, s.section_id, $3::timestamptz, $3::timestamptz FROM (\
             SELECT attempt_id FROM graded_events \
             WHERE user_id = $1 AND skill = 'listening' \
             GROUP BY attempt_id ORDER BY min(occurred_at) DESC, attempt_id DESC LIMIT $2) recent \
         JOIN graded_events g ON g.attempt_id = recent.attempt_id AND g.user_id = $1 \
         CROSS JOIN LATERAL unnest(g.section_ids) AS s (section_id) \
         ON CONFLICT (user_id, section_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(attempts)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn any_pending(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, StoreError> {
    let row = sqlx::query(
        "SELECT EXISTS (SELECT 1 FROM collocation_scans \
         WHERE user_id = $1 AND state = 'pending') AS found",
    )
    .bind(user_id)
    .fetch_one(conn)
    .await?;
    Ok(row.try_get("found")?)
}

#[derive(Debug, Clone, Copy)]
pub struct Scan {
    pub user_id: Uuid,
    pub section_id: Uuid,
    pub job_id: Option<Uuid>,
    /// Failed tries in a row.
    pub tries: i32,
}

/// Readings due, taken for this sweep until the lease ends. The one call about every learner:
/// each row is then worked on with its own `user_id`.
pub async fn claim(
    pool: &PgPool,
    now: OffsetDateTime,
    lease: OffsetDateTime,
    limit: i64,
) -> Result<Vec<Scan>, StoreError> {
    let rows = sqlx::query(
        "UPDATE collocation_scans SET claimed_until = $2 WHERE (user_id, section_id) IN (\
         SELECT user_id, section_id FROM collocation_scans \
         WHERE state = 'pending' AND next_at <= $1 \
         AND (claimed_until IS NULL OR claimed_until <= $1) \
         ORDER BY next_at LIMIT $3 FOR UPDATE SKIP LOCKED) \
         RETURNING user_id, section_id, job_id, tries",
    )
    .bind(now)
    .bind(lease)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Scan {
                user_id: row.try_get("user_id")?,
                section_id: row.try_get("section_id")?,
                job_id: row.try_get("job_id")?,
                tries: row.try_get("tries")?,
            })
        })
        .collect()
}

pub async fn wait(
    pool: &PgPool,
    scan: &Scan,
    job_id: Option<Uuid>,
    tries: i32,
    at: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE collocation_scans SET job_id = $3, tries = $4, next_at = $5, \
         claimed_until = NULL WHERE user_id = $1 AND section_id = $2",
    )
    .bind(scan.user_id)
    .bind(scan.section_id)
    .bind(job_id)
    .bind(tries)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn finish(
    conn: &mut PgConnection,
    user_id: Uuid,
    section_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE collocation_scans SET state = 'done', job_id = NULL, claimed_until = NULL \
         WHERE user_id = $1 AND section_id = $2",
    )
    .bind(user_id)
    .bind(section_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// A listed phrase found in a lesson.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub section_id: Uuid,
    pub sentence_id: Uuid,
    pub phrase: String,
    pub pattern: String,
    pub meaning_vi: String,
    pub l1_match: String,
    pub evidence: String,
    pub flags: Vec<String>,
}

/// A phrase the learner was already suggested stays as it was.
pub async fn add(
    conn: &mut PgConnection,
    user_id: Uuid,
    phrase_key: &str,
    found: &Suggestion,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO collocation_suggestions (user_id, section_id, phrase_key, sentence_id, \
         phrase, pattern, meaning_vi, l1_match, evidence, flags, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
         ON CONFLICT (user_id, phrase_key) DO NOTHING",
    )
    .bind(user_id)
    .bind(found.section_id)
    .bind(phrase_key)
    .bind(found.sentence_id)
    .bind(&found.phrase)
    .bind(&found.pattern)
    .bind(&found.meaning_vi)
    .bind(&found.l1_match)
    .bind(&found.evidence)
    .bind(&found.flags)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

fn suggestion_of(row: &PgRow) -> Result<Suggestion, StoreError> {
    Ok(Suggestion {
        section_id: row.try_get("section_id")?,
        sentence_id: row.try_get("sentence_id")?,
        phrase: row.try_get("phrase")?,
        pattern: row.try_get("pattern")?,
        meaning_vi: row.try_get("meaning_vi")?,
        l1_match: row.try_get("l1_match")?,
        evidence: row.try_get("evidence")?,
        flags: row.try_get("flags")?,
    })
}

/// The learner's suggestions, newest first, without phrases they have a card of.
pub async fn latest(
    conn: &mut PgConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<Suggestion>, StoreError> {
    let rows = sqlx::query(
        "SELECT section_id, sentence_id, phrase, pattern, meaning_vi, l1_match, evidence, flags \
         FROM collocation_suggestions s WHERE s.user_id = $1 AND NOT EXISTS (\
             SELECT 1 FROM cards c WHERE c.user_id = $1 AND c.kind = 'collocation' \
             AND c.deleted_at IS NULL AND c.headword_key = s.phrase_key) \
         ORDER BY created_at DESC, phrase_key LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter().map(suggestion_of).collect()
}
