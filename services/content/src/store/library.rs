//! Reads of finished tests and books. Every statement filters on the caller (`$1`) and on
//! the `visible!` rule in the SQL itself, so a record of someone else is never fetched and then hidden.
//! This is the one place that decides who may read a library record: when other people may read
//! a contributed test, this is the only code that changes.

use std::collections::BTreeMap;

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::domain::library::{SectionFacts, escape_like};
use crate::domain::tree::Skill;

/// `visible!`: a test the caller may list: finished, not in the trash, not withdrawn. `$1` is the caller.
macro_rules! visible {
    () => {
        "t.owner_id = $1 AND t.state = 'complete' AND t.deleted_at IS NULL AND t.withdrawn_at IS NULL"
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRow {
    pub id: Uuid,
    pub title: String,
    pub source: String,
    pub trust: String,
    pub visibility: String,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSetRow {
    pub id: Uuid,
    pub title: String,
    pub source: String,
    pub test_count: i64,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("not found")]
    NotFound,
    #[error("the test was withdrawn")]
    Withdrawn,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Default)]
pub struct TestFilter {
    pub skill: Option<Skill>,
    /// The type of a question group, as shown: the person's label, else the AI's, else the type
    /// the import recognised.
    pub question_type: Option<String>,
    /// The topic as shown: the person's label, else the AI's.
    pub topic: Option<String>,
    pub source: Option<String>,
    pub trust: Option<String>,
    pub title_contains: Option<String>,
    /// Only tests the caller has finished (`Some(true)`) or has not (`Some(false)`). With a
    /// skill, it is that skill's section that counts; without, any section.
    pub done: Option<bool>,
}

type Cursor = Option<(OffsetDateTime, Uuid)>;

#[derive(FromRow)]
struct RawTest {
    id: Uuid,
    title: String,
    source_kind: String,
    trust: String,
    visibility: String,
    created_at: OffsetDateTime,
}

impl From<RawTest> for TestRow {
    fn from(row: RawTest) -> Self {
        Self {
            id: row.id,
            title: row.title,
            source: row.source_kind,
            trust: row.trust,
            visibility: row.visibility,
            created_at: row.created_at,
        }
    }
}

/// One more row than `limit` is read to know whether there is a next page.
pub async fn list_tests(
    pool: &PgPool,
    caller: Uuid,
    filter: &TestFilter,
    limit: i64,
    after: Cursor,
) -> Result<Vec<TestRow>, sqlx::Error> {
    let rows: Vec<RawTest> = sqlx::query_as(concat!(
        "SELECT t.id, t.title, t.source_kind, t.trust, t.visibility, t.created_at FROM tests t \
         WHERE ",
        visible!(),
        " \
           AND ($2::text IS NULL OR EXISTS ( \
                SELECT 1 FROM sections s JOIN section_versions v ON v.section_id = s.id \
                WHERE s.test_id = t.id AND s.skill = $2 AND v.state = 'complete')) \
           AND ($3::text IS NULL OR EXISTS ( \
                SELECT 1 FROM sections s \
                JOIN LATERAL (SELECT v.id FROM section_versions v \
                              WHERE v.section_id = s.id AND v.state = 'complete' \
                              ORDER BY v.number DESC LIMIT 1) newest ON true \
                JOIN question_groups g ON g.section_version_id = newest.id \
                WHERE s.test_id = t.id AND ($2::text IS NULL OR s.skill = $2) \
                  AND (EXISTS (SELECT 1 FROM test_labels l \
                               WHERE l.test_id = t.id AND l.field = 'question_type' \
                                 AND l.skill = s.skill AND l.first_question = g.first_question \
                                 AND l.value = $3 \
                                 AND (l.source = 'user' OR NOT EXISTS ( \
                                      SELECT 1 FROM test_labels u \
                                      WHERE u.test_id = l.test_id AND u.field = l.field \
                                        AND u.skill = l.skill AND u.first_question = l.first_question \
                                        AND u.source = 'user'))) \
                       OR (NOT EXISTS (SELECT 1 FROM test_labels l \
                                       WHERE l.test_id = t.id AND l.field = 'question_type' \
                                         AND l.skill = s.skill AND l.first_question = g.first_question) \
                           AND EXISTS (SELECT 1 FROM questions q \
                                       WHERE q.group_id = g.id AND q.question_type = $3))))) \
           AND ($11::text IS NULL OR EXISTS (SELECT 1 FROM test_labels l \
                WHERE l.test_id = t.id AND l.field = 'topic' AND l.value = $11 \
                  AND (l.source = 'user' OR NOT EXISTS ( \
                       SELECT 1 FROM test_labels u \
                       WHERE u.test_id = l.test_id AND u.field = 'topic' AND u.source = 'user')))) \
           AND ($4::text IS NULL OR t.source_kind = $4) \
           AND ($5::text IS NULL OR t.trust = $5) \
           AND ($6::text IS NULL OR t.title ILIKE '%' || $6 || '%' ESCAPE '\\') \
           AND ($7::timestamptz IS NULL OR (t.created_at, t.id) < ($7, $8)) \
           AND ($10::boolean IS NULL OR $10 = EXISTS ( \
                SELECT 1 FROM section_done d JOIN sections s ON s.id = d.section_id \
                WHERE d.user_id = $1 AND s.test_id = t.id \
                  AND ($2::text IS NULL OR s.skill = $2))) \
         ORDER BY t.created_at DESC, t.id DESC LIMIT $9"
    ))
    .bind(caller)
    .bind(filter.skill.map(Skill::as_str))
    .bind(&filter.question_type)
    .bind(&filter.source)
    .bind(&filter.trust)
    .bind(filter.title_contains.as_deref().map(escape_like))
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(limit + 1)
    .bind(filter.done)
    .bind(&filter.topic)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(TestRow::from).collect())
}

