//! What offline sync keeps: the change feed of cards, the ops already applied, the ids of merged
//! cards, the grammar review of one study day, and what the offline pack holds. Every query on a
//! learner's rows carries `user_id`.

use std::collections::HashMap;

use serde_json::Value;
use sqlx::types::Json;
use sqlx::{PgConnection, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use super::grammar::published_filter;
use super::grammar_reports::not_reported;
use super::grammar_sessions::{KeyedExercise, keyed_from};
use crate::grammar::{ExerciseKind, Origin};

/// The exercises of a grammar session have places 0 to 19.
const SESSION_PLACES: i64 = 20;

/// The last number of the learner's change feed; 0 before the first change.
pub async fn head(conn: &mut PgConnection, user_id: Uuid) -> Result<i64, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT seq FROM sync_heads WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(conn)
            .await?
            .unwrap_or(0),
    )
}

/// The word cards that changed after `since`, oldest change first, with the number of each.
pub async fn changes_after(
    conn: &mut PgConnection,
    user_id: Uuid,
    since: i64,
    limit: i64,
) -> Result<Vec<(i64, Uuid)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT ch.seq, ch.card_id FROM card_changes ch \
         JOIN cards c ON c.id = ch.card_id AND c.user_id = ch.user_id AND c.kind = 'word' \
         WHERE ch.user_id = $1 AND ch.seq > $2 ORDER BY ch.seq LIMIT $3",
    )
    .bind(user_id)
    .bind(since)
    .bind(limit)
    .fetch_all(conn)
    .await?)
}

/// Takes the op for this transaction: `false` when it was applied before. A second caller with
/// the same op waits here until the first has committed or given up.
pub async fn claim_op(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    let done = sqlx::query(
        "INSERT INTO sync_ops (user_id, op_id, outcome, created_at) \
         VALUES ($1, $2, '{}', $3) ON CONFLICT (user_id, op_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(op_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// What an applied op answered besides that it was applied.
pub async fn outcome_of(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
) -> Result<Value, StoreError> {
    let found: Option<Json<Value>> =
        sqlx::query_scalar("SELECT outcome FROM sync_ops WHERE user_id = $1 AND op_id = $2")
            .bind(user_id)
            .bind(op_id)
            .fetch_optional(conn)
            .await?;
    Ok(found.map_or(Value::Null, |json| json.0))
}

pub async fn keep_outcome(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
    outcome: &Value,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE sync_ops SET outcome = $3 WHERE user_id = $1 AND op_id = $2")
        .bind(user_id)
        .bind(op_id)
        .bind(Json(outcome))
        .execute(conn)
        .await?;
    Ok(())
}

/// Whether the learner already answered a grammar exercise online with this op.
pub async fn answered_online(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM grammar_answers WHERE user_id = $1 AND op_id = $2)",
    )
    .bind(user_id)
    .bind(op_id)
    .fetch_one(conn)
    .await?)
}

/// The card that a merged offline card became.
pub async fn alias(
    conn: &mut PgConnection,
    user_id: Uuid,
    alias_id: Uuid,
) -> Result<Option<Uuid>, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT card_id FROM sync_aliases WHERE user_id = $1 AND alias_id = $2")
            .bind(user_id)
            .bind(alias_id)
            .fetch_optional(conn)
            .await?,
    )
}

/// The same for many ids at once; an id that is not of a merged card is absent.
pub async fn aliases(
    conn: &mut PgConnection,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, StoreError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT alias_id, card_id FROM sync_aliases WHERE user_id = $1 AND alias_id = ANY($2)",
    )
    .bind(user_id)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().collect())
}

pub async fn keep_alias(
    conn: &mut PgConnection,
    user_id: Uuid,
    alias_id: Uuid,
    card_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query("INSERT INTO sync_aliases (user_id, alias_id, card_id) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind(alias_id)
        .bind(card_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// Whether any record already uses this card id, after nobody else can start to until the
/// transaction ends.
pub async fn take_card_id(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<bool, StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.card_id'), hashtext($1))")
        .bind(card_id.to_string())
        .execute(&mut *conn)
        .await?;
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM cards WHERE id = $2) \
         OR EXISTS (SELECT 1 FROM sync_aliases WHERE user_id = $1 AND alias_id = $2)",
    )
    .bind(user_id)
    .bind(card_id)
    .fetch_one(conn)
    .await?)
}

