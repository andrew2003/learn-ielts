//! Saving answer operations. The caller holds the attempt row locked, so two requests on one
//! attempt never interleave: whatever order they arrive in, each question ends with the answer
//! of the highest `seq`.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::attempts::raise_version;
use crate::domain::ops::{self, Merge, Op, Reject};

/// The answer that stands for a question.
#[derive(Debug, Clone, PartialEq)]
pub struct Current {
    pub question_id: Uuid,
    pub value: Value,
    pub seq: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rejected {
    pub op_id: Uuid,
    pub reason: Reject,
    pub current: Option<Current>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SaveOutcome {
    pub applied: Vec<Uuid>,
    pub rejected: Vec<Rejected>,
    pub version: i32,
}

#[derive(sqlx::FromRow)]
struct CurrentRow {
    question_id: Uuid,
    value: Json<Value>,
    seq: i32,
}

impl From<CurrentRow> for Current {
    fn from(row: CurrentRow) -> Self {
        Self {
            question_id: row.question_id,
            value: row.value.0,
            seq: row.seq,
        }
    }
}

pub async fn current(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    question_id: Uuid,
) -> Result<Option<Current>, sqlx::Error> {
    let row: Option<CurrentRow> = sqlx::query_as(
        "SELECT question_id, value, seq FROM attempt_responses \
         WHERE attempt_id = $1 AND question_id = $2",
    )
    .bind(attempt_id)
    .bind(question_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(Current::from))
}

/// The answer of every question that has one.
pub async fn all_current(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<Vec<Current>, sqlx::Error> {
    let rows: Vec<CurrentRow> = sqlx::query_as(
        "SELECT question_id, value, seq FROM attempt_responses WHERE attempt_id = $1 \
         ORDER BY seq, question_id",
    )
    .bind(attempt_id)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(Current::from).collect())
}

#[derive(sqlx::FromRow)]
struct StoredOp {
    question_id: Uuid,
    reject_reason: Option<String>,
}

async fn insert_op(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    op: &Op,
    outcome: &str,
    reason: Option<Reject>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO attempt_ops (attempt_id, op_id, seq, question_id, value, client_ts, \
         received_at, outcome, reject_reason) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (attempt_id, op_id) DO NOTHING",
    )
    .bind(attempt_id)
    .bind(op.op_id)
    .bind(op.seq)
    .bind(op.question_id)
    .bind(Json(&op.value))
    .bind(op.client_ts)
    .bind(now)
    .bind(outcome)
    .bind(reason.map(Reject::code))
    .execute(conn)
    .await?;
    Ok(())
}

/// After the attempt is submitted: keep every operation, grade none, change no answer.
pub async fn store_aside(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    ops: &[Op],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    for op in ops {
        insert_op(conn, attempt_id, op, "aside", None, now).await?;
    }
    Ok(())
}

/// Applies `ops` in the order given. `question_types` is the snapshot's question id to type.
pub async fn apply_ops(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    question_types: &BTreeMap<Uuid, String>,
    ops: &[Op],
    now: OffsetDateTime,
) -> Result<SaveOutcome, sqlx::Error> {
    let mut applied = Vec::new();
    let mut rejected = Vec::new();
    for op in ops {
        let known: Option<StoredOp> = sqlx::query_as(
            "SELECT question_id, reject_reason FROM attempt_ops \
             WHERE attempt_id = $1 AND op_id = $2",
        )
        .bind(attempt_id)
        .bind(op.op_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(stored) = known {
            match stored.reject_reason.as_deref().and_then(Reject::parse) {
                Some(reason) => {
                    let current = if reason.has_current() {
                        current(&mut *conn, attempt_id, stored.question_id).await?
                    } else {
                        None
                    };
                    rejected.push(Rejected {
                        op_id: op.op_id,
                        reason,
                        current,
                    });
                }
                None => applied.push(op.op_id),
            }
            continue;
        }
        match decide(&mut *conn, attempt_id, question_types, op, now).await? {
            Decision::Apply => {
                sqlx::query(
                    "INSERT INTO attempt_responses (attempt_id, question_id, value, seq, op_id, \
                     updated_at) VALUES ($1, $2, $3, $4, $5, $6) \
                     ON CONFLICT (attempt_id, question_id) DO UPDATE SET value = EXCLUDED.value, \
                     seq = EXCLUDED.seq, op_id = EXCLUDED.op_id, updated_at = EXCLUDED.updated_at",
                )
                .bind(attempt_id)
                .bind(op.question_id)
                .bind(Json(&op.value))
                .bind(op.seq)
                .bind(op.op_id)
                .bind(now)
                .execute(&mut *conn)
                .await?;
                insert_op(&mut *conn, attempt_id, op, "applied", None, now).await?;
                raise_version(&mut *conn, attempt_id, op.seq, now).await?;
                applied.push(op.op_id);
            }
            Decision::Reject(reason) => {
                insert_op(&mut *conn, attempt_id, op, "rejected", Some(reason), now).await?;
                let current = if reason.has_current() {
                    current(&mut *conn, attempt_id, op.question_id).await?
                } else {
                    None
                };
                rejected.push(Rejected {
                    op_id: op.op_id,
                    reason,
                    current,
                });
            }
        }
    }
    let version: i32 = sqlx::query_scalar("SELECT version FROM attempts WHERE id = $1")
        .bind(attempt_id)
        .fetch_one(conn)
        .await?;
    Ok(SaveOutcome {
        applied,
        rejected,
        version,
    })
}

enum Decision {
    Apply,
    Reject(Reject),
}

async fn decide(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    question_types: &BTreeMap<Uuid, String>,
    op: &Op,
    now: OffsetDateTime,
) -> Result<Decision, sqlx::Error> {
    if ops::is_future(op.client_ts, now) {
        return Ok(Decision::Reject(Reject::FutureTimestamp));
    }
    let Some(question_type) = question_types.get(&op.question_id) else {
        return Ok(Decision::Reject(Reject::UnknownQuestion));
    };
    if !ops::fits_question(&op.value, question_type) {
        return Ok(Decision::Reject(Reject::InvalidValue));
    }
    let revealed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM attempt_reveals WHERE attempt_id = $1 AND question_id = $2)",
    )
    .bind(attempt_id)
    .bind(op.question_id)
    .fetch_one(&mut *conn)
    .await?;
    if revealed {
        return Ok(Decision::Reject(Reject::Revealed));
    }
    let stored = current(conn, attempt_id, op.question_id).await?;
    Ok(match ops::merge(stored.map(|found| found.seq), op.seq) {
        Merge::Apply => Decision::Apply,
        Merge::Reject(reason) => Decision::Reject(reason),
    })
}