/// A finished test of the caller. A withdrawn one answers `Withdrawn`; every other test, and
/// every test of somebody else, answers `NotFound`.
pub async fn get_test(pool: &PgPool, caller: Uuid, test_id: Uuid) -> Result<TestRow, LibraryError> {
    let row = own_test(pool, caller, test_id).await?;
    if row.withdrawn_at.is_some() {
        return Err(LibraryError::Withdrawn);
    }
    Ok(TestRow::from(row))
}

/// Like [`get_test`], but a withdrawn test is found too: its owner may take it out of the trash
/// although its content stays hidden.
pub async fn get_restored_test(
    pool: &PgPool,
    caller: Uuid,
    test_id: Uuid,
) -> Result<TestRow, LibraryError> {
    own_test(pool, caller, test_id).await.map(TestRow::from)
}

async fn own_test(
    pool: &PgPool,
    caller: Uuid,
    test_id: Uuid,
) -> Result<RawTestWithdrawn, LibraryError> {
    sqlx::query_as(
        "SELECT t.id, t.title, t.source_kind, t.trust, t.visibility, t.created_at, t.withdrawn_at \
         FROM tests t \
         WHERE t.id = $2 AND t.owner_id = $1 AND t.state = 'complete' AND t.deleted_at IS NULL",
    )
    .bind(caller)
    .bind(test_id)
    .fetch_optional(pool)
    .await?
    .ok_or(LibraryError::NotFound)
}

/// The test and the skill of a section of the caller. A section of somebody else's test, a
/// deleted test and a section that does not exist are all `None`. A withdrawn test is still
/// found here: [`get_test`] says whether it may be read.
pub async fn section_test(
    pool: &PgPool,
    caller: Uuid,
    section_id: Uuid,
) -> Result<Option<(Uuid, Skill)>, sqlx::Error> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT s.test_id, s.skill FROM sections s JOIN tests t ON t.id = s.test_id \
         WHERE s.id = $2 AND t.owner_id = $1 AND t.state = 'complete' AND t.deleted_at IS NULL",
    )
    .bind(caller)
    .bind(section_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|(test_id, skill)| Some((test_id, Skill::parse(&skill)?))))
}

