//! Error patterns: one row per learner, skill, code and cause (F09-R01). Every query carries
//! `user_id`.

use sqlx::{PgConnection, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use crate::errors::view::InstanceView;
use crate::patterns::{self, Facts};

/// What names a pattern.
#[derive(Debug, Clone, Copy)]
pub struct PatternKey<'a> {
    pub user_id: Uuid,
    pub skill: &'a str,
    pub code: &'a str,
    pub cause: &'a str,
}

/// The pattern of `(user, skill, code, cause)`, made when there is none. A new error after
/// `stable` or `fixed` makes the pattern `relapsed` (F09-R07); after `fixing` it stays.
/// `first_seen_at` and `last_seen_at` take in `occurred_at`.
pub async fn attach_error(
    conn: &mut PgConnection,
    key: &PatternKey<'_>,
    new_id: Uuid,
    occurred_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Uuid, StoreError> {
    let row = sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status, status_changed_at, \
         first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'new', $6, $7, $7, $6, $6) \
         ON CONFLICT (user_id, skill, code, cause) DO UPDATE SET \
            first_seen_at = LEAST(error_patterns.first_seen_at, EXCLUDED.first_seen_at), \
            last_seen_at = GREATEST(error_patterns.last_seen_at, EXCLUDED.last_seen_at), \
            status = CASE WHEN error_patterns.status IN ('stable', 'fixed') \
                          THEN 'relapsed' ELSE error_patterns.status END, \
            status_changed_at = CASE WHEN error_patterns.status IN ('stable', 'fixed') \
                          THEN EXCLUDED.status_changed_at ELSE error_patterns.status_changed_at END, \
            updated_at = EXCLUDED.updated_at \
         RETURNING id",
    )
    .bind(new_id)
    .bind(key.user_id)
    .bind(key.skill)
    .bind(key.code)
    .bind(key.cause)
    .bind(now)
    .bind(occurred_at)
    .fetch_one(conn)
    .await?;
    Ok(row.try_get("id")?)
}

