//! A learner's reports of wrong grammar exercises. Every query carries `user_id`. The note is
//! learner text: it is never logged.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::StoreError;
use super::grammar::GrammarError;

/// Different learners whose report with a holding reason takes an exercise out of every pool.
pub const HOLD_AFTER_REPORTERS: i64 = 3;

/// The reasons that count towards holding an exercise.
pub const HOLDING_REASONS: [&str; 2] = ["two_correct_answers", "wrong_answer"];

/// SQL: the answer `a` is not to an exercise its learner reported. Every query that counts the
/// answers of a learner ends with this fragment.
macro_rules! not_reported {
    () => {
        "NOT EXISTS (SELECT 1 FROM grammar_exercise_reports rp \
         WHERE rp.user_id = a.user_id AND rp.exercise_id = a.exercise_id)"
    };
}
pub(crate) use not_reported;

/// Whether the learner reported the exercise.
pub async fn is_reported(
    conn: &mut PgConnection,
    user_id: Uuid,
    exercise_id: Uuid,
) -> Result<bool, StoreError> {
    let found = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM grammar_exercise_reports \
         WHERE user_id = $1 AND exercise_id = $2)",
    )
    .bind(user_id)
    .bind(exercise_id)
    .fetch_one(conn)
    .await?;
    Ok(found)
}

/// The ids that are active and not reported by the learner, in the order given.
pub async fn askable(
    conn: &mut PgConnection,
    user_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, StoreError> {
    let kept: Vec<Uuid> = sqlx::query_scalar(
        "SELECT i.exercise_id FROM unnest($2::uuid[]) WITH ORDINALITY AS i (exercise_id, place) \
         JOIN grammar_exercises e ON e.exercise_id = i.exercise_id AND e.state = 'active' \
         WHERE NOT EXISTS (SELECT 1 FROM grammar_exercise_reports r \
             WHERE r.user_id = $1 AND r.exercise_id = i.exercise_id) \
         ORDER BY i.place",
    )
    .bind(user_id)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(kept)
}

/// Whether the exercise was served to the learner: in one of their sessions or their check, or
/// answered offline.
pub async fn served(
    conn: &mut PgConnection,
    user_id: Uuid,
    exercise_id: Uuid,
) -> Result<bool, StoreError> {
    let found = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM grammar_session_exercises se \
             JOIN grammar_sessions s ON s.session_id = se.session_id \
             WHERE s.user_id = $1 AND se.exercise_id = $2) \
         OR EXISTS (SELECT 1 FROM grammar_placements \
             WHERE user_id = $1 AND $2 = ANY (question_ids)) \
         OR EXISTS (SELECT 1 FROM grammar_answers WHERE user_id = $1 AND exercise_id = $2)",
    )
    .bind(user_id)
    .bind(exercise_id)
    .fetch_one(conn)
    .await?;
    Ok(found)
}

/// Locks the exercise row so that reports of one exercise are counted one after the other.
/// `false` when there is no such exercise.
pub async fn lock_exercise(conn: &mut PgConnection, exercise_id: Uuid) -> Result<bool, StoreError> {
    let row = sqlx::query("SELECT 1 FROM grammar_exercises WHERE exercise_id = $1 FOR UPDATE")
        .bind(exercise_id)
        .fetch_optional(conn)
        .await?;
    Ok(row.is_some())
}

pub struct NewReport<'a> {
    pub report_id: Uuid,
    pub exercise_id: Uuid,
    pub user_id: Uuid,
    pub reason: &'a str,
    pub note: Option<&'a str>,
}

/// One row per learner and exercise: a second report replaces the reason and the note.
pub async fn upsert(
    conn: &mut PgConnection,
    report: &NewReport<'_>,
    now: OffsetDateTime,
) -> Result<(), GrammarError> {
    sqlx::query(
        "INSERT INTO grammar_exercise_reports \
         (report_id, exercise_id, user_id, reason, note, state, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'open', $6, $6) \
         ON CONFLICT (user_id, exercise_id) DO UPDATE \
         SET reason = EXCLUDED.reason, note = EXCLUDED.note, updated_at = EXCLUDED.updated_at",
    )
    .bind(report.report_id)
    .bind(report.exercise_id)
    .bind(report.user_id)
    .bind(report.reason)
    .bind(report.note)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Different learners whose report of the exercise has a holding reason.
pub async fn holding_reporters(
    conn: &mut PgConnection,
    exercise_id: Uuid,
) -> Result<i64, StoreError> {
    let count = sqlx::query_scalar(
        "SELECT count(DISTINCT user_id) FROM grammar_exercise_reports \
         WHERE exercise_id = $1 AND reason = ANY($2)",
    )
    .bind(exercise_id)
    .bind(HOLDING_REASONS.map(str::to_owned).to_vec())
    .fetch_one(conn)
    .await?;
    Ok(count)
}

/// Puts an active exercise on hold. Another state is left as it is.
pub async fn hold(conn: &mut PgConnection, exercise_id: Uuid) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE grammar_exercises SET state = 'held' \
         WHERE exercise_id = $1 AND state = 'active'",
    )
    .bind(exercise_id)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn f08_r02_every_query_of_counted_answers_uses_the_not_reported_fragment() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/store");
        let mut scanned = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path
                .file_name()
                .is_some_and(|name| name == "grammar_reports.rs")
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (at, _) in text.match_indices("FROM grammar_answers") {
                let rest = &text[at..];
                let end = [".bind(", ".execute(", ".fetch"]
                    .iter()
                    .filter_map(|stop| rest.find(stop))
                    .min()
                    .unwrap_or(rest.len());
                let query = &rest[..end];
                if query.contains("counted") {
                    scanned += 1;
                    assert!(
                        query.contains("not_reported!"),
                        "{}: {query}",
                        path.display()
                    );
                }
            }
        }
        assert!(scanned >= 3, "the scan found {scanned} queries");
    }
}
