//! Fitting the schedule parameters to a learner who has reviewed enough (F07-R03): once a night,
//! one learner at a time, and only a set that predicts the learner's own log better than the one
//! in use is kept. No card is moved by this: the new set counts from a card's next review.
//! Parameters and review logs are never logged.

use std::collections::HashSet;
use std::sync::Arc;

use fsrs::{ComputeParametersInput, ComputeParametersVersion, FSRS, FSRSItem, FSRSReview};
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::app::AppState;
use crate::store::{StoreError, fsrs_params, reviews};
use crate::vocab::Rating;
use crate::vocab::schedule::{
    LogEntry, Op, STUDY_UTC_OFFSET_MINUTES, effective_rating, local_date,
};

pub const MIN_REVIEWS: i64 = 1000;
pub const MIN_NEW_REVIEWS: i64 = 500;
pub const BETWEEN_FITS: Duration = Duration::days(7);
pub const LEARNERS_PER_NIGHT: i64 = 50;
/// Hours of the night, in the time of the study day, when fits run.
const NIGHT_HOURS: std::ops::Range<u8> = 1..5;
/// How often the loop looks at the clock.
pub const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(600);

/// Makes parameters from a learner's reviews; `None` when it cannot.
pub type Trainer = fn(Vec<FSRSItem>) -> Option<Vec<f32>>;

pub fn train(items: Vec<FSRSItem>) -> Option<Vec<f32>> {
    fsrs::compute_parameters(ComputeParametersInput {
        train_set: items,
        model_version: ComputeParametersVersion::Fsrs6,
        ..ComputeParametersInput::default()
    })
    .ok()
}

/// The night a fit may run for, when `now` is inside one and it has not run yet.
pub fn night_to_run(now: OffsetDateTime, last_run: Option<Date>) -> Option<Date> {
    let offset = Duration::minutes(STUDY_UTC_OFFSET_MINUTES);
    let local = now.to_offset(UtcOffset::UTC).saturating_add(offset);
    let night = local_date(now);
    (NIGHT_HOURS.contains(&local.hour()) && last_run != Some(night)).then_some(night)
}

fn grade_of(rating: Rating) -> u32 {
    match rating {
        Rating::Again => 1,
        Rating::Hard => 2,
        Rating::Good => 3,
        Rating::Easy => 4,
    }
}

/// The training items of review logs, one log per card and memory: only the first review of a
/// study day schedules, so only it is used, and every review after the first is one item with
/// its history. Ordered by the time of the last review, which the fit weighs by.
pub fn training_items<'a>(logs: impl IntoIterator<Item = &'a [LogEntry]>) -> Vec<FSRSItem> {
    let mut items: Vec<(OffsetDateTime, Uuid, FSRSItem)> = Vec::new();
    for log in logs {
        let undone: HashSet<Uuid> = log
            .iter()
            .filter_map(|entry| match entry.op {
                Op::Undo { undo_op_id } => Some(undo_op_id),
                Op::Review { .. } => None,
            })
            .collect();
        let mut kept: Vec<&LogEntry> = log
            .iter()
            .filter(|entry| !undone.contains(&entry.op_id))
            .filter(|entry| matches!(entry.op, Op::Review { .. }))
            .collect();
        kept.sort_by_key(|entry| (entry.reviewed_at, entry.op_id));
        let mut history: Vec<FSRSReview> = Vec::new();
        let mut last_day: Option<Date> = None;
        for entry in kept {
            let Op::Review { game, rating } = entry.op else {
                continue;
            };
            if last_day.is_some_and(|day| entry.local_date <= day) {
                continue;
            }
            let days = last_day.map_or(0, |day| (entry.local_date - day).whole_days());
            last_day = Some(entry.local_date);
            history.push(FSRSReview {
                rating: grade_of(effective_rating(game, rating)),
                delta_t: days as f32,
            });
            if history.len() > 1 {
                let item = FSRSItem {
                    reviews: history.clone(),
                };
                items.push((entry.reviewed_at, entry.op_id, item));
            }
        }
    }
    items.sort_by_key(|(at, op_id, _)| (*at, *op_id));
    items.into_iter().map(|(_, _, item)| item).collect()
}

fn log_loss(values: &[f32], items: &[FSRSItem]) -> Option<f32> {
    let model = FSRS::new(values).ok()?;
    let found = model.evaluate(items.to_vec(), |_| true).ok()?;
    found.log_loss.is_finite().then_some(found.log_loss)
}

/// Whether `candidate` is a usable set that predicts these reviews better than `current`.
pub fn is_better(current: &[f32], candidate: &[f32], items: &[FSRSItem]) -> bool {
    if candidate.len() != current.len() || !candidate.iter().all(|value| value.is_finite()) {
        return false;
    }
    match (log_loss(current, items), log_loss(candidate, items)) {
        (Some(before), Some(after)) => after < before,
        _ => false,
    }
}

async fn review_logs(state: &AppState, user_id: Uuid) -> Result<Vec<Vec<LogEntry>>, StoreError> {
    let mut conn = state.pool.acquire().await?;
    let cards = fsrs_params::reviewed_cards(&mut conn, user_id).await?;
    let logs = reviews::logs_of(&mut conn, user_id, &cards).await?;
    Ok(logs.into_values().collect())
}

