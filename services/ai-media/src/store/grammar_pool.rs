//! The shared pool of grammar exercises that passed every check. It holds the content of an
//! exercise and its topic and nothing about a learner.

use std::collections::HashSet;

use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::domain::grammar_exercises::{Item, POOL_CAP};

/// What happened to an item offered to the pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    Stored,
    /// An item with this hash is already there.
    Duplicate,
    /// The topic holds [`POOL_CAP`] items.
    Full,
}

/// Up to `limit` items of the topic with one of these kinds and codes, the oldest first, leaving
/// out every hash in `avoid`.
pub async fn take(
    pool: &PgPool,
    topic_code: &str,
    kinds: &[String],
    error_codes: &[String],
    avoid: &[String],
    limit: i64,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT content FROM grammar_exercise_pool \
         WHERE topic_code = $1 AND kind = ANY($2) AND error_code = ANY($3) \
         AND NOT (hash = ANY($4)) \
         ORDER BY created_at, hash LIMIT $5",
    )
    .bind(topic_code)
    .bind(kinds)
    .bind(error_codes)
    .bind(avoid)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// The hashes of `hashes` that the pool already holds.
pub async fn existing(pool: &PgPool, hashes: &[String]) -> Result<HashSet<String>, sqlx::Error> {
    let found: Vec<String> =
        sqlx::query_scalar("SELECT hash FROM grammar_exercise_pool WHERE hash = ANY($1)")
            .bind(hashes)
            .fetch_all(pool)
            .await?;
    Ok(found.into_iter().collect())
}

/// Keeps one item, unless its hash is there or the topic is full.
pub async fn store(
    pool: &PgPool,
    topic_code: &str,
    level: u8,
    item: &Item,
    now: OffsetDateTime,
) -> Result<Stored, sqlx::Error> {
    let inserted = sqlx::query(
        "INSERT INTO grammar_exercise_pool \
            (hash, topic_code, level, error_code, kind, content, created_at) \
         SELECT $1, $2, $3, $4, $5, $6, $7 \
         WHERE (SELECT count(*) FROM grammar_exercise_pool WHERE topic_code = $2) < $8 \
         ON CONFLICT (hash) DO NOTHING",
    )
    .bind(&item.hash)
    .bind(topic_code)
    .bind(i16::from(level))
    .bind(item.error_code.to_string())
    .bind(&item.kind)
    .bind(item.to_value())
    .bind(now)
    .bind(POOL_CAP)
    .execute(pool)
    .await?
    .rows_affected();
    if inserted > 0 {
        return Ok(Stored::Stored);
    }
    let there: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM grammar_exercise_pool WHERE hash = $1)")
            .bind(&item.hash)
            .fetch_one(pool)
            .await?;
    Ok(if there {
        Stored::Duplicate
    } else {
        Stored::Full
    })
}
