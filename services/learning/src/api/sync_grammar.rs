//! The `grammar_answer` op of `POST /api/v1/sync/changes` (F13-R03). The answers of one topic
//! given on one study day are one review, stored already finished. It is graded here again, by
//! the keys and the rules of the online session.

use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::error::ApiResult;
use super::errors::store_error;
use super::grammar_sessions::{self as online, RoundResult};
use super::sync_changes::{OpError, Outcome, Rejection};
use crate::app::AppState;
use crate::grammar::mastery::{Kind, MIN_ANSWERS};
use crate::grammar::{ExerciseKind, grade};
use crate::store::grammar::{self, GrammarError, MasteryRow};
use crate::store::grammar_reports as reports;
use crate::store::grammar_sessions::{self as sessions, NewAnswer};
use crate::store::sync::{self, NewOfflineSession, OfflineReview, OfflineSession};
use crate::vocab::schedule::local_date;

/// `jsonb` cannot hold this character.
const NUL: char = '\0';

/// One offline answer as it arrived.
pub(super) struct Offline<'a> {
    pub op_id: Uuid,
    pub map: &'a Map<String, Value>,
    /// When it was given, by the server's clock.
    pub at: OffsetDateTime,
}

fn holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(NUL),
        Value::Array(items) => items.iter().any(holds_nul),
        _ => false,
    }
}

pub(super) async fn answer(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    given: &Offline<'_>,
) -> Result<Outcome, OpError> {
    let exercise_id = given
        .map
        .get("exercise_id")
        .and_then(Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok())
        .ok_or(Rejection::Invalid)?;
    let value = given
        .map
        .get("value")
        .filter(|value| (value.is_string() || value.is_array()) && !holds_nul(value))
        .ok_or(Rejection::Invalid)?;
    let (topic, exercise) = sync::offline_exercise(tx, exercise_id)
        .await?
        .ok_or(Rejection::NotFound)?;
    // A comment on an own sentence needs the learner online.
    if exercise.kind == ExerciseKind::OwnSentence {
        return Err(Rejection::Invalid.into());
    }
    let graded = grade::read_value(exercise.kind, value).map_err(|_| Rejection::Invalid)?;

    sessions::lock_topic(tx, user_id, &topic).await?;
    let session = session_of_day(state, tx, user_id, &topic, given.at).await?;
    sync::add_session_exercise(tx, session.session_id, exercise_id).await?;
    // Only the first answer to an exercise counts, and none to an exercise reported as wrong.
    let counted = !sessions::has_counted(tx, user_id, session.session_id, exercise_id).await?
        && !reports::is_reported(tx, user_id, exercise_id).await?;
    let answer = NewAnswer {
        answer_id: state.ids.next_id(),
        session_id: session.session_id,
        user_id,
        exercise_id,
        op_id: given.op_id,
        value,
        correct: Some(grade::is_correct(
            &graded,
            &exercise.pieces,
            &exercise.accepted,
        )),
        counted,
        error_code: Some(&exercise.error_code),
    };
    match sessions::insert_answer(tx, &answer, given.at).await {
        Ok(()) => {}
        Err(GrammarError::Rejected) => return Err(Rejection::Invalid.into()),
        Err(GrammarError::Store(error)) => return Err(error.into()),
        Err(error) => {
            tracing::error!(error = %error, "cannot store an offline answer");
            return Err(online::internal().into());
        }
    }
    refresh(tx, user_id, &topic, &session, given.at).await?;
    Ok(Outcome {
        review: Some(OfflineReview {
            day: local_date(given.at),
            topic_code: topic,
        }),
        ..Outcome::default()
    })
}