/// Whether a new set was stored for this learner.
async fn fit(
    state: &AppState,
    user_id: Uuid,
    reviews_used: i64,
    trainer: Trainer,
) -> Result<bool, StoreError> {
    let logs = review_logs(state, user_id).await?;
    let current = {
        let mut conn = state.pool.acquire().await?;
        fsrs_params::active(&mut conn, user_id).await?
    };
    let found = tokio::task::spawn_blocking(move || {
        let items = training_items(logs.iter().map(Vec::as_slice));
        if items.is_empty() {
            return None;
        }
        let candidate = trainer(items.clone())?;
        is_better(&current.values, &candidate, &items).then_some(candidate)
    })
    .await;
    let values = match found {
        Ok(Some(values)) => values,
        Ok(None) => return Ok(false),
        Err(_) => {
            tracing::warn!("a schedule fit stopped before it finished");
            return Ok(false);
        }
    };
    let used = i32::try_from(reviews_used).unwrap_or(i32::MAX);
    fsrs_params::insert(&state.pool, user_id, &values, used, state.clock.now()).await?;
    Ok(true)
}

/// Fits the learners who are due, at most [`LEARNERS_PER_NIGHT`]; how many sets were stored.
pub async fn run_once(state: &AppState, trainer: Trainer) -> usize {
    let now = state.clock.now();
    let night = local_date(now).to_string();
    let due = fsrs_params::due_for_a_fit(
        &state.pool,
        MIN_REVIEWS,
        MIN_NEW_REVIEWS,
        now - BETWEEN_FITS,
        &night,
        LEARNERS_PER_NIGHT,
    )
    .await;
    let due = match due {
        Ok(due) => due,
        Err(error) => {
            tracing::warn!(error = %error, "cannot look for schedules to fit");
            return 0;
        }
    };
    let mut stored = 0;
    for (user_id, reviews_used) in due {
        match fit(state, user_id, reviews_used, trainer).await {
            Ok(true) => stored += 1,
            Ok(false) => {}
            Err(error) => tracing::warn!(error = %error, "cannot fit a schedule"),
        }
    }
    stored
}

/// Runs the fits once in every night for as long as the service runs.
pub fn spawn(state: Arc<AppState>, every: std::time::Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_run = None;
        loop {
            if let Some(night) = night_to_run(state.clock.now(), last_run) {
                last_run = Some(night);
                let stored = run_once(&state, train).await;
                tracing::info!(stored, "schedule fits done");
            }
            tokio::time::sleep(every).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use time::{Month, Time};

    use super::*;
    use crate::vocab::Game;

    fn at(day: u8, hour: u8, minute: u8) -> OffsetDateTime {
        Date::from_calendar_date(2027, Month::March, day)
            .unwrap()
            .with_time(Time::from_hms(hour, minute, 0).unwrap())
            .assume_utc()
    }

    fn review(op: u128, when: OffsetDateTime, game: Game, rating: Rating) -> LogEntry {
        LogEntry {
            op_id: Uuid::from_u128(op),
            reviewed_at: when,
            local_date: local_date(when),
            op: Op::Review { game, rating },
        }
    }

    #[test]
    fn f07_r03_fits_run_once_between_one_and_five_at_night() {
        // 18:00 to 21:59 UTC is 01:00 to 04:59 of the next day in Vietnam.
        let night = local_date(at(10, 18, 0));
        assert_eq!(night.day(), 11);
        assert_eq!(night_to_run(at(10, 17, 59), None), None);
        assert_eq!(night_to_run(at(10, 18, 0), None), Some(night));
        assert_eq!(night_to_run(at(10, 21, 59), None), Some(night));
        assert_eq!(night_to_run(at(10, 22, 0), None), None);
        assert_eq!(night_to_run(at(10, 19, 0), Some(night)), None);
        assert_eq!(night_to_run(at(11, 19, 0), Some(night)), night.next_day());
    }

    #[test]
    fn f07_r03_training_uses_what_scheduled() {
        let good = Rating::Good;
        let log = [
            review(3, at(14, 2, 0), Game::CatchSound, Rating::Easy),
            review(1, at(10, 2, 0), Game::Flashcard, good),
            // The same day: it did not schedule.
            review(2, at(10, 3, 0), Game::Flashcard, Rating::Again),
            review(4, at(20, 2, 0), Game::Flashcard, Rating::Again),
            review(5, at(21, 2, 0), Game::Flashcard, good),
            LogEntry {
                op: Op::Undo {
                    undo_op_id: Uuid::from_u128(5),
                },
                ..review(6, at(21, 3, 0), Game::Flashcard, good)
            },
        ];
        let items = training_items([log.as_slice()]);
        let steps = |item: &FSRSItem| {
            item.reviews
                .iter()
                .map(|review| (review.rating, review.delta_t))
                .collect::<Vec<_>>()
        };
        assert_eq!(items.len(), 2);
        assert_eq!(steps(&items[0]), [(3, 0.0), (3, 4.0)]);
        assert_eq!(steps(&items[1]), [(3, 0.0), (3, 4.0), (1, 6.0)]);
        assert!(training_items([&log[1..2]]).is_empty());
    }

    #[test]
    fn f07_r03_a_set_that_is_not_usable_is_never_better() {
        let log = [
            review(1, at(1, 2, 0), Game::Flashcard, Rating::Good),
            review(2, at(9, 2, 0), Game::Flashcard, Rating::Good),
        ];
        let items = training_items([log.as_slice()]);
        let current = fsrs::FSRS6_DEFAULT_PARAMETERS.to_vec();
        let mut broken = current.clone();
        broken[0] = f32::INFINITY;
        assert!(!is_better(&current, &broken, &items));
        assert!(!is_better(&current, &current[..20], &items));
        assert!(
            !is_better(&current, &current, &items),
            "equal is not better"
        );
    }
}
