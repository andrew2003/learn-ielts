//! Translations of sentences, made for one learner. Every query carries `user_id`. The body of a
//! row is text of the learner's own file: never logged.

use std::collections::BTreeMap;

use sqlx::{PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;

/// The most rows one learner keeps. Beyond it an answer is still given but not stored.
pub const MAX_ROWS_PER_USER: i64 = 20_000;

pub const VI: &str = "vi";
pub const EN: &str = "en";

/// What is stored for a sentence text: its translation in each language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stored {
    pub vi: Option<String>,
    pub en: Option<String>,
}

/// The rows of this learner for these sentences made from exactly these texts (the hash).
pub async fn read(
    pool: &PgPool,
    user_id: Uuid,
    wanted: &[(Uuid, Vec<u8>)],
) -> Result<BTreeMap<Uuid, Stored>, StoreError> {
    let ids: Vec<Uuid> = wanted.iter().map(|(id, _)| *id).collect();
    let rows = sqlx::query(
        "SELECT sentence_id, lang, text_hash, body FROM sentence_translations \
         WHERE user_id = $1 AND sentence_id = ANY($2)",
    )
    .bind(user_id)
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    let mut found: BTreeMap<Uuid, Stored> = BTreeMap::new();
    for row in rows {
        let sentence_id: Uuid = row.try_get("sentence_id")?;
        let hash: Vec<u8> = row.try_get("text_hash")?;
        if !wanted
            .iter()
            .any(|(id, wanted_hash)| *id == sentence_id && *wanted_hash == hash)
        {
            continue;
        }
        let lang: String = row.try_get("lang")?;
        let body: String = row.try_get("body")?;
        let entry = found.entry(sentence_id).or_default();
        match lang.as_str() {
            VI => entry.vi = Some(body),
            EN => entry.en = Some(body),
            _ => return Err(StoreError::Corrupt),
        }
    }
    Ok(found)
}

/// A translation to keep.
#[derive(Debug, Clone)]
pub struct NewRow {
    pub sentence_id: Uuid,
    pub lang: &'static str,
    pub text_hash: Vec<u8>,
    pub body: String,
}

/// Keeps the rows in one transaction; a row that is already there stays as it is. Nothing is
/// stored when the learner would go over the row cap. Answers how many rows were added.
pub async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    rows: &[NewRow],
    now: OffsetDateTime,
) -> Result<u64, StoreError> {
    if rows.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    let held: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sentence_translations WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    if held + i64::try_from(rows.len()).unwrap_or(i64::MAX) > MAX_ROWS_PER_USER {
        return Ok(0);
    }
    let mut added = 0;
    for row in rows {
        let done = sqlx::query(
            "INSERT INTO sentence_translations (user_id, sentence_id, lang, text_hash, body, \
             created_at) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(row.sentence_id)
        .bind(row.lang)
        .bind(&row.text_hash)
        .bind(&row.body)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        added += done.rows_affected();
    }
    tx.commit().await?;
    Ok(added)
}