/// The pattern of the key, made when there is none. Unlike [`attach_error`] it never changes the
/// status: moving an old error is not a new error.
pub async fn ensure(
    conn: &mut PgConnection,
    key: &PatternKey<'_>,
    new_id: Uuid,
    occurred_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Uuid, StoreError> {
    let row = sqlx::query(
        "INSERT INTO error_patterns (id, user_id, skill, code, cause, status, status_changed_at, \
         first_seen_at, last_seen_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'new', $6, $7, $7, $6, $6) \
         ON CONFLICT (user_id, skill, code, cause) DO UPDATE SET updated_at = EXCLUDED.updated_at \
         RETURNING id",
    )
    .bind(new_id)
    .bind(key.user_id)
    .bind(key.skill)
    .bind(key.code)
    .bind(key.cause)
    .bind(now)
    .bind(occurred_at)
    .fetch_one(conn)
    .await?;
    Ok(row.try_get("id")?)
}

/// `first_seen_at` and `last_seen_at` again from the rows that are in the pattern.
pub async fn reseen(
    conn: &mut PgConnection,
    user_id: Uuid,
    pattern_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_patterns p SET first_seen_at = s.first_at, last_seen_at = s.last_at \
         FROM (SELECT min(occurred_at) AS first_at, max(occurred_at) AS last_at \
               FROM error_instances WHERE user_id = $1 AND pattern_id = $2) s \
         WHERE p.user_id = $1 AND p.id = $2 AND s.first_at IS NOT NULL",
    )
    .bind(user_id)
    .bind(pattern_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// "Chữa ngay": a pattern that was new starts being fixed.
pub async fn start_fixing(
    conn: &mut PgConnection,
    user_id: Uuid,
    pattern_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_patterns SET status = 'fixing', fix_started_at = $3, \
         status_changed_at = $3, updated_at = $3 \
         WHERE user_id = $1 AND id = $2 AND status = 'new'",
    )
    .bind(user_id)
    .bind(pattern_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// An error row to put in another pattern.
pub struct Move<'a> {
    pub instance_id: Uuid,
    pub key: PatternKey<'a>,
    /// The id the pattern gets when it is made now.
    pub new_id: Uuid,
    pub occurred_at: OffsetDateTime,
    pub old_pattern: Option<Uuid>,
    pub now: OffsetDateTime,
}

/// Puts an error row in the pattern of its key; the old pattern keeps its row and loses the
/// instance. Both patterns take their first and last dates from their rows again. Returns the
/// new pattern.
pub async fn move_error(conn: &mut PgConnection, change: &Move<'_>) -> Result<Uuid, StoreError> {
    let user_id = change.key.user_id;
    let pattern = ensure(
        conn,
        &change.key,
        change.new_id,
        change.occurred_at,
        change.now,
    )
    .await?;
    sqlx::query(
        "UPDATE error_instances SET pattern_id = $3, updated_at = $4 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(change.instance_id)
    .bind(pattern)
    .bind(change.now)
    .execute(&mut *conn)
    .await?;
    reseen(conn, user_id, pattern).await?;
    if let Some(old) = change.old_pattern.filter(|old| *old != pattern) {
        reseen(conn, user_id, old).await?;
    }
    Ok(pattern)
}

/// Every pattern of the learner with what the list needs, in one query. The counted errors come
/// from the one rule of [`crate::store::counted`]. `right_times` is filled by [`with_rights`].
pub async fn facts(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<Vec<Facts>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT p.id, p.skill, p.code, p.cause, p.status, p.first_seen_at, p.last_seen_at, \
         p.fixed_at, COALESCE(a.c7, 0) AS c7, COALESCE(a.c14, 0) AS c14, a.last_counted, \
         a.max_type, COALESCE(a.live, 0) AS live \
         FROM error_patterns p LEFT JOIN ( \
           SELECT pattern_id, \
             count(*) FILTER (WHERE ",
        crate::counted_sql!(),
        " AND occurred_at > $2) AS c7, \
             count(*) FILTER (WHERE ",
        crate::counted_sql!(),
        " AND occurred_at > $3) AS c14, \
             max(occurred_at) FILTER (WHERE ",
        crate::counted_sql!(),
        ") AS last_counted, \
             max(type_question_count::int4) FILTER (WHERE ",
        crate::counted_sql!(),
        " AND occurred_at > $3) AS max_type, \
             count(*) FILTER (WHERE removed_at IS NULL) AS live \
           FROM error_instances WHERE user_id = $1 AND pattern_id IS NOT NULL \
           GROUP BY pattern_id) a ON a.pattern_id = p.id \
         WHERE p.user_id = $1"
    ))
    .bind(user_id)
    .bind(now - Duration::days(patterns::WEEK_DAYS))
    .bind(now - Duration::days(patterns::WINDOW_DAYS))
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Facts {
                id: row.try_get("id")?,
                skill: row.try_get("skill")?,
                code: row.try_get("code")?,
                cause: row.try_get("cause")?,
                status: row.try_get("status")?,
                first_seen_at: row.try_get("first_seen_at")?,
                last_seen_at: row.try_get("last_seen_at")?,
                fixed_at: row.try_get("fixed_at")?,
                count_7d: row.try_get("c7")?,
                count_14d: row.try_get("c14")?,
                last_counted_at: row.try_get("last_counted")?,
                max_type_questions: row.try_get("max_type")?,
                live: row.try_get("live")?,
                right_times: Vec::new(),
            })
        })
        .collect()
}

/// When the right answers that count towards a pattern that is being fixed happened: of the same
/// skill and code, after the pattern started to be fixed and after its last counted error, and
/// never of a question that was wrong in that skill and code (the same question again proves
/// nothing, F09-R11). `only` limits the answer to one skill and code.
pub async fn qualifying_rights(
    conn: &mut PgConnection,
    user_id: Uuid,
    only: Option<(&str, &str)>,
) -> Result<Vec<(Uuid, OffsetDateTime)>, StoreError> {
    let (skill, code) = only.unzip();
    let rows = sqlx::query(concat!(
        "SELECT p.id AS pattern_id, c.occurred_at \
         FROM error_patterns p \
         LEFT JOIN LATERAL (SELECT max(occurred_at) AS last_counted FROM error_instances \
                            WHERE user_id = $1 AND pattern_id = p.id AND ",
        crate::counted_sql!(),
        ") l ON true \
         JOIN correct_answers c ON c.user_id = p.user_id AND c.skill = p.skill AND c.code = p.code \
         WHERE p.user_id = $1 AND p.status IN ('fixing', 'stable') \
           AND ($2::text IS NULL OR (p.skill = $2 AND p.code = $3)) \
           AND c.occurred_at > GREATEST(COALESCE(p.fix_started_at, '-infinity'::timestamptz), \
                                        COALESCE(l.last_counted, '-infinity'::timestamptz)) \
           AND NOT EXISTS (SELECT 1 FROM error_instances e \
                           WHERE e.user_id = $1 AND e.question_id = c.question_id \
                             AND e.skill = p.skill \
                             AND COALESCE(upper(e.question_type), 'OTHER') = p.code) \
         ORDER BY c.occurred_at"
    ))
    .bind(user_id)
    .bind(skill)
    .bind(code)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("pattern_id")?, row.try_get("occurred_at")?)))
        .collect()
}