/// Whether `caller` may read the complete version `version_id`: it belongs to a section of one
/// of their own tests. A version of someone else's test and one that does not exist are the same.
pub async fn version_readable(
    pool: &PgPool,
    caller: Uuid,
    version_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM section_versions v \
         JOIN sections s ON s.id = v.section_id \
         JOIN tests t ON t.id = s.test_id \
         WHERE v.id = $2 AND v.state = 'complete' AND t.owner_id = $1 AND t.deleted_at IS NULL)",
    )
    .bind(caller)
    .bind(version_id)
    .fetch_one(pool)
    .await
}

#[derive(FromRow)]
struct RawTestWithdrawn {
    id: Uuid,
    title: String,
    source_kind: String,
    trust: String,
    visibility: String,
    created_at: OffsetDateTime,
    withdrawn_at: Option<OffsetDateTime>,
}

impl From<RawTestWithdrawn> for TestRow {
    fn from(row: RawTestWithdrawn) -> Self {
        Self {
            id: row.id,
            title: row.title,
            source: row.source_kind,
            trust: row.trust,
            visibility: row.visibility,
            created_at: row.created_at,
        }
    }
}

#[derive(FromRow)]
struct RawSet {
    id: Uuid,
    title: String,
    source_kind: String,
    test_count: i64,
    created_at: OffsetDateTime,
}

impl From<RawSet> for TestSetRow {
    fn from(row: RawSet) -> Self {
        Self {
            id: row.id,
            title: row.title,
            source: row.source_kind,
            test_count: row.test_count,
            created_at: row.created_at,
        }
    }
}

macro_rules! set_columns {
    () => {
        concat!(
            "SELECT ts.id, ts.title, ts.source_kind, ts.created_at, c.n AS test_count \
             FROM test_sets ts \
             JOIN LATERAL (SELECT count(*) AS n FROM tests t WHERE t.test_set_id = ts.id AND ",
            visible!(),
            ") c ON c.n > 0 "
        )
    };
}

/// A book is listed while it has at least one test the caller may list.
pub async fn list_test_sets(
    pool: &PgPool,
    caller: Uuid,
    limit: i64,
    after: Cursor,
) -> Result<Vec<TestSetRow>, sqlx::Error> {
    let rows: Vec<RawSet> = sqlx::query_as(concat!(
        set_columns!(),
        "WHERE ts.owner_id = $1 AND ts.deleted_at IS NULL \
           AND ($2::timestamptz IS NULL OR (ts.created_at, ts.id) < ($2, $3)) \
         ORDER BY ts.created_at DESC, ts.id DESC LIMIT $4"
    ))
    .bind(caller)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(TestSetRow::from).collect())
}

/// One book with its tests, by number.
pub async fn get_test_set(
    pool: &PgPool,
    caller: Uuid,
    set_id: Uuid,
) -> Result<(TestSetRow, Vec<TestRow>), LibraryError> {
    let set: RawSet = sqlx::query_as(concat!(
        set_columns!(),
        "WHERE ts.id = $2 AND ts.owner_id = $1 AND ts.deleted_at IS NULL"
    ))
    .bind(caller)
    .bind(set_id)
    .fetch_optional(pool)
    .await?
    .ok_or(LibraryError::NotFound)?;
    let tests: Vec<RawTest> = sqlx::query_as(concat!(
        "SELECT t.id, t.title, t.source_kind, t.trust, t.visibility, t.created_at FROM tests t \
         WHERE ",
        visible!(),
        " AND t.test_set_id = $2 ORDER BY t.number, t.created_at, t.id"
    ))
    .bind(caller)
    .bind(set_id)
    .fetch_all(pool)
    .await?;
    Ok((set.into(), tests.into_iter().map(TestRow::from).collect()))
}

#[derive(FromRow)]
struct RawFacts {
    test_id: Uuid,
    section_id: Uuid,
    skill: String,
    total_questions: i32,
    numbered_questions: i32,
    unanswered: i32,
    ai_only: i32,
    flagged: i32,
    parts_without_audio: i32,
    embedded_parts: i32,
}

