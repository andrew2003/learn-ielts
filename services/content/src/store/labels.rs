//! Labels of a test: reads for the library and the writes of a person. Every statement filters
//! on the owner. A write here only ever touches `user` rows; the classifier writes `ai` rows in
//! `store::classify`, so a label of a person can never be overwritten by a machine.

use std::collections::BTreeMap;

use common::problem::FieldError;
use common::taxonomy::TAXONOMY_VERSION;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Ctx, reviews};
use crate::domain::labels::{
    Change, Classification, FIELD_ACCENT, FIELD_CONTEXT, FIELD_QUESTION_TYPE, FIELD_TOPIC, Label,
    TestUpdate, effective,
};
use crate::domain::review::Visibility;

pub const SKILL_LISTENING: &str = "listening";

#[derive(Debug, Clone)]
struct Row {
    field: String,
    part: i16,
    first_question: i16,
    source: String,
    value: String,
}

/// The labels of one test, both sources.
#[derive(Debug, Clone, Default)]
pub struct TestLabels {
    rows: Vec<Row>,
}

impl TestLabels {
    fn pick(&self, field: &str, part: i16, first_question: i16) -> Option<Label> {
        let find = |source: &str| {
            self.rows
                .iter()
                .find(|row| {
                    row.field == field
                        && row.part == part
                        && row.first_question == first_question
                        && row.source == source
                })
                .map(|row| row.value.as_str())
        };
        effective(find("user"), find("ai"))
    }

    pub fn topic(&self) -> Option<Label> {
        self.pick(FIELD_TOPIC, 0, 0)
    }

    /// The topic of one part: its own label, else the one of the whole test.
    pub fn part_topic(&self, part: i16) -> Option<Label> {
        self.pick(FIELD_TOPIC, part, 0).or_else(|| self.topic())
    }

    pub fn context(&self, part: i16) -> Option<Label> {
        self.pick(FIELD_CONTEXT, part, 0)
    }

    pub fn accent(&self, part: i16) -> Option<Label> {
        self.pick(FIELD_ACCENT, part, 0)
    }

    /// The type of the group that starts at `first_question`, set by a person or by the AI.
    pub fn question_type(&self, first_question: i32) -> Option<Label> {
        i16::try_from(first_question)
            .ok()
            .and_then(|number| self.pick(FIELD_QUESTION_TYPE, 0, number))
    }
}

#[derive(FromRow)]
struct Loaded {
    test_id: Uuid,
    field: String,
    part: i16,
    first_question: i16,
    source: String,
    value: String,
    state: Option<String>,
    unsure: bool,
}

/// What the library shows of a page of tests besides their own columns.
#[derive(Debug, Clone, Default)]
pub struct PageLabels {
    pub labels: BTreeMap<Uuid, TestLabels>,
    /// A test with no classification job is absent (`none`).
    pub classification: BTreeMap<Uuid, Classification>,
}

impl PageLabels {
    pub fn classification_of(&self, test_id: Uuid) -> Classification {
        self.classification
            .get(&test_id)
            .copied()
            .unwrap_or(Classification::None)
    }
}

/// The labels and the classification state of the given tests of the caller, in one statement
/// whatever the number of tests.
pub async fn load(
    pool: &PgPool,
    owner: Uuid,
    test_ids: &[Uuid],
) -> Result<PageLabels, sqlx::Error> {
    let mut page = PageLabels::default();
    if test_ids.is_empty() {
        return Ok(page);
    }
    let rows: Vec<Loaded> = sqlx::query_as(
        "SELECT l.test_id, l.field, l.part, l.first_question, l.source, l.value, \
                NULL::text AS state, false AS unsure \
         FROM test_labels l JOIN tests t ON t.id = l.test_id \
         WHERE t.owner_id = $1 AND l.test_id = ANY($2) \
         UNION ALL \
         SELECT c.test_id, '', 0::smallint, 0::smallint, '', '', c.state, cardinality(c.needs_check) > 0 \
         FROM classify_jobs c JOIN tests t ON t.id = c.test_id \
         WHERE t.owner_id = $1 AND c.test_id = ANY($2)",
    )
    .bind(owner)
    .bind(test_ids)
    .fetch_all(pool)
    .await?;
    for row in rows {
        match row.state {
            Some(state) => {
                let found = Classification::of_job(&state, row.unsure);
                page.classification
                    .entry(row.test_id)
                    .and_modify(|current| *current = current.merge(found))
                    .or_insert(found);
            }
            None => page.labels.entry(row.test_id).or_default().rows.push(Row {
                field: row.field,
                part: row.part,
                first_question: row.first_question,
                source: row.source,
                value: row.value,
            }),
        }
    }
    Ok(page)
}