/// Puts the qualifying right answers into the facts.
pub async fn with_rights(
    conn: &mut PgConnection,
    user_id: Uuid,
    mut all: Vec<Facts>,
) -> Result<Vec<Facts>, StoreError> {
    let rights = qualifying_rights(conn, user_id, None).await?;
    for (pattern_id, at) in rights {
        if let Some(found) = all.iter_mut().find(|facts| facts.id == pattern_id) {
            found.right_times.push(at);
        }
    }
    Ok(all)
}

/// Mean band per skill since `since`, from the grading events.
pub async fn band_means(
    conn: &mut PgConnection,
    user_id: Uuid,
    since: OffsetDateTime,
) -> Result<Vec<(String, f64)>, StoreError> {
    let rows = sqlx::query(
        "SELECT skill, avg(band)::float8 AS mean FROM graded_events \
         WHERE user_id = $1 AND band IS NOT NULL AND occurred_at > $2 GROUP BY skill",
    )
    .bind(user_id)
    .bind(since)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("skill")?, row.try_get("mean")?)))
        .collect()
}

/// Moves a pattern that is being fixed to `stable` when enough right answers count. Never goes
/// further: only the learner marks a pattern fixed. Returns how many patterns moved.
pub async fn progress(
    conn: &mut PgConnection,
    user_id: Uuid,
    skill: &str,
    code: &str,
    now: OffsetDateTime,
) -> Result<usize, StoreError> {
    let rights = qualifying_rights(conn, user_id, Some((skill, code))).await?;
    let mut moved = 0;
    let mut seen: Vec<Uuid> = Vec::new();
    for (pattern_id, _) in &rights {
        if seen.contains(pattern_id) {
            continue;
        }
        seen.push(*pattern_id);
        let count = rights.iter().filter(|(id, _)| id == pattern_id).count();
        if !patterns::becomes_stable("fixing", count) {
            continue;
        }
        let done = sqlx::query(
            "UPDATE error_patterns SET status = 'stable', status_changed_at = $3, updated_at = $3 \
             WHERE user_id = $1 AND id = $2 AND status = 'fixing'",
        )
        .bind(user_id)
        .bind(pattern_id)
        .bind(now)
        .execute(&mut *conn)
        .await?;
        moved += usize::try_from(done.rows_affected()).unwrap_or(0);
    }
    Ok(moved)
}

/// The status of the learner's pattern, locking the row for the change that follows.
pub async fn lock_status(
    conn: &mut PgConnection,
    user_id: Uuid,
    pattern_id: Uuid,
) -> Result<Option<String>, StoreError> {
    let row =
        sqlx::query("SELECT status FROM error_patterns WHERE user_id = $1 AND id = $2 FOR UPDATE")
            .bind(user_id)
            .bind(pattern_id)
            .fetch_optional(conn)
            .await?;
    row.map(|row| Ok(row.try_get("status")?)).transpose()
}

/// The learner closes the pattern.
pub async fn mark_fixed(
    conn: &mut PgConnection,
    user_id: Uuid,
    pattern_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_patterns SET status = 'fixed', fixed_at = $3, status_changed_at = $3, \
         updated_at = $3 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(pattern_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// The learner opens a closed pattern again: the count of right answers starts from now.
pub async fn reopen(
    conn: &mut PgConnection,
    user_id: Uuid,
    pattern_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE error_patterns SET status = 'fixing', fixed_at = NULL, fix_started_at = $3, \
         status_changed_at = $3, updated_at = $3 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(pattern_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// Errors of one pattern that no regrade removed, newest first, after `after` (the last row of
/// the page before), one more than `limit` so the caller can tell there is another page.
pub async fn instances(
    conn: &mut PgConnection,
    user_id: Uuid,
    pattern_id: Uuid,
    after: Option<(OffsetDateTime, Uuid)>,
    limit: i64,
) -> Result<Vec<InstanceView>, StoreError> {
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(
        "SELECT id, pattern_id, skill, attempt_id, question_id, question_number, part, \
         section_id, question_type, mode, cause, suggested_cause, cause_by, code, \
         excluded_reason, disputed_at IS NOT NULL AS disputed, removed_reason, occurred_at, \
         given, correct FROM error_instances \
         WHERE user_id = $1 AND pattern_id = $2 AND removed_at IS NULL \
           AND ($3::timestamptz IS NULL OR (occurred_at, id) < ($3, $4)) \
         ORDER BY occurred_at DESC, id DESC LIMIT $5",
    )
    .bind(user_id)
    .bind(pattern_id)
    .bind(after_at)
    .bind(after_id)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter().map(super::error_instances::view_from).collect()
}