/// The facts of the newest complete version of every section of the given tests, in one
/// statement whatever the number of tests or questions. Sections come in the order listening,
/// reading, writing, speaking. Ids that are not the caller's give nothing.
pub async fn section_facts(
    pool: &PgPool,
    caller: Uuid,
    test_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Vec<SectionFacts>>, sqlx::Error> {
    if test_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<RawFacts> = sqlx::query_as(
        "WITH newest AS ( \
             SELECT DISTINCT ON (s.id) s.test_id, s.id AS section_id, s.skill, v.id AS version_id \
             FROM sections s \
             JOIN tests t ON t.id = s.test_id \
             JOIN section_versions v ON v.section_id = s.id \
             WHERE s.test_id = ANY($2) AND t.owner_id = $1 AND v.state = 'complete' \
             ORDER BY s.id, v.number DESC), \
         per_question AS ( \
             SELECT n.test_id, n.section_id, n.skill, q.id AS question_id, q.number, q.part, \
                    cardinality(q.flags) > 0 AS flagged, \
                    EXISTS (SELECT 1 FROM answers a WHERE a.question_id = q.id \
                            AND a.superseded_at IS NULL) AS answered, \
                    EXISTS (SELECT 1 FROM answers a WHERE a.question_id = q.id \
                            AND a.superseded_at IS NULL AND a.source IN ('user', 'original')) AS has_key, \
                    EXISTS (SELECT 1 FROM section_audio sa WHERE sa.section_version_id = n.version_id \
                            AND sa.part = q.part) AS has_audio, \
                    EXISTS (SELECT 1 FROM section_embeds se WHERE se.section_version_id = n.version_id \
                            AND se.part = q.part) AS has_embed \
             FROM newest n LEFT JOIN questions q ON q.section_version_id = n.version_id) \
         SELECT test_id, section_id, skill, \
                count(question_id)::int4 AS total_questions, \
                (count(DISTINCT number) FILTER (WHERE number BETWEEN 1 AND 40))::int4 AS numbered_questions, \
                (count(*) FILTER (WHERE question_id IS NOT NULL AND NOT answered))::int4 AS unanswered, \
                (count(*) FILTER (WHERE question_id IS NOT NULL AND answered AND NOT has_key))::int4 AS ai_only, \
                (count(*) FILTER (WHERE flagged))::int4 AS flagged, \
                (count(DISTINCT part) FILTER (WHERE question_id IS NOT NULL AND NOT has_audio AND NOT has_embed))::int4 AS parts_without_audio, \
                (count(DISTINCT part) FILTER (WHERE question_id IS NOT NULL AND NOT has_audio AND has_embed))::int4 AS embedded_parts \
         FROM per_question GROUP BY test_id, section_id, skill",
    )
    .bind(caller)
    .bind(test_ids)
    .fetch_all(pool)
    .await?;
    let mut by_test: BTreeMap<Uuid, Vec<SectionFacts>> = BTreeMap::new();
    for row in rows {
        let Some(skill) = Skill::parse(&row.skill) else {
            continue;
        };
        by_test.entry(row.test_id).or_default().push(SectionFacts {
            section_id: row.section_id,
            skill,
            total_questions: row.total_questions,
            numbered_questions: row.numbered_questions,
            unanswered: row.unanswered,
            ai_only: row.ai_only,
            flagged: row.flagged,
            parts_without_audio: row.parts_without_audio,
            embedded_parts: row.embedded_parts,
        });
    }
    for list in by_test.values_mut() {
        list.sort_by_key(|facts| facts.skill);
    }
    Ok(by_test)
}

/// The pages kept as originals with a test, by skill: `(skill, pages)`, reading first. Only the
/// owner's test gives anything.
pub async fn stored_originals(
    pool: &PgPool,
    owner: Uuid,
    test_id: Uuid,
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT o.skill, count(*) FROM test_originals o JOIN tests t ON t.id = o.test_id \
         WHERE o.test_id = $1 AND t.owner_id = $2 \
         GROUP BY o.skill \
         ORDER BY CASE o.skill WHEN 'reading' THEN 1 WHEN 'writing' THEN 2 ELSE 3 END",
    )
    .bind(test_id)
    .bind(owner)
    .fetch_all(pool)
    .await
}