/// The active word cards with the nearest due date; the ones never reviewed come last, oldest
/// first.
pub async fn nearest_due(
    conn: &mut PgConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<Uuid>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT c.id FROM cards c \
         LEFT JOIN (SELECT card_id, min(due_at) AS due_at FROM card_memories \
             WHERE user_id = $1 AND enabled GROUP BY card_id) m ON m.card_id = c.id \
         WHERE c.user_id = $1 AND c.kind = 'word' AND c.state = 'active' \
         AND c.deleted_at IS NULL \
         ORDER BY m.due_at NULLS LAST, c.created_at, c.id LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(conn)
    .await?)
}

/// The published topics the learner is in the middle of or has to review, in the order they
/// matter: an open lesson or review first, then the soonest review.
pub async fn topics_to_study(
    conn: &mut PgConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<String>, StoreError> {
    Ok(sqlx::query_scalar(
        "WITH wanted AS (\
             SELECT topic_code, 0 AS rank, -extract(epoch FROM max(updated_at)) AS soonest \
             FROM grammar_sessions WHERE user_id = $1 AND state = 'open' \
             AND mode IN ('lesson', 'review') GROUP BY topic_code \
             UNION ALL \
             SELECT topic_code, 1, extract(epoch FROM next_review_at) FROM grammar_mastery \
             WHERE user_id = $1) \
         SELECT w.topic_code FROM wanted w \
         JOIN grammar_lessons l ON l.topic_code = w.topic_code AND l.state = 'published' \
         GROUP BY w.topic_code \
         ORDER BY min(w.rank), \
             min(w.soonest) FILTER (WHERE w.rank = 0), \
             min(w.soonest) FILTER (WHERE w.rank = 1) NULLS LAST, \
             w.topic_code \
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(conn)
    .await?)
}

/// An exercise of the pack, with its keys.
#[derive(Debug, Clone)]
pub struct PackExercise {
    pub exercise_id: Uuid,
    pub kind: ExerciseKind,
    pub origin: Origin,
    pub content: Value,
}

/// Up to `limit` rule-graded exercises the learner could be asked on the topic, the ones never
/// answered first, then the ones answered longest ago.
pub async fn pack_exercises(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
    limit: i64,
) -> Result<Vec<PackExercise>, StoreError> {
    let sql = concat!(
        "SELECT e.exercise_id, e.kind, e.origin, e.content FROM grammar_exercises e \
         LEFT JOIN (SELECT exercise_id, max(created_at) AS last_answered \
             FROM grammar_answers a WHERE a.user_id = $2 AND a.counted AND ",
        not_reported!(),
        " GROUP BY exercise_id) l ON l.exercise_id = e.exercise_id \
         WHERE e.topic_code = $1 AND e.kind <> 'own_sentence' \
         AND NOT EXISTS (SELECT 1 FROM grammar_exercise_reports r \
             WHERE r.user_id = $2 AND r.exercise_id = e.exercise_id) AND ",
        published_filter!(),
        " ORDER BY l.last_answered NULLS FIRST, e.created_at, e.exercise_id LIMIT $3"
    );
    let rows = sqlx::query(sql)
        .bind(topic_code)
        .bind(user_id)
        .bind(limit)
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let origin: String = row.try_get("origin")?;
            let content: Json<Value> = row.try_get("content")?;
            Ok(PackExercise {
                exercise_id: row.try_get("exercise_id")?,
                kind: ExerciseKind::parse(&kind).ok_or(StoreError::Corrupt)?,
                origin: Origin::parse(&origin).ok_or(StoreError::Corrupt)?,
                content: content.0,
            })
        })
        .collect()
}

/// An exercise answered offline: of any lesson version that was published, so that a newer
/// version does not lose an answer. A held or withdrawn exercise is not one.
pub async fn offline_exercise(
    conn: &mut PgConnection,
    exercise_id: Uuid,
) -> Result<Option<(String, KeyedExercise)>, StoreError> {
    let row = sqlx::query(
        "SELECT e.exercise_id, e.topic_code, e.kind, e.error_code, e.content \
         FROM grammar_exercises e WHERE e.exercise_id = $1 AND e.state = 'active' \
         AND EXISTS (SELECT 1 FROM grammar_lessons p \
             WHERE p.topic_code = e.topic_code AND p.state = 'published') \
         AND (e.lesson_version IS NULL OR EXISTS (SELECT 1 FROM grammar_lessons v \
             WHERE v.topic_code = e.topic_code AND v.version = e.lesson_version \
             AND v.published_at IS NOT NULL))",
    )
    .bind(exercise_id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| Ok((row.try_get("topic_code")?, keyed_from(&row)?)))
        .transpose()
}

/// The review of one topic answered offline on one study day.
#[derive(Debug, Clone)]
pub struct OfflineSession {
    pub session_id: Uuid,
    /// Set once the review rules were decided, whether they moved anything or not.
    pub decided: bool,
    pub summary: Value,
}

