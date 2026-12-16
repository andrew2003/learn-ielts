//! Grouped counts for the error statistics: two queries, none per row. Every query carries
//! `user_id`; wrong answers use the counted-error rule of [`super::counted`].

use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use crate::stats::{RightGroup, WrongGroup};

/// Counted wrong answers with `previous_from <= occurred_at < to`, grouped by skill, type, cause,
/// day and period (`from` and later is the current one). `mode` is `exam`, `practice` or `all`.
pub async fn wrong_groups(
    conn: &mut PgConnection,
    user_id: Uuid,
    mode: &str,
    previous_from: OffsetDateTime,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<WrongGroup>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT skill, COALESCE(question_type, 'other') AS question_type, \
         COALESCE(cause, 'NEEDS_CHECK') AS cause, \
         (occurred_at AT TIME ZONE 'UTC')::date AS day, occurred_at >= $5 AS current, \
         count(*) AS total \
         FROM error_instances WHERE user_id = $1 AND ",
        crate::counted_sql!(),
        " AND ($2 = 'all' OR mode = $2) AND occurred_at >= $3 AND occurred_at < $4 \
         GROUP BY skill, 2, 3, 4, 5"
    ))
    .bind(user_id)
    .bind(mode)
    .bind(previous_from)
    .bind(to)
    .bind(from)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(WrongGroup {
                skill: row.try_get("skill")?,
                question_type: row.try_get("question_type")?,
                cause: row.try_get("cause")?,
                day: row.try_get("day")?,
                current: row.try_get("current")?,
                count: row.try_get("total")?,
            })
        })
        .collect()
}

/// Right answers in the same window, grouped by skill, type, day and period.
pub async fn right_groups(
    conn: &mut PgConnection,
    user_id: Uuid,
    mode: &str,
    previous_from: OffsetDateTime,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<RightGroup>, StoreError> {
    let rows = sqlx::query(
        "SELECT skill, question_type, (occurred_at AT TIME ZONE 'UTC')::date AS day, \
         occurred_at >= $5 AS current, count(*) AS total \
         FROM correct_answers WHERE user_id = $1 AND ($2 = 'all' OR mode = $2) \
         AND occurred_at >= $3 AND occurred_at < $4 GROUP BY skill, 2, 3, 4",
    )
    .bind(user_id)
    .bind(mode)
    .bind(previous_from)
    .bind(to)
    .bind(from)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(RightGroup {
                skill: row.try_get("skill")?,
                question_type: row.try_get("question_type")?,
                day: row.try_get("day")?,
                current: row.try_get("current")?,
                count: row.try_get("total")?,
            })
        })
        .collect()
}
