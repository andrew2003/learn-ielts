//! The submitted attempts of one learner, newest first, with the newest grade of each.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Default)]
pub struct Filter {
    pub skill: Option<&'static str>,
    pub mode: Option<&'static str>,
    /// Inclusive.
    pub from: Option<OffsetDateTime>,
    /// Exclusive.
    pub to: Option<OffsetDateTime>,
    pub test_ids: Option<Vec<Uuid>>,
    /// The submission time and id of the last entry of the page before.
    pub after: Option<(OffsetDateTime, Uuid)>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Entry {
    pub id: Uuid,
    pub skill: String,
    pub mode: String,
    pub state: String,
    pub test_id: Uuid,
    pub section_id: Uuid,
    pub version_id: Uuid,
    pub submitted_at: OffsetDateTime,
    pub raw: Option<i32>,
    pub max: Option<i32>,
    pub band: Option<f64>,
    pub flags: Vec<String>,
    pub source_kind: Option<String>,
}

pub async fn page(
    conn: &mut PgConnection,
    user_id: Uuid,
    filter: &Filter,
    limit: i64,
) -> Result<Vec<Entry>, sqlx::Error> {
    let (after_at, after_id) = filter.after.unzip();
    sqlx::query_as(
        "SELECT a.id, a.skill, a.mode, a.state, a.test_id, a.section_id, a.version_id, \
         a.submitted_at, g.raw, g.max, g.band::float8 AS band, \
         COALESCE(g.flags, a.flags) AS flags, s.content ->> 'source_kind' AS source_kind \
         FROM attempts a \
         LEFT JOIN LATERAL (SELECT raw, max, band, flags FROM attempt_grades \
             WHERE attempt_id = a.id ORDER BY grade_version DESC LIMIT 1) g ON true \
         LEFT JOIN attempt_snapshots s ON s.attempt_id = a.id \
         WHERE a.user_id = $1 AND a.submitted_at IS NOT NULL \
         AND ($2::text IS NULL OR a.skill = $2) \
         AND ($3::text IS NULL OR a.mode = $3) \
         AND ($4::timestamptz IS NULL OR a.submitted_at >= $4) \
         AND ($5::timestamptz IS NULL OR a.submitted_at < $5) \
         AND ($6::uuid[] IS NULL OR a.test_id = ANY($6)) \
         AND ($7::timestamptz IS NULL OR (a.submitted_at, a.id) < ($7, $8::uuid)) \
         ORDER BY a.submitted_at DESC, a.id DESC LIMIT $9",
    )
    .bind(user_id)
    .bind(filter.skill)
    .bind(filter.mode)
    .bind(filter.from)
    .bind(filter.to)
    .bind(filter.test_ids.as_deref())
    .bind(after_at)
    .bind(after_id)
    .bind(limit)
    .fetch_all(conn)
    .await
}