/// The offline review an applied answer went into.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OfflineReview {
    pub day: Date,
    pub topic_code: String,
}

pub async fn review_of_op(
    conn: &mut PgConnection,
    user_id: Uuid,
    op_id: Uuid,
) -> Result<Option<OfflineReview>, StoreError> {
    let row = sqlx::query(
        "SELECT s.offline_day, s.topic_code FROM grammar_answers a \
         JOIN grammar_sessions s ON s.session_id = a.session_id AND s.user_id = a.user_id \
         WHERE a.user_id = $1 AND a.op_id = $2 AND s.offline_day IS NOT NULL",
    )
    .bind(user_id)
    .bind(op_id)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(OfflineReview {
            day: row.try_get("offline_day")?,
            topic_code: row.try_get("topic_code")?,
        })
    })
    .transpose()
}

pub async fn offline_session(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
    day: Date,
) -> Result<Option<OfflineSession>, StoreError> {
    let row = sqlx::query(
        "SELECT session_id, mastery_before IS NOT NULL AS decided, summary \
         FROM grammar_sessions WHERE user_id = $1 AND topic_code = $2 AND offline_day = $3 \
         FOR UPDATE",
    )
    .bind(user_id)
    .bind(topic_code)
    .bind(day)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        let summary: Json<Value> = row.try_get("summary")?;
        Ok(OfflineSession {
            session_id: row.try_get("session_id")?,
            decided: row.try_get("decided")?,
            summary: summary.0,
        })
    })
    .transpose()
}

#[derive(Debug, Clone, Copy)]
pub struct NewOfflineSession<'a> {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub topic_code: &'a str,
    pub lesson_version: i32,
    pub day: Date,
    /// When the first answer was given.
    pub at: OffsetDateTime,
}

/// A finished review with nothing in it yet.
pub async fn insert_offline_session(
    conn: &mut PgConnection,
    session: &NewOfflineSession<'_>,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO grammar_sessions (session_id, user_id, topic_code, mode, lesson_version, \
         step, state, summary, started_at, updated_at, finished_at, offline_day) \
         VALUES ($1, $2, $3, 'review', $4, 'wrap_up', 'finished', '{}', $5, $5, $5, $6)",
    )
    .bind(session.session_id)
    .bind(session.user_id)
    .bind(session.topic_code)
    .bind(session.lesson_version)
    .bind(session.at)
    .bind(session.day)
    .execute(conn)
    .await?;
    Ok(())
}

/// Lists the exercise among those of the session, while the session has a place left.
pub async fn add_session_exercise(
    conn: &mut PgConnection,
    session_id: Uuid,
    exercise_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO grammar_session_exercises (session_id, position, exercise_id) \
         SELECT $1, count(*)::smallint, $2 FROM grammar_session_exercises WHERE session_id = $1 \
         HAVING count(*) < $3 ON CONFLICT DO NOTHING",
    )
    .bind(session_id)
    .bind(exercise_id)
    .bind(SESSION_PLACES)
    .execute(conn)
    .await?;
    Ok(())
}

/// When the latest answer that counts in the session was given.
pub async fn latest_counted(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Option<OffsetDateTime>, StoreError> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT max(a.created_at) FROM grammar_answers a \
         WHERE a.user_id = $1 AND a.session_id = $2 AND a.counted AND ",
        not_reported!()
    ))
    .bind(user_id)
    .bind(session_id)
    .fetch_one(conn)
    .await?)
}

/// When the learner's standing on the topic was last written.
pub async fn standing_written_at(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic_code: &str,
) -> Result<Option<OffsetDateTime>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT updated_at FROM grammar_mastery WHERE user_id = $1 AND topic_code = $2",
    )
    .bind(user_id)
    .bind(topic_code)
    .fetch_optional(conn)
    .await?)
}

/// Writes the summary of an offline review, widens its times to the answer given at `at`, and
/// records `decided_before`, the standing before the review rules were decided.
pub async fn keep_offline_summary(
    conn: &mut PgConnection,
    user_id: Uuid,
    session_id: Uuid,
    summary: &Value,
    decided_before: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_sessions SET summary = $3, \
         mastery_before = COALESCE(mastery_before, $4), started_at = least(started_at, $5), \
         updated_at = greatest(updated_at, $5), finished_at = greatest(finished_at, $5) \
         WHERE user_id = $1 AND session_id = $2",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(Json(summary))
    .bind(decided_before)
    .bind(at)
    .execute(conn)
    .await?;
    Ok(())
}
