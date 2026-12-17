//! Collocation cards, their sessions and answers. A collocation is a card of its own kind with
//! one row more. Every query carries `user_id`. The rows hold the learner's own text: never
//! logged.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Row, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::StoreError;
use super::cards::{self, Inserted, NewCard};
use crate::vocab::collocation::{Candidate, L1Match, MEANING_KEY, Pattern, Register, Step};

#[derive(Debug, Clone)]
pub struct Collocation {
    pub id: Uuid,
    pub phrase: String,
    pub meaning_vi: Option<String>,
    pub meaning_en: Option<String>,
    pub topic: Option<String>,
    pub note: Option<String>,
    pub state: String,
    pub revision: i32,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub deleted_at: Option<OffsetDateTime>,
    pub pattern: Pattern,
    pub l1_match: L1Match,
    pub register: Option<Register>,
    pub wrong_pairing: Option<String>,
    pub variants: Vec<String>,
    pub step: Step,
    pub source: String,
    /// How often each field was changed; a field that is absent never was.
    pub revisions: BTreeMap<String, i32>,
}

macro_rules! columns {
    () => {
        "c.id, c.headword, c.meaning_vi, c.meaning_en, c.topic, c.note, c.state, c.revision, \
         c.created_at, c.updated_at, c.deleted_at, k.pattern, k.l1_match, k.register, \
         k.wrong_pairing, k.variants, k.step, k.source, k.revisions \
         FROM collocations k JOIN cards c ON c.id = k.card_id AND c.user_id = k.user_id "
    };
}

fn collocation_of(row: &PgRow) -> Result<Collocation, StoreError> {
    let text = |column: &str| -> Result<String, StoreError> { Ok(row.try_get(column)?) };
    let register: Option<String> = row.try_get("register")?;
    Ok(Collocation {
        id: row.try_get("id")?,
        phrase: row.try_get("headword")?,
        meaning_vi: row.try_get("meaning_vi")?,
        meaning_en: row.try_get("meaning_en")?,
        topic: row.try_get("topic")?,
        note: row.try_get("note")?,
        state: row.try_get("state")?,
        revision: row.try_get("revision")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        deleted_at: row.try_get("deleted_at")?,
        pattern: Pattern::parse(&text("pattern")?).ok_or(StoreError::Corrupt)?,
        l1_match: L1Match::parse(&text("l1_match")?).ok_or(StoreError::Corrupt)?,
        register: register
            .map(|name| Register::parse(&name).ok_or(StoreError::Corrupt))
            .transpose()?,
        wrong_pairing: row.try_get("wrong_pairing")?,
        variants: row.try_get::<Json<Vec<String>>, _>("variants")?.0,
        step: Step::parse(&text("step")?).ok_or(StoreError::Corrupt)?,
        source: text("source")?,
        revisions: row
            .try_get::<Json<BTreeMap<String, i32>>, _>("revisions")?
            .0,
    })
}

/// The learner's collocation, deleted or not.
pub async fn find(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<Option<Collocation>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        "WHERE k.user_id = $1 AND k.card_id = $2"
    ))
    .bind(user_id)
    .bind(card_id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(collocation_of).transpose()
}

/// The same, locked until the transaction ends. Only the collocation row is locked: a review
/// sent at the same time still adds to the log of the card.
pub async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
) -> Result<Option<Collocation>, StoreError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        "WHERE k.user_id = $1 AND k.card_id = $2 FOR UPDATE OF k"
    ))
    .bind(user_id)
    .bind(card_id)
    .fetch_optional(&mut **tx)
    .await?;
    row.as_ref().map(collocation_of).transpose()
}

/// These collocations of the learner that are not deleted.
pub async fn by_ids(
    conn: &mut PgConnection,
    user_id: Uuid,
    card_ids: &[Uuid],
) -> Result<HashMap<Uuid, Collocation>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        "WHERE k.user_id = $1 AND k.card_id = ANY($2) AND c.deleted_at IS NULL"
    ))
    .bind(user_id)
    .bind(card_ids)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| collocation_of(row).map(|found| (found.id, found)))
        .collect()
}

#[derive(Debug, Default)]
pub struct Filter {
    /// Part of the phrase key.
    pub contains: Option<String>,
    pub state: Option<String>,
    pub pattern: Option<Pattern>,
    pub l1_match: Option<L1Match>,
    /// Only collocations older than this `(created_at, id)`.
    pub after: Option<(OffsetDateTime, Uuid)>,
}