/// One question group of the newest complete version of a section.
#[derive(Debug, Clone, FromRow)]
pub struct GroupRow {
    pub section_id: Uuid,
    pub skill: String,
    pub position: i32,
    pub part: i32,
    pub first_question: i32,
    pub last_question: i32,
    /// The type the import recognised in the first question of the group.
    pub recognised: Option<String>,
}

/// The groups of every section of the caller's test, by section, position and part.
pub async fn groups_of(
    pool: &PgPool,
    owner: Uuid,
    test_id: Uuid,
) -> Result<Vec<GroupRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT s.id AS section_id, s.skill, g.position, g.part, g.first_question, g.last_question, \
                (SELECT q.question_type FROM questions q WHERE q.group_id = g.id \
                 ORDER BY q.number LIMIT 1) AS recognised \
         FROM sections s \
         JOIN tests t ON t.id = s.test_id \
         JOIN LATERAL (SELECT v.id FROM section_versions v \
                       WHERE v.section_id = s.id AND v.state = 'complete' \
                       ORDER BY v.number DESC LIMIT 1) newest ON true \
         JOIN question_groups g ON g.section_version_id = newest.id \
         WHERE s.test_id = $2 AND t.owner_id = $1 \
         ORDER BY s.skill, g.position",
    )
    .bind(owner)
    .bind(test_id)
    .fetch_all(pool)
    .await
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("not found")]
    NotFound,
    #[error("the test was withdrawn")]
    Withdrawn,
    #[error("the test may not be shared")]
    CopyrightBlocked,
    #[error("a target does not exist")]
    UnknownTarget(Vec<FieldError>),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// The key of a label inside a test: a topic has no skill, part or group; a part label names the
/// part; a question type names the group by its first question.
#[derive(Clone, Copy)]
struct Key<'a> {
    field: &'a str,
    skill: &'a str,
    part: i16,
    first_question: i16,
}

async fn upsert(
    tx: &mut Transaction<'_, Postgres>,
    test_id: Uuid,
    key: Key<'_>,
    value: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO test_labels (test_id, field, skill, part, first_question, source, value, \
             confidence, taxonomy_version, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 'user', $6, NULL, $7, $8) \
         ON CONFLICT (test_id, field, skill, part, first_question, source) \
         DO UPDATE SET value = EXCLUDED.value, taxonomy_version = EXCLUDED.taxonomy_version, \
                       updated_at = EXCLUDED.updated_at",
    )
    .bind(test_id)
    .bind(key.field)
    .bind(key.skill)
    .bind(key.part)
    .bind(key.first_question)
    .bind(value)
    .bind(i32::try_from(TAXONOMY_VERSION).unwrap_or(i32::MAX))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn clear(
    tx: &mut Transaction<'_, Postgres>,
    test_id: Uuid,
    key: Key<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM test_labels WHERE test_id = $1 AND field = $2 AND skill = $3 \
         AND part = $4 AND first_question = $5 AND source = 'user'",
    )
    .bind(test_id)
    .bind(key.field)
    .bind(key.skill)
    .bind(key.part)
    .bind(key.first_question)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn write<T: Copy>(
    tx: &mut Transaction<'_, Postgres>,
    now: OffsetDateTime,
    test_id: Uuid,
    key: Key<'_>,
    change: Change<T>,
    code: impl Fn(T) -> &'static str,
) -> Result<(), sqlx::Error> {
    match change {
        Change::Keep => Ok(()),
        Change::Clear => clear(tx, test_id, key).await,
        Change::Set(value) => upsert(tx, test_id, key, code(value), now).await,
    }
}

