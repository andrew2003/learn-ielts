//! The errors a learner made in grammar, counted by code inside a window of their own calendar
//! days (F08-R03). Three sources count: the wrong answers to grammar exercises, the issues of
//! an own-sentence comment, and the rows of the error log. Every query carries `user_id`. Codes
//! and counts are never logged.

use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use super::grammar_reports::not_reported;
use super::zone;
use crate::counted_sql;

/// How many counted errors of one code make a repeated error.
pub const REPEAT_COUNT: i64 = 3;
/// How many study days of the learner, today included, the count looks at.
pub const REPEAT_DAYS: i64 = 7;

/// An error code made [`REPEAT_COUNT`] times or more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repeated {
    pub code: String,
    pub count: i64,
}

/// The codes that were made often enough, most errors first, then by code.
pub fn repeated(counts: &[(String, i64)]) -> Vec<Repeated> {
    let mut found: Vec<Repeated> = counts
        .iter()
        .filter(|(_, count)| *count >= REPEAT_COUNT)
        .map(|(code, count)| Repeated {
            code: code.clone(),
            count: *count,
        })
        .collect();
    found.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));
    found
}

/// Counted errors per code between `from` and `to` (both inclusive), most first.
pub async fn counts_between(
    conn: &mut PgConnection,
    user_id: Uuid,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<(String, i64)>, StoreError> {
    let sql = concat!(
        "SELECT code, count(*) AS errors FROM ( \
           SELECT a.error_code AS code FROM grammar_answers a \
            WHERE a.user_id = $1 AND a.counted AND a.correct = false \
              AND a.error_code IS NOT NULL AND a.created_at >= $2 AND a.created_at <= $3 AND ",
        not_reported!(),
        " \
           UNION ALL \
           SELECT issue ->> 'error_code' FROM grammar_answers a, \
                  jsonb_array_elements(CASE WHEN jsonb_typeof(a.feedback -> 'issues') = 'array' \
                  THEN a.feedback -> 'issues' ELSE '[]'::jsonb END) AS issue \
            WHERE a.user_id = $1 AND a.feedback_state = 'done' AND a.disputed_at IS NULL \
              AND (a.feedback ->> 'needs_check') = 'false' \
              AND a.created_at >= $2 AND a.created_at <= $3 AND ",
        not_reported!(),
        " \
           UNION ALL \
           SELECT code FROM error_instances \
            WHERE user_id = $1 AND ",
        counted_sql!(),
        " AND code IS NOT NULL AND occurred_at >= $2 AND occurred_at <= $3 \
         ) found WHERE code ~ '^[A-Z]{3}-[0-9]{2}$' \
         GROUP BY code ORDER BY errors DESC, code"
    );
    let rows = sqlx::query(sql)
        .bind(user_id)
        .bind(from)
        .bind(to)
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("code")?, row.try_get("errors")?)))
        .collect()
}

/// The first instant of the window: the start of the learner's day `days - 1` days before today.
pub async fn window_start(
    conn: &mut PgConnection,
    tz: &str,
    now: OffsetDateTime,
    days: i64,
) -> Result<OffsetDateTime, StoreError> {
    let today = zone::local_date(conn, now, tz).await?;
    let first = today.saturating_sub(time::Duration::days((days - 1).max(0)));
    zone::day_start(conn, first, tz).await
}

/// Counted errors per code in the last `days` study days of the learner (today included), most
/// first. The window runs from the start of the first day, in the learner's zone, to `now`.
pub async fn error_counts(
    conn: &mut PgConnection,
    user_id: Uuid,
    tz: &str,
    now: OffsetDateTime,
    days: i64,
) -> Result<Vec<(String, i64)>, StoreError> {
    let from = window_start(conn, tz, now, days).await?;
    counts_between(conn, user_id, from, now).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(items: &[(&str, i64)]) -> Vec<(String, i64)> {
        items
            .iter()
            .map(|(code, count)| ((*code).to_owned(), *count))
            .collect()
    }

    #[test]
    fn f08_r03_three_is_enough_and_two_is_not_and_the_most_comes_first() {
        let found = repeated(&counts(&[
            ("SVA-01", 2),
            ("ART-01", 3),
            ("CLA-01", 5),
            ("ART-02", 3),
        ]));
        let codes: Vec<(&str, i64)> = found.iter().map(|r| (r.code.as_str(), r.count)).collect();
        assert_eq!(codes, [("CLA-01", 5), ("ART-01", 3), ("ART-02", 3)]);
        assert!(repeated(&counts(&[("SVA-01", 2)])).is_empty());
    }
}