/// Live collocations, newest first.
pub async fn list(
    conn: &mut PgConnection,
    user_id: Uuid,
    filter: &Filter,
    limit: usize,
) -> Result<Vec<Collocation>, StoreError> {
    let contains = filter.contains.as_ref().map(|part| {
        let escaped = part
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        "WHERE k.user_id = $1 AND c.deleted_at IS NULL \
         AND ($2::text IS NULL OR c.headword_key LIKE $2) \
         AND ($3::text IS NULL OR c.state = $3) \
         AND ($4::text IS NULL OR k.pattern = $4) \
         AND ($5::text IS NULL OR k.l1_match = $5) \
         AND ($6::timestamptz IS NULL OR (c.created_at, c.id) < ($6, $7)) \
         ORDER BY c.created_at DESC, c.id DESC LIMIT $8"
    ))
    .bind(user_id)
    .bind(contains)
    .bind(&filter.state)
    .bind(filter.pattern.map(Pattern::as_str))
    .bind(filter.l1_match.map(L1Match::as_str))
    .bind(filter.after.map(|(created_at, _)| created_at))
    .bind(filter.after.map(|(_, id)| id))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(conn)
    .await?;
    rows.iter().map(collocation_of).collect()
}

/// What is kept of a phrase besides its card.
#[derive(Debug, Clone)]
pub struct Details {
    pub pattern: Pattern,
    pub l1_match: L1Match,
    pub register: Option<Register>,
    pub wrong_pairing: Option<String>,
    pub variants: Vec<String>,
    pub verb_key: Option<String>,
    pub source: &'static str,
}

/// Adds the card of a phrase, its memories and its details, unless the learner has a live card
/// for this phrase. Two calls at once make one. The "listen" memory starts switched off.
pub async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    card: &NewCard,
    details: &Details,
    now: OffsetDateTime,
) -> Result<Inserted, StoreError> {
    let inserted = cards::insert_with_key(tx, card, MEANING_KEY, now).await?;
    let Inserted::Created(id) = inserted else {
        return Ok(inserted);
    };
    sqlx::query("UPDATE cards SET kind = 'collocation' WHERE user_id = $1 AND id = $2")
        .bind(card.user_id)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    set_listen(tx, card.user_id, id, false).await?;
    sqlx::query(
        "INSERT INTO collocations (card_id, user_id, pattern, l1_match, register, \
         wrong_pairing, variants, verb_key, source) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(card.user_id)
    .bind(details.pattern.as_str())
    .bind(details.l1_match.as_str())
    .bind(details.register.map(Register::as_str))
    .bind(&details.wrong_pairing)
    .bind(Json(&details.variants))
    .bind(&details.verb_key)
    .bind(details.source)
    .execute(&mut **tx)
    .await?;
    Ok(inserted)
}

pub async fn set_listen(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    enabled: bool,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE card_memories SET enabled = $3 \
         WHERE user_id = $1 AND card_id = $2 AND memory = 'listen'",
    )
    .bind(user_id)
    .bind(card_id)
    .bind(enabled)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Writes the fields an edit may change.
pub async fn save(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    collocation: &Collocation,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE cards SET meaning_vi = $3, meaning_en = $4, topic = $5, note = $6, state = $7, \
         updated_at = $8 WHERE user_id = $1 AND id = $2",
    )
    .bind(user_id)
    .bind(collocation.id)
    .bind(&collocation.meaning_vi)
    .bind(&collocation.meaning_en)
    .bind(&collocation.topic)
    .bind(&collocation.note)
    .bind(&collocation.state)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE collocations SET l1_match = $3, register = $4, wrong_pairing = $5, \
         variants = $6, revisions = $7 WHERE user_id = $1 AND card_id = $2",
    )
    .bind(user_id)
    .bind(collocation.id)
    .bind(collocation.l1_match.as_str())
    .bind(collocation.register.map(Register::as_str))
    .bind(&collocation.wrong_pairing)
    .bind(Json(&collocation.variants))
    .bind(Json(&collocation.revisions))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Every live, active phrase of the learner, for choosing a session.
