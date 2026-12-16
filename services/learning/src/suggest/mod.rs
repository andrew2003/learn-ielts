//! Suggested AI lessons of the learner's level (F03-R04), and asking `ai-media` to write one when
//! there are too few. Composing costs money, so it is guarded: one request in flight per learner
//! and level (a unique index), three requests per UTC day, an hour of waiting after a failure.
//! No transaction is held across a call to another service. The lesson holds the answers: it goes
//! from `ai-media` to `content` as received and is never parsed, logged or stored here.

use uuid::Uuid;

use crate::ai_media::{AiMediaError, ComposeJob, LessonState};
use crate::app::AppState;
use crate::content::{Candidate, ContentError};
use crate::level::{self, DEFAULT_LEVEL};
use crate::store::{StoreError, listening};

#[derive(Debug, thiserror::Error)]
pub enum SuggestError {
    /// `content` cannot list the lessons now.
    #[error("content cannot answer now")]
    ContentDown,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

#[derive(Debug)]
pub struct Suggested {
    pub level: u8,
    pub items: Vec<Candidate>,
    pub composing: bool,
}

/// The level of a learner.
pub async fn level_of(state: &AppState, user_id: Uuid) -> Result<u8, SuggestError> {
    let mut conn = state.pool.acquire().await?;
    Ok(listening::level_of(&mut conn, user_id)
        .await?
        .map_or(DEFAULT_LEVEL, |stored| stored.level))
}

pub async fn suggest(
    state: &AppState,
    user_id: Uuid,
    limit: u32,
) -> Result<Suggested, SuggestError> {
    let level = level_of(state, user_id).await?;
    settle_requests(state, user_id).await?;
    let wanted = limit.max(u32::try_from(level::MIN_LESSONS).unwrap_or(2));
    let mut items = state
        .content
        .candidates(user_id, level, wanted)
        .await
        .map_err(|_: ContentError| SuggestError::ContentDown)?;
    if items.len() < level::MIN_LESSONS {
        ask_for_lesson(state, user_id, level).await?;
    }
    items.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let mut conn = state.pool.acquire().await?;
    let composing = !listening::in_flight(&mut conn, user_id).await?.is_empty();
    Ok(Suggested {
        level,
        items,
        composing,
    })
}

/// Looks at each request in flight: gives up a stale one, reads the result of a job, and stores a
/// finished lesson in `content`.
async fn settle_requests(state: &AppState, user_id: Uuid) -> Result<(), SuggestError> {
    let now = state.clock.now();
    let requests = {
        let mut conn = state.pool.acquire().await?;
        listening::in_flight(&mut conn, user_id).await?
    };
    for request in requests {
        let next = if level::is_stale(request.created_at, request.job_id.is_some(), now) {
            Some("expired")
        } else if let Some(job_id) = request.job_id {
            read_job(state, user_id, job_id).await
        } else {
            None
        };
        if let Some(next) = next {
            let mut conn = state.pool.acquire().await?;
            listening::finish_request(&mut conn, user_id, request.id, next, now).await?;
        }
    }
    Ok(())
}

/// The state a request moves to, or `None` to leave it in flight.
async fn read_job(state: &AppState, user_id: Uuid, job_id: Uuid) -> Option<&'static str> {
    match state.ai_media.lesson_result(job_id).await {
        Ok(LessonState::Pending) | Err(_) => None,
        Ok(LessonState::Failed | LessonState::Done(None)) => Some("failed"),
        Ok(LessonState::Done(Some(lesson))) => state
            .content
            .create_ai_section(user_id, job_id, lesson)
            .await
            .ok()
            .map(|()| "stored"),
    }
}

async fn ask_for_lesson(state: &AppState, user_id: Uuid, level: u8) -> Result<(), SuggestError> {
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    if !listening::in_flight(&mut conn, user_id).await?.is_empty() {
        return Ok(());
    }
    let facts = listening::request_facts(
        &mut conn,
        user_id,
        level::day_start(now),
        now - level::FAILED_WAIT,
    )
    .await?;
    if facts.today >= level::MAX_REQUESTS_PER_DAY || facts.recent_failure {
        return Ok(());
    }
    let request_id = state.ids.next_id();
    if !listening::insert_request(&mut conn, user_id, request_id, level, now).await? {
        return Ok(());
    }
    drop(conn);
    let job = ComposeJob {
        user_id,
        request_id,
        level,
        accent: level::accent_for(facts.total),
    };
    let outcome = state.ai_media.compose(&job).await;
    let mut conn = state.pool.acquire().await?;
    match outcome {
        Ok(job_id) => listening::set_job(&mut conn, user_id, request_id, job_id, now).await?,
        Err(AiMediaError::Unavailable | AiMediaError::QuotaExceeded { .. }) => {
            listening::finish_request(&mut conn, user_id, request_id, "failed", now).await?;
        }
    }
    Ok(())
}
