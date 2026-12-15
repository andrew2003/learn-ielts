//! The exam lock (F02-R18): while a learner has an exam open on a section, the transcript of
//! that section is closed to them. The truth is in `practice`; this keeps its answer for a few
//! seconds, and when `practice` does not answer it uses the last answer for a while.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use common::events::Clock;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::practice::{ActiveExam, Practice};

/// An answer of `practice` is used without asking again for this long.
pub const FRESH: Duration = Duration::seconds(5);
/// When `practice` does not answer, the last answer is used if it is younger than this
/// (VC-08). With nothing known the section is open: a missing lock never blocks study.
pub const STALE_LIMIT: Duration = Duration::seconds(120);
/// Users remembered at most; the oldest answer is dropped first.
pub const MAX_USERS: usize = 10_000;

pub struct ExamLock {
    clock: Arc<dyn Clock>,
    practice: Arc<dyn Practice>,
    known: Mutex<HashMap<Uuid, (OffsetDateTime, ActiveExam)>>,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl ExamLock {
    pub fn new(clock: Arc<dyn Clock>, practice: Arc<dyn Practice>) -> Self {
        Self {
            clock,
            practice,
            known: Mutex::new(HashMap::new()),
        }
    }

    /// Whether `user_id` has an open exam on `section_id`.
    pub async fn locked(&self, user_id: Uuid, section_id: Uuid) -> bool {
        let now = self.clock.now();
        let known = guard(&self.known).get(&user_id).cloned();
        if let Some((at, exam)) = &known
            && now - *at < FRESH
        {
            return exam.section_ids.contains(&section_id);
        }
        match self.practice.active_exam(user_id).await {
            Ok(exam) => {
                let locked = exam.section_ids.contains(&section_id);
                self.remember(user_id, now, exam);
                locked
            }
            Err(_) => match known {
                Some((at, exam)) if now - at < STALE_LIMIT => {
                    tracing::warn!("practice did not answer; using the last known exam state");
                    exam.section_ids.contains(&section_id)
                }
                _ => {
                    tracing::warn!("practice did not answer and nothing is known; not locking");
                    false
                }
            },
        }
    }

    /// The learner just finished an attempt: the next question goes to `practice`.
    pub fn forget(&self, user_id: Uuid) {
        guard(&self.known).remove(&user_id);
    }

    /// How many users the lock remembers now.
    pub fn remembered(&self) -> usize {
        guard(&self.known).len()
    }

    fn remember(&self, user_id: Uuid, at: OffsetDateTime, exam: ActiveExam) {
        let mut known = guard(&self.known);
        if known.len() >= MAX_USERS && !known.contains_key(&user_id) {
            let oldest = known
                .iter()
                .min_by_key(|(_, (checked_at, _))| *checked_at)
                .map(|(id, _)| *id);
            if let Some(oldest) = oldest {
                known.remove(&oldest);
            }
        }
        known.insert(user_id, (at, exam));
    }
}