pub async fn candidates(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Candidate>, StoreError> {
    let rows = sqlx::query(
        "SELECT k.card_id, k.step, k.started_day IS NOT NULL AS started, k.l1_match, \
         k.verb_key, c.topic, c.created_at, m.due_at \
         FROM collocations k JOIN cards c ON c.id = k.card_id AND c.user_id = k.user_id \
         LEFT JOIN card_memories m ON m.card_id = k.card_id AND m.user_id = k.user_id \
         AND m.memory = 'use' AND m.enabled \
         WHERE k.user_id = $1 AND c.deleted_at IS NULL AND c.state = 'active'",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            let step: String = row.try_get("step")?;
            let l1_match: String = row.try_get("l1_match")?;
            Ok(Candidate {
                card_id: row.try_get("card_id")?,
                step: Step::parse(&step).ok_or(StoreError::Corrupt)?,
                started: row.try_get("started")?,
                l1_match: L1Match::parse(&l1_match).ok_or(StoreError::Corrupt)?,
                verb_key: row.try_get("verb_key")?,
                topic: row.try_get("topic")?,
                created_at: row.try_get("created_at")?,
                use_due_at: row.try_get("due_at")?,
            })
        })
        .collect()
}

/// Keeps two sessions of one learner from being built at once.
pub async fn lock_learner(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('learning.collocations'), hashtext($1))")
        .bind(user_id.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// How many phrases were put in a session for the first time on `day`.
pub async fn started_on(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<i64, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM collocations WHERE user_id = $1 AND started_day = $2",
    )
    .bind(user_id)
    .bind(day)
    .fetch_one(conn)
    .await?)
}

/// How many words had their first review on `day`.
pub async fn words_started_on(
    conn: &mut PgConnection,
    user_id: Uuid,
    day: Date,
) -> Result<i64, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT r.card_id FROM reviews r \
         JOIN cards c ON c.id = r.card_id AND c.user_id = r.user_id AND c.kind = 'word' \
         WHERE r.user_id = $1 AND r.undo_op_id IS NULL \
         AND NOT EXISTS (SELECT 1 FROM reviews u WHERE u.user_id = $1 \
                         AND u.undo_op_id = r.op_id) \
         GROUP BY r.card_id HAVING min(r.local_date) = $2) AS started",
    )
    .bind(user_id)
    .bind(day)
    .fetch_one(conn)
    .await?)
}

/// The session that is not finished, with the study day it was made on.
pub async fn open_session(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Option<(Uuid, Date)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT id, study_day FROM collocation_sessions \
         WHERE user_id = $1 AND finished_at IS NULL FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?)
}