/// The review of the topic on the study day of `at`, made when there is none.
async fn session_of_day(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: Uuid,
    topic: &str,
    at: OffsetDateTime,
) -> Result<OfflineSession, OpError> {
    let day = local_date(at);
    if let Some(found) = sync::offline_session(conn, user_id, topic, day).await? {
        return Ok(found);
    }
    let lesson = grammar::published_lesson(conn, topic)
        .await?
        .ok_or(Rejection::NotFound)?;
    let session_id = state.ids.next_id();
    let new = NewOfflineSession {
        session_id,
        user_id,
        topic_code: topic,
        lesson_version: lesson.version,
        day,
        at,
    };
    sync::insert_offline_session(conn, &new).await?;
    Ok(OfflineSession {
        session_id,
        decided: false,
        summary: Value::Null,
    })
}

fn level_of(standing: Option<&MasteryRow>) -> &'static str {
    online::level_text(standing.map(|row| row.level))
}

/// Brings the answers counted in the summary up to date. The standing in it is the one now,
/// until the review rules have been decided.
async fn refresh(
    conn: &mut PgConnection,
    user_id: Uuid,
    topic: &str,
    session: &OfflineSession,
    at: OffsetDateTime,
) -> Result<(), OpError> {
    let totals = sessions::counted_totals(conn, user_id, session.session_id).await?;
    let summary = if session.decided {
        let mut summary = session.summary.clone();
        summary["answered"] = json!(totals.0);
        summary["correct"] = json!(totals.1);
        summary
    } else {
        let standing = grammar::mastery(conn, user_id, topic)
            .await
            .map_err(store_error)?;
        online::summary_json(
            totals,
            level_of(standing.as_ref()),
            standing.as_ref().map(|row| row.level),
            standing.as_ref().and_then(|row| row.next_review_at),
        )?
    };
    sync::keep_offline_summary(conn, user_id, session.session_id, &summary, None, at).await?;
    Ok(())
}

/// Runs the review rules of an offline review, once, as of its latest answer. The caller does
/// this after all the answers of a call, so that the review is judged on all of them. The rules
/// leave alone a topic the learner has no standing on, and a standing newer than the answers.
pub(super) async fn judge(
    state: &AppState,
    user_id: Uuid,
    review: &OfflineReview,
    tz: &str,
) -> ApiResult<()> {
    let topic = review.topic_code.as_str();
    let mut tx = state.pool.begin().await?;
    sessions::lock_topic(&mut tx, user_id, topic)
        .await
        .map_err(store_error)?;
    let session = sync::offline_session(&mut tx, user_id, topic, review.day)
        .await
        .map_err(store_error)?;
    let Some(session) = session.filter(|session| !session.decided) else {
        return Ok(());
    };
    let (answered, correct) = sessions::counted_totals(&mut tx, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    let latest = sync::latest_counted(&mut tx, user_id, session.session_id)
        .await
        .map_err(store_error)?;
    let Some(latest) = latest.filter(|_| answered >= MIN_ANSWERS) else {
        return Ok(());
    };
    let standing = grammar::mastery(&mut tx, user_id, topic)
        .await
        .map_err(store_error)?;
    let written = sync::standing_written_at(&mut tx, user_id, topic)
        .await
        .map_err(store_error)?;
    let summary = if written.is_some_and(|written| written <= latest) {
        let result = RoundResult {
            topic,
            session_id: session.session_id,
            kind: Kind::Review,
            answered,
            correct,
        };
        let moved = online::apply_rules(&mut tx, user_id, &result, tz, latest).await?;
        online::summary_json(
            (answered, correct),
            moved.before,
            moved.after,
            moved.next_review_at,
        )?
    } else {
        online::summary_json(
            (answered, correct),
            level_of(standing.as_ref()),
            standing.as_ref().map(|row| row.level),
            standing.as_ref().and_then(|row| row.next_review_at),
        )?
    };
    sync::keep_offline_summary(
        &mut tx,
        user_id,
        session.session_id,
        &summary,
        Some(level_of(standing.as_ref())),
        latest,
    )
    .await
    .map_err(store_error)?;
    tx.commit().await?;
    Ok(())
}