/// Applies the change of a person to their own finished test, in the caller's transaction.
pub async fn update_test(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    test_id: Uuid,
    update: &TestUpdate,
) -> Result<(), UpdateError> {
    let found: Option<(Option<OffsetDateTime>, String)> = sqlx::query_as(
        "SELECT withdrawn_at, visibility FROM tests \
         WHERE id = $2 AND owner_id = $1 AND state = 'complete' AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(owner)
    .bind(test_id)
    .fetch_optional(&mut **tx)
    .await?;
    let current = match found {
        None => return Err(UpdateError::NotFound),
        Some((Some(_), _)) => return Err(UpdateError::Withdrawn),
        Some((None, visibility)) => Visibility::parse(&visibility).unwrap_or(Visibility::Private),
    };
    if !update.parts.is_empty() || !update.groups.is_empty() {
        let targets: Vec<(i32, i32)> = sqlx::query_as(
            "SELECT g.part, g.first_question FROM sections s \
             JOIN LATERAL (SELECT v.id FROM section_versions v \
                           WHERE v.section_id = s.id AND v.state = 'complete' \
                           ORDER BY v.number DESC LIMIT 1) newest ON true \
             JOIN question_groups g ON g.section_version_id = newest.id \
             WHERE s.test_id = $1 AND s.skill = 'listening'",
        )
        .bind(test_id)
        .fetch_all(&mut **tx)
        .await?;
        let mut missing = Vec::new();
        for change in &update.parts {
            if !targets
                .iter()
                .any(|(part, _)| *part == i32::from(change.part))
            {
                missing.push(FieldError::new(
                    &format!("labels.parts[{}].part", change.index),
                    "UNKNOWN_TARGET",
                ));
            }
        }
        for change in &update.groups {
            if !targets
                .iter()
                .any(|(_, first)| *first == i32::from(change.first_question))
            {
                missing.push(FieldError::new(
                    &format!("labels.groups[{}].first_question", change.index),
                    "UNKNOWN_TARGET",
                ));
            }
        }
        if !missing.is_empty() {
            return Err(UpdateError::UnknownTarget(missing));
        }
    }
    write(
        tx,
        ctx.now,
        test_id,
        Key {
            field: FIELD_TOPIC,
            skill: "",
            part: 0,
            first_question: 0,
        },
        update.topic,
        |t| t.as_str(),
    )
    .await?;
    for change in &update.parts {
        write(
            tx,
            ctx.now,
            test_id,
            Key {
                field: FIELD_CONTEXT,
                skill: SKILL_LISTENING,
                part: change.part,
                first_question: 0,
            },
            change.context,
            |value| value.as_str(),
        )
        .await?;
        write(
            tx,
            ctx.now,
            test_id,
            Key {
                field: FIELD_ACCENT,
                skill: SKILL_LISTENING,
                part: change.part,
                first_question: 0,
            },
            change.accent,
            |value| value.as_str(),
        )
        .await?;
    }
    for change in &update.groups {
        write(
            tx,
            ctx.now,
            test_id,
            Key {
                field: FIELD_QUESTION_TYPE,
                skill: SKILL_LISTENING,
                part: 0,
                first_question: change.first_question,
            },
            change.question_type,
            |value| value.as_str(),
        )
        .await?;
    }
    sqlx::query("UPDATE tests SET title = COALESCE($2, title), updated_at = $3 WHERE id = $1")
        .bind(test_id)
        .bind(update.title.as_deref())
        .bind(ctx.now)
        .execute(&mut **tx)
        .await?;
    change_visibility(tx, ctx, owner, test_id, current, update).await
}

/// Offers the test for review or takes it back. A test that is or becomes offered must still
/// pass the copyright check, so a rename cannot slip a publisher in.
async fn change_visibility(
    tx: &mut Transaction<'_, Postgres>,
    ctx: Ctx<'_>,
    owner: Uuid,
    test_id: Uuid,
    current: Visibility,
    update: &TestUpdate,
) -> Result<(), UpdateError> {
    let wanted = update.visibility.unwrap_or(current);
    let needs_check = current != wanted || update.title.is_some();
    if wanted == Visibility::Contribute
        && needs_check
        && reviews::copyright_blocked(tx, test_id).await?
    {
        return Err(UpdateError::CopyrightBlocked);
    }
    if current == wanted {
        return Ok(());
    }
    sqlx::query(
        "UPDATE tests SET visibility = $2, \
             shared_at = CASE WHEN $2 = 'private' THEN NULL ELSE shared_at END \
         WHERE id = $1",
    )
    .bind(test_id)
    .bind(wanted.as_str())
    .execute(&mut **tx)
    .await?;
    match wanted {
        Visibility::Contribute => reviews::open_contribution(tx, ctx, owner, test_id).await?,
        Visibility::Private => reviews::cancel_open(tx, ctx.now, owner, test_id).await?,
    }
    Ok(())
}