pub async fn insert_session(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    day: Date,
    chosen: &[Candidate],
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO collocation_sessions (id, user_id, study_day, created_at) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(day)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let ids: Vec<Uuid> = chosen.iter().map(|candidate| candidate.card_id).collect();
    let revisits: Vec<bool> = chosen
        .iter()
        .map(|candidate| candidate.step == Step::Done)
        .collect();
    sqlx::query(
        "INSERT INTO collocation_session_items (session_id, card_id, user_id, position, revisit) \
         SELECT $1, l.card_id, $2, l.place::int, l.revisit \
         FROM UNNEST($3::uuid[], $4::boolean[]) WITH ORDINALITY AS l (card_id, revisit, place)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(&ids)
    .bind(&revisits)
    .execute(&mut **tx)
    .await?;
    // A phrase counts as new on the day it is first put in a session.
    sqlx::query(
        "UPDATE collocations SET started_day = $3 \
         WHERE user_id = $1 AND card_id = ANY($2) AND started_day IS NULL",
    )
    .bind(user_id)
    .bind(&ids)
    .bind(day)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn finish_session(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE collocation_sessions SET finished_at = $3 \
         WHERE user_id = $1 AND id = $2 AND finished_at IS NULL",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// What is left of a session, in its order: `(card, is a revisit)`. A phrase that was deleted
/// or suspended meanwhile is not part of it.
pub async fn left(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<Vec<(Uuid, bool)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT i.card_id, i.revisit FROM collocation_session_items i \
         JOIN cards c ON c.id = i.card_id AND c.user_id = i.user_id \
         WHERE i.user_id = $1 AND i.session_id = $2 AND NOT i.done \
         AND c.deleted_at IS NULL AND c.state = 'active' ORDER BY i.position",
    )
    .bind(user_id)
    .bind(session_id)
    .fetch_all(&mut **tx)
    .await?)
}

/// Whether the session is the learner's; it stays locked until the transaction ends.
pub async fn lock_session(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<bool, StoreError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM collocation_sessions WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(session_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(found.is_some())
}

/// A phrase of a session.
#[derive(Debug, Clone, Copy)]
pub struct SessionItem {
    pub done: bool,
    pub revisit: bool,
}

pub async fn session_item(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    card_id: Uuid,
) -> Result<Option<SessionItem>, StoreError> {
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT done, revisit FROM collocation_session_items \
         WHERE user_id = $1 AND session_id = $2 AND card_id = $3",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(card_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(done, revisit)| SessionItem { done, revisit }))
}

pub async fn set_done(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    card_id: Uuid,
) -> Result<(), StoreError> {
    sqlx::query(
        "UPDATE collocation_session_items SET done = true \
         WHERE user_id = $1 AND session_id = $2 AND card_id = $3",
    )
    .bind(user_id)
    .bind(session_id)
    .bind(card_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn set_step(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    card_id: Uuid,
    step: Step,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE collocations SET step = $3 WHERE user_id = $1 AND card_id = $2")
        .bind(user_id)
        .bind(card_id)
        .bind(step.as_str())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The result given for this answer, when it was already recorded.
pub async fn answered(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    op_id: Uuid,
) -> Result<Option<Value>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT result FROM collocation_answers WHERE user_id = $1 AND op_id = $2",
    )
    .bind(user_id)
    .bind(op_id)
    .fetch_optional(&mut **tx)
    .await?)
}

#[derive(Debug)]
pub struct Answer<'a> {
    pub op_id: Uuid,
    pub session_id: Uuid,
    pub card_id: Uuid,
    pub step: &'static str,
    pub value: &'a str,
    pub correct: bool,
    pub result: &'a Value,
}

pub async fn insert_answer(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    answer: &Answer<'_>,
    now: OffsetDateTime,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO collocation_answers \
         (user_id, op_id, session_id, card_id, step, value, correct, result, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(user_id)
    .bind(answer.op_id)
    .bind(answer.session_id)
    .bind(answer.card_id)
    .bind(answer.step)
    .bind(answer.value)
    .bind(answer.correct)
    .bind(answer.result)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// State, whether it was started, and the "use" memory of every live phrase.
#[derive(Debug)]
pub struct Standing {
    pub state: String,
    pub started: bool,
    pub use_reps: i32,
    pub use_stability: Option<f32>,
}

pub async fn standings(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Standing>, StoreError> {
    let rows = sqlx::query(
        "SELECT c.state, k.started_day IS NOT NULL AS started, m.reps, m.stability \
         FROM collocations k JOIN cards c ON c.id = k.card_id AND c.user_id = k.user_id \
         JOIN card_memories m ON m.card_id = k.card_id AND m.user_id = k.user_id \
         AND m.memory = 'use' \
         WHERE k.user_id = $1 AND c.deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Standing {
                state: row.try_get("state")?,
                started: row.try_get("started")?,
                use_reps: row.try_get("reps")?,
                use_stability: row.try_get("stability")?,
            })
        })
        .collect()
}

/// A wrong way the learner typed a phrase, and how often.
#[derive(Debug)]
pub struct WrongPair {
    pub card_id: Uuid,
    pub phrase: String,
    pub typed: String,
    pub count: i64,
}

/// The wrong answers typed at least twice, the most frequent first.
pub async fn wrong_pairs(
    conn: &mut PgConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<WrongPair>, StoreError> {
    let rows: Vec<(Uuid, String, String, i64)> = sqlx::query_as(
        "SELECT a.card_id, c.headword, a.value, count(*) AS times \
         FROM collocation_answers a \
         JOIN cards c ON c.id = a.card_id AND c.user_id = a.user_id AND c.deleted_at IS NULL \
         WHERE a.user_id = $1 AND NOT a.correct AND a.step IN ('recall', 'revisit') \
         AND a.value <> '' GROUP BY a.card_id, c.headword, a.value HAVING count(*) >= 2 \
         ORDER BY times DESC, a.value, a.card_id LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(card_id, phrase, typed, count)| WrongPair {
            card_id,
            phrase,
            typed,
            count,
        })
        .collect())
}
